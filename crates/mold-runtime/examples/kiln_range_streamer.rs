#![forbid(unsafe_code)]
//! Standalone zero-unsafe Kiln / Web HTTP `Range` streaming example powered solely by
//! `mold-runtime` (`serde` + `thiserror`, zero CAD/GPU dependencies).
//!
//! Demonstrates:
//! 1. Building an indexed `MOLDPAK1` world pack (`MOLDPAK_FLAG_INDEXED | MOLDPAK_FLAG_WORLD_PHYSICS_NAV`)
//!    with tiled terrain, doorway ruin props, embedded textures, a `TrimeshBvh`, and a stitched `NavMesh`.
//! 2. Streaming only requested byte ranges through a custom HTTP `Range` [`PackSource`]
//!    (header+index < 5% of archive size).
//! 3. `WorldStreamer::update_camera`, `Frustum::from_view_proj`, `visible_instances`, and
//!    dirty-tracked GPU `build_instance_batches`.
//! 4. Zero-allocation `sample_terrain_ref`, `TrimeshBvh::raycast` & `sweep_capsule`, and
//!    zero-allocation `NavMesh::find_path_into`.
//!
//! Run with:
//! ```text
//! cargo run --locked --offline -p mold-runtime --example kiln_range_streamer
//! ```

use mold_runtime::{
    Frustum, MOLDPAK_FLAG_INDEXED, MOLDPAK_FLAG_WORLD_PHYSICS_NAV, Material, MoldPack, NO_NEIGHBOR,
    NavMesh, NavPathScratch, NavPoly, PackAsset, PackMesh, PackScene, PackSceneInstance,
    PackSource, PackSubMesh, PackTexture, Result as RuntimeResult, RuntimeError, TrimeshBvh,
    WorldPhysicsNav, WorldStreamer, stitch_navmesh_chunks,
};
use std::sync::{Arc, Mutex};

/// Instrumentation shared between the caller and the simulated HTTP `Range` [`PackSource`].
#[derive(Debug, Default, Clone)]
struct HttpRangeMetrics {
    request_count: usize,
    bytes_transferred: u64,
    last_range: Option<(u64, u64)>,
}

/// Simulated HTTP `Range: bytes=<start>-<end>` [`PackSource`].
///
/// In a browser (`wasm32-unknown-unknown`) or native HTTP client, `read_range(offset, len)` issues
/// `GET <url>` with header `Range: bytes={offset}-{offset + len - 1}` and returns the response body.
#[derive(Clone)]
struct SimulatedHttpRangeSource {
    archive: Arc<Vec<u8>>,
    metrics: Arc<Mutex<HttpRangeMetrics>>,
}

impl SimulatedHttpRangeSource {
    fn new(archive: Arc<Vec<u8>>, metrics: Arc<Mutex<HttpRangeMetrics>>) -> Self {
        Self { archive, metrics }
    }
}

impl PackSource for SimulatedHttpRangeSource {
    fn total_len(&self) -> u64 {
        self.archive.len() as u64
    }

    fn read_range(&mut self, offset: u64, len: usize) -> RuntimeResult<Vec<u8>> {
        let start = usize::try_from(offset)
            .map_err(|_| RuntimeError::Invalid("HTTP range start exceeds usize".into()))?;
        let end = start
            .checked_add(len)
            .ok_or_else(|| RuntimeError::Invalid("HTTP range length overflow".into()))?;
        let slice = self.archive.get(start..end).ok_or_else(|| {
            RuntimeError::Invalid(format!(
                "HTTP Range bytes={start}-{} out of bounds ({})",
                end.saturating_sub(1),
                self.archive.len()
            ))
        })?;
        if let Ok(mut guard) = self.metrics.lock() {
            guard.request_count += 1;
            guard.bytes_transferred = guard.bytes_transferred.saturating_add(len as u64);
            guard.last_range = Some((offset, offset + len as u64));
        }
        Ok(slice.to_vec())
    }

    fn bytes_read(&self) -> Option<u64> {
        self.metrics.lock().ok().map(|g| g.bytes_transferred)
    }
}

