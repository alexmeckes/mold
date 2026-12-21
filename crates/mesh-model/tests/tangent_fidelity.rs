use mesh_model::{
    export_checks::{check_glb_bytes, check_owned_glb_fidelity},
    game::{self, export::*},
    *,
};
use serde_json::{Value, json};
fn fixture() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Plane { size: [2.; 2] }),
        )
        .unwrap(),
    )
    .unwrap()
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
fn tangent_bits_and_marker_are_fidelity_checks() {
    let mesh = fixture();
    let options = Options::default();
    let bytes = glb(&mesh, &options).unwrap();
    assert!(
        check_owned_glb_fidelity(&bytes, &mesh, &options)
            .unwrap()
            .passed
    );
    let (doc, binary) = unpack(&bytes);
    let ai = doc["meshes"][0]["primitives"][0]["attributes"]["TANGENT"]
        .as_u64()
        .unwrap() as usize;
    let vi = doc["accessors"][ai]["bufferView"].as_u64().unwrap() as usize;
    let offset = doc["bufferViews"][vi]["byteOffset"].as_u64().unwrap() as usize;
    for frame in [[0., 1., 0., 1.], [1., 0., 0., -1.], [-1., 0., 0., 1.]] {
        let mut changed = binary.clone();
        for (k, value) in frame.into_iter().enumerate() {
            changed[offset + k * 4..offset + k * 4 + 4].copy_from_slice(&f32::to_le_bytes(value));
        }
        let bytes = pack(&doc, &changed);
        assert_eq!(check_glb_bytes(&bytes).unwrap()["ok"], json!(true));
        let report = check_owned_glb_fidelity(&bytes, &mesh, &options).unwrap();
        assert_eq!(report.mismatches.tangent, 1);
        assert_eq!(report.witnesses[0].reason, "value_bits");
    }
    for missing in [false, true] {
        let mut changed = doc.clone();
        if missing {
            changed["meshes"][0]["primitives"][0]["attributes"]
                .as_object_mut()
                .unwrap()
                .remove("TANGENT");
        } else {
            changed["meshes"][0]["primitives"][0]["extras"]["geometryTangentSpace"] =
                json!("ORTHOGONAL_FALLBACK");
        }
        let bytes = pack(&changed, &binary);
        assert_eq!(check_glb_bytes(&bytes).unwrap()["ok"], json!(true));
        let report = check_owned_glb_fidelity(&bytes, &mesh, &options).unwrap();
        assert!(!report.passed);
        assert_eq!(
            if missing {
                report.mismatches.tangent
            } else {
                report.mismatches.tangent_space
            },
            1
        );
    }
}
#[test]
fn fidelity_preserves_material_domains_mirrors_and_fallback() {
    let mut mesh = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Game(game::GameOperation::Create {
                surface: game::Surface::Grid {
                    size: [4.; 2],
                    divisions: [4; 2],
                },
                origin: [0.; 3],
                material: 0,
            }),
        )
        .unwrap(),
    )
    .unwrap();
    for (index, face) in mesh.faces.values_mut().enumerate() {
        face.material = index as u32;
        face.shading = shading::FaceShading::Smooth;
        if index == 7 {
            face.corner_uvs.fill([0.; 2]);
        } else if index == 3 {
            for uv in &mut face.corner_uvs {
                uv[0] = -uv[0];
            }
        }
    }
    let options = Options {
        materials: (0..16)
            .filter(|id| *id != 7)
            .map(|id| {
                (
                    id,
                    Material {
                        normal_texture: Some(TextureReference {
                            uri: "normal.png".into(),
                            tex_coord: 0,
                        }),
                        ..Default::default()
                    },
                )
            })
            .collect(),
        ..Default::default()
    };
    let bytes = glb(&mesh, &options).unwrap();
    let report = check_owned_glb_fidelity(&bytes, &mesh, &options).unwrap();
    assert!(report.passed, "{report:?}");
    let mut with_degenerate_normal_map = options;
    with_degenerate_normal_map
        .materials
        .insert(7, with_degenerate_normal_map.materials[&0].clone());
    assert!(
        check_owned_glb_fidelity(&bytes, &mesh, &with_degenerate_normal_map)
            .unwrap_err()
            .contains("nondegenerate UV0 triangles")
    );
    assert!(
        glb(&mesh, &with_degenerate_normal_map)
            .unwrap_err()
            .to_string()
            .contains("nondegenerate UV0 triangles")
    );
}
