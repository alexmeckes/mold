//! Cached source certificates with conservative validation of actual output changes.
use crate::{KernelError, Mesh, ValidationMode, invalid, validate_mesh_with};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Instant;
fn edge(a: u32, b: u32) -> [u32; 2] {
    [a.min(b), a.max(b)]
}
fn face_key(mut t: [u32; 3]) -> [u32; 3] {
    t.sort_unstable();
    t
}
#[derive(Clone, Debug, Default)]
pub struct ChangedRegionStats {
    pub used_fallback: bool,
    pub scan_ms: f64,
    pub local_ms: f64,
    pub fallback_ms: f64,
    pub changed_faces: usize,
    pub affected_vertices: usize,
}
/// Owns an immutable, independently exact-validated source and its certificates.
pub struct PreparedValidation {
    base: Mesh,
    // Lookup-only caches keyed by canonical sorted vertex indices; never iterated for output order.
    faces: HashMap<[u32; 3], usize>,
    edges: HashMap<[u32; 2], Vec<usize>>,
    vertices: Vec<Vec<usize>>,
}
impl PreparedValidation {
    pub fn new(base: &Mesh) -> Result<Self, KernelError> {
        crate::validate_mesh(base)?;
        let mut faces = HashMap::new();
        let mut edges: HashMap<_, Vec<_>> = HashMap::new();
        let mut vertices = vec![Vec::new(); base.positions.len()];
        for (fi, t) in base.triangles.iter().enumerate() {
            faces.insert(face_key(*t), fi);
            for k in 0..3 {
                vertices[t[k] as usize].push(fi);
                edges
                    .entry(edge(t[k], t[(k + 1) % 3]))
                    .or_default()
                    .push(fi);
            }
        }
        Ok(Self {
            base: base.clone(),
            faces,
            edges,
            vertices,
        })
    }
    /// Logical cached payload bytes, excluding HashMap bucket/control storage,
    /// Vec spare capacity, object headers and allocator overhead; not a peak measurement.
    pub fn estimated_bytes(&self) -> u64 {
        (self.base.positions.len() * 12
            + self.base.triangles.len() * 12
            + self.base.corner_uvs.len() * 24
            + self.faces.len() * (12 + std::mem::size_of::<usize>())
            + self
                .edges
                .values()
                .map(|v| 8 + v.len() * std::mem::size_of::<usize>())
                .sum::<usize>()
            + self
                .vertices
                .iter()
                .map(|v| v.len() * std::mem::size_of::<usize>())
                .sum::<usize>()) as u64
    }
    /// Compare actual output bits, never producer-supplied dirty metadata. Existing
    /// position changes, shrinking output, or large edit sets use full validation.
    pub fn validate(&self, out: &Mesh) -> (Result<(), KernelError>, ChangedRegionStats) {
        let start = Instant::now();
        let mut stats = ChangedRegionStats::default();
        let shape = out.positions.len() >= self.base.positions.len()
            && out.positions.len() <= u32::MAX as usize
            && out.triangles.len() >= self.base.triangles.len()
            && out.corner_uvs.len() == out.triangles.len();
        let unchanged_positions = shape
            && self
                .base
                .positions
                .iter()
                .zip(&out.positions)
                .all(|(a, b)| a.map(f32::to_bits) == b.map(f32::to_bits));
        if !unchanged_positions {
            stats.scan_ms = start.elapsed().as_secs_f64() * 1000.;
            return Self::fallback(out, stats);
        }
        let mut dirty = Vec::new();
        for i in 0..out.triangles.len() {
            if i >= self.base.triangles.len()
                || out.triangles[i] != self.base.triangles[i]
                || out.corner_uvs[i].map(|u| u.map(f32::to_bits))
                    != self.base.corner_uvs[i].map(|u| u.map(f32::to_bits))
            {
                dirty.push(i);
            }
        }
        stats.changed_faces = dirty.len();
        if dirty.len() > 32 || out.positions.len() - self.base.positions.len() > 128 {
            stats.scan_ms = start.elapsed().as_secs_f64() * 1000.;
            return Self::fallback(out, stats);
        }
        let mut affected = BTreeSet::new();
        for &f in &dirty {
            affected.extend(out.triangles[f]);
            if f < self.base.triangles.len() {
                affected.extend(self.base.triangles[f]);
            }
        }
        affected.extend((self.base.positions.len()..out.positions.len()).map(|v| v as u32));
        stats.affected_vertices = affected.len();
        stats.scan_ms = start.elapsed().as_secs_f64() * 1000.;
        if affected.len() > 128 {
            return Self::fallback(out, stats);
        }
        let local_start = Instant::now();
        let result = self.local(out, &dirty, &affected);
        stats.local_ms = local_start.elapsed().as_secs_f64() * 1000.;
        (result, stats)
    }
    fn fallback(
        out: &Mesh,
        mut stats: ChangedRegionStats,
    ) -> (Result<(), KernelError>, ChangedRegionStats) {
        stats.used_fallback = true;
        let start = Instant::now();
        let result = validate_mesh_with(out, ValidationMode::Optimized);
        stats.fallback_ms = start.elapsed().as_secs_f64() * 1000.;
        (result, stats)
    }
    fn local(
        &self,
        out: &Mesh,
        dirty: &[usize],
        affected: &BTreeSet<u32>,
    ) -> Result<(), KernelError> {
        let dirty_set = dirty.iter().copied().collect::<BTreeSet<_>>();
        let mut keys = BTreeSet::new();
        let mut affected_edges = BTreeSet::new();
        for &f in dirty {
            let t = out.triangles[f];
            if t.iter().any(|&v| v as usize >= out.positions.len()) {
                return Err(invalid("changed face index out of range"));
            }
            if out.corner_uvs[f].iter().flatten().any(|v| !v.is_finite()) {
                return Err(invalid("nonfinite changed UV"));
            }
            let key = face_key(t);
            if key[0] == key[1]
                || key[1] == key[2]
                || crate::predicates::triangle_degenerate_filtered(
                    t.map(|v| out.positions[v as usize]),
                )
            {
                return Err(invalid("degenerate changed face"));
            }
            if !keys.insert(key) || self.faces.get(&key).is_some_and(|f| !dirty_set.contains(f)) {
                return Err(invalid("duplicate changed face"));
            }
            for k in 0..3 {
                affected_edges.insert(edge(t[k], t[(k + 1) % 3]));
            }
            if f < self.base.triangles.len() {
                let t = self.base.triangles[f];
                for k in 0..3 {
                    affected_edges.insert(edge(t[k], t[(k + 1) % 3]));
                }
            }
        }
        for &v in affected {
            if v as usize >= out.positions.len() {
                return Err(invalid("changed vertex index out of range"));
            }
            if out.positions[v as usize].iter().any(|x| !x.is_finite()) {
                return Err(invalid("nonfinite changed position"));
            }
        }
        for e in affected_edges {
            let mut fs = self
                .edges
                .get(&e)
                .into_iter()
                .flatten()
                .copied()
                .filter(|f| !dirty_set.contains(f))
                .collect::<Vec<_>>();
            fs.extend(
                dirty.iter().copied().filter(|&f| {
                    out.triangles[f].contains(&e[0]) && out.triangles[f].contains(&e[1])
                }),
            );
            if fs.len() > 2 {
                return Err(invalid("nonmanifold changed edge"));
            }
            if fs.len() == 2 {
                let ascending = |f: usize| {
                    let t = out.triangles[f];
                    (0..3).any(|k| t[k] == e[0] && t[(k + 1) % 3] == e[1])
                };
                if ascending(fs[0]) == ascending(fs[1]) {
                    return Err(invalid("inconsistently oriented changed edge"));
                }
            }
        }
        // Check complete incident fans, including every unchanged neighboring face.
        for &v in affected {
            let mut fs = self
                .vertices
                .get(v as usize)
                .into_iter()
                .flatten()
                .copied()
                .filter(|f| !dirty_set.contains(f))
                .collect::<Vec<_>>();
            fs.extend(
                dirty
                    .iter()
                    .copied()
                    .filter(|&f| out.triangles[f].contains(&v)),
            );
            if fs.is_empty() {
                return Err(invalid("isolated changed vertex"));
            }
            let mut neighbors: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
            for (i, &f) in fs.iter().enumerate() {
                for &w in &out.triangles[f] {
                    if w != v {
                        neighbors.entry(w).or_default().push(i);
                    }
                }
            }
            let mut links = vec![Vec::new(); fs.len()];
            for ns in neighbors.values() {
                if ns.len() > 2 {
                    return Err(invalid("nonmanifold vertex fan edge"));
                }
                if ns.len() == 2 {
                    links[ns[0]].push(ns[1]);
                    links[ns[1]].push(ns[0]);
                }
            }
            let mut seen = vec![false; fs.len()];
            let mut stack = vec![0];
            seen[0] = true;
            while let Some(i) = stack.pop() {
                for &j in &links[i] {
                    if !seen[j] {
                        seen[j] = true;
                        stack.push(j);
                    }
                }
            }
            if seen.iter().any(|v| !*v) {
                return Err(invalid("disconnected changed vertex fan"));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn base() -> Mesh {
        Mesh {
            positions: vec![[0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [0., 1., 0.]],
            triangles: vec![[0, 1, 2], [0, 2, 3]],
            corner_uvs: vec![[[0.; 2]; 3]; 2],
        }
    }
    fn split() -> Mesh {
        let mut m = base();
        m.positions.push([0.5, 0., 0.]);
        m.triangles[0] = [0, 4, 2];
        m.triangles.push([4, 1, 2]);
        m.corner_uvs.push([[0.; 2]; 3]);
        m
    }
    fn compare(prepared: &PreparedValidation, m: &Mesh) {
        let (actual, _) = prepared.validate(m);
        assert_eq!(actual.is_ok(), crate::validate_mesh(m).is_ok(), "{m:?}");
    }
    #[test]
    fn actual_output_discovery_and_conservative_fallback() {
        let b = base();
        let p = PreparedValidation::new(&b).unwrap();
        let (r, s) = p.validate(&split());
        assert!(r.is_ok());
        assert!(!s.used_fallback);
        assert_eq!(s.changed_faces, 2);
        let mut m = split();
        m.corner_uvs[1][0][0] = f32::NAN;
        compare(&p, &m);
        let mut m = split();
        m.positions[4][0] = f32::INFINITY;
        compare(&p, &m);
        let mut m = base();
        m.positions[0][0] = 0.1;
        let (r, s) = p.validate(&m);
        assert!(r.is_ok());
        assert!(s.used_fallback);
        let mut m = base();
        m.triangles.pop();
        m.corner_uvs.pop();
        let (r, s) = p.validate(&m);
        assert!(r.is_err());
        assert!(s.used_fallback);
        let mut m = split();
        m.triangles[2] = m.triangles[1];
        compare(&p, &m);
        let mut m = base();
        m.triangles.clear();
        m.corner_uvs.clear();
        compare(&p, &m);
        assert_eq!(p.base, b);
    }
    #[test]
    fn arbitrary_corruption_matches_independent_full_oracle() {
        let p = PreparedValidation::new(&base()).unwrap();
        let mut seed = 0x19abfe37u32;
        for _ in 0..3000 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let mut m = split();
            let i = seed as usize % 3;
            let k = (seed as usize / 17) % 3;
            match (seed >> 16) % 10 {
                0 => m.triangles[i][k] = (seed / 7) % 8,
                1 => m.triangles[i].swap(0, 1),
                2 => m.positions[seed as usize % 5][k] = f32::from_bits(seed),
                3 => m.corner_uvs[i][k][0] = f32::from_bits(seed),
                4 => {
                    m.triangles
                        .push([(seed / 3) % 7, (seed / 11) % 7, (seed / 19) % 7]);
                    m.corner_uvs.push([[0.; 2]; 3]);
                }
                5 => m.triangles[i] = m.triangles[(i + 1) % 3],
                6 => {
                    m.triangles.remove(i);
                    m.corner_uvs.remove(i);
                }
                7 => m.positions.push([2.; 3]),
                8 => m.corner_uvs.pop().map(|_| ()).unwrap(),
                _ => m.positions[4] = m.positions[0],
            }
            compare(&p, &m);
        }
    }
    #[test]
    fn complete_fans_and_disconnected_components() {
        let mut b = base();
        b.positions
            .extend([[3., 0., 0.], [4., 0., 0.], [3., 1., 0.]]);
        b.triangles.push([4, 5, 6]);
        b.corner_uvs.push([[0.; 2]; 3]);
        let p = PreparedValidation::new(&b).unwrap();
        // A changed face joins a remote component at only one vertex: bow tie.
        let mut m = b.clone();
        m.triangles[2] = [0, 5, 6];
        compare(&p, &m);
        // Removing all incident faces from an original vertex must detect isolation.
        let mut m = b.clone();
        m.triangles[0] = [0, 4, 2];
        compare(&p, &m);
        let mut m = b.clone();
        m.triangles[2].swap(0, 1);
        compare(&p, &m);
        let empty = Mesh {
            positions: vec![],
            triangles: vec![],
            corner_uvs: vec![],
        };
        let p = PreparedValidation::new(&empty).unwrap();
        compare(&p, &base());
    }
}
