//! Connected surface resource contracts on the explicit CPU reference executor.
use mesh_document::{program::Program, *};
use mesh_model::{OperationPlan, PolyMesh};
use serde_json::{Value, json};
use std::collections::BTreeMap;
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "connected-surface-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        mesh_model::evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn definitions() -> Vec<Value> {
    vec![
        json!({"name":"path","action":{"kind":"define_path","points":[[0,0,0],[0,0,4]]}}),
        json!({"name":"a","action":{"kind":"define_open_section","points":[[-1,0],[1,0]]}}),
        json!({"name":"b","action":{"kind":"define_open_section","points":[[-1,0],[{"parameter":"width"},0]]}}),
    ]
}
fn consumer() -> Value {
    json!({"name":"sheet","action":{"kind":"variable_open_sweep_resources","path":"path","initial_up":[0,1,0],"stations":[{"section":"a","distance":0,"rotation_degrees":0},{"section":"b","distance":4,"rotation_degrees":0}],"topology":"quads","material":7}})
}
fn program(steps: Vec<Value>) -> Program {
    serde_json::from_value(json!({"version":1,"parameters":{"width":{"value":2.000000000000001,"min":-1,"max":3}},"steps":steps})).unwrap()
}
fn build(p: Program) -> Document {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "construct",
        vec![Command::DefineProgram { program: p }],
        &mut Reference,
    )
    .unwrap();
    d
}
#[test]
fn variable_sections_preserve_f64_and_regenerate_atomically_with_native_recovery() {
    let mut steps = definitions();
    steps.push(consumer());
    let p = program(steps);
    assert_eq!(
        p.inspect_open_section("b").unwrap()[1][0].to_bits(),
        2.000000000000001f64.to_bits()
    );
    assert!(p.inspect_open_section("path").is_err());
    let mut d = build(p);
    assert_eq!(d.mesh().faces.len(), 1);
    assert!(
        d.mesh()
            .faces
            .values()
            .all(|f| f.vertices.len() == 4 && f.material == 7)
    );
    d.apply_commands(
        "width",
        vec![Command::SetParameters {
            values: BTreeMap::from([("width".into(), 3.)]),
        }],
        &mut Reference,
    )
    .unwrap();
    let before = d.content().clone();
    let rev = d.revision();
    let history = d.history();
    assert!(
        d.apply_commands(
            "collapse",
            vec![Command::SetParameters {
                values: BTreeMap::from([("width".into(), -1.)])
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), rev);
    assert_eq!(d.history(), history);
    for text in [d.to_json().unwrap(), d.to_current_json().unwrap()] {
        assert_eq!(Document::from_json(&text).unwrap().content(), &before);
    }
}
#[test]
fn legacy_triangle_wire_and_opt_in_quad_resources() {
    for (kind, extra) in [
        (
            "open_section_sweep_resources",
            json!({"path":"path","section":"a","initial_up":[0,1,0]}),
        ),
        (
            "two_rail_sweep_resources",
            json!({"left_rail":"path","right_rail":"right","section":"fraction","stations":[[0,0],[4,4]]}),
        ),
    ] {
        for topology in [None, Some("quads")] {
            let mut steps = definitions();
            steps.push(
                json!({"name":"right","action":{"kind":"define_path","points":[[2,0,0],[2,0,4]]}}),
            );
            steps.push(json!({"name":"fraction","action":{"kind":"define_open_section","points":[[0,0],[1,0]]}}));
            let mut action = extra.clone();
            action["kind"] = json!(kind);
            if let Some(t) = topology {
                action["topology"] = json!(t);
            }
            steps.push(json!({"name":"sheet","action":action}));
            let p = program(steps);
            if topology.is_none() {
                assert!(
                    serde_json::to_value(&p).unwrap()["steps"][5]["action"]
                        .get("topology")
                        .is_none()
                );
            }
            let d = build(p);
            assert_eq!(d.mesh().faces.len(), if topology.is_none() { 2 } else { 1 });
            assert_eq!(
                Document::from_json(&d.to_json().unwrap())
                    .unwrap()
                    .content(),
                d.content()
            );
        }
    }
}
#[test]
fn local_body_resources_and_invalid_reference_atomicity() {
    let mut local = definitions();
    local.push(consumer());
    let d = build(program(vec![
        json!({"name":"body","action":{"kind":"body","steps":local}}),
    ]));
    assert!(d.mesh().faces.is_empty());
    for bad in ["absent", "path"] {
        let mut steps = definitions();
        let mut c = consumer();
        c["action"]["stations"][1]["section"] = json!(bad);
        steps.push(c);
        let mut d = Document::new(PolyMesh::default()).unwrap();
        let before = d.content().clone();
        assert!(
            d.apply_commands(
                "bad",
                vec![Command::DefineProgram {
                    program: program(steps)
                }],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(d.content(), &before);
    }
    let mut outer = definitions();
    outer.push(json!({"name":"body","action":{"kind":"body","steps":[consumer()]}}));
    assert!(program(outer).validate().is_err());
}
fn chain_steps() -> Vec<Value> {
    let sheet = |name: &str| json!({"name":name,"action":{"kind":"open_section_sweep_resources","path":format!("{name}_path"),"section":"section","initial_up":[0,1,0],"topology":"quads"}});
    vec![
        json!({"name":"section","action":{"kind":"define_open_section","points":[[-1,0],[1,0]]}}),
        json!({"name":"a_path","action":{"kind":"define_path","points":[[0,0,0],[0,0,1]]}}),
        json!({"name":"b_path","action":{"kind":"define_path","points":[[0,0,3],[0,0,4]]}}),
        sheet("a"),
        sheet("b"),
    ]
}
fn target(step: &str, role: &str) -> Value {
    json!({"source":{"kind":"output","step":step,"role":role},"entity_kind":"edge","min_count":1,"max_count":1})
}
#[test]
fn attached_chain_program_and_selection_wrappers_reuse_existing_endpoints() {
    let mut steps = chain_steps();
    steps.push(json!({"name":"join","action":{"kind":"edit","target":target("a","edges.end"),"operation":{"kind":"attached_chain_loft","second":target("b","edges.start"),"params":{"sections":[],"segments_per_span":2}}}}));
    let d = build(program(steps.clone()));
    assert_eq!(d.mesh().faces.len(), 4);
    assert_eq!(d.mesh().vertices.len(), 10);
    assert_eq!(
        Document::from_json(&d.to_current_json().unwrap())
            .unwrap()
            .content(),
        d.content()
    );
    let mut selected = build(program(chain_steps()));
    // Retire the program before direct named-selection modeling, preserving its named outputs.
    selected
        .apply_commands("detach", vec![Command::BakeProgram {}], &mut Reference)
        .unwrap();
    selected
        .apply_commands(
            "join",
            vec![Command::ApplyToSelection {
                name: "a.edges.end".into(),
                operation: SelectionOperation::AttachedChainLoft {
                    second: "b.edges.start".into(),
                    params: mesh_model::AttachedChainLoftParams {
                        sections: vec![],
                        segments_per_span: 2,
                    },
                },
                output_prefix: Some("join".into()),
            }],
            &mut Reference,
        )
        .unwrap();
    assert_eq!(selected.mesh(), d.mesh());
    for bad in [json!("face"), json!("vertex")] {
        let mut invalid = steps.clone();
        invalid[5]["action"]["operation"]["second"]["entity_kind"] = bad;
        assert!(program(invalid).validate().is_err());
    }
}
