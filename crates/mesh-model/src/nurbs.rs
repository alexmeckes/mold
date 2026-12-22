//! Pure-safe-Rust rational B-spline / NURBS curves, tensor-product NURBS surfaces,
//! and transfinite Coons & Gordon curve-network interpolation surfaces.

use crate::{
    FaceId, FaceShading, ModelError, PolyFace, PolyMesh, VertexId, cross, dot, invalid,
    rebuild_edges, validate,
};
use serde::{Deserialize, Serialize};
use std::f64::consts::{FRAC_PI_2, TAU};

const MAX_TESSELLATION_STEPS: usize = 256;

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

fn clamped_uniform_knots(control_count: usize, degree: usize) -> Vec<f64> {
    let m = control_count + degree + 1;
    let interior = control_count - degree - 1;
    let mut knots = Vec::with_capacity(m);
    knots.extend(std::iter::repeat_n(0.0, degree + 1));
    for i in 1..=interior {
        knots.push(i as f64 / (interior + 1) as f64);
    }
    knots.extend(std::iter::repeat_n(1.0, degree + 1));
    knots
}

/// Piegl & Tiller Algorithm A2.1: binary search for knot span index `span` with
/// `knots[span] <= u < knots[span + 1]` (or `n - 1` at the upper domain endpoint).
fn find_span(n_ctrl: usize, degree: usize, u: f64, knots: &[f64]) -> usize {
    let last = n_ctrl - 1;
    if u >= knots[n_ctrl] {
        return last;
    }
    if u <= knots[degree] {
        return degree;
    }
    let mut low = degree;
    let mut high = n_ctrl;
    let mut mid = (low + high) / 2;
    while u < knots[mid] || u >= knots[mid + 1] {
        if u < knots[mid] {
            high = mid;
        } else {
            low = mid;
        }
        mid = (low + high) / 2;
    }
    mid
}

/// Piegl & Tiller Algorithm A2.2: non-vanishing B-spline basis functions `N_{span-p..=span, p}(u)`.
fn basis_funs(span: usize, u: f64, degree: usize, knots: &[f64]) -> Vec<f64> {
    let mut n = vec![0.0_f64; degree + 1];
    let mut left = vec![0.0_f64; degree + 1];
    let mut right = vec![0.0_f64; degree + 1];
    n[0] = 1.0;
    for j in 1..=degree {
        left[j] = u - knots[span + 1 - j];
        right[j] = knots[span + j] - u;
        let mut saved = 0.0_f64;
        for r in 0..j {
            let denom = right[r + 1] + left[j - r];
            let temp = if denom.abs() > 1e-30 {
                n[r] / denom
            } else {
                0.0
            };
            n[r] = saved + right[r + 1] * temp;
            saved = left[j - r] * temp;
        }
        n[j] = saved;
    }
    n
}

/// Piegl & Tiller Algorithm A2.3: non-vanishing basis functions and derivatives up to order `k_max`.
fn ders_basis_funs(
    span: usize,
    u: f64,
    degree: usize,
    knots: &[f64],
    k_max: usize,
) -> Vec<Vec<f64>> {
    let k_max = k_max.min(degree);
    let mut ndu = vec![vec![0.0_f64; degree + 1]; degree + 1];
    let mut left = vec![0.0_f64; degree + 1];
    let mut right = vec![0.0_f64; degree + 1];
    ndu[0][0] = 1.0;
    for j in 1..=degree {
        left[j] = u - knots[span + 1 - j];
        right[j] = knots[span + j] - u;
        let mut saved = 0.0_f64;
        for r in 0..j {
            ndu[j][r] = right[r + 1] + left[j - r];
            let temp = if ndu[j][r].abs() > 1e-30 {
                ndu[r][j - 1] / ndu[j][r]
            } else {
                0.0
            };
            ndu[r][j] = saved + right[r + 1] * temp;
            saved = left[j - r] * temp;
        }
        ndu[j][j] = saved;
    }

    let mut ders = vec![vec![0.0_f64; degree + 1]; k_max + 1];
    for j in 0..=degree {
        ders[0][j] = ndu[j][degree];
    }

    let mut a = vec![vec![0.0_f64; degree + 1]; 2];
    for r in 0..=degree {
        let mut s1 = 0usize;
        let mut s2 = 1usize;
        a[0][0] = 1.0;
        for k in 1..=k_max {
            let mut d = 0.0_f64;
            let rk = r as isize - k as isize;
            let pk = (degree - k) as isize;
            if r >= k {
                let denom = ndu[(pk + 1) as usize][rk as usize];
                a[s2][0] = if denom.abs() > 1e-30 {
                    a[s1][0] / denom
                } else {
                    0.0
                };
                d = a[s2][0] * ndu[rk as usize][pk as usize];
            }
            let j1 = if rk >= -1 { 1usize } else { (-rk) as usize };
            let j2 = if (r as isize - 1) <= pk {
                k - 1
            } else {
                degree - r
            };
            for j in j1..=j2 {
                let denom = ndu[(pk + 1) as usize][(rk + j as isize) as usize];
                a[s2][j] = if denom.abs() > 1e-30 {
                    (a[s1][j] - a[s1][j - 1]) / denom
                } else {
                    0.0
                };
                d += a[s2][j] * ndu[(rk + j as isize) as usize][pk as usize];
            }
            if (r as isize) <= pk {
                let denom = ndu[(pk + 1) as usize][r];
                a[s2][k] = if denom.abs() > 1e-30 {
                    -a[s1][k - 1] / denom
                } else {
                    0.0
                };
                d += a[s2][k] * ndu[r][pk as usize];
            }
            ders[k][r] = d;
            std::mem::swap(&mut s1, &mut s2);
        }
    }

    let mut r_fac = degree as f64;
    for row in ders.iter_mut().take(k_max + 1).skip(1) {
        for val in row.iter_mut() {
            *val *= r_fac;
        }
        r_fac *= (degree - 1) as f64;
    }
    ders
}

