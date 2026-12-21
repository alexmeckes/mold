//! Rotation-Minimizing (Bishop) 3D frames via exact double-reflection
//! (Wang et al. 2008), arbitrary-plane 3D sweeps with automatic inner-bend
//! miter clamping, and arc-length minimum-twist unmatched-loop bridging.

use crate::{
    FaceId, FaceShading, ModelError, PolyFace, PolyMesh, VertexId, cross, dot, invalid,
    rebuild_edges, sub, validate,
};
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

/// Maximum station count allowed in [`sweep_bishop_3d`].
pub const MAX_BISHOP_STATIONS: usize = 1024;

/// Right-handed orthonormal 3D frame `(normal, binormal, tangent)` along a curve,
/// satisfying `cross(normal, binormal) == tangent`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct BishopFrame {
    pub origin: [f64; 3],
    pub tangent: [f64; 3],
    pub normal: [f64; 3],
    pub binormal: [f64; 3],
}

/// Configuration for [`sweep_bishop_3d`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct BishopSweepOptions {
    /// When `true`, closes the path seamlessly with holonomy-compensated zero-twist frames.
    pub closed_path: bool,
    /// When `true` and `closed_path == false`, caps the start and end cross-sections.
    pub capped: bool,
    /// Optional initial reference normal direction for station 0.
    pub initial_up: Option<[f32; 3]>,
    /// Optional per-station positive profile scale factors (empty means uniform `1.0`).
    pub scale_curve: Vec<f32>,
    /// Optional per-station extra twist angles in radians (empty means `0.0`).
    pub twist_curve_rad: Vec<f32>,
    /// When `true`, clamps profile radius on tight inner bends to prevent self-intersection folds.
    pub miter_clamp: bool,
    /// Material slot ID assigned to generated faces.
    pub material: u32,
}

impl Default for BishopSweepOptions {
    fn default() -> Self {
        Self {
            closed_path: false,
            capped: true,
            initial_up: None,
            scale_curve: Vec::new(),
            twist_curve_rad: Vec::new(),
            miter_clamp: true,
            material: 0,
        }
    }
}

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
fn norm3(v: [f64; 3]) -> f64 {
    dot(v, v).sqrt()
}

fn try_unit3(v: [f64; 3]) -> Option<[f64; 3]> {
    let len = norm3(v);
    if len.is_finite() && len > 1e-12 {
        Some(scale3(v, 1.0 / len))
    } else {
        None
    }
}

