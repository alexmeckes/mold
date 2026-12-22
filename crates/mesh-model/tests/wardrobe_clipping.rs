//! Integration tests for modular character wardrobe, body-region masking, equipment fitting,
//! shared slot/texel-density validation, and pose-swept clipping audit + auto-pushout.

use mesh_model::{
    FaceId, PolyMesh,
    character_skin::{
        self, AnimationPreset, AutoSkinOptions, CharacterSkin, MorphDelta, MorphTarget, RigPreset,
        auto_bind, preset_bones, procedural_clip,
    },
    game::{
        CharacterArchetype, CharacterBaseOptions, CharacterPose, EquipmentPieceInput,
        EquipmentSlot, EquipmentValidationOptions, FitEquipmentOptions, GarmentShellOptions,
        MaskBodyRegionsOptions, PoseClippingOptions, ResolveClippingOptions, SkinningEvalMode,
        SmartUvOptions, audit_pose_clipping, build_character_base, extract_garment_shell,
        fit_equipment_to_body, mask_body_regions, resolve_pose_clipping, smart_unwrap_and_pack,
        validate_equipment_set,
    },
};

fn build_rigged_hero_with_clips() -> (mesh_model::game::CharacterBaseResult, CharacterSkin) {
    let base = build_character_base(&CharacterBaseOptions {
        archetype: CharacterArchetype::Heroic,
        pose: CharacterPose::APose,
        height: 1.80,
        resolution: 20,
        ..CharacterBaseOptions::default()
    })
    .expect("heroic character base builds");

    let bones =
        preset_bones(&base.mesh, RigPreset::HeroBiped, None).expect("hero biped preset bones");
    let mut skin = auto_bind(&base.mesh, 0, bones, &AutoSkinOptions::default())
        .expect("biped auto_bind succeeds")
        .definition;

    // Add a deterministic morph target touching both torso and head vertices so remapping is tested!
    let mut deltas = Vec::new();
    for (ord, (_vid, pos)) in base.mesh.vertices.iter().enumerate() {
        if pos[2] > 1.50 || (pos[2] > 0.95 && pos[2] < 1.35) {
            deltas.push(MorphDelta {
                vertex: ord as u32,
                offset: [0.0, -0.015, 0.005],
            });
        }
    }
    skin.morph_targets.push(MorphTarget {
        name: "heroic_breath".into(),
        deltas,
    });

    // Attach WalkCycle and AttackSwing procedural clips directly onto the skeleton
    let walk = procedural_clip(&skin, AnimationPreset::WalkCycle, 1.0, 1.0, None)
        .expect("WalkCycle clip builds");
    let attack = procedural_clip(&skin, AnimationPreset::AttackSwing, 0.8, 1.0, None)
        .expect("AttackSwing clip builds");
    skin.clips = vec![walk, attack];
    character_skin::validate(&base.mesh, 0, &skin).expect("initial hero skin validates");
    (base, skin)
}

#[test]
fn mask_body_regions_culls_torso_and_remaps_skin_and_morphs() {
    let (base, skin) = build_rigged_hero_with_clips();
    assert!(
        base.role_faces.contains_key("torso"),
        "character base must expose 'torso' semantic face role: {:?}",
        base.role_faces.keys().collect::<Vec<_>>()
    );
    let orig_morph_deltas = skin.morph_targets[0].deltas.len();

    let masked = mask_body_regions(
        &base.mesh,
        &skin,
        &base.role_faces,
        &MaskBodyRegionsOptions {
            masked_roles: vec!["$torso".into()],
            occupied_slots: vec![EquipmentSlot::Chest],
            target_revision: 7,
        },
    )
    .expect("mask_body_regions succeeds");

    assert!(
        masked.report.culled_faces > 0,
        "must cull hidden torso faces"
    );
    assert!(
        masked.report.removed_vertices > 0,
        "must remove orphaned vertices"
    );
    assert_eq!(
        masked.report.surviving_faces,
        masked.report.original_faces - masked.report.culled_faces
    );
    assert_eq!(masked.report.surviving_vertices, masked.mesh.vertices.len());
    assert_eq!(masked.skin.weights.len(), masked.mesh.vertices.len());
    assert_eq!(masked.skin.morph_targets.len(), 1);
    assert!(
        masked.report.surviving_morph_deltas < orig_morph_deltas
            && masked.report.surviving_morph_deltas > 0,
        "morph deltas on culled torso should drop while surviving head deltas remain"
    );
    assert!(
        !masked.role_faces.contains_key("torso"),
        "culled torso role should have no surviving faces"
    );
    character_skin::validate(&masked.mesh, 7, &masked.skin)
        .expect("remapped masked body skin must validate cleanly");
    println!(
        "[metric:mask_body_regions] faces={}->{}, culled={}, verts={}->{} (removed={}), morph_deltas={}->{}",
        masked.report.original_faces,
        masked.report.surviving_faces,
        masked.report.culled_faces,
        masked.report.original_vertices,
        masked.report.surviving_vertices,
        masked.report.removed_vertices,
        orig_morph_deltas,
        masked.report.surviving_morph_deltas,
    );
}

