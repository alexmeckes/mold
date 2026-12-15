//! Shared groups retain prototype references; expansion never copies source documents.
use super::*;
use mesh_model::subassemblies as hierarchy;
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Group {
    pub name: String,
    pub origin: hierarchy::Frame64,
    #[serde(default)]
    pub sockets: BTreeMap<String, hierarchy::Frame64>,
    pub members: Vec<GroupMember>,
    pub tolerance: f64,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum GroupMember {
    Instance { name: String },
    Pattern { name: String },
    GroupInstance { instance: GroupInstance },
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GroupInstance {
    pub name: String,
    pub group: String,
    pub placement: GroupPlacement,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum GroupPlacement {
    Frame {
        frame: hierarchy::Frame64,
    },
    Snap {
        target_instance: String,
        target_socket: String,
        source_socket: String,
        #[serde(default)]
        offset: hierarchy::Frame64,
    },
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum GroupPatternKind {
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
pub struct GroupPattern {
    pub name: String,
    pub group: String,
    pub base_frame: hierarchy::Frame64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation: Option<PatternRotation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub translation: Option<[Expression; 3]>,
    pub pattern: GroupPatternKind,
    pub tolerance: f64,
}
impl GroupPattern {
    pub(super) fn expressions(&self) -> Vec<&Expression> {
        let mut result = vec![];
        if let Some(r) = &self.rotation {
            result.push(&r.angle);
        }
        if let Some(t) = &self.translation {
            result.extend(t);
        }
        match &self.pattern {
            GroupPatternKind::Linear { count, spacing } => {
                result.push(count);
                result.extend(spacing);
            }
            GroupPatternKind::Grid { counts, spacing } => {
                result.extend(counts);
                result.extend(spacing.iter().flatten());
            }
            GroupPatternKind::Radial {
                count, angle_step, ..
            } => result.extend([count, angle_step]),
        }
        result
    }
}
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct PartSourceIdentity {
    pub document_id: String,
    pub revision: u64,
}
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct SubassembliesInspection {
    pub asset_id: String,
    pub revision: u64,
    pub entity_scope: String,
    pub coordinate_space: String,
    pub groups: Vec<Group>,
    pub group_instances: Vec<GroupInstance>,
    pub group_patterns: Vec<GroupPattern>,
    pub part_sources: BTreeMap<String, PartSourceIdentity>,
    pub dependency_graph: BTreeMap<String, Vec<String>>,
    pub resolved: hierarchy::Output,
}
impl AssetDocument {
    pub fn resolve_hierarchy(&self) -> Result<hierarchy::Output> {
        self.resolved_hierarchy(true)
    }
    pub fn inspect_subassemblies(&self, expected_revision: u64) -> Result<SubassembliesInspection> {
        self.guard(expected_revision)?;
        Ok(inspection_with_hierarchy(
            &self.current,
            &self.id,
            self.revision,
            "published_asset",
            self.resolved_hierarchy(false)?,
        ))
    }
}
// The hierarchy comes from validation of this same immutable snapshot. Preview
// can move its candidate result here instead of resolving and validating again.
pub(super) fn inspection_with_hierarchy(
    snapshot: &Snapshot,
    asset_id: &str,
    revision: u64,
    entity_scope: &str,
    resolved: hierarchy::Output,
) -> SubassembliesInspection {
    SubassembliesInspection {
        asset_id: asset_id.into(),
        revision,
        entity_scope: entity_scope.into(),
        coordinate_space: "asset".into(),
        groups: snapshot.groups.clone(),
        group_instances: snapshot.group_instances.clone(),
        group_patterns: snapshot.group_patterns.clone(),
        part_sources: snapshot
            .parts
            .iter()
            .map(|(name, p)| {
                (
                    name.clone(),
                    PartSourceIdentity {
                        document_id: p.document.id().into(),
                        revision: p.document.revision(),
                    },
                )
            })
            .collect(),
        dependency_graph: patterns::dependencies(snapshot),
        resolved,
    }
}
pub(super) fn prepare(snapshot: &mut Snapshot, commands: &[Command]) -> Result<()> {
    let mut seen = BTreeSet::new();
    for command in commands {
        match command {
            Command::SetGroups { groups } => {
                if !seen.insert(0) {
                    return Err(invalid("one set_groups command permitted per batch"));
                }
                snapshot.groups = groups.clone();
            }
            Command::SetGroupInstances { instances } => {
                if !seen.insert(1) {
                    return Err(invalid(
                        "one set_group_instances command permitted per batch",
                    ));
                }
                snapshot.group_instances = instances.clone();
            }
            Command::SetGroupPatterns { patterns } => {
                if !seen.insert(2) {
                    return Err(invalid(
                        "one set_group_patterns command permitted per batch",
                    ));
                }
                snapshot.group_patterns = patterns.clone();
            }
            _ => {}
        }
    }
    if snapshot.groups.len() > 128
        || snapshot.group_patterns.len() > 128
        || snapshot.group_instances.len() > 1024
    {
        return Err(invalid(
            "subassembly group/pattern/instance budget 128/128/1024 exceeded",
        ));
    }
    Ok(())
}
fn checked_count(e: &Expression, values: &BTreeMap<String, f64>) -> Result<usize> {
    let n = e.eval(values)?;
    if !(0. ..=1024.).contains(&n) || n.fract() != 0. {
        return Err(invalid(
            "group pattern count must be an exact integer in 0..1024",
        ));
    }
    Ok(n as usize)
}
fn vector(e: &[Expression; 3], values: &BTreeMap<String, f64>) -> Result<[f64; 3]> {
    Ok([e[0].eval(values)?, e[1].eval(values)?, e[2].eval(values)?])
}
fn group_frames(
    p: &GroupPattern,
    values: &BTreeMap<String, f64>,
) -> Result<Vec<(Vec<usize>, hierarchy::Frame64)>> {
    p.base_frame.validate().map_err(DocumentError::Model)?;
    parametric::check_tolerance(p.tolerance)?;
    let mut position = p.base_frame.translation;
    let mut rotation = p.base_frame.rotation;
    if let Some(r) = &p.rotation {
        (position, rotation) =
            model::pivoted_components(position, rotation, r.pivot, r.axis, r.angle.eval(values)?)
                .map_err(DocumentError::Model)?;
    }
    if let Some(t) = &p.translation {
        position = vector(t, values)?;
    }
    let (indices, spacing) = match &p.pattern {
        GroupPatternKind::Linear { count, spacing } => (
            (0..checked_count(count, values)?)
                .map(|i| vec![i])
                .collect::<Vec<_>>(),
            vec![vector(spacing, values)?],
        ),
        GroupPatternKind::Grid { counts, spacing } => {
            let rows = checked_count(&counts[0], values)?;
            let cols = checked_count(&counts[1], values)?;
            if rows * cols > 1024 {
                return Err(invalid("group grid instance budget 1024 exceeded"));
            }
            (
                (0..rows)
                    .flat_map(|i| (0..cols).map(move |j| vec![i, j]))
                    .collect(),
                vec![vector(&spacing[0], values)?, vector(&spacing[1], values)?],
            )
        }
        GroupPatternKind::Radial {
            count, pivot, axis, ..
        } => {
            model::pivoted_components(position, rotation, *pivot, *axis, 0.)
                .map_err(DocumentError::Model)?;
            (
                (0..checked_count(count, values)?)
                    .map(|i| vec![i])
                    .collect(),
                vec![],
            )
        }
    };
    indices
        .into_iter()
        .map(|index| {
            let (translation, rotation) = match &p.pattern {
                GroupPatternKind::Radial {
                    pivot,
                    axis,
                    angle_step,
                    ..
                } => model::pivoted_components(
                    position,
                    rotation,
                    *pivot,
                    *axis,
                    index[0] as f64 * angle_step.eval(values)?,
                )
                .map_err(DocumentError::Model)?,
                _ => (
                    std::array::from_fn(|k| {
                        position[k]
                            + index
                                .iter()
                                .enumerate()
                                .map(|(j, i)| *i as f64 * spacing[j][k])
                                .sum::<f64>()
                    }),
                    rotation,
                ),
            };
            let frame = hierarchy::Frame64 {
                translation,
                rotation,
            };
            frame.validate().map_err(DocumentError::Model)?;
            Ok((index, frame))
        })
        .collect()
}
fn placement(
    instance: &GroupInstance,
    groups: &BTreeMap<String, &Group>,
    earlier: &BTreeMap<String, (hierarchy::Frame64, BTreeMap<String, hierarchy::Frame64>)>,
) -> Result<hierarchy::Frame64> {
    name(&instance.name)?;
    name(&instance.group)?;
    let source = groups
        .get(&instance.group)
        .ok_or_else(|| invalid("unknown subassembly group"))?;
    match &instance.placement {
        GroupPlacement::Frame { frame } => {
            frame.validate().map_err(DocumentError::Model)?;
            Ok(frame.clone())
        }
        GroupPlacement::Snap {
            target_instance,
            target_socket,
            source_socket,
            offset,
        } => {
            offset.validate().map_err(DocumentError::Model)?;
            let (target,sockets)=earlier.get(target_instance).ok_or_else(||invalid("group snap target must be an earlier visible sibling instance; hidden prototypes and cross-scope references reject"))?;
            let target_socket = sockets
                .get(target_socket)
                .ok_or_else(|| invalid("unknown group snap target socket"))?;
            let source_socket = source
                .sockets
                .get(source_socket)
                .ok_or_else(|| invalid("unknown group snap source socket"))?;
            let socket = source.origin.inverse().compose(source_socket);
            Ok(target
                .compose(target_socket)
                .compose(offset)
                .compose(&socket.inverse()))
        }
    }
}
fn group_sockets(group: &Group) -> BTreeMap<String, hierarchy::Frame64> {
    group
        .sockets
        .iter()
        .map(|(name, frame)| (name.clone(), group.origin.inverse().compose(frame)))
        .collect()
}
type Earlier = BTreeMap<String, (hierarchy::Frame64, BTreeMap<String, hierarchy::Frame64>)>;

#[derive(Clone)]
struct PatternRoots {
    name: String,
    roots: Vec<hierarchy::Child>,
}

/// Immutable source/group proof plus root metadata. Only the current document
/// owns this cache; retained history and native snapshots contain no caches.
pub(super) struct Preparation {
    hierarchy: hierarchy::PreparedHierarchy,
    prefix: Vec<hierarchy::Child>,
    patterns: Vec<PatternRoots>,
    earlier: Earlier,
    names: BTreeSet<String>,
}
impl Preparation {
    pub(super) fn output(&self) -> &hierarchy::Output {
        self.hierarchy.output()
    }
}

pub(super) fn prepare_hierarchy(
    snapshot: &Snapshot,
) -> Result<(hierarchy::Output, Option<Arc<Preparation>>)> {
    let _timing = mesh_model::stage_timing::Stage::new("asset_hierarchy_prepare");
    let base = {
        let _timing = mesh_model::stage_timing::Stage::new("asset_prototype_resolution");
        super::resolve_prototypes(snapshot, false)?
    };
    compose_hierarchy(snapshot, base)
}

/// The parameter classifier proves that all source documents are unchanged.
/// Only their immutable mesh proof is reused: socket maps and every ordinary
/// placement (including regenerated pattern members) are resolved again, and all
/// group definitions, ordered snap data and hierarchy nodes are rebuilt below.
pub(super) fn replace_bindings(
    snapshot: &Snapshot,
    before: &Preparation,
) -> Result<Arc<Preparation>> {
    if snapshot.parts.len() > 128 || snapshot.instances.len() > 1024 {
        return Err(invalid("local asset part/instance budget exceeded"));
    }
    let mut sockets = BTreeMap::new();
    for (part, p) in &snapshot.parts {
        name(part)?;
        check_sockets(&p.sockets)?;
        sockets.insert(part.clone(), p.sockets.clone());
    }
    let base = before
        .hierarchy
        .prepared_base()
        .replace_bindings(sockets, &snapshot.instances)
        .map_err(DocumentError::Model)?;
    let (_, preparation) = compose_hierarchy(snapshot, PrototypeOutput::Prepared(base))?;
    preparation.ok_or_else(|| invalid("prepared subassembly structure changed"))
}

fn compose_hierarchy(
    snapshot: &Snapshot,
    base: PrototypeOutput,
) -> Result<(hierarchy::Output, Option<Arc<Preparation>>)> {
    let _timing = mesh_model::stage_timing::Stage::new("asset_hierarchy_placements");
    if snapshot.groups.is_empty()
        && snapshot.group_instances.is_empty()
        && snapshot.group_patterns.is_empty()
    {
        let base = match base {
            PrototypeOutput::Resolved(output) => output,
            PrototypeOutput::Prepared(prepared) => prepared.output().clone(),
        };
        return Ok((
            hierarchy::Output {
                assembly: base,
                nodes: vec![],
            },
            None,
        ));
    }
    if snapshot.groups.len() > 128
        || snapshot.group_patterns.len() > 128
        || snapshot.group_instances.len() > 1024
    {
        return Err(invalid(
            "subassembly group/pattern/instance budget 128/128/1024 exceeded",
        ));
    }
    let values = patterns::values(snapshot)?;
    let membership = patterns::membership(snapshot)?;
    let base_output = base.output();
    let prototypes: BTreeMap<_, _> = base_output
        .instances
        .iter()
        .map(|i| (i.name.as_str(), i))
        .collect();
    let mut groups = BTreeMap::new();
    for group in &snapshot.groups {
        name(&group.name)?;
        group.origin.validate().map_err(DocumentError::Model)?;
        parametric::check_tolerance(group.tolerance)?;
        if group.members.is_empty() || group.members.len() > 1024 || group.sockets.len() > 128 {
            return Err(invalid(
                "group requires 1..1024 members and at most 128 sockets",
            ));
        }
        for (socket, frame) in &group.sockets {
            name(socket)?;
            frame.validate().map_err(DocumentError::Model)?;
        }
        if groups.insert(group.name.clone(), group).is_some() {
            return Err(invalid("duplicate subassembly group"));
        }
    }
    let mut consumed = BTreeSet::new();
    let mut definitions = vec![];
    for group in &snapshot.groups {
        let mut children = vec![];
        let mut earlier = BTreeMap::new();
        let mut names = BTreeSet::new();
        let mut refs = BTreeSet::new();
        for member in &group.members {
            match member {
                GroupMember::Instance { name: member_name } => {
                    name(member_name)?;
                    if membership.contains_key(member_name) {
                        return Err(invalid(
                            "group generated members require a whole pattern reference",
                        ));
                    }
                    let prototype = prototypes
                        .get(member_name.as_str())
                        .ok_or_else(|| invalid("unknown group prototype instance"))?;
                    if !names.insert(member_name.clone()) {
                        return Err(invalid("duplicate group member name"));
                    }
                    consumed.insert(member_name.clone());
                    earlier.insert(
                        member_name.clone(),
                        (
                            hierarchy::Frame64::from(&prototype.frame),
                            base_output.parts[&prototype.part]
                                .sockets
                                .iter()
                                .map(|(n, f)| (n.clone(), hierarchy::Frame64::from(f)))
                                .collect(),
                        ),
                    );
                    children.push(hierarchy::Child {
                        path: hierarchy::PathSegment::Named {
                            name: member_name.clone(),
                        },
                        source: hierarchy::Source::Prototype {
                            name: member_name.clone(),
                        },
                        frame: hierarchy::Frame64::default(),
                        tolerance: None,
                    });
                }
                GroupMember::Pattern { name: pattern_name } => {
                    name(pattern_name)?;
                    if !snapshot.patterns.iter().any(|p| p.name == *pattern_name) {
                        return Err(invalid("unknown group pattern member"));
                    }
                    if !refs.insert(pattern_name.clone()) {
                        return Err(invalid("duplicate group pattern reference"));
                    }
                    for prototype in &base_output.instances {
                        let Some(m) = membership
                            .get(&prototype.name)
                            .filter(|m| m.pattern == *pattern_name)
                        else {
                            continue;
                        };
                        if !names.insert(prototype.name.clone()) {
                            return Err(invalid("duplicate group member name"));
                        }
                        consumed.insert(prototype.name.clone());
                        earlier.insert(
                            prototype.name.clone(),
                            (
                                hierarchy::Frame64::from(&prototype.frame),
                                base_output.parts[&prototype.part]
                                    .sockets
                                    .iter()
                                    .map(|(n, f)| (n.clone(), hierarchy::Frame64::from(f)))
                                    .collect(),
                            ),
                        );
                        children.push(hierarchy::Child {
                            path: hierarchy::PathSegment::PatternMember {
                                pattern: pattern_name.clone(),
                                index: m.index.clone(),
                            },
                            source: hierarchy::Source::Prototype {
                                name: prototype.name.clone(),
                            },
                            frame: hierarchy::Frame64::default(),
                            tolerance: None,
                        });
                    }
                }
                GroupMember::GroupInstance { instance } => {
                    if !names.insert(instance.name.clone()) {
                        return Err(invalid("duplicate group member name"));
                    }
                    let frame = placement(instance, &groups, &earlier)?;
                    earlier.insert(
                        instance.name.clone(),
                        (frame.clone(), group_sockets(groups[&instance.group])),
                    );
                    children.push(hierarchy::Child {
                        path: hierarchy::PathSegment::Named {
                            name: instance.name.clone(),
                        },
                        source: hierarchy::Source::Group {
                            name: instance.group.clone(),
                        },
                        frame,
                        tolerance: None,
                    });
                }
            }
        }
        definitions.push(hierarchy::Group {
            name: group.name.clone(),
            origin: group.origin.clone(),
            sockets: group.sockets.clone(),
            children,
            tolerance: group.tolerance,
        });
    }
    let mut roots = vec![];
    let mut earlier = BTreeMap::new();
    let mut names = BTreeSet::new();
    for prototype in &base_output.instances {
        if consumed.contains(&prototype.name) {
            continue;
        }
        if let Some(model::Instance {
            placement: model::Placement::Snap {
                target_instance, ..
            },
            ..
        }) = snapshot.instances.iter().find(|i| i.name == prototype.name)
        {
            if consumed.contains(target_instance) {
                return Err(invalid(
                    "visible root instance snap targets a hidden group prototype",
                ));
            }
        }
        names.insert(prototype.name.clone());
        earlier.insert(
            prototype.name.clone(),
            (
                hierarchy::Frame64::from(&prototype.frame),
                base_output.parts[&prototype.part]
                    .sockets
                    .iter()
                    .map(|(n, f)| (n.clone(), hierarchy::Frame64::from(f)))
                    .collect(),
            ),
        );
        roots.push(hierarchy::Child {
            path: hierarchy::PathSegment::Named {
                name: prototype.name.clone(),
            },
            source: hierarchy::Source::Prototype {
                name: prototype.name.clone(),
            },
            frame: hierarchy::Frame64::default(),
            tolerance: None,
        });
    }
    let prefix = roots.clone();
    let root_earlier = earlier.clone();
    let root_names = names.clone();
    for instance in &snapshot.group_instances {
        if !names.insert(instance.name.clone()) {
            return Err(invalid("duplicate root subassembly instance name"));
        }
        let frame = placement(instance, &groups, &earlier)?;
        earlier.insert(
            instance.name.clone(),
            (frame.clone(), group_sockets(groups[&instance.group])),
        );
        roots.push(hierarchy::Child {
            path: hierarchy::PathSegment::Named {
                name: instance.name.clone(),
            },
            source: hierarchy::Source::Group {
                name: instance.group.clone(),
            },
            frame,
            tolerance: None,
        });
    }
    let mut pattern_names = BTreeSet::new();
    let mut pattern_roots = vec![];
    for pattern in &snapshot.group_patterns {
        name(&pattern.name)?;
        name(&pattern.group)?;
        if !pattern_names.insert(&pattern.name) || names.contains(&pattern.name) {
            return Err(invalid("duplicate or colliding group pattern name"));
        }
        groups
            .get(&pattern.group)
            .ok_or_else(|| invalid("unknown group pattern source group"))?;
        let children = evaluated_group_pattern_roots(pattern, &values)?;
        for child in &children {
            if roots.len() >= 1024 {
                return Err(invalid("group root instance budget 1024 exceeded"));
            }
            roots.push(child.clone());
        }
        // Retain empty patterns too: a later count edit can create their first
        // root without changing authored pattern order or name validation.
        pattern_roots.push(PatternRoots {
            name: pattern.name.clone(),
            roots: children,
        });
    }
    let base = match base {
        PrototypeOutput::Prepared(base) => base,
        PrototypeOutput::Resolved(base) => {
            model::PreparedOutput::new(base).map_err(DocumentError::Model)?
        }
    };
    let hierarchy = hierarchy::PreparedHierarchy::new(base, definitions, roots)
        .map_err(DocumentError::Model)?;
    let preparation = Arc::new(Preparation {
        hierarchy,
        prefix,
        patterns: pattern_roots,
        earlier: root_earlier,
        names: root_names,
    });
    Ok((preparation.output().clone(), Some(preparation)))
}

pub(super) fn replace_group_instances(
    snapshot: &Snapshot,
    before: &Preparation,
) -> Result<Preparation> {
    replace_group_roots(snapshot, before, &BTreeSet::new())
}

/// The caller proves that only these group-pattern consumer values changed;
/// source geometry, prototypes, group definitions and other consumers are fixed.
pub(super) fn replace_group_patterns(
    snapshot: &Snapshot,
    before: &Preparation,
    dirty_names: &BTreeSet<String>,
) -> Result<Preparation> {
    replace_group_roots(snapshot, before, dirty_names)
}

fn evaluated_group_pattern_roots(
    pattern: &GroupPattern,
    values: &BTreeMap<String, f64>,
) -> Result<Vec<hierarchy::Child>> {
    Ok(group_frames(pattern, values)?
        .into_iter()
        .map(|(index, frame)| hierarchy::Child {
            path: hierarchy::PathSegment::PatternMember {
                pattern: pattern.name.clone(),
                index,
            },
            source: hierarchy::Source::Group {
                name: pattern.group.clone(),
            },
            frame,
            tolerance: Some(pattern.tolerance),
        })
        .collect())
}

fn replace_group_roots(
    snapshot: &Snapshot,
    before: &Preparation,
    dirty_names: &BTreeSet<String>,
) -> Result<Preparation> {
    if snapshot.group_patterns.len() != before.patterns.len()
        || dirty_names
            .iter()
            .any(|name| !before.patterns.iter().any(|pattern| pattern.name == *name))
    {
        return Err(invalid("prepared group pattern correspondence changed"));
    }
    let values = if dirty_names.is_empty() {
        None
    } else {
        Some(patterns::values(snapshot)?)
    };
    let groups = snapshot
        .groups
        .iter()
        .map(|g| (g.name.clone(), g))
        .collect();
    let mut roots = before.prefix.clone();
    let mut earlier = before.earlier.clone();
    let mut names = before.names.clone();
    for instance in &snapshot.group_instances {
        if !names.insert(instance.name.clone()) {
            return Err(invalid("duplicate root subassembly instance name"));
        }
        // Resolve every authored sibling in order. A moved target therefore
        // invalidates its entire transitive snap chain before subtree reuse.
        let frame = placement(instance, &groups, &earlier)?;
        earlier.insert(
            instance.name.clone(),
            (frame.clone(), group_sockets(groups[&instance.group])),
        );
        roots.push(hierarchy::Child {
            path: hierarchy::PathSegment::Named {
                name: instance.name.clone(),
            },
            source: hierarchy::Source::Group {
                name: instance.group.clone(),
            },
            frame,
            tolerance: None,
        });
    }
    // Preserve placement-only rejection order: a collision with any retained
    // pattern name rejects before checking the combined generated-root budget.
    for pattern in &snapshot.group_patterns {
        if names.contains(&pattern.name) {
            return Err(invalid("duplicate or colliding group pattern name"));
        }
    }
    let mut pattern_names = BTreeSet::new();
    let mut pattern_roots = vec![];
    for (pattern, cached) in snapshot.group_patterns.iter().zip(&before.patterns) {
        name(&pattern.name)?;
        name(&pattern.group)?;
        if !pattern_names.insert(&pattern.name) {
            return Err(invalid("duplicate or colliding group pattern name"));
        }
        groups
            .get(&pattern.group)
            .ok_or_else(|| invalid("unknown group pattern source group"))?;
        if pattern.name != cached.name {
            return Err(invalid("prepared group pattern correspondence changed"));
        }
        let children = if dirty_names.contains(&pattern.name) {
            evaluated_group_pattern_roots(pattern, values.as_ref().unwrap())?
        } else {
            cached.roots.clone()
        };
        for child in &children {
            if roots.len() >= 1024 {
                return Err(invalid("group root instance budget 1024 exceeded"));
            }
            roots.push(child.clone());
        }
        pattern_roots.push(PatternRoots {
            name: pattern.name.clone(),
            roots: children,
        });
    }
    let hierarchy = before
        .hierarchy
        .replace_roots(roots)
        .map_err(DocumentError::Model)?;
    Ok(Preparation {
        hierarchy,
        prefix: before.prefix.clone(),
        patterns: pattern_roots,
        earlier: before.earlier.clone(),
        names: before.names.clone(),
    })
}

pub(super) fn dependencies(snapshot: &Snapshot, graph: &mut BTreeMap<String, Vec<String>>) {
    for instance in &snapshot.instances {
        graph.insert(
            format!("instance:{}", instance.name),
            vec![format!("part:{}", instance.part)],
        );
    }
    for (name, part) in &snapshot.parts {
        graph.insert(
            format!("part:{name}"),
            vec![format!(
                "document:{}:{}",
                part.document.id(),
                part.document.revision()
            )],
        );
    }
    for group in &snapshot.groups {
        let mut refs = BTreeSet::new();
        for member in &group.members {
            match member {
                GroupMember::Instance { name } => {
                    refs.insert(format!("instance:{name}"));
                }
                GroupMember::Pattern { name } => {
                    refs.insert(format!("pattern:{name}"));
                }
                GroupMember::GroupInstance { instance } => {
                    refs.insert(format!("group:{}", instance.group));
                }
            }
        }
        graph.insert(format!("group:{}", group.name), refs.into_iter().collect());
    }
    for instance in &snapshot.group_instances {
        let mut refs = vec![format!("group:{}", instance.group)];
        if let GroupPlacement::Snap {
            target_instance, ..
        } = &instance.placement
        {
            refs.push(format!("instance:{target_instance}"));
        }
        graph.insert(format!("group_instance:{}", instance.name), refs);
    }
    for pattern in &snapshot.group_patterns {
        let mut refs = BTreeSet::from([format!("group:{}", pattern.group)]);
        for expr in pattern.expressions() {
            let _ = expr.check(1, &mut 0, &mut refs);
        }
        graph.insert(
            format!("group_pattern:{}", pattern.name),
            refs.into_iter().collect(),
        );
    }
}
