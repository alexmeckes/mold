//! Opt-in whole-surface checks; sampling is exactly the public quality evaluator's policy.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct LodQualityLimits {
    pub minimum_triangle_shape: Option<f64>,
    pub minimum_triangle_angle_degrees: Option<f64>,
    pub maximum_triangle_edge_ratio: Option<f64>,
    pub maximum_sampled_distance: Option<f64>,
    pub maximum_sampled_normal_deviation_degrees: Option<f64>,
    pub quality: crate::quality::Options,
    /// Candidate reports per independently reduced level; preflight is excluded.
    pub max_evaluations: usize,
}
impl Default for LodQualityLimits {
    fn default() -> Self {
        Self {
            minimum_triangle_shape: None,
            minimum_triangle_angle_degrees: None,
            maximum_triangle_edge_ratio: None,
            maximum_sampled_distance: None,
            maximum_sampled_normal_deviation_degrees: None,
            quality: crate::quality::Options::default(),
            max_evaluations: 128,
        }
    }
}
impl LodQualityLimits {
    pub(super) fn validate(&self) -> Result<(), ModelError> {
        let bounded = |value: Option<f64>, lo, hi| {
            value.is_none_or(|v| v.is_finite() && (lo..=hi).contains(&v))
        };
        if !bounded(self.minimum_triangle_shape, 0., 1.)
            || !bounded(self.minimum_triangle_angle_degrees, 0., 60.)
            || !bounded(self.maximum_triangle_edge_ratio, 1., 1e12)
            || !bounded(self.maximum_sampled_distance, 0., f64::MAX)
            || !bounded(self.maximum_sampled_normal_deviation_degrees, 0., 180.)
            || !(1..=4096).contains(&self.max_evaluations)
            || !(1..=crate::quality::MAX_SAMPLES).contains(&self.quality.max_samples_per_direction)
            || !(1..=crate::quality::MAX_TRIANGLE_TESTS).contains(&self.quality.max_triangle_tests)
            || !(1..=crate::quality::MAX_HOTSPOTS).contains(&self.quality.hotspot_limit)
        {
            return Err(invalid(
                "LOD quality_limits exceed finite threshold or work bounds",
            ));
        }
        if self.minimum_triangle_shape.is_none()
            && self.minimum_triangle_angle_degrees.is_none()
            && self.maximum_triangle_edge_ratio.is_none()
            && !self.needs_reference()
        {
            return Err(invalid(
                "LOD quality_limits requires at least one threshold",
            ));
        }
        Ok(())
    }
    fn needs_reference(&self) -> bool {
        self.maximum_sampled_distance.is_some()
            || self.maximum_sampled_normal_deviation_degrees.is_some()
    }
    pub(super) fn check(&self, report: &crate::quality::Report) -> Result<(), Rejection> {
        if self
            .minimum_triangle_shape
            .is_some_and(|v| report.triangle_shape.as_ref().is_none_or(|d| d.min < v))
        {
            return Err(Rejection::TriangleShapeLimit);
        }
        if self.minimum_triangle_angle_degrees.is_some_and(|v| {
            report
                .triangle_minimum_angle_degrees
                .as_ref()
                .is_none_or(|d| d.min < v)
        }) {
            return Err(Rejection::TriangleAngleLimit);
        }
        if self.maximum_triangle_edge_ratio.is_some_and(|v| {
            report
                .triangle_edge_ratio
                .as_ref()
                .is_none_or(|d| d.max > v)
        }) {
            return Err(Rejection::TriangleEdgeRatioLimit);
        }
        if self.maximum_sampled_distance.is_some_and(|v| {
            report
                .reference
                .as_ref()
                .is_none_or(|r| r.maximum_sampled_distance > v)
        }) {
            return Err(Rejection::SampledDistanceLimit);
        }
        if self
            .maximum_sampled_normal_deviation_degrees
            .is_some_and(|v| {
                report
                    .reference
                    .as_ref()
                    .is_none_or(|r| r.maximum_sampled_normal_deviation_degrees > v)
            })
        {
            return Err(Rejection::SampledNormalLimit);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct LodQualityGuardReport {
    pub limits: LodQualityLimits,
    /// True independently of whether the requested triangle target was attained.
    pub passed: bool,
    /// Source and prepared-baseline inspections, outside the per-level candidate cap.
    pub preflight_evaluations: usize,
    /// Exact evaluator report for the returned mesh. Reference samples, if any,
    /// use the immutable authored source; they are not a Hausdorff certificate.
    pub report: crate::quality::Report,
}

#[derive(Clone)]
pub(super) struct Reference {
    original: PolyMesh,
    pub(super) limits: LodQualityLimits,
    report: crate::quality::Report,
    preflight_evaluations: usize,
}
impl Reference {
    pub(super) fn new(
        original: &PolyMesh,
        prepared: &PolyMesh,
        limits: &LodQualityLimits,
    ) -> Result<Self, ModelError> {
        let reference = limits.needs_reference().then_some(original);
        let source_report = crate::quality::inspect(original, reference, &limits.quality)?;
        limits
            .check(&source_report)
            .map_err(|_| invalid("LOD quality_limits are not satisfied by the original source"))?;
        let preflight_evaluations = if original == prepared { 1 } else { 2 };
        let report = if original == prepared {
            source_report
        } else {
            let report = crate::quality::inspect(prepared, reference, &limits.quality)?;
            limits.check(&report).map_err(|_| {
                invalid("LOD quality_limits are not satisfied by the prepared source")
            })?;
            report
        };
        Ok(Self {
            original: original.clone(),
            limits: limits.clone(),
            report,
            preflight_evaluations,
        })
    }
    pub(super) fn inspect(&self, mesh: &PolyMesh) -> Result<crate::quality::Report, ModelError> {
        crate::quality::inspect(
            mesh,
            self.limits.needs_reference().then_some(&self.original),
            &self.limits.quality,
        )
    }
    pub(super) fn accept(&mut self, report: crate::quality::Report) {
        self.report = report;
    }
    pub(super) fn finish(self) -> LodQualityGuardReport {
        LodQualityGuardReport {
            limits: self.limits,
            passed: true,
            preflight_evaluations: self.preflight_evaluations,
            report: self.report,
        }
    }
}
