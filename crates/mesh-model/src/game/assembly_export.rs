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
    glb_validated_with_part_materials_and_textures(
        output,
        options,
        &BTreeMap::new(),
        &BTreeMap::new(),
    )
}
/// Validates and exports assembly output with optional per-part PBR material tables.
pub fn glb_with_part_materials(
    output: &assembly::Output,
    options: &export::Options,
    part_materials: &BTreeMap<String, BTreeMap<u32, export::Material>>,
) -> Result<Vec<u8>, ModelError> {
    assembly::validate_output(output)?;
    glb_validated_with_part_materials_and_textures(
        output,
        options,
        part_materials,
        &BTreeMap::new(),
    )
}
/// Validates and exports assembly output with optional per-part PBR material tables
/// and embedded PNG texture maps (embedding PNG bytes into the GLB binary chunk with
/// re-indexed `bufferView` offsets).
pub fn glb_with_part_materials_and_textures(
    output: &assembly::Output,
    options: &export::Options,
    part_materials: &BTreeMap<String, BTreeMap<u32, export::Material>>,
    part_textures: &BTreeMap<String, BTreeMap<String, Vec<u8>>>,
) -> Result<Vec<u8>, ModelError> {
    assembly::validate_output(output)?;
    glb_validated_with_part_materials_and_textures(output, options, part_materials, part_textures)
}
fn glb_validated(
    output: &assembly::Output,
    options: &export::Options,
) -> Result<Vec<u8>, ModelError> {
    glb_validated_with_part_materials_and_textures(
        output,
        options,
        &BTreeMap::new(),
        &BTreeMap::new(),
    )
}
/// Only reached after a public export entry point has validated this immutable
/// output, including every part's complete mesh and placed-position checks.
fn glb_validated_with_part_materials_and_textures(
    output: &assembly::Output,
    options: &export::Options,
    part_materials: &BTreeMap<String, BTreeMap<u32, export::Material>>,
    part_textures: &BTreeMap<String, BTreeMap<String, Vec<u8>>>,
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
    let mut extensions_used = BTreeSet::<String>::new();
    let mut part_indices = BTreeMap::new();
    for (name, part) in &output.parts {
        let part_opts;
        let effective_opts = if let Some(mats) = part_materials.get(name) {
            part_opts = export::Options {
                materials: mats.clone(),
                pivot: [0.0; 3],
            };
            &part_opts
        } else {
            options
        };
        let bytes = if let Some(texs) = part_textures.get(name)
            && !texs.is_empty()
        {
            export::glb_with_textures(&part.mesh, effective_opts, texs)?
        } else {
            export::glb_validated(&part.mesh, effective_opts)?
        };
        let jl = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
        let mut source: Value =
            serde_json::from_slice(&bytes[20..20 + jl]).map_err(|e| invalid(e.to_string()))?;
        if let Some(exts) = source.get("extensionsUsed").and_then(Value::as_array) {
            for ext in exts.iter().filter_map(Value::as_str) {
                extensions_used.insert(ext.to_owned());
            }
        }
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
            for mut img in values.drain(..) {
                offset(&mut img, "bufferView", view_base);
                images.push(img);
            }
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
            for key in ["normalTexture", "occlusionTexture", "emissiveTexture"] {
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
    if !extensions_used.is_empty() {
        root["extensionsUsed"] = json!(extensions_used.into_iter().collect::<Vec<_>>());
    }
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

/// Configuration for baking a multi-part assembly into one single-draw-call GLB
/// with a shared UV0 texture atlas and one 4-map PBR material (`albedo`, `mr`,
/// `normal`, `ao`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct AssemblyAtlasOptions {
    pub resolution: u32,
    pub margin: f32,
    pub angle_limit_deg: f32,
    pub material_name: String,
    pub default_preset: crate::game::synth::MaterialPreset,
    pub default_top_coat: Option<crate::game::synth::TopCoatKind>,
    pub default_top_coat_amount: f32,
    pub part_presets: BTreeMap<String, crate::game::synth::MaterialSynthOptions>,
}

impl Default for AssemblyAtlasOptions {
    fn default() -> Self {
        Self {
            resolution: 256,
            margin: 0.02,
            angle_limit_deg: 45.0,
            material_name: "assembly_atlas".into(),
            default_preset: crate::game::synth::MaterialPreset::PaintedMetal,
            default_top_coat: None,
            default_top_coat_amount: 0.5,
            part_presets: BTreeMap::new(),
        }
    }
}

/// Output artifact and telemetry from [`bake_assembly_atlas`].
#[derive(Clone, Debug)]
pub struct AssemblyAtlasReport {
    pub merged_mesh: PolyMesh,
    pub material: export::Material,
    pub embedded_textures: export::EmbeddedTextures,
    pub glb_bytes: Vec<u8>,
    pub part_count: usize,
    pub instance_count: usize,
    pub total_triangles: usize,
    pub resolution: u32,
    pub uv_coverage: f32,
    pub uv_overlaps: usize,
}

fn validate_atlas_options(
    output: &assembly::Output,
    options: &AssemblyAtlasOptions,
) -> Result<(), ModelError> {
    if output.instances.is_empty() {
        return Err(invalid(
            "assembly atlas requires at least one placed instance",
        ));
    }
    if !(64..=1024).contains(&options.resolution) {
        return Err(invalid("assembly atlas resolution must be in 64..=1024"));
    }
    if !options.margin.is_finite() || !(0.0..=0.1).contains(&options.margin) {
        return Err(invalid("assembly atlas margin must be finite in 0.0..=0.1"));
    }
    if !options.angle_limit_deg.is_finite() || !(1.0..=89.0).contains(&options.angle_limit_deg) {
        return Err(invalid(
            "assembly atlas angle_limit_deg must be finite in 1.0..=89.0",
        ));
    }
    if options.material_name.is_empty()
        || options.material_name.len() > 256
        || options.material_name.chars().any(char::is_control)
    {
        return Err(invalid(
            "assembly atlas material_name must be 1..=256 non-control characters",
        ));
    }
    if !options.default_top_coat_amount.is_finite()
        || !(0.0..=1.0).contains(&options.default_top_coat_amount)
    {
        return Err(invalid(
            "assembly atlas default_top_coat_amount must be finite in 0.0..=1.0",
        ));
    }
    for part_name in options.part_presets.keys() {
        if !output.parts.contains_key(part_name) {
            return Err(invalid(format!(
                "assembly atlas part_presets references unknown part {part_name:?}"
            )));
        }
    }
    Ok(())
}

fn sanitize_atlas_prefix(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut prev_underscore = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch.to_ascii_lowercase());
            prev_underscore = false;
        } else if !prev_underscore && !out.is_empty() {
            out.push('_');
            prev_underscore = true;
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    if out.is_empty() {
        "assembly_atlas".to_owned()
    } else {
        out
    }
}

fn transform_point_f64(frame: &assembly::Frame, p: [f32; 3]) -> Result<[f32; 3], ModelError> {
    let r = frame.rotation;
    let t = frame.translation;
    let px = f64::from(p[0]);
    let py = f64::from(p[1]);
    let pz = f64::from(p[2]);
    let world = [
        (f64::from(r[0][0]) * px
            + f64::from(r[0][1]) * py
            + f64::from(r[0][2]) * pz
            + f64::from(t[0])) as f32,
        (f64::from(r[1][0]) * px
            + f64::from(r[1][1]) * py
            + f64::from(r[1][2]) * pz
            + f64::from(t[1])) as f32,
        (f64::from(r[2][0]) * px
            + f64::from(r[2][1]) * py
            + f64::from(r[2][2]) * pz
            + f64::from(t[2])) as f32,
    ];
    if world.iter().any(|x| !x.is_finite()) {
        return Err(invalid(
            "assembly atlas vertex transform produced nonfinite coordinate",
        ));
    }
    Ok(world)
}

fn extract_face_subset(mesh: &PolyMesh, faces: &[FaceId]) -> Result<PolyMesh, ModelError> {
    let mut sub_mesh = PolyMesh {
        next_id: mesh.next_id,
        ..PolyMesh::default()
    };
    let mut used_edges: BTreeSet<[VertexId; 2]> = BTreeSet::new();
    for &fid in faces {
        let face = mesh
            .faces
            .get(&fid)
            .ok_or_else(|| invalid("assembly atlas face subset references missing face"))?;
        for &vid in &face.vertices {
            let pos =
                mesh.vertices.get(&vid).copied().ok_or_else(|| {
                    invalid("assembly atlas face subset references missing vertex")
                })?;
            sub_mesh.vertices.insert(vid, pos);
        }
        face.for_each_boundary_edge(|e| {
            used_edges.insert(key(e));
        })?;
        sub_mesh.faces.insert(fid, face.clone());
    }
    for (&eid, edge) in &mesh.edges {
        if used_edges.contains(&key(edge.vertices)) {
            sub_mesh.edges.insert(eid, edge.clone());
        }
    }
    Ok(sub_mesh)
}

fn decode_rgb_png(bytes: &[u8], expected_res: u32) -> Result<Vec<u8>, ModelError> {
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder
        .read_info()
        .map_err(|e| invalid(format!("failed to decode atlas PNG header: {e}")))?;
    let info = reader.info();
    if info.width != expected_res
        || info.height != expected_res
        || info.color_type != png::ColorType::Rgb
        || info.bit_depth != png::BitDepth::Eight
    {
        return Err(invalid(
            "synthesized atlas PNG format or resolution mismatch",
        ));
    }
    let expected_len = expected_res as usize * expected_res as usize * 3;
    let buf_size = reader
        .output_buffer_size()
        .ok_or_else(|| invalid("failed to compute atlas PNG decoded buffer size"))?;
    let mut buf = vec![0u8; buf_size];
    let frame_info = reader
        .next_frame(&mut buf)
        .map_err(|e| invalid(format!("failed to decode atlas PNG pixels: {e}")))?;
    let byte_len = frame_info.buffer_size();
    if byte_len != expected_len {
        return Err(invalid(
            "synthesized atlas PNG decoded byte length mismatch",
        ));
    }
    buf.truncate(byte_len);
    Ok(buf)
}

fn encode_atlas_rgb_png(resolution: u32, rgb: &[u8]) -> Result<Vec<u8>, ModelError> {
    let mut bytes = Vec::with_capacity((rgb.len() / 4).max(256));
    {
        let mut encoder = png::Encoder::new(&mut bytes, resolution, resolution);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| invalid(format!("failed to write atlas PNG header: {e}")))?;
        writer
            .write_image_data(rgb)
            .map_err(|e| invalid(format!("failed to encode atlas PNG image: {e}")))?;
    }
    Ok(bytes)
}

