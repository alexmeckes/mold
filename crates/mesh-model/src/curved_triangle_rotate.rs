//! Explicit shape-changing diagonal rotation on a convex two-triangle chart.
use super::*;

// Directed-rounding intervals keep geometric bounds conservative even when a
// caller supplies a bound close to the represented geometry's actual change.
#[derive(Clone, Copy)]
struct Interval {
    lo: f64,
    hi: f64,
}
impl Interval {
    fn point(v: f64) -> Self {
        Self { lo: v, hi: v }
    }
    fn zero(self) -> bool {
        self.lo == 0. && self.hi == 0.
    }
    fn add(self, b: Self) -> Self {
        if self.zero() {
            return b;
        }
        if b.zero() {
            return self;
        }
        Self {
            lo: (self.lo + b.lo).next_down(),
            hi: (self.hi + b.hi).next_up(),
        }
    }
    fn neg(self) -> Self {
        Self {
            lo: -self.hi,
            hi: -self.lo,
        }
    }
    fn sub(self, b: Self) -> Self {
        if self.lo == self.hi && b.lo == b.hi && self.lo == b.lo {
            return Self::point(0.);
        }
        self.add(b.neg())
    }
    fn mul(self, b: Self) -> Self {
        if self.zero() || b.zero() {
            return Self::point(0.);
        }
        let p = [
            self.lo * b.lo,
            self.lo * b.hi,
            self.hi * b.lo,
            self.hi * b.hi,
        ];
        Self {
            lo: p.into_iter().fold(f64::INFINITY, f64::min).next_down(),
            hi: p.into_iter().fold(f64::NEG_INFINITY, f64::max).next_up(),
        }
    }
    fn div_positive(self, b: Self) -> Result<Self, ModelError> {
        if b.lo <= 0. || !b.hi.is_finite() {
            return Err(unsupported(
                "triangle rotation chart is numerically ambiguous",
            ));
        }
        Ok(self.mul(Self {
            lo: (1. / b.hi).next_down(),
            hi: (1. / b.lo).next_up(),
        }))
    }
    fn square(self) -> Self {
        if self.zero() {
            return self;
        }
        Self {
            lo: if self.lo <= 0. && self.hi >= 0. {
                0.
            } else {
                (self.lo * self.lo)
                    .min(self.hi * self.hi)
                    .next_down()
                    .max(0.)
            },
            hi: (self.lo * self.lo).max(self.hi * self.hi).next_up(),
        }
    }
    fn sqrt(self) -> Self {
        if self.zero() {
            return self;
        }
        Self {
            lo: self.lo.max(0.).sqrt().next_down().max(0.),
            hi: self.hi.sqrt().next_up(),
        }
    }
}
type Vector = [Interval; 3];
fn delta(a: [f32; 3], b: [f32; 3]) -> Vector {
    std::array::from_fn(|k| Interval::point(f64::from(a[k])).sub(Interval::point(f64::from(b[k]))))
}
fn vector_cross(a: Vector, b: Vector) -> Vector {
    std::array::from_fn(|k| {
        a[(k + 1) % 3]
            .mul(b[(k + 2) % 3])
            .sub(a[(k + 2) % 3].mul(b[(k + 1) % 3]))
    })
}
fn vector_dot(a: Vector, b: Vector) -> Interval {
    (0..3).fold(Interval::point(0.), |sum, k| sum.add(a[k].mul(b[k])))
}
fn length(a: Vector) -> Interval {
    a.into_iter()
        .fold(Interval::point(0.), |sum, v| sum.add(v.square()))
        .sqrt()
}
fn normal(points: [[f32; 3]; 3]) -> Vector {
    vector_cross(delta(points[1], points[0]), delta(points[2], points[0]))
}
fn same_axis(a: Vector, b: Vector) -> bool {
    (0..3).any(|axis| {
        (0..3)
            .filter(|&k| k != axis)
            .all(|k| a[k].zero() && b[k].zero())
            && ((a[axis].lo > 0. && b[axis].lo > 0.) || (a[axis].hi < 0. && b[axis].hi < 0.))
    })
}

// Enclose cos(degrees * pi / 180) without relying on platform transcendental
// accuracy. These neighboring binary64 numbers bracket mathematical pi. On
// [0, pi], Taylor's degree-33 remainder is at most x^34 / 34! because every
// derivative of cosine has magnitude <= 1. Odd coefficients vanish.
fn cosine_threshold(degrees: f32) -> Result<Interval, ModelError> {
    let pi = Interval {
        lo: f64::from_bits(0x4009_21fb_5444_2d18),
        hi: f64::from_bits(0x4009_21fb_5444_2d19),
    };
    let x = Interval::point(f64::from(degrees))
        .mul(pi)
        .div_positive(Interval::point(180.))?;
    let x2 = x.square();
    let mut term = Interval::point(1.);
    let mut sum = term;
    for k in 1..=16 {
        term = term
            .mul(x2)
            .div_positive(Interval::point(f64::from((2 * k - 1) * (2 * k))))?;
        sum = if k % 2 == 0 {
            sum.add(term)
        } else {
            sum.sub(term)
        };
    }
    let remainder = term.mul(x2).div_positive(Interval::point(33. * 34.))?.hi;
    Ok(sum.add(Interval {
        lo: -remainder,
        hi: remainder,
    }))
}

