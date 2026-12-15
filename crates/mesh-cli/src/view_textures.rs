//! Bounded local PNG ingestion for self-contained ordinary viewers.
use crate::{Result, protocol::ViewMaterial};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{Cursor, Read},
};

const MAX_BINDINGS: usize = 64;
const MAX_UNIQUE_TEXTURES: usize = 16;
const MAX_FILE_BYTES: usize = 8 * 1024 * 1024;
const MAX_TOTAL_BYTES: usize = 32 * 1024 * 1024;
const MAX_DIMENSION: u32 = 4096;
const MAX_PIXELS: u64 = 16 * 1024 * 1024;
const MAX_TOTAL_PIXELS: u64 = 32 * 1024 * 1024;
const MAX_DECODED_BYTES: usize = 128 * 1024 * 1024;

fn validate_png(bytes: &[u8], remaining_pixels: u64) -> Result<u64> {
    // Reject trailers rather than embedding arbitrary bytes after the PNG image.
    let mut offset = 8usize;
    loop {
        let header = bytes
            .get(offset..offset + 8)
            .ok_or("invalid PNG texture chunks")?;
        let length = u32::from_be_bytes(header[..4].try_into().unwrap()) as usize;
        let end = offset
            .checked_add(12)
            .and_then(|n| n.checked_add(length))
            .filter(|&n| n <= bytes.len())
            .ok_or("invalid PNG texture chunks")?;
        if &header[4..8] == b"IEND" {
            if length != 0 || end != bytes.len() {
                return Err("PNG texture has invalid end or trailing bytes".into());
            }
            break;
        }
        offset = end;
    }

    let mut decoder = png::Decoder::new_with_limits(
        Cursor::new(bytes),
        png::Limits {
            bytes: MAX_DECODED_BYTES,
        },
    );
    decoder.ignore_checksums(false);
    let mut reader = decoder.read_info().map_err(|_| "invalid PNG texture")?;
    let info = reader.info();
    let pixels = u64::from(info.width) * u64::from(info.height);
    if info.width == 0
        || info.height == 0
        || info.width > MAX_DIMENSION
        || info.height > MAX_DIMENSION
        || pixels > MAX_PIXELS
        || pixels > remaining_pixels
        || info.animation_control.is_some()
    {
        return Err("PNG texture dimensions exceed limits or animation is unsupported".into());
    }
    let size = reader
        .output_buffer_size()
        .filter(|&n| n <= MAX_DECODED_BYTES)
        .ok_or("PNG texture decoded byte limit exceeded")?;
    let mut decoded = vec![0; size];
    reader
        .next_frame(&mut decoded)
        .map_err(|_| "invalid PNG texture pixels")?;
    reader.finish().map_err(|_| "invalid PNG texture chunks")?;
    Ok(pixels)
}

