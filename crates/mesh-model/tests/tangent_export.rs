use mesh_model::{
    game::export::*,
    obj::{ImportOptions, import_obj},
    *,
};
fn sliver() -> PolyMesh {
    // A real narrow-corner triangle with nonzero world and UV areas. The f32
    // reference Mikk angle weight rounds its first corner to zero, returning a
    // finite zero tangent while reporting success.
    let text = "v -0.04759833216667175 0.20841526985168457 -0.18179050087928772\nv -0.11609543114900589 -0.22119006514549255 -0.17739537358283997\nv -0.1161055937409401 -0.22109660506248474 -0.17736917734146118\nvt 0.17622709274291992 0.039607226848602295\nvt 0.14903919398784637 0.03920556232333183\nvt 0.14904488623142242 0.039203349500894547\nf 1/1 2/2 3/3\n";
    import_obj(text, &ImportOptions::default(), 1).unwrap().mesh
}
fn decode(bytes: &[u8]) -> (serde_json::Value, usize) {
    let len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    (
        serde_json::from_slice(&bytes[20..20 + len]).unwrap(),
        28 + len,
    )
}
fn attribute(
    bytes: &[u8],
    j: &serde_json::Value,
    base: usize,
    name: &str,
    n: usize,
) -> Vec<Vec<f32>> {
    let a = &j["accessors"][j["meshes"][0]["primitives"][0]["attributes"][name]
        .as_u64()
        .unwrap() as usize];
    let v = &j["bufferViews"][a["bufferView"].as_u64().unwrap() as usize];
    let start = base + v["byteOffset"].as_u64().unwrap() as usize;
    (0..a["count"].as_u64().unwrap() as usize)
        .map(|i| {
            (0..n)
                .map(|k| {
                    f32::from_le_bytes(
                        bytes[start + (i * n + k) * 4..start + (i * n + k + 1) * 4]
                            .try_into()
                            .unwrap(),
                    )
                })
                .collect()
        })
        .collect()
}
#[test]
fn finite_zero_mikk_corner_gets_explicit_valid_fallback_without_normal_map() {
    let m = sliver();
    let bytes = glb(&m, &Default::default()).unwrap();
    let (j, base) = decode(&bytes);
    assert_eq!(
        j["meshes"][0]["primitives"][0]["extras"]["geometryTangentSpace"],
        "ORTHOGONAL_FALLBACK"
    );
    let ns = attribute(&bytes, &j, base, "NORMAL", 3);
    let ts = attribute(&bytes, &j, base, "TANGENT", 4);
    for (n, t) in ns.iter().zip(&ts) {
        let length = t[..3].iter().map(|x| x * x).sum::<f32>().sqrt();
        let dot = n.iter().zip(t).map(|(n, t)| n * t).sum::<f32>();
        assert!((length - 1.).abs() < 1e-6);
        assert!(dot.abs() < 1e-6);
        assert!([-1., 1.].contains(&t[3]));
    }
    let material = Material {
        normal_texture: Some(TextureReference {
            uri: "normal.png".into(),
            tex_coord: 0,
        }),
        ..Default::default()
    };
    let options = Options {
        materials: [(0, material)].into(),
        ..Default::default()
    };
    let error = glb(&m, &options).unwrap_err().to_string();
    assert!(
        error.contains("MikkTSpace") && error.contains("nonunit"),
        "{error}"
    );
    for triangle in tangents(&m).unwrap() {
        for t in triangle {
            assert!((t[..3].iter().map(|x| x * x).sum::<f32>() - 1.).abs() < 1e-6);
        }
    }
}
#[test]
fn ordinary_mikk_frames_keep_compatibility_marker() {
    let m = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Plane { size: [2.; 2] }),
        )
        .unwrap(),
    )
    .unwrap();
    let bytes = glb(&m, &Default::default()).unwrap();
    let (j, _) = decode(&bytes);
    assert_eq!(
        j["meshes"][0]["primitives"][0]["extras"]["geometryTangentSpace"],
        "MIKKTSPACE"
    );
}
