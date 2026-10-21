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
struct Edge {
    endpoints: [u32; 2],
    ascending: bool,
    corners: [usize; 2],
}
struct Connectivity {
    parent: Vec<usize>,
    rank: Vec<u8>,
}
impl Connectivity {
    fn new(count: usize) -> Self {
        Self {
            parent: (0..count).collect(),
            rank: vec![0; count],
        }
    }
    fn root(&mut self, mut i: usize) -> usize {
        while self.parent[i] != i {
            self.parent[i] = self.parent[self.parent[i]];
            i = self.parent[i];
        }
        i
    }
    fn join(&mut self, a: usize, b: usize) {
        let (mut a, mut b) = (self.root(a), self.root(b));
        if a == b {
            return;
        }
        if self.rank[a] < self.rank[b] {
            std::mem::swap(&mut a, &mut b);
        }
        self.parent[b] = a;
        if self.rank[a] == self.rank[b] {
            self.rank[a] += 1;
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
        .flatten()
        .chain(mesh.corner_uvs.iter().flatten().flatten())
        .any(|x| !x.is_finite())
    {
        return Err(invalid("nonfinite coordinate or UV"));
    }
    let corners = mesh
        .triangles
        .len()
        .checked_mul(3)
        .ok_or_else(|| invalid("face corner capacity overflow"))?;
    let mut faces = Vec::with_capacity(mesh.triangles.len());
    let mut edges = Vec::with_capacity(corners);
    for (fi, t) in mesh.triangles.iter().enumerate() {
        if t.iter().any(|&v| v as usize >= mesh.positions.len()) {
            return Err(invalid(format!("face {fi} index out of range")));
        }
        let mut sorted = *t;
        sorted.sort_unstable();
        if sorted[0] == sorted[1]
            || sorted[1] == sorted[2]
            || crate::predicates::triangle_degenerate_filtered(
                t.map(|v| mesh.positions[v as usize]),
            )
        {
            return Err(invalid(format!("degenerate face {fi}")));
        }
        faces.push(sorted);
        for k in 0..3 {
            let next = (k + 1) % 3;
            let (a, b) = (t[k], t[next]);
            let ascending = a < b;
            edges.push(Edge {
                endpoints: [a.min(b), a.max(b)],
                ascending,
                corners: if ascending {
                    [fi * 3 + k, fi * 3 + next]
                } else {
                    [fi * 3 + next, fi * 3 + k]
                },
            });
        }
    }
    faces.sort_unstable();
    if faces.windows(2).any(|w| w[0] == w[1]) {
        return Err(invalid("duplicate face"));
    }
    edges.sort_unstable_by_key(|e| e.endpoints);
    let mut connectivity = Connectivity::new(corners);
    let mut i = 0;
    while i < edges.len() {
        let mut end = i + 1;
        while end < edges.len() && edges[end].endpoints == edges[i].endpoints {
            end += 1;
        }
        if end - i > 2 || (end - i == 2 && edges[i].ascending == edges[i + 1].ascending) {
            return Err(invalid("nonmanifold or inconsistently oriented edge"));
        }
        if end - i == 2 {
            for k in 0..2 {
                connectivity.join(edges[i].corners[k], edges[i + 1].corners[k]);
            }
        }
        i = end;
    }
    // A corner represents one incident face at its vertex. Union exactly the pairs
    // of incident faces linked by an interior edge at that vertex. Thus DSU roots
    // are precisely the connected components traversed by the reference DFS.
    let mut vertex_roots = vec![None; mesh.positions.len()];
    for (fi, t) in mesh.triangles.iter().enumerate() {
        for (k, &v) in t.iter().enumerate() {
            let root = connectivity.root(fi * 3 + k);
            match vertex_roots[v as usize] {
                None => vertex_roots[v as usize] = Some(root),
                Some(old) if old != root => {
                    return Err(invalid(format!("disconnected vertex fan {v}")));
                }
                _ => {}
            }
        }
    }
    if let Some(v) = vertex_roots.iter().position(Option::is_none) {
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
}
