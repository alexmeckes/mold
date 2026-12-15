//! Isolated resident-executor samples on a preplanned real polygon mesh.
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::{Operation, PolyMesh};
use serde_json::json;
use std::{error::Error, fs, time::Instant};

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let input = args.next().ok_or("expected source mesh")?;
    let output = args.next().ok_or("expected output mesh")?;
    let rounds: usize = args.next().ok_or("expected count")?.parse()?;
    let source: PolyMesh = serde_json::from_slice(&fs::read(input)?)?;
    let plan = mesh_model::plan(
        &source,
        &Operation::SetMaterial {
            faces: source.faces.keys().copied().collect(),
            material: 71,
        },
    )?;
    let ctx = GpuContext::new()?;
    let gpu = GpuModelExecutor::new(&ctx)?;
    let oracle = serde_json::to_vec(&mesh_model::evaluate_reference(&plan)?)?;
    let mut samples = Vec::new();
    for index in 0..=rounds {
        let now = Instant::now();
        let cpu = mesh_model::evaluate_reference(&plan)?;
        let cpu_ms = now.elapsed().as_secs_f64() * 1000.;
        let start = Instant::now();
        let candidate = gpu.evaluate(&ctx, &plan)?;
        let finish_start = Instant::now();
        let snapshot = candidate.finish(&ctx)?;
        let stop = Instant::now();
        let enqueue_ms = (finish_start - start).as_secs_f64() * 1000.;
        let finish_ms = (stop - finish_start).as_secs_f64() * 1000.;
        if serde_json::to_vec(&cpu)? != oracle || serde_json::to_vec(snapshot.mesh())? != oracle {
            return Err("complete serialized GPU/CPU mesh differs from CPU oracle".into());
        }
        if index > 0 {
            samples.push(
                json!({"prepare_and_dispatch_ms":enqueue_ms,"finish_ms":finish_ms,
                "device_workflow_ms":enqueue_ms+finish_ms,"cpu_reference_ms":cpu_ms,
                "actual_readback_bytes":snapshot.stats().geometry_readback_bytes}),
            );
        }
    }
    fs::write(output, &oracle)?;
    println!(
        "{}",
        json!({"adapter":ctx.adapter_info().name,"backend":format!("{:?}",ctx.adapter_info().backend),
        "source_vertices":source.vertices.len(),"source_faces":source.faces.len(),"samples":samples,
        "mesh_bytes":oracle.len()})
    );
    Ok(())
}
