//! Localized, exact represented-f32 contact and topology verifier for QEM/quad-aware
//! edge collapses. Preserves the exact validation, self-intersection, and orientation
//! guarantees of `spatial::ValidatedContactSurface` and `mesh_core::validate_mesh_with`
//! while checking only the affected 1-ring against AABB-overlapping triangles.
use super::*;
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};

#[derive(Default)]
pub(super) struct FastHasher(u64);

impl Hasher for FastHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0.rotate_left(5) ^ u64::from(b)).wrapping_mul(0x517cc1b727220a95);
        }
    }

    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.0 = (self.0.rotate_left(5) ^ i).wrapping_mul(0x517cc1b727220a95);
    }

    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.write_u64(i as u64);
    }
}

pub(super) type FastBuildHasher = BuildHasherDefault<FastHasher>;
pub(super) type FastHashMap<K, V> = HashMap<K, V, FastBuildHasher>;
pub(super) type FastHashSet<K> = HashSet<K, FastBuildHasher>;

#[derive(Clone, Copy)]
pub(super) struct LocalTri {
    pub(super) vertices: [VertexId; 3],
    pub(super) raw: [[f32; 3]; 3],
    pub(super) p: [[f64; 3]; 3],
    pub(super) bounds: [f32; 6],
    pub(super) normal: [f64; 3],
    pub(super) normal_mag: [f64; 3],
    pub(super) dom_axis: u8,
}

