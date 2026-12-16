//! Full-mesh validator using sorted records and corner connectivity.
//! Every accepted mesh satisfies the same checks as the independent reference validator.
use crate::{KernelError, Mesh, invalid};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ValidationMode {
    Reference,
    #[default]
    Optimized,
    ChangedRegion,
}

pub fn validate_mesh_with(mesh: &Mesh, mode: ValidationMode) -> Result<(), KernelError> {
    match mode {
        ValidationMode::Reference => crate::validate_mesh(mesh),
        // Without a prepared source certificate, use the complete validator.
        ValidationMode::Optimized | ValidationMode::ChangedRegion => validate_optimized(mesh),
    }
}
const PACKED_FACE_VERTEX_LIMIT: usize = 1 << 21;

#[inline]
fn sort3(mut v: [u32; 3]) -> [u32; 3] {
    if v[0] > v[1] {
        v.swap(0, 1);
    }
    if v[1] > v[2] {
        v.swap(1, 2);
    }
    if v[0] > v[1] {
        v.swap(0, 1);
    }
    v
}

enum FaceKeys {
    Packed(Vec<u64>),
    Wide(Vec<[u32; 3]>),
}

impl FaceKeys {
    fn with_capacity(face_count: usize, vertex_count: usize) -> Self {
        if vertex_count <= PACKED_FACE_VERTEX_LIMIT {
            Self::Packed(Vec::with_capacity(face_count))
        } else {
            Self::Wide(Vec::with_capacity(face_count))
        }
    }

    #[inline]
    fn push(&mut self, sorted: [u32; 3]) {
        match self {
            Self::Packed(v) => {
                v.push(((sorted[0] as u64) << 42) | ((sorted[1] as u64) << 21) | (sorted[2] as u64))
            }
            Self::Wide(v) => v.push(sorted),
        }
    }

    fn has_duplicate(self) -> bool {
        match self {
            Self::Packed(mut v) => {
                v.sort_unstable();
                v.windows(2).any(|w| w[0] == w[1])
            }
            Self::Wide(mut v) => {
                v.sort_unstable();
                v.windows(2).any(|w| w[0] == w[1])
            }
        }
    }
}

#[derive(Clone, Copy)]
struct CompactEdge {
    key: u64,
    corners: [u32; 2],
}

const _: () = assert!(std::mem::size_of::<CompactEdge>() <= 16);

impl CompactEdge {
    #[inline]
    fn new(a: u32, b: u32, ca: u32, cb: u32) -> Self {
        if a < b {
            Self {
                key: ((a as u64) << 32) | (b as u64),
                corners: [ca, cb],
            }
        } else {
            Self {
                key: ((b as u64) << 32) | (a as u64),
                corners: [cb, ca],
            }
        }
    }

    /// Recover directed edge orientation from corner order within a triangle.
    /// Within a triangle, cyclic corner pairs `(0,1)`, `(1,2)`, `(2,0)` satisfy
    /// `corners[1].wrapping_sub(corners[0]) ∈ {1, u32::MAX - 1}` when ascending,
    /// and `{u32::MAX, 2}` when reversed.
    #[inline]
    fn ascending(self) -> bool {
        let diff = self.corners[1].wrapping_sub(self.corners[0]);
        diff == 1 || diff == u32::MAX - 1
    }
}

#[derive(Clone, Copy)]
struct WideEdge {
    key: u64,
    ascending: bool,
    corners: [usize; 2],
}

impl WideEdge {
    #[inline]
    fn new(a: u32, b: u32, ca: usize, cb: usize) -> Self {
        if a < b {
            Self {
                key: ((a as u64) << 32) | (b as u64),
                ascending: true,
                corners: [ca, cb],
            }
        } else {
            Self {
                key: ((b as u64) << 32) | (a as u64),
                ascending: false,
                corners: [cb, ca],
            }
        }
    }
}

struct CompactConnectivity {
    parent: Vec<u32>,
    rank: Vec<u8>,
}

impl CompactConnectivity {
    fn new(count: u32) -> Self {
        Self {
            parent: (0..count).collect(),
            rank: vec![0; count as usize],
        }
    }

