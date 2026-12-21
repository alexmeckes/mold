#![forbid(unsafe_code)]
//! Verification suite for real WGSL compute kernels in `crates/mesh-gpu`:
//! 1. High-resolution (`64^3` / `128^3`) 3D SDF voxel grid evaluation (`sdf_grid.wgsl`).
//! 2. Stack-based BVH2 ray-traced cosine-hemisphere AO baking (`bvh_ao_bake.wgsl`).
//! 3. 1K/2K/4K procedural PBR texture synthesis (`pbr_synth.wgsl`).

use mesh_gpu::{
    BVH_AO_SHADER_SOURCE, GpuContext, GpuError, PBR_SYNTH_SHADER_SOURCE, SDF_GRID_SHADER_SOURCE,
    ao_compute::{
        AoBakeOptions, GpuAoBaker, GpuAoParams, GpuAoTexel, GpuBvhNode, GpuTri, build_bvh2,
        cpu_bake_ao,
    },
    pbr_compute::{GpuDecal, GpuPbrParams, GpuPbrSynthesizer, GpuPbrTexel},
    sdf_compute::{
        GpuSdfEvaluator, GpuSdfGridParams, GpuSdfOp, SDF_OP_UNION, compile_sdf_nodes,
        cpu_eval_sdf_ops,
    },
};
use mesh_model::{
    FaceId, FaceShading, PolyFace, PolyMesh, VertexId,
    game::{
        sdf_blend::{SdfBoolOp, SdfNode, SdfPrimitiveKind},
        synth::{DecalKind, DecalSpec, MaterialPreset, MaterialSynthOptions, TopCoatKind},
    },
};
use std::collections::BTreeMap;
use std::mem::{align_of, offset_of, size_of};
use std::time::Instant;

fn assert_balanced_wgsl_delimiters(name: &str, src: &str) {
    let mut braces = 0i32;
    let mut parens = 0i32;
    let mut brackets = 0i32;
    for line in src.lines() {
        let code = line.split("//").next().unwrap_or("");
        for ch in code.chars() {
            match ch {
                '{' => braces += 1,
                '}' => {
                    braces -= 1;
                    assert!(braces >= 0, "{name}: unmatched '}}'");
                }
                '(' => parens += 1,
                ')' => {
                    parens -= 1;
                    assert!(parens >= 0, "{name}: unmatched ')'");
                }
                '[' => brackets += 1,
                ']' => {
                    brackets -= 1;
                    assert!(brackets >= 0, "{name}: unmatched ']'");
                }
                _ => {}
            }
        }
    }
    assert_eq!(braces, 0, "{name}: unbalanced braces");
    assert_eq!(parens, 0, "{name}: unbalanced parens");
    assert_eq!(brackets, 0, "{name}: unbalanced brackets");
}

