//! Quality-gated in-memory GLB derivation in the unchanged source coordinate domain.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct QualityLodExportOptions {
    pub pipeline: QualityLodPipelineOptions,
    /// Optional read-only policy over every face of the final candidate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uv_quality: Option<crate::game::uv_quality::Options>,
    pub export: crate::game::export::Options,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum QualityLodExportFailure {
    CheckerIssues,
    UvQuality,
    AttributeFidelity,
    DrawnTriangleCount,
    DecodedTriangleCount,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct QualityLodExportResult {
    pub pipeline: QualityLodPipelineResult,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uv_quality: Option<crate::game::uv_quality::Assessment>,
    pub export_check: Option<serde_json::Value>,
    pub export_fidelity: Option<crate::export_checks::GlbFidelityReport>,
    pub ready: bool,
    pub export_failures: Vec<QualityLodExportFailure>,
    /// Available only after all gates pass; never serialized into reports.
    #[serde(skip)]
    #[schemars(skip)]
    pub bytes: Option<Vec<u8>>,
}

/// Verification of caller-supplied saved bytes against one derived candidate.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct QualityLodExportVerification {
    pub pipeline: QualityLodPipelineResult,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uv_quality: Option<crate::game::uv_quality::Assessment>,
    pub export_check: Option<serde_json::Value>,
    pub export_fidelity: Option<crate::export_checks::GlbFidelityReport>,
    pub verified: bool,
    pub export_failures: Vec<QualityLodExportFailure>,
}

/// Verify supplied bytes without encoding or changing source state. Rejected
/// pipelines skip byte inspection; accepted candidates require zero pivot,
/// valid export settings, exact triangle counts and owned attribute fidelity.
pub fn verify_quality_lod_export(
    source: &PolyMesh,
    options: &QualityLodExportOptions,
    bytes: &[u8],
    textures: &crate::game::export::EmbeddedTextures,
) -> Result<QualityLodExportVerification, ModelError> {
    if options.export.pivot.iter().any(|&value| value != 0.) {
        return Err(invalid("quality LOD export requires zero pivot"));
    }
    let pipeline = derive_quality_lod(source, &options.pipeline)?;
    if !pipeline.accepted {
        return Ok(QualityLodExportVerification {
            pipeline,
            uv_quality: None,
            export_check: None,
            export_fidelity: None,
            verified: false,
            export_failures: vec![],
        });
    }
    let candidate = &pipeline
        .reduction
        .as_ref()
        .ok_or_else(|| invalid("accepted quality LOD pipeline requires reduction"))?
        .lod
        .mesh;
    let uv_quality = assess_candidate_uv(candidate, options)?;
    if uv_quality
        .as_ref()
        .is_some_and(|assessment| !assessment.passed)
    {
        return Ok(QualityLodExportVerification {
            pipeline,
            uv_quality,
            export_check: None,
            export_fidelity: None,
            verified: false,
            export_failures: vec![QualityLodExportFailure::UvQuality],
        });
    }
    crate::game::export::validate_options(candidate, &options.export)?;
    let (report, fidelity) = check_export_bytes(candidate, options, bytes, textures)?;
    let export_failures =
        export_failures(&report, options.pipeline.target_triangles, fidelity.passed);
    Ok(QualityLodExportVerification {
        pipeline,
        uv_quality,
        export_check: Some(report),
        export_fidelity: Some(fidelity),
        verified: export_failures.is_empty(),
        export_failures,
    })
}

/// Derive once, encode only an accepted pipeline candidate, and check those exact
/// bytes before releasing them. No document or filesystem state is changed.
/// Checks represented geometry and owned corner/tangent/material/layout fidelity.
/// Only zero pivot is supported. External images require the explicit texture API.
pub fn export_quality_lod(
    source: &PolyMesh,
    options: &QualityLodExportOptions,
) -> Result<QualityLodExportResult, ModelError> {
    export_quality_lod_with_textures(source, options, &Default::default())
}

/// Embed explicitly supplied static PNGs and require exact image-byte fidelity.
/// Geometry/quality acceptance and publication eligibility are unchanged.
/// Empty inputs preserve the ordinary export route; this function performs no IO.
pub fn export_quality_lod_with_textures(
    source: &PolyMesh,
    options: &QualityLodExportOptions,
    textures: &crate::game::export::EmbeddedTextures,
) -> Result<QualityLodExportResult, ModelError> {
    if options.export.pivot.iter().any(|&value| value != 0.) {
        return Err(invalid("quality LOD export requires zero pivot"));
    }
    let pipeline = derive_quality_lod(source, &options.pipeline)?;
    if !pipeline.accepted {
        return Ok(QualityLodExportResult {
            pipeline,
            uv_quality: None,
            export_check: None,
            export_fidelity: None,
            ready: false,
            export_failures: vec![],
            bytes: None,
        });
    }
    let candidate = &pipeline
        .reduction
        .as_ref()
        .ok_or_else(|| invalid("accepted quality LOD pipeline requires reduction"))?
        .lod
        .mesh;
    let uv_quality = assess_candidate_uv(candidate, options)?;
    if uv_quality
        .as_ref()
        .is_some_and(|assessment| !assessment.passed)
    {
        return Ok(QualityLodExportResult {
            pipeline,
            uv_quality,
            export_check: None,
            export_fidelity: None,
            ready: false,
            export_failures: vec![QualityLodExportFailure::UvQuality],
            bytes: None,
        });
    }
    let bytes = crate::game::export::glb_with_textures(candidate, &options.export, textures)?;
    let (report, fidelity) = check_export_bytes(candidate, options, &bytes, textures)?;
    let (export_failures, bytes) = checked_bytes(
        bytes,
        &report,
        options.pipeline.target_triangles,
        fidelity.passed,
    );
    let ready = bytes.is_some();
    Ok(QualityLodExportResult {
        pipeline,
        uv_quality,
        export_check: Some(report),
        export_fidelity: Some(fidelity),
        ready,
        export_failures,
        bytes,
    })
}

