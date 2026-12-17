//! One Catmull–Clark pass over complete components, with binary/fractional creases.
//! The CPU planner evaluates bounded affine stencils in anchored f64 arithmetic,
//! audits one f32 conversion and emits literal position recipes. The configured
//! executor constructs these recipes; no execution backend fallback is involved.
use super::*;
use crate::fast_hash::{self, FastHashMap};
use crate::repetition::RepeatOutput;

#[inline]
fn pack_edge(a: u32, b: u32) -> u64 {
    let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
    (u64::from(lo) << 32) | u64::from(hi)
}

#[inline]
fn unpack_edge(packed: u64) -> [u32; 2] {
    [(packed >> 32) as u32, packed as u32]
}

/// Dense `u32`-indexed stencil accumulator with O(1) clear and exact
/// ascending-vertex-ID iteration order (identical to `BTreeMap<VertexId, f64>`).
struct DenseWeightAcc {
    vals: Vec<f64>,
    seen: Vec<u32>,
    epoch: u32,
    keys: Vec<u32>,
}

impl DenseWeightAcc {
    fn new(vertex_count: usize) -> Self {
        Self {
            vals: vec![0.0; vertex_count],
            seen: vec![0; vertex_count],
            epoch: 0,
            keys: Vec::with_capacity(64),
        }
    }

    #[inline]
    fn clear(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        if self.epoch == 0 {
            self.seen.fill(0);
            self.epoch = 1;
        }
        self.keys.clear();
    }

    #[inline]
    fn add_one(&mut self, vi: u32, weight: f64) {
        let idx = vi as usize;
        if self.seen[idx] != self.epoch {
            self.seen[idx] = self.epoch;
            self.vals[idx] = 0.0;
            self.keys.push(vi);
        }
        self.vals[idx] += weight;
    }

    #[inline]
    fn add_scaled(&mut self, input: &[(u32, f64)], scale: f64) {
        for &(vi, w) in input {
            self.add_one(vi, w * scale);
        }
    }

    #[inline]
    fn add_face_weight(&mut self, sorted_verts: &[u32], inv_len: f64, scale: f64) {
        let contrib = inv_len * scale;
        for &vi in sorted_verts {
            self.add_one(vi, contrib);
        }
    }

    #[inline]
    fn add_edge_average(&mut self, pair: [u32; 2], scale: f64) {
        let contrib = 0.5 * scale;
        self.add_one(pair[0], contrib);
        if pair[1] != pair[0] {
            self.add_one(pair[1], contrib);
        }
    }

    fn snapshot(&mut self, out: &mut Vec<(u32, f64)>) {
        self.keys.sort_unstable();
        out.clear();
        out.extend(self.keys.iter().map(|&vi| (vi, self.vals[vi as usize])));
    }
}

fn recipe_dense(
    positions: &[[f32; 3]],
    tolerance: f64,
    scale_limit: f64,
    all_within_scale: bool,
    id: VertexId,
    weights: &[(u32, f64)],
) -> Result<PositionRecipe, ModelError> {
    if weights.len() > 64 {
        return Err(unsupported(
            "subdivision affine stencil exceeds 64 source vertices",
        ));
    }
    if !all_within_scale
        && weights.iter().any(|&(vi, _)| {
            positions[vi as usize]
                .iter()
                .any(|x| f64::from(*x).abs() > scale_limit)
        })
    {
        return Err(unsupported(
            "subdivision coordinate/edge scale exceeds numeric audit range 1e8",
        ));
    }
    let anchor = positions[weights[0].0 as usize];
    let b0 = f64::from(anchor[0]);
    let b1 = f64::from(anchor[1]);
    let b2 = f64::from(anchor[2]);
    let mut s0 = 0.0f64;
    let mut s1 = 0.0f64;
    let mut s2 = 0.0f64;
    for &(vi, w) in weights {
        let p = positions[vi as usize];
        s0 += w * (f64::from(p[0]) - b0);
        s1 += w * (f64::from(p[1]) - b1);
        s2 += w * (f64::from(p[2]) - b2);
    }
    let mut offset = [0f32; 3];
    for (k, expected) in [b0 + s0, b1 + s1, b2 + s2].into_iter().enumerate() {
        // Absolute f32 weighted sums compound rounding over a high-valence
        // stencil, even when the true target is representable within the
        // unchanged source-edge tolerance. Round the anchored f64 target once.
        let actual = expected as f32;
        if !actual.is_finite() || (f64::from(actual) - expected).abs() > tolerance {
            return Err(unsupported(
                "subdivision stencil exceeds source-edge-relative f32 error bound 1e-5",
            ));
        }
        offset[k] = actual;
    }
    Ok(PositionRecipe {
        vertex: id,
        terms: vec![],
        matrix: IDENTITY,
        offset,
    })
}

