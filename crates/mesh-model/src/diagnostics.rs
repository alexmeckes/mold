//! Structured evidence emitted at validation sites; never a source of relaxed bounds.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticCode {
    InvalidInput,
    UnsupportedTopology,
    NoFreeVertices,
    NoFreeInfluence,
    BoundExceeded,
    NonConvergence,
    ObjectiveNotImproved,
    LegacyInvalid,
    LegacyUnsupported,
    Intersection,
    PreflightUnsupported,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct NumericBound {
    pub minimum: Option<f64>,
    pub maximum: Option<f64>,
    pub minimum_inclusive: bool,
    pub maximum_inclusive: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Diagnostic {
    pub code: DiagnosticCode,
    pub message: String,
    /// Request field or measured quantity. None means the legacy validator does not identify it.
    pub field: Option<String>,
    /// Region name, rather than unscoped generated entity IDs.
    pub region: Option<String>,
    /// None explicitly means unknown or not a scalar quantity.
    pub observed: Option<f64>,
    pub required: Option<NumericBound>,
    pub next_inspection: Vec<String>,
}
impl std::fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl ModelError {
    pub fn diagnostic(&self) -> Diagnostic {
        match self {
            Self::Diagnostic(d) => (**d).clone(),
            Self::Invalid(message) => legacy(DiagnosticCode::LegacyInvalid, message),
            Self::Unsupported(message) => legacy(DiagnosticCode::LegacyUnsupported, message),
            Self::Intersection { .. } => legacy(DiagnosticCode::Intersection, &self.to_string()),
        }
    }
}
fn legacy(code: DiagnosticCode, message: &str) -> Diagnostic {
    Diagnostic {
        code,
        message: message.into(),
        field: None,
        region: None,
        observed: None,
        required: None,
        next_inspection: vec!["describe_operation".into(), "inspect".into()],
    }
}
pub(crate) fn failure(
    code: DiagnosticCode,
    field: &str,
    message: &str,
    observed: Option<f64>,
    maximum: Option<f64>,
) -> ModelError {
    let required = if matches!(code, DiagnosticCode::NoFreeVertices) {
        Some(NumericBound {
            minimum: Some(1.),
            maximum: None,
            minimum_inclusive: true,
            maximum_inclusive: false,
        })
    } else {
        maximum
            .filter(|v| v.is_finite())
            .map(|maximum| NumericBound {
                minimum: None,
                maximum: Some(maximum),
                minimum_inclusive: false,
                maximum_inclusive: true,
            })
    };
    ModelError::Diagnostic(Box::new(Diagnostic {
        code,
        message: message.into(),
        field: Some(field.into()),
        region: Some("selected_patch".into()),
        observed: observed.filter(|v| v.is_finite()),
        required,
        next_inspection: vec![
            "describe_operation".into(),
            "sample_subdivision_frames".into(),
            "inspect".into(),
        ],
    }))
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct PatchSupport {
    pub selected_faces: usize,
    pub patch_vertices: usize,
    pub boundary_vertices: usize,
    pub pinned_vertices: usize,
    pub fixed_vertices: usize,
    pub free_vertices: usize,
}
/// This uses the same disk and fixed/free partition as the actual subdivision solve.
pub(crate) fn patch_support(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
) -> Result<PatchSupport, ModelError> {
    if !(4..=64).contains(&faces.len())
        || faces.iter().collect::<BTreeSet<_>>().len() != faces.len()
    {
        return Err(invalid("patch support requires 4..64 distinct faces"));
    }
    let polygons = faces
        .iter()
        .map(|id| {
            source
                .faces
                .get(id)
                .map(|f| f.vertices.clone())
                .ok_or_else(|| invalid("missing subdivision surface face"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let (boundary, _) = quad_junction::disk(&polygons, None)?;
    let ids = polygons.iter().flatten().copied().collect::<BTreeSet<_>>();
    let boundary = boundary.into_iter().collect::<BTreeSet<_>>();
    let pinned = pins.iter().copied().collect::<BTreeSet<_>>();
    if pinned.len() != pins.len() || !pinned.is_subset(&ids) {
        return Err(invalid(
            "subdivision surface pins must be distinct patch vertices",
        ));
    }
    let fixed = boundary.union(&pinned).copied().collect::<BTreeSet<_>>();
    Ok(PatchSupport {
        selected_faces: faces.len(),
        patch_vertices: ids.len(),
        boundary_vertices: boundary.len(),
        pinned_vertices: pinned.len(),
        fixed_vertices: fixed.len(),
        free_vertices: ids.difference(&fixed).count(),
    })
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PreflightStatus {
    Ready,
    Rejected,
    Unsupported,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct PreflightReport {
    pub status: PreflightStatus,
    /// CPU planning/reference validation only; publication still requires its configured executor.
    pub execution: String,
    pub assessed_stages: Vec<String>,
    pub executor_verified: bool,
    /// Absent when region support could not be established.
    pub support: Option<PatchSupport>,
    pub diagnostics: Vec<Diagnostic>,
}
/// Read-only prospective validation through the actual planner and CPU recipe
/// oracle. This allocates only a private candidate, never document revisions or
/// published IDs. It does not verify the configured execution backend.
pub fn preflight(source: &PolyMesh, operation: &Operation) -> PreflightReport {
    let support = match operation {
        Operation::SubdivisionJointFit { faces, pins, .. }
        | Operation::SubdivisionConstrainedFair { faces, pins, .. }
        | Operation::SubdivisionCurveBrush { faces, pins, .. }
        | Operation::SubdivisionContourSpacing { faces, pins, .. } => {
            patch_support(source, faces, pins).ok()
        }
        _ => None,
    };
    let mut assessed_stages = vec!["actual_operation_planner".into()];
    let result = plan(source, operation).and_then(|candidate| {
        assessed_stages.push("cpu_reference_recipe_oracle".into());
        let represented = evaluate_reference(&candidate)?;
        assessed_stages.push("represented_candidate_validation".into());
        validate(&represented)
    });
    let status = match &result {
        Ok(_) => PreflightStatus::Ready,
        Err(ModelError::Unsupported(_)) => PreflightStatus::Unsupported,
        Err(ModelError::Diagnostic(d)) if d.code == DiagnosticCode::UnsupportedTopology => {
            PreflightStatus::Unsupported
        }
        Err(_) => PreflightStatus::Rejected,
    };
    PreflightReport {
        status,
        execution: "cpu_planning_reference".into(),
        assessed_stages,
        executor_verified: false,
        support,
        diagnostics: result.err().map(|e| e.diagnostic()).into_iter().collect(),
    }
}
