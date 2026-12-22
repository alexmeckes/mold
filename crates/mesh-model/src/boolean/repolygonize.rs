//! Attribute barycentric transfer (`UV0`, `UV1`, `COLOR_0`), planar coplanar re-polygonalization,
//! authored `seam`/`crease` preservation, `$role` & `edge_roles["intersection"]` assembly,
//! and public orchestration APIs for exact local arrangement Booleans.

use super::arrangement::{Arrangement, InputTri, MAX_ARRANGEMENT_TRIANGLES, build_arrangement};
use super::classify::{ArrangementBooleanKind, BooleanMode, classify_arrangement};
use super::implicit::ImplicitArena;
use super::snap_round::{
    SnapRoundedMesh, SnapVert, quantize_and_snap_round, repair_quantization_intersections,
};
use super::{BooleanKind, BooleanOutput};
use crate::{
    EdgeId, FaceId, FaceShading, IDENTITY, ModelError, PolyEdge, PolyMesh, PositionRecipe,
    VertexId, add_face, add_vertex, alloc, game, key, rebuild_edges, rebuild_edges_with_boundary,
    unsupported, validate,
};
use std::collections::{BTreeMap, BTreeSet};

/// Options controlling the exact local arrangement Boolean engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArrangementOptions {
    /// Inside/outside classification oracle (`ExactSolid` for closed solids, `GeneralizedWinding`
    /// for open/noisy shells).
    pub mode: BooleanMode,
    /// Re-merge coplanar sub-triangles originating from the same planar input face into clean
    /// polygons (up to 64 corners) when planarity and attribute continuity are preserved.
    pub repolygonize: bool,
    /// Interpolate `UV0`, `UV1`, and `COLOR_0` barycentrically across every surviving face
    /// (supporting non-constant per-face colors and second UV channels).
    pub transfer_attributes: bool,
    /// Enable guaranteed-manifold `f32` snap-rounding (pinch separation, link-condition edge
    /// collapses, anti-inversion edge flips, and bounded ULP intersection repair).
    pub snap_round: bool,
}

impl Default for ArrangementOptions {
    fn default() -> Self {
        Self {
            mode: BooleanMode::ExactSolid,
            repolygonize: true,
            transfer_attributes: true,
            snap_round: true,
        }
    }
}

/// Output mesh and diagnostic statistics from an exact local arrangement Boolean.
#[derive(Clone, Debug)]
pub struct ArrangementReport {
    pub mesh: PolyMesh,
    pub output_roles: BTreeMap<String, Vec<FaceId>>,
    pub edge_roles: BTreeMap<String, Vec<[VertexId; 2]>>,
    pub untouched_triangles: usize,
    pub split_triangles: usize,
    pub snap_collapsed_edges: usize,
    pub pinch_disambiguations: usize,
}

/// Run a binary exact local arrangement Boolean (`Union`, `Difference`, `Intersection`, or `Xor`)
/// between `source` and `operand`.
pub fn boolean_arrangement(
    source: &PolyMesh,
    operand: &PolyMesh,
    kind: ArrangementBooleanKind,
    options: ArrangementOptions,
) -> Result<ArrangementReport, ModelError> {
    boolean_arrangement_nary(&[source, operand], kind, options)
}

