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
    primitive_attribute(bytes, j, base, 0, name, n)
}
fn primitive_attribute(
    bytes: &[u8],
    j: &serde_json::Value,
    base: usize,
    primitive: usize,
    name: &str,
    n: usize,
) -> Vec<Vec<f32>> {
    let a = &j["accessors"][j["meshes"][0]["primitives"][primitive]["attributes"][name]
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

#[test]
fn material_domains_keep_mirrored_tangents_and_isolate_degenerate_uv_fallback() {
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
    let (json, base) = decode(&bytes);
    let primitives = json["meshes"][0]["primitives"].as_array().unwrap();
    assert_eq!(primitives.len(), 16);
    for (index, primitive) in primitives.iter().enumerate() {
        let (marker, expected) = match index {
            3 => ("MIKKTSPACE", [-1., 0., 0., -1.]),
            7 => ("ORTHOGONAL_FALLBACK", [0., -1., 0., 1.]),
            _ => ("MIKKTSPACE", [1., 0., 0., 1.]),
        };
        assert_eq!(primitive["extras"]["geometryTangentSpace"], marker);
        let tangents = primitive_attribute(&bytes, &json, base, index, "TANGENT", 4);
        assert_eq!(tangents.len(), 6);
        for tangent in tangents {
            for (actual, expected) in tangent.into_iter().zip(expected) {
                assert!((actual - expected).abs() < 1e-6);
            }
        }
        for normal in primitive_attribute(&bytes, &json, base, index, "NORMAL", 3) {
            assert_eq!(normal, [0., 0., 1.]);
        }
    }
    let mut with_degenerate_normal_map = options;
    with_degenerate_normal_map
        .materials
        .insert(7, with_degenerate_normal_map.materials[&0].clone());
    assert!(
        glb(&mesh, &with_degenerate_normal_map)
            .unwrap_err()
            .to_string()
            .contains("nondegenerate UV0 triangles")
    );
}
