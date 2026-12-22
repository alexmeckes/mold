//! Game-specific multi-zone character PBR paint presets (`FrontierRanger`, `ArmoredKnight`,
//! `StylizedHero`, `TimberWolf`, `Custom`).

use serde::{Deserialize, Serialize};

/// Built-in multi-zone character painting presets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum CharacterPaintPreset {
    #[default]
    FrontierRanger,
    ArmoredKnight,
    StylizedHero,
    TimberWolf,
    Custom,
}

/// Procedural 3D-space material shader assigned to a character zone.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CharacterZoneMaterial {
    /// Organic skin with subtle subsurface cheek/knuckle tonal warmth and fine pore bump.
    Skin {
        tone: [f32; 3],
        warmth: f32,
        roughness: f32,
    },
    /// Crisscross linen/canvas thread weave across albedo, AO, roughness, and normal.
    WovenCloth {
        color: [f32; 3],
        weave_scale: f32,
        roughness: f32,
    },
    /// Pebbled grain leather with burnished edge wear and horizontal seam stitches.
    StitchedLeather {
        color: [f32; 3],
        stitch_color: [f32; 3],
        roughness: f32,
    },
    /// Anisotropic brushed steel/brass with curvature-driven edge wear and crevice patina.
    ForgedMetal {
        color: [f32; 3],
        metallic: f32,
        roughness: f32,
        wear: f32,
    },
    /// Directional 3D dorsal-saddle / ventral-belly fur coat with anisotropic strand relief.
    FurCoat {
        primary_color: [f32; 3],
        belly_color: [f32; 3],
        accent_color: [f32; 3],
        strand_scale: f32,
    },
    /// General-purpose configurable procedural PBR material.
    CustomPbr {
        albedo: [f32; 3],
        metallic: f32,
        roughness: f32,
        noise_strength: f32,
    },
}

/// Procedural facial feature overlay painted on the `+Y` front face of the head.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields, default)]
pub struct FacialPaintSpec {
    pub enabled: bool,
    pub iris_color: [f32; 3],
    pub brow_color: [f32; 3],
    pub lip_color: [f32; 3],
    /// Normalized height fraction `[0.0, 1.0]` for the eye line (default `0.922`).
    pub eye_z_frac: f32,
    /// Half horizontal spacing between eye centers as a fraction of character height (default `0.028`).
    pub eye_half_spacing_frac: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub war_paint_color: Option<[f32; 3]>,
}

impl Default for FacialPaintSpec {
    fn default() -> Self {
        Self {
            enabled: true,
            iris_color: [0.22, 0.44, 0.30],
            brow_color: [0.18, 0.12, 0.08],
            lip_color: [0.64, 0.36, 0.33],
            eye_z_frac: 0.922,
            eye_half_spacing_frac: 0.028,
            war_paint_color: None,
        }
    }
}

/// Procedural leather waist belt and metallic front buckle overlay.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schemars", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields, default)]
pub struct BeltPaintSpec {
    pub enabled: bool,
    /// Normalized height fraction `[0.0, 1.0]` of the belt centerline (default `0.53`).
    pub z_frac: f32,
    /// Half vertical belt thickness as a fraction of character height (default `0.025`).
    pub half_width_frac: f32,
    pub leather_color: [f32; 3],
    pub buckle_color: [f32; 3],
}

impl Default for BeltPaintSpec {
    fn default() -> Self {
        Self {
            enabled: true,
            z_frac: 0.53,
            half_width_frac: 0.025,
            leather_color: [0.24, 0.14, 0.08],
            buckle_color: [0.82, 0.65, 0.24],
        }
    }
}

/// Declarative target mask for a built-in character paint preset layer.
#[derive(Clone, Debug, PartialEq)]
pub enum PresetZoneTarget {
    /// Entire character surface.
    All,
    /// Normalized `[0.0, 1.0]` vertical height band along the mesh Z bounds.
    HeightBand { z_min: f64, z_max: f64, blend: f64 },
    /// Union of one or more semantic anatomical role names (lowercase, without leading `$`).
    Roles(&'static [&'static str]),
    /// Semantic role union intersected with a smooth vertical height band.
    RolesAndHeight {
        roles: &'static [&'static str],
        z_min: f64,
        z_max: f64,
        blend: f64,
    },
}

