use mesh_document::*;
use mesh_model::directional_quad_shell::DirectionalQuadShellParams;
use mesh_model::variable_shell::ShellPlacement;
use mesh_model::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Default)]
struct Reference {
    calls: usize,
}
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        self.calls += 1;
        evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn sheet() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Plane { size: [4., 2.] }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn params() -> DirectionalQuadShellParams {
    DirectionalQuadShellParams {
        thickness: 0.0625000000001,
        placement: ShellPlacement::Centered,
        direction: [0., 0., 1e100],
    }
}
fn shell_command() -> Command {
    Command::ApplyToSelection {
        name: "sheet".into(),
        operation: SelectionOperation::DirectionalQuadShell { params: params() },
        output_prefix: Some("shell".into()),
    }
}
#[test]
fn named_selection_private_preview_discard_commit_replay_undo_and_native_continuation() {
    let mut d = Document::new(sheet()).unwrap();
    let mut executor = Reference::default();
    d.set_selection(
        "sheet",
        EntityKind::Face,
        d.mesh().faces.keys().map(|id| id.0).collect(),
    )
    .unwrap();
    let before = d.content().clone();
    let revision = d.revision();
    let discarded = d
        .prepare_commands("discard", vec![shell_command()], &mut executor)
        .unwrap();
    assert_ne!(discarded.preview(), &before);
    drop(discarded);
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
    let preview = d
        .prepare_commands("shell", vec![shell_command()], &mut executor)
        .unwrap();
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
    let expected = preview.preview().clone();
    d.commit(preview).unwrap();
    assert_eq!(d.content(), &expected);
    assert_eq!(d.resolve_faces("shell.front").unwrap().len(), 1);
    assert_eq!(d.resolve_faces("shell.rim").unwrap().len(), 4);
    let calls = executor.calls;
    let receipt = d
        .apply_commands("shell", vec![shell_command()], &mut executor)
        .unwrap();
    assert!(receipt.replayed);
    assert_eq!(executor.calls, calls);
    let after = d.content().clone();
    d.undo().unwrap();
    assert_eq!(d.content(), &before);
    d.redo().unwrap();
    assert_eq!(d.content(), &after);
    let serialized = d.to_json().unwrap();
    assert!(serialized.contains("modeling_composition_v1"));
    let mut loaded = Document::from_json(&serialized).unwrap();
    assert_eq!(loaded.content(), d.content());
    loaded.undo().unwrap();
    assert_eq!(loaded.content(), &before);
    loaded
        .apply_commands("continue-after-load", vec![shell_command()], &mut executor)
        .unwrap();
    // IDs stay monotonic after undo; compare independent coordinates and counts.
    assert_eq!(loaded.mesh().faces.len(), 6);
    assert_eq!(positions(loaded.mesh()), positions(&after.mesh));
    validate(loaded.mesh()).unwrap();
}
fn positions(mesh: &PolyMesh) -> Vec<[u32; 3]> {
    let mut p = mesh
        .vertices
        .values()
        .map(|x| x.map(f32::to_bits))
        .collect::<Vec<_>>();
    p.sort();
    p
}
fn definition() -> Value {
    json!({"version":1,"parameters":{
        "thickness":{"value":0.0625000000001,"min":0.03125,"max":0.25},
        "axis":{"value":1e100,"min":-1e101,"max":1e101},
        "width":{"value":4,"min":2,"max":8}
    },"steps":[
        {"name":"sheet","action":{"kind":"plane","size":[{"parameter":"width"},2]}},
        {"name":"shell","action":{"kind":"edit","target":{
            "source":{"kind":"output","step":"sheet","role":"faces"},
            "entity_kind":"face","min_count":1,"max_count":1},
            "operation":{"kind":"directional_quad_shell","params":{
                "thickness":{"parameter":"thickness"},"placement":"centered","direction":[0,0,{"parameter":"axis"}]
            }}
        }}
    ]})
}
fn define(value: Value) -> Command {
    Command::DefineProgram {
        program: serde_json::from_value(value).unwrap(),
    }
}
fn change(thickness: f64, width: f64, axis: f64) -> Command {
    Command::SetParameters {
        values: BTreeMap::from([
            ("thickness".into(), thickness),
            ("width".into(), width),
            ("axis".into(), axis),
        ]),
    }
}
#[test]
fn scalar_program_preserves_f64_regenerates_named_outputs_and_continues_after_native_reload() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let mut executor = Reference::default();
    d.apply_commands("define", vec![define(definition())], &mut executor)
        .unwrap();
    let state = d.content().program.as_ref().unwrap();
    assert_eq!(
        state.definition.parameters["thickness"].value,
        0.0625000000001
    );
    assert_ne!(
        state.definition.parameters["thickness"].value,
        f64::from(0.0625000000001_f64 as f32)
    );
    assert_eq!(state.definition.parameters["axis"].value, 1e100);
    let initial = d.content().clone();
    let old = d.content().outputs["shell.vertices.back"].clone();
    let c = change(0.1250000000001, 6., 1e99);
    let private = d
        .prepare_commands("regenerate", vec![c.clone()], &mut executor)
        .unwrap();
    assert_eq!(d.content(), &initial);
    d.commit(private).unwrap();
    assert_ne!(d.content().outputs["shell.vertices.back"], old);
    for p in d.mesh().vertices.values() {
        assert_eq!(p[0].abs(), 3.);
        assert!((p[2].abs() - 0.0625).abs() < 1e-7);
    }
    let calls = executor.calls;
    assert!(
        d.apply_commands("regenerate", vec![c], &mut executor)
            .unwrap()
            .replayed
    );
    assert_eq!(executor.calls, calls);
    let good = d.content().clone();
    let revision = d.revision();
    for (id, axis) in [("zero", 0.), ("opposed", -1e100)] {
        assert!(
            d.apply_commands(id, vec![change(0.125, 6., axis)], &mut executor)
                .is_err()
        );
        assert_eq!(d.content(), &good);
        assert_eq!(d.revision(), revision);
    }
    d.undo().unwrap();
    assert_eq!(d.content(), &initial);
    d.redo().unwrap();
    assert_eq!(d.content(), &good);
    let mut loaded = Document::from_json(&d.to_json().unwrap()).unwrap();
    assert_eq!(loaded.content(), d.content());
    let change = change(0.1875000000001, 8., 1e98);
    loaded
        .apply_commands("native-continue", vec![change.clone()], &mut executor)
        .unwrap();
    d.apply_commands("native-continue", vec![change], &mut executor)
        .unwrap();
    assert_eq!(loaded.content(), d.content());
    assert_eq!(
        loaded
            .content()
            .program
            .as_ref()
            .unwrap()
            .definition
            .parameters["thickness"]
            .value,
        0.1875000000001
    );
}
#[test]
fn wrong_kind_selection_and_program_targets_reject_atomically() {
    let mut d = Document::new(sheet()).unwrap();
    let mut executor = Reference::default();
    let vertex = *d.mesh().vertices.keys().next().unwrap();
    d.set_selection("sheet", EntityKind::Vertex, vec![vertex.0])
        .unwrap();
    let before = d.content().clone();
    let revision = d.revision();
    assert!(
        d.apply_commands("wrong-kind", vec![shell_command()], &mut executor)
            .is_err()
    );
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
    for kind in ["vertex", "edge"] {
        let mut p = definition();
        p["steps"][1]["action"]["target"]["entity_kind"] = json!(kind);
        let mut d = Document::new(PolyMesh::default()).unwrap();
        let before = d.content().clone();
        assert!(
            d.apply_commands("bad-program", vec![define(p)], &mut executor)
                .is_err()
        );
        assert_eq!(d.content(), &before);
    }
}
