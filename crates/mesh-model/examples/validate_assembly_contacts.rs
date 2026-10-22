//! Offline sampled inter-instance surface contact check. Explicitly excludes
//! continuous-time clearance and minimum-distance/solid-containment guarantees.
use mesh_model::{assembly::Frame, *};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn assembly(mut v: &Value) -> Result<&Value> {
    for _ in 0..6 {
        if v.get("parts").is_some() && v.get("instances").is_some() {
            return Ok(v);
        }
        let next = ["assembly", "pose", "posed", "result"]
            .into_iter()
            .find_map(|k| v.get(k))
            .ok_or("Expected resolved assembly or pose JSON")?;
        v = next;
    }
    Err("Too many pose wrapper levels".into())
}
fn alloc(m: &mut PolyMesh) -> u64 {
    let id = m.next_id;
    m.next_id += 1;
    id
}
fn sample(value: &Value, requested: &BTreeSet<String>) -> Result<Value> {
    let a = assembly(value)?;
    let parts = a["parts"]
        .as_object()
        .ok_or("Assembly parts must be an object")?;
    let instances = a["instances"]
        .as_array()
        .ok_or("Assembly instances must be an array")?;
    let mut merged = PolyMesh::default();
    let mut owners = BTreeMap::<FaceId, (String, FaceId)>::new();
    let mut found = BTreeSet::new();
    let mut self_errors = vec![];
    for i in instances {
        let name = i["name"].as_str().ok_or("Instance name missing")?;
        if !requested.contains(name) {
            continue;
        }
        if !found.insert(name.to_string()) {
            return Err("Duplicate requested instance".into());
        }
        let part = i["part"].as_str().ok_or("Part name missing")?;
        let p = parts.get(part).ok_or("Missing instance part")?;
        let mut m: PolyMesh = serde_json::from_value(p["mesh"].clone())?;
        let frame: Frame = serde_json::from_value(i["frame"].clone())?;
        frame.validate()?;
        validate(&m)?;
        for point in m.vertices.values_mut() {
            *point = frame.transform_point(*point);
        }
        if let Err(e) = validate(&m) {
            self_errors.push(json!({"instance":name,"error":e.to_string()}));
        }
        let mut vertices = BTreeMap::new();
        for (old, p) in &m.vertices {
            let id = VertexId(alloc(&mut merged));
            vertices.insert(*old, id);
            merged.vertices.insert(id, *p);
        }
        for (old, f) in &m.faces {
            let id = FaceId(alloc(&mut merged));
            let mut f = f.clone();
            f.vertices = f.vertices.iter().map(|v| vertices[v]).collect();
            merged.faces.insert(id, f);
            owners.insert(id, (name.to_string(), *old));
            if let Some(v) = m.game_attributes.uv1.get(old) {
                merged.game_attributes.uv1.insert(id, v.clone());
            }
            if let Some(v) = m.game_attributes.colors.get(old) {
                merged.game_attributes.colors.insert(id, v.clone());
            }
        }
        for e in m.edges.values() {
            let id = EdgeId(alloc(&mut merged));
            let mut e = e.clone();
            e.vertices = e.vertices.map(|v| vertices[&v]);
            merged.edges.insert(id, e);
        }
    }
    if &found != requested {
        return Err(format!(
            "Missing requested instances: {:?}",
            requested.difference(&found).collect::<Vec<_>>()
        )
        .into());
    }
    validate_topology(&merged)?;
    if !self_errors.is_empty() {
        return Ok(
            json!({"time":value.get("time"),"passed":false,"part_errors":self_errors,"contacts":[],"cross_part_check_completed":false}),
        );
    }
    let diagnostics = spatial::check_intersections(&merged)?;
    let contacts=diagnostics.into_iter().filter(|d|owners[&d.faces[0]].0!=owners[&d.faces[1]].0).map(|d|json!({"instances":[owners[&d.faces[0]].0,owners[&d.faces[1]].0],"source_faces":[owners[&d.faces[0]].1,owners[&d.faces[1]].1],"diagnostic":d})).collect::<Vec<_>>();
    Ok(
        json!({"time":value.get("time"),"passed":contacts.is_empty(),"instances":found,"contacts":contacts,"cross_part_check_completed":true,"diagnostics_cap":64}),
    )
}
fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let path=args.next().ok_or("usage: validate_assembly_contacts POSES.json [INSTANCE ...] (default shell visor brow_trim)")?;
    let names = args.collect::<Vec<_>>();
    let requested = if names.is_empty() {
        ["shell", "visor", "brow_trim"]
            .into_iter()
            .map(str::to_string)
            .collect()
    } else {
        names.into_iter().collect()
    };
    let input: Value = serde_json::from_slice(&std::fs::read(path)?)?;
    let rows = input
        .get("poses")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| vec![input]);
    if rows.is_empty() || rows.len() > 128 {
        return Err("Expected 1..128 sampled poses".into());
    }
    let reports = rows
        .iter()
        .map(|v| sample(v, &requested))
        .collect::<Result<Vec<_>>>()?;
    let passed = reports.iter().all(|r| r["passed"] == true);
    println!(
        "{}",
        serde_json::to_string_pretty(
            &json!({"passed":passed,"sample_count":reports.len(),"instances":requested,"samples":reports,"claim":"Exact represented-f32 surface contacts at supplied poses only; no continuous-time, minimum-separation or solid-containment guarantee"})
        )?
    );
    if !passed {
        std::process::exit(1);
    }
    Ok(())
}