/// One declarative material layer belonging to a [`CharacterPaintPreset`].
#[derive(Clone, Debug, PartialEq)]
pub struct PresetZoneLayer {
    pub target: PresetZoneTarget,
    pub material: CharacterZoneMaterial,
}

/// Default facial overlay configuration for a [`CharacterPaintPreset`].
#[derive(Clone, Debug, PartialEq)]
pub struct PresetFacialDefaults {
    pub is_wolf: bool,
    pub spec: FacialPaintSpec,
}

const ROLE_TORSO_CHEST: &[&str] = &["torso", "chest"];
const ROLE_ARMS: &[&str] = &["arm_l", "arm_r", "arms"];
const ROLE_PELVIS_LEGS: &[&str] = &["pelvis", "leg_l", "leg_r", "legs"];
const ROLE_LEGS: &[&str] = &["leg_l", "leg_r", "legs"];
const ROLE_FEET: &[&str] = &["foot_l", "foot_r", "feet"];
const ROLE_HANDS: &[&str] = &["hand_l", "hand_r", "hands"];
const ROLE_HEAD_NECK: &[&str] = &["head", "face", "neck"];
const ROLE_HEAD_NECK_HANDS: &[&str] = &["head", "face", "neck", "hand_l", "hand_r", "hands"];

