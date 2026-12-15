use mesh_model::{
    plane_trim::{KeepSide, Params, Plane},
    *,
};
use std::collections::{BTreeMap, BTreeSet};
const FROZEN: &str = include_str!("fixtures/plane-trim-attributed-housing.mesh.json");
fn housing() -> PolyMesh {
    assert_eq!(
        FROZEN
            .bytes()
            .fold(0xcbf29ce484222325u64, |hash, byte| (hash ^ u64::from(byte))
                .wrapping_mul(0x100000001b3)),
        0x3624c92717086a7f
    );
    serde_json::from_str(FROZEN).unwrap()
}
fn params() -> Params {
    Params {
        plane: Plane {
            origin: [0., 0., 1.],
            normal: [-0.125, -0.0625, 1.],
        },
        keep: KeepSide::Negative,
        cap: true,
        material: 9,
        max_rounding_error: 1e-7,
    }
}
fn operation(source: &PolyMesh, p: Params) -> Operation {
    Operation::PlaneTrim {
        faces: source.faces.keys().copied().collect(),
        params: Box::new(p),
    }
}
#[track_caller]
fn rejected(m: &PolyMesh, op: Operation) -> ModelError {
    let before = serde_json::to_vec(m).unwrap();
    let error = plan(m, &op).err().expect("invalid plane trim was accepted");
    assert_eq!(before, serde_json::to_vec(m).unwrap());
    error
}
fn volume(mesh: &PolyMesh) -> f64 {
    let triangulation = triangulate(mesh).unwrap();
    triangulation
        .mesh
        .triangles
        .iter()
        .map(|triangle| {
            let [a, b, c] =
                triangle.map(|i| triangulation.mesh.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
fn pair(mut p: [VertexId; 2]) -> [VertexId; 2] {
    p.sort();
    p
}
fn incidence(m: &PolyMesh) -> BTreeMap<[VertexId; 2], Vec<(VertexId, VertexId)>> {
    let mut out = BTreeMap::<_, Vec<_>>::new();
    for f in m.faces.values() {
        for (i, j) in f.boundary_corner_pairs().unwrap() {
            let (a, b) = (f.vertices[i], f.vertices[j]);
            out.entry(pair([a, b])).or_default().push((a, b));
        }
    }
    out
}
fn exact_preserved_records(source: &PolyMesh, output: &PolyMesh) {
    for (&id, point) in &source.vertices {
        if let Some(q) = output.vertices.get(&id) {
            assert_eq!(point.map(f32::to_bits), q.map(f32::to_bits));
        }
    }
    for (&id, face) in &source.faces {
        if let Some(out) = output.faces.get(&id) {
            assert_eq!(
                serde_json::to_vec(face).unwrap(),
                serde_json::to_vec(out).unwrap()
            );
            assert_eq!(
                serde_json::to_vec(&source.game_attributes.uv1.get(&id)).unwrap(),
                serde_json::to_vec(&output.game_attributes.uv1.get(&id)).unwrap()
            );
            assert_eq!(
                serde_json::to_vec(&source.game_attributes.colors.get(&id)).unwrap(),
                serde_json::to_vec(&output.game_attributes.colors.get(&id)).unwrap()
            );
        }
    }
    for (&id, edge) in &source.edges {
        if let Some(out) = output.edges.get(&id) {
            assert_eq!(
                serde_json::to_vec(edge).unwrap(),
                serde_json::to_vec(out).unwrap()
            );
        }
    }
}
fn field_oracle(source: &PolyMesh, p: &OperationPlan) {
    let output = &p.topology;
    let caps = p.output_roles["caps"]
        .iter()
        .copied()
        .collect::<BTreeSet<_>>();
    for (&id, face) in &output.faces {
        if caps.contains(&id) {
            assert_eq!(face.material, 9);
            assert_eq!(face.shading, FaceShading::Flat);
            assert_eq!(face.vertices.len(), 3);
            assert_eq!(output.game_attributes.uv1[&id], face.corner_uvs);
            assert_eq!(
                output.game_attributes.colors[&id],
                vec![[0.25, 0.5, 0.75, 1.]; 3]
            );
            continue;
        }
        assert_eq!(face.material, 3);
        assert_eq!(p.provenance[&id].len(), 1);
        assert!(source.faces.contains_key(&p.provenance[&id][0]));
        for (i, v) in face.vertices.iter().enumerate() {
            assert_eq!(
                output.game_attributes.uv1[&id][i].map(f32::to_bits),
                [output.vertices[v][0], output.vertices[v][1]].map(f32::to_bits)
            );
            assert_eq!(output.game_attributes.colors[&id][i], [0.25, 0.5, 0.75, 1.]);
        }
    }
}
#[test]
fn attributed_physical_housing_trims_with_annular_cap_and_independent_volume_fields() {
    let source = housing();
    assert_eq!((source.vertices.len(), source.faces.len()), (34, 37));
    assert_eq!(
        source
            .faces
            .values()
            .filter(|f| f.quad_diagonal.is_some())
            .count(),
        31
    );
    let p = plan(&source, &operation(&source, params())).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert!(p.literal_positions);
    assert_eq!(
        (out.vertices.len(), out.edges.len(), out.faces.len()),
        (51, 146, 95)
    );
    assert_eq!(triangulate(&out).unwrap().mesh.triangles.len(), 102);
    assert_eq!(p.output_roles["caps"].len(), 34);
    assert_eq!(p.output_roles["faces"], p.output_roles["negative"]);
    assert!(p.output_roles["positive"].is_empty());
    assert!((volume(&out) - 5647. / 768.).abs() < 2e-6);
    assert!(
        incidence(&out)
            .values()
            .all(|n| n.len() == 2 && n[0] == (n[1].1, n[1].0))
    );
    assert_eq!(
        out.vertices.len() as i64 - out.edges.len() as i64 + out.faces.len() as i64,
        0,
        "one through-port remains"
    );
    exact_preserved_records(&source, &out);
    field_oracle(&source, &p);
    // Bottom facets are wholly uncut and retain their original IDs/quad policy.
    for (&id, f) in &source.faces {
        if f.vertices.iter().all(|v| source.vertices[v][2] == 0.) {
            assert!(out.faces.contains_key(&id));
        }
    }
    let op = operation(&source, params());
    assert_eq!(
        op,
        serde_json::from_str::<Operation>(&serde_json::to_string(&op).unwrap()).unwrap()
    );
    let mut raised = source.clone();
    for p in raised.vertices.values_mut() {
        if p[2] == 2. {
            p[2] = 2.5;
        }
    }
    let mut controls = params();
    controls.plane.origin[2] = 1.25;
    let p = plan(&raised, &operation(&raised, controls)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert!((volume(&out) - 7063. / 768.).abs() < 2e-6);
    exact_preserved_records(&raised, &out);
    field_oracle(&raised, &p);
}
#[test]
fn keep_positive_and_uncapped_negative_use_the_same_frozen_physical_surface() {
    let source = housing();
    let mut p = params();
    p.keep = KeepSide::Positive;
    let planned = plan(&source, &operation(&source, p)).unwrap();
    let out = evaluate_reference(&planned).unwrap();
    assert!((volume(&out) - (14.75 - 5647. / 768.)).abs() < 2e-6);
    exact_preserved_records(&source, &out);
    let mut p = params();
    p.cap = false;
    let planned = plan(&source, &operation(&source, p)).unwrap();
    let out = evaluate_reference(&planned).unwrap();
    assert!(planned.output_roles["caps"].is_empty());
    assert!(incidence(&out).values().any(|n| n.len() == 1));
    exact_preserved_records(&source, &out);
    validate(&out).unwrap();
}
fn append_coupon(source: &PolyMesh) -> PolyMesh {
    evaluate_reference(
        &plan(
            source,
            &Operation::IndexedSurface {
                params: Box::new(indexed_surface::Params {
                    positions: vec![
                        [6., -0.25, 0.],
                        [7., -0.25, 0.],
                        [7., 0.25, 0.],
                        [6., 0.25, 0.],
                        [6., -0.25, 0.25],
                        [7., -0.25, 0.25],
                        [7., 0.25, 0.25],
                        [6., 0.25, 0.25],
                    ],
                    faces: vec![
                        vec![3, 2, 1, 0],
                        vec![4, 5, 6, 7],
                        vec![0, 1, 5, 4],
                        vec![1, 2, 6, 5],
                        vec![2, 3, 7, 6],
                        vec![3, 0, 4, 7],
                    ],
                    face_groups: BTreeMap::new(),
                    vertex_groups: BTreeMap::new(),
                    coordinate_bound: 8.,
                    max_rounding_error: 0.,
                    material: 4,
                }),
            },
        )
        .unwrap(),
    )
    .unwrap()
}
#[test]
fn unrelated_component_and_source_signed_zero_policies_keep_identity_and_fields() {
    let mut base = housing();
    for p in base.vertices.values_mut() {
        if p[2] == 0. {
            p[2] = -0.;
        }
    }
    for f in base.faces.values_mut() {
        f.corner_uvs[0][0] = -0.;
    }
    for e in base.edges.values_mut() {
        e.vertices.reverse(); // Stored endpoint order is authored metadata.
        e.seam = true;
        e.crease = -0.;
    }
    let mut source = append_coupon(&base);
    // The indexed append runs ordinary affine recipes. Establish the signed-zero
    // input on the actual source passed to the trim, after assembly.
    for (&id, xyz) in &base.vertices {
        if xyz[2].to_bits() == (-0f32).to_bits() {
            source.vertices.get_mut(&id).unwrap()[2] = -0.;
        }
    }
    for (&id, edge) in &mut source.edges {
        if !base.edges.contains_key(&id) {
            edge.vertices.reverse();
            edge.seam = true;
            edge.crease = -0.;
        }
    }
    let faces = base.faces.keys().copied().collect();
    let p = plan(
        &source,
        &Operation::PlaneTrim {
            faces,
            params: Box::new(params()),
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    exact_preserved_records(&source, &out);
    let reversed = source
        .edges
        .iter()
        .filter(|(_, edge)| edge.vertices[0] > edge.vertices[1])
        .map(|(&id, _)| id)
        .filter(|id| out.edges.contains_key(id))
        .collect::<Vec<_>>();
    assert!(!reversed.is_empty());
    for id in reversed {
        assert_eq!(out.edges[&id].vertices, source.edges[&id].vertices);
    }
    for (&child, parents) in &p.provenance {
        if source.faces.contains_key(&child) || parents.len() != 1 {
            continue;
        }
        let parent = &source.faces[&parents[0]];
        let face = &out.faces[&child];
        for (corner, vertex) in face.vertices.iter().enumerate() {
            if let Some(original) = parent.vertices.iter().position(|v| v == vertex) {
                assert_eq!(
                    face.corner_uvs[corner].map(f32::to_bits),
                    parent.corner_uvs[original].map(f32::to_bits)
                );
            }
        }
    }
    let mut inherited_segments = 0;
    for (&id, edge) in &out.edges {
        if source.edges.contains_key(&id) {
            continue;
        }
        let [a, b] = edge.vertices.map(|v| out.vertices[&v]);
        if let Some(old) = base.edges.values().find(|old| {
            let [x, y] = old.vertices.map(|v| base.vertices[&v]);
            x[0] == y[0]
                && x[1] == y[1]
                && a[0] == x[0]
                && b[0] == x[0]
                && a[1] == x[1]
                && b[1] == x[1]
        }) {
            assert_eq!(edge.seam, old.seam);
            assert_eq!(edge.crease.to_bits(), old.crease.to_bits());
            inherited_segments += 1;
        }
    }
    assert_eq!(inherited_segments, 17);
    assert_eq!(p.output_roles["untouched"].len(), 6);
    for id in &p.output_roles["untouched"] {
        assert_eq!(out.faces[id], source.faces[id]);
        assert!(out.faces[id].quad_diagonal.is_none());
    }
    assert!((volume(&out) - (5647. / 768. + 0.125)).abs() < 2e-6);
    for (&id, q) in &base.vertices {
        if q[2] == 0. {
            assert_eq!(out.vertices[&id][2].to_bits(), (-0f32).to_bits());
        }
    }
}
#[test]
fn exact_error_norm_rejects_nondyadic_zero_budget_near_tangent_and_sub_ulp_limits() {
    let source = housing();
    let mut p = params();
    p.max_rounding_error = 0.;
    assert!(
        rejected(&source, operation(&source, p))
            .to_string()
            .contains("authored L-infinity")
    );
    let mut p = params();
    p.plane = Plane {
        origin: [0., 0., 4f64.next_down()],
        normal: [1., 0., 1.],
    };
    p.max_rounding_error = 1.;
    rejected(&source, operation(&source, p));
    let cube = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap();
    let delta = 2f64.powi(-30);
    let p = Params {
        plane: Plane {
            origin: [0., 0., 0.25 + delta],
            normal: [0., 0., 1.],
        },
        keep: KeepSide::Negative,
        cap: true,
        material: 9,
        max_rounding_error: delta,
    };
    let out = evaluate_reference(&plan(&cube, &operation(&cube, p.clone())).unwrap()).unwrap();
    assert!((volume(&out) - 5.).abs() < 1e-12);
    let mut smaller = p;
    smaller.max_rounding_error = delta.next_down();
    assert!(
        rejected(&cube, operation(&cube, smaller))
            .to_string()
            .contains("authored L-infinity")
    );
}
fn child_chart_matches_one_frozen_parent_triangle(source: &PolyMesh, planned: &OperationPlan) {
    let caps = planned.output_roles["caps"]
        .iter()
        .copied()
        .collect::<BTreeSet<_>>();
    for (&id, face) in &planned.topology.faces {
        if caps.contains(&id) || source.faces.contains_key(&id) {
            continue;
        }
        let parent = &source.faces[&planned.provenance[&id][0]];
        assert_eq!(face.material, parent.material);
        assert_eq!(face.shading, parent.shading);

        let matches = face_triangles(source, parent)
            .unwrap()
            .into_iter()
            .any(|triangle| {
                let points = triangle.map(|i| source.vertices[&parent.vertices[i]].map(f64::from));
                let a = std::array::from_fn::<_, 3, _>(|k| points[1][k] - points[0][k]);
                let b = std::array::from_fn::<_, 3, _>(|k| points[2][k] - points[0][k]);
                let normal = [
                    a[1] * b[2] - a[2] * b[1],
                    a[2] * b[0] - a[0] * b[2],
                    a[0] * b[1] - a[1] * b[0],
                ];
                let drop = (0..3)
                    .max_by(|&i, &j| normal[i].abs().total_cmp(&normal[j].abs()))
                    .unwrap();
                let axes = match drop {
                    0 => [1, 2],
                    1 => [2, 0],
                    _ => [0, 1],
                };
                let area = |p: [f64; 3], q: [f64; 3], r: [f64; 3]| {
                    (q[axes[0]] - p[axes[0]]) * (r[axes[1]] - p[axes[1]])
                        - (q[axes[1]] - p[axes[1]]) * (r[axes[0]] - p[axes[0]])
                };
                let denominator = area(points[0], points[1], points[2]);
                face.vertices.iter().enumerate().all(|(corner, v)| {
                    let point = planned.topology.vertices[v].map(f64::from);
                    let weights = [
                        area(point, points[1], points[2]) / denominator,
                        area(points[0], point, points[2]) / denominator,
                        area(points[0], points[1], point) / denominator,
                    ];
                    if weights.iter().any(|w| *w < -1e-5 || *w > 1. + 1e-5) {
                        return false;
                    }
                    let residual = (0..3)
                        .map(|k| (point[k] - points[0][k]) * normal[k])
                        .sum::<f64>()
                        .abs();
                    let length = normal.iter().map(|x| x * x).sum::<f64>().sqrt();
                    if residual > length * 2e-7 {
                        return false;
                    }
                    for k in 0..2 {
                        let expected = (0..3)
                            .map(|i| weights[i] * f64::from(parent.corner_uvs[triangle[i]][k]))
                            .sum::<f64>();
                        if (f64::from(face.corner_uvs[corner][k]) - expected).abs() > 1e-5 {
                            return false;
                        }
                    }
                    if let Some(values) = source
                        .game_attributes
                        .colors
                        .get(&planned.provenance[&id][0])
                    {
                        for k in 0..4 {
                            let expected = (0..3)
                                .map(|i| weights[i] * f64::from(values[triangle[i]][k]))
                                .sum::<f64>();
                            if (f64::from(planned.topology.game_attributes.colors[&id][corner][k])
                                - expected)
                                .abs()
                                > 1e-5
                            {
                                return false;
                            }
                        }
                    }
                    true
                })
            });
        assert!(
            matches,
            "child{id:?} does not retain a frozen parent triangle chart"
        );
    }
}
#[test]
fn warped_declared_diagonals_and_undeclared_nonaffine_charts_follow_original_triangles() {
    for diagonal in [
        None,
        Some(QuadDiagonal::ZeroTwo),
        Some(QuadDiagonal::OneThree),
    ] {
        let mut source = evaluate_reference(
            &plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
            )
            .unwrap(),
        )
        .unwrap();
        if diagonal.is_some() {
            let v = *source
                .vertices
                .iter()
                .find(|(_, p)| **p == [1., 1., 1.])
                .unwrap()
                .0;
            source.vertices.get_mut(&v).unwrap()[2] = 1.25;
        }
        for (&id, face) in &mut source.faces {
            face.quad_diagonal = diagonal;
            face.corner_uvs = [[0., 0.], [1., 0.], [0.75, 0.6], [0., 1.]].to_vec();
            face.material = 3;
            face.shading = FaceShading::Smooth;
            source.game_attributes.colors.insert(
                id,
                face.vertices
                    .iter()
                    .map(|v| {
                        let p = source.vertices[v];
                        [(p[0] + 1.) / 2., (p[1] + 1.) / 2., (p[2] + 1.) / 3., 1.]
                    })
                    .collect(),
            );
        }
        validate(&source).unwrap();
        let p = Params {
            plane: Plane {
                origin: [0., 0., 0.25],
                normal: [0., 0., 1.],
            },
            keep: KeepSide::Negative,
            cap: true,
            material: 9,
            max_rounding_error: 1e-7,
        };
        let planned = plan(&source, &operation(&source, p)).unwrap();
        assert!((volume(&planned.topology) - 5.).abs() < 2e-6);
        exact_preserved_records(&source, &planned.topology);
        child_chart_matches_one_frozen_parent_triangle(&source, &planned);
    }
}
#[test]
fn trim_rejects_incomplete_open_ngon_contact_and_resource_domains_atomically() {
    let source = housing();
    let mut faces = source.faces.keys().copied().collect::<Vec<_>>();
    faces.pop();
    rejected(
        &source,
        Operation::PlaneTrim {
            faces,
            params: Box::new(params()),
        },
    );
    let mut open = source.clone();
    let face = *open.faces.keys().next().unwrap();
    open.faces.remove(&face);
    open.game_attributes.uv1.remove(&face);
    open.game_attributes.colors.remove(&face);
    // Its original edge pairs all remain on neighboring grid cells/walls.
    validate(&open).unwrap();
    rejected(&open, operation(&open, params()));
    let mut p = params();
    p.plane.origin[2] = 0.;
    p.plane.normal = [0., 0., 1.];
    assert!(
        rejected(&source, operation(&source, p))
            .to_string()
            .contains("transverse")
    );
    let mut p = params();
    p.plane.origin[2] = 3.;
    p.plane.normal = [0., 0., 1.];
    assert!(
        rejected(&source, operation(&source, p))
            .to_string()
            .contains("transversely split")
    );
    for max in [-1., f64::NAN, f64::INFINITY] {
        let mut p = params();
        p.max_rounding_error = max;
        rejected(&source, operation(&source, p));
    }
    for normal in [[0.; 3], [f64::INFINITY, 0., 1.], [f64::NAN, 0., 1.]] {
        let mut p = params();
        p.plane.normal = normal;
        rejected(&source, operation(&source, p));
    }
    // An unrelated open triangle is admissible; closure is required only for
    // the selected components, while whole-source topology remains manifold.
    let sheet = evaluate_reference(
        &plan(
            &source,
            &Operation::IndexedSurface {
                params: Box::new(indexed_surface::Params {
                    positions: vec![[6., 0., 0.], [7., 0., 0.], [7., 1., 0.]],
                    faces: vec![vec![0, 1, 2]],
                    face_groups: BTreeMap::new(),
                    vertex_groups: BTreeMap::new(),
                    coordinate_bound: 8.,
                    max_rounding_error: 0.,
                    material: 4,
                }),
            },
        )
        .unwrap(),
    )
    .unwrap();
    let planned = plan(
        &sheet,
        &Operation::PlaneTrim {
            faces: source.faces.keys().copied().collect(),
            params: Box::new(params()),
        },
    )
    .unwrap();
    assert_eq!(planned.output_roles["untouched"].len(), 1);
    exact_preserved_records(&sheet, &planned.topology);
    // An unrelated interior sheet is initially valid but the new section cap
    // would contact it. The full result validator must still reject atomically.
    let contact = evaluate_reference(
        &plan(
            &source,
            &Operation::IndexedSurface {
                params: Box::new(indexed_surface::Params {
                    positions: vec![
                        [-1.25, -0.125, 0.8359375],
                        [-0.75, -0.125, 0.8984375],
                        [-1., 0.125, 0.8828125],
                    ],
                    faces: vec![vec![0, 1, 2]],
                    face_groups: BTreeMap::new(),
                    vertex_groups: BTreeMap::new(),
                    coordinate_bound: 4.,
                    max_rounding_error: 0.,
                    material: 4,
                }),
            },
        )
        .unwrap(),
    )
    .unwrap();
    let error = rejected(
        &contact,
        Operation::PlaneTrim {
            faces: source.faces.keys().copied().collect(),
            params: Box::new(params()),
        },
    );
    assert!(
        error.to_string().contains("contact") || error.to_string().contains("intersection"),
        "{error}"
    );
    let ngon = evaluate_reference(
        &plan(
            &source,
            &Operation::IndexedSurface {
                params: Box::new(indexed_surface::Params {
                    positions: vec![
                        [6., 0., 0.],
                        [7., 0., 0.],
                        [7.5, 0.5, 0.],
                        [7., 1., 0.],
                        [6., 1., 0.],
                    ],
                    faces: vec![vec![0, 1, 2, 3, 4]],
                    face_groups: BTreeMap::new(),
                    vertex_groups: BTreeMap::new(),
                    coordinate_bound: 8.,
                    max_rounding_error: 0.,
                    material: 4,
                }),
            },
        )
        .unwrap(),
    )
    .unwrap();
    let kept = evaluate_reference(
        &plan(
            &ngon,
            &Operation::PlaneTrim {
                faces: source.faces.keys().copied().collect(),
                params: Box::new(params()),
            },
        )
        .unwrap(),
    )
    .unwrap();
    let (&id, face) = ngon
        .faces
        .iter()
        .find(|(_, face)| face.vertices.len() == 5)
        .unwrap();
    assert_eq!(kept.faces.get(&id), Some(face));
    assert!(
        rejected(
            &ngon,
            Operation::PlaneTrim {
                faces: ngon.faces.keys().copied().collect(),
                params: Box::new(params())
            }
        )
        .to_string()
        .contains("v1 source requires simple triangles or quads")
    );
    let mut exhausted = source.clone();
    exhausted.next_id = u64::MAX;
    rejected(&exhausted, operation(&exhausted, params()));
    let mut oversized = source.clone();
    while oversized.faces.len() <= 4096 {
        oversized.faces.insert(
            FaceId(oversized.next_id),
            source.faces.values().next().unwrap().clone(),
        );
        oversized.next_id += 1;
    }
    assert!(
        rejected(&oversized, operation(&oversized, params()))
            .to_string()
            .contains("source exceeds")
    );
}

#[test]
fn named_edge_ancestry_is_identity_anchored_cap_free_and_work_bounded() {
    let source = housing();
    let controls = params();
    let planned = plan(&source, &operation(&source, controls.clone())).unwrap();
    let requested = source.edges.keys().copied().collect::<BTreeSet<_>>();
    let ancestry = plane_trim::edge_descendants(
        &planned,
        &planned.topology,
        &source.faces.keys().copied().collect::<Vec<_>>(),
        &controls,
        &requested,
    )
    .unwrap();
    let mut retained = 0;
    let mut cut = 0;
    let mut removed = 0;
    for (&id, edge) in &source.edges {
        let points = edge.vertices.map(|v| source.vertices[&v]);
        let descendants = &ancestry[&id];
        if points.iter().all(|p| p[2] == 0.) {
            assert_eq!(*descendants, [id]);
            retained += 1;
        } else if points.iter().all(|p| p[2] == 2.) {
            assert!(descendants.is_empty());
            removed += 1;
        } else {
            assert_eq!(descendants.len(), 1);
            let child = &planned.topology.edges[&descendants[0]];
            let fixed = edge
                .vertices
                .into_iter()
                .find(|v| source.vertices[v][2] == 0.)
                .unwrap();
            assert!(child.vertices.contains(&fixed));
            assert!(
                child
                    .vertices
                    .iter()
                    .any(|v| v.0 >= source.next_id && !source.vertices.contains_key(v))
            );
            cut += 1;
        }
    }
    assert_eq!((retained, cut, removed), (27, 17, 27));
    let survivor = *source
        .edges
        .iter()
        .find(|(_, edge)| edge.vertices.iter().all(|v| source.vertices[v][2] == 0.))
        .unwrap()
        .0;
    let endpoint = source.edges[&survivor].vertices[0];
    let mut malformed = planned.clone();
    malformed.source.vertices.remove(&endpoint);
    assert!(
        plane_trim::edge_descendants(
            &malformed,
            &planned.topology,
            &source.faces.keys().copied().collect::<Vec<_>>(),
            &controls,
            &BTreeSet::from([survivor])
        )
        .unwrap_err()
        .to_string()
        .contains("missing position")
    );
    malformed = planned.clone();
    malformed.source.vertices.get_mut(&endpoint).unwrap()[0] = f32::NAN;
    assert!(
        plane_trim::edge_descendants(
            &malformed,
            &planned.topology,
            &source.faces.keys().copied().collect::<Vec<_>>(),
            &controls,
            &BTreeSet::from([survivor])
        )
        .unwrap_err()
        .to_string()
        .contains("nonfinite position")
    );
    let too_many = (0..50000).map(EdgeId).collect();
    assert!(
        plane_trim::edge_descendants(
            &planned,
            &planned.topology,
            &source.faces.keys().copied().collect::<Vec<_>>(),
            &controls,
            &too_many
        )
        .unwrap_err()
        .to_string()
        .contains("4m pair budget")
    );

    let protected = append_coupon(&source);
    let faces = source.faces.keys().copied().collect::<Vec<_>>();
    let planned = plan(
        &protected,
        &Operation::PlaneTrim {
            faces: faces.clone(),
            params: Box::new(controls.clone()),
        },
    )
    .unwrap();
    let id = *protected
        .edges
        .iter()
        .find(|(_, edge)| edge.vertices.iter().all(|v| protected.vertices[v][0] >= 6.))
        .unwrap()
        .0;
    let requested = BTreeSet::from([id]);
    let actual = &planned.topology;
    assert_eq!(
        plane_trim::edge_descendants(&planned, actual, &faces, &controls, &requested).unwrap()[&id],
        [id]
    );
    // Even a geometrically valid coordinate-identical rekey is not a legal
    // ancestry remap of an untouched component's protected edge identity.
    let mut rekeyed = actual.clone();
    let edge = rekeyed.edges.remove(&id).unwrap();
    let fresh = EdgeId(rekeyed.next_id);
    rekeyed.next_id += 1;
    rekeyed.edges.insert(fresh, edge);
    validate(&rekeyed).unwrap();
    assert!(
        plane_trim::edge_descendants(&planned, &rekeyed, &faces, &controls, &requested).is_err()
    );
}
