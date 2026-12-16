//! Owned glTF 2.0 binary export. Split corners preserve material/UV/normal seams.
use super::*;
use serde_json::{Value, json};
mod textures;
pub use textures::{EmbeddedTextures, validate_embedded_textures};
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AlphaMode {
    #[default]
    Opaque,
    Mask,
    Blend,
}
/// External URI relative to the GLB; resources must be distributed beside the asset.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TextureReference {
    pub uri: String,
    #[serde(default)]
    pub tex_coord: u32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Material {
    pub base_color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    pub double_sided: bool,
    #[serde(default)]
    pub alpha_mode: Option<AlphaMode>,
    #[serde(default = "default_cutoff")]
    pub alpha_cutoff: f32,
    #[serde(default)]
    pub base_color_texture: Option<TextureReference>,
    #[serde(default)]
    pub metallic_roughness_texture: Option<TextureReference>,
    #[serde(default)]
    pub normal_texture: Option<TextureReference>,
}
fn default_cutoff() -> f32 {
    0.5
}
impl Default for Material {
    fn default() -> Self {
        Self {
            base_color: [0.7, 0.7, 0.7, 1.],
            metallic: 0.,
            roughness: 0.8,
            double_sided: false,
            alpha_mode: None,
            alpha_cutoff: 0.5,
            base_color_texture: None,
            metallic_roughness_texture: None,
            normal_texture: None,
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
fn push_accessor(
    views: &mut Vec<Value>,
    accessors: &mut Vec<Value>,
    byte_offset: usize,
    byte_length: usize,
    count: usize,
    kind: &str,
    bounds: Option<([f32; 3], [f32; 3])>,
) -> usize {
    let view = views.len();
    views.push(json!({
        "buffer": 0,
        "byteOffset": byte_offset,
        "byteLength": byte_length,
        "target": 34962
    }));
    let id = accessors.len();
    let mut a = json!({
        "bufferView": view,
        "componentType": 5126,
        "count": count,
        "type": kind
    });
    if let Some((lo, hi)) = bounds {
        a["min"] = json!(lo);
        a["max"] = json!(hi);
    }
    accessors.push(a);
    id
}
fn fallback_frame(normal: [f32; 3]) -> Result<[f32; 4], ModelError> {
    let n = unit(normal.map(f64::from))?;
    let axis = if n[0].abs() < 0.9 {
        [1., 0., 0.]
    } else {
        [0., 1., 0.]
    };
    let t = unit(cross(axis, n))?;
    Ok([t[0] as f32, t[1] as f32, t[2] as f32, 1.])
}
/// MikkTSpace reference algorithm (mikktspace crate), using split normals and UV0.
/// Degenerate UVs are rejected: normal-map frames require a defined parameterization.
fn mikk_tangents_with(
    m: &PolyMesh,
    normals: &[[[f32; 3]; 3]],
    face_tris: &[(FaceId, [usize; 3])],
) -> Result<Vec<[[f32; 4]; 3]>, ModelError> {
    let triangles: Vec<ExportTriangle> = face_tris
        .iter()
        .enumerate()
        .map(|(index, &(id, tri))| (id, tri, index))
        .collect();
    mikk_tangents_for(m, normals, &triangles)
}
pub(crate) type ExportTriangle = (FaceId, [usize; 3], usize);
/// The caller supplies triangles and normals from the same immutable validated
/// mesh. Material subsets retain their source triangle order and independent
/// MikkTSpace domains.
fn mikk_tangents_for(
    m: &PolyMesh,
    normals: &[[[f32; 3]; 3]],
    triangles: &[ExportTriangle],
) -> Result<Vec<[[f32; 4]; 3]>, ModelError> {
    struct Geometry {
        positions: Vec<[[f32; 3]; 3]>,
        normals: Vec<[[f32; 3]; 3]>,
        uvs: Vec<[[f32; 2]; 3]>,
        output: Vec<[[f32; 4]; 3]>,
    }
    impl mikktspace::Geometry for Geometry {
        fn num_faces(&self) -> usize {
            self.positions.len()
        }
        fn num_vertices_of_face(&self, _: usize) -> usize {
            3
        }
        fn position(&self, f: usize, v: usize) -> [f32; 3] {
            self.positions[f][v]
        }
        fn normal(&self, f: usize, v: usize) -> [f32; 3] {
            self.normals[f][v]
        }
        fn tex_coord(&self, f: usize, v: usize) -> [f32; 2] {
            self.uvs[f][v]
        }
        fn set_tangent_encoded(&mut self, t: [f32; 4], f: usize, v: usize) {
            self.output[f][v] = t;
        }
    }
    let count = triangles.len();
    let mut g = Geometry {
        positions: Vec::with_capacity(count),
        normals: Vec::with_capacity(count),
        uvs: Vec::with_capacity(count),
        output: Vec::with_capacity(count),
    };
    for &(id, t, ti) in triangles {
        let f = &m.faces[&id];
        let n = normals[ti];
        g.normals.push(n);
        let uv = t.map(|i| f.corner_uvs[i]);
        let det = (uv[1][0] as f64 - uv[0][0] as f64) * (uv[2][1] as f64 - uv[0][1] as f64)
            - (uv[1][1] as f64 - uv[0][1] as f64) * (uv[2][0] as f64 - uv[0][0] as f64);
        if det.abs() <= 1e-20 {
            return Err(invalid("MikkTSpace requires nondegenerate UV0 triangles"));
        }
        g.positions.push(t.map(|i| m.vertices[&f.vertices[i]]));
        g.uvs.push(uv);
        g.output.push([[f32::NAN; 4]; 3]);
    }
    if !mikktspace::generate_tangents(&mut g)
        || g.output.iter().flatten().flatten().any(|v| !v.is_finite())
    {
        return Err(invalid("MikkTSpace tangent generation failed"));
    }
    // Mikk's f32 angle weighting can return a finite zero vector at a very
    // narrow corner even with nonzero UV/world area. Success alone is insufficient.
    for (triangle, ns) in g.output.iter_mut().zip(&g.normals) {
        for (frame, &normal) in triangle.iter_mut().zip(ns) {
            let n = unit(normal.map(f64::from))?;
            let raw = [frame[0] as f64, frame[1] as f64, frame[2] as f64];
            let length = dot(raw, raw).sqrt();
            let orthogonal = dot(raw, n);
            if !length.is_finite()
                || (length - 1.).abs() > 1e-3
                || orthogonal.abs() > 1e-3
                || ![-1., 1.].contains(&frame[3])
            {
                return Err(unsupported(
                    "MikkTSpace produced an unsupported nonunit or nonorthogonal tangent frame",
                ));
            }
            let tangent = unit(std::array::from_fn(|k| raw[k] - n[k] * orthogonal))?;
            frame[..3].copy_from_slice(&tangent.map(|x| x as f32));
        }
    }
    Ok(g.output)
}
/// MikkTSpace frames for valid UVs; deterministic orthogonal frames for degenerate
/// UVs or unsupported Mikk frames. Fallback frames are not normal-map compatible.
pub fn tangents(m: &PolyMesh) -> Result<Vec<[[f32; 4]; 3]>, ModelError> {
    validate(m)?;
    let (normals, face_tris) = shading::corner_normals_with_face_triangles(m)?;
    match mikk_tangents_with(m, &normals, &face_tris) {
        Ok(t) => Ok(t),
        Err(_) => normals
            .into_iter()
            .map(|ns| {
                let mut result = [[0.; 4]; 3];
                for (i, n) in ns.into_iter().enumerate() {
                    result[i] = fallback_frame(n)?;
                }
                Ok(result)
            })
            .collect(),
    }
}
/// Per-material exporter frames; callers retain the immutable source normal indices.
#[allow(clippy::type_complexity)]
pub(crate) fn material_tangent_frames(
    m: &PolyMesh,
    normals: &[[[f32; 3]; 3]],
    triangles: &[ExportTriangle],
    normal_map_required: bool,
) -> Result<(Vec<[[f32; 4]; 3]>, bool), ModelError> {
    match mikk_tangents_for(m, normals, triangles) {
        Ok(frames) => Ok((frames, true)),
        Err(error) if normal_map_required => Err(error),
        Err(_) => Ok((
            triangles
                .iter()
                .map(|(_, _, ti)| {
                    let mut triangle = [[0.; 4]; 3];
                    for (i, &n) in normals[*ti].iter().enumerate() {
                        triangle[i] = fallback_frame(n)?;
                    }
                    Ok(triangle)
                })
                .collect::<Result<Vec<_>, ModelError>>()?,
            false,
        )),
    }
}
pub fn glb(m: &PolyMesh, options: &Options) -> Result<Vec<u8>, ModelError> {
    glb_with_textures(m, options, &EmbeddedTextures::new())
}
/// Export explicit, bounded PNG assets without accessing the filesystem or network.
/// An empty map retains the external-URI behavior of [`glb`].
pub fn glb_with_textures(
    m: &PolyMesh,
    options: &Options,
    textures: &EmbeddedTextures,
) -> Result<Vec<u8>, ModelError> {
    validate(m)?;
    validate_embedded_textures(m, options, textures)?;
    glb_encoded(m, options, textures)
}
/// Same-call reuse after an assembly exporter has validated its immutable part
/// meshes. Public entry points always validate arbitrary caller-owned meshes.
pub(super) fn glb_validated(m: &PolyMesh, options: &Options) -> Result<Vec<u8>, ModelError> {
    glb_encoded(m, options, &EmbeddedTextures::new())
}
/// Shared authored option guards for encoding and independent saved-file checks.
pub(crate) fn validate_options(m: &PolyMesh, options: &Options) -> Result<(), ModelError> {
    if m.faces.is_empty() || m.faces.len() > 65536 || options.pivot.iter().any(|x| !x.is_finite()) {
        return Err(invalid(
            "GLB requires nonempty mesh, <=65536 faces and finite pivot",
        ));
    }
    let used = m
        .faces
        .values()
        .map(|f| f.material)
        .collect::<BTreeSet<_>>();
    for (&material, mat) in options.materials.iter().filter(|(id, _)| used.contains(id)) {
        if !mat.alpha_cutoff.is_finite() || !(0.0..=1.).contains(&mat.alpha_cutoff) {
            return Err(invalid("alpha cutoff must be in 0..1"));
        }
        for texture in [
            &mat.base_color_texture,
            &mat.metallic_roughness_texture,
            &mat.normal_texture,
        ]
        .into_iter()
        .flatten()
        {
            if texture.uri.is_empty()
                || texture.uri.len() > 4096
                || texture.uri.chars().any(char::is_control)
                || texture.tex_coord > 1
            {
                return Err(invalid("texture needs bounded URI and UV channel 0 or 1"));
            }
            if texture.tex_coord == 1
                && m.faces.iter().any(|(id, f)| {
                    f.material == material && !m.game_attributes.uv1.contains_key(id)
                })
            {
                return Err(invalid(
                    "texture UV1 requires UV1 on every face using its material",
                ));
            }
        }
        if mat
            .normal_texture
            .as_ref()
            .is_some_and(|t| t.tex_coord != 0)
        {
            return Err(unsupported(
                "normal textures require UV0 MikkTSpace tangents",
            ));
        }

        if mat
            .base_color
            .iter()
            .chain([&mat.metallic, &mat.roughness])
            .any(|x| !x.is_finite() || !(0.0..=1.).contains(x))
        {
            return Err(invalid("PBR factors must be in 0..1"));
        }
    }
    Ok(())
}
fn glb_encoded(
    m: &PolyMesh,
    options: &Options,
    embedded: &EmbeddedTextures,
) -> Result<Vec<u8>, ModelError> {
    validate_options(m, options)?;
    let (normals, face_tris) = shading::corner_normals_with_face_triangles(m)?;
    let total_corners = face_tris.len() * 3;
    let has_uv1 = !m.game_attributes.uv1.is_empty();
    let has_colors = !m.game_attributes.colors.is_empty();
    let mut groups = BTreeMap::<u32, Vec<ExportTriangle>>::new();
    for (index, (id, tri)) in face_tris.into_iter().enumerate() {
        groups
            .entry(m.faces[&id].material)
            .or_default()
            .push((id, tri, index));
    }
    let bytes_per_corner =
        12 + 12 + 8 + 16 + if has_uv1 { 8 } else { 0 } + if has_colors { 16 } else { 0 };
    let mut data = Vec::with_capacity(total_corners * bytes_per_corner);
    let mut views = vec![];
    let mut accessors = vec![];
    let mut primitives = vec![];
    let mut materials = vec![];
    let mut images = vec![];
    let mut textures = vec![];
    let mut embedded_images: Vec<(&[u8], usize)> = vec![];
    for (material, tris) in groups {
        let mat = options
            .materials
            .get(&material)
            .cloned()
            .unwrap_or_default();
        let (tangents, mikk_compatible) =
            material_tangent_frames(m, &normals, &tris, mat.normal_texture.is_some())?;
        let mat_index = materials.len();
        let mut value = json!({"name":format!("material_{material}"),"pbrMetallicRoughness":{"baseColorFactor":mat.base_color,"metallicFactor":mat.metallic,"roughnessFactor":mat.roughness},"doubleSided":mat.double_sided,"alphaMode":mat.alpha_mode.clone().unwrap_or_else(|| if mat.base_color[3]<1. || (has_colors && m.faces.iter().any(|(id,f)| f.material==material && m.game_attributes.colors.get(id).is_some_and(|c|c.iter().any(|v|v[3]<1.)))) { AlphaMode::Blend } else { AlphaMode::Opaque })});
        if mat.alpha_mode == Some(AlphaMode::Mask) {
            value["alphaCutoff"] = json!(mat.alpha_cutoff);
        }
        for (texture, name, pbr) in [
            (&mat.base_color_texture, "baseColorTexture", true),
            (
                &mat.metallic_roughness_texture,
                "metallicRoughnessTexture",
                true,
            ),
            (&mat.normal_texture, "normalTexture", false),
        ] {
            if let Some(texture) = texture {
                let image_index = if let Some(bytes) = embedded.get(&texture.uri) {
                    if let Some((_, index)) = embedded_images
                        .iter()
                        .find(|(prior, _)| *prior == bytes.as_slice())
                    {
                        *index
                    } else {
                        while data.len() % 4 != 0 {
                            data.push(0);
                        }
                        let view = views.len();
                        views.push(
                            json!({"buffer":0,"byteOffset":data.len(),"byteLength":bytes.len()}),
                        );
                        data.extend_from_slice(bytes);
                        while data.len() % 4 != 0 {
                            data.push(0);
                        }
                        let index = images.len();
                        images.push(json!({"bufferView":view,"mimeType":"image/png"}));
                        embedded_images.push((bytes, index));
                        index
                    }
                } else {
                    let index = images.len();
                    images.push(json!({"uri":texture.uri}));
                    index
                };
                let index = textures.len();
                textures.push(json!({"source":image_index}));
                let info = json!({"index":index,"texCoord":texture.tex_coord});
                if pbr {
                    value["pbrMetallicRoughness"][name] = info;
                } else {
                    value[name] = info;
                }
            }
        }
        materials.push(value);
        let corner_count = tris.len() * 3;
        let pos_len = corner_count * 12;
        let norm_len = corner_count * 12;
        let uv0_len = corner_count * 8;
        let tan_len = corner_count * 16;
        let uv1_len = if has_uv1 { corner_count * 8 } else { 0 };
        let col_len = if has_colors { corner_count * 16 } else { 0 };
        let base_offset = data.len();
        data.resize(
            base_offset + pos_len + norm_len + uv0_len + tan_len + uv1_len + col_len,
            0,
        );
        let (pos_bytes, rest) = data[base_offset..].split_at_mut(pos_len);
        let (norm_bytes, rest) = rest.split_at_mut(norm_len);
        let (uv0_bytes, rest) = rest.split_at_mut(uv0_len);
        let (tan_bytes, rest) = rest.split_at_mut(tan_len);
        let (uv1_bytes, col_bytes) = rest.split_at_mut(uv1_len);
        let mut pos_min = [f32::INFINITY; 3];
        let mut pos_max = [f32::NEG_INFINITY; 3];
        let mut c_idx = 0usize;
        for (local_ti, (id, tri, ti)) in tris.into_iter().enumerate() {
            let f = &m.faces[&id];
            let face_uv1 = if has_uv1 {
                m.game_attributes.uv1.get(&id)
            } else {
                None
            };
            let face_colors = if has_colors {
                m.game_attributes.colors.get(&id)
            } else {
                None
            };
            for (k, corner) in tri.into_iter().enumerate() {
                let raw_p = m.vertices[&f.vertices[corner]];
                let p = [
                    raw_p[0] - options.pivot[0],
                    raw_p[1] - options.pivot[1],
                    raw_p[2] - options.pivot[2],
                ];
                if !p[0].is_finite() || !p[1].is_finite() || !p[2].is_finite() {
                    return Err(invalid("pivot-relative position overflow"));
                }
                for j in 0..3 {
                    pos_min[j] = pos_min[j].min(p[j]);
                    pos_max[j] = pos_max[j].max(p[j]);
                }
                let o12 = c_idx * 12;
                pos_bytes[o12..o12 + 4].copy_from_slice(&p[0].to_le_bytes());
                pos_bytes[o12 + 4..o12 + 8].copy_from_slice(&p[1].to_le_bytes());
                pos_bytes[o12 + 8..o12 + 12].copy_from_slice(&p[2].to_le_bytes());

                let n = normals[ti][k];
                norm_bytes[o12..o12 + 4].copy_from_slice(&n[0].to_le_bytes());
                norm_bytes[o12 + 4..o12 + 8].copy_from_slice(&n[1].to_le_bytes());
                norm_bytes[o12 + 8..o12 + 12].copy_from_slice(&n[2].to_le_bytes());

                let uv = f.corner_uvs[corner];
                let o8 = c_idx * 8;
                uv0_bytes[o8..o8 + 4].copy_from_slice(&uv[0].to_le_bytes());
                uv0_bytes[o8 + 4..o8 + 8].copy_from_slice(&uv[1].to_le_bytes());

                let t = tangents[local_ti][k];
                let o16 = c_idx * 16;
                tan_bytes[o16..o16 + 4].copy_from_slice(&t[0].to_le_bytes());
                tan_bytes[o16 + 4..o16 + 8].copy_from_slice(&t[1].to_le_bytes());
                tan_bytes[o16 + 8..o16 + 12].copy_from_slice(&t[2].to_le_bytes());
                tan_bytes[o16 + 12..o16 + 16].copy_from_slice(&t[3].to_le_bytes());

                if has_uv1 {
                    let u1 = face_uv1.map_or([0.; 2], |v| v[corner]);
                    uv1_bytes[o8..o8 + 4].copy_from_slice(&u1[0].to_le_bytes());
                    uv1_bytes[o8 + 4..o8 + 8].copy_from_slice(&u1[1].to_le_bytes());
                }
                if has_colors {
                    let col = face_colors.map_or([1.; 4], |v| v[corner]);
                    col_bytes[o16..o16 + 4].copy_from_slice(&col[0].to_le_bytes());
                    col_bytes[o16 + 4..o16 + 8].copy_from_slice(&col[1].to_le_bytes());
                    col_bytes[o16 + 8..o16 + 12].copy_from_slice(&col[2].to_le_bytes());
                    col_bytes[o16 + 12..o16 + 16].copy_from_slice(&col[3].to_le_bytes());
                }
                c_idx += 1;
            }
        }
        let mut attributes = json!({});
        let mut cursor = base_offset;
        attributes["POSITION"] = json!(push_accessor(
            &mut views,
            &mut accessors,
            cursor,
            pos_len,
            corner_count,
            "VEC3",
            Some((pos_min, pos_max)),
        ));
        cursor += pos_len;
        attributes["NORMAL"] = json!(push_accessor(
            &mut views,
            &mut accessors,
            cursor,
            norm_len,
            corner_count,
            "VEC3",
            None,
        ));
        cursor += norm_len;
        attributes["TEXCOORD_0"] = json!(push_accessor(
            &mut views,
            &mut accessors,
            cursor,
            uv0_len,
            corner_count,
            "VEC2",
            None,
        ));
        cursor += uv0_len;
        attributes["TANGENT"] = json!(push_accessor(
            &mut views,
            &mut accessors,
            cursor,
            tan_len,
            corner_count,
            "VEC4",
            None,
        ));
        cursor += tan_len;
        if has_uv1 {
            attributes["TEXCOORD_1"] = json!(push_accessor(
                &mut views,
                &mut accessors,
                cursor,
                uv1_len,
                corner_count,
                "VEC2",
                None,
            ));
            cursor += uv1_len;
        }
        if has_colors {
            attributes["COLOR_0"] = json!(push_accessor(
                &mut views,
                &mut accessors,
                cursor,
                col_len,
                corner_count,
                "VEC4",
                None,
            ));
        }
        primitives.push(json!({"attributes":attributes,"material":mat_index,"mode":4,"extras":{"geometryTangentSpace":if mikk_compatible {"MIKKTSPACE"}else{"ORTHOGONAL_FALLBACK"}}}));
    }
    let mut root = json!({"asset":{"version":"2.0","generator":"geometry owned mesh kernel"},"scene":0,"scenes":[{"nodes":[0]}],"nodes":[{"mesh":0,"name":"asset","rotation":[-std::f64::consts::FRAC_1_SQRT_2,0.,0.,std::f64::consts::FRAC_1_SQRT_2]}],"meshes":[{"primitives":primitives}],"materials":materials,"buffers":[{"byteLength":data.len()}],"bufferViews":views,"accessors":accessors});
    if !images.is_empty() {
        root["images"] = json!(images);
        root["textures"] = json!(textures);
    }
    let mut json = serde_json::to_vec(&root).map_err(|e| invalid(e.to_string()))?;
    while json.len() % 4 != 0 {
        json.push(b' ');
    }
    while data.len() % 4 != 0 {
        data.push(0);
    }
    let size = 12 + 8 + json.len() + 8 + data.len();
    let size = u32::try_from(size).map_err(|_| unsupported("GLB exceeds u32 length"))?;
    let mut out = Vec::with_capacity(size as usize);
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
