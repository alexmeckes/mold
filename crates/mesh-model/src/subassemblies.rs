//! Bounded rigid hierarchies over reusable, independently validated part meshes.
use crate::{ModelError, assembly, invalid};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Frame64 {
    pub translation: [f64; 3],
    pub rotation: [[f64; 3]; 3],
}
impl Default for Frame64 {
    fn default() -> Self {
        Self {
            translation: [0.; 3],
            rotation: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
        }
    }
}
impl From<&assembly::Frame> for Frame64 {
    fn from(frame: &assembly::Frame) -> Self {
        Self {
            translation: frame.translation.map(f64::from),
            rotation: frame.rotation.map(|r| r.map(f64::from)),
        }
    }
}
impl Frame64 {
    pub fn validate(&self) -> Result<(), ModelError> {
        if self
            .translation
            .iter()
            .chain(self.rotation.iter().flatten())
            .any(|v| !v.is_finite())
        {
            return Err(invalid("subassembly frame must be finite"));
        }
        for i in 0..3 {
            for j in 0..3 {
                let d = (0..3)
                    .map(|k| self.rotation[k][i] * self.rotation[k][j])
                    .sum::<f64>();
                if (d - if i == j { 1. } else { 0. }).abs() > 1e-5 {
                    return Err(invalid("subassembly frame requires orthonormal rotation"));
                }
            }
        }
        let r = self.rotation;
        let det = r[0][0] * (r[1][1] * r[2][2] - r[1][2] * r[2][1])
            - r[0][1] * (r[1][0] * r[2][2] - r[1][2] * r[2][0])
            + r[0][2] * (r[1][0] * r[2][1] - r[1][1] * r[2][0]);
        if det < 0.99999 {
            return Err(invalid("subassembly rotation must preserve handedness"));
        }
        Ok(())
    }
    pub fn transform_point(&self, point: [f64; 3]) -> [f64; 3] {
        std::array::from_fn(|i| {
            self.translation[i] + (0..3).map(|j| self.rotation[i][j] * point[j]).sum::<f64>()
        })
    }
    pub fn compose(&self, other: &Self) -> Self {
        Self {
            translation: self.transform_point(other.translation),
            rotation: std::array::from_fn(|i| {
                std::array::from_fn(|j| {
                    (0..3)
                        .map(|k| self.rotation[i][k] * other.rotation[k][j])
                        .sum()
                })
            }),
        }
    }
    pub fn inverse(&self) -> Self {
        let rotation = std::array::from_fn(|i| std::array::from_fn(|j| self.rotation[j][i]));
        Self {
            translation: std::array::from_fn(|i| {
                -(0..3)
                    .map(|j| rotation[i][j] * self.translation[j])
                    .sum::<f64>()
            }),
            rotation,
        }
    }
    pub fn checked(&self, tolerance: f64) -> Result<assembly::Frame, ModelError> {
        self.validate()?;
        assembly::checked_frame(self.translation, self.rotation, tolerance)
    }
}

