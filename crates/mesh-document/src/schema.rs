//! Discoverable input shapes and explicit semantic contracts for API clients.
//! Schemas describe syntax; planning still checks geometry, bounds and topology.
use serde_json::{Value, json};

pub fn bundle() -> Value {
    json!({
        "schema_version": 1,
        "dialect": "https://json-schema.org/draft/2020-12/schema",
        "schemas": {
            "command": schemars::schema_for!(crate::Command),
            "operation": schemars::schema_for!(mesh_model::Operation),
            "selection_operation": schemars::schema_for!(crate::SelectionOperation),
            "program": schemars::schema_for!(crate::program::Program),
            "query": schemars::schema_for!(mesh_model::queries::Query),
            "mesh": schemars::schema_for!(mesh_model::PolyMesh),
            "revision_ref": schemars::schema_for!(crate::RevisionRef)
        },
        "contracts": contracts(),
        "semantics": {
            "validation": "Schema validity is necessary, not sufficient. Planning checks geometry, parameter relationships, precision and work budgets; configured execution and full mesh validation precede atomic publication.",
            "ids": "u64 JSON integers; use lossless parsing above 2^53. Mesh map keys are canonical unsigned decimal strings. Regeneration allocates fresh IDs; use revision-scoped refs or named outputs.",
            "program": "Ordered named outputs and count-checked semantic queries; scalar parameters are bounded affine references. No arbitrary code. 128 steps total, 64 parameters, 16 bodies.",
            "roles": "Listed face roles are operation-specific and may be empty. Actual operation plans expose output_roles, vertex_roles and edge_roles. Document outputs prefix vertex_roles with vertices. and edge_roles with edges. Use face_edges/face_vertices program queries for face-to-element conversion; arbitrary face roles do not imply corresponding vertex/edge groups.",
            "global_limits": {"vertices":100000,"faces":100000,"corners_per_face":1024,"corners_per_boundary":64,"holes_per_face":16},
            "gpu": "CPU topology planning, exact clipping and validation; configured GPU constructs final recipes. No optimization changes in this milestone."
        }
    })
}

pub fn contracts() -> Value {
    serde_json::from_str(include_str!("operation-contracts.json")).expect("checked-in contracts")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_operation_has_a_semantic_contract_and_deserializable_example() {
        let schema = serde_json::to_value(schemars::schema_for!(mesh_model::Operation)).unwrap();
        let contracts = contracts();
        let variants = schema["oneOf"].as_array().unwrap();
        assert_eq!(variants.len(), contracts.as_object().unwrap().len());
        for v in variants {
            let name = v["properties"]["kind"]["const"].as_str().unwrap();
            let c = &contracts[name];
            assert!(c["selection"].is_string(), "{name}");
            assert!(!c["constraints"].as_array().unwrap().is_empty(), "{name}");
            assert!(c["face_roles"].is_array(), "{name}");
            let op: mesh_model::Operation = serde_json::from_value(c["example"].clone())
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(serde_json::to_value(op).unwrap()["kind"], name);
        }
    }
}
