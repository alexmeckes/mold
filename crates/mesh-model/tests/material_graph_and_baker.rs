use mesh_model::game::bake::{
    ExtendedBakeOptions, HighPolySource, MAX_BAKE_SIZE, bake_extended_maps,
};
use mesh_model::game::export::Material;
use mesh_model::game::material_graph::{
    BlendMode, ColorStop, MatNode, MaterialGraph, MaterialGraphOptions, MathOp, OutputPbrPins,
    VoronoiMode, evaluate_material_graph, mossy_carved_stone_graph, stitched_leather_graph,
    worn_painted_armor_graph,
};
use mesh_model::game::texture_compress::{
    KTX2_IDENTIFIER, VK_FORMAT_BC1_RGB_SRGB_BLOCK, VK_FORMAT_BC1_RGB_UNORM_BLOCK,
    VK_FORMAT_BC4_UNORM_BLOCK, VK_FORMAT_BC5_UNORM_BLOCK, compute_psnr_u8, decode_bc1_image,
    decode_bc4_image, decode_bc5_image, encode_bc1_image, encode_bc4_image, encode_bc5_image,
    extract_ktx2_level, inspect_ktx2, mip_level_count, rgb_to_rg, write_ktx2_bc1, write_ktx2_bc4,
    write_ktx2_bc5,
};
use mesh_model::{
    FaceId, FaceShading, Operation, PolyFace, PolyMesh, Primitive, VertexId, evaluate_reference,
    plan, select_normal, validate,
};
use std::collections::{BTreeMap, BTreeSet};

const PNG_SIG: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];

fn beveled_pocket_box() -> PolyMesh {
    let box_mesh = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box {
                size: [4.0, 3.0, 2.0],
            }),
        )
        .unwrap(),
    )
    .unwrap();
    let top = select_normal(&box_mesh, [0.0, 0.0, 1.0], 0.999).unwrap()[0];
    let inset = evaluate_reference(
        &plan(
            &box_mesh,
            &Operation::Inset {
                face: top,
                distance: 0.45,
            },
        )
        .unwrap(),
    )
    .unwrap();
    let pocket_floor = select_normal(&inset, [0.0, 0.0, 1.0], 0.999)
        .unwrap()
        .into_iter()
        .min_by(|a, b| {
            let ca = inset.faces[a].vertices.len();
            let cb = inset.faces[b].vertices.len();
            ca.cmp(&cb).then_with(|| a.cmp(b))
        })
        .unwrap();
    evaluate_reference(
        &plan(
            &inset,
            &Operation::Extrude {
                faces: vec![pocket_floor],
                offset: [0.0, 0.0, -0.65],
            },
        )
        .unwrap(),
    )
    .unwrap()
}

fn unit_box_mesh() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box {
                size: [2.0, 2.0, 2.0],
            }),
        )
        .unwrap(),
    )
    .unwrap()
}

fn rgb_variance(buf: &[u8]) -> f64 {
    let n = buf.len() as f64;
    if n == 0.0 {
        return 0.0;
    }
    let mean = buf.iter().map(|&b| f64::from(b)).sum::<f64>() / n;
    buf.iter()
        .map(|&b| {
            let d = f64::from(b) - mean;
            d * d
        })
        .sum::<f64>()
        / n
}

/// Build an intentionally dirty, non-manifold, open, self-intersecting high-poly triangle soup
/// wrapped around the 2×2×2 unit box `[-1, 1]^3`, featuring:
/// - Sculpted outward bumps & inward recesses on faces
/// - Inner opposing walls (so thickness/SSS rays hit at distinct depths)
/// - Deliberate non-manifold T-junctions & self-intersecting fins
/// - Smooth vertex colors (distinct per side) and 3 material IDs (`0`, `1`, `2`)
type DirtySoupData = (Vec<[f32; 3]>, Vec<[u32; 3]>, Vec<[f32; 4]>, Vec<u32>);
type FaceAxisSpec = ([f32; 3], [f32; 3], [f32; 3], u32, [f32; 4]);

