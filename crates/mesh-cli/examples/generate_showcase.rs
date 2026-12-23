#![forbid(unsafe_code)]
//! Deterministic generator for Mold's 4 visual showcase PNGs under `docs/showcase/`:
//! 1. `hero_character_turnaround.png` — 4-panel turnaround of a rigged HeroBiped with fitted armor
//! 2. `trim_sheet_archway.png` — sculpted/stamped medieval stone archway with MaterialGraph PBR
//! 3. `boolean_bracket_cad.png` — exact arrangement Boolean mechanical flange/bracket with callouts
//! 4. `ribstone_zone_overview.png` — compiled `ribstone_reach` zone terrain + ruins + scatter overview

use mesh_model::boolean::boolean_solid_arrangement;
use mesh_model::character_skin::{AutoSkinOptions, RigPreset, auto_bind, preset_bones};
use mesh_model::game::character_base::{
    CharacterArchetype, CharacterBaseOptions, CharacterPose, GarmentShellOptions,
    build_character_base, extract_garment_shell,
};
use mesh_model::game::export::{EmbeddedTextures, Material, TextureReference};
use mesh_model::game::material_graph::{
    ColorStop, MatNode, MaterialGraph, MaterialGraphOptions, MathOp, OutputPbrPins, VoronoiMode,
    evaluate_material_graph,
};
use mesh_model::game::surface_detail::{
    DetailPlacementMode, DetailStampKind, SurfaceDetailSpec, stamp_surface_details,
};
use mesh_model::game::uv::{SmartUvOptions, smart_unwrap_and_pack};
use mesh_model::{
    BooleanKind, FaceId, FaceShading, Operation, PolyMesh, Primitive, Profile, ProfileShape,
    add_face, add_vertex, plan_and_evaluate, rebuild_edges_with_boundary,
};
use mesh_render::{
    CameraOverride, CameraView, OverlayFlags, RenderOptions, RenderOverlayData, RoleLabel,
    ShadingMode, render_character_turnaround_png, render_materials_from_pbr, render_png,
};
use mesh_world::{ZoneManifest, compile_zone};
use mold_runtime::PackMesh;
use std::collections::BTreeMap;
use std::path::Path;

fn make_primitive(primitive: Primitive) -> Result<PolyMesh, Box<dyn std::error::Error>> {
    let (_, mesh) = plan_and_evaluate(&PolyMesh::default(), &Operation::Primitive(primitive))?;
    Ok(mesh)
}

fn translate_mesh(mesh: &mut PolyMesh, offset: [f32; 3]) {
    for pos in mesh.vertices.values_mut() {
        pos[0] += offset[0];
        pos[1] += offset[1];
        pos[2] += offset[2];
    }
}

fn rotate_mesh_x_90(mesh: &mut PolyMesh) {
    for pos in mesh.vertices.values_mut() {
        let y = pos[1];
        let z = pos[2];
        pos[1] = -z;
        pos[2] = y;
    }
}

fn append_mesh_with_material(
    dst: &mut PolyMesh,
    src: &PolyMesh,
    material_slot: u32,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut vmap = BTreeMap::new();
    for (&vid, &pos) in &src.vertices {
        let new_vid = add_vertex(dst, pos)?;
        vmap.insert(vid, new_vid);
    }
    for face in src.faces.values() {
        let verts: Vec<_> = face.vertices.iter().map(|v| vmap[v]).collect();
        let uvs = if face.corner_uvs.len() == verts.len() {
            face.corner_uvs.clone()
        } else {
            vec![[0.0, 0.0]; verts.len()]
        };
        if let Ok(fid) = add_face(dst, verts, uvs, material_slot)
            && let Some(f) = dst.faces.get_mut(&fid)
        {
            f.shading = face.shading;
        }
    }
    Ok(())
}

