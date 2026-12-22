//! Quad-dominant organic retopology (`quad_retopo_mesh`) with curvature-aligned
//! triangle pairing, X-symmetry coupling, iterative local coplanarity relaxation,
//! and strict `validate()` guarantee.

use super::*;
use crate::quad::QuadDiagonal;

/// Parameters controlling [`quad_retopo_mesh`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct QuadRetopoOptions {
    /// Maximum dihedral angle in degrees between two paired triangles (default `38.0`, clamped `1.0..=85.0`).
    pub max_dihedral_deg: f64,
    /// Strength of iterative local coplanarity projection toward each quad's best-fit plane
    /// (`0.0..=1.0`, default `0.65`).
    pub planarity_flatten: f64,
    /// When `true`, pair symmetric `(+X, -X)` triangle pairs simultaneously on X-symmetric meshes.
    pub preserve_symmetry_x: bool,
    /// Number of gentle volume-preserving smoothing passes applied after pairing (`0..=4`, default `1`).
    pub smooth_iterations: usize,
    /// Weight blending smooth 4-RoSy principal-curvature cross-field alignment into quad pairing
    /// and tangential edge-loop regularization (`0.0..=0.8`, default `0.35`).
    pub cross_field_weight: f64,
    /// Number of parallel-transport 4-RoSy cross-field smoothing iterations (`0..=64`, default `24`).
    pub cross_field_iterations: usize,
}

impl Default for QuadRetopoOptions {
    fn default() -> Self {
        Self {
            max_dihedral_deg: 38.0,
            planarity_flatten: 0.65,
            preserve_symmetry_x: true,
            smooth_iterations: 1,
            cross_field_weight: 0.35,
            cross_field_iterations: 24,
        }
    }
}

/// Output mesh and topology quality metrics from [`quad_retopo_mesh`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct QuadRetopoResult {
    pub mesh: PolyMesh,
    pub input_faces: usize,
    pub output_faces: usize,
    pub quad_count: usize,
    pub triangle_count: usize,
    /// Fraction of output faces that are quads (`quad_count / output_faces`).
    pub quad_ratio: f64,
    /// Mean `rectangularity * coplanarity` quality score across all output quads (`0.0..=1.0`).
    pub mean_quad_quality: f64,
    /// Mean 4-RoSy cross-field edge alignment across output quads (`0.0..=1.0`; `1.0` = exact
    /// principal-curvature edge flow, `0.0` = 45° diagonal misalignment).
    #[serde(default)]
    pub field_alignment_score: f64,
}

/// Converged per-vertex smooth 4-RoSy principal-curvature cross-field on a triangulated surface.
#[derive(Clone, Debug, PartialEq)]
pub struct CrossField {
    /// Primary unit tangent direction `u_i` in vertex `i`'s tangent plane.
    pub tangents_u: Vec<[f64; 3]>,
    /// Orthogonal 90° partner tangent direction `v_i = cross(normal_i, u_i)`.
    pub tangents_v: Vec<[f64; 3]>,
    /// Area-weighted unit vertex normals `N_i`.
    pub normals: Vec<[f64; 3]>,
    /// Principal-curvature anisotropy confidence in `[0.0, 1.0]` (`0` on flat/umbilic regions).
    pub confidence: Vec<f64>,
}

#[derive(Clone)]
struct TriRecord {
    verts: [usize; 3],
    uv0: [[f32; 2]; 3],
    uv1: Option<[[f32; 2]; 3]>,
    colors: Option<[[f32; 4]; 3]>,
    material: u32,
    shading: FaceShading,
}

#[derive(Clone)]
struct QuadCandidate {
    t0: usize,
    t1: usize,
    /// Merged CCW 4-vertex cycle `[u, w1, v, w0]` where `(u, v)` is the shared diagonal (`ZeroTwo`).
    quad_verts: [usize; 4],
    quad_uv0: [[f32; 2]; 4],
    quad_uv1: Option<[[f32; 2]; 4]>,
    quad_colors: Option<[[f32; 4]; 4]>,
    material: u32,
    shading: FaceShading,
    score: f64,
}

#[derive(Clone)]
struct TentativeQuad {
    t0: usize,
    t1: usize,
    verts: [usize; 4],
    uv0: [[f32; 2]; 4],
    uv1: Option<[[f32; 2]; 4]>,
    colors: Option<[[f32; 4]; 4]>,
    material: u32,
    shading: FaceShading,
}

