//! Dense contiguous CSR/flat-array indexed mesh view over `PolyMesh`.
//!
//! Built in a single deterministic `O(V + F)` pass (plus `O(E log E)` edge
//! canonicalization), this representation stores vertex positions, face
//! corners, vertex-to-face adjacency, and undirected edge-to-face incidence in
//! contiguous slices for cache-friendly traversal and geometry queries.

use crate::fast_hash::VertexLookup;
use crate::{FaceId, ModelError, PolyMesh, VertexId, cross, dot, invalid, unsupported};

/// Sentinel face index used in `DenseMesh::edge_faces` when an edge is on the
/// mesh boundary (incident to only one face).
pub const BOUNDARY_FACE: u32 = u32::MAX;

/// Contiguous, cache-friendly indexed view of a [`PolyMesh`].
#[derive(Clone, Debug, PartialEq)]
pub struct DenseMesh {
    /// Sorted dense vertex ID table (ascending by [`VertexId`]).
    pub vertex_ids: Vec<VertexId>,
    /// Contiguous vertex positions parallel to `vertex_ids`.
    pub positions: Vec<[f32; 3]>,
    /// Sorted dense face ID table (ascending by [`FaceId`]).
    pub face_ids: Vec<FaceId>,
    /// CSR offsets into `face_vertices` (`len == face_count() + 1`).
    pub face_offsets: Vec<u32>,
    /// Contiguous dense vertex indices per face corner.
    pub face_vertices: Vec<u32>,
    /// CSR offsets into `vertex_faces` (`len == vertex_count() + 1`).
    pub vertex_face_offsets: Vec<u32>,
    /// Contiguous incident dense face indices per vertex (ascending per vertex).
    pub vertex_faces: Vec<u32>,
    /// Canonical undirected edges `[min_v, max_v]`, sorted lexicographically.
    pub edge_endpoints: Vec<[u32; 2]>,
    /// Incident dense face indices per edge (`u32::MAX` for boundary slot).
    pub edge_faces: Vec<[u32; 2]>,
}

