use mesh_model::moldpack::{
    MOLDPAK_FLAG_COMPRESSED_TEXTURES, MOLDPAK_FLAG_INDEXED, MOLDPAK_FLAG_WORLD_PHYSICS_NAV,
    MoldPack,
};
use mesh_model::world_compiler::{NavMeshBakeOptions, bake_navmesh};
use mesh_world::{
    CompiledTerrainField, RoadSplineKind, RoadSplineSpec, TerrainSpec, ZoneManifest, ZonePoiSpec,
    ZoneValidationSpec, compile_terrain, compile_zone,
};
use mold_runtime::NavPathScratch;
use std::collections::BTreeMap;

fn hilly_ridge_spec() -> TerrainSpec {
    TerrainSpec {
        seed: 202604,
        world_size: [36.0, 36.0],
        origin: [0.0, 0.0, 0.0],
        grid_resolution: [48, 48],
        max_height: 12.0,
        base_elevation: 0.0,
        ridge_weight: 0.65,
        chunk_grid: [2, 2],
        cliff_slope_deg: 32.0,
        splatmap_resolution: 64,
        ..TerrainSpec::default()
    }
}

fn winding_pass_road() -> RoadSplineSpec {
    RoadSplineSpec {
        name: "highland_pass".to_owned(),
        kind: RoadSplineKind::Road,
        control_points: vec![[-14.0, -12.0], [-4.0, -3.0], [5.0, 4.0], [14.0, 12.0]],
        width: 3.8,
        bank_falloff: 2.8,
        max_grade_deg: 16.0,
        cut_offset: -0.1,
        samples_per_segment: 16,
    }
}

#[test]
fn terrain_compilation_is_bit_exact_deterministic_and_chunks_are_crack_free() {
    let spec = hilly_ridge_spec();
    let roads = vec![winding_pass_road()];

    let out_a = compile_terrain(&spec, &roads).expect("compile terrain A");
    let out_b = compile_terrain(&spec, &roads).expect("compile terrain B");

    assert_eq!(out_a.metrics, out_b.metrics);
    assert_eq!(out_a.splatmap_rgba, out_b.splatmap_rgba);
    assert_eq!(out_a.splatmap_png, out_b.splatmap_png);
    assert_eq!(out_a.road_polylines, out_b.road_polylines);
    assert_eq!(out_a.merged_mesh, out_b.merged_mesh);
    assert_eq!(out_a.chunks.len(), 4);
    for (ca, cb) in out_a.chunks.iter().zip(&out_b.chunks) {
        assert_eq!(ca.chunk_coord, cb.chunk_coord);
        assert_eq!(ca.name, cb.name);
        assert_eq!(ca.mesh, cb.mesh);
    }

    // Verify chunk triangle counts sum cleanly to merged terrain triangles.
    let chunk_tri_sum: usize = out_a.chunks.iter().map(|c| c.triangle_count).sum();
    assert_eq!(chunk_tri_sum, out_a.merged_mesh.faces.len());
    assert_eq!(chunk_tri_sum, 48 * 48 * 2);

    // Verify crack-free seam between chunk (0,0) right boundary and chunk (1,0) left boundary.
    let c00 = out_a
        .chunks
        .iter()
        .find(|c| c.chunk_coord == [0, 0])
        .expect("chunk 0,0");
    let c10 = out_a
        .chunks
        .iter()
        .find(|c| c.chunk_coord == [1, 0])
        .expect("chunk 1,0");
    let seam_x = c00.bounds_max[0];
    assert!((c10.bounds_min[0] - seam_x).abs() < 1e-5);

    let mut seam_left: BTreeMap<i32, f32> = BTreeMap::new();
    for p in c00.mesh.vertices.values() {
        if (p[0] - seam_x).abs() < 1e-4 {
            seam_left.insert((p[1] * 1000.0).round() as i32, p[2]);
        }
    }
    let mut seam_right: BTreeMap<i32, f32> = BTreeMap::new();
    for p in c10.mesh.vertices.values() {
        if (p[0] - seam_x).abs() < 1e-4 {
            seam_right.insert((p[1] * 1000.0).round() as i32, p[2]);
        }
    }
    assert_eq!(seam_left.len(), 25, "expected 25 shared boundary vertices");
    assert_eq!(
        seam_left, seam_right,
        "adjacent terrain chunks must share bit-exact boundary heights"
    );

    // Verify valid PNG header + IHDR RGBA8 dimensions and normalized RGBA splat weights.
    assert!(
        out_a
            .splatmap_png
            .starts_with(&[137, 80, 78, 71, 13, 10, 26, 10])
    );
    assert_eq!(&out_a.splatmap_png[12..16], b"IHDR");
    let w = u32::from_be_bytes(out_a.splatmap_png[16..20].try_into().unwrap());
    let h = u32::from_be_bytes(out_a.splatmap_png[20..24].try_into().unwrap());
    assert_eq!((w, h), (64, 64));
    assert_eq!(out_a.splatmap_png[24], 8); // 8-bit
    assert_eq!(out_a.splatmap_png[25], 6); // RGBA
    for px in out_a.splatmap_rgba.as_chunks::<4>().0 {
        let sum: u32 = px.iter().map(|&c| u32::from(c)).sum();
        assert_eq!(sum, 255, "splatmap RGBA channels must sum to 255");
    }
}