    #[inline]
    fn root(&mut self, mut i: u32) -> u32 {
        loop {
            let p = self.parent[i as usize];
            if p == i {
                return i;
            }
            let gp = self.parent[p as usize];
            if gp == p {
                return p;
            }
            self.parent[i as usize] = gp;
            i = gp;
        }
    }

    #[inline]
    fn join(&mut self, a: u32, b: u32) {
        let (mut a, mut b) = (self.root(a), self.root(b));
        if a == b {
            return;
        }
        let ra = self.rank[a as usize];
        let rb = self.rank[b as usize];
        if ra < rb {
            std::mem::swap(&mut a, &mut b);
        }
        self.parent[b as usize] = a;
        if ra == rb {
            self.rank[a as usize] = ra + 1;
        }
    }
}

struct WideConnectivity {
    parent: Vec<usize>,
    rank: Vec<u8>,
}

impl WideConnectivity {
    fn new(count: usize) -> Self {
        Self {
            parent: (0..count).collect(),
            rank: vec![0; count],
        }
    }

    #[inline]
    fn root(&mut self, mut i: usize) -> usize {
        loop {
            let p = self.parent[i];
            if p == i {
                return i;
            }
            let gp = self.parent[p];
            if gp == p {
                return p;
            }
            self.parent[i] = gp;
            i = gp;
        }
    }

    #[inline]
    fn join(&mut self, a: usize, b: usize) {
        let (mut a, mut b) = (self.root(a), self.root(b));
        if a == b {
            return;
        }
        let ra = self.rank[a];
        let rb = self.rank[b];
        if ra < rb {
            std::mem::swap(&mut a, &mut b);
        }
        self.parent[b] = a;
        if ra == rb {
            self.rank[a] = ra + 1;
        }
    }
}

fn validate_optimized(mesh: &Mesh) -> Result<(), KernelError> {
    if mesh.positions.len() > u32::MAX as usize || mesh.triangles.len() != mesh.corner_uvs.len() {
        return Err(invalid("size or corner attribute mismatch"));
    }
    if mesh
        .positions
        .iter()
        .any(|p| !(p[0].is_finite() & p[1].is_finite() & p[2].is_finite()))
        || mesh.corner_uvs.iter().any(|uvs| {
            !(uvs[0][0].is_finite()
                & uvs[0][1].is_finite()
                & uvs[1][0].is_finite()
                & uvs[1][1].is_finite()
                & uvs[2][0].is_finite()
                & uvs[2][1].is_finite())
        })
    {
        return Err(invalid("nonfinite coordinate or UV"));
    }
    let corners = mesh
        .triangles
        .len()
        .checked_mul(3)
        .ok_or_else(|| invalid("face corner capacity overflow"))?;
    if let Ok(corners_u32) = u32::try_from(corners) {
        validate_compact(mesh, corners_u32)
    } else {
        validate_wide(mesh, corners)
    }
}

