use mesh_model::{
    export_checks::{check_glb_bytes, check_owned_glb_fidelity},
    game::{self, GameOperation, Surface},
    *,
};
use serde_json::{Value, json};
fn fixture() -> PolyMesh {
    let op = Operation::Game(GameOperation::Create {
        surface: Surface::SegmentedBox {
            size: [2.; 3],
            divisions: [1; 3],
        },
        origin: [0.; 3],
        material: 7,
    });
    evaluate_reference(&plan(&PolyMesh::default(), &op).unwrap()).unwrap()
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
fn authored_materials_and_alpha_inference_match() {
    use game::export::{AlphaMode, Material, Options};
    for mode in [
        None,
        Some(AlphaMode::Mask),
        Some(AlphaMode::Blend),
        Some(AlphaMode::Opaque),
    ] {
        for vertex_alpha in [false, true] {
            let mut mesh = fixture();
            if vertex_alpha {
                let (&id, face) = mesh.faces.iter().next().unwrap();
                mesh.game_attributes
                    .colors
                    .insert(id, vec![[0.2, 0.3, 0.4, 0.5]; face.vertices.len()]);
            }
            let mut options = Options::default();
            options.materials.insert(
                7,
                Material {
                    base_color: [0.2, 0.4, 0.6, 0.75],
                    metallic: 0.125,
                    roughness: 0.625,
                    double_sided: true,
                    alpha_mode: mode.clone(),
                    alpha_cutoff: 0.375,
                    ..Default::default()
                },
            );
            let bytes = game::export::glb(&mesh, &options).unwrap();
            assert!(
                check_owned_glb_fidelity(&bytes, &mesh, &options)
                    .unwrap()
                    .passed
            );
            options.materials.clear();
            let bytes = game::export::glb(&mesh, &options).unwrap();
            assert!(
                check_owned_glb_fidelity(&bytes, &mesh, &options)
                    .unwrap()
                    .passed
            );
        }
    }
}
#[test]
fn material_corruption_is_detected_independently_of_geometry() {
    let mesh = fixture();
    let options = game::export::Options::default();
    let (doc, binary) = unpack(&game::export::glb(&mesh, &options).unwrap());
    for mutation in 0..11 {
        let mut changed = doc.clone();
        let material = &mut changed["materials"][0];
        match mutation {
            0 => material["pbrMetallicRoughness"]["baseColorFactor"] = json!([0.1, 0.2, 0.3, 1.0]),
            1 => material["pbrMetallicRoughness"]["metallicFactor"] = json!(0.5),
            2 => material["pbrMetallicRoughness"]["roughnessFactor"] = json!(0.5),
            3 => material["doubleSided"] = json!(true),
            4 => material["alphaMode"] = json!("BLEND"),
            5 => material["alphaCutoff"] = json!(0.5),
            6 => {
                material.as_object_mut().unwrap().remove("doubleSided");
            }
            7 => material["emissiveFactor"] = json!([1., 0., 0.]),
            8 => material["extensions"] = json!({"KHR_materials_unlit": {}}),
            9 => {
                material["pbrMetallicRoughness"]["roughnessFactor"] = json!(0.8000000119209291_f64)
            }
            _ => {
                material["pbrMetallicRoughness"]
                    .as_object_mut()
                    .unwrap()
                    .remove("baseColorFactor");
            }
        }
        let bytes = pack(&changed, &binary);
        if mutation == 8 {
            assert!(check_glb_bytes(&bytes).is_err());
            assert!(check_owned_glb_fidelity(&bytes, &mesh, &options).is_err());
            continue;
        }
        assert_eq!(check_glb_bytes(&bytes).unwrap()["ok"], json!(true));
        let report = check_owned_glb_fidelity(&bytes, &mesh, &options).unwrap();
        assert!(!report.passed, "mutation {mutation}");
        assert!(report.mismatches.material_properties > 0, "{report:?}");
        assert_eq!(report.mismatches.position, 0);
    }
}

#[test]
fn texture_binding_references_are_exact_without_reading_pixels() {
    let mesh = fixture();
    let mut options = game::export::Options::default();
    options.materials.insert(
        7,
        game::export::Material {
            base_color_texture: Some(game::export::TextureReference {
                uri: "authored.png".into(),
                tex_coord: 0,
            }),
            ..Default::default()
        },
    );
    let bytes = game::export::glb(&mesh, &options).unwrap();
    assert!(
        check_owned_glb_fidelity(&bytes, &mesh, &options)
            .unwrap()
            .passed
    );
    let (doc, binary) = unpack(&bytes);
    for mutation in 0..5 {
        let mut changed = doc.clone();
        match mutation {
            0 => changed["images"][0]["uri"] = json!("substituted.png"),
            1 => changed["textures"][0]["source"] = json!(99),
            2 => changed["textures"][0]["sampler"] = json!(0),
            3 => {
                changed["materials"][0]["pbrMetallicRoughness"]["baseColorTexture"]["texCoord"] =
                    json!(1)
            }
            _ => {
                changed["materials"][0]["pbrMetallicRoughness"]["baseColorTexture"]["extensions"] =
                    json!({"KHR_texture_transform": {"offset": [0.5, 0.0]}})
            }
        }
        let bytes = pack(&changed, &binary);
        if mutation == 4 {
            assert!(check_owned_glb_fidelity(&bytes, &mesh, &options).is_err());
            continue;
        }
        let report = check_owned_glb_fidelity(&bytes, &mesh, &options).unwrap();
        assert!(!report.passed, "mutation {mutation}");
        assert!(report.mismatches.material_properties > 0);
    }
}
