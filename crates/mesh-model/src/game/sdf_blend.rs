//! Pure-Rust parallel Signed Distance Field (SDF) smooth-blend organic sculptor.
//!
//! Evaluates smooth-blended implicit primitives (`Sphere`, tapered `Capsule`, `Ellipsoid`,
//! `RoundedBox`, `Torus`) on a padded 3D scalar grid in parallel across Z-slices, extracts a
//! guaranteed watertight, closed, orientable 2-manifold triangle mesh via X-symmetric Kuhn
//! 6-tetrahedron Marching Tetrahedra, and optionally applies volume-preserving Taubin smoothing
//! and damped Newton surface projection with automatic validation fallback.

use super::*;

fn default_torus_axis() -> [f64; 3] {
    [0.0, 0.0, 1.0]
}

/// Implicit primitive shape for [`SdfNode`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SdfPrimitiveKind {
    Sphere {
        center: [f64; 3],
        radius: f64,
    },
    /// Tapered capsule (exact round-cone SDF) — ideal for limbs, torso, neck, fingers, and tails.
    Capsule {
        start: [f64; 3],
        end: [f64; 3],
        radius_start: f64,
        radius_end: f64,
    },
    /// Oriented ellipsoid with XYZ Euler rotation in degrees (`Rz * Ry * Rx`).
    Ellipsoid {
        center: [f64; 3],
        radii: [f64; 3],
        #[serde(default)]
        rotation_deg: [f64; 3],
    },
    /// Oriented rounded box with XYZ Euler rotation in degrees (`Rz * Ry * Rx`).
    RoundedBox {
        center: [f64; 3],
        half_extents: [f64; 3],
        #[serde(default)]
        radius: f64,
        #[serde(default)]
        rotation_deg: [f64; 3],
    },
    Torus {
        center: [f64; 3],
        major_radius: f64,
        minor_radius: f64,
        #[serde(default = "default_torus_axis")]
        axis: [f64; 3],
    },
}

/// Smooth CSG boolean operation combining an [`SdfNode`] with the accumulated field.
#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum SdfBoolOp {
    #[default]
    SmoothUnion,
    SmoothSubtract,
    SmoothIntersect,
}

/// Single implicit primitive node in an SDF smooth-blend sculpt tree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct SdfNode {
    pub kind: SdfPrimitiveKind,
    #[serde(default)]
    pub op: SdfBoolOp,
    #[serde(default)]
    pub blend_radius: f64,
    #[serde(default)]
    pub mirror_x: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// Parameters controlling [`build_sdf_blend_mesh`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct SdfBlendOptions {
    /// Grid resolution along the longest AABB axis (clamped to `12..=64`).
    pub resolution: usize,
    /// Extra world-space padding around the primitive AABB before the 2-cell exterior margin.
    pub padding: f64,
    /// Number of volume-preserving Taubin smoothing passes (`0..=8`).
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