fn build_dirty_high_poly_soup() -> DirtySoupData {
    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut triangles: Vec<[u32; 3]> = Vec::new();
    let mut vertex_colors: Vec<[f32; 4]> = Vec::new();
    let mut face_materials: Vec<u32> = Vec::new();

    let grid = 12usize;
    let face_axes: [FaceAxisSpec; 6] = [
        (
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            0,
            [0.2, 0.85, 0.3, 1.0],
        ),
        (
            [0.0, 0.0, -1.0],
            [1.0, 0.0, 0.0],
            [0.0, -1.0, 0.0],
            0,
            [0.25, 0.6, 0.85, 1.0],
        ),
        (
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            1,
            [0.92, 0.22, 0.18, 1.0],
        ),
        (
            [-1.0, 0.0, 0.0],
            [0.0, -1.0, 0.0],
            [0.0, 0.0, 1.0],
            1,
            [0.18, 0.3, 0.92, 1.0],
        ),
        (
            [0.0, 1.0, 0.0],
            [-1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            2,
            [0.95, 0.78, 0.18, 1.0],
        ),
        (
            [0.0, -1.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            2,
            [0.82, 0.32, 0.88, 1.0],
        ),
    ];

    for (normal, tangent, bitangent, mat_id, base_col) in face_axes {
        let base_v = positions.len() as u32;
        for iy in 0..=grid {
            let v = (iy as f32 / grid as f32) * 2.0 - 1.0;
            for ix in 0..=grid {
                let u = (ix as f32 / grid as f32) * 2.0 - 1.0;
                // Sculpted radial dome + sinusoidal ridge displacement in [-0.11, +0.11]
                let r2 = u * u + v * v;
                let bump =
                    0.08 * (u * std::f32::consts::PI).cos() * (v * std::f32::consts::PI).cos()
                        - 0.04 * (r2 - 0.5);
                let disp = 1.0 + bump;
                let p = [
                    normal[0] * disp + tangent[0] * u + bitangent[0] * v,
                    normal[1] * disp + tangent[1] * u + bitangent[1] * v,
                    normal[2] * disp + tangent[2] * u + bitangent[2] * v,
                ];
                positions.push(p);
                let mod_c = 0.7 + 0.3 * (0.5 + 0.5 * u);
                vertex_colors.push([
                    (base_col[0] * mod_c).clamp(0.0, 1.0),
                    (base_col[1] * mod_c).clamp(0.0, 1.0),
                    (base_col[2] * mod_c).clamp(0.0, 1.0),
                    1.0,
                ]);
            }
        }
        let stride = (grid + 1) as u32;
        for iy in 0..grid as u32 {
            for ix in 0..grid as u32 {
                let a = base_v + iy * stride + ix;
                let b = a + 1;
                let c = a + stride;
                let d = c + 1;
                // Deliberately leave a small open hole in the interior of one patch to keep the
                // soup non-watertight, and vary materials across sub-regions.
                if mat_id == 0 && ix == 0 && iy == 0 {
                    continue;
                }
                let local_mat = if ix > (grid as u32 / 2) && mat_id == 0 {
                    2
                } else {
                    mat_id
                };
                triangles.push([a, b, d]);
                face_materials.push(local_mat);
                triangles.push([a, d, c]);
                face_materials.push(local_mat);
            }
        }
    }

    // Add an inner opposing baffle slab inside the box (for varied thickness/SSS distances)
    // AND a deliberate non-manifold / self-intersecting fin + degenerate zero-area triangle!
    let inner_base = positions.len() as u32;
    for p in [
        [-0.7, -0.7, 0.55],
        [0.7, -0.7, 0.55],
        [0.7, 0.7, 0.55],
        [-0.7, 0.7, 0.55],
        // Non-manifold fin protruding through top face (self-intersecting!)
        [-0.2, 0.0, 0.8],
        [0.2, 0.0, 0.8],
        [0.0, 0.0, 1.25],
    ] {
        positions.push(p);
        vertex_colors.push([1.0, 1.0, 1.0, 1.0]);
    }
    // Inner slab (facing down toward interior)
    triangles.push([inner_base, inner_base + 2, inner_base + 1]);
    face_materials.push(1);
    triangles.push([inner_base, inner_base + 3, inner_base + 2]);
    face_materials.push(1);
    // Self-intersecting non-manifold fin (3 copies sharing an edge + degenerate tri)
    triangles.push([inner_base + 4, inner_base + 5, inner_base + 6]);
    face_materials.push(2);
    triangles.push([inner_base + 4, inner_base + 5, inner_base + 6]);
    face_materials.push(2);
    triangles.push([inner_base + 4, inner_base + 4, inner_base + 5]); // degenerate zero-area
    face_materials.push(0);

    (positions, triangles, vertex_colors, face_materials)
}

#[test]
fn material_graph_starter_presets_evaluate_deterministically() {
    let mesh = beveled_pocket_box();
    let opts = MaterialGraphOptions {
        resolution: 128,
        ao_samples: 8,
        dilation_px: 4,
        ..MaterialGraphOptions::default()
    };

    let presets = [
        ("worn_painted_armor", worn_painted_armor_graph()),
        ("mossy_carved_stone", mossy_carved_stone_graph()),
        ("stitched_leather", stitched_leather_graph()),
    ];

    for (name, graph) in &presets {
        // JSON serialization roundtrip + DAG validation
        let json = serde_json::to_string(graph).unwrap();
        let parsed: MaterialGraph = serde_json::from_str(&json).unwrap();
        assert_eq!(&parsed, graph, "{name}: JSON roundtrip mismatch");
        parsed.validate().unwrap();

        let maps = evaluate_material_graph(&mesh, &parsed, &opts).unwrap();
        assert_eq!(maps.resolution, 128);
        assert!(maps.coverage > 0.2, "{name}: coverage {}", maps.coverage);
        assert!(maps.albedo_png.starts_with(&PNG_SIG));
        assert!(maps.metallic_roughness_png.starts_with(&PNG_SIG));
        assert!(maps.normal_png.starts_with(&PNG_SIG));
        assert!(maps.ao_png.starts_with(&PNG_SIG));
        assert_eq!(maps.albedo_rgb.len(), 128 * 128 * 3);
        assert_eq!(maps.ao_gray.len(), 128 * 128);

        let alb_var = rgb_variance(&maps.albedo_rgb);
        let norm_var = rgb_variance(&maps.normal_rgb);
        assert!(alb_var > 2.0, "{name}: albedo variance too low ({alb_var})");
        assert!(
            norm_var > 0.5,
            "{name}: normal variance too low ({norm_var})"
        );
        println!(
            "[material_graph:{name}] res={} coverage={:.3} alb_var={:.1} norm_var={:.1} png_bytes={}",
            maps.resolution,
            maps.coverage,
            alb_var,
            norm_var,
            maps.albedo_png.len()
        );
    }

    // Bit-exact determinism check
    let a = evaluate_material_graph(&mesh, &worn_painted_armor_graph(), &opts).unwrap();
    let b = evaluate_material_graph(&mesh, &worn_painted_armor_graph(), &opts).unwrap();
    assert_eq!(a.albedo_rgb, b.albedo_rgb);
    assert_eq!(a.metallic_roughness_rgb, b.metallic_roughness_rgb);
    assert_eq!(a.normal_rgb, b.normal_rgb);
    assert_eq!(a.ao_gray, b.ao_gray);
    assert_eq!(a.albedo_png, b.albedo_png);
}

#[test]
fn material_graph_covers_all_node_families_and_emissive() {
    let mesh = beveled_pocket_box();
    let mut nodes = BTreeMap::new();
    nodes.insert("pos".into(), MatNode::WorldPosition);
    nodes.insert("nrm".into(), MatNode::WorldNormal);
    nodes.insert("uv".into(), MatNode::UvCoord);
    nodes.insert(
        "noise".into(),
        MatNode::Noise3D {
            scale: 4.0,
            seed: 1,
        },
    );
    nodes.insert(
        "fbm".into(),
        MatNode::Fbm3D {
            scale: 6.0,
            octaves: 3,
            lacunarity: 2.0,
            gain: 0.5,
            seed: 2,
        },
    );
    nodes.insert(
        "vor_f1".into(),
        MatNode::Voronoi3D {
            scale: 5.0,
            jitter: 0.8,
            mode: VoronoiMode::F1,
            seed: 3,
        },
    );
    nodes.insert(
        "vor_edge".into(),
        MatNode::Voronoi3D {
            scale: 5.0,
            jitter: 0.8,
            mode: VoronoiMode::F2MinusF1,
            seed: 3,
        },
    );
    nodes.insert(
        "vor_id".into(),
        MatNode::Voronoi3D {
            scale: 5.0,
            jitter: 0.8,
            mode: VoronoiMode::CellId,
            seed: 3,
        },
    );
    nodes.insert(
        "triplanar".into(),
        MatNode::Triplanar {
            source: "noise".into(),
            scale: 3.0,
            sharpness: 4.0,
        },
    );
    nodes.insert(
        "curv".into(),
        MatNode::CurvatureMask {
            gain: 2.0,
            bias: 0.0,
        },
    );
    nodes.insert("ao".into(), MatNode::AoMask { power: 1.2 });
    nodes.insert(
        "slope".into(),
        MatNode::HeightSlopeMask {
            height_min: 0.2,
            height_max: 0.9,
            slope_min: 0.3,
            slope_max: 1.0,
        },
    );
    nodes.insert(
        "wear".into(),
        MatNode::EdgeWear {
            curvature_gain: 2.0,
            noise_scale: 5.0,
            noise_strength: 0.4,
            threshold: 0.4,
            seed: 5,
        },
    );
    nodes.insert(
        "weave".into(),
        MatNode::FabricWeave {
            scale: 20.0,
            thread_width: 0.75,
            contrast: 0.6,
        },
    );
    nodes.insert(
        "leather".into(),
        MatNode::LeatherGrain {
            scale: 12.0,
            pore_depth: 0.6,
            seed: 6,
        },
    );
    nodes.insert(
        "stone".into(),
        MatNode::StoneFracture {
            scale: 4.0,
            crack_width: 0.08,
            depth: 0.85,
            seed: 7,
        },
    );
    nodes.insert(
        "wood".into(),
        MatNode::WoodRings {
            scale: 6.0,
            ring_frequency: 8.0,
            turbulence: 0.35,
            seed: 8,
        },
    );
    nodes.insert("c0".into(), MatNode::ConstantScalar { value: 0.25 });
    nodes.insert(
        "m_add".into(),
        MatNode::Math {
            op: MathOp::Add,
            a: "noise".into(),
            b: "fbm".into(),
            factor: None,
        },
    );
    nodes.insert(
        "m_sub".into(),
        MatNode::Math {
            op: MathOp::Sub,
            a: "vor_f1".into(),
            b: "vor_edge".into(),
            factor: None,
        },
    );
    nodes.insert(
        "m_mul".into(),
        MatNode::Math {
            op: MathOp::Mul,
            a: "triplanar".into(),
            b: "wood".into(),
            factor: None,
        },
    );
    nodes.insert(
        "m_min".into(),
        MatNode::Math {
            op: MathOp::Min,
            a: "weave".into(),
            b: "leather".into(),
            factor: None,
        },
    );
    nodes.insert(
        "m_max".into(),
        MatNode::Math {
            op: MathOp::Max,
            a: "stone".into(),
            b: "curv".into(),
            factor: None,
        },
    );
    nodes.insert(
        "m_pow".into(),
        MatNode::Math {
            op: MathOp::Pow,
            a: "ao".into(),
            b: "c0".into(),
            factor: None,
        },
    );
    nodes.insert(
        "m_lerp".into(),
        MatNode::Math {
            op: MathOp::Lerp,
            a: "m_mul".into(),
            b: "m_max".into(),
            factor: Some("slope".into()),
        },
    );
    nodes.insert(
        "height_mix".into(),
        MatNode::Remap {
            input: "m_lerp".into(),
            in_min: 0.0,
            in_max: 1.0,
            out_min: 0.1,
            out_max: 0.9,
            clamp: true,
        },
    );
    nodes.insert(
        "ramp".into(),
        MatNode::ColorRamp {
            input: "height_mix".into(),
            stops: vec![
                ColorStop {
                    position: 0.0,
                    color: [0.1, 0.2, 0.5],
                },
                ColorStop {
                    position: 0.5,
                    color: [0.8, 0.4, 0.1],
                },
                ColorStop {
                    position: 1.0,
                    color: [0.95, 0.9, 0.7],
                },
            ],
        },
    );
    nodes.insert(
        "glow".into(),
        MatNode::ConstantColor {
            rgb: [0.9, 0.35, 0.1],
        },
    );
    nodes.insert(
        "b_mul".into(),
        MatNode::BlendColor {
            mode: BlendMode::Multiply,
            a: "ramp".into(),
            b: "glow".into(),
            factor: "m_min".into(),
        },
    );
    nodes.insert(
        "b_ovr".into(),
        MatNode::BlendColor {
            mode: BlendMode::Overlay,
            a: "b_mul".into(),
            b: "ramp".into(),
            factor: "wear".into(),
        },
    );
    nodes.insert(
        "b_scr".into(),
        MatNode::BlendColor {
            mode: BlendMode::Screen,
            a: "b_ovr".into(),
            b: "glow".into(),
            factor: "vor_id".into(),
        },
    );
    nodes.insert(
        "nrm_h".into(),
        MatNode::NormalFromHeight {
            height: "height_mix".into(),
            strength: 2.5,
        },
    );
    nodes.insert(
        "emissive_out".into(),
        MatNode::BlendColor {
            mode: BlendMode::Mix,
            a: "b_mul".into(),
            b: "glow".into(),
            factor: "m_pow".into(),
        },
    );
    // Keep m_add and m_sub reachable via roughness chain
    nodes.insert(
        "rgh_mix".into(),
        MatNode::Math {
            op: MathOp::Lerp,
            a: "m_add".into(),
            b: "m_sub".into(),
            factor: Some("c0".into()),
        },
    );

    let graph = MaterialGraph {
        nodes,
        output: OutputPbrPins {
            base_color: "b_scr".into(),
            metallic: "wear".into(),
            roughness: "rgh_mix".into(),
            ao: Some("ao".into()),
            height: Some("height_mix".into()),
            normal: Some("nrm_h".into()),
            emissive: Some("emissive_out".into()),
        },
    };
    graph.validate().unwrap();

    let maps = evaluate_material_graph(
        &mesh,
        &graph,
        &MaterialGraphOptions {
            resolution: 64,
            ao_samples: 4,
            dilation_px: 2,
            ..MaterialGraphOptions::default()
        },
    )
    .unwrap();

    let em_png = maps.emissive_png.as_ref().expect("emissive PNG present");
    let em_rgb = maps.emissive_rgb.as_ref().expect("emissive RGB present");
    assert!(em_png.starts_with(&PNG_SIG));
    assert_eq!(em_rgb.len(), 64 * 64 * 3);
    assert!(
        em_rgb.iter().any(|&v| v > 10),
        "emissive should be non-black"
    );
    assert!(rgb_variance(&maps.normal_rgb) > 0.5);
}

#[test]
fn material_graph_validation_rejects_cycles_missing_refs_and_type_mismatches() {
    // 1. Cycle rejection
    let mut cycle_nodes = BTreeMap::new();
    cycle_nodes.insert(
        "a".into(),
        MatNode::Math {
            op: MathOp::Add,
            a: "b".into(),
            b: "b".into(),
            factor: None,
        },
    );
    cycle_nodes.insert(
        "b".into(),
        MatNode::Remap {
            input: "a".into(),
            in_min: 0.0,
            in_max: 1.0,
            out_min: 0.0,
            out_max: 1.0,
            clamp: true,
        },
    );
    cycle_nodes.insert(
        "col".into(),
        MatNode::ConstantColor {
            rgb: [0.5, 0.5, 0.5],
        },
    );
    let cyclic = MaterialGraph {
        nodes: cycle_nodes,
        output: OutputPbrPins {
            base_color: "col".into(),
            metallic: "a".into(),
            roughness: "b".into(),
            ao: None,
            height: None,
            normal: None,
            emissive: None,
        },
    };
    assert!(cyclic.validate().is_err(), "cycle must be rejected");

    // 2. Missing reference rejection
    let mut missing = worn_painted_armor_graph();
    missing.output.roughness = "does_not_exist".into();
    assert!(missing.validate().is_err(), "missing ref must be rejected");

    // 3. Static pin type mismatch rejection (feeding Color into scalar metallic pin)
    let mut bad_type = worn_painted_armor_graph();
    bad_type.output.metallic = "paint_color".into();
    assert!(
        bad_type.validate().is_err(),
        "type mismatch must be rejected"
    );

    // 4. Out-of-range resolution rejection
    let mesh = unit_box_mesh();
    assert!(
        evaluate_material_graph(
            &mesh,
            &worn_painted_armor_graph(),
            &MaterialGraphOptions {
                resolution: MAX_BAKE_SIZE + 1,
                ..MaterialGraphOptions::default()
            }
        )
        .is_err()
    );
}

#[test]
fn extended_baker_handles_dirty_non_manifold_soup_and_all_maps() {
    let low_poly = unit_box_mesh();
    let (positions, triangles, vertex_colors, face_materials) = build_dirty_high_poly_soup();

    let mut mats = BTreeMap::new();
    mats.insert(
        0,
        Material {
            base_color: [1.0, 1.0, 1.0, 1.0],
            metallic: 0.05,
            roughness: 0.78,
            double_sided: false,
            emissive_factor: [0.0, 0.0, 0.0],
            ..Default::default()
        },
    );
    mats.insert(
        1,
        Material {
            base_color: [1.0, 1.0, 1.0, 1.0],
            metallic: 0.92,
            roughness: 0.22,
            double_sided: false,
            emissive_factor: [0.0, 0.0, 0.0],
            ..Default::default()
        },
    );
    mats.insert(
        2,
        Material {
            base_color: [1.0, 1.0, 1.0, 1.0],
            metallic: 0.45,
            roughness: 0.40,
            double_sided: false,
            emissive_factor: [0.9, 0.45, 0.1],
            emissive_strength: Some(1.0),
            ..Default::default()
        },
    );

    let opts = ExtendedBakeOptions {
        resolution: 128,
        ssaa_2x2: true,
        ao_samples: 8,
        cage_distance: Some(0.35),
        max_ray_distance: Some(0.8),
        height_scale: Some(0.15),
        thickness_radius: Some(2.5),
        dilation_px: 4,
        bake_normal: true,
        bake_ao: true,
        bake_curvature: true,
        bake_height: true,
        bake_thickness: true,
        bake_bent_normal: true,
        bake_color_id: true,
        transfer_albedo: true,
        transfer_metallic_roughness: true,
        transfer_emissive: true,
        ..ExtendedBakeOptions::default()
    };

    let baked = bake_extended_maps(
        &low_poly,
        HighPolySource::DirtySoup {
            positions: &positions,
            triangles: &triangles,
            vertex_colors: Some(&vertex_colors),
            face_materials: Some(&face_materials),
        },
        Some(&mats),
        &opts,
    )
    .unwrap();

    assert_eq!(baked.resolution, 128);
    assert!(baked.coverage > 0.2, "coverage={}", baked.coverage);
    assert!(baked.hit_rate > 0.8, "hit_rate={}", baked.hit_rate);

    for (name, png) in [
        ("normal", &baked.normal_png),
        ("ao", &baked.ao_png),
        ("curvature", &baked.curvature_png),
        ("height", &baked.height_png),
        ("thickness", &baked.thickness_png),
        ("bent_normal", &baked.bent_normal_png),
        ("color_id", &baked.color_id_png),
        ("albedo", &baked.albedo_png),
        ("mr", &baked.metallic_roughness_png),
        ("emissive", &baked.emissive_png),
    ] {
        let bytes = png.as_ref().unwrap_or_else(|| panic!("missing {name} PNG"));
        assert!(bytes.starts_with(&PNG_SIG), "{name}: invalid PNG header");
    }

    let normal_rgb = baked.normal_rgb.as_ref().unwrap();
    let ao_gray = baked.ao_gray.as_ref().unwrap();
    let curv_gray = baked.curvature_gray.as_ref().unwrap();
    let height_gray = baked.height_gray.as_ref().unwrap();
    let thick_gray = baked.thickness_gray.as_ref().unwrap();
    let bent_rgb = baked.bent_normal_rgb.as_ref().unwrap();
    let cid_rgb = baked.color_id_rgb.as_ref().unwrap();
    let alb_rgb = baked.albedo_rgb.as_ref().unwrap();
    let mr_rgb = baked.metallic_roughness_rgb.as_ref().unwrap();
    let em_rgb = baked.emissive_rgb.as_ref().unwrap();

    // Verify every single map carries meaningful sculpted / transferred signal
    assert!(
        normal_rgb
            .as_chunks::<3>()
            .0
            .iter()
            .any(|px| (i32::from(px[0]) - 128).abs() > 10 || (i32::from(px[1]) - 128).abs() > 10),
        "normal map should capture sculpted surface slopes"
    );
    let (h_min, h_max) = (
        *height_gray.iter().min().unwrap(),
        *height_gray.iter().max().unwrap(),
    );
    assert!(
        h_min < 118 && h_max > 140,
        "height map should capture recesses and bumps: min={h_min} max={h_max}"
    );
    let (t_min, t_max) = (
        *thick_gray.iter().min().unwrap(),
        *thick_gray.iter().max().unwrap(),
    );
    assert!(
        t_min < 200 && baked.mean_thickness < 0.99,
        "thickness/SSS map should detect interior wall depth: min={t_min} max={t_max} mean={:.3}",
        baked.mean_thickness
    );
    assert!(
        *ao_gray.iter().min().unwrap() < 245,
        "AO should detect self-occlusion from protruding fin"
    );
    assert!(
        *curv_gray.iter().max().unwrap() > 132 || *curv_gray.iter().min().unwrap() < 124,
        "curvature map should vary across sculpted dome"
    );
    assert!(
        bent_rgb
            .as_chunks::<3>()
            .0
            .iter()
            .any(|px| (i32::from(px[0]) - 128).abs() > 6 || (i32::from(px[1]) - 128).abs() > 6),
        "bent normal map should tilt away from flat tangent Z"
    );

    let unique_cids: BTreeSet<[u8; 3]> = cid_rgb.as_chunks::<3>().0.iter().copied().collect();
    assert!(
        unique_cids.len() >= 3,
        "color-ID map should distinguish all 3 materials (got {})",
        unique_cids.len()
    );
    assert!(
        rgb_variance(alb_rgb) > 200.0,
        "transferred albedo should reflect multi-colored dirty soup"
    );
    let mr_metallic_vals: BTreeSet<u8> = mr_rgb.as_chunks::<3>().0.iter().map(|p| p[2]).collect();
    assert!(
        mr_metallic_vals.len() >= 3,
        "transferred metallic-roughness should capture all 3 material metallics"
    );
    assert!(
        em_rgb.iter().any(|&v| v > 150),
        "transferred emissive should capture glowing material 2"
    );

    println!(
        "[extended_baker:dirty_soup] res={} ssaa=2x2 coverage={:.3} hit_rate={:.3} mean_ao={:.3} mean_thick={:.3} height=[{}..{}] cids={}",
        baked.resolution,
        baked.coverage,
        baked.hit_rate,
        baked.mean_ao,
        baked.mean_thickness,
        h_min,
        h_max,
        unique_cids.len()
    );

    // Also verify HighPolySource::Mesh accepts a genuinely non-manifold PolyMesh
    // that `mesh_model::validate()` rejects!
    let mut dirty_mesh = unit_box_mesh();
    let v_extra = VertexId(dirty_mesh.next_id);
    dirty_mesh.next_id += 1;
    dirty_mesh.vertices.insert(v_extra, [0.0, 0.0, 1.3]);
    let existing_verts: Vec<VertexId> = dirty_mesh.vertices.keys().copied().take(2).collect();
    let f_extra = FaceId(dirty_mesh.next_id);
    dirty_mesh.next_id += 1;
    dirty_mesh.faces.insert(
        f_extra,
        PolyFace {
            quad_diagonal: None,
            shading: FaceShading::Flat,
            vertices: vec![existing_verts[0], existing_verts[1], v_extra],
            corner_uvs: vec![[0.0, 0.0], [1.0, 0.0], [0.5, 1.0]],
            material: 1,
            hole_starts: Vec::new(),
            hole_names: Vec::new(),
        },
    );
    assert!(
        validate(&dirty_mesh).is_err(),
        "dirty_mesh must fail strict topology validation"
    );
    let baked_dirty_mesh = bake_extended_maps(
        &low_poly,
        HighPolySource::Mesh(&dirty_mesh),
        Some(&mats),
        &ExtendedBakeOptions {
            resolution: 64,
            ao_samples: 4,
            bake_ao: false,
            bake_thickness: false,
            bake_bent_normal: false,
            ..ExtendedBakeOptions::default()
        },
    )
    .unwrap();
    assert!(baked_dirty_mesh.hit_rate > 0.8);
}

#[test]
fn extended_baker_supports_2048px_and_rejects_above_4096() {
    let low_poly = unit_box_mesh();
    let (positions, triangles, _, _) = build_dirty_high_poly_soup();

    // 2048×2048 high-res bake test (fast map subset: normal + height)
    let baked_2k = bake_extended_maps(
        &low_poly,
        HighPolySource::DirtySoup {
            positions: &positions,
            triangles: &triangles,
            vertex_colors: None,
            face_materials: None,
        },
        None,
        &ExtendedBakeOptions {
            resolution: 2048,
            ssaa_2x2: false,
            ao_samples: 4,
            dilation_px: 1,
            bake_normal: true,
            bake_ao: false,
            bake_curvature: false,
            bake_height: true,
            bake_thickness: false,
            bake_bent_normal: false,
            bake_color_id: false,
            transfer_albedo: false,
            transfer_metallic_roughness: false,
            transfer_emissive: false,
            ..ExtendedBakeOptions::default()
        },
    )
    .unwrap();

    assert_eq!(baked_2k.resolution, 2048);
    assert_eq!(baked_2k.normal_rgb.as_ref().unwrap().len(), 2048 * 2048 * 3);
    assert_eq!(baked_2k.height_gray.as_ref().unwrap().len(), 2048 * 2048);
    assert!(baked_2k.normal_png.as_ref().unwrap().starts_with(&PNG_SIG));
    assert!(baked_2k.hit_rate > 0.8);
    println!(
        "[extended_baker:2048px] res={} coverage={:.3} hit_rate={:.3} normal_png={}B",
        baked_2k.resolution,
        baked_2k.coverage,
        baked_2k.hit_rate,
        baked_2k.normal_png.as_ref().unwrap().len()
    );

    // Reject resolution above MAX_BAKE_SIZE (4096)
    assert!(
        bake_extended_maps(
            &low_poly,
            HighPolySource::DirtySoup {
                positions: &positions,
                triangles: &triangles,
                vertex_colors: None,
                face_materials: None,
            },
            None,
            &ExtendedBakeOptions {
                resolution: MAX_BAKE_SIZE + 1,
                ..ExtendedBakeOptions::default()
            },
        )
        .is_err()
    );
}

#[test]
fn bc1_bc4_bc5_encode_decode_psnr_and_compression_ratio() {
    let w = 128u32;
    let h = 128u32;
    let px = (w * h) as usize;

    // 1. Smooth RGB test texture -> BC1
    let mut rgb = vec![0u8; px * 3];
    for y in 0..h {
        for x in 0..w {
            let u = x as f64 / (w - 1) as f64;
            let v = y as f64 / (h - 1) as f64;
            let r =
                (0.5 + 0.45 * (u * std::f64::consts::PI).sin() * (v * 2.0).cos()).clamp(0.0, 1.0);
            let g = (0.2 + 0.7 * u).clamp(0.0, 1.0);
            let b = (0.15 + 0.75 * v).clamp(0.0, 1.0);
            let off = ((y * w + x) as usize) * 3;
            rgb[off] = (r * 255.0).round() as u8;
            rgb[off + 1] = (g * 255.0).round() as u8;
            rgb[off + 2] = (b * 255.0).round() as u8;
        }
    }
    let bc1 = encode_bc1_image(w, h, &rgb).unwrap();
    let bc1_dec = decode_bc1_image(w, h, &bc1).unwrap();
    let bc1_psnr = compute_psnr_u8(&rgb, &bc1_dec).unwrap();
    let bc1_ratio_vs_rgba = (px * 4) as f64 / bc1.len() as f64;
    let bc1_ratio_vs_rgb = rgb.len() as f64 / bc1.len() as f64;
    assert!(bc1_psnr > 35.0, "BC1 PSNR too low: {bc1_psnr:.2} dB");
    assert!((bc1_ratio_vs_rgba - 8.0).abs() < 1e-6);
    assert!((bc1_ratio_vs_rgb - 6.0).abs() < 1e-6);

    // 2. Smooth grayscale AO/height -> BC4
    let mut gray = vec![0u8; px];
    for y in 0..h {
        for x in 0..w {
            let u = x as f64 / (w - 1) as f64;
            let v = y as f64 / (h - 1) as f64;
            let val = (0.5 + 0.45 * ((u + v) * 3.0).sin()).clamp(0.0, 1.0);
            gray[(y * w + x) as usize] = (val * 255.0).round() as u8;
        }
    }
    let bc4 = encode_bc4_image(w, h, &gray).unwrap();
    let bc4_dec = decode_bc4_image(w, h, &bc4).unwrap();
    let bc4_psnr = compute_psnr_u8(&gray, &bc4_dec).unwrap();
    let bc4_ratio_vs_rgba = (px * 4) as f64 / bc4.len() as f64;
    assert!(bc4_psnr > 42.0, "BC4 PSNR too low: {bc4_psnr:.2} dB");
    assert!((bc4_ratio_vs_rgba - 8.0).abs() < 1e-6);

    // 3. Smooth tangent-space normal XY -> BC5
    let mut rg = vec![0u8; px * 2];
    for y in 0..h {
        for x in 0..w {
            let u = (x as f64 / (w - 1) as f64) * 2.0 - 1.0;
            let v = (y as f64 / (h - 1) as f64) * 2.0 - 1.0;
            let nx = (u * 0.4).clamp(-1.0, 1.0);
            let ny = (v * 0.4).clamp(-1.0, 1.0);
            let off = ((y * w + x) as usize) * 2;
            rg[off] = ((nx * 0.5 + 0.5) * 255.0).round() as u8;
            rg[off + 1] = ((ny * 0.5 + 0.5) * 255.0).round() as u8;
        }
    }
    let bc5 = encode_bc5_image(w, h, &rg).unwrap();
    let bc5_dec = decode_bc5_image(w, h, &bc5).unwrap();
    let bc5_psnr = compute_psnr_u8(&rg, &bc5_dec).unwrap();
    let bc5_ratio_vs_rgba = (px * 4) as f64 / bc5.len() as f64;
    assert!(bc5_psnr > 42.0, "BC5 PSNR too low: {bc5_psnr:.2} dB");
    assert!((bc5_ratio_vs_rgba - 4.0).abs() < 1e-6);

    println!(
        "[bcn_synthetic] BC1: PSNR={bc1_psnr:.2}dB ({bc1_ratio_vs_rgba:.1}x vs RGBA, {bc1_ratio_vs_rgb:.1}x vs RGB) | BC4: PSNR={bc4_psnr:.2}dB ({bc4_ratio_vs_rgba:.1}x vs RGBA) | BC5: PSNR={bc5_psnr:.2}dB ({bc5_ratio_vs_rgba:.1}x vs RGBA)"
    );
}

#[test]
fn ktx2_container_headers_mipmaps_and_material_graph_pipeline() {
    let mesh = beveled_pocket_box();
    let maps = evaluate_material_graph(
        &mesh,
        &worn_painted_armor_graph(),
        &MaterialGraphOptions {
            resolution: 128,
            ao_samples: 8,
            dilation_px: 4,
            ..MaterialGraphOptions::default()
        },
    )
    .unwrap();

    let raw_rgba_bytes = (128 * 128 * 4) as f64;
    let raw_rgb_bytes = (128 * 128 * 3) as f64;

    // 1. Albedo -> KTX2 BC1 sRGB (full mip chain down to 1×1)
    let ktx2_albedo = write_ktx2_bc1(128, 128, &maps.albedo_rgb, true, true).unwrap();
    let ktx2_albedo_2 = write_ktx2_bc1(128, 128, &maps.albedo_rgb, true, true).unwrap();
    assert_eq!(
        ktx2_albedo, ktx2_albedo_2,
        "KTX2 encoding must be deterministic"
    );
    assert_eq!(&ktx2_albedo[0..12], &KTX2_IDENTIFIER);
    assert_eq!(&ktx2_albedo[44..48], &0u32.to_le_bytes()); // supercompressionScheme == 0

    let sum_alb = inspect_ktx2(&ktx2_albedo).unwrap();
    assert_eq!(sum_alb.vk_format, VK_FORMAT_BC1_RGB_SRGB_BLOCK);
    assert_eq!(sum_alb.type_size, 1);
    assert_eq!(sum_alb.pixel_width, 128);
    assert_eq!(sum_alb.pixel_height, 128);
    assert_eq!(sum_alb.level_count, mip_level_count(128, 128));
    assert_eq!(sum_alb.level_count, 8);
    assert!(sum_alb.dfd_byte_length > 0);
    assert_eq!(sum_alb.levels.last().unwrap().byte_length, 8); // 1×1 mip = 1 BC1 block = 8B

    let mip0_alb = extract_ktx2_level(&ktx2_albedo, 0).unwrap();
    let dec_alb = decode_bc1_image(128, 128, mip0_alb).unwrap();
    let alb_psnr = compute_psnr_u8(&maps.albedo_rgb, &dec_alb).unwrap();
    let alb_ktx2_ratio_rgba = raw_rgba_bytes / ktx2_albedo.len() as f64;
    let alb_ktx2_ratio_rgb = raw_rgb_bytes / ktx2_albedo.len() as f64;
    assert!(
        alb_psnr > 30.0,
        "MaterialGraph Albedo BC1 PSNR={alb_psnr:.2}dB"
    );
    assert!(
        alb_ktx2_ratio_rgba > 5.5,
        "KTX2 BC1+mips should be >5.5x smaller than raw RGBA8 (got {alb_ktx2_ratio_rgba:.2}x)"
    );

    // 2. AO -> KTX2 BC4 UNORM
    let ktx2_ao = write_ktx2_bc4(128, 128, &maps.ao_gray, true).unwrap();
    let sum_ao = inspect_ktx2(&ktx2_ao).unwrap();
    assert_eq!(sum_ao.vk_format, VK_FORMAT_BC4_UNORM_BLOCK);
    assert_eq!(sum_ao.level_count, 8);
    let mip0_ao = extract_ktx2_level(&ktx2_ao, 0).unwrap();
    let dec_ao = decode_bc4_image(128, 128, mip0_ao).unwrap();
    let ao_psnr = compute_psnr_u8(&maps.ao_gray, &dec_ao).unwrap();
    let ao_ktx2_ratio_rgba = raw_rgba_bytes / ktx2_ao.len() as f64;
    assert!(ao_psnr > 35.0, "MaterialGraph AO BC4 PSNR={ao_psnr:.2}dB");
    assert!(ao_ktx2_ratio_rgba > 5.5);

    // 3. Tangent Normal XY -> KTX2 BC5 UNORM
    let norm_rg = rgb_to_rg(&maps.normal_rgb).unwrap();
    let ktx2_norm = write_ktx2_bc5(128, 128, &norm_rg, true).unwrap();
    let sum_norm = inspect_ktx2(&ktx2_norm).unwrap();
    assert_eq!(sum_norm.vk_format, VK_FORMAT_BC5_UNORM_BLOCK);
    assert_eq!(sum_norm.level_count, 8);
    assert_eq!(sum_norm.levels.last().unwrap().byte_length, 16); // 1×1 mip = 1 BC5 block = 16B
    let mip0_norm = extract_ktx2_level(&ktx2_norm, 0).unwrap();
    let dec_norm = decode_bc5_image(128, 128, mip0_norm).unwrap();
    let norm_psnr = compute_psnr_u8(&norm_rg, &dec_norm).unwrap();
    let norm_ktx2_ratio_rgba = raw_rgba_bytes / ktx2_norm.len() as f64;
    assert!(
        norm_psnr > 35.0,
        "MaterialGraph Normal BC5 PSNR={norm_psnr:.2}dB"
    );
    assert!(
        norm_ktx2_ratio_rgba > 2.8,
        "KTX2 BC5+mips ratio vs RGBA8={norm_ktx2_ratio_rgba:.2}x"
    );

    // 4. Non-power-of-two linear UNORM KTX2 BC1 verification (96×64)
    let npot_rgb = vec![140u8; 96 * 64 * 3];
    let ktx2_npot = write_ktx2_bc1(96, 64, &npot_rgb, true, false).unwrap();
    let sum_npot = inspect_ktx2(&ktx2_npot).unwrap();
    assert_eq!(sum_npot.vk_format, VK_FORMAT_BC1_RGB_UNORM_BLOCK);
    assert_eq!(sum_npot.pixel_width, 96);
    assert_eq!(sum_npot.pixel_height, 64);
    assert_eq!(sum_npot.level_count, mip_level_count(96, 64));

    println!(
        "[ktx2_pipeline:128px] Albedo BC1: {}B ({alb_ktx2_ratio_rgba:.2}x vs RGBA, {alb_ktx2_ratio_rgb:.2}x vs RGB, PSNR={alb_psnr:.2}dB) | AO BC4: {}B ({ao_ktx2_ratio_rgba:.2}x vs RGBA, PSNR={ao_psnr:.2}dB) | Normal BC5: {}B ({norm_ktx2_ratio_rgba:.2}x vs RGBA, PSNR={norm_psnr:.2}dB)",
        ktx2_albedo.len(),
        ktx2_ao.len(),
        ktx2_norm.len()
    );
}
