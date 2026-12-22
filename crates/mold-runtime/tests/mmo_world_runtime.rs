use mold_runtime::{
    Frustum, MOLDPAK_FLAG_WORLD_PHYSICS_NAV, MemoryPackSource, MoldPack, NO_NEIGHBOR, NavMesh,
    NavPathScratch, NavPoly, PackAsset, PackMesh, PackScene, PackSceneInstance, PackSubMesh,
    TrimeshBvh, WorldPhysicsNav, WorldStreamer, stitch_navmesh_chunks,
};
use std::time::Instant;

/// Build a 32x32 subdivided hilly terrain triangle grid (`2,048` tris) for BVH raycast & capsule benchmarks.
fn hilly_terrain_bvh(grid: usize) -> TrimeshBvh {
    let mut positions = Vec::with_capacity((grid + 1) * (grid + 1));
    let mut indices = Vec::with_capacity(grid * grid * 2);
    for iy in 0..=grid {
        for ix in 0..=grid {
            let x = ix as f32;
            let y = iy as f32;
            let z = 0.5 * (x * 0.25).sin() * (y * 0.25).cos();
            positions.push([x, y, z]);
        }
    }
    let stride = (grid + 1) as u32;
    for iy in 0..grid as u32 {
        for ix in 0..grid as u32 {
            let v0 = iy * stride + ix;
            let v1 = v0 + 1;
            let v2 = v0 + stride + 1;
            let v3 = v0 + stride;
            indices.push([v0, v1, v2]);
            indices.push([v0, v2, v3]);
        }
    }
    TrimeshBvh::build(positions, indices).unwrap()
}

/// Build an axis-aligned rectangular chunk `NavMesh` covering `[x0, x0 + w] × [y0, y0 + h]`
/// with optional blocked rectangular cells `(bx, by)`.
fn build_grid_nav_chunk(
    x0: f32,
    y0: f32,
    cols: usize,
    rows: usize,
    cell: f32,
    blocked: &[(usize, usize)],
) -> NavMesh {
    let mut vertices = Vec::new();
    for ry in 0..=rows {
        for rx in 0..=cols {
            vertices.push([x0 + rx as f32 * cell, y0 + ry as f32 * cell, 0.0]);
        }
    }
    let mut cell_to_poly = vec![NO_NEIGHBOR; cols * rows];
    let mut polys = Vec::new();
    let vstride = (cols + 1) as u32;

    for ry in 0..rows {
        for rx in 0..cols {
            if blocked.contains(&(rx, ry)) {
                continue;
            }
            let pid = polys.len() as u32;
            cell_to_poly[ry * cols + rx] = pid;
            let v0 = ry as u32 * vstride + rx as u32;
            let v1 = v0 + 1;
            let v2 = v0 + vstride + 1;
            let v3 = v0 + vstride;
            let lo = [x0 + rx as f32 * cell, y0 + ry as f32 * cell, 0.0];
            let hi = [lo[0] + cell, lo[1] + cell, 0.0];
            polys.push(NavPoly {
                vertices: vec![v0, v1, v2, v3],
                neighbors: vec![NO_NEIGHBOR; 4],
                center: [lo[0] + 0.5 * cell, lo[1] + 0.5 * cell, 0.0],
                bounds_min: lo,
                bounds_max: hi,
                area: 0,
                flags: 1,
            });
        }
    }

    for ry in 0..rows {
        for rx in 0..cols {
            let pid = cell_to_poly[ry * cols + rx];
            if pid == NO_NEIGHBOR {
                continue;
            }
            let p = &mut polys[pid as usize];
            // Edge 0: bottom (-Y)
            if ry > 0 {
                p.neighbors[0] = cell_to_poly[(ry - 1) * cols + rx];
            }
            // Edge 1: right (+X)
            if rx + 1 < cols {
                p.neighbors[1] = cell_to_poly[ry * cols + (rx + 1)];
            }
            // Edge 2: top (+Y)
            if ry + 1 < rows {
                p.neighbors[2] = cell_to_poly[(ry + 1) * cols + rx];
            }
            // Edge 3: left (-X)
            if rx > 0 {
                p.neighbors[3] = cell_to_poly[ry * cols + (rx - 1)];
            }
        }
    }

    NavMesh {
        vertices,
        polys,
        portals: Vec::new(),
        off_mesh_links: Vec::new(),
        cell_size: cell,
        agent_height: 1.8,
        agent_radius: 0.35,
    }
}