#[test]
fn fit_equipment_to_body_and_validate_equipment_set() {
    let (mut base, skin) = build_rigged_hero_with_clips();
    // Unwrap body UV0 so texel density validation has real UV triangles
    let body_faces: Vec<FaceId> = base.mesh.faces.keys().copied().collect();
    smart_unwrap_and_pack(&mut base.mesh, &body_faces, &SmartUvOptions::default())
        .expect("body smart UV unwrap succeeds");
    let mut body_skin =
        character_skin::bind(&base.mesh, 0, skin.bones.clone(), skin.weights.clone())
            .expect("rebound unwrapped body skin");
    body_skin.morph_targets = skin.morph_targets.clone();
    body_skin.clips = skin.clips.clone();

    // Extract a rough chestplate shell and intentionally shrink it inward so some vertices poke inside body!
    let torso_faces = base.role_faces.get("torso").expect("torso role exists");
    let mut rough_chestplate = extract_garment_shell(
        &base.mesh,
        torso_faces,
        &GarmentShellOptions {
            ease: 0.012,
            thickness: 0.008,
            ..GarmentShellOptions::default()
        },
    )
    .expect("extract_garment_shell succeeds")
    .mesh;
    // Compress X/Y inward by 15% around torso center so fitting must push it cleanly outward!
    for pos in rough_chestplate.vertices.values_mut() {
        pos[0] *= 0.85;
        pos[1] *= 0.85;
    }
    let chest_faces: Vec<FaceId> = rough_chestplate.faces.keys().copied().collect();
    smart_unwrap_and_pack(
        &mut rough_chestplate,
        &chest_faces,
        &SmartUvOptions::default(),
    )
    .expect("chestplate smart UV unwrap succeeds");

    let fitted = fit_equipment_to_body(
        &rough_chestplate,
        &base.mesh,
        &body_skin,
        &FitEquipmentOptions {
            min_clearance: 0.010,
            shrinkwrap_strength: 0.5,
            smooth_iterations: 2,
            target_revision: 3,
            ..FitEquipmentOptions::default()
        },
    )
    .expect("fit_equipment_to_body succeeds");

    assert!(
        fitted.report.vertices_pushed_outward > 0,
        "compressed chestplate must have vertices pushed outward: {:?}",
        fitted.report
    );
    assert!(
        fitted.report.min_clearance_after >= 0.009,
        "fitted chestplate must satisfy min_clearance: {:?}",
        fitted.report
    );
    character_skin::validate(&fitted.mesh, 3, &fitted.skin)
        .expect("fitted chestplate skin must validate cleanly");

    // Validate shared skeleton, Kiln Y-up socket parity, and texel density consistency!
    let body_piece = EquipmentPieceInput {
        name: "base_body".into(),
        mesh: &base.mesh,
        skin: Some(&body_skin),
        texture_size: [1024, 1024],
    };
    let chest_piece = EquipmentPieceInput {
        name: "chestplate".into(),
        mesh: &fitted.mesh,
        skin: Some(&fitted.skin),
        texture_size: [512, 512],
    };
    // Unmodified character_base sockets now directly match HeroBiped's +X=left / -X=right chirality!
    let validation = validate_equipment_set(
        &body_piece,
        &body_skin,
        &[chest_piece],
        &base.sockets,
        &EquipmentValidationOptions {
            max_texel_density_ratio: 4.0,
            max_socket_bone_distance: 0.35,
            require_kiln_basis_parity: true,
        },
    )
    .expect("validate_equipment_set executes");

    // Negative check: intentionally mirrored hand sockets must be flagged by validate_equipment_set!
    let mut mirrored_sockets = base.sockets.clone();
    for sock in &mut mirrored_sockets {
        if sock.bone_name == "hand_l" || sock.bone_name == "hand_r" {
            sock.position[0] = -sock.position[0];
        }
    }
    let bad_validation = validate_equipment_set(
        &body_piece,
        &body_skin,
        &[],
        &mirrored_sockets,
        &EquipmentValidationOptions {
            max_texel_density_ratio: 4.0,
            max_socket_bone_distance: 0.35,
            require_kiln_basis_parity: true,
        },
    )
    .expect("negative validate_equipment_set executes");
    assert!(
        !bad_validation.passed,
        "mirrored hand sockets must fail bone alignment check"
    );

    assert!(
        validation.skeleton_compatible,
        "fitted chestplate must share exact base skeleton"
    );
    assert!(
        validation
            .socket_checks
            .iter()
            .all(|s| s.kiln_basis_valid && s.bone_found),
        "all character sockets must pass Mold Z-up <-> Kiln Y-up parity: {:?}",
        validation.socket_checks
    );
    assert_eq!(validation.texel_densities.len(), 2);
    assert!(validation.texel_density_ratio >= 1.0);
    assert!(
        validation.passed,
        "fitted hero wardrobe set should pass validation: {:?}",
        validation.errors
    );
    println!(
        "[metric:fit_and_validate] min_clearance={:.4}m->{:.4}m, pushed={}/{}, max_disp={:.4}m, sockets={}, texel_ratio={:.2}x",
        fitted.report.min_clearance_before,
        fitted.report.min_clearance_after,
        fitted.report.vertices_pushed_outward,
        fitted.report.vertices_fitted,
        fitted.report.max_displacement,
        validation.socket_checks.len(),
        validation.texel_density_ratio,
    );
}