#[test]
fn headless_wgsl_shader_structure_and_std430_layouts_are_exact() {
    // 1. Validate WGSL source presence, delimiters, entry points, and binding declarations.
    assert_balanced_wgsl_delimiters("sdf_grid.wgsl", SDF_GRID_SHADER_SOURCE);
    assert!(SDF_GRID_SHADER_SOURCE.contains("@compute @workgroup_size(4, 4, 4)"));
    assert!(SDF_GRID_SHADER_SOURCE.contains("fn eval_sdf_grid("));
    for b in 0..3 {
        assert!(
            SDF_GRID_SHADER_SOURCE.contains(&format!("@group(0) @binding({b})")),
            "sdf_grid.wgsl missing @binding({b})"
        );
    }

    assert_balanced_wgsl_delimiters("bvh_ao_bake.wgsl", BVH_AO_SHADER_SOURCE);
    assert!(BVH_AO_SHADER_SOURCE.contains("@compute @workgroup_size(64, 1, 1)"));
    assert!(BVH_AO_SHADER_SOURCE.contains("fn bake_bvh_ao("));
    for b in 0..5 {
        assert!(
            BVH_AO_SHADER_SOURCE.contains(&format!("@group(0) @binding({b})")),
            "bvh_ao_bake.wgsl missing @binding({b})"
        );
    }

    assert_balanced_wgsl_delimiters("pbr_synth.wgsl", PBR_SYNTH_SHADER_SOURCE);
    assert!(PBR_SYNTH_SHADER_SOURCE.contains("@compute @workgroup_size(8, 8, 1)"));
    assert!(PBR_SYNTH_SHADER_SOURCE.contains("fn synth_pbr_texels("));
    for b in 0..8 {
        assert!(
            PBR_SYNTH_SHADER_SOURCE.contains(&format!("@group(0) @binding({b})")),
            "pbr_synth.wgsl missing @binding({b})"
        );
    }

    // 2. Verify exact std430 / std140 byte sizes and field offsets for every Pod GPU struct.
    assert_eq!(size_of::<GpuSdfGridParams>(), 48);
    assert_eq!(offset_of!(GpuSdfGridParams, origin_step), 0);
    assert_eq!(offset_of!(GpuSdfGridParams, dims_count), 16);
    assert_eq!(offset_of!(GpuSdfGridParams, band_info), 32);

    assert_eq!(size_of::<GpuSdfOp>(), 128);
    assert_eq!(offset_of!(GpuSdfOp, header), 0);
    assert_eq!(offset_of!(GpuSdfOp, p0), 16);
    assert_eq!(offset_of!(GpuSdfOp, p1), 32);
    assert_eq!(offset_of!(GpuSdfOp, p2), 48);
    assert_eq!(offset_of!(GpuSdfOp, rot0), 64);
    assert_eq!(offset_of!(GpuSdfOp, rot1), 80);
    assert_eq!(offset_of!(GpuSdfOp, rot2), 96);
    assert_eq!(offset_of!(GpuSdfOp, extra), 112);

    assert_eq!(size_of::<GpuAoParams>(), 32);
    assert_eq!(offset_of!(GpuAoParams, counts), 0);
    assert_eq!(offset_of!(GpuAoParams, ray_cfg), 16);

    assert_eq!(size_of::<GpuBvhNode>(), 32);
    assert_eq!(offset_of!(GpuBvhNode, bounds_min), 0);
    assert_eq!(offset_of!(GpuBvhNode, left_or_first), 12);
    assert_eq!(offset_of!(GpuBvhNode, bounds_max), 16);
    assert_eq!(offset_of!(GpuBvhNode, count_or_right), 28);

    assert_eq!(size_of::<GpuTri>(), 48);
    assert_eq!(offset_of!(GpuTri, v0), 0);
    assert_eq!(offset_of!(GpuTri, e1), 16);
    assert_eq!(offset_of!(GpuTri, e2), 32);

    assert_eq!(size_of::<GpuAoTexel>(), 32);
    assert_eq!(offset_of!(GpuAoTexel, position), 0);
    assert_eq!(offset_of!(GpuAoTexel, valid), 12);
    assert_eq!(offset_of!(GpuAoTexel, normal), 16);
    assert_eq!(offset_of!(GpuAoTexel, seed), 28);

    assert_eq!(size_of::<GpuPbrParams>(), 96);
    assert_eq!(offset_of!(GpuPbrParams, dims), 0);
    assert_eq!(offset_of!(GpuPbrParams, modes), 16);
    assert_eq!(offset_of!(GpuPbrParams, material_a), 32);
    assert_eq!(offset_of!(GpuPbrParams, material_b), 48);
    assert_eq!(offset_of!(GpuPbrParams, base_color_override), 64);
    assert_eq!(offset_of!(GpuPbrParams, secondary_color_override), 80);

    assert_eq!(size_of::<GpuPbrTexel>(), 48);
    assert_eq!(offset_of!(GpuPbrTexel, world_pos), 0);
    assert_eq!(offset_of!(GpuPbrTexel, valid), 12);
    assert_eq!(offset_of!(GpuPbrTexel, normal), 16);
    assert_eq!(offset_of!(GpuPbrTexel, curvature), 28);
    assert_eq!(offset_of!(GpuPbrTexel, tangent), 32);
    assert_eq!(offset_of!(GpuPbrTexel, handedness), 44);

    assert_eq!(size_of::<GpuDecal>(), 80);
    assert_eq!(offset_of!(GpuDecal, pos_radius), 0);
    assert_eq!(offset_of!(GpuDecal, normal_depth), 16);
    assert_eq!(offset_of!(GpuDecal, tangent_opacity), 32);
    assert_eq!(offset_of!(GpuDecal, color_kind), 48);
    assert_eq!(offset_of!(GpuDecal, mr_rot), 64);

    // Every struct must be 4-byte aligned on host and a multiple of 16 bytes for WGSL buffers.
    for sz in [
        size_of::<GpuSdfGridParams>(),
        size_of::<GpuSdfOp>(),
        size_of::<GpuAoParams>(),
        size_of::<GpuBvhNode>(),
        size_of::<GpuTri>(),
        size_of::<GpuAoTexel>(),
        size_of::<GpuPbrParams>(),
        size_of::<GpuPbrTexel>(),
        size_of::<GpuDecal>(),
    ] {
        assert_eq!(
            sz % 16,
            0,
            "GPU struct size {sz} must be a multiple of 16 bytes"
        );
    }
    assert_eq!(align_of::<GpuSdfOp>(), 4);
}