fn audit(
    points: [[f32; 3]; 4],
    max_deviation: f32,
    max_normal_angle_degrees: f32,
) -> Result<(), ModelError> {
    let [a, b, c, d] = points;
    let old = [normal([a, b, c]), normal([b, a, d])];
    let new = [normal([c, d, b]), normal([d, c, a])];
    if vector_dot(old[0], old[1]).lo <= 0. || vector_dot(new[0], new[1]).lo <= 0. {
        return Err(unsupported(
            "triangle rotation requires acute source and candidate folds",
        ));
    }
    // The chosen f64 vector defines the chart exactly; its computation need not
    // be exact. Every subsequent statement about that chart is interval checked.
    let mut chart = [0.; 3];
    for triangle in [[a, b, c], [b, a, d]] {
        let n = cross(sub(triangle[1], triangle[0]), sub(triangle[2], triangle[0]));
        let len = dot(n, n).sqrt();
        if !len.is_finite() || len <= 0. {
            return Err(unsupported(
                "triangle rotation has a degenerate source triangle",
            ));
        }
        for k in 0..3 {
            chart[k] += n[k] / len;
        }
    }
    let chart = chart.map(Interval::point);
    let chart_length = length(chart);
    if chart_length.lo <= 0.
        || old
            .into_iter()
            .chain(new)
            .any(|n| vector_dot(chart, n).lo <= 0.)
    {
        return Err(unsupported(
            "triangle rotation requires a strictly convex unfolded chart",
        ));
    }
    let ab = delta(b, a);
    let cd = delta(d, c);
    let ca = delta(c, a);
    let mut denominator = vector_dot(chart, vector_cross(ab, cd));
    let mut t_numerator = vector_dot(chart, vector_cross(ca, cd));
    let mut u_numerator = vector_dot(chart, vector_cross(ca, ab));
    if denominator.hi < 0. {
        denominator = denominator.neg();
        t_numerator = t_numerator.neg();
        u_numerator = u_numerator.neg();
    }
    let t = t_numerator.div_positive(denominator)?;
    let u = u_numerator.div_positive(denominator)?;
    if t.lo <= 0. || t.hi >= 1. || u.lo <= 0. || u.hi >= 1. {
        return Err(unsupported(
            "triangle rotation diagonals must cross strictly inside the chart",
        ));
    }
    // Both surfaces are graphs over the same convex chart. Their difference is
    // affine on the four cells cut by the two diagonals. It vanishes at all four
    // boundary corners, so its maximum absolute height is at this crossing.
    // Pairing points with the same chart coordinate proves BOTH directed surface
    // distance bounds, including triangle interiors, rather than vertex samples.
    let height = vector_dot(chart, delta(a, c))
        .add(t.mul(vector_dot(chart, ab)))
        .sub(u.mul(vector_dot(chart, cd)))
        .div_positive(chart_length)?;
    let deviation = height.lo.abs().max(height.hi.abs());
    if !deviation.is_finite() || deviation > f64::from(max_deviation) {
        return Err(unsupported("triangle rotation exceeds max_deviation"));
    }
    // All four old/new triangle pairs overlap on a positive-area refinement
    // cell, so their constant geometric normals bound the entire normal field.
    let threshold = cosine_threshold(max_normal_angle_degrees)?;
    for x in old {
        for y in new {
            if same_axis(x, y) || max_normal_angle_degrees == 180. {
                continue;
            }
            let cosine = vector_dot(x, y).div_positive(length(x).mul(length(y)))?;
            if !cosine.lo.is_finite() || cosine.lo < threshold.hi {
                return Err(unsupported(
                    "triangle rotation exceeds max_normal_angle_degrees",
                ));
            }
        }
    }
    Ok(())
}

fn channel<const N: usize>(
    faces: [&PolyFace; 2],
    values: [Option<&Vec<[f32; N]>>; 2],
) -> Result<Option<BTreeMap<VertexId, [f32; N]>>, ModelError> {
    if values[0].is_none() && values[1].is_none() {
        return Ok(None);
    }
    let mut result = BTreeMap::new();
    for (face, values) in faces.into_iter().zip(values) {
        let values = values.ok_or_else(|| {
            unsupported("triangle rotation requires matching corner-channel presence")
        })?;
        for (&vertex, &value) in face.vertices.iter().zip(values) {
            if result
                .insert(vertex, value)
                .is_some_and(|old: [f32; N]| old.map(f32::to_bits) != value.map(f32::to_bits))
            {
                return Err(unsupported(
                    "triangle rotation cannot cross a corner-channel discontinuity",
                ));
            }
        }
    }
    Ok(Some(result))
}

