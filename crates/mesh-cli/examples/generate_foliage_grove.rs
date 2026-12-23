#![forbid(unsafe_code)]
//! Deterministic showcase generator for `docs/showcase/foliage_grove.png` (`512x512`).
//!
//! Composes a sunlit highland grove using `mesh_model::game::generate_foliage` (all 5 species:
//! `GnarledOak`, `PineTree`, `Deadwood`, `Shrub`, `GrassClump` with procedural alpha-cutout
//! leaf atlases + tangent normals) and `mesh_world::scatter_foliage_instances` around a curved
//! dirt footpath exclusion corridor.

use mesh_model::game::export::{EmbeddedTextures, Material};
use mesh_model::game::{FoliageAsset, FoliageParams, FoliageSpecies, generate_foliage};
use mesh_model::{FaceShading, PolyMesh, add_face, add_vertex, rebuild_edges_with_boundary};
use mesh_render::{
    CameraOverride, CameraView, OverlayFlags, RenderOptions, RenderOverlayData, ShadingMode,
    render_materials_from_pbr, render_png,
};
use mesh_world::{
    FoliageBiomeLayer, FoliageExclusionZone, FoliageScatterSpec, scatter_foliage_instances,
};
use std::collections::BTreeMap;
use std::path::Path;

fn sample_grove_terrain(x: f32, y: f32) -> (f32, [f32; 3]) {
    let z = 0.28 * (x * 0.16).sin() * (y * 0.14).cos() + 0.14 * (y * 0.12).sin();
    let dz_dx = 0.28 * 0.16 * (x * 0.16).cos() * (y * 0.14).cos();
    let dz_dy = -0.28 * 0.14 * (x * 0.16).sin() * (y * 0.14).sin() + 0.14 * 0.12 * (y * 0.12).cos();
    let len = (dz_dx * dz_dx + dz_dy * dz_dy + 1.0).sqrt();
    (z, [-dz_dx / len, -dz_dy / len, 1.0 / len])
}

fn append_ground_mesh(
    dst: &mut PolyMesh,
    half: f32,
    steps: usize,
    turf_slot: u32,
    trail_slot: u32,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut grid = Vec::with_capacity((steps + 1) * (steps + 1));
    for iy in 0..=steps {
        let ty = (iy as f32) / (steps as f32);
        let y = -half + ty * 2.0 * half;
        for ix in 0..=steps {
            let tx = (ix as f32) / (steps as f32);
            let x = -half + tx * 2.0 * half;
            let (z, _) = sample_grove_terrain(x, y);
            grid.push(add_vertex(dst, [x, y, z])?);
        }
    }
    let trail = FoliageExclusionZone::PolylineCorridor {
        points: vec![[-11.0, -7.5], [-3.0, -2.5], [2.5, 1.0], [10.0, 7.0]],
        half_width: 1.55,
    };
    let stride = steps + 1;
    for iy in 0..steps {
        for ix in 0..steps {
            let v00 = grid[iy * stride + ix];
            let v10 = grid[iy * stride + ix + 1];
            let v11 = grid[(iy + 1) * stride + ix + 1];
            let v01 = grid[(iy + 1) * stride + ix];
            let cx = -half + ((ix as f32) + 0.5) / (steps as f32) * 2.0 * half;
            let cy = -half + ((iy as f32) + 0.5) / (steps as f32) * 2.0 * half;
            let mat = if mesh_world::point_in_exclusion_zone([cx, cy], &trail) {
                trail_slot
            } else {
                turf_slot
            };
            let f1 = add_face(
                dst,
                vec![v00, v10, v11],
                vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]],
                mat,
            )?;
            if let Some(f) = dst.faces.get_mut(&f1) {
                f.shading = FaceShading::Smooth;
            }
            let f2 = add_face(
                dst,
                vec![v00, v11, v01],
                vec![[0.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                mat,
            )?;
            if let Some(f) = dst.faces.get_mut(&f2) {
                f.shading = FaceShading::Smooth;
            }
        }
    }
    Ok(())
}

