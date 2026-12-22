use mesh_model::world_compiler::{
    HlodOptions, ImpostorOptions, NavMeshBakeOptions, bake_chunk_hlod, bake_navmesh,
    bake_octahedral_impostor, bake_trimesh_bvh,
};
use mesh_model::*;
use mold_runtime::{Frame, NavPathScratch, stitch_navmesh_chunks};
use std::collections::BTreeMap;

fn box_at(size: [f32; 3], center: [f32; 3]) -> PolyMesh {
    let mut m = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size }),
        )
        .unwrap(),
    )
    .unwrap();
    for p in m.vertices.values_mut() {
        p[0] += center[0];
        p[1] += center[1];
        p[2] += center[2];
    }
    m
}

fn merge_meshes(parts: &[&PolyMesh]) -> PolyMesh {
    let mut out = PolyMesh::default();
    for part in parts {
        let mut vmap = BTreeMap::new();
        for (&vid, &p) in &part.vertices {
            let nv = VertexId(out.next_id);
            out.next_id += 1;
            out.vertices.insert(nv, p);
            vmap.insert(vid, nv);
        }
        for f in part.faces.values() {
            let fid = FaceId(out.next_id);
            out.next_id += 1;
            let mut nf = f.clone();
            nf.vertices = f.vertices.iter().map(|v| vmap[v]).collect();
            out.faces.insert(fid, nf);
        }
    }
    out
}

/// Build a sloped ramp + steep cliff mesh in Z-up:
/// - Flat lower terrace `x in [0, 4], y in [0, 6], z = 0`
/// - Gentle walkable ramp (20 deg) `x in [4, 8], y in [0, 6], z: 0 -> 1.45`
/// - Steep unwalkable cliff (70 deg) `x in [8, 9], y in [0, 6], z: 1.45 -> 4.2`
fn sloped_terrain_with_cliff() -> PolyMesh {
    let mut m = PolyMesh::default();
    let mut add_v = |p: [f32; 3]| -> VertexId {
        let id = VertexId(m.next_id);
        m.next_id += 1;
        m.vertices.insert(id, p);
        id
    };
    let xs = [0.0f32, 4.0, 8.0, 9.0, 12.0];
    let zs = [0.0f32, 0.0, 1.45, 4.20, 4.20];
    let ny = 4usize;
    let mut grid = Vec::new();
    for iy in 0..=ny {
        let y = iy as f32 * 1.5;
        let mut row = Vec::new();
        for i in 0..xs.len() {
            row.push(add_v([xs[i], y, zs[i]]));
        }
        grid.push(row);
    }
    for iy in 0..ny {
        for ix in 0..xs.len() - 1 {
            let v0 = grid[iy][ix];
            let v1 = grid[iy][ix + 1];
            let v2 = grid[iy + 1][ix + 1];
            let v3 = grid[iy + 1][ix];
            let f1 = FaceId(m.next_id);
            m.next_id += 1;
            m.faces.insert(
                f1,
                PolyFace {
                    quad_diagonal: None,
                    shading: FaceShading::Flat,
                    vertices: vec![v0, v1, v2],
                    corner_uvs: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]],
                    material: 0,
                    hole_starts: Vec::new(),
                    hole_names: Vec::new(),
                },
            );
            let f2 = FaceId(m.next_id);
            m.next_id += 1;
            m.faces.insert(
                f2,
                PolyFace {
                    quad_diagonal: None,
                    shading: FaceShading::Flat,
                    vertices: vec![v0, v2, v3],
                    corner_uvs: vec![[0.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                    material: 0,
                    hole_starts: Vec::new(),
                    hole_names: Vec::new(),
                },
            );
        }
    }
    m
}

