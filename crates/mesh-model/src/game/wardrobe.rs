//! Modular character wardrobe, body-region masking, cage-fitted equipment transfer,
//! shared slot/texel-density validation, and pose-swept clipping audit + auto-pushout.
//!
//! All algorithms are `#![forbid(unsafe_code)]`, `wasm32-unknown-unknown`-compatible,
//! and strictly deterministic (`BTreeMap`/`BTreeSet` iteration only).

use super::character_base::CharacterSocket;
use super::*;
use crate::assembly::Frame;
use crate::character_skin::{
    self, CharacterSkin, Clip, MorphDelta, MorphTarget, Pose, WeightTransferOptions,
    WeightTransferReport,
};

// ============================================================================
// 1. Public Types — Body-Region Masking
// ============================================================================

/// Standard character equipment slot used to auto-select hidden under-body regions.
#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum EquipmentSlot {
    Head,
    Chest,
    Shoulders,
    Forearms,
    Hands,
    Waist,
    Legs,
    Shins,
    Feet,
    Back,
    Custom(String),
}

impl EquipmentSlot {
    /// Semantic character base roles (without leading `$`) occluded by this slot.
    pub fn default_masked_regions(&self) -> Vec<String> {
        match self {
            Self::Head => vec!["head".into()],
            Self::Chest => vec!["torso".into(), "chest".into()],
            Self::Shoulders => vec!["shoulders".into()],
            Self::Forearms => vec!["forearms".into(), "lower_arms".into()],
            Self::Hands => vec!["hands".into()],
            Self::Waist => vec!["waist".into(), "hips".into()],
            Self::Legs => vec!["thighs".into(), "legs".into(), "hips".into()],
            Self::Shins => vec!["shins".into(), "lower_legs".into()],
            Self::Feet => vec!["feet".into()],
            Self::Back => vec!["back".into()],
            Self::Custom(name) => vec![normalize_role_name(name)],
        }
    }
}

/// Options controlling [`mask_body_regions`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct MaskBodyRegionsOptions {
    /// Explicit face role names to cull (leading `$` is optional, e.g. `"$torso"` or `"torso"`).
    pub masked_roles: Vec<String>,
    /// Occupied equipment slots whose occluded body regions should be culled automatically.
    pub occupied_slots: Vec<EquipmentSlot>,
    /// Content revision stamped onto the remapped [`CharacterSkin`] binding.
    pub target_revision: u64,
}

/// Summary report emitted by [`mask_body_regions`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct BodyMaskReport {
    pub original_faces: usize,
    pub culled_faces: usize,
    pub surviving_faces: usize,
    pub original_vertices: usize,
    pub removed_vertices: usize,
    pub surviving_vertices: usize,
    pub remapped_morph_targets: usize,
    pub surviving_morph_deltas: usize,
    pub masked_roles_applied: Vec<String>,
}

/// Output of [`mask_body_regions`]: culled mesh, remapped valid skin, and filtered role map.
#[derive(Clone, Debug, PartialEq)]
pub struct MaskedBodyResult {
    pub mesh: PolyMesh,
    pub skin: CharacterSkin,
    pub role_faces: BTreeMap<String, Vec<FaceId>>,
    pub report: BodyMaskReport,
}

// ============================================================================
// 2. Public Types — Equipment Fitting
// ============================================================================

/// Options controlling [`fit_equipment_to_body`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct FitEquipmentOptions {
    /// Minimum outward clearance from the body surface in meters (default `0.008`).
    pub min_clearance: f32,
    /// Maximum distance from the body surface affected by inward shrinkwrap (default `0.25`).
    pub max_shrinkwrap_distance: f32,
    /// Shrinkwrap pull strength in `0.0..=1.0` for exterior vertices within `max_shrinkwrap_distance`.
    /// `0.0` only pushes out vertices closer than `min_clearance`; `1.0` wraps tightly to `min_clearance`.
    pub shrinkwrap_strength: f32,
    /// Laplacian smoothing passes on the fitting displacement field (`0..=8`, default `2`).
    pub smooth_iterations: u32,
    /// Smoothing blend factor per pass in `0.0..=1.0` (default `0.35`).
    pub smooth_factor: f32,
    /// Skin-weight transfer settings used after fitting.
    pub weight_transfer: WeightTransferOptions,
    /// Content revision stamped onto the bound equipment [`CharacterSkin`].
    pub target_revision: u64,
}

impl Default for FitEquipmentOptions {
    fn default() -> Self {
        Self {
            min_clearance: 0.008,
            max_shrinkwrap_distance: 0.25,
            shrinkwrap_strength: 0.65,
            smooth_iterations: 2,
            smooth_factor: 0.35,
            weight_transfer: WeightTransferOptions::default(),
            target_revision: 0,
        }
    }
}

/// Quantitative summary emitted by [`fit_equipment_to_body`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct EquipmentFitReport {
    pub vertices_fitted: usize,
    pub vertices_pushed_outward: usize,
    pub min_clearance_before: f32,
    pub min_clearance_after: f32,
    pub max_displacement: f32,
    pub weight_transfer: WeightTransferReport,
}

/// Output of [`fit_equipment_to_body`].
#[derive(Clone, Debug, PartialEq)]
pub struct FittedEquipmentResult {
    pub mesh: PolyMesh,
    pub skin: CharacterSkin,
    pub report: EquipmentFitReport,
}

// ============================================================================
// 3. Public Types — Shared Equipment-Slot & Texel-Density Validation
// ============================================================================

/// One character piece (base body or equipped armor/weapon) passed to [`validate_equipment_set`].
#[derive(Clone, Debug)]
pub struct EquipmentPieceInput<'a> {
    pub name: String,
    pub mesh: &'a PolyMesh,
    pub skin: Option<&'a CharacterSkin>,
    pub texture_size: [u32; 2],
}

/// Validation policy for [`validate_equipment_set`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct EquipmentValidationOptions {
    /// Maximum allowed `max_piece_td / min_piece_td` across textured pieces (default `2.5`).
    pub max_texel_density_ratio: f64,
    /// Maximum allowed distance from a socket to its parent bone rest origin (default `0.65` m).
    pub max_socket_bone_distance: f64,
    /// Require every socket to pass Mold Z-up ↔ Kiln Y-up orthogonal basis parity checks.
    pub require_kiln_basis_parity: bool,
}

impl Default for EquipmentValidationOptions {
    fn default() -> Self {
        Self {
            max_texel_density_ratio: 2.5,
            max_socket_bone_distance: 0.65,
            require_kiln_basis_parity: true,
        }
    }
}

/// Per-socket validation metrics across Mold Z-up and Kiln Y-up bases.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct SocketAlignmentCheck {
    pub socket_name: String,
    pub bone_name: String,
    pub bone_found: bool,
    pub mold_position: [f64; 3],
    pub kiln_position: [f64; 3],
    pub distance_to_bone: f64,
    pub kiln_basis_valid: bool,
    pub passed: bool,
}

/// Per-piece UV0 texel density measurement (`texels / world unit`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct PieceTexelDensity {
    pub piece_name: String,
    pub mean_texels_per_unit: f64,
    pub min_texels_per_unit: f64,
    pub max_texels_per_unit: f64,
    pub uv_triangle_count: usize,
}

/// Comprehensive compatibility, socket alignment, and texel-density report.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct EquipmentSetValidationReport {
    pub passed: bool,
    pub skeleton_compatible: bool,
    pub incompatible_pieces: Vec<String>,
    pub socket_checks: Vec<SocketAlignmentCheck>,
    pub texel_densities: Vec<PieceTexelDensity>,
    pub texel_density_ratio: f64,
    pub texel_density_passed: bool,
    pub warnings: Vec<String>,
    pub errors: Vec<String>,
}

// ============================================================================
// 4. Public Types — Pose-Swept Clipping Audit & Auto-Pushout
// ============================================================================

/// Skinning evaluator used when sweeping animation frames in [`audit_pose_clipping`].
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum SkinningEvalMode {
    #[default]
    Lbs,
    Dqs,
}

/// Configuration for [`audit_pose_clipping`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct PoseClippingOptions {
    pub skinning: SkinningEvalMode,
    /// Normalized clip sample fractions in `0.0..=1.0` (default `[0.0, 0.25, 0.5, 0.75]`).
    pub sample_fractions: Vec<f32>,
    /// Minimum inward penetration depth in meters flagged as poke-through (default `0.001`).
    pub penetration_tolerance: f32,
    /// Spatial query radius around posed garment vertices in meters (default `0.15`).
    pub max_search_distance: f32,
    /// Optional subset of clip names to audit; empty audits all clips (or rest pose if none).
    pub clip_names: Vec<String>,
}

impl Default for PoseClippingOptions {
    fn default() -> Self {
        Self {
            skinning: SkinningEvalMode::Lbs,
            sample_fractions: vec![0.0, 0.25, 0.5, 0.75],
            penetration_tolerance: 0.001,
            max_search_distance: 0.15,
            clip_names: Vec::new(),
        }
    }
}

/// Per-frame poke-through diagnostics from [`audit_pose_clipping`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ClipFrameClippingSample {
    pub clip_name: String,
    pub time_sec: f32,
    pub penetrating_vertices: usize,
    pub worst_penetration_depth: f32,
    pub top_offending_bones: Vec<(String, usize)>,
}

/// Full pose-swept clipping report returned by [`audit_pose_clipping`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct PoseClippingReport {
    pub passed: bool,
    pub skinning: SkinningEvalMode,
    pub frames_audited: usize,
    pub max_penetrating_vertices_in_frame: usize,
    pub unique_penetrating_vertices: usize,
    pub worst_penetration_depth: f32,
    pub top_offending_bones: Vec<(String, usize)>,
    pub frame_samples: Vec<ClipFrameClippingSample>,
}

/// Configuration for [`resolve_pose_clipping`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct ResolveClippingOptions {
    pub audit: PoseClippingOptions,
    /// Maximum iterative pushout passes (`1..=16`, default `6`).
    pub max_iterations: u32,
    /// Extra outward clearance margin added beyond worst detected penetration (default `0.003` m).
    pub safety_margin: f32,
    /// Per-vertex cumulative pushout cap in meters (default `0.08` m).
    pub max_pushout_per_vertex: f32,
    /// Laplacian neighbor smoothing passes applied to pushout offsets (`0..=4`, default `1`).
    pub laplacian_smooth_iterations: u32,
    /// Laplacian smoothing blend factor in `0.0..=1.0` (default `0.25`).
    pub laplacian_smooth_factor: f32,
    /// Content revision stamped onto the rebound equipment [`CharacterSkin`].
    pub target_revision: u64,
}