#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PathSegment {
    Named { name: String },
    PatternMember { pattern: String, index: Vec<usize> },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Source {
    Prototype { name: String },
    Group { name: String },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Child {
    pub path: PathSegment,
    pub source: Source,
    pub frame: Frame64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tolerance: Option<f64>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Group {
    pub name: String,
    pub origin: Frame64,
    pub children: Vec<Child>,
    pub sockets: BTreeMap<String, Frame64>,
    pub tolerance: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, schemars::JsonSchema)]
pub struct Node {
    pub path: Vec<PathSegment>,
    pub parent: Option<usize>,
    pub source: Source,
    pub local_frame: Frame64,
    pub world_frame: Frame64,
    /// Frames relative to this node's origin, after group origin compensation.
    pub sockets: BTreeMap<String, Frame64>,
    pub instance: Option<String>,
}
impl Node {
    pub fn world_socket(&self, name: &str) -> Option<Frame64> {
        self.sockets
            .get(name)
            .map(|socket| self.world_frame.compose(socket))
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, schemars::JsonSchema)]
pub struct Output {
    pub assembly: assembly::Output,
    pub nodes: Vec<Node>,
}

#[derive(Clone, Debug)]
struct PreparedSource {
    base: assembly::PreparedOutput,
    groups: Vec<Group>,
}

#[derive(Clone, Debug)]
struct RootSpan {
    nodes: std::ops::Range<usize>,
    instances: std::ops::Range<usize>,
}

/// Immutable source validation and hierarchy expansion for placement-only edits.
/// Source meshes and group definitions are owned and shared across replacements;
/// arbitrary caller-owned outputs still require the ordinary validation APIs.
#[derive(Clone, Debug)]
pub struct PreparedHierarchy {
    source: std::sync::Arc<PreparedSource>,
    roots: Vec<Child>,
    output: std::sync::Arc<Output>,
    spans: Vec<RootSpan>,
}
impl PreparedHierarchy {
    pub fn new(
        base: assembly::PreparedOutput,
        groups: Vec<Group>,
        roots: Vec<Child>,
    ) -> Result<Self, ModelError> {
        let (output, spans) = resolve_internal(base.output(), &groups, &roots, true, None)?;
        Ok(Self {
            source: std::sync::Arc::new(PreparedSource { base, groups }),
            roots,
            output: std::sync::Arc::new(output),
            spans,
        })
    }
    pub fn output(&self) -> &Output {
        &self.output
    }
    /// The exact immutable prototype source used to compile this hierarchy.
    /// Metadata replacements produce a new proof and require fresh expansion.
    pub fn prepared_base(&self) -> &assembly::PreparedOutput {
        &self.source.base
    }
    /// Re-expand changed root subtrees. Exact unchanged roots retain their prior
    /// nodes, leaf identities and placement validation against the same sources.
    /// Structural root edits use a complete expansion over the validated source.
    pub fn replace_roots(&self, roots: Vec<Child>) -> Result<Self, ModelError> {
        let compatible = self.roots.len() == roots.len()
            && self
                .roots
                .iter()
                .zip(&roots)
                .all(|(old, new)| old.path == new.path && old.source == new.source);
        let (output, spans) = resolve_internal(
            self.source.base.output(),
            &self.source.groups,
            &roots,
            true,
            compatible.then_some(self),
        )?;
        Ok(Self {
            source: self.source.clone(),
            roots,
            output: std::sync::Arc::new(output),
            spans,
        })
    }
}

/// Check hierarchy/flat correspondence before exporting an externally supplied output.
pub fn validate_output(output: &Output) -> Result<(), ModelError> {
    validate_flat(&output.assembly)?;
    validate_hierarchy(output)
}

fn validate_hierarchy(output: &Output) -> Result<(), ModelError> {
    if (output.nodes.is_empty() && !output.assembly.instances.is_empty())
        || output.nodes.len() > 9216
    {
        return Err(invalid("subassembly hierarchy node budget exceeded"));
    }
    let mut instances = BTreeMap::new();
    for instance in &output.assembly.instances {
        // Retain the linear lookup's first match even for malformed flat input.
        instances.entry(instance.name.as_str()).or_insert(instance);
    }
    let mut paths = BTreeSet::new();
    let mut leaves = BTreeSet::new();
    for (index, node) in output.nodes.iter().enumerate() {
        if node.path.is_empty() || node.path.len() > 9 || !paths.insert(&node.path) {
            return Err(invalid("invalid or duplicate subassembly node path"));
        }
        for part in &node.path {
            segment(part)?;
        }
        match &node.source {
            Source::Prototype { name: source } => name(source)?,
            Source::Group { name: source } => {
                name(source)?;
                if node.path.len() > 8 {
                    return Err(invalid("subassembly nesting depth 8 exceeded"));
                }
            }
        }
        if node.sockets.len() > 128 {
            return Err(invalid("subassembly socket budget exceeded"));
        }
        node.local_frame.validate()?;
        node.world_frame.validate()?;
        let world = if let Some(parent) = node.parent {
            if parent >= index
                || output.nodes[parent].instance.is_some()
                || node.path[..node.path.len() - 1] != output.nodes[parent].path
            {
                return Err(invalid(
                    "subassembly parent must be an earlier group with matching path",
                ));
            }
            output.nodes[parent].world_frame.compose(&node.local_frame)
        } else {
            if node.path.len() != 1 {
                return Err(invalid("subassembly root path must have one segment"));
            }
            Frame64::default().compose(&node.local_frame)
        };
        if world != node.world_frame {
            return Err(invalid("subassembly local/world frame mismatch"));
        }
        for (n, socket) in &node.sockets {
            name(n)?;
            socket.validate()?;
            node.world_frame.compose(socket).validate()?;
        }
        match (&node.source, &node.instance) {
            (Source::Prototype { .. }, Some(instance)) => {
                let flat = instances
                    .get(instance.as_str())
                    .ok_or_else(|| invalid("subassembly leaf missing flat instance"))?;
                if !leaves.insert(instance) || node.world_frame.checked(f64::MAX)? != flat.frame {
                    return Err(invalid(
                        "duplicate subassembly leaf or flat world-frame mismatch",
                    ));
                }
            }
            (Source::Group { .. }, None) => {}
            _ => return Err(invalid("subassembly node source/leaf mismatch")),
        }
    }
    if leaves.len() != output.assembly.instances.len() {
        return Err(invalid(
            "subassembly hierarchy does not cover flat instances",
        ));
    }
    Ok(())
}

fn name(value: &str) -> Result<(), ModelError> {
    if value.is_empty() || value.len() > 128 || value.chars().any(char::is_control) {
        Err(invalid(
            "subassembly names require 1..128 non-control characters",
        ))
    } else {
        Ok(())
    }
}
fn segment(value: &PathSegment) -> Result<(), ModelError> {
    match value {
        PathSegment::Named { name: n } => name(n),
        PathSegment::PatternMember { pattern, index } => {
            name(pattern)?;
            if index.is_empty() || index.len() > 8 {
                return Err(invalid("subassembly pattern path requires 1..8 indices"));
            }
            Ok(())
        }
    }
}
fn children(values: &[Child]) -> Result<(), ModelError> {
    if values.len() > 1024 {
        return Err(invalid("subassembly child budget 1024 per scope exceeded"));
    }
    let mut seen = BTreeSet::new();
    for child in values {
        segment(&child.path)?;
        if !seen.insert(&child.path) {
            return Err(invalid("duplicate subassembly child path"));
        }
        child.frame.validate()?;
        if child.tolerance.is_some_and(|t| !t.is_finite() || t < 0.) {
            return Err(invalid(
                "subassembly placement tolerance must be finite and nonnegative",
            ));
        }
    }
    Ok(())
}

/// Expand an explicit forest in f64. A placement locates a group's authored
/// origin; its children and sockets are expressed in the definition coordinates.
/// Prototype frames are immutable source placements, never repeatedly rounded.
pub fn resolve(
    base: &assembly::Output,
    groups: &[Group],
    roots: &[Child],
) -> Result<Output, ModelError> {
    resolve_internal(base, groups, roots, false, None).map(|(output, _)| output)
}

fn resolve_internal(
    base: &assembly::Output,
    groups: &[Group],
    roots: &[Child],
    prepared: bool,
    previous: Option<&PreparedHierarchy>,
) -> Result<(Output, Vec<RootSpan>), ModelError> {
    if !prepared {
        validate_flat(base)?;
    }
    if groups.len() > 128 {
        return Err(invalid("subassembly group budget 128 exceeded"));
    }
    children(roots)?;
    let prototypes = base
        .instances
        .iter()
        .map(|i| (i.name.as_str(), i))
        .collect::<BTreeMap<_, _>>();
    let mut definitions = BTreeMap::new();
    for group in groups {
        name(&group.name)?;
        if definitions.insert(group.name.as_str(), group).is_some() {
            return Err(invalid("duplicate subassembly group name"));
        }
        group.origin.validate()?;
        children(&group.children)?;
        if !group.tolerance.is_finite() || group.tolerance < 0. || group.sockets.len() > 128 {
            return Err(invalid(
                "subassembly requires finite nonnegative tolerance and <=128 sockets",
            ));
        }
        for (n, frame) in &group.sockets {
            name(n)?;
            frame.validate()?;
        }
    }
    fn check_group<'a>(
        group: &'a Group,
        definitions: &BTreeMap<&str, &'a Group>,
        prototypes: &BTreeMap<&str, &assembly::ResolvedInstance>,
        stack: &mut Vec<&'a str>,
        depths: &mut BTreeMap<&'a str, usize>,
    ) -> Result<usize, ModelError> {
        if let Some(depth) = depths.get(group.name.as_str()) {
            return Ok(*depth);
        }
        if stack.len() >= 8 || stack.contains(&group.name.as_str()) {
            return Err(invalid("subassembly cycle or nesting depth 8 exceeded"));
        }
        stack.push(&group.name);
        let mut depth = 1;
        for child in &group.children {
            match &child.source {
                Source::Prototype { name } if !prototypes.contains_key(name.as_str()) => {
                    return Err(invalid("unknown subassembly prototype"));
                }
                Source::Group { name } => {
                    depth = depth.max(
                        1 + check_group(
                            definitions
                                .get(name.as_str())
                                .ok_or_else(|| invalid("unknown nested subassembly"))?,
                            definitions,
                            prototypes,
                            stack,
                            depths,
                        )?,
                    );
                }
                _ => {}
            }
        }
        stack.pop();
        if depth > 8 {
            return Err(invalid("subassembly nesting depth 8 exceeded"));
        }
        depths.insert(&group.name, depth);
        Ok(depth)
    }
    let mut depths = BTreeMap::new();
    for group in groups {
        check_group(group, &definitions, &prototypes, &mut vec![], &mut depths)?;
    }
    // Saturated DAG counts reject oversized expansions before allocating their
    // forest, including repeated references to a large shared definition.
    fn expanded_size(
        source: &Source,
        groups: &BTreeMap<&str, &Group>,
        cache: &mut BTreeMap<String, (usize, usize)>,
    ) -> Result<(usize, usize), ModelError> {
        match source {
            Source::Prototype { .. } => Ok((1, 1)),
            Source::Group { name } => {
                if let Some(size) = cache.get(name) {
                    return Ok(*size);
                }
                let group = groups
                    .get(name.as_str())
                    .ok_or_else(|| invalid("unknown subassembly group"))?;
                let mut size = (0usize, 1usize);
                for child in &group.children {
                    let child_size = expanded_size(&child.source, groups, cache)?;
                    size.0 = (size.0 + child_size.0).min(1025);
                    size.1 = (size.1 + child_size.1).min(9217);
                }
                cache.insert(name.clone(), size);
                Ok(size)
            }
        }
    }
    let mut size = (0usize, 0usize);
    let mut sizes = BTreeMap::new();
    for root in roots {
        let root_size = expanded_size(&root.source, &definitions, &mut sizes)?;
        size.0 = (size.0 + root_size.0).min(1025);
        size.1 = (size.1 + root_size.1).min(9217);
    }
    if size.0 > 1024 || size.1 > 9216 {
        return Err(invalid(
            "subassembly final leaf/hierarchy node budget exceeded",
        ));
    }
    let mut out = Output {
        assembly: assembly::Output {
            parts: base.parts.clone(),
            instances: Vec::with_capacity(size.0),
        },
        nodes: Vec::with_capacity(size.1),
    };
    struct Expansion<'a> {
        base: &'a assembly::Output,
        prototypes: BTreeMap<&'a str, &'a assembly::ResolvedInstance>,
        definitions: BTreeMap<&'a str, &'a Group>,
        names: BTreeSet<String>,
    }
    struct Context<'a> {
        parent: Option<usize>,
        frame: &'a Frame64,
        origin: &'a Frame64,
        path: &'a [PathSegment],
        tolerance: f64,
    }
    impl Expansion<'_> {
        fn child(
            &mut self,
            child: &Child,
            context: Context<'_>,
            out: &mut Output,
        ) -> Result<(), ModelError> {
            if out.nodes.len() >= 9216 {
                return Err(invalid("subassembly hierarchy node budget exceeded"));
            }
            let mut path = context.path.to_vec();
            path.push(child.path.clone());
            let tolerance = context.tolerance.min(child.tolerance.unwrap_or(f64::MAX));
            let mut local = context.origin.inverse().compose(&child.frame);
            let node = out.nodes.len();
            match &child.source {
                Source::Group { name } => {
                    let group = *self
                        .definitions
                        .get(name.as_str())
                        .ok_or_else(|| invalid("unknown subassembly group"))?;
                    let world = context.frame.compose(&local);
                    world.validate()?;
                    let sockets = group
                        .sockets
                        .iter()
                        .map(|(n, f)| (n.clone(), group.origin.inverse().compose(f)))
                        .collect();
                    out.nodes.push(Node {
                        path: path.clone(),
                        parent: context.parent,
                        source: child.source.clone(),
                        local_frame: local,
                        world_frame: world.clone(),
                        sockets,
                        instance: None,
                    });
                    for child in &group.children {
                        self.child(
                            child,
                            Context {
                                parent: Some(node),
                                frame: &world,
                                origin: &group.origin,
                                path: &path,
                                tolerance: tolerance.min(group.tolerance),
                            },
                            out,
                        )?;
                    }
                }
                Source::Prototype { name } => {
                    let prototype = self
                        .prototypes
                        .get(name.as_str())
                        .ok_or_else(|| invalid("unknown subassembly prototype"))?;
                    if out.assembly.instances.len() >= 1024 {
                        return Err(invalid("subassembly final leaf budget 1024 exceeded"));
                    }
                    local = local.compose(&Frame64::from(&prototype.frame));
                    let world = context.frame.compose(&local);
                    let frame = world.checked(tolerance)?;
                    let flat_name = if context.parent.is_none()
                        && matches!(&child.path, PathSegment::Named { name: n } if n == name)
                    {
                        name.clone()
                    } else {
                        let mut index = out.assembly.instances.len();
                        loop {
                            let candidate = format!("group_leaf:{index}");
                            if !self.prototypes.contains_key(candidate.as_str())
                                && !self.names.contains(&candidate)
                            {
                                break candidate;
                            }
                            index += 1;
                        }
                    };
                    if !self.names.insert(flat_name.clone()) {
                        return Err(invalid("duplicate subassembly flattened instance"));
                    }
                    let sockets = self.base.parts[&prototype.part]
                        .sockets
                        .iter()
                        .map(|(n, f)| (n.clone(), Frame64::from(f)))
                        .collect();
                    out.nodes.push(Node {
                        path,
                        parent: context.parent,
                        source: child.source.clone(),
                        local_frame: local,
                        world_frame: world,
                        sockets,
                        instance: Some(flat_name.clone()),
                    });
                    out.assembly.instances.push(assembly::ResolvedInstance {
                        name: flat_name,
                        part: prototype.part.clone(),
                        frame,
                    });
                }
            }
            Ok(())
        }
    }
    let mut expansion = Expansion {
        base,
        prototypes,
        definitions,
        names: BTreeSet::new(),
    };
    let mut spans = Vec::with_capacity(roots.len());
    let mut reused = vec![false; size.0];
    for (index, child) in roots.iter().enumerate() {
        let node_start = out.nodes.len();
        let instance_start = out.assembly.instances.len();
        if let Some(old) = previous.filter(|old| unchanged_root(&old.roots[index], child)) {
            let span = &old.spans[index];
            // Compatible root sources have identical expansion sizes, so prior
            // parent indices and generated leaf names remain valid verbatim.
            debug_assert_eq!(node_start, span.nodes.start);
            debug_assert_eq!(instance_start, span.instances.start);
            out.nodes
                .extend_from_slice(&old.output.nodes[span.nodes.clone()]);
            let instances = &old.output.assembly.instances[span.instances.clone()];
            expansion
                .names
                .extend(instances.iter().map(|instance| instance.name.clone()));
            out.assembly.instances.extend_from_slice(instances);
            reused[span.instances.clone()].fill(true);
        } else {
            expansion.child(
                child,
                Context {
                    parent: None,
                    frame: &Frame64::default(),
                    origin: &Frame64::default(),
                    path: &[],
                    tolerance: f64::MAX,
                },
                &mut out,
            )?;
        }
        spans.push(RootSpan {
            nodes: node_start..out.nodes.len(),
            instances: instance_start..out.assembly.instances.len(),
        });
    }
    if prepared {
        // Sources are the private immutable prepared payload. Changed leaves
        // still undergo every placed-position, socket and frame check.
        assembly::validate_placements(&out.assembly, |index| reused[index])?;
        validate_hierarchy(&out)?;
    } else {
        validate_output(&out)?;
    }
    Ok((out, spans))
}

