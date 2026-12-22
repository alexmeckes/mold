use mesh_gpu::GpuContext;
use mesh_gpu::bcn_gpu::GpuBcnEncoder;
use mesh_gpu::high_to_low_gpu::{GpuHighToLowBaker, HighToLowGpuOptions};
use mesh_gpu::material_graph_gpu::{GpuMaterialGraphEvaluator, rasterize_mesh_uv_texels_for_graph};
use mesh_model::game::{
    MaterialGraphOptions, SmartUvOptions, compute_psnr_u8, decode_bc1_image, decode_bc4_image,
    decode_bc5_image, encode_bc1_image, encode_bc4_image, encode_bc5_image,
    mossy_carved_stone_graph, smart_unwrap_and_pack, stitched_leather_graph,
    worn_painted_armor_graph,
};
use mesh_model::{Operation, PolyMesh, Primitive, plan_and_evaluate};
use std::time::Instant;

fn make_sphere(radius: f32, segments: u32, rings: u32) -> PolyMesh {
    let (_, mesh) = plan_and_evaluate(
        &PolyMesh::default(),
        &Operation::Primitive(Primitive::Sphere {
            radius,
            segments,
            rings,
        }),
    )
    .expect("sphere primitive");
    mesh
}

fn make_box(size: [f32; 3]) -> PolyMesh {
    let (_, mesh) = plan_and_evaluate(
        &PolyMesh::default(),
        &Operation::Primitive(Primitive::Box { size }),
    )
    .expect("box primitive");
    mesh
}

fn make_unwrapped_sphere(radius: f32, u_seg: u32, v_seg: u32) -> PolyMesh {
    let mut mesh = make_sphere(radius, u_seg, v_seg);
    let faces: Vec<_> = mesh.faces.keys().copied().collect();
    smart_unwrap_and_pack(
        &mut mesh,
        &faces,
        &SmartUvOptions {
            angle_limit_deg: 45.0,
            margin: 0.02,
            texel_density: None,
            texture_size: 1024,
        },
    )
    .expect("smart unwrap sphere");
    mesh
}

fn make_bumpy_high_poly_sphere(radius: f32, u_seg: u32, v_seg: u32) -> PolyMesh {
    let mut mesh = make_sphere(radius, u_seg, v_seg);
    for pos in mesh.vertices.values_mut() {
        let len = (pos[0] * pos[0] + pos[1] * pos[1] + pos[2] * pos[2])
            .sqrt()
            .max(1e-6);
        let nx = pos[0] / len;
        let ny = pos[1] / len;
        let nz = pos[2] / len;
        let bump = 0.06 * (nx * 12.0).sin() * (ny * 12.0).cos() + 0.04 * (nz * 10.0).sin();
        let scale = (len + bump) / len;
        pos[0] *= scale;
        pos[1] *= scale;
        pos[2] *= scale;
    }
    mesh
}