#[test]
fn pose_swept_clipping_catches_and_resolves_poke_through_deterministically() {
    let (base, body_skin) = build_rigged_hero_with_clips();
    let torso_faces = base.role_faces.get("torso").expect("torso role exists");
    let mut garment: PolyMesh = extract_garment_shell(
        &base.mesh,
        torso_faces,
        &GarmentShellOptions {
            ease: 0.010,
            thickness: 0.008,
            ..GarmentShellOptions::default()
        },
    )
    .expect("garment shell builds")
    .mesh;

    // Intentionally indent a patch of torso garment vertices inward so they poke into the body
    // across WalkCycle and AttackSwing poses!
    for pos in garment.vertices.values_mut() {
        if pos[2] > 1.05 && pos[2] < 1.32 && pos[0].abs() < 0.14 {
            pos[0] *= 0.80;
            pos[1] *= 0.72;
        }
    }

    let (garment_skin, _) = character_skin::transfer_skin_weights(
        &base.mesh,
        &body_skin,
        &garment,
        0,
        &character_skin::WeightTransferOptions::default(),
    )
    .expect("transfer_skin_weights succeeds");

    // 1. Audit must catch poke-through under both LBS and DQS across WalkCycle + AttackSwing!
    let lbs_opts = PoseClippingOptions {
        skinning: SkinningEvalMode::Lbs,
        sample_fractions: vec![0.0, 0.25, 0.5, 0.75],
        penetration_tolerance: 0.001,
        max_search_distance: 0.15,
        clip_names: Vec::new(),
    };
    let lbs_report = audit_pose_clipping(
        &base.mesh,
        &body_skin,
        &garment,
        &garment_skin,
        &body_skin.clips,
        &lbs_opts,
    )
    .expect("LBS pose clipping audit runs");
    assert!(
        !lbs_report.passed,
        "audit must detect intentional poke-through"
    );
    assert_eq!(lbs_report.frames_audited, 8);
    assert!(lbs_report.unique_penetrating_vertices > 0);
    assert!(lbs_report.worst_penetration_depth > 0.002);
    assert!(!lbs_report.top_offending_bones.is_empty());

    let dqs_report = audit_pose_clipping(
        &base.mesh,
        &body_skin,
        &garment,
        &garment_skin,
        &body_skin.clips,
        &PoseClippingOptions {
            skinning: SkinningEvalMode::Dqs,
            ..lbs_opts.clone()
        },
    )
    .expect("DQS pose clipping audit runs");
    assert!(
        !dqs_report.passed,
        "DQS audit must also detect poke-through"
    );

    // 2. Resolve must eliminate ALL poke-through across all 8 swept animation frames!
    let resolve_opts = ResolveClippingOptions {
        audit: lbs_opts,
        max_iterations: 8,
        safety_margin: 0.004,
        max_pushout_per_vertex: 0.09,
        laplacian_smooth_iterations: 1,
        laplacian_smooth_factor: 0.25,
        target_revision: 5,
    };
    let resolved_a = resolve_pose_clipping(
        &base.mesh,
        &body_skin,
        &garment,
        &garment_skin,
        &body_skin.clips,
        &resolve_opts,
    )
    .expect("resolve_pose_clipping succeeds");

    assert!(
        !resolved_a.before.passed,
        "before report must show clipping"
    );
    assert!(
        resolved_a.after.passed,
        "after report must have 0 penetrating vertices across all swept frames: before={:?}, after={:?}",
        resolved_a.before.unique_penetrating_vertices, resolved_a.after
    );
    assert_eq!(resolved_a.after.unique_penetrating_vertices, 0);
    assert!(resolved_a.iterations_run >= 1);
    assert!(resolved_a.vertices_adjusted > 0);
    character_skin::validate(&resolved_a.mesh, 5, &resolved_a.skin)
        .expect("resolved garment mesh and rebound skin must validate cleanly");

    // 3. Bit-exact determinism check!
    let resolved_b = resolve_pose_clipping(
        &base.mesh,
        &body_skin,
        &garment,
        &garment_skin,
        &body_skin.clips,
        &resolve_opts,
    )
    .expect("second resolve_pose_clipping succeeds");
    assert_eq!(resolved_a.mesh, resolved_b.mesh);
    assert_eq!(resolved_a.skin, resolved_b.skin);
    assert_eq!(resolved_a.before, resolved_b.before);
    assert_eq!(resolved_a.after, resolved_b.after);
    println!(
        "[metric:pose_clipping] frames={}, lbs_before_verts={} (worst={:.4}m), dqs_before_verts={} (worst={:.4}m) -> after_verts={} (worst={:.4}m), iters={}, adjusted={}, top_bone={}",
        resolved_a.after.frames_audited,
        lbs_report.unique_penetrating_vertices,
        lbs_report.worst_penetration_depth,
        dqs_report.unique_penetrating_vertices,
        dqs_report.worst_penetration_depth,
        resolved_a.after.unique_penetrating_vertices,
        resolved_a.after.worst_penetration_depth,
        resolved_a.iterations_run,
        resolved_a.vertices_adjusted,
        lbs_report
            .top_offending_bones
            .first()
            .map(|(name, count)| format!("{name}({count})"))
            .unwrap_or_else(|| "none".into()),
    );
}

