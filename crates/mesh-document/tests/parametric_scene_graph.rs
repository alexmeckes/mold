use mesh_document::{
    Command, Document, Executor, GameAssetState, MateConstraint, SceneGraph, SceneNode,
    program::{self, Action, MAX_EXPR_DEPTH, Parameter, Program, Scalar, ScalarExpr, Step},
};
use mesh_model::assembly::Frame;
use mesh_model::{Operation, OperationPlan, PolyMesh, Primitive, evaluate_reference, plan};
use std::collections::{BTreeMap, BTreeSet};

struct RefExec;
impl Executor for RefExec {
    fn backend_name(&self) -> &str {
        "reference"
    }
    fn execute(&mut self, op_plan: &OperationPlan) -> Result<PolyMesh, String> {
        evaluate_reference(op_plan).map_err(|e| e.to_string())
    }
    fn accepts_reference_output(&self) -> bool {
        true
    }
    fn execute_planned(
        &mut self,
        op_plan: &OperationPlan,
        reference_output: Option<PolyMesh>,
    ) -> Result<PolyMesh, mesh_document::ExecutionFailure> {
        if let Some(mesh) = reference_output {
            return Ok(mesh);
        }
        evaluate_reference(op_plan).map_err(mesh_document::ExecutionFailure::Model)
    }
}

fn make_box(size: [f32; 3]) -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size }),
        )
        .unwrap(),
    )
    .unwrap()
}

fn make_cylinder(radius: f32, height: f32) -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Cylinder {
                radius,
                height,
                segments: 16,
            }),
        )
        .unwrap(),
    )
    .unwrap()
}

fn mesh_bounds_z(mesh: &PolyMesh) -> (f32, f32) {
    let mut lo = f32::INFINITY;
    let mut hi = f32::NEG_INFINITY;
    for p in mesh.vertices.values() {
        lo = lo.min(p[2]);
        hi = hi.max(p[2]);
    }
    (lo, hi)
}

fn mesh_bounds_x(mesh: &PolyMesh) -> (f32, f32) {
    let mut lo = f32::INFINITY;
    let mut hi = f32::NEG_INFINITY;
    for p in mesh.vertices.values() {
        lo = lo.min(p[0]);
        hi = hi.max(p[0]);
    }
    (lo, hi)
}