/// Rational Non-Uniform B-Spline (NURBS) curve in 3D.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct NurbsCurve {
    pub degree: usize,
    pub control_points: Vec<[f64; 3]>,
    pub weights: Vec<f64>,
    pub knots: Vec<f64>,
}

impl NurbsCurve {
    /// Constructs a validated NURBS curve with a clamped uniform knot vector over `[0, 1]`.
    pub fn clamped_uniform(
        degree: usize,
        control_points: Vec<[f64; 3]>,
        weights: Option<Vec<f64>>,
    ) -> Result<Self, ModelError> {
        let n = control_points.len();
        if degree == 0 || n <= degree {
            return Err(invalid(
                "NurbsCurve requires degree >= 1 and control_points.len() > degree",
            ));
        }
        let weights = weights.unwrap_or_else(|| vec![1.0; n]);
        let knots = clamped_uniform_knots(n, degree);
        let curve = Self {
            degree,
            control_points,
            weights,
            knots,
        };
        curve.validate()?;
        Ok(curve)
    }

    /// Constructs an exact rational quadratic NURBS circular arc (Piegl & Tiller A7.1).
    pub fn circular_arc(
        center: [f64; 3],
        normal: [f64; 3],
        start_dir: [f64; 3],
        radius: f64,
        sweep_rad: f64,
    ) -> Result<Self, ModelError> {
        if center
            .iter()
            .chain(&normal)
            .chain(&start_dir)
            .any(|v| !v.is_finite())
            || !radius.is_finite()
            || radius <= 0.0
            || !sweep_rad.is_finite()
            || sweep_rad.abs() <= 1e-9
            || sweep_rad.abs() > TAU + 1e-9
        {
            return Err(invalid(
                "circular_arc requires finite positive radius and sweep_rad in (0, 2*pi]",
            ));
        }
        let n_dir = try_unit3(normal).ok_or_else(|| invalid("circular_arc normal is zero"))?;
        let x_proj = sub3(start_dir, scale3(n_dir, dot(start_dir, n_dir)));
        let x_axis = try_unit3(x_proj)
            .ok_or_else(|| invalid("circular_arc start_dir is collinear with normal"))?;
        let y_axis =
            try_unit3(cross(n_dir, x_axis)).ok_or_else(|| invalid("circular_arc invalid frame"))?;

        let narcs = ((sweep_rad.abs() / FRAC_PI_2).ceil() as usize).clamp(1, 4);
        let dtheta = sweep_rad / (narcs as f64);
        let w1 = (0.5 * dtheta).cos();

        let point_at = |theta: f64| -> [f64; 3] {
            let (s, c) = theta.sin_cos();
            add3(
                center,
                add3(scale3(x_axis, radius * c), scale3(y_axis, radius * s)),
            )
        };
        let tangent_at = |theta: f64| -> [f64; 3] {
            let (s, c) = theta.sin_cos();
            let sign = if sweep_rad >= 0.0 { 1.0 } else { -1.0 };
            add3(scale3(x_axis, -sign * s), scale3(y_axis, sign * c))
        };

        let mut control_points = Vec::with_capacity(2 * narcs + 1);
        let mut weights = Vec::with_capacity(2 * narcs + 1);

        let mut p0 = point_at(0.0);
        let mut t0 = tangent_at(0.0);
        control_points.push(p0);
        weights.push(1.0);

        let mut theta = 0.0_f64;
        for _ in 0..narcs {
            theta += dtheta;
            let p2 = point_at(theta);
            let t2 = tangent_at(theta);
            // Mid control point is the intersection of tangents at p0 and p2:
            // p1 = p0 + (r * tan(|dtheta|/2)) * t0.
            let dist = radius * (0.5 * dtheta.abs()).tan();
            let p1 = add3(p0, scale3(t0, dist));
            control_points.push(p1);
            weights.push(w1);
            control_points.push(p2);
            weights.push(1.0);
            p0 = p2;
            t0 = t2;
        }

        let mut knots = Vec::with_capacity(2 * narcs + 4);
        knots.extend_from_slice(&[0.0, 0.0, 0.0]);
        for i in 1..narcs {
            let kv = i as f64 / narcs as f64;
            knots.push(kv);
            knots.push(kv);
        }
        knots.extend_from_slice(&[1.0, 1.0, 1.0]);

        let curve = Self {
            degree: 2,
            control_points,
            weights,
            knots,
        };
        curve.validate()?;
        Ok(curve)
    }

