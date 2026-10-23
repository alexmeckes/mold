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
        include_str!("../../../docs/examples/fit-edge-chain.jsonl")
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
    assert!(d.mesh().vertices.values().any(|p| p[1] == -1.2));
    assert_eq!(d.resolve_selection("$fit.vertices.pins").unwrap().len(), 2);
    assert!(
        d.apply_commands("build", commands, &mut Reference)
            .unwrap()
            .replayed
    );
    d.apply_commands(
        "change",
        vec![Command::SetParameters {
            values: [("y".into(), -1.4)].into(),
        }],
        &mut Reference,
    )
    .unwrap();
    assert!(d.mesh().vertices.values().any(|p| p[1] == -1.4));
    let mut loaded = Document::from_json(&d.to_json().unwrap()).unwrap();
    assert_eq!(d.content(), loaded.content());
    assert!(loaded.capabilities().contains(&"fit_edge_chain_v1".into()));
    let before = loaded.content().clone();
    assert!(
        loaded
            .apply_commands(
                "bad",
                vec![Command::SetParameters {
                    values: [("y".into(), 10.)].into()
                }],
                &mut Reference
            )
            .is_err()
    );
    assert_eq!(&before, loaded.content());
    loaded.apply_commands("selection", vec![Command::BakeProgram {}, Command::ApplyToSelection { name:"$fit.edges.chain".into(), operation:serde_json::from_value(json!({"kind":"fit_edge_chain","points":[[-1,-1,0],[0,-1.3,0],[1,-1,0]],"landmarks":[{"source":[-1,-1,0],"point_index":0,"pinned":true},{"source":[1,-1,0],"point_index":2,"pinned":true}],"strength":1})).unwrap(), output_prefix:Some("again".into())}], &mut Reference).unwrap();
    assert_eq!(
        loaded
            .resolve_selection("$again.edges.chain")
            .unwrap()
            .len(),
        2
    );
}
#[test]
fn scalar_program_explicit_region_and_bad_auxiliary_target() {
    let mut value = serde_json::to_value(program()).unwrap();
    let diagonal = json!({"name":"diagonal","action":{"kind":"edit","target":{"source":{"kind":"output","step":"grid","role":"faces"},"entity_kind":"face","min_count":4,"max_count":4},"operation":{"kind":"set_quad_diagonal","diagonal":"zero_two"}}});
    value["steps"].as_array_mut().unwrap().insert(2, diagonal);
    value["steps"][3]["action"]["operation"]["deformation"] = json!({"vertices":{"source":{"kind":"query","query":{"kind":"vertex_bounds","min":[-1,-1,0],"max":[1,0,0]}},"entity_kind":"vertex","min_count":6,"max_count":6},"iterations":256,"tolerance":0.0001});
    let p: Program = serde_json::from_value(value.clone()).unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "region",
        vec![Command::DefineProgram { program: p }],
        &mut Reference,
    )
    .unwrap();
    assert_eq!(
        d.resolve_selection("$fit.vertices.region").unwrap().len(),
        6
    );
    let before = d.content().clone();
    value["steps"][3]["action"]["operation"]["deformation"]["vertices"]["source"] =
        json!({"kind":"output","step":"missing","role":"vertices.moved"});
    let bad: Program = serde_json::from_value(value).unwrap();
    assert!(
        d.apply_commands(
            "bad-region",
            vec![Command::DefineProgram { program: bad }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(&before, d.content());
}
