use super::*;
use crate::{Command, Document, Executor};
use mesh_model::{OperationPlan, PolyMesh, evaluate_reference};
use serde_json::{Value, json};

struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-reference"
    }
    fn execute(&mut self, plan: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        evaluate_reference(plan).map_err(|e| e.to_string())
    }
}

pub(crate) fn params(kind: &str) -> Value {
    let base = json!({"boundary_anchor":[1,1,0],"anchor_tolerance":0.001,"short_side":4,"pole_cell":[1,1],"iterations":4096,"tolerance":0.00001,"max_distance":1,"reference":null});
    match kind {
        "generated_pole_patch" => base,
        "controlled_shoulder_transition" => {
            json!({"first_anchor":[1,0,0],"second_anchor":[1,0,2],"anchor_tolerance":0.001,"spacing":[0.3,0.7],"transition_row":1,"transition_starts":[1],"pole_bias":null,"reference":null})
        }
        "tangent_junction_patch" => {
            json!({"base":base,"incoming":[{"boundary_station":2,"direction":[0,1,0],"cross_section":[1,0,0]},{"boundary_station":6,"direction":[-1,0,0],"cross_section":[0,1,0]},{"boundary_station":10,"direction":[0,-1,0],"cross_section":[-1,0,0]}],"blend_extent":1,"max_boundary_angle_radians":0.5,"allow_sheet_boundary":false})
        }
        _ => unreachable!(),
    }
}

pub(crate) fn variant_program(kind: &str) -> Program {
    if kind == "controlled_shoulder_transition" {
        let mut v = serde_json::to_value(crate::program_quad_connections::tests::variant_program(
            "adaptive_quad_bridge",
        ))
        .unwrap();
        v["steps"][3]["action"]["operation"]["kind"] = json!(kind);
        let mut p = params(kind);
        p["second_anchor"][2] = json!({"parameter":"control"});
        v["steps"][3]["action"]["operation"]["params"] = p;
        return serde_json::from_value(v).unwrap();
    }
    let mut p = params(kind);
    if kind == "generated_pole_patch" {
        p["boundary_anchor"][0] = json!({"parameter":"control"});
    } else {
        p["blend_extent"] = json!({"parameter":"control"});
    }
    serde_json::from_value(json!({"version":1,"parameters":{"control":{"value":1,"min":0.1,"max":5}},"steps":[
        {"name":"source","action":{"kind":"game_surface","surface":{"kind":"grid","size":[6,6],"divisions":[6,6]},"origin":[3,3,0],"material":3}},
        {"name":"result","action":{"kind":"edit","target":{"source":{"kind":"query","query":{"kind":"face_bounds","min":[0.999,0.999,-0.001],"max":[5.001,5.001,0.001],"mode":"contained"}},"entity_kind":"face","min_count":16,"max_count":16},"operation":{"kind":kind,"params":p}}}
    ]})).unwrap()
}

#[test]
fn scalar_controls_preserve_f64_and_targets_are_count_checked() {
    let precise = 0.100000000000123_f64;
    for kind in [
        "generated_pole_patch",
        "controlled_shoulder_transition",
        "tangent_junction_patch",
    ] {
        let p = variant_program(kind);
        let mut value = params(kind);
        fn replace(v: &mut Value, precise: f64) {
            match v {
                Value::Array(a) => {
                    for x in a {
                        replace(x, precise)
                    }
                }
                Value::Object(o) => {
                    for (key, x) in o {
                        if [
                            "anchor_tolerance",
                            "pole_bias",
                            "max_distance",
                            "tolerance",
                            "blend_extent",
                            "max_boundary_angle_radians",
                        ]
                        .contains(&key.as_str())
                        {
                            *x = json!(precise);
                        } else {
                            replace(x, precise)
                        }
                    }
                }
                _ => {}
            }
        }
        replace(&mut value, precise);
        let expected = value.clone();
        let compiled = match kind {
            "generated_pole_patch" => serde_json::to_value(
                compile_pole(&serde_json::from_value(value).unwrap(), &p).unwrap(),
            )
            .unwrap(),
            "controlled_shoulder_transition" => serde_json::to_value(
                compile_shoulder(&serde_json::from_value(value).unwrap(), &p).unwrap(),
            )
            .unwrap(),
            _ => serde_json::to_value(
                compile_junction(&serde_json::from_value(value).unwrap(), &p).unwrap(),
            )
            .unwrap(),
        };
        fn normalize(v: &mut Value) {
            match v {
                Value::Number(n) => *v = json!(n.as_f64().unwrap()),
                Value::Array(a) => {
                    for x in a {
                        normalize(x)
                    }
                }
                Value::Object(o) => {
                    for x in o.values_mut() {
                        normalize(x)
                    }
                }
                _ => {}
            }
        }
        let mut compiled = compiled;
        let mut expected = expected;
        normalize(&mut compiled);
        normalize(&mut expected);
        assert_eq!(compiled, expected);
        let mut bad = serde_json::to_value(p).unwrap();
        let last = bad["steps"].as_array_mut().unwrap().last_mut().unwrap();
        last["action"]["target"]["max_count"] = json!(65);
        let bad: Program = serde_json::from_value(bad).unwrap();
        assert!(bad.validate().is_err());
    }
}

