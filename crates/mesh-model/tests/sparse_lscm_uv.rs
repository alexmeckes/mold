use mesh_model::game::uv::lscm::{
    LscmUnwrapOptions, inspect_uv_channel_report, mark_auto_seams, mark_seam_edges,
    unwrap_lscm_and_pack_all,
};
use mesh_model::game::uv::{SmartUvOptions, smart_unwrap_and_pack};
use mesh_model::{
    EdgeId, FaceId, FaceShading, Operation, PolyEdge, PolyFace, PolyMesh, Primitive, QuadDiagonal,
    VertexId, evaluate_reference, plan,
};
use std::collections::BTreeMap;
use std::f32::consts::TAU;

/// Builds a valid, oriented `PolyMesh` from indexed positions and polygon face vertex indices.
fn build_poly_mesh(positions: &[[f32; 3]], faces: &[Vec<usize>]) -> PolyMesh {
    let mut mesh = PolyMesh::default();
    let mut next_id = 1u64;
    let mut vids = Vec::with_capacity(positions.len());
    for &p in positions {
        let vid = VertexId(next_id);
        next_id += 1;
        mesh.vertices.insert(vid, p);
        vids.push(vid);
    }

    let mut edge_map: BTreeMap<[VertexId; 2], EdgeId> = BTreeMap::new();
    for poly in faces {
        let fid = FaceId(next_id);
        next_id += 1;
        let fverts: Vec<VertexId> = poly.iter().map(|&i| vids[i]).collect();
        for k in 0..fverts.len() {
            let a = fverts[k];
            let b = fverts[(k + 1) % fverts.len()];
            let ek = if a < b { [a, b] } else { [b, a] };
            edge_map.entry(ek).or_insert_with(|| {
                let eid = EdgeId(next_id);
                next_id += 1;
                mesh.edges.insert(
                    eid,
                    PolyEdge {
                        vertices: ek,
                        crease: 0.0,
                        seam: false,
                    },
                );
                eid
            });
        }
        mesh.faces.insert(
            fid,
            PolyFace {
                vertices: fverts,
                corner_uvs: vec![[0.0, 0.0]; poly.len()],
                material: 0,
                shading: FaceShading::Smooth,
                hole_starts: Vec::new(),
                hole_names: Vec::new(),
                quad_diagonal: (poly.len() == 4).then_some(QuadDiagonal::ZeroTwo),
            },
        );
    }
    mesh.next_id = next_id;
    mesh
}

/// Builds an organic bumpy curved surface sheet with `(nx + 1) * (ny + 1)` vertices.
fn build_curved_organic_sheet(nx: usize, ny: usize) -> PolyMesh {
    let mut positions = Vec::with_capacity((nx + 1) * (ny + 1));
    for iy in 0..=ny {
        let v = iy as f32 / ny as f32;
        for ix in 0..=nx {
            let u = ix as f32 / nx as f32;
            let x = (u - 0.5) * 4.0;
            let y = (v - 0.5) * 4.0;
            let r = (x * x + y * y).sqrt();
            // Smooth dome + organic ripples (non-developable double curvature)
            let z = 0.85 * (-0.22 * r * r).exp() + 0.14 * (x * 1.9).sin() * (y * 1.7).cos();
            positions.push([x, y, z]);
        }
    }
    let mut faces = Vec::with_capacity(nx * ny);
    let stride = nx + 1;
    for iy in 0..ny {
        for ix in 0..nx {
            let a = iy * stride + ix;
            let b = a + 1;
            let c = a + stride + 1;
            let d = a + stride;
            faces.push(vec![a, b, c, d]);
        }
    }
    build_poly_mesh(&positions, &faces)
}

