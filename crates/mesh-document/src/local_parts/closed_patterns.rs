//! Closed cubic resources drive cyclic placements without modifying shared meshes.
use super::*;
pub use geometry::{ClosedPathSeam, ClosedPathSeamReport, ClosingGapPolicy};
use mesh_model::{closed_asset_pattern as geometry, curve_asset_pattern};
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ClosedPathDistribution {
    Count {
        count: Expression,
    },
    Spacing {
        spacing: Expression,
        closing_gap: ClosingGapPolicy,
    },
}
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct ClosedPathPatternInspection {
    pub entity_scope: String,
    pub coordinate_space: String,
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
    pub authored_offset: f64,
    pub wrapped_offset: f64,
    pub spacing: Option<f64>,
    pub cyclic_gaps: Vec<f64>,
    pub seam: ClosedPathSeamReport,
    pub stations: Vec<PathPatternStation>,
}
fn resource(snapshot: &Snapshot, r: &PatternResource) -> Result<Vec<[f64; 3]>> {
    name(&r.part)?;
    name(&r.name)?;
    r.frame
        .validate()
        .map_err(|e| DocumentError::Model(e.into()))?;
    if r.kind != PatternResourceKind::Curve {
        return Err(part_invalid(
            &r.part,
            "closed path pattern requires a named closed cubic curve resource",
        ));
    }
    let p = snapshot
        .parts
        .get(&r.part)
        .ok_or_else(|| part_invalid(&r.part, "missing closed path resource part"))?;
    let program = &p
        .document
        .content()
        .program
        .as_ref()
        .ok_or_else(|| {
            part_invalid(
                &r.part,
                "closed path resource requires active ordinary program",
            )
        })?
        .definition;
    let report = scoped(&r.part, program.inspect_curve(&r.name))?;
    if !report.closed {
        return Err(part_invalid(
            &r.part,
            "closed path pattern rejects open curve resources",
        ));
    }
    let points = report
        .samples
        .into_iter()
        .map(|s| {
            std::array::from_fn(|i| {
                f64::from(r.frame.translation[i])
                    + (0..3)
                        .map(|j| f64::from(r.frame.rotation[i][j]) * s.position[j])
                        .sum::<f64>()
            })
        })
        .collect::<Vec<_>>();
    scoped(
        &r.part,
        geometry::validate(&points).map_err(DocumentError::Model),
    )?;
    Ok(points)
}
fn controls(p: &Pattern, values: &BTreeMap<String, f64>) -> Result<geometry::Controls> {
    let PatternKind::ClosedPath {
        distribution,
        offset,
        anchor,
        source_forward,
        source_up,
        target_up,
        orientation,
        roll,
        seam,
        ..
    } = &p.pattern
    else {
        return Err(invalid("pattern is not a closed path pattern"));
    };
    let distribution = match distribution {
        ClosedPathDistribution::Count { count } => {
            let n = count.eval(values)?;
            if !(0. ..=1024.).contains(&n) || n.fract() != 0. {
                return Err(invalid(
                    "closed path count must be exact integer in 0..1024",
                ));
            }
            geometry::Distribution::Count(n as usize)
        }
        ClosedPathDistribution::Spacing {
            spacing,
            closing_gap,
        } => geometry::Distribution::Spacing {
            spacing: spacing.eval(values)?,
            closing_gap: *closing_gap,
        },
    };
    Ok(geometry::Controls {
        distribution,
        offset: offset.eval(values)?,
        anchor: *anchor,
        source_forward: *source_forward,
        source_up: *source_up,
        target_up: *target_up,
        orientation: *orientation,
        roll: roll.eval(values)?,
        seam: *seam,
    })
}
pub(super) fn count(
    snapshot: &Snapshot,
    p: &Pattern,
    values: &BTreeMap<String, f64>,
) -> Result<usize> {
    let PatternKind::ClosedPath { resource: r, .. } = &p.pattern else {
        return Err(invalid("pattern is not a closed path pattern"));
    };
    let points = resource(snapshot, r)?;
    let length = scoped(
        &r.part,
        geometry::validate(&points).map_err(DocumentError::Model),
    )?;
    scoped(
        &r.part,
        geometry::station_count(length, controls(p, values)?.distribution)
            .map_err(DocumentError::Model),
    )
}
pub(super) fn report(
    snapshot: &Snapshot,
    p: &Pattern,
    values: &BTreeMap<String, f64>,
    id: &str,
    revision: u64,
) -> Result<ClosedPathPatternInspection> {
    let PatternKind::ClosedPath { resource: r, .. } = &p.pattern else {
        return Err(invalid("pattern is not a closed path pattern"));
    };
    let points = resource(snapshot, r)?;
    let report = scoped(
        &r.part,
        geometry::inspect(&points, &controls(p, values)?).map_err(DocumentError::Model),
    )?;
    let base = patterns::base_components(p, values)?;
    let stations = report
        .stations
        .into_iter()
        .enumerate()
        .map(|(index, s)| {
            let (t, r) = curve_asset_pattern::compose(&s, base);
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
        .collect::<Result<Vec<_>>>()?;
    let source = &snapshot.parts[&r.part].document;
    let instance = &snapshot.parts[&p.part].document;
    Ok(ClosedPathPatternInspection {
        entity_scope: "published_asset".into(),
        coordinate_space: "asset".into(),
        asset_id: id.into(),
        revision,
        pattern: p.name.clone(),
        resource: r.clone(),
        source_document_id: source.id().into(),
        source_revision: source.revision(),
        instance_part: p.part.clone(),
        instance_document_id: instance.id().into(),
        instance_revision: instance.revision(),
        length: report.length,
        authored_offset: report.authored_offset,
        wrapped_offset: report.wrapped_offset,
        spacing: report.spacing,
        cyclic_gaps: report.cyclic_gaps,
        seam: report.seam,
        stations,
    })
}
pub(super) fn reports(
    snapshot: &Snapshot,
    id: &str,
    revision: u64,
) -> Result<BTreeMap<String, ClosedPathPatternInspection>> {
    let values = patterns::values(snapshot)?;
    snapshot
        .patterns
        .iter()
        .filter(|p| matches!(p.pattern, PatternKind::ClosedPath { .. }))
        .map(|p| Ok((p.name.clone(), report(snapshot, p, &values, id, revision)?)))
        .collect()
}
impl AssetDocument {
    pub fn inspect_closed_path_pattern(
        &self,
        expected_revision: u64,
        pattern: &str,
    ) -> Result<ClosedPathPatternInspection> {
        self.guard(expected_revision)?;
        reports(&self.current, &self.id, self.revision)?
            .remove(pattern)
            .ok_or_else(|| invalid(format!("unknown closed path pattern {pattern:?}")))
    }
}