#[test]
fn topology_programs_preview_replay_regenerate_and_native_continue() {
    for kind in [
        "generated_pole_patch",
        "controlled_shoulder_transition",
        "tangent_junction_patch",
    ] {
        let program = variant_program(kind);
        let command = Command::DefineProgram { program };
        let mut document = Document::new(PolyMesh::default()).unwrap();
        let initial = document.content().clone();
        let prepared = document
            .prepare_commands(kind, vec![command.clone()], &mut Reference)
            .unwrap_or_else(|e| panic!("{kind}: {e:?}"));
        assert_eq!(&initial, document.content());
        let preview = prepared.preview().clone();
        document.commit(prepared).unwrap();
        assert_eq!(&preview, document.content());
        assert!(
            document
                .apply_commands(kind, vec![command], &mut Reference)
                .unwrap()
                .replayed
        );
        let mut reopened = Document::from_json(&document.to_json().unwrap()).unwrap();
        let value = match kind {
            "generated_pole_patch" => 5.,
            "controlled_shoulder_transition" => 2.5,
            _ => 0.8,
        };
        for d in [&mut document, &mut reopened] {
            d.apply_commands(
                "edit",
                vec![Command::SetParameters {
                    values: [("control".into(), value)].into(),
                }],
                &mut Reference,
            )
            .unwrap_or_else(|e| panic!("{kind}: {e:?}"));
            assert_ne!(d.mesh().vertices, preview.mesh.vertices);
        }
        assert_eq!(document.content(), reopened.content());
        let changed = document.content().clone();
        document.undo().unwrap();
        assert_eq!(document.content(), &preview);
        document.redo().unwrap();
        assert_eq!(document.content(), &changed);
        let before = document.to_json().unwrap();
        let bad = if kind == "generated_pole_patch" {
            1.5
        } else {
            100.
        };
        assert!(
            document
                .apply_commands(
                    "bad",
                    vec![Command::SetParameters {
                        values: [("control".into(), bad)].into()
                    }],
                    &mut Reference
                )
                .is_err()
        );
        let mut prior: Value = serde_json::from_str(&before).unwrap();
        let mut after: Value = serde_json::from_str(&document.to_json().unwrap()).unwrap();
        // Failed regeneration may reserve IDs for successful upstream steps;
        // all authored content, history and request ledgers remain unchanged.
        let prior_id = prior["payload"]
            .as_object_mut()
            .unwrap()
            .remove("next_id")
            .unwrap()
            .as_u64()
            .unwrap();
        let after_id = after["payload"]
            .as_object_mut()
            .unwrap()
            .remove("next_id")
            .unwrap()
            .as_u64()
            .unwrap();
        assert!(after_id >= prior_id);
        assert!(
            after["payload"] == prior["payload"],
            "{kind}: failed regeneration changed authored native payload"
        );
        Document::from_json(&document.to_json().unwrap()).unwrap();
    }
}