#[test]
fn bake_navmesh_routes_through_doorway_and_rejects_steep_cliff() {
    // 1. Ruins with central dividing wall at x = 0 and a doorway opening at y in [-1.5, 1.5], z in [0, 2.5].
    let floor = box_at([12.0, 10.0, 0.4], [0.0, 0.0, -0.2]);
    let south_wall = box_at([0.8, 3.5, 3.6], [0.0, -3.25, 1.8]);
    let north_wall = box_at([0.8, 3.5, 3.6], [0.0, 3.25, 1.8]);
    let lintel = box_at([0.8, 3.0, 1.1], [0.0, 0.0, 3.05]); // clearance = 2.50 > agent_height 1.8
    let ruins = merge_meshes(&[&floor, &south_wall, &north_wall, &lintel]);

    let opts = NavMeshBakeOptions {
        cell_size: 0.25,
        cell_height: 0.1,
        agent_height: 1.8,
        agent_radius: 0.35,
        max_climb: 0.45,
        max_slope_deg: 45.0,
        min_region_area: 2,
        max_verts_per_poly: 6,
        chunk_id: 0,
    };
    let nav = bake_navmesh(&ruins, &opts).expect("bake_navmesh on ruins must succeed");
    assert!(!nav.polys.is_empty());
    assert!(
        nav.polys.iter().all(|p| p.vertices.len() <= 6),
        "every baked NavPoly must respect max_verts_per_poly=6"
    );

    let mut scratch = NavPathScratch::with_capacity(nav.polys.len());
    // Route from southwest room corner (-4.5, -3.8) to northeast corner (+4.5, +3.8) -> MUST detour through doorway!
    let path = nav
        .find_path([-4.5, -3.8, 0.0], [4.5, 3.8, 0.0], &mut scratch)
        .expect("path must route through the doorway opening");
    assert!(
        path.len() >= 3,
        "expected funnel waypoints detouring through doorway: {path:?}"
    );

    // Verify every segment crossing x = 0 passes strictly through the doorway opening `y in [-1.5, 1.5]`.
    let mut crossed_doorway = false;
    for win in path.windows(2) {
        let a = win[0];
        let b = win[1];
        if (a[0] <= 0.0 && b[0] >= 0.0) || (a[0] >= 0.0 && b[0] <= 0.0) {
            let t = if (b[0] - a[0]).abs() > 1e-6 {
                (0.0 - a[0]) / (b[0] - a[0])
            } else {
                0.5
            };
            let y_cross = a[1] + t * (b[1] - a[1]);
            assert!(
                y_cross.abs() < 1.35,
                "path crossed wall x=0 at y={y_cross:.3}, outside doorway [-1.5, 1.5]! path={path:?}"
            );
            crossed_doorway = true;
        }
    }
    assert!(
        crossed_doorway,
        "path must cross x=0 through the doorway: {path:?}"
    );

    // 2. Sloped terrain with gentle 20 deg ramp + steep 70 deg cliff:
    //    - Agent CAN walk from lower terrace (x=1.5) up gentle ramp (x=6.5).
    //    - Agent CANNOT walk from lower terrace (x=1.5) up steep cliff to high plateau (x=10.5)!
    let terrain = sloped_terrain_with_cliff();
    let t_nav = bake_navmesh(
        &terrain,
        &NavMeshBakeOptions {
            cell_size: 0.3,
            agent_radius: 0.25,
            max_slope_deg: 45.0,
            ..NavMeshBakeOptions::default()
        },
    )
    .expect("bake_navmesh on terrain+cliff must succeed");

    let ramp_path = t_nav
        .find_path([1.5, 3.0, 0.0], [7.2, 3.0, 1.2], &mut scratch)
        .expect("gentle 20 deg ramp must be walkable");
    assert!(ramp_path.last().unwrap()[2] > 0.7);

    let cliff_path = t_nav.find_path([1.5, 3.0, 0.0], [10.8, 3.0, 4.2], &mut scratch);
    assert!(
        cliff_path.is_none(),
        "steep 70 deg cliff must disconnect lower terrace from upper plateau, got {cliff_path:?}"
    );

    // 3. Adjacent baked chunks stitch seamlessly across chunk borders!
    let chunk_a = bake_navmesh(
        &box_at([4.0, 4.0, 0.4], [2.0, 2.0, -0.2]),
        &NavMeshBakeOptions {
            cell_size: 0.5,
            agent_radius: 0.25,
            chunk_id: 0,
            ..NavMeshBakeOptions::default()
        },
    )
    .unwrap();
    let chunk_b = bake_navmesh(
        &box_at([4.0, 4.0, 0.4], [6.0, 2.0, -0.2]),
        &NavMeshBakeOptions {
            cell_size: 0.5,
            agent_radius: 0.25,
            chunk_id: 1,
            ..NavMeshBakeOptions::default()
        },
    )
    .unwrap();
    let stitched = stitch_navmesh_chunks(&[&chunk_a, &chunk_b], 0.05).unwrap();
    assert!(!stitched.portals.is_empty());
    let cross_chunk = stitched
        .find_path([0.5, 2.0, 0.0], [7.5, 2.0, 0.0], &mut scratch)
        .expect("path must traverse stitched baked chunk border");
    assert!((cross_chunk[0][0] - 0.5).abs() < 0.2);
    assert!((cross_chunk.last().unwrap()[0] - 7.5).abs() < 0.2);
}