    /// Constructs an exact full `2π` rational quadratic NURBS circle.
    pub fn circle(center: [f64; 3], normal: [f64; 3], radius: f64) -> Result<Self, ModelError> {
        let n_dir = try_unit3(normal).ok_or_else(|| invalid("circle normal is zero"))?;
        let start_dir = if n_dir[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        Self::circular_arc(center, n_dir, start_dir, radius, TAU)
    }

    /// Validates knot vector, control points, and strictly positive finite weights.
    pub fn validate(&self) -> Result<(), ModelError> {
        let n = self.control_points.len();
        if self.degree == 0 || n <= self.degree {
            return Err(invalid(
                "NurbsCurve requires degree >= 1 and control_points.len() > degree",
            ));
        }
        if self.weights.len() != n {
            return Err(invalid(
                "NurbsCurve weights length must match control_points length",
            ));
        }
        if self.knots.len() != n + self.degree + 1 {
            return Err(invalid(
                "NurbsCurve knots length must equal control_points.len() + degree + 1",
            ));
        }
        if self.control_points.iter().flatten().any(|v| !v.is_finite()) {
            return Err(invalid("NurbsCurve control_points must be finite"));
        }
        if self.weights.iter().any(|&w| !w.is_finite() || w <= 0.0) {
            return Err(invalid("NurbsCurve weights must be finite and positive"));
        }
        if self.knots.iter().any(|k| !k.is_finite())
            || self.knots.windows(2).any(|w| w[0] > w[1])
            || self.knots[self.degree] >= self.knots[n]
        {
            return Err(invalid(
                "NurbsCurve knots must be finite, non-decreasing, and span a positive domain",
            ));
        }
        Ok(())
    }

    /// Returns the valid parameter interval `[u_min, u_max]`.
    pub fn domain(&self) -> (f64, f64) {
        (
            self.knots[self.degree],
            self.knots[self.control_points.len()],
        )
    }

    fn clamp_u(&self, u: f64) -> Result<f64, ModelError> {
        if !u.is_finite() {
            return Err(invalid("NurbsCurve parameter u must be finite"));
        }
        let (u0, u1) = self.domain();
        Ok(u.clamp(u0, u1))
    }

    /// Evaluates the rational curve point `C(u)` using Cox–de Boor basis functions.
    pub fn eval(&self, u: f64) -> Result<[f64; 3], ModelError> {
        self.validate()?;
        let u = self.clamp_u(u)?;
        let n = self.control_points.len();
        let span = find_span(n, self.degree, u, &self.knots);
        let basis = basis_funs(span, u, self.degree, &self.knots);

        let mut num = [0.0_f64; 3];
        let mut den = 0.0_f64;
        for (j, &nj) in basis.iter().enumerate() {
            let idx = span - self.degree + j;
            let nw = nj * self.weights[idx];
            let p = self.control_points[idx];
            num[0] += nw * p[0];
            num[1] += nw * p[1];
            num[2] += nw * p[2];
            den += nw;
        }
        if den.abs() <= 1e-18 {
            return Err(invalid("NurbsCurve rational denominator vanished"));
        }
        Ok(scale3(num, 1.0 / den))
    }

    /// Evaluates `(C(u), C'(u))` using exact rational B-spline basis derivatives.
    pub fn eval_with_derivative(&self, u: f64) -> Result<([f64; 3], [f64; 3]), ModelError> {
        self.validate()?;
        let u = self.clamp_u(u)?;
        let n = self.control_points.len();
        let span = find_span(n, self.degree, u, &self.knots);
        let ders = ders_basis_funs(span, u, self.degree, &self.knots, 1);

        let mut a0 = [0.0_f64; 3];
        let mut a1 = [0.0_f64; 3];
        let mut w0 = 0.0_f64;
        let mut w1 = 0.0_f64;
        for (j, (&d0, &d1)) in ders[0]
            .iter()
            .zip(&ders[1])
            .enumerate()
            .take(self.degree + 1)
        {
            let idx = span - self.degree + j;
            let w = self.weights[idx];
            let p = self.control_points[idx];
            let b0 = d0 * w;
            let b1 = d1 * w;
            a0 = add3(a0, scale3(p, b0));
            a1 = add3(a1, scale3(p, b1));
            w0 += b0;
            w1 += b1;
        }
        if w0.abs() <= 1e-18 {
            return Err(invalid("NurbsCurve rational denominator vanished"));
        }
        let c = scale3(a0, 1.0 / w0);
        let dc = scale3(sub3(a1, scale3(c, w1)), 1.0 / w0);
        Ok((c, dc))
    }

    /// Evaluates the exact unit tangent vector at parameter `u`.
    pub fn tangent(&self, u: f64) -> Result<[f64; 3], ModelError> {
        let (_, dc) = self.eval_with_derivative(u)?;
        if let Some(t) = try_unit3(dc) {
            return Ok(t);
        }
        // Handle degenerate endpoint velocity via small interior step.
        let (u0, u1) = self.domain();
        let eps = (u1 - u0) * 1e-5;
        let ua = (u - eps).max(u0);
        let ub = (u + eps).min(u1);
        let pa = self.eval(ua)?;
        let pb = self.eval(ub)?;
        try_unit3(sub3(pb, pa))
            .ok_or_else(|| invalid("NurbsCurve tangent is degenerate at requested parameter"))
    }

    /// Evaluates `count` points at normalized parameter `t ∈ [0, 1]`.
    pub fn eval_normalized(&self, t: f64) -> Result<[f64; 3], ModelError> {
        if !t.is_finite() {
            return Err(invalid("NurbsCurve normalized parameter must be finite"));
        }
        let (u0, u1) = self.domain();
        let u = u0 + t.clamp(0.0, 1.0) * (u1 - u0);
        self.eval(u)
    }

    /// Resamples the curve into `count` approximately equal-arc-length 3D points.
    pub fn resample_arc_length(&self, count: usize) -> Result<Vec<[f64; 3]>, ModelError> {
        self.validate()?;
        if !(2..=4096).contains(&count) {
            return Err(invalid(
                "NurbsCurve::resample_arc_length requires count in 2..=4096",
            ));
        }
        let (u0, u1) = self.domain();
        let dense = (count * 8).clamp(256, 8192);
        let mut us = Vec::with_capacity(dense + 1);
        let mut pts = Vec::with_capacity(dense + 1);
        let mut cum = Vec::with_capacity(dense + 1);
        for i in 0..=dense {
            let u = u0 + (u1 - u0) * (i as f64 / dense as f64);
            let p = self.eval(u)?;
            if i == 0 {
                cum.push(0.0);
            } else {
                let d = norm3(sub3(p, pts[i - 1]));
                cum.push(cum[i - 1] + d);
            }
            us.push(u);
            pts.push(p);
        }
        let total = *cum.last().unwrap_or(&0.0);
        if total <= 1e-12 {
            return Err(invalid("NurbsCurve has zero arc length"));
        }

        let mut out = Vec::with_capacity(count);
        for k in 0..count {
            if k == 0 {
                out.push(pts[0]);
            } else if k + 1 == count {
                out.push(pts[dense]);
            } else {
                let target_s = total * (k as f64 / (count - 1) as f64);
                let idx = cum
                    .partition_point(|&s| s <= target_s)
                    .saturating_sub(1)
                    .min(dense - 1);
                let s0 = cum[idx];
                let s1 = cum[idx + 1];
                let frac = if s1 > s0 {
                    ((target_s - s0) / (s1 - s0)).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let u = us[idx] + frac * (us[idx + 1] - us[idx]);
                out.push(self.eval(u)?);
            }
        }
        Ok(out)
    }
}

/// Tensor-product rational B-spline (NURBS) surface in 3D.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct NurbsSurface {
    pub degree_u: usize,
    pub degree_v: usize,
    /// `nu × nv` control point grid (row = u index, column = v index).
    pub control_grid: Vec<Vec<[f64; 3]>>,
    /// Matching `nu × nv` strictly positive weights.
    pub weights: Vec<Vec<f64>>,
    pub knots_u: Vec<f64>,
    pub knots_v: Vec<f64>,
}

impl NurbsSurface {
    /// Constructs a validated NURBS surface with clamped uniform knot vectors over `[0, 1]^2`.
    pub fn clamped_uniform(
        degree_u: usize,
        degree_v: usize,
        control_grid: Vec<Vec<[f64; 3]>>,
        weights: Option<Vec<Vec<f64>>>,
    ) -> Result<Self, ModelError> {
        let nu = control_grid.len();
        let nv = control_grid.first().map_or(0, Vec::len);
        if degree_u == 0 || degree_v == 0 || nu <= degree_u || nv <= degree_v {
            return Err(invalid(
                "NurbsSurface requires degree >= 1 and control grid dimensions > degrees",
            ));
        }
        let weights = weights.unwrap_or_else(|| vec![vec![1.0; nv]; nu]);
        let knots_u = clamped_uniform_knots(nu, degree_u);
        let knots_v = clamped_uniform_knots(nv, degree_v);
        let surface = Self {
            degree_u,
            degree_v,
            control_grid,
            weights,
            knots_u,
            knots_v,
        };
        surface.validate()?;
        Ok(surface)
    }

