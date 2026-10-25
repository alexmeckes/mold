use super::*;
use crate::{Command, Document, Executor, SelectionOperation};
use mesh_model::{OperationPlan, PolyMesh, evaluate_reference};
use serde_json::{Value, json};
fn positions(mesh: &PolyMesh) -> Vec<[u32; 3]> {
    let mut points = mesh
        .vertices
        .values()
        .map(|p| p.map(f32::to_bits))
        .collect::<Vec<_>>();
    points.sort();
    points
}
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-reference"
    }
    fn execute(&mut self, plan: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        evaluate_reference(plan).map_err(|e| e.to_string())
    }
}
pub(crate) fn params() -> Value {
    json!({"boundary_anchor":[0,0,0],"anchor_tolerance":0.001,"rows":[{"start_station":1,"directions":[[0,1,0],[0,1,0]],"spacing":[[0.95,0.95],[0.95,0.95]],"slope_falloff":0.5}],"max_displacement":0.4,"max_distance":0.5,"max_boundary_angle_radians":0.3,"allow_sheet_boundary":true})
}
pub(crate) fn variant_program() -> Program {
    let mut p = params();
    p["rows"][0]["spacing"][1][0] = json!({"parameter":"spacing"});
    serde_json::from_value(json!({"version":1,"parameters":{"spacing":{"value":0.95,"min":0.01,"max":2}},"steps":[
        {"name":"source","action":{"kind":"game_surface","surface":{"kind":"grid","size":[4,4],"divisions":[4,4]},"origin":[2,2,0],"material":7}},
        {"name":"rows","action":{"kind":"edit","target":{"source":{"kind":"output","step":"source","role":"faces"},"entity_kind":"face","min_count":16,"max_count":16},"operation":{"kind":"boundary_blending_rows","pins":{"source":{"kind":"query","query":{"kind":"vertex_bounds","min":[3,2,0],"max":[3,2,0]}},"entity_kind":"vertex","min_count":1,"max_count":1},"params":p}}}
    ]})).unwrap()
}
#[test]
fn row_program_preview_replay_regenerate_native_and_atomic_rejection() {
    let mut doc = Document::new(PolyMesh::default()).unwrap();
    let mut authored = serde_json::to_value(variant_program()).unwrap();
    authored["parameters"]["spacing"]["value"] = json!(0.950000000000123_f64);
    authored["steps"][1]["action"]["operation"]["params"]["rows"][0]["slope_falloff"] =
        json!(0.500000000000009_f64);
    let command = Command::DefineProgram {
        program: serde_json::from_value(authored).unwrap(),
    };
    let before = doc.content().clone();
    let prepared = doc
        .prepare_commands("row", vec![command.clone()], &mut Reference)
        .unwrap();
    assert_eq!(&before, doc.content());
    let preview = prepared.preview().clone();
    doc.commit(prepared).unwrap();
    assert_eq!(&preview, doc.content());
    assert!(
        doc.apply_commands("row", vec![command], &mut Reference)
            .unwrap()
            .replayed
    );
    let mut reopened = Document::from_json(&doc.to_json().unwrap()).unwrap();
    for d in [&mut doc, &mut reopened] {
        d.apply_commands(
            "change",
            vec![Command::SetParameters {
                values: [("spacing".into(), 0.855)].into(),
            }],
            &mut Reference,
        )
        .unwrap();
    }
    assert_eq!(doc.content(), reopened.content());
    assert_ne!(positions(doc.mesh()), positions(&preview.mesh));
    let changed = doc.content().clone();
    doc.undo().unwrap();
    assert_eq!(doc.content(), &preview);
    doc.redo().unwrap();
    assert_eq!(doc.content(), &changed);
    let snapshot = doc.to_json().unwrap();
    assert!(
        doc.apply_commands(
            "bad",
            vec![Command::SetParameters {
                values: [("spacing".into(), 1.9)].into()
            }],
            &mut Reference
        )
        .is_err()
    );
    let mut prior: Value = serde_json::from_str(&snapshot).unwrap();
    let mut after: Value = serde_json::from_str(&doc.to_json().unwrap()).unwrap();
    // Upstream regeneration may reserve IDs; authored state and ledgers stay atomic.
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
    assert!(
        after_id >= prior_id,
        "failed regeneration rewound allocator"
    );
    assert!(
        after["payload"] == prior["payload"],
        "failed regeneration changed authored native payload"
    );
    Document::from_json(&doc.to_json().unwrap()).unwrap();
}
#[test]
fn named_selection_and_direct_apis_agree() {
    let mut p = variant_program();
    let step = p.steps.pop().unwrap();
    let crate::program::Action::Edit { target, operation } = step.action else {
        unreachable!()
    };
    let Edit::BoundaryBlendingRows { params, pins } = operation else {
        unreachable!()
    };
    let mut doc = Document::new(PolyMesh::default()).unwrap();
    doc.apply_commands(
        "source",
        vec![
            Command::DefineProgram { program: p.clone() },
            Command::BakeProgram {},
        ],
        &mut Reference,
    )
    .unwrap();
    let selected = target.resolve(doc.content(), "rows").unwrap();
    let pinned = pins.unwrap().resolve(doc.content(), "rows").unwrap();
    let params = compile_rows(&params, &p).unwrap();
    let faces = selected
        .entities
        .iter()
        .map(|e| match e {
            crate::EntityRef::Face(v) => *v,
            _ => unreachable!(),
        })
        .collect::<Vec<_>>();
    let pins = pinned
        .entities
        .iter()
        .map(|e| match e {
            crate::EntityRef::Vertex(v) => *v,
            _ => unreachable!(),
        })
        .collect::<Vec<_>>();
    let expected = mesh_model::boundary_blending_rows::build(doc.mesh(), &faces, &pins, &params)
        .unwrap()
        .topology;
    doc.apply_commands(
        "named",
        vec![
            Command::SetSelection {
                name: "patch".into(),
                selection: selected,
            },
            Command::SetSelection {
                name: "pins".into(),
                selection: pinned,
            },
            Command::ApplyToSelection {
                name: "patch".into(),
                operation: SelectionOperation::BoundaryBlendingRows {
                    pins: Some("pins".into()),
                    params: Box::new(params),
                },
                output_prefix: Some("rows".into()),
            },
        ],
        &mut Reference,
    )
    .unwrap();
    assert_eq!(doc.mesh(), &expected);
}
#[test]
fn scalars_targets_strict_schema_and_discovery() {
    let program = variant_program();
    let precise = 0.950000000000123;
    let mut value = params();
    value["rows"][0]["spacing"][1][0] = json!(precise);
    let compiled = compile_rows(&serde_json::from_value(value).unwrap(), &program).unwrap();
    assert_eq!(compiled.rows[0].spacing[1][0], precise);
    let expression = json!({"parameter":"spacing","scale":0.75,"offset":0.025000000000321});
    let mut expressions = params();
    expressions["rows"][0]["slope_falloff"] = expression.clone();
    expressions["rows"][0]["spacing"][0][1] = expression.clone();
    expressions["rows"][0]["spacing"][1][0] = expression;
    let exact = 0.95_f64 * 0.75 + 0.025000000000321;
    let compiled = compile_rows(&serde_json::from_value(expressions).unwrap(), &program).unwrap();
    assert_eq!(compiled.rows[0].slope_falloff, exact);
    assert_eq!(compiled.rows[0].spacing[0][1], exact);
    assert_eq!(compiled.rows[0].spacing[1][0], exact);
    assert_ne!(exact, f64::from(exact as f32));
    for field in [
        "max_displacement",
        "max_distance",
        "max_boundary_angle_radians",
        "anchor_tolerance",
    ] {
        let mut value = params();
        value[field] = json!({"parameter":"spacing","scale":0.75,"offset":0.025000000000321});
        let compiled = serde_json::to_value(
            compile_rows(&serde_json::from_value(value).unwrap(), &program).unwrap(),
        )
        .unwrap();
        assert_eq!(
            compiled[field].as_f64().unwrap(),
            0.95 * 0.75 + 0.025000000000321
        );
    }
    for (key, count) in [("target", 65), ("pins", 82)] {
        let mut bad = serde_json::to_value(&program).unwrap();
        let step = &mut bad["steps"][1]["action"];
        if key == "target" {
            step["target"]["max_count"] = json!(count)
        } else {
            step["operation"]["pins"]["max_count"] = json!(count)
        }
        assert!(
            serde_json::from_value::<Program>(bad)
                .unwrap()
                .validate()
                .is_err()
        );
    }
    for (target_name, field, value) in [
        ("target", "min_count", json!(0)),
        ("target", "entity_kind", json!("vertex")),
        ("pins", "min_count", json!(0)),
        ("pins", "entity_kind", json!("face")),
    ] {
        let mut bad = serde_json::to_value(&program).unwrap();
        let action = &mut bad["steps"][1]["action"];
        if target_name == "target" {
            action["target"][field] = value;
        } else {
            action["operation"]["pins"][field] = value;
        }
        assert!(
            serde_json::from_value::<Program>(bad)
                .unwrap()
                .validate()
                .is_err()
        );
    }
    let mut bad = params();
    bad["rows"][0]["unexpected"] = json!(true);
    assert!(serde_json::from_value::<rows::Params>(bad).is_err());
    let description = crate::schema::describe_operation("boundary_blending_rows").unwrap();
    assert_eq!(
        description["contract"]["native_capability"],
        "dimensional_junction_modeling_v1"
    );
    for api in ["operation", "selection_operation", "program_edit"] {
        assert_eq!(
            description["schemas"][api]["properties"]["kind"]["const"],
            "boundary_blending_rows"
        );
    }
    assert!(description["schemas"]["program_edit"]["$defs"]["Scalar"].is_object());
}

