//! Sequential repair and reduction, followed by independent original-source gates.
use super::*;

/// Count-preserving repair budgets; quality policy is inherited from the pipeline.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct TriangleQualityRepairBudget {
    pub max_flips: usize,
    pub max_attempts: usize,
}
impl Default for TriangleQualityRepairBudget {
    fn default() -> Self {
        Self {
            max_flips: 32,
            max_attempts: 256,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct QualityLodPipelineOptions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub triangle_repair: Option<TriangleQualityRepairBudget>,
    pub target_triangles: usize,
    pub max_error: f32,
    pub lod: LodOptions,
    pub limits: LodQualityLimits,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum QualityLodPipelineStatus {
    Accepted,
    RepairFailed,
    TargetNotReached,
    OriginalQualityFailed,
    ProtectedAttributesFailed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct QualityLodPipelineResult {
    pub accepted: bool,
    pub target_reached: Option<bool>,
    pub quality_passed: Option<bool>,
    pub attributes_passed: Option<bool>,
    pub options: QualityLodPipelineOptions,
    pub status: QualityLodPipelineStatus,
    pub triangle_repair: Option<TriangleQualityRepairResult>,
    pub repair: QualityRepairResult,
    pub reduction: Option<QualityLod>,
    pub original_quality: Option<crate::quality::Report>,
    pub protected_attributes: Option<crate::attribute_preservation::Report>,
}

/// Each stage receives the same policy and its own candidate-evaluation budget.
/// Reduction freezes the repaired mesh as its reference; displacement and local
/// fidelity bounds reset between stages and provide no composite displacement
/// guarantee. Final sampled surface and protected-attribute checks use `source`.
/// Invalid inputs, evaluator resource exhaustion and reducer preflight errors
/// propagate as `ModelError`; ordinary gate failures retain their reports.
pub fn derive_quality_lod(
    source: &PolyMesh,
    options: &QualityLodPipelineOptions,
) -> Result<QualityLodPipelineResult, ModelError> {
    let repair_options = QualityRepairOptions {
        minimum_triangles: options.target_triangles,
        max_error: options.max_error,
        lod: options.lod.clone(),
        limits: options.limits.clone(),
    };
    let triangle_repair = if let Some(budget) = &options.triangle_repair {
        // Bound the new opt-in path before contact validation and triangulation.
        check_simplify_parameters(source, options.target_triangles, options.max_error)?;
        repair::validate_repair_options(source, &repair_options)?;
        Some(repair_triangle_quality(
            source,
            &TriangleQualityRepairOptions {
                limits: options.limits.clone(),
                max_flips: budget.max_flips,
                max_attempts: budget.max_attempts,
            },
        )?)
    } else {
        None
    };
    // A bounded flip pass can improve the source without meeting every limit.
    let repair_source = triangle_repair.as_ref().map_or(source, |stage| &stage.mesh);
    let repair = repair_mesh_quality(repair_source, &repair_options)?;
    if !repair.success {
        return Ok(QualityLodPipelineResult {
            accepted: false,
            target_reached: None,
            quality_passed: None,
            attributes_passed: None,
            options: options.clone(),
            status: QualityLodPipelineStatus::RepairFailed,
            triangle_repair,
            repair,
            reduction: None,
            original_quality: None,
            protected_attributes: None,
        });
    }
    let mut lod = options.lod.clone();
    lod.quality_limits = Some(options.limits.clone());
    let reduction = simplify_with_options(
        &repair.lod.lod.mesh,
        options.target_triangles,
        options.max_error,
        &lod,
    )?;
    finish(source, options, triangle_repair, repair, reduction)
}

fn finish(
    source: &PolyMesh,
    options: &QualityLodPipelineOptions,
    triangle_repair: Option<TriangleQualityRepairResult>,
    repair: QualityRepairResult,
    reduction: QualityLod,
) -> Result<QualityLodPipelineResult, ModelError> {
    let candidate = &reduction.lod.mesh;
    let original_quality =
        crate::quality::inspect(candidate, Some(source), &options.limits.quality)?;
    let protected_attributes = crate::attribute_preservation::inspect(
        source,
        candidate,
        &crate::attribute_preservation::Options::default(),
    )?;
    // Inspect even a missed target, and require equality rather than the legacy
    // reducer's <= target flag. Every returned candidate remains reviewable.
    let status = if original_quality.represented_triangles != options.target_triangles {
        QualityLodPipelineStatus::TargetNotReached
    } else if options.limits.check(&original_quality).is_err() {
        QualityLodPipelineStatus::OriginalQualityFailed
    } else if !protected_attributes.passed {
        QualityLodPipelineStatus::ProtectedAttributesFailed
    } else {
        QualityLodPipelineStatus::Accepted
    };
    Ok(QualityLodPipelineResult {
        accepted: status == QualityLodPipelineStatus::Accepted,
        target_reached: Some(original_quality.represented_triangles == options.target_triangles),
        quality_passed: Some(options.limits.check(&original_quality).is_ok()),
        attributes_passed: Some(protected_attributes.passed),
        options: options.clone(),
        status,
        triangle_repair,
        repair,
        reduction: Some(reduction),
        original_quality: Some(original_quality),
        protected_attributes: Some(protected_attributes),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn final_gate_rejects_drift_hidden_by_the_reset_stage_reference() {
        let source =
            crate::collision::hull(&[[0., 0., 0.], [2., 0., 0.], [0., 2., 0.], [0., 0., 2.]])
                .unwrap();
        let options = QualityLodPipelineOptions {
            triangle_repair: None,
            target_triangles: 4,
            max_error: 1.,
            lod: LodOptions {
                method: LodMethod::Qem,
                ..Default::default()
            },
            limits: LodQualityLimits {
                maximum_sampled_distance: Some(0.15),
                ..Default::default()
            },
        };
        let mut repair = repair_mesh_quality(
            &source,
            &QualityRepairOptions {
                minimum_triangles: 4,
                max_error: 1.,
                lod: options.lod.clone(),
                limits: options.limits.clone(),
            },
        )
        .unwrap();
        // Controlled valid stage outputs isolate the finalization contract from
        // candidate ordering. Two individually bounded translations accumulate.
        for point in repair.lod.lod.mesh.vertices.values_mut() {
            point[0] += 0.1;
        }
        repair.final_quality =
            crate::quality::inspect(&repair.lod.lod.mesh, Some(&source), &options.limits.quality)
                .unwrap();
        repair.changed = true;
        assert!(options.limits.check(&repair.final_quality).is_ok());
        let mut reduction = repair.lod.clone();
        for point in reduction.lod.mesh.vertices.values_mut() {
            point[0] += 0.1;
        }
        let local = crate::quality::inspect(
            &reduction.lod.mesh,
            Some(&repair.lod.lod.mesh),
            &options.limits.quality,
        )
        .unwrap();
        assert!(options.limits.check(&local).is_ok());
        let expected =
            crate::quality::inspect(&reduction.lod.mesh, Some(&source), &options.limits.quality)
                .unwrap();
        assert!(options.limits.check(&expected).is_err());
        let result = finish(&source, &options, None, repair, reduction).unwrap();
        assert!(!result.accepted);
        assert_eq!(
            result.status,
            QualityLodPipelineStatus::OriginalQualityFailed
        );
        assert_eq!(result.target_reached, Some(true));
        assert_eq!(result.quality_passed, Some(false));
        assert_eq!(result.original_quality, Some(expected));
        assert!(result.reduction.is_some());
    }
    #[test]
    fn final_gate_checks_attributes_and_exact_count_independently() {
        let source =
            crate::collision::hull(&[[0., 0., 0.], [2., 0., 0.], [0., 2., 0.], [0., 0., 2.]])
                .unwrap();
        let mut options = QualityLodPipelineOptions {
            triangle_repair: None,
            target_triangles: 4,
            max_error: 1.,
            lod: LodOptions {
                method: LodMethod::Qem,
                ..Default::default()
            },
            limits: LodQualityLimits {
                minimum_triangle_shape: Some(0.),
                ..Default::default()
            },
        };
        let repair = repair_mesh_quality(
            &source,
            &QualityRepairOptions {
                minimum_triangles: 4,
                max_error: 1.,
                lod: options.lod.clone(),
                limits: options.limits.clone(),
            },
        )
        .unwrap();
        let mut candidate = repair.lod.clone();
        for face in candidate.lod.mesh.faces.values_mut() {
            face.material = 9;
        }
        let result = finish(&source, &options, None, repair.clone(), candidate.clone()).unwrap();
        assert_eq!(
            result.status,
            QualityLodPipelineStatus::ProtectedAttributesFailed
        );
        assert_eq!(result.quality_passed, Some(true));
        assert_eq!(result.attributes_passed, Some(false));
        assert!(!result.accepted);
        options.target_triangles = 5;
        candidate.lod.target_reached = true;
        let result = finish(&source, &options, None, repair, candidate).unwrap();
        assert_eq!(result.status, QualityLodPipelineStatus::TargetNotReached);
        assert_eq!(result.target_reached, Some(false));
        assert_eq!(result.attributes_passed, Some(false));
        assert!(!result.accepted);
    }
}