    /// Validates dimensions, knot vectors, control points, and strictly positive weights.
    pub fn validate(&self) -> Result<(), ModelError> {
        let nu = self.control_grid.len();
        let nv = self.control_grid.first().map_or(0, Vec::len);
        if self.degree_u == 0 || self.degree_v == 0 || nu <= self.degree_u || nv <= self.degree_v {
            return Err(invalid(
                "NurbsSurface requires degree >= 1 and control grid dimensions > degrees",
            ));
        }
        if self.control_grid.iter().any(|row| row.len() != nv) {
            return Err(invalid("NurbsSurface control_grid must be rectangular"));
        }
        if self.weights.len() != nu || self.weights.iter().any(|row| row.len() != nv) {
            return Err(invalid(
                "NurbsSurface weights grid must match control_grid dimensions",
            ));
        }
        if self.knots_u.len() != nu + self.degree_u + 1
            || self.knots_v.len() != nv + self.degree_v + 1
        {
            return Err(invalid("NurbsSurface knot vector length mismatch"));
        }
        if self
            .control_grid
            .iter()
            .flatten()
            .flatten()
            .any(|v| !v.is_finite())
        {
            return Err(invalid("NurbsSurface control points must be finite"));
        }
        if self
            .weights
            .iter()
            .flatten()
            .any(|&w| !w.is_finite() || w <= 0.0)
        {
            return Err(invalid("NurbsSurface weights must be finite and positive"));
        }
        if self.knots_u.iter().any(|k| !k.is_finite())
            || self.knots_v.iter().any(|k| !k.is_finite())
            || self.knots_u.windows(2).any(|w| w[0] > w[1])
            || self.knots_v.windows(2).any(|w| w[0] > w[1])
            || self.knots_u[self.degree_u] >= self.knots_u[nu]
            || self.knots_v[self.degree_v] >= self.knots_v[nv]
        {
            return Err(invalid("NurbsSurface knot vectors are invalid"));
        }
        Ok(())
    }

    /// Returns the valid `(u_domain, v_domain)` intervals.
    pub fn domain(&self) -> ((f64, f64), (f64, f64)) {
        let nu = self.control_grid.len();
        let nv = self.control_grid[0].len();
        (
            (self.knots_u[self.degree_u], self.knots_u[nu]),
            (self.knots_v[self.degree_v], self.knots_v[nv]),
        )
    }

    /// Evaluates the rational surface point `S(u, v)`.
    pub fn eval(&self, u: f64, v: f64) -> Result<[f64; 3], ModelError> {
        self.validate()?;
        if !u.is_finite() || !v.is_finite() {
            return Err(invalid("NurbsSurface parameters must be finite"));
        }
        let nu = self.control_grid.len();
        let nv = self.control_grid[0].len();
        let ((u0, u1), (v0, v1)) = self.domain();
        let u = u.clamp(u0, u1);
        let v = v.clamp(v0, v1);

        let span_u = find_span(nu, self.degree_u, u, &self.knots_u);
        let span_v = find_span(nv, self.degree_v, v, &self.knots_v);
        let bu = basis_funs(span_u, u, self.degree_u, &self.knots_u);
        let bv = basis_funs(span_v, v, self.degree_v, &self.knots_v);

        let mut num = [0.0_f64; 3];
        let mut den = 0.0_f64;
        for (i, &nui) in bu.iter().enumerate() {
            let iu = span_u - self.degree_u + i;
            for (j, &nvj) in bv.iter().enumerate() {
                let iv = span_v - self.degree_v + j;
                let coeff = nui * nvj * self.weights[iu][iv];
                let p = self.control_grid[iu][iv];
                num[0] += coeff * p[0];
                num[1] += coeff * p[1];
                num[2] += coeff * p[2];
                den += coeff;
            }
        }
        if den.abs() <= 1e-18 {
            return Err(invalid("NurbsSurface rational denominator vanished"));
        }
        Ok(scale3(num, 1.0 / den))
    }