impl Default for ResolveClippingOptions {
    fn default() -> Self {
        Self {
            audit: PoseClippingOptions::default(),
            max_iterations: 6,
            safety_margin: 0.003,
            max_pushout_per_vertex: 0.08,
            laplacian_smooth_iterations: 1,
            laplacian_smooth_factor: 0.25,
            target_revision: 0,
        }
    }
}

/// Output of [`resolve_pose_clipping`]: adjusted garment mesh, rebound skin, and before/after reports.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolveClippingResult {
    pub mesh: PolyMesh,
    pub skin: CharacterSkin,
    pub before: PoseClippingReport,
    pub after: PoseClippingReport,
    pub iterations_run: u32,
    pub vertices_adjusted: usize,
    pub max_vertex_pushout: f32,
}

// ============================================================================
// Implementation — 1. Body-Region Masking
// ============================================================================

fn normalize_role_name(name: &str) -> String {
    name.trim().trim_start_matches('$').to_string()
}

/// Deterministically culls hidden under-body faces for occupied equipment slots / named region
/// roles, strips orphaned vertices, and remaps `CharacterSkin` weights and morph targets cleanly.
pub fn mask_body_regions(
    body: &PolyMesh,
    skin: &CharacterSkin,
    role_faces: &BTreeMap<String, Vec<FaceId>>,
    options: &MaskBodyRegionsOptions,
) -> Result<MaskedBodyResult, ModelError> {
    character_skin::validate(body, skin.binding.source_revision, skin)?;

    let mut target_roles = BTreeSet::new();
    for r in &options.masked_roles {
        let norm = normalize_role_name(r);
        if !norm.is_empty() {
            target_roles.insert(norm);
        }
    }
    for slot in &options.occupied_slots {
        for r in slot.default_masked_regions() {
            if !r.is_empty() {
                target_roles.insert(r);
            }
        }
    }

    let mut culled_face_ids = BTreeSet::new();
    let mut applied_roles = BTreeSet::new();
    for (role_key, fids) in role_faces {
        let norm = normalize_role_name(role_key);
        if target_roles.contains(&norm) {
            let mut matched_any = false;
            for &fid in fids {
                if body.faces.contains_key(&fid) {
                    culled_face_ids.insert(fid);
                    matched_any = true;
                }
            }
            if matched_any {
                applied_roles.insert(norm);
            }
        }
    }

    let original_faces = body.faces.len();
    let original_vertices = body.vertices.len();
    if culled_face_ids.len() >= original_faces {
        return Err(invalid(
            "mask_body_regions would cull every face on the base body mesh",
        ));
    }

    // Collect surviving faces and iteratively prune any smaller disconnected (bowtie/pinch)
    // vertex fans so arbitrary role masks always yield a strictly manifold, non-intersecting mesh.
    let mut surviving_faces = BTreeMap::new();
    for (&fid, face) in &body.faces {
        if !culled_face_ids.contains(&fid) {
            surviving_faces.insert(fid, face.clone());
        }
    }

    loop {
        let mut incident: BTreeMap<VertexId, Vec<FaceId>> = BTreeMap::new();
        for (&fid, face) in &surviving_faces {
            for &vid in &face.vertices {
                incident.entry(vid).or_default().push(fid);
            }
        }
        let mut extra_culls = BTreeSet::new();
        for (vid, fids) in incident {
            if fids.len() <= 1 {
                continue;
            }
            let mut face_neighbors: Vec<BTreeSet<VertexId>> = Vec::with_capacity(fids.len());
            for &fid in &fids {
                let mut nbs = BTreeSet::new();
                let face = &surviving_faces[&fid];
                face.for_each_boundary_edge(|[a, b]| {
                    if a == vid {
                        nbs.insert(b);
                    } else if b == vid {
                        nbs.insert(a);
                    }
                })?;
                face_neighbors.push(nbs);
            }
            let mut visited = vec![false; fids.len()];
            let mut components: Vec<Vec<FaceId>> = Vec::new();
            for start in 0..fids.len() {
                if visited[start] {
                    continue;
                }
                let mut stack = vec![start];
                visited[start] = true;
                let mut comp = Vec::new();
                while let Some(cur) = stack.pop() {
                    comp.push(fids[cur]);
                    for nxt in 0..fids.len() {
                        if !visited[nxt] && !face_neighbors[cur].is_disjoint(&face_neighbors[nxt]) {
                            visited[nxt] = true;
                            stack.push(nxt);
                        }
                    }
                }
                components.push(comp);
            }
            if components.len() > 1 {
                // Keep the largest fan component (deterministic tie-break by smallest FaceId);
                // cull the smaller pinch fan(s) cleanly so zero coincident duplicate vertices exist.
                components.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a[0].cmp(&b[0])));
                for comp in components.into_iter().skip(1) {
                    extra_culls.extend(comp);
                }
            }
        }
        if extra_culls.is_empty() {
            break;
        }
        for fid in extra_culls {
            surviving_faces.remove(&fid);
        }
        if surviving_faces.is_empty() {
            return Err(invalid(
                "mask_body_regions would cull every face after removing pinch vertices",
            ));
        }
    }

    let mut surviving_vids = BTreeSet::new();
    for face in surviving_faces.values() {
        for &vid in &face.vertices {
            surviving_vids.insert(vid);
        }
    }

    let mut new_vertices = BTreeMap::new();
    let mut old_ordinal_to_new: Vec<Option<u32>> = vec![None; original_vertices];
    let mut remapped_weights = Vec::with_capacity(surviving_vids.len());
    for (old_ord, (&vid, &pos)) in body.vertices.iter().enumerate() {
        if surviving_vids.contains(&vid) {
            let new_ord = new_vertices.len() as u32;
            old_ordinal_to_new[old_ord] = Some(new_ord);
            new_vertices.insert(vid, pos);
            remapped_weights.push(skin.weights[old_ord].clone());
        }
    }

    let mut new_attributes = Attributes::default();
    for (&fid, cols) in &body.game_attributes.colors {
        if surviving_faces.contains_key(&fid) {
            new_attributes.colors.insert(fid, cols.clone());
        }
    }
    for (&fid, uvs) in &body.game_attributes.uv1 {
        if surviving_faces.contains_key(&fid) {
            new_attributes.uv1.insert(fid, uvs.clone());
        }
    }

    let mut surviving_edge_keys = BTreeSet::new();
    for face in surviving_faces.values() {
        face.for_each_boundary_edge(|[a, b]| {
            let key = if a < b { [a, b] } else { [b, a] };
            surviving_edge_keys.insert(key);
        })?;
    }

    let mut new_edges = BTreeMap::new();
    for (&eid, edge) in &body.edges {
        let [a, b] = edge.vertices;
        let key = if a < b { [a, b] } else { [b, a] };
        if surviving_edge_keys.contains(&key) {
            new_edges.insert(eid, edge.clone());
        }
    }

    let new_mesh = PolyMesh {
        game_attributes: new_attributes,
        vertices: new_vertices,
        faces: surviving_faces,
        edges: new_edges,
        next_id: body.next_id,
    };

    // Remap morph targets cleanly onto surviving vertex ordinals.
    let mut remapped_morphs = Vec::with_capacity(skin.morph_targets.len());
    let mut surviving_morph_deltas = 0usize;
    for mt in &skin.morph_targets {
        let mut new_deltas = Vec::new();
        for d in &mt.deltas {
            if let Some(&Some(new_ord)) = old_ordinal_to_new.get(d.vertex as usize) {
                new_deltas.push(MorphDelta {
                    vertex: new_ord,
                    offset: d.offset,
                });
            }
        }
        surviving_morph_deltas += new_deltas.len();
        remapped_morphs.push(MorphTarget {
            name: mt.name.clone(),
            deltas: new_deltas,
        });
    }

    let mut new_skin = character_skin::bind(
        &new_mesh,
        options.target_revision,
        skin.bones.clone(),
        remapped_weights,
    )?;
    new_skin.morph_targets = remapped_morphs;
    new_skin.clips = skin.clips.clone();
    character_skin::validate(&new_mesh, options.target_revision, &new_skin)?;

    let mut filtered_roles = BTreeMap::new();
    for (role_key, fids) in role_faces {
        let kept: Vec<FaceId> = fids
            .iter()
            .copied()
            .filter(|fid| new_mesh.faces.contains_key(fid))
            .collect();
        if !kept.is_empty() {
            filtered_roles.insert(role_key.clone(), kept);
        }
    }

    let surviving_face_count = new_mesh.faces.len();
    let surviving_vertex_count = new_mesh.vertices.len();
    let report = BodyMaskReport {
        original_faces,
        culled_faces: original_faces - surviving_face_count,
        surviving_faces: surviving_face_count,
        original_vertices,
        removed_vertices: original_vertices - surviving_vertex_count,
        surviving_vertices: surviving_vertex_count,
        remapped_morph_targets: new_skin.morph_targets.len(),
        surviving_morph_deltas,
        masked_roles_applied: applied_roles.into_iter().collect(),
    };

    Ok(MaskedBodyResult {
        mesh: new_mesh,
        skin: new_skin,
        role_faces: filtered_roles,
        report,
    })
}

// ============================================================================
// Implementation — 2. Cage-Fitted Armor / Garment Fitting
// ============================================================================