#[inline]
fn sub64(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn add64(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
fn scale64(v: [f64; 3], s: f64) -> [f64; 3] {
    [v[0] * s, v[1] * s, v[2] * s]
}

#[inline]
fn norm64(v: [f64; 3]) -> f64 {
    dot(v, v).sqrt()
}

#[inline]
fn unit64(v: [f64; 3]) -> Option<[f64; 3]> {
    let len = norm64(v);
    if len.is_finite() && len > 1e-14 {
        Some([v[0] / len, v[1] / len, v[2] / len])
    } else {
        None
    }
}

#[inline]
fn canon_edge(a: usize, b: usize) -> [usize; 2] {
    if a <= b { [a, b] } else { [b, a] }
}

#[inline]
fn pack_edge(a: usize, b: usize) -> u64 {
    let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
    ((lo as u64) << 32) | (hi as u64)
}

#[inline]
fn unpack_edge(ek: u64) -> [usize; 2] {
    [(ek >> 32) as usize, (ek & 0xffff_ffff) as usize]
}

#[inline]
fn uv_close(a: [f32; 2], b: [f32; 2]) -> bool {
    (a[0] - b[0]).abs() <= 1e-4 && (a[1] - b[1]).abs() <= 1e-4
}

#[inline]
fn rgba_close(a: [f32; 4], b: [f32; 4]) -> bool {
    (0..4).all(|k| (a[k] - b[k]).abs() <= 1e-4)
}

fn ortho_tangent_frame(n: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let ref_axis = if n[0].abs() < 0.85 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let e1 = unit64(cross(n, ref_axis)).unwrap_or([1.0, 0.0, 0.0]);
    let e2 = unit64(cross(n, e1)).unwrap_or([0.0, 1.0, 0.0]);
    (e1, e2)
}

/// Rotates tangent vector `v` from plane with normal `n_from` into plane with normal `n_to`
/// via the exact shortest-arc Levi-Civita parallel-transport rotation `R(n_from -> n_to)`.
fn parallel_transport_vec(v: [f64; 3], n_from: [f64; 3], n_to: [f64; 3]) -> [f64; 3] {
    let c = dot(n_from, n_to).clamp(-1.0, 1.0);
    if c > 1.0 - 1e-12 {
        return v;
    }
    if c < -1.0 + 1e-12 {
        return scale64(v, -1.0);
    }
    let axis = cross(n_from, n_to);
    let s2 = dot(axis, axis);
    if s2 <= 1e-24 {
        return v;
    }
    // Rodrigues formula: R*v = v + (axis x v) + (1 / (1 + c)) * (axis x (axis x v)).
    let k = 1.0 / (1.0 + c);
    let axv = cross(axis, v);
    let axaxv = cross(axis, axv);
    add64(add64(v, axv), scale64(axaxv, k))
}

/// Computes a smooth **4-RoSy principal-curvature cross-field** over a triangulated surface:
/// 1. Estimates per-vertex principal curvature tensors via Taubin's directional shape operator.
/// 2. Encodes each vertex's principal direction as a complex 4-RoSy unit vector `z_i = e^{i 4 theta_i}`.
/// 3. Runs `iterations` deterministic parallel-transport smoothing sweeps (`z_i <- sum w_ij * rot(z_j)`),
///    anchoring strongly curved anisotropic regions while diffusing smoothly across flat/umbilic zones.
pub fn compute_cross_field(
    positions: &[[f64; 3]],
    triangles: &[[usize; 3]],
    iterations: usize,
) -> CrossField {
    let n_verts = positions.len();
    let mut normals = vec![[0.0f64; 3]; n_verts];
    let mut adj_sets: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); n_verts];

    for &tri in triangles {
        let p0 = positions[tri[0]];
        let p1 = positions[tri[1]];
        let p2 = positions[tri[2]];
        let area_n = cross(sub64(p1, p0), sub64(p2, p0));
        for &vi in &tri {
            normals[vi] = add64(normals[vi], area_n);
        }
        for k in 0..3 {
            let a = tri[k];
            let b = tri[(k + 1) % 3];
            if a != b {
                adj_sets[a].insert(b);
                adj_sets[b].insert(a);
            }
        }
    }
    for n in &mut normals {
        *n = unit64(*n).unwrap_or([0.0, 0.0, 1.0]);
    }

    let mut frames: Vec<([f64; 3], [f64; 3])> = Vec::with_capacity(n_verts);
    for &n in &normals {
        frames.push(ortho_tangent_frame(n));
    }

    // 1. Taubin per-vertex symmetric 2x2 shape operator in local `(e1_i, e2_i)` coordinates.
    let mut z_anchor = vec![[0.0f64; 2]; n_verts];
    let mut confidence = vec![0.0f64; n_verts];
    let mut z_curr = vec![[0.0f64; 2]; n_verts];

    for i in 0..n_verts {
        let ni = normals[i];
        let (e1, e2) = frames[i];
        let mut m00 = 0.0f64;
        let mut m01 = 0.0f64;
        let mut m11 = 0.0f64;
        let mut w_sum = 0.0f64;

        for &j in &adj_sets[i] {
            let d = sub64(positions[j], positions[i]);
            let d2 = dot(d, d);
            if d2 <= 1e-18 || !d2.is_finite() {
                continue;
            }
            // Normal curvature along edge i->j: kappa_ij = 2 * dot(N_j - N_i, d) / |d|^2.
            let kappa = 2.0 * dot(sub64(normals[j], ni), d) / d2;
            let tang = sub64(d, scale64(ni, dot(d, ni)));
            let Some(t_dir) = unit64(tang) else {
                continue;
            };
            let c1 = dot(t_dir, e1);
            let c2 = dot(t_dir, e2);
            let w = 1.0 / d2.sqrt().max(1e-6);
            m00 += w * kappa * c1 * c1;
            m01 += w * kappa * c1 * c2;
            m11 += w * kappa * c2 * c2;
            w_sum += w;
        }

        if w_sum > 1e-12 {
            m00 /= w_sum;
            m01 /= w_sum;
            m11 /= w_sum;
            let trace = m00 + m11;
            let diff = m00 - m11;
            let disc = (diff * diff + 4.0 * m01 * m01).sqrt();
            let lam1 = 0.5 * (trace + disc);
            let lam2 = 0.5 * (trace - disc);
            let aniso = (lam1 - lam2).abs() / (lam1.abs() + lam2.abs() + 1e-4);
            let conf = aniso.clamp(0.0, 1.0);
            confidence[i] = conf;
            if conf > 1e-4 {
                let theta = 0.5 * (2.0 * m01).atan2(diff);
                let (s4, c4) = (4.0 * theta).sin_cos();
                z_anchor[i] = [conf * c4, conf * s4];
                z_curr[i] = [c4, s4];
            } else {
                // Fallback initial seed aligned to longest tangent edge so flat regions still have
                // deterministic starting orientation before parallel-transport diffusion.
                let mut best_t = [1.0, 0.0];
                let mut best_len = 0.0;
                for &j in &adj_sets[i] {
                    let d = sub64(positions[j], positions[i]);
                    let tang = sub64(d, scale64(ni, dot(d, ni)));
                    let l = norm64(tang);
                    if l > best_len + 1e-12 {
                        best_len = l;
                        let u = scale64(tang, 1.0 / l);
                        let theta = dot(u, e2).atan2(dot(u, e1));
                        let (s4, c4) = (4.0 * theta).sin_cos();
                        best_t = [c4, s4];
                    }
                }
                z_curr[i] = best_t;
            }
        } else {
            z_curr[i] = [1.0, 0.0];
        }
    }

    // 2. Precompute parallel-transport 4-RoSy complex rotors `(cos(4*phi), sin(4*phi))` per directed edge.
    let mut neighbors_transport: Vec<Vec<(usize, f64, f64, f64)>> = Vec::with_capacity(n_verts);
    for i in 0..n_verts {
        let ni = normals[i];
        let (e1_i, e2_i) = frames[i];
        let mut row = Vec::with_capacity(adj_sets[i].len());
        for &j in &adj_sets[i] {
            let d = sub64(positions[j], positions[i]);
            let len = norm64(d).max(1e-6);
            let w = 1.0 / len;
            let transported_e1 = parallel_transport_vec(frames[j].0, normals[j], ni);
            let proj = sub64(transported_e1, scale64(ni, dot(transported_e1, ni)));
            let (c4, s4) = if let Some(u) = unit64(proj) {
                let phi = dot(u, e2_i).atan2(dot(u, e1_i));
                let (s, c) = (4.0 * phi).sin_cos();
                (c, s)
            } else {
                (1.0, 0.0)
            };
            row.push((j, w, c4, s4));
        }
        neighbors_transport.push(row);
    }

    // 3. Iterative parallel-transport 4-RoSy smoothing (`z_i <- sum w_ij * rot(z_j)` + curvature anchor).
    let mut z_next = vec![[0.0f64; 2]; n_verts];
    for _ in 0..iterations {
        for i in 0..n_verts {
            let mut acc = [0.0f64; 2];
            let mut w_tot = 0.0f64;
            for &(j, w, c4, s4) in &neighbors_transport[i] {
                let zj = z_curr[j];
                // Complex multiply (c4 + i s4) * (zj[0] + i zj[1]).
                let rx = c4 * zj[0] - s4 * zj[1];
                let ry = s4 * zj[0] + c4 * zj[1];
                acc[0] += w * rx;
                acc[1] += w * ry;
                w_tot += w;
            }
            if w_tot > 1e-12 {
                acc[0] /= w_tot;
                acc[1] /= w_tot;
            } else {
                acc = z_curr[i];
            }
            let anchor_w = 0.20 * confidence[i];
            let bx = (1.0 - anchor_w) * acc[0] + anchor_w * z_anchor[i][0];
            let by = (1.0 - anchor_w) * acc[1] + anchor_w * z_anchor[i][1];
            let mag = bx.hypot(by);
            if mag > 1e-12 && mag.is_finite() {
                z_next[i] = [bx / mag, by / mag];
            } else {
                z_next[i] = z_curr[i];
            }
        }
        std::mem::swap(&mut z_curr, &mut z_next);
    }

    // 4. Decode unit orthogonal cross-field tangents `(u_i, v_i)` in each vertex's tangent plane.
    let mut tangents_u = Vec::with_capacity(n_verts);
    let mut tangents_v = Vec::with_capacity(n_verts);
    for i in 0..n_verts {
        let (e1, e2) = frames[i];
        let theta = 0.25 * z_curr[i][1].atan2(z_curr[i][0]);
        let (st, ct) = theta.sin_cos();
        let u = unit64(add64(scale64(e1, ct), scale64(e2, st))).unwrap_or(e1);
        let v = unit64(cross(normals[i], u)).unwrap_or(e2);
        tangents_u.push(u);
        tangents_v.push(v);
    }

    CrossField {
        tangents_u,
        tangents_v,
        normals,
        confidence,
    }
}

/// Convenience wrapper computing a smooth 4-RoSy cross-field directly on a validated [`PolyMesh`].
pub fn compute_mesh_cross_field(
    mesh: &PolyMesh,
    iterations: usize,
) -> Result<CrossField, ModelError> {
    validate(mesh)?;
    let tri_data = triangulate(mesh)?;
    let positions: Vec<[f64; 3]> = tri_data
        .mesh
        .positions
        .iter()
        .map(|p| p.map(f64::from))
        .collect();
    let tris: Vec<[usize; 3]> = tri_data
        .mesh
        .triangles
        .iter()
        .map(|t| [t[0] as usize, t[1] as usize, t[2] as usize])
        .collect();
    Ok(compute_cross_field(&positions, &tris, iterations))
}

/// Measures 4-RoSy alignment (`0.0..=1.0`, `1.0` = aligned with 0°/90° cross-field axes,
/// `0.0` = 45° diagonal) of undirected edge `(a, b)` against `field`.
fn edge_cross_field_alignment(
    a: usize,
    b: usize,
    positions: &[[f64; 3]],
    field: &CrossField,
) -> f64 {
    let d = sub64(positions[b], positions[a]);
    let mut score_sum = 0.0f64;
    let mut cnt = 0usize;
    for vi in [a, b] {
        let n = field.normals[vi];
        let tang = sub64(d, scale64(n, dot(d, n)));
        if let Some(u_edge) = unit64(tang) {
            let cu = dot(u_edge, field.tangents_u[vi]);
            let cv = dot(u_edge, field.tangents_v[vi]);
            // Exact 4-fold symmetric alignment: 0.5 * (cos(4*alpha) + 1) = (cu^2 - cv^2)^2.
            let c2 = cu * cu - cv * cv;
            score_sum += (c2 * c2).clamp(0.0, 1.0);
            cnt += 1;
        }
    }
    if cnt > 0 { score_sum / cnt as f64 } else { 0.5 }
}

/// Mean 4-RoSy cross-field alignment over all 4 boundary edges of quad `verts`.
fn quad_cross_field_alignment(
    verts: [usize; 4],
    positions: &[[f64; 3]],
    field: &CrossField,
) -> f64 {
    let mut sum = 0.0f64;
    for k in 0..4 {
        sum += edge_cross_field_alignment(verts[k], verts[(k + 1) % 4], positions, field);
    }
    sum * 0.25
}

