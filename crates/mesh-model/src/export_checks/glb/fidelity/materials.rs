//! Exact authored material values for the owned encoder contract.
use crate::{
    PolyMesh,
    game::export::{AlphaMode, Options},
};
use serde_json::{Value, json};

pub(super) fn check_material(
    value: &Value,
    mesh: &PolyMesh,
    source_material: u32,
    options: &Options,
    doc: &Value,
    embedded: bool,
) -> Vec<&'static str> {
    let material = options
        .materials
        .get(&source_material)
        .cloned()
        .unwrap_or_default();
    let mut reasons = Vec::new();
    let pbr = &value["pbrMetallicRoughness"];
    for (actual, expected, reason) in [
        (
            &pbr["baseColorFactor"],
            json!(material.base_color),
            "base_color_factor",
        ),
        (
            &pbr["metallicFactor"],
            json!(material.metallic),
            "metallic_factor",
        ),
        (
            &pbr["roughnessFactor"],
            json!(material.roughness),
            "roughness_factor",
        ),
        (
            &value["doubleSided"],
            json!(material.double_sided),
            "double_sided",
        ),
    ] {
        if actual != &expected {
            reasons.push(reason);
        }
    }
    let alpha = material.alpha_mode.clone().unwrap_or_else(|| {
        if material.base_color[3] < 1.
            || mesh.faces.iter().any(|(id, face)| {
                face.material == source_material
                    && mesh
                        .game_attributes
                        .colors
                        .get(id)
                        .is_some_and(|colors| colors.iter().any(|color| color[3] < 1.))
            })
        {
            AlphaMode::Blend
        } else {
            AlphaMode::Opaque
        }
    });
    if value.get("alphaMode") != Some(&json!(alpha)) {
        reasons.push("alpha_mode");
    }
    let cutoff =
        (material.alpha_mode == Some(AlphaMode::Mask)).then(|| json!(material.alpha_cutoff));
    if value.get("alphaCutoff") != cutoff.as_ref() {
        reasons.push("alpha_cutoff");
    }
    let emissive = material
        .emissive_factor
        .iter()
        .any(|&c| c > 0.0)
        .then(|| json!(material.emissive_factor));
    if value.get("emissiveFactor") != emissive.as_ref() {
        reasons.push("emissive_factor");
    }
    if !value.as_object().is_some_and(|object| {
        object.keys().all(|key| {
            matches!(
                key.as_str(),
                "name"
                    | "extras"
                    | "pbrMetallicRoughness"
                    | "doubleSided"
                    | "alphaMode"
                    | "alphaCutoff"
                    | "normalTexture"
                    | "occlusionTexture"
                    | "emissiveFactor"
            )
        })
    }) || !pbr.as_object().is_some_and(|object| {
        object.keys().all(|key| {
            matches!(
                key.as_str(),
                "extras"
                    | "baseColorFactor"
                    | "metallicFactor"
                    | "roughnessFactor"
                    | "baseColorTexture"
                    | "metallicRoughnessTexture"
            )
        })
    }) {
        reasons.push("unsupported_material_property");
    }
    for (actual, expected, expected_extra) in [
        (
            pbr.get("baseColorTexture"),
            &material.base_color_texture,
            None,
        ),
        (
            pbr.get("metallicRoughnessTexture"),
            &material.metallic_roughness_texture,
            None,
        ),
        (
            value.get("normalTexture"),
            &material.normal_texture,
            material.normal_scale.map(|s| ("scale", s)),
        ),
        (
            value.get("occlusionTexture"),
            &material.occlusion_texture,
            material.occlusion_strength.map(|s| ("strength", s)),
        ),
    ] {
        let valid = match (actual, expected) {
            (None, None) => true,
            (Some(info), Some(texture)) => info.as_object().is_some_and(|object| {
                let expected_len = if expected_extra.is_some() { 3 } else { 2 };
                let extra_ok = match expected_extra {
                    Some((key, val)) => info.get(key) == Some(&json!(val)),
                    None => info.get("scale").is_none() && info.get("strength").is_none(),
                };
                object.len() == expected_len
                    && extra_ok
                    && info
                        .get("index")
                        .and_then(Value::as_u64)
                        .and_then(|index| usize::try_from(index).ok())
                        .and_then(|index| doc.get("textures")?.as_array()?.get(index))
                        .is_some_and(|binding| {
                            binding.as_object().is_some_and(|fields| {
                                fields
                                    .keys()
                                    .all(|key| matches!(key.as_str(), "source" | "name" | "extras"))
                            }) && binding
                                .get("source")
                                .and_then(Value::as_u64)
                                .and_then(|index| usize::try_from(index).ok())
                                .and_then(|index| doc.get("images")?.as_array()?.get(index))
                                .is_some_and(|image| {
                                    (embedded || image.get("uri") == Some(&json!(texture.uri)))
                                        && image.as_object().is_some_and(|fields| {
                                            fields.keys().all(|key| {
                                                matches!(key.as_str(), "uri" | "name" | "extras")
                                                    || embedded
                                                        && matches!(
                                                            key.as_str(),
                                                            "bufferView" | "mimeType"
                                                        )
                                            })
                                        })
                                })
                        })
                    && info.get("texCoord") == Some(&json!(texture.tex_coord))
            }),
            _ => false,
        };
        if !valid && !reasons.contains(&"texture_binding") {
            reasons.push("texture_binding");
        }
    }
    reasons
}

