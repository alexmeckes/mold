use mesh_model::{game::export::*, *};

fn plane() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Plane { size: [2.; 2] }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn png() -> Vec<u8> {
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, 1, 1);
        encoder.set_color(png::ColorType::Rgb);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[128, 128, 255]).unwrap();
    }
    bytes
}
fn options() -> Options {
    let reference = |uri: &str| {
        Some(TextureReference {
            uri: uri.into(),
            tex_coord: 0,
        })
    };
    Options {
        materials: [(
            0,
            Material {
                base_color_texture: reference("color.png"),
                metallic_roughness_texture: reference("pbr.png"),
                normal_texture: reference("normal.png"),
                ..Default::default()
            },
        )]
        .into(),
        ..Default::default()
    }
}
fn assets() -> EmbeddedTextures {
    ["color.png", "pbr.png", "normal.png"]
        .into_iter()
        .map(|uri| (uri.into(), png()))
        .collect()
}
#[test]
fn embeds_all_roles_as_aligned_unchanged_png_and_deduplicates() {
    let mesh = plane();
    let options = options();
    let assets = assets();
    let bytes = glb_with_textures(&mesh, &options, &assets).unwrap();
    let len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let root: serde_json::Value = serde_json::from_slice(&bytes[20..20 + len]).unwrap();
    assert_eq!(root["images"].as_array().unwrap().len(), 1);
    let image = &root["images"][0];
    assert!(image.get("uri").is_none());
    assert_eq!(image["mimeType"], "image/png");
    let view = &root["bufferViews"][image["bufferView"].as_u64().unwrap() as usize];
    let offset = view["byteOffset"].as_u64().unwrap() as usize;
    let length = view["byteLength"].as_u64().unwrap() as usize;
    assert_eq!(offset % 4, 0);
    assert_eq!(
        &bytes[28 + len + offset..28 + len + offset + length],
        assets["color.png"]
    );
    let material = &root["materials"][0];
    for info in [
        &material["pbrMetallicRoughness"]["baseColorTexture"],
        &material["pbrMetallicRoughness"]["metallicRoughnessTexture"],
        &material["normalTexture"],
    ] {
        assert_eq!(info["texCoord"], 0);
        assert_eq!(
            root["textures"][info["index"].as_u64().unwrap() as usize]["source"],
            0
        );
    }
}
#[test]
fn empty_assets_preserve_external_and_untextured_bytes() {
    for options in [Options::default(), options()] {
        assert_eq!(
            glb(&plane(), &options).unwrap(),
            glb_with_textures(&plane(), &options, &EmbeddedTextures::new()).unwrap()
        );
    }
}
#[test]
fn rejects_missing_unused_corrupt_trailing_and_oversize_assets() {
    let mesh = plane();
    let options = options();
    let valid = assets();
    let mut missing = valid.clone();
    missing.remove("normal.png");
    assert!(validate_embedded_textures(&mesh, &options, &missing).is_err());
    let mut unused = valid.clone();
    unused.insert("unused.png".into(), png());
    assert!(validate_embedded_textures(&mesh, &options, &unused).is_err());
    for bad in [
        vec![],
        vec![0; 8 * 1024 * 1024 + 1],
        {
            let mut p = png();
            p.push(0);
            p
        },
        {
            let mut p = png();
            p[29] ^= 1;
            p
        },
    ] {
        let mut assets = valid.clone();
        assets.insert("color.png".into(), bad);
        assert!(glb_with_textures(&mesh, &options, &assets).is_err());
    }
    let too_many = (0..17).map(|i| (i.to_string(), png())).collect();
    assert!(
        validate_embedded_textures(&mesh, &options, &too_many)
            .unwrap_err()
            .to_string()
            .contains("count")
    );
}