/// Returns the ordered material zone layers defining `preset`.
///
/// When `has_biped_roles` is `true`, biped outfit presets target semantic anatomical roles
/// (`torso`, `arm_l`/`arm_r`, `leg_l`/`leg_r`, `foot_l`/`foot_r`, `head`/`neck`/`hand_l`/`hand_r`).
/// Otherwise they fall back to normalized height bands.
pub fn preset_zone_layers(
    preset: CharacterPaintPreset,
    has_biped_roles: bool,
) -> Vec<PresetZoneLayer> {
    let mut layers = Vec::new();

    match preset {
        CharacterPaintPreset::FrontierRanger => {
            let trousers = CharacterZoneMaterial::WovenCloth {
                color: [0.25, 0.22, 0.19],
                weave_scale: 46.0,
                roughness: 0.84,
            };
            let tunic = CharacterZoneMaterial::WovenCloth {
                color: [0.19, 0.31, 0.17],
                weave_scale: 42.0,
                roughness: 0.80,
            };
            let boots = CharacterZoneMaterial::StitchedLeather {
                color: [0.24, 0.15, 0.09],
                stitch_color: [0.48, 0.36, 0.23],
                roughness: 0.62,
            };
            let bracers = CharacterZoneMaterial::StitchedLeather {
                color: [0.27, 0.17, 0.10],
                stitch_color: [0.52, 0.39, 0.24],
                roughness: 0.58,
            };
            let skin = CharacterZoneMaterial::Skin {
                tone: [0.78, 0.58, 0.46],
                warmth: 0.36,
                roughness: 0.50,
            };

            if has_biped_roles {
                layers.push(PresetZoneLayer {
                    target: PresetZoneTarget::All,
                    material: trousers.clone(),
                });
                layers.push(PresetZoneLayer {
                    target: PresetZoneTarget::Roles(ROLE_TORSO_CHEST),
                    material: tunic.clone(),
                });
                layers.push(PresetZoneLayer {
                    target: PresetZoneTarget::Roles(ROLE_ARMS),
                    material: tunic,
                });
                layers.push(PresetZoneLayer {
                    target: PresetZoneTarget::RolesAndHeight {
                        roles: ROLE_ARMS,
                        z_min: 0.0,
                        z_max: 0.68,
                        blend: 0.025,
                    },
                    material: bracers,
                });
                layers.push(PresetZoneLayer {
                    target: PresetZoneTarget::Roles(ROLE_PELVIS_LEGS),
                    material: trousers,
                });
                layers.push(PresetZoneLayer {
                    target: PresetZoneTarget::RolesAndHeight {
                        roles: ROLE_LEGS,
                        z_min: 0.0,
                        z_max: 0.21,
                        blend: 0.022,
                    },
                    material: boots.clone(),
                });
                layers.push(PresetZoneLayer {
                    target: PresetZoneTarget::Roles(ROLE_FEET),
                    material: boots,
                });
                layers.push(PresetZoneLayer {
                    target: PresetZoneTarget::Roles(ROLE_HEAD_NECK_HANDS),
                    material: skin,
                });
            } else {
                layers.push(PresetZoneLayer {
                    target: PresetZoneTarget::All,
                    material: trousers,
                });
                layers.push(PresetZoneLayer {
                    target: PresetZoneTarget::HeightBand {
                        z_min: 0.0,
                        z_max: 0.22,
                        blend: 0.025,
                    },
                    material: boots,
                });
                layers.push(PresetZoneLayer {
                    target: PresetZoneTarget::HeightBand {
                        z_min: 0.53,
                        z_max: 0.85,
                        blend: 0.025,
                    },
                    material: tunic,
                });
                layers.push(PresetZoneLayer {
                    target: PresetZoneTarget::HeightBand {
                        z_min: 0.85,
                        z_max: 1.0,
                        blend: 0.02,
                    },
                    material: skin,
                });
            }
        }
        CharacterPaintPreset::ArmoredKnight => {
            let gambeson = CharacterZoneMaterial::WovenCloth {
                color: [0.18, 0.20, 0.27],
                weave_scale: 48.0,
                roughness: 0.82,
            };
            let steel = CharacterZoneMaterial::ForgedMetal {
                color: [0.64, 0.67, 0.71],
                metallic: 0.88,
                roughness: 0.28,
                wear: 0.42,
            };
            let gauntlets = CharacterZoneMaterial::ForgedMetal {
                color: [0.56, 0.59, 0.64],
                metallic: 0.90,
                roughness: 0.30,
                wear: 0.48,
            };
            let leather = CharacterZoneMaterial::StitchedLeather {
                color: [0.21, 0.13, 0.09],
                stitch_color: [0.46, 0.35, 0.22],
                roughness: 0.58,
            };
            let skin = CharacterZoneMaterial::Skin {
                tone: [0.76, 0.57, 0.46],
                warmth: 0.30,
                roughness: 0.52,
            };

            if has_biped_roles {
                layers.push(PresetZoneLayer {
                    target: PresetZoneTarget::All,
                    material: gambeson.clone(),
                });
                layers.push(PresetZoneLayer {
                    target: PresetZoneTarget::Roles(ROLE_TORSO_CHEST),
                    material: steel.clone(),
                });
                layers.push(PresetZoneLayer {
                    target: PresetZoneTarget::Roles(ROLE_ARMS),
                    material: steel.clone(),
                });
                layers.push(PresetZoneLayer {
                    target: PresetZoneTarget::Roles(ROLE_PELVIS_LEGS),
                    material: gambeson,
                });
                layers.push(PresetZoneLayer {
                    target: PresetZoneTarget::RolesAndHeight {
                        roles: ROLE_LEGS,
                        z_min: 0.0,
                        z_max: 0.26,
                        blend: 0.02,
                    },
                    material: steel.clone(),
                });
                layers.push(PresetZoneLayer {
                    target: PresetZoneTarget::Roles(ROLE_FEET),
                    material: steel,
                });
                layers.push(PresetZoneLayer {
                    target: PresetZoneTarget::Roles(ROLE_HANDS),
                    material: gauntlets,
                });
                layers.push(PresetZoneLayer {
                    target: PresetZoneTarget::Roles(ROLE_HEAD_NECK),
                    material: skin,
                });
            } else {
                layers.push(PresetZoneLayer {
                    target: PresetZoneTarget::All,
                    material: gambeson,
                });
                layers.push(PresetZoneLayer {
                    target: PresetZoneTarget::HeightBand {
                        z_min: 0.0,
                        z_max: 0.26,
                        blend: 0.02,
                    },
                    material: steel.clone(),
                });
                layers.push(PresetZoneLayer {
                    target: PresetZoneTarget::HeightBand {
                        z_min: 0.48,
                        z_max: 0.56,
                        blend: 0.02,
                    },
                    material: leather,
                });
                layers.push(PresetZoneLayer {
                    target: PresetZoneTarget::HeightBand {
                        z_min: 0.54,
                        z_max: 0.85,
                        blend: 0.022,
                    },
                    material: steel,
                });
                layers.push(PresetZoneLayer {
                    target: PresetZoneTarget::HeightBand {
                        z_min: 0.85,
                        z_max: 1.0,
                        blend: 0.02,
                    },
                    material: skin,
                });
            }
        }
        CharacterPaintPreset::StylizedHero => {
            let trousers = CharacterZoneMaterial::WovenCloth {
                color: [0.46, 0.39, 0.31],
                weave_scale: 36.0,
                roughness: 0.78,
            };
            let tunic = CharacterZoneMaterial::WovenCloth {
                color: [0.16, 0.40, 0.66],
                weave_scale: 34.0,
                roughness: 0.72,
            };
            let boots = CharacterZoneMaterial::StitchedLeather {
                color: [0.34, 0.18, 0.10],
                stitch_color: [0.68, 0.52, 0.32],
                roughness: 0.56,
            };
            let skin = CharacterZoneMaterial::Skin {
                tone: [0.84, 0.65, 0.53],
                warmth: 0.42,
                roughness: 0.46,
            };

            if has_biped_roles {
                layers.push(PresetZoneLayer {
                    target: PresetZoneTarget::All,
                    material: trousers.clone(),
                });
                layers.push(PresetZoneLayer {
                    target: PresetZoneTarget::Roles(ROLE_TORSO_CHEST),
                    material: tunic.clone(),
                });
                layers.push(PresetZoneLayer {
                    target: PresetZoneTarget::Roles(ROLE_ARMS),
                    material: tunic,
                });
                layers.push(PresetZoneLayer {
                    target: PresetZoneTarget::RolesAndHeight {
                        roles: ROLE_ARMS,
                        z_min: 0.0,
                        z_max: 0.68,
                        blend: 0.025,
                    },
                    material: boots.clone(),
                });
                layers.push(PresetZoneLayer {
                    target: PresetZoneTarget::Roles(ROLE_PELVIS_LEGS),
                    material: trousers,
                });
                layers.push(PresetZoneLayer {
                    target: PresetZoneTarget::RolesAndHeight {
                        roles: ROLE_LEGS,
                        z_min: 0.0,
                        z_max: 0.22,
                        blend: 0.022,
                    },
                    material: boots.clone(),
                });
                layers.push(PresetZoneLayer {
                    target: PresetZoneTarget::Roles(ROLE_FEET),
                    material: boots,
                });
                layers.push(PresetZoneLayer {
                    target: PresetZoneTarget::Roles(ROLE_HEAD_NECK_HANDS),
                    material: skin,
                });
            } else {
                layers.push(PresetZoneLayer {
                    target: PresetZoneTarget::All,
                    material: trousers,
                });
                layers.push(PresetZoneLayer {
                    target: PresetZoneTarget::HeightBand {
                        z_min: 0.0,
                        z_max: 0.22,
                        blend: 0.025,
                    },
                    material: boots,
                });
                layers.push(PresetZoneLayer {
                    target: PresetZoneTarget::HeightBand {
                        z_min: 0.53,
                        z_max: 0.84,
                        blend: 0.025,
                    },
                    material: tunic,
                });
                layers.push(PresetZoneLayer {
                    target: PresetZoneTarget::HeightBand {
                        z_min: 0.84,
                        z_max: 1.0,
                        blend: 0.02,
                    },
                    material: skin,
                });
            }
        }
        CharacterPaintPreset::TimberWolf => {
            layers.push(PresetZoneLayer {
                target: PresetZoneTarget::All,
                material: CharacterZoneMaterial::FurCoat {
                    primary_color: [0.43, 0.42, 0.39],
                    belly_color: [0.79, 0.75, 0.67],
                    accent_color: [0.14, 0.14, 0.16],
                    strand_scale: 22.0,
                },
            });
        }
        CharacterPaintPreset::Custom => {
            layers.push(PresetZoneLayer {
                target: PresetZoneTarget::All,
                material: CharacterZoneMaterial::CustomPbr {
                    albedo: [0.62, 0.60, 0.58],
                    metallic: 0.0,
                    roughness: 0.65,
                    noise_strength: 0.20,
                },
            });
        }
    }

    layers
}

