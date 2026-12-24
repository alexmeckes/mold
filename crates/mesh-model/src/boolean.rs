//! Exact rational BSP for bounded, orientation-certified solids. Clipping/connectivity
//! are host work; final rounded constants are GPU construction recipes.
use super::*;
use num_bigint::BigInt;
use num_rational::BigRational as R;
use num_traits::{One, Signed, ToPrimitive, Zero};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;
mod arrangement;
mod attributed;
mod cdt2d;
mod classify;
mod implicit;
mod repolygonize;
pub mod seam_fillet;
mod snap_round;

pub use arrangement::MAX_ARRANGEMENT_TRIANGLES;
pub use classify::{ArrangementBooleanKind, BooleanMode, generalized_winding_number};
pub use implicit::{ImplicitArena, ImplicitPoint};
pub use repolygonize::{
    ArrangementOptions, ArrangementReport, boolean_arrangement, boolean_arrangement_nary,
    boolean_solid_arrangement,
};
pub use seam_fillet::{SeamFilletOptions, SeamFilletReport, boolean_with_seam_fillet};
pub const MAX_INPUT_TRIANGLES: usize = 256;
pub const MAX_SOURCE_TRIANGLES: usize = 4096;
pub const MAX_OUTPUT_POLYGONS: usize = 8192;
pub const MAX_WORK: usize = 1_000_000;
pub const MAX_SOLID_WORK: usize = 8_000_000;
const MAX_INTERMEDIATE_FRAGMENTS: usize = 16384;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BooleanKind {
    Union,
    Difference,
    Intersection,
}
pub(crate) struct BooleanOutput {
    pub roles: BTreeMap<String, Vec<FaceId>>,
    pub edge_roles: BTreeMap<String, Vec<[VertexId; 2]>>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Origin {
    Source(FaceId),
    Operand(FaceId),
}
/// Legacy rational vertex used exclusively at the `attributed::Charts` boundary.
#[derive(Clone)]
struct V {
    p: [R; 3],
    #[allow(dead_code)]
    uv: [R; 2],
}
/// Legacy rational polygon used exclusively at the `attributed::Charts` boundary.
#[derive(Clone)]
struct Polygon {
    v: Vec<V>,
    origin: Origin,
}
impl Polygon {
    #[allow(dead_code)]
    fn new(
        v: Vec<V>,
        _plane: Plane,
        origin: Origin,
        _material: u32,
        _shading: FaceShading,
    ) -> Self {
        Self { v, origin }
    }
}
/// Canonical reduced exact 3D position in `unit_shift_p` dyadic units.
/// Invariants:
/// - `d > 0`
/// - `gcd(d, |p[0]|, |p[1]|, |p[2]|) == 1`
/// - `Big` is used iff at least one of `p[0..3]` or `d` does not fit in `i128`.
///
/// Therefore derived `Eq` and `Hash` are exact mathematical equality with zero multiplications.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum ExactPoint {
    I128 { p: [i128; 3], d: i128 },
    Big { p: [BigInt; 3], d: BigInt },
}
/// Homogeneous exact vertex coordinates in `(unit_shift_p, unit_shift_uv)` dyadic units.
/// Invariant: `d > 0`, reduced by common trailing zeros and `gcd(d, p[0..3], uv[0..2])`.
#[derive(Clone)]
enum ExactCoord {
    I128 {
        p: [i128; 3],
        uv: [i128; 2],
        d: i128,
    },
    Big {
        p: [BigInt; 3],
        uv: [BigInt; 2],
        d: BigInt,
    },
}
#[derive(Clone)]
struct FastV {
    coord: ExactCoord,
    approx_f64: Option<[f64; 3]>,
    exact_f64: bool,
}
#[derive(Clone)]
enum SignedNumer {
    I128(i128),
    Big(BigInt),
}
impl SignedNumer {
    fn is_zero(&self) -> bool {
        match self {
            Self::I128(v) => *v == 0,
            Self::Big(v) => v.is_zero(),
        }
    }
    fn sign_type(&self) -> u8 {
        match self {
            Self::I128(v) => {
                if *v > 0 {
                    1
                } else if *v < 0 {
                    2
                } else {
                    0
                }
            }
            Self::Big(v) => {
                if v.is_positive() {
                    1
                } else if v.is_negative() {
                    2
                } else {
                    0
                }
            }
        }
    }
    fn to_bigint(&self) -> BigInt {
        match self {
            Self::I128(v) => BigInt::from(*v),
            Self::Big(v) => v.clone(),
        }
    }
}
#[derive(Clone)]
struct Plane {
    n: [BigInt; 3],
    w: BigInt,
    i128_plane: Option<([i128; 3], i128)>,
    n_f64: [f64; 3],
    w_f64: f64,
    approx_ok: bool,
}
#[derive(Clone, Copy, Debug)]
struct Bounds64 {
    lo: [f64; 3],
    hi: [f64; 3],
}
#[derive(Clone)]
struct FastPolygon {
    v: Vec<FastV>,
    plane: Plane,
    bounds: Option<Bounds64>,
    origin: Origin,
    material: u32,
    shading: FaceShading,
    coplanar_hit: bool,
}
#[derive(Default)]
struct Node {
    plane: Option<Plane>,
    depth: usize,
    polygons: Vec<FastPolygon>,
    front: Option<Box<Node>>,
    back: Option<Box<Node>>,
}
struct ComponentBsp {
    bounds: Option<Bounds64>,
    root: Node,
}
struct SolidBsp {
    bounds: Option<Bounds64>,
    inverted: bool,
    components: Vec<ComponentBsp>,
}
struct Cluster {
    bounds: Option<Bounds64>,
    polygons: Vec<FastPolygon>,
}
struct Budget {
    limit: usize,
    depth_limit: usize,
    work: usize,
    fragments: usize,
}
type WorkerResult<T> = (Result<T, ModelError>, usize, usize);
impl Budget {
    fn tick(&mut self) -> Result<(), ModelError> {
        self.work += 1;
        if self.work > self.limit {
            return Err(unsupported("Boolean exact clipping work budget exceeded"));
        }
        Ok(())
    }
    fn fork(&self) -> Self {
        Self {
            limit: self.limit,
            depth_limit: self.depth_limit,
            work: self.work,
            fragments: self.fragments,
        }
    }
    fn merge_worker<T>(
        &mut self,
        (res, d_work, d_frags): WorkerResult<T>,
    ) -> Result<T, ModelError> {
        self.work = self.work.saturating_add(d_work);
        self.fragments = self.fragments.saturating_add(d_frags);
        let val = res?;
        if self.work > self.limit {
            return Err(unsupported("Boolean exact clipping work budget exceeded"));
        }
        if self.fragments > MAX_INTERMEDIATE_FRAGMENTS {
            return Err(unsupported("Boolean exceeds 16384 intermediate fragments"));
        }
        Ok(val)
    }
}
fn max_workers() -> usize {
    static WORKERS: OnceLock<usize> = OnceLock::new();
    *WORKERS.get_or_init(|| {
        std::thread::available_parallelism()
            .map(|n| n.get().min(8))
            .unwrap_or(1)
    })
}
fn common_dyadic_shift32<'a>(values: impl Iterator<Item = &'a f32>) -> u32 {
    values
        .filter(|&&value| value != 0. && value.is_finite())
        .map(|value| ((value.to_bits() >> 23) & 255).saturating_sub(1))
        .min()
        .unwrap_or(0)
}
fn scaled_dyadic32_i128(value: f32, unit_shift: u32) -> Option<i128> {
    if value == 0. {
        return Some(0);
    }
    let bits = value.to_bits();
    let exponent = (bits >> 23) & 255;
    let eff_exp = exponent.saturating_sub(1);
    let shift = eff_exp.checked_sub(unit_shift)?;
    if shift > 103 {
        return None;
    }
    let fraction = bits & 0x7fffff;
    let mantissa = if exponent == 0 {
        fraction
    } else {
        fraction | 0x800000
    };
    let integer = (mantissa as i128) << shift;
    Some(if bits >> 31 != 0 { -integer } else { integer })
}
fn try_scaled_dyadic32_big(value: f32, unit_shift: u32) -> Option<BigInt> {
    if value == 0. {
        return Some(BigInt::zero());
    }
    if !value.is_finite() {
        return None;
    }
    let bits = value.to_bits();
    let exponent = (bits >> 23) & 255;
    let eff_exp = exponent.saturating_sub(1);
    let shift = eff_exp.checked_sub(unit_shift)?;
    let fraction = bits & 0x7fffff;
    let mantissa = if exponent == 0 {
        fraction
    } else {
        fraction | 0x800000
    };
    let integer = BigInt::from(mantissa) << (shift as usize);
    Some(if bits >> 31 != 0 { -integer } else { integer })
}
fn scaled_dyadic32_big(value: f32, unit_shift: u32) -> BigInt {
    try_scaled_dyadic32_big(value, unit_shift).expect("value exponent >= unit_shift")
}
pub(crate) fn integer(v: f32) -> BigInt {
    let b = v.to_bits();
    let e = (b >> 23) & 255;
    let m = b & 0x7fffff;
    let n = if e == 0 {
        BigInt::from(m)
    } else {
        BigInt::from(m | 0x800000) << ((e - 1) as usize)
    };
    if b >> 31 != 0 { -n } else { n }
}
fn rational(v: f32) -> R {
    R::from_integer(integer(v))
}
fn scaled_i128(n: i128) -> (f64, i64) {
    if n == 0 {
        return (0.0, 0);
    }
    let mag = n.unsigned_abs();
    let bits = 128 - mag.leading_zeros();
    let shift = bits.saturating_sub(53);
    // Rust i128 arithmetic right shift matches BigInt floor right shift exactly.
    let top = (n >> shift) as i64 as f64;
    (top, shift as i64)
}
/// Zero-allocation extraction of top 53+ bits of `n` matching `(n >> shift).to_i64()`
/// with exact negative arithmetic floor-shift semantics.
fn scaled_bigint(n: &BigInt) -> (f64, i64) {
    if n.is_zero() {
        return (0.0, 0);
    }
    let bits = n.bits();
    let shift = bits.saturating_sub(53);
    let neg = n.is_negative();
    let word_shift = (shift / 64) as usize;
    let bit_shift = (shift % 64) as u32;
    let mut digits = n.iter_u64_digits();
    let len = digits.len();
    let mut has_lower = false;
    if neg && shift > 0 {
        for _ in 0..word_shift {
            if digits.next().unwrap_or(0) != 0 {
                has_lower = true;
            }
        }
    } else if word_shift > 0 {
        digits.nth(word_shift - 1);
    }
    let lo = digits.next().unwrap_or(0);
    let hi = if bit_shift > 0 && word_shift + 1 < len {
        digits.next().unwrap_or(0)
    } else {
        0
    };
    if neg && bit_shift > 0 && (lo & ((1u64 << bit_shift) - 1)) != 0 {
        has_lower = true;
    }
    let mag_top = if bit_shift == 0 {
        lo
    } else {
        (lo >> bit_shift) | (hi << (64 - bit_shift))
    };
    let top_i64 = if neg {
        let adj = mag_top + u64::from(has_lower);
        -(adj as i64)
    } else {
        mag_top as i64
    };
    (top_i64 as f64, shift as i64)
}
fn rounded_from_scaled(
    a: f64,
    ea: i64,
    b: f64,
    eb: i64,
    unit_shift: u32,
) -> Result<f32, ModelError> {
    if a == 0.0 {
        return Ok(0.0);
    }
    let exp = (ea - eb + i64::from(unit_shift) - 149).clamp(-2000, 2000) as i32;
    let p = ((a / b) * 2f64.powi(exp)) as f32;
    if !p.is_finite() {
        return Err(unsupported(
            "Boolean rational output is outside finite f32 coordinates",
        ));
    }
    Ok(if p == 0. { 0. } else { p })
}
fn rounded(v: &R) -> Result<f32, ModelError> {
    let (a, ea) = scaled_bigint(v.numer());
    let (b, eb) = scaled_bigint(v.denom());
    rounded_from_scaled(a, ea, b, eb, 0)
}
fn rounded_shifted_i128(n: i128, d: i128, unit_shift: u32) -> Result<f32, ModelError> {
    if n == 0 {
        return Ok(0.0);
    }
    let (a, ea) = scaled_i128(n);
    let (b, eb) = scaled_i128(d);
    rounded_from_scaled(a, ea, b, eb, unit_shift)
}
fn rounded_shifted_big(n: &BigInt, d: &BigInt, unit_shift: u32) -> Result<f32, ModelError> {
    if n.is_zero() {
        return Ok(0.0);
    }
    let (a, ea) = scaled_bigint(n);
    let (b, eb) = scaled_bigint(d);
    rounded_from_scaled(a, ea, b, eb, unit_shift)
}
fn gcd_u64(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    a
}
fn gcd_u128(mut a: u128, mut b: u128) -> u128 {
    if a == 0 {
        return b;
    }
    if b == 0 {
        return a;
    }
    let shift = (a | b).trailing_zeros();
    a >>= a.trailing_zeros();
    loop {
        b >>= b.trailing_zeros();
        if a > b {
            std::mem::swap(&mut a, &mut b);
        }
        if b <= u64::MAX as u128 {
            return (gcd_u64(a as u64, b as u64) as u128) << shift;
        }
        b -= a;
        if b == 0 {
            return a << shift;
        }
    }
}
fn gcd_bigint(a: &BigInt, b: &BigInt) -> BigInt {
    if a.is_zero() {
        return b.abs();
    }
    if b.is_zero() {
        return a.abs();
    }
    let x = a.abs();
    let y = b.abs();
    if let (Some(xu), Some(yu)) = (x.to_u128(), y.to_u128()) {
        return BigInt::from(gcd_u128(xu, yu));
    }
    let r = R::new(x, y.clone());
    if r.denom() == &y {
        BigInt::one()
    } else {
        y / r.denom()
    }
}
fn bigint_ratio_approx_f64(n: &BigInt, d: &BigInt) -> Option<f64> {
    if n.is_zero() {
        return Some(0.0);
    }
    if d.is_one() {
        let f = n.to_f64()?;
        return f.is_finite().then_some(f);
    }
    if n.bits() <= 1000 && d.bits() <= 1000 {
        let nf = n.to_f64()?;
        let df = d.to_f64()?;
        let q = nf / df;
        return (q.is_finite() && (q == 0.0 || q.is_normal())).then_some(q);
    }
    let (a, ea) = scaled_bigint(n);
    let (b, eb) = scaled_bigint(d);
    let exp = ea - eb;
    if (-900..=900).contains(&exp) {
        let q = (a / b) * 2f64.powi(exp as i32);
        if q.is_finite() && (q == 0.0 || q.is_normal()) {
            return Some(q);
        }
    }
    None
}
#[cfg(test)]
fn rational_approx_f64(r: &R) -> Option<f64> {
    bigint_ratio_approx_f64(r.numer(), r.denom())
}
impl ExactPoint {
    fn from_i128(mut p: [i128; 3], mut d: i128) -> Self {
        debug_assert!(d != 0);
        if d < 0 {
            if let (Some(dn), Some(p0), Some(p1), Some(p2)) = (
                d.checked_neg(),
                p[0].checked_neg(),
                p[1].checked_neg(),
                p[2].checked_neg(),
            ) {
                d = dn;
                p = [p0, p1, p2];
            } else {
                return Self::from_big(p.map(BigInt::from), BigInt::from(d));
            }
        }
        let all_or = (d as u128) | (p[0] as u128) | (p[1] as u128) | (p[2] as u128);
        let tz = all_or.trailing_zeros();
        if tz > 0 {
            d >>= tz;
            p[0] >>= tz;
            p[1] >>= tz;
            p[2] >>= tz;
        }
        if d > 1 {
            let mut g = d as u128;
            for &val in &p {
                if g == 1 {
                    break;
                }
                let a = val.unsigned_abs();
                if a != 0 {
                    g = gcd_u128(g, a);
                }
            }
            if g > 1 {
                let gi = g as i128;
                d /= gi;
                p[0] /= gi;
                p[1] /= gi;
                p[2] /= gi;
            }
        }
        Self::I128 { p, d }
    }
    fn from_big(mut p: [BigInt; 3], mut d: BigInt) -> Self {
        debug_assert!(!d.is_zero());
        if d.is_negative() {
            d = -d;
            for c in &mut p {
                *c = -std::mem::take(c);
            }
        }
        let mut min_tz = d.trailing_zeros().unwrap_or(0);
        if min_tz > 0 {
            for c in &p {
                if let Some(tz) = c.trailing_zeros() {
                    min_tz = min_tz.min(tz);
                    if min_tz == 0 {
                        break;
                    }
                }
            }
            if min_tz > 0 {
                let shift = min_tz as usize;
                d >>= shift;
                for c in &mut p {
                    *c >>= shift;
                }
            }
        }
        if !d.is_one() {
            let mut g = d.clone();
            for c in &p {
                if g.is_one() {
                    break;
                }
                if !c.is_zero() {
                    g = gcd_bigint(&g, c);
                }
            }
            if !g.is_one() {
                d /= &g;
                for c in &mut p {
                    *c /= &g;
                }
            }
        }
        if let (Some(di), Some(p0), Some(p1), Some(p2)) =
            (d.to_i128(), p[0].to_i128(), p[1].to_i128(), p[2].to_i128())
        {
            Self::I128 {
                p: [p0, p1, p2],
                d: di,
            }
        } else {
            Self::Big { p, d }
        }
    }
    fn from_f32(pos: [f32; 3], unit_shift_p: u32) -> Self {
        if let (Some(x), Some(y), Some(z)) = (
            scaled_dyadic32_i128(pos[0], unit_shift_p),
            scaled_dyadic32_i128(pos[1], unit_shift_p),
            scaled_dyadic32_i128(pos[2], unit_shift_p),
        ) {
            Self::I128 { p: [x, y, z], d: 1 }
        } else {
            Self::Big {
                p: pos.map(|v| scaled_dyadic32_big(v, unit_shift_p)),
                d: BigInt::one(),
            }
        }
    }
    fn approx_f64(&self) -> (Option<[f64; 3]>, bool) {
        match self {
            Self::I128 { p, d } => {
                if *d == 1 {
                    let f = [p[0] as f64, p[1] as f64, p[2] as f64];
                    let exact = p.iter().all(|&x| {
                        if x == 0 {
                            true
                        } else {
                            let m = x.unsigned_abs();
                            (128 - m.leading_zeros() - m.trailing_zeros()) <= 53
                        }
                    });
                    (Some(f), exact)
                } else {
                    let df = *d as f64;
                    let mut out = [0.0f64; 3];
                    for k in 0..3 {
                        if p[k] != 0 {
                            let q = (p[k] as f64) / df;
                            if !(q.is_finite() && q.is_normal()) {
                                return (None, false);
                            }
                            out[k] = q;
                        }
                    }
                    (Some(out), false)
                }
            }
            Self::Big { p, d } => {
                if d.is_one() {
                    let mut out = [0.0f64; 3];
                    for k in 0..3 {
                        let Some(f) = p[k].to_f64() else {
                            return (None, false);
                        };
                        if !f.is_finite() {
                            return (None, false);
                        }
                        out[k] = f;
                    }
                    let exact = p.iter().all(|x| {
                        x.is_zero()
                            || x.bits().saturating_sub(x.trailing_zeros().unwrap_or(0)) <= 53
                    });
                    (Some(out), exact)
                } else {
                    let mut out = [0.0f64; 3];
                    for k in 0..3 {
                        let Some(q) = bigint_ratio_approx_f64(&p[k], d) else {
                            return (None, false);
                        };
                        out[k] = q;
                    }
                    (Some(out), false)
                }
            }
        }
    }
    fn rounded(&self, unit_shift_p: u32) -> Result<[f32; 3], ModelError> {
        match self {
            Self::I128 { p, d } => Ok([
                rounded_shifted_i128(p[0], *d, unit_shift_p)?,
                rounded_shifted_i128(p[1], *d, unit_shift_p)?,
                rounded_shifted_i128(p[2], *d, unit_shift_p)?,
            ]),
            Self::Big { p, d } => Ok([
                rounded_shifted_big(&p[0], d, unit_shift_p)?,
                rounded_shifted_big(&p[1], d, unit_shift_p)?,
                rounded_shifted_big(&p[2], d, unit_shift_p)?,
            ]),
        }
    }
}
fn cmp_exact_point(a: &ExactPoint, b: &ExactPoint) -> std::cmp::Ordering {
    match (a, b) {
        (ExactPoint::I128 { p: pa, d: da }, ExactPoint::I128 { p: pb, d: db }) => {
            if da == db {
                return pa.cmp(pb);
            }
            for k in 0..3 {
                let ord = if let (Some(lhs), Some(rhs)) =
                    (pa[k].checked_mul(*db), pb[k].checked_mul(*da))
                {
                    lhs.cmp(&rhs)
                } else {
                    (BigInt::from(pa[k]) * BigInt::from(*db))
                        .cmp(&(BigInt::from(pb[k]) * BigInt::from(*da)))
                };
                if ord != std::cmp::Ordering::Equal {
                    return ord;
                }
            }
            std::cmp::Ordering::Equal
        }
        _ => {
            let (pa, da) = match a {
                ExactPoint::I128 { p, d } => (p.map(BigInt::from), BigInt::from(*d)),
                ExactPoint::Big { p, d } => (p.clone(), d.clone()),
            };
            let (pb, db) = match b {
                ExactPoint::I128 { p, d } => (p.map(BigInt::from), BigInt::from(*d)),
                ExactPoint::Big { p, d } => (p.clone(), d.clone()),
            };
            for k in 0..3 {
                let ord = (&pa[k] * &db).cmp(&(&pb[k] * &da));
                if ord != std::cmp::Ordering::Equal {
                    return ord;
                }
            }
            std::cmp::Ordering::Equal
        }
    }
}
fn cmp_exact_point_with_approx(
    a: &ExactPoint,
    af: Option<[f64; 3]>,
    b: &ExactPoint,
    bf: Option<[f64; 3]>,
) -> std::cmp::Ordering {
    if let (Some(af), Some(bf)) = (af, bf) {
        for k in 0..3 {
            let pad = 32.0 * f64::EPSILON * af[k].abs().max(bf[k].abs()) + 32.0 * f64::MIN_POSITIVE;
            if af[k] + pad < bf[k] {
                return std::cmp::Ordering::Less;
            }
            if af[k] > bf[k] + pad {
                return std::cmp::Ordering::Greater;
            }
            // Fall back to exact on axis k when intervals overlap.
            let ord = match (a, b) {
                (ExactPoint::I128 { p: pa, d: da }, ExactPoint::I128 { p: pb, d: db }) => {
                    if da == db {
                        pa[k].cmp(&pb[k])
                    } else if let (Some(lhs), Some(rhs)) =
                        (pa[k].checked_mul(*db), pb[k].checked_mul(*da))
                    {
                        lhs.cmp(&rhs)
                    } else {
                        (BigInt::from(pa[k]) * BigInt::from(*db))
                            .cmp(&(BigInt::from(pb[k]) * BigInt::from(*da)))
                    }
                }
                _ => return cmp_exact_point(a, b),
            };
            if ord != std::cmp::Ordering::Equal {
                return ord;
            }
        }
        return std::cmp::Ordering::Equal;
    }
    cmp_exact_point(a, b)
}
impl ExactCoord {
    fn from_i128(mut p: [i128; 3], mut uv: [i128; 2], mut d: i128) -> Self {
        debug_assert!(d != 0);
        if d < 0 {
            if let (Some(dn), Some(p0), Some(p1), Some(p2), Some(u0), Some(u1)) = (
                d.checked_neg(),
                p[0].checked_neg(),
                p[1].checked_neg(),
                p[2].checked_neg(),
                uv[0].checked_neg(),
                uv[1].checked_neg(),
            ) {
                d = dn;
                p = [p0, p1, p2];
                uv = [u0, u1];
            } else {
                return Self::from_big(p.map(BigInt::from), uv.map(BigInt::from), BigInt::from(d));
            }
        }
        let all_or = (d as u128)
            | (p[0] as u128)
            | (p[1] as u128)
            | (p[2] as u128)
            | (uv[0] as u128)
            | (uv[1] as u128);
        let tz = all_or.trailing_zeros();
        if tz > 0 {
            d >>= tz;
            p[0] >>= tz;
            p[1] >>= tz;
            p[2] >>= tz;
            uv[0] >>= tz;
            uv[1] >>= tz;
        }
        if d > 1 {
            let mut g = d as u128;
            for &val in p.iter().chain(uv.iter()) {
                if g == 1 {
                    break;
                }
                let a = val.unsigned_abs();
                if a != 0 {
                    g = gcd_u128(g, a);
                }
            }
            if g > 1 {
                let gi = g as i128;
                d /= gi;
                p[0] /= gi;
                p[1] /= gi;
                p[2] /= gi;
                uv[0] /= gi;
                uv[1] /= gi;
            }
        }
        Self::I128 { p, uv, d }
    }
    fn from_big(mut p: [BigInt; 3], mut uv: [BigInt; 2], mut d: BigInt) -> Self {
        debug_assert!(!d.is_zero());
        if d.is_negative() {
            d = -d;
            for c in &mut p {
                *c = -std::mem::take(c);
            }
            for c in &mut uv {
                *c = -std::mem::take(c);
            }
        }
        let mut min_tz = d.trailing_zeros().unwrap_or(0);
        if min_tz > 0 {
            for c in p.iter().chain(uv.iter()) {
                if let Some(tz) = c.trailing_zeros() {
                    min_tz = min_tz.min(tz);
                    if min_tz == 0 {
                        break;
                    }
                }
            }
            if min_tz > 0 {
                let shift = min_tz as usize;
                d >>= shift;
                for c in &mut p {
                    *c >>= shift;
                }
                for c in &mut uv {
                    *c >>= shift;
                }
            }
        }
        if !d.is_one() {
            let mut g = d.clone();
            for c in p.iter().chain(uv.iter()) {
                if g.is_one() {
                    break;
                }
                if !c.is_zero() {
                    g = gcd_bigint(&g, c);
                }
            }
            if !g.is_one() {
                d /= &g;
                for c in &mut p {
                    *c /= &g;
                }
                for c in &mut uv {
                    *c /= &g;
                }
            }
        }
        if let (Some(di), Some(p0), Some(p1), Some(p2), Some(u0), Some(u1)) = (
            d.to_i128(),
            p[0].to_i128(),
            p[1].to_i128(),
            p[2].to_i128(),
            uv[0].to_i128(),
            uv[1].to_i128(),
        ) {
            Self::I128 {
                p: [p0, p1, p2],
                uv: [u0, u1],
                d: di,
            }
        } else {
            Self::Big { p, uv, d }
        }
    }
    fn is_integer_position(&self) -> bool {
        match self {
            Self::I128 { d, .. } => *d == 1,
            Self::Big { d, .. } => d.is_one(),
        }
    }
    fn to_big_parts(&self) -> ([BigInt; 3], [BigInt; 2], BigInt) {
        match self {
            Self::I128 { p, uv, d } => {
                (p.map(BigInt::from), uv.map(BigInt::from), BigInt::from(*d))
            }
            Self::Big { p, uv, d } => (p.clone(), uv.clone(), d.clone()),
        }
    }
    fn position_key(&self) -> ExactPoint {
        match self {
            Self::I128 { p, d, .. } => {
                if *d == 1 {
                    ExactPoint::I128 { p: *p, d: 1 }
                } else {
                    ExactPoint::from_i128(*p, *d)
                }
            }
            Self::Big { p, d, .. } => {
                if d.is_one() {
                    if let (Some(p0), Some(p1), Some(p2)) =
                        (p[0].to_i128(), p[1].to_i128(), p[2].to_i128())
                    {
                        ExactPoint::I128 {
                            p: [p0, p1, p2],
                            d: 1,
                        }
                    } else {
                        ExactPoint::Big {
                            p: p.clone(),
                            d: BigInt::one(),
                        }
                    }
                } else {
                    ExactPoint::from_big(p.clone(), d.clone())
                }
            }
        }
    }
    fn same_uv(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::I128 { uv: ua, d: da, .. }, Self::I128 { uv: ub, d: db, .. }) => {
                if da == db {
                    return ua == ub;
                }
                for k in 0..2 {
                    let eq = if let (Some(lhs), Some(rhs)) =
                        (ua[k].checked_mul(*db), ub[k].checked_mul(*da))
                    {
                        lhs == rhs
                    } else {
                        BigInt::from(ua[k]) * BigInt::from(*db)
                            == BigInt::from(ub[k]) * BigInt::from(*da)
                    };
                    if !eq {
                        return false;
                    }
                }
                true
            }
            _ => {
                let (ua, da) = match self {
                    Self::I128 { uv, d, .. } => (uv.map(BigInt::from), BigInt::from(*d)),
                    Self::Big { uv, d, .. } => (uv.clone(), d.clone()),
                };
                let (ub, db) = match other {
                    Self::I128 { uv, d, .. } => (uv.map(BigInt::from), BigInt::from(*d)),
                    Self::Big { uv, d, .. } => (uv.clone(), d.clone()),
                };
                (0..2).all(|k| &ua[k] * &db == &ub[k] * &da)
            }
        }
    }
    fn compute_approx_f64(&self) -> (Option<[f64; 3]>, bool) {
        match self {
            Self::I128 { p, d, .. } => {
                if *d == 1 {
                    let f = [p[0] as f64, p[1] as f64, p[2] as f64];
                    let exact = p.iter().all(|&x| {
                        if x == 0 {
                            true
                        } else {
                            let m = x.unsigned_abs();
                            (128 - m.leading_zeros() - m.trailing_zeros()) <= 53
                        }
                    });
                    (Some(f), exact)
                } else {
                    let df = *d as f64;
                    let mut out = [0.0f64; 3];
                    for k in 0..3 {
                        if p[k] != 0 {
                            let q = (p[k] as f64) / df;
                            if !(q.is_finite() && q.is_normal()) {
                                return (None, false);
                            }
                            out[k] = q;
                        }
                    }
                    (Some(out), false)
                }
            }
            Self::Big { p, d, .. } => {
                if d.is_one() {
                    let mut out = [0.0f64; 3];
                    for k in 0..3 {
                        let Some(f) = p[k].to_f64() else {
                            return (None, false);
                        };
                        if !f.is_finite() {
                            return (None, false);
                        }
                        out[k] = f;
                    }
                    let exact = p.iter().all(|x| {
                        x.is_zero()
                            || x.bits().saturating_sub(x.trailing_zeros().unwrap_or(0)) <= 53
                    });
                    (Some(out), exact)
                } else {
                    let mut out = [0.0f64; 3];
                    for k in 0..3 {
                        let Some(q) = bigint_ratio_approx_f64(&p[k], d) else {
                            return (None, false);
                        };
                        out[k] = q;
                    }
                    (Some(out), false)
                }
            }
        }
    }
    fn check_bit_budget(&self, msg: &'static str) -> Result<(), ModelError> {
        let Self::Big { p, uv, d } = self else {
            return Ok(());
        };
        let ok = |num: &BigInt, den: &BigInt| -> bool {
            if num.is_zero() || (num.bits() <= 4096 && den.bits() <= 4096) {
                return true;
            }
            let g = gcd_bigint(num, den);
            if g.is_one() {
                false
            } else {
                (num / &g).bits() <= 4096 && (den / &g).bits() <= 4096
            }
        };
        if p.iter().chain(uv.iter()).all(|c| ok(c, d)) {
            Ok(())
        } else {
            Err(unsupported(msg))
        }
    }
}
impl FastV {
    fn from_coord(coord: ExactCoord) -> Self {
        let (approx_f64, exact_f64) = coord.compute_approx_f64();
        Self {
            coord,
            approx_f64,
            exact_f64,
        }
    }
    fn from_f32(pos: [f32; 3], uv: [f32; 2], shift_p: u32, shift_uv: u32) -> Self {
        if let (Some(px), Some(py), Some(pz), Some(u0), Some(u1)) = (
            scaled_dyadic32_i128(pos[0], shift_p),
            scaled_dyadic32_i128(pos[1], shift_p),
            scaled_dyadic32_i128(pos[2], shift_p),
            scaled_dyadic32_i128(uv[0], shift_uv),
            scaled_dyadic32_i128(uv[1], shift_uv),
        ) {
            Self {
                coord: ExactCoord::I128 {
                    p: [px, py, pz],
                    uv: [u0, u1],
                    d: 1,
                },
                approx_f64: Some([px as f64, py as f64, pz as f64]),
                exact_f64: true,
            }
        } else {
            Self::from_coord(ExactCoord::Big {
                p: pos.map(|v| scaled_dyadic32_big(v, shift_p)),
                uv: uv.map(|v| scaled_dyadic32_big(v, shift_uv)),
                d: BigInt::one(),
            })
        }
    }
    fn from_point_and_uv(point: &ExactPoint, uv_num: [BigInt; 2], uv_den: BigInt) -> Self {
        match point {
            ExactPoint::I128 { p, d: dp } => {
                if let (Some(u0), Some(u1), Some(du)) =
                    (uv_num[0].to_i128(), uv_num[1].to_i128(), uv_den.to_i128())
                {
                    let g = gcd_u128(*dp as u128, du as u128) as i128;
                    let m_p = du / g;
                    let m_u = *dp / g;
                    if let (Some(d), Some(p0), Some(p1), Some(p2), Some(nu0), Some(nu1)) = (
                        dp.checked_mul(m_p),
                        p[0].checked_mul(m_p),
                        p[1].checked_mul(m_p),
                        p[2].checked_mul(m_p),
                        u0.checked_mul(m_u),
                        u1.checked_mul(m_u),
                    ) {
                        return Self::from_coord(ExactCoord::from_i128(
                            [p0, p1, p2],
                            [nu0, nu1],
                            d,
                        ));
                    }
                }
                let dp_big = BigInt::from(*dp);
                let g = gcd_bigint(&dp_big, &uv_den);
                let m_p = &uv_den / &g;
                let m_u = &dp_big / &g;
                let d = &dp_big * &m_p;
                let p_big = p.map(|c| BigInt::from(c) * &m_p);
                let [u0, u1] = uv_num;
                let uv_big = [u0 * &m_u, u1 * &m_u];
                Self::from_coord(ExactCoord::from_big(p_big, uv_big, d))
            }
            ExactPoint::Big { p, d: dp } => {
                let g = gcd_bigint(dp, &uv_den);
                let m_p = &uv_den / &g;
                let m_u = dp / &g;
                let d = dp * &m_p;
                let p_big = std::array::from_fn(|k| &p[k] * &m_p);
                let [u0, u1] = uv_num;
                let uv_big = [u0 * &m_u, u1 * &m_u];
                Self::from_coord(ExactCoord::from_big(p_big, uv_big, d))
            }
        }
    }
    fn position_key(&self) -> ExactPoint {
        self.coord.position_key()
    }
    fn rounded_p(&self, unit_shift_p: u32) -> Result<[f32; 3], ModelError> {
        match &self.coord {
            ExactCoord::I128 { p, d, .. } => Ok([
                rounded_shifted_i128(p[0], *d, unit_shift_p)?,
                rounded_shifted_i128(p[1], *d, unit_shift_p)?,
                rounded_shifted_i128(p[2], *d, unit_shift_p)?,
            ]),
            ExactCoord::Big { p, d, .. } => Ok([
                rounded_shifted_big(&p[0], d, unit_shift_p)?,
                rounded_shifted_big(&p[1], d, unit_shift_p)?,
                rounded_shifted_big(&p[2], d, unit_shift_p)?,
            ]),
        }
    }
    fn rounded_uv(&self, unit_shift_uv: u32) -> Result<[f32; 2], ModelError> {
        match &self.coord {
            ExactCoord::I128 { uv, d, .. } => Ok([
                rounded_shifted_i128(uv[0], *d, unit_shift_uv)?,
                rounded_shifted_i128(uv[1], *d, unit_shift_uv)?,
            ]),
            ExactCoord::Big { uv, d, .. } => Ok([
                rounded_shifted_big(&uv[0], d, unit_shift_uv)?,
                rounded_shifted_big(&uv[1], d, unit_shift_uv)?,
            ]),
        }
    }
    fn to_legacy_v(&self, unit_shift_p: u32, unit_shift_uv: u32) -> V {
        let sp = unit_shift_p as usize;
        let su = unit_shift_uv as usize;
        match &self.coord {
            ExactCoord::I128 { p, uv, d } => {
                let d_big = BigInt::from(*d);
                V {
                    p: std::array::from_fn(|k| R::new(BigInt::from(p[k]) << sp, d_big.clone())),
                    uv: std::array::from_fn(|k| R::new(BigInt::from(uv[k]) << su, d_big.clone())),
                }
            }
            ExactCoord::Big { p, uv, d } => V {
                p: std::array::from_fn(|k| R::new(&p[k] << sp, d.clone())),
                uv: std::array::from_fn(|k| R::new(&uv[k] << su, d.clone())),
            },
        }
    }
}
fn to_legacy_polygon(fp: &FastPolygon, unit_shift_p: u32, unit_shift_uv: u32) -> Polygon {
    Polygon {
        v: fp
            .v
            .iter()
            .map(|v| v.to_legacy_v(unit_shift_p, unit_shift_uv))
            .collect(),
        origin: fp.origin,
    }
}
fn to_legacy_polygons(fps: &[FastPolygon], unit_shift_p: u32, unit_shift_uv: u32) -> Vec<Polygon> {
    fps.iter()
        .map(|fp| to_legacy_polygon(fp, unit_shift_p, unit_shift_uv))
        .collect()
}
impl Bounds64 {
    fn from_approx(pf: [f64; 3], exact: bool) -> Option<Self> {
        if exact {
            return Some(Self { lo: pf, hi: pf });
        }
        let mut lo = [0.0f64; 3];
        let mut hi = [0.0f64; 3];
        for k in 0..3 {
            let pad = 16.0 * f64::EPSILON * pf[k].abs() + 16.0 * f64::MIN_POSITIVE;
            let l = pf[k] - pad;
            let h = pf[k] + pad;
            if !l.is_finite() || !h.is_finite() {
                return None;
            }
            lo[k] = l;
            hi[k] = h;
        }
        Some(Self { lo, hi })
    }
    fn from_vertex(v: &FastV) -> Option<Self> {
        Self::from_approx(v.approx_f64?, v.exact_f64)
    }
    fn from_vertices(vs: &[FastV]) -> Option<Self> {
        let mut iter = vs.iter();
        let mut b = Self::from_vertex(iter.next()?)?;
        for v in iter {
            let p = Self::from_vertex(v)?;
            for k in 0..3 {
                b.lo[k] = b.lo[k].min(p.lo[k]);
                b.hi[k] = b.hi[k].max(p.hi[k]);
            }
        }
        Some(b)
    }
    fn from_polygons(polygons: &[FastPolygon]) -> Option<Self> {
        let mut iter = polygons.iter();
        let mut b = iter.next()?.bounds?;
        for p in iter {
            let pb = p.bounds?;
            for k in 0..3 {
                b.lo[k] = b.lo[k].min(pb.lo[k]);
                b.hi[k] = b.hi[k].max(pb.hi[k]);
            }
        }
        Some(b)
    }
    fn union(a: Option<Self>, b: Option<Self>) -> Option<Self> {
        let (a, b) = (a?, b?);
        Some(Self {
            lo: std::array::from_fn(|k| a.lo[k].min(b.lo[k])),
            hi: std::array::from_fn(|k| a.hi[k].max(b.hi[k])),
        })
    }
    fn strictly_disjoint(a: Option<Self>, b: Option<Self>) -> bool {
        let (Some(a), Some(b)) = (a, b) else {
            return false;
        };
        (0..3).any(|k| a.hi[k] < b.lo[k] || a.lo[k] > b.hi[k])
    }
}
fn aabb_contains_approx(a: [f64; 3], b: [f64; 3], p: [f64; 3]) -> bool {
    for k in 0..3 {
        let lo = a[k].min(b[k]);
        let hi = a[k].max(b[k]);
        let pad =
            16.0 * f64::EPSILON * lo.abs().max(hi.abs()).max(p[k].abs()) + 16.0 * f64::MIN_POSITIVE;
        if p[k] < lo - pad || p[k] > hi + pad {
            return false;
        }
    }
    true
}
/// Certified f64 non-collinearity reject: returns true only when `cross(p - a, b - a)`
/// is strictly guaranteed nonzero, so `p` cannot lie on line `ab`.
fn definitely_not_collinear_f64(a: [f64; 3], b: [f64; 3], p: [f64; 3]) -> bool {
    let u = [p[0] - a[0], p[1] - a[1], p[2] - a[2]];
    let v = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let eu = [
        p[0].abs() + a[0].abs(),
        p[1].abs() + a[1].abs(),
        p[2].abs() + a[2].abs(),
    ];
    let ev = [
        b[0].abs() + a[0].abs(),
        b[1].abs() + a[1].abs(),
        b[2].abs() + a[2].abs(),
    ];
    for (i, j) in [(1, 2), (2, 0), (0, 1)] {
        let c = u[i] * v[j] - u[j] * v[i];
        let mag = eu[i] * ev[j] + eu[j] * ev[i];
        if c.is_finite()
            && mag.is_finite()
            && c.abs() > 64.0 * f64::EPSILON * mag + 64.0 * f64::MIN_POSITIVE
        {
            return true;
        }
    }
    false
}
enum CoplanarRouting<'a> {
    Collect(&'a mut Vec<FastPolygon>),
    FrontBack,
    SwappedFrontBack,
}
fn split_vertex(
    vi: &FastV,
    vj: &FastV,
    si: &SignedNumer,
    sj: &SignedNumer,
) -> Result<FastV, ModelError> {
    let coord = if let (
        ExactCoord::I128 {
            p: pi,
            uv: uvi,
            d: di,
        },
        ExactCoord::I128 {
            p: pj,
            uv: uvj,
            d: dj,
        },
        SignedNumer::I128(si_i),
        SignedNumer::I128(sj_i),
    ) = (&vi.coord, &vj.coord, si, sj)
    {
        let try_i128 = || -> Option<ExactCoord> {
            let p0 = si_i
                .checked_mul(pj[0])?
                .checked_sub(sj_i.checked_mul(pi[0])?)?;
            let p1 = si_i
                .checked_mul(pj[1])?
                .checked_sub(sj_i.checked_mul(pi[1])?)?;
            let p2 = si_i
                .checked_mul(pj[2])?
                .checked_sub(sj_i.checked_mul(pi[2])?)?;
            let u0 = si_i
                .checked_mul(uvj[0])?
                .checked_sub(sj_i.checked_mul(uvi[0])?)?;
            let u1 = si_i
                .checked_mul(uvj[1])?
                .checked_sub(sj_i.checked_mul(uvi[1])?)?;
            let d = si_i.checked_mul(*dj)?.checked_sub(sj_i.checked_mul(*di)?)?;
            Some(ExactCoord::from_i128([p0, p1, p2], [u0, u1], d))
        };
        if let Some(c) = try_i128() {
            c
        } else {
            let si_b = BigInt::from(*si_i);
            let sj_b = BigInt::from(*sj_i);
            let p_new =
                std::array::from_fn(|k| &si_b * BigInt::from(pj[k]) - &sj_b * BigInt::from(pi[k]));
            let uv_new = std::array::from_fn(|k| {
                &si_b * BigInt::from(uvj[k]) - &sj_b * BigInt::from(uvi[k])
            });
            let d_new = &si_b * BigInt::from(*dj) - &sj_b * BigInt::from(*di);
            ExactCoord::from_big(p_new, uv_new, d_new)
        }
    } else {
        let (pi, uvi, di) = vi.coord.to_big_parts();
        let (pj, uvj, dj) = vj.coord.to_big_parts();
        let si_b = si.to_bigint();
        let sj_b = sj.to_bigint();
        let p_new = std::array::from_fn(|k| &si_b * &pj[k] - &sj_b * &pi[k]);
        let uv_new = std::array::from_fn(|k| &si_b * &uvj[k] - &sj_b * &uvi[k]);
        let d_new = &si_b * &dj - &sj_b * &di;
        ExactCoord::from_big(p_new, uv_new, d_new)
    };
    coord.check_bit_budget("Boolean exact rational bit budget exceeded")?;
    Ok(FastV::from_coord(coord))
}
impl Plane {
    fn new(mut n: [BigInt; 3], mut w: BigInt) -> Self {
        let mut min_tz = u64::MAX;
        for v in n.iter().chain(std::iter::once(&w)) {
            if let Some(tz) = v.trailing_zeros() {
                min_tz = min_tz.min(tz);
                if min_tz == 0 {
                    break;
                }
            }
        }
        if min_tz > 0 && min_tz < u64::MAX {
            let shift = min_tz as usize;
            for v in &mut n {
                *v >>= shift;
            }
            w >>= shift;
        }
        let i128_plane = match (n[0].to_i128(), n[1].to_i128(), n[2].to_i128(), w.to_i128()) {
            (Some(nx), Some(ny), Some(nz), Some(wi)) => Some(([nx, ny, nz], wi)),
            _ => None,
        };
        let (n_f64, w_f64, approx_ok) = if let Some(([nx, ny, nz], wi)) = i128_plane {
            ([nx as f64, ny as f64, nz as f64], wi as f64, true)
        } else {
            let nf = [
                n[0].to_f64().unwrap_or(f64::INFINITY),
                n[1].to_f64().unwrap_or(f64::INFINITY),
                n[2].to_f64().unwrap_or(f64::INFINITY),
            ];
            let wf = w.to_f64().unwrap_or(f64::INFINITY);
            let ok = nf.iter().all(|x| x.is_finite()) && wf.is_finite();
            (nf, wf, ok)
        };
        Self {
            n,
            w,
            i128_plane,
            n_f64,
            w_f64,
            approx_ok,
        }
    }
    fn from_i128(mut n: [i128; 3], mut w: i128) -> Self {
        let all_or = (n[0] as u128) | (n[1] as u128) | (n[2] as u128) | (w as u128);
        if all_or != 0 {
            let tz = all_or.trailing_zeros();
            if tz > 0 {
                n[0] >>= tz;
                n[1] >>= tz;
                n[2] >>= tz;
                w >>= tz;
            }
        }
        Self {
            n: n.map(BigInt::from),
            w: BigInt::from(w),
            i128_plane: Some((n, w)),
            n_f64: [n[0] as f64, n[1] as f64, n[2] as f64],
            w_f64: w as f64,
            approx_ok: true,
        }
    }
    fn same_exact(&self, other: &Self) -> bool {
        if let (Some((an, aw)), Some((bn, bw))) = (self.i128_plane, other.i128_plane) {
            an == bn && aw == bw
        } else {
            self.n == other.n && self.w == other.w
        }
    }
    fn dot_normal_positive(&self, other: &Self) -> bool {
        if let (Some((sn, _)), Some((pn, _))) = (self.i128_plane, other.i128_plane)
            && let Some(d) = sn[0]
                .checked_mul(pn[0])
                .and_then(|a| sn[1].checked_mul(pn[1]).and_then(|b| a.checked_add(b)))
                .and_then(|ab| sn[2].checked_mul(pn[2]).and_then(|c| ab.checked_add(c)))
        {
            return d > 0;
        }
        (0..3)
            .map(|i| &self.n[i] * &other.n[i])
            .sum::<BigInt>()
            .is_positive()
    }
    /// Certified f64 sign of plane distance from cached point approximation:
    /// 1 = strictly front, 2 = strictly back, 0 = indeterminate or near-coplanar.
    fn certified_sign_f64(&self, pf: [f64; 3]) -> u8 {
        if !self.approx_ok {
            return 0;
        }
        let t0 = self.n_f64[0] * pf[0];
        let t1 = self.n_f64[1] * pf[1];
        let t2 = self.n_f64[2] * pf[2];
        let tw = self.w_f64;
        let d_hat = ((t0 + t1) + t2) - tw;
        let mag = t0.abs() + t1.abs() + t2.abs() + tw.abs();
        if !d_hat.is_finite() || !mag.is_finite() {
            return 0;
        }
        let err = 64.0 * f64::EPSILON * mag + 64.0 * f64::MIN_POSITIVE;
        if d_hat > err {
            1
        } else if d_hat < -err {
            2
        } else {
            0
        }
    }
    /// Certified 6-FLOP AABB-vs-plane reject: 1 = entire AABB strictly front,
    /// 2 = entire AABB strictly back, 0 = straddling or indeterminate.
    fn certified_bounds_sign_f64(&self, b: Bounds64) -> u8 {
        if !self.approx_ok {
            return 0;
        }
        let x0 = if self.n_f64[0] >= 0.0 {
            b.lo[0]
        } else {
            b.hi[0]
        };
        let x1 = if self.n_f64[1] >= 0.0 {
            b.lo[1]
        } else {
            b.hi[1]
        };
        let x2 = if self.n_f64[2] >= 0.0 {
            b.lo[2]
        } else {
            b.hi[2]
        };
        let t0 = self.n_f64[0] * x0;
        let t1 = self.n_f64[1] * x1;
        let t2 = self.n_f64[2] * x2;
        let tw = self.w_f64;
        let d_min = ((t0 + t1) + t2) - tw;
        let mag_min = t0.abs() + t1.abs() + t2.abs() + tw.abs();
        if d_min.is_finite()
            && mag_min.is_finite()
            && d_min > 64.0 * f64::EPSILON * mag_min + 64.0 * f64::MIN_POSITIVE
        {
            return 1;
        }
        let y0 = if self.n_f64[0] >= 0.0 {
            b.hi[0]
        } else {
            b.lo[0]
        };
        let y1 = if self.n_f64[1] >= 0.0 {
            b.hi[1]
        } else {
            b.lo[1]
        };
        let y2 = if self.n_f64[2] >= 0.0 {
            b.hi[2]
        } else {
            b.lo[2]
        };
        let u0 = self.n_f64[0] * y0;
        let u1 = self.n_f64[1] * y1;
        let u2 = self.n_f64[2] * y2;
        let d_max = ((u0 + u1) + u2) - tw;
        let mag_max = u0.abs() + u1.abs() + u2.abs() + tw.abs();
        if d_max.is_finite()
            && mag_max.is_finite()
            && d_max < -(64.0 * f64::EPSILON * mag_max + 64.0 * f64::MIN_POSITIVE)
        {
            return 2;
        }
        0
    }
    /// Exact signed plane numerator `s = n · P - w * D` (has exact same sign as distance `s / D`).
    fn signed_numer(&self, coord: &ExactCoord) -> SignedNumer {
        if let (Some((n, w)), ExactCoord::I128 { p, d, .. }) = (self.i128_plane, coord)
            && let Some(s) = n[0]
                .checked_mul(p[0])
                .and_then(|t0| n[1].checked_mul(p[1]).and_then(|t1| t0.checked_add(t1)))
                .and_then(|t01| n[2].checked_mul(p[2]).and_then(|t2| t01.checked_add(t2)))
                .and_then(|dot| w.checked_mul(*d).and_then(|tw| dot.checked_sub(tw)))
        {
            return SignedNumer::I128(s);
        }
        let s = match coord {
            ExactCoord::I128 { p, d, .. } => {
                &self.n[0] * BigInt::from(p[0])
                    + &self.n[1] * BigInt::from(p[1])
                    + &self.n[2] * BigInt::from(p[2])
                    - &self.w * BigInt::from(*d)
            }
            ExactCoord::Big { p, d, .. } => {
                if d.is_one() {
                    &self.n[0] * &p[0] + &self.n[1] * &p[1] + &self.n[2] * &p[2] - &self.w
                } else {
                    &self.n[0] * &p[0] + &self.n[1] * &p[1] + &self.n[2] * &p[2] - &self.w * d
                }
            }
        };
        if let Some(si) = s.to_i128() {
            SignedNumer::I128(si)
        } else {
            SignedNumer::Big(s)
        }
    }
    fn flip(&mut self) {
        for x in &mut self.n {
            *x = -std::mem::take(x);
        }
        self.w = -std::mem::take(&mut self.w);
        self.i128_plane = self.i128_plane.and_then(|([nx, ny, nz], wi)| {
            Some((
                [nx.checked_neg()?, ny.checked_neg()?, nz.checked_neg()?],
                wi.checked_neg()?,
            ))
        });
        self.n_f64 = self.n_f64.map(|x| -x);
        self.w_f64 = -self.w_f64;
    }
    fn split(
        &self,
        mut p: FastPolygon,
        coplanar: CoplanarRouting<'_>,
        front: &mut Vec<FastPolygon>,
        back: &mut Vec<FastPolygon>,
        budget: &mut Budget,
    ) -> Result<(), ModelError> {
        budget.tick()?;
        if let Some(b) = p.bounds {
            match self.certified_bounds_sign_f64(b) {
                1 => {
                    front.push(p);
                    return Ok(());
                }
                2 => {
                    back.push(p);
                    return Ok(());
                }
                _ => {}
            }
        }
        let n = p.v.len();
        let mut stack_types = [0u8; 64];
        let mut heap_types = Vec::new();
        let types: &mut [u8] = if n <= 64 {
            &mut stack_types[..n]
        } else {
            heap_types.resize(n, 0);
            &mut heap_types
        };
        let mut ss: Vec<Option<SignedNumer>> = Vec::new();
        let mut all = 0u8;
        for (i, v) in p.v.iter().enumerate() {
            let approx_t = if self.approx_ok
                && let Some(pf) = v.approx_f64
            {
                self.certified_sign_f64(pf)
            } else {
                0
            };
            let t = if approx_t != 0 {
                approx_t
            } else {
                let s = self.signed_numer(&v.coord);
                let exact_t = s.sign_type();
                if exact_t != 0 {
                    if ss.is_empty() {
                        ss.resize(n, None);
                    }
                    ss[i] = Some(s);
                }
                exact_t
            };
            types[i] = t;
            all |= t;
        }
        match all {
            0 => match coplanar {
                CoplanarRouting::Collect(out) => out.push(p),
                CoplanarRouting::FrontBack => {
                    p.coplanar_hit = true;
                    if self.dot_normal_positive(&p.plane) {
                        front.push(p);
                    } else {
                        back.push(p);
                    }
                }
                CoplanarRouting::SwappedFrontBack => {
                    if self.dot_normal_positive(&p.plane) {
                        back.push(p);
                    } else {
                        front.push(p);
                    }
                }
            },
            1 => front.push(p),
            2 => back.push(p),
            _ => {
                budget.fragments += 2;
                if budget.fragments > MAX_INTERMEDIATE_FRAGMENTS {
                    return Err(unsupported("Boolean exceeds 16384 intermediate fragments"));
                }
                if ss.is_empty() {
                    ss.resize(n, None);
                }
                let mut f = Vec::with_capacity(n + 1);
                let mut b = Vec::with_capacity(n + 1);
                for i in 0..n {
                    let j = (i + 1) % n;
                    if types[i] != 2 {
                        f.push(p.v[i].clone());
                    }
                    if types[i] != 1 {
                        b.push(p.v[i].clone());
                    }
                    if types[i] | types[j] == 3 {
                        if ss[i].is_none() {
                            ss[i] = Some(self.signed_numer(&p.v[i].coord));
                        }
                        if ss[j].is_none() {
                            ss[j] = Some(self.signed_numer(&p.v[j].coord));
                        }
                        let si = ss[i].as_ref().unwrap();
                        let sj = ss[j].as_ref().unwrap();
                        let v = split_vertex(&p.v[i], &p.v[j], si, sj)?;
                        f.push(v.clone());
                        b.push(v);
                    }
                }
                if f.len() > 64 || b.len() > 64 {
                    return Err(unsupported(
                        "Boolean intermediate polygon exceeds 64 corners",
                    ));
                }
                let origin = p.origin;
                let material = p.material;
                let shading = p.shading;
                let plane = p.plane;
                let coplanar_hit = p.coplanar_hit;
                if f.len() >= 3 && b.len() >= 3 {
                    front.push(FastPolygon::with_coplanar_hit(
                        f,
                        plane.clone(),
                        origin,
                        material,
                        shading,
                        coplanar_hit,
                    ));
                    back.push(FastPolygon::with_coplanar_hit(
                        b,
                        plane,
                        origin,
                        material,
                        shading,
                        coplanar_hit,
                    ));
                } else if f.len() >= 3 {
                    front.push(FastPolygon::with_coplanar_hit(
                        f,
                        plane,
                        origin,
                        material,
                        shading,
                        coplanar_hit,
                    ));
                } else if b.len() >= 3 {
                    back.push(FastPolygon::with_coplanar_hit(
                        b,
                        plane,
                        origin,
                        material,
                        shading,
                        coplanar_hit,
                    ));
                }
            }
        }
        Ok(())
    }
}
impl FastPolygon {
    fn new(
        v: Vec<FastV>,
        plane: Plane,
        origin: Origin,
        material: u32,
        shading: FaceShading,
    ) -> Self {
        Self::with_coplanar_hit(v, plane, origin, material, shading, false)
    }
    fn with_coplanar_hit(
        v: Vec<FastV>,
        plane: Plane,
        origin: Origin,
        material: u32,
        shading: FaceShading,
        coplanar_hit: bool,
    ) -> Self {
        let bounds = Bounds64::from_vertices(&v);
        Self {
            v,
            plane,
            bounds,
            origin,
            material,
            shading,
            coplanar_hit,
        }
    }
    fn flip(&mut self) {
        self.v.reverse();
        self.plane.flip();
    }
}
fn plane_splits_any(plane: &Plane, polygons: &[FastPolygon]) -> bool {
    if !plane.approx_ok {
        return true;
    }
    for p in polygons {
        if let Some(b) = p.bounds
            && plane.certified_bounds_sign_f64(b) != 0
        {
            continue;
        }
        let mut mask = 0u8;
        for v in &p.v {
            if let Some(pf) = v.approx_f64 {
                mask |= plane.certified_sign_f64(pf);
                if mask == 3 {
                    return true;
                }
            }
        }
    }
    false
}
fn choose_split_plane(polygons: &[FastPolygon], unit_shift_p: u32) -> Plane {
    if polygons.len() < 4 {
        return polygons[0].plane.clone();
    }
    if let Some(overall) = Bounds64::from_polygons(polygons) {
        let mut axes = [0usize, 1, 2];
        axes.sort_by(|&a, &b| {
            let sa = overall.hi[a] - overall.lo[a];
            let sb = overall.hi[b] - overall.lo[b];
            sb.total_cmp(&sa).then_with(|| a.cmp(&b))
        });
        let min_side = (polygons.len() / 4).max(1);
        let mut best_zero_sep: Option<(usize, Plane)> = None;
        let mut best_blocker: Option<(usize, usize)> = None; // (straddle_count + diff, poly_idx)
        let mut coords = Vec::with_capacity(polygons.len() * 2);
        let scale_to_f32 = 2f64.powi(unit_shift_p as i32 - 149);
        for axis in axes {
            if overall.hi[axis] <= overall.lo[axis] {
                continue;
            }
            coords.clear();
            for p in polygons {
                let b = p.bounds.unwrap();
                coords.push(b.lo[axis]);
                coords.push(b.hi[axis]);
            }
            coords.sort_by(f64::total_cmp);
            let n = coords.len();
            // Deterministic sample of up to 5 existing vertex-coordinate split candidates
            // around the middle of the distribution (never synthetic averaged coordinates).
            let mut cand_vals = [0.0f64; 5];
            let mut cand_len = 0usize;
            for frac in [2usize, 3, 4, 5, 6] {
                let val = coords[(n * frac) / 8];
                if cand_vals[..cand_len].iter().all(|&v| v != val) {
                    cand_vals[cand_len] = val;
                    cand_len += 1;
                }
            }
            for &val in &cand_vals[..cand_len] {
                let val_f32 = (val * scale_to_f32) as f32;
                if !val_f32.is_finite() {
                    continue;
                }
                let Some(w) = try_scaled_dyadic32_big(val_f32, unit_shift_p) else {
                    continue;
                };
                let Some(w_f64) = w.to_f64() else {
                    continue;
                };
                if w_f64 != val {
                    continue;
                }
                let eps = 32.0 * f64::EPSILON * w_f64.abs().max(1.0);
                let mut front = 0usize;
                let mut back = 0usize;
                let mut straddlers = [0usize; 6];
                let mut straddle = 0usize;
                for (pi, p) in polygons.iter().enumerate() {
                    let b = p.bounds.unwrap();
                    if b.lo[axis] >= w_f64 {
                        if b.hi[axis] > w_f64 + eps {
                            front += 1;
                        }
                    } else if b.hi[axis] <= w_f64 {
                        if b.lo[axis] < w_f64 - eps {
                            back += 1;
                        }
                    } else {
                        if straddle < straddlers.len() {
                            straddlers[straddle] = pi;
                        }
                        straddle += 1;
                    }
                }
                if front >= min_side && back >= min_side {
                    if straddle == 0 {
                        let score = front.abs_diff(back);
                        if best_zero_sep.as_ref().is_none_or(|(s, _)| score < *s) {
                            let plane = if let Some(wi) = w.to_i128() {
                                let mut normal = [0i128; 3];
                                normal[axis] = 1;
                                Plane::from_i128(normal, wi)
                            } else {
                                let mut normal = [BigInt::zero(), BigInt::zero(), BigInt::zero()];
                                normal[axis] = BigInt::from(1);
                                Plane::new(normal, w)
                            };
                            best_zero_sep = Some((score, plane));
                        }
                    } else if best_zero_sep.is_none() && straddle <= straddlers.len() {
                        // A small number of spanning polygons (e.g. cylinder caps or straight
                        // plate walls) block a zero-split axis separator; peeling a blocker
                        // whose own plane causes zero splits unlocks a balanced zero-split tree.
                        let score = straddle * 4 + front.abs_diff(back);
                        if best_blocker.is_none_or(|(s, _)| score < s) {
                            for &pi in &straddlers[..straddle] {
                                if !plane_splits_any(&polygons[pi].plane, polygons) {
                                    best_blocker = Some((score, pi));
                                    break;
                                }
                            }
                        }
                    }
                }
            }
        }
        if let Some((_, plane)) = best_zero_sep {
            return plane;
        }
        if let Some((_, pi)) = best_blocker {
            return polygons[pi].plane.clone();
        }
    }
    let cand_count = polygons.len().min(8);
    let sample_count = polygons.len().min(64);
    let mut best_idx = 0usize;
    let mut best_score = usize::MAX;
    for ci in 0..cand_count {
        let idx = ci * polygons.len() / cand_count;
        let plane = &polygons[idx].plane;
        if !plane.approx_ok {
            continue;
        }
        let mut front = 0usize;
        let mut back = 0usize;
        let mut splits = 0usize;
        for si in 0..sample_count {
            let p_idx = si * polygons.len() / sample_count;
            let poly = &polygons[p_idx];
            let mask = if let Some(b) = poly.bounds {
                let bs = plane.certified_bounds_sign_f64(b);
                if bs != 0 {
                    bs
                } else {
                    let mut m = 0u8;
                    for v in &poly.v {
                        if let Some(pf) = v.approx_f64 {
                            m |= plane.certified_sign_f64(pf);
                            if m == 3 {
                                break;
                            }
                        }
                    }
                    m
                }
            } else {
                let mut m = 0u8;
                for v in &poly.v {
                    if let Some(pf) = v.approx_f64 {
                        m |= plane.certified_sign_f64(pf);
                        if m == 3 {
                            break;
                        }
                    }
                }
                m
            };
            match mask {
                1 => front += 1,
                2 => back += 1,
                3 => splits += 1,
                _ => {}
            }
        }
        let score = splits * 4 + front.abs_diff(back);
        if score < best_score {
            best_score = score;
            best_idx = idx;
        }
    }
    polygons[best_idx].plane.clone()
}
enum ExactAabb {
    I128([i128; 3], [i128; 3]),
    Big([BigInt; 3], [BigInt; 3]),
}
fn exact_integer_aabb(polygons: &[FastPolygon]) -> Option<ExactAabb> {
    let mut lo_i: Option<[i128; 3]> = None;
    let mut hi_i: Option<[i128; 3]> = None;
    let mut lo_b: Option<[BigInt; 3]> = None;
    let mut hi_b: Option<[BigInt; 3]> = None;
    for p in polygons {
        for v in &p.v {
            if !v.coord.is_integer_position() {
                return None;
            }
            match &v.coord {
                ExactCoord::I128 { p: coords, .. } => {
                    if let (Some(lb), Some(hb)) = (&mut lo_b, &mut hi_b) {
                        for k in 0..3 {
                            let c = BigInt::from(coords[k]);
                            if c < lb[k] {
                                lb[k] = c.clone();
                            }
                            if c > hb[k] {
                                hb[k] = c;
                            }
                        }
                    } else if let (Some(li), Some(hi)) = (&mut lo_i, &mut hi_i) {
                        for k in 0..3 {
                            li[k] = li[k].min(coords[k]);
                            hi[k] = hi[k].max(coords[k]);
                        }
                    } else {
                        lo_i = Some(*coords);
                        hi_i = Some(*coords);
                    }
                }
                ExactCoord::Big { p: coords, .. } => {
                    if lo_b.is_none() {
                        if let (Some(li), Some(hi)) = (lo_i.take(), hi_i.take()) {
                            lo_b = Some(li.map(BigInt::from));
                            hi_b = Some(hi.map(BigInt::from));
                        } else {
                            lo_b = Some(coords.clone());
                            hi_b = Some(coords.clone());
                            continue;
                        }
                    }
                    let lb = lo_b.as_mut().unwrap();
                    let hb = hi_b.as_mut().unwrap();
                    for k in 0..3 {
                        if coords[k] < lb[k] {
                            lb[k] = coords[k].clone();
                        }
                        if coords[k] > hb[k] {
                            hb[k] = coords[k].clone();
                        }
                    }
                }
            }
        }
    }
    if let (Some(lb), Some(hb)) = (lo_b, hi_b) {
        Some(ExactAabb::Big(lb, hb))
    } else {
        Some(ExactAabb::I128(lo_i?, hi_i?))
    }
}
fn wrap_with_aabb_guards(inner: Node, aabb: ExactAabb) -> Node {
    let guards = match aabb {
        ExactAabb::I128(lo, hi) => {
            let neg_plane = |axis: usize, v: i128| {
                if let Some(nv) = v.checked_neg() {
                    let mut n = [0i128; 3];
                    n[axis] = -1;
                    Plane::from_i128(n, nv)
                } else {
                    let mut n = [BigInt::zero(), BigInt::zero(), BigInt::zero()];
                    n[axis] = BigInt::from(-1);
                    Plane::new(n, -BigInt::from(v))
                }
            };
            [
                Plane::from_i128([1, 0, 0], hi[0]),
                neg_plane(0, lo[0]),
                Plane::from_i128([0, 1, 0], hi[1]),
                neg_plane(1, lo[1]),
                Plane::from_i128([0, 0, 1], hi[2]),
                neg_plane(2, lo[2]),
            ]
        }
        ExactAabb::Big(lo, hi) => [
            Plane::new(
                [BigInt::from(1), BigInt::zero(), BigInt::zero()],
                hi[0].clone(),
            ),
            Plane::new([BigInt::from(-1), BigInt::zero(), BigInt::zero()], -&lo[0]),
            Plane::new(
                [BigInt::zero(), BigInt::from(1), BigInt::zero()],
                hi[1].clone(),
            ),
            Plane::new([BigInt::zero(), BigInt::from(-1), BigInt::zero()], -&lo[1]),
            Plane::new(
                [BigInt::zero(), BigInt::zero(), BigInt::from(1)],
                hi[2].clone(),
            ),
            Plane::new([BigInt::zero(), BigInt::zero(), BigInt::from(-1)], -&lo[2]),
        ],
    };
    let mut node = inner;
    for plane in guards.into_iter().rev() {
        node = Node {
            plane: Some(plane),
            depth: 0,
            polygons: Vec::new(),
            front: None,
            back: Some(Box::new(node)),
        };
    }
    node
}
fn clip_slot_coplanar_only(
    polys: Vec<FastPolygon>,
    other: &SolidBsp,
    b: &mut Budget,
    allow_parallel: bool,
) -> Result<Vec<FastPolygon>, ModelError> {
    if !polys.iter().any(|p| p.coplanar_hit) {
        return Ok(polys);
    }
    if polys.iter().all(|p| p.coplanar_hit) {
        return other.clip_impl(polys, b, allow_parallel);
    }
    let mut out = Vec::with_capacity(polys.len());
    let mut batch = Vec::new();
    for p in polys {
        if p.coplanar_hit {
            batch.push(p);
        } else {
            if !batch.is_empty() {
                out.extend(other.clip_impl(std::mem::take(&mut batch), b, allow_parallel)?);
            }
            out.push(p);
        }
    }
    if !batch.is_empty() {
        out.extend(other.clip_impl(batch, b, allow_parallel)?);
    }
    Ok(out)
}
impl Node {
    fn build(
        &mut self,
        polygons: Vec<FastPolygon>,
        unit_shift_p: u32,
        b: &mut Budget,
    ) -> Result<(), ModelError> {
        if self.depth > b.depth_limit {
            return Err(unsupported("Boolean BSP exceeds depth budget"));
        }
        if polygons.is_empty() {
            return Ok(());
        }
        if self.plane.is_none() {
            self.plane = Some(choose_split_plane(&polygons, unit_shift_p));
        }
        let plane = self.plane.as_ref().unwrap();
        let mut f = Vec::new();
        let mut back = Vec::new();
        for p in polygons {
            plane.split(
                p,
                CoplanarRouting::Collect(&mut self.polygons),
                &mut f,
                &mut back,
                b,
            )?;
        }
        if !f.is_empty() {
            self.front
                .get_or_insert_with(|| {
                    Box::new(Node {
                        depth: self.depth + 1,
                        ..Default::default()
                    })
                })
                .build(f, unit_shift_p, b)?;
        }
        if !back.is_empty() {
            self.back
                .get_or_insert_with(|| {
                    Box::new(Node {
                        depth: self.depth + 1,
                        ..Default::default()
                    })
                })
                .build(back, unit_shift_p, b)?;
        }
        Ok(())
    }
    fn invert(&mut self) {
        for p in &mut self.polygons {
            p.flip();
        }
        if let Some(p) = &mut self.plane {
            p.flip();
        }
        if let Some(n) = &mut self.front {
            n.invert();
        }
        if let Some(n) = &mut self.back {
            n.invert();
        }
        std::mem::swap(&mut self.front, &mut self.back);
    }
    fn clear_polygons(&mut self) {
        self.polygons.clear();
        if let Some(n) = &mut self.front {
            n.clear_polygons();
        }
        if let Some(n) = &mut self.back {
            n.clear_polygons();
        }
    }
    fn clip(
        &self,
        polygons: Vec<FastPolygon>,
        b: &mut Budget,
    ) -> Result<Vec<FastPolygon>, ModelError> {
        if polygons.is_empty() {
            return Ok(polygons);
        }
        let Some(plane) = &self.plane else {
            return Ok(polygons);
        };
        // Zero-alloc single-side pass-through when all polygon AABBs classify strictly
        // to the same side of this plane.
        if plane.approx_ok {
            let mut side = 0u8;
            let mut all_same = true;
            for p in &polygons {
                let s = p.bounds.map_or(0, |pb| plane.certified_bounds_sign_f64(pb));
                if s == 0 {
                    all_same = false;
                    break;
                }
                if side == 0 {
                    side = s;
                } else if side != s {
                    all_same = false;
                    break;
                }
            }
            if all_same && side != 0 {
                if b.work + polygons.len() > b.limit {
                    b.work = b.limit + 1;
                    return Err(unsupported("Boolean exact clipping work budget exceeded"));
                }
                b.work += polygons.len();
                return if side == 1 {
                    if let Some(n) = &self.front {
                        n.clip(polygons, b)
                    } else {
                        Ok(polygons)
                    }
                } else if let Some(n) = &self.back {
                    n.clip(polygons, b)
                } else {
                    Ok(Vec::new())
                };
            }
        }
        let mut f = Vec::new();
        let mut back = Vec::new();
        for p in polygons {
            plane.split(p, CoplanarRouting::FrontBack, &mut f, &mut back, b)?;
        }
        if !f.is_empty()
            && let Some(n) = &self.front
        {
            f = n.clip(f, b)?;
        }
        if let Some(n) = &self.back {
            if !back.is_empty() {
                back = n.clip(back, b)?;
            }
        } else {
            back.clear();
        }
        if back.is_empty() {
            Ok(f)
        } else if f.is_empty() {
            Ok(back)
        } else {
            f.extend(back);
            Ok(f)
        }
    }
    fn collect_polygon_slots<'a>(
        &'a mut self,
        slots: &mut Vec<&'a mut Vec<FastPolygon>>,
        coplanar_only: bool,
    ) {
        if !self.polygons.is_empty()
            && (!coplanar_only || self.polygons.iter().any(|p| p.coplanar_hit))
        {
            slots.push(&mut self.polygons);
        }
        if let Some(n) = &mut self.front {
            n.collect_polygon_slots(slots, coplanar_only);
        }
        if let Some(n) = &mut self.back {
            n.collect_polygon_slots(slots, coplanar_only);
        }
    }
    fn clip_to_impl(
        &mut self,
        other: &SolidBsp,
        b: &mut Budget,
        coplanar_only: bool,
        allow_parallel: bool,
    ) -> Result<(), ModelError> {
        let mut slots = Vec::new();
        self.collect_polygon_slots(&mut slots, coplanar_only);
        if slots.is_empty() {
            return Ok(());
        }
        let total_polys: usize = slots.iter().map(|s| s.len()).sum();
        let workers = max_workers();
        if allow_parallel && workers > 1 && slots.len() >= 2 && total_polys >= 64 {
            let num_chunks = workers.min(slots.len());
            let target = total_polys.div_ceil(num_chunks);
            let mut chunks: Vec<&mut [&mut Vec<FastPolygon>]> = Vec::with_capacity(num_chunks);
            let mut rest = slots.as_mut_slice();
            for chunk_i in 0..num_chunks {
                if rest.is_empty() {
                    break;
                }
                if chunk_i + 1 == num_chunks {
                    chunks.push(rest);
                    break;
                }
                let mut acc = 0usize;
                let mut split_idx = 0usize;
                let max_take = rest.len() - (num_chunks - 1 - chunk_i);
                while split_idx < max_take && (split_idx == 0 || acc < target) {
                    acc += rest[split_idx].len();
                    split_idx += 1;
                }
                let (head, tail) = rest.split_at_mut(split_idx);
                chunks.push(head);
                rest = tail;
            }
            let base_work = b.work;
            let base_frags = b.fragments;
            let results: Vec<WorkerResult<()>> = std::thread::scope(|scope| {
                let handles: Vec<_> = chunks
                    .into_iter()
                    .map(|chunk| {
                        let mut local = b.fork();
                        scope.spawn(move || {
                            let mut res = Ok(());
                            for slot in chunk {
                                let polys = std::mem::take(*slot);
                                let clipped = if coplanar_only {
                                    clip_slot_coplanar_only(polys, other, &mut local, false)
                                } else {
                                    other.clip_impl(polys, &mut local, false)
                                };
                                match clipped {
                                    Ok(v) => **slot = v,
                                    Err(e) => {
                                        res = Err(e);
                                        break;
                                    }
                                }
                            }
                            (res, local.work - base_work, local.fragments - base_frags)
                        })
                    })
                    .collect();
                handles
                    .into_iter()
                    .map(|h| h.join().expect("BSP clip worker panicked"))
                    .collect()
            });
            for result in results {
                b.merge_worker(result)?;
            }
            return Ok(());
        }
        for slot in slots {
            let polys = std::mem::take(slot);
            *slot = if coplanar_only {
                clip_slot_coplanar_only(polys, other, b, allow_parallel)?
            } else {
                other.clip_impl(polys, b, allow_parallel)?
            };
        }
        Ok(())
    }
    fn into_all(self, out: &mut Vec<FastPolygon>) {
        out.extend(self.polygons);
        if let Some(n) = self.front {
            n.into_all(out);
        }
        if let Some(n) = self.back {
            n.into_all(out);
        }
    }
}
fn build_component(
    cluster: Cluster,
    unit_shift_p: u32,
    b: &mut Budget,
) -> Result<ComponentBsp, ModelError> {
    let use_guards = cluster.polygons.len() >= 8;
    let exact_aabb = if use_guards {
        exact_integer_aabb(&cluster.polygons)
    } else {
        None
    };
    let mut root = Node::default();
    root.build(cluster.polygons, unit_shift_p, b)?;
    if let Some(aabb) = exact_aabb {
        root = wrap_with_aabb_guards(root, aabb);
    }
    Ok(ComponentBsp {
        bounds: cluster.bounds,
        root,
    })
}
impl SolidBsp {
    fn build(
        clusters: Vec<Cluster>,
        unit_shift_p: u32,
        b: &mut Budget,
    ) -> Result<Self, ModelError> {
        let mut solid_bounds: Option<Bounds64> = None;
        for (i, cluster) in clusters.iter().enumerate() {
            if i == 0 {
                solid_bounds = cluster.bounds;
            } else {
                solid_bounds = Bounds64::union(solid_bounds, cluster.bounds);
            }
        }
        let total_polys: usize = clusters.iter().map(|c| c.polygons.len()).sum();
        let workers = max_workers();
        if workers > 1 && clusters.len() >= 2 && total_polys >= 32 {
            let num_chunks = workers.min(clusters.len());
            let mut chunk_vecs: Vec<Vec<Cluster>> = (0..num_chunks).map(|_| Vec::new()).collect();
            let base_size = clusters.len() / num_chunks;
            let extra = clusters.len() % num_chunks;
            let mut iter = clusters.into_iter();
            for (ci, bucket) in chunk_vecs.iter_mut().enumerate() {
                let take = base_size + usize::from(ci < extra);
                bucket.extend(iter.by_ref().take(take));
            }
            let base_work = b.work;
            let base_frags = b.fragments;
            let results: Vec<WorkerResult<Vec<ComponentBsp>>> = std::thread::scope(|scope| {
                let handles: Vec<_> = chunk_vecs
                    .into_iter()
                    .map(|chunk| {
                        let mut local = b.fork();
                        scope.spawn(move || {
                            let mut built = Vec::with_capacity(chunk.len());
                            for cluster in chunk {
                                match build_component(cluster, unit_shift_p, &mut local) {
                                    Ok(comp) => built.push(comp),
                                    Err(e) => {
                                        return (
                                            Err(e),
                                            local.work - base_work,
                                            local.fragments - base_frags,
                                        );
                                    }
                                }
                            }
                            (
                                Ok(built),
                                local.work - base_work,
                                local.fragments - base_frags,
                            )
                        })
                    })
                    .collect();
                handles
                    .into_iter()
                    .map(|h| h.join().expect("BSP build worker panicked"))
                    .collect()
            });
            let mut components = Vec::new();
            for result in results {
                components.extend(b.merge_worker(result)?);
            }
            return Ok(Self {
                bounds: solid_bounds,
                inverted: false,
                components,
            });
        }
        let mut components = Vec::with_capacity(clusters.len());
        for cluster in clusters {
            components.push(build_component(cluster, unit_shift_p, b)?);
        }
        Ok(Self {
            bounds: solid_bounds,
            inverted: false,
            components,
        })
    }
    fn invert(&mut self) {
        self.inverted = !self.inverted;
        for comp in &mut self.components {
            comp.root.invert();
        }
    }
    fn clip_impl(
        &self,
        polygons: Vec<FastPolygon>,
        b: &mut Budget,
        allow_parallel: bool,
    ) -> Result<Vec<FastPolygon>, ModelError> {
        if polygons.is_empty() {
            return Ok(polygons);
        }
        if !self.inverted {
            let mut any_disjoint = false;
            let mut any_active = false;
            for p in &polygons {
                if Bounds64::strictly_disjoint(p.bounds, self.bounds) {
                    any_disjoint = true;
                } else {
                    any_active = true;
                }
                if any_disjoint && any_active {
                    break;
                }
            }
            if !any_active {
                return Ok(polygons);
            }
            let (mut survived, mut active) = if any_disjoint {
                let mut s = Vec::new();
                let mut a = Vec::new();
                for p in polygons {
                    if Bounds64::strictly_disjoint(p.bounds, self.bounds) {
                        s.push(p);
                    } else {
                        a.push(p);
                    }
                }
                (s, a)
            } else {
                (Vec::new(), polygons)
            };
            for comp in &self.components {
                if active.is_empty() {
                    break;
                }
                let mut comp_disjoint = false;
                let mut comp_overlap = false;
                for p in &active {
                    if Bounds64::strictly_disjoint(p.bounds, comp.bounds) {
                        comp_disjoint = true;
                    } else {
                        comp_overlap = true;
                    }
                    if comp_disjoint && comp_overlap {
                        break;
                    }
                }
                if !comp_overlap {
                    continue;
                }
                if !comp_disjoint {
                    active = comp.root.clip(active, b)?;
                } else {
                    let mut untouched = Vec::new();
                    let mut overlapping = Vec::new();
                    for p in active {
                        if Bounds64::strictly_disjoint(p.bounds, comp.bounds) {
                            untouched.push(p);
                        } else {
                            overlapping.push(p);
                        }
                    }
                    overlapping = comp.root.clip(overlapping, b)?;
                    untouched.extend(overlapping);
                    active = untouched;
                }
            }
            if survived.is_empty() {
                Ok(active)
            } else {
                survived.extend(active);
                Ok(survived)
            }
        } else {
            // Inverted solid: keep only parts strictly inside union_c S_c.
            // Components have pairwise strictly disjoint conservative AABBs,
            // so per-component intersections are pairwise strictly disjoint.
            if self.components.len() == 1 {
                let comp = &self.components[0];
                if polygons
                    .iter()
                    .all(|p| !Bounds64::strictly_disjoint(p.bounds, comp.bounds))
                {
                    return comp.root.clip(polygons, b);
                }
                let overlapping: Vec<FastPolygon> = polygons
                    .into_iter()
                    .filter(|p| !Bounds64::strictly_disjoint(p.bounds, comp.bounds))
                    .collect();
                return comp.root.clip(overlapping, b);
            }
            let mut buckets: Vec<Vec<FastPolygon>> =
                (0..self.components.len()).map(|_| Vec::new()).collect();
            let mut hits = Vec::new();
            for p in polygons {
                if Bounds64::strictly_disjoint(p.bounds, self.bounds) {
                    continue;
                }
                hits.clear();
                for (ci, comp) in self.components.iter().enumerate() {
                    if !Bounds64::strictly_disjoint(p.bounds, comp.bounds) {
                        hits.push(ci);
                    }
                }
                if let Some((&last, rest)) = hits.split_last() {
                    for &ci in rest {
                        buckets[ci].push(p.clone());
                    }
                    buckets[last].push(p);
                }
            }
            let non_empty: Vec<(&ComponentBsp, Vec<FastPolygon>)> = self
                .components
                .iter()
                .zip(buckets)
                .filter(|(_, bucket)| !bucket.is_empty())
                .collect();
            let total_bucket_polys: usize = non_empty.iter().map(|(_, bk)| bk.len()).sum();
            let workers = max_workers();
            if allow_parallel && workers > 1 && non_empty.len() >= 2 && total_bucket_polys >= 64 {
                let num_chunks = workers.min(non_empty.len());
                let mut chunks: Vec<Vec<(&ComponentBsp, Vec<FastPolygon>)>> =
                    (0..num_chunks).map(|_| Vec::new()).collect();
                let base_size = non_empty.len() / num_chunks;
                let extra = non_empty.len() % num_chunks;
                let mut iter = non_empty.into_iter();
                for (ci, slot) in chunks.iter_mut().enumerate() {
                    let take = base_size + usize::from(ci < extra);
                    slot.extend(iter.by_ref().take(take));
                }
                let base_work = b.work;
                let base_frags = b.fragments;
                let results: Vec<WorkerResult<Vec<FastPolygon>>> = std::thread::scope(|scope| {
                    let handles: Vec<_> = chunks
                        .into_iter()
                        .map(|chunk| {
                            let mut local = b.fork();
                            scope.spawn(move || {
                                let mut out = Vec::new();
                                for (comp, bucket) in chunk {
                                    match comp.root.clip(bucket, &mut local) {
                                        Ok(clipped) => out.extend(clipped),
                                        Err(e) => {
                                            return (
                                                Err(e),
                                                local.work - base_work,
                                                local.fragments - base_frags,
                                            );
                                        }
                                    }
                                }
                                (
                                    Ok(out),
                                    local.work - base_work,
                                    local.fragments - base_frags,
                                )
                            })
                        })
                        .collect();
                    handles
                        .into_iter()
                        .map(|h| h.join().expect("BSP inverted clip worker panicked"))
                        .collect()
                });
                let mut out = Vec::new();
                for result in results {
                    out.extend(b.merge_worker(result)?);
                }
                return Ok(out);
            }
            let mut out = Vec::new();
            for (comp, bucket) in non_empty {
                out.extend(comp.root.clip(bucket, b)?);
            }
            Ok(out)
        }
    }
    fn clip_to_impl(
        &mut self,
        other: &SolidBsp,
        b: &mut Budget,
        coplanar_only: bool,
    ) -> Result<(), ModelError> {
        let mut active: Vec<&mut ComponentBsp> = Vec::with_capacity(self.components.len());
        for comp in &mut self.components {
            if Bounds64::strictly_disjoint(comp.bounds, other.bounds) {
                if other.inverted {
                    comp.root.clear_polygons();
                }
                continue;
            }
            active.push(comp);
        }
        if active.is_empty() {
            return Ok(());
        }
        let workers = max_workers();
        if workers > 1 && active.len() >= 2 {
            let num_chunks = workers.min(active.len());
            let base_size = active.len() / num_chunks;
            let extra = active.len() % num_chunks;
            let mut chunks: Vec<&mut [&mut ComponentBsp]> = Vec::with_capacity(num_chunks);
            let mut rest = active.as_mut_slice();
            for ci in 0..num_chunks {
                let take = base_size + usize::from(ci < extra);
                let (head, tail) = rest.split_at_mut(take);
                chunks.push(head);
                rest = tail;
            }
            let base_work = b.work;
            let base_frags = b.fragments;
            let results: Vec<WorkerResult<()>> = std::thread::scope(|scope| {
                let handles: Vec<_> = chunks
                    .into_iter()
                    .map(|chunk| {
                        let mut local = b.fork();
                        scope.spawn(move || {
                            let mut res = Ok(());
                            for comp in chunk {
                                if let Err(e) =
                                    comp.root
                                        .clip_to_impl(other, &mut local, coplanar_only, false)
                                {
                                    res = Err(e);
                                    break;
                                }
                            }
                            (res, local.work - base_work, local.fragments - base_frags)
                        })
                    })
                    .collect();
                handles
                    .into_iter()
                    .map(|h| h.join().expect("SolidBsp clip_to worker panicked"))
                    .collect()
            });
            for result in results {
                b.merge_worker(result)?;
            }
            return Ok(());
        }
        for comp in active {
            comp.root.clip_to_impl(other, b, coplanar_only, true)?;
        }
        Ok(())
    }
    fn clip_to(&mut self, other: &SolidBsp, b: &mut Budget) -> Result<(), ModelError> {
        self.clip_to_impl(other, b, false)
    }
    fn clip_to_coplanar_only(
        &mut self,
        other: &SolidBsp,
        b: &mut Budget,
    ) -> Result<(), ModelError> {
        self.clip_to_impl(other, b, true)
    }
    fn into_all(self, out: &mut Vec<FastPolygon>) {
        for comp in self.components {
            comp.root.into_all(out);
        }
    }
}
fn uf_find(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}
fn uf_union(parent: &mut [usize], a: usize, b: usize) {
    let ra = uf_find(parent, a);
    let rb = uf_find(parent, b);
    if ra != rb {
        if ra < rb {
            parent[rb] = ra;
        } else {
            parent[ra] = rb;
        }
    }
}
fn plane_from_f32_triangle(p: [[f32; 3]; 3], unit_shift_p: u32) -> Plane {
    if let (Some(p0), Some(p1), Some(p2)) = (
        scaled_dyadic32_i128(p[0][0], unit_shift_p).and_then(|x| {
            scaled_dyadic32_i128(p[0][1], unit_shift_p)
                .and_then(|y| scaled_dyadic32_i128(p[0][2], unit_shift_p).map(|z| [x, y, z]))
        }),
        scaled_dyadic32_i128(p[1][0], unit_shift_p).and_then(|x| {
            scaled_dyadic32_i128(p[1][1], unit_shift_p)
                .and_then(|y| scaled_dyadic32_i128(p[1][2], unit_shift_p).map(|z| [x, y, z]))
        }),
        scaled_dyadic32_i128(p[2][0], unit_shift_p).and_then(|x| {
            scaled_dyadic32_i128(p[2][1], unit_shift_p)
                .and_then(|y| scaled_dyadic32_i128(p[2][2], unit_shift_p).map(|z| [x, y, z]))
        }),
    ) {
        let try_i128 = || -> Option<Plane> {
            let a = [
                p1[0].checked_sub(p0[0])?,
                p1[1].checked_sub(p0[1])?,
                p1[2].checked_sub(p0[2])?,
            ];
            let b = [
                p2[0].checked_sub(p0[0])?,
                p2[1].checked_sub(p0[1])?,
                p2[2].checked_sub(p0[2])?,
            ];
            let nx = a[1]
                .checked_mul(b[2])?
                .checked_sub(a[2].checked_mul(b[1])?)?;
            let ny = a[2]
                .checked_mul(b[0])?
                .checked_sub(a[0].checked_mul(b[2])?)?;
            let nz = a[0]
                .checked_mul(b[1])?
                .checked_sub(a[1].checked_mul(b[0])?)?;
            let w = nx
                .checked_mul(p0[0])?
                .checked_add(ny.checked_mul(p0[1])?)?
                .checked_add(nz.checked_mul(p0[2])?)?;
            Some(Plane::from_i128([nx, ny, nz], w))
        };
        if let Some(plane) = try_i128() {
            return plane;
        }
    }
    let pb = p.map(|pt| pt.map(|v| scaled_dyadic32_big(v, unit_shift_p)));
    let a = std::array::from_fn::<_, 3, _>(|i| &pb[1][i] - &pb[0][i]);
    let b = std::array::from_fn::<_, 3, _>(|i| &pb[2][i] - &pb[0][i]);
    let n = [
        &a[1] * &b[2] - &a[2] * &b[1],
        &a[2] * &b[0] - &a[0] * &b[2],
        &a[0] * &b[1] - &a[1] * &b[0],
    ];
    let w = (0..3).map(|i| &n[i] * &pb[0][i]).sum();
    Plane::new(n, w)
}
fn corner_convex_nonneg(
    p0: [f32; 3],
    p1: [f32; 3],
    p2: [f32; 3],
    first: &Plane,
    unit_shift_p: u32,
) -> bool {
    if let Some((fn_i, _)) = first.i128_plane
        && let (Some(q0), Some(q1), Some(q2)) = (
            scaled_dyadic32_i128(p0[0], unit_shift_p).and_then(|x| {
                scaled_dyadic32_i128(p0[1], unit_shift_p)
                    .and_then(|y| scaled_dyadic32_i128(p0[2], unit_shift_p).map(|z| [x, y, z]))
            }),
            scaled_dyadic32_i128(p1[0], unit_shift_p).and_then(|x| {
                scaled_dyadic32_i128(p1[1], unit_shift_p)
                    .and_then(|y| scaled_dyadic32_i128(p1[2], unit_shift_p).map(|z| [x, y, z]))
            }),
            scaled_dyadic32_i128(p2[0], unit_shift_p).and_then(|x| {
                scaled_dyadic32_i128(p2[1], unit_shift_p)
                    .and_then(|y| scaled_dyadic32_i128(p2[2], unit_shift_p).map(|z| [x, y, z]))
            }),
        )
    {
        let try_i128 = || -> Option<bool> {
            let a = [
                q1[0].checked_sub(q0[0])?,
                q1[1].checked_sub(q0[1])?,
                q1[2].checked_sub(q0[2])?,
            ];
            let b = [
                q2[0].checked_sub(q0[0])?,
                q2[1].checked_sub(q0[1])?,
                q2[2].checked_sub(q0[2])?,
            ];
            let nx = a[1]
                .checked_mul(b[2])?
                .checked_sub(a[2].checked_mul(b[1])?)?;
            let ny = a[2]
                .checked_mul(b[0])?
                .checked_sub(a[0].checked_mul(b[2])?)?;
            let nz = a[0]
                .checked_mul(b[1])?
                .checked_sub(a[1].checked_mul(b[0])?)?;
            let dot = nx
                .checked_mul(fn_i[0])?
                .checked_add(ny.checked_mul(fn_i[1])?)?
                .checked_add(nz.checked_mul(fn_i[2])?)?;
            Some(dot >= 0)
        };
        if let Some(ok) = try_i128() {
            return ok;
        }
    }
    let pb = [p0, p1, p2].map(|pt| pt.map(|v| scaled_dyadic32_big(v, unit_shift_p)));
    let a = std::array::from_fn::<_, 3, _>(|i| &pb[1][i] - &pb[0][i]);
    let b = std::array::from_fn::<_, 3, _>(|i| &pb[2][i] - &pb[0][i]);
    let n = [
        &a[1] * &b[2] - &a[2] * &b[1],
        &a[2] * &b[0] - &a[0] * &b[2],
        &a[0] * &b[1] - &a[1] * &b[0],
    ];
    let dot: BigInt = (0..3).map(|k| &n[k] * &first.n[k]).sum();
    !dot.is_negative()
}
fn input_clusters(
    m: &PolyMesh,
    source: bool,
    require_convex: bool,
    preserve_polygons: bool,
    unit_shift_p: u32,
    unit_shift_uv: u32,
) -> Result<Vec<Cluster>, ModelError> {
    let limit = if require_convex {
        MAX_INPUT_TRIANGLES
    } else {
        MAX_SOURCE_TRIANGLES
    };
    if m.vertices.len() > limit || m.faces.len() > limit {
        return Err(unsupported(
            "Boolean exceeds 256 input vertices/faces for convex operands or 4096 for general solids",
        ));
    }
    if !source {
        validate(m)?;
    }
    if m.faces.is_empty() {
        return Err(unsupported("Boolean requires nonempty closed solids"));
    }
    for f in m.faces.values() {
        if f.quad_diagonal.is_some() {
            return Err(unsupported(
                "Boolean inputs require planar faces, not declared quad surfaces",
            ));
        }
    }
    let mut cached_triangles: Option<HashMap<FaceId, Vec<[usize; 3]>>> = None;
    let mut used_coords: Vec<ExactCoord> = Vec::new();
    if require_convex {
        let mut incidence = HashMap::<[VertexId; 2], usize>::with_capacity(m.faces.len() * 2);
        let mut used_set = HashSet::<VertexId>::with_capacity(m.vertices.len());
        for f in m.faces.values() {
            f.for_each_boundary_edge(|e| {
                *incidence.entry(key(e)).or_insert(0) += 1;
            })?;
            for &vid in &f.vertices {
                if used_set.insert(vid) {
                    used_coords
                        .push(FastV::from_f32(m.vertices[&vid], [0., 0.], unit_shift_p, 0).coord);
                }
            }
        }
        if incidence.values().any(|&n| n != 2) {
            return Err(unsupported("Boolean inputs must be closed solids"));
        }
    } else {
        match super::solid_orientation::certify_and_triangles(m) {
            Ok(tris) => cached_triangles = Some(tris),
            Err(e) if e.to_string().contains("closed two-face edge incidence") => {
                return Err(unsupported("Boolean inputs must be closed solids"));
            }
            Err(e) => return Err(e),
        }
    }
    let face_count = m.faces.len();
    let mut parent: Vec<usize> = (0..face_count).collect();
    let mut vertex_owner: HashMap<VertexId, usize> = HashMap::with_capacity(m.vertices.len());
    let mut per_face: Vec<Vec<FastPolygon>> = Vec::with_capacity(face_count);
    let mut triangle_count = 0;
    for (face_idx, (&id, f)) in m.faces.iter().enumerate() {
        for &vid in &f.vertices {
            if let Some(&first_face) = vertex_owner.get(&vid) {
                uf_union(&mut parent, first_face, face_idx);
            } else {
                vertex_owner.insert(vid, face_idx);
            }
        }
        let triangles = if let Some(cache) = &mut cached_triangles {
            cache.remove(&id).unwrap()
        } else {
            face_triangles(m, f)?
        };
        triangle_count += triangles.len();
        if triangle_count
            > if require_convex {
                MAX_INPUT_TRIANGLES
            } else {
                MAX_SOURCE_TRIANGLES
            }
        {
            return Err(unsupported(
                "Boolean exceeds input triangle budget (256 convex, 4096 general)",
            ));
        }
        let plane_for = |t: [usize; 3]| {
            plane_from_f32_triangle(t.map(|i| m.vertices[&f.vertices[i]]), unit_shift_p)
        };
        let first = plane_for(triangles[0]);
        // Preserve exact planar convex boundaries. Artificial triangle diagonals
        // otherwise create extra rounded vertices that change later clipping planes.
        let polygons = if f.vertices.len() == 3 {
            if preserve_polygons && f.hole_starts.is_empty() {
                vec![vec![0, 1, 2]]
            } else {
                vec![triangles[0].to_vec()]
            }
        } else if preserve_polygons && f.hole_starts.is_empty() {
            let n_verts = f.vertices.len();
            let planar = f.vertices.iter().all(|v| {
                let c = FastV::from_f32(m.vertices[v], [0., 0.], unit_shift_p, 0).coord;
                first.signed_numer(&c).is_zero()
            });
            let convex = planar
                && (0..n_verts).all(|i| {
                    corner_convex_nonneg(
                        m.vertices[&f.vertices[i]],
                        m.vertices[&f.vertices[(i + 1) % n_verts]],
                        m.vertices[&f.vertices[(i + 2) % n_verts]],
                        &first,
                        unit_shift_p,
                    )
                });
            if convex {
                vec![(0..n_verts).collect::<Vec<_>>()]
            } else {
                triangles.into_iter().map(|t| t.to_vec()).collect()
            }
        } else {
            triangles.into_iter().map(|t| t.to_vec()).collect()
        };
        let mut face_polys = Vec::with_capacity(polygons.len());
        for corners in polygons {
            let plane = if f.vertices.len() == 3 {
                first.clone()
            } else if corners.len() == 3 {
                plane_for([corners[0], corners[1], corners[2]])
            } else {
                first.clone()
            };
            if require_convex {
                for coord in &used_coords {
                    if plane.signed_numer(coord).sign_type() == 1 {
                        return Err(unsupported(
                            "Boolean operand/source requires outward-oriented convex solid",
                        ));
                    }
                }
            }
            face_polys.push(FastPolygon::new(
                corners
                    .iter()
                    .map(|&i| {
                        FastV::from_f32(
                            m.vertices[&f.vertices[i]],
                            f.corner_uvs[i],
                            unit_shift_p,
                            unit_shift_uv,
                        )
                    })
                    .collect(),
                plane,
                if source {
                    Origin::Source(id)
                } else {
                    Origin::Operand(id)
                },
                f.material,
                f.shading,
            ));
        }
        per_face.push(face_polys);
    }
    let mut grouped = BTreeMap::<usize, Vec<FastPolygon>>::new();
    for (face_idx, face_polys) in per_face.into_iter().enumerate() {
        let root = uf_find(&mut parent, face_idx);
        grouped.entry(root).or_default().extend(face_polys);
    }
    let mut clusters: Vec<Cluster> = grouped
        .into_values()
        .map(|polygons| {
            let bounds = Bounds64::from_polygons(&polygons);
            Cluster { bounds, polygons }
        })
        .collect();
    // Merge any clusters whose conservative AABBs are not strictly disjoint
    // (guarantees nested cavities/islands always stay with their enclosing shell,
    // while pairwise disjoint shells decompose into independent BSP components).
    let mut merged = true;
    while merged && clusters.len() > 1 {
        merged = false;
        'outer: for i in 0..clusters.len() {
            for j in (i + 1)..clusters.len() {
                if !Bounds64::strictly_disjoint(clusters[i].bounds, clusters[j].bounds) {
                    let other = clusters.remove(j);
                    clusters[i].bounds = Bounds64::union(clusters[i].bounds, other.bounds);
                    clusters[i].polygons.extend(other.polygons);
                    merged = true;
                    break 'outer;
                }
            }
        }
    }
    Ok(clusters)
}
fn input(
    m: &PolyMesh,
    source: bool,
    require_convex: bool,
    preserve_polygons: bool,
    unit_shift_p: u32,
    unit_shift_uv: u32,
) -> Result<Vec<FastPolygon>, ModelError> {
    Ok(input_clusters(
        m,
        source,
        require_convex,
        preserve_polygons,
        unit_shift_p,
        unit_shift_uv,
    )?
    .into_iter()
    .flat_map(|c| c.polygons)
    .collect())
}
enum EdgeDiff {
    I128 {
        pa: [i128; 3],
        da: i128,
        db: i128,
        diff: [i128; 3],
        axis: usize,
    },
    Big {
        pa: [BigInt; 3],
        da: BigInt,
        db: BigInt,
        diff: [BigInt; 3],
        axis: usize,
    },
}
impl EdgeDiff {
    fn new(a: &ExactPoint, b: &ExactPoint) -> Option<Self> {
        if let (ExactPoint::I128 { p: pa, d: da }, ExactPoint::I128 { p: pb, d: db }) = (a, b) {
            let try_i128 = || -> Option<([i128; 3], usize)> {
                let d0 = pb[0]
                    .checked_mul(*da)?
                    .checked_sub(pa[0].checked_mul(*db)?)?;
                let d1 = pb[1]
                    .checked_mul(*da)?
                    .checked_sub(pa[1].checked_mul(*db)?)?;
                let d2 = pb[2]
                    .checked_mul(*da)?
                    .checked_sub(pa[2].checked_mul(*db)?)?;
                let diff = [d0, d1, d2];
                let axis = (0..3).find(|&k| diff[k] != 0)?;
                Some((diff, axis))
            };
            if let Some((diff, axis)) = try_i128() {
                return Some(Self::I128 {
                    pa: *pa,
                    da: *da,
                    db: *db,
                    diff,
                    axis,
                });
            }
        }
        let (pa, da) = match a {
            ExactPoint::I128 { p, d } => (p.map(BigInt::from), BigInt::from(*d)),
            ExactPoint::Big { p, d } => (p.clone(), d.clone()),
        };
        let (pb, db) = match b {
            ExactPoint::I128 { p, d } => (p.map(BigInt::from), BigInt::from(*d)),
            ExactPoint::Big { p, d } => (p.clone(), d.clone()),
        };
        let diff = std::array::from_fn::<_, 3, _>(|k| &pb[k] * &da - &pa[k] * &db);
        let axis = (0..3).find(|&k| !diff[k].is_zero())?;
        Some(Self::Big {
            pa,
            da,
            db,
            diff,
            axis,
        })
    }
    /// Returns `Some(t)` with `0 < t < 1` iff `p` lies strictly inside open segment `(a, b)`.
    fn interior_param(&self, p: &ExactPoint) -> Option<R> {
        if let (
            Self::I128 {
                pa,
                da,
                db,
                diff,
                axis,
            },
            ExactPoint::I128 { p: pp, d: dp },
        ) = (self, p)
        {
            let try_i128 = || -> Option<Option<(i128, i128)>> {
                let dap_axis = pp[*axis]
                    .checked_mul(*da)?
                    .checked_sub(pa[*axis].checked_mul(*dp)?)?;
                let mut t_num = dap_axis.checked_mul(*db)?;
                let mut t_den = diff[*axis].checked_mul(*dp)?;
                if t_den < 0 {
                    t_num = t_num.checked_neg()?;
                    t_den = t_den.checked_neg()?;
                }
                if t_num <= 0 || t_num >= t_den {
                    return Some(None);
                }
                for k in 0..3 {
                    if k == *axis {
                        continue;
                    }
                    let dap_k = pp[k]
                        .checked_mul(*da)?
                        .checked_sub(pa[k].checked_mul(*dp)?)?;
                    let lhs = dap_k.checked_mul(diff[*axis])?;
                    let rhs = dap_axis.checked_mul(diff[k])?;
                    if lhs != rhs {
                        return Some(None);
                    }
                }
                Some(Some((t_num, t_den)))
            };
            if let Some(res) = try_i128() {
                return res.map(|(tn, td)| R::new(BigInt::from(tn), BigInt::from(td)));
            }
        }
        let (pa, da, db, diff, axis) = match self {
            Self::I128 {
                pa,
                da,
                db,
                diff,
                axis,
            } => (
                pa.map(BigInt::from),
                BigInt::from(*da),
                BigInt::from(*db),
                diff.map(BigInt::from),
                *axis,
            ),
            Self::Big {
                pa,
                da,
                db,
                diff,
                axis,
            } => (pa.clone(), da.clone(), db.clone(), diff.clone(), *axis),
        };
        let (pp, dp) = match p {
            ExactPoint::I128 { p, d } => (p.map(BigInt::from), BigInt::from(*d)),
            ExactPoint::Big { p, d } => (p.clone(), d.clone()),
        };
        let dap_axis = &pp[axis] * &da - &pa[axis] * &dp;
        let mut t_num = &dap_axis * &db;
        let mut t_den = &diff[axis] * &dp;
        if t_den.is_negative() {
            t_num = -t_num;
            t_den = -t_den;
        }
        if !t_num.is_positive() || t_num >= t_den {
            return None;
        }
        for k in 0..3 {
            if k == axis {
                continue;
            }
            let dap_k = &pp[k] * &da - &pa[k] * &dp;
            if &dap_k * &diff[axis] != &dap_axis * &diff[k] {
                return None;
            }
        }
        Some(R::new(t_num, t_den))
    }
    /// Returns `true` iff `p` lies on closed segment `[a, b]` (`0 <= t <= 1`).
    fn contains_closed(&self, p: &ExactPoint) -> bool {
        if let (
            Self::I128 {
                pa,
                da,
                db,
                diff,
                axis,
            },
            ExactPoint::I128 { p: pp, d: dp },
        ) = (self, p)
        {
            let try_i128 = || -> Option<bool> {
                let dap_axis = pp[*axis]
                    .checked_mul(*da)?
                    .checked_sub(pa[*axis].checked_mul(*dp)?)?;
                let mut t_num = dap_axis.checked_mul(*db)?;
                let mut t_den = diff[*axis].checked_mul(*dp)?;
                if t_den < 0 {
                    t_num = t_num.checked_neg()?;
                    t_den = t_den.checked_neg()?;
                }
                if t_num < 0 || t_num > t_den {
                    return Some(false);
                }
                for k in 0..3 {
                    if k == *axis {
                        continue;
                    }
                    let dap_k = pp[k]
                        .checked_mul(*da)?
                        .checked_sub(pa[k].checked_mul(*dp)?)?;
                    let lhs = dap_k.checked_mul(diff[*axis])?;
                    let rhs = dap_axis.checked_mul(diff[k])?;
                    if lhs != rhs {
                        return Some(false);
                    }
                }
                Some(true)
            };
            if let Some(res) = try_i128() {
                return res;
            }
        }
        let (pa, da, db, diff, axis) = match self {
            Self::I128 {
                pa,
                da,
                db,
                diff,
                axis,
            } => (
                pa.map(BigInt::from),
                BigInt::from(*da),
                BigInt::from(*db),
                diff.map(BigInt::from),
                *axis,
            ),
            Self::Big {
                pa,
                da,
                db,
                diff,
                axis,
            } => (pa.clone(), da.clone(), db.clone(), diff.clone(), *axis),
        };
        let (pp, dp) = match p {
            ExactPoint::I128 { p, d } => (p.map(BigInt::from), BigInt::from(*d)),
            ExactPoint::Big { p, d } => (p.clone(), d.clone()),
        };
        let dap_axis = &pp[axis] * &da - &pa[axis] * &dp;
        let mut t_num = &dap_axis * &db;
        let mut t_den = &diff[axis] * &dp;
        if t_den.is_negative() {
            t_num = -t_num;
            t_den = -t_den;
        }
        if t_num.is_negative() || t_num > t_den {
            return false;
        }
        for k in 0..3 {
            if k == axis {
                continue;
            }
            let dap_k = &pp[k] * &da - &pa[k] * &dp;
            if &dap_k * &diff[axis] != &dap_axis * &diff[k] {
                return false;
            }
        }
        true
    }
}
fn interpolate_uv_vertex(
    point: &ExactPoint,
    a: &FastV,
    b: &FastV,
    t: &R,
) -> Result<FastV, ModelError> {
    let tn = t.numer();
    let td = t.denom();
    let omt = td - tn;
    let (_, ua, da) = a.coord.to_big_parts();
    let (_, ub, db) = b.coord.to_big_parts();
    let mut uv_den = &da * &db * td;
    let mut uv_num = std::array::from_fn::<_, 2, _>(|k| &omt * &ua[k] * &db + tn * &ub[k] * &da);
    let mut min_tz = uv_den.trailing_zeros().unwrap_or(0);
    if min_tz > 0 {
        for c in &uv_num {
            if let Some(tz) = c.trailing_zeros() {
                min_tz = min_tz.min(tz);
                if min_tz == 0 {
                    break;
                }
            }
        }
        if min_tz > 0 {
            let shift = min_tz as usize;
            uv_den >>= shift;
            uv_num[0] >>= shift;
            uv_num[1] >>= shift;
        }
    }
    if !uv_den.is_one() {
        let mut g = uv_den.clone();
        for c in &uv_num {
            if g.is_one() {
                break;
            }
            if !c.is_zero() {
                g = gcd_bigint(&g, c);
            }
        }
        if !g.is_one() {
            uv_den /= &g;
            uv_num[0] /= &g;
            uv_num[1] /= &g;
        }
    }
    let uv_ok = |c: &BigInt, d: &BigInt| -> bool {
        if c.is_zero() || (c.bits() <= 4096 && d.bits() <= 4096) {
            return true;
        }
        let g = gcd_bigint(c, d);
        if g.is_one() {
            false
        } else {
            (c / &g).bits() <= 4096 && (d / &g).bits() <= 4096
        }
    };
    if !uv_ok(&uv_num[0], &uv_den) || !uv_ok(&uv_num[1], &uv_den) {
        return Err(unsupported(
            "Boolean conforming UV exceeds exact rational bit budget",
        ));
    }
    Ok(FastV::from_point_and_uv(point, uv_num, uv_den))
}
fn uv_matches_affine(a: &FastV, b: &FastV, c: &FastV, t: &R) -> bool {
    let tn = t.numer();
    let td = t.denom();
    let omt = td - tn;
    let (_, ua, da) = a.coord.to_big_parts();
    let (_, ub, db) = b.coord.to_big_parts();
    let (_, uc, dc) = c.coord.to_big_parts();
    let rhs_scale = &da * &dc * td;
    (0..2).all(|k| (&omt * &ua[k] * &dc + tn * &uc[k] * &da) * &db == &ub[k] * &rhs_scale)
}
type PointEntry = (ExactPoint, Option<[f64; 3]>, Option<Bounds64>);
type EdgeSplits = Vec<(R, usize)>;
fn find_edge_splits(
    lo_id: usize,
    hi_id: usize,
    points: &[PointEntry],
    bounded_indices: &[usize],
    axes_index: &[Vec<(usize, f64, f64)>; 3],
    unbounded: &[usize],
    budget: &mut Budget,
) -> Result<EdgeSplits, ModelError> {
    let (a_pt, af, ab) = &points[lo_id];
    let (b_pt, bf, bb) = &points[hi_id];
    let edge_bounds = Bounds64::union(*ab, *bb);
    let mut edge_diff: Option<EdgeDiff> = None;
    let mut added: Vec<(R, usize)> = Vec::new();
    let mut test_candidate = |p_idx: usize, budget: &mut Budget| -> Result<(), ModelError> {
        if p_idx == lo_id || p_idx == hi_id {
            return Ok(());
        }
        budget.tick()?;
        let (p_pt, pf, pb) = &points[p_idx];
        if let (Some(pb), Some(eb)) = (*pb, edge_bounds)
            && Bounds64::strictly_disjoint(Some(pb), Some(eb))
        {
            return Ok(());
        }
        if let (Some(af), Some(bf), Some(pf)) = (*af, *bf, *pf)
            && definitely_not_collinear_f64(af, bf, pf)
        {
            return Ok(());
        }
        let diff = edge_diff.get_or_insert_with(|| {
            EdgeDiff::new(a_pt, b_pt).expect("distinct endpoints have nonzero edge diff")
        });
        if let Some(t) = diff.interior_param(p_pt) {
            added.push((t, p_idx));
        }
        Ok(())
    };
    if let Some(eb) = edge_bounds {
        let mut best_axis = 0usize;
        let mut best_lo = 0usize;
        let mut best_hi = 0usize;
        let mut best_count = usize::MAX;
        for (k, entries) in axes_index.iter().enumerate() {
            let lo_idx = entries.partition_point(|e| e.2 < eb.lo[k]);
            let hi_idx = entries.partition_point(|e| e.1 <= eb.hi[k]);
            let count = hi_idx.saturating_sub(lo_idx);
            if count < best_count {
                best_axis = k;
                best_lo = lo_idx;
                best_hi = hi_idx;
                best_count = count;
            }
        }
        if best_lo < best_hi {
            for &(p_idx, _, _) in &axes_index[best_axis][best_lo..best_hi] {
                test_candidate(p_idx, budget)?;
            }
        }
    } else {
        for &p_idx in bounded_indices {
            test_candidate(p_idx, budget)?;
        }
    }
    for &p_idx in unbounded {
        test_candidate(p_idx, budget)?;
    }
    added.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(added)
}
fn conform(polygons: &mut [FastPolygon], budget: &mut Budget) -> Result<(), ModelError> {
    let mut point_id_map: HashMap<ExactPoint, usize> = HashMap::new();
    let mut points: Vec<PointEntry> = Vec::new();
    let mut poly_pids: Vec<Vec<usize>> = Vec::with_capacity(polygons.len());
    for p in polygons.iter() {
        let mut pids = Vec::with_capacity(p.v.len());
        for v in &p.v {
            let key = v.position_key();
            let id = match point_id_map.entry(key) {
                std::collections::hash_map::Entry::Occupied(e) => *e.get(),
                std::collections::hash_map::Entry::Vacant(e) => {
                    let id = points.len();
                    let b = Bounds64::from_vertex(v);
                    points.push((e.key().clone(), v.approx_f64, b));
                    e.insert(id);
                    id
                }
            };
            pids.push(id);
        }
        poly_pids.push(pids);
    }
    if points.len() > MAX_OUTPUT_POLYGONS {
        return Err(unsupported("Boolean exceeds 8192 exact output vertices"));
    }
    let mut bounded_indices: Vec<usize> = Vec::with_capacity(points.len());
    let mut unbounded: Vec<usize> = Vec::new();
    for (idx, (_, _, b)) in points.iter().enumerate() {
        if b.is_some() {
            bounded_indices.push(idx);
        } else {
            unbounded.push(idx);
        }
    }
    // Sorted interval index on each axis: (global_point_idx, lo[axis], prefix_max_hi[axis]).
    let axes_index: [Vec<(usize, f64, f64)>; 3] = std::array::from_fn(|axis| {
        let mut entries: Vec<(usize, f64, f64)> = bounded_indices
            .iter()
            .map(|&idx| {
                let b = points[idx].2.unwrap();
                (idx, b.lo[axis], b.hi[axis])
            })
            .collect();
        entries.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
        let mut running_hi = f64::NEG_INFINITY;
        for entry in &mut entries {
            running_hi = running_hi.max(entry.2);
            entry.2 = running_hi;
        }
        entries
    });
    // Collect unique unordered non-degenerate edges in deterministic polygon order.
    let mut edge_map: HashMap<(usize, usize), usize> = HashMap::new();
    let mut unique_edges: Vec<(usize, usize)> = Vec::new();
    for pids in &poly_pids {
        let n = pids.len();
        for i in 0..n {
            let a_id = pids[i];
            let b_id = pids[(i + 1) % n];
            if a_id == b_id {
                continue;
            }
            let key = (a_id.min(b_id), a_id.max(b_id));
            if let std::collections::hash_map::Entry::Vacant(e) = edge_map.entry(key) {
                e.insert(unique_edges.len());
                unique_edges.push(key);
            }
        }
    }
    let workers = max_workers();
    let edge_splits: Vec<EdgeSplits> =
        if workers > 1 && polygons.len() >= 64 && unique_edges.len() >= 16 {
            let num_chunks = workers.min(unique_edges.len() / 4).max(1);
            let chunk_size = unique_edges.len().div_ceil(num_chunks);
            let base_work = budget.work;
            let base_frags = budget.fragments;
            let results: Vec<WorkerResult<Vec<EdgeSplits>>> = std::thread::scope(|scope| {
                let handles: Vec<_> = unique_edges
                    .chunks(chunk_size)
                    .map(|chunk| {
                        let mut local = budget.fork();
                        let pts = &points;
                        let b_idx = &bounded_indices;
                        let a_idx = &axes_index;
                        let unb = &unbounded;
                        scope.spawn(move || {
                            let mut out = Vec::with_capacity(chunk.len());
                            for &(lo, hi) in chunk {
                                match find_edge_splits(lo, hi, pts, b_idx, a_idx, unb, &mut local) {
                                    Ok(s) => out.push(s),
                                    Err(e) => {
                                        return (
                                            Err(e),
                                            local.work - base_work,
                                            local.fragments - base_frags,
                                        );
                                    }
                                }
                            }
                            (
                                Ok(out),
                                local.work - base_work,
                                local.fragments - base_frags,
                            )
                        })
                    })
                    .collect();
                handles
                    .into_iter()
                    .map(|h| h.join().expect("conform worker panicked"))
                    .collect()
            });
            let mut all_splits = Vec::with_capacity(unique_edges.len());
            for result in results {
                all_splits.extend(budget.merge_worker(result)?);
            }
            all_splits
        } else {
            let mut all_splits = Vec::with_capacity(unique_edges.len());
            for &(lo, hi) in &unique_edges {
                all_splits.push(find_edge_splits(
                    lo,
                    hi,
                    &points,
                    &bounded_indices,
                    &axes_index,
                    &unbounded,
                    budget,
                )?);
            }
            all_splits
        };
    let one = R::one();
    for (polygon, pids) in polygons.iter_mut().zip(&poly_pids) {
        let n = pids.len();
        let mut needs_rebuild = false;
        for i in 0..n {
            let a_id = pids[i];
            let b_id = pids[(i + 1) % n];
            if a_id == b_id {
                needs_rebuild = true;
                continue;
            }
            budget.tick()?;
            let e_idx = edge_map[&(a_id.min(b_id), a_id.max(b_id))];
            if !edge_splits[e_idx].is_empty() {
                needs_rebuild = true;
            }
        }
        if !needs_rebuild {
            if polygon.v.len() > 64 {
                return Err(unsupported(
                    "Boolean conforming face exceeds 64 boundary corners",
                ));
            }
            continue;
        }
        let mut vertices = Vec::with_capacity(n + 4);
        for i in 0..n {
            let a_id = pids[i];
            let b_id = pids[(i + 1) % n];
            if a_id == b_id {
                continue;
            }
            let a = &polygon.v[i];
            let b = &polygon.v[(i + 1) % n];
            vertices.push(a.clone());
            let e_idx = edge_map[&(a_id.min(b_id), a_id.max(b_id))];
            let splits = &edge_splits[e_idx];
            if !splits.is_empty() {
                if a_id < b_id {
                    for (t, p_idx) in splits {
                        vertices.push(interpolate_uv_vertex(&points[*p_idx].0, a, b, t)?);
                    }
                } else {
                    for (t_fwd, p_idx) in splits.iter().rev() {
                        let t = &one - t_fwd;
                        vertices.push(interpolate_uv_vertex(&points[*p_idx].0, a, b, &t)?);
                    }
                }
            }
        }
        if vertices.len() > 64 {
            return Err(unsupported(
                "Boolean conforming face exceeds 64 boundary corners",
            ));
        }
        polygon.v = vertices;
    }
    Ok(())
}
/// Verify that a rounded `f32` polygon ring matches `validation::face_projection`
/// and `profile::check`: non-degenerate outward planar normal, nonzero projected area,
/// no duplicate rounded 3D or 2D vertices, no crossing or touching non-adjacent edges,
/// and a non-degenerate extreme corner.
fn points_are_simple_rounded(pts: &[[f32; 3]], plane: &Plane) -> bool {
    let n = pts.len();
    if n < 3 {
        return false;
    }
    let origin = pts[0];
    let mut normal = [0.0f64; 3];
    for i in 1..n - 1 {
        let n_vec = cross(sub(pts[i], origin), sub(pts[i + 1], origin));
        for k in 0..3 {
            normal[k] += n_vec[k];
        }
    }
    let length = dot(normal, normal).sqrt();
    if length == 0. || !length.is_finite() {
        return false;
    }
    normal = normal.map(|x| x / length);
    if plane.approx_ok {
        let d = dot(normal, plane.n_f64);
        if d.is_finite() && d <= 0. {
            return false;
        }
    }
    let extent = pts
        .iter()
        .map(|&pt| dot(sub(pt, origin), sub(pt, origin)).sqrt())
        .fold(0.0f64, f64::max);
    let planarity_limit = extent.max(1e-20) * 1e-5;
    if pts
        .iter()
        .any(|&pt| dot(sub(pt, origin), normal).abs() > planarity_limit)
    {
        return false;
    }
    let drop = (0..3)
        .max_by(|&a, &b| normal[a].abs().total_cmp(&normal[b].abs()))
        .unwrap();
    let axes = match drop {
        0 => [1, 2],
        1 => [2, 0],
        _ => [0, 1],
    };
    let mut proj_stack = [[0.0f32; 2]; 64];
    let mut proj_heap = Vec::new();
    let projected: &mut [[f32; 2]] = if n <= 64 {
        &mut proj_stack[..n]
    } else {
        proj_heap.resize(n, [0.0f32; 2]);
        &mut proj_heap
    };
    for (dst, &pt) in projected.iter_mut().zip(pts.iter()) {
        *dst = [pt[axes[0]], pt[axes[1]]];
    }
    let mut area = 0.0f64;
    let o0 = f64::from(projected[0][0]);
    let o1 = f64::from(projected[0][1]);
    for i in 0..n {
        let a = projected[i];
        let b = projected[(i + 1) % n];
        area += (f64::from(a[0]) - o0) * (f64::from(b[1]) - o1)
            - (f64::from(a[1]) - o1) * (f64::from(b[0]) - o0);
    }
    if area == 0. || !area.is_finite() {
        return false;
    }
    for i in 0..n {
        let bi = pts[i].map(f32::to_bits);
        let pi = projected[i];
        for j in (i + 1)..n {
            if bi == pts[j].map(f32::to_bits) || pi == projected[j] {
                return false;
            }
        }
    }
    for i in 0..n {
        let j = (i + 1) % n;
        let pi = projected[i];
        let pj = projected[j];
        if pi == pj {
            return false;
        }
        let ix0 = pi[0].min(pj[0]);
        let ix1 = pi[0].max(pj[0]);
        let iy0 = pi[1].min(pj[1]);
        let iy1 = pi[1].max(pj[1]);
        for a in (i + 1)..n {
            let b = (a + 1) % n;
            if a == j || b == i {
                continue;
            }
            let pa = projected[a];
            let pb = projected[b];
            if ix1 < pa[0].min(pb[0])
                || pa[0].max(pb[0]) < ix0
                || iy1 < pa[1].min(pb[1])
                || pa[1].max(pb[1]) < iy0
            {
                continue;
            }
            if intersect(pi, pj, pa, pb) {
                return false;
            }
        }
    }
    let ext = (0..n)
        .min_by(|&a, &b| {
            if projected[a][0] == projected[b][0] {
                projected[a][1].total_cmp(&projected[b][1])
            } else {
                projected[a][0].total_cmp(&projected[b][0])
            }
        })
        .unwrap();
    let prev = if ext == 0 { n - 1 } else { ext - 1 };
    let next = if ext + 1 == n { 0 } else { ext + 1 };
    if orient(projected[prev], projected[ext], projected[next]) == 0 {
        return false;
    }
    if n == 3 {
        let o = orient(projected[0], projected[1], projected[2]);
        if (area > 0. && o <= 0) || (area < 0. && o >= 0) {
            return false;
        }
    }
    true
}