/// Fits an unrigged or rough equipment/armor mesh over a rigged base character via deterministic
/// outward cage shrinkwrap + clearance enforcement, then transfers normalized skin weights
/// sharing the exact base skeleton.
pub fn fit_equipment_to_body(
    equipment: &PolyMesh,
    body: &PolyMesh,
    body_skin: &CharacterSkin,
    options: &FitEquipmentOptions,
) -> Result<FittedEquipmentResult, ModelError> {
    if !options.min_clearance.is_finite() || options.min_clearance < 0.0 {
        return Err(invalid(
            "fit_equipment_to_body min_clearance must be finite and >= 0",
        ));
    }
    if !options.max_shrinkwrap_distance.is_finite() || options.max_shrinkwrap_distance <= 0.0 {
        return Err(invalid(
            "fit_equipment_to_body max_shrinkwrap_distance must be finite and > 0",
        ));
    }
    if !options.shrinkwrap_strength.is_finite()
        || !(0.0..=1.0).contains(&options.shrinkwrap_strength)
    {
        return Err(invalid(
            "fit_equipment_to_body shrinkwrap_strength must be finite in 0.0..=1.0",
        ));
    }
    if options.smooth_iterations > 8 {
        return Err(invalid(
            "fit_equipment_to_body smooth_iterations must be in 0..=8",
        ));
    }
    if !options.smooth_factor.is_finite() || !(0.0..=1.0).contains(&options.smooth_factor) {
        return Err(invalid(
            "fit_equipment_to_body smooth_factor must be finite in 0.0..=1.0",
        ));
    }

    character_skin::validate(body, body_skin.binding.source_revision, body_skin)?;
    if equipment.vertices.is_empty() || equipment.faces.is_empty() {
        return Err(invalid(
            "fit_equipment_to_body requires a non-empty equipment mesh",
        ));
    }

    let body_surf = SurfaceQueryMesh::from_polymesh(body, options.max_shrinkwrap_distance as f64)?;
    let eq_vids: Vec<VertexId> = equipment.vertices.keys().copied().collect();
    let eq_pos: Vec<[f64; 3]> = eq_vids
        .iter()
        .map(|vid| {
            let p = equipment.vertices[vid];
            [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])]
        })
        .collect();
    let eq_vnorm = compute_polymesh_vertex_normals(equipment, &eq_vids);

    let min_clear = f64::from(options.min_clearance);
    let max_dist = f64::from(options.max_shrinkwrap_distance);
    let shrink_s = f64::from(options.shrinkwrap_strength);

    // Query rest clearance & detect double-walled shells (inward-facing lining vs outer armor).
    let mut hits: Vec<Option<SurfaceHit>> = Vec::with_capacity(eq_vids.len());
    let mut is_inner = vec![false; eq_vids.len()];
    let mut min_clearance_before = f64::INFINITY;
    for (i, &p) in eq_pos.iter().enumerate() {
        let hit = body_surf.closest_surface_point(p, max_dist);
        if let Some(ref h) = hit {
            min_clearance_before = min_clearance_before.min(h.signed_distance);
            if dot3(eq_vnorm[i], h.normal) < -0.15 {
                is_inner[i] = true;
            }
        }
        hits.push(hit);
    }

    // Estimate per-vertex shell thickness above inner lining so double-walled shells never collapse!
    let inner_indices: Vec<usize> = is_inner
        .iter()
        .enumerate()
        .filter_map(|(i, &flag)| flag.then_some(i))
        .collect();
    let mut thickness_offset = vec![0.0f64; eq_vids.len()];
    let mut outer_to_inner: Vec<Option<usize>> = vec![None; eq_vids.len()];
    if !inner_indices.is_empty() {
        let mut measured_thicknesses = Vec::new();
        for (i, &p) in eq_pos.iter().enumerate() {
            if is_inner[i] {
                continue;
            }
            // Pair EVERY non-inner vertex with its closest inner-lining vertex (within 0.08m)
            // so even curved rim/armpit vertices stay strictly parallel to the inner wall!
            let mut best_inner: Option<(usize, f64, f64)> = None;
            for &ii in &inner_indices {
                let d_vec = sub3(p, eq_pos[ii]);
                let d2 = dot3(d_vec, d_vec);
                if d2 < 0.08 * 0.08 && best_inner.is_none_or(|(_, bd2, _)| d2 < bd2) {
                    let n_ref = hits[ii]
                        .as_ref()
                        .or(hits[i].as_ref())
                        .map(|h| h.normal)
                        .unwrap_or([0.0, 0.0, 1.0]);
                    let along_n = dot3(d_vec, n_ref).max(0.0);
                    best_inner = Some((ii, d2, along_n));
                }
            }
            if let Some((ii, _, thick)) = best_inner {
                outer_to_inner[i] = Some(ii);
                thickness_offset[i] = thick;
                if thick > 1e-4 {
                    measured_thicknesses.push(thick);
                }
            }
        }
        if !measured_thicknesses.is_empty() {
            measured_thicknesses.sort_by(f64::total_cmp);
            let median_thick = measured_thicknesses[measured_thicknesses.len() / 2];
            for (i, t) in thickness_offset.iter_mut().enumerate() {
                if !is_inner[i] && *t == 0.0 {
                    *t = median_thick;
                }
            }
        }
    }

    // Build a smooth, crease-safe outward direction field so concave armpit/neck regions never
    // fold across opposite-facing body normals during cage fitting.
    let neighbors = build_vertex_neighbors(equipment, &eq_vids);
    let mut fit_dirs: Vec<[f64; 3]> = eq_vids
        .iter()
        .enumerate()
        .map(|(i, _)| {
            hits[i]
                .as_ref()
                .map(|h| h.normal)
                .unwrap_or_else(|| normalize3_or(eq_vnorm[i], [0.0, 0.0, 1.0]))
        })
        .collect();
    for _ in 0..2 {
        let prev = fit_dirs.clone();
        for (i, nbs) in neighbors.iter().enumerate() {
            if nbs.is_empty() {
                continue;
            }
            let mut sum = prev[i];
            for &ni in nbs {
                sum = add3(sum, scale3(prev[ni], 0.5));
            }
            fit_dirs[i] = normalize3_or(sum, prev[i]);
        }
    }
    for (i, paired) in outer_to_inner.iter().enumerate() {
        if let Some(ii) = *paired {
            fit_dirs[i] = fit_dirs[ii];
        }
    }

    let mut shifts = vec![0.0f64; eq_vids.len()];
    let mut required_push = vec![0.0f64; eq_vids.len()];
    let mut vertices_pushed_outward = 0usize;

    for (i, _p) in eq_pos.iter().enumerate() {
        if outer_to_inner[i].is_some() {
            continue;
        }
        if let Some(ref hit) = hits[i] {
            let target_clear = min_clear + thickness_offset[i];
            if hit.signed_distance < target_clear {
                let cos_align = dot3(fit_dirs[i], hit.normal).max(0.35);
                let push = (target_clear - hit.signed_distance) / cos_align;
                shifts[i] = push;
                required_push[i] = push;
                vertices_pushed_outward += 1;
            } else if shrink_s > 0.0
                && inner_indices.is_empty()
                && hit.unsigned_distance <= max_dist
            {
                shifts[i] = -(hit.signed_distance - target_clear) * shrink_s;
            }
        }
    }

    // Lock paired outer vertices to their inner lining shift to preserve exact wall thickness.
    for (i, paired) in outer_to_inner.iter().enumerate() {
        if let Some(ii) = *paired {
            shifts[i] = shifts[ii];
            required_push[i] = required_push[ii];
            if shifts[i] > 1e-6 {
                vertices_pushed_outward += 1;
            }
        }
    }

    // Smooth scalar shift field across equipment adjacency graph while honoring required pushout.
    if options.smooth_iterations > 0 && options.smooth_factor > 0.0 {
        let alpha = f64::from(options.smooth_factor);
        for _ in 0..options.smooth_iterations {
            let prev = shifts.clone();
            for (i, nbs) in neighbors.iter().enumerate() {
                if nbs.is_empty() || outer_to_inner[i].is_some() {
                    continue;
                }
                let avg = nbs.iter().map(|&ni| prev[ni]).sum::<f64>() / nbs.len() as f64;
                let blended = prev[i] + (avg - prev[i]) * alpha;
                shifts[i] = blended.max(required_push[i]);
            }
            for (i, paired) in outer_to_inner.iter().enumerate() {
                if let Some(ii) = *paired {
                    shifts[i] = shifts[ii];
                }
            }
        }
    }

    // Iterative verification pass along smooth `fit_dirs` so ALL inner and paired outer vertices
    // clear `min_clear` while preserving exact double-wall thickness.
    for _ in 0..12 {
        let mut any_extra = false;
        let mut driver_extra = vec![0.0f64; eq_vids.len()];
        for (i, &p) in eq_pos.iter().enumerate() {
            let p_cand = add3(p, scale3(fit_dirs[i], shifts[i]));
            let req_clear = if outer_to_inner[i].is_some() {
                min_clear
            } else {
                min_clear + thickness_offset[i]
            };
            if let Some(after_hit) = body_surf.closest_surface_point(p_cand, max_dist)
                && after_hit.signed_distance < req_clear - 1e-5
            {
                let cos_align = dot3(fit_dirs[i], after_hit.normal).max(0.25);
                let extra = ((req_clear - after_hit.signed_distance + 1e-4) / cos_align).min(0.03);
                let driver = outer_to_inner[i].unwrap_or(i);
                driver_extra[driver] = driver_extra[driver].max(extra);
                any_extra = true;
            }
        }
        if !any_extra {
            break;
        }
        for (i, &extra) in driver_extra.iter().enumerate() {
            if extra > 0.0 {
                shifts[i] += extra;
                required_push[i] = required_push[i].max(shifts[i]);
            }
        }
        let prev = shifts.clone();
        for (i, nbs) in neighbors.iter().enumerate() {
            if nbs.is_empty() || outer_to_inner[i].is_some() {
                continue;
            }
            let avg = nbs.iter().map(|&ni| prev[ni]).sum::<f64>() / nbs.len() as f64;
            shifts[i] = (prev[i] + (avg - prev[i]) * 0.2).max(required_push[i]);
        }
        for (i, paired) in outer_to_inner.iter().enumerate() {
            if let Some(ii) = *paired {
                shifts[i] = shifts[ii];
            }
        }
    }

    // Apply smooth outward displacements and measure final clearance.
    let mut fitted_mesh = equipment.clone();
    let mut max_displacement = 0.0f64;
    let mut min_clearance_after = f64::INFINITY;

    for (i, &vid) in eq_vids.iter().enumerate() {
        let disp_vec = scale3(fit_dirs[i], shifts[i]);
        let p_new = add3(eq_pos[i], disp_vec);
        if let Some(after_hit) = body_surf.closest_surface_point(p_new, max_dist) {
            min_clearance_after = min_clearance_after.min(after_hit.signed_distance);
        }
        max_displacement = max_displacement.max(shifts[i].abs());
        fitted_mesh
            .vertices
            .insert(vid, [p_new[0] as f32, p_new[1] as f32, p_new[2] as f32]);
    }

    let (skin, weight_report) = character_skin::transfer_skin_weights(
        body,
        body_skin,
        &fitted_mesh,
        options.target_revision,
        &options.weight_transfer,
    )?;

    if !min_clearance_before.is_finite() {
        min_clearance_before = 0.0;
    }
    if !min_clearance_after.is_finite() {
        min_clearance_after = 0.0;
    }

    let report = EquipmentFitReport {
        vertices_fitted: eq_vids.len(),
        vertices_pushed_outward,
        min_clearance_before: min_clearance_before as f32,
        min_clearance_after: min_clearance_after as f32,
        max_displacement: max_displacement as f32,
        weight_transfer: weight_report,
    };

    Ok(FittedEquipmentResult {
        mesh: fitted_mesh,
        skin,
        report,
    })
}

