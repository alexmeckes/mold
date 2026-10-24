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
pub(crate) fn direct_params() -> Value {
    json!({"width":0.25,"floor_width":0.125,"depth":-0.125,"support":[0.25,0.75],"max_displacement":0.3})
}
pub(crate) fn variant_program() -> Program {
    let arm = |min: [f64; 3], max: [f64; 3]| json!({"source":{"kind":"query","query":{"kind":"edge_bounds","min":min,"max":max,"mode":"contained"}},"entity_kind":"edge","min_count":2,"max_count":2});
    serde_json::from_value(json!({"version":1,"parameters":{"width":{"value":0.25,"min":0.1875,"max":0.3125}},"steps":[
        {"name":"grid","action":{"kind":"game_surface","surface":{"kind":"grid","size":[4,4],"divisions":[4,4]},"origin":[0,0,0],"material":3}},
        {"name":"profile","action":{"kind":"edit","target":{"source":{"kind":"query","query":{"kind":"face_bounds","min":[-2.001,-2.001,-0.001],"max":[2.001,2.001,0.001],"mode":"contained"}},"entity_kind":"face","min_count":16,"max_count":16},"operation":{"kind":"quad_profile_graph","graph":{"source":{"kind":"union","targets":[arm([-1.001,-0.001,-0.001],[1.001,0.001,0.001]),arm([-0.001,-1.001,-0.001],[0.001,1.001,0.001])]},"entity_kind":"edge","min_count":4,"max_count":4},"params":{"width":{"parameter":"width"},"floor_width":0.125,"depth":-0.125,"support":[0.25,0.75],"max_displacement":0.3}}}}
    ]})).unwrap()
}

