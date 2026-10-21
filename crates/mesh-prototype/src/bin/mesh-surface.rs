#![recursion_limit = "256"]
//! Whole-surface brush scoring experiment; see docs/surface-scoring-benchmark.md.
use mesh_core::{Mesh, ScorePolicy, SplitRequest, ValidationMode};
use mesh_gpu::{
    GpuContext,
    branches::{
        BranchEngine, BranchLookup, BranchMode, BranchSchedule, WinnerRunOptions, WinnerTiming,
    },
};
use mesh_prototype::Distribution;
use mesh_reference::prepared::PreparedCpu;
use serde_json::json;
use std::time::Instant;
const CONDITIONS: [&str; 5] = [
    "cpu_overlay_sequential",
    "gpu_shared_indexed_fresh",
    "cpu_overlay_parallel",
    "gpu_shared_indexed_reuse_fixed",
    "gpu_shared_indexed_reuse_active",
];
fn is_gpu(condition: usize) -> bool {
    condition == 1 || condition >= 3
}
fn lookup_name(condition: usize) -> &'static str {
    if !is_gpu(condition) {
        "cpu_cached_incidence"
    } else {
        "indexed_incidence"
    }
}
#[derive(Debug)]
struct Options {
    grids: Vec<u32>,
    branches: Vec<usize>,
    trials: usize,
    warmup: usize,
    patch_size: usize,
    seed: u64,
    output: Option<String>,
    timing: WinnerTiming,
    validator_request: String,
    validators: Vec<ValidationMode>,
    scores: Vec<&'static str>,
    cpu_workers: usize,
    target_mode: String,
    conditions: Vec<usize>,
    gpu_execution: String,
    gpu_schedule: String,
    device_profile: bool,
}
impl Options {
    fn parse(args: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut o = Self {
            grids: vec![16, 64, 128, 256],
            branches: vec![1, 8, 32, 128],
            trials: 5,
            warmup: 1,
            patch_size: 64,
            seed: 17,
            output: None,
            timing: WinnerTiming::Normal,
            validator_request: "changed-region".into(),
            validators: vec![ValidationMode::ChangedRegion],
            conditions: vec![0, 2, 1, 3],
            gpu_execution: "both".into(),
            gpu_schedule: "both".into(),
            device_profile: false,
            cpu_workers: std::thread::available_parallelism()
                .map(usize::from)
                .unwrap_or(1),
            scores: vec!["brush"],
            target_mode: "offset".into(),
        };
        let mut a = args.into_iter();
        while let Some(k) = a.next() {
            let v = a.next().ok_or("missing option value")?;
            match k.as_str() {
                "--grids" => {
                    o.grids = v
                        .split(',')
                        .map(|s| s.parse().map_err(|_| "invalid grids"))
                        .collect::<Result<_, _>>()?
                }
                "--branches" => {
                    o.branches = v
                        .split(',')
                        .map(|s| s.parse().map_err(|_| "invalid branches"))
                        .collect::<Result<_, _>>()?
                }
                "--trials" => o.trials = v.parse().map_err(|_| "invalid trials")?,
                "--warmup" => o.warmup = v.parse().map_err(|_| "invalid warmup")?,
                "--patch-size" => o.patch_size = v.parse().map_err(|_| "invalid patch size")?,
                "--seed" => o.seed = v.parse().map_err(|_| "invalid seed")?,
                "--output" => o.output = Some(v),
                "--gpu-schedule" => {
                    if !["fixed", "active", "both"].contains(&v.as_str()) {
                        return Err("gpu-schedule must be fixed,active,both".into());
                    }
                    o.gpu_schedule = v;
                }
                "--gpu-execution" => {
                    if !["fresh", "reuse", "both"].contains(&v.as_str()) {
                        return Err("gpu-execution must be fresh,reuse,both".into());
                    }
                    o.conditions = match v.as_str() {
                        "fresh" => vec![0, 2, 1],
                        "reuse" => vec![0, 2, 3],
                        _ => vec![0, 2, 1, 3],
                    };
                    o.gpu_execution = v;
                }
                "--device-profile" => {
                    o.device_profile = match v.as_str() {
                        "off" => false,
                        "on" => true,
                        _ => return Err("device-profile must be off or on".into()),
                    }
                }
                "--target" => {
                    if !["centered", "offset"].contains(&v.as_str()) {
                        return Err("target must be centered or offset".into());
                    }
                    o.target_mode = v;
                }
                "--cpu-workers" => {
                    o.cpu_workers = v.parse().map_err(|_| "invalid cpu-workers")?;
                    if o.cpu_workers == 0 || o.cpu_workers > 1024 {
                        return Err("cpu-workers must be 1..1024".into());
                    }
                }
                "--score" => {
                    o.scores = match v.as_str() {
                        "latest" => vec!["latest"],
                        "brush" => vec!["brush"],
                        "both" => vec!["latest", "brush"],
                        _ => return Err("score must be latest, brush or both".into()),
                    }
                }
                "--validator" => {
                    o.validators = match v.as_str() {
                        "optimized" => vec![ValidationMode::Optimized],
                        "changed-region" => vec![ValidationMode::ChangedRegion],
                        _ => return Err("validator must be optimized or changed-region".into()),
                    };
                    o.validator_request = v;
                }
                "--timing" => {
                    o.timing = match v.as_str() {
                        "normal" => WinnerTiming::Normal,
                        "separated" => WinnerTiming::Separated,
                        _ => return Err("timing must be normal or separated".into()),
                    }
                }
                _ => return Err(format!("unknown option {k}")),
            }
        }
        o.conditions = vec![0, 2];
        if o.gpu_execution != "reuse" {
            o.conditions.push(1);
        }
        if o.gpu_execution != "fresh" {
            if o.gpu_schedule != "active" {
                o.conditions.push(3);
            }
            if o.gpu_schedule != "fixed" {
                o.conditions.push(4);
            }
        }
        if o.grids.is_empty()
            || o.grids.iter().any(|n| ![16, 64, 128, 256].contains(n))
            || o.branches.is_empty()
            || o.branches.iter().any(|n| ![1, 8, 32, 128].contains(n))
            || ![32, 64, 128].contains(&o.patch_size)
            || o.trials == 0
            || o.trials > 100
            || o.warmup > 10
        {
            return Err("bounded options required: grids 16/64/128/256, branches 1/8/32/128, patch-size 32/64/128, trials 1..100, warmup 0..10".into());
        }
        Ok(o)
    }
}
fn stages_valid(stages: &[f64]) -> bool {
    stages.iter().all(|v| v.is_finite() && *v >= 0.)
}
fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.
}
fn shuffle<T>(v: &mut [T], state: &mut u64) {
    for i in (1..v.len()).rev() {
        *state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        v.swap(i, *state as usize % (i + 1));
    }
}
fn hash(b: &[u8]) -> String {
    format!(
        "fnv1a64:{:016x}",
        b.iter()
            .fold(0xcbf29ce484222325u64, |h, b| (h ^ u64::from(*b))
                .wrapping_mul(0x100000001b3))
    )
}
fn requests(base: &Mesh, n: usize, seed: u64) -> Vec<Vec<SplitRequest>> {
    (0..n)
        .map(|b| {
            let face = ((seed % base.triangles.len() as u64 + b as u64 * 7919)
                % base.triangles.len() as u64) as usize;
            let tri = base.triangles[face];
            let edge = [tri[0], tri[1]];
            vec![
                SplitRequest {
                    edge,
                    t: (b + 1) as f32 / 256.,
                },
                SplitRequest {
                    edge: [edge[0], base.positions.len() as u32],
                    t: 0.5,
                },
            ]
        })
        .collect()
}
fn oracle(base: &Mesh, rs: &[SplitRequest]) -> Result<Mesh, String> {
    let mut m = base.clone();
    for &r in rs {
        m = mesh_reference::split_edges(&m, &[r]).map_err(|e| e.to_string())?;
    }
    Ok(m)
}
fn score(p: [f32; 3], target: [f32; 3]) -> f32 {
    let x = p[0] - target[0];
    let y = p[1] - target[1];
    let z = p[2] - target[2];
    (x * x + y * y) + z * z
}
// Materialized, face-oriented oracle deliberately avoids production scoring helpers.
fn full_score(mesh: &Mesh, target: [f32; 3], radius: f32) -> f32 {
    let anchor = *mesh.positions.last().unwrap();
    let mut total = 0f32;
    for faces in mesh.triangles.chunks(64) {
        let mut leaves = [0f32; 64];
        for (i, t) in faces.iter().enumerate() {
            let p = t.map(|v| mesh.positions[v as usize]);
            let c: [f32; 3] =
                std::array::from_fn(|k| ((p[0][k] + p[1][k]) + p[2][k]) * (1f32 / 3f32));
            let field = |a| 1f32 / (1f32 + radius * score(c, a));
            let d = field(anchor) - field(target);
            leaves[i] = d * d;
        }
        for stride in [32, 16, 8, 4, 2, 1] {
            for k in 0..stride {
                leaves[k] += leaves[k + stride];
            }
        }
        total += leaves[0];
    }
    total / mesh.triangles.len() as f32
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let o = Options::parse(std::env::args().skip(1))?;
    let t = Instant::now();
    let ctx = GpuContext::new_with_profiling(o.device_profile)?;
    let context_ms = ms(t);
    let mut rows = vec![];
    let mut setups = vec![];
    let mut workspace_setups = vec![];
    let mut state = o.seed;
    for &grid in &o.grids {
        eprintln!("surface grid {grid}");
        let base = mesh_reference::grid(grid, grid);
        let t = Instant::now();
        let cpu = PreparedCpu::new(&base)?;
        let cpu_setup = ms(t);
        let t = Instant::now();
        let gpu = BranchEngine::new(&ctx, &base, o.patch_size);
        let gpu_setup = ms(t);
        setups.push(json!({"grid":grid,"cpu_prepare_ms":cpu_setup,"cpu_centroid_cache_bytes":cpu.scoring_cache_bytes(),"cpu_validation_cache_estimated_bytes":cpu.validation_cache_estimated_bytes(),"gpu_validation_cache_estimated_bytes":gpu.as_ref().ok().map(|g|g.validation_cache_estimated_bytes()),"validation_cache_memory_policy":"host logical payload only; excludes hash buckets, spare capacity, headers, allocator and peak","gpu_prepare_ms":gpu_setup,"gpu_centroid_bytes":gpu.as_ref().ok().map(|g|g.centroid_bytes()),"gpu_index_bytes":gpu.as_ref().ok().map(|g|g.index_bytes()),"gpu_base_bytes":gpu.as_ref().ok().map(|g|g.base_bytes()),"gpu_setup_policy":"one shared engine including index construction/upload; both lookup controls retain index"}));
        for &branches in &o.branches {
            // Independent original reference creates/scorers all candidates outside timed conditions.
            let t = Instant::now();
            let rs = requests(&base, branches, o.seed);
            let middle = oracle(&base, &rs[branches / 2])?;
            let mut target = *middle.positions.last().unwrap();
            if o.target_mode == "offset" {
                target[0] += grid as f32 / 32.;
                target[1] -= 3. * grid as f32 / 64.;
                target[2] += grid as f32 / 64.;
            }
            drop(middle);
            let mut best: [Option<(usize, f32, Mesh)>; 2] = [None, None];
            let mut ranked: [Vec<f32>; 2] = [vec![], vec![]];
            let mut oracle_scores = Vec::new();
            for (index, r) in rs.iter().enumerate() {
                let candidate = oracle(&base, r)?;
                let values = [
                    score(*candidate.positions.last().unwrap(), target),
                    full_score(&candidate, target, 16f32 / (grid * grid) as f32),
                ];
                if values.iter().any(|s| !s.is_finite()) {
                    return Err("nonfinite independent oracle objective".into());
                }
                oracle_scores.push(json!({"index":index,"latest":values[0],"brush":values[1]}));
                for policy in 0..2 {
                    ranked[policy].push(values[policy]);
                    if best[policy]
                        .as_ref()
                        .is_none_or(|(_, s, _)| values[policy] < *s)
                    {
                        best[policy] = Some((index, values[policy], candidate.clone()));
                    }
                }
            }
            for scores in &mut ranked {
                scores.sort_by(f32::total_cmp);
            }
            let oracle_ms = ms(t);
            let mut workspaces = Vec::new();
            if o.conditions.iter().any(|c| *c >= 3) {
                for &name in &o.scores {
                    let policy = if name == "brush" {
                        ScorePolicy::BrushField {
                            inverse_radius_squared: 16f32 / (grid * grid) as f32,
                        }
                    } else {
                        ScorePolicy::LatestVertexDistance
                    };
                    let start = Instant::now();
                    let workspace = gpu.as_ref().map_err(|e| e.to_string()).and_then(|g| {
                        g.create_winner_workspace(&ctx, BranchMode::SharedPatches, branches, policy)
                            .map_err(|e| e.to_string())
                    });
                    workspace_setups.push(json!({"grid":grid,"branches":branches,"score_policy":name,"setup_wall_ms":ms(start),"allocated_bytes":workspace.as_ref().ok().map(|w|w.allocated_bytes()),"engine_workspace_setup_ms":workspace.as_ref().ok().map(|w|w.setup_ms()),"failure":workspace.as_ref().err()}));
                    workspaces.push((name, workspace));
                }
            }

            let retained_workspace_bytes: u64 = workspaces
                .iter()
                .filter_map(|(_, w)| w.as_ref().ok().map(|w| w.allocated_bytes()))
                .sum();
            for trial in 0..o.warmup + o.trials {
                let mut order: Vec<_> = o
                    .conditions
                    .iter()
                    .copied()
                    .flat_map(|condition| {
                        o.scores
                            .iter()
                            .map(move |&score_name| (condition, score_name))
                    })
                    .collect();
                shuffle(&mut order, &mut state);
                for (order_index, (condition, score_name)) in order.into_iter().enumerate() {
                    let policy_index = usize::from(score_name == "brush");
                    let (selected, selected_score, expected) =
                        best[policy_index].as_ref().ok_or("no oracle winner")?;
                    let (selected, selected_score) = (*selected, *selected_score);
                    let runner_up_score = ranked[policy_index].get(1).copied();
                    let winner_margin = runner_up_score.map(|r| r - selected_score);
                    let score_tolerance = 1e-7f32 + 1e-5f32 * selected_score.abs();
                    let validator = o.validators[0];
                    let policy = if score_name == "brush" {
                        ScorePolicy::BrushField {
                            inverse_radius_squared: 16.0 / (grid * grid) as f32,
                        }
                    } else {
                        ScorePolicy::LatestVertexDistance
                    };
                    let t = Instant::now();
                    let rs = requests(&base, branches, o.seed);
                    let construction_ms = ms(t);
                    let mut cpu_counters = None;
                    let mut gpu_stats = None;
                    let mut observed = None;
                    let mut observed_score = None;
                    let mut materialized = None;
                    let mut status = "error";
                    let mut failure = None;
                    let operation = Instant::now();
                    if !is_gpu(condition) {
                        let result = if condition == 0 {
                            cpu.winner_with_policy(&rs, target, validator, policy)
                        } else {
                            cpu.winner_with_policy_parallel(
                                &rs,
                                target,
                                validator,
                                policy,
                                o.cpu_workers,
                            )
                        };
                        match result {
                            Ok(w) => {
                                observed = w.selected_index;
                                observed_score = w.selected_score;
                                cpu_counters = Some(w.counters);
                                match w.outcome {
                                    mesh_reference::prepared::CpuWinnerOutcome::None => {
                                        status = "none"
                                    }
                                    mesh_reference::prepared::CpuWinnerOutcome::Accepted(m) => {
                                        status = "accepted";
                                        materialized = Some(m)
                                    }
                                    mesh_reference::prepared::CpuWinnerOutcome::RejectedWinner(
                                        e,
                                    ) => {
                                        status = "rejected";
                                        failure = Some(e)
                                    }
                                }
                            }
                            Err(e) => failure = Some(e.to_string()),
                        }
                    } else {
                        match gpu.as_ref().map_err(|e| e.to_string()).and_then(|g| {
                            if condition >= 3 {
                                let workspace = &mut workspaces
                                    .iter_mut()
                                    .find(|(name, _)| *name == score_name)
                                    .ok_or("missing score workspace")?
                                    .1;
                                let workspace = workspace.as_mut().map_err(|e| e.clone())?;
                                g.evaluate_winner_reusing(
                                    &ctx,
                                    workspace,
                                    &rs,
                                    WinnerRunOptions {
                                        schedule: if condition == 4 {
                                            BranchSchedule::ActiveSteps
                                        } else {
                                            BranchSchedule::FixedFour
                                        },
                                        lookup: BranchLookup::IndexedIncidence,
                                        target,
                                        score_policy: policy,
                                        timing: o.timing,
                                        validation_mode: validator,
                                    },
                                )
                                .map_err(|e| e.to_string())
                            } else {
                                g.evaluate_winner_with_policy(
                                    &ctx,
                                    BranchMode::SharedPatches,
                                    BranchLookup::IndexedIncidence,
                                    &rs,
                                    target,
                                    policy,
                                )
                                .and_then(|b| {
                                    b.download_winner_with_options(&ctx, o.timing, validator)
                                })
                                .map_err(|e| e.to_string())
                            }
                        }) {
                            Ok(w) => {
                                observed = w.branch_index();
                                observed_score = w.score();
                                gpu_stats = Some(w.stats().clone());
                                match w {
                                    mesh_gpu::branches::WinnerOutcome::NoWinner { .. } => {
                                        status = "none"
                                    }
                                    mesh_gpu::branches::WinnerOutcome::Accepted {
                                        mesh, ..
                                    } => {
                                        status = "accepted";
                                        materialized = Some(mesh)
                                    }
                                    mesh_gpu::branches::WinnerOutcome::Rejected {
                                        reason, ..
                                    } => {
                                        status = "rejected";
                                        failure = Some(reason)
                                    }
                                }
                            }
                            Err(e) => failure = Some(e),
                        }
                    }
                    let execution_ms = ms(operation);
                    let details = if let Some(counters) = cpu_counters {
                        let w = counters;
                        if w.actual_workers
                            != if condition == 0 {
                                1
                            } else {
                                o.cpu_workers.min(branches)
                            }
                        {
                            failure = Some("CPU actual worker count mismatch".into());
                        }
                        let sum = w.winner_materialize_ms + w.winner_validation_ms;
                        if !stages_valid(&[
                            w.parallel_candidates_wall_ms,
                            w.target_field_ms,
                            w.branch_build_ms,
                            w.surface_scoring_ms,
                            w.candidate_score_selection_ms,
                            w.winner_materialize_ms,
                            w.winner_validation_ms,
                            w.winner_materialize_validate_ms,
                        ]) || sum > w.winner_materialize_validate_ms + 0.001
                        {
                            failure = Some("CPU disjoint timing accounting mismatch".into());
                        }
                        if w.full_validation_calls + w.region_validation_calls != w.full_validations
                            || !stages_valid(&[
                                w.validation_discovery_ms,
                                w.validation_local_ms,
                                w.validation_fallback_ms,
                            ])
                            || w.validation_discovery_ms
                                + w.validation_local_ms
                                + w.validation_fallback_ms
                                > w.winner_validation_ms + 0.001
                        {
                            failure =
                                Some("CPU validation category/timing accounting mismatch".into());
                        }
                        json!({"target_field_ms":w.target_field_ms,"branch_build_ms":w.branch_build_ms,"surface_scoring_ms":w.surface_scoring_ms,"candidate_score_selection_ms":w.candidate_score_selection_ms,"winner_materialize_validate_ms":w.winner_materialize_validate_ms,"winner_materialize_ms":w.winner_materialize_ms,"winner_validation_ms":w.winner_validation_ms,"logical_bytes":null,"candidate_private_bytes":null,"estimated_peak_buffer_bytes":null,"memory_policy":"CPU allocator and validator memory unmeasured","validation_calls":w.full_validations,"full_validation_calls":w.full_validation_calls,"region_validation_calls":w.region_validation_calls,"fallback_calls":if validator==ValidationMode::ChangedRegion{w.full_validation_calls}else{0},"validation_discovery_ms":w.validation_discovery_ms,"validation_local_ms":w.validation_local_ms,"validation_fallback_ms":w.validation_fallback_ms,"validation_changed_faces":w.changed_faces,"validation_affected_vertices":w.affected_vertices,"materializations":w.full_mesh_materializations,"candidate_count":w.candidate_count,"actual_worker_count":w.actual_workers,"parallel_candidates_wall_ms":w.parallel_candidates_wall_ms,"worker_policy":if condition==0{"sequential"}else{"scoped threads spawned/joined inside timed batch; branch timings are aggregate worker-ms"},"geometry_readback_bytes":0,"compact_readback_bytes":0})
                    } else if let Some(s) = gpu_stats {
                        let sum = s.materialize_submit_ms
                            + s.materialize_wait_ms
                            + s.geometry_readback_ms
                            + s.mesh_decode_ms
                            + s.validation_ms;
                        if !stages_valid(&[
                            s.host_wall_ms,
                            s.score_selection_ms,
                            s.materialize_ms,
                            s.materialize_submit_ms,
                            s.materialize_wait_ms,
                            s.geometry_readback_ms,
                            s.mesh_decode_ms,
                            s.validation_ms,
                        ]) || sum > s.materialize_ms + 0.001
                            || s.materialize_fenced != matches!(o.timing, WinnerTiming::Separated)
                        {
                            failure = Some("GPU disjoint timing/fence accounting mismatch".into());
                        }
                        if s.full_validation_calls + s.region_validation_calls != s.validation_calls
                            || !stages_valid(&[
                                s.validation_discovery_ms,
                                s.validation_local_ms,
                                s.validation_fallback_ms,
                            ])
                            || s.validation_discovery_ms
                                + s.validation_local_ms
                                + s.validation_fallback_ms
                                > s.validation_ms + 0.001
                        {
                            failure =
                                Some("GPU validation category/timing accounting mismatch".into());
                        }
                        if s.centroid_bytes != base.triangles.len() as u64 * 12
                            || s.scoring_work_bytes > s.work_bytes
                            || (score_name == "brush"
                                && (s.scoring_work_bytes == 0
                                    || s.scoring_face_capacity
                                        < branches as u64 * base.triangles.len() as u64
                                    || s.scoring_dispatch_lanes < s.scoring_face_capacity))
                        {
                            failure = Some("GPU surface workload/cache accounting mismatch".into());
                        }
                        if s.reused_workspace != (condition >= 3)
                            || (condition >= 3 && s.buffer_allocations != 0)
                            || (condition == 1 && s.buffer_allocations == 0)
                        {
                            failure = Some("GPU execution allocation accounting mismatch".into());
                        }
                        let expected_rounds = if condition == 4 {
                            rs.iter().map(Vec::len).max().unwrap_or(0) as u32
                        } else {
                            4
                        };
                        let expected_schedule = if condition == 4 {
                            BranchSchedule::ActiveSteps
                        } else {
                            BranchSchedule::FixedFour
                        };
                        let expected_passes =
                            expected_rounds * 3 + if score_name == "brush" { 6 } else { 3 };
                        if s.schedule != expected_schedule || s.mutation_rounds != expected_rounds {
                            failure = Some("GPU schedule/round accounting mismatch".into());
                        }
                        if s.compute_passes != expected_passes || s.dispatches != s.compute_passes {
                            failure =
                                Some("GPU fixed-schedule dispatch/pass count mismatch".into());
                        }
                        let expected_lookup = BranchLookup::IndexedIncidence;
                        if s.score_policy != policy
                            || s.validation_mode != validator
                            || s.lookup != expected_lookup
                            || s.index_bytes == 0
                            || s.index_bytes > s.base_bytes
                        {
                            failure = Some("GPU lookup/index accounting mismatch".into());
                        }
                        let active_workspace_bytes = if condition >= 3 {
                            workspaces
                                .iter()
                                .find(|(name, _)| *name == score_name)
                                .and_then(|(_, w)| w.as_ref().ok())
                                .map_or(0, |w| w.allocated_bytes())
                        } else {
                            0
                        };
                        let aggregate_estimated_peak_bytes =
                            s.peak_bytes + retained_workspace_bytes - active_workspace_bytes;
                        let device_profile=s.device_profile.as_ref().map(|p|json!({"status":format!("{:?}",p.status),"phases":p.phases.iter().map(|phase|json!({"name":phase.name,"milliseconds":phase.milliseconds,"valid":phase.valid,"invalid_reason":phase.invalid_reason,"start_ticks":phase.start_ticks,"end_ticks":phase.end_ticks})).collect::<Vec<_>>(),"valid_phase_count":p.phases.iter().filter(|v|v.valid).count(),"complete":!p.phases.is_empty() && p.phases.iter().all(|v|v.valid),"phase_sum_policy":"partial valid compute passes only; excludes copies, clears, gaps and host work","valid_phase_sum_ms":p.phases.iter().filter_map(|v|v.milliseconds).sum::<f64>(),"missing_phase_count":p.phases.iter().filter(|v|!v.valid).count(),"complete_phase_sum_ms":if !p.phases.is_empty() && p.phases.iter().all(|v|v.valid){Some(p.phases.iter().filter_map(|v|v.milliseconds).sum::<f64>())}else{None},"timestamp_period_ns":p.timestamp_period_ns,"buffer_bytes":p.buffer_bytes,"query_capacity":p.query_capacity,"query_count":p.query_count,"host_collect_ms":p.host_collect_ms,"host_encode_ms":p.host_encode_ms}));
                        if s.device_profile.is_some() != o.device_profile {
                            failure = Some("GPU profiling mode mismatch".into());
                        }
                        if let Some(p) = s.device_profile.as_ref()
                            && ((p.status == mesh_gpu::profiling::TimestampStatus::Available
                                && p.query_count != s.compute_passes * 2)
                                || !stages_valid(&[p.host_collect_ms, p.host_encode_ms])
                                || p.phases.iter().any(|v| {
                                    v.milliseconds.is_some_and(|ms| !ms.is_finite() || ms < 0.)
                                        || v.valid != v.milliseconds.is_some()
                                        || (!v.valid && v.invalid_reason.is_none())
                                })
                                || p.query_count > p.query_capacity)
                        {
                            failure = Some("invalid GPU timestamp diagnostic accounting".into());
                        }
                        json!({"device_profile":device_profile,"profiling_buffer_bytes":s.profiling_buffer_bytes,"reused_workspace":s.reused_workspace,"buffer_allocations":s.buffer_allocations,"bind_group_creations":s.bind_group_creations,"encoder_creations":s.encoder_creations,"submissions":s.submissions,"schedule":format!("{:?}",s.schedule),"mutation_rounds":s.mutation_rounds,"compute_passes":s.compute_passes,"dispatches":s.dispatches,"dispatch_counter_policy":"one dispatch per counted compute pass","upload_bytes":s.upload_bytes,"score_policy":format!("{:?}",s.score_policy),"centroid_bytes":s.centroid_bytes,"scoring_work_bytes":s.scoring_work_bytes,"scoring_dispatch_lanes":s.scoring_dispatch_lanes,"scoring_face_capacity":s.scoring_face_capacity,"resident_compute_host_ms":s.host_wall_ms,"score_selection_ms":s.score_selection_ms,"materialize_readback_validation_ms":s.materialize_ms,"materialize_submit_ms":s.materialize_submit_ms,"materialize_wait_ms":s.materialize_wait_ms,"geometry_readback_ms":s.geometry_readback_ms,"mesh_decode_ms":s.mesh_decode_ms,"validation_ms":s.validation_ms,"validation_mode":format!("{:?}",s.validation_mode),"materialize_fenced":s.materialize_fenced,"validation_calls":s.validation_calls,"full_validation_calls":s.full_validation_calls,"region_validation_calls":s.region_validation_calls,"fallback_calls":if validator==ValidationMode::ChangedRegion{s.full_validation_calls}else{0},"validation_discovery_ms":s.validation_discovery_ms,"validation_local_ms":s.validation_local_ms,"validation_fallback_ms":s.validation_fallback_ms,"validation_changed_faces":s.validation_changed_faces,"validation_affected_vertices":s.validation_affected_vertices,"materializations":s.materialization_calls,"compact_readback_bytes":s.compact_readback_bytes,"geometry_readback_bytes":s.geometry_readback_bytes,"logical_bytes":s.logical_bytes,"candidate_private_bytes":s.private_bytes,"estimated_peak_buffer_bytes":s.peak_bytes,"aggregate_estimated_peak_buffer_bytes":aggregate_estimated_peak_bytes,"index_bytes":s.index_bytes,"lookup":format!("{:?}",s.lookup),"base_bytes":s.base_bytes,"work_bytes":s.work_bytes,"output_bytes":s.output_bytes,"actual_worker_count":null,"worker_policy":"device dispatch; no host worker pool"})
                    } else {
                        json!({})
                    };
                    let check = Instant::now();
                    if failure.is_none()
                        && (observed != Some(selected)
                            || observed_score.is_none_or(|s| {
                                !s.is_finite() || (s - selected_score).abs() > score_tolerance
                            })
                            || materialized.as_ref() != Some(expected))
                    {
                        failure =
                            Some("independent index/score/topology/UV/position mismatch".into())
                    }
                    if failure.is_none()
                        && (details["validation_calls"] != 1 || details["materializations"] != 1)
                    {
                        failure = Some("winner validation/materialization counter mismatch".into())
                    }
                    if failure.is_none() && is_gpu(condition) {
                        let expected_readback =
                            ((base.positions.len() + 4) * 3 + (base.triangles.len() + 8) * 9) * 4;
                        if details["compact_readback_bytes"] != 16
                            || details["geometry_readback_bytes"] != expected_readback as u64
                        {
                            failure = Some("winner readback budget mismatch".into());
                        }
                    }
                    rows.push(json!({"grid":grid,"branches":branches,"iteration":trial,"warmup_index":if trial<o.warmup{Some(trial)}else{None},"trial":trial.saturating_sub(o.warmup),"phase":if trial<o.warmup{"warmup"}else{"measured"},"order_index":order_index,"condition":(CONDITIONS[condition]),"lookup":lookup_name(condition),"score_policy":score_name,"inverse_radius_squared":16f32/(grid*grid)as f32,"validator":format!("{:?}",validator),"status":status,"selected_index":observed,"expected_index":selected,"score":observed_score,"expected_score":selected_score,"score_absolute_error":observed_score.map(|s|(s-selected_score).abs()),"score_tolerance":score_tolerance,"runner_up_score":runner_up_score,"winner_margin":winner_margin,"target_mode":o.target_mode,"target":target,"candidate_construction_ms":construction_ms,"execution_ms":execution_ms,"workspace_pool_policy":"one physical workspace per score shared exclusively between fixed and active reuse schedules","retained_workspace_bytes":retained_workspace_bytes,"retained_engine_plus_workspace_bytes":gpu.as_ref().ok().map(|g|g.base_bytes()+retained_workspace_bytes),"engine_base_bytes":gpu.as_ref().ok().map(|g|g.base_bytes()),"total_ms":construction_ms+execution_ms,"outside_total_crosscheck_ms":ms(check),"oracle_setup_ms":oracle_ms,"oracle_scores":oracle_scores,"stages":details,"failure":failure}));
                }
            }
        }
    }
    let failed = rows.iter().any(|r| !r["failure"].is_null());
    let mut summary = vec![];
    for &grid in &o.grids {
        for &branches in &o.branches {
            for &condition_index in &o.conditions {
                let condition = CONDITIONS[condition_index];
                for &score_name in &o.scores {
                    let validator = o.validators[0];
                    let subset: Vec<_> = rows
                        .iter()
                        .filter(|r| {
                            r["grid"] == grid
                                && r["branches"] == branches
                                && r["condition"] == condition
                                && r["validator"] == format!("{validator:?}")
                                && r["score_policy"] == score_name
                        })
                        .collect();
                    summary.push(json!({"grid":grid,"branches":branches,"condition":condition,"score_policy":score_name,"inverse_radius_squared":16f32/(grid*grid)as f32,"validator":format!("{validator:?}"),"eligible":subset.iter().all(|r|r["failure"].is_null()),"successful_total_ms":Distribution::new(subset.iter().filter(|r|r["phase"]=="measured" && r["failure"].is_null()).filter_map(|r|r["total_ms"].as_f64()).collect()),"failures":subset.iter().filter(|r|!r["failure"].is_null()).count()}));
                }
            }
        }
    }
    let limits = ctx.device_limits();
    let report = json!({"schema":4,"experiment":"whole_surface_brush","failed":failed,"context_setup_ms":context_ms,"setup":setups,"workspace_setup":workspace_setups,"trials":rows,"summary":summary,"manifest":{"validator_request":o.validator_request,"validators":o.validators.iter().map(|v|format!("{v:?}")).collect::<Vec<_>>(),"gpu_execution":o.gpu_execution,"gpu_schedule":o.gpu_schedule,"device_profile_requested":o.device_profile,"timestamp_status":format!("{:?}",ctx.timestamp_status()),"timing":format!("{:?}",o.timing),"profile":env!("MESH_BUILD_PROFILE"),"rustc":env!("MESH_BUILD_RUSTC"),"debug_assertions":cfg!(debug_assertions),"adapter":format!("{:?}",ctx.adapter_info()),"limits":format!("{limits:?}"),"wgpu_pin":include_str!("../../../../Cargo.toml").lines().filter(|l|l.starts_with("wgpu =")).collect::<Vec<_>>(),"gpu_library_fingerprint":hash(include_bytes!("../../../mesh-gpu/src/lib.rs")),"gpu_profiling_fingerprint":hash(include_bytes!("../../../mesh-gpu/src/profiling.rs")),"gpu_engine_fingerprint":hash(include_bytes!("../../../mesh-gpu/src/branches.rs")),"scoring_fingerprint":hash(include_bytes!("../../../mesh-core/src/scoring.rs")),"shader_fingerprint":hash(include_bytes!("../../../mesh-gpu/src/branch.wgsl")),"cpu_fingerprint":hash(include_bytes!("../../../mesh-reference/src/prepared.rs")),"reference_fingerprint":hash(include_bytes!("../../../mesh-reference/src/lib.rs")),"validator_fingerprint":hash(include_bytes!("../../../mesh-core/src/lib.rs")),"validation_module_fingerprint":hash(include_bytes!("../../../mesh-core/src/validation.rs")),"changed_region_fingerprint":hash(include_bytes!("../../../mesh-core/src/changed_region.rs")),"predicates_fingerprint":hash(include_bytes!("../../../mesh-core/src/predicates.rs")),"benchmark_fingerprint":hash(include_bytes!("mesh-surface.rs")),"config":{"grids":o.grids,"branches":o.branches,"trials":o.trials,"warmup":o.warmup,"patch_size":o.patch_size,"seed":o.seed,"cpu_workers_requested":o.cpu_workers,"target_mode":o.target_mode,"validator_request":o.validator_request,"validators":o.validators.iter().map(|v|format!("{v:?}")).collect::<Vec<_>>(),"gpu_execution":o.gpu_execution,"gpu_schedule":o.gpu_schedule,"device_profile_requested":o.device_profile,"timestamp_status":format!("{:?}",ctx.timestamp_status()),"timing":format!("{:?}",o.timing),"conditions":o.conditions.iter().map(|&i|CONDITIONS[i]).collect::<Vec<_>>(),"scores":o.scores,"gpu_lookups":["indexed_incidence"]}},"score_contract":"ordered f32 centroids/radial weights; 64-lane lower+upper tree; ascending tile sum; divide by actual face count; exact winner index/geometry; score tolerance abs1e-7+rel1e-5*abs(expected); per-policy streamed oracle selection","scope":"serial CPU and timed spawn/join parallel CPU controls; GPU worker count is device scheduled, unknown; timings are host wall time, not shader timestamps; estimated peak bytes exclude driver allocations; immutable setup and independent oracle excluded"});
    let text = serde_json::to_string_pretty(&report)?;
    if let Some(path) = o.output {
        std::fs::write(path, text)?
    } else {
        println!("{text}")
    };
    if failed {
        return Err("unexpected benchmark failure; report retained".into());
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_options() {
        let o = Options::parse(["--score", "both", "--validator", "optimized"].map(str::to_string))
            .unwrap();
        assert_eq!(o.scores, vec!["latest", "brush"]);
        assert_eq!(o.target_mode, "offset");
        let reuse = Options::parse(
            ["--gpu-execution", "reuse", "--device-profile", "on"].map(str::to_string),
        )
        .unwrap();
        assert_eq!(reuse.conditions, vec![0, 2, 3, 4]);
        assert!(reuse.device_profile);
        assert!(Options::parse(["--gpu-execution", "invalid"].map(str::to_string)).is_err());
        assert!(Options::parse(["--device-profile", "invalid"].map(str::to_string)).is_err());
        assert!(Options::parse(["--score", "invalid"].map(str::to_string)).is_err());
    }
    #[test]
    fn offset_objective_is_nonzero() {
        let b = mesh_reference::grid(16, 16);
        let rs = requests(&b, 8, 17);
        let m = oracle(&b, &rs[4]).unwrap();
        let a = *m.positions.last().unwrap();
        let target = [a[0] + 0.5, a[1] - 0.75, a[2] + 0.25];
        for r in rs {
            let m = oracle(&b, &r).unwrap();
            assert!(score(*m.positions.last().unwrap(), target) > 0.);
            assert!(full_score(&m, target, 0.0625) > 0.);
        }
    }
    #[test]
    fn materialized_oracle_proves_spread_and_unique_target() {
        let b = mesh_reference::grid(16, 16);
        let rs = requests(&b, 8, 17);
        assert_eq!(
            rs.iter()
                .map(|r| r[0].edge)
                .collect::<std::collections::HashSet<_>>()
                .len(),
            8
        );
        let middle = oracle(&b, &rs[4]).unwrap();
        let target = *middle.positions.last().unwrap();
        for (i, r) in rs.iter().enumerate() {
            let m = oracle(&b, r).unwrap();
            let s = full_score(&m, target, 16f32 / 256f32);
            assert!(s.is_finite());
            if i == 4 {
                assert_eq!(s, 0.)
            } else {
                assert!(s > 0.)
            }
            assert_eq!(
                Some(s),
                mesh_core::materialized_score(
                    &m,
                    target,
                    ScorePolicy::BrushField {
                        inverse_radius_squared: 16f32 / 256f32
                    }
                )
            );
        }
    }
}