fn append_foliage_instance(
    dst: &mut PolyMesh,
    asset: &FoliageAsset,
    pos: [f32; 3],
    yaw_deg: f32,
    scale: f32,
    slot_base: u32,
) -> Result<(), Box<dyn std::error::Error>> {
    let (sy, cy) = yaw_deg.to_radians().sin_cos();
    let mut vmap = BTreeMap::new();
    for (&vid, &p) in &asset.mesh.vertices {
        let sx = p[0] * scale;
        let s_y = p[1] * scale;
        let sz = p[2] * scale;
        let rx = sx * cy - s_y * sy + pos[0];
        let ry = sx * sy + s_y * cy + pos[1];
        let rz = sz + pos[2];
        vmap.insert(vid, add_vertex(dst, [rx, ry, rz])?);
    }
    for face in asset.mesh.faces.values() {
        let verts: Vec<_> = face.vertices.iter().map(|v| vmap[v]).collect();
        let uvs = face.corner_uvs.clone();
        let fid = add_face(dst, verts, uvs, slot_base + face.material)?;
        if let Some(f) = dst.faces.get_mut(&fid) {
            f.shading = face.shading;
        }
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out_dir = Path::new("docs/showcase");
    std::fs::create_dir_all(out_dir)?;

    let oak = generate_foliage(&FoliageParams::for_species(FoliageSpecies::GnarledOak, 101))?;
    let pine = generate_foliage(&FoliageParams::for_species(FoliageSpecies::PineTree, 202))?;
    let deadwood = generate_foliage(&FoliageParams::for_species(FoliageSpecies::Deadwood, 303))?;
    let shrub = generate_foliage(&FoliageParams::for_species(FoliageSpecies::Shrub, 404))?;
    let grass = generate_foliage(&FoliageParams::for_species(FoliageSpecies::GrassClump, 505))?;

    let species_assets: [(FoliageSpecies, &FoliageAsset, u32); 5] = [
        (FoliageSpecies::GnarledOak, &oak, 10),
        (FoliageSpecies::PineTree, &pine, 20),
        (FoliageSpecies::Deadwood, &deadwood, 30),
        (FoliageSpecies::Shrub, &shrub, 40),
        (FoliageSpecies::GrassClump, &grass, 50),
    ];

    let mut pbr_materials = BTreeMap::new();
    let mut embedded_textures = EmbeddedTextures::default();

    // Ground meadow turf (slot 0) and carved dirt trail (slot 1).
    pbr_materials.insert(
        0,
        Material {
            name: Some("meadow_turf".into()),
            base_color: [0.30, 0.42, 0.22, 1.0],
            metallic: 0.0,
            roughness: 0.92,
            ..Material::default()
        },
    );
    pbr_materials.insert(
        1,
        Material {
            name: Some("dirt_footpath".into()),
            base_color: [0.46, 0.37, 0.27, 1.0],
            metallic: 0.0,
            roughness: 0.94,
            ..Material::default()
        },
    );

    let mut slot_lookup = BTreeMap::new();
    for (sp, asset, base_slot) in species_assets {
        slot_lookup.insert(sp, base_slot);
        for (&local_slot, mat) in &asset.materials {
            pbr_materials.insert(base_slot + local_slot, mat.clone());
        }
        for (uri, bytes) in &asset.embedded_textures {
            embedded_textures.insert(uri.clone(), bytes.clone());
        }
    }

    let mut world = PolyMesh::default();
    append_ground_mesh(&mut world, 11.5, 28, 0, 1)?;

    // Place hero GnarledOak + weathered Deadwood snag framing the footpath clearing.
    let (oak_z, _) = sample_grove_terrain(-3.2, 2.4);
    append_foliage_instance(&mut world, &oak, [-3.2, 2.4, oak_z - 0.08], 25.0, 0.95, 10)?;

    let (dead_z, _) = sample_grove_terrain(4.6, 2.8);
    append_foliage_instance(
        &mut world,
        &deadwood,
        [4.6, 2.8, dead_z - 0.06],
        -40.0,
        0.85,
        30,
    )?;

    // Deterministically scatter pines, shrubs, and grass clumps avoiding the footpath & hero oak.
    let scatter_spec = FoliageScatterSpec {
        min_xy: [-9.8, -9.8],
        max_xy: [9.8, 9.8],
        seed: 2026,
        layers: vec![
            FoliageBiomeLayer {
                name: "grove_pines".into(),
                species: FoliageSpecies::PineTree,
                min_spacing: 4.8,
                min_elevation: -2.0,
                max_elevation: 5.0,
                max_slope_deg: 28.0,
                scale_range: [0.82, 1.12],
                max_instances: 6,
                seed_offset: 11,
            },
            FoliageBiomeLayer {
                name: "grove_shrubs".into(),
                species: FoliageSpecies::Shrub,
                min_spacing: 2.8,
                min_elevation: -2.0,
                max_elevation: 5.0,
                max_slope_deg: 32.0,
                scale_range: [0.85, 1.20],
                max_instances: 8,
                seed_offset: 29,
            },
            FoliageBiomeLayer {
                name: "grove_grass".into(),
                species: FoliageSpecies::GrassClump,
                min_spacing: 1.9,
                min_elevation: -2.0,
                max_elevation: 5.0,
                max_slope_deg: 38.0,
                scale_range: [0.85, 1.25],
                max_instances: 18,
                seed_offset: 47,
            },
        ],
        exclusion_zones: vec![
            FoliageExclusionZone::PolylineCorridor {
                points: vec![[-11.0, -7.5], [-3.0, -2.5], [2.5, 1.0], [10.0, 7.0]],
                half_width: 2.1,
            },
            FoliageExclusionZone::Circle {
                center: [-3.2, 2.4],
                radius: 3.4,
            },
            FoliageExclusionZone::Circle {
                center: [4.6, 2.8],
                radius: 2.6,
            },
        ],
    };
    let scattered = scatter_foliage_instances(&scatter_spec, sample_grove_terrain)?;

    for inst in &scattered.instances {
        let asset = match inst.species {
            FoliageSpecies::GnarledOak => &oak,
            FoliageSpecies::PineTree => &pine,
            FoliageSpecies::Deadwood => &deadwood,
            FoliageSpecies::Shrub => &shrub,
            FoliageSpecies::GrassClump => &grass,
        };
        let slot_base = slot_lookup[&inst.species];
        append_foliage_instance(
            &mut world,
            asset,
            [inst.position[0], inst.position[1], inst.position[2] - 0.04],
            inst.yaw_deg,
            inst.scale,
            slot_base,
        )?;
    }

    rebuild_edges_with_boundary(&mut world)?;
    let render_mats = render_materials_from_pbr(&pbr_materials);

    let out = render_png(
        &world,
        &RenderOptions {
            view: CameraView::ThreeQuarter,
            size: 512,
            wireframe: false,
            annotate: true,
            labels: false,
            shading: ShadingMode::Material,
            aa: true,
            ao: true,
            perspective: true,
            section_plane: None,
            materials: &render_mats,
            pbr_materials: &pbr_materials,
            embedded_textures: &embedded_textures,
            role_labels: &[],
            camera: CameraOverride {
                camera_eye: Some([12.5, -14.5, 8.2]),
                camera_target: Some([-0.5, 1.0, 2.2]),
                ..CameraOverride::default()
            },
            overlays: OverlayFlags::default(),
            overlay_data: RenderOverlayData::default(),
        },
    )?;

    let path = out_dir.join("foliage_grove.png");
    std::fs::write(&path, &out.png_bytes)?;
    println!(
        "foliage_grove.png: {} bytes ({} scattered instances + 2 hero specimens, {} faces)",
        out.png_bytes.len(),
        scattered.instances.len(),
        world.faces.len()
    );
    Ok(())
}
