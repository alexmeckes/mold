//! Winner-only validation experiment; see docs/changed-region-benchmark.md.
use mesh_core::{Mesh, SplitRequest, ValidationMode};
use mesh_gpu::{
    GpuContext,
    branches::{BranchEngine, BranchLookup, BranchMode, WinnerTiming},
};
use mesh_prototype::Distribution;
use mesh_reference::prepared::PreparedCpu;
use serde_json::json;
use std::time::Instant;
const CONDITIONS: [&str; 4] = [
    "cpu_overlay_sequential",
    "gpu_shared_indexed",
    "gpu_dense_indexed",
    "gpu_shared_face_scan",
];
fn lookup_name(condition: usize) -> &'static str {
    match condition {
        0 => "cpu_cached_incidence",
        3 => "face_scan",
        _ => "indexed_incidence",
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
    conditions: Vec<usize>,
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
            validator_request: "optimized".into(),
            validators: vec![ValidationMode::Optimized],
            conditions: vec![0, 1, 2, 3],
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
                "--conditions" => {
                    o.conditions = v
                        .split(',')
                        .map(|name| match name {
                            "cpu" => Ok(0),
                            "indexed" => Ok(1),
                            "dense" => Ok(2),
                            "scan" => Ok(3),
                            _ => Err("conditions must use cpu,indexed,dense,scan"),
                        })
                        .collect::<Result<_, _>>()?;
                    if o.conditions.is_empty()
                        || o.conditions
                            .iter()
                            .enumerate()
                            .any(|(i, c)| o.conditions[..i].contains(c))
                    {
                        return Err("conditions must be nonempty and unique".into());
                    }
                }
                "--validator" => {
                    o.validators = match v.as_str() {
                        "reference" => vec![ValidationMode::Reference],
                        "optimized" => vec![ValidationMode::Optimized],
                        "both" => vec![ValidationMode::Reference, ValidationMode::Optimized],
                        "changed-region"=>vec![ValidationMode::ChangedRegion],
                        "incremental-both"=>vec![ValidationMode::Optimized,ValidationMode::ChangedRegion],
                        _ => return Err("validator must be reference, optimized, both, changed-region or incremental-both".into()),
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
    let tri = base.triangles[(seed % base.triangles.len() as u64) as usize];
    let edge = [tri[0], tri[1]];
    (0..n)
        .map(|b| {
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
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let o = Options::parse(std::env::args().skip(1))?;
    let t = Instant::now();
    let ctx = GpuContext::new()?;
    let context_ms = ms(t);
    let mut rows = vec![];
    let mut setups = vec![];
    let mut state = o.seed;
    for &grid in &o.grids {
        eprintln!("winner grid {grid}");
        let base = mesh_reference::grid(grid, grid);
        let t = Instant::now();
        let cpu = PreparedCpu::new(&base)?;
        let cpu_setup = ms(t);
        let t = Instant::now();
        let gpu = BranchEngine::new(&ctx, &base, o.patch_size);
        let gpu_setup = ms(t);
        setups.push(json!({"grid":grid,"cpu_prepare_ms":cpu_setup,"cpu_validation_cache_estimated_bytes":cpu.validation_cache_estimated_bytes(),"gpu_validation_cache_estimated_bytes":gpu.as_ref().ok().map(|g|g.validation_cache_estimated_bytes()),"validation_cache_memory_policy":"host logical payload only; excludes hash buckets, spare capacity, headers, allocator and peak","gpu_prepare_ms":gpu_setup,"gpu_index_bytes":gpu.as_ref().ok().map(|g|g.index_bytes()),"gpu_base_bytes":gpu.as_ref().ok().map(|g|g.base_bytes()),"gpu_setup_policy":"one shared engine including index construction/upload; both lookup controls retain index"}));
        for &branches in &o.branches {
            // Independent original reference creates/scorers all candidates outside timed conditions.
            let t = Instant::now();
            let rs = requests(&base, branches, o.seed);
            let middle = oracle(&base, &rs[branches / 2])?;
            let target = *middle.positions.last().unwrap();
            drop(middle);
            let mut selected = 0;
            let mut selected_score = f32::INFINITY;
            let mut expected = None;
            for (index, r) in rs.iter().enumerate() {
                let candidate = oracle(&base, r)?;
                let candidate_score = score(*candidate.positions.last().unwrap(), target);
                if candidate_score.is_finite() && candidate_score < selected_score {
                    selected = index;
                    selected_score = candidate_score;
                    expected = Some(candidate);
                }
            }
            let expected = expected.ok_or("reference produced no eligible candidate")?;
            let oracle_ms = ms(t);
            for trial in 0..o.warmup + o.trials {
                let mut order: Vec<_> = o
                    .conditions
                    .iter()
                    .copied()
                    .flat_map(|condition| {
                        o.validators
                            .iter()
                            .map(move |&validator| (condition, validator))
                    })
                    .collect();
                shuffle(&mut order, &mut state);
                for (order_index, (condition, validator)) in order.into_iter().enumerate() {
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
                    if condition == 0 {
                        match cpu.winner_with_validation(&rs, target, validator) {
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
                            g.evaluate_winner_with_lookup(
                                &ctx,
                                if condition != 2 {
                                    BranchMode::SharedPatches
                                } else {
                                    BranchMode::DenseCopy
                                },
                                if condition == 3 {
                                    BranchLookup::FaceScan
                                } else {
                                    BranchLookup::IndexedIncidence
                                },
                                &rs,
                                target,
                            )
                            .and_then(|b| b.download_winner_with_options(&ctx, o.timing, validator))
                            .map_err(|e| e.to_string())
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
                        let sum = w.winner_materialize_ms + w.winner_validation_ms;
                        if !stages_valid(&[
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
                        json!({"candidate_score_selection_ms":w.candidate_score_selection_ms,"winner_materialize_validate_ms":w.winner_materialize_validate_ms,"winner_materialize_ms":w.winner_materialize_ms,"winner_validation_ms":w.winner_validation_ms,"logical_bytes":null,"candidate_private_bytes":null,"estimated_peak_buffer_bytes":null,"memory_policy":"CPU allocator and validator memory unmeasured","validation_calls":w.full_validations,"full_validation_calls":w.full_validation_calls,"region_validation_calls":w.region_validation_calls,"fallback_calls":if validator==ValidationMode::ChangedRegion{w.full_validation_calls}else{0},"validation_discovery_ms":w.validation_discovery_ms,"validation_local_ms":w.validation_local_ms,"validation_fallback_ms":w.validation_fallback_ms,"validation_changed_faces":w.changed_faces,"validation_affected_vertices":w.affected_vertices,"materializations":w.full_mesh_materializations,"candidate_count":w.candidate_count,"actual_worker_count":1,"geometry_readback_bytes":0,"compact_readback_bytes":0})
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
                        let expected_lookup = if condition == 3 {
                            BranchLookup::FaceScan
                        } else {
                            BranchLookup::IndexedIncidence
                        };
                        if s.validation_mode != validator
                            || s.lookup != expected_lookup
                            || s.index_bytes == 0
                            || s.index_bytes > s.base_bytes
                        {
                            failure = Some("GPU lookup/index accounting mismatch".into());
                        }
                        json!({"resident_compute_host_ms":s.host_wall_ms,"score_selection_ms":s.score_selection_ms,"materialize_readback_validation_ms":s.materialize_ms,"materialize_submit_ms":s.materialize_submit_ms,"materialize_wait_ms":s.materialize_wait_ms,"geometry_readback_ms":s.geometry_readback_ms,"mesh_decode_ms":s.mesh_decode_ms,"validation_ms":s.validation_ms,"validation_mode":format!("{:?}",s.validation_mode),"materialize_fenced":s.materialize_fenced,"validation_calls":s.validation_calls,"full_validation_calls":s.full_validation_calls,"region_validation_calls":s.region_validation_calls,"fallback_calls":if validator==ValidationMode::ChangedRegion{s.full_validation_calls}else{0},"validation_discovery_ms":s.validation_discovery_ms,"validation_local_ms":s.validation_local_ms,"validation_fallback_ms":s.validation_fallback_ms,"validation_changed_faces":s.validation_changed_faces,"validation_affected_vertices":s.validation_affected_vertices,"materializations":s.materialization_calls,"compact_readback_bytes":s.compact_readback_bytes,"geometry_readback_bytes":s.geometry_readback_bytes,"logical_bytes":s.logical_bytes,"candidate_private_bytes":s.private_bytes,"estimated_peak_buffer_bytes":s.peak_bytes,"index_bytes":s.index_bytes,"lookup":format!("{:?}",s.lookup),"base_bytes":s.base_bytes,"work_bytes":s.work_bytes,"output_bytes":s.output_bytes,"actual_worker_count":null,"worker_policy":"device dispatch; no host worker pool"})
                    } else {
                        json!({})
                    };
                    let check = Instant::now();
                    if failure.is_none()
                        && (observed != Some(selected)
                            || observed_score != Some(selected_score)
                            || materialized.as_ref() != Some(&expected))
                    {
                        failure =
                            Some("independent index/score/topology/UV/position mismatch".into())
                    }
                    if failure.is_none()
                        && (details["validation_calls"] != 1 || details["materializations"] != 1)
                    {
                        failure = Some("winner validation/materialization counter mismatch".into())
                    }
                    if failure.is_none() && condition != 0 {
                        let expected_readback =
                            ((base.positions.len() + 4) * 3 + (base.triangles.len() + 8) * 9) * 4;
                        if details["compact_readback_bytes"] != 16
                            || details["geometry_readback_bytes"] != expected_readback as u64
                        {
                            failure = Some("winner readback budget mismatch".into());
                        }
                    }
                    rows.push(json!({"grid":grid,"branches":branches,"iteration":trial,"warmup_index":if trial<o.warmup{Some(trial)}else{None},"trial":trial.saturating_sub(o.warmup),"phase":if trial<o.warmup{"warmup"}else{"measured"},"order_index":order_index,"condition":(CONDITIONS[condition]),"lookup":lookup_name(condition),"validator":format!("{:?}",validator),"status":status,"selected_index":observed,"expected_index":selected,"score":observed_score,"target":target,"candidate_construction_ms":construction_ms,"execution_ms":execution_ms,"total_ms":construction_ms+execution_ms,"outside_total_crosscheck_ms":ms(check),"oracle_setup_ms":oracle_ms,"stages":details,"failure":failure}));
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
                for &validator in &o.validators {
                    let subset: Vec<_> = rows
                        .iter()
                        .filter(|r| {
                            r["grid"] == grid
                                && r["branches"] == branches
                                && r["condition"] == condition
                                && r["validator"] == format!("{validator:?}")
                        })
                        .collect();
                    summary.push(json!({"grid":grid,"branches":branches,"condition":condition,"validator":format!("{validator:?}"),"eligible":subset.iter().all(|r|r["failure"].is_null()),"successful_total_ms":Distribution::new(subset.iter().filter(|r|r["phase"]=="measured" && r["failure"].is_null()).filter_map(|r|r["total_ms"].as_f64()).collect()),"failures":subset.iter().filter(|r|!r["failure"].is_null()).count()}));
                }
            }
        }
    }
    let limits = ctx.device_limits();
    let report = json!({"schema":5,"failed":failed,"context_setup_ms":context_ms,"setup":setups,"trials":rows,"summary":summary,"manifest":{"validator_request":o.validator_request,"validators":o.validators.iter().map(|v|format!("{v:?}")).collect::<Vec<_>>(),"timing":format!("{:?}",o.timing),"profile":env!("MESH_BUILD_PROFILE"),"rustc":env!("MESH_BUILD_RUSTC"),"debug_assertions":cfg!(debug_assertions),"adapter":format!("{:?}",ctx.adapter_info()),"limits":format!("{limits:?}"),"wgpu_pin":include_str!("../../../../Cargo.toml").lines().filter(|l|l.starts_with("wgpu =")).collect::<Vec<_>>(),"gpu_engine_fingerprint":hash(include_bytes!("../../../mesh-gpu/src/branches.rs")),"shader_fingerprint":hash(include_bytes!("../../../mesh-gpu/src/branch.wgsl")),"cpu_fingerprint":hash(include_bytes!("../../../mesh-reference/src/prepared.rs")),"reference_fingerprint":hash(include_bytes!("../../../mesh-reference/src/lib.rs")),"validator_fingerprint":hash(include_bytes!("../../../mesh-core/src/lib.rs")),"validation_module_fingerprint":hash(include_bytes!("../../../mesh-core/src/validation.rs")),"changed_region_fingerprint":hash(include_bytes!("../../../mesh-core/src/changed_region.rs")),"predicates_fingerprint":hash(include_bytes!("../../../mesh-core/src/predicates.rs")),"benchmark_fingerprint":hash(include_bytes!("mesh-winner.rs")),"config":{"grids":o.grids,"branches":o.branches,"trials":o.trials,"warmup":o.warmup,"patch_size":o.patch_size,"seed":o.seed,"validator_request":o.validator_request,"validators":o.validators.iter().map(|v|format!("{v:?}")).collect::<Vec<_>>(),"timing":format!("{:?}",o.timing),"conditions":o.conditions.iter().map(|&i|CONDITIONS[i]).collect::<Vec<_>>(),"gpu_lookups":["indexed_incidence","face_scan"]}},"scope":"single thread CPU; GPU worker count is device scheduled, unknown; timings are host wall time, not shader timestamps; estimated peak bytes exclude driver allocations; immutable setup and independent oracle excluded"});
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
    fn distinct_and_interior() {
        let b = mesh_reference::grid(16, 16);
        let r = requests(&b, 128, 17);
        assert!(r.windows(2).all(|r| r[0] != r[1]));
        let m: Vec<_> = r.iter().map(|r| oracle(&b, r).unwrap()).collect();
        let target = *m[64].positions.last().unwrap();
        assert_eq!(
            (0..128).min_by(|&a, &b| score(*m[a].positions.last().unwrap(), target)
                .total_cmp(&score(*m[b].positions.last().unwrap(), target))),
            Some(64)
        );
    }
    #[test]
    fn bounded() {
        assert!(Options::parse(["--branches", "256"].map(str::to_string)).is_err());
        assert_eq!(
            Options::parse(["--validator", "both"].map(str::to_string))
                .unwrap()
                .validators,
            vec![ValidationMode::Reference, ValidationMode::Optimized]
        );
        assert_eq!(
            Options::parse(std::iter::empty()).unwrap().validators,
            vec![ValidationMode::Optimized]
        );
        assert!(Options::parse(["--validator", "invalid"].map(str::to_string)).is_err());
        assert_eq!(
            Options::parse(
                [
                    "--validator",
                    "incremental-both",
                    "--conditions",
                    "cpu,indexed"
                ]
                .map(str::to_string)
            )
            .unwrap()
            .validators,
            vec![ValidationMode::Optimized, ValidationMode::ChangedRegion]
        );
        assert_eq!(
            Options::parse(["--conditions", "indexed,cpu"].map(str::to_string))
                .unwrap()
                .conditions,
            vec![1, 0]
        );
        assert!(Options::parse(["--conditions", "cpu,cpu"].map(str::to_string)).is_err());
    }
}
