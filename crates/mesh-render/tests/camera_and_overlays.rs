#![forbid(unsafe_code)]

use mesh_model::{
    Operation, PolyMesh, Primitive,
    assembly::Frame,
    character_skin::{self, Bone, BoneCapsule, Pose},
    moldpack::PackSocket,
};
use mesh_render::{
    CameraOverride, CameraView, ColliderOverlayMesh, OverlayFlags, RenderOptions,
    RenderOverlayData, RoleLabel, ShadingMode, SocketOverlay, render_png,
};
use std::collections::BTreeMap;

fn make_box(size: [f32; 3]) -> PolyMesh {
    let plan = mesh_model::plan(
        &PolyMesh::default(),
        &Operation::Primitive(Primitive::Box { size }),
    )
    .expect("box plan");
    mesh_model::evaluate_reference(&plan).expect("box mesh")
}

fn make_pocketed_block() -> (PolyMesh, Vec<mesh_model::FaceId>) {
    let base = make_box([4.0, 2.0, 2.0]);
    let top_faces = mesh_model::select_normal(&base, [0.0, 0.0, 1.0], 0.99).expect("top");
    let top = top_faces[0];
    let inset_plan = mesh_model::plan(
        &base,
        &Operation::Inset {
            face: top,
            distance: 0.55,
        },
    )
    .expect("inset plan");
    let inset_mesh = mesh_model::evaluate_reference(&inset_plan).expect("inset mesh");
    let cap_face = inset_plan.output_roles["cap"][0];
    let ext_plan = mesh_model::plan(
        &inset_mesh,
        &Operation::Extrude {
            faces: vec![cap_face],
            offset: [0.0, 0.0, -0.6],
        },
    )
    .expect("pocket extrude plan");
    let mesh = mesh_model::evaluate_reference(&ext_plan).expect("pocket mesh");
    let pocket_faces = ext_plan
        .output_roles
        .values()
        .flatten()
        .copied()
        .collect::<Vec<_>>();
    (mesh, pocket_faces)
}

fn decode_rgba(png_bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    assert_eq!(&png_bytes[0..8], b"\x89PNG\r\n\x1a\n", "invalid PNG header");
    let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
    let mut reader = decoder.read_info().expect("valid png header");
    let mut buf = vec![0u8; reader.output_buffer_size().expect("png buffer size")];
    let info = reader.next_frame(&mut buf).expect("valid png frame");
    buf.truncate(info.buffer_size());
    (info.width, info.height, buf)
}

fn diff_pixel_count(a: &[u8], b: &[u8]) -> usize {
    assert_eq!(a.len(), b.len());
    a.as_chunks::<4>()
        .0
        .iter()
        .zip(b.as_chunks::<4>().0.iter())
        .filter(|(pa, pb)| {
            let dr = pa[0].abs_diff(pb[0]);
            let dg = pa[1].abs_diff(pb[1]);
            let db = pa[2].abs_diff(pb[2]);
            dr > 4 || dg > 4 || db > 4
        })
        .count()
}

fn make_test_skin(mesh: &PolyMesh) -> character_skin::Definition {
    let bones = vec![
        Bone {
            name: "root".into(),
            parent: None,
            rest_local: Frame {
                translation: [0.0, 0.0, -0.4],
                rotation: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            },
        },
        Bone {
            name: "spine".into(),
            parent: Some(0),
            rest_local: Frame {
                translation: [0.0, 0.0, 0.45],
                rotation: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            },
        },
        Bone {
            name: "head".into(),
            parent: Some(1),
            rest_local: Frame {
                translation: [0.0, 0.0, 0.55],
                rotation: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            },
        },
        Bone {
            name: "arm_r".into(),
            parent: Some(1),
            rest_local: Frame {
                translation: [0.65, 0.0, 0.15],
                rotation: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            },
        },
    ];
    let weights = vec![
        vec![character_skin::Influence {
            bone: 0,
            weight: 1.0,
        }];
        mesh.vertices.len()
    ];
    character_skin::bind(mesh, 1, bones, weights).expect("valid skin binding")
}

#[test]
fn standard_three_quarter_and_quad_sheet_are_deterministic() {
    let mesh = make_box([2.0, 1.2, 0.8]);
    let opts_34 = RenderOptions {
        view: CameraView::ThreeQuarter,
        size: 160,
        ..Default::default()
    };
    let a = render_png(&mesh, &opts_34).expect("three_quarter render A");
    let b = render_png(&mesh, &opts_34).expect("three_quarter render B");
    assert_eq!(a.png_bytes, b.png_bytes, "render_png must be bit-exact");
    let (w, h, _) = decode_rgba(&a.png_bytes);
    assert_eq!((w, h), (160, 160));

    let opts_quad = RenderOptions {
        view: CameraView::QuadSheet,
        size: 192,
        ..Default::default()
    };
    let q = render_png(&mesh, &opts_quad).expect("quad_sheet render");
    let (qw, qh, _) = decode_rgba(&q.png_bytes);
    assert_eq!((qw, qh), (192, 192));
}

