//! Explicit, bounded PNG assets for GLB export.
use super::*;
use std::io::Cursor;

/// PNG bytes keyed by the exact authored `TextureReference.uri`.
pub type EmbeddedTextures = BTreeMap<String, Vec<u8>>;
const MAX_IMAGES: usize = 128;
const MAX_FILE_BYTES: usize = 8 * 1024 * 1024;
const MAX_TOTAL_BYTES: usize = 32 * 1024 * 1024;
const MAX_DIMENSION: u32 = 4096;
const MAX_PIXELS: u64 = 16 * 1024 * 1024;
const MAX_TOTAL_PIXELS: u64 = 32 * 1024 * 1024;
const MAX_DECODED_BYTES: usize = 128 * 1024 * 1024;

/// Validate complete explicit assets for materials used by this mesh.
/// Empty maps preserve external references. Budgets count every URI input,
/// including equal bytes; encoding can subsequently deduplicate their storage.
pub fn validate_embedded_textures(
    m: &PolyMesh,
    options: &Options,
    textures: &EmbeddedTextures,
) -> Result<(), ModelError> {
    if textures.is_empty() {
        return Ok(());
    }
    if textures.len() > MAX_IMAGES {
        return Err(invalid("embedded PNG image count exceeds 16"));
    }
    let used = m
        .faces
        .values()
        .map(|f| f.material)
        .collect::<BTreeSet<_>>();
    let required = options
        .materials
        .iter()
        .filter(|(id, _)| used.contains(id))
        .flat_map(|(_, mat)| {
            [
                &mat.base_color_texture,
                &mat.metallic_roughness_texture,
                &mat.normal_texture,
                &mat.occlusion_texture,
                &mat.emissive_texture,
            ]
        })
        .flatten()
        .map(|t| &t.uri)
        .collect::<BTreeSet<_>>();
    if required != textures.keys().collect::<BTreeSet<_>>() {
        return Err(invalid(
            "embedded PNG assets must match exactly all used-material texture URIs (no missing or unused assets)",
        ));
    }
    let mut total_bytes = 0usize;
    let mut total_pixels = 0u64;
    for bytes in textures.values() {
        if bytes.len() > MAX_FILE_BYTES {
            return Err(invalid("embedded PNG compressed byte limit exceeded"));
        }
        total_bytes += bytes.len();
        if total_bytes > MAX_TOTAL_BYTES {
            return Err(invalid("embedded PNG total byte limit exceeded"));
        }
        total_pixels += validate_png(bytes, MAX_TOTAL_PIXELS - total_pixels)?;
    }
    Ok(())
}

fn validate_png(bytes: &[u8], remaining_pixels: u64) -> Result<u64, ModelError> {
    // Reject trailers rather than embedding arbitrary bytes after the PNG image.
    let mut offset = 8usize;
    loop {
        let header = bytes
            .get(offset..offset + 8)
            .ok_or_else(|| invalid("invalid PNG texture chunks"))?;
        let length = u32::from_be_bytes(header[..4].try_into().unwrap()) as usize;
        let end = offset
            .checked_add(12)
            .and_then(|n| n.checked_add(length))
            .filter(|&n| n <= bytes.len())
            .ok_or_else(|| invalid("invalid PNG texture chunks"))?;
        if &header[4..8] == b"IEND" {
            if length != 0 || end != bytes.len() {
                return Err(invalid("PNG texture has invalid end or trailing bytes"));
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
    let mut reader = decoder
        .read_info()
        .map_err(|_| invalid("invalid PNG texture"))?;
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
        return Err(invalid(
            "PNG texture dimensions exceed limits or animation is unsupported",
        ));
    }
    let size = reader
        .output_buffer_size()
        .filter(|&n| n <= MAX_DECODED_BYTES)
        .ok_or_else(|| invalid("PNG texture decoded byte limit exceeded"))?;
    let mut decoded = vec![0; size];
    reader
        .next_frame(&mut decoded)
        .map_err(|_| invalid("invalid PNG texture pixels"))?;
    reader
        .finish()
        .map_err(|_| invalid("invalid PNG texture chunks"))?;
    Ok(pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, width, height);
            encoder.set_color(png::ColorType::Rgb);
            let mut writer = encoder.write_header().unwrap();
            writer
                .write_image_data(&vec![0; width as usize * height as usize * 3])
                .unwrap();
        }
        bytes
    }

    #[test]
    fn png_dimensions_and_remaining_pixel_budget_are_enforced() {
        assert_eq!(validate_png(&image(2, 2), 4).unwrap(), 4);
        assert!(validate_png(&image(2, 2), 3).is_err());
        assert!(validate_png(&image(4097, 1), MAX_TOTAL_PIXELS).is_err());
        assert!(validate_png(&image(1, 4097), MAX_TOTAL_PIXELS).is_err());
    }
}
