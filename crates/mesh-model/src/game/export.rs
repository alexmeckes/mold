//! Owned glTF 2.0 binary export. Split corners preserve material/UV/normal seams.
use super::*;
use serde_json::{Value, json};
mod textures;
pub use mold_runtime::{AlphaMode, ClearcoatSpec, Material, TextureReference, UvTransform};
pub use textures::{EmbeddedTextures, validate_embedded_textures};

pub struct BundleLod<'a> {
    pub level: usize,
    pub mesh: &'a PolyMesh,
}

pub struct BundleCollider<'a> {
    pub name: &'a str,
    pub kind: &'a str,
    pub mesh: &'a PolyMesh,
}

pub struct AssetBundle<'a> {
    pub asset_name: &'a str,
    pub lod0: &'a PolyMesh,
    pub lods: &'a [BundleLod<'a>],
    pub colliders: &'a [BundleCollider<'a>],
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
fn mesh_vertex_table(m: &PolyMesh) -> (crate::fast_hash::VertexLookup, Vec<[f32; 3]>) {
    (
        crate::fast_hash::VertexLookup::from_vertices(&m.vertices),
        m.vertices.values().copied().collect(),
    )
}
/// MikkTSpace reference algorithm (mikktspace crate), using split normals and UV0.
/// Degenerate UVs are rejected: normal-map frames require a defined parameterization.
fn mikk_tangents_with(
    m: &PolyMesh,
    normals: &[[[f32; 3]; 3]],
    face_tris: &[(FaceId, [usize; 3])],
) -> Result<Vec<[[f32; 4]; 3]>, ModelError> {
    let (v_lookup, v_positions) = mesh_vertex_table(m);
    let triangles: Vec<ExportTriangle> = face_tris
        .iter()
        .enumerate()
        .map(|(index, &(id, tri))| (id, tri, index))
        .collect();
    mikk_tangents_for_indexed(m, &v_lookup, &v_positions, normals, &triangles)
}
pub(crate) type ExportTriangle = (FaceId, [usize; 3], usize);
/// The caller supplies triangles and normals from the same immutable validated
/// mesh. Material subsets retain their source triangle order and independent
/// MikkTSpace domains.
fn mikk_tangents_for_indexed(
    m: &PolyMesh,
    v_lookup: &crate::fast_hash::VertexLookup,
    v_positions: &[[f32; 3]],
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
    let mut cached_face: Option<(FaceId, &PolyFace)> = None;
    for &(id, t, ti) in triangles {
        let f = match cached_face {
            Some((cid, cf)) if cid == id => cf,
            _ => {
                let cf = &m.faces[&id];
                cached_face = Some((id, cf));
                cf
            }
        };
        let n = normals[ti];
        g.normals.push(n);
        let uv = t.map(|i| f.corner_uvs[i]);
        let det = (uv[1][0] as f64 - uv[0][0] as f64) * (uv[2][1] as f64 - uv[0][1] as f64)
            - (uv[1][1] as f64 - uv[0][1] as f64) * (uv[2][0] as f64 - uv[0][0] as f64);
        if det.abs() <= 1e-20 {
            return Err(invalid("MikkTSpace requires nondegenerate UV0 triangles"));
        }
        g.positions.push(t.map(|i| {
            let ord = v_lookup.get(f.vertices[i]).expect("validated face vertex");
            v_positions[ord as usize]
        }));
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
/// Same as [`tangents`], reusing caller-validated `normals` and `face_tris`
/// without repeating mesh validation or triangulation.
pub(crate) fn tangents_with_normals(
    m: &PolyMesh,
    normals: &[[[f32; 3]; 3]],
    face_tris: &[(FaceId, [usize; 3])],
) -> Result<Vec<[[f32; 4]; 3]>, ModelError> {
    match mikk_tangents_with(m, normals, face_tris) {
        Ok(t) => Ok(t),
        Err(_) => normals
            .iter()
            .map(|ns| {
                let mut result = [[0.; 4]; 3];
                for (i, &n) in ns.iter().enumerate() {
                    result[i] = fallback_frame(n)?;
                }
                Ok(result)
            })
            .collect(),
    }
}
/// MikkTSpace frames for valid UVs; deterministic orthogonal frames for degenerate
/// UVs or unsupported Mikk frames. Fallback frames are not normal-map compatible.
pub fn tangents(m: &PolyMesh) -> Result<Vec<[[f32; 4]; 3]>, ModelError> {
    validate(m)?;
    let (normals, face_tris) = shading::corner_normals_with_face_triangles(m)?;
    tangents_with_normals(m, &normals, &face_tris)
}
/// Per-material exporter frames; callers retain the immutable source normal indices.
#[allow(clippy::type_complexity)]
pub(crate) fn material_tangent_frames(
    m: &PolyMesh,
    normals: &[[[f32; 3]; 3]],
    triangles: &[ExportTriangle],
    normal_map_required: bool,
) -> Result<(Vec<[[f32; 4]; 3]>, bool), ModelError> {
    let (v_lookup, v_positions) = mesh_vertex_table(m);
    material_tangent_frames_indexed(
        m,
        &v_lookup,
        &v_positions,
        normals,
        triangles,
        normal_map_required,
    )
}
#[allow(clippy::type_complexity)]
fn material_tangent_frames_indexed(
    m: &PolyMesh,
    v_lookup: &crate::fast_hash::VertexLookup,
    v_positions: &[[f32; 3]],
    normals: &[[[f32; 3]; 3]],
    triangles: &[ExportTriangle],
    normal_map_required: bool,
) -> Result<(Vec<[[f32; 4]; 3]>, bool), ModelError> {
    match mikk_tangents_for_indexed(m, v_lookup, v_positions, normals, triangles) {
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
/// Per-material tangent frames for multi-LOD game-asset bundles: uses exact
/// MikkTSpace frames on every valid corner and fills isolated narrow sliver
/// corners where Mikk's `f32` angle weighting degenerates with deterministic
/// unit orthogonal frames.
#[allow(clippy::type_complexity)]
fn bundle_tangent_frames_indexed(
    m: &PolyMesh,
    v_lookup: &crate::fast_hash::VertexLookup,
    v_positions: &[[f32; 3]],
    normals: &[[[f32; 3]; 3]],
    triangles: &[ExportTriangle],
) -> Result<(Vec<[[f32; 4]; 3]>, bool), ModelError> {
    if let Ok(frames) = mikk_tangents_for_indexed(m, v_lookup, v_positions, normals, triangles) {
        return Ok((frames, true));
    }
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
    let mut cached_face: Option<(FaceId, &PolyFace)> = None;
    for &(id, t, ti) in triangles {
        let f = match cached_face {
            Some((cid, cf)) if cid == id => cf,
            _ => {
                let cf = &m.faces[&id];
                cached_face = Some((id, cf));
                cf
            }
        };
        g.normals.push(normals[ti]);
        g.positions.push(t.map(|i| {
            let ord = v_lookup.get(f.vertices[i]).expect("validated face vertex");
            v_positions[ord as usize]
        }));
        g.uvs.push(t.map(|i| f.corner_uvs[i]));
        g.output.push([[f32::NAN; 4]; 3]);
    }
    let _ = mikktspace::generate_tangents(&mut g);
    let mut all_mikk = true;
    for (triangle, ns) in g.output.iter_mut().zip(&g.normals) {
        for (frame, &normal) in triangle.iter_mut().zip(ns) {
            let n = unit(normal.map(f64::from))?;
            let raw = [frame[0] as f64, frame[1] as f64, frame[2] as f64];
            let length = dot(raw, raw).sqrt();
            let orthogonal = dot(raw, n);
            if frame.iter().all(|v| v.is_finite())
                && length.is_finite()
                && (length - 1.).abs() <= 1e-3
                && orthogonal.abs() <= 1e-3
                && [-1., 1.].contains(&frame[3])
                && let Ok(tangent) = unit(std::array::from_fn(|k| raw[k] - n[k] * orthogonal))
            {
                frame[..3].copy_from_slice(&tangent.map(|x| x as f32));
            } else {
                *frame = fallback_frame(normal)?;
                all_mikk = false;
            }
        }
    }
    Ok((g.output, all_mikk))
}
fn validate_asset_name(asset_name: &str) -> Result<(), ModelError> {
    if asset_name.is_empty()
        || asset_name.chars().count() > 128
        || asset_name.chars().any(char::is_control)
    {
        return Err(invalid("asset_name must be nonempty and bounded"));
    }
    Ok(())
}
pub fn glb(m: &PolyMesh, options: &Options) -> Result<Vec<u8>, ModelError> {
    glb_named(m, options, "asset")
}
/// Export a single-mesh glTF 2.0 binary with an explicit root node name
/// (1..=128 non-control characters). `asset_name == "asset"` produces bytes
/// identical to [`glb`].
pub fn glb_named(
    mesh: &PolyMesh,
    options: &Options,
    asset_name: &str,
) -> Result<Vec<u8>, ModelError> {
    glb_with_textures_named(mesh, options, &EmbeddedTextures::new(), asset_name)
}
/// Export explicit, bounded PNG assets without accessing the filesystem or network.
/// An empty map retains the external-URI behavior of [`glb`].
pub fn glb_with_textures(
    m: &PolyMesh,
    options: &Options,
    textures: &EmbeddedTextures,
) -> Result<Vec<u8>, ModelError> {
    glb_with_textures_named(m, options, textures, "asset")
}
/// Export a single-mesh glTF 2.0 binary with explicit embedded PNG assets and
/// root node name (1..=128 non-control characters).
pub fn glb_with_textures_named(
    m: &PolyMesh,
    options: &Options,
    textures: &EmbeddedTextures,
    asset_name: &str,
) -> Result<Vec<u8>, ModelError> {
    validate_asset_name(asset_name)?;
    if !textures.is_empty() && spatial::cached_parallelism() > 1 {
        let (val_res, enc_res, tex_res) = std::thread::scope(|scope| {
            let tex_handle = scope.spawn(|| validate_embedded_textures(m, options, textures));
            let val_res = validate(m);
            let enc_res = if val_res.is_ok() {
                Some(glb_encoded_parts(m, options, textures, asset_name))
            } else {
                None
            };
            let tex_res = tex_handle
                .join()
                .expect("GLB texture validation worker panicked");
            (val_res, enc_res, tex_res)
        });
        val_res?;
        tex_res?;
        let (root, data, _) = enc_res.expect("encoded parts after ok validation")?;
        return pack_glb_container(&root, data);
    }
    validate(m)?;
    validate_embedded_textures(m, options, textures)?;
    glb_encoded(m, options, textures, asset_name)
}
/// Same-call reuse for `character_skin::export` after it has already validated
/// the immutable source mesh. Returns the glTF JSON root, 4-byte-aligned binary
/// buffer, and computed base corner normals in one pass (avoiding redundant
/// triangulation, JSON round-tripping, and binary buffer cloning).
#[allow(clippy::type_complexity)]
pub(crate) fn glb_parts_validated_with_textures(
    m: &PolyMesh,
    options: &Options,
    textures: &EmbeddedTextures,
    asset_name: &str,
) -> Result<(Value, Vec<u8>, Vec<[[f32; 3]; 3]>), ModelError> {
    validate_asset_name(asset_name)?;
    if !textures.is_empty() && spatial::cached_parallelism() > 1 {
        let (enc_res, tex_res) = std::thread::scope(|scope| {
            let tex_handle = scope.spawn(|| validate_embedded_textures(m, options, textures));
            let enc_res = glb_encoded_parts(m, options, textures, asset_name);
            let tex_res = tex_handle
                .join()
                .expect("GLB texture validation worker panicked");
            (enc_res, tex_res)
        });
        tex_res?;
        return enc_res;
    }
    validate_embedded_textures(m, options, textures)?;
    glb_encoded_parts(m, options, textures, asset_name)
}
/// Same-call reuse after an assembly exporter has validated its immutable part
/// meshes. Public entry points always validate arbitrary caller-owned meshes.
pub(super) fn glb_validated(m: &PolyMesh, options: &Options) -> Result<Vec<u8>, ModelError> {
    glb_encoded(m, options, &EmbeddedTextures::new(), "asset")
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
            &mat.occlusion_texture,
            &mat.emissive_texture,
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
        if mat
            .emissive_factor
            .iter()
            .any(|x| !x.is_finite() || !(0.0..=1.).contains(x))
        {
            return Err(invalid("emissive_factor must be finite in 0..1"));
        }
        if mat.normal_scale.is_some_and(|s| !s.is_finite() || s < 0.0) {
            return Err(invalid("normal_scale must be finite and nonnegative"));
        }
        if mat
            .occlusion_strength
            .is_some_and(|s| !s.is_finite() || !(0.0..=1.0).contains(&s))
        {
            return Err(invalid("occlusion_strength must be finite in 0..1"));
        }
        if mat
            .emissive_strength
            .is_some_and(|s| !s.is_finite() || s < 0.0)
        {
            return Err(invalid("emissive_strength must be finite and nonnegative"));
        }
        if let Some(tf) = mat.uv_transform
            && (!tf.offset[0].is_finite()
                || !tf.offset[1].is_finite()
                || !tf.rotation.is_finite()
                || !tf.scale[0].is_finite()
                || !tf.scale[1].is_finite())
        {
            return Err(invalid(
                "uv_transform offset, rotation, and scale must be finite",
            ));
        }
        if let Some(cc) = mat.clearcoat
            && (!cc.factor.is_finite()
                || !(0.0..=1.0).contains(&cc.factor)
                || !cc.roughness.is_finite()
                || !(0.0..=1.0).contains(&cc.roughness))
        {
            return Err(invalid(
                "clearcoat factor and roughness must be finite in 0..1",
            ));
        }
        if mat
            .transmission_factor
            .is_some_and(|t| !t.is_finite() || !(0.0..=1.0).contains(&t))
        {
            return Err(invalid("transmission_factor must be finite in 0..1"));
        }
        if mat
            .ior
            .is_some_and(|ior| !ior.is_finite() || (ior != 0.0 && ior < 1.0))
        {
            return Err(invalid("ior must be finite and >= 1.0 (or 0.0)"));
        }
        if mat
            .name
            .as_deref()
            .is_some_and(|n| n.is_empty() || n.len() > 256 || n.chars().any(char::is_control))
        {
            return Err(invalid("material name must be nonempty and bounded"));
        }
    }
    Ok(())
}
fn push_index_accessor(
    views: &mut Vec<Value>,
    accessors: &mut Vec<Value>,
    byte_offset: usize,
    byte_length: usize,
    count: usize,
) -> usize {
    let view = views.len();
    views.push(json!({
        "buffer": 0,
        "byteOffset": byte_offset,
        "byteLength": byte_length,
        "target": 34963
    }));
    let id = accessors.len();
    accessors.push(json!({
        "bufferView": view,
        "componentType": 5125,
        "count": count,
        "type": "SCALAR"
    }));
    id
}
#[allow(clippy::too_many_arguments)]
fn build_material_json<'a>(
    material_id: u32,
    mat: &Material,
    has_transparent_vertex_color: bool,
    embedded: &'a EmbeddedTextures,
    data: &mut Vec<u8>,
    views: &mut Vec<Value>,
    images: &mut Vec<Value>,
    textures: &mut Vec<Value>,
    embedded_images: &mut Vec<(&'a [u8], usize)>,
    extensions_used: &mut BTreeSet<&'static str>,
) -> Value {
    let fallback_name = format!("material_{material_id}");
    let mat_name = mat.name.as_deref().unwrap_or(&fallback_name);
    let alpha_mode = mat.alpha_mode.clone().unwrap_or_else(|| {
        if mat.base_color[3] < 1. || has_transparent_vertex_color {
            AlphaMode::Blend
        } else {
            AlphaMode::Opaque
        }
    });
    let mut value = json!({
        "name": mat_name,
        "pbrMetallicRoughness": {
            "baseColorFactor": mat.base_color,
            "metallicFactor": mat.metallic,
            "roughnessFactor": mat.roughness
        },
        "doubleSided": mat.double_sided,
        "alphaMode": alpha_mode
    });
    if mat.alpha_mode == Some(AlphaMode::Mask) {
        value["alphaCutoff"] = json!(mat.alpha_cutoff);
    }
    if mat.emissive_factor.iter().any(|&c| c > 0.0) {
        value["emissiveFactor"] = json!(mat.emissive_factor);
    }
    for (texture, name, pbr) in [
        (&mat.base_color_texture, "baseColorTexture", true),
        (
            &mat.metallic_roughness_texture,
            "metallicRoughnessTexture",
            true,
        ),
        (&mat.normal_texture, "normalTexture", false),
        (&mat.occlusion_texture, "occlusionTexture", false),
        (&mat.emissive_texture, "emissiveTexture", false),
    ] {
        if let Some(texture) = texture {
            let image_index = if let Some(bytes) = embedded.get(&texture.uri) {
                if let Some((_, index)) = embedded_images
                    .iter()
                    .find(|(prior, _)| *prior == bytes.as_slice())
                {
                    *index
                } else {
                    while !data.len().is_multiple_of(4) {
                        data.push(0);
                    }
                    let view = views.len();
                    views.push(
                        json!({"buffer": 0, "byteOffset": data.len(), "byteLength": bytes.len()}),
                    );
                    data.extend_from_slice(bytes);
                    while !data.len().is_multiple_of(4) {
                        data.push(0);
                    }
                    let index = images.len();
                    images.push(json!({"bufferView": view, "mimeType": "image/png"}));
                    embedded_images.push((bytes, index));
                    index
                }
            } else {
                let index = images.len();
                images.push(json!({"uri": texture.uri}));
                index
            };
            let index = textures.len();
            textures.push(json!({"source": image_index}));
            let mut info = json!({"index": index, "texCoord": texture.tex_coord});
            if !pbr
                && name == "normalTexture"
                && let Some(scale) = mat.normal_scale
            {
                info["scale"] = json!(scale);
            }
            if !pbr
                && name == "occlusionTexture"
                && let Some(strength) = mat.occlusion_strength
            {
                info["strength"] = json!(strength);
            }
            if let Some(tf) = mat.uv_transform {
                extensions_used.insert("KHR_texture_transform");
                info["extensions"] = json!({
                    "KHR_texture_transform": {
                        "offset": tf.offset,
                        "rotation": tf.rotation,
                        "scale": tf.scale
                    }
                });
            }
            if pbr {
                value["pbrMetallicRoughness"][name] = info;
            } else {
                value[name] = info;
            }
        }
    }
    let mut mat_extensions = serde_json::Map::new();
    if let Some(strength) = mat.emissive_strength {
        extensions_used.insert("KHR_materials_emissive_strength");
        mat_extensions.insert(
            "KHR_materials_emissive_strength".to_owned(),
            json!({ "emissiveStrength": strength }),
        );
    }
    if let Some(cc) = mat.clearcoat {
        extensions_used.insert("KHR_materials_clearcoat");
        mat_extensions.insert(
            "KHR_materials_clearcoat".to_owned(),
            json!({
                "clearcoatFactor": cc.factor,
                "clearcoatRoughnessFactor": cc.roughness
            }),
        );
    }
    if let Some(tf) = mat.transmission_factor {
        extensions_used.insert("KHR_materials_transmission");
        mat_extensions.insert(
            "KHR_materials_transmission".to_owned(),
            json!({ "transmissionFactor": tf }),
        );
    }
    if let Some(ior) = mat.ior {
        extensions_used.insert("KHR_materials_ior");
        mat_extensions.insert("KHR_materials_ior".to_owned(), json!({ "ior": ior }));
    }
    if !mat_extensions.is_empty() {
        value["extensions"] = Value::Object(mat_extensions);
    }
    value
}
fn pack_glb_container(root: &Value, mut data: Vec<u8>) -> Result<Vec<u8>, ModelError> {
    let mut json = serde_json::to_vec(root).map_err(|e| invalid(e.to_string()))?;
    while !json.len().is_multiple_of(4) {
        json.push(b' ');
    }
    while !data.len().is_multiple_of(4) {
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
#[allow(clippy::too_many_arguments)]
fn write_visual_primitive(
    m: &PolyMesh,
    v_lookup: &crate::fast_hash::VertexLookup,
    v_positions: &[[f32; 3]],
    options: &Options,
    normals: &[[[f32; 3]; 3]],
    tris: Vec<ExportTriangle>,
    tangents: &[[[f32; 4]; 3]],
    mikk_compatible: bool,
    mat_index: usize,
    has_uv1: bool,
    has_colors: bool,
    data: &mut Vec<u8>,
    views: &mut Vec<Value>,
    accessors: &mut Vec<Value>,
) -> Result<Value, ModelError> {
    while !data.len().is_multiple_of(4) {
        data.push(0);
    }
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
    struct CachedFace<'a> {
        id: FaceId,
        face: &'a PolyFace,
        uv1: Option<&'a [[f32; 2]]>,
        colors: Option<&'a [[f32; 4]]>,
    }
    let mut cached_face: Option<CachedFace<'_>> = None;
    for (local_ti, (id, tri, ti)) in tris.into_iter().enumerate() {
        let (f, face_uv1, face_colors) = match cached_face {
            Some(ref cf) if cf.id == id => (cf.face, cf.uv1, cf.colors),
            _ => {
                let face = &m.faces[&id];
                let uv1 = if has_uv1 {
                    m.game_attributes.uv1.get(&id).map(Vec::as_slice)
                } else {
                    None
                };
                let colors = if has_colors {
                    m.game_attributes.colors.get(&id).map(Vec::as_slice)
                } else {
                    None
                };
                cached_face = Some(CachedFace {
                    id,
                    face,
                    uv1,
                    colors,
                });
                (face, uv1, colors)
            }
        };
        for (k, corner) in tri.into_iter().enumerate() {
            let ord = v_lookup
                .get(f.vertices[corner])
                .expect("validated face vertex");
            let raw_p = v_positions[ord as usize];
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
        views,
        accessors,
        cursor,
        pos_len,
        corner_count,
        "VEC3",
        Some((pos_min, pos_max)),
    ));
    cursor += pos_len;
    attributes["NORMAL"] = json!(push_accessor(
        views,
        accessors,
        cursor,
        norm_len,
        corner_count,
        "VEC3",
        None,
    ));
    cursor += norm_len;
    attributes["TEXCOORD_0"] = json!(push_accessor(
        views,
        accessors,
        cursor,
        uv0_len,
        corner_count,
        "VEC2",
        None,
    ));
    cursor += uv0_len;
    attributes["TANGENT"] = json!(push_accessor(
        views,
        accessors,
        cursor,
        tan_len,
        corner_count,
        "VEC4",
        None,
    ));
    cursor += tan_len;
    if has_uv1 {
        attributes["TEXCOORD_1"] = json!(push_accessor(
            views,
            accessors,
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
            views,
            accessors,
            cursor,
            col_len,
            corner_count,
            "VEC4",
            None,
        ));
    }
    Ok(json!({
        "attributes": attributes,
        "material": mat_index,
        "mode": 4,
        "extras": {
            "geometryTangentSpace": if mikk_compatible { "MIKKTSPACE" } else { "ORTHOGONAL_FALLBACK" }
        }
    }))
}
fn glb_encoded(
    m: &PolyMesh,
    options: &Options,
    embedded: &EmbeddedTextures,
    asset_name: &str,
) -> Result<Vec<u8>, ModelError> {
    let (root, data, _) = glb_encoded_parts(m, options, embedded, asset_name)?;
    pack_glb_container(&root, data)
}
#[allow(clippy::type_complexity)]
fn glb_encoded_parts(
    m: &PolyMesh,
    options: &Options,
    embedded: &EmbeddedTextures,
    asset_name: &str,
) -> Result<(Value, Vec<u8>, Vec<[[f32; 3]; 3]>), ModelError> {
    validate_options(m, options)?;
    let (normals, face_tris) = shading::corner_normals_with_face_triangles(m)?;
    let total_corners = face_tris.len() * 3;
    let has_uv1 = !m.game_attributes.uv1.is_empty();
    let has_colors = !m.game_attributes.colors.is_empty();
    let mut groups = BTreeMap::<u32, Vec<ExportTriangle>>::new();
    let mut cached_face: Option<(FaceId, u32)> = None;
    for (index, (id, tri)) in face_tris.into_iter().enumerate() {
        let material = match cached_face {
            Some((cid, mat)) if cid == id => mat,
            _ => {
                let mat = m.faces[&id].material;
                cached_face = Some((id, mat));
                mat
            }
        };
        groups.entry(material).or_default().push((id, tri, index));
    }
    let (v_lookup, v_positions) = mesh_vertex_table(m);
    let group_vec: Vec<(u32, Vec<ExportTriangle>, Material)> = groups
        .into_iter()
        .map(|(material, tris)| {
            let mat = options
                .materials
                .get(&material)
                .cloned()
                .unwrap_or_default();
            (material, tris, mat)
        })
        .collect();
    let tangent_results: Vec<(Vec<[[f32; 4]; 3]>, bool)> =
        if group_vec.len() >= 2 && spatial::cached_parallelism() > 1 {
            std::thread::scope(|scope| {
                let v_lookup_ref = &v_lookup;
                let v_positions_ref = &v_positions;
                let normals_ref = &normals;
                let handles: Vec<_> = group_vec
                    .iter()
                    .skip(1)
                    .map(|(_, tris, mat)| {
                        let req = mat.normal_texture.is_some();
                        scope.spawn(move || {
                            material_tangent_frames_indexed(
                                m,
                                v_lookup_ref,
                                v_positions_ref,
                                normals_ref,
                                tris,
                                req,
                            )
                        })
                    })
                    .collect();
                let first = material_tangent_frames_indexed(
                    m,
                    v_lookup_ref,
                    v_positions_ref,
                    normals_ref,
                    &group_vec[0].1,
                    group_vec[0].2.normal_texture.is_some(),
                );
                let mut out = Vec::with_capacity(group_vec.len());
                out.push(first);
                for h in handles {
                    out.push(h.join().expect("GLB material tangent worker panicked"));
                }
                out
            })
            .into_iter()
            .collect::<Result<Vec<_>, _>>()?
        } else {
            group_vec
                .iter()
                .map(|(_, tris, mat)| {
                    material_tangent_frames_indexed(
                        m,
                        &v_lookup,
                        &v_positions,
                        &normals,
                        tris,
                        mat.normal_texture.is_some(),
                    )
                })
                .collect::<Result<Vec<_>, _>>()?
        };
    let bytes_per_corner =
        12 + 12 + 8 + 16 + if has_uv1 { 8 } else { 0 } + if has_colors { 16 } else { 0 };
    let embedded_bytes: usize = embedded.values().map(|b| (b.len() + 3) & !3).sum();
    let mut data = Vec::with_capacity(total_corners * bytes_per_corner + embedded_bytes);
    let mut views = Vec::with_capacity(group_vec.len() * 6 + embedded.len());
    let mut accessors = Vec::with_capacity(group_vec.len() * 6);
    let mut primitives = Vec::with_capacity(group_vec.len());
    let mut materials = Vec::with_capacity(group_vec.len());
    let mut images = Vec::with_capacity(embedded.len());
    let mut textures = Vec::with_capacity(embedded.len());
    let mut embedded_images: Vec<(&[u8], usize)> = Vec::with_capacity(embedded.len());
    let mut extensions_used = BTreeSet::<&'static str>::new();
    for ((material, tris, mat), (tangents, mikk_compatible)) in
        group_vec.into_iter().zip(tangent_results)
    {
        let mat_index = materials.len();
        let has_transparent_vertex_color = has_colors
            && m.game_attributes
                .colors
                .iter()
                .any(|(id, c)| m.faces[id].material == material && c.iter().any(|v| v[3] < 1.));
        let value = build_material_json(
            material,
            &mat,
            has_transparent_vertex_color,
            embedded,
            &mut data,
            &mut views,
            &mut images,
            &mut textures,
            &mut embedded_images,
            &mut extensions_used,
        );
        materials.push(value);
        primitives.push(write_visual_primitive(
            m,
            &v_lookup,
            &v_positions,
            options,
            &normals,
            tris,
            &tangents,
            mikk_compatible,
            mat_index,
            has_uv1,
            has_colors,
            &mut data,
            &mut views,
            &mut accessors,
        )?);
    }
    while !data.len().is_multiple_of(4) {
        data.push(0);
    }
    let mut root = json!({
        "asset": {"version": "2.0", "generator": "geometry owned mesh kernel"},
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": [{
            "mesh": 0,
            "name": asset_name,
            "rotation": [-std::f64::consts::FRAC_1_SQRT_2, 0., 0., std::f64::consts::FRAC_1_SQRT_2]
        }],
        "meshes": [{"primitives": primitives}],
        "materials": materials,
        "buffers": [{"byteLength": data.len()}],
        "bufferViews": views,
        "accessors": accessors
    });
    if !images.is_empty() {
        root["images"] = json!(images);
        root["textures"] = json!(textures);
    }
    if !extensions_used.is_empty() {
        root["extensionsUsed"] = json!(extensions_used.into_iter().collect::<Vec<_>>());
    }
    Ok((root, data, normals))
}

/// Export an engine-ready GLB bundle containing LOD0, optional additional LODs,
/// and named collision proxy meshes under a single Z-up->Y-up root node, with
/// one deduplicated PBR material/texture table shared across all visual LODs.
pub fn glb_bundle(
    bundle: &AssetBundle<'_>,
    options: &Options,
    textures: &EmbeddedTextures,
) -> Result<Vec<u8>, ModelError> {
    if bundle.asset_name.is_empty()
        || bundle.asset_name.chars().count() > 128
        || bundle.asset_name.chars().any(char::is_control)
    {
        return Err(invalid("bundle asset_name must be nonempty and bounded"));
    }
    validate(bundle.lod0)?;
    validate_options(bundle.lod0, options)?;
    let mut seen_lod_levels = BTreeSet::new();
    for lod in bundle.lods {
        if lod.level == 0 || !seen_lod_levels.insert(lod.level) {
            return Err(invalid("bundle LOD levels must be unique and > 0"));
        }
        validate(lod.mesh)?;
        validate_options(lod.mesh, options)?;
    }
    for collider in bundle.colliders {
        if collider.name.is_empty()
            || collider.name.chars().count() > 256
            || collider.name.chars().any(char::is_control)
            || collider.kind.is_empty()
            || collider.kind.chars().any(char::is_control)
        {
            return Err(invalid(
                "bundle collider needs nonempty bounded name and kind",
            ));
        }
        validate(collider.mesh)?;
        if collider.mesh.faces.is_empty() || collider.mesh.faces.len() > 65536 {
            return Err(invalid(
                "bundle collider mesh must be nonempty and <=65536 faces",
            ));
        }
    }

    let mut used_materials = BTreeSet::<u32>::new();
    for f in bundle.lod0.faces.values() {
        used_materials.insert(f.material);
    }
    for lod in bundle.lods {
        for f in lod.mesh.faces.values() {
            used_materials.insert(f.material);
        }
    }

    if !textures.is_empty() {
        let mut material_holder = PolyMesh::default();
        for (idx, &mat_id) in used_materials.iter().enumerate() {
            material_holder.faces.insert(
                FaceId(idx as u64 + 1),
                PolyFace {
                    vertices: vec![],
                    corner_uvs: vec![],
                    material: mat_id,
                    shading: FaceShading::Flat,
                    quad_diagonal: None,
                    hole_starts: vec![],
                    hole_names: vec![],
                },
            );
        }
        validate_embedded_textures(&material_holder, options, textures)?;
    }

    let mut data = Vec::<u8>::new();
    let mut views = Vec::<Value>::new();
    let mut accessors = Vec::<Value>::new();
    let mut materials = Vec::<Value>::new();
    let mut images = Vec::<Value>::new();
    let mut texture_entries = Vec::<Value>::new();
    let mut embedded_images: Vec<(&[u8], usize)> = Vec::new();
    let mut extensions_used = BTreeSet::<&'static str>::new();
    let mut material_indices = BTreeMap::<u32, usize>::new();

    let all_visual_meshes: Vec<(usize, &PolyMesh)> = std::iter::once((0usize, bundle.lod0))
        .chain(bundle.lods.iter().map(|lod| (lod.level, lod.mesh)))
        .collect();

    for &mat_id in &used_materials {
        let mat = options.materials.get(&mat_id).cloned().unwrap_or_default();
        let has_transparent_vertex_color = all_visual_meshes.iter().any(|&(_, mesh)| {
            !mesh.game_attributes.colors.is_empty()
                && mesh.faces.iter().any(|(id, f)| {
                    f.material == mat_id
                        && mesh
                            .game_attributes
                            .colors
                            .get(id)
                            .is_some_and(|c| c.iter().any(|v| v[3] < 1.))
                })
        });
        let mat_index = materials.len();
        let value = build_material_json(
            mat_id,
            &mat,
            has_transparent_vertex_color,
            textures,
            &mut data,
            &mut views,
            &mut images,
            &mut texture_entries,
            &mut embedded_images,
            &mut extensions_used,
        );
        materials.push(value);
        material_indices.insert(mat_id, mat_index);
    }

    let mut meshes = Vec::<Value>::new();
    let mut nodes = vec![Value::Null]; // slot 0 reserved for root node
    let mut child_nodes = Vec::<usize>::new();

    for (lod_level, mesh) in all_visual_meshes {
        let mesh_name = format!("{}_LOD{lod_level}", bundle.asset_name);
        let (normals, face_tris) = shading::corner_normals_with_face_triangles(mesh)?;
        let tri_count = face_tris.len();
        let has_uv1 = !mesh.game_attributes.uv1.is_empty();
        let has_colors = !mesh.game_attributes.colors.is_empty();
        let mut groups = BTreeMap::<u32, Vec<ExportTriangle>>::new();
        let mut cached_face: Option<(FaceId, u32)> = None;
        for (index, (id, tri)) in face_tris.into_iter().enumerate() {
            let material = match cached_face {
                Some((cid, mat)) if cid == id => mat,
                _ => {
                    let mat = mesh.faces[&id].material;
                    cached_face = Some((id, mat));
                    mat
                }
            };
            groups.entry(material).or_default().push((id, tri, index));
        }
        let (v_lookup, v_positions) = mesh_vertex_table(mesh);
        let group_vec: Vec<(u32, Vec<ExportTriangle>)> = groups.into_iter().collect();
        let tangent_results: Vec<(Vec<[[f32; 4]; 3]>, bool)> =
            if group_vec.len() >= 2 && spatial::cached_parallelism() > 1 {
                std::thread::scope(|scope| {
                    let v_lookup_ref = &v_lookup;
                    let v_positions_ref = &v_positions;
                    let normals_ref = &normals;
                    let handles: Vec<_> = group_vec
                        .iter()
                        .skip(1)
                        .map(|(_, tris)| {
                            scope.spawn(move || {
                                bundle_tangent_frames_indexed(
                                    mesh,
                                    v_lookup_ref,
                                    v_positions_ref,
                                    normals_ref,
                                    tris,
                                )
                            })
                        })
                        .collect();
                    let first = bundle_tangent_frames_indexed(
                        mesh,
                        v_lookup_ref,
                        v_positions_ref,
                        normals_ref,
                        &group_vec[0].1,
                    );
                    let mut out = Vec::with_capacity(group_vec.len());
                    out.push(first);
                    for h in handles {
                        out.push(h.join().expect("GLB bundle tangent worker panicked"));
                    }
                    out
                })
                .into_iter()
                .collect::<Result<Vec<_>, _>>()?
            } else {
                group_vec
                    .iter()
                    .map(|(_, tris)| {
                        bundle_tangent_frames_indexed(mesh, &v_lookup, &v_positions, &normals, tris)
                    })
                    .collect::<Result<Vec<_>, _>>()?
            };
        let mut primitives = Vec::with_capacity(group_vec.len());
        for ((mat_id, tris), (tangents, mikk_compatible)) in
            group_vec.into_iter().zip(tangent_results)
        {
            let mat_index = material_indices[&mat_id];
            primitives.push(write_visual_primitive(
                mesh,
                &v_lookup,
                &v_positions,
                options,
                &normals,
                tris,
                &tangents,
                mikk_compatible,
                mat_index,
                has_uv1,
                has_colors,
                &mut data,
                &mut views,
                &mut accessors,
            )?);
        }
        let mesh_index = meshes.len();
        meshes.push(json!({
            "name": mesh_name,
            "primitives": primitives,
            "extras": {
                "mold_role": "lod",
                "lod_level": lod_level,
                "triangle_count": tri_count
            }
        }));
        let node_index = nodes.len();
        nodes.push(json!({
            "name": mesh_name,
            "mesh": mesh_index,
            "extras": {
                "mold_role": "lod",
                "lod_level": lod_level,
                "triangle_count": tri_count
            }
        }));
        child_nodes.push(node_index);
    }

    for collider in bundle.colliders {
        let (normals, face_tris) = shading::corner_normals_with_face_triangles(collider.mesh)?;
        let tri_count = face_tris.len();
        let corner_count = tri_count * 3;
        while !data.len().is_multiple_of(4) {
            data.push(0);
        }
        let pos_len = corner_count * 12;
        let norm_len = corner_count * 12;
        let idx_len = corner_count * 4;
        let base_offset = data.len();
        data.resize(base_offset + pos_len + norm_len + idx_len, 0);
        let (pos_bytes, rest) = data[base_offset..].split_at_mut(pos_len);
        let (norm_bytes, idx_bytes) = rest.split_at_mut(norm_len);
        let mut pos_min = [f32::INFINITY; 3];
        let mut pos_max = [f32::NEG_INFINITY; 3];
        let mut c_idx = 0usize;
        let (v_lookup, v_positions) = mesh_vertex_table(collider.mesh);
        let mut cached_face: Option<(FaceId, &PolyFace)> = None;
        for (ti, (id, tri)) in face_tris.into_iter().enumerate() {
            let f = match cached_face {
                Some((cid, cf)) if cid == id => cf,
                _ => {
                    let cf = &collider.mesh.faces[&id];
                    cached_face = Some((id, cf));
                    cf
                }
            };
            for (k, corner) in tri.into_iter().enumerate() {
                let ord = v_lookup
                    .get(f.vertices[corner])
                    .expect("validated collider vertex");
                let raw_p = v_positions[ord as usize];
                let p = [
                    raw_p[0] - options.pivot[0],
                    raw_p[1] - options.pivot[1],
                    raw_p[2] - options.pivot[2],
                ];
                if !p[0].is_finite() || !p[1].is_finite() || !p[2].is_finite() {
                    return Err(invalid("collider pivot-relative position overflow"));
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

                let o4 = c_idx * 4;
                let idx = u32::try_from(c_idx)
                    .map_err(|_| unsupported("collider index count exceeds u32"))?;
                idx_bytes[o4..o4 + 4].copy_from_slice(&idx.to_le_bytes());
                c_idx += 1;
            }
        }
        let mut cursor = base_offset;
        let pos_acc = push_accessor(
            &mut views,
            &mut accessors,
            cursor,
            pos_len,
            corner_count,
            "VEC3",
            Some((pos_min, pos_max)),
        );
        cursor += pos_len;
        let norm_acc = push_accessor(
            &mut views,
            &mut accessors,
            cursor,
            norm_len,
            corner_count,
            "VEC3",
            None,
        );
        cursor += norm_len;
        let idx_acc =
            push_index_accessor(&mut views, &mut accessors, cursor, idx_len, corner_count);

        let mesh_index = meshes.len();
        meshes.push(json!({
            "name": collider.name,
            "primitives": [{
                "attributes": {
                    "POSITION": pos_acc,
                    "NORMAL": norm_acc
                },
                "indices": idx_acc,
                "mode": 4
            }],
            "extras": {
                "mold_role": "collider",
                "collider_kind": collider.kind,
                "triangle_count": tri_count
            }
        }));
        let node_index = nodes.len();
        nodes.push(json!({
            "name": collider.name,
            "mesh": mesh_index,
            "extras": {
                "mold_role": "collider",
                "collider_kind": collider.kind,
                "triangle_count": tri_count
            }
        }));
        child_nodes.push(node_index);
    }

    nodes[0] = json!({
        "name": bundle.asset_name,
        "rotation": [-std::f64::consts::FRAC_1_SQRT_2, 0., 0., std::f64::consts::FRAC_1_SQRT_2],
        "children": child_nodes,
        "extras": {
            "mold_asset_bundle": {
                "asset_name": bundle.asset_name,
                "lod_count": 1 + bundle.lods.len(),
                "collider_count": bundle.colliders.len(),
                "material_count": materials.len()
            }
        }
    });

    while !data.len().is_multiple_of(4) {
        data.push(0);
    }
    let mut root = json!({
        "asset": {"version": "2.0", "generator": "geometry owned mesh kernel"},
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": nodes,
        "meshes": meshes,
        "materials": materials,
        "buffers": [{"byteLength": data.len()}],
        "bufferViews": views,
        "accessors": accessors
    });
    if !images.is_empty() {
        root["images"] = json!(images);
        root["textures"] = json!(texture_entries);
    }
    if !extensions_used.is_empty() {
        root["extensionsUsed"] = json!(extensions_used.into_iter().collect::<Vec<_>>());
    }
    pack_glb_container(&root, data)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn two_material_box(size: [f32; 3]) -> PolyMesh {
        let mut mesh = evaluate_reference(
            &crate::plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Box { size }),
            )
            .unwrap(),
        )
        .unwrap();
        let top_face = *mesh.faces.keys().next().unwrap();
        mesh.faces.get_mut(&top_face).unwrap().material = 1;
        mesh
    }

    #[test]
    fn glb_bundle_deduplicates_materials_and_passes_glb_check() {
        let lod0 = two_material_box([2.0, 2.0, 2.0]);
        let lod1 = two_material_box([1.95, 1.95, 1.95]);
        let col0 = evaluate_reference(
            &crate::plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Box {
                    size: [2.0, 2.0, 2.0],
                }),
            )
            .unwrap(),
        )
        .unwrap();
        let col1 = evaluate_reference(
            &crate::plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Box {
                    size: [1.0, 1.0, 1.0],
                }),
            )
            .unwrap(),
        )
        .unwrap();

        let mut options = Options::default();
        options.materials.insert(
            0,
            Material {
                name: Some("steel".into()),
                base_color: [0.6, 0.62, 0.65, 1.0],
                metallic: 0.9,
                roughness: 0.25,
                normal_scale: Some(0.75),
                ..Default::default()
            },
        );
        options.materials.insert(
            1,
            Material {
                name: Some("emissive_trim".into()),
                base_color: [0.1, 0.4, 0.8, 1.0],
                emissive_factor: [0.2, 0.6, 1.0],
                metallic: 0.0,
                roughness: 0.4,
                ..Default::default()
            },
        );

        let lods = [BundleLod {
            level: 1,
            mesh: &lod1,
        }];
        let colliders = [
            BundleCollider {
                name: "UCX_crate_0",
                kind: "convex_hull",
                mesh: &col0,
            },
            BundleCollider {
                name: "UBX_crate_1",
                kind: "box",
                mesh: &col1,
            },
        ];
        let bundle = AssetBundle {
            asset_name: "crate",
            lod0: &lod0,
            lods: &lods,
            colliders: &colliders,
        };

        let bytes = glb_bundle(&bundle, &options, &EmbeddedTextures::new()).unwrap();
        let check = crate::export_checks::check_glb_bytes(&bytes).unwrap();
        assert_eq!(check["ok"], json!(true), "{check}");

        let json_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
        let doc: Value = serde_json::from_slice(&bytes[20..20 + json_len]).unwrap();

        let materials = doc["materials"].as_array().unwrap();
        assert_eq!(
            materials.len(),
            2,
            "materials must be deduplicated across LODs"
        );
        assert_eq!(materials[0]["name"], json!("steel"));
        assert_eq!(materials[1]["name"], json!("emissive_trim"));
        assert_eq!(
            materials[1]["emissiveFactor"],
            json!([0.2_f32, 0.6_f32, 1.0_f32])
        );

        let meshes = doc["meshes"].as_array().unwrap();
        assert_eq!(meshes.len(), 4);
        for lod_mesh in &meshes[..2] {
            for prim in lod_mesh["primitives"].as_array().unwrap() {
                assert!(prim["attributes"]["TANGENT"].is_number());
                assert!(prim["material"].as_u64().unwrap() < 2);
            }
        }
        for col_mesh in &meshes[2..] {
            let prim = &col_mesh["primitives"][0];
            assert!(prim.get("material").is_none());
            assert!(prim["indices"].is_number());
            assert!(prim["attributes"]["POSITION"].is_number());
            assert!(prim["attributes"]["NORMAL"].is_number());
        }

        let node_names: Vec<&str> = doc["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            node_names,
            vec![
                "crate",
                "crate_LOD0",
                "crate_LOD1",
                "UCX_crate_0",
                "UBX_crate_1",
            ]
        );
        assert_eq!(
            doc["nodes"][0]["extras"]["mold_asset_bundle"]["lod_count"],
            json!(2)
        );
        assert_eq!(
            doc["nodes"][0]["extras"]["mold_asset_bundle"]["collider_count"],
            json!(2)
        );
        assert_eq!(
            doc["nodes"][0]["extras"]["mold_asset_bundle"]["material_count"],
            json!(2)
        );

        // Single-mesh fidelity check with new material fields
        let single_bytes = glb(&lod0, &options).unwrap();
        let fidelity =
            crate::export_checks::check_owned_glb_fidelity(&single_bytes, &lod0, &options).unwrap();
        assert!(fidelity.passed, "{fidelity:?}");
    }

    #[test]
    fn glb_named_preserves_default_bytes_and_honors_custom_asset_name() {
        let mesh = two_material_box([2.0, 1.5, 1.0]);
        let options = Options::default();

        let default_glb = glb(&mesh, &options).unwrap();
        let default_named = glb_named(&mesh, &options, "asset").unwrap();
        assert_eq!(
            default_named, default_glb,
            "glb_named(..., \"asset\") must be byte-for-byte identical to glb(...)"
        );

        let named = glb_named(&mesh, &options, "drilled_bracket").unwrap();
        let check = crate::export_checks::check_glb_bytes(&named).unwrap();
        assert_eq!(check["ok"], json!(true), "{check}");

        let json_len = u32::from_le_bytes(named[12..16].try_into().unwrap()) as usize;
        let doc: Value = serde_json::from_slice(&named[20..20 + json_len]).unwrap();
        assert_eq!(doc["nodes"][0]["name"], json!("drilled_bracket"));
        assert!(doc["meshes"][0].get("name").is_none());

        assert!(matches!(
            glb_named(&mesh, &options, ""),
            Err(ModelError::Invalid(_))
        ));
        assert!(matches!(
            glb_named(&mesh, &options, &"a".repeat(129)),
            Err(ModelError::Invalid(_))
        ));
        assert!(matches!(
            glb_named(&mesh, &options, "bad\nname"),
            Err(ModelError::Invalid(_))
        ));
    }
}
