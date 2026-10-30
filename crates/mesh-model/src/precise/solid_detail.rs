//! Bounded, joined solid details on explicitly selected planar disks.
use super::*;

// The rounded constructors share this module's exact planar-region and field
// validation, without changing the historical sharp/chamfer parameter contract.
#[path = "rounded_detail.rs"]
pub mod rounded_detail;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    /// Authored world-space binary64 wall/footprint corners, retained without rounding.
    pub points: Vec<[f64; 3]>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Params {
    Pocket {
        depth: f64,
        #[serde(default)]
        chamfer: f64,
    },
    Through {
        #[serde(default)]
        chamfer: f64,
    },
    Pad {
        height: f64,
        #[serde(default)]
        chamfer: f64,
    },
}

type P = [f64; 2];
#[derive(Clone)]
struct Region {
    faces: Vec<FaceId>,
    boundary: Vec<VertexId>,
    holes: Vec<Vec<VertexId>>,
    vertices: BTreeSet<VertexId>,
    origin: [f64; 3],
    x: [f64; 3],
    y: [f64; 3],
    normal: [f64; 3],
    scale: f64,
}
impl Region {
    fn project(&self, p: [f64; 3]) -> P {
        let d = sub(p, self.origin);
        [dot(d, self.x), dot(d, self.y)]
    }
    fn lift(&self, p: P, h: f64) -> [f64; 3] {
        std::array::from_fn(|k| {
            self.origin[k] + self.x[k] * p[0] + self.y[k] * p[1] + self.normal[k] * h
        })
    }
}
fn region(source: &PreciseMeshV1, faces: &[FaceId]) -> Result<Region, ModelError> {
    region_impl(source, faces, false)
}
fn region_impl(source: &PreciseMeshV1, faces: &[FaceId], rim: bool) -> Result<Region, ModelError> {
    let selected = faces.iter().copied().collect::<BTreeSet<_>>();
    if !(1..=64).contains(&faces.len())
        || selected.len() != faces.len()
        || faces.iter().any(|f| !source.faces.contains_key(f))
    {
        return Err(invalid(
            "solid detail requires 1..64 unique live planar-region faces",
        ));
    }
    let f = &source.faces[&faces[0]];
    let t = face_indices(source, f)?[0].map(|i| source.vertices[&f.vertices[i]]);
    let normal = cross(sub(t[1], t[0]), sub(t[2], t[0]));
    let normal = normal.map(|v| v / norm(normal));
    let x = sub(t[1], t[0]);
    let x = x.map(|v| v / norm(x));
    let y = cross(normal, x);
    let scale = dimensional::feature(source, faces)?;
    let mut boundary = BTreeMap::new();
    let mut incidence: BTreeMap<[VertexId; 2], Vec<(VertexId, VertexId)>> = BTreeMap::new();
    let mut vertices = BTreeSet::new();
    for id in faces {
        let face = &source.faces[id];
        if face.material != f.material || face.shading != f.shading {
            return Err(unsupported(
                "solid-detail region requires uniform material and shading",
            ));
        }
        for tri in face_indices(source, face)? {
            let p = tri.map(|i| source.vertices[&face.vertices[i]]);
            if dot(cross(sub(p[1], p[0]), sub(p[2], p[0])), normal) <= 0. {
                return Err(unsupported(
                    "solid-detail region has inconsistent plane orientation",
                ));
            }
        }
        for &v in &face.vertices {
            vertices.insert(v);
            if dot(sub(source.vertices[&v], t[0]), normal).abs() > scale * 1e-10 {
                return Err(unsupported("solid-detail region is not coplanar"));
            }
        }
        for (i, j) in face.boundary_corner_pairs()? {
            let (a, b) = (face.vertices[i], face.vertices[j]);
            incidence.entry(key([a, b])).or_default().push((a, b));
        }
    }
    for owners in incidence.values() {
        if let [(a, b)] = owners.as_slice()
            && boundary.insert(*a, *b).is_some()
        {
            return Err(unsupported("solid-detail boundary branches"));
        }
    }
    let euler = vertices.len() as isize - incidence.len() as isize + faces.len() as isize;
    if !(3..=64).contains(&boundary.len()) || (euler != 1 && !(rim && euler == 0)) {
        return Err(unsupported(
            "solid-detail region must be a disk (rim additionally accepts one annulus), <=64 boundary corners",
        ));
    }
    let mut remaining = boundary.keys().copied().collect::<BTreeSet<_>>();
    let mut rings = vec![];
    while let Some(&first) = remaining.first() {
        let mut ring = vec![];
        let mut v = first;
        loop {
            if !remaining.remove(&v) {
                return Err(unsupported("solid-detail boundary branches or repeats"));
            }
            ring.push(v);
            v = *boundary
                .get(&v)
                .ok_or_else(|| unsupported("solid-detail boundary is open"))?;
            if v == first {
                break;
            }
        }
        rings.push(ring);
    }
    if rings.len() != if euler == 1 { 1 } else { 2 } {
        return Err(unsupported(
            "solid-detail region is disconnected or has unsupported holes",
        ));
    }
    let project = |v: &VertexId| {
        let d = sub(source.vertices[v], t[0]);
        [dot(d, x), dot(d, y)]
    };
    rings.sort_by(|a, b| {
        crate::profile_solid::area(&b.iter().map(project).collect::<Vec<_>>()).total_cmp(
            &crate::profile_solid::area(&a.iter().map(project).collect::<Vec<_>>()),
        )
    });
    let ring = rings.remove(0);
    let boundary_set = boundary.keys().copied().collect::<BTreeSet<_>>();
    if source.faces.iter().any(|(id, f)| {
        !selected.contains(id)
            && f.vertices
                .iter()
                .any(|v| vertices.contains(v) && !boundary_set.contains(v))
    }) {
        return Err(unsupported(
            "solid-detail interior vertex is shared with exterior topology",
        ));
    }
    let out = Region {
        faces: faces.to_vec(),
        boundary: ring,
        holes: rings,
        vertices,
        origin: t[0],
        x,
        y,
        normal,
        scale,
    };
    let mut points = vec![];
    let mut ranges = vec![];
    for ring in std::iter::once(&out.boundary).chain(&out.holes) {
        let start = points.len();
        points.extend(ring.iter().map(project));
        ranges.push(start..points.len());
    }
    profile_triangulation::check(&points, &ranges)?;
    if crate::profile_solid::area(&points[ranges[0].clone()]) <= 0. {
        return Err(unsupported(
            "solid-detail boundary orientation disagrees with its plane",
        ));
    }
    if source.edges.values().any(|e| {
        e.crease != 0.
            && incidence.get(&key(e.vertices)).is_some_and(|owners| {
                if rim {
                    !owners.is_empty()
                } else {
                    owners.len() == 2
                }
            })
    }) {
        return Err(unsupported(
            "solid-detail replacement cannot erase or relocate nonzero crease fields",
        ));
    }
    // A remesh cannot carry a discontinuity through an erased internal edge.
    let mut fields = BTreeMap::new();
    for id in faces {
        let face = &source.faces[id];
        for (i, &v) in face.vertices.iter().enumerate() {
            let value = (
                face.corner_uvs[i].map(f32::to_bits),
                source
                    .game_attributes
                    .uv1
                    .get(id)
                    .map(|a| a[i].map(f32::to_bits)),
                source
                    .game_attributes
                    .colors
                    .get(id)
                    .map(|a| a[i].map(f32::to_bits)),
            );
            if !rim && fields.insert(v, value).is_some_and(|old| old != value) {
                return Err(unsupported(
                    "solid-detail region has discontinuous shared corner fields",
                ));
            }
        }
        if source.game_attributes.uv1.contains_key(id)
            != source.game_attributes.uv1.contains_key(&faces[0])
            || source.game_attributes.colors.contains_key(id)
                != source.game_attributes.colors.contains_key(&faces[0])
        {
            return Err(unsupported(
                "solid-detail region has inconsistent optional corner fields",
            ));
        }
    }
    if !rim {
        let points = faces
            .iter()
            .flat_map(|id| {
                source.faces[id]
                    .vertices
                    .iter()
                    .map(|v| out.project(source.vertices[v]))
            })
            .collect::<Vec<_>>();
        let triangle = face_indices(source, &source.faces[&faces[0]])?[0];
        let uv = faces
            .iter()
            .flat_map(|id| source.faces[id].corner_uvs.iter().copied())
            .collect::<Vec<_>>();
        affine_fields(&points, triangle, &uv)?;
        if source.game_attributes.uv1.contains_key(&faces[0]) {
            let values = faces
                .iter()
                .flat_map(|id| source.game_attributes.uv1[id].iter().copied())
                .collect::<Vec<_>>();
            affine_fields(&points, triangle, &values)?;
        }
        if source.game_attributes.colors.contains_key(&faces[0]) {
            let values = faces
                .iter()
                .flat_map(|id| source.game_attributes.colors[id].iter().copied())
                .collect::<Vec<_>>();
            affine_fields(&points, triangle, &values)?;
        }
    }
    Ok(out)
}
// Erasing a source triangulation is valid only for a common affine field chart.
// The tolerance matches the ordinary profile-pocket field-relative contract.
fn affine_fields<const N: usize>(
    points: &[P],
    triangle: [usize; 3],
    values: &[[f32; N]],
) -> Result<(), ModelError> {
    let [a, b, c] = triangle.map(|i| points[i]);
    let determinant = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    if determinant == 0. || !determinant.is_finite() {
        return Err(unsupported(
            "solid-detail affine field chart has a degenerate frame",
        ));
    }
    let scale = values
        .iter()
        .flatten()
        .map(|v| f64::from(v.abs()))
        .fold(1., f64::max);
    for (point, value) in points.iter().zip(values) {
        let wb =
            ((point[0] - a[0]) * (c[1] - a[1]) - (point[1] - a[1]) * (c[0] - a[0])) / determinant;
        let wc =
            ((b[0] - a[0]) * (point[1] - a[1]) - (b[1] - a[1]) * (point[0] - a[0])) / determinant;
        let weights = [1. - wb - wc, wb, wc];
        for (k, actual) in value.iter().enumerate() {
            let expected = (0..3)
                .map(|j| weights[j] * f64::from(values[triangle[j]][k]))
                .sum::<f64>();
            if !expected.is_finite() || (expected - f64::from(*actual)).abs() > scale * 2e-6 {
                return Err(unsupported(
                    "solid-detail remeshing requires affine source UV/color charts within 2e-6 field-relative residual",
                ));
            }
        }
    }
    Ok(())
}
fn offset(p: &[P], width: f64) -> Result<Vec<P>, ModelError> {
    if width == 0. {
        return Ok(p.to_vec());
    }
    let mut q = vec![];
    for i in 0..p.len() {
        let a = [
            p[i][0] - p[(i + p.len() - 1) % p.len()][0],
            p[i][1] - p[(i + p.len() - 1) % p.len()][1],
        ];
        let b = [
            p[(i + 1) % p.len()][0] - p[i][0],
            p[(i + 1) % p.len()][1] - p[i][1],
        ];
        let a = [a[1] / a[0].hypot(a[1]), -a[0] / a[0].hypot(a[1])];
        let b = [b[1] / b[0].hypot(b[1]), -b[0] / b[0].hypot(b[1])];
        let det = a[0] * b[1] - a[1] * b[0];
        if det.abs() < 1e-8 {
            return Err(unsupported(
                "solid-detail chamfer has near-parallel miter directions",
            ));
        }
        let v = [(b[1] - a[1]) / det, (a[0] - b[0]) / det];
        if v[0].hypot(v[1]) > 1000. {
            return Err(unsupported("solid-detail chamfer miter ratio exceeds 1000"));
        }
        q.push([p[i][0] + width * v[0], p[i][1] + width * v[1]]);
    }
    for i in 0..p.len() {
        let j = (i + 1) % p.len();
        if (p[j][0] - p[i][0]) * (q[j][0] - q[i][0]) + (p[j][1] - p[i][1]) * (q[j][1] - q[i][1])
            <= 0.
        {
            return Err(unsupported(
                "solid-detail chamfer offset collapses or reverses an edge",
            ));
        }
    }
    profile_triangulation::check(&q, std::slice::from_ref(&(0..q.len())))?;
    if crate::profile_solid::area(&q) * crate::profile_solid::area(p) <= 0. {
        return Err(unsupported("solid-detail chamfer reverses profile"));
    }
    Ok(q)
}
fn inside(region: &Region, source: &PreciseMeshV1, inner: &[P]) -> Result<(), ModelError> {
    let mut p = region
        .boundary
        .iter()
        .map(|v| region.project(source.vertices[v]))
        .collect::<Vec<_>>();
    let n = p.len();
    p.extend(inner.iter().rev());
    profile_triangulation::check(&p, &[0..n, n..p.len()])
}