#[test]
fn gpu_material_graph_evaluator_1k_and_2k_on_hardware_gpu() {
    let Ok(ctx) = GpuContext::new() else {
        eprintln!("skipping gpu_material_graph_evaluator test: no hardware GPU adapter");
        return;
    };
    let info = ctx.adapter_info();
    let mesh = make_unwrapped_sphere(1.0, 20, 12);
    let evaluator = GpuMaterialGraphEvaluator::new(&ctx).expect("compile material_graph.wgsl");

    for (name, graph) in [
        ("worn_painted_armor", worn_painted_armor_graph()),
        ("mossy_carved_stone", mossy_carved_stone_graph()),
        ("stitched_leather", stitched_leather_graph()),
    ] {
        let res = 1024u32;
        let (texels, z_bounds) =
            rasterize_mesh_uv_texels_for_graph(&mesh, res, res).expect("rasterize UVs");
        let opts = MaterialGraphOptions {
            resolution: res,
            ..MaterialGraphOptions::default()
        };

        let t0 = Instant::now();
        let out = evaluator
            .evaluate_texels(&ctx, res, res, &texels, None, &graph, z_bounds, &opts)
            .expect("gpu evaluate material graph 1K");
        let ms_1k = t0.elapsed().as_secs_f64() * 1000.0;

        assert_eq!(out.width, res);
        assert_eq!(out.height, res);
        assert_eq!(out.albedo_rgba.len(), (res * res * 4) as usize);
        assert_eq!(out.mr_rgba.len(), (res * res * 4) as usize);
        assert_eq!(out.normal_rgba.len(), (res * res * 4) as usize);
        assert_eq!(out.ao_gray.len(), (res * res) as usize);
        assert!(out.rasterized_texels > (res * res / 4) as usize);

        // Verify non-trivial procedural variation across albedo channels.
        let mut min_r = 255u8;
        let mut max_r = 0u8;
        for (i, t) in texels.iter().enumerate() {
            if t.valid != 0 {
                let r = out.albedo_rgba[i * 4];
                min_r = min_r.min(r);
                max_r = max_r.max(r);
            }
        }
        assert!(
            max_r.saturating_sub(min_r) >= 10,
            "graph '{name}' produced flat albedo (min_r={min_r}, max_r={max_r})"
        );
        println!(
            "GpuMaterialGraphEvaluator [{name}] 1024x1024 on {} ({:?}): {ms_1k:.2} ms (texels={}, r_range={min_r}..={max_r})",
            info.name, info.backend, out.rasterized_texels
        );
    }

    // Also benchmark 2048x2048 + bit-exact determinism at 512x512.
    let armor = worn_painted_armor_graph();
    let res_2k = 2048u32;
    let (texels_2k, z_bounds_2k) =
        rasterize_mesh_uv_texels_for_graph(&mesh, res_2k, res_2k).expect("rasterize 2K UVs");
    let opts_2k = MaterialGraphOptions {
        resolution: res_2k,
        ..MaterialGraphOptions::default()
    };
    let t2k = Instant::now();
    let out_2k = evaluator
        .evaluate_texels(
            &ctx,
            res_2k,
            res_2k,
            &texels_2k,
            None,
            &armor,
            z_bounds_2k,
            &opts_2k,
        )
        .expect("gpu evaluate material graph 2K");
    let ms_2k = t2k.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(out_2k.albedo_rgba.len(), (res_2k * res_2k * 4) as usize);
    println!(
        "GpuMaterialGraphEvaluator [worn_painted_armor] 2048x2048 on {} ({:?}): {ms_2k:.2} ms",
        info.name, info.backend
    );

    // Determinism check.
    let (texels_det, zb_det) = rasterize_mesh_uv_texels_for_graph(&mesh, 256, 256).unwrap();
    let opts_det = MaterialGraphOptions {
        resolution: 256,
        ..MaterialGraphOptions::default()
    };
    let run_a = evaluator
        .evaluate_texels(&ctx, 256, 256, &texels_det, None, &armor, zb_det, &opts_det)
        .unwrap();
    let run_b = evaluator
        .evaluate_texels(&ctx, 256, 256, &texels_det, None, &armor, zb_det, &opts_det)
        .unwrap();
    assert_eq!(
        run_a, run_b,
        "GPU MaterialGraph output must be bit-exact deterministic"
    );
}