#[test]
fn parameter_references_preserve_all_geometric_f64_controls() {
    let precise = 0.100000000000123_f64;
    for kind in [
        "generated_pole_patch",
        "controlled_shoulder_transition",
        "tangent_junction_patch",
    ] {
        let mut p = variant_program(kind);
        p.parameters.get_mut("control").unwrap().value = precise;
        let mut value = params(kind);
        fn parameterize(value: &mut Value) {
            if let Value::Object(object) = value {
                for (key, value) in object {
                    match key.as_str() {
                        "boundary_anchor" | "first_anchor" | "second_anchor" | "spacing"
                        | "direction" | "cross_section" => {
                            for x in value.as_array_mut().unwrap() {
                                *x = json!({"parameter":"control","scale":0.75,"offset":0.025000000000321});
                            }
                        }
                        "anchor_tolerance"
                        | "max_distance"
                        | "tolerance"
                        | "blend_extent"
                        | "max_boundary_angle_radians"
                        | "pole_bias" => {
                            *value = json!({"parameter":"control","scale":0.75,"offset":0.025000000000321})
                        }
                        "incoming" => {
                            for incoming in value.as_array_mut().unwrap() {
                                parameterize(incoming)
                            }
                        }
                        "base" => parameterize(value),
                        _ => {}
                    }
                }
            }
        }
        parameterize(&mut value);
        let mut expected = value.clone();
        fn evaluate(value: &mut Value, result: f64) {
            match value {
                Value::Object(o) if o.contains_key("parameter") => *value = json!(result),
                Value::Object(o) => {
                    for value in o.values_mut() {
                        evaluate(value, result)
                    }
                }
                Value::Array(a) => {
                    for value in a {
                        evaluate(value, result)
                    }
                }
                _ => {}
            }
        }
        evaluate(&mut expected, precise * 0.75 + 0.025000000000321);
        let actual = match kind {
            "generated_pole_patch" => serde_json::to_value(
                compile_pole(&serde_json::from_value(value).unwrap(), &p).unwrap(),
            )
            .unwrap(),
            "controlled_shoulder_transition" => serde_json::to_value(
                compile_shoulder(&serde_json::from_value(value).unwrap(), &p).unwrap(),
            )
            .unwrap(),
            _ => serde_json::to_value(
                compile_junction(&serde_json::from_value(value).unwrap(), &p).unwrap(),
            )
            .unwrap(),
        };
        assert_eq!(actual, expected, "{kind}");
    }
}