fn try_gpu_context() -> Option<GpuContext> {
    match GpuContext::new() {
        Ok(ctx) => {
            eprintln!(
                "Real hardware GPU adapter: {} ({:?})",
                ctx.adapter_info().name,
                ctx.adapter_info().backend
            );
            Some(ctx)
        }
        Err(GpuError::NoAdapter(msg)) => {
            eprintln!("Skipping hardware GPU test (no adapter available): {msg}");
            None
        }
        Err(other) => panic!("unexpected GPU initialization error: {other}"),
    }
}

fn sample_sdf_scene() -> (Vec<SdfNode>, Vec<GpuSdfOp>) {
    let nodes = vec![
        SdfNode {
            kind: SdfPrimitiveKind::Ellipsoid {
                center: [0.0, 0.0, 0.55],
                radii: [0.24, 0.18, 0.30],
                rotation_deg: [8.0, -5.0, 12.0],
            },
            op: SdfBoolOp::SmoothUnion,
            blend_radius: 0.05,
            mirror_x: false,
            label: Some("torso".into()),
        },
        SdfNode {
            kind: SdfPrimitiveKind::Capsule {
                start: [0.16, 0.0, 0.68],
                end: [0.42, 0.04, 0.42],
                radius_start: 0.09,
                radius_end: 0.055,
            },
            op: SdfBoolOp::SmoothUnion,
            blend_radius: 0.045,
            mirror_x: true,
            label: Some("arm".into()),
        },
        SdfNode {
            kind: SdfPrimitiveKind::Sphere {
                center: [0.0, 0.0, 0.96],
                radius: 0.15,
            },
            op: SdfBoolOp::SmoothUnion,
            blend_radius: 0.04,
            mirror_x: false,
            label: Some("head".into()),
        },
        SdfNode {
            kind: SdfPrimitiveKind::RoundedBox {
                center: [0.0, 0.16, 0.56],
                half_extents: [0.10, 0.08, 0.10],
                radius: 0.02,
                rotation_deg: [0.0, 15.0, 0.0],
            },
            op: SdfBoolOp::SmoothSubtract,
            blend_radius: 0.025,
            mirror_x: false,
            label: Some("chest_socket".into()),
        },
        SdfNode {
            kind: SdfPrimitiveKind::Torus {
                center: [0.0, 0.0, 0.30],
                major_radius: 0.22,
                minor_radius: 0.04,
                axis: [0.0, 0.0, 1.0],
            },
            op: SdfBoolOp::SmoothUnion,
            blend_radius: 0.03,
            mirror_x: false,
            label: Some("belt".into()),
        },
    ];
    let mut ops = compile_sdf_nodes(&nodes).expect("compile_sdf_nodes");
    // Also exercise the Cylinder primitive directly.
    ops.push(GpuSdfOp::cylinder(
        [0.0, 0.0, 0.12],
        [0.0, 0.0, 1.0],
        0.10,
        0.12,
        SDF_OP_UNION,
        0.02,
        false,
    ));
    (nodes, ops)
}