fn translation_mat4(t: [f32; 3]) -> [f32; 16] {
    [
        1.0, 0.0, 0.0, 0.0, // col 0
        0.0, 1.0, 0.0, 0.0, // col 1
        0.0, 0.0, 1.0, 0.0, // col 2
        t[0], t[1], t[2], 1.0, // col 3
    ]
}

fn terrain_height(x: f32, y: f32) -> f32 {
    0.45 * (x * 0.22).sin() * (y * 0.20).cos() + 0.04 * x
}

fn build_terrain_tile_asset(
    name: &str,
    world_ox: f32,
    world_oy: f32,
    size: f32,
    grid: usize,
) -> PackAsset {
    let mut positions = Vec::with_capacity((grid + 1) * (grid + 1));
    let mut normals = Vec::with_capacity((grid + 1) * (grid + 1));
    let mut uvs = Vec::with_capacity((grid + 1) * (grid + 1));
    let mut min_z = f32::INFINITY;
    let mut max_z = f32::NEG_INFINITY;

    for iy in 0..=grid {
        for ix in 0..=grid {
            let u = ix as f32 / grid as f32;
            let v = iy as f32 / grid as f32;
            let lx = u * size;
            let ly = v * size;
            let z = terrain_height(world_ox + lx, world_oy + ly);
            min_z = min_z.min(z);
            max_z = max_z.max(z);
            positions.push([lx, ly, z]);
            normals.push([0.0, 0.0, 1.0]);
            uvs.push([u, v]);
        }
    }

    let stride = (grid + 1) as u32;
    let mut indices = Vec::with_capacity(grid * grid * 6);
    for iy in 0..grid as u32 {
        for ix in 0..grid as u32 {
            let v0 = iy * stride + ix;
            let v1 = v0 + 1;
            let v2 = v0 + stride + 1;
            let v3 = v0 + stride;
            indices.extend_from_slice(&[v0, v1, v2, v0, v2, v3]);
        }
    }

    let index_count = indices.len() as u32;
    let lod0 = PackMesh {
        name: format!("{name}_lod0"),
        lod_level: 0,
        positions,
        normals,
        uvs,
        tangents: vec![[1.0, 0.0, 0.0, 1.0]; (grid + 1) * (grid + 1)],
        colors: Vec::new(),
        indices,
        submeshes: vec![PackSubMesh {
            material_index: 0,
            material_slot: 0,
            index_offset: 0,
            index_count,
        }],
        bounds: ([0.0, 0.0, min_z], [size, size, max_z]),
        max_distance_error: 0.0,
        max_normal_error_deg: 0.0,
    };

    // Synthetic texture payload (~24 KiB per tile) so realistic asset payload dominates index size.
    let mut png_payload = vec![137u8, 80, 78, 71, 13, 10, 26, 10];
    png_payload.resize(24 * 1024, 0x5A);

    PackAsset {
        name: name.to_owned(),
        materials: vec![Material {
            name: Some(format!("{name}_mat")),
            base_color: [0.32, 0.48, 0.26, 1.0],
            roughness: 0.88,
            ..Material::default()
        }],
        textures: vec![PackTexture {
            uri: format!("{name}_albedo.png"),
            png_bytes: png_payload,
        }],
        lods: vec![lod0],
        colliders: Vec::new(),
        skin: None,
    }
}