fn ring_is_simple_rounded(ring: &[FastV], plane: &Plane, unit_shift_p: u32) -> bool {
    let n = ring.len();
    if n < 3 {
        return false;
    }
    if n <= 64 {
        let mut pts = [[0.0f32; 3]; 64];
        for (dst, v) in pts[..n].iter_mut().zip(ring.iter()) {
            let Ok(p) = v.rounded_p(unit_shift_p) else {
                return false;
            };
            *dst = p;
        }
        points_are_simple_rounded(&pts[..n], plane)
    } else {
        let mut pts = Vec::with_capacity(n);
        for v in ring {
            let Ok(p) = v.rounded_p(unit_shift_p) else {
                return false;
            };
            pts.push(p);
        }
        points_are_simple_rounded(&pts, plane)
    }
}

/// Exact sign (+1, 0, -1) of `cross(b - a, c - a) · plane.n` in rational coordinates.
fn exact_turn_sign(a: &ExactCoord, b: &ExactCoord, c: &ExactCoord, plane: &Plane) -> i8 {
    let (pa, _, da) = a.to_big_parts();
    let (pb, _, db) = b.to_big_parts();
    let (pc, _, dc) = c.to_big_parts();
    let u = std::array::from_fn::<_, 3, _>(|k| &pb[k] * &da - &pa[k] * &db);
    let v = std::array::from_fn::<_, 3, _>(|k| &pc[k] * &da - &pa[k] * &dc);
    let cx = &u[1] * &v[2] - &u[2] * &v[1];
    let cy = &u[2] * &v[0] - &u[0] * &v[2];
    let cz = &u[0] * &v[1] - &u[1] * &v[0];
    let d = &cx * &plane.n[0] + &cy * &plane.n[1] + &cz * &plane.n[2];
    if d.is_positive() {
        1
    } else if d.is_negative() {
        -1
    } else {
        0
    }
}

