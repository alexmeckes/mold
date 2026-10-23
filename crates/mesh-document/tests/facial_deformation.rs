use mesh_document::{program::Program, *};
use mesh_model::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn fixture() -> Value {
    include_str!("../../../docs/examples/facial-modeling.jsonl")
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .find(|v| v["command"] == "apply")
        .unwrap()["commands"][0]["program"]
        .clone()
}
fn define(v: Value) -> Command {
    Command::DefineProgram {
        program: serde_json::from_value(v).unwrap(),
    }
}
fn query(min: [f32; 3], max: [f32; 3], count: usize) -> Value {
    json!({"source":{"kind":"query","query":{"kind":"vertex_bounds","min":min,"max":max}},"entity_kind":"vertex","min_count":count,"max_count":count})
}
fn exercise(program: Value, param: &str, value: f64) -> Document {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let commands = vec![define(program)];
    let prepared = d
        .prepare_commands("make", commands.clone(), &mut Reference)
        .unwrap();
    assert!(d.mesh().vertices.is_empty());
    d.commit(prepared).unwrap();
    assert!(
        d.apply_commands("make", commands, &mut Reference)
            .unwrap()
            .replayed
    );
    let before = d.content().clone();
    let mut loaded = Document::from_json(&d.to_json().unwrap()).unwrap();
    let update = vec![Command::SetParameters {
        values: BTreeMap::from([(param.into(), value)]),
    }];
    d.apply_commands("update", update.clone(), &mut Reference)
        .unwrap();
    loaded
        .apply_commands("update", update, &mut Reference)
        .unwrap();
    assert_eq!(d.content(), loaded.content());
    let current = d.content().clone();
    d.undo().unwrap();
    assert_eq!(d.content(), &before);
    d.redo().unwrap();
    assert_eq!(d.content(), &current);
    let revision = d.revision();
    assert!(
        d.apply_commands(
            "bad",
            vec![Command::SetParameters {
                values: BTreeMap::from([(param.into(), 100.)])
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.revision(), revision);
    assert_eq!(d.content(), &current);
    d
}
#[test]
fn density_semantic_program_replay_preview_native_regeneration_and_atomicity() {
    let d = exercise(fixture(), "length", 0.65);
    assert!(d.mesh().faces.len() > 2);
    assert!(!d.content().outputs["density.faces"].entities.is_empty());
    let mut bad = fixture();
    bad["steps"][2]["action"]["operation"]["params"]["groups"][0]["target"]["source"] =
        json!({"kind":"output","step":"density","role":"vertices.inserted"});
    assert!(
        serde_json::from_value::<Program>(bad)
            .unwrap()
            .validate()
            .is_err()
    );
}
#[test]
fn density_overlapping_named_groups_reject_without_publication() {
    let mut p = fixture();
    let group = p["steps"][2]["action"]["operation"]["params"]["groups"][0].clone();
    p["steps"][2]["action"]["operation"]["params"]["groups"]
        .as_array_mut()
        .unwrap()
        .push(group);
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let before = d.content().clone();
    let revision = d.revision();
    assert!(
        d.apply_commands("overlap", vec![define(p)], &mut Reference)
            .is_err()
    );
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
}
#[test]
fn volume_handles_components_and_scalars_resolve_again_after_native_reopen() {
    let all = query([-1.; 3], [1.; 3], 8);
    let p = json!({"version":1,"parameters":{"shift":{"value":0.1,"min":0.,"max":0.5}},"steps":[{"name":"box","action":{"kind":"box","size":[2,2,2]}},{"name":"triangles","action":{"kind":"edit","target":{"source":{"kind":"output","step":"box","role":"faces"},"entity_kind":"face","min_count":6,"max_count":6},"operation":{"kind":"triangulate_faces"}}},{"name":"move","action":{"kind":"edit","target":all,"operation":{"kind":"volume_arap","handles":[{"target":all,"center":[0,0,0],"matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[{"parameter":"shift"},0,0]}],"params":{"iterations":16,"tolerance":0.0001,"volume_tolerance":0.00001,"components":[all]}}}}]});
    let d = exercise(p, "shift", 0.2);
    assert_eq!(d.mesh().vertices.len(), 8);
    for p in d.mesh().vertices.values() {
        assert!((p[0] - 0.2).abs() > 0.9999 && (p[0] - 0.2).abs() < 1.0001);
    }
    assert_eq!(
        d.content().outputs["move.vertices.handles"].entities.len(),
        8
    );
}
#[test]
fn discovery_covers_all_new_operations_with_strict_direct_schemas() {
    for name in [
        "surface_offset_band",
        "irregular_quad_fill",
        "remesh_density",
        "volume_arap",
    ] {
        let d = schema::describe_operation(name).unwrap();
        assert_eq!(
            d["contract"]["native_capability"],
            "facial_modeling_tools_v1"
        );
        assert!(d["schemas"]["selection_operation"].is_object());
        let mut ex = d["contract"]["example"].clone();
        let _: Operation = serde_json::from_value(ex.clone()).unwrap();
        ex["parameters"]["unknown"] = json!(1);
        assert!(serde_json::from_value::<Operation>(ex).is_err());
    }
}