// ============================================================================
// Implementation — 3. Shared Equipment-Slot & Texel-Density Validator
// ============================================================================

/// Convert a Mold Z-up position `[x, y, z]` to Kiln Y-up `[x, z, -y]`.
#[inline]
pub fn mold_to_kiln_position(p: [f64; 3]) -> [f64; 3] {
    [p[0], p[2], -p[1]]
}

/// Convert a Kiln Y-up position `[x, y, z]` back to Mold Z-up `[x, -z, y]`.
#[inline]
pub fn kiln_to_mold_position(p: [f64; 3]) -> [f64; 3] {
    [p[0], -p[2], p[1]]
}

/// Validate shared skeleton compatibility, Mold Z-up ↔ Kiln Y-up socket alignment, and
/// UV0 texel-density consistency across a base body and all equipped wardrobe pieces.
pub fn validate_equipment_set(
    base_body: &EquipmentPieceInput<'_>,
    base_skin: &CharacterSkin,
    pieces: &[EquipmentPieceInput<'_>],
    sockets: &[CharacterSocket],
    options: &EquipmentValidationOptions,
) -> Result<EquipmentSetValidationReport, ModelError> {
    if !options.max_texel_density_ratio.is_finite() || options.max_texel_density_ratio < 1.0 {
        return Err(invalid(
            "validate_equipment_set max_texel_density_ratio must be finite and >= 1.0",
        ));
    }
    character_skin::validate(base_body.mesh, base_skin.binding.source_revision, base_skin)?;

    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    let mut incompatible_pieces = Vec::new();

    // 1. Skeleton hierarchy compatibility across all skinned equipment pieces.
    for piece in pieces {
        if let Some(pskin) = piece.skin {
            let mut ok = pskin.bones.len() == base_skin.bones.len();
            if ok {
                for (b_base, b_piece) in base_skin.bones.iter().zip(pskin.bones.iter()) {
                    let pos_err = len3(sub3(
                        b_base.rest_local.translation.map(f64::from),
                        b_piece.rest_local.translation.map(f64::from),
                    ));
                    if b_base.name != b_piece.name
                        || b_base.parent != b_piece.parent
                        || pos_err > 1e-3
                    {
                        ok = false;
                        break;
                    }
                }
            }
            if !ok {
                incompatible_pieces.push(piece.name.clone());
                errors.push(format!(
                    "equipment piece {:?} skeleton is incompatible with base body skeleton",
                    piece.name
                ));
            }
        }
    }
    let skeleton_compatible = incompatible_pieces.is_empty();

    // 2. Socket alignment in Mold Z-up & Kiln Y-up bases.
    let bone_world_origins = compute_rest_bone_world_positions(&base_skin.bones);
    let bone_map: BTreeMap<&str, usize> = base_skin
        .bones
        .iter()
        .enumerate()
        .map(|(i, b)| (b.name.as_str(), i))
        .collect();

    let mut socket_checks = Vec::with_capacity(sockets.len());
    for sock in sockets {
        let bone_idx = bone_map.get(sock.bone_name.as_str()).copied().or_else(|| {
            match sock.bone_name.as_str() {
                "hips" | "pelvis" => bone_map
                    .get("hips")
                    .or_else(|| bone_map.get("pelvis"))
                    .or_else(|| bone_map.get("root"))
                    .copied(),
                _ => None,
            }
        });
        let bone_found = bone_idx.is_some();
        let distance_to_bone = bone_idx
            .map(|i| len3(sub3(sock.position, bone_world_origins[i])))
            .unwrap_or(f64::INFINITY);

        let finite_pos = sock.position.iter().all(|c| c.is_finite());
        let q = sock.rotation_quat;
        let q_len = (f64::from(q[0]).powi(2)
            + f64::from(q[1]).powi(2)
            + f64::from(q[2]).powi(2)
            + f64::from(q[3]).powi(2))
        .sqrt();
        let unit_quat = q.iter().all(|c| c.is_finite()) && (q_len - 1.0).abs() <= 1e-3;
        let kiln_pos = mold_to_kiln_position(sock.position);
        let roundtrip_pos = kiln_to_mold_position(kiln_pos);
        let roundtrip_err = len3(sub3(sock.position, roundtrip_pos));
        let kiln_basis_valid = finite_pos && unit_quat && roundtrip_err <= 1e-6;

        let dist_ok = bone_found && distance_to_bone <= options.max_socket_bone_distance;
        let basis_ok = !options.require_kiln_basis_parity || kiln_basis_valid;
        let passed = bone_found && dist_ok && basis_ok;

        if !bone_found {
            errors.push(format!(
                "socket {:?} references unknown bone {:?}",
                sock.name, sock.bone_name
            ));
        } else if !dist_ok {
            warnings.push(format!(
                "socket {:?} is {:.3}m from bone {:?} (limit {:.3}m)",
                sock.name, distance_to_bone, sock.bone_name, options.max_socket_bone_distance
            ));
            errors.push(format!(
                "socket {:?} exceeds bone alignment tolerance ({:.3}m > {:.3}m)",
                sock.name, distance_to_bone, options.max_socket_bone_distance
            ));
        }
        if !basis_ok {
            errors.push(format!(
                "socket {:?} failed Mold Z-up <-> Kiln Y-up basis/quaternion parity check",
                sock.name
            ));
        }

        socket_checks.push(SocketAlignmentCheck {
            socket_name: sock.name.clone(),
            bone_name: sock.bone_name.clone(),
            bone_found,
            mold_position: sock.position,
            kiln_position: kiln_pos,
            distance_to_bone: if distance_to_bone.is_finite() {
                distance_to_bone
            } else {
                -1.0
            },
            kiln_basis_valid,
            passed,
        });
    }

    // 3. Per-piece UV0 texel density consistency across base body + equipped gear.
    let mut texel_densities = Vec::with_capacity(1 + pieces.len());
    texel_densities.push(measure_piece_texel_density(base_body));
    for piece in pieces {
        texel_densities.push(measure_piece_texel_density(piece));
    }

    let valid_means: Vec<f64> = texel_densities
        .iter()
        .filter(|d| d.uv_triangle_count > 0 && d.mean_texels_per_unit > 0.0)
        .map(|d| d.mean_texels_per_unit)
        .collect();
    let texel_density_ratio = if valid_means.len() >= 2 {
        let min_td = valid_means.iter().copied().fold(f64::INFINITY, f64::min);
        let max_td = valid_means.iter().copied().fold(0.0f64, f64::max);
        if min_td > 1e-9 { max_td / min_td } else { 1.0 }
    } else {
        1.0
    };
    let texel_density_passed = texel_density_ratio <= options.max_texel_density_ratio;
    if !texel_density_passed {
        errors.push(format!(
            "texel density ratio {:.2}x across equipped set exceeds maximum {:.2}x",
            texel_density_ratio, options.max_texel_density_ratio
        ));
    }

    let passed = errors.is_empty();
    Ok(EquipmentSetValidationReport {
        passed,
        skeleton_compatible,
        incompatible_pieces,
        socket_checks,
        texel_densities,
        texel_density_ratio,
        texel_density_passed,
        warnings,
        errors,
    })
}

// ============================================================================
// Implementation — 4. Pose-Swept Clipping Audit & Auto-Pushout
// ============================================================================

/// Audits a rigged garment/armor piece against a rigged base character across key animation
/// frames (`0%, 25%, 50%, 75%` across supplied clips) using LBS or DQS skinning.
pub fn audit_pose_clipping(
    body: &PolyMesh,
    body_skin: &CharacterSkin,
    garment: &PolyMesh,
    garment_skin: &CharacterSkin,
    clips: &[Clip],
    options: &PoseClippingOptions,
) -> Result<PoseClippingReport, ModelError> {
    let (report, _) =
        audit_pose_clipping_detailed(body, body_skin, garment, garment_skin, clips, options)?;
    Ok(report)
}

/// Iteratively pushes penetrating garment rest-pose vertices outward along outward normals
/// (with optional Laplacian neighbor smoothing) until pose-swept poke-through drops within
/// tolerance across ALL audited animation frames.
pub fn resolve_pose_clipping(
    body: &PolyMesh,
    body_skin: &CharacterSkin,
    garment: &PolyMesh,
    garment_skin: &CharacterSkin,
    clips: &[Clip],
    options: &ResolveClippingOptions,
) -> Result<ResolveClippingResult, ModelError> {
    if options.max_iterations == 0 || options.max_iterations > 16 {
        return Err(invalid(
            "resolve_pose_clipping max_iterations must be in 1..=16",
        ));
    }
    if !options.safety_margin.is_finite() || options.safety_margin < 0.0 {
        return Err(invalid(
            "resolve_pose_clipping safety_margin must be finite and >= 0",
        ));
    }
    if !options.max_pushout_per_vertex.is_finite() || options.max_pushout_per_vertex <= 0.0 {
        return Err(invalid(
            "resolve_pose_clipping max_pushout_per_vertex must be finite and > 0",
        ));
    }
    if options.laplacian_smooth_iterations > 4
        || !options.laplacian_smooth_factor.is_finite()
        || !(0.0..=1.0).contains(&options.laplacian_smooth_factor)
    {
        return Err(invalid(
            "resolve_pose_clipping smoothing options out of range",
        ));
    }

    let (before, mut worst_per_vert) = audit_pose_clipping_detailed(
        body,
        body_skin,
        garment,
        garment_skin,
        clips,
        &options.audit,
    )?;

    let mut cur_mesh = garment.clone();
    let mut cur_skin = character_skin::bind(
        &cur_mesh,
        options.target_revision,
        garment_skin.bones.clone(),
        garment_skin.weights.clone(),
    )?;
    cur_skin.morph_targets = garment_skin.morph_targets.clone();
    cur_skin.clips = garment_skin.clips.clone();

    if before.passed {
        return Ok(ResolveClippingResult {
            mesh: cur_mesh,
            skin: cur_skin,
            after: before.clone(),
            before,
            iterations_run: 0,
            vertices_adjusted: 0,
            max_vertex_pushout: 0.0,
        });
    }

    let garm_vids: Vec<VertexId> = cur_mesh.vertices.keys().copied().collect();
    let orig_pos: Vec<[f64; 3]> = garm_vids
        .iter()
        .map(|vid| {
            let p = cur_mesh.vertices[vid];
            [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])]
        })
        .collect();
    let neighbors = build_vertex_neighbors(&cur_mesh, &garm_vids);
    let body_rest_surf =
        SurfaceQueryMesh::from_polymesh(body, f64::from(options.audit.max_search_distance))?;
    let garm_rest_normals = compute_polymesh_vertex_normals(&cur_mesh, &garm_vids);

    // Build canonical outward pushout direction per garment vertex and pair double-walled outer
    // vertices with their underlying inner-wall vertices so thickness is preserved during pushout!
    let mut push_dirs = vec![[0.0f64; 3]; garm_vids.len()];
    let mut is_inner = vec![false; garm_vids.len()];
    for (i, &p) in orig_pos.iter().enumerate() {
        let g_n = garm_rest_normals[i];
        if let Some(hit) =
            body_rest_surf.closest_surface_point(p, f64::from(options.audit.max_search_distance))
        {
            if dot3(g_n, hit.normal) < -0.15 {
                is_inner[i] = true;
            }
            push_dirs[i] = hit.normal;
        } else {
            push_dirs[i] = normalize3_or(g_n, [0.0, 0.0, 1.0]);
        }
    }
    let inner_indices: Vec<usize> = is_inner
        .iter()
        .enumerate()
        .filter_map(|(i, &flag)| flag.then_some(i))
        .collect();
    let mut outer_to_inner: Vec<Option<usize>> = vec![None; garm_vids.len()];
    if !inner_indices.is_empty() {
        for (i, &p) in orig_pos.iter().enumerate() {
            if is_inner[i] {
                continue;
            }
            let mut best_inner: Option<(usize, f64)> = None;
            for &ii in &inner_indices {
                let d_vec = sub3(p, orig_pos[ii]);
                let d2 = dot3(d_vec, d_vec);
                if d2 < 0.06 * 0.06
                    && dot3(d_vec, push_dirs[ii]) > 1e-4
                    && best_inner.is_none_or(|(_, bd2)| d2 < bd2)
                {
                    best_inner = Some((ii, d2));
                }
            }
            if let Some((ii, _)) = best_inner {
                outer_to_inner[i] = Some(ii);
                push_dirs[i] = push_dirs[ii];
            }
        }
    }

    let mut cumulative_pushout = vec![0.0f64; garm_vids.len()];
    let margin = f64::from(options.safety_margin);
    let cap = f64::from(options.max_pushout_per_vertex);
    let tol = f64::from(options.audit.penetration_tolerance);

    let mut after = before.clone();
    let mut iterations_run = 0u32;

    for iter in 0..options.max_iterations {
        iterations_run = iter + 1;
        let mut step_required = vec![0.0f64; garm_vids.len()];
        let mut any_push = false;
        for (i, &depth) in worst_per_vert.iter().enumerate() {
            if depth > tol {
                let req = (depth + margin).min((cap - cumulative_pushout[i]).max(0.0));
                if req > 1e-6 {
                    step_required[i] = req;
                    any_push = true;
                }
            }
        }
        for (i, paired) in outer_to_inner.iter().enumerate() {
            if let Some(ii) = *paired {
                let coupled = step_required[ii].max(step_required[i]);
                step_required[ii] = coupled;
                step_required[i] = coupled;
            }
        }
        if !any_push {
            break;
        }

        // Propagate light Laplacian smoothing to neighbors while never shrinking required pushout.
        let mut step_applied = step_required.clone();
        if options.laplacian_smooth_iterations > 0 && options.laplacian_smooth_factor > 0.0 {
            let alpha = f64::from(options.laplacian_smooth_factor);
            for _ in 0..options.laplacian_smooth_iterations {
                let prev = step_applied.clone();
                for (i, nbs) in neighbors.iter().enumerate() {
                    if nbs.is_empty() {
                        continue;
                    }
                    let avg = nbs.iter().map(|&ni| prev[ni]).sum::<f64>() / nbs.len() as f64;
                    let blended = prev[i] + (avg - prev[i]) * alpha;
                    step_applied[i] = blended.max(step_required[i]);
                }
                for (i, paired) in outer_to_inner.iter().enumerate() {
                    if let Some(ii) = *paired {
                        let coupled = step_applied[ii].max(step_applied[i]);
                        step_applied[ii] = coupled;
                        step_applied[i] = coupled;
                    }
                }
            }
        }

        for (i, &vid) in garm_vids.iter().enumerate() {
            let next_cum = (cumulative_pushout[i] + step_applied[i]).min(cap);
            cumulative_pushout[i] = next_cum;
            let p_new = add3(orig_pos[i], scale3(push_dirs[i], next_cum));
            cur_mesh
                .vertices
                .insert(vid, [p_new[0] as f32, p_new[1] as f32, p_new[2] as f32]);
        }

        cur_skin = character_skin::bind(
            &cur_mesh,
            options.target_revision,
            garment_skin.bones.clone(),
            garment_skin.weights.clone(),
        )?;
        cur_skin.morph_targets = garment_skin.morph_targets.clone();
        cur_skin.clips = garment_skin.clips.clone();

        let (next_report, next_worst) = audit_pose_clipping_detailed(
            body,
            body_skin,
            &cur_mesh,
            &cur_skin,
            clips,
            &options.audit,
        )?;
        after = next_report;
        worst_per_vert = next_worst;
        if after.passed {
            break;
        }
    }

    character_skin::validate(&cur_mesh, options.target_revision, &cur_skin)?;

    let vertices_adjusted = cumulative_pushout.iter().filter(|&&d| d > 1e-6).count();
    let max_vertex_pushout = cumulative_pushout.iter().copied().fold(0.0f64, f64::max) as f32;

    Ok(ResolveClippingResult {
        mesh: cur_mesh,
        skin: cur_skin,
        before,
        after,
        iterations_run,
        vertices_adjusted,
        max_vertex_pushout,
    })
}

