//! Prepared single-thread baseline with bounded candidate overlays.
use mesh_core::{KernelError, Mesh, SplitRequest, interpolate, validate_mesh};
use std::collections::HashMap;
fn key(mut e: [u32; 2]) -> [u32; 2] {
    e.sort();
    e
}
#[derive(Clone, Copy)]
struct Face {
    tri: [u32; 3],
    uv: [[f32; 2]; 3],
}
#[derive(Default)]
struct Overlay {
    positions: Vec<[f32; 3]>,
    changed: Vec<(usize, Face)>,
    appended: Vec<Face>,
}
#[derive(Debug, Default, Clone, Copy)]
pub struct CpuWinnerCounters {
    pub candidate_count: usize,
    pub full_mesh_materializations: usize,
    /// Total selected-output validation calls (legacy name).
    pub full_validations: usize,
    pub full_validation_calls: usize,
    pub region_validation_calls: usize,
    pub validation_discovery_ms: f64,
    pub validation_local_ms: f64,
    pub validation_fallback_ms: f64,
    pub changed_faces: usize,
    pub affected_vertices: usize,
    pub candidate_score_selection_ms: f64,
    pub target_field_ms: f64,
    pub branch_build_ms: f64,
    /// Aggregate worker time for parallel calls, not additive wall stages.
    pub surface_scoring_ms: f64,
    pub actual_workers: usize,
    pub parallel_candidates_wall_ms: f64,
    pub winner_materialize_validate_ms: f64,
    pub winner_materialize_ms: f64,
    pub winner_validation_ms: f64,
}
#[derive(Debug)]
pub enum CpuWinnerOutcome {
    None,
    Accepted(Mesh),
    RejectedWinner(String),
}
#[derive(Debug)]
pub struct CpuWinner {
    /// Selection before topology validation; retained even when that winner is rejected.
    pub selected_index: Option<usize>,
    pub selected_score: Option<f32>,
    pub outcome: CpuWinnerOutcome,
    pub counters: CpuWinnerCounters,
}
type CandidateRun = (Option<(usize, f32, Overlay)>, f64, f64);
pub struct PreparedCpu {
    base: Mesh,
    incidence: HashMap<[u32; 2], Vec<usize>>,
    validation: mesh_core::PreparedValidation,
    centroids: Vec<[f32; 3]>,
}
impl PreparedCpu {
    /// Validate and cache immutable source incidence outside timed candidate trials.
    pub fn new(base: &Mesh) -> Result<Self, KernelError> {
        let validation = mesh_core::PreparedValidation::new(base)?;
        let mut incidence: HashMap<_, Vec<_>> = HashMap::new();
        for (i, t) in base.triangles.iter().enumerate() {
            for k in 0..3 {
                incidence
                    .entry(key([t[k], t[(k + 1) % 3]]))
                    .or_default()
                    .push(i);
            }
        }
        Ok(Self {
            base: base.clone(),
            incidence,
            validation,
            centroids: base
                .triangles
                .iter()
                .map(|t| mesh_core::scoring::score_centroid(t.map(|v| base.positions[v as usize])))
                .collect(),
        })
    }
    pub fn scoring_cache_bytes(&self) -> u64 {
        (self.centroids.len() * 12) as u64
    }
    pub fn validation_cache_estimated_bytes(&self) -> u64 {
        self.validation.estimated_bytes()
    }
    fn face(&self, o: &Overlay, i: usize) -> Face {
        if i >= self.base.triangles.len() {
            o.appended[i - self.base.triangles.len()]
        } else {
            o.changed
                .iter()
                .find(|(j, _)| *j == i)
                .map(|(_, f)| *f)
                .unwrap_or(Face {
                    tri: self.base.triangles[i],
                    uv: self.base.corner_uvs[i],
                })
        }
    }
    fn position(&self, o: &Overlay, v: u32) -> [f32; 3] {
        if (v as usize) < self.base.positions.len() {
            self.base.positions[v as usize]
        } else {
            o.positions[v as usize - self.base.positions.len()]
        }
    }
    fn branch(&self, requests: &[SplitRequest]) -> Result<Overlay, KernelError> {
        let fail = || KernelError::InvalidMesh("invalid prepared split".into());
        if requests.len() > 4
            || self
                .base
                .positions
                .len()
                .checked_add(requests.len())
                .is_none_or(|n| n > u32::MAX as usize)
        {
            return Err(fail());
        }
        let mut o = Overlay::default();
        for r in requests {
            if !r.t.is_finite()
                || r.t <= 0.
                || r.t >= 1.
                || r.edge[0] == r.edge[1]
                || r.edge
                    .iter()
                    .any(|&v| v as usize >= self.base.positions.len() + o.positions.len())
            {
                return Err(fail());
            }
            // Only cached incident source faces and the <=16 edited/appended faces are visited.
            let mut faces = self
                .incidence
                .get(&key(r.edge))
                .cloned()
                .unwrap_or_default();
            faces.extend(o.changed.iter().map(|(i, _)| *i));
            faces.extend(self.base.triangles.len()..self.base.triangles.len() + o.appended.len());
            faces.sort_unstable();
            faces.dedup();
            faces.retain(|&i| r.edge.iter().all(|v| self.face(&o, i).tri.contains(v)));
            if faces.is_empty() || faces.len() > 2 {
                return Err(fail());
            }
            let p = interpolate(
                self.position(&o, r.edge[0]),
                self.position(&o, r.edge[1]),
                r.t,
            );
            if p.iter().any(|x| !x.is_finite()) {
                return Err(fail());
            }
            let v = (self.base.positions.len() + o.positions.len()) as u32;
            o.positions.push(p);
            for fi in faces {
                let Face { tri, uv } = self.face(&o, fi);
                let a = (0..3)
                    .find(|&k| r.edge.contains(&tri[k]) && r.edge.contains(&tri[(k + 1) % 3]))
                    .unwrap();
                let (b, c) = ((a + 1) % 3, (a + 2) % 3);
                let (ua, ub) = if tri[a] == r.edge[0] {
                    (uv[a], uv[b])
                } else {
                    (uv[b], uv[a])
                };
                let mid = interpolate(ua, ub, r.t);
                if mid.iter().any(|x| !x.is_finite()) {
                    return Err(fail());
                }
                let f = Face {
                    tri: [tri[a], v, tri[c]],
                    uv: [uv[a], mid, uv[c]],
                };
                if fi >= self.base.triangles.len() {
                    o.appended[fi - self.base.triangles.len()] = f;
                } else if let Some((_, old)) = o.changed.iter_mut().find(|(i, _)| *i == fi) {
                    *old = f;
                } else {
                    o.changed.push((fi, f));
                }
                o.appended.push(Face {
                    tri: [v, tri[b], tri[c]],
                    uv: [mid, uv[b], uv[c]],
                });
            }
        }
        Ok(o)
    }
    fn materialize(&self, o: Overlay) -> Mesh {
        let mut out = self.base.clone();
        out.positions.extend(o.positions);
        for (i, f) in o.changed {
            out.triangles[i] = f.tri;
            out.corner_uvs[i] = f.uv;
        }
        for f in o.appended {
            out.triangles.push(f.tri);
            out.corner_uvs.push(f.uv);
        }
        out
    }
    /// Score latest appended position with ((dx*dx + dy*dy) + dz*dz),
    /// exclude operation errors, empty branches and nonfinite scores; ties keep input order.
    /// Geometry validity is checked exactly once after selecting the winner, without fallback.
    pub fn winner(
        &self,
        candidates: &[Vec<SplitRequest>],
        target: [f32; 3],
    ) -> Result<CpuWinner, KernelError> {
        self.winner_with_validation(candidates, target, mesh_core::ValidationMode::Optimized)
    }
    pub fn winner_with_validation(
        &self,
        candidates: &[Vec<SplitRequest>],
        target: [f32; 3],
        validation: mesh_core::ValidationMode,
    ) -> Result<CpuWinner, KernelError> {
        self.winner_with_policy(
            candidates,
            target,
            validation,
            mesh_core::ScorePolicy::LatestVertexDistance,
        )
    }
    pub fn winner_with_policy(
        &self,
        candidates: &[Vec<SplitRequest>],
        target: [f32; 3],
        validation: mesh_core::ValidationMode,
        policy: mesh_core::ScorePolicy,
    ) -> Result<CpuWinner, KernelError> {
        self.winner_with_policy_parallel(candidates, target, validation, policy, 1)
    }
    /// Worker creation/join are timed. Branch/scoring counters sum worker-ms;
    /// parallel_candidates_wall_ms is elapsed wall time, excluding target preparation.
    pub fn winner_with_policy_parallel(
        &self,
        candidates: &[Vec<SplitRequest>],
        target: [f32; 3],
        validation: mesh_core::ValidationMode,
        policy: mesh_core::ScorePolicy,
        workers: usize,
    ) -> Result<CpuWinner, KernelError> {
        if workers == 0 {
            return Err(KernelError::InvalidMesh("workers must be positive".into()));
        }
        if !policy.is_valid() {
            return Err(KernelError::InvalidMesh("invalid score policy".into()));
        }
        if candidates.is_empty()
            || candidates.len() > 128
            || candidates.iter().any(|rs| rs.len() > 4)
        {
            return Err(KernelError::InvalidMesh(
                "winner program bounds exceeded".into(),
            ));
        }
        if target.iter().any(|x| !x.is_finite()) {
            return Err(KernelError::InvalidMesh("nonfinite score target".into()));
        }
        let selection_start = std::time::Instant::now();
        let target_start = std::time::Instant::now();
        let target_weights = match policy {
            mesh_core::ScorePolicy::LatestVertexDistance => Vec::new(),
            mesh_core::ScorePolicy::BrushField {
                inverse_radius_squared: r,
            } => self
                .centroids
                .iter()
                .map(|&c| mesh_core::scoring::brush_weight(c, target, r))
                .collect(),
        };
        let target_field_ms = target_start.elapsed().as_secs_f64() * 1000.;
        let actual_workers = workers.min(candidates.len());
        let parallel_start = std::time::Instant::now();
        let runs = if actual_workers == 1 {
            vec![self.score_candidates(candidates, 0, target, policy, &target_weights)]
        } else {
            std::thread::scope(|scope| {
                let mut handles = Vec::with_capacity(actual_workers);
                for worker in 0..actual_workers {
                    let begin = candidates.len() * worker / actual_workers;
                    let end = candidates.len() * (worker + 1) / actual_workers;
                    let weights = &target_weights;
                    handles.push(scope.spawn(move || {
                        self.score_candidates(
                            &candidates[begin..end],
                            begin,
                            target,
                            policy,
                            weights,
                        )
                    }));
                }
                handles
                    .into_iter()
                    .map(|h| {
                        h.join().map_err(|_| {
                            KernelError::InvalidMesh("CPU scoring worker panicked".into())
                        })
                    })
                    .collect::<Result<Vec<_>, _>>()
            })?
        };
        let mut best: Option<(usize, f32, Overlay)> = None;
        let mut branch_build_ms = 0.;
        let mut surface_scoring_ms = 0.;
        for (candidate, build, scoring) in runs {
            branch_build_ms += build;
            surface_scoring_ms += scoring;
            if let Some((i, s, o)) = candidate
                && best
                    .as_ref()
                    .is_none_or(|(bi, bs, _)| s < *bs || (s == *bs && i < *bi))
            {
                best = Some((i, s, o));
            }
        }
        let parallel_candidates_wall_ms = parallel_start.elapsed().as_secs_f64() * 1000.;
        let mut result = CpuWinner {
            selected_index: None,
            selected_score: None,
            outcome: CpuWinnerOutcome::None,
            counters: CpuWinnerCounters {
                candidate_count: candidates.len(),
                actual_workers,
                parallel_candidates_wall_ms,
                target_field_ms,
                branch_build_ms,
                surface_scoring_ms,
                candidate_score_selection_ms: selection_start.elapsed().as_secs_f64() * 1000.0,
                ..Default::default()
            },
        };
        if let Some((i, s, o)) = best {
            let winner_start = std::time::Instant::now();
            result.selected_index = Some(i);
            result.selected_score = Some(s);
            let mesh = self.materialize(o);
            result.counters.winner_materialize_ms = winner_start.elapsed().as_secs_f64() * 1000.0;
            let validation_start = std::time::Instant::now();
            result.counters.full_mesh_materializations = 1;
            result.counters.full_validations = 1;
            let validation_result = if validation == mesh_core::ValidationMode::ChangedRegion {
                let (checked, stats) = self.validation.validate(&mesh);
                result.counters.region_validation_calls = usize::from(!stats.used_fallback);
                result.counters.full_validation_calls = usize::from(stats.used_fallback);
                result.counters.validation_discovery_ms = stats.scan_ms;
                result.counters.validation_local_ms = stats.local_ms;
                result.counters.validation_fallback_ms = stats.fallback_ms;
                result.counters.changed_faces = stats.changed_faces;
                result.counters.affected_vertices = stats.affected_vertices;
                checked
            } else {
                result.counters.full_validation_calls = 1;
                mesh_core::validate_mesh_with(&mesh, validation)
            };
            result.outcome = match validation_result {
                Ok(()) => CpuWinnerOutcome::Accepted(mesh),
                Err(e) => CpuWinnerOutcome::RejectedWinner(e.to_string()),
            };
            result.counters.winner_validation_ms =
                validation_start.elapsed().as_secs_f64() * 1000.0;
            result.counters.winner_materialize_validate_ms =
                winner_start.elapsed().as_secs_f64() * 1000.0;
        }
        Ok(result)
    }
    fn score_candidates(
        &self,
        candidates: &[Vec<SplitRequest>],
        offset: usize,
        target: [f32; 3],
        policy: mesh_core::ScorePolicy,
        target_weights: &[f32],
    ) -> CandidateRun {
        let mut branch_build_ms = 0.;
        let mut surface_scoring_ms = 0.;
        let mut best: Option<(usize, f32, Overlay)> = None;
        for (relative, rs) in candidates.iter().enumerate() {
            let i = offset + relative;
            let build_start = std::time::Instant::now();
            let branch = self.branch(rs);
            branch_build_ms += build_start.elapsed().as_secs_f64() * 1000.;
            let Ok(o) = branch else { continue };
            let Some(&anchor) = o.positions.last() else {
                continue;
            };
            let scoring_start = std::time::Instant::now();
            let score = match policy {
                mesh_core::ScorePolicy::LatestVertexDistance => {
                    Some(mesh_core::scoring::score_squared_distance(anchor, target))
                }
                mesh_core::ScorePolicy::BrushField {
                    inverse_radius_squared: r,
                } => self.surface_score(&o, anchor, target, r, target_weights),
            };
            surface_scoring_ms += scoring_start.elapsed().as_secs_f64() * 1000.;
            let Some(score) = score else { continue };
            if score.is_finite() && best.as_ref().is_none_or(|(_, s, _)| score < *s) {
                best = Some((i, score, o));
            }
        }
        (best, branch_build_ms, surface_scoring_ms)
    }
    fn surface_score(
        &self,
        o: &Overlay,
        anchor: [f32; 3],
        target: [f32; 3],
        r: f32,
        target_weights: &[f32],
    ) -> Option<f32> {
        use mesh_core::scoring::{brush_weight, reduce_score_terms, score_centroid};
        // Sparse sorted overrides permit a single forward pass over cached base
        // centroids, with no per-face overlay search and no dense candidate clone.
        let mut changed = o
            .changed
            .iter()
            .map(|(i, f)| (*i, score_centroid(f.tri.map(|v| self.position(o, v)))))
            .collect::<Vec<_>>();
        changed.sort_unstable_by_key(|(i, _)| *i);
        let mut next = 0;
        let terms = self.centroids.iter().enumerate().map(|(i, &base)| {
            let (c, wt) = if next < changed.len() && changed[next].0 == i {
                let c = changed[next].1;
                next += 1;
                (c, brush_weight(c, target, r))
            } else {
                (base, target_weights[i])
            };
            if c.iter().any(|v| !v.is_finite()) {
                return f32::NAN;
            }
            let d = brush_weight(c, anchor, r) - wt;
            d * d
        });
        let appended = o.appended.iter().map(|f| {
            let c = score_centroid(f.tri.map(|v| self.position(o, v)));
            if c.iter().any(|v| !v.is_finite()) {
                return f32::NAN;
            }
            let d = brush_weight(c, anchor, r) - brush_weight(c, target, r);
            d * d
        });
        reduce_score_terms(terms.chain(appended))
    }
    pub fn two_splits(&self, first: SplitRequest, second_t: f32) -> Result<Mesh, KernelError> {
        let o = self.branch(&[
            first,
            SplitRequest {
                edge: [first.edge[0], self.base.positions.len() as u32],
                t: second_t,
            },
        ])?;
        let mesh = self.materialize(o);
        validate_mesh(&mesh)?;
        Ok(mesh)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn intermediate_overlay_matches_reference() {
        for m in [crate::seam_fixture(), crate::grid(5, 5)] {
            let original = m.clone();
            let prepared = PreparedCpu::new(&m).unwrap();
            for edge in [[0, 1], [0, m.triangles[0][2]], [m.triangles[0][2], 0]] {
                let mut reference = m.clone();
                let mut requests = Vec::new();
                for t in [0.31, 0.63, 0.27, 0.46] {
                    let e = if requests.is_empty() {
                        edge
                    } else {
                        [edge[0], (reference.positions.len() - 1) as u32]
                    };
                    let r = SplitRequest { edge: e, t };
                    requests.push(r);
                    reference = crate::split_edges(&reference, &[r]).unwrap();
                    let actual = prepared.materialize(prepared.branch(&requests).unwrap());
                    assert_eq!(actual, reference);
                    assert_eq!(
                        actual
                            .positions
                            .iter()
                            .flatten()
                            .map(|v| v.to_bits())
                            .collect::<Vec<_>>(),
                        reference
                            .positions
                            .iter()
                            .flatten()
                            .map(|v| v.to_bits())
                            .collect::<Vec<_>>()
                    );
                    assert_eq!(
                        actual
                            .corner_uvs
                            .iter()
                            .flatten()
                            .flatten()
                            .map(|v| v.to_bits())
                            .collect::<Vec<_>>(),
                        reference
                            .corner_uvs
                            .iter()
                            .flatten()
                            .flatten()
                            .map(|v| v.to_bits())
                            .collect::<Vec<_>>()
                    );
                }
            }
            assert_eq!(m, original);
        }
    }
    #[test]
    fn selection_and_counters() {
        let m = crate::grid(1, 1);
        let p = PreparedCpu::new(&m).unwrap();
        let r = SplitRequest {
            edge: [0, 1],
            t: 0.5,
        };
        let result = p.winner(&[vec![], vec![r], vec![r]], [0.; 3]).unwrap();
        assert_eq!(result.selected_index, Some(1));
        assert!(matches!(result.outcome, CpuWinnerOutcome::Accepted(_)));
        assert_eq!(result.counters.full_validations, 1);
        assert_eq!(result.counters.full_mesh_materializations, 1);
        let none = p
            .winner(&[vec![], vec![SplitRequest { t: f32::NAN, ..r }]], [0.; 3])
            .unwrap();
        assert!(matches!(none.outcome, CpuWinnerOutcome::None));
        assert_eq!(none.counters.full_validations, 0);
        assert!(p.winner(&[], [0.; 3]).is_err());
        assert!(p.winner(&vec![vec![]; 129], [0.; 3]).is_err());
        assert!(p.winner(&[vec![r; 5]], [0.; 3]).is_err());
        let none = p.winner(&[vec![r]], [f32::MAX; 3]).unwrap();
        assert_eq!(none.selected_index, None);
    }
    #[test]
    fn both_full_validators_publish_the_same_winner() {
        let m = crate::seam_fixture();
        let prepared = PreparedCpu::new(&m).unwrap();
        let requests = vec![vec![
            SplitRequest {
                edge: [3, 0],
                t: 0.31,
            },
            SplitRequest {
                edge: [3, 4],
                t: 0.63,
            },
        ]];
        let reference = prepared
            .winner_with_validation(&requests, [0.; 3], mesh_core::ValidationMode::Reference)
            .unwrap();
        let optimized = prepared
            .winner_with_validation(&requests, [0.; 3], mesh_core::ValidationMode::Optimized)
            .unwrap();
        assert_eq!(reference.selected_index, optimized.selected_index);
        assert_eq!(reference.selected_score, optimized.selected_score);
        match (reference.outcome, optimized.outcome) {
            (CpuWinnerOutcome::Accepted(a), CpuWinnerOutcome::Accepted(b)) => assert_eq!(a, b),
            outcomes => panic!("unexpected outcomes {outcomes:?}"),
        }
    }
    #[test]
    fn surface_scores_match_independent_materialized_oracle_and_ties() {
        use mesh_core::{ScorePolicy, ValidationMode, materialized_score};
        for source in [
            crate::seam_fixture(),
            crate::grid(5, 5),
            crate::grid(8, 8),
            crate::grid(11, 11),
        ] {
            let prepared = PreparedCpu::new(&source).unwrap();
            let target = [-0.75, 1.25, 0.5];
            let radius = 0.37;
            let policy = ScorePolicy::BrushField {
                inverse_radius_squared: radius,
            };
            let weights = prepared
                .centroids
                .iter()
                .map(|&c| mesh_core::scoring::brush_weight(c, target, radius))
                .collect::<Vec<_>>();
            let mut requests = vec![];
            let mut materialized = source.clone();
            for step in 0..4 {
                let r = SplitRequest {
                    edge: if step == 0 {
                        [0, 1]
                    } else {
                        [0, (source.positions.len() + step - 1) as u32]
                    },
                    t: 0.31,
                };
                requests.push(r);
                materialized = crate::split_edges(&materialized, &[r]).unwrap();
                let overlay = prepared.branch(&requests).unwrap();
                let score = prepared.surface_score(
                    &overlay,
                    *overlay.positions.last().unwrap(),
                    target,
                    radius,
                    &weights,
                );
                assert_eq!(score, materialized_score(&materialized, target, policy));
                assert!(score.unwrap() > 0.);
                let actual = prepared
                    .winner_with_policy(
                        &[vec![], requests.clone(), requests.clone()],
                        target,
                        ValidationMode::ChangedRegion,
                        policy,
                    )
                    .unwrap();
                assert_eq!(actual.selected_index, Some(1));
                assert_eq!(actual.selected_score, score);
                assert_eq!(actual.counters.full_mesh_materializations, 1);
                assert_eq!(actual.counters.region_validation_calls, 1);
                let CpuWinnerOutcome::Accepted(mesh) = actual.outcome else {
                    panic!("winnerrejected")
                };
                assert_eq!(mesh, materialized);
            }
        }
    }
    #[test]
    fn parallel_selection_matches_serial_for_ties_and_none() {
        use mesh_core::{ScorePolicy, ValidationMode};
        let source = crate::grid(5, 5);
        let prepared = PreparedCpu::new(&source).unwrap();
        let r = SplitRequest {
            edge: [0, 1],
            t: 0.5,
        };
        let mut rs = vec![vec![r]; 128];
        rs[0] = vec![];
        rs[1] = vec![SplitRequest { t: f32::NAN, ..r }];
        for policy in [
            ScorePolicy::LatestVertexDistance,
            ScorePolicy::BrushField {
                inverse_radius_squared: 0.25,
            },
        ] {
            let serial = prepared
                .winner_with_policy(&rs, [1.2, 0.7, 0.], ValidationMode::ChangedRegion, policy)
                .unwrap();
            assert_eq!(serial.selected_index, Some(2));
            for workers in [1, 2, 18] {
                let parallel = prepared
                    .winner_with_policy_parallel(
                        &rs,
                        [1.2, 0.7, 0.],
                        ValidationMode::ChangedRegion,
                        policy,
                        workers,
                    )
                    .unwrap();
                assert_eq!(parallel.selected_index, serial.selected_index);
                assert_eq!(parallel.selected_score, serial.selected_score);
                assert_eq!(parallel.counters.actual_workers, workers);
                match (&parallel.outcome, &serial.outcome) {
                    (CpuWinnerOutcome::Accepted(a), CpuWinnerOutcome::Accepted(b)) => {
                        assert_eq!(a, b)
                    }
                    other => panic!("{other:?}"),
                }
                let none = prepared
                    .winner_with_policy_parallel(
                        &rs[..2],
                        [0.; 3],
                        ValidationMode::ChangedRegion,
                        policy,
                        workers,
                    )
                    .unwrap();
                assert_eq!(none.selected_index, None);
                assert_eq!(none.counters.actual_workers, workers.min(2));
                assert_eq!(none.counters.full_mesh_materializations, 0);
            }
        }
        assert!(
            prepared
                .winner_with_policy_parallel(
                    &rs,
                    [0.; 3],
                    ValidationMode::ChangedRegion,
                    ScorePolicy::LatestVertexDistance,
                    0
                )
                .is_err()
        );
    }
    #[test]
    fn surface_numeric_domain_and_nonfinite_centroid_are_explicit() {
        use mesh_core::{ScorePolicy, ValidationMode};
        let source = Mesh {
            positions: vec![[f32::MAX, 0., 0.], [f32::MAX, 1., 0.], [0., 0., 0.]],
            triangles: vec![[0, 1, 2]],
            corner_uvs: vec![[[0.; 2]; 3]],
        };
        let prepared = PreparedCpu::new(&source).unwrap();
        let rs = vec![vec![SplitRequest {
            edge: [0, 1],
            t: 0.5,
        }]];
        let policy = ScorePolicy::BrushField {
            inverse_radius_squared: 1.,
        };
        let outcome = prepared
            .winner_with_policy(&rs, [0.; 3], ValidationMode::ChangedRegion, policy)
            .unwrap();
        assert_eq!(outcome.selected_index, None);
        assert_eq!(outcome.counters.full_mesh_materializations, 0);
        let latest = prepared
            .winner_with_policy(
                &rs,
                [f32::MAX, 0.5, 0.],
                ValidationMode::ChangedRegion,
                ScorePolicy::LatestVertexDistance,
            )
            .unwrap();
        assert_eq!(latest.selected_index, Some(0));
        assert!(matches!(latest.outcome, CpuWinnerOutcome::Accepted(_)));
        let mut source = crate::grid(1, 1);
        for p in &mut source.positions {
            p[0] *= 4.;
            p[1] *= 0.1;
        }
        let prepared = PreparedCpu::new(&source).unwrap();
        let policy = ScorePolicy::BrushField {
            inverse_radius_squared: f32::MAX / 4.,
        };
        let rs = vec![
            vec![SplitRequest {
                edge: [0, 1],
                t: 0.99,
            }],
            vec![SplitRequest {
                edge: [0, 1],
                t: 0.5,
            }],
        ];
        let outcome = prepared
            .winner_with_policy(&rs, [2., 0., 0.], ValidationMode::ChangedRegion, policy)
            .unwrap();
        assert_eq!(outcome.selected_index, Some(1));
        let none = prepared
            .winner_with_policy(
                &rs[..1],
                [2., 0., 0.],
                ValidationMode::ChangedRegion,
                policy,
            )
            .unwrap();
        assert_eq!(none.selected_index, None);
        for inverse_radius_squared in [0., -1., f32::NAN, f32::INFINITY] {
            assert!(
                prepared
                    .winner_with_policy(
                        &rs,
                        [0.; 3],
                        ValidationMode::ChangedRegion,
                        ScorePolicy::BrushField {
                            inverse_radius_squared
                        }
                    )
                    .is_err()
            );
        }
    }
    #[test]
    fn changed_region_winner_has_truthful_validation_counters() {
        let m = crate::seam_fixture();
        let p = PreparedCpu::new(&m).unwrap();
        let rs = vec![vec![SplitRequest {
            edge: [0, 3],
            t: 0.5,
        }]];
        let actual = p
            .winner_with_validation(&rs, [0.; 3], mesh_core::ValidationMode::ChangedRegion)
            .unwrap();
        let expected = p.winner(&rs, [0.; 3]).unwrap();
        assert_eq!(actual.selected_index, expected.selected_index);
        assert_eq!(actual.selected_score, expected.selected_score);
        assert_eq!(actual.counters.region_validation_calls, 1);
        assert_eq!(actual.counters.full_validation_calls, 0);
        assert_eq!(actual.counters.full_validations, 1);
        match (actual.outcome, expected.outcome) {
            (CpuWinnerOutcome::Accepted(a), CpuWinnerOutcome::Accepted(b)) => assert_eq!(a, b),
            other => panic!("unexpected outcomes {other:?}"),
        }
    }
    #[test]
    fn rejected_selected_winner_has_no_fallback() {
        let mut m = crate::grid(1, 1);
        m.positions[0] = [1.0, 0.0, 0.0];
        m.positions[1] = [f32::from_bits(1.0f32.to_bits() + 1), 0.0, 0.0];
        let p = PreparedCpu::new(&m).unwrap();
        let result = p
            .winner(
                &[
                    vec![SplitRequest {
                        edge: [0, 1],
                        t: 0.5,
                    }],
                    vec![SplitRequest {
                        edge: [0, 3],
                        t: 0.5,
                    }],
                ],
                [1.0, 0.0, 0.0],
            )
            .unwrap();
        // An extreme t can round a child to coincident points; scoring still selects it.
        assert_eq!(result.selected_index, Some(0));
        assert!(matches!(
            result.outcome,
            CpuWinnerOutcome::RejectedWinner(_)
        ));
        assert_eq!(result.counters.full_validations, 1);
    }
}
