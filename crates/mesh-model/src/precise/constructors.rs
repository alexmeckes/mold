//! Bounded authored binary64 revolutions, sampled sweeps and matched-section lofts.
//! Topology is planned on the host; positions use immutable authored anchors and
//! the same audited local residual recipes as other precise operations.
use super::*;
use num_bigint::BigInt;
use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RevolveSource {
    /// Closed boundary in (nonnegative radius, height), about local Z.
    pub points: Vec<[f64; 2]>,
    #[serde(default)]
    pub material: u32,
    #[serde(default)]
    pub shading: FaceShading,
    #[serde(default)]
    pub colors: Option<Vec<[f32; 4]>>,
    #[serde(default)]
    pub uv1: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RevolveParams {
    pub angle_degrees: f64,
    pub segments: u32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SweepParams {
    pub path: Vec<[f64; 3]>,
    /// Projected local Y at the first station; subsequent frames are transported.
    pub up: [f64; 3],
    #[serde(default = "capped")]
    pub cap_ends: bool,
}
fn capped() -> bool {
    true
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LoftSource {
    pub sections: Vec<profile_solid::ProfileSource>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LoftParams {
    pub heights: Vec<f64>,
    #[serde(default = "capped")]
    pub cap_ends: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpenSweepSource {
    /// Open physical XY section; no implicit closing segment.
    pub points: Vec<[f64; 2]>,
    #[serde(default)]
    pub material: u32,
    #[serde(default)]
    pub shading: FaceShading,
    #[serde(default)]
    pub colors: Option<Vec<[f32; 4]>>,
    #[serde(default)]
    pub uv1: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpenSweepParams {
    pub path: Vec<[f64; 3]>,
    pub up: [f64; 3],
}

struct Section {
    feature: f64,
    points: Vec<[f64; 2]>,
    ranges: Vec<Range<usize>>,
    names: Vec<String>,
    colors: Option<Vec<[f32; 4]>>,
    material: u32,
    shading: FaceShading,
    uv1: bool,
}
fn colors_valid(colors: &Option<Vec<[f32; 4]>>, n: usize) -> bool {
    colors.as_ref().is_none_or(|c| {
        c.len() == n
            && c.iter()
                .flatten()
                .all(|x| x.is_finite() && (0. ..=1.).contains(x))
    })
}
fn section(source: &profile_solid::ProfileSource) -> Result<Section, ModelError> {
    if source.detail_roles {
        return Err(unsupported(
            "precise sweep/loft profiles require detail_roles:false; constructor roles use normalized corner correspondence",
        ));
    }
    let mut rings = vec![source.outer.clone()];
    rings.extend(source.holes.iter().map(|h| h.points.clone()));
    let n = rings.iter().map(Vec::len).sum::<usize>();
    if n > 64
        || source.holes.len() > 16
        || rings.iter().any(|r| !(3..=64).contains(&r.len()))
        || rings.iter().flatten().flatten().any(|x| !x.is_finite())
        || !colors_valid(&source.colors, n)
        || source.holes.iter().any(|h| {
            h.name.is_empty()
                || h.name.len() > 64
                || !h
                    .name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
        || source
            .holes
            .iter()
            .map(|h| &h.name)
            .collect::<BTreeSet<_>>()
            .len()
            != source.holes.len()
    {
        return Err(invalid(
            "precise constructor profile requires <=64 finite corners, <=16 unique named holes and valid corner colors",
        ));
    }
    let mut points = vec![];
    let mut ranges = vec![];
    let mut colors = source.colors.clone();
    for (k, ring) in rings.iter_mut().enumerate() {
        let start = points.len();
        // Exact winding in the authored f64 domain, including translated profiles.
        let range = 0..ring.len();
        let positive = super::profile_triangulation::winding(ring, &range)? > 0;
        if positive != (k == 0) {
            ring.reverse();
            if let Some(c) = &mut colors {
                c[start..start + ring.len()].reverse();
            }
        }
        points.extend_from_slice(ring);
        ranges.push(start..points.len());
    }
    super::profile_triangulation::check(&points, &ranges)?;
    let feature = authored_feature(&points, &ranges, true)?;
    Ok(Section {
        feature,
        points,
        ranges,
        names: source.holes.iter().map(|h| h.name.clone()).collect(),
        colors,
        material: source.material,
        shading: source.shading,
        uv1: source.uv1,
    })
}
// Exact squared distances use one shared power-of-two coordinate unit. A power-of-two
// lower bound avoids floating projection/cancellation hiding a narrow clearance.
fn distance_lower(numerator: BigInt, denominator: BigInt, unit_shift: u64) -> f64 {
    if numerator <= BigInt::from(0) || denominator <= BigInt::from(0) {
        return 0.;
    }
    // Squared physical distances multiply the integer ratio by 2^(2*(shift-1074)).
    let squared_unit_exponent = 2 * (unit_shift as i64 - 1074);
    let exponent = (numerator.bits() as i64 - 1 - denominator.bits() as i64
        + squared_unit_exponent)
        .div_euclid(2);
    match exponent {
        ..=-1075 => 0.,
        -1074..=-1023 => f64::from_bits(1u64 << (exponent + 1074)),
        -1022..=1023 => f64::from_bits(((exponent + 1023) as u64) << 52),
        _ => f64::INFINITY,
    }
}
fn point_segment_lower(p: &[BigInt; 2], a: &[BigInt; 2], b: &[BigInt; 2], unit_shift: u64) -> f64 {
    let e = [&b[0] - &a[0], &b[1] - &a[1]];
    let q = [&p[0] - &a[0], &p[1] - &a[1]];
    let length = &e[0] * &e[0] + &e[1] * &e[1];
    let projection = &q[0] * &e[0] + &q[1] * &e[1];
    if projection <= BigInt::from(0) {
        distance_lower(&q[0] * &q[0] + &q[1] * &q[1], BigInt::from(1), unit_shift)
    } else if projection >= length {
        let v = [&p[0] - &b[0], &p[1] - &b[1]];
        distance_lower(&v[0] * &v[0] + &v[1] * &v[1], BigInt::from(1), unit_shift)
    } else {
        let determinant = &e[0] * &q[1] - &e[1] * &q[0];
        distance_lower(&determinant * &determinant, length, unit_shift)
    }
}
// For n/d, the bit-length exponent e used by distance_lower guarantees
// n/d < 2^(e+2) in squared physical units. Its returned lower bound
// 2^floor(e/2) exceeds one quarter of the true distance before underflow.
// A gap above 4 * a positive representable bound cannot underflow or lower it.
// With a current bound of zero, only disjointness matters. Scaling a power of two is exact.
// Rounding a subtraction cannot turn a value <= that threshold into one above.
fn separated_beyond_clearance(
    a: [f64; 2],
    b: [f64; 2],
    c: [f64; 2],
    d: [f64; 2],
    current: f64,
) -> bool {
    let threshold = current * 4.;
    (0..2).any(|i| {
        c[i].min(d[i]) - a[i].max(b[i]) > threshold || a[i].min(b[i]) - c[i].max(d[i]) > threshold
    })
}
fn authored_feature(
    points: &[[f64; 2]],
    ranges: &[Range<usize>],
    closed: bool,
) -> Result<f64, ModelError> {
    let unit_shift = spatial::common_dyadic_shift64(points.iter().flatten());
    let exact = points
        .iter()
        .map(|p| p.map(|v| spatial::scaled_dyadic64(v, unit_shift)))
        .collect::<Vec<_>>();
    let edges = ranges
        .iter()
        .flat_map(|r| {
            r.clone().filter_map(|i| {
                if !closed && i + 1 == r.end {
                    None
                } else {
                    Some((i, if i + 1 == r.end { r.start } else { i + 1 }))
                }
            })
        })
        .collect::<Vec<_>>();
    let mut feature = f64::INFINITY;
    for (k, &(a, b)) in edges.iter().enumerate() {
        feature = feature.min(point_segment_lower(
            &exact[a], &exact[b], &exact[b], unit_shift,
        ));
        for &(c, d) in &edges[k + 1..] {
            if [c, d].contains(&a) || [c, d].contains(&b) {
                // Adjacent segments share an unavoidable zero distance, but
                // their other endpoints can expose an almost reversing hairpin.
                for (p, u, v) in [(a, c, d), (b, c, d), (c, a, b), (d, a, b)] {
                    if p != u && p != v {
                        feature = feature.min(point_segment_lower(
                            &exact[p], &exact[u], &exact[v], unit_shift,
                        ));
                    }
                }
                continue;
            }
            if separated_beyond_clearance(points[a], points[b], points[c], points[d], feature) {
                continue;
            }
            if super::profile_triangulation::intersect(points[a], points[b], points[c], points[d]) {
                return Err(unsupported(
                    "precise constructor authored section boundaries contact or cross",
                ));
            }
            for (p, u, v) in [(a, c, d), (b, c, d), (c, a, b), (d, a, b)] {
                feature = feature.min(point_segment_lower(
                    &exact[p], &exact[u], &exact[v], unit_shift,
                ));
            }
        }
    }
    if !feature.is_finite() || feature <= 0. {
        return Err(unsupported(
            "precise constructor authored section clearance cannot be audited",
        ));
    }
    Ok(feature)
}
fn unit(v: [f64; 3]) -> Result<[f64; 3], ModelError> {
    let n = norm(v);
    if !n.is_finite() || n == 0. {
        return Err(unsupported("precise constructor has a collapsed direction"));
    }
    Ok(v.map(|x| x / n))
}
type SectionFrame = ([f64; 3], [f64; 3]);

fn frames(path: &[[f64; 3]], up: [f64; 3]) -> Result<Vec<SectionFrame>, ModelError> {
    if !(2..=64).contains(&path.len())
        || path.iter().flatten().chain(&up).any(|x| !x.is_finite())
        || path.iter().enumerate().any(|(i, p)| path[..i].contains(p))
    {
        return Err(invalid(
            "precise sweep requires 2..64 distinct finite path stations and finite up",
        ));
    }
    let directions = path
        .windows(2)
        .map(|w| unit(sub(w[1], w[0])))
        .collect::<Result<Vec<_>, _>>()?;
    let mut tangents = vec![directions[0]];
    for d in directions.windows(2) {
        if dot(d[0], d[1]) <= -0.999 {
            return Err(unsupported("precise sweep path has an ambiguous reversal"));
        }
        tangents.push(unit(std::array::from_fn(|k| d[0][k] + d[1][k]))?);
    }
    tangents.push(*directions.last().unwrap());
    let projected = std::array::from_fn(|k| up[k] - dot(up, tangents[0]) * tangents[0][k]);
    if dot(projected, projected) <= dot(up, up) * 1e-12 {
        return Err(unsupported(
            "precise sweep up is parallel or ambiguous to first tangent",
        ));
    }
    let mut y = unit(projected)?;
    let mut result = vec![];
    for k in 0..path.len() {
        if k > 0 {
            let axis = cross(tangents[k - 1], tangents[k]);
            let cos = dot(tangents[k - 1], tangents[k]);
            if cos <= -0.999 {
                return Err(unsupported("precise sweep frame transport reverses"));
            }
            let a = cross(axis, y);
            let b = cross(axis, a);
            y = unit(std::array::from_fn(|i| y[i] + a[i] + b[i] / (1. + cos)))?;
            y = unit(std::array::from_fn(|i| {
                y[i] - dot(y, tangents[k]) * tangents[k][i]
            }))?;
        }
        result.push((unit(cross(y, tangents[k]))?, y));
    }
    Ok(result)
}
struct Builder {
    authored_feature: f64,
    source: PreciseMeshV1,
    mesh: PreciseMeshV1,
    anchors: BTreeMap<VertexId, [f64; 3]>,
    positions: Vec<PrecisePositionRecipeV1>,
    faces: BTreeMap<String, Vec<FaceId>>,
    vertices: BTreeMap<String, Vec<VertexId>>,
    boundary: BTreeMap<String, Vec<[VertexId; 2]>>,
}
impl Builder {
    fn new(source: &PreciseMeshV1, vertices: usize, faces: usize) -> Result<Self, ModelError> {
        validate(source)?;
        if vertices > 8192
            || faces > 8192
            || source.vertices.len() + vertices > 100000
            || source.faces.len() + faces > 100000
            || super::triangles(source)?.len() + 2 * faces > spatial::MAX_TRIANGLES
        {
            return Err(unsupported(
                "precise constructor exceeds 8192 generated vertices/faces or global entity/triangle budget",
            ));
        }
        source
            .next_id
            .checked_add((vertices + 5 * faces) as u64)
            .ok_or_else(|| invalid("precise constructor ID capacity exhausted"))?;
        Ok(Self {
            authored_feature: f64::INFINITY,
            source: source.clone(),
            mesh: source.clone(),
            anchors: BTreeMap::new(),
            positions: vec![],
            faces: BTreeMap::from([
                ("faces".into(), vec![]),
                ("sides".into(), vec![]),
                ("start_cap".into(), vec![]),
                ("end_cap".into(), vec![]),
            ]),
            vertices: BTreeMap::new(),
            boundary: BTreeMap::new(),
        })
    }
    fn alloc(&mut self) -> Result<u64, ModelError> {
        let id = self.mesh.next_id;
        self.mesh.next_id = id
            .checked_add(1)
            .ok_or_else(|| invalid("precise constructor ID capacity exhausted"))?;
        Ok(id)
    }
    fn vertex(&mut self, anchor: [f64; 3], target: [f64; 3]) -> Result<VertexId, ModelError> {
        let id = VertexId(self.alloc()?);
        let delta = sub(target, anchor);
        let residual = delta.map(|x| x as f32);
        let offset = std::array::from_fn(|k| (delta[k] - f64::from(residual[k])) as f32);
        self.mesh.vertices.insert(id, target);
        self.anchors.insert(id, anchor);
        self.positions.push(PrecisePositionRecipeV1 {
            vertex: id,
            anchor_vertex: id,
            anchor,
            residual,
            offset,
            target,
            max_error: 1.,
        });
        Ok(id)
    }
    fn face(
        &mut self,
        corners: &[(VertexId, usize, &Section)],
        roles: &[String],
    ) -> Result<(), ModelError> {
        let id = FaceId(self.alloc()?);
        let s = corners[0].2;
        let uv = if corners.len() == 3 {
            vec![[0., 0.], [1., 0.], [0., 1.]]
        } else {
            vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]]
        };
        self.mesh.faces.insert(
            id,
            PolyFace {
                vertices: corners.iter().map(|c| c.0).collect(),
                corner_uvs: uv.clone(),
                material: s.material,
                shading: s.shading,
                hole_starts: vec![],
                hole_names: vec![],
                quad_diagonal: (corners.len() == 4).then_some(QuadDiagonal::ZeroTwo),
            },
        );
        if s.colors.is_some() {
            self.mesh.game_attributes.colors.insert(
                id,
                corners
                    .iter()
                    .map(|c| c.2.colors.as_ref().unwrap()[c.1])
                    .collect(),
            );
        }
        if s.uv1 {
            self.mesh.game_attributes.uv1.insert(id, uv);
        }
        self.faces.get_mut("faces").unwrap().push(id);
        for role in roles {
            self.faces.entry(role.clone()).or_default().push(id);
        }
        Ok(())
    }
    fn cap(
        &mut self,
        row: &[VertexId],
        s: &Section,
        reverse: bool,
        role: &str,
    ) -> Result<(), ModelError> {
        for mut t in super::profile_triangulation::triangulate_boundaries(&s.points, &s.ranges, 1.)?
        {
            if reverse {
                t.swap(1, 2);
            }
            self.face(&t.map(|i| (row[i], i, s)), &[role.into()])?;
        }
        Ok(())
    }
    fn joins(
        &mut self,
        a: &[VertexId],
        b: &[VertexId],
        sa: &Section,
        sb: &Section,
        k: usize,
        closed: bool,
    ) -> Result<(), ModelError> {
        for (ring, r) in sa.ranges.iter().enumerate() {
            for i in r.clone() {
                if !closed && i + 1 == r.end {
                    continue;
                }
                let j = if i + 1 == r.end { r.start } else { i + 1 };
                let mut roles = vec![
                    "sides".into(),
                    format!("row_{k}"),
                    format!("ring_{k}.segment_{i}"),
                ];
                if closed {
                    roles.push(if ring == 0 {
                        "outer_walls".into()
                    } else {
                        format!("hole_walls.{}", sa.names[ring - 1])
                    });
                }
                self.face(
                    &[(a[i], i, sa), (a[j], j, sa), (b[j], j, sb), (b[i], i, sb)],
                    &roles,
                )?;
            }
        }
        Ok(())
    }
    fn boundaries(&mut self, rows: &[Vec<VertexId>], s: &Section, closed: bool) {
        for (k, row) in rows.iter().enumerate() {
            self.vertices.insert(format!("row_{k}"), row.clone());
        }
        for (name, row) in [
            ("start", rows.first().unwrap()),
            ("end", rows.last().unwrap()),
        ] {
            self.vertices.insert(name.into(), row.clone());
            let pairs = s
                .ranges
                .iter()
                .flat_map(|r| {
                    r.clone().filter_map(|i| {
                        if !closed && i + 1 == r.end {
                            None
                        } else {
                            Some([row[i], row[if i + 1 == r.end { r.start } else { i + 1 }]])
                        }
                    })
                })
                .collect();
            self.boundary.insert(name.into(), pairs);
        }
        if !closed {
            for (name, i) in [("left", 0), ("right", s.points.len() - 1)] {
                self.vertices
                    .insert(name.into(), rows.iter().map(|r| r[i]).collect());
                self.boundary.insert(
                    name.into(),
                    rows.windows(2).map(|r| [r[0][i], r[1][i]]).collect(),
                );
            }
        }
    }
    fn finish(mut self, closed: bool) -> Result<PreciseOperationPlanV1, ModelError> {
        super::subdivision::rebuild_edges(&mut self.mesh, &BTreeMap::new())?;
        for (id, e) in &mut self.mesh.edges {
            if !self.source.edges.contains_key(id) {
                e.seam = true;
            }
        }
        let scale = super::dimensional::feature(
            &self.mesh,
            &self.mesh.faces.keys().copied().collect::<Vec<_>>(),
        )?
        .min(self.authored_feature);
        if self.positions.iter().any(|r| {
            r.target
                .iter()
                .chain(&r.anchor)
                .any(|x| !x.is_finite() || x.abs() > scale * 1e8)
        }) {
            return Err(unsupported(
                "precise constructor target/anchor exceeds authored-clearance and mesh-feature numerical audit range 1e8",
            ));
        }
        for r in &mut self.positions {
            r.max_error = scale * 2e-6;
        }
        let edge_roles = self
            .boundary
            .into_iter()
            .map(|(name, pairs)| {
                let ids = pairs
                    .into_iter()
                    .filter_map(|p| {
                        self.mesh
                            .edges
                            .iter()
                            .find_map(|(id, e)| (key(e.vertices) == key(p)).then_some(*id))
                    })
                    .collect();
                (name, ids)
            })
            .collect();
        let checks = if closed {
            vec![PreciseGeometryCheckV1::ConstructedSolid {
                faces: self.faces["faces"].clone(),
            }]
        } else {
            vec![]
        };
        let plan = PreciseOperationPlanV1 {
            source: self.source,
            topology: self.mesh,
            authored_anchors: self.anchors,
            positions: self.positions,
            geometry_checks: checks,
            audit: None,
            output_roles: self.faces,
            vertex_roles: self.vertices,
            edge_roles,
            provenance: BTreeMap::new(),
        };
        validate_plan(&plan)?;
        execute_reference(&plan)?;
        Ok(plan)
    }
}
/// Check only the appended shell; unrelated source sheets remain permitted.
pub(super) fn check_solid(mesh: &PreciseMeshV1, faces: &[FaceId]) -> Result<(), ModelError> {
    if faces.is_empty()
        || faces.len() > 8192
        || faces.iter().copied().collect::<BTreeSet<_>>().len() != faces.len()
        || faces.iter().any(|f| !mesh.faces.contains_key(f))
    {
        return Err(invalid("invalid precise constructed-solid certificate"));
    }
    let mut component = mesh.clone();
    component.faces = faces.iter().map(|f| (*f, mesh.faces[f].clone())).collect();
    crate::solid_orientation::certify_precise(&component)
}
/// Append a closed or uncapped sampled profile sweep, retaining the source exactly.
pub fn profile_sweep(
    source: &PreciseMeshV1,
    profile: &profile_solid::ProfileSource,
    params: &SweepParams,
) -> Result<PreciseOperationPlanV1, ModelError> {
    let s = section(profile)?;
    let frames = frames(&params.path, params.up)?;
    let mut b = Builder::new(
        source,
        s.points.len() * frames.len(),
        s.points.len() * (frames.len() - 1) + 4 * s.points.len(),
    )?;
    b.authored_feature = s.feature;
    let mut rows = vec![];
    for (k, (x, y)) in frames.iter().enumerate() {
        rows.push(
            s.points
                .iter()
                .map(|p| {
                    b.vertex(
                        [p[0], p[1], 0.],
                        std::array::from_fn(|i| params.path[k][i] + x[i] * p[0] + y[i] * p[1]),
                    )
                })
                .collect::<Result<Vec<_>, _>>()?,
        );
    }
    for k in 0..rows.len() - 1 {
        b.joins(&rows[k], &rows[k + 1], &s, &s, k, true)?;
    }
    if params.cap_ends {
        b.cap(&rows[0], &s, true, "start_cap")?;
        b.cap(rows.last().unwrap(), &s, false, "end_cap")?;
    }
    b.boundaries(&rows, &s, true);
    b.finish(params.cap_ends)
}
/// Append matched XY sections at strictly increasing authored Z stations.
pub fn loft(
    source: &PreciseMeshV1,
    authored: &LoftSource,
    params: &LoftParams,
) -> Result<PreciseOperationPlanV1, ModelError> {
    if !(2..=32).contains(&authored.sections.len())
        || params.heights.len() != authored.sections.len()
        || params.heights.iter().any(|x| !x.is_finite())
        || params.heights.windows(2).any(|h| h[1] <= h[0])
    {
        return Err(invalid(
            "precise loft requires 2..32 sections and matching strictly increasing finite heights",
        ));
    }
    let sections = authored
        .sections
        .iter()
        .map(section)
        .collect::<Result<Vec<_>, _>>()?;
    let s = &sections[0];
    for t in &sections[1..] {
        if t.names != s.names
            || t.ranges.iter().map(Range::len).collect::<Vec<_>>()
                != s.ranges.iter().map(Range::len).collect::<Vec<_>>()
            || t.colors.is_some() != s.colors.is_some()
            || t.uv1 != s.uv1
            || t.material != s.material
            || t.shading != s.shading
        {
            return Err(unsupported(
                "precise loft requires matched ordered loops and consistent material/shading/attribute channels",
            ));
        }
    }
    let mut b = Builder::new(
        source,
        s.points.len() * sections.len(),
        s.points.len() * (sections.len() - 1) + 4 * s.points.len(),
    )?;
    b.authored_feature = sections
        .iter()
        .map(|s| s.feature)
        .fold(f64::INFINITY, f64::min);
    let mut rows = vec![];
    for (k, t) in sections.iter().enumerate() {
        rows.push(
            t.points
                .iter()
                .map(|p| b.vertex([p[0], p[1], 0.], [p[0], p[1], params.heights[k]]))
                .collect::<Result<Vec<_>, _>>()?,
        );
    }
    for k in 0..rows.len() - 1 {
        b.joins(
            &rows[k],
            &rows[k + 1],
            &sections[k],
            &sections[k + 1],
            k,
            true,
        )?;
    }
    if params.cap_ends {
        b.cap(&rows[0], s, true, "start_cap")?;
        b.cap(
            rows.last().unwrap(),
            sections.last().unwrap(),
            false,
            "end_cap",
        )?;
    }
    b.boundaries(&rows, s, true);
    b.finish(params.cap_ends)
}
/// Append a transported open-section quad sheet, suitable for precise quad shelling.
pub fn open_sweep(
    source: &PreciseMeshV1,
    authored: &OpenSweepSource,
    params: &OpenSweepParams,
) -> Result<PreciseOperationPlanV1, ModelError> {
    let n = authored.points.len();
    if !(2..=64).contains(&n)
        || authored.points.iter().flatten().any(|x| !x.is_finite())
        || !colors_valid(&authored.colors, n)
        || authored
            .points
            .iter()
            .enumerate()
            .any(|(i, p)| authored.points[..i].contains(p))
    {
        return Err(invalid(
            "precise open sweep requires 2..64 distinct finite section points and valid colors",
        ));
    }
    let s = Section {
        feature: authored_feature(&authored.points, std::slice::from_ref(&(0..n)), false)?,
        points: authored.points.clone(),
        ranges: std::iter::once(0..n).collect(),
        names: vec![],
        colors: authored.colors.clone(),
        material: authored.material,
        shading: authored.shading,
        uv1: authored.uv1,
    };
    let frames = frames(&params.path, params.up)?;
    let mut b = Builder::new(source, n * frames.len(), (n - 1) * (frames.len() - 1))?;
    b.authored_feature = s.feature;
    let mut rows = vec![];
    for (k, (x, y)) in frames.iter().enumerate() {
        rows.push(
            s.points
                .iter()
                .map(|p| {
                    b.vertex(
                        [p[0], p[1], 0.],
                        std::array::from_fn(|i| params.path[k][i] + x[i] * p[0] + y[i] * p[1]),
                    )
                })
                .collect::<Result<Vec<_>, _>>()?,
        );
    }
    for k in 0..rows.len() - 1 {
        b.joins(&rows[k], &rows[k + 1], &s, &s, k, false)?;
    }
    b.boundaries(&rows, &s, false);
    b.finish(false)
}
/// Append a closed full/partial revolution; zero radius is an exact axis contact.
pub fn revolve(
    source: &PreciseMeshV1,
    authored: &RevolveSource,
    params: &RevolveParams,
) -> Result<PreciseOperationPlanV1, ModelError> {
    if !params.angle_degrees.is_finite()
        || params.angle_degrees <= 0.
        || params.angle_degrees > 360.
        || !(3..=64).contains(&params.segments)
        || params.angle_degrees / f64::from(params.segments) >= 180.
        || authored.points.iter().any(|p| p[0] < 0.)
    {
        return Err(invalid(
            "precise revolve requires nonnegative radius, angle (0,360],3..64 segments with steps below 180 degrees",
        ));
    }
    let profile = profile_solid::ProfileSource {
        outer: authored.points.clone(),
        holes: vec![],
        detail_roles: false,
        material: authored.material,
        shading: authored.shading,
        colors: authored.colors.clone(),
        uv1: authored.uv1,
    };
    let s = section(&profile)?;
    let poles = s.points.iter().map(|p| p[0] == 0.).collect::<Vec<_>>();
    let np = poles.iter().filter(|p| **p).count();
    let chains = (0..poles.len())
        .filter(|i| poles[*i] && !poles[(*i + poles.len() - 1) % poles.len()])
        .count();
    if np == poles.len() || (np > 0 && (np != 2 || chains != 1)) {
        return Err(unsupported(
            "precise revolve requires zero or exactly two adjacent exact zero-radius axis corners",
        ));
    }
    let full = params.angle_degrees == 360.;
    let count = params.segments as usize;
    let nr = if full { count } else { count + 1 };
    let mut b = Builder::new(
        source,
        s.points.len() * nr,
        s.points.len() * count + 4 * s.points.len(),
    )?;
    b.authored_feature = s.feature;
    let mut rows: Vec<Vec<VertexId>> = vec![];
    for k in 0..nr {
        let theta = params.angle_degrees.to_radians() * k as f64 / count as f64;
        let (sin, cos) = theta.sin_cos();
        let mut row = vec![];
        for (i, p) in s.points.iter().enumerate() {
            row.push(if k > 0 && poles[i] {
                rows[0][i]
            } else {
                b.vertex([p[0], 0., p[1]], [p[0] * cos, p[0] * sin, p[1]])?
            });
        }
        rows.push(row);
    }
    for i in 0..s.points.len() {
        let j = (i + 1) % s.points.len();
        if poles[i] && poles[j] {
            continue;
        }
        for k in 0..count {
            let next = (k + 1) % nr;
            // (radius,height) CCW maps to inward profile orientation in XZ;
            // reversing the conventional strip produces the outward orbit.
            let raw = [
                (rows[k][i], i, &s),
                (rows[next][i], i, &s),
                (rows[next][j], j, &s),
                (rows[k][j], j, &s),
            ];
            let mut corners = vec![];
            for c in raw {
                if corners
                    .last()
                    .is_none_or(|p: &(VertexId, usize, &Section)| p.0 != c.0)
                {
                    corners.push(c);
                }
            }
            if corners.first().unwrap().0 == corners.last().unwrap().0 {
                corners.pop();
            }
            b.face(&corners, &["sides".into(), format!("surfaces.edge_{i}")])?;
        }
    }
    if !full {
        // XY section triangulation indices also index the authored radial-height plane.
        b.cap(&rows[0], &s, false, "start_cap")?;
        b.cap(rows.last().unwrap(), &s, true, "end_cap")?;
    }
    b.boundaries(&rows, &s, true);
    if full {
        b.vertices.insert("end".into(), rows[0].clone());
        b.boundary.insert("end".into(), b.boundary["start"].clone());
    }
    b.finish(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn profile() -> profile_solid::ProfileSource {
        profile_solid::ProfileSource {
            outer: vec![[-2., -2.], [2., -2.], [2., 2.], [-2., 2.]],
            holes: vec![profile_solid::ProfileHole {
                name: "bore".into(),
                points: vec![[-1., -1.], [-1., 1.], [1., 1.], [1., -1.]],
            }],
            material: 17,
            shading: FaceShading::Smooth,
            colors: Some(vec![[0.25, 0.5, 0.75, 1.]; 8]),
            uv1: true,
            detail_roles: false,
        }
    }
    fn volume(m: &PreciseMeshV1) -> f64 {
        // Translate the integral to an existing vertex to avoid world-origin cancellation.
        let o = *m.vertices.values().next().unwrap();
        super::super::triangles(m)
            .unwrap()
            .iter()
            .map(|(_, _, p)| dot(sub(p[0], o), cross(sub(p[1], o), sub(p[2], o))) / 6.)
            .sum()
    }
    fn closed(m: &PreciseMeshV1) {
        let mut owners = BTreeMap::new();
        for f in m.faces.values() {
            for (a, b) in f.boundary_corner_pairs().unwrap() {
                *owners
                    .entry(key([f.vertices[a], f.vertices[b]]))
                    .or_insert(0) += 1;
            }
        }
        assert!(owners.values().all(|n| *n == 2));
    }
    fn orbit(points: Vec<[f64; 2]>, angle: f64) -> PreciseOperationPlanV1 {
        revolve(
            &PreciseMeshV1::default(),
            &RevolveSource {
                points,
                material: 9,
                shading: FaceShading::Smooth,
                colors: None,
                uv1: true,
            },
            &RevolveParams {
                angle_degrees: angle,
                segments: 16,
            },
        )
        .unwrap()
    }
    #[test]
    fn partial_and_full_orbits_have_independent_polygon_integral_volume() {
        for angle in [127., 360.] {
            let p = orbit(vec![[1., 0.], [3., 0.], [3., 2.], [1., 2.]], angle);
            let m = execute_reference(&p).unwrap();
            let expected = 16. * (angle.to_radians() / 16.).sin() * (9. - 1.);
            assert!((volume(&m) - expected).abs() < 1e-10);
            assert_eq!(p.output_roles["start_cap"].is_empty(), angle == 360.);
            closed(&m);
        }
    }
    #[test]
    fn exact_axis_poles_share_vertices_and_near_axis_is_not_snapped() {
        let p = orbit(vec![[0., 0.], [2., 0.], [2., 3.], [0., 3.]], 360.);
        let m = execute_reference(&p).unwrap();
        assert_eq!(m.vertices.len(), 34);
        assert_eq!(
            m.vertices
                .values()
                .filter(|p| p[0] == 0. && p[1] == 0.)
                .count(),
            2
        );
        assert_eq!(
            m.faces.values().filter(|f| f.vertices.len() == 3).count(),
            32
        );
        assert!((volume(&m) - 16. * (std::f64::consts::TAU / 16.).sin() * 6.).abs() < 1e-10);
        closed(&m);
        let tiny = orbit(vec![[1e-5, 0.], [2., 0.], [2., 3.], [1e-5, 3.]], 360.);
        assert_eq!(tiny.topology.vertices.len(), 64);
    }
    #[test]
    fn hollow_straight_sweep_has_area_times_length_and_retains_fields() {
        let p = profile_sweep(
            &PreciseMeshV1::default(),
            &profile(),
            &SweepParams {
                path: vec![[0., 0., 0.], [0., 0., 5.]],
                up: [0., 1., 0.],
                cap_ends: true,
            },
        )
        .unwrap();
        let m = execute_reference(&p).unwrap();
        assert!((volume(&m) - 60.).abs() < 1e-10);
        closed(&m);
        assert_eq!(p.output_roles["hole_walls.bore"].len(), 4);
        assert!(
            m.faces
                .values()
                .all(|f| f.material == 17 && f.shading == FaceShading::Smooth)
        );
        assert_eq!(m.game_attributes.colors.len(), m.faces.len());
        assert_eq!(m.game_attributes.uv1.len(), m.faces.len());
    }
    #[test]
    fn bent_hollow_sweep_uses_averaged_tangent_frames() {
        let p = profile_sweep(
            &PreciseMeshV1::default(),
            &profile(),
            &SweepParams {
                path: vec![[0., 0., 0.], [0., 0., 8.], [8., 0., 8.]],
                up: [0., 1., 0.],
                cap_ends: true,
            },
        )
        .unwrap();
        let m = execute_reference(&p).unwrap();
        closed(&m);
        let middle = &p.vertex_roles["row_1"];
        let q = m.vertices[&middle[0]];
        assert!((q[0] + 2f64.sqrt()).abs() < 1e-6);
        assert!((q[2] - (8. + 2f64.sqrt())).abs() < 1e-6);
        assert_eq!(q[1], -2.);
    }
    #[test]
    fn matched_hollow_loft_obeys_frustum_integral() {
        let a = profile();
        let mut b = a.clone();
        for q in b
            .outer
            .iter_mut()
            .chain(b.holes.iter_mut().flat_map(|h| &mut h.points))
        {
            for x in q {
                *x *= 2.;
            }
        }
        let p = loft(
            &PreciseMeshV1::default(),
            &LoftSource {
                sections: vec![a, b],
            },
            &LoftParams {
                heights: vec![0., 3.],
                cap_ends: true,
            },
        )
        .unwrap();
        let m = execute_reference(&p).unwrap();
        assert!((volume(&m) - 84.).abs() < 1e-10);
        closed(&m);
    }
    #[test]
    fn open_quad_sweep_can_be_shelled_and_preserves_unrelated_source() {
        let authored = OpenSweepSource {
            points: vec![[-1., 0.], [0., 0.], [1., 0.]],
            material: 4,
            shading: FaceShading::Flat,
            colors: None,
            uv1: true,
        };
        let p = open_sweep(
            &PreciseMeshV1::default(),
            &authored,
            &OpenSweepParams {
                path: vec![[0., 0., 0.], [0., 0., 3.]],
                up: [0., 1., 0.],
            },
        )
        .unwrap();
        let sheet = execute_reference(&p).unwrap();
        assert_eq!(p.output_roles["faces"].len(), 2);
        for role in ["start", "end", "left", "right"] {
            assert!(!p.edge_roles[role].is_empty());
        }
        let shell = plan_quad_shell(
            &sheet,
            &p.output_roles["faces"],
            &PreciseQuadShellParams {
                thickness: 0.25,
                placement: crate::variable_shell::ShellPlacement::Centered,
                weights: vec![],
            },
        )
        .unwrap();
        let solid = execute_reference(&shell).unwrap();
        assert!((volume(&solid) - 1.5).abs() < 1e-6);
        closed(&solid);
        let mut distant = profile();
        for q in distant
            .outer
            .iter_mut()
            .chain(distant.holes.iter_mut().flat_map(|h| &mut h.points))
        {
            q[0] += 20.;
        }
        let appended = profile_sweep(
            &sheet,
            &distant,
            &SweepParams {
                path: vec![[0., 0., 0.], [0., 0., 5.]],
                up: [0., 1., 0.],
                cap_ends: true,
            },
        )
        .unwrap();
        let result = execute_reference(&appended).unwrap();
        for (v, q) in &sheet.vertices {
            assert_eq!(result.vertices[v].map(f64::to_bits), q.map(f64::to_bits));
        }
        for (f, q) in &sheet.faces {
            assert_eq!(&result.faces[f], q);
        }
    }
    #[test]
    fn translated_small_section_retains_authored_binary64_spacing() {
        let mut s = profile();
        s.holes.clear();
        s.colors = None;
        s.outer = vec![
            [4.123456789, 0.],
            [4.123456889, 0.],
            [4.123456889, 1e-7],
            [4.123456789, 1e-7],
        ];
        let p = profile_sweep(
            &PreciseMeshV1::default(),
            &s,
            &SweepParams {
                path: vec![[0., 0., 0.], [0., 0., 1e-7]],
                up: [0., 1., 0.],
                cap_ends: true,
            },
        )
        .unwrap();
        let m = execute_reference(&p).unwrap();
        let ids = &p.vertex_roles["row_0"];
        assert_eq!(m.vertices[&ids[0]][0].to_bits(), s.outer[0][0].to_bits());
        assert_eq!(m.vertices[&ids[1]][0].to_bits(), s.outer[1][0].to_bits());
        assert_eq!(m.vertices[&ids[0]][0] as f32, m.vertices[&ids[1]][0] as f32);
    }
    #[test]
    fn invalid_path_correspondence_crossing_and_axis_contacts_reject() {
        let source = PreciseMeshV1::default();
        let before = source.clone();
        for path in [
            vec![[0., 0., 0.], [0., 0., 0.]],
            vec![[0., 0., 0.], [0., 0., 5.], [0., 0., -1.]],
        ] {
            assert!(
                profile_sweep(
                    &source,
                    &profile(),
                    &SweepParams {
                        path,
                        up: [0., 1., 0.],
                        cap_ends: true
                    }
                )
                .is_err()
            );
        }
        assert!(
            profile_sweep(
                &source,
                &profile(),
                &SweepParams {
                    path: vec![[0., 0., 0.], [0., 0., 5.]],
                    up: [0., 0., 1.],
                    cap_ends: true
                }
            )
            .is_err()
        );
        let mut wrong = profile();
        wrong.holes[0].name = "other".into();
        assert!(
            loft(
                &source,
                &LoftSource {
                    sections: vec![profile(), wrong]
                },
                &LoftParams {
                    heights: vec![0., 3.],
                    cap_ends: true
                }
            )
            .is_err()
        );
        let mut crossed = profile();
        crossed.outer.swap(1, 2);
        assert!(
            profile_sweep(
                &source,
                &crossed,
                &SweepParams {
                    path: vec![[0., 0., 0.], [0., 0., 5.]],
                    up: [0., 1., 0.],
                    cap_ends: true
                }
            )
            .is_err()
        );
        assert!(
            revolve(
                &source,
                &RevolveSource {
                    points: vec![[0., 0.], [2., 1.], [1., 2.]],
                    material: 0,
                    shading: FaceShading::Flat,
                    colors: None,
                    uv1: false
                },
                &RevolveParams {
                    angle_degrees: 360.,
                    segments: 8
                }
            )
            .is_err()
        );
        let open = OpenSweepSource {
            points: vec![[-1., -1.], [1., 1.], [-1., 1.], [1., -1.]],
            material: 0,
            shading: FaceShading::Flat,
            colors: None,
            uv1: false,
        };
        assert!(
            open_sweep(
                &source,
                &open,
                &OpenSweepParams {
                    path: vec![[0., 0., 0.], [0., 0., 3.]],
                    up: [0., 1., 0.]
                }
            )
            .is_err()
        );
        assert_eq!(source, before);
    }

    #[test]
    fn partial_axis_poles_close_caps_and_full_turn_endpoint_is_shared() {
        let p = orbit(vec![[0., 0.], [2., 0.], [2., 3.], [0., 3.]], 127.);
        let m = execute_reference(&p).unwrap();
        closed(&m);
        assert_eq!(m.vertices.len(), 36);
        assert_eq!(p.output_roles["start_cap"].len(), 2);
        assert_eq!(p.output_roles["end_cap"].len(), 2);
        assert!((volume(&m) - 16. * (127f64.to_radians() / 16.).sin() * 6.).abs() < 1e-10);
        let full = orbit(vec![[0., 0.], [2., 0.], [2., 3.], [0., 3.]], 360.);
        assert_eq!(full.vertex_roles["start"], full.vertex_roles["end"]);
        assert_eq!(full.edge_roles["start"], full.edge_roles["end"]);
        let redundant = RevolveSource {
            points: vec![[0., 0.], [2., 0.], [2., 3.], [0., 3.], [0., 1.]],
            material: 0,
            shading: FaceShading::Flat,
            colors: None,
            uv1: false,
        };
        assert!(
            revolve(
                &PreciseMeshV1::default(),
                &redundant,
                &RevolveParams {
                    angle_degrees: 360.,
                    segments: 16
                }
            )
            .is_err()
        );
    }
    #[test]
    fn three_section_round_to_rectangle_retains_collinear_boundary_corners() {
        let mut round = profile();
        round.holes.clear();
        round.colors = None;
        round.outer = (0..8)
            .map(|i| {
                let a = std::f64::consts::TAU * i as f64 / 8.;
                [2. * a.cos(), 2. * a.sin()]
            })
            .collect();
        let mut rect = round.clone();
        rect.outer = vec![
            [3., 0.],
            [3., 1.],
            [0., 1.],
            [-3., 1.],
            [-3., 0.],
            [-3., -1.],
            [0., -1.],
            [3., -1.],
        ];
        let mut middle = round.clone();
        middle.outer = round
            .outer
            .iter()
            .zip(&rect.outer)
            .map(|(a, b)| [(a[0] + b[0]) / 2., (a[1] + b[1]) / 2.])
            .collect();
        let sections = vec![round, middle, rect];
        let p = loft(
            &PreciseMeshV1::default(),
            &LoftSource {
                sections: sections.clone(),
            },
            &LoftParams {
                heights: vec![0., 2., 4.],
                cap_ends: true,
            },
        )
        .unwrap();
        let m = execute_reference(&p).unwrap();
        closed(&m);
        for (k, s) in sections.iter().enumerate() {
            let row = &p.vertex_roles[&format!("row_{k}")];
            for (id, q) in row.iter().zip(&s.outer) {
                assert_eq!(m.vertices[id][0].to_bits(), q[0].to_bits());
                assert_eq!(m.vertices[id][1].to_bits(), q[1].to_bits());
            }
        }
        assert_eq!(p.output_roles["end_cap"].len(), 6);
        let area = p.output_roles["end_cap"]
            .iter()
            .map(|id| {
                let f = &m.faces[id];
                let q = f.vertices.iter().map(|v| m.vertices[v]).collect::<Vec<_>>();
                let a = cross(sub(q[1], q[0]), sub(q[2], q[0]))[2] / 2.;
                assert!(a > 0.);
                a
            })
            .sum::<f64>();
        assert_eq!(area, 12.);
    }
    #[test]
    fn reversed_loops_retain_distinct_corner_colors_and_loft_uses_each_section() {
        let mut a = profile();
        a.colors = Some((0..8).map(|i| [i as f32 / 8., 0.25, 0.5, 1.]).collect());
        let params = SweepParams {
            path: vec![[0., 0., 0.], [0., 0., 5.]],
            up: [0., 1., 0.],
            cap_ends: true,
        };
        let baseline = profile_sweep(&PreciseMeshV1::default(), &a, &params).unwrap();
        let mut reversed = a.clone();
        reversed.outer.reverse();
        reversed.holes[0].points.reverse();
        let colors = reversed.colors.as_mut().unwrap();
        colors[..4].reverse();
        colors[4..].reverse();
        let changed = profile_sweep(&PreciseMeshV1::default(), &reversed, &params).unwrap();
        assert_eq!(baseline.topology, changed.topology);
        assert_eq!(baseline.positions, changed.positions);
        let mut b = a.clone();
        b.colors = Some((0..8).map(|i| [0.75, i as f32 / 8., 0.25, 1.]).collect());
        let p = loft(
            &PreciseMeshV1::default(),
            &LoftSource {
                sections: vec![a.clone(), b.clone()],
            },
            &LoftParams {
                heights: vec![0., 3.],
                cap_ends: true,
            },
        )
        .unwrap();
        let m = execute_reference(&p).unwrap();
        for (k, s) in [&a, &b].into_iter().enumerate() {
            let row = &p.vertex_roles[&format!("row_{k}")];
            for (&id, face) in &m.faces {
                for (corner, v) in face.vertices.iter().enumerate() {
                    if let Some(i) = row.iter().position(|q| q == v) {
                        assert_eq!(
                            m.game_attributes.colors[&id][corner],
                            s.colors.as_ref().unwrap()[i]
                        );
                    }
                }
            }
        }
    }
    #[test]
    fn target_audit_range_id_capacity_and_station_budgets_reject() {
        let source = PreciseMeshV1::default();
        let source_before = source.clone();
        let huge = SweepParams {
            path: vec![[0., 0., 1e9], [0., 0., 1e9 + 3.]],
            up: [0., 1., 0.],
            cap_ends: true,
        };
        assert!(
            profile_sweep(&source, &profile(), &huge)
                .unwrap_err()
                .to_string()
                .contains("audit range")
        );
        assert!(
            loft(
                &source,
                &LoftSource {
                    sections: vec![profile(), profile()]
                },
                &LoftParams {
                    heights: vec![1e9, 1e9 + 3.],
                    cap_ends: true
                }
            )
            .unwrap_err()
            .to_string()
            .contains("audit range")
        );
        let exhausted = PreciseMeshV1 {
            next_id: u64::MAX,
            ..Default::default()
        };
        assert!(
            profile_sweep(
                &exhausted,
                &profile(),
                &SweepParams {
                    path: vec![[0., 0., 0.], [0., 0., 3.]],
                    up: [0., 1., 0.],
                    cap_ends: true
                }
            )
            .unwrap_err()
            .to_string()
            .contains("ID capacity")
        );
        let too_many = SweepParams {
            path: (0..65).map(|i| [0., 0., i as f64]).collect(),
            up: [0., 1., 0.],
            cap_ends: true,
        };
        assert!(profile_sweep(&source, &profile(), &too_many).is_err());
        let mut touching = profile();
        touching.holes[0].points[0] = [-2., -1.];
        assert!(
            profile_sweep(
                &source,
                &touching,
                &SweepParams {
                    path: vec![[0., 0., 0.], [0., 0., 3.]],
                    up: [0., 1., 0.],
                    cap_ends: true
                }
            )
            .is_err()
        );
        assert!(
            profile_sweep(
                &source,
                &profile(),
                &SweepParams {
                    path: vec![[0., 0., 0.], [0., 0., 0.1], [0.1, 0., 0.1]],
                    up: [0., 1., 0.],
                    cap_ends: true
                }
            )
            .is_err()
        );
        assert_eq!(source, source_before);
    }

    fn almost_touching_profile() -> profile_solid::ProfileSource {
        let r = 1.123456789012345f64;
        let s = f64::from_bits(r.to_bits() - 1);
        let mut p = profile();
        p.outer = vec![[-r, -r], [r, -r], [r, r], [-r, r]];
        p.holes[0].points = vec![[-s, -s], [-s, s], [s, s], [s, -s]];
        p.colors = None;
        p
    }
    #[test]
    fn uncapped_sweep_rejects_authored_clearance_lost_by_compensated_decode() {
        let source = PreciseMeshV1::default();
        let profile = almost_touching_profile();
        let before = profile.clone();
        // With the former face-altitude-only bound, up=-Y decoded the outer
        // radius below the inner radius without any surface self-intersection.
        let error = profile_sweep(
            &source,
            &profile,
            &SweepParams {
                path: vec![[0., 0., 0.], [0., 0., 3.]],
                up: [0., -1., 0.],
                cap_ends: false,
            },
        )
        .unwrap_err();
        assert!(error.to_string().contains("authored-clearance"), "{error}");
        assert_eq!(profile, before);
    }
    #[test]
    fn uncapped_loft_binds_audit_to_each_authored_section_clearance() {
        let profile = almost_touching_profile();
        let error = loft(
            &PreciseMeshV1::default(),
            &LoftSource {
                sections: vec![profile.clone(), profile],
            },
            &LoftParams {
                heights: vec![0., 3.],
                cap_ends: false,
            },
        )
        .unwrap_err();
        assert!(error.to_string().contains("authored-clearance"), "{error}");
    }
    #[test]
    fn open_sweep_audits_nonadjacent_section_clearance_without_short_edges() {
        let r = 1.123456789012345f64;
        let section = |s: f64| OpenSweepSource {
            points: vec![[-r, -r], [r, -r], [2. * r, -2. * r], [2. * r, -s], [-r, -s]],
            material: 0,
            shading: FaceShading::Flat,
            colors: None,
            uv1: false,
        };
        let params = OpenSweepParams {
            path: vec![[0., 0., 0.], [0., 0., 3.]],
            up: [0., -1., 0.],
        };
        let error = open_sweep(
            &PreciseMeshV1::default(),
            &section(f64::from_bits(r.to_bits() - 1)),
            &params,
        )
        .unwrap_err();
        assert!(error.to_string().contains("authored-clearance"), "{error}");
        let resolved = open_sweep(&PreciseMeshV1::default(), &section(r - 0.01), &params).unwrap();
        assert!(
            resolved
                .positions
                .iter()
                .all(|r| r.max_error <= 0.01 * 2e-6)
        );
        let mut hairpin = section(r - 0.01);
        hairpin.points = vec![[-r, 0.], [r, 0.], [-r, f64::EPSILON]];
        let error = open_sweep(&PreciseMeshV1::default(), &hairpin, &params).unwrap_err();
        assert!(error.to_string().contains("authored-clearance"), "{error}");
    }

    #[test]
    fn scaled_clearance_bounds_preserve_the_unscaled_binary64_result() {
        let tiny = f64::from_bits(1);
        for points in [
            [
                [0., 0.],
                [tiny, tiny],
                [-tiny, tiny],
                [2. * tiny, tiny],
                [0., -0.],
            ],
            [
                [1., 0.],
                [1.0_f64.next_up(), 2.],
                [4., 6.],
                [-1., 2.],
                [0., 1.],
            ],
            [
                [1e150, 0.],
                [1e150_f64.next_up(), 3.],
                [-1e150, 0.],
                [0., 5.],
                [0., 0.],
            ],
            [
                [-1e-180, -2e-180],
                [1e-180, 2e-180],
                [0., 0.],
                [2e-180, 3e-180],
                [1., 2.],
            ],
        ] {
            let shift = spatial::common_dyadic_shift64(points.iter().flatten());
            let full = points.map(|p| p.map(spatial::dyadic64));
            let scaled = points.map(|p| p.map(|v| spatial::scaled_dyadic64(v, shift)));
            for p in 0..points.len() {
                for a in 0..points.len() {
                    for b in 0..points.len() {
                        assert_eq!(
                            point_segment_lower(&scaled[p], &scaled[a], &scaled[b], shift)
                                .to_bits(),
                            point_segment_lower(&full[p], &full[a], &full[b], 0).to_bits(),
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn disjoint_pair_bounds_preserve_the_exact_clearance_minimum() {
        for unit in [f64::from_bits(1), 2f64.powi(-900), 1., 2f64.powi(900)] {
            for offset in [-65., -16., -4., -3., 0., 3., 4., 5., 16., 65.] {
                for bend in [-4., 0., 1., 5.] {
                    let p = [[1., 2.], [4., -2.], [offset, bend], [offset + 3., -bend]]
                        .map(|xy| xy.map(|v| v * unit));
                    let exact = p.map(|xy| xy.map(spatial::dyadic64));
                    for current in [unit, unit * 2., unit * 4.] {
                        if separated_beyond_clearance(p[0], p[1], p[2], p[3], current) {
                            assert!(!super::super::profile_triangulation::intersect(
                                p[0], p[1], p[2], p[3]
                            ));
                            for (v, a, b) in [(0, 2, 3), (1, 2, 3), (2, 0, 1), (3, 0, 1)] {
                                assert!(
                                    point_segment_lower(&exact[v], &exact[a], &exact[b], 0)
                                        >= current
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn exact_distance_lower_bounds_diagonal_and_subnormal_distances_conservatively() {
        let point = |p: [f64; 2]| p.map(spatial::dyadic64);
        let zero = point([0., 0.]);
        let diagonal = point([1., 2.]);
        let bound = point_segment_lower(&diagonal, &zero, &zero, 0);
        assert_eq!(bound, 1.);
        assert!(bound <= 5f64.sqrt());
        let a = point([0., 0.]);
        let b = point([2., 2.]);
        let p = point([2., 1.]);
        assert!(point_segment_lower(&p, &a, &b, 0) <= 0.5f64.sqrt());
        for bits in [1, 2, 3, 0x000f_ffff_ffff_ffff] {
            let x = f64::from_bits(bits);
            let bound = point_segment_lower(&point([x, 0.]), &zero, &zero, 0);
            assert!(bound.is_finite() && bound >= 0. && bound <= x);
        }
        // A nonzero separation too small for this conservative bound rejects
        // rather than receiving a rounded-up representable clearance.
        assert_eq!(
            point_segment_lower(&point([f64::from_bits(1), 0.]), &zero, &zero, 0),
            0.
        );
        assert_eq!(
            point_segment_lower(&point([f64::from_bits(2), 0.]), &zero, &zero, 0),
            f64::from_bits(1)
        );
    }
}