#[test]
fn gpu_high_to_low_baker_512_and_1024_on_hardware_gpu() {
    let Ok(ctx) = GpuContext::new() else {
        eprintln!("skipping gpu_high_to_low_baker test: no hardware GPU adapter");
        return;
    };
    let info = ctx.adapter_info();
    let low_poly = make_unwrapped_sphere(1.0, 12, 8);
    let high_poly = make_bumpy_high_poly_sphere(1.0, 40, 24);
    let baker = GpuHighToLowBaker::new(&ctx).expect("compile high_to_low_bake.wgsl");

    for res in [512u32, 1024u32] {
        let opts = HighToLowGpuOptions {
            resolution: res,
            ao_samples: 16,
            thickness_samples: 8,
            ..HighToLowGpuOptions::default()
        };
        let t0 = Instant::now();
        let out = baker
            .bake(&ctx, &low_poly, &high_poly, &opts)
            .expect("gpu high-to-low bake");
        let ms = t0.elapsed().as_secs_f64() * 1000.0;

        assert_eq!(out.width, res);
        assert_eq!(out.height, res);
        assert_eq!(out.normal_rgba.len(), (res * res * 4) as usize);
        assert_eq!(out.ao_gray.len(), (res * res) as usize);
        assert_eq!(out.height_gray.len(), (res * res) as usize);
        assert_eq!(out.thickness_gray.len(), (res * res) as usize);
        assert!(out.rasterized_texels > (res * res / 4) as usize);

        // Verify bumpy high-poly produced non-flat tangent normals and signed height variation.
        let mut min_h = 255u8;
        let mut max_h = 0u8;
        let mut non_flat_normals = 0usize;
        for i in 0..(res * res) as usize {
            min_h = min_h.min(out.height_gray[i]);
            max_h = max_h.max(out.height_gray[i]);
            let nx = out.normal_rgba[i * 4];
            let ny = out.normal_rgba[i * 4 + 1];
            if (i32::from(nx) - 128).abs() > 8 || (i32::from(ny) - 128).abs() > 8 {
                non_flat_normals += 1;
            }
        }
        assert!(
            max_h.saturating_sub(min_h) >= 20,
            "expected meaningful signed height displacement range, got {min_h}..={max_h}"
        );
        assert!(
            non_flat_normals > 500,
            "expected non-flat baked tangent normals from bumpy high-poly, got {non_flat_normals}"
        );

        println!(
            "GpuHighToLowBaker {res}x{res} (hi={} faces -> lo={} faces) on {} ({:?}): {ms:.2} ms (height={min_h}..={max_h}, non_flat_normals={non_flat_normals})",
            high_poly.faces.len(),
            low_poly.faces.len(),
            info.name,
            info.backend
        );
    }

    // Verify box sanity and determinism.
    let mut box_mesh = make_box([1.0, 1.0, 1.0]);
    let faces: Vec<_> = box_mesh.faces.keys().copied().collect();
    smart_unwrap_and_pack(&mut box_mesh, &faces, &SmartUvOptions::default()).unwrap();
    let det_opts = HighToLowGpuOptions {
        resolution: 128,
        ao_samples: 8,
        thickness_samples: 8,
        ..HighToLowGpuOptions::default()
    };
    let a = baker.bake(&ctx, &box_mesh, &box_mesh, &det_opts).unwrap();
    let b = baker.bake(&ctx, &box_mesh, &box_mesh, &det_opts).unwrap();
    assert_eq!(a, b, "GPU high-to-low bake must be bit-exact deterministic");
}

fn psnr_matches(gpu: f64, cpu: f64, tol_db: f64) -> bool {
    (gpu.is_infinite() && cpu.is_infinite()) || (gpu - cpu).abs() < tol_db
}

