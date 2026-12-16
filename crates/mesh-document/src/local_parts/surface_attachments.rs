//! Surface-driven instances and geometry-derived part-local sockets.
use super::*;
use mesh_model::{conform, surface_asset_attachment as geometry};
use std::collections::BTreeSet;
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SurfaceTarget {
    pub part: String,
    pub target: program::Target,
    #[serde(default)]
    pub frame: model::Frame,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SurfaceSocket {
    pub part: String,
    pub name: String,
    pub target: program::Target,
    pub sample: [f64; 3],
    pub projection: conform::Projection,
    pub max_distance: f32,
    pub normal_policy: conform::NormalPolicy,
    pub ambiguity: conform::AmbiguityPolicy,
    pub forward: [f64; 3],
    pub normal_offset: Expression,
    pub roll: Expression,
    pub tolerance: f64,
}
impl SurfaceSocket {
    pub(super) fn expressions(&self) -> [&Expression; 2] {
        [&self.normal_offset, &self.roll]
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct SurfacePatternSample {
    pub coordinate_space: String,
    pub frame_space: String,
    pub index: usize,
    pub instance: String,
    pub origin: [f64; 3],
    pub contact: conform::ProjectionSample,
    pub contact_vertices: [mesh_model::VertexId; 3],
    pub normal_vertices: [mesh_model::VertexId; 3],
    pub frame: model::Frame,
}
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct SurfacePatternInspection {
    pub entity_scope: String,
    pub coordinate_space: String,
    pub asset_id: String,
    pub revision: u64,
    pub pattern: String,
    pub target: SurfaceTarget,
    pub source_document_id: String,
    pub source_revision: u64,
    pub instance_part: String,
    pub instance_document_id: String,
    pub instance_revision: u64,
    pub samples: Vec<SurfacePatternSample>,
}
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct SurfaceSocketInspection {
    pub entity_scope: String,
    pub coordinate_space: String,
    pub frame_space: String,
    pub definition: SurfaceSocket,
    pub source_document_id: String,
    pub source_revision: u64,
    pub contact: conform::ProjectionSample,
    pub contact_vertices: [mesh_model::VertexId; 3],
    pub normal_vertices: [mesh_model::VertexId; 3],
    pub frame: model::Frame,
}
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct SurfaceSocketsInspection {
    pub entity_scope: String,
    pub asset_id: String,
    pub revision: u64,
    pub sockets: Vec<SurfaceSocketInspection>,
}
fn faces(
    snapshot: &Snapshot,
    part: &str,
    target: &program::Target,
) -> Result<Vec<mesh_model::FaceId>> {
    if target.entity_kind != crate::EntityKind::Face {
        return Err(part_invalid(
            part,
            "surface attachment requires a face target",
        ));
    }
    scoped(part, targets::validate_structure(target))?;
    let p = snapshot
        .parts
        .get(part)
        .ok_or_else(|| part_invalid(part, "missing surface target part"))?;
    let selected = scoped(part, targets::resolve(p.document.content(), target))?;
    selected
        .entities
        .into_iter()
        .map(|e| match e {
            crate::EntityRef::Face(f) => Ok(f),
            _ => Err(part_invalid(part, "surface target resolved a non-face")),
        })
        .collect()
}
pub(super) fn pattern_samples(
    snapshot: &Snapshot,
    p: &Pattern,
    values: &BTreeMap<String, f64>,
) -> Result<Vec<SurfacePatternSample>> {
    let PatternKind::Surface {
        target,
        samples,
        projection,
        max_distance,
        normal_policy,
        ambiguity,
        anchor,
        source_forward,
        source_up,
        target_forward,
        normal_offset,
        roll,
    } = &p.pattern
    else {
        return Err(invalid("pattern is not a surface pattern"));
    };
    let fs = faces(snapshot, &target.part, &target.target)?;
    let source = &snapshot.parts[&target.part].document;
    let controls = geometry::Controls {
        projection: projection.clone(),
        max_distance: *max_distance,
        normal_policy: *normal_policy,
        ambiguity: *ambiguity,
        anchor: *anchor,
        source_forward: *source_forward,
        source_up: *source_up,
        target_forward: *target_forward,
        normal_offset: normal_offset.eval(values)?,
        roll: roll.eval(values)?,
    };
    let hits = scoped(
        &target.part,
        geometry::inspect(source.mesh(), &fs, samples, &controls).map_err(DocumentError::Model),
    )?;
    let base = patterns::base_components(p, values)?;
    hits.into_iter()
        .enumerate()
        .map(|(index, h)| {
            let frame = scoped(
                &target.part,
                geometry::frame(&h, base, &target.frame, p.tolerance).map_err(DocumentError::Model),
            )?;
            Ok(SurfacePatternSample {
                coordinate_space: "target_part_local".into(),
                frame_space: "asset".into(),
                index,
                instance: format!("{}[{index}]", p.name),
                origin: h.origin,
                contact_vertices: h.contact_vertices,
                normal_vertices: h.normal_vertices,
                contact: h.contact,
                frame,
            })
        })
        .collect()
}
pub(super) fn pattern_reports(
    snapshot: &Snapshot,
    id: &str,
    revision: u64,
) -> Result<BTreeMap<String, SurfacePatternInspection>> {
    let values = patterns::values(snapshot)?;
    let mut out = BTreeMap::new();
    for p in &snapshot.patterns {
        let PatternKind::Surface { target, .. } = &p.pattern else {
            continue;
        };
        let samples = pattern_samples(snapshot, p, &values)?;
        let source = &snapshot.parts[&target.part].document;
        let instance = &snapshot.parts[&p.part].document;
        out.insert(
            p.name.clone(),
            SurfacePatternInspection {
                entity_scope: "published_asset".into(),
                coordinate_space: "target_part_local".into(),
                asset_id: id.into(),
                revision,
                pattern: p.name.clone(),
                target: target.clone(),
                source_document_id: source.id().into(),
                source_revision: source.revision(),
                instance_part: p.part.clone(),
                instance_document_id: instance.id().into(),
                instance_revision: instance.revision(),
                samples,
            },
        );
    }
    Ok(out)
}
pub(super) fn socket_reports(snapshot: &Snapshot) -> Result<Vec<SurfaceSocketInspection>> {
    let values = patterns::values(snapshot)?;
    snapshot
        .surface_sockets
        .iter()
        .map(|s| {
            let fs = faces(snapshot, &s.part, &s.target)?;
            let source = &snapshot.parts[&s.part].document;
            let c = geometry::Controls {
                projection: s.projection.clone(),
                max_distance: s.max_distance,
                normal_policy: s.normal_policy,
                ambiguity: s.ambiguity,
                anchor: [0.; 3],
                source_forward: [1., 0., 0.],
                source_up: [0., 0., 1.],
                target_forward: s.forward,
                normal_offset: s.normal_offset.eval(&values)?,
                roll: s.roll.eval(&values)?,
            };
            let hit = scoped(
                &s.part,
                geometry::inspect(source.mesh(), &fs, &[s.sample], &c)
                    .map_err(DocumentError::Model),
            )?
            .remove(0);
            let identity = model::Frame::default();
            let frame = scoped(
                &s.part,
                geometry::frame(
                    &hit,
                    ([0.; 3], identity.rotation.map(|r| r.map(f64::from))),
                    &identity,
                    s.tolerance,
                )
                .map_err(DocumentError::Model),
            )?;
            Ok(SurfaceSocketInspection {
                entity_scope: "published_asset".into(),
                coordinate_space: "target_part_local".into(),
                frame_space: "part_local".into(),
                definition: s.clone(),
                source_document_id: source.id().into(),
                source_revision: source.revision(),
                contact_vertices: hit.contact_vertices,
                normal_vertices: hit.normal_vertices,
                contact: hit.contact,
                frame,
            })
        })
        .collect()
}
pub(super) fn clear_evaluated(snapshot: &mut Snapshot) {
    for s in &snapshot.surface_sockets {
        if let Some(p) = snapshot.parts.get_mut(&s.part) {
            p.sockets.remove(&s.name);
        }
    }
}
pub(super) fn prepare(snapshot: &mut Snapshot, commands: &[Command]) -> Result<()> {
    clear_evaluated(snapshot);
    let mut seen = false;
    for command in commands {
        if let Command::SetSurfaceSockets { sockets } = command {
            if seen {
                return Err(invalid(
                    "one set_surface_sockets command permitted per batch",
                ));
            }
            seen = true;
            snapshot.surface_sockets = sockets.clone();
        }
    }
    if snapshot.surface_sockets.len() > 128 {
        return Err(invalid("surface socket definition budget 128 exceeded"));
    }
    let mut names = BTreeSet::new();
    for s in &snapshot.surface_sockets {
        name(&s.part)?;
        name(&s.name)?;
        parametric::check_tolerance(s.tolerance)?;
        if !names.insert((&s.part, &s.name)) {
            return Err(part_invalid(&s.part, "duplicate surface socket name"));
        }
        scoped(&s.part, targets::validate_structure(&s.target))?;
        if let Some(definition) = &snapshot.parametric
            && definition.bindings.iter().any(|b| {
                matches!(
                    b,
                    Binding::SocketTranslation { part, socket, .. }
                        if part == &s.part && socket == &s.name
                )
            })
        {
            return Err(part_invalid(
                &s.part,
                "geometry-derived socket conflicts with asset socket binding",
            ));
        }
    }
    Ok(())
}
pub(super) fn place(snapshot: &mut Snapshot) -> Result<()> {
    // Reject conflicts even when there are no generated instances.
    for s in &snapshot.surface_sockets {
        if snapshot
            .parts
            .get(&s.part)
            .is_some_and(|p| p.sockets.contains_key(&s.name))
        {
            return Err(part_invalid(
                &s.part,
                "geometry-derived socket cannot overwrite authored socket",
            ));
        }
        if let Some(d) = &snapshot.parametric
            && d.bindings.iter().any(|b| {
                matches!(
                    b,
                    Binding::SocketTranslation { part, socket, .. }
                        if part == &s.part && socket == &s.name
                )
            })
        {
            return Err(part_invalid(
                &s.part,
                "geometry-derived socket conflicts with asset socket binding",
            ));
        }
    }
    for report in socket_reports(snapshot)? {
        let s = report.definition;
        let p = snapshot
            .parts
            .get_mut(&s.part)
            .expect("resolved socket source");
        p.sockets.insert(s.name, report.frame);
        check_sockets(&p.sockets)?;
    }
    Ok(())
}
impl AssetDocument {
    pub fn inspect_surface_pattern(
        &self,
        expected_revision: u64,
        pattern: &str,
    ) -> Result<SurfacePatternInspection> {
        self.guard(expected_revision)?;
        pattern_reports(&self.current, &self.id, self.revision)?
            .remove(pattern)
            .ok_or_else(|| invalid(format!("unknown surface pattern {pattern:?}")))
    }
    pub fn inspect_surface_sockets(
        &self,
        expected_revision: u64,
    ) -> Result<SurfaceSocketsInspection> {
        self.guard(expected_revision)?;
        Ok(SurfaceSocketsInspection {
            entity_scope: "published_asset".into(),
            asset_id: self.id.clone(),
            revision: self.revision,
            sockets: socket_reports(&self.current)?,
        })
    }
}