#[test]
fn carved_road_stays_walkable_and_enables_navmesh_pathfinding_across_hilly_ridged_terrain() {
    let spec = hilly_ridge_spec();
    let road = winding_pass_road();
    let compiled = compile_terrain(&spec, &[road]).expect("compile hilly road terrain");

    assert!(
        compiled.metrics.road_face_count > 40,
        "expected carved roadbed triangles (got {})",
        compiled.metrics.road_face_count
    );
    assert!(
        compiled.metrics.max_road_slope_deg <= 17.5,
        "expected grade-clamped road slope <= 17.5 deg, got {}",
        compiled.metrics.max_road_slope_deg
    );

    let nav = bake_navmesh(
        &compiled.merged_mesh,
        &NavMeshBakeOptions {
            cell_size: 0.6,
            cell_height: 0.2,
            agent_height: 1.8,
            agent_radius: 0.35,
            max_climb: 0.65,
            max_slope_deg: 42.0,
            min_region_area: 2,
            max_verts_per_poly: 6,
            chunk_id: 0,
        },
    )
    .expect("bake navmesh on compiled terrain");
    assert!(
        nav.polys.len() > 20,
        "expected walkable navmesh polygons (got {})",
        nav.polys.len()
    );

    let start = *compiled.road_polylines[0].first().expect("road start");
    let end = *compiled.road_polylines[0].last().expect("road end");
    let mut scratch = NavPathScratch::default();
    let path = nav
        .find_path_into(start, end, &mut scratch)
        .expect("NavMesh must find walkable path along carved road across hilly terrain");
    assert!(
        path.len() >= 2,
        "expected multi-waypoint path along carved road (got {} pts)",
        path.len()
    );
    println!(
        "Terrain+Road NavMesh: chunks={}, tris={}, cliffs={}, road_tris={}, max_road_slope={:.2}deg, nav_polys={}, path_waypoints={}",
        compiled.metrics.chunk_count,
        compiled.metrics.total_triangles,
        compiled.metrics.cliff_face_count,
        compiled.metrics.road_face_count,
        compiled.metrics.max_road_slope_deg,
        nav.polys.len(),
        path.len()
    );
}