fn audit_pose_clipping_detailed(
    body: &PolyMesh,
    body_skin: &CharacterSkin,
    garment: &PolyMesh,
    garment_skin: &CharacterSkin,
    clips: &[Clip],
    options: &PoseClippingOptions,
) -> Result<(PoseClippingReport, Vec<f64>), ModelError> {
    if !options.penetration_tolerance.is_finite() || options.penetration_tolerance < 0.0 {
        return Err(invalid(
            "audit_pose_clipping penetration_tolerance must be finite and >= 0",
        ));
    }
    if !options.max_search_distance.is_finite() || options.max_search_distance <= 0.0 {
        return Err(invalid(
            "audit_pose_clipping max_search_distance must be finite and > 0",
        ));
    }
    if options.sample_fractions.is_empty()
        || options
            .sample_fractions
            .iter()
            .any(|f| !f.is_finite() || !(0.0..=1.0).contains(f))
    {
        return Err(invalid(
            "audit_pose_clipping sample_fractions must be non-empty finite values in 0.0..=1.0",
        ));
    }

    character_skin::validate(body, body_skin.binding.source_revision, body_skin)?;
    character_skin::validate(garment, garment_skin.binding.source_revision, garment_skin)?;

    let body_eval = FastSkinEvaluator::new(body, body_skin)?;
    let garm_eval = FastSkinEvaluator::new(garment, garment_skin)?;

    // Choose clip list: explicit `clips` slice, else `body_skin.clips`, filtered by `clip_names`.
    let source_clips: &[Clip] = if !clips.is_empty() {
        clips
    } else if !body_skin.clips.is_empty() {
        &body_skin.clips
    } else {
        &garment_skin.clips
    };
    let name_filter: BTreeSet<&str> = options.clip_names.iter().map(String::as_str).collect();

    let mut poses_to_audit: Vec<(String, f32, Pose)> = Vec::new();
    for clip in source_clips {
        if !name_filter.is_empty() && !name_filter.contains(clip.name.as_str()) {
            continue;
        }
        if clip.keys.is_empty() {
            continue;
        }
        let t_start = clip.keys.first().map(|k| k.time).unwrap_or(0.0);
        let t_end = clip.keys.last().map(|k| k.time).unwrap_or(t_start);
        for &frac in &options.sample_fractions {
            let t = t_start + (t_end - t_start) * frac;
            let pose = interpolate_clip_pose(clip, t, &body_skin.bones);
            poses_to_audit.push((clip.name.clone(), t, pose));
        }
    }
    if poses_to_audit.is_empty() {
        poses_to_audit.push(("rest_bind".into(), 0.0, Pose::default()));
    }

    let tol = f64::from(options.penetration_tolerance);
    let max_search = f64::from(options.max_search_distance);
    let mut worst_per_vert = vec![0.0f64; garm_eval.rest_positions.len()];
    let mut global_offending_bones: BTreeMap<String, usize> = BTreeMap::new();
    let mut unique_penetrating: BTreeSet<usize> = BTreeSet::new();
    let mut frame_samples = Vec::with_capacity(poses_to_audit.len());
    let mut max_penetrating_in_frame = 0usize;
    let mut worst_depth_global = 0.0f64;

    for (clip_name, time_sec, pose) in &poses_to_audit {
        let posed_body_verts = body_eval.eval_positions(body_skin, pose, options.skinning);
        let posed_garm_verts = garm_eval.eval_positions(garment_skin, pose, options.skinning);

        let body_surf = SurfaceQueryMesh::from_indexed_triangles(
            posed_body_verts,
            body_eval.triangles.clone(),
            max_search,
        );

        let mut frame_penetrating = 0usize;
        let mut frame_worst = 0.0f64;
        let mut frame_bones: BTreeMap<String, usize> = BTreeMap::new();

        for (vi, &gp) in posed_garm_verts.iter().enumerate() {
            if let Some(hit) = body_surf.closest_surface_point(gp, max_search)
                && hit.signed_distance < -tol
            {
                let depth = -hit.signed_distance;
                frame_penetrating += 1;
                frame_worst = frame_worst.max(depth);
                worst_depth_global = worst_depth_global.max(depth);
                if depth > worst_per_vert[vi] {
                    worst_per_vert[vi] = depth;
                }
                unique_penetrating.insert(vi);
                let bone_name = dominant_bone_name(garment_skin, vi);
                *frame_bones.entry(bone_name.clone()).or_insert(0) += 1;
                *global_offending_bones.entry(bone_name).or_insert(0) += 1;
            }
        }

        max_penetrating_in_frame = max_penetrating_in_frame.max(frame_penetrating);
        frame_samples.push(ClipFrameClippingSample {
            clip_name: clip_name.clone(),
            time_sec: *time_sec,
            penetrating_vertices: frame_penetrating,
            worst_penetration_depth: frame_worst as f32,
            top_offending_bones: sort_top_bones(frame_bones, 5),
        });
    }

    let report = PoseClippingReport {
        passed: unique_penetrating.is_empty(),
        skinning: options.skinning,
        frames_audited: frame_samples.len(),
        max_penetrating_vertices_in_frame: max_penetrating_in_frame,
        unique_penetrating_vertices: unique_penetrating.len(),
        worst_penetration_depth: worst_depth_global as f32,
        top_offending_bones: sort_top_bones(global_offending_bones, 8),
        frame_samples,
    };

    Ok((report, worst_per_vert))
}

