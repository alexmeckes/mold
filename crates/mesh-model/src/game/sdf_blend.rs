//! Pure-Rust parallel Signed Distance Field (SDF) smooth-blend organic sculptor.
//!
//! Evaluates smooth-blended implicit primitives (`Sphere`, tapered `Capsule`, `Ellipsoid`,
//! `RoundedBox`, `Torus`) on a padded 3D scalar grid in parallel across Z-slices, extracts a
//! guaranteed watertight, closed, orientable 2-manifold triangle mesh via X-symmetric Kuhn
//! 6-tetrahedron Marching Tetrahedra, and optionally applies volume-preserving Taubin smoothing
//! and damped Newton surface projection with automatic validation fallback.

use super::*;

pub use mold_presets::{SdfBoolOp, SdfNode, SdfPrimitiveKind};

/// Parameters controlling [`build_sdf_blend_mesh`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct SdfBlendOptions {
    /// Grid resolution along the longest AABB axis (clamped to `12..=64`).
    pub resolution: usize,
    /// Extra world-space padding around the primitive AABB before the 2-cell exterior margin.
    pub padding: f64,
    /// Number of volume-preserving Taubin smoothing passes (`0..=12`).
    pub smooth_iterations: usize,
    /// Whether to apply damped Newton projection back onto the exact `f(p) = 0` isosurface.
    pub project_to_surface: bool,
    /// Whether to translate the resulting mesh along Z so `min_z == 0.0`.
    pub ground_z: bool,
}

impl Default for SdfBlendOptions {
    fn default() -> Self {
        Self {
            resolution: 28,
            padding: 0.08,
            smooth_iterations: 2,
            project_to_surface: true,
            ground_z: false,
        }
    }
}

/// Output of [`build_sdf_blend_mesh`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct SdfBlendResult {
    pub mesh: PolyMesh,
    pub resolution: usize,
    pub grid_dims: [usize; 3],
    pub vertex_count: usize,
    pub triangle_count: usize,
    pub primitive_count: usize,
    pub node_labels: BTreeMap<String, Vec<FaceId>>,
}

// ============================================================================
// Math & Compiled SDF Primitives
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
fn norm_sq3(v: [f64; 3]) -> f64 {
    dot3(v, v)
}

#[inline]
fn norm3(v: [f64; 3]) -> f64 {
    norm_sq3(v).sqrt()
}

/// Exact commutative C² cubic polynomial smooth minimum.
#[inline]
fn smin(a: f64, b: f64, k: f64) -> f64 {
    if k <= 1e-9 {
        return a.min(b);
    }
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * h * k * (1.0 / 6.0)
}

/// Exact commutative C² cubic polynomial smooth maximum.
#[inline]
fn smax(a: f64, b: f64, k: f64) -> f64 {
    -smin(-a, -b, k)
}

/// Builds `R = Rz * Ry * Rx` from XYZ Euler angles in degrees.
fn euler_xyz_matrix(deg: [f64; 3]) -> [[f64; 3]; 3] {
    let [rx, ry, rz] = deg.map(f64::to_radians);
    let (sx, cx) = rx.sin_cos();
    let (sy, cy) = ry.sin_cos();
    let (sz, cz) = rz.sin_cos();
    [
        [cz * cy, cz * sy * sx - sz * cx, cz * sy * cx + sz * sx],
        [sz * cy, sz * sy * sx + cz * cx, sz * sy * cx - cz * sx],
        [-sy, cy * sx, cy * cx],
    ]
}

