use mesh_gpu::pbr_renderer::{
    GpuPbrCamera, GpuPbrMaterial, GpuPbrOptions, GpuPbrRenderer, GpuTexture2d,
    encode_rgba_png_uncompressed,
};
use mesh_gpu::{GpuContext, GpuError, PBR_PREVIEW_SHADER_SOURCE};
use mesh_model::{Operation, PolyMesh, Primitive, plan_and_evaluate};

fn build_box(size: [f32; 3]) -> PolyMesh {
    let (_, mesh) = plan_and_evaluate(
        &PolyMesh::default(),
        &Operation::Primitive(Primitive::Box { size }),
    )
    .expect("box primitive");
    mesh
}

fn translate_mesh(mut mesh: PolyMesh, offset: [f32; 3]) -> PolyMesh {
    for p in mesh.vertices.values_mut() {
        p[0] += offset[0];
        p[1] += offset[1];
        p[2] += offset[2];
    }
    mesh
}

fn merge_meshes(a: &PolyMesh, b: &PolyMesh, b_slot: u32) -> PolyMesh {
    let mut out = a.clone();
    let max_v = out.vertices.keys().map(|v| v.0).max().unwrap_or(0);
    let max_f = out.faces.keys().map(|f| f.0).max().unwrap_or(0);
    let mut v_map = std::collections::BTreeMap::new();
    for (i, (&old_v, &pos)) in b.vertices.iter().enumerate() {
        let new_v = mesh_model::VertexId(max_v + 1 + i as u64);
        out.vertices.insert(new_v, pos);
        v_map.insert(old_v, new_v);
    }
    for (i, face) in b.faces.values().enumerate() {
        let mut nf = face.clone();
        nf.vertices = nf.vertices.iter().map(|v| v_map[v]).collect();
        nf.material = b_slot;
        out.faces
            .insert(mesh_model::FaceId(max_f + 1 + i as u64), nf);
    }
    mesh_model::rebuild_edges_with_boundary(&mut out).expect("rebuild merged mesh edges");
    out
}

fn mean_luma(rgba: &[u8]) -> f64 {
    let mut sum = 0.0f64;
    let px = rgba.as_chunks::<4>().0;
    for p in px {
        sum += 0.2126 * f64::from(p[0]) + 0.7152 * f64::from(p[1]) + 0.0722 * f64::from(p[2]);
    }
    sum / px.len().max(1) as f64
}

#[test]
fn pbr_wgsl_shader_source_and_png_encoder_are_well_formed() {
    assert!(PBR_PREVIEW_SHADER_SOURCE.contains("fn vs_shadow"));
    assert!(PBR_PREVIEW_SHADER_SOURCE.contains("fn vs_pbr"));
    assert!(PBR_PREVIEW_SHADER_SOURCE.contains("fn fs_pbr"));
    assert!(PBR_PREVIEW_SHADER_SOURCE.contains("distribution_ggx"));
    assert!(PBR_PREVIEW_SHADER_SOURCE.contains("aces_filmic"));
    assert!(PBR_PREVIEW_SHADER_SOURCE.contains("sample_shadow_pcf"));

    let rgba = vec![
        255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
    ];
    let png = encode_rgba_png_uncompressed(2, 2, &rgba).expect("encode 2x2 PNG");
    assert_eq!(&png[0..8], b"\x89PNG\r\n\x1a\n");
    assert!(png.windows(4).any(|w| w == b"IHDR"));
    assert!(png.windows(4).any(|w| w == b"IDAT"));
    assert!(png.windows(4).any(|w| w == b"IEND"));
}