#[test]
fn trimesh_bvh_raycast_sphere_cast_capsule_sweep_accuracy_and_speed() {
    let bvh = hilly_terrain_bvh(32);
    assert_eq!(bvh.triangle_count(), 2048);

    // 1. Raycast accuracy against exact bilinear heightfield surface.
    let hit = bvh
        .raycast([12.5, 15.5, 10.0], [0.0, 0.0, -1.0], 20.0)
        .expect("downward ray must hit terrain");
    let expected_z = 0.5 * (12.5f32 * 0.25).sin() * (15.5f32 * 0.25).cos();
    assert!(
        (hit.position[2] - expected_z).abs() < 0.05,
        "ray hit z={} vs expected {expected_z}",
        hit.position[2]
    );
    assert!(
        hit.normal[2] > 0.85,
        "expected upward normal, got {:?}",
        hit.normal
    );
    assert!(
        bvh.raycast([100.0, 100.0, 10.0], [0.0, 0.0, -1.0], 20.0)
            .is_none()
    );

    // 2. Sphere-cast & vertical capsule-sweep onto a flat ground plane at z = 0.
    let floor = TrimeshBvh::build(
        vec![
            [-10.0, -10.0, 0.0],
            [10.0, -10.0, 0.0],
            [10.0, 10.0, 0.0],
            [-10.0, 10.0, 0.0],
        ],
        vec![[0, 1, 2], [0, 2, 3]],
    )
    .unwrap();
    let sph = floor
        .sphere_cast([0.0, 0.0, 5.0], 1.0, [0.0, 0.0, -10.0])
        .expect("sphere cast must hit floor");
    // Center starts at z=5, radius=1 -> touches z=0 at center z=1 -> traveled 4 out of 10 => t = 0.4.
    assert!(
        (sph.t - 0.4).abs() < 1e-3,
        "sphere cast t={} expected 0.4",
        sph.t
    );
    assert!((sph.normal[2] - 1.0).abs() < 1e-3);

    let cap = floor
        .sweep_capsule([0.0, 0.0, 3.0], [0.0, 0.0, 4.5], 0.5, [0.0, 0.0, -5.0])
        .expect("capsule sweep must hit floor");
    // Bottom hemisphere at z=3.0 - 0.5 = 2.5 -> travels 2.5 out of 5.0 => t = 0.5!
    assert!(
        (cap.t - 0.5).abs() < 1e-3,
        "capsule sweep t={} expected 0.5",
        cap.t
    );
    assert!(cap.contact_point[2].abs() < 1e-3);
    assert!((cap.normal[2] - 1.0).abs() < 1e-3);

    // 3. Binary serialization roundtrip (exact equality).
    let raw = bvh.to_bytes().unwrap();
    let decoded = TrimeshBvh::from_bytes(&raw).unwrap();
    assert_eq!(bvh, decoded);

    // 4. Raycast performance benchmark across 1,000 rays on 2,048-tri terrain.
    let n_rays = 1_000usize;
    let t0 = Instant::now();
    let mut hits = 0usize;
    for i in 0..n_rays {
        let x = 0.5 + ((i * 37) % 31) as f32 + 0.13;
        let y = 0.5 + ((i * 53) % 31) as f32 + 0.29;
        if bvh.raycast([x, y, 10.0], [0.0, 0.0, -1.0], 25.0).is_some() {
            hits += 1;
        }
    }
    let elapsed = t0.elapsed();
    let us_per_ray = elapsed.as_secs_f64() * 1e6 / n_rays as f64;
    assert_eq!(hits, n_rays);
    eprintln!("[bench] TrimeshBvh (2,048 tris): {us_per_ray:.2} us/ray over {n_rays} rays");
    assert!(
        us_per_ray < 50.0,
        "expected fast BVH raycast (<50us in debug), got {us_per_ray:.2} us/ray"
    );
}

