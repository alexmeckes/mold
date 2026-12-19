//! Procedural environmental props: gravity-sagging catenary cables/chains and
//! alpha-cutout foliage/grass card clusters with embedded RGBA PNG textures.
use super::*;
use std::f64::consts::{PI, TAU};

/// Geometry style for procedural catenary cables.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CableStyle {
    SmoothTube,
    ChainLinks,
}

/// Parameters for [`build_catenary_cable`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct CatenaryCableOptions {
    pub start: [f32; 3],
    pub end: [f32; 3],
    pub sag: f32,
    pub radius: f32,
    pub segments: u32,
    pub radial_sides: u32,
    pub style: CableStyle,
    pub capped: bool,
}

impl Default for CatenaryCableOptions {
    fn default() -> Self {
        Self {
            start: [-2.0, 0.0, 2.0],
            end: [2.0, 0.0, 2.0],
            sag: 0.6,
            radius: 0.04,
            segments: 16,
            radial_sides: 8,
            style: CableStyle::SmoothTube,
            capped: true,
        }
    }
}

/// Botanical silhouette preset for [`build_foliage_cards`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FoliageCardKind {
    GrassTuft,
    FernCluster,
    LeafSprig,
    BushCluster,
}

impl FoliageCardKind {
    fn slug(self) -> &'static str {
        match self {
            Self::GrassTuft => "grass_tuft",
            Self::FernCluster => "fern_cluster",
            Self::LeafSprig => "leaf_sprig",
            Self::BushCluster => "bush_cluster",
        }
    }
}

/// Parameters for [`build_foliage_cards`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct FoliageCardOptions {
    pub kind: FoliageCardKind,
    pub card_count: u32,
    pub width: f32,
    pub height: f32,
    pub arch: f32,
    pub texture_resolution: u32,
    pub seed: u64,
    pub base_color: Option<[f32; 3]>,
}

impl Default for FoliageCardOptions {
    fn default() -> Self {
        Self {
            kind: FoliageCardKind::GrassTuft,
            card_count: 4,
            width: 0.6,
            height: 0.7,
            arch: 0.25,
            texture_resolution: 128,
            seed: 1,
            base_color: None,
        }
    }
}

/// Generated alpha-cutout foliage card cluster with its PBR mask material and embedded RGBA PNG.
#[derive(Clone, Debug)]
pub struct FoliageCardAsset {
    pub mesh: PolyMesh,
    pub material: export::Material,
    pub embedded_textures: export::EmbeddedTextures,
    pub card_count: u32,
    pub alpha_coverage: f32,
}

fn norm3(v: [f64; 3]) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn add3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn scale3(v: [f64; 3], s: f64) -> [f64; 3] {
    [v[0] * s, v[1] * s, v[2] * s]
}

fn normalize3(v: [f64; 3]) -> Result<[f64; 3], ModelError> {
    let n = norm3(v);
    if !n.is_finite() || n <= 1e-12 {
        return Err(invalid("zero or nonfinite direction vector"));
    }
    Ok([v[0] / n, v[1] / n, v[2] / n])
}

