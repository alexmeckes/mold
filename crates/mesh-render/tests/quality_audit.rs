//! Integration tests for perceptual gameplay-camera readability auditing and PNG visual diffing.

use mesh_model::{
    EdgeId, FaceId, Operation, PolyMesh, Primitive, VertexId, game::export::Material,
    plan_and_evaluate,
};
use mesh_render::{
    CameraView, GameplayAuditOptions, RenderOptions, ShadingMode, audit_gameplay_readability,
    compare_renders_png, render_materials_from_pbr, render_png,
};
use std::collections::BTreeMap;

/// Append an axis-aligned box sub-component onto `dst` with a given material slot and return its face IDs.
fn append_box_part(
    dst: &mut PolyMesh,
    center: [f32; 3],
    size: [f32; 3],
    material: u32,
) -> Vec<FaceId> {
    let (_, unit) = plan_and_evaluate(
        &PolyMesh::default(),
        &Operation::Primitive(Primitive::Box { size }),
    )
    .expect("box primitive");
    let mut next_id = dst.next_id.max(1);
    let mut vmap = BTreeMap::new();
    for (&old_vid, &p) in &unit.vertices {
        let vid = VertexId(next_id);
        next_id += 1;
        dst.vertices
            .insert(vid, [p[0] + center[0], p[1] + center[1], p[2] + center[2]]);
        vmap.insert(old_vid, vid);
    }
    for edge in unit.edges.values() {
        let eid = EdgeId(next_id);
        next_id += 1;
        let mut cloned = edge.clone();
        cloned.vertices = [vmap[&edge.vertices[0]], vmap[&edge.vertices[1]]];
        dst.edges.insert(eid, cloned);
    }
    let mut added = Vec::new();
    for face in unit.faces.values() {
        let fid = FaceId(next_id);
        next_id += 1;
        let mut cloned = face.clone();
        cloned.vertices = face.vertices.iter().map(|v| vmap[v]).collect();
        cloned.material = material;
        dst.faces.insert(fid, cloned);
        added.push(fid);
    }
    dst.next_id = next_id;
    added
}

/// Build a stylized multi-part armored hero silhouette (separated legs, torso, wide pauldrons,
/// arms, head, and an angled greatsword) with named semantic `$role` face sets.
fn build_stylized_hero() -> (PolyMesh, BTreeMap<String, Vec<FaceId>>) {
    let mut mesh = PolyMesh::default();
    let mut roles: BTreeMap<String, Vec<FaceId>> = BTreeMap::new();

    // Dark torso & legs (material 0), separated by crisp 0.02+ clearances for clean validation
    let mut body_faces = Vec::new();
    body_faces.extend(append_box_part(
        &mut mesh,
        [0.0, 0.0, 1.16],
        [0.54, 0.34, 0.60],
        0,
    ));
    let mut leg_faces = Vec::new();
    leg_faces.extend(append_box_part(
        &mut mesh,
        [-0.20, 0.0, 0.41],
        [0.20, 0.22, 0.80],
        0,
    ));
    leg_faces.extend(append_box_part(
        &mut mesh,
        [0.20, 0.0, 0.41],
        [0.20, 0.22, 0.80],
        0,
    ));
    roles.insert("torso".into(), body_faces);
    roles.insert("legs".into(), leg_faces);

    // Bright focal head, wide pauldrons, extended arms, and sword blade (material 1)
    let head = append_box_part(&mut mesh, [0.0, 0.0, 1.68], [0.30, 0.30, 0.34], 1);
    let mut shoulders = Vec::new();
    shoulders.extend(append_box_part(
        &mut mesh,
        [-0.48, 0.0, 1.44],
        [0.34, 0.38, 0.26],
        1,
    ));
    shoulders.extend(append_box_part(
        &mut mesh,
        [0.48, 0.0, 1.44],
        [0.34, 0.38, 0.26],
        1,
    ));
    // Separated arms creating clear armpit negative-space bays
    shoulders.extend(append_box_part(
        &mut mesh,
        [-0.56, 0.0, 0.99],
        [0.16, 0.18, 0.56],
        1,
    ));
    shoulders.extend(append_box_part(
        &mut mesh,
        [0.56, 0.0, 0.99],
        [0.16, 0.18, 0.56],
        1,
    ));
    // Raised weapon extending silhouette dramatically
    let weapon = append_box_part(&mut mesh, [0.80, 0.0, 1.55], [0.10, 0.08, 1.35], 1);

    roles.insert("head".into(), head);
    roles.insert("shoulders".into(), shoulders);
    roles.insert("weapon".into(), weapon);

    mesh_model::validate(&mesh).expect("valid hero mesh");
    (mesh, roles)
}