#[test]
fn navmesh_astar_funnel_obstacle_avoidance_and_chunk_portal_stitching() {
    // Two 6x6 chunks side-by-side: Chunk 0 covers x in [0, 6], Chunk 1 covers x in [6, 12], y in [0, 6].
    // Place an obstacle wall in Chunk 0 at x=3, y in {0, 1, 2, 3} leaving a gap at y in {4, 5}!
    let chunk0 = build_grid_nav_chunk(0.0, 0.0, 6, 6, 1.0, &[(3, 0), (3, 1), (3, 2), (3, 3)]);
    let chunk1 = build_grid_nav_chunk(6.0, 0.0, 6, 6, 1.0, &[(2, 2), (2, 3), (2, 4), (2, 5)]);

    let stitched = stitch_navmesh_chunks(&[&chunk0, &chunk1], 1e-3).unwrap();
    assert!(
        stitched.portals.len() >= 12,
        "expected 6 bidirectional chunk-border portals (12 records), got {}",
        stitched.portals.len()
    );

    let mut scratch = NavPathScratch::with_capacity(stitched.polys.len());
    let start = [0.5, 0.5, 0.0];
    let goal = [11.5, 5.5, 0.0];
    let path = stitched.find_path(start, goal, &mut scratch).expect(
        "path must route around Chunk 0 wall, cross chunk border portal, and pass Chunk 1 gap",
    );

    assert!(
        path.len() >= 3,
        "expected funnel corner waypoints around obstacles, got {path:?}"
    );
    assert!((path[0][0] - 0.5).abs() < 1e-4 && (path[0][1] - 0.5).abs() < 1e-4);
    let last = *path.last().unwrap();
    assert!((last[0] - 11.5).abs() < 1e-4 && (last[1] - 5.5).abs() < 1e-4);

    // Verify path passes ABOVE the Chunk 0 wall (y >= 3.99 when crossing x ~ 3..4)
    // and BELOW the Chunk 1 wall (y <= 2.01 when crossing x ~ 8..9)!
    let mut passed_chunk0_gap = false;
    let mut passed_chunk1_gap = false;
    for w in &path {
        if w[0] >= 2.9 && w[0] <= 4.1 && w[1] >= 3.95 {
            passed_chunk0_gap = true;
        }
        if w[0] >= 7.9 && w[0] <= 9.1 && w[1] <= 2.05 {
            passed_chunk1_gap = true;
        }
    }
    assert!(
        passed_chunk0_gap,
        "funnel path must pass around Chunk 0 wall: {path:?}"
    );
    assert!(
        passed_chunk1_gap,
        "funnel path must pass around Chunk 1 wall: {path:?}"
    );

    // Zero-alloc reuse via `find_path_into` returns identical waypoints.
    let reused = stitched.find_path_into(start, goal, &mut scratch).unwrap();
    assert_eq!(reused, path.as_slice());

    // Binary NavMesh roundtrip + MOLDPAK1 MOLDPAK_FLAG_WORLD_PHYSICS_NAV roundtrip!
    let nav_bytes = stitched.to_bytes().unwrap();
    assert_eq!(stitched, NavMesh::from_bytes(&nav_bytes).unwrap());

    let bvh = hilly_terrain_bvh(8);
    let pack = sample_world_pack();
    let legacy_bytes = pack.to_bytes().unwrap();
    assert_eq!(
        MoldPack::inspect_header(&legacy_bytes).unwrap().flags & MOLDPAK_FLAG_WORLD_PHYSICS_NAV,
        0
    );

    let mut world = WorldPhysicsNav::default();
    world.trimesh_bvhs.insert("chunk_0_0".into(), bvh.clone());
    world.navmeshes.insert("world_nav".into(), stitched.clone());
    let ext_bytes = pack.to_bytes_with_world_data(&world).unwrap();
    assert_ne!(
        MoldPack::inspect_header(&ext_bytes).unwrap().flags & MOLDPAK_FLAG_WORLD_PHYSICS_NAV,
        0
    );
    assert!(
        MoldPack::inspect_index(&ext_bytes)
            .unwrap()
            .world_physics_nav()
    );

    // Legacy `from_bytes` still decodes the pack cleanly; `from_bytes_with_world_data` decodes both.
    let decoded_pack_only = MoldPack::from_bytes(&ext_bytes).unwrap();
    assert_eq!(decoded_pack_only, pack);
    let (decoded_pack, decoded_world) = MoldPack::from_bytes_with_world_data(&ext_bytes).unwrap();
    assert_eq!(decoded_pack, pack);
    assert_eq!(decoded_world, world);

    // Lazy PackSource streaming reads ONLY header + footer + world physics/nav section!
    let mut mem_source = MemoryPackSource::new(ext_bytes.clone());
    let lazy_world = MoldPack::load_world_data_from_source(&mut mem_source).unwrap();
    assert_eq!(lazy_world, world);
}