#[test]
fn gpu_sdf_grid_64_and_128_matches_cpu_oracle() {
    let Some(ctx) = try_gpu_context() else {
        return;
    };
    let eval = GpuSdfEvaluator::new(&ctx).expect("compile sdf_grid.wgsl");
    let (nodes, ops) = sample_sdf_scene();
    let origin = [-0.65f32, -0.50, -0.10];

    // 1. 64^3 grid: full differential parity against CPU oracle over all 262,144 voxels.
    let step_64 = 1.30 / 63.0;
    let t0 = Instant::now();
    let gpu_64 = eval
        .evaluate_grid(&ctx, &ops, origin, step_64, [64, 64, 64])
        .expect("GPU 64^3 SDF");
    let gpu_64_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let cpu_64 = cpu_eval_sdf_ops(&ops, origin, step_64, [64, 64, 64]);
    assert_eq!(gpu_64.values.len(), 64 * 64 * 64);

    let mut max_diff_64 = 0.0f32;
    for (g, c) in gpu_64.values.iter().zip(cpu_64.iter()) {
        assert!(g.is_finite(), "non-finite GPU SDF value");
        max_diff_64 = max_diff_64.max((g - c).abs());
    }
    eprintln!(
        "GPU SDF 64^3 (262,144 voxels, 6 ops): {gpu_64_ms:.2} ms | max_abs_diff vs CPU = {max_diff_64:.2e}"
    );
    assert!(
        max_diff_64 < 1e-5,
        "GPU 64^3 SDF diverged from CPU oracle: max_abs_diff={max_diff_64}"
    );

    // 2. 128^3 grid (2,097,152 voxels) directly from SdfNode list.
    let step_128 = 1.30 / 127.0;
    let t1 = Instant::now();
    let gpu_128 = eval
        .evaluate_nodes(&ctx, &nodes, origin, step_128, [128, 128, 128])
        .expect("GPU 128^3 SDF");
    let gpu_128_ms = t1.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(gpu_128.values.len(), 128 * 128 * 128);

    // Compare 128^3 against CPU oracle on a deterministic strided 32^3 subsample (32,768 voxels)
    // to keep test runtime fast while checking every spatial region.
    let node_ops = compile_sdf_nodes(&nodes).unwrap();
    let cpu_128_strided = cpu_eval_sdf_ops(&node_ops, origin, step_128 * 4.0, [32, 32, 32]);
    let mut max_diff_128 = 0.0f32;
    let mut neg_count = 0usize;
    let mut pos_count = 0usize;
    for z in 0..32u32 {
        for y in 0..32u32 {
            for x in 0..32u32 {
                let g = gpu_128.get(x * 4, y * 4, z * 4);
                let c = cpu_128_strided[(x + 32 * (y + 32 * z)) as usize];
                max_diff_128 = max_diff_128.max((g - c).abs());
                if g < 0.0 {
                    neg_count += 1;
                } else {
                    pos_count += 1;
                }
            }
        }
    }
    eprintln!(
        "GPU SDF 128^3 (2,097,152 voxels, 5 SdfNodes): {gpu_128_ms:.2} ms | max_abs_diff = {max_diff_128:.2e} | inside={neg_count} outside={pos_count}"
    );
    assert!(
        neg_count > 100 && pos_count > 100,
        "expected non-trivial isosurface"
    );
    assert!(
        max_diff_128 < 1e-5,
        "GPU 128^3 SDF diverged from CPU oracle: max_abs_diff={max_diff_128}"
    );
}

