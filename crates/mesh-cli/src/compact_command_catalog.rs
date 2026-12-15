//! Lazy typed command membership and compact fields only. Full JSON schemas are temporary.
use crate::{
    Result,
    protocol::{CommandScope, Request},
};
use serde::Serialize;
use serde_json::Value;
#[cfg(test)]
use serde_json::json;
use std::{collections::BTreeMap, sync::OnceLock};

#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Field {
    name: String,
    required: bool,
    #[serde(rename = "type")]
    type_label: String,
}
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Entry {
    pub fields: Vec<Field>,
    pub field_count: usize,
}
type Catalog = BTreeMap<String, Entry>;
static TOP_LEVEL: OnceLock<std::result::Result<Catalog, String>> = OnceLock::new();
static ASSET_TRANSACTION: OnceLock<std::result::Result<Catalog, String>> = OnceLock::new();
static TRANSACTION: OnceLock<std::result::Result<Catalog, String>> = OnceLock::new();

fn type_label(schema: &Value) -> String {
    if let Some(reference) = schema["$ref"].as_str() {
        return reference
            .rsplit('/')
            .next()
            .unwrap_or("named type")
            .to_owned();
    }
    if let Some(value) = schema.get("const") {
        return format!("literal {value}");
    }
    if let Some(values) = schema["enum"].as_array() {
        return format!(
            "enum {}",
            values
                .iter()
                .map(Value::to_string)
                .collect::<Vec<_>>()
                .join(" | ")
        );
    }
    for union in ["anyOf", "oneOf"] {
        if let Some(options) = schema[union].as_array() {
            return options
                .iter()
                .map(type_label)
                .collect::<Vec<_>>()
                .join(" | ");
        }
    }
    if schema["type"] == "array" {
        return format!("array<{}>", type_label(&schema["items"]));
    }
    if schema["type"] == "object" {
        return match schema.get("additionalProperties") {
            Some(value) if value.is_object() => format!("map<string, {}>", type_label(value)),
            _ => "object (see full description)".into(),
        };
    }
    if let Some(kind) = schema["type"].as_str() {
        return match schema["format"].as_str() {
            Some(format) => format!("{kind} ({format})"),
            None => kind.to_owned(),
        };
    }
    if let Some(types) = schema["type"].as_array() {
        return types
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(" | ");
    }
    "typed value (see full description)".into()
}

