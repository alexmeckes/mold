//! Explicit-reference coverage for composable plant construction and recovery.
use mesh_document::{program::Program, *};
use mesh_model::{Operation, OperationPlan, PolyMesh, evaluate_reference};
use serde_json::{Value, json};
use std::collections::BTreeMap;
#[derive(Default)]
struct Reference {
    calls: usize,
}
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "composable-plants-test-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        self.calls += 1;
        evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn cases() -> Vec<(&'static str, Value, f64, f64)> {
    let contracts = schema::contracts();
    let parameter = json!({"parameter":"control"});
    let mut shaped = contracts["shaped_leaf"]["example"]["parameters"]["params"].clone();
    shaped["tip"] = json!("rounded");
    shaped["stations"][2]["left_width"] = json!(0.15);
    shaped["stations"][2]["right_width"] = json!(0.1);
    shaped["stations"][1]["left_width"] = parameter.clone();
    let mut grass = contracts["plant_rosette"]["example"]["parameters"]["params"].clone();
    for blade in grass["blades"].as_array_mut().unwrap() {
        blade["width"] = json!(0.04);
        blade["camber"] = json!(0.005);
        blade["height"] = json!(1.);
        blade["curl"] = json!(-0.03);
        blade["twist"] = json!(-0.15);
    }
    grass["blades"][0]["lean"] = parameter.clone();
    let mut graph = contracts["branch_graph"]["example"]["parameters"]["params"].clone();
    assert_eq!(graph["nodes"][0]["name"], "root");
    assert_eq!(graph["edges"][0]["name"], "trunk");
    graph["nodes"][0]["radius"] = parameter.clone();
    graph["edges"][0]["stations"][0]["radius"] = parameter;
    vec![
        ("shaped_leaf", shaped, 0.4, 0.5),
        ("plant_rosette", grass, 0.35, 0.4),
        ("branch_graph", graph, 0.35, 0.4),
    ]
}
fn inspect_roles(d: &Document, kind: &str) {
    match kind {
        "shaped_leaf" => {
            assert_eq!(d.resolve_faces("$plant.outline.0").unwrap().len(), 4);
            assert_eq!(d.resolve_faces("$plant.tip").unwrap().len(), 2);
        }
        "plant_rosette" => {
            assert!(!d.resolve_faces("$plant.faces").unwrap().is_empty());
        }
        "branch_graph" => {
            // The second fork lives in another authored plane; both semantic node names
            // and the shared connecting edge remain addressable after regeneration.
            for node in ["fork_a", "fork_b"] {
                assert_eq!(
                    d.resolve_selection(&format!("$plant.vertices.node.{node}.poles"))
                        .unwrap()
                        .len(),
                    2
                );
            }
            assert!(
                !d.resolve_faces("$plant.edge.stem.sides")
                    .unwrap()
                    .is_empty()
            );
            assert_eq!(
                d.resolve_selection("$plant.vertices.edge.stem.station_1")
                    .unwrap()
                    .len(),
                8
            );
            assert_eq!(
                d.resolve_selection("$plant.edges.node.root.collar")
                    .unwrap()
                    .len(),
                8
            );
        }
        _ => unreachable!(),
    }
}
#[test]
fn scalar_programs_preview_replay_regenerate_atomic_failure_and_recover() {
    for (kind, params, initial, changed) in cases() {
        let program:Program=serde_json::from_value(json!({"version":1,"parameters":{"control":{"value":initial,"min":0,"max":2}},"steps":[{"name":"plant","action":{"kind":kind,"params":params}}]})).unwrap();
        let frozen = serde_json::to_value(&program).unwrap()["steps"][0]["action"].clone();
        let mut d = Document::new(PolyMesh::default()).unwrap();
        let mut executor = Reference::default();
        let before = d.content().clone();
        let revision = d.revision();
        let commands = vec![Command::DefineProgram { program }];
        let preview = d
            .prepare_commands("define", commands.clone(), &mut executor)
            .unwrap_or_else(|e| panic!("{kind} preview: {e}"));
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), revision);
        assert!(!preview.preview().mesh.faces.is_empty());
        d.commit(preview).unwrap();
        let original = d.content().clone();
        inspect_roles(&d, kind);
        let calls = executor.calls;
        assert!(
            d.apply_commands("define", commands, &mut executor)
                .unwrap()
                .replayed
        );
        assert_eq!(executor.calls, calls);
        d.apply_commands(
            "change",
            vec![Command::SetParameters {
                values: BTreeMap::from([("control".into(), changed)]),
            }],
            &mut executor,
        )
        .unwrap_or_else(|e| panic!("{kind} regenerate: {e}"));
        let regenerated = d.content().clone();
        let revision = d.revision();
        assert_ne!(original.mesh, regenerated.mesh, "{kind}");
        inspect_roles(&d, kind);
        assert!(
            d.apply_commands(
                "invalid",
                vec![Command::SetParameters {
                    values: BTreeMap::from([("control".into(), 0.)])
                }],
                &mut executor
            )
            .is_err(),
            "{kind}"
        );
        assert_eq!(d.content(), &regenerated);
        assert_eq!(d.revision(), revision);
        d.undo().unwrap();
        assert_eq!(d.content(), &original);
        d.redo().unwrap();
        assert_eq!(d.content(), &regenerated);
        let loaded = Document::from_json(&d.to_json().unwrap()).unwrap();
        assert_eq!(loaded.content(), &regenerated);
        assert_eq!(loaded.revision(), d.revision());
        assert_eq!(loaded.id(), d.id());
        assert_eq!(loaded.next_id(), d.next_id());
        inspect_roles(&loaded, kind);
        let mut current = Document::from_json(&d.to_current_json().unwrap()).unwrap();
        assert_eq!(current.content(), &regenerated);
        assert_eq!(current.revision(), d.revision());
        assert_eq!(current.id(), d.id());
        assert_eq!(current.next_id(), d.next_id());
        assert!(current.undo().is_err());
        inspect_roles(&current, kind);
        assert_eq!(
            serde_json::to_value(&loaded.content().program.as_ref().unwrap().definition).unwrap()["steps"]
                [0]["action"],
            frozen
        );
    }
}
#[test]
fn direct_contract_examples_and_typed_discovery_are_available() {
    for kind in ["shaped_leaf", "plant_rosette", "branch_graph"] {
        let description = schema::describe_operation(kind).unwrap();
        assert_eq!(description["operation"], kind);
        assert_eq!(
            description["contract"]["native_capability"],
            "composable_plants_v1"
        );
        for form in ["operation", "program_action"] {
            assert!(!description["schemas"][form].is_null(), "{kind} {form}");
        }
        assert!(description["schemas"]["selection_operation"].is_null());
        let operation: Operation =
            serde_json::from_value(description["examples"]["direct_operation"].clone()).unwrap();
        let mut d = Document::new(PolyMesh::default()).unwrap();
        let mut executor = Reference::default();
        d.apply("example", vec![operation], &mut executor)
            .unwrap_or_else(|e| panic!("{kind} direct example: {e}"));
        assert!(!d.mesh().faces.is_empty());
        let restored = Document::from_json(&d.to_json().unwrap()).unwrap();
        assert_eq!(restored.content(), d.content());
    }
}

