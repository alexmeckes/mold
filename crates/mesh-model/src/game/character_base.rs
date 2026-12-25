//! Parametric organic character base meshes (`Heroic`, `Stylized`, `Athletic`, `Stout`,
//! `Quadruped`) built via parallel SDF smooth blending, plus zero-poke-through garment shell
//! extraction (`extract_garment_shell`).

use super::sdf_blend::{SdfBlendOptions, build_sdf_blend_mesh_with_target_height};
use super::*;
use mold_presets::{build_biped_nodes, build_quadruped_nodes};

// ============================================================================
// 1. Parametric Character Base Types
// ============================================================================

pub use mold_presets::{CharacterArchetype, CharacterBaseOptions, CharacterPose};

/// World-space attachment socket anchored to a semantic character bone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct CharacterSocket {
    pub name: String,
    pub bone_name: String,
    pub position: [f64; 3],
    /// Unit quaternion `[x, y, z, w]` in world space.
    pub rotation_quat: [f32; 4],
}

/// Result of [`build_character_base`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct CharacterBaseResult {
    pub mesh: PolyMesh,
    pub archetype: CharacterArchetype,
    pub pose: CharacterPose,
    pub height: f64,
    /// Semantic anatomical face roles (without leading `$`, matching `mesh-document` role keys).
    pub role_faces: BTreeMap<String, Vec<FaceId>>,
    pub sockets: Vec<CharacterSocket>,
    /// Mean L/R mirror symmetry error across `X = 0`.
    pub symmetry_error: f64,
}

// ============================================================================
// 2. Zero-Poke-Through Garment Shell Types
// ============================================================================

/// Parameters controlling [`extract_garment_shell`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct GarmentShellOptions {
    /// Outward clearance from the body surface to the garment's inner wall (`> 0.0`, default `0.015`).
    pub ease: f64,
    /// Wall thickness outward from the inner wall to the outer wall (`> 0.0`, default `0.008`).
    pub thickness: f64,
    /// Optional extra outward radial flare near the bottom boundary (`min_z`) of the garment (`>= 0.0`).
    pub hem_flare: f64,
    /// Number of Laplacian smoothing passes applied to offset normals (`0..=4`, default `1`).
    pub smooth_iterations: usize,
}

impl Default for GarmentShellOptions {
    fn default() -> Self {
        Self {
            ease: 0.015,
            thickness: 0.008,
            hem_flare: 0.0,
            smooth_iterations: 1,
        }
    }
}

/// Result of [`extract_garment_shell`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct GarmentShellResult {
    pub mesh: PolyMesh,
    pub source_face_count: usize,
    pub vertex_count: usize,
    pub triangle_count: usize,
    pub ease: f64,
    pub thickness: f64,
}

// ============================================================================
// Shared Math Helpers
// ============================================================================

#[inline]
fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn add3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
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
fn norm3(v: [f64; 3]) -> f64 {
    dot3(v, v).sqrt()
}

#[inline]
fn unit3(v: [f64; 3], fallback: [f64; 3]) -> [f64; 3] {
    let n = norm3(v);
    if n.is_finite() && n > 1e-12 {
        scale3(v, 1.0 / n)
    } else {
        fallback
    }
}

fn measure_symmetry_error(mesh: &PolyMesh) -> f64 {
    if mesh.vertices.is_empty() {
        return 0.0;
    }
    let pts: Vec<[f64; 3]> = mesh.vertices.values().map(|p| p.map(f64::from)).collect();
    // Sort by Z for fast local-window mirror search (exact because Z is unchanged under X-mirror).
    let mut order: Vec<usize> = (0..pts.len()).collect();
    order.sort_by(|&a, &b| pts[a][2].total_cmp(&pts[b][2]));
    let sorted_pts: Vec<[f64; 3]> = order.iter().map(|&i| pts[i]).collect();

    let eval_chunk = |chunk: &[[f64; 3]], out: &mut [f64]| {
        for (&p, dst) in chunk.iter().zip(out.iter_mut()) {
            let mirror = [-p[0], p[1], p[2]];
            let pos = sorted_pts.partition_point(|q| q[2] < p[2] - 1e-3);
            let mut best_sq = f64::INFINITY;
            let z_hi = p[2] + 1e-3;
            for &q in &sorted_pts[pos..] {
                if q[2] > z_hi {
                    break;
                }
                let d = sub3(q, mirror);
                let d2 = dot3(d, d);
                if d2 < best_sq {
                    best_sq = d2;
                    if best_sq == 0.0 {
                        break;
                    }
                }
            }
            if !best_sq.is_finite() {
                for &q in &pts {
                    let d = sub3(q, mirror);
                    let d2 = dot3(d, d);
                    if d2 < best_sq {
                        best_sq = d2;
                        if best_sq == 0.0 {
                            break;
                        }
                    }
                }
            }
            *dst = best_sq.sqrt();
        }
    };

    let workers = if pts.len() >= 1024 {
        std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(8)
    } else {
        1
    };

    if workers <= 1 {
        let mut total = 0.0_f64;
        for &p in &pts {
            let mirror = [-p[0], p[1], p[2]];
            let pos = sorted_pts.partition_point(|q| q[2] < p[2] - 1e-3);
            let mut best_sq = f64::INFINITY;
            let z_hi = p[2] + 1e-3;
            for &q in &sorted_pts[pos..] {
                if q[2] > z_hi {
                    break;
                }
                let d = sub3(q, mirror);
                let d2 = dot3(d, d);
                if d2 < best_sq {
                    best_sq = d2;
                    if best_sq == 0.0 {
                        break;
                    }
                }
            }
            if !best_sq.is_finite() {
                for &q in &pts {
                    let d = sub3(q, mirror);
                    let d2 = dot3(d, d);
                    if d2 < best_sq {
                        best_sq = d2;
                        if best_sq == 0.0 {
                            break;
                        }
                    }
                }
            }
            total += best_sq.sqrt();
        }
        return total / pts.len() as f64;
    }

    let mut dists = vec![0.0_f64; pts.len()];
    let chunk_size = pts.len().div_ceil(workers);
    std::thread::scope(|scope| {
        let mut pairs = pts.chunks(chunk_size).zip(dists.chunks_mut(chunk_size));
        if let Some((first_pts, first_out)) = pairs.next() {
            let handles: Vec<_> = pairs
                .map(|(p_chunk, o_chunk)| scope.spawn(move || eval_chunk(p_chunk, o_chunk)))
                .collect();
            eval_chunk(first_pts, first_out);
            for h in handles {
                h.join().expect("measure_symmetry_error worker panicked");
            }
        }
    });
    // Sum in exact original vertex order for 100% bit-exact f64 result.
    let mut total = 0.0_f64;
    for d in dists {
        total += d;
    }
    total / pts.len() as f64
}

// ============================================================================
// 1. Parametric Character Base Builder
// ============================================================================

fn validate_character_options(options: &CharacterBaseOptions) -> Result<(), ModelError> {
    if !options.height.is_finite() || !(0.2..=10.0).contains(&options.height) {
        return Err(invalid("character height must be finite in 0.2..=10.0"));
    }
    if !options.head_ratio.is_finite() || !(0.08..=0.25).contains(&options.head_ratio) {
        return Err(invalid(
            "character head_ratio must be finite in 0.08..=0.25",
        ));
    }
    if !options.shoulder_width.is_finite() || !(0.6..=1.6).contains(&options.shoulder_width) {
        return Err(invalid(
            "character shoulder_width must be finite in 0.6..=1.6",
        ));
    }
    if !options.hip_width.is_finite() || !(0.6..=1.6).contains(&options.hip_width) {
        return Err(invalid("character hip_width must be finite in 0.6..=1.6"));
    }
    if !options.torso_taper.is_finite() || !(0.6..=1.5).contains(&options.torso_taper) {
        return Err(invalid("character torso_taper must be finite in 0.6..=1.5"));
    }
    if !options.limb_thickness.is_finite() || !(0.6..=1.6).contains(&options.limb_thickness) {
        return Err(invalid(
            "character limb_thickness must be finite in 0.6..=1.6",
        ));
    }
    Ok(())
}

/// Upright weapon-holding socket orientation (`+90°` yaw around `+Z`): keeps local `+Z`
/// (polearm shaft / blade length) strictly vertical (`+Z`) while orienting local `+X`
/// (e.g. halberd cutting edge) forward along the character's `+Y` facing direction.
const UPRIGHT_WEAPON_SOCKET_QUAT: [f32; 4] = [
    0.0,
    0.0,
    std::f32::consts::FRAC_1_SQRT_2,
    std::f32::consts::FRAC_1_SQRT_2,
];

/// Minimum safe edge length needed so `character_skin::deform` stays strictly within its
/// `2e-6` relative rest-pose rounding bound for `f32` vertex coordinates.
fn skin_safe_min_edge_f64(positions: &[[f64; 3]]) -> f64 {
    let mut max_abs = 0.0_f64;
    for p in positions {
        max_abs = max_abs.max(p[0].abs()).max(p[1].abs()).max(p[2].abs());
    }
    let hi = (max_abs as f32).abs();
    let half_ulp = if hi.is_finite() && hi > 0.0 {
        0.5 * f64::from(hi.next_up() - hi)
    } else {
        0.0
    };
    (half_ulp / 2e-6) * 1.04
}

