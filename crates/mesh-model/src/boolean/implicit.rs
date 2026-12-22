//! Exact indirect / implicit points (`Explicit`, `Lpi`, `Tpi`, `CoplanarCross`) and
//! interval-filtered exact predicates (`orient2d`, `orient3d`, `incircle`, `point_cmp`)
//! for local mesh arrangements (Cherchi et al. 2020 style in pure safe Rust).
//!
//! Because every implicit point references ONLY original input `f32` vertices, algebraic
//! degree stays bounded (degree <= 4), eliminating cascading rational bit-width blowup
//! across chained splits and enabling >99% fast-path resolution in certified `f64`
//! interval arithmetic.

use crate::ModelError;
use crate::boolean::{
    common_dyadic_shift32, gcd_bigint, gcd_u128, rounded_shifted_big, rounded_shifted_i128,
    scaled_dyadic32_big, scaled_dyadic32_i128,
};
use num_bigint::BigInt;
use num_traits::{One, Signed, ToPrimitive, Zero};
use std::cmp::Ordering;
use std::collections::BTreeMap;

/// Symbolic definition of a vertex in an exact mesh arrangement.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ImplicitPoint {
    /// Original input vertex index in `ImplicitArena::explicit_positions`.
    Explicit(u32),
    /// Exact line-plane intersection of input edge `e` with plane of input triangle `t`.
    Lpi { e: [u32; 2], t: [u32; 3] },
    /// Exact three-plane intersection of input triangles `t0`, `t1`, `t2`.
    Tpi {
        t0: [u32; 3],
        t1: [u32; 3],
        t2: [u32; 3],
    },
    /// Exact intersection of two coplanar input edges `e0`, `e1` in projection `axes`.
    CoplanarCross {
        e0: [u32; 2],
        e1: [u32; 2],
        axes: [usize; 2],
    },
}

/// Reduced canonical exact homogeneous 3D point `(p / d)` in `unit_shift` dyadic units.
///
/// Invariants:
/// - `d > 0`
/// - `gcd(d, |p[0]|, |p[1]|, |p[2]|) == 1`
/// - `I128` is used whenever all 4 reduced integers fit in `i128`.
///
/// Therefore derived `Eq` is exact mathematical equality and `Ord` is canonical.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ExactHomo {
    I128 { p: [i128; 3], d: i128 },
    Big { p: [BigInt; 3], d: BigInt },
}

impl ExactHomo {
    pub(crate) fn from_i128(mut p: [i128; 3], mut d: i128) -> Self {
        debug_assert!(d != 0);
        if d < 0 {
            if let (Some(p0), Some(p1), Some(p2), Some(dn)) = (
                p[0].checked_neg(),
                p[1].checked_neg(),
                p[2].checked_neg(),
                d.checked_neg(),
            ) {
                p = [p0, p1, p2];
                d = dn;
            } else {
                return Self::from_big(p.map(BigInt::from), BigInt::from(d));
            }
        }
        if d == 1 {
            return Self::I128 { p, d: 1 };
        }
        let mut g = d.unsigned_abs();
        for c in p {
            g = gcd_u128(g, c.unsigned_abs());
            if g == 1 {
                break;
            }
        }
        if g > 1 {
            let gi = g as i128;
            p = [p[0] / gi, p[1] / gi, p[2] / gi];
            d /= gi;
        }
        Self::I128 { p, d }
    }

    pub(crate) fn from_big(mut p: [BigInt; 3], mut d: BigInt) -> Self {
        debug_assert!(!d.is_zero());
        if d.is_negative() {
            d = -d;
            p = p.map(|c| -c);
        }
        let mut min_tz = d.trailing_zeros().unwrap_or(0);
        for c in &p {
            if !c.is_zero() {
                min_tz = min_tz.min(c.trailing_zeros().unwrap_or(0));
            }
        }
        if min_tz > 0 {
            let s = min_tz as usize;
            d >>= s;
            for c in &mut p {
                *c >>= s;
            }
        }
        if !d.is_one() {
            let mut g = d.clone();
            for c in &p {
                if !c.is_zero() {
                    g = gcd_bigint(&g, c);
                    if g.is_one() {
                        break;
                    }
                }
            }
            if !g.is_one() {
                d /= &g;
                for c in &mut p {
                    *c = &*c / &g;
                }
            }
        }
        if let (Some(p0), Some(p1), Some(p2), Some(di)) =
            (p[0].to_i128(), p[1].to_i128(), p[2].to_i128(), d.to_i128())
        {
            Self::I128 {
                p: [p0, p1, p2],
                d: di,
            }
        } else {
            Self::Big { p, d }
        }
    }

    pub(crate) fn from_f32(pos: [f32; 3], unit_shift: u32) -> Self {
        if let (Some(x), Some(y), Some(z)) = (
            scaled_dyadic32_i128(pos[0], unit_shift),
            scaled_dyadic32_i128(pos[1], unit_shift),
            scaled_dyadic32_i128(pos[2], unit_shift),
        ) {
            Self::I128 { p: [x, y, z], d: 1 }
        } else {
            let min_exp = pos
                .iter()
                .filter(|&&c| c != 0.0 && c.is_finite())
                .map(|c| ((c.to_bits() >> 23) & 255).saturating_sub(1))
                .min()
                .unwrap_or(unit_shift);
            if min_exp >= unit_shift {
                Self::from_big(
                    pos.map(|c| scaled_dyadic32_big(c, unit_shift)),
                    BigInt::one(),
                )
            } else {
                let d = BigInt::one() << ((unit_shift - min_exp) as usize);
                Self::from_big(pos.map(|c| scaled_dyadic32_big(c, min_exp)), d)
            }
        }
    }

