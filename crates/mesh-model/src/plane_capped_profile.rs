//! Retained authored XY loops capped by two affine height planes.
use super::*;
use num_bigint::BigInt;
use num_traits::{Signed, Zero};
use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Hole<T = f64> {
    pub name: String,
    pub points: Vec<[T; 2]>,
}
/// Cap ear ordering; neither policy changes source coordinates or guarantees a
/// global minimum triangle quality.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum CapTriangulation {
    #[default]
    LegacyFirstEar,
    QualityEarsV1,
}
impl CapTriangulation {
    pub fn is_legacy(&self) -> bool {
        *self == Self::LegacyFirstEar
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params<T = f64> {
    pub outer: Vec<[T; 2]>,
    pub holes: Vec<Hole<T>>,
    /// [intercept, x_slope, y_slope], evaluated as (intercept+x_slope*x)+y_slope*y.
    pub lower: [T; 3],
    pub upper: [T; 3],
    pub coordinate_bound: T,
    pub max_rounding_error: T,
    pub material: u32,
    #[serde(default, skip_serializing_if = "CapTriangulation::is_legacy")]
    pub cap_triangulation: CapTriangulation,
}
impl<T> Params<T> {
    pub fn check_structure(&self) -> Result<(), ModelError> {
        if !(3..=64).contains(&self.outer.len()) || self.holes.len() > 8 {
            return Err(unsupported(
                "plane_capped_profile requires 3..64 outer points and 0..8 holes",
            ));
        }
        let mut names = BTreeSet::new();
        for h in &self.holes {
            if !(3..=64).contains(&h.points.len())
                || h.name.is_empty()
                || h.name.len() > 48
                || h.name == "outer"
                || !h.name.as_bytes()[0].is_ascii_alphabetic()
                || !h
                    .name
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'_')
                || !names.insert(&h.name)
            {
                return Err(invalid(
                    "plane_capped_profile holes require 3..64 points and unique 1..48 ASCII names starting with a letter (outer is reserved)",
                ));
            }
        }
        Ok(())
    }
}
// Every finite f64 is an integer multiple of 2^-1074. Predicates operate on
// these exact integers, never on rounded authoring coordinates or tolerances.
fn exact(v: f64) -> BigInt {
    let bits = v.to_bits();
    let exponent = ((bits >> 52) & 2047) as usize;
    let mantissa = bits & 0x000f_ffff_ffff_ffff;
    let n = if exponent == 0 {
        BigInt::from(mantissa)
    } else {
        BigInt::from(mantissa | (1u64 << 52)) << (exponent - 1)
    };
    if bits >> 63 != 0 { -n } else { n }
}
type Point = [BigInt; 2];
fn orient(a: &Point, b: &Point, c: &Point) -> BigInt {
    (&b[0] - &a[0]) * (&c[1] - &a[1]) - (&b[1] - &a[1]) * (&c[0] - &a[0])
}
fn on(a: &Point, b: &Point, p: &Point) -> bool {
    orient(a, b, p).is_zero()
        && (0..2).all(|k| {
            p[k] >= a[k].clone().min(b[k].clone()) && p[k] <= a[k].clone().max(b[k].clone())
        })
}
fn intersect(a: &Point, b: &Point, c: &Point, d: &Point) -> bool {
    if (0..2).any(|k| {
        a[k].clone().max(b[k].clone()) < c[k].clone().min(d[k].clone())
            || c[k].clone().max(d[k].clone()) < a[k].clone().min(b[k].clone())
    }) {
        return false;
    }
    let (x, y, z, w) = (
        orient(a, b, c),
        orient(a, b, d),
        orient(c, d, a),
        orient(c, d, b),
    );
    (x.signum() != y.signum()
        && !x.is_zero()
        && !y.is_zero()
        && z.signum() != w.signum()
        && !z.is_zero()
        && !w.is_zero())
        || on(a, b, c)
        || on(a, b, d)
        || on(c, d, a)
        || on(c, d, b)
}
fn pairs(r: &Range<usize>) -> impl Iterator<Item = (usize, usize)> + '_ {
    r.clone()
        .map(|i| (i, if i + 1 == r.end { r.start } else { i + 1 }))
}
fn inside(p: &[Point], r: &Range<usize>, q: &Point) -> bool {
    let mut winding = 0;
    for (a, b) in pairs(r) {
        if on(&p[a], &p[b], q) {
            return false;
        }
        let o = orient(&p[a], &p[b], q);
        if p[a][1] <= q[1] && p[b][1] > q[1] && o.is_positive() {
            winding += 1
        }
        if p[a][1] > q[1] && p[b][1] <= q[1] && o.is_negative() {
            winding -= 1
        }
    }
    winding != 0
}
fn check_authored(p: &[Point], ranges: &[Range<usize>]) -> Result<(), ModelError> {
    for (i, r) in ranges.iter().enumerate() {
        let mut area = BigInt::zero();
        for (a, b) in pairs(r) {
            area += &p[a][0] * &p[b][1] - &p[a][1] * &p[b][0];
            let next = if b + 1 == r.end { r.start } else { b + 1 };
            if orient(&p[a], &p[b], &p[next]).is_zero() {
                return Err(invalid(
                    "plane_capped_profile conservatively rejects collinear or repeated authored corners",
                ));
            }
            for (c, d) in pairs(r) {
                if c <= a || c == b || d == a {
                    continue;
                }
                if intersect(&p[a], &p[b], &p[c], &p[d]) {
                    return Err(invalid(
                        "plane_capped_profile authored loop self-crosses or touches",
                    ));
                }
            }
        }
        if (i == 0 && !area.is_positive()) || (i > 0 && !area.is_negative()) {
            return Err(invalid(
                "plane_capped_profile requires CCW outer and CW holes",
            ));
        }
        if i > 0 && !inside(p, &ranges[0], &p[r.start]) {
            return Err(invalid(
                "plane_capped_profile authored hole must be strictly inside outer",
            ));
        }
        for other in &ranges[..i] {
            for (a, b) in pairs(r) {
                for (c, d) in pairs(other) {
                    if intersect(&p[a], &p[b], &p[c], &p[d]) {
                        return Err(invalid(
                            "plane_capped_profile authored loops cross or touch",
                        ));
                    }
                }
            }
            if other.start != 0 && (inside(p, other, &p[r.start]) || inside(p, r, &p[other.start]))
            {
                return Err(invalid("plane_capped_profile nested or overlapping holes"));
            }
        }
    }
    Ok(())
}
impl Params {
    pub fn lower(&self) -> Result<indexed_surface::Params, ModelError> {
        self.check_structure()?;
        if !self.coordinate_bound.is_finite()
            || self.coordinate_bound <= 0.
            || !self.max_rounding_error.is_finite()
            || self.max_rounding_error < 0.
            || self.lower.iter().chain(&self.upper).any(|v| !v.is_finite())
        {
            return Err(invalid(
                "plane_capped_profile requires finite planes and valid precision bounds",
            ));
        }
        let mut xy = Vec::new();
        let mut ranges = Vec::new();
        for ring in std::iter::once(&self.outer).chain(self.holes.iter().map(|h| &h.points)) {
            let start = xy.len();
            xy.extend_from_slice(ring);
            ranges.push(start..xy.len());
        }
        if xy.iter().flatten().any(|v| !v.is_finite()) {
            return Err(invalid(
                "plane_capped_profile requires finite XY coordinates",
            ));
        }
        let authored = xy.iter().map(|p| p.map(exact)).collect::<Vec<_>>();
        check_authored(&authored, &ranges)?;
        let checked = |v| {
            let represented = mesh_core::checked_f32(
                v,
                self.coordinate_bound,
                self.max_rounding_error,
            )
            .map_err(|_| {
                unsupported("plane_capped_profile exceeds authored coordinate precision bounds")
            })?;
            if v != 0. && represented == 0. {
                return Err(unsupported(
                    "plane_capped_profile nonzero coordinate underflows f32",
                ));
            }
            Ok(represented)
        };
        let represented = xy
            .iter()
            .map(|p| Ok([checked(p[0])?, checked(p[1])?]))
            .collect::<Result<Vec<_>, ModelError>>()?;
        // Select ears valid in both domains. A nearly collinear authored triple
        // can acquire the opposite orientation after checked f32 conversion;
        // choosing it first and rejecting the whole completed triangulation loses
        // valid profiles that admit another diagonal. Keep the final audit too.
        let accepts =
            |t: [usize; 3]| orient(&authored[t[0]], &authored[t[1]], &authored[t[2]]).is_positive();
        // Preserve legacy triangulation and rejection ordering for omitted policy.
        let legacy_triangles = self
            .cap_triangulation
            .is_legacy()
            .then(|| profile::triangulate_boundaries_checked(&represented, &ranges, 1., accepts))
            .transpose()?;
        let mut positions = Vec::with_capacity(2 * xy.len());
        let mut upper = Vec::with_capacity(xy.len());
        let mut represented_positions = Vec::with_capacity(2 * xy.len());
        let mut represented_upper = Vec::with_capacity(xy.len());
        for (i, &[x, y]) in xy.iter().enumerate() {
            let eval = |p: [f64; 3]| (p[0] + p[1] * x) + p[2] * y;
            let lo = eval(self.lower);
            let hi = eval(self.upper);
            if !lo.is_finite() || !hi.is_finite() || hi <= lo {
                return Err(invalid(
                    "plane_capped_profile upper must be finite and strictly above lower at every authored point",
                ));
            }
            let represented_lo = checked(lo)?;
            let represented_hi = checked(hi)?;
            if represented_lo >= represented_hi {
                return Err(unsupported(
                    "plane_capped_profile represented upper must remain strictly above lower",
                ));
            }
            positions.push([x, y, lo]);
            upper.push([x, y, hi]);
            let [rx, ry] = represented[i].map(f64::from);
            represented_positions.push([rx, ry, f64::from(represented_lo)]);
            represented_upper.push([rx, ry, f64::from(represented_hi)]);
        }
        let layer = positions.len();
        positions.extend(upper);
        represented_positions.extend(represented_upper);
        let triangles = match legacy_triangles {
            Some(triangles) => triangles,
            None => {
                profile::triangulate_boundaries_ranked(&represented, &ranges, 1., accepts, |t| {
                    Some(
                        [&positions, &represented_positions]
                            .into_iter()
                            .flat_map(|points| {
                                [0, layer]
                                    .map(|offset| triangle_shape(t.map(|i| points[i + offset])))
                            })
                            .fold(1., f64::min),
                    )
                })?
            }
        };
        if triangles.iter().copied().any(|t| !accepts(t)) {
            return Err(unsupported(
                "plane_capped_profile represented triangulation changes authored orientation",
            ));
        }
        let mut faces = Vec::new();
        let mut groups = BTreeMap::<String, Vec<u32>>::new();
        let mut face = |names: &[&str], indices: Vec<usize>| {
            let id = faces.len() as u32;
            for name in names {
                groups.entry((*name).into()).or_default().push(id)
            }
            faces.push(indices.into_iter().map(|i| i as u32).collect());
        };
        for t in triangles {
            face(&["bottom"], vec![t[2], t[1], t[0]]);
            face(&["top"], t.iter().map(|i| i + layer).collect());
        }
        let mut vertex_groups = BTreeMap::from([
            ("bottom".into(), (0..layer as u32).collect()),
            ("top".into(), (layer as u32..2 * layer as u32).collect()),
        ]);
        for (i, r) in ranges.iter().enumerate() {
            let name = if i == 0 {
                "outer".into()
            } else {
                format!("hole_{}", self.holes[i - 1].name)
            };
            for (a, b) in pairs(r) {
                face(&["walls", &name], vec![a, b, b + layer, a + layer]);
            }
            vertex_groups.insert(
                name,
                r.clone()
                    .chain(r.clone().map(|i| i + layer))
                    .map(|i| i as u32)
                    .collect(),
            );
        }
        Ok(indexed_surface::Params {
            positions,
            faces,
            face_groups: groups,
            vertex_groups,
            coordinate_bound: self.coordinate_bound,
            max_rounding_error: self.max_rounding_error,
            material: self.material,
        })
    }
}

// Cross-based normalized shape avoids the subtractive Gram determinant. Exact
// predicates remain responsible for eligibility; this approximate score orders
// eligible ears only, including on both differently tilted cap planes.
fn triangle_shape([a, b, c]: [[f64; 3]; 3]) -> f64 {
    let ab = std::array::from_fn(|k| b[k] - a[k]);
    let ac = std::array::from_fn(|k| c[k] - a[k]);
    let bc = std::array::from_fn(|k| c[k] - b[k]);
    let area = cross(ab, ac);
    let denominator = dot(ab, ab) + dot(ac, ac) + dot(bc, bc);
    let shape = 2. * 3f64.sqrt() * dot(area, area).sqrt() / denominator;
    if shape.is_finite() {
        shape.clamp(0., 1.)
    } else {
        0.
    }
}