/// Solve `(cosh(k) - 1) / k = target` for `k > 0` using monotonic bisection.
fn solve_catenary_k(target: f64) -> f64 {
    if target <= 1e-7 {
        return 2.0 * target;
    }
    let mut lo = 0.0_f64;
    let mut hi = 1.0_f64;
    while ((hi.cosh() - 1.0) / hi) < target && hi < 20.0 {
        hi = (hi * 2.0).min(20.0);
    }
    if hi >= 20.0 && ((hi.cosh() - 1.0) / hi) < target {
        return 20.0;
    }
    for _ in 0..64 {
        let mid = 0.5 * (lo + hi);
        if mid <= 1e-12 {
            lo = mid;
            continue;
        }
        let val = (mid.cosh() - 1.0) / mid;
        if val < target {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

/// Sample `segments + 1` points along the hyperbolic catenary from `start` to `end` with midpoint
/// gravity drop `sag` along `-Z`, reusing `pts` storage.
fn sample_catenary_points_into(
    start: [f64; 3],
    end: [f64; 3],
    sag: f64,
    segments: usize,
    pts: &mut Vec<[f64; 3]>,
) -> f64 {
    let delta = sub3(end, start);
    let span_xy = delta[0].hypot(delta[1]);
    let chord = norm3(delta);
    let use_sag = sag > 0.0 && span_xy > 1e-4 * chord;
    let k = if use_sag {
        solve_catenary_k(2.0 * sag / span_xy)
    } else {
        0.0
    };
    let cosh_k = k.cosh();
    let denom = cosh_k - 1.0;

    pts.clear();
    if pts.capacity() < segments + 1 {
        pts.reserve(segments + 1 - pts.capacity());
    }
    for i in 0..=segments {
        if i == 0 {
            pts.push(start);
            continue;
        }
        if i == segments {
            pts.push(end);
            continue;
        }
        let t = i as f64 / segments as f64;
        let u = 2.0 * t - 1.0;
        let mut p = [
            start[0] + delta[0] * t,
            start[1] + delta[1] * t,
            start[2] + delta[2] * t,
        ];
        if use_sag {
            let drop_frac = if k < 1e-3 {
                1.0 - u * u
            } else {
                ((cosh_k - (k * u).cosh()) / denom).clamp(0.0, 1.0)
            };
            p[2] -= sag * drop_frac;
        }
        pts.push(p);
    }
    k
}

/// Sample `segments + 1` points along the hyperbolic catenary from `start` to `end` with midpoint
/// gravity drop `sag` along `-Z`.
fn sample_catenary_points(
    start: [f64; 3],
    end: [f64; 3],
    sag: f64,
    segments: usize,
) -> (Vec<[f64; 3]>, f64) {
    let mut pts = Vec::with_capacity(segments + 1);
    let k = sample_catenary_points_into(start, end, sag, segments, &mut pts);
    (pts, k)
}

/// Verify both continuous curvature radius (`> 2.0 * bound_r`) and discrete segment bend clearance
/// so swept rings or rigid chain links never self-intersect along tight bends.
fn catenary_sag_is_safe(
    start: [f64; 3],
    end: [f64; 3],
    sag: f64,
    segments: usize,
    bound_r: f64,
    pts: &mut Vec<[f64; 3]>,
) -> bool {
    if sag <= 0.0 {
        return true;
    }
    let delta = sub3(end, start);
    let span_xy = delta[0].hypot(delta[1]);
    let chord = norm3(delta);
    if span_xy <= 1e-4 * chord {
        return true;
    }
    let k = sample_catenary_points_into(start, end, sag, segments, pts);
    let factor = if k < 1e-3 {
        2.0
    } else {
        (k * k) / (k.cosh() - 1.0)
    };
    let z_pp = sag * factor * 4.0 / (span_xy * span_xy);
    let slope = delta[2] / span_xy;
    let kappa_max = z_pp / (1.0 + slope * slope).powf(1.5);
    if kappa_max > 0.0 && (1.0 / kappa_max) <= 2.0 * bound_r {
        return false;
    }

    for i in 1..segments {
        let d_prev = sub3(pts[i], pts[i - 1]);
        let d_next = sub3(pts[i + 1], pts[i]);
        let l_prev = norm3(d_prev);
        let l_next = norm3(d_next);
        if l_prev <= 1e-6 || l_next <= 1e-6 {
            return false;
        }
        let cos_t = (dot(d_prev, d_next) / (l_prev * l_next)).clamp(-1.0, 1.0);
        let theta = cos_t.acos();
        if theta >= 0.75 * PI {
            return false;
        }
        let miter = bound_r * (0.5 * theta).tan();
        if miter >= 0.32 * l_prev.min(l_next) {
            return false;
        }
    }
    true
}

/// Clamp `sag` smoothly so both analytic curvature radius (`> 1.5 * radius`) and discrete ring
/// clearances guarantee zero self-intersections.
fn clamp_safe_sag(start: [f64; 3], end: [f64; 3], sag: f64, segments: usize, bound_r: f64) -> f64 {
    if sag <= 0.0 {
        return sag;
    }
    let mut pts_buf = Vec::with_capacity(segments + 1);
    if catenary_sag_is_safe(start, end, sag, segments, bound_r, &mut pts_buf) {
        return sag;
    }
    let mut lo = 0.0_f64;
    let mut hi = sag;
    for _ in 0..24 {
        let mid = 0.5 * (lo + hi);
        if catenary_sag_is_safe(start, end, mid, segments, bound_r, &mut pts_buf) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo
}

struct StationFrame {
    #[allow(dead_code)]
    tangent: [f64; 3],
    normal: [f64; 3],
    binormal: [f64; 3],
}

/// Compute smooth parallel-transport (Bishop) frames along `pts`.
fn compute_bishop_frames(pts: &[[f64; 3]]) -> Result<Vec<StationFrame>, ModelError> {
    let n = pts.len();
    if n < 2 {
        return Err(invalid("catenary requires at least 2 stations"));
    }
    let mut tangents = Vec::with_capacity(n);
    for i in 0..n {
        let t = if i == 0 {
            normalize3(sub3(pts[1], pts[0]))?
        } else if i + 1 == n {
            normalize3(sub3(pts[n - 1], pts[n - 2]))?
        } else {
            let a = normalize3(sub3(pts[i], pts[i - 1]))?;
            let b = normalize3(sub3(pts[i + 1], pts[i]))?;
            let sum = add3(a, b);
            if norm3(sum) > 1e-8 {
                normalize3(sum)?
            } else {
                a
            }
        };
        tangents.push(t);
    }

    let t0 = tangents[0];
    let ref_up = if t0[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let mut normal = normalize3(sub3(ref_up, scale3(t0, dot(ref_up, t0))))?;
    let mut frames = Vec::with_capacity(n);
    frames.push(StationFrame {
        tangent: t0,
        normal,
        binormal: normalize3(cross(t0, normal))?,
    });

    for i in 1..n {
        let prev_t = tangents[i - 1];
        let t = tangents[i];
        let c = dot(prev_t, t).clamp(-1.0, 1.0);
        if c > -0.999999 {
            let axis = cross(prev_t, t);
            let axn = cross(axis, normal);
            let axaxn = cross(axis, axn);
            let inv = 1.0 / (1.0 + c);
            normal = [
                normal[0] + axn[0] + axaxn[0] * inv,
                normal[1] + axn[1] + axaxn[1] * inv,
                normal[2] + axn[2] + axaxn[2] * inv,
            ];
        }
        normal = normalize3(sub3(normal, scale3(t, dot(normal, t))))?;
        let binormal = normalize3(cross(t, normal))?;
        frames.push(StationFrame {
            tangent: t,
            normal,
            binormal,
        });
    }
    Ok(frames)
}

fn to_f32_point(p: [f64; 3]) -> Result<[f32; 3], ModelError> {
    let out = [p[0] as f32, p[1] as f32, p[2] as f32];
    if out.iter().any(|v| !v.is_finite()) {
        return Err(invalid("generated vertex exceeds finite f32 range"));
    }
    Ok(out)
}

const CHAIN_LINK_SIDES: usize = 8;

struct ChainLinkTables {
    cos: [f64; CHAIN_LINK_SIDES],
    sin: [f64; CHAIN_LINK_SIDES],
    cap_uvs: [[f32; 2]; CHAIN_LINK_SIDES],
    v_coords: [f32; CHAIN_LINK_SIDES + 1],
}

impl ChainLinkTables {
    fn new() -> Self {
        let mut cos = [0.0_f64; CHAIN_LINK_SIDES];
        let mut sin = [0.0_f64; CHAIN_LINK_SIDES];
        let mut cap_uvs = [[0.0_f32; 2]; CHAIN_LINK_SIDES];
        let mut v_coords = [0.0_f32; CHAIN_LINK_SIDES + 1];
        for j in 0..CHAIN_LINK_SIDES {
            let a = (j as f64 + 0.5) * TAU / CHAIN_LINK_SIDES as f64;
            let c = a.cos();
            let s = a.sin();
            cos[j] = c;
            sin[j] = s;
            cap_uvs[j] = [0.5 + 0.45 * c as f32, 0.5 + 0.45 * s as f32];
            v_coords[j] = j as f32 / CHAIN_LINK_SIDES as f32;
        }
        v_coords[CHAIN_LINK_SIDES] = 1.0_f32;
        Self {
            cos,
            sin,
            cap_uvs,
            v_coords,
        }
    }
}

struct ChainLinkSpec {
    center: [f64; 3],
    tangent: [f64; 3],
    wide_axis: [f64; 3],
    thin_axis: [f64; 3],
    half_len: f64,
    half_width: f64,
    half_thick: f64,
    u0: f32,
    u1: f32,
}

fn emit_chain_link(
    mesh: &mut PolyMesh,
    spec: &ChainLinkSpec,
    tables: &ChainLinkTables,
) -> Result<(), ModelError> {
    // Four convex longitudinal stations forming a beveled octagonal stadium link.
    let stations: [(f64, f64, f64, f32); 4] = [
        (
            -spec.half_len,
            0.42 * spec.half_width,
            0.55 * spec.half_thick,
            spec.u0,
        ),
        (
            -0.68 * spec.half_len,
            spec.half_width,
            spec.half_thick,
            spec.u0 + (spec.u1 - spec.u0) * 0.22,
        ),
        (
            0.68 * spec.half_len,
            spec.half_width,
            spec.half_thick,
            spec.u0 + (spec.u1 - spec.u0) * 0.78,
        ),
        (
            spec.half_len,
            0.42 * spec.half_width,
            0.55 * spec.half_thick,
            spec.u1,
        ),
    ];

    let mut rings = [[VertexId(0); CHAIN_LINK_SIDES]; 4];
    for (r, &(s, rx, ry, _)) in stations.iter().enumerate() {
        let base = add3(spec.center, scale3(spec.tangent, s));
        for (j, slot) in rings[r].iter_mut().enumerate() {
            let p = add3(
                base,
                add3(
                    scale3(spec.wide_axis, rx * tables.cos[j]),
                    scale3(spec.thin_axis, ry * tables.sin[j]),
                ),
            );
            *slot = add_vertex(mesh, to_f32_point(p)?)?;
        }
    }

    for r in 0..3 {
        let ua = stations[r].3;
        let ub = stations[r + 1].3;
        for j in 0..CHAIN_LINK_SIDES {
            let jn = (j + 1) % CHAIN_LINK_SIDES;
            let va = tables.v_coords[j];
            let vb = tables.v_coords[j + 1];
            let v00 = rings[r][j];
            let v01 = rings[r][jn];
            let v11 = rings[r + 1][jn];
            let v10 = rings[r + 1][j];
            add_face(
                mesh,
                vec![v00, v01, v11],
                vec![[ua, va], [ua, vb], [ub, vb]],
                0,
            )?;
            add_face(
                mesh,
                vec![v00, v11, v10],
                vec![[ua, va], [ub, vb], [ub, va]],
                0,
            )?;
        }
    }

    let c_start = add_vertex(
        mesh,
        to_f32_point(add3(spec.center, scale3(spec.tangent, -spec.half_len)))?,
    )?;
    let c_end = add_vertex(
        mesh,
        to_f32_point(add3(spec.center, scale3(spec.tangent, spec.half_len)))?,
    )?;
    for j in 0..CHAIN_LINK_SIDES {
        let jn = (j + 1) % CHAIN_LINK_SIDES;
        let uv0 = tables.cap_uvs[j];
        let uv1 = tables.cap_uvs[jn];
        add_face(
            mesh,
            vec![c_start, rings[0][jn], rings[0][j]],
            vec![[0.5, 0.5], uv1, uv0],
            0,
        )?;
        add_face(
            mesh,
            vec![c_end, rings[3][j], rings[3][jn]],
            vec![[0.5, 0.5], uv0, uv1],
            0,
        )?;
    }
    Ok(())
}

/// Build a gravity-sagging hyperbolic catenary cable (`SmoothTube`) or alternating rigid chain
/// (`ChainLinks`) between `options.start` and `options.end`.
pub fn build_catenary_cable(options: &CatenaryCableOptions) -> Result<PolyMesh, ModelError> {
    if options
        .start
        .iter()
        .chain(&options.end)
        .any(|v| !v.is_finite())
    {
        return Err(invalid("catenary cable start and end must be finite"));
    }
    let start = options.start.map(f64::from);
    let end = options.end.map(f64::from);
    let chord = norm3(sub3(end, start));
    if !chord.is_finite() || chord <= 1e-4 {
        return Err(invalid(
            "catenary cable start and end separation must exceed 1e-4",
        ));
    }
    if !options.sag.is_finite() || !(0.0..=50.0).contains(&options.sag) {
        return Err(invalid("catenary cable sag must be finite in 0.0..=50.0"));
    }
    if !options.radius.is_finite() || !(1e-4..=5.0).contains(&options.radius) {
        return Err(invalid(
            "catenary cable radius must be finite in 1e-4..=5.0",
        ));
    }
    if !(4..=64).contains(&options.segments) {
        return Err(invalid("catenary cable segments must be in 4..=64"));
    }
    if !(3..=16).contains(&options.radial_sides) {
        return Err(invalid("catenary cable radial_sides must be in 3..=16"));
    }

    let segs = options.segments as usize;
    let sides = options.radial_sides as usize;
    let radius = f64::from(options.radius);
    let bound_r = match options.style {
        CableStyle::SmoothTube => radius,
        CableStyle::ChainLinks => (1.5 * radius).min(0.42 * (chord / segs as f64)) * 1.15,
    };
    let eff_sag = clamp_safe_sag(start, end, f64::from(options.sag), segs, bound_r);
    let (pts, _) = sample_catenary_points(start, end, eff_sag, segs);
    let frames = compute_bishop_frames(&pts)?;

    let mut arc = Vec::with_capacity(segs + 1);
    let mut seg_lens = Vec::with_capacity(segs);
    arc.push(0.0_f64);
    for i in 0..segs {
        let len = norm3(sub3(pts[i + 1], pts[i]));
        seg_lens.push(len);
        arc.push(arc[i] + len);
    }
    let total_arc = arc[segs].max(1e-8);

    let mut mesh = PolyMesh::default();
    match options.style {
        CableStyle::SmoothTube => {
            // Hoist invariant ring trigonometry, cap UVs, and V coordinates outside the sweep loop.
            let mut ring_r_trig = [(0.0_f64, 0.0_f64); 16];
            let mut cap_uvs = [[0.0_f32; 2]; 16];
            let mut v_coords = [0.0_f32; 17];
            for j in 0..sides {
                let phi = j as f64 * TAU / sides as f64;
                let c = phi.cos();
                let s = phi.sin();
                ring_r_trig[j] = (radius * c, radius * s);
                cap_uvs[j] = [0.5 + 0.45 * c as f32, 0.5 + 0.45 * s as f32];
                v_coords[j] = j as f32 / sides as f32;
            }
            v_coords[sides] = 1.0_f32;

            let mut rings = Vec::with_capacity((segs + 1) * sides);
            for (&p, f) in pts.iter().zip(&frames) {
                for &(rc, rs) in &ring_r_trig[..sides] {
                    let radial = add3(scale3(f.normal, rc), scale3(f.binormal, rs));
                    rings.push(add_vertex(&mut mesh, to_f32_point(add3(p, radial))?)?);
                }
            }

            for i in 0..segs {
                let u0 = (arc[i] / total_arc) as f32;
                let u1 = (arc[i + 1] / total_arc) as f32;
                let row0 = i * sides;
                let row1 = (i + 1) * sides;
                for j in 0..sides {
                    let jn = (j + 1) % sides;
                    let v0 = v_coords[j];
                    let v1 = v_coords[j + 1];
                    let v00 = rings[row0 + j];
                    let v01 = rings[row0 + jn];
                    let v11 = rings[row1 + jn];
                    let v10 = rings[row1 + j];
                    add_face(
                        &mut mesh,
                        vec![v00, v01, v11],
                        vec![[u0, v0], [u0, v1], [u1, v1]],
                        0,
                    )?;
                    add_face(
                        &mut mesh,
                        vec![v00, v11, v10],
                        vec![[u0, v0], [u1, v1], [u1, v0]],
                        0,
                    )?;
                }
            }

            if options.capped {
                let c_start = add_vertex(&mut mesh, to_f32_point(pts[0])?)?;
                let c_end = add_vertex(&mut mesh, to_f32_point(pts[segs])?)?;
                let end_row = segs * sides;
                for j in 0..sides {
                    let jn = (j + 1) % sides;
                    let uv0 = cap_uvs[j];
                    let uv1 = cap_uvs[jn];
                    add_face(
                        &mut mesh,
                        vec![c_start, rings[jn], rings[j]],
                        vec![[0.5, 0.5], uv1, uv0],
                        0,
                    )?;
                    add_face(
                        &mut mesh,
                        vec![c_end, rings[end_row + j], rings[end_row + jn]],
                        vec![[0.5, 0.5], uv0, uv1],
                        0,
                    )?;
                }
            }
        }
        CableStyle::ChainLinks => {
            // Compute segment unit directions and interior bend angles for separating-plane clearance.
            let mut seg_dirs = Vec::with_capacity(segs);
            for i in 0..segs {
                let d = sub3(pts[i + 1], pts[i]);
                let len = seg_lens[i];
                if !len.is_finite() || len <= 1e-12 {
                    return Err(invalid("zero or nonfinite direction vector"));
                }
                seg_dirs.push([d[0] / len, d[1] / len, d[2] / len]);
            }
            let mut joint_tan = vec![0.0_f64; segs + 1];
            for i in 1..segs {
                let cos_t = dot(seg_dirs[i - 1], seg_dirs[i]).clamp(-1.0, 1.0);
                joint_tan[i] = (0.5 * cos_t.acos()).tan();
            }

            let link_tables = ChainLinkTables::new();
            for i in 0..segs {
                let center = scale3(add3(pts[i], pts[i + 1]), 0.5);
                let seg_len = seg_lens[i];
                let tangent = seg_dirs[i];
                let avg_n = add3(frames[i].normal, frames[i + 1].normal);
                let n_proj = sub3(avg_n, scale3(tangent, dot(avg_n, tangent)));
                let local_n = if norm3(n_proj) > 1e-8 {
                    normalize3(n_proj)?
                } else {
                    let ref_v = if tangent[2].abs() < 0.9 {
                        [0.0, 0.0, 1.0]
                    } else {
                        [1.0, 0.0, 0.0]
                    };
                    normalize3(sub3(ref_v, scale3(tangent, dot(ref_v, tangent))))?
                };
                let local_b = normalize3(cross(tangent, local_n))?;

                // Alternate 0 deg and 90 deg roll while preserving right-handedness cross(T, U) = V.
                let (wide_axis, thin_axis) = if i.is_multiple_of(2) {
                    (local_n, local_b)
                } else {
                    (local_b, scale3(local_n, -1.0))
                };

                let half_width = (1.5 * radius).min(0.42 * seg_len);
                let half_thick = radius.min(0.30 * seg_len);
                let max_tan = joint_tan[i].max(joint_tan[i + 1]);
                let tip_r = (0.42 * half_width).hypot(0.55 * half_thick);
                let shoulder_r = half_width.hypot(half_thick);

                let max_hl_tip = 0.5 * seg_len - tip_r * max_tan - 0.015 * seg_len;
                let max_hl_sh = (0.5 * seg_len - shoulder_r * max_tan - 0.015 * seg_len) / 0.68;
                let half_len = (0.44 * seg_len)
                    .min(max_hl_tip)
                    .min(max_hl_sh)
                    .max(0.18 * seg_len);

                let u0 = (arc[i] / total_arc) as f32;
                let u1 = (arc[i + 1] / total_arc) as f32;
                emit_chain_link(
                    &mut mesh,
                    &ChainLinkSpec {
                        center,
                        tangent,
                        wide_axis,
                        thin_axis,
                        half_len,
                        half_width,
                        half_thick,
                        u0,
                        u1,
                    },
                    &link_tables,
                )?;
            }
        }
    }

    rebuild_edges_with_boundary(&mut mesh)?;
    validate(&mesh)?;
    Ok(mesh)
}

#[derive(Clone, Copy)]
struct SplitMix64(u64);

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self(seed ^ 0x9e37_79b9_7f4a_7c15)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn next_f64(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64) * (1.0 / ((1u64 << 53) as f64))
    }

    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.next_f64()
    }
}

fn smoothstep(edge0: f64, edge1: f64, x: f64) -> f64 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

fn lerp_rgb(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [
        lerp(a[0], b[0], t),
        lerp(a[1], b[1], t),
        lerp(a[2], b[2], t),
    ]
}

fn hash2_u64(ix: i32, iy: i32, seed: u64) -> f64 {
    let mut x = (ix as i64 as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ (iy as i64 as u64).wrapping_mul(0xbf58_476d_1ce4_e5b9)
        ^ seed.wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^= x >> 31;
    ((x >> 11) as f64) * (1.0 / ((1u64 << 53) as f64))
}

fn value_noise_2d(x: f64, y: f64, seed: u64) -> f64 {
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = x - f64::from(ix);
    let fy = y - f64::from(iy);
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uy = fy * fy * (3.0 - 2.0 * fy);
    let n00 = hash2_u64(ix, iy, seed);
    let n10 = hash2_u64(ix + 1, iy, seed);
    let n01 = hash2_u64(ix, iy + 1, seed);
    let n11 = hash2_u64(ix + 1, iy + 1, seed);
    lerp(lerp(n00, n10, ux), lerp(n01, n11, ux), uy)
}

fn fbm_2d(x: f64, y: f64, seed: u64) -> f64 {
    0.65 * value_noise_2d(x, y, seed)
        + 0.35 * value_noise_2d(x * 2.13 + 7.1, y * 2.13 + 3.7, seed.wrapping_add(19))
}

fn apply_tint(
    base_dark: [f64; 3],
    base_light: [f64; 3],
    override_rgb: Option<[f32; 3]>,
) -> ([f64; 3], [f64; 3]) {
    match override_rgb {
        Some(c) => {
            let r = f64::from(c[0]);
            let g = f64::from(c[1]);
            let b = f64::from(c[2]);
            (
                [
                    (r * 0.42).clamp(0.0, 1.0),
                    (g * 0.45).clamp(0.0, 1.0),
                    (b * 0.38).clamp(0.0, 1.0),
                ],
                [
                    (r * 1.18 + 0.04).clamp(0.0, 1.0),
                    (g * 1.18 + 0.05).clamp(0.0, 1.0),
                    (b * 1.10 + 0.02).clamp(0.0, 1.0),
                ],
            )
        }
        None => (base_dark, base_light),
    }
}

struct LeafShapeSpec {
    ax: f64,
    ay: f64,
    dx: f64,
    dy: f64,
    len: f64,
    max_half_w: f64,
    serration: f64,
}

/// Signed distance to a tapered leaf blade anchored at `(spec.ax, spec.ay)` along `(spec.dx, spec.dy)`.
fn eval_tapered_leaf(px: f64, py: f64, spec: &LeafShapeSpec) -> (f64, f64, f64) {
    let rx = px - spec.ax;
    let ry = py - spec.ay;
    let s = rx * spec.dx + ry * spec.dy;
    let p = -rx * spec.dy + ry * spec.dx;
    let t = (s / spec.len).clamp(0.0, 1.0);
    let profile = (PI * t.powf(0.80)).sin().max(0.0);
    let edge_wave = 1.0 + spec.serration * (t * 20.0).sin();
    let hw = spec.max_half_w * (0.08 + 0.92 * profile) * edge_wave;
    let ds = s - t * spec.len;
    let dist = ds.hypot(p) - hw;
    (dist, t, p)
}

fn encode_rgba_png(resolution: u32, rgba: &[u8]) -> Result<Vec<u8>, ModelError> {
    let mut bytes = Vec::with_capacity((rgba.len() / 4).max(256));
    {
        let mut encoder = png::Encoder::new(&mut bytes, resolution, resolution);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| invalid(format!("failed to write RGBA PNG header: {e}")))?;
        writer
            .write_image_data(rgba)
            .map_err(|e| invalid(format!("failed to encode RGBA PNG image: {e}")))?;
    }
    Ok(bytes)
}

struct GrassBladeSpec {
    x0: f64,
    height: f64,
    lean: f64,
    base_half_w: f64,
    shade: f64,
}

struct BushLeafSpec {
    cx: f64,
    cy: f64,
    cos_a: f64,
    sin_a: f64,
    rx: f64,
    ry: f64,
    min_r: f64,
    layer: f64,
}

#[derive(Clone, Copy, Default)]
struct GrassRowSample {
    cx: f64,
    hw: f64,
    dy: f64,
    shade: f64,
    t: f64,
}

struct FoliageRasterParams<'a> {
    kind: FoliageCardKind,
    res: usize,
    res_f: f64,
    aa: f64,
    seed: u64,
    stem_sway: f64,
    dark_col: [f64; 3],
    light_col: [f64; 3],
    grass_blades: &'a [GrassBladeSpec],
    fern_leaflets: &'a [(LeafShapeSpec, f64)],
    fern_tip: &'a LeafShapeSpec,
    sprig_leaves: &'a [(LeafShapeSpec, f64)],
    bush_leaves: &'a [BushLeafSpec],
}

fn rasterize_foliage_band(
    y_start: usize,
    params: &FoliageRasterParams<'_>,
    band_rgba: &mut [u8],
) -> usize {
    let res = params.res;
    let res_f = params.res_f;
    let aa = params.aa;
    let row_stride = res * 4;
    let mut opaque_pixels = 0usize;

    for (local_y, row_rgba) in band_rgba.chunks_exact_mut(row_stride).enumerate() {
        let py = y_start + local_y;
        let h = 1.0 - (py as f64 + 0.5) / res_f; // 0 at bottom of PNG, 1 at top

        let mut grass_row = [GrassRowSample::default(); 9];
        if params.kind == FoliageCardKind::GrassTuft {
            for (slot, b) in grass_row.iter_mut().zip(params.grass_blades) {
                let t_raw = h / b.height;
                let t = t_raw.clamp(0.0, 1.0);
                let cx = b.x0 + b.lean * t * (0.42 + 0.58 * t);
                let hw = b.base_half_w * (1.0 - t).powf(0.82);
                let dy = (h - t * b.height).abs();
                *slot = GrassRowSample {
                    cx,
                    hw,
                    dy,
                    shade: b.shade,
                    t,
                };
            }
        }

        let fern_stem_x = 0.5 + params.stem_sway * h * h;
        let fern_stem_t = ((h - 0.02) / 0.90).clamp(0.0, 1.0);
        let fern_stem_dy = h - (0.02 + fern_stem_t * 0.90);
        let fern_stem_hw = 0.015 * (1.0 - 0.65 * fern_stem_t);

        let sprig_stem_t = ((h - 0.03) / 0.74).clamp(0.0, 1.0);
        let sprig_stem_dy = h - (0.03 + sprig_stem_t * 0.74);
        let sprig_stem_hw = 0.014 * (1.0 - 0.45 * sprig_stem_t);

        let bush_st_t = ((h - 0.02) / 0.26).clamp(0.0, 1.0);
        let bush_stem_dy = h - (0.02 + bush_st_t * 0.26);

        for (px, dst) in row_rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let x = (px as f64 + 0.5) / res_f;
            let noise = fbm_2d(x * 10.0, h * 10.0, params.seed);
            let (sdf, mut rgb) = match params.kind {
                FoliageCardKind::GrassTuft => {
                    let mut best_d = 1e9_f64;
                    let mut best_shade = 1.0_f64;
                    let mut best_t = h;
                    for b in &grass_row[..params.grass_blades.len()] {
                        let dx = x - b.cx;
                        let d = dx.hypot(b.dy) - b.hw;
                        if d < best_d {
                            best_d = d;
                            best_shade = b.shade;
                            best_t = b.t;
                        }
                    }
                    let mut c = lerp_rgb(params.dark_col, params.light_col, best_t.powf(0.85));
                    let m = best_shade * (0.90 + 0.20 * noise);
                    c = [c[0] * m, c[1] * m, c[2] * m];
                    (best_d, c)
                }
                FoliageCardKind::FernCluster => {
                    let stem_d = (x - fern_stem_x).hypot(fern_stem_dy) - fern_stem_hw;
                    let mut best_d = stem_d;
                    let mut vein_hi = if stem_d < 0.008 { 0.18 } else { 0.0 };
                    let mut leaf_t = h;

                    for (spec, hk) in params.fern_leaflets {
                        let (d, t, p) = eval_tapered_leaf(x, h, spec);
                        if d < best_d {
                            best_d = d;
                            leaf_t = 0.35 * *hk + 0.65 * t;
                            vein_hi = if p.abs() < 0.009 { 0.14 } else { 0.0 };
                        }
                    }
                    // Apical tip leaflet
                    let (d_tip, t_tip, p_tip) = eval_tapered_leaf(x, h, params.fern_tip);
                    if d_tip < best_d {
                        best_d = d_tip;
                        leaf_t = 0.72 + 0.28 * t_tip;
                        vein_hi = if p_tip.abs() < 0.008 { 0.12 } else { 0.0 };
                    }
                    let mut c = lerp_rgb(params.dark_col, params.light_col, leaf_t.clamp(0.0, 1.0));
                    let m = 0.88 + 0.24 * noise + vein_hi;
                    c = [c[0] * m, c[1] * m, c[2] * m];
                    (best_d, c)
                }
                FoliageCardKind::LeafSprig => {
                    let stem_d = (x - fern_stem_x).hypot(sprig_stem_dy) - sprig_stem_hw;
                    let mut best_d = stem_d;
                    let mut is_stem = true;
                    let mut leaf_t = h;
                    let mut vein_hi = 0.0_f64;

                    for (spec, hk) in params.sprig_leaves {
                        let (d, t, p) = eval_tapered_leaf(x, h, spec);
                        if d < best_d {
                            best_d = d;
                            is_stem = false;
                            leaf_t = 0.30 * *hk + 0.70 * t;
                            let midrib = (1.0 - smoothstep(0.0, 0.011, p.abs())) * 0.16;
                            let lateral =
                                (((t * spec.len - p.abs() * 1.2) * 46.0).sin().max(0.0)) * 0.06;
                            vein_hi = midrib + lateral;
                        }
                    }

                    let c = if is_stem {
                        let m = 0.85 + 0.25 * noise;
                        [0.24 * m, 0.28 * m, 0.11 * m]
                    } else {
                        let base =
                            lerp_rgb(params.dark_col, params.light_col, leaf_t.clamp(0.0, 1.0));
                        let m = 0.88 + 0.22 * noise + vein_hi;
                        [base[0] * m, base[1] * m, base[2] * m]
                    };
                    (best_d, c)
                }
                FoliageCardKind::BushCluster => {
                    // Short woody anchor stem at bottom center.
                    let stem_d = (x - 0.5).hypot(bush_stem_dy) - 0.022;
                    let mut best_d = stem_d;
                    let mut is_stem = true;
                    let mut best_layer = 0.2_f64;

                    for leaf in params.bush_leaves {
                        let dx = x - leaf.cx;
                        let dy = h - leaf.cy;
                        let lx = dx * leaf.cos_a + dy * leaf.sin_a;
                        let ly = -dx * leaf.sin_a + dy * leaf.cos_a;
                        let q = (lx / leaf.rx).hypot(ly / leaf.ry);
                        let d = (q - 1.0) * leaf.min_r;
                        if d < best_d {
                            best_d = d;
                            is_stem = false;
                            best_layer = leaf.layer;
                        }
                    }

                    let c = if is_stem {
                        let m = 0.85 + 0.20 * noise;
                        [0.22 * m, 0.16 * m, 0.09 * m]
                    } else {
                        let sunlit = (best_layer * 0.72 + h * 0.28).clamp(0.0, 1.0);
                        let base = lerp_rgb(params.dark_col, params.light_col, sunlit);
                        let m = 0.84 + 0.30 * noise;
                        [base[0] * m, base[1] * m, base[2] * m]
                    };
                    (best_d, c)
                }
            };

            let alpha_f = smoothstep(aa, -aa, sdf);
            let alpha_u8 = (alpha_f * 255.0).round().clamp(0.0, 255.0) as u8;
            if alpha_u8 >= 115 {
                opaque_pixels += 1;
            }
            for ch in &mut rgb {
                *ch = ch.clamp(0.0, 1.0);
            }
            dst[0] = (rgb[0] * 255.0).round() as u8;
            dst[1] = (rgb[1] * 255.0).round() as u8;
            dst[2] = (rgb[2] * 255.0).round() as u8;
            dst[3] = alpha_u8;
        }
    }
    opaque_pixels
}

