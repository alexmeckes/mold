use mesh_model::game::export::Material;
use mesh_model::{Operation, PolyMesh, Primitive, plan_and_evaluate};
use mesh_render::{
    CameraOverride, CameraView, OverlayFlags, RefineConfig, RenderOptions, RenderOverlayData,
    ShadingMode, render_materials_from_pbr, render_png, run_lookdev_refine,
};
use std::collections::BTreeMap;

fn make_box(size: [f32; 3]) -> PolyMesh {
    let (_, mesh) = plan_and_evaluate(
        &PolyMesh::default(),
        &Operation::Primitive(Primitive::Box { size }),
    )
    .expect("box primitive");
    mesh
}

fn render_reference(mesh: &PolyMesh, materials: &BTreeMap<u32, Material>) -> Vec<u8> {
    let render_mats = render_materials_from_pbr(materials);
    let opts = RenderOptions {
        view: CameraView::Front,
        size: 160,
        wireframe: false,
        annotate: false,
        labels: false,
        shading: ShadingMode::Material,
        aa: true,
        ao: true,
        perspective: false,
        section_plane: None,
        materials: &render_mats,
        pbr_materials: materials,
        embedded_textures: &BTreeMap::new(),
        role_labels: &[],
        camera: CameraOverride::default(),
        overlays: OverlayFlags::default(),
        overlay_data: RenderOverlayData::default(),
    };
    render_png(mesh, &opts).expect("reference render").png_bytes
}

#[test]
fn closed_loop_refine_converges_and_improves_score_monotonically() {
    // Target reference: tall warm copper/crimson pillar (0.7 wide x 2.0 tall).
    let target_mesh = make_box([0.7, 0.7, 2.0]);
    let mut target_mats = BTreeMap::new();
    target_mats.insert(
        0,
        Material {
            name: Some("copper_pillar".into()),
            base_color: [0.82, 0.24, 0.14, 1.0],
            metallic: 0.45,
            roughness: 0.30,
            ..Material::default()
        },
    );
    let reference_png = render_reference(&target_mesh, &target_mats);

    // Deliberately off-target initial candidate: squat dull blue-gray box (1.8 wide x 0.7 tall).
    let initial_mesh = make_box([1.8, 1.8, 0.7]);
    let mut initial_mats = BTreeMap::new();
    initial_mats.insert(
        0,
        Material {
            name: Some("dull_block".into()),
            base_color: [0.16, 0.32, 0.72, 1.0],
            metallic: 0.0,
            roughness: 0.90,
            ..Material::default()
        },
    );

    let cfg = RefineConfig {
        max_iters: 6,
        target_score: 92.0,
        render_size: 160,
        view: "front".into(),
        palette_k: 4,
        ..RefineConfig::default()
    };

    let out_a = run_lookdev_refine(
        &initial_mesh,
        &initial_mats,
        &BTreeMap::new(),
        &reference_png,
        &cfg,
    )
    .expect("refine run A");
    let out_b = run_lookdev_refine(
        &initial_mesh,
        &initial_mats,
        &BTreeMap::new(),
        &reference_png,
        &cfg,
    )
    .expect("refine run B");

    // 1. Strict determinism across repeated runs.
    assert_eq!(out_a.report, out_b.report);
    assert_eq!(out_a.best_render_png, out_b.best_render_png);

    // 2. Monotonic best-score progression across every audit trail entry.
    assert!(out_a.report.iterations.len() >= 2);
    for pair in out_a.report.iterations.windows(2) {
        assert!(
            pair[1].best_score_so_far >= pair[0].best_score_so_far,
            "best_score_so_far must be monotonically non-decreasing: {} -> {}",
            pair[0].best_score_so_far,
            pair[1].best_score_so_far
        );
    }

    // 3. Substantial verified score improvement over mismatched baseline.
    assert!(
        out_a.report.accepted_iterations >= 1,
        "expected at least one accepted refinement step: {:?}",
        out_a.report.iterations
    );
    assert!(
        out_a.report.final_score > out_a.report.initial_score + 8.0,
        "expected >8.0 composite score improvement (initial={}, final={}, improvement={})",
        out_a.report.initial_score,
        out_a.report.final_score,
        out_a.report.score_improvement
    );
    assert!(
        out_a.report.final_lookdev.palette_alignment
            > out_a.report.initial_lookdev.palette_alignment,
        "palette alignment should improve: {} -> {}",
        out_a.report.initial_lookdev.palette_alignment,
        out_a.report.final_lookdev.palette_alignment
    );
    assert!(
        out_a.report.final_lookdev.proportion_similarity
            > out_a.report.initial_lookdev.proportion_similarity,
        "proportion similarity should improve: {} -> {}",
        out_a.report.initial_lookdev.proportion_similarity,
        out_a.report.final_lookdev.proportion_similarity
    );

    // 4. MaterialGraph carries valid ColorRamp stops and JSON audit trail round-trips cleanly.
    assert!(
        out_a
            .report
            .material_graph
            .nodes
            .contains_key("palette_ramp")
    );
    let json = serde_json::to_string_pretty(&out_a.report).expect("serialize refine report");
    let parsed: mesh_render::RefineReport =
        serde_json::from_str(&json).expect("deserialize refine report");
    assert_eq!(parsed.final_score, out_a.report.final_score);
}
