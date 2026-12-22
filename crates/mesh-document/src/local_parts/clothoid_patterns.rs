//! Explicit ideal-arclength placement over a directly authored named clothoid.
use super::*;
use mesh_model::{clothoid::Sampler, curve_asset_pattern as geometry};
pub const UP_PARALLEL_TOLERANCE: f64 = 1e-6;
pub(super) struct Prepared {
    source: Sampler,
    frame: model::Frame,
    controls: geometry::Controls,
    count: usize,
}
fn vector(frame: &model::Frame, v: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| (0..3).map(|j| f64::from(frame.rotation[i][j]) * v[j]).sum())
}
fn unit(v: [f64; 3]) -> Result<[f64; 3]> {
    let n = v[0].hypot(v[1]).hypot(v[2]);
    if !n.is_finite() || n <= 1e-12 {
        return Err(invalid(
            "clothoid pattern axes must be finite and noncollapsed",
        ));
    }
    Ok(v.map(|x| x / n))
}
pub(super) fn prepare(
    snapshot: &Snapshot,
    p: &Pattern,
    values: &BTreeMap<String, f64>,
) -> Result<Prepared> {
    let PatternKind::Path { resource, .. } = &p.pattern else {
        return Err(invalid("clothoid source requires an open path pattern"));
    };
    name(&resource.part)?;
    name(&resource.name)?;
    resource
        .frame
        .validate()
        .map_err(|e| DocumentError::Model(e.into()))?;
    let part = snapshot
        .parts
        .get(&resource.part)
        .ok_or_else(|| part_invalid(&resource.part, "missing clothoid resource part"))?;
    let program = &part
        .document
        .content()
        .program
        .as_ref()
        .ok_or_else(|| {
            part_invalid(
                &resource.part,
                "clothoid resource requires active ordinary program",
            )
        })?
        .definition;
    let action = &program
        .steps
        .iter()
        .find(|s| s.name == resource.name)
        .ok_or_else(|| part_invalid(&resource.part, "missing top-level clothoid resource"))?
        .action;
    if !matches!(action, program::Action::DefineClothoid { .. }) {
        return Err(part_invalid(
            &resource.part,
            "resource.kind clothoid requires direct same-scope define_clothoid; derived or sampled sources are unsupported",
        ));
    }
    let source = scoped(
        &resource.part,
        crate::program_paths::clothoid_sampler_for_action(program, action),
    )?;
    let controls = path_patterns::controls(p, values)?;
    geometry::fixed_up_stations_at(&[], &controls).map_err(DocumentError::Model)?;
    let up = unit(controls.target_up)?;
    let n = unit(vector(&resource.frame, source.plane_normal()))?;
    let cross = [
        up[1] * n[2] - up[2] * n[1],
        up[2] * n[0] - up[0] * n[2],
        up[0] * n[1] - up[1] * n[0],
    ];
    if cross[0].hypot(cross[1]).hypot(cross[2]) > UP_PARALLEL_TOLERANCE {
        return Err(invalid(
            "analytic clothoid fixed_up requires target_up parallel or antiparallel to transformed plane normal within 1e-6 normalized cross magnitude",
        ));
    }
    let count =
        geometry::station_count(source.length(), &controls).map_err(DocumentError::Model)?;
    Ok(Prepared {
        source,
        frame: resource.frame.clone(),
        controls,
        count,
    })
}
impl Prepared {
    pub(super) fn count(&self) -> usize {
        self.count
    }
    pub(super) fn publish(
        &self,
        pattern: &Pattern,
        base: model::FrameComponents,
    ) -> Result<(f64, Vec<PathPatternStation>)> {
        let p = self;
        let length = p.source.length();
        let n = p.count;
        let end = length - p.controls.end_margin;
        let distances = (0..n)
            .map(|i| match p.controls.distribution {
                geometry::Distribution::Count(_) if i + 1 == n && n > 1 => end,
                geometry::Distribution::Count(_) => {
                    p.controls.start_margin
                        + if n <= 1 {
                            0.
                        } else {
                            (end - p.controls.start_margin) * i as f64 / (n - 1) as f64
                        }
                }
                geometry::Distribution::Spacing(s) => p.controls.start_margin + i as f64 * s,
            })
            .collect::<Vec<_>>();
        if distances.iter().any(|d| *d > end) {
            return Err(invalid("clothoid station exceeds ideal bounded domain"));
        }
        let mut samples = p
            .source
            .evaluate_many(&distances)
            .map_err(DocumentError::Model)?;
        let source_positions: Vec<_> = samples.iter().map(|s| s.position).collect();
        for s in &mut samples {
            let v = vector(&p.frame, s.position);
            s.position = std::array::from_fn(|i| f64::from(p.frame.translation[i]) + v[i]);
            s.tangent = vector(&p.frame, s.tangent);
        }
        let stations =
            geometry::fixed_up_stations_at(&samples, &p.controls).map_err(DocumentError::Model)?;
        let published = stations
            .into_iter()
            .zip(source_positions)
            .enumerate()
            .map(|(index, (s, source_position))| {
                let (t, r) = geometry::compose(&s, base);
                let frame =
                    model::checked_frame(t, r, pattern.tolerance).map_err(DocumentError::Model)?;
                model::validate_offset_translation(
                    frame.translation,
                    &model::OffsetTranslation {
                        origin: p.frame.translation,
                        source_rotation: p.frame.rotation,
                        source_position,
                        alignment_rotation: s.rotation,
                        anchor: p.controls.anchor,
                        base_translation: base.0,
                    },
                    pattern.tolerance,
                )
                .map_err(DocumentError::Model)?;
                Ok(PathPatternStation {
                    index,
                    instance: format!("{}[{index}]", pattern.name),
                    distance: s.distance,
                    position: s.position,
                    tangent: s.tangent,
                    frame,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        Ok((length, published))
    }
}
pub(super) fn count(
    snapshot: &Snapshot,
    p: &Pattern,
    values: &BTreeMap<String, f64>,
) -> Result<usize> {
    Ok(prepare(snapshot, p, values)?.count())
}
pub(super) fn publish(
    snapshot: &Snapshot,
    p: &Pattern,
    values: &BTreeMap<String, f64>,
    base: model::FrameComponents,
) -> Result<(f64, Vec<PathPatternStation>)> {
    prepare(snapshot, p, values)?.publish(p, base)
}