#[test]
fn splatmap_cliff_rock_and_road_cobble_channels_match_surface_geometry() {
    let spec = hilly_ridge_spec();
    let roads = vec![winding_pass_road()];
    let compiled = compile_terrain(&spec, &roads).expect("compile terrain");
    let field = CompiledTerrainField::build(&spec, &roads).expect("field");

    // Steep ridged terrain must produce triplanar cliff-rock faces (material slot 1).
    assert!(
        compiled.metrics.cliff_face_count > 0,
        "expected triplanar cliff-rock faces on steep ridged terrain"
    );
    let slot1_faces = compiled
        .merged_mesh
        .faces
        .values()
        .filter(|f| f.material == 1)
        .count();
    assert_eq!(slot1_faces, compiled.metrics.cliff_face_count);

    let res = compiled.splatmap_resolution as usize;
    let x0 = f64::from(spec.origin[0]) - 0.5 * f64::from(spec.world_size[0]);
    let y0 = f64::from(spec.origin[1]) - 0.5 * f64::from(spec.world_size[1]);

    let mut steep_cliff_pixels = 0usize;
    let mut road_cobble_pixels = 0usize;
    let mut gentle_grass_pixels = 0usize;

    for py in 0..res {
        let v = (py as f64 + 0.5) / (res as f64);
        let wy = y0 + v * f64::from(spec.world_size[1]);
        for px in 0..res {
            let u = (px as f64 + 0.5) / (res as f64);
            let wx = x0 + u * f64::from(spec.world_size[0]);
            let base = (py * res + px) * 4;
            let [r, g, b, a] = [
                compiled.splatmap_rgba[base],
                compiled.splatmap_rgba[base + 1],
                compiled.splatmap_rgba[base + 2],
                compiled.splatmap_rgba[base + 3],
            ];
            let slope = field.eval_slope_deg(wx, wy);
            let (_, cobble, _) = field.eval_height_and_road(wx, wy);

            if cobble >= 0.9 {
                assert!(
                    a >= 180,
                    "roadbed pixel ({px},{py}) expected high road_cobble A >= 180, got [{r},{g},{b},{a}]"
                );
                road_cobble_pixels += 1;
            } else if slope >= f64::from(spec.cliff_slope_deg) + 4.0 && cobble < 0.05 {
                assert!(
                    b >= 150 && b > r,
                    "steep cliff pixel ({px},{py}, slope={slope:.1}deg) expected dominant cliff_rock B, got [{r},{g},{b},{a}]"
                );
                steep_cliff_pixels += 1;
            } else if slope < 12.0 && cobble < 0.01 && r > b && r > a {
                gentle_grass_pixels += 1;
            }
        }
    }

    assert!(
        road_cobble_pixels > 100,
        "expected > 100 road cobble splat pixels (got {road_cobble_pixels})"
    );
    assert!(
        steep_cliff_pixels > 20,
        "expected > 20 steep cliff_rock splat pixels (got {steep_cliff_pixels})"
    );
    assert!(
        gentle_grass_pixels > 100,
        "expected > 100 gentle grass splat pixels (got {gentle_grass_pixels})"
    );
}