/// Split an exact-convex `>3`-vertex polygon (possibly with collinear T-junction
/// vertices along its sides) into exact triangles along strictly interior diagonals.
fn split_convex_polygon_to_triangles(
    polygon: &FastPolygon,
    unit_shift_p: u32,
    budget: &mut Budget,
) -> Result<Option<Vec<FastPolygon>>, ModelError> {
    let n = polygon.v.len();
    if n <= 3 {
        return Ok(None);
    }
    for i in 0..n {
        budget.tick()?;
        let prev = (i + n - 1) % n;
        let next = (i + 1) % n;
        if exact_turn_sign(
            &polygon.v[prev].coord,
            &polygon.v[i].coord,
            &polygon.v[next].coord,
            &polygon.plane,
        ) < 0
        {
            return Ok(None);
        }
    }
    let mut verts = polygon.v.clone();
    let mut rounded_pts: Option<Vec<[f32; 3]>> = polygon
        .v
        .iter()
        .map(|v| v.rounded_p(unit_shift_p).ok())
        .collect();
    let mut out = Vec::with_capacity(n - 2);
    while verts.len() > 3 {
        let m = verts.len();
        let mut chosen_good: Option<usize> = None;
        let mut chosen_any: Option<usize> = None;
        for i in 0..m {
            budget.tick()?;
            let prev = (i + m - 1) % m;
            let next = (i + 1) % m;
            if exact_turn_sign(
                &verts[prev].coord,
                &verts[i].coord,
                &verts[next].coord,
                &polygon.plane,
            ) <= 0
            {
                continue;
            }
            let valid_diag = (0..m).all(|k| {
                k == prev
                    || k == i
                    || k == next
                    || exact_turn_sign(
                        &verts[prev].coord,
                        &verts[next].coord,
                        &verts[k].coord,
                        &polygon.plane,
                    ) > 0
            });
            if !valid_diag {
                continue;
            }
            if chosen_any.is_none() {
                chosen_any = Some(i);
            }
            if let Some(pts) = &rounded_pts {
                let ear_ok = if m == 4 {
                    let opp = (i + 2) % 4;
                    points_are_simple_rounded(&[pts[prev], pts[i], pts[next]], &polygon.plane)
                        && points_are_simple_rounded(
                            &[pts[prev], pts[next], pts[opp]],
                            &polygon.plane,
                        )
                } else {
                    points_are_simple_rounded(&[pts[prev], pts[i], pts[next]], &polygon.plane)
                };
                if ear_ok {
                    chosen_good = Some(i);
                    break;
                }
            }
        }
        let Some(ear) = chosen_good.or(chosen_any) else {
            return Ok(None);
        };
        let prev = (ear + m - 1) % m;
        let next = (ear + 1) % m;
        out.push(FastPolygon::with_coplanar_hit(
            vec![verts[prev].clone(), verts[ear].clone(), verts[next].clone()],
            polygon.plane.clone(),
            polygon.origin,
            polygon.material,
            polygon.shading,
            polygon.coplanar_hit,
        ));
        verts.remove(ear);
        if let Some(pts) = &mut rounded_pts {
            pts.remove(ear);
        }
    }
    if verts.len() != 3
        || exact_turn_sign(
            &verts[0].coord,
            &verts[1].coord,
            &verts[2].coord,
            &polygon.plane,
        ) <= 0
    {
        return Ok(None);
    }
    out.push(FastPolygon::with_coplanar_hit(
        verts,
        polygon.plane.clone(),
        polygon.origin,
        polygon.material,
        polygon.shading,
        polygon.coplanar_hit,
    ));
    Ok(Some(out))
}