/// Run a single-pass N-ary exact local arrangement Boolean across `operands` (`operands.len() >= 2`).
///
/// Semantics:
/// - `Union`: `A0 ∪ A1 ∪ ... ∪ Ak`
/// - `Difference`: `A0 \ (A1 ∪ ... ∪ Ak)`
/// - `Intersection`: `A0 ∩ A1 ∩ ... ∩ Ak`
/// - `Xor`: symmetric difference (odd parity across operands)
pub fn boolean_arrangement_nary(
    operands: &[&PolyMesh],
    kind: ArrangementBooleanKind,
    options: ArrangementOptions,
) -> Result<ArrangementReport, ModelError> {
    if operands.len() < 2 {
        return Err(unsupported(
            "Boolean arrangement requires at least 2 operands",
        ));
    }
    if options.mode == BooleanMode::ExactSolid {
        for m in operands {
            validate_operand_solid(m)?;
        }
    } else {
        for m in operands {
            if m.faces.is_empty() || m.vertices.is_empty() {
                return Err(unsupported("Boolean arrangement requires non-empty meshes"));
            }
        }
    }

    let mut out = PolyMesh::default();
    let mut recipes = BTreeMap::new();
    let mut provenance = BTreeMap::new();
    let (bool_out, stats) = execute_arrangement_into(
        operands,
        kind,
        options,
        &BTreeMap::new(),
        &mut out,
        &mut recipes,
        &mut provenance,
    )?;

    Ok(ArrangementReport {
        mesh: out,
        output_roles: bool_out.roles,
        edge_roles: bool_out.edge_roles,
        untouched_triangles: stats.untouched_triangles,
        split_triangles: stats.split_triangles,
        snap_collapsed_edges: stats.snap_collapsed_edges,
        pinch_disambiguations: stats.pinch_disambiguations,
    })
}

/// Convenience wrapper matching `BooleanKind` (`Union`, `Difference`, `Intersection`) with default
/// exact solid options.
pub fn boolean_solid_arrangement(
    source: &PolyMesh,
    operand: &PolyMesh,
    kind: BooleanKind,
) -> Result<ArrangementReport, ModelError> {
    boolean_arrangement(source, operand, kind.into(), ArrangementOptions::default())
}

impl From<BooleanKind> for ArrangementBooleanKind {
    fn from(kind: BooleanKind) -> Self {
        match kind {
            BooleanKind::Union => Self::Union,
            BooleanKind::Difference => Self::Difference,
            BooleanKind::Intersection => Self::Intersection,
        }
    }
}

struct ArrangementStats {
    untouched_triangles: usize,
    split_triangles: usize,
    snap_collapsed_edges: usize,
    pinch_disambiguations: usize,
}