#[test]
fn profile_graph_controls_preserve_f64_and_validate_secondary_targets() {
    let p = variant_program();
    let crate::program::Action::Edit {
        target,
        operation: Edit::QuadProfileGraph { graph, mut params },
    } = p.steps.last().unwrap().action.clone()
    else {
        unreachable!()
    };
    let v: f64 = 0.100000000000123;
    params.width = Scalar::Literal(v);
    params.floor_width = Scalar::Literal(v);
    params.depth = Scalar::Literal(v);
    params.support = vec![Scalar::Literal(v)];
    params.max_displacement = Scalar::Literal(v);
    let roundtrip: ProgramParams =
        serde_json::from_str(&serde_json::to_string(&params).unwrap()).unwrap();
    assert_eq!(roundtrip, params);
    let out = compile(&roundtrip, &p).unwrap();
    for value in [
        out.width,
        out.floor_width,
        out.depth,
        out.support[0],
        out.max_displacement,
    ] {
        assert_eq!(value.to_bits(), v.to_bits());
    }
    assert_eq!(
        serde_json::from_str::<SelectionParams>(&serde_json::to_string(&out).unwrap()).unwrap(),
        out
    );
    let mut excessive = params.clone();
    excessive.support = vec![Scalar::Literal(v); 9];
    assert!(compile(&excessive, &p).is_err());
    let edit = |graph| Edit::QuadProfileGraph {
        graph,
        params: params.clone(),
    };
    assert!(validate_targets(&edit(graph.clone()), &target).is_ok());
    let mut bad_patch = target.clone();
    bad_patch.entity_kind = EntityKind::Edge;
    assert!(validate_targets(&edit(graph.clone()), &bad_patch).is_err());
    bad_patch.entity_kind = EntityKind::Face;
    bad_patch.max_count = 257;
    assert!(validate_targets(&edit(graph.clone()), &bad_patch).is_err());
    for kind in [EntityKind::Vertex, EntityKind::Face] {
        let mut bad = graph.clone();
        bad.entity_kind = kind;
        assert!(dependencies(&edit(bad)).is_err());
    }
    for (min, max) in [(0, 4), (2, 4), (3, 5)] {
        let mut bad = graph.clone();
        bad.min_count = min;
        bad.max_count = max;
        assert!(dependencies(&edit(bad)).is_err());
    }
    let mut future = graph;
    future.source = crate::program::Source::Output {
        step: "future".into(),
        role: "edges.graph".into(),
    };
    let mut invalid = p.clone();
    if let crate::program::Action::Edit { operation, .. } =
        &mut invalid.steps.last_mut().unwrap().action
    {
        *operation = edit(future);
    }
    let mut d = Document::new(PolyMesh::default()).unwrap();
    assert!(
        d.apply_commands(
            "future",
            vec![Command::DefineProgram { program: invalid }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.revision(), 0);
}
#[test]
fn profile_graph_preview_replay_regeneration_history_and_native_continuation() {
    let p = variant_program();
    let command = Command::DefineProgram { program: p.clone() };
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let before = d.content().clone();
    let preview = d
        .prepare_commands("profile", vec![command.clone()], &mut Reference)
        .unwrap();
    assert_eq!(d.content(), &before);
    drop(preview);
    assert_eq!(d.content(), &before);
    let preview = d
        .prepare_commands("profile", vec![command.clone()], &mut Reference)
        .unwrap();
    d.commit(preview).unwrap();
    for role in [
        "floor",
        "walls",
        "shoulders",
        "junctions",
        "caps",
        "edges.profile_0",
        "vertices.profile_0",
    ] {
        assert!(
            !d.resolve_selection(&format!("$profile.{role}"))
                .unwrap()
                .is_empty(),
            "{role}"
        );
    }
    assert!(
        d.apply_commands("profile", vec![command], &mut Reference)
            .unwrap()
            .replayed
    );
    let mut reopened = Document::from_json(&d.to_json().unwrap()).unwrap();
    let parameter = p.parameters.iter().next().unwrap();
    let value = (parameter.1.value + parameter.1.max) / 2.;
    for doc in [&mut d, &mut reopened] {
        doc.apply_commands(
            "update",
            vec![Command::SetParameters {
                values: [(parameter.0.clone(), value)].into(),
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
            "bad",
            vec![Command::SetParameters {
                values: [(parameter.0.clone(), parameter.1.max + 1.)].into()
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
#[test]
fn named_profile_graph_resolves_independent_face_and_edge_selections_atomically() {
    let mut p = variant_program();
    let step = p.steps.pop().unwrap();
    let crate::program::Action::Edit {
        target,
        operation: Edit::QuadProfileGraph { graph, params },
    } = step.action
    else {
        unreachable!()
    };
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "base",
        vec![
            Command::DefineProgram { program: p.clone() },
            Command::BakeProgram {},
        ],
        &mut Reference,
    )
    .unwrap();
    let faces = target.resolve(d.content(), "profile").unwrap();
    let edges = graph.resolve(d.content(), "profile").unwrap();
    d.apply_commands(
        "names",
        vec![
            Command::SetSelection {
                name: "patch".into(),
                selection: faces,
            },
            Command::SetSelection {
                name: "graph".into(),
                selection: edges,
            },
        ],
        &mut Reference,
    )
    .unwrap();
    let params = compile(&params, &p).unwrap();
    let before = d.content().clone();
    let mut bad = params.clone();
    bad.floor_width = bad.width;
    let revision = d.revision();
    assert!(
        d.apply_commands(
            "bad-profile",
            vec![
                Command::SetSelection {
                    name: "must_rollback".into(),
                    selection: crate::Selection::faces([]),
                },
                Command::ApplyToSelection {
                    name: "patch".into(),
                    operation: SelectionOperation::QuadProfileGraph {
                        graph: "graph".into(),
                        params: bad
                    },
                    output_prefix: Some("profile".into())
                }
            ],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
    assert!(
        d.apply_commands(
            "bad-kind",
            vec![Command::ApplyToSelection {
                name: "patch".into(),
                operation: SelectionOperation::QuadProfileGraph {
                    graph: "patch".into(),
                    params: params.clone()
                },
                output_prefix: Some("profile".into())
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &before);
    d.apply_commands(
        "profile",
        vec![Command::ApplyToSelection {
            name: "patch".into(),
            operation: SelectionOperation::QuadProfileGraph {
                graph: "graph".into(),
                params,
            },
            output_prefix: Some("profile".into()),
        }],
        &mut Reference,
    )
    .unwrap();
    assert!(!d.resolve_selection("$profile.faces").unwrap().is_empty());
    assert_eq!(
        Document::from_json(&d.to_json().unwrap())
            .unwrap()
            .content(),
        d.content()
    );
}