#[test]
fn compile_zone_with_heightfield_terrain_and_roads_roundtrips_moldpack_and_passes_validation() {
    let spec = hilly_ridge_spec();
    let road = winding_pass_road();
    let field = CompiledTerrainField::build(&spec, std::slice::from_ref(&road)).unwrap();
    let poly = field.road_polylines_f32().pop().unwrap();
    let start = *poly.first().unwrap();
    let end = *poly.last().unwrap();

    let manifest = ZoneManifest {
        name: "crag_pass_zone".to_owned(),
        seed: 202604,
        heightfield_terrain: Some(spec),
        road_splines: vec![road],
        compress_textures_ktx2: true,
        hlod: None,
        impostor: None,
        navmesh: NavMeshBakeOptions {
            cell_size: 0.6,
            cell_height: 0.2,
            agent_height: 1.8,
            agent_radius: 0.35,
            max_climb: 0.65,
            max_slope_deg: 44.0,
            min_region_area: 2,
            max_verts_per_poly: 6,
            chunk_id: 0,
        },
        validation: ZoneValidationSpec {
            entry_anchor: start,
            points_of_interest: vec![ZonePoiSpec {
                name: "north_pass_gate".to_owned(),
                kind: "portal".to_owned(),
                position: end,
                require_reachable: true,
            }],
            sightlines: Vec::new(),
        },
        ..ZoneManifest::default()
    };

    // Verify JSON serde roundtrip of ZoneManifest with heightfield_terrain + road_splines.
    let manifest_json = serde_json::to_string(&manifest).expect("serialize ZoneManifest");
    let parsed: ZoneManifest =
        serde_json::from_str(&manifest_json).expect("deserialize ZoneManifest");
    assert_eq!(parsed, manifest);

    // Verify backward compatibility: legacy ZoneManifest JSON omitting new fields deserializes cleanly.
    let legacy_json = r#"{"name":"legacy_zone","seed":7}"#;
    let legacy: ZoneManifest =
        serde_json::from_str(legacy_json).expect("legacy ZoneManifest JSON must deserialize");
    assert!(legacy.heightfield_terrain.is_none());
    assert!(legacy.road_splines.is_empty());

    let compiled = compile_zone(&manifest).expect("compile_zone with heightfield terrain");
    assert!(
        compiled.report.validation.passed,
        "Stage-A validation failed: {:?}",
        compiled.report.validation.errors
    );
    assert_eq!(compiled.report.terrain_chunk_count, 4);
    assert_eq!(compiled.report.terrain_road_count, 1);
    assert!(compiled.report.terrain_cliff_faces > 0);
    assert!(compiled.report.terrain_max_road_slope_deg <= 17.5);
    assert_eq!(compiled.report.terrain_splatmap_resolution, Some(64));
    assert!(compiled.report.terrain_splatmap_bytes > 0);

    // Verify MOLDPAK1 roundtrip, embedded splatmap PNG, chunk assets, and KTX2 compression.
    let expected_flags =
        MOLDPAK_FLAG_INDEXED | MOLDPAK_FLAG_WORLD_PHYSICS_NAV | MOLDPAK_FLAG_COMPRESSED_TEXTURES;
    assert_eq!(compiled.report.pack_flags & expected_flags, expected_flags);

    let decoded = MoldPack::from_bytes(&compiled.pack_bytes).expect("decode MOLDPAK1 bytes");
    let chunk_assets: Vec<_> = decoded
        .assets
        .iter()
        .filter(|a| a.name.starts_with("crag_pass_zone_terrain_chunk_"))
        .collect();
    assert_eq!(
        chunk_assets.len(),
        4,
        "expected 4 terrain chunk assets in MOLDPAK1"
    );

    let splat_uri = "crag_pass_zone_terrain_splatmap.png";
    let has_splat_png = decoded
        .assets
        .iter()
        .flat_map(|a| a.textures.iter())
        .any(|t| t.uri == splat_uri && t.png_bytes.starts_with(&[137, 80, 78, 71]));
    assert!(
        has_splat_png,
        "expected embedded {splat_uri} inside MOLDPAK1"
    );

    let has_splat_ktx2 = compiled
        .compressed_textures
        .iter()
        .any(|t| t.uri == splat_uri && t.width == 64 && t.height == 64);
    assert!(
        has_splat_ktx2,
        "expected KTX2-compressed {splat_uri} confirming valid PNG decoding"
    );

    // Verify TrimeshBvh raycast hits the carved road height accurately.
    let bvh = &compiled.world_data.trimesh_bvhs["crag_pass_zone"];
    let mid = poly[poly.len() / 2];
    let hit = bvh
        .raycast([mid[0], mid[1], mid[2] + 20.0], [0.0, 0.0, -1.0], 40.0)
        .expect("BVH raycast on carved road");
    assert!(
        (hit.position[2] - mid[2]).abs() < 0.25,
        "expected BVH hit near carved road z={:.2}, got {:.2}",
        mid[2],
        hit.position[2]
    );
}