/// Applies symmetry-, ground-, height-, and `animation_ready`-preserving volume-preserving
/// Taubin fairing (`lambda = 0.50, mu = -0.53`) plus `FaceShading::Smooth` to a character base
/// mesh so limbs, torso, and head render as smooth stylized geometry rather than voxel steps.
///
/// Returns the final grounded height (`max_z` after re-normalization) and incremental scale ratio.
fn fair_character_base_mesh(mesh: &mut PolyMesh, target_height: f64) -> (f64, f64) {
    for face in mesh.faces.values_mut() {
        face.shading = FaceShading::Smooth;
    }

    let vids: Vec<VertexId> = mesh.vertices.keys().copied().collect();
    if vids.is_empty() {
        return (target_height, 1.0);
    }
    let vert_lookup = crate::fast_hash::VertexLookup::from_vertices(&mesh.vertices);
    let base_pos: Vec<[f64; 3]> = vids
        .iter()
        .map(|vid| mesh.vertices[vid].map(f64::from))
        .collect();
    let mut base_min_z = f64::INFINITY;
    let mut base_max_z = f64::NEG_INFINITY;
    for &p in &base_pos {
        base_min_z = base_min_z.min(p[2]);
        base_max_z = base_max_z.max(p[2]);
    }
    let orig_height = (base_max_z - base_min_z).max(1e-6);

    let mut tris: Vec<[usize; 3]> = Vec::with_capacity(mesh.faces.len());
    let mut neighbors: Vec<Vec<usize>> = (0..vids.len()).map(|_| Vec::with_capacity(8)).collect();
    for face in mesh.faces.values() {
        let idx = |v: VertexId| -> usize {
            vert_lookup
                .get(v)
                .map_or_else(|| vids.binary_search(&v).unwrap(), |i| i as usize)
        };
        if face.vertices.len() == 3 {
            let a = idx(face.vertices[0]);
            let b = idx(face.vertices[1]);
            let c = idx(face.vertices[2]);
            tris.push([a, b, c]);
        }
        let n = face.vertices.len();
        for k in 0..n {
            let u = idx(face.vertices[k]);
            let v = idx(face.vertices[(k + 1) % n]);
            neighbors[u].push(v);
            neighbors[v].push(u);
        }
    }
    for nb in &mut neighbors {
        nb.sort_unstable();
        nb.dedup();
    }

    let mut vert_tris: Vec<Vec<usize>> = vec![Vec::new(); vids.len()];
    let mut base_ref_normals: Vec<[f64; 3]> = Vec::with_capacity(tris.len());
    let mut base_ref_lens: Vec<f64> = Vec::with_capacity(tris.len());
    for (ti, &[a, b, c]) in tris.iter().enumerate() {
        vert_tris[a].push(ti);
        vert_tris[b].push(ti);
        vert_tris[c].push(ti);
        let n = cross3(
            sub3(base_pos[b], base_pos[a]),
            sub3(base_pos[c], base_pos[a]),
        );
        base_ref_lens.push(norm3(n));
        base_ref_normals.push(n);
    }

    let is_sym: Vec<bool> = base_pos.iter().map(|p| p[0].abs() <= 1e-5).collect();
    let sole_band = (target_height * 0.002).clamp(1.5e-3, 4.0e-3);
    let is_sole: Vec<bool> = base_pos
        .iter()
        .map(|p| (p[2] - base_min_z) <= sole_band)
        .collect();
    let mut base_min_edge_sq = f64::INFINITY;
    for &[a, b, c] in &tris {
        let dab = sub3(base_pos[b], base_pos[a]);
        let dbc = sub3(base_pos[c], base_pos[b]);
        let dca = sub3(base_pos[a], base_pos[c]);
        base_min_edge_sq = base_min_edge_sq
            .min(dot3(dab, dab))
            .min(dot3(dbc, dbc))
            .min(dot3(dca, dca));
    }
    let base_min_edge = base_min_edge_sq.sqrt();
    let safe_edge = skin_safe_min_edge_f64(&base_pos).min(base_min_edge * 0.99);
    let safe_edge_sq = safe_edge * safe_edge;
    let min_cn_len = (target_height * target_height * 1e-9).max(1e-12);

    const LAMBDA: f64 = 0.48;
    const MU: f64 = -0.50;

    for passes in [8usize, 5, 3, 1] {
        let mut pos = base_pos.clone();
        let mut scratch = pos.clone();
        let mut ref_normals = base_ref_normals.clone();
        let mut ref_lens = base_ref_lens.clone();
        let mut lambda_alpha = vec![0.0_f64; pos.len()];
        for _ in 0..passes {
            for &factor in &[LAMBDA, MU] {
                for i in 0..pos.len() {
                    let nb = &neighbors[i];
                    if nb.is_empty() {
                        scratch[i] = pos[i];
                        if factor > 0.0 {
                            lambda_alpha[i] = 0.0;
                        }
                        continue;
                    }
                    if factor < 0.0 && lambda_alpha[i] <= 0.0 {
                        scratch[i] = pos[i];
                        continue;
                    }
                    let mut avg = [0.0_f64; 3];
                    for &j in nb {
                        avg = add3(avg, pos[j]);
                    }
                    let inv = 1.0 / nb.len() as f64;
                    let p = pos[i];
                    let eff_factor = if factor < 0.0 {
                        factor * lambda_alpha[i]
                    } else {
                        factor
                    };
                    let mut delta = [
                        eff_factor * (avg[0] * inv - p[0]),
                        eff_factor * (avg[1] * inv - p[1]),
                        eff_factor * (avg[2] * inv - p[2]),
                    ];
                    if is_sym[i] {
                        delta[0] = 0.0;
                    }
                    if is_sole[i] {
                        delta[2] = 0.0;
                    }
                    let mut chosen = p;
                    let mut accepted_alpha = 0.0_f64;
                    for alpha in [1.0_f64, 0.5, 0.25, 0.125] {
                        let mut cand = add3(p, scale3(delta, alpha));
                        if is_sym[i] {
                            cand[0] = 0.0;
                        }
                        if is_sole[i] {
                            cand[2] = p[2];
                        }
                        let mut ok = true;
                        for &j in nb {
                            let new_sq = dot3(sub3(cand, pos[j]), sub3(cand, pos[j]));
                            if new_sq < safe_edge_sq {
                                let old_sq = dot3(sub3(p, pos[j]), sub3(p, pos[j]));
                                if new_sq < old_sq * (1.0 - 1e-9) {
                                    ok = false;
                                    break;
                                }
                            }
                        }
                        if !ok {
                            continue;
                        }
                        for &ti in &vert_tris[i] {
                            let [a, b, c] = tris[ti];
                            let pa = if a == i { cand } else { pos[a] };
                            let pb = if b == i { cand } else { pos[b] };
                            let pc = if c == i { cand } else { pos[c] };
                            let cn = cross3(sub3(pb, pa), sub3(pc, pa));
                            let cn_len = norm3(cn);
                            if !cn_len.is_finite()
                                || cn_len < min_cn_len
                                || (ref_lens[ti] > min_cn_len
                                    && dot3(cn, ref_normals[ti]) <= 0.05 * cn_len * ref_lens[ti])
                            {
                                ok = false;
                                break;
                            }
                        }
                        if ok {
                            chosen = cand;
                            accepted_alpha = alpha;
                            break;
                        }
                    }
                    if factor > 0.0 {
                        lambda_alpha[i] = accepted_alpha;
                    }
                    scratch[i] = chosen;
                }
                // Roll back any triangle inverted by simultaneous adjacent vertex motion.
                for _ in 0..4 {
                    let mut reverted = false;
                    for (ti, &[a, b, c]) in tris.iter().enumerate() {
                        let cn = cross3(sub3(scratch[b], scratch[a]), sub3(scratch[c], scratch[a]));
                        let cn_len = norm3(cn);
                        if !cn_len.is_finite()
                            || cn_len < min_cn_len
                            || (ref_lens[ti] > min_cn_len
                                && dot3(cn, ref_normals[ti]) <= 0.05 * cn_len * ref_lens[ti])
                        {
                            scratch[a] = pos[a];
                            scratch[b] = pos[b];
                            scratch[c] = pos[c];
                            reverted = true;
                        }
                    }
                    if !reverted {
                        break;
                    }
                }
                for &[a, b, c] in &tris {
                    for (u, v) in [(a, b), (b, c), (c, a)] {
                        let new_sq =
                            dot3(sub3(scratch[u], scratch[v]), sub3(scratch[u], scratch[v]));
                        if new_sq < safe_edge_sq {
                            let old_sq = dot3(sub3(pos[u], pos[v]), sub3(pos[u], pos[v]));
                            if new_sq < old_sq * (1.0 - 1e-9) {
                                scratch[u] = pos[u];
                                scratch[v] = pos[v];
                            }
                        }
                    }
                }
                pos.copy_from_slice(&scratch);
            }
            for (ti, &[a, b, c]) in tris.iter().enumerate() {
                let n = cross3(sub3(pos[b], pos[a]), sub3(pos[c], pos[a]));
                let nl = norm3(n);
                if nl.is_finite() && nl >= min_cn_len {
                    ref_normals[ti] = n;
                    ref_lens[ti] = nl;
                }
            }
        }

        // Re-ground `min_z == 0.0` and uniformly rescale to exact `target_height` while keeping
        // `X = 0` symmetry exact.
        let mut lo_z = f64::INFINITY;
        let mut hi_z = f64::NEG_INFINITY;
        for &p in &pos {
            lo_z = lo_z.min(p[2]);
            hi_z = hi_z.max(p[2]);
        }
        let span_z = hi_z - lo_z;
        if !span_z.is_finite() || span_z <= 1e-6 {
            continue;
        }
        let s = target_height / span_z;
        for (i, p) in pos.iter_mut().enumerate() {
            p[0] = if is_sym[i] { 0.0 } else { p[0] * s };
            p[1] *= s;
            p[2] = (p[2] - lo_z) * s;
        }

        // Guard against shrinking any edge below `character_skin`'s rest-pose rounding margin
        // or flipping volume.
        let mut min_edge_sq = f64::INFINITY;
        let mut vol6 = 0.0_f64;
        for &[a, b, c] in &tris {
            let pa = pos[a];
            let pb = pos[b];
            let pc = pos[c];
            let dab = sub3(pb, pa);
            let dbc = sub3(pc, pb);
            let dca = sub3(pa, pc);
            min_edge_sq = min_edge_sq
                .min(dot3(dab, dab))
                .min(dot3(dbc, dbc))
                .min(dot3(dca, dca));
            vol6 += dot3(pa, cross3(pb, pc));
        }
        if vol6 <= 0.0 || min_edge_sq.sqrt() < safe_edge {
            continue;
        }

        let mut cand = mesh.clone();
        for (&vid, &p) in vids.iter().zip(&pos) {
            if let Some(dst) = cand.vertices.get_mut(&vid) {
                *dst = [p[0] as f32, p[1] as f32, p[2] as f32];
            }
        }
        if validate(&cand).is_ok() {
            let final_max_z = cand
                .vertices
                .values()
                .map(|p| f64::from(p[2]))
                .fold(f64::NEG_INFINITY, f64::max);
            *mesh = cand;
            return (final_max_z, final_max_z / orig_height);
        }
    }

    (base_max_z, 1.0)
}