    /// Evaluates `(S(u, v), ∂S/∂u, ∂S/∂v)` analytically using rational basis derivatives.
    #[allow(clippy::type_complexity)]
    pub fn eval_with_partials(
        &self,
        u: f64,
        v: f64,
    ) -> Result<([f64; 3], [f64; 3], [f64; 3]), ModelError> {
        self.validate()?;
        if !u.is_finite() || !v.is_finite() {
            return Err(invalid("NurbsSurface parameters must be finite"));
        }
        let nu = self.control_grid.len();
        let nv = self.control_grid[0].len();
        let ((u0, u1), (v0, v1)) = self.domain();
        let u = u.clamp(u0, u1);
        let v = v.clamp(v0, v1);

        let span_u = find_span(nu, self.degree_u, u, &self.knots_u);
        let span_v = find_span(nv, self.degree_v, v, &self.knots_v);
        let du = ders_basis_funs(span_u, u, self.degree_u, &self.knots_u, 1);
        let dv = ders_basis_funs(span_v, v, self.degree_v, &self.knots_v, 1);

        let mut a = [0.0_f64; 3];
        let mut au = [0.0_f64; 3];
        let mut av = [0.0_f64; 3];
        let mut w = 0.0_f64;
        let mut wu = 0.0_f64;
        let mut wv = 0.0_f64;

        for (i, (&du0, &du1)) in du[0].iter().zip(&du[1]).enumerate().take(self.degree_u + 1) {
            let iu = span_u - self.degree_u + i;
            for (j, (&dv0, &dv1)) in dv[0].iter().zip(&dv[1]).enumerate().take(self.degree_v + 1) {
                let iv = span_v - self.degree_v + j;
                let wt = self.weights[iu][iv];
                let p = self.control_grid[iu][iv];
                let c00 = du0 * dv0 * wt;
                let c10 = du1 * dv0 * wt;
                let c01 = du0 * dv1 * wt;
                a = add3(a, scale3(p, c00));
                au = add3(au, scale3(p, c10));
                av = add3(av, scale3(p, c01));
                w += c00;
                wu += c10;
                wv += c01;
            }
        }
        if w.abs() <= 1e-18 {
            return Err(invalid("NurbsSurface rational denominator vanished"));
        }
        let s = scale3(a, 1.0 / w);
        let su = scale3(sub3(au, scale3(s, wu)), 1.0 / w);
        let sv = scale3(sub3(av, scale3(s, wv)), 1.0 / w);
        Ok((s, su, sv))
    }

    /// Evaluates the analytic unit surface normal `normalize(∂S/∂u × ∂S/∂v)`.
    pub fn normal(&self, u: f64, v: f64) -> Result<[f64; 3], ModelError> {
        let (_, su, sv) = self.eval_with_partials(u, v)?;
        try_unit3(cross(su, sv))
            .ok_or_else(|| invalid("NurbsSurface normal is degenerate at requested (u, v)"))
    }

    /// Tessellates the NURBS surface into a validated manifold open-sheet `PolyMesh`.
    pub fn tessellate(&self, u_steps: usize, v_steps: usize) -> Result<PolyMesh, ModelError> {
        self.validate()?;
        check_tessellation_steps(u_steps, v_steps)?;
        let ((u0, u1), (v0, v1)) = self.domain();
        let mut grid = vec![vec![[0.0_f64; 3]; v_steps + 1]; u_steps + 1];
        for (iu, row) in grid.iter_mut().enumerate() {
            let u = u0 + (u1 - u0) * (iu as f64 / u_steps as f64);
            for (iv, slot) in row.iter_mut().enumerate() {
                let v = v0 + (v1 - v0) * (iv as f64 / v_steps as f64);
                *slot = self.eval(u, v)?;
            }
        }
        mesh_from_point_grid(&grid)
    }

