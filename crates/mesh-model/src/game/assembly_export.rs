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
/// Validates and exports assembly output. Each part mesh is emitted once. Global
/// pivot must be zero; part pivots have already been baked into local meshes.
pub fn glb(output: &assembly::Output, options: &export::Options) -> Result<Vec<u8>, ModelError> {
    assembly::validate_output(output)?;
    glb_validated(output, options)
}
/// Only reached after a public export entry point has validated this immutable
/// output, including every part's complete mesh and placed-position checks.
fn glb_validated(
    output: &assembly::Output,
    options: &export::Options,
) -> Result<Vec<u8>, ModelError> {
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
        let bytes = export::glb_validated(&part.mesh, options)?;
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
            for key in ["normalTexture", "occlusionTexture"] {
                if let Some(info) = m.get_mut(key) {
                    offset(info, "index", texture_base);
                }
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

/// Convert a proper row-major rotation matrix to glTF XYZW quaternion.
fn quaternion(frame: &assembly::Frame) -> [f32; 4] {
    let r = frame.rotation;
    let trace = r[0][0] + r[1][1] + r[2][2];
    let q = if trace > 0. {
        let s = (trace + 1.).sqrt() * 2.;
        [
            (r[2][1] - r[1][2]) / s,
            (r[0][2] - r[2][0]) / s,
            (r[1][0] - r[0][1]) / s,
            0.25 * s,
        ]
    } else if r[0][0] > r[1][1] && r[0][0] > r[2][2] {
        let s = (1. + r[0][0] - r[1][1] - r[2][2]).max(0.).sqrt() * 2.;
        [
            0.25 * s,
            (r[0][1] + r[1][0]) / s,
            (r[0][2] + r[2][0]) / s,
            (r[2][1] - r[1][2]) / s,
        ]
    } else if r[1][1] > r[2][2] {
        let s = (1. + r[1][1] - r[0][0] - r[2][2]).max(0.).sqrt() * 2.;
        [
            (r[0][1] + r[1][0]) / s,
            0.25 * s,
            (r[1][2] + r[2][1]) / s,
            (r[0][2] - r[2][0]) / s,
        ]
    } else {
        let s = (1. + r[2][2] - r[0][0] - r[1][1]).max(0.).sqrt() * 2.;
        [
            (r[0][2] + r[2][0]) / s,
            (r[1][2] + r[2][1]) / s,
            0.25 * s,
            (r[1][0] - r[0][1]) / s,
        ]
    };
    let len = q.iter().map(|x| x * x).sum::<f32>().sqrt();
    q.map(|x| x / len)
}
fn trs(name: &str, frame: &assembly::Frame) -> Value {
    json!({"name":name,"translation":frame.translation,"rotation":quaternion(frame)})
}
fn child(nodes: &mut [Value], parent: usize, index: usize) {
    if nodes[parent].get("children").is_none() {
        nodes[parent]["children"] = json!([]);
    }
    nodes[parent]["children"]
        .as_array_mut()
        .unwrap()
        .push(json!(index));
}

/// Export reusable subassemblies as parent nodes with local rigid transforms.
/// Mesh buffers and attributes are shared by every occurrence of the same part.
pub fn glb_subassemblies(
    output: &crate::subassemblies::Output,
    options: &export::Options,
) -> Result<Vec<u8>, ModelError> {
    use crate::subassemblies::{self, PathSegment};
    // Local-part documents without group definitions retain the legacy wrapper.
    if output.nodes.is_empty() {
        return glb(&output.assembly, options);
    }
    subassemblies::validate_output(output)?;
    // Hierarchies permit staged groups without leaves; export retains the
    // stricter flat-assembly nonempty contract and its original diagnostic.
    if output.assembly.instances.is_empty() {
        assembly::validate_output(&output.assembly)?;
    }
    let bytes = glb_validated(&output.assembly, options)?;
    // Keep the established flat export exactly intact for an ordinary forest.
    if output
        .nodes
        .iter()
        .all(|n| n.parent.is_none() && n.instance.is_some())
    {
        return Ok(bytes);
    }
    let length = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let mut root: Value =
        serde_json::from_slice(&bytes[20..20 + length]).map_err(|e| invalid(e.to_string()))?;
    let data = &bytes[28 + length..];
    let meshes = output
        .assembly
        .parts
        .keys()
        .enumerate()
        .map(|(i, n)| (n, i))
        .collect::<BTreeMap<_, _>>();
    let mut nodes = vec![root["nodes"][0].clone()];
    nodes[0]["children"] = json!([]);
    let frame_matrix = |frame: &subassemblies::Frame64| {
        let r = frame.rotation;
        let t = frame.translation;
        json!([
            r[0][0], r[1][0], r[2][0], 0., r[0][1], r[1][1], r[2][1], 0., r[0][2], r[1][2],
            r[2][2], 0., t[0], t[1], t[2], 1.
        ])
    };
    for node in &output.nodes {
        let name = match node.path.last().unwrap() {
            PathSegment::Named { name } => name.clone(),
            PathSegment::PatternMember { pattern, index } => format!("{pattern}{index:?}"),
        };
        let mut exported = json!({"name":name,"matrix":frame_matrix(&node.local_frame),"extras":{"geometryPath":node.path,"geometrySource":node.source}});
        if let Some(instance) = &node.instance {
            let part = &output
                .assembly
                .instances
                .iter()
                .find(|i| &i.name == instance)
                .unwrap()
                .part;
            exported["mesh"] = json!(meshes[part]);
            exported["extras"]["geometryInstance"] = json!(instance);
            exported["extras"]["geometryPart"] = json!(part);
        } else {
            exported["extras"]["geometryGroup"] = json!(true);
        }
        nodes.push(exported);
    }
    for (index, node) in output.nodes.iter().enumerate() {
        let parent = node.parent.map_or(0, |p| p + 1);
        child(&mut nodes, parent, index + 1);
        for (name, frame) in &node.sockets {
            let socket = nodes.len();
            nodes.push(
                json!({"name":name,"matrix":frame_matrix(frame),"extras":{"geometrySocket":true}}),
            );
            child(&mut nodes, index + 1, socket);
        }
    }
    root["nodes"] = json!(nodes);
    let mut json = serde_json::to_vec(&root).map_err(|e| invalid(e.to_string()))?;
    while json.len() % 4 != 0 {
        json.push(b' ');
    }
    let size = u32::try_from(28 + json.len() + data.len())
        .map_err(|_| unsupported("subassembly GLB exceeds u32 length"))?;
    let mut out = Vec::new();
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
fn animation_accessor(
    root: &mut Value,
    data: &mut Vec<u8>,
    values: &[Vec<f32>],
    kind: &str,
    is_time: bool,
) -> usize {
    let start = data.len();
    for v in values {
        for x in v {
            data.extend(x.to_le_bytes());
        }
    }
    let view = root["bufferViews"].as_array().unwrap().len();
    root["bufferViews"]
        .as_array_mut()
        .unwrap()
        .push(json!({"buffer":0,"byteOffset":start,"byteLength":data.len()-start}));
    let index = root["accessors"].as_array().unwrap().len();
    let mut a = json!({"bufferView":view,"componentType":5126,"count":values.len(),"type":kind});
    if is_time {
        a["min"] = json!([values[0][0]]);
        a["max"] = json!([values.last().unwrap()[0]]);
    }
    root["accessors"].as_array_mut().unwrap().push(a);
    index
}
/// Rigid hierarchy export with animated helper nodes at hinge pivots. Each part
/// mesh is still emitted once; animation never combines matrix and TRS fields.
/// Clip playback resets untracked joints to their declared defaults. `values`
/// controls the initial scene pose before a clip is played.
pub fn glb_articulated(
    base: &assembly::Output,
    rig: &crate::articulated::Rig,
    values: &BTreeMap<String, f32>,
    options: &export::Options,
) -> Result<Vec<u8>, ModelError> {
    use crate::articulated::{self, Interpolation, JointKind};
    let posed = articulated::pose(base, rig, values)?;
    let layout = articulated::layout(base, rig)?;
    // Exported clip keys are evaluated through the same pose/collider path. This
    // validates discrete key poses, not continuous inter-instance contact.
    for clip in &rig.clips {
        let mut times = clip
            .tracks
            .iter()
            .flat_map(|t| t.keys.iter().map(|k| k.time))
            .collect::<Vec<_>>();
        times.sort_by(f32::total_cmp);
        times.dedup();
        for time in times {
            articulated::sample_clip(base, rig, &clip.name, time)?;
        }
    }

    let bytes = glb(base, options)?;
    let jl = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let mut root: Value =
        serde_json::from_slice(&bytes[20..20 + jl]).map_err(|e| invalid(e.to_string()))?;
    let mut data = bytes[28 + jl..].to_vec();
    let meshes = root["meshes"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .map(|(i, m)| (m["name"].as_str().unwrap().to_string(), i))
        .collect::<BTreeMap<_, _>>();
    let instances = base
        .instances
        .iter()
        .map(|i| (i.name.clone(), i))
        .collect::<BTreeMap<_, _>>();
    let mut nodes = vec![
        json!({"name":"assembly","rotation":[-std::f64::consts::FRAC_1_SQRT_2,0.,0.,std::f64::consts::FRAC_1_SQRT_2],"children":[]}),
    ];
    let mut instance_nodes = BTreeMap::new();
    let mut joint_nodes = BTreeMap::new();
    for link in &layout.links {
        let parent = link.parent.as_ref().map(|p| instance_nodes[p]).unwrap_or(0);
        let instance = instances[&link.instance];
        let node = if let Some(j) = &link.joint {
            let pivot = assembly::Frame {
                translation: j.pivot(),
                ..assembly::Frame::default()
            };
            let anchor = nodes.len();
            nodes.push(trs(
                &format!("{}:anchor", link.instance),
                &layout.rest[&link.instance].compose(&pivot),
            ));
            child(&mut nodes, parent, anchor);
            let motion = nodes.len();
            let value = posed.joints[&j.name].value;
            let mut n = trs(&format!("joint:{}", j.name), &j.motion(value));
            n["extras"] = json!({"geometryJoint":{"name":j.name,"definition":j}});
            nodes.push(n);
            child(&mut nodes, anchor, motion);
            joint_nodes.insert(j.name.clone(), motion);
            let node = nodes.len();
            nodes.push(trs(&link.instance, &pivot.inverse()));
            child(&mut nodes, motion, node);
            node
        } else {
            let node = nodes.len();
            nodes.push(trs(&link.instance, &layout.rest[&link.instance]));
            child(&mut nodes, parent, node);
            node
        };
        nodes[node]["mesh"] = json!(meshes[&instance.part]);
        nodes[node]["extras"] =
            json!({"geometryPart":instance.part,"pivot":base.parts[&instance.part].pivot});
        instance_nodes.insert(link.instance.clone(), node);
        for (name, frame) in &base.parts[&instance.part].sockets {
            let socket = nodes.len();
            let mut n = trs(name, frame);
            n["extras"] = json!({"geometrySocket":true});
            nodes.push(n);
            child(&mut nodes, node, socket);
        }
    }
    root["nodes"] = json!(nodes);
    let mut animations = vec![];
    for clip in &rig.clips {
        let mut samplers = vec![];
        let mut channels = vec![];
        for (name, joint) in &layout.joints {
            let track = clip.tracks.iter().find(|t| &t.joint == name);
            let times = track
                .map(|t| t.keys.iter().map(|k| vec![k.time]).collect::<Vec<_>>())
                .unwrap_or_else(|| vec![vec![0.]]);
            let vals = track
                .map(|t| t.keys.iter().map(|k| k.value).collect::<Vec<_>>())
                .unwrap_or_else(|| vec![joint.default]);
            let output = vals
                .iter()
                .map(|v| match joint.kind {
                    JointKind::Slider { axis } => axis.map(|x| x * *v).to_vec(),
                    JointKind::Hinge { axis, .. } => {
                        let s = (*v * 0.5).sin();
                        vec![axis[0] * s, axis[1] * s, axis[2] * s, (*v * 0.5).cos()]
                    }
                })
                .collect::<Vec<_>>();
            let hinge = matches!(joint.kind, JointKind::Hinge { .. });
            let input = animation_accessor(&mut root, &mut data, &times, "SCALAR", true);
            let out = animation_accessor(
                &mut root,
                &mut data,
                &output,
                if hinge { "VEC4" } else { "VEC3" },
                false,
            );
            let sampler = samplers.len();
            samplers.push(json!({"input":input,"output":out,"interpolation":if track.is_some_and(|t|t.interpolation==Interpolation::Step){"STEP"}else{"LINEAR"}}));
            channels.push(json!({"sampler":sampler,"target":{"node":joint_nodes[name],"path":if hinge{"rotation"}else{"translation"}}}));
        }
        animations.push(json!({"name":clip.name,"samplers":samplers,"channels":channels}));
    }
    if !animations.is_empty() {
        root["animations"] = json!(animations);
    }
    root["buffers"][0]["byteLength"] = json!(data.len());
    let mut json = serde_json::to_vec(&root).map_err(|e| invalid(e.to_string()))?;
    while json.len() % 4 != 0 {
        json.push(b' ');
    }
    let size = u32::try_from(28 + json.len() + data.len())
        .map_err(|_| unsupported("articulated GLB exceeds u32 length"))?;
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