/// Returns the default facial feature overlay settings for `preset`.
pub fn preset_facial_defaults(preset: CharacterPaintPreset) -> PresetFacialDefaults {
    match preset {
        CharacterPaintPreset::FrontierRanger => PresetFacialDefaults {
            is_wolf: false,
            spec: FacialPaintSpec {
                enabled: true,
                iris_color: [0.22, 0.44, 0.30],
                brow_color: [0.18, 0.12, 0.08],
                lip_color: [0.64, 0.36, 0.33],
                ..FacialPaintSpec::default()
            },
        },
        CharacterPaintPreset::ArmoredKnight => PresetFacialDefaults {
            is_wolf: false,
            spec: FacialPaintSpec {
                enabled: true,
                iris_color: [0.24, 0.42, 0.62],
                brow_color: [0.16, 0.12, 0.09],
                lip_color: [0.60, 0.35, 0.33],
                ..FacialPaintSpec::default()
            },
        },
        CharacterPaintPreset::StylizedHero => PresetFacialDefaults {
            is_wolf: false,
            spec: FacialPaintSpec {
                enabled: true,
                iris_color: [0.18, 0.56, 0.52],
                brow_color: [0.16, 0.11, 0.07],
                lip_color: [0.68, 0.38, 0.36],
                ..FacialPaintSpec::default()
            },
        },
        CharacterPaintPreset::TimberWolf => PresetFacialDefaults {
            is_wolf: true,
            spec: FacialPaintSpec {
                enabled: true,
                iris_color: [0.88, 0.58, 0.14],
                brow_color: [0.14, 0.14, 0.16],
                lip_color: [0.08, 0.07, 0.07],
                eye_z_frac: 0.855,
                eye_half_spacing_frac: 0.062,
                war_paint_color: None,
            },
        },
        CharacterPaintPreset::Custom => PresetFacialDefaults {
            is_wolf: false,
            spec: FacialPaintSpec {
                enabled: false,
                ..FacialPaintSpec::default()
            },
        },
    }
}

