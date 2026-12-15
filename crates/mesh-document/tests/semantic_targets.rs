use mesh_document::{
    program::{Program, Target},
    *,
};
use mesh_model::*;
use serde_json::{Value, json};
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn target(source: Value, kind: &str, n: usize) -> Value {
    json!({"source":source,"entity_kind":kind,"min_count":n,"max_count":n})
}
fn top() -> Value {
    target(
        json!({"kind":"query","query":{"kind":"normal","direction":[0,0,1],"min_dot":0.999}}),
        "face",
        1,
    )
}
fn setup() -> Document {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply(
        "box",
        vec![Operation::Primitive(Primitive::Box { size: [2.; 3] })],
        &mut Reference,
    )
    .unwrap();
    d
}
#[test]
fn composed_reads_commands_and_programs_share_resolution() {
    let t:Target=serde_json::from_value(target(json!({"kind":"difference","target":target(json!({"kind":"adjacent_faces","target":top(),"hops":1}),"face",5),"exclude":top()}),"face",4)).unwrap();
    let mut d = setup();
    let intersection:Target=serde_json::from_value(target(json!({"kind":"intersection","targets":[top(),target(json!({"kind":"adjacent_faces","target":top(),"hops":1}),"face",5)]}),"face",1)).unwrap();
    assert_eq!(d.resolve_target(&intersection).unwrap().candidate_count, 1);
    let report = d.resolve_target(&t).unwrap();
    assert_eq!(report.candidate_count, 4);
    assert!(report.candidates.iter().all(|r| r.revision == d.revision()));
    d.apply_commands(
        "select",
        vec![Command::SelectTarget {
            name: "sides".into(),
            target: t.clone(),
        }],
        &mut Reference,
    )
    .unwrap();
    assert_eq!(
        d.resolve_selection("sides")
            .unwrap()
            .iter()
            .map(|r| r.entity)
            .collect::<Vec<_>>(),
        report
            .candidates
            .iter()
            .map(|r| r.entity)
            .collect::<Vec<_>>()
    );
    let program:Program=serde_json::from_value(json!({"version":1,"parameters":{"dummy":{"value":0.,"min":0.,"max":1.}},"steps":[{"name":"shade","action":{"kind":"edit","target":t,"operation":{"kind":"set_face_shading","shading":"smooth"}}}]})).unwrap();
    d.apply_commands(
        "program",
        vec![Command::DefineProgram { program }],
        &mut Reference,
    )
    .unwrap();
    assert_eq!(
        d.mesh()
            .faces
            .values()
            .filter(|f| f.shading == FaceShading::Smooth)
            .count(),
        4
    );
    d.apply_commands(
        "regenerate",
        vec![Command::SetParameters {
            values: std::collections::BTreeMap::from([("dummy".into(), 1.)]),
        }],
        &mut Reference,
    )
    .unwrap();
    let restored = Document::from_json(&d.to_json().unwrap()).unwrap();
    assert_eq!(restored.mesh(), d.mesh());
}
#[test]
fn boundary_projection_and_failures_are_atomic() {
    let mut d = setup();
    for (kind, n) in [("boundary_edges", 4), ("edges", 4), ("vertices", 4)] {
        let t = serde_json::from_value(target(
            json!({"kind":kind,"target":top()}),
            if kind == "vertices" { "vertex" } else { "edge" },
            n,
        ))
        .unwrap();
        assert_eq!(d.resolve_target(&t).unwrap().candidate_count, n);
    }
    let selected_top: Target = serde_json::from_value(top()).unwrap();
    let op = SelectionOperation::SetFaceShading {
        shading: FaceShading::Smooth,
    };
    let direct = d.resolve_target_operation(&selected_top, &op).unwrap();
    assert!(matches!(direct, Operation::SetFaceShading { .. }));
    d.apply_commands(
        "shade",
        vec![Command::ApplyToTarget {
            target: selected_top,
            operation: op,
            output_prefix: None,
        }],
        &mut Reference,
    )
    .unwrap();
    assert_eq!(
        d.mesh()
            .faces
            .values()
            .filter(|f| f.shading == FaceShading::Smooth)
            .count(),
        1
    );
    let ambiguous: Target = serde_json::from_value(target(
        json!({"kind":"adjacent_faces","target":top(),"hops":1}),
        "face",
        1,
    ))
    .unwrap();
    let before = d.to_json().unwrap();
    assert!(
        d.apply_commands(
            "ambiguous",
            vec![Command::SelectTarget {
                name: "bad".into(),
                target: ambiguous
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(before, d.to_json().unwrap());
    let mismatched=serde_json::from_value(target(json!({"kind":"union","targets":[top(),target(json!({"kind":"vertices","target":top()}),"vertex",4)]}),"face",1)).unwrap();
    assert!(d.resolve_target(&mismatched).is_err());
}

#[test]
fn composition_bounds_and_persistent_program_dependencies_reject() {
    let d = setup();
    let mut nested = top();
    for _ in 0..18 {
        nested = target(json!({"kind":"union","targets":[nested,top()]}), "face", 1);
    }
    assert!(
        d.resolve_target(&serde_json::from_value(nested).unwrap())
            .is_err()
    );
    for source in [
        json!({"kind":"named","name":"arbitrary"}),
        json!({"kind":"query","query":{"kind":"connected_faces","seeds":[1],"material_barrier":false}}),
    ] {
        let child = target(source, "face", 1);
        let program:Program=serde_json::from_value(json!({"version":1,"parameters":{},"steps":[{"name":"shade","action":{"kind":"edit","target":target(json!({"kind":"union","targets":[child,top()]}),"face",1),"operation":{"kind":"set_face_shading","shading":"smooth"}}}]})).unwrap();
        assert!(program.validate().is_err());
    }
}

#[test]
fn named_namespace_collisions_fail_even_when_entities_match() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "box",
        vec![Command::Operation {
            operation: Operation::Primitive(Primitive::Box { size: [2.; 3] }),
            output_prefix: Some("box".into()),
        }],
        &mut Reference,
    )
    .unwrap();
    let t: Target = serde_json::from_value(target(
        json!({"kind":"named","name":"box.faces"}),
        "face",
        6,
    ))
    .unwrap();
    let faces = d.resolve_target(&t).unwrap();
    d.apply_commands(
        "collision",
        vec![Command::SetSelection {
            name: "box.faces".into(),
            selection: Selection {
                entities: faces.candidates.into_iter().map(|r| r.entity).collect(),
            },
        }],
        &mut Reference,
    )
    .unwrap();
    assert!(
        d.resolve_target(&t)
            .unwrap_err()
            .to_string()
            .contains("ambiguous")
    );
}

#[test]
fn normal_semantic_queries_and_program_edits_accept_extreme_direction_scales() {
    let mut document = Document::new(PolyMesh::default()).unwrap();
    let program:Program=serde_json::from_value(json!({"version":1,"parameters":{"height":{"value":2.,"min":1.,"max":4.}},"steps":[
        {"name":"body","action":{"kind":"box","size":[2.,2.,{"parameter":"height"}]}},
        {"name":"top_finish","action":{"kind":"edit","target":{"source":{"kind":"query","query":{"kind":"normal","direction":[0.,0.,1e-300],"min_dot":0.999}},"entity_kind":"face","min_count":1,"max_count":1},"operation":{"kind":"set_material","material":7}}}
    ]})).unwrap();
    document
        .apply_commands(
            "scaled-normal-program",
            vec![Command::DefineProgram { program }],
            &mut Reference,
        )
        .unwrap();
    for height in [2., 3.] {
        if height == 3. {
            document
                .apply_commands(
                    "scaled-normal-edit",
                    vec![Command::SetParameters {
                        values: std::collections::BTreeMap::from([("height".into(), height)]),
                    }],
                    &mut Reference,
                )
                .unwrap();
        }
        let mut expected = None;
        for magnitude in [1., 1e-300, 1e-160, 1e300, f64::MAX] {
            let query: Target = serde_json::from_value(top()).unwrap();
            let mut query = serde_json::to_value(query).unwrap();
            query["source"]["query"]["direction"] = json!([0., 0., magnitude]);
            let query: Target = serde_json::from_value(query).unwrap();
            let resolved = document.resolve_target(&query).unwrap();
            assert_eq!(resolved.candidate_count, 1);
            assert!(
                matches!(resolved.candidates[0].entity,EntityRef::Face(face) if document.mesh().faces[&face].material==7)
            );
            match &expected {
                None => expected = Some(resolved.candidates),
                Some(expected) => assert_eq!(&resolved.candidates, expected),
            }
        }
    }
    let native = document.to_json().unwrap();
    assert_eq!(
        Document::from_json(&native).unwrap().to_json().unwrap(),
        native
    );
}
