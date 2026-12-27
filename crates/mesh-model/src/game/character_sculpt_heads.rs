use super::*;

// ---------------------------------------------------------------------------
// 2. SculptedHead — Clean Stylized Low-Poly Human Head + 3D Eyes/Brows/Hair!
// ---------------------------------------------------------------------------

pub(super) fn build_sculpted_head(
    acc: &mut MeshAcc,
    center: [f32; 3],
    s: f32,
    part: HeadPartKind,
    jaw_width: f32,
    brow_intensity: f32,
    flat_shaded: bool,
) -> Result<(), ModelError> {
    let sh = if flat_shaded {
        FaceShading::Flat
    } else {
        FaceShading::Smooth
    };
    let jw = jaw_width.clamp(0.70, 1.20);
    let bi = brow_intensity.clamp(0.5, 1.5);

    match part {
        HeadPartKind::SkinHead => {
            // 18 radial x 15 anatomical rings from neck base up to cranium crown!
            // Explicit sculpted planes: jaw angle, chin, lips, nose bridge/tip, sunken eye sockets,
            // overhanging brow ridge, zygomatic cheekbones, and rounded cranium dome!
            let u_segs = 20usize;
            // (z_off, rx, ry_front, ry_back, y_shift)
            let ring_defs: [(f32, f32, f32, f32, f32); 15] = [
                (-0.175, 0.064, 0.062, 0.066, 0.012),       // 0: neck base
                (-0.145, 0.066, 0.072, 0.068, 0.006),       // 1: under-chin / neck
                (-0.118, 0.058 * jw, 0.098, 0.072, -0.008), // 2: sharp chin tip
                (-0.092, 0.082 * jw, 0.106, 0.084, -0.006), // 3: jaw corner / lower lip
                (-0.066, 0.092 * jw, 0.112, 0.094, -0.004), // 4: mouth / lips
                (-0.042, 0.098, 0.114, 0.104, -0.002),      // 5: upper lip / philtrum
                (-0.018, 0.106, 0.116, 0.112, 0.000),       // 6: nose base / cheekbones
                (0.004, 0.108, 0.112, 0.118, 0.002),        // 7: lower eye rim / cheekbone peak
                (0.024, 0.105, 0.108, 0.122, 0.004),        // 8: eye socket centerline
                (0.046, 0.108, 0.118, 0.125, 0.004),        // 9: strong overhanging brow ridge
                (0.074, 0.108, 0.114, 0.126, 0.006),        // 10: forehead
                (0.102, 0.102, 0.106, 0.122, 0.008),        // 11: upper forehead
                (0.126, 0.088, 0.090, 0.108, 0.010),        // 12: cranium curve
                (0.144, 0.064, 0.066, 0.080, 0.012),        // 13: crown
                (0.156, 0.032, 0.034, 0.040, 0.012),        // 14: crown cap
            ];

            let mut grid: Vec<Vec<usize>> = Vec::with_capacity(ring_defs.len());
            for (ri, &(rz, rx, ry_f, ry_b, y_sh)) in ring_defs.iter().enumerate() {
                let mut row = Vec::with_capacity(u_segs);
                for iu in 0..u_segs {
                    // ang = 0 -> FRONT (-Y), ang = +/-90 -> sides (+/-X), ang = 180 -> BACK (+Y)
                    let ang = (iu as f32 / u_segs as f32) * TAU;
                    let sx = ang.sin();
                    let sy = -ang.cos(); // -1 at front (-Y), +1 at back (+Y)
                    let front_w = (-sy).max(0.0);
                    let ry = if sy < 0.0 { ry_f } else { ry_b };

                    // Squared-off stylized face planes (superellipse front)
                    let x_raw = sx * rx;
                    let mut y_raw = sy * ry + y_sh;
                    let mut z_raw = rz;

                    // Sculpted 3D Facial Anatomy Displacements!
                    let abs_x = x_raw.abs();

                    // 1. Recessed Eye Sockets (rings 7..8, |x| around 0.038..0.066)
                    if (ri == 7 || ri == 8) && front_w > 0.55 {
                        let ex = ((abs_x - 0.044) / 0.026).abs();
                        if ex < 1.0 {
                            let d = (1.0 - ex * ex) * (if ri == 8 { 0.024 } else { 0.012 });
                            y_raw += d; // push inward (+Y) to carve clean shadowed eye pocket!
                        }
                    }
                    // 2. Bold Sculpted Nose Bridge & Nose Tip (rings 5..9, near x = 0!)
                    if (5..=9).contains(&ri) && front_w > 0.78 {
                        let nx = (abs_x / 0.024).min(1.0);
                        let nw = (1.0 - nx * nx).powf(1.5);
                        let nose_p = match ri {
                            5 => 0.012,      // nose underside
                            6 => 0.032,      // crisp sculpted nose tip!
                            7 => 0.024,      // nose bridge
                            8 => 0.015,      // nasion between eyes
                            9 => 0.012 * bi, // glabella brow center
                            _ => 0.0,
                        };
                        y_raw -= nose_p * nw;
                        if ri == 6 {
                            z_raw -= 0.004 * nw;
                        }
                    }
                    // 3. Strong Overhanging Heroic Brow Ridge (ring 9)
                    if ri == 9 && front_w > 0.50 {
                        let bw = (1.0 - (abs_x / 0.088).min(1.0)).powf(0.8);
                        y_raw -= 0.015 * bi * bw;
                    }
                    // 4. Chiseled Cheekbone Planes (rings 6..7, |x| ~ 0.072)
                    if (ri == 6 || ri == 7) && front_w > 0.35 {
                        let cx = ((abs_x - 0.074) / 0.034).abs();
                        if cx < 1.0 {
                            y_raw -= 0.012 * (1.0 - cx * cx);
                        }
                    }
                    // 5. Defined Upper & Lower Lip Planes + Chin Cleft (rings 2..5)
                    if front_w > 0.72 {
                        let mw = (1.0 - (abs_x / 0.042).min(1.0)).powf(1.4);
                        if ri == 4 {
                            // Subtle sculpted mouth crease
                            y_raw += 0.008 * mw;
                        } else if ri == 5 || ri == 3 {
                            // Subtle lip volume above & below crease
                            y_raw -= 0.007 * mw;
                        } else if ri == 2 {
                            // Squared heroic chin prominence
                            let cw = 1.0 - (abs_x / 0.038).min(1.0);
                            y_raw -= 0.010 * cw;
                        }
                    }

                    row.push(acc.v([
                        center[0] + x_raw * s,
                        center[1] + y_raw * s,
                        center[2] + z_raw * s,
                    ]));
                }
                grid.push(row);
            }

            // Connect head rings (bottom -> top, CCW outward around +Z)
            let rows = grid.len();
            for r in 0..(rows - 1) {
                let v0 = 1.0 - (r as f32 / (rows - 1) as f32);
                let v1 = 1.0 - ((r + 1) as f32 / (rows - 1) as f32);
                for c in 0..u_segs {
                    let cn = (c + 1) % u_segs;
                    // Front-centered UV so u = 0.5 is nose centerline!
                    let u0 = ((c as f32 / u_segs as f32) + 0.5).rem_euclid(1.0);
                    let u1 = (((c + 1) as f32 / u_segs as f32) + 0.5).rem_euclid(1.0);
                    acc.quad(
                        grid[r][c],
                        grid[r][cn],
                        grid[r + 1][cn],
                        grid[r + 1][c],
                        [[u0, v0], [u1, v0], [u1, v1], [u0, v1]],
                        sh,
                    );
                }
            }
            // Top & bottom caps
            let tc = acc.v([center[0], center[1] + 0.012 * s, center[2] + 0.162 * s]);
            let bc = acc.v([center[0], center[1] + 0.012 * s, center[2] - 0.180 * s]);
            for c in 0..u_segs {
                let cn = (c + 1) % u_segs;
                acc.tri(
                    tc,
                    grid[rows - 1][c],
                    grid[rows - 1][cn],
                    [[0.5, 0.0], [0.5, 0.02], [0.5, 0.02]],
                    sh,
                );
                acc.tri(
                    bc,
                    grid[0][cn],
                    grid[0][c],
                    [[0.5, 1.0], [0.5, 0.98], [0.5, 0.98]],
                    sh,
                );
            }
            // Sculpted Stylized Ears!
            for &side in &[-1.0f32, 1.0f32] {
                acc.add_ellipsoid(
                    [
                        center[0] + side * 0.106 * s,
                        center[1] + 0.012 * s,
                        center[2] + 0.014 * s,
                    ],
                    [0.018 * s, 0.025 * s, 0.036 * s],
                    8,
                    6,
                    sh,
                );
            }
        }
        HeadPartKind::Eyelids => {
            // Phase 31: Sculpted 3D upper & lower eyelid rims hugging the eyeball sphere!
            // Gives focused, heroic World-of-Warcraft expression and eliminates the staring-doll look.
            for &side in &[-1.0f32, 1.0f32] {
                // Upper arched heroic lid + lash line (slightly angled inward for determined gaze)
                let upper = vec![
                    BoneStation {
                        pos: [
                            center[0] + side * 0.024 * s,
                            center[1] - 0.103 * s,
                            center[2] + 0.024 * s,
                        ],
                        rx: 0.0045 * s,
                        ry: Some(0.0065 * s),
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
                        pos: [
                            center[0] + side * 0.036 * s,
                            center[1] - 0.111 * s,
                            center[2] + 0.032 * s,
                        ],
                        rx: 0.0060 * s,
                        ry: Some(0.0080 * s),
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
                        pos: [
                            center[0] + side * 0.050 * s,
                            center[1] - 0.108 * s,
                            center[2] + 0.031 * s,
                        ],
                        rx: 0.0058 * s,
                        ry: Some(0.0076 * s),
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
                        pos: [
                            center[0] + side * 0.062 * s,
                            center[1] - 0.097 * s,
                            center[2] + 0.025 * s,
                        ],
                        rx: 0.0042 * s,
                        ry: Some(0.0060 * s),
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
                    &upper,
                    6,
                    360.0,
                    0.0,
                    0.0,
                    true,
                    true,
                    0.002 * s,
                    0.002 * s,
                    [0.0, 0.0, 1.0],
                    false,
                )?;

                // Subtle lower lid rim cradling the sclera
                let lower = vec![
                    BoneStation {
                        pos: [
                            center[0] + side * 0.026 * s,
                            center[1] - 0.101 * s,
                            center[2] + 0.017 * s,
                        ],
                        rx: 0.0032 * s,
                        ry: Some(0.0050 * s),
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
                        pos: [
                            center[0] + side * 0.043 * s,
                            center[1] - 0.107 * s,
                            center[2] + 0.012 * s,
                        ],
                        rx: 0.0042 * s,
                        ry: Some(0.0060 * s),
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
                        pos: [
                            center[0] + side * 0.060 * s,
                            center[1] - 0.095 * s,
                            center[2] + 0.018 * s,
                        ],
                        rx: 0.0030 * s,
                        ry: Some(0.0048 * s),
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
                    &lower,
                    6,
                    360.0,
                    0.0,
                    0.0,
                    true,
                    true,
                    0.002 * s,
                    0.002 * s,
                    [0.0, 0.0, -1.0],
                    false,
                )?;
            }
        }
        HeadPartKind::EyeSclera => {
            for &side in &[-1.0f32, 1.0f32] {
                acc.add_ellipsoid(
                    [
                        center[0] + side * 0.043 * s,
                        center[1] - 0.092 * s,
                        center[2] + 0.022 * s,
                    ],
                    [0.0185 * s, 0.0155 * s, 0.0125 * s],
                    12,
                    8,
                    FaceShading::Smooth,
                );
            }
        }
        HeadPartKind::EyeIris => {
            // Frontal planar UV iris dome so `StylizedEye` paints limbal ring, radial fibers, pupil & catchlights!
            for &side in &[-1.0f32, 1.0f32] {
                acc.add_frontal_iris_dome(
                    [
                        center[0] + side * 0.042 * s,
                        center[1] - 0.103 * s,
                        center[2] + 0.022 * s,
                    ],
                    [0.0112 * s, 0.0075 * s, 0.0112 * s],
                    12,
                    6,
                    FaceShading::Smooth,
                );
            }
        }
        HeadPartKind::Eyebrows => {
            // Bold chiseled angled heroic eyebrows right along the brow ridge!
            for &side in &[-1.0f32, 1.0f32] {
                let st = vec![
                    BoneStation {
                        pos: [
                            center[0] + side * 0.015 * s,
                            center[1] - 0.118 * s,
                            center[2] + 0.041 * s,
                        ],
                        rx: 0.0085 * s,
                        ry: Some(0.0105 * s),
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
                        pos: [
                            center[0] + side * 0.046 * s,
                            center[1] - 0.115 * s,
                            center[2] + 0.049 * s,
                        ],
                        rx: 0.0105 * s,
                        ry: Some(0.0115 * s),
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
                        pos: [
                            center[0] + side * 0.077 * s,
                            center[1] - 0.096 * s,
                            center[2] + 0.045 * s,
                        ],
                        rx: 0.0065 * s,
                        ry: Some(0.0075 * s),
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
                    &st,
                    6,
                    360.0,
                    0.0,
                    0.0,
                    true,
                    true,
                    0.004 * s,
                    0.004 * s,
                    [0.0, 0.0, 1.0],
                    flat_shaded,
                )?;
            }
        }
        HeadPartKind::HairBangs => {
            // Phase 31: 9 lush chunky WoW-style layered sweeping hair locks framing crown, forehead, temples & cheeks!
            type HairLockSpec = ([f32; 3], [f32; 3], [f32; 3], f32);
            let lock_specs: [HairLockSpec; 9] = [
                // Center-left & center-right sweeping forehead fringe
                (
                    [-0.008, -0.040, 0.140],
                    [-0.025, -0.118, 0.095],
                    [-0.048, -0.124, 0.044],
                    0.038,
                ),
                (
                    [0.026, -0.040, 0.138],
                    [0.046, -0.116, 0.092],
                    [0.070, -0.108, 0.040],
                    0.036,
                ),
                (
                    [0.002, -0.025, 0.148],
                    [0.015, -0.108, 0.108],
                    [0.028, -0.122, 0.056],
                    0.030,
                ),
                // Swept temple locks framing eyes
                (
                    [-0.044, -0.045, 0.132],
                    [-0.076, -0.104, 0.082],
                    [-0.096, -0.084, 0.018],
                    0.034,
                ),
                (
                    [0.052, -0.042, 0.130],
                    [0.088, -0.096, 0.078],
                    [0.104, -0.070, 0.012],
                    0.034,
                ),
                // Lush sideburn / cheek framing locks descending past ears
                (
                    [-0.062, -0.018, 0.118],
                    [-0.104, -0.068, 0.060],
                    [-0.110, -0.042, -0.028],
                    0.032,
                ),
                (
                    [0.062, -0.018, 0.118],
                    [0.104, -0.068, 0.060],
                    [0.110, -0.042, -0.028],
                    0.032,
                ),
                // Upper-back side sweep locks (bridges hair cleanly into hood/collar!)
                (
                    [-0.056, 0.038, 0.115],
                    [-0.108, 0.020, 0.042],
                    [-0.102, 0.028, -0.058],
                    0.036,
                ),
                (
                    [0.056, 0.038, 0.115],
                    [0.108, 0.020, 0.042],
                    [0.102, 0.028, -0.058],
                    0.036,
                ),
            ];
            for (p0, p1, p2, r) in lock_specs {
                let st = vec![
                    BoneStation {
                        pos: add3(center, mul3(p0, s)),
                        rx: r * s,
                        ry: Some(r * 0.68 * s),
                        profile: CrossSectionKind::Shield,
                        twist_deg: 0.0,
                        front_ridge: r * 0.22 * s,
                        back_ridge: 0.0,
                        side_ridge: 0.0,
                        pleat_count: 0,
                        pleat_amp: 0.0,
                        tatter_count: 0,
                        tatter_amp: 0.0,
                        flatten_back: 0.25,
                    },
                    BoneStation {
                        pos: add3(center, mul3(p1, s)),
                        rx: r * 0.90 * s,
                        ry: Some(r * 0.56 * s),
                        profile: CrossSectionKind::Shield,
                        twist_deg: 0.0,
                        front_ridge: r * 0.20 * s,
                        back_ridge: 0.0,
                        side_ridge: 0.0,
                        pleat_count: 0,
                        pleat_amp: 0.0,
                        tatter_count: 0,
                        tatter_amp: 0.0,
                        flatten_back: 0.25,
                    },
                    BoneStation {
                        pos: add3(center, mul3(p2, s)),
                        rx: r * 0.26 * s,
                        ry: Some(r * 0.22 * s),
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
                    &st,
                    6,
                    360.0,
                    0.0,
                    0.0,
                    true,
                    true,
                    0.0,
                    0.022 * s,
                    [0.0, -1.0, 0.0],
                    flat_shaded,
                )?;
            }
        }
        HeadPartKind::BeardShort => {
            let st = vec![
                BoneStation {
                    pos: add3(center, [0.0, -0.032 * s, -0.155 * s]),
                    rx: 0.056 * s,
                    ry: Some(0.055 * s),
                    profile: CrossSectionKind::Shield,
                    twist_deg: 0.0,
                    front_ridge: 0.012 * s,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.4,
                },
                BoneStation {
                    pos: add3(center, [0.0, -0.022 * s, -0.095 * s]),
                    rx: 0.094 * s,
                    ry: Some(0.088 * s),
                    profile: CrossSectionKind::Shield,
                    twist_deg: 0.0,
                    front_ridge: 0.010 * s,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.5,
                },
            ];
            build_bone_tube(
                acc,
                &st,
                8,
                210.0,
                0.0,
                0.014 * s,
                true,
                true,
                0.0,
                0.0,
                [0.0, -1.0, 0.0],
                flat_shaded,
            )?;
        }
        HeadPartKind::BeardFull => {
            // Sculpted contoured heroic jawline beard + drooping mustache!
            let beard = vec![
                BoneStation {
                    pos: add3(center, [0.0, -0.048 * s, -0.185 * s]),
                    rx: 0.032 * s,
                    ry: Some(0.042 * s),
                    profile: CrossSectionKind::Shield,
                    twist_deg: 0.0,
                    front_ridge: 0.018 * s,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.45,
                },
                BoneStation {
                    pos: add3(center, [0.0, -0.036 * s, -0.132 * s]),
                    rx: 0.072 * s,
                    ry: Some(0.076 * s),
                    profile: CrossSectionKind::Shield,
                    twist_deg: 0.0,
                    front_ridge: 0.016 * s,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.45,
                },
                BoneStation {
                    pos: add3(center, [0.0, -0.022 * s, -0.078 * s]),
                    rx: 0.100 * s,
                    ry: Some(0.094 * s),
                    profile: CrossSectionKind::Shield,
                    twist_deg: 0.0,
                    front_ridge: 0.008 * s,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.50,
                },
            ];
            build_bone_tube(
                acc,
                &beard,
                10,
                220.0,
                0.0,
                0.016 * s,
                true,
                true,
                0.0,
                0.0,
                [0.0, -1.0, 0.0],
                flat_shaded,
            )?;
            for &side in &[-1.0f32, 1.0f32] {
                let stache = vec![
                    BoneStation {
                        pos: add3(center, [side * 0.006 * s, -0.118 * s, -0.046 * s]),
                        rx: 0.011 * s,
                        ry: Some(0.012 * s),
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
                        pos: add3(center, [side * 0.036 * s, -0.110 * s, -0.056 * s]),
                        rx: 0.012 * s,
                        ry: Some(0.012 * s),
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
                        pos: add3(center, [side * 0.058 * s, -0.094 * s, -0.080 * s]),
                        rx: 0.008 * s,
                        ry: Some(0.009 * s),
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
                    &stache,
                    6,
                    360.0,
                    0.0,
                    0.0,
                    true,
                    true,
                    0.003 * s,
                    0.006 * s,
                    [0.0, -1.0, 0.0],
                    flat_shaded,
                )?;
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// 5. SculptedSkull & SculptedSkeletonTorso (Razor-Crisp Faceted Skeleton!)
// ---------------------------------------------------------------------------

pub(super) fn build_sculpted_skull(
    acc: &mut MeshAcc,
    center: [f32; 3],
    s: f32,
    part: SkullPartKind,
) -> Result<(), ModelError> {
    match part {
        SkullPartKind::CraniumAndJaw => {
            // 1. Clean faceted Cranium & Cheekbones & Upper Maxilla (zero marching-cubes wobble!)
            let u_segs = 16usize;
            let rings: [(f32, f32, f32, f32); 11] = [
                (-0.068, 0.064, 0.095, 0.052), // 0: maxilla teeth base
                (-0.042, 0.076, 0.104, 0.066), // 1: upper jaw / nasal base
                (-0.016, 0.108, 0.114, 0.092), // 2: flared zygomatic cheekbones!
                (0.008, 0.106, 0.108, 0.114),  // 3: lower eye socket rim
                (0.032, 0.102, 0.102, 0.126),  // 4: deep eye sockets
                (0.056, 0.112, 0.120, 0.130),  // 5: sharp bony brow ridge!
                (0.084, 0.114, 0.116, 0.132),  // 6: forehead
                (0.112, 0.106, 0.106, 0.124),  // 7: upper vault
                (0.136, 0.088, 0.088, 0.104),  // 8: cranium top
                (0.154, 0.058, 0.058, 0.068),  // 9: crown
                (0.164, 0.025, 0.025, 0.030),  // 10: apex
            ];
            let mut grid: Vec<Vec<usize>> = Vec::with_capacity(rings.len());
            for (ri, &(rz, rx, ry_f, ry_b)) in rings.iter().enumerate() {
                let mut row = Vec::with_capacity(u_segs);
                for iu in 0..u_segs {
                    let ang = (iu as f32 / u_segs as f32) * TAU;
                    let sx = ang.sin();
                    let sy = -ang.cos();
                    let front_w = (-sy).max(0.0);
                    let ry = if sy < 0.0 { ry_f } else { ry_b };
                    let x = sx * rx;
                    let mut y = sy * ry + 0.015;
                    // Deep carved hollow eye sockets!
                    if (ri == 3 || ri == 4) && front_w > 0.55 {
                        let ex = ((x.abs() - 0.046) / 0.032).abs();
                        if ex < 1.0 {
                            y += (1.0 - ex * ex) * (if ri == 4 { 0.042 } else { 0.024 });
                        }
                    }
                    // Inverted-V Nasal cavity!
                    if (ri == 1 || ri == 2) && front_w > 0.85 {
                        let nx = (x.abs() / 0.022).min(1.0);
                        y += (1.0 - nx * nx) * 0.030;
                    }
                    // Protruding cheekbone flare!
                    if ri == 2 && front_w > 0.25 && x.abs() > 0.058 {
                        y -= 0.016;
                    }
                    row.push(acc.v([center[0] + x * s, center[1] + y * s, center[2] + rz * s]));
                }
                grid.push(row);
            }
            let nr = grid.len();
            for r in 0..(nr - 1) {
                let v0 = 1.0 - r as f32 / (nr - 1) as f32;
                let v1 = 1.0 - (r + 1) as f32 / (nr - 1) as f32;
                for c in 0..u_segs {
                    let cn = (c + 1) % u_segs;
                    let u0 = c as f32 / u_segs as f32;
                    let u1 = (c + 1) as f32 / u_segs as f32;
                    acc.quad(
                        grid[r][c],
                        grid[r][cn],
                        grid[r + 1][cn],
                        grid[r + 1][c],
                        [[u0, v0], [u1, v0], [u1, v1], [u0, v1]],
                        FaceShading::Flat,
                    );
                }
            }
            let tc = acc.v([center[0], center[1] + 0.015 * s, center[2] + 0.170 * s]);
            let bc = acc.v([center[0], center[1] + 0.010 * s, center[2] - 0.072 * s]);
            for c in 0..u_segs {
                let cn = (c + 1) % u_segs;
                acc.tri(
                    tc,
                    grid[nr - 1][c],
                    grid[nr - 1][cn],
                    [[0.5, 0.0], [0.5, 0.02], [0.5, 0.02]],
                    FaceShading::Flat,
                );
                acc.tri(
                    bc,
                    grid[0][cn],
                    grid[0][c],
                    [[0.5, 1.0], [0.5, 0.98], [0.5, 0.98]],
                    FaceShading::Flat,
                );
            }
            // 2. Articulated Grinning Mandible Jawbone (clean U-arch!)
            let jaw_pts = vec![
                BoneStation {
                    pos: add3(center, [-0.074 * s, -0.010 * s, -0.025 * s]),
                    rx: 0.018 * s,
                    ry: Some(0.022 * s),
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
                    pos: add3(center, [-0.056 * s, -0.068 * s, -0.104 * s]),
                    rx: 0.020 * s,
                    ry: Some(0.022 * s),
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
                    pos: add3(center, [0.0, -0.095 * s, -0.114 * s]),
                    rx: 0.022 * s,
                    ry: Some(0.026 * s),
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
                    pos: add3(center, [0.056 * s, -0.068 * s, -0.104 * s]),
                    rx: 0.020 * s,
                    ry: Some(0.022 * s),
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
                    pos: add3(center, [0.074 * s, -0.010 * s, -0.025 * s]),
                    rx: 0.018 * s,
                    ry: Some(0.022 * s),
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
                &jaw_pts,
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
        }
        SkullPartKind::DarkSockets => {
            // Pitch-black recessed hollow eye sockets + dark nasal triangle + mouth shadow!
            for &side in &[-1.0f32, 1.0f32] {
                acc.add_ellipsoid(
                    [
                        center[0] + side * 0.046 * s,
                        center[1] - 0.076 * s,
                        center[2] + 0.028 * s,
                    ],
                    [0.032 * s, 0.026 * s, 0.026 * s],
                    10,
                    6,
                    FaceShading::Flat,
                );
            }
            acc.add_ellipsoid(
                [center[0], center[1] - 0.088 * s, center[2] - 0.012 * s],
                [0.018 * s, 0.022 * s, 0.022 * s],
                8,
                5,
                FaceShading::Flat,
            );
            acc.add_ellipsoid(
                [center[0], center[1] - 0.068 * s, center[2] - 0.082 * s],
                [0.048 * s, 0.036 * s, 0.026 * s],
                8,
                5,
                FaceShading::Flat,
            );
        }
        SkullPartKind::TeethRow => {
            // Individual crisp sculpted grinning upper & lower teeth!
            for i in -2i32..=2 {
                let x = i as f32 * 0.019 * s;
                let y_arch = -0.094 * s + (i.abs() as f32) * 0.008 * s;
                acc.add_ellipsoid(
                    [center[0] + x, center[1] + y_arch, center[2] - 0.072 * s],
                    [0.008 * s, 0.009 * s, 0.013 * s],
                    6,
                    4,
                    FaceShading::Flat,
                );
                acc.add_ellipsoid(
                    [
                        center[0] + x * 0.92,
                        center[1] + y_arch + 0.004 * s,
                        center[2] - 0.095 * s,
                    ],
                    [0.0075 * s, 0.0085 * s, 0.011 * s],
                    6,
                    4,
                    FaceShading::Flat,
                );
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// 6. SculptedGnollHead — Chiseled Stylized Hyena Warrior Head!
// ---------------------------------------------------------------------------

pub(super) fn build_sculpted_gnoll_head(
    acc: &mut MeshAcc,
    center: [f32; 3],
    s: f32,
    part: GnollHeadPartKind,
) -> Result<(), ModelError> {
    match part {
        GnollHeadPartKind::FurHead => {
            // 1. Angular chiseled canine skull + tapered snout (clean BoneTube along -Y!)
            let head_st = vec![
                BoneStation {
                    pos: add3(center, [0.0, 0.12 * s, 0.02 * s]),
                    rx: 0.095 * s,
                    ry: Some(0.085 * s),
                    profile: CrossSectionKind::OctagonBevel,
                    twist_deg: 0.0,
                    front_ridge: 0.025 * s,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                BoneStation {
                    pos: add3(center, [0.0, 0.01 * s, 0.03 * s]),
                    rx: 0.135 * s,
                    ry: Some(0.118 * s),
                    profile: CrossSectionKind::OctagonBevel,
                    twist_deg: 0.0,
                    front_ridge: 0.028 * s,
                    back_ridge: 0.0,
                    side_ridge: 0.025 * s,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                BoneStation {
                    pos: add3(center, [0.0, -0.09 * s, 0.02 * s]),
                    rx: 0.105 * s,
                    ry: Some(0.088 * s),
                    profile: CrossSectionKind::SquareBevel,
                    twist_deg: 0.0,
                    front_ridge: 0.024 * s,
                    back_ridge: 0.0,
                    side_ridge: 0.018 * s,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.25,
                },
                BoneStation {
                    pos: add3(center, [0.0, -0.21 * s, 0.005 * s]),
                    rx: 0.068 * s,
                    ry: Some(0.056 * s),
                    profile: CrossSectionKind::SquareBevel,
                    twist_deg: 0.0,
                    front_ridge: 0.018 * s,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.35,
                },
                BoneStation {
                    pos: add3(center, [0.0, -0.285 * s, -0.002 * s]),
                    rx: 0.048 * s,
                    ry: Some(0.040 * s),
                    profile: CrossSectionKind::SquareBevel,
                    twist_deg: 0.0,
                    front_ridge: 0.010 * s,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.35,
                },
            ];
            build_bone_tube(
                acc,
                &head_st,
                8,
                360.0,
                0.0,
                0.0,
                true,
                true,
                0.02 * s,
                0.012 * s,
                [0.0, 0.0, 1.0],
                true,
            )?;

            // 2. Open snarling lower jaw angled downward!
            let jaw_st = vec![
                BoneStation {
                    pos: add3(center, [0.0, -0.04 * s, -0.055 * s]),
                    rx: 0.072 * s,
                    ry: Some(0.042 * s),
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
                    pos: add3(center, [0.0, -0.15 * s, -0.105 * s]),
                    rx: 0.056 * s,
                    ry: Some(0.032 * s),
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
                    pos: add3(center, [0.0, -0.245 * s, -0.135 * s]),
                    rx: 0.038 * s,
                    ry: Some(0.024 * s),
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
                &jaw_st,
                6,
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

            // 3. Fierce Angled Brow Plates + Tall Swept Notched Hyena Ears + Swept Cheek-Fur Tufts!
            for &side in &[-1.0f32, 1.0f32] {
                let brow = vec![
                    BoneStation {
                        pos: add3(center, [side * 0.022 * s, -0.105 * s, 0.068 * s]),
                        rx: 0.018 * s,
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
                    BoneStation {
                        pos: add3(center, [side * 0.095 * s, -0.072 * s, 0.088 * s]),
                        rx: 0.022 * s,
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
                ];
                build_bone_tube(
                    acc,
                    &brow,
                    5,
                    360.0,
                    0.0,
                    0.0,
                    true,
                    true,
                    0.008 * s,
                    0.01 * s,
                    [0.0, 0.0, 1.0],
                    true,
                )?;

                // Tall pointed swept hyena ears!
                let ear = vec![
                    BoneStation {
                        pos: add3(center, [side * 0.082 * s, 0.015 * s, 0.095 * s]),
                        rx: 0.044 * s,
                        ry: Some(0.024 * s),
                        profile: CrossSectionKind::Diamond,
                        twist_deg: side * -22.0,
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
                        pos: add3(center, [side * 0.145 * s, 0.062 * s, 0.225 * s]),
                        rx: 0.032 * s,
                        ry: Some(0.014 * s),
                        profile: CrossSectionKind::Diamond,
                        twist_deg: side * -22.0,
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
                        pos: add3(center, [side * 0.175 * s, 0.095 * s, 0.305 * s]),
                        rx: 0.010 * s,
                        ry: Some(0.006 * s),
                        profile: CrossSectionKind::Diamond,
                        twist_deg: side * -22.0,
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
                    &ear,
                    4,
                    360.0,
                    0.0,
                    0.0,
                    true,
                    true,
                    0.0,
                    0.028 * s,
                    [0.0, -1.0, 0.0],
                    true,
                )?;

                // Jagged swept cheek fur tufts!
                let cheek = vec![
                    BoneStation {
                        pos: add3(center, [side * 0.105 * s, -0.01 * s, -0.015 * s]),
                        rx: 0.038 * s,
                        ry: Some(0.028 * s),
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
                        pos: add3(center, [side * 0.185 * s, 0.045 * s, -0.045 * s]),
                        rx: 0.012 * s,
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
                    &cheek,
                    4,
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
        GnollHeadPartKind::WetNoseAndMouth => {
            acc.add_ellipsoid(
                add3(center, [0.0, -0.295 * s, 0.012 * s]),
                [0.038 * s, 0.026 * s, 0.024 * s],
                8,
                5,
                FaceShading::Flat,
            );
            // Dark inner mouth throat behind fangs!
            acc.add_ellipsoid(
                add3(center, [0.0, -0.145 * s, -0.055 * s]),
                [0.052 * s, 0.088 * s, 0.036 * s],
                8,
                5,
                FaceShading::Flat,
            );
        }
        GnollHeadPartKind::GlowingEyes => {
            // Slanted fierce predator eye slits seated snugly UNDER the brow plates!
            for &side in &[-1.0f32, 1.0f32] {
                acc.add_ellipsoid(
                    add3(center, [side * 0.068 * s, -0.095 * s, 0.046 * s]),
                    [0.022 * s, 0.018 * s, 0.013 * s],
                    8,
                    5,
                    FaceShading::Smooth,
                );
            }
        }
        GnollHeadPartKind::IvoryFangs => {
            for &side in &[-1.0f32, 1.0f32] {
                // Long sharp upper canine fangs + smaller back premolar!
                for &(x, y, z0, z1, r) in &[
                    (0.038f32, -0.232f32, -0.025f32, -0.072f32, 0.011f32),
                    (0.052, -0.175, -0.022, -0.052, 0.0085),
                    (0.030, -0.215, -0.118, -0.074, 0.0095),
                ] {
                    let f_st = vec![
                        BoneStation {
                            pos: add3(center, [side * x * s, y * s, z0 * s]),
                            rx: r * s,
                            ry: Some(r * s),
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
                            pos: add3(center, [side * x * s, y * s, z1 * s]),
                            rx: r * 0.25 * s,
                            ry: Some(r * 0.25 * s),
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
                        &f_st,
                        4,
                        360.0,
                        0.0,
                        0.0,
                        true,
                        true,
                        0.0,
                        0.014 * s,
                        [0.0, -1.0, 0.0],
                        true,
                    )?;
                }
            }
        }
        GnollHeadPartKind::InnerEars => {
            for &side in &[-1.0f32, 1.0f32] {
                let ear = vec![
                    BoneStation {
                        pos: add3(center, [side * 0.088 * s, 0.004 * s, 0.110 * s]),
                        rx: 0.026 * s,
                        ry: Some(0.010 * s),
                        profile: CrossSectionKind::Diamond,
                        twist_deg: side * -22.0,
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
                        pos: add3(center, [side * 0.142 * s, 0.048 * s, 0.220 * s]),
                        rx: 0.016 * s,
                        ry: Some(0.006 * s),
                        profile: CrossSectionKind::Diamond,
                        twist_deg: side * -22.0,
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
                    &ear,
                    4,
                    360.0,
                    0.0,
                    0.0,
                    true,
                    true,
                    0.0,
                    0.018 * s,
                    [0.0, -1.0, 0.0],
                    true,
                )?;
            }
        }
    }
    Ok(())
}