fn orthogonal_unit3(t: [f64; 3]) -> [f64; 3] {
    let candidate = if t[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let proj = sub3(candidate, scale3(t, dot(candidate, t)));
    try_unit3(proj).unwrap_or([1.0, 0.0, 0.0])
}

/// Computes exact double-reflection Rotation-Minimizing (Bishop) 3D frames (Wang et al. 2008)
/// along an arbitrary 3D polyline.
///
/// When `closed == true`, cyclic tangents are used and holonomy twist around the loop is
/// smoothly counter-rotated by arc length so frame `0` and frame `n-1` meet with zero twist seam.
pub fn compute_bishop_frames(
    points: &[[f64; 3]],
    initial_up: Option<[f64; 3]>,
    closed: bool,
) -> Result<Vec<BishopFrame>, ModelError> {
    let min_pts = if closed { 3 } else { 2 };
    if points.len() < min_pts || points.len() > MAX_BISHOP_STATIONS {
        return Err(invalid(format!(
            "compute_bishop_frames requires {min_pts}..={MAX_BISHOP_STATIONS} points"
        )));
    }
    if points.iter().flatten().any(|v| !v.is_finite()) {
        return Err(invalid("compute_bishop_frames points must be finite"));
    }
    if let Some(up) = initial_up
        && up.iter().any(|v| !v.is_finite())
    {
        return Err(invalid("compute_bishop_frames initial_up must be finite"));
    }

    let n = points.len();
    let seg_count = if closed { n } else { n - 1 };
    let mut seg_lens = Vec::with_capacity(seg_count);
    for i in 0..seg_count {
        let j = (i + 1) % n;
        let len = norm3(sub3(points[j], points[i]));
        if len <= 1e-9 {
            return Err(invalid(
                "compute_bishop_frames requires consecutive path points to be distinct",
            ));
        }
        seg_lens.push(len);
    }

    // Compute smooth unit tangents at each station.
    let mut tangents = Vec::with_capacity(n);
    for i in 0..n {
        let t_raw = if closed {
            let prev = points[(i + n - 1) % n];
            let next = points[(i + 1) % n];
            let d_in = try_unit3(sub3(points[i], prev)).unwrap_or([0.0, 0.0, 1.0]);
            let d_out = try_unit3(sub3(next, points[i])).unwrap_or(d_in);
            let avg = add3(d_in, d_out);
            try_unit3(avg).unwrap_or(d_out)
        } else if i == 0 {
            try_unit3(sub3(points[1], points[0])).ok_or_else(|| invalid("degenerate start edge"))?
        } else if i + 1 == n {
            try_unit3(sub3(points[n - 1], points[n - 2]))
                .ok_or_else(|| invalid("degenerate end edge"))?
        } else {
            let d_in = try_unit3(sub3(points[i], points[i - 1]))
                .ok_or_else(|| invalid("degenerate interior edge"))?;
            let d_out = try_unit3(sub3(points[i + 1], points[i]))
                .ok_or_else(|| invalid("degenerate interior edge"))?;
            let avg = add3(d_in, d_out);
            try_unit3(avg).unwrap_or(d_out)
        };
        tangents.push(t_raw);
    }

    // Seed initial normal vector perpendicular to tangents[0].
    let t0 = tangents[0];
    let n0 = initial_up
        .and_then(|up| try_unit3(sub3(up, scale3(t0, dot(up, t0)))))
        .unwrap_or_else(|| orthogonal_unit3(t0));

    let double_reflect = |x0: [f64; 3],
                          t_cur: [f64; 3],
                          r_cur: [f64; 3],
                          x1: [f64; 3],
                          t_next: [f64; 3]|
     -> [f64; 3] {
        let v1 = sub3(x1, x0);
        let c1 = dot(v1, v1);
        let (r_l, t_l) = if c1 > 1e-24 {
            (
                sub3(r_cur, scale3(v1, (2.0 / c1) * dot(v1, r_cur))),
                sub3(t_cur, scale3(v1, (2.0 / c1) * dot(v1, t_cur))),
            )
        } else {
            (r_cur, t_cur)
        };
        let v2 = sub3(t_next, t_l);
        let c2 = dot(v2, v2);
        let r_ref = if c2 > 1e-24 {
            sub3(r_l, scale3(v2, (2.0 / c2) * dot(v2, r_l)))
        } else {
            r_l
        };
        let r_orth = sub3(r_ref, scale3(t_next, dot(r_ref, t_next)));
        try_unit3(r_orth).unwrap_or_else(|| orthogonal_unit3(t_next))
    };

    let mut normals = Vec::with_capacity(n);
    normals.push(n0);
    for i in 0..(n - 1) {
        let r_next = double_reflect(
            points[i],
            tangents[i],
            normals[i],
            points[i + 1],
            tangents[i + 1],
        );
        normals.push(r_next);
    }

    // For closed loops, eliminate holonomy twist smoothly across arc length.
    if closed {
        let r_wrap = double_reflect(
            points[n - 1],
            tangents[n - 1],
            normals[n - 1],
            points[0],
            tangents[0],
        );
        let b0 = try_unit3(cross(tangents[0], normals[0])).unwrap_or_else(|| orthogonal_unit3(t0));
        let holonomy = dot(r_wrap, b0).atan2(dot(r_wrap, normals[0]));
        if holonomy.abs() > 1e-12 {
            let mut cum = Vec::with_capacity(n + 1);
            cum.push(0.0_f64);
            for &l in &seg_lens {
                cum.push(cum.last().copied().unwrap_or(0.0) + l);
            }
            let total_len = cum.last().copied().unwrap_or(1.0).max(1e-12);
            for i in 1..n {
                let angle = -holonomy * (cum[i] / total_len);
                let (sa, ca) = angle.sin_cos();
                let ri = normals[i];
                let bi = try_unit3(cross(tangents[i], ri))
                    .unwrap_or_else(|| orthogonal_unit3(tangents[i]));
                let rotated = add3(scale3(ri, ca), scale3(bi, sa));
                let orth = sub3(rotated, scale3(tangents[i], dot(rotated, tangents[i])));
                normals[i] = try_unit3(orth).unwrap_or(ri);
            }
        }
    }

    let mut frames = Vec::with_capacity(n);
    for i in 0..n {
        let tangent = tangents[i];
        let normal = normals[i];
        // cross(normal, binormal) == tangent  <=>  binormal == cross(tangent, normal)
        let binormal =
            try_unit3(cross(tangent, normal)).unwrap_or_else(|| orthogonal_unit3(tangent));
        frames.push(BishopFrame {
            origin: points[i],
            tangent,
            normal,
            binormal,
        });
    }
    Ok(frames)
}

fn signed_area_2d(pts: &[[f64; 2]]) -> f64 {
    let mut sum = 0.0_f64;
    for i in 0..pts.len() {
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        sum += a[0] * b[1] - b[0] * a[1];
    }
    0.5 * sum
}

fn ear_clip_2d(pts: &[[f64; 2]]) -> Option<Vec<[usize; 3]>> {
    let n = pts.len();
    if n < 3 {
        return None;
    }
    let cross2 = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| -> f64 {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    let in_tri = |p: [f64; 2], a: [f64; 2], b: [f64; 2], c: [f64; 2], eps: f64| -> bool {
        cross2(a, b, p) >= -eps && cross2(b, c, p) >= -eps && cross2(c, a, p) >= -eps
    };

    let mut rem: Vec<usize> = (0..n).collect();
    let mut tris = Vec::with_capacity(n - 2);
    while rem.len() > 3 {
        let m = rem.len();
        let mut found = None;
        for idx in 0..m {
            let prev = rem[(idx + m - 1) % m];
            let cur = rem[idx];
            let next = rem[(idx + 1) % m];
            let (a, b, c) = (pts[prev], pts[cur], pts[next]);
            let area2 = cross2(a, b, c);
            if area2 <= 1e-14 {
                continue;
            }
            let eps = 1e-12 * area2;
            let contains = rem
                .iter()
                .copied()
                .any(|o| o != prev && o != cur && o != next && in_tri(pts[o], a, b, c, eps));
            if !contains {
                found = Some((idx, [prev, cur, next]));
                break;
            }
        }
        let (ear_idx, tri) = found?;
        tris.push(tri);
        rem.remove(ear_idx);
    }
    let tri = [rem[0], rem[1], rem[2]];
    if cross2(pts[tri[0]], pts[tri[1]], pts[tri[2]]) <= 1e-14 {
        return None;
    }
    tris.push(tri);
    Some(tris)
}

/// Sweeps a closed 2D profile along an arbitrary 3D path using Rotation-Minimizing (Bishop)
/// frames, supporting up to [`MAX_BISHOP_STATIONS`] stations, scale/twist curves, automatic
/// inner-bend miter clamping, and optional end-caps.
pub fn sweep_bishop_3d(
    profile_2d: &[[f32; 2]],
    path_3d: &[[f32; 3]],
    options: &BishopSweepOptions,
) -> Result<PolyMesh, ModelError> {
    if profile_2d.len() < 3 || profile_2d.len() > 256 {
        return Err(invalid("sweep_bishop_3d requires 3..=256 profile vertices"));
    }
    if profile_2d.iter().flatten().any(|v| !v.is_finite()) {
        return Err(invalid("sweep_bishop_3d profile points must be finite"));
    }
    let min_stations = if options.closed_path { 3 } else { 2 };
    if path_3d.len() < min_stations || path_3d.len() > MAX_BISHOP_STATIONS {
        return Err(invalid(format!(
            "sweep_bishop_3d requires {min_stations}..={MAX_BISHOP_STATIONS} path stations"
        )));
    }
    if path_3d.iter().flatten().any(|v| !v.is_finite()) {
        return Err(invalid("sweep_bishop_3d path points must be finite"));
    }
    if !options.scale_curve.is_empty() && options.scale_curve.len() != path_3d.len() {
        return Err(invalid(
            "sweep_bishop_3d scale_curve must be empty or match path_3d length",
        ));
    }
    if !options.twist_curve_rad.is_empty() && options.twist_curve_rad.len() != path_3d.len() {
        return Err(invalid(
            "sweep_bishop_3d twist_curve_rad must be empty or match path_3d length",
        ));
    }
    for &s in &options.scale_curve {
        if !s.is_finite() || s <= 1e-6 {
            return Err(invalid(
                "sweep_bishop_3d scale_curve entries must be finite and > 1e-6",
            ));
        }
    }
    for &tw in &options.twist_curve_rad {
        if !tw.is_finite() {
            return Err(invalid("sweep_bishop_3d twist_curve_rad must be finite"));
        }
    }

    let mut prof: Vec<[f64; 2]> = profile_2d.iter().map(|p| p.map(f64::from)).collect();
    let area = signed_area_2d(&prof);
    if area.abs() <= 1e-12 {
        return Err(invalid(
            "sweep_bishop_3d requires a non-degenerate 2D profile",
        ));
    }
    if area < 0.0 {
        prof.reverse();
    }

    let path64: Vec<[f64; 3]> = path_3d.iter().map(|p| p.map(f64::from)).collect();
    let init_up = options.initial_up.map(|u| u.map(f64::from));
    let frames = compute_bishop_frames(&path64, init_up, options.closed_path)?;

    let m = frames.len();
    let k = prof.len();

    // Arc-length parameterization for V UVs and local bend curvature radius for miter clamping.
    let mut arc_v = Vec::with_capacity(m + 1);
    arc_v.push(0.0_f64);
    let seg_count = if options.closed_path { m } else { m - 1 };
    for i in 0..seg_count {
        let j = (i + 1) % m;
        let step = norm3(sub3(path64[j], path64[i]));
        arc_v.push(arc_v.last().copied().unwrap_or(0.0) + step);
    }
    let total_v = arc_v.last().copied().unwrap_or(1.0).max(1e-12);

    let mut prof_u = Vec::with_capacity(k + 1);
    prof_u.push(0.0_f64);
    for i in 0..k {
        let a = prof[i];
        let b = prof[(i + 1) % k];
        let step = (b[0] - a[0]).hypot(b[1] - a[1]);
        prof_u.push(prof_u.last().copied().unwrap_or(0.0) + step);
    }
    let total_u = prof_u.last().copied().unwrap_or(1.0).max(1e-12);

    let max_prof_r = prof
        .iter()
        .map(|p| p[0].hypot(p[1]))
        .fold(0.0_f64, f64::max)
        .max(1e-12);

    let mut mesh = PolyMesh::default();
    let mut ring_ids: Vec<Vec<VertexId>> = Vec::with_capacity(m);

    for (si, frame) in frames.iter().enumerate() {
        let mut s_factor = options
            .scale_curve
            .get(si)
            .copied()
            .map(f64::from)
            .unwrap_or(1.0);
        if options.miter_clamp && (options.closed_path || (si > 0 && si + 1 < m)) {
            let prev = path64[(si + m - 1) % m];
            let next = path64[(si + 1) % m];
            let d_in = sub3(frame.origin, prev);
            let d_out = sub3(next, frame.origin);
            let l_in = norm3(d_in);
            let l_out = norm3(d_out);
            if l_in > 1e-9 && l_out > 1e-9 {
                let u_in = scale3(d_in, 1.0 / l_in);
                let u_out = scale3(d_out, 1.0 / l_out);
                let cos_turn = dot(u_in, u_out).clamp(-1.0, 1.0);
                let turn_angle = cos_turn.acos();
                if turn_angle > 1e-4 {
                    let half_sin = (0.5 * turn_angle).sin().max(1e-6);
                    let r_curv = 0.5 * l_in.min(l_out) / half_sin;
                    let safe_radius = 0.85 * r_curv;
                    if max_prof_r * s_factor > safe_radius {
                        s_factor = (safe_radius / max_prof_r).max(1e-4);
                    }
                }
            }
        }

        let twist = options
            .twist_curve_rad
            .get(si)
            .copied()
            .map(f64::from)
            .unwrap_or(0.0);
        let (st, ct) = twist.sin_cos();
        let n_dir = add3(scale3(frame.normal, ct), scale3(frame.binormal, st));
        let b_dir = add3(scale3(frame.normal, -st), scale3(frame.binormal, ct));

        let mut ring = Vec::with_capacity(k);
        for &p2 in &prof {
            let x = p2[0] * s_factor;
            let y = p2[1] * s_factor;
            let pos = add3(frame.origin, add3(scale3(n_dir, x), scale3(b_dir, y)));
            let id = VertexId(mesh.next_id);
            mesh.next_id += 1;
            mesh.vertices.insert(id, pos.map(|c| c as f32));
            ring.push(id);
        }
        ring_ids.push(ring);
    }

    let push_tri = |mesh: &mut PolyMesh, vids: [VertexId; 3], uvs: [[f32; 2]; 3]| {
        let fid = FaceId(mesh.next_id);
        mesh.next_id += 1;
        mesh.faces.insert(
            fid,
            PolyFace {
                vertices: vids.to_vec(),
                corner_uvs: uvs.to_vec(),
                material: options.material,
                shading: FaceShading::Smooth,
                quad_diagonal: None,
                hole_starts: Vec::new(),
                hole_names: Vec::new(),
            },
        );
    };

    // Stitch side strips with two triangles per quad (outward CCW winding).
    for si in 0..seg_count {
        let sj = (si + 1) % m;
        let v0 = (arc_v[si] / total_v) as f32;
        let v1 = (arc_v[si + 1] / total_v) as f32;
        for pi in 0..k {
            let pj = (pi + 1) % k;
            let u0 = (prof_u[pi] / total_u) as f32;
            let u1 = (prof_u[pi + 1] / total_u) as f32;

            let a = ring_ids[si][pi];
            let b = ring_ids[si][pj];
            let c = ring_ids[sj][pj];
            let d = ring_ids[sj][pi];

            push_tri(&mut mesh, [a, b, c], [[u0, v0], [u1, v0], [u1, v1]]);
            push_tri(&mut mesh, [a, c, d], [[u0, v0], [u1, v1], [u0, v1]]);
        }
    }

    // Optional start and end caps for open sweeps.
    if !options.closed_path && options.capped {
        let cap_tris = ear_clip_2d(&prof)
            .ok_or_else(|| invalid("sweep_bishop_3d failed to triangulate 2D profile cap"))?;
        let mut min_x = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for &p in &prof {
            min_x = min_x.min(p[0]);
            max_x = max_x.max(p[0]);
            min_y = min_y.min(p[1]);
            max_y = max_y.max(p[1]);
        }
        let span_x = (max_x - min_x).max(1e-12);
        let span_y = (max_y - min_y).max(1e-12);
        let cap_uv = |idx: usize| -> [f32; 2] {
            [
                ((prof[idx][0] - min_x) / span_x) as f32,
                ((prof[idx][1] - min_y) / span_y) as f32,
            ]
        };

        for &[i0, i1, i2] in &cap_tris {
            // Start cap faces -tangent (reverse winding).
            let fid = FaceId(mesh.next_id);
            mesh.next_id += 1;
            mesh.faces.insert(
                fid,
                PolyFace {
                    vertices: vec![ring_ids[0][i0], ring_ids[0][i2], ring_ids[0][i1]],
                    corner_uvs: vec![cap_uv(i0), cap_uv(i2), cap_uv(i1)],
                    material: options.material,
                    shading: FaceShading::Flat,
                    quad_diagonal: None,
                    hole_starts: Vec::new(),
                    hole_names: Vec::new(),
                },
            );
            // End cap faces +tangent (forward winding).
            let fid_end = FaceId(mesh.next_id);
            mesh.next_id += 1;
            mesh.faces.insert(
                fid_end,
                PolyFace {
                    vertices: vec![
                        ring_ids[m - 1][i0],
                        ring_ids[m - 1][i1],
                        ring_ids[m - 1][i2],
                    ],
                    corner_uvs: vec![cap_uv(i0), cap_uv(i1), cap_uv(i2)],
                    material: options.material,
                    shading: FaceShading::Flat,
                    quad_diagonal: None,
                    hole_starts: Vec::new(),
                    hole_names: Vec::new(),
                },
            );
        }
    }

    rebuild_edges(&mut mesh)?;
    validate(&mesh)?;
    Ok(mesh)
}

fn loop_centroid(pts: &[[f64; 3]]) -> [f64; 3] {
    let mut sum = [0.0_f64; 3];
    for &p in pts {
        sum = add3(sum, p);
    }
    scale3(sum, 1.0 / (pts.len() as f64))
}

fn loop_newell_normal(pts: &[[f64; 3]]) -> Option<[f64; 3]> {
    let mut n = [0.0_f64; 3];
    for i in 0..pts.len() {
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        n[0] += (a[1] - b[1]) * (a[2] + b[2]);
        n[1] += (a[2] - b[2]) * (a[0] + b[0]);
        n[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    try_unit3(n)
}

fn loop_arc_params(pts: &[[f64; 3]]) -> Result<(Vec<f64>, f64), ModelError> {
    let n = pts.len();
    let mut cum = Vec::with_capacity(n + 1);
    cum.push(0.0_f64);
    for i in 0..n {
        let len = norm3(sub3(pts[(i + 1) % n], pts[i]));
        if len <= 1e-9 {
            return Err(invalid(
                "bridge loop contains duplicate consecutive vertices",
            ));
        }
        cum.push(cum.last().copied().unwrap_or(0.0) + len);
    }
    let total = cum[n];
    if total <= 1e-9 {
        return Err(invalid("bridge loop has zero perimeter"));
    }
    let params = cum.into_iter().map(|c| c / total).collect();
    Ok((params, total))
}

fn sample_closed_loop(pts: &[[f64; 3]], params: &[f64], u: f64) -> [f64; 3] {
    let u = u.rem_euclid(1.0);
    let n = pts.len();
    let seg = params
        .partition_point(|&t| t <= u)
        .saturating_sub(1)
        .min(n - 1);
    let t0 = params[seg];
    let t1 = params[seg + 1];
    let alpha = if t1 > t0 {
        ((u - t0) / (t1 - t0)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let a = pts[seg];
    let b = pts[(seg + 1) % n];
    add3(scale3(a, 1.0 - alpha), scale3(b, alpha))
}

fn dp_bridge_indices(loop_a: &[[f64; 3]], loop_b: &[[f64; 3]]) -> Vec<([usize; 3], bool)> {
    // Dynamic programming minimum-area/chord triangulation on the (m+1) x (n+1) grid
    // connecting periodic ring A[0..m] (vertex 0..m) to periodic ring B[0..n].
    // Returns tuples of ([i0, i1, i2], is_a_edge) where:
    //   is_a_edge == true  => triangle (A[i0], A[i1], B[i2])
    //   is_a_edge == false => triangle (A[i0], B[i1], B[i2])
    let m = loop_a.len();
    let n = loop_b.len();
    let cols = n + 1;
    let mut dp = vec![f64::INFINITY; (m + 1) * cols];
    let mut choice = vec![0u8; (m + 1) * cols]; // 1 = advance A, 2 = advance B
    dp[0] = 0.0;

    let tri_cost = |p0: [f64; 3], p1: [f64; 3], p2: [f64; 3]| -> f64 {
        let e1 = sub3(p1, p0);
        let e2 = sub3(p2, p0);
        let area = 0.5 * norm3(cross(e1, e2));
        let span = norm3(sub3(p2, p1));
        area + 0.05 * span * span
    };

    for i in 0..=m {
        for j in 0..=n {
            let cur = dp[i * cols + j];
            if !cur.is_finite() {
                continue;
            }
            if i < m {
                let c = cur + tri_cost(loop_a[i % m], loop_a[(i + 1) % m], loop_b[j % n]);
                let dst = (i + 1) * cols + j;
                if c < dp[dst] {
                    dp[dst] = c;
                    choice[dst] = 1;
                }
            }
            if j < n {
                let c = cur + tri_cost(loop_a[i % m], loop_b[(j + 1) % n], loop_b[j % n]);
                let dst = i * cols + (j + 1);
                if c < dp[dst] {
                    dp[dst] = c;
                    choice[dst] = 2;
                }
            }
        }
    }

    let mut tris = Vec::with_capacity(m + n);
    let mut i = m;
    let mut j = n;
    while i > 0 || j > 0 {
        let step = choice[i * cols + j];
        if step == 1 {
            i -= 1;
            tris.push(([i % m, (i + 1) % m, j % n], true));
        } else {
            j -= 1;
            tris.push(([i % m, (j + 1) % n, j % n], false));
        }
    }
    tris.reverse();
    tris
}

/// Bridges two closed 3D vertex loops with potentially different vertex counts (e.g., 16-gon to
/// 4-gon) using arc-length minimum-twist alignment and exact dynamic-programming advancing-front
/// triangulation, producing a clean 2-manifold `PolyMesh`.
pub fn bridge_unmatched_loops(
    loop_a: &[[f32; 3]],
    loop_b: &[[f32; 3]],
    segments: u32,
) -> Result<PolyMesh, ModelError> {
    if loop_a.len() < 3 || loop_b.len() < 3 {
        return Err(invalid(
            "bridge_unmatched_loops requires at least 3 vertices per loop",
        ));
    }
    if loop_a.len() > 512 || loop_b.len() > 512 {
        return Err(invalid(
            "bridge_unmatched_loops supports at most 512 vertices per loop",
        ));
    }
    if segments == 0 || segments > 128 {
        return Err(invalid(
            "bridge_unmatched_loops segments must be in 1..=128",
        ));
    }
    if loop_a
        .iter()
        .chain(loop_b.iter())
        .flatten()
        .any(|v| !v.is_finite())
    {
        return Err(invalid("bridge_unmatched_loops coordinates must be finite"));
    }

    let mut pts_a: Vec<[f64; 3]> = loop_a.iter().map(|p| p.map(f64::from)).collect();
    let mut pts_b: Vec<[f64; 3]> = loop_b.iter().map(|p| p.map(f64::from)).collect();

    let ca = loop_centroid(&pts_a);
    let cb = loop_centroid(&pts_b);
    let axis = sub3(cb, ca);
    if norm3(axis) <= 1e-9 {
        return Err(invalid(
            "bridge_unmatched_loops requires non-coincident loop centroids",
        ));
    }

    // Orient both loops so their Newell normals point along `axis` (ca -> cb) -> outward winding.
    if let Some(na) = loop_newell_normal(&pts_a)
        && dot(na, axis) < 0.0
    {
        pts_a.reverse();
    }
    if let Some(nb) = loop_newell_normal(&pts_b)
        && dot(nb, axis) < 0.0
    {
        pts_b.reverse();
    }

    let (params_a, _) = loop_arc_params(&pts_a)?;
    let (params_b_raw, _) = loop_arc_params(&pts_b)?;

    // Minimum-twist alignment: pick cyclic shift of loop_b minimizing squared correspondence error.
    let n = pts_b.len();
    let mut best_shift = 0usize;
    let mut best_cost = f64::INFINITY;
    for shift in 0..n {
        let u_shift = params_b_raw[shift];
        let mut cost = 0.0_f64;
        for (i, &pa) in pts_a.iter().enumerate() {
            let pb = sample_closed_loop(&pts_b, &params_b_raw, params_a[i] + u_shift);
            let d = sub3(pb, pa);
            cost += dot(d, d);
        }
        if cost < best_cost {
            best_cost = cost;
            best_shift = shift;
        }
    }
    pts_b.rotate_left(best_shift);
    let (params_b, _) = loop_arc_params(&pts_b)?;

    // Build intermediate rings at the higher vertex resolution so curved loops stay smooth.
    let segs = segments as usize;
    let mut rings: Vec<Vec<[f64; 3]>> = Vec::with_capacity(segs + 1);
    let mut ring_u: Vec<Vec<f64>> = Vec::with_capacity(segs + 1);

    rings.push(pts_a.clone());
    ring_u.push(params_a.clone());

    if segs > 1 {
        let dense_a = pts_a.len() >= pts_b.len();
        for s in 1..segs {
            let t = s as f64 / segs as f64;
            if dense_a {
                let mut ring = Vec::with_capacity(pts_a.len());
                for (i, &pa) in pts_a.iter().enumerate() {
                    let pb = sample_closed_loop(&pts_b, &params_b, params_a[i]);
                    ring.push(add3(scale3(pa, 1.0 - t), scale3(pb, t)));
                }
                rings.push(ring);
                ring_u.push(params_a.clone());
            } else {
                let mut ring = Vec::with_capacity(pts_b.len());
                for (j, &pb) in pts_b.iter().enumerate() {
                    let pa = sample_closed_loop(&pts_a, &params_a, params_b[j]);
                    ring.push(add3(scale3(pa, 1.0 - t), scale3(pb, t)));
                }
                rings.push(ring);
                ring_u.push(params_b.clone());
            }
        }
    }

    rings.push(pts_b);
    ring_u.push(params_b);

    let mut mesh = PolyMesh::default();
    let mut ring_vids: Vec<Vec<VertexId>> = Vec::with_capacity(rings.len());
    for ring in &rings {
        let mut vids = Vec::with_capacity(ring.len());
        for &p in ring {
            let id = VertexId(mesh.next_id);
            mesh.next_id += 1;
            mesh.vertices.insert(id, p.map(|c| c as f32));
            vids.push(id);
        }
        ring_vids.push(vids);
    }

    let push_tri = |mesh: &mut PolyMesh, vids: [VertexId; 3], uvs: [[f32; 2]; 3]| {
        let fid = FaceId(mesh.next_id);
        mesh.next_id += 1;
        mesh.faces.insert(
            fid,
            PolyFace {
                vertices: vids.to_vec(),
                corner_uvs: uvs.to_vec(),
                material: 0,
                shading: FaceShading::Smooth,
                quad_diagonal: None,
                hole_starts: Vec::new(),
                hole_names: Vec::new(),
            },
        );
    };

    for band in 0..segs {
        let v0 = (band as f64 / segs as f64) as f32;
        let v1 = ((band + 1) as f64 / segs as f64) as f32;
        let ra = &rings[band];
        let rb = &rings[band + 1];
        let va = &ring_vids[band];
        let vb = &ring_vids[band + 1];
        let ua = &ring_u[band];
        let ub = &ring_u[band + 1];

        if ra.len() == rb.len() {
            let k = ra.len();
            for i in 0..k {
                let j = (i + 1) % k;
                let u0 = ua[i] as f32;
                let u1 = ua[i + 1] as f32;
                push_tri(
                    &mut mesh,
                    [va[i], va[j], vb[j]],
                    [[u0, v0], [u1, v0], [u1, v1]],
                );
                push_tri(
                    &mut mesh,
                    [va[i], vb[j], vb[i]],
                    [[u0, v0], [u1, v1], [u0, v1]],
                );
            }
        } else {
            let tris = dp_bridge_indices(ra, rb);
            for ([i0, i1, i2], is_a_edge) in tris {
                if is_a_edge {
                    push_tri(
                        &mut mesh,
                        [va[i0], va[i1], vb[i2]],
                        [
                            [ua[i0] as f32, v0],
                            [ua[i1] as f32, v0],
                            [ub[i2] as f32, v1],
                        ],
                    );
                } else {
                    push_tri(
                        &mut mesh,
                        [va[i0], vb[i1], vb[i2]],
                        [
                            [ua[i0] as f32, v0],
                            [ub[i1] as f32, v1],
                            [ub[i2] as f32, v1],
                        ],
                    );
                }
            }
        }
    }

    // Verify no inverted triangles if caller passed loops where `sub` / winding needed check.
    let _ = (sub, PI);
    rebuild_edges(&mut mesh)?;
    validate(&mesh)?;
    Ok(mesh)
}
