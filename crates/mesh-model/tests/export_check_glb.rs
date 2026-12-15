use mesh_model::export_checks::check_glb;
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!(
            "../../artifacts/local/export-check-glb-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn check(&self, text: &str, binary: &[u8]) -> Result<Value, String> {
        let padded = |length: usize| length.next_multiple_of(4);
        let text_size = padded(text.len());
        let bin_size = padded(binary.len());
        let mut glb = Vec::new();
        for word in [
            0x46546c67,
            2,
            (28 + text_size + bin_size) as u32,
            text_size as u32,
            0x4e4f534a,
        ] {
            glb.extend(word.to_le_bytes());
        }
        glb.extend(text.as_bytes());
        glb.resize(20 + text_size, b' ');
        glb.extend((bin_size as u32).to_le_bytes());
        glb.extend(0x004e4942_u32.to_le_bytes());
        glb.extend(binary);
        glb.resize(28 + text_size + bin_size, 0);
        let path = self.0.join("model.glb");
        fs::write(&path, glb).unwrap();
        check_glb(&path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn tetrahedron() -> (Value, Vec<u8>) {
    let vertices: [[f32; 3]; 4] = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    // The source uses unindexed per-corner positions and no prescribed welding.
    let binary: Vec<_> = [0, 2, 1, 0, 1, 3, 1, 2, 3, 2, 0, 3]
        .into_iter()
        .flat_map(|i| vertices[i].into_iter().flat_map(f32::to_le_bytes))
        .collect();
    let doc = json!({"asset":{"version":"2.0"},
        "buffers":[{"byteLength":binary.len()}],
        "bufferViews":[{"buffer":0,"byteLength":binary.len()}],
        "accessors":[{"bufferView":0,"componentType":5126,"count":12,"type":"VEC3"}],
        "meshes":[{"name":"tetrahedron","primitives":[{"attributes":{"POSITION":0}}]}],
        "nodes":[{"children":[1],"scale":[-1,1,1],"translation":[2,3,4]},
                 {"mesh":0,"name":"part","translation":[1,0,0]}],
        "scenes":[{"nodes":[0]}]});
    (doc, binary)
}

#[test]
fn reflected_instances_use_exact_world_seams_and_drawn_winding() {
    let scratch = Scratch::new();
    let (doc, mut bytes) = tetrahedron();
    let report = scratch.check(&doc.to_string(), &bytes).unwrap();
    assert_eq!(report["ok"], true);
    assert_eq!(
        report["bounds"],
        json!({"min":[0.,-5.,3.],"max":[1.,-4.,4.]})
    );
    let counts = &report["instances"][0]["counts"];
    assert_eq!(counts["position_vertices"], 4);
    assert_eq!(counts["closed_outward"], true);
    assert_eq!(counts["signed_volume"], 1.0 / 6.0);

    // Move one occurrence of the origin a tiny but still represented distance.
    bytes[..4].copy_from_slice(&0.0000001_f32.to_le_bytes());
    let report = scratch.check(&doc.to_string(), &bytes).unwrap();
    assert_eq!(report["instances"][0]["counts"]["position_vertices"], 5);
    assert_eq!(report["instances"][0]["counts"]["closed_outward"], false);
}

#[test]
fn rejects_duplicate_json_keys_and_unreachable_invalid_data() {
    let scratch = Scratch::new();
    let (mut doc, bytes) = tetrahedron();
    let duplicate = doc
        .to_string()
        .replace(r#""version":"2.0""#, r#""version":"2.0","version":"2.0""#);
    assert_eq!(
        scratch.check(&duplicate, &bytes).unwrap_err(),
        "invalid GLB JSON"
    );
    doc["nodes"]
        .as_array_mut()
        .unwrap()
        .push(json!({"children":[2]}));
    assert_eq!(
        scratch.check(&doc.to_string(), &bytes).unwrap_err(),
        "node hierarchy cycle"
    );
    doc["nodes"].as_array_mut().unwrap().pop();
    doc["meshes"]
        .as_array_mut()
        .unwrap()
        .push(json!({"primitives":[{"attributes":{"POSITION":0},"indices":0}]}));
    assert_eq!(
        scratch.check(&doc.to_string(), &bytes).unwrap_err(),
        "unsupported geometry accessor"
    );
}

#[test]
fn json_integer_guards_precede_binary64_conversion() {
    let scratch = Scratch::new();
    let (mut doc, bytes) = tetrahedron();
    doc["scene"] = json!(0);
    let negative_zero = doc.to_string().replace(r#""scene":0"#, r#""scene":-0"#);
    assert_eq!(scratch.check(&negative_zero, &bytes).unwrap()["ok"], true);

    let too_large = doc
        .to_string()
        .replace("[2,3,4]", "[1000000000000000019884624838657,3,4]");
    assert_eq!(
        scratch.check(&too_large, &bytes).unwrap_err(),
        "nonfinite or excessive translation"
    );
}

#[test]
fn singular_integer_matrices_are_rejected_before_conversion() {
    let scratch = Scratch::new();
    let (doc, bytes) = tetrahedron();
    for entries in [
        "9007199254740992,27021597764222976,0,0,9007199254740993,27021597764222979,0,0",
        "36893488147419103232,110680464442257309696,0,0,36893488147419103233,110680464442257309699,0,0",
    ] {
        let text = doc.to_string().replace(
            r#""scale":[-1,1,1],"translation":[2,3,4]"#,
            &format!(r#""matrix":[{entries},0,0,1,0,2,3,4,1]"#),
        );
        assert_eq!(
            scratch.check(&text, &bytes).unwrap_err(),
            "singular or excessive transform"
        );
    }
}