impl DenseMesh {
    /// Builds a contiguous dense indexed mesh view from a [`PolyMesh`].
    pub fn from_poly_mesh(mesh: &PolyMesh) -> Result<Self, ModelError> {
        let v_count = mesh.vertices.len();
        let f_count = mesh.faces.len();
        if v_count >= BOUNDARY_FACE as usize || f_count >= BOUNDARY_FACE as usize {
            return Err(invalid(
                "dense mesh vertex or face count exceeds u32 capacity",
            ));
        }

        let mut vertex_ids = Vec::with_capacity(v_count);
        let mut positions = Vec::with_capacity(v_count);
        for (&vid, &pos) in &mesh.vertices {
            vertex_ids.push(vid);
            positions.push(pos);
        }
        let vertex_map = VertexLookup::from_vertices(&mesh.vertices);

        let mut total_corners = 0usize;
        for face in mesh.faces.values() {
            total_corners = total_corners
                .checked_add(face.vertices.len())
                .ok_or_else(|| invalid("dense mesh corner count overflow"))?;
        }
        if total_corners > u32::MAX as usize {
            return Err(invalid("dense mesh corner count exceeds u32 capacity"));
        }

        let mut face_ids = Vec::with_capacity(f_count);
        let mut face_offsets = Vec::with_capacity(f_count + 1);
        face_offsets.push(0);
        let mut face_vertices = Vec::with_capacity(total_corners);
        let mut vertex_face_counts = vec![0u32; v_count];
        let mut half_edges: Vec<(u64, u32)> = Vec::with_capacity(total_corners);

        for (f_idx, (&fid, face)) in mesh.faces.iter().enumerate() {
            face_ids.push(fid);
            let face_start = face_vertices.len();
            for &vid in &face.vertices {
                let v_idx = vertex_map
                    .get(vid)
                    .ok_or_else(|| invalid("dense mesh face references missing vertex"))?;
                face_vertices.push(v_idx);
                vertex_face_counts[v_idx as usize] += 1;
            }
            let face_end = face_vertices.len();
            face_offsets.push(face_end as u32);

            let f_u32 = f_idx as u32;
            if face.hole_starts.is_empty() && face.hole_names.is_empty() {
                let n = face_end - face_start;
                if !(3..=64).contains(&n) {
                    return Err(unsupported("each profile boundary requires 3..64 corners"));
                }
                let ring = &face_vertices[face_start..face_end];
                for k in 0..n {
                    let ia = ring[k];
                    let ib = ring[if k + 1 == n { 0 } else { k + 1 }];
                    let (lo, hi) = if ia <= ib { (ia, ib) } else { (ib, ia) };
                    let packed = (u64::from(lo) << 32) | u64::from(hi);
                    half_edges.push((packed, f_u32));
                }
            } else {
                face.for_each_boundary_edge(|[va, vb]| {
                    let ia = vertex_map.get(va).unwrap();
                    let ib = vertex_map.get(vb).unwrap();
                    let (lo, hi) = if ia <= ib { (ia, ib) } else { (ib, ia) };
                    let packed = (u64::from(lo) << 32) | u64::from(hi);
                    half_edges.push((packed, f_u32));
                })?;
            }
        }

        // Build CSR vertex -> incident faces table in one linear scatter pass.
        let mut vertex_face_offsets = Vec::with_capacity(v_count + 1);
        let mut running = 0u32;
        vertex_face_offsets.push(0);
        for &count in &vertex_face_counts {
            running += count;
            vertex_face_offsets.push(running);
        }
        let mut vertex_faces = vec![0u32; total_corners];
        let mut cursor = vertex_face_offsets[..v_count].to_vec();
        for f_idx in 0..f_count {
            let start = face_offsets[f_idx] as usize;
            let end = face_offsets[f_idx + 1] as usize;
            let f_u32 = f_idx as u32;
            for &v_idx in &face_vertices[start..end] {
                let slot = cursor[v_idx as usize] as usize;
                vertex_faces[slot] = f_u32;
                cursor[v_idx as usize] += 1;
            }
        }

        // Canonicalize undirected edges and incident faces deterministically.
        half_edges.sort_unstable();
        let mut edge_endpoints = Vec::with_capacity(half_edges.len() / 2 + 1);
        let mut edge_faces = Vec::with_capacity(half_edges.len() / 2 + 1);
        let mut i = 0usize;
        while i < half_edges.len() {
            let packed = half_edges[i].0;
            let f0 = half_edges[i].1;
            let mut f1 = BOUNDARY_FACE;
            let mut j = i + 1;
            while j < half_edges.len() && half_edges[j].0 == packed {
                let fj = half_edges[j].1;
                if f1 == BOUNDARY_FACE && fj != f0 {
                    f1 = fj;
                }
                j += 1;
            }
            edge_endpoints.push([(packed >> 32) as u32, packed as u32]);
            edge_faces.push([f0, f1]);
            i = j;
        }

        Ok(Self {
            vertex_ids,
            positions,
            face_ids,
            face_offsets,
            face_vertices,
            vertex_face_offsets,
            vertex_faces,
            edge_endpoints,
            edge_faces,
        })
    }

    /// Number of vertices in the dense mesh.
    #[inline]
    pub fn vertex_count(&self) -> usize {
        self.vertex_ids.len()
    }

    /// Number of faces in the dense mesh.
    #[inline]
    pub fn face_count(&self) -> usize {
        self.face_ids.len()
    }

    /// Number of unique undirected edges in the dense mesh.
    #[inline]
    pub fn edge_count(&self) -> usize {
        self.edge_endpoints.len()
    }

    /// Dense vertex indices forming the corners of `face_idx`.
    #[inline]
    pub fn face_corners(&self, face_idx: usize) -> &[u32] {
        let start = self.face_offsets[face_idx] as usize;
        let end = self.face_offsets[face_idx + 1] as usize;
        &self.face_vertices[start..end]
    }

    /// Dense face indices incident to `vertex_idx` (sorted ascending).
    #[inline]
    pub fn incident_faces(&self, vertex_idx: usize) -> &[u32] {
        let start = self.vertex_face_offsets[vertex_idx] as usize;
        let end = self.vertex_face_offsets[vertex_idx + 1] as usize;
        &self.vertex_faces[start..end]
    }

    /// Looks up the dense vertex index for `id` via binary search.
    #[inline]
    pub fn vertex_index(&self, id: VertexId) -> Option<usize> {
        self.vertex_ids.binary_search(&id).ok()
    }

    /// Looks up the dense face index for `id` via binary search.
    #[inline]
    pub fn face_index(&self, id: FaceId) -> Option<usize> {
        self.face_ids.binary_search(&id).ok()
    }

