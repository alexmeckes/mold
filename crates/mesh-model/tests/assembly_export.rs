use mesh_model::{
    assembly::*,
    game::{self, export::*},
    *,
};
fn output() -> Output {
    let mesh = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Game(game::GameOperation::Create {
                surface: game::Surface::Grid {
                    size: [2.; 2],
                    divisions: [1; 2],
                },
                origin: [0.; 3],
                material: 0,
            }),
        )
        .unwrap(),
    )
    .unwrap();
    Output {
        parts: [(
            "wall".into(),
            ResolvedPart {
                mesh,
                pivot: [0.; 3],
                sockets: [(
                    "end".into(),
                    Frame {
                        translation: [1., 0., 0.],
                        ..Default::default()
                    },
                )]
                .into(),
            },
        )]
        .into(),
        instances: vec![
            ResolvedInstance {
                name: "a".into(),
                part: "wall".into(),
                frame: Frame::default(),
            },
            ResolvedInstance {
                name: "b".into(),
                part: "wall".into(),
                frame: Frame {
                    translation: [2., 0., 0.],
                    ..Default::default()
                },
            },
        ],
    }
}
fn json(bytes: &[u8]) -> serde_json::Value {
    let n = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    serde_json::from_slice(&bytes[20..20 + n]).unwrap()
}
#[test]
fn reusable_meshes_named_nodes_and_socket_frames() {
    let o = output();
    let bytes = game::assembly_export::glb(&o, &Default::default()).unwrap();
    let j = json(&bytes);
    assert_eq!(
        bytes,
        game::assembly_export::glb(&o, &Default::default()).unwrap()
    );
    assert_eq!(j["meshes"].as_array().unwrap().len(), 1);
    assert_eq!(j["nodes"].as_array().unwrap().len(), 5);
    assert_eq!(j["nodes"][0]["children"], serde_json::json!([1, 3]));
    assert_eq!(j["nodes"][1]["mesh"], j["nodes"][3]["mesh"]);
    assert_eq!(j["nodes"][3]["matrix"][12], 2.);
    assert_eq!(j["nodes"][4]["name"], "end");
    assert_eq!(j["nodes"][4]["matrix"][12], 1.);
    assert!(
        game::assembly_export::glb(
            &o,
            &Options {
                pivot: [1., 0., 0.],
                ..Default::default()
            }
        )
        .is_err()
    );
}
#[test]
fn multiple_parts_remap_all_binary_and_texture_indices() {
    let mut o = output();
    o.parts.insert("other".into(), o.parts["wall"].clone());
    o.instances[1].part = "other".into();
    let options = Options {
        materials: [(
            0,
            Material {
                base_color_texture: Some(TextureReference {
                    uri: "base.png".into(),
                    tex_coord: 0,
                }),
                normal_texture: Some(TextureReference {
                    uri: "normal.png".into(),
                    tex_coord: 0,
                }),
                ..Default::default()
            },
        )]
        .into(),
        ..Default::default()
    };
    let bytes = game::assembly_export::glb(&o, &options).unwrap();
    let j = json(&bytes);
    assert_eq!(j["materials"][1]["normalTexture"]["index"], 3);
    assert_eq!(j["textures"][3]["source"], 3);
    assert_eq!(j["meshes"][1]["primitives"][0]["material"], 1);
    let buffers = j["buffers"][0]["byteLength"].as_u64().unwrap();
    for view in j["bufferViews"].as_array().unwrap() {
        assert!(
            view["byteOffset"].as_u64().unwrap() + view["byteLength"].as_u64().unwrap() <= buffers
        );
    }
    for mesh in j["meshes"].as_array().unwrap() {
        for accessor in mesh["primitives"][0]["attributes"]
            .as_object()
            .unwrap()
            .values()
        {
            assert!(
                (accessor.as_u64().unwrap() as usize) < j["accessors"].as_array().unwrap().len()
            );
        }
    }
    assert_ne!(
        j["meshes"][0]["primitives"][0]["attributes"]["POSITION"],
        j["meshes"][1]["primitives"][0]["attributes"]["POSITION"]
    );
}

#[test]
fn public_assembly_export_validates_untrusted_mesh_before_export_options() {
    let mut output = output();
    let part = output.parts.get_mut("wall").unwrap();
    part.mesh.vertices.values_mut().next().unwrap()[0] = f32::NAN;
    let options = Options {
        pivot: [1., 0., 0.],
        ..Default::default()
    };
    let error = game::assembly_export::glb(&output, &options)
        .unwrap_err()
        .to_string();
    assert!(error.contains("nonfinite position"), "{error}");
}