#[test]
fn frustum_culling_and_dirty_tracked_instance_batching() {
    let pack = sample_world_pack();
    let bytes = pack.to_bytes().unwrap();
    let mut streamer = WorldStreamer::from_moldpack_bytes(bytes).unwrap();
    streamer.set_lod_thresholds(vec![15.0, 40.0]);
    streamer.load_asset("prop_rock").unwrap();

    // Orthographic view-proj covering x in [-10, 10], y in [-10, 10], z in [-10, 10] (column-major).
    let ortho_box = [
        0.1, 0.0, 0.0, 0.0, // col 0
        0.0, 0.1, 0.0, 0.0, // col 1
        0.0, 0.0, 0.1, 0.0, // col 2
        0.0, 0.0, 0.0, 1.0, // col 3
    ];
    let frustum = Frustum::from_view_proj(ortho_box);
    assert!(frustum.intersects_sphere([0.0, 0.0, 0.0], 1.0));
    assert!(frustum.intersects_sphere([10.5, 0.0, 0.0], 1.0));
    assert!(!frustum.intersects_sphere([25.0, 0.0, 0.0], 1.0));

    let vis = streamer.visible_instances(&frustum);
    assert_eq!(
        vis.len(),
        2,
        "only the 2 rocks inside [-10, 10]^3 should be visible (far rock at x=50 culled)"
    );

    // First batch build: dirty == true.
    let batches1 = streamer.build_instance_batches(&frustum, [0.0, 0.0, 0.0]);
    assert_eq!(batches1.len(), 1);
    assert_eq!(batches1[0].asset_name, "prop_rock");
    assert_eq!(batches1[0].transforms.len(), 2);
    assert!(batches1[0].dirty);
    let gen1 = batches1[0].generation;

    // Second identical frame: dirty == false and generation unchanged!
    let batches2 = streamer.build_instance_batches(&frustum, [0.0, 0.0, 0.0]);
    assert_eq!(batches2.len(), 1);
    assert!(!batches2[0].dirty);
    assert_eq!(batches2[0].generation, gen1);

    // Move camera far away (same frustum): LOD switches from 0 -> 1 -> dirty == true & generation increments!
    let batches3 = streamer.build_instance_batches(&frustum, [0.0, 0.0, 25.0]);
    assert_eq!(batches3.len(), 1);
    assert_eq!(batches3[0].lod_index, 1);
    assert!(batches3[0].dirty);
    assert!(batches3[0].generation > gen1);
}

fn sample_world_pack() -> MoldPack {
    let make_lod = |lod_level: u32| PackMesh {
        name: format!("rock_lod{lod_level}"),
        lod_level,
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        normals: vec![[0.0, 0.0, 1.0]; 3],
        uvs: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
        tangents: vec![[1.0, 0.0, 0.0, 1.0]; 3],
        colors: Vec::new(),
        indices: vec![0, 1, 2],
        submeshes: vec![PackSubMesh {
            material_slot: 0,
            material_index: 0,
            index_offset: 0,
            index_count: 3,
        }],
        bounds: ([-0.5, -0.5, -0.5], [0.5, 0.5, 0.5]),
        max_distance_error: 0.0,
        max_normal_error_deg: 0.0,
    };
    let asset = PackAsset {
        name: "prop_rock".into(),
        materials: Vec::new(),
        textures: Vec::new(),
        lods: vec![make_lod(0), make_lod(1)],
        colliders: Vec::new(),
        skin: None,
    };
    let inst = |name: &str, x: f32| PackSceneInstance {
        name: name.into(),
        prototype: "prop_rock".into(),
        layer: "props".into(),
        translation: [x, 0.0, 0.0],
        rotation_quat: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0, 1.0, 1.0],
        matrix: [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, x, 0.0, 0.0, 1.0,
        ],
    };
    let scene = PackScene {
        name: "zone_0".into(),
        bounds: ([-60.0, -60.0, -10.0], [60.0, 60.0, 10.0]),
        instances: vec![
            inst("rock_near_a", 2.0),
            inst("rock_near_b", -4.0),
            inst("rock_far", 50.0),
        ],
    };
    MoldPack {
        assets: vec![asset],
        scenes: vec![scene],
    }
}