fn synthesize_foliage_rgba_with_workers(
    kind: FoliageCardKind,
    resolution: u32,
    seed: u64,
    base_color: Option<[f32; 3]>,
    workers: usize,
) -> (Vec<u8>, usize) {
    let res = resolution as usize;
    let res_f = f64::from(resolution);
    let aa = 1.25 / res_f;
    let mut rng = SplitMix64::new(seed ^ (kind as u64 + 1).wrapping_mul(0x517c_c1b7_2722_0a95));

    // Pre-generate deterministic feature specs per botanical kind.
    let grass_blades: Vec<GrassBladeSpec> = if kind == FoliageCardKind::GrassTuft {
        let count = 9usize;
        (0..count)
            .map(|i| {
                let frac = i as f64 / (count - 1) as f64; // 0..1 left to right
                let centered = frac - 0.5;
                let x0 = 0.5 + centered * 0.28 + rng.range(-0.025, 0.025);
                let height =
                    (0.93 - 0.42 * centered.abs() + rng.range(-0.06, 0.05)).clamp(0.56, 0.96);
                let lean = centered * 0.62 + rng.range(-0.06, 0.06);
                let base_half_w = rng.range(0.036, 0.050);
                let shade = rng.range(0.84, 1.14);
                GrassBladeSpec {
                    x0,
                    height,
                    lean,
                    base_half_w,
                    shade,
                }
            })
            .collect()
    } else {
        Vec::new()
    };

    let bush_leaves: Vec<BushLeafSpec> = if kind == FoliageCardKind::BushCluster {
        let count = 26usize;
        let golden = 2.399_963_229_728_653;
        (0..count)
            .map(|i| {
                let t = (i as f64 + 0.5) / count as f64;
                let r = 0.34 * t.sqrt();
                let ang = i as f64 * golden + rng.range(-0.18, 0.18);
                let cx = 0.50 + r * ang.cos() * 1.08;
                let cy = 0.52 + r * ang.sin() * 0.96;
                let leaf_ang = ang + rng.range(-0.5, 0.5);
                let rx = rng.range(0.095, 0.145);
                let ry = rng.range(0.072, 0.112);
                let layer = ((cy - 0.18) / 0.72).clamp(0.0, 1.0) * 0.7 + rng.range(0.0, 0.3);
                BushLeafSpec {
                    cx,
                    cy,
                    cos_a: leaf_ang.cos(),
                    sin_a: leaf_ang.sin(),
                    rx,
                    ry,
                    min_r: rx.min(ry),
                    layer: layer.clamp(0.0, 1.0),
                }
            })
            .collect()
    } else {
        Vec::new()
    };

    let stem_sway = rng.range(-0.05, 0.05);
    let (dark_col, light_col) = match kind {
        FoliageCardKind::GrassTuft => {
            apply_tint([0.13, 0.24, 0.06], [0.44, 0.66, 0.16], base_color)
        }
        FoliageCardKind::FernCluster => {
            apply_tint([0.09, 0.26, 0.08], [0.28, 0.56, 0.17], base_color)
        }
        FoliageCardKind::LeafSprig => {
            apply_tint([0.11, 0.30, 0.09], [0.34, 0.58, 0.18], base_color)
        }
        FoliageCardKind::BushCluster => {
            apply_tint([0.08, 0.21, 0.06], [0.36, 0.58, 0.16], base_color)
        }
    };

    let mut fern_leaflets = Vec::new();
    if kind == FoliageCardKind::FernCluster {
        fern_leaflets.reserve(14);
        for k in 0..7usize {
            let kf = k as f64 / 6.0;
            let hk = 0.13 + kf * 0.65;
            let ax = 0.5 + stem_sway * hk * hk;
            let len =
                0.37 * (1.0 - 0.58 * kf.powf(1.15)) * (0.78 + 0.22 * (PI * (kf + 0.15)).sin());
            let hw = 0.056 * (1.0 - 0.32 * kf);
            let ang = 0.34 + 0.12 * kf;
            let cos_ang = ang.cos();
            let sin_ang = ang.sin();
            for side in [-1.0_f64, 1.0_f64] {
                fern_leaflets.push((
                    LeafShapeSpec {
                        ax,
                        ay: hk,
                        dx: side * cos_ang,
                        dy: sin_ang,
                        len,
                        max_half_w: hw,
                        serration: 0.09,
                    },
                    hk,
                ));
            }
        }
    }
    let tip_inv = 1.0 / (stem_sway * 0.5).hypot(1.0);
    let fern_tip = LeafShapeSpec {
        ax: 0.5 + stem_sway * 0.64,
        ay: 0.78,
        dx: stem_sway * 0.5 * tip_inv,
        dy: tip_inv,
        len: 0.17,
        max_half_w: 0.048,
        serration: 0.05,
    };

    let mut sprig_leaves = Vec::new();
    if kind == FoliageCardKind::LeafSprig {
        sprig_leaves.reserve(5);
        let leaves: [(f64, f64, f64, f64, f64); 5] = [
            (0.20, -1.0, 0.62, 0.35, 0.105),
            (0.35, 1.0, 0.60, 0.36, 0.110),
            (0.50, -1.0, 0.54, 0.33, 0.100),
            (0.64, 1.0, 0.50, 0.29, 0.090),
            (0.73, 0.0, 1.54, 0.24, 0.085),
        ];
        for &(hk, side, ang, len, hw) in &leaves {
            let ax = 0.5 + stem_sway * hk * hk;
            let (dx, dy) = if side == 0.0 {
                let inv = 1.0 / (stem_sway * 0.6).hypot(1.0);
                (stem_sway * 0.6 * inv, inv)
            } else {
                (side * ang.cos(), ang.sin())
            };
            sprig_leaves.push((
                LeafShapeSpec {
                    ax,
                    ay: hk,
                    dx,
                    dy,
                    len,
                    max_half_w: hw,
                    serration: 0.05,
                },
                hk,
            ));
        }
    }

    let params = FoliageRasterParams {
        kind,
        res,
        res_f,
        aa,
        seed,
        stem_sway,
        dark_col,
        light_col,
        grass_blades: &grass_blades,
        fern_leaflets: &fern_leaflets,
        fern_tip: &fern_tip,
        sprig_leaves: &sprig_leaves,
        bush_leaves: &bush_leaves,
    };

    let row_stride = res * 4;
    let mut rgba = vec![0u8; res * row_stride];
    let opaque_pixels = if workers <= 1 {
        rasterize_foliage_band(0, &params, &mut rgba)
    } else {
        let rows_per_band = res.div_ceil(workers);
        let band_bytes = rows_per_band * row_stride;
        let mut bands = rgba.chunks_mut(band_bytes).enumerate();
        if let Some((_, first_band)) = bands.next() {
            let params_ref = &params;
            std::thread::scope(|scope| {
                let handles: Vec<_> = bands
                    .map(|(band_idx, band_rgba)| {
                        let y_start = band_idx * rows_per_band;
                        scope.spawn(move || rasterize_foliage_band(y_start, params_ref, band_rgba))
                    })
                    .collect();
                let mut total = rasterize_foliage_band(0, params_ref, first_band);
                for h in handles {
                    total += h.join().expect("foliage RGBA rasterizer worker panicked");
                }
                total
            })
        } else {
            0
        }
    };

    (rgba, opaque_pixels)
}