// Resolve the actual material chain independently from encoder image ordering.
#[allow(clippy::too_many_arguments)]
pub(super) fn check_images(
    value: &Value,
    source_material: u32,
    options: &Options,
    textures: &crate::game::export::EmbeddedTextures,
    doc: &Value,
    binary: &[u8],
    views: &[super::View],
    report: &mut super::GlbFidelityReport,
    primitive: usize,
    checked: &mut std::collections::BTreeSet<Vec<u8>>,
) {
    let material = options
        .materials
        .get(&source_material)
        .cloned()
        .unwrap_or_default();
    for (info, expected) in [
        (
            &value["pbrMetallicRoughness"]["baseColorTexture"],
            &material.base_color_texture,
        ),
        (
            &value["pbrMetallicRoughness"]["metallicRoughnessTexture"],
            &material.metallic_roughness_texture,
        ),
        (&value["normalTexture"], &material.normal_texture),
        (&value["occlusionTexture"], &material.occlusion_texture),
    ] {
        let Some(expected) = expected else { continue };
        let Some(payload) = textures.get(&expected.uri) else {
            report.mismatch("texture_contents", "missing_expected_png", primitive, 0, 0);
            continue;
        };
        let resolved = (|| {
            let binding = doc["textures"]
                .as_array()?
                .get(usize::try_from(info["index"].as_u64()?).ok()?)?;
            let image = doc["images"]
                .as_array()?
                .get(usize::try_from(binding["source"].as_u64()?).ok()?)?;
            if image["mimeType"] != json!("image/png")
                || image.get("uri").is_some()
                || !image.as_object()?.keys().all(|key| {
                    matches!(key.as_str(), "bufferView" | "mimeType" | "name" | "extras")
                })
            {
                return None;
            }
            let vi = usize::try_from(image["bufferView"].as_u64()?).ok()?;
            let view = views.get(vi)?;
            let raw = doc["bufferViews"].as_array()?.get(vi)?;
            if !view.start.is_multiple_of(4) || view.stride.is_some() || raw.get("target").is_some()
            {
                return None;
            }
            binary.get(view.start..view.start.checked_add(view.length)?)
        })();
        if let Some(actual) = resolved {
            checked.insert(payload.clone());
            if actual != payload {
                report.mismatch("texture_contents", "png_bytes", primitive, 0, 0);
            }
        } else {
            report.mismatch("texture_contents", "embedded_image_layout", primitive, 0, 0);
        }
    }
}