    pub(crate) fn to_big_parts(&self) -> ([BigInt; 3], BigInt) {
        match self {
            Self::I128 { p, d } => (p.map(BigInt::from), BigInt::from(*d)),
            Self::Big { p, d } => (p.clone(), d.clone()),
        }
    }

    /// Certified IEEE-754 interval `[lo, hi]` in `unit_shift` dyadic coordinates enclosing `p / d`.
    pub(crate) fn dyadic_interval(&self) -> Option<[Interval64; 3]> {
        match self {
            Self::I128 { p, d } => {
                let d_iv = Interval64::from_i128(*d)?;
                Some([
                    Interval64::from_i128(p[0])?.div_positive(d_iv)?,
                    Interval64::from_i128(p[1])?.div_positive(d_iv)?,
                    Interval64::from_i128(p[2])?.div_positive(d_iv)?,
                ])
            }
            Self::Big { p, d } => {
                let d_iv = Interval64::from_bigint(d)?;
                Some([
                    Interval64::from_bigint(&p[0])?.div_positive(d_iv)?,
                    Interval64::from_bigint(&p[1])?.div_positive(d_iv)?,
                    Interval64::from_bigint(&p[2])?.div_positive(d_iv)?,
                ])
            }
        }
    }

    pub(crate) fn eval_f32(&self, unit_shift: u32) -> Result<[f32; 3], ModelError> {
        match self {
            Self::I128 { p, d } => Ok([
                rounded_shifted_i128(p[0], *d, unit_shift)?,
                rounded_shifted_i128(p[1], *d, unit_shift)?,
                rounded_shifted_i128(p[2], *d, unit_shift)?,
            ]),
            Self::Big { p, d } => Ok([
                rounded_shifted_big(&p[0], d, unit_shift)?,
                rounded_shifted_big(&p[1], d, unit_shift)?,
                rounded_shifted_big(&p[2], d, unit_shift)?,
            ]),
        }
    }

    pub(crate) fn eval_f64(&self, unit_shift: u32) -> [f64; 3] {
        let scale = 2.0_f64.powi(unit_shift as i32 - 149);
        if let Some(iv) = self.dyadic_interval() {
            let out = iv.map(|c| 0.5 * (c.lo + c.hi) * scale);
            if out.iter().all(|v| v.is_finite()) {
                return out;
            }
        }
        // Fallback via exact BigInt bit-shift scaling.
        let (p, d) = self.to_big_parts();
        std::array::from_fn(|k| {
            if p[k].is_zero() {
                return 0.0;
            }
            let p_bits = p[k].bits() as i64;
            let d_bits = d.bits() as i64;
            let shift = (p_bits - d_bits) - 60;
            let (pn, dn) = if shift > 0 {
                (p[k].clone(), &d << (shift as usize))
            } else if shift < 0 {
                (&p[k] << ((-shift) as usize), d.clone())
            } else {
                (p[k].clone(), d.clone())
            };
            let q = (pn.to_f64().unwrap_or(0.0) / dn.to_f64().unwrap_or(1.0))
                * 2.0_f64.powi((shift + unit_shift as i64 - 149) as i32);
            if q.is_finite() { q } else { 0.0 }
        })
    }

    pub(crate) fn cmp_axis(&self, other: &Self, axis: usize) -> Ordering {
        match (self, other) {
            (Self::I128 { p: pa, d: da }, Self::I128 { p: pb, d: db }) => {
                if let (Some(l), Some(r)) = (pa[axis].checked_mul(*db), pb[axis].checked_mul(*da)) {
                    return l.cmp(&r);
                }
                (BigInt::from(pa[axis]) * BigInt::from(*db))
                    .cmp(&(BigInt::from(pb[axis]) * BigInt::from(*da)))
            }
            _ => {
                let (pa, da) = self.to_big_parts();
                let (pb, db) = other.to_big_parts();
                (&pa[axis] * &db).cmp(&(&pb[axis] * &da))
            }
        }
    }
}

impl Ord for ExactHomo {
    fn cmp(&self, other: &Self) -> Ordering {
        self.cmp_axis(other, 0)
            .then_with(|| self.cmp_axis(other, 1))
            .then_with(|| self.cmp_axis(other, 2))
    }
}

impl PartialOrd for ExactHomo {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Conservative outward-rounded IEEE-754 interval `[lo, hi]` for certified fast-path filters.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Interval64 {
    pub(crate) lo: f64,
    pub(crate) hi: f64,
}

impl Interval64 {
    #[inline]
    fn from_i128(v: i128) -> Option<Self> {
        let f = v as f64;
        if !f.is_finite() {
            return None;
        }
        // Any i128 with magnitude <= 2^53 converts exactly to f64; otherwise round outward by 1 ULP.
        if v.unsigned_abs() <= (1u128 << 53) {
            Some(Self { lo: f, hi: f })
        } else {
            Some(Self {
                lo: f.next_down(),
                hi: f.next_up(),
            })
        }
    }

    fn from_bigint(v: &BigInt) -> Option<Self> {
        let f = v.to_f64()?;
        if !f.is_finite() {
            return None;
        }
        if v.bits() <= 53 {
            Some(Self { lo: f, hi: f })
        } else {
            Some(Self {
                lo: f.next_down(),
                hi: f.next_up(),
            })
        }
    }