fn build_prop_asset(name: &str, half_extents: [f32; 3], tex_kib: usize) -> PackAsset {
    let [hx, hy, hz] = half_extents;
    let make_lod = |lod_level: u32| -> PackMesh {
        let positions = vec![
            [-hx, -hy, 0.0],
            [hx, -hy, 0.0],
            [hx, hy, 0.0],
            [-hx, hy, 0.0],
            [-hx, -hy, 2.0 * hz],
            [hx, -hy, 2.0 * hz],
            [hx, hy, 2.0 * hz],
            [-hx, hy, 2.0 * hz],
        ];
        let indices = vec![
            0, 1, 5, 0, 5, 4, // front
            1, 2, 6, 1, 6, 5, // right
            2, 3, 7, 2, 7, 6, // back
            3, 0, 4, 3, 4, 7, // left
            4, 5, 6, 4, 6, 7, // top
        ];
        let index_count = indices.len() as u32;
        PackMesh {
            name: format!("{name}_lod{lod_level}"),
            lod_level,
            positions,
            normals: vec![[0.0, 0.0, 1.0]; 8],
            uvs: vec![[0.0, 0.0]; 8],
            tangents: vec![[1.0, 0.0, 0.0, 1.0]; 8],
            colors: Vec::new(),
            indices,
            submeshes: vec![PackSubMesh {
                material_index: 0,
                material_slot: 0,
                index_offset: 0,
                index_count,
            }],
            bounds: ([-hx, -hy, 0.0], [hx, hy, 2.0 * hz]),
            max_distance_error: lod_level as f32 * 0.05,
            max_normal_error_deg: lod_level as f32 * 2.0,
        }
    };

    let mut png_payload = vec![137u8, 80, 78, 71, 13, 10, 26, 10];
    png_payload.resize(tex_kib * 1024, 0x3C);

    PackAsset {
        name: name.to_owned(),
        materials: vec![Material {
            name: Some(format!("{name}_stone")),
            base_color: [0.58, 0.56, 0.52, 1.0],
            roughness: 0.78,
            ..Material::default()
        }],
        textures: vec![PackTexture {
            uri: format!("{name}_albedo.png"),
            png_bytes: png_payload,
        }],
        lods: vec![make_lod(0), make_lod(1)],
        colliders: Vec::new(),
        skin: None,
    }
}

fn build_zone_bvh(size: f32, grid: usize) -> TrimeshBvh {
    let mut positions = Vec::with_capacity((grid + 1) * (grid + 1));
    let mut tris = Vec::with_capacity(grid * grid * 2);
    for iy in 0..=grid {
        for ix in 0..=grid {
            let x = (ix as f32 / grid as f32) * size;
            let y = (iy as f32 / grid as f32) * size;
            positions.push([x, y, terrain_height(x, y)]);
        }
    }
    let stride = (grid + 1) as u32;
    for iy in 0..grid as u32 {
        for ix in 0..grid as u32 {
            let v0 = iy * stride + ix;
            let v1 = v0 + 1;
            let v2 = v0 + stride + 1;
            let v3 = v0 + stride;
            tris.push([v0, v1, v2]);
            tris.push([v0, v2, v3]);
        }
    }
    TrimeshBvh::build(positions, tris).expect("valid terrain TrimeshBvh")
}

