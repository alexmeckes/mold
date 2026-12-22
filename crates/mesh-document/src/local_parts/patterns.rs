//! Retained instance recipes with stable index identity and bounded expansion.
use super::*;
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PatternRotation {
    pub pivot: [f64; 3],
    pub axis: [f64; 3],
    pub angle: Expression,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PatternKind {
    ClosedPath {
        resource: PatternResource,
        distribution: ClosedPathDistribution,
        offset: Expression,
        anchor: [f64; 3],
        source_forward: [f64; 3],
        source_up: [f64; 3],
        target_up: [f64; 3],
        orientation: PathOrientation,
        roll: Expression,
        seam: ClosedPathSeam,
    },
    Surface {
        target: SurfaceTarget,
        samples: Vec<[f64; 3]>,
        projection: mesh_model::conform::Projection,
        max_distance: f32,
        normal_policy: mesh_model::conform::NormalPolicy,
        ambiguity: mesh_model::conform::AmbiguityPolicy,
        anchor: [f64; 3],
        source_forward: [f64; 3],
        source_up: [f64; 3],
        target_forward: [f64; 3],
        normal_offset: Expression,
        roll: Expression,
    },
    Path {
        resource: PatternResource,
        distribution: PathDistribution,
        start_margin: Expression,
        end_margin: Expression,
        anchor: [f64; 3],
        source_forward: [f64; 3],
        source_up: [f64; 3],
        target_up: [f64; 3],
        orientation: PathOrientation,
        roll: Expression,
    },
    Linear {
        count: Expression,
        spacing: [Expression; 3],
    },
    Grid {
        counts: [Expression; 2],
        spacing: [[Expression; 3]; 2],
    },
    Radial {
        count: Expression,
        pivot: [f64; 3],
        axis: [f64; 3],
        angle_step: Expression,
    },
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Pattern {
    pub name: String,
    pub part: String,
    pub base_frame: model::Frame,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation: Option<PatternRotation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub translation: Option<[Expression; 3]>,
    pub pattern: PatternKind,
    pub tolerance: f64,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PatternMember {
    pub pattern: String,
    pub index: Vec<usize>,
}
impl Pattern {
    pub(super) fn expressions(&self) -> Vec<&Expression> {
        let mut expressions = vec![];
        if let Some(r) = &self.rotation {
            expressions.push(&r.angle);
        }
        if let Some(t) = &self.translation {
            expressions.extend(t);
        }
        match &self.pattern {
            PatternKind::ClosedPath {
                distribution,
                offset,
                roll,
                ..
            } => {
                expressions.extend([offset, roll]);
                match distribution {
                    ClosedPathDistribution::Count { count } => expressions.push(count),
                    ClosedPathDistribution::Spacing { spacing, .. } => expressions.push(spacing),
                }
            }
            PatternKind::Surface {
                normal_offset,
                roll,
                ..
            } => expressions.extend([normal_offset, roll]),
            PatternKind::Path {
                distribution,
                start_margin,
                end_margin,
                roll,
                ..
            } => {
                expressions.extend([start_margin, end_margin, roll]);
                match distribution {
                    PathDistribution::Count { count } => expressions.push(count),
                    PathDistribution::Spacing { spacing } => expressions.push(spacing),
                }
            }
            PatternKind::Linear { count, spacing } => {
                expressions.push(count);
                expressions.extend(spacing);
            }
            PatternKind::Grid { counts, spacing } => {
                expressions.extend(counts);
                expressions.extend(spacing.iter().flatten());
            }
            PatternKind::Radial {
                count, angle_step, ..
            } => {
                expressions.push(count);
                expressions.push(angle_step);
            }
        }
        expressions
    }
}
fn count(value: &Expression, values: &BTreeMap<String, f64>) -> Result<usize> {
    let n = value.eval(values)?;
    if !(0. ..=1024.).contains(&n) || n.fract() != 0. {
        return Err(invalid("pattern count must be an exact integer in 0..1024"));
    }
    Ok(n as usize)
}
fn expansion_count(
    snapshot: &Snapshot,
    pattern: &Pattern,
    values: &BTreeMap<String, f64>,
) -> Result<usize> {
    match &pattern.pattern {
        PatternKind::ClosedPath { .. } => closed_patterns::count(snapshot, pattern, values),
        PatternKind::Surface { samples, .. } => {
            if !(1..=16).contains(&samples.len()) {
                return Err(invalid("surface pattern requires 1..16 samples"));
            }
            Ok(samples.len())
        }
        PatternKind::Path { .. } => path_patterns::count(snapshot, pattern, values),
        PatternKind::Linear { count: n, .. } | PatternKind::Radial { count: n, .. } => {
            count(n, values)
        }
        PatternKind::Grid { counts, .. } => {
            let size = count(&counts[0], values)? * count(&counts[1], values)?;
            if size > 1024 {
                return Err(invalid("pattern grid instance budget 1024 exceeded"));
            }
            Ok(size)
        }
    }
}
fn preflight(
    snapshot: &Snapshot,
    values: &BTreeMap<String, f64>,
) -> Result<Vec<Option<clothoid_patterns::Prepared>>> {
    let mut prepared = Vec::new();
    let mut total = snapshot
        .authored_instances
        .as_ref()
        .unwrap_or(&snapshot.instances)
        .len();
    for p in &snapshot.patterns {
        let analytic = if matches!(
            &p.pattern,
            PatternKind::Path { resource, .. } if resource.kind == PatternResourceKind::Clothoid
        ) {
            Some(clothoid_patterns::prepare(snapshot, p, values)?)
        } else {
            None
        };
        total += if let Some(source) = &analytic {
            source.count()
        } else {
            expansion_count(snapshot, p, values)?
        };
        prepared.push(analytic);
        if total > 1024 {
            return Err(invalid("expanded asset instance budget 1024 exceeded"));
        }
    }
    Ok(prepared)
}
fn indices(
    snapshot: &Snapshot,
    pattern: &Pattern,
    values: &BTreeMap<String, f64>,
    analytic: Option<&clothoid_patterns::Prepared>,
) -> Result<Vec<Vec<usize>>> {
    match &pattern.pattern {
        PatternKind::ClosedPath { .. } => {
            Ok((0..closed_patterns::count(snapshot, pattern, values)?)
                .map(|i| vec![i])
                .collect())
        }
        PatternKind::Surface { samples, .. } => Ok((0..samples.len()).map(|i| vec![i]).collect()),
        PatternKind::Path { .. } => Ok((0..if let Some(p) = analytic {
            p.count()
        } else {
            path_patterns::count(snapshot, pattern, values)?
        })
            .map(|i| vec![i])
            .collect()),
        PatternKind::Linear { count: n, .. } | PatternKind::Radial { count: n, .. } => {
            Ok((0..count(n, values)?).map(|i| vec![i]).collect())
        }
        PatternKind::Grid { counts, .. } => {
            let rows = count(&counts[0], values)?;
            let cols = count(&counts[1], values)?;
            if rows * cols > 1024 {
                return Err(invalid("pattern grid instance budget 1024 exceeded"));
            }
            Ok((0..rows)
                .flat_map(|i| (0..cols).map(move |j| vec![i, j]))
                .collect())
        }
    }
}
fn member_name(pattern: &Pattern, index: &[usize]) -> String {
    if index.len() == 1 {
        format!("{}[{}]", pattern.name, index[0])
    } else {
        format!("{}[{},{}]", pattern.name, index[0], index[1])
    }
}
pub(super) fn values(snapshot: &Snapshot) -> Result<BTreeMap<String, f64>> {
    if snapshot.patterns.len() > 128 {
        return Err(invalid("asset pattern budget 128 exceeded"));
    }
    let empty = ParametricDefinition {
        parameters: BTreeMap::new(),
        derived: BTreeMap::new(),
        bindings: vec![],
    };
    snapshot
        .parametric
        .as_ref()
        .unwrap_or(&empty)
        .evaluate_subassemblies(
            &snapshot.patterns,
            &snapshot.surface_sockets,
            &snapshot.group_patterns,
        )
}
pub(super) fn membership(snapshot: &Snapshot) -> Result<BTreeMap<String, PatternMember>> {
    let values = values(snapshot)?;
    let prepared = preflight(snapshot, &values)?;
    let mut members = BTreeMap::new();
    let mut total = snapshot
        .authored_instances
        .as_ref()
        .unwrap_or(&snapshot.instances)
        .len();
    for (p, analytic) in snapshot.patterns.iter().zip(&prepared) {
        let ids = indices(snapshot, p, &values, analytic.as_ref())?;
        total += ids.len();
        if total > 1024 {
            return Err(invalid("expanded asset instance budget 1024 exceeded"));
        }
        for index in ids {
            members.insert(
                member_name(p, &index),
                PatternMember {
                    pattern: p.name.clone(),
                    index,
                },
            );
        }
    }
    Ok(members)
}
pub(super) fn prepare(candidate: &mut Snapshot, commands: &[Command]) -> Result<()> {
    if let Some(authored) = candidate.authored_instances.take() {
        candidate.instances = authored;
    }
    let mut seen = false;
    for c in commands {
        if let Command::SetPatterns { patterns } = c {
            if seen {
                return Err(invalid("one set_patterns command permitted per batch"));
            }
            seen = true;
            candidate.patterns = patterns.clone();
        }
    }
    if let Some(Command::SetInstances { instances }) = commands
        .iter()
        .rfind(|c| matches!(c, Command::SetInstances { .. }))
    {
        candidate.instances = instances.clone();
    }
    let values = values(candidate)?;
    // Path references/counts are resolved only after candidate part programs have
    // been defined/edited. Expression validation still precedes any execution.
    let mut total = candidate.instances.len();
    for p in &candidate.patterns {
        if !matches!(
            p.pattern,
            PatternKind::Path { .. } | PatternKind::ClosedPath { .. }
        ) {
            total += expansion_count(candidate, p, &values)?;
        }
    }
    if total > 1024 {
        return Err(invalid("expanded asset instance budget 1024 exceeded"));
    }
    Ok(())
}
pub(super) fn place(snapshot: &mut Snapshot) -> Result<()> {
    place_patterns(snapshot, None)
}

/// The parameter classifier has proved unchanged source documents and identical
/// evaluated controls for every retained pattern. Counts, indices and names still
/// pass through the same preflight as full placement before any frame is reused.
pub(super) fn replace_patterns(
    snapshot: &mut Snapshot,
    before: &Snapshot,
    dirty: &BTreeSet<String>,
) -> Result<()> {
    place_patterns(snapshot, Some((before, dirty)))
}

fn place_patterns(
    snapshot: &mut Snapshot,
    reuse: Option<(&Snapshot, &BTreeSet<String>)>,
) -> Result<()> {
    if let Some(authored) = snapshot.authored_instances.take() {
        snapshot.instances = authored;
    }
    let values = values(snapshot)?;
    let prepared = preflight(snapshot, &values)?;
    let mut pattern_names = BTreeSet::new();
    let mut names: BTreeSet<_> = snapshot.instances.iter().map(|i| i.name.clone()).collect();
    let mut total = snapshot.instances.len();
    let mut expanded = vec![];
    // Preflight every output count and name before allocating any instance frames.
    for (p, analytic) in snapshot.patterns.iter().zip(&prepared) {
        name(&p.name)?;
        name(&p.part)?;
        if !pattern_names.insert(&p.name) {
            return Err(invalid("duplicate asset pattern name"));
        }
        if !snapshot.parts.contains_key(&p.part) {
            return Err(part_invalid(&p.part, "missing pattern part"));
        }
        p.base_frame
            .validate()
            .map_err(|e| DocumentError::Model(e.into()))?;
        parametric::check_tolerance(p.tolerance)?;
        let ids = indices(snapshot, p, &values, analytic.as_ref())?;
        total += ids.len();
        if total > 1024 {
            return Err(invalid("expanded asset instance budget 1024 exceeded"));
        }
        for index in &ids {
            let n = member_name(p, index);
            name(&n)?;
            if !names.insert(n) {
                return Err(invalid(
                    "generated pattern name collides with another instance",
                ));
            }
        }
        expanded.push(ids);
    }
    let mut generated = Vec::with_capacity(total);
    let retained: BTreeMap<_, _> = reuse
        .into_iter()
        .flat_map(|(before, _)| &before.instances)
        .map(|instance| (instance.name.as_str(), instance))
        .collect();
    for ((p, ids), analytic) in snapshot.patterns.iter().zip(expanded).zip(&prepared) {
        if reuse.is_some_and(|(_, dirty)| !dirty.contains(&p.name)) {
            for index in ids {
                let member = member_name(p, &index);
                let instance = retained
                    .get(member.as_str())
                    .ok_or_else(|| invalid("prepared pattern correspondence changed"))?;
                generated.push((**instance).clone());
            }
            continue;
        }
        let (translation, rotation) = base_components(p, &values)?;
        if matches!(p.pattern, PatternKind::ClosedPath { .. }) {
            for station in closed_patterns::report(snapshot, p, &values, "", 0)?.stations {
                generated.push(model::Instance {
                    name: station.instance,
                    part: p.part.clone(),
                    placement: model::Placement::Frame {
                        frame: station.frame,
                    },
                });
            }
            continue;
        }
        if matches!(p.pattern, PatternKind::Surface { .. }) {
            for sample in surface_attachments::pattern_samples(snapshot, p, &values)? {
                generated.push(model::Instance {
                    name: sample.instance,
                    part: p.part.clone(),
                    placement: model::Placement::Frame {
                        frame: sample.frame,
                    },
                });
            }
            continue;
        }
        if matches!(p.pattern, PatternKind::Path { .. }) {
            let stations = if let Some(source) = analytic {
                source.publish(p, (translation, rotation))?.1
            } else {
                path_patterns::stations(snapshot, p, &values, (translation, rotation))?
            };
            for station in stations {
                generated.push(model::Instance {
                    name: station.instance,
                    part: p.part.clone(),
                    placement: model::Placement::Frame {
                        frame: station.frame,
                    },
                });
            }
            continue;
        }
        // Validate static axes even when a count is zero.
        if let PatternKind::Radial { pivot, axis, .. } = &p.pattern {
            model::pivoted_components(translation, rotation, *pivot, *axis, 0.)
                .map_err(DocumentError::Model)?;
        }
        let spacing: Vec<[f64; 3]> = match &p.pattern {
            PatternKind::Linear { spacing, .. } => vec![eval_vector(spacing, &values)?],
            PatternKind::Grid { spacing, .. } => vec![
                eval_vector(&spacing[0], &values)?,
                eval_vector(&spacing[1], &values)?,
            ],
            PatternKind::Radial { .. }
            | PatternKind::Path { .. }
            | PatternKind::Surface { .. }
            | PatternKind::ClosedPath { .. } => {
                vec![]
            }
        };
        for index in ids {
            let (position, orientation) = match &p.pattern {
                PatternKind::Radial {
                    pivot,
                    axis,
                    angle_step,
                    ..
                } => model::pivoted_components(
                    translation,
                    rotation,
                    *pivot,
                    *axis,
                    index[0] as f64 * angle_step.eval(&values)?,
                )
                .map_err(DocumentError::Model)?,
                _ => (
                    std::array::from_fn(|k| {
                        translation[k]
                            + index
                                .iter()
                                .enumerate()
                                .map(|(j, i)| *i as f64 * spacing[j][k])
                                .sum::<f64>()
                    }),
                    rotation,
                ),
            };
            let frame = model::checked_frame(position, orientation, p.tolerance)
                .map_err(DocumentError::Model)?;
            generated.push(model::Instance {
                name: member_name(p, &index),
                part: p.part.clone(),
                placement: model::Placement::Frame { frame },
            });
        }
    }
    if !snapshot.patterns.is_empty() {
        snapshot.authored_instances = Some(snapshot.instances.clone());
        generated.append(&mut snapshot.instances);
        snapshot.instances = generated;
    }
    Ok(())
}
fn eval_vector(expressions: &[Expression; 3], values: &BTreeMap<String, f64>) -> Result<[f64; 3]> {
    Ok([
        expressions[0].eval(values)?,
        expressions[1].eval(values)?,
        expressions[2].eval(values)?,
    ])
}
pub(super) fn retain_authored(snapshot: &mut Snapshot) {
    if let Some(authored) = &mut snapshot.authored_instances {
        for instance in authored {
            if let Some(evaluated) = snapshot.instances.iter().find(|i| i.name == instance.name) {
                *instance = evaluated.clone();
            }
        }
    }
}

pub(super) fn dependencies(snapshot: &Snapshot) -> BTreeMap<String, Vec<String>> {
    let mut graph = snapshot
        .parametric
        .as_ref()
        .map(ParametricDefinition::dependencies)
        .unwrap_or_default();
    for pattern in &snapshot.patterns {
        let mut refs = BTreeSet::new();
        for expr in pattern.expressions() {
            let _ = expr.check(1, &mut 0, &mut refs);
        }
        if let PatternKind::Surface { target, .. } = &pattern.pattern {
            refs.insert(format!("part:{}:surface", target.part));
        }
        if let PatternKind::Path { resource, .. } | PatternKind::ClosedPath { resource, .. } =
            &pattern.pattern
        {
            refs.insert(format!("part:{}:resource:{}", resource.part, resource.name));
        }
        graph.insert(
            format!("pattern:{}", pattern.name),
            refs.into_iter().collect(),
        );
    }
    for socket in &snapshot.surface_sockets {
        let mut refs = BTreeSet::from([format!("part:{}:surface", socket.part)]);
        for expr in socket.expressions() {
            let _ = expr.check(1, &mut 0, &mut refs);
        }
        graph.insert(
            format!("surface_socket:{}:{}", socket.part, socket.name),
            refs.into_iter().collect(),
        );
    }
    subassemblies::dependencies(snapshot, &mut graph);
    graph
}

pub(super) fn base_components(
    p: &Pattern,
    values: &BTreeMap<String, f64>,
) -> Result<model::FrameComponents> {
    let mut translation = p.base_frame.translation.map(f64::from);
    let mut rotation = p.base_frame.rotation.map(|r| r.map(f64::from));
    if let Some(r) = &p.rotation {
        (translation, rotation) = model::pivoted_components(
            translation,
            rotation,
            r.pivot,
            r.axis,
            r.angle.eval(values)?,
        )
        .map_err(DocumentError::Model)?;
    }
    if let Some(t) = &p.translation {
        translation = eval_vector(t, values)?;
    }
    Ok((translation, rotation))
}