// ============================================================================
// Internal Helpers — Fast Deterministic LBS/DQS Skinning, Spatial Grid & Math
// ============================================================================

#[inline]
fn add3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn scale3(v: [f64; 3], s: f64) -> [f64; 3] {
    [v[0] * s, v[1] * s, v[2] * s]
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

#[inline]
fn len3(v: [f64; 3]) -> f64 {
    dot3(v, v).sqrt()
}

#[inline]
fn normalize3_or(v: [f64; 3], fallback: [f64; 3]) -> [f64; 3] {
    let l = len3(v);
    if l > 1e-12 && l.is_finite() {
        scale3(v, 1.0 / l)
    } else {
        fallback
    }
}

fn dominant_bone_name(skin: &CharacterSkin, vertex_ord: usize) -> String {
    skin.weights
        .get(vertex_ord)
        .and_then(|infs| {
            infs.iter().max_by(|a, b| {
                a.weight
                    .total_cmp(&b.weight)
                    .then_with(|| b.bone.cmp(&a.bone))
            })
        })
        .and_then(|inf| skin.bones.get(inf.bone as usize))
        .map(|b| b.name.clone())
        .unwrap_or_else(|| "unknown".into())
}

fn sort_top_bones(counts: BTreeMap<String, usize>, limit: usize) -> Vec<(String, usize)> {
    let mut entries: Vec<(String, usize)> = counts.into_iter().collect();
    entries.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    entries.truncate(limit);
    entries
}

fn build_vertex_neighbors(mesh: &PolyMesh, ordered_vids: &[VertexId]) -> Vec<Vec<usize>> {
    let vid_to_idx: BTreeMap<VertexId, usize> = ordered_vids
        .iter()
        .enumerate()
        .map(|(i, &vid)| (vid, i))
        .collect();
    let mut sets = vec![BTreeSet::new(); ordered_vids.len()];
    for face in mesh.faces.values() {
        let n = face.vertices.len();
        if n < 2 {
            continue;
        }
        for k in 0..n {
            if let (Some(&a), Some(&b)) = (
                vid_to_idx.get(&face.vertices[k]),
                vid_to_idx.get(&face.vertices[(k + 1) % n]),
            ) && a != b
            {
                sets[a].insert(b);
                sets[b].insert(a);
            }
        }
    }
    sets.into_iter().map(|s| s.into_iter().collect()).collect()
}

fn compute_polymesh_vertex_normals(mesh: &PolyMesh, ordered_vids: &[VertexId]) -> Vec<[f64; 3]> {
    let vid_to_idx: BTreeMap<VertexId, usize> = ordered_vids
        .iter()
        .enumerate()
        .map(|(i, &vid)| (vid, i))
        .collect();
    let mut accum = vec![[0.0f64; 3]; ordered_vids.len()];
    for face in mesh.faces.values() {
        if face.vertices.len() < 3 {
            continue;
        }
        let p0 = mesh.vertices[&face.vertices[0]];
        let a = [f64::from(p0[0]), f64::from(p0[1]), f64::from(p0[2])];
        for k in 1..(face.vertices.len() - 1) {
            let p1 = mesh.vertices[&face.vertices[k]];
            let p2 = mesh.vertices[&face.vertices[k + 1]];
            let b = [f64::from(p1[0]), f64::from(p1[1]), f64::from(p1[2])];
            let c = [f64::from(p2[0]), f64::from(p2[1]), f64::from(p2[2])];
            let fn_raw = cross3(sub3(b, a), sub3(c, a));
            for &vid in &[face.vertices[0], face.vertices[k], face.vertices[k + 1]] {
                if let Some(&idx) = vid_to_idx.get(&vid) {
                    accum[idx] = add3(accum[idx], fn_raw);
                }
            }
        }
    }
    accum
        .into_iter()
        .map(|n| normalize3_or(n, [0.0, 0.0, 1.0]))
        .collect()
}

fn measure_piece_texel_density(piece: &EquipmentPieceInput<'_>) -> PieceTexelDensity {
    let tex_w = f64::from(piece.texture_size[0].max(1));
    let tex_h = f64::from(piece.texture_size[1].max(1));
    let mut area_weighted_sum = 0.0f64;
    let mut total_world_area = 0.0f64;
    let mut min_td = f64::INFINITY;
    let mut max_td = 0.0f64;
    let mut uv_tris = 0usize;

    for face in piece.mesh.faces.values() {
        let n = face.vertices.len();
        if n < 3 || face.corner_uvs.len() != n {
            continue;
        }
        let p0 = piece.mesh.vertices[&face.vertices[0]];
        let uv0 = face.corner_uvs[0];
        let a = [f64::from(p0[0]), f64::from(p0[1]), f64::from(p0[2])];
        for k in 1..(n - 1) {
            let p1 = piece.mesh.vertices[&face.vertices[k]];
            let p2 = piece.mesh.vertices[&face.vertices[k + 1]];
            let b = [f64::from(p1[0]), f64::from(p1[1]), f64::from(p1[2])];
            let c = [f64::from(p2[0]), f64::from(p2[1]), f64::from(p2[2])];
            let world_area = 0.5 * len3(cross3(sub3(b, a), sub3(c, a)));
            if world_area <= 1e-12 {
                continue;
            }
            let uv1 = face.corner_uvs[k];
            let uv2 = face.corner_uvs[k + 1];
            let du1 = f64::from(uv1[0] - uv0[0]) * tex_w;
            let dv1 = f64::from(uv1[1] - uv0[1]) * tex_h;
            let du2 = f64::from(uv2[0] - uv0[0]) * tex_w;
            let dv2 = f64::from(uv2[1] - uv0[1]) * tex_h;
            let uv_area_px2 = 0.5 * (du1 * dv2 - dv1 * du2).abs();
            if uv_area_px2 <= 1e-12 {
                continue;
            }
            let td = (uv_area_px2 / world_area).sqrt();
            if td.is_finite() && td > 0.0 {
                area_weighted_sum += td * world_area;
                total_world_area += world_area;
                min_td = min_td.min(td);
                max_td = max_td.max(td);
                uv_tris += 1;
            }
        }
    }

    let mean_td = if total_world_area > 1e-12 {
        area_weighted_sum / total_world_area
    } else {
        0.0
    };
    PieceTexelDensity {
        piece_name: piece.name.clone(),
        mean_texels_per_unit: mean_td,
        min_texels_per_unit: if min_td.is_finite() { min_td } else { 0.0 },
        max_texels_per_unit: max_td,
        uv_triangle_count: uv_tris,
    }
}

// ============================================================================
// Rigid Frame / Dual-Quaternion Helpers (Matching character_skin.rs Exactly)
// ============================================================================

#[derive(Clone, Copy, Debug)]
struct Rigid64 {
    rot: [[f64; 3]; 3],
    trans: [f64; 3],
}

impl Rigid64 {
    fn from_frame(f: &Frame) -> Self {
        Self {
            rot: [
                f.rotation[0].map(f64::from),
                f.rotation[1].map(f64::from),
                f.rotation[2].map(f64::from),
            ],
            trans: f.translation.map(f64::from),
        }
    }

    fn mul(self, rhs: Self) -> Self {
        let rot = std::array::from_fn(|r| {
            std::array::from_fn(|c| {
                self.rot[r][0] * rhs.rot[0][c]
                    + self.rot[r][1] * rhs.rot[1][c]
                    + self.rot[r][2] * rhs.rot[2][c]
            })
        });
        let trans = add3(self.apply_vec(rhs.trans), self.trans);
        Self { rot, trans }
    }

    fn inverse(self) -> Self {
        let rot = [
            [self.rot[0][0], self.rot[1][0], self.rot[2][0]],
            [self.rot[0][1], self.rot[1][1], self.rot[2][1]],
            [self.rot[0][2], self.rot[1][2], self.rot[2][2]],
        ];
        let inv_t = [
            -(rot[0][0] * self.trans[0] + rot[0][1] * self.trans[1] + rot[0][2] * self.trans[2]),
            -(rot[1][0] * self.trans[0] + rot[1][1] * self.trans[1] + rot[1][2] * self.trans[2]),
            -(rot[2][0] * self.trans[0] + rot[2][1] * self.trans[1] + rot[2][2] * self.trans[2]),
        ];
        Self { rot, trans: inv_t }
    }

    #[inline]
    fn apply_vec(self, v: [f64; 3]) -> [f64; 3] {
        [
            self.rot[0][0] * v[0] + self.rot[0][1] * v[1] + self.rot[0][2] * v[2],
            self.rot[1][0] * v[0] + self.rot[1][1] * v[1] + self.rot[1][2] * v[2],
            self.rot[2][0] * v[0] + self.rot[2][1] * v[1] + self.rot[2][2] * v[2],
        ]
    }

    #[inline]
    fn apply_point(self, p: [f64; 3]) -> [f64; 3] {
        add3(self.apply_vec(p), self.trans)
    }
}

fn compute_rest_bone_world_positions(bones: &[character_skin::Bone]) -> Vec<[f64; 3]> {
    let mut world: Vec<Rigid64> = Vec::with_capacity(bones.len());
    for bone in bones {
        let local = Rigid64::from_frame(&bone.rest_local);
        let w = match bone.parent {
            Some(p) => world[p as usize].mul(local),
            None => local,
        };
        world.push(w);
    }
    world.into_iter().map(|w| w.trans).collect()
}

fn quat_from_mat3(r: [[f64; 3]; 3]) -> [f64; 4] {
    let trace = r[0][0] + r[1][1] + r[2][2];
    let q = if trace > 0.0 {
        let s = (trace + 1.0).sqrt() * 2.0;
        [
            (r[2][1] - r[1][2]) / s,
            (r[0][2] - r[2][0]) / s,
            (r[1][0] - r[0][1]) / s,
            0.25 * s,
        ]
    } else if r[0][0] > r[1][1] && r[0][0] > r[2][2] {
        let s = (1.0 + r[0][0] - r[1][1] - r[2][2]).max(0.0).sqrt() * 2.0;
        [
            0.25 * s,
            (r[0][1] + r[1][0]) / s,
            (r[0][2] + r[2][0]) / s,
            (r[2][1] - r[1][2]) / s,
        ]
    } else if r[1][1] > r[2][2] {
        let s = (1.0 + r[1][1] - r[0][0] - r[2][2]).max(0.0).sqrt() * 2.0;
        [
            (r[0][1] + r[1][0]) / s,
            0.25 * s,
            (r[1][2] + r[2][1]) / s,
            (r[0][2] - r[2][0]) / s,
        ]
    } else {
        let s = (1.0 + r[2][2] - r[0][0] - r[1][1]).max(0.0).sqrt() * 2.0;
        [
            (r[0][2] + r[2][0]) / s,
            (r[1][2] + r[2][1]) / s,
            0.25 * s,
            (r[1][0] - r[0][1]) / s,
        ]
    };
    let len = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if len > 1e-15 && len.is_finite() {
        [q[0] / len, q[1] / len, q[2] / len, q[3] / len]
    } else {
        [0.0, 0.0, 0.0, 1.0]
    }
}

fn mat3_from_quat(q: [f64; 4]) -> [[f64; 3]; 3] {
    let [x, y, z, w] = q;
    [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y - z * w),
            2.0 * (x * z + y * w),
        ],
        [
            2.0 * (x * y + z * w),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z - x * w),
        ],
        [
            2.0 * (x * z - y * w),
            2.0 * (y * z + x * w),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ]
}

