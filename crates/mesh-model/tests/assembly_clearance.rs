use mesh_model::{assembly::*, assembly_clearance::*, *};
use std::collections::BTreeMap;
fn cube(size: f32) -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [size; 3] }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn output(a: PolyMesh, b: PolyMesh, translation: [f32; 3]) -> Output {
    Output {
        parts: BTreeMap::from([
            (
                "a".into(),
                ResolvedPart {
                    mesh: a,
                    pivot: [0.; 3],
                    sockets: BTreeMap::new(),
                },
            ),
            (
                "b".into(),
                ResolvedPart {
                    mesh: b,
                    pivot: [0.; 3],
                    sockets: BTreeMap::new(),
                },
            ),
        ]),
        instances: vec![
            ResolvedInstance {
                name: "first".into(),
                part: "a".into(),
                frame: Frame::default(),
            },
            ResolvedInstance {
                name: "second".into(),
                part: "b".into(),
                frame: Frame {
                    translation,
                    ..Default::default()
                },
            },
        ],
    }
}
fn params(minimum_clearance: f64) -> Params {
    Params {
        pairs: vec![Pair {
            first: "first".into(),
            second: "second".into(),
            minimum_clearance,
        }],
    }
}
#[test]
fn separated_gap_and_authored_threshold_are_preserved() {
    let o = output(cube(2.), cube(2.), [2.25, 0., 0.]);
    let r = inspect(&o, &params(0.2)).unwrap();
    assert_eq!(r.pairs[0].classification, Classification::Separated);
    assert_eq!(r.pairs[0].minimum_surface_distance, 0.25);
    assert!(r.all_clear);
    assert_eq!(
        inspect(&o, &params(0.3)).unwrap().pairs[0].clearance_pass,
        Some(false)
    );
    assert_eq!(
        inspect(&o, &params(0.25)).unwrap().pairs[0].clearance_pass,
        None
    );
    let threshold = 0.25 + 1e-9;
    assert_eq!(
        inspect(&o, &params(threshold)).unwrap().pairs[0].minimum_clearance,
        threshold
    );
}
#[test]
fn crossing_coplanar_contact_and_coincident_same_part_instances() {
    for translation in [[0.5, 0.25, 0.125], [2., 0., 0.], [0., 0., 0.]] {
        let mut o = output(cube(2.), cube(2.), translation);
        o.instances[1].part = "a".into();
        let r = inspect(&o, &params(0.)).unwrap();
        assert_eq!(r.pairs[0].classification, Classification::SurfaceContact);
        assert_eq!(r.pairs[0].clearance_pass, Some(false));
        assert_eq!(r.pairs[0].minimum_surface_distance, 0.);
        assert!(r.pairs[0].contact_kind.is_some());
        assert_eq!(
            r.pairs[0].witnesses,
            inspect(&o, &params(0.)).unwrap().pairs[0].witnesses
        );
    }
}
#[test]
fn full_containment_both_directions_and_rotation() {
    let mut o = output(cube(4.), cube(1.), [0.1, 0.2, 0.3]);
    o.instances[1].frame.rotation = [[0., -1., 0.], [1., 0., 0.], [0., 0., 1.]];
    let r = inspect(&o, &params(0.1)).unwrap();
    assert_eq!(r.pairs[0].classification, Classification::Containment);
    assert_eq!(r.pairs[0].second_inside_first, Some(true));
    assert_eq!(r.pairs[0].first_inside_second, Some(false));
    let mut p = params(0.1);
    p.pairs[0].first = "second".into();
    p.pairs[0].second = "first".into();
    assert_eq!(
        inspect(&o, &p).unwrap().pairs[0].first_inside_second,
        Some(true)
    );
    o.instances[1].frame.translation = [4., 0., 0.];
    assert!(inspect(&o, &params(0.1)).unwrap().all_clear);
}
#[test]
fn invalid_pairs_and_resource_bounds() {
    let o = output(cube(2.), cube(2.), [3., 0., 0.]);
    let mut p = params(0.1);
    p.pairs[0].first = "missing".into();
    assert!(inspect(&o, &p).is_err());
    let mut p = params(0.1);
    p.pairs.push(Pair {
        first: "second".into(),
        second: "first".into(),
        minimum_clearance: 0.,
    });
    assert!(inspect(&o, &p).is_err());
    let mut p = params(0.);
    p.pairs[0].second = "first".into();
    assert!(inspect(&o, &p).is_err());
    assert!(inspect(&o, &params(f64::NAN)).is_err());
    assert!(inspect(&o, &Params { pairs: vec![] }).is_err());
    let mut p = params(0.);
    p.pairs = (0..=MAX_PAIRS)
        .map(|_| Pair {
            first: "first".into(),
            second: "second".into(),
            minimum_clearance: 0.,
        })
        .collect();
    assert!(inspect(&o, &p).is_err());
    let mut o = o;
    let part = o.parts.get_mut("a").unwrap();
    let face = part.mesh.faces.values().next().unwrap().clone();
    for n in 0..MAX_TRIANGLES_PER_PART {
        part.mesh
            .faces
            .insert(FaceId(100000 + n as u64), face.clone());
    }
    assert!(inspect(&o, &params(0.)).is_err());
}
#[test]
fn open_containment_is_partial_but_disjoint_bounds_are_decisive() {
    let mut o = output(cube(4.), cube(1.), [0.; 3]);
    // Remove one outer face, rebuild with resolve so the open part is still valid.
    let source = cube(4.);
    let faces = source.faces.keys().skip(1).copied().collect();
    let shell = resolve(
        &source,
        &Spec {
            parts: vec![Part {
                name: "open".into(),
                faces,
                pivot: [0.; 3],
                sockets: BTreeMap::new(),
            }],
            instances: vec![Instance {
                name: "open".into(),
                part: "open".into(),
                placement: Placement::Frame {
                    frame: Frame::default(),
                },
            }],
        },
    )
    .unwrap();
    o.parts.get_mut("a").unwrap().mesh = shell.parts["open"].mesh.clone();
    let r = inspect(&o, &params(0.)).unwrap();
    assert_eq!(r.pairs[0].classification, Classification::Indeterminate);
    assert_eq!(r.pairs[0].clearance_pass, None);
    o.instances[1].frame.translation = [5., 0., 0.];
    assert!(inspect(&o, &params(0.1)).unwrap().all_clear);
}
#[test]
fn placement_arithmetic_keeps_sub_f32_world_offsets() {
    let mut o = output(cube(2.), cube(2.), [4., 0., 0.]);
    // f32 export would erase both local geometry and this difference at 2^30.
    o.instances[0].frame.translation = [1073741824., 0., 0.];
    o.instances[1].frame.translation = [1073741824., 0., 0.];
    // Local coordinates retain the offset independently from the frame translation.
    for p in o.parts.get_mut("b").unwrap().mesh.vertices.values_mut() {
        p[0] += 2.25;
    }
    let r = inspect(&o, &params(0.2)).unwrap();
    assert_eq!(r.pairs[0].minimum_surface_distance, 0.25);
    assert!(r.all_clear);
}
#[test]
fn hollow_solid_cavity_is_free_space_and_wall_volume_contains() {
    let hollow = evaluate_reference(
        &plan(
            &cube(6.),
            &Operation::Boolean {
                kind: BooleanKind::Difference,
                operand: Box::new(cube(4.)),
            },
        )
        .unwrap(),
    )
    .unwrap();
    let mut o = output(hollow, cube(1.), [0.; 3]);
    let r = inspect(&o, &params(0.1)).unwrap();
    assert_eq!(r.pairs[0].classification, Classification::Separated);
    assert_eq!(r.pairs[0].second_inside_first, Some(false));
    assert!((r.pairs[0].minimum_surface_distance - 1.5).abs() < 1e-12);
    assert!(r.all_clear);
    // A smaller cube entirely in the solid material between outer and cavity walls.
    o.parts.get_mut("b").unwrap().mesh = cube(0.25);
    o.instances[1].frame.translation = [2.5, 0., 0.];
    assert_eq!(
        inspect(&o, &params(0.)).unwrap().pairs[0].classification,
        Classification::Containment
    );
}
#[test]
fn aggregate_triangle_pair_budget_rejects_before_pairwork() {
    let sphere = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Sphere {
                radius: 1.,
                segments: 16,
                rings: 16,
            }),
        )
        .unwrap(),
    )
    .unwrap();
    let mut o = output(sphere.clone(), sphere, [3., 0., 0.]);
    o.instances = (0..10)
        .map(|i| ResolvedInstance {
            name: format!("item_{i}"),
            part: "a".into(),
            frame: Frame {
                translation: [i as f32 * 3., 0., 0.],
                ..Default::default()
            },
        })
        .collect();
    let pairs = (0..10)
        .flat_map(|i| {
            ((i + 1)..10).map(move |j| Pair {
                first: format!("item_{i}"),
                second: format!("item_{j}"),
                minimum_clearance: 0.1,
            })
        })
        .collect();
    assert!(
        matches!(inspect(&o,&Params{pairs}),Err(ModelError::Unsupported(s)) if s.contains("total triangle pair/preparation"))
    );
}
#[test]
fn non_axis_aligned_rotation_reports_diagonal_gap() {
    let mut o = output(cube(2.), cube(2.), [4., 0., 0.]);
    let angle = 0.4f32;
    let (s, c) = angle.sin_cos();
    o.instances[1].frame.rotation = [[c, -s, 0.], [s, c, 0.], [0., 0., 1.]];
    let r = inspect(&o, &params(1.)).unwrap();
    assert_eq!(r.pairs[0].classification, Classification::Separated);
    assert!((r.pairs[0].minimum_surface_distance - (3. - c as f64 - s as f64)).abs() < 1e-10);
    assert!(r.all_clear);
}