#[test]
fn bake_trimesh_bvh_chunk_hlod_and_octahedral_impostor() {
    // 1. bake_trimesh_bvh on a cylinder + raycast/capsule verification.
    let cyl = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Cylinder {
                radius: 2.0,
                height: 4.0,
                segments: 24,
            }),
        )
        .unwrap(),
    )
    .unwrap();
    let bvh = bake_trimesh_bvh(&cyl).expect("bake_trimesh_bvh must succeed");
    assert!(bvh.triangle_count() >= 48);
    let hit = bvh
        .raycast([0.0, 0.0, 5.0], [0.0, 0.0, -1.0], 10.0)
        .expect("ray must hit cylinder top cap");
    assert!((hit.position[2] - 2.0).abs() < 1e-4);

    // 2. bake_chunk_hlod merges 4 high-segment cylinders and simplifies via QEM!
    let frames = [
        Frame {
            translation: [-3.0, -3.0, 0.0],
            ..Frame::default()
        },
        Frame {
            translation: [3.0, -3.0, 0.0],
            ..Frame::default()
        },
        Frame {
            translation: [3.0, 3.0, 0.0],
            ..Frame::default()
        },
        Frame {
            translation: [-3.0, 3.0, 0.0],
            ..Frame::default()
        },
    ];
    let insts: Vec<(&PolyMesh, Frame)> = frames.into_iter().map(|f| (&cyl, f)).collect();
    let input_tris = cyl
        .faces
        .values()
        .map(|f| f.vertices.len().saturating_sub(2))
        .sum::<usize>()
        * insts.len();
    let hlod = bake_chunk_hlod(
        &insts,
        &HlodOptions {
            target_triangles: 80,
            weld_epsilon: 1e-4,
        },
    )
    .expect("bake_chunk_hlod must succeed");
    assert!(
        hlod.faces.len() < input_tris / 2 && hlod.faces.len() >= 16,
        "HLOD should reduce {} tris to ~80, got {}",
        input_tris,
        hlod.faces.len()
    );

    // 3. bake_octahedral_impostor generates deterministic RGBA albedo + world-normal atlas + billboard.
    let imp_opts = ImpostorOptions {
        grid_size: 4,
        tile_size: 24,
        hemisphere: true,
        base_color: [0.8, 0.6, 0.4],
    };
    let imp1 = bake_octahedral_impostor(&cyl, &imp_opts).expect("impostor bake must succeed");
    let imp2 = bake_octahedral_impostor(&cyl, &imp_opts).unwrap();
    assert_eq!(imp1.atlas_width, 96);
    assert_eq!(imp1.atlas_height, 96);
    assert_eq!(imp1.albedo_rgba.len(), 96 * 96 * 4);
    assert_eq!(imp1.normal_rgba.len(), 96 * 96 * 4);
    assert_eq!(
        imp1.albedo_rgba, imp2.albedo_rgba,
        "impostor bake must be bit-exact deterministic"
    );
    assert_eq!(imp1.normal_rgba, imp2.normal_rgba);

    // Verify non-trivial pixel coverage across octahedral views and valid billboard quad.
    let covered_pixels = imp1
        .albedo_rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[3] == 255)
        .count();
    assert!(
        covered_pixels > (96 * 96) / 6,
        "expected substantial octahedral tile coverage, got {covered_pixels} pixels"
    );
    assert_eq!(imp1.billboard_mesh.faces.len(), 1);
    assert_eq!(imp1.billboard_mesh.vertices.len(), 4);
}