fn synthesize_foliage_texture(
    kind: FoliageCardKind,
    resolution: u32,
    seed: u64,
    base_color: Option<[f32; 3]>,
) -> Result<(Vec<u8>, f32), ModelError> {
    let res = resolution as usize;
    let total_pixels = res * res;
    let workers = if resolution >= 128 {
        std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(res)
            .min(8)
    } else {
        1
    };
    let (rgba, opaque_pixels) =
        synthesize_foliage_rgba_with_workers(kind, resolution, seed, base_color, workers);
    let png_bytes = encode_rgba_png(resolution, &rgba)?;
    let alpha_coverage = (opaque_pixels as f64 / total_pixels as f64) as f32;
    Ok((png_bytes, alpha_coverage))
}

/// Build a zero-self-intersection radially fanned rosette of curved alpha-cutout foliage cards
/// paired with a procedural RGBA8 alpha-mask PNG texture and glTF `MASK` material.
pub fn build_foliage_cards(options: &FoliageCardOptions) -> Result<FoliageCardAsset, ModelError> {
    if !(1..=12).contains(&options.card_count) {
        return Err(invalid("foliage card_count must be in 1..=12"));
    }
    if !options.width.is_finite() || options.width <= 1e-5 {
        return Err(invalid("foliage card width must be finite and positive"));
    }
    if !options.height.is_finite() || options.height <= 1e-5 {
        return Err(invalid("foliage card height must be finite and positive"));
    }
    if !options.arch.is_finite() || !(0.0..=1.0).contains(&options.arch) {
        return Err(invalid("foliage card arch must be finite in 0.0..=1.0"));
    }
    if !(64..=512).contains(&options.texture_resolution) {
        return Err(invalid(
            "foliage card texture_resolution must be in 64..=512",
        ));
    }
    if let Some(c) = options.base_color
        && c.iter()
            .any(|ch| !ch.is_finite() || !(0.0..=1.0).contains(ch))
    {
        return Err(invalid(
            "foliage card base_color channels must be finite in 0.0..=1.0",
        ));
    }

    let card_count = options.card_count as usize;
    let width = f64::from(options.width);
    let height = f64::from(options.height);
    let arch = f64::from(options.arch);
    let stem_offset = 0.04 * width;
    let sector = TAU / card_count as f64;
    let mut rng = SplitMix64::new(options.seed ^ 0x243f_6a88_85a3_08d3);

    const ROWS: usize = 3;
    let mut mesh = PolyMesh::default();
    for i in 0..card_count {
        let jitter = if card_count > 1 {
            rng.range(-0.12 * sector, 0.12 * sector)
        } else {
            0.0
        };
        let theta = i as f64 * sector + jitter;
        let cos_t = theta.cos();
        let sin_t = theta.sin();
        let h_scale = if card_count > 1 {
            rng.range(0.88, 1.12)
        } else {
            1.0
        };
        let card_h = height * h_scale;

        let mut grid = [[VertexId(0); 2]; ROWS + 1];
        for (r, row) in grid.iter_mut().enumerate() {
            let v_frac = r as f64 / ROWS as f64;
            let arch_r = arch * card_h * v_frac * v_frac;
            let z = card_h * (v_frac - 0.16 * arch * v_frac * v_frac);
            for (c, slot) in row.iter_mut().enumerate() {
                let u_frac = c as f64;
                let radial = stem_offset + u_frac * width + arch_r;
                let pos = to_f32_point([radial * cos_t, radial * sin_t, z])?;
                *slot = add_vertex(&mut mesh, pos)?;
            }
        }

        for r in 0..ROWS {
            let v0 = (1.0 - r as f64 / ROWS as f64) as f32;
            let v1 = (1.0 - (r + 1) as f64 / ROWS as f64) as f32;
            let v00 = grid[r][0];
            let v01 = grid[r][1];
            let v11 = grid[r + 1][1];
            let v10 = grid[r + 1][0];
            add_face(
                &mut mesh,
                vec![v00, v01, v11],
                vec![[0.0, v0], [1.0, v0], [1.0, v1]],
                0,
            )?;
            add_face(
                &mut mesh,
                vec![v00, v11, v10],
                vec![[0.0, v0], [1.0, v1], [0.0, v1]],
                0,
            )?;
        }
    }

    rebuild_edges_with_boundary(&mut mesh)?;
    validate(&mesh)?;

    let (png_bytes, alpha_coverage) = synthesize_foliage_texture(
        options.kind,
        options.texture_resolution,
        options.seed,
        options.base_color,
    )?;

    let kind_slug = options.kind.slug();
    let texture_uri = format!("foliage_{kind_slug}.png");
    let material = export::Material {
        name: Some(format!("foliage_{kind_slug}")),
        base_color: [1.0, 1.0, 1.0, 1.0],
        metallic: 0.0,
        roughness: 0.65,
        double_sided: true,
        alpha_mode: Some(export::AlphaMode::Mask),
        alpha_cutoff: 0.45,
        base_color_texture: Some(export::TextureReference {
            uri: texture_uri.clone(),
            tex_coord: 0,
        }),
        ..export::Material::default()
    };

    let mut embedded_textures = export::EmbeddedTextures::new();
    embedded_textures.insert(texture_uri, png_bytes);

    Ok(FoliageCardAsset {
        mesh,
        material,
        embedded_textures,
        card_count: options.card_count,
        alpha_coverage,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boundary_edge_count(mesh: &PolyMesh) -> usize {
        let incidence = counts(mesh).expect("edge incidence");
        incidence.values().filter(|&&c| c == 1).count()
    }

    #[test]
    fn catenary_cable_smooth_tube_and_chain_links_validate_sag_and_export_glb() {
        for style in [CableStyle::SmoothTube, CableStyle::ChainLinks] {
            let opts = CatenaryCableOptions {
                style,
                ..CatenaryCableOptions::default()
            };
            let mesh = build_catenary_cable(&opts).expect("catenary cable builds");
            validate(&mesh).expect("catenary cable validates");
            assert_eq!(
                boundary_edge_count(&mesh),
                0,
                "capped {style:?} must be a closed manifold"
            );

            let chord_mid_z = 0.5 * (opts.start[2] + opts.end[2]);
            let min_z = mesh
                .vertices
                .values()
                .map(|p| p[2])
                .fold(f32::INFINITY, f32::min);
            assert!(
                min_z < chord_mid_z - 0.3,
                "{style:?} midpoint Z ({min_z}) must sag below chord midpoint ({chord_mid_z})"
            );

            let glb = export::glb(&mesh, &export::Options::default()).expect("GLB export passes");
            crate::export_checks::check_glb_bytes(&glb)
                .unwrap_or_else(|e| panic!("{style:?} GLB check failed: {e}"));
        }

        // Straight fallback (sag == 0.0) and extreme sag clamping also validate cleanly.
        let straight = build_catenary_cable(&CatenaryCableOptions {
            sag: 0.0,
            ..CatenaryCableOptions::default()
        })
        .expect("straight cable builds");
        validate(&straight).expect("straight cable validates");

        let tight = build_catenary_cable(&CatenaryCableOptions {
            start: [0.0, 0.0, 1.0],
            end: [0.5, 0.0, 1.0],
            sag: 12.0,
            radius: 0.12,
            segments: 12,
            style: CableStyle::SmoothTube,
            ..CatenaryCableOptions::default()
        })
        .expect("tight-sag cable clamps safely");
        validate(&tight).expect("tight-sag cable validates with zero self-intersections");
    }

    #[test]
    fn foliage_cards_all_kinds_validate_coverage_and_export_bundled_glb() {
        for kind in [
            FoliageCardKind::GrassTuft,
            FoliageCardKind::FernCluster,
            FoliageCardKind::LeafSprig,
            FoliageCardKind::BushCluster,
        ] {
            let opts = FoliageCardOptions {
                kind,
                card_count: 6,
                texture_resolution: 128,
                seed: 7,
                ..FoliageCardOptions::default()
            };
            let asset = build_foliage_cards(&opts).expect("foliage cards build");
            validate(&asset.mesh).expect("foliage cards validate with 0 self-intersections");
            assert_eq!(asset.card_count, 6);
            assert_eq!(asset.mesh.faces.len(), 6 * 6);
            assert_eq!(asset.material.alpha_mode, Some(export::AlphaMode::Mask));
            assert!(asset.material.double_sided);
            assert!(
                asset.alpha_coverage > 0.15 && asset.alpha_coverage < 0.90,
                "{kind:?} alpha_coverage={} out of (0.15, 0.90)",
                asset.alpha_coverage
            );
            assert_eq!(asset.embedded_textures.len(), 1);

            let png_bytes = asset.embedded_textures.values().next().unwrap();
            let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
            let reader = decoder.read_info().expect("valid RGBA PNG");
            assert_eq!(reader.info().color_type, png::ColorType::Rgba);
            assert_eq!(reader.info().width, 128);
            assert_eq!(reader.info().height, 128);

            let mut export_opts = export::Options::default();
            export_opts.materials.insert(0, asset.material.clone());
            let glb =
                export::glb_with_textures(&asset.mesh, &export_opts, &asset.embedded_textures)
                    .expect("foliage cards GLB export passes");
            crate::export_checks::check_glb_bytes(&glb)
                .unwrap_or_else(|e| panic!("{kind:?} bundled GLB check failed: {e}"));
        }

        // Verify max card_count = 12 also has 0 self-intersections.
        let dense = build_foliage_cards(&FoliageCardOptions {
            kind: FoliageCardKind::GrassTuft,
            card_count: 12,
            arch: 0.85,
            texture_resolution: 64,
            seed: 42,
            ..FoliageCardOptions::default()
        })
        .expect("12-card rosette builds");
        validate(&dense.mesh).expect("12-card rosette validates cleanly");
    }

    #[test]
    fn foliage_parallel_rgba_rasterization_matches_sequential_bit_exact() {
        for kind in [
            FoliageCardKind::GrassTuft,
            FoliageCardKind::FernCluster,
            FoliageCardKind::LeafSprig,
            FoliageCardKind::BushCluster,
        ] {
            let (seq_rgba, seq_opaque) =
                synthesize_foliage_rgba_with_workers(kind, 128, 13, Some([0.32, 0.58, 0.20]), 1);
            let (par_rgba, par_opaque) =
                synthesize_foliage_rgba_with_workers(kind, 128, 13, Some([0.32, 0.58, 0.20]), 4);
            assert_eq!(par_opaque, seq_opaque, "{kind:?} opaque count mismatch");
            assert_eq!(par_rgba, seq_rgba, "{kind:?} RGBA pixel bytes mismatch");
        }
    }
}
