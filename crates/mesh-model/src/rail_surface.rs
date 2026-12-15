//! Explicit sampled open sheets. Planning uses authored f64 coordinates; generated
//! constants and triangle recipes execute through the configured modeling executor.
use super::*;
type Point = [f64; 3];
/// Cell representation; omitted topology retains the original triangle allocation.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceTopology {
    #[default]
    Triangles,
    Quads,
}
impl SurfaceTopology {
    pub fn is_triangles(&self) -> bool {
        *self == Self::Triangles
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TwoRailSweepParams {
    pub left_rail: Vec<Point>,
    pub right_rail: Vec<Point>,
    /// Explicit matched physical chord distances, increasing independently.
    pub stations: Vec<[f64; 2]>,
    /// Across-width fraction and physical normal height; endpoints are [0,0], [1,0].
    /// Normal is unit(across × progress); +X across and +Y progress gives +Z.
    pub section: Vec<[f64; 2]>,
    #[serde(default, skip_serializing_if = "SurfaceTopology::is_triangles")]
    pub topology: SurfaceTopology,
    pub material: u32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpenSectionSweepParams {
    /// Explicit open station polyline; no implicit resampling.
    pub path: Vec<Point>,
    /// Open physical local X/Y section, with no repeated endpoint.
    pub section: Vec<[f64; 2]>,
    /// Projected local Y at the first station, minimally transported thereafter.
    /// Local X is Y × path tangent. No implicit caps or closing section edge.
    pub initial_up: Point,
    #[serde(default, skip_serializing_if = "SurfaceTopology::is_triangles")]
    pub topology: SurfaceTopology,
    pub material: u32,
}
fn minus(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}
fn unit(v: Point) -> Result<Point, ModelError> {
    let n = v[0].hypot(v[1]).hypot(v[2]);
    if !n.is_finite() || n <= 1e-12 {
        return Err(invalid("surface sweep has collapsed or ambiguous frame"));
    }
    Ok(v.map(|x| x / n))
}
pub(crate) fn section_check(section: &[[f64; 2]]) -> Result<(), ModelError> {
    if !(2..=64).contains(&section.len()) {
        return Err(unsupported("open section requires 2..64 points"));
    }
    authored_path::validate(&authored_path::Path {
        points: section.iter().map(|p| [p[0], p[1], 0.]).collect(),
    })?;
    Ok(())
}
fn tangents(path: &[Point]) -> Result<Vec<Point>, ModelError> {
    authored_path::validate(&authored_path::Path {
        points: path.to_vec(),
    })?;
    let d = path
        .windows(2)
        .map(|p| unit(minus(p[1], p[0])))
        .collect::<Result<Vec<_>, _>>()?;
    (0..path.len())
        .map(|i| {
            if i == 0 {
                Ok(d[0])
            } else if i == path.len() - 1 {
                Ok(d[i - 1])
            } else {
                if dot(d[i - 1], d[i]) <= -0.999 {
                    return Err(unsupported("surface sweep path reverses"));
                }
                unit(std::array::from_fn(|k| d[i - 1][k] + d[i][k]))
            }
        })
        .collect()
}
/// Minimal-rotation frames shared by sampled open surface consumers.
pub(crate) fn frames(path: &[Point], up: Point) -> Result<Vec<(Point, Point)>, ModelError> {
    let t = tangents(path)?;
    if up.iter().any(|x| !x.is_finite()) {
        return Err(invalid("surface sweep initial_up must be finite"));
    }
    let projected = std::array::from_fn(|k| up[k] - dot(up, t[0]) * t[0][k]);
    if dot(projected, projected) <= dot(up, up) * 1e-12 {
        return Err(invalid("surface sweep initial_up is parallel to path"));
    }
    let mut y = unit(projected)?;
    let mut result = Vec::new();
    for i in 0..t.len() {
        if i > 0 {
            let axis = cross(t[i - 1], t[i]);
            let sin = dot(axis, axis).sqrt();
            let cos = dot(t[i - 1], t[i]);
            if cos <= -0.999 {
                return Err(invalid("surface sweep transport reverses"));
            }
            if sin > 1e-14 {
                let a = axis.map(|x| x / sin);
                let c = cross(a, y);
                let d = dot(a, y);
                y = std::array::from_fn(|k| y[k] * cos + c[k] * sin + a[k] * d * (1. - cos));
            }
            y = unit(std::array::from_fn(|k| y[k] - dot(y, t[i]) * t[i][k]))?;
        }
        result.push((unit(cross(y, t[i]))?, y));
    }
    Ok(result)
}
pub(crate) fn open(
    source: &PolyMesh,
    p: &OpenSectionSweepParams,
) -> Result<OperationPlan, ModelError> {
    section_check(&p.section)?;
    if !(2..=64).contains(&p.path.len()) {
        return Err(unsupported(
            "open section sweep requires 2..64 path stations",
        ));
    }
    let f = frames(&p.path, p.initial_up)?;
    let rows = p
        .path
        .iter()
        .zip(f)
        .map(|(o, (x, y))| {
            p.section
                .iter()
                .map(|q| std::array::from_fn(|k| o[k] + q[0] * x[k] + q[1] * y[k]))
                .collect()
        })
        .collect::<Vec<Vec<Point>>>();
    sheet(source, &rows, p.material, p.topology)
}
pub(crate) fn two_rail(
    source: &PolyMesh,
    p: &TwoRailSweepParams,
) -> Result<OperationPlan, ModelError> {
    section_check(&p.section)?;
    if p.section.first() != Some(&[0., 0.])
        || p.section.last() != Some(&[1., 0.])
        || p.section.windows(2).any(|q| q[1][0] <= q[0][0])
    {
        return Err(invalid(
            "two-rail section requires increasing width fractions from [0,0] to [1,0]",
        ));
    }
    if !(2..=64).contains(&p.stations.len())
        || p.stations.iter().flatten().any(|x| !x.is_finite())
        || p.stations
            .windows(2)
            .any(|s| s[1][0] <= s[0][0] || s[1][1] <= s[0][1])
    {
        return Err(invalid(
            "two-rail sweep requires 2..64 independently increasing matched distances",
        ));
    }
    if !(2..=513).contains(&p.left_rail.len()) || !(2..=513).contains(&p.right_rail.len()) {
        return Err(unsupported(
            "two-rail input polylines require 2..513 points each",
        ));
    }
    let left = authored_path::Path {
        points: p.left_rail.clone(),
    };
    let right = authored_path::Path {
        points: p.right_rail.clone(),
    };
    let left = authored_path::ValidatedPath::new(&left)?;
    let right = authored_path::ValidatedPath::new(&right)?;
    let l = p
        .stations
        .iter()
        .map(|s| left.sample(s[0]).map(|s| s.position))
        .collect::<Result<Vec<_>, _>>()?;
    let r = p
        .stations
        .iter()
        .map(|s| right.sample(s[1]).map(|s| s.position))
        .collect::<Result<Vec<_>, _>>()?;
    let lt = tangents(&l)?;
    let rt = tangents(&r)?;
    let mut normals = Vec::new();
    let mut widths = Vec::new();
    let mut rows = Vec::new();
    for i in 0..l.len() {
        let width = minus(r[i], l[i]);
        let across = unit(width)?;
        let progress = unit(std::array::from_fn(|k| lt[i][k] + rt[i][k]))?;
        if dot(lt[i], rt[i]) <= 0. {
            return Err(invalid("two-rail station progress is inverted"));
        }
        let normal = unit(cross(across, progress))?;
        if i > 0 && (dot(normals[i - 1], normal) <= 0. || dot(widths[i - 1], across) <= 0.) {
            return Err(invalid("two-rail frames cross or invert"));
        }
        normals.push(normal);
        widths.push(across);
        rows.push(
            p.section
                .iter()
                .map(|q| std::array::from_fn(|k| l[i][k] + q[0] * width[k] + q[1] * normal[k]))
                .collect::<Vec<Point>>(),
        );
    }
    sheet(source, &rows, p.material, p.topology)
}
pub(crate) fn sheet(
    source: &PolyMesh,
    rows: &[Vec<Point>],
    material: u32,
    topology: SurfaceTopology,
) -> Result<OperationPlan, ModelError> {
    let new_vertices = rows
        .len()
        .checked_mul(rows[0].len())
        .ok_or_else(|| unsupported("surface sweep resource overflow"))?;
    let triangles_per_cell = 2;
    let faces_per_cell = if topology == SurfaceTopology::Quads {
        1
    } else {
        2
    };
    let new_faces = (rows.len() - 1)
        .checked_mul(rows[0].len() - 1)
        .and_then(|v| v.checked_mul(faces_per_cell))
        .ok_or_else(|| unsupported("surface sweep resource overflow"))?;
    if source
        .vertices
        .len()
        .checked_add(new_vertices)
        .is_none_or(|n| n > 100_000)
        || source
            .faces
            .len()
            .checked_add(new_faces)
            .is_none_or(|n| n > 100_000)
    {
        return Err(unsupported("surface sweep exceeds 100000 entity budget"));
    }
    let existing_triangles = source
        .faces
        .values()
        .try_fold(0usize, |total, f| {
            total.checked_add(
                f.vertices
                    .len()
                    .saturating_add(2 * f.hole_starts.len())
                    .saturating_sub(2),
            )
        })
        .ok_or_else(|| unsupported("surface sweep triangle budget overflow"))?;
    if existing_triangles
        .checked_add((rows.len() - 1) * (rows[0].len() - 1) * triangles_per_cell)
        .is_none_or(|n| n > spatial::MAX_TRIANGLES)
    {
        return Err(unsupported("surface sweep exceeds derived triangle budget"));
    }
    let r = rows.len();
    let c = rows[0].len();
    let new_edges = r * (c - 1)
        + c * (r - 1)
        + if topology == SurfaceTopology::Triangles {
            (r - 1) * (c - 1)
        } else {
            0
        };
    source
        .next_id
        .checked_add((new_vertices + new_faces + new_edges) as u64)
        .ok_or_else(|| invalid("surface sweep ID capacity exhausted"))?;
    // A long path must never hide loss of small cross-section detail. Audit
    // against the smallest physical neighboring distance in either grid axis.
    let mut scale = f64::INFINITY;
    for i in 0..rows.len() {
        for j in 0..rows[0].len() {
            for other in [rows[i].get(j + 1).copied(), rows.get(i + 1).map(|r| r[j])]
                .into_iter()
                .flatten()
            {
                let delta = minus(other, rows[i][j]);
                let length = delta[0].hypot(delta[1]).hypot(delta[2]);
                if !length.is_finite() || length <= 1e-12 {
                    return Err(invalid(
                        "surface sweep grid has collapsed or nonfinite spacing",
                    ));
                }
                scale = scale.min(length);
            }
        }
    }
    if !scale.is_finite()
        || rows
            .iter()
            .flatten()
            .flatten()
            .any(|x| !x.is_finite() || x.abs() > scale * 1e8)
    {
        return Err(unsupported(
            "surface sweep exceeds local numerical audit range 1e8",
        ));
    }
    let mut mesh = source.clone();
    let mut ids = Vec::new();
    for row in rows {
        let mut ring = Vec::new();
        for p in row {
            let q = p.map(|v| v as f32);
            if q.iter().any(|x| !x.is_finite())
                || (0..3).any(|i| {
                    (f64::from(q[i]) - p[i]).abs() > scale * 2e-6 || (p[i] != 0. && q[i] == 0.)
                })
            {
                return Err(unsupported(
                    "surface sweep exceeds relative f32 placement bound 2e-6",
                ));
            }
            ring.push(add_vertex(&mut mesh, q)?);
        }
        ids.push(ring);
    }
    let mut faces = Vec::new();
    let n = ids[0].len();
    for i in 0..rows.len() - 1 {
        for j in 0..n - 1 {
            let v = [ids[i][j], ids[i][j + 1], ids[i + 1][j + 1], ids[i + 1][j]];
            let uv = [
                [
                    j as f32 / (n - 1) as f32,
                    i as f32 / (rows.len() - 1) as f32,
                ],
                [
                    (j + 1) as f32 / (n - 1) as f32,
                    i as f32 / (rows.len() - 1) as f32,
                ],
                [
                    (j + 1) as f32 / (n - 1) as f32,
                    (i + 1) as f32 / (rows.len() - 1) as f32,
                ],
                [
                    j as f32 / (n - 1) as f32,
                    (i + 1) as f32 / (rows.len() - 1) as f32,
                ],
            ];
            let a = rows[i][j];
            let b = rows[i][j + 1];
            let c = rows[i + 1][j + 1];
            let d = rows[i + 1][j];
            let first = cross(minus(b, a), minus(c, a));
            let second = cross(minus(c, a), minus(d, a));
            if dot(unit(first)?, unit(second)?) <= 0. {
                return Err(invalid("surface sweep cell folds or crosses"));
            }
            if topology == SurfaceTopology::Quads {
                let face = add_face(&mut mesh, v.to_vec(), uv.to_vec(), material)?;
                mesh.faces.get_mut(&face).unwrap().quad_diagonal = Some(QuadDiagonal::ZeroTwo);
                faces.push(face);
            } else {
                for tri in [[0, 1, 2], [0, 2, 3]] {
                    faces.push(add_face(
                        &mut mesh,
                        tri.map(|k| v[k]).to_vec(),
                        tri.map(|k| uv[k]).to_vec(),
                        material,
                    )?);
                }
            }
        }
    }
    rebuild_edges(&mut mesh)?;
    validate(&mesh)?;
    let mut plan = game::explicit_plan(
        source,
        mesh,
        BTreeMap::from([("faces".into(), faces.clone()), ("surface".into(), faces)]),
    )?;
    for (name, chain) in [
        ("left", ids.iter().map(|r| r[0]).collect::<Vec<_>>()),
        ("right", ids.iter().map(|r| r[n - 1]).collect()),
        ("start", ids[0].clone()),
        ("end", ids.last().unwrap().clone()),
    ] {
        let edges = chain
            .windows(2)
            .map(|v| {
                let pair = key([v[0], v[1]]);
                plan.topology
                    .edges
                    .iter()
                    .find(|(_, e)| key(e.vertices) == pair)
                    .map(|(&id, _)| id)
                    .ok_or_else(|| invalid("surface boundary edge missing"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        plan.vertex_roles.insert(name.into(), chain);
        plan.edge_roles.insert(name.into(), edges);
    }
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rails() -> TwoRailSweepParams {
        TwoRailSweepParams {
            left_rail: vec![[0., 0., 0.], [0., 3., 0.]],
            right_rail: vec![[2., 0., 0.], [2., 3., 0.]],
            stations: vec![[0., 0.], [1., 1.], [3., 3.]],
            section: vec![[0., 0.], [1., 0.]],
            topology: SurfaceTopology::Triangles,
            material: 7,
        }
    }
    #[test]
    fn validated_sample_two_rail_knot_geometry() {
        let mut params = rails();
        params.left_rail = vec![[0., 0., 0.], [0., 1., 0.], [0., 3., 1.]];
        params.right_rail = vec![[2., 0., 0.], [2., 1., 0.], [2., 3., 1.]];
        let length = 1. + 5f64.sqrt();
        params.stations = vec![[0., 0.], [1., 1.], [2., 2.], [length, length]];
        let plan = two_rail(&PolyMesh::default(), &params).unwrap();
        let mesh = evaluate_reference(&plan).unwrap();
        let expected = [
            [0., 0., 0.],
            [0., 1., 0.],
            [0., 1. + 2. / 5f64.sqrt(), 1. / 5f64.sqrt()],
            [0., 3., 1.],
        ];
        for (i, expected) in expected.into_iter().enumerate() {
            assert_eq!(
                mesh.vertices[&plan.vertex_roles["left"][i]],
                expected.map(|v| v as f32)
            );
            assert_eq!(
                mesh.vertices[&plan.vertex_roles["right"][i]],
                [2., expected[1] as f32, expected[2] as f32]
            );
        }
        // Both geometries validate before any distance query (legacy error precedence).
        params.stations[0][0] = -1.;
        params.right_rail[1] = params.right_rail[0];
        assert!(
            two_rail(&PolyMesh::default(), &params)
                .unwrap_err()
                .to_string()
                .contains("collapsed direction")
        );
    }
    fn area(m: &PolyMesh) -> f64 {
        m.faces
            .values()
            .map(|f| {
                let a = m.vertices[&f.vertices[0]];
                let b = m.vertices[&f.vertices[1]];
                let c = m.vertices[&f.vertices[2]];
                let n = cross(sub(b, a), sub(c, a));
                dot(n, n).sqrt() / 2.
            })
            .sum()
    }
    #[test]
    fn omitted_topology_is_exact_legacy_and_quads_preserve_cells() {
        let legacy = rails();
        let mut json = serde_json::to_value(&legacy).unwrap();
        json.as_object_mut().unwrap().remove("topology");
        let omitted: TwoRailSweepParams = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(serde_json::to_value(&omitted).unwrap(), json);
        let a = two_rail(&PolyMesh::default(), &legacy).unwrap();
        let b = two_rail(&PolyMesh::default(), &omitted).unwrap();
        assert_eq!(
            evaluate_reference(&a).unwrap(),
            evaluate_reference(&b).unwrap()
        );
        assert_eq!(a.output_roles, b.output_roles);
        let mut q = legacy;
        q.topology = SurfaceTopology::Quads;
        let c = two_rail(&PolyMesh::default(), &q).unwrap();
        let m = evaluate_reference(&c).unwrap();
        assert_eq!(m.faces.len(), 2);
        assert_eq!(m.vertices, evaluate_reference(&a).unwrap().vertices);
        assert!(
            m.faces
                .values()
                .all(|f| f.vertices.len() == 4 && f.quad_diagonal == Some(QuadDiagonal::ZeroTwo))
        );
        assert_eq!(c.edge_roles["left"].len(), 2);
        let open = OpenSectionSweepParams {
            path: vec![[0., 0., 0.], [0., 3., 0.]],
            section: vec![[0., 0.], [1., 0.]],
            initial_up: [0., 0., 1.],
            topology: SurfaceTopology::Triangles,
            material: 2,
        };
        let mut json = serde_json::to_value(&open).unwrap();
        json.as_object_mut().unwrap().remove("topology");
        let default: OpenSectionSweepParams = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(serde_json::to_value(&default).unwrap(), json);
        assert_eq!(
            evaluate_reference(&super::open(&PolyMesh::default(), &open).unwrap()).unwrap(),
            evaluate_reference(&super::open(&PolyMesh::default(), &default).unwrap()).unwrap()
        );
    }
    #[test]
    fn analytic_plane_area_correspondence_and_open_boundaries() {
        let p = two_rail(&PolyMesh::default(), &rails()).unwrap();
        let m = evaluate_reference(&p).unwrap();
        assert!((area(&m) - 6.).abs() < 1e-12);
        assert_eq!(m.faces.len(), 4);
        assert_eq!(p.vertex_roles["left"].len(), 3);
        assert_eq!(p.edge_roles["left"].len(), 2);
        assert_eq!(p.edge_roles["start"].len(), 1);
        for f in m.faces.values() {
            assert_eq!(f.material, 7);
            assert!(
                f.corner_uvs
                    .iter()
                    .all(|uv| uv.iter().all(|v| (0. ..=1.).contains(v)))
            );
        }
        assert_eq!(m.vertices[&p.vertex_roles["left"][1]], [0., 1., 0.]);
        let mut bad = rails();
        bad.stations[1] = [1., 0.];
        assert!(two_rail(&PolyMesh::default(), &bad).is_err());
    }
    #[test]
    fn physical_gutter_section_is_uncapped_and_has_expected_area() {
        let p = open(
            &PolyMesh::default(),
            &OpenSectionSweepParams {
                path: vec![[0., 0., 0.], [0., 3., 0.]],
                section: vec![[-1., 0.], [-1., -1.], [1., -1.], [1., 0.]],
                initial_up: [0., 0., 1.],
                topology: SurfaceTopology::Triangles,
                material: 4,
            },
        )
        .unwrap();
        let m = evaluate_reference(&p).unwrap();
        assert_eq!(m.faces.len(), 6);
        assert!((area(&m) - 12.).abs() < 1e-12);
        assert_eq!(m.vertices[&p.vertex_roles["start"][1]], [1., 0., -1.]);
        assert_eq!(p.edge_roles["start"].len(), 3);
        assert_eq!(p.edge_roles["end"].len(), 3);
    }
    #[test]
    fn crossed_rails_collapsed_sections_and_parallel_up_reject() {
        let mut p = rails();
        p.right_rail = vec![[2., 0., 0.], [-2., 3., 0.]];
        p.stations = vec![[0., 0.], [3., 5.]];
        assert!(two_rail(&PolyMesh::default(), &p).is_err());
        p = rails();
        p.right_rail = p.left_rail.clone();
        assert!(two_rail(&PolyMesh::default(), &p).is_err());
        assert!(
            open(
                &PolyMesh::default(),
                &OpenSectionSweepParams {
                    path: vec![[0., 0., 0.], [0., 1., 0.]],
                    section: vec![[0., 0.], [1., 0.]],
                    initial_up: [0., 1., 0.],
                    topology: SurfaceTopology::Triangles,
                    material: 0
                }
            )
            .is_err()
        );
    }
    #[test]
    fn local_precision_and_nonzero_underflow_are_guarded() {
        let mut p = rails();
        p.left_rail = vec![[0., 0., 0.], [0., 10_000_000., 0.]];
        p.right_rail = vec![[0.0001, 0., 0.], [0.0001, 10_000_000., 0.]];
        p.stations = vec![[0., 0.], [10_000_000., 10_000_000.]];
        assert!(two_rail(&PolyMesh::default(), &p).is_err());
        assert!(
            open(
                &PolyMesh::default(),
                &OpenSectionSweepParams {
                    path: vec![[0., 0., 0.], [0., 2., 0.]],
                    section: vec![[0., 1e-46], [1., 1e-46]],
                    initial_up: [0., 0., 1.],
                    topology: SurfaceTopology::Triangles,
                    material: 0,
                }
            )
            .is_err()
        );
    }
    #[test]
    fn existing_source_fields_are_preserved() {
        let base = two_rail(&PolyMesh::default(), &rails()).unwrap();
        let mut source = evaluate_reference(&base).unwrap();
        let edge = *source.edges.keys().next().unwrap();
        source.edges.get_mut(&edge).unwrap().seam = true;
        source.edges.get_mut(&edge).unwrap().crease = 0.7;
        let face = *source.faces.keys().next().unwrap();
        source.game_attributes.uv1.insert(face, vec![[0.1, 0.2]; 3]);
        source
            .game_attributes
            .colors
            .insert(face, vec![[0.2, 0.3, 0.4, 1.]; 3]);
        let mut params = rails();
        params.topology = SurfaceTopology::Quads;
        for p in params.left_rail.iter_mut().chain(&mut params.right_rail) {
            p[2] += 4.;
        }
        let p = two_rail(&source, &params).unwrap();
        let m = evaluate_reference(&p).unwrap();
        for (id, v) in &source.vertices {
            assert_eq!(&m.vertices[id], v);
        }
        for (id, f) in &source.faces {
            assert_eq!(&m.faces[id], f);
        }
        assert_eq!(m.game_attributes, source.game_attributes);
        for (id, e) in &source.edges {
            assert_eq!(&m.edges[id], e);
        }
    }
}