/// Builds a watertight, symmetric, grounded (`min_z == 0.0`, facing `+Y`, `+Z` up)
/// parametric character base mesh with semantic anatomical face roles and attachment sockets.
pub fn build_character_base(
    options: &CharacterBaseOptions,
) -> Result<CharacterBaseResult, ModelError> {
    validate_character_options(options)?;
    let resolution = options.resolution.clamp(16, 48);

    let sdf_opts = SdfBlendOptions {
        resolution,
        padding: (0.025 * options.height).max(0.02),
        smooth_iterations: 10,
        project_to_surface: true,
        ground_z: true,
    };

    let identity_q = [0.0_f32, 0.0, 0.0, 1.0];

    if options.archetype == CharacterArchetype::Quadruped {
        let (nodes, lm) = build_quadruped_nodes(options, resolution);
        let (mut sdf_res, base_scale, _) =
            build_sdf_blend_mesh_with_target_height(&nodes, &sdf_opts, Some(options.height))?;
        let (final_max_z, fair_scale) = fair_character_base_mesh(&mut sdf_res.mesh, options.height);
        let scale = base_scale * fair_scale;

        let head_cy = lm.head_center[1] * scale;
        let vert_lookup = crate::fast_hash::VertexLookup::from_vertices(&sdf_res.mesh.vertices);
        let vert_pos: Vec<[f32; 3]> = sdf_res.mesh.vertices.values().copied().collect();
        let centroid_of = |fid: FaceId| -> [f64; 3] {
            let Some(face) = sdf_res.mesh.faces.get(&fid) else {
                return [0.0; 3];
            };
            if face.vertices.is_empty() {
                return [0.0; 3];
            }
            let mut sum = [0.0_f64; 3];
            for &vid in &face.vertices {
                let p = vert_lookup
                    .get(vid)
                    .map_or_else(|| sdf_res.mesh.vertices[&vid], |idx| vert_pos[idx as usize]);
                sum[0] += f64::from(p[0]);
                sum[1] += f64::from(p[1]);
                sum[2] += f64::from(p[2]);
            }
            let inv = 1.0 / face.vertices.len() as f64;
            [sum[0] * inv, sum[1] * inv, sum[2] * inv]
        };

        let mut role_faces: BTreeMap<String, Vec<FaceId>> = BTreeMap::new();
        let mut face_buf = Vec::new();
        let mut leg_fl = Vec::new();
        let mut leg_fr = Vec::new();
        let mut leg_bl = Vec::new();
        let mut leg_br = Vec::new();
        for (lbl, fids) in &sdf_res.node_labels {
            match lbl.as_str() {
                "head" => {
                    role_faces
                        .entry("head".into())
                        .or_default()
                        .extend(fids.iter().copied());
                    for &fid in fids {
                        if centroid_of(fid)[1] >= head_cy {
                            face_buf.push(fid);
                        }
                    }
                }
                "neck" => role_faces
                    .entry("neck".into())
                    .or_default()
                    .extend(fids.iter().copied()),
                "torso" => role_faces
                    .entry("torso".into())
                    .or_default()
                    .extend(fids.iter().copied()),
                "leg_f" => {
                    for &fid in fids {
                        if centroid_of(fid)[0] >= 0.0 {
                            leg_fl.push(fid);
                        } else {
                            leg_fr.push(fid);
                        }
                    }
                }
                "leg_b" => {
                    for &fid in fids {
                        if centroid_of(fid)[0] >= 0.0 {
                            leg_bl.push(fid);
                        } else {
                            leg_br.push(fid);
                        }
                    }
                }
                "tail" => role_faces
                    .entry("tail".into())
                    .or_default()
                    .extend(fids.iter().copied()),
                _ => {}
            }
        }
        for (name, buf) in [
            ("face", face_buf),
            ("leg_fl", leg_fl),
            ("leg_fr", leg_fr),
            ("leg_bl", leg_bl),
            ("leg_br", leg_br),
        ] {
            if !buf.is_empty() {
                role_faces.entry(name.into()).or_default().extend(buf);
            }
        }
        for v in role_faces.values_mut() {
            v.sort();
            v.dedup();
        }

        let sockets = vec![
            CharacterSocket {
                name: "head_crown".into(),
                bone_name: "head".into(),
                position: [
                    0.0,
                    lm.head_center[1] * scale,
                    (lm.head_top_z * scale).min(final_max_z),
                ],
                rotation_quat: identity_q,
            },
            CharacterSocket {
                name: "collar_mount".into(),
                bone_name: "neck".into(),
                position: scale3(lm.neck_mid, scale),
                rotation_quat: identity_q,
            },
            CharacterSocket {
                name: "back_mount".into(),
                bone_name: "torso".into(),
                position: scale3(lm.back_mount, scale),
                rotation_quat: identity_q,
            },
            CharacterSocket {
                name: "chest_center".into(),
                bone_name: "torso".into(),
                position: scale3(lm.chest_front, scale),
                rotation_quat: identity_q,
            },
            CharacterSocket {
                name: "tail_tip".into(),
                bone_name: "tail".into(),
                position: scale3(lm.tail_tip, scale),
                rotation_quat: identity_q,
            },
        ];

        let symmetry_error = measure_symmetry_error(&sdf_res.mesh);
        return Ok(CharacterBaseResult {
            mesh: sdf_res.mesh,
            archetype: options.archetype,
            pose: options.pose,
            height: final_max_z,
            role_faces,
            sockets,
            symmetry_error,
        });
    }

    // Biped archetypes (Heroic, Stylized, Athletic, Stout).
    let (nodes, lm) = build_biped_nodes(options, resolution);
    let (mut sdf_res, base_scale, _) =
        build_sdf_blend_mesh_with_target_height(&nodes, &sdf_opts, Some(options.height))?;
    let (final_max_z, fair_scale) = fair_character_base_mesh(&mut sdf_res.mesh, options.height);
    let scale = base_scale * fair_scale;

    let head_cy = lm.head_center[1] * scale;
    let vert_lookup = crate::fast_hash::VertexLookup::from_vertices(&sdf_res.mesh.vertices);
    let vert_pos: Vec<[f32; 3]> = sdf_res.mesh.vertices.values().copied().collect();
    let centroid_of = |fid: FaceId| -> [f64; 3] {
        let Some(face) = sdf_res.mesh.faces.get(&fid) else {
            return [0.0; 3];
        };
        if face.vertices.is_empty() {
            return [0.0; 3];
        }
        let mut sum = [0.0_f64; 3];
        for &vid in &face.vertices {
            let p = vert_lookup
                .get(vid)
                .map_or_else(|| sdf_res.mesh.vertices[&vid], |idx| vert_pos[idx as usize]);
            sum[0] += f64::from(p[0]);
            sum[1] += f64::from(p[1]);
            sum[2] += f64::from(p[2]);
        }
        let inv = 1.0 / face.vertices.len() as f64;
        [sum[0] * inv, sum[1] * inv, sum[2] * inv]
    };

    let mut role_faces: BTreeMap<String, Vec<FaceId>> = BTreeMap::new();
    let mut face_buf = Vec::new();
    let mut arm_l = Vec::new();
    let mut arm_r = Vec::new();
    let mut hand_l_buf = Vec::new();
    let mut hand_r_buf = Vec::new();
    let mut leg_l = Vec::new();
    let mut leg_r = Vec::new();
    let mut foot_l = Vec::new();
    let mut foot_r = Vec::new();
    for (lbl, fids) in &sdf_res.node_labels {
        match lbl.as_str() {
            "head" => {
                role_faces
                    .entry("head".into())
                    .or_default()
                    .extend(fids.iter().copied());
                for &fid in fids {
                    if centroid_of(fid)[1] >= head_cy {
                        face_buf.push(fid);
                    }
                }
            }
            "neck" => role_faces
                .entry("neck".into())
                .or_default()
                .extend(fids.iter().copied()),
            "chest" => {
                role_faces
                    .entry("chest".into())
                    .or_default()
                    .extend(fids.iter().copied());
                role_faces
                    .entry("torso".into())
                    .or_default()
                    .extend(fids.iter().copied());
            }
            "waist" => {
                role_faces
                    .entry("torso".into())
                    .or_default()
                    .extend(fids.iter().copied());
            }
            "pelvis" => {
                role_faces
                    .entry("pelvis".into())
                    .or_default()
                    .extend(fids.iter().copied());
                role_faces
                    .entry("torso".into())
                    .or_default()
                    .extend(fids.iter().copied());
            }
            "arm" => {
                for &fid in fids {
                    if centroid_of(fid)[0] >= 0.0 {
                        arm_l.push(fid);
                    } else {
                        arm_r.push(fid);
                    }
                }
            }
            "hand" => {
                for &fid in fids {
                    if centroid_of(fid)[0] >= 0.0 {
                        hand_l_buf.push(fid);
                    } else {
                        hand_r_buf.push(fid);
                    }
                }
            }
            "leg" => {
                for &fid in fids {
                    if centroid_of(fid)[0] >= 0.0 {
                        leg_l.push(fid);
                    } else {
                        leg_r.push(fid);
                    }
                }
            }
            "foot" => {
                for &fid in fids {
                    if centroid_of(fid)[0] >= 0.0 {
                        foot_l.push(fid);
                    } else {
                        foot_r.push(fid);
                    }
                }
            }
            _ => {}
        }
    }
    for (name, buf) in [
        ("face", face_buf),
        ("arm_l", arm_l),
        ("arm_r", arm_r),
        ("hand_l", hand_l_buf),
        ("hand_r", hand_r_buf),
        ("leg_l", leg_l),
        ("leg_r", leg_r),
        ("foot_l", foot_l),
        ("foot_r", foot_r),
    ] {
        if !buf.is_empty() {
            role_faces.entry(name.into()).or_default().extend(buf);
        }
    }

    for v in role_faces.values_mut() {
        v.sort();
        v.dedup();
    }

    // Match auto_rig.rs Biped/HeroBiped chirality (+X = anatomical left `_l`, -X = right `_r`).
    let hand_pos = scale3(lm.hand_grip_r, scale);
    let hand_x = hand_pos[0].abs();
    let hand_l = [hand_x, hand_pos[1], hand_pos[2]];
    let hand_r = [-hand_x, hand_pos[1], hand_pos[2]];
    let sockets = vec![
        CharacterSocket {
            name: "head_crown".into(),
            bone_name: "head".into(),
            position: [0.0, 0.0, final_max_z],
            rotation_quat: identity_q,
        },
        CharacterSocket {
            name: "hand_l_grip".into(),
            bone_name: "hand_l".into(),
            position: hand_l,
            rotation_quat: UPRIGHT_WEAPON_SOCKET_QUAT,
        },
        CharacterSocket {
            name: "hand_r_grip".into(),
            bone_name: "hand_r".into(),
            position: hand_r,
            rotation_quat: UPRIGHT_WEAPON_SOCKET_QUAT,
        },
        CharacterSocket {
            name: "weapon_hand_r".into(),
            bone_name: "hand_r".into(),
            position: hand_r,
            rotation_quat: UPRIGHT_WEAPON_SOCKET_QUAT,
        },
        CharacterSocket {
            name: "back_mount".into(),
            bone_name: "chest".into(),
            position: [0.0, lm.chest_back_y * scale, lm.z_chest * scale],
            rotation_quat: identity_q,
        },
        CharacterSocket {
            name: "chest_center".into(),
            bone_name: "chest".into(),
            position: [0.0, lm.chest_front_y * scale, lm.z_chest * scale],
            rotation_quat: identity_q,
        },
        CharacterSocket {
            name: "waist_belt".into(),
            bone_name: "hips".into(),
            position: [0.0, 0.0, lm.z_waist * scale],
            rotation_quat: identity_q,
        },
    ];

    let symmetry_error = measure_symmetry_error(&sdf_res.mesh);

    Ok(CharacterBaseResult {
        mesh: sdf_res.mesh,
        archetype: options.archetype,
        pose: options.pose,
        height: final_max_z,
        role_faces,
        sockets,
        symmetry_error,
    })
}

