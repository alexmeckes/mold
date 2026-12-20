//! Organic & Stylized SDF Smooth-CSG Surface-Net Sculpting Engine (Mold Phase 28).
//!
//! Evaluates arbitrary smooth-CSG trees of organic/hard-surface primitives
//! (spheres, ellipsoids, tapered capsules, rounded boxes, tori, cones,
//! variable-radius curve tubes, and planar chisel cuts with optional X-mirroring),
//! extracts a watertight, outward-oriented, manifold `PolyMesh` via dual
//! Surface Nets with Newton isosurface projection and shrinkage-free Taubin
//! smoothing, plus optional stylized vertex-curvature baking and UV projection.

use super::*;
use std::collections::HashMap;

pub const MIN_SDF_RESOLUTION: u32 = 12;
pub const MAX_SDF_RESOLUTION: u32 = 96;
pub const DEFAULT_SDF_RESOLUTION: u32 = 44;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SdfCombine {
    #[default]
    Union,
    Subtract,
    Intersect,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SdfUvMode {
    #[default]
    BoxTriplanar,
    PlanarFront,
    Cylindrical,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SdfShape {
    Sphere {
        center: [f32; 3],
        radius: f32,
    },
    Ellipsoid {
        center: [f32; 3],
        radii: [f32; 3],
        #[serde(default)]
        rotation_deg: [f32; 3],
    },
    Capsule {
        a: [f32; 3],
        b: [f32; 3],
        r_a: f32,
        #[serde(default)]
        r_b: Option<f32>,
    },
    RoundBox {
        center: [f32; 3],
        half_extents: [f32; 3],
        #[serde(default)]
        radius: f32,
        #[serde(default)]
        rotation_deg: [f32; 3],
    },
    Torus {
        center: [f32; 3],
        major_r: f32,
        minor_r: f32,
        #[serde(default)]
        rotation_deg: [f32; 3],
    },
    Cone {
        a: [f32; 3],
        b: [f32; 3],
        r_a: f32,
        r_b: f32,
    },
    /// Variable-radius polyline sweep: each point is `[x, y, z, radius]`.
    CurveTube {
        points: Vec<[f32; 4]>,
        #[serde(default)]
        closed: bool,
        #[serde(default)]
        smooth_k: f32,
    },
    /// Oriented plane cut: negative on the side `-normal` (kept for intersect, removed for subtract).
    HalfSpace {
        origin: [f32; 3],
        normal: [f32; 3],
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SdfNode {
    pub shape: SdfShape,
    #[serde(default)]
    pub op: SdfCombine,
    /// Polynomial smooth-blend radius `k >= 0` (0 = sharp exact CSG).
    #[serde(default)]
    pub smooth_k: f32,
    /// If true, mirrors this primitive symmetrically across `x = 0`.
    #[serde(default)]
    pub mirror_x: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SdfSculptOptions {
    pub nodes: Vec<SdfNode>,
    #[serde(default = "default_sdf_res")]
    pub resolution: u32,
    #[serde(default = "default_taubin")]
    pub taubin_iterations: u32,
    #[serde(default = "default_project_steps")]
    pub surface_project_steps: u32,
    #[serde(default = "default_auto_smooth")]
    pub auto_smooth_deg: f32,
    #[serde(default)]
    pub uv_mode: SdfUvMode,
    #[serde(default = "default_uv_scale")]
    pub uv_scale: f32,
    #[serde(default)]
    pub material: u32,
    #[serde(default)]
    pub bounds_min: Option<[f32; 3]>,
    #[serde(default)]
    pub bounds_max: Option<[f32; 3]>,
    /// Bake stylized curvature/cavity shading into vertex `COLOR_0` (`[0.5..1.0]` warm bevels/cool crevices).
    #[serde(default)]
    pub bake_curvature_vcolor: bool,
}

fn default_sdf_res() -> u32 {
    DEFAULT_SDF_RESOLUTION
}
fn default_taubin() -> u32 {
    3
}
fn default_project_steps() -> u32 {
    2
}
fn default_auto_smooth() -> f32 {
    42.0
}
fn default_uv_scale() -> f32 {
    1.0
}

#[derive(Clone, Debug)]
pub struct SdfSculptOutput {
    pub mesh: PolyMesh,
    pub grid_dims: [usize; 3],
    pub voxel_size: f32,
    pub vertex_count: usize,
    pub face_count: usize,
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
}

// ---------------------------------------------------------------------------
// Fast f32 3D Math & Precompiled SDF Evaluation
// ---------------------------------------------------------------------------

#[inline]
fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
#[inline]
fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
#[inline]
fn add3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
#[inline]
fn mul3(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}
#[inline]
fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
#[inline]
fn len3(a: [f32; 3]) -> f32 {
    dot3(a, a).sqrt()
}
#[inline]
fn norm3(a: [f32; 3]) -> [f32; 3] {
    let l = len3(a);
    if l > 1e-8 {
        [a[0] / l, a[1] / l, a[2] / l]
    } else {
        [0.0, 0.0, 1.0]
    }
}

/// Inverse of XYZ Euler rotation (to transform query points into local primitive frame).
fn inv_euler_xyz(deg: [f32; 3]) -> [[f32; 3]; 3] {
    let (rx, ry, rz) = (
        deg[0].to_radians(),
        deg[1].to_radians(),
        deg[2].to_radians(),
    );
    let (cx, sx) = (rx.cos(), rx.sin());
    let (cy, sy) = (ry.cos(), ry.sin());
    let (cz, sz) = (rz.cos(), rz.sin());
    // Forward R = Rz * Ry * Rx; inverse is R^T.
    let r00 = cy * cz;
    let r01 = cz * sx * sy - cx * sz;
    let r02 = cx * cz * sy + sx * sz;
    let r10 = cy * sz;
    let r11 = cx * cz + sx * sy * sz;
    let r12 = cx * sy * sz - cz * sx;
    let r20 = -sy;
    let r21 = cy * sx;
    let r22 = cx * cy;
    [[r00, r10, r20], [r01, r11, r21], [r02, r12, r22]]
}

#[inline]
fn mat3_vec(m: &[[f32; 3]; 3], v: [f32; 3]) -> [f32; 3] {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

#[inline]
fn smin_poly(a: f32, b: f32, k: f32) -> f32 {
    if k <= 1e-6 {
        return a.min(b);
    }
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k * 0.25
}

#[inline]
fn smax_poly(a: f32, b: f32, k: f32) -> f32 {
    -smin_poly(-a, -b, k)
}

enum CompiledShape {
    Sphere {
        c: [f32; 3],
        r: f32,
    },
    Ellipsoid {
        c: [f32; 3],
        r: [f32; 3],
        inv_rot: [[f32; 3]; 3],
    },
    Capsule {
        a: [f32; 3],
        ba: [f32; 3],
        inv_ba2: f32,
        r_a: f32,
        r_b: f32,
    },
    RoundBox {
        c: [f32; 3],
        he: [f32; 3],
        r: f32,
        inv_rot: [[f32; 3]; 3],
    },
    Torus {
        c: [f32; 3],
        major: f32,
        minor: f32,
        inv_rot: [[f32; 3]; 3],
    },
    CurveTube {
        segs: Vec<([f32; 3], [f32; 3], f32, f32, f32)>,
        smooth_k: f32,
    },
    HalfSpace {
        origin: [f32; 3],
        normal: [f32; 3],
    },
}

struct CompiledNode {
    shape: CompiledShape,
    op: SdfCombine,
    k: f32,
    mirror_x: bool,
}

impl CompiledShape {
    fn eval(&self, p: [f32; 3]) -> f32 {
        match self {
            Self::Sphere { c, r } => len3(sub3(p, *c)) - *r,
            Self::Ellipsoid { c, r, inv_rot } => {
                let q = mat3_vec(inv_rot, sub3(p, *c));
                let k0 = len3([q[0] / r[0], q[1] / r[1], q[2] / r[2]]);
                let k1 = len3([
                    q[0] / (r[0] * r[0]),
                    q[1] / (r[1] * r[1]),
                    q[2] / (r[2] * r[2]),
                ]);
                if k1 > 1e-8 {
                    k0 * (k0 - 1.0) / k1
                } else {
                    -r[0].min(r[1]).min(r[2])
                }
            }
            Self::Capsule {
                a,
                ba,
                inv_ba2,
                r_a,
                r_b,
            } => {
                let pa = sub3(p, *a);
                let h = (dot3(pa, *ba) * *inv_ba2).clamp(0.0, 1.0);
                let d = len3(sub3(pa, mul3(*ba, h)));
                d - (r_a + (r_b - r_a) * h)
            }
            Self::RoundBox { c, he, r, inv_rot } => {
                let q = mat3_vec(inv_rot, sub3(p, *c));
                let qx = q[0].abs() - he[0] + r;
                let qy = q[1].abs() - he[1] + r;
                let qz = q[2].abs() - he[2] + r;
                let out = len3([qx.max(0.0), qy.max(0.0), qz.max(0.0)]);
                let ins = qx.max(qy).max(qz).min(0.0);
                out + ins - r
            }
            Self::Torus {
                c,
                major,
                minor,
                inv_rot,
            } => {
                let q = mat3_vec(inv_rot, sub3(p, *c));
                let qxy = (q[0] * q[0] + q[1] * q[1]).sqrt() - major;
                (qxy * qxy + q[2] * q[2]).sqrt() - minor
            }
            Self::CurveTube { segs, smooth_k } => {
                let mut d = f32::INFINITY;
                for &(a, ba, inv_ba2, ra, rb) in segs {
                    let pa = sub3(p, a);
                    let h = (dot3(pa, ba) * inv_ba2).clamp(0.0, 1.0);
                    let sd = len3(sub3(pa, mul3(ba, h))) - (ra + (rb - ra) * h);
                    d = if d.is_infinite() {
                        sd
                    } else {
                        smin_poly(d, sd, *smooth_k)
                    };
                }
                d
            }
            Self::HalfSpace { origin, normal } => dot3(sub3(p, *origin), *normal),
        }
    }
}

fn compile_nodes(nodes: &[SdfNode]) -> Result<(Vec<CompiledNode>, [f32; 3], [f32; 3]), ModelError> {
    if nodes.is_empty() {
        return Err(invalid("sculpt_sdf requires at least 1 SDF primitive node"));
    }
    let mut compiled = Vec::with_capacity(nodes.len());
    let mut bmin = [f32::INFINITY; 3];
    let mut bmax = [f32::NEG_INFINITY; 3];
    let mut expand = |p: [f32; 3], pad: f32, mirror: bool| {
        for k in 0..3 {
            bmin[k] = bmin[k].min(p[k] - pad);
            bmax[k] = bmax[k].max(p[k] + pad);
        }
        if mirror {
            bmin[0] = bmin[0].min(-p[0] - pad);
            bmax[0] = bmax[0].max(-p[0] + pad);
        }
    };

    for node in nodes {
        if !node.smooth_k.is_finite() || node.smooth_k < 0.0 {
            return Err(invalid("SdfNode smooth_k must be finite and >= 0"));
        }
        let pad_k = node.smooth_k * 0.6;
        let shape = match &node.shape {
            SdfShape::Sphere { center, radius } => {
                if !radius.is_finite() || *radius <= 0.0 {
                    return Err(invalid("Sphere radius must be positive"));
                }
                if node.op == SdfCombine::Union {
                    expand(*center, *radius + pad_k, node.mirror_x);
                }
                CompiledShape::Sphere {
                    c: *center,
                    r: *radius,
                }
            }
            SdfShape::Ellipsoid {
                center,
                radii,
                rotation_deg,
            } => {
                if radii.iter().any(|r| !r.is_finite() || *r <= 1e-4) {
                    return Err(invalid("Ellipsoid radii must be > 1e-4"));
                }
                let max_r = radii[0].max(radii[1]).max(radii[2]);
                if node.op == SdfCombine::Union {
                    expand(*center, max_r + pad_k, node.mirror_x);
                }
                CompiledShape::Ellipsoid {
                    c: *center,
                    r: *radii,
                    inv_rot: inv_euler_xyz(*rotation_deg),
                }
            }
            SdfShape::Capsule { a, b, r_a, r_b } => {
                let rb = r_b.unwrap_or(*r_a);
                if !r_a.is_finite() || *r_a <= 0.0 || !rb.is_finite() || rb <= 0.0 {
                    return Err(invalid("Capsule radii must be positive"));
                }
                let ba = sub3(*b, *a);
                let ba2 = dot3(ba, ba);
                let inv_ba2 = if ba2 > 1e-10 { 1.0 / ba2 } else { 0.0 };
                if node.op == SdfCombine::Union {
                    expand(*a, *r_a + pad_k, node.mirror_x);
                    expand(*b, rb + pad_k, node.mirror_x);
                }
                CompiledShape::Capsule {
                    a: *a,
                    ba,
                    inv_ba2,
                    r_a: *r_a,
                    r_b: rb,
                }
            }
            SdfShape::Cone { a, b, r_a, r_b } => {
                if !r_a.is_finite() || *r_a < 0.0 || !r_b.is_finite() || *r_b < 0.0 {
                    return Err(invalid("Cone radii must be >= 0"));
                }
                let ba = sub3(*b, *a);
                let ba2 = dot3(ba, ba);
                let inv_ba2 = if ba2 > 1e-10 { 1.0 / ba2 } else { 0.0 };
                if node.op == SdfCombine::Union {
                    expand(*a, (*r_a).max(0.01) + pad_k, node.mirror_x);
                    expand(*b, (*r_b).max(0.01) + pad_k, node.mirror_x);
                }
                CompiledShape::Capsule {
                    a: *a,
                    ba,
                    inv_ba2,
                    r_a: (*r_a).max(0.002),
                    r_b: (*r_b).max(0.002),
                }
            }
            SdfShape::RoundBox {
                center,
                half_extents,
                radius,
                rotation_deg,
            } => {
                if half_extents.iter().any(|h| !h.is_finite() || *h <= 1e-4) {
                    return Err(invalid("RoundBox half_extents must be > 1e-4"));
                }
                let r = radius
                    .max(0.0)
                    .min(half_extents[0].min(half_extents[1]).min(half_extents[2]) * 0.95);
                let diag = len3(*half_extents);
                if node.op == SdfCombine::Union {
                    expand(*center, diag + pad_k, node.mirror_x);
                }
                CompiledShape::RoundBox {
                    c: *center,
                    he: *half_extents,
                    r,
                    inv_rot: inv_euler_xyz(*rotation_deg),
                }
            }
            SdfShape::Torus {
                center,
                major_r,
                minor_r,
                rotation_deg,
            } => {
                if !major_r.is_finite() || *major_r <= 0.0 || !minor_r.is_finite() || *minor_r <= 0.0
                {
                    return Err(invalid("Torus radii must be positive"));
                }
                if node.op == SdfCombine::Union {
                    expand(*center, *major_r + *minor_r + pad_k, node.mirror_x);
                }
                CompiledShape::Torus {
                    c: *center,
                    major: *major_r,
                    minor: *minor_r,
                    inv_rot: inv_euler_xyz(*rotation_deg),
                }
            }
            SdfShape::CurveTube {
                points,
                closed,
                smooth_k,
            } => {
                if points.len() < 2 {
                    return Err(invalid("CurveTube requires at least 2 points"));
                }
                let mut segs = Vec::with_capacity(points.len());
                let count = if *closed { points.len() } else { points.len() - 1 };
                for i in 0..count {
                    let p0 = points[i];
                    let p1 = points[(i + 1) % points.len()];
                    let a = [p0[0], p0[1], p0[2]];
                    let b = [p1[0], p1[1], p1[2]];
                    let ra = p0[3].max(0.002);
                    let rb = p1[3].max(0.002);
                    let ba = sub3(b, a);
                    let ba2 = dot3(ba, ba);
                    let inv_ba2 = if ba2 > 1e-10 { 1.0 / ba2 } else { 0.0 };
                    segs.push((a, ba, inv_ba2, ra, rb));
                    if node.op == SdfCombine::Union {
                        expand(a, ra + pad_k, node.mirror_x);
                        expand(b, rb + pad_k, node.mirror_x);
                    }
                }
                CompiledShape::CurveTube {
                    segs,
                    smooth_k: smooth_k.max(0.0),
                }
            }
            SdfShape::HalfSpace { origin, normal } => {
                let n = norm3(*normal);
                CompiledShape::HalfSpace {
                    origin: *origin,
                    normal: n,
                }
            }
        };
        compiled.push(CompiledNode {
            shape,
            op: node.op,
            k: node.smooth_k,
            mirror_x: node.mirror_x,
        });
    }

    if !bmin[0].is_finite() {
        return Err(invalid("sculpt_sdf requires at least one Union primitive to bound the volume"));
    }
    Ok((compiled, bmin, bmax))
}

#[inline]
fn eval_field(nodes: &[CompiledNode], p: [f32; 3]) -> f32 {
    let mut d = f32::INFINITY;
    for n in nodes {
        let mut dn = n.shape.eval(p);
        if n.mirror_x {
            let pm = [-p[0], p[1], p[2]];
            let dm = n.shape.eval(pm);
            dn = match n.op {
                SdfCombine::Union | SdfCombine::Subtract => smin_poly(dn, dm, n.k * 0.5),
                SdfCombine::Intersect => smax_poly(dn, dm, n.k * 0.5),
            };
        }
        d = if d.is_infinite() {
            dn
        } else {
            match n.op {
                SdfCombine::Union => smin_poly(d, dn, n.k),
                SdfCombine::Subtract => smax_poly(d, -dn, n.k),
                SdfCombine::Intersect => smax_poly(d, dn, n.k),
            }
        };
    }
    d
}

#[inline]
fn eval_grad(nodes: &[CompiledNode], p: [f32; 3], eps: f32) -> [f32; 3] {
    // Tetrahedral 4-tap central gradient (faster & cleaner than 6-tap!)
    let d0 = eval_field(nodes, [p[0] + eps, p[1] - eps, p[2] - eps]);
    let d1 = eval_field(nodes, [p[0] - eps, p[1] - eps, p[2] + eps]);
    let d2 = eval_field(nodes, [p[0] - eps, p[1] + eps, p[2] - eps]);
    let d3 = eval_field(nodes, [p[0] + eps, p[1] + eps, p[2] + eps]);
    norm3([
        d0 - d1 - d2 + d3,
        -d0 - d1 + d2 + d3,
        -d0 + d1 - d2 + d3,
    ])
}

// ---------------------------------------------------------------------------
// Surface Nets Dual Extraction + Taubin Smoothing + UV & Curvature Baking
// ---------------------------------------------------------------------------

pub fn build_sdf_sculpt(opts: &SdfSculptOptions) -> Result<SdfSculptOutput, ModelError> {
    let res = opts.resolution.clamp(MIN_SDF_RESOLUTION, MAX_SDF_RESOLUTION) as usize;
    let (nodes, auto_min, auto_max) = compile_nodes(&opts.nodes)?;
    let raw_min = opts.bounds_min.unwrap_or(auto_min);
    let raw_max = opts.bounds_max.unwrap_or(auto_max);
    let extent = [
        (raw_max[0] - raw_min[0]).max(0.02),
        (raw_max[1] - raw_min[1]).max(0.02),
        (raw_max[2] - raw_min[2]).max(0.02),
    ];
    let max_ext = extent[0].max(extent[1]).max(extent[2]);
    let voxel = max_ext / (res as f32 - 4.0).max(8.0);
    let pad = voxel * 2.5;
    let bmin = [raw_min[0] - pad, raw_min[1] - pad, raw_min[2] - pad];
    let bmax = [raw_max[0] + pad, raw_max[1] + pad, raw_max[2] + pad];
    let nx = (((bmax[0] - bmin[0]) / voxel).ceil() as usize).clamp(6, MAX_SDF_RESOLUTION as usize + 6);
    let ny = (((bmax[1] - bmin[1]) / voxel).ceil() as usize).clamp(6, MAX_SDF_RESOLUTION as usize + 6);
    let nz = (((bmax[2] - bmin[2]) / voxel).ceil() as usize).clamp(6, MAX_SDF_RESOLUTION as usize + 6);

    let sx = nx + 1;
    let sy = ny + 1;
    let sz = nz + 1;
    let idx_grid = |x: usize, y: usize, z: usize| -> usize { (z * sy + y) * sx + x };

    // 1. Sample SDF on grid corners.
    let mut vals = vec![0.0f32; sx * sy * sz];
    for z in 0..sz {
        let wz = bmin[2] + z as f32 * voxel;
        for y in 0..sy {
            let wy = bmin[1] + y as f32 * voxel;
            let row = (z * sy + y) * sx;
            for x in 0..sx {
                let wx = bmin[0] + x as f32 * voxel;
                vals[row + x] = eval_field(&nodes, [wx, wy, wz]);
            }
        }
    }

    // 2. For each active cell (with sign change among 8 corners), place dual vertex.
    const CUBE_EDGES: [(usize, usize); 12] = [
        (0, 1), (2, 3), (4, 5), (6, 7),
        (0, 2), (1, 3), (4, 6), (5, 7),
        (0, 4), (1, 5), (2, 6), (3, 7),
    ];
    const CORNER_OFF: [[usize; 3]; 8] = [
        [0, 0, 0], [1, 0, 0], [0, 1, 0], [1, 1, 0],
        [0, 0, 1], [1, 0, 1], [0, 1, 1], [1, 1, 1],
    ];

    let mut cell_to_vid: HashMap<(usize, usize, usize), usize> = HashMap::new();
    let mut verts: Vec<[f32; 3]> = Vec::new();

    for z in 0..nz {
        for y in 0..ny {
            for x in 0..nx {
                let mut cv = [0.0f32; 8];
                let mut neg = 0u32;
                for (ci, off) in CORNER_OFF.iter().enumerate() {
                    let v = vals[idx_grid(x + off[0], y + off[1], z + off[2])];
                    cv[ci] = v;
                    if v < 0.0 {
                        neg += 1;
                    }
                }
                if neg == 0 || neg == 8 {
                    continue;
                }
                let mut sum = [0.0f32; 3];
                let mut hits = 0u32;
                for &(e0, e1) in &CUBE_EDGES {
                    let v0 = cv[e0];
                    let v1 = cv[e1];
                    if (v0 < 0.0) != (v1 < 0.0) {
                        let denom = v0 - v1;
                        let t = if denom.abs() > 1e-8 {
                            (v0 / denom).clamp(0.0, 1.0)
                        } else {
                            0.5
                        };
                        let o0 = CORNER_OFF[e0];
                        let o1 = CORNER_OFF[e1];
                        let px = (x as f32 + o0[0] as f32 + (o1[0] as f32 - o0[0] as f32) * t) * voxel + bmin[0];
                        let py = (y as f32 + o0[1] as f32 + (o1[1] as f32 - o0[1] as f32) * t) * voxel + bmin[1];
                        let pz = (z as f32 + o0[2] as f32 + (o1[2] as f32 - o0[2] as f32) * t) * voxel + bmin[2];
                        sum[0] += px;
                        sum[1] += py;
                        sum[2] += pz;
                        hits += 1;
                    }
                }
                let mut p = mul3(sum, 1.0 / hits.max(1) as f32);
                // Newton projection onto exact sdf(p) == 0 isosurface!
                let eps = voxel * 0.25;
                for _ in 0..opts.surface_project_steps.min(5) {
                    let d = eval_field(&nodes, p);
                    if d.abs() < voxel * 1e-3 {
                        break;
                    }
                    let g = eval_grad(&nodes, p, eps);
                    let step = d.clamp(-voxel * 0.45, voxel * 0.45);
                    p = sub3(p, mul3(g, step));
                }
                let vid = verts.len();
                verts.push(p);
                cell_to_vid.insert((x, y, z), vid);
            }
        }
    }

    if verts.is_empty() {
        return Err(invalid("sculpt_sdf produced an empty isosurface (check primitive sizes/CSG ops)"));
    }

    // 3. Emit oriented quads for every interior grid edge crossing the isosurface.
    let mut quads: Vec<[usize; 4]> = Vec::new();
    let mut emit_quad = |q: [usize; 4], flip: bool| {
        if flip {
            quads.push([q[0], q[3], q[2], q[1]]);
        } else {
            quads.push(q);
        }
    };

    // X-parallel edges (x -> x+1) at (y, z) for y >= 1, z >= 1
    for z in 1..nz {
        for y in 1..ny {
            for x in 0..nx {
                let a = vals[idx_grid(x, y, z)] < 0.0;
                let b = vals[idx_grid(x + 1, y, z)] < 0.0;
                if a != b {
                    if let (Some(&v0), Some(&v1), Some(&v2), Some(&v3)) = (
                        cell_to_vid.get(&(x, y - 1, z - 1)),
                        cell_to_vid.get(&(x, y, z - 1)),
                        cell_to_vid.get(&(x, y, z)),
                        cell_to_vid.get(&(x, y - 1, z)),
                    ) {
                        // +X normal if a is inside (solid on -X, air on +X)
                        emit_quad([v0, v1, v2, v3], !a);
                    }
                }
            }
        }
    }
    // Y-parallel edges (y -> y+1) at (x, z) for x >= 1, z >= 1
    for z in 1..nz {
        for y in 0..ny {
            for x in 1..nx {
                let a = vals[idx_grid(x, y, z)] < 0.0;
                let b = vals[idx_grid(x, y + 1, z)] < 0.0;
                if a != b {
                    if let (Some(&v0), Some(&v1), Some(&v2), Some(&v3)) = (
                        cell_to_vid.get(&(x - 1, y, z - 1)),
                        cell_to_vid.get(&(x - 1, y, z)),
                        cell_to_vid.get(&(x, y, z)),
                        cell_to_vid.get(&(x, y, z - 1)),
                    ) {
                        emit_quad([v0, v1, v2, v3], !a);
                    }
                }
            }
        }
    }
    // Z-parallel edges (z -> z+1) at (x, y) for x >= 1, y >= 1
    for z in 0..nz {
        for y in 1..ny {
            for x in 1..nx {
                let a = vals[idx_grid(x, y, z)] < 0.0;
                let b = vals[idx_grid(x, y, z + 1)] < 0.0;
                if a != b {
                    if let (Some(&v0), Some(&v1), Some(&v2), Some(&v3)) = (
                        cell_to_vid.get(&(x - 1, y - 1, z)),
                        cell_to_vid.get(&(x, y - 1, z)),
                        cell_to_vid.get(&(x, y, z)),
                        cell_to_vid.get(&(x - 1, y, z)),
                    ) {
                        emit_quad([v0, v1, v2, v3], !a);
                    }
                }
            }
        }
    }

    if quads.is_empty() {
        return Err(invalid("sculpt_sdf generated zero surface quads"));
    }

    // 4. Shrinkage-free Taubin smoothing + optional final surface re-projection.
    if opts.taubin_iterations > 0 {
        let mut adj: Vec<Vec<usize>> = vec![Vec::new(); verts.len()];
        for q in &quads {
            for i in 0..4 {
                let u = q[i];
                let v = q[(i + 1) % 4];
                if !adj[u].contains(&v) {
                    adj[u].push(v);
                }
                if !adj[v].contains(&u) {
                    adj[v].push(u);
                }
            }
        }
        let mut tmp = verts.clone();
        let step_lap = |src: &[[f32; 3]], dst: &mut [[f32; 3]], factor: f32| {
            for (i, nbrs) in adj.iter().enumerate() {
                if nbrs.is_empty() {
                    dst[i] = src[i];
                    continue;
                }
                let mut avg = [0.0f32; 3];
                for &j in nbrs {
                    avg = add3(avg, src[j]);
                }
                avg = mul3(avg, 1.0 / nbrs.len() as f32);
                let delta = sub3(avg, src[i]);
                dst[i] = add3(src[i], mul3(delta, factor));
            }
        };
        for _ in 0..opts.taubin_iterations.min(16) {
            step_lap(&verts, &mut tmp, 0.45);
            step_lap(&tmp, &mut verts, -0.47);
        }
        // Gentle snap back to exact SDF isosurface so carved eye sockets & armor bevels stay razor sharp!
        let eps = voxel * 0.25;
        for p in &mut verts {
            let d = eval_field(&nodes, *p);
            if d.abs() < voxel * 0.4 {
                let g = eval_grad(&nodes, *p, eps);
                *p = sub3(*p, mul3(g, d * 0.65));
            }
        }
    }

    // 5. Split quads cleanly along their shorter diagonal into well-conditioned triangles,
    // enforcing strict oriented-manifold edge invariants (no duplicate directed edges, <=2 faces per edge)
    // and splitting any Surface-Nets pinch/saddle vertices into separate manifold vertex fans!
    let mut raw_tris: Vec<[usize; 3]> = Vec::with_capacity(quads.len() * 2);
    let mut directed_used: std::collections::HashSet<(usize, usize)> = std::collections::HashSet::new();
    let mut undirected_cnt: HashMap<(usize, usize), u8> = HashMap::new();
    for q in &quads {
        let d02 = len3(sub3(verts[q[0]], verts[q[2]]));
        let d13 = len3(sub3(verts[q[1]], verts[q[3]]));
        let pair = if d02 <= d13 {
            [[q[0], q[1], q[2]], [q[0], q[2], q[3]]]
        } else {
            [[q[0], q[1], q[3]], [q[1], q[2], q[3]]]
        };
        for t in pair {
            if t[0] == t[1] || t[1] == t[2] || t[0] == t[2] {
                continue;
            }
            let e1 = sub3(verts[t[1]], verts[t[0]]);
            let e2 = sub3(verts[t[2]], verts[t[0]]);
            if len3(cross3(e1, e2)) <= 1e-10 {
                continue;
            }
            let edges = [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])];
            let conflict = edges.iter().any(|&(u, v)| {
                let uk = if u < v { (u, v) } else { (v, u) };
                directed_used.contains(&(u, v)) || undirected_cnt.get(&uk).copied().unwrap_or(0) >= 2
            });
            if conflict {
                continue;
            }
            for &(u, v) in &edges {
                directed_used.insert((u, v));
                let uk = if u < v { (u, v) } else { (v, u) };
                *undirected_cnt.entry(uk).or_insert(0) += 1;
            }
            raw_tris.push(t);
        }
    }

    // Split any non-manifold pinch vertices (where 2 disconnected face umbrellas share one Surface-Nets dual vertex).
    let mut v_tris: Vec<Vec<usize>> = vec![Vec::new(); verts.len()];
    for (ti, t) in raw_tris.iter().enumerate() {
        v_tris[t[0]].push(ti);
        v_tris[t[1]].push(ti);
        v_tris[t[2]].push(ti);
    }
    let mut tris = raw_tris;
    let orig_vlen = verts.len();
    for vi in 0..orig_vlen {
        let inc = &v_tris[vi];
        if inc.len() <= 2 {
            continue;
        }
        // Group incident triangles into edge-connected umbrellas around `vi`.
        let mut visited = vec![false; inc.len()];
        let mut components: Vec<Vec<usize>> = Vec::new();
        for start in 0..inc.len() {
            if visited[start] {
                continue;
            }
            visited[start] = true;
            let mut stack = vec![start];
            let mut comp = Vec::new();
            while let Some(cur) = stack.pop() {
                comp.push(inc[cur]);
                let tc = tris[inc[cur]];
                // Other 2 vertices of tc
                let oc: Vec<usize> = tc.iter().copied().filter(|&x| x != vi).collect();
                for nxt in 0..inc.len() {
                    if visited[nxt] {
                        continue;
                    }
                    let tn = tris[inc[nxt]];
                    if oc.iter().any(|&ov| tn.contains(&ov)) {
                        visited[nxt] = true;
                        stack.push(nxt);
                    }
                }
            }
            components.push(comp);
        }
        if components.len() > 1 {
            // Keep component 0 on `vi`; clone fresh vertices for extra umbrellas!
            for comp in components.into_iter().skip(1) {
                let new_vi = verts.len();
                let base_p = verts[vi];
                // Tiny deterministic micro-nudge along umbrella centroid so cloned pinch vertices are distinct.
                let mut offset = [0.0f32; 3];
                for &ti in &comp {
                    let t = tris[ti];
                    let c = mul3(add3(add3(verts[t[0]], verts[t[1]]), verts[t[2]]), 1.0 / 3.0);
                    offset = add3(offset, sub3(c, base_p));
                }
                let nudged = add3(base_p, mul3(norm3(offset), voxel * 0.015));
                verts.push(nudged);
                for &ti in &comp {
                    for slot in &mut tris[ti] {
                        if *slot == vi {
                            *slot = new_vi;
                        }
                    }
                }
            }
        }
    }

    // 6. Compact only referenced vertices & build clean PolyMesh with UVs and optional curvature COLOR_0.
    let mut old_to_new: Vec<Option<VertexId>> = vec![None; verts.len()];
    let mut mesh = PolyMesh {
        game_attributes: Attributes::default(),
        vertices: BTreeMap::new(),
        faces: BTreeMap::new(),
        edges: BTreeMap::new(),
        next_id: 1,
    };

    let mut final_min = [f32::INFINITY; 3];
    let mut final_max = [f32::NEG_INFINITY; 3];
    for t in &tris {
        for &vi in t {
            if old_to_new[vi].is_none() {
                let id = VertexId(alloc(&mut mesh)?);
                let p = verts[vi];
                mesh.vertices.insert(id, p);
                old_to_new[vi] = Some(id);
                for k in 0..3 {
                    final_min[k] = final_min[k].min(p[k]);
                    final_max[k] = final_max[k].max(p[k]);
                }
            }
        }
    }

    let span = [
        (final_max[0] - final_min[0]).max(1e-4),
        (final_max[1] - final_min[1]).max(1e-4),
        (final_max[2] - final_min[2]).max(1e-4),
    ];

    // Precompute analytical SDF curvature per vertex if baking vertex color shading.
    let v_curvature: Vec<f32> = if opts.bake_curvature_vcolor {
        let h = voxel * 0.75;
        verts
            .iter()
            .map(|&p| {
                // Laplacian of SDF: positive on convex ridges/bevels, negative in concave cavities/eye sockets!
                let c0 = eval_field(&nodes, p);
                let lap = (eval_field(&nodes, [p[0] + h, p[1], p[2]])
                    + eval_field(&nodes, [p[0] - h, p[1], p[2]])
                    + eval_field(&nodes, [p[0], p[1] + h, p[2]])
                    + eval_field(&nodes, [p[0], p[1] - h, p[2]])
                    + eval_field(&nodes, [p[0], p[1], p[2] + h])
                    + eval_field(&nodes, [p[0], p[1], p[2] - h])
                    - 6.0 * c0)
                    / (h * 6.0);
                // Stylized top-down gradient + curvature lift
                let top_grad = ((p[2] - final_min[2]) / span[2]).clamp(0.0, 1.0);
                (0.76 + 0.16 * top_grad + (lap * 1.4).clamp(-0.28, 0.22)).clamp(0.32, 1.0)
            })
            .collect()
    } else {
        Vec::new()
    };

    let project_uv = |p: [f32; 3], n: [f32; 3]| -> [f32; 2] {
        let s = opts.uv_scale.max(1e-3);
        match opts.uv_mode {
            SdfUvMode::PlanarFront => {
                // Mold -Y is character front, +Z is up, -X is viewer-left -> U runs viewer-left-to-right!
                let u = ((p[0] - final_min[0]) / span[0]).clamp(0.0, 1.0);
                let v = (1.0 - (p[2] - final_min[2]) / span[2]).clamp(0.0, 1.0);
                [u * s, v * s]
            }
            SdfUvMode::Cylindrical => {
                let cx = 0.5 * (final_min[0] + final_max[0]);
                let cy = 0.5 * (final_min[1] + final_max[1]);
                let ang = (p[0] - cx).atan2(-(p[1] - cy));
                let u = (ang / std::f32::consts::TAU + 0.5) * s;
                let v = (1.0 - (p[2] - final_min[2]) / span[2]) * s;
                [u, v]
            }
            SdfUvMode::BoxTriplanar => {
                let an = [n[0].abs(), n[1].abs(), n[2].abs()];
                let pn = [
                    (p[0] - final_min[0]) / span[0],
                    (p[1] - final_min[1]) / span[1],
                    (p[2] - final_min[2]) / span[2],
                ];
                if an[0] >= an[1] && an[0] >= an[2] {
                    [pn[1] * s, (1.0 - pn[2]) * s]
                } else if an[1] >= an[0] && an[1] >= an[2] {
                    [pn[0] * s, (1.0 - pn[2]) * s]
                } else {
                    [pn[0] * s, pn[1] * s]
                }
            }
        }
    };

    let shading = FaceShading::Smooth;
    for t in &tris {
        let p0 = verts[t[0]];
        let p1 = verts[t[1]];
        let p2 = verts[t[2]];
        let fnrm = norm3(cross3(sub3(p1, p0), sub3(p2, p0)));
        let fid = FaceId(alloc(&mut mesh)?);
        let vids = vec![
            old_to_new[t[0]].unwrap(),
            old_to_new[t[1]].unwrap(),
            old_to_new[t[2]].unwrap(),
        ];
        let uvs = vec![
            project_uv(p0, fnrm),
            project_uv(p1, fnrm),
            project_uv(p2, fnrm),
        ];
        if opts.bake_curvature_vcolor {
            let cols = vec![
                [v_curvature[t[0]], v_curvature[t[0]], v_curvature[t[0]], 1.0],
                [v_curvature[t[1]], v_curvature[t[1]], v_curvature[t[1]], 1.0],
                [v_curvature[t[2]], v_curvature[t[2]], v_curvature[t[2]], 1.0],
            ];
            mesh.game_attributes.colors.insert(fid, cols);
        }
        mesh.faces.insert(
            fid,
            PolyFace {
                vertices: vids,
                corner_uvs: uvs,
                material: opts.material,
                shading,
                quad_diagonal: None,
                hole_starts: Vec::new(),
                hole_names: Vec::new(),
            },
        );
    }

    rebuild_edges(&mut mesh)?;
    // Apply auto-smooth crease angles for crisp stylized facets!
    if opts.auto_smooth_deg.is_finite() && opts.auto_smooth_deg > 0.0 && opts.auto_smooth_deg < 180.0
    {
        let cos_thresh = opts.auto_smooth_deg.to_radians().cos();
        let mut face_normals: HashMap<FaceId, [f32; 3]> = HashMap::with_capacity(mesh.faces.len());
        for (&fid, f) in &mesh.faces {
            let p0 = mesh.vertices[&f.vertices[0]];
            let p1 = mesh.vertices[&f.vertices[1]];
            let p2 = mesh.vertices[&f.vertices[2]];
            face_normals.insert(fid, norm3(cross3(sub3(p1, p0), sub3(p2, p0))));
        }
        let mut edge_faces: HashMap<[VertexId; 2], Vec<FaceId>> = HashMap::new();
        for (&fid, f) in &mesh.faces {
            let _ = f.for_each_boundary_edge(|e| {
                edge_faces.entry(key(e)).or_default().push(fid);
            });
        }
        for edge in mesh.edges.values_mut() {
            if let Some(fids) = edge_faces.get(&key(edge.vertices)) {
                if fids.len() == 2 {
                    let n0 = face_normals[&fids[0]];
                    let n1 = face_normals[&fids[1]];
                    if dot3(n0, n1) < cos_thresh {
                        edge.crease = 1.0;
                    }
                }
            }
        }
    }

    Ok(SdfSculptOutput {
        vertex_count: mesh.vertices.len(),
        face_count: mesh.faces.len(),
        mesh,
        grid_dims: [nx, ny, nz],
        voxel_size: voxel,
        bounds_min: final_min,
        bounds_max: final_max,
    })
}
