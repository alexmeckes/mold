//! Regression for constructor actions discovered during bounded asset trials.
use mesh_document::{Command, Document, Executor, program, schema};
use mesh_model::{OperationPlan, PolyMesh, evaluate_reference};
use serde_json::{Value, json};

struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "asset-trial-discovery-reference"
    }
    fn execute(&mut self, plan: &OperationPlan) -> Result<PolyMesh, String> {
        evaluate_reference(plan).map_err(|error| error.to_string())
    }
}

fn check_local_references(node: &Value, root: &Value) {
    match node {
        Value::Object(fields) => {
            if let Some(reference) = fields.get("$ref").and_then(Value::as_str) {
                assert!(reference.starts_with("#/"), "unexpected ref {reference}");
                assert!(
                    root.pointer(&reference[1..]).is_some(),
                    "missing {reference}"
                );
            }
            for value in fields.values() {
                check_local_references(value, root);
            }
        }
        Value::Array(values) => {
            for value in values {
                check_local_references(value, root);
            }
        }
        _ => {}
    }
}

#[test]
fn profile_and_game_surface_discover_complete_constructor_actions() {
    for (name, face_count) in [("profile", 1), ("game_surface", 6)] {
        let description = schema::describe_operation(name).unwrap();
        assert_eq!(description["contract"]["scope"], "program_action_only");
        assert_eq!(description["contract"]["requires_ordinary_session"], true);
        for form in ["operation", "selection_operation", "program_edit"] {
            assert!(description["schemas"][form].is_null(), "{name} {form}");
        }
        let action_schema = &description["schemas"]["program_action"];
        assert!(action_schema.is_object());
        assert_eq!(action_schema["properties"]["kind"]["const"], name);
        check_local_references(action_schema, action_schema);
        let example = description["examples"]["program_action"].clone();
        assert_eq!(example, description["contract"]["example"]);
        let _: program::Action = serde_json::from_value(example.clone()).unwrap();
        let mut invalid = example.clone();
        invalid["unexpected"] = json!(true);
        assert!(serde_json::from_value::<program::Action>(invalid).is_err());
        let definition: program::Program = serde_json::from_value(json!({
            "version":1,"parameters":{},"steps":[{"name":"part","action":example}]
        }))
        .unwrap();
        definition.validate().unwrap();
        let mut document = Document::new(PolyMesh::default()).unwrap();
        document
            .apply_commands(
                "constructor",
                vec![Command::DefineProgram {
                    program: definition,
                }],
                &mut Reference,
            )
            .unwrap();
        assert_eq!(
            document.resolve_faces("$part.faces").unwrap().len(),
            face_count
        );
        assert!(document.output("part.vertices.created").is_some());
        assert!(document.output("part.edges.boundary").is_some());
        if name == "game_surface" {
            assert!(document.output("part.vertices.border").is_some());
        }
    }
}
