//! Separately named and exactly count-checked inner boundaries on a curved patch.
use crate::{
    Content, DocumentError, EntityKind, EntityRef, Result, SelectionOperation,
    program::{Edit, Target, failure},
};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PerforatedRegionHole")]
pub struct Hole {
    pub name: String,
    pub target: Target,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PerforatedRegionSelectionHole")]
pub struct SelectionHole {
    pub name: String,
    pub selection: String,
    #[schemars(range(min = 3, max = 64))]
    pub expected_count: usize,
}
fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
}
pub(crate) fn dependencies<'a>(edit: &'a Edit, primary: &Target) -> Result<Vec<&'a Target>> {
    let (holes, min, max, operation) = match edit {
        Edit::ExtrudePerforatedRegion { holes, .. } => {
            (holes, 1, 1024, "extrude_perforated_region")
        }
        Edit::InsetPerforatedSurfaceRegion { holes, .. } => {
            (holes, 2, 32, "inset_perforated_surface_region")
        }
        _ => return Ok(vec![]),
    };
    if primary.entity_kind != EntityKind::Face
        || primary.min_count < min
        || primary.max_count > max
        || primary.min_count > primary.max_count
    {
        return Err(failure(
            None,
            format!("{operation} requires count-checked {min}..{max} triangle/quad faces"),
        ));
    }
    if !(1..=16).contains(&holes.len()) {
        return Err(failure(
            None,
            format!("{operation} requires 1..16 explicit named inner-rim targets"),
        ));
    }
    let mut names = std::collections::BTreeSet::new();
    for hole in holes {
        let t = &hole.target;
        if t.entity_kind != EntityKind::Edge
            || t.min_count != t.max_count
            || !(3..=64).contains(&t.min_count)
        {
            return Err(failure(
                None,
                "each perforated-region hole requires an exact count-checked 3..64 edge target",
            ));
        }
        if !valid_name(&hole.name) || !names.insert(&hole.name) {
            return Err(failure(
                None,
                "perforated-region hole names must be unique 1..64 ASCII alphanumeric/_.- bytes",
            ));
        }
    }
    Ok(holes.iter().map(|h| &h.target).collect())
}
pub(crate) fn bind(
    edit: &Edit,
    compiled: &mut SelectionOperation,
    c: &mut Content,
    step: &str,
) -> Result<()> {
    let (holes, resolved) = match (edit, compiled) {
        (
            Edit::ExtrudePerforatedRegion { holes, .. },
            SelectionOperation::ExtrudePerforatedRegion {
                holes: resolved, ..
            },
        )
        | (
            Edit::InsetPerforatedSurfaceRegion { holes, .. },
            SelectionOperation::InsetPerforatedSurfaceRegion {
                holes: resolved, ..
            },
        ) => (holes, resolved),
        _ => return Ok(()),
    };
    for (i, h) in holes.iter().enumerate() {
        let selected = h.target.resolve(c, step)?;
        let selection = format!("perforated_region:hole:{i}:{step}");
        c.selections.insert(selection.clone(), selected);
        resolved.push(SelectionHole {
            name: h.name.clone(),
            selection,
            expected_count: h.target.min_count,
        });
    }
    Ok(())
}
pub(crate) fn resolve_holes(
    c: &Content,
    holes: &[SelectionHole],
) -> Result<Vec<mesh_model::perforated_region_extrude::NamedHole>> {
    if !(1..=16).contains(&holes.len()) {
        return Err(DocumentError::Invalid(
            "extrude_perforated_region requires 1..16 explicit named inner rims".into(),
        ));
    }
    let mut names = std::collections::BTreeSet::new();
    holes
        .iter()
        .map(|h| {
            if !valid_name(&h.name)
                || !names.insert(&h.name)
                || !(3..=64).contains(&h.expected_count)
            {
                return Err(DocumentError::Invalid(
                    "perforated-region holes require unique valid names and expected_count in 3..64"
                        .into(),
                ));
            }
            let selected = crate::resolve(c, &h.selection)?;
            if selected.entities.len() != h.expected_count {
                return Err(DocumentError::Invalid(format!(
                    "perforated-region hole {} expected exactly {} edges, got {}",
                    h.name,
                    h.expected_count,
                    selected.entities.len()
                )));
            }
            let edges = selected
                .entities
                .into_iter()
                .map(|r| match r {
                    EntityRef::Edge(e) => Ok(e),
                    _ => Err(DocumentError::Invalid(
                        "perforated-region hole selections require only edges".into(),
                    )),
                })
                .collect::<Result<_>>()?;
            Ok(mesh_model::perforated_region_extrude::NamedHole {
                name: h.name.clone(),
                edges,
            })
        })
        .collect()
}
pub(crate) fn resolve_inset_holes(
    c: &Content,
    holes: &[SelectionHole],
) -> Result<Vec<mesh_model::perforated_region_extrude::NamedHole>> {
    if !(1..=16).contains(&holes.len()) {
        return Err(DocumentError::Invalid(
            "inset_perforated_surface_region requires 1..16 explicit named inner rims".into(),
        ));
    }
    resolve_holes(c, holes)
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn extrude_perforated_region_secondary_count_schema_and_program_contract() {
        let schema = serde_json::to_value(schemars::schema_for!(SelectionHole)).unwrap();
        assert!(
            schema["required"]
                .as_array()
                .unwrap()
                .contains(&json!("expected_count"))
        );
        assert_eq!(
            schema["properties"]["expected_count"]["minimum"].as_f64(),
            Some(3.)
        );
        assert_eq!(
            schema["properties"]["expected_count"]["maximum"].as_f64(),
            Some(64.)
        );
        assert!(
            serde_json::from_value::<SelectionHole>(json!({"name":"vent","selection":"rim"}))
                .is_err()
        );
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../docs/examples/extrude-perforated-region/program.json"
        ))
        .unwrap();
        let action = &fixture["steps"].as_array().unwrap().last().unwrap()["action"];
        let edit: Edit = serde_json::from_value(action["operation"].clone()).unwrap();
        let target: Target = serde_json::from_value(action["target"].clone()).unwrap();
        assert_eq!(dependencies(&edit, &target).unwrap().len(), 1);
        for (min, max) in [(3, 4), (2, 2), (65, 65)] {
            let mut bad = action["operation"].clone();
            bad["holes"][0]["target"]["min_count"] = json!(min);
            bad["holes"][0]["target"]["max_count"] = json!(max);
            let edit: Edit = serde_json::from_value(bad).unwrap();
            assert!(dependencies(&edit, &target).is_err());
        }
    }
    #[test]
    fn inset_perforated_secondary_dependencies_preserve_exact_counts_and_primary_bounds() {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../docs/examples/inset-perforated-surface-region/program.json"
        ))
        .unwrap();
        let action = &fixture["steps"].as_array().unwrap().last().unwrap()["action"];
        let edit: Edit = serde_json::from_value(action["operation"].clone()).unwrap();
        let primary: Target = serde_json::from_value(action["target"].clone()).unwrap();
        assert_eq!(dependencies(&edit, &primary).unwrap().len(), 2);
        for (min, max) in [(1, 26), (26, 33), (27, 26)] {
            let mut bad = primary.clone();
            bad.min_count = min;
            bad.max_count = max;
            assert!(dependencies(&edit, &bad).is_err());
        }
        for (min, max) in [(3, 4), (2, 2), (65, 65)] {
            let mut bad = action["operation"].clone();
            bad["holes"][0]["target"]["min_count"] = json!(min);
            bad["holes"][0]["target"]["max_count"] = json!(max);
            assert!(dependencies(&serde_json::from_value(bad).unwrap(), &primary).is_err());
        }
    }
}