fn append_pack_mesh_transformed(
    dst: &mut PolyMesh,
    pm: &PackMesh,
    matrix: [f32; 16],
    material_slot: u32,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut vmap = Vec::with_capacity(pm.positions.len());
    for &p in &pm.positions {
        let x = matrix[0] * p[0] + matrix[4] * p[1] + matrix[8] * p[2] + matrix[12];
        let y = matrix[1] * p[0] + matrix[5] * p[1] + matrix[9] * p[2] + matrix[13];
        let z = matrix[2] * p[0] + matrix[6] * p[1] + matrix[10] * p[2] + matrix[14];
        vmap.push(add_vertex(dst, [x, y, z])?);
    }
    for tri in pm.indices.as_chunks::<3>().0 {
        let a = vmap[tri[0] as usize];
        let b = vmap[tri[1] as usize];
        let c = vmap[tri[2] as usize];
        if a != b && b != c && c != a {
            let _ = add_face(dst, vec![a, b, c], vec![[0.0, 0.0]; 3], material_slot);
        }
    }
    Ok(())
}

fn apply_smooth_shading(mesh: &mut PolyMesh, shading: FaceShading) {
    for face in mesh.faces.values_mut() {
        face.shading = shading;
    }
}

fn generate_hero_character_turnaround(out_dir: &Path) -> Result<usize, Box<dyn std::error::Error>> {
    let base = build_character_base(&CharacterBaseOptions {
        archetype: CharacterArchetype::Heroic,
        pose: CharacterPose::APose,
        height: 1.82,
        resolution: 34,
        ..CharacterBaseOptions::default()
    })?;

    // Extract zero-poke-through cuirass & pauldrons from semantic anatomical face roles.
    let mut chest_faces = Vec::new();
    for key in ["torso", "chest", "pelvis", "hips"] {
        if let Some(fids) = base.role_faces.get(key) {
            chest_faces.extend_from_slice(fids);
        }
    }
    chest_faces.sort();
    chest_faces.dedup();
    let cuirass = extract_garment_shell(
        &base.mesh,
        &chest_faces,
        &GarmentShellOptions {
            ease: 0.018,
            thickness: 0.012,
            hem_flare: 0.015,
            smooth_iterations: 1,
        },
    )?;

    let mut shoulder_faces = Vec::new();
    for key in ["shoulders", "arm_l", "arm_r"] {
        if let Some(fids) = base.role_faces.get(key) {
            for &fid in fids {
                if let Some(face) = base.mesh.faces.get(&fid) {
                    let cz: f32 = face
                        .vertices
                        .iter()
                        .filter_map(|v| base.mesh.vertices.get(v))
                        .map(|p| p[2])
                        .sum::<f32>()
                        / (face.vertices.len().max(1) as f32);
                    if cz >= 1.24 {
                        shoulder_faces.push(fid);
                    }
                }
            }
        }
    }
    shoulder_faces.sort();
    shoulder_faces.dedup();
    let pauldrons = extract_garment_shell(
        &base.mesh,
        &shoulder_faces,
        &GarmentShellOptions {
            ease: 0.024,
            thickness: 0.014,
            hem_flare: 0.0,
            smooth_iterations: 1,
        },
    )?;

    // Combine body (slot 0), steel cuirass (slot 1), gilded pauldrons (slot 2), dark boots/legs (slot 3), helm (slot 4).
    let mut combined = base.mesh.clone();
    for key in ["leg_l", "leg_r", "foot_l", "foot_r"] {
        if let Some(fids) = base.role_faces.get(key) {
            for &fid in fids {
                if let Some(f) = combined.faces.get_mut(&fid) {
                    f.material = 3;
                }
            }
        }
    }
    if let Some(head) = base.role_faces.get("head") {
        for &fid in head {
            if let Some(f) = combined.faces.get_mut(&fid) {
                f.material = 4;
            }
        }
    }
    append_mesh_with_material(&mut combined, &cuirass.mesh, 1)?;
    append_mesh_with_material(&mut combined, &pauldrons.mesh, 2)?;
    rebuild_edges_with_boundary(&mut combined)?;
    apply_smooth_shading(&mut combined, FaceShading::Smooth);

    // Rig the base HeroBiped to overlay skeleton cleanly on the turnaround.
    let bones = preset_bones(&base.mesh, RigPreset::HeroBiped, None)?;
    let rig_report = auto_bind(&base.mesh, 1, bones, &AutoSkinOptions::default())?;

    let mut pbr_materials = BTreeMap::new();
    pbr_materials.insert(
        0,
        Material {
            name: Some("under_tunic".into()),
            base_color: [0.24, 0.27, 0.34, 1.0],
            metallic: 0.05,
            roughness: 0.72,
            ..Material::default()
        },
    );
    pbr_materials.insert(
        1,
        Material {
            name: Some("plate_steel".into()),
            base_color: [0.68, 0.72, 0.78, 1.0],
            metallic: 0.88,
            roughness: 0.28,
            ..Material::default()
        },
    );
    pbr_materials.insert(
        2,
        Material {
            name: Some("gilded_pauldrons".into()),
            base_color: [0.84, 0.66, 0.28, 1.0],
            metallic: 0.86,
            roughness: 0.26,
            ..Material::default()
        },
    );
    pbr_materials.insert(
        3,
        Material {
            name: Some("iron_greaves".into()),
            base_color: [0.32, 0.34, 0.38, 1.0],
            metallic: 0.72,
            roughness: 0.38,
            ..Material::default()
        },
    );
    pbr_materials.insert(
        4,
        Material {
            name: Some("warden_helm".into()),
            base_color: [0.74, 0.77, 0.82, 1.0],
            metallic: 0.90,
            roughness: 0.25,
            ..Material::default()
        },
    );
    let render_mats = render_materials_from_pbr(&pbr_materials);
    let empty_tex = EmbeddedTextures::default();

    let overlay_data = RenderOverlayData {
        skin: Some(&rig_report.definition),
        ..RenderOverlayData::default()
    };

    let out = render_character_turnaround_png(
        &combined,
        &RenderOptions {
            view: CameraView::CharacterTurnaround,
            size: 512,
            wireframe: false,
            annotate: true,
            labels: false,
            shading: ShadingMode::Material,
            aa: true,
            ao: true,
            perspective: false,
            section_plane: None,
            materials: &render_mats,
            pbr_materials: &pbr_materials,
            embedded_textures: &empty_tex,
            role_labels: &[],
            camera: CameraOverride::default(),
            overlays: OverlayFlags {
                show_bones: true,
                show_colliders: false,
                show_sockets: false,
            },
            overlay_data,
        },
    )?;

    let path = out_dir.join("hero_character_turnaround.png");
    std::fs::write(&path, &out.png_bytes)?;
    Ok(out.png_bytes.len())
}