/// Evaluates a candidate quad `[p0, p1, p2, p3]` with shared diagonal `(p0, p2)`.
/// Returns `(score, rectangularity, coplanarity)` if strictly convex, within `max_dihedral_deg`,
/// and with interior angles in `[25 deg, 155 deg]`.
fn evaluate_quad_geometry(p: [[f64; 3]; 4], max_dihedral_deg: f64) -> Option<(f64, f64, f64)> {
    // Shared diagonal is (0, 2): tri_a = (0, 1, 2), tri_b = (0, 2, 3).
    let d01 = sub64(p[1], p[0]);
    let d02 = sub64(p[2], p[0]);
    let d03 = sub64(p[3], p[0]);
    let n_a_raw = cross(d01, d02);
    let n_b_raw = cross(d02, d03);
    let n_a = unit64(n_a_raw)?;
    let n_b = unit64(n_b_raw)?;

    let cos_dih = dot(n_a, n_b).clamp(-1.0, 1.0);
    if cos_dih < max_dihedral_deg.to_radians().cos() - 1e-12 {
        return None;
    }
    let dihedral_deg = cos_dih.acos().to_degrees();
    if !dihedral_deg.is_finite() || dihedral_deg > max_dihedral_deg {
        return None;
    }

    let n_avg = unit64(add64(n_a, n_b))?;

    // Precompute the 4 directed edges and lengths once (bit-exact with `sub64(prev, curr) = -e_prev`).
    let edges = [d01, sub64(p[2], p[1]), sub64(p[3], p[2]), sub64(p[0], p[3])];
    let mut edge_lens = [0.0f64; 4];
    for k in 0..4 {
        let len = norm64(edges[k]);
        if !len.is_finite() || len <= 1e-12 {
            return None;
        }
        edge_lens[k] = len;
    }

    // Check strict convexity and interior angles in 3D / projected average plane.
    let mut angles_deg = [0.0f64; 4];
    for k in 0..4 {
        let prev_e = edges[(k + 3) % 4];
        let e_prev = [-prev_e[0], -prev_e[1], -prev_e[2]];
        let e_next = edges[k];

        // Project edges onto the plane orthogonal to `n_avg` for strict convexity & angle check.
        let u_prev = sub64(e_prev, scale64(n_avg, dot(e_prev, n_avg)));
        let u_next = sub64(e_next, scale64(n_avg, dot(e_next, n_avg)));
        let up = unit64(u_prev)?;
        let un = unit64(u_next)?;

        // For a CCW quad, `cross(e_next, e_prev)` points along `+n_avg`.
        let turn = dot(cross(un, up), n_avg);
        if !turn.is_finite() || turn <= 1e-6 {
            return None;
        }
        let cos_ang = dot(un, up).clamp(-1.0, 1.0);
        let ang_deg = cos_ang.acos().to_degrees();
        if !(25.0..=155.0).contains(&ang_deg) {
            return None;
        }
        angles_deg[k] = ang_deg;
    }

    let min_edge = edge_lens.iter().copied().fold(f64::INFINITY, f64::min);
    let max_edge = edge_lens.iter().copied().fold(0.0_f64, f64::max);
    if max_edge <= 1e-12 {
        return None;
    }
    let len_ratio = (min_edge / max_edge).clamp(0.0, 1.0);
    let avg_edge = 0.25 * edge_lens.iter().sum::<f64>();

    // Prefer dissolving longer diagonals (e.g. hypotenuse of right-triangle pairs in a grid).
    let diag02 = norm64(d02);
    let diag13 = norm64(sub64(p[3], p[1]));
    let diag_balance = if diag02.max(diag13) > 1e-12 {
        (diag02.min(diag13) / diag02.max(diag13)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let diag_over_edge = ((diag02 / avg_edge.max(1e-12)) / std::f64::consts::SQRT_2).min(1.15);
    let diag_bonus = (0.5 * diag_balance + 0.5 * (diag_over_edge / 1.15)).clamp(0.0, 1.0);

    // Rectangularity: RMS deviation of the 4 corner angles from 90 degrees.
    let rms_dev = (angles_deg
        .iter()
        .map(|&a| {
            let d = (a - 90.0) / 90.0;
            d * d
        })
        .sum::<f64>()
        / 4.0)
        .sqrt();
    let angle_score = (1.0 - rms_dev).clamp(0.0, 1.0);
    let rectangularity = (0.65 * angle_score + 0.35 * len_ratio).clamp(0.0, 1.0);

    // Coplanarity score in [0, 1]: 1.0 when dihedral == 0.
    let coplanarity = cos_dih.clamp(0.0, 1.0);
    let dih_factor = (1.0 - dihedral_deg / max_dihedral_deg.max(1.0)).clamp(0.0, 1.0);
    let score = ((0.50 * angle_score + 0.25 * len_ratio + 0.25 * diag_bonus)
        * (0.40 + 0.60 * dih_factor))
        .clamp(1e-6, 1.0);

    Some((score, rectangularity, coplanarity))
}

#[inline]
fn intersect_2d_with_orients(
    a: [f32; 2],
    b: [f32; 2],
    c: [f32; 2],
    d: [f32; 2],
    [x, y, z, w]: [i8; 4],
) -> bool {
    if a[0].max(b[0]) < c[0].min(d[0])
        || c[0].max(d[0]) < a[0].min(b[0])
        || a[1].max(b[1]) < c[1].min(d[1])
        || c[1].max(d[1]) < a[1].min(b[1])
    {
        return false;
    }
    let in_box = |p: [f32; 2], q: [f32; 2], r: [f32; 2]| {
        r[0] >= p[0].min(q[0])
            && r[0] <= p[0].max(q[0])
            && r[1] >= p[1].min(q[1])
            && r[1] <= p[1].max(q[1])
    };
    (x * y < 0 && z * w < 0)
        || (x == 0 && in_box(a, b, c))
        || (y == 0 && in_box(a, b, d))
        || (z == 0 && in_box(c, d, a))
        || (w == 0 && in_box(c, d, b))
}

/// Checks if a 4-vertex quad with `f32` positions passes `validation.rs`'s exact strict planar check
/// (`quad_diagonal: None` -> `simple_quad_corners`) with zero heap allocations.
fn is_strictly_planar_quad(p: [[f32; 3]; 4]) -> bool {
    let origin = p[0];
    let d1 = sub(p[1], origin);
    let d2 = sub(p[2], origin);
    let d3 = sub(p[3], origin);
    let n1 = cross(d1, d2);
    let n2 = cross(d2, d3);
    let mut normal = [n1[0] + n2[0], n1[1] + n2[1], n1[2] + n2[2]];
    let length = dot(normal, normal).sqrt();
    if length == 0.0 || !length.is_finite() {
        return false;
    }
    normal = normal.map(|x| x / length);
    let extent = dot(d1, d1)
        .sqrt()
        .max(dot(d2, d2).sqrt())
        .max(dot(d3, d3).sqrt());
    let limit = extent.max(1e-20) * 1e-5;
    if dot(d1, normal).abs() > limit
        || dot(d2, normal).abs() > limit
        || dot(d3, normal).abs() > limit
    {
        return false;
    }
    // Exact zero-allocation check matching `validation::simple_quad_corners`.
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
        [p[3][axes[0]], p[3][axes[1]]],
    ];
    let o0 = f64::from(q[0][0]);
    let o1 = f64::from(q[0][1]);
    let area = ((f64::from(q[1][0]) - o0) * (f64::from(q[2][1]) - o1)
        - (f64::from(q[1][1]) - o1) * (f64::from(q[2][0]) - o0))
        + ((f64::from(q[2][0]) - o0) * (f64::from(q[3][1]) - o1)
            - (f64::from(q[2][1]) - o1) * (f64::from(q[3][0]) - o0));
    if area == 0.0 || q[0] == q[1] {
        return false;
    }
    let o012 = crate::validation::orient(q[0], q[1], q[2]);
    let o013 = crate::validation::orient(q[0], q[1], q[3]);
    let o230 = crate::validation::orient(q[2], q[3], q[0]);
    let o231 = crate::validation::orient(q[2], q[3], q[1]);
    if intersect_2d_with_orients(q[0], q[1], q[2], q[3], [o012, o013, o230, o231]) {
        return false;
    }
    if q[1] == q[2] {
        return false;
    }
    if intersect_2d_with_orients(q[1], q[2], q[3], q[0], [o231, o012, o013, o230]) {
        return false;
    }
    if q[2] == q[3] || q[3] == q[0] {
        return false;
    }
    let ext = (0..4)
        .min_by(|&a, &b| {
            if q[a][0] == q[b][0] {
                q[a][1].total_cmp(&q[b][1])
            } else {
                q[a][0].total_cmp(&q[b][0])
            }
        })
        .unwrap();
    let corner_sign = [o013, o012, o231, o230];
    if corner_sign[ext] == 0 {
        return false;
    }
    let (poly, s) = if area < 0.0 {
        ([3usize, 2, 1, 0], -1i8)
    } else {
        ([0usize, 1, 2, 3], 1i8)
    };
    for k in 0..4 {
        let a = poly[(k + 3) % 4];
        let b = poly[k];
        let c = poly[(k + 1) % 4];
        let d = poly[(k + 2) % 4];
        if s * corner_sign[b] <= 0 {
            continue;
        }
        let contains = q[d] != q[a]
            && q[d] != q[b]
            && q[d] != q[c]
            && s * corner_sign[a] >= 0
            && s * corner_sign[c] >= 0
            && -s * corner_sign[d] >= 0;
        if !contains {
            return s * corner_sign[d] > 0;
        }
    }
    false
}

/// Checks if a 4-vertex quad with `f32` positions passes `quad::triangles_from_positions_array`
/// with the specified diagonal.
fn quad_diagonal_valid(p: [[f32; 3]; 4], diag: QuadDiagonal) -> bool {
    crate::quad::triangles_from_positions_array(p, diag).is_ok()
}

/// Computes `rectangularity * coplanarity` quality metric in `0.0..=1.0` for a final output quad.
fn final_quad_quality(p: [[f64; 3]; 4], diag: Option<QuadDiagonal>) -> f64 {
    let (n_a, n_b) = match diag {
        Some(QuadDiagonal::OneThree) => (
            cross(sub64(p[1], p[0]), sub64(p[3], p[0])),
            cross(sub64(p[2], p[1]), sub64(p[3], p[1])),
        ),
        _ => (
            cross(sub64(p[1], p[0]), sub64(p[2], p[0])),
            cross(sub64(p[2], p[0]), sub64(p[3], p[0])),
        ),
    };
    let (Some(na), Some(nb)) = (unit64(n_a), unit64(n_b)) else {
        return 0.0;
    };
    let coplanarity = dot(na, nb).clamp(0.0, 1.0);
    let Some(n_avg) = unit64(add64(na, nb)) else {
        return 0.0;
    };
    let mut edge_lens = [0.0f64; 4];
    let mut sq_dev = 0.0f64;
    for k in 0..4 {
        let prev = p[(k + 3) % 4];
        let curr = p[k];
        let next = p[(k + 1) % 4];
        let e_prev = sub64(prev, curr);
        let e_next = sub64(next, curr);
        edge_lens[k] = norm64(e_next);
        let u_prev = sub64(e_prev, scale64(n_avg, dot(e_prev, n_avg)));
        let u_next = sub64(e_next, scale64(n_avg, dot(e_next, n_avg)));
        let (Some(up), Some(un)) = (unit64(u_prev), unit64(u_next)) else {
            return 0.0;
        };
        let ang_deg = dot(un, up).clamp(-1.0, 1.0).acos().to_degrees();
        let d = (ang_deg - 90.0) / 90.0;
        sq_dev += d * d;
    }
    let min_e = edge_lens.iter().copied().fold(f64::INFINITY, f64::min);
    let max_e = edge_lens.iter().copied().fold(0.0_f64, f64::max);
    let len_ratio = if max_e > 1e-12 {
        (min_e / max_e).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let angle_score = (1.0 - (sq_dev / 4.0).sqrt()).clamp(0.0, 1.0);
    let rectangularity = (0.65 * angle_score + 0.35 * len_ratio).clamp(0.0, 1.0);
    (rectangularity * coplanarity).clamp(0.0, 1.0)
}

/// Builds a deterministic X-mirror vertex map (`mirror[i] = Some(j)` iff `pos[j] ~= [-x, y, z]`).
fn build_x_mirror_map(positions: &[[f64; 3]]) -> (Vec<Option<usize>>, f64) {
    let n = positions.len();
    if n == 0 {
        return (Vec::new(), 1e-4);
    }
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in positions {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let diag = norm64(sub64(hi, lo));
    let tol = (diag * 1.5e-3).max(1e-4);
    let tol_sq = tol * tol;

    // Spatial hash keyed by quantized (x, y, z) cells of size `cell = tol * 2.0`.
    let cell = (tol * 2.0).max(1e-4);
    let cell_key = |p: [f64; 3]| -> [i64; 3] {
        [
            (p[0] / cell).floor() as i64,
            (p[1] / cell).floor() as i64,
            (p[2] / cell).floor() as i64,
        ]
    };

    let mut grid = crate::fast_hash::map_with_capacity::<[i64; 3], Vec<usize>>(n);
    for (i, &p) in positions.iter().enumerate() {
        grid.entry(cell_key(p)).or_default().push(i);
    }

    let mut raw_mirror = vec![None; n];
    for (i, &p) in positions.iter().enumerate() {
        if p[0].abs() <= tol {
            raw_mirror[i] = Some(i);
            continue;
        }
        let target = [-p[0], p[1], p[2]];
        let ck = cell_key(target);
        let mut best: Option<(usize, f64)> = None;
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let neighbor_key = [ck[0] + dx, ck[1] + dy, ck[2] + dz];
                    if let Some(bucket) = grid.get(&neighbor_key) {
                        for &j in bucket {
                            let d = sub64(positions[j], target);
                            let d2 = dot(d, d);
                            if d2 <= tol_sq {
                                match best {
                                    None => best = Some((j, d2)),
                                    Some((bj, bd2)) => {
                                        if d2 < bd2 - 1e-18 || ((d2 - bd2).abs() <= 1e-18 && j < bj)
                                        {
                                            best = Some((j, d2));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        raw_mirror[i] = best.map(|(j, _)| j);
    }

    // Keep only involutive pairs (`mirror[mirror[i]] == i`).
    let mut mirror = vec![None; n];
    for i in 0..n {
        if let Some(j) = raw_mirror[i]
            && raw_mirror[j] == Some(i)
        {
            mirror[i] = Some(j);
        }
    }
    (mirror, tol)
}

/// Checks whether moving `v` to `candidate_pos` keeps all incident triangles non-degenerate and unflipped.
#[allow(clippy::too_many_arguments)]
fn vertex_move_safe(
    v: usize,
    candidate_pos: [f64; 3],
    positions: &[[f64; 3]],
    tris: &[TriRecord],
    orig_normals: &[[f64; 3]],
    orig_areas: &[f64],
    vtri_offsets: &[u32],
    vtri_data: &[u32],
) -> bool {
    if candidate_pos.iter().any(|x| !x.is_finite()) {
        return false;
    }
    let start = vtri_offsets[v] as usize;
    let end = vtri_offsets[v + 1] as usize;
    for &ti_u32 in &vtri_data[start..end] {
        let ti = ti_u32 as usize;
        let tv = tris[ti].verts;
        let p = tv.map(|idx| {
            if idx == v {
                candidate_pos
            } else {
                positions[idx]
            }
        });
        let n_raw = cross(sub64(p[1], p[0]), sub64(p[2], p[0]));
        let area2 = norm64(n_raw);
        if !area2.is_finite() || area2 < orig_areas[ti] * 0.20 || area2 <= 1e-14 {
            return false;
        }
        let n = scale64(n_raw, 1.0 / area2);
        if dot(n, orig_normals[ti]) < 0.35 {
            return false;
        }
    }
    true
}

/// Applies symmetric flip-guarded vertex displacements.
#[allow(clippy::too_many_arguments)]
fn apply_guarded_displacements(
    positions: &mut [[f64; 3]],
    displacements: &[[f64; 3]],
    pinned: &[bool],
    mirror_v: &[Option<usize>],
    preserve_symmetry_x: bool,
    tris: &[TriRecord],
    orig_normals: &[[f64; 3]],
    orig_areas: &[f64],
    vtri_offsets: &[u32],
    vtri_data: &[u32],
    visited: &mut [bool],
) {
    let n = positions.len();
    visited.fill(false);
    for v in 0..n {
        if visited[v] || pinned[v] {
            continue;
        }
        let d = displacements[v];
        if norm64(d) <= 1e-15 {
            continue;
        }
        if preserve_symmetry_x && let Some(mv) = mirror_v[v] {
            if mv == v {
                visited[v] = true;
                let mut cand = add64(positions[v], d);
                cand[0] = 0.0;
                if vertex_move_safe(
                    v,
                    cand,
                    positions,
                    tris,
                    orig_normals,
                    orig_areas,
                    vtri_offsets,
                    vtri_data,
                ) {
                    positions[v] = cand;
                }
                continue;
            }
            if !pinned[mv] && !visited[mv] {
                visited[v] = true;
                visited[mv] = true;
                let dm = displacements[mv];
                // Symmetrize displacement across X = 0.
                let sym_d = [
                    0.5 * (d[0] - dm[0]),
                    0.5 * (d[1] + dm[1]),
                    0.5 * (d[2] + dm[2]),
                ];
                let sym_dm = [-sym_d[0], sym_d[1], sym_d[2]];
                let cand_v = add64(positions[v], sym_d);
                let cand_mv = add64(positions[mv], sym_dm);
                if vertex_move_safe(
                    v,
                    cand_v,
                    positions,
                    tris,
                    orig_normals,
                    orig_areas,
                    vtri_offsets,
                    vtri_data,
                ) && vertex_move_safe(
                    mv,
                    cand_mv,
                    positions,
                    tris,
                    orig_normals,
                    orig_areas,
                    vtri_offsets,
                    vtri_data,
                ) {
                    // Check sequentially after mutating `v` in case `v` and `mv` share a triangle.
                    let saved_v = positions[v];
                    positions[v] = cand_v;
                    if vertex_move_safe(
                        mv,
                        cand_mv,
                        positions,
                        tris,
                        orig_normals,
                        orig_areas,
                        vtri_offsets,
                        vtri_data,
                    ) {
                        positions[mv] = cand_mv;
                    } else {
                        positions[v] = saved_v;
                    }
                }
                continue;
            }
        }

        visited[v] = true;
        let cand = add64(positions[v], d);
        if vertex_move_safe(
            v,
            cand,
            positions,
            tris,
            orig_normals,
            orig_areas,
            vtri_offsets,
            vtri_data,
        ) {
            positions[v] = cand;
        }
    }
}

/// Builds a validated `PolyMesh` from tentative quads, unpaired triangles, and vertex positions.
/// Quads that pass strict planarity get `quad_diagonal: None`; gently curved quads passing
/// `QuadDiagonal::ZeroTwo` get `Some(QuadDiagonal::ZeroTwo)`; stubborn quads split cleanly back
/// into their 2 original triangles.
#[allow(clippy::too_many_arguments)]
fn build_retopo_mesh(
    positions: &[[f64; 3]],
    tris: &[TriRecord],
    quads: &[TentativeQuad],
    unpaired_tris: &[usize],
    orig_edge_meta: &crate::fast_hash::FastHashMap<u64, (f32, bool)>,
    max_dihedral_deg: f64,
    preserve_symmetry_x: bool,
    mirror_v: &[Option<usize>],
) -> Result<(PolyMesh, usize, usize, f64), ModelError> {
    let mut mesh = PolyMesh::default();
    let mut new_vids = Vec::with_capacity(positions.len());
    let mut positions_f32 = Vec::with_capacity(positions.len());
    for (vi, p) in positions.iter().enumerate() {
        let mut pf = [p[0] as f32, p[1] as f32, p[2] as f32];
        if preserve_symmetry_x && mirror_v[vi] == Some(vi) {
            pf[0] = 0.0;
        }
        if pf.iter().any(|x| !x.is_finite()) {
            return Err(invalid("quad_retopo produced nonfinite vertex position"));
        }
        positions_f32.push(pf);
        new_vids.push(add_vertex(&mut mesh, pf)?);
    }

    let mut quad_count = 0usize;
    let mut tri_count = 0usize;
    let mut quality_sum = 0.0f64;

    let emit_tri = |mesh: &mut PolyMesh, ti: usize| -> Result<(), ModelError> {
        let t = &tris[ti];
        let fverts = vec![
            new_vids[t.verts[0]],
            new_vids[t.verts[1]],
            new_vids[t.verts[2]],
        ];
        let fid = add_face(mesh, fverts, t.uv0.to_vec(), t.material)?;
        mesh.faces.get_mut(&fid).unwrap().shading = t.shading;
        if let Some(uv1) = t.uv1 {
            mesh.game_attributes.uv1.insert(fid, uv1.to_vec());
        }
        if let Some(colors) = t.colors {
            mesh.game_attributes.colors.insert(fid, colors.to_vec());
        }
        Ok(())
    };

    for q in quads {
        let p_f32: [[f32; 3]; 4] = q.verts.map(|vi| positions_f32[vi]);
        let p_f64: [[f64; 3]; 4] = p_f32.map(|pt| pt.map(f64::from));

        let strictly_planar = is_strictly_planar_quad(p_f32);
        let curved_eval = if strictly_planar {
            None
        } else {
            evaluate_quad_geometry(p_f64, (max_dihedral_deg + 4.0).min(88.0))
                .filter(|_| quad_diagonal_valid(p_f32, QuadDiagonal::ZeroTwo))
        };

        if strictly_planar || curved_eval.is_some() {
            let diag = if strictly_planar {
                None
            } else {
                Some(QuadDiagonal::ZeroTwo)
            };
            let fverts = vec![
                new_vids[q.verts[0]],
                new_vids[q.verts[1]],
                new_vids[q.verts[2]],
                new_vids[q.verts[3]],
            ];
            let fid = add_face(&mut mesh, fverts, q.uv0.to_vec(), q.material)?;
            let face = mesh.faces.get_mut(&fid).unwrap();
            face.shading = q.shading;
            face.quad_diagonal = diag;
            if let Some(uv1) = q.uv1 {
                mesh.game_attributes.uv1.insert(fid, uv1.to_vec());
            }
            if let Some(colors) = q.colors {
                mesh.game_attributes.colors.insert(fid, colors.to_vec());
            }
            quality_sum += match curved_eval {
                Some((_, rectangularity, coplanarity)) => {
                    (rectangularity * coplanarity).clamp(0.0, 1.0)
                }
                None => final_quad_quality(p_f64, diag),
            };
            quad_count += 1;
        } else {
            emit_tri(&mut mesh, q.t0)?;
            emit_tri(&mut mesh, q.t1)?;
            tri_count += 2;
        }
    }

    for &ti in unpaired_tris {
        emit_tri(&mut mesh, ti)?;
        tri_count += 1;
    }

    rebuild_edges(&mut mesh)?;

    // Restore original crease/seam metadata on surviving edges.
    if !orig_edge_meta.is_empty() {
        let vid_to_idx = crate::fast_hash::VertexLookup::from_vertices(&mesh.vertices);
        for edge in mesh.edges.values_mut() {
            if let (Some(a), Some(b)) = (
                vid_to_idx.get(edge.vertices[0]),
                vid_to_idx.get(edge.vertices[1]),
            ) && let Some(&(crease, seam)) =
                orig_edge_meta.get(&pack_edge(a as usize, b as usize))
            {
                edge.crease = crease;
                edge.seam = seam;
            }
        }
    }

    let mean_quality = if quad_count > 0 {
        quality_sum / quad_count as f64
    } else {
        0.0
    };
    Ok((mesh, quad_count, tri_count, mean_quality))
}

/// Converts a triangulated or mixed polygon mesh into a validated quad-dominant organic mesh.
///
/// Scores interior shared edges by dihedral angle, convexity, rectangularity, and diagonal
/// alignment, performs deterministic greedy matching (with X-symmetry coupling when enabled),
/// runs bounded flip-guarded coplanarity projection and optional Taubin smoothing, and verifies
/// strict [`validate`] on the output mesh (splitting any stubborn high-curvature quads cleanly
/// back into triangles and rolling back any colliding displacements).
pub fn quad_retopo_mesh(
    source: &PolyMesh,
    options: &QuadRetopoOptions,
) -> Result<QuadRetopoResult, ModelError> {
    if !options.max_dihedral_deg.is_finite()
        || !options.planarity_flatten.is_finite()
        || !options.cross_field_weight.is_finite()
    {
        return Err(invalid("quad_retopo options must be finite"));
    }
    if source.vertices.is_empty() || source.faces.is_empty() {
        return Err(invalid("quad_retopo requires a non-empty mesh"));
    }

    let max_dihedral_deg = options.max_dihedral_deg.clamp(1.0, 85.0);
    let planarity_flatten = options.planarity_flatten.clamp(0.0, 1.0);
    let smooth_iterations = options.smooth_iterations.min(4);
    let preserve_symmetry_x = options.preserve_symmetry_x;
    let cross_field_weight = options.cross_field_weight.clamp(0.0, 0.8);
    let cross_field_iterations = options.cross_field_iterations.min(64);

    validate(source)?;
    let tri_data = triangulate(source)?;
    let input_faces = source.faces.len();

    let n_verts = tri_data.vertex_ids.len();
    let orig_positions: Vec<[f64; 3]> = tri_data
        .mesh
        .positions
        .iter()
        .map(|p| p.map(f64::from))
        .collect();

    let vid_to_ord = crate::fast_hash::VertexLookup::from_vertices(&source.vertices);

    // Preserve source edge crease/seam metadata.
    let mut orig_edge_meta =
        crate::fast_hash::map_with_capacity::<u64, (f32, bool)>(source.edges.len());
    for edge in source.edges.values() {
        if let (Some(a), Some(b)) = (
            vid_to_ord.get(edge.vertices[0]),
            vid_to_ord.get(edge.vertices[1]),
        ) {
            orig_edge_meta.insert(pack_edge(a as usize, b as usize), (edge.crease, edge.seam));
        }
    }

    // Extract triangulated faces with full per-corner attributes.
    let has_uv1 = !source.game_attributes.uv1.is_empty();
    let has_colors = !source.game_attributes.colors.is_empty();
    let n_tris = tri_data.mesh.triangles.len();
    let mut tris = Vec::with_capacity(n_tris);
    for (ti, (&face_id, &tri)) in tri_data
        .triangle_faces
        .iter()
        .zip(&tri_data.mesh.triangles)
        .enumerate()
    {
        let face = &source.faces[&face_id];
        let verts = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
        let uv0 = tri_data.mesh.corner_uvs[ti];
        let uv1 = if has_uv1 {
            source.game_attributes.uv1.get(&face_id).map(|vals| {
                verts.map(|vi| {
                    let vid = tri_data.vertex_ids[vi];
                    let corner = face.vertices.iter().position(|&fv| fv == vid).unwrap();
                    vals[corner]
                })
            })
        } else {
            None
        };
        let colors = if has_colors {
            source.game_attributes.colors.get(&face_id).map(|vals| {
                verts.map(|vi| {
                    let vid = tri_data.vertex_ids[vi];
                    let corner = face.vertices.iter().position(|&fv| fv == vid).unwrap();
                    vals[corner]
                })
            })
        } else {
            None
        };
        tris.push(TriRecord {
            verts,
            uv0,
            uv1,
            colors,
            material: face.material,
            shading: face.shading,
        });
    }

    // Build flat CSR vertex->triangle table and sorted edge incidence array.
    let mut vtri_deg = vec![0u32; n_verts];
    let mut edge_entries: Vec<(u64, u32, u8)> = Vec::with_capacity(n_tris * 3);
    let mut orig_normals = Vec::with_capacity(n_tris);
    let mut orig_areas = Vec::with_capacity(n_tris);

    for (ti, t) in tris.iter().enumerate() {
        let p = t.verts.map(|vi| orig_positions[vi]);
        let n_raw = cross(sub64(p[1], p[0]), sub64(p[2], p[0]));
        let area2 = norm64(n_raw);
        let normal = if area2 > 1e-14 {
            scale64(n_raw, 1.0 / area2)
        } else {
            [0.0, 0.0, 1.0]
        };
        orig_normals.push(normal);
        orig_areas.push(area2);
        for k in 0..3 {
            let a = t.verts[k];
            let b = t.verts[(k + 1) % 3];
            vtri_deg[a] += 1;
            edge_entries.push((pack_edge(a, b), ti as u32, k as u8));
        }
    }
    let mut vtri_offsets = vec![0u32; n_verts + 1];
    let mut vtri_total = 0u32;
    for vi in 0..n_verts {
        vtri_offsets[vi] = vtri_total;
        vtri_total += vtri_deg[vi];
    }
    vtri_offsets[n_verts] = vtri_total;
    let mut vtri_data = vec![0u32; vtri_total as usize];
    let mut vtri_cursor = vtri_offsets[..n_verts].to_vec();
    for (ti, t) in tris.iter().enumerate() {
        for &a in &t.verts {
            let pos = vtri_cursor[a] as usize;
            vtri_data[pos] = ti as u32;
            vtri_cursor[a] += 1;
        }
    }

    // Sort edge entries by canonical edge key, then triangle index, then corner index.
    edge_entries.sort_unstable();

    // Identify pinned vertices, build flat CSR neighbor lists (sorted ascending per vertex),
    // and score every valid interior manifold shared edge as a potential quad merge.
    let mut pinned = vec![false; n_verts];
    let mut nbr_deg = vec![0u32; n_verts];
    let mut unique_edges: Vec<(u32, u32)> = Vec::with_capacity(edge_entries.len() / 2 + 1);
    let sharp_cos_limit = max_dihedral_deg.to_radians().cos();

    let mut candidates: Vec<QuadCandidate> = Vec::with_capacity(edge_entries.len() / 2 + 1);
    let mut edge_to_cand =
        crate::fast_hash::map_with_capacity::<u64, u32>(edge_entries.len() / 2 + 1);

    // Solve smooth 4-RoSy principal-curvature cross-field for curvature-aligned quad pairing
    // and tangential edge-loop regularization.
    let tri_indices: Vec<[usize; 3]> = tris.iter().map(|t| t.verts).collect();
    let cross_field = compute_cross_field(&orig_positions, &tri_indices, cross_field_iterations);

    {
        let mut i = 0usize;
        while i < edge_entries.len() {
            let ek_u64 = edge_entries[i].0;
            let start = i;
            i += 1;
            while i < edge_entries.len() && edge_entries[i].0 == ek_u64 {
                i += 1;
            }
            let ek = unpack_edge(ek_u64);
            let a = ek[0];
            let b = ek[1];
            unique_edges.push((a as u32, b as u32));
            nbr_deg[a] += 1;
            nbr_deg[b] += 1;

            let inc_len = i - start;
            let edge_meta = orig_edge_meta.get(&ek_u64).copied();
            if inc_len != 2 {
                pinned[a] = true;
                pinned[b] = true;
                continue;
            }
            if let Some((crease, _)) = edge_meta
                && crease > 0.0
            {
                pinned[a] = true;
                pinned[b] = true;
            } else {
                let n0 = orig_normals[edge_entries[start].1 as usize];
                let n1 = orig_normals[edge_entries[start + 1].1 as usize];
                if dot(n0, n1) < sharp_cos_limit {
                    pinned[a] = true;
                    pinned[b] = true;
                }
            }

            // Do not dissolve explicit hard creases or UV seams.
            if let Some((crease, seam)) = edge_meta
                && (crease > 0.0 || seam)
            {
                continue;
            }

            let (_, t0_u32, c0_u_u8) = edge_entries[start];
            let (_, t1_u32, c1_a_u8) = edge_entries[start + 1];
            let t0 = t0_u32 as usize;
            let t1 = t1_u32 as usize;
            if t0 == t1 {
                continue;
            }
            let c0_u = c0_u_u8 as usize;
            let c0_v = (c0_u + 1) % 3;
            let c0_w = (c0_u + 2) % 3;
            let c1_a = c1_a_u8 as usize;
            let c1_b = (c1_a + 1) % 3;
            let c1_w = (c1_a + 2) % 3;

            let rec0 = &tris[t0];
            let rec1 = &tris[t1];
            if rec0.material != rec1.material || rec0.shading != rec1.shading {
                continue;
            }
            let u = rec0.verts[c0_u];
            let v = rec0.verts[c0_v];
            let w0 = rec0.verts[c0_w];
            let w1 = rec1.verts[c1_w];

            // Require opposite orientation on shared edge: t0 has u->v, t1 must have v->u.
            if rec1.verts[c1_a] != v || rec1.verts[c1_b] != u {
                continue;
            }
            // Distinct 4 corners.
            if w0 == w1 || w0 == u || w0 == v || w1 == u || w1 == v {
                continue;
            }

            // Verify attribute continuity across the dissolved diagonal (u, v).
            if !uv_close(rec0.uv0[c0_u], rec1.uv0[c1_b])
                || !uv_close(rec0.uv0[c0_v], rec1.uv0[c1_a])
            {
                continue;
            }
            let quad_uv1 = match (rec0.uv1, rec1.uv1) {
                (Some(ua), Some(ub)) => {
                    if !uv_close(ua[c0_u], ub[c1_b]) || !uv_close(ua[c0_v], ub[c1_a]) {
                        continue;
                    }
                    Some([ua[c0_u], ub[c1_w], ua[c0_v], ua[c0_w]])
                }
                (None, None) => None,
                _ => continue,
            };
            let quad_colors = match (rec0.colors, rec1.colors) {
                (Some(ca), Some(cb)) => {
                    if !rgba_close(ca[c0_u], cb[c1_b]) || !rgba_close(ca[c0_v], cb[c1_a]) {
                        continue;
                    }
                    Some([ca[c0_u], cb[c1_w], ca[c0_v], ca[c0_w]])
                }
                (None, None) => None,
                _ => continue,
            };

            let quad_verts = [u, w1, v, w0];
            let quad_uv0 = [
                rec0.uv0[c0_u],
                rec1.uv0[c1_w],
                rec0.uv0[c0_v],
                rec0.uv0[c0_w],
            ];
            let p = quad_verts.map(|vi| orig_positions[vi]);
            let Some((geom_score, _, _)) = evaluate_quad_geometry(p, max_dihedral_deg) else {
                continue;
            };
            let score = if cross_field_weight > 0.0 {
                let field_align =
                    quad_cross_field_alignment(quad_verts, &orig_positions, &cross_field);
                let diag_align = edge_cross_field_alignment(u, v, &orig_positions, &cross_field);
                let combined_field =
                    (0.70 * field_align + 0.30 * (1.0 - diag_align)).clamp(0.0, 1.0);
                let mean_conf = 0.25
                    * quad_verts
                        .iter()
                        .map(|&vi| cross_field.confidence[vi])
                        .sum::<f64>();
                let eff_w = (cross_field_weight * (0.25 + 0.75 * mean_conf)).clamp(0.0, 0.75);
                ((1.0 - eff_w) * geom_score + eff_w * combined_field).clamp(1e-6, 1.0)
            } else {
                geom_score
            };

            let cand_idx = candidates.len() as u32;
            edge_to_cand.insert(ek_u64, cand_idx);
            candidates.push(QuadCandidate {
                t0,
                t1,
                quad_verts,
                quad_uv0,
                quad_uv1,
                quad_colors,
                material: rec0.material,
                shading: rec0.shading,
                score,
            });
        }
    }

    // Build flat CSR neighbors sorted in ascending vertex order (bit-exact with BTreeSet).
    let mut nbr_offsets = vec![0u32; n_verts + 1];
    let mut nbr_total = 0u32;
    for vi in 0..n_verts {
        nbr_offsets[vi] = nbr_total;
        nbr_total += nbr_deg[vi];
    }
    nbr_offsets[n_verts] = nbr_total;
    let mut nbr_data = vec![0u32; nbr_total as usize];
    let mut nbr_cursor = nbr_offsets[..n_verts].to_vec();
    for (a, b) in unique_edges {
        let pa = nbr_cursor[a as usize] as usize;
        nbr_data[pa] = b;
        nbr_cursor[a as usize] += 1;
        let pb = nbr_cursor[b as usize] as usize;
        nbr_data[pb] = a;
        nbr_cursor[b as usize] += 1;
    }
    let mut nbr_lens = vec![0u32; n_verts];
    for vi in 0..n_verts {
        let s = nbr_offsets[vi] as usize;
        let e = nbr_offsets[vi + 1] as usize;
        let slice = &mut nbr_data[s..e];
        if slice.len() > 1 {
            slice.sort_unstable();
            let mut w = 1usize;
            for r in 1..slice.len() {
                if slice[r] != slice[w - 1] {
                    slice[w] = slice[r];
                    w += 1;
                }
            }
            nbr_lens[vi] = w as u32;
        } else {
            nbr_lens[vi] = slice.len() as u32;
        }
    }

    let (mirror_v, _sym_tol) = if preserve_symmetry_x {
        build_x_mirror_map(&orig_positions)
    } else {
        (vec![None; n_verts], 1e-4)
    };

    // Build deterministic priority list: `(-quantized_score, canonical_key, edge_key, cand_idx, mirror_idx)`.
    // When `preserve_symmetry_x` is enabled and a mirror candidate exists, average their scores
    // and order by `min(ek, mirror_ek)` so (+X, -X) pairs are matched identically!
    type RankedCandidate = (i64, [usize; 2], [usize; 2], u32, u32);
    let mut ranked: Vec<RankedCandidate> = Vec::with_capacity(candidates.len());
    for (cand_idx, cand) in candidates.iter().enumerate() {
        let ek = canon_edge(cand.quad_verts[0], cand.quad_verts[2]);
        let mut effective_score = cand.score;
        let mut group_key = ek;
        let mut mirror_idx = u32::MAX;
        if preserve_symmetry_x && let (Some(ma), Some(mb)) = (mirror_v[ek[0]], mirror_v[ek[1]]) {
            let mek = canon_edge(ma, mb);
            if mek != ek
                && let Some(&midx) = edge_to_cand.get(&pack_edge(mek[0], mek[1]))
            {
                let mcand = &candidates[midx as usize];
                effective_score = 0.5 * (cand.score + mcand.score);
                group_key = ek.min(mek);
                mirror_idx = midx;
            }
        }
        let q_score = (effective_score * 1_000_000.0).round() as i64;
        ranked.push((-q_score, group_key, ek, cand_idx as u32, mirror_idx));
    }
    ranked.sort_unstable_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));

    // Greedy disjoint matching (with symmetric pair coupling, zero map lookups).
    let mut used_tri = vec![false; n_tris];
    let mut tentative_quads: Vec<TentativeQuad> = Vec::new();
    for (_, _, _, cand_idx, mirror_idx) in ranked {
        let cand = &candidates[cand_idx as usize];
        if used_tri[cand.t0] || used_tri[cand.t1] {
            continue;
        }
        // Check symmetric mirror partner when enabled.
        if mirror_idx != u32::MAX {
            let mcand = &candidates[mirror_idx as usize];
            if !used_tri[mcand.t0]
                && !used_tri[mcand.t1]
                && mcand.t0 != cand.t0
                && mcand.t0 != cand.t1
                && mcand.t1 != cand.t0
                && mcand.t1 != cand.t1
            {
                used_tri[cand.t0] = true;
                used_tri[cand.t1] = true;
                used_tri[mcand.t0] = true;
                used_tri[mcand.t1] = true;
                for c in [cand, mcand] {
                    tentative_quads.push(TentativeQuad {
                        t0: c.t0,
                        t1: c.t1,
                        verts: c.quad_verts,
                        uv0: c.quad_uv0,
                        uv1: c.quad_uv1,
                        colors: c.quad_colors,
                        material: c.material,
                        shading: c.shading,
                    });
                }
                continue;
            }
        }

        used_tri[cand.t0] = true;
        used_tri[cand.t1] = true;
        tentative_quads.push(TentativeQuad {
            t0: cand.t0,
            t1: cand.t1,
            verts: cand.quad_verts,
            uv0: cand.quad_uv0,
            uv1: cand.quad_uv1,
            colors: cand.quad_colors,
            material: cand.material,
            shading: cand.shading,
        });
    }

    let unpaired_tris: Vec<usize> = (0..n_tris).filter(|&ti| !used_tri[ti]).collect();

    // Iterative local coplanarity projection + gentle Taubin smoothing.
    let mut positions = orig_positions.clone();
    let mut disp = vec![[0.0f64; 3]; n_verts];
    let mut visited = vec![false; n_verts];

    let run_coplanarity_passes = |positions: &mut [[f64; 3]],
                                  passes: usize,
                                  strength: f64,
                                  disp: &mut [[f64; 3]],
                                  visited: &mut [bool]| {
        if passes == 0 || strength <= 0.0 || tentative_quads.is_empty() {
            return;
        }
        let step = 0.42 * strength;
        let mut acc = vec![[0.0f64; 3]; n_verts];
        let mut counts = vec![0u32; n_verts];
        for _ in 0..passes {
            acc.fill([0.0; 3]);
            counts.fill(0);
            for q in &tentative_quads {
                let p = q.verts.map(|vi| positions[vi]);
                let centroid = [
                    0.25 * (p[0][0] + p[1][0] + p[2][0] + p[3][0]),
                    0.25 * (p[0][1] + p[1][1] + p[2][1] + p[3][1]),
                    0.25 * (p[0][2] + p[1][2] + p[2][2] + p[3][2]),
                ];
                let Some(n) = unit64(cross(sub64(p[2], p[0]), sub64(p[3], p[1]))) else {
                    continue;
                };
                for (k, &vi) in q.verts.iter().enumerate() {
                    let signed_dist = dot(sub64(p[k], centroid), n);
                    acc[vi] = add64(acc[vi], scale64(n, -signed_dist));
                    counts[vi] += 1;
                }
            }
            for vi in 0..n_verts {
                disp[vi] = if counts[vi] > 0 {
                    scale64(acc[vi], step / f64::from(counts[vi]))
                } else {
                    [0.0; 3]
                };
            }
            apply_guarded_displacements(
                positions,
                disp,
                &pinned,
                &mirror_v,
                preserve_symmetry_x,
                &tris,
                &orig_normals,
                &orig_areas,
                &vtri_offsets,
                &vtri_data,
                visited,
            );
        }
    };

    if planarity_flatten > 0.0 {
        run_coplanarity_passes(
            &mut positions,
            5,
            planarity_flatten,
            &mut disp,
            &mut visited,
        );
    }

    // Gentle flip-guarded cross-field tangential edge-loop regularization: nudge interior quad
    // vertices in their tangent planes so quad boundary edges flow smoothly along the 4-RoSy field.
    if cross_field_weight > 0.0 && !tentative_quads.is_empty() {
        let mut quad_edges: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); n_verts];
        for q in &tentative_quads {
            for k in 0..4 {
                let a = q.verts[k];
                let b = q.verts[(k + 1) % 4];
                quad_edges[a].insert(b);
                quad_edges[b].insert(a);
            }
        }
        let step = 0.14 * cross_field_weight;
        for _ in 0..2 {
            let mut disp = vec![[0.0f64; 3]; n_verts];
            for vi in 0..n_verts {
                if pinned[vi] || quad_edges[vi].is_empty() {
                    continue;
                }
                let n = cross_field.normals[vi];
                let u = cross_field.tangents_u[vi];
                let v = cross_field.tangents_v[vi];
                let mut acc = [0.0f64; 3];
                let mut cnt = 0usize;
                for &nb in &quad_edges[vi] {
                    let e = sub64(positions[nb], positions[vi]);
                    let e_t = sub64(e, scale64(n, dot(e, n)));
                    let Some(e_dir) = unit64(e_t) else {
                        continue;
                    };
                    let len = norm64(e_t);
                    let du = dot(e_dir, u);
                    let dv = dot(e_dir, v);
                    let target_axis = if du.abs() >= dv.abs() {
                        if du >= 0.0 { u } else { scale64(u, -1.0) }
                    } else if dv >= 0.0 {
                        v
                    } else {
                        scale64(v, -1.0)
                    };
                    // Desired neighbor position along snapped cross-field axis => move `vi` halfway
                    // toward `positions[nb] - len * target_axis`.
                    let ideal_vi = sub64(positions[nb], scale64(target_axis, len));
                    let delta = sub64(ideal_vi, positions[vi]);
                    let delta_t = sub64(delta, scale64(n, dot(delta, n)));
                    acc = add64(acc, delta_t);
                    cnt += 1;
                }
                if cnt > 0 {
                    disp[vi] = scale64(acc, step / cnt as f64);
                }
            }
            apply_guarded_displacements(
                &mut positions,
                &disp,
                &pinned,
                &mirror_v,
                preserve_symmetry_x,
                &tris,
                &orig_normals,
                &orig_areas,
                &vtri_offsets,
                &vtri_data,
                &mut visited,
            );
        }
    }

    if smooth_iterations > 0 {
        // Gentle volume-preserving Taubin smoothing (lambda = 0.22, mu = -0.23).
        for _ in 0..smooth_iterations {
            for factor in [0.22_f64, -0.23_f64] {
                for vi in 0..n_verts {
                    let len = nbr_lens[vi] as usize;
                    if pinned[vi] || len == 0 {
                        disp[vi] = [0.0; 3];
                        continue;
                    }
                    let s = nbr_offsets[vi] as usize;
                    let mut avg = [0.0f64; 3];
                    for &nb in &nbr_data[s..s + len] {
                        avg = add64(avg, positions[nb as usize]);
                    }
                    let inv = 1.0 / len as f64;
                    let delta = sub64(scale64(avg, inv), positions[vi]);
                    disp[vi] = scale64(delta, factor);
                }
                apply_guarded_displacements(
                    &mut positions,
                    &disp,
                    &pinned,
                    &mirror_v,
                    preserve_symmetry_x,
                    &tris,
                    &orig_normals,
                    &orig_areas,
                    &vtri_offsets,
                    &vtri_data,
                    &mut visited,
                );
            }
        }
        if planarity_flatten > 0.0 {
            run_coplanarity_passes(
                &mut positions,
                2,
                planarity_flatten,
                &mut disp,
                &mut visited,
            );
        }
    }

    // Build and strictly validate candidate mesh, with targeted intersection rollback and safe fallback.
    let (mesh, quad_count, triangle_count, mean_quad_quality) = {
        let attempt1 = build_retopo_mesh(
            &positions,
            &tris,
            &tentative_quads,
            &unpaired_tris,
            &orig_edge_meta,
            max_dihedral_deg,
            preserve_symmetry_x,
            &mirror_v,
        )?;
        match validate(&attempt1.0) {
            Ok(()) => attempt1,
            Err(ModelError::Intersection { diagnostics, .. }) => {
                // Revert vertices of intersecting faces (+ their 1-ring + mirrors) to original positions.
                let vid_to_idx =
                    crate::fast_hash::VertexLookup::from_vertices(&attempt1.0.vertices);
                let mut revert = vec![false; n_verts];
                for diag in &diagnostics {
                    for fid in diag.faces {
                        if let Some(f) = attempt1.0.faces.get(&fid) {
                            for &vid in &f.vertices {
                                if let Some(idx_u32) = vid_to_idx.get(vid) {
                                    let idx = idx_u32 as usize;
                                    revert[idx] = true;
                                    let s = nbr_offsets[idx] as usize;
                                    for &nb in &nbr_data[s..s + nbr_lens[idx] as usize] {
                                        revert[nb as usize] = true;
                                    }
                                    if let Some(mv) = mirror_v[idx] {
                                        revert[mv] = true;
                                        let ms = nbr_offsets[mv] as usize;
                                        for &nb in &nbr_data[ms..ms + nbr_lens[mv] as usize] {
                                            revert[nb as usize] = true;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                let mut repaired_positions = positions.clone();
                for vi in 0..n_verts {
                    if revert[vi] {
                        repaired_positions[vi] = orig_positions[vi];
                    }
                }
                let attempt2 = build_retopo_mesh(
                    &repaired_positions,
                    &tris,
                    &tentative_quads,
                    &unpaired_tris,
                    &orig_edge_meta,
                    max_dihedral_deg,
                    preserve_symmetry_x,
                    &mirror_v,
                )?;
                if validate(&attempt2.0).is_ok() {
                    attempt2
                } else {
                    let fallback = build_retopo_mesh(
                        &orig_positions,
                        &tris,
                        &tentative_quads,
                        &unpaired_tris,
                        &orig_edge_meta,
                        max_dihedral_deg,
                        preserve_symmetry_x,
                        &mirror_v,
                    )?;
                    validate(&fallback.0)?;
                    fallback
                }
            }
            Err(_) => {
                let fallback = build_retopo_mesh(
                    &orig_positions,
                    &tris,
                    &tentative_quads,
                    &unpaired_tris,
                    &orig_edge_meta,
                    max_dihedral_deg,
                    preserve_symmetry_x,
                    &mirror_v,
                )?;
                validate(&fallback.0)?;
                fallback
            }
        }
    };

    let output_faces = mesh.faces.len();
    let quad_ratio = if output_faces > 0 {
        quad_count as f64 / output_faces as f64
    } else {
        0.0
    };

    // Measure final 4-RoSy cross-field alignment across all emitted quads on the validated mesh.
    let field_alignment_score = if quad_count > 0 {
        let out_field = compute_mesh_cross_field(&mesh, cross_field_iterations.max(8))?;
        let out_vid_to_idx: BTreeMap<VertexId, usize> = mesh
            .vertices
            .keys()
            .enumerate()
            .map(|(i, &vid)| (vid, i))
            .collect();
        let out_pos: Vec<[f64; 3]> = mesh.vertices.values().map(|p| p.map(f64::from)).collect();
        let mut align_sum = 0.0f64;
        let mut align_cnt = 0usize;
        for f in mesh.faces.values() {
            if f.vertices.len() == 4 {
                let qv = [
                    out_vid_to_idx[&f.vertices[0]],
                    out_vid_to_idx[&f.vertices[1]],
                    out_vid_to_idx[&f.vertices[2]],
                    out_vid_to_idx[&f.vertices[3]],
                ];
                align_sum += quad_cross_field_alignment(qv, &out_pos, &out_field);
                align_cnt += 1;
            }
        }
        if align_cnt > 0 {
            align_sum / align_cnt as f64
        } else {
            0.0
        }
    } else {
        0.0
    };

    Ok(QuadRetopoResult {
        mesh,
        input_faces,
        output_faces,
        quad_count,
        triangle_count,
        quad_ratio,
        mean_quad_quality,
        field_alignment_score,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::character_base::{
        CharacterArchetype, CharacterBaseOptions, build_character_base,
    };

    fn is_closed_manifold(mesh: &PolyMesh) -> bool {
        let Ok(t) = triangulate(mesh) else {
            return false;
        };
        let mut counts: BTreeMap<[u32; 2], (u32, u32)> = BTreeMap::new();
        for tri in &t.mesh.triangles {
            for k in 0..3 {
                let a = tri[k];
                let b = tri[(k + 1) % 3];
                let ek = [a.min(b), a.max(b)];
                let entry = counts.entry(ek).or_insert((0, 0));
                if a < b {
                    entry.0 += 1;
                } else {
                    entry.1 += 1;
                }
            }
        }
        !counts.is_empty() && counts.values().all(|&(f, r)| f == 1 && r == 1)
    }

    fn measure_x_symmetry_error(mesh: &PolyMesh) -> f64 {
        let pts: Vec<[f64; 3]> = mesh.vertices.values().map(|p| p.map(f64::from)).collect();
        let mut total = 0.0;
        for &p in &pts {
            let target = [-p[0], p[1], p[2]];
            let best_sq = pts
                .iter()
                .map(|&q| {
                    let d = sub64(q, target);
                    dot(d, d)
                })
                .fold(f64::INFINITY, f64::min);
            total += best_sq.sqrt();
        }
        total / pts.len().max(1) as f64
    }

    #[test]
    fn quad_retopo_subdivided_organic_pod_achieves_clean_validated_quads() {
        // Build a triangulated organic icosphere pod.
        let (_, sphere) = plan_and_evaluate(
            &PolyMesh::default(),
            &Operation::Game(GameOperation::Create {
                surface: Surface::Icosphere {
                    radius: 0.6,
                    subdivisions: 2,
                },
                origin: [0.0, 0.0, 0.6],
                material: 0,
            }),
        )
        .unwrap();

        let opts = QuadRetopoOptions::default();
        let t0 = std::time::Instant::now();
        let res = quad_retopo_mesh(&sphere, &opts).unwrap();
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
        validate(&res.mesh).unwrap();
        eprintln!(
            "[quad_retopo pod] in={} out={} quads={} tris={} ratio={:.3} quality={:.3} time={:.2}ms",
            res.input_faces,
            res.output_faces,
            res.quad_count,
            res.triangle_count,
            res.quad_ratio,
            res.mean_quad_quality,
            elapsed_ms
        );

        assert!(
            res.quad_count > 0,
            "expected quads > 0, got {}",
            res.quad_count
        );
        assert!(
            res.quad_ratio > 0.35,
            "expected quad_ratio > 0.35 on organic pod, got {:.3} ({} quads, {} tris)",
            res.quad_ratio,
            res.quad_count,
            res.triangle_count
        );
        assert_eq!(res.output_faces, res.quad_count + res.triangle_count);
        assert!(res.mean_quad_quality > 0.50);
        assert!(is_closed_manifold(&res.mesh));

        // Verify strict determinism across repeated runs.
        let res2 = quad_retopo_mesh(&sphere, &opts).unwrap();
        assert_eq!(res, res2);
    }

    #[test]
    fn quad_retopo_heroic_character_base_preserves_manifold_symmetry_and_validates() {
        for res_grid in [22usize, 24usize] {
            let base = build_character_base(&CharacterBaseOptions {
                archetype: CharacterArchetype::Heroic,
                resolution: res_grid,
                ..CharacterBaseOptions::default()
            })
            .unwrap();

            let opts = QuadRetopoOptions::default();
            let t0 = std::time::Instant::now();
            let res = quad_retopo_mesh(&base.mesh, &opts).unwrap();
            let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
            validate(&res.mesh).unwrap();
            let sym_err = measure_x_symmetry_error(&res.mesh);
            eprintln!(
                "[quad_retopo heroic res={res_grid}] in={} out={} quads={} tris={} ratio={:.3} quality={:.3} sym_err={:.5} time={:.2}ms",
                res.input_faces,
                res.output_faces,
                res.quad_count,
                res.triangle_count,
                res.quad_ratio,
                res.mean_quad_quality,
                sym_err,
                elapsed_ms
            );

            assert!(
                res.quad_count > 0,
                "expected quads > 0 on Heroic character (res={res_grid}), got {}",
                res.quad_count
            );
            assert!(
                res.quad_ratio > 0.35,
                "expected quad_ratio > 0.35 on Heroic character (res={res_grid}), got {:.3} ({} quads, {} tris)",
                res.quad_ratio,
                res.quad_count,
                res.triangle_count
            );
            assert!(
                res.output_faces < res.input_faces,
                "quad merging should reduce face count ({} -> {})",
                res.input_faces,
                res.output_faces
            );
            assert!(
                res.mean_quad_quality > 0.55,
                "mean_quad_quality={:.3}",
                res.mean_quad_quality
            );
            assert!(
                is_closed_manifold(&res.mesh),
                "retopologized character must remain a closed oriented 2-manifold"
            );

            assert!(
                sym_err < 0.015,
                "expected preserved X-symmetry, got mean error {sym_err:.5}"
            );

            // Verify strict determinism.
            let res2 = quad_retopo_mesh(&base.mesh, &opts).unwrap();
            assert_eq!(res.quad_count, res2.quad_count);
            assert_eq!(res.triangle_count, res2.triangle_count);
            assert_eq!(res.mesh, res2.mesh);
        }
    }

    #[test]
    fn quad_retopo_planar_box_emits_strict_planar_quads_without_diagonal() {
        let (_, box_mesh) = plan_and_evaluate(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box {
                size: [1.0, 1.0, 1.0],
            }),
        )
        .unwrap();
        // Subdivide and triangulate implicitly via quad_retopo.
        let res = quad_retopo_mesh(&box_mesh, &QuadRetopoOptions::default()).unwrap();
        validate(&res.mesh).unwrap();
        assert_eq!(res.quad_count, 6);
        assert_eq!(res.triangle_count, 0);
        assert!((res.quad_ratio - 1.0).abs() < 1e-9);
        assert!(
            res.mesh.faces.values().all(|f| f.quad_diagonal.is_none()),
            "strictly planar box quads should not require quad_diagonal"
        );
    }
}