#[test]
fn gpu_bcn_encoder_1024x1024_matches_cpu_psnr_for_bc1_bc4_bc5() {
    let Ok(ctx) = GpuContext::new() else {
        eprintln!("skipping gpu_bcn_encoder test: no hardware GPU adapter");
        return;
    };
    let info = ctx.adapter_info();
    let encoder = GpuBcnEncoder::new(&ctx).expect("compile bcn_encode.wgsl");

    let w = 1024u32;
    let h = 1024u32;
    let px_count = (w * h) as usize;
    let mut rgb = Vec::with_capacity(px_count * 3);
    let mut gray = Vec::with_capacity(px_count);
    let mut rg = Vec::with_capacity(px_count * 2);

    for y in 0..h {
        let fy = y as f64 / h as f64;
        for x in 0..w {
            let fx = x as f64 / w as f64;
            let r = (128.0 + 100.0 * (fx * 12.0).sin() * (fy * 8.0).cos())
                .round()
                .clamp(0.0, 255.0) as u8;
            let g = (128.0 + 90.0 * (fx * 7.0 + fy * 5.0).cos())
                .round()
                .clamp(0.0, 255.0) as u8;
            let b = (40.0 + 180.0 * (fx * 0.6 + fy * 0.4))
                .round()
                .clamp(0.0, 255.0) as u8;
            rgb.extend_from_slice(&[r, g, b]);
            gray.push(r);
            rg.extend_from_slice(&[r, g]);
        }
    }

    // 1. BC1 (RGB)
    let t_bc1 = Instant::now();
    let gpu_bc1 = encoder.encode_bc1_rgb(&ctx, w, h, &rgb).expect("gpu bc1");
    let ms_bc1 = t_bc1.elapsed().as_secs_f64() * 1000.0;
    let gpu_bc1_dec = decode_bc1_image(w, h, &gpu_bc1).expect("decode gpu bc1");
    let gpu_bc1_psnr = compute_psnr_u8(&rgb, &gpu_bc1_dec).expect("gpu bc1 psnr");

    let cpu_bc1 = encode_bc1_image(w, h, &rgb).expect("cpu bc1");
    let cpu_bc1_dec = decode_bc1_image(w, h, &cpu_bc1).expect("decode cpu bc1");
    let cpu_bc1_psnr = compute_psnr_u8(&rgb, &cpu_bc1_dec).expect("cpu bc1 psnr");

    assert!(
        psnr_matches(gpu_bc1_psnr, cpu_bc1_psnr, 0.5),
        "GPU BC1 PSNR ({gpu_bc1_psnr:.2} dB) diverged from CPU ({cpu_bc1_psnr:.2} dB)"
    );
    assert!(
        gpu_bc1_psnr > 34.0,
        "GPU BC1 PSNR too low: {gpu_bc1_psnr:.2}"
    );

    // 2. BC4 (R)
    let t_bc4 = Instant::now();
    let gpu_bc4 = encoder.encode_bc4_gray(&ctx, w, h, &gray).expect("gpu bc4");
    let ms_bc4 = t_bc4.elapsed().as_secs_f64() * 1000.0;
    let gpu_bc4_dec = decode_bc4_image(w, h, &gpu_bc4).expect("decode gpu bc4");
    let gpu_bc4_psnr = compute_psnr_u8(&gray, &gpu_bc4_dec).expect("gpu bc4 psnr");

    let cpu_bc4 = encode_bc4_image(w, h, &gray).expect("cpu bc4");
    let cpu_bc4_dec = decode_bc4_image(w, h, &cpu_bc4).expect("decode cpu bc4");
    let cpu_bc4_psnr = compute_psnr_u8(&gray, &cpu_bc4_dec).expect("cpu bc4 psnr");

    assert!(
        psnr_matches(gpu_bc4_psnr, cpu_bc4_psnr, 0.2),
        "GPU BC4 PSNR ({gpu_bc4_psnr:.2} dB) diverged from CPU ({cpu_bc4_psnr:.2} dB)"
    );

    // 3. BC5 (RG)
    let t_bc5 = Instant::now();
    let gpu_bc5 = encoder.encode_bc5_rg(&ctx, w, h, &rg).expect("gpu bc5");
    let ms_bc5 = t_bc5.elapsed().as_secs_f64() * 1000.0;
    let gpu_bc5_dec = decode_bc5_image(w, h, &gpu_bc5).expect("decode gpu bc5");
    let gpu_bc5_psnr = compute_psnr_u8(&rg, &gpu_bc5_dec).expect("gpu bc5 psnr");

    let cpu_bc5 = encode_bc5_image(w, h, &rg).expect("cpu bc5");
    let cpu_bc5_dec = decode_bc5_image(w, h, &cpu_bc5).expect("decode cpu bc5");
    let cpu_bc5_psnr = compute_psnr_u8(&rg, &cpu_bc5_dec).expect("cpu bc5 psnr");

    assert!(
        psnr_matches(gpu_bc5_psnr, cpu_bc5_psnr, 0.2),
        "GPU BC5 PSNR ({gpu_bc5_psnr:.2} dB) diverged from CPU ({cpu_bc5_psnr:.2} dB)"
    );

    println!(
        "GpuBcnEncoder 1024x1024 on {} ({:?}):\n  BC1: {ms_bc1:.2} ms (GPU={gpu_bc1_psnr:.2} dB vs CPU={cpu_bc1_psnr:.2} dB)\n  BC4: {ms_bc4:.2} ms (GPU={gpu_bc4_psnr:.2} dB vs CPU={cpu_bc4_psnr:.2} dB)\n  BC5: {ms_bc5:.2} ms (GPU={gpu_bc5_psnr:.2} dB vs CPU={cpu_bc5_psnr:.2} dB)",
        info.name, info.backend
    );
}