#[test]
fn custom_camera_eye_and_target_changes_framing_in_ortho_and_perspective() {
    let (mesh, _) = make_pocketed_block();

    for perspective in [false, true] {
        let baseline = render_png(
            &mesh,
            &RenderOptions {
                view: CameraView::ThreeQuarter,
                size: 160,
                annotate: false,
                perspective,
                ..Default::default()
            },
        )
        .expect("baseline render");

        let custom = render_png(
            &mesh,
            &RenderOptions {
                view: CameraView::ThreeQuarter,
                size: 160,
                annotate: false,
                perspective,
                camera: CameraOverride {
                    camera_eye: Some([-3.2, 2.8, 3.6]),
                    camera_target: Some([0.6, 0.0, 0.4]),
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .expect("custom camera render");

        let (_, _, base_rgba) = decode_rgba(&baseline.png_bytes);
        let (_, _, custom_rgba) = decode_rgba(&custom.png_bytes);
        let changed = diff_pixel_count(&base_rgba, &custom_rgba);
        assert!(
            changed > 500,
            "expected custom camera (perspective={perspective}) to visibly change output, changed={changed}"
        );
    }

    // Eye-only and target-only fallbacks both produce valid PNGs.
    let eye_only = render_png(
        &mesh,
        &RenderOptions {
            size: 128,
            camera: CameraOverride {
                camera_eye: Some([0.0, -5.0, 1.5]),
                ..Default::default()
            },
            ..Default::default()
        },
    )
    .expect("eye-only render");
    decode_rgba(&eye_only.png_bytes);

    let target_only = render_png(
        &mesh,
        &RenderOptions {
            size: 128,
            camera: CameraOverride {
                camera_target: Some([1.0, 0.0, 0.2]),
                ..Default::default()
            },
            ..Default::default()
        },
    )
    .expect("target-only render");
    decode_rgba(&target_only.png_bytes);

    // Coincident eye and target must be rejected cleanly.
    let err = render_png(
        &mesh,
        &RenderOptions {
            size: 128,
            camera: CameraOverride {
                camera_eye: Some([1.0, 2.0, 3.0]),
                camera_target: Some([1.0, 2.0, 3.0]),
                ..Default::default()
            },
            ..Default::default()
        },
    );
    assert!(
        err.is_err(),
        "coincident camera_eye and camera_target must error"
    );
}

#[test]
fn focus_role_frames_local_region_tightly() {
    let (mesh, pocket_faces) = make_pocketed_block();
    assert!(!pocket_faces.is_empty());

    let baseline = render_png(
        &mesh,
        &RenderOptions {
            view: CameraView::ThreeQuarter,
            size: 160,
            annotate: false,
            ..Default::default()
        },
    )
    .expect("baseline full mesh render");

    let focused = render_png(
        &mesh,
        &RenderOptions {
            view: CameraView::ThreeQuarter,
            size: 160,
            annotate: false,
            camera: CameraOverride::from_role_entities("$pocket", &mesh, &pocket_faces, &[], &[]),
            ..Default::default()
        },
    )
    .expect("focused $pocket render");

    let (_, _, base_rgba) = decode_rgba(&baseline.png_bytes);
    let (_, _, focus_rgba) = decode_rgba(&focused.png_bytes);
    let changed = diff_pixel_count(&base_rgba, &focus_rgba);
    assert!(
        changed > 400,
        "expected focus_role framing to zoom into $pocket region, changed={changed}"
    );

    // Also verify role_labels fallback when focus_bounds is omitted and QuadSheet support.
    let labels = [RoleLabel {
        name: "$corner_detail".into(),
        position: [1.8, 0.8, 0.9],
    }];
    let label_focus = render_png(
        &mesh,
        &RenderOptions {
            view: CameraView::QuadSheet,
            size: 192,
            role_labels: &labels,
            camera: CameraOverride {
                focus_role: Some("$corner_detail".into()),
                ..Default::default()
            },
            ..Default::default()
        },
    )
    .expect("quad_sheet focus_role label fallback");
    decode_rgba(&label_focus.png_bytes);
}

#[test]
fn debug_overlays_render_bones_colliders_and_sockets_visibly() {
    let mesh = make_box([1.2, 0.8, 2.0]);
    let skin = make_test_skin(&mesh);
    let hull = make_box([1.4, 1.0, 2.2]);
    let indexed_collider = ColliderOverlayMesh {
        positions: vec![
            [-0.7, -0.5, -1.1],
            [0.7, -0.5, -1.1],
            [0.0, 0.6, 1.1],
            [0.0, -0.6, 1.1],
        ],
        indices: vec![0, 1, 2, 0, 2, 3, 1, 3, 2, 0, 3, 1],
    };
    let capsules = vec![BoneCapsule {
        bone_index: 1,
        bone_name: "spine".into(),
        parent_bone: Some(0),
        start: [0.0, 0.0, 0.05],
        end: [0.0, 0.0, 0.6],
        radius: 0.32,
        mass_kg: 12.0,
        joint_limit: None,
    }];
    let pack_sockets = vec![PackSocket {
        name: "hand_r".into(),
        bone_index: 3,
        bone_name: "arm_r".into(),
        local_translation: [0.2, 0.0, 0.0],
        local_rotation_quat: [0.0, 0.0, 0.0, 1.0],
    }];
    let world_sockets = vec![SocketOverlay::from_frame(
        "back_mount",
        &Frame {
            translation: [0.0, -0.45, 0.3],
            rotation: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        },
    )];
    let mut bone_sockets = BTreeMap::new();
    bone_sockets.insert(
        "crown".into(),
        (
            "head".into(),
            Frame {
                translation: [0.0, 0.0, 0.25],
                rotation: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            },
        ),
    );
    let collider_refs = [&hull];

    let overlay_data = RenderOverlayData {
        skin: Some(&skin),
        pose: None,
        bone_world_frames: &[],
        collider_meshes: &collider_refs,
        indexed_colliders: &[indexed_collider],
        ragdoll_capsules: &capsules,
        pack_sockets: &pack_sockets,
        bone_sockets: Some(&bone_sockets),
        world_sockets: &world_sockets,
    };

    let base = render_png(
        &mesh,
        &RenderOptions {
            size: 192,
            annotate: false,
            shading: ShadingMode::Clay,
            ..Default::default()
        },
    )
    .expect("baseline without overlays");
    let (_, _, base_rgba) = decode_rgba(&base.png_bytes);

    let bones_out = render_png(
        &mesh,
        &RenderOptions {
            size: 192,
            annotate: false,
            overlays: OverlayFlags {
                show_bones: true,
                show_colliders: false,
                show_sockets: false,
            },
            overlay_data: overlay_data.clone(),
            ..Default::default()
        },
    )
    .expect("bones overlay render");
    let (_, _, bones_rgba) = decode_rgba(&bones_out.png_bytes);
    let bones_diff = diff_pixel_count(&base_rgba, &bones_rgba);
    assert!(
        bones_diff > 60,
        "expected show_bones to visibly draw skeleton pixels, diff={bones_diff}"
    );

    let colliders_out = render_png(
        &mesh,
        &RenderOptions {
            size: 192,
            annotate: false,
            overlays: OverlayFlags {
                show_bones: false,
                show_colliders: true,
                show_sockets: false,
            },
            overlay_data: overlay_data.clone(),
            ..Default::default()
        },
    )
    .expect("colliders overlay render");
    let (_, _, colliders_rgba) = decode_rgba(&colliders_out.png_bytes);
    let colliders_diff = diff_pixel_count(&base_rgba, &colliders_rgba);
    assert!(
        colliders_diff > 200,
        "expected show_colliders to visibly draw hull+capsule pixels, diff={colliders_diff}"
    );

    let sockets_out = render_png(
        &mesh,
        &RenderOptions {
            size: 192,
            annotate: false,
            overlays: OverlayFlags {
                show_bones: false,
                show_colliders: false,
                show_sockets: true,
            },
            overlay_data: overlay_data.clone(),
            ..Default::default()
        },
    )
    .expect("sockets overlay render");
    let (_, _, sockets_rgba) = decode_rgba(&sockets_out.png_bytes);
    let sockets_diff = diff_pixel_count(&base_rgba, &sockets_rgba);
    assert!(
        sockets_diff > 40,
        "expected show_sockets to visibly draw XYZ triad pixels, diff={sockets_diff}"
    );

    // Combined overlays in perspective mode + QuadSheet + CharacterTurnaround.
    for view in [
        CameraView::ThreeQuarter,
        CameraView::QuadSheet,
        CameraView::CharacterTurnaround,
    ] {
        let combined = render_png(
            &mesh,
            &RenderOptions {
                view,
                size: 192,
                perspective: view == CameraView::ThreeQuarter,
                overlays: OverlayFlags {
                    show_bones: true,
                    show_colliders: true,
                    show_sockets: true,
                },
                overlay_data: overlay_data.clone(),
                ..Default::default()
            },
        )
        .expect("combined overlays render");
        decode_rgba(&combined.png_bytes);
    }

    // Verify posed skeleton moves bone overlay pixels compared to bind pose.
    let mut posed_locals: Vec<Frame> = skin.bones.iter().map(|b| b.rest_local.clone()).collect();
    posed_locals[3].translation = [0.95, 0.35, 0.45];
    let pose = Pose {
        local_transforms: posed_locals,
        morph_weights: BTreeMap::new(),
    };
    let posed_overlay_data = RenderOverlayData {
        pose: Some(&pose),
        ..overlay_data
    };
    let posed_bones = render_png(
        &mesh,
        &RenderOptions {
            size: 192,
            annotate: false,
            overlays: OverlayFlags {
                show_bones: true,
                show_colliders: false,
                show_sockets: true,
            },
            overlay_data: posed_overlay_data,
            ..Default::default()
        },
    )
    .expect("posed overlay render");
    let (_, _, posed_rgba) = decode_rgba(&posed_bones.png_bytes);
    let pose_diff = diff_pixel_count(&bones_rgba, &posed_rgba);
    assert!(
        pose_diff > 30,
        "expected posed bone/socket overlays to move relative to bind pose, diff={pose_diff}"
    );
}