    /// Tessellates the NURBS surface into a watertight closed solid shell of thickness `thickness`
    /// centered symmetrically along the analytic surface normals (`±0.5 * thickness`).
    pub fn tessellate_solid_patch(
        &self,
        u_steps: usize,
        v_steps: usize,
        thickness: f32,
    ) -> Result<PolyMesh, ModelError> {
        self.validate()?;
        check_tessellation_steps(u_steps, v_steps)?;
        if !thickness.is_finite() || thickness <= 1e-5 {
            return Err(invalid(
                "tessellate_solid_patch requires finite thickness > 1e-5",
            ));
        }
        let half_t = 0.5 * f64::from(thickness);
        let ((u0, u1), (v0, v1)) = self.domain();

        let mut top_grid = vec![vec![[0.0_f64; 3]; v_steps + 1]; u_steps + 1];
        let mut bot_grid = vec![vec![[0.0_f64; 3]; v_steps + 1]; u_steps + 1];
        for iu in 0..=u_steps {
            let u = u0 + (u1 - u0) * (iu as f64 / u_steps as f64);
            for iv in 0..=v_steps {
                let v = v0 + (v1 - v0) * (iv as f64 / v_steps as f64);
                let (s, su, sv) = self.eval_with_partials(u, v)?;
                let n = try_unit3(cross(su, sv)).ok_or_else(|| {
                    invalid("tessellate_solid_patch encountered degenerate surface normal")
                })?;
                top_grid[iu][iv] = add3(s, scale3(n, half_t));
                bot_grid[iu][iv] = sub3(s, scale3(n, half_t));
            }
        }

        let mut mesh = PolyMesh::default();
        let mut top_ids = vec![vec![VertexId(0); v_steps + 1]; u_steps + 1];
        let mut bot_ids = vec![vec![VertexId(0); v_steps + 1]; u_steps + 1];

        for iu in 0..=u_steps {
            for iv in 0..=v_steps {
                let tid = VertexId(mesh.next_id);
                mesh.next_id += 1;
                mesh.vertices
                    .insert(tid, top_grid[iu][iv].map(|c| c as f32));
                top_ids[iu][iv] = tid;

                let bid = VertexId(mesh.next_id);
                mesh.next_id += 1;
                mesh.vertices
                    .insert(bid, bot_grid[iu][iv].map(|c| c as f32));
                bot_ids[iu][iv] = bid;
            }
        }

        let push_tri =
            |mesh: &mut PolyMesh, vids: [VertexId; 3], uvs: [[f32; 2]; 3], flat: bool| {
                let fid = FaceId(mesh.next_id);
                mesh.next_id += 1;
                mesh.faces.insert(
                    fid,
                    PolyFace {
                        vertices: vids.to_vec(),
                        corner_uvs: uvs.to_vec(),
                        material: 0,
                        shading: if flat {
                            FaceShading::Flat
                        } else {
                            FaceShading::Smooth
                        },
                        quad_diagonal: None,
                        hole_starts: Vec::new(),
                        hole_names: Vec::new(),
                    },
                );
            };

        // Top (+normal) and bottom (-normal) faces.
        for iu in 0..u_steps {
            let u_a = (iu as f64 / u_steps as f64) as f32;
            let u_b = ((iu + 1) as f64 / u_steps as f64) as f32;
            for iv in 0..v_steps {
                let v_a = (iv as f64 / v_steps as f64) as f32;
                let v_b = ((iv + 1) as f64 / v_steps as f64) as f32;
                // Top: (iu, iv) -> (iu+1, iv) -> (iu+1, iv+1) -> (iu, iv+1) aligns with dS/du x dS/dv.
                let t00 = top_ids[iu][iv];
                let t10 = top_ids[iu + 1][iv];
                let t11 = top_ids[iu + 1][iv + 1];
                let t01 = top_ids[iu][iv + 1];
                push_tri(
                    &mut mesh,
                    [t00, t10, t11],
                    [[u_a, v_a], [u_b, v_a], [u_b, v_b]],
                    false,
                );
                push_tri(
                    &mut mesh,
                    [t00, t11, t01],
                    [[u_a, v_a], [u_b, v_b], [u_a, v_b]],
                    false,
                );

                // Bottom: reversed winding (-normal).
                let b00 = bot_ids[iu][iv];
                let b10 = bot_ids[iu + 1][iv];
                let b11 = bot_ids[iu + 1][iv + 1];
                let b01 = bot_ids[iu][iv + 1];
                push_tri(
                    &mut mesh,
                    [b00, b11, b10],
                    [[u_a, v_a], [u_b, v_b], [u_b, v_a]],
                    false,
                );
                push_tri(
                    &mut mesh,
                    [b00, b01, b11],
                    [[u_a, v_a], [u_a, v_b], [u_b, v_b]],
                    false,
                );
            }
        }

        // Stitch 4 side rims to close the solid shell with outward-facing normals.
        // Rim 1: iv = 0, iu increases 0..u_steps (top edge is t[iu][0] -> t[iu+1][0]; rim uses reversed top edge).
        for iu in 0..u_steps {
            let u_a = (iu as f64 / u_steps as f64) as f32;
            let u_b = ((iu + 1) as f64 / u_steps as f64) as f32;
            let t0 = top_ids[iu][0];
            let t1 = top_ids[iu + 1][0];
            let b0 = bot_ids[iu][0];
            let b1 = bot_ids[iu + 1][0];
            push_tri(
                &mut mesh,
                [t1, t0, b0],
                [[u_b, 1.0], [u_a, 1.0], [u_a, 0.0]],
                true,
            );
            push_tri(
                &mut mesh,
                [t1, b0, b1],
                [[u_b, 1.0], [u_a, 0.0], [u_b, 0.0]],
                true,
            );
        }
        // Rim 2: iv = v_steps, iu increases 0..u_steps (top edge is t[iu+1][v] -> t[iu][v]).
        for iu in 0..u_steps {
            let u_a = (iu as f64 / u_steps as f64) as f32;
            let u_b = ((iu + 1) as f64 / u_steps as f64) as f32;
            let t0 = top_ids[iu][v_steps];
            let t1 = top_ids[iu + 1][v_steps];
            let b0 = bot_ids[iu][v_steps];
            let b1 = bot_ids[iu + 1][v_steps];
            push_tri(
                &mut mesh,
                [t0, t1, b1],
                [[u_a, 1.0], [u_b, 1.0], [u_b, 0.0]],
                true,
            );
            push_tri(
                &mut mesh,
                [t0, b1, b0],
                [[u_a, 1.0], [u_b, 0.0], [u_a, 0.0]],
                true,
            );
        }
        // Rim 3: iu = 0, iv increases 0..v_steps (top edge is t[0][iv+1] -> t[0][iv]).
        for iv in 0..v_steps {
            let v_a = (iv as f64 / v_steps as f64) as f32;
            let v_b = ((iv + 1) as f64 / v_steps as f64) as f32;
            let t0 = top_ids[0][iv];
            let t1 = top_ids[0][iv + 1];
            let b0 = bot_ids[0][iv];
            let b1 = bot_ids[0][iv + 1];
            push_tri(
                &mut mesh,
                [t0, t1, b1],
                [[v_a, 1.0], [v_b, 1.0], [v_b, 0.0]],
                true,
            );
            push_tri(
                &mut mesh,
                [t0, b1, b0],
                [[v_a, 1.0], [v_b, 0.0], [v_a, 0.0]],
                true,
            );
        }
        // Rim 4: iu = u_steps, iv increases 0..v_steps (top edge is t[u][iv] -> t[u][iv+1]).
        for iv in 0..v_steps {
            let v_a = (iv as f64 / v_steps as f64) as f32;
            let v_b = ((iv + 1) as f64 / v_steps as f64) as f32;
            let t0 = top_ids[u_steps][iv];
            let t1 = top_ids[u_steps][iv + 1];
            let b0 = bot_ids[u_steps][iv];
            let b1 = bot_ids[u_steps][iv + 1];
            push_tri(
                &mut mesh,
                [t1, t0, b0],
                [[v_b, 1.0], [v_a, 1.0], [v_a, 0.0]],
                true,
            );
            push_tri(
                &mut mesh,
                [t1, b0, b1],
                [[v_b, 1.0], [v_a, 0.0], [v_b, 0.0]],
                true,
            );
        }

        rebuild_edges(&mut mesh)?;
        validate(&mesh)?;
        Ok(mesh)
    }
}

fn check_tessellation_steps(u_steps: usize, v_steps: usize) -> Result<(), ModelError> {
    if u_steps == 0
        || v_steps == 0
        || u_steps > MAX_TESSELLATION_STEPS
        || v_steps > MAX_TESSELLATION_STEPS
    {
        return Err(invalid(format!(
            "surface tessellation steps must be in 1..={MAX_TESSELLATION_STEPS}"
        )));
    }
    Ok(())
}

fn mesh_from_point_grid(grid: &[Vec<[f64; 3]>]) -> Result<PolyMesh, ModelError> {
    let nu = grid.len() - 1;
    let nv = grid[0].len() - 1;
    let mut mesh = PolyMesh::default();
    let mut ids = vec![vec![VertexId(0); nv + 1]; nu + 1];

    for (iu, row) in grid.iter().enumerate() {
        for (iv, &p) in row.iter().enumerate() {
            if p.iter().any(|c| !c.is_finite()) {
                return Err(invalid("surface evaluation produced non-finite coordinate"));
            }
            let id = VertexId(mesh.next_id);
            mesh.next_id += 1;
            mesh.vertices.insert(id, p.map(|c| c as f32));
            ids[iu][iv] = id;
        }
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

    for iu in 0..nu {
        let u0 = (iu as f64 / nu as f64) as f32;
        let u1 = ((iu + 1) as f64 / nu as f64) as f32;
        for iv in 0..nv {
            let v0 = (iv as f64 / nv as f64) as f32;
            let v1 = ((iv + 1) as f64 / nv as f64) as f32;
            let a = ids[iu][iv];
            let b = ids[iu + 1][iv];
            let c = ids[iu + 1][iv + 1];
            let d = ids[iu][iv + 1];
            push_tri(&mut mesh, [a, b, c], [[u0, v0], [u1, v0], [u1, v1]]);
            push_tri(&mut mesh, [a, c, d], [[u0, v0], [u1, v1], [u0, v1]]);
        }
    }

    rebuild_edges(&mut mesh)?;
    validate(&mesh)?;
    Ok(mesh)
}

/// Bilinear Coons patch transfinite interpolation over 4 boundary NURBS curves:
/// `c_u0(u)` at `v = 0`, `c_u1(u)` at `v = 1`, `c_v0(v)` at `u = 0`, and `c_v1(v)` at `u = 1`.
pub fn coons_patch(
    c_u0: &NurbsCurve,
    c_u1: &NurbsCurve,
    c_v0: &NurbsCurve,
    c_v1: &NurbsCurve,
    u_steps: usize,
    v_steps: usize,
) -> Result<PolyMesh, ModelError> {
    c_u0.validate()?;
    c_u1.validate()?;
    c_v0.validate()?;
    c_v1.validate()?;
    check_tessellation_steps(u_steps, v_steps)?;

    let p00_a = c_u0.eval_normalized(0.0)?;
    let p00_b = c_v0.eval_normalized(0.0)?;
    let p10_a = c_u0.eval_normalized(1.0)?;
    let p10_b = c_v1.eval_normalized(0.0)?;
    let p01_a = c_u1.eval_normalized(0.0)?;
    let p01_b = c_v0.eval_normalized(1.0)?;
    let p11_a = c_u1.eval_normalized(1.0)?;
    let p11_b = c_v1.eval_normalized(1.0)?;

    const CORNER_TOL: f64 = 1e-3;
    for (a, b, label) in [
        (p00_a, p00_b, "(0,0)"),
        (p10_a, p10_b, "(1,0)"),
        (p01_a, p01_b, "(0,1)"),
        (p11_a, p11_b, "(1,1)"),
    ] {
        if norm3(sub3(a, b)) > CORNER_TOL {
            return Err(invalid(format!(
                "coons_patch boundary curves do not meet at corner {label}"
            )));
        }
    }

    let p00 = scale3(add3(p00_a, p00_b), 0.5);
    let p10 = scale3(add3(p10_a, p10_b), 0.5);
    let p01 = scale3(add3(p01_a, p01_b), 0.5);
    let p11 = scale3(add3(p11_a, p11_b), 0.5);

    let mut cu0_samples = Vec::with_capacity(u_steps + 1);
    let mut cu1_samples = Vec::with_capacity(u_steps + 1);
    for iu in 0..=u_steps {
        let u = iu as f64 / u_steps as f64;
        cu0_samples.push(c_u0.eval_normalized(u)?);
        cu1_samples.push(c_u1.eval_normalized(u)?);
    }

    let mut cv0_samples = Vec::with_capacity(v_steps + 1);
    let mut cv1_samples = Vec::with_capacity(v_steps + 1);
    for iv in 0..=v_steps {
        let v = iv as f64 / v_steps as f64;
        cv0_samples.push(c_v0.eval_normalized(v)?);
        cv1_samples.push(c_v1.eval_normalized(v)?);
    }

    let mut grid = vec![vec![[0.0_f64; 3]; v_steps + 1]; u_steps + 1];
    for iu in 0..=u_steps {
        let u = iu as f64 / u_steps as f64;
        for iv in 0..=v_steps {
            let v = iv as f64 / v_steps as f64;
            let lu = add3(scale3(cu0_samples[iu], 1.0 - v), scale3(cu1_samples[iu], v));
            let lv = add3(scale3(cv0_samples[iv], 1.0 - u), scale3(cv1_samples[iv], u));
            let b = add3(
                add3(
                    scale3(p00, (1.0 - u) * (1.0 - v)),
                    scale3(p10, u * (1.0 - v)),
                ),
                add3(scale3(p01, (1.0 - u) * v), scale3(p11, u * v)),
            );
            grid[iu][iv] = sub3(add3(lu, lv), b);
        }
    }

    mesh_from_point_grid(&grid)
}

fn lagrange_basis(params: &[f64], t: f64) -> Vec<f64> {
    let n = params.len();
    let mut out = vec![1.0_f64; n];
    for i in 0..n {
        let mut prod = 1.0_f64;
        for j in 0..n {
            if i != j {
                prod *= (t - params[j]) / (params[i] - params[j]);
            }
        }
        out[i] = prod;
    }
    out
}

/// Evaluates a Gordon transfinite interpolation surface over an intersecting curve network
/// (`u_curves[j](u)` at `v = v_params[j]`, `v_curves[i](v)` at `u = u_params[i]`) and
/// tessellates it into a validated manifold `PolyMesh`.
pub fn gordon_patch(
    u_curves: &[NurbsCurve],
    v_curves: &[NurbsCurve],
    u_params: &[f64],
    v_params: &[f64],
    u_steps: usize,
    v_steps: usize,
) -> Result<PolyMesh, ModelError> {
    check_tessellation_steps(u_steps, v_steps)?;
    let n_v = u_curves.len();
    let n_u = v_curves.len();
    if n_u < 2 || n_v < 2 || n_u > 16 || n_v > 16 {
        return Err(invalid(
            "gordon_patch requires 2..=16 u_curves and 2..=16 v_curves",
        ));
    }
    if u_params.len() != n_u || v_params.len() != n_v {
        return Err(invalid(
            "gordon_patch parameter arrays must match v_curves (u_params) and u_curves (v_params) counts",
        ));
    }
    if u_params
        .iter()
        .chain(v_params.iter())
        .any(|p| !p.is_finite())
        || u_params.windows(2).any(|w| w[0] >= w[1])
        || v_params.windows(2).any(|w| w[0] >= w[1])
    {
        return Err(invalid(
            "gordon_patch u_params and v_params must be finite and strictly increasing",
        ));
    }
    for c in u_curves.iter().chain(v_curves.iter()) {
        c.validate()?;
    }

    // Normalize u_params and v_params to [0, 1].
    let u_min = u_params[0];
    let u_span = u_params[n_u - 1] - u_min;
    let v_min = v_params[0];
    let v_span = v_params[n_v - 1] - v_min;
    let u_norm: Vec<f64> = u_params.iter().map(|&p| (p - u_min) / u_span).collect();
    let v_norm: Vec<f64> = v_params.iter().map(|&p| (p - v_min) / v_span).collect();

    // Verify curve network compatibility at all M x N intersection points Q_{i,j}.
    const INTERSECT_TOL: f64 = 1e-3;
    let mut q_grid = vec![vec![[0.0_f64; 3]; n_v]; n_u];
    for i in 0..n_u {
        for j in 0..n_v {
            let pu = u_curves[j].eval_normalized(u_norm[i])?;
            let pv = v_curves[i].eval_normalized(v_norm[j])?;
            if norm3(sub3(pu, pv)) > INTERSECT_TOL {
                return Err(invalid(format!(
                    "gordon_patch curve mismatch at intersection ({i}, {j})"
                )));
            }
            q_grid[i][j] = scale3(add3(pu, pv), 0.5);
        }
    }

    // Pre-sample curves on the evaluation grid.
    let mut u_samples = vec![vec![[0.0_f64; 3]; u_steps + 1]; n_v];
    for (j, curve) in u_curves.iter().enumerate() {
        for (iu, slot) in u_samples[j].iter_mut().enumerate() {
            let u = iu as f64 / u_steps as f64;
            *slot = curve.eval_normalized(u)?;
        }
    }
    let mut v_samples = vec![vec![[0.0_f64; 3]; v_steps + 1]; n_u];
    for (i, curve) in v_curves.iter().enumerate() {
        for (iv, slot) in v_samples[i].iter_mut().enumerate() {
            let v = iv as f64 / v_steps as f64;
            *slot = curve.eval_normalized(v)?;
        }
    }

    let phi_table: Vec<Vec<f64>> = (0..=u_steps)
        .map(|iu| lagrange_basis(&u_norm, iu as f64 / u_steps as f64))
        .collect();
    let psi_table: Vec<Vec<f64>> = (0..=v_steps)
        .map(|iv| lagrange_basis(&v_norm, iv as f64 / v_steps as f64))
        .collect();

    let mut grid = vec![vec![[0.0_f64; 3]; v_steps + 1]; u_steps + 1];
    for iu in 0..=u_steps {
        let phi = &phi_table[iu];
        for iv in 0..=v_steps {
            let psi = &psi_table[iv];
            let mut s_u = [0.0_f64; 3];
            for (j, &psi_j) in psi.iter().enumerate() {
                s_u = add3(s_u, scale3(u_samples[j][iu], psi_j));
            }
            let mut s_v = [0.0_f64; 3];
            for (i, &phi_i) in phi.iter().enumerate() {
                s_v = add3(s_v, scale3(v_samples[i][iv], phi_i));
            }
            let mut s_uv = [0.0_f64; 3];
            for (i, &phi_i) in phi.iter().enumerate() {
                for (j, &psi_j) in psi.iter().enumerate() {
                    s_uv = add3(s_uv, scale3(q_grid[i][j], phi_i * psi_j));
                }
            }
            grid[iu][iv] = sub3(add3(s_u, s_v), s_uv);
        }
    }

    mesh_from_point_grid(&grid)
}
