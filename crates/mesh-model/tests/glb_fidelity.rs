use mesh_model::{
    export_checks::check_owned_glb_fidelity,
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
    let mut m = evaluate_reference(&plan(&PolyMesh::default(), &op).unwrap()).unwrap();
    let ids = m.faces.keys().copied().collect::<Vec<_>>();
    m.faces.get_mut(&ids[1]).unwrap().material = 42;
    for id in &ids[2..] {
        m.faces.get_mut(id).unwrap().shading = FaceShading::Smooth;
    }
    m.faces.get_mut(&ids[1]).unwrap().corner_uvs[0] = [0.125, 0.875];
    let n = m.faces[&ids[0]].vertices.len();
    m.game_attributes.uv1.insert(ids[0], vec![[0.25, 0.75]; n]);
    m.game_attributes
        .colors
        .insert(ids[0], vec![[0.1, 0.2, 0.3, 0.4]; n]);
    m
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
fn owned_attributes_materials_and_padding_are_exact() {
    let m = fixture();
    for pivot in [[0.; 3], [-0., 0., -0.], [0.125, 0.25, 0.5]] {
        let options = game::export::Options {
            pivot,
            ..Default::default()
        };
        let bytes = game::export::glb(&m, &options).unwrap();
        let r = check_owned_glb_fidelity(&bytes, &m, &options).unwrap();
        assert!(r.passed, "{r:?}");
        assert_eq!(r.checked_corners, r.checked_triangles * 3);
        let (doc, bin) = unpack(&bytes);
        for channel in ["POSITION", "NORMAL", "TEXCOORD_0", "TEXCOORD_1", "COLOR_0"] {
            let a = doc["meshes"][0]["primitives"][0]["attributes"][channel]
                .as_u64()
                .unwrap() as usize;
            let v = doc["accessors"][a]["bufferView"].as_u64().unwrap() as usize;
            let offset = doc["bufferViews"][v]["byteOffset"].as_u64().unwrap() as usize;
            let mut corrupt = bin.clone();
            corrupt[offset] ^= 1;
            let changed = pack(&doc, &corrupt);
            if channel != "POSITION" {
                assert_eq!(
                    mesh_model::export_checks::check_glb_bytes(&changed).unwrap()["ok"],
                    json!(true)
                );
            }
            let r = check_owned_glb_fidelity(&changed, &m, &options).unwrap();
            assert!(!r.passed, "{channel}");
            assert_eq!(r.witnesses[0].channel, channel);
            assert_eq!(r.witnesses[0].reason, "value_bits");
        }
    }
}
#[test]
fn owned_structure_and_malformed_accessors() {
    let m = fixture();
    let o = game::export::Options::default();
    let bytes = game::export::glb(&m, &o).unwrap();
    let (doc, bin) = unpack(&bytes);
    for mutation in 0..4 {
        let mut d = doc.clone();
        match mutation {
            0 => d["nodes"][0]["translation"] = json!([1, 0, 0]),
            1 => d["meshes"][0]["primitives"][0]["material"] = json!(1),
            2 => {
                d["meshes"][0]["primitives"][0]["attributes"]
                    .as_object_mut()
                    .unwrap()
                    .remove("NORMAL");
            }
            _ => {
                let a = d["meshes"][0]["primitives"][0]["attributes"]["POSITION"]
                    .as_u64()
                    .unwrap() as usize;
                let v = d["accessors"][a]["bufferView"].as_u64().unwrap() as usize;
                let offset = d["bufferViews"][v]["byteOffset"].as_u64().unwrap() as usize;
                let mut b = bin.clone();
                for k in 0..12 {
                    b.swap(offset + k, offset + 12 + k);
                }
                assert!(
                    !check_owned_glb_fidelity(&pack(&d, &b), &m, &o)
                        .unwrap()
                        .passed
                );
                continue;
            }
        }
        let report = check_owned_glb_fidelity(&pack(&d, &bin), &m, &o).unwrap();
        assert!(!report.passed);
        if mutation == 2 {
            assert_eq!(report.witnesses[0].reason, "channel_presence");
        }
    }
    let mut d = doc.clone();
    d["accessors"][0]["count"] = json!(99999999);
    assert!(check_owned_glb_fidelity(&pack(&d, &bin), &m, &o).is_err());
    assert!(check_owned_glb_fidelity(&bytes[..bytes.len() - 1], &m, &o).is_err());
}

#[test]
fn signed_zero_attribute_bits_and_witness_cap() {
    let m = fixture();
    let options = game::export::Options::default();
    let bytes = game::export::glb(&m, &options).unwrap();
    let (doc, mut binary) = unpack(&bytes);
    let mut changed = 0;
    for primitive in doc["meshes"][0]["primitives"].as_array().unwrap() {
        let ai = primitive["attributes"]["TEXCOORD_1"].as_u64().unwrap() as usize;
        let a = &doc["accessors"][ai];
        let vi = a["bufferView"].as_u64().unwrap() as usize;
        let start = doc["bufferViews"][vi]["byteOffset"].as_u64().unwrap() as usize;
        for corner in 0..a["count"].as_u64().unwrap() as usize {
            let offset = start + corner * 8;
            if binary[offset..offset + 4] == 0f32.to_le_bytes() {
                binary[offset..offset + 4].copy_from_slice(&(-0f32).to_le_bytes());
                changed += 1;
            }
        }
    }
    assert!(changed > 16);
    let report = check_owned_glb_fidelity(&pack(&doc, &binary), &m, &options).unwrap();
    assert!(!report.passed);
    assert_eq!(report.mismatches.texcoord_1, changed);
    assert_eq!(report.witnesses.len(), 16);
}