#[test]
fn nondegenerate_world_shell_contact_is_rejected_before_clearance() {
    // Keep the shells intact: Boolean BSP fragments would introduce tiny
    // outer-face strips which collapse before the intended self-contact check.
    let mut hollow = cube(6.);
    let inner = cube(5.5);
    let shift = hollow.next_id;
    for (id, point) in inner.vertices {
        hollow.vertices.insert(VertexId(id.0 + shift), point);
    }
    for (id, mut face) in inner.faces {
        for vertex in &mut face.vertices {
            vertex.0 += shift;
        }
        face.vertices.reverse();
        face.corner_uvs.reverse();
        hollow.faces.insert(FaceId(id.0 + shift), face);
    }
    for (id, mut edge) in inner.edges {
        for vertex in &mut edge.vertices {
            vertex.0 += shift;
        }
        hollow.edges.insert(EdgeId(id.0 + shift), edge);
    }
    hollow.next_id += inner.next_id;
    validate(&hollow).unwrap();
    let mut o = output(hollow, cube(2.), [0.; 3]);
    o.instances[0].frame.translation = [(1u64 << 54) as f32, 0., 0.];
    // Outer +3 and cavity +2.75 both round to world +4, although every
    // triangle retains nonzero area. The disjoint second part must not turn
    // this invalid represented placement into a passing clearance report.
    assert!(
        matches!(inspect(&o,&params(0.1)),Err(ModelError::Unsupported(s)) if s.contains("placed surface self-contact"))
    );
}