#[test]
fn public_program_welds_named_edge_collars_into_one_closed_live_component() {
    let graph = schema::contracts()["branch_graph"]["example"]["parameters"]["params"].clone();
    let target = |step: &str, role: &str, kind: &str, min, max| json!({"source":{"kind":"output","step":step,"role":role},"entity_kind":kind,"min_count":min,"max_count":max});
    let program:Program=serde_json::from_value(json!({"version":1,"parameters":{},"steps":[
        {"name":"graph","action":{"kind":"branch_graph","params":graph}},
        {"name":"flare","action":{"kind":"root_flare","params":{"origin":[0,0,0],"height":0.25,"trunk_radius":0.35,"base_radius":0.6,"rotation":0,"radial_segments":8,"height_segments":4,"lobes":[],"cap_top":false,"material":6}}},
        {"name":"bridge","action":{"kind":"edit","target":target("flare","edges.collar","edge",8,8),"operation":{"kind":"curved_bridge","second":target("graph","edges.node.root.collar","edge",8,8),"first_anchor":[0,0.35,0.25],"second_anchor":[0,0.35,0.5],"anchor_tolerance":1e-5,"controls":[[0,0,0.3125],[0,0,0.4375]],"segments":2,"bulge_scale":1,"twist_radians":0}}},
        {"name":"joined","action":{"kind":"define_component","selection":{"seed":target("graph","faces","face",1,16384),"min_count":1,"max_count":32768}}}
    ]})).unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let mut executor = Reference::default();
    let mut wrong = serde_json::to_value(&program).unwrap();
    wrong["steps"][2]["action"]["target"]["source"]["role"] = json!("collar");
    let wrong: Program = serde_json::from_value(wrong).unwrap();
    let before = d.content().clone();
    let revision = d.revision();
    assert!(
        d.prepare_commands(
            "wrong-collar-role",
            vec![Command::DefineProgram { program: wrong }],
            &mut executor
        )
        .is_err()
    );
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
    d.apply_commands(
        "joined-plant",
        vec![Command::DefineProgram { program }],
        &mut executor,
    )
    .unwrap();
    assert_eq!(
        d.resolve_faces("$flare.collar").unwrap().len(),
        16,
        "unqualified collar names faces, never the edge target"
    );
    for role in ["$flare.edges.collar", "$graph.edges.node.root.collar"] {
        let selected = d.resolve_selection(role).unwrap();
        assert_eq!(selected.len(), 8);
        assert!(
            selected
                .iter()
                .all(|r| matches!(r.entity, EntityRef::Edge(_)))
        );
    }
    let audit = |document: &Document| {
        let faces = document.resolve_faces("$joined").unwrap();
        assert_eq!(
            faces.len(),
            document.mesh().faces.len(),
            "seeded graph component must grow across both welded collars into the flare"
        );
        let mut edges =
            BTreeMap::<[mesh_model::VertexId; 2], Vec<[mesh_model::VertexId; 2]>>::new();
        let mut vertices = std::collections::BTreeSet::new();
        for id in &faces {
            let f = &document.mesh().faces[id];
            vertices.extend(f.vertices.iter().copied());
            for i in 0..f.vertices.len() {
                let edge = [f.vertices[i], f.vertices[(i + 1) % f.vertices.len()]];
                let key = if edge[0] < edge[1] {
                    edge
                } else {
                    [edge[1], edge[0]]
                };
                edges.entry(key).or_default().push(edge);
            }
        }
        assert!(
            edges
                .values()
                .all(|e| e.len() == 2 && e[0] == [e[1][1], e[1][0]]),
            "all graph/flare/bridge faces must share a closed oriented boundary"
        );
        assert_eq!(
            vertices.len() as isize - edges.len() as isize + faces.len() as isize,
            2
        );
    };
    audit(&d);
    for text in [d.to_json().unwrap(), d.to_current_json().unwrap()] {
        let loaded = Document::from_json(&text).unwrap();
        assert_eq!(loaded.content(), d.content());
        assert_eq!(
            loaded.resolve_faces("$joined").unwrap(),
            d.resolve_faces("$joined").unwrap()
        );
        audit(&loaded);
    }
}