#[cfg(test)]
fn mesh_z_bounds(mesh: &PolyMesh) -> (f64, f64) {
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for p in mesh.vertices.values() {
        let z = f64::from(p[2]);
        lo = lo.min(z);
        hi = hi.max(z);
    }
    (lo, hi)
}

// ============================================================================
// 2. Zero-Poke-Through Garment Shell Extraction
// ============================================================================

/// Removes non-manifold pinch/bowtie fans from a selected triangle patch so every vertex
/// has a single connected triangle fan and every boundary vertex has exact degree 2 on the rim.
fn regularize_patch_triangles(mut tris: Vec<[VertexId; 3]>) -> Vec<[VertexId; 3]> {
    for _ in 0..16 {
        if tris.is_empty() {
            break;
        }
        // Build undirected edge -> incident triangle indices using fast sorted edge list
        // and compact vertex indexing.
        let mut edge_entries: Vec<([VertexId; 2], usize)> = Vec::with_capacity(tris.len() * 3);
        let mut vert_entries: Vec<(VertexId, usize)> = Vec::with_capacity(tris.len() * 3);
        for (ti, &t) in tris.iter().enumerate() {
            for k in 0..3 {
                let a = t[k];
                let b = t[(k + 1) % 3];
                edge_entries.push((key([a, b]), ti));
                vert_entries.push((a, ti));
            }
        }
        edge_entries.sort_unstable();
        vert_entries.sort_unstable();

        let mut drop_set: Vec<bool> = vec![false; tris.len()];
        let mut any_dropped = false;

        // Drop any triangle touching a >2-way non-manifold edge and build O(1) edge-span lookup.
        let mut edge_ranges: crate::fast_hash::FastHashMap<[VertexId; 2], (usize, usize)> =
            crate::fast_hash::map_with_capacity(tris.len() * 2);
        let mut ep = 0usize;
        while ep < edge_entries.len() {
            let ek = edge_entries[ep].0;
            let start = ep;
            while ep < edge_entries.len() && edge_entries[ep].0 == ek {
                ep += 1;
            }
            edge_ranges.insert(ek, (start, ep));
            if ep - start > 2 {
                for &(_, ti) in &edge_entries[start + 2..ep] {
                    if !drop_set[ti] {
                        drop_set[ti] = true;
                        any_dropped = true;
                    }
                }
            }
        }

        let lookup_edge_tris = |ek: [VertexId; 2]| -> &[([VertexId; 2], usize)] {
            if let Some(&(lo, hi)) = edge_ranges.get(&ek) {
                &edge_entries[lo..hi]
            } else {
                &[]
            }
        };

        // Check every vertex for disconnected fans (bowtie/pinch vertices).
        let mut vp = 0usize;
        let mut visited: Vec<usize> = Vec::new();
        let mut stack: Vec<usize> = Vec::new();
        let mut components: Vec<Vec<usize>> = Vec::new();
        while vp < vert_entries.len() {
            let v = vert_entries[vp].0;
            let start = vp;
            while vp < vert_entries.len() && vert_entries[vp].0 == v {
                vp += 1;
            }
            if vp - start <= 1 {
                continue;
            }
            visited.clear();
            components.clear();
            for &(_, start_ti) in &vert_entries[start..vp] {
                if visited.contains(&start_ti) {
                    continue;
                }
                visited.push(start_ti);
                let mut comp = vec![start_ti];
                stack.clear();
                stack.push(start_ti);
                while let Some(cur) = stack.pop() {
                    let t = tris[cur];
                    for k in 0..3 {
                        let a = t[k];
                        let b = t[(k + 1) % 3];
                        if a != v && b != v {
                            continue;
                        }
                        for &(_, nb) in lookup_edge_tris(key([a, b])) {
                            if nb != cur && !visited.contains(&nb) {
                                visited.push(nb);
                                comp.push(nb);
                                stack.push(nb);
                            }
                        }
                    }
                }
                components.push(comp);
            }

            if components.len() > 1 {
                // Keep the largest fan component; drop minority pinch fan triangles.
                components.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a[0].cmp(&b[0])));
                for minor in &components[1..] {
                    for &ti in minor {
                        if !drop_set[ti] {
                            drop_set[ti] = true;
                            any_dropped = true;
                        }
                    }
                }
            }
        }

        if !any_dropped {
            break;
        }
        tris = tris
            .into_iter()
            .enumerate()
            .filter_map(|(i, t)| (!drop_set[i]).then_some(t))
            .collect();
    }
    tris
}

fn assemble_garment_polymesh(
    inner_pos: &[[f64; 3]],
    outer_pos: &[[f64; 3]],
    local_tris: &[[usize; 3]],
    boundary_edges: &[(usize, usize)],
) -> Result<PolyMesh, ModelError> {
    let n = inner_pos.len();
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in inner_pos.iter().chain(outer_pos.iter()) {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let span = [
        (hi[0] - lo[0]).max(1e-6),
        (hi[1] - lo[1]).max(1e-6),
        (hi[2] - lo[2]).max(1e-6),
    ];

    let mut mesh = PolyMesh::default();
    let mut outer_vids = Vec::with_capacity(n);
    let mut inner_vids = Vec::with_capacity(n);
    for &p in outer_pos {
        outer_vids.push(add_vertex(
            &mut mesh,
            [p[0] as f32, p[1] as f32, p[2] as f32],
        )?);
    }
    for &p in inner_pos {
        inner_vids.push(add_vertex(
            &mut mesh,
            [p[0] as f32, p[1] as f32, p[2] as f32],
        )?);
    }

    let project_uv = |pa: [f64; 3], pb: [f64; 3], pc: [f64; 3]| -> Vec<[f32; 2]> {
        let normal = cross3(sub3(pb, pa), sub3(pc, pa));
        let ax = normal[0].abs();
        let ay = normal[1].abs();
        let az = normal[2].abs();
        [pa, pb, pc]
            .into_iter()
            .map(|p| {
                let (u, v) = if az >= ax && az >= ay {
                    ((p[0] - lo[0]) / span[0], (p[1] - lo[1]) / span[1])
                } else if ay >= ax {
                    ((p[0] - lo[0]) / span[0], (p[2] - lo[2]) / span[2])
                } else {
                    ((p[1] - lo[1]) / span[1], (p[2] - lo[2]) / span[2])
                };
                [u as f32, v as f32]
            })
            .collect()
    };

    // 1. Outer shell (original outward winding, smooth shaded for sleek plate/fabric highlights).
    for &[a, b, c] in local_tris {
        let uvs = project_uv(outer_pos[a], outer_pos[b], outer_pos[c]);
        let fid = add_face(
            &mut mesh,
            vec![outer_vids[a], outer_vids[b], outer_vids[c]],
            uvs,
            0,
        )?;
        if let Some(f) = mesh.faces.get_mut(&fid) {
            f.shading = FaceShading::Smooth;
        }
    }

    // 2. Inner shell (reversed winding so normals point inward toward body / away from shell solid).
    for &[a, b, c] in local_tris {
        let uvs = project_uv(inner_pos[a], inner_pos[c], inner_pos[b]);
        let fid = add_face(
            &mut mesh,
            vec![inner_vids[a], inner_vids[c], inner_vids[b]],
            uvs,
            0,
        )?;
        if let Some(f) = mesh.faces.get_mut(&fid) {
            f.shading = FaceShading::Smooth;
        }
    }

    // 3. Outward-wound boundary rim quads along every boundary half-edge (u -> v), kept Flat
    //    so armor plate borders preserve a crisp forged rim.
    for &(u, v) in boundary_edges {
        let uv1 = project_uv(outer_pos[v], outer_pos[u], inner_pos[u]);
        add_face(
            &mut mesh,
            vec![outer_vids[v], outer_vids[u], inner_vids[u]],
            uv1,
            0,
        )?;
        let uv2 = project_uv(outer_pos[v], inner_pos[u], inner_pos[v]);
        add_face(
            &mut mesh,
            vec![outer_vids[v], inner_vids[u], inner_vids[v]],
            uv2,
            0,
        )?;
    }

    rebuild_edges(&mut mesh)?;
    Ok(mesh)
}

struct BodySurfaceContext<'a> {
    index: &'a spatial::SpatialIndex,
    tri: &'a Triangulation,
    vert_normals: &'a [[f64; 3]],
    tri_normals: &'a [[f64; 3]],
}