/// Builds a concave 3-wall L-corner + recessed alcove box mesh (`PolyMesh`) for AO testing:
/// - Floor plane at `z = 0`, `x, y in [0, 2]`
/// - Back wall at `y = 0`, `x in [0, 2], z in [0, 2]`
/// - Left wall at `x = 0`, `y in [0, 2], z in [0, 2]`
/// - Overhanging shelf at `z = 1.0`, `x, y in [0, 1]` creating a deep occluded pocket at `(0.15, 0.15, 0.0)`
/// - Exposed top surface of shelf at `z = 1.0`, `(0.5, 0.5, 1.0)` facing `+Z` (unobstructed sky)
fn build_concave_cavity_mesh() -> PolyMesh {
    let mut mesh = PolyMesh::default();
    let mut next_v = 1u64;
    let mut next_f = 1u64;
    let mut add_quad = |pts: [[f32; 3]; 4]| {
        let mut vids = Vec::with_capacity(4);
        for p in pts {
            let vid = VertexId(next_v);
            next_v += 1;
            mesh.vertices.insert(vid, p);
            vids.push(vid);
        }
        let fid = FaceId(next_f);
        next_f += 1;
        mesh.faces.insert(
            fid,
            PolyFace {
                vertices: vids,
                material: 0,
                corner_uvs: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                shading: FaceShading::Flat,
                quad_diagonal: None,
                hole_starts: Vec::new(),
                hole_names: Vec::new(),
            },
        );
    };

    // Floor z = 0
    add_quad([
        [0.0, 0.0, 0.0],
        [2.0, 0.0, 0.0],
        [2.0, 2.0, 0.0],
        [0.0, 2.0, 0.0],
    ]);
    // Back wall y = 0
    add_quad([
        [0.0, 0.0, 0.0],
        [0.0, 0.0, 2.0],
        [2.0, 0.0, 2.0],
        [2.0, 0.0, 0.0],
    ]);
    // Left wall x = 0
    add_quad([
        [0.0, 0.0, 0.0],
        [0.0, 2.0, 0.0],
        [0.0, 2.0, 2.0],
        [0.0, 0.0, 2.0],
    ]);
    // Overhanging shelf z = 0.8 over [0, 1] x [0, 1]
    add_quad([
        [0.0, 0.0, 0.8],
        [1.0, 0.0, 0.8],
        [1.0, 1.0, 0.8],
        [0.0, 1.0, 0.8],
    ]);
    // Right-side lip of the cavity at x = 1.0, y in [0, 1], z in [0, 0.8]
    add_quad([
        [1.0, 0.0, 0.0],
        [1.0, 0.0, 0.8],
        [1.0, 1.0, 0.8],
        [1.0, 1.0, 0.0],
    ]);

    mesh.next_id = next_v.max(next_f);
    mesh
}