fn child_diagonal_positions(points: [[f32; 3]; 4]) -> Result<QuadDiagonal, ModelError> {
    if quad::triangles_from_positions_array(points, QuadDiagonal::ZeroTwo).is_ok() {
        return Ok(QuadDiagonal::ZeroTwo);
    }
    quad::triangles_from_positions_array(points, QuadDiagonal::OneThree)?;
    Ok(QuadDiagonal::OneThree)
}

// Child recipes already contain their audited literal represented positions.
// Testing the placeholder `out.vertices` here would inspect stale source
// positions and zero-initialized face/edge points instead of the planned child.
#[cfg(test)]
fn child_diagonal(
    face: &PolyFace,
    recipes: &BTreeMap<VertexId, PositionRecipe>,
) -> Result<QuadDiagonal, ModelError> {
    face.ring_ranges()?;
    if face.vertices.len() != 4 || !face.hole_starts.is_empty() {
        return Err(invalid(
            "declared quad requires exactly four corners and no holes",
        ));
    }
    let mut points = [[0f32; 3]; 4];
    for (slot, v) in points.iter_mut().zip(&face.vertices) {
        *slot = recipes[v].offset;
    }
    child_diagonal_positions(points)
}

struct SmoothTopology<'a> {
    ve_offsets: &'a [u32],
    ve_flat: &'a [[u32; 2]],
    vf_offsets: &'a [u32],
    vf_flat: &'a [u32],
    face_sorted_offsets: &'a [u32],
    face_sorted_flat: &'a [u32],
    face_inv_len: &'a [f64],
}

fn smooth_weights_dense(
    vi: u32,
    topo: &SmoothTopology<'_>,
    acc: &mut DenseWeightAcc,
    out: &mut Vec<(u32, f64)>,
) -> Result<(), ModelError> {
    let idx = vi as usize;
    let edges = &topo.ve_flat[topo.ve_offsets[idx] as usize..topo.ve_offsets[idx + 1] as usize];
    let n = edges.len();
    let incident = &topo.vf_flat[topo.vf_offsets[idx] as usize..topo.vf_offsets[idx + 1] as usize];
    if n < 3 || incident.len() != n {
        return Err(unsupported(
            "subdivision smooth vertex requires a complete interior fan",
        ));
    }
    acc.clear();
    let inv_n2 = 1. / (n * n) as f64;
    for &fi in incident {
        let fi_usize = fi as usize;
        let f_start = topo.face_sorted_offsets[fi_usize] as usize;
        let f_end = topo.face_sorted_offsets[fi_usize + 1] as usize;
        acc.add_face_weight(
            &topo.face_sorted_flat[f_start..f_end],
            topo.face_inv_len[fi_usize],
            inv_n2,
        );
    }
    let two_inv_n2 = 2. / (n * n) as f64;
    for &pair in edges {
        acc.add_edge_average(pair, two_inv_n2);
    }
    acc.add_one(vi, (n as f64 - 3.) / n as f64);
    acc.snapshot(out);
    Ok(())
}