fn split_non_simple_convex_polygons(
    polygons: &mut Vec<FastPolygon>,
    unit_shift_p: u32,
    budget: &mut Budget,
) -> Result<bool, ModelError> {
    let mut changed = false;
    let mut next = Vec::with_capacity(polygons.len());
    for p in std::mem::take(polygons) {
        if p.v.len() > 3
            && !ring_is_simple_rounded(&p.v, &p.plane, unit_shift_p)
            && let Some(tris) = split_convex_polygon_to_triangles(&p, unit_shift_p, budget)?
        {
            if next.len() + tris.len() > MAX_OUTPUT_POLYGONS {
                return Err(unsupported("Boolean exceeds 8192 output polygons"));
            }
            next.extend(tris);
            changed = true;
            continue;
        }
        next.push(p);
    }
    *polygons = next;
    Ok(changed)
}

fn triangulate_all_convex_polygons(
    polygons: &mut Vec<FastPolygon>,
    unit_shift_p: u32,
    budget: &mut Budget,
) -> Result<bool, ModelError> {
    let mut changed = false;
    let mut next = Vec::with_capacity(polygons.len());
    for p in std::mem::take(polygons) {
        if p.v.len() > 3
            && let Some(tris) = split_convex_polygon_to_triangles(&p, unit_shift_p, budget)?
        {
            if next.len() + tris.len() > MAX_OUTPUT_POLYGONS {
                return Err(unsupported("Boolean exceeds 8192 output polygons"));
            }
            next.extend(tris);
            changed = true;
            continue;
        }
        next.push(p);
    }
    *polygons = next;
    Ok(changed)
}