/// Internal entry point used by `Operation::BooleanSolid` / `Operation::AttributedBooleanSolid`
/// when routing high-poly (>4,096 tri) or complex/curved solids through the arrangement engine.
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_arrangement_solid(
    source: &PolyMesh,
    out: &mut PolyMesh,
    kind: BooleanKind,
    operand: &PolyMesh,
    operand_roles: &BTreeMap<String, Vec<FaceId>>,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<BooleanOutput, ModelError> {
    if operand_roles.len() > 128
        || operand_roles.iter().any(|(name, ids)| {
            name.is_empty()
                || name.len() > 80
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.')
                || ids.len() > MAX_ARRANGEMENT_TRIANGLES
                || ids.iter().any(|id| !operand.faces.contains_key(id))
        })
    {
        return Err(crate::invalid("invalid Boolean operand roles"));
    }
    validate_operand_solid(source)?;
    validate_operand_solid(operand)?;

    let (bool_out, _stats) = execute_arrangement_into(
        &[source, operand],
        kind.into(),
        ArrangementOptions::default(),
        operand_roles,
        out,
        recipes,
        provenance,
    )?;
    Ok(bool_out)
}

fn validate_operand_solid(m: &PolyMesh) -> Result<(), ModelError> {
    if m.faces.is_empty() || m.vertices.is_empty() {
        return Err(unsupported("Boolean requires nonempty closed solids"));
    }
    validate(m)?;
    if m.edges.is_empty() {
        return Err(unsupported("Boolean operands must be closed solids"));
    }
    // Check closedness (every boundary edge shared by 2 faces) & outward solid orientation.
    let mut edge_counts: BTreeMap<[VertexId; 2], usize> = BTreeMap::new();
    for f in m.faces.values() {
        f.for_each_boundary_edge(|e| {
            *edge_counts.entry(key(e)).or_insert(0) += 1;
        })?;
    }
    if edge_counts.values().any(|&c| c != 2) {
        return Err(unsupported("Boolean operands must be closed solids"));
    }
    crate::solid_orientation::certify(m)?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn execute_arrangement_into(
    operands: &[&PolyMesh],
    kind: ArrangementBooleanKind,
    options: ArrangementOptions,
    operand_roles: &BTreeMap<String, Vec<FaceId>>,
    out: &mut PolyMesh,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<(BooleanOutput, ArrangementStats), ModelError> {
    let arr = build_arrangement(operands)?;
    let classified = classify_arrangement(&arr, operands.len(), kind, options.mode)?;
    if classified.tris.is_empty() {
        return Err(unsupported("Boolean result is empty"));
    }

    let snap = quantize_and_snap_round(
        &arr.arena,
        classified.tris,
        &arr.input_tris,
        options.snap_round,
        classified.pinch_disambiguations,
    )?;
    if snap.tris.is_empty() {
        return Err(unsupported("Boolean result is empty after snap-rounding"));
    }

    let (bool_out, explicit_vids) = assemble_mesh(
        operands,
        &arr,
        &snap,
        kind,
        options,
        operand_roles,
        out,
        recipes,
        provenance,
    )?;

    if options.mode == BooleanMode::ExactSolid {
        rebuild_edges(out)?;
        if options.snap_round {
            repair_quantization_intersections(out, &explicit_vids)?;
        }
        // Keep PositionRecipes synchronized if any vertex was nudged by 1..=8 ULPs.
        for (&vid, pos) in &out.vertices {
            if let Some(r) = recipes.get_mut(&vid) {
                r.offset = *pos;
            }
        }
        validate(out)?;
        crate::solid_orientation::certify(out)?;
    } else {
        rebuild_edges_with_boundary(out)?;
    }

    Ok((
        bool_out,
        ArrangementStats {
            untouched_triangles: arr.untouched_triangles,
            split_triangles: arr.split_triangles,
            snap_collapsed_edges: snap.collapsed_edges,
            pinch_disambiguations: snap.pinch_disambiguations,
        },
    ))
}

/// Candidate polygon ready to be materialized into `PolyMesh`.
struct OutputPolygon {
    verts: Vec<usize>,
    uv0: Vec<[f32; 2]>,
    uv1: Option<Vec<[f32; 2]>>,
    colors: Option<Vec<[f32; 4]>>,
    mesh_idx: usize,
    orig_face_id: FaceId,
    material: u32,
    shading: FaceShading,
}

#[allow(clippy::too_many_arguments)]
fn assemble_mesh(
    operands: &[&PolyMesh],
    arr: &Arrangement,
    snap: &SnapRoundedMesh,
    kind: ArrangementBooleanKind,
    options: ArrangementOptions,
    operand_roles: &BTreeMap<String, Vec<FaceId>>,
    out: &mut PolyMesh,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<(BooleanOutput, BTreeSet<VertexId>), ModelError> {
    out.game_attributes = game::Attributes::default();
    out.vertices.clear();
    out.faces.clear();
    out.edges.clear();
    recipes.clear();
    provenance.clear();

    // 1. Add all snap-rounded vertices deterministically.
    let mut local_to_vid: Vec<VertexId> = Vec::with_capacity(snap.verts.len());
    let mut explicit_vids: BTreeSet<VertexId> = BTreeSet::new();
    for sv in &snap.verts {
        let vid = add_vertex(out, sv.pos)?;
        if sv.is_explicit {
            explicit_vids.insert(vid);
        }
        recipes.insert(
            vid,
            PositionRecipe {
                vertex: vid,
                terms: vec![],
                matrix: IDENTITY,
                offset: sv.pos,
            },
        );
        local_to_vid.push(vid);
    }

    // 2. Interpolate per-corner UV0 / UV1 / COLOR_0 for every surviving triangle.
    let any_uv1 = options.transfer_attributes && arr.input_tris.iter().any(|t| t.uv1.is_some());
    let any_colors =
        options.transfer_attributes && arr.input_tris.iter().any(|t| t.colors.is_some());

    let mut tri_polys: Vec<OutputPolygon> = Vec::with_capacity(snap.tris.len());
    for st in &snap.tris {
        let orig = &arr.input_tris[st.contributor.input_tri_idx];
        let mut uv0 = Vec::with_capacity(3);
        let mut uv1 = any_uv1.then(|| Vec::with_capacity(3));
        let mut colors = any_colors.then(|| Vec::with_capacity(3));

        for &lv in &st.verts {
            let aid = snap.verts[lv].orig_arena_id;
            let w = barycentric_weights_on_tri(&arr.arena, orig, aid);
            uv0.push(interp_vec2(orig.uv0, w));
            if let Some(ref mut u1) = uv1 {
                let src = orig.uv1.unwrap_or([[0.0, 0.0]; 3]);
                u1.push(interp_vec2(src, w));
            }
            if let Some(ref mut cols) = colors {
                let src = orig.colors.unwrap_or([[1.0, 1.0, 1.0, 1.0]; 3]);
                cols.push(interp_vec4_clamped(src, w));
            }
        }

        tri_polys.push(OutputPolygon {
            verts: st.verts.to_vec(),
            uv0,
            uv1,
            colors,
            mesh_idx: orig.mesh_idx,
            orig_face_id: orig.face_id,
            material: orig.material,
            shading: orig.shading,
        });
    }

    // 3. Optional planar coplanar re-polygonalization (groups triangles from the same original
    //    planar face and merges across shared internal edges when strictly simple, planar,
    //    <= 64 corners, and attribute-continuous).
    let final_polys = if options.repolygonize {
        repolygonize_planar_faces(tri_polys, &snap.verts, &local_to_vid, out)
    } else {
        tri_polys
    };

    // 4. Emit faces, game attributes, provenance, and `$role` outputs.
    let mut roles: BTreeMap<String, Vec<FaceId>> = BTreeMap::from([
        ("faces".into(), Vec::with_capacity(final_polys.len())),
        ("source_surfaces".into(), Vec::new()),
        ("operand_surfaces".into(), Vec::new()),
        ("cut_surfaces".into(), Vec::new()),
    ]);
    let mut face_mesh_idx: BTreeMap<FaceId, usize> = BTreeMap::new();

    for poly in final_polys {
        let fverts: Vec<VertexId> = poly.verts.iter().map(|&lv| local_to_vid[lv]).collect();
        let fid = add_face(out, fverts, poly.uv0, poly.material)?;
        out.faces.get_mut(&fid).unwrap().shading = poly.shading;
        if let Some(u1) = poly.uv1 {
            out.game_attributes.uv1.insert(fid, u1);
        }
        if let Some(cols) = poly.colors {
            out.game_attributes.colors.insert(fid, cols);
        }
        roles.get_mut("faces").unwrap().push(fid);
        face_mesh_idx.insert(fid, poly.mesh_idx);

        if poly.mesh_idx == 0 {
            provenance.insert(fid, vec![poly.orig_face_id]);
            roles.get_mut("source_surfaces").unwrap().push(fid);
        } else {
            if poly.mesh_idx == 1 {
                for (name, parents) in operand_roles {
                    if parents.contains(&poly.orig_face_id) {
                        roles
                            .entry(format!("operand.{name}"))
                            .or_default()
                            .push(fid);
                    }
                }
            }
            provenance.insert(fid, Vec::new());
            roles.get_mut("operand_surfaces").unwrap().push(fid);
            if kind == ArrangementBooleanKind::Difference {
                roles.get_mut("cut_surfaces").unwrap().push(fid);
            }
        }
    }

    // 5. Build `edge_roles["intersection"]`, UV chart seams, and preserve authored `seam`/`crease`
    //    edges where an output edge is a subsegment of an authored input edge.
    let edge_roles = populate_edges_and_intersection_roles(
        operands,
        &arr.arena,
        snap,
        &local_to_vid,
        &face_mesh_idx,
        out,
    )?;

    Ok((BooleanOutput { roles, edge_roles }, explicit_vids))
}

/// Merge adjacent triangles belonging to the same `(mesh_idx, orig_face_id, material, shading)`
/// group into clean planar polygons (`<= 64` corners) whenever merging produces a strictly simple,
/// planar, valid `PolyFace` with continuous corner attributes.
fn repolygonize_planar_faces(
    polys: Vec<OutputPolygon>,
    snap_verts: &[SnapVert],
    local_to_vid: &[VertexId],
    mesh_with_verts: &PolyMesh,
) -> Vec<OutputPolygon> {
    // Group polygon indices by original face identity.
    let mut groups: BTreeMap<(usize, FaceId, u32, u8), Vec<usize>> = BTreeMap::new();
    for (pi, p) in polys.iter().enumerate() {
        let sh = match p.shading {
            FaceShading::Flat => 0,
            FaceShading::Smooth => 1,
        };
        groups
            .entry((p.mesh_idx, p.orig_face_id, p.material, sh))
            .or_default()
            .push(pi);
    }

    let mut polys_opt: Vec<Option<OutputPolygon>> = polys.into_iter().map(Some).collect();
    let mut out = Vec::with_capacity(polys_opt.len());

    for (_group_key, mut indices) in groups {
        if indices.len() <= 1 {
            if let Some(i) = indices.pop()
                && let Some(p) = polys_opt[i].take()
            {
                out.push(p);
            }
            continue;
        }

        // Only merge faces that are coplanar (check normal alignment across group).
        let mut active: Vec<OutputPolygon> = indices
            .into_iter()
            .filter_map(|i| polys_opt[i].take())
            .collect();

        // Greedily merge pairs sharing exactly one opposite directed edge (u -> v and v -> u).
        let mut changed = true;
        while changed && active.len() > 1 {
            changed = false;
            // Map directed edge `(a, b)` -> `(poly_idx, corner_idx)`.
            let mut dir_edge: BTreeMap<(usize, usize), (usize, usize)> = BTreeMap::new();
            for (pi, p) in active.iter().enumerate() {
                let n = p.verts.len();
                for i in 0..n {
                    dir_edge.insert((p.verts[i], p.verts[(i + 1) % n]), (pi, i));
                }
            }

            let mut merge_choice: Option<(usize, usize, OutputPolygon)> = None;
            for (&(u, v), &(p1, i1)) in &dir_edge {
                if let Some(&(p2, i2)) = dir_edge.get(&(v, u)) {
                    if p1 >= p2 {
                        continue;
                    }
                    if let Some(merged) = try_merge_polygons(
                        &active[p1],
                        i1,
                        &active[p2],
                        i2,
                        snap_verts,
                        local_to_vid,
                        mesh_with_verts,
                    ) {
                        merge_choice = Some((p1, p2, merged));
                        break;
                    }
                }
            }

            if let Some((p1, p2, merged)) = merge_choice {
                active[p1] = merged;
                active.remove(p2);
                changed = true;
            }
        }
        out.extend(active);
    }

    out
}

fn try_merge_polygons(
    a: &OutputPolygon,
    ea: usize,
    b: &OutputPolygon,
    eb: usize,
    snap_verts: &[SnapVert],
    local_to_vid: &[VertexId],
    mesh_with_verts: &PolyMesh,
) -> Option<OutputPolygon> {
    let na = a.verts.len();
    let nb = b.verts.len();
    let new_len = na + nb - 2;
    if !(3..=64).contains(&new_len) {
        return None;
    }

    // Verify UV0/UV1/COLOR_0 continuity at shared endpoints `u = a[ea] == b[(eb+1)%nb]`
    // and `v = a[(ea+1)%na] == b[eb]`.
    let ea_next = (ea + 1) % na;
    let eb_next = (eb + 1) % nb;
    if !uv_close(a.uv0[ea], b.uv0[eb_next]) || !uv_close(a.uv0[ea_next], b.uv0[eb]) {
        return None;
    }
    if let (Some(au1), Some(bu1)) = (&a.uv1, &b.uv1)
        && (!uv_close(au1[ea], bu1[eb_next]) || !uv_close(au1[ea_next], bu1[eb]))
    {
        return None;
    }
    if let (Some(ac), Some(bc)) = (&a.colors, &b.colors)
        && (!color_close(ac[ea], bc[eb_next]) || !color_close(ac[ea_next], bc[eb]))
    {
        return None;
    }

    // Splice loops:
    // Start at `a[ea_next]`, walk around `a` ending at `a[ea]` (na vertices),
    // then walk `b[(eb+2)%nb .. b[eb]]` excluding `b[eb_next]` and `b[eb]` (nb - 2 vertices).
    let mut verts = Vec::with_capacity(new_len);
    let mut uv0 = Vec::with_capacity(new_len);
    let mut uv1 = a.uv1.as_ref().map(|_| Vec::with_capacity(new_len));
    let mut colors = a.colors.as_ref().map(|_| Vec::with_capacity(new_len));

    for k in 0..na {
        let idx = (ea_next + k) % na;
        verts.push(a.verts[idx]);
        uv0.push(a.uv0[idx]);
        if let (Some(dst), Some(src)) = (&mut uv1, &a.uv1) {
            dst.push(src[idx]);
        }
        if let (Some(dst), Some(src)) = (&mut colors, &a.colors) {
            dst.push(src[idx]);
        }
    }
    for k in 2..nb {
        let idx = (eb + k) % nb;
        verts.push(b.verts[idx]);
        uv0.push(b.uv0[idx]);
        if let (Some(dst), Some(src)) = (&mut uv1, &b.uv1) {
            dst.push(src[idx]);
        }
        if let (Some(dst), Some(src)) = (&mut colors, &b.colors) {
            dst.push(src[idx]);
        }
    }

    // Reject self-pinching loops (duplicate vertex in merged boundary — would create a hole or pinch).
    let unique: BTreeSet<usize> = verts.iter().copied().collect();
    if unique.len() != verts.len() {
        return None;
    }

    // Verify strict planarity, non-degeneracy, and simple polygon triangulation via `mesh_model::face_projection`
    // and `face_triangles`!
    let candidate_face = crate::PolyFace {
        quad_diagonal: None,
        shading: a.shading,
        vertices: verts.iter().map(|&lv| local_to_vid[lv]).collect(),
        corner_uvs: uv0.clone(),
        material: a.material,
        hole_starts: Vec::new(),
        hole_names: Vec::new(),
    };

    // Check normal alignment with `a` so we never invert winding.
    let na_vec = poly_normal(&a.verts, snap_verts);
    let nb_vec = poly_normal(&b.verts, snap_verts);
    let la = dot3(na_vec, na_vec).sqrt();
    let lb = dot3(nb_vec, nb_vec).sqrt();
    if la <= 1e-18 || lb <= 1e-18 || dot3(na_vec, nb_vec) < 0.999999 * la * lb {
        return None;
    }

    if crate::face_projection(mesh_with_verts, &candidate_face).is_err() {
        return None;
    }
    let tris = crate::face_triangles(mesh_with_verts, &candidate_face).ok()?;
    if tris.len() != verts.len() - 2 {
        return None;
    }
    for corners in tris {
        let p0 = snap_verts[verts[corners[0]]].pos;
        let p1 = snap_verts[verts[corners[1]]].pos;
        let p2 = snap_verts[verts[corners[2]]].pos;
        if mesh_core::triangle_degenerate([p0, p1, p2]) {
            return None;
        }
    }

    Some(OutputPolygon {
        verts,
        uv0,
        uv1,
        colors,
        mesh_idx: a.mesh_idx,
        orig_face_id: a.orig_face_id,
        material: a.material,
        shading: a.shading,
    })
}

fn populate_edges_and_intersection_roles(
    operands: &[&PolyMesh],
    arena: &ImplicitArena,
    snap: &SnapRoundedMesh,
    local_to_vid: &[VertexId],
    face_mesh_idx: &BTreeMap<FaceId, usize>,
    out: &mut PolyMesh,
) -> Result<BTreeMap<String, Vec<[VertexId; 2]>>, ModelError> {
    struct EdgeInfo {
        first_uv: [[f32; 2]; 2],
        chart_seam: bool,
        count: u8,
        first_mesh: usize,
        mixed_mesh: bool,
    }

    let mut edge_map: BTreeMap<[VertexId; 2], EdgeInfo> = BTreeMap::new();
    for (&fid, f) in &out.faces {
        let m_idx = face_mesh_idx[&fid];
        for (i, j) in f.boundary_corner_pairs()? {
            let pair = key([f.vertices[i], f.vertices[j]]);
            let uv = if f.vertices[i] < f.vertices[j] {
                [f.corner_uvs[i], f.corner_uvs[j]]
            } else {
                [f.corner_uvs[j], f.corner_uvs[i]]
            };
            edge_map
                .entry(pair)
                .and_modify(|info| {
                    if info.first_uv != uv {
                        info.chart_seam = true;
                    }
                    if info.count < 3 {
                        info.count += 1;
                    }
                    if info.first_mesh != m_idx {
                        info.mixed_mesh = true;
                    }
                })
                .or_insert(EdgeInfo {
                    first_uv: uv,
                    chart_seam: false,
                    count: 1,
                    first_mesh: m_idx,
                    mixed_mesh: false,
                });
        }
    }

    // Collect authored `seam` / `crease` segments from all input operands.
    struct AuthoredSeg {
        a: [f64; 3],
        b: [f64; 3],
        ab: [f64; 3],
        len2: f64,
        seam: bool,
        crease: f32,
    }
    let mut authored = Vec::new();
    for m in operands {
        for e in m.edges.values().filter(|e| e.seam || e.crease > 0.0) {
            let a = m.vertices[&e.vertices[0]].map(f64::from);
            let b = m.vertices[&e.vertices[1]].map(f64::from);
            let ab = sub3(b, a);
            let len2 = dot3(ab, ab);
            if len2 > 0.0 {
                authored.push(AuthoredSeg {
                    a,
                    b,
                    ab,
                    len2,
                    seam: e.seam,
                    crease: e.crease,
                });
            }
        }
    }

    let vid_to_arena: BTreeMap<VertexId, u32> = local_to_vid
        .iter()
        .enumerate()
        .map(|(lv, &vid)| (vid, snap.verts[lv].orig_arena_id))
        .collect();

    let mut intersections = Vec::new();
    for (pair, info) in edge_map {
        if info.count == 2 && info.mixed_mesh {
            intersections.push(pair);
        }
        let mut seam = info.chart_seam;
        let mut crease = 0.0f32;
        if !authored.is_empty()
            && let (Some(&a0), Some(&a1)) = (vid_to_arena.get(&pair[0]), vid_to_arena.get(&pair[1]))
        {
            let p0 = arena.eval_f64(a0);
            let p1 = arena.eval_f64(a1);
            for seg in &authored {
                if point_on_segment_f64(p0, seg.a, seg.b, seg.ab, seg.len2)
                    && point_on_segment_f64(p1, seg.a, seg.b, seg.ab, seg.len2)
                {
                    seam |= seg.seam;
                    crease = crease.max(seg.crease);
                }
            }
        }
        if seam || crease > 0.0 {
            let eid = EdgeId(alloc(out)?);
            out.edges.insert(
                eid,
                PolyEdge {
                    vertices: pair,
                    seam,
                    crease,
                },
            );
        }
    }

    Ok(BTreeMap::from([("intersection".into(), intersections)]))
}

fn point_on_segment_f64(p: [f64; 3], a: [f64; 3], b: [f64; 3], ab: [f64; 3], len2: f64) -> bool {
    let ap = sub3(p, a);
    let t = dot3(ap, ab) / len2;
    if !(-1e-6..=1.0 + 1e-6).contains(&t) {
        return false;
    }
    let proj = [a[0] + t * ab[0], a[1] + t * ab[1], a[2] + t * ab[2]];
    let d = sub3(p, proj);
    let scale = a[0]
        .abs()
        .max(a[1].abs())
        .max(a[2].abs())
        .max(b[0].abs())
        .max(b[1].abs())
        .max(b[2].abs())
        .max(1.0);
    dot3(d, d) <= (1e-5 * scale) * (1e-5 * scale)
}

/// Compute exact (for explicit corners) or projected `f64` barycentric weights `(w0, w1, w2)`
/// of arena vertex `aid` inside parent `InputTri`.
fn barycentric_weights_on_tri(arena: &ImplicitArena, tri: &InputTri, aid: u32) -> [f64; 3] {
    if aid == tri.verts[0] {
        return [1.0, 0.0, 0.0];
    }
    if aid == tri.verts[1] {
        return [0.0, 1.0, 0.0];
    }
    if aid == tri.verts[2] {
        return [0.0, 0.0, 1.0];
    }
    let p = arena.eval_f64(aid);
    let a = arena.eval_f64(tri.verts[0]);
    let b = arena.eval_f64(tri.verts[1]);
    let c = arena.eval_f64(tri.verts[2]);
    let v0 = sub3(b, a);
    let v1 = sub3(c, a);
    let v2 = sub3(p, a);
    let d00 = dot3(v0, v0);
    let d01 = dot3(v0, v1);
    let d11 = dot3(v1, v1);
    let d20 = dot3(v2, v0);
    let d21 = dot3(v2, v1);
    let denom = d00 * d11 - d01 * d01;
    if denom.abs() <= 1e-24 {
        return [1.0 / 3.0; 3];
    }
    let inv = 1.0 / denom;
    let v = ((d11 * d20 - d01 * d21) * inv).clamp(0.0, 1.0);
    let w = ((d00 * d21 - d01 * d20) * inv).clamp(0.0, 1.0);
    let u = (1.0 - v - w).clamp(0.0, 1.0);
    let sum = u + v + w;
    if sum > 0.0 {
        [u / sum, v / sum, w / sum]
    } else {
        [1.0 / 3.0; 3]
    }
}

#[inline]
fn interp_vec2(vals: [[f32; 2]; 3], w: [f64; 3]) -> [f32; 2] {
    [
        (f64::from(vals[0][0]) * w[0] + f64::from(vals[1][0]) * w[1] + f64::from(vals[2][0]) * w[2])
            as f32,
        (f64::from(vals[0][1]) * w[0] + f64::from(vals[1][1]) * w[1] + f64::from(vals[2][1]) * w[2])
            as f32,
    ]
}

#[inline]
fn interp_vec4_clamped(vals: [[f32; 4]; 3], w: [f64; 3]) -> [f32; 4] {
    std::array::from_fn(|k| {
        (f64::from(vals[0][k]) * w[0] + f64::from(vals[1][k]) * w[1] + f64::from(vals[2][k]) * w[2])
            .clamp(0.0, 1.0) as f32
    })
}

#[inline]
fn uv_close(a: [f32; 2], b: [f32; 2]) -> bool {
    (a[0] - b[0]).abs() <= 1e-5 && (a[1] - b[1]).abs() <= 1e-5
}

#[inline]
fn color_close(a: [f32; 4], b: [f32; 4]) -> bool {
    (0..4).all(|k| (a[k] - b[k]).abs() <= 1e-5)
}

fn poly_normal(verts: &[usize], snap_verts: &[SnapVert]) -> [f64; 3] {
    let mut n = [0.0f64; 3];
    let p0 = snap_verts[verts[0]].pos.map(f64::from);
    for i in 1..verts.len().saturating_sub(1) {
        let p1 = snap_verts[verts[i]].pos.map(f64::from);
        let p2 = snap_verts[verts[i + 1]].pos.map(f64::from);
        let c = cross3(sub3(p1, p0), sub3(p2, p0));
        n[0] += c[0];
        n[1] += c[1];
        n[2] += c[2];
    }
    n
}

#[inline]
fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn cross3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