pub(crate) fn apply(
    source: &PolyMesh,
    out: &mut PolyMesh,
    faces: &[FaceId],
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<RepeatOutput, ModelError> {
    apply_impl(source, out, faces, None, recipes, provenance)
}

/// Apply `1..=4` sequential binary Catmull–Clark passes directly in-memory,
/// avoiding intermediate `OperationPlan` construction and spatial validation
/// while matching sequential `Operation::Subdivide` passes bit-for-bit.
pub(crate) fn apply_levels(
    source: &PolyMesh,
    out: &mut PolyMesh,
    faces: &[FaceId],
    levels: u32,
) -> Result<(), ModelError> {
    if !(1..=4).contains(&levels) {
        return Err(invalid("subdivide levels must be in 1..=4"));
    }
    if faces.is_empty() {
        return Err(invalid(
            "operation requires unique existing faces of complete components",
        ));
    }

    let mut current: Option<PolyMesh> = None;
    let mut active_faces = faces.to_vec();
    let mut recipes = BTreeMap::new();
    let mut provenance = BTreeMap::new();

    for level in 0..levels {
        let step_source = current.as_ref().unwrap_or(source);
        let mut next = step_source.clone();
        recipes.clear();
        provenance.clear();

        let result = apply(
            step_source,
            &mut next,
            &active_faces,
            &mut recipes,
            &mut provenance,
        )?;

        for (vid, rec) in &recipes {
            if let Some(pos) = next.vertices.get_mut(vid) {
                *pos = rec.offset.map(|x| 0.0f32 + x);
            }
        }
        if active_faces.len() < step_source.faces.len() {
            for (vid, pos) in &mut next.vertices {
                if !recipes.contains_key(vid) {
                    *pos = pos.map(|x| 0.0f32 + x);
                }
            }
        }

        let _ = rebuild_edges_with_boundary(&mut next)?;
        if !result.edge_attributes.is_empty() {
            for edge in next.edges.values_mut() {
                if let Some(&(seam, crease)) = result.edge_attributes.get(&key(edge.vertices)) {
                    edge.seam = seam;
                    edge.crease = crease;
                }
            }
        }

        if level + 1 < levels {
            active_faces = if active_faces.len() == step_source.faces.len() {
                next.faces.keys().copied().collect()
            } else {
                provenance.keys().copied().collect()
            };
        }
        current = Some(next);
    }

    if let Some(final_mesh) = current {
        *out = final_mesh;
    }
    Ok(())
}

/// Explicit fractional policy. Edge masks blend by sharpness; vertex masks use
/// the second/third strongest incident sharpness for crease/corner blends.
/// Sharpness is bounded to the mesh's 0..1 range and decays on child edges.
pub(crate) fn apply_semi_sharp(
    source: &PolyMesh,
    out: &mut PolyMesh,
    faces: &[FaceId],
    decay: f32,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<RepeatOutput, ModelError> {
    if !decay.is_finite() || !(0.0..=1.0).contains(&decay) {
        return Err(invalid("semi-sharp decay must be finite in 0..1"));
    }
    apply_impl(source, out, faces, Some(decay), recipes, provenance)
}

fn apply_impl(
    source: &PolyMesh,
    out: &mut PolyMesh,
    faces: &[FaceId],
    decay: Option<f32>,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<RepeatOutput, ModelError> {
    let mut selected_set = fast_hash::set_with_capacity(faces.len());
    let mut sel_faces = Vec::with_capacity(faces.len());
    for &fid in faces {
        if !selected_set.insert(fid) || !source.faces.contains_key(&fid) {
            return Err(invalid(
                "operation requires unique existing faces of complete components",
            ));
        }
        sel_faces.push(fid);
    }
    if sel_faces.is_empty() {
        return Err(invalid(
            "operation requires unique existing faces of complete components",
        ));
    }
    sel_faces.sort_unstable();
    let full_mesh = sel_faces.len() == source.faces.len();

    let f_count = sel_faces.len();
    let mut sel_face_refs: Vec<&PolyFace> = Vec::with_capacity(f_count);
    let mut corners = 0usize;
    let mut vertex_set = fast_hash::set_with_capacity(source.vertices.len());
    let mut sel_verts = Vec::with_capacity(source.vertices.len());
    for &fid in &sel_faces {
        let f = &source.faces[&fid];
        corners += f.vertices.len();
        sel_face_refs.push(f);
        for &v in &f.vertices {
            if vertex_set.insert(v) {
                sel_verts.push(v);
            }
        }
    }
    if !full_mesh
        && source.faces.iter().any(|(id, f)| {
            !selected_set.contains(id) && f.vertices.iter().any(|v| vertex_set.contains(v))
        })
    {
        return Err(unsupported(
            "operation selection must contain complete vertex-connected components",
        ));
    }
    sel_verts.sort_unstable();

    // Build contiguous dense tables in ascending VertexId / FaceId order so all
    // hot-loop stencil math, adjacency, and edge indexing avoid BTreeMap probes.
    let v_count = sel_verts.len();
    let mut sel_positions = Vec::with_capacity(v_count);
    let mut vert_to_dense = fast_hash::map_with_capacity(v_count);
    for (idx, &vid) in sel_verts.iter().enumerate() {
        sel_positions.push(source.vertices[&vid]);
        vert_to_dense.insert(vid, idx as u32);
    }

    let mut min_edge_len_sq = f64::INFINITY;
    let mut edge_lookup: FastHashMap<u64, &PolyEdge> =
        fast_hash::map_with_capacity(source.edges.len());
    for e in source.edges.values() {
        if let (Some(&ia), Some(&ib)) = (
            vert_to_dense.get(&e.vertices[0]),
            vert_to_dense.get(&e.vertices[1]),
        ) {
            let d = sub(sel_positions[ia as usize], sel_positions[ib as usize]);
            min_edge_len_sq = min_edge_len_sq.min(dot(d, d));
            edge_lookup.insert(pack_edge(ia, ib), e);
        }
    }
    let tolerance = min_edge_len_sq.sqrt() * 1e-5;
    let scale_limit = tolerance * 1e13;
    let all_within_scale = sel_positions
        .iter()
        .all(|p| p.iter().all(|x| f64::from(*x).abs() <= scale_limit));

    if source.faces.len() + corners > 100000 || source.vertices.len() + corners + f_count > 100000 {
        return Err(unsupported("subdivision exceeds mesh capacity"));
    }

    let mut half_edges: Vec<(u64, u32)> = Vec::with_capacity(corners);
    let mut face_dense_flat: Vec<u32> = Vec::with_capacity(corners);
    let mut face_offsets: Vec<u32> = Vec::with_capacity(f_count + 1);
    face_offsets.push(0);
    let mut face_sorted_flat: Vec<u32> = Vec::with_capacity(corners);
    let mut face_sorted_offsets: Vec<u32> = Vec::with_capacity(f_count + 1);
    face_sorted_offsets.push(0);
    let mut face_inv_len: Vec<f64> = Vec::with_capacity(f_count);
    let mut face_points: Vec<VertexId> = Vec::with_capacity(f_count);
    let mut face_points_pos: Vec<[f32; 3]> = Vec::with_capacity(f_count);
    let mut vf_deg: Vec<u32> = vec![0; v_count];
    let mut sorted_buf: Vec<u32> = Vec::with_capacity(64);
    let mut weight_buf: Vec<(u32, f64)> = Vec::with_capacity(64);

    for (fi, &f) in sel_face_refs.iter().enumerate() {
        if !f.hole_starts.is_empty() {
            return Err(unsupported(
                "subdivision does not support holed faces; explicit tessellation is required",
            ));
        }
        let fi_u32 = fi as u32;
        let dense_start = face_dense_flat.len();
        face_dense_flat.extend(f.vertices.iter().map(|v| vert_to_dense[v]));
        let dense_verts = &face_dense_flat[dense_start..];
        face_offsets.push(face_dense_flat.len() as u32);
        if f.hole_names.is_empty() && (3..=64).contains(&dense_verts.len()) {
            let n = dense_verts.len();
            for k in 0..n {
                let next = if k + 1 == n { 0 } else { k + 1 };
                half_edges.push((pack_edge(dense_verts[k], dense_verts[next]), fi_u32));
            }
        } else {
            f.for_each_boundary_edge(|[va, vb]| {
                half_edges.push((pack_edge(vert_to_dense[&va], vert_to_dense[&vb]), fi_u32));
            })?;
        }

        sorted_buf.clear();
        sorted_buf.extend_from_slice(dense_verts);
        sorted_buf.sort_unstable();
        sorted_buf.dedup();
        for &vi in &sorted_buf {
            vf_deg[vi as usize] += 1;
        }
        face_sorted_flat.extend_from_slice(&sorted_buf);
        face_sorted_offsets.push(face_sorted_flat.len() as u32);

        let inv_len = 1. / f.vertices.len() as f64;
        weight_buf.clear();
        weight_buf.extend(sorted_buf.iter().map(|&vi| (vi, inv_len)));

        let id = add_vertex(out, [0.; 3])?;
        let rec = recipe_dense(
            &sel_positions,
            tolerance,
            scale_limit,
            all_within_scale,
            id,
            &weight_buf,
        )?;
        face_points_pos.push(rec.offset);
        recipes.insert(id, rec);
        face_points.push(id);
        face_inv_len.push(inv_len);
    }

    let mut vf_offsets = Vec::with_capacity(v_count + 1);
    let mut vf_total = 0u32;
    for &d in &vf_deg {
        vf_offsets.push(vf_total);
        vf_total += d;
    }
    vf_offsets.push(vf_total);
    let mut vf_cursor = vf_offsets[..v_count].to_vec();
    let mut vf_flat = vec![0u32; vf_total as usize];
    for (fi, window) in face_sorted_offsets.windows(2).enumerate() {
        for &vi in &face_sorted_flat[window[0] as usize..window[1] as usize] {
            let pos = vf_cursor[vi as usize] as usize;
            vf_flat[pos] = fi as u32;
            vf_cursor[vi as usize] += 1;
        }
    }

    // Sorting `(packed_edge, fi)` yields edges in exact ascending `[VertexId; 2]`
    // order with incident faces in exact ascending `FaceId` order.
    half_edges.sort_unstable();

    let mut ve_deg = vec![0u32; v_count];
    let mut unique_edges = 0usize;
    {
        let mut i = 0usize;
        while i < half_edges.len() {
            let packed = half_edges[i].0;
            let pair = unpack_edge(packed);
            ve_deg[pair[0] as usize] += 1;
            ve_deg[pair[1] as usize] += 1;
            unique_edges += 1;
            i += 1;
            while i < half_edges.len() && half_edges[i].0 == packed {
                i += 1;
            }
        }
    }
    let mut ve_offsets = Vec::with_capacity(v_count + 1);
    let mut ve_total = 0u32;
    for &d in &ve_deg {
        ve_offsets.push(ve_total);
        ve_total += d;
    }
    ve_offsets.push(ve_total);
    let mut ve_cursor = ve_offsets[..v_count].to_vec();
    let mut ve_flat = vec![[0u32; 2]; ve_total as usize];
    let mut sharp_flat: Vec<(u32, f64)> = if decay.is_some() {
        vec![(0, 0.0); ve_total as usize]
    } else {
        Vec::new()
    };
    let mut hard_info: Vec<(u8, [u32; 2])> = if decay.is_none() {
        vec![(0, [0, 0]); v_count]
    } else {
        Vec::new()
    };

    let mut edge_points: FastHashMap<u64, (VertexId, [f32; 3])> =
        fast_hash::map_with_capacity(unique_edges);
    let mut attributes = BTreeMap::new();
    let mut acc_main = DenseWeightAcc::new(v_count);
    let mut acc_tmp = DenseWeightAcc::new(v_count);
    let mut tmp_buf: Vec<(u32, f64)> = Vec::with_capacity(64);

    let mut run_start = 0usize;
    while run_start < half_edges.len() {
        let packed = half_edges[run_start].0;
        let mut run_end = run_start + 1;
        while run_end < half_edges.len() && half_edges[run_end].0 == packed {
            run_end += 1;
        }
        let adj_len = run_end - run_start;
        let pair = unpack_edge(packed);
        let e = edge_lookup[&packed];
        if decay.is_none() && e.crease != 0. && e.crease != 1. {
            return Err(unsupported(
                "subdivision supports binary crease values 0 or 1 only",
            ));
        }
        let hard = adj_len == 1 || e.crease == 1.;
        let sharpness = if adj_len == 1 {
            1.
        } else {
            f64::from(e.crease)
        };
        for (slot, &vi) in pair.iter().enumerate() {
            let other = pair[1 - slot];
            let pos = ve_cursor[vi as usize] as usize;
            ve_flat[pos] = pair;
            if decay.is_some() {
                sharp_flat[pos] = (other, sharpness);
            } else if hard {
                let entry = &mut hard_info[vi as usize];
                if entry.0 < 2 {
                    entry.1[entry.0 as usize] = other;
                }
                entry.0 = entry.0.saturating_add(1);
            }
            ve_cursor[vi as usize] += 1;
        }

        if hard {
            weight_buf.clear();
            weight_buf.push((pair[0], 0.5));
            if pair[1] != pair[0] {
                weight_buf.push((pair[1], 0.5));
            }
        } else if adj_len == 2 {
            acc_main.clear();
            acc_main.add_one(pair[0], 0.25);
            acc_main.add_one(pair[1], 0.25);
            for &(_, fi) in &half_edges[run_start..run_end] {
                let fi_usize = fi as usize;
                let f_start = face_sorted_offsets[fi_usize] as usize;
                let f_end = face_sorted_offsets[fi_usize + 1] as usize;
                acc_main.add_face_weight(
                    &face_sorted_flat[f_start..f_end],
                    face_inv_len[fi_usize],
                    0.25,
                );
            }
            acc_main.snapshot(&mut weight_buf);
            if decay.is_some() && e.crease > 0.0 {
                acc_tmp.clear();
                acc_tmp.add_scaled(&weight_buf, 1. - f64::from(e.crease));
                acc_tmp.add_edge_average(pair, f64::from(e.crease));
                acc_tmp.snapshot(&mut weight_buf);
            }
        } else {
            return Err(unsupported("subdivision requires manifold edges"));
        }

        let id = add_vertex(out, [0.; 3])?;
        let rec = recipe_dense(
            &sel_positions,
            tolerance,
            scale_limit,
            all_within_scale,
            id,
            &weight_buf,
        )?;
        let pos = rec.offset;
        recipes.insert(id, rec);
        edge_points.insert(packed, (id, pos));
        let child_crease = decay.map_or(e.crease, |d| (e.crease - d).max(0.));
        // Child edges reference freshly allocated edge-point vertices, so
        // rebuild_edges always initializes them to (seam=false, crease=0.0).
        if e.seam || child_crease != 0.0 {
            for vi in pair {
                attributes.insert(key([sel_verts[vi as usize], id]), (e.seam, child_crease));
            }
        }
        run_start = run_end;
    }

    let smooth_topo = SmoothTopology {
        ve_offsets: &ve_offsets,
        ve_flat: &ve_flat,
        vf_offsets: &vf_offsets,
        vf_flat: &vf_flat,
        face_sorted_offsets: &face_sorted_offsets,
        face_sorted_flat: &face_sorted_flat,
        face_inv_len: &face_inv_len,
    };
    let mut vertex_new_pos: Vec<[f32; 3]> = Vec::with_capacity(v_count);
    for (vi_usize, &v) in sel_verts.iter().enumerate() {
        let vi = vi_usize as u32;
        if decay.is_some() {
            let e_start = ve_offsets[vi_usize] as usize;
            let e_end = ve_offsets[vi_usize + 1] as usize;
            let neighbors = &mut sharp_flat[e_start..e_end];
            neighbors.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
            let second = neighbors.get(1).map_or(0., |p| p.1);
            let third = neighbors.get(2).map_or(0., |p| p.1);
            if second == 0. {
                smooth_weights_dense(vi, &smooth_topo, &mut acc_main, &mut weight_buf)?;
            } else {
                acc_main.clear();
                if second < 1. {
                    smooth_weights_dense(vi, &smooth_topo, &mut acc_tmp, &mut tmp_buf)?;
                    acc_main.add_scaled(&tmp_buf, 1. - second);
                }
                if second > third {
                    let blend = second - third;
                    acc_main.add_one(vi, 0.75 * blend);
                    for &(n, _) in neighbors.iter().take(2) {
                        acc_main.add_one(n, 0.125 * blend);
                    }
                }
                if third > 0. {
                    acc_main.add_one(vi, third);
                }
                acc_main.snapshot(&mut weight_buf);
            }
        } else {
            let (hard_count, hard_pair) = hard_info[vi_usize];
            if hard_count >= 3 {
                weight_buf.clear();
                weight_buf.push((vi, 1.0));
            } else if hard_count == 2 {
                weight_buf.clear();
                weight_buf.push((vi, 0.75));
                weight_buf.push((hard_pair[0], 0.125));
                weight_buf.push((hard_pair[1], 0.125));
                weight_buf.sort_unstable_by_key(|&(idx, _)| idx);
            } else {
                smooth_weights_dense(vi, &smooth_topo, &mut acc_main, &mut weight_buf)?;
            }
        }
        let rec = recipe_dense(
            &sel_positions,
            tolerance,
            scale_limit,
            all_within_scale,
            v,
            &weight_buf,
        )?;
        vertex_new_pos.push(rec.offset);
        recipes.insert(v, rec);
    }

    let source_has_game_attrs = !source.game_attributes.is_empty();
    if full_mesh {
        out.faces.clear();
        if source_has_game_attrs {
            out.game_attributes.uv1.clear();
            out.game_attributes.colors.clear();
        }
    } else {
        for &fid in &sel_faces {
            out.faces.remove(&fid);
            if source_has_game_attrs {
                out.game_attributes.uv1.remove(&fid);
                out.game_attributes.colors.remove(&fid);
            }
        }
    }

    let mut generated = Vec::with_capacity(corners);
    let mut face_edge_pts: Vec<(VertexId, [f32; 3])> = Vec::with_capacity(64);
    let mut face_edge_mids: Vec<[f32; 2]> = Vec::with_capacity(64);
    for (fi, (&fid, &f)) in sel_faces.iter().zip(&sel_face_refs).enumerate() {
        let n = f.vertices.len();
        let dense_verts =
            &face_dense_flat[face_offsets[fi] as usize..face_offsets[fi + 1] as usize];
        let face_pt_id = face_points[fi];
        let face_pt_pos = face_points_pos[fi];
        let center = std::array::from_fn(|k| {
            (f.corner_uvs.iter().map(|uv| f64::from(uv[k])).sum::<f64>() / n as f64) as f32
        });
        let has_game_attrs = source_has_game_attrs
            && (source.game_attributes.uv1.contains_key(&fid)
                || source.game_attributes.colors.contains_key(&fid));
        let center_weights: Vec<(usize, f32)> = if has_game_attrs {
            (0..n).map(|j| (j, 1. / n as f32)).collect()
        } else {
            Vec::new()
        };
        face_edge_pts.clear();
        face_edge_mids.clear();
        for i in 0..n {
            let next = if i + 1 == n { 0 } else { i + 1 };
            face_edge_pts.push(edge_points[&pack_edge(dense_verts[i], dense_verts[next])]);
            face_edge_mids.push(std::array::from_fn(|k| {
                ((f64::from(f.corner_uvs[i][k]) + f64::from(f.corner_uvs[next][k])) * 0.5) as f32
            }));
        }
        for i in 0..n {
            let previous = if i == 0 { n - 1 } else { i - 1 };
            let next = if i + 1 == n { 0 } else { i + 1 };
            let vi = dense_verts[i];
            let (e_next_id, e_next_pos) = face_edge_pts[i];
            let (e_prev_id, e_prev_pos) = face_edge_pts[previous];
            let diag = child_diagonal_positions([
                vertex_new_pos[vi as usize],
                e_next_pos,
                face_pt_pos,
                e_prev_pos,
            ])?;
            let id = FaceId(alloc(out)?);
            out.faces.insert(
                id,
                PolyFace {
                    quad_diagonal: Some(diag),
                    shading: f.shading,
                    vertices: vec![f.vertices[i], e_next_id, face_pt_id, e_prev_id],
                    corner_uvs: vec![
                        f.corner_uvs[i],
                        face_edge_mids[i],
                        center,
                        face_edge_mids[previous],
                    ],
                    material: f.material,
                    hole_starts: vec![],
                    hole_names: vec![],
                },
            );
            if has_game_attrs {
                let weights = [
                    vec![(i, 1.)],
                    vec![(i, 0.5), (next, 0.5)],
                    center_weights.clone(),
                    vec![(previous, 0.5), (i, 0.5)],
                ];
                attribute_transfer::corners(source, out, fid, id, &weights);
            }
            provenance.insert(id, vec![fid]);
            generated.push(id);
        }
    }
    Ok(RepeatOutput {
        roles: BTreeMap::from([
            ("faces".into(), generated.clone()),
            ("quads".into(), generated),
        ]),
        edge_attributes: attributes,
    })
}

#[cfg(test)]
mod child_diagonal_tests {
    use super::*;

    fn fixture(points: [[f32; 3]; 4]) -> (PolyFace, BTreeMap<VertexId, PositionRecipe>) {
        let vertices = [VertexId(1), VertexId(2), VertexId(3), VertexId(4)];
        let recipes = vertices
            .into_iter()
            .zip(points)
            .map(|(vertex, offset)| {
                (
                    vertex,
                    PositionRecipe {
                        vertex,
                        terms: vec![],
                        matrix: IDENTITY,
                        offset,
                    },
                )
            })
            .collect();
        (
            PolyFace {
                vertices: vertices.to_vec(),
                corner_uvs: vec![[0.; 2]; 4],
                material: 0,
                shading: FaceShading::Flat,
                quad_diagonal: None,
                hole_starts: vec![],
                hole_names: vec![],
            },
            recipes,
        )
    }

    #[test]
    fn preferred_diagonal_is_stable_and_both_invalid_diagonals_reject() {
        let (face, recipes) = fixture([[0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [0., 1., 0.]]);
        assert_eq!(
            child_diagonal(&face, &recipes).unwrap(),
            QuadDiagonal::ZeroTwo
        );
        let (face, recipes) = fixture([[0., 0., 0.], [1., 0., 0.], [0.2, 0.2, 0.], [0., 1., 0.]]);
        // This ordering's 0-2 diagonal is valid; its rotated counterpart below
        // requires the alternative while leaving coordinates unchanged.
        assert_eq!(
            child_diagonal(&face, &recipes).unwrap(),
            QuadDiagonal::ZeroTwo
        );
        let (face, recipes) = fixture([[1., 0., 0.], [0.2, 0.2, 0.], [0., 1., 0.], [0., 0., 0.]]);
        assert_eq!(
            child_diagonal(&face, &recipes).unwrap(),
            QuadDiagonal::OneThree
        );
        let (face, recipes) = fixture([[0., 0., 0.], [1., 1., 0.], [0., 1., 0.], [1., 0., 0.]]);
        assert!(child_diagonal(&face, &recipes).is_err());
        let (face, recipes) = fixture([[0., 0., 0.], [1., 0., 0.], [2., 0., 0.], [3., 0., 0.]]);
        assert!(child_diagonal(&face, &recipes).is_err());
    }

    #[test]
    fn dense_subdivision_binary_and_semi_sharp_preserve_topology_creases_and_determinism() {
        // Multi-level smooth subdivision on a box.
        let mut mesh = PolyMesh::default();
        primitive_mesh(
            &mut mesh,
            &Primitive::Box {
                size: [2.0, 2.0, 2.0],
            },
        )
        .unwrap();
        rebuild_edges(&mut mesh).unwrap();
        for _ in 0..3 {
            let faces: Vec<FaceId> = mesh.faces.keys().copied().collect();
            let plan = crate::plan(&mesh, &Operation::Subdivide { faces }).unwrap();
            mesh = crate::evaluate_reference(&plan).unwrap();
        }
        assert_eq!(mesh.faces.len(), 6 * 64);
        assert_eq!(mesh.vertices.len(), 386);
        validate(&mesh).unwrap();

        // Semi-sharp subdivision with mixed fractional creases and seam flags.
        let mut creased = PolyMesh::default();
        primitive_mesh(
            &mut creased,
            &Primitive::Box {
                size: [2.0, 3.0, 4.0],
            },
        )
        .unwrap();
        rebuild_edges(&mut creased).unwrap();
        for (idx, edge) in creased.edges.values_mut().enumerate() {
            edge.crease = match idx % 4 {
                0 => 0.0,
                1 => 0.5,
                2 => 0.75,
                _ => 1.0,
            };
            edge.seam = idx % 3 == 0;
        }
        let faces: Vec<FaceId> = creased.faces.keys().copied().collect();
        // Binary subdivision must reject fractional creases.
        assert!(
            crate::plan(
                &creased,
                &Operation::Subdivide {
                    faces: faces.clone()
                }
            )
            .is_err()
        );
        // Semi-sharp subdivision must succeed deterministically across passes.
        let plan_a = crate::plan(
            &creased,
            &Operation::SubdivideSemiSharp {
                faces: faces.clone(),
                decay: 0.25,
            },
        )
        .unwrap();
        let plan_b = crate::plan(
            &creased,
            &Operation::SubdivideSemiSharp { faces, decay: 0.25 },
        )
        .unwrap();
        assert_eq!(plan_a, plan_b);
        let sub1 = crate::evaluate_reference(&plan_a).unwrap();
        assert_eq!(sub1.faces.len(), 24);
        validate(&sub1).unwrap();
        assert!(sub1.edges.values().any(|e| e.crease == 0.25));
        assert!(sub1.edges.values().any(|e| e.crease == 0.5));
        assert!(sub1.edges.values().any(|e| e.crease == 0.75));
        assert!(sub1.edges.values().any(|e| e.seam));
    }

    #[test]
    fn subdivide_levels_matches_sequential_subdivide_bit_exact() {
        fn sorted_vertex_bits(mesh: &PolyMesh) -> Vec<[u32; 3]> {
            let mut pts: Vec<[u32; 3]> = mesh
                .vertices
                .values()
                .map(|p| p.map(f32::to_bits))
                .collect();
            pts.sort_unstable();
            pts
        }

        for with_creases in [false, true] {
            let mut base = PolyMesh::default();
            primitive_mesh(
                &mut base,
                &Primitive::Box {
                    size: [2.0, 3.0, 4.0],
                },
            )
            .unwrap();
            rebuild_edges(&mut base).unwrap();
            if with_creases {
                for (idx, edge) in base.edges.values_mut().enumerate() {
                    if idx.is_multiple_of(3) {
                        edge.crease = 1.0;
                    }
                    if idx.is_multiple_of(2) {
                        edge.seam = true;
                    }
                }
            }

            let mut sequential = base.clone();
            for _ in 0..4 {
                let faces: Vec<FaceId> = sequential.faces.keys().copied().collect();
                let p = crate::plan(&sequential, &Operation::Subdivide { faces }).unwrap();
                sequential = crate::evaluate_reference(&p).unwrap();
            }

            let faces: Vec<FaceId> = base.faces.keys().copied().collect();
            let fast_plan = crate::plan(
                &base,
                &Operation::Game(crate::game::GameOperation::Edit {
                    faces,
                    edit: crate::game::Edit::SubdivideLevels { levels: 4 },
                }),
            )
            .unwrap();
            let fast = crate::evaluate_reference(&fast_plan).unwrap();

            assert_eq!(fast.vertices.len(), sequential.vertices.len());
            assert_eq!(fast.edges.len(), sequential.edges.len());
            assert_eq!(fast.faces.len(), sequential.faces.len());
            assert_eq!(fast.faces.len(), 6 * 256);
            assert_eq!(fast.vertices.len(), 1538);
            assert_eq!(sorted_vertex_bits(&fast), sorted_vertex_bits(&sequential));
            assert_eq!(fast.edges, sequential.edges);
            validate(&fast).unwrap();
        }
    }
}
