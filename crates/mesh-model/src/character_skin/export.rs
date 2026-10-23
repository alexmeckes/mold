//! glTF skin payload, retaining the ordinary exporter's seam/material splitting.
use super::*;
fn floats(
    root: &mut Value,
    data: &mut Vec<u8>,
    values: &[Vec<f32>],
    kind: &str,
    time: bool,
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
    if time {
        a["min"] = json!(
            (0..values[0].len())
                .map(|i| values.iter().map(|v| v[i]).fold(f32::INFINITY, f32::min))
                .collect::<Vec<_>>()
        );
        a["max"] = json!(
            (0..values[0].len())
                .map(|i| values
                    .iter()
                    .map(|v| v[i])
                    .fold(f32::NEG_INFINITY, f32::max))
                .collect::<Vec<_>>()
        );
    }
    root["accessors"].as_array_mut().unwrap().push(a);
    index
}
fn vertex_buffer(root: &mut Value, accessor: usize) {
    let view = root["accessors"][accessor]["bufferView"].as_u64().unwrap() as usize;
    root["bufferViews"][view]["target"] = json!(34962);
}
fn joints(root: &mut Value, data: &mut Vec<u8>, values: &[[u16; 4]]) -> usize {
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
        .push(json!({"buffer":0,"byteOffset":start,"byteLength":data.len()-start,"target":34962}));
    let index = root["accessors"].as_array().unwrap().len();
    root["accessors"]
        .as_array_mut()
        .unwrap()
        .push(json!({"bufferView":view,"componentType":5123,"count":values.len(),"type":"VEC4"}));
    index
}
fn matrix(f: &DFrame) -> Vec<f32> {
    let r = f.rotation.map(|r| r.map(|x| x as f32));
    let t = f.translation.map(|x| x as f32);
    vec![
        r[0][0], r[1][0], r[2][0], 0., r[0][1], r[1][1], r[2][1], 0., r[0][2], r[1][2], r[2][2],
        0., t[0], t[1], t[2], 1.,
    ]
}
fn audit_encoded_pose(
    source: &PolyMesh,
    d: &Definition,
    pose: &Pose,
    inverse: &[Vec<f32>],
    expected: &[[f32; 3]],
    feature: f64,
) -> Result<(), ModelError> {
    let posed = world64(d, pose);
    let mut points = source
        .vertices
        .values()
        .map(|p| p.map(f64::from))
        .collect::<Vec<_>>();
    for target in &d.morph_targets {
        let weight = f64::from(pose.morph_weights.get(&target.name).copied().unwrap_or(0.));
        for delta in &target.deltas {
            for (coordinate, offset) in points[delta.vertex as usize].iter_mut().zip(delta.offset) {
                *coordinate += f64::from(offset) * weight;
            }
        }
    }
    for (i, p) in points.into_iter().enumerate() {
        let mut actual = [0f64; 3];
        for influence in &d.weights[i] {
            let bone = influence.bone as usize;
            let encoded = &inverse[bone];
            let local = std::array::from_fn(|r| {
                (0..3)
                    .map(|c| f64::from(encoded[c * 4 + r]) * p[c])
                    .sum::<f64>()
                    + f64::from(encoded[12 + r])
            });
            let transformed = posed[bone].point(local);
            for k in 0..3 {
                actual[k] += f64::from(influence.weight) * transformed[k];
            }
        }
        if actual
            .iter()
            .zip(expected[i])
            .any(|(a, b)| !a.is_finite() || (*a - f64::from(b)).abs() > feature * 2e-6)
        {
            return Err(unsupported(
                "encoded f32 inverse bind/skin payload exceeds minimum-rest-edge-relative GLB pose parity bound 2e-6",
            ));
        }
    }
    Ok(())
}
/// Real glTF skin, sparse-authored morphs exported as dense seam-split targets,
/// inverse binds and STEP joint/morph animation. Global export pivot must be zero.
/// Rejects invalid key poses; validation describes keys, not interpolation paths.
pub fn glb(
    source: &PolyMesh,
    revision: u64,
    d: &Definition,
    options: &game::export::Options,
) -> Result<Vec<u8>, ModelError> {
    validate(source, revision, d)?;
    if options.pivot != [0.; 3] {
        return Err(invalid(
            "character export requires zero pivot; bind the cage in its intended local space",
        ));
    }
    let t = triangulate(source)?;
    let feature = t
        .mesh
        .triangles
        .iter()
        .flat_map(|tri| (0..3).map(move |k| (tri[k], tri[(k + 1) % 3])))
        .map(|(a, b)| {
            let delta = sub(
                t.mesh.positions[a as usize].map(f64::from),
                t.mesh.positions[b as usize].map(f64::from),
            );
            dot(delta, delta).sqrt()
        })
        .fold(f64::INFINITY, f64::min);
    let inverse = world64(d, &Pose::default())
        .iter()
        .map(|f| matrix(&f.inverse()))
        .collect::<Vec<_>>();
    let rest_pose = Pose::default();
    let rest_result = deform(source, revision, d, &rest_pose)?;
    audit_encoded_pose(
        source,
        d,
        &rest_pose,
        &inverse,
        &rest_result.positions,
        feature,
    )?;
    for c in &d.clips {
        for k in &c.keys {
            let result = deform(source, revision, d, &k.pose)?;
            if !result.report.geometry_valid {
                return Err(invalid(format!(
                    "character clip {} contains invalid key pose at {}",
                    c.name, k.time
                )));
            }
            audit_encoded_pose(source, d, &k.pose, &inverse, &result.positions, feature)?;
        }
    }
    // Bound dense expansion before allocating it. Split corners multiply morph data.
    let t = triangulate(source)?;
    if t.mesh
        .triangles
        .len()
        .checked_mul(3)
        .and_then(|v| v.checked_mul(d.morph_targets.len()))
        .is_none_or(|n| n > 8_000_000)
    {
        return Err(unsupported(
            "character dense exported morph corner budget 8000000",
        ));
    }
    let base_normals = shading::corner_normals(source)?;
    let mut morph_normals = vec![];
    for target in &d.morph_targets {
        let pose = Pose {
            morph_weights: BTreeMap::from([(target.name.clone(), 1.)]),
            ..Pose::default()
        };
        let result = deform(source, revision, d, &pose)?;
        if !result.report.geometry_valid {
            return Err(invalid(
                "character export requires each unit morph target to be valid",
            ));
        }
        audit_encoded_pose(source, d, &pose, &inverse, &result.positions, feature)?;
        morph_normals.push(result.corner_normals);
    }
    let bytes = game::export::glb(source, options)?;
    let jl = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let mut root: Value =
        serde_json::from_slice(&bytes[20..20 + jl]).map_err(|e| invalid(e.to_string()))?;
    let mut data = bytes[28 + jl..].to_vec();
    let indices = source
        .vertices
        .keys()
        .enumerate()
        .map(|(i, v)| (*v, i))
        .collect::<BTreeMap<_, _>>();
    let mut groups = BTreeMap::<u32, Vec<(usize, usize)>>::new();
    let mut ti = 0;
    for f in source.faces.values() {
        for tri in face_triangles(source, f)? {
            for corner in tri {
                groups
                    .entry(f.material)
                    .or_default()
                    .push((indices[&f.vertices[corner]], ti));
            }
            ti += 1;
        }
    }
    for (primitive, corners) in groups.into_values().enumerate() {
        let mut js = vec![];
        let mut ws = vec![];
        for (v, _) in &corners {
            let mut j = [0u16; 4];
            let mut w = vec![0.; 4];
            for (k, influence) in d.weights[*v].iter().enumerate() {
                j[k] = influence.bone as u16;
                w[k] = influence.weight;
            }
            js.push(j);
            ws.push(w);
        }
        let ja = joints(&mut root, &mut data, &js);
        let wa = floats(&mut root, &mut data, &ws, "VEC4", false);
        vertex_buffer(&mut root, wa);
        root["meshes"][0]["primitives"][primitive]["attributes"]["JOINTS_0"] = json!(ja);
        root["meshes"][0]["primitives"][primitive]["attributes"]["WEIGHTS_0"] = json!(wa);
        let mut targets = vec![];
        for (mi, morph) in d.morph_targets.iter().enumerate() {
            let offsets = morph
                .deltas
                .iter()
                .map(|delta| (delta.vertex as usize, delta.offset))
                .collect::<BTreeMap<_, _>>();
            let positions = corners
                .iter()
                .map(|(v, _)| offsets.get(v).copied().unwrap_or([0.; 3]).to_vec())
                .collect::<Vec<_>>();
            let normals = corners
                .iter()
                .enumerate()
                .map(|(i, (_, ti))| {
                    (0..3)
                        .map(|k| morph_normals[mi][*ti][i % 3][k] - base_normals[*ti][i % 3][k])
                        .collect::<Vec<_>>()
                })
                .collect::<Vec<_>>();
            let pa = floats(&mut root, &mut data, &positions, "VEC3", true);
            let na = floats(&mut root, &mut data, &normals, "VEC3", false);
            vertex_buffer(&mut root, pa);
            vertex_buffer(&mut root, na);
            targets.push(json!({"POSITION":pa,"NORMAL":na}));
        }
        if !targets.is_empty() {
            root["meshes"][0]["primitives"][primitive]["targets"] = json!(targets);
        }
    }
    if !d.morph_targets.is_empty() {
        root["meshes"][0]["weights"] = json!(vec![0.; d.morph_targets.len()]);
        root["meshes"][0]["extras"]["targetNames"] =
            json!(d.morph_targets.iter().map(|m| &m.name).collect::<Vec<_>>());
    }
    let inverse_accessor = floats(&mut root, &mut data, &inverse, "MAT4", false);
    let mut nodes = vec![
        json!({"name":"character","rotation":[-std::f64::consts::FRAC_1_SQRT_2,0.,0.,std::f64::consts::FRAC_1_SQRT_2],"children":[]}),
        json!({"name":"skin","mesh":0,"skin":0}),
    ];
    for b in &d.bones {
        nodes.push(json!({"name":b.name,"translation":b.rest_local.translation,"rotation":quaternion(&b.rest_local),"children":[]}));
    }
    for (i, b) in d.bones.iter().enumerate() {
        let parent = b.parent.map_or(0, |p| p as usize + 2);
        nodes[parent]["children"]
            .as_array_mut()
            .unwrap()
            .push(json!(i + 2));
    }
    for node in &mut nodes {
        if node["children"].as_array().is_some_and(Vec::is_empty) {
            node.as_object_mut().unwrap().remove("children");
        }
    }
    root["nodes"] = json!(nodes);
    root["scenes"][0]["nodes"] = json!([0, 1]);
    root["skins"] = json!([{"joints":(2..d.bones.len()+2).collect::<Vec<_>>(),"inverseBindMatrices":inverse_accessor,"name":"character_skin"}]);
    let mut animations = vec![];
    for clip in &d.clips {
        let times = clip.keys.iter().map(|k| vec![k.time]).collect::<Vec<_>>();
        let input = floats(&mut root, &mut data, &times, "SCALAR", true);
        let mut samplers = vec![];
        let mut channels = vec![];
        for (i, b) in d.bones.iter().enumerate() {
            for path in ["translation", "rotation"] {
                let values = clip
                    .keys
                    .iter()
                    .map(|k| {
                        let f = k.pose.local_transforms.get(i).unwrap_or(&b.rest_local);
                        if path == "translation" {
                            f.translation.to_vec()
                        } else {
                            quaternion(f).to_vec()
                        }
                    })
                    .collect::<Vec<_>>();
                let output = floats(
                    &mut root,
                    &mut data,
                    &values,
                    if path == "translation" {
                        "VEC3"
                    } else {
                        "VEC4"
                    },
                    false,
                );
                let sampler = samplers.len();
                samplers.push(json!({"input":input,"output":output,"interpolation":"STEP"}));
                channels.push(json!({"sampler":sampler,"target":{"node":i+2,"path":path}}));
            }
        }
        if !d.morph_targets.is_empty() {
            let values = clip
                .keys
                .iter()
                .flat_map(|k| {
                    d.morph_targets
                        .iter()
                        .map(|m| vec![k.pose.morph_weights.get(&m.name).copied().unwrap_or(0.)])
                })
                .collect::<Vec<_>>();
            let output = floats(&mut root, &mut data, &values, "SCALAR", false);
            let sampler = samplers.len();
            samplers.push(json!({"input":input,"output":output,"interpolation":"STEP"}));
            channels.push(json!({"sampler":sampler,"target":{"node":1,"path":"weights"}}));
        }
        animations.push(json!({"name":clip.name,"samplers":samplers,"channels":channels}));
    }
    if !animations.is_empty() {
        root["animations"] = json!(animations);
    }
    root["meshes"][0]["extras"]["geometryCharacterBinding"] = json!(d.binding);
    root["buffers"][0]["byteLength"] = json!(data.len());
    let mut encoded = serde_json::to_vec(&root).map_err(|e| invalid(e.to_string()))?;
    while encoded.len() % 4 != 0 {
        encoded.push(b' ');
    }
    while data.len() % 4 != 0 {
        data.push(0);
    }
    let size = u32::try_from(28 + encoded.len() + data.len())
        .map_err(|_| unsupported("character GLB exceeds u32 size"))?;
    let mut out = vec![];
    out.extend(b"glTF");
    out.extend(2u32.to_le_bytes());
    out.extend(size.to_le_bytes());
    out.extend((encoded.len() as u32).to_le_bytes());
    out.extend(0x4e4f534au32.to_le_bytes());
    out.extend(encoded);
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(0x004e4942u32.to_le_bytes());
    out.extend(data);
    Ok(out)
}