/// Builds an open cylinder tube (`seg_u` around, `seg_v` height segments).
fn build_open_cylinder(seg_u: usize, seg_v: usize, radius: f32, height: f32) -> PolyMesh {
    let mut positions = Vec::with_capacity(seg_u * (seg_v + 1));
    for iv in 0..=seg_v {
        let z = (iv as f32 / seg_v as f32) * height;
        for iu in 0..seg_u {
            let theta = (iu as f32 / seg_u as f32) * TAU;
            positions.push([radius * theta.cos(), radius * theta.sin(), z]);
        }
    }
    let mut faces = Vec::with_capacity(seg_u * seg_v);
    for iv in 0..seg_v {
        for iu in 0..seg_u {
            let iu_next = (iu + 1) % seg_u;
            let a = iv * seg_u + iu;
            let b = iv * seg_u + iu_next;
            let c = (iv + 1) * seg_u + iu_next;
            let d = (iv + 1) * seg_u + iu;
            faces.push(vec![a, b, c, d]);
        }
    }
    build_poly_mesh(&positions, &faces)
}

/// Builds a closed genus-1 torus (`major_segs × minor_segs` quads).
fn build_torus(major_segs: usize, minor_segs: usize, major_r: f32, minor_r: f32) -> PolyMesh {
    let mut positions = Vec::with_capacity(major_segs * minor_segs);
    for i in 0..major_segs {
        let u = (i as f32 / major_segs as f32) * TAU;
        let (su, cu) = u.sin_cos();
        for j in 0..minor_segs {
            let v = (j as f32 / minor_segs as f32) * TAU;
            let (sv, cv) = v.sin_cos();
            let r = major_r + minor_r * cv;
            positions.push([r * cu, r * su, minor_r * sv]);
        }
    }
    let mut faces = Vec::with_capacity(major_segs * minor_segs);
    for i in 0..major_segs {
        let i_next = (i + 1) % major_segs;
        for j in 0..minor_segs {
            let j_next = (j + 1) % minor_segs;
            let a = i * minor_segs + j;
            let b = i_next * minor_segs + j;
            let c = i_next * minor_segs + j_next;
            let d = i * minor_segs + j_next;
            faces.push(vec![a, b, c, d]);
        }
    }
    build_poly_mesh(&positions, &faces)
}

/// Builds `count` disjoint planar concave L-shaped charts (each L occupies ~36% of its AABB).
fn build_concave_l_charts(count: usize) -> PolyMesh {
    let mut positions = Vec::new();
    let mut faces = Vec::new();
    // Each L-shape is 5 unit squares arranged as an L (3 tall × 3 wide, arm thickness 1 -> 5/9 = 55.6%,
    // or 4 tall × 4 wide, arm thickness 1 -> 7/16 = 43.75%; 5 tall × 5 wide -> 9/25 = 36% of AABB!).
    let arm_len = 5usize;
    for k in 0..count {
        let z_off = k as f32 * 2.0;
        // Build a 5x5 grid of vertices for this L-shape, keep only cells where ix == 0 || iy == 0.
        let mut vert_idx: BTreeMap<(usize, usize), usize> = BTreeMap::new();
        let mut get_v = |ix: usize, iy: usize| -> usize {
            *vert_idx.entry((ix, iy)).or_insert_with(|| {
                let id = positions.len();
                positions.push([ix as f32, iy as f32, z_off]);
                id
            })
        };
        for iy in 0..arm_len {
            for ix in 0..arm_len {
                if ix == 0 || iy == 0 {
                    let a = get_v(ix, iy);
                    let b = get_v(ix + 1, iy);
                    let c = get_v(ix + 1, iy + 1);
                    let d = get_v(ix, iy + 1);
                    faces.push(vec![a, b, c, d]);
                }
            }
        }
    }
    // Also add 4 smaller 2x2 square islands that nest directly inside the concave pockets of the L-shapes!
    for k in 0..count {
        let z_off = (count + k) as f32 * 2.0;
        let base = positions.len();
        positions.push([0.0, 0.0, z_off]);
        positions.push([2.2, 0.0, z_off]);
        positions.push([2.2, 2.2, z_off]);
        positions.push([0.0, 2.2, z_off]);
        faces.push(vec![base, base + 1, base + 2, base + 3]);
    }
    build_poly_mesh(&positions, &faces)
}