/// Remove artificial BSP partitions on the same authored face before rounding.
/// This is an exact boundary union: no positions move, no cross-origin/attribute
/// seams merge, and unions with multiple loops, branching boundaries, or non-simple
/// rounded loops stay split.
fn reconstruct_planar(
    polygons: &mut Vec<FastPolygon>,
    authored: &HashSet<ExactPoint>,
    unit_shift_p: u32,
    budget: &mut Budget,
) -> Result<(), ModelError> {
    // Deduplicate unique points via HashMap, then sort in canonical ascending exact order
    // so usize IDs preserve exact lexicographical ordering for deterministic loop start choice.
    let mut unique_map: HashMap<ExactPoint, Option<[f64; 3]>> = HashMap::new();
    for p in polygons.iter() {
        for v in &p.v {
            unique_map.entry(v.position_key()).or_insert(v.approx_f64);
        }
    }
    let mut point_table: Vec<(ExactPoint, Option<[f64; 3]>)> = unique_map.into_iter().collect();
    point_table.sort_by(|a, b| cmp_exact_point_with_approx(&a.0, a.1, &b.0, b.1));
    let point_id: HashMap<&ExactPoint, usize> = point_table
        .iter()
        .enumerate()
        .map(|(i, (p, _))| (p, i))
        .collect();
    let mut poly_ids: Vec<Vec<usize>> = polygons
        .iter()
        .map(|p| p.v.iter().map(|v| point_id[&v.position_key()]).collect())
        .collect();
    let same_group = |x: &FastPolygon, y: &FastPolygon| {
        x.origin == y.origin && x.material == y.material && x.shading == y.shading
    };
    let mut alive = vec![true; polygons.len()];
    let mut owners =
        HashMap::<(usize, usize), usize>::with_capacity(poly_ids.iter().map(Vec::len).sum());
    let mut candidates = BTreeSet::<(usize, usize)>::new();
    for (i, ids) in poly_ids.iter().enumerate() {
        let n = ids.len();
        for k in 0..n {
            budget.tick()?;
            let u = ids[k];
            let v = ids[(k + 1) % n];
            if let Some(&j) = owners.get(&(v, u))
                && same_group(&polygons[j], &polygons[i])
            {
                candidates.insert((j.min(i), j.max(i)));
            }
            owners.insert((u, v), i);
        }
    }
    while let Some((a, b)) = candidates.pop_first() {
        if !alive[a] || !alive[b] {
            continue;
        }
        budget.tick()?;
        let x = &polygons[a];
        let y = &polygons[b];
        if !same_group(x, y) {
            continue;
        }
        let coplanar_same_dir = if x.plane.same_exact(&y.plane) {
            true
        } else {
            !(x.plane.approx_ok
                && y.v.iter().any(|v| {
                    v.approx_f64
                        .is_some_and(|pf| x.plane.certified_sign_f64(pf) != 0)
                }))
                && y.v.iter().all(|v| x.plane.signed_numer(&v.coord).is_zero())
                && x.plane.dot_normal_positive(&y.plane)
        };
        if !coplanar_same_dir {
            continue;
        }
        let mut edges = HashMap::<(usize, usize), &FastV>::new();
        let mut uvs = HashMap::<usize, &FastV>::new();
        let mut compatible = true;
        for (p, ids) in [(x, &poly_ids[a]), (y, &poly_ids[b])] {
            let n = p.v.len();
            for i in 0..n {
                let v_id = ids[i];
                let w_id = ids[(i + 1) % n];
                let v = &p.v[i];
                if uvs
                    .insert(v_id, v)
                    .is_some_and(|old| !old.coord.same_uv(&v.coord))
                {
                    compatible = false;
                }
                if edges.remove(&(w_id, v_id)).is_none() && edges.insert((v_id, w_id), v).is_some()
                {
                    compatible = false;
                }
            }
        }
        if !compatible || edges.len() < 3 || edges.len() > 64 {
            continue;
        }
        let mut next = BTreeMap::<usize, (usize, &FastV)>::new();
        for (&(p_id, q_id), &v) in &edges {
            if next.insert(p_id, (q_id, v)).is_some() {
                compatible = false;
            }
        }
        if !compatible {
            continue;
        }
        let start = *next.first_key_value().unwrap().0;
        let mut cursor = start;
        let mut ring = Vec::with_capacity(next.len());
        let mut ring_ids = Vec::with_capacity(next.len());
        while let Some((q, v)) = next.remove(&cursor) {
            ring.push(v.clone());
            ring_ids.push(cursor);
            cursor = q;
        }
        if cursor != start || !next.is_empty() {
            continue;
        }
        if !ring_is_simple_rounded(&ring, &x.plane, unit_shift_p) {
            continue;
        }
        let polygon = FastPolygon::new(ring, x.plane.clone(), x.origin, x.material, x.shading);
        for slot in [a, b] {
            let ids = &poly_ids[slot];
            let n = ids.len();
            for k in 0..n {
                let edge = (ids[k], ids[(k + 1) % n]);
                if owners.get(&edge) == Some(&slot) {
                    owners.remove(&edge);
                }
            }
        }
        alive[b] = false;
        polygons[a] = polygon;
        poly_ids[a] = ring_ids;
        let ids_a = &poly_ids[a];
        let n = ids_a.len();
        for k in 0..n {
            let u = ids_a[k];
            let v = ids_a[(k + 1) % n];
            if let Some(&other) = owners.get(&(v, u))
                && alive[other]
                && other != a
                && same_group(&polygons[a], &polygons[other])
            {
                candidates.insert((a.min(other), a.max(other)));
            }
            owners.insert((u, v), a);
        }
    }
    let mut write = 0usize;
    for (read, &is_alive) in alive.iter().enumerate() {
        if is_alive {
            if write != read {
                polygons.swap(write, read);
            }
            write += 1;
        }
    }
    polygons.truncate(write);
    // Remove exact, UV-affine subdivisions. A final conformity pass restores
    // any point still required by a neighboring boundary.
    for p in polygons {
        loop {
            for _ in &p.v {
                budget.tick()?;
            }
            let n = p.v.len();
            if n <= 3 {
                break;
            }
            let mut rounded_pts: Option<Option<Vec<[f32; 3]>>> = None;
            let mut candidate_pts = Vec::new();
            let removable = (0..n).find(|&i| {
                let prev = (i + n - 1) % n;
                let next = (i + 1) % n;
                let a = &p.v[prev];
                let b = &p.v[i];
                let c = &p.v[next];
                let b_key = b.position_key();
                if authored.contains(&b_key) {
                    return false;
                }
                if let (Some(af), Some(bf), Some(cf)) = (a.approx_f64, b.approx_f64, c.approx_f64)
                    && definitely_not_collinear_f64(af, cf, bf)
                {
                    return false;
                }
                let a_key = a.position_key();
                let c_key = c.position_key();
                let Some(diff) = EdgeDiff::new(&a_key, &c_key) else {
                    return false;
                };
                let Some(t) = diff.interior_param(&b_key) else {
                    return false;
                };
                if !uv_matches_affine(a, b, c, &t) {
                    return false;
                }
                let pts_opt = rounded_pts.get_or_insert_with(|| {
                    p.v.iter().map(|v| v.rounded_p(unit_shift_p).ok()).collect()
                });
                let Some(pts) = pts_opt.as_ref() else {
                    return false;
                };
                candidate_pts.clear();
                candidate_pts.extend_from_slice(&pts[..i]);
                candidate_pts.extend_from_slice(&pts[i + 1..]);
                points_are_simple_rounded(&candidate_pts, &p.plane)
            });
            if let Some(i) = removable {
                p.v.remove(i);
            } else {
                break;
            }
        }
    }
    Ok(())
}

/// Fast HashMap/HashSet check for whether any two distinct exact vertices collide
/// under f32 rounding (also validates all vertices round to finite f32).
fn has_f32_collision(polygons: &[FastPolygon], unit_shift_p: u32) -> Result<bool, ModelError> {
    let mut seen_exact: HashSet<ExactPoint> = HashSet::new();
    let mut seen_bits: HashMap<[u32; 3], ExactPoint> = HashMap::new();
    for poly in polygons {
        for v in &poly.v {
            let key = v.position_key();
            if seen_exact.insert(key.clone()) {
                let pos = v.rounded_p(unit_shift_p)?;
                let bits = pos.map(f32::to_bits);
                if seen_bits.insert(bits, key).is_some() {
                    return Ok(true);
                }
            }
        }
    }
    Ok(false)
}