/// Ensures every inner and outer garment vertex has strictly nonnegative outward clearance
/// from `body` (zero poke-through under `character_skin::audit_character`).
fn enforce_zero_poke_through(
    body_ctx: &BodySurfaceContext<'_>,
    inner_pos: &mut [[f64; 3]],
    outer_pos: &mut [[f64; 3]],
    min_clearance: f64,
    thickness: f64,
) -> Result<(), ModelError> {
    let process_slice =
        |inner: &mut [[f64; 3]], outer: &mut [[f64; 3]]| -> Result<(), ModelError> {
            for (in_p, out_p) in inner.iter_mut().zip(outer.iter_mut()) {
                let Some(hit) = body_ctx.index.nearest(*in_p)? else {
                    continue;
                };
                let tri = body_ctx.tri.mesh.triangles[hit.triangle];
                let delta = sub3(*in_p, hit.point);
                // Compute outward pseudo-normal at the nearest point.
                let tri_n = body_ctx.tri_normals[hit.triangle];
                let avg_vn = unit3(
                    add3(
                        add3(
                            body_ctx.vert_normals[tri[0] as usize],
                            body_ctx.vert_normals[tri[1] as usize],
                        ),
                        body_ctx.vert_normals[tri[2] as usize],
                    ),
                    tri_n,
                );
                let pseudo_n = if dot3(tri_n, avg_vn) >= 0.0 {
                    tri_n
                } else {
                    avg_vn
                };

                let signed = dot3(delta, pseudo_n);
                if signed < min_clearance {
                    let push = (min_clearance - signed) + 1e-3;
                    let dir = unit3(pseudo_n, [0.0, 1.0, 0.0]);
                    *in_p = add3(*in_p, scale3(dir, push));
                    // Keep outer wall strictly outside inner wall by at least thickness.
                    let io = sub3(*out_p, *in_p);
                    if dot3(io, dir) < thickness {
                        *out_p = add3(*in_p, scale3(dir, thickness));
                    }
                }
            }
            Ok(())
        };

    let workers = if inner_pos.len() >= 128 {
        std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(inner_pos.len().div_ceil(64))
            .min(if inner_pos.len() < 2048 { 4 } else { 8 })
    } else {
        1
    };

    if workers <= 1 {
        return process_slice(inner_pos, outer_pos);
    }

    let chunk_size = inner_pos.len().div_ceil(workers);
    std::thread::scope(|scope| {
        let mut pairs = inner_pos
            .chunks_mut(chunk_size)
            .zip(outer_pos.chunks_mut(chunk_size));
        if let Some((first_in, first_out)) = pairs.next() {
            let handles: Vec<_> = pairs
                .map(|(in_c, out_c)| scope.spawn(move || process_slice(in_c, out_c)))
                .collect();
            let first_res = process_slice(first_in, first_out);
            let mut err = first_res.err();
            for h in handles {
                if let Err(e) = h.join().expect("enforce_zero_poke_through worker panicked")
                    && err.is_none()
                {
                    err = Some(e);
                }
            }
            if let Some(e) = err {
                return Err(e);
            }
        }
        Ok(())
    })
}

