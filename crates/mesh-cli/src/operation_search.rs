//! Bounded ordinary syntax discovery. Results are canonical lookups, never aliases or edits.
use crate::Result;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::OnceLock,
};

pub const DEFAULT_LIMIT: usize = 6;
pub const MAX_LIMIT: usize = 8;
pub const MAX_QUERY_BYTES: usize = 64;
pub const MAX_RESPONSE_BYTES: usize = 8192;
pub(crate) fn default_limit() -> usize {
    DEFAULT_LIMIT
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Entry {
    operation: String,
    scope: String,
    matched_field: String,
    matched_value: String,
    variant_required_fields: Option<Vec<String>>,
    tier: Option<String>,
    superseded_by: Option<String>,
}
fn contract_tier_metadata(contract: &Value) -> (Option<String>, Option<String>) {
    let tier = contract
        .get("tier")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let superseded_by = contract
        .get("superseded_by")
        .and_then(Value::as_str)
        .map(str::to_owned);
    (tier, superseded_by)
}
fn tokens(value: &str) -> BTreeSet<String> {
    value
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .map(str::to_ascii_lowercase)
        .collect()
}
fn variants(schema: &Value) -> impl Iterator<Item = &Value> {
    schema["oneOf"].as_array().into_iter().flatten()
}
fn name(variant: &Value) -> Option<&str> {
    variant["properties"]["kind"]["const"].as_str()
}
fn names(schema: &Value) -> BTreeSet<String> {
    variants(schema)
        .filter_map(name)
        .map(str::to_owned)
        .collect()
}

// Visit only ordinary field structure. Resolve local definitions with a depth
// bound and cycle set; shape alternatives come from the actual typed variants.
#[allow(clippy::too_many_arguments)]
fn profile_fields(
    root: &Value,
    node: &Value,
    path: &str,
    depth: usize,
    seen: &BTreeSet<String>,
    shape_names: &BTreeSet<String>,
    operation: &str,
    scope: &str,
    tier: &Option<String>,
    superseded_by: &Option<String>,
    entries: &mut BTreeSet<Entry>,
) {
    if depth > 4 || path.len() > 96 {
        return;
    }
    if let Some(reference) = node["$ref"].as_str() {
        if seen.contains(reference) {
            return;
        }
        if let Some(key) = reference.strip_prefix("#/$defs/") {
            if let Some(definition) = root["$defs"].get(key) {
                let mut seen = seen.clone();
                seen.insert(reference.to_owned());
                profile_fields(
                    root,
                    definition,
                    path,
                    depth,
                    &seen,
                    shape_names,
                    operation,
                    scope,
                    tier,
                    superseded_by,
                    entries,
                );
            }
        }
        return;
    }
    if !path.is_empty() && names(node) == *shape_names {
        for value in shape_names {
            entries.insert(Entry {
                operation: operation.into(),
                scope: scope.into(),
                matched_field: format!("{path}.kind"),
                matched_value: value.clone(),
                variant_required_fields: Some(
                    variants(node)
                        .find(|variant| name(variant) == Some(value.as_str()))
                        .and_then(|variant| variant["required"].as_array())
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .filter(|field| *field != "kind")
                        .map(str::to_owned)
                        .collect::<BTreeSet<_>>()
                        .into_iter()
                        .collect(),
                ),
                tier: tier.clone(),
                superseded_by: superseded_by.clone(),
            });
        }
        return;
    }
    for variant in variants(node) {
        profile_fields(
            root,
            variant,
            path,
            depth,
            seen,
            shape_names,
            operation,
            scope,
            tier,
            superseded_by,
            entries,
        );
    }
    if let Some(properties) = node["properties"].as_object() {
        for (field, value) in properties {
            let next = if path.is_empty() {
                field.clone()
            } else {
                format!("{path}.{field}")
            };
            profile_fields(
                root,
                value,
                &next,
                depth + 1,
                seen,
                shape_names,
                operation,
                scope,
                tier,
                superseded_by,
                entries,
            );
        }
    }
    if let Some(items) = node.get("items") {
        profile_fields(
            root,
            items,
            &format!("{path}[]"),
            depth,
            seen,
            shape_names,
            operation,
            scope,
            tier,
            superseded_by,
            entries,
        );
    }
}
// Advertised domain phrases only. The caller has already checked the actual
// typed canonical variant and its contract; phrases never become executable tags.
fn domain_terms(contract: &Value, operation: &str, scope: &str, entries: &mut BTreeSet<Entry>) {
    let (tier, superseded_by) = contract_tier_metadata(contract);
    for term in contract["search_terms"]
        .as_array()
        .into_iter()
        .flatten()
        .take(8)
        .filter_map(Value::as_str)
    {
        if checked_query(term).is_err() {
            continue;
        }
        entries.insert(Entry {
            operation: operation.into(),
            scope: scope.into(),
            matched_field: "search_terms".into(),
            matched_value: term.trim().into(),
            variant_required_fields: None,
            tier: tier.clone(),
            superseded_by: superseded_by.clone(),
        });
    }
}

fn catalog() -> &'static [Entry] {
    static ENTRIES: OnceLock<Vec<Entry>> = OnceLock::new();
    ENTRIES.get_or_init(|| {
        let direct = serde_json::to_value(schemars::schema_for!(mesh_model::Operation))
            .expect("typed operations serialize");
        let action = serde_json::to_value(schemars::schema_for!(mesh_document::program::Action))
            .expect("typed program actions serialize");
        let edit = serde_json::to_value(schemars::schema_for!(mesh_document::program::Edit))
            .expect("typed program edits serialize");
        let shapes =
            serde_json::to_value(schemars::schema_for!(mesh_document::program::ProfileShape))
                .expect("typed profile shapes serialize");
        let shape_names = names(&shapes);
        let mut entries = BTreeSet::new();
        for variant in variants(&direct) {
            let Some(operation) = name(variant) else {
                continue;
            };
            let Some(contract) = mesh_document::schema::operation_contract(operation) else {
                continue;
            };
            if mesh_document::schema::program_resource_contract(operation).is_some() {
                continue;
            }
            let (tier, superseded_by) = contract_tier_metadata(contract);
            entries.insert(Entry {
                operation: operation.into(),
                scope: "direct_operation".into(),
                matched_field: "name".into(),
                matched_value: operation.into(),
                variant_required_fields: None,
                tier: tier.clone(),
                superseded_by: superseded_by.clone(),
            });
            domain_terms(contract, operation, "direct_operation", &mut entries);
            profile_fields(
                &direct,
                variant,
                "",
                0,
                &BTreeSet::new(),
                &shape_names,
                operation,
                "direct_operation",
                &tier,
                &superseded_by,
                &mut entries,
            );
        }
        for (root, scope) in [
            (&action, "program_action_only"),
            (&edit, "program_edit_only"),
        ] {
            for variant in variants(root) {
                let Some(operation) = name(variant) else {
                    continue;
                };
                let Some(contract) = mesh_document::schema::program_resource_contract(operation)
                else {
                    continue;
                };
                if contract["scope"].as_str() != Some(scope) {
                    continue;
                }
                let (tier, superseded_by) = contract_tier_metadata(contract);
                entries.insert(Entry {
                    operation: operation.into(),
                    scope: scope.into(),
                    matched_field: "name".into(),
                    matched_value: operation.into(),
                    variant_required_fields: None,
                    tier: tier.clone(),
                    superseded_by: superseded_by.clone(),
                });
                domain_terms(contract, operation, scope, &mut entries);
                profile_fields(
                    root,
                    variant,
                    "",
                    0,
                    &BTreeSet::new(),
                    &shape_names,
                    operation,
                    scope,
                    &tier,
                    &superseded_by,
                    &mut entries,
                );
            }
        }
        entries.into_iter().collect()
    })
}
fn checked_query(query: &str) -> Result<&str> {
    if query.len() > MAX_QUERY_BYTES
        || !query
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b" _-".contains(&c))
        || tokens(query).is_empty()
    {
        return Err("search_operations requires 1..64 ASCII bytes containing words, digits, spaces, '_' or '-'".into());
    }
    Ok(query.trim())
}
fn ranked(query: &str) -> Vec<(u64, &'static Entry)> {
    let query = tokens(query);
    // Frequency is per canonical operation, not per repeated nested field.
    let mut vocabulary: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for entry in catalog() {
        let document = vocabulary.entry(&entry.operation).or_default();
        document.extend(tokens(&entry.operation));
        document.extend(tokens(&entry.matched_field));
        document.extend(tokens(&entry.matched_value));
    }
    // Repeated leading verbs/prefixes contribute less than distinguishing
    // shape/resource words, derived from the catalog rather than alias lists.
    let weight = |token: &str| {
        let documents = vocabulary
            .values()
            .filter(|words| words.contains(token))
            .count();
        let prefixes = vocabulary
            .keys()
            .filter(|name| name.split('_').next() == Some(token))
            .count();
        (1024 / (1 + documents + 4 * prefixes) as u64).max(1)
    };
    let weights: BTreeMap<_, _> = query
        .iter()
        .map(|word| (word.clone(), weight(word)))
        .collect();
    let total = weights.values().sum::<u64>();
    let mut ranked = vec![];
    for entry in catalog() {
        if entry.matched_field != "name" && query.is_disjoint(&tokens(&entry.matched_value)) {
            continue;
        }
        let mut words = tokens(&entry.operation);
        words.extend(tokens(&entry.matched_value));
        words.extend(tokens(&entry.matched_field));
        let matched = query
            .intersection(&words)
            .map(|word| weights[word])
            .sum::<u64>();
        if matched == 0 || matched * 3 < total {
            continue;
        }
        let exact_name = u64::from(tokens(&entry.operation) == query);
        let exact_shape =
            u64::from(entry.matched_field != "name" && tokens(&entry.matched_value) == query);
        let depth = entry.matched_field.matches('.').count() as u64;
        let tier_bonus: u64 = if entry.tier.as_deref() == Some("core_v2") {
            100_000
        } else {
            0
        };
        let score = exact_name * 1_000_000_000_000
            + exact_shape * 100_000_000_000
            + (matched * 10000 / total) * 1_000_000
            + tier_bonus
            + matched * 10
            - depth;
        ranked.push((score, entry));
    }
    ranked.sort_by(|(a, ae), (b, be)| b.cmp(a).then_with(|| ae.cmp(be)));
    ranked
}
fn row(entry: &Entry) -> Value {
    let mut row = json!({"operation":entry.operation,"scope":entry.scope,"matched_field":entry.matched_field,
        "matched_value":entry.matched_value,"next_request":{"command":"describe_operation","operation":entry.operation,"detail":"compact"}});
    if entry.matched_field == "search_terms" {
        row["match_kind"] = json!("domain_phrase");
    }
    if let Some(fields) = &entry.variant_required_fields {
        row["variant_required_fields"] = json!(fields);
    }
    if let Some(tier) = &entry.tier {
        row["tier"] = json!(tier);
    }
    if let Some(superseded_by) = &entry.superseded_by {
        row["superseded_by"] = json!(superseded_by);
    }
    row
}