#[inline]
fn mat3_mul_vec(m: &[[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

fn mat3_transpose(m: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
    [
        [m[0][0], m[1][0], m[2][0]],
        [m[0][1], m[1][1], m[2][1]],
        [m[0][2], m[1][2], m[2][2]],
    ]
}

#[inline]
fn box_to_box_dist_sq(a_min: [f64; 3], a_max: [f64; 3], b_min: [f64; 3], b_max: [f64; 3]) -> f64 {
    let dx = (a_min[0] - b_max[0]).max(b_min[0] - a_max[0]).max(0.0);
    let dy = (a_min[1] - b_max[1]).max(b_min[1] - a_max[1]).max(0.0);
    let dz = (a_min[2] - b_max[2]).max(b_min[2] - a_max[2]).max(0.0);
    dx * dx + dy * dy + dz * dz
}

#[inline]
fn box_to_point_dist_sq(b_min: [f64; 3], b_max: [f64; 3], p: [f64; 3]) -> f64 {
    let dx = (b_min[0] - p[0]).max(p[0] - b_max[0]).max(0.0);
    let dy = (b_min[1] - p[1]).max(p[1] - b_max[1]).max(0.0);
    let dz = (b_min[2] - p[2]).max(p[2] - b_max[2]).max(0.0);
    dx * dx + dy * dy + dz * dz
}

#[derive(Clone)]
enum CompiledPrim {
    Sphere {
        center: [f64; 3],
        radius: f64,
    },
    CapsuleUniform {
        start: [f64; 3],
        ba: [f64; 3],
        il2: f64,
        radius: f64,
    },
    CapsuleDualSphere {
        start: [f64; 3],
        end: [f64; 3],
        radius_start: f64,
        radius_end: f64,
    },
    CapsuleTapered {
        start: [f64; 3],
        ba: [f64; 3],
        l2: f64,
        il2: f64,
        radius_start: f64,
        radius_end: f64,
        rr: f64,
        a2: f64,
        k_coeff: f64,
    },
    Ellipsoid {
        center: [f64; 3],
        inv_rot: [[f64; 3]; 3],
        abs_inv_rot: [[f64; 3]; 3],
        inv_radii: [f64; 3],
        inv_radii_sq: [f64; 3],
        min_radius: f64,
        max_radius: f64,
        inv_ratio: f64,
    },
    RoundedBox {
        center: [f64; 3],
        inv_rot: [[f64; 3]; 3],
        inner_extents: [f64; 3],
        radius: f64,
    },
    Torus {
        center: [f64; 3],
        axis: [f64; 3],
        major_radius: f64,
        minor_radius: f64,
    },
}

impl CompiledPrim {
    #[inline]
    fn eval(&self, p: [f64; 3]) -> f64 {
        match *self {
            Self::Sphere { center, radius } => norm3(sub3(p, center)) - radius,
            Self::CapsuleUniform {
                start,
                ba,
                il2,
                radius,
            } => {
                let pa = sub3(p, start);
                let h = (dot3(pa, ba) * il2).clamp(0.0, 1.0);
                norm3(sub3(pa, scale3(ba, h))) - radius
            }
            Self::CapsuleDualSphere {
                start,
                end,
                radius_start,
                radius_end,
            } => {
                let d0 = norm3(sub3(p, start)) - radius_start;
                let d1 = norm3(sub3(p, end)) - radius_end;
                d0.min(d1)
            }
            Self::CapsuleTapered {
                start,
                ba,
                l2,
                il2,
                radius_start,
                radius_end,
                rr,
                a2,
                k_coeff,
            } => {
                let pa = sub3(p, start);
                let y = dot3(pa, ba);
                let z = y - l2;
                let x2 = norm_sq3(sub3(scale3(pa, l2), scale3(ba, y)));
                let y2 = y * y * l2;
                let z2 = z * z * l2;
                let k = k_coeff * x2;
                if z.signum() * a2 * z2 > k {
                    return (x2 + z2).sqrt() * il2 - radius_end;
                }
                if y.signum() * a2 * y2 < k {
                    return (x2 + y2).sqrt() * il2 - radius_start;
                }
                ((x2 * a2 * il2).sqrt() + y * rr) * il2 - radius_start
            }
            Self::Ellipsoid {
                center,
                inv_rot,
                inv_radii,
                inv_radii_sq,
                min_radius,
                ..
            } => {
                let q = mat3_mul_vec(&inv_rot, sub3(p, center));
                let k0 = norm3([
                    q[0] * inv_radii[0],
                    q[1] * inv_radii[1],
                    q[2] * inv_radii[2],
                ]);
                if k0 <= 1e-12 {
                    return -min_radius;
                }
                let k1 = norm3([
                    q[0] * inv_radii_sq[0],
                    q[1] * inv_radii_sq[1],
                    q[2] * inv_radii_sq[2],
                ]);
                k0 * (k0 - 1.0) / k1
            }
            Self::RoundedBox {
                center,
                inv_rot,
                inner_extents,
                radius,
            } => {
                let q = mat3_mul_vec(&inv_rot, sub3(p, center));
                let d = [
                    q[0].abs() - inner_extents[0],
                    q[1].abs() - inner_extents[1],
                    q[2].abs() - inner_extents[2],
                ];
                let outside = norm3([d[0].max(0.0), d[1].max(0.0), d[2].max(0.0)]);
                let inside = d[0].max(d[1]).max(d[2]).min(0.0);
                outside + inside - radius
            }
            Self::Torus {
                center,
                axis,
                major_radius,
                minor_radius,
            } => {
                let d = sub3(p, center);
                let z = dot3(d, axis);
                let r_xy = (norm_sq3(d) - z * z).max(0.0).sqrt();
                let qx = r_xy - major_radius;
                (qx * qx + z * z).sqrt() - minor_radius
            }
        }
    }
}

#[derive(Clone)]
struct CompiledNode {
    prim: CompiledPrim,
    aabb_min: [f64; 3],
    aabb_max: [f64; 3],
    op: SdfBoolOp,
    blend_radius: f64,
    mirror_x: bool,
    label: Option<String>,
}

impl CompiledNode {
    /// Returns a mathematically guaranteed lower bound on `self.prim.eval(p)` for all `p`
    /// in `[b_min, b_max]`, or `f64::NEG_INFINITY` if the box may overlap the primitive.
    #[inline]
    fn prim_lower_bound_box(&self, b_min: [f64; 3], b_max: [f64; 3]) -> f64 {
        match self.prim {
            CompiledPrim::Sphere { center, radius } => {
                let d2 = box_to_point_dist_sq(b_min, b_max, center);
                if d2 > radius * radius {
                    d2.sqrt() - radius
                } else {
                    f64::NEG_INFINITY
                }
            }
            CompiledPrim::Ellipsoid {
                center,
                inv_rot,
                abs_inv_rot,
                inv_radii,
                min_radius,
                ..
            } => {
                let cb = [
                    0.5 * (b_min[0] + b_max[0]),
                    0.5 * (b_min[1] + b_max[1]),
                    0.5 * (b_min[2] + b_max[2]),
                ];
                let hb = [
                    0.5 * (b_max[0] - b_min[0]),
                    0.5 * (b_max[1] - b_min[1]),
                    0.5 * (b_max[2] - b_min[2]),
                ];
                let qc = mat3_mul_vec(&inv_rot, sub3(cb, center));
                let qh = mat3_mul_vec(&abs_inv_rot, hb);
                let q_lo = [
                    (qc[0].abs() - qh[0]).max(0.0),
                    (qc[1].abs() - qh[1]).max(0.0),
                    (qc[2].abs() - qh[2]).max(0.0),
                ];
                let k0_min = norm3([
                    q_lo[0] * inv_radii[0],
                    q_lo[1] * inv_radii[1],
                    q_lo[2] * inv_radii[2],
                ]);
                if k0_min > 1.0 {
                    min_radius * (k0_min - 1.0)
                } else {
                    f64::NEG_INFINITY
                }
            }
            _ => {
                let d2 = box_to_box_dist_sq(b_min, b_max, self.aabb_min, self.aabb_max);
                if d2 > 0.0 {
                    d2.sqrt()
                } else {
                    f64::NEG_INFINITY
                }
            }
        }
    }

    /// Fast sqrt-free predicate: returns `true` only when `self.prim.eval(p) > thresh`
    /// is mathematically guaranteed.
    #[inline]
    fn prim_point_exceeds(&self, p: [f64; 3], thresh: f64) -> bool {
        match self.prim {
            CompiledPrim::Sphere { center, radius } => {
                let r_need = radius + thresh.max(0.0);
                norm_sq3(sub3(p, center)) > r_need * r_need
            }
            CompiledPrim::Ellipsoid {
                center,
                max_radius,
                inv_ratio,
                ..
            } => {
                let r_need = max_radius + thresh.max(0.0) * inv_ratio;
                norm_sq3(sub3(p, center)) > r_need * r_need
            }
            _ => {
                let d2 = box_to_point_dist_sq(self.aabb_min, self.aabb_max, p);
                if thresh <= 0.0 {
                    d2 > 0.0
                } else {
                    d2 > thresh * thresh
                }
            }
        }
    }

    #[inline]
    fn eval_node_prim(&self, p: [f64; 3]) -> f64 {
        let d = self.prim.eval(p);
        if self.mirror_x {
            let pm = [-p[0], p[1], p[2]];
            if self.prim_point_exceeds(pm, d + self.blend_radius + 1e-9) {
                return d;
            }
            let dm = self.prim.eval(pm);
            smin(d, dm, self.blend_radius)
        } else {
            d
        }
    }

    #[inline]
    fn eval_nearest_surface_dist_if_better(&self, p: [f64; 3], best_dist: f64) -> f64 {
        let thresh = best_dist + 1e-9;
        let mut best = best_dist;
        if !self.prim_point_exceeds(p, thresh) {
            let d = self.prim.eval(p).abs();
            if d < best {
                best = d;
            }
        }
        if self.mirror_x {
            let pm = [-p[0], p[1], p[2]];
            if !self.prim_point_exceeds(pm, best + 1e-9) {
                let dm = self.prim.eval(pm).abs();
                if dm < best {
                    best = dm;
                }
            }
        }
        best
    }
}

struct CompiledField {
    nodes: Vec<CompiledNode>,
    aabb_min: [f64; 3],
    aabb_max: [f64; 3],
    max_blend: f64,
    is_x_symmetric: bool,
}

impl CompiledField {
    #[inline]
    fn eval(&self, p: [f64; 3]) -> f64 {
        let mut acc = self.nodes[0].eval_node_prim(p);
        let pm = [-p[0], p[1], p[2]];
        for node in &self.nodes[1..] {
            let k = node.blend_radius;
            match node.op {
                SdfBoolOp::SmoothUnion => {
                    if !node.mirror_x {
                        if node.prim_point_exceeds(p, acc + k + 1e-9) {
                            continue;
                        }
                        let d = node.prim.eval(p);
                        acc = smin(acc, d, k);
                    } else {
                        let thresh = acc + k * (7.0 / 6.0) + 1e-9;
                        let skip_p = node.prim_point_exceeds(p, thresh);
                        let skip_m = node.prim_point_exceeds(pm, thresh);
                        if skip_p && skip_m {
                            continue;
                        }
                        let d = if skip_p {
                            let dm = node.prim.eval(pm);
                            if dm > thresh {
                                continue;
                            }
                            if node.prim_point_exceeds(p, dm + k + 1e-9) {
                                dm
                            } else {
                                smin(node.prim.eval(p), dm, k)
                            }
                        } else {
                            let dp = node.prim.eval(p);
                            if skip_m && dp > thresh {
                                continue;
                            }
                            if node.prim_point_exceeds(pm, dp + k + 1e-9) {
                                dp
                            } else {
                                smin(dp, node.prim.eval(pm), k)
                            }
                        };
                        acc = smin(acc, d, k);
                    }
                }
                SdfBoolOp::SmoothSubtract => {
                    if !node.mirror_x {
                        if node.prim_point_exceeds(p, -acc + k + 1e-9) {
                            continue;
                        }
                        let d = node.prim.eval(p);
                        acc = smax(acc, -d, k);
                    } else {
                        let thresh = -acc + k * (7.0 / 6.0) + 1e-9;
                        if node.prim_point_exceeds(p, thresh) && node.prim_point_exceeds(pm, thresh)
                        {
                            continue;
                        }
                        let d = node.eval_node_prim(p);
                        acc = smax(acc, -d, k);
                    }
                }
                SdfBoolOp::SmoothIntersect => {
                    let d = node.eval_node_prim(p);
                    acc = smax(acc, d, k);
                }
            }
        }
        acc
    }

    #[inline]
    fn gradient(&self, p: [f64; 3], eps: f64) -> [f64; 3] {
        let inv = 0.5 / eps;
        let gx = (self.eval([p[0] + eps, p[1], p[2]]) - self.eval([p[0] - eps, p[1], p[2]])) * inv;
        let gy = (self.eval([p[0], p[1] + eps, p[2]]) - self.eval([p[0], p[1] - eps, p[2]])) * inv;
        let gz = (self.eval([p[0], p[1], p[2] + eps]) - self.eval([p[0], p[1], p[2] - eps])) * inv;
        [gx, gy, gz]
    }
}

fn check_finite3(v: [f64; 3], msg: &str) -> Result<(), ModelError> {
    if v.iter().any(|x| !x.is_finite()) {
        return Err(invalid(msg));
    }
    Ok(())
}

fn expand_aabb(min: &mut [f64; 3], max: &mut [f64; 3], lo: [f64; 3], hi: [f64; 3]) {
    for k in 0..3 {
        min[k] = min[k].min(lo[k]);
        max[k] = max[k].max(hi[k]);
    }
}

fn rotated_box_half_extents(rot: &[[f64; 3]; 3], half: [f64; 3]) -> [f64; 3] {
    [
        rot[0][0].abs() * half[0] + rot[0][1].abs() * half[1] + rot[0][2].abs() * half[2],
        rot[1][0].abs() * half[0] + rot[1][1].abs() * half[1] + rot[1][2].abs() * half[2],
        rot[2][0].abs() * half[0] + rot[2][1].abs() * half[1] + rot[2][2].abs() * half[2],
    ]
}

fn compile_field(nodes: &[SdfNode]) -> Result<CompiledField, ModelError> {
    if nodes.is_empty() {
        return Err(invalid("sdf_blend requires at least one SdfNode"));
    }
    if nodes.len() > 2048 {
        return Err(unsupported("sdf_blend supports at most 2048 nodes"));
    }
    if nodes[0].op != SdfBoolOp::SmoothUnion {
        return Err(invalid(
            "sdf_blend first node must use SdfBoolOp::SmoothUnion",
        ));
    }

    let mut compiled = Vec::with_capacity(nodes.len());
    let mut aabb_min = [f64::INFINITY; 3];
    let mut aabb_max = [f64::NEG_INFINITY; 3];
    let mut max_blend = 0.0_f64;
    let mut all_x_symmetric = true;

    for node in nodes {
        if !node.blend_radius.is_finite() || node.blend_radius < 0.0 {
            return Err(invalid(
                "sdf_blend blend_radius must be finite and nonnegative",
            ));
        }
        max_blend = max_blend.max(node.blend_radius);

        let (prim, lo, hi, prim_self_x_sym) = match &node.kind {
            SdfPrimitiveKind::Sphere { center, radius } => {
                check_finite3(*center, "sdf Sphere center must be finite")?;
                if !radius.is_finite() || *radius <= 0.0 {
                    return Err(invalid("sdf Sphere radius must be finite and > 0"));
                }
                let r = *radius;
                (
                    CompiledPrim::Sphere {
                        center: *center,
                        radius: r,
                    },
                    [center[0] - r, center[1] - r, center[2] - r],
                    [center[0] + r, center[1] + r, center[2] + r],
                    center[0].abs() <= 1e-9,
                )
            }
            SdfPrimitiveKind::Capsule {
                start,
                end,
                radius_start,
                radius_end,
            } => {
                check_finite3(*start, "sdf Capsule start must be finite")?;
                check_finite3(*end, "sdf Capsule end must be finite")?;
                if !radius_start.is_finite()
                    || *radius_start <= 0.0
                    || !radius_end.is_finite()
                    || *radius_end <= 0.0
                {
                    return Err(invalid("sdf Capsule radii must be finite and > 0"));
                }
                let ba = sub3(*end, *start);
                let l2 = norm_sq3(ba);
                let il2 = if l2 > 1e-18 { 1.0 / l2 } else { 0.0 };
                let rr = *radius_start - *radius_end;
                let a2 = l2 - rr * rr;
                let lo = [
                    (start[0] - *radius_start).min(end[0] - *radius_end),
                    (start[1] - *radius_start).min(end[1] - *radius_end),
                    (start[2] - *radius_start).min(end[2] - *radius_end),
                ];
                let hi = [
                    (start[0] + *radius_start).max(end[0] + *radius_end),
                    (start[1] + *radius_start).max(end[1] + *radius_end),
                    (start[2] + *radius_start).max(end[2] + *radius_end),
                ];
                let self_sym = start[0].abs() <= 1e-9 && end[0].abs() <= 1e-9;
                let prim = if l2 <= 1e-18 {
                    CompiledPrim::Sphere {
                        center: *start,
                        radius: radius_start.max(*radius_end),
                    }
                } else if rr.abs() <= 1e-12 {
                    CompiledPrim::CapsuleUniform {
                        start: *start,
                        ba,
                        il2,
                        radius: *radius_start,
                    }
                } else if a2 <= 1e-12 {
                    CompiledPrim::CapsuleDualSphere {
                        start: *start,
                        end: *end,
                        radius_start: *radius_start,
                        radius_end: *radius_end,
                    }
                } else {
                    CompiledPrim::CapsuleTapered {
                        start: *start,
                        ba,
                        l2,
                        il2,
                        radius_start: *radius_start,
                        radius_end: *radius_end,
                        rr,
                        a2,
                        k_coeff: rr.signum() * rr * rr,
                    }
                };
                (prim, lo, hi, self_sym)
            }
            SdfPrimitiveKind::Ellipsoid {
                center,
                radii,
                rotation_deg,
            } => {
                check_finite3(*center, "sdf Ellipsoid center must be finite")?;
                check_finite3(*radii, "sdf Ellipsoid radii must be finite")?;
                check_finite3(*rotation_deg, "sdf Ellipsoid rotation_deg must be finite")?;
                if radii.iter().any(|&r| r <= 0.0) {
                    return Err(invalid("sdf Ellipsoid radii must be > 0"));
                }
                let rot = euler_xyz_matrix(*rotation_deg);
                let inv_rot = mat3_transpose(&rot);
                let abs_inv_rot = [
                    [
                        inv_rot[0][0].abs(),
                        inv_rot[0][1].abs(),
                        inv_rot[0][2].abs(),
                    ],
                    [
                        inv_rot[1][0].abs(),
                        inv_rot[1][1].abs(),
                        inv_rot[1][2].abs(),
                    ],
                    [
                        inv_rot[2][0].abs(),
                        inv_rot[2][1].abs(),
                        inv_rot[2][2].abs(),
                    ],
                ];
                let ext = rotated_box_half_extents(&rot, *radii);
                let min_radius = radii[0].min(radii[1]).min(radii[2]);
                let max_radius = radii[0].max(radii[1]).max(radii[2]);
                let self_sym = center[0].abs() <= 1e-9
                    && rotation_deg[1].abs() <= 1e-9
                    && rotation_deg[2].abs() <= 1e-9;
                (
                    CompiledPrim::Ellipsoid {
                        center: *center,
                        inv_rot,
                        abs_inv_rot,
                        inv_radii: [1.0 / radii[0], 1.0 / radii[1], 1.0 / radii[2]],
                        inv_radii_sq: [
                            1.0 / (radii[0] * radii[0]),
                            1.0 / (radii[1] * radii[1]),
                            1.0 / (radii[2] * radii[2]),
                        ],
                        min_radius,
                        max_radius,
                        inv_ratio: max_radius / min_radius,
                    },
                    sub3(*center, ext),
                    add3(*center, ext),
                    self_sym,
                )
            }
            SdfPrimitiveKind::RoundedBox {
                center,
                half_extents,
                radius,
                rotation_deg,
            } => {
                check_finite3(*center, "sdf RoundedBox center must be finite")?;
                check_finite3(*half_extents, "sdf RoundedBox half_extents must be finite")?;
                check_finite3(*rotation_deg, "sdf RoundedBox rotation_deg must be finite")?;
                if half_extents.iter().any(|&h| h <= 0.0) {
                    return Err(invalid("sdf RoundedBox half_extents must be > 0"));
                }
                if !radius.is_finite() || *radius < 0.0 {
                    return Err(invalid("sdf RoundedBox radius must be finite and >= 0"));
                }
                let min_h = half_extents[0].min(half_extents[1]).min(half_extents[2]);
                let clamped_r = radius.min(min_h);
                let inner_extents = [
                    (half_extents[0] - clamped_r).max(0.0),
                    (half_extents[1] - clamped_r).max(0.0),
                    (half_extents[2] - clamped_r).max(0.0),
                ];
                let rot = euler_xyz_matrix(*rotation_deg);
                let inv_rot = mat3_transpose(&rot);
                let ext = rotated_box_half_extents(&rot, *half_extents);
                let self_sym = center[0].abs() <= 1e-9
                    && rotation_deg[1].abs() <= 1e-9
                    && rotation_deg[2].abs() <= 1e-9;
                (
                    CompiledPrim::RoundedBox {
                        center: *center,
                        inv_rot,
                        inner_extents,
                        radius: clamped_r,
                    },
                    sub3(*center, ext),
                    add3(*center, ext),
                    self_sym,
                )
            }
            SdfPrimitiveKind::Torus {
                center,
                major_radius,
                minor_radius,
                axis,
            } => {
                check_finite3(*center, "sdf Torus center must be finite")?;
                check_finite3(*axis, "sdf Torus axis must be finite")?;
                if !major_radius.is_finite()
                    || *major_radius <= 0.0
                    || !minor_radius.is_finite()
                    || *minor_radius <= 0.0
                {
                    return Err(invalid("sdf Torus radii must be finite and > 0"));
                }
                let axis_len = norm3(*axis);
                if axis_len <= 1e-12 {
                    return Err(invalid("sdf Torus axis must be nonzero"));
                }
                let unit_axis = scale3(*axis, 1.0 / axis_len);
                let ext = *major_radius + *minor_radius;
                let self_sym = center[0].abs() <= 1e-9 && unit_axis[0].abs() <= 1e-9;
                (
                    CompiledPrim::Torus {
                        center: *center,
                        axis: unit_axis,
                        major_radius: *major_radius,
                        minor_radius: *minor_radius,
                    },
                    [center[0] - ext, center[1] - ext, center[2] - ext],
                    [center[0] + ext, center[1] + ext, center[2] + ext],
                    self_sym,
                )
            }
        };

        // Avoid redundant mirroring if a primitive is already strictly X-symmetric.
        let effective_mirror = node.mirror_x && !prim_self_x_sym;
        if !effective_mirror && !prim_self_x_sym {
            all_x_symmetric = false;
        }

        if node.op == SdfBoolOp::SmoothUnion {
            expand_aabb(&mut aabb_min, &mut aabb_max, lo, hi);
            if effective_mirror {
                let mir_lo = [-hi[0], lo[1], lo[2]];
                let mir_hi = [-lo[0], hi[1], hi[2]];
                expand_aabb(&mut aabb_min, &mut aabb_max, mir_lo, mir_hi);
            }
        }

        compiled.push(CompiledNode {
            prim,
            aabb_min: lo,
            aabb_max: hi,
            op: node.op,
            blend_radius: node.blend_radius,
            mirror_x: effective_mirror,
            label: node.label.clone(),
        });
    }

    if aabb_min.iter().any(|x| !x.is_finite()) || aabb_max.iter().any(|x| !x.is_finite()) {
        return Err(invalid("sdf_blend produced an empty or nonfinite AABB"));
    }

    Ok(CompiledField {
        nodes: compiled,
        aabb_min,
        aabb_max,
        max_blend,
        is_x_symmetric: all_x_symmetric,
    })
}

// ============================================================================
// Kuhn 6-Tetrahedron Marching Tetrahedra (Guaranteed Closed 2-Manifold)
// ============================================================================

/// Standard positively-oriented (`det = +1`) Kuhn 6-tetrahedron cube decomposition.
/// Corner index: `dx | (dy << 1) | (dz << 2)`.
const KUHN_TETS_POS_X: [[usize; 4]; 6] = [
    [0, 1, 3, 7],
    [0, 1, 7, 5],
    [0, 2, 6, 7],
    [0, 2, 7, 3],
    [0, 4, 5, 7],
    [0, 4, 7, 6],
];

/// X-reflected Kuhn 6-tetrahedron decomposition (`c -> c ^ 1`, `det = -1`) for `x < 0`.
/// Emitting triangles with reversed winding preserves outward orientation while making every
/// triangle, quad diagonal, and 1-ring neighborhood an exact mirror image of `KUHN_TETS_POS_X`,
/// sharing the identical `(y=0,z=0)-(y=1,z=1)` diagonal on the `X = 0` seam plane.
const KUHN_TETS_NEG_X: [[usize; 4]; 6] = [
    [1, 0, 2, 6],
    [1, 0, 6, 4],
    [1, 3, 7, 6],
    [1, 3, 6, 2],
    [1, 5, 4, 6],
    [1, 5, 6, 7],
];

/// Emit 0, 1, or 2 outward-oriented triangles for a positively-oriented tetrahedron `[0, 1, 2, 3]`,
/// given the 4-bit inside mask (`bit k == 1` iff `val[k] < 0.0`).
#[inline]
fn tet_case_triangles(mask: u8) -> (&'static [[(usize, usize); 3]], usize) {
    const EMPTY: &[[(usize, usize); 3]] = &[];
    const C01: &[[(usize, usize); 3]] = &[[(0, 1), (0, 2), (0, 3)]];
    const C02: &[[(usize, usize); 3]] = &[[(1, 0), (1, 3), (1, 2)]];
    const C03: &[[(usize, usize); 3]] = &[[(0, 2), (0, 3), (1, 3)], [(0, 2), (1, 3), (1, 2)]];
    const C04: &[[(usize, usize); 3]] = &[[(2, 0), (2, 1), (2, 3)]];
    const C05: &[[(usize, usize); 3]] = &[[(0, 3), (0, 1), (2, 1)], [(0, 3), (2, 1), (2, 3)]];
    const C06: &[[(usize, usize); 3]] = &[[(1, 0), (1, 3), (2, 3)], [(1, 0), (2, 3), (2, 0)]];
    const C07: &[[(usize, usize); 3]] = &[[(3, 0), (3, 1), (3, 2)]];
    const C08: &[[(usize, usize); 3]] = &[[(3, 0), (3, 2), (3, 1)]];
    const C09: &[[(usize, usize); 3]] = &[[(0, 1), (0, 2), (3, 2)], [(0, 1), (3, 2), (3, 1)]];
    const C10: &[[(usize, usize); 3]] = &[[(1, 2), (1, 0), (3, 0)], [(1, 2), (3, 0), (3, 2)]];
    const C11: &[[(usize, usize); 3]] = &[[(2, 0), (2, 3), (2, 1)]];
    const C12: &[[(usize, usize); 3]] = &[[(2, 0), (2, 1), (3, 1)], [(2, 0), (3, 1), (3, 0)]];
    const C13: &[[(usize, usize); 3]] = &[[(1, 0), (1, 2), (1, 3)]];
    const C14: &[[(usize, usize); 3]] = &[[(0, 1), (0, 3), (0, 2)]];

    match mask {
        1 => (C01, 1),
        2 => (C02, 1),
        3 => (C03, 2),
        4 => (C04, 1),
        5 => (C05, 2),
        6 => (C06, 2),
        7 => (C07, 1),
        8 => (C08, 1),
        9 => (C09, 2),
        10 => (C10, 2),
        11 => (C11, 1),
        12 => (C12, 2),
        13 => (C13, 1),
        14 => (C14, 1),
        _ => (EMPTY, 0),
    }
}

struct ScalarGrid {
    origin: [f64; 3],
    cell_size: f64,
    dims: [usize; 3],
    /// Grid index of `X = 0` plane if X-symmetric (`origin[0] + sym_x_idx * cell_size == 0.0`).
    sym_x_idx: Option<usize>,
    values: Vec<f64>,
}

impl ScalarGrid {
    #[inline]
    fn pos(&self, ix: usize, iy: usize, iz: usize) -> [f64; 3] {
        [
            self.origin[0] + ix as f64 * self.cell_size,
            self.origin[1] + iy as f64 * self.cell_size,
            self.origin[2] + iz as f64 * self.cell_size,
        ]
    }
}

fn sample_grid(
    field: &CompiledField,
    resolution: usize,
    padding: f64,
) -> Result<ScalarGrid, ModelError> {
    // Expand AABB by padding + smooth-blend influence radius.
    let margin = padding + field.max_blend * 0.5;
    let mut lo = [
        field.aabb_min[0] - margin,
        field.aabb_min[1] - margin,
        field.aabb_min[2] - margin,
    ];
    let mut hi = [
        field.aabb_max[0] + margin,
        field.aabb_max[1] + margin,
        field.aabb_max[2] + margin,
    ];

    if field.is_x_symmetric {
        let half_x = lo[0].abs().max(hi[0].abs());
        lo[0] = -half_x;
        hi[0] = half_x;
    }

    let extent = sub3(hi, lo);
    let max_extent = extent[0].max(extent[1]).max(extent[2]);
    if !max_extent.is_finite() || max_extent <= 1e-9 {
        return Err(invalid("sdf_blend bounding extent is degenerate"));
    }

    let cell_size = max_extent / resolution as f64;
    // Pad by 2 strictly-positive cells on every side so the isosurface never touches boundaries.
    const BOUNDARY_CELLS: usize = 2;

    let (origin_x, nx, sym_x_idx) = if field.is_x_symmetric {
        let half_x = hi[0];
        let half_cells = (half_x / cell_size).ceil() as usize + BOUNDARY_CELLS;
        let nx = 2 * half_cells + 1;
        (-(half_cells as f64) * cell_size, nx, Some(half_cells))
    } else {
        let cells_x = ((extent[0] / cell_size).ceil() as usize).max(1) + 2 * BOUNDARY_CELLS;
        let actual_w = cells_x as f64 * cell_size;
        let center_x = 0.5 * (lo[0] + hi[0]);
        (center_x - 0.5 * actual_w, cells_x + 1, None)
    };

    let cells_y = ((extent[1] / cell_size).ceil() as usize).max(1) + 2 * BOUNDARY_CELLS;
    let cells_z = ((extent[2] / cell_size).ceil() as usize).max(1) + 2 * BOUNDARY_CELLS;
    let ny = cells_y + 1;
    let nz = cells_z + 1;
    let origin_y = 0.5 * (lo[1] + hi[1]) - 0.5 * (cells_y as f64 * cell_size);
    let origin_z = 0.5 * (lo[2] + hi[2]) - 0.5 * (cells_z as f64 * cell_size);

    let total = nx
        .checked_mul(ny)
        .and_then(|v| v.checked_mul(nz))
        .ok_or_else(|| unsupported("sdf_blend grid size overflow"))?;
    if total > 2_000_000 {
        return Err(unsupported("sdf_blend grid exceeds 2M voxel budget"));
    }

    let origin = [origin_x, origin_y, origin_z];
    let mut values = vec![0.0_f64; total];
    let slice_len = nx * ny;

    let eval_z_band = |z_start: usize, band: &mut [f64]| {
        let z_count = band.len() / slice_len;
        let boundary_min = cell_size * 0.25;
        let mut pts = [[0.0_f64; 3]; 64];
        let mut acc = [0.0_f64; 64];

        let mut bz = 0usize;
        while bz < z_count {
            let bz_end = (bz + 4).min(z_count);
            let z0 = origin[2] + (z_start + bz) as f64 * cell_size;
            let z1 = origin[2] + (z_start + bz_end - 1) as f64 * cell_size;

            let mut by = 0usize;
            while by < ny {
                let by_end = (by + 4).min(ny);
                let y0 = origin[1] + by as f64 * cell_size;
                let y1 = origin[1] + (by_end - 1) as f64 * cell_size;

                let mut bx = 0usize;
                while bx < nx {
                    let bx_end = (bx + 4).min(nx);
                    let x0 = origin[0] + bx as f64 * cell_size;
                    let x1 = origin[0] + (bx_end - 1) as f64 * cell_size;

                    let b_min = [x0, y0, z0];
                    let b_max = [x1, y1, z1];
                    let mb_min = [-x1, y0, z0];
                    let mb_max = [-x0, y1, z1];

                    let mut n = 0usize;
                    for lz in bz..bz_end {
                        let z = origin[2] + (z_start + lz) as f64 * cell_size;
                        for iy in by..by_end {
                            let y = origin[1] + iy as f64 * cell_size;
                            for ix in bx..bx_end {
                                let x = origin[0] + ix as f64 * cell_size;
                                pts[n] = [x, y, z];
                                n += 1;
                            }
                        }
                    }

                    // Evaluate node 0 (always SmoothUnion) across the brick.
                    let node0 = &field.nodes[0];
                    let mut acc_max = f64::NEG_INFINITY;
                    let mut acc_min = f64::INFINITY;
                    if !node0.mirror_x {
                        for i in 0..n {
                            let d = node0.prim.eval(pts[i]);
                            acc[i] = d;
                            if d > acc_max {
                                acc_max = d;
                            }
                            if d < acc_min {
                                acc_min = d;
                            }
                        }
                    } else {
                        let k0 = node0.blend_radius;
                        let lb_p = node0.prim_lower_bound_box(b_min, b_max);
                        let lb_m = node0.prim_lower_bound_box(mb_min, mb_max);
                        if lb_p <= lb_m {
                            for i in 0..n {
                                let p = pts[i];
                                let dp = node0.prim.eval(p);
                                let d = if lb_m > dp + k0 + 1e-9 {
                                    dp
                                } else {
                                    smin(dp, node0.prim.eval([-p[0], p[1], p[2]]), k0)
                                };
                                acc[i] = d;
                                if d > acc_max {
                                    acc_max = d;
                                }
                                if d < acc_min {
                                    acc_min = d;
                                }
                            }
                        } else {
                            for i in 0..n {
                                let p = pts[i];
                                let dm = node0.prim.eval([-p[0], p[1], p[2]]);
                                let d = if lb_p > dm + k0 + 1e-9 {
                                    dm
                                } else {
                                    smin(node0.prim.eval(p), dm, k0)
                                };
                                acc[i] = d;
                                if d > acc_max {
                                    acc_max = d;
                                }
                                if d < acc_min {
                                    acc_min = d;
                                }
                            }
                        }
                    }

                    // Evaluate remaining nodes with mathematically exact brick-level & mirror culling.
                    for node in &field.nodes[1..] {
                        let k = node.blend_radius;
                        match node.op {
                            SdfBoolOp::SmoothUnion => {
                                let lb_p = node.prim_lower_bound_box(b_min, b_max);
                                if !node.mirror_x {
                                    if lb_p > acc_max + k + 1e-9 {
                                        continue;
                                    }
                                    let mut new_max = f64::NEG_INFINITY;
                                    let mut new_min = f64::INFINITY;
                                    for i in 0..n {
                                        let d = node.prim.eval(pts[i]);
                                        let a = smin(acc[i], d, k);
                                        acc[i] = a;
                                        if a > new_max {
                                            new_max = a;
                                        }
                                        if a < new_min {
                                            new_min = a;
                                        }
                                    }
                                    acc_max = new_max;
                                    acc_min = new_min;
                                } else {
                                    let lb_m = node.prim_lower_bound_box(mb_min, mb_max);
                                    let thresh = acc_max + k * (7.0 / 6.0) + 1e-9;
                                    if lb_p > thresh && lb_m > thresh {
                                        continue;
                                    }
                                    let mut new_max = f64::NEG_INFINITY;
                                    let mut new_min = f64::INFINITY;
                                    if lb_p <= lb_m {
                                        for i in 0..n {
                                            let p = pts[i];
                                            let dp = node.prim.eval(p);
                                            let d = if lb_m > dp + k + 1e-9 {
                                                dp
                                            } else {
                                                smin(dp, node.prim.eval([-p[0], p[1], p[2]]), k)
                                            };
                                            let a = smin(acc[i], d, k);
                                            acc[i] = a;
                                            if a > new_max {
                                                new_max = a;
                                            }
                                            if a < new_min {
                                                new_min = a;
                                            }
                                        }
                                    } else {
                                        for i in 0..n {
                                            let p = pts[i];
                                            let dm = node.prim.eval([-p[0], p[1], p[2]]);
                                            let d = if lb_p > dm + k + 1e-9 {
                                                dm
                                            } else {
                                                smin(node.prim.eval(p), dm, k)
                                            };
                                            let a = smin(acc[i], d, k);
                                            acc[i] = a;
                                            if a > new_max {
                                                new_max = a;
                                            }
                                            if a < new_min {
                                                new_min = a;
                                            }
                                        }
                                    }
                                    acc_max = new_max;
                                    acc_min = new_min;
                                }
                            }
                            SdfBoolOp::SmoothSubtract => {
                                let lb_p = node.prim_lower_bound_box(b_min, b_max);
                                if !node.mirror_x {
                                    if lb_p > -acc_min + k + 1e-9 {
                                        continue;
                                    }
                                    let mut new_max = f64::NEG_INFINITY;
                                    let mut new_min = f64::INFINITY;
                                    for i in 0..n {
                                        let d = node.prim.eval(pts[i]);
                                        let a = smax(acc[i], -d, k);
                                        acc[i] = a;
                                        if a > new_max {
                                            new_max = a;
                                        }
                                        if a < new_min {
                                            new_min = a;
                                        }
                                    }
                                    acc_max = new_max;
                                    acc_min = new_min;
                                } else {
                                    let lb_m = node.prim_lower_bound_box(mb_min, mb_max);
                                    let thresh = -acc_min + k * (7.0 / 6.0) + 1e-9;
                                    if lb_p > thresh && lb_m > thresh {
                                        continue;
                                    }
                                    let mut new_max = f64::NEG_INFINITY;
                                    let mut new_min = f64::INFINITY;
                                    for i in 0..n {
                                        let d = node.eval_node_prim(pts[i]);
                                        let a = smax(acc[i], -d, k);
                                        acc[i] = a;
                                        if a > new_max {
                                            new_max = a;
                                        }
                                        if a < new_min {
                                            new_min = a;
                                        }
                                    }
                                    acc_max = new_max;
                                    acc_min = new_min;
                                }
                            }
                            SdfBoolOp::SmoothIntersect => {
                                let mut new_max = f64::NEG_INFINITY;
                                let mut new_min = f64::INFINITY;
                                for i in 0..n {
                                    let d = node.eval_node_prim(pts[i]);
                                    let a = smax(acc[i], d, k);
                                    acc[i] = a;
                                    if a > new_max {
                                        new_max = a;
                                    }
                                    if a < new_min {
                                        new_min = a;
                                    }
                                }
                                acc_max = new_max;
                                acc_min = new_min;
                            }
                        }
                    }

                    // Scatter brick results into output band with boundary clamping.
                    let mut idx_in = 0usize;
                    for lz in bz..bz_end {
                        let iz = z_start + lz;
                        let z_boundary = iz == 0 || iz + 1 == nz;
                        for iy in by..by_end {
                            let yz_boundary = z_boundary || iy == 0 || iy + 1 == ny;
                            let row_offset = (lz * ny + iy) * nx;
                            for ix in bx..bx_end {
                                let mut v = acc[idx_in];
                                idx_in += 1;
                                if yz_boundary || ix == 0 || ix + 1 == nx {
                                    v = v.max(boundary_min);
                                } else if v == 0.0 {
                                    v = 1e-12;
                                }
                                band[row_offset + ix] = v;
                            }
                        }
                    }

                    bx = bx_end;
                }
                by = by_end;
            }
            bz = bz_end;
        }
    };

    let workers = if nz >= 8 && total >= 2048 {
        std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(nz)
            .min(8)
    } else {
        1
    };

    if workers <= 1 {
        eval_z_band(0, &mut values);
    } else {
        let slices_per_worker = nz.div_ceil(workers);
        let chunk_len = slices_per_worker * slice_len;
        let mut chunks = values.chunks_mut(chunk_len).enumerate();
        if let Some((_, first_band)) = chunks.next() {
            std::thread::scope(|scope| {
                let handles: Vec<_> = chunks
                    .map(|(band_idx, band)| {
                        let z_start = band_idx * slices_per_worker;
                        scope.spawn(move || eval_z_band(z_start, band))
                    })
                    .collect();
                eval_z_band(0, first_band);
                for handle in handles {
                    handle.join().expect("sdf_blend grid worker panicked");
                }
            });
        }
    }

    Ok(ScalarGrid {
        origin,
        cell_size,
        dims: [nx, ny, nz],
        sym_x_idx,
        values,
    })
}

fn extract_marching_tetrahedra(grid: &ScalarGrid) -> (Vec<[f64; 3]>, Vec<[usize; 3]>) {
    let [nx, ny, nz] = grid.dims;
    // 2-slice rolling flat edge table: each grid vertex owns at most 10 canonical forward edges
    // across both `KUHN_TETS_POS_X` and X-reflected `KUHN_TETS_NEG_X`, giving O(1) welding
    // while preserving the exact vertex insertion order of the canonical cell traversal.
    const EDGE_SLOTS: usize = 10;
    let slice_edges = nx * ny * EDGE_SLOTS;
    let mut cur_slice = vec![u32::MAX; slice_edges];
    let mut next_slice = vec![u32::MAX; slice_edges];

    let mut positions: Vec<[f64; 3]> = Vec::new();
    let mut triangles: Vec<[usize; 3]> = Vec::new();

    // Clamp edge crossing parameter away from 0 and 1 to eliminate microscopic sliver triangles
    // while preserving 100% exact Kuhn 2-manifold topology.
    const T_MIN: f64 = 0.22;
    const T_MAX: f64 = 0.78;

    for iz in 0..nz - 1 {
        if iz > 0 {
            std::mem::swap(&mut cur_slice, &mut next_slice);
            next_slice.fill(u32::MAX);
        }
        let z0_base = iz * ny * nx;
        let z1_base = (iz + 1) * ny * nx;

        for iy in 0..ny - 1 {
            let y0 = iy * nx;
            let y1 = (iy + 1) * nx;
            for ix in 0..nx - 1 {
                let c0 = z0_base + y0 + ix;
                let c1 = c0 + 1;
                let c2 = z0_base + y1 + ix;
                let c3 = c2 + 1;
                let c4 = z1_base + y0 + ix;
                let c5 = c4 + 1;
                let c6 = z1_base + y1 + ix;
                let c7 = c6 + 1;

                let corner_val = [
                    grid.values[c0],
                    grid.values[c1],
                    grid.values[c2],
                    grid.values[c3],
                    grid.values[c4],
                    grid.values[c5],
                    grid.values[c6],
                    grid.values[c7],
                ];

                let mut inside_bits = 0u8;
                for (c, &v) in corner_val.iter().enumerate() {
                    if v < 0.0 {
                        inside_bits |= 1u8 << c;
                    }
                }
                if inside_bits == 0 || inside_bits == 0xFF {
                    continue;
                }

                let corner_pos = [
                    grid.pos(ix, iy, iz),
                    grid.pos(ix + 1, iy, iz),
                    grid.pos(ix, iy + 1, iz),
                    grid.pos(ix + 1, iy + 1, iz),
                    grid.pos(ix, iy, iz + 1),
                    grid.pos(ix + 1, iy, iz + 1),
                    grid.pos(ix, iy + 1, iz + 1),
                    grid.pos(ix + 1, iy + 1, iz + 1),
                ];

                let (tets, reverse_winding) = match grid.sym_x_idx {
                    Some(mid_x) if ix < mid_x => (&KUHN_TETS_NEG_X, true),
                    _ => (&KUHN_TETS_POS_X, false),
                };

                for tet in tets {
                    let mut mask = 0u8;
                    for (local_i, &c) in tet.iter().enumerate() {
                        if (inside_bits & (1u8 << c)) != 0 {
                            mask |= 1u8 << local_i;
                        }
                    }
                    let (tris, count) = tet_case_triangles(mask);
                    for tri_edges in &tris[..count] {
                        let mut verts = [0usize; 3];
                        for (k, &(ea, eb)) in tri_edges.iter().enumerate() {
                            let ca_raw = tet[ea];
                            let cb_raw = tet[eb];
                            let (ca, cb) = if ca_raw < cb_raw {
                                (ca_raw, cb_raw)
                            } else {
                                (cb_raw, ca_raw)
                            };
                            let ax = ix + (ca & 1);
                            let ay = iy + ((ca >> 1) & 1);
                            let az = (ca >> 2) & 1;
                            let ddx = (cb & 1) as isize - (ca & 1) as isize;
                            let ddy = ((cb >> 1) & 1) - ((ca >> 1) & 1);
                            let ddz = ((cb >> 2) & 1) - az;
                            let slot = (ddz * 6 + ddy * 3) + (ddx + 1) as usize - 2;
                            let table_idx = (ay * nx + ax) * EDGE_SLOTS + slot;
                            let entry = if az == 0 {
                                &mut cur_slice[table_idx]
                            } else {
                                &mut next_slice[table_idx]
                            };
                            verts[k] = if *entry != u32::MAX {
                                *entry as usize
                            } else {
                                let pa = corner_pos[ca];
                                let va = corner_val[ca];
                                let pb = corner_pos[cb];
                                let vb = corner_val[cb];
                                let denom = va - vb;
                                let raw_t = if denom.abs() > 1e-18 { va / denom } else { 0.5 };
                                let t = raw_t.clamp(T_MIN, T_MAX);
                                let pos = [
                                    pa[0] + (pb[0] - pa[0]) * t,
                                    pa[1] + (pb[1] - pa[1]) * t,
                                    pa[2] + (pb[2] - pa[2]) * t,
                                ];
                                let idx = positions.len();
                                positions.push(pos);
                                *entry = idx as u32;
                                idx
                            };
                        }
                        if reverse_winding {
                            verts.swap(1, 2);
                        }
                        triangles.push(verts);
                    }
                }
            }
        }
    }

    (positions, triangles)
}

fn signed_volume(positions: &[[f64; 3]], triangles: &[[usize; 3]]) -> f64 {
    let mut vol6 = 0.0_f64;
    for &[a, b, c] in triangles {
        vol6 += dot3(positions[a], cross3(positions[b], positions[c]));
    }
    vol6 / 6.0
}

fn build_adjacency(v_count: usize, triangles: &[[usize; 3]]) -> Vec<Vec<usize>> {
    let mut adj: Vec<Vec<usize>> = (0..v_count).map(|_| Vec::with_capacity(8)).collect();
    for &[a, b, c] in triangles {
        adj[a].push(b);
        adj[a].push(c);
        adj[b].push(a);
        adj[b].push(c);
        adj[c].push(a);
        adj[c].push(b);
    }
    for nb in &mut adj {
        nb.sort_unstable();
        nb.dedup();
    }
    adj
}

/// Applies locally-guarded volume-preserving Taubin smoothing (`lambda = 0.48, mu = -0.50`)
/// with optional per-cycle damped SDF surface projection. Per-vertex step-halving and Jacobi
/// per-triangle rollback prevent any single tight crease (e.g. armpit or heel fold) from
/// inverting a triangle or shrinking an edge below `min_edge_guard`, while preserving exact
/// `X = 0` mirror symmetry.
#[allow(clippy::too_many_arguments)]
fn guarded_taubin_smooth(
    positions: &mut [[f64; 3]],
    triangles: &[[usize; 3]],
    neighbors: &[Vec<usize>],
    iterations: usize,
    min_area: f64,
    min_edge_guard: f64,
    keep_x_symmetry: bool,
    surface: Option<(&CompiledField, f64)>,
) {
    if iterations == 0 || positions.is_empty() || triangles.is_empty() {
        return;
    }
    const LAMBDA: f64 = 0.48;
    const MU: f64 = -0.50;

    let mut vert_tris: Vec<Vec<usize>> = vec![Vec::new(); positions.len()];
    let mut ref_normals: Vec<[f64; 3]> = Vec::with_capacity(triangles.len());
    let mut ref_lens: Vec<f64> = Vec::with_capacity(triangles.len());
    for (ti, &[a, b, c]) in triangles.iter().enumerate() {
        vert_tris[a].push(ti);
        vert_tris[b].push(ti);
        vert_tris[c].push(ti);
        let n = cross3(
            sub3(positions[b], positions[a]),
            sub3(positions[c], positions[a]),
        );
        ref_lens.push(norm3(n));
        ref_normals.push(n);
    }

    let on_sym_plane: Vec<bool> = if keep_x_symmetry {
        positions.iter().map(|p| p[0].abs() <= 1e-9).collect()
    } else {
        vec![false; positions.len()]
    };
    let min_cn_len = 2.0 * min_area;
    let min_edge_guard_sq = min_edge_guard * min_edge_guard;

    let tri_ok = |pa: [f64; 3],
                  pb: [f64; 3],
                  pc: [f64; 3],
                  ti: usize,
                  ref_normals: &[[f64; 3]],
                  ref_lens: &[f64]|
     -> bool {
        let cn = cross3(sub3(pb, pa), sub3(pc, pa));
        let cn_len = norm3(cn);
        if !cn_len.is_finite() || cn_len < min_cn_len {
            return false;
        }
        // Allow gentle surface reorientation while rejecting flips and near-180° folds.
        if ref_lens[ti] > min_cn_len && dot3(cn, ref_normals[ti]) <= 0.05 * cn_len * ref_lens[ti] {
            return false;
        }
        true
    };

    let vert_edges_ok = |i: usize, cand: [f64; 3], cur_pos: &[[f64; 3]]| -> bool {
        if min_edge_guard <= 0.0 {
            return true;
        }
        for &j in &neighbors[i] {
            let new_sq = norm_sq3(sub3(cand, cur_pos[j]));
            if new_sq < min_edge_guard_sq {
                let old_sq = norm_sq3(sub3(cur_pos[i], cur_pos[j]));
                if new_sq < old_sq * (1.0 - 1e-9) {
                    return false;
                }
            }
        }
        true
    };

    let mut next_pos = positions.to_vec();

    let commit_step = |positions: &mut [[f64; 3]],
                       next_pos: &mut [[f64; 3]],
                       ref_normals: &[[f64; 3]],
                       ref_lens: &[f64]| {
        for _ in 0..4 {
            let mut reverted = false;
            for (ti, &[a, b, c]) in triangles.iter().enumerate() {
                if !tri_ok(
                    next_pos[a],
                    next_pos[b],
                    next_pos[c],
                    ti,
                    ref_normals,
                    ref_lens,
                ) {
                    next_pos[a] = positions[a];
                    next_pos[b] = positions[b];
                    next_pos[c] = positions[c];
                    reverted = true;
                }
            }
            if !reverted {
                break;
            }
        }
        if min_edge_guard > 0.0 {
            for &[a, b, c] in triangles {
                for (u, v) in [(a, b), (b, c), (c, a)] {
                    let new_sq = norm_sq3(sub3(next_pos[u], next_pos[v]));
                    if new_sq < min_edge_guard_sq {
                        let old_sq = norm_sq3(sub3(positions[u], positions[v]));
                        if new_sq < old_sq * (1.0 - 1e-9) {
                            next_pos[u] = positions[u];
                            next_pos[v] = positions[v];
                        }
                    }
                }
            }
        }
        positions.copy_from_slice(next_pos);
    };

    let mut lambda_alpha = vec![0.0_f64; positions.len()];

    for _ in 0..iterations {
        // When an analytic SDF `surface` is present, pure damped Laplacian smoothing followed
        // by exact Newton projection onto `f(p) = 0` preserves 100% of the analytic volume while
        // completely eliminating high-frequency voxel stair-stepping without any risk of negative-
        // `MU` outward spikes on irregular Marching Tetrahedra vertices. Without a surface, run
        // volume-preserving Taubin `(LAMBDA, MU)` with `MU` strictly gated by each vertex's
        // accepted `LAMBDA` step so a blocked shrink can never pair with an unblocked inflation.
        let factors: &[f64] = if surface.is_some() {
            &[LAMBDA]
        } else {
            &[LAMBDA, MU]
        };
        for &factor in factors {
            for i in 0..positions.len() {
                let nb = &neighbors[i];
                if nb.is_empty() {
                    next_pos[i] = positions[i];
                    if factor > 0.0 {
                        lambda_alpha[i] = 0.0;
                    }
                    continue;
                }
                if factor < 0.0 && lambda_alpha[i] <= 0.0 {
                    next_pos[i] = positions[i];
                    continue;
                }
                let mut avg = [0.0_f64; 3];
                for &j in nb {
                    avg[0] += positions[j][0];
                    avg[1] += positions[j][1];
                    avg[2] += positions[j][2];
                }
                let inv = 1.0 / nb.len() as f64;
                let p = positions[i];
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
                if on_sym_plane[i] {
                    delta[0] = 0.0;
                }
                let mut chosen = p;
                let mut accepted_alpha = 0.0_f64;
                for alpha in [1.0_f64, 0.5, 0.25, 0.125] {
                    let mut cand = add3(p, scale3(delta, alpha));
                    if on_sym_plane[i] {
                        cand[0] = 0.0;
                    }
                    if !vert_edges_ok(i, cand, positions) {
                        continue;
                    }
                    let mut ok = true;
                    for &ti in &vert_tris[i] {
                        let [a, b, c] = triangles[ti];
                        let pa = if a == i { cand } else { positions[a] };
                        let pb = if b == i { cand } else { positions[b] };
                        let pc = if c == i { cand } else { positions[c] };
                        if !tri_ok(pa, pb, pc, ti, &ref_normals, &ref_lens) {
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
                next_pos[i] = chosen;
            }
            commit_step(positions, &mut next_pos, &ref_normals, &ref_lens);
        }

        // Refresh reference triangle normals smoothly after each completed Taubin cycle so
        // steep initial MT staircase facets can gradually rotate onto the true smooth tangent plane.
        for (ti, &[a, b, c]) in triangles.iter().enumerate() {
            let n = cross3(
                sub3(positions[b], positions[a]),
                sub3(positions[c], positions[a]),
            );
            let nl = norm3(n);
            if nl.is_finite() && nl >= min_cn_len {
                ref_normals[ti] = n;
                ref_lens[ti] = nl;
            }
        }

        // Optional locally-guarded damped Newton projection back onto `f(p) = 0`.
        if let Some((field, cell_size)) = surface {
            let eps = (cell_size * 0.15).max(1e-5);
            let max_step = cell_size * 0.28;
            for i in 0..positions.len() {
                let p = positions[i];
                let f = field.eval(p);
                if !f.is_finite() || f.abs() <= cell_size * 1e-4 {
                    next_pos[i] = p;
                    continue;
                }
                let g = field.gradient(p, eps);
                let g2 = norm_sq3(g);
                if !g2.is_finite() || g2 <= 1e-18 {
                    next_pos[i] = p;
                    continue;
                }
                let mut dp = scale3(g, -f / g2);
                let step_len = norm3(dp);
                if step_len > max_step {
                    dp = scale3(dp, max_step / step_len);
                }
                if on_sym_plane[i] {
                    dp[0] = 0.0;
                }
                let mut chosen = p;
                for alpha in [1.0_f64, 0.5, 0.25] {
                    let mut cand = add3(p, scale3(dp, alpha));
                    if on_sym_plane[i] {
                        cand[0] = 0.0;
                    }
                    if !vert_edges_ok(i, cand, positions) {
                        continue;
                    }
                    let mut ok = true;
                    for &ti in &vert_tris[i] {
                        let [a, b, c] = triangles[ti];
                        let pa = if a == i { cand } else { positions[a] };
                        let pb = if b == i { cand } else { positions[b] };
                        let pc = if c == i { cand } else { positions[c] };
                        if !tri_ok(pa, pb, pc, ti, &ref_normals, &ref_lens) {
                            ok = false;
                            break;
                        }
                    }
                    if ok {
                        chosen = cand;
                        break;
                    }
                }
                next_pos[i] = chosen;
            }
            commit_step(positions, &mut next_pos, &ref_normals, &ref_lens);
            for (ti, &[a, b, c]) in triangles.iter().enumerate() {
                let n = cross3(
                    sub3(positions[b], positions[a]),
                    sub3(positions[c], positions[a]),
                );
                let nl = norm3(n);
                if nl.is_finite() && nl >= min_cn_len {
                    ref_normals[ti] = n;
                    ref_lens[ti] = nl;
                }
            }
        }
    }
}

/// Applies volume-preserving Taubin smoothing (`lambda`, `mu`).
fn taubin_smooth(positions: &mut [[f64; 3]], neighbors: &[Vec<usize>], iterations: usize) {
    if iterations == 0 || positions.is_empty() {
        return;
    }
    const LAMBDA: f64 = 0.48;
    const MU: f64 = -0.50;
    let mut scratch = vec![[0.0_f64; 3]; positions.len()];
    let workers = if positions.len() >= 32_768 {
        std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(8)
    } else {
        1
    };

    for _ in 0..iterations {
        for &factor in &[LAMBDA, MU] {
            let smooth_chunk = |start: usize, dst_chunk: &mut [[f64; 3]], src: &[[f64; 3]]| {
                for (offset, dst) in dst_chunk.iter_mut().enumerate() {
                    let i = start + offset;
                    let nb = &neighbors[i];
                    if nb.is_empty() {
                        *dst = src[i];
                        continue;
                    }
                    let mut avg = [0.0_f64; 3];
                    for &j in nb {
                        avg[0] += src[j][0];
                        avg[1] += src[j][1];
                        avg[2] += src[j][2];
                    }
                    let inv = 1.0 / nb.len() as f64;
                    let p = src[i];
                    *dst = [
                        p[0] + factor * (avg[0] * inv - p[0]),
                        p[1] + factor * (avg[1] * inv - p[1]),
                        p[2] + factor * (avg[2] * inv - p[2]),
                    ];
                }
            };

            if workers <= 1 {
                smooth_chunk(0, &mut scratch, positions);
            } else {
                let src_ref: &[[f64; 3]] = positions;
                let chunk_size = scratch.len().div_ceil(workers);
                std::thread::scope(|scope| {
                    let mut chunks = scratch.chunks_mut(chunk_size).enumerate();
                    if let Some((_, first)) = chunks.next() {
                        let handles: Vec<_> = chunks
                            .map(|(ci, chunk)| {
                                let start = ci * chunk_size;
                                scope.spawn(move || smooth_chunk(start, chunk, src_ref))
                            })
                            .collect();
                        smooth_chunk(0, first, src_ref);
                        for h in handles {
                            h.join().expect("sdf_blend taubin worker panicked");
                        }
                    }
                });
            }
            positions.copy_from_slice(&scratch);
        }
    }
}

/// Applies damped Newton projection `p -= f(p) * grad(p) / |grad(p)|^2` clamped per step.
fn project_vertices_to_surface(
    positions: &mut [[f64; 3]],
    field: &CompiledField,
    cell_size: f64,
    steps: usize,
) {
    let eps = (cell_size * 0.15).max(1e-5);
    let max_step = cell_size * 0.30;
    let workers = if positions.len() >= 1024 {
        std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(8)
    } else {
        1
    };

    let project_slice = |slice: &mut [[f64; 3]]| {
        for p in slice.iter_mut() {
            for _ in 0..steps {
                let f = field.eval(*p);
                if !f.is_finite() || f.abs() <= cell_size * 1e-4 {
                    break;
                }
                let g = field.gradient(*p, eps);
                let g2 = norm_sq3(g);
                if !g2.is_finite() || g2 <= 1e-18 {
                    break;
                }
                let mut dp = scale3(g, -f / g2);
                let step_len = norm3(dp);
                if step_len > max_step {
                    dp = scale3(dp, max_step / step_len);
                }
                *p = add3(*p, dp);
            }
        }
    };

    if workers <= 1 {
        project_slice(positions);
    } else {
        let chunk_size = positions.len().div_ceil(workers);
        std::thread::scope(|scope| {
            let mut chunks = positions.chunks_mut(chunk_size);
            if let Some(first) = chunks.next() {
                let handles: Vec<_> = chunks
                    .map(|chunk| scope.spawn(move || project_slice(chunk)))
                    .collect();
                project_slice(first);
                for h in handles {
                    h.join().expect("sdf_blend projection worker panicked");
                }
            }
        });
    }
}

/// Computes the exact half-ULP `f32` rounding margin at the mesh's maximum coordinate magnitude
/// and returns the minimum edge length needed for `character_skin::deform`'s `2e-6` relative bound.
fn skin_safe_min_edge(positions: &[[f64; 3]], ground_z: bool) -> f64 {
    let mut min_z = f64::INFINITY;
    let mut max_abs = 0.0_f64;
    for p in positions {
        min_z = min_z.min(p[2]);
        max_abs = max_abs.max(p[0].abs()).max(p[1].abs()).max(p[2].abs());
    }
    if ground_z && min_z.is_finite() {
        for p in positions {
            max_abs = max_abs.max((p[2] - min_z).abs());
        }
    }
    let hi = (max_abs as f32).abs();
    let half_ulp = if hi.is_finite() && hi > 0.0 {
        0.5 * f64::from(hi.next_up() - hi)
    } else {
        0.0
    };
    // Add 22% safety margin above the worst-case f32 half-ULP / 2e-6 bound so uniform scaling
    // or tangential smoothing still stays safely above the skinning rounding bound.
    (half_ulp / 2e-6) * 1.22
}

/// Relaxes any short edges below `min_edge_target` using per-vertex locally-guarded symmetric
/// Jacobi steps so the extracted mesh has no microscopic sliver edges while preserving topology
/// and exact X-symmetry. When `surface` is provided, steps are projected onto the SDF tangent
/// plane and snapped back onto `f(p) = 0` so edge relaxation glides smoothly along the analytic
/// surface without creating 3D ripples or faceted buckling.
fn relax_short_edges(
    positions: &mut [[f64; 3]],
    triangles: &[[usize; 3]],
    min_edge_target: f64,
    min_area: f64,
    keep_x_symmetry: bool,
    iterations: usize,
    surface: Option<(&CompiledField, f64)>,
) {
    if min_edge_target <= 0.0 || iterations == 0 || positions.is_empty() {
        return;
    }
    let start_positions = positions.to_vec();
    let mut edges: Vec<(usize, usize)> = Vec::with_capacity(triangles.len() * 3);
    let mut vert_tris: Vec<Vec<usize>> = vec![Vec::new(); positions.len()];
    let mut start_normals: Vec<[f64; 3]> = Vec::with_capacity(triangles.len());
    for (ti, &[a, b, c]) in triangles.iter().enumerate() {
        edges.push((a.min(b), a.max(b)));
        edges.push((b.min(c), b.max(c)));
        edges.push((c.min(a), c.max(a)));
        vert_tris[a].push(ti);
        vert_tris[b].push(ti);
        vert_tris[c].push(ti);
        start_normals.push(cross3(
            sub3(start_positions[b], start_positions[a]),
            sub3(start_positions[c], start_positions[a]),
        ));
    }
    edges.sort_unstable();
    edges.dedup();
    let on_sym_plane: Vec<bool> = if keep_x_symmetry {
        positions.iter().map(|p| p[0].abs() <= 1e-9).collect()
    } else {
        vec![false; positions.len()]
    };

    let mut disp = vec![[0.0_f64; 3]; positions.len()];
    let mut counts = vec![0u32; positions.len()];
    let mut next_pos = positions.to_vec();
    let min_edge_sq_hi = min_edge_target * min_edge_target * (1.0 + 1e-12);
    let min_cn_len = 2.0 * min_area;
    let min_cn_sq = min_cn_len * min_cn_len;
    let min_cn_sq_lo = min_cn_sq * (1.0 - 1e-12);
    let min_cn_sq_hi = min_cn_sq * (1.0 + 1e-12);

    #[inline]
    fn tri_invalid(
        cn: [f64; 3],
        start_n: [f64; 3],
        min_cn_len: f64,
        min_cn_sq_lo: f64,
        min_cn_sq_hi: f64,
    ) -> bool {
        let cn_sq = norm_sq3(cn);
        !cn_sq.is_finite()
            || cn_sq < min_cn_sq_lo
            || (cn_sq <= min_cn_sq_hi && cn_sq.sqrt() < min_cn_len)
            || dot3(start_n, cn) <= 0.0
    }

    let mut all_valid_at_start = true;
    for &sn in &start_normals {
        if tri_invalid(sn, sn, min_cn_len, min_cn_sq_lo, min_cn_sq_hi) {
            all_valid_at_start = false;
            break;
        }
    }

    let mut short_verts: Vec<usize> = Vec::new();
    let mut moved_verts: Vec<usize> = Vec::new();
    let mut is_dirty: Vec<u8> = vec![0; positions.len()];
    let mut next_dirty: Vec<u8> = vec![0; positions.len()];
    let mut step_out: Vec<([f64; 3], bool)> = Vec::new();
    let max_workers = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(8);

    for _ in 0..iterations {
        short_verts.clear();
        let mut any_short = false;

        for &(a, b) in &edges {
            let d = sub3(positions[b], positions[a]);
            let len_sq = norm_sq3(d);
            if len_sq > min_edge_sq_hi {
                continue;
            }
            let len = len_sq.sqrt();
            if len >= min_edge_target || len <= 1e-18 {
                continue;
            }
            any_short = true;
            let push = 0.55 * (min_edge_target - len) / len;
            let step = scale3(d, push);
            if counts[a] == 0 {
                short_verts.push(a);
            }
            if counts[b] == 0 {
                short_verts.push(b);
            }
            for k in 0..3 {
                disp[a][k] -= step[k];
                disp[b][k] += step[k];
            }
            counts[a] += 1;
            counts[b] += 1;
        }

        if !any_short {
            break;
        }

        // Per-vertex local step-halving against current neighbors: never stalls globally and
        // preserves exact X-symmetry because mirrored vertices have identical local neighborhoods.
        let eval_vert_chunk =
            |verts: &[usize], out: &mut [([f64; 3], bool)], pos_ref: &[[f64; 3]]| {
                for (&i, dst) in verts.iter().zip(out.iter_mut()) {
                    let inv = 1.0 / f64::from(counts[i]);
                    let mut base_step = [
                        if on_sym_plane[i] {
                            0.0
                        } else {
                            disp[i][0] * inv
                        },
                        disp[i][1] * inv,
                        disp[i][2] * inv,
                    ];
                    if let Some((field, cell_size)) = surface {
                        let eps = (cell_size * 0.15).max(1e-5);
                        let g = field.gradient(pos_ref[i], eps);
                        let g2 = norm_sq3(g);
                        if g2.is_finite() && g2 > 1e-18 {
                            let proj = dot3(base_step, g) / g2;
                            base_step = sub3(base_step, scale3(g, proj));
                            if on_sym_plane[i] {
                                base_step[0] = 0.0;
                            }
                        }
                    }
                    let mut alpha = 1.0_f64;
                    let mut chosen = pos_ref[i];
                    let mut moved = false;
                    for _ in 0..5 {
                        let mut cand = add3(pos_ref[i], scale3(base_step, alpha));
                        if let Some((field, cell_size)) = surface {
                            let eps = (cell_size * 0.15).max(1e-5);
                            let max_proj = cell_size * 0.25;
                            let f = field.eval(cand);
                            if f.is_finite() && f.abs() > cell_size * 1e-4 {
                                let cg = field.gradient(cand, eps);
                                let cg2 = norm_sq3(cg);
                                if cg2.is_finite() && cg2 > 1e-18 {
                                    let mut dp = scale3(cg, -f / cg2);
                                    let dlen = norm3(dp);
                                    if dlen > max_proj {
                                        dp = scale3(dp, max_proj / dlen);
                                    }
                                    cand = add3(cand, dp);
                                    if on_sym_plane[i] {
                                        cand[0] = 0.0;
                                    }
                                }
                            }
                        }
                        let mut ok = true;
                        for &ti in &vert_tris[i] {
                            let [a, b, c] = triangles[ti];
                            let pa = if a == i { cand } else { pos_ref[a] };
                            let pb = if b == i { cand } else { pos_ref[b] };
                            let pc = if c == i { cand } else { pos_ref[c] };
                            let cn = cross3(sub3(pb, pa), sub3(pc, pa));
                            if tri_invalid(
                                cn,
                                start_normals[ti],
                                min_cn_len,
                                min_cn_sq_lo,
                                min_cn_sq_hi,
                            ) {
                                ok = false;
                                break;
                            }
                        }
                        if ok {
                            chosen = cand;
                            moved = true;
                            break;
                        }
                        alpha *= 0.5;
                    }
                    *dst = (chosen, moved);
                }
            };

        step_out.resize(short_verts.len(), ([0.0; 3], false));
        if max_workers > 1 && short_verts.len() >= 16_384 {
            let pos_ref: &[[f64; 3]] = positions;
            let workers = max_workers.min(short_verts.len().div_ceil(4096));
            let chunk_size = short_verts.len().div_ceil(workers);
            std::thread::scope(|scope| {
                let mut pairs = short_verts
                    .chunks(chunk_size)
                    .zip(step_out.chunks_mut(chunk_size));
                if let Some((first_v, first_o)) = pairs.next() {
                    let handles: Vec<_> = pairs
                        .map(|(vc, oc)| scope.spawn(move || eval_vert_chunk(vc, oc, pos_ref)))
                        .collect();
                    eval_vert_chunk(first_v, first_o, pos_ref);
                    for h in handles {
                        h.join().expect("sdf_blend relax worker panicked");
                    }
                }
            });
        } else {
            eval_vert_chunk(&short_verts, &mut step_out, positions);
        }

        moved_verts.clear();
        for (&i, &(chosen, moved)) in short_verts.iter().zip(&step_out) {
            next_pos[i] = chosen;
            if moved {
                moved_verts.push(i);
                is_dirty[i] = 1;
            }
            disp[i] = [0.0; 3];
            counts[i] = 0;
        }

        if moved_verts.is_empty() {
            break;
        }

        // Per-triangle rollback if two adjacent moving endpoints together inverted a triangle;
        // preserves exact X-symmetry because mirrored triangles fail and roll back identically.
        let mut all_valid = false;
        if all_valid_at_start {
            for _ in 0..4 {
                let mut reverted = false;
                for (ti, &[a, b, c]) in triangles.iter().enumerate() {
                    if (is_dirty[a] | is_dirty[b] | is_dirty[c]) == 0 {
                        continue;
                    }
                    let cn = cross3(
                        sub3(next_pos[b], next_pos[a]),
                        sub3(next_pos[c], next_pos[a]),
                    );
                    if tri_invalid(
                        cn,
                        start_normals[ti],
                        min_cn_len,
                        min_cn_sq_lo,
                        min_cn_sq_hi,
                    ) {
                        for v in [a, b, c] {
                            if next_pos[v] != positions[v] {
                                next_pos[v] = positions[v];
                                next_dirty[v] = 1;
                            }
                        }
                        reverted = true;
                    }
                }
                is_dirty.fill(0);
                if !reverted {
                    all_valid = true;
                    break;
                }
                std::mem::swap(&mut is_dirty, &mut next_dirty);
            }
            is_dirty.fill(0);
            next_dirty.fill(0);
        } else {
            for &i in &moved_verts {
                is_dirty[i] = 0;
            }
            for _ in 0..4 {
                let mut reverted = false;
                for (ti, &[a, b, c]) in triangles.iter().enumerate() {
                    let cn = cross3(
                        sub3(next_pos[b], next_pos[a]),
                        sub3(next_pos[c], next_pos[a]),
                    );
                    if tri_invalid(
                        cn,
                        start_normals[ti],
                        min_cn_len,
                        min_cn_sq_lo,
                        min_cn_sq_hi,
                    ) {
                        next_pos[a] = positions[a];
                        next_pos[b] = positions[b];
                        next_pos[c] = positions[c];
                        reverted = true;
                    }
                }
                if !reverted {
                    all_valid = true;
                    break;
                }
            }
        }

        if all_valid || triangles_well_conditioned(&start_positions, &next_pos, triangles, min_area)
        {
            for &i in &moved_verts {
                positions[i] = next_pos[i];
            }
            all_valid_at_start = true;
        } else {
            break;
        }
    }
}

/// Verifies that candidate triangles are finite and above the minimum area threshold.
fn all_triangles_non_degenerate(
    candidate_positions: &[[f64; 3]],
    triangles: &[[usize; 3]],
    min_area: f64,
) -> bool {
    for &[a, b, c] in triangles {
        let cn = cross3(
            sub3(candidate_positions[b], candidate_positions[a]),
            sub3(candidate_positions[c], candidate_positions[a]),
        );
        let cn_len = norm3(cn);
        if !cn_len.is_finite() || cn_len < 2.0 * min_area {
            return false;
        }
    }
    true
}

/// Verifies that smoothed/projected triangles did not flip relative to their raw MT normals
/// or shrink below a safe area threshold.
fn triangles_well_conditioned(
    raw_positions: &[[f64; 3]],
    candidate_positions: &[[f64; 3]],
    triangles: &[[usize; 3]],
    min_area: f64,
) -> bool {
    for &[a, b, c] in triangles {
        let rn = cross3(
            sub3(raw_positions[b], raw_positions[a]),
            sub3(raw_positions[c], raw_positions[a]),
        );
        let cn = cross3(
            sub3(candidate_positions[b], candidate_positions[a]),
            sub3(candidate_positions[c], candidate_positions[a]),
        );
        let cn_len = norm3(cn);
        if !cn_len.is_finite() || cn_len < 2.0 * min_area {
            return false;
        }
        if dot3(rn, cn) <= 0.0 {
            return false;
        }
    }
    true
}

fn assemble_polymesh(
    positions: &[[f64; 3]],
    triangles: &[[usize; 3]],
) -> Result<(PolyMesh, Vec<FaceId>), ModelError> {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in positions {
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
    let mut vids = Vec::with_capacity(positions.len());
    for &p in positions {
        vids.push(add_vertex(
            &mut mesh,
            [p[0] as f32, p[1] as f32, p[2] as f32],
        )?);
    }

    let mut face_ids = Vec::with_capacity(triangles.len());
    for &[a, b, c] in triangles {
        let pa = positions[a];
        let pb = positions[b];
        let pc = positions[c];
        let n = cross3(sub3(pb, pa), sub3(pc, pa));
        let ax = n[0].abs();
        let ay = n[1].abs();
        let az = n[2].abs();

        // Simple deterministic box-projected UVs in [0, 1].
        let project_uv = |p: [f64; 3]| -> [f32; 2] {
            let (u, v) = if az >= ax && az >= ay {
                ((p[0] - lo[0]) / span[0], (p[1] - lo[1]) / span[1])
            } else if ay >= ax {
                ((p[0] - lo[0]) / span[0], (p[2] - lo[2]) / span[2])
            } else {
                ((p[1] - lo[1]) / span[1], (p[2] - lo[2]) / span[2])
            };
            [u as f32, v as f32]
        };

        let fid = add_face(
            &mut mesh,
            vec![vids[a], vids[b], vids[c]],
            vec![project_uv(pa), project_uv(pb), project_uv(pc)],
            0,
        )?;
        face_ids.push(fid);
    }

    rebuild_edges(&mut mesh)?;
    Ok((mesh, face_ids))
}

fn tag_labeled_faces(
    field: &CompiledField,
    positions: &[[f64; 3]],
    triangles: &[[usize; 3]],
    face_ids: &[FaceId],
    z_shift: f64,
) -> BTreeMap<String, Vec<FaceId>> {
    let labeled_indices: Vec<usize> = field
        .nodes
        .iter()
        .enumerate()
        .filter_map(|(i, n)| n.label.as_ref().map(|_| i))
        .collect();
    if labeled_indices.is_empty() {
        return BTreeMap::new();
    }

    let mut assigned = vec![u32::MAX; triangles.len()];
    let classify_slice = |tris: &[[usize; 3]], out: &mut [u32]| {
        for (&[a, b, c], dst) in tris.iter().zip(out.iter_mut()) {
            let centroid = [
                (positions[a][0] + positions[b][0] + positions[c][0]) / 3.0,
                (positions[a][1] + positions[b][1] + positions[c][1]) / 3.0,
                (positions[a][2] + positions[b][2] + positions[c][2]) / 3.0 - z_shift,
            ];
            let mut best_dist = f64::INFINITY;
            let mut best_ni = u32::MAX;
            for &ni in &labeled_indices {
                let d = field.nodes[ni].eval_nearest_surface_dist_if_better(centroid, best_dist);
                if d < best_dist {
                    best_dist = d;
                    best_ni = ni as u32;
                }
            }
            *dst = best_ni;
        }
    };

    let workers = if triangles.len() >= 1024 {
        std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(8)
    } else {
        1
    };

    if workers <= 1 {
        classify_slice(triangles, &mut assigned);
    } else {
        let chunk_size = triangles.len().div_ceil(workers);
        std::thread::scope(|scope| {
            let mut pairs = triangles
                .chunks(chunk_size)
                .zip(assigned.chunks_mut(chunk_size));
            if let Some((first_tris, first_out)) = pairs.next() {
                let handles: Vec<_> = pairs
                    .map(|(t_chunk, o_chunk)| scope.spawn(move || classify_slice(t_chunk, o_chunk)))
                    .collect();
                classify_slice(first_tris, first_out);
                for h in handles {
                    h.join()
                        .expect("sdf_blend tag_labeled_faces worker panicked");
                }
            }
        });
    }

    let mut per_node: Vec<Vec<FaceId>> = vec![Vec::new(); field.nodes.len()];
    for (&ni, &fid) in assigned.iter().zip(face_ids) {
        if ni != u32::MAX {
            per_node[ni as usize].push(fid);
        }
    }
    let mut node_labels: BTreeMap<String, Vec<FaceId>> = BTreeMap::new();
    for (ni, fids) in per_node.into_iter().enumerate() {
        if fids.is_empty() {
            continue;
        }
        if let Some(lbl) = field.nodes[ni].label.as_deref() {
            match node_labels.get_mut(lbl) {
                Some(existing) => existing.extend(fids),
                None => {
                    node_labels.insert(lbl.to_string(), fids);
                }
            }
        }
    }
    // Preserve exact face_ids order when multiple nodes share the same label.
    for fids in node_labels.values_mut() {
        fids.sort_unstable();
    }
    node_labels
}

struct ValidatedCandidate {
    mesh: PolyMesh,
    face_ids: Vec<FaceId>,
    z_shift: f64,
    scale: f64,
    final_max_z: f64,
}

fn assemble_ground_scale_validate(
    positions: &[[f64; 3]],
    triangles: &[[usize; 3]],
    ground_z: bool,
    target_height: Option<f64>,
) -> Result<ValidatedCandidate, ModelError> {
    let (mut mesh, face_ids) = assemble_polymesh(positions, triangles)?;
    let mut z_shift = 0.0_f64;
    if ground_z {
        let min_z_f32 = mesh
            .vertices
            .values()
            .map(|p| p[2])
            .fold(f32::INFINITY, f32::min);
        if min_z_f32.is_finite() && min_z_f32 != 0.0 {
            z_shift = -f64::from(min_z_f32);
            for p in mesh.vertices.values_mut() {
                p[2] = (f64::from(p[2]) + z_shift) as f32;
            }
        }
    }

    let mut scale = 1.0_f64;
    let mut final_max_z = f64::NEG_INFINITY;
    if let Some(th) = target_height {
        let mut min_z = f64::INFINITY;
        let mut max_z = f64::NEG_INFINITY;
        for p in mesh.vertices.values() {
            let z = f64::from(p[2]);
            min_z = min_z.min(z);
            max_z = max_z.max(z);
        }
        let measured_h = (max_z - min_z).max(1e-6);
        scale = th / measured_h;
        if (scale - 1.0).abs() > 1e-4 {
            for p in mesh.vertices.values_mut() {
                p[0] = (f64::from(p[0]) * scale) as f32;
                p[1] = (f64::from(p[1]) * scale) as f32;
                let z = ((f64::from(p[2]) - min_z) * scale) as f32;
                p[2] = z;
                final_max_z = final_max_z.max(f64::from(z));
            }
        } else {
            final_max_z = max_z;
        }
    }

    validate(&mesh)?;
    Ok(ValidatedCandidate {
        mesh,
        face_ids,
        z_shift,
        scale,
        final_max_z,
    })
}

/// Evaluates an implicit SDF node list with smooth C² boolean blending and extracts a
/// validated, closed, outward-wound 2-manifold [`PolyMesh`].
pub fn build_sdf_blend_mesh(
    nodes: &[SdfNode],
    options: &SdfBlendOptions,
) -> Result<SdfBlendResult, ModelError> {
    let (res, _, _) = build_sdf_blend_mesh_with_target_height(nodes, options, None)?;
    Ok(res)
}

/// Internal variant used by `character_base` that applies `ground_z` and uniform `target_height`
/// normalization prior to the single strict [`validate`] call, returning `(result, scale, final_max_z)`.
pub(crate) fn build_sdf_blend_mesh_with_target_height(
    nodes: &[SdfNode],
    options: &SdfBlendOptions,
    target_height: Option<f64>,
) -> Result<(SdfBlendResult, f64, f64), ModelError> {
    if !options.padding.is_finite() || options.padding < 0.0 {
        return Err(invalid("sdf_blend padding must be finite and >= 0"));
    }
    let resolution = options.resolution.clamp(12, 64);
    let smooth_iterations = options.smooth_iterations.min(12);

    let field = compile_field(nodes)?;
    let grid = sample_grid(&field, resolution, options.padding)?;
    let (raw_positions, mut triangles) = extract_marching_tetrahedra(&grid);

    if triangles.is_empty() {
        return Err(invalid(
            "sdf_blend produced an empty isosurface (no interior voxels found)",
        ));
    }

    // Ensure outward triangle winding (positive signed volume).
    if signed_volume(&raw_positions, &triangles) < 0.0 {
        for tri in &mut triangles {
            tri.swap(1, 2);
        }
    }

    let min_area = (grid.cell_size * grid.cell_size * 1e-6).max(1e-12);
    let safe_edge = skin_safe_min_edge(&raw_positions, options.ground_z);
    let min_edge_target = (grid.cell_size * 0.45)
        .max(safe_edge)
        .min(grid.cell_size * 0.72);
    let neighbors = if smooth_iterations > 0 {
        build_adjacency(raw_positions.len(), &triangles)
    } else {
        Vec::new()
    };

    // Build candidate smoothed/projected positions, validating and falling back cleanly if needed.
    let mut final_positions = raw_positions.clone();
    let mut chosen: Option<(ValidatedCandidate, Vec<[f64; 3]>)> = None;

    if smooth_iterations > 0 || options.project_to_surface {
        let surf = options
            .project_to_surface
            .then_some((&field, grid.cell_size));
        let mut cand = raw_positions.clone();
        if smooth_iterations >= 4 {
            guarded_taubin_smooth(
                &mut cand,
                &triangles,
                &neighbors,
                smooth_iterations,
                min_area,
                0.0,
                field.is_x_symmetric,
                surf,
            );
        } else {
            if smooth_iterations > 0 {
                taubin_smooth(&mut cand, &neighbors, smooth_iterations);
            }
            if options.project_to_surface {
                project_vertices_to_surface(&mut cand, &field, grid.cell_size, 2);
            }
        }
        if field.is_x_symmetric {
            for (p, raw) in cand.iter_mut().zip(&raw_positions) {
                if raw[0].abs() <= 1e-9 {
                    p[0] = 0.0;
                }
            }
        }
        if triangles_well_conditioned(&raw_positions, &cand, &triangles, min_area)
            || all_triangles_non_degenerate(&cand, &triangles, min_area)
        {
            relax_short_edges(
                &mut cand,
                &triangles,
                min_edge_target,
                min_area,
                field.is_x_symmetric,
                32,
                surf,
            );
            // When rich smoothing is requested, apply a locally-guarded surface-projected
            // post-relaxation Taubin polish with `min_edge_guard = safe_edge` so diagonal limbs
            // glide onto the analytic SDF without voxel stair-stepping while strictly preserving
            // `skin_safe_min_edge`, X-symmetry, and `validate()`.
            if smooth_iterations >= 4 {
                let mut polished = cand.clone();
                guarded_taubin_smooth(
                    &mut polished,
                    &triangles,
                    &neighbors,
                    6,
                    min_area,
                    safe_edge,
                    field.is_x_symmetric,
                    surf,
                );
                if signed_volume(&polished, &triangles) > 0.0
                    && let Ok(vc) = assemble_ground_scale_validate(
                        &polished,
                        &triangles,
                        options.ground_z,
                        target_height,
                    )
                {
                    chosen = Some((vc, polished));
                }
            }
            if chosen.is_none()
                && signed_volume(&cand, &triangles) > 0.0
                && let Ok(vc) = assemble_ground_scale_validate(
                    &cand,
                    &triangles,
                    options.ground_z,
                    target_height,
                )
            {
                chosen = Some((vc, cand));
            }
        }

        // Fallback 1: guarded Taubin smooth + surface-constrained edge relaxation (fewer passes).
        if chosen.is_none() && smooth_iterations > 0 {
            let mut smooth_only = raw_positions.clone();
            guarded_taubin_smooth(
                &mut smooth_only,
                &triangles,
                &neighbors,
                smooth_iterations.min(2),
                min_area,
                0.0,
                field.is_x_symmetric,
                None,
            );
            if triangles_well_conditioned(&raw_positions, &smooth_only, &triangles, min_area)
                || all_triangles_non_degenerate(&smooth_only, &triangles, min_area)
            {
                relax_short_edges(
                    &mut smooth_only,
                    &triangles,
                    min_edge_target,
                    min_area,
                    field.is_x_symmetric,
                    32,
                    surf,
                );
                if signed_volume(&smooth_only, &triangles) > 0.0
                    && let Ok(vc) = assemble_ground_scale_validate(
                        &smooth_only,
                        &triangles,
                        options.ground_z,
                        target_height,
                    )
                {
                    chosen = Some((vc, smooth_only));
                }
            }
        }

        // Fallback 2: guarded edge relaxation on raw MT mesh without full smoothing.
        if chosen.is_none() {
            let mut relaxed_raw = raw_positions.clone();
            relax_short_edges(
                &mut relaxed_raw,
                &triangles,
                min_edge_target,
                min_area,
                field.is_x_symmetric,
                32,
                surf,
            );
            if triangles_well_conditioned(&raw_positions, &relaxed_raw, &triangles, min_area)
                && signed_volume(&relaxed_raw, &triangles) > 0.0
                && let Ok(vc) = assemble_ground_scale_validate(
                    &relaxed_raw,
                    &triangles,
                    options.ground_z,
                    target_height,
                )
            {
                chosen = Some((vc, relaxed_raw));
            }
        }
    }

    // Fallback 3: exact unprojected Marching Tetrahedra mesh.
    let ValidatedCandidate {
        mesh,
        face_ids,
        z_shift,
        scale,
        final_max_z,
    } = if let Some((vc, pos)) = chosen {
        final_positions = pos;
        vc
    } else {
        assemble_ground_scale_validate(&raw_positions, &triangles, options.ground_z, target_height)?
    };

    if z_shift != 0.0 {
        for p in &mut final_positions {
            p[2] += z_shift;
        }
    }

    let node_labels = tag_labeled_faces(&field, &final_positions, &triangles, &face_ids, z_shift);
    let vertex_count = mesh.vertices.len();
    let triangle_count = mesh.faces.len();

    Ok((
        SdfBlendResult {
            mesh,
            resolution,
            grid_dims: grid.dims,
            vertex_count,
            triangle_count,
            primitive_count: nodes.len(),
            node_labels,
        },
        scale,
        final_max_z,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn smooth_union_mirrored_capsules_and_cavity_is_watertight_symmetric_and_fast() {
        let nodes = vec![
            SdfNode {
                kind: SdfPrimitiveKind::Ellipsoid {
                    center: [0.0, 0.0, 0.0],
                    radii: [0.28, 0.24, 0.34],
                    rotation_deg: [0.0, 0.0, 0.0],
                },
                op: SdfBoolOp::SmoothUnion,
                blend_radius: 0.04,
                mirror_x: false,
                label: Some("torso".into()),
            },
            SdfNode {
                kind: SdfPrimitiveKind::Capsule {
                    start: [0.22, 0.0, 0.14],
                    end: [0.58, 0.0, -0.08],
                    radius_start: 0.11,
                    radius_end: 0.06,
                },
                op: SdfBoolOp::SmoothUnion,
                blend_radius: 0.06,
                mirror_x: true,
                label: Some("arms".into()),
            },
            SdfNode {
                kind: SdfPrimitiveKind::Sphere {
                    center: [0.0, 0.23, 0.05],
                    radius: 0.10,
                },
                op: SdfBoolOp::SmoothSubtract,
                blend_radius: 0.02,
                mirror_x: false,
                label: Some("cavity".into()),
            },
        ];

        let opts = SdfBlendOptions {
            resolution: 26,
            padding: 0.08,
            smooth_iterations: 2,
            project_to_surface: true,
            ground_z: true,
        };

        let t0 = Instant::now();
        let res = build_sdf_blend_mesh(&nodes, &opts).expect("sdf blend should succeed");
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;

        validate(&res.mesh).expect("sdf blend mesh must pass strict validate");
        assert!(res.vertex_count > 100);
        assert!(res.triangle_count > 200);
        assert_eq!(res.primitive_count, 3);

        // Verify closed manifold (every undirected edge shared by exactly 2 triangles).
        let edge_counts = counts(&res.mesh).expect("edge counts");
        assert!(
            edge_counts.values().all(|&c| c == 2),
            "expected closed 2-manifold with all edges degree 2"
        );

        // Verify grounded at Z = 0.
        let min_z = res
            .mesh
            .vertices
            .values()
            .map(|p| f64::from(p[2]))
            .fold(f64::INFINITY, f64::min);
        assert!(min_z.abs() < 1e-4, "expected min_z == 0, got {min_z}");

        // Verify exact X-symmetry.
        let pts: Vec<[f64; 3]> = res
            .mesh
            .vertices
            .values()
            .map(|p| p.map(f64::from))
            .collect();
        let mut max_sym_err = 0.0_f64;
        for &p in &pts {
            let mirror = [-p[0], p[1], p[2]];
            let best = pts
                .iter()
                .map(|&q| norm3(sub3(q, mirror)))
                .fold(f64::INFINITY, f64::min);
            max_sym_err = max_sym_err.max(best);
        }
        assert!(
            max_sym_err < 1e-4,
            "expected near-zero X symmetry error, got {max_sym_err}"
        );

        // Verify labeled faces are non-empty for all 3 labels.
        for lbl in ["torso", "arms", "cavity"] {
            let faces = res.node_labels.get(lbl).expect("missing expected label");
            assert!(!faces.is_empty(), "label {lbl} should have faces");
        }

        assert!(
            elapsed_ms < 2000.0,
            "sdf blend took {elapsed_ms:.1} ms (expected fast execution)"
        );
    }

    #[test]
    fn rounded_box_and_torus_smooth_intersect_validates_cleanly() {
        let nodes = vec![
            SdfNode {
                kind: SdfPrimitiveKind::RoundedBox {
                    center: [0.0, 0.0, 0.0],
                    half_extents: [0.35, 0.35, 0.22],
                    radius: 0.05,
                    rotation_deg: [10.0, 0.0, 0.0],
                },
                op: SdfBoolOp::SmoothUnion,
                blend_radius: 0.02,
                mirror_x: false,
                label: Some("plate".into()),
            },
            SdfNode {
                kind: SdfPrimitiveKind::Torus {
                    center: [0.0, 0.0, 0.0],
                    major_radius: 0.28,
                    minor_radius: 0.10,
                    axis: [0.0, 0.0, 1.0],
                },
                op: SdfBoolOp::SmoothUnion,
                blend_radius: 0.04,
                mirror_x: false,
                label: Some("ring".into()),
            },
            SdfNode {
                kind: SdfPrimitiveKind::Sphere {
                    center: [0.0, 0.0, 0.0],
                    radius: 0.42,
                },
                op: SdfBoolOp::SmoothIntersect,
                blend_radius: 0.03,
                mirror_x: false,
                label: None,
            },
        ];

        let res = build_sdf_blend_mesh(
            &nodes,
            &SdfBlendOptions {
                resolution: 22,
                ..SdfBlendOptions::default()
            },
        )
        .expect("box + torus + intersect should succeed");
        validate(&res.mesh).expect("mesh validates");
        assert!(!res.node_labels["plate"].is_empty());
        assert!(!res.node_labels["ring"].is_empty());
    }
}