fn generate_trim_sheet_archway(out_dir: &Path) -> Result<usize, Box<dyn std::error::Error>> {
    // Arched medieval stone gateway silhouette (3.0 m wide x 3.2 m tall x 0.8 m deep).
    let mut pts: Vec<[f32; 2]> = vec![[-1.50, 0.0], [-0.75, 0.0], [-0.75, 1.65]];
    for i in 1..10 {
        let ang = std::f32::consts::PI * (1.0 - (i as f32) / 10.0);
        pts.push([0.75 * ang.cos(), 1.65 + 0.75 * ang.sin()]);
    }
    pts.extend_from_slice(&[
        [0.75, 1.65],
        [0.75, 0.0],
        [1.50, 0.0],
        [1.50, 3.05],
        [1.60, 3.05],
        [1.60, 3.22],
        [-1.60, 3.22],
        [-1.60, 3.05],
        [-1.50, 3.05],
    ]);

    let profile_mesh = make_primitive(Primitive::Profile {
        profile: Profile {
            outer: ProfileShape::Polygon { points: pts },
            holes: vec![],
        },
    })?;
    let face = *profile_mesh
        .faces
        .keys()
        .next()
        .ok_or("missing profile face")?;
    let (_, mut mesh) = plan_and_evaluate(
        &profile_mesh,
        &Operation::ExtrudeProfile { face, height: 0.80 },
    )?;
    translate_mesh(&mut mesh, [0.0, 0.0, -0.40]);
    rotate_mesh_x_90(&mut mesh);

    // Stamp carved keystone & bronze rivets onto the front arch facade (Y = -0.40).
    let mut keystone_spec = SurfaceDetailSpec::new(
        DetailStampKind::RunePlate,
        DetailPlacementMode::WorldPoints {
            points: vec![[0.0, -0.40, 2.68]],
            tangent_hint: Some([1.0, 0.0, 0.0]),
        },
    );
    keystone_spec.scale = 0.24;
    keystone_spec.height = 0.06;
    keystone_spec.length = Some(0.32);
    keystone_spec.material_slot = Some(1);
    let (next_mesh, _) = stamp_surface_details(&mesh, &keystone_spec)?;
    mesh = next_mesh;

    let mut rivet_spec = SurfaceDetailSpec::new(
        DetailStampKind::Rivet,
        DetailPlacementMode::WorldPoints {
            points: vec![
                [-1.12, -0.40, 0.65],
                [-1.12, -0.40, 1.55],
                [-1.12, -0.40, 2.45],
                [1.12, -0.40, 0.65],
                [1.12, -0.40, 1.55],
                [1.12, -0.40, 2.45],
                [-0.65, -0.40, 2.55],
                [0.65, -0.40, 2.55],
            ],
            tangent_hint: Some([0.0, 0.0, 1.0]),
        },
    );
    rivet_spec.scale = 0.11;
    rivet_spec.height = 0.04;
    rivet_spec.material_slot = Some(1);
    let (next_mesh, _) = stamp_surface_details(&mesh, &rivet_spec)?;
    mesh = next_mesh;

    // Triangulate concave n-gon archway faces (> 4 vertices) before UV unwrapping so MaterialGraph covers 100% of texels cleanly.
    let ngon_faces: Vec<FaceId> = mesh
        .faces
        .iter()
        .filter_map(|(&fid, f)| (f.vertices.len() > 4).then_some(fid))
        .collect();
    if !ngon_faces.is_empty() {
        let (_, tri_mesh) =
            plan_and_evaluate(&mesh, &Operation::TriangulateFaces { faces: ngon_faces })?;
        mesh = tri_mesh;
    }

    let all_faces: Vec<FaceId> = mesh.faces.keys().copied().collect();
    smart_unwrap_and_pack(&mut mesh, &all_faces, &SmartUvOptions::default())?;

    // Synthesize weathered medieval ashlar limestone via MaterialGraph DAG.
    let mut nodes = BTreeMap::new();
    nodes.insert(
        "stone_fbm".into(),
        MatNode::Fbm3D {
            scale: 2.8,
            octaves: 4,
            lacunarity: 2.05,
            gain: 0.52,
            seed: 42,
        },
    );
    nodes.insert(
        "ashlar_cells".into(),
        MatNode::Voronoi3D {
            scale: 2.4,
            jitter: 0.35,
            mode: VoronoiMode::F2MinusF1,
            seed: 19,
        },
    );
    nodes.insert(
        "stone_mix".into(),
        MatNode::Math {
            op: MathOp::Add,
            a: "stone_fbm".into(),
            b: "ashlar_cells".into(),
            factor: None,
        },
    );
    nodes.insert(
        "height_norm".into(),
        MatNode::Remap {
            input: "stone_mix".into(),
            in_min: 0.0,
            in_max: 2.0,
            out_min: 0.0,
            out_max: 1.0,
            clamp: true,
        },
    );
    nodes.insert(
        "albedo_ramp".into(),
        MatNode::ColorRamp {
            input: "height_norm".into(),
            stops: vec![
                ColorStop {
                    position: 0.0,
                    color: [0.20, 0.21, 0.19],
                },
                ColorStop {
                    position: 0.45,
                    color: [0.46, 0.44, 0.39],
                },
                ColorStop {
                    position: 1.0,
                    color: [0.68, 0.64, 0.56],
                },
            ],
        },
    );
    nodes.insert(
        "rough_remap".into(),
        MatNode::Remap {
            input: "height_norm".into(),
            in_min: 0.0,
            in_max: 1.0,
            out_min: 0.68,
            out_max: 0.92,
            clamp: true,
        },
    );
    nodes.insert("metal_zero".into(), MatNode::ConstantScalar { value: 0.0 });
    nodes.insert("ao_cavity".into(), MatNode::AoMask { power: 1.0 });

    let graph = MaterialGraph {
        nodes,
        output: OutputPbrPins {
            base_color: "albedo_ramp".into(),
            metallic: "metal_zero".into(),
            roughness: "rough_remap".into(),
            height: Some("height_norm".into()),
            normal: None,
            ao: Some("ao_cavity".into()),
            emissive: None,
        },
    };
    let maps = evaluate_material_graph(
        &mesh,
        &graph,
        &MaterialGraphOptions {
            resolution: 256,
            ao_samples: 8,
            ..MaterialGraphOptions::default()
        },
    )?;

    let mut embedded_textures = EmbeddedTextures::default();
    embedded_textures.insert("arch_albedo.png".into(), maps.albedo_png);
    embedded_textures.insert("arch_mr.png".into(), maps.metallic_roughness_png);
    embedded_textures.insert("arch_normal.png".into(), maps.normal_png);
    embedded_textures.insert("arch_ao.png".into(), maps.ao_png);

    let mut pbr_materials = BTreeMap::new();
    pbr_materials.insert(
        0,
        Material {
            name: Some("castle_ashlar".into()),
            base_color: [1.0, 1.0, 1.0, 1.0],
            metallic: 0.0,
            roughness: 0.85,
            base_color_texture: Some(TextureReference {
                uri: "arch_albedo.png".into(),
                tex_coord: 0,
            }),
            metallic_roughness_texture: Some(TextureReference {
                uri: "arch_mr.png".into(),
                tex_coord: 0,
            }),
            normal_texture: Some(TextureReference {
                uri: "arch_normal.png".into(),
                tex_coord: 0,
            }),
            occlusion_texture: Some(TextureReference {
                uri: "arch_ao.png".into(),
                tex_coord: 0,
            }),
            ..Material::default()
        },
    );
    pbr_materials.insert(
        1,
        Material {
            name: Some("forged_bronze".into()),
            base_color: [0.76, 0.56, 0.26, 1.0],
            metallic: 0.88,
            roughness: 0.30,
            ..Material::default()
        },
    );
    let render_mats = render_materials_from_pbr(&pbr_materials);

    let out = render_png(
        &mesh,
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
            camera: CameraOverride::default(),
            overlays: OverlayFlags::default(),
            overlay_data: RenderOverlayData::default(),
        },
    )?;

    let path = out_dir.join("trim_sheet_archway.png");
    std::fs::write(&path, &out.png_bytes)?;
    Ok(out.png_bytes.len())
}

