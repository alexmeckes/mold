//! Owned glTF 2.0 binary export. Split corners preserve material/UV/normal seams.
use super::*;
use serde_json::{Value, json};
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Material {
    pub base_color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    pub double_sided: bool,
}
impl Default for Material {
    fn default() -> Self {
        Self {
            base_color: [0.7, 0.7, 0.7, 1.],
            metallic: 0.,
            roughness: 0.8,
            double_sided: false,
        }
    }
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Options {
    #[serde(default, deserialize_with = "material_map")]
    pub materials: BTreeMap<u32, Material>,
    #[serde(default)]
    pub pivot: [f32; 3],
}
fn material_map<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<BTreeMap<u32, Material>, D::Error> {
    let values = deserialize_id_map::<D, u64, Material>(d)?;
    values
        .into_iter()
        .map(|(id, m)| {
            u32::try_from(id)
                .map(|id| (id, m))
                .map_err(serde::de::Error::custom)
        })
        .collect()
}
fn attribute(
    data: &mut Vec<u8>,
    views: &mut Vec<Value>,
    accessors: &mut Vec<Value>,
    values: &[Vec<f32>],
    kind: &str,
    bounds: bool,
) -> usize {
    let offset = data.len();
    for value in values {
        for x in value {
            data.extend(x.to_le_bytes());
        }
    }
    let view = views.len();
    views.push(
        json!({"buffer":0,"byteOffset":offset,"byteLength":data.len()-offset,"target":34962}),
    );
    let id = accessors.len();
    let mut a = json!({"bufferView":view,"componentType":5126,"count":values.len(),"type":kind});
    if bounds {
        let n = values[0].len();
        let lo = (0..n)
            .map(|k| values.iter().map(|v| v[k]).fold(f32::INFINITY, f32::min))
            .collect::<Vec<_>>();
        let hi = (0..n)
            .map(|k| {
                values
                    .iter()
                    .map(|v| v[k])
                    .fold(f32::NEG_INFINITY, f32::max)
            })
            .collect::<Vec<_>>();
        a["min"] = json!(lo);
        a["max"] = json!(hi);
    }
    accessors.push(a);
    id
}
/// Triangle tangent frames, orthogonalized to split area-weighted normals.
/// Degenerate UV triangles receive a deterministic orthogonal fallback.
pub fn tangents(m: &PolyMesh) -> Result<Vec<[[f32; 4]; 3]>, ModelError> {
    validate(m)?;
    let normals = shading::corner_normals(m)?;
    let mut out = vec![];
    let mut ti = 0;
    for f in m.faces.values() {
        for t in face_triangles(m, f)? {
            let p = t.map(|i| m.vertices[&f.vertices[i]]);
            let uv = t.map(|i| f.corner_uvs[i]);
            let d1 = sub(p[1], p[0]);
            let d2 = sub(p[2], p[0]);
            let u1 = [(uv[1][0] - uv[0][0]) as f64, (uv[1][1] - uv[0][1]) as f64];
            let u2 = [(uv[2][0] - uv[0][0]) as f64, (uv[2][1] - uv[0][1]) as f64];
            let det = u1[0] * u2[1] - u1[1] * u2[0];
            let mut ts = [[0.; 4]; 3];
            for (k, item) in ts.iter_mut().enumerate() {
                let n = normals[ti][k].map(f64::from);
                let raw = if det.abs() > 1e-20 {
                    std::array::from_fn(|j| (d1[j] * u2[1] - d2[j] * u1[1]) / det)
                } else {
                    let axis = if n[0].abs() < 0.9 {
                        [1., 0., 0.]
                    } else {
                        [0., 1., 0.]
                    };
                    cross(axis, n)
                };
                let tangent = unit(std::array::from_fn(|j| raw[j] - n[j] * dot(n, raw)))?;
                let bitangent = if det.abs() > 1e-20 {
                    std::array::from_fn(|j| (d2[j] * u1[0] - d1[j] * u2[0]) / det)
                } else {
                    cross(n, tangent)
                };
                *item = [
                    tangent[0] as f32,
                    tangent[1] as f32,
                    tangent[2] as f32,
                    if dot(cross(n, tangent), bitangent) < 0. {
                        -1.
                    } else {
                        1.
                    },
                ];
            }
            out.push(ts);
            ti += 1;
        }
    }
    Ok(out)
}
pub fn glb(m: &PolyMesh, options: &Options) -> Result<Vec<u8>, ModelError> {
    validate(m)?;
    if m.faces.is_empty() || m.faces.len() > 65536 || options.pivot.iter().any(|x| !x.is_finite()) {
        return Err(invalid(
            "GLB requires nonempty mesh, <=65536 faces and finite pivot",
        ));
    }
    for mat in options.materials.values() {
        if mat
            .base_color
            .iter()
            .chain([&mat.metallic, &mat.roughness])
            .any(|x| !x.is_finite() || !(0.0..=1.).contains(x))
        {
            return Err(invalid("PBR factors must be in 0..1"));
        }
    }
    let normals = shading::corner_normals(m)?;
    let tangents = tangents(m)?;
    let mut groups = BTreeMap::<u32, Vec<(FaceId, [usize; 3], usize)>>::new();
    let mut index = 0;
    for (&id, f) in &m.faces {
        for tri in face_triangles(m, f)? {
            groups.entry(f.material).or_default().push((id, tri, index));
            index += 1;
        }
    }
    let mut data = vec![];
    let mut views = vec![];
    let mut accessors = vec![];
    let mut primitives = vec![];
    let mut materials = vec![];
    for (material, tris) in groups {
        let mat = options
            .materials
            .get(&material)
            .cloned()
            .unwrap_or_default();
        let mat_index = materials.len();
        materials.push(json!({"name":format!("material_{material}"),"pbrMetallicRoughness":{"baseColorFactor":mat.base_color,"metallicFactor":mat.metallic,"roughnessFactor":mat.roughness},"doubleSided":mat.double_sided,"alphaMode":if mat.base_color[3]<1. || m.faces.iter().any(|(id,f)| f.material==material && m.game_attributes.colors.get(id).is_some_and(|c|c.iter().any(|v|v[3]<1.))) {"BLEND"}else{"OPAQUE"}}));
        let (mut pos, mut ns, mut ts, mut uv0, mut uv1, mut colors) =
            (vec![], vec![], vec![], vec![], vec![], vec![]);
        for (id, tri, ti) in tris {
            let f = &m.faces[&id];
            for (k, corner) in tri.into_iter().enumerate() {
                let p = m.vertices[&f.vertices[corner]];
                let p = std::array::from_fn::<_, 3, _>(|j| p[j] - options.pivot[j]);
                if p.iter().any(|x| !x.is_finite()) {
                    return Err(invalid("pivot-relative position overflow"));
                }
                pos.push(p.to_vec());
                ns.push(normals[ti][k].to_vec());
                ts.push(tangents[ti][k].to_vec());
                uv0.push(f.corner_uvs[corner].to_vec());
                uv1.push(
                    m.game_attributes
                        .uv1
                        .get(&id)
                        .map_or([0.; 2], |v| v[corner])
                        .to_vec(),
                );
                colors.push(
                    m.game_attributes
                        .colors
                        .get(&id)
                        .map_or([1.; 4], |v| v[corner])
                        .to_vec(),
                );
            }
        }
        let mut attributes = json!({});
        for (name, values, kind, bounds) in [
            ("POSITION", &pos, "VEC3", true),
            ("NORMAL", &ns, "VEC3", false),
            ("TANGENT", &ts, "VEC4", false),
            ("TEXCOORD_0", &uv0, "VEC2", false),
        ] {
            attributes[name] = json!(attribute(
                &mut data,
                &mut views,
                &mut accessors,
                values,
                kind,
                bounds
            ));
        }
        if !m.game_attributes.uv1.is_empty() {
            attributes["TEXCOORD_1"] = json!(attribute(
                &mut data,
                &mut views,
                &mut accessors,
                &uv1,
                "VEC2",
                false
            ));
        }
        if !m.game_attributes.colors.is_empty() {
            attributes["COLOR_0"] = json!(attribute(
                &mut data,
                &mut views,
                &mut accessors,
                &colors,
                "VEC4",
                false
            ));
        }
        primitives.push(json!({"attributes":attributes,"material":mat_index,"mode":4}));
    }
    let root = json!({"asset":{"version":"2.0","generator":"geometry owned mesh kernel"},"scene":0,"scenes":[{"nodes":[0]}],"nodes":[{"mesh":0,"name":"asset","rotation":[-std::f64::consts::FRAC_1_SQRT_2,0.,0.,std::f64::consts::FRAC_1_SQRT_2]}],"meshes":[{"primitives":primitives}],"materials":materials,"buffers":[{"byteLength":data.len()}],"bufferViews":views,"accessors":accessors});
    let mut json = serde_json::to_vec(&root).map_err(|e| invalid(e.to_string()))?;
    while json.len() % 4 != 0 {
        json.push(b' ');
    }
    while data.len() % 4 != 0 {
        data.push(0);
    }
    let size = 12 + 8 + json.len() + 8 + data.len();
    let size = u32::try_from(size).map_err(|_| unsupported("GLB exceeds u32 length"))?;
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