fn rasterize_uv_coverage_mask(mesh: &PolyMesh, resolution: u32) -> Result<Vec<bool>, ModelError> {
    let triangulation = triangulate(mesh)?;
    let res = resolution as usize;
    let res_f = f64::from(resolution);
    let res_i = res as i64;
    let texel_coords: Vec<f64> = (0..res).map(|i| (i as f64 + 0.5) / res_f).collect();
    let mut mask = vec![false; res * res];

    for (ti, tri) in triangulation.mesh.triangles.iter().enumerate() {
        let p0 = triangulation.mesh.positions[tri[0] as usize].map(f64::from);
        let p1 = triangulation.mesh.positions[tri[1] as usize].map(f64::from);
        let p2 = triangulation.mesh.positions[tri[2] as usize].map(f64::from);
        let e1 = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
        let e2 = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
        let c = cross(e1, e2);
        let len = dot(c, c).sqrt();
        if !len.is_finite() || len <= 1e-12 {
            continue;
        }

        let uv = triangulation.mesh.corner_uvs[ti];
        let uv0 = [f64::from(uv[0][0]), f64::from(uv[0][1])];
        let uv1 = [f64::from(uv[1][0]), f64::from(uv[1][1])];
        let uv2 = [f64::from(uv[2][0]), f64::from(uv[2][1])];
        let du1 = uv1[0] - uv0[0];
        let dv1 = uv1[1] - uv0[1];
        let du2 = uv2[0] - uv0[0];
        let dv2 = uv2[1] - uv0[1];
        let denom = du1 * dv2 - dv1 * du2;
        if denom.abs() <= 1e-14 {
            continue;
        }
        let inv_denom = 1.0 / denom;

        let min_u = uv0[0].min(uv1[0]).min(uv2[0]);
        let max_u = uv0[0].max(uv1[0]).max(uv2[0]);
        let min_v = uv0[1].min(uv1[1]).min(uv2[1]);
        let max_v = uv0[1].max(uv1[1]).max(uv2[1]);
        if max_u < 0.0 || min_u > 1.0 || max_v < 0.0 || min_v > 1.0 {
            continue;
        }

        let x_min = ((min_u * res_f).floor() as i64 - 1).clamp(0, res_i - 1) as usize;
        let x_max = ((max_u * res_f).ceil() as i64 + 1).clamp(0, res_i - 1) as usize;
        let y_min = ((min_v * res_f).floor() as i64 - 1).clamp(0, res_i - 1) as usize;
        let y_max = ((max_v * res_f).ceil() as i64 + 1).clamp(0, res_i - 1) as usize;

        for (y, &pv) in texel_coords.iter().enumerate().take(y_max + 1).skip(y_min) {
            let dv = pv - uv0[1];
            let dv_du2 = dv * du2;
            let du1_dv = du1 * dv;
            let row = y * res;
            for (x, &pu) in texel_coords.iter().enumerate().take(x_max + 1).skip(x_min) {
                let idx = row + x;
                if mask[idx] {
                    continue;
                }
                let du = pu - uv0[0];
                let w1 = (du * dv2 - dv_du2) * inv_denom;
                let w2 = (du1_dv - dv1 * du) * inv_denom;
                let w0 = 1.0 - w1 - w2;
                if w0 >= -1e-4 && w1 >= -1e-4 && w2 >= -1e-4 {
                    mask[idx] = true;
                }
            }
        }
    }
    Ok(mask)
}

#[inline]
fn atlas_average_four_neighbors(
    res: usize,
    x: usize,
    y: usize,
    filled: &[bool],
    buffers: &[&[u8]; 4],
) -> Option<[[u8; 3]; 4]> {
    let y_lo = y.saturating_sub(1);
    let y_hi = (y + 1).min(res - 1);
    let x_lo = x.saturating_sub(1);
    let x_hi = (x + 1).min(res - 1);
    let mut count = 0u32;
    let mut acc = [[0u32; 3]; 4];

    for ny in y_lo..=y_hi {
        let row = ny * res;
        for nx in x_lo..=x_hi {
            if nx == x && ny == y {
                continue;
            }
            let nidx = row + nx;
            if !filled[nidx] {
                continue;
            }
            count += 1;
            let off = nidx * 3;
            for (b_acc, buf) in acc.iter_mut().zip(buffers.iter()) {
                b_acc[0] += u32::from(buf[off]);
                b_acc[1] += u32::from(buf[off + 1]);
                b_acc[2] += u32::from(buf[off + 2]);
            }
        }
    }
    if count == 0 {
        return None;
    }
    let half = count / 2;
    Some(std::array::from_fn(|i| {
        [
            ((acc[i][0] + half) / count) as u8,
            ((acc[i][1] + half) / count) as u8,
            ((acc[i][2] + half) / count) as u8,
        ]
    }))
}

fn atlas_dilate_pass0_band(
    res: usize,
    y_start: usize,
    y_end: usize,
    filled: &[bool],
    buffers: &[&[u8]; 4],
    out: &mut Vec<(usize, [[u8; 3]; 4])>,
) {
    for y in y_start..y_end {
        let row = y * res;
        for x in 0..res {
            let idx = row + x;
            if filled[idx] {
                continue;
            }
            if let Some(vals) = atlas_average_four_neighbors(res, x, y, filled, buffers) {
                out.push((idx, vals));
            }
        }
    }
}