    #[inline]
    fn add(self, rhs: Self) -> Option<Self> {
        let lo = (self.lo + rhs.lo).next_down();
        let hi = (self.hi + rhs.hi).next_up();
        (lo.is_finite() && hi.is_finite()).then_some(Self { lo, hi })
    }

    #[inline]
    fn sub(self, rhs: Self) -> Option<Self> {
        let lo = (self.lo - rhs.hi).next_down();
        let hi = (self.hi - rhs.lo).next_up();
        (lo.is_finite() && hi.is_finite()).then_some(Self { lo, hi })
    }

    #[inline]
    fn mul(self, rhs: Self) -> Option<Self> {
        let p0 = self.lo * rhs.lo;
        let p1 = self.lo * rhs.hi;
        let p2 = self.hi * rhs.lo;
        let p3 = self.hi * rhs.hi;
        let lo = p0.min(p1).min(p2).min(p3).next_down();
        let hi = p0.max(p1).max(p2).max(p3).next_up();
        (lo.is_finite() && hi.is_finite()).then_some(Self { lo, hi })
    }

    #[inline]
    fn sq(self) -> Option<Self> {
        let a = self.lo * self.lo;
        let b = self.hi * self.hi;
        let lo = if self.lo <= 0.0 && self.hi >= 0.0 {
            0.0
        } else {
            a.min(b).next_down().max(0.0)
        };
        let hi = a.max(b).next_up();
        (lo.is_finite() && hi.is_finite()).then_some(Self { lo, hi })
    }

    #[inline]
    fn div_positive(self, denom: Self) -> Option<Self> {
        if denom.lo <= 0.0 {
            return None;
        }
        let q0 = self.lo / denom.lo;
        let q1 = self.lo / denom.hi;
        let q2 = self.hi / denom.lo;
        let q3 = self.hi / denom.hi;
        let lo = q0.min(q1).min(q2).min(q3).next_down();
        let hi = q0.max(q1).max(q2).max(q3).next_up();
        (lo.is_finite() && hi.is_finite()).then_some(Self { lo, hi })
    }

    #[inline]
    fn certified_sign(self) -> Option<i8> {
        if self.lo > 0.0 {
            Some(1)
        } else if self.hi < 0.0 {
            Some(-1)
        } else {
            None
        }
    }
}

#[derive(Clone, Debug)]
struct VertexEntry {
    spec: ImplicitPoint,
    exact: ExactHomo,
    interval: Option<[Interval64; 3]>,
}

/// Deterministic arena storing all explicit and implicit (`Lpi`/`Tpi`/`CoplanarCross`)
/// vertices of an exact local mesh arrangement, canonically deduplicated by exact
/// mathematical position.
pub struct ImplicitArena {
    unit_shift: u32,
    explicit_positions: Vec<[f32; 3]>,
    entries: Vec<VertexEntry>,
    dedup: BTreeMap<ExactHomo, u32>,
}

impl ImplicitArena {
    /// Construct an arena seeded with all explicit input `f32` positions across operands.
    pub fn new(raw_positions: &[[f32; 3]]) -> Self {
        let unit_shift = common_dyadic_shift32(raw_positions.iter().flatten());
        let mut arena = Self {
            unit_shift,
            explicit_positions: Vec::with_capacity(raw_positions.len()),
            entries: Vec::with_capacity(raw_positions.len()),
            dedup: BTreeMap::new(),
        };
        for &p in raw_positions {
            arena.add_explicit(p);
        }
        arena
    }