#[test]
fn high_vertex_organic_curved_chart_past_256_vertex_limit() {
    // 1. Single 2,601-vertex (50x50 quad) double-curved organic sheet — >10x past old 256-vert cap.
    let mut sheet = build_curved_organic_sheet(50, 50);
    assert_eq!(sheet.vertices.len(), 2601);

    let opts = LscmUnwrapOptions {
        auto_seam_dihedral_deg: None,
        margin: 0.01,
        ..Default::default()
    };
    let start = std::time::Instant::now();
    let report = unwrap_lscm_and_pack_all(&mut sheet, &opts).expect("sparse LSCM on 2601 verts");
    let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;

    assert_eq!(report.channel, 0);
    assert_eq!(report.vertex_count, 2601);
    assert_eq!(report.triangle_count, 5000);
    assert_eq!(report.chart_count, 1, "single organic disk stays 1 chart");
    assert_eq!(report.flipped_triangle_count, 0, "{report:?}");
    assert_eq!(report.overlap_count, 0, "{report:?}");
    assert_eq!(report.out_of_tile_count, 0, "{report:?}");
    assert!(
        report.mean_conformal_distortion < 1.15,
        "expected low conformal distortion, got {}",
        report.mean_conformal_distortion
    );
    assert!(
        report.utilization > 0.75,
        "expected high utilization for single sheet, got {}",
        report.utilization
    );
    eprintln!(
        "[sparse-lscm] 2601-vert organic sheet: charts={} iters={} distortion={:.4} util={:.3} time={:.1}ms",
        report.chart_count,
        report.cg_iterations_total,
        report.mean_conformal_distortion,
        report.utilization,
        elapsed_ms
    );

    // 2. Closed 2,114-vertex UV Sphere (64 segments x 34 rings) with zero authored seams.
    let mut sphere = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Sphere {
                radius: 1.0,
                segments: 64,
                rings: 34,
            }),
        )
        .unwrap(),
    )
    .unwrap();
    // Clear the primitive constructor's default revolve seam so we test automatic closed-mesh cutting.
    for edge in sphere.edges.values_mut() {
        edge.seam = false;
    }
    assert!(
        sphere.vertices.len() >= 2000,
        "expected >= 2000 sphere vertices, got {}",
        sphere.vertices.len()
    );
    let sphere_start = std::time::Instant::now();
    let sphere_report = unwrap_lscm_and_pack_all(&mut sphere, &opts).expect("LSCM on 2k sphere");
    let sphere_ms = sphere_start.elapsed().as_secs_f64() * 1000.0;

    assert_eq!(sphere_report.flipped_triangle_count, 0, "{sphere_report:?}");
    assert_eq!(sphere_report.overlap_count, 0, "{sphere_report:?}");
    assert_eq!(sphere_report.out_of_tile_count, 0, "{sphere_report:?}");
    assert!(
        sphere_report.chart_count <= 4,
        "expected compact hemisphere chart count, got {}",
        sphere_report.chart_count
    );
    assert!(
        sphere_report.mean_conformal_distortion < 1.25,
        "expected low conformal distortion on sphere, got {}",
        sphere_report.mean_conformal_distortion
    );
    eprintln!(
        "[sparse-lscm] {}-vert closed sphere: charts={} iters={} distortion={:.4} util={:.3} time={:.1}ms",
        sphere_report.vertex_count,
        sphere_report.chart_count,
        sphere_report.cg_iterations_total,
        sphere_report.mean_conformal_distortion,
        sphere_report.utilization,
        sphere_ms
    );
}