pub(crate) fn junction_params() -> Value {
    let mut value = crate::program_profile_junction::tests::params();
    value.as_object_mut().unwrap().remove("position_guides");
    for incoming in value["incoming"].as_array_mut().unwrap() {
        incoming["width"] = json!(1.6);
        incoming["depth"] = json!(0.35);
        incoming["shoulder_radius"] = json!(0.25);
        incoming["blend_length"] = json!(2.);
    }
    value
}
pub(crate) fn junction_variant_program() -> Program {
    let mut value =
        serde_json::to_value(crate::program_profile_junction::tests::variant_program()).unwrap();
    value["steps"][1]["action"]["operation"] =
        json!({"kind":"dimensional_profile_junction","params":junction_params()});
    serde_json::from_value(value).unwrap()
}
#[test]
fn dimensional_scalars_targets_and_discovery() {
    let program = junction_variant_program();
    program.validate().unwrap();
    let mut value = junction_params();
    let scalar = json!({"parameter":"control","scale":0.75,"offset":0.025000000000321});
    for incoming in value["incoming"].as_array_mut().unwrap() {
        for field in ["width", "depth", "shoulder_radius", "blend_length"] {
            incoming[field] = scalar.clone();
        }
    }
    for field in ["boundary_anchor", "center_anchor", "radial_anchor"] {
        value[field] = json!([scalar, scalar, scalar]);
    }
    for field in [
        "max_motion",
        "tolerance",
        "anchor_tolerance",
        "max_distance",
    ] {
        value[field] = scalar.clone();
    }
    let result = compile_junction(&serde_json::from_value(value).unwrap(), &program).unwrap();
    let exact = 0.100000000000123_f64 * 0.75 + 0.025000000000321;
    assert_eq!(result.boundary_anchor, [exact; 3]);
    assert_eq!(result.center_anchor, [exact; 3]);
    assert_eq!(result.radial_anchor, [exact; 3]);
    for incoming in result.incoming {
        for actual in [
            incoming.width,
            incoming.depth,
            incoming.shoulder_radius,
            incoming.blend_length,
        ] {
            assert_eq!(actual, exact);
            assert_ne!(actual, f64::from(actual as f32));
        }
    }
    for actual in [
        result.max_motion,
        result.tolerance,
        result.anchor_tolerance,
        result.max_distance,
    ] {
        assert_eq!(actual, exact);
    }
    for (field, value) in [
        ("min_count", json!(0)),
        ("max_count", json!(257)),
        ("entity_kind", json!("vertex")),
    ] {
        let mut bad = serde_json::to_value(&program).unwrap();
        bad["steps"][1]["action"]["target"][field] = value;
        assert!(
            serde_json::from_value::<Program>(bad)
                .unwrap()
                .validate()
                .is_err()
        );
    }
    let description = crate::schema::describe_operation("dimensional_profile_junction").unwrap();
    assert_eq!(
        description["contract"]["native_capability"],
        "dimensional_junction_modeling_v1"
    );
    for api in ["operation", "selection_operation", "program_edit"] {
        assert_eq!(
            description["schemas"][api]["properties"]["kind"]["const"],
            "dimensional_profile_junction"
        );
    }
}

