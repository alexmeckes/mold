use super::*;
fn sample() -> PreciseContentV1 {
    let mesh = mesh_model::evaluate_reference(
        &mesh_model::plan(
            &PolyMesh::default(),
            &Operation::Primitive(mesh_model::Primitive::Plane { size: [2., 2.] }),
        )
        .unwrap(),
    )
    .unwrap();
    let mut mesh = PreciseMeshV1::from(&mesh);
    let id = *mesh.faces.keys().next().unwrap();
    let n = mesh.faces[&id].vertices.len();
    mesh.game_attributes.uv1.insert(id, vec![[0., 1.]; n]);
    mesh.game_attributes
        .colors
        .insert(id, vec![[0., 0.25, 0.5, 1.]; n]);
    PreciseContentV1 {
        mesh,
        selections: BTreeMap::from([(
            "selected".into(),
            Selection {
                entities: vec![EntityRef::Vertex(VertexId(1)), EntityRef::Face(id)],
            },
        )]),
        outputs: BTreeMap::from([("panel".into(), Selection::faces([id]))]),
        feature_stack: None,
    }
}
// Frozen original same_content logic. Do not route this oracle through the new
// helper or its production fallback.
fn oracle(a: &PreciseContentV1, b: &PreciseContentV1) -> bool {
    if a.mesh.next_id == b.mesh.next_id {
        return exact(a, b);
    }
    let mut a = a.clone();
    a.mesh.next_id = b.mesh.next_id;
    exact(&a, b)
}
fn check(a: &PreciseContentV1, b: &PreciseContentV1) {
    assert_eq!(same_content(a, b), oracle(a, b));
    assert_eq!(same_content(b, a), oracle(b, a));
}
#[test]
fn precise_content_equality_finite_payload_fields_match_original_serializer() {
    let a = sample();
    let f = *a.mesh.faces.keys().next().unwrap();
    let v = *a.mesh.vertices.keys().next().unwrap();
    let e = *a.mesh.edges.keys().next().unwrap();
    check(&a, &a);
    let mut b = a.clone();
    b.mesh.next_id = u64::MAX;
    check(&a, &b);
    assert!(same_content(&a, &b));
    for mode in 0..18 {
        let mut b = a.clone();
        b.mesh.next_id += 17;
        match mode {
            0 => b.mesh.vertices.get_mut(&v).unwrap()[2] = -0.,
            1 => b.mesh.faces.get_mut(&f).unwrap().corner_uvs[0][0] = -0.,
            2 => b.mesh.edges.get_mut(&e).unwrap().crease = -0.,
            3 => b.mesh.game_attributes.uv1.get_mut(&f).unwrap()[0][0] = -0.,
            4 => b.mesh.game_attributes.colors.get_mut(&f).unwrap()[0][0] = -0.,
            5 => b.mesh.faces.get_mut(&f).unwrap().shading = mesh_model::FaceShading::Smooth,
            6 => {
                b.mesh.faces.get_mut(&f).unwrap().quad_diagonal =
                    Some(mesh_model::QuadDiagonal::ZeroTwo)
            }
            7 => b.mesh.faces.get_mut(&f).unwrap().material = u32::MAX,
            8 => b.mesh.faces.get_mut(&f).unwrap().hole_names = vec!["port".into()],
            9 => b.mesh.faces.get_mut(&f).unwrap().hole_starts = vec![3],
            10 => b.mesh.edges.get_mut(&e).unwrap().vertices.reverse(),
            11 => b.mesh.edges.get_mut(&e).unwrap().seam = true,
            12 => {
                b.mesh.game_attributes.colors.remove(&f);
            }
            13 => {
                b.mesh.game_attributes.uv1.insert(f, vec![]);
            }
            14 => b.selections.get_mut("selected").unwrap().entities.reverse(),
            15 => {
                b.selections.get_mut("selected").unwrap().entities[0] = EntityRef::Edge(EdgeId(1))
            }
            16 => {
                let row = b.outputs.remove("panel").unwrap();
                b.outputs.insert("renamed".into(), row);
            }
            17 => {
                b.mesh
                    .vertices
                    .insert(VertexId(u64::MAX - 1), [f64::MAX, f64::from_bits(1), -0.]);
            }
            _ => unreachable!(),
        }
        check(&a, &b);
        assert!(!same_content(&a, &b), "{mode}");
    }
    let mut b = a.clone();
    b.mesh.vertices.remove(&v);
    check(&a, &b);
    for x in [
        f64::from_bits(1),
        f64::MIN_POSITIVE,
        f64::MAX,
        -f64::MAX,
        1.,
        f64::from_bits(1f64.to_bits() + 1),
    ] {
        let mut b = a.clone();
        b.mesh.vertices.get_mut(&v).unwrap()[0] = x;
        check(&a, &b);
        check(&b, &b);
    }
    let mut high = a.clone();
    high.mesh.vertices = BTreeMap::from([(VertexId(u64::MAX - 3), [0., -0., 1.])]);
    high.mesh.faces.clear();
    high.mesh.edges.clear();
    high.mesh.game_attributes = Default::default();
    high.mesh.next_id = u64::MAX;
    check(&high, &high);
    let mut b = high.clone();
    let row = b.mesh.vertices.remove(&VertexId(u64::MAX - 3)).unwrap();
    b.mesh.vertices.insert(VertexId(u64::MAX - 2), row);
    check(&high, &b);
    assert!(!same_content(&high, &b));
}
#[test]
fn precise_content_equality_nonfinite_null_semantics_keep_original_fallback() {
    let a = sample();
    let f = *a.mesh.faces.keys().next().unwrap();
    let v = *a.mesh.vertices.keys().next().unwrap();
    let e = *a.mesh.edges.keys().next().unwrap();
    for mode in 0..5 {
        let mut a = a.clone();
        let mut b = a.clone();
        b.mesh.next_id += 9;
        match mode {
            0 => {
                a.mesh.vertices.get_mut(&v).unwrap()[0] = f64::NAN;
                b.mesh.vertices.get_mut(&v).unwrap()[0] = f64::INFINITY;
            }
            1 => {
                a.mesh.faces.get_mut(&f).unwrap().corner_uvs[0][0] = f32::NAN;
                b.mesh.faces.get_mut(&f).unwrap().corner_uvs[0][0] = f32::NEG_INFINITY;
            }
            2 => {
                a.mesh.edges.get_mut(&e).unwrap().crease = f32::NAN;
                b.mesh.edges.get_mut(&e).unwrap().crease = f32::INFINITY;
            }
            3 => {
                a.mesh.game_attributes.uv1.get_mut(&f).unwrap()[0][0] = f32::NAN;
                b.mesh.game_attributes.uv1.get_mut(&f).unwrap()[0][0] = f32::INFINITY;
            }
            4 => {
                a.mesh.game_attributes.colors.get_mut(&f).unwrap()[0][0] = f32::NAN;
                b.mesh.game_attributes.colors.get_mut(&f).unwrap()[0][0] = f32::INFINITY;
            }
            _ => unreachable!(),
        }
        assert!(precise::finite_bits_equal_ignoring_allocator(&a.mesh, &b.mesh).is_none());
        check(&a, &b);
        assert!(same_content(&a, &b));
        check(&a, &sample());
    }
}
#[test]
fn precise_content_equality_feature_stack_keeps_original_exact_serializer() {
    let a = sample();
    let mut b = a.clone();
    b.feature_stack = Some(crate::precise_features::Stack {
        source: crate::precise_features::Snapshot {
            mesh: a.mesh.clone(),
            selections: a.selections.clone(),
            outputs: a.outputs.clone(),
        },
        features: vec![],
        frozen_weight_domains: BTreeMap::new(),
    });
    check(&a, &b);
    assert!(!same_content(&a, &b));
    let a = b.clone();
    b.mesh.next_id += 17;
    check(&a, &b);
    assert!(same_content(&a, &b));
    b.feature_stack.as_mut().unwrap().source.mesh.next_id += 1;
    check(&a, &b);
    assert!(!same_content(&a, &b));
    let mut b = a.clone();
    b.feature_stack
        .as_mut()
        .unwrap()
        .frozen_weight_domains
        .insert("pins".into(), vec![VertexId(u64::MAX - 1), VertexId(1)]);
    check(&a, &b);
    let a = b.clone();
    b.feature_stack
        .as_mut()
        .unwrap()
        .frozen_weight_domains
        .get_mut("pins")
        .unwrap()
        .reverse();
    check(&a, &b);
    assert!(!same_content(&a, &b));
}
#[test]
fn precise_content_equality_full_native_writes_and_replay_remain_exact() {
    struct Reference;
    impl PreciseExecutor for Reference {
        fn backend_name(&self) -> &str {
            "explicit-reference"
        }
        fn execute_precise(
            &mut self,
            p: &PreciseOperationPlanV1,
        ) -> std::result::Result<PreciseMeshV1, String> {
            precise::execute_reference(p).map_err(|e| e.to_string())
        }
    }
    let mesh = mesh_model::evaluate_reference(
        &mesh_model::plan(
            &PolyMesh::default(),
            &Operation::Primitive(mesh_model::Primitive::Plane { size: [2., 2.] }),
        )
        .unwrap(),
    )
    .unwrap();
    let ordinary = Document::new(mesh).unwrap();
    let mut d = PreciseDocumentV1::from_legacy(ordinary.content()).unwrap();
    let command = Command::SetSelection {
        name: "selected".into(),
        selection: Selection::faces(d.content().mesh.faces.keys().copied()),
    };
    d.apply("select".into(), vec![command.clone()], &mut Reference)
        .unwrap();
    let bytes = d.to_json().unwrap();
    let mut b = d.content().clone();
    b.mesh.next_id = u64::MAX;
    check(d.content(), &b);
    assert_eq!(d.to_json().unwrap(), bytes);
    let mut loaded = PreciseDocumentV1::from_json(&bytes).unwrap();
    assert_eq!(loaded.to_json().unwrap(), bytes);
    assert!(
        loaded
            .apply("select".into(), vec![command], &mut Reference)
            .unwrap()
            .replayed
    );
    loaded.undo().unwrap();
    loaded.redo().unwrap();
    check(loaded.content(), d.content());
    assert!(same_content(loaded.content(), d.content()));
    let current = loaded.to_json().unwrap();
    assert_eq!(
        PreciseDocumentV1::from_json(&current)
            .unwrap()
            .to_json()
            .unwrap(),
        current
    );
}