fn generate_boolean_bracket_cad(out_dir: &Path) -> Result<usize, Box<dyn std::error::Error>> {
    // Stepped precision mounting flange built via exact local-arrangement Booleans.
    let mut base_disk = make_primitive(Primitive::Cylinder {
        radius: 0.12,
        height: 0.024,
        segments: 28,
    })?;
    translate_mesh(&mut base_disk, [0.0, 0.0, 0.012]);

    let mut boss = make_primitive(Primitive::Cylinder {
        radius: 0.068,
        height: 0.056,
        segments: 24,
    })?;
    translate_mesh(&mut boss, [0.0, 0.0, 0.032]);

    let mut part = boolean_solid_arrangement(&base_disk, &boss, BooleanKind::Union)?.mesh;

    // Center through-bore
    let mut center_bore = make_primitive(Primitive::Cylinder {
        radius: 0.036,
        height: 0.12,
        segments: 24,
    })?;
    translate_mesh(&mut center_bore, [0.0, 0.0, 0.03]);
    part = boolean_solid_arrangement(&part, &center_bore, BooleanKind::Difference)?.mesh;

    // 4 counterbored bolt-circle holes at r = 0.094 m (counterbores first, then through-holes)
    for i in 0..4 {
        let ang = std::f32::consts::FRAC_PI_4 + (i as f32) * std::f32::consts::FRAC_PI_2;
        let cx = 0.094 * ang.cos();
        let cy = 0.094 * ang.sin();

        let mut cbore = make_primitive(Primitive::Cylinder {
            radius: 0.014,
            height: 0.018,
            segments: 16,
        })?;
        translate_mesh(&mut cbore, [cx, cy, 0.025]);
        part = boolean_solid_arrangement(&part, &cbore, BooleanKind::Difference)?.mesh;

        let mut hole = make_primitive(Primitive::Cylinder {
            radius: 0.0085,
            height: 0.08,
            segments: 16,
        })?;
        translate_mesh(&mut hole, [cx, cy, 0.012]);
        part = boolean_solid_arrangement(&part, &hole, BooleanKind::Difference)?.mesh;
    }

    // Color stepped boss (z > 0.025) anodized cobalt blue (slot 1) and machined steel flange (slot 0).
    for face in part.faces.values_mut() {
        let cz: f32 = face
            .vertices
            .iter()
            .filter_map(|v| part.vertices.get(v))
            .map(|p| p[2])
            .sum::<f32>()
            / (face.vertices.len().max(1) as f32);
        face.material = if cz > 0.025 { 1 } else { 0 };
        face.shading = FaceShading::Flat;
    }

    let mut pbr_materials = BTreeMap::new();
    pbr_materials.insert(
        0,
        Material {
            name: Some("machined_steel".into()),
            base_color: [0.76, 0.79, 0.83, 1.0],
            metallic: 0.90,
            roughness: 0.24,
            ..Material::default()
        },
    );
    pbr_materials.insert(
        1,
        Material {
            name: Some("anodized_cobalt".into()),
            base_color: [0.22, 0.48, 0.82, 1.0],
            metallic: 0.82,
            roughness: 0.26,
            ..Material::default()
        },
    );
    let render_mats = render_materials_from_pbr(&pbr_materials);
    let empty_tex = EmbeddedTextures::default();

    let role_labels = vec![
        RoleLabel {
            name: "stepped_boss".into(),
            position: [0.0, 0.055, 0.060],
        },
        RoleLabel {
            name: "center_bore".into(),
            position: [0.0, 0.0, 0.056],
        },
        RoleLabel {
            name: "bolt_cbore".into(),
            position: [0.066, -0.066, 0.024],
        },
        RoleLabel {
            name: "flange_rim".into(),
            position: [-0.115, 0.0, 0.012],
        },
    ];

    let out = render_png(
        &part,
        &RenderOptions {
            view: CameraView::ThreeQuarter,
            size: 512,
            wireframe: false,
            annotate: true,
            labels: true,
            shading: ShadingMode::Material,
            aa: true,
            ao: true,
            perspective: true,
            section_plane: None,
            materials: &render_mats,
            pbr_materials: &pbr_materials,
            embedded_textures: &empty_tex,
            role_labels: &role_labels,
            camera: CameraOverride::default(),
            overlays: OverlayFlags::default(),
            overlay_data: RenderOverlayData::default(),
        },
    )?;

    let path = out_dir.join("boolean_bracket_cad.png");
    std::fs::write(&path, &out.png_bytes)?;
    Ok(out.png_bytes.len())
}