#[test]
fn gpu_pbr_renderer_shades_deterministically_with_normal_map_and_shadow_contrast() {
    let ctx = match GpuContext::new() {
        Ok(ctx) => ctx,
        Err(GpuError::NoAdapter(msg)) => {
            // Explicit GpuError::NoAdapter is the required contract when no hardware GPU exists
            // (strictly zero silent GPU->CPU fallback).
            assert!(!msg.is_empty());
            return;
        }
        Err(other) => panic!("unexpected GpuContext initialization error: {other}"),
    };

    let renderer = GpuPbrRenderer::new(&ctx).expect("WGSL PBR pipeline compiles cleanly");

    // Scene: wide flat ground plate (slot 0) + floating occluder cube above it (slot 1)
    // so directional key light casts a crisp shadow onto the ground plate.
    let ground = translate_mesh(build_box([4.0, 4.0, 0.2]), [0.0, 0.0, -0.1]);
    let occluder = translate_mesh(build_box([1.0, 1.0, 1.0]), [0.0, 0.0, 1.3]);
    let scene = merge_meshes(&ground, &occluder, 1);

    let camera = GpuPbrCamera {
        eye: [3.2, -3.6, 3.8],
        target: [0.0, 0.0, 0.4],
        up: [0.0, 0.0, 1.0],
        fov_y_deg: 40.0,
    };

    let mut base_opts = GpuPbrOptions {
        width: 192,
        height: 192,
        shadow_map_size: 512,
        camera: Some(camera),
        light_dir: [0.35, -0.35, 1.0],
        light_intensity: 3.4,
        ibl_strength: 0.45,
        shadows_enabled: true,
        ..GpuPbrOptions::default()
    };
    base_opts.materials.insert(
        0,
        GpuPbrMaterial {
            base_color: [0.78, 0.78, 0.78, 1.0],
            metallic: 0.0,
            roughness: 0.75,
            ..GpuPbrMaterial::default()
        },
    );
    base_opts.materials.insert(
        1,
        GpuPbrMaterial {
            base_color: [0.82, 0.32, 0.18, 1.0],
            metallic: 0.35,
            roughness: 0.32,
            ..GpuPbrMaterial::default()
        },
    );

    // 1. Shaded render with shadows enabled + bit-exact determinism check.
    let shaded_a = renderer
        .render(&ctx, &scene, &base_opts)
        .expect("GPU PBR shadowed render");
    let shaded_b = renderer
        .render(&ctx, &scene, &base_opts)
        .expect("GPU PBR shadowed repeat render");
    assert_eq!(shaded_a.width, 192);
    assert_eq!(shaded_a.height, 192);
    assert_eq!(shaded_a.rgba.len(), 192 * 192 * 4);
    assert_eq!(&shaded_a.png_bytes[0..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(
        shaded_a.rgba, shaded_b.rgba,
        "GPU PBR offscreen readback must be deterministic"
    );
    assert!(shaded_a.triangle_count >= 24);

    // Verify shaded output is non-flat (distinct foreground & background pixels).
    let bg_px = [shaded_a.rgba[0], shaded_a.rgba[1], shaded_a.rgba[2]];
    let non_bg = shaded_a
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| {
            p[0].abs_diff(bg_px[0]) > 8
                || p[1].abs_diff(bg_px[1]) > 8
                || p[2].abs_diff(bg_px[2]) > 8
        })
        .count();
    assert!(
        non_bg > 2000,
        "expected substantial shaded mesh coverage, got {non_bg} foreground pixels"
    );

    // 2. Shadow contrast check: disabling shadows must brighten the ground region under the occluder.
    let mut unshadowed_opts = base_opts.clone();
    unshadowed_opts.shadows_enabled = false;
    let unshadowed = renderer
        .render(&ctx, &scene, &unshadowed_opts)
        .expect("GPU PBR unshadowed render");
    let luma_shadowed = mean_luma(&shaded_a.rgba);
    let luma_unshadowed = mean_luma(&unshadowed.rgba);
    assert!(
        luma_unshadowed > luma_shadowed + 1.0,
        "shadowed render ({luma_shadowed:.2}) should be measurably darker than unshadowed ({luma_unshadowed:.2})"
    );

    // 3. Tangent-space normal map check: binding a tilted tangent-space normal map changes shading
    // vs graceful geometric-normal fallback.
    let mut tilted_normal = Vec::with_capacity(16 * 16 * 4);
    for _ in 0..(16 * 16) {
        // Strong +X / +Y tilt in tangent space (still unit-ish after shader normalize).
        tilted_normal.extend_from_slice(&[225, 200, 175, 255]);
    }
    let mut normal_opts = base_opts.clone();
    normal_opts.materials.get_mut(&0).unwrap().normal_map = Some(GpuTexture2d {
        width: 16,
        height: 16,
        rgba: tilted_normal,
    });
    let with_normal_map = renderer
        .render(&ctx, &scene, &normal_opts)
        .expect("GPU PBR render with tangent-space normal map");
    let changed_px = shaded_a
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(with_normal_map.rgba.as_chunks::<4>().0.iter())
        .filter(|(a, b)| {
            a[0].abs_diff(b[0]) > 4 || a[1].abs_diff(b[1]) > 4 || a[2].abs_diff(b[2]) > 4
        })
        .count();
    assert!(
        changed_px > 500,
        "binding a tangent-space normal map should visibly alter surface shading (changed_px={changed_px})"
    );
}
