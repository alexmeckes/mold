//! CPU document publication and recovery for precise reconstruction.
use mesh_document::{
    precise::{PreciseDocumentV1, PreciseExecutor},
    *,
};
use mesh_model::{
    precise::{self, PreciseMeshV1},
    *,
};
use std::collections::BTreeMap;

struct Reference;
impl PreciseExecutor for Reference {
    fn backend_name(&self) -> &str {
        "test-reference"
    }
    fn execute_precise(
        &mut self,
        p: &precise::PreciseOperationPlanV1,
    ) -> std::result::Result<PreciseMeshV1, String> {
        precise::execute_reference(p).map_err(|e| e.to_string())
    }
}
fn fixture() -> (Content, Vec<FaceId>, VertexId) {
    let mut obj = String::new();
    for y in 0..5 {
        for x in 0..5 {
            obj.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for y in 0..4 {
        for x in 0..4 {
            let a = y * 5 + x + 1;
            obj.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 6, a + 5));
        }
    }
    let mut mesh = obj::import_obj(&obj, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for (&id, f) in &mut mesh.faces {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        f.material = 17;
        f.shading = FaceShading::Smooth;
        f.corner_uvs = vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
        mesh.game_attributes.uv1.insert(id, f.corner_uvs.clone());
        mesh.game_attributes
            .colors
            .insert(id, vec![[0.2, 0.4, 0.8, 1.]; 4]);
    }
    let pin = *mesh
        .vertices
        .iter()
        .find(|(_, p)| **p == [1., 1., 0.])
        .unwrap()
        .0;
    mesh.vertices.get_mut(&pin).unwrap()[2] = -0.;
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let selections = BTreeMap::from([
        ("patch".into(), Selection::faces(faces.clone())),
        ("sample".into(), Selection::faces([faces[10]])),
        (
            "pins".into(),
            Selection {
                entities: vec![EntityRef::Vertex(pin)],
            },
        ),
    ]);
    (
        Content {
            mesh,
            selections,
            outputs: BTreeMap::new(),
            components: BTreeMap::new(),
            program: None,
            game_assets: Default::default(),
            scene_graph: Default::default(),
        },
        faces,
        pin,
    )
}
fn named() -> program::Target {
    program::Target {
        source: program::Source::Named {
            name: "patch".into(),
        },
        entity_kind: EntityKind::Face,
        min_count: 16,
        max_count: 16,
    }
}
fn operation(z: f64) -> SelectionOperation {
    serde_json::from_value(serde_json::json!({
        "kind":"subdivision_surface_fit", "pins":"pins", "params": {
            "constraints": {
                "positions":[{"sample":{"face":"sample","corner":0,"triangle":0,"barycentric":[0.,0.,1.]},"target":[2.5,2.5,z]}],
                "frames":[{"sample":{"face":"sample","corner":0,"triangle":0,"barycentric":[0.,0.,1.]},"normal":[0.,0.,1.],"tangent":[1.,0.,0.],"center":null}],
                "views":[], "max_angle_radians":0.1,
                "solver":{"regularization":0.01,"iterations":256,"tolerance":0.0001,"max_displacement":0.2,"max_error":0.02}
            }, "bending_weight":0.001
        }
    })).unwrap()
}
fn command(op: SelectionOperation) -> Command {
    Command::ApplyToTarget {
        target: named(),
        operation: op,
        output_prefix: Some("fit".into()),
    }
}
#[test]
fn precise_fit_inspection_preview_replay_native_continuation_and_atomic_rejection() {
    let (content, _faces, pin) = fixture();
    let mut doc = PreciseDocumentV1::from_legacy(&content).unwrap();
    let before = doc.content().clone();
    let checkpoint = doc.to_json().unwrap();
    let positions: Vec<program_constrained_form::Position<String, f64, f32>> =
        serde_json::from_value(serde_json::json!([{
            "sample":{"face":"sample","corner":0,"triangle":0,"barycentric":[0.,0.,1.]},
            "target":[2.5,2.5,0.01000000000001]
        }]))
        .unwrap();
    let influence = doc
        .inspect_influence(&named(), &Some("pins".into()), &positions)
        .unwrap();
    assert_eq!(influence.selected_faces.len(), 16);
    assert!(!influence.samples[0].fully_fixed);
    assert_eq!(influence.samples[0].actual_position, [2.5, 2.5, 0.]);
    let op = operation(0.01000000000001);
    let report = doc.inspect_surface_fit(&named(), &op).unwrap();
    assert!(report.fit.solver.converged);
    assert!(report.fit.position_max_error <= 0.02);
    assert!(report.fit.normal_max_angle_radians <= 0.1);
    assert_eq!(doc.to_json().unwrap(), checkpoint);
    let commands = vec![command(op.clone())];
    let prepared = doc
        .prepare("fit".into(), commands.clone(), &mut Reference)
        .unwrap();
    assert_eq!(doc.content(), &before);
    assert_eq!(doc.revision(), 0);
    let preview = prepared.preview().clone();
    assert!(
        preview
            .mesh
            .vertices
            .values()
            .any(|p| p.iter().any(|&x| x != f64::from(x as f32)))
    );
    doc.commit(prepared).unwrap();
    assert_eq!(doc.content(), &preview);
    assert!(
        doc.apply("fit".into(), commands, &mut Reference)
            .unwrap()
            .replayed
    );
    assert_eq!(doc.content().mesh.faces, before.mesh.faces);
    assert_eq!(doc.content().mesh.edges, before.mesh.edges);
    assert_eq!(
        doc.content().mesh.game_attributes,
        before.mesh.game_attributes
    );
    assert_eq!(
        doc.content().mesh.vertices[&pin].map(f64::to_bits),
        before.mesh.vertices[&pin].map(f64::to_bits)
    );
    let mut native = PreciseDocumentV1::from_json(&doc.to_json().unwrap()).unwrap();
    assert_eq!(native.content(), &preview);
    native.undo().unwrap();
    assert_eq!(native.content(), &before);
    native.redo().unwrap();
    assert_eq!(native.content(), &preview);
    native
        .apply(
            "continue".into(),
            vec![command(operation(0.01200000000001))],
            &mut Reference,
        )
        .unwrap();
    assert_eq!(
        native.content().mesh.game_attributes,
        before.mesh.game_attributes
    );
    let checkpoint = native.to_json().unwrap();
    assert!(
        native
            .apply(
                "impossible".into(),
                vec![command(operation(100.))],
                &mut Reference
            )
            .is_err()
    );
    assert_eq!(native.to_json().unwrap(), checkpoint);
    assert_eq!(
        PreciseDocumentV1::from_json(&checkpoint).unwrap().content(),
        native.content()
    );
}

#[test]
fn precise_set_targets_enforce_each_count_kind_and_structural_budget_without_mutation() {
    let (content, faces, _) = fixture();
    let doc = PreciseDocumentV1::from_legacy(&content).unwrap();
    let checkpoint = doc.to_json().unwrap();
    let sample = program::Target {
        source: program::Source::Named {
            name: "sample".into(),
        },
        entity_kind: EntityKind::Face,
        min_count: 1,
        max_count: 1,
    };
    let compose = |source, count| program::Target {
        source,
        entity_kind: EntityKind::Face,
        min_count: count,
        max_count: count,
    };
    let union = compose(
        program::Source::Union {
            targets: vec![named(), sample.clone()],
        },
        16,
    );
    assert_eq!(
        doc.resolve(&union).unwrap(),
        Selection::faces(faces.clone())
    );
    let intersection = compose(
        program::Source::Intersection {
            targets: vec![union.clone(), sample.clone()],
        },
        1,
    );
    assert_eq!(
        doc.resolve(&intersection).unwrap(),
        Selection::faces([faces[10]])
    );
    let difference = compose(
        program::Source::Difference {
            target: Box::new(union.clone()),
            exclude: Box::new(intersection.clone()),
        },
        15,
    );
    assert_eq!(
        doc.resolve(&difference).unwrap(),
        Selection::faces(faces.iter().copied().filter(|f| *f != faces[10]))
    );
    assert_eq!(doc.to_json().unwrap(), checkpoint);
    let mut incorrect_result = union.clone();
    incorrect_result.min_count = 15;
    incorrect_result.max_count = 15;
    let mut incorrect_nested_count = sample.clone();
    incorrect_nested_count.min_count = 2;
    incorrect_nested_count.max_count = 2;
    // The outer result would still contain all faces; the nested exact count is
    // independently mandatory before applying the union.
    let nested = compose(
        program::Source::Union {
            targets: vec![named(), incorrect_nested_count],
        },
        16,
    );
    let mut wrong_kind = sample.clone();
    wrong_kind.entity_kind = EntityKind::Vertex;
    let mixed = compose(
        program::Source::Union {
            targets: vec![named(), wrong_kind],
        },
        16,
    );
    let mut deep = sample.clone();
    for _ in 0..17 {
        deep = compose(
            program::Source::Union {
                targets: vec![deep, sample.clone()],
            },
            1,
        );
    }
    let branch = compose(
        program::Source::Union {
            targets: vec![sample.clone(); 32],
        },
        1,
    );
    let over_nodes = compose(
        program::Source::Union {
            targets: vec![branch; 8],
        },
        1,
    );
    for invalid in [
        incorrect_result,
        nested,
        mixed,
        deep,
        over_nodes,
        compose(program::Source::Union { targets: vec![] }, 1),
        compose(
            program::Source::Intersection {
                targets: vec![sample.clone()],
            },
            1,
        ),
        compose(
            program::Source::Union {
                targets: vec![sample; 33],
            },
            1,
        ),
    ] {
        assert!(doc.resolve(&invalid).is_err());
        assert_eq!(doc.to_json().unwrap(), checkpoint);
    }
}
