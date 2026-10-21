use mesh_core::{Mesh, SplitRequest};
use mesh_gpu::GpuContext;
use mesh_prototype::{Distribution, Options, select};
use serde_json::{Value, json};
use std::time::Instant;
fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.
}
fn check(actual: &Mesh, expected: &Mesh) -> Result<(), String> {
    mesh_core::validate_mesh(actual).map_err(|e| e.to_string())?;
    if actual.triangles != expected.triangles
        || actual.positions.len() != expected.positions.len()
        || actual.corner_uvs.len() != expected.corner_uvs.len()
    {
        return Err("reference topology/count mismatch".into());
    }
    let a = actual
        .positions
        .iter()
        .flatten()
        .chain(actual.corner_uvs.iter().flatten().flatten());
    let b = expected
        .positions
        .iter()
        .flatten()
        .chain(expected.corner_uvs.iter().flatten().flatten());
    if a.zip(b)
        .any(|(a, b)| !a.is_finite() || (a - b).abs() > 1e-6)
    {
        return Err("reference position/UV mismatch (absolute tolerance 1e-6)".into());
    }
    Ok(())
}
fn run(
    o: &Options,
    ctx: &GpuContext,
    base: &Mesh,
    workload: &str,
    branches: usize,
) -> Result<Value, String> {
    let setup = Instant::now();
    let resident = ctx.upload(base).map_err(|e| e.to_string())?;
    let upload_ms = ms(setup);
    let oracle = Instant::now();
    let mut plans = Vec::new();
    for b in 0..branches {
        let first = select(base, o.seed.wrapping_add(b as u64), workload == "bulk");
        let mid = mesh_reference::split_edges(base, &first).map_err(|e| e.to_string())?;
        let second = if workload == "branches" {
            select(&mid, o.seed.wrapping_add(b as u64).wrapping_add(999), false)
        } else {
            vec![]
        };
        let expected = if second.is_empty() {
            mid
        } else {
            mesh_reference::split_edges(&mid, &second).map_err(|e| e.to_string())?
        };
        plans.push((first, second, expected));
    }
    let oracle_ms = ms(oracle);
    let mut cpu = Vec::new();
    let mut gpu = Vec::new();
    let mut mutation = Vec::new();
    let mut readback = Vec::new();
    let mut validation = Vec::new();
    let mut comparison = Vec::new();
    for trial in 0..o.warmup + o.iterations {
        let start = Instant::now();
        for (first, second, _) in &plans {
            let mut m = mesh_reference::split_edges(base, first).map_err(|e| e.to_string())?;
            if !second.is_empty() {
                m = mesh_reference::split_edges(&m, second).map_err(|e| e.to_string())?;
            }
            std::hint::black_box(m);
        }
        let cpu_ms = ms(start);
        let mut mutate_ms = 0.;
        let mut download_ms = 0.;
        let mut validate_ms = 0.;
        let mut compare_ms = 0.;
        let mut total_ms = 0.;
        // Hold siblings live until isolation checks complete, including two-step intermediates.
        let mut siblings = Vec::new();
        let mut intermediates = Vec::new();
        for (first, second, expected) in &plans {
            let total = Instant::now();
            let start = Instant::now();
            let mid = ctx
                .split_edges(&resident, first)
                .map_err(|e| e.to_string())?;
            let final_mesh = if second.is_empty() {
                mid
            } else {
                let out = ctx.split_edges(&mid, second).map_err(|e| e.to_string())?;
                intermediates.push(mid);
                out
            };
            mutate_ms += ms(start);
            let start = Instant::now();
            let actual = ctx.download(&final_mesh).map_err(|e| e.to_string())?;
            download_ms += ms(start);
            let start = Instant::now();
            mesh_core::validate_mesh(&actual).map_err(|e| e.to_string())?;
            validate_ms += ms(start);
            total_ms += ms(total);
            let start = Instant::now();
            check(&actual, expected)?;
            compare_ms += ms(start);
            siblings.push(final_mesh);
        }
        let isolation = Instant::now();
        let unchanged = ctx.download(&resident).map_err(|e| e.to_string())?;
        if unchanged.positions != base.positions
            || unchanged.triangles != base.triangles
            || unchanged.corner_uvs != base.corner_uvs
        {
            return Err("base changed".into());
        }
        for (s, (_, _, expected)) in siblings.iter().zip(&plans) {
            check(&ctx.download(s).map_err(|e| e.to_string())?, expected)?;
        }
        compare_ms += ms(isolation);
        if trial >= o.warmup {
            cpu.push(cpu_ms);
            gpu.push(total_ms);
            mutation.push(mutate_ms);
            readback.push(download_ms);
            validation.push(validate_ms);
            comparison.push(compare_ms);
        }
    }
    let verify = if o.verify {
        let bad = SplitRequest {
            edge: [u32::MAX, u32::MAX],
            t: 0.5,
        };
        if ctx.split_edges(&resident, &[bad]).is_ok() {
            return Err("invalid request accepted".into());
        }
        let actual = ctx.download(&resident).map_err(|e| e.to_string())?;
        if actual.positions != base.positions
            || actual.triangles != base.triangles
            || actual.corner_uvs != base.corner_uvs
        {
            return Err("invalid request modified base".into());
        }
        "passed"
    } else {
        "not_requested"
    };
    Ok(
        json!({"workload":workload,"branches":branches,"status":"passed","upload_ms":upload_ms,"oracle_ms":oracle_ms,"input":{"vertices":base.positions.len(),"triangles":base.triangles.len(),"resident_bytes":resident.resident_bytes()},"outputs":plans.iter().map(|(r,s,m)|json!({"first_requests":r.len(),"second_requests":s.len(),"vertices":m.positions.len(),"triangles":m.triangles.len()})).collect::<Vec<_>>(),"cpu_reference_split_including_internal_validation":Distribution::new(cpu),"gpu_split_download_validation":Distribution::new(gpu),"gpu_split_host_wall":Distribution::new(mutation),"gpu_download_host_wall":Distribution::new(readback),"cpu_output_validation":Distribution::new(validation),"oracle_comparison_and_isolation":Distribution::new(comparison),"invalid_request_base_unchanged":verify,"candidate_memory_note":"Full independent snapshots, all final siblings and dependent intermediates held live; no shared patch storage. Resident bytes exclude staging, requests, allocator and driver overhead.","transferred_bytes":null}),
    )
}
fn fixture_hash(m: &Mesh) -> String {
    fnv1a64(
        m.positions
            .iter()
            .flatten()
            .flat_map(|f| f.to_bits().to_le_bytes())
            .chain(m.triangles.iter().flatten().flat_map(|i| i.to_le_bytes()))
            .chain(
                m.corner_uvs
                    .iter()
                    .flatten()
                    .flatten()
                    .flat_map(|f| f.to_bits().to_le_bytes()),
            ),
    )
}