fn entry(request: &Value) -> std::result::Result<Entry, String> {
    let properties = request["properties"]
        .as_object()
        .ok_or("typed command variant lacks properties")?;
    let required = request["required"].as_array();
    let fields = properties
        .iter()
        .take(64)
        .map(|(name, schema)| {
            let mut label = type_label(schema);
            if label.len() > 256 {
                label = label.chars().take(240).collect::<String>() + " (see full)";
            }
            Field {
                name: name.clone(),
                required: required.is_some_and(|r| r.iter().any(|v| v == name)),
                type_label: label,
            }
        })
        .collect();
    Ok(Entry {
        fields,
        field_count: properties.len(),
    })
}
fn build<T: schemars::JsonSchema>() -> std::result::Result<Catalog, String> {
    let schema = serde_json::to_value(schemars::schema_for!(T)).map_err(|e| e.to_string())?;
    let variants = schema["oneOf"]
        .as_array()
        .ok_or("typed command schema lacks variants")?;
    let mut catalog = Catalog::new();
    for variant in variants {
        if let Some(name) = variant["properties"]["command"]["const"].as_str() {
            // Preserve the old oneOf.find() rule if a typed schema repeats a tag.
            if !catalog.contains_key(name) {
                catalog.insert(name.to_owned(), entry(variant)?);
            }
        }
    }
    // Drop the entire schema and definitions; only bounded summaries survive.
    Ok(catalog)
}
fn catalog(scope: CommandScope) -> Result<&'static Catalog> {
    let value = match scope {
        CommandScope::TopLevel => TOP_LEVEL.get_or_init(build::<Request>),
        CommandScope::Transaction => TRANSACTION.get_or_init(build::<mesh_document::Command>),
        CommandScope::AssetTransaction => {
            ASSET_TRANSACTION.get_or_init(build::<mesh_document::local_parts::Command>)
        }
    };
    value.as_ref().map_err(|message| message.clone().into())
}
pub(crate) fn lookup(
    name: &str,
    scope: Option<CommandScope>,
) -> Result<Option<(&'static Entry, CommandScope)>> {
    for candidate in [
        CommandScope::TopLevel,
        CommandScope::Transaction,
        CommandScope::AssetTransaction,
    ] {
        if scope.is_some_and(|scope| scope != candidate) {
            continue;
        }
        if candidate == CommandScope::Transaction && name.starts_with("precise_") {
            continue;
        }
        if let Some(entry) = catalog(candidate)?.get(name) {
            return Ok(Some((entry, candidate)));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    // Frozen pre-catalog field renderer: schema-derived reference, not a name registry.
    fn legacy_type_label(schema: &Value) -> String {
        if let Some(reference) = schema["$ref"].as_str() {
            return reference
                .rsplit('/')
                .next()
                .unwrap_or("named type")
                .to_owned();
        }
        if let Some(value) = schema.get("const") {
            return format!("literal {value}");
        }
        if let Some(values) = schema["enum"].as_array() {
            return format!(
                "enum {}",
                values
                    .iter()
                    .map(Value::to_string)
                    .collect::<Vec<_>>()
                    .join(" | ")
            );
        }
        for union in ["anyOf", "oneOf"] {
            if let Some(options) = schema[union].as_array() {
                return options
                    .iter()
                    .map(legacy_type_label)
                    .collect::<Vec<_>>()
                    .join(" | ");
            }
        }
        if schema["type"] == "array" {
            return format!("array<{}>", legacy_type_label(&schema["items"]));
        }
        if schema["type"] == "object" {
            return match schema.get("additionalProperties") {
                Some(value) if value.is_object() => {
                    format!("map<string, {}>", legacy_type_label(value))
                }
                _ => "object (see full description)".into(),
            };
        }
        if let Some(kind) = schema["type"].as_str() {
            return match schema["format"].as_str() {
                Some(format) => format!("{kind} ({format})"),
                None => kind.to_owned(),
            };
        }
        if let Some(types) = schema["type"].as_array() {
            return types
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(" | ");
        }
        "typed value (see full description)".into()
    }
    fn legacy_fields(request: &Value) -> Vec<Value> {
        let properties = request["properties"].as_object().unwrap();
        let required = request["required"].as_array();
        properties.iter().take(64).map(|(field,schema)| {
            let mut label=legacy_type_label(schema);
            if label.len()>256 {label=label.chars().take(240).collect::<String>()+" (see full)";}
            json!({"name":field,"required":required.is_some_and(|r|r.iter().any(|v|v==field)),"type":label})
        }).collect()
    }
    fn check_scope<T: schemars::JsonSchema>(scope: CommandScope) {
        let schema = serde_json::to_value(schemars::schema_for!(T)).unwrap();
        let variants = schema["oneOf"].as_array().unwrap();
        let expected: BTreeSet<_> = variants
            .iter()
            .filter_map(|v| v["properties"]["command"]["const"].as_str())
            .collect();
        let retained = catalog(scope).unwrap();
        assert_eq!(
            retained.keys().map(String::as_str).collect::<BTreeSet<_>>(),
            expected
        );
        for name in expected {
            let variant = variants
                .iter()
                .find(|v| v["properties"]["command"]["const"] == name)
                .unwrap();
            let expected = legacy_fields(variant);
            let entry = &retained[name];
            assert_eq!(
                serde_json::to_value(&entry.fields).unwrap(),
                json!(expected),
                "{scope:?} {name}"
            );
            assert_eq!(
                entry.field_count,
                variant["properties"].as_object().unwrap().len()
            );
            // Precise transaction tags remain inaccessible through ordinary command discovery.
            if scope == CommandScope::Transaction && name.starts_with("precise_") {
                assert!(lookup(name, Some(scope)).unwrap().is_none());
                assert!(crate::agent_api::describe_command_compact(name, Some(scope)).is_err());
                continue;
            }
            let (_, effective) = lookup(name, Some(scope)).unwrap().unwrap();
            assert_eq!(effective, scope);
            let response = crate::agent_api::describe_command_compact(name, Some(scope)).unwrap();
            assert_eq!(response["fields"], json!(expected));
            assert_eq!(response["field_count"], entry.field_count);
            assert_eq!(response["fields_truncated"], entry.field_count > 64);
            assert_eq!(response["scope"], serde_json::to_value(scope).unwrap());
            assert_eq!(
                response["full_description"],
                json!({"command":"describe_command","command_name":name,"scope":scope,"detail":"full"})
            );
        }
        let serialized = serde_json::to_string(retained).unwrap();
        assert!(serialized.len() < serde_json::to_vec(&schema).unwrap().len());
        assert!(!serialized.contains("\"$defs\""));
        assert!(retained.values().all(|entry| {
            entry.fields.len() <= 64
                && entry
                    .fields
                    .iter()
                    .all(|f| f.type_label.chars().count() <= 256)
        }));
    }
    #[test]
    fn compact_command_catalog_complete_membership_and_legacy_field_rendering() {
        check_scope::<Request>(CommandScope::TopLevel);
        check_scope::<mesh_document::Command>(CommandScope::Transaction);
        check_scope::<mesh_document::local_parts::Command>(CommandScope::AssetTransaction);
        assert_eq!(catalog(CommandScope::AssetTransaction).unwrap().len(), 11);
    }
    #[test]
    fn compact_command_catalog_precedence_namespace_and_miss_retention() {
        let outer = catalog(CommandScope::TopLevel).unwrap();
        let inner = catalog(CommandScope::Transaction).unwrap();
        for name in outer.keys().chain(inner.keys()) {
            let expected = outer
                .get(name)
                .map(|e| (e, CommandScope::TopLevel))
                .or_else(|| {
                    (!name.starts_with("precise_"))
                        .then(|| inner.get(name).map(|e| (e, CommandScope::Transaction)))
                        .flatten()
                });
            let actual = lookup(name, None).unwrap();
            assert_eq!(actual, expected, "{name}");
        }
        let top = lookup("select_normal", None).unwrap().unwrap();
        let nested = lookup("select_normal", Some(CommandScope::Transaction))
            .unwrap()
            .unwrap();
        assert_eq!(top.1, CommandScope::TopLevel);
        assert_eq!(nested.1, CommandScope::Transaction);
        assert!(top.0.fields.iter().any(|f| f.name == "request_id"));
        assert!(!nested.0.fields.iter().any(|f| f.name == "request_id"));
        let sizes = (outer.len(), inner.len());
        for name in [
            "unregistered-name-1",
            "precise_unregistered",
            "asset_unregistered",
        ] {
            for scope in [
                None,
                Some(CommandScope::TopLevel),
                Some(CommandScope::Transaction),
                Some(CommandScope::AssetTransaction),
            ] {
                assert!(lookup(name, scope).unwrap().is_none());
                let cached = crate::agent_api::describe_command_compact(name, scope)
                    .unwrap_err()
                    .to_string();
                let legacy = crate::agent_api::describe_command_scoped(name, scope)
                    .unwrap_err()
                    .to_string();
                assert_eq!(cached, legacy);
            }
        }
        assert_eq!((outer.len(), inner.len()), sizes);
        assert!(std::ptr::eq(
            top.0,
            lookup("select_normal", None).unwrap().unwrap().0
        ));
    }
}
