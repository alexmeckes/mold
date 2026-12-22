//! Explicit bounded asset arithmetic. No parser, solver, or geometric guard relaxation.
use super::*;
use std::collections::BTreeSet;

const MAX_VALUES: usize = 128;
const MAX_BINDINGS: usize = 512;
const MAX_NODES: usize = 4096;
const MAX_DEPTH: usize = 32;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Expression {
    Literal {
        value: f64,
    },
    Reference {
        name: String,
    },
    Add {
        left: Box<Expression>,
        right: Box<Expression>,
    },
    Subtract {
        left: Box<Expression>,
        right: Box<Expression>,
    },
    Multiply {
        left: Box<Expression>,
        right: Box<Expression>,
    },
    Divide {
        left: Box<Expression>,
        right: Box<Expression>,
    },
    Negate {
        value: Box<Expression>,
    },
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Binding {
    PartParameter {
        part: String,
        parameter: String,
        value: Expression,
    },
    InstanceTranslation {
        instance: String,
        value: [Expression; 3],
        tolerance: f64,
    },
    InstanceRotation {
        instance: String,
        base_frame: model::Frame,
        pivot: [f64; 3],
        axis: [f64; 3],
        angle: Expression,
        tolerance: f64,
    },
    SocketTranslation {
        part: String,
        socket: String,
        value: [Expression; 3],
        tolerance: f64,
    },
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ParametricDefinition {
    pub parameters: BTreeMap<String, program::Parameter>,
    pub derived: BTreeMap<String, Expression>,
    pub bindings: Vec<Binding>,
}
impl Expression {
    pub(super) fn check(
        &self,
        depth: usize,
        nodes: &mut usize,
        refs: &mut BTreeSet<String>,
    ) -> Result<()> {
        *nodes += 1;
        if depth > MAX_DEPTH || *nodes > MAX_NODES {
            return Err(invalid(
                "asset expression depth/node budget 32/4096 exceeded",
            ));
        }
        match self {
            Self::Literal { value } if !value.is_finite() => {
                return Err(invalid("asset expression literal is nonfinite"));
            }
            Self::Reference { name: n } => {
                name(n)?;
                refs.insert(n.clone());
            }
            Self::Negate { value } => value.check(depth + 1, nodes, refs)?,
            Self::Add { left, right }
            | Self::Subtract { left, right }
            | Self::Multiply { left, right }
            | Self::Divide { left, right } => {
                left.check(depth + 1, nodes, refs)?;
                right.check(depth + 1, nodes, refs)?;
            }
            _ => {}
        }
        Ok(())
    }
    pub(super) fn eval(&self, values: &BTreeMap<String, f64>) -> Result<f64> {
        let value = match self {
            Self::Literal { value } => *value,
            Self::Reference { name } => *values
                .get(name)
                .ok_or_else(|| invalid(format!("missing asset parameter dependency {name:?}")))?,
            Self::Negate { value } => -value.eval(values)?,
            Self::Add { left, right } => left.eval(values)? + right.eval(values)?,
            Self::Subtract { left, right } => left.eval(values)? - right.eval(values)?,
            Self::Multiply { left, right } => left.eval(values)? * right.eval(values)?,
            Self::Divide { left, right } => left.eval(values)? / right.eval(values)?,
        };
        if !value.is_finite() {
            return Err(invalid("asset expression evaluated to nonfinite value"));
        }
        Ok(value)
    }
}
impl Binding {
    fn expressions(&self) -> &[Expression] {
        match self {
            Self::PartParameter { value, .. } => std::slice::from_ref(value),
            Self::InstanceRotation { angle, .. } => std::slice::from_ref(angle),
            Self::InstanceTranslation { value, .. } | Self::SocketTranslation { value, .. } => {
                value
            }
        }
    }
    fn target(&self) -> String {
        // Serialized tuple avoids ambiguity in authored names containing punctuation.
        match self {
            Self::PartParameter {
                part, parameter, ..
            } => serde_json::to_string(&("parameter", part, parameter)).unwrap(),
            Self::InstanceTranslation { instance, .. }
            | Self::InstanceRotation { instance, .. } => {
                serde_json::to_string(&("instance", instance)).unwrap()
            }
            Self::SocketTranslation { part, socket, .. } => {
                serde_json::to_string(&("socket", part, socket)).unwrap()
            }
        }
    }
}
impl ParametricDefinition {
    pub fn dependencies(&self) -> BTreeMap<String, Vec<String>> {
        let mut graph = BTreeMap::new();
        for (key, expr) in &self.derived {
            let mut refs = BTreeSet::new();
            let _ = expr.check(1, &mut 0, &mut refs);
            graph.insert(format!("derived:{key}"), refs.into_iter().collect());
        }
        for (index, binding) in self.bindings.iter().enumerate() {
            let mut refs = BTreeSet::new();
            for expr in binding.expressions() {
                let _ = expr.check(1, &mut 0, &mut refs);
            }
            graph.insert(format!("binding:{index}"), refs.into_iter().collect());
        }
        graph
    }
    pub fn evaluate(&self) -> Result<BTreeMap<String, f64>> {
        self.evaluate_patterns(&[])
    }
    pub(super) fn evaluate_patterns(&self, patterns: &[Pattern]) -> Result<BTreeMap<String, f64>> {
        self.evaluate_attachments(patterns, &[])
    }
    pub(super) fn evaluate_attachments(
        &self,
        patterns: &[Pattern],
        sockets: &[SurfaceSocket],
    ) -> Result<BTreeMap<String, f64>> {
        self.evaluate_subassemblies(patterns, sockets, &[])
    }
    pub(super) fn evaluate_subassemblies(
        &self,
        patterns: &[Pattern],
        sockets: &[SurfaceSocket],
        group_patterns: &[GroupPattern],
    ) -> Result<BTreeMap<String, f64>> {
        if self.parameters.len() + self.derived.len() > MAX_VALUES
            || self.bindings.len() > MAX_BINDINGS
        {
            return Err(invalid(
                "asset parameter/derived budget 128 or binding budget 512 exceeded",
            ));
        }
        let mut values = BTreeMap::new();
        for (key, p) in &self.parameters {
            name(key)?;
            if !p.value.is_finite()
                || !p.min.is_finite()
                || !p.max.is_finite()
                || p.min > p.max
                || p.value < p.min
                || p.value > p.max
            {
                return Err(invalid(format!(
                    "asset parameter {key:?} has nonfinite or out-of-range value/bounds"
                )));
            }
            values.insert(key.clone(), p.value);
        }
        let mut nodes = 0;
        for (key, expr) in &self.derived {
            name(key)?;
            if self.parameters.contains_key(key) {
                return Err(invalid(
                    "asset parameter and derived names must be disjoint",
                ));
            }
            expr.check(1, &mut nodes, &mut BTreeSet::new())?;
        }
        let mut targets = BTreeSet::new();
        for binding in &self.bindings {
            if !targets.insert(binding.target()) {
                return Err(invalid("duplicate asset binding target"));
            }
            match binding {
                Binding::PartParameter {
                    part, parameter, ..
                } => {
                    name(part)?;
                    name(parameter)?;
                }
                Binding::InstanceTranslation {
                    instance,
                    tolerance,
                    ..
                } => {
                    name(instance)?;
                    check_tolerance(*tolerance)?;
                }
                Binding::InstanceRotation {
                    instance,
                    base_frame,
                    pivot,
                    axis,
                    tolerance,
                    ..
                } => {
                    name(instance)?;
                    model::pivoted_frame(base_frame, *pivot, *axis, 0., *tolerance)
                        .map_err(DocumentError::Model)?;
                }
                Binding::SocketTranslation {
                    part,
                    socket,
                    tolerance,
                    ..
                } => {
                    name(part)?;
                    name(socket)?;
                    check_tolerance(*tolerance)?;
                }
            }
            for expr in binding.expressions() {
                expr.check(1, &mut nodes, &mut BTreeSet::new())?;
            }
        }
        for pattern in patterns {
            for expr in pattern.expressions() {
                expr.check(1, &mut nodes, &mut BTreeSet::new())?;
            }
        }
        for socket in sockets {
            for expr in socket.expressions() {
                expr.check(1, &mut nodes, &mut BTreeSet::new())?;
            }
        }
        for pattern in group_patterns {
            for expr in pattern.expressions() {
                expr.check(1, &mut nodes, &mut BTreeSet::new())?;
            }
        }
        // Kahn evaluation with lexical tie breaking. Missing refs reject distinctly from cycles.
        let graph = self.dependencies();
        for refs in graph.values() {
            for key in refs {
                if !self.parameters.contains_key(key) && !self.derived.contains_key(key) {
                    return Err(invalid(format!(
                        "missing asset parameter dependency {key:?}"
                    )));
                }
            }
        }
        let mut pending: BTreeSet<_> = self.derived.keys().cloned().collect();
        while !pending.is_empty() {
            let ready = pending
                .iter()
                .find(|key| {
                    graph[&format!("derived:{key}")]
                        .iter()
                        .all(|r| values.contains_key(r))
                })
                .cloned();
            let key = ready.ok_or_else(|| invalid("asset derived dependency cycle"))?;
            values.insert(key.clone(), self.derived[&key].eval(&values)?);
            pending.remove(&key);
        }
        for binding in &self.bindings {
            for expr in binding.expressions() {
                expr.eval(&values)?;
            }
        }
        for pattern in patterns {
            for expr in pattern.expressions() {
                expr.eval(&values)?;
            }
        }
        for socket in sockets {
            for expr in socket.expressions() {
                expr.eval(&values)?;
            }
        }
        for pattern in group_patterns {
            for expr in pattern.expressions() {
                expr.eval(&values)?;
            }
        }
        Ok(values)
    }
}
pub(super) fn check_tolerance(tolerance: f64) -> Result<()> {
    if !tolerance.is_finite() || tolerance < 0. {
        return Err(invalid(
            "asset translation tolerance must be finite and nonnegative",
        ));
    }
    Ok(())
}
fn translation(
    value: &[Expression; 3],
    values: &BTreeMap<String, f64>,
    tolerance: f64,
) -> Result<[f32; 3]> {
    check_tolerance(tolerance)?;
    let mut represented = [0.; 3];
    for i in 0..3 {
        let authored = value[i].eval(values)?;
        let converted = authored as f32;
        if !converted.is_finite()
            || (authored != 0. && converted == 0.)
            || (f64::from(converted) - authored).abs() > tolerance
        {
            return Err(invalid(
                "asset translation f64-to-f32 conversion exceeds authored tolerance or representable range",
            ));
        }
        represented[i] = converted;
    }
    Ok(represented)
}

fn prepare_definition(candidate: &mut Snapshot, commands: &[Command]) -> Result<()> {
    let mut definition_seen = false;
    let mut update_seen = false;
    for command in commands {
        if let Command::SetParametric { definition } = command {
            if definition_seen {
                return Err(invalid("one set_parametric command permitted per batch"));
            }
            definition_seen = true;
            candidate.parametric = Some(definition.clone());
        }
    }
    for command in commands {
        if let Command::SetAssetParameters { values } = command {
            if update_seen || values.is_empty() || values.len() > MAX_VALUES {
                return Err(invalid(
                    "one nonempty asset parameter update of at most 128 values permitted per batch",
                ));
            }
            update_seen = true;
            let definition = candidate
                .parametric
                .as_mut()
                .ok_or_else(|| invalid("no asset parametric definition"))?;
            for (key, value) in values {
                definition
                    .parameters
                    .get_mut(key)
                    .ok_or_else(|| invalid(format!("unknown editable asset parameter {key:?}")))?
                    .value = *value;
            }
        }
    }
    Ok(())
}

/// The proof distinguishes unchanged prototype placement from changed consumers:
/// only the former may retain group definitions and resolved hierarchy subtrees.
pub(super) enum ParameterReuse {
    GroupPatterns { dirty: BTreeSet<String> },
    Bindings,
    PrototypePatterns { dirty: BTreeSet<String> },
}

/// Parameter-only updates may reuse validated source meshes when geometry and
/// surface-socket consumers keep the same floating bits.
/// Evaluating both maps uses the ordinary bounded, lexical derived-value order;
/// comparing consumers also follows dependencies through derived expressions.
/// Unsupported consumers and mixed batches retain complete regeneration.
pub(super) fn prepare_parameters(
    before: &Snapshot,
    commands: &[Command],
) -> Result<Option<(Snapshot, ParameterReuse)>> {
    if !commands
        .iter()
        .all(|command| matches!(command, Command::SetAssetParameters { .. }))
    {
        return Ok(None);
    }
    let mut candidate = before.clone();
    prepare_definition(&mut candidate, commands)?;
    let values = patterns::values(&candidate)?;
    let previous = patterns::values(before)?;
    let unchanged = |expression: &Expression| -> Result<bool> {
        Ok(expression.eval(&values)?.to_bits() == expression.eval(&previous)?.to_bits())
    };
    // Geometry consumers invalidate the source proof even when conversion would
    // produce the same represented f32 value. Placement/socket consumers instead
    // require fresh prototype resolution and complete hierarchy composition.
    let mut bindings_changed = false;
    if let Some(definition) = &candidate.parametric {
        for binding in &definition.bindings {
            for expression in binding.expressions() {
                if !unchanged(expression)? {
                    match binding {
                        Binding::PartParameter { .. } => return Ok(None),
                        Binding::InstanceTranslation { .. }
                        | Binding::InstanceRotation { .. }
                        | Binding::SocketTranslation { .. } => bindings_changed = true,
                    }
                }
            }
        }
    }
    // This includes path/surface/closed prototype patterns and their complete
    // expression controls. Changed controls regenerate their members; unchanged
    // controls may retain frames because all source documents remain immutable.
    let mut prototype_patterns = BTreeSet::new();
    for pattern in &candidate.patterns {
        for expression in pattern.expressions() {
            if !unchanged(expression)? {
                prototype_patterns.insert(pattern.name.clone());
            }
        }
    }
    for socket in &candidate.surface_sockets {
        for expression in socket.expressions() {
            if !unchanged(expression)? {
                return Ok(None);
            }
        }
    }
    let mut dirty = BTreeSet::new();
    for pattern in &candidate.group_patterns {
        for expression in pattern.expressions() {
            if !unchanged(expression)? {
                dirty.insert(pattern.name.clone());
            }
        }
    }
    let reuse = if !prototype_patterns.is_empty() {
        ParameterReuse::PrototypePatterns {
            dirty: prototype_patterns,
        }
    } else if bindings_changed {
        ParameterReuse::Bindings
    } else {
        ParameterReuse::GroupPatterns { dirty }
    };
    Ok(Some((candidate, reuse)))
}

pub(super) fn prepare(before: &Snapshot, commands: &[Command]) -> Result<(Snapshot, Vec<Command>)> {
    let mut candidate = before.clone();
    prepare_definition(&mut candidate, commands)?;
    subassemblies::prepare(&mut candidate, commands)?;
    surface_attachments::prepare(&mut candidate, commands)?;
    patterns::prepare(&mut candidate, commands)?;
    let Some(definition) = &candidate.parametric else {
        return Ok((candidate, commands.to_vec()));
    };
    let values = definition.evaluate_subassemblies(
        &candidate.patterns,
        &candidate.surface_sockets,
        &candidate.group_patterns,
    )?;
    let mut bound: BTreeMap<String, BTreeMap<String, f64>> = BTreeMap::new();
    for binding in &definition.bindings {
        if let Binding::PartParameter {
            part,
            parameter,
            value,
        } = binding
        {
            bound
                .entry(part.clone())
                .or_default()
                .insert(parameter.clone(), value.eval(&values)?);
        }
    }
    let mut rewritten = commands.to_vec();
    let mut handled = BTreeSet::new();
    for command in &mut rewritten {
        match command {
            Command::DefinePart { name, program, .. } => {
                if let Some(updates) = bound.get(name) {
                    for (parameter, value) in updates {
                        program
                            .parameters
                            .get_mut(parameter)
                            .ok_or_else(|| {
                                part_invalid(
                                    name,
                                    format!("unknown bound program parameter {parameter:?}"),
                                )
                            })?
                            .value = *value;
                    }
                    handled.insert(name.clone());
                }
            }
            Command::EditPart { part, commands } => {
                if let Some(updates) = bound.get(part) {
                    for command in commands.iter() {
                        match command {
                            crate::Command::SetParameters { values }
                                if values.keys().any(|k| updates.contains_key(k)) =>
                            {
                                return Err(part_invalid(
                                    part,
                                    "manual edit conflicts with bound program parameter",
                                ));
                            }
                            crate::Command::ReplaceProgram { .. }
                            | crate::Command::BakeProgram {}
                            | crate::Command::DefineProgram { .. } => {
                                return Err(part_invalid(
                                    part,
                                    "manual program replacement/bake conflicts with asset bindings",
                                ));
                            }
                            _ => {}
                        }
                    }
                    let p = before
                        .parts
                        .get(part)
                        .ok_or_else(|| part_invalid(part, "unknown local part"))?;
                    let changed = changed_parameters(part, p, updates)?;
                    if !changed.is_empty() {
                        if let Some(crate::Command::SetParameters { values }) = commands
                            .iter_mut()
                            .find(|c| matches!(c, crate::Command::SetParameters { .. }))
                        {
                            values.extend(changed);
                        } else {
                            commands.push(crate::Command::SetParameters { values: changed });
                        }
                    }
                    handled.insert(part.clone());
                }
            }
            Command::SetInstances { instances } => {
                for binding in &definition.bindings {
                    if let Binding::InstanceRotation {
                        instance,
                        base_frame,
                        pivot,
                        axis,
                        angle,
                        tolerance,
                    } = binding
                    {
                        let i =
                            instances
                                .iter()
                                .find(|i| &i.name == instance)
                                .ok_or_else(|| {
                                    invalid(format!("missing bound instance {instance:?}"))
                                })?;
                        let model::Placement::Frame { frame } = &i.placement else {
                            return Err(invalid(
                                "rotation binding requires explicit frame instance",
                            ));
                        };
                        let target = model::pivoted_frame(
                            base_frame,
                            *pivot,
                            *axis,
                            angle.eval(&values)?,
                            *tolerance,
                        )
                        .map_err(DocumentError::Model)?;
                        let old = before
                            .instances
                            .iter()
                            .find(|i| &i.name == instance)
                            .and_then(|i| match &i.placement {
                                model::Placement::Frame { frame } => Some(frame),
                                _ => None,
                            });
                        if frame != &target && old != Some(frame) && frame != base_frame {
                            return Err(invalid(
                                "manual instance frame conflicts with asset rotation binding",
                            ));
                        }
                    }
                    if let Binding::InstanceTranslation {
                        instance,
                        value,
                        tolerance,
                    } = binding
                    {
                        let i =
                            instances
                                .iter()
                                .find(|i| &i.name == instance)
                                .ok_or_else(|| {
                                    invalid(format!("missing bound instance {instance:?}"))
                                })?;
                        let model::Placement::Frame { frame } = &i.placement else {
                            return Err(invalid(
                                "translation binding requires an explicit frame instance",
                            ));
                        };
                        let target = translation(value, &values, *tolerance)?;
                        // An unchanged retained field is not a manual edit; it will be updated below.
                        let old_translation = before
                            .instances
                            .iter()
                            .find(|i| &i.name == instance)
                            .and_then(|i| match &i.placement {
                                model::Placement::Frame { frame } => Some(frame.translation),
                                _ => None,
                            });
                        if frame.translation != target && old_translation != Some(frame.translation)
                        {
                            return Err(invalid(
                                "manual instance translation conflicts with asset binding",
                            ));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    for (part, updates) in bound {
        if handled.contains(&part) {
            continue;
        }
        let p = before
            .parts
            .get(&part)
            .ok_or_else(|| part_invalid(&part, "unknown bound local part"))?;
        let changed = changed_parameters(&part, p, &updates)?;
        if !changed.is_empty() {
            rewritten.push(Command::EditPart {
                part,
                commands: vec![crate::Command::SetParameters { values: changed }],
            });
        }
    }
    Ok((candidate, rewritten))
}
fn changed_parameters(
    part: &str,
    p: &Part,
    updates: &BTreeMap<String, f64>,
) -> Result<BTreeMap<String, f64>> {
    let program =
        p.document.content().program.as_ref().ok_or_else(|| {
            part_invalid(part, "asset binding requires an active ordinary program")
        })?;
    let mut changed = BTreeMap::new();
    for (key, value) in updates {
        let parameter = program.definition.parameters.get(key).ok_or_else(|| {
            part_invalid(part, format!("unknown bound program parameter {key:?}"))
        })?;
        if parameter.value != *value {
            changed.insert(key.clone(), *value);
        }
    }
    Ok(changed)
}
pub(super) fn place(snapshot: &mut Snapshot) -> Result<()> {
    let Some(definition) = &snapshot.parametric else {
        return Ok(());
    };
    let values = definition.evaluate_subassemblies(
        &snapshot.patterns,
        &snapshot.surface_sockets,
        &snapshot.group_patterns,
    )?;
    let generated = patterns::membership(snapshot)?;
    for binding in &definition.bindings {
        if let Binding::InstanceTranslation { instance, .. }
        | Binding::InstanceRotation { instance, .. } = binding
            && generated.contains_key(instance)
        {
            return Err(invalid(
                "generated instance bindings reject; use pattern translation/rotation controls",
            ));
        }
    }
    for binding in &definition.bindings {
        match binding {
            Binding::PartParameter {
                part,
                parameter,
                value,
            } => {
                let p = snapshot
                    .parts
                    .get(part)
                    .ok_or_else(|| part_invalid(part, "missing bound part"))?;
                let program = p.document.content().program.as_ref().ok_or_else(|| {
                    part_invalid(part, "asset binding requires active ordinary program")
                })?;
                if program
                    .definition
                    .parameters
                    .get(parameter)
                    .map(|p| p.value)
                    != Some(value.eval(&values)?)
                {
                    return Err(part_invalid(
                        part,
                        "bound program parameter does not match evaluated asset value",
                    ));
                }
            }
            Binding::InstanceTranslation {
                instance,
                value,
                tolerance,
            } => {
                let i = snapshot
                    .instances
                    .iter_mut()
                    .find(|i| &i.name == instance)
                    .ok_or_else(|| invalid(format!("missing bound instance {instance:?}")))?;
                let model::Placement::Frame { frame } = &mut i.placement else {
                    return Err(invalid(
                        "translation binding requires explicit frame instance",
                    ));
                };
                frame.translation = translation(value, &values, *tolerance)?;
                frame
                    .validate()
                    .map_err(|e| DocumentError::Model(e.into()))?;
            }
            Binding::InstanceRotation {
                instance,
                base_frame,
                pivot,
                axis,
                angle,
                tolerance,
            } => {
                let i = snapshot
                    .instances
                    .iter_mut()
                    .find(|i| &i.name == instance)
                    .ok_or_else(|| {
                        invalid(format!("missing rotation-bound instance {instance:?}"))
                    })?;
                if !matches!(i.placement, model::Placement::Frame { .. }) {
                    return Err(invalid("rotation binding requires explicit frame instance"));
                }
                i.placement = model::Placement::Frame {
                    frame: model::pivoted_frame(
                        base_frame,
                        *pivot,
                        *axis,
                        angle.eval(&values)?,
                        *tolerance,
                    )
                    .map_err(DocumentError::Model)?,
                };
            }
            Binding::SocketTranslation {
                part,
                socket,
                value,
                tolerance,
            } => {
                let p = snapshot
                    .parts
                    .get_mut(part)
                    .ok_or_else(|| part_invalid(part, "missing socket-bound part"))?;
                let frame = p
                    .sockets
                    .get_mut(socket)
                    .ok_or_else(|| part_invalid(part, "missing bound socket"))?;
                frame.translation = translation(value, &values, *tolerance)?;
                frame
                    .validate()
                    .map_err(|e| DocumentError::Model(e.into()))?;
            }
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct SocketChange {
    pub part: String,
    pub socket: String,
}
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct ChangeSet {
    pub affected_parts: Vec<String>,
    pub moved_instances: Vec<String>,
    pub added_instances: Vec<String>,
    pub removed_instances: Vec<String>,
    pub moved_paths: Vec<Vec<mesh_model::subassemblies::PathSegment>>,
    pub added_paths: Vec<Vec<mesh_model::subassemblies::PathSegment>>,
    pub removed_paths: Vec<Vec<mesh_model::subassemblies::PathSegment>>,
    /// Display labels only; socket_changes retains unambiguous authored names.
    pub changed_sockets: Vec<String>,
    pub socket_changes: Vec<SocketChange>,
    pub path_patterns: BTreeMap<String, PathPatternInspection>,
    pub closed_path_patterns: BTreeMap<String, ClosedPathPatternInspection>,
    pub surface_patterns: BTreeMap<String, SurfacePatternInspection>,
    pub surface_sockets: Vec<SurfaceSocketInspection>,
    pub subassemblies: SubassembliesInspection,
}
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct PreviewDiagnostic {
    pub code: String,
    pub entity_scope: String,
    pub message: String,
    pub part: Option<String>,
    pub source: Option<serde_json::Value>,
}
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct Preview {
    pub asset_id: String,
    pub revision: u64,
    pub backend: String,
    pub valid: bool,
    pub changes: Option<ChangeSet>,
    pub diagnostic: Option<PreviewDiagnostic>,
}
fn model_diagnostic(error: &mesh_model::ModelError) -> serde_json::Value {
    use mesh_model::ModelError;
    match error {
        ModelError::Diagnostic(detail) => {
            serde_json::to_value(detail).expect("diagnostic serializes")
        }
        ModelError::Intersection { diagnostics, .. } => serde_json::json!({
            "code":"geometric_intersection", "condition":"surface contact outside shared topology",
            "entity_scope":"unpublished_candidate", "intersections":diagnostics
        }),
        ModelError::Unsupported(message) => {
            serde_json::json!({"code":"unsupported_operation","condition":message})
        }
        ModelError::Invalid(message) => {
            serde_json::json!({"code":"invalid_geometry","condition":message})
        }
    }
}
fn document_diagnostic(error: &DocumentError) -> serde_json::Value {
    match error {
        DocumentError::Goals(report) => {
            serde_json::json!({"code":"goal_failed","entity_scope":"unpublished_candidate","report":report})
        }
        DocumentError::Program {
            step,
            condition,
            candidates,
            candidate_count,
            source,
        } => {
            serde_json::json!({"code":"program_failed","step":step,"condition":condition,"candidates":candidates,"candidate_count":candidate_count,"entity_scope":"unpublished_candidate","cause":source.as_deref().map(document_diagnostic)})
        }
        DocumentError::Model(source) => model_diagnostic(source),
        DocumentError::Operation {
            index,
            operation,
            source,
        } => {
            let mut diagnostic = model_diagnostic(source);
            diagnostic["operation_index"] = serde_json::json!(index);
            diagnostic["operation"] = serde_json::json!(operation);
            diagnostic
        }
        DocumentError::Stale => {
            serde_json::json!({"code":"stale_revision","condition":error.to_string()})
        }
        DocumentError::RequestConflict => {
            serde_json::json!({"code":"request_conflict","condition":error.to_string()})
        }
        DocumentError::RequestRetired => {
            serde_json::json!({"code":"request_retired","condition":error.to_string()})
        }
        DocumentError::Execution { backend, reason } => {
            serde_json::json!({"code":"execution_failure","backend":backend,"condition":reason})
        }
        DocumentError::Invalid(message) => {
            serde_json::json!({"code":"document_error","condition":message})
        }
        DocumentError::NoHistory => {
            serde_json::json!({"code":"no_history","condition":error.to_string()})
        }
        DocumentError::Io(source) => {
            serde_json::json!({"code":"io_error","condition":source.to_string()})
        }
        DocumentError::Json(source) => {
            serde_json::json!({"code":"invalid_json","line":source.line(),"column":source.column(),"condition":source.to_string()})
        }
    }
}

impl AssetDocument {
    /// Executes and validates a private candidate. This is read-only advice, not
    /// a commit token or request replay. Apply must use the returned revision.
    pub fn preview(
        &self,
        expected_revision: u64,
        commands: Vec<Command>,
        executor: &mut impl Executor,
    ) -> Preview {
        let _timing = mesh_model::stage_timing::Stage::root("asset_preview");
        let backend = executor.backend_name().to_string();
        let result = (|| {
            self.guard(expected_revision)?;
            if self.records.len() >= MAX_RECORDS {
                return Err(invalid("local asset request ledger limit 1024 reached"));
            }
            let revision = self
                .revision
                .checked_add(1)
                .ok_or_else(|| invalid("asset revision exhausted"))?;
            execute_prepared(
                &self.current,
                revision,
                &commands,
                executor,
                None,
                self.hierarchy.get().map(Arc::as_ref),
            )
        })();
        self.preview_result(backend, result)
    }
    pub(super) fn preview_result(&self, backend: String, result: Result<Executed>) -> Preview {
        let mut report = Preview {
            asset_id: self.id.clone(),
            revision: self.revision,
            backend,
            valid: false,
            changes: None,
            diagnostic: None,
        };
        match result {
            Ok(Executed {
                snapshot: candidate,
                receipts,
                hierarchy: new_hierarchy,
                ..
            }) => {
                let _timing = mesh_model::stage_timing::Stage::new("asset_preview_diff");
                let old_owned;
                let old_hierarchy = if let Some(prepared) = self.hierarchy.get() {
                    prepared.output()
                } else {
                    old_owned = self
                        .resolved_hierarchy(false)
                        .expect("validated current hierarchy");
                    &old_owned
                };
                let old = &old_hierarchy.assembly;
                let new = &new_hierarchy.assembly;
                let old_instances: BTreeMap<_, _> = old
                    .instances
                    .iter()
                    .map(|instance| (instance.name.as_str(), instance))
                    .collect();
                let new_instances: BTreeMap<_, _> = new
                    .instances
                    .iter()
                    .map(|instance| (instance.name.as_str(), instance))
                    .collect();
                fn paths(
                    output: &mesh_model::subassemblies::Output,
                    instances: &BTreeMap<&str, &model::ResolvedInstance>,
                ) -> BTreeMap<
                    Vec<mesh_model::subassemblies::PathSegment>,
                    (mesh_model::subassemblies::Frame64, String),
                > {
                    output
                        .nodes
                        .iter()
                        .filter_map(|n| {
                            n.instance.as_ref().map(|name| {
                                let instance = instances
                                    .get(name.as_str())
                                    .expect("validated hierarchy leaf");
                                (
                                    n.path.clone(),
                                    (n.world_frame.clone(), instance.part.clone()),
                                )
                            })
                        })
                        .collect()
                }
                let old_paths = paths(old_hierarchy, &old_instances);
                let new_paths = paths(&new_hierarchy, &new_instances);
                let moved_paths = new_paths
                    .iter()
                    .filter(|(p, value)| old_paths.get(*p).is_some_and(|old| old != *value))
                    .map(|(p, _)| p.clone())
                    .collect();
                let added_paths = new_paths
                    .keys()
                    .filter(|p| !old_paths.contains_key(*p))
                    .cloned()
                    .collect();
                let removed_paths = old_paths
                    .keys()
                    .filter(|p| !new_paths.contains_key(*p))
                    .cloned()
                    .collect();
                let mut affected_parts: BTreeSet<String> = receipts.into_keys().collect();
                affected_parts.extend(
                    self.current
                        .parts
                        .keys()
                        .filter(|p| !candidate.parts.contains_key(*p))
                        .cloned(),
                );
                let moved_instances = new
                    .instances
                    .iter()
                    .filter(|i| {
                        old_instances
                            .get(i.name.as_str())
                            .is_none_or(|o| o.part != i.part || o.frame != i.frame)
                    })
                    .map(|i| i.name.clone())
                    .chain(
                        old.instances
                            .iter()
                            .filter(|i| !new_instances.contains_key(i.name.as_str()))
                            .map(|i| i.name.clone()),
                    )
                    .collect();
                let added_instances = new
                    .instances
                    .iter()
                    .filter(|i| !old_instances.contains_key(i.name.as_str()))
                    .map(|i| i.name.clone())
                    .collect();
                let removed_instances = old
                    .instances
                    .iter()
                    .filter(|i| !new_instances.contains_key(i.name.as_str()))
                    .map(|i| i.name.clone())
                    .collect();
                let mut changed_sockets = vec![];
                let mut socket_changes = vec![];
                for (part, p) in &candidate.parts {
                    for (socket, frame) in &p.sockets {
                        if self
                            .current
                            .parts
                            .get(part)
                            .and_then(|p| p.sockets.get(socket))
                            != Some(frame)
                        {
                            changed_sockets.push(format!("{part}.{socket}"));
                            socket_changes.push(SocketChange {
                                part: part.clone(),
                                socket: socket.clone(),
                            });
                        }
                    }
                }
                for (part, p) in &self.current.parts {
                    for socket in p.sockets.keys() {
                        if candidate
                            .parts
                            .get(part)
                            .and_then(|p| p.sockets.get(socket))
                            .is_none()
                        {
                            changed_sockets.push(format!("{part}.{socket}"));
                            socket_changes.push(SocketChange {
                                part: part.clone(),
                                socket: socket.clone(),
                            });
                        }
                    }
                }
                report.valid = true;
                report.changes = Some(ChangeSet {
                    subassemblies: subassemblies::inspection_with_hierarchy(
                        &candidate,
                        &self.id,
                        self.revision + 1,
                        "unpublished_asset_candidate",
                        new_hierarchy,
                    ),
                    moved_paths,
                    added_paths,
                    removed_paths,
                    affected_parts: affected_parts.into_iter().collect(),
                    moved_instances,
                    added_instances,
                    removed_instances,
                    changed_sockets,
                    socket_changes,
                    surface_patterns: {
                        let mut reports = surface_attachments::pattern_reports(
                            &candidate,
                            &self.id,
                            self.revision + 1,
                        )
                        .expect("validated preview surface patterns");
                        for r in reports.values_mut() {
                            r.entity_scope = "unpublished_asset_candidate".into();
                        }
                        reports
                    },
                    surface_sockets: {
                        let mut reports = surface_attachments::socket_reports(&candidate)
                            .expect("validated preview surface sockets");
                        for r in &mut reports {
                            r.entity_scope = "unpublished_asset_candidate".into();
                        }
                        reports
                    },
                    closed_path_patterns: {
                        let mut reports =
                            closed_patterns::reports(&candidate, &self.id, self.revision + 1)
                                .expect("validated preview closed patterns");
                        for r in reports.values_mut() {
                            r.entity_scope = "unpublished_asset_candidate".into();
                        }
                        reports
                    },
                    path_patterns: {
                        let mut reports =
                            path_patterns::reports(&candidate, &self.id, self.revision + 1)
                                .expect("validated preview path patterns");
                        for report in reports.values_mut() {
                            report.entity_scope = "unpublished_asset_candidate".into();
                        }
                        reports
                    },
                });
            }
            Err(error) => {
                let (part, source) = match &error {
                    AssetError::Part { part, source } => (Some(part.clone()), source),
                    AssetError::Document(source) => (None, source),
                };
                let source = document_diagnostic(source);
                let code = if part.is_some() {
                    "asset_part_failed".to_string()
                } else {
                    source["code"]
                        .as_str()
                        .unwrap_or("candidate_invalid")
                        .to_string()
                };
                report.diagnostic = Some(PreviewDiagnostic {
                    code,
                    entity_scope: "unpublished_asset_candidate".into(),
                    message: error.to_string(),
                    part,
                    source: Some(source),
                });
            }
        }
        report
    }
}