fn named_setup(kind: &str) -> (Document, Vec<Command>) {
    let mut p = variant_program(kind);
    let result = p.steps.pop().unwrap();
    let crate::program::Action::Edit { target, operation } = result.action else {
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
    let mut commands = vec![Command::SetSelection {
        name: "first".into(),
        selection: target.resolve(d.content(), "result").unwrap(),
    }];
    let operation = match operation {
        Edit::GeneratedPolePatch { params } => crate::SelectionOperation::GeneratedPolePatch {
            params: Box::new(compile_pole(&params, &p).unwrap()),
        },
        Edit::ControlledShoulderTransition { second, params, .. } => {
            commands.push(Command::SetSelection {
                name: "second".into(),
                selection: second.resolve(d.content(), "result").unwrap(),
            });
            crate::SelectionOperation::ControlledShoulderTransition {
                second: "second".into(),
                replace_faces: None,
                params: Box::new(compile_shoulder(&params, &p).unwrap()),
            }
        }
        Edit::TangentJunctionPatch { params } => crate::SelectionOperation::TangentJunctionPatch {
            params: Box::new(compile_junction(&params, &p).unwrap()),
        },
        _ => unreachable!(),
    };
    commands.push(Command::ApplyToSelection {
        name: "first".into(),
        operation,
        output_prefix: Some("connected".into()),
    });
    (d, commands)
}

#[test]
fn named_selections_preview_commit_native_continue_and_invalid_edits_are_atomic() {
    for kind in [
        "generated_pole_patch",
        "controlled_shoulder_transition",
        "tangent_junction_patch",
    ] {
        let (mut d, commands) = named_setup(kind);
        let before = d.to_json().unwrap();
        let content_before = d.content().clone();
        let revision_before = d.revision();
        let prepared = d
            .prepare_commands("discard", commands.clone(), &mut Reference)
            .unwrap_or_else(|e| panic!("{kind}: {e:?}"));
        drop(prepared);
        assert_eq!(d.content(), &content_before);
        assert_eq!(d.revision(), revision_before);
        let prepared = d
            .prepare_commands("connect", commands.clone(), &mut Reference)
            .unwrap();
        let preview = prepared.preview().clone();
        assert_eq!(d.content(), &content_before);
        assert_eq!(d.revision(), revision_before);
        d.commit(prepared).unwrap();
        assert_eq!(d.content(), &preview);
        let role = if kind == "controlled_shoulder_transition" {
            "$connected.shoulders"
        } else {
            "$connected.patch"
        };
        assert!(!d.resolve_selection(role).unwrap().is_empty());
        if kind == "tangent_junction_patch" {
            // Independent planar cross-section oracle: each incoming station
            // advances one physical unit along its authored inward direction.
            for (i, expected) in [[3., 2., 0.], [4., 3., 0.], [3., 4., 0.]]
                .into_iter()
                .enumerate()
            {
                let selection = d
                    .resolve_selection(&format!("$connected.vertices.guide_{i}"))
                    .unwrap();
                assert_eq!(selection.len(), 1);
                let crate::EntityRef::Vertex(id) = &selection[0].entity else {
                    unreachable!()
                };
                assert_eq!(d.mesh().vertices[id], expected);
            }
        }
        assert!(
            d.apply_commands("connect", commands.clone(), &mut Reference)
                .unwrap()
                .replayed
        );
        let mut reopened = Document::from_json(&d.to_json().unwrap()).unwrap();
        reopened.undo().unwrap();
        assert_eq!(
            reopened.content(),
            &Document::from_json(&before).unwrap().content().clone()
        );
        reopened.redo().unwrap();
        assert_eq!(reopened.content(), &preview);
        d.undo().unwrap();
        assert_eq!(d.content(), Document::from_json(&before).unwrap().content());
        let pristine = d.to_json().unwrap();
        let mut invalid = commands.clone();
        let Command::SetSelection { selection, .. } = &mut invalid[0] else {
            unreachable!()
        };
        selection.entities = vec![];
        assert!(
            d.apply_commands("bad-count", invalid, &mut Reference)
                .is_err(),
            "{kind}"
        );
        assert!(
            d.to_json().unwrap() == pristine,
            "{kind}: failed selection changed native payload"
        );
        d.apply_commands("resume", commands, &mut Reference)
            .unwrap();
        assert!(!d.resolve_selection(role).unwrap().is_empty());
    }
}

#[test]
fn serde_rejects_unknown_controls_and_wrapper_fields() {
    for kind in [
        "generated_pole_patch",
        "controlled_shoulder_transition",
        "tangent_junction_patch",
    ] {
        let (_, commands) = named_setup(kind);
        let command = commands.last().unwrap();
        for wrapper in [false, true] {
            let mut encoded = serde_json::to_value(command).unwrap();
            if wrapper {
                encoded["operation"]["unexpected"] = json!(true);
            } else {
                encoded["operation"]["params"]["unexpected"] = json!(true);
            }
            assert!(
                serde_json::from_value::<Command>(encoded).is_err(),
                "{kind},wrapper={wrapper}"
            );
        }
        let mut encoded = serde_json::to_value(variant_program(kind)).unwrap();
        let last = encoded["steps"].as_array_mut().unwrap().last_mut().unwrap();
        last["action"]["operation"]["params"]["unexpected"] = json!(true);
        assert!(
            serde_json::from_value::<Program>(encoded).is_err(),
            "{kind}"
        );
    }
}

#[test]
fn discovery_exposes_three_api_shapes_scalars_and_pole_roles() {
    for kind in [
        "generated_pole_patch",
        "controlled_shoulder_transition",
        "tangent_junction_patch",
    ] {
        let description = crate::schema::describe_operation(kind).unwrap();
        assert_eq!(
            description["contract"]["native_capability"],
            "surface_topology_transitions_v1"
        );
        for api in ["operation", "selection_operation", "program_edit"] {
            assert_eq!(
                description["schemas"][api]["properties"]["kind"]["const"],
                kind
            );
        }
        assert!(description["schemas"]["program_edit"]["$defs"]["Scalar"].is_object());
        for role in ["poles_3", "poles_5"] {
            assert!(
                description["contract"]["vertex_roles"]
                    .as_array()
                    .unwrap()
                    .contains(&json!(role))
            );
        }
        let _: mesh_model::Operation =
            serde_json::from_value(description["contract"]["example"].clone()).unwrap();
    }
}

#[test]
fn explicitly_empty_replacement_does_not_fall_back_to_bridge_mode() {
    let document = Document::new(PolyMesh::default()).unwrap();
    let mut content = document.content().clone();
    content
        .selections
        .insert("empty".into(), crate::Selection { entities: vec![] });
    assert!(resolve_faces(&content, Some("empty")).is_err());
    assert!(resolve_faces(&content, None).unwrap().is_empty());
}
