//! Named program resources are resolved after all candidate part edits.
use super::*;
use mesh_model::{authored_path, curve_asset_pattern as geometry};

pub use geometry::PathOrientation;
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PatternResourceKind {
    Curve,
    Path,
    Clothoid,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PatternResource {
    pub part: String,
    pub name: String,
    pub kind: PatternResourceKind,
    #[serde(default)]
    pub frame: model::Frame,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PathDistribution {
    Count { count: Expression },
    Spacing { spacing: Expression },
}
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct PathPatternStation {
    pub index: usize,
    pub instance: String,
    pub distance: f64,
    pub position: [f64; 3],
    pub tangent: [f64; 3],
    pub frame: model::Frame,
}
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct PathPatternInspection {
    pub entity_scope: String,
    pub asset_id: String,
    pub revision: u64,
    pub pattern: String,
    pub resource: PatternResource,
    pub source_document_id: String,
    pub source_revision: u64,
    pub instance_part: String,
    pub instance_document_id: String,
    pub instance_revision: u64,
    pub length: f64,
    pub stations: Vec<PathPatternStation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parameterization: Option<String>,
}
pub(super) fn resolve_path(
    snapshot: &Snapshot,
    resource: &PatternResource,
) -> Result<authored_path::Path> {
    name(&resource.part)?;
    name(&resource.name)?;
    resource
        .frame
        .validate()
        .map_err(|e| DocumentError::Model(e.into()))?;
    let part = snapshot
        .parts
        .get(&resource.part)
        .ok_or_else(|| part_invalid(&resource.part, "missing path pattern resource part"))?;
    let program = &part
        .document
        .content()
        .program
        .as_ref()
        .ok_or_else(|| {
            part_invalid(
                &resource.part,
                "path pattern resource requires an active ordinary program",
            )
        })?
        .definition;
    let points = match resource.kind {
        PatternResourceKind::Clothoid => {
            return Err(part_invalid(
                &resource.part,
                "clothoid resources use ideal-arclength evaluation, not sampled path resolution",
            ));
        }
        PatternResourceKind::Path => {
            scoped(&resource.part, program.inspect_path(&resource.name, &[]))?.points
        }
        PatternResourceKind::Curve => {
            let report = scoped(&resource.part, program.inspect_curve(&resource.name))?;
            if report.closed {
                return Err(part_invalid(
                    &resource.part,
                    "path pattern curve resource must be open",
                ));
            }
            report.samples.into_iter().map(|s| s.position).collect()
        }
    };
    if !(2..=257).contains(&points.len()) || points.first() == points.last() {
        return Err(part_invalid(
            &resource.part,
            "path pattern resource requires an open path with 2..257 stations",
        ));
    }
    // Resource placement is an immutable explicit rigid frame, never an instance.
    let path = authored_path::Path {
        points: points
            .into_iter()
            .map(|p| {
                std::array::from_fn(|i| {
                    f64::from(resource.frame.translation[i])
                        + (0..3)
                            .map(|j| f64::from(resource.frame.rotation[i][j]) * p[j])
                            .sum::<f64>()
                })
            })
            .collect(),
    };
    scoped(
        &resource.part,
        authored_path::validate(&path).map_err(DocumentError::Model),
    )?;
    Ok(path)
}
pub(super) fn controls(p: &Pattern, values: &BTreeMap<String, f64>) -> Result<geometry::Controls> {
    let PatternKind::Path {
        distribution,
        start_margin,
        end_margin,
        anchor,
        source_forward,
        source_up,
        target_up,
        orientation,
        roll,
        ..
    } = &p.pattern
    else {
        return Err(invalid("pattern is not a path pattern"));
    };
    let distribution = match distribution {
        PathDistribution::Count { count } => {
            let n = count.eval(values)?;
            if !(0. ..=1024.).contains(&n) || n.fract() != 0. {
                return Err(invalid(
                    "path pattern count must be an exact integer in 0..1024",
                ));
            }
            geometry::Distribution::Count(n as usize)
        }
        PathDistribution::Spacing { spacing } => {
            geometry::Distribution::Spacing(spacing.eval(values)?)
        }
    };
    Ok(geometry::Controls {
        distribution,
        start_margin: start_margin.eval(values)?,
        end_margin: end_margin.eval(values)?,
        anchor: *anchor,
        source_forward: *source_forward,
        source_up: *source_up,
        target_up: *target_up,
        orientation: *orientation,
        roll: roll.eval(values)?,
    })
}
pub(super) fn count(
    snapshot: &Snapshot,
    p: &Pattern,
    values: &BTreeMap<String, f64>,
) -> Result<usize> {
    let PatternKind::Path { resource, .. } = &p.pattern else {
        return Err(invalid("pattern is not a path pattern"));
    };
    if resource.kind == PatternResourceKind::Clothoid {
        return clothoid_patterns::count(snapshot, p, values);
    }
    let path = resolve_path(snapshot, resource)?;
    let length = scoped(
        &resource.part,
        authored_path::validate(&path).map_err(DocumentError::Model),
    )?;
    geometry::station_count(length, &controls(p, values)?)
        .map_err(|e| DocumentError::Model(e).into())
}
pub(super) fn stations(
    snapshot: &Snapshot,
    p: &Pattern,
    values: &BTreeMap<String, f64>,
    base: model::FrameComponents,
) -> Result<Vec<PathPatternStation>> {
    let PatternKind::Path { resource, .. } = &p.pattern else {
        return Err(invalid("pattern is not a path pattern"));
    };
    if resource.kind == PatternResourceKind::Clothoid {
        return Ok(clothoid_patterns::publish(snapshot, p, values, base)?.1);
    }
    let stations = {
        let path = resolve_path(snapshot, resource)?;
        scoped(
            &resource.part,
            geometry::stations(&path, &controls(p, values)?).map_err(DocumentError::Model),
        )?
    };
    publish(p, base, stations)
}
pub(super) fn publish(
    p: &Pattern,
    base: model::FrameComponents,
    stations: Vec<geometry::Station>,
) -> Result<Vec<PathPatternStation>> {
    stations
        .into_iter()
        .enumerate()
        .map(|(index, s)| {
            let (t, r) = geometry::compose(&s, base);
            let frame = model::checked_frame(t, r, p.tolerance).map_err(DocumentError::Model)?;
            Ok(PathPatternStation {
                index,
                instance: format!("{}[{index}]", p.name),
                distance: s.distance,
                position: s.position,
                tangent: s.tangent,
                frame,
            })
        })
        .collect()
}
pub(super) fn reports(
    snapshot: &Snapshot,
    asset_id: &str,
    revision: u64,
) -> Result<BTreeMap<String, PathPatternInspection>> {
    let values = patterns::values(snapshot)?;
    let mut reports = BTreeMap::new();
    for p in &snapshot.patterns {
        let PatternKind::Path { resource, .. } = &p.pattern else {
            continue;
        };
        let source = &snapshot.parts[&resource.part].document;
        let instance = &snapshot.parts[&p.part].document;
        let base = patterns::base_components(p, &values)?;
        let (length, stations) = if resource.kind == PatternResourceKind::Clothoid {
            clothoid_patterns::publish(snapshot, p, &values, base)?
        } else {
            let path = resolve_path(snapshot, resource)?;
            let length = scoped(
                &resource.part,
                authored_path::validate(&path).map_err(DocumentError::Model),
            )?;
            (length, stations(snapshot, p, &values, base)?)
        };
        reports.insert(
            p.name.clone(),
            PathPatternInspection {
                entity_scope: "published_asset".into(),
                asset_id: asset_id.into(),
                revision,
                pattern: p.name.clone(),
                resource: resource.clone(),
                source_document_id: source.id().into(),
                source_revision: source.revision(),
                instance_part: p.part.clone(),
                instance_document_id: instance.id().into(),
                instance_revision: instance.revision(),
                length,
                parameterization: (resource.kind == PatternResourceKind::Clothoid)
                    .then(|| "ideal_clothoid_arclength".into()),
                stations,
            },
        );
    }
    Ok(reports)
}
impl AssetDocument {
    pub fn inspect_path_pattern(
        &self,
        expected_revision: u64,
        pattern: &str,
    ) -> Result<PathPatternInspection> {
        self.guard(expected_revision)?;
        reports(&self.current, &self.id, self.revision)?
            .remove(pattern)
            .ok_or_else(|| invalid(format!("unknown path pattern {pattern:?}")))
    }
}