#[inline]
fn quat_mul(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

fn nlerp_quat(a: [f64; 4], b: [f64; 4], t: f64) -> [f64; 4] {
    let dot = a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3];
    let sign = if dot < 0.0 { -1.0 } else { 1.0 };
    let q = [
        a[0] + (sign * b[0] - a[0]) * t,
        a[1] + (sign * b[1] - a[1]) * t,
        a[2] + (sign * b[2] - a[2]) * t,
        a[3] + (sign * b[3] - a[3]) * t,
    ];
    let len = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if len > 1e-15 && len.is_finite() {
        [q[0] / len, q[1] / len, q[2] / len, q[3] / len]
    } else {
        [0.0, 0.0, 0.0, 1.0]
    }
}

fn interpolate_frame(a: &Frame, b: &Frame, t: f64) -> Frame {
    let ra = Rigid64::from_frame(a);
    let rb = Rigid64::from_frame(b);
    let qa = quat_from_mat3(ra.rot);
    let qb = quat_from_mat3(rb.rot);
    let q = nlerp_quat(qa, qb, t);
    let rot = mat3_from_quat(q);
    Frame {
        translation: [
            (ra.trans[0] + (rb.trans[0] - ra.trans[0]) * t) as f32,
            (ra.trans[1] + (rb.trans[1] - ra.trans[1]) * t) as f32,
            (ra.trans[2] + (rb.trans[2] - ra.trans[2]) * t) as f32,
        ],
        rotation: [
            [rot[0][0] as f32, rot[0][1] as f32, rot[0][2] as f32],
            [rot[1][0] as f32, rot[1][1] as f32, rot[1][2] as f32],
            [rot[2][0] as f32, rot[2][1] as f32, rot[2][2] as f32],
        ],
    }
}

fn interpolate_clip_pose(clip: &Clip, time: f32, rest_bones: &[character_skin::Bone]) -> Pose {
    if clip.keys.is_empty() {
        return Pose::default();
    }
    if time <= clip.keys[0].time || clip.keys.len() == 1 {
        return clip.keys[0].pose.clone();
    }
    let last = &clip.keys[clip.keys.len() - 1];
    if time >= last.time {
        return last.pose.clone();
    }
    let idx = clip
        .keys
        .partition_point(|k| k.time <= time)
        .saturating_sub(1)
        .min(clip.keys.len() - 2);
    let k0 = &clip.keys[idx];
    let k1 = &clip.keys[idx + 1];
    let dt = f64::from(k1.time - k0.time);
    let alpha = if dt > 1e-9 {
        (f64::from(time - k0.time) / dt).clamp(0.0, 1.0)
    } else {
        0.0
    };

    let local_transforms =
        if k0.pose.local_transforms.is_empty() && k1.pose.local_transforms.is_empty() {
            Vec::new()
        } else {
            rest_bones
                .iter()
                .enumerate()
                .map(|(bi, bone)| {
                    let f0 = k0.pose.local_transforms.get(bi).unwrap_or(&bone.rest_local);
                    let f1 = k1.pose.local_transforms.get(bi).unwrap_or(&bone.rest_local);
                    interpolate_frame(f0, f1, alpha)
                })
                .collect()
        };

    let mut morph_names = BTreeSet::new();
    for k in k0
        .pose
        .morph_weights
        .keys()
        .chain(k1.pose.morph_weights.keys())
    {
        morph_names.insert(k.as_str());
    }
    let mut morph_weights = BTreeMap::new();
    for name in morph_names {
        let w0 = k0.pose.morph_weights.get(name).copied().unwrap_or(0.0);
        let w1 = k1.pose.morph_weights.get(name).copied().unwrap_or(0.0);
        morph_weights.insert(name.to_string(), w0 + (w1 - w0) * alpha as f32);
    }

    Pose {
        local_transforms,
        morph_weights,
    }
}

struct FastSkinEvaluator {
    rest_positions: Vec<[f64; 3]>,
    triangles: Vec<[usize; 3]>,
    inv_bind: Vec<Rigid64>,
}

impl FastSkinEvaluator {
    fn new(mesh: &PolyMesh, skin: &CharacterSkin) -> Result<Self, ModelError> {
        let ordered_vids: Vec<VertexId> = mesh.vertices.keys().copied().collect();
        let rest_positions: Vec<[f64; 3]> = ordered_vids
            .iter()
            .map(|vid| {
                let p = mesh.vertices[vid];
                [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])]
            })
            .collect();

        let tri_result = triangulate(mesh)?;
        let triangles: Vec<[usize; 3]> = tri_result
            .mesh
            .triangles
            .iter()
            .map(|tri| [tri[0] as usize, tri[1] as usize, tri[2] as usize])
            .collect();

        let mut rest_world: Vec<Rigid64> = Vec::with_capacity(skin.bones.len());
        for bone in &skin.bones {
            let local = Rigid64::from_frame(&bone.rest_local);
            let w = match bone.parent {
                Some(p) => rest_world[p as usize].mul(local),
                None => local,
            };
            rest_world.push(w);
        }
        let inv_bind = rest_world.into_iter().map(Rigid64::inverse).collect();

        Ok(Self {
            rest_positions,
            triangles,
            inv_bind,
        })
    }

    fn eval_positions(
        &self,
        skin: &CharacterSkin,
        pose: &Pose,
        mode: SkinningEvalMode,
    ) -> Vec<[f64; 3]> {
        let mut posed_world: Vec<Rigid64> = Vec::with_capacity(skin.bones.len());
        for (bi, bone) in skin.bones.iter().enumerate() {
            let local_frame = pose.local_transforms.get(bi).unwrap_or(&bone.rest_local);
            let local = Rigid64::from_frame(local_frame);
            let w = match bone.parent {
                Some(p) => posed_world[p as usize].mul(local),
                None => local,
            };
            posed_world.push(w);
        }
        let skin_frames: Vec<Rigid64> = posed_world
            .iter()
            .zip(self.inv_bind.iter())
            .map(|(pw, ib)| pw.mul(*ib))
            .collect();

        // Bind-space morph targets
        let mut base_pos = self.rest_positions.clone();
        if !pose.morph_weights.is_empty() && !skin.morph_targets.is_empty() {
            for mt in &skin.morph_targets {
                let w = f64::from(pose.morph_weights.get(&mt.name).copied().unwrap_or(0.0));
                if w == 0.0 {
                    continue;
                }
                for d in &mt.deltas {
                    if let Some(dst) = base_pos.get_mut(d.vertex as usize) {
                        dst[0] += f64::from(d.offset[0]) * w;
                        dst[1] += f64::from(d.offset[1]) * w;
                        dst[2] += f64::from(d.offset[2]) * w;
                    }
                }
            }
        }

        match mode {
            SkinningEvalMode::Lbs => {
                let mut out = Vec::with_capacity(base_pos.len());
                for (vi, &p) in base_pos.iter().enumerate() {
                    let mut sum = [0.0f64; 3];
                    for inf in &skin.weights[vi] {
                        let w = f64::from(inf.weight);
                        let tp = skin_frames[inf.bone as usize].apply_point(p);
                        sum[0] += tp[0] * w;
                        sum[1] += tp[1] * w;
                        sum[2] += tp[2] * w;
                    }
                    out.push(sum);
                }
                out
            }
            SkinningEvalMode::Dqs => {
                let dual_quats: Vec<([f64; 4], [f64; 4])> = skin_frames
                    .iter()
                    .map(|f| {
                        let qr = quat_from_mat3(f.rot);
                        let tq = [f.trans[0], f.trans[1], f.trans[2], 0.0];
                        let qd_raw = quat_mul(tq, qr);
                        let qd = [
                            0.5 * qd_raw[0],
                            0.5 * qd_raw[1],
                            0.5 * qd_raw[2],
                            0.5 * qd_raw[3],
                        ];
                        (qr, qd)
                    })
                    .collect();

                let mut out = Vec::with_capacity(base_pos.len());
                for (vi, &p) in base_pos.iter().enumerate() {
                    let infs = &skin.weights[vi];
                    if infs.is_empty() {
                        out.push(p);
                        continue;
                    }
                    let pivot_qr = dual_quats[infs[0].bone as usize].0;
                    let mut qr_sum = [0.0f64; 4];
                    let mut qd_sum = [0.0f64; 4];
                    for inf in infs {
                        let (qr, qd) = dual_quats[inf.bone as usize];
                        let dot = qr[0] * pivot_qr[0]
                            + qr[1] * pivot_qr[1]
                            + qr[2] * pivot_qr[2]
                            + qr[3] * pivot_qr[3];
                        let w = if dot < 0.0 {
                            -f64::from(inf.weight)
                        } else {
                            f64::from(inf.weight)
                        };
                        for k in 0..4 {
                            qr_sum[k] += qr[k] * w;
                            qd_sum[k] += qd[k] * w;
                        }
                    }
                    let norm = (qr_sum[0] * qr_sum[0]
                        + qr_sum[1] * qr_sum[1]
                        + qr_sum[2] * qr_sum[2]
                        + qr_sum[3] * qr_sum[3])
                        .sqrt();
                    if norm > 1e-15 && norm.is_finite() {
                        let inv = 1.0 / norm;
                        let qr = [
                            qr_sum[0] * inv,
                            qr_sum[1] * inv,
                            qr_sum[2] * inv,
                            qr_sum[3] * inv,
                        ];
                        let qd = [
                            qd_sum[0] * inv,
                            qd_sum[1] * inv,
                            qd_sum[2] * inv,
                            qd_sum[3] * inv,
                        ];
                        let qr_conj = [-qr[0], -qr[1], -qr[2], qr[3]];
                        let t_quat = quat_mul(qd, qr_conj);
                        let t = [2.0 * t_quat[0], 2.0 * t_quat[1], 2.0 * t_quat[2]];
                        let rot = mat3_from_quat(qr);
                        out.push([
                            rot[0][0] * p[0] + rot[0][1] * p[1] + rot[0][2] * p[2] + t[0],
                            rot[1][0] * p[0] + rot[1][1] * p[1] + rot[1][2] * p[2] + t[1],
                            rot[2][0] * p[0] + rot[2][1] * p[1] + rot[2][2] * p[2] + t[2],
                        ]);
                    } else {
                        out.push(p);
                    }
                }
                out
            }
        }
    }
}