    /// Axis-aligned bounding box `(min, max)` over all vertex positions, or
    /// `None` if the mesh has no vertices.
    pub fn bounds(&self) -> Option<([f32; 3], [f32; 3])> {
        let &first = self.positions.first()?;
        let mut min = first;
        let mut max = first;
        for &p in &self.positions[1..] {
            for k in 0..3 {
                min[k] = min[k].min(p[k]);
                max[k] = max[k].max(p[k]);
            }
        }
        Some((min, max))
    }

    /// Partitions faces into edge-connected components using flat Union-Find.
    ///
    /// Components are ordered by their smallest dense face index, and faces
    /// within each component are listed in ascending dense face index order.
    pub fn connected_components(&self) -> Vec<Vec<usize>> {
        let f_count = self.face_count();
        if f_count == 0 {
            return Vec::new();
        }
        let mut parent: Vec<u32> = (0..f_count as u32).collect();
        let mut rank = vec![0u8; f_count];

        fn find(parent: &mut [u32], mut x: u32) -> u32 {
            while parent[x as usize] != x {
                let p = parent[x as usize];
                parent[x as usize] = parent[p as usize];
                x = p;
            }
            x
        }

        for &[f0, f1] in &self.edge_faces {
            if f1 == BOUNDARY_FACE {
                continue;
            }
            let r0 = find(&mut parent, f0);
            let r1 = find(&mut parent, f1);
            if r0 != r1 {
                match rank[r0 as usize].cmp(&rank[r1 as usize]) {
                    std::cmp::Ordering::Less => parent[r0 as usize] = r1,
                    std::cmp::Ordering::Greater => parent[r1 as usize] = r0,
                    std::cmp::Ordering::Equal => {
                        parent[r1 as usize] = r0;
                        rank[r0 as usize] = rank[r0 as usize].saturating_add(1);
                    }
                }
            }
        }

        let mut root_to_comp = vec![BOUNDARY_FACE; f_count];
        let mut components: Vec<Vec<usize>> = Vec::new();
        for f_idx in 0..f_count {
            let root = find(&mut parent, f_idx as u32) as usize;
            let comp_idx = if root_to_comp[root] == BOUNDARY_FACE {
                let id = components.len() as u32;
                root_to_comp[root] = id;
                components.push(Vec::new());
                id as usize
            } else {
                root_to_comp[root] as usize
            };
            components[comp_idx].push(f_idx);
        }
        components
    }

    /// Returns all canonical undirected boundary edges (edges with only one
    /// incident face) in ascending lexicographical order.
    pub fn boundary_edges(&self) -> Vec<[u32; 2]> {
        self.edge_endpoints
            .iter()
            .zip(&self.edge_faces)
            .filter_map(|(&endpoints, &faces)| (faces[1] == BOUNDARY_FACE).then_some(endpoints))
            .collect()
    }