fn atlas_dilate_four_maps_with_workers(
    res: usize,
    passes: u32,
    filled: &mut [bool],
    mut buffers: [&mut [u8]; 4],
    workers: usize,
) {
    if passes == 0 || res == 0 {
        return;
    }
    let total = res * res;
    let mut updates: Vec<(usize, [[u8; 3]; 4])> = Vec::with_capacity(res.saturating_mul(16));

    {
        let ro_filled: &[bool] = filled;
        let ro_buffers: [&[u8]; 4] = [buffers[0], buffers[1], buffers[2], buffers[3]];
        if workers <= 1 {
            atlas_dilate_pass0_band(res, 0, res, ro_filled, &ro_buffers, &mut updates);
        } else {
            let band_rows = res.div_ceil(workers);
            let band_count = res.div_ceil(band_rows);
            let (first_updates, rest_updates) = std::thread::scope(|scope| {
                let handles: Vec<_> = (1..band_count)
                    .map(|band| {
                        let y_start = band * band_rows;
                        let y_end = (y_start + band_rows).min(res);
                        scope.spawn(move || {
                            let mut local = Vec::with_capacity((y_end - y_start).saturating_mul(4));
                            atlas_dilate_pass0_band(
                                res,
                                y_start,
                                y_end,
                                ro_filled,
                                &ro_buffers,
                                &mut local,
                            );
                            local
                        })
                    })
                    .collect();
                let mut first = Vec::with_capacity(band_rows.saturating_mul(4));
                atlas_dilate_pass0_band(
                    res,
                    0,
                    band_rows.min(res),
                    ro_filled,
                    &ro_buffers,
                    &mut first,
                );
                let rest: Vec<_> = handles
                    .into_iter()
                    .map(|h| h.join().expect("atlas dilation pass0 worker panicked"))
                    .collect();
                (first, rest)
            });
            updates.extend(first_updates);
            for band_updates in rest_updates {
                updates.extend(band_updates);
            }
        }
    }
    if updates.is_empty() {
        return;
    }
    for &(idx, vals) in &updates {
        filled[idx] = true;
        let off = idx * 3;
        for (buf, px) in buffers.iter_mut().zip(vals) {
            buf[off] = px[0];
            buf[off + 1] = px[1];
            buf[off + 2] = px[2];
        }
    }
    if passes == 1 {
        return;
    }

    let mut queued = vec![false; total];
    let mut candidates = Vec::<usize>::with_capacity(updates.len().saturating_mul(2));
    for _ in 1..passes {
        candidates.clear();
        for &(idx, _) in &updates {
            let y = idx / res;
            let x = idx - y * res;
            let y_lo = y.saturating_sub(1);
            let y_hi = (y + 1).min(res - 1);
            let x_lo = x.saturating_sub(1);
            let x_hi = (x + 1).min(res - 1);
            for ny in y_lo..=y_hi {
                let row = ny * res;
                for nx in x_lo..=x_hi {
                    let nidx = row + nx;
                    if !filled[nidx] && !queued[nidx] {
                        queued[nidx] = true;
                        candidates.push(nidx);
                    }
                }
            }
        }
        if candidates.is_empty() {
            break;
        }
        for &idx in &candidates {
            queued[idx] = false;
        }
        updates.clear();
        {
            let ro_filled: &[bool] = filled;
            let ro_buffers: [&[u8]; 4] = [buffers[0], buffers[1], buffers[2], buffers[3]];
            if workers <= 1 || candidates.len() < 1024 {
                for &idx in &candidates {
                    let y = idx / res;
                    let x = idx - y * res;
                    if let Some(vals) =
                        atlas_average_four_neighbors(res, x, y, ro_filled, &ro_buffers)
                    {
                        updates.push((idx, vals));
                    }
                }
            } else {
                let chunk_size = candidates.len().div_ceil(workers);
                let mut chunks = candidates.chunks(chunk_size);
                let first_chunk = chunks.next().unwrap_or(&[]);
                let (first_updates, rest_updates) = std::thread::scope(|scope| {
                    let handles: Vec<_> = chunks
                        .map(|chunk| {
                            scope.spawn(move || {
                                let mut local = Vec::with_capacity(chunk.len());
                                for &idx in chunk {
                                    let y = idx / res;
                                    let x = idx - y * res;
                                    if let Some(vals) = atlas_average_four_neighbors(
                                        res,
                                        x,
                                        y,
                                        ro_filled,
                                        &ro_buffers,
                                    ) {
                                        local.push((idx, vals));
                                    }
                                }
                                local
                            })
                        })
                        .collect();
                    let mut first = Vec::with_capacity(first_chunk.len());
                    for &idx in first_chunk {
                        let y = idx / res;
                        let x = idx - y * res;
                        if let Some(vals) =
                            atlas_average_four_neighbors(res, x, y, ro_filled, &ro_buffers)
                        {
                            first.push((idx, vals));
                        }
                    }
                    let rest: Vec<_> = handles
                        .into_iter()
                        .map(|h| h.join().expect("atlas dilation frontier worker panicked"))
                        .collect();
                    (first, rest)
                });
                updates.extend(first_updates);
                for chunk_updates in rest_updates {
                    updates.extend(chunk_updates);
                }
            }
        }
        if updates.is_empty() {
            break;
        }
        for &(idx, vals) in &updates {
            filled[idx] = true;
            let off = idx * 3;
            for (buf, px) in buffers.iter_mut().zip(vals) {
                buf[off] = px[0];
                buf[off + 1] = px[1];
                buf[off + 2] = px[2];
            }
        }
    }
}

fn atlas_dilate_four_maps(res: usize, passes: u32, filled: &mut [bool], buffers: [&mut [u8]; 4]) {
    let workers = if res >= 128 {
        std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(res)
            .min(8)
    } else {
        1
    };
    atlas_dilate_four_maps_with_workers(res, passes, filled, buffers, workers);
}

struct SynthesizedAtlasGroup {
    albedo: Vec<u8>,
    mr: Vec<u8>,
    norm: Vec<u8>,
    ao: Vec<u8>,
    mask: Vec<bool>,
    base_maps: Option<crate::game::synth::SynthesizedMaterialMaps>,
}

fn synthesize_atlas_group(
    merged_mesh: &PolyMesh,
    group_opts: &crate::game::synth::MaterialSynthOptions,
    group_faces: &[FaceId],
    resolution: u32,
    keep_base_maps: bool,
) -> Result<SynthesizedAtlasGroup, ModelError> {
    let sub_mesh = extract_face_subset(merged_mesh, group_faces)?;
    let mut no_dilate_opts = group_opts.clone();
    no_dilate_opts.dilation_px = 0;
    let group_maps = crate::game::synth::synthesize_pbr_material(&sub_mesh, &no_dilate_opts)?;
    let albedo = decode_rgb_png(&group_maps.albedo_png, resolution)?;
    let mr = decode_rgb_png(&group_maps.metallic_roughness_png, resolution)?;
    let norm = decode_rgb_png(&group_maps.normal_png, resolution)?;
    let ao = decode_rgb_png(&group_maps.ao_png, resolution)?;
    let mask = rasterize_uv_coverage_mask(&sub_mesh, resolution)?;
    Ok(SynthesizedAtlasGroup {
        albedo,
        mr,
        norm,
        ao,
        mask,
        base_maps: keep_base_maps.then_some(group_maps),
    })
}

type AtlasSynthJob = (crate::game::synth::MaterialSynthOptions, Vec<FaceId>);

fn synthesize_atlas_chunk(
    merged_mesh: &PolyMesh,
    start_idx: usize,
    chunk: &[AtlasSynthJob],
    resolution: u32,
) -> Result<Vec<(usize, SynthesizedAtlasGroup)>, ModelError> {
    let mut local = Vec::with_capacity(chunk.len());
    for (offset, (group_opts, group_faces)) in chunk.iter().enumerate() {
        let idx = start_idx + offset;
        let group =
            synthesize_atlas_group(merged_mesh, group_opts, group_faces, resolution, idx == 0)?;
        local.push((idx, group));
    }
    Ok(local)
}

fn synthesize_atlas_groups(
    merged_mesh: &PolyMesh,
    groups: &[AtlasSynthJob],
    resolution: u32,
) -> Result<Vec<SynthesizedAtlasGroup>, ModelError> {
    let workers = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(groups.len())
        .min(8);
    if groups.len() < 2 || workers <= 1 {
        let mut out = Vec::with_capacity(groups.len());
        for (idx, (group_opts, group_faces)) in groups.iter().enumerate() {
            out.push(synthesize_atlas_group(
                merged_mesh,
                group_opts,
                group_faces,
                resolution,
                idx == 0,
            )?);
        }
        return Ok(out);
    }

    let chunk_size = groups.len().div_ceil(workers);
    let mut chunks = groups.chunks(chunk_size).enumerate();
    let Some((_, first_chunk)) = chunks.next() else {
        return Ok(Vec::new());
    };

    let (first_res, rest_results) = std::thread::scope(|scope| {
        let handles: Vec<_> = chunks
            .map(|(chunk_idx, chunk)| {
                let start_idx = chunk_idx * chunk_size;
                scope.spawn(move || {
                    synthesize_atlas_chunk(merged_mesh, start_idx, chunk, resolution)
                })
            })
            .collect();
        let first = synthesize_atlas_chunk(merged_mesh, 0, first_chunk, resolution);
        let rest: Vec<_> = handles
            .into_iter()
            .map(|h| {
                h.join()
                    .expect("assembly atlas group synthesis worker panicked")
            })
            .collect();
        (first, rest)
    });

    // Store back in exact deterministic BTreeMap key order so compositing order is unchanged.
    let mut ordered: BTreeMap<usize, SynthesizedAtlasGroup> = BTreeMap::new();
    for (idx, group) in first_res? {
        ordered.insert(idx, group);
    }
    for res in rest_results {
        for (idx, group) in res? {
            ordered.insert(idx, group);
        }
    }
    Ok(ordered.into_values().collect())
}