#[test]
fn hero_silhouette_beats_plain_box_at_gameplay_distance() {
    let (_, plain_box) = plan_and_evaluate(
        &PolyMesh::default(),
        &Operation::Primitive(Primitive::Box {
            size: [1.0, 0.45, 1.85],
        }),
    )
    .expect("plain box");
    let (hero, roles) = build_stylized_hero();

    let mut mats = BTreeMap::new();
    mats.insert(
        0,
        Material {
            base_color: [0.18, 0.19, 0.22, 1.0],
            metallic: 0.2,
            roughness: 0.75,
            ..Material::default()
        },
    );
    mats.insert(
        1,
        Material {
            base_color: [0.88, 0.82, 0.62, 1.0],
            metallic: 0.7,
            roughness: 0.30,
            ..Material::default()
        },
    );
    let empty_tex = BTreeMap::new();
    let empty_roles = BTreeMap::new();

    let opts = GameplayAuditOptions {
        camera_distance: 8.0,
        size: 160,
        ..GameplayAuditOptions::third_person_12m()
    };

    let box_report = audit_gameplay_readability(&plain_box, &mats, &empty_tex, &empty_roles, &opts)
        .expect("box audit");
    let hero_report =
        audit_gameplay_readability(&hero, &mats, &empty_tex, &roles, &opts).expect("hero audit");
    let hero_repeat =
        audit_gameplay_readability(&hero, &mats, &empty_tex, &roles, &opts).expect("hero repeat");

    // Strict bit-exact determinism
    assert_eq!(hero_report, hero_repeat);
    assert_eq!(hero_report.views.len(), 3);

    // Hero silhouette must be substantially more distinctive than a plain box
    assert!(
        hero_report.mean_distinctiveness > box_report.mean_distinctiveness + 0.4,
        "expected hero distinctiveness ({:.3}) >> plain box ({:.3})",
        hero_report.mean_distinctiveness,
        box_report.mean_distinctiveness
    );
    assert!(
        hero_report.total_negative_space_pockets > box_report.total_negative_space_pockets,
        "expected hero negative-space pockets ({}) > box ({})",
        hero_report.total_negative_space_pockets,
        box_report.total_negative_space_pockets
    );
    assert!(
        hero_report.overall_readability_score > box_report.overall_readability_score,
        "expected hero score ({:.1}) > box score ({:.1})",
        hero_report.overall_readability_score,
        box_report.overall_readability_score
    );
}

#[test]
fn role_value_contrast_detects_hierarchy_vs_flat_materials() {
    let (hero, roles) = build_stylized_hero();
    let empty_tex = BTreeMap::new();

    let mut high_contrast_mats = BTreeMap::new();
    high_contrast_mats.insert(
        0,
        Material {
            base_color: [0.12, 0.13, 0.16, 1.0],
            roughness: 0.8,
            ..Material::default()
        },
    );
    high_contrast_mats.insert(
        1,
        Material {
            base_color: [0.92, 0.88, 0.72, 1.0],
            roughness: 0.35,
            ..Material::default()
        },
    );

    let mut flat_mats = BTreeMap::new();
    flat_mats.insert(
        0,
        Material {
            base_color: [0.45, 0.45, 0.45, 1.0],
            roughness: 0.6,
            ..Material::default()
        },
    );
    flat_mats.insert(
        1,
        Material {
            base_color: [0.46, 0.46, 0.46, 1.0],
            roughness: 0.6,
            ..Material::default()
        },
    );

    let opts = GameplayAuditOptions {
        camera_distance: 8.0,
        size: 160,
        min_role_value_contrast: 0.12,
        ..GameplayAuditOptions::default()
    };

    let rich = audit_gameplay_readability(&hero, &high_contrast_mats, &empty_tex, &roles, &opts)
        .expect("rich audit");
    let flat = audit_gameplay_readability(&hero, &flat_mats, &empty_tex, &roles, &opts)
        .expect("flat audit");

    assert!(
        rich.focal_vs_body_luminance_contrast > 0.18,
        "expected strong focal-vs-body luminance contrast, got {:.3}",
        rich.focal_vs_body_luminance_contrast
    );
    assert!(
        rich.focal_vs_body_luminance_contrast > flat.focal_vs_body_luminance_contrast + 0.12,
        "expected rich contrast ({:.3}) >> flat contrast ({:.3})",
        rich.focal_vs_body_luminance_contrast,
        flat.focal_vs_body_luminance_contrast
    );
    assert!(
        flat.warnings
            .iter()
            .any(|w| w.code == "flat_value_hierarchy"),
        "expected flat_value_hierarchy warning on uniform material: {:?}",
        flat.warnings
    );
}

