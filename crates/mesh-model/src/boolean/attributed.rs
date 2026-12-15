//! Opt-in exact per-origin affine optional charts. Positions stay in BSP V.p
//! units (one unit =2^-149); channel values use actual rational model values.
use super::*;
const BITS: u64 = 4096;
fn bounded(value: R) -> Result<R, ModelError> {
    if value.numer().bits() > BITS || value.denom().bits() > BITS {
        Err(unsupported(
            "attributed Boolean channel exceeds 4096-bit exact chart budget",
        ))
    } else {
        Ok(value)
    }
}
fn real(value: f32) -> R {
    R::from_float(f64::from(value)).expect("validated finite channel")
}
struct Field<const N: usize, const UNIT_RANGE: bool> {
    values: Vec<[f32; N]>,
    samples: [[R; N]; 3],
    constant_bits: Option<[f32; N]>,
    varying: bool,
}
impl<const N: usize, const UNIT_RANGE: bool> Field<N, UNIT_RANGE> {
    fn new(
        values: &[[f32; N]],
        basis: [usize; 3],
        budget: &mut Budget,
    ) -> Result<Self, ModelError> {
        let mut constant = true;
        let mut varying = false;
        for value in values {
            for k in 0..N {
                budget.tick()?;
                constant &= value[k].to_bits() == values[0][k].to_bits();
                varying |= value[k] != values[0][k];
            }
        }
        Ok(Self {
            values: values.to_vec(),
            samples: basis.map(|i| values[i].map(real)),
            constant_bits: constant.then_some(values[0]),
            varying,
        })
    }
    fn evaluate(&self, weights: &[R; 2], budget: &mut Budget) -> Result<[R; N], ModelError> {
        let mut result = Vec::with_capacity(N);
        for k in 0..N {
            budget.tick()?;
            let a = bounded(&weights[0] * bounded(&self.samples[1][k] - &self.samples[0][k])?)?;
            let b = bounded(&weights[1] * bounded(&self.samples[2][k] - &self.samples[0][k])?)?;
            result.push(bounded(bounded(&self.samples[0][k] + a)? + b)?);
        }
        Ok(result.try_into().ok().unwrap())
    }
    fn publish(
        &self,
        corner: Option<usize>,
        weights: &[R; 2],
        budget: &mut Budget,
    ) -> Result<[f32; N], ModelError> {
        if let Some(i) = corner {
            return Ok(self.values[i]);
        }
        if let Some(value) = self.constant_bits {
            return Ok(value);
        }
        let exact = self.evaluate(weights, budget)?;
        let mut result = [0.; N];
        for k in 0..N {
            if UNIT_RANGE {
                budget.tick()?;
                if exact[k] < R::from_integer(0.into()) || exact[k] > R::from_integer(1.into()) {
                    return Err(unsupported("attributed Boolean exact RGBA exceeds [0,1]"));
                }
            }
            // Exact nearest-f32 is bounded to31 binary-search comparisons; charge32.
            for _ in 0..32 {
                budget.tick()?;
            }
            result[k] = plane_trim::nearest_f32(&exact[k])
                .map_err(|_| unsupported("attributed Boolean channel is outside finite f32"))?;
        }
        Ok(result)
    }
}
struct Chart {
    points: Vec<[R; 3]>,
    corners: Vec<([R; 3], usize)>,
    axes: [usize; 2],
    origin: [R; 2],
    ab: [R; 2],
    ac: [R; 2],
    determinant: R,
    uv1: Option<Field<2, false>>,
    colors: Option<Field<4, true>>,
}
impl Chart {
    fn corner(&self, point: &[R; 3], budget: &mut Budget) -> Result<Option<usize>, ModelError> {
        let (mut lo, mut hi) = (0, self.corners.len());
        while lo < hi {
            // A lexicographic position comparison has at most three rational comparisons.
            for _ in 0..3 {
                budget.tick()?;
            }
            let mid = lo + (hi - lo) / 2;
            match self.corners[mid].0.cmp(point) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => return Ok(Some(self.corners[mid].1)),
            }
        }
        Ok(None)
    }
    fn weights(&self, p: &[R; 3], budget: &mut Budget) -> Result<[R; 2], ModelError> {
        budget.tick()?;
        let d = [
            bounded(&p[self.axes[0]] - &self.origin[0])?,
            bounded(&p[self.axes[1]] - &self.origin[1])?,
        ];
        let u = bounded(
            bounded(bounded(&d[0] * &self.ac[1])? - bounded(&d[1] * &self.ac[0])?)?
                / &self.determinant,
        )?;
        let v = bounded(
            bounded(bounded(&self.ab[0] * &d[1])? - bounded(&self.ab[1] * &d[0])?)?
                / &self.determinant,
        )?;
        Ok([u, v])
    }
    fn new(mesh: &PolyMesh, id: FaceId, budget: &mut Budget) -> Result<Option<Self>, ModelError> {
        budget.tick()?;
        let uv = mesh.game_attributes.uv1.get(&id);
        let colors = mesh.game_attributes.colors.get(&id);
        if uv.is_none() && colors.is_none() {
            return Ok(None);
        }
        let face = &mesh.faces[&id];
        let n = face.vertices.len();
        if uv.is_some_and(|v| v.len() != n) || colors.is_some_and(|v| v.len() != n) {
            return Err(unsupported(
                "attributed Boolean requires complete per-corner channel presence on each origin",
            ));
        }
        let basis = face_triangles(mesh, face)?[0];
        let mut points = Vec::with_capacity(n);
        for v in &face.vertices {
            budget.tick()?;
            points.push(mesh.vertices[v].map(rational));
        }
        let mut corners = points
            .iter()
            .cloned()
            .enumerate()
            .map(|(i, p)| (p, i))
            .collect::<Vec<_>>();
        let mut comparisons = 0usize;
        corners.sort_by(|a, b| {
            comparisons += 1;
            a.0.cmp(&b.0)
        });
        for _ in 0..comparisons {
            for _ in 0..3 {
                budget.tick()?;
            }
        }
        for pair in corners.windows(2) {
            budget.tick()?;
            if pair[0].0 == pair[1].0 {
                return Err(unsupported(
                    "attributed Boolean origin has ambiguous coincident corners",
                ));
            }
        }
        let [a, b, c] = basis.map(|i| &points[i]);
        let zero = R::from_integer(0.into());
        let mut axes = None;
        for [x, y] in [[0, 1], [1, 2], [2, 0]] {
            budget.tick()?;
            if (&b[x] - &a[x]) * (&c[y] - &a[y]) - (&b[y] - &a[y]) * (&c[x] - &a[x]) != zero {
                axes = Some([x, y]);
                break;
            }
        }
        let axes = axes.ok_or_else(|| {
            unsupported("attributed Boolean origin has no exact nondegenerate chart")
        })?;
        let origin = axes.map(|k| a[k].clone());
        let ab = axes.map(|k| &b[k] - &a[k]);
        let ac = axes.map(|k| &c[k] - &a[k]);
        let determinant = bounded(&ab[0] * &ac[1] - &ab[1] * &ac[0])?;
        let uv1 = uv.map(|v| Field::new(v, basis, budget)).transpose()?;
        let colors = colors.map(|v| Field::new(v, basis, budget)).transpose()?;
        if uv1.as_ref().is_some_and(|f| f.varying) || colors.as_ref().is_some_and(|f| f.varying) {
            let d = std::array::from_fn::<_, 3, _>(|k| &b[k] - &a[k]);
            let e = std::array::from_fn::<_, 3, _>(|k| &c[k] - &a[k]);
            let normal = [
                &d[1] * &e[2] - &d[2] * &e[1],
                &d[2] * &e[0] - &d[0] * &e[2],
                &d[0] * &e[1] - &d[1] * &e[0],
            ];
            for p in &points {
                let mut distance = R::from_integer(0.into());
                for k in 0..3 {
                    budget.tick()?;
                    distance = bounded(distance + bounded(&normal[k] * bounded(&p[k] - &a[k])?)?)?;
                }
                if distance != zero {
                    return Err(unsupported(
                        "attributed Boolean varying channels require exactly planar originating faces",
                    ));
                }
            }
        }
        let chart = Self {
            points,
            corners,
            axes,
            origin,
            ab,
            ac,
            determinant,
            uv1,
            colors,
        };
        for (i, p) in chart.points.iter().enumerate() {
            let weights = chart.weights(p, budget)?;
            if let Some(field) = &chart.uv1 {
                if field.evaluate(&weights, budget)? != field.values[i].map(real) {
                    return Err(unsupported(
                        "attributed Boolean UV1 must be exactly affine on each originating face",
                    ));
                }
            }
            if let Some(field) = &chart.colors {
                if field.evaluate(&weights, budget)? != field.values[i].map(real) {
                    return Err(unsupported(
                        "attributed Boolean RGBA must be exactly affine on each originating face",
                    ));
                }
            }
        }
        Ok(Some(chart))
    }
}
pub(super) struct Charts<'a> {
    source: &'a PolyMesh,
    operand: &'a PolyMesh,
    source_cache: BTreeMap<FaceId, Option<Chart>>,
    operand_cache: BTreeMap<FaceId, Option<Chart>>,
    invalid_chart: bool,
}
impl<'a> Charts<'a> {
    pub(super) fn new(source: &'a PolyMesh, operand: &'a PolyMesh) -> Self {
        Self {
            source,
            operand,
            source_cache: BTreeMap::new(),
            operand_cache: BTreeMap::new(),
            invalid_chart: false,
        }
    }
    pub(super) fn invalid_chart(&self) -> bool {
        self.invalid_chart
    }
    pub(super) fn reject_coalescing(
        &self,
        polygons: &[Polygon],
        budget: &mut Budget,
    ) -> Result<(), ModelError> {
        let mut attrs = false;
        for p in polygons {
            budget.tick()?;
            let (m, id) = match p.origin {
                Origin::Source(id) => (self.source, id),
                Origin::Operand(id) => (self.operand, id),
            };
            attrs |= m.game_attributes.uv1.contains_key(&id)
                || m.game_attributes.colors.contains_key(&id);
        }
        if !attrs {
            return Ok(());
        }
        let mut represented = BTreeMap::<[u32; 3], [R; 3]>::new();
        for p in polygons {
            for v in &p.v {
                budget.tick()?;
                let bits = [
                    rounded(&v.p[0])?.to_bits(),
                    rounded(&v.p[1])?.to_bits(),
                    rounded(&v.p[2])?.to_bits(),
                ];
                if represented
                    .insert(bits, v.p.clone())
                    .is_some_and(|old| old != v.p)
                {
                    return Err(unsupported(
                        "attributed Boolean rejects exact vertices requiring f32 coalescing",
                    ));
                }
            }
        }
        Ok(())
    }
    pub(super) fn transfer(
        &mut self,
        polygon: &Polygon,
        out: &mut PolyMesh,
        child: FaceId,
        budget: &mut Budget,
    ) -> Result<(), ModelError> {
        let result = self.transfer_fields(polygon, out, child, budget);
        // A field audit failure is terminal. A second geometry reconstruction
        // must not make an unresolved or unrepresentable sample disappear.
        self.invalid_chart |= result.is_err();
        result
    }
    fn transfer_fields(
        &mut self,
        polygon: &Polygon,
        out: &mut PolyMesh,
        child: FaceId,
        budget: &mut Budget,
    ) -> Result<(), ModelError> {
        let (mesh, id, cache) = match polygon.origin {
            Origin::Source(id) => (self.source, id, &mut self.source_cache),
            Origin::Operand(id) => (self.operand, id, &mut self.operand_cache),
        };
        if !cache.contains_key(&id) {
            let chart = Chart::new(mesh, id, budget)?;
            cache.insert(id, chart);
        }
        let Some(chart) = &cache[&id] else {
            return Ok(());
        };
        let mut uv = Vec::new();
        let mut colors = Vec::new();
        for v in &polygon.v {
            budget.tick()?;
            let corner = chart.corner(&v.p, budget)?;
            let weights = if corner.is_some() {
                [R::from_integer(0.into()), R::from_integer(0.into())]
            } else {
                chart.weights(&v.p, budget)?
            };
            if let Some(field) = &chart.uv1 {
                uv.push(field.publish(corner, &weights, budget)?);
            }
            if let Some(field) = &chart.colors {
                let value = field.publish(corner, &weights, budget)?;
                for component in value {
                    budget.tick()?;
                    if !(0. ..=1.).contains(&component) {
                        return Err(unsupported(
                            "attributed Boolean published RGBA is outside [0,1]",
                        ));
                    }
                }
                colors.push(value);
            }
        }
        if chart.uv1.is_some() {
            out.game_attributes.uv1.insert(child, uv);
        }
        if chart.colors.is_some() {
            out.game_attributes.colors.insert(child, colors);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn budget() -> Budget {
        Budget {
            limit: MAX_SOLID_WORK,
            depth_limit: 192,
            work: 0,
            fragments: 0,
        }
    }
    fn triangle() -> (PolyMesh, FaceId) {
        let mut m = PolyMesh::default();
        let vs = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]].map(|p| add_vertex(&mut m, p).unwrap());
        let f = add_face(&mut m, vs.to_vec(), vec![[0.; 2]; 3], 0).unwrap();
        (m, f)
    }
    #[test]
    fn attributed_chart_uses_true_rational_bsp_point_before_position_rounding() {
        let (mut m, f) = triangle();
        m.game_attributes
            .uv1
            .insert(f, vec![[-1., 0.], [2., 0.], [-1., 1.]]);
        let mut b = budget();
        let c = Chart::new(&m, f, &mut b).unwrap().unwrap();
        let p = [
            rational(1.) / R::from_integer(3.into()),
            rational(0.25),
            rational(0.),
        ];
        let w = c.weights(&p, &mut b).unwrap();
        let value = c
            .uv1
            .as_ref()
            .unwrap()
            .publish(c.corner(&p, &mut b).unwrap(), &w, &mut b)
            .unwrap();
        assert_eq!(value.map(f32::to_bits), [0f32.to_bits(), 0.25f32.to_bits()]);
        assert_ne!(3f64 * f64::from(rounded(&p[0]).unwrap()) - 1., 0.);
    }
    #[test]
    fn attributed_chart_midpoint_even_ties_and_authored_signed_zero_bits() {
        let (mut m, f) = triangle();
        let a = 1f32;
        let b = f32::from_bits(a.to_bits() + 1);
        let c = f32::from_bits(a.to_bits() + 2);
        m.game_attributes
            .uv1
            .insert(f, vec![[a, b], [b, c], [a, b]]);
        m.game_attributes
            .colors
            .insert(f, vec![[-0., 0.5, -0., 1.]; 3]);
        let mut work = budget();
        let chart = Chart::new(&m, f, &mut work).unwrap().unwrap();
        let p = [rational(0.5), rational(0.125), rational(0.)];
        let w = chart.weights(&p, &mut work).unwrap();
        assert_eq!(
            chart
                .uv1
                .as_ref()
                .unwrap()
                .publish(None, &w, &mut work)
                .unwrap()
                .map(f32::to_bits),
            [a.to_bits(), c.to_bits()]
        );
        assert_eq!(
            chart
                .colors
                .as_ref()
                .unwrap()
                .publish(None, &w, &mut work)
                .unwrap()
                .map(f32::to_bits),
            [-0f32, 0.5, -0., 1.].map(f32::to_bits)
        );
        let mut rows = vec![[0.; 2]; 3];
        rows[0] = [-0., 0.];
        rows[1] = [0., -0.];
        rows[2] = [-0., -0.];
        m.game_attributes.uv1.insert(f, rows.clone());
        let chart = Chart::new(&m, f, &mut work).unwrap().unwrap();
        for (i, p) in chart.points.iter().enumerate() {
            let corner = chart.corner(p, &mut work).unwrap();
            assert_eq!(corner, Some(i));
            assert_eq!(
                chart
                    .uv1
                    .as_ref()
                    .unwrap()
                    .publish(corner, &[real(0.), real(0.)], &mut work)
                    .unwrap()
                    .map(f32::to_bits),
                rows[i].map(f32::to_bits)
            );
        }
    }
    #[test]
    fn attributed_chart_rejects_exact_rgba_outside_range_even_when_it_rounds_to_zero() {
        let values = [[0., 0., 0., 1.], [1., 0., 0., 1.], [0., 1., 0., 1.]];
        let mut work = budget();
        let field = Field::<4, true>::new(&values, [0, 1, 2], &mut work).unwrap();
        let tiny = -R::new(1.into(), BigInt::from(1) << 300usize);
        assert_eq!(plane_trim::nearest_f32(&tiny).unwrap().abs(), 0.);
        let failure = field.publish(None, &[tiny, real(0.)], &mut work).unwrap_err();
        assert!(failure.to_string().contains("exact RGBA"));
    }
    #[test]
    fn attributed_chart_budgets_and_optional_coalescing_are_conservative() {
        let (mut m, f) = triangle();
        m.game_attributes.uv1.insert(f, vec![[0.; 2]; 3]);
        let mut b = budget();
        b.limit = 0;
        assert!(Chart::new(&m, f, &mut b).is_err());
        assert!(bounded(R::from_integer(BigInt::from(1) << 4096)).is_err());
        assert!(bounded(R::new(1.into(), BigInt::from(1) << 4096)).is_err());
        let p = rational(1.);
        let q = &p + R::from_integer(BigInt::from(1) << 124);
        assert_eq!(rounded(&p).unwrap(), rounded(&q).unwrap());
        let polygon = Polygon {
            v: vec![
                V {
                    p: [p, rational(0.), rational(0.)],
                    uv: [real(0.), real(0.)],
                },
                V {
                    p: [q, rational(0.), rational(0.)],
                    uv: [real(0.), real(0.)],
                },
            ],
            plane: Plane {
                n: [0.into(), 0.into(), 1.into()],
                w: 0.into(),
            },
            origin: Origin::Source(f),
            material: 0,
            shading: FaceShading::Flat,
        };
        let empty = PolyMesh::default();
        assert!(
            Charts::new(&m, &empty)
                .reject_coalescing(&[polygon.clone()], &mut budget())
                .unwrap_err()
                .to_string()
                .contains("coalescing")
        );
        m.game_attributes = Default::default();
        assert!(
            Charts::new(&m, &empty)
                .reject_coalescing(&[polygon], &mut budget())
                .is_ok()
        );
    }
}