fn composite_atlas_band(
    start_texel: usize,
    filled_band: &mut [bool],
    bands: [&mut [u8]; 4],
    groups: &[SynthesizedAtlasGroup],
) -> usize {
    let mut band_rasterized = 0usize;
    for (local_idx, filled_slot) in filled_band.iter_mut().enumerate() {
        let global_idx = start_texel + local_idx;
        let local_off = local_idx * 3;
        if let Some(g) = groups.iter().rev().find(|g| g.mask[global_idx]) {
            *filled_slot = true;
            band_rasterized += 1;
            let global_off = global_idx * 3;
            bands[0][local_off..local_off + 3]
                .copy_from_slice(&g.albedo[global_off..global_off + 3]);
            bands[1][local_off..local_off + 3].copy_from_slice(&g.mr[global_off..global_off + 3]);
            bands[2][local_off..local_off + 3].copy_from_slice(&g.norm[global_off..global_off + 3]);
            bands[3][local_off..local_off + 3].copy_from_slice(&g.ao[global_off..global_off + 3]);
        } else {
            bands[0][local_off] = 128;
            bands[0][local_off + 1] = 128;
            bands[0][local_off + 2] = 128;
            bands[1][local_off] = 255;
            bands[1][local_off + 1] = 180;
            bands[1][local_off + 2] = 0;
            bands[2][local_off] = 128;
            bands[2][local_off + 1] = 128;
            bands[2][local_off + 2] = 255;
            bands[3][local_off] = 255;
            bands[3][local_off + 1] = 255;
            bands[3][local_off + 2] = 255;
        }
    }
    band_rasterized
}

fn composite_atlas_groups_with_workers(
    res: usize,
    filled: &mut [bool],
    buffers: [&mut [u8]; 4],
    groups: &[SynthesizedAtlasGroup],
    workers: usize,
) -> usize {
    if workers <= 1 {
        return composite_atlas_band(0, filled, buffers, groups);
    }
    let [albedo_buf, mr_buf, norm_buf, ao_buf] = buffers;
    let band_rows = res.div_ceil(workers);
    let band_texels = band_rows * res;
    let band_bytes = band_texels * 3;
    let mut bands = filled
        .chunks_mut(band_texels)
        .zip(albedo_buf.chunks_mut(band_bytes))
        .zip(mr_buf.chunks_mut(band_bytes))
        .zip(norm_buf.chunks_mut(band_bytes))
        .zip(ao_buf.chunks_mut(band_bytes))
        .enumerate();
    let Some((_, ((((first_filled, first_a), first_m), first_n), first_o))) = bands.next() else {
        return 0;
    };
    std::thread::scope(|scope| {
        let handles: Vec<_> = bands
            .map(|(band_idx, ((((f_b, a_b), m_b), n_b), o_b))| {
                let start_texel = band_idx * band_texels;
                scope.spawn(move || {
                    composite_atlas_band(start_texel, f_b, [a_b, m_b, n_b, o_b], groups)
                })
            })
            .collect();
        let mut total = composite_atlas_band(
            0,
            first_filled,
            [first_a, first_m, first_n, first_o],
            groups,
        );
        for h in handles {
            total += h.join().expect("assembly atlas composite worker panicked");
        }
        total
    })
}

fn composite_atlas_groups(
    res: usize,
    filled: &mut [bool],
    buffers: [&mut [u8]; 4],
    groups: &[SynthesizedAtlasGroup],
) -> usize {
    let workers = if res >= 128 {
        std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(res)
            .min(8)
    } else {
        1
    };
    composite_atlas_groups_with_workers(res, filled, buffers, groups, workers)
}

fn aabb_strictly_overlaps(
    lo_a: [f64; 3],
    hi_a: [f64; 3],
    lo_b: [f64; 3],
    hi_b: [f64; 3],
    eps: f64,
) -> bool {
    (0..3).all(|k| hi_a[k] > lo_b[k] + eps && hi_b[k] > lo_a[k] + eps)
}

fn triangle_plane_interval(
    tri: [[f64; 3]; 3],
    d: [f64; 3],
    dir: [f64; 3],
    eps: f64,
) -> Option<(f64, f64)> {
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    let mut any = false;
    for i in 0..3 {
        let j = (i + 1) % 3;
        if d[i].abs() <= eps {
            let t = dot(tri[i], dir);
            lo = lo.min(t);
            hi = hi.max(t);
            any = true;
        }
        if (d[i] < 0.0 && d[j] > 0.0) || (d[i] > 0.0 && d[j] < 0.0) {
            let s = d[i] / (d[i] - d[j]);
            let p = [
                tri[i][0] + (tri[j][0] - tri[i][0]) * s,
                tri[i][1] + (tri[j][1] - tri[i][1]) * s,
                tri[i][2] + (tri[j][2] - tri[i][2]) * s,
            ];
            let t = dot(p, dir);
            lo = lo.min(t);
            hi = hi.max(t);
            any = true;
        }
    }
    if any { Some((lo, hi)) } else { None }
}

