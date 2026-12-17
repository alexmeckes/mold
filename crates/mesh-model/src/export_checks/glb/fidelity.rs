//! Exact corner-attribute verification for the bounded owned single-mesh exporter.
use super::*;
mod materials;
use crate::{PolyMesh, face_triangles, game::export::Options, shading};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct GlbFidelityMismatches {
    pub position: usize,
    pub normal: usize,
    pub texcoord_0: usize,
    pub texcoord_1: usize,
    pub color_0: usize,
    pub material: usize,
    pub material_properties: usize,
    pub texture_contents: usize,
    pub tangent: usize,
    pub tangent_space: usize,
    pub structure: usize,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct GlbFidelityWitness {
    pub channel: String,
    pub reason: String,
    pub primitive: usize,
    pub triangle: usize,
    pub corner: usize,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct GlbFidelityReport {
    pub passed: bool,
    pub scope: String,
    pub checked_triangles: usize,
    pub checked_corners: usize,
    /// Unique expected compressed PNG payloads whose bound images were checked.
    pub checked_images: usize,
    pub mismatches: GlbFidelityMismatches,
    pub witnesses: Vec<GlbFidelityWitness>,
}
impl GlbFidelityReport {
    fn mismatch(
        &mut self,
        channel: &str,
        reason: &str,
        primitive: usize,
        triangle: usize,
        corner: usize,
    ) {
        self.passed = false;
        let count = match channel {
            "POSITION" => &mut self.mismatches.position,
            "NORMAL" => &mut self.mismatches.normal,
            "TEXCOORD_0" => &mut self.mismatches.texcoord_0,
            "TEXCOORD_1" => &mut self.mismatches.texcoord_1,
            "COLOR_0" => &mut self.mismatches.color_0,
            "TANGENT" => &mut self.mismatches.tangent,
            "tangent_space" => &mut self.mismatches.tangent_space,
            "material_properties" => &mut self.mismatches.material_properties,
            "texture_contents" => &mut self.mismatches.texture_contents,
            "material" => &mut self.mismatches.material,
            _ => &mut self.mismatches.structure,
        };
        *count += 1;
        if self.witnesses.len() < 16 {
            self.witnesses.push(GlbFidelityWitness {
                channel: channel.into(),
                reason: reason.into(),
                primitive,
                triangle,
                corner,
            });
        }
    }
}
/// Compare actual BIN accessor bits against source triangle corners. This is not
/// a general importer and does not certify texture contents. Tangent generation
/// shares the exporter primitive; this verifies serialization, not an independent
/// MikkTSpace implementation.
/// Source limits: 2048 vertices, 4096 faces and 250000 total face corners.
/// Counts are mismatched corner vectors (or structural/material checks), not components.
pub fn check_owned_glb_fidelity(
    bytes: &[u8],
    mesh: &PolyMesh,
    options: &Options,
) -> Result<GlbFidelityReport, String> {
    check_owned_glb_fidelity_with_textures(bytes, mesh, options, &Default::default())
}

/// Verify exact compressed PNG bytes for supplied named textures, without I/O.
/// Empty maps retain URI verification and do not certify external image contents.
pub fn check_owned_glb_fidelity_with_textures(
    bytes: &[u8],
    mesh: &PolyMesh,
    options: &Options,
    textures: &crate::game::export::EmbeddedTextures,
) -> Result<GlbFidelityReport, String> {
    need(
        mesh.vertices.len() <= 2048 && mesh.faces.len() <= 4096 && !mesh.faces.is_empty(),
        "owned fidelity source bounds",
    )?;
    // Bound work before validation, triangulation or normal derivation.
    let corners = mesh
        .faces
        .values()
        .try_fold(0usize, |sum, face| sum.checked_add(face.vertices.len()))
        .ok_or("owned source corner budget")?;
    need(corners <= MAX_DECODED, "owned source corner budget")?;
    crate::game::export::validate_embedded_textures(mesh, options, textures)
        .map_err(|e| e.to_string())?;
    need(
        options.pivot.iter().all(|x| x.is_finite()),
        "nonfinite pivot",
    )?;
    crate::validate(mesh).map_err(|e| e.to_string())?;
    need(
        mesh.vertices
            .values()
            .all(|p| (0..3).all(|k| (p[k] - options.pivot[k]).is_finite())),
        "pivot-relative position overflow",
    )?;
    let normals = shading::corner_normals(mesh).map_err(|e| e.to_string())?;
    let (text, binary) = chunks(bytes)?;
    let (doc, _) = document(text)?;
    let buffers = table(&doc, "buffers")?;
    need(
        buffers.len() == 1 && buffers[0].get("uri").is_none(),
        "require embedded owned buffer",
    )?;
    let length = integer(&buffers[0]["byteLength"], binary.len(), "buffer length")?;
    need(binary.len() - length <= 3, "invalid BIN padding")?;
    let views = table(&doc, "bufferViews")?
        .iter()
        .map(|v| view(v, length))
        .collect::<Result<Vec<_>, _>>()?;
    let accessor_values = table(&doc, "accessors")?;
    need(
        accessor_values.iter().all(|a| a.get("sparse").is_none()),
        "sparse owned accessor unsupported",
    )?;
    let accessors = accessor_values
        .iter()
        .map(|a| accessor(a, &views))
        .collect::<Result<Vec<_>, _>>()?;
    let meshes = table(&doc, "meshes")?;
    let materials = table(&doc, "materials")?;
    table(&doc, "textures")?;
    table(&doc, "images")?;
    let nodes = table(&doc, "nodes")?;
    let scenes = table(&doc, "scenes")?;
    let mut report = GlbFidelityReport { passed: true, scope: "owned_single_mesh_f32_corner_attributes_tangents_material_properties_assignment_and_scene; excludes_texture_contents".into(), checked_triangles: 0, checked_corners: 0, checked_images: 0, mismatches: GlbFidelityMismatches::default(), witnesses: vec![] };
    if !textures.is_empty() {
        report.scope = "owned_single_mesh_f32_corner_attributes_tangents_material_properties_assignment_scene_and_exact_embedded_png_bytes; excludes_decoded_pixel_and_renderer_certification".into();
    }
    let mut checked_images = std::collections::BTreeSet::<Vec<u8>>::new();
    let expected_node = json!({"mesh":0,"name":"asset","rotation":[-std::f64::consts::FRAC_1_SQRT_2,0.,0.,std::f64::consts::FRAC_1_SQRT_2]});
    if meshes.len() != 1
        || nodes != [expected_node]
        || scenes != [json!({"nodes":[0]})]
        || doc["scene"] != json!(0)
        || [
            "animations",
            "skins",
            "extensions",
            "extensionsRequired",
            "samplers",
        ]
        .iter()
        .any(|key| doc.get(key).is_some())
    {
        report.mismatch("structure", "scene_layout", 0, 0, 0);
    }
    need(meshes.len() == 1, "require single owned mesh")?;
    let primitives = meshes[0]["primitives"]
        .as_array()
        .filter(|v| v.len() <= MAX_RECORDS)
        .ok_or("invalid owned primitives")?;
    let mut groups = std::collections::BTreeMap::<u32, Vec<_>>::new();
    let mut ti = 0;
    for (&id, face) in &mesh.faces {
        for triangle in face_triangles(mesh, face).map_err(|e| e.to_string())? {
            groups
                .entry(face.material)
                .or_default()
                .push((id, triangle, ti));
            ti += 1;
            need(ti <= MAX_DECODED / 3, "owned triangle budget")?;
        }
    }
    if primitives.len() != groups.len() || materials.len() != groups.len() {
        report.mismatch("structure", "primitive_count", 0, 0, 0);
    }
    for (pi, (material, triangles)) in groups.iter().enumerate() {
        let Some(primitive) = primitives.get(pi) else {
            report.mismatch("structure", "missing_primitive", pi, 0, 0);
            continue;
        };
        need(
            primitive.get("indices").is_none()
                && primitive.get("targets").is_none()
                && primitive.get("extensions").is_none()
                && primitive["mode"].as_u64() == Some(4),
            "unsupported owned primitive layout",
        )?;
        let mi = index(materials, &primitive["material"], "primitive material")?;
        let fallback_name = format!("material_{material}");
        let expected_name = options
            .materials
            .get(material)
            .and_then(|m| m.name.as_deref())
            .unwrap_or(&fallback_name);
        if mi != pi || materials[mi]["name"].as_str() != Some(expected_name) {
            report.mismatch("material", "material_assignment", pi, 0, 0);
        }
        for reason in materials::check_material(
            &materials[mi],
            mesh,
            *material,
            options,
            &doc,
            !textures.is_empty(),
        ) {
            report.mismatch("material_properties", reason, pi, 0, 0);
        }
        if !textures.is_empty() {
            materials::check_images(
                &materials[mi],
                *material,
                options,
                textures,
                &doc,
                binary,
                &views,
                &mut report,
                pi,
                &mut checked_images,
            );
        }
        let normal_map_required = options
            .materials
            .get(material)
            .is_some_and(|m| m.normal_texture.is_some());
        let (tangents, compatible) = crate::game::export::material_tangent_frames(
            mesh,
            &normals,
            triangles,
            normal_map_required,
        )
        .map_err(|e| e.to_string())?;
        let marker = if compatible {
            "MIKKTSPACE"
        } else {
            "ORTHOGONAL_FALLBACK"
        };
        if primitive["extras"]["geometryTangentSpace"].as_str() != Some(marker) {
            report.mismatch("tangent_space", "tangent_space_marker", pi, 0, 0);
        }
        let attributes = primitive["attributes"]
            .as_object()
            .ok_or("invalid attributes")?;
        for (channel, width, present) in [
            ("POSITION", 3, true),
            ("NORMAL", 3, true),
            ("TANGENT", 4, true),
            ("TEXCOORD_0", 2, true),
            ("TEXCOORD_1", 2, !mesh.game_attributes.uv1.is_empty()),
            ("COLOR_0", 4, !mesh.game_attributes.colors.is_empty()),
        ] {
            let actual = attributes.get(channel);
            if actual.is_some() != present {
                report.mismatch(channel, "channel_presence", pi, 0, 0);
                continue;
            }
            let Some(actual) = actual else {
                continue;
            };
            let a = reference(&accessors, actual, "attribute accessor")?;
            need(
                a.component == 5126 && a.components == width && !a.normalized,
                "unsupported owned attribute layout",
            )?;
            if a.count != triangles.len() * 3 {
                report.mismatch(channel, "accessor_count", pi, 0, 0);
                continue;
            }
            for (local, &(id, corners, normal_index)) in triangles.iter().enumerate() {
                let face = &mesh.faces[&id];
                for (corner, source) in corners.into_iter().enumerate() {
                    let expected = match channel {
                        "POSITION" => {
                            let p = mesh.vertices[&face.vertices[source]];
                            std::array::from_fn::<_, 3, _>(|k| p[k] - options.pivot[k]).to_vec()
                        }
                        "NORMAL" => normals[normal_index][corner].to_vec(),
                        "TANGENT" => tangents[local][corner].to_vec(),
                        "TEXCOORD_0" => face.corner_uvs[source].to_vec(),
                        "TEXCOORD_1" => mesh
                            .game_attributes
                            .uv1
                            .get(&id)
                            .map_or([0.; 2], |v| v[source])
                            .to_vec(),
                        _ => mesh
                            .game_attributes
                            .colors
                            .get(&id)
                            .map_or([1.; 4], |v| v[source])
                            .to_vec(),
                    };
                    let offset = a.start + (local * 3 + corner) * a.stride;
                    if expected.iter().enumerate().any(|(k, v)| {
                        u32::from_le_bytes(
                            binary[offset + k * 4..offset + k * 4 + 4]
                                .try_into()
                                .unwrap(),
                        ) != v.to_bits()
                    }) {
                        report.mismatch(channel, "value_bits", pi, local, corner);
                    }
                }
            }
        }
        report.checked_triangles += triangles.len();
        report.checked_corners += triangles.len() * 3;
    }
    report.checked_images = checked_images.len();
    Ok(report)
}
