use mesh_model::{
    cap_boundary_region::{NamedHole, Params},
    game::{Edit, GameOperation},
    *,
};
use std::collections::BTreeMap;
const FROZEN: &str = include_str!("fixtures/multiport-open-housing.mesh.json");
fn source() -> PolyMesh {
    assert_eq!(
        FROZEN
            .bytes()
            .fold(0xcbf29ce484222325u64, |hash, byte| (hash ^ u64::from(byte))
                .wrapping_mul(0x100000001b3)),
        0xf54cd4983d868c7e
    );
    serde_json::from_str(FROZEN).unwrap()
}
fn pair(mut p: [VertexId; 2]) -> [VertexId; 2] {
    p.sort();
    p
}
fn incidence(m: &PolyMesh) -> BTreeMap<[VertexId; 2], Vec<(VertexId, VertexId)>> {
    let mut result = BTreeMap::<_, Vec<_>>::new();
    for face in m.faces.values() {
        for (i, j) in face.boundary_corner_pairs().unwrap() {
            let (a, b) = (face.vertices[i], face.vertices[j]);
            result.entry(pair([a, b])).or_default().push((a, b));
        }
    }
    result
}
fn targets(m: &PolyMesh) -> (Vec<EdgeId>, Vec<NamedHole>) {
    let owners = incidence(m);
    let mut outer = vec![];
    let mut left = vec![];
    let mut right = vec![];
    for (&id, e) in &m.edges {
        if owners[&pair(e.vertices)].len() != 1 {
            continue;
        }
        let p = e.vertices.map(|v| m.vertices[&v]);
        if p.iter().any(|p| p[2] < 0.99) {
            continue;
        }
        if p.iter().all(|p| p[0] < 0. && p[0] > -2. && p[1].abs() < 1.) {
            left.push(id);
        } else if p.iter().all(|p| p[0] > 0. && p[0] < 2. && p[1].abs() < 1.) {
            right.push(id);
        } else {
            outer.push(id);
        }
    }
    (
        outer,
        vec![
            NamedHole {
                name: "left_port".into(),
                edges: left,
            },
            NamedHole {
                name: "right_port".into(),
                edges: right,
            },
        ],
    )
}
fn operation(outer: Vec<EdgeId>, holes: Vec<NamedHole>) -> Operation {
    Operation::CapBoundaryRegion {
        outer,
        holes,
        params: Box::new(Params { material: 7 }),
    }
}
fn op(m: &PolyMesh) -> Operation {
    let (outer, holes) = targets(m);
    operation(outer, holes)
}
fn frozen_fields(source: &PolyMesh, out: &PolyMesh) {
    assert_eq!(source.vertices.len(), out.vertices.len());
    assert_eq!(
        serde_json::to_vec(&source.vertices).unwrap(),
        serde_json::to_vec(&out.vertices).unwrap()
    );
    assert_eq!(
        serde_json::to_vec(&source.edges).unwrap(),
        serde_json::to_vec(&out.edges).unwrap()
    );
    assert_eq!(
        serde_json::to_vec(&source.game_attributes).unwrap(),
        serde_json::to_vec(&out.game_attributes).unwrap()
    );
    for (id, face) in &source.faces {
        assert_eq!(
            serde_json::to_vec(face).unwrap(),
            serde_json::to_vec(&out.faces[id]).unwrap()
        );
    }
}
fn volume(mesh: &PolyMesh) -> f64 {
    let mesh = triangulate(mesh).unwrap();
    mesh.mesh
        .triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| mesh.mesh.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
fn rejected(m: &PolyMesh, operation: Operation) -> ModelError {
    let before = serde_json::to_vec(m).unwrap();
    let error = plan(m, &operation).unwrap_err();
    assert_eq!(before, serde_json::to_vec(m).unwrap());
    error
}

#[test]
fn real_multiport_cap_closes_one_holed_polygon_where_independent_disks_reject() {
    let m = source();
    let before = serde_json::to_vec(&m).unwrap();
    assert_eq!(
        (m.vertices.len(), m.edges.len(), m.faces.len()),
        (48, 86, 37)
    );
    let error = rejected(
        &m,
        Operation::Game(GameOperation::Edit {
            faces: m.faces.keys().copied().collect(),
            edit: Edit::FillBoundaries { material: 3 },
        }),
    );
    let ModelError::Intersection { diagnostics, .. } = error else {
        panic!("expected legacy boundary disks to intersect: {error}");
    };
    assert!(diagnostics.iter().any(|d| matches!(
        d.kind,
        mesh_model::spatial::IntersectionKind::CoplanarContact
    )));
    let (outer, holes) = targets(&m);
    assert_eq!(outer.len(), 16);
    assert_eq!(
        holes.iter().map(|h| h.edges.len()).collect::<Vec<_>>(),
        [4, 4]
    );
    let plan = plan(&m, &operation(outer, holes)).unwrap();
    assert!(plan.literal_positions);
    assert_eq!(plan.output_roles["faces"], plan.output_roles["cap"]);
    let cap = plan.output_roles["cap"][0];
    let out = evaluate_reference(&plan).unwrap();
    frozen_fields(&m, &out);
    assert_eq!(
        (out.vertices.len(), out.edges.len(), out.faces.len()),
        (48, 86, 38)
    );
    assert_eq!(triangulate(&out).unwrap().mesh.triangles.len(), 100);
    assert!((volume(&out) - 6.).abs() < 1e-12);
    assert!(
        incidence(&out)
            .values()
            .all(|v| v.len() == 2 && v[0] == (v[1].1, v[1].0))
    );
    let f = &out.faces[&cap];
    assert_eq!(f.hole_names, ["left_port", "right_port"]);
    assert_eq!(f.hole_starts, [16, 20]);
    assert_eq!(f.vertices.len(), 24);
    assert_eq!(f.material, 7);
    assert_eq!(f.shading, FaceShading::Flat);
    assert!(f.quad_diagonal.is_none());
    assert!(!out.game_attributes.uv1.contains_key(&cap));
    assert!(!out.game_attributes.colors.contains_key(&cap));
    for (v, uv) in f.vertices.iter().zip(&f.corner_uvs) {
        let p = m.vertices[v];
        assert_eq!(*uv, [(p[0] + 2.) / 4., (p[1] + 1.) / 2.]);
    }
    assert_eq!(plan.vertex_roles["rims"], f.vertices);
    for (name, count) in [
        ("outer", 16),
        ("holes.left_port", 4),
        ("holes.right_port", 4),
        ("rims", 24),
    ] {
        assert_eq!(plan.vertex_roles[name].len(), count);
        assert_eq!(plan.edge_roles[name].len(), count);
    }
    for (i, range) in f.ring_ranges().unwrap().iter().enumerate() {
        let name = if i == 0 {
            "outer"
        } else if i == 1 {
            "holes.left_port"
        } else {
            "holes.right_port"
        };
        assert_eq!(&plan.vertex_roles[name], &f.vertices[range.clone()]);
        assert_eq!(
            f.vertices[range.start],
            *f.vertices[range.clone()].iter().min().unwrap()
        );
        for (j, &edge) in plan.edge_roles[name].iter().enumerate() {
            let current = f.vertices[range.start + j];
            let next = f.vertices[range.start + (j + 1) % range.len()];
            assert_eq!(pair([current, next]), pair(m.edges[&edge].vertices));
            assert_eq!(incidence(&m)[&pair([current, next])], [(next, current)]);
        }
    }
    assert_eq!(plan.provenance[&cap].len(), 24);
    assert_eq!(before, serde_json::to_vec(&m).unwrap());
    let encoded = serde_json::to_string(&op(&m)).unwrap();
    let roundtrip: Operation = serde_json::from_str(&encoded).unwrap();
    assert_eq!(op(&m), roundtrip);
}

#[test]
fn cap_preserves_fields_signed_zero_input_order_and_exact_tilt() {
    let mut m = source();
    for (i, p) in m.vertices.values_mut().enumerate() {
        if p[2] == 0. && i % 2 == 0 {
            p[2] = -0.;
        }
    }
    for (&id, f) in &mut m.faces {
        f.shading = FaceShading::Smooth;
        f.corner_uvs[0] = [-0., 0.25];
        m.game_attributes
            .uv1
            .insert(id, vec![[-0., 0.75]; f.vertices.len()]);
        m.game_attributes
            .colors
            .insert(id, vec![[0.25, 0.5, 0.75, 1.]; f.vertices.len()]);
    }
    for e in m.edges.values_mut() {
        e.seam = true;
        e.crease = 0.25;
    }
    let (mut outer, mut holes) = targets(&m);
    let a = plan(&m, &operation(outer.clone(), holes.clone())).unwrap();
    let out = evaluate_reference(&a).unwrap();
    frozen_fields(&m, &out);
    outer.reverse();
    for h in &mut holes {
        h.edges.reverse();
    }
    let b = plan(&m, &operation(outer.clone(), holes.clone())).unwrap();
    assert_eq!(
        serde_json::to_vec(&a.topology).unwrap(),
        serde_json::to_vec(&b.topology).unwrap()
    );
    holes.reverse();
    let reversed = plan(&m, &operation(outer, holes)).unwrap();
    assert_eq!(
        reversed.topology.faces[&reversed.output_roles["cap"][0]].hole_names,
        ["right_port", "left_port"]
    );
    // A dyadic shear gives a genuinely tilted exactly represented cap plane.
    let controls = op(&m);
    for p in m.vertices.values_mut() {
        p[2] += 0.5 * p[0] + 0.25 * p[1];
    }
    let tilted = evaluate_reference(&plan(&m, &controls).unwrap()).unwrap();
    frozen_fields(&m, &tilted);
    assert!((volume(&tilted) - 6.).abs() < 1e-12);
    // Opposite authored orientation flips the cap solely through incidence.
    let mut reversed_source = source();
    for face in reversed_source.faces.values_mut() {
        face.vertices.reverse();
        face.corner_uvs.reverse();
    }
    let reversed_out =
        evaluate_reference(&plan(&reversed_source, &op(&reversed_source)).unwrap()).unwrap();
    frozen_fields(&reversed_source, &reversed_out);
    assert!((volume(&reversed_out) + 6.).abs() < 1e-12);
    assert!(
        incidence(&reversed_out)
            .values()
            .all(|v| v.len() == 2 && v[0] == (v[1].1, v[1].0))
    );
}

#[test]
fn cap_rejects_wrong_ids_incidence_cycles_holes_budgets_and_one_ulp_nonplanarity_atomically() {
    let m = source();
    let (outer, holes) = targets(&m);
    let mut duplicate = outer.clone();
    duplicate[1] = duplicate[0];
    rejected(&m, operation(duplicate, holes.clone()));
    rejected(&m, operation(vec![outer[0], outer[1]], holes.clone()));
    rejected(&m, operation(vec![outer[0]; 65], holes.clone()));
    let mut missing = outer.clone();
    missing[0] = EdgeId(m.faces.keys().next().unwrap().0);
    assert!(
        rejected(&m, operation(missing, holes.clone()))
            .to_string()
            .contains("missing cap rim edge")
    );
    let owner = incidence(&m);
    let internal = *m
        .edges
        .iter()
        .find(|(_, e)| owner[&pair(e.vertices)].len() == 2)
        .unwrap()
        .0;
    let mut interior = outer.clone();
    interior[0] = internal;
    assert!(
        rejected(&m, operation(interior, holes.clone()))
            .to_string()
            .contains("exactly one incident")
    );
    let mut open = outer.clone();
    open.pop();
    rejected(&m, operation(open, holes.clone()));
    let disconnected = [holes[0].edges.clone(), holes[1].edges.clone()].concat();
    rejected(&m, operation(disconnected, vec![]));
    let mut duplicate_name = holes.clone();
    duplicate_name[1].name = duplicate_name[0].name.clone();
    rejected(&m, operation(outer.clone(), duplicate_name));
    let mut shared = holes.clone();
    shared[1].edges = shared[0].edges.clone();
    assert!(
        rejected(&m, operation(outer.clone(), shared))
            .to_string()
            .contains("vertex-disjoint")
    );
    let mut names = holes.clone();
    names[0].name = "invalid space".into();
    rejected(&m, operation(outer.clone(), names));
    rejected(&m, operation(outer.clone(), vec![holes[0].clone(); 9]));
    rejected(
        &m,
        operation(
            holes[0].edges.clone(),
            vec![NamedHole {
                name: "outside".into(),
                edges: outer.clone(),
            }],
        ),
    );
    let mut off_plane = m.clone();
    let vertex = m.edges[&outer[0]].vertices[0];
    off_plane.vertices.get_mut(&vertex).unwrap()[2] = 1f32.next_up();
    validate(&off_plane).unwrap();
    assert!(
        rejected(&off_plane, operation(outer.clone(), holes.clone()))
            .to_string()
            .contains("exact represented coplanarity")
    );
    let mut degenerate = m.clone();
    let [a, b] = m.edges[&outer[0]].vertices;
    degenerate.vertices.insert(a, degenerate.vertices[&b]);
    rejected(&degenerate, operation(outer.clone(), holes.clone()));
    let mut exhausted = m.clone();
    exhausted.next_id = u64::MAX;
    assert!(
        rejected(&exhausted, operation(outer.clone(), holes.clone()))
            .to_string()
            .contains("ID space exhausted")
    );
    let mut oversized = m.clone();
    while oversized.faces.len() <= 4096 {
        oversized.faces.insert(
            FaceId(oversized.next_id),
            m.faces.values().next().unwrap().clone(),
        );
        oversized.next_id += 1;
    }
    assert!(
        rejected(&oversized, operation(outer, holes))
            .to_string()
            .contains("source exceeds")
    );
}

#[test]
fn zero_hole_cap_keeps_other_open_rims_and_uses_existing_corners() {
    let m = source();
    let (_, holes) = targets(&m);
    let planned = plan(&m, &operation(holes[0].edges.clone(), vec![])).unwrap();
    let cap = planned.output_roles["cap"][0];
    let out = evaluate_reference(&planned).unwrap();
    frozen_fields(&m, &out);
    assert!(out.faces[&cap].hole_starts.is_empty());
    assert!(out.faces[&cap].hole_names.is_empty());
    assert_eq!(planned.vertex_roles["rims"].len(), 4);
    assert_eq!(planned.edge_roles["rims"].len(), 4);
    assert_eq!(
        incidence(&out).values().filter(|v| v.len() == 1).count(),
        20
    );
    validate(&out).unwrap();
}

fn obstacle(source: &PolyMesh, heights: [f32; 3]) -> PolyMesh {
    let positions = [[-0.25, -0.25], [0.25, -0.25], [0., 0.25]]
        .into_iter()
        .zip(heights)
        .map(|(p, z)| [f64::from(p[0]), f64::from(p[1]), f64::from(z)])
        .collect();
    evaluate_reference(
        &plan(
            source,
            &Operation::IndexedSurface {
                params: Box::new(indexed_surface::Params {
                    positions,
                    faces: vec![vec![0, 1, 2]],
                    face_groups: BTreeMap::new(),
                    vertex_groups: BTreeMap::new(),
                    coordinate_bound: 4.,
                    max_rounding_error: 0.,
                    material: 1,
                }),
            },
        )
        .unwrap(),
    )
    .unwrap()
}
#[test]
fn cap_keeps_full_contact_audit_at_exact_and_one_ulp_obstacles() {
    let base = source();
    let controls = op(&base);
    for heights in [
        [1.; 3],
        [1., 1f32.next_up(), 1f32.next_up()],
        [1f32.next_down(), 1f32.next_up(), 1f32.next_up()],
    ] {
        let m = obstacle(&base, heights);
        let e = rejected(&m, controls.clone());
        let ModelError::Intersection { diagnostics, .. } = e else {
            panic!("expected obstacle to intersect the cap: {e}");
        };
        let obstacle_id = m.faces.last_key_value().unwrap().0;
        assert!(!diagnostics.is_empty());
        assert!(
            diagnostics.iter().all(|d| d.faces.contains(obstacle_id)
                && d.faces.iter().any(|id| !m.faces.contains_key(id)))
        );
    }
    for z in [1f32.next_down(), 1f32.next_up()] {
        let m = obstacle(&base, [z; 3]);
        let out = evaluate_reference(&plan(&m, &controls).unwrap()).unwrap();
        frozen_fields(&m, &out);
        validate(&out).unwrap();
    }
}