/// Both publication and saved-byte verification assess the identical complete
/// candidate, preserving the diagnostic evaluator's bounds and error behavior.
fn assess_candidate_uv(
    candidate: &PolyMesh,
    options: &QualityLodExportOptions,
) -> Result<Option<crate::game::uv_quality::Assessment>, ModelError> {
    options
        .uv_quality
        .as_ref()
        .map(|policy| {
            let faces = candidate.faces.keys().copied().collect::<Vec<_>>();
            crate::game::uv_quality::assess(candidate, &faces, policy)
        })
        .transpose()
}

fn check_export_bytes(
    candidate: &PolyMesh,
    options: &QualityLodExportOptions,
    bytes: &[u8],
    textures: &crate::game::export::EmbeddedTextures,
) -> Result<(serde_json::Value, crate::export_checks::GlbFidelityReport), ModelError> {
    let report = crate::export_checks::check_glb_bytes(bytes)
        .map_err(|message| invalid(&format!("quality LOD GLB check: {message}")))?;
    let fidelity = crate::export_checks::check_owned_glb_fidelity_with_textures(
        bytes,
        candidate,
        &options.export,
        textures,
    )
    .map_err(|message| invalid(&format!("quality LOD GLB fidelity check: {message}")))?;
    Ok((report, fidelity))
}

fn checked_bytes(
    bytes: Vec<u8>,
    report: &serde_json::Value,
    target: usize,
    fidelity_passed: bool,
) -> (Vec<QualityLodExportFailure>, Option<Vec<u8>>) {
    let failures = export_failures(report, target, fidelity_passed);
    let released = failures.is_empty().then_some(bytes);
    (failures, released)
}

fn export_failures(
    report: &serde_json::Value,
    target: usize,
    fidelity_passed: bool,
) -> Vec<QualityLodExportFailure> {
    let mut failures = Vec::new();
    if report["ok"].as_bool() != Some(true) {
        failures.push(QualityLodExportFailure::CheckerIssues);
    }
    for (key, failure) in [
        (
            "drawn_triangles",
            QualityLodExportFailure::DrawnTriangleCount,
        ),
        (
            "decoded_triangles",
            QualityLodExportFailure::DecodedTriangleCount,
        ),
    ] {
        if report["counts"][key].as_u64() != u64::try_from(target).ok() {
            failures.push(failure);
        }
    }
    if !fidelity_passed {
        failures.push(QualityLodExportFailure::AttributeFidelity);
    }
    failures
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn fidelity_failure_withholds_otherwise_valid_bytes() {
        let good = json!({"ok":true,"counts":{"drawn_triangles":4,"decoded_triangles":4}});
        let (failures, bytes) = checked_bytes(vec![1, 2, 3], &good, 4, false);
        assert_eq!(failures, vec![QualityLodExportFailure::AttributeFidelity]);
        assert!(bytes.is_none());
        let (failures, bytes) = checked_bytes(vec![1, 2, 3], &good, 4, true);
        assert!(failures.is_empty());
        assert_eq!(bytes, Some(vec![1, 2, 3]));
    }

    #[test]
    fn byte_gate_requires_success_and_both_exact_counts() {
        let good = json!({"ok":true,"counts":{"drawn_triangles":4,"decoded_triangles":4}});
        assert!(export_failures(&good, 4, true).is_empty());
        assert_eq!(
            export_failures(&good, 3, true),
            vec![
                QualityLodExportFailure::DrawnTriangleCount,
                QualityLodExportFailure::DecodedTriangleCount
            ]
        );
        for bad in [
            json!({"ok":false,"counts":{"drawn_triangles":4,"decoded_triangles":4}}),
            json!({"ok":true,"counts":{"drawn_triangles":4,"decoded_triangles":3}}),
            json!({"ok":true,"counts":{"drawn_triangles":3,"decoded_triangles":4}}),
            json!({"ok":true}),
        ] {
            assert!(!export_failures(&bad, 4, true).is_empty());
        }
    }
}