// ============================================================================
// Uniform Spatial Hash Grid for Closest-Point-on-Triangle Queries
// ============================================================================

struct SurfaceHit {
    normal: [f64; 3],
    unsigned_distance: f64,
    signed_distance: f64,
}

struct SurfaceQueryMesh {
    positions: Vec<[f64; 3]>,
    vertex_normals: Vec<[f64; 3]>,
    triangles: Vec<[usize; 3]>,
    face_normals: Vec<[f64; 3]>,
    cell_size: f64,
    grid: BTreeMap<(i32, i32, i32), Vec<usize>>,
}

impl SurfaceQueryMesh {
    fn from_polymesh(mesh: &PolyMesh, search_radius: f64) -> Result<Self, ModelError> {
        let ordered_vids: Vec<VertexId> = mesh.vertices.keys().copied().collect();
        let positions: Vec<[f64; 3]> = ordered_vids
            .iter()
            .map(|vid| {
                let p = mesh.vertices[vid];
                [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])]
            })
            .collect();
        let tri_res = triangulate(mesh)?;
        let triangles: Vec<[usize; 3]> = tri_res
            .mesh
            .triangles
            .iter()
            .map(|t| [t[0] as usize, t[1] as usize, t[2] as usize])
            .collect();
        Ok(Self::from_indexed_triangles(
            positions,
            triangles,
            search_radius,
        ))
    }

    fn from_indexed_triangles(
        positions: Vec<[f64; 3]>,
        triangles: Vec<[usize; 3]>,
        search_radius: f64,
    ) -> Self {
        let mut v_accum = vec![[0.0f64; 3]; positions.len()];
        let mut face_normals = Vec::with_capacity(triangles.len());
        let cell_size = (search_radius * 0.5).clamp(0.04, 0.5);
        let inv_cell = 1.0 / cell_size;
        let mut grid: BTreeMap<(i32, i32, i32), Vec<usize>> = BTreeMap::new();

        for (ti, &[ia, ib, ic]) in triangles.iter().enumerate() {
            let a = positions[ia];
            let b = positions[ib];
            let c = positions[ic];
            let raw_n = cross3(sub3(b, a), sub3(c, a));
            let fn_unit = normalize3_or(raw_n, [0.0, 0.0, 1.0]);
            face_normals.push(fn_unit);
            v_accum[ia] = add3(v_accum[ia], raw_n);
            v_accum[ib] = add3(v_accum[ib], raw_n);
            v_accum[ic] = add3(v_accum[ic], raw_n);

            let min_x = (a[0].min(b[0]).min(c[0]) * inv_cell).floor() as i32;
            let max_x = (a[0].max(b[0]).max(c[0]) * inv_cell).floor() as i32;
            let min_y = (a[1].min(b[1]).min(c[1]) * inv_cell).floor() as i32;
            let max_y = (a[1].max(b[1]).max(c[1]) * inv_cell).floor() as i32;
            let min_z = (a[2].min(b[2]).min(c[2]) * inv_cell).floor() as i32;
            let max_z = (a[2].max(b[2]).max(c[2]) * inv_cell).floor() as i32;
            // Clamp huge degenerate spans so grid stays bounded
            let cx0 = min_x;
            let cx1 = max_x.min(min_x + 12);
            let cy0 = min_y;
            let cy1 = max_y.min(min_y + 12);
            let cz0 = min_z;
            let cz1 = max_z.min(min_z + 12);
            for gx in cx0..=cx1 {
                for gy in cy0..=cy1 {
                    for gz in cz0..=cz1 {
                        grid.entry((gx, gy, gz)).or_default().push(ti);
                    }
                }
            }
        }

        let vertex_normals = v_accum
            .into_iter()
            .map(|n| normalize3_or(n, [0.0, 0.0, 1.0]))
            .collect();

        Self {
            positions,
            vertex_normals,
            triangles,
            face_normals,
            cell_size,
            grid,
        }
    }

    fn closest_surface_point(&self, p: [f64; 3], max_radius: f64) -> Option<SurfaceHit> {
        let inv_cell = 1.0 / self.cell_size;
        let reach = (max_radius * inv_cell).ceil() as i32;
        let reach = reach.clamp(1, 3);
        let gx = (p[0] * inv_cell).floor() as i32;
        let gy = (p[1] * inv_cell).floor() as i32;
        let gz = (p[2] * inv_cell).floor() as i32;

        let mut best_dist_sq = max_radius * max_radius;
        let mut best: Option<(usize, [f64; 3], [f64; 3])> = None;
        let mut tested = 0usize;

        for dx in -reach..=reach {
            for dy in -reach..=reach {
                for dz in -reach..=reach {
                    let Some(bucket) = self.grid.get(&(gx + dx, gy + dy, gz + dz)) else {
                        continue;
                    };
                    for &ti in bucket {
                        tested += 1;
                        let [ia, ib, ic] = self.triangles[ti];
                        let (q, bary) = closest_point_on_triangle(
                            p,
                            self.positions[ia],
                            self.positions[ib],
                            self.positions[ic],
                        );
                        let diff = sub3(p, q);
                        let d2 = dot3(diff, diff);
                        if d2 < best_dist_sq {
                            best_dist_sq = d2;
                            best = Some((ti, q, bary));
                        }
                    }
                }
            }
        }

        // Fallback to exact scan when spatial neighborhood was empty on small meshes.
        if tested == 0 && self.triangles.len() <= 2048 {
            for (ti, &[ia, ib, ic]) in self.triangles.iter().enumerate() {
                let (q, bary) = closest_point_on_triangle(
                    p,
                    self.positions[ia],
                    self.positions[ib],
                    self.positions[ic],
                );
                let diff = sub3(p, q);
                let d2 = dot3(diff, diff);
                if d2 < best_dist_sq {
                    best_dist_sq = d2;
                    best = Some((ti, q, bary));
                }
            }
        }

        let (ti, q, bary) = best?;
        let [ia, ib, ic] = self.triangles[ti];
        let fn_unit = self.face_normals[ti];
        // Interpolate smooth vertex normal (pseudo-normal) for accurate sign on edges/vertices!
        let interp_n = add3(
            add3(
                scale3(self.vertex_normals[ia], bary[0]),
                scale3(self.vertex_normals[ib], bary[1]),
            ),
            scale3(self.vertex_normals[ic], bary[2]),
        );
        let n = normalize3_or(interp_n, fn_unit);
        let diff = sub3(p, q);
        let unsigned_distance = best_dist_sq.sqrt();
        let signed_distance = dot3(diff, n);

        Some(SurfaceHit {
            normal: n,
            unsigned_distance,
            signed_distance,
        })
    }
}

/// Exact Ericson Voronoi-region closest point on triangle `(a, b, c)` returning `(point, [u, v, w])`.
fn closest_point_on_triangle(
    p: [f64; 3],
    a: [f64; 3],
    b: [f64; 3],
    c: [f64; 3],
) -> ([f64; 3], [f64; 3]) {
    let ab = sub3(b, a);
    let ac = sub3(c, a);
    let ap = sub3(p, a);
    let d1 = dot3(ab, ap);
    let d2 = dot3(ac, ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return (a, [1.0, 0.0, 0.0]);
    }

    let bp = sub3(p, b);
    let d3 = dot3(ab, bp);
    let d4 = dot3(ac, bp);
    if d3 >= 0.0 && d4 <= d3 {
        return (b, [0.0, 1.0, 0.0]);
    }

    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return (add3(a, scale3(ab, v)), [1.0 - v, v, 0.0]);
    }

    let cp = sub3(p, c);
    let d5 = dot3(ab, cp);
    let d6 = dot3(ac, cp);
    if d6 >= 0.0 && d5 <= d6 {
        return (c, [0.0, 0.0, 1.0]);
    }

    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return (add3(a, scale3(ac, w)), [1.0 - w, 0.0, w]);
    }

    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return (add3(b, scale3(sub3(c, b), w)), [0.0, 1.0 - w, w]);
    }

    let denom = 1.0 / (va + vb + vc);
    let v = vb * denom;
    let w = vc * denom;
    let u = 1.0 - v - w;
    (add3(a, add3(scale3(ab, v), scale3(ac, w))), [u, v, w])
}