#[test]
fn gpu_bvh2_ao_baker_occludes_concave_cavity_and_matches_cpu_oracle() {
    let Some(ctx) = try_gpu_context() else {
        return;
    };
    let baker = GpuAoBaker::new(&ctx).expect("compile bvh_ao_bake.wgsl");
    let mesh = build_concave_cavity_mesh();
    let (nodes, tris) = build_bvh2(&mesh).expect("build_bvh2");
    assert!(!nodes.is_empty() && tris.len() == 10);

    let mut texels = Vec::new();
    // 0..16: Deep inside concave 3-wall + overhang pocket (facing +Z on floor z=0)
    for ix in 0..4 {
        for iy in 0..4 {
            texels.push(GpuAoTexel {
                position: [0.12 + ix as f32 * 0.08, 0.12 + iy as f32 * 0.08, 0.0],
                valid: 1,
                normal: [0.0, 0.0, 1.0],
                seed: (ix * 4 + iy + 1) as u32,
            });
        }
    }
    // 16..32: Exposed open top face above everything at z = 2.05 (facing +Z, unobstructed sky)
    for ix in 0..4 {
        for iy in 0..4 {
            texels.push(GpuAoTexel {
                position: [0.5 + ix as f32 * 0.3, 0.5 + iy as f32 * 0.3, 2.05],
                valid: 1,
                normal: [0.0, 0.0, 1.0],
                seed: (100 + ix * 4 + iy) as u32,
            });
        }
    }
    // 32: Invalid texel must return 1.0
    texels.push(GpuAoTexel {
        position: [0.1, 0.1, 0.0],
        valid: 0,
        normal: [0.0, 0.0, 1.0],
        seed: 999,
    });

    let opts = AoBakeOptions {
        ao_samples: 64,
        max_distance: 2.5,
        bias: 1.0e-3,
        seed: 1337,
    };

    let t0 = Instant::now();
    let gpu_ao = baker
        .bake_ao(&ctx, &mesh, &texels, &opts)
        .expect("GPU BVH2 AO bake");
    let gpu_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let cpu_ao = cpu_bake_ao(&nodes, &tris, &texels, &opts);

    let corner_mean: f32 = gpu_ao[0..16].iter().sum::<f32>() / 16.0;
    let exposed_mean: f32 = gpu_ao[16..32].iter().sum::<f32>() / 16.0;
    let mut max_diff = 0.0f32;
    for (g, c) in gpu_ao.iter().zip(cpu_ao.iter()) {
        max_diff = max_diff.max((g - c).abs());
    }
    eprintln!(
        "GPU BVH2 AO (33 texels x 64 rays): {gpu_ms:.2} ms | cavity_ao={corner_mean:.3} | exposed_ao={exposed_mean:.3} | max_diff_vs_cpu={max_diff:.4}"
    );
    assert!(
        corner_mean < 0.55,
        "expected concave inner corner AO < 0.55, got {corner_mean}"
    );
    assert!(
        exposed_mean > 0.90,
        "expected exposed top face AO > 0.90, got {exposed_mean}"
    );
    assert_eq!(gpu_ao[32], 1.0, "invalid texel must output 1.0");
    assert!(
        max_diff < 0.03,
        "GPU BVH2 AO diverged from CPU BVH2 oracle: max_diff={max_diff}"
    );
}

fn synthetic_pbr_texels(width: u32, height: u32) -> (Vec<GpuPbrTexel>, Vec<f32>) {
    let n = (width as usize) * (height as usize);
    let mut texels = Vec::with_capacity(n);
    let mut ao = Vec::with_capacity(n);
    let inv_w = 1.0 / width as f32;
    let inv_h = 1.0 / height as f32;
    for y in 0..height {
        let v = (y as f32 + 0.5) * inv_h;
        for x in 0..width {
            let u = (x as f32 + 0.5) * inv_w;
            // Curved hill patch in world space so top_coat, decals, and bump all exercise non-trivial normals
            let wx = (u - 0.5) * 2.0;
            let wy = (v - 0.5) * 2.0;
            let wz = 0.4 * (1.0 - (wx * wx + wy * wy) * 0.25);
            let nx = 0.2 * wx;
            let ny = 0.2 * wy;
            let nz = 1.0f32;
            let nl = (nx * nx + ny * ny + nz * nz).sqrt();
            texels.push(GpuPbrTexel {
                world_pos: [wx, wy, wz],
                valid: 1,
                normal: [nx / nl, ny / nl, nz / nl],
                curvature: (wx * wx + wy * wy - 0.5) * 0.2,
                tangent: [1.0, 0.0, 0.0],
                handedness: 1.0,
            });
            ao.push((0.55 + 0.45 * (1.0 - (wx * wx + wy * wy).min(1.0))).clamp(0.0, 1.0));
        }
    }
    (texels, ao)
}