#[derive(Clone)]
struct Fields {
    uv: [f32; 2],
    uv1: Option<[f32; 2]>,
    color: Option<[f32; 4]>,
}
fn fields(source: &PreciseMeshV1, region: &Region, point: P) -> Result<Fields, ModelError> {
    for id in &region.faces {
        let face = &source.faces[id];
        for (i, v) in face.vertices.iter().enumerate() {
            if region.project(source.vertices[v]) == point {
                return Ok(Fields {
                    uv: face.corner_uvs[i],
                    uv1: source.game_attributes.uv1.get(id).map(|a| a[i]),
                    color: source.game_attributes.colors.get(id).map(|a| a[i]),
                });
            }
        }
        for t in face_indices(source, face)? {
            let p = t.map(|i| region.project(source.vertices[&face.vertices[i]]));
            let det = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1])
                - (p[1][1] - p[0][1]) * (p[2][0] - p[0][0]);
            let b = ((point[0] - p[0][0]) * (p[2][1] - p[0][1])
                - (point[1] - p[0][1]) * (p[2][0] - p[0][0]))
                / det;
            let c = ((p[1][0] - p[0][0]) * (point[1] - p[0][1])
                - (p[1][1] - p[0][1]) * (point[0] - p[0][0]))
                / det;
            let weights = [1. - b - c, b, c];
            if weights.iter().all(|w| *w >= -1e-10 && *w <= 1. + 1e-10) {
                // Preserve exact retained source corner values at matching vertices.
                let sample = |values: &[[f32; 2]]| {
                    std::array::from_fn(|k| {
                        (0..3)
                            .map(|j| f64::from(values[t[j]][k]) * weights[j])
                            .sum::<f64>() as f32
                    })
                };
                return Ok(Fields {
                    uv: sample(&face.corner_uvs),
                    uv1: source.game_attributes.uv1.get(id).map(|a| sample(a)),
                    color: source.game_attributes.colors.get(id).map(|a| {
                        std::array::from_fn(|k| {
                            (0..3)
                                .map(|j| f64::from(a[t[j]][k]) * weights[j])
                                .sum::<f64>() as f32
                        })
                    }),
                });
            }
        }
    }
    Err(unsupported(
        "solid-detail field sample lies outside selected source region",
    ))
}
struct Builder<'a> {
    source: &'a PreciseMeshV1,
    mesh: PreciseMeshV1,
    region: &'a Region,
    positions: Vec<PrecisePositionRecipeV1>,
    roles: BTreeMap<String, Vec<FaceId>>,
    samples: BTreeMap<VertexId, Fields>,
    provenance: BTreeMap<FaceId, Vec<FaceId>>,
}
impl Builder<'_> {
    fn alloc(&mut self) -> Result<u64, ModelError> {
        let id = self.mesh.next_id;
        self.mesh.next_id = id
            .checked_add(1)
            .ok_or_else(|| invalid("ID space exhausted"))?;
        Ok(id)
    }
    fn remove(&mut self, r: &Region) {
        for id in &r.faces {
            self.mesh.faces.remove(id);
            self.mesh.game_attributes.uv1.remove(id);
            self.mesh.game_attributes.colors.remove(id);
        }
        let boundary = r.boundary.iter().copied().collect::<BTreeSet<_>>();
        for v in r.vertices.difference(&boundary) {
            self.mesh.vertices.remove(v);
        }
    }
    fn row(
        &mut self,
        profile: &[P],
        height: f64,
        exact: Option<&[[f64; 3]]>,
    ) -> Result<Vec<VertexId>, ModelError> {
        let mut row = vec![];
        for (i, &point) in profile.iter().enumerate() {
            let target = exact
                .map(|p| p[i])
                .unwrap_or_else(|| self.region.lift(point, height));
            let anchor_vertex = *self
                .region
                .boundary
                .iter()
                .min_by(|a, b| {
                    norm(sub(self.source.vertices[a], target))
                        .total_cmp(&norm(sub(self.source.vertices[b], target)))
                })
                .unwrap();
            let anchor = self.source.vertices[&anchor_vertex];
            let delta = sub(target, anchor);
            let residual = delta.map(|v| v as f32);
            let offset = std::array::from_fn(|k| (delta[k] - f64::from(residual[k])) as f32);
            let id = VertexId(self.alloc()?);
            self.mesh.vertices.insert(id, target);
            self.samples
                .insert(id, fields(self.source, self.region, point)?);
            self.positions.push(PrecisePositionRecipeV1 {
                vertex: id,
                anchor_vertex,
                anchor,
                residual,
                offset,
                target,
                max_error: self.region.scale * 2e-6,
            });
            row.push(id);
        }
        Ok(row)
    }
    fn face(
        &mut self,
        ids: Vec<VertexId>,
        role: &str,
        region: &Region,
        planar: bool,
    ) -> Result<(), ModelError> {
        let id = FaceId(self.alloc()?);
        let field = ids
            .iter()
            .map(|v| {
                if let Some(s) = self
                    .samples
                    .get(v)
                    .filter(|_| region.faces == self.region.faces)
                {
                    Ok(s.clone())
                } else {
                    fields(self.source, region, region.project(self.mesh.vertices[v]))
                }
            })
            .collect::<Result<Vec<_>, ModelError>>()?;
        let mut uv = field.iter().map(|s| s.uv).collect::<Vec<_>>();
        if !planar {
            uv = vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
        }
        let parent = &self.source.faces[&region.faces[0]];
        let face = PolyFace {
            vertices: ids,
            corner_uvs: uv,
            material: parent.material,
            shading: parent.shading,
            hole_starts: vec![],
            hole_names: vec![],
            quad_diagonal: (!planar).then_some(QuadDiagonal::ZeroTwo),
        };
        if field[0].uv1.is_some() {
            self.mesh.game_attributes.uv1.insert(
                id,
                if planar {
                    field.iter().map(|s| s.uv1.unwrap()).collect()
                } else {
                    face.corner_uvs.clone()
                },
            );
        }
        if field[0].color.is_some() {
            self.mesh
                .game_attributes
                .colors
                .insert(id, field.iter().map(|s| s.color.unwrap()).collect());
        }
        self.mesh.faces.insert(id, face);
        self.roles.get_mut("faces").unwrap().push(id);
        self.roles.get_mut(role).unwrap().push(id);
        self.provenance.insert(id, region.faces.clone());
        Ok(())
    }
    fn annulus(
        &mut self,
        region: &Region,
        row: &[VertexId],
        reverse: bool,
        role: &str,
    ) -> Result<(), ModelError> {
        let mut ids = region.boundary.clone();
        let n = ids.len();
        if reverse {
            ids.extend(row.iter());
        } else {
            ids.extend(row.iter().rev());
        }
        let p = ids
            .iter()
            .map(|v| self.region.project(self.mesh.vertices[v]))
            .collect::<Vec<_>>();
        let sign = if reverse { -1. } else { 1. };
        for t in profile_triangulation::triangulate_boundaries(&p, &[0..n, n..ids.len()], sign)? {
            self.face(t.map(|i| ids[i]).to_vec(), role, region, true)?;
        }
        Ok(())
    }
    fn join(&mut self, a: &[VertexId], b: &[VertexId], role: &str) -> Result<(), ModelError> {
        for i in 0..a.len() {
            let j = (i + 1) % a.len();
            // The source annulus traverses its opening clockwise. Both raised
            // pads and recessed pockets must traverse this seam counterclockwise;
            // their signed heights determine the outward wall normal.
            let ids = vec![a[i], a[j], b[j], b[i]];
            self.face(ids, role, self.region, false)?;
        }
        Ok(())
    }
    fn cap(&mut self, row: &[VertexId], role: &str) -> Result<(), ModelError> {
        let p = row
            .iter()
            .map(|v| self.region.project(self.mesh.vertices[v]))
            .collect::<Vec<_>>();
        for t in profile_triangulation::triangulate_boundaries(
            &p,
            std::slice::from_ref(&(0..row.len())),
            1.,
        )? {
            self.face(t.map(|i| row[i]).to_vec(), role, self.region, true)?;
        }
        Ok(())
    }
}