fn coplanar_triangles_overlap_area(t1: [[f64; 3]; 3], t2: [[f64; 3]; 3], n: [f64; 3]) -> f64 {
    let ref_axis = if n[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let u_raw = cross(n, ref_axis);
    let u_len = dot(u_raw, u_raw).sqrt();
    if !u_len.is_finite() || u_len <= 1e-18 {
        return 0.0;
    }
    let u = [u_raw[0] / u_len, u_raw[1] / u_len, u_raw[2] / u_len];
    let v = cross(n, u);
    let origin = t1[0];
    let proj = |p: [f64; 3]| -> [f64; 2] {
        let d = [p[0] - origin[0], p[1] - origin[1], p[2] - origin[2]];
        [dot(d, u), dot(d, v)]
    };
    let mut poly: Vec<[f64; 2]> = t1.into_iter().map(proj).collect();
    let clip = t2.map(proj);
    // Ensure clip triangle is CCW in (u, v).
    let clip_area2 = (clip[1][0] - clip[0][0]) * (clip[2][1] - clip[0][1])
        - (clip[1][1] - clip[0][1]) * (clip[2][0] - clip[0][0]);
    let clip_ccw = if clip_area2 >= 0.0 {
        clip
    } else {
        [clip[0], clip[2], clip[1]]
    };

    for i in 0..3 {
        if poly.is_empty() {
            return 0.0;
        }
        let a = clip_ccw[i];
        let b = clip_ccw[(i + 1) % 3];
        let ex = b[0] - a[0];
        let ey = b[1] - a[1];
        let side = |p: [f64; 2]| ex * (p[1] - a[1]) - ey * (p[0] - a[0]);

        let mut next = Vec::with_capacity(poly.len() + 1);
        for k in 0..poly.len() {
            let cur = poly[k];
            let nxt = poly[(k + 1) % poly.len()];
            let sc = side(cur);
            let sn = side(nxt);
            if sc >= 0.0 {
                next.push(cur);
                if sn < 0.0 {
                    let t = sc / (sc - sn);
                    next.push([
                        cur[0] + (nxt[0] - cur[0]) * t,
                        cur[1] + (nxt[1] - cur[1]) * t,
                    ]);
                }
            } else if sn >= 0.0 {
                let t = sc / (sc - sn);
                next.push([
                    cur[0] + (nxt[0] - cur[0]) * t,
                    cur[1] + (nxt[1] - cur[1]) * t,
                ]);
            }
        }
        poly = next;
    }

    if poly.len() < 3 {
        return 0.0;
    }
    let mut area2 = 0.0_f64;
    for k in 0..poly.len() {
        let p0 = poly[k];
        let p1 = poly[(k + 1) % poly.len()];
        area2 += p0[0] * p1[1] - p1[0] * p0[1];
    }
    0.5 * area2.abs()
}

fn triangles_strictly_penetrate(
    t1: [[f64; 3]; 3],
    n1: [f64; 3],
    t2: [[f64; 3]; 3],
    n2: [f64; 3],
    eps: f64,
) -> bool {
    let d2 = [
        dot(
            [
                t2[0][0] - t1[0][0],
                t2[0][1] - t1[0][1],
                t2[0][2] - t1[0][2],
            ],
            n1,
        ),
        dot(
            [
                t2[1][0] - t1[0][0],
                t2[1][1] - t1[0][1],
                t2[1][2] - t1[0][2],
            ],
            n1,
        ),
        dot(
            [
                t2[2][0] - t1[0][0],
                t2[2][1] - t1[0][1],
                t2[2][2] - t1[0][2],
            ],
            n1,
        ),
    ];
    let d2_min = d2[0].min(d2[1]).min(d2[2]);
    let d2_max = d2[0].max(d2[1]).max(d2[2]);

    // Same-orientation coplanar triangles with positive 2D area overlap indicate overlapping solids
    // (whereas flush exterior mating faces have opposite outward normals, dot(n1, n2) < 0).
    if d2_min.abs() <= eps && d2_max.abs() <= eps && dot(n1, n2) > 0.999 {
        return coplanar_triangles_overlap_area(t1, t2, n1) > eps * eps;
    }

    if d2_min >= -eps || d2_max <= eps {
        return false;
    }

    let d1 = [
        dot(
            [
                t1[0][0] - t2[0][0],
                t1[0][1] - t2[0][1],
                t1[0][2] - t2[0][2],
            ],
            n2,
        ),
        dot(
            [
                t1[1][0] - t2[0][0],
                t1[1][1] - t2[0][1],
                t1[1][2] - t2[0][2],
            ],
            n2,
        ),
        dot(
            [
                t1[2][0] - t2[0][0],
                t1[2][1] - t2[0][1],
                t1[2][2] - t2[0][2],
            ],
            n2,
        ),
    ];
    let d1_min = d1[0].min(d1[1]).min(d1[2]);
    let d1_max = d1[0].max(d1[1]).max(d1[2]);
    if d1_min >= -eps || d1_max <= eps {
        return false;
    }

    let raw_dir = cross(n1, n2);
    let dir_len = dot(raw_dir, raw_dir).sqrt();
    if !dir_len.is_finite() || dir_len <= 1e-12 {
        return false;
    }
    let dir = [
        raw_dir[0] / dir_len,
        raw_dir[1] / dir_len,
        raw_dir[2] / dir_len,
    ];
    let Some((a0, a1)) = triangle_plane_interval(t1, d1, dir, eps) else {
        return false;
    };
    let Some((b0, b1)) = triangle_plane_interval(t2, d2, dir, eps) else {
        return false;
    };
    a0.max(b0) + eps < a1.min(b1)
}

fn face_unit_normal(mesh: &PolyMesh, fid: FaceId) -> Option<[f64; 3]> {
    let face = mesh.faces.get(&fid)?;
    let tris = face_triangles(mesh, face).ok()?;
    let mut sum = [0.0_f64; 3];
    for t in tris {
        let a = *mesh.vertices.get(&face.vertices[t[0]])?;
        let b = *mesh.vertices.get(&face.vertices[t[1]])?;
        let c = *mesh.vertices.get(&face.vertices[t[2]])?;
        let cr = cross(sub(b, a), sub(c, a));
        sum[0] += cr[0];
        sum[1] += cr[1];
        sum[2] += cr[2];
    }
    let len = dot(sum, sum).sqrt();
    if len.is_finite() && len > 1e-18 {
        Some([sum[0] / len, sum[1] / len, sum[2] / len])
    } else {
        None
    }
}

#[derive(Clone)]
struct InstanceTri {
    pts: [[f64; 3]; 3],
    normal: [f64; 3],
    lo: [f64; 3],
    hi: [f64; 3],
}

fn check_cross_instance_penetrations(
    merged_mesh: &PolyMesh,
    face_instance: &BTreeMap<FaceId, usize>,
    instance_count: usize,
) -> Result<(), ModelError> {
    let tri = triangulate(merged_mesh)?;
    let mut inst_tris: Vec<Vec<InstanceTri>> = vec![Vec::new(); instance_count];
    let mut inst_lo = vec![[f64::INFINITY; 3]; instance_count];
    let mut inst_hi = vec![[f64::NEG_INFINITY; 3]; instance_count];
    let mut max_coord = 1.0_f64;

    for (ti, t) in tri.mesh.triangles.iter().enumerate() {
        let Some(&inst_idx) = face_instance.get(&tri.triangle_faces[ti]) else {
            continue;
        };
        let pts = [
            tri.mesh.positions[t[0] as usize].map(f64::from),
            tri.mesh.positions[t[1] as usize].map(f64::from),
            tri.mesh.positions[t[2] as usize].map(f64::from),
        ];
        let e1 = [
            pts[1][0] - pts[0][0],
            pts[1][1] - pts[0][1],
            pts[1][2] - pts[0][2],
        ];
        let e2 = [
            pts[2][0] - pts[0][0],
            pts[2][1] - pts[0][1],
            pts[2][2] - pts[0][2],
        ];
        let cr = cross(e1, e2);
        let len = dot(cr, cr).sqrt();
        if !len.is_finite() || len <= 1e-18 {
            continue;
        }
        let normal = [cr[0] / len, cr[1] / len, cr[2] / len];
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for p in &pts {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
                inst_lo[inst_idx][k] = inst_lo[inst_idx][k].min(p[k]);
                inst_hi[inst_idx][k] = inst_hi[inst_idx][k].max(p[k]);
                max_coord = max_coord.max(p[k].abs());
            }
        }
        inst_tris[inst_idx].push(InstanceTri {
            pts,
            normal,
            lo,
            hi,
        });
    }

    let eps = (max_coord * 1e-5).max(1e-6);
    for i in 0..instance_count {
        if inst_tris[i].is_empty() {
            continue;
        }
        for j in (i + 1)..instance_count {
            if inst_tris[j].is_empty() {
                continue;
            }
            if !aabb_strictly_overlaps(inst_lo[i], inst_hi[i], inst_lo[j], inst_hi[j], eps) {
                continue;
            }
            for t1 in &inst_tris[i] {
                for t2 in &inst_tris[j] {
                    if aabb_strictly_overlaps(t1.lo, t1.hi, t2.lo, t2.hi, -eps)
                        && triangles_strictly_penetrate(t1.pts, t1.normal, t2.pts, t2.normal, eps)
                    {
                        return Err(invalid(
                            "assembly instances penetrate each other; flush contact (gap=0.0) is allowed but inter-part penetration is rejected",
                        ));
                    }
                }
            }
        }
    }
    Ok(())
}

fn embed_textures_into_glb(
    raw_glb: &[u8],
    embedded_textures: &export::EmbeddedTextures,
) -> Result<Vec<u8>, ModelError> {
    if raw_glb.len() < 28 {
        return Err(invalid("assembly atlas GLB container too short"));
    }
    let json_len = u32::from_le_bytes(raw_glb[12..16].try_into().unwrap()) as usize;
    let bin_header = 20 + json_len;
    if bin_header + 8 > raw_glb.len() {
        return Err(invalid("assembly atlas GLB JSON chunk out of bounds"));
    }
    let bin_len =
        u32::from_le_bytes(raw_glb[bin_header..bin_header + 4].try_into().unwrap()) as usize;
    let bin_start = bin_header + 8;
    let bin_end = bin_start
        .checked_add(bin_len)
        .filter(|&e| e <= raw_glb.len())
        .ok_or_else(|| invalid("assembly atlas GLB BIN chunk out of bounds"))?;

    let mut root: Value = serde_json::from_slice(&raw_glb[20..20 + json_len])
        .map_err(|e| invalid(format!("assembly atlas GLB JSON parse failed: {e}")))?;
    let mut data = raw_glb[bin_start..bin_end].to_vec();

    let mut new_views = Vec::new();
    let base_view_count = root["bufferViews"].as_array().map_or(0, Vec::len);
    if let Some(images) = root.get_mut("images").and_then(Value::as_array_mut) {
        for image in images.iter_mut() {
            if let Some(uri) = image.get("uri").and_then(Value::as_str)
                && let Some(png_bytes) = embedded_textures.get(uri)
            {
                while !data.len().is_multiple_of(4) {
                    data.push(0);
                }
                let view_idx = base_view_count + new_views.len();
                new_views.push(json!({
                    "buffer": 0,
                    "byteOffset": data.len(),
                    "byteLength": png_bytes.len()
                }));
                data.extend_from_slice(png_bytes);
                while !data.len().is_multiple_of(4) {
                    data.push(0);
                }
                *image = json!({
                    "bufferView": view_idx,
                    "mimeType": "image/png"
                });
            }
        }
    }
    if !new_views.is_empty() {
        let views = root["bufferViews"]
            .as_array_mut()
            .ok_or_else(|| invalid("assembly atlas GLB missing bufferViews array"))?;
        views.extend(new_views);
        root["buffers"][0]["byteLength"] = json!(data.len());
    }

    let mut json_bytes = serde_json::to_vec(&root).map_err(|e| invalid(e.to_string()))?;
    while !json_bytes.len().is_multiple_of(4) {
        json_bytes.push(b' ');
    }
    let size = u32::try_from(28 + json_bytes.len() + data.len())
        .map_err(|_| unsupported("assembly atlas GLB exceeds u32 length"))?;
    let mut out = Vec::with_capacity(size as usize);
    out.extend(b"glTF");
    out.extend(2u32.to_le_bytes());
    out.extend(size.to_le_bytes());
    out.extend((json_bytes.len() as u32).to_le_bytes());
    out.extend(0x4e4f_534au32.to_le_bytes());
    out.extend(json_bytes);
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(0x004e_4942u32.to_le_bytes());
    out.extend(data);
    Ok(out)
}