#[test]
fn gpu_pbr_synth_1k_and_2k_is_bit_exact_deterministic() {
    let Some(ctx) = try_gpu_context() else {
        return;
    };
    let synth = GpuPbrSynthesizer::new(&ctx).expect("compile pbr_synth.wgsl");

    let opts = MaterialSynthOptions {
        preset: MaterialPreset::WeatheredStone,
        resolution: 1024,
        scale: 3.5,
        seed: 42,
        wear_amount: 0.45,
        grime_amount: 0.40,
        bump_strength: 0.55,
        top_coat: Some(TopCoatKind::Snow),
        top_coat_amount: 0.75,
        top_coat_threshold: 0.55,
        decals: vec![
            DecalSpec {
                kind: DecalKind::CarvedRune,
                position: [0.0, 0.0, 0.4],
                normal: [0.0, 0.0, 1.0],
                radius: 0.35,
                depth: 0.6,
                opacity: 1.0,
                color: Some([0.22, 0.85, 0.96]),
                ..DecalSpec::default()
            },
            DecalSpec {
                kind: DecalKind::CrackImpact,
                position: [0.45, -0.30, 0.35],
                normal: [0.0, 0.0, 1.0],
                radius: 0.30,
                depth: 0.6,
                opacity: 0.9,
                ..DecalSpec::default()
            },
        ],
        ..MaterialSynthOptions::default()
    };

    // 1. 1024x1024 deterministic 2-run bit-exact check
    let (tex_1k, ao_1k) = synthetic_pbr_texels(1024, 1024);
    let t0 = Instant::now();
    let run_a = synth
        .synthesize(&ctx, 1024, 1024, &tex_1k, Some(&ao_1k), &opts)
        .expect("GPU PBR 1024x1024 run A");
    let ms_1k_a = t0.elapsed().as_secs_f64() * 1000.0;

    let t1 = Instant::now();
    let run_b = synth
        .synthesize(&ctx, 1024, 1024, &tex_1k, Some(&ao_1k), &opts)
        .expect("GPU PBR 1024x1024 run B");
    let ms_1k_b = t1.elapsed().as_secs_f64() * 1000.0;

    assert_eq!(
        run_a, run_b,
        "GPU PBR 1024x1024 must be bit-exact across consecutive runs"
    );
    assert_eq!(run_a.albedo_rgba.len(), 1024 * 1024 * 4);
    assert_eq!(run_a.mr_rgba.len(), 1024 * 1024 * 4);
    assert_eq!(run_a.normal_rgba.len(), 1024 * 1024 * 4);
    assert_eq!(run_a.ao_gray.len(), 1024 * 1024);

    // Ensure maps are non-constant (real procedural shading + bump normals + decals)
    let distinct_r: BTreeMap<u8, ()> = run_a
        .albedo_rgba
        .iter()
        .step_by(4)
        .map(|&r| (r, ()))
        .collect();
    let distinct_nx: BTreeMap<u8, ()> = run_a
        .normal_rgba
        .iter()
        .step_by(4)
        .map(|&x| (x, ()))
        .collect();
    assert!(
        distinct_r.len() > 32,
        "expected varied albedo values, got {}",
        distinct_r.len()
    );
    assert!(
        distinct_nx.len() > 8,
        "expected perturbed bump normals, got {}",
        distinct_nx.len()
    );

    // 2. 2048x2048 (4.19M texels) deterministic check
    let (tex_2k, ao_2k) = synthetic_pbr_texels(2048, 2048);
    let t2 = Instant::now();
    let run_2k_a = synth
        .synthesize(&ctx, 2048, 2048, &tex_2k, Some(&ao_2k), &opts)
        .expect("GPU PBR 2048x2048 run A");
    let ms_2k_a = t2.elapsed().as_secs_f64() * 1000.0;

    let t3 = Instant::now();
    let run_2k_b = synth
        .synthesize(&ctx, 2048, 2048, &tex_2k, Some(&ao_2k), &opts)
        .expect("GPU PBR 2048x2048 run B");
    let ms_2k_b = t3.elapsed().as_secs_f64() * 1000.0;

    assert_eq!(
        run_2k_a, run_2k_b,
        "GPU PBR 2048x2048 must be bit-exact across consecutive runs"
    );
    eprintln!(
        "GPU PBR Synth: 1024x1024 = {ms_1k_a:.2} ms / {ms_1k_b:.2} ms (bit-exact) | 2048x2048 = {ms_2k_a:.2} ms / {ms_2k_b:.2} ms (bit-exact)"
    );
}

