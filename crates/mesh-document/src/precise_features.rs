//! Bounded precise feature definitions. Every edit replays from an immutable f64 source.
use crate::{precise::PreciseContentV1, *};
use mesh_model::precise::{
    PreciseMeshV1, PreciseQuadShellParams, PreciseVertexThicknessWeight, placement,
};
use mesh_model::variable_shell::ShellPlacement;

pub const MAX_FEATURES: usize = 32;
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    pub mesh: PreciseMeshV1,
    #[serde(deserialize_with = "crate::precise::unique_names")]
    pub selections: BTreeMap<String, Selection>,
    #[serde(deserialize_with = "crate::precise::unique_names")]
    pub outputs: BTreeMap<String, Selection>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Stack {
    pub source: Snapshot,
    pub features: Vec<Feature>,
    #[serde(deserialize_with = "crate::precise::unique_names")]
    pub frozen_weight_domains: BTreeMap<String, Vec<VertexId>>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Feature {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<program::Target>,
    pub operation: FeatureOperation,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum FeatureOperation {
    ProfileSolid {
        profile: mesh_model::precise::profile_solid::ProfileSource,
        params: mesh_model::precise::profile_solid::Params,
    },
    QuadShell {
        thickness: f64,
        placement: ShellPlacement,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        weights: Option<Weights>,
    },
    Place {
        params: placement::Params,
    },
}
/// Values address the sorted, count-checked vertex domain frozen in the source snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Weights {
    pub target: program::Target,
    pub values: Vec<f64>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Define {
        features: Vec<Feature>,
    },
    EditProfileSolid {
        name: String,
        params: mesh_model::precise::profile_solid::Params,
    },
    EditShell {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thickness: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        weights: Option<Vec<f64>>,
    },
    EditPlace {
        name: String,
        params: placement::Params,
    },
}
fn invalid(message: &str) -> DocumentError {
    DocumentError::Invalid(message.into())
}
impl Snapshot {
    pub(crate) fn content(&self) -> PreciseContentV1 {
        PreciseContentV1 {
            mesh: self.mesh.clone(),
            selections: self.selections.clone(),
            outputs: self.outputs.clone(),
            feature_stack: None,
        }
    }
}
impl Stack {
    pub(crate) fn apply(content: &PreciseContentV1, action: &Action) -> Result<Self> {
        let mut stack = match action {
            Action::Define { features } => {
                if features.is_empty() || features.len() > MAX_FEATURES {
                    return Err(invalid("precise feature stack requires 1..=32 features"));
                }
                if content.feature_stack.is_some() {
                    return Err(invalid("precise feature stack already defined"));
                }
                let mut stack = Self {
                    source: Snapshot {
                        mesh: content.mesh.clone(),
                        selections: content.selections.clone(),
                        outputs: content.outputs.clone(),
                    },
                    features: features.clone(),
                    frozen_weight_domains: BTreeMap::new(),
                };
                for feature in &stack.features {
                    if let FeatureOperation::QuadShell {
                        weights: Some(w), ..
                    } = &feature.operation
                    {
                        stack
                            .frozen_weight_domains
                            .insert(feature.name.clone(), stack.domain(w)?);
                    }
                }
                stack
            }
            _ => content
                .feature_stack
                .clone()
                .ok_or_else(|| invalid("no precise feature stack is defined"))?,
        };
        match action {
            Action::Define { .. } => (),
            Action::EditProfileSolid { name, params } => {
                let feature = stack
                    .features
                    .iter_mut()
                    .find(|f| &f.name == name)
                    .ok_or_else(|| invalid("unknown precise feature"))?;
                let FeatureOperation::ProfileSolid {
                    params: current, ..
                } = &mut feature.operation
                else {
                    return Err(invalid("feature is not a precise profile solid"));
                };
                if std::mem::discriminant(current) != std::mem::discriminant(params) {
                    return Err(invalid(
                        "precise profile solid construction kind is immutable",
                    ));
                }
                *current = params.clone();
            }
            Action::EditShell {
                name,
                thickness,
                weights,
            } => {
                if thickness.is_none() && weights.is_none() {
                    return Err(invalid("empty precise shell feature edit"));
                }
                let feature = stack
                    .features
                    .iter_mut()
                    .find(|f| &f.name == name)
                    .ok_or_else(|| invalid("unknown precise feature"))?;
                let FeatureOperation::QuadShell {
                    thickness: current,
                    weights: current_weights,
                    ..
                } = &mut feature.operation
                else {
                    return Err(invalid("feature is not a precise shell"));
                };
                if let Some(t) = thickness {
                    *current = *t;
                }
                if let Some(values) = weights {
                    current_weights
                        .as_mut()
                        .ok_or_else(|| invalid("shell has no frozen weight domain"))?
                        .values = values.clone();
                }
            }
            Action::EditPlace { name, params } => {
                let feature = stack
                    .features
                    .iter_mut()
                    .find(|f| &f.name == name)
                    .ok_or_else(|| invalid("unknown precise feature"))?;
                let FeatureOperation::Place { params: current } = &mut feature.operation else {
                    return Err(invalid("feature is not a rigid placement"));
                };
                *current = params.clone();
            }
        }
        stack.check()?;
        Ok(stack)
    }
    fn domain(&self, weights: &Weights) -> Result<Vec<VertexId>> {
        if weights.target.entity_kind != EntityKind::Vertex
            || weights.target.min_count == 0
            || weights.target.max_count > 16384
        {
            return Err(invalid(
                "frozen weights require a bounded nonempty source vertex domain",
            ));
        }
        let selected = crate::precise::target(&self.source.content(), &weights.target)?;
        let mut ids = selected
            .entities
            .into_iter()
            .map(|e| match e {
                EntityRef::Vertex(v) => Ok(v),
                _ => Err(invalid("weight domain requires vertices")),
            })
            .collect::<Result<Vec<_>>>()?;
        ids.sort_unstable();
        if ids.len() != weights.values.len()
            || weights.values.iter().any(|w| !w.is_finite() || *w <= 0.)
        {
            return Err(invalid(
                "weights must match their frozen vertex domain and be positive finite f64",
            ));
        }
        Ok(ids)
    }
    pub(crate) fn check(&self) -> Result<()> {
        crate::precise::check_content(&self.source.content())?;
        if self.features.is_empty() || self.features.len() > MAX_FEATURES {
            return Err(invalid("precise feature stack requires 1..=32 features"));
        }
        let mut seen = BTreeSet::new();
        let all = self
            .features
            .iter()
            .map(|f| f.name.clone())
            .collect::<BTreeSet<_>>();
        let mut domains = BTreeMap::new();
        for feature in &self.features {
            if !valid_name(&feature.name)
                || feature.name.contains('.')
                || feature.name.starts_with('$')
                || !seen.insert(feature.name.clone())
            {
                return Err(invalid("precise features require unique simple names"));
            }
            let prefix = format!("{}.", feature.name);
            if self
                .source
                .selections
                .keys()
                .chain(self.source.outputs.keys())
                .any(|n| n == &feature.name || n.starts_with(&prefix))
            {
                return Err(invalid(
                    "precise feature name collides with a source selection/output",
                ));
            }
            let target = match (&feature.operation, &feature.target) {
                (FeatureOperation::ProfileSolid { .. }, None) => None,
                (FeatureOperation::ProfileSolid { .. }, Some(_)) => {
                    return Err(invalid(
                        "precise profile constructor must not have a mesh target",
                    ));
                }
                (_, None) => return Err(invalid("precise targeted feature requires a target")),
                (_, Some(target)) => {
                    crate::targets::validate_structure(target)?;
                    if target.entity_kind != EntityKind::Face
                        || target.min_count == 0
                        || target.max_count > 100000
                    {
                        return Err(invalid(
                            "precise feature requires a nonempty bounded face target",
                        ));
                    }
                    check_dependency(target, &all, &seen, &feature.name)?;
                    Some(target)
                }
            };
            match &feature.operation {
                FeatureOperation::ProfileSolid { .. } => (), // Constructor planner validates authored profiles and complete parameters.
                FeatureOperation::QuadShell {
                    thickness, weights, ..
                } => {
                    if !thickness.is_finite()
                        || *thickness <= 0.
                        || target.unwrap().max_count > 1024
                    {
                        return Err(invalid("precise shell thickness/face budget invalid"));
                    }
                    if let Some(weights) = weights {
                        domains.insert(feature.name.clone(), self.domain(weights)?);
                    }
                }
                FeatureOperation::Place { .. } => (), // Geometry planner enforces finite proper rigid placement.
            }
        }
        if domains != self.frozen_weight_domains {
            return Err(invalid("precise frozen source weight domain mismatch"));
        }
        Ok(())
    }
    pub(crate) fn commands(&self) -> Vec<Command> {
        self.features
            .iter()
            .map(|f| {
                if let FeatureOperation::ProfileSolid { profile, params } = &f.operation {
                    return Command::PreciseProfileSolid {
                        profile: profile.clone(),
                        params: params.clone(),
                        output_prefix: Some(f.name.clone()),
                    };
                }
                Command::ApplyToTarget {
                    target: f.target.clone().expect("validated targeted feature"),
                    output_prefix: Some(f.name.clone()),
                    operation: match &f.operation {
                        FeatureOperation::ProfileSolid { .. } => {
                            unreachable!("handled constructor")
                        }
                        FeatureOperation::Place { params } => SelectionOperation::PrecisePlace {
                            params: params.clone(),
                        },
                        FeatureOperation::QuadShell {
                            thickness,
                            placement,
                            weights,
                        } => SelectionOperation::PreciseQuadShell {
                            params: PreciseQuadShellParams {
                                thickness: *thickness,
                                placement: *placement,
                                weights: weights
                                    .as_ref()
                                    .map(|w| {
                                        self.frozen_weight_domains[&f.name]
                                            .iter()
                                            .zip(&w.values)
                                            .map(|(&vertex, &weight)| {
                                                PreciseVertexThicknessWeight { vertex, weight }
                                            })
                                            .collect()
                                    })
                                    .unwrap_or_default(),
                            },
                        },
                    },
                }
            })
            .collect()
    }
}
fn check_dependency(
    t: &program::Target,
    all: &BTreeSet<String>,
    seen: &BTreeSet<String>,
    current: &str,
) -> Result<()> {
    use program::Source;
    let dependency = match &t.source {
        Source::Named { name } => name.strip_prefix('$').unwrap_or(name).split('.').next(),
        Source::Output { step, .. } => Some(step.as_str()),
        Source::Union { targets } | Source::Intersection { targets } => {
            for target in targets {
                check_dependency(target, all, seen, current)?;
            }
            None
        }
        Source::Difference { target, exclude } => {
            check_dependency(target, all, seen, current)?;
            check_dependency(exclude, all, seen, current)?;
            None
        }
        Source::Query { .. } => {
            return Err(invalid(
                "precise feature face targets require frozen source names or earlier named outputs; spatial queries are supported only for frozen source weight domains",
            ));
        }
        _ => return Err(invalid("unsupported precise feature target source")),
    };
    if dependency.is_some_and(|d| all.contains(d) && (!seen.contains(d) || d == current)) {
        return Err(invalid(
            "precise feature targets must reference earlier features",
        ));
    }
    Ok(())
}
