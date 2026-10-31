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
    SolidUnion {
        tool: program::Target,
        tool_placement: placement::Params,
    },
    PlaneTrim {
        params: mesh_model::precise::cutting::TrimParams,
    },
    PlaneBisect {
        params: mesh_model::precise::cutting::BisectParams,
    },
    ProfileCut {
        params: mesh_model::precise::cutting::ProfileCutParams,
    },
    OpenBoundary {
        params: mesh_model::precise::connections::OpenParams,
    },
    CapBoundary {
        params: mesh_model::precise::connections::CapParams,
    },
    ResampleBoundary {
        params: mesh_model::precise::connections::ResampleParams,
    },
    BridgeLoops {
        second: program::Target,
        params: mesh_model::precise::connections::BridgeParams,
    },
    StitchLoops {
        second: program::Target,
        params: mesh_model::precise::connections::StitchParams,
    },
    Revolve {
        source: mesh_model::precise::constructors::RevolveSource,
        params: mesh_model::precise::constructors::RevolveParams,
    },
    ProfileSweep {
        source: mesh_model::precise::profile_solid::ProfileSource,
        params: mesh_model::precise::constructors::SweepParams,
    },
    Loft {
        source: mesh_model::precise::constructors::LoftSource,
        params: mesh_model::precise::constructors::LoftParams,
    },
    OpenSweep {
        source: mesh_model::precise::constructors::OpenSweepSource,
        params: mesh_model::precise::constructors::OpenSweepParams,
    },
    ProfileSolid {
        profile: mesh_model::precise::profile_solid::ProfileSource,
        params: mesh_model::precise::profile_solid::Params,
    },
    RimFillet {
        params: mesh_model::precise::rounded_detail::RimFilletParams,
    },
    RoundedSolidDetail {
        profile: mesh_model::precise::rounded_detail::Profile,
        params: mesh_model::precise::rounded_detail::Params,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exit: Option<program::Target>,
    },
    RimChamfer {
        params: mesh_model::precise::solid_detail::RimChamferParams,
    },
    SolidDetail {
        profile: mesh_model::precise::solid_detail::Profile,
        params: mesh_model::precise::solid_detail::Params,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exit: Option<program::Target>,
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
/// Nonrecursive parameter updates accepted by one atomic stack regeneration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum ParameterEdit {
    #[serde(rename = "edit_solid_union")]
    SolidUnion {
        name: String,
        tool_placement: placement::Params,
    },
    #[serde(rename = "edit_plane_trim")]
    PlaneTrim {
        name: String,
        params: mesh_model::precise::cutting::TrimParams,
    },
    #[serde(rename = "edit_plane_bisect")]
    PlaneBisect {
        name: String,
        params: mesh_model::precise::cutting::BisectParams,
    },
    #[serde(rename = "edit_profile_cut")]
    ProfileCut {
        name: String,
        params: mesh_model::precise::cutting::ProfileCutParams,
    },
    #[serde(rename = "edit_open_boundary")]
    OpenBoundary {
        name: String,
        params: mesh_model::precise::connections::OpenParams,
    },
    #[serde(rename = "edit_cap_boundary")]
    CapBoundary {
        name: String,
        params: mesh_model::precise::connections::CapParams,
    },
    #[serde(rename = "edit_resample_boundary")]
    ResampleBoundary {
        name: String,
        params: mesh_model::precise::connections::ResampleParams,
    },
    #[serde(rename = "edit_bridge_loops")]
    BridgeLoops {
        name: String,
        params: mesh_model::precise::connections::BridgeParams,
    },
    #[serde(rename = "edit_stitch_loops")]
    StitchLoops {
        name: String,
        params: mesh_model::precise::connections::StitchParams,
    },
    #[serde(rename = "edit_revolve")]
    Revolve {
        name: String,
        params: mesh_model::precise::constructors::RevolveParams,
    },
    #[serde(rename = "edit_profile_sweep")]
    ProfileSweep {
        name: String,
        params: mesh_model::precise::constructors::SweepParams,
    },
    #[serde(rename = "edit_loft")]
    Loft {
        name: String,
        params: mesh_model::precise::constructors::LoftParams,
    },
    #[serde(rename = "edit_open_sweep")]
    OpenSweep {
        name: String,
        params: mesh_model::precise::constructors::OpenSweepParams,
    },
    #[serde(rename = "edit_profile_solid")]
    ProfileSolid {
        name: String,
        params: mesh_model::precise::profile_solid::Params,
    },
    #[serde(rename = "edit_rim_fillet")]
    RimFillet {
        name: String,
        params: mesh_model::precise::rounded_detail::RimFilletParams,
    },
    #[serde(rename = "edit_rounded_solid_detail")]
    RoundedSolidDetail {
        name: String,
        params: mesh_model::precise::rounded_detail::Params,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        profile: Option<mesh_model::precise::rounded_detail::Profile>,
    },
    #[serde(rename = "edit_rim_chamfer")]
    RimChamfer {
        name: String,
        params: mesh_model::precise::solid_detail::RimChamferParams,
    },
    #[serde(rename = "edit_solid_detail")]
    SolidDetail {
        name: String,
        params: mesh_model::precise::solid_detail::Params,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        profile: Option<mesh_model::precise::solid_detail::Profile>,
    },
    #[serde(rename = "edit_shell")]
    Shell {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thickness: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        weights: Option<Vec<f64>>,
    },
    #[serde(rename = "edit_place")]
    Place {
        name: String,
        params: placement::Params,
    },
}
impl ParameterEdit {
    fn name(&self) -> &str {
        match self {
            Self::SolidUnion { name, .. }
            | Self::PlaneTrim { name, .. }
            | Self::PlaneBisect { name, .. }
            | Self::ProfileCut { name, .. }
            | Self::OpenBoundary { name, .. }
            | Self::CapBoundary { name, .. }
            | Self::ResampleBoundary { name, .. }
            | Self::BridgeLoops { name, .. }
            | Self::StitchLoops { name, .. }
            | Self::Revolve { name, .. }
            | Self::ProfileSweep { name, .. }
            | Self::Loft { name, .. }
            | Self::OpenSweep { name, .. }
            | Self::ProfileSolid { name, .. }
            | Self::RimFillet { name, .. }
            | Self::RoundedSolidDetail { name, .. }
            | Self::RimChamfer { name, .. }
            | Self::SolidDetail { name, .. }
            | Self::Shell { name, .. }
            | Self::Place { name, .. } => name,
        }
    }
    fn action(&self) -> Action {
        match self {
            Self::SolidUnion {
                name,
                tool_placement,
            } => Action::EditSolidUnion {
                name: name.clone(),
                tool_placement: tool_placement.clone(),
            },
            Self::PlaneTrim { name, params } => Action::EditPlaneTrim {
                name: name.clone(),
                params: params.clone(),
            },
            Self::PlaneBisect { name, params } => Action::EditPlaneBisect {
                name: name.clone(),
                params: params.clone(),
            },
            Self::ProfileCut { name, params } => Action::EditProfileCut {
                name: name.clone(),
                params: params.clone(),
            },
            Self::OpenBoundary { name, params } => Action::EditOpenBoundary {
                name: name.clone(),
                params: params.clone(),
            },
            Self::CapBoundary { name, params } => Action::EditCapBoundary {
                name: name.clone(),
                params: params.clone(),
            },
            Self::ResampleBoundary { name, params } => Action::EditResampleBoundary {
                name: name.clone(),
                params: params.clone(),
            },
            Self::BridgeLoops { name, params } => Action::EditBridgeLoops {
                name: name.clone(),
                params: params.clone(),
            },
            Self::StitchLoops { name, params } => Action::EditStitchLoops {
                name: name.clone(),
                params: params.clone(),
            },
            Self::Revolve { name, params } => Action::EditRevolve {
                name: name.clone(),
                params: params.clone(),
            },
            Self::ProfileSweep { name, params } => Action::EditProfileSweep {
                name: name.clone(),
                params: params.clone(),
            },
            Self::Loft { name, params } => Action::EditLoft {
                name: name.clone(),
                params: params.clone(),
            },
            Self::OpenSweep { name, params } => Action::EditOpenSweep {
                name: name.clone(),
                params: params.clone(),
            },
            Self::ProfileSolid { name, params } => Action::EditProfileSolid {
                name: name.clone(),
                params: params.clone(),
            },
            Self::RimFillet { name, params } => Action::EditRimFillet {
                name: name.clone(),
                params: params.clone(),
            },
            Self::RoundedSolidDetail {
                name,
                params,
                profile,
            } => Action::EditRoundedSolidDetail {
                name: name.clone(),
                params: params.clone(),
                profile: profile.clone(),
            },
            Self::RimChamfer { name, params } => Action::EditRimChamfer {
                name: name.clone(),
                params: params.clone(),
            },
            Self::SolidDetail {
                name,
                params,
                profile,
            } => Action::EditSolidDetail {
                name: name.clone(),
                params: params.clone(),
                profile: profile.clone(),
            },
            Self::Shell {
                name,
                thickness,
                weights,
            } => Action::EditShell {
                name: name.clone(),
                thickness: *thickness,
                weights: weights.clone(),
            },
            Self::Place { name, params } => Action::EditPlace {
                name: name.clone(),
                params: params.clone(),
            },
        }
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    EditSolidUnion {
        name: String,
        tool_placement: placement::Params,
    },
    EditPlaneTrim {
        name: String,
        params: mesh_model::precise::cutting::TrimParams,
    },
    EditPlaneBisect {
        name: String,
        params: mesh_model::precise::cutting::BisectParams,
    },
    EditProfileCut {
        name: String,
        params: mesh_model::precise::cutting::ProfileCutParams,
    },
    Define {
        features: Vec<Feature>,
    },
    EditBatch {
        edits: Vec<ParameterEdit>,
    },
    EditOpenBoundary {
        name: String,
        params: mesh_model::precise::connections::OpenParams,
    },
    EditCapBoundary {
        name: String,
        params: mesh_model::precise::connections::CapParams,
    },
    EditResampleBoundary {
        name: String,
        params: mesh_model::precise::connections::ResampleParams,
    },
    EditBridgeLoops {
        name: String,
        params: mesh_model::precise::connections::BridgeParams,
    },
    EditStitchLoops {
        name: String,
        params: mesh_model::precise::connections::StitchParams,
    },
    EditRevolve {
        name: String,
        params: mesh_model::precise::constructors::RevolveParams,
    },
    EditProfileSweep {
        name: String,
        params: mesh_model::precise::constructors::SweepParams,
    },
    EditLoft {
        name: String,
        params: mesh_model::precise::constructors::LoftParams,
    },
    EditOpenSweep {
        name: String,
        params: mesh_model::precise::constructors::OpenSweepParams,
    },
    EditProfileSolid {
        name: String,
        params: mesh_model::precise::profile_solid::Params,
    },
    EditRimFillet {
        name: String,
        params: mesh_model::precise::rounded_detail::RimFilletParams,
    },
    EditRoundedSolidDetail {
        name: String,
        params: mesh_model::precise::rounded_detail::Params,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        profile: Option<mesh_model::precise::rounded_detail::Profile>,
    },
    EditRimChamfer {
        name: String,
        params: mesh_model::precise::solid_detail::RimChamferParams,
    },
    EditSolidDetail {
        name: String,
        params: mesh_model::precise::solid_detail::Params,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        profile: Option<mesh_model::precise::solid_detail::Profile>,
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
            Action::EditBatch { edits } => {
                if edits.is_empty() || edits.len() > MAX_FEATURES {
                    return Err(invalid("precise parameter batch requires 1..=32 edits"));
                }
                let mut names = BTreeSet::new();
                if edits.iter().any(|edit| !names.insert(edit.name())) {
                    return Err(invalid(
                        "precise parameter batch requires distinct feature names",
                    ));
                }
                for edit in edits {
                    stack.edit(&edit.action())?;
                }
            }
            _ => stack.edit(action)?,
        }
        stack.check()?;
        Ok(stack)
    }
    fn edit(&mut self, action: &Action) -> Result<()> {
        match action {
            Action::Define { .. } | Action::EditBatch { .. } => {
                return Err(invalid("expected one precise feature parameter edit"));
            }
            Action::EditSolidUnion {
                name,
                tool_placement,
            } => {
                let feature = self
                    .features
                    .iter_mut()
                    .find(|f| &f.name == name)
                    .ok_or_else(|| invalid("unknown precise feature"))?;
                let FeatureOperation::SolidUnion {
                    tool_placement: current,
                    ..
                } = &mut feature.operation
                else {
                    return Err(invalid("feature is not a precise SolidUnion"));
                };
                *current = tool_placement.clone();
            }
            Action::EditPlaneTrim { name, params } => {
                let feature = self
                    .features
                    .iter_mut()
                    .find(|f| &f.name == name)
                    .ok_or_else(|| invalid("unknown precise feature"))?;
                let FeatureOperation::PlaneTrim { params: current } = &mut feature.operation else {
                    return Err(invalid("feature is not a precise PlaneTrim"));
                };
                if current.keep != params.keep
                    || current.cap != params.cap
                    || current.material != params.material
                {
                    return Err(invalid(
                        "precise trim side, cap policy and material are immutable",
                    ));
                }
                *current = params.clone();
            }
            Action::EditPlaneBisect { name, params } => {
                let feature = self
                    .features
                    .iter_mut()
                    .find(|f| &f.name == name)
                    .ok_or_else(|| invalid("unknown precise feature"))?;
                let FeatureOperation::PlaneBisect { params: current } = &mut feature.operation
                else {
                    return Err(invalid("feature is not a precise PlaneBisect"));
                };
                if current.cap != params.cap || current.material != params.material {
                    return Err(invalid(
                        "precise bisect cap policy and material are immutable",
                    ));
                }
                *current = params.clone();
            }
            Action::EditProfileCut { name, params } => {
                let feature = self
                    .features
                    .iter_mut()
                    .find(|f| &f.name == name)
                    .ok_or_else(|| invalid("unknown precise feature"))?;
                let FeatureOperation::ProfileCut { params: current } = &mut feature.operation
                else {
                    return Err(invalid("feature is not a precise ProfileCut"));
                };
                if current.profile.len() != params.profile.len()
                    || current.material != params.material
                {
                    return Err(invalid(
                        "precise cut profile corner domain and material are immutable",
                    ));
                }
                *current = params.clone();
            }
            Action::EditOpenBoundary { name, params } => {
                let feature = self
                    .features
                    .iter_mut()
                    .find(|f| &f.name == name)
                    .ok_or_else(|| invalid("unknown precise feature"))?;
                let FeatureOperation::OpenBoundary {
                    params: current, ..
                } = &mut feature.operation
                else {
                    return Err(invalid("feature is not a precise open_boundary"));
                };
                *current = params.clone();
            }
            Action::EditCapBoundary { name, params } => {
                let feature = self
                    .features
                    .iter_mut()
                    .find(|f| &f.name == name)
                    .ok_or_else(|| invalid("unknown precise feature"))?;
                let FeatureOperation::CapBoundary {
                    params: current, ..
                } = &mut feature.operation
                else {
                    return Err(invalid("feature is not a precise cap_boundary"));
                };
                if current.anchors.len() != params.anchors.len() {
                    return Err(invalid("precise connection loop domain is immutable"));
                }
                *current = params.clone();
            }
            Action::EditResampleBoundary { name, params } => {
                let feature = self
                    .features
                    .iter_mut()
                    .find(|f| &f.name == name)
                    .ok_or_else(|| invalid("unknown precise feature"))?;
                let FeatureOperation::ResampleBoundary {
                    params: current, ..
                } = &mut feature.operation
                else {
                    return Err(invalid("feature is not a precise resample_boundary"));
                };
                if current.anchors.len() != params.anchors.len() {
                    return Err(invalid("precise connection loop domain is immutable"));
                }
                *current = params.clone();
            }
            Action::EditBridgeLoops { name, params } => {
                let feature = self
                    .features
                    .iter_mut()
                    .find(|f| &f.name == name)
                    .ok_or_else(|| invalid("unknown precise feature"))?;
                let FeatureOperation::BridgeLoops {
                    params: current, ..
                } = &mut feature.operation
                else {
                    return Err(invalid("feature is not a precise bridge_loops"));
                };
                if current.first_anchors.len() != params.first_anchors.len()
                    || current.second_anchors.len() != params.second_anchors.len()
                {
                    return Err(invalid("precise connection loop-pair domain is immutable"));
                }
                *current = params.clone();
            }
            Action::EditStitchLoops { name, params } => {
                let feature = self
                    .features
                    .iter_mut()
                    .find(|f| &f.name == name)
                    .ok_or_else(|| invalid("unknown precise feature"))?;
                let FeatureOperation::StitchLoops {
                    params: current, ..
                } = &mut feature.operation
                else {
                    return Err(invalid("feature is not a precise stitch_loops"));
                };
                if current.first_anchors.len() != params.first_anchors.len()
                    || current.second_anchors.len() != params.second_anchors.len()
                {
                    return Err(invalid("precise connection loop-pair domain is immutable"));
                }
                if std::mem::discriminant(&current.placement)
                    != std::mem::discriminant(&params.placement)
                {
                    return Err(invalid("precise stitch placement policy is immutable"));
                }
                *current = params.clone();
            }
            Action::EditRevolve { name, params } => {
                let feature = self
                    .features
                    .iter_mut()
                    .find(|f| &f.name == name)
                    .ok_or_else(|| invalid("unknown precise feature"))?;
                let FeatureOperation::Revolve {
                    params: current, ..
                } = &mut feature.operation
                else {
                    return Err(invalid("feature is not a precise Revolve"));
                };
                *current = params.clone();
            }
            Action::EditProfileSweep { name, params } => {
                let feature = self
                    .features
                    .iter_mut()
                    .find(|f| &f.name == name)
                    .ok_or_else(|| invalid("unknown precise feature"))?;
                let FeatureOperation::ProfileSweep {
                    params: current, ..
                } = &mut feature.operation
                else {
                    return Err(invalid("feature is not a precise ProfileSweep"));
                };
                if current.path.len() != params.path.len() {
                    return Err(invalid("precise sweep path station domain is immutable"));
                }
                *current = params.clone();
            }
            Action::EditLoft { name, params } => {
                let feature = self
                    .features
                    .iter_mut()
                    .find(|f| &f.name == name)
                    .ok_or_else(|| invalid("unknown precise feature"))?;
                let FeatureOperation::Loft {
                    params: current, ..
                } = &mut feature.operation
                else {
                    return Err(invalid("feature is not a precise Loft"));
                };
                if current.heights.len() != params.heights.len() {
                    return Err(invalid("precise loft section domain is immutable"));
                }
                *current = params.clone();
            }
            Action::EditOpenSweep { name, params } => {
                let feature = self
                    .features
                    .iter_mut()
                    .find(|f| &f.name == name)
                    .ok_or_else(|| invalid("unknown precise feature"))?;
                let FeatureOperation::OpenSweep {
                    params: current, ..
                } = &mut feature.operation
                else {
                    return Err(invalid("feature is not a precise OpenSweep"));
                };
                if current.path.len() != params.path.len() {
                    return Err(invalid("precise sweep path station domain is immutable"));
                }
                *current = params.clone();
            }
            Action::EditProfileSolid { name, params } => {
                let feature = self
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
            Action::EditRimFillet { name, params } => {
                let feature = self
                    .features
                    .iter_mut()
                    .find(|f| &f.name == name)
                    .ok_or_else(|| invalid("unknown precise feature"))?;
                let FeatureOperation::RimFillet { params: current } = &mut feature.operation else {
                    return Err(invalid("feature is not a precise rim fillet"));
                };
                if current.boundary != params.boundary {
                    return Err(invalid("precise rim fillet boundary is immutable"));
                }
                *current = params.clone();
            }
            Action::EditRoundedSolidDetail {
                name,
                params,
                profile,
            } => {
                let feature = self
                    .features
                    .iter_mut()
                    .find(|f| &f.name == name)
                    .ok_or_else(|| invalid("unknown precise feature"))?;
                let FeatureOperation::RoundedSolidDetail {
                    params: current,
                    profile: current_profile,
                    ..
                } = &mut feature.operation
                else {
                    return Err(invalid("feature is not a precise rounded solid detail"));
                };
                if std::mem::discriminant(current) != std::mem::discriminant(params) {
                    return Err(invalid("precise rounded detail kind is immutable"));
                }
                if let Some(profile) = profile {
                    if profile.points.len() != current_profile.points.len() {
                        return Err(invalid("precise rounded profile corner count is immutable"));
                    }
                    *current_profile = profile.clone();
                }
                *current = params.clone();
            }
            Action::EditRimChamfer { name, params } => {
                let feature = self
                    .features
                    .iter_mut()
                    .find(|f| &f.name == name)
                    .ok_or_else(|| invalid("unknown precise feature"))?;
                let FeatureOperation::RimChamfer { params: current } = &mut feature.operation
                else {
                    return Err(invalid("feature is not a precise rim chamfer"));
                };
                if current.boundary != params.boundary {
                    return Err(invalid("precise rim chamfer boundary is immutable"));
                }
                *current = params.clone();
            }
            Action::EditSolidDetail {
                name,
                params,
                profile,
            } => {
                let feature = self
                    .features
                    .iter_mut()
                    .find(|f| &f.name == name)
                    .ok_or_else(|| invalid("unknown precise feature"))?;
                let FeatureOperation::SolidDetail {
                    params: current,
                    profile: current_profile,
                    ..
                } = &mut feature.operation
                else {
                    return Err(invalid("feature is not a precise solid detail"));
                };
                if std::mem::discriminant(current) != std::mem::discriminant(params) {
                    return Err(invalid(
                        "precise solid detail construction kind is immutable",
                    ));
                }
                if let Some(profile) = profile {
                    if profile.points.len() != current_profile.points.len() {
                        return Err(invalid("precise detail profile corner count is immutable"));
                    }
                    *current_profile = profile.clone();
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
                let feature = self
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
                let feature = self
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
        Ok(())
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
                (
                    FeatureOperation::Revolve { .. }
                    | FeatureOperation::ProfileSweep { .. }
                    | FeatureOperation::Loft { .. }
                    | FeatureOperation::OpenSweep { .. }
                    | FeatureOperation::ProfileSolid { .. },
                    None,
                ) => None,
                (
                    FeatureOperation::Revolve { .. }
                    | FeatureOperation::ProfileSweep { .. }
                    | FeatureOperation::Loft { .. }
                    | FeatureOperation::OpenSweep { .. }
                    | FeatureOperation::ProfileSolid { .. },
                    Some(_),
                ) => {
                    return Err(invalid(
                        "precise profile constructor must not have a mesh target",
                    ));
                }
                (_, None) => return Err(invalid("precise targeted feature requires a target")),
                (_, Some(target)) => {
                    crate::targets::validate_structure(target)?;
                    let edge_target = matches!(
                        feature.operation,
                        FeatureOperation::CapBoundary { .. }
                            | FeatureOperation::ResampleBoundary { .. }
                            | FeatureOperation::BridgeLoops { .. }
                            | FeatureOperation::StitchLoops { .. }
                    );
                    let expected_kind = if edge_target {
                        EntityKind::Edge
                    } else {
                        EntityKind::Face
                    };
                    if target.entity_kind != expected_kind
                        || target.min_count == 0
                        || target.max_count > 100000
                    {
                        return Err(invalid(
                            "precise feature requires a nonempty bounded target of the operation entity kind",
                        ));
                    }
                    check_dependency(target, &all, &seen, &feature.name)?;
                    Some(target)
                }
            };
            match &feature.operation {
                FeatureOperation::SolidUnion { tool, .. } => {
                    crate::targets::validate_structure(tool)?;
                    if target.unwrap().max_count
                        > mesh_model::precise::cutting::MAX_UNION_OPERAND_FACES
                        || tool.entity_kind != EntityKind::Face
                        || tool.min_count == 0
                        || tool.max_count > mesh_model::precise::cutting::MAX_UNION_OPERAND_FACES
                    {
                        return Err(invalid(
                            "precise solid union requires two bounded count-checked complete solid face targets",
                        ));
                    }
                    check_dependency(tool, &all, &seen, &feature.name)?;
                }
                FeatureOperation::PlaneTrim { .. }
                | FeatureOperation::PlaneBisect { .. }
                | FeatureOperation::ProfileCut { .. } => {
                    if target.unwrap().max_count > mesh_model::precise::cutting::MAX_SOURCE_FACES {
                        return Err(invalid(
                            "precise cutting target exceeds bounded complete-component face budget",
                        ));
                    }
                }
                FeatureOperation::OpenBoundary { .. }
                | FeatureOperation::CapBoundary { .. }
                | FeatureOperation::ResampleBoundary { .. } => {
                    if target.unwrap().max_count > 256 {
                        return Err(invalid("precise connection target budget exceeds 256"));
                    }
                }
                FeatureOperation::BridgeLoops { second, .. }
                | FeatureOperation::StitchLoops { second, .. } => {
                    crate::targets::validate_structure(second)?;
                    if target.unwrap().max_count > 256
                        || second.entity_kind != EntityKind::Edge
                        || second.min_count == 0
                        || second.max_count > 256
                    {
                        return Err(invalid(
                            "precise connection loop targets require 1..=256 count-checked edges",
                        ));
                    }
                    check_dependency(second, &all, &seen, &feature.name)?;
                }
                FeatureOperation::Revolve { .. }
                | FeatureOperation::ProfileSweep { .. }
                | FeatureOperation::Loft { .. }
                | FeatureOperation::OpenSweep { .. }
                | FeatureOperation::ProfileSolid { .. } => (), // Constructor planner validates authored profiles and complete parameters.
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
                FeatureOperation::RimChamfer { .. } | FeatureOperation::RimFillet { .. } => {
                    if target.unwrap().max_count > 64 {
                        return Err(invalid("precise rim face budget exceeds 64"));
                    }
                }
                FeatureOperation::RoundedSolidDetail { params, exit, .. } => {
                    if target.unwrap().max_count > 64 {
                        return Err(invalid(
                            "precise rounded solid detail face budget exceeds 64",
                        ));
                    }
                    let through = matches!(
                        params,
                        mesh_model::precise::rounded_detail::Params::Through { .. }
                    );
                    if through != exit.is_some() {
                        return Err(invalid(
                            "precise rounded through detail requires an explicit exit target; other detail kinds forbid one",
                        ));
                    }
                    if let Some(exit) = exit {
                        crate::targets::validate_structure(exit)?;
                        if exit.entity_kind != EntityKind::Face
                            || exit.min_count == 0
                            || exit.max_count > 64
                        {
                            return Err(invalid(
                                "precise rounded detail exit requires 1..=64 count-checked faces",
                            ));
                        }
                        check_dependency(exit, &all, &seen, &feature.name)?;
                    }
                }
                FeatureOperation::SolidDetail { params, exit, .. } => {
                    if target.unwrap().max_count > 64 {
                        return Err(invalid("precise solid detail face budget exceeds 64"));
                    }
                    let through = matches!(
                        params,
                        mesh_model::precise::solid_detail::Params::Through { .. }
                    );
                    if through != exit.is_some() {
                        return Err(invalid(
                            "precise through detail requires an explicit exit target; other detail kinds forbid one",
                        ));
                    }
                    if let Some(exit) = exit {
                        crate::targets::validate_structure(exit)?;
                        if exit.entity_kind != EntityKind::Face
                            || exit.min_count == 0
                            || exit.max_count > 64
                        {
                            return Err(invalid(
                                "precise detail exit requires 1..=64 count-checked faces",
                            ));
                        }
                        check_dependency(exit, &all, &seen, &feature.name)?;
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
                if let FeatureOperation::Revolve { source, params } = &f.operation {
                    return Command::PreciseRevolve {
                        source: source.clone(),
                        params: params.clone(),
                        output_prefix: Some(f.name.clone()),
                    };
                }
                if let FeatureOperation::ProfileSweep { source, params } = &f.operation {
                    return Command::PreciseProfileSweep {
                        source: source.clone(),
                        params: params.clone(),
                        output_prefix: Some(f.name.clone()),
                    };
                }
                if let FeatureOperation::Loft { source, params } = &f.operation {
                    return Command::PreciseLoft {
                        source: source.clone(),
                        params: params.clone(),
                        output_prefix: Some(f.name.clone()),
                    };
                }
                if let FeatureOperation::OpenSweep { source, params } = &f.operation {
                    return Command::PreciseOpenSweep {
                        source: source.clone(),
                        params: params.clone(),
                        output_prefix: Some(f.name.clone()),
                    };
                }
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
                        FeatureOperation::Revolve { .. }
                        | FeatureOperation::ProfileSweep { .. }
                        | FeatureOperation::Loft { .. }
                        | FeatureOperation::OpenSweep { .. }
                        | FeatureOperation::ProfileSolid { .. } => {
                            unreachable!("handled constructor")
                        }
                        FeatureOperation::SolidUnion {
                            tool,
                            tool_placement,
                        } => SelectionOperation::PreciseSolidUnion {
                            tool: tool.clone(),
                            tool_placement: tool_placement.clone(),
                        },
                        FeatureOperation::PlaneTrim { params } => {
                            SelectionOperation::PrecisePlaneTrim {
                                params: params.clone(),
                            }
                        }
                        FeatureOperation::PlaneBisect { params } => {
                            SelectionOperation::PrecisePlaneBisect {
                                params: params.clone(),
                            }
                        }
                        FeatureOperation::ProfileCut { params } => {
                            SelectionOperation::PreciseProfileCut {
                                params: params.clone(),
                            }
                        }
                        FeatureOperation::OpenBoundary { params } => {
                            SelectionOperation::PreciseOpenBoundary {
                                params: params.clone(),
                            }
                        }
                        FeatureOperation::CapBoundary { params } => {
                            SelectionOperation::PreciseCapBoundary {
                                params: params.clone(),
                            }
                        }
                        FeatureOperation::ResampleBoundary { params } => {
                            SelectionOperation::PreciseResampleBoundary {
                                params: params.clone(),
                            }
                        }
                        FeatureOperation::BridgeLoops { params, second } => {
                            SelectionOperation::PreciseBridgeLoops {
                                params: params.clone(),
                                second: second.clone(),
                            }
                        }
                        FeatureOperation::StitchLoops { params, second } => {
                            SelectionOperation::PreciseStitchLoops {
                                params: params.clone(),
                                second: second.clone(),
                            }
                        }
                        FeatureOperation::RimFillet { params } => {
                            SelectionOperation::PreciseRimFillet {
                                params: params.clone(),
                            }
                        }
                        FeatureOperation::RoundedSolidDetail {
                            profile,
                            params,
                            exit,
                        } => SelectionOperation::PreciseRoundedSolidDetail {
                            profile: profile.clone(),
                            params: params.clone(),
                            exit: exit.clone(),
                        },
                        FeatureOperation::RimChamfer { params } => {
                            SelectionOperation::PreciseRimChamfer {
                                params: params.clone(),
                            }
                        }
                        FeatureOperation::SolidDetail {
                            profile,
                            params,
                            exit,
                        } => SelectionOperation::PreciseSolidDetail {
                            profile: profile.clone(),
                            params: params.clone(),
                            exit: exit.clone(),
                        },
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