    /// Computes total surface area and signed volume `(area, signed_volume)` in
    /// `f64` precision via fan triangulation of each face's dense corners.
    pub fn surface_area_and_signed_volume(&self) -> (f64, f64) {
        let mut area = 0.0f64;
        let mut volume6 = 0.0f64;
        for face_idx in 0..self.face_count() {
            let corners = self.face_corners(face_idx);
            if corners.len() < 3 {
                continue;
            }
            let p0 = self.positions[corners[0] as usize].map(f64::from);
            for i in 1..corners.len() - 1 {
                let pi = self.positions[corners[i] as usize].map(f64::from);
                let pj = self.positions[corners[i + 1] as usize].map(f64::from);
                let e1 = [pi[0] - p0[0], pi[1] - p0[1], pi[2] - p0[2]];
                let e2 = [pj[0] - p0[0], pj[1] - p0[1], pj[2] - p0[2]];
                let c = cross(e1, e2);
                area += 0.5 * dot(c, c).sqrt();
                volume6 += dot(p0, c);
            }
        }
        (area, volume6 / 6.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Primitive, add_face, add_vertex, primitive_mesh, rebuild_edges};
    use std::collections::{BTreeMap, BTreeSet};

    fn make_box(size: [f32; 3], offset: [f32; 3]) -> PolyMesh {
        let mut m = PolyMesh::default();
        primitive_mesh(&mut m, &Primitive::Box { size }).unwrap();
        rebuild_edges(&mut m).unwrap();
        for pos in m.vertices.values_mut() {
            for k in 0..3 {
                pos[k] += offset[k];
            }
        }
        m
    }

    fn make_holed_sheet() -> PolyMesh {
        // 3x3 unit quad grid on z = 0 with the center quad (1, 1) removed.
        let mut m = PolyMesh::default();
        let mut grid = [[VertexId(0); 4]; 4];
        for (y, row) in grid.iter_mut().enumerate() {
            for (x, cell) in row.iter_mut().enumerate() {
                *cell = add_vertex(&mut m, [x as f32, y as f32, 0.0]).unwrap();
            }
        }
        for y in 0..3 {
            for x in 0..3 {
                if x == 1 && y == 1 {
                    continue;
                }
                add_face(
                    &mut m,
                    vec![
                        grid[y][x],
                        grid[y][x + 1],
                        grid[y + 1][x + 1],
                        grid[y + 1][x],
                    ],
                    vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
                    0,
                )
                .unwrap();
            }
        }
        rebuild_edges(&mut m).unwrap();
        m
    }

    fn append_mesh(dst: &mut PolyMesh, src: &PolyMesh) {
        let mut remap = BTreeMap::new();
        for (&old_v, &pos) in &src.vertices {
            let new_v = add_vertex(dst, pos).unwrap();
            remap.insert(old_v, new_v);
        }
        for face in src.faces.values() {
            let verts = face.vertices.iter().map(|v| remap[v]).collect();
            add_face(dst, verts, face.corner_uvs.clone(), face.material).unwrap();
        }
        rebuild_edges(dst).unwrap();
    }

    fn verify_poly_mesh_correspondence(mesh: &PolyMesh, dense: &DenseMesh) {
        assert_eq!(dense.vertex_count(), mesh.vertices.len());
        assert_eq!(dense.face_count(), mesh.faces.len());
        assert_eq!(dense.edge_count(), mesh.edges.len());

        // Vertex IDs strictly sorted and lookup matches positions.
        for (&vid, &pos) in &mesh.vertices {
            let idx = dense.vertex_index(vid).expect("vertex must exist");
            assert_eq!(dense.vertex_ids[idx], vid);
            assert_eq!(dense.positions[idx], pos);
        }
        assert_eq!(dense.vertex_index(VertexId(u64::MAX)), None);

        // Face IDs strictly sorted and corners match PolyFace::vertices.
        for (&fid, face) in &mesh.faces {
            let f_idx = dense.face_index(fid).expect("face must exist");
            assert_eq!(dense.face_ids[f_idx], fid);
            let mapped: Vec<VertexId> = dense
                .face_corners(f_idx)
                .iter()
                .map(|&vi| dense.vertex_ids[vi as usize])
                .collect();
            assert_eq!(mapped, face.vertices);
        }
        assert_eq!(dense.face_index(FaceId(u64::MAX)), None);

        // Incident faces match exact PolyMesh vertex-to-face incidence.
        let mut expected_inc: BTreeMap<VertexId, Vec<FaceId>> = BTreeMap::new();
        for (&fid, face) in &mesh.faces {
            for &vid in &face.vertices {
                expected_inc.entry(vid).or_default().push(fid);
            }
        }
        for (&vid, expected_faces) in &expected_inc {
            let v_idx = dense.vertex_index(vid).unwrap();
            let got: Vec<FaceId> = dense
                .incident_faces(v_idx)
                .iter()
                .map(|&fi| dense.face_ids[fi as usize])
                .collect();
            assert_eq!(&got, expected_faces);
        }

        // Undirected edge set matches PolyMesh edges exactly.
        let expected_edges: BTreeSet<[VertexId; 2]> = mesh
            .edges
            .values()
            .map(|e| crate::key(e.vertices))
            .collect();
        let dense_edges: BTreeSet<[VertexId; 2]> = dense
            .edge_endpoints
            .iter()
            .map(|&[a, b]| [dense.vertex_ids[a as usize], dense.vertex_ids[b as usize]])
            .collect();
        assert_eq!(dense_edges, expected_edges);
    }

    #[test]
    fn closed_manifold_box_correspondence_and_metrics() {
        let mesh = make_box([2.0, 3.0, 4.0], [1.0, -2.0, 0.5]);
        let dense = DenseMesh::from_poly_mesh(&mesh).unwrap();
        verify_poly_mesh_correspondence(&mesh, &dense);

        assert_eq!(dense.vertex_count(), 8);
        assert_eq!(dense.face_count(), 6);
        assert_eq!(dense.edge_count(), 12);
        assert!(dense.boundary_edges().is_empty());

        let (min, max) = dense.bounds().unwrap();
        assert_eq!(min, [0.0, -3.5, -1.5]);
        assert_eq!(max, [2.0, -0.5, 2.5]);

        let comps = dense.connected_components();
        assert_eq!(comps, vec![vec![0, 1, 2, 3, 4, 5]]);

        // Every vertex of a box has 3 incident faces.
        for v in 0..dense.vertex_count() {
            assert_eq!(dense.incident_faces(v).len(), 3);
        }

        let (area, volume) = dense.surface_area_and_signed_volume();
        assert!((area - 52.0).abs() < 1e-9, "expected area 52, got {area}");
        assert!(
            (volume - 24.0).abs() < 1e-9,
            "expected signed volume 24, got {volume}"
        );
    }

    #[test]
    fn holed_open_sheet_boundary_edges_and_metrics() {
        let mesh = make_holed_sheet();
        let dense = DenseMesh::from_poly_mesh(&mesh).unwrap();
        verify_poly_mesh_correspondence(&mesh, &dense);

        assert_eq!(dense.vertex_count(), 16);
        assert_eq!(dense.face_count(), 8);
        assert_eq!(dense.edge_count(), 24);

        // 12 outer perimeter edges + 4 inner hole edges = 16 boundary edges.
        let boundary = dense.boundary_edges();
        assert_eq!(boundary.len(), 16);
        assert!(boundary.windows(2).all(|w| w[0] < w[1]));

        let (min, max) = dense.bounds().unwrap();
        assert_eq!(min, [0.0, 0.0, 0.0]);
        assert_eq!(max, [3.0, 3.0, 0.0]);

        let comps = dense.connected_components();
        assert_eq!(comps.len(), 1);
        assert_eq!(comps[0], (0..8).collect::<Vec<_>>());

        let (area, volume) = dense.surface_area_and_signed_volume();
        assert!((area - 8.0).abs() < 1e-9, "expected area 8, got {area}");
        assert!(volume.abs() < 1e-9, "expected volume 0, got {volume}");
    }

    #[test]
    fn multi_component_mesh_components_bounds_and_metrics() {
        let mut mesh = make_box([1.0, 1.0, 1.0], [0.0, 0.0, 0.0]);
        let second = make_box([2.0, 2.0, 2.0], [10.0, 0.0, 0.0]);
        append_mesh(&mut mesh, &second);

        let dense = DenseMesh::from_poly_mesh(&mesh).unwrap();
        verify_poly_mesh_correspondence(&mesh, &dense);

        assert_eq!(dense.vertex_count(), 16);
        assert_eq!(dense.face_count(), 12);
        assert_eq!(dense.edge_count(), 24);
        assert!(dense.boundary_edges().is_empty());

        let comps = dense.connected_components();
        assert_eq!(comps.len(), 2);
        assert_eq!(comps[0], vec![0, 1, 2, 3, 4, 5]);
        assert_eq!(comps[1], vec![6, 7, 8, 9, 10, 11]);

        let (min, max) = dense.bounds().unwrap();
        assert_eq!(min, [-0.5, -1.0, -1.0]);
        assert_eq!(max, [11.0, 1.0, 1.0]);

        let (area, volume) = dense.surface_area_and_signed_volume();
        assert!((area - 30.0).abs() < 1e-9, "expected area 30, got {area}");
        assert!(
            (volume - 9.0).abs() < 1e-9,
            "expected volume 9, got {volume}"
        );
    }

    #[test]
    fn empty_mesh_and_missing_vertex_error() {
        let empty = PolyMesh::default();
        let dense = DenseMesh::from_poly_mesh(&empty).unwrap();
        assert_eq!(dense.vertex_count(), 0);
        assert_eq!(dense.face_count(), 0);
        assert_eq!(dense.edge_count(), 0);
        assert_eq!(dense.bounds(), None);
        assert!(dense.connected_components().is_empty());
        assert!(dense.boundary_edges().is_empty());
        assert_eq!(dense.surface_area_and_signed_volume(), (0.0, 0.0));

        let mut broken = PolyMesh::default();
        add_face(
            &mut broken,
            vec![VertexId(1), VertexId(2), VertexId(3)],
            vec![[0., 0.]; 3],
            0,
        )
        .unwrap();
        assert!(DenseMesh::from_poly_mesh(&broken).is_err());
    }
}
