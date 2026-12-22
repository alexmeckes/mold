#![forbid(unsafe_code)]
//! Bounded triangular oriented manifold surfaces; boundaries and empty meshes are valid.
//! Isolated vertices, duplicate faces and disconnected vertex fans are rejected.
//! Global geometric self-intersection checks are not implemented.
mod changed_region;
mod predicates;
pub mod scoring;
pub use changed_region::{ChangedRegionStats, PreparedValidation};
pub use predicates::{incircle_filtered, orient2d_filtered, orient3d_filtered};
pub use scoring::{ScorePolicy, materialized_score};
pub mod validation;
use num_bigint::BigInt;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
pub use validation::{ValidationMode, validate_mesh_with};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mesh {
    pub positions: Vec<[f32; 3]>,
    pub triangles: Vec<[u32; 3]>,
    pub corner_uvs: Vec<[[f32; 2]; 3]>,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SplitRequest {
    pub edge: [u32; 2],
    pub t: f32,
}
#[derive(Debug, thiserror::Error)]
pub enum KernelError {
    #[error("invalid mesh: {0}")]
    InvalidMesh(String),
    #[error("invalid split request {request}: {reason}")]
    InvalidSplit { request: usize, reason: String },
    #[error("coordinate conversion rejected: {0}")]
    Conversion(String),
}
fn invalid(s: impl Into<String>) -> KernelError {
    KernelError::InvalidMesh(s.into())
}
/// Integer in units of 2^-149, exact for every finite f32 (including signed zero).
fn dyadic(v: f32) -> BigInt {
    let b = v.to_bits();
    let e = (b >> 23) & 255;
    let m = b & 0x7fffff;
    let n = if e == 0 {
        BigInt::from(m)
    } else {
        BigInt::from(m | 0x800000) << (e - 1) as usize
    };
    if b >> 31 != 0 { -n } else { n }
}
/// Exact sign relative to represented finite binary coordinates; rejects NaN/infinity.
pub fn orient2d(a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> Result<i8, KernelError> {
    if a.into_iter().chain(b).chain(c).any(|v| !v.is_finite()) {
        return Err(invalid("nonfinite predicate input"));
    }
    let d = (dyadic(b[0]) - dyadic(a[0])) * (dyadic(c[1]) - dyadic(a[1]))
        - (dyadic(b[1]) - dyadic(a[1])) * (dyadic(c[0]) - dyadic(a[0]));
    Ok(match d.cmp(&BigInt::from(0)) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    })
}
/// Exact 3D orientation sign relative to represented finite binary32 coordinates; rejects NaN/infinity.
///
/// Follows Shewchuk's `orient3d(a, b, c, d)` convention: returns the sign of
/// `det([a - d, b - d, c - d]) = ((a - d) × (b - d)) · (c - d)`.
/// Positive when `d` lies strictly below the CCW-oriented plane `(a, b, c)`,
/// negative when `d` lies strictly above `(a, b, c)` (on the `+(b-a)×(c-a)` side),
/// and `0` when all four points are coplanar.
pub fn orient3d(a: [f32; 3], b: [f32; 3], c: [f32; 3], d: [f32; 3]) -> Result<i8, KernelError> {
    if a.into_iter()
        .chain(b)
        .chain(c)
        .chain(d)
        .any(|v| !v.is_finite())
    {
        return Err(invalid("nonfinite predicate input"));
    }
    let ad = [
        dyadic(a[0]) - dyadic(d[0]),
        dyadic(a[1]) - dyadic(d[1]),
        dyadic(a[2]) - dyadic(d[2]),
    ];
    let bd = [
        dyadic(b[0]) - dyadic(d[0]),
        dyadic(b[1]) - dyadic(d[1]),
        dyadic(b[2]) - dyadic(d[2]),
    ];
    let cd = [
        dyadic(c[0]) - dyadic(d[0]),
        dyadic(c[1]) - dyadic(d[1]),
        dyadic(c[2]) - dyadic(d[2]),
    ];
    let det = &ad[2] * (&bd[0] * &cd[1] - &cd[0] * &bd[1])
        + &bd[2] * (&cd[0] * &ad[1] - &ad[0] * &cd[1])
        + &cd[2] * (&ad[0] * &bd[1] - &bd[0] * &ad[1]);
    Ok(match det.cmp(&BigInt::from(0)) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    })
}