#[test]
fn authored_seam_guided_unwrap_cylinder_and_torus() {
    // 1. Open cylinder with an authored vertical meridian seam -> exactly 1 chart, ~1.0 distortion.
    let mut cyl = build_open_cylinder(24, 8, 1.0, 3.0);
    let meridian_edges: Vec<EdgeId> = cyl
        .edges
        .iter()
        .filter_map(|(&eid, e)| {
            let pa = cyl.vertices[&e.vertices[0]];
            let pb = cyl.vertices[&e.vertices[1]];
            let on_meridian =
                pa[0] > 0.99 && pb[0] > 0.99 && pa[1].abs() < 1e-4 && pb[1].abs() < 1e-4;
            on_meridian.then_some(eid)
        })
        .collect();
    assert_eq!(meridian_edges.len(), 8);
    assert_eq!(mark_seam_edges(&mut cyl, &meridian_edges).unwrap(), 8);

    let opts = LscmUnwrapOptions {
        respect_seams: true,
        auto_seam_dihedral_deg: None,
        margin: 0.01,
        ..Default::default()
    };
    let cyl_rep = unwrap_lscm_and_pack_all(&mut cyl, &opts).expect("seamed cylinder LSCM");
    assert_eq!(cyl_rep.chart_count, 1, "{cyl_rep:?}");
    assert_eq!(cyl_rep.flipped_triangle_count, 0, "{cyl_rep:?}");
    assert_eq!(cyl_rep.overlap_count, 0, "{cyl_rep:?}");
    assert_eq!(cyl_rep.out_of_tile_count, 0, "{cyl_rep:?}");
    assert!(
        cyl_rep.mean_conformal_distortion < 1.02,
        "developable cylinder must be nearly isometric, got {}",
        cyl_rep.mean_conformal_distortion
    );

    // 2. Closed capped cylinder primitive with auto-seams on 90-deg rims -> exactly 3 charts!
    let mut capped_cyl = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Cylinder {
                radius: 1.0,
                height: 2.5,
                segments: 24,
            }),
        )
        .unwrap(),
    )
    .unwrap();
    let marked = mark_auto_seams(&mut capped_cyl, 60.0).unwrap();
    assert_eq!(marked, 48, "expected 24 top + 24 bottom rim seams");
    let capped_rep =
        unwrap_lscm_and_pack_all(&mut capped_cyl, &opts).expect("capped cylinder LSCM");
    assert_eq!(
        capped_rep.chart_count, 3,
        "expected top cap + bottom cap + 1 unwrapped side cylinder: {capped_rep:?}"
    );
    assert_eq!(capped_rep.flipped_triangle_count, 0, "{capped_rep:?}");
    assert_eq!(capped_rep.overlap_count, 0, "{capped_rep:?}");

    // 3. Closed genus-1 torus with NO authored seams -> dual-tree homology cut -> 1 disk chart!
    let mut torus_auto = build_torus(24, 16, 2.0, 0.6);
    let torus_rep = unwrap_lscm_and_pack_all(&mut torus_auto, &opts).expect("torus auto-cut LSCM");
    assert_eq!(torus_rep.flipped_triangle_count, 0, "{torus_rep:?}");
    assert_eq!(torus_rep.overlap_count, 0, "{torus_rep:?}");
    assert_eq!(torus_rep.out_of_tile_count, 0, "{torus_rep:?}");
    assert!(
        torus_rep.chart_count <= 2,
        "expected dual-tree cut to produce 1-2 clean torus charts, got {}",
        torus_rep.chart_count
    );

    // 4. Closed torus split by 2 authored minor-loop rings (at major index 0 and 12) -> 2 exact charts!
    let mut torus_split = build_torus(24, 16, 2.0, 0.6);
    let ring_seams: Vec<EdgeId> = torus_split
        .edges
        .iter()
        .filter_map(|(&eid, e)| {
            let pa = torus_split.vertices[&e.vertices[0]];
            let pb = torus_split.vertices[&e.vertices[1]];
            // Major angles u = 0 and u = PI both lie on the plane y == 0.
            let on_y0 = pa[1].abs() < 1e-4 && pb[1].abs() < 1e-4;
            on_y0.then_some(eid)
        })
        .collect();
    assert_eq!(ring_seams.len(), 32, "expected two 16-edge meridian rings");
    mark_seam_edges(&mut torus_split, &ring_seams).unwrap();
    let torus_split_rep =
        unwrap_lscm_and_pack_all(&mut torus_split, &opts).expect("seamed 2-ring torus LSCM");
    assert_eq!(
        torus_split_rep.chart_count, 2,
        "two meridian rings split torus into exactly 2 cylinder charts: {torus_split_rep:?}"
    );
    assert_eq!(torus_split_rep.flipped_triangle_count, 0);
    assert_eq!(torus_split_rep.overlap_count, 0);
}