fn unchanged_root(old: &Child, new: &Child) -> bool {
    // Signed zero is meaningful to exact authored arithmetic and serialization.
    // Ordinary PartialEq would classify a +0/-0 frame edit as unchanged.
    old.path == new.path
        && old.source == new.source
        && old.tolerance.map(f64::to_bits) == new.tolerance.map(f64::to_bits)
        && old
            .frame
            .translation
            .iter()
            .chain(old.frame.rotation.iter().flatten())
            .zip(
                new.frame
                    .translation
                    .iter()
                    .chain(new.frame.rotation.iter().flatten()),
            )
            .all(|(a, b)| a.to_bits() == b.to_bits())
}

pub(crate) fn validate_flat(base: &assembly::Output) -> Result<(), ModelError> {
    if !base.instances.is_empty() {
        return assembly::validate_output(base);
    }
    if base.parts.len() > 128 {
        return Err(invalid("subassembly source part budget exceeded"));
    }
    for (n, part) in &base.parts {
        name(n)?;
        crate::validate(&part.mesh)?;
        if part.mesh.faces.is_empty() {
            return Err(invalid("invalid subassembly source part"));
        }
        validate_staged_part_metadata(n, part.pivot, &part.sockets)?;
    }
    Ok(())
}

pub(crate) fn validate_staged_part_metadata(
    part: &str,
    pivot: [f32; 3],
    sockets: &BTreeMap<String, assembly::Frame>,
) -> Result<(), ModelError> {
    name(part)?;
    if pivot.iter().any(|v| !v.is_finite()) || sockets.len() > 128 {
        return Err(invalid("invalid subassembly source part"));
    }
    for (n, socket) in sockets {
        name(n)?;
        socket.validate()?;
    }
    Ok(())
}