/// Merge all placed instances of a multi-part assembly into one single-material
/// `PolyMesh`, pack every part into one non-overlapping `[0, 1]^2` UV0 atlas,
/// synthesize and composite one shared 4-PNG PBR texture set respecting per-part
/// presets, and export a single-draw-call GLB (`1` mesh, `1` primitive, `1`
/// material, `4` embedded PNGs).
pub fn bake_assembly_atlas(
    output: &assembly::Output,
    options: &AssemblyAtlasOptions,
) -> Result<AssemblyAtlasReport, ModelError> {
    use crate::game::synth::{
        MaterialSynthOptions, apply_synthesized_maps_to_material, synthesize_pbr_material,
    };
    use crate::game::uv::{SmartUvOptions, smart_unwrap_and_pack};

    assembly::validate_output(output)?;
    validate_atlas_options(output, options)?;

    let mut merged_mesh = PolyMesh::default();
    let mut face_part: BTreeMap<FaceId, String> = BTreeMap::new();
    let mut face_instance: BTreeMap<FaceId, usize> = BTreeMap::new();

    for (inst_idx, instance) in output.instances.iter().enumerate() {
        instance.frame.validate()?;
        let part = output
            .parts
            .get(&instance.part)
            .ok_or_else(|| invalid("assembly instance references missing part"))?;
        let mut vmap: BTreeMap<VertexId, VertexId> = BTreeMap::new();
        for (&old_vid, &pos) in &part.mesh.vertices {
            let world = transform_point_f64(&instance.frame, pos)?;
            let new_vid = add_vertex(&mut merged_mesh, world)?;
            vmap.insert(old_vid, new_vid);
        }
        for edge in part.mesh.edges.values() {
            let new_eid = EdgeId(alloc(&mut merged_mesh)?);
            merged_mesh.edges.insert(
                new_eid,
                PolyEdge {
                    vertices: key([vmap[&edge.vertices[0]], vmap[&edge.vertices[1]]]),
                    seam: edge.seam,
                    crease: edge.crease,
                },
            );
        }
        for face in part.mesh.faces.values() {
            let new_fid = FaceId(alloc(&mut merged_mesh)?);
            let mut cloned = face.clone();
            cloned.vertices = face.vertices.iter().map(|v| vmap[v]).collect();
            cloned.material = 0;
            merged_mesh.faces.insert(new_fid, cloned);
            face_part.insert(new_fid, instance.part.clone());
            face_instance.insert(new_fid, inst_idx);
        }
    }

    rebuild_edges_with_boundary(&mut merged_mesh)?;
    validate_topology(&merged_mesh)?;
    let has_flush_contact = match validate(&merged_mesh) {
        Ok(()) => false,
        Err(ModelError::Intersection { diagnostics, .. }) => {
            for diag in &diagnostics {
                let i0 = face_instance.get(&diag.faces[0]).copied();
                let i1 = face_instance.get(&diag.faces[1]).copied();
                if i0 == i1 {
                    return Err(ModelError::Intersection {
                        diagnostics,
                        candidate_next_id: merged_mesh.next_id,
                    });
                }
                if diag.kind == spatial::IntersectionKind::DuplicateTriangle
                    && let (Some(n0), Some(n1)) = (
                        face_unit_normal(&merged_mesh, diag.faces[0]),
                        face_unit_normal(&merged_mesh, diag.faces[1]),
                    )
                    && dot(n0, n1) > 0.5
                {
                    return Err(invalid(
                        "assembly contains coincident overlapping instances",
                    ));
                }
            }
            check_cross_instance_penetrations(
                &merged_mesh,
                &face_instance,
                output.instances.len(),
            )?;
            true
        }
        Err(err) => return Err(err),
    };

    let all_faces: Vec<FaceId> = merged_mesh.faces.keys().copied().collect();
    let uv_report = smart_unwrap_and_pack(
        &mut merged_mesh,
        &all_faces,
        &SmartUvOptions {
            angle_limit_deg: options.angle_limit_deg,
            margin: options.margin,
            texel_density: None,
            texture_size: options.resolution,
        },
    )?;
    let uv_overlaps = uv_report.overlap_count;
    let total_triangles = triangulate(&merged_mesh)?.mesh.triangles.len();

    let default_synth_opts = MaterialSynthOptions {
        preset: options.default_preset,
        resolution: options.resolution,
        top_coat: options.default_top_coat,
        top_coat_amount: options.default_top_coat_amount,
        ..MaterialSynthOptions::default()
    };

    let mut groups: Vec<(MaterialSynthOptions, Vec<FaceId>)> = Vec::new();
    if !has_flush_contact {
        for (&fid, part_name) in &face_part {
            let effective = match options.part_presets.get(part_name) {
                Some(part_opts) => {
                    let mut opts = part_opts.clone();
                    opts.resolution = options.resolution;
                    opts
                }
                None => default_synth_opts.clone(),
            };
            if let Some(pos) = groups.iter().position(|(o, _)| o == &effective) {
                groups[pos].1.push(fid);
            } else {
                groups.push((effective, vec![fid]));
            }
        }
    } else {
        // Synthesize per instance so flush-touching instances each validate cleanly on their own.
        let mut per_instance: BTreeMap<usize, (MaterialSynthOptions, Vec<FaceId>)> =
            BTreeMap::new();
        for (&fid, part_name) in &face_part {
            let inst_idx = face_instance[&fid];
            let effective = match options.part_presets.get(part_name) {
                Some(part_opts) => {
                    let mut opts = part_opts.clone();
                    opts.resolution = options.resolution;
                    opts
                }
                None => default_synth_opts.clone(),
            };
            per_instance
                .entry(inst_idx)
                .or_insert_with(|| (effective, Vec::new()))
                .1
                .push(fid);
        }
        groups.extend(per_instance.into_values());
    }

    let maps = if !has_flush_contact && groups.len() == 1 {
        synthesize_pbr_material(&merged_mesh, &groups[0].0)?
    } else {
        let res = options.resolution as usize;
        let total_texels = res * res;
        let max_dilation_px = groups
            .iter()
            .map(|(opts, _)| opts.dilation_px)
            .max()
            .unwrap_or(0);
        let mut synthesized = synthesize_atlas_groups(&merged_mesh, &groups, options.resolution)?;
        let base_maps = synthesized
            .first_mut()
            .and_then(|g| g.base_maps.take())
            .expect("at least one preset group");

        let mut albedo_buf = vec![0u8; total_texels * 3];
        let mut mr_buf = vec![0u8; total_texels * 3];
        let mut norm_buf = vec![0u8; total_texels * 3];
        let mut ao_buf = vec![0u8; total_texels * 3];
        let mut composite_filled = vec![false; total_texels];

        let rasterized_texels = composite_atlas_groups(
            res,
            &mut composite_filled,
            [&mut albedo_buf, &mut mr_buf, &mut norm_buf, &mut ao_buf],
            &synthesized,
        );
        if rasterized_texels == 0 {
            return Err(invalid(
                "assembly atlas requires non-degenerate UV0 coverage",
            ));
        }

        atlas_dilate_four_maps(
            res,
            max_dilation_px,
            &mut composite_filled,
            [&mut albedo_buf, &mut mr_buf, &mut norm_buf, &mut ao_buf],
        );

        let resolution = options.resolution;
        let (albedo_png, metallic_roughness_png, normal_png, ao_png) =
            std::thread::scope(|scope| {
                let h_mr = scope.spawn(|| encode_atlas_rgb_png(resolution, &mr_buf));
                let h_norm = scope.spawn(|| encode_atlas_rgb_png(resolution, &norm_buf));
                let h_ao = scope.spawn(|| encode_atlas_rgb_png(resolution, &ao_buf));
                let albedo_res = encode_atlas_rgb_png(resolution, &albedo_buf);
                let mr_res = h_mr.join().expect("atlas mr PNG encoder panicked");
                let norm_res = h_norm.join().expect("atlas normal PNG encoder panicked");
                let ao_res = h_ao.join().expect("atlas ao PNG encoder panicked");
                Ok::<_, ModelError>((albedo_res?, mr_res?, norm_res?, ao_res?))
            })?;

        let mut merged_maps = base_maps;
        merged_maps.preset = options.default_preset;
        merged_maps.resolution = options.resolution;
        merged_maps.albedo_png = albedo_png;
        merged_maps.metallic_roughness_png = metallic_roughness_png;
        merged_maps.normal_png = normal_png;
        merged_maps.ao_png = ao_png;
        merged_maps.coverage = (rasterized_texels as f64 / total_texels as f64) as f32;
        merged_maps.rasterized_texels = rasterized_texels;
        merged_maps
    };

    let mut material = export::Material {
        name: Some(options.material_name.clone()),
        ..Default::default()
    };
    let mut embedded_textures = export::EmbeddedTextures::new();
    let uri_prefix = sanitize_atlas_prefix(&options.material_name);
    apply_synthesized_maps_to_material(&mut material, &uri_prefix, &maps, &mut embedded_textures);

    let export_opts = export::Options {
        materials: BTreeMap::from([(0, material.clone())]),
        pivot: [0.0; 3],
    };
    let glb_bytes = if !has_flush_contact {
        export::glb_with_textures(&merged_mesh, &export_opts, &embedded_textures)?
    } else {
        export::validate_embedded_textures(&merged_mesh, &export_opts, &embedded_textures)?;
        let raw_glb = export::glb_validated(&merged_mesh, &export_opts)?;
        embed_textures_into_glb(&raw_glb, &embedded_textures)?
    };

    Ok(AssemblyAtlasReport {
        merged_mesh,
        material,
        embedded_textures,
        glb_bytes,
        part_count: output.parts.len(),
        instance_count: output.instances.len(),
        total_triangles,
        resolution: options.resolution,
        uv_coverage: maps.coverage,
        uv_overlaps,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assembly::{Frame, Instance, Placement, ResolvedPart, resolve_parts};
    use crate::game::synth::{MaterialPreset, MaterialSynthOptions};

    fn primitive_part(primitive: Primitive) -> ResolvedPart {
        let mesh = evaluate_reference(
            &crate::plan(&PolyMesh::default(), &Operation::Primitive(primitive)).unwrap(),
        )
        .unwrap();
        ResolvedPart {
            mesh,
            pivot: [0.0; 3],
            sockets: BTreeMap::new(),
        }
    }

    #[test]
    fn bake_assembly_atlas_packs_multi_part_assembly_into_single_draw_call_glb() {
        let mut parts = BTreeMap::new();
        parts.insert(
            "base".to_owned(),
            primitive_part(Primitive::Box {
                size: [2.0, 2.0, 1.0],
            }),
        );
        parts.insert(
            "lid".to_owned(),
            primitive_part(Primitive::Box {
                size: [1.8, 1.8, 0.3],
            }),
        );
        parts.insert(
            "boss".to_owned(),
            primitive_part(Primitive::Cylinder {
                radius: 0.35,
                height: 0.4,
                segments: 16,
            }),
        );

        let instances = vec![
            Instance {
                name: "base_0".into(),
                part: "base".into(),
                placement: Placement::Frame {
                    frame: Frame::default(),
                },
            },
            Instance {
                name: "lid_0".into(),
                part: "lid".into(),
                placement: Placement::Frame {
                    frame: Frame {
                        translation: [0.0, 0.0, 0.7],
                        ..Frame::default()
                    },
                },
            },
            Instance {
                name: "boss_0".into(),
                part: "boss".into(),
                placement: Placement::Frame {
                    frame: Frame {
                        translation: [0.0, 0.0, 1.1],
                        ..Frame::default()
                    },
                },
            },
        ];

        let output = resolve_parts(parts, &instances).unwrap();

        let mut part_presets = BTreeMap::new();
        part_presets.insert(
            "base".to_owned(),
            MaterialSynthOptions {
                preset: MaterialPreset::Concrete,
                ..MaterialSynthOptions::default()
            },
        );
        part_presets.insert(
            "lid".to_owned(),
            MaterialSynthOptions {
                preset: MaterialPreset::BrushedMetal,
                ..MaterialSynthOptions::default()
            },
        );
        part_presets.insert(
            "boss".to_owned(),
            MaterialSynthOptions {
                preset: MaterialPreset::PaintedMetal,
                ..MaterialSynthOptions::default()
            },
        );

        let opts = AssemblyAtlasOptions {
            resolution: 128,
            material_name: "crate_atlas".into(),
            part_presets,
            ..AssemblyAtlasOptions::default()
        };

        let report = bake_assembly_atlas(&output, &opts).unwrap();
        let report_again = bake_assembly_atlas(&output, &opts).unwrap();
        assert_eq!(
            report.glb_bytes, report_again.glb_bytes,
            "assembly atlas GLB must be bit-exact deterministic"
        );

        let check = crate::export_checks::check_glb_bytes(&report.glb_bytes).unwrap();
        assert_eq!(check["ok"], json!(true), "{check}");

        let json_len = u32::from_le_bytes(report.glb_bytes[12..16].try_into().unwrap()) as usize;
        let doc: Value = serde_json::from_slice(&report.glb_bytes[20..20 + json_len]).unwrap();

        let meshes = doc["meshes"].as_array().unwrap();
        assert_eq!(meshes.len(), 1, "expected 1 merged mesh");
        assert_eq!(
            meshes[0]["primitives"].as_array().unwrap().len(),
            1,
            "expected 1 primitive (single draw call)"
        );
        assert_eq!(
            doc["materials"].as_array().unwrap().len(),
            1,
            "expected 1 shared atlas material"
        );
        assert_eq!(
            doc["images"].as_array().unwrap().len(),
            4,
            "expected 4 embedded PBR PNG images"
        );
        assert_eq!(
            doc["textures"].as_array().unwrap().len(),
            4,
            "expected 4 PBR texture slots"
        );
        assert_eq!(report.part_count, 3);
        assert_eq!(report.instance_count, 3);
        assert_eq!(report.resolution, 128);
        assert!(report.total_triangles > 0);
        assert_eq!(report.uv_overlaps, 0);
        assert!(
            report.uv_coverage > 0.2,
            "expected uv_coverage > 0.2, got {}",
            report.uv_coverage
        );
        assert_eq!(report.embedded_textures.len(), 4);
    }

    #[test]
    fn bake_assembly_atlas_allows_flush_zero_gap_mate_above_and_rejects_penetration() {
        let mut parts = BTreeMap::new();
        parts.insert(
            "pedestal".to_owned(),
            primitive_part(Primitive::Box {
                size: [2.0, 2.0, 1.0],
            }),
        );
        parts.insert(
            "plinth".to_owned(),
            primitive_part(Primitive::Box {
                size: [1.4, 1.4, 0.6],
            }),
        );

        // Exact flush mate_above(gap = 0.0): pedestal top z = +0.5 touches plinth bottom z = +0.5.
        let flush_instances = vec![
            Instance {
                name: "pedestal_0".into(),
                part: "pedestal".into(),
                placement: Placement::Frame {
                    frame: Frame::default(),
                },
            },
            Instance {
                name: "plinth_0".into(),
                part: "plinth".into(),
                placement: Placement::Frame {
                    frame: Frame {
                        translation: [0.0, 0.0, 0.8],
                        ..Frame::default()
                    },
                },
            },
        ];
        let flush_output = resolve_parts(parts.clone(), &flush_instances).unwrap();

        let opts = AssemblyAtlasOptions {
            resolution: 128,
            material_name: "flush_stack_atlas".into(),
            ..AssemblyAtlasOptions::default()
        };
        let report = bake_assembly_atlas(&flush_output, &opts).unwrap();
        let check = crate::export_checks::check_glb_bytes(&report.glb_bytes).unwrap();
        assert_eq!(check["ok"], json!(true), "{check}");

        let json_len = u32::from_le_bytes(report.glb_bytes[12..16].try_into().unwrap()) as usize;
        let doc: Value = serde_json::from_slice(&report.glb_bytes[20..20 + json_len]).unwrap();
        assert_eq!(doc["meshes"].as_array().unwrap().len(), 1);
        assert_eq!(
            doc["meshes"][0]["primitives"].as_array().unwrap().len(),
            1,
            "flush stacked assembly must still export as 1 draw call"
        );
        assert_eq!(doc["materials"].as_array().unwrap().len(), 1);
        assert_eq!(doc["images"].as_array().unwrap().len(), 4);
        assert_eq!(report.uv_overlaps, 0);
        assert_eq!(report.embedded_textures.len(), 4);

        // Penetrating stack (gap = -0.15) must still be rejected.
        let penetrating_instances = vec![
            Instance {
                name: "pedestal_0".into(),
                part: "pedestal".into(),
                placement: Placement::Frame {
                    frame: Frame::default(),
                },
            },
            Instance {
                name: "plinth_0".into(),
                part: "plinth".into(),
                placement: Placement::Frame {
                    frame: Frame {
                        translation: [0.0, 0.0, 0.65],
                        ..Frame::default()
                    },
                },
            },
        ];
        let penetrating_output = resolve_parts(parts, &penetrating_instances).unwrap();
        assert!(
            bake_assembly_atlas(&penetrating_output, &opts).is_err(),
            "inter-part penetration must be rejected by bake_assembly_atlas"
        );
    }

    #[test]
    fn atlas_parallel_composite_and_dilation_match_sequential_bit_exact() {
        let res = 128usize;
        let total = res * res;
        let make_group = |seed: u8, y_lo: usize, y_hi: usize, x_lo: usize, x_hi: usize| {
            let mut mask = vec![false; total];
            let mut albedo = vec![0u8; total * 3];
            let mut mr = vec![0u8; total * 3];
            let mut norm = vec![0u8; total * 3];
            let mut ao = vec![0u8; total * 3];
            for y in y_lo..y_hi {
                for x in x_lo..x_hi {
                    let idx = y * res + x;
                    mask[idx] = true;
                    let off = idx * 3;
                    albedo[off] = seed.wrapping_add(x as u8);
                    albedo[off + 1] = seed.wrapping_add(y as u8);
                    albedo[off + 2] = seed.wrapping_mul(3);
                    mr[off] = 255;
                    mr[off + 1] = 100u8.wrapping_add(seed);
                    mr[off + 2] = seed;
                    norm[off] = 128u8.wrapping_add(x as u8 & 7);
                    norm[off + 1] = 128u8.wrapping_add(y as u8 & 7);
                    norm[off + 2] = 250;
                    ao[off] = 200u8.wrapping_add(seed & 31);
                    ao[off + 1] = ao[off];
                    ao[off + 2] = ao[off];
                }
            }
            SynthesizedAtlasGroup {
                albedo,
                mr,
                norm,
                ao,
                mask,
                base_maps: None,
            }
        };
        let groups = vec![
            make_group(17, 10, 60, 12, 70),
            make_group(91, 50, 118, 48, 116),
        ];

        let mut seq_filled = vec![false; total];
        let mut seq_a = vec![0u8; total * 3];
        let mut seq_m = vec![0u8; total * 3];
        let mut seq_n = vec![0u8; total * 3];
        let mut seq_o = vec![0u8; total * 3];
        let seq_count = composite_atlas_groups_with_workers(
            res,
            &mut seq_filled,
            [&mut seq_a, &mut seq_m, &mut seq_n, &mut seq_o],
            &groups,
            1,
        );
        atlas_dilate_four_maps_with_workers(
            res,
            4,
            &mut seq_filled,
            [&mut seq_a, &mut seq_m, &mut seq_n, &mut seq_o],
            1,
        );

        let mut par_filled = vec![false; total];
        let mut par_a = vec![0u8; total * 3];
        let mut par_m = vec![0u8; total * 3];
        let mut par_n = vec![0u8; total * 3];
        let mut par_o = vec![0u8; total * 3];
        let par_count = composite_atlas_groups_with_workers(
            res,
            &mut par_filled,
            [&mut par_a, &mut par_m, &mut par_n, &mut par_o],
            &groups,
            4,
        );
        atlas_dilate_four_maps_with_workers(
            res,
            4,
            &mut par_filled,
            [&mut par_a, &mut par_m, &mut par_n, &mut par_o],
            4,
        );

        assert_eq!(par_count, seq_count);
        assert_eq!(par_filled, seq_filled);
        assert_eq!(par_a, seq_a);
        assert_eq!(par_m, seq_m);
        assert_eq!(par_n, seq_n);
        assert_eq!(par_o, seq_o);
    }

    #[test]
    fn glb_with_part_materials_and_textures_embeds_pngs_and_offsets_buffer_views() {
        use crate::assembly::{Frame, Instance, Placement, resolve_parts};

        let mut parts = BTreeMap::new();
        parts.insert(
            "base".to_owned(),
            primitive_part(Primitive::Box {
                size: [1.0, 1.0, 0.5],
            }),
        );
        parts.insert(
            "cap".to_owned(),
            primitive_part(Primitive::Box {
                size: [0.8, 0.8, 0.4],
            }),
        );
        let instances = vec![
            Instance {
                name: "base_0".into(),
                part: "base".into(),
                placement: Placement::Frame {
                    frame: Frame::default(),
                },
            },
            Instance {
                name: "cap_0".into(),
                part: "cap".into(),
                placement: Placement::Frame {
                    frame: Frame {
                        translation: [0.0, 0.0, 0.45],
                        ..Frame::default()
                    },
                },
            },
        ];
        let output = resolve_parts(parts, &instances).unwrap();

        let make_png = |rgb: [u8; 3]| -> Vec<u8> {
            let mut pixels = Vec::with_capacity(4 * 4 * 3);
            for _ in 0..16 {
                pixels.extend_from_slice(&rgb);
            }
            encode_atlas_rgb_png(4, &pixels).unwrap()
        };

        let mut part_materials = BTreeMap::new();
        let mut base_mats = BTreeMap::new();
        base_mats.insert(
            0,
            export::Material {
                name: Some("stone_base".into()),
                base_color_texture: Some(export::TextureReference {
                    uri: "stone_albedo.png".into(),
                    tex_coord: 0,
                }),
                normal_texture: Some(export::TextureReference {
                    uri: "stone_normal.png".into(),
                    tex_coord: 0,
                }),
                ..export::Material::default()
            },
        );
        part_materials.insert("base".to_owned(), base_mats);

        let mut cap_mats = BTreeMap::new();
        cap_mats.insert(
            0,
            export::Material {
                name: Some("wood_cap".into()),
                base_color_texture: Some(export::TextureReference {
                    uri: "wood_albedo.png".into(),
                    tex_coord: 0,
                }),
                normal_texture: Some(export::TextureReference {
                    uri: "wood_normal.png".into(),
                    tex_coord: 0,
                }),
                ..export::Material::default()
            },
        );
        part_materials.insert("cap".to_owned(), cap_mats);

        let mut part_textures = BTreeMap::new();
        let mut base_texs = BTreeMap::new();
        base_texs.insert("stone_albedo.png".to_owned(), make_png([140, 138, 132]));
        base_texs.insert("stone_normal.png".to_owned(), make_png([128, 128, 255]));
        part_textures.insert("base".to_owned(), base_texs);

        let mut cap_texs = BTreeMap::new();
        cap_texs.insert("wood_albedo.png".to_owned(), make_png([120, 82, 48]));
        cap_texs.insert("wood_normal.png".to_owned(), make_png([128, 128, 255]));
        part_textures.insert("cap".to_owned(), cap_texs);

        let glb = glb_with_part_materials_and_textures(
            &output,
            &export::Options::default(),
            &part_materials,
            &part_textures,
        )
        .unwrap();

        let check = crate::export_checks::check_glb_bytes(&glb).unwrap();
        assert_eq!(check["ok"], json!(true), "{check}");

        let json_len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        let doc: Value = serde_json::from_slice(&glb[20..20 + json_len]).unwrap();
        let bin = &glb[28 + json_len..];
        let views = doc["bufferViews"].as_array().unwrap();
        let images = doc["images"].as_array().unwrap();
        let textures = doc["textures"].as_array().unwrap();
        assert_eq!(images.len(), 4);
        assert_eq!(textures.len(), 4);
        for img in images {
            assert!(
                img.get("uri").is_none(),
                "embedded image must not keep external uri: {img}"
            );
            let bv_idx = img["bufferView"].as_u64().unwrap() as usize;
            let bv = &views[bv_idx];
            let byte_offset = bv["byteOffset"].as_u64().unwrap_or(0) as usize;
            let byte_length = bv["byteLength"].as_u64().unwrap() as usize;
            assert!(
                byte_offset + byte_length <= bin.len(),
                "image bufferView out of bounds"
            );
            assert_eq!(
                &bin[byte_offset..byte_offset + 8],
                b"\x89PNG\r\n\x1a\n",
                "image bufferView {bv_idx} must point to embedded PNG magic header"
            );
        }
        // Verify second part material references texture indices >= 2 (offset by texture_base).
        let mats = doc["materials"].as_array().unwrap();
        assert_eq!(mats.len(), 2);
        let cap_albedo_idx = mats[1]["pbrMetallicRoughness"]["baseColorTexture"]["index"]
            .as_u64()
            .unwrap();
        let cap_normal_idx = mats[1]["normalTexture"]["index"].as_u64().unwrap();
        assert!(
            cap_albedo_idx >= 2 && cap_normal_idx >= 2,
            "second part textures must be offset by texture_base: {mats:?}"
        );
    }
}
