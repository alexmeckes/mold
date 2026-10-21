//! Bounded, reproducible end-to-end scaling experiment. See docs/scaling-benchmark.md.
use mesh_core::{Mesh, SplitRequest};
use mesh_gpu::{
    GpuContext,
    branches::{BranchEngine, BranchMode},
    layouts::LayoutComparison,
};
use mesh_prototype::Distribution;
use mesh_reference::prepared::PreparedCpu;
use serde_json::{Value, json};
fn storage(s: &mesh_gpu::layouts::LayoutStorageReport) -> Value {
    json!({"setup_ms":s.setup_ms,"resident_bytes":s.resident_bytes,"upload_bytes":s.upload_bytes,"patch_count":s.patch_count,"crossing_edges":s.crossing_edges,"duplicate_edge_records":s.duplicate_edge_records,"halo_faces":s.halo_faces})
}
fn layout_run(s: &mesh_gpu::layouts::LayoutRun) -> Value {
    json!({"host_wall_ms":s.host_wall_ms,"upload_bytes":s.upload_bytes,"readback_bytes":s.readback_bytes})
}
use std::time::Instant;
#[derive(Debug)]
struct Options {
    grids: Vec<u32>,
    branches: Vec<usize>,
    trials: usize,
    warmup: usize,
    seed: u64,
    patch_size: usize,
    output: Option<String>,
}
impl Options {
    fn parse(args: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut o = Self {
            grids: vec![16, 64, 128, 256],
            branches: vec![1, 8, 32, 128],
            trials: 3,
            warmup: 1,
            seed: 17,
            patch_size: 64,
            output: None,
        };
        let mut a = args.into_iter();
        while let Some(k) = a.next() {
            let v = a.next().ok_or_else(|| format!("missing value for {k}"))?;
            match k.as_str() {
                "--grids" => {
                    o.grids = v
                        .split(',')
                        .map(|x| x.parse().map_err(|_| "invalid grids".to_string()))
                        .collect::<Result<_, _>>()?
                }
                "--branches" => {
                    o.branches = v
                        .split(',')
                        .map(|x| x.parse().map_err(|_| "invalid branches".to_string()))
                        .collect::<Result<_, _>>()?
                }
                "--trials" => o.trials = v.parse().map_err(|_| "invalid trials")?,
                "--warmup" => o.warmup = v.parse().map_err(|_| "invalid warmup")?,
                "--patch-size" => o.patch_size = v.parse().map_err(|_| "invalid patch size")?,
                "--seed" => o.seed = v.parse().map_err(|_| "invalid seed")?,
                "--output" => o.output = Some(v),
                _ => return Err(format!("unknown option {k}")),
            }
        }
        if ![32, 64, 128].contains(&o.patch_size)
            || o.grids.is_empty()
            || o.grids.len() > 4
            || o.grids.iter().any(|n| ![16, 64, 128, 256].contains(n))
            || o.branches.is_empty()
            || o.branches.len() > 4
            || o.branches.iter().any(|n| ![1, 8, 32, 128].contains(n))
            || o.trials == 0
            || o.trials > 100
            || o.warmup > 10
        {
            return Err("patch size: 32,64,128; grids: subset of 16,64,128,256; branches: subset of 1,8,32,128; trials 1..100; warmup 0..10".into());
        }
        Ok(o)
    }
}
fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.
}
fn query_index(seed: u64, query: usize, edge_count: usize) -> usize {
    // Reduce before adding so every accepted u64 seed works in debug and release.
    ((seed % edge_count as u64 + query as u64 * 7919) % edge_count as u64) as usize
}
fn shuffle<T>(v: &mut [T], state: &mut u64) {
    for i in (1..v.len()).rev() {
        *state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        v.swap(i, (*state as usize) % (i + 1));
    }
}
fn oracle(base: &Mesh, r: &[SplitRequest]) -> Result<Mesh, String> {
    let mut m = base.clone();
    for &s in r {
        m = mesh_reference::split_edges(&m, &[s]).map_err(|e| e.to_string())?;
    }
    Ok(m)
}
fn source_hash(bytes: &[u8]) -> String {
    let h = bytes.iter().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
    });
    format!("fnv1a64:{h:016x}")
}
fn phase(trial: usize, warmup: usize) -> &'static str {
    if trial < warmup { "warmup" } else { "measured" }
}
fn stage(s: &mesh_gpu::branches::BranchStats, statuses: &[u32]) -> Value {
    json!({"resident_compute_host_ms":s.host_wall_ms,"materialize_readback_validation_ms":s.materialize_ms,"status_readback_bytes":s.status_readback_bytes,"geometry_readback_bytes":s.geometry_readback_bytes,"base_bytes":s.base_bytes,"candidate_private_bytes":s.private_bytes,"work_bytes":s.work_bytes,"output_bytes":s.output_bytes,"peak_buffer_bytes":s.peak_bytes,"logical_bytes":s.logical_bytes,"statuses":statuses})
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let o=Options::parse(std::env::args().skip(1)).map_err(|e|format!("{e}\nusage: mesh-scaling --grids 16,64,128,256 --branches 1,8,32,128 --trials 3 --warmup 1 --seed 17 --patch-size 64 --output FILE"))?;
    let t = Instant::now();
    let ctx = GpuContext::new()?;
    let context_ms = ms(t);
    let mut state = o.seed;
    let mut rows = Vec::new();
    let mut setups = Vec::new();
    let mut layout_rows = Vec::new();
    let mut grids = o.grids.clone();
    shuffle(&mut grids, &mut state);
    for grid in grids {
        eprintln!("scaling grid {grid}");
        let base = mesh_reference::grid(grid, grid);
        let t = Instant::now();
        let cpu = PreparedCpu::new(&base)?;
        let cpu_setup = ms(t);
        let t = Instant::now();
        let gpu = BranchEngine::new(&ctx, &base, o.patch_size)?;
        let gpu_setup = ms(t);
        let t = Instant::now();
        let layouts = LayoutComparison::new(&ctx, &base, o.patch_size)?;
        let layout_setup = ms(t);
        setups.push(json!({"grid":grid,"cpu_prepare_ms":cpu_setup,"gpu_prepare_ms":gpu_setup,"layout_prepare_wall_ms":layout_setup,"layout_common_setup_ms":layouts.common_setup_ms,"indexed":storage(&layouts.indexed_storage),"patched":storage(&layouts.patched_storage)}));
        let edges = layouts.edges();
        let queries: Vec<_> = (0..1024)
            .map(|i| edges[query_index(o.seed, i, edges.len())])
            .collect();
        let mut incidence = std::collections::HashMap::<[u32; 2], Vec<u32>>::new();
        for (fi, t) in base.triangles.iter().enumerate() {
            for k in 0..3 {
                let mut e = [t[k], t[(k + 1) % 3]];
                e.sort();
                incidence.entry(e).or_default().push(fi as u32);
            }
        }
        let expected_queries: Vec<[u32; 2]> = queries
            .iter()
            .map(|e| {
                let f = &incidence[e];
                [f[0], f.get(1).copied().unwrap_or(u32::MAX)]
            })
            .collect();
        for trial in 0..o.warmup + o.trials {
            let row = match layouts.query(&ctx, &queries) {
                Ok(report) => {
                    let t = Instant::now();
                    let failure = if report.indexed.faces == expected_queries
                        && report.patched.faces == expected_queries
                    {
                        None
                    } else {
                        Some("independent incident-face oracle mismatch")
                    };
                    let check_ms = ms(t);
                    json!({"grid":grid,"trial":if trial<o.warmup {trial}else{trial-o.warmup},"phase":phase(trial,o.warmup),"queries":queries.len(),"indexed":layout_run(&report.indexed),"patched":layout_run(&report.patched),"key_resolution_ms":report.key_resolution_ms,"outside_total_crosscheck_ms":check_ms,"failure":failure})
                }
                Err(e) => {
                    json!({"grid":grid,"trial":if trial<o.warmup {trial}else{trial-o.warmup},"phase":phase(trial,o.warmup),"failure":e.to_string()})
                }
            };
            layout_rows.push(row);
        }
        for &branches in &o.branches {
            let requests: Vec<_> = (0..branches)
                .map(|b| {
                    let edge = edges[query_index(o.seed, 0, edges.len())];
                    vec![
                        SplitRequest {
                            edge,
                            t: [0.25, 0.5, 0.75][b % 3],
                        },
                        SplitRequest {
                            edge: [edge[0], base.positions.len() as u32],
                            t: 0.5,
                        },
                    ]
                })
                .collect();
            // Independent face-oriented oracle is outside measured paths; all branches checked.
            let t = Instant::now();
            let expected = requests
                .iter()
                .map(|r| oracle(&base, r))
                .collect::<Result<Vec<_>, _>>()?;
            let oracle_ms = ms(t);
            for trial in 0..o.warmup + o.trials {
                let mut order = vec![0, 1, 2, 3, 4];
                shuffle(&mut order, &mut state);
                for (order_index, condition) in order.into_iter().enumerate() {
                    let name = [
                        "cpu_sequential",
                        "dense_batched",
                        "dense_sequential",
                        "shared_batched",
                        "shared_sequential",
                    ][condition];
                    let t = Instant::now();
                    let mut stats = Vec::new();
                    let result: Result<Vec<Mesh>, String> = (|| {
                        if condition == 0 {
                            return requests
                                .iter()
                                .map(|r| cpu.two_splits(r[0], r[1].t).map_err(|e| e.to_string()))
                                .collect();
                        }
                        let mode = if condition <= 2 {
                            BranchMode::DenseCopy
                        } else {
                            BranchMode::SharedPatches
                        };
                        let sequential = condition == 2 || condition == 4;
                        let mut meshes = Vec::new();
                        for rs in requests.chunks(if sequential { 1 } else { branches }) {
                            let mut batch =
                                gpu.evaluate(&ctx, mode, rs).map_err(|e| e.to_string())?;
                            let output = batch.download(&ctx).map_err(|e| e.to_string())?;
                            stats.push((batch.stats.clone(), batch.statuses.clone()));
                            for m in output {
                                meshes.push(m.ok_or_else(|| "candidate rejected".to_string())?)
                            }
                        }
                        Ok(meshes)
                    })();
                    let total_ms = ms(t);
                    let t = Instant::now();
                    let failure = match result {
                        Ok(meshes) => {
                            if meshes == expected {
                                None
                            } else {
                                Some("exact topology/UV/position oracle mismatch".to_string())
                            }
                        }
                        Err(e) => Some(e),
                    };
                    let crosscheck_ms = ms(t);
                    let stats: Vec<_> = stats.iter().map(|(s, status)| stage(s, status)).collect();
                    rows.push(json!({"grid":grid,"branches":branches,"trial":if trial<o.warmup {trial}else{trial-o.warmup},"phase":phase(trial,o.warmup),"order_index":order_index,"condition":name,"total_ms":total_ms,"failure":failure,"oracle_setup_ms":oracle_ms,"outside_total_crosscheck_ms":crosscheck_ms,"stages":stats}));
                }
            }
        }
    }
    let mut summary = Vec::new();
    for &grid in &o.grids {
        for &branches in &o.branches {
            for name in [
                "cpu_sequential",
                "dense_batched",
                "dense_sequential",
                "shared_batched",
                "shared_sequential",
            ] {
                let subset: Vec<_> = rows
                    .iter()
                    .filter(|r| {
                        r["grid"] == grid && r["branches"] == branches && r["condition"] == name
                    })
                    .collect();
                let times = subset
                    .iter()
                    .filter(|r| r["phase"] == "measured" && r["failure"].is_null())
                    .map(|r| r["total_ms"].as_f64().unwrap())
                    .collect();
                summary.push(json!({"grid":grid,"branches":branches,"condition":name,"successful_total_ms":Distribution::new(times),"failures":subset.iter().filter(|r|!r["failure"].is_null()).count(),"eligible":subset.iter().all(|r|r["failure"].is_null())}));
            }
        }
    }
    let layout_summary:Vec<_>=o.grids.iter().map(|&grid| {let subset:Vec<_>=layout_rows.iter().filter(|r|r["grid"]==grid).collect();json!({"grid":grid,"indexed_ms":Distribution::new(subset.iter().filter(|r|r["phase"]=="measured" && r["failure"].is_null()).filter_map(|r|r["indexed"]["host_wall_ms"].as_f64()).collect()),"patched_ms":Distribution::new(subset.iter().filter(|r|r["phase"]=="measured" && r["failure"].is_null()).filter_map(|r|r["patched"]["host_wall_ms"].as_f64()).collect()),"failures":subset.iter().filter(|r|!r["failure"].is_null()).count(),"eligible":subset.iter().all(|r|r["failure"].is_null())})}).collect();
    let failed = rows
        .iter()
        .chain(&layout_rows)
        .any(|r| !r["failure"].is_null());
    let limits = ctx.device_limits();
    let manifest = json!({"build_profile":env!("MESH_BUILD_PROFILE"),"debug_assertions":cfg!(debug_assertions),"rustc":env!("MESH_BUILD_RUSTC"),"branch_shader_hash":source_hash(include_bytes!("../../../mesh-gpu/src/branch.wgsl")),"layout_shader_hash":source_hash(include_bytes!("../../../mesh-gpu/src/layout_queries.wgsl")),"workspace_dependency_pins":include_str!("../../../../Cargo.toml").lines().filter(|s|s.starts_with("wgpu =")).collect::<Vec<_>>(),"limits":{"max_buffer_size":limits.max_buffer_size,"max_storage_buffer_binding_size":limits.max_storage_buffer_binding_size,"max_compute_workgroups_per_dimension":limits.max_compute_workgroups_per_dimension,"max_storage_buffers_per_shader_stage":limits.max_storage_buffers_per_shader_stage},"configuration":{"grids":o.grids,"branches":o.branches,"trials":o.trials,"warmup":o.warmup,"seed":o.seed,"patch_size":o.patch_size}});
    let report = json!({"manifest":manifest,"failed":failed,"schema":1,"patch_size":o.patch_size,"seed":o.seed,"warmup":o.warmup,"adapter":format!("{:?}",ctx.adapter_info()),"context_setup_ms":context_ms,"setup":setups,"trials":rows,"summary":summary,"layout_trials":layout_rows,"layout_summary":layout_summary,"scope":"single-thread CPU only; CPU parallel unmeasured; totals exclude immutable setup and independent oracle; no shader timestamps; bytes are buffer allocation sizes, not driver/device peak; dense copies faces, both modes share immutable base positions"});
    let text = serde_json::to_string_pretty(&report)?;
    if let Some(path) = o.output {
        std::fs::write(path, text)?;
    } else {
        println!("{text}");
    }
    if failed {
        return Err("benchmark failures recorded in report".into());
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_parser() {
        assert!(Options::parse(["--branches", "256"].map(str::to_string)).is_err());
        assert!(Options::parse(["--trials", "0"].map(str::to_string)).is_err());
        assert!(Options::parse(["--grids", "16", "--branches", "128"].map(str::to_string)).is_ok());
    }
    #[test]
    fn maximum_seed_has_bounded_query_indices() {
        for i in 0..1024 {
            assert!(query_index(u64::MAX, i, 197_120) < 197_120);
        }
        assert_eq!(query_index(17, 0, 100), 17);
    }
    #[test]
    fn manifest_and_phases() {
        assert_eq!(source_hash(b"hello"), "fnv1a64:a430d84680aabd0b");
        assert_eq!(phase(0, 1), "warmup");
        assert_eq!(phase(1, 1), "measured");
        assert!(!env!("MESH_BUILD_RUSTC").is_empty());
    }
    #[test]
    fn deterministic_order() {
        let mut a = vec![0, 1, 2, 3, 4];
        let mut b = a.clone();
        shuffle(&mut a, &mut 19);
        shuffle(&mut b, &mut 19);
        assert_eq!(a, b);
    }
}