#[test]
fn gpu_pbr_all_presets_top_coats_decals_and_mesh_uv_pipeline() {
    let Some(ctx) = try_gpu_context() else {
        return;
    };
    let baker = GpuAoBaker::new(&ctx).expect("compile bvh_ao_bake.wgsl");
    let synth = GpuPbrSynthesizer::new(&ctx).expect("compile pbr_synth.wgsl");

    let mesh = build_concave_cavity_mesh();
    let texels = mesh_gpu::pbr_compute::rasterize_mesh_uv_texels(&mesh, 128, 128)
        .expect("rasterize UV texels");
    let covered = texels.iter().filter(|t| t.valid != 0).count();
    assert!(
        covered > 128 * 128 / 2,
        "expected >50% UV coverage, got {covered}"
    );

    let ao_texels: Vec<GpuAoTexel> = texels
        .iter()
        .enumerate()
        .map(|(i, t)| GpuAoTexel {
            position: t.world_pos,
            valid: t.valid,
            normal: t.normal,
            seed: i as u32 + 1,
        })
        .collect();
    let ao_vals = baker
        .bake_ao(&ctx, &mesh, &ao_texels, &AoBakeOptions::default())
        .expect("GPU AO bake on UV texels");

    let all_decals = vec![
        DecalSpec {
            kind: DecalKind::BoltRing,
            position: [0.4, 0.4, 0.0],
            ..DecalSpec::default()
        },
        DecalSpec {
            kind: DecalKind::VentGrille,
            position: [1.0, 0.4, 0.0],
            ..DecalSpec::default()
        },
        DecalSpec {
            kind: DecalKind::WarningStripe,
            position: [1.5, 0.4, 0.0],
            ..DecalSpec::default()
        },
        DecalSpec {
            kind: DecalKind::CrackImpact,
            position: [0.4, 1.2, 0.0],
            ..DecalSpec::default()
        },
        DecalSpec {
            kind: DecalKind::ScorchMark,
            position: [1.0, 1.2, 0.0],
            ..DecalSpec::default()
        },
        DecalSpec {
            kind: DecalKind::CarvedRune,
            position: [1.5, 1.2, 0.0],
            ..DecalSpec::default()
        },
        DecalSpec {
            kind: DecalKind::PanelSeam,
            position: [1.0, 1.6, 0.0],
            ..DecalSpec::default()
        },
    ];

    let presets = [
        (MaterialPreset::PaintedMetal, Some(TopCoatKind::RustStreaks)),
        (MaterialPreset::BrushedMetal, Some(TopCoatKind::Dust)),
        (MaterialPreset::WeatheredStone, Some(TopCoatKind::Moss)),
        (MaterialPreset::WoodGrain, Some(TopCoatKind::Snow)),
        (MaterialPreset::Concrete, None),
        (MaterialPreset::ScifiPanel, None),
    ];

    let mut outputs = Vec::new();
    for (preset, top_coat) in presets {
        let opts = MaterialSynthOptions {
            preset,
            resolution: 128,
            top_coat,
            decals: all_decals.clone(),
            ..MaterialSynthOptions::default()
        };
        let out = synth
            .synthesize(&ctx, 128, 128, &texels, Some(&ao_vals), &opts)
            .expect("GPU PBR preset synthesize");
        assert_eq!(out.albedo_rgba.len(), 128 * 128 * 4);
        outputs.push(out.albedo_rgba);
    }
    // Every preset must produce a distinct albedo image.
    for i in 0..outputs.len() {
        for j in (i + 1)..outputs.len() {
            assert_ne!(
                outputs[i], outputs[j],
                "presets {i} and {j} produced identical output"
            );
        }
    }
}
