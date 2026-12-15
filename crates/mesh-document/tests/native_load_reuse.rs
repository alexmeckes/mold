//! Native loading derives current preparation while retaining full trust checks.
use mesh_document::{
    Executor,
    local_parts::{AssetDocument, Command},
};
use mesh_model::{OperationPlan, PolyMesh};
use serde_json::{Value, json};

#[derive(Default)]
struct Reference(usize);
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "native-load-reuse-test-reference"
    }
    fn execute(&mut self, plan: &OperationPlan) -> Result<PolyMesh, String> {
        self.0 += 1;
        mesh_model::evaluate_reference(plan).map_err(|e| e.to_string())
    }
}
fn frame(x: f64) -> Value {
    json!({"translation":[x,0,0],"rotation":[[1,0,0],[0,1,0],[0,0,1]]})
}
fn command(value: Value) -> Command {
    serde_json::from_value(value).unwrap()
}
fn placement(x: f64) -> Command {
    command(json!({"command":"set_group_instances","instances":[
        {"name":"copy","group":"module","placement":{"kind":"frame","frame":frame(x)}}
    ]}))
}
fn setup() -> AssetDocument {
    let mut asset = AssetDocument::new().unwrap();
    let commands = json!([
        {"command":"define_part","name":"body","program":{"version":1,"parameters":{"width":{"value":2.,"min":1.,"max":4.}},"steps":[{"name":"body","action":{"kind":"box","size":[{"parameter":"width"},2.,2.]}}]}},
        {"command":"set_parametric","definition":{"parameters":{"count":{"value":2.,"min":0.,"max":4.}},"derived":{},"bindings":[]}},
        {"command":"set_patterns","patterns":[{"name":"copies","part":"body","base_frame":frame(0.),"pattern":{"kind":"linear","count":{"kind":"reference","name":"count"},"spacing":[{"kind":"literal","value":3.},{"kind":"literal","value":0.},{"kind":"literal","value":0.}]},"tolerance":1e-6}]},
        {"command":"set_groups","groups":[{"name":"module","origin":frame(0.),"sockets":{},"members":[{"kind":"pattern","name":"copies"}],"tolerance":1e-6}]},
        {"command":"set_group_instances","instances":[{"name":"copy","group":"module","placement":{"kind":"frame","frame":frame(0.)}}]}
    ]);
    asset
        .apply(
            0,
            "setup",
            serde_json::from_value(commands).unwrap(),
            &mut Reference::default(),
        )
        .unwrap();
    asset
}
fn resign(value: &mut Value) {
    let bytes = serde_json::to_vec(&value["payload"]).unwrap();
    let hash = bytes.iter().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
    });
    value["checksum"] = json!(format!("fnv1a64:{hash:016x}"));
}
fn rejection(value: &mut Value) -> String {
    resign(value);
    let error = AssetDocument::from_json(&serde_json::to_string(value).unwrap())
        .err()
        .expect("re-signed forgery must reject");
    let mut cause: Option<&dyn std::error::Error> = Some(&error);
    let mut messages = Vec::new();
    while let Some(error) = cause {
        messages.push(error.to_string());
        cause = error.source();
    }
    messages.join(": ")
}

#[test]
fn loaded_undo_current_first_placement_uses_current_sources_and_preserves_native() {
    let mut asset = setup();
    let before = asset.resolve_hierarchy().unwrap();
    asset
        .apply(
            1,
            "later-source-and-placement",
            vec![
                command(json!({"command":"edit_part","part":"body","commands":[
                    {"command":"set_parameters","values":{"width":3.}}
                ]})),
                placement(5.),
            ],
            &mut Reference::default(),
        )
        .unwrap();
    let after = asset.resolve_hierarchy().unwrap();
    asset.undo(2).unwrap();
    let native = asset.to_json().unwrap();
    let mut loaded = AssetDocument::from_json(&native).unwrap();
    let mut full = AssetDocument::from_json(&native).unwrap();
    assert_eq!(loaded.to_json().unwrap(), native);
    assert!(loaded.can_redo());

    // The first edit runs before any hierarchy query could warm the loader.
    let mut executor = Reference::default();
    let edit = placement(1.);
    let full_commands = vec![
        Command::SetGroups {
            groups: full.inspect().groups,
        },
        edit.clone(),
    ];
    let preview = loaded.preview(3, vec![edit.clone()], &mut executor);
    let complete = full.preview(3, full_commands.clone(), &mut executor);
    assert!(preview.valid && complete.valid);
    assert_eq!(
        serde_json::to_value(preview).unwrap(),
        serde_json::to_value(complete).unwrap()
    );
    assert_eq!(loaded.to_json().unwrap(), native, "preview remains private");
    loaded.apply(3, "move", vec![edit], &mut executor).unwrap();
    full.apply(3, "move", full_commands, &mut executor).unwrap();
    assert_eq!(
        loaded.resolve_hierarchy().unwrap(),
        full.resolve_hierarchy().unwrap()
    );
    assert_eq!(
        loaded.part("body").unwrap().mesh(),
        &before.assembly.parts["body"].mesh
    );
    assert_eq!(executor.0, 0, "placement never reconstructs source meshes");

    let mut history = AssetDocument::from_json(&native).unwrap();
    history.redo(3).unwrap();
    assert_eq!(history.resolve_hierarchy().unwrap(), after);
    history.undo(4).unwrap();
    assert_eq!(history.resolve_hierarchy().unwrap(), before);
}

#[test]
fn resigned_native_missing_and_extra_recipes_still_reject() {
    let native: Value = serde_json::from_str(&setup().to_json().unwrap()).unwrap();
    let mut missing = native.clone();
    missing["payload"]["records"][0]["recipes"] = json!([]);
    let error = rejection(&mut missing);
    assert!(error.contains("missing retained recipe"), "{error}");

    let mut extra = native;
    let recipes = extra["payload"]["records"][0]["recipes"]
        .as_array_mut()
        .unwrap();
    recipes.push(recipes[0].clone());
    let error = rejection(&mut extra);
    assert!(
        error.contains("local asset command replay mismatch"),
        "{error}"
    );
}

#[test]
fn resigned_native_parameter_and_placement_forgery_still_reject() {
    let native: Value = serde_json::from_str(&setup().to_json().unwrap()).unwrap();
    let current = native["payload"]["current"].as_u64().unwrap() as usize;
    let mut parameters = native.clone();
    parameters["payload"]["snapshots"][current]["parametric"]["parameters"]["count"]["value"] =
        json!(3.);
    let error = rejection(&mut parameters);
    assert!(error.contains("native asset bindings differ"), "{error}");

    let mut placement = native;
    // Edit the retained typed f64 representation: replacing the whole frame
    // with the request helper's integer zeros changes checksum normalization.
    placement["payload"]["snapshots"][current]["group_instances"][0]["placement"]["frame"]["translation"]
        [0] = json!(1.);
    let error = rejection(&mut placement);
    assert!(
        error.contains("local asset command replay mismatch"),
        "{error}"
    );
}