/// A represented-coordinate quotient requires connected vertex groups with local
/// Euler value one, unchanged component Euler characteristics, and closed edges.
/// This adds no displacement beyond ordinary f32 rounding and never epsilon-welds.
fn coalesce_rounding(
    polygons: &mut Vec<FastPolygon>,
    unit_shift_p: u32,
) -> Result<usize, ModelError> {
    if !has_f32_collision(polygons, unit_shift_p)? {
        return Ok(0);
    }
    let mut unique_map: HashMap<ExactPoint, Option<[f64; 3]>> = HashMap::new();
    for p in polygons.iter() {
        for v in &p.v {
            unique_map.entry(v.position_key()).or_insert(v.approx_f64);
        }
    }
    let mut points_with_approx: Vec<(ExactPoint, Option<[f64; 3]>)> =
        unique_map.into_iter().collect();
    points_with_approx.sort_by(|a, b| cmp_exact_point_with_approx(&a.0, a.1, &b.0, b.1));
    let points: Vec<ExactPoint> = points_with_approx.into_iter().map(|(p, _)| p).collect();
    let ids: HashMap<&ExactPoint, usize> = points.iter().enumerate().map(|(i, p)| (p, i)).collect();
    let faces = polygons
        .iter()
        .map(|p| {
            p.v.iter()
                .map(|v| ids[&v.position_key()])
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    let mut groups = BTreeMap::<[u32; 3], Vec<usize>>::new();
    for (i, p) in points.iter().enumerate() {
        groups
            .entry(p.rounded(unit_shift_p)?.map(f32::to_bits))
            .or_default()
            .push(i);
    }
    if groups.len() == points.len() {
        return Ok(0);
    }
    let edges_of = |faces: &[Vec<usize>]| -> Result<BTreeSet<[usize; 2]>, ModelError> {
        let mut counts = BTreeMap::<[usize; 2], (usize, i32)>::new();
        for f in faces {
            for i in 0..f.len() {
                let a = f[i];
                let b = f[(i + 1) % f.len()];
                let e = if a < b { [a, b] } else { [b, a] };
                let c = counts.entry(e).or_default();
                c.0 += 1;
                c.1 += if a < b { 1 } else { -1 };
            }
        }
        if counts.values().any(|&(n, w)| n != 2 || w != 0) {
            return Err(unsupported(
                "Boolean rounding quotient requires closed consistently oriented edges",
            ));
        }
        Ok(counts.into_keys().collect())
    };
    let edges = edges_of(&faces)?;
    let mut neighbors = vec![vec![]; points.len()];
    for &[a, b] in &edges {
        neighbors[a].push(b);
        neighbors[b].push(a);
    }
    let mut components = vec![usize::MAX; points.len()];
    let mut count = 0;
    for seed in 0..points.len() {
        if components[seed] != usize::MAX {
            continue;
        }
        let mut pending = vec![seed];
        components[seed] = count;
        while let Some(v) = pending.pop() {
            for &next in &neighbors[v] {
                if components[next] == usize::MAX {
                    components[next] = count;
                    pending.push(next);
                }
            }
        }
        count += 1;
    }
    let mut mapped = (0..points.len()).collect::<Vec<_>>();
    for group in groups.values().filter(|g| g.len() > 1) {
        let members = group.iter().copied().collect::<BTreeSet<_>>();
        let mut visited = BTreeSet::from([group[0]]);
        let mut pending = vec![group[0]];
        while let Some(v) = pending.pop() {
            for &next in &neighbors[v] {
                if members.contains(&next) && visited.insert(next) {
                    pending.push(next);
                }
            }
        }
        if visited.len() != group.len() {
            return Err(unsupported("Boolean f32 collision joins nonlocal vertices"));
        }
        let e = edges
            .iter()
            .filter(|[a, b]| members.contains(a) && members.contains(b))
            .count();
        let f = faces
            .iter()
            .filter(|f| f.iter().all(|v| members.contains(v)))
            .count();
        if group.len() as isize - e as isize + f as isize != 1 {
            return Err(unsupported(
                "Boolean f32 collision contracts noncontractible topology",
            ));
        }
        for &v in group {
            mapped[v] = group[0];
        }
    }
    let mut after = vec![];
    let mut kept = vec![];
    for (index, f) in faces.iter().enumerate() {
        let mut ring = vec![];
        let mut corners = vec![];
        for (corner, &v) in f.iter().enumerate() {
            let v = mapped[v];
            if ring.last() != Some(&v) {
                ring.push(v);
                corners.push(corner);
            }
        }
        if ring.len() > 1 && ring.first() == ring.last() {
            ring.pop();
            corners.pop();
        }
        if ring.len() < 3 {
            continue;
        }
        if ring.iter().copied().collect::<BTreeSet<_>>().len() != ring.len() {
            return Err(unsupported("Boolean rounding quotient pinches a face"));
        }
        let polygon = FastPolygon::new(
            corners
                .into_iter()
                .zip(&ring)
                .map(|(i, &v)| {
                    let orig_v = &polygons[index].v[i];
                    let (_, uv_num, uv_den) = orig_v.coord.to_big_parts();
                    FastV::from_point_and_uv(&points[v], uv_num, uv_den)
                })
                .collect(),
            polygons[index].plane.clone(),
            polygons[index].origin,
            polygons[index].material,
            polygons[index].shading,
        );
        kept.push(polygon);
        after.push(ring);
    }
    let new_edges = edges_of(&after)?;
    let signature = |faces: &[Vec<usize>], edges: &BTreeSet<[usize; 2]>| {
        let mut result = vec![0isize; count];
        let vertices = faces.iter().flatten().copied().collect::<BTreeSet<_>>();
        for v in vertices {
            result[components[v]] += 1;
        }
        for [a, _] in edges {
            result[components[*a]] -= 1;
        }
        for f in faces {
            result[components[f[0]]] += 1;
        }
        result
    };
    if signature(&faces, &edges) != signature(&after, &new_edges) {
        return Err(unsupported(
            "Boolean rounding quotient changes shell Euler characteristic",
        ));
    }
    let present = after
        .iter()
        .map(|f| components[f[0]])
        .collect::<BTreeSet<_>>();
    if present.len() != count {
        return Err(unsupported("Boolean rounding quotient removes a shell"));
    }
    // Each original shell must remain connected after the quotient.
    let mut remaining = after.iter().flatten().copied().collect::<BTreeSet<_>>();
    let mut components_after = BTreeSet::new();
    let mut adjacency = BTreeMap::<usize, Vec<usize>>::new();
    for &[a, b] in &new_edges {
        adjacency.entry(a).or_default().push(b);
        adjacency.entry(b).or_default().push(a);
    }
    while let Some(seed) = remaining.pop_first() {
        if !components_after.insert(components[seed]) {
            return Err(unsupported("Boolean rounding quotient disconnects a shell"));
        }
        let mut pending = vec![seed];
        while let Some(v) = pending.pop() {
            for &next in &adjacency[&v] {
                if remaining.remove(&next) {
                    pending.push(next);
                }
            }
        }
    }
    *polygons = kept;
    Ok(points.len() - groups.len())
}

pub(crate) fn apply(
    source: &PolyMesh,
    out: &mut PolyMesh,
    kind: BooleanKind,
    operand: &PolyMesh,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<BooleanOutput, ModelError> {
    apply_impl(
        source,
        out,
        kind,
        operand,
        &BTreeMap::new(),
        true,
        false,
        recipes,
        provenance,
    )
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_solid(
    source: &PolyMesh,
    out: &mut PolyMesh,
    kind: BooleanKind,
    operand: &PolyMesh,
    operand_roles: &BTreeMap<String, Vec<FaceId>>,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<BooleanOutput, ModelError> {
    if source.faces.len() > MAX_SOURCE_TRIANGLES
        || operand.faces.len() > MAX_SOURCE_TRIANGLES
        || source.vertices.len() > MAX_SOURCE_TRIANGLES * 2
        || operand.vertices.len() > MAX_SOURCE_TRIANGLES * 2
    {
        return repolygonize::apply_arrangement_solid(
            source,
            out,
            kind,
            operand,
            operand_roles,
            recipes,
            provenance,
        );
    }
    let saved_next_id = out.next_id;
    match apply_impl(
        source,
        out,
        kind,
        operand,
        operand_roles,
        false,
        false,
        recipes,
        provenance,
    ) {
        Ok(res) => Ok(res),
        Err(err) if should_fallback_to_arrangement(&err) => {
            *out = PolyMesh {
                next_id: saved_next_id,
                ..PolyMesh::default()
            };
            recipes.clear();
            provenance.clear();
            repolygonize::apply_arrangement_solid(
                source,
                out,
                kind,
                operand,
                operand_roles,
                recipes,
                provenance,
            )
            .or(Err(err))
        }
        Err(err) => Err(err),
    }
}

fn should_fallback_to_arrangement(err: &ModelError) -> bool {
    let msg = err.to_string();
    msg.contains("4096")
        || msg.contains("8192 output polygons")
        || msg.contains("16384 intermediate fragments")
        || msg.contains("work budget exceeded")
        || msg.contains("depth limit")
        || msg.contains("collapse under f32 rounding")
        || msg.contains("rounding quotient")
        || msg.contains("Boolean rounding")
        || msg.contains("Boolean f32 collision")
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_attributed_solid(
    source: &PolyMesh,
    out: &mut PolyMesh,
    kind: BooleanKind,
    operand: &PolyMesh,
    operand_roles: &BTreeMap<String, Vec<FaceId>>,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<BooleanOutput, ModelError> {
    apply_impl(
        source,
        out,
        kind,
        operand,
        operand_roles,
        false,
        true,
        recipes,
        provenance,
    )
}
#[allow(clippy::too_many_arguments)]
fn apply_impl(
    source: &PolyMesh,
    out: &mut PolyMesh,
    kind: BooleanKind,
    operand: &PolyMesh,
    operand_roles: &BTreeMap<String, Vec<FaceId>>,
    convex_source: bool,
    with_attributes: bool,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<BooleanOutput, ModelError> {
    if operand_roles.len() > 128
        || operand_roles.iter().any(|(name, ids)| {
            name.is_empty()
                || name.len() > 80
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.')
                || ids.len() > MAX_SOURCE_TRIANGLES
                || ids.iter().any(|id| !operand.faces.contains_key(id))
        })
    {
        return Err(invalid("invalid Boolean operand roles"));
    }
    let unit_shift_p = common_dyadic_shift32(
        source
            .vertices
            .values()
            .flatten()
            .chain(operand.vertices.values().flatten()),
    );
    let unit_shift_uv = common_dyadic_shift32(
        source
            .faces
            .values()
            .flat_map(|f| f.corner_uvs.iter().flatten())
            .chain(
                operand
                    .faces
                    .values()
                    .flat_map(|f| f.corner_uvs.iter().flatten()),
            ),
    );
    let mut budget = Budget {
        limit: if convex_source {
            MAX_WORK
        } else {
            MAX_SOLID_WORK
        },
        depth_limit: if convex_source { 512 } else { 192 },
        work: 0,
        fragments: 0,
    };
    let source_clusters = input_clusters(
        source,
        true,
        convex_source,
        !convex_source,
        unit_shift_p,
        unit_shift_uv,
    )?;
    let operand_clusters = input_clusters(
        operand,
        false,
        convex_source,
        !convex_source,
        unit_shift_p,
        unit_shift_uv,
    )?;
    // For non-convex Union and Difference, any source face whose exact vertex AABB is strictly
    // disjoint from the operand's vertex AABB is guaranteed strictly exterior to the operand.
    // Save its original unsplit input polygons so that if SolidBsp::build(source) shatters a
    // distant untouched region (e.g. an earlier symmetric boss) into sub-ULP slivers that fail
    // validation, we can retry the exact same CSG solid with those distant faces unsplit.
    let mut untouched_source_faces: BTreeSet<FaceId> = BTreeSet::new();
    let mut untouched_source_polys: Vec<FastPolygon> = Vec::new();
    if !convex_source
        && matches!(kind, BooleanKind::Union | BooleanKind::Difference)
        && !operand.vertices.is_empty()
    {
        let mut op_lo = [f64::INFINITY; 3];
        let mut op_hi = [f64::NEG_INFINITY; 3];
        for &p in operand.vertices.values() {
            for k in 0..3 {
                let v = f64::from(p[k]);
                op_lo[k] = op_lo[k].min(v);
                op_hi[k] = op_hi[k].max(v);
            }
        }
        for (&fid, f) in &source.faces {
            let mut f_lo = [f64::INFINITY; 3];
            let mut f_hi = [f64::NEG_INFINITY; 3];
            for vid in &f.vertices {
                let p = source.vertices[vid];
                for k in 0..3 {
                    let v = f64::from(p[k]);
                    f_lo[k] = f_lo[k].min(v);
                    f_hi[k] = f_hi[k].max(v);
                }
            }
            if (0..3).any(|k| f_hi[k] < op_lo[k] || f_lo[k] > op_hi[k]) {
                untouched_source_faces.insert(fid);
            }
        }
        if !untouched_source_faces.is_empty() {
            for cluster in &source_clusters {
                for poly in &cluster.polygons {
                    if let Origin::Source(fid) = poly.origin
                        && untouched_source_faces.contains(&fid)
                    {
                        untouched_source_polys.push(poly.clone());
                    }
                }
            }
        }
    }
    let mut a = SolidBsp::build(source_clusters, unit_shift_p, &mut budget)?;
    let mut b = SolidBsp::build(operand_clusters, unit_shift_p, &mut budget)?;
    let mut charts = with_attributes.then(|| attributed::Charts::new(source, operand));
    match kind {
        BooleanKind::Union => {
            a.clip_to(&b, &mut budget)?;
            b.clip_to(&a, &mut budget)?;
            b.invert();
            b.clip_to_coplanar_only(&a, &mut budget)?;
            b.invert();
        }
        BooleanKind::Difference => {
            a.invert();
            a.clip_to(&b, &mut budget)?;
            b.clip_to(&a, &mut budget)?;
            b.invert();
            b.clip_to_coplanar_only(&a, &mut budget)?;
            a.invert();
        }
        BooleanKind::Intersection => {
            a.invert();
            b.clip_to(&a, &mut budget)?;
            b.invert();
            a.clip_to(&b, &mut budget)?;
            b.clip_to_coplanar_only(&a, &mut budget)?;
            a.invert();
            b.invert();
        }
    }
    let mut polygons = Vec::new();
    a.into_all(&mut polygons);
    b.into_all(&mut polygons);
    if convex_source {
        if polygons.len() > MAX_OUTPUT_POLYGONS {
            return Err(unsupported("Boolean exceeds 8192 output polygons"));
        }
        conform(&mut polygons, &mut budget)?;
        return materialize(
            source,
            out,
            kind,
            operand,
            operand_roles,
            &polygons,
            unit_shift_p,
            unit_shift_uv,
            charts.as_mut(),
            &mut budget,
            recipes,
            provenance,
        );
    }
    let raw_for_disjoint = (!untouched_source_faces.is_empty()).then(|| polygons.clone());
    match finalize_solid_polygons(
        source,
        out,
        kind,
        operand,
        operand_roles,
        polygons,
        unit_shift_p,
        unit_shift_uv,
        charts.as_mut(),
        &mut budget,
        recipes,
        provenance,
    ) {
        Ok(roles) => Ok(roles),
        Err(primary_err) => {
            if budget.work > budget.limit
                || charts
                    .as_ref()
                    .is_some_and(attributed::Charts::invalid_chart)
            {
                return Err(primary_err);
            }
            if let Some(mut disjoint_polygons) = raw_for_disjoint {
                let before_len = disjoint_polygons.len();
                disjoint_polygons.retain(|p| {
                    !matches!(p.origin, Origin::Source(fid) if untouched_source_faces.contains(&fid))
                });
                let removed = before_len - disjoint_polygons.len();
                if removed > untouched_source_polys.len() {
                    disjoint_polygons.extend(untouched_source_polys);
                    match finalize_solid_polygons(
                        source,
                        out,
                        kind,
                        operand,
                        operand_roles,
                        disjoint_polygons,
                        unit_shift_p,
                        unit_shift_uv,
                        charts.as_mut(),
                        &mut budget,
                        recipes,
                        provenance,
                    ) {
                        Ok(roles) => return Ok(roles),
                        Err(e)
                            if budget.work > budget.limit
                                || charts
                                    .as_ref()
                                    .is_some_and(attributed::Charts::invalid_chart) =>
                        {
                            return Err(e);
                        }
                        Err(_) => {}
                    }
                }
            }
            Err(primary_err)
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn finalize_solid_polygons(
    source: &PolyMesh,
    out: &mut PolyMesh,
    kind: BooleanKind,
    operand: &PolyMesh,
    operand_roles: &BTreeMap<String, Vec<FaceId>>,
    mut polygons: Vec<FastPolygon>,
    unit_shift_p: u32,
    unit_shift_uv: u32,
    mut charts: Option<&mut attributed::Charts<'_>>,
    budget: &mut Budget,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<BooleanOutput, ModelError> {
    if polygons.len() > MAX_OUTPUT_POLYGONS {
        return Err(unsupported("Boolean exceeds 8192 output polygons"));
    }
    conform(&mut polygons, budget)?;
    // Preserve the accepted fragment representation whenever it passes all
    // geometry and shell checks. Reconstruction is an explicit second bounded
    // representation of the SAME exact CSG result, never a relaxed validator or
    // executor fallback. Both attempts share the clipping budget.
    let mut candidate = PolyMesh {
        next_id: out.next_id,
        ..PolyMesh::default()
    };
    let mut candidate_recipes = BTreeMap::new();
    let mut candidate_provenance = BTreeMap::new();
    let first = (|| {
        if let Some(charts) = &charts {
            let legacy = to_legacy_polygons(&polygons, unit_shift_p, unit_shift_uv);
            charts.reject_coalescing(&legacy, budget)?;
        }
        let coalesced: Option<Vec<FastPolygon>>;
        let active_polys: &[FastPolygon] = if has_f32_collision(&polygons, unit_shift_p)? {
            let mut copy = polygons.clone();
            coalesce_rounding(&mut copy, unit_shift_p)?;
            coalesced = Some(copy);
            coalesced.as_deref().unwrap()
        } else {
            &polygons
        };
        let roles = materialize(
            source,
            &mut candidate,
            kind,
            operand,
            operand_roles,
            active_polys,
            unit_shift_p,
            unit_shift_uv,
            charts.as_deref_mut(),
            budget,
            &mut candidate_recipes,
            &mut candidate_provenance,
        )?;
        rebuild_edges(&mut candidate)?;
        validate(&candidate)?;
        super::solid_orientation::certify(&candidate)?;
        Ok::<_, ModelError>(roles)
    })();
    let first_err = match first {
        Ok(roles) => {
            *out = candidate;
            *recipes = candidate_recipes;
            *provenance = candidate_provenance;
            return Ok(roles);
        }
        Err(e)
            if budget.work > budget.limit || charts.as_ref().is_some_and(|c| c.invalid_chart()) =>
        {
            out.next_id = out.next_id.max(candidate.next_id);
            return Err(e);
        }
        Err(e) => e,
    };
    // Preserve protected attribute endpoints while removing only exact UV-affine
    // subdivisions. Every retained authored face boundary still keeps its origin.
    let convex_backup = polygons.clone();
    let authored: HashSet<ExactPoint> = source
        .edges
        .values()
        .map(|e| (source, e))
        .chain(operand.edges.values().map(|e| (operand, e)))
        .filter(|(_, e)| e.seam || e.crease > 0.)
        .flat_map(|(m, e)| {
            e.vertices
                .map(|v| ExactPoint::from_f32(m.vertices[&v], unit_shift_p))
        })
        .collect();
    let mut candidate2 = PolyMesh {
        next_id: out.next_id.max(candidate.next_id),
        ..PolyMesh::default()
    };
    let mut candidate2_recipes = BTreeMap::new();
    let mut candidate2_provenance = BTreeMap::new();
    let second = (|| {
        reconstruct_planar(&mut polygons, &authored, unit_shift_p, budget)?;
        conform(&mut polygons, budget)?;
        split_non_simple_convex_polygons(&mut polygons, unit_shift_p, budget)?;
        if let Some(charts) = &charts {
            let legacy = to_legacy_polygons(&polygons, unit_shift_p, unit_shift_uv);
            charts.reject_coalescing(&legacy, budget)?;
        }
        coalesce_rounding(&mut polygons, unit_shift_p)?;
        let roles = materialize(
            source,
            &mut candidate2,
            kind,
            operand,
            operand_roles,
            &polygons,
            unit_shift_p,
            unit_shift_uv,
            charts.as_deref_mut(),
            budget,
            &mut candidate2_recipes,
            &mut candidate2_provenance,
        )?;
        rebuild_edges(&mut candidate2)?;
        validate(&candidate2)?;
        super::solid_orientation::certify(&candidate2)?;
        Ok::<_, ModelError>(roles)
    })();
    let second_err = match second {
        Ok(roles) => {
            *out = candidate2;
            *recipes = candidate2_recipes;
            *provenance = candidate2_provenance;
            return Ok(roles);
        }
        Err(e)
            if budget.work > budget.limit || charts.as_ref().is_some_and(|c| c.invalid_chart()) =>
        {
            out.next_id = out.next_id.max(candidate2.next_id);
            return Err(e);
        }
        Err(e) => e,
    };
    // Attempt 3: exact triangulation of the original convex BSP fragments, sharing
    // the same exact CSG result, clipping budget, and strict validation checks.
    let mut tri_polygons = convex_backup;
    let needed_tris: usize = tri_polygons
        .iter()
        .map(|p| p.v.len().saturating_sub(2))
        .sum();
    let changed = if needed_tris <= MAX_OUTPUT_POLYGONS {
        triangulate_all_convex_polygons(&mut tri_polygons, unit_shift_p, budget)?
    } else {
        split_non_simple_convex_polygons(&mut tri_polygons, unit_shift_p, budget)?
    };
    if !changed {
        out.next_id = out.next_id.max(candidate2.next_id);
        return Err(if should_fallback_to_arrangement(&first_err) {
            first_err
        } else {
            second_err
        });
    }
    let mut candidate3 = PolyMesh {
        next_id: out.next_id.max(candidate2.next_id),
        ..PolyMesh::default()
    };
    let mut candidate3_recipes = BTreeMap::new();
    let mut candidate3_provenance = BTreeMap::new();
    let third = (|| {
        if let Some(charts) = &charts {
            let legacy = to_legacy_polygons(&tri_polygons, unit_shift_p, unit_shift_uv);
            charts.reject_coalescing(&legacy, budget)?;
        }
        coalesce_rounding(&mut tri_polygons, unit_shift_p)?;
        let roles = materialize(
            source,
            &mut candidate3,
            kind,
            operand,
            operand_roles,
            &tri_polygons,
            unit_shift_p,
            unit_shift_uv,
            charts.as_deref_mut(),
            budget,
            &mut candidate3_recipes,
            &mut candidate3_provenance,
        )?;
        rebuild_edges(&mut candidate3)?;
        validate(&candidate3)?;
        super::solid_orientation::certify(&candidate3)?;
        Ok::<_, ModelError>(roles)
    })();
    match third {
        Ok(roles) => {
            *out = candidate3;
            *recipes = candidate3_recipes;
            *provenance = candidate3_provenance;
            Ok(roles)
        }
        Err(e) if budget.work > budget.limit => {
            out.next_id = out.next_id.max(candidate3.next_id);
            Err(e)
        }
        Err(_) => {
            out.next_id = out.next_id.max(candidate3.next_id);
            Err(if should_fallback_to_arrangement(&first_err) {
                first_err
            } else {
                second_err
            })
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn materialize(
    source: &PolyMesh,
    out: &mut PolyMesh,
    kind: BooleanKind,
    operand: &PolyMesh,
    operand_roles: &BTreeMap<String, Vec<FaceId>>,
    polygons: &[FastPolygon],
    unit_shift_p: u32,
    unit_shift_uv: u32,
    mut charts: Option<&mut attributed::Charts<'_>>,
    budget: &mut Budget,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<BooleanOutput, ModelError> {
    out.game_attributes = game::Attributes::default();
    out.vertices.clear();
    out.faces.clear();
    out.edges.clear();
    recipes.clear();
    provenance.clear();
    let mut ids = HashMap::<ExactPoint, VertexId>::with_capacity(polygons.len() * 2);
    let mut represented = HashMap::<[u32; 3], ExactPoint>::with_capacity(polygons.len() * 2);
    let mut roles = BTreeMap::from([
        ("faces".into(), Vec::with_capacity(polygons.len())),
        ("source_surfaces".into(), vec![]),
        ("operand_surfaces".into(), vec![]),
        ("cut_surfaces".into(), vec![]),
    ]);
    let mut face_origin = HashMap::<FaceId, bool>::with_capacity(polygons.len());
    for polygon in polygons {
        let mut vertices = Vec::with_capacity(polygon.v.len());
        let mut uvs = Vec::with_capacity(polygon.v.len());
        for v in &polygon.v {
            let key = v.position_key();
            let id = if let Some(&id) = ids.get(&key) {
                id
            } else {
                let position = v.rounded_p(unit_shift_p)?;
                let bits = position.map(f32::to_bits);
                if represented.get(&bits).is_some_and(|p| *p != key) {
                    return Err(unsupported(
                        "distinct exact Boolean vertices collapse under f32 rounding",
                    ));
                }
                represented.insert(bits, key.clone());
                let id = add_vertex(out, position)?;
                recipes.insert(
                    id,
                    PositionRecipe {
                        vertex: id,
                        terms: vec![],
                        matrix: IDENTITY,
                        offset: position,
                    },
                );
                ids.insert(key, id);
                id
            };
            vertices.push(id);
            uvs.push(v.rounded_uv(unit_shift_uv)?);
        }
        let face = add_face(out, vertices, uvs, polygon.material)?;
        out.faces.get_mut(&face).unwrap().shading = polygon.shading;
        roles.get_mut("faces").unwrap().push(face);
        face_origin.insert(face, matches!(polygon.origin, Origin::Source(_)));
        if let Some(charts) = &mut charts {
            let legacy = to_legacy_polygon(polygon, unit_shift_p, unit_shift_uv);
            charts.transfer(&legacy, out, face, budget)?;
        }
        match polygon.origin {
            Origin::Source(id) => {
                if charts.is_none() {
                    attribute_transfer::boolean_face(source, out, id, face)?;
                }
                provenance.insert(face, vec![id]);
                roles.get_mut("source_surfaces").unwrap().push(face);
            }
            Origin::Operand(parent) => {
                if charts.is_none() {
                    attribute_transfer::boolean_face(operand, out, parent, face)?;
                }
                for (name, parents) in operand_roles {
                    if parents.contains(&parent) {
                        roles
                            .entry(format!("operand.{name}"))
                            .or_default()
                            .push(face);
                    }
                }
                provenance.insert(face, vec![]);
                roles.get_mut("operand_surfaces").unwrap().push(face);
                if kind == BooleanKind::Difference {
                    roles.get_mut("cut_surfaces").unwrap().push(face);
                }
            }
        }
    }
    // Preserve attributes only where an output edge is an exact subsegment of
    // an authored input edge. Newly introduced clipping seams default sharpness0.
    struct AuthoredEdge {
        a: ExactPoint,
        b: ExactPoint,
        diff: Option<EdgeDiff>,
        af: Option<[f64; 3]>,
        bf: Option<[f64; 3]>,
        bounds: Option<Bounds64>,
        seam: bool,
        crease: f32,
    }
    let mut authored_bounded: Vec<AuthoredEdge> = Vec::new();
    let mut authored_unbounded: Vec<AuthoredEdge> = Vec::new();
    for (m, e) in source
        .edges
        .values()
        .map(|e| (source, e))
        .chain(operand.edges.values().map(|e| (operand, e)))
        .filter(|(_, e)| e.seam || e.crease > 0.)
    {
        let a = ExactPoint::from_f32(m.vertices[&e.vertices[0]], unit_shift_p);
        let b = ExactPoint::from_f32(m.vertices[&e.vertices[1]], unit_shift_p);
        let (af, a_exact) = a.approx_f64();
        let (bf, b_exact) = b.approx_f64();
        let ab = af.and_then(|f| Bounds64::from_approx(f, a_exact));
        let bb = bf.and_then(|f| Bounds64::from_approx(f, b_exact));
        let bounds = Bounds64::union(ab, bb);
        let diff = EdgeDiff::new(&a, &b);
        let item = AuthoredEdge {
            a,
            b,
            diff,
            af,
            bf,
            bounds,
            seam: e.seam,
            crease: e.crease,
        };
        if bounds.is_some() {
            authored_bounded.push(item);
        } else {
            authored_unbounded.push(item);
        }
    }
    let has_authored = !authored_bounded.is_empty() || !authored_unbounded.is_empty();
    struct EdgeInfo {
        first_uv: [[f32; 2]; 2],
        chart_seam: bool,
        origin_count: u8,
        first_origin: bool,
        mixed_origin: bool,
    }
    let mut edge_map = HashMap::<[VertexId; 2], EdgeInfo>::with_capacity(out.faces.len() * 2);
    for (fid, f) in &out.faces {
        let is_source = face_origin[fid];
        for (i, j) in f.boundary_corner_pairs()? {
            let pair = key([f.vertices[i], f.vertices[j]]);
            let uv = if f.vertices[i] < f.vertices[j] {
                [f.corner_uvs[i], f.corner_uvs[j]]
            } else {
                [f.corner_uvs[j], f.corner_uvs[i]]
            };
            match edge_map.entry(pair) {
                std::collections::hash_map::Entry::Vacant(e) => {
                    e.insert(EdgeInfo {
                        first_uv: uv,
                        chart_seam: false,
                        origin_count: 1,
                        first_origin: is_source,
                        mixed_origin: false,
                    });
                }
                std::collections::hash_map::Entry::Occupied(mut e) => {
                    let info = e.get_mut();
                    if info.first_uv != uv {
                        info.chart_seam = true;
                    }
                    if info.origin_count < 3 {
                        info.origin_count += 1;
                    }
                    if info.first_origin != is_source {
                        info.mixed_origin = true;
                    }
                }
            }
        }
    }
    let mut intersections = Vec::new();
    if !has_authored {
        let mut seam_pairs = Vec::new();
        for (pair, info) in edge_map {
            if info.chart_seam {
                seam_pairs.push(pair);
            }
            if info.origin_count == 2 && info.mixed_origin {
                intersections.push(pair);
            }
        }
        seam_pairs.sort_unstable();
        intersections.sort_unstable();
        for pair in seam_pairs {
            let id = EdgeId(alloc(out)?);
            out.edges.insert(
                id,
                PolyEdge {
                    vertices: pair,
                    seam: true,
                    crease: 0.0,
                },
            );
        }
    } else {
        type ExactVertexInfo<'a> = (&'a ExactPoint, Option<[f64; 3]>, Option<Bounds64>);
        let exact_by_id: HashMap<VertexId, ExactVertexInfo<'_>> = ids
            .iter()
            .map(|(p, &id)| {
                let (pf, exact) = p.approx_f64();
                let pb = pf.and_then(|f| Bounds64::from_approx(f, exact));
                (id, (p, pf, pb))
            })
            .collect();
        let authored_axes: [Vec<(usize, f64, f64)>; 3] = std::array::from_fn(|axis| {
            let mut entries: Vec<(usize, f64, f64)> = authored_bounded
                .iter()
                .enumerate()
                .map(|(idx, e)| {
                    let b = e.bounds.unwrap();
                    (idx, b.lo[axis], b.hi[axis])
                })
                .collect();
            entries.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
            let mut running_hi = f64::NEG_INFINITY;
            for entry in &mut entries {
                running_hi = running_hi.max(entry.2);
                entry.2 = running_hi;
            }
            entries
        });
        let check_authored = |edge: &AuthoredEdge,
                              p0: &ExactPoint,
                              p1: &ExactPoint,
                              p0f: Option<[f64; 3]>,
                              p1f: Option<[f64; 3]>,
                              seam: &mut bool,
                              crease: &mut f32| {
            if (p0 == &edge.a && p1 == &edge.b) || (p0 == &edge.b && p1 == &edge.a) {
                *seam |= edge.seam;
                *crease = crease.max(edge.crease);
                return;
            }
            if let (Some(af), Some(bf), Some(p0f), Some(p1f)) = (edge.af, edge.bf, p0f, p1f)
                && (!aabb_contains_approx(af, bf, p0f)
                    || !aabb_contains_approx(af, bf, p1f)
                    || definitely_not_collinear_f64(af, bf, p0f)
                    || definitely_not_collinear_f64(af, bf, p1f))
            {
                return;
            }
            if let Some(diff) = &edge.diff
                && diff.contains_closed(p0)
                && diff.contains_closed(p1)
            {
                *seam |= edge.seam;
                *crease = crease.max(edge.crease);
            }
        };
        let mut sorted_edges: Vec<([VertexId; 2], EdgeInfo)> = edge_map.into_iter().collect();
        sorted_edges.sort_unstable_by_key(|(pair, _)| *pair);
        for (pair, info) in sorted_edges {
            if info.origin_count == 2 && info.mixed_origin {
                intersections.push(pair);
            }
            let mut seam = info.chart_seam;
            let mut crease = 0f32;
            let (p0, p0f, p0b) = exact_by_id[&pair[0]];
            let (p1, p1f, p1b) = exact_by_id[&pair[1]];
            if !authored_bounded.is_empty() {
                if let Some(eb) = Bounds64::union(p0b, p1b) {
                    let mut best_axis = 0usize;
                    let mut best_lo = 0usize;
                    let mut best_hi = 0usize;
                    let mut best_count = usize::MAX;
                    for (k, entries) in authored_axes.iter().enumerate() {
                        let lo_idx = entries.partition_point(|e| e.2 < eb.lo[k]);
                        let hi_idx = entries.partition_point(|e| e.1 <= eb.hi[k]);
                        let count = hi_idx.saturating_sub(lo_idx);
                        if count < best_count {
                            best_axis = k;
                            best_lo = lo_idx;
                            best_hi = hi_idx;
                            best_count = count;
                        }
                    }
                    for &(idx, _, _) in &authored_axes[best_axis][best_lo..best_hi] {
                        budget.tick()?;
                        let edge = &authored_bounded[idx];
                        if Bounds64::strictly_disjoint(edge.bounds, Some(eb)) {
                            continue;
                        }
                        check_authored(edge, p0, p1, p0f, p1f, &mut seam, &mut crease);
                    }
                } else {
                    for edge in &authored_bounded {
                        budget.tick()?;
                        check_authored(edge, p0, p1, p0f, p1f, &mut seam, &mut crease);
                    }
                }
            }
            for edge in &authored_unbounded {
                budget.tick()?;
                check_authored(edge, p0, p1, p0f, p1f, &mut seam, &mut crease);
            }
            if seam || crease > 0. {
                let id = EdgeId(alloc(out)?);
                out.edges.insert(
                    id,
                    PolyEdge {
                        vertices: pair,
                        seam,
                        crease,
                    },
                );
            }
        }
    }
    Ok(BooleanOutput {
        roles,
        edge_roles: BTreeMap::from([("intersection".into(), intersections)]),
    })
}

fn on_segment_exact(a: &[R; 3], b: &[R; 3], p: &[R; 3]) -> bool {
    let one = R::one();
    let Some(axis) = (0..3).find(|&i| a[i] != b[i]) else {
        return false;
    };
    let t = (&p[axis] - &a[axis]) / (&b[axis] - &a[axis]);
    !t.is_negative() && t <= one && (0..3).all(|i| &a[i] + &t * (&b[i] - &a[i]) == p[i])
}

/// Exact subsegment descendants, bounded to avoid unbounded named-selection transfer.
pub fn edge_descendants(
    source: &PolyMesh,
    output: &PolyMesh,
    requested: &BTreeSet<EdgeId>,
) -> Result<BTreeMap<EdgeId, Vec<EdgeId>>, ModelError> {
    if requested.len().saturating_mul(output.edges.len()) > 4_000_000 {
        return Err(unsupported("Boolean edge ancestry exceeds 4m pair budget"));
    }
    let mut result = BTreeMap::new();
    for (id, e) in source.edges.iter().filter(|(id, _)| requested.contains(id)) {
        let a_f32 = source.vertices[&e.vertices[0]];
        let b_f32 = source.vertices[&e.vertices[1]];
        let af = a_f32.map(f64::from);
        let bf = b_f32.map(f64::from);
        let lo = std::array::from_fn::<_, 3, _>(|k| a_f32[k].min(b_f32[k]));
        let hi = std::array::from_fn::<_, 3, _>(|k| a_f32[k].max(b_f32[k]));
        let mut ab_rat: Option<([R; 3], [R; 3])> = None;
        let mut children = Vec::new();
        for (cid, child) in &output.edges {
            let c0 = output.vertices[&child.vertices[0]];
            let c1 = output.vertices[&child.vertices[1]];
            if (c0 == a_f32 && c1 == b_f32) || (c0 == b_f32 && c1 == a_f32) {
                if a_f32 != b_f32 {
                    children.push(*cid);
                }
                continue;
            }
            if (0..3).any(|k| c0[k] < lo[k] || c0[k] > hi[k] || c1[k] < lo[k] || c1[k] > hi[k]) {
                continue;
            }
            let c0f = c0.map(f64::from);
            let c1f = c1.map(f64::from);
            if definitely_not_collinear_f64(af, bf, c0f)
                || definitely_not_collinear_f64(af, bf, c1f)
            {
                continue;
            }
            let (a, b) = ab_rat.get_or_insert_with(|| (a_f32.map(rational), b_f32.map(rational)));
            if on_segment_exact(a, b, &c0.map(rational))
                && on_segment_exact(a, b, &c1.map(rational))
            {
                children.push(*cid);
            }
        }
        result.insert(*id, children);
    }
    Ok(result)
}

#[cfg(test)]
mod rounding_tests {
    use super::*;
    fn cube_polygons() -> Vec<FastPolygon> {
        let mesh = evaluate_reference(
            &plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
            )
            .unwrap(),
        )
        .unwrap();
        input(&mesh, true, true, true, 0, 0).unwrap()
    }
    fn fast_v_from_r(p: [R; 3], uv: [R; 2]) -> FastV {
        // Convert [R; 3] + [R; 2] into homogeneous ExactCoord via common denominator.
        let mut d = BigInt::one();
        for r in p.iter().chain(uv.iter()) {
            let g = gcd_bigint(&d, r.denom());
            d = (&d / &g) * r.denom();
        }
        let p_num = std::array::from_fn(|k| p[k].numer() * (&d / p[k].denom()));
        let uv_num = std::array::from_fn(|k| uv[k].numer() * (&d / uv[k].denom()));
        FastV::from_coord(ExactCoord::from_big(p_num, uv_num, d))
    }
    fn point_r(v: &FastV) -> [R; 3] {
        v.to_legacy_v(0, 0).p
    }
    fn uv_r(v: &FastV) -> [R; 2] {
        v.to_legacy_v(0, 0).uv
    }
    #[test]
    fn rounding_quotient_removes_only_a_collapsed_edge_subdivision() {
        let mut polygons = cube_polygons();
        let a = polygons[0].v[0].position_key();
        let b = polygons[0].v[1].position_key();
        let ar = point_r(&polygons[0].v[0]);
        let br = point_r(&polygons[0].v[1]);
        let t = R::new(BigInt::from(1), BigInt::from(1) << 30usize);
        let pr: [R; 3] = std::array::from_fn(|k| &ar[k] + &t * (&br[k] - &ar[k]));
        let mut inserted = 0;
        for polygon in &mut polygons {
            let found = (0..polygon.v.len()).find(|&i| {
                let j = (i + 1) % polygon.v.len();
                let pi = polygon.v[i].position_key();
                let pj = polygon.v[j].position_key();
                (pi == a && pj == b) || (pi == b && pj == a)
            });
            if let Some(i) = found {
                let uvi = uv_r(&polygon.v[i]);
                polygon.v.insert(i + 1, fast_v_from_r(pr.clone(), uvi));
                inserted += 1;
            }
        }
        assert_eq!(inserted, 2);
        assert_eq!(coalesce_rounding(&mut polygons, 0).unwrap(), 1);
        assert_eq!(polygons.len(), 6);
        assert!(polygons.iter().all(|p| p.v.len() == 4));
        assert!(
            polygons.iter().flat_map(|p| p.v.iter()).all(|v| v
                .rounded_p(0)
                .unwrap()
                .iter()
                .all(|x| x.abs() == 1.))
        );
    }
    #[test]
    fn rounding_quotient_rejects_nonlocal_collisions_and_shell_collapse() {
        let mut polygons = cube_polygons();
        let ar = point_r(&polygons[0].v[0]);
        let br: [R; 3] = ar.clone().map(|v| -v);
        let b_key = fast_v_from_r(br, [rational(0.), rational(0.)]).position_key();
        let epsilon = R::from_integer(BigInt::from(1) << 110usize);
        let shifted: [R; 3] = std::array::from_fn(|k| &ar[k] + &epsilon);
        for p in &mut polygons {
            for v in &mut p.v {
                if v.position_key() == b_key {
                    *v = fast_v_from_r(shifted.clone(), uv_r(v));
                }
            }
        }
        assert!(
            coalesce_rounding(&mut polygons, 0)
                .unwrap_err()
                .to_string()
                .contains("nonlocal")
        );
        let mut polygons = cube_polygons();
        for p in &mut polygons {
            for v in &mut p.v {
                let vr = point_r(v);
                let shrunk = std::array::from_fn(|k| {
                    rational(1.) + &vr[k] / R::from_integer(BigInt::from(1) << 30usize)
                });
                *v = fast_v_from_r(shrunk, uv_r(v));
            }
        }
        assert!(
            coalesce_rounding(&mut polygons, 0)
                .unwrap_err()
                .to_string()
                .contains("noncontractible")
        );
    }
    #[test]
    fn reconstruction_preserves_authored_boundaries_and_uv_discontinuities() {
        let polygon = cube_polygons().remove(0);
        assert_eq!(polygon.v.len(), 4);
        let mut a = polygon.clone();
        a.v = [0, 1, 2].map(|i| polygon.v[i].clone()).to_vec();
        let mut b = polygon.clone();
        b.v = [0, 2, 3].map(|i| polygon.v[i].clone()).to_vec();
        let pair = vec![a, b];
        let run = |mut p: Vec<FastPolygon>| {
            let mut budget = Budget {
                limit: 10000,
                depth_limit: 192,
                work: 0,
                fragments: 0,
            };
            reconstruct_planar(&mut p, &HashSet::new(), 0, &mut budget).unwrap();
            p
        };
        let merged = run(pair.clone());
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].v.len(), 4);
        for variant in 0..4 {
            let mut p = pair.clone();
            match variant {
                0 => p[1].origin = Origin::Operand(FaceId(999)),
                1 => p[1].material += 1,
                2 => p[1].shading = FaceShading::Smooth,
                _ => {
                    for v in &mut p[1].v {
                        let mut uv = uv_r(v);
                        uv[0] += rational(1.);
                        *v = fast_v_from_r(point_r(v), uv);
                    }
                }
            }
            assert_eq!(run(p).len(), 2);
        }
    }
    #[test]
    fn reconstruction_keeps_protected_collinear_attribute_endpoints() {
        let mut p = cube_polygons().remove(0);
        let two = R::from_integer(BigInt::from(2));
        let p0 = point_r(&p.v[0]);
        let p1 = point_r(&p.v[1]);
        let u0 = uv_r(&p.v[0]);
        let u1 = uv_r(&p.v[1]);
        let mid = fast_v_from_r(
            std::array::from_fn(|k| (&p0[k] + &p1[k]) / &two),
            std::array::from_fn(|k| (&u0[k] + &u1[k]) / &two),
        );
        let protected = HashSet::from([mid.position_key()]);
        p.v.insert(1, mid);
        let mut kept = vec![p.clone()];
        let mut simplified = vec![p];
        let mut budget = Budget {
            limit: 10000,
            depth_limit: 192,
            work: 0,
            fragments: 0,
        };
        reconstruct_planar(&mut kept, &protected, 0, &mut budget).unwrap();
        reconstruct_planar(&mut simplified, &HashSet::new(), 0, &mut budget).unwrap();
        assert_eq!(kept[0].v.len(), 5);
        assert_eq!(simplified[0].v.len(), 4);
    }
    #[test]
    fn rounded_ring_simplicity_rejects_crossing_touching_and_duplicates() {
        let plane = Plane::from_i128([0, 0, 1], 0);
        let v = |p: [f32; 3]| FastV::from_f32(p, [0., 0.], 0, 0);
        let convex = [
            v([0., 0., 0.]),
            v([2., 0., 0.]),
            v([2., 2., 0.]),
            v([0., 2., 0.]),
        ];
        assert!(ring_is_simple_rounded(&convex, &plane, 0));
        let l_shape = [
            v([0., 0., 0.]),
            v([4., 0., 0.]),
            v([4., 2., 0.]),
            v([2., 2., 0.]),
            v([2., 4., 0.]),
            v([0., 4., 0.]),
        ];
        assert!(ring_is_simple_rounded(&l_shape, &plane, 0));
        let bowtie = [
            v([0., 0., 0.]),
            v([2., 2., 0.]),
            v([2., 0., 0.]),
            v([0., 2., 0.]),
        ];
        assert!(!ring_is_simple_rounded(&bowtie, &plane, 0));
        // Vertex (2, 0, 0) touches the interior of non-adjacent edge (0, 0) -> (4, 0).
        let touching = [
            v([0., 0., 0.]),
            v([4., 0., 0.]),
            v([4., 4., 0.]),
            v([2., 0., 0.]),
            v([0., 4., 0.]),
        ];
        assert!(!ring_is_simple_rounded(&touching, &plane, 0));
        // Two distinct exact vertices that collapse to the same rounded f32 position.
        let eps = R::from_integer(BigInt::from(1));
        let near_corner = fast_v_from_r(
            [rational(2.) + &eps, rational(0.), rational(0.)],
            [rational(0.), rational(0.)],
        );
        let dup_rounded = [
            v([0., 0., 0.]),
            v([2., 0., 0.]),
            v([2., 2., 0.]),
            near_corner,
            v([0., 2., 0.]),
        ];
        assert!(!ring_is_simple_rounded(&dup_rounded, &plane, 0));
    }
    #[test]
    fn zero_alloc_scaled_bigint_and_large_rational_approx_are_exact() {
        let ref_scaled = |n: &BigInt| -> (f64, i64) {
            let bits = n.bits();
            let shift = bits.saturating_sub(53);
            let top = (n >> shift as usize).to_i64().unwrap() as f64;
            (top, shift as i64)
        };
        let samples = [
            BigInt::zero(),
            BigInt::from(1),
            BigInt::from(-1),
            BigInt::from((1i64 << 53) - 1),
            BigInt::from(-((1i64 << 53) - 1)),
            BigInt::from(1i64 << 53),
            BigInt::from(-(1i64 << 53)),
            BigInt::from((1i64 << 53) + 1),
            BigInt::from(-((1i64 << 53) + 1)),
            BigInt::from((1i64 << 54) - 1),
            BigInt::from(-((1i64 << 54) - 1)),
            (BigInt::from(1u8) << 64usize) + 1u8,
            -((BigInt::from(1u8) << 64usize) + 1u8),
            BigInt::from(1u8) << 116usize,
            -((BigInt::from(1u8) << 116usize) + 1u8),
            (BigInt::from(1u8) << 128usize) + (BigInt::from(1u8) << 64usize) + 1u8,
            -((BigInt::from(1u8) << 128usize) + (BigInt::from(1u8) << 64usize) + 1u8),
            BigInt::from(i128::MIN),
            BigInt::from(i128::MAX),
            (BigInt::from(3u8) << 1500usize) + 7u8,
            -((BigInt::from(3u8) << 1500usize) + 7u8),
        ];
        for n in &samples {
            let (a1, e1) = scaled_bigint(n);
            let (a2, e2) = ref_scaled(n);
            assert_eq!(a1.to_bits(), a2.to_bits(), "mismatch for {n}");
            assert_eq!(e1, e2, "shift mismatch for {n}");
            if let Some(ni) = n.to_i128() {
                let (ai, ei) = scaled_i128(ni);
                assert_eq!(ai.to_bits(), a2.to_bits(), "i128 mismatch for {ni}");
                assert_eq!(ei, e2, "i128 shift mismatch for {ni}");
            }
        }
        // Verify >1000-bit rational does not hit the 1000-bit f64 cliff.
        let big_n = (BigInt::from(3) << 1500usize) + 1;
        let big_d = (BigInt::from(2) << 1500usize) + 1;
        let r = R::new(big_n, big_d);
        let approx = rational_approx_f64(&r).expect("must approximate >1000-bit rational");
        assert!((approx - 1.5).abs() < 1e-12);

        // Verify common_dyadic_shift32 rounding is bit-exact with unshifted rounded().
        let vals = [
            0.0f32,
            1.0,
            -1.0,
            0.125,
            std::f32::consts::PI,
            -1024.5,
            f32::from_bits(0x3f80_0001),
            f32::from_bits(1),
        ];
        let shift = common_dyadic_shift32(vals.iter());
        for &v in &vals {
            let unshifted = rounded(&rational(v)).unwrap();
            let si = scaled_dyadic32_i128(v, shift);
            let sb = scaled_dyadic32_big(v, shift);
            assert_eq!(
                rounded_shifted_big(&sb, &BigInt::one(), shift)
                    .unwrap()
                    .to_bits(),
                unshifted.to_bits()
            );
            if let Some(i) = si {
                assert_eq!(
                    rounded_shifted_i128(i, 1, shift).unwrap().to_bits(),
                    unshifted.to_bits()
                );
            }
        }
    }
}

#[cfg(test)]
mod bsp_perf_tests {
    use super::*;

    fn signed_volume(m: &PolyMesh) -> f64 {
        let t = triangulate(m).unwrap();
        t.mesh
            .triangles
            .iter()
            .map(|f| {
                let p = f.map(|i| t.mesh.positions[i as usize].map(f64::from));
                (p[0][0] * (p[1][1] * p[2][2] - p[1][2] * p[2][1])
                    + p[0][1] * (p[1][2] * p[2][0] - p[1][0] * p[2][2])
                    + p[0][2] * (p[1][0] * p[2][1] - p[1][1] * p[2][0]))
                    / 6.
            })
            .sum()
    }

    fn translate(m: &PolyMesh, offset: [f32; 3]) -> PolyMesh {
        evaluate_reference(
            &plan(
                m,
                &Operation::Transform {
                    vertices: m.vertices.keys().copied().collect(),
                    matrix: IDENTITY,
                    offset,
                },
            )
            .unwrap(),
        )
        .unwrap()
    }

    fn cylinder(radius: f32, height: f32, segments: u32, offset: [f32; 3]) -> PolyMesh {
        let base = evaluate_reference(
            &plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Cylinder {
                    radius,
                    height,
                    segments,
                }),
            )
            .unwrap(),
        )
        .unwrap();
        translate(&base, offset)
    }

    fn merge_disjoint(parts: &[PolyMesh]) -> PolyMesh {
        let mut merged = PolyMesh::default();
        for part in parts {
            let mut map = BTreeMap::new();
            for (&vid, &pos) in &part.vertices {
                map.insert(vid, add_vertex(&mut merged, pos).unwrap());
            }
            for f in part.faces.values() {
                let vs = f.vertices.iter().map(|v| map[v]).collect();
                let fid = add_face(&mut merged, vs, f.corner_uvs.clone(), f.material).unwrap();
                merged.faces.get_mut(&fid).unwrap().shading = f.shading;
            }
        }
        rebuild_edges(&mut merged).unwrap();
        validate(&merged).unwrap();
        merged
    }

    fn rounded_plate(size: [f32; 2], radius: f32, segments: u32, height: f32) -> PolyMesh {
        let profile = evaluate_reference(
            &plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Profile {
                    profile: Profile {
                        outer: ProfileShape::RoundedRectangle {
                            center: [0., 0.],
                            size,
                            radius,
                            segments,
                        },
                        holes: vec![],
                    },
                }),
            )
            .unwrap(),
        )
        .unwrap();
        let face = *profile.faces.keys().next().unwrap();
        let extruded = evaluate_reference(
            &plan(&profile, &Operation::ExtrudeProfile { face, height }).unwrap(),
        )
        .unwrap();
        translate(&extruded, [0., 0., -0.5 * height])
    }

    fn run_boolean_solid(source: &PolyMesh, operand: &PolyMesh, kind: BooleanKind) -> PolyMesh {
        evaluate_reference(
            &plan(
                source,
                &Operation::BooleanSolid {
                    kind,
                    operand: Box::new(operand.clone()),
                    operand_roles: BTreeMap::new(),
                },
            )
            .unwrap(),
        )
        .unwrap()
    }

    fn node_max_depth(node: &Node) -> usize {
        let f = node.front.as_deref().map_or(0, node_max_depth);
        let b = node.back.as_deref().map_or(0, node_max_depth);
        1 + f.max(b)
    }

    #[test]
    fn balanced_bsp_reduces_cylinder_tree_depth() {
        let cyl = cylinder(8., 24., 32, [0.; 3]);
        let shift_p = common_dyadic_shift32(cyl.vertices.values().flatten());
        let shift_uv = common_dyadic_shift32(
            cyl.faces
                .values()
                .flat_map(|f| f.corner_uvs.iter().flatten()),
        );
        let clusters = input_clusters(&cyl, false, false, true, shift_p, shift_uv).unwrap();
        assert_eq!(clusters.len(), 1);
        assert_eq!(clusters[0].polygons.len(), 34);
        let mut budget = Budget {
            limit: MAX_SOLID_WORK,
            depth_limit: 192,
            work: 0,
            fragments: 0,
        };
        let mut root = Node::default();
        root.build(clusters[0].polygons.clone(), shift_p, &mut budget)
            .unwrap();
        let depth = node_max_depth(&root);
        println!(
            "[bench] 32-seg cylinder BSP: depth={depth} (naive linear=34), build_work={}, build_fragments={}",
            budget.work, budget.fragments
        );
        assert!(
            depth <= 12,
            "expected balanced BSP depth <= 12 for 32-seg cylinder, got {depth}"
        );
    }

    #[test]
    fn high_segment_smooth_bore_adapter_succeeds_cleanly_within_budget() {
        let plate = rounded_plate([60., 40.], 6., 8, 18.);
        let holes = [
            cylinder(3., 24., 24, [-20., -12., 0.]),
            cylinder(3., 24., 24, [20., -12., 0.]),
            cylinder(3., 24., 24, [20., 12., 0.]),
            cylinder(3., 24., 24, [-20., 12., 0.]),
            cylinder(8., 24., 32, [0., 0., 0.]),
        ];
        let operand = merge_disjoint(&holes);
        let shift_p = common_dyadic_shift32(
            plate
                .vertices
                .values()
                .flatten()
                .chain(operand.vertices.values().flatten()),
        );
        let shift_uv = common_dyadic_shift32(
            plate
                .faces
                .values()
                .flat_map(|f| f.corner_uvs.iter().flatten())
                .chain(
                    operand
                        .faces
                        .values()
                        .flat_map(|f| f.corner_uvs.iter().flatten()),
                ),
        );

        let clusters = input_clusters(&operand, false, false, true, shift_p, shift_uv).unwrap();
        assert_eq!(
            clusters.len(),
            5,
            "5 disjoint holes must decompose into 5 clusters"
        );

        // Measure exact BSP + conform work units directly as well as end-to-end plan().
        let t0 = std::time::Instant::now();
        let mut budget = Budget {
            limit: MAX_SOLID_WORK,
            depth_limit: 192,
            work: 0,
            fragments: 0,
        };
        let mut a = SolidBsp::build(
            input_clusters(&plate, true, false, true, shift_p, shift_uv).unwrap(),
            shift_p,
            &mut budget,
        )
        .unwrap();
        let mut b = SolidBsp::build(clusters, shift_p, &mut budget).unwrap();
        let build_work = budget.work;
        let build_fragments = budget.fragments;
        a.invert();
        a.clip_to(&b, &mut budget).unwrap();
        b.clip_to(&a, &mut budget).unwrap();
        b.invert();
        b.clip_to_coplanar_only(&a, &mut budget).unwrap();
        a.invert();
        let clip_work = budget.work - build_work;
        let clip_fragments = budget.fragments - build_fragments;
        let mut polygons = Vec::new();
        a.into_all(&mut polygons);
        b.into_all(&mut polygons);
        let before_conform_work = budget.work;
        conform(&mut polygons, &mut budget).unwrap();
        let conform_work = budget.work - before_conform_work;
        let bsp_elapsed = t0.elapsed();
        let t1 = std::time::Instant::now();
        let result = run_boolean_solid(&plate, &operand, BooleanKind::Difference);
        let full_elapsed = t1.elapsed();
        println!(
            "[bench] 60x40x18 rounded-rect(seg=8) - 5 holes(4x24 + 1x32): total_work={} (build={build_work}, clip={clip_work}, conform={conform_work}) / MAX_SOLID_WORK={MAX_SOLID_WORK}, fragments={} (build={build_fragments}, clip={clip_fragments}), output_polys={}, faces={}, verts={}, bsp_ms={:.1}, full_plan_ms={:.1}",
            budget.work,
            budget.fragments,
            polygons.len(),
            result.faces.len(),
            result.vertices.len(),
            bsp_elapsed.as_secs_f64() * 1000.0,
            full_elapsed.as_secs_f64() * 1000.0,
        );
        assert!(
            budget.work < MAX_SOLID_WORK / 10,
            "expected work << MAX_SOLID_WORK, got work={} fragments={} polys={}",
            budget.work,
            budget.fragments,
            polygons.len()
        );
        validate(&result).unwrap();
        super::solid_orientation::certify(&result).unwrap();
        let intersections = spatial::check_intersections(&result).unwrap();
        assert!(
            intersections.is_empty(),
            "expected 0 self-intersections, got {}",
            intersections.len()
        );

        let expected_vol = signed_volume(&plate)
            - holes
                .iter()
                .map(|h| signed_volume(h) * (18. / 24.))
                .sum::<f64>();
        let actual_vol = signed_volume(&result);
        assert!(
            (actual_vol - expected_vol).abs() < 1e-2,
            "expected volume {expected_vol:.6}, got {actual_vol:.6}"
        );
    }

    #[test]
    fn multi_component_operand_and_disjoint_aabb_parity() {
        let plate = evaluate_reference(
            &plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Box {
                    size: [20., 12., 6.],
                }),
            )
            .unwrap(),
        )
        .unwrap();
        let c1 = cylinder(2., 10., 16, [-5., 0., 0.]);
        let c2 = cylinder(2., 10., 16, [5., 0., 0.]);
        let c3 = cylinder(2., 10., 16, [25., 0., 0.]); // Strictly disjoint from plate
        let batched = merge_disjoint(&[c1.clone(), c2.clone(), c3.clone()]);

        assert_eq!(
            input_clusters(&batched, false, false, true, 0, 0)
                .unwrap()
                .len(),
            3
        );

        // Difference: batched 3-component operand == sequential difference of each cylinder.
        let diff_batched = run_boolean_solid(&plate, &batched, BooleanKind::Difference);
        validate(&diff_batched).unwrap();
        super::solid_orientation::certify(&diff_batched).unwrap();
        assert!(
            spatial::check_intersections(&diff_batched)
                .unwrap()
                .is_empty()
        );
        let diff_seq = run_boolean_solid(
            &run_boolean_solid(
                &run_boolean_solid(&plate, &c1, BooleanKind::Difference),
                &c2,
                BooleanKind::Difference,
            ),
            &c3,
            BooleanKind::Difference,
        );
        assert!(
            (signed_volume(&diff_batched) - signed_volume(&diff_seq)).abs() < 1e-3,
            "Difference parity mismatch: batched={} seq={}",
            signed_volume(&diff_batched),
            signed_volume(&diff_seq)
        );

        // Union: batched == sequential union of each cylinder (including disjoint c3).
        let union_batched = run_boolean_solid(&plate, &batched, BooleanKind::Union);
        validate(&union_batched).unwrap();
        super::solid_orientation::certify(&union_batched).unwrap();
        assert!(
            spatial::check_intersections(&union_batched)
                .unwrap()
                .is_empty()
        );
        let union_seq = run_boolean_solid(
            &run_boolean_solid(
                &run_boolean_solid(&plate, &c1, BooleanKind::Union),
                &c2,
                BooleanKind::Union,
            ),
            &c3,
            BooleanKind::Union,
        );
        assert!(
            (signed_volume(&union_batched) - signed_volume(&union_seq)).abs() < 1e-3,
            "Union parity mismatch: batched={} seq={}",
            signed_volume(&union_batched),
            signed_volume(&union_seq)
        );

        // Intersection: batched == disjoint union of (plate ∩ c1) and (plate ∩ c2), with c3 discarded.
        let inter_batched = run_boolean_solid(&plate, &batched, BooleanKind::Intersection);
        validate(&inter_batched).unwrap();
        super::solid_orientation::certify(&inter_batched).unwrap();
        assert!(
            spatial::check_intersections(&inter_batched)
                .unwrap()
                .is_empty()
        );
        let expected_inter =
            signed_volume(&run_boolean_solid(&plate, &c1, BooleanKind::Intersection))
                + signed_volume(&run_boolean_solid(&plate, &c2, BooleanKind::Intersection));
        assert!(
            (signed_volume(&inter_batched) - expected_inter).abs() < 1e-3,
            "Intersection parity mismatch: batched={} expected={}",
            signed_volume(&inter_batched),
            expected_inter
        );

        // Nested cavity must stay merged into 1 cluster (never split from its outer shell).
        let outer = evaluate_reference(
            &plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Box { size: [4.; 3] }),
            )
            .unwrap(),
        )
        .unwrap();
        let inner = evaluate_reference(
            &plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
            )
            .unwrap(),
        )
        .unwrap();
        let cavity = run_boolean_solid(&outer, &inner, BooleanKind::Difference);
        assert_eq!(
            input_clusters(&cavity, false, false, true, 0, 0)
                .unwrap()
                .len(),
            1,
            "nested cavity must remain in the same AABB cluster as its outer shell"
        );
        let refilled = run_boolean_solid(&cavity, &inner, BooleanKind::Union);
        assert!((signed_volume(&refilled) - 64.).abs() < 1e-6);

        // Coplanar touching/overlapping boxes verify Pass 2 coplanar_hit handling.
        let box_a = evaluate_reference(
            &plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Box { size: [4., 4., 4.] }),
            )
            .unwrap(),
        )
        .unwrap();
        let box_b = translate(
            &evaluate_reference(
                &plan(
                    &PolyMesh::default(),
                    &Operation::Primitive(Primitive::Box { size: [2., 4., 4.] }),
                )
                .unwrap(),
            )
            .unwrap(),
            [1., 0., 0.],
        );
        let diff_cop = run_boolean_solid(&box_a, &box_b, BooleanKind::Difference);
        assert!((signed_volume(&diff_cop) - 32.).abs() < 1e-5);
        let inter_cop = run_boolean_solid(&box_a, &box_b, BooleanKind::Intersection);
        assert!((signed_volume(&inter_cop) - 32.).abs() < 1e-5);
        let union_cop = run_boolean_solid(&box_a, &box_b, BooleanKind::Union);
        assert!((signed_volume(&union_cop) - 64.).abs() < 1e-5);
    }

    fn boundary_edge_count(m: &PolyMesh) -> usize {
        let mut counts = HashMap::<[VertexId; 2], usize>::new();
        for f in m.faces.values() {
            f.for_each_boundary_edge(|e| {
                *counts.entry(key(e)).or_insert(0) += 1;
            })
            .unwrap();
        }
        counts.values().filter(|&&c| c == 1).count()
    }

    fn mesh_bounds(m: &PolyMesh) -> ([f32; 3], [f32; 3]) {
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for p in m.vertices.values() {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        (lo, hi)
    }

    #[test]
    fn chained_concentric_pilot_recess_then_through_holes_succeeds() {
        let profile = evaluate_reference(
            &plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Profile {
                    profile: Profile {
                        outer: ProfileShape::RoundedRectangle {
                            center: [0., 0.],
                            size: [54.8, 54.8],
                            radius: 5.2,
                            segments: 8,
                        },
                        holes: vec![],
                    },
                }),
            )
            .unwrap(),
        )
        .unwrap();
        let face = *profile.faces.keys().next().unwrap();
        let raw_body = evaluate_reference(
            &plan(
                &profile,
                &Operation::ProfileExtrudeStepped {
                    face,
                    params: ProfileExtrudeSteppedParams {
                        stations: vec![
                            ProfileStation {
                                height: 0.0,
                                offset: 0.0,
                            },
                            ProfileStation {
                                height: 0.8,
                                offset: 0.8,
                            },
                            ProfileStation {
                                height: 11.2,
                                offset: 0.8,
                            },
                            ProfileStation {
                                height: 12.0,
                                offset: 0.0,
                            },
                        ],
                    },
                },
            )
            .unwrap(),
        )
        .unwrap();
        let quad_faces: Vec<_> = raw_body
            .faces
            .iter()
            .filter_map(|(&fid, f)| f.quad_diagonal.map(|_| fid))
            .collect();
        let body = if quad_faces.is_empty() {
            raw_body
        } else {
            evaluate_reference(
                &plan(
                    &raw_body,
                    &Operation::TriangulateFaces { faces: quad_faces },
                )
                .unwrap(),
            )
            .unwrap()
        };

        let pilot = cylinder(19.05, 5.0, 36, [0., 0., 11.0]);
        let with_pilot = run_boolean_solid(&body, &pilot, BooleanKind::Difference);
        validate(&with_pilot).unwrap();
        super::solid_orientation::certify(&with_pilot).unwrap();

        let holes = merge_disjoint(&[
            cylinder(11.0, 16.0, 32, [0., 0., 6.0]),
            cylinder(2.6, 16.0, 20, [-23.57, -23.57, 6.0]),
            cylinder(2.6, 16.0, 20, [23.57, -23.57, 6.0]),
            cylinder(2.6, 16.0, 20, [23.57, 23.57, 6.0]),
            cylinder(2.6, 16.0, 20, [-23.57, 23.57, 6.0]),
        ]);
        let result = evaluate_reference(
            &plan(
                &with_pilot,
                &Operation::BooleanSolid {
                    kind: BooleanKind::Difference,
                    operand: Box::new(holes),
                    operand_roles: BTreeMap::new(),
                },
            )
            .expect("chained concentric pilot recess then through holes must succeed"),
        )
        .unwrap();
        validate(&result).unwrap();
        super::solid_orientation::certify(&result).unwrap();
        assert_eq!(boundary_edge_count(&result), 0);
        let euler = result.vertices.len() as isize - result.edges.len() as isize
            + result.faces.len() as isize;
        assert_eq!(euler, -8, "expected genus-5 plate with euler == -8");
        let intersections = spatial::check_intersections(&result).unwrap();
        assert!(
            intersections.is_empty(),
            "expected 0 self-intersections, got {}",
            intersections.len()
        );
        let (lo, hi) = mesh_bounds(&result);
        assert!((lo[0] + 28.2).abs() < 1e-3, "min x = {}", lo[0]);
        assert!((hi[0] - 28.2).abs() < 1e-3, "max x = {}", hi[0]);
        assert!((lo[1] + 28.2).abs() < 1e-3, "min y = {}", lo[1]);
        assert!((hi[1] - 28.2).abs() < 1e-3, "max y = {}", hi[1]);
        assert!((lo[2] - 0.0).abs() < 1e-5, "min z = {}", lo[2]);
        assert!((hi[2] - 12.0).abs() < 1e-5, "max z = {}", hi[2]);
    }

    #[test]
    fn high_segment_64_cylinder_boolean_within_raised_budget() {
        assert_eq!(MAX_INPUT_TRIANGLES, 256);
        assert_eq!(MAX_SOURCE_TRIANGLES, 4096);
        assert_eq!(MAX_OUTPUT_POLYGONS, 8192);
        assert_eq!(MAX_SOLID_WORK, 8_000_000);
        let outer = cylinder(22.0, 16.0, 64, [0., 0., 0.]);
        let inner = cylinder(12.0, 24.0, 64, [0., 0., 0.]);
        let result = run_boolean_solid(&outer, &inner, BooleanKind::Difference);
        validate(&result).unwrap();
        super::solid_orientation::certify(&result).unwrap();
        assert_eq!(boundary_edge_count(&result), 0);
        let euler = result.vertices.len() as isize - result.edges.len() as isize
            + result.faces.len() as isize;
        assert_eq!(euler, 0, "expected hollow 64-seg cylinder with euler == 0");
        assert!(
            spatial::check_intersections(&result).unwrap().is_empty(),
            "expected 0 self-intersections"
        );
        let expected_vol = signed_volume(&outer) - signed_volume(&inner) * (16.0 / 24.0);
        let actual_vol = signed_volume(&result);
        assert!(
            (actual_vol - expected_vol).abs() < 1e-2,
            "expected volume {expected_vol:.6}, got {actual_vol:.6}"
        );
    }
}