/// Exact 2D incircle sign relative to represented finite binary32 coordinates; rejects NaN/infinity.
///
/// Follows Shewchuk's `incircle(a, b, c, d)` convention: positive when `d` lies strictly
/// inside the circumcircle of CCW triangle `(a, b, c)`, negative when outside, and `0` when
/// cocircular (or when `(a, b, c)` are collinear).
pub fn incircle(a: [f32; 2], b: [f32; 2], c: [f32; 2], d: [f32; 2]) -> Result<i8, KernelError> {
    if a.into_iter()
        .chain(b)
        .chain(c)
        .chain(d)
        .any(|v| !v.is_finite())
    {
        return Err(invalid("nonfinite predicate input"));
    }
    let adx = dyadic(a[0]) - dyadic(d[0]);
    let ady = dyadic(a[1]) - dyadic(d[1]);
    let bdx = dyadic(b[0]) - dyadic(d[0]);
    let bdy = dyadic(b[1]) - dyadic(d[1]);
    let cdx = dyadic(c[0]) - dyadic(d[0]);
    let cdy = dyadic(c[1]) - dyadic(d[1]);
    let alift = &adx * &adx + &ady * &ady;
    let blift = &bdx * &bdx + &bdy * &bdy;
    let clift = &cdx * &cdx + &cdy * &cdy;
    let det = &alift * (&bdx * &cdy - &cdx * &bdy)
        + &blift * (&cdx * &ady - &adx * &cdy)
        + &clift * (&adx * &bdy - &bdx * &ady);
    Ok(match det.cmp(&BigInt::from(0)) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    })
}