#[test]
fn ill_conditioned_finite_vertex_projection_cannot_false_pass() {
    let triangle = |text: &str| {
        obj::import_obj(
            text,
            &obj::ImportOptions {
                coordinate_bound: 1e8,
                ..Default::default()
            },
            1,
        )
        .unwrap()
        .mesh
    };
    let a = triangle("v 0 0 0\nv 100000000 0 0\nv 100000000 1 0\nf 1 2 3\n");
    let b = triangle("v 50000000 0.25 1\nv 50000004 0.25 1\nv 50000000 0.3125 1\nf 1 2 3\n");
    validate(&a).unwrap();
    validate(&b).unwrap();
    let o = output(a, b, [0.; 3]);
    // The complete second triangle projects strictly inside the first triangle
    // in XY. Parallel planes z=0 and z=1 therefore have exact surface gap 1.
    let report = inspect(&o, &params(1.005)).unwrap();
    assert_eq!(report.pairs[0].minimum_surface_distance, 1.);
    assert_eq!(report.pairs[0].clearance_pass, Some(false));
}

#[test]
fn maximum_finite_threshold_keeps_finite_comparison_guard() {
    let o = output(cube(2.), cube(2.), [4., 0., 0.]);
    let r = inspect(&o, &params(f64::MAX)).unwrap();
    assert_eq!(r.pairs[0].minimum_clearance, f64::MAX);
    assert!(r.pairs[0].comparison_guard.is_finite());
    assert_eq!(r.pairs[0].clearance_pass, Some(false));
    assert!(serde_json::to_string(&r).is_ok());
}