#[test]
fn dimensional_y_eight_meaningful_edits_and_representative_native_recovery() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../mesh-model/tests/fixtures/dimensional-junction-y.json"
    ))
    .unwrap();
    let source: PolyMesh = serde_json::from_value(fixture["source"].clone()).unwrap();
    let selected: Vec<mesh_model::FaceId> =
        serde_json::from_value(fixture["faces"].clone()).unwrap();
    let boundary: Vec<mesh_model::VertexId> =
        serde_json::from_value(fixture["source_rings"][7].clone()).unwrap();
    let mut params = fixture["params"].clone();
    let dimensions = [
        ("width", 1.600000000000123_f64),
        ("depth", 0.350000000000009),
        ("shoulder_radius", 0.250000000000007),
        ("blend_length", 2.000000000000013),
    ];
    for incoming in params["incoming"].as_array_mut().unwrap() {
        for (name, _) in dimensions {
            incoming[name] = json!({"parameter":name});
        }
    }
    let parameters = dimensions
        .into_iter()
        .map(|(name, value)| {
            (
                name.to_string(),
                json!({"value":value,"min":0.001,"max":4.}),
            )
        })
        .collect::<serde_json::Map<_, _>>();
    let program: Program = serde_json::from_value(json!({"version":1,"parameters":parameters,"steps":[
        {"name":"junction","action":{"kind":"edit","target":{
            "source":{"kind":"union","targets":[
                {"source":{"kind":"query","query":{"kind":"material","material":3}},"entity_kind":"face","min_count":219,"max_count":219},
                {"source":{"kind":"query","query":{"kind":"material","material":77}},"entity_kind":"face","min_count":21,"max_count":21}]},
            "entity_kind":"face","min_count":240,"max_count":240},
            "operation":{"kind":"dimensional_profile_junction","params":params}}}
    ]})).unwrap();
    let crate::program::Action::Edit { target, operation } = &program.steps[0].action else {
        unreachable!()
    };
    let Edit::DimensionalProfileJunction { params } = operation else {
        unreachable!()
    };
    let numeric = compile_junction(params, &program).unwrap();
    let expected = mesh_model::dimensional_profile_junction::build(&source, &selected, &numeric)
        .unwrap()
        .topology;
    let mut named = Document::new(source.clone()).unwrap();
    let selection = target.resolve(named.content(), "junction").unwrap();
    named
        .apply_commands(
            "named-dimensional",
            vec![
                Command::SetSelection {
                    name: "full_profile".into(),
                    selection,
                },
                Command::ApplyToSelection {
                    name: "full_profile".into(),
                    operation: SelectionOperation::DimensionalProfileJunction {
                        params: Box::new(numeric),
                    },
                    output_prefix: Some("junction".into()),
                },
            ],
            &mut Reference,
        )
        .unwrap();
    assert_eq!(named.mesh(), &expected);
    eprintln!(
        "dimensional Y: direct model and named selection agree; checking program preview/replay"
    );
    let command = Command::DefineProgram { program };
    let mut doc = Document::new(source.clone()).unwrap();
    let original = doc.content().clone();
    let prepared = doc
        .prepare_commands("dimensional-y", vec![command.clone()], &mut Reference)
        .unwrap();
    assert_eq!(doc.content(), &original);
    let preview = prepared.preview().clone();
    doc.commit(prepared).unwrap();
    assert_eq!(doc.content(), &preview);
    assert_eq!(doc.mesh(), &expected);
    assert!(
        doc.apply_commands("dimensional-y", vec![command], &mut Reference)
            .unwrap()
            .replayed
    );
    let assert_frozen = |mesh: &PolyMesh| {
        for &v in &boundary {
            assert_eq!(mesh.vertices[&v], source.vertices[&v]);
        }
        for (&id, face) in &source.faces {
            if !selected.contains(&id) {
                assert_eq!(mesh.faces[&id], *face);
                assert_eq!(
                    mesh.game_attributes.uv1.get(&id),
                    source.game_attributes.uv1.get(&id)
                );
                assert_eq!(
                    mesh.game_attributes.colors.get(&id),
                    source.game_attributes.colors.get(&id)
                );
                for v in &face.vertices {
                    assert_eq!(mesh.vertices[v], source.vertices[v]);
                }
            }
        }
    };
    assert_frozen(doc.mesh());
    let retained_controls = selected
        .iter()
        .flat_map(|id| source.faces[id].vertices.iter().copied())
        .filter(|v| !boundary.contains(v) && preview.mesh.vertices.contains_key(v))
        .collect::<std::collections::BTreeSet<_>>();
    assert!(!retained_controls.is_empty());
    eprintln!("dimensional Y: preserving exact frozen fields and opening precise native baseline");
    let saved = doc.to_json().unwrap();
    let mut edited = Document::from_json(&saved).unwrap();
    assert_eq!(doc.content(), edited.content());
    let mut checked_edits = 0;
    let mut recovered_representative = false;
    for (name, value) in dimensions {
        for factor in [0.9, 1.1] {
            let request_id = format!("meaningful-{name}-{factor}");
            let command = Command::SetParameters {
                values: [(name.into(), value * factor)].into(),
            };
            edited
                .apply_commands(&request_id, vec![command.clone()], &mut Reference)
                .unwrap();
            assert_ne!(
                positions(edited.mesh()),
                positions(&preview.mesh),
                "{name} factor {factor}"
            );
            let largest_retained_movement = retained_controls
                .iter()
                .map(|v| {
                    (0..3)
                        .map(|k| {
                            let difference = f64::from(edited.mesh().vertices[v][k])
                                - f64::from(preview.mesh.vertices[v][k]);
                            difference * difference
                        })
                        .sum::<f64>()
                        .sqrt()
                })
                .fold(0., f64::max);
            assert!(
                largest_retained_movement > 0.001,
                "{name} factor {factor} moved retained dimension controls only {largest_retained_movement}"
            );
            eprintln!(
                "dimensional Y: {name} factor {factor}, largest retained movement {largest_retained_movement}"
            );
            assert_frozen(edited.mesh());
            checked_edits += 1;
            if !recovered_representative {
                eprintln!(
                    "dimensional Y: checking representative native replay, continuation and undo/redo"
                );
                let changed = edited.content().clone();
                let mut recovered = Document::from_json(&edited.to_json().unwrap()).unwrap();
                assert_eq!(recovered.content(), &changed);
                assert!(
                    recovered
                        .apply_commands(&request_id, vec![command], &mut Reference)
                        .unwrap()
                        .replayed
                );
                edited.undo().unwrap();
                assert_eq!(edited.content(), &preview);
                edited.redo().unwrap();
                assert_eq!(edited.content(), &changed);
                let continuation = Command::SetParameters {
                    values: [(name.into(), value * 1.1)].into(),
                };
                for candidate in [&mut edited, &mut recovered] {
                    candidate
                        .apply_commands(
                            "native-continuation",
                            vec![continuation.clone()],
                            &mut Reference,
                        )
                        .unwrap();
                }
                assert_eq!(edited.content(), recovered.content());
                edited.undo().unwrap();
                edited.undo().unwrap();
                recovered_representative = true;
            } else {
                edited.undo().unwrap();
            }
            assert_eq!(edited.content(), &preview);
        }
    }
    assert_eq!(checked_edits, 8);
    assert!(recovered_representative);
    eprintln!(
        "dimensional Y: all eight meaningful edits and representative recovery passed; checking atomic rejection"
    );
    let before = doc.content().clone();
    let revision = doc.revision();
    assert!(
        doc.apply_commands(
            "invalid-width",
            vec![Command::SetParameters {
                values: [("width".into(), 0.01)].into(),
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(doc.content(), &before);
    assert_eq!(doc.revision(), revision);
    Document::from_json(&doc.to_json().unwrap()).unwrap();
}

#[test]
fn curved_dimensional_constants_survive_scalar_compile_and_all_api_shapes() {
    let program = junction_variant_program();
    let mut value = junction_params();
    let background = json!({"mesh":PolyMesh::default(),"faces":[],"max_distance":1.25});
    let bands = json!({"spans":[[0,1],[1,2],[2,4],[4,5],[5,9],[9,10],[10,12],[12,13],[13,14]]});
    value["background"] = background.clone();
    value["background_normal"] = json!("area_weighted_geometric");
    value["background_mapping"] = json!("normal_offset");
    for incoming in value["incoming"].as_array_mut().unwrap() {
        incoming["bands"] = bands.clone();
    }
    let generic: junction::Params<Scalar> = serde_json::from_value(value.clone()).unwrap();
    let compiled = compile_junction(&generic, &program).unwrap();
    assert_eq!(compiled.background, generic.background);
    assert_eq!(compiled.background_normal, generic.background_normal);
    assert_eq!(compiled.background_mapping, generic.background_mapping);
    for (actual, authored) in compiled.incoming.iter().zip(&generic.incoming) {
        assert_eq!(actual.bands, authored.bands);
    }
    let direct: mesh_model::Operation = serde_json::from_value(json!({
        "kind":"dimensional_profile_junction","parameters":{"faces":[],"params":value}
    }))
    .unwrap();
    let selection: SelectionOperation = serde_json::from_value(json!({
        "kind":"dimensional_profile_junction","params":value
    }))
    .unwrap();
    let edit: Edit = serde_json::from_value(json!({
        "kind":"dimensional_profile_junction","params":value
    }))
    .unwrap();
    for serialized in [
        serde_json::to_value(direct).unwrap()["parameters"]["params"].clone(),
        serde_json::to_value(selection).unwrap()["params"].clone(),
        serde_json::to_value(edit).unwrap()["params"].clone(),
    ] {
        assert_eq!(serialized["background"], background);
        assert_eq!(serialized["background_normal"], "area_weighted_geometric");
        assert_eq!(serialized["background_mapping"], "normal_offset");
        assert_eq!(serialized["incoming"][0]["bands"], bands);
    }
    let mut malformed = value;
    malformed["incoming"][0]["bands"]["spans"] = json!([[0, 1]]);
    assert!(serde_json::from_value::<junction::Params>(malformed).is_err());
}

#[test]
fn curved_dimensional_discovery_includes_reference_bands_and_normal_policy() {
    let description = crate::schema::describe_operation("dimensional_profile_junction").unwrap();
    for api in ["operation", "selection_operation", "program_edit"] {
        let schema = &description["schemas"][api];
        let serialized = serde_json::to_string(schema).unwrap();
        for field in [
            "background",
            "background_normal",
            "background_mapping",
            "bands",
            "spans",
        ] {
            assert!(
                serialized.contains(&format!("\"{field}\"")),
                "{api}: {field}"
            );
        }
        assert!(serialized.contains("hit_triangle"), "{api}");
        assert!(serialized.contains("area_weighted_geometric"), "{api}");
        assert!(serialized.contains("normal_offset"), "{api}");
        assert!(serialized.contains("nearest"), "{api}");
    }
    let contract = description["contract"]["constraints"].to_string();
    assert!(contract.contains("curved_dimensional_sections_v1"));
    assert!(contract.contains("spans[2][0]"));
    assert!(contract.contains("spans[6][1]"));
}

/// Test-only transport of an exact model fixture, including all mesh attributes.
#[test]
#[ignore = "explicit positive fixture export; requires input/output environment paths"]
fn export_positive_dimensional_source_native() {
    use std::io::Write;
    use std::path::PathBuf;

    let input = PathBuf::from(
        std::env::var_os("MESH_DIMENSIONAL_POSITIVE_INPUT")
            .expect("set MESH_DIMENSIONAL_POSITIVE_INPUT to fixture JSON"),
    );
    let output = PathBuf::from(
        std::env::var_os("MESH_DIMENSIONAL_POSITIVE_NATIVE")
            .expect("set MESH_DIMENSIONAL_POSITIVE_NATIVE to a new artifacts/local file"),
    );
    assert!(output.is_absolute(), "output path must be absolute");
    let local = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../artifacts/local")
        .canonicalize()
        .expect("artifacts/local must exist");
    let parent = output
        .parent()
        .expect("output needs a parent")
        .canonicalize()
        .expect("output parent must already exist");
    assert!(
        parent.starts_with(&local),
        "output parent must resolve beneath artifacts/local"
    );
    let output = parent.join(output.file_name().expect("output needs a file name"));
    let fixture: Value = serde_json::from_slice(&std::fs::read(input).unwrap()).unwrap();
    let source: PolyMesh = serde_json::from_value(
        fixture
            .get("source")
            .expect("fixture must have a source mesh")
            .clone(),
    )
    .unwrap();
    let doc = Document::new(source.clone()).unwrap();
    let serialized = doc.to_json().unwrap();
    let recovered = Document::from_json(&serialized).unwrap();
    assert_eq!(
        recovered.mesh(),
        &source,
        "native source/fields must be exact"
    );
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)
        .expect("native output must not already exist");
    file.write_all(serialized.as_bytes()).unwrap();
}
