use super::*;

// ---------------------------------------------------------------------------
// 4. StylizedWeapon Crisp Hard-Surface Presets
// ---------------------------------------------------------------------------

pub(super) fn build_stylized_weapon(
    pb: &mut PartBuilder,
    preset: WeaponPreset,
    origin: [f32; 3],
    rot_deg: [f32; 3],
    scale: f32,
    notched: bool,
) -> Result<(), ModelError> {
    let mut local = PartBuilder::new();
    match preset {
        WeaponPreset::BroadswordBlade => {
            // Crisp beveled diamond-section fantasy broadsword blade along +Z (0.14 -> 1.08)
            let mut rings = vec![
                LoftRing {
                    center: [0.0, 0.0, 0.12],
                    rx: 0.044,
                    ry: 0.015,
                    rot_deg: [0.0; 3],
                    front_ridge: 0.004,
                    back_ridge: 0.004,
                    side_ridge: 0.006,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                LoftRing {
                    center: [0.0, 0.0, 0.42],
                    rx: 0.041,
                    ry: 0.014,
                    rot_deg: [0.0; 3],
                    front_ridge: 0.004,
                    back_ridge: 0.004,
                    side_ridge: 0.006,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                LoftRing {
                    center: [0.0, 0.0, 0.72],
                    rx: 0.036,
                    ry: 0.012,
                    rot_deg: [0.0; 3],
                    front_ridge: 0.003,
                    back_ridge: 0.003,
                    side_ridge: 0.005,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                LoftRing {
                    center: [0.0, 0.0, 0.92],
                    rx: 0.024,
                    ry: 0.009,
                    rot_deg: [0.0; 3],
                    front_ridge: 0.002,
                    back_ridge: 0.002,
                    side_ridge: 0.004,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
            ];
            if notched {
                rings[1].rx = 0.033;
                rings[1].center[0] = 0.006;
                rings[2].rx = 0.029;
                rings[2].center[0] = -0.005;
            }
            build_faceted_loft(
                &mut local, &rings, 4, 360.0, 0.0, 0.0, true, true, 0.14, 0.0, true,
            )?;
        }
        WeaponPreset::BroadswordHilt => {
            // Grip (-0.12 -> 0.11)
            let grip = vec![
                LoftRing {
                    center: [0.0, 0.0, -0.14],
                    rx: 0.021,
                    ry: 0.019,
                    rot_deg: [0.0; 3],
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                LoftRing {
                    center: [0.0, 0.0, 0.11],
                    rx: 0.023,
                    ry: 0.021,
                    rot_deg: [0.0; 3],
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
            build_faceted_loft(
                &mut local, &grip, 8, 360.0, 0.0, 0.0, true, true, 0.0, 0.0, true,
            )?;
            // Faceted diamond pommel
            let pommel = vec![
                LoftRing {
                    center: [0.0, 0.0, -0.22],
                    rx: 0.022,
                    ry: 0.022,
                    rot_deg: [0.0; 3],
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                LoftRing {
                    center: [0.0, 0.0, -0.18],
                    rx: 0.036,
                    ry: 0.036,
                    rot_deg: [0.0; 3],
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                LoftRing {
                    center: [0.0, 0.0, -0.13],
                    rx: 0.022,
                    ry: 0.022,
                    rot_deg: [0.0; 3],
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
            build_faceted_loft(
                &mut local, &pommel, 6, 360.0, 0.0, 0.0, true, true, 0.02, 0.03, true,
            )?;
            // Angled winged beveled crossguard!
            build_armor_plate(
                &mut local,
                &[
                    [-0.145, 0.145],
                    [-0.125, 0.095],
                    [0.0, 0.088],
                    [0.125, 0.095],
                    [0.145, 0.145],
                    [0.055, 0.142],
                    [0.0, 0.165],
                    [-0.055, 0.142],
                ],
                [0.0, 0.0, 0.0],
                [0.0; 3],
                0.036,
                0.22,
                0.010,
                0.008,
                0.0,
                true,
            )?;
        }
        WeaponPreset::WarhammerHead => {
            // Heavy chamfered octagonal cleric warhammer head along X (-0.14 .. +0.14) at z = 0.44
            let head_rings = vec![
                LoftRing {
                    center: [0.0, 0.0, -0.135],
                    rx: 0.068,
                    ry: 0.068,
                    rot_deg: [0.0; 3],
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                LoftRing {
                    center: [0.0, 0.0, -0.105],
                    rx: 0.086,
                    ry: 0.086,
                    rot_deg: [0.0; 3],
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                LoftRing {
                    center: [0.0, 0.0, -0.055],
                    rx: 0.074,
                    ry: 0.074,
                    rot_deg: [0.0; 3],
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                LoftRing {
                    center: [0.0, 0.0, 0.055],
                    rx: 0.074,
                    ry: 0.074,
                    rot_deg: [0.0; 3],
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                LoftRing {
                    center: [0.0, 0.0, 0.105],
                    rx: 0.086,
                    ry: 0.086,
                    rot_deg: [0.0; 3],
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                LoftRing {
                    center: [0.0, 0.0, 0.135],
                    rx: 0.068,
                    ry: 0.068,
                    rot_deg: [0.0; 3],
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
            let mut head = PartBuilder::new();
            build_faceted_loft(
                &mut head,
                &head_rings,
                8,
                360.0,
                22.5,
                0.0,
                true,
                true,
                0.012,
                0.012,
                true,
            )?;
            head.transform([0.0, 0.0, 0.44], [0.0, 90.0, 0.0], 1.0);
            // Copy head into local
            for p in head.positions {
                local.add_vert(p);
            }
            local.tris.extend(head.tris);
            // Top finial spike
            let spike = vec![
                LoftRing {
                    center: [0.0, 0.0, 0.51],
                    rx: 0.032,
                    ry: 0.032,
                    rot_deg: [0.0; 3],
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                LoftRing {
                    center: [0.0, 0.0, 0.55],
                    rx: 0.018,
                    ry: 0.018,
                    rot_deg: [0.0; 3],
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
            build_faceted_loft(
                &mut local, &spike, 4, 360.0, 0.0, 0.0, true, true, 0.045, 0.0, true,
            )?;
        }
        WeaponPreset::WarhammerHaft => {
            let haft = vec![
                LoftRing {
                    center: [0.0, 0.0, -0.18],
                    rx: 0.032,
                    ry: 0.032,
                    rot_deg: [0.0; 3],
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                LoftRing {
                    center: [0.0, 0.0, -0.13],
                    rx: 0.023,
                    ry: 0.023,
                    rot_deg: [0.0; 3],
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                LoftRing {
                    center: [0.0, 0.0, 0.36],
                    rx: 0.026,
                    ry: 0.026,
                    rot_deg: [0.0; 3],
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                LoftRing {
                    center: [0.0, 0.0, 0.51],
                    rx: 0.036,
                    ry: 0.036,
                    rot_deg: [0.0; 3],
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
            build_faceted_loft(
                &mut local, &haft, 8, 360.0, 0.0, 0.0, true, true, 0.0, 0.025, true,
            )?;
        }
        WeaponPreset::GnarledStaffWood => {
            // Twisted, gnarled organic faceted wizard staff (z: 0.0 .. 1.82) + 3 dramatic claw prongs!
            let shaft = vec![
                LoftRing {
                    center: [0.0, 0.0, 0.00],
                    rx: 0.022,
                    ry: 0.022,
                    rot_deg: [0.0; 3],
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                LoftRing {
                    center: [0.015, 0.005, 0.45],
                    rx: 0.025,
                    ry: 0.024,
                    rot_deg: [0.0, 0.0, 15.0],
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                LoftRing {
                    center: [-0.012, -0.008, 0.92],
                    rx: 0.027,
                    ry: 0.026,
                    rot_deg: [0.0, 0.0, -10.0],
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                LoftRing {
                    center: [0.020, 0.010, 1.38],
                    rx: 0.032,
                    ry: 0.030,
                    rot_deg: [0.0, 0.0, 20.0],
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                LoftRing {
                    center: [-0.006, 0.0, 1.68],
                    rx: 0.044,
                    ry: 0.042,
                    rot_deg: [0.0, 0.0, 0.0],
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
            build_faceted_loft(
                &mut local, &shaft, 7, 360.0, 0.0, 0.0, true, true, 0.02, 0.02, true,
            )?;
            // 3 gnarled wooden embracing prongs cradling the giant cyan crystal!
            for (ang_deg, h_tip) in [(0.0f32, 2.04f32), (125.0, 1.98), (245.0, 2.01)] {
                let rad = ang_deg.to_radians();
                let (cx, sy) = (rad.cos(), rad.sin());
                let prong = vec![
                    LoftRing {
                        center: [cx * 0.028, sy * 0.028, 1.63],
                        rx: 0.024,
                        ry: 0.024,
                        rot_deg: [0.0; 3],
                        front_ridge: 0.0,
                        back_ridge: 0.0,
                        side_ridge: 0.0,
                        pleat_count: 0,
                        pleat_amp: 0.0,
                        tatter_count: 0,
                        tatter_amp: 0.0,
                        flatten_back: 0.0,
                    },
                    LoftRing {
                        center: [cx * 0.095, sy * 0.095, 1.82],
                        rx: 0.018,
                        ry: 0.018,
                        rot_deg: [0.0; 3],
                        front_ridge: 0.0,
                        back_ridge: 0.0,
                        side_ridge: 0.0,
                        pleat_count: 0,
                        pleat_amp: 0.0,
                        tatter_count: 0,
                        tatter_amp: 0.0,
                        flatten_back: 0.0,
                    },
                    LoftRing {
                        center: [cx * 0.068, sy * 0.068, h_tip],
                        rx: 0.010,
                        ry: 0.010,
                        rot_deg: [0.0; 3],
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
                build_faceted_loft(
                    &mut local, &prong, 5, 360.0, 0.0, 0.0, true, true, 0.035, 0.0, true,
                )?;
            }
        }
        WeaponPreset::StaffCrystalCluster => {
            // HUGE dramatic blazing diamond-faceted cyan crystal (matches reference Enchanter!)
            let main_c = vec![
                LoftRing {
                    center: [0.0, 0.0, 1.72],
                    rx: 0.032,
                    ry: 0.028,
                    rot_deg: [0.0; 3],
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                LoftRing {
                    center: [0.0, 0.0, 1.92],
                    rx: 0.092,
                    ry: 0.078,
                    rot_deg: [0.0; 3],
                    front_ridge: 0.010,
                    back_ridge: 0.010,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                LoftRing {
                    center: [0.0, 0.0, 2.04],
                    rx: 0.068,
                    ry: 0.058,
                    rot_deg: [0.0; 3],
                    front_ridge: 0.008,
                    back_ridge: 0.008,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
            ];
            build_faceted_loft(
                &mut local, &main_c, 6, 360.0, 0.0, 0.0, true, true, 0.22, 0.04, true,
            )?;
            // Secondary angled shard
            let shard = vec![
                LoftRing {
                    center: [-0.068, -0.01, 1.82],
                    rx: 0.018,
                    ry: 0.016,
                    rot_deg: [0.0, -18.0, 0.0],
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                LoftRing {
                    center: [-0.105, -0.01, 1.97],
                    rx: 0.036,
                    ry: 0.030,
                    rot_deg: [0.0, -18.0, 0.0],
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
            build_faceted_loft(
                &mut local, &shard, 5, 360.0, 0.0, 0.0, true, true, 0.11, 0.03, true,
            )?;
        }
        WeaponPreset::GreataxeBlades => {
            // Colossal razor-beveled gothic twin-bit battleaxe blades!
            build_armor_plate(
                &mut local,
                &[
                    [-0.03, 1.72],
                    [-0.22, 1.62],
                    [-0.44, 1.48],
                    [-0.50, 1.72],
                    [-0.52, 1.98],
                    [-0.44, 2.26],
                    [-0.20, 2.12],
                    [-0.03, 2.02],
                ],
                [0.0, 0.0, 0.0],
                [0.0; 3],
                0.044,
                0.24,
                0.016,
                0.012,
                0.0,
                true,
            )?;
            build_armor_plate(
                &mut local,
                &[
                    [0.03, 1.74],
                    [0.18, 1.66],
                    [0.36, 1.54],
                    [0.42, 1.88],
                    [0.36, 2.20],
                    [0.18, 2.08],
                    [0.03, 2.00],
                ],
                [0.0, 0.0, 0.0],
                [0.0; 3],
                0.040,
                0.24,
                0.014,
                0.010,
                0.0,
                true,
            )?;
            // Gothic top spear finial
            let fin = vec![
                LoftRing {
                    center: [0.0, 0.0, 2.08],
                    rx: 0.055,
                    ry: 0.032,
                    rot_deg: [0.0; 3],
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                LoftRing {
                    center: [0.0, 0.0, 2.24],
                    rx: 0.032,
                    ry: 0.018,
                    rot_deg: [0.0; 3],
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
            build_faceted_loft(
                &mut local, &fin, 4, 360.0, 0.0, 0.0, true, true, 0.24, 0.0, true,
            )?;
        }
        WeaponPreset::GreataxeEmberEdge => {
            // Blazing molten-orange crescent cutting strips on both axe edges!
            build_armor_plate(
                &mut local,
                &[
                    [-0.45, 1.49],
                    [-0.525, 1.72],
                    [-0.545, 1.98],
                    [-0.45, 2.25],
                    [-0.41, 2.16],
                    [-0.48, 1.96],
                    [-0.46, 1.72],
                    [-0.41, 1.57],
                ],
                [0.0, 0.0, 0.0],
                [0.0; 3],
                0.032,
                0.15,
                0.008,
                0.0,
                0.0,
                true,
            )?;
            build_armor_plate(
                &mut local,
                &[
                    [0.37, 1.55],
                    [0.445, 1.88],
                    [0.37, 2.19],
                    [0.33, 2.11],
                    [0.39, 1.88],
                    [0.33, 1.63],
                ],
                [0.0, 0.0, 0.0],
                [0.0; 3],
                0.030,
                0.15,
                0.008,
                0.0,
                0.0,
                true,
            )?;
        }
        WeaponPreset::GreataxeHaft => {
            let haft = vec![
                LoftRing {
                    center: [0.0, 0.0, 0.04],
                    rx: 0.046,
                    ry: 0.046,
                    rot_deg: [0.0; 3],
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                LoftRing {
                    center: [0.0, 0.0, 0.14],
                    rx: 0.032,
                    ry: 0.032,
                    rot_deg: [0.0; 3],
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                LoftRing {
                    center: [0.0, 0.0, 1.64],
                    rx: 0.036,
                    ry: 0.036,
                    rot_deg: [0.0; 3],
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                LoftRing {
                    center: [0.0, 0.0, 2.12],
                    rx: 0.052,
                    ry: 0.048,
                    rot_deg: [0.0; 3],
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
            build_faceted_loft(
                &mut local, &haft, 8, 360.0, 0.0, 0.0, true, true, 0.02, 0.04, true,
            )?;
        }
        WeaponPreset::SpikedClubWood => {
            let club = vec![
                LoftRing {
                    center: [0.0, 0.0, -0.14],
                    rx: 0.026,
                    ry: 0.026,
                    rot_deg: [0.0; 3],
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                LoftRing {
                    center: [0.0, 0.0, 0.12],
                    rx: 0.030,
                    ry: 0.030,
                    rot_deg: [0.0; 3],
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                LoftRing {
                    center: [0.0, 0.0, 0.44],
                    rx: 0.056,
                    ry: 0.052,
                    rot_deg: [0.0; 3],
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                LoftRing {
                    center: [0.0, 0.0, 0.72],
                    rx: 0.088,
                    ry: 0.082,
                    rot_deg: [0.0; 3],
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                LoftRing {
                    center: [0.0, 0.0, 0.84],
                    rx: 0.068,
                    ry: 0.064,
                    rot_deg: [0.0; 3],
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
            build_faceted_loft(
                &mut local, &club, 8, 360.0, 0.0, 0.0, true, true, 0.03, 0.02, true,
            )?;
        }
        WeaponPreset::SpikedClubSpikes => {
            // Forged iron bands + 10 sharp jagged bone/iron spikes bristling from the club head!
            for &z_band in &[0.52f32, 0.72f32] {
                let r = if z_band > 0.6 { 0.092 } else { 0.068 };
                let band = vec![
                    LoftRing {
                        center: [0.0, 0.0, z_band - 0.022],
                        rx: r,
                        ry: r,
                        rot_deg: [0.0; 3],
                        front_ridge: 0.0,
                        back_ridge: 0.0,
                        side_ridge: 0.0,
                        pleat_count: 0,
                        pleat_amp: 0.0,
                        tatter_count: 0,
                        tatter_amp: 0.0,
                        flatten_back: 0.0,
                    },
                    LoftRing {
                        center: [0.0, 0.0, z_band + 0.022],
                        rx: r,
                        ry: r,
                        rot_deg: [0.0; 3],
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
                build_faceted_loft(
                    &mut local, &band, 8, 360.0, 0.0, 0.0, true, true, 0.0, 0.0, true,
                )?;
                for i in 0..5 {
                    let ang = (i as f32 / 5.0) * TAU + if z_band > 0.6 { 0.35 } else { 0.0 };
                    let dir = [ang.cos(), ang.sin(), 0.18];
                    let root = [ang.cos() * (r - 0.015), ang.sin() * (r - 0.015), z_band];
                    add_sculpted_tuft(&mut local, root, dir, [0.0, 0.0, 1.0], 0.10, 0.026, 0.026);
                }
            }
        }
        WeaponPreset::LanternCage => {
            // Crisp gothic brass lantern frame hanging from z = 0.0 down to -0.34
            let roof = vec![
                LoftRing {
                    center: [0.0, 0.0, -0.10],
                    rx: 0.092,
                    ry: 0.092,
                    rot_deg: [0.0; 3],
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                LoftRing {
                    center: [0.0, 0.0, -0.05],
                    rx: 0.048,
                    ry: 0.048,
                    rot_deg: [0.0; 3],
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                LoftRing {
                    center: [0.0, 0.0, 0.00],
                    rx: 0.022,
                    ry: 0.022,
                    rot_deg: [0.0; 3],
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
            build_faceted_loft(
                &mut local, &roof, 4, 360.0, 45.0, 0.0, true, true, 0.02, 0.0, true,
            )?;
            let base = vec![
                LoftRing {
                    center: [0.0, 0.0, -0.32],
                    rx: 0.078,
                    ry: 0.078,
                    rot_deg: [0.0; 3],
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                LoftRing {
                    center: [0.0, 0.0, -0.28],
                    rx: 0.088,
                    ry: 0.088,
                    rot_deg: [0.0; 3],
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
            build_faceted_loft(
                &mut local, &base, 4, 360.0, 45.0, 0.0, true, true, 0.0, 0.02, true,
            )?;
            // 4 crisp corner struts
            for (sx, sy) in [(1.0f32, 1.0f32), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)] {
                let strut = vec![
                    LoftRing {
                        center: [sx * 0.056, sy * 0.056, -0.28],
                        rx: 0.011,
                        ry: 0.011,
                        rot_deg: [0.0; 3],
                        front_ridge: 0.0,
                        back_ridge: 0.0,
                        side_ridge: 0.0,
                        pleat_count: 0,
                        pleat_amp: 0.0,
                        tatter_count: 0,
                        tatter_amp: 0.0,
                        flatten_back: 0.0,
                    },
                    LoftRing {
                        center: [sx * 0.060, sy * 0.060, -0.10],
                        rx: 0.011,
                        ry: 0.011,
                        rot_deg: [0.0; 3],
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
                build_faceted_loft(
                    &mut local, &strut, 4, 360.0, 0.0, 0.0, true, true, 0.0, 0.0, true,
                )?;
            }
        }
        WeaponPreset::LanternCore => {
            let core = vec![
                LoftRing {
                    center: [0.0, 0.0, -0.275],
                    rx: 0.054,
                    ry: 0.054,
                    rot_deg: [0.0; 3],
                    front_ridge: 0.0,
                    back_ridge: 0.0,
                    side_ridge: 0.0,
                    pleat_count: 0,
                    pleat_amp: 0.0,
                    tatter_count: 0,
                    tatter_amp: 0.0,
                    flatten_back: 0.0,
                },
                LoftRing {
                    center: [0.0, 0.0, -0.105],
                    rx: 0.058,
                    ry: 0.058,
                    rot_deg: [0.0; 3],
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
            build_faceted_loft(
                &mut local, &core, 4, 360.0, 45.0, 0.0, true, true, 0.0, 0.0, true,
            )?;
        }
        WeaponPreset::KiteShieldBody => {
            // Authentic curved beveled medieval heater/kite shield (matches reference Warrior!)
            build_armor_plate(
                &mut local,
                &[
                    [0.0, -0.38],
                    [0.16, -0.16],
                    [0.24, 0.14],
                    [0.22, 0.30],
                    [0.0, 0.34],
                    [-0.22, 0.30],
                    [-0.24, 0.14],
                    [-0.16, -0.16],
                ],
                [0.0, 0.0, 0.0],
                [0.0; 3],
                0.036,
                0.14,
                0.016,
                0.022,
                0.55,
                true,
            )?;
        }
        WeaponPreset::KiteShieldRimAndBoss => {
            // Raised beveled steel shield boss + vertical/horizontal cross-straps!
            build_armor_plate(
                &mut local,
                &[
                    [0.0, -0.095],
                    [0.082, -0.045],
                    [0.082, 0.045],
                    [0.0, 0.095],
                    [-0.082, 0.045],
                    [-0.082, -0.045],
                ],
                [0.0, -0.036, 0.04],
                [0.0; 3],
                0.032,
                0.34,
                0.028,
                0.018,
                0.0,
                true,
            )?;
            // Outer steel border plate slightly larger & behind so crisp silver rim frames the shield!
            build_armor_plate(
                &mut local,
                &[
                    [0.0, -0.415],
                    [0.185, -0.175],
                    [0.270, 0.155],
                    [0.248, 0.328],
                    [0.0, 0.370],
                    [-0.248, 0.328],
                    [-0.270, 0.155],
                    [-0.185, -0.175],
                ],
                [0.0, 0.010, 0.0],
                [0.0; 3],
                0.034,
                0.10,
                0.010,
                0.010,
                0.55,
                true,
            )?;
        }
    }
    local.transform(origin, rot_deg, scale);
    let base_v = pb.positions.len();
    pb.positions.extend(local.positions);
    for (tri, uvs, sh) in local.tris {
        pb.tris
            .push(([tri[0] + base_v, tri[1] + base_v, tri[2] + base_v], uvs, sh));
    }
    Ok(())
}
