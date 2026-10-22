use mesh_model::{
    game::{self, Edit, GameOperation, Surface},
    *,
};
fn grid() -> PolyMesh {
    let op = Operation::Game(GameOperation::Create {
        surface: Surface::Grid {
            size: [2.; 2],
            divisions: [2; 2],
        },
        origin: [0.; 3],
        material: 0,
    });
    evaluate_reference(&plan(&PolyMesh::default(), &op).unwrap()).unwrap()
}
fn edit(m: &PolyMesh, edit: Edit) -> PolyMesh {
    evaluate_reference(
        &plan(
            m,
            &Operation::Game(GameOperation::Edit {
                faces: m.faces.keys().copied().collect(),
                edit,
            }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn json(bytes: &[u8]) -> serde_json::Value {
    let len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    serde_json::from_slice(&bytes[20..20 + len]).unwrap()
}
#[test]
fn connected_charts_share_uvs_and_density_has_physical_units() {
    let m = edit(
        &grid(),
        Edit::UnwrapCharts {
            padding: 0.01,
            channel: 0,
        },
    );
    let mut vertices = std::collections::BTreeMap::new();
    for f in m.faces.values() {
        for (v, uv) in f.vertices.iter().zip(&f.corner_uvs) {
            if let Some(previous) = vertices.insert(v, *uv) {
                assert_eq!(previous, *uv);
            }
        }
    }
    let m = edit(
        &m,
        Edit::TexelDensity {
            channel: 0,
            pixels_per_unit: 128.,
            texture_size: [512, 256],
        },
    );
    // Total UV area = world area * density squared / texture pixel area.
    let area: f64 = m
        .faces
        .values()
        .map(|f| {
            (0..f.corner_uvs.len())
                .map(|i| {
                    let a = f.corner_uvs[i];
                    let b = f.corner_uvs[(i + 1) % f.corner_uvs.len()];
                    a[0] as f64 * b[1] as f64 - a[1] as f64 * b[0] as f64
                })
                .sum::<f64>()
                .abs()
                * 0.5
        })
        .sum();
    assert!((area - 0.5).abs() < 1e-6);
    assert_eq!(game::export::tangents(&m).unwrap().len(), 8);
}
#[test]
fn texture_uris_explicit_alpha_and_mikk_frames_export() {
    use game::export::*;
    let m = grid();
    let material = Material {
        alpha_mode: Some(AlphaMode::Mask),
        alpha_cutoff: 0.3,
        base_color_texture: Some(TextureReference {
            uri: "textures/base.png".into(),
            tex_coord: 0,
        }),
        normal_texture: Some(TextureReference {
            uri: "textures/normal.png".into(),
            tex_coord: 0,
        }),
        ..Default::default()
    };
    let options = Options {
        materials: [(0, material)].into(),
        ..Default::default()
    };
    let bytes = glb(&m, &options).unwrap();
    assert_eq!(bytes, glb(&m, &options).unwrap());
    let j = json(&bytes);
    assert_eq!(j["materials"][0]["alphaMode"], "MASK");
    assert_eq!(j["images"][1]["uri"], "textures/normal.png");
    assert_eq!(j["materials"][0]["normalTexture"]["index"], 1);
    assert!(j["meshes"][0]["primitives"][0]["attributes"]["TANGENT"].is_number());
    for triangle in tangents(&m).unwrap() {
        for t in triangle {
            assert!((t[0] - 1.).abs() < 1e-6);
            assert!(t[1].abs() < 1e-6);
            assert!(t[2].abs() < 1e-6);
            assert_eq!(t[3], 1.);
        }
    }
    let mut degenerate = m.clone();
    for f in degenerate.faces.values_mut() {
        f.corner_uvs.fill([0.; 2]);
    }
    assert!(glb(&degenerate, &options).is_err());
    assert!(tangents(&degenerate).is_ok());
}
#[test]
fn explicit_opaque_overrides_auto_alpha_and_uv1_normal_map_rejects() {
    use game::export::*;
    let mut mat = Material {
        base_color: [1., 1., 1., 0.2],
        ..Default::default()
    };
    let mut o = Options {
        materials: [(0, mat.clone())].into(),
        ..Default::default()
    };
    assert_eq!(
        json(&glb(&grid(), &o).unwrap())["materials"][0]["alphaMode"],
        "BLEND"
    );
    mat.alpha_mode = Some(AlphaMode::Opaque);
    o.materials.insert(0, mat.clone());
    assert_eq!(
        json(&glb(&grid(), &o).unwrap())["materials"][0]["alphaMode"],
        "OPAQUE"
    );
    mat.normal_texture = Some(TextureReference {
        uri: "normal.png".into(),
        tex_coord: 1,
    });
    o.materials.insert(0, mat);
    assert!(glb(&grid(), &o).is_err());
}

#[test]
fn bends_split_charts_and_mirrored_uvs_flip_handedness() {
    let op = Operation::Game(GameOperation::Create {
        surface: Surface::SegmentedBox {
            size: [2.; 3],
            divisions: [2; 3],
        },
        origin: [0.; 3],
        material: 0,
    });
    let m = evaluate_reference(&plan(&PolyMesh::default(), &op).unwrap()).unwrap();
    let mut m = m;
    for e in m.edges.values_mut() {
        e.seam = false;
    }
    let m = edit(
        &m,
        Edit::UnwrapCharts {
            padding: 0.01,
            channel: 0,
        },
    );
    assert_eq!(m.edges.values().filter(|e| e.seam).count(), 24);
    // Internal coplanar edges are continuous; only the 12 subdivided cube edges split.
    let mut m = grid();
    for f in m.faces.values_mut() {
        for uv in &mut f.corner_uvs {
            uv[0] = -uv[0];
        }
    }
    for tri in game::export::tangents(&m).unwrap() {
        for t in tri {
            assert!((t[0] + 1.).abs() < 1e-6);
            assert_eq!(t[3], -1.);
        }
    }
}

#[test]
fn material_texture_requirements_apply_only_to_faces_using_that_material() {
    use game::export::*;
    let mut m = grid();
    let textured = *m.faces.keys().next().unwrap();
    for (&id, f) in &mut m.faces {
        if id != textured {
            f.material = 1;
            f.corner_uvs.fill([0.; 2]);
        }
    }
    m.game_attributes
        .uv1
        .insert(textured, m.faces[&textured].corner_uvs.clone());
    let options = Options {
        materials: [
            (
                0,
                Material {
                    base_color_texture: Some(TextureReference {
                        uri: "base.png".into(),
                        tex_coord: 1,
                    }),
                    normal_texture: Some(TextureReference {
                        uri: "normal.png".into(),
                        tex_coord: 0,
                    }),
                    ..Default::default()
                },
            ),
            (
                99,
                Material {
                    normal_texture: Some(TextureReference {
                        uri: "unused.png".into(),
                        tex_coord: 1,
                    }),
                    ..Default::default()
                },
            ),
        ]
        .into(),
        ..Default::default()
    };
    let j = json(&glb(&m, &options).unwrap());
    assert!(j["meshes"][0]["primitives"][0]["attributes"]["TANGENT"].is_number());
    assert!(j["meshes"][0]["primitives"][1]["attributes"]["TANGENT"].is_number());
    assert_eq!(
        j["meshes"][0]["primitives"][1]["extras"]["geometryTangentSpace"],
        "ORTHOGONAL_FALLBACK"
    );
}