pub(crate) fn viewer(materials: &BTreeMap<u32, ViewMaterial>) -> Result<Value> {
    if materials
        .values()
        .filter(|m| m.base_color_texture.is_some())
        .count()
        > MAX_BINDINGS
    {
        return Err("PNG texture binding limit exceeded".into());
    }
    let mut paths = BTreeMap::new();
    let mut properties = serde_json::to_value(materials)?;
    let mut unique: Vec<Vec<u8>> = Vec::new();
    let mut textures = BTreeMap::<String, String>::new();
    let mut total_bytes = 0usize;
    let mut total_pixels = 0u64;
    for (id, material) in materials {
        let Some(texture) = &material.base_color_texture else {
            continue;
        };
        if let Some(index) = paths.get(&texture.path) {
            properties[id.to_string()]["base_color_texture"] = json!(format!("texture_{index}"));
            continue;
        }
        // Bounded reads also protect against files growing after metadata checks.
        if !std::fs::metadata(&texture.path)
            .map_err(|_| "cannot read local PNG texture")?
            .is_file()
        {
            return Err("PNG texture must be a regular file".into());
        }
        let file = File::open(&texture.path).map_err(|_| "cannot read local PNG texture")?;
        if !file.metadata()?.is_file() {
            return Err("PNG texture must be a regular file".into());
        }
        let mut bytes = Vec::new();
        file.take((MAX_FILE_BYTES.min(MAX_TOTAL_BYTES - total_bytes) + 1) as u64)
            .read_to_end(&mut bytes)
            .map_err(|_| "cannot read local PNG texture")?;
        if bytes.len() > MAX_FILE_BYTES {
            return Err("PNG texture compressed byte limit exceeded".into());
        }
        total_bytes = total_bytes
            .checked_add(bytes.len())
            .ok_or("PNG texture total byte limit exceeded")?;
        if total_bytes > MAX_TOTAL_BYTES {
            return Err("PNG texture total byte limit exceeded".into());
        }
        let index = if let Some(index) = unique.iter().position(|prior| *prior == bytes) {
            index
        } else {
            if unique.len() >= MAX_UNIQUE_TEXTURES {
                return Err("PNG unique texture limit exceeded".into());
            }
            let pixels = validate_png(&bytes, MAX_TOTAL_PIXELS - total_pixels)?;
            total_pixels += pixels;
            let index = unique.len();
            textures.insert(
                format!("texture_{index}"),
                format!("data:image/png;base64,{}", STANDARD.encode(&bytes)),
            );
            unique.push(bytes);
            index
        };
        paths.insert(texture.path.clone(), index);
        properties[id.to_string()]["base_color_texture"] = json!(format!("texture_{index}"));
    }
    let mut result = json!({"material_properties": properties});
    if !textures.is_empty() {
        result["textures"] = json!(textures);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn png() -> Vec<u8> {
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, 1, 1);
            encoder.set_color(png::ColorType::Rgb);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&[255, 0, 0]).unwrap();
        }
        bytes
    }
    #[test]
    fn validates_pixels_and_rejects_corruption() {
        let bytes = png();
        assert_eq!(validate_png(&bytes, MAX_TOTAL_PIXELS).unwrap(), 1);
        for end in [0, 8, bytes.len() - 1] {
            assert!(validate_png(&bytes[..end], MAX_TOTAL_PIXELS).is_err());
        }
        assert!(validate_png(&bytes, 0).is_err());
        let mut trailer = bytes.clone();
        trailer.push(0);
        assert!(validate_png(&trailer, MAX_TOTAL_PIXELS).is_err());
        let mut corrupt = bytes;
        corrupt[29] ^= 1;
        assert!(validate_png(&corrupt, MAX_TOTAL_PIXELS).is_err());
    }
    #[test]
    fn binding_limit_is_checked_before_file_access() {
        let materials = (0..=MAX_BINDINGS as u32)
            .map(|id| {
                (
                    id.to_string(),
                    json!({"base_color_texture":{"path":"missing.png"}}),
                )
            })
            .collect::<serde_json::Map<_, _>>();
        let materials = serde_json::from_value(Value::Object(materials)).unwrap();
        assert_eq!(
            viewer(&materials).unwrap_err().to_string(),
            "PNG texture binding limit exceeded"
        );
    }
    #[test]
    fn deduplicates_and_removes_local_paths() {
        let path = std::env::temp_dir().join(format!("mesh-texture-{}.png", std::process::id()));
        std::fs::write(&path, png()).unwrap();
        let materials = serde_json::from_value(json!({"1":{"base_color_texture":{"path":path}},"2":{"base_color_texture":{"path":path}}})).unwrap();
        let result = viewer(&materials).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(result["textures"].as_object().unwrap().len(), 1);
        assert_eq!(
            result["material_properties"]["1"]["base_color_texture"],
            "texture_0"
        );
        assert!(!result.to_string().contains(path.to_str().unwrap()));
        assert!(viewer(&materials).is_err());
    }
}