fn validate_compact(mesh: &Mesh, corners: u32) -> Result<(), KernelError> {
    let positions = mesh.positions.as_slice();
    let v_count = positions.len() as u32;
    let mut faces = FaceKeys::with_capacity(mesh.triangles.len(), positions.len());
    let mut edges = Vec::with_capacity(corners as usize);
    for (fi, &[v0, v1, v2]) in mesh.triangles.iter().enumerate() {
        let sorted = sort3([v0, v1, v2]);
        if sorted[2] >= v_count {
            return Err(invalid(format!("face {fi} index out of range")));
        }
        if sorted[0] == sorted[1]
            || sorted[1] == sorted[2]
            || crate::predicates::triangle_degenerate_filtered([
                positions[v0 as usize],
                positions[v1 as usize],
                positions[v2 as usize],
            ])
        {
            return Err(invalid(format!("degenerate face {fi}")));
        }
        faces.push(sorted);
        let base = (fi * 3) as u32;
        edges.push(CompactEdge::new(v0, v1, base, base + 1));
        edges.push(CompactEdge::new(v1, v2, base + 1, base + 2));
        edges.push(CompactEdge::new(v2, v0, base + 2, base));
    }
    if faces.has_duplicate() {
        return Err(invalid("duplicate face"));
    }
    edges.sort_unstable_by_key(|e| e.key);
    let mut connectivity = CompactConnectivity::new(corners);
    let mut i = 0;
    let edge_len = edges.len();
    while i < edge_len {
        let e0 = edges[i];
        if i + 1 < edge_len && edges[i + 1].key == e0.key {
            let e1 = edges[i + 1];
            if (i + 2 < edge_len && edges[i + 2].key == e0.key) || e0.ascending() == e1.ascending()
            {
                return Err(invalid("nonmanifold or inconsistently oriented edge"));
            }
            connectivity.join(e0.corners[0], e1.corners[0]);
            connectivity.join(e0.corners[1], e1.corners[1]);
            i += 2;
        } else {
            i += 1;
        }
    }
    drop(edges);
    // A corner represents one incident face at its vertex. Union exactly the pairs
    // of incident faces linked by an interior edge at that vertex. Thus DSU roots
    // are precisely the connected components traversed by the reference DFS.
    // Because every valid corner index is strictly less than `u32::MAX` (even when
    // `corners == u32::MAX`), `u32::MAX` is a collision-free sentinel for unseen vertices.
    const UNSEEN: u32 = u32::MAX;
    let mut vertex_roots = vec![UNSEEN; positions.len()];
    let mut seen_vertices = 0usize;
    let mut corner = 0u32;
    for t in &mesh.triangles {
        for &v in t {
            let root = connectivity.root(corner);
            corner = corner.wrapping_add(1);
            let slot = &mut vertex_roots[v as usize];
            if *slot == UNSEEN {
                *slot = root;
                seen_vertices += 1;
            } else if *slot != root {
                return Err(invalid(format!("disconnected vertex fan {v}")));
            }
        }
    }
    if seen_vertices != positions.len() {
        let v = vertex_roots.iter().position(|&r| r == UNSEEN).unwrap_or(0);
        return Err(invalid(format!("isolated vertex {v}")));
    }
    Ok(())
}

