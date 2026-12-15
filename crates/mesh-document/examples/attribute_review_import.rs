//! Lossless ordinary checkpoint intake for the bounded attribute review driver.
//! Does not reduce, repair, or otherwise modify the supplied mesh.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    if args.len() != 2 {
        return Err("usage: attribute_review_import INPUT_POLYMESH_JSON NEW_CHECKPOINT".into());
    }
    if std::path::Path::new(&args[1]).exists() {
        return Err("refusing to overwrite a checkpoint".into());
    }
    let mesh: mesh_model::PolyMesh = serde_json::from_slice(&std::fs::read(&args[0])?)?;
    mesh_document::Document::new(mesh)?.save(&args[1])?;
    Ok(())
}