/// Extracts a watertight, double-walled garment shell offset strictly outward from a selected
/// face patch on `body` with guaranteed clearance (`ease`), wall `thickness`, and optional
/// `hem_flare`.
pub fn extract_garment_shell(
    body: &PolyMesh,
    faces: &[FaceId],
    options: &GarmentShellOptions,
) -> Result<GarmentShellResult, ModelError> {
    if faces.is_empty() {
        return Err(invalid("extract_garment_shell requires at least one face"));
    }
    if !options.ease.is_finite() || options.ease <= 0.0 {
        return Err(invalid("garment ease must be finite and > 0"));
    }
    if !options.thickness.is_finite() || options.thickness <= 0.0 {
        return Err(invalid("garment thickness must be finite and > 0"));
    }
    if !options.hem_flare.is_finite() || options.hem_flare < 0.0 {
        return Err(invalid("garment hem_flare must be finite and >= 0"));
    }
    if options.smooth_iterations > 4 {
        return Err(invalid("garment smooth_iterations must be in 0..=4"));
    }

    // Deduplicate and verify all faces exist in body.
    let mut unique_faces: Vec<FaceId> = Vec::with_capacity(faces.len());
    let mut seen_faces: crate::fast_hash::FastHashSet<FaceId> =
        crate::fast_hash::set_with_capacity(faces.len());
    for &fid in faces {
        if !body.faces.contains_key(&fid) {
            return Err(invalid(format!(
                "extract_garment_shell unknown face id {}",
                fid.0
            )));
        }
        if seen_faces.insert(fid) {
            unique_faces.push(fid);
        }
    }
    let source_face_count = unique_faces.len();

    // Triangulate full body and build spatial index in parallel ONCE outside the retry loop.
    let (body_index, body_tri) = std::thread::scope(|scope| {
        let tri_handle = scope.spawn(|| triangulate(body));
        let idx_res = spatial::SpatialIndex::new(body);
        let tri_res = tri_handle
            .join()
            .expect("extract_garment_shell body triangulate worker panicked");
        Ok::<_, ModelError>((idx_res?, tri_res?))
    })?;

    // Build fast face -> triangle-range lookup on body_tri (triangles are grouped per FaceId).
    let mut face_tri_ranges: crate::fast_hash::FastHashMap<FaceId, (usize, usize)> =
        crate::fast_hash::map_with_capacity(body.faces.len());
    {
        let mut ti = 0usize;
        let tf = &body_tri.triangle_faces;
        while ti < tf.len() {
            let fid = tf[ti];
            let start = ti;
            while ti < tf.len() && tf[ti] == fid {
                ti += 1;
            }
            face_tri_ranges.insert(fid, (start, ti));
        }
    }

    // Extract selected face patch triangles in exact caller face order.
    let mut raw_tris: Vec<[VertexId; 3]> = Vec::with_capacity(unique_faces.len());
    for &fid in &unique_faces {
        if let Some(&(start, end)) = face_tri_ranges.get(&fid) {
            for t in &body_tri.mesh.triangles[start..end] {
                raw_tris.push([
                    body_tri.vertex_ids[t[0] as usize],
                    body_tri.vertex_ids[t[1] as usize],
                    body_tri.vertex_ids[t[2] as usize],
                ]);
            }
        } else {
            let face = &body.faces[&fid];
            for t in face_triangles(body, face)? {
                raw_tris.push([
                    face.vertices[t[0]],
                    face.vertices[t[1]],
                    face.vertices[t[2]],
                ]);
            }
        }
    }
    if raw_tris.is_empty() {
        return Err(invalid("selected garment faces produced no triangles"));
    }

    // Regularize non-manifold pinch/bowtie vertices on the selected patch.
    let clean_tris = regularize_patch_triangles(raw_tris);
    if clean_tris.is_empty() {
        return Err(invalid(
            "selected garment patch could not be regularized into a manifold surface",
        ));
    }

    // Index patch vertices deterministically in ascending VertexId order.
    let mut patch_vids: Vec<VertexId> = Vec::with_capacity(clean_tris.len() * 3);
    for &t in &clean_tris {
        patch_vids.extend_from_slice(&t);
    }
    patch_vids.sort_unstable();
    patch_vids.dedup();
    let v_count = patch_vids.len();
    let mut patch_vid_to_local: crate::fast_hash::FastHashMap<VertexId, usize> =
        crate::fast_hash::map_with_capacity(v_count);
    for (local_idx, &vid) in patch_vids.iter().enumerate() {
        patch_vid_to_local.insert(vid, local_idx);
    }
    let local_tris: Vec<[usize; 3]> = clean_tris
        .iter()
        .map(|t| {
            [
                patch_vid_to_local[&t[0]],
                patch_vid_to_local[&t[1]],
                patch_vid_to_local[&t[2]],
            ]
        })
        .collect();

    // Extract directed boundary half-edges (appearing in exactly 1 patch triangle).
    let mut edge_counts: crate::fast_hash::FastHashMap<(usize, usize), u32> =
        crate::fast_hash::map_with_capacity(local_tris.len() * 2);
    let mut directed_edges: Vec<(usize, usize)> = Vec::with_capacity(local_tris.len() * 3);
    for &[a, b, c] in &local_tris {
        for (u, v) in [(a, b), (b, c), (c, a)] {
            *edge_counts.entry((u.min(v), u.max(v))).or_insert(0) += 1;
            directed_edges.push((u, v));
        }
    }
    let boundary_edges: Vec<(usize, usize)> = directed_edges
        .into_iter()
        .filter(|&(u, v)| edge_counts.get(&(u.min(v), u.max(v))) == Some(&1))
        .collect();

    // Compute smooth outward normals & triangle normals ONCE from body_tri.
    let n_body_verts = body_tri.mesh.positions.len();
    let mut body_center = [0.0_f64; 3];
    for p in &body_tri.mesh.positions {
        body_center[0] += f64::from(p[0]);
        body_center[1] += f64::from(p[1]);
        body_center[2] += f64::from(p[2]);
    }
    if n_body_verts > 0 {
        body_center = scale3(body_center, 1.0 / n_body_verts as f64);
    }

    let mut body_tri_normals: Vec<[f64; 3]> = Vec::with_capacity(body_tri.mesh.triangles.len());
    let mut body_vert_normals_vec = vec![[0.0_f64; 3]; n_body_verts];
    let mut full_vert_normals_diff: Option<Vec<[f64; 3]>> = None;
    for tri in &body_tri.mesh.triangles {
        let p = tri.map(|idx| body_tri.mesh.positions[idx as usize].map(f64::from));
        let e01 = sub3(p[1], p[0]);
        let e02 = sub3(p[2], p[0]);
        let e12 = sub3(p[2], p[1]);
        let n = cross3(e01, e02);
        let n_len = norm3(n);
        let tn = if n_len.is_finite() && n_len > 1e-12 {
            scale3(n, 1.0 / n_len)
        } else {
            [0.0, 0.0, 1.0]
        };
        body_tri_normals.push(tn);
        let l01 = norm3(e01);
        let l02 = norm3(e02);
        let l12 = norm3(e12);
        let angle = |d: f64, la: f64, lb: f64| -> f64 {
            if la <= 1e-18 || lb <= 1e-18 {
                0.0
            } else {
                (d / (la * lb)).clamp(-1.0, 1.0).acos()
            }
        };
        let angles = [
            angle(dot3(e01, e02), l01, l02),
            angle(dot3(e12, scale3(e01, -1.0)), l12, l01),
            angle(dot3(scale3(e02, -1.0), scale3(e12, -1.0)), l02, l12),
        ];
        if let Some(full_acc) = full_vert_normals_diff.as_mut() {
            for (k, &vi) in tri.iter().enumerate() {
                let dst = &mut body_vert_normals_vec[vi as usize];
                dst[0] += angles[k] * tn[0];
                dst[1] += angles[k] * tn[1];
                dst[2] += angles[k] * tn[2];
            }
            if n_len > 1e-18 {
                let un = if n_len > 1e-12 {
                    tn
                } else {
                    scale3(n, 1.0 / n_len)
                };
                for (k, &vi) in tri.iter().enumerate() {
                    let dst = &mut full_acc[vi as usize];
                    dst[0] += angles[k] * un[0];
                    dst[1] += angles[k] * un[1];
                    dst[2] += angles[k] * un[2];
                }
            }
        } else if n_len.is_finite() && n_len > 1e-12 {
            for (k, &vi) in tri.iter().enumerate() {
                let dst = &mut body_vert_normals_vec[vi as usize];
                dst[0] += angles[k] * tn[0];
                dst[1] += angles[k] * tn[1];
                dst[2] += angles[k] * tn[2];
            }
        } else {
            let mut full_acc = body_vert_normals_vec.clone();
            for (k, &vi) in tri.iter().enumerate() {
                let dst = &mut body_vert_normals_vec[vi as usize];
                dst[0] += angles[k] * tn[0];
                dst[1] += angles[k] * tn[1];
                dst[2] += angles[k] * tn[2];
            }
            if n_len > 1e-18 {
                let un = scale3(n, 1.0 / n_len);
                for (k, &vi) in tri.iter().enumerate() {
                    let dst = &mut full_acc[vi as usize];
                    dst[0] += angles[k] * un[0];
                    dst[1] += angles[k] * un[1];
                    dst[2] += angles[k] * un[2];
                }
            }
            full_vert_normals_diff = Some(full_acc);
        }
    }
    let mut full_vert_normals =
        full_vert_normals_diff.unwrap_or_else(|| body_vert_normals_vec.clone());
    for (vi, (vn, fn_out)) in body_vert_normals_vec
        .iter_mut()
        .zip(full_vert_normals.iter_mut())
        .enumerate()
    {
        *vn = unit3(*vn, [0.0, 0.0, 1.0]);
        let fallback = unit3(
            sub3(body_tri.mesh.positions[vi].map(f64::from), body_center),
            [0.0, 1.0, 0.0],
        );
        *fn_out = unit3(*fn_out, fallback);
    }

    let body_vert_lookup = crate::fast_hash::VertexLookup::from_vertices(&body.vertices);
    let mut base_pos: Vec<[f64; 3]> = Vec::with_capacity(v_count);
    let mut base_normals: Vec<[f64; 3]> = Vec::with_capacity(v_count);
    for &vid in &patch_vids {
        let bi = body_vert_lookup.get(vid).map_or_else(
            || body_tri.vertex_ids.binary_search(&vid).unwrap(),
            |i| i as usize,
        );
        base_pos.push(body_tri.mesh.positions[bi].map(f64::from));
        base_normals.push(full_vert_normals[bi]);
    }

    // Build patch vertex adjacency for normal smoothing.
    let mut neighbors: Vec<Vec<usize>> = (0..v_count).map(|_| Vec::with_capacity(8)).collect();
    for &[a, b, c] in &local_tris {
        neighbors[a].push(b);
        neighbors[a].push(c);
        neighbors[b].push(a);
        neighbors[b].push(c);
        neighbors[c].push(a);
        neighbors[c].push(b);
    }
    for nb in &mut neighbors {
        nb.sort_unstable();
        nb.dedup();
    }

    // Patch Z-bounds and XY centerline for hem flare.
    let mut patch_min_z = f64::INFINITY;
    let mut patch_max_z = f64::NEG_INFINITY;
    let mut patch_cx = 0.0_f64;
    let mut patch_cy = 0.0_f64;
    for &p in &base_pos {
        patch_min_z = patch_min_z.min(p[2]);
        patch_max_z = patch_max_z.max(p[2]);
        patch_cx += p[0];
        patch_cy += p[1];
    }
    patch_cx /= v_count as f64;
    patch_cy /= v_count as f64;
    let patch_z_span = (patch_max_z - patch_min_z).max(1e-6);

    let smooth_normals = |src: &[[f64; 3]], iters: usize| -> Vec<[f64; 3]> {
        let mut cur = src.to_vec();
        let mut next = vec![[0.0_f64; 3]; cur.len()];
        for _ in 0..iters {
            for i in 0..cur.len() {
                let nb = &neighbors[i];
                if nb.is_empty() {
                    next[i] = cur[i];
                    continue;
                }
                let mut sum = scale3(cur[i], 2.0);
                for &j in nb {
                    sum = add3(sum, cur[j]);
                }
                next[i] = unit3(sum, cur[i]);
            }
            std::mem::swap(&mut cur, &mut next);
        }
        cur
    };

    // Track boundary vertices and rim-loop neighbors for volume-preserving interior fairing
    // plus gentle curve fairing along armor plate rims.
    let mut is_boundary = vec![false; v_count];
    let mut boundary_neighbors: Vec<Vec<usize>> = vec![Vec::new(); v_count];
    for &(u, v) in &boundary_edges {
        is_boundary[u] = true;
        is_boundary[v] = true;
        boundary_neighbors[u].push(v);
        boundary_neighbors[v].push(u);
    }
    for bn in &mut boundary_neighbors {
        bn.sort_unstable();
        bn.dedup();
    }

    let compute_sheet_normals =
        |pts: &[[f64; 3]], ref_normals: &[[f64; 3]], iters: usize| -> Vec<[f64; 3]> {
            let mut acc = vec![[0.0_f64; 3]; v_count];
            for &[a, b, c] in &local_tris {
                let fn_vec = cross3(sub3(pts[b], pts[a]), sub3(pts[c], pts[a]));
                acc[a] = add3(acc[a], fn_vec);
                acc[b] = add3(acc[b], fn_vec);
                acc[c] = add3(acc[c], fn_vec);
            }
            let mut raw: Vec<[f64; 3]> = acc
                .into_iter()
                .zip(ref_normals)
                .map(|(n, &rn)| {
                    let u = unit3(n, rn);
                    if dot3(u, rn) < 0.15 {
                        unit3(add3(u, scale3(rn, 2.0)), rn)
                    } else {
                        u
                    }
                })
                .collect();
            let mut next = vec![[0.0_f64; 3]; v_count];
            for _ in 0..iters {
                for i in 0..v_count {
                    let nb = &neighbors[i];
                    if nb.is_empty() {
                        next[i] = raw[i];
                        continue;
                    }
                    let mut sum = scale3(raw[i], 2.0);
                    for &j in nb {
                        sum = add3(sum, raw[j]);
                    }
                    next[i] = unit3(sum, raw[i]);
                }
                std::mem::swap(&mut raw, &mut next);
            }
            raw
        };

    // Helper to build inner/outer positions for a given normal smoothing count, Taubin fairing
    // pass count, and thickness scale.
    let build_candidate = |normal_iters: usize,
                           taubin_iters: usize,
                           thick_scale: f64|
     -> Result<PolyMesh, ModelError> {
        let init_normals = smooth_normals(&base_normals, normal_iters);
        let eff_thick = options.thickness * thick_scale;
        let mut inner_pos = Vec::with_capacity(v_count);

        for i in 0..v_count {
            let p = base_pos[i];
            let n = init_normals[i];
            let mut flare_vec = [0.0_f64; 3];
            if options.hem_flare > 0.0 {
                let z_frac = ((p[2] - patch_min_z) / (0.35 * patch_z_span)).clamp(0.0, 1.0);
                let w = (1.0 - z_frac) * (1.0 - z_frac);
                let radial = unit3([p[0] - patch_cx, p[1] - patch_cy, 0.0], [n[0], n[1], 0.0]);
                flare_vec = scale3(radial, options.hem_flare * w);
            }
            inner_pos.push(add3(add3(p, scale3(n, options.ease)), flare_vec));
        }

        // Volume-preserving Taubin fairing on interior vertices (`lambda = 0.45, mu = -0.48`)
        // plus gentle 1D curve fairing along rim loops so armor shells read as sleek contoured
        // plates rather than copying marching-tetrahedra ripples from the body mesh.
        if taubin_iters > 0 {
            let mut scratch_in = inner_pos.clone();
            const INT_LAMBDA: f64 = 0.45;
            const INT_MU: f64 = -0.48;
            const RIM_LAMBDA: f64 = 0.32;
            const RIM_MU: f64 = -0.34;
            for _ in 0..taubin_iters {
                for &(int_f, rim_f) in &[(INT_LAMBDA, RIM_LAMBDA), (INT_MU, RIM_MU)] {
                    for i in 0..v_count {
                        if !is_boundary[i] {
                            let nb = &neighbors[i];
                            if nb.is_empty() {
                                scratch_in[i] = inner_pos[i];
                                continue;
                            }
                            let inv = 1.0 / nb.len() as f64;
                            let mut avg = [0.0_f64; 3];
                            for &j in nb {
                                avg = add3(avg, inner_pos[j]);
                            }
                            avg = scale3(avg, inv);
                            let p = inner_pos[i];
                            scratch_in[i] = add3(p, scale3(sub3(avg, p), int_f));
                        } else if boundary_neighbors[i].len() == 2 {
                            let u = boundary_neighbors[i][0];
                            let v = boundary_neighbors[i][1];
                            let avg = scale3(add3(inner_pos[u], inner_pos[v]), 0.5);
                            let p = inner_pos[i];
                            scratch_in[i] = add3(p, scale3(sub3(avg, p), rim_f));
                        } else {
                            scratch_in[i] = inner_pos[i];
                        }
                    }
                    std::mem::swap(&mut inner_pos, &mut scratch_in);
                }
            }
        }

        let normals = if taubin_iters > 0 {
            compute_sheet_normals(&inner_pos, &init_normals, normal_iters.max(1))
        } else {
            init_normals
        };

        let mut outer_pos: Vec<[f64; 3]> = inner_pos
            .iter()
            .zip(&normals)
            .map(|(&pi, &n)| add3(pi, scale3(n, eff_thick)))
            .collect();

        let body_ctx = BodySurfaceContext {
            index: &body_index,
            tri: &body_tri,
            vert_normals: &body_vert_normals_vec,
            tri_normals: &body_tri_normals,
        };
        enforce_zero_poke_through(
            &body_ctx,
            &mut inner_pos,
            &mut outer_pos,
            (options.ease * 0.25).max(5e-4),
            eff_thick,
        )?;

        // Keep outer wall cleanly aligned along smooth normals so boundary rim quads stay untwisted.
        for i in 0..v_count {
            let diff = sub3(outer_pos[i], inner_pos[i]);
            if dot3(diff, normals[i]) < eff_thick * 0.99 {
                outer_pos[i] = add3(inner_pos[i], scale3(normals[i], eff_thick));
            }
        }

        let mesh = assemble_garment_polymesh(&inner_pos, &outer_pos, &local_tris, &boundary_edges)?;
        validate(&mesh)?;
        Ok(mesh)
    };

    // Primary attempt applies sleek volume-preserving Taubin fairing; escalate smoothing or
    // gently taper thickness if concave creases cause an offset self-intersection.
    let base_taubin = (options.smooth_iterations + 2).clamp(3, 6);
    let attempts = [
        (options.smooth_iterations.max(2), base_taubin, 1.0_f64),
        (options.smooth_iterations.max(2), 2, 1.0),
        (4, 4, 1.0),
        (6, 5, 1.0),
        (options.smooth_iterations, 0usize, 1.0),
        (6, 3, 0.85),
        (6, 4, 0.65),
        (8, 5, 0.45),
        (8, 6, 0.30),
    ];

    let mut last_err = None;
    let mut final_mesh = None;
    for (n_iters, p_iters, t_scale) in attempts {
        match build_candidate(n_iters, p_iters, t_scale) {
            Ok(m) => {
                final_mesh = Some(m);
                break;
            }
            Err(e) => {
                last_err = Some(e);
            }
        }
    }

    let mesh = match final_mesh {
        Some(m) => m,
        None => {
            return Err(last_err.unwrap_or_else(|| {
                invalid("extract_garment_shell failed to produce a valid non-intersecting shell")
            }));
        }
    };

    let vertex_count = mesh.vertices.len();
    let triangle_count = mesh.faces.len();

    Ok(GarmentShellResult {
        mesh,
        source_face_count,
        vertex_count,
        triangle_count,
        ease: options.ease,
        thickness: options.thickness,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::character_skin::{
        AutoSkinOptions, CharacterAuditOptions, RigPreset, WeightTransferOptions, audit_character,
        auto_bind, preset_bones, transfer_skin_weights,
    };

    fn min_mesh_edge_len(mesh: &PolyMesh) -> f64 {
        let mut best = f64::INFINITY;
        for f in mesh.faces.values() {
            for k in 0..f.vertices.len() {
                let a = mesh.vertices[&f.vertices[k]].map(f64::from);
                let b = mesh.vertices[&f.vertices[(k + 1) % f.vertices.len()]].map(f64::from);
                best = best.min(norm3(sub3(a, b)));
            }
        }
        best
    }

    fn count_connected_components(mesh: &PolyMesh) -> usize {
        let mut adj: BTreeMap<VertexId, Vec<VertexId>> = BTreeMap::new();
        for f in mesh.faces.values() {
            for k in 0..f.vertices.len() {
                let a = f.vertices[k];
                let b = f.vertices[(k + 1) % f.vertices.len()];
                adj.entry(a).or_default().push(b);
                adj.entry(b).or_default().push(a);
            }
        }
        let mut seen: BTreeSet<VertexId> = BTreeSet::new();
        let mut comps = 0usize;
        for &v in mesh.vertices.keys() {
            if !seen.insert(v) {
                continue;
            }
            comps += 1;
            let mut stack = vec![v];
            while let Some(cur) = stack.pop() {
                if let Some(nbs) = adj.get(&cur) {
                    for &nb in nbs {
                        if seen.insert(nb) {
                            stack.push(nb);
                        }
                    }
                }
            }
        }
        comps
    }

    #[test]
    fn all_five_archetypes_in_apose_and_tpose_validate_rig_and_audit_cleanly() {
        let archetypes = [
            CharacterArchetype::Heroic,
            CharacterArchetype::Stylized,
            CharacterArchetype::Athletic,
            CharacterArchetype::Stout,
            CharacterArchetype::Quadruped,
        ];
        let poses = [CharacterPose::APose, CharacterPose::TPose];

        for archetype in archetypes {
            for pose in poses {
                let mut opts = CharacterBaseOptions::for_archetype(archetype);
                opts.pose = pose;
                let res = build_character_base(&opts).unwrap_or_else(|e| {
                    panic!("build_character_base failed for {archetype:?}/{pose:?}: {e}")
                });

                validate(&res.mesh)
                    .unwrap_or_else(|e| panic!("validate failed for {archetype:?}/{pose:?}: {e}"));

                assert_eq!(
                    count_connected_components(&res.mesh),
                    1,
                    "{archetype:?}/{pose:?} should be a single connected component"
                );

                // Check grounding and height.
                let (min_z, max_z) = mesh_z_bounds(&res.mesh);
                assert!(
                    min_z.abs() < 1e-4,
                    "{archetype:?}/{pose:?} expected min_z==0, got {min_z}"
                );
                assert!(
                    (max_z - opts.height).abs() < 1e-3,
                    "{archetype:?}/{pose:?} expected height {}, got {max_z}",
                    opts.height
                );
                assert!(
                    res.symmetry_error < 1e-3,
                    "{archetype:?}/{pose:?} symmetry_error too high: {}",
                    res.symmetry_error
                );
                assert!(
                    !res.sockets.is_empty(),
                    "{archetype:?}/{pose:?} must emit anatomical sockets"
                );

                // Verify semantic anatomical roles are non-empty.
                let expected_roles: &[&str] = if archetype == CharacterArchetype::Quadruped {
                    &[
                        "head", "face", "neck", "torso", "leg_fl", "leg_fr", "leg_bl", "leg_br",
                        "tail",
                    ]
                } else {
                    &[
                        "head", "face", "neck", "chest", "torso", "pelvis", "arm_l", "arm_r",
                        "hand_l", "hand_r", "leg_l", "leg_r", "foot_l", "foot_r",
                    ]
                };
                for &role in expected_roles {
                    assert!(
                        res.role_faces.get(role).is_some_and(|fs| !fs.is_empty()),
                        "{archetype:?}/{pose:?} missing non-empty role '{role}'"
                    );
                }

                // Auto-rig + audit_character.
                let rig_preset = if archetype == CharacterArchetype::Quadruped {
                    RigPreset::SpineChain
                } else {
                    RigPreset::Biped
                };
                let chain_len = (archetype == CharacterArchetype::Quadruped).then_some(6);
                let bones = preset_bones(&res.mesh, rig_preset, chain_len)
                    .expect("preset_bones should succeed");
                let rig = auto_bind(&res.mesh, 1, bones, &AutoSkinOptions::default())
                    .expect("auto_bind should succeed");

                let audit = audit_character(
                    &res.mesh,
                    Some(&rig.definition),
                    None,
                    &CharacterAuditOptions::default(),
                )
                .expect("audit_character should succeed");

                assert!(
                    audit.watertight,
                    "{archetype:?}/{pose:?} audit must be watertight"
                );
                assert!(
                    audit.is_grounded,
                    "{archetype:?}/{pose:?} audit must be grounded"
                );
                assert!(
                    audit.animation_ready,
                    "{archetype:?}/{pose:?} audit must be animation_ready (min_edge={:.5}); warnings: {:?}",
                    min_mesh_edge_len(&res.mesh),
                    audit.warnings
                );
            }
        }
    }

    #[test]
    fn extract_garment_shell_tunic_has_zero_poke_through_and_transfers_skin_weights() {
        let body_res = build_character_base(&CharacterBaseOptions::default())
            .expect("heroic base build should succeed");

        let bones =
            preset_bones(&body_res.mesh, RigPreset::Biped, None).expect("biped preset bones");
        let body_rig = auto_bind(&body_res.mesh, 1, bones, &AutoSkinOptions::default())
            .expect("body auto_bind");

        let mut tunic_faces: Vec<FaceId> = Vec::new();
        tunic_faces.extend_from_slice(&body_res.role_faces["torso"]);
        tunic_faces.extend_from_slice(&body_res.role_faces["pelvis"]);

        let garment = extract_garment_shell(
            &body_res.mesh,
            &tunic_faces,
            &GarmentShellOptions {
                ease: 0.016,
                thickness: 0.008,
                hem_flare: 0.012,
                smooth_iterations: 1,
            },
        )
        .expect("extract_garment_shell should succeed");

        validate(&garment.mesh).expect("garment shell must pass strict validate");
        assert!(garment.source_face_count > 50);
        assert!(garment.triangle_count > 100);

        // Verify garment is closed manifold.
        let edge_counts = counts(&garment.mesh).expect("garment edge counts");
        assert!(
            edge_counts.values().all(|&c| c == 2),
            "garment shell must be closed 2-manifold"
        );

        // Transfer skin weights from body to thin tunic garment and validate skin binding.
        let (garment_skin, transfer_report) = transfer_skin_weights(
            &body_res.mesh,
            &body_rig.definition,
            &garment.mesh,
            1,
            &WeightTransferOptions::default(),
        )
        .expect("transfer_skin_weights should succeed");
        assert_eq!(garment_skin.weights.len(), garment.mesh.vertices.len());
        assert!(transfer_report.max_surface_distance > 0.0);
        crate::character_skin::validate(&garment.mesh, 1, &garment_skin)
            .expect("transferred tunic skin must validate");

        // Audit thin tunic against body: watertight=true, ZERO poke-through vertices!
        let audit = audit_character(
            &garment.mesh,
            None,
            Some(&body_res.mesh),
            &CharacterAuditOptions {
                // Garment floats at waist/torso height, not Z=0.
                ground_tolerance: 2.0,
                ..CharacterAuditOptions::default()
            },
        )
        .expect("garment audit_character should succeed");

        assert!(audit.watertight, "garment must be watertight");
        assert_eq!(
            audit.garment_poke_through_vertices,
            Some(0),
            "expected 0 poke-through vertices, got {:?}",
            audit.garment_poke_through_vertices
        );

        // Verify transferred skin weights are cleanly normalized and span torso/spine bones.
        let mut influenced_bones: BTreeSet<u32> = BTreeSet::new();
        for w in &garment_skin.weights {
            let sum: f64 = w.iter().map(|inf| f64::from(inf.weight)).sum();
            assert!((sum - 1.0).abs() < 1e-4, "garment weights must sum to 1.0");
            for inf in w {
                influenced_bones.insert(inf.bone);
            }
        }
        assert!(
            influenced_bones.len() >= 2,
            "tunic skin should span multiple torso/pelvis bones"
        );

        // Also verify a flared waist/pelvis skirt shell validates with 0 poke-through.
        let skirt = extract_garment_shell(
            &body_res.mesh,
            &body_res.role_faces["pelvis"],
            &GarmentShellOptions {
                ease: 0.015,
                thickness: 0.008,
                hem_flare: 0.022,
                smooth_iterations: 2,
            },
        )
        .expect("flared skirt shell should succeed");
        validate(&skirt.mesh).expect("skirt shell must pass strict validate");

        let (skirt_skin, _) = transfer_skin_weights(
            &body_res.mesh,
            &body_rig.definition,
            &skirt.mesh,
            1,
            &WeightTransferOptions::default(),
        )
        .expect("skirt transfer_skin_weights should succeed");
        crate::character_skin::validate(&skirt.mesh, 1, &skirt_skin)
            .expect("transferred skirt skin must validate");

        let skirt_audit = audit_character(
            &skirt.mesh,
            None,
            Some(&body_res.mesh),
            &CharacterAuditOptions {
                ground_tolerance: 2.0,
                ..CharacterAuditOptions::default()
            },
        )
        .expect("skirt audit_character should succeed");
        assert!(skirt_audit.watertight, "skirt must be watertight");
        assert_eq!(
            skirt_audit.garment_poke_through_vertices,
            Some(0),
            "expected 0 skirt poke-through vertices, got {:?}",
            skirt_audit.garment_poke_through_vertices
        );
    }

    fn quat_rotate_vec3(q: [f32; 4], v: [f64; 3]) -> [f64; 3] {
        let qv = [f64::from(q[0]), f64::from(q[1]), f64::from(q[2])];
        let qw = f64::from(q[3]);
        let t = scale3(cross3(qv, v), 2.0);
        add3(add3(v, scale3(t, qw)), cross3(qv, t))
    }

    fn mean_adjacent_dihedral_deg(mesh: &PolyMesh) -> f64 {
        let mut edge_normals: BTreeMap<(VertexId, VertexId), Vec<[f64; 3]>> = BTreeMap::new();
        for f in mesh.faces.values() {
            if f.vertices.len() < 3 {
                continue;
            }
            let pa = mesh.vertices[&f.vertices[0]].map(f64::from);
            let pb = mesh.vertices[&f.vertices[1]].map(f64::from);
            let pc = mesh.vertices[&f.vertices[2]].map(f64::from);
            let n = unit3(cross3(sub3(pb, pa), sub3(pc, pa)), [0.0, 0.0, 1.0]);
            for k in 0..f.vertices.len() {
                let u = f.vertices[k];
                let v = f.vertices[(k + 1) % f.vertices.len()];
                let key = if u < v { (u, v) } else { (v, u) };
                edge_normals.entry(key).or_default().push(n);
            }
        }
        let mut sum_deg = 0.0_f64;
        let mut count = 0usize;
        for ns in edge_normals.values() {
            if ns.len() == 2 {
                let c = dot3(ns[0], ns[1]).clamp(-1.0, 1.0);
                sum_deg += c.acos().to_degrees();
                count += 1;
            }
        }
        if count == 0 {
            0.0
        } else {
            sum_deg / count as f64
        }
    }

    #[test]
    fn smooth_character_base_garment_fairing_and_upright_weapon_sockets() {
        let res = build_character_base(&CharacterBaseOptions {
            archetype: CharacterArchetype::Heroic,
            pose: CharacterPose::APose,
            height: 1.82,
            resolution: 30,
            ..CharacterBaseOptions::default()
        })
        .expect("heroic base build should succeed");

        validate(&res.mesh).expect("smoothed hero base must validate");
        assert!(
            res.mesh
                .faces
                .values()
                .all(|f| f.shading == FaceShading::Smooth),
            "every character base face must be smooth-shaded"
        );
        let mean_dihedral = mean_adjacent_dihedral_deg(&res.mesh);
        // Compare against raw unsmoothed marching-tetrahedra extraction on the exact same SDF.
        let (raw_nodes, _) = build_biped_nodes(
            &CharacterBaseOptions {
                archetype: CharacterArchetype::Heroic,
                pose: CharacterPose::APose,
                height: 1.82,
                resolution: 30,
                ..CharacterBaseOptions::default()
            },
            30,
        );
        let (raw_sdf, _, _) = build_sdf_blend_mesh_with_target_height(
            &raw_nodes,
            &SdfBlendOptions {
                resolution: 30,
                padding: (0.025 * 1.82_f64).max(0.02),
                smooth_iterations: 0,
                project_to_surface: false,
                ground_z: true,
            },
            Some(1.82),
        )
        .expect("raw SDF build should succeed");
        let raw_dihedral = mean_adjacent_dihedral_deg(&raw_sdf.mesh);
        eprintln!(
            "[smooth_char_diag] raw_dihedral={raw_dihedral:.2} deg -> smooth_dihedral={mean_dihedral:.2} deg (min_edge={:.5})",
            min_mesh_edge_len(&res.mesh)
        );
        assert!(
            mean_dihedral < raw_dihedral && mean_dihedral < 20.0,
            "smoothed character base must be smoother than raw MT and < 20 deg ({raw_dihedral:.2} deg -> {mean_dihedral:.2} deg)"
        );

        // Verify both `hand_r_grip` and `weapon_hand_r` sockets exist, bind to `hand_r`, and
        // orient a vertical polearm (`+Z` shaft, `+X` blade edge) strictly upright & facing `+Y`.
        for sock_name in ["hand_r_grip", "weapon_hand_r"] {
            let sock = res
                .sockets
                .iter()
                .find(|s| s.name == sock_name)
                .unwrap_or_else(|| panic!("missing socket '{sock_name}'"));
            assert_eq!(sock.bone_name, "hand_r");
            assert!(
                sock.position[0] < 0.0,
                "{sock_name} must sit on anatomical right (-X), got {:?}",
                sock.position
            );
            let shaft_up = quat_rotate_vec3(sock.rotation_quat, [0.0, 0.0, 1.0]);
            let blade_fwd = quat_rotate_vec3(sock.rotation_quat, [1.0, 0.0, 0.0]);
            assert!(
                (shaft_up[2] - 1.0).abs() < 1e-5
                    && shaft_up[0].abs() < 1e-5
                    && shaft_up[1].abs() < 1e-5,
                "{sock_name} must keep +Z weapon shaft strictly upright, got {shaft_up:?}"
            );
            assert!(
                (blade_fwd[1] - 1.0).abs() < 1e-5
                    && blade_fwd[0].abs() < 1e-5
                    && blade_fwd[2].abs() < 1e-5,
                "{sock_name} must orient +X weapon blade forward (+Y), got {blade_fwd:?}"
            );
        }

        // Extracted armor cuirass must have smooth-shaded shell walls, crisp flat rim quads,
        // and strictly zero poke-through under `audit_character`.
        let mut chest_faces = Vec::new();
        for key in ["torso", "chest", "pelvis"] {
            if let Some(fids) = res.role_faces.get(key) {
                chest_faces.extend_from_slice(fids);
            }
        }
        chest_faces.sort();
        chest_faces.dedup();
        let cuirass = extract_garment_shell(
            &res.mesh,
            &chest_faces,
            &GarmentShellOptions {
                ease: 0.018,
                thickness: 0.012,
                hem_flare: 0.012,
                smooth_iterations: 1,
            },
        )
        .expect("cuirass extraction should succeed");
        validate(&cuirass.mesh).expect("faired cuirass must validate");

        let smooth_faces = cuirass
            .mesh
            .faces
            .values()
            .filter(|f| f.shading == FaceShading::Smooth)
            .count();
        let flat_faces = cuirass
            .mesh
            .faces
            .values()
            .filter(|f| f.shading == FaceShading::Flat)
            .count();
        assert!(
            smooth_faces > flat_faces * 2,
            "garment outer/inner walls should be Smooth ({smooth_faces}) with only thin Flat rim ({flat_faces})"
        );
        assert!(flat_faces > 0, "garment rim quads should remain crisp Flat");

        let audit = audit_character(
            &cuirass.mesh,
            None,
            Some(&res.mesh),
            &CharacterAuditOptions {
                ground_tolerance: 2.0,
                ..CharacterAuditOptions::default()
            },
        )
        .expect("cuirass audit should succeed");
        assert!(audit.watertight);
        assert_eq!(audit.garment_poke_through_vertices, Some(0));
    }
}