fn validate_wide(mesh: &Mesh, corners: usize) -> Result<(), KernelError> {
    let positions = mesh.positions.as_slice();
    let v_count = positions.len() as u32;
    let mut faces = FaceKeys::with_capacity(mesh.triangles.len(), positions.len());
    let mut edges = Vec::with_capacity(corners);
    for (fi, &[v0, v1, v2]) in mesh.triangles.iter().enumerate() {
        let sorted = sort3([v0, v1, v2]);
        if sorted[2] >= v_count {
            return Err(invalid(format!("face {fi} index out of range")));
        }
        if sorted[0] == sorted[1]
            || sorted[1] == sorted[2]
            || crate::predicates::triangle_degenerate_filtered([
                positions[v0 as usize],
                positions[v1 as usize],
                positions[v2 as usize],
            ])
        {
            return Err(invalid(format!("degenerate face {fi}")));
        }
        faces.push(sorted);
        let base = fi * 3;
        edges.push(WideEdge::new(v0, v1, base, base + 1));
        edges.push(WideEdge::new(v1, v2, base + 1, base + 2));
        edges.push(WideEdge::new(v2, v0, base + 2, base));
    }
    if faces.has_duplicate() {
        return Err(invalid("duplicate face"));
    }
    edges.sort_unstable_by_key(|e| e.key);
    let mut connectivity = WideConnectivity::new(corners);
    let mut i = 0;
    let edge_len = edges.len();
    while i < edge_len {
        let e0 = edges[i];
        if i + 1 < edge_len && edges[i + 1].key == e0.key {
            let e1 = edges[i + 1];
            if (i + 2 < edge_len && edges[i + 2].key == e0.key) || e0.ascending == e1.ascending {
                return Err(invalid("nonmanifold or inconsistently oriented edge"));
            }
            connectivity.join(e0.corners[0], e1.corners[0]);
            connectivity.join(e0.corners[1], e1.corners[1]);
            i += 2;
        } else {
            i += 1;
        }
    }
    drop(edges);
    let mut vertex_roots = vec![None; positions.len()];
    let mut seen_vertices = 0usize;
    let mut corner = 0usize;
    for t in &mesh.triangles {
        for &v in t {
            let root = connectivity.root(corner);
            corner += 1;
            let slot = &mut vertex_roots[v as usize];
            match *slot {
                None => {
                    *slot = Some(root);
                    seen_vertices += 1;
                }
                Some(old) if old != root => {
                    return Err(invalid(format!("disconnected vertex fan {v}")));
                }
                Some(_) => {}
            }
        }
    }
    if seen_vertices != positions.len() {
        let v = vertex_roots.iter().position(Option::is_none).unwrap_or(0);
        return Err(invalid(format!("isolated vertex {v}")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn compare(mesh: &Mesh) {
        assert_eq!(
            crate::validate_mesh(mesh).is_ok(),
            validate_mesh_with(mesh, ValidationMode::Optimized).is_ok(),
            "{mesh:?}"
        );
    }
    fn fan(n: usize) -> Mesh {
        let mut positions = vec![[0., 0., 0.]];
        for i in 0..n {
            let a = i as f32 * std::f32::consts::TAU / n as f32;
            positions.push([a.cos(), a.sin(), 0.]);
        }
        let triangles = (0..n)
            .map(|i| [0, (i + 1) as u32, ((i + 1) % n + 1) as u32])
            .collect::<Vec<_>>();
        Mesh {
            positions,
            corner_uvs: vec![[[0.; 2]; 3]; n],
            triangles,
        }
    }
    #[test]
    fn domain_topology_and_high_valence_match_oracle() {
        compare(&Mesh {
            positions: vec![],
            triangles: vec![],
            corner_uvs: vec![],
        });
        for n in [3, 4, 17, 128] {
            let source = fan(n);
            compare(&source);
            let mut m = source.clone();
            m.triangles.pop();
            m.corner_uvs.pop();
            compare(&m);
            let mut m = source.clone();
            m.triangles[0].swap(0, 1);
            compare(&m);
            let mut m = source.clone();
            m.triangles.push(m.triangles[0]);
            m.corner_uvs.push(m.corner_uvs[0]);
            compare(&m);
            let mut m = source.clone();
            m.triangles[0][2] = u32::MAX;
            compare(&m);
            let mut m = source.clone();
            m.positions.push([3.; 3]);
            compare(&m);
            let mut m = source.clone();
            m.corner_uvs[0][0][0] = f32::INFINITY;
            compare(&m);
            let mut m = source.clone();
            m.positions[0][0] = f32::NAN;
            compare(&m);
            // Two individually connected closed fans sharing only their center.
            let mut m = source.clone();
            let offset = (m.positions.len() - 1) as u32;
            m.positions.extend(
                source
                    .positions
                    .iter()
                    .skip(1)
                    .map(|p| [p[0] * 2., p[1] * 2., 1.]),
            );
            m.triangles.extend(
                source
                    .triangles
                    .iter()
                    .map(|t| [0, t[1] + offset, t[2] + offset]),
            );
            m.corner_uvs.extend(source.corner_uvs.clone());
            compare(&m);
        }
    }
    #[test]
    fn deterministic_mutations_and_coordinate_extremes_match_oracle() {
        let source = fan(12);
        let mut seed = 0x374abcdeu32;
        for _ in 0..512 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let mut m = source.clone();
            let i = (seed as usize) % m.triangles.len();
            match (seed >> 16) % 6 {
                0 => m.triangles[i].swap(0, 1),
                1 => m.triangles[i][(seed as usize / 17) % 3] = (seed / 7) % 15,
                2 => {
                    m.triangles.remove(i);
                    m.corner_uvs.remove(i);
                }
                3 => m.positions[i][0] = f32::from_bits(seed),
                4 => m.triangles[i] = m.triangles[(i + 1) % m.triangles.len()],
                _ => m.corner_uvs[i][0][0] = f32::from_bits(seed),
            }
            compare(&m);
        }
        for scale in [
            f32::from_bits(1),
            f32::MIN_POSITIVE,
            1e-20,
            1.,
            1e20,
            f32::MAX,
        ] {
            let m = Mesh {
                positions: vec![[0., 0., 0.], [scale, 0., 0.], [0., scale, 0.]],
                triangles: vec![[0, 1, 2]],
                corner_uvs: vec![[[0.; 2]; 3]],
            };
            compare(&m);
            let mut line = m.clone();
            line.positions[2] = [scale, 0., 0.];
            compare(&line);
        }
    }

    #[test]
    fn compact_edge_layout_and_orientation_decoding() {
        assert_eq!(std::mem::size_of::<CompactEdge>(), 16);
        for base in [0u32, 3, 99, u32::MAX - 3] {
            for (k, next) in [(0u32, 1u32), (1, 2), (2, 0)] {
                let asc = CompactEdge::new(10, 20, base + k, base + next);
                assert!(asc.ascending());
                assert_eq!(asc.key, (10u64 << 32) | 20);
                assert_eq!(asc.corners, [base + k, base + next]);

                let desc = CompactEdge::new(20, 10, base + k, base + next);
                assert!(!desc.ascending());
                assert_eq!(desc.key, (10u64 << 32) | 20);
                assert_eq!(desc.corners, [base + next, base + k]);
            }
        }
    }

    #[test]
    fn compact_and_wide_paths_match_exact_errors() {
        let base = fan(5);
        let mut cases = vec![
            Mesh {
                positions: vec![],
                triangles: vec![],
                corner_uvs: vec![],
            },
            base.clone(),
        ];
        // Opposite-orientation duplicate ("pancake") face.
        let mut pancake = Mesh {
            positions: vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
            triangles: vec![[0, 1, 2], [0, 2, 1]],
            corner_uvs: vec![[[0.; 2]; 3]; 2],
        };
        cases.push(pancake.clone());
        // Nonmanifold 3-face edge.
        pancake.positions.push([0., 0., 1.]);
        pancake.triangles[1] = [1, 0, 3];
        pancake.triangles.push([0, 1, 3]);
        pancake.corner_uvs.push([[0.; 2]; 3]);
        cases.push(pancake);
        // Flipped neighbor orientation.
        let mut flipped = base.clone();
        flipped.triangles[0].swap(1, 2);
        cases.push(flipped);
        // Out of range index.
        let mut oor = base.clone();
        oor.triangles[2][1] = 999;
        cases.push(oor);
        // Degenerate (repeated vertex).
        let mut degen = base.clone();
        degen.triangles[1][2] = degen.triangles[1][0];
        cases.push(degen);
        // Isolated vertex.
        let mut iso = base.clone();
        iso.positions.push([5., 5., 0.]);
        cases.push(iso);

        for mesh in &cases {
            let corners = mesh.triangles.len() * 3;
            let compact = validate_compact(mesh, corners as u32).map_err(|e| e.to_string());
            let wide = validate_wide(mesh, corners).map_err(|e| e.to_string());
            let reference = crate::validate_mesh(mesh).map_err(|e| e.to_string());
            assert_eq!(compact, wide, "{mesh:?}");
            assert_eq!(compact.is_ok(), reference.is_ok(), "{mesh:?}");
        }
    }

    #[test]
    fn face_keys_packed_and_wide_agree() {
        let max_v = (PACKED_FACE_VERTEX_LIMIT - 1) as u32;
        let sample = [
            sort3([max_v, 0, 1]),
            sort3([max_v - 1, max_v, 10]),
            sort3([100, 200, 300]),
        ];
        for duplicate in [false, true] {
            let mut packed = FaceKeys::with_capacity(4, PACKED_FACE_VERTEX_LIMIT);
            let mut wide = FaceKeys::with_capacity(4, PACKED_FACE_VERTEX_LIMIT + 1);
            for &tri in &sample {
                packed.push(tri);
                wide.push(tri);
            }
            if duplicate {
                packed.push(sample[0]);
                wide.push(sample[0]);
            }
            assert_eq!(packed.has_duplicate(), duplicate);
            assert_eq!(wide.has_duplicate(), duplicate);
        }
    }
}