#[test]
fn raster_footprint_packing_beats_aabb_skyline_on_concave_charts() {
    let mut mesh_aabb = build_concave_l_charts(4);
    let mut mesh_raster = mesh_aabb.clone();
    let all_faces: Vec<FaceId> = mesh_aabb.faces.keys().copied().collect();

    let smart_opts = SmartUvOptions {
        angle_limit_deg: 45.0,
        margin: 0.01,
        texel_density: None,
        texture_size: 1024,
    };
    let smart_rep =
        smart_unwrap_and_pack(&mut mesh_aabb, &all_faces, &smart_opts).expect("smart AABB pack");

    let lscm_opts = LscmUnwrapOptions {
        channel: 0,
        respect_seams: true,
        auto_seam_dihedral_deg: None,
        margin: 0.01,
        texture_size: 1024,
        pack_grid_resolution: 128,
        pack_rotations: 8,
        ..Default::default()
    };
    let lscm_rep =
        unwrap_lscm_and_pack_all(&mut mesh_raster, &lscm_opts).expect("LSCM raster pack");

    assert_eq!(smart_rep.chart_count, 8);
    assert_eq!(lscm_rep.chart_count, 8);
    assert_eq!(lscm_rep.flipped_triangle_count, 0);
    assert_eq!(lscm_rep.overlap_count, 0);
    assert_eq!(lscm_rep.out_of_tile_count, 0);
    eprintln!(
        "[raster-vs-aabb] 4 concave L-charts + 4 pocket squares: AABB utilization={:.3} vs Raster utilization={:.3} (+{:.1} pp / {:.2}x)",
        smart_rep.utilization,
        lscm_rep.utilization,
        (lscm_rep.utilization - smart_rep.utilization) * 100.0,
        lscm_rep.utilization / smart_rep.utilization.max(1e-6)
    );
    assert!(
        lscm_rep.utilization > smart_rep.utilization + 0.15,
        "multi-angle raster packing ({:.3}) must decisively beat AABB skyline ({:.3}) on concave L-shapes + nested islands",
        lscm_rep.utilization,
        smart_rep.utilization
    );
}

#[test]
fn lightmap_uv1_preserves_uv0_bit_for_bit() {
    let mut mesh = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Cylinder {
                radius: 0.8,
                height: 2.0,
                segments: 20,
            }),
        )
        .unwrap(),
    )
    .unwrap();

    // 1. Populate primary UV0 with LSCM and snapshot every UV0 bit and edge seam.
    let uv0_opts = LscmUnwrapOptions {
        channel: 0,
        auto_seam_dihedral_deg: Some(60.0),
        margin: 0.01,
        mark_resulting_seams: true,
        ..Default::default()
    };
    let uv0_rep = unwrap_lscm_and_pack_all(&mut mesh, &uv0_opts).expect("UV0 unwrap");
    assert_eq!(uv0_rep.channel, 0);
    assert_eq!(uv0_rep.overlap_count, 0);
    assert!(mesh.game_attributes.uv1.is_empty());

    let uv0_snapshot: BTreeMap<FaceId, Vec<[u32; 2]>> = mesh
        .faces
        .iter()
        .map(|(&fid, f)| {
            (
                fid,
                f.corner_uvs
                    .iter()
                    .map(|uv| [uv[0].to_bits(), uv[1].to_bits()])
                    .collect(),
            )
        })
        .collect();
    let seam_snapshot: BTreeMap<EdgeId, bool> =
        mesh.edges.iter().map(|(&eid, e)| (eid, e.seam)).collect();

    // 2. Generate secondary lightmap UV1 with wider gutter margin & independent seam settings.
    let uv1_opts = LscmUnwrapOptions {
        channel: 1,
        respect_seams: false,
        auto_seam_dihedral_deg: Some(45.0),
        margin: 0.03,
        mark_resulting_seams: true, // Must be ignored for channel == 1
        ..Default::default()
    };
    let uv1_rep = unwrap_lscm_and_pack_all(&mut mesh, &uv1_opts).expect("UV1 lightmap unwrap");
    assert_eq!(uv1_rep.channel, 1);
    assert_eq!(uv1_rep.flipped_triangle_count, 0, "{uv1_rep:?}");
    assert_eq!(uv1_rep.overlap_count, 0, "{uv1_rep:?}");
    assert_eq!(uv1_rep.out_of_tile_count, 0, "{uv1_rep:?}");
    assert_eq!(mesh.game_attributes.uv1.len(), mesh.faces.len());

    // 3. Verify UV0 and edge seams are 100% bit-for-bit identical.
    for (&fid, expected_bits) in &uv0_snapshot {
        let actual_bits: Vec<[u32; 2]> = mesh.faces[&fid]
            .corner_uvs
            .iter()
            .map(|uv| [uv[0].to_bits(), uv[1].to_bits()])
            .collect();
        assert_eq!(
            &actual_bits, expected_bits,
            "UV1 generation must preserve UV0 bit-for-bit on face {fid:?}"
        );
    }
    for (&eid, &expected_seam) in &seam_snapshot {
        assert_eq!(
            mesh.edges[&eid].seam, expected_seam,
            "UV1 generation must not mutate edge seams"
        );
    }

    // 4. Inspect both channels independently via inspect_uv_channel_report.
    let all_faces: Vec<FaceId> = mesh.faces.keys().copied().collect();
    let check0 = inspect_uv_channel_report(&mesh, &all_faces, 0, 1024).unwrap();
    let check1 = inspect_uv_channel_report(&mesh, &all_faces, 1, 1024).unwrap();
    assert_eq!(check0.overlap_count, 0);
    assert_eq!(check1.overlap_count, 0);
    assert_eq!(check0.flipped_triangle_count, 0);
    assert_eq!(check1.flipped_triangle_count, 0);
    assert_ne!(
        check0.packed_scale.to_bits(),
        check1.packed_scale.to_bits(),
        "UV1 wider margin should produce distinct lightmap layout from UV0"
    );
}