fn generate_ribstone_zone_overview(out_dir: &Path) -> Result<usize, Box<dyn std::error::Error>> {
    let manifest = ZoneManifest::ribstone_reach_sample();
    let compiled = compile_zone(&manifest)?;

    let asset_map: BTreeMap<&str, &mold_runtime::PackAsset> = compiled
        .pack
        .assets
        .iter()
        .map(|a| (a.name.as_str(), a))
        .collect();

    let mut world = PolyMesh::default();
    if let Some(scene) = compiled.pack.scenes.first() {
        for inst in &scene.instances {
            let Some(asset) = asset_map.get(inst.prototype.as_str()) else {
                continue;
            };
            let Some(lod0) = asset.lods.first() else {
                continue;
            };
            let proto = inst.prototype.as_str();
            let slot = if proto.contains("terrain") {
                0
            } else if proto.contains("arch")
                || proto.contains("wall")
                || proto.contains("pillar")
                || proto.contains("ruin")
            {
                1
            } else if proto.contains("boulder") || proto.contains("rock") {
                2
            } else {
                3
            };
            append_pack_mesh_transformed(&mut world, lod0, inst.matrix, slot)?;
        }
    }
    rebuild_edges_with_boundary(&mut world)?;
    apply_smooth_shading(&mut world, FaceShading::Flat);

    let mut pbr_materials = BTreeMap::new();
    pbr_materials.insert(
        0,
        Material {
            name: Some("highland_turf".into()),
            base_color: [0.36, 0.44, 0.28, 1.0],
            metallic: 0.0,
            roughness: 0.90,
            ..Material::default()
        },
    );
    pbr_materials.insert(
        1,
        Material {
            name: Some("ruin_limestone".into()),
            base_color: [0.68, 0.65, 0.58, 1.0],
            metallic: 0.02,
            roughness: 0.78,
            ..Material::default()
        },
    );
    pbr_materials.insert(
        2,
        Material {
            name: Some("granite_boulder".into()),
            base_color: [0.42, 0.43, 0.46, 1.0],
            metallic: 0.04,
            roughness: 0.84,
            ..Material::default()
        },
    );
    pbr_materials.insert(
        3,
        Material {
            name: Some("evergreen_pine".into()),
            base_color: [0.16, 0.34, 0.18, 1.0],
            metallic: 0.0,
            roughness: 0.80,
            ..Material::default()
        },
    );
    let render_mats = render_materials_from_pbr(&pbr_materials);
    let empty_tex = EmbeddedTextures::default();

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
            embedded_textures: &empty_tex,
            role_labels: &[],
            camera: CameraOverride {
                camera_eye: Some([17.0, -18.0, 14.5]),
                camera_target: Some([0.0, 1.0, 1.0]),
                ..CameraOverride::default()
            },
            overlays: OverlayFlags::default(),
            overlay_data: RenderOverlayData::default(),
        },
    )?;

    let path = out_dir.join("ribstone_zone_overview.png");
    std::fs::write(&path, &out.png_bytes)?;
    Ok(out.png_bytes.len())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out_dir = Path::new("docs/showcase");
    std::fs::create_dir_all(out_dir)?;

    let b1 = generate_hero_character_turnaround(out_dir)?;
    println!("hero_character_turnaround.png: {b1} bytes");
    let b2 = generate_trim_sheet_archway(out_dir)?;
    println!("trim_sheet_archway.png: {b2} bytes");
    let b3 = generate_boolean_bracket_cad(out_dir)?;
    println!("boolean_bracket_cad.png: {b3} bytes");
    let b4 = generate_ribstone_zone_overview(out_dir)?;
    println!("ribstone_zone_overview.png: {b4} bytes");
    Ok(())
}
