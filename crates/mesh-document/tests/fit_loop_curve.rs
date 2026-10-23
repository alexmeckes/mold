use mesh_document::{program::Program, *};
use mesh_model::*;
use serde_json::json;
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn program() -> Program {
    let v: serde_json::Value = serde_json::from_str(
        include_str!("../../../docs/examples/fit-loop-curve.jsonl")
            .lines()
            .nth(1)
            .unwrap(),
    )
    .unwrap();
    serde_json::from_value(v["commands"][0]["program"].clone()).unwrap()
}
#[test]
fn scalar_regeneration_replay_native_and_atomic_failure() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let commands = vec![Command::DefineProgram { program: program() }];
    d.apply_commands("build", commands.clone(), &mut Reference)
        .unwrap();
    assert!(d.mesh().vertices.values().any(|p| p[0] == 1.2));
    assert_eq!(d.resolve_selection("$fit.vertices.pins").unwrap().len(), 3);
    assert!(
        d.apply_commands("build", commands, &mut Reference)
            .unwrap()
            .replayed
    );
    d.apply_commands(
        "change",
        vec![Command::SetParameters {
            values: [("x".into(), 1.4)].into(),
        }],
        &mut Reference,
    )
    .unwrap();
    assert!(d.mesh().vertices.values().any(|p| p[0] == 1.4));
    let mut loaded = Document::from_json(&d.to_json().unwrap()).unwrap();
    assert_eq!(d.content(), loaded.content());
    assert!(loaded.capabilities().contains(&"fit_loop_curve_v1".into()));
    let before = loaded.content().clone();
    assert!(
        loaded
            .apply_commands(
                "bad",
                vec![Command::SetParameters {
                    values: [("x".into(), 10.)].into()
                }],
                &mut Reference
            )
            .is_err()
    );
    assert_eq!(&before, loaded.content());
    loaded.apply_commands("selection",vec![Command::BakeProgram {},Command::ApplyToSelection {name:"$fit.edges.loop".into(),operation:serde_json::from_value(json!({"kind":"fit_loop_curve","points":[[-1,-1,0],[1.4,-1,0],[1,1,0],[-1,1,0]],"landmarks":[{"source":[-1,-1,0],"point_index":0,"pinned":true},{"source":[1.4,-1,0],"point_index":1,"pinned":true},{"source":[1,1,0],"point_index":2,"pinned":true}],"strength":1})).unwrap(),output_prefix:Some("again".into())}],&mut Reference).unwrap();
    assert_eq!(
        loaded.resolve_selection("$again.edges.loop").unwrap().len(),
        4
    );
}

#[test]
fn scalar_underflow_and_overflow_are_atomic() {
    for value in [1e-100, 1e100] {
        let mut p = program();
        if let mesh_document::program::Action::Edit {
            operation: mesh_document::program::Edit::FitLoopCurve { strength, .. },
            ..
        } = &mut p.steps[1].action
        {
            *strength = mesh_document::program::Scalar::Literal(value);
        } else {
            panic!("fixture edit");
        }
        let mut d = Document::new(PolyMesh::default()).unwrap();
        let before = d.content().clone();
        let error = d
            .apply_commands(
                "invalid-scalar",
                vec![Command::DefineProgram { program: p }],
                &mut Reference,
            )
            .unwrap_err();
        assert!(error.to_string().contains("f32 range"), "{error}");
        assert_eq!(&before, d.content());
    }
}