fn fnv1a64(bytes: impl IntoIterator<Item = u8>) -> String {
    let mut h = 14695981039346656037u64;
    for b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(1099511628211);
    }
    format!("{h:016x}")
}
fn main() {
    if let Err(e) = entry() {
        eprintln!("mesh-prototype: {e}");
        std::process::exit(1)
    }
}
fn entry() -> Result<(), String> {
    let o = Options::parse(std::env::args().skip(1))?;
    let setup = Instant::now();
    let ctx = GpuContext::new().map_err(|e| e.to_string())?;
    let device_setup_ms = ms(setup);
    let base = mesh_reference::try_grid(o.grid, o.grid).map_err(|e| e.to_string())?;
    mesh_core::validate_mesh(&base).map_err(|e| e.to_string())?;
    let mut results = Vec::new();
    for w in ["local", "bulk", "branches"] {
        if o.workload != "all" && o.workload != w {
            continue;
        }
        let counts = if w == "branches" {
            o.branches.clone()
        } else {
            vec![1]
        };
        for n in counts {
            results.push(match run(&o, &ctx, &base, w, n) {
                Ok(v) => v,
                Err(e) => json!({"workload":w,"branches":n,"status":"failed","error":e}),
            });
        }
    }
    let failed = results.iter().any(|r| r["status"] == "failed");
    let limits = ctx.device_limits();
    let report = json!({
        "schema_version": 1,
        "build": {
            "package_version": env!("CARGO_PKG_VERSION"),
            "profile": if cfg!(debug_assertions) { "debug" } else { "release" },
            "rustc": std::process::Command::new("rustc").arg("--version").output().ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned()),
            "fixture_fnv1a64": fixture_hash(&base),
            "shader_fnv1a64": fnv1a64(mesh_gpu::SPLIT_SHADER_SOURCE.bytes()),
        },
        "adapter": format!("{:?}", ctx.adapter_info()),
        "device_limits": {
            "max_buffer_size": limits.max_buffer_size,
            "max_storage_buffer_binding_size": limits.max_storage_buffer_binding_size,
            "max_storage_buffers_per_shader_stage": limits.max_storage_buffers_per_shader_stage,
            "max_compute_workgroups_per_dimension": limits.max_compute_workgroups_per_dimension,
            "max_compute_invocations_per_workgroup": limits.max_compute_invocations_per_workgroup,
        },
        "device_setup_ms": device_setup_ms,
        "seed": o.seed,
        "grid_cells_per_side": o.grid,
        "precision": "f32; represented fixture inputs; absolute reference tolerance 1e-6; exact base arrays",
        "warmup_trials_discarded": o.warmup,
        "measured_trials": o.iterations,
        "timing_policy": "Host wall time; split status synchronization and download waits included. GPU total sums split+download+CPU validation across sequential branches; CPU reference includes internal input/output validation, GPU only output CPU full validation (different implementation overhead), excludes oracle and isolation checks. No GPU timestamp queries.",
        "capabilities": {
            "triangle_edge_split": true,
            "dependent_resident_edits": true,
            "cpu_full_validation": true,
            "patch_storage": false,
            "edge_flip": false,
            "polygon_face_split": false,
            "gpu_full_validation": false,
            "cpu_exact_orientation": true,
            "certified_gpu_predicates": false,
            "parallel_branch_scheduling": false,
            "full_M0_M1": false,
        },
        "results": results,
    });
    let text = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?;
    if let Some(path) = o.output {
        std::fs::write(&path, &text).map_err(|e| format!("cannot write {path}: {e}"))?;
    }
    println!("{text}");
    if failed {
        return Err("one or more workloads failed; see JSON report".into());
    }
    Ok(())
}