    pub fn unit_shift(&self) -> u32 {
        self.unit_shift
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn spec(&self, idx: u32) -> ImplicitPoint {
        self.entries[idx as usize].spec
    }

    pub fn is_explicit(&self, idx: u32) -> bool {
        matches!(self.entries[idx as usize].spec, ImplicitPoint::Explicit(_))
    }

    pub fn explicit_pos(&self, idx: u32) -> Option<[f32; 3]> {
        match self.entries[idx as usize].spec {
            ImplicitPoint::Explicit(slot) => Some(self.explicit_positions[slot as usize]),
            _ => None,
        }
    }

    pub(crate) fn exact_homo(&self, idx: u32) -> &ExactHomo {
        &self.entries[idx as usize].exact
    }

    fn insert_or_get(&mut self, spec: ImplicitPoint, exact: ExactHomo) -> u32 {
        if let Some(&existing) = self.dedup.get(&exact) {
            return existing;
        }
        let id = self.entries.len() as u32;
        let interval = exact.dyadic_interval();
        self.dedup.insert(exact.clone(), id);
        self.entries.push(VertexEntry {
            spec,
            exact,
            interval,
        });
        id
    }

    /// Add (or deduplicate) an explicit finite `f32` vertex position.
    pub fn add_explicit(&mut self, pos: [f32; 3]) -> u32 {
        let exact = ExactHomo::from_f32(pos, self.unit_shift);
        if let Some(&existing) = self.dedup.get(&exact) {
            return existing;
        }
        let slot = self.explicit_positions.len() as u32;
        self.explicit_positions.push(pos);
        self.insert_or_get(ImplicitPoint::Explicit(slot), exact)
    }

    fn exact_plane_of(&self, t: [u32; 3]) -> Option<([BigInt; 3], BigInt)> {
        let (p0, d0) = self.entries[t[0] as usize].exact.to_big_parts();
        let (p1, d1) = self.entries[t[1] as usize].exact.to_big_parts();
        let (p2, d2) = self.entries[t[2] as usize].exact.to_big_parts();
        // Scale vectors u = d0*p1 - d1*p0, v = d0*p2 - d2*p0.
        let u = std::array::from_fn::<BigInt, 3, _>(|k| &d0 * &p1[k] - &d1 * &p0[k]);
        let v = std::array::from_fn::<BigInt, 3, _>(|k| &d0 * &p2[k] - &d2 * &p0[k]);
        let n = [
            &u[1] * &v[2] - &u[2] * &v[1],
            &u[2] * &v[0] - &u[0] * &v[2],
            &u[0] * &v[1] - &u[1] * &v[0],
        ];
        if n[0].is_zero() && n[1].is_zero() && n[2].is_zero() {
            return None;
        }
        // Plane equation in homogeneous dyadic coordinates: (d0 * n) · X = n · p0.
        let nd = n.clone().map(|c| c * &d0);
        let w = &n[0] * &p0[0] + &n[1] * &p0[1] + &n[2] * &p0[2];
        // Reduce common gcd for compactness.
        let mut g = w.abs();
        for c in &nd {
            if !c.is_zero() {
                g = if g.is_zero() {
                    c.abs()
                } else {
                    gcd_bigint(&g, c)
                };
            }
        }
        if !g.is_zero() && !g.is_one() {
            Some((nd.map(|c| c / &g), w / &g))
        } else {
            Some((nd, w))
        }
    }

    /// Add (or deduplicate) the exact line-plane intersection of edge `e` and plane of triangle `t`.
    /// Returns `None` if `t` is degenerate or `e` is parallel to `t`'s plane.
    pub fn add_lpi(&mut self, e: [u32; 2], t: [u32; 3]) -> Option<u32> {
        // Fast i128 path when all 5 vertices are I128 with d == 1 (all explicit inputs!).
        if let (
            ExactHomo::I128 { p: pe0, d: 1 },
            ExactHomo::I128 { p: pe1, d: 1 },
            ExactHomo::I128 { p: pt0, d: 1 },
            ExactHomo::I128 { p: pt1, d: 1 },
            ExactHomo::I128 { p: pt2, d: 1 },
        ) = (
            &self.entries[e[0] as usize].exact,
            &self.entries[e[1] as usize].exact,
            &self.entries[t[0] as usize].exact,
            &self.entries[t[1] as usize].exact,
            &self.entries[t[2] as usize].exact,
        ) && let Some(exact) = lpi_i128(*pe0, *pe1, *pt0, *pt1, *pt2)
        {
            return Some(self.insert_or_get(ImplicitPoint::Lpi { e, t }, exact));
        }

        let (n, w) = self.exact_plane_of(t)?;
        let (p0, d0) = self.entries[e[0] as usize].exact.to_big_parts();
        let (p1, d1) = self.entries[e[1] as usize].exact.to_big_parts();
        // s0 = n·p0 - w*d0, s1 = n·p1 - w*d1.
        // P = (s0 * d1 * p1? Wait: P(λ) = (1-λ)(p0/d0) + λ(p1/d1),
        // n·P = w => (1-λ)(s0/d0) + λ(s1/d1) = 0
        // => λ = (s0 * d1) / (s0 * d1 - s1 * d0)
        // => P = ((s0*d1 - s1*d0 - s0*d1)/d0 * p0 + (s0*d1)/d1 * p1) / (s0*d1 - s1*d0)
        //      = (s0 * p1 - s1 * p0) / (s0 * d1 - s1 * d0)!
        let s0 = &n[0] * &p0[0] + &n[1] * &p0[1] + &n[2] * &p0[2] - &w * &d0;
        let s1 = &n[0] * &p1[0] + &n[1] * &p1[1] + &n[2] * &p1[2] - &w * &d1;
        let denom = &s0 * &d1 - &s1 * &d0;
        if denom.is_zero() {
            return None;
        }
        let p = std::array::from_fn(|k| &s0 * &p1[k] - &s1 * &p0[k]);
        let exact = ExactHomo::from_big(p, denom);
        Some(self.insert_or_get(ImplicitPoint::Lpi { e, t }, exact))
    }

    /// Add (or deduplicate) the exact three-plane intersection of triangles `t0`, `t1`, `t2`.
    /// Returns `None` if any triangle is degenerate or the three planes do not meet at a unique point.
    pub fn add_tpi(&mut self, t0: [u32; 3], t1: [u32; 3], t2: [u32; 3]) -> Option<u32> {
        let (n0, w0) = self.exact_plane_of(t0)?;
        let (n1, w1) = self.exact_plane_of(t1)?;
        let (n2, w2) = self.exact_plane_of(t2)?;
        let n1xn2 = cross_big(&n1, &n2);
        let d = dot_big(&n0, &n1xn2);
        if d.is_zero() {
            return None;
        }
        let n2xn0 = cross_big(&n2, &n0);
        let n0xn1 = cross_big(&n0, &n1);
        let p = std::array::from_fn(|k| &w0 * &n1xn2[k] + &w1 * &n2xn0[k] + &w2 * &n0xn1[k]);
        let exact = ExactHomo::from_big(p, d);
        Some(self.insert_or_get(ImplicitPoint::Tpi { t0, t1, t2 }, exact))
    }

    /// Add (or deduplicate) the exact intersection of two coplanar segments `e0 = [a, b]` and
    /// `e1 = [c, d]` projected onto `axes = [ax, ay]`, lifting the exact line parameter `λ` back
    /// onto `e0` in 3D. Returns `None` if the lines are parallel in `axes`.
    pub fn add_coplanar_cross(
        &mut self,
        e0: [u32; 2],
        e1: [u32; 2],
        axes: [usize; 2],
    ) -> Option<u32> {
        let [ax, ay] = axes;
        let (pa, da) = self.entries[e0[0] as usize].exact.to_big_parts();
        let (pb, db) = self.entries[e0[1] as usize].exact.to_big_parts();
        let (pc, dc) = self.entries[e1[0] as usize].exact.to_big_parts();
        let (pd, dd) = self.entries[e1[1] as usize].exact.to_big_parts();

        // Line e0(t) = A + t*(B - A), Line e1(u) = C + u*(D - C).
        // Multiply by da*db and dc*dd to clear denominators:
        // r = db*pa - da*pb (wait: B - A = (da*pb - db*pa)/(da*db))
        // s = dc*pd - dd*pc (D - C = s / (dc*dd))
        // c - a = (da*pc - dc*pa) / (da*dc)
        // t = ((C - A) × (D - C)) / ((B - A) × (D - C))
        let rx = &da * &pb[ax] - &db * &pa[ax];
        let ry = &da * &pb[ay] - &db * &pa[ay];
        let sx = &dc * &pd[ax] - &dd * &pc[ax];
        let sy = &dc * &pd[ay] - &dd * &pc[ay];
        let rxs = &rx * &sy - &ry * &sx;
        if rxs.is_zero() {
            return None;
        }
        // Let qx = da*pc[ax] - dc*pa[ax], qy = da*pc[ay] - dc*pa[ay].
        // (C - A) × (D - C) = (qx*sy - qy*sx) / (da * dc^2 * dd)
        // (B - A) × (D - C) = rxs / (da * db * dc * dd)
        // => t = ((qx*sy - qy*sx) * db) / (rxs * dc)
        let qx = &da * &pc[ax] - &dc * &pa[ax];
        let qy = &da * &pc[ay] - &dc * &pa[ay];
        let num_t = (&qx * &sy - &qy * &sx) * &db;
        let den_t = &rxs * &dc;
        // P = (1 - t)*(pa/da) + t*(pb/db)
        //   = ((den_t - num_t)*db*pa + num_t*da*pb) / (den_t * da * db)
        let w_a = (&den_t - &num_t) * &db;
        let w_b = &num_t * &da;
        let denom = &den_t * &da * &db;
        let p = std::array::from_fn(|k| &w_a * &pa[k] + &w_b * &pb[k]);
        let exact = ExactHomo::from_big(p, denom);
        Some(self.insert_or_get(ImplicitPoint::CoplanarCross { e0, e1, axes }, exact))
    }

    /// Exact 2D orientation of `(a, b, c)` projected onto `axes = [ax, ay]`.
    pub fn orient2d(&self, a: u32, b: u32, c: u32, axes: [usize; 2]) -> i8 {
        if a == b || b == c || a == c {
            return 0;
        }
        let [ax, ay] = axes;
        let ea = &self.entries[a as usize];
        let eb = &self.entries[b as usize];
        let ec = &self.entries[c as usize];
        if let (
            ImplicitPoint::Explicit(sa),
            ImplicitPoint::Explicit(sb),
            ImplicitPoint::Explicit(sc),
        ) = (ea.spec, eb.spec, ec.spec)
        {
            let pa = self.explicit_positions[sa as usize];
            let pb = self.explicit_positions[sb as usize];
            let pc = self.explicit_positions[sc as usize];
            return mesh_core::orient2d_filtered(
                [pa[ax], pa[ay]],
                [pb[ax], pb[ay]],
                [pc[ax], pc[ay]],
            )
            .expect("arena holds validated finite f32 positions");
        }
        // Tier 1: certified IEEE-754 interval arithmetic filter.
        if let (Some(ia), Some(ib), Some(ic)) = (ea.interval, eb.interval, ec.interval)
            && let Some(det) = (|| {
                let bax = ib[ax].sub(ia[ax])?;
                let bay = ib[ay].sub(ia[ay])?;
                let cax = ic[ax].sub(ia[ax])?;
                let cay = ic[ay].sub(ia[ay])?;
                bax.mul(cay)?.sub(bay.mul(cax)?)
            })()
            && let Some(sign) = det.certified_sign()
        {
            return sign;
        }
        // Tier 2: checked i128 homogeneous determinant.
        if let (
            ExactHomo::I128 { p: pa, d: da },
            ExactHomo::I128 { p: pb, d: db },
            ExactHomo::I128 { p: pc, d: dc },
        ) = (&ea.exact, &eb.exact, &ec.exact)
            && let Some(sign) = (|| -> Option<i8> {
                let bax = da
                    .checked_mul(pb[ax])?
                    .checked_sub(db.checked_mul(pa[ax])?)?;
                let bay = da
                    .checked_mul(pb[ay])?
                    .checked_sub(db.checked_mul(pa[ay])?)?;
                let cax = da
                    .checked_mul(pc[ax])?
                    .checked_sub(dc.checked_mul(pa[ax])?)?;
                let cay = da
                    .checked_mul(pc[ay])?
                    .checked_sub(dc.checked_mul(pa[ay])?)?;
                let det = bax.checked_mul(cay)?.checked_sub(bay.checked_mul(cax)?)?;
                Some(match det.cmp(&0) {
                    Ordering::Less => -1,
                    Ordering::Equal => 0,
                    Ordering::Greater => 1,
                })
            })()
        {
            return sign;
        }
        // Tier 3: exact BigInt homogeneous determinant.
        let (pa, da) = ea.exact.to_big_parts();
        let (pb, db) = eb.exact.to_big_parts();
        let (pc, dc) = ec.exact.to_big_parts();
        let bax = &da * &pb[ax] - &db * &pa[ax];
        let bay = &da * &pb[ay] - &db * &pa[ay];
        let cax = &da * &pc[ax] - &dc * &pa[ax];
        let cay = &da * &pc[ay] - &dc * &pa[ay];
        let det = bax * cay - bay * cax;
        if det.is_positive() {
            1
        } else if det.is_negative() {
            -1
        } else {
            0
        }
    }

    /// Exact 3D orientation of `(a, b, c, d)` matching Shewchuk's `orient3d(a, b, c, d)` convention.
    pub fn orient3d(&self, a: u32, b: u32, c: u32, d: u32) -> i8 {
        if a == b || a == c || a == d || b == c || b == d || c == d {
            return 0;
        }
        let ea = &self.entries[a as usize];
        let eb = &self.entries[b as usize];
        let ec = &self.entries[c as usize];
        let ed = &self.entries[d as usize];
        if let (
            ImplicitPoint::Explicit(sa),
            ImplicitPoint::Explicit(sb),
            ImplicitPoint::Explicit(sc),
            ImplicitPoint::Explicit(sd),
        ) = (ea.spec, eb.spec, ec.spec, ed.spec)
        {
            return mesh_core::orient3d_filtered(
                self.explicit_positions[sa as usize],
                self.explicit_positions[sb as usize],
                self.explicit_positions[sc as usize],
                self.explicit_positions[sd as usize],
            )
            .expect("arena holds validated finite f32 positions");
        }
        // Tier 1: certified interval filter.
        if let (Some(ia), Some(ib), Some(ic), Some(id)) =
            (ea.interval, eb.interval, ec.interval, ed.interval)
            && let Some(det) = (|| {
                let adx = ia[0].sub(id[0])?;
                let ady = ia[1].sub(id[1])?;
                let adz = ia[2].sub(id[2])?;
                let bdx = ib[0].sub(id[0])?;
                let bdy = ib[1].sub(id[1])?;
                let bdz = ib[2].sub(id[2])?;
                let cdx = ic[0].sub(id[0])?;
                let cdy = ic[1].sub(id[1])?;
                let cdz = ic[2].sub(id[2])?;
                let m0 = bdx.mul(cdy)?.sub(cdx.mul(bdy)?)?;
                let m1 = cdx.mul(ady)?.sub(adx.mul(cdy)?)?;
                let m2 = adx.mul(bdy)?.sub(bdx.mul(ady)?)?;
                adz.mul(m0)?.add(bdz.mul(m1)?)?.add(cdz.mul(m2)?)
            })()
            && let Some(sign) = det.certified_sign()
        {
            return sign;
        }
        // Tier 2: exact BigInt homogeneous determinant.
        let (pa, da) = ea.exact.to_big_parts();
        let (pb, db) = eb.exact.to_big_parts();
        let (pc, dc) = ec.exact.to_big_parts();
        let (pd, dd) = ed.exact.to_big_parts();
        let ad = std::array::from_fn::<BigInt, 3, _>(|k| &dd * &pa[k] - &da * &pd[k]);
        let bd = std::array::from_fn::<BigInt, 3, _>(|k| &dd * &pb[k] - &db * &pd[k]);
        let cd = std::array::from_fn::<BigInt, 3, _>(|k| &dd * &pc[k] - &dc * &pd[k]);
        let det = &ad[2] * (&bd[0] * &cd[1] - &cd[0] * &bd[1])
            + &bd[2] * (&cd[0] * &ad[1] - &ad[0] * &cd[1])
            + &cd[2] * (&ad[0] * &bd[1] - &bd[0] * &ad[1]);
        if det.is_positive() {
            1
        } else if det.is_negative() {
            -1
        } else {
            0
        }
    }

    /// Exact 2D incircle sign of `(a, b, c, d)` projected onto `axes = [ax, ay]`.
    pub fn incircle(&self, a: u32, b: u32, c: u32, d: u32, axes: [usize; 2]) -> i8 {
        if a == b || a == c || a == d || b == c || b == d || c == d {
            return 0;
        }
        let [ax, ay] = axes;
        let ea = &self.entries[a as usize];
        let eb = &self.entries[b as usize];
        let ec = &self.entries[c as usize];
        let ed = &self.entries[d as usize];
        if let (
            ImplicitPoint::Explicit(sa),
            ImplicitPoint::Explicit(sb),
            ImplicitPoint::Explicit(sc),
            ImplicitPoint::Explicit(sd),
        ) = (ea.spec, eb.spec, ec.spec, ed.spec)
        {
            let pa = self.explicit_positions[sa as usize];
            let pb = self.explicit_positions[sb as usize];
            let pc = self.explicit_positions[sc as usize];
            let pd = self.explicit_positions[sd as usize];
            return mesh_core::incircle_filtered(
                [pa[ax], pa[ay]],
                [pb[ax], pb[ay]],
                [pc[ax], pc[ay]],
                [pd[ax], pd[ay]],
            )
            .expect("arena holds validated finite f32 positions");
        }
        // Tier 1: certified interval filter.
        if let (Some(ia), Some(ib), Some(ic), Some(id)) =
            (ea.interval, eb.interval, ec.interval, ed.interval)
            && let Some(det) = (|| {
                let adx = ia[ax].sub(id[ax])?;
                let ady = ia[ay].sub(id[ay])?;
                let bdx = ib[ax].sub(id[ax])?;
                let bdy = ib[ay].sub(id[ay])?;
                let cdx = ic[ax].sub(id[ax])?;
                let cdy = ic[ay].sub(id[ay])?;
                let alift = adx.sq()?.add(ady.sq()?)?;
                let blift = bdx.sq()?.add(bdy.sq()?)?;
                let clift = cdx.sq()?.add(cdy.sq()?)?;
                let m0 = bdx.mul(cdy)?.sub(cdx.mul(bdy)?)?;
                let m1 = cdx.mul(ady)?.sub(adx.mul(cdy)?)?;
                let m2 = adx.mul(bdy)?.sub(bdx.mul(ady)?)?;
                alift.mul(m0)?.add(blift.mul(m1)?)?.add(clift.mul(m2)?)
            })()
            && let Some(sign) = det.certified_sign()
        {
            return sign;
        }
        // Tier 2: exact homogeneous BigInt incircle determinant.
        // Multiply rows by positive factors (da*dd)^2, (db*dd)^2, (dc*dd)^2:
        // Row a: [adx * da*dd, ady * da*dd, adx^2 + ady^2] where adx = dd*pa[ax] - da*pd[ax].
        let (pa, da) = ea.exact.to_big_parts();
        let (pb, db) = eb.exact.to_big_parts();
        let (pc, dc) = ec.exact.to_big_parts();
        let (pd, dd) = ed.exact.to_big_parts();

        let adx = &dd * &pa[ax] - &da * &pd[ax];
        let ady = &dd * &pa[ay] - &da * &pd[ay];
        let bdx = &dd * &pb[ax] - &db * &pd[ax];
        let bdy = &dd * &pb[ay] - &db * &pd[ay];
        let cdx = &dd * &pc[ax] - &dc * &pd[ax];
        let cdy = &dd * &pc[ay] - &dc * &pd[ay];

        let alift = &adx * &adx + &ady * &ady;
        let blift = &bdx * &bdx + &bdy * &bdy;
        let clift = &cdx * &cdx + &cdy * &cdy;

        // Scaling row i by (di*dd)^2 divides column 0,1 by (di*dd) => multiply column 0,1 by (di*dd):
        // Since dd > 0 is common to all 3 rows, factor out dd^2:
        let ax_s = &adx * &da;
        let ay_s = &ady * &da;
        let bx_s = &bdx * &db;
        let by_s = &bdy * &db;
        let cx_s = &cdx * &dc;
        let cy_s = &cdy * &dc;

        let det = &alift * (&bx_s * &cy_s - &cx_s * &by_s)
            + &blift * (&cx_s * &ay_s - &ax_s * &cy_s)
            + &clift * (&ax_s * &by_s - &bx_s * &ay_s);
        if det.is_positive() {
            1
        } else if det.is_negative() {
            -1
        } else {
            0
        }
    }

    /// Exact lexicographic `(x, y, z)` comparison between two vertices.
    pub fn point_cmp(&self, a: u32, b: u32) -> Ordering {
        if a == b {
            return Ordering::Equal;
        }
        for axis in 0..3 {
            let ord = self.point_cmp_axis(a, b, axis);
            if ord != Ordering::Equal {
                return ord;
            }
        }
        Ordering::Equal
    }

    /// Exact comparison along a single coordinate `axis`.
    pub fn point_cmp_axis(&self, a: u32, b: u32, axis: usize) -> Ordering {
        if a == b {
            return Ordering::Equal;
        }
        let ea = &self.entries[a as usize];
        let eb = &self.entries[b as usize];
        if let (Some(ia), Some(ib)) = (ea.interval, eb.interval) {
            if ia[axis].hi < ib[axis].lo {
                return Ordering::Less;
            }
            if ia[axis].lo > ib[axis].hi {
                return Ordering::Greater;
            }
        }
        ea.exact.cmp_axis(&eb.exact, axis)
    }

    /// Exact nearest-to-even `f32` coordinates for vertex `idx`.
    pub fn eval_f32(&self, idx: u32) -> Result<[f32; 3], ModelError> {
        if let Some(p) = self.explicit_pos(idx) {
            return Ok(p);
        }
        self.entries[idx as usize].exact.eval_f32(self.unit_shift)
    }

    /// Approximate `f64` world coordinates for vertex `idx`.
    pub fn eval_f64(&self, idx: u32) -> [f64; 3] {
        if let Some(p) = self.explicit_pos(idx) {
            return p.map(f64::from);
        }
        self.entries[idx as usize].exact.eval_f64(self.unit_shift)
    }

    /// Exact rational barycenter `(p0 + p1 + p2) / 3` of triangle `tri` in `unit_shift` dyadic units.
    pub(crate) fn exact_barycenter(&self, tri: [u32; 3]) -> ExactHomo {
        let (p0, d0) = self.entries[tri[0] as usize].exact.to_big_parts();
        let (p1, d1) = self.entries[tri[1] as usize].exact.to_big_parts();
        let (p2, d2) = self.entries[tri[2] as usize].exact.to_big_parts();
        let w0 = &d1 * &d2;
        let w1 = &d0 * &d2;
        let w2 = &d0 * &d1;
        let denom = BigInt::from(3) * &d0 * &d1 * &d2;
        let p = std::array::from_fn(|k| &w0 * &p0[k] + &w1 * &p1[k] + &w2 * &p2[k]);
        ExactHomo::from_big(p, denom)
    }
}

fn lpi_i128(
    pe0: [i128; 3],
    pe1: [i128; 3],
    pt0: [i128; 3],
    pt1: [i128; 3],
    pt2: [i128; 3],
) -> Option<ExactHomo> {
    let u0 = pt1[0].checked_sub(pt0[0])?;
    let u1 = pt1[1].checked_sub(pt0[1])?;
    let u2 = pt1[2].checked_sub(pt0[2])?;
    let v0 = pt2[0].checked_sub(pt0[0])?;
    let v1 = pt2[1].checked_sub(pt0[1])?;
    let v2 = pt2[2].checked_sub(pt0[2])?;

    let nx = u1.checked_mul(v2)?.checked_sub(u2.checked_mul(v1)?)?;
    let ny = u2.checked_mul(v0)?.checked_sub(u0.checked_mul(v2)?)?;
    let nz = u0.checked_mul(v1)?.checked_sub(u1.checked_mul(v0)?)?;
    if nx == 0 && ny == 0 && nz == 0 {
        return None;
    }

    let s0 = nx
        .checked_mul(pe0[0].checked_sub(pt0[0])?)?
        .checked_add(ny.checked_mul(pe0[1].checked_sub(pt0[1])?)?)?
        .checked_add(nz.checked_mul(pe0[2].checked_sub(pt0[2])?)?)?;
    let s1 = nx
        .checked_mul(pe1[0].checked_sub(pt0[0])?)?
        .checked_add(ny.checked_mul(pe1[1].checked_sub(pt0[1])?)?)?
        .checked_add(nz.checked_mul(pe1[2].checked_sub(pt0[2])?)?)?;
    let d = s0.checked_sub(s1)?;
    if d == 0 {
        return None;
    }
    let px = s0
        .checked_mul(pe1[0])?
        .checked_sub(s1.checked_mul(pe0[0])?)?;
    let py = s0
        .checked_mul(pe1[1])?
        .checked_sub(s1.checked_mul(pe0[1])?)?;
    let pz = s0
        .checked_mul(pe1[2])?
        .checked_sub(s1.checked_mul(pe0[2])?)?;
    Some(ExactHomo::from_i128([px, py, pz], d))
}

fn cross_big(a: &[BigInt; 3], b: &[BigInt; 3]) -> [BigInt; 3] {
    [
        &a[1] * &b[2] - &a[2] * &b[1],
        &a[2] * &b[0] - &a[0] * &b[2],
        &a[0] * &b[1] - &a[1] * &b[0],
    ]
}

fn dot_big(a: &[BigInt; 3], b: &[BigInt; 3]) -> BigInt {
    &a[0] * &b[0] + &a[1] * &b[1] + &a[2] * &b[2]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lpi_tpi_and_coplanar_cross_deduplicate_and_satisfy_predicates() {
        let mut arena = ImplicitArena::new(&[
            [0.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [0.0, 2.0, 0.0],
            [0.5, 0.5, -1.0],
            [0.5, 0.5, 1.0],
            [1.0, 0.0, -1.0],
            [1.0, 2.0, -1.0],
            [1.0, 0.0, 1.0],
            [0.0, 1.0, -1.0],
            [2.0, 1.0, -1.0],
            [0.0, 1.0, 1.0],
        ]);
        // LPI of vertical segment (3,4) with XY triangle (0,1,2) -> (0.5, 0.5, 0).
        let p_lpi = arena.add_lpi([3, 4], [0, 1, 2]).unwrap();
        assert_eq!(arena.eval_f32(p_lpi).unwrap(), [0.5, 0.5, 0.0]);
        assert_eq!(arena.orient3d(0, 1, 2, p_lpi), 0);

        // Adding the exact same point via explicit f32 deduplicates to the exact same ID!
        let p_exp = arena.add_explicit([0.5, 0.5, 0.0]);
        assert_eq!(p_lpi, p_exp);

        // TPI of XY plane (0,1,2), X=1 plane (5,6,7), Y=1 plane (8,9,10) -> (1, 1, 0).
        let p_tpi = arena.add_tpi([0, 1, 2], [5, 6, 7], [8, 9, 10]).unwrap();
        assert_eq!(arena.eval_f32(p_tpi).unwrap(), [1.0, 1.0, 0.0]);
        assert_eq!(arena.orient3d(0, 1, 2, p_tpi), 0);
        assert_eq!(arena.orient3d(5, 6, 7, p_tpi), 0);
        assert_eq!(arena.orient3d(8, 9, 10, p_tpi), 0);

        // Coplanar diagonal cross of [(0,0,0),(2,2,0)] and [(2,0,0),(0,2,0)] -> (1, 1, 0) == p_tpi!
        let v_22 = arena.add_explicit([2.0, 2.0, 0.0]);
        let p_cross = arena.add_coplanar_cross([0, v_22], [1, 2], [0, 1]).unwrap();
        assert_eq!(p_cross, p_tpi);
    }

    #[test]
    fn indirect_orient2d_and_incircle_resolve_irrational_like_thirds() {
        // Plane x + y + z = 1 intersected with edges of unit cube gives exact (1/3, 1/3, 1/3).
        let mut arena = ImplicitArena::new(&[
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.0, 0.0, 0.0],
            [1.0, 1.0, 1.0],
        ]);
        let third = arena.add_lpi([3, 4], [0, 1, 2]).unwrap();
        assert_eq!(arena.orient3d(0, 1, 2, third), 0);
        // Check 2D orientation against (0,0)-(1,1) in XY: (1/3, 1/3) is exactly collinear!
        assert_eq!(arena.orient2d(3, 4, third, [0, 1]), 0);
        // Check incircle: (1/3, 1/3) is strictly inside circumcircle of (0,0),(1,0),(0,1).
        assert_eq!(arena.incircle(3, 0, 1, third, [0, 1]), 1);
    }
}
