//! Model-only diagnostic: resolved snapshot IDs never become authored dependencies.
use mesh_model::{Operation, precise};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let config: serde_json::Value = serde_json::from_reader(std::fs::File::open(
        args.next().ok_or("config path required")?,
    )?)?;
    let source: precise::PreciseMeshV1 = serde_json::from_reader(std::fs::File::open(
        config["source_path"]
            .as_str()
            .ok_or("source_path required")?,
    )?)?;
    let operation: Operation = serde_json::from_value(config["operation"].clone())?;
    if let Some(path) = config["influence_path"].as_str() {
        let input: serde_json::Value = serde_json::from_reader(std::fs::File::open(path)?)?;
        let faces: Vec<mesh_model::FaceId> = serde_json::from_value(input["domain_faces"].clone())?;
        let pins: Vec<mesh_model::VertexId> = serde_json::from_value(input["pins"].clone())?;
        let mut reports = Vec::new();
        for batch in input["authored_sample_batches"]
            .as_array()
            .ok_or("sample batches required")?
        {
            let samples: Vec<mesh_model::subdivision_constraint::Position> =
                serde_json::from_value(batch.clone())?;
            reports.push(precise::influence::inspect(
                &source, &faces, &pins, &samples,
            )?);
        }
        let witnesses: Vec<mesh_model::subdivision_constraint::Position> =
            serde_json::from_value(input["frozen_witness_samples"].clone())?;
        reports.push(precise::influence::inspect(
            &source, &faces, &pins, &witnesses,
        )?);
        if let Some(output) = config["influence_output"].as_str() {
            serde_json::to_writer(std::fs::File::create(output)?, &reports)?;
        }
        if config["influence_only"].as_bool() == Some(true) {
            println!(
                "{}",
                serde_json::json!({"accepted":true,"phase":"influence_only","executor":"cpu_reference","published":false})
            );
            return Ok(());
        }
    }
    let plan = match precise::plan(&source, &operation) {
        Ok(value) => value,
        Err(error) => {
            println!(
                "{}",
                serde_json::json!({"accepted":false,"phase":"plan","error":error.to_string(),"executor":"cpu_reference","published":false})
            );
            return Ok(());
        }
    };
    let result = match precise::execute_reference(&plan) {
        Ok(value) => value,
        Err(error) => {
            println!(
                "{}",
                serde_json::json!({"accepted":false,"phase":"decode","error":error.to_string(),"executor":"cpu_reference","published":false})
            );
            return Ok(());
        }
    };
    if let Some(path) = args.next() {
        serde_json::to_writer(std::fs::File::create(path)?, &result)?;
    }
    if let Some(path) = args.next() {
        let faces = result.faces.keys().copied().collect();
        let subdivided =
            precise::execute_reference(&precise::plan(&result, &Operation::Subdivide { faces })?)?;
        serde_json::to_writer(std::fs::File::create(path)?, &subdivided)?;
    }
    println!(
        "{}",
        serde_json::json!({"accepted":true,"executor":"cpu_reference","published":false})
    );
    Ok(())
}