#[test]
fn character_base_sockets_match_hero_biped_chirality() {
    for archetype in [
        CharacterArchetype::Heroic,
        CharacterArchetype::Stylized,
        CharacterArchetype::Athletic,
        CharacterArchetype::Stout,
    ] {
        for pose in [CharacterPose::APose, CharacterPose::TPose] {
            let mut base = build_character_base(&CharacterBaseOptions {
                archetype,
                pose,
                height: 1.80,
                resolution: 20,
                ..CharacterBaseOptions::default()
            })
            .expect("biped character base builds");

            let faces: Vec<FaceId> = base.mesh.faces.keys().copied().collect();
            smart_unwrap_and_pack(&mut base.mesh, &faces, &SmartUvOptions::default())
                .expect("smart unwrap");

            let bones =
                preset_bones(&base.mesh, RigPreset::HeroBiped, None).expect("hero biped bones");
            let skin = auto_bind(&base.mesh, 0, bones, &AutoSkinOptions::default())
                .expect("auto_bind")
                .definition;

            // Compute rest world origins by accumulating parent rest_local frames.
            let mut world_pos: Vec<[f32; 3]> = vec![[0.0; 3]; skin.bones.len()];
            for (idx, b) in skin.bones.iter().enumerate() {
                let t = b.rest_local.translation;
                world_pos[idx] = if let Some(p) = b.parent {
                    let wp = world_pos[p as usize];
                    [wp[0] + t[0], wp[1] + t[1], wp[2] + t[2]]
                } else {
                    t
                };
            }

            // Every `_l` socket must sit at +X and every `_r` socket at -X, within < 0.25 m of its bone.
            for sock in &base.sockets {
                let (bone_idx, bone) = skin
                    .bones
                    .iter()
                    .enumerate()
                    .find(|(_, b)| {
                        b.name == sock.bone_name
                            || (matches!(sock.bone_name.as_str(), "hips" | "pelvis")
                                && b.name == "root")
                    })
                    .unwrap_or_else(|| {
                        panic!(
                            "{archetype:?}/{pose:?} socket '{}' references missing bone '{}'",
                            sock.name, sock.bone_name
                        )
                    });
                let bone_pos = world_pos[bone_idx];
                if sock.name.contains("_l_") || sock.bone_name.ends_with("_l") {
                    assert!(
                        sock.position[0] > 0.0 && bone_pos[0] > 0.0,
                        "{archetype:?}/{pose:?} left socket '{}' ({:?}) and bone '{}' ({:?}) must both be at +X",
                        sock.name,
                        sock.position,
                        bone.name,
                        bone_pos
                    );
                }
                if sock.name.contains("_r_") || sock.bone_name.ends_with("_r") {
                    assert!(
                        sock.position[0] < 0.0 && bone_pos[0] < 0.0,
                        "{archetype:?}/{pose:?} right socket '{}' ({:?}) and bone '{}' ({:?}) must both be at -X",
                        sock.name,
                        sock.position,
                        bone.name,
                        bone_pos
                    );
                }
                let dx = sock.position[0] - f64::from(bone_pos[0]);
                let dy = sock.position[1] - f64::from(bone_pos[1]);
                let dz = sock.position[2] - f64::from(bone_pos[2]);
                let dist = (dx * dx + dy * dy + dz * dz).sqrt();
                assert!(
                    dist < 0.25,
                    "{archetype:?}/{pose:?} socket '{}' dist {:.3}m >= 0.25m from bone '{}' (sock={:?}, bone={:?})",
                    sock.name,
                    dist,
                    bone.name,
                    sock.position,
                    bone_pos
                );
            }

            // Semantic left/right face roles must also align with +X = left, -X = right.
            for (l_role, r_role) in [
                ("arm_l", "arm_r"),
                ("hand_l", "hand_r"),
                ("leg_l", "leg_r"),
                ("foot_l", "foot_r"),
            ] {
                let mean_x = |role: &str| -> f32 {
                    let fids = base.role_faces.get(role).expect("role exists");
                    let mut sum = 0.0f32;
                    let mut cnt = 0usize;
                    for fid in fids {
                        for vid in &base.mesh.faces[fid].vertices {
                            sum += base.mesh.vertices[vid][0];
                            cnt += 1;
                        }
                    }
                    sum / (cnt.max(1) as f32)
                };
                assert!(
                    mean_x(l_role) > 0.0,
                    "{archetype:?}/{pose:?} role '{l_role}' must have positive mean X"
                );
                assert!(
                    mean_x(r_role) < 0.0,
                    "{archetype:?}/{pose:?} role '{r_role}' must have negative mean X"
                );
            }

            let body_piece = EquipmentPieceInput {
                name: "base_body".into(),
                mesh: &base.mesh,
                skin: Some(&skin),
                texture_size: [1024, 1024],
            };
            let report = validate_equipment_set(
                &body_piece,
                &skin,
                &[],
                &base.sockets,
                &EquipmentValidationOptions {
                    max_texel_density_ratio: 4.0,
                    max_socket_bone_distance: 0.25,
                    require_kiln_basis_parity: true,
                },
            )
            .expect("validate_equipment_set");
            assert!(
                report.passed,
                "{archetype:?}/{pose:?} validate_equipment_set failed: {:?}",
                report.errors
            );
        }
    }
}
