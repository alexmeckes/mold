//! Model-only diagnostic over an exact cage and resolved operations; no native replay.
//! Optional second argument writes decoded rows, and a successful fair result beside it.
//! Optional third argument exports exactly one full-component Catmull–Clark pass after fairing.
use mesh_model::{Operation, precise};
use std::time::Instant;

fn failure(phase: &str, start: Instant, error: impl std::fmt::Display) {
    println!(
        "{}",
        serde_json::json!({"accepted":false,"phase":phase,"executor":"cpu_reference","published":false,"elapsed_seconds":start.elapsed().as_secs_f64(),"error":error.to_string()})
    );
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let input = args.next().ok_or("expected operations.json path")?;
    let output = args.next();
    let cc1_output = args.next();
    let config: serde_json::Value = serde_json::from_reader(std::fs::File::open(input)?)?;
    let source: precise::PreciseMeshV1 = serde_json::from_reader(std::fs::File::open(
        config["source_path"]
            .as_str()
            .ok_or("source_path missing")?,
    )?)?;
    let rows: Operation = serde_json::from_value(config["row_operation"].clone())?;
    let mut fair: Operation = serde_json::from_value(config["fair_operation"].clone())?;
    let start = Instant::now();
    let rows_plan = match precise::plan(&source, &rows) {
        Ok(plan) => plan,
        Err(error) => {
            failure("rows_plan", start, error);
            return Ok(());
        }
    };
    let start = Instant::now();
    let mesh = match precise::execute_reference(&rows_plan) {
        Ok(mesh) => mesh,
        Err(error) => {
            failure("rows_decode", start, error);
            return Ok(());
        }
    };
    if let Some(path) = &output {
        serde_json::to_writer(std::fs::File::create(path)?, &mesh)?;
    }
    let role = config["fair_pins_from_row_vertex_role"]
        .as_str()
        .ok_or("pins role missing")?;
    let Operation::SubdivisionConstrainedFair {
        faces,
        pins,
        params,
    } = &mut fair
    else {
        return Err("expected fairing operation".into());
    };
    *pins = rows_plan
        .vertex_roles
        .get(role)
        .ok_or("missing row controls role")?
        .clone();
    let start = Instant::now();
    let (plan, report) = match precise::fairing::build_with_report(&mesh, faces, pins, params) {
        Ok(result) => result,
        Err(error) => {
            failure("fair_plan", start, error);
            return Ok(());
        }
    };
    let start = Instant::now();
    let decoded = match precise::execute_reference(&plan) {
        Ok(mesh) => mesh,
        Err(error) => {
            failure("fair_decode", start, error);
            return Ok(());
        }
    };
    let fair_decode_seconds = start.elapsed().as_secs_f64();
    let fair_output = if let Some(path) = output {
        let path = format!("{path}.fair.json");
        serde_json::to_writer(std::fs::File::create(&path)?, &decoded)?;
        Some(path)
    } else {
        None
    };
    if let Some(path) = cc1_output {
        let start = Instant::now();
        let operation = Operation::Subdivide {
            faces: decoded.faces.keys().copied().collect(),
        };
        let plan = match precise::plan(&decoded, &operation) {
            Ok(plan) => plan,
            Err(error) => {
                failure("cc1_plan", start, error);
                return Ok(());
            }
        };
        let start = Instant::now();
        let refined = match precise::execute_reference(&plan) {
            Ok(mesh) => mesh,
            Err(error) => {
                failure("cc1_decode", start, error);
                return Ok(());
            }
        };
        serde_json::to_writer(std::fs::File::create(&path)?, &refined)?;
        println!(
            "{}",
            serde_json::json!({"accepted":true,"phase":"cc1_decode","subdivision_levels":1,"executor":"cpu_reference","published":false,"elapsed_seconds":start.elapsed().as_secs_f64(),"decoded_output":path,"decoded_vertices":refined.vertices.len()})
        );
    }
    println!(
        "{}",
        serde_json::json!({"accepted":true,"phase":"fair_decode","executor":"cpu_reference","published":false,"elapsed_seconds":fair_decode_seconds,"report":report,"decoded_vertices":decoded.vertices.len(),"decoded_output":fair_output})
    );
    Ok(())
}