impl LocalTri {
    pub(super) fn new(vertices: [VertexId; 3], raw: [[f32; 3]; 3]) -> Self {
        let p = raw.map(|v| v.map(f64::from));
        let bounds = [
            raw[0][0].min(raw[1][0]).min(raw[2][0]),
            raw[0][1].min(raw[1][1]).min(raw[2][1]),
            raw[0][2].min(raw[1][2]).min(raw[2][2]),
            raw[0][0].max(raw[1][0]).max(raw[2][0]),
            raw[0][1].max(raw[1][1]).max(raw[2][1]),
            raw[0][2].max(raw[1][2]).max(raw[2][2]),
        ];
        let (normal, normal_mag) = cross_with_mag(sub64(p[1], p[0]), sub64(p[2], p[0]));
        let abs_n = normal.map(f64::abs);
        let mut dom_axis = 0u8;
        if abs_n[1].total_cmp(&abs_n[dom_axis as usize]).is_ge() {
            dom_axis = 1;
        }
        if abs_n[2].total_cmp(&abs_n[dom_axis as usize]).is_ge() {
            dom_axis = 2;
        }
        Self {
            vertices,
            raw,
            p,
            bounds,
            normal,
            normal_mag,
            dom_axis,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct TriSlots {
    slots: [usize; 2],
    len: u8,
}

#[derive(Clone, Copy, Default)]
struct DirCount {
    asc: u8,
    desc: u8,
}

#[derive(Clone)]
enum FaceSlotMap {
    Dense(Vec<TriSlots>),
    Sparse(BTreeMap<FaceId, TriSlots>),
}

impl FaceSlotMap {
    fn for_mesh(mesh: &PolyMesh) -> Self {
        let max_fid = mesh.faces.keys().map(|id| id.0).max().unwrap_or(0);
        let limit = (mesh.faces.len() as u64)
            .saturating_mul(4)
            .saturating_add(256);
        if max_fid <= limit && max_fid < 1_000_000 {
            Self::Dense(vec![TriSlots::default(); max_fid as usize + 1])
        } else {
            Self::Sparse(BTreeMap::new())
        }
    }

    #[inline]
    fn get(&self, face: FaceId) -> Option<&TriSlots> {
        match self {
            Self::Dense(v) => v.get(face.0 as usize).filter(|ts| ts.len > 0),
            Self::Sparse(m) => m.get(&face),
        }
    }

    #[inline]
    fn get_mut(&mut self, face: FaceId) -> Option<&mut TriSlots> {
        match self {
            Self::Dense(v) => v.get_mut(face.0 as usize).filter(|ts| ts.len > 0),
            Self::Sparse(m) => m.get_mut(&face),
        }
    }

    #[inline]
    fn insert(&mut self, face: FaceId, ts: TriSlots) {
        match self {
            Self::Dense(v) => v[face.0 as usize] = ts,
            Self::Sparse(m) => {
                m.insert(face, ts);
            }
        }
    }

    #[inline]
    fn remove(&mut self, face: FaceId) -> Option<TriSlots> {
        match self {
            Self::Dense(v) => {
                let entry = v.get_mut(face.0 as usize)?;
                let old = *entry;
                *entry = TriSlots::default();
                (old.len > 0).then_some(old)
            }
            Self::Sparse(m) => m.remove(&face),
        }
    }
}

const GRID_THRESHOLD: usize = 128;
const GRID_MAX_CELLS_PER_TRI: usize = 64;
const OVERFLOW_MARKER: u8 = u8::MAX;

#[derive(Clone)]
struct SpatialGrid {
    origin: [f32; 3],
    inv_cell: [f32; 3],
    dims: [usize; 3],
    cells: Vec<Vec<u32>>,
    overflow: Vec<u32>,
    /// Per triangle slot: `[ix0, iy0, iz0, ix1, iy1, iz1]`, or `[u8::MAX; 6]` if in `overflow`.
    ranges: Vec<[u8; 6]>,
}

impl SpatialGrid {
    fn new(bounds: &[[f32; 6]]) -> Option<Self> {
        if bounds.len() < GRID_THRESHOLD {
            return None;
        }
        let mut gmin = [f32::INFINITY; 3];
        let mut gmax = [f32::NEG_INFINITY; 3];
        for b in bounds {
            for k in 0..3 {
                gmin[k] = gmin[k].min(b[k]);
                gmax[k] = gmax[k].max(b[k + 3]);
            }
        }
        if !gmin.iter().chain(&gmax).all(|v| v.is_finite()) {
            return None;
        }

        let base_dim = ((bounds.len() as f64).cbrt() * 1.25)
            .round()
            .clamp(4.0, 24.0) as usize;
        let mut origin = [0.0f32; 3];
        let mut inv_cell = [0.0f32; 3];
        let mut dims = [1usize; 3];
        for k in 0..3 {
            let span = gmax[k] - gmin[k];
            if !span.is_finite() || span <= 1e-6 {
                origin[k] = gmin[k];
                inv_cell[k] = 0.0;
                dims[k] = 1;
            } else {
                let pad = span * 0.1;
                let lo = gmin[k] - pad;
                let hi = gmax[k] + pad;
                let full = hi - lo;
                let ic = (base_dim as f32) / full;
                if full.is_finite() && full > 0.0 && ic.is_finite() && ic > 0.0 {
                    origin[k] = lo;
                    inv_cell[k] = ic;
                    dims[k] = base_dim;
                } else {
                    origin[k] = gmin[k];
                    inv_cell[k] = 0.0;
                    dims[k] = 1;
                }
            }
        }

        let total_cells = dims[0] * dims[1] * dims[2];
        let mut grid = Self {
            origin,
            inv_cell,
            dims,
            cells: vec![Vec::new(); total_cells],
            overflow: Vec::new(),
            ranges: Vec::with_capacity(bounds.len()),
        };
        for (slot, &b) in bounds.iter().enumerate() {
            let range = grid.bounds_to_range(b);
            grid.ranges.push(range);
            grid.insert_into_cells(slot as u32, range);
        }
        Some(grid)
    }

    #[inline]
    fn coord(&self, val: f32, axis: usize) -> u8 {
        let dim = self.dims[axis];
        if dim <= 1 {
            return 0;
        }
        let max_idx = (dim - 1) as f32;
        let scaled = (val - self.origin[axis]) * self.inv_cell[axis];
        if scaled <= 0.0 || scaled.is_nan() {
            0
        } else if scaled >= max_idx {
            (dim - 1) as u8
        } else {
            scaled as u8
        }
    }

    #[inline]
    fn query_range(&self, b: [f32; 6]) -> [u8; 6] {
        let x0 = self.coord(b[0], 0);
        let y0 = self.coord(b[1], 1);
        let z0 = self.coord(b[2], 2);
        let x1 = self.coord(b[3], 0).max(x0);
        let y1 = self.coord(b[4], 1).max(y0);
        let z1 = self.coord(b[5], 2).max(z0);
        [x0, y0, z0, x1, y1, z1]
    }

    #[inline]
    fn bounds_to_range(&self, b: [f32; 6]) -> [u8; 6] {
        let r = self.query_range(b);
        let count = (usize::from(r[3] - r[0]) + 1)
            * (usize::from(r[4] - r[1]) + 1)
            * (usize::from(r[5] - r[2]) + 1);
        if count > GRID_MAX_CELLS_PER_TRI {
            [OVERFLOW_MARKER; 6]
        } else {
            r
        }
    }

    fn insert_into_cells(&mut self, slot: u32, r: [u8; 6]) {
        if r[0] == OVERFLOW_MARKER {
            self.overflow.push(slot);
            return;
        }
        let [nx, ny, _] = self.dims;
        for iz in usize::from(r[2])..=usize::from(r[5]) {
            let z_off = iz * ny;
            for iy in usize::from(r[1])..=usize::from(r[4]) {
                let row_off = (z_off + iy) * nx;
                for ix in usize::from(r[0])..=usize::from(r[3]) {
                    self.cells[row_off + ix].push(slot);
                }
            }
        }
    }

    fn remove_from_cells(&mut self, slot: u32, r: [u8; 6]) {
        if r[0] == OVERFLOW_MARKER {
            if let Some(pos) = self.overflow.iter().position(|&s| s == slot) {
                self.overflow.swap_remove(pos);
            }
            return;
        }
        let [nx, ny, _] = self.dims;
        for iz in usize::from(r[2])..=usize::from(r[5]) {
            let z_off = iz * ny;
            for iy in usize::from(r[1])..=usize::from(r[4]) {
                let row_off = (z_off + iy) * nx;
                for ix in usize::from(r[0])..=usize::from(r[3]) {
                    let cell = &mut self.cells[row_off + ix];
                    if let Some(pos) = cell.iter().position(|&s| s == slot) {
                        cell.swap_remove(pos);
                    }
                }
            }
        }
    }

    fn relabel_in_cells(&mut self, old_slot: u32, new_slot: u32, r: [u8; 6]) {
        if r[0] == OVERFLOW_MARKER {
            if let Some(entry) = self.overflow.iter_mut().find(|s| **s == old_slot) {
                *entry = new_slot;
            }
            return;
        }
        let [nx, ny, _] = self.dims;
        for iz in usize::from(r[2])..=usize::from(r[5]) {
            let z_off = iz * ny;
            for iy in usize::from(r[1])..=usize::from(r[4]) {
                let row_off = (z_off + iy) * nx;
                for ix in usize::from(r[0])..=usize::from(r[3]) {
                    let cell = &mut self.cells[row_off + ix];
                    if let Some(entry) = cell.iter_mut().find(|s| **s == old_slot) {
                        *entry = new_slot;
                    }
                }
            }
        }
    }

    fn swap_remove_slot(&mut self, slot: usize) {
        let last = self.ranges.len() - 1;
        let removed_range = self.ranges.swap_remove(slot);
        self.remove_from_cells(slot as u32, removed_range);
        if slot != last {
            let moved_range = self.ranges[slot];
            self.relabel_in_cells(last as u32, slot as u32, moved_range);
        }
    }

    fn update_slot(&mut self, slot: usize, new_bounds: [f32; 6]) {
        let new_range = self.bounds_to_range(new_bounds);
        let old_range = self.ranges[slot];
        if new_range == old_range {
            return;
        }
        self.remove_from_cells(slot as u32, old_range);
        self.ranges[slot] = new_range;
        self.insert_into_cells(slot as u32, new_range);
    }
}

#[derive(Clone)]
pub(super) struct LocalSurface {
    bounds: Vec<[f32; 6]>,
    tris: Vec<LocalTri>,
    slot_faces: Vec<FaceId>,
    face_slots: FaceSlotMap,
    tri_edges: FastHashMap<[VertexId; 2], DirCount>,
    grid: Option<SpatialGrid>,
    marks: Vec<u32>,
    mark_gen: u32,
    overlap_scratch: Vec<usize>,
    link_av: Vec<VertexId>,
    link_bv: Vec<VertexId>,
    link_ae: Vec<[VertexId; 2]>,
    link_be: Vec<[VertexId; 2]>,
    link_opposite: Vec<VertexId>,
    tri_keys_scratch: Vec<[VertexId; 3]>,
    dirty_verts_scratch: Vec<VertexId>,
    fan_pairs_scratch: Vec<[VertexId; 2]>,
    affected_verts_scratch: Vec<([VertexId; 4], u8)>,
}

pub(super) struct ModifiedFacePlan {
    pub(super) face: FaceId,
    pub(super) kept_indices: [usize; 4],
    pub(super) vertices: [VertexId; 4],
    pub(super) len: u8,
    pub(super) quad_diagonal: Option<QuadDiagonal>,
    pub(super) new_tris: [LocalTri; 2],
    pub(super) new_tris_len: u8,
}

pub(super) struct CollapsePlan {
    pub(super) ends: [VertexId; 2],
    pub(super) position: [f32; 3],
    pub(super) value: Corner,
    pub(super) affected_faces: Vec<FaceId>,
    pub(super) removed_faces: Vec<FaceId>,
    pub(super) modified_faces: Vec<ModifiedFacePlan>,
    pub(super) edge_deltas: Vec<([VertexId; 2], i32)>,
    pub(super) tri_edge_deltas: Vec<([VertexId; 2], i8, i8)>,
    pub(super) new_triangle_count: usize,
}

impl CollapsePlan {
    pub(super) fn empty() -> Self {
        Self {
            ends: [VertexId(0), VertexId(0)],
            position: [0.0; 3],
            value: ([0.0; 2], None, None, 0, FaceShading::Flat),
            affected_faces: Vec::with_capacity(16),
            removed_faces: Vec::with_capacity(4),
            modified_faces: Vec::with_capacity(16),
            edge_deltas: Vec::with_capacity(64),
            tri_edge_deltas: Vec::with_capacity(64),
            new_triangle_count: 0,
        }
    }

    pub(super) fn zero() -> Self {
        Self {
            ends: [VertexId(0), VertexId(0)],
            position: [0.0; 3],
            value: ([0.0; 2], None, None, 0, FaceShading::Flat),
            affected_faces: Vec::new(),
            removed_faces: Vec::new(),
            modified_faces: Vec::new(),
            edge_deltas: Vec::new(),
            tri_edge_deltas: Vec::new(),
            new_triangle_count: 0,
        }
    }
}

impl LocalSurface {
    pub(super) fn from_mesh(mesh: &PolyMesh) -> Result<Self, ModelError> {
        let cap = mesh.faces.len();
        let mut bounds = Vec::with_capacity(cap);
        let mut tris = Vec::with_capacity(cap);
        let mut slot_faces = Vec::with_capacity(cap);
        let mut face_slots = FaceSlotMap::for_mesh(mesh);
        let mut tri_edges: FastHashMap<[VertexId; 2], DirCount> =
            FastHashMap::with_capacity_and_hasher(
                mesh.edges.len().max(cap),
                FastBuildHasher::default(),
            );
        for (&id, f) in &mesh.faces {
            let mut ts = TriSlots::default();
            for t in face_triangles(mesh, f)? {
                let vertices = t.map(|k| f.vertices[k]);
                let raw = vertices.map(|v| mesh.vertices[&v]);
                let lt = LocalTri::new(vertices, raw);
                let slot = tris.len();
                bounds.push(lt.bounds);
                tris.push(lt);
                slot_faces.push(id);
                ts.slots[ts.len as usize] = slot;
                ts.len += 1;
                for k in 0..3 {
                    let u = vertices[k];
                    let v = vertices[(k + 1) % 3];
                    let entry = tri_edges.entry(key([u, v])).or_default();
                    if u < v {
                        entry.asc += 1;
                    } else {
                        entry.desc += 1;
                    }
                }
            }
            face_slots.insert(id, ts);
        }
        let grid = SpatialGrid::new(&bounds);
        let marks = vec![0u32; tris.len()];
        Ok(Self {
            bounds,
            tris,
            slot_faces,
            face_slots,
            tri_edges,
            grid,
            marks,
            mark_gen: 0,
            overlap_scratch: Vec::with_capacity(64),
            link_av: Vec::with_capacity(16),
            link_bv: Vec::with_capacity(16),
            link_ae: Vec::with_capacity(16),
            link_be: Vec::with_capacity(16),
            link_opposite: Vec::with_capacity(4),
            tri_keys_scratch: Vec::with_capacity(32),
            dirty_verts_scratch: Vec::with_capacity(32),
            fan_pairs_scratch: Vec::with_capacity(16),
            affected_verts_scratch: Vec::with_capacity(16),
        })
    }

    #[inline]
    pub(super) fn triangle_count(&self) -> usize {
        self.tris.len()
    }

    #[inline]
    fn face_tri_count(&self, face: FaceId) -> usize {
        self.face_slots.get(face).unwrap().len as usize
    }

    #[inline]
    fn face_slots_slice(&self, face: FaceId) -> &[usize] {
        let ts = self.face_slots.get(face).unwrap();
        &ts.slots[..ts.len as usize]
    }

    fn next_mark_gen(&mut self) -> u32 {
        if self.mark_gen == u32::MAX {
            self.marks.fill(0);
            self.mark_gen = 1;
        } else {
            self.mark_gen += 1;
        }
        self.mark_gen
    }

    fn swap_remove_slot(&mut self, slot: usize) {
        let last = self.tris.len() - 1;
        if let Some(grid) = &mut self.grid {
            grid.swap_remove_slot(slot);
        }
        self.bounds.swap_remove(slot);
        self.tris.swap_remove(slot);
        self.slot_faces.swap_remove(slot);
        self.marks.swap_remove(slot);
        if slot != last {
            let moved_face = self.slot_faces[slot];
            let ts = self.face_slots.get_mut(moved_face).unwrap();
            for s in &mut ts.slots[..ts.len as usize] {
                if *s == last {
                    *s = slot;
                    break;
                }
            }
        }
    }

    fn remove_face(&mut self, face: FaceId) {
        let Some(ts) = self.face_slots.remove(face) else {
            return;
        };
        // Remove higher slot index first so swap_remove cannot shift the other slot.
        let mut slots = [ts.slots[0], ts.slots[1]];
        let len = ts.len as usize;
        if len == 2 && slots[0] < slots[1] {
            slots.swap(0, 1);
        }
        for &slot in &slots[..len] {
            self.swap_remove_slot(slot);
        }
    }

    fn update_face(&mut self, face: FaceId, new_tris: &[LocalTri]) {
        let ts = *self.face_slots.get(face).unwrap();
        let old_len = ts.len as usize;
        let new_len = new_tris.len();
        if old_len == new_len {
            for (i, &lt) in new_tris.iter().enumerate() {
                let slot = ts.slots[i];
                self.bounds[slot] = lt.bounds;
                self.tris[slot] = lt;
                if let Some(grid) = &mut self.grid {
                    grid.update_slot(slot, lt.bounds);
                }
            }
        } else {
            // Quad shrank to triangle (2 -> 1).
            let keep_slot = ts.slots[0];
            let drop_slot = ts.slots[1];
            self.bounds[keep_slot] = new_tris[0].bounds;
            self.tris[keep_slot] = new_tris[0];
            if let Some(grid) = &mut self.grid {
                grid.update_slot(keep_slot, new_tris[0].bounds);
            }
            self.face_slots.insert(
                face,
                TriSlots {
                    slots: [keep_slot, 0],
                    len: 1,
                },
            );
            self.swap_remove_slot(drop_slot);
        }
    }

    pub(super) fn apply_plan(&mut self, plan: &CollapsePlan) {
        for &fid in &plan.removed_faces {
            self.remove_face(fid);
        }
        for mf in &plan.modified_faces {
            self.update_face(mf.face, &mf.new_tris[..mf.new_tris_len as usize]);
        }
        for &(k, d_asc, d_desc) in &plan.tri_edge_deltas {
            let cur = self.tri_edges.get(&k).copied().unwrap_or_default();
            let n_asc = (i16::from(cur.asc) + i16::from(d_asc)) as u8;
            let n_desc = (i16::from(cur.desc) + i16::from(d_desc)) as u8;
            if n_asc == 0 && n_desc == 0 {
                self.tri_edges.remove(&k);
            } else {
                self.tri_edges.insert(
                    k,
                    DirCount {
                        asc: n_asc,
                        desc: n_desc,
                    },
                );
            }
        }
    }
}

/// Evaluate a candidate collapse locally in O(deg) using the uniform 3D spatial grid
/// without cloning `PolyMesh` or building a BVH. Preserves exact rejection precedence
/// of original `collapse()`.
#[allow(clippy::too_many_arguments)]
pub(super) fn evaluate_collapse(
    m: &PolyMesh,
    c: &Candidate,
    value: Corner,
    incident: &BTreeMap<VertexId, Vec<FaceId>>,
    edge_counts: &FastHashMap<[VertexId; 2], usize>,
    local: &mut LocalSurface,
    link_cache: &mut FastHashMap<EdgeId, bool>,
    plan: &mut CollapsePlan,
) -> Result<(), Rejection> {
    let [a, b] = c.ends;
    merge_sorted_faces_into(&incident[&a], &incident[&b], &mut plan.affected_faces);

    // 1. Exact simplicial link condition on physical triangles (cached per edge per pass).
    let link_ok = if let Some(&cached) = link_cache.get(&c.edge) {
        cached
    } else {
        let ok = check_link_local(local, &plan.affected_faces, a, b);
        link_cache.insert(c.edge, ok);
        ok
    };
    if !link_ok {
        return Err(Rejection::TopologyLink);
    }

    // 2. Map affected faces (b -> a), deduplicate consecutive vertices, reject duplicate vertices.
    plan.removed_faces.clear();
    plan.modified_faces.clear();
    local.affected_verts_scratch.clear();
    let mut removed_aff_indices = [0usize; 8];
    let mut removed_aff_len = 0usize;
    let mut removed_aff_overflow = Vec::new();
    for (ai, &fid) in plan.affected_faces.iter().enumerate() {
        let old = &m.faces[&fid];
        let olen = old.vertices.len();
        let mut orig_verts = [VertexId(0); 4];
        let mut mapped = [VertexId(0); 4];
        for (i, &v) in old.vertices.iter().enumerate() {
            orig_verts[i] = v;
            mapped[i] = if v == b { a } else { v };
        }
        local.affected_verts_scratch.push((orig_verts, olen as u8));
        let mut kept_indices = [0usize; 4];
        let mut vertices = [VertexId(0); 4];
        let mut klen = 0usize;
        for i in 0..olen {
            let prev = if i == 0 { olen - 1 } else { i - 1 };
            if mapped[i] != mapped[prev] {
                kept_indices[klen] = i;
                vertices[klen] = mapped[i];
                klen += 1;
            }
        }
        if klen < 3 {
            plan.removed_faces.push(fid);
            if removed_aff_len < 8 {
                removed_aff_indices[removed_aff_len] = ai;
                removed_aff_len += 1;
            } else {
                removed_aff_overflow.push(ai);
            }
            continue;
        }
        for i in 0..klen {
            for j in (i + 1)..klen {
                if vertices[i] == vertices[j] {
                    return Err(Rejection::TopologyLink);
                }
            }
        }
        let quad_diagonal = if klen == 3 {
            None
        } else if old.quad_diagonal.is_some() {
            old.quad_diagonal
        } else {
            let v0 = orig_verts[0];
            let v2 = orig_verts[2];
            let slots = local.face_slots_slice(fid);
            let is_zero_two = slots.iter().all(|&s| {
                let tv = &local.tris[s].vertices;
                tv.contains(&v0) && tv.contains(&v2)
            });
            Some(if is_zero_two {
                QuadDiagonal::ZeroTwo
            } else {
                QuadDiagonal::OneThree
            })
        };
        let dummy = LocalTri {
            vertices: [VertexId(0); 3],
            raw: [[0.0; 3]; 3],
            p: [[0.0; 3]; 3],
            bounds: [0.0; 6],
            normal: [0.0; 3],
            normal_mag: [0.0; 3],
            dom_axis: 0,
        };
        plan.modified_faces.push(ModifiedFacePlan {
            face: fid,
            kept_indices,
            vertices,
            len: klen as u8,
            quad_diagonal,
            new_tris: [dummy, dummy],
            new_tris_len: 0,
        });
    }

    // 3. Pruned-vertex check: survivor `a` and every non-`b` vertex of a removed face
    // must remain referenced by at least one surviving face.
    if plan.modified_faces.is_empty() {
        return Err(Rejection::TopologyLink);
    }
    for &ai in removed_aff_indices[..removed_aff_len]
        .iter()
        .chain(&removed_aff_overflow)
    {
        let (verts, vlen) = local.affected_verts_scratch[ai];
        for &v in &verts[..vlen as usize] {
            if v == a || v == b {
                continue;
            }
            if incident[&v]
                .iter()
                .all(|f| plan.removed_faces.binary_search(f).is_ok())
            {
                return Err(Rejection::TopologyLink);
            }
        }
    }

    // 4. Local polygon boundary edge deltas, next_id overflow (Validation), Euler & boundary count (TopologyLink).
    plan.edge_deltas.clear();
    for &(verts, vlen) in &local.affected_verts_scratch {
        let olen = vlen as usize;
        for i in 0..olen {
            plan.edge_deltas
                .push((key([verts[i], verts[(i + 1) % olen]]), -1));
        }
    }
    for mf in &plan.modified_faces {
        let nlen = mf.len as usize;
        for i in 0..nlen {
            plan.edge_deltas
                .push((key([mf.vertices[i], mf.vertices[(i + 1) % nlen]]), 1));
        }
    }
    coalesce_edge_deltas(&mut plan.edge_deltas);

    let mut delta_edges: i64 = 0;
    let mut delta_boundary: i64 = 0;
    let mut new_edges: u64 = 0;
    for &(k, delta) in &plan.edge_deltas {
        let old_cnt = edge_counts.get(&k).copied().unwrap_or(0) as i64;
        let new_cnt = old_cnt + i64::from(delta);
        if old_cnt == 0 && new_cnt > 0 {
            delta_edges += 1;
            new_edges += 1;
        } else if old_cnt > 0 && new_cnt == 0 {
            delta_edges -= 1;
        }
        if old_cnt == 1 {
            delta_boundary -= 1;
        }
        if new_cnt == 1 {
            delta_boundary += 1;
        }
    }
    if u64::MAX - m.next_id < new_edges {
        return Err(Rejection::Validation);
    }
    let delta_f = -(plan.removed_faces.len() as i64);
    if (-1 - delta_edges + delta_f) != 0 || delta_boundary != 0 {
        return Err(Rejection::TopologyLink);
    }

    // 5. Attribute finiteness + triangulation + mesh_core degeneracy / duplicate / manifold / fan validation.
    if !corner_is_finite(value) {
        return Err(Rejection::Validation);
    }
    let pos_of = |v: VertexId| if v == a { c.position } else { m.vertices[&v] };
    let mut new_modified_tris = 0usize;
    local.tri_keys_scratch.clear();
    for mf in &mut plan.modified_faces {
        if mf.len == 3 {
            let p = [
                pos_of(mf.vertices[0]),
                pos_of(mf.vertices[1]),
                pos_of(mf.vertices[2]),
            ];
            let corners = simple_triangle_corners(p).map_err(|()| Rejection::Validation)?;
            let raw = corners.map(|k| p[k]);
            if mesh_core::triangle_degenerate(raw) {
                return Err(Rejection::Validation);
            }
            let verts = corners.map(|k| mf.vertices[k]);
            mf.new_tris[0] = LocalTri::new(verts, raw);
            mf.new_tris_len = 1;
            local.tri_keys_scratch.push(sort3_vid(verts));
            new_modified_tris += 1;
        } else {
            let p = [
                pos_of(mf.vertices[0]),
                pos_of(mf.vertices[1]),
                pos_of(mf.vertices[2]),
                pos_of(mf.vertices[3]),
            ];
            let diag = mf.quad_diagonal.unwrap();
            let tris = crate::quad::triangles_from_positions_array(p, diag)
                .map_err(|_| Rejection::Validation)?;
            for (idx, t) in tris.into_iter().enumerate() {
                let raw = t.map(|k| p[k]);
                if mesh_core::triangle_degenerate(raw) {
                    return Err(Rejection::Validation);
                }
                let verts = t.map(|k| mf.vertices[k]);
                mf.new_tris[idx] = LocalTri::new(verts, raw);
                local.tri_keys_scratch.push(sort3_vid(verts));
            }
            mf.new_tris_len = 2;
            new_modified_tris += 2;
        }
    }
    local.tri_keys_scratch.sort_unstable();
    if local.tri_keys_scratch.windows(2).any(|w| w[0] == w[1]) {
        return Err(Rejection::Validation);
    }

    let old_affected_tris: usize = plan
        .affected_faces
        .iter()
        .map(|&fid| local.face_tri_count(fid))
        .sum();
    let new_triangle_count = local.triangle_count() - old_affected_tris + new_modified_tris;

    // Physical triangle directed-edge manifoldness & consistent orientation check.
    plan.tri_edge_deltas.clear();
    for &fid in &plan.affected_faces {
        for &slot in local.face_slots_slice(fid) {
            let verts = local.tris[slot].vertices;
            for k in 0..3 {
                let u = verts[k];
                let v = verts[(k + 1) % 3];
                if u < v {
                    plan.tri_edge_deltas.push(([u, v], -1, 0));
                } else {
                    plan.tri_edge_deltas.push(([v, u], 0, -1));
                }
            }
        }
    }
    for mf in &plan.modified_faces {
        for t in &mf.new_tris[..mf.new_tris_len as usize] {
            let verts = t.vertices;
            for k in 0..3 {
                let u = verts[k];
                let v = verts[(k + 1) % 3];
                if u < v {
                    plan.tri_edge_deltas.push(([u, v], 1, 0));
                } else {
                    plan.tri_edge_deltas.push(([v, u], 0, 1));
                }
            }
        }
    }
    coalesce_tri_edge_deltas(&mut plan.tri_edge_deltas);
    for &(k, d_asc, d_desc) in &plan.tri_edge_deltas {
        let cur = local.tri_edges.get(&k).copied().unwrap_or_default();
        let n_asc = i16::from(cur.asc) + i16::from(d_asc);
        let n_desc = i16::from(cur.desc) + i16::from(d_desc);
        if !(0..=1).contains(&n_asc) || !(0..=1).contains(&n_desc) {
            return Err(Rejection::Validation);
        }
    }

    // Connected vertex fan check on all affected vertices (matches mesh_core::validate_mesh_with).
    local.dirty_verts_scratch.clear();
    local.dirty_verts_scratch.push(a);
    for &(verts, vlen) in &local.affected_verts_scratch {
        for &v in &verts[..vlen as usize] {
            if v != b {
                local.dirty_verts_scratch.push(v);
            }
        }
    }
    local.dirty_verts_scratch.sort_unstable();
    local.dirty_verts_scratch.dedup();
    for idx in 0..local.dirty_verts_scratch.len() {
        let v = local.dirty_verts_scratch[idx];
        local.fan_pairs_scratch.clear();
        if v != a {
            for &fid in &incident[&v] {
                if plan.affected_faces.binary_search(&fid).is_ok() {
                    continue;
                }
                let ts = *local.face_slots.get(fid).unwrap();
                for &slot in &ts.slots[..ts.len as usize] {
                    let tv = local.tris[slot].vertices;
                    if let Some(pair) = other_two_vertices(tv, v) {
                        local.fan_pairs_scratch.push(pair);
                    }
                }
            }
        }
        for mf in &plan.modified_faces {
            for t in &mf.new_tris[..mf.new_tris_len as usize] {
                if let Some(pair) = other_two_vertices(t.vertices, v) {
                    local.fan_pairs_scratch.push(pair);
                }
            }
        }
        if !fan_is_connected(&local.fan_pairs_scratch) {
            return Err(Rejection::Validation);
        }
    }

    // 6. Exact localized contact/self-intersection check on M x (M U U_overlapping).
    let mut ring_box = [
        f32::INFINITY,
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    ];
    for mf in &plan.modified_faces {
        for t in &mf.new_tris[..mf.new_tris_len as usize] {
            ring_box[0] = ring_box[0].min(t.bounds[0]);
            ring_box[1] = ring_box[1].min(t.bounds[1]);
            ring_box[2] = ring_box[2].min(t.bounds[2]);
            ring_box[3] = ring_box[3].max(t.bounds[3]);
            ring_box[4] = ring_box[4].max(t.bounds[4]);
            ring_box[5] = ring_box[5].max(t.bounds[5]);
        }
    }

    let stamp = local.next_mark_gen();
    for &fid in &plan.affected_faces {
        let ts = *local.face_slots.get(fid).unwrap();
        for &slot in &ts.slots[..ts.len as usize] {
            local.marks[slot] = stamp;
        }
    }

    local.overlap_scratch.clear();
    let [r_lx, r_ly, r_lz, r_hx, r_hy, r_hz] = ring_box;
    if let Some(grid) = &local.grid {
        let q = grid.query_range(ring_box);
        let [nx, ny, _] = grid.dims;
        for iz in usize::from(q[2])..=usize::from(q[5]) {
            let z_off = iz * ny;
            for iy in usize::from(q[1])..=usize::from(q[4]) {
                let row_off = (z_off + iy) * nx;
                for ix in usize::from(q[0])..=usize::from(q[3]) {
                    for &slot_u32 in &grid.cells[row_off + ix] {
                        let slot = slot_u32 as usize;
                        if local.marks[slot] == stamp {
                            continue;
                        }
                        local.marks[slot] = stamp;
                        let b = &local.bounds[slot];
                        if b[0] <= r_hx
                            && r_lx <= b[3]
                            && b[1] <= r_hy
                            && r_ly <= b[4]
                            && b[2] <= r_hz
                            && r_lz <= b[5]
                        {
                            local.overlap_scratch.push(slot);
                        }
                    }
                }
            }
        }
        for &slot_u32 in &grid.overflow {
            let slot = slot_u32 as usize;
            if local.marks[slot] == stamp {
                continue;
            }
            local.marks[slot] = stamp;
            let b = &local.bounds[slot];
            if b[0] <= r_hx
                && r_lx <= b[3]
                && b[1] <= r_hy
                && r_ly <= b[4]
                && b[2] <= r_hz
                && r_lz <= b[5]
            {
                local.overlap_scratch.push(slot);
            }
        }
    } else {
        for (slot, b) in local.bounds.iter().enumerate() {
            if b[0] <= r_hx
                && r_lx <= b[3]
                && b[1] <= r_hy
                && r_ly <= b[4]
                && b[2] <= r_hz
                && r_lz <= b[5]
                && local.marks[slot] != stamp
            {
                local.overlap_scratch.push(slot);
            }
        }
    }

    // Check M x M pairs.
    for (i, mf_a) in plan.modified_faces.iter().enumerate() {
        let tris_a = &mf_a.new_tris[..mf_a.new_tris_len as usize];
        if tris_a.len() == 2
            && bounds_overlap(tris_a[0].bounds, tris_a[1].bounds)
            && has_illegal_pair(&tris_a[0], &tris_a[1])
        {
            return Err(Rejection::ContactIntersection);
        }
        for mf_b in &plan.modified_faces[i + 1..] {
            let tris_b = &mf_b.new_tris[..mf_b.new_tris_len as usize];
            for ta in tris_a {
                for tb in tris_b {
                    if bounds_overlap(ta.bounds, tb.bounds) && has_illegal_pair(ta, tb) {
                        return Err(Rejection::ContactIntersection);
                    }
                }
            }
        }
    }

    // Check M x U_overlapping pairs.
    for mf in &plan.modified_faces {
        for ta in &mf.new_tris[..mf.new_tris_len as usize] {
            let ba = ta.bounds;
            for &slot in &local.overlap_scratch {
                if bounds_overlap(ba, local.bounds[slot]) && has_illegal_pair(ta, &local.tris[slot])
                {
                    return Err(Rejection::ContactIntersection);
                }
            }
        }
    }

    // 7. Orientation preservation check on surviving modified faces.
    for mf in &plan.modified_faces {
        let old_slots = local.face_slots_slice(mf.face);
        for nt in &mf.new_tris[..mf.new_tris_len as usize] {
            for &oslot in old_slots {
                if dot(local.tris[oslot].normal, nt.normal) <= 0. {
                    return Err(Rejection::Orientation);
                }
            }
        }
    }

    plan.ends = c.ends;
    plan.position = c.position;
    plan.value = value;
    plan.new_triangle_count = new_triangle_count;
    Ok(())
}

/// Apply a validated `CollapsePlan` to a `PolyMesh` in place in O(deg), producing
/// the exact same faces, edges, attributes, and `next_id` as `collapse()`.
pub(super) fn apply_plan_to_mesh(
    m: &mut PolyMesh,
    plan: &CollapsePlan,
    edge_counts: &mut FastHashMap<[VertexId; 2], usize>,
    edge_key_to_id: &mut FastHashMap<[VertexId; 2], EdgeId>,
    removed_edge_ids: &mut Vec<EdgeId>,
    created_edge_ids: &mut Vec<EdgeId>,
) -> Result<(), ModelError> {
    let [a, b] = plan.ends;
    m.vertices.insert(a, plan.position);
    m.vertices.remove(&b);

    for &fid in &plan.removed_faces {
        m.faces.remove(&fid);
        m.game_attributes.uv1.remove(&fid);
        m.game_attributes.colors.remove(&fid);
    }

    for mf in &plan.modified_faces {
        let len = mf.len as usize;
        let f = m.faces.get_mut(&mf.face).unwrap();
        let mut old_uv0 = [[0.0f32; 2]; 4];
        for (k, &uv) in f.corner_uvs.iter().enumerate() {
            old_uv0[k] = uv;
        }
        f.vertices.clear();
        f.vertices.extend_from_slice(&mf.vertices[..len]);
        f.corner_uvs.clear();
        for k in 0..len {
            f.corner_uvs.push(if mf.vertices[k] == a {
                plan.value.0
            } else {
                old_uv0[mf.kept_indices[k]]
            });
        }
        f.quad_diagonal = mf.quad_diagonal;

        if let Some(values) = m.game_attributes.uv1.get_mut(&mf.face) {
            let mut old = [[0.0f32; 2]; 4];
            for (k, &v) in values.iter().enumerate() {
                old[k] = v;
            }
            values.clear();
            for k in 0..len {
                values.push(if mf.vertices[k] == a {
                    plan.value.1.unwrap()
                } else {
                    old[mf.kept_indices[k]]
                });
            }
        }
        if let Some(values) = m.game_attributes.colors.get_mut(&mf.face) {
            let mut old = [[0.0f32; 4]; 4];
            for (k, &v) in values.iter().enumerate() {
                old[k] = v;
            }
            values.clear();
            for k in 0..len {
                values.push(if mf.vertices[k] == a {
                    plan.value.2.unwrap()
                } else {
                    old[mf.kept_indices[k]]
                });
            }
        }
    }

    removed_edge_ids.clear();
    created_edge_ids.clear();
    // `plan.edge_deltas` is sorted in ascending `[VertexId; 2]` order, so newly
    // created edges allocate IDs in the exact same order as `rebuild_edges`.
    for &(k, delta) in &plan.edge_deltas {
        let old_cnt = edge_counts.get(&k).copied().unwrap_or(0) as i64;
        let new_cnt = (old_cnt + i64::from(delta)) as usize;
        if new_cnt == 0 {
            edge_counts.remove(&k);
            if let Some(eid) = edge_key_to_id.remove(&k) {
                m.edges.remove(&eid);
                removed_edge_ids.push(eid);
            }
        } else {
            edge_counts.insert(k, new_cnt);
            if old_cnt == 0 {
                let eid = EdgeId(alloc(m)?);
                m.edges.insert(
                    eid,
                    PolyEdge {
                        vertices: k,
                        seam: false,
                        crease: 0.,
                    },
                );
                edge_key_to_id.insert(k, eid);
                created_edge_ids.push(eid);
            }
        }
    }
    Ok(())
}

/// Build a cloned `PolyMesh` with `plan` applied (used only when `surface_guard`
/// or `repair` requires inspecting `&next` before deciding to commit).
pub(super) fn build_next_mesh(
    m: &PolyMesh,
    plan: &CollapsePlan,
    edge_counts: &FastHashMap<[VertexId; 2], usize>,
    edge_key_to_id: &FastHashMap<[VertexId; 2], EdgeId>,
) -> Result<PolyMesh, ModelError> {
    let mut next = m.clone();
    let [a, b] = plan.ends;
    next.vertices.insert(a, plan.position);
    next.vertices.remove(&b);

    for &fid in &plan.removed_faces {
        next.faces.remove(&fid);
        next.game_attributes.uv1.remove(&fid);
        next.game_attributes.colors.remove(&fid);
    }

    for mf in &plan.modified_faces {
        let len = mf.len as usize;
        let old = &m.faces[&mf.face];
        let f = next.faces.get_mut(&mf.face).unwrap();
        f.vertices.clear();
        f.vertices.extend_from_slice(&mf.vertices[..len]);
        f.corner_uvs.clear();
        for k in 0..len {
            f.corner_uvs.push(if mf.vertices[k] == a {
                plan.value.0
            } else {
                old.corner_uvs[mf.kept_indices[k]]
            });
        }
        f.quad_diagonal = mf.quad_diagonal;

        if let Some(old_vals) = m.game_attributes.uv1.get(&mf.face) {
            let values = next.game_attributes.uv1.get_mut(&mf.face).unwrap();
            values.clear();
            for k in 0..len {
                values.push(if mf.vertices[k] == a {
                    plan.value.1.unwrap()
                } else {
                    old_vals[mf.kept_indices[k]]
                });
            }
        }
        if let Some(old_vals) = m.game_attributes.colors.get(&mf.face) {
            let values = next.game_attributes.colors.get_mut(&mf.face).unwrap();
            values.clear();
            for k in 0..len {
                values.push(if mf.vertices[k] == a {
                    plan.value.2.unwrap()
                } else {
                    old_vals[mf.kept_indices[k]]
                });
            }
        }
    }

    for &(k, delta) in &plan.edge_deltas {
        let old_cnt = edge_counts.get(&k).copied().unwrap_or(0) as i64;
        let new_cnt = (old_cnt + i64::from(delta)) as usize;
        if new_cnt == 0 {
            if let Some(&eid) = edge_key_to_id.get(&k) {
                next.edges.remove(&eid);
            }
        } else if old_cnt == 0 {
            let eid = EdgeId(alloc(&mut next)?);
            next.edges.insert(
                eid,
                PolyEdge {
                    vertices: k,
                    seam: false,
                    crease: 0.,
                },
            );
        }
    }
    Ok(next)
}

#[inline]
fn bounds_overlap(a: [f32; 6], b: [f32; 6]) -> bool {
    a[0] <= b[3] && b[0] <= a[3] && a[1] <= b[4] && b[1] <= a[4] && a[2] <= b[5] && b[2] <= a[5]
}

#[inline]
fn sort3_vid(mut v: [VertexId; 3]) -> [VertexId; 3] {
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

#[inline]
fn other_two_vertices(tv: [VertexId; 3], v: VertexId) -> Option<[VertexId; 2]> {
    if tv[0] == v {
        Some([tv[1], tv[2]])
    } else if tv[1] == v {
        Some([tv[0], tv[2]])
    } else if tv[2] == v {
        Some([tv[0], tv[1]])
    } else {
        None
    }
}

fn fan_is_connected(pairs: &[[VertexId; 2]]) -> bool {
    let n = pairs.len();
    if n == 0 {
        return false;
    }
    if n == 1 {
        return true;
    }
    let mut visited = [false; 64];
    let mut visited_overflow;
    let vis: &mut [bool] = if n <= 64 {
        &mut visited[..n]
    } else {
        visited_overflow = vec![false; n];
        &mut visited_overflow
    };
    let mut stack = [0usize; 64];
    let mut stack_overflow = Vec::new();
    let mut top = 1usize;
    vis[0] = true;
    let mut seen = 1usize;
    while top > 0 || !stack_overflow.is_empty() {
        let cur = if let Some(idx) = stack_overflow.pop() {
            idx
        } else {
            top -= 1;
            stack[top]
        };
        let [u, w] = pairs[cur];
        for (j, &[p, q]) in pairs.iter().enumerate() {
            if !vis[j] && (p == u || p == w || q == u || q == w) {
                vis[j] = true;
                seen += 1;
                if top < 64 {
                    stack[top] = j;
                    top += 1;
                } else {
                    stack_overflow.push(j);
                }
            }
        }
    }
    seen == n
}

fn merge_sorted_faces_into(a: &[FaceId], b: &[FaceId], out: &mut Vec<FaceId>) {
    out.clear();
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => {
                out.push(a[i]);
                i += 1;
            }
            std::cmp::Ordering::Greater => {
                out.push(b[j]);
                j += 1;
            }
            std::cmp::Ordering::Equal => {
                out.push(a[i]);
                i += 1;
                j += 1;
            }
        }
    }
    out.extend_from_slice(&a[i..]);
    out.extend_from_slice(&b[j..]);
}

fn coalesce_edge_deltas(deltas: &mut Vec<([VertexId; 2], i32)>) {
    deltas.sort_unstable_by_key(|x| x.0);
    let mut write = 0usize;
    let mut i = 0usize;
    while i < deltas.len() {
        let k = deltas[i].0;
        let mut sum = deltas[i].1;
        i += 1;
        while i < deltas.len() && deltas[i].0 == k {
            sum += deltas[i].1;
            i += 1;
        }
        if sum != 0 {
            deltas[write] = (k, sum);
            write += 1;
        }
    }
    deltas.truncate(write);
}

fn coalesce_tri_edge_deltas(deltas: &mut Vec<([VertexId; 2], i8, i8)>) {
    deltas.sort_unstable_by_key(|x| x.0);
    let mut write = 0usize;
    let mut i = 0usize;
    while i < deltas.len() {
        let k = deltas[i].0;
        let mut asc = i16::from(deltas[i].1);
        let mut desc = i16::from(deltas[i].2);
        i += 1;
        while i < deltas.len() && deltas[i].0 == k {
            asc += i16::from(deltas[i].1);
            desc += i16::from(deltas[i].2);
            i += 1;
        }
        if asc != 0 || desc != 0 {
            deltas[write] = (k, asc as i8, desc as i8);
            write += 1;
        }
    }
    deltas.truncate(write);
}

fn corner_is_finite(c: Corner) -> bool {
    c.0.iter().all(|v| v.is_finite())
        && c.1.is_none_or(|uv| uv.iter().all(|v| v.is_finite()))
        && c.2.is_none_or(|rgba| rgba.iter().all(|v| v.is_finite()))
}

/// Full simplicial link condition on physical triangles, restricted to faces incident to `a` or `b`.
fn check_link_local(
    local: &mut LocalSurface,
    affected_faces: &[FaceId],
    a: VertexId,
    b: VertexId,
) -> bool {
    local.link_av.clear();
    local.link_bv.clear();
    local.link_ae.clear();
    local.link_be.clear();
    local.link_opposite.clear();
    for &fid in affected_faces {
        let ts = *local.face_slots.get(fid).unwrap();
        for &slot in &ts.slots[..ts.len as usize] {
            let vertices = local.tris[slot].vertices;
            let has_a = vertices.contains(&a);
            let has_b = vertices.contains(&b);
            if has_a && let Some([o0, o1]) = other_two_vertices(vertices, a) {
                local.link_av.push(o0);
                local.link_av.push(o1);
                local.link_ae.push(key([o0, o1]));
            }
            if has_b && let Some([o0, o1]) = other_two_vertices(vertices, b) {
                local.link_bv.push(o0);
                local.link_bv.push(o1);
                local.link_be.push(key([o0, o1]));
            }
            if has_a && has_b {
                for v in vertices {
                    if v != a && v != b {
                        local.link_opposite.push(v);
                    }
                }
            }
        }
    }
    local.link_av.sort_unstable();
    local.link_av.dedup();
    local.link_bv.sort_unstable();
    local.link_bv.dedup();
    local.link_ae.sort_unstable();
    local.link_ae.dedup();
    local.link_be.sort_unstable();
    local.link_be.dedup();
    local.link_opposite.sort_unstable();
    local.link_opposite.dedup();

    // Check `ae ∩ be == ∅`.
    let (mut i, mut j) = (0, 0);
    while i < local.link_ae.len() && j < local.link_be.len() {
        match local.link_ae[i].cmp(&local.link_be[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => return false,
        }
    }

    // Check `av ∩ bv == opposite`.
    let (mut i, mut j, mut k) = (0, 0, 0);
    while i < local.link_av.len() && j < local.link_bv.len() {
        match local.link_av[i].cmp(&local.link_bv[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                if k >= local.link_opposite.len() || local.link_opposite[k] != local.link_av[i] {
                    return false;
                }
                i += 1;
                j += 1;
                k += 1;
            }
        }
    }
    k == local.link_opposite.len()
}

/// Exact match of `validation::simple_triangle_corners`.
fn simple_triangle_corners(p: [[f32; 3]; 3]) -> Result<[usize; 3], ()> {
    let origin = p[0];
    let d1 = sub(p[1], origin);
    let d2 = sub(p[2], origin);
    let mut normal = cross(d1, d2);
    let length = dot(normal, normal).sqrt();
    if length == 0. || !length.is_finite() {
        return Err(());
    }
    normal = normal.map(|x| x / length);
    let extent = dot(d1, d1).sqrt().max(dot(d2, d2).sqrt());
    let limit = extent.max(1e-20) * 1e-5;
    if dot(d1, normal).abs() > limit || dot(d2, normal).abs() > limit {
        return Err(());
    }
    let drop = (0..3)
        .max_by(|&a, &b| normal[a].abs().total_cmp(&normal[b].abs()))
        .unwrap();
    let axes = match drop {
        0 => [1, 2],
        1 => [2, 0],
        _ => [0, 1],
    };
    let q = [
        [p[0][axes[0]], p[0][axes[1]]],
        [p[1][axes[0]], p[1][axes[1]]],
        [p[2][axes[0]], p[2][axes[1]]],
    ];
    let area = (f64::from(q[1][0]) - f64::from(q[0][0]))
        * (f64::from(q[2][1]) - f64::from(q[0][1]))
        - (f64::from(q[1][1]) - f64::from(q[0][1])) * (f64::from(q[2][0]) - f64::from(q[0][0]));
    if area == 0. {
        return Err(());
    }
    if q[0] == q[1] || q[1] == q[2] || q[2] == q[0] {
        return Err(());
    }
    let o = mesh_core::orient2d_filtered(q[0], q[1], q[2]).unwrap_or(0);
    if o == 0 {
        return Err(());
    }
    if area > 0. {
        if o <= 0 {
            return Err(());
        }
        Ok([0, 1, 2])
    } else {
        if o >= 0 {
            return Err(());
        }
        Ok([2, 0, 1])
    }
}

// ---------------------------------------------------------------------------
// Exact represented-f32 triangle-pair intersection predicate
// (matches `crate::spatial::illegal_pair_with_exact(..., true)` identically).
// ---------------------------------------------------------------------------

#[inline]
fn sub64(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn cross_with_mag(u: [f64; 3], v: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let positive = [u[1] * v[2], u[2] * v[0], u[0] * v[1]];
    let negative = [u[2] * v[1], u[0] * v[2], u[1] * v[0]];
    let normal = std::array::from_fn(|i| positive[i] - negative[i]);
    let magnitude = std::array::from_fn(|i| positive[i].abs() + negative[i].abs());
    (normal, magnitude)
}

#[inline]
fn shared_masks_exact(av: &[VertexId; 3], bv: &[VertexId; 3]) -> Option<([bool; 3], [bool; 3])> {
    let mut a_shared = [false; 3];
    let mut b_shared = [false; 3];
    let mut count = 0u8;
    for (i, &va) in av.iter().enumerate() {
        for (j, &vb) in bv.iter().enumerate() {
            if va == vb {
                a_shared[i] = true;
                b_shared[j] = true;
                count += 1;
                break;
            }
        }
    }
    (count < 3).then_some((a_shared, b_shared))
}

#[inline]
fn certified_dot_sign(normal: [f64; 3], magnitude: [f64; 3], offset: [f64; 3]) -> Option<bool> {
    let orientation = dot(normal, offset);
    let bound = 64. * f64::EPSILON * dot(magnitude, offset.map(f64::abs));
    (orientation.abs() > bound).then_some(orientation.is_sign_positive())
}

#[inline]
fn triangle_projected_orientation(t: &LocalTri, axis: usize) -> Option<bool> {
    let area = t.normal[axis];
    (area.abs() > 16. * f64::EPSILON * t.normal_mag[axis]).then_some(area.is_sign_positive())
}

#[inline]
fn projected_orientation(u: [f64; 3], v: [f64; 3], axis: usize) -> Option<bool> {
    let x = (axis + 1) % 3;
    let y = (axis + 2) % 3;
    let p = u[x] * v[y];
    let q = u[y] * v[x];
    let area = p - q;
    (area.abs() > 16. * f64::EPSILON * (p.abs() + q.abs())).then_some(area.is_sign_positive())
}

fn touching_shared_simplex(
    a: &LocalTri,
    b: &LocalTri,
    a_shared: [bool; 3],
    b_shared: [bool; 3],
) -> bool {
    let extreme_is_shared = |t: &LocalTri, shared: [bool; 3], axis: usize, value: f32| {
        (0..3).all(|k| t.raw[k][axis] != value || shared[k])
    };
    (0..3).any(|axis| {
        [
            (a.bounds[axis + 3], b.bounds[axis]),
            (a.bounds[axis], b.bounds[axis + 3]),
        ]
        .into_iter()
        .any(|(x, y)| {
            x == y
                && (extreme_is_shared(a, a_shared, axis, x)
                    || extreme_is_shared(b, b_shared, axis, y))
        })
    })
}

fn separated_across_shared_edge(
    a: &LocalTri,
    b: &LocalTri,
    a_shared: [bool; 3],
    b_shared: [bool; 3],
) -> bool {
    if a_shared.iter().filter(|&&s| s).count() != 2 {
        return false;
    }
    let Some(i) = a_shared.iter().position(|&s| !s) else {
        return false;
    };
    let Some(j) = b_shared.iter().position(|&s| !s) else {
        return false;
    };
    let start = a.p[(i + 1) % 3];
    let edge = sub64(a.p[(i + 2) % 3], start);
    let u = sub64(a.p[i], start);
    let v = sub64(b.p[j], start);
    (0..3).any(|axis| {
        matches!(
            (projected_orientation(edge, u, axis), projected_orientation(edge, v, axis)),
            (Some(left), Some(right)) if left != right
        )
    })
}

fn supported_by_plane(face: &LocalTri, other: &LocalTri, shared: [bool; 3]) -> bool {
    let normal = face.normal;
    let magnitude = face.normal_mag;
    let mut side = None;
    for (k, &on_plane) in shared.iter().enumerate() {
        if on_plane {
            continue;
        }
        let offset = sub64(other.p[k], face.p[0]);
        let orientation = dot(normal, offset);
        let bound = 64. * f64::EPSILON * dot(magnitude, offset.map(f64::abs));
        if orientation.abs() <= bound || side.is_some_and(|s| s != orientation.is_sign_positive()) {
            return false;
        }
        side = Some(orientation.is_sign_positive());
    }
    side.is_some()
}

fn separated_projected_on_axis(a: &LocalTri, b: &LocalTri, axis: usize) -> bool {
    let (Some(a_inside), Some(b_inside)) = (
        triangle_projected_orientation(a, axis),
        triangle_projected_orientation(b, axis),
    ) else {
        return false;
    };
    for (face, other, inside) in [(a, b, a_inside), (b, a, b_inside)] {
        for i in 0..3 {
            let j = (i + 1) % 3;
            let start = face.p[i];
            let edge = sub64(face.p[j], start);
            if (0..3).all(|k| {
                other.vertices[k] == face.vertices[i]
                    || other.vertices[k] == face.vertices[j]
                    || projected_orientation(edge, sub64(other.p[k], start), axis) == Some(!inside)
            }) {
                return true;
            }
        }
    }
    false
}

fn separated_projected_triangles(a: &LocalTri, b: &LocalTri) -> bool {
    let axis_a = a.dom_axis as usize;
    if separated_projected_on_axis(a, b, axis_a) {
        return true;
    }
    let axis_b = b.dom_axis as usize;
    axis_b != axis_a && separated_projected_on_axis(a, b, axis_b)
}

fn separated_shared_vertex_2d(
    a: &LocalTri,
    b: &LocalTri,
    a_shared: [bool; 3],
    b_shared: [bool; 3],
) -> bool {
    if a_shared.iter().filter(|&&s| s).count() != 1 {
        return false;
    }
    let ai = a_shared.iter().position(|&s| s).unwrap();
    let bj = b_shared.iter().position(|&s| s).unwrap();
    let origin = a.p[ai];
    let a1 = a.p[(ai + 1) % 3];
    let a2 = a.p[(ai + 2) % 3];
    let b1 = b.p[(bj + 1) % 3];
    let b2 = b.p[(bj + 2) % 3];
    let ea1 = sub64(a1, origin);
    let ea2 = sub64(a2, origin);
    let eb1 = sub64(b1, origin);
    let eb2 = sub64(b2, origin);
    let dirs = [sub64(a2, a1), sub64(b2, b1)];
    let check_axis = |axis: usize| {
        dirs.iter().any(|&dir| {
            let Some(sa) = projected_orientation(dir, ea1, axis) else {
                return false;
            };
            projected_orientation(dir, ea2, axis) == Some(sa)
                && projected_orientation(dir, eb1, axis) == Some(!sa)
                && projected_orientation(dir, eb2, axis) == Some(!sa)
        })
    };
    let axis_a = a.dom_axis as usize;
    check_axis(axis_a) || (b.dom_axis as usize != axis_a && check_axis(b.dom_axis as usize))
}

fn separated_by_edge_cross_edge(
    a: &LocalTri,
    b: &LocalTri,
    a_shared: [bool; 3],
    b_shared: [bool; 3],
) -> bool {
    let shared_count = a_shared.iter().filter(|&&s| s).count();
    if shared_count > 1 {
        return false;
    }
    if shared_count == 1 {
        let ai = a_shared.iter().position(|&s| s).unwrap();
        let bj = b_shared.iter().position(|&s| s).unwrap();
        let origin = a.p[ai];
        let a1 = (ai + 1) % 3;
        let a2 = (ai + 2) % 3;
        let b1 = (bj + 1) % 3;
        let b2 = (bj + 2) % 3;
        let ea = [sub64(a.p[a1], origin), sub64(a.p[a2], origin)];
        let eb = [sub64(b.p[b1], origin), sub64(b.p[b2], origin)];
        for ia in 0..2 {
            for jb in 0..2 {
                let (n, mag) = cross_with_mag(ea[ia], eb[jb]);
                if let (Some(sa), Some(sb)) = (
                    certified_dot_sign(n, mag, ea[1 - ia]),
                    certified_dot_sign(n, mag, eb[1 - jb]),
                ) && sa != sb
                {
                    return true;
                }
            }
        }
        let eb_opp = sub64(b.p[b2], b.p[b1]);
        for ia in 0..2 {
            let (n, mag) = cross_with_mag(ea[ia], eb_opp);
            if let (Some(sa), Some(sb)) = (
                certified_dot_sign(n, mag, ea[1 - ia]),
                certified_dot_sign(n, mag, eb[0]),
            ) && sa != sb
            {
                return true;
            }
        }
        let ea_opp = sub64(a.p[a2], a.p[a1]);
        for jb in 0..2 {
            let (n, mag) = cross_with_mag(ea_opp, eb[jb]);
            if let (Some(sa), Some(sb)) = (
                certified_dot_sign(n, mag, ea[0]),
                certified_dot_sign(n, mag, eb[1 - jb]),
            ) && sa != sb
            {
                return true;
            }
        }
        false
    } else {
        let edges_a = [
            sub64(a.p[1], a.p[0]),
            sub64(a.p[2], a.p[1]),
            sub64(a.p[0], a.p[2]),
        ];
        let edges_b = [
            sub64(b.p[1], b.p[0]),
            sub64(b.p[2], b.p[1]),
            sub64(b.p[0], b.p[2]),
        ];
        for (i, &ea) in edges_a.iter().enumerate() {
            let oa = a.p[i];
            let a_opp = sub64(a.p[(i + 2) % 3], oa);
            for (j, &eb) in edges_b.iter().enumerate() {
                let (n, mag) = cross_with_mag(ea, eb);
                if let Some(sa) = certified_dot_sign(n, mag, a_opp)
                    && certified_dot_sign(n, mag, sub64(b.p[j], oa)) == Some(!sa)
                    && certified_dot_sign(n, mag, sub64(b.p[(j + 2) % 3], oa)) == Some(!sa)
                {
                    return true;
                }
                let ob = b.p[j];
                if let Some(sb) = certified_dot_sign(n, mag, sub64(b.p[(j + 2) % 3], ob))
                    && certified_dot_sign(n, mag, sub64(oa, ob)) == Some(!sb)
                    && certified_dot_sign(n, mag, sub64(a.p[(i + 2) % 3], ob)) == Some(!sb)
                {
                    return true;
                }
            }
        }
        false
    }
}

fn projected_separation(a: &LocalTri, b: &LocalTri, masks: ([bool; 3], [bool; 3])) -> bool {
    let (left, right) = masks;
    touching_shared_simplex(a, b, left, right)
        || separated_across_shared_edge(a, b, left, right)
        || supported_by_plane(a, b, right)
        || supported_by_plane(b, a, left)
        || separated_projected_triangles(a, b)
        || separated_shared_vertex_2d(a, b, left, right)
        || separated_by_edge_cross_edge(a, b, left, right)
}

type I128Point = [i128; 3];

#[derive(Clone, Copy)]
struct I128RationalPoint {
    n: I128Point,
    d: i128,
}

impl I128RationalPoint {
    fn integer(p: I128Point) -> Self {
        Self { n: p, d: 1 }
    }
}

fn contact_unit_and_max_shift(a: &[[f32; 3]; 3], b: &[[f32; 3]; 3]) -> ([u32; 3], u32) {
    let mut unit = [0u32; 3];
    let mut max_shift = 0u32;
    for k in 0..3 {
        let mut min_exp = u32::MAX;
        let mut max_exp = 0u32;
        for p in a.iter().chain(b) {
            let v = p[k];
            if v != 0. {
                let exp = ((v.to_bits() >> 23) & 255).saturating_sub(1);
                min_exp = min_exp.min(exp);
                max_exp = max_exp.max(exp);
            }
        }
        if min_exp != u32::MAX {
            unit[k] = min_exp;
            max_shift = max_shift.max(max_exp - min_exp);
        }
    }
    (unit, max_shift)
}

fn contact_coordinate_i128(value: f32, unit_shift: u32) -> i128 {
    if value == 0. {
        return 0;
    }
    let bits = value.to_bits();
    let exponent = (bits >> 23) & 255;
    let fraction = bits & 0x7fffff;
    let significand = if exponent == 0 {
        fraction
    } else {
        fraction | 0x800000
    };
    let shift = exponent.saturating_sub(1) - unit_shift;
    let integer = (significand as i128) << shift;
    if bits >> 31 != 0 { -integer } else { integer }
}

fn isub128(a: I128Point, b: I128Point) -> Option<I128Point> {
    Some([
        a[0].checked_sub(b[0])?,
        a[1].checked_sub(b[1])?,
        a[2].checked_sub(b[2])?,
    ])
}

fn icross128(a: I128Point, b: I128Point) -> Option<I128Point> {
    Some([
        a[1].checked_mul(b[2])?
            .checked_sub(a[2].checked_mul(b[1])?)?,
        a[2].checked_mul(b[0])?
            .checked_sub(a[0].checked_mul(b[2])?)?,
        a[0].checked_mul(b[1])?
            .checked_sub(a[1].checked_mul(b[0])?)?,
    ])
}

fn idot128(a: I128Point, b: I128Point) -> Option<i128> {
    a[0].checked_mul(b[0])?
        .checked_add(a[1].checked_mul(b[1])?)?
        .checked_add(a[2].checked_mul(b[2])?)
}

fn cross2_128(a: I128Point, b: I128Point, ax: [usize; 2]) -> Option<i128> {
    a[ax[0]]
        .checked_mul(b[ax[1]])?
        .checked_sub(a[ax[1]].checked_mul(b[ax[0]])?)
}

fn orient2_128(a: I128Point, b: I128Point, c: I128RationalPoint, axes: [usize; 2]) -> Option<i128> {
    let [x, y] = axes;
    let dx = b[x].checked_sub(a[x])?;
    let dy = b[y].checked_sub(a[y])?;
    let cy = c.n[y].checked_sub(a[y].checked_mul(c.d)?)?;
    let cx = c.n[x].checked_sub(a[x].checked_mul(c.d)?)?;
    dx.checked_mul(cy)?.checked_sub(dy.checked_mul(cx)?)
}

fn same_point_128(p: I128RationalPoint, v: I128Point) -> Option<bool> {
    for (k, &vk) in v.iter().enumerate() {
        if p.n[k] != vk.checked_mul(p.d)? {
            return Some(false);
        }
    }
    Some(true)
}

fn on_segment_128(p: I128RationalPoint, a: I128Point, b: I128Point) -> Option<bool> {
    let d = isub128(b, a)?;
    let r = [
        p.n[0].checked_sub(a[0].checked_mul(p.d)?)?,
        p.n[1].checked_sub(a[1].checked_mul(p.d)?)?,
        p.n[2].checked_sub(a[2].checked_mul(p.d)?)?,
    ];
    let c = icross128(d, r)?;
    if c[0] != 0 || c[1] != 0 || c[2] != 0 {
        return Some(false);
    }
    for k in 0..3 {
        let x = a[k].checked_mul(p.d)?;
        let y = b[k].checked_mul(p.d)?;
        if p.n[k] < x.min(y) || p.n[k] > x.max(y) {
            return Some(false);
        }
    }
    Some(true)
}

fn allowed_128(p: I128RationalPoint, shared: &[I128Point]) -> Option<bool> {
    match shared {
        [] => Some(false),
        [v] => same_point_128(p, *v),
        [a, b] => on_segment_128(p, *a, *b),
        _ => Some(false),
    }
}

fn segment_plane_128(p: I128Point, q: I128Point, sp: i128, sq: i128) -> Option<I128RationalPoint> {
    let mut d = sq.checked_sub(sp)?;
    let mut n = [
        sq.checked_mul(p[0])?.checked_sub(sp.checked_mul(q[0])?)?,
        sq.checked_mul(p[1])?.checked_sub(sp.checked_mul(q[1])?)?,
        sq.checked_mul(p[2])?.checked_sub(sp.checked_mul(q[2])?)?,
    ];
    if d < 0 {
        d = d.checked_neg()?;
        n = [
            n[0].checked_neg()?,
            n[1].checked_neg()?,
            n[2].checked_neg()?,
        ];
    }
    Some(I128RationalPoint { n, d })
}

#[allow(clippy::large_enum_variant)]
enum SegmentHit128 {
    Points([I128RationalPoint; 4], usize),
    StrictInteriorCross,
}

fn segments_128(
    p: I128Point,
    q: I128Point,
    a: I128Point,
    b: I128Point,
    ax: [usize; 2],
    second_nondeg: bool,
    can_shortcut_interior: bool,
) -> Option<SegmentHit128> {
    let r = isub128(q, p)?;
    let s = isub128(b, a)?;
    let ap = isub128(a, p)?;
    let mut d = cross2_128(r, s, ax)?;
    let mut out = [I128RationalPoint::integer([0; 3]); 4];
    let mut len = 0;
    if d == 0 {
        if cross2_128(ap, r, ax)? != 0 {
            return Some(SegmentHit128::Points(out, 0));
        }
        for pt in [p, q, a, b] {
            let v = I128RationalPoint::integer(pt);
            if on_segment_128(v, p, q)? && on_segment_128(v, a, b)? {
                out[len] = v;
                len += 1;
            }
        }
        return Some(SegmentHit128::Points(out, len));
    }
    let mut t = cross2_128(ap, s, ax)?;
    let mut u = cross2_128(ap, r, ax)?;
    if d < 0 {
        d = d.checked_neg()?;
        t = t.checked_neg()?;
        u = u.checked_neg()?;
    }
    if t < 0 || t > d || u < 0 || u > d {
        return Some(SegmentHit128::Points(out, 0));
    }
    if t == 0 {
        out[0] = I128RationalPoint::integer(p);
        return Some(SegmentHit128::Points(out, 1));
    }
    if t == d {
        out[0] = I128RationalPoint::integer(q);
        return Some(SegmentHit128::Points(out, 1));
    }
    if second_nondeg {
        if u == 0 {
            out[0] = I128RationalPoint::integer(a);
            return Some(SegmentHit128::Points(out, 1));
        }
        if u == d {
            out[0] = I128RationalPoint::integer(b);
            return Some(SegmentHit128::Points(out, 1));
        }
    }
    if can_shortcut_interior && t > 0 && t < d && u > 0 && u < d {
        return Some(SegmentHit128::StrictInteriorCross);
    }
    out[0] = I128RationalPoint {
        n: [
            p[0].checked_mul(d)?.checked_add(t.checked_mul(r[0])?)?,
            p[1].checked_mul(d)?.checked_add(t.checked_mul(r[1])?)?,
            p[2].checked_mul(d)?.checked_add(t.checked_mul(r[2])?)?,
        ],
        d,
    };
    Some(SegmentHit128::Points(out, 1))
}

struct ContactPlane128 {
    normal: I128Point,
    axes: [usize; 2],
    positive_orientation: bool,
}

impl ContactPlane128 {
    fn new(t: &[I128Point; 3]) -> Option<Self> {
        let normal = icross128(isub128(t[1], t[0])?, isub128(t[2], t[0])?)?;
        let axis = if normal[0] != 0 {
            0
        } else if normal[1] != 0 {
            1
        } else {
            2
        };
        let positive_orientation = normal[axis] > 0;
        let axes = match axis {
            0 => [1, 2],
            1 => [2, 0],
            _ => [0, 1],
        };
        Some(Self {
            normal,
            axes,
            positive_orientation,
        })
    }

    fn side(&self, origin: I128Point, p: I128Point) -> Option<i128> {
        idot128(self.normal, isub128(p, origin)?)
    }

    fn contains(&self, t: &[I128Point; 3], p: I128RationalPoint) -> Option<bool> {
        for k in 0..3 {
            let s = orient2_128(t[k], t[(k + 1) % 3], p, self.axes)?;
            if s != 0 && (s > 0) != self.positive_orientation {
                return Some(false);
            }
        }
        Some(true)
    }
}

fn supported_shared_simplex_128(sides: &[i128; 3], shared: [bool; 3]) -> bool {
    let mut sign = None;
    for (&side, shared) in sides.iter().zip(shared) {
        if side == 0 {
            if !shared {
                return false;
            }
        } else {
            let positive = side > 0;
            if sign.is_some_and(|s| s != positive) {
                return false;
            }
            sign = Some(positive);
        }
    }
    sign.is_some()
}

fn translate_i128_pair(
    ta: [I128Point; 3],
    tb: [I128Point; 3],
) -> Option<([I128Point; 3], [I128Point; 3])> {
    let origin = ta[0];
    Some((
        [[0; 3], isub128(ta[1], origin)?, isub128(ta[2], origin)?],
        [
            isub128(tb[0], origin)?,
            isub128(tb[1], origin)?,
            isub128(tb[2], origin)?,
        ],
    ))
}

fn illegal_integer_pair_i128(
    ta: &[I128Point; 3],
    tb: &[I128Point; 3],
    a_vertices: &[VertexId; 3],
    b_vertices: &[VertexId; 3],
    shared_masks: Option<([bool; 3], [bool; 3])>,
) -> Option<bool> {
    let mut shared = [[0i128; 3]; 3];
    let mut shared_len = 0usize;
    for (k, id) in a_vertices.iter().enumerate() {
        if b_vertices.contains(id) {
            shared[shared_len] = ta[k];
            shared_len += 1;
        }
    }
    if shared_len == 3 {
        return Some(true);
    }
    let shared_slice = &shared[..shared_len];
    let a_plane = ContactPlane128::new(ta)?;
    let b_plane = ContactPlane128::new(tb)?;
    let a_sides = [
        b_plane.side(tb[0], ta[0])?,
        b_plane.side(tb[0], ta[1])?,
        b_plane.side(tb[0], ta[2])?,
    ];
    let a_nondeg = a_plane.normal.iter().any(|&v| v != 0);
    let b_nondeg = b_plane.normal.iter().any(|&v| v != 0);
    if let Some((a_shared, _)) = shared_masks
        && a_nondeg
        && b_nondeg
        && supported_shared_simplex_128(&a_sides, a_shared)
    {
        return Some(false);
    }
    let b_sides = [
        a_plane.side(ta[0], tb[0])?,
        a_plane.side(ta[0], tb[1])?,
        a_plane.side(ta[0], tb[2])?,
    ];
    if let Some((_, b_shared)) = shared_masks
        && a_nondeg
        && b_nondeg
        && supported_shared_simplex_128(&b_sides, b_shared)
    {
        return Some(false);
    }
    let coplanar = b_sides.iter().all(|&s| s == 0);
    let can_shortcut_interior = shared_masks.is_some() && a_nondeg && b_nondeg;
    for (pass, (first, second, sides, plane, second_nondeg)) in [
        (ta, tb, &a_sides, &b_plane, b_nondeg),
        (tb, ta, &b_sides, &a_plane, a_nondeg),
    ]
    .into_iter()
    .enumerate()
    {
        for (k, &pt) in first.iter().enumerate() {
            if sides[k] == 0 {
                let rp = I128RationalPoint::integer(pt);
                if plane.contains(second, rp)? && !allowed_128(rp, shared_slice)? {
                    return Some(true);
                }
            }
        }
        if pass == 1 && coplanar && a_nondeg && b_nondeg {
            continue;
        }
        for k in 0..3 {
            let p = first[k];
            let q = first[(k + 1) % 3];
            let sp = sides[k];
            let sq = sides[(k + 1) % 3];
            if sp == 0 && sq == 0 {
                for j in 0..3 {
                    match segments_128(
                        p,
                        q,
                        second[j],
                        second[(j + 1) % 3],
                        plane.axes,
                        second_nondeg,
                        can_shortcut_interior,
                    )? {
                        SegmentHit128::StrictInteriorCross => return Some(true),
                        SegmentHit128::Points(hits, len) => {
                            for hit in &hits[..len] {
                                if !allowed_128(*hit, shared_slice)? {
                                    return Some(true);
                                }
                            }
                        }
                    }
                }
            } else if sp != 0 && sq != 0 && (sp > 0) != (sq > 0) {
                let hit = segment_plane_128(p, q, sp, sq)?;
                if plane.contains(second, hit)? && !allowed_128(hit, shared_slice)? {
                    return Some(true);
                }
            }
        }
    }
    Some(false)
}

fn has_illegal_pair(a: &LocalTri, b: &LocalTri) -> bool {
    let shared = shared_masks_exact(&a.vertices, &b.vertices);
    if shared.is_some_and(|masks| projected_separation(a, b, masks)) {
        return false;
    }
    let (unit_shift, max_shift) = contact_unit_and_max_shift(&a.raw, &b.raw);
    if max_shift <= 100 {
        let coords =
            |p: [f32; 3]| std::array::from_fn(|k| contact_coordinate_i128(p[k], unit_shift[k]));
        let ta_raw = a.raw.map(coords);
        let tb_raw = b.raw.map(coords);
        if let Some((ta, tb)) = translate_i128_pair(ta_raw, tb_raw)
            && let Some(illegal) =
                illegal_integer_pair_i128(&ta, &tb, &a.vertices, &b.vertices, shared)
        {
            return illegal;
        }
    }
    crate::spatial::contact64_with_vertices(a.p, b.p, &a.vertices, &b.vertices).is_some()
}