pub fn triangle_degenerate(p: [[f32; 3]; 3]) -> bool {
    [(0, 1), (0, 2), (1, 2)].into_iter().all(|(x, y)| {
        orient2d([p[0][x], p[0][y]], [p[1][x], p[1][y]], [p[2][x], p[2][y]]).is_ok_and(|s| s == 0)
    })
}
/// Explicit import policy: absolute coordinate bound and maximum absolute rounding error.
pub fn checked_f32(value: f64, bound: f64, tolerance: f64) -> Result<f32, KernelError> {
    let out = value as f32;
    if !value.is_finite()
        || !bound.is_finite()
        || bound < 0.0
        || !tolerance.is_finite()
        || tolerance < 0.0
        || value.abs() > bound
        || !out.is_finite()
        || (out as f64).abs() > bound
        || (out as f64 - value).abs() > tolerance
    {
        return Err(KernelError::Conversion(
            "nonfinite, out of bound, or rounding exceeds tolerance".into(),
        ));
    }
    Ok(out)
}
/// Diagnostic timings in milliseconds. Incomplete phases remain zero on rejection.
/// Clock reads occur only at phase boundaries.
#[derive(Clone, Debug, Default)]
pub struct ValidationProfile {
    pub input_domain_ms: f64,
    pub face_geometry_incidence_ms: f64,
    pub edge_links_ms: f64,
    pub vertex_fans_ms: f64,
    pub total_ms: f64,
}
pub fn validate_mesh(mesh: &Mesh) -> Result<(), KernelError> {
    validate_mesh_impl(mesh, None)
}
/// Run the identical independent BigInt validator with diagnostic phase clocks.
pub fn validate_mesh_profiled(mesh: &Mesh) -> (Result<(), KernelError>, ValidationProfile) {
    let start = std::time::Instant::now();
    let mut profile = ValidationProfile::default();
    let result = validate_mesh_impl(mesh, Some(&mut profile));
    profile.total_ms = start.elapsed().as_secs_f64() * 1000.0;
    (result, profile)
}
fn validate_mesh_impl(
    mesh: &Mesh,
    mut profile: Option<&mut ValidationProfile>,
) -> Result<(), KernelError> {
    let mut phase_start = profile.as_ref().map(|_| std::time::Instant::now());
    if mesh.positions.len() > u32::MAX as usize || mesh.triangles.len() != mesh.corner_uvs.len() {
        return Err(invalid("size or corner attribute mismatch"));
    }
    if mesh
        .positions
        .iter()
        .flatten()
        .chain(mesh.corner_uvs.iter().flatten().flatten())
        .any(|x| !x.is_finite())
    {
        return Err(invalid("nonfinite coordinate or UV"));
    }
    if let Some(p) = profile.as_deref_mut() {
        p.input_domain_ms = phase_start.unwrap().elapsed().as_secs_f64() * 1000.0;
        phase_start = Some(std::time::Instant::now());
    }
    let mut faces = BTreeSet::new();
    let mut edges: BTreeMap<(u32, u32), Vec<(usize, bool)>> = BTreeMap::new();
    let mut incident = vec![Vec::new(); mesh.positions.len()];
    for (fi, t) in mesh.triangles.iter().enumerate() {
        if t.iter().any(|&i| i as usize >= mesh.positions.len()) {
            return Err(invalid(format!("face {fi} index out of range")));
        }
        let mut sorted = *t;
        sorted.sort();
        if sorted[0] == sorted[1] || sorted[1] == sorted[2] {
            return Err(invalid(format!("degenerate face {fi}")));
        }
        let degenerate = triangle_degenerate(t.map(|i| mesh.positions[i as usize]));
        if degenerate {
            return Err(invalid(format!("degenerate face {fi}")));
        }
        if !faces.insert(sorted) {
            return Err(invalid("duplicate face"));
        }
        for &v in t {
            incident[v as usize].push(fi);
        }
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            edges
                .entry((a.min(b), a.max(b)))
                .or_default()
                .push((fi, a < b));
        }
    }
    if let Some(p) = profile.as_deref_mut() {
        p.face_geometry_incidence_ms = phase_start.unwrap().elapsed().as_secs_f64() * 1000.0;
        phase_start = Some(std::time::Instant::now());
    }
    let mut links = vec![Vec::<(usize, usize)>::new(); mesh.positions.len()];
    for (&(a, b), fs) in &edges {
        if fs.len() > 2 || (fs.len() == 2 && fs[0].1 == fs[1].1) {
            return Err(invalid("nonmanifold or inconsistently oriented edge"));
        }
        if fs.len() == 2 {
            for v in [a, b] {
                links[v as usize].push((fs[0].0, fs[1].0));
            }
        }
    }
    if let Some(p) = profile.as_deref_mut() {
        p.edge_links_ms = phase_start.unwrap().elapsed().as_secs_f64() * 1000.0;
        phase_start = Some(std::time::Instant::now());
    }
    for (v, fs) in incident.iter().enumerate() {
        if fs.is_empty() {
            return Err(invalid(format!("isolated vertex {v}")));
        }
        let mut seen = BTreeSet::from([fs[0]]);
        let mut stack = vec![fs[0]];
        while let Some(f) = stack.pop() {
            for &(a, b) in &links[v] {
                let next = if a == f {
                    b
                } else if b == f {
                    a
                } else {
                    continue;
                };
                if seen.insert(next) {
                    stack.push(next);
                }
            }
        }
        if seen.len() != fs.len() {
            return Err(invalid(format!("disconnected vertex fan {v}")));
        }
    }
    if let Some(p) = profile {
        p.vertex_fans_ms = phase_start.unwrap().elapsed().as_secs_f64() * 1000.0;
    }
    Ok(())
}
/// Rounded f32 construction shared with device contract: a*(1-t)+b*t.
pub fn interpolate<const N: usize>(a: [f32; N], b: [f32; N], t: f32) -> [f32; N] {
    std::array::from_fn(|i| a[i] * (1.0 - t) + b[i] * t)
}
pub fn validate_split_requests(mesh: &Mesh, requests: &[SplitRequest]) -> Result<(), KernelError> {
    validate_mesh(mesh)?;
    if mesh
        .positions
        .len()
        .checked_add(requests.len())
        .is_none_or(|n| n > u32::MAX as usize)
    {
        return Err(invalid("vertex capacity overflow"));
    }
    let mut edges = BTreeSet::new();
    let mut touched = BTreeSet::new();
    for (ri, r) in requests.iter().enumerate() {
        let fail = |s: &str| KernelError::InvalidSplit {
            request: ri,
            reason: s.into(),
        };
        if !r.t.is_finite() || r.t <= 0.0 || r.t >= 1.0 {
            return Err(fail("t must be finite and strictly between zero and one"));
        }
        let [a, b] = r.edge;
        if a == b || a as usize >= mesh.positions.len() || b as usize >= mesh.positions.len() {
            return Err(fail("invalid edge endpoints"));
        }
        if !edges.insert((a.min(b), a.max(b))) {
            return Err(fail("duplicate edge"));
        }
        let p = interpolate(mesh.positions[a as usize], mesh.positions[b as usize], r.t);
        if p.iter().any(|v| !v.is_finite()) {
            return Err(fail("nonfinite construction"));
        }
        let mut count = 0;
        for (fi, tri) in mesh.triangles.iter().enumerate() {
            if tri.contains(&a) && tri.contains(&b) {
                count += 1;
                let ia = tri.iter().position(|&v| v == a).unwrap();
                let ib = tri.iter().position(|&v| v == b).unwrap();
                if interpolate(mesh.corner_uvs[fi][ia], mesh.corner_uvs[fi][ib], r.t)
                    .iter()
                    .any(|v| !v.is_finite())
                {
                    return Err(fail("nonfinite UV construction"));
                }

                if !touched.insert(fi) {
                    return Err(fail("incident faces overlap"));
                }
                let c = *tri.iter().find(|&&v| v != a && v != b).unwrap();
                if triangle_degenerate([mesh.positions[a as usize], p, mesh.positions[c as usize]])
                    || triangle_degenerate([
                        p,
                        mesh.positions[b as usize],
                        mesh.positions[c as usize],
                    ])
                {
                    return Err(fail("rounded construction degenerates child"));
                }
            }
        }
        if count == 0 {
            return Err(fail("requested pair is not an edge"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod profile_tests {
    use super::*;
    #[test]
    fn profiled_and_normal_validation_preserve_acceptance_and_errors() {
        let valid = Mesh {
            positions: vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
            triangles: vec![[0, 1, 2]],
            corner_uvs: vec![[[0.; 2]; 3]],
        };
        let mut invalids = vec![valid.clone()];
        let mut m = valid.clone();
        m.positions[0][0] = f32::NAN;
        invalids.push(m);
        let mut m = valid.clone();
        m.triangles[0][2] = 1;
        invalids.push(m);
        let mut m = valid.clone();
        m.positions.push([2., 2., 2.]);
        invalids.push(m);
        let mut m = valid.clone();
        m.triangles.push(m.triangles[0]);
        m.corner_uvs.push(m.corner_uvs[0]);
        invalids.push(m);
        for mesh in invalids {
            let normal = validate_mesh(&mesh).map_err(|e| e.to_string());
            let (profiled, profile) = validate_mesh_profiled(&mesh);
            assert_eq!(normal, profiled.map_err(|e| e.to_string()));
            assert!(profile.total_ms >= profile.input_domain_ms);
        }
    }
}