pub(crate) fn build(
    source: &PolyMesh,
    edge: EdgeId,
    max_deviation: f32,
    max_normal_angle_degrees: f32,
) -> Result<OperationPlan, ModelError> {
    if !max_deviation.is_finite()
        || max_deviation < 0.
        || !max_normal_angle_degrees.is_finite()
        || !(0. ..=180.).contains(&max_normal_angle_degrees)
    {
        return Err(invalid(
            "triangle rotation requires finite nonnegative deviation and an angle in 0..180 degrees",
        ));
    }
    dissolve::preflight(source)?;
    let e = source
        .edges
        .get(&edge)
        .ok_or_else(|| invalid("missing triangle rotation edge"))?;
    if e.seam || e.crease != 0. {
        return Err(unsupported(
            "triangle rotation cannot replace a protected edge",
        ));
    }
    let incident = source
        .faces
        .iter()
        .filter(|(_, f)| {
            f.boundary_corner_pairs().is_ok_and(|pairs| {
                pairs
                    .iter()
                    .any(|&(i, j)| key([f.vertices[i], f.vertices[j]]) == key(e.vertices))
            })
        })
        .collect::<Vec<_>>();
    if incident.len() != 2
        || incident.iter().any(|(_, f)| {
            f.vertices.len() != 3 || !f.hole_starts.is_empty() || f.quad_diagonal.is_some()
        })
    {
        return Err(unsupported(
            "triangle rotation requires two ordinary triangles",
        ));
    }
    let [(&f1, x), (&f2, y)] = [incident[0], incident[1]];
    if x.material != y.material || x.shading != y.shading {
        return Err(unsupported(
            "triangle rotation requires matching material and shading",
        ));
    }
    let k = (0..3)
        .find(|&k| key([x.vertices[k], x.vertices[(k + 1) % 3]]) == key(e.vertices))
        .unwrap();
    let [a, b, c] = [
        x.vertices[k],
        x.vertices[(k + 1) % 3],
        x.vertices[(k + 2) % 3],
    ];
    let Some(&d) = y.vertices.iter().find(|&&v| v != a && v != b) else {
        return Err(unsupported(
            "triangle rotation requires four distinct vertices",
        ));
    };
    if [a, b, c, d].into_iter().collect::<BTreeSet<_>>().len() != 4
        || !(0..3).any(|k| y.vertices[k] == b && y.vertices[(k + 1) % 3] == a)
    {
        return Err(unsupported(
            "triangle rotation requires an oriented four-vertex disk",
        ));
    }
    if source
        .edges
        .values()
        .any(|other| key(other.vertices) == key([c, d]))
    {
        return Err(unsupported(
            "triangle rotation alternate diagonal already exists",
        ));
    }
    let uv = channel([x, y], [Some(&x.corner_uvs), Some(&y.corner_uvs)])?.unwrap();
    let uv1 = channel(
        [x, y],
        [
            source.game_attributes.uv1.get(&f1),
            source.game_attributes.uv1.get(&f2),
        ],
    )?;
    let colors = channel(
        [x, y],
        [
            source.game_attributes.colors.get(&f1),
            source.game_attributes.colors.get(&f2),
        ],
    )?;
    audit(
        [a, b, c, d].map(|v| source.vertices[&v]),
        max_deviation,
        max_normal_angle_degrees,
    )?;
    let mut mesh = source.clone();
    for (id, ring) in [(f1, vec![c, d, b]), (f2, vec![d, c, a])] {
        let mut face = x.clone();
        face.corner_uvs = ring.iter().map(|v| uv[v]).collect();
        face.vertices = ring;
        if let Some(values) = &uv1 {
            mesh.game_attributes
                .uv1
                .insert(id, face.vertices.iter().map(|v| values[v]).collect());
        }
        if let Some(values) = &colors {
            mesh.game_attributes
                .colors
                .insert(id, face.vertices.iter().map(|v| values[v]).collect());
        }
        mesh.faces.insert(id, face);
    }
    rebuild_edges(&mut mesh)?;
    let rotated = mesh
        .edges
        .iter()
        .find_map(|(&id, e)| (key(e.vertices) == key([c, d])).then_some(id))
        .unwrap();
    // Full candidate contact/overlap validation also covers every outside face.
    let mut p = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([("faces".into(), vec![f1, f2])]),
        BTreeMap::from([(f1, vec![f1, f2]), (f2, vec![f1, f2])]),
    )?;
    p.positions = source.vertices.keys().copied().map(copy_recipe).collect();
    p.edge_roles.insert("rotated".into(), vec![rotated]);
    Ok(p)
}
