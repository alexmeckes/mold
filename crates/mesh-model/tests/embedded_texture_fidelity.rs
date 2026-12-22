use mesh_model::{
    export_checks::{check_owned_glb_fidelity, check_owned_glb_fidelity_with_textures},
    game::{self, GameOperation, Surface},
    *,
};
use serde_json::{Value, json};
fn fixture() -> (
    PolyMesh,
    game::export::Options,
    game::export::EmbeddedTextures,
) {
    let op = Operation::Game(GameOperation::Create {
        surface: Surface::SegmentedBox {
            size: [2.; 3],
            divisions: [1; 3],
        },
        origin: [0.; 3],
        material: 7,
    });
    let mesh = evaluate_reference(&plan(&PolyMesh::default(), &op).unwrap()).unwrap();
    let texture = game::export::TextureReference {
        uri: "albedo.png".into(),
        tex_coord: 0,
    };
    let mut options = game::export::Options::default();
    options.materials.insert(
        7,
        game::export::Material {
            base_color_texture: Some(texture.clone()),
            metallic_roughness_texture: Some(texture.clone()),
            normal_texture: Some(texture),
            ..Default::default()
        },
    );
    let mut png = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png, 1, 1);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[128, 128, 255, 255]).unwrap();
    }
    (
        mesh,
        options,
        [("albedo.png".into(), png)].into_iter().collect(),
    )
}
fn unpack(bytes: &[u8]) -> (Value, Vec<u8>) {
    let n = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    (
        serde_json::from_slice(&bytes[20..20 + n]).unwrap(),
        bytes[28 + n..].to_vec(),
    )
}
fn pack(doc: &Value, binary: &[u8]) -> Vec<u8> {
    let mut text = serde_json::to_vec(doc).unwrap();
    while !text.len().is_multiple_of(4) {
        text.push(b' ');
    }
    let mut out = b"glTF".to_vec();
    out.extend(2u32.to_le_bytes());
    out.extend(((28 + text.len() + binary.len()) as u32).to_le_bytes());
    out.extend((text.len() as u32).to_le_bytes());
    out.extend(0x4e4f534au32.to_le_bytes());
    out.extend(text);
    out.extend((binary.len() as u32).to_le_bytes());
    out.extend(0x004e4942u32.to_le_bytes());
    out.extend(binary);
    out
}

#[test]
fn exact_png_binding_bytes_and_legacy_scope() {
    let (mesh, options, textures) = fixture();
    let bytes = game::export::glb_with_textures(&mesh, &options, &textures).unwrap();
    let report =
        check_owned_glb_fidelity_with_textures(&bytes, &mesh, &options, &textures).unwrap();
    assert!(report.passed, "{report:?}");
    assert_eq!(report.checked_images, 1);
    let (doc, bin) = unpack(&bytes);
    let vi = doc["images"][0]["bufferView"].as_u64().unwrap() as usize;
    let offset = doc["bufferViews"][vi]["byteOffset"].as_u64().unwrap() as usize;
    let mut corrupt = bin.clone();
    corrupt[offset + 20] ^= 1;
    let report =
        check_owned_glb_fidelity_with_textures(&pack(&doc, &corrupt), &mesh, &options, &textures)
            .unwrap();
    assert!(!report.passed);
    assert!(report.mismatches.texture_contents > 0);
    for field in ["mimeType", "uri"] {
        let mut changed = doc.clone();
        changed["images"][0][field] = json!("unexpected");
        let report = check_owned_glb_fidelity_with_textures(
            &pack(&changed, &bin),
            &mesh,
            &options,
            &textures,
        )
        .unwrap();
        assert!(!report.passed);
        assert!(report.mismatches.texture_contents > 0);
    }
    let mut misaligned = doc.clone();
    misaligned["bufferViews"][vi]["byteOffset"] = json!(offset + 1);
    misaligned["bufferViews"][vi]["byteLength"] = json!(textures["albedo.png"].len() - 1);
    let report = check_owned_glb_fidelity_with_textures(
        &pack(&misaligned, &bin),
        &mesh,
        &options,
        &textures,
    )
    .unwrap();
    assert!(!report.passed);
    assert!(report.mismatches.texture_contents > 0);
    // A different valid PNG must fail even though its MIME and bounds are valid.
    let mut alternate = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut alternate, 1, 1);
        encoder.set_color(png::ColorType::Rgba);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[255, 0, 0, 255]).unwrap();
    }
    let mut remapped = doc.clone();
    let mut remapped_bin = bin.clone();
    let offset = remapped_bin.len();
    remapped_bin.extend(&alternate);
    let length = remapped_bin.len();
    while remapped_bin.len() % 4 != 0 {
        remapped_bin.push(0);
    }
    let views = remapped["bufferViews"].as_array_mut().unwrap();
    let new_view = views.len();
    views.push(json!({"buffer": 0, "byteOffset": offset, "byteLength": alternate.len()}));
    remapped["buffers"][0]["byteLength"] = json!(length);
    remapped["images"][0]["bufferView"] = json!(new_view);
    let report = check_owned_glb_fidelity_with_textures(
        &pack(&remapped, &remapped_bin),
        &mesh,
        &options,
        &textures,
    )
    .unwrap();
    assert!(!report.passed);
    assert!(report.mismatches.texture_contents > 0);
    let mut changed = doc.clone();
    changed["bufferViews"][vi]["byteLength"] = json!(u32::MAX);
    assert!(
        check_owned_glb_fidelity_with_textures(&pack(&changed, &bin), &mesh, &options, &textures)
            .is_err()
    );
    let external = game::export::glb(&mesh, &options).unwrap();
    let report = check_owned_glb_fidelity(&external, &mesh, &options).unwrap();
    assert!(report.passed);
    assert_eq!(report.checked_images, 0);
    assert!(report.scope.contains("excludes_texture_contents"));
    let wrong = [("other.png".into(), textures["albedo.png"].clone())]
        .into_iter()
        .collect();
    assert!(check_owned_glb_fidelity_with_textures(&bytes, &mesh, &options, &wrong).is_err());
}
