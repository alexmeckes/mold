use super::*;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BuildPhase {
    BeforeInitialization,
    AfterInitialization,
    Iteration,
    Block,
    LineSearch,
    FinalValidation,
    Complete,
}
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
pub struct BuildObservation {
    pub phase: BuildPhase,
    pub iteration: u32,
    pub block: usize,
    pub attempt: usize,
    pub projected_residual: Option<f64>,
    pub objective: Option<f64>,
    pub rejection: Option<String>,
    pub work: u64,
}
pub const WORK_BUDGET_EXHAUSTED: &str =
    "precise reconstruction deterministic work budget exhausted before publication";
pub const BUILD_CANCELLED: &str = "precise reconstruction cancelled before publication";

/// Cooperative cancellation is checked between bounded phases. A single geometry
/// guard or factorization is indivisible and has no wall-clock interruption bound.
#[derive(Clone)]
pub struct BuildControl {
    pub cancelled: Arc<AtomicBool>,
    pub progress: Option<Arc<dyn Fn(BuildObservation) + Send + Sync>>,
    pub max_work: u64,
}
impl Default for BuildControl {
    fn default() -> Self {
        Self {
            cancelled: Arc::new(AtomicBool::new(false)),
            progress: None,
            max_work: u64::MAX,
        }
    }
}
pub(super) struct Tracker<'a> {
    control: &'a BuildControl,
    work: u64,
}
impl<'a> Tracker<'a> {
    pub(super) fn new(control: &'a BuildControl) -> Self {
        Self { control, work: 0 }
    }
    // Keep one explicit argument per public observation field so call sites show
    // phase coordinates and optional measurements together; work is tracker-owned.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn observe(
        &mut self,
        phase: BuildPhase,
        iteration: u32,
        block: usize,
        attempt: usize,
        residual: Option<f64>,
        objective: Option<f64>,
        rejection: Option<String>,
    ) -> Result<(), ModelError> {
        if self.control.cancelled.load(Ordering::Relaxed) {
            return Err(unsupported(BUILD_CANCELLED));
        }
        if self.work >= self.control.max_work {
            return Err(unsupported(WORK_BUDGET_EXHAUSTED));
        }
        self.work += 1;
        if let Some(callback) = &self.control.progress {
            callback(BuildObservation {
                phase,
                iteration,
                block,
                attempt,
                projected_residual: residual.filter(|x| x.is_finite()),
                objective: objective.filter(|x| x.is_finite()),
                rejection,
                work: self.work,
            });
        }
        if self.control.cancelled.load(Ordering::Relaxed) {
            return Err(unsupported(BUILD_CANCELLED));
        }
        Ok(())
    }
}