#[derive(Clone)]
enum CompiledPrim {
    Sphere {
        center: [f64; 3],
        radius: f64,
    },
    Capsule {
        start: [f64; 3],
        end: [f64; 3],
        ba: [f64; 3],
        l2: f64,
        il2: f64,
        radius_start: f64,
        radius_end: f64,
        rr: f64,
        a2: f64,
    },
    Ellipsoid {
        center: [f64; 3],
        inv_rot: [[f64; 3]; 3],
        inv_radii: [f64; 3],
        inv_radii_sq: [f64; 3],
        min_radius: f64,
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
            Self::Capsule {
                start,
                end,
                ba,
                l2,
                il2,
                radius_start,
                radius_end,
                rr,
                a2,
            } => {
                if l2 <= 1e-18 {
                    return norm3(sub3(p, start)) - radius_start.max(radius_end);
                }
                if rr.abs() <= 1e-12 {
                    let pa = sub3(p, start);
                    let h = (dot3(pa, ba) * il2).clamp(0.0, 1.0);
                    return norm3(sub3(pa, scale3(ba, h))) - radius_start;
                }
                if a2 <= 1e-12 {
                    let d0 = norm3(sub3(p, start)) - radius_start;
                    let d1 = norm3(sub3(p, end)) - radius_end;
                    return d0.min(d1);
                }
                let pa = sub3(p, start);
                let y = dot3(pa, ba);
                let z = y - l2;
                let x2 = norm_sq3(sub3(scale3(pa, l2), scale3(ba, y)));
                let y2 = y * y * l2;
                let z2 = z * z * l2;
                let k = rr.signum() * rr * rr * x2;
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
    op: SdfBoolOp,
    blend_radius: f64,
    mirror_x: bool,
    label: Option<String>,
}

impl CompiledNode {
    #[inline]
    fn eval_node_prim(&self, p: [f64; 3]) -> f64 {
        let d = self.prim.eval(p);
        if self.mirror_x {
            let dm = self.prim.eval([-p[0], p[1], p[2]]);
            smin(d, dm, self.blend_radius)
        } else {
            d
        }
    }

    #[inline]
    fn eval_nearest_surface_dist(&self, p: [f64; 3]) -> f64 {
        let d = self.prim.eval(p).abs();
        if self.mirror_x {
            d.min(self.prim.eval([-p[0], p[1], p[2]]).abs())
        } else {
            d
        }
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
        let mut acc = f64::INFINITY;
        for (idx, node) in self.nodes.iter().enumerate() {
            let d = node.eval_node_prim(p);
            if idx == 0 {
                acc = d;
                continue;
            }
            acc = match node.op {
                SdfBoolOp::SmoothUnion => smin(acc, d, node.blend_radius),
                SdfBoolOp::SmoothSubtract => smax(acc, -d, node.blend_radius),
                SdfBoolOp::SmoothIntersect => smax(acc, d, node.blend_radius),
            };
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
                (
                    CompiledPrim::Capsule {
                        start: *start,
                        end: *end,
                        ba,
                        l2,
                        il2,
                        radius_start: *radius_start,
                        radius_end: *radius_end,
                        rr,
                        a2,
                    },
                    lo,
                    hi,
                    self_sym,
                )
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
                let ext = rotated_box_half_extents(&rot, *radii);
                let self_sym = center[0].abs() <= 1e-9
                    && rotation_deg[1].abs() <= 1e-9
                    && rotation_deg[2].abs() <= 1e-9;
                (
                    CompiledPrim::Ellipsoid {
                        center: *center,
                        inv_rot,
                        inv_radii: [1.0 / radii[0], 1.0 / radii[1], 1.0 / radii[2]],
                        inv_radii_sq: [
                            1.0 / (radii[0] * radii[0]),
                            1.0 / (radii[1] * radii[1]),
                            1.0 / (radii[2] * radii[2]),
                        ],
                        min_radius: radii[0].min(radii[1]).min(radii[2]),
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
    fn idx(&self, ix: usize, iy: usize, iz: usize) -> usize {
        (iz * self.dims[1] + iy) * self.dims[0] + ix
    }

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
        for local_z in 0..z_count {
            let iz = z_start + local_z;
            let z = origin[2] + iz as f64 * cell_size;
            let z_boundary = iz == 0 || iz + 1 == nz;
            for iy in 0..ny {
                let y = origin[1] + iy as f64 * cell_size;
                let yz_boundary = z_boundary || iy == 0 || iy + 1 == ny;
                let row_offset = (local_z * ny + iy) * nx;
                for ix in 0..nx {
                    let x = origin[0] + ix as f64 * cell_size;
                    let mut v = field.eval([x, y, z]);
                    // Keep outermost shell strictly positive so surface is unconditionally closed.
                    if yz_boundary || ix == 0 || ix + 1 == nx {
                        v = v.max(cell_size * 0.25);
                    } else if v == 0.0 {
                        // Perturb exact zeros positively so sign convention is unambiguous.
                        v = 1e-12;
                    }
                    band[row_offset + ix] = v;
                }
            }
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
    let mut edge_to_vert: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    let mut positions: Vec<[f64; 3]> = Vec::new();
    let mut triangles: Vec<[usize; 3]> = Vec::new();

    // Clamp edge crossing parameter away from 0 and 1 to eliminate microscopic sliver triangles
    // while preserving 100% exact Kuhn 2-manifold topology.
    const T_MIN: f64 = 0.22;
    const T_MAX: f64 = 0.78;

    let mut get_edge_vertex =
        |g0: usize, p0: [f64; 3], v0: f64, g1: usize, p1: [f64; 3], v1: f64| -> usize {
            let (a, b, pa, va, pb, vb) = if g0 < g1 {
                (g0, g1, p0, v0, p1, v1)
            } else {
                (g1, g0, p1, v1, p0, v0)
            };
            if let Some(&idx) = edge_to_vert.get(&(a, b)) {
                return idx;
            }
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
            edge_to_vert.insert((a, b), idx);
            idx
        };

    for iz in 0..nz - 1 {
        for iy in 0..ny - 1 {
            for ix in 0..nx - 1 {
                let mut corner_idx = [0usize; 8];
                let mut corner_val = [0.0_f64; 8];
                let mut any_in = false;
                let mut any_out = false;

                for c in 0..8 {
                    let dx = c & 1;
                    let dy = (c >> 1) & 1;
                    let dz = (c >> 2) & 1;
                    let gi = grid.idx(ix + dx, iy + dy, iz + dz);
                    let v = grid.values[gi];
                    corner_idx[c] = gi;
                    corner_val[c] = v;
                    if v < 0.0 {
                        any_in = true;
                    } else {
                        any_out = true;
                    }
                }

                if !(any_in && any_out) {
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
                        if corner_val[c] < 0.0 {
                            mask |= 1u8 << local_i;
                        }
                    }
                    let (tris, count) = tet_case_triangles(mask);
                    for tri_edges in &tris[..count] {
                        let mut verts = [0usize; 3];
                        for (k, &(ea, eb)) in tri_edges.iter().enumerate() {
                            let ca = tet[ea];
                            let cb = tet[eb];
                            verts[k] = get_edge_vertex(
                                corner_idx[ca],
                                corner_pos[ca],
                                corner_val[ca],
                                corner_idx[cb],
                                corner_pos[cb],
                                corner_val[cb],
                            );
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
    let mut sets: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); v_count];
    for &[a, b, c] in triangles {
        sets[a].insert(b);
        sets[a].insert(c);
        sets[b].insert(a);
        sets[b].insert(c);
        sets[c].insert(a);
        sets[c].insert(b);
    }
    sets.into_iter().map(|s| s.into_iter().collect()).collect()
}

/// Applies gentle volume-preserving Taubin smoothing (`lambda`, `mu`).
fn taubin_smooth(positions: &mut [[f64; 3]], neighbors: &[Vec<usize>], iterations: usize) {
    if iterations == 0 || positions.is_empty() {
        return;
    }
    const LAMBDA: f64 = 0.42;
    const MU: f64 = -0.43;
    let mut scratch = vec![[0.0_f64; 3]; positions.len()];

    for _ in 0..iterations {
        for &factor in &[LAMBDA, MU] {
            for (i, dst) in scratch.iter_mut().enumerate() {
                let nb = &neighbors[i];
                if nb.is_empty() {
                    *dst = positions[i];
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
                *dst = [
                    p[0] + factor * (avg[0] * inv - p[0]),
                    p[1] + factor * (avg[1] * inv - p[1]),
                    p[2] + factor * (avg[2] * inv - p[2]),
                ];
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
/// and exact X-symmetry.
fn relax_short_edges(
    positions: &mut [[f64; 3]],
    triangles: &[[usize; 3]],
    min_edge_target: f64,
    min_area: f64,
    keep_x_symmetry: bool,
    iterations: usize,
) {
    if min_edge_target <= 0.0 || iterations == 0 || positions.is_empty() {
        return;
    }
    let start_positions = positions.to_vec();
    let mut edge_set: BTreeSet<(usize, usize)> = BTreeSet::new();
    let mut vert_tris: Vec<Vec<usize>> = vec![Vec::new(); positions.len()];
    let mut start_normals: Vec<[f64; 3]> = Vec::with_capacity(triangles.len());
    for (ti, &[a, b, c]) in triangles.iter().enumerate() {
        edge_set.insert((a.min(b), a.max(b)));
        edge_set.insert((b.min(c), b.max(c)));
        edge_set.insert((c.min(a), c.max(a)));
        vert_tris[a].push(ti);
        vert_tris[b].push(ti);
        vert_tris[c].push(ti);
        start_normals.push(cross3(
            sub3(start_positions[b], start_positions[a]),
            sub3(start_positions[c], start_positions[a]),
        ));
    }
    let edges: Vec<(usize, usize)> = edge_set.into_iter().collect();
    let on_sym_plane: Vec<bool> = if keep_x_symmetry {
        positions.iter().map(|p| p[0].abs() <= 1e-9).collect()
    } else {
        vec![false; positions.len()]
    };

    let mut disp = vec![[0.0_f64; 3]; positions.len()];
    let mut counts = vec![0u32; positions.len()];
    let mut next_pos = positions.to_vec();

    for _ in 0..iterations {
        disp.fill([0.0; 3]);
        counts.fill(0);
        let mut any_short = false;

        for &(a, b) in &edges {
            let d = sub3(positions[b], positions[a]);
            let len = norm3(d);
            if len >= min_edge_target || len <= 1e-18 {
                continue;
            }
            any_short = true;
            let push = 0.55 * (min_edge_target - len) / len;
            let step = scale3(d, push);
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
        let mut any_moved = false;
        for i in 0..positions.len() {
            if counts[i] == 0 {
                next_pos[i] = positions[i];
                continue;
            }
            let inv = 1.0 / f64::from(counts[i]);
            let base_step = [
                if on_sym_plane[i] {
                    0.0
                } else {
                    disp[i][0] * inv
                },
                disp[i][1] * inv,
                disp[i][2] * inv,
            ];
            let mut alpha = 1.0_f64;
            let mut chosen = positions[i];
            for _ in 0..5 {
                let cand = add3(positions[i], scale3(base_step, alpha));
                let mut ok = true;
                for &ti in &vert_tris[i] {
                    let [a, b, c] = triangles[ti];
                    let pa = if a == i { cand } else { positions[a] };
                    let pb = if b == i { cand } else { positions[b] };
                    let pc = if c == i { cand } else { positions[c] };
                    let cn = cross3(sub3(pb, pa), sub3(pc, pa));
                    let cn_len = norm3(cn);
                    if !cn_len.is_finite()
                        || cn_len < 2.0 * min_area
                        || dot3(start_normals[ti], cn) <= 0.0
                    {
                        ok = false;
                        break;
                    }
                }
                if ok {
                    chosen = cand;
                    any_moved = true;
                    break;
                }
                alpha *= 0.5;
            }
            next_pos[i] = chosen;
        }

        if !any_moved {
            break;
        }
        // Per-triangle rollback if two adjacent moving endpoints together inverted a triangle;
        // preserves exact X-symmetry because mirrored triangles fail and roll back identically.
        for _ in 0..4 {
            let mut reverted = false;
            for (ti, &[a, b, c]) in triangles.iter().enumerate() {
                let cn = cross3(
                    sub3(next_pos[b], next_pos[a]),
                    sub3(next_pos[c], next_pos[a]),
                );
                let cn_len = norm3(cn);
                if !cn_len.is_finite()
                    || cn_len < 2.0 * min_area
                    || dot3(start_normals[ti], cn) <= 0.0
                {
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
        if triangles_well_conditioned(&start_positions, &next_pos, triangles, min_area) {
            positions.copy_from_slice(&next_pos);
        } else {
            break;
        }
    }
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

    let mut node_labels: BTreeMap<String, Vec<FaceId>> = BTreeMap::new();
    for (&[a, b, c], &fid) in triangles.iter().zip(face_ids) {
        let centroid = [
            (positions[a][0] + positions[b][0] + positions[c][0]) / 3.0,
            (positions[a][1] + positions[b][1] + positions[c][1]) / 3.0,
            (positions[a][2] + positions[b][2] + positions[c][2]) / 3.0 - z_shift,
        ];
        let mut best_dist = f64::INFINITY;
        let mut best_label: Option<&str> = None;
        for &ni in &labeled_indices {
            let d = field.nodes[ni].eval_nearest_surface_dist(centroid);
            if d < best_dist {
                best_dist = d;
                best_label = field.nodes[ni].label.as_deref();
            }
        }
        if let Some(lbl) = best_label {
            node_labels.entry(lbl.to_string()).or_default().push(fid);
        }
    }
    node_labels
}

/// Evaluates an implicit SDF node list with smooth C² boolean blending and extracts a
/// validated, closed, outward-wound 2-manifold [`PolyMesh`].
pub fn build_sdf_blend_mesh(
    nodes: &[SdfNode],
    options: &SdfBlendOptions,
) -> Result<SdfBlendResult, ModelError> {
    if !options.padding.is_finite() || options.padding < 0.0 {
        return Err(invalid("sdf_blend padding must be finite and >= 0"));
    }
    let resolution = options.resolution.clamp(12, 64);
    let smooth_iterations = options.smooth_iterations.min(8);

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
    let mut chosen: Option<(PolyMesh, Vec<FaceId>, Vec<[f64; 3]>)> = None;

    if smooth_iterations > 0 || options.project_to_surface {
        let mut cand = raw_positions.clone();
        if smooth_iterations > 0 {
            taubin_smooth(&mut cand, &neighbors, smooth_iterations);
        }
        if options.project_to_surface {
            project_vertices_to_surface(&mut cand, &field, grid.cell_size, 2);
        }
        if triangles_well_conditioned(&raw_positions, &cand, &triangles, min_area) {
            relax_short_edges(
                &mut cand,
                &triangles,
                min_edge_target,
                min_area,
                field.is_x_symmetric,
                32,
            );
            if signed_volume(&cand, &triangles) > 0.0
                && let Ok((mesh, fids)) = assemble_polymesh(&cand, &triangles)
                && validate(&mesh).is_ok()
            {
                chosen = Some((mesh, fids, cand));
            }
        }

        // Fallback 1: Taubin smooth + edge relaxation (without Newton projection).
        if chosen.is_none() && smooth_iterations > 0 && options.project_to_surface {
            let mut smooth_only = raw_positions.clone();
            taubin_smooth(&mut smooth_only, &neighbors, smooth_iterations);
            if triangles_well_conditioned(&raw_positions, &smooth_only, &triangles, min_area) {
                relax_short_edges(
                    &mut smooth_only,
                    &triangles,
                    min_edge_target,
                    min_area,
                    field.is_x_symmetric,
                    32,
                );
                if signed_volume(&smooth_only, &triangles) > 0.0
                    && let Ok((mesh, fids)) = assemble_polymesh(&smooth_only, &triangles)
                    && validate(&mesh).is_ok()
                {
                    chosen = Some((mesh, fids, smooth_only));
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
            );
            if triangles_well_conditioned(&raw_positions, &relaxed_raw, &triangles, min_area)
                && signed_volume(&relaxed_raw, &triangles) > 0.0
                && let Ok((mesh, fids)) = assemble_polymesh(&relaxed_raw, &triangles)
                && validate(&mesh).is_ok()
            {
                chosen = Some((mesh, fids, relaxed_raw));
            }
        }
    }

    // Fallback 2: exact unprojected Marching Tetrahedra mesh.
    let (mut mesh, face_ids) = if let Some((m, fids, pos)) = chosen {
        final_positions = pos;
        (m, fids)
    } else {
        let (m, fids) = assemble_polymesh(&raw_positions, &triangles)?;
        validate(&m)?;
        (m, fids)
    };

    // Ground min_z == 0.0 if requested.
    let mut z_shift = 0.0_f64;
    if options.ground_z {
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
            for p in &mut final_positions {
                p[2] += z_shift;
            }
            // Re-validate after grounding shift.
            validate(&mesh)?;
        }
    }

    let node_labels = tag_labeled_faces(&field, &final_positions, &triangles, &face_ids, z_shift);
    let vertex_count = mesh.vertices.len();
    let triangle_count = mesh.faces.len();

    Ok(SdfBlendResult {
        mesh,
        resolution,
        grid_dims: grid.dims,
        vertex_count,
        triangle_count,
        primitive_count: nodes.len(),
        node_labels,
    })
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
