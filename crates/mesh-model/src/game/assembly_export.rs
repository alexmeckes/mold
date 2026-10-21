//! Named glTF nodes, reusable part meshes, and socket transforms.
use super::*;
use crate::assembly;
use serde_json::{Value, json};
fn matrix(frame: &assembly::Frame) -> Value {
    let r = frame.rotation;
    let t = frame.translation;
    json!([
        r[0][0], r[1][0], r[2][0], 0., r[0][1], r[1][1], r[2][1], 0., r[0][2], r[1][2], r[2][2],
        0., t[0], t[1], t[2], 1.
    ])
}
fn offset(v: &mut Value, k: &str, base: usize) {
    if let Some(i) = v.get(k).and_then(Value::as_u64) {
        v[k] = json!(i + base as u64);
    }
}
/// Exports prevalidated assembly output. Each part mesh is emitted once. Global
/// pivot must be zero; part pivots have already been baked into local meshes.
pub fn glb(output: &assembly::Output, options: &export::Options) -> Result<Vec<u8>, ModelError> {
    assembly::validate_output(output)?;
    if options.pivot != [0.; 3] {
        return Err(invalid(
            "assembly export uses part pivots; global pivot must be zero",
        ));
    }
    if output.parts.is_empty() || output.parts.len() > 4096 || output.instances.len() > 65536 {
        return Err(invalid(
            "assembly export requires 1..4096 parts and <=65536 instances",
        ));
    }
    let (mut data, mut views, mut accessors, mut materials, mut images, mut textures, mut meshes) =
        (vec![], vec![], vec![], vec![], vec![], vec![], vec![]);
    let mut part_indices = BTreeMap::new();
    for (name, part) in &output.parts {
        let bytes = export::glb(&part.mesh, options)?;
        let jl = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
        let mut source: Value =
            serde_json::from_slice(&bytes[20..20 + jl]).map_err(|e| invalid(e.to_string()))?;
        let bin = 28 + jl;
        let data_base = data.len();
        let view_base = views.len();
        let accessor_base = accessors.len();
        let material_base = materials.len();
        let image_base = images.len();
        let texture_base = textures.len();
        data.extend_from_slice(&bytes[bin..]);
        for mut view in source["bufferViews"].as_array_mut().unwrap().drain(..) {
            offset(&mut view, "byteOffset", data_base);
            views.push(view);
        }
        for mut a in source["accessors"].as_array_mut().unwrap().drain(..) {
            offset(&mut a, "bufferView", view_base);
            accessors.push(a);
        }
        if let Some(values) = source["images"].as_array_mut() {
            images.append(values);
        }
        if let Some(values) = source["textures"].as_array_mut() {
            for mut t in values.drain(..) {
                offset(&mut t, "source", image_base);
                textures.push(t);
            }
        }
        for mut m in source["materials"].as_array_mut().unwrap().drain(..) {
            for key in ["baseColorTexture", "metallicRoughnessTexture"] {
                if let Some(info) = m["pbrMetallicRoughness"].get_mut(key) {
                    offset(info, "index", texture_base);
                }
            }
            if let Some(info) = m.get_mut("normalTexture") {
                offset(info, "index", texture_base);
            }
            materials.push(m);
        }
        let mut mesh = source["meshes"][0].take();
        mesh["name"] = json!(name);
        for primitive in mesh["primitives"].as_array_mut().unwrap() {
            offset(primitive, "material", material_base);
            for value in primitive["attributes"]
                .as_object_mut()
                .unwrap()
                .values_mut()
            {
                *value = json!(value.as_u64().unwrap() + accessor_base as u64);
            }
        }
        part_indices.insert(name, meshes.len());
        meshes.push(mesh);
    }
    let mut nodes = vec![
        json!({"name":"assembly","rotation":[-std::f64::consts::FRAC_1_SQRT_2,0.,0.,std::f64::consts::FRAC_1_SQRT_2],"children":[]}),
    ];
    let mut roots = vec![];
    let mut names = BTreeSet::new();
    for instance in &output.instances {
        instance.frame.validate()?;
        if !names.insert(&instance.name) {
            return Err(invalid("duplicate assembly instance name"));
        }
        let part = output
            .parts
            .get(&instance.part)
            .ok_or_else(|| invalid("assembly instance references missing part"))?;
        let node = nodes.len();
        roots.push(node);
        nodes.push(json!({"name":instance.name,"mesh":part_indices[&instance.part],"matrix":matrix(&instance.frame)}));
        let mut children = vec![];
        for (name, frame) in &part.sockets {
            frame.validate()?;
            children.push(nodes.len());
            nodes
                .push(json!({"name":name,"matrix":matrix(frame),"extras":{"geometrySocket":true}}));
        }
        if !children.is_empty() {
            nodes[node]["children"] = json!(children);
        }
    }
    nodes[0]["children"] = json!(roots);
    let mut root = json!({"asset":{"version":"2.0","generator":"geometry assembly"},"scene":0,"scenes":[{"nodes":[0]}],"nodes":nodes,"meshes":meshes,"materials":materials,"buffers":[{"byteLength":data.len()}],"bufferViews":views,"accessors":accessors});
    if !images.is_empty() {
        root["images"] = json!(images);
        root["textures"] = json!(textures);
    }
    let mut json = serde_json::to_vec(&root).map_err(|e| invalid(e.to_string()))?;
    while json.len() % 4 != 0 {
        json.push(b' ');
    }
    let size = u32::try_from(28 + json.len() + data.len())
        .map_err(|_| unsupported("assembly GLB exceeds u32 length"))?;
    let mut out = vec![];
    out.extend(b"glTF");
    out.extend(2u32.to_le_bytes());
    out.extend(size.to_le_bytes());
    out.extend((json.len() as u32).to_le_bytes());
    out.extend(0x4e4f534au32.to_le_bytes());
    out.extend(json);
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(0x004e4942u32.to_le_bytes());
    out.extend(data);
    Ok(out)
}
