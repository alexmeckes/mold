use super::*;
use crate::{Command, Document, Executor};
use mesh_model::{OperationPlan, PolyMesh, evaluate_reference};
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
fn target(point: [i32; 3]) -> Value {
    json!({"source":{"kind":"query","query":{"kind":"vertex_bounds","min":point.map(|v| f64::from(v)-0.0001),"max":point.map(|v| f64::from(v)+0.0001)}},"entity_kind":"vertex","min_count":1,"max_count":1})
}
pub(crate) fn direct_params(_: &str) -> Value {
    json!({"width":0.4,"nodes":[{"vertex":1,"depth":-0.1},{"vertex":2,"depth":-0.1}],"subdivisions":4,"max_displacement":0.3})
}
pub(crate) fn variant_program(_: &str) -> Program {
    graph_program(false)
}
pub(crate) fn graph_program(cross: bool) -> Program {
    let mut points = vec![
        [-2, 0, 0],
        [-1, 0, 0],
        [0, 0, 0],
        [1, 0, 0],
        [2, 0, 0],
        [0, 1, 0],
        [0, 2, 0],
    ];
    if cross {
        points.extend([[0, -1, 0], [0, -2, 0]]);
    }
    let nodes: Vec<_> = points.into_iter().map(|p| json!({"vertex":target(p),"depth":{"parameter":"depth"},"width":{"parameter":"width"}})).collect();
    let arm = |min: [i32; 3], max: [i32; 3], n: usize| json!({"source":{"kind":"query","query":{"kind":"edge_bounds","min":min,"max":max,"mode":"contained"}},"entity_kind":"edge","min_count":n,"max_count":n});
    let arms = vec![
        arm([-2, 0, 0], [2, 0, 0], 4),
        arm(
            [0, if cross { -2 } else { 0 }, 0],
            [0, 2, 0],
            if cross { 4 } else { 2 },
        ),
    ];
    let n = if cross { 8 } else { 6 };
    serde_json::from_value(json!({"version":1,"parameters":{"depth":{"value":-0.100000000000123,"min":-0.2,"max":0.2},"width":{"value":0.400000000000123,"min":0.3,"max":10}},"steps":[
        {"name":"grid","action":{"kind":"game_surface","surface":{"kind":"grid","size":[6,6],"divisions":[6,6]},"origin":[0,0,0],"material":3}},
        {"name":"result","action":{"kind":"edit","target":{"source":{"kind":"union","targets":arms},"entity_kind":"edge","min_count":n,"max_count":n},"operation":{"kind":"quad_detail_graph","params":{"width":{"parameter":"width"},"nodes":nodes,"subdivisions":4,"max_displacement":0.3}}}}
    ]})).unwrap()
}
#[test]
fn graph_programs_preview_discard_replay_regenerate_history_and_native_continue() {
    for cross in [false, true] {
        let command = Command::DefineProgram {
            program: graph_program(cross),
        };
        let mut d = Document::new(PolyMesh::default()).unwrap();
        let before = d.content().clone();
        let prepared = d
            .prepare_commands("graph", vec![command.clone()], &mut Reference)
            .unwrap();
        assert_eq!(d.content(), &before);
        drop(prepared); // dropping a private preview publishes nothing
        assert_eq!(d.content(), &before);
        let prepared = d
            .prepare_commands("graph", vec![command.clone()], &mut Reference)
            .unwrap();
        d.commit(prepared).unwrap();
        for role in [
            "$result.detail",
            "$result.junctions",
            "$result.edges.graph",
            "$result.vertices.node_0",
        ] {
            assert!(!d.resolve_selection(role).unwrap().is_empty(), "{role}");
        }
        assert!(
            d.apply_commands("graph", vec![command], &mut Reference)
                .unwrap()
                .replayed
        );
        let mut reopened = Document::from_json(&d.to_json().unwrap()).unwrap();
        for doc in [&mut d, &mut reopened] {
            doc.apply_commands(
                "update",
                vec![Command::SetParameters {
                    values: [("depth".into(), -0.15), ("width".into(), 0.45)].into(),
                }],
                &mut Reference,
            )
            .unwrap();
        }
        assert_eq!(d.content(), reopened.content());
        let content = d.content().clone();
        let revision = d.revision();
        assert!(
            d.apply_commands(
                "invalid-width",
                vec![Command::SetParameters {
                    values: [("width".into(), 10.)].into()
                }],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(d.content(), &content);
        assert_eq!(d.revision(), revision);
        d.undo().unwrap();
        d.redo().unwrap();
        assert_eq!(d.content(), &content);
    }
}
#[test]
fn named_selection_graph_resolves_nodes_and_continues_after_failure() {
    let mut program = variant_program("");
    let crate::program::Action::Edit {
        target,
        operation: Edit::QuadDetailGraph { params },
    } = program.steps.pop().unwrap().action
    else {
        unreachable!()
    };
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "grid",
        vec![
            Command::DefineProgram {
                program: program.clone(),
            },
            Command::BakeProgram {},
        ],
        &mut Reference,
    )
    .unwrap();
    let mut selected = compile(&params, &program).unwrap();
    let mut commands = vec![Command::SetSelection {
        name: "graph".into(),
        selection: target.resolve(d.content(), "result").unwrap(),
    }];
    for (i, node) in params.nodes.iter().enumerate() {
        let name = format!("node_{i}");
        commands.push(Command::SetSelection {
            name: name.clone(),
            selection: node.vertex.resolve(d.content(), "result").unwrap(),
        });
        selected.nodes[i].vertex = name;
    }
    d.apply_commands("names", commands, &mut Reference).unwrap();
    let before = d.content().clone();
    let mut bad = selected.clone();
    bad.nodes[0].vertex = "graph".into();
    assert!(
        d.apply_commands(
            "bad-node",
            vec![Command::ApplyToSelection {
                name: "graph".into(),
                operation: SelectionOperation::QuadDetailGraph { params: bad },
                output_prefix: None
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &before);
    d.apply_commands(
        "detail",
        vec![Command::ApplyToSelection {
            name: "graph".into(),
            operation: SelectionOperation::QuadDetailGraph { params: selected },
            output_prefix: Some("result".into()),
        }],
        &mut Reference,
    )
    .unwrap();
    assert!(!d.resolve_selection("$result.detail").unwrap().is_empty());
    assert_eq!(
        Document::from_json(&d.to_json().unwrap())
            .unwrap()
            .content(),
        d.content()
    );
}
#[test]
fn graph_controls_preserve_f64_and_validate_every_secondary_target() {
    let p = variant_program("");
    let v: f64 = 0.100000000000123;
    let Edit::QuadDetailGraph { mut params } = serde_json::from_value(
        serde_json::to_value(match &p.steps[1].action {
            crate::program::Action::Edit { operation, .. } => operation,
            _ => unreachable!(),
        })
        .unwrap(),
    )
    .unwrap() else {
        unreachable!()
    };
    params.width = Scalar::Literal(v);
    params.max_displacement = Scalar::Literal(v);
    params.nodes[0].depth = Scalar::Literal(v);
    params.nodes[0].width = Some(Scalar::Literal(v));
    let out = compile(&params, &p).unwrap();
    assert_eq!(out.width.to_bits(), v.to_bits());
    assert_eq!(out.max_displacement.to_bits(), v.to_bits());
    assert_eq!(out.nodes[0].depth.to_bits(), v.to_bits());
    assert_eq!(out.nodes[0].width.unwrap().to_bits(), v.to_bits());
    assert_eq!(
        serde_json::from_str::<SelectionParams>(&serde_json::to_string(&out).unwrap()).unwrap(),
        out
    );
    for i in 0..params.nodes.len() {
        let mut bad = params.clone();
        bad.nodes[i].vertex.max_count = 2;
        assert!(dependencies(&Edit::QuadDetailGraph { params: bad }).is_err());
    }
    for subdivisions in [0, 3, 5, 18] {
        let mut bad = params.clone();
        bad.subdivisions = subdivisions;
        assert!(compile(&bad, &p).is_err());
    }
    for count in [0, 1, 66] {
        let mut bad = params.clone();
        bad.nodes = vec![params.nodes[0].clone(); count];
        assert!(compile(&bad, &p).is_err());
    }
    let mut future = serde_json::to_value(p).unwrap();
    future["steps"][1]["action"]["operation"]["params"]["nodes"][0]["vertex"]["source"] =
        json!({"kind":"output","step":"future","role":"vertices.node_0"});
    let mut d = Document::new(PolyMesh::default()).unwrap();
    assert!(
        d.apply_commands(
            "future",
            vec![Command::DefineProgram {
                program: serde_json::from_value(future).unwrap()
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.revision(), 0);
}