fn build_nav_chunk(
    x0: f32,
    y0: f32,
    cols: usize,
    rows: usize,
    cell: f32,
    blocked: &[(usize, usize)],
) -> NavMesh {
    let mut vertices = Vec::with_capacity((cols + 1) * (rows + 1));
    for ry in 0..=rows {
        for rx in 0..=cols {
            let x = x0 + rx as f32 * cell;
            let y = y0 + ry as f32 * cell;
            vertices.push([x, y, terrain_height(x, y)]);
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
            let cx = x0 + (rx as f32 + 0.5) * cell;
            let cy = y0 + (ry as f32 + 0.5) * cell;
            let cz = terrain_height(cx, cy);
            let lo = [x0 + rx as f32 * cell, y0 + ry as f32 * cell, cz - 0.5];
            let hi = [lo[0] + cell, lo[1] + cell, cz + 0.5];
            polys.push(NavPoly {
                vertices: vec![v0, v1, v2, v3],
                neighbors: vec![NO_NEIGHBOR; 4],
                center: [cx, cy, cz],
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
            if ry > 0 {
                p.neighbors[0] = cell_to_poly[(ry - 1) * cols + rx];
            }
            if rx + 1 < cols {
                p.neighbors[1] = cell_to_poly[ry * cols + (rx + 1)];
            }
            if ry + 1 < rows {
                p.neighbors[2] = cell_to_poly[(ry + 1) * cols + rx];
            }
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

fn build_demo_world_pack() -> Vec<u8> {
    let tile_size = 20.0_f32;
    let assets = vec![
        build_terrain_tile_asset("terrain_tile_0_0", 0.0, 0.0, tile_size, 16),
        build_terrain_tile_asset("terrain_tile_1_0", 20.0, 0.0, tile_size, 16),
        build_terrain_tile_asset("terrain_tile_0_1", 0.0, 20.0, tile_size, 16),
        build_terrain_tile_asset("terrain_tile_1_1", 20.0, 20.0, tile_size, 16),
        build_prop_asset("ruin_doorway", [2.0, 0.5, 1.8], 16),
        build_prop_asset("mossy_pillar", [0.45, 0.45, 1.5], 16),
        build_prop_asset("far_monolith", [1.5, 1.5, 4.0], 32),
    ];

    let inst = |name: &str, prototype: &str, layer: &str, pos: [f32; 3]| PackSceneInstance {
        name: name.to_owned(),
        prototype: prototype.to_owned(),
        layer: layer.to_owned(),
        translation: pos,
        rotation_quat: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0, 1.0, 1.0],
        matrix: translation_mat4(pos),
    };

    let instances = vec![
        inst("tile_0_0", "terrain_tile_0_0", "terrain", [0.0, 0.0, 0.0]),
        inst("tile_1_0", "terrain_tile_1_0", "terrain", [20.0, 0.0, 0.0]),
        inst("tile_0_1", "terrain_tile_0_1", "terrain", [0.0, 20.0, 0.0]),
        inst("tile_1_1", "terrain_tile_1_1", "terrain", [20.0, 20.0, 0.0]),
        inst(
            "ruin_gate_a",
            "ruin_doorway",
            "ruins",
            [8.0, 6.0, terrain_height(8.0, 6.0)],
        ),
        inst(
            "ruin_gate_b",
            "ruin_doorway",
            "ruins",
            [12.0, 9.0, terrain_height(12.0, 9.0)],
        ),
        inst(
            "pillar_a",
            "mossy_pillar",
            "props",
            [5.0, 8.0, terrain_height(5.0, 8.0)],
        ),
        inst(
            "pillar_b",
            "mossy_pillar",
            "props",
            [10.0, 4.0, terrain_height(10.0, 4.0)],
        ),
        // Distant landmarks outside camera load radius and frustum.
        inst(
            "monolith_east",
            "far_monolith",
            "landmarks",
            [85.0, 80.0, 0.0],
        ),
        inst(
            "monolith_north",
            "far_monolith",
            "landmarks",
            [92.0, 88.0, 0.0],
        ),
    ];

    let pack = MoldPack {
        assets,
        scenes: vec![PackScene {
            name: "ruin_valley".to_owned(),
            bounds: ([0.0, 0.0, -2.0], [95.0, 95.0, 12.0]),
            instances,
        }],
    };

    // Build chunked NavMesh: ruin wall at x=4..6 in chunk 0 with an open doorway at y in {4, 5},
    // stitched seamlessly to chunk 1 across x=10 via chunk-border portals.
    let nav_chunk_0 = build_nav_chunk(
        0.0,
        0.0,
        5,
        6,
        2.0,
        &[(2, 0), (2, 1), (2, 4), (2, 5)], // doorway gap at cell (2, 2) and (2, 3) => y in [4, 8]
    );
    let nav_chunk_1 = build_nav_chunk(10.0, 0.0, 5, 6, 2.0, &[(2, 0), (2, 1), (2, 2)]);
    let stitched_nav =
        stitch_navmesh_chunks(&[&nav_chunk_0, &nav_chunk_1], 0.05).expect("stitch nav chunks");

    let mut world_data = WorldPhysicsNav::default();
    world_data
        .trimesh_bvhs
        .insert("zone_0_0".to_owned(), build_zone_bvh(tile_size, 16));
    world_data
        .navmeshes
        .insert("ruin_valley_nav".to_owned(), stitched_nav);

    pack.to_bytes_with_world_data(&world_data)
        .expect("encode MOLDPAK1 with world physics/nav")
}

/// Column-major orthographic view-projection matrix covering `[cx - r, cx + r] × [cy - r, cy + r] × [-10, 30]`.
fn ortho_view_proj(cx: f32, cy: f32, half_extent: f32) -> [f32; 16] {
    let s = 1.0 / half_extent;
    let sz = 1.0 / 20.0;
    [
        s,
        0.0,
        0.0,
        0.0,
        0.0,
        s,
        0.0,
        0.0,
        0.0,
        0.0,
        sz,
        0.0,
        -cx * s,
        -cy * s,
        -10.0 * sz,
        1.0,
    ]
}

fn main() -> RuntimeResult<()> {
    let archive = Arc::new(build_demo_world_pack());
    let total_bytes = archive.len() as u64;

    println!("=== Kiln / Web HTTP Range Streamer (`mold-runtime` standalone) ===");
    println!("Archive size: {total_bytes} bytes");

    // 1. Inspect header + directory index over HTTP Range without downloading any asset payloads.
    let index_metrics = Arc::new(Mutex::new(HttpRangeMetrics::default()));
    let mut range_source =
        SimulatedHttpRangeSource::new(Arc::clone(&archive), Arc::clone(&index_metrics));
    let index = MoldPack::inspect_index_from_source(&mut range_source)?;
    let idx_stats = index_metrics.lock().unwrap().clone();
    let index_pct = (idx_stats.bytes_transferred as f64 / total_bytes as f64) * 100.0;

    assert_ne!(index.header.flags & MOLDPAK_FLAG_INDEXED, 0);
    assert_ne!(index.header.flags & MOLDPAK_FLAG_WORLD_PHYSICS_NAV, 0);
    assert!(
        index_pct < 5.0,
        "header + index must stay < 5% of archive size (got {index_pct:.2}%)"
    );

    println!(
        "[1] Header + index fetch: {} bytes ({:.2}% of pack) across {} HTTP Range requests | assets={}, scenes={}, world_physics_nav={}",
        idx_stats.bytes_transferred,
        index_pct,
        idx_stats.request_count,
        index.assets.len(),
        index.scenes.len(),
        index.world_physics_nav(),
    );

    // 2. Lazily stream ONLY the trailing WorldPhysicsNav section (TrimeshBvh + NavMesh).
    let world_metrics = Arc::new(Mutex::new(HttpRangeMetrics::default()));
    let mut world_source =
        SimulatedHttpRangeSource::new(Arc::clone(&archive), Arc::clone(&world_metrics));
    let world_data = MoldPack::load_world_data_from_source(&mut world_source)?;
    let world_stats = world_metrics.lock().unwrap().clone();
    let bvh = &world_data.trimesh_bvhs["zone_0_0"];
    let navmesh = &world_data.navmeshes["ruin_valley_nav"];

    println!(
        "[2] WorldPhysicsNav fetch: {} bytes across {} Range requests | TrimeshBvh={} tris, NavMesh={} polys ({} portals)",
        world_stats.bytes_transferred,
        world_stats.request_count,
        bvh.triangle_count(),
        navmesh.polys.len(),
        navmesh.portals.len(),
    );

    // 3. Open WorldStreamer over HTTP Range and stream around the player camera.
    let stream_metrics = Arc::new(Mutex::new(HttpRangeMetrics::default()));
    let streamer_source =
        SimulatedHttpRangeSource::new(Arc::clone(&archive), Arc::clone(&stream_metrics));
    let mut streamer = WorldStreamer::from_source(streamer_source)?;
    streamer.set_lod_thresholds(vec![12.0, 30.0]);

    let camera_pos = [8.0, 7.0, 2.5];
    let delta = streamer.update_camera(camera_pos, 14.0, 22.0)?;
    let stream_stats = stream_metrics.lock().unwrap().clone();
    let streamed_pct = (stream_stats.bytes_transferred as f64 / total_bytes as f64) * 100.0;

    assert!(
        streamer.loaded_asset("far_monolith").is_none(),
        "distant far_monolith must remain unloaded on server"
    );
    assert!(
        stream_stats.bytes_transferred < total_bytes,
        "partial streaming must transfer strictly fewer bytes than full archive"
    );

    println!(
        "[3] Camera stream @ {:?}: loaded={:?}, active_assets={}, transferred={} / {} bytes ({:.1}%, {} Range requests)",
        camera_pos,
        delta.loaded,
        delta.active_asset_count,
        stream_stats.bytes_transferred,
        total_bytes,
        streamed_pct,
        stream_stats.request_count,
    );

    // 4. Frustum culling & dirty-tracked GPU instance batching across 3 frames.
    let frustum = Frustum::from_view_proj(ortho_view_proj(camera_pos[0], camera_pos[1], 16.0));
    let visible_count = streamer.visible_instances(&frustum).len();
    let batches_f1 = streamer.build_instance_batches(&frustum, camera_pos);
    let batches_f2 = streamer.build_instance_batches(&frustum, camera_pos);
    let batches_f3 =
        streamer.build_instance_batches(&frustum, [camera_pos[0], camera_pos[1], 24.0]);

    let dirty_f1 = batches_f1.iter().filter(|b| b.dirty).count();
    let dirty_f2 = batches_f2.iter().filter(|b| b.dirty).count();
    let dirty_f3 = batches_f3.iter().filter(|b| b.dirty).count();
    assert!(dirty_f1 > 0 && dirty_f2 == 0 && dirty_f3 > 0);

    println!(
        "[4] Frustum + instance batching: visible_instances={}, batches={} | dirty count frame1={}, frame2={} (idle), frame3={} (LOD shift)",
        visible_count,
        batches_f1.len(),
        dirty_f1,
        dirty_f2,
        dirty_f3,
    );
    for b in &batches_f1 {
        println!(
            "    batch asset={:<16} lod={} instances={} gen={} dirty={}",
            b.asset_name,
            b.lod_index,
            b.transforms.len(),
            b.generation,
            b.dirty,
        );
    }

    // 5. Zero-allocation per-tile terrain height query.
    let sample = streamer
        .sample_terrain_ref(8.5, 6.25)
        .expect("camera zone terrain tile must be indexed");
    println!(
        "[5] Zero-alloc terrain sample @ (8.50, 6.25): z={:.4} normal=[{:.3}, {:.3}, {:.3}] tile={}",
        sample.height, sample.normal[0], sample.normal[1], sample.normal[2], sample.tile_name,
    );

    // 6. Zero-allocation TrimeshBvh raycast & capsule sweep.
    let ray_hit = bvh
        .raycast([8.5, 6.25, 10.0], [0.0, 0.0, -1.0], 20.0)
        .expect("downward ray must hit terrain BVH");
    let capsule_hit = bvh
        .sweep_capsule([8.5, 6.25, 4.0], [8.5, 6.25, 5.2], 0.35, [0.0, 0.0, -6.0])
        .expect("character capsule sweep must land on terrain BVH");
    println!(
        "[6] TrimeshBvh queries: raycast z={:.4} (t={:.4}, tri={}) | capsule_sweep contact_z={:.4} (t={:.4})",
        ray_hit.position[2],
        ray_hit.t,
        ray_hit.triangle_index,
        capsule_hit.contact_point[2],
        capsule_hit.t,
    );

    // 7. Zero-allocation NavMesh A* + funnel pathfinding across chunk portal and doorway gap.
    let mut scratch = NavPathScratch::with_capacity(navmesh.polys.len());
    let start = [1.0, 1.0, terrain_height(1.0, 1.0)];
    let goal = [18.5, 9.5, terrain_height(18.5, 9.5)];
    let waypoints = navmesh
        .find_path_into(start, goal, &mut scratch)
        .expect("funnel path must route through doorway gap across chunk portal");
    assert!(waypoints.len() >= 3);
    println!(
        "[7] Zero-alloc NavMesh path ({} waypoints): start={:?} -> goal={:?}",
        waypoints.len(),
        waypoints[0],
        waypoints[waypoints.len() - 1],
    );
    for (i, w) in waypoints.iter().enumerate() {
        println!("    wp[{i}] = [{:.2}, {:.2}, {:.2}]", w[0], w[1], w[2]);
    }

    println!(
        "=== Summary: ALL runtime range-streaming, culling, physics, and nav checks PASSED ==="
    );
    Ok(())
}