pub fn search(query: &str, limit: usize) -> Result<Value> {
    let query = checked_query(query)?;
    if !(1..=MAX_LIMIT).contains(&limit) {
        return Err("search_operations limit must be 1..8".into());
    }
    let matches = ranked(query);
    let rows: Vec<_> = matches
        .iter()
        .take(limit)
        .map(|(_, entry)| row(entry))
        .collect();
    let mut result = json!({"schema_version":1,"query":query,"read_only":true,"scope":"ordinary",
        "results":rows,"match_count":matches.len(),"returned_count":rows.len(),"truncated":matches.len()>rows.len(),
        "limits":{"query_bytes":MAX_QUERY_BYTES,"results":MAX_LIMIT,"response_bytes":MAX_RESPONSE_BYTES},
        "field_scope":"Canonical ordinary direct/resource names, typed profile-shape field routes and bounded advertised search_terms. Domain phrases are discovery metadata, never executable tags or aliases; describe the canonical operation before authoring a request."});
    // The hard payload budget includes the ordinary success envelope and newline.
    while serde_json::to_vec(&json!({"ok":true,"result":&result}))?.len() + 1
        > MAX_RESPONSE_BYTES - 128
    {
        if result["results"]
            .as_array_mut()
            .expect("search rows")
            .pop()
            .is_none()
        {
            return Err("search_operations metadata exceeds its response budget".into());
        }
        let returned = result["results"].as_array().unwrap().len();
        result["returned_count"] = json!(returned);
        result["truncated"] = json!(true);
    }
    Ok(result)
}
/// Extend the exact unknown-operation rejection without changing task guidance.
pub fn add_lookup_guidance(diagnostic: &mut Value, name: &str) {
    let bounded: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || " _-".contains(c) {
                c
            } else {
                ' '
            }
        })
        .take(MAX_QUERY_BYTES)
        .collect();
    if checked_query(&bounded).is_err() {
        return;
    }
    if let Ok(found) = search(&bounded, 3) {
        diagnostic["suggestions"] = found["results"].clone();
        diagnostic["search_request"] =
            json!({"command":"search_operations","query":bounded.trim(),"limit":DEFAULT_LIMIT});
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recorded_unknowns_find_canonical_resource_and_nested_shape_without_aliases() {
        assert_eq!(
            search("define_catenary_path", 6).unwrap()["results"][0]["operation"],
            "define_catenary"
        );
        let circle = search("define_circle", 6).unwrap();
        assert!(
            circle["results"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["operation"] == "define_profile"
                    && r["matched_field"] == "outer.kind"
                    && r["matched_value"] == "circle")
        );
        for query in [
            "define_catenary_path",
            "define_circle",
            "extrude",
            "rounded_rectangle",
            "helix",
        ] {
            let result = search(query, 8).unwrap();
            assert!(!result["results"].as_array().unwrap().is_empty());
            for row in result["results"].as_array().unwrap() {
                assert_eq!(row["next_request"]["operation"], row["operation"]);
                crate::agent_api::describe_operation_compact(row["operation"].as_str().unwrap())
                    .unwrap();
                assert_ne!(row["operation"], "define_circle");
                assert_ne!(row["operation"], "define_catenary_path");
            }
        }
    }
    #[test]
    fn clothoid_domain_phrase_search_is_canonical_without_execution_aliases() {
        for query in [
            "clothoid",
            "Euler spiral",
            "rail easement",
            "spiral",
            "easement",
        ] {
            let result = search(query, 8).unwrap();
            let rows = result["results"].as_array().unwrap();
            let found = rows
                .iter()
                .find(|r| r["operation"] == "define_clothoid")
                .unwrap();
            assert_eq!(found["scope"], "program_action_only");
            assert_eq!(
                found["next_request"],
                json!({"command":"describe_operation","operation":"define_clothoid","detail":"compact"})
            );
            crate::agent_api::describe_operation_compact("define_clothoid").unwrap();
            if query != "clothoid" {
                assert_eq!(found["matched_field"], "search_terms");
                assert_eq!(found["match_kind"], "domain_phrase");
                assert!(found.get("variant_required_fields").is_none());
            }
            assert!(
                serde_json::to_vec(&json!({"ok":true,"result":result}))
                    .unwrap()
                    .len()
                    + 1
                    <= MAX_RESPONSE_BYTES
            );
        }
        for alias in ["Euler spiral", "rail easement", "spiral", "easement"] {
            let error = crate::agent_api::describe_operation(alias).unwrap_err();
            assert_eq!(
                crate::protocol::diagnostic(error.as_ref())["code"],
                "unknown_operation"
            );
        }
    }
    #[test]
    fn guideway_brief_and_authored_mesh_queries_find_the_typed_constructor() {
        for (query, op) in [
            ("signed curvature", "define_clothoid"),
            ("linear curvature", "define_clothoid"),
            ("curvature transition", "define_clothoid"),
            ("mesh", "indexed_surface"),
            ("indexed polygon mesh", "indexed_surface"),
        ] {
            let r = search(query, 6).unwrap();
            let row = &r["results"][0];
            assert_eq!(row["operation"], op, "{query}");
            assert_eq!(row["next_request"]["operation"], op);
            assert_eq!(row["matched_field"], "search_terms");
            crate::agent_api::describe_operation_compact(op).unwrap();
        }
    }

    #[test]
    fn advertised_domain_terms_are_bounded_metadata() {
        let mut entries = BTreeSet::new();
        let terms: Vec<_> = (0..12).map(|i| format!("domain {i}")).collect();
        domain_terms(
            &json!({"search_terms":terms}),
            "canonical",
            "program_action_only",
            &mut entries,
        );
        assert_eq!(entries.len(), 8);
        entries.clear();
        domain_terms(
            &json!({"search_terms":["", "bad!", "é", "x".repeat(65),"rail easement"]}),
            "canonical",
            "program_action_only",
            &mut entries,
        );
        assert_eq!(entries.len(), 1);
        assert_eq!(entries.first().unwrap().matched_value, "rail easement");
    }
    #[test]
    fn nested_required_fields_follow_each_actual_shape_variant() {
        for (query, expected) in [
            ("circle", json!(["center", "radius", "segments"])),
            ("rectangle", json!(["center", "size"])),
        ] {
            let found = search(query, 8).unwrap();
            let row = found["results"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| {
                    row["operation"] == "define_profile"
                        && row["matched_field"] == "outer.kind"
                        && row["matched_value"] == query
                })
                .unwrap();
            assert_eq!(row["variant_required_fields"], expected);
        }
        assert!(
            search("extrude", 1).unwrap()["results"][0]
                .get("variant_required_fields")
                .is_none()
        );
    }

    #[test]
    fn direct_other_resources_shapes_no_hits_ties_and_bounds_are_deterministic() {
        assert_eq!(
            search("extrude", 6).unwrap()["results"][0]["operation"],
            "extrude"
        );
        assert_eq!(
            search("helix", 6).unwrap()["results"][0]["operation"],
            "define_helix"
        );
        let rounded = search("rounded_rectangle", 8).unwrap();
        assert!(
            rounded["results"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["matched_value"] == "rounded_rectangle"
                    && row["matched_field"] == "outer.kind")
        );
        assert_eq!(search("quasarwombatzzz", 6).unwrap()["returned_count"], 0);
        let ordered = ranked("profile");
        assert!(
            ordered
                .windows(2)
                .filter(|pair| pair[0].0 == pair[1].0)
                .all(|pair| pair[0].1 <= pair[1].1)
        );
        assert_eq!(search("profile", 8).unwrap(), search("profile", 8).unwrap());
        let capped = search("profile", 1).unwrap();
        assert_eq!(capped["returned_count"], 1);
        assert_eq!(capped["truncated"], true);
        assert!(
            serde_json::to_vec(&json!({"ok":true,"result":search("profile",8).unwrap()}))
                .unwrap()
                .len()
                + 1
                <= MAX_RESPONSE_BYTES
        );
        for query in ["", "__", "é", "?", &"a".repeat(65)] {
            assert!(search(query, 6).is_err());
        }
        assert!(search("circle", 0).is_err());
        assert!(search("circle", 9).is_err());
    }
}