/// Returns the default waist belt overlay settings for `preset`.
pub fn preset_belt_defaults(preset: CharacterPaintPreset) -> BeltPaintSpec {
    match preset {
        CharacterPaintPreset::FrontierRanger => BeltPaintSpec::default(),
        CharacterPaintPreset::ArmoredKnight => BeltPaintSpec {
            enabled: true,
            z_frac: 0.53,
            half_width_frac: 0.026,
            leather_color: [0.20, 0.12, 0.08],
            buckle_color: [0.85, 0.69, 0.28],
        },
        CharacterPaintPreset::StylizedHero => BeltPaintSpec {
            enabled: true,
            z_frac: 0.53,
            half_width_frac: 0.026,
            leather_color: [0.30, 0.16, 0.09],
            buckle_color: [0.88, 0.72, 0.26],
        },
        CharacterPaintPreset::TimberWolf | CharacterPaintPreset::Custom => BeltPaintSpec {
            enabled: false,
            ..BeltPaintSpec::default()
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_paint_presets_have_valid_layers_and_defaults() {
        for preset in [
            CharacterPaintPreset::FrontierRanger,
            CharacterPaintPreset::ArmoredKnight,
            CharacterPaintPreset::StylizedHero,
            CharacterPaintPreset::TimberWolf,
            CharacterPaintPreset::Custom,
        ] {
            let role_layers = preset_zone_layers(preset, true);
            let band_layers = preset_zone_layers(preset, false);
            assert!(!role_layers.is_empty());
            assert!(!band_layers.is_empty());
            assert_eq!(role_layers[0].target, PresetZoneTarget::All);
            assert_eq!(band_layers[0].target, PresetZoneTarget::All);

            let face = preset_facial_defaults(preset);
            assert_eq!(face.is_wolf, preset == CharacterPaintPreset::TimberWolf);

            let belt = preset_belt_defaults(preset);
            if matches!(
                preset,
                CharacterPaintPreset::TimberWolf | CharacterPaintPreset::Custom
            ) {
                assert!(!belt.enabled);
            } else {
                assert!(belt.enabled);
            }
        }
    }
}