#[test]
fn compare_renders_png_identical_and_altered_heatmap() {
    let (_, mesh) = plan_and_evaluate(
        &PolyMesh::default(),
        &Operation::Primitive(Primitive::Box {
            size: [1.2, 0.8, 1.5],
        }),
    )
    .expect("box");

    let mut mat_a = BTreeMap::new();
    mat_a.insert(
        0,
        Material {
            base_color: [0.75, 0.30, 0.25, 1.0],
            roughness: 0.5,
            ..Material::default()
        },
    );
    let mut mat_b = BTreeMap::new();
    mat_b.insert(
        0,
        Material {
            base_color: [0.20, 0.68, 0.85, 1.0],
            roughness: 0.5,
            ..Material::default()
        },
    );
    let rm_a = render_materials_from_pbr(&mat_a);
    let rm_b = render_materials_from_pbr(&mat_b);

    let png_a = render_png(
        &mesh,
        &RenderOptions {
            view: CameraView::ThreeQuarter,
            size: 128,
            annotate: false,
            shading: ShadingMode::Material,
            materials: &rm_a,
            pbr_materials: &mat_a,
            ..RenderOptions::default()
        },
    )
    .expect("render A")
    .png_bytes;

    let png_b = render_png(
        &mesh,
        &RenderOptions {
            view: CameraView::ThreeQuarter,
            size: 128,
            annotate: false,
            shading: ShadingMode::Material,
            materials: &rm_b,
            pbr_materials: &mat_b,
            ..RenderOptions::default()
        },
    )
    .expect("render B")
    .png_bytes;

    // 1. Identical PNG diff -> PSNR = inf, SSIM = 1.0, changed_pixel_fraction = 0.0
    let same = compare_renders_png(&png_a, &png_a).expect("identical diff");
    assert!(same.identical);
    assert!(
        same.psnr_db.is_infinite(),
        "expected inf PSNR, got {}",
        same.psnr_db
    );
    assert!(
        (same.ssim - 1.0).abs() < 1e-12,
        "expected SSIM=1.0, got {}",
        same.ssim
    );
    assert_eq!(same.changed_pixel_count, 0);
    assert_eq!(same.changed_pixel_fraction, 0.0);
    assert!(same.heatmap_png.starts_with(b"\x89PNG\r\n\x1a\n"));

    // 2. Altered PNG diff -> finite PSNR, SSIM < 1.0, non-zero changed pixels, valid heatmap PNG
    let diff = compare_renders_png(&png_a, &png_b).expect("altered diff");
    assert!(!diff.identical);
    assert!(
        diff.psnr_db.is_finite() && diff.psnr_db < 40.0,
        "psnr={}",
        diff.psnr_db
    );
    assert!(
        diff.ssim < 0.99,
        "expected altered SSIM < 0.99, got {}",
        diff.ssim
    );
    assert!(diff.changed_pixel_fraction > 0.05);
    assert!(diff.max_channel_delta > 40);
    assert!(diff.heatmap_png.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert_ne!(diff.heatmap_png, same.heatmap_png);
}