/// Replace explicitly selected planar disks with joined pockets, through-openings or pads.
/// Existing positions and exterior topology/fields remain exact; no authored anchors are added.
pub fn plan(
    source: &PreciseMeshV1,
    faces: &[FaceId],
    exit_faces: &[FaceId],
    profile: &Profile,
    params: &Params,
) -> Result<PreciseOperationPlanV1, ModelError> {
    validate(source)?;
    crate::solid_orientation::certify_precise(source)?;
    // These are solid operations: open sheets and pre-existing boundary edges reject.
    let mut counts = BTreeMap::new();
    for f in source.faces.values() {
        for (i, j) in f.boundary_corner_pairs()? {
            *counts
                .entry(key([f.vertices[i], f.vertices[j]]))
                .or_insert(0usize) += 1;
        }
    }
    if counts.values().any(|n| *n != 2) {
        return Err(unsupported(
            "solid-detail source must be closed and oriented",
        ));
    }
    let region = region(source, faces)?;
    if !(3..=32).contains(&profile.points.len())
        || profile.points.iter().flatten().any(|v| !v.is_finite())
    {
        return Err(invalid(
            "solid-detail profile requires 3..32 finite authored f64 corners",
        ));
    }
    let mut exact = profile.points.clone();
    if exact
        .iter()
        .any(|p| dot(sub(*p, region.origin), region.normal).abs() > region.scale * 1e-10)
    {
        return Err(unsupported(
            "solid-detail profile must lie on selected source plane",
        ));
    }
    let mut p = exact.iter().map(|v| region.project(*v)).collect::<Vec<_>>();
    profile_triangulation::check(&p, std::slice::from_ref(&(0..p.len())))?;
    if crate::profile_solid::area(&p) < 0. {
        p.reverse();
        exact.reverse();
    }
    inside(&region, source, &p)?;
    let pad = matches!(params, Params::Pad { .. });
    let through = matches!(params, Params::Through { .. });
    let exit = if through {
        if faces.iter().any(|id| exit_faces.contains(id)) {
            return Err(invalid(
                "solid-detail entry and exit regions must be disjoint",
            ));
        }
        Some(self::region(source, exit_faces)?)
    } else {
        if !exit_faces.is_empty() {
            return Err(invalid("only through details accept an exit region"));
        }
        None
    };
    let (height, chamfer) = match params {
        Params::Pocket { depth, chamfer } => (*depth, *chamfer),
        Params::Pad { height, chamfer } => (*height, *chamfer),
        Params::Through { chamfer } => {
            let exit = exit.as_ref().unwrap();
            if dot(region.normal, exit.normal) > -1. + 1e-12 {
                return Err(unsupported(
                    "solid-detail through exit must be parallel and oppositely oriented",
                ));
            }
            (
                -dot(sub(exit.origin, region.origin), region.normal),
                *chamfer,
            )
        }
    };
    if !height.is_finite()
        || height <= 0.
        || height > 1e6
        || !chamfer.is_finite()
        || chamfer < 0.
        || chamfer >= height
    {
        return Err(invalid(
            "solid-detail depth/height must be positive <=1e6, with 0 <= chamfer < depth/height",
        ));
    }
    if let Some(exit) = &exit {
        if exit.vertices.iter().any(|v| {
            (dot(sub(source.vertices[v], region.origin), region.normal) + height).abs()
                > region.scale.min(exit.scale) * 1e-10
        }) {
            return Err(unsupported(
                "solid-detail exit plane is not parallel within the planar-region bound",
            ));
        }
        let exit_profile = p
            .iter()
            .map(|q| exit.project(region.lift(*q, -height)))
            .collect::<Vec<_>>();
        // exit coordinates wind opposite to its outward normal.
        let mut exit_profile = exit_profile;
        exit_profile.reverse();
        inside(exit, source, &exit_profile)?;
    }
    let opening = if pad { p.clone() } else { offset(&p, chamfer)? };
    inside(&region, source, &opening)?;
    let terminal = if pad {
        offset(&p, -chamfer)?
    } else {
        p.clone()
    };
    let mut b = Builder {
        source,
        mesh: source.clone(),
        region: &region,
        positions: vec![],
        roles: [
            "faces",
            "surface",
            "exit_surface",
            "walls",
            "floor",
            "top",
            "chamfer",
        ]
        .into_iter()
        .map(|r| (r.into(), vec![]))
        .collect(),
        samples: BTreeMap::new(),
        provenance: BTreeMap::new(),
    };
    b.remove(&region);
    if let Some(exit) = &exit {
        b.remove(exit);
    }
    let opening_row = b.row(
        &opening,
        0.,
        (chamfer == 0. || pad).then_some(exact.as_slice()),
    )?;
    b.annulus(&region, &opening_row, false, "surface")?;
    let terminal_height = if pad { height } else { -height };
    let translated = |h: f64| {
        exact
            .iter()
            .map(|p| std::array::from_fn(|k| p[k] + region.normal[k] * h))
            .collect::<Vec<[f64; 3]>>()
    };
    let terminal_exact = translated(terminal_height);
    let terminal_row = b.row(
        &terminal,
        terminal_height,
        (!pad || chamfer == 0.).then_some(terminal_exact.as_slice()),
    )?;
    if chamfer > 0. {
        let wall_height = if pad { height - chamfer } else { -chamfer };
        let wall_exact = translated(wall_height);
        let wall_row = b.row(&p, wall_height, Some(&wall_exact))?;
        if pad {
            b.join(&opening_row, &wall_row, "walls")?;
            b.join(&wall_row, &terminal_row, "chamfer")?;
        } else {
            b.join(&opening_row, &wall_row, "chamfer")?;
            b.join(&wall_row, &terminal_row, "walls")?;
        }
    } else {
        b.join(&opening_row, &terminal_row, "walls")?;
    }
    if let Some(exit) = &exit {
        b.annulus(exit, &terminal_row, true, "exit_surface")?;
    } else {
        b.cap(&terminal_row, if pad { "top" } else { "floor" })?;
    }
    let attributes = source
        .edges
        .values()
        .map(|e| (key(e.vertices), (e.seam, e.crease)))
        .collect();
    subdivision::rebuild_edges(&mut b.mesh, &attributes)?;
    for (id, edge) in &mut b.mesh.edges {
        if !source.edges.contains_key(id) {
            edge.seam = true;
        }
    }
    let scale = dimensional::feature(&b.mesh, &b.mesh.faces.keys().copied().collect::<Vec<_>>())?;
    for r in &mut b.positions {
        r.max_error = r.max_error.min(scale * 2e-6);
        if r.anchor
            .iter()
            .chain(r.target.iter())
            .any(|v| v.abs() > scale * 1e8)
        {
            return Err(unsupported(
                "solid-detail coordinates exceed feature-relative 1e8 range",
            ));
        }
    }
    let edge_loop = |row: &[VertexId]| {
        b.mesh
            .edges
            .iter()
            .filter_map(|(id, e)| {
                (0..row.len())
                    .any(|i| key([row[i], row[(i + 1) % row.len()]]) == key(e.vertices))
                    .then_some(*id)
            })
            .collect::<Vec<_>>()
    };
    let edges = BTreeMap::from([
        ("opening".into(), edge_loop(&opening_row)),
        ("terminal".into(), edge_loop(&terminal_row)),
    ]);
    let plan = PreciseOperationPlanV1 {
        authored_anchors: BTreeMap::new(),
        geometry_checks: vec![PreciseGeometryCheckV1::SolidOrientation],
        audit: None,
        source: source.clone(),
        topology: b.mesh,
        positions: b.positions,
        output_roles: b.roles,
        vertex_roles: BTreeMap::from([
            ("opening".into(), opening_row),
            ("terminal".into(), terminal_row),
        ]),
        edge_roles: edges,
        provenance: b.provenance,
    };
    validate_plan(&plan)?;
    execute_reference(&plan)?;
    Ok(plan)
}

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum RimBoundary {
    #[default]
    Outer,
    Inner,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RimChamferParams {
    pub width: f64,
    #[serde(default)]
    pub boundary: RimBoundary,
}

/// Chamfer one complete perimeter of a planar cap or annular rim adjoining straight
/// normal-extruded quad walls. Top/wall corner fields retain their exact stored values.
pub fn plan_rim_chamfer(
    source: &PreciseMeshV1,
    faces: &[FaceId],
    params: &RimChamferParams,
) -> Result<PreciseOperationPlanV1, ModelError> {
    validate(source)?;
    crate::solid_orientation::certify_precise(source)?;
    if !params.width.is_finite() || params.width <= 0. || params.width > 1e6 {
        return Err(invalid("rim chamfer width must be positive and <=1e6"));
    }
    let region = region_impl(source, faces, true)?;
    let ring = match params.boundary {
        RimBoundary::Outer => &region.boundary,
        RimBoundary::Inner => region
            .holes
            .first()
            .ok_or_else(|| unsupported("inner rim chamfer requires an annulus"))?,
    };
    let ring_set = ring.iter().copied().collect::<BTreeSet<_>>();
    let selected = faces.iter().copied().collect::<BTreeSet<_>>();
    let mut incidence: BTreeMap<[VertexId; 2], Vec<FaceId>> = BTreeMap::new();
    for (id, f) in &source.faces {
        for (i, j) in f.boundary_corner_pairs()? {
            incidence
                .entry(key([f.vertices[i], f.vertices[j]]))
                .or_default()
                .push(*id);
        }
    }
    if incidence.values().any(|v| v.len() != 2) {
        return Err(unsupported("rim chamfer requires a closed oriented solid"));
    }
    let mut walls = BTreeSet::new();
    for i in 0..ring.len() {
        let a = ring[i];
        let b = ring[(i + 1) % ring.len()];
        let owners = &incidence[&key([a, b])];
        let wall = *owners
            .iter()
            .find(|f| !selected.contains(f))
            .ok_or_else(|| unsupported("rim boundary has no exterior wall"))?;
        let f = &source.faces[&wall];
        if f.vertices.len() != 4 || f.vertices.iter().filter(|v| ring_set.contains(v)).count() != 2
        {
            return Err(unsupported(
                "rim chamfer requires one straight quad wall per boundary edge",
            ));
        }
        let lower = f
            .vertices
            .iter()
            .filter(|v| !ring_set.contains(v))
            .copied()
            .collect::<Vec<_>>();
        let mut matched = BTreeSet::new();
        for v in [a, b] {
            let p = source.vertices[&v];
            let mut found = None;
            for &other in &lower {
                let delta = sub(source.vertices[&other], p);
                let height = -dot(delta, region.normal);
                let transverse = std::array::from_fn(|k| delta[k] + region.normal[k] * height);
                if norm(transverse) <= region.scale * 1e-10
                    && height > params.width
                    && found.replace(other).is_some()
                {
                    return Err(unsupported("rim wall normal correspondence is ambiguous"));
                }
            }
            matched.insert(found.ok_or_else(|| {
                unsupported(
                    "rim wall must be straight normal extrusion with height greater than width",
                )
            })?);
        }
        if matched.len() != 2 {
            return Err(unsupported("rim wall lower correspondence collapses"));
        }
        walls.insert(wall);
    }
    if source.faces.iter().any(|(id, f)| {
        !selected.contains(id)
            && !walls.contains(id)
            && f.vertices.iter().any(|v| ring_set.contains(v))
    }) {
        return Err(unsupported(
            "rim vertex touches unsupported exterior topology",
        ));
    }
    let p = ring
        .iter()
        .map(|v| region.project(source.vertices[v]))
        .collect::<Vec<_>>();
    let inset = offset(&p, -params.width)?;
    // Audit the replacement planar domain before altering any shared source positions.
    let mut points = vec![];
    let mut ranges = vec![];
    for (index, boundary) in std::iter::once(&region.boundary)
        .chain(&region.holes)
        .enumerate()
    {
        let start = points.len();
        if (index == 0) == (params.boundary == RimBoundary::Outer) {
            points.extend(&inset);
        } else {
            points.extend(boundary.iter().map(|v| region.project(source.vertices[v])));
        }
        ranges.push(start..points.len());
    }
    profile_triangulation::check(&points, &ranges)?;
    let mut b = Builder {
        source,
        mesh: source.clone(),
        region: &region,
        positions: vec![],
        roles: ["faces", "surface", "walls", "chamfer"]
            .into_iter()
            .map(|r| (r.into(), vec![]))
            .collect(),
        samples: BTreeMap::new(),
        provenance: BTreeMap::new(),
    };
    let inset_row = b.row(&inset, 0., None)?;
    let replacement = ring
        .iter()
        .copied()
        .zip(inset_row.iter().copied())
        .collect::<BTreeMap<_, _>>();
    for id in faces {
        let face = b.mesh.faces.get_mut(id).unwrap();
        for v in &mut face.vertices {
            if let Some(new) = replacement.get(v) {
                *v = *new;
            }
        }
        b.roles.get_mut("faces").unwrap().push(*id);
        b.roles.get_mut("surface").unwrap().push(*id);
        b.provenance.insert(*id, vec![*id]);
    }
    for id in &walls {
        b.roles.get_mut("faces").unwrap().push(*id);
        b.roles.get_mut("walls").unwrap().push(*id);
        b.provenance.insert(*id, vec![*id]);
    }
    for &v in ring {
        let anchor = source.vertices[&v];
        let target = std::array::from_fn(|k| anchor[k] - region.normal[k] * params.width);
        let delta = sub(target, anchor);
        let residual = delta.map(|v| v as f32);
        let offset = std::array::from_fn(|k| (delta[k] - f64::from(residual[k])) as f32);
        b.mesh.vertices.insert(v, target);
        b.positions.push(PrecisePositionRecipeV1 {
            vertex: v,
            anchor_vertex: v,
            anchor,
            residual,
            offset,
            target,
            max_error: region.scale * 2e-6,
        });
        b.samples
            .insert(v, fields(source, &region, region.project(anchor))?);
    }
    b.join(ring, &inset_row, "chamfer")?;
    let attributes = source
        .edges
        .values()
        .map(|e| (key(e.vertices), (e.seam, e.crease)))
        .collect();
    subdivision::rebuild_edges(&mut b.mesh, &attributes)?;
    for (id, e) in &mut b.mesh.edges {
        if !source.edges.contains_key(id) {
            e.seam = true;
        }
    }
    let scale = dimensional::feature(&b.mesh, &b.mesh.faces.keys().copied().collect::<Vec<_>>())?;
    for r in &mut b.positions {
        r.max_error = r.max_error.min(scale * 2e-6);
        if r.anchor
            .iter()
            .chain(r.target.iter())
            .any(|v| v.abs() > scale * 1e8)
        {
            return Err(unsupported(
                "rim chamfer coordinates exceed feature-relative 1e8 range",
            ));
        }
    }
    let loop_edges = |row: &[VertexId]| {
        b.mesh
            .edges
            .iter()
            .filter_map(|(id, e)| {
                (0..row.len())
                    .any(|i| key([row[i], row[(i + 1) % row.len()]]) == key(e.vertices))
                    .then_some(*id)
            })
            .collect::<Vec<_>>()
    };
    let edge_roles = BTreeMap::from([
        ("lower".into(), loop_edges(ring)),
        ("upper".into(), loop_edges(&inset_row)),
    ]);
    let plan = PreciseOperationPlanV1 {
        authored_anchors: BTreeMap::new(),
        geometry_checks: vec![PreciseGeometryCheckV1::SolidOrientation],
        audit: None,
        source: source.clone(),
        topology: b.mesh,
        positions: b.positions,
        output_roles: b.roles,
        vertex_roles: BTreeMap::from([("lower".into(), ring.clone()), ("upper".into(), inset_row)]),
        edge_roles,
        provenance: b.provenance,
    };
    validate_plan(&plan)?;
    execute_reference(&plan)?;
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn solid() -> PreciseOperationPlanV1 {
        profile_solid::build(
            &PreciseMeshV1::default(),
            &profile_solid::ProfileSource {
                outer: vec![[-3., -2.], [3., -2.], [3., 2.], [-3., 2.]],
                detail_roles: true,
                holes: vec![],
                material: 7,
                shading: FaceShading::Flat,
                colors: Some(vec![[0.25, 0.5, 0.75, 1.]; 4]),
                uv1: true,
            },
            &profile_solid::Params::Draft {
                height: 3.,
                top_offset: 0.,
            },
        )
        .unwrap()
    }
    fn footprint() -> Profile {
        Profile {
            points: vec![
                [-1., -0.5, 3.],
                [1., -0.5, 3.],
                [1., 0.5, 3.],
                [-1., 0.5, 3.],
            ],
        }
    }
    fn volume(m: &PreciseMeshV1) -> f64 {
        triangles(m)
            .unwrap()
            .iter()
            .map(|(_, _, p)| dot(p[0], cross(p[1], p[2])) / 6.)
            .sum()
    }
    fn closed(m: &PreciseMeshV1) {
        let mut counts = BTreeMap::new();
        for f in m.faces.values() {
            for (i, j) in f.boundary_corner_pairs().unwrap() {
                *counts
                    .entry(key([f.vertices[i], f.vertices[j]]))
                    .or_insert(0) += 1;
            }
        }
        assert!(counts.values().all(|n| *n == 2));
    }
    #[test]
    fn pocket_pad_through_independent_volume_joined_topology_fields_and_roles() {
        let source = solid();
        for (params, expected) in [
            (
                Params::Pocket {
                    depth: 1.,
                    chamfer: 0.1,
                },
                72. - 2. - 3. * 0.1f64.powi(2) - 4. * 0.1f64.powi(3) / 3.,
            ),
            (
                Params::Pad {
                    height: 1.,
                    chamfer: 0.1,
                },
                72. + 2. - 3. * 0.1f64.powi(2) + 4. * 0.1f64.powi(3) / 3.,
            ),
            (
                Params::Through { chamfer: 0.1 },
                72. - 6. - 3. * 0.1f64.powi(2) - 4. * 0.1f64.powi(3) / 3.,
            ),
        ] {
            let exit = if matches!(params, Params::Through { .. }) {
                source.output_roles["bottom"].clone()
            } else {
                vec![]
            };
            let p = plan(
                &source.topology,
                &source.output_roles["top"],
                &exit,
                &footprint(),
                &params,
            )
            .unwrap();
            let m = execute_reference(&p).unwrap();
            assert!(
                (volume(&m) - expected).abs() < 1e-10,
                "{:?} actual {} expected {}",
                params,
                volume(&m),
                expected
            );
            closed(&m);
            assert!(p.authored_anchors.is_empty());
            assert_eq!(p.output_roles["walls"].len(), 4);
            assert_eq!(p.output_roles["chamfer"].len(), 4);
            assert_eq!(p.vertex_roles["opening"].len(), 4);
            assert_eq!(p.edge_roles["terminal"].len(), 4);
            for (v, point) in &source.topology.vertices {
                assert_eq!(m.vertices.get(v), Some(point));
            }
            for (id, f) in &source.topology.faces {
                if !source.output_roles["top"].contains(id) && !exit.contains(id) {
                    assert_eq!(m.faces[id], *f);
                    assert_eq!(
                        m.game_attributes.colors[id],
                        source.topology.game_attributes.colors[id]
                    );
                }
            }
            for id in &p.output_roles["surface"] {
                for (i, v) in m.faces[id].vertices.iter().enumerate() {
                    if let Some((source_face, j)) =
                        source.output_roles["top"].iter().find_map(|id| {
                            source.topology.faces[id]
                                .vertices
                                .iter()
                                .position(|old| old == v)
                                .map(|j| (*id, j))
                        })
                    {
                        assert_eq!(
                            m.faces[id].corner_uvs[i].map(f32::to_bits),
                            source.topology.faces[&source_face].corner_uvs[j].map(f32::to_bits)
                        );
                        assert_eq!(
                            m.game_attributes.uv1[id][i].map(f32::to_bits),
                            source.topology.game_attributes.uv1[&source_face][j].map(f32::to_bits)
                        );
                        assert_eq!(
                            m.game_attributes.colors[id][i].map(f32::to_bits),
                            source.topology.game_attributes.colors[&source_face][j]
                                .map(f32::to_bits)
                        );
                    }
                }
            }
            for id in &p.output_roles["faces"] {
                assert_eq!(m.faces[id].material, 7);
                assert!(m.game_attributes.uv1.contains_key(id));
                assert!(
                    m.game_attributes.colors[id]
                        .iter()
                        .all(|c| *c == [0.25, 0.5, 0.75, 1.])
                );
            }
            assert!(
                m.edges
                    .iter()
                    .filter(|(id, _)| !source.topology.edges.contains_key(id))
                    .all(|(_, e)| e.seam && e.crease == 0.)
            );
        }
    }
    #[test]
    fn sharp_pad_walls_face_outward_and_join_source_and_cap() {
        let source = solid();
        let p = plan(
            &source.topology,
            &source.output_roles["top"],
            &[],
            &footprint(),
            &Params::Pad {
                height: 1.,
                chamfer: 0.,
            },
        )
        .unwrap();
        let mesh = execute_reference(&p).unwrap();
        assert!((volume(&mesh) - 74.).abs() < 1e-10);
        assert!(p.output_roles["chamfer"].is_empty());
        for id in &p.output_roles["walls"] {
            let face = &mesh.faces[id];
            let [a, b, c] = [0, 1, 2].map(|i| mesh.vertices[&face.vertices[i]]);
            let normal = cross(sub(b, a), sub(c, a));
            let outward = [(a[0] + b[0]) / 2., (a[1] + b[1]) / 2., 0.];
            assert!(dot(normal, outward) > 0.);
        }
        validate(&mesh).unwrap();
    }
    #[test]
    fn exact_authored_f64_footprint_source_anchor_recipe_and_rejections() {
        let source = solid();
        let mut profile = footprint();
        profile.points[1][0] = 1.123456789012;
        profile.points[2][0] = profile.points[1][0];
        let p = plan(
            &source.topology,
            &source.output_roles["top"],
            &[],
            &profile,
            &Params::Pocket {
                depth: 0.234567890123,
                chamfer: 0.,
            },
        )
        .unwrap();
        assert!(
            p.topology
                .vertices
                .values()
                .any(|v| *v == profile.points[1])
        );
        assert!(
            p.positions
                .iter()
                .all(|r| source.topology.vertices[&r.anchor_vertex] == r.anchor)
        );
        for params in [
            Params::Pocket {
                depth: 0.,
                chamfer: 0.,
            },
            Params::Pocket {
                depth: 1.,
                chamfer: 1.,
            },
            Params::Pocket {
                depth: 4.,
                chamfer: 0.,
            },
            Params::Pad {
                height: 1.,
                chamfer: 0.6,
            },
            Params::Through { chamfer: 0. },
        ] {
            assert!(
                plan(
                    &source.topology,
                    &source.output_roles["top"],
                    &[],
                    &profile,
                    &params
                )
                .is_err(),
                "{params:?}"
            );
        }
        let mut outside = profile.clone();
        outside.points[0][0] = -3.;
        assert!(
            plan(
                &source.topology,
                &source.output_roles["top"],
                &[],
                &outside,
                &Params::Pocket {
                    depth: 1.,
                    chamfer: 0.
                }
            )
            .is_err()
        );
        let mut bad = profile.clone();
        bad.points[0][2] += 0.01;
        assert!(
            plan(
                &source.topology,
                &source.output_roles["top"],
                &[],
                &bad,
                &Params::Pocket {
                    depth: 1.,
                    chamfer: 0.
                }
            )
            .is_err()
        );
    }
    #[test]
    fn rotated_translated_f64_planes_and_erased_crease_guard() {
        let s = solid();
        let transform = |p: [f64; 3]| {
            [
                0.6 * p[0] + 0.8 * p[2] + 10000.123456789,
                p[1] + 200.234567891,
                -0.8 * p[0] + 0.6 * p[2] + 300.345678912,
            ]
        };
        let mut source = s.topology.clone();
        for p in source.vertices.values_mut() {
            *p = transform(*p);
        }
        let profile = Profile {
            points: footprint().points.into_iter().map(transform).collect(),
        };
        let p = plan(
            &source,
            &s.output_roles["top"],
            &[],
            &profile,
            &Params::Pocket {
                depth: 0.234567890123,
                chamfer: 0.,
            },
        )
        .unwrap();
        let mesh = execute_reference(&p).unwrap();
        closed(&mesh);
        assert!(mesh.vertices.values().any(|p| *p == profile.points[0]));
        for (v, p) in &source.vertices {
            assert_eq!(mesh.vertices[v], *p);
        }
        let mut source = s.topology.clone();
        let top = &s.output_roles["top"];
        let shared = source
            .edges
            .iter()
            .find(|(_, e)| {
                top.iter().all(|id| {
                    e.vertices
                        .iter()
                        .all(|v| source.faces[id].vertices.contains(v))
                })
            })
            .map(|(id, _)| *id)
            .unwrap();
        source.edges.get_mut(&shared).unwrap().crease = 1.;
        assert!(
            plan(
                &source,
                top,
                &[],
                &footprint(),
                &Params::Pocket {
                    depth: 1.,
                    chamfer: 0.
                }
            )
            .unwrap_err()
            .to_string()
            .contains("crease")
        );
    }
    fn reverse_faces(mesh: &mut PreciseMeshV1, ids: &[FaceId]) {
        for id in ids {
            mesh.faces.get_mut(id).unwrap().vertices.reverse();
            mesh.faces.get_mut(id).unwrap().corner_uvs.reverse();
            if let Some(v) = mesh.game_attributes.uv1.get_mut(id) {
                v.reverse();
            }
            if let Some(v) = mesh.game_attributes.colors.get_mut(id) {
                v.reverse();
            }
        }
    }
    fn extra_box(source: &PreciseMeshV1, z: f64, inward: bool) -> PreciseMeshV1 {
        let profile = profile_solid::ProfileSource {
            outer: vec![[19.75, -0.25], [20.25, -0.25], [20.25, 0.25], [19.75, 0.25]],
            detail_roles: false,
            holes: vec![],
            material: 0,
            shading: FaceShading::Flat,
            colors: None,
            uv1: false,
        };
        let added = profile_solid::build(
            source,
            &profile,
            &profile_solid::Params::Draft {
                height: 0.25,
                top_offset: 0.,
            },
        )
        .unwrap();
        let mut mesh = added.topology;
        for (id, p) in &mut mesh.vertices {
            if id.0 >= source.next_id {
                p[0] -= 20.;
                p[2] += z;
            }
        }
        if inward {
            reverse_faces(&mut mesh, &added.output_roles["faces"]);
        }
        validate(&mesh).unwrap();
        mesh
    }
    #[test]
    fn exact_solid_certificate_rejects_inward_sources_and_enclosed_air_shells() {
        let s = solid();
        let mut inward = s.topology.clone();
        reverse_faces(&mut inward, &s.output_roles["faces"]);
        validate(&inward).unwrap();
        assert!(
            plan(
                &inward,
                &s.output_roles["top"],
                &[],
                &footprint(),
                &Params::Pocket {
                    depth: 1.,
                    chamfer: 0.
                }
            )
            .unwrap_err()
            .to_string()
            .contains("orientation")
        );
        assert!(
            dimensional::geometry_checks(&[PreciseGeometryCheckV1::SolidOrientation], &inward)
                .is_err()
        );
        let cavity = extra_box(&s.topology, 1., true);
        crate::solid_orientation::certify_precise(&cavity).unwrap();
        // The cut wholly encloses the inner cavity without triangle intersections.
        for (params, exit) in [
            (
                Params::Pocket {
                    depth: 2.5,
                    chamfer: 0.,
                },
                vec![],
            ),
            (
                Params::Through { chamfer: 0. },
                s.output_roles["bottom"].clone(),
            ),
        ] {
            let e = plan(
                &cavity,
                &s.output_roles["top"],
                &exit,
                &footprint(),
                &params,
            )
            .unwrap_err();
            assert!(e.to_string().contains("orientation"), "{e}");
        }
        let separate = extra_box(&s.topology, 3.25, false);
        crate::solid_orientation::certify_precise(&separate).unwrap();
        let e = plan(
            &separate,
            &s.output_roles["top"],
            &[],
            &footprint(),
            &Params::Pad {
                height: 1.,
                chamfer: 0.,
            },
        )
        .unwrap_err();
        assert!(e.to_string().contains("orientation"), "{e}");
        let valid = plan(
            &s.topology,
            &s.output_roles["top"],
            &[],
            &footprint(),
            &Params::Pocket {
                depth: 1.,
                chamfer: 0.,
            },
        )
        .unwrap();
        assert_eq!(
            valid.geometry_checks,
            vec![PreciseGeometryCheckV1::SolidOrientation]
        );
        assert_eq!(
            serde_json::to_value(&valid.geometry_checks[0]).unwrap(),
            serde_json::json!({"kind":"solid_orientation"})
        );
    }
    #[test]
    fn exact_nesting_retains_binary64_clearance_below_f32_spacing() {
        let s = solid();
        let cavity = extra_box(&s.topology, 2.75 - 1e-9, true);
        let cavity_top = cavity
            .vertices
            .iter()
            .filter(|(id, _)| id.0 >= s.topology.next_id)
            .map(|(_, p)| p[2])
            .fold(f64::NEG_INFINITY, f64::max);
        assert!(cavity_top < 3.);
        assert_eq!(cavity_top as f32, 3f32);
        crate::solid_orientation::certify_precise(&cavity).unwrap();
        // A loss of that clearance makes the shells touch and must reject, rather
        // than silently certifying a rounded version of the source.
        let mut rounded = cavity.clone();
        for (id, p) in &mut rounded.vertices {
            if id.0 >= s.topology.next_id {
                p[2] = f64::from(p[2] as f32);
            }
        }
        assert!(validate(&rounded).is_err());
    }
    #[test]
    fn continuous_but_non_affine_multitriangle_fields_reject_remeshing() {
        let s = solid();
        let top = &s.output_roles["top"];
        let frame = &s.topology.faces[&top[0]].vertices;
        let changed = *s.topology.faces[&top[1]]
            .vertices
            .iter()
            .find(|v| !frame.contains(v))
            .unwrap();
        for channel in 0..3 {
            let mut source = s.topology.clone();
            for id in top {
                if let Some(i) = source.faces[id].vertices.iter().position(|v| *v == changed) {
                    match channel {
                        0 => source.faces.get_mut(id).unwrap().corner_uvs[i][0] += 0.25,
                        1 => source.game_attributes.uv1.get_mut(id).unwrap()[i][0] += 0.25,
                        _ => source.game_attributes.colors.get_mut(id).unwrap()[i][0] += 0.25,
                    }
                }
            }
            validate(&source).unwrap();
            let error = plan(
                &source,
                top,
                &[],
                &footprint(),
                &Params::Pocket {
                    depth: 1.,
                    chamfer: 0.,
                },
            )
            .unwrap_err();
            assert!(
                error.to_string().contains("affine"),
                "channel {channel}: {error}"
            );
        }
    }
    #[test]
    fn standalone_cap_chamfer_volume_source_fields_and_fixed_lower_rows() {
        let s = solid();
        let width = 0.125;
        let p = plan_rim_chamfer(
            &s.topology,
            &s.output_roles["top"],
            &RimChamferParams {
                width,
                boundary: RimBoundary::Outer,
            },
        )
        .unwrap();
        let m = execute_reference(&p).unwrap();
        closed(&m);
        let expected = 72. - 10. * width * width + 4. * width * width * width / 3.;
        assert!((volume(&m) - expected).abs() < 1e-10);
        assert_eq!(p.output_roles["surface"].len(), 2);
        assert_eq!(p.output_roles["chamfer"].len(), 4);
        assert_eq!(p.output_roles["walls"].len(), 4);
        for id in s.topology.faces.keys() {
            assert_eq!(m.faces[id].corner_uvs, s.topology.faces[id].corner_uvs);
            assert_eq!(
                m.game_attributes.colors[id],
                s.topology.game_attributes.colors[id]
            );
            assert_eq!(
                m.game_attributes.uv1[id],
                s.topology.game_attributes.uv1[id]
            );
        }
        for (v, point) in &s.topology.vertices {
            if !p.vertex_roles["lower"].contains(v) {
                assert_eq!(m.vertices[v], *point);
            }
        }
        assert!(
            plan_rim_chamfer(
                &s.topology,
                &s.output_roles["top"],
                &RimChamferParams {
                    width: 3.,
                    boundary: RimBoundary::Outer
                }
            )
            .is_err()
        );
        assert!(
            plan_rim_chamfer(
                &s.topology,
                &s.output_roles["top"],
                &RimChamferParams {
                    width,
                    boundary: RimBoundary::Inner
                }
            )
            .is_err()
        );
    }
    #[test]
    fn annular_rim_outer_inner_chamfer_preserves_fields_and_closed_volume() {
        let s = profile_solid::build(
            &PreciseMeshV1::default(),
            &profile_solid::ProfileSource {
                outer: vec![[-3., -2.], [3., -2.], [3., 2.], [-3., 2.]],
                detail_roles: true,
                holes: vec![],
                material: 9,
                shading: FaceShading::Flat,
                colors: None,
                uv1: true,
            },
            &profile_solid::Params::Hollow {
                wall: 0.5,
                floor: 0.5,
                stations: vec![
                    ProfileStation {
                        height: 0.,
                        offset: 0.,
                    },
                    ProfileStation {
                        height: 3.,
                        offset: 0.,
                    },
                ],
            },
        )
        .unwrap();
        for boundary in [RimBoundary::Outer, RimBoundary::Inner] {
            let p = plan_rim_chamfer(
                &s.topology,
                &s.output_roles["rim.ring_0"],
                &RimChamferParams {
                    width: 0.125,
                    boundary,
                },
            )
            .unwrap();
            let m = execute_reference(&p).unwrap();
            closed(&m);
            assert!(volume(&m) < volume(&s.topology));
            assert_eq!(p.output_roles["surface"].len(), 4);
            for id in &s.output_roles["rim"] {
                assert_eq!(m.faces[id].corner_uvs, s.topology.faces[id].corner_uvs);
            }
        }
    }
}
