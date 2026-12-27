use super::*;

// ---------------------------------------------------------------------------
// 3. SculptedHand — Real Articulated 5-Finger Stylized Hands & Gauntlets!
// ---------------------------------------------------------------------------

pub(super) fn build_sculpted_hand(
    acc: &mut MeshAcc,
    wrist: [f32; 3],
    palm_dir: [f32; 3],
    thumb_dir: [f32; 3],
    s: f32,
    pose: HandPose,
    armored: bool,
) -> Result<(), ModelError> {
    let fwd = norm3(palm_dir);
    let side = norm3(sub3(thumb_dir, mul3(fwd, dot3(thumb_dir, fwd))));
    let back = norm3(cross3(fwd, side)); // back-of-hand normal

    let bulk = if armored { 1.24 } else { 1.0 } * s;
    let bony = matches!(pose, HandPose::SkeletalBony);
    let beast = matches!(pose, HandPose::ClawedBeast);

    // 1. Sculpted beveled palm (wrist -> knuckles)
    let p_knuckle = add3(wrist, mul3(fwd, 0.088 * bulk));
    let palm_st = vec![
        BoneStation {
            pos: wrist,
            rx: (if bony { 0.024 } else { 0.036 }) * bulk,
            ry: Some((if bony { 0.018 } else { 0.026 }) * bulk),
            profile: CrossSectionKind::SquareBevel,
            twist_deg: 0.0,
            front_ridge: 0.0,
            back_ridge: 0.0,
            side_ridge: 0.0,
            pleat_count: 0,
            pleat_amp: 0.0,
            tatter_count: 0,
            tatter_amp: 0.0,
            flatten_back: 0.0,
        },
        BoneStation {
            pos: add3(wrist, mul3(fwd, 0.045 * bulk)),
            rx: (if bony { 0.034 } else { 0.046 }) * bulk,
            ry: Some((if bony { 0.018 } else { 0.024 }) * bulk),
            profile: CrossSectionKind::SquareBevel,
            twist_deg: 0.0,
            front_ridge: 0.0,
            back_ridge: 0.0,
            side_ridge: 0.0,
            pleat_count: 0,
            pleat_amp: 0.0,
            tatter_count: 0,
            tatter_amp: 0.0,
            flatten_back: 0.0,
        },
        BoneStation {
            pos: p_knuckle,
            rx: (if bony { 0.036 } else { 0.048 }) * bulk,
            ry: Some((if bony { 0.016 } else { 0.022 }) * bulk),
            profile: CrossSectionKind::SquareBevel,
            twist_deg: 0.0,
            front_ridge: 0.0,
            back_ridge: 0.0,
            side_ridge: 0.0,
            pleat_count: 0,
            pleat_amp: 0.0,
            tatter_count: 0,
            tatter_amp: 0.0,
            flatten_back: 0.0,
        },
    ];
    build_bone_tube(
        acc,
        &palm_st,
        6,
        360.0,
        0.0,
        0.0,
        true,
        true,
        0.008 * bulk,
        0.006 * bulk,
        back,
        true,
    )?;

    // 2. Four articulated fingers!
    let finger_offsets = [0.030f32, 0.010, -0.011, -0.031];
    let finger_lens = [0.072f32, 0.080, 0.074, 0.058];
    let curl = match pose {
        HandPose::OpenRelaxed => 0.30f32,
        HandPose::WeaponGrip => 1.05f32,
        HandPose::Fist => 1.35f32,
        HandPose::ClawedBeast => 0.72f32,
        HandPose::SkeletalBony => 0.65f32,
    };

    for i in 0..4 {
        let f_off = finger_offsets[i] * bulk;
        let f_len = finger_lens[i] * bulk;
        let f_r = (if bony {
            0.0065
        } else if beast {
            0.012
        } else {
            0.010
        }) * bulk;
        let k0 = add3(p_knuckle, mul3(side, f_off));
        // Proximal phalanx angles slightly inward (-back)
        let d1 = norm3(sub3(fwd, mul3(back, curl * 0.45)));
        let k1 = add3(k0, mul3(d1, f_len * 0.52));
        // Distal phalanx curls cleanly around grip!
        let d2 = norm3(sub3(
            mul3(fwd, (1.0 - curl * 0.75).max(-0.6)),
            mul3(back, 0.6 + curl * 0.6),
        ));
        let k2 = add3(k1, mul3(d2, f_len * 0.52));
        let f_st = vec![
            BoneStation {
                pos: k0,
                rx: f_r,
                ry: Some(f_r),
                profile: CrossSectionKind::SquareBevel,
                twist_deg: 0.0,
                front_ridge: 0.0,
                back_ridge: 0.0,
                side_ridge: 0.0,
                pleat_count: 0,
                pleat_amp: 0.0,
                tatter_count: 0,
                tatter_amp: 0.0,
                flatten_back: 0.0,
            },
            BoneStation {
                pos: k1,
                rx: f_r * 0.90,
                ry: Some(f_r * 0.90),
                profile: CrossSectionKind::SquareBevel,
                twist_deg: 0.0,
                front_ridge: 0.0,
                back_ridge: 0.0,
                side_ridge: 0.0,
                pleat_count: 0,
                pleat_amp: 0.0,
                tatter_count: 0,
                tatter_amp: 0.0,
                flatten_back: 0.0,
            },
            BoneStation {
                pos: k2,
                rx: f_r * (if beast { 0.30 } else { 0.72 }),
                ry: Some(f_r * (if beast { 0.30 } else { 0.72 })),
                profile: CrossSectionKind::SquareBevel,
                twist_deg: 0.0,
                front_ridge: 0.0,
                back_ridge: 0.0,
                side_ridge: 0.0,
                pleat_count: 0,
                pleat_amp: 0.0,
                tatter_count: 0,
                tatter_amp: 0.0,
                flatten_back: 0.0,
            },
        ];
        build_bone_tube(
            acc,
            &f_st,
            5,
            360.0,
            0.0,
            0.0,
            true,
            true,
            0.0,
            if beast { 0.026 * bulk } else { 0.005 * bulk },
            back,
            true,
        )?;
    }

    // 3. Opposable articulated thumb!
    let t0 = add3(
        add3(wrist, mul3(fwd, 0.032 * bulk)),
        mul3(side, 0.036 * bulk),
    );
    let t1 = add3(
        t0,
        add3(
            mul3(fwd, 0.034 * bulk),
            add3(mul3(side, 0.028 * bulk), mul3(back, -0.022 * bulk)),
        ),
    );
    let t2 = add3(
        t1,
        add3(
            mul3(fwd, 0.028 * bulk),
            add3(
                mul3(side, (if curl > 0.8 { -0.024 } else { 0.012 }) * bulk),
                mul3(back, -0.026 * bulk),
            ),
        ),
    );
    let t_r = (if bony { 0.008 } else { 0.0125 }) * bulk;
    let th_st = vec![
        BoneStation {
            pos: t0,
            rx: t_r,
            ry: Some(t_r),
            profile: CrossSectionKind::SquareBevel,
            twist_deg: 0.0,
            front_ridge: 0.0,
            back_ridge: 0.0,
            side_ridge: 0.0,
            pleat_count: 0,
            pleat_amp: 0.0,
            tatter_count: 0,
            tatter_amp: 0.0,
            flatten_back: 0.0,
        },
        BoneStation {
            pos: t1,
            rx: t_r * 0.92,
            ry: Some(t_r * 0.92),
            profile: CrossSectionKind::SquareBevel,
            twist_deg: 0.0,
            front_ridge: 0.0,
            back_ridge: 0.0,
            side_ridge: 0.0,
            pleat_count: 0,
            pleat_amp: 0.0,
            tatter_count: 0,
            tatter_amp: 0.0,
            flatten_back: 0.0,
        },
        BoneStation {
            pos: t2,
            rx: t_r * 0.72,
            ry: Some(t_r * 0.72),
            profile: CrossSectionKind::SquareBevel,
            twist_deg: 0.0,
            front_ridge: 0.0,
            back_ridge: 0.0,
            side_ridge: 0.0,
            pleat_count: 0,
            pleat_amp: 0.0,
            tatter_count: 0,
            tatter_amp: 0.0,
            flatten_back: 0.0,
        },
    ];
    build_bone_tube(
        acc,
        &th_st,
        5,
        360.0,
        0.0,
        0.0,
        true,
        true,
        0.0,
        0.006 * bulk,
        back,
        true,
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------
// 4. SculptedBoot — Grounded Outward-Turned Stylized Boots & Claws!
// ---------------------------------------------------------------------------

pub(super) fn build_sculpted_boot(
    acc: &mut MeshAcc,
    ankle: [f32; 3],
    toe_yaw_deg: f32,
    s: f32,
    style: BootStyle,
) -> Result<(), ModelError> {
    // Toe forward direction turned outward by toe_yaw_deg around +Z!
    let rad = toe_yaw_deg.to_radians();
    let fwd = [rad.sin(), -rad.cos(), 0.0];
    let right = [rad.cos(), rad.sin(), 0.0];
    let z0 = 0.0f32;
    let az = ankle[2].max(0.09 * s);

    match style {
        BootStyle::ArmoredSabaton | BootStyle::WizardLeather => {
            let armor = matches!(style, BootStyle::ArmoredSabaton);
            let w_heel = (if armor { 0.068 } else { 0.056 }) * s;
            let w_ball = (if armor { 0.080 } else { 0.064 }) * s;
            let w_toe = (if armor { 0.056 } else { 0.036 }) * s;
            let h_instep = (if armor { 0.092 } else { 0.076 }) * s;
            let h_toe = (if armor { 0.052 } else { 0.040 }) * s;
            let len_back = -0.075 * s;
            let len_mid = 0.085 * s;
            let len_toe = (if armor { 0.215 } else { 0.225 }) * s;

            // Foot loft from heel -> instep -> toe-box (grounded flat at z = 0!)
            let heel_c = add3(
                [ankle[0], ankle[1], z0 + h_instep * 0.52],
                mul3(fwd, len_back),
            );
            let arch_c = add3(
                [ankle[0], ankle[1], z0 + h_instep * 0.58],
                mul3(fwd, 0.015 * s),
            );
            let ball_c = add3([ankle[0], ankle[1], z0 + h_toe * 0.62], mul3(fwd, len_mid));
            let toe_c = add3([ankle[0], ankle[1], z0 + h_toe * 0.45], mul3(fwd, len_toe));

            let st = vec![
                BoneStation {
                    pos: heel_c,
                    rx: w_heel,
                    ry: Some(h_instep * 0.52),
                    profile: CrossSectionKind::SquareBevel,
                    twist_deg: 0.0,
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.55,
                },
                BoneStation {
                    pos: arch_c,
                    rx: w_heel * 1.06,
                    ry: Some(h_instep * 0.62),
                    profile: CrossSectionKind::SquareBevel,
                    twist_deg: 0.0,
                    front_ridge: 0.014 * s,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.62,
                },
                BoneStation {
                    pos: ball_c,
                    rx: w_ball,
                    ry: Some(h_toe * 0.64),
                    profile: CrossSectionKind::SquareBevel,
                    twist_deg: 0.0,
                    front_ridge: 0.016 * s,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.68,
                },
                BoneStation {
                    pos: toe_c,
                    rx: w_toe,
                    ry: Some(h_toe * 0.44),
                    profile: CrossSectionKind::SquareBevel,
                    twist_deg: 0.0,
                    front_ridge: 0.012 * s,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.72,
                },
            ];
            build_bone_tube(
                acc,
                &st,
                8,
                360.0,
                0.0,
                0.0,
                true,
                true,
                0.012 * s,
                0.025 * s,
                [0.0, 0.0, 1.0],
                true,
            )?;

            // Ankle collar cuff rising to meet greave
            let cuff = vec![
                BoneStation {
                    pos: [ankle[0], ankle[1], z0 + h_instep * 0.72],
                    rx: w_heel * 0.98,
                    ry: Some(w_heel * 1.05),
                    profile: CrossSectionKind::OctagonBevel,
                    twist_deg: 0.0,
                    front_ridge: 0.016 * s,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                BoneStation {
                    pos: [ankle[0], ankle[1], az + 0.055 * s],
                    rx: w_heel * 1.12,
                    ry: Some(w_heel * 1.15),
                    profile: CrossSectionKind::OctagonBevel,
                    twist_deg: 0.0,
                    front_ridge: 0.020 * s,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
            ];
            build_bone_tube(
                acc, &cuff, 8, 360.0, 0.0, 0.0, true, true, 0.0, 0.0, fwd, true,
            )?;
        }
        BootStyle::SkeletalFoot => {
            // Bony heel calcaneus + 3 splayed bony metatarsal/toe rays!
            let heel = vec![
                BoneStation {
                    pos: add3([ankle[0], ankle[1], 0.025 * s], mul3(fwd, -0.055 * s)),
                    rx: 0.026 * s,
                    ry: Some(0.024 * s),
                    profile: CrossSectionKind::BoneCondyle,
                    twist_deg: 0.0,
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                BoneStation {
                    pos: add3([ankle[0], ankle[1], 0.036 * s], mul3(fwd, 0.045 * s)),
                    rx: 0.034 * s,
                    ry: Some(0.026 * s),
                    profile: CrossSectionKind::BoneCondyle,
                    twist_deg: 0.0,
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
            ];
            build_bone_tube(
                acc,
                &heel,
                6,
                360.0,
                0.0,
                0.0,
                true,
                true,
                0.01 * s,
                0.01 * s,
                [0.0, 0.0, 1.0],
                true,
            )?;
            for (lat, len) in [(-0.024f32, 0.145f32), (0.0, 0.165), (0.024, 0.140)] {
                let p0 = add3(
                    add3([ankle[0], ankle[1], 0.030 * s], mul3(fwd, 0.030 * s)),
                    mul3(right, lat * 0.65 * s),
                );
                let p1 = add3(
                    add3([ankle[0], ankle[1], 0.018 * s], mul3(fwd, len * s)),
                    mul3(right, lat * 1.15 * s),
                );
                let toe = vec![
                    BoneStation {
                        pos: p0,
                        rx: 0.011 * s,
                        ry: Some(0.010 * s),
                        profile: CrossSectionKind::Ellipse,
                        twist_deg: 0.0,
                        front_ridge: 0.0,
                        back_ridge: 0.0,
                        side_ridge: 0.0,
                        pleat_count: 0,
                        pleat_amp: 0.0,
                        tatter_count: 0,
                        tatter_amp: 0.0,
                        flatten_back: 0.0,
                    },
                    BoneStation {
                        pos: p1,
                        rx: 0.008 * s,
                        ry: Some(0.008 * s),
                        profile: CrossSectionKind::Ellipse,
                        twist_deg: 0.0,
                        front_ridge: 0.0,
                        back_ridge: 0.0,
                        side_ridge: 0.0,
                        pleat_count: 0,
                        pleat_amp: 0.0,
                        tatter_count: 0,
                        tatter_amp: 0.0,
                        flatten_back: 0.0,
                    },
                ];
                build_bone_tube(
                    acc,
                    &toe,
                    5,
                    360.0,
                    0.0,
                    0.0,
                    true,
                    true,
                    0.0,
                    0.014 * s,
                    [0.0, 0.0, 1.0],
                    true,
                )?;
            }
        }
        BootStyle::BeastPaw => {
            // Heavy muscular beast paw pad + 3 forward clawed digits!
            let pad = vec![
                BoneStation {
                    pos: add3([ankle[0], ankle[1], 0.042 * s], mul3(fwd, -0.05 * s)),
                    rx: 0.056 * s,
                    ry: Some(0.042 * s),
                    profile: CrossSectionKind::Ellipse,
                    twist_deg: 0.0,
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.5,
                },
                BoneStation {
                    pos: add3([ankle[0], ankle[1], 0.036 * s], mul3(fwd, 0.085 * s)),
                    rx: 0.068 * s,
                    ry: Some(0.036 * s),
                    profile: CrossSectionKind::Ellipse,
                    twist_deg: 0.0,
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.6,
                },
            ];
            build_bone_tube(
                acc,
                &pad,
                7,
                360.0,
                0.0,
                0.0,
                true,
                true,
                0.015 * s,
                0.015 * s,
                [0.0, 0.0, 1.0],
                true,
            )?;
            for (lat, len) in [(-0.042f32, 0.165f32), (0.0, 0.185), (0.042, 0.165)] {
                let p0 = add3(
                    add3([ankle[0], ankle[1], 0.032 * s], mul3(fwd, 0.075 * s)),
                    mul3(right, lat * 0.8 * s),
                );
                let p1 = add3(
                    add3([ankle[0], ankle[1], 0.018 * s], mul3(fwd, len * s)),
                    mul3(right, lat * 1.15 * s),
                );
                let toe = vec![
                    BoneStation {
                        pos: p0,
                        rx: 0.020 * s,
                        ry: Some(0.018 * s),
                        profile: CrossSectionKind::Diamond,
                        twist_deg: 0.0,
                        front_ridge: 0.0,
                        back_ridge: 0.0,
                        side_ridge: 0.0,
                        pleat_count: 0,
                        pleat_amp: 0.0,
                        tatter_count: 0,
                        tatter_amp: 0.0,
                        flatten_back: 0.0,
                    },
                    BoneStation {
                        pos: p1,
                        rx: 0.010 * s,
                        ry: Some(0.010 * s),
                        profile: CrossSectionKind::Diamond,
                        twist_deg: 0.0,
                        front_ridge: 0.0,
                        back_ridge: 0.0,
                        side_ridge: 0.0,
                        pleat_count: 0,
                        pleat_amp: 0.0,
                        tatter_count: 0,
                        tatter_amp: 0.0,
                        flatten_back: 0.0,
                    },
                ];
                build_bone_tube(
                    acc,
                    &toe,
                    5,
                    360.0,
                    0.0,
                    0.0,
                    true,
                    true,
                    0.0,
                    0.032 * s,
                    [0.0, 0.0, 1.0],
                    true,
                )?;
            }
        }
    }
    Ok(())
}

pub(super) fn build_sculpted_skeleton_torso(
    acc: &mut MeshAcc,
    hips_z: f32,
    s: f32,
) -> Result<(), ModelError> {
    // 1. Articulated Vertebral Column (pelvis -> skull base)
    let spine: Vec<BoneStation> = (0..10)
        .map(|i| {
            let t = i as f32 / 9.0;
            let z = hips_z + t * 0.72 * s;
            let y = (0.048 + (t * PI).sin() * 0.026) * s;
            let r = (0.034 - 0.008 * t + (if i % 2 == 0 { 0.008 } else { 0.0 })) * s;
            BoneStation {
                pos: [0.0, y, z],
                rx: r,
                ry: Some(r * 1.10),
                profile: CrossSectionKind::BoneCondyle,
                twist_deg: 0.0,
                front_ridge: 0.0,
                back_ridge: 0.018 * s,
                side_ridge: 0.010 * s,
                pleat_count: 0,
                pleat_amp: 0.0,
                tatter_count: 0,
                tatter_amp: 0.0,
                flatten_back: 0.0,
            }
        })
        .collect();
    build_bone_tube(
        acc,
        &spine,
        7,
        360.0,
        0.0,
        0.0,
        true,
        true,
        0.01 * s,
        0.01 * s,
        [0.0, -1.0, 0.0],
        true,
    )?;

    // 2. Sculpted Faceted Sternum Breastbone
    let sternum = vec![
        BoneStation {
            pos: [0.0, -0.105 * s, hips_z + 0.28 * s],
            rx: 0.022 * s,
            ry: Some(0.014 * s),
            profile: CrossSectionKind::Diamond,
            twist_deg: 0.0,
            front_ridge: 0.008 * s,
            back_ridge: 0.0,
            side_ridge: 0.0,
            pleat_count: 0,
            pleat_amp: 0.0,
            tatter_count: 0,
            tatter_amp: 0.0,
            flatten_back: 0.0,
        },
        BoneStation {
            pos: [0.0, -0.118 * s, hips_z + 0.44 * s],
            rx: 0.036 * s,
            ry: Some(0.016 * s),
            profile: CrossSectionKind::SquareBevel,
            twist_deg: 0.0,
            front_ridge: 0.010 * s,
            back_ridge: 0.0,
            side_ridge: 0.0,
            pleat_count: 0,
            pleat_amp: 0.0,
            tatter_count: 0,
            tatter_amp: 0.0,
            flatten_back: 0.0,
        },
        BoneStation {
            pos: [0.0, -0.102 * s, hips_z + 0.57 * s],
            rx: 0.048 * s,
            ry: Some(0.018 * s),
            profile: CrossSectionKind::SquareBevel,
            twist_deg: 0.0,
            front_ridge: 0.010 * s,
            back_ridge: 0.0,
            side_ridge: 0.0,
            pleat_count: 0,
            pleat_amp: 0.0,
            tatter_count: 0,
            tatter_amp: 0.0,
            flatten_back: 0.0,
        },
    ];
    build_bone_tube(
        acc,
        &sternum,
        6,
        360.0,
        0.0,
        0.0,
        true,
        true,
        0.02 * s,
        0.01 * s,
        [0.0, -1.0, 0.0],
        true,
    )?;

    // 3. Curved Clavicles & 5 Clean Pairs of Arched Costal Ribs (razor-crisp gaps between EVERY rib!)
    for &side in &[-1.0f32, 1.0f32] {
        let clav = vec![
            BoneStation {
                pos: [side * 0.03 * s, -0.102 * s, hips_z + 0.565 * s],
                rx: 0.016 * s,
                ry: Some(0.015 * s),
                profile: CrossSectionKind::BoneCondyle,
                twist_deg: 0.0,
                front_ridge: 0.0,
                back_ridge: 0.0,
                side_ridge: 0.0,
                pleat_count: 0,
                pleat_amp: 0.0,
                tatter_count: 0,
                tatter_amp: 0.0,
                flatten_back: 0.0,
            },
            BoneStation {
                pos: [side * 0.14 * s, -0.068 * s, hips_z + 0.585 * s],
                rx: 0.015 * s,
                ry: Some(0.014 * s),
                profile: CrossSectionKind::Ellipse,
                twist_deg: 0.0,
                front_ridge: 0.0,
                back_ridge: 0.0,
                side_ridge: 0.0,
                pleat_count: 0,
                pleat_amp: 0.0,
                tatter_count: 0,
                tatter_amp: 0.0,
                flatten_back: 0.0,
            },
            BoneStation {
                pos: [side * 0.275 * s, 0.005 * s, hips_z + 0.545 * s],
                rx: 0.024 * s,
                ry: Some(0.022 * s),
                profile: CrossSectionKind::BoneCondyle,
                twist_deg: 0.0,
                front_ridge: 0.0,
                back_ridge: 0.0,
                side_ridge: 0.0,
                pleat_count: 0,
                pleat_amp: 0.0,
                tatter_count: 0,
                tatter_amp: 0.0,
                flatten_back: 0.0,
            },
        ];
        build_bone_tube(
            acc,
            &clav,
            6,
            360.0,
            0.0,
            0.0,
            true,
            true,
            0.0,
            0.0,
            [0.0, 0.0, 1.0],
            true,
        )?;

        // 5 clean spaced costal ribs + 1 floating lower rib
        let ribs: [(f32, f32, f32, bool); 6] = [
            (0.520, 0.175, 0.112, true),
            (0.455, 0.205, 0.128, true),
            (0.390, 0.215, 0.132, true),
            (0.325, 0.202, 0.125, true),
            (0.262, 0.180, 0.110, true),
            (0.205, 0.155, 0.088, false),
        ];
        for &(dz, rx, ry, attached) in &ribs {
            let rz = hips_z + dz * s;
            let mut pts = vec![
                BoneStation {
                    pos: [side * 0.025 * s, 0.068 * s, rz + 0.018 * s],
                    rx: 0.013 * s,
                    ry: Some(0.017 * s),
                    profile: CrossSectionKind::SquareBevel,
                    twist_deg: 0.0,
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                BoneStation {
                    pos: [side * rx * 0.80 * s, 0.048 * s, rz + 0.012 * s],
                    rx: 0.012 * s,
                    ry: Some(0.017 * s),
                    profile: CrossSectionKind::SquareBevel,
                    twist_deg: 0.0,
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                BoneStation {
                    pos: [side * rx * s, -ry * 0.24 * s, rz],
                    rx: 0.012 * s,
                    ry: Some(0.018 * s),
                    profile: CrossSectionKind::SquareBevel,
                    twist_deg: 0.0,
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                BoneStation {
                    pos: [side * rx * 0.66 * s, -ry * s, rz - 0.014 * s],
                    rx: 0.012 * s,
                    ry: Some(0.016 * s),
                    profile: CrossSectionKind::SquareBevel,
                    twist_deg: 0.0,
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
            ];
            if attached {
                pts.push(BoneStation {
                    pos: [side * 0.022 * s, -ry * 0.90 * s, rz - 0.018 * s],
                    rx: 0.011 * s,
                    ry: Some(0.014 * s),
                    profile: CrossSectionKind::SquareBevel,
                    twist_deg: 0.0,
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                });
            }
            build_bone_tube(
                acc,
                &pts,
                5,
                360.0,
                0.0,
                0.0,
                true,
                true,
                0.0,
                0.008 * s,
                [0.0, 0.0, 1.0],
                true,
            )?;
        }

        // Winged Iliac Pelvis Crests!
        let ilium = vec![
            BoneStation {
                pos: [side * 0.03 * s, 0.04 * s, hips_z - 0.04 * s],
                rx: 0.036 * s,
                ry: Some(0.028 * s),
                profile: CrossSectionKind::SquareBevel,
                twist_deg: 0.0,
                front_ridge: 0.0,
                back_ridge: 0.0,
                side_ridge: 0.0,
                pleat_count: 0,
                pleat_amp: 0.0,
                tatter_count: 0,
                tatter_amp: 0.0,
                flatten_back: 0.0,
            },
            BoneStation {
                pos: [side * 0.145 * s, 0.01 * s, hips_z + 0.04 * s],
                rx: 0.068 * s,
                ry: Some(0.034 * s),
                profile: CrossSectionKind::Shield,
                twist_deg: 0.0,
                front_ridge: 0.0,
                back_ridge: 0.0,
                side_ridge: 0.0,
                pleat_count: 0,
                pleat_amp: 0.0,
                tatter_count: 0,
                tatter_amp: 0.0,
                flatten_back: 0.0,
            },
            BoneStation {
                pos: [side * 0.135 * s, -0.02 * s, hips_z - 0.06 * s],
                rx: 0.044 * s,
                ry: Some(0.030 * s),
                profile: CrossSectionKind::BoneCondyle,
                twist_deg: 0.0,
                front_ridge: 0.0,
                back_ridge: 0.0,
                side_ridge: 0.0,
                pleat_count: 0,
                pleat_amp: 0.0,
                tatter_count: 0,
                tatter_amp: 0.0,
                flatten_back: 0.0,
            },
        ];
        build_bone_tube(
            acc,
            &ilium,
            6,
            360.0,
            0.0,
            0.0,
            true,
            true,
            0.0,
            0.0,
            [0.0, -1.0, 0.0],
            true,
        )?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// 7. Phase 31: 3D Rolled Armor Trim Moldings & Forged Rivet Lines!
// ---------------------------------------------------------------------------

pub(super) fn build_rolled_trim(
    acc: &mut MeshAcc,
    points: &[[f32; 3]],
    radius: f32,
    closed: bool,
    sides: u32,
    flat_shaded: bool,
) -> Result<(), ModelError> {
    if points.len() < 2 {
        return Err(invalid("rolled_trim requires at least 2 points"));
    }
    let sides = (sides as usize).clamp(4, 20);
    let r = radius.clamp(0.002, 0.08);
    let sh = if flat_shaded {
        FaceShading::Flat
    } else {
        FaceShading::Smooth
    };
    let n = points.len();

    // Compute smooth tangents around polyline (open or closed loop)
    let mut tangents: Vec<[f32; 3]> = Vec::with_capacity(n);
    for i in 0..n {
        let t = if closed {
            sub3(points[(i + 1) % n], points[(i + n - 1) % n])
        } else if i == 0 {
            sub3(points[1], points[0])
        } else if i == n - 1 {
            sub3(points[n - 1], points[n - 2])
        } else {
            sub3(points[i + 1], points[i - 1])
        };
        tangents.push(norm3(t));
    }

    // Parallel-transport frame along curve
    let mut frames: Vec<([f32; 3], [f32; 3], [f32; 3])> = Vec::with_capacity(n);
    let mut prev_t = tangents[0];
    let hint = if prev_t[2].abs() < 0.85 {
        [0.0, 0.0, 1.0]
    } else {
        [0.0, -1.0, 0.0]
    };
    let mut fwd = norm3(sub3(hint, mul3(prev_t, dot3(hint, prev_t))));
    let mut right = norm3(cross3(prev_t, fwd));
    fwd = norm3(cross3(right, prev_t));
    frames.push((right, fwd, prev_t));

    for &cur_t in tangents.iter().skip(1) {
        let axis = cross3(prev_t, cur_t);
        let sin_a = len3(axis);
        let cos_a = dot3(prev_t, cur_t).clamp(-1.0, 1.0);
        if sin_a > 1e-5 {
            let k = mul3(axis, 1.0 / sin_a);
            let ang = sin_a.atan2(cos_a);
            let (sa, ca) = ang.sin_cos();
            let kdv = dot3(k, fwd);
            let kxv = cross3(k, fwd);
            fwd = [
                fwd[0] * ca + kxv[0] * sa + k[0] * kdv * (1.0 - ca),
                fwd[1] * ca + kxv[1] * sa + k[1] * kdv * (1.0 - ca),
                fwd[2] * ca + kxv[2] * sa + k[2] * kdv * (1.0 - ca),
            ];
        }
        fwd = norm3(sub3(fwd, mul3(cur_t, dot3(fwd, cur_t))));
        right = norm3(cross3(cur_t, fwd));
        fwd = norm3(cross3(right, cur_t));
        frames.push((right, fwd, cur_t));
        prev_t = cur_t;
    }

    // If closed, distribute frame twist discrepancy evenly around loop so the seam closes seamlessly!
    let mut twist_per_ring = vec![0.0f32; n];
    if closed && n >= 3 {
        let (r0, f0, _) = frames[0];
        let (_, fn_last, tn_last) = frames[n - 1];
        let t0 = tangents[0];
        let axis = cross3(tn_last, t0);
        let sin_a = len3(axis);
        let cos_a = dot3(tn_last, t0).clamp(-1.0, 1.0);
        let mut f_wrap = fn_last;
        if sin_a > 1e-5 {
            let k = mul3(axis, 1.0 / sin_a);
            let ang = sin_a.atan2(cos_a);
            let (sa, ca) = ang.sin_cos();
            let kdv = dot3(k, f_wrap);
            let kxv = cross3(k, f_wrap);
            f_wrap = [
                f_wrap[0] * ca + kxv[0] * sa + k[0] * kdv * (1.0 - ca),
                f_wrap[1] * ca + kxv[1] * sa + k[1] * kdv * (1.0 - ca),
                f_wrap[2] * ca + kxv[2] * sa + k[2] * kdv * (1.0 - ca),
            ];
        }
        let err_ang = dot3(f_wrap, r0).atan2(dot3(f_wrap, f0));
        for (i, slot) in twist_per_ring.iter_mut().enumerate() {
            *slot = -err_ang * (i as f32 / n as f32);
        }
    }

    let mut ring_ids: Vec<Vec<usize>> = Vec::with_capacity(n);
    for i in 0..n {
        let (br, bf, _) = frames[i];
        let (stw, ctw) = twist_per_ring[i].sin_cos();
        let rr = add3(mul3(br, ctw), mul3(bf, stw));
        let ff = add3(mul3(bf, ctw), mul3(br, -stw));
        let mut row = Vec::with_capacity(sides);
        for c in 0..sides {
            let ang = (c as f32 / sides as f32) * TAU;
            let (ux, uy) = profile_point(CrossSectionKind::OctagonBevel, ang);
            let wp = add3(points[i], add3(mul3(rr, ux * r), mul3(ff, uy * r)));
            row.push(acc.v(wp));
        }
        ring_ids.push(row);
    }

    let seg_count = if closed { n } else { n - 1 };
    for s_idx in 0..seg_count {
        let r0 = s_idx;
        let r1 = (s_idx + 1) % n;
        let v0 = s_idx as f32 / seg_count.max(1) as f32;
        let v1 = (s_idx + 1) as f32 / seg_count.max(1) as f32;
        for c in 0..sides {
            let cn = (c + 1) % sides;
            let u0 = c as f32 / sides as f32;
            let u1 = (c + 1) as f32 / sides as f32;
            acc.quad(
                ring_ids[r0][c],
                ring_ids[r1][c],
                ring_ids[r1][cn],
                ring_ids[r0][cn],
                [[u0, v0], [u0, v1], [u1, v1], [u1, v0]],
                sh,
            );
        }
    }

    if !closed {
        let c0 = acc.v(sub3(points[0], mul3(tangents[0], r * 0.45)));
        let ce = acc.v(add3(points[n - 1], mul3(tangents[n - 1], r * 0.45)));
        for c in 0..sides {
            let cn = (c + 1) % sides;
            acc.tri(
                c0,
                ring_ids[0][c],
                ring_ids[0][cn],
                [[0.5, 0.0], [0.2, 0.05], [0.8, 0.05]],
                FaceShading::Smooth,
            );
            acc.tri(
                ce,
                ring_ids[n - 1][cn],
                ring_ids[n - 1][c],
                [[0.5, 1.0], [0.8, 0.95], [0.2, 0.95]],
                FaceShading::Smooth,
            );
        }
    }
    Ok(())
}

pub(super) fn build_rivet_line(
    acc: &mut MeshAcc,
    points: &[[f32; 3]],
    count: u32,
    radius: f32,
) -> Result<(), ModelError> {
    if points.is_empty() {
        return Err(invalid("rivet_line requires at least 1 point"));
    }
    let r = radius.clamp(0.003, 0.05);
    if points.len() == 1 || count <= 1 {
        acc.add_ellipsoid(points[0], [r, r, r], 6, 4, FaceShading::Smooth);
        return Ok(());
    }
    // Compute cumulative arc length
    let mut cum = vec![0.0f32; points.len()];
    for i in 1..points.len() {
        cum[i] = cum[i - 1] + len3(sub3(points[i], points[i - 1]));
    }
    let total = cum[points.len() - 1].max(1e-5);
    let cnt = count.clamp(2, 48) as usize;
    for k in 0..cnt {
        let target = total * (k as f32 / (cnt - 1) as f32);
        let mut seg = 0usize;
        while seg + 1 < points.len() - 1 && cum[seg + 1] < target {
            seg += 1;
        }
        let seg_len = (cum[seg + 1] - cum[seg]).max(1e-6);
        let t = ((target - cum[seg]) / seg_len).clamp(0.0, 1.0);
        let p = add3(mul3(points[seg], 1.0 - t), mul3(points[seg + 1], t));
        acc.add_ellipsoid(p, [r, r, r], 6, 4, FaceShading::Smooth);
    }
    Ok(())
}