#[test]
fn expression_scalars_evaluate_inspect_dependencies_and_drive_live_program() {
    // 1. Direct AST evaluation: width - 2.0 * wall_thickness
    let inner_width = Scalar::sub(
        Scalar::param("width"),
        Scalar::mul(Scalar::literal(2.0), Scalar::param("wall_thickness")),
    );
    let params = BTreeMap::from([
        ("width".to_owned(), 10.0),
        ("wall_thickness".to_owned(), 1.25),
        ("radius".to_owned(), 3.0),
        ("height".to_owned(), 4.0),
    ]);
    assert!((inner_width.eval(&params).unwrap() - 7.5).abs() < 1e-12);
    assert_eq!(
        inner_width.dependencies(),
        BTreeSet::from(["wall_thickness".to_owned(), "width".to_owned()])
    );

    // 2. Nested min / max / clamp / neg / div.
    let clamped_r = Scalar::clamp(
        Scalar::min(
            Scalar::param("radius"),
            Scalar::mul(Scalar::param("height"), Scalar::literal(0.45)),
        ),
        Scalar::literal(0.2),
        Scalar::div(Scalar::param("width"), Scalar::literal(4.0)),
    );
    // min(3.0, 4.0 * 0.45 = 1.8) = 1.8, clamped to [0.2, 2.5] -> 1.8.
    assert!((clamped_r.eval(&params).unwrap() - 1.8).abs() < 1e-12);

    let negated = Scalar::max(
        Scalar::neg(Scalar::param("wall_thickness")),
        Scalar::literal(-0.5),
    );
    assert!((negated.eval(&params).unwrap() - (-0.5)).abs() < 1e-12);

    // 3. Division by zero, invalid clamp bounds, and depth overflow rejected.
    let div_zero = Scalar::div(
        Scalar::param("width"),
        Scalar::sub(Scalar::param("radius"), Scalar::literal(3.0)),
    );
    assert!(div_zero.eval(&params).is_err());

    let bad_clamp = Scalar::clamp(
        Scalar::literal(1.0),
        Scalar::literal(5.0),
        Scalar::literal(2.0),
    );
    assert!(bad_clamp.eval(&params).is_err());

    let mut deep = Scalar::literal(1.0);
    for _ in 0..=MAX_EXPR_DEPTH {
        deep = Scalar::neg(deep);
    }
    assert!(deep.eval(&params).is_err());

    // 4. JSON roundtrip preserves legacy Literal/Parameter and new Expr cleanly.
    let json_expr = serde_json::to_string(&inner_width).unwrap();
    let decoded: Scalar = serde_json::from_str(&json_expr).unwrap();
    assert_eq!(decoded, inner_width);
    let legacy_lit: Scalar = serde_json::from_str("4.25").unwrap();
    assert_eq!(legacy_lit, Scalar::Literal(4.25));
    let legacy_param: Scalar =
        serde_json::from_str(r#"{"parameter":"width","scale":0.5,"offset":1.0}"#).unwrap();
    assert!(matches!(legacy_param, Scalar::Parameter(_)));
    assert!(matches!(decoded, Scalar::Expr(ScalarExpr::Sub { .. })));

    // 5. Parametric Document driven by expression Scalars + Program::append_step_live.
    let mut exec = RefExec;
    let mut doc = Document::new(PolyMesh::default()).unwrap();
    let program = Program {
        version: 1,
        parameters: BTreeMap::from([
            (
                "width".into(),
                Parameter {
                    value: 4.0,
                    min: 2.0,
                    max: 12.0,
                },
            ),
            (
                "wall".into(),
                Parameter {
                    value: 0.5,
                    min: 0.1,
                    max: 1.5,
                },
            ),
        ]),
        steps: vec![Step {
            name: "outer_box".into(),
            action: Action::Box {
                size: [
                    Scalar::sub(
                        Scalar::param("width"),
                        Scalar::mul(Scalar::literal(2.0), Scalar::param("wall")),
                    ),
                    Scalar::literal(2.0),
                    Scalar::literal(1.5),
                ],
            },
        }],
    };
    let prep = doc
        .prepare_commands(
            "def_prog",
            vec![Command::DefineProgram { program }],
            &mut exec,
        )
        .unwrap();
    doc.commit(prep).unwrap();
    let (x0, x1) = mesh_bounds_x(doc.mesh());
    // width - 2 * wall = 4.0 - 1.0 = 3.0 -> [-1.5, 1.5].
    assert!(
        ((x1 - x0) - 3.0).abs() < 1e-4,
        "expected width 3.0, got {}",
        x1 - x0
    );

    // Append a live parametric step (chamfer/bevel or cylinder cut or material tag) without baking!
    let live_step = Step {
        name: "paint_top".into(),
        action: Action::Edit {
            target: program::Target {
                source: program::Source::Query {
                    query: mesh_model::queries::Query::Normal {
                        direction: [0.0, 0.0, 1.0],
                        min_dot: 0.9,
                    },
                },
                entity_kind: mesh_document::EntityKind::Face,
                min_count: 1,
                max_count: 1,
            },
            operation: program::Edit::SetMaterial { material: 7 },
        },
    };
    doc.append_program_step_live("append_live", live_step, &mut exec)
        .unwrap();
    assert!(
        doc.content().program.is_some(),
        "live append must keep program active without baking"
    );
    assert!(doc.mesh().faces.values().any(|f| f.material == 7));

    // Reject duplicate step name atomically without mutating program.
    let mut prog_copy = doc.content().program.as_ref().unwrap().definition.clone();
    let dup = Step {
        name: "paint_top".into(),
        action: Action::Box {
            size: [
                Scalar::literal(1.0),
                Scalar::literal(1.0),
                Scalar::literal(1.0),
            ],
        },
    };
    assert!(prog_copy.append_step_live(dup).is_err());
    assert_eq!(prog_copy.steps.len(), 2);

    // Updating parameters regenerates both original expression box AND live-appended step!
    let prep_resize = doc
        .prepare_commands(
            "resize_prog",
            vec![Command::SetParameters {
                values: BTreeMap::from([("width".into(), 6.0), ("wall".into(), 0.25)]),
            }],
            &mut exec,
        )
        .unwrap();
    doc.commit(prep_resize).unwrap();
    let (rx0, rx1) = mesh_bounds_x(doc.mesh());
    // 6.0 - 2 * 0.25 = 5.5
    assert!(
        ((rx1 - rx0) - 5.5).abs() < 1e-4,
        "expected resized width 5.5, got {}",
        rx1 - rx0
    );
    assert!(doc.mesh().faces.values().any(|f| f.material == 7));
}

#[test]
fn transactional_scene_graph_supports_mates_hierarchy_undo_redo_and_geombin_roundtrip() {
    let mut exec = RefExec;
    let base_mesh = make_box([4.0, 4.0, 1.0]); // z in [-0.5, 0.5]
    let block_mesh = make_box([1.0, 1.0, 1.0]); // z in [-0.5, 0.5]
    let peg_mesh = make_cylinder(0.25, 1.2); // axis along Z, centered at origin
    let marker_mesh = make_box([0.2, 0.2, 0.2]);

    let mut doc = Document::new(base_mesh.clone()).unwrap();

    // 1. Insert base_plate at world z = +2.0 (so its top face is at world z = +2.5).
    doc.upsert_scene_node(
        "add_base",
        SceneNode {
            name: "base_plate".into(),
            parent: None,
            mesh: base_mesh,
            local_transform: Frame {
                translation: [0.0, 0.0, 2.0],
                ..Frame::default()
            },
            game_assets: GameAssetState::default(),
            mate: None,
        },
        &mut exec,
    )
    .unwrap();

    // 2. Insert child_block (parented to base_plate) and mate FaceToFace with gap = 0.05.
    doc.upsert_scene_node(
        "add_block",
        SceneNode {
            name: "top_block".into(),
            parent: Some("base_plate".into()),
            mesh: block_mesh,
            local_transform: Frame::default(),
            game_assets: GameAssetState::default(),
            mate: None,
        },
        &mut exec,
    )
    .unwrap();

    doc.apply_mate_constraint(
        "mate_face_to_face",
        "top_block",
        MateConstraint::FaceToFace {
            target_node: "base_plate".into(),
            source_normal: [1.0, 0.0, 0.0], // rotate +X face to oppose +Z (i.e., point -Z)
            target_face_point: [0.5, -0.25, 0.5], // local top face of base_plate -> world (0.5, -0.25, 2.5)
            target_face_normal: [0.0, 0.0, 1.0],
            gap: 0.05,
        },
        &mut exec,
    )
    .unwrap();

    let worlds = doc.resolve_world_transforms().unwrap();
    let block_world = &worlds["top_block"];
    // Block has side length 1.0 (half-extent 0.5), seated at z = 2.5 + 0.05 -> center z = 3.05!
    assert!((block_world.translation[0] - 0.5).abs() < 1e-4);
    assert!((block_world.translation[1] - (-0.25)).abs() < 1e-4);
    assert!((block_world.translation[2] - 3.05).abs() < 1e-4);
    // Transformed source_normal [1, 0, 0] must point along -Z [0, 0, -1].
    let mapped_n = [
        block_world.rotation[0][0],
        block_world.rotation[1][0],
        block_world.rotation[2][0],
    ];
    assert!(mapped_n[0].abs() < 1e-4 && mapped_n[1].abs() < 1e-4);
    assert!((mapped_n[2] - (-1.0)).abs() < 1e-4);

    // 3. Insert peg and apply Coaxial mate aligning its Z axis to base_plate's +X axis at axial_offset = 1.5.
    doc.upsert_scene_node(
        "add_peg",
        SceneNode {
            name: "horizontal_peg".into(),
            parent: None,
            mesh: peg_mesh,
            local_transform: Frame::default(),
            game_assets: GameAssetState::default(),
            mate: None,
        },
        &mut exec,
    )
    .unwrap();
    doc.apply_mate_constraint(
        "mate_coaxial",
        "horizontal_peg",
        MateConstraint::Coaxial {
            target_node: "base_plate".into(),
            source_axis: [0.0, 0.0, 1.0],
            target_axis_origin: [0.0, 1.0, 0.0], // world (0, 1, 2)
            target_axis_dir: [1.0, 0.0, 0.0],
            axial_offset: 1.5,
        },
        &mut exec,
    )
    .unwrap();
    let worlds2 = doc.resolve_world_transforms().unwrap();
    let peg_world = &worlds2["horizontal_peg"];
    assert!((peg_world.translation[0] - 1.5).abs() < 1e-4);
    assert!((peg_world.translation[1] - 1.0).abs() < 1e-4);
    assert!((peg_world.translation[2] - 2.0).abs() < 1e-4);
    // Local Z axis (column 2) must now point along +X [1, 0, 0].
    let mapped_z = [
        peg_world.rotation[0][2],
        peg_world.rotation[1][2],
        peg_world.rotation[2][2],
    ];
    assert!(
        (mapped_z[0] - 1.0).abs() < 1e-4 && mapped_z[1].abs() < 1e-4 && mapped_z[2].abs() < 1e-4
    );

    // 4. Insert marker and apply SnapToSurface (BVH raycast downward onto base_plate top at z = 2.5).
    doc.upsert_scene_node(
        "add_marker",
        SceneNode {
            name: "surface_marker".into(),
            parent: None,
            mesh: marker_mesh,
            local_transform: Frame::default(),
            game_assets: GameAssetState::default(),
            mate: None,
        },
        &mut exec,
    )
    .unwrap();
    doc.apply_mate_constraint(
        "mate_snap",
        "surface_marker",
        MateConstraint::SnapToSurface {
            target_node: "base_plate".into(),
            ray_origin: [-1.0, 0.75, 10.0],
            ray_dir: [0.0, 0.0, -1.0],
            normal_align: true,
            offset: 0.1,
        },
        &mut exec,
    )
    .unwrap();
    let worlds3 = doc.resolve_world_transforms().unwrap();
    let marker_world = &worlds3["surface_marker"];
    // Hits top face at (-1.0, 0.75, 2.5) with +Z normal, offset +0.1 -> (-1.0, 0.75, 2.6).
    assert!((marker_world.translation[0] - (-1.0)).abs() < 1e-4);
    assert!((marker_world.translation[1] - 0.75).abs() < 1e-4);
    assert!((marker_world.translation[2] - 2.6).abs() < 1e-4);

    // 5. Removing parent while child exists is rejected; cycle graph is rejected.
    assert!(
        doc.remove_scene_node("bad_rm_parent", "base_plate", &mut exec)
            .is_err()
    );
    let mut cyclic = SceneGraph::default();
    cyclic.nodes.insert(
        "a".into(),
        SceneNode {
            name: "a".into(),
            parent: Some("b".into()),
            mesh: make_box([1.0; 3]),
            local_transform: Frame::default(),
            game_assets: GameAssetState::default(),
            mate: None,
        },
    );
    cyclic.nodes.insert(
        "b".into(),
        SceneNode {
            name: "b".into(),
            parent: Some("a".into()),
            mesh: make_box([1.0; 3]),
            local_transform: Frame::default(),
            game_assets: GameAssetState::default(),
            mate: None,
        },
    );
    assert!(
        doc.apply_scene_graph("bad_cycle", cyclic, &mut exec)
            .is_err()
    );

    // 6. Atomic Undo / Redo restores exact pre-mate and post-mate scene graph state.
    let before_undo = doc.scene_graph().clone();
    doc.undo().unwrap();
    assert!(doc.scene_graph().nodes["surface_marker"].mate.is_none());
    assert_eq!(
        doc.scene_graph().nodes["surface_marker"].local_transform,
        Frame::default()
    );
    doc.redo().unwrap();
    assert_eq!(doc.scene_graph(), &before_undo);

    // 7. GEOMBIN1 binary checkpoint roundtrip preserves full scene graph + mates + undo history
    // while keeping GEOMBIN1 v3 wire compatibility.
    let (bin, report) = doc.to_binary().unwrap();
    assert_eq!(&bin[0..8], b"GEOMBIN1");
    assert_eq!(u32::from_le_bytes(bin[8..12].try_into().unwrap()), 3);
    assert!(report.unique_meshes >= 3);

    let mut restored = Document::from_binary(&bin).unwrap();
    assert_eq!(restored.scene_graph(), doc.scene_graph());
    assert_eq!(
        restored.resolve_world_transforms().unwrap(),
        doc.resolve_world_transforms().unwrap()
    );
    let (z0, z1) = mesh_bounds_z(&restored.scene_graph().nodes["base_plate"].mesh);
    assert!((z1 - z0 - 1.0).abs() < 1e-5);

    // Undo still works seamlessly on the restored document!
    restored.undo().unwrap();
    assert!(
        restored.scene_graph().nodes["surface_marker"]
            .mate
            .is_none()
    );
    restored.redo().unwrap();
    assert_eq!(restored.scene_graph(), doc.scene_graph());
}