#[test]
fn bit_exact_determinism_across_repeated_runs() {
    let base = build_curved_organic_sheet(24, 24);
    let mut a = base.clone();
    let mut b = base;

    let opts = LscmUnwrapOptions {
        channel: 0,
        auto_seam_dihedral_deg: Some(65.0),
        margin: 0.015,
        pack_grid_resolution: 128,
        pack_rotations: 8,
        ..Default::default()
    };
    let rep_a = unwrap_lscm_and_pack_all(&mut a, &opts).unwrap();
    let rep_b = unwrap_lscm_and_pack_all(&mut b, &opts).unwrap();
    assert_eq!(rep_a, rep_b);
    for (&fid, fa) in &a.faces {
        let fb = &b.faces[&fid];
        assert_eq!(fa.corner_uvs.len(), fb.corner_uvs.len());
        for (ua, ub) in fa.corner_uvs.iter().zip(&fb.corner_uvs) {
            assert_eq!(ua[0].to_bits(), ub[0].to_bits());
            assert_eq!(ua[1].to_bits(), ub[1].to_bits());
        }
    }
}

#[test]
fn mark_auto_seams_marks_sharp_and_material_edges() {
    let mut box_mesh = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box {
                size: [1.0, 1.0, 1.0],
            }),
        )
        .unwrap(),
    )
    .unwrap();
    let count = mark_auto_seams(&mut box_mesh, 60.0).unwrap();
    assert_eq!(count, 12, "a box has exactly 12 sharp 90-degree edges");
    assert!(box_mesh.edges.values().all(|e| e.seam));

    // Flat 2x1 grid with 2 material slots: only the 1 interior material-boundary edge gets marked.
    let mut grid = build_poly_mesh(
        &[
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [1.0, 1.0, 0.0],
            [2.0, 1.0, 0.0],
        ],
        &[vec![0, 1, 4, 3], vec![1, 2, 5, 4]],
    );
    let second_fid = *grid.faces.keys().nth(1).unwrap();
    grid.faces.get_mut(&second_fid).unwrap().material = 1;
    let mat_seams = mark_auto_seams(&mut grid, 60.0).unwrap();
    assert_eq!(mat_seams, 1, "only shared edge between materials 0 and 1");
}