/// Side of an oriented plane. Both publishes separated components in one mesh.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CutSide {
    Positive,
    Negative,
    Both,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn cut(
    source: &PolyMesh,
    out: &mut PolyMesh,
    origin: [f32; 3],
    normal: [f32; 3],
    keep: CutSide,
    cap: bool,
    material: u32,
    separation: f32,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<BTreeMap<String, Vec<FaceId>>, ModelError> {
    if origin.iter().chain(&normal).any(|x| !x.is_finite())
        || normal == [0.; 3]
        || !separation.is_finite()
        || separation < 0.
        || (keep == CutSide::Both && separation == 0.)
        || (keep != CutSide::Both && separation != 0.)
    {
        return Err(invalid(
            "plane cut requires finite origin, nonzero normal, and positive separation only when retaining both sides",
        ));
    }
    let unit_shift_p =
        common_dyadic_shift32(source.vertices.values().flatten().chain(origin.iter()));
    let unit_shift_n = common_dyadic_shift32(normal.iter());
    let unit_shift_uv = common_dyadic_shift32(
        source
            .faces
            .values()
            .flat_map(|f| f.corner_uvs.iter().flatten()),
    );
    let plane = if let (Some(ni), Some(pi)) = (
        scaled_dyadic32_i128(normal[0], unit_shift_n).and_then(|x| {
            scaled_dyadic32_i128(normal[1], unit_shift_n)
                .and_then(|y| scaled_dyadic32_i128(normal[2], unit_shift_n).map(|z| [x, y, z]))
        }),
        scaled_dyadic32_i128(origin[0], unit_shift_p).and_then(|x| {
            scaled_dyadic32_i128(origin[1], unit_shift_p)
                .and_then(|y| scaled_dyadic32_i128(origin[2], unit_shift_p).map(|z| [x, y, z]))
        }),
    ) && let Some(wi) = ni[0]
        .checked_mul(pi[0])
        .and_then(|a| ni[1].checked_mul(pi[1]).and_then(|b| a.checked_add(b)))
        .and_then(|ab| ni[2].checked_mul(pi[2]).and_then(|c| ab.checked_add(c)))
    {
        Plane::from_i128(ni, wi)
    } else {
        let n = normal.map(|v| scaled_dyadic32_big(v, unit_shift_n));
        let p = origin.map(|v| scaled_dyadic32_big(v, unit_shift_p));
        let w = (0..3).map(|k| &n[k] * &p[k]).sum();
        Plane::new(n, w)
    };
    let mut budget = Budget {
        limit: MAX_SOLID_WORK,
        depth_limit: 192,
        work: 0,
        fragments: 0,
    };
    let mut positive = vec![];
    let mut negative = vec![];
    for polygon in input(source, true, false, true, unit_shift_p, unit_shift_uv)? {
        // A coplanar outward face bounds material on its inward side.
        plane.split(
            polygon,
            CoplanarRouting::SwappedFrontBack,
            &mut positive,
            &mut negative,
            &mut budget,
        )?;
    }
    out.vertices.clear();
    out.faces.clear();
    out.edges.clear();
    recipes.clear();
    provenance.clear();
    let mut roles = BTreeMap::from([
        ("faces".into(), vec![]),
        ("positive".into(), vec![]),
        ("negative".into(), vec![]),
        ("caps".into(), vec![]),
    ]);
    let len = dot(normal.map(f64::from), normal.map(f64::from)).sqrt();
    let unit = normal.map(|x| f64::from(x) / len);
    for (side, mut polygons) in [(CutSide::Positive, positive), (CutSide::Negative, negative)] {
        if keep != CutSide::Both && keep != side {
            continue;
        }
        conform(&mut polygons, &mut budget)?;
        let mut half = PolyMesh {
            next_id: out.next_id,
            ..PolyMesh::default()
        };
        let mut pr = BTreeMap::new();
        let mut pv = BTreeMap::new();
        materialize(
            source,
            &mut half,
            BooleanKind::Intersection,
            &PolyMesh::default(),
            &BTreeMap::new(),
            &polygons,
            unit_shift_p,
            unit_shift_uv,
            None,
            &mut budget,
            &mut pr,
            &mut pv,
        )?;
        let sign = if side == CutSide::Positive { 1. } else { -1. };
        if cap {
            let caps = cap_boundaries(&mut half, unit.map(|x| -sign * x), material)?;
            roles.get_mut("caps").unwrap().extend(&caps);
            for id in caps {
                pv.insert(id, vec![]);
            }
        }
        if separation > 0. {
            for (&v, p) in &mut half.vertices {
                *p = std::array::from_fn(|k| {
                    (f64::from(p[k]) + sign * unit[k] * f64::from(separation) * 0.5) as f32
                });
                pr.get_mut(&v).unwrap().offset = *p;
            }
        }
        rebuild_edges(&mut half)?;
        validate(&half)?;
        if cap {
            super::solid_orientation::certify(&half)?;
        }
        let name = if side == CutSide::Positive {
            "positive"
        } else {
            "negative"
        };
        roles.get_mut(name).unwrap().extend(half.faces.keys());
        roles.get_mut("faces").unwrap().extend(half.faces.keys());
        out.next_id = half.next_id;
        out.vertices.extend(half.vertices);
        out.faces.extend(half.faces);
        out.edges.extend(half.edges);
        recipes.extend(pr);
        provenance.extend(pv);
    }
    Ok(roles)
}

fn shoelace_sign_2d(pts: &[[f32; 2]], cap_shift: &mut Option<u32>, all_vals: &[[f32; 2]]) -> i8 {
    let n = pts.len();
    let mut area_f64 = 0.0f64;
    let mut mag_f64 = 0.0f64;
    for i in 0..n {
        let a = pts[i].map(f64::from);
        let b = pts[(i + 1) % n].map(f64::from);
        let p0 = a[0] * b[1];
        let p1 = a[1] * b[0];
        area_f64 += p0 - p1;
        mag_f64 += p0.abs() + p1.abs();
    }
    let err = (16.0 + 2.0 * n as f64) * f64::EPSILON * mag_f64 + 64.0 * f64::MIN_POSITIVE;
    if area_f64.is_finite() && mag_f64.is_finite() && area_f64.abs() > err {
        return if area_f64 > 0.0 { 1 } else { -1 };
    }
    let shift = *cap_shift.get_or_insert_with(|| common_dyadic_shift32(all_vals.iter().flatten()));
    let try_i128 = || -> Option<i8> {
        let mut area = 0i128;
        for i in 0..n {
            let ax = scaled_dyadic32_i128(pts[i][0], shift)?;
            let ay = scaled_dyadic32_i128(pts[i][1], shift)?;
            let bx = scaled_dyadic32_i128(pts[(i + 1) % n][0], shift)?;
            let by = scaled_dyadic32_i128(pts[(i + 1) % n][1], shift)?;
            let term = ax.checked_mul(by)?.checked_sub(ay.checked_mul(bx)?)?;
            area = area.checked_add(term)?;
        }
        Some(if area > 0 {
            1
        } else if area < 0 {
            -1
        } else {
            0
        })
    };
    if let Some(sign) = try_i128() {
        return sign;
    }
    let area: BigInt = (0..n)
        .map(|i| {
            let ax = scaled_dyadic32_big(pts[i][0], shift);
            let ay = scaled_dyadic32_big(pts[i][1], shift);
            let bx = scaled_dyadic32_big(pts[(i + 1) % n][0], shift);
            let by = scaled_dyadic32_big(pts[(i + 1) % n][1], shift);
            ax * by - ay * bx
        })
        .sum();
    if area.is_positive() {
        1
    } else if area.is_negative() {
        -1
    } else {
        0
    }
}

fn ray_contains_2d(
    ring: &[[f32; 2]],
    p: [f32; 2],
    cap_shift: &mut Option<u32>,
    all_vals: &[[f32; 2]],
) -> bool {
    let pf = p.map(f64::from);
    let mut inside = false;
    let n = ring.len();
    for i in 0..n {
        let a = ring[i];
        let b = ring[(i + 1) % n];
        // f32 -> f64 is lossless, so y comparisons are exact.
        let af = a.map(f64::from);
        let bf = b.map(f64::from);
        if (af[1] > pf[1]) != (bf[1] > pf[1]) {
            let dy_pos = bf[1] > af[1];
            let dx_ab = bf[0] - af[0];
            let dy_ab = bf[1] - af[1];
            let dx_ap = pf[0] - af[0];
            let dy_ap = pf[1] - af[1];
            let det = dx_ab * dy_ap - dy_ab * dx_ap;
            let mag = (bf[0].abs() + af[0].abs()) * (pf[1].abs() + af[1].abs())
                + (bf[1].abs() + af[1].abs()) * (pf[0].abs() + af[0].abs());
            let crosses = if det.is_finite()
                && mag.is_finite()
                && det.abs() > 64.0 * f64::EPSILON * mag + 64.0 * f64::MIN_POSITIVE
            {
                (det > 0.0) == dy_pos
            } else {
                let shift = *cap_shift
                    .get_or_insert_with(|| common_dyadic_shift32(all_vals.iter().flatten()));
                let try_i128 = || -> Option<bool> {
                    let ax = scaled_dyadic32_i128(a[0], shift)?;
                    let ay = scaled_dyadic32_i128(a[1], shift)?;
                    let bx = scaled_dyadic32_i128(b[0], shift)?;
                    let by = scaled_dyadic32_i128(b[1], shift)?;
                    let px = scaled_dyadic32_i128(p[0], shift)?;
                    let py = scaled_dyadic32_i128(p[1], shift)?;
                    let d = bx
                        .checked_sub(ax)?
                        .checked_mul(py.checked_sub(ay)?)?
                        .checked_sub(by.checked_sub(ay)?.checked_mul(px.checked_sub(ax)?)?)?;
                    Some(if dy_pos { d > 0 } else { d < 0 })
                };
                if let Some(c) = try_i128() {
                    c
                } else {
                    let ax = scaled_dyadic32_big(a[0], shift);
                    let ay = scaled_dyadic32_big(a[1], shift);
                    let bx = scaled_dyadic32_big(b[0], shift);
                    let by = scaled_dyadic32_big(b[1], shift);
                    let px = scaled_dyadic32_big(p[0], shift);
                    let py = scaled_dyadic32_big(p[1], shift);
                    let d = (&bx - &ax) * (&py - &ay) - (&by - &ay) * (&px - &ax);
                    if dy_pos {
                        d.is_positive()
                    } else {
                        d.is_negative()
                    }
                }
            };
            if crosses {
                inside = !inside;
            }
        }
    }
    inside
}

// Cap every boundary cycle, grouping holes by exact projected containment. The
// source was closed, so every newly open boundary belongs to the cutting plane.
fn cap_boundaries(
    m: &mut PolyMesh,
    normal: [f64; 3],
    material: u32,
) -> Result<Vec<FaceId>, ModelError> {
    let mut incidence =
        HashMap::<[VertexId; 2], (u8, [VertexId; 2])>::with_capacity(m.faces.len() * 2);
    for f in m.faces.values() {
        f.for_each_boundary_edge(|e| {
            incidence
                .entry(key(e))
                .and_modify(|(count, _)| *count = count.saturating_add(1))
                .or_insert((1, e));
        })?;
    }
    let mut next = BTreeMap::new();
    for &(_, e) in incidence.values().filter(|&&(c, _)| c == 1) {
        if next.insert(e[1], e[0]).is_some() {
            return Err(unsupported("cut boundary branches"));
        }
    }
    let mut rings = vec![];
    while let Some((&start, _)) = next.first_key_value() {
        let mut ring = vec![];
        let mut v = start;
        loop {
            ring.push(v);
            v = next
                .remove(&v)
                .ok_or_else(|| unsupported("cut boundary is open or pinched"))?;
            if v == start {
                break;
            }
        }
        if !(3..=64).contains(&ring.len()) || rings.len() >= 64 {
            return Err(unsupported(
                "cut cap exceeds 64 rings or 3..64 corners per ring",
            ));
        }
        rings.push(ring);
    }
    let axis = (0..3)
        .max_by(|&a, &b| normal[a].abs().total_cmp(&normal[b].abs()))
        .unwrap();
    let u = (axis + 1) % 3;
    let v = (axis + 2) % 3;
    let projected: Vec<Vec<[f32; 2]>> = rings
        .iter()
        .map(|r| {
            r.iter()
                .map(|&id| [m.vertices[&id][u], m.vertices[&id][v]])
                .collect()
        })
        .collect();
    let all_pts: Vec<[f32; 2]> = projected.iter().flatten().copied().collect();
    let mut cap_shift: Option<u32> = None;
    let outer = projected
        .iter()
        .map(|r| {
            let sign = shoelace_sign_2d(r, &mut cap_shift, &all_pts);
            if sign == 0 {
                return Err(unsupported("cut cap has zero projected area"));
            }
            Ok((sign > 0) == (normal[axis] > 0.))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut holes = BTreeMap::<usize, Vec<usize>>::new();
    for i in 0..rings.len() {
        if outer[i] {
            continue;
        }
        // Choose the innermost containing outer loop (nested solid islands allowed).
        let mut candidates = Vec::new();
        for j in 0..rings.len() {
            if outer[j] && ray_contains_2d(&projected[j], projected[i][0], &mut cap_shift, &all_pts)
            {
                candidates.push(j);
            }
        }
        let mut owner = None;
        for &j in &candidates {
            let mut contains_other = false;
            for &k in &candidates {
                if k != j
                    && ray_contains_2d(&projected[j], projected[k][0], &mut cap_shift, &all_pts)
                {
                    contains_other = true;
                    break;
                }
            }
            if !contains_other {
                owner = Some(j);
                break;
            }
        }
        let owner =
            owner.ok_or_else(|| unsupported("cut hole has no unambiguous containing cap"))?;
        holes.entry(owner).or_default().push(i);
    }
    let mut caps = vec![];
    for i in 0..rings.len() {
        if !outer[i] {
            continue;
        }
        let mut vertices = rings[i].clone();
        let mut starts = vec![];
        for &h in holes.get(&i).into_iter().flatten() {
            starts.push(vertices.len() as u32);
            vertices.extend(&rings[h]);
        }
        if starts.len() > 16 {
            return Err(unsupported("cut cap exceeds 16 holes"));
        }
        let uv = vertices
            .iter()
            .map(|id| [m.vertices[id][u], m.vertices[id][v]])
            .collect();
        let id = add_face(m, vertices, uv, material)?;
        let f = m.faces.get_mut(&id).unwrap();
        f.hole_names = (0..starts.len()).map(|i| format!("cut_hole_{i}")).collect();
        f.hole_starts = starts;
        caps.push(id);
    }
    rebuild_edges(m)?;
    for e in m.edges.values_mut() {
        if incidence
            .get(&key(e.vertices))
            .is_some_and(|&(count, _)| count == 1)
        {
            e.seam = true;
        }
    }
    Ok(caps)
}
