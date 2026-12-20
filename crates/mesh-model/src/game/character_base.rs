//! Parametric Anatomical Base Meshes & Skeleton Anchors (Mold Phase 28).
//!
//! Uses Mold's SDF Surface-Net engine (`sdf_sculpt`) to generate heroic,
//! anatomically proportioned, watertight character base meshes with sculpted
//! 3D facial features (brow ridge, recessed eye sockets, nose, cheekbones, jaw),
//! grounded combat A-stances, joint sockets, and named anatomical zones.
//!
//! Coordinate convention (Mold Z-up):
//!   +Z = Up (feet flush on z = 0.0)
//!   -Y = Character FRONT (maps to +Z forward in glTF Y-up export!)
//!   -X = Character RIGHT (weapon hand)
//!   +X = Character LEFT (shield / off-hand)

use super::sdf_sculpt::{SdfCombine, SdfNode, SdfSculptOptions, SdfShape, SdfUvMode, build_sdf_sculpt};
use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CharacterArchetype {
    #[default]
    HeroicHumanoid,
    HeroicCaster,
    AnatomicalSkeleton,
    DigitigradeBeast,
    DreadOverlord,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CharacterBaseOptions {
    #[serde(default)]
    pub archetype: CharacterArchetype,
    /// Target height scale multiplier (default 1.0 -> ~1.84m humanoid, ~2.40m overlord).
    #[serde(default = "default_one")]
    pub height_scale: f32,
    /// Shoulder/chest breadth multiplier (0.7..=1.5, default 1.0).
    #[serde(default = "default_one")]
    pub bulk: f32,
    /// Stance width multiplier (0.7..=1.5, default 1.0).
    #[serde(default = "default_one")]
    pub stance_width: f32,
    /// SDF extraction resolution (default 54 for crisp sculpted heads/anatomy).
    #[serde(default = "default_base_res")]
    pub resolution: u32,
    #[serde(default)]
    pub material: u32,
    #[serde(default = "default_true")]
    pub bake_curvature_vcolor: bool,
}

fn default_one() -> f32 {
    1.0
}
fn default_base_res() -> u32 {
    54
}
fn default_true() -> bool {
    true
}

impl Default for CharacterBaseOptions {
    fn default() -> Self {
        Self {
            archetype: CharacterArchetype::HeroicHumanoid,
            height_scale: 1.0,
            bulk: 1.0,
            stance_width: 1.0,
            resolution: default_base_res(),
            material: 0,
            bake_curvature_vcolor: true,
        }
    }
}

/// Named anatomical joint & equipment socket positions in Mold Z-up space.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct CharacterSockets {
    pub hips: [f32; 3],
    pub spine: [f32; 3],
    pub chest: [f32; 3],
    pub neck: [f32; 3],
    pub head: [f32; 3],
    pub shoulder_l: [f32; 3],
    pub shoulder_r: [f32; 3],
    pub elbow_l: [f32; 3],
    pub elbow_r: [f32; 3],
    pub hand_l: [f32; 3],
    pub hand_r: [f32; 3],
    pub knee_l: [f32; 3],
    pub knee_r: [f32; 3],
    pub foot_l: [f32; 3],
    pub foot_r: [f32; 3],
}

#[derive(Clone, Debug)]
pub struct CharacterBaseOutput {
    pub mesh: PolyMesh,
    pub sockets: CharacterSockets,
    pub archetype: CharacterArchetype,
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
}

fn u_cap(a: [f32; 3], b: [f32; 3], r_a: f32, r_b: f32, k: f32, mirror_x: bool) -> SdfNode {
    SdfNode {
        shape: SdfShape::Capsule {
            a,
            b,
            r_a,
            r_b: Some(r_b),
        },
        op: SdfCombine::Union,
        smooth_k: k,
        mirror_x,
    }
}

fn u_ell(
    center: [f32; 3],
    radii: [f32; 3],
    rotation_deg: [f32; 3],
    k: f32,
    mirror_x: bool,
) -> SdfNode {
    SdfNode {
        shape: SdfShape::Ellipsoid {
            center,
            radii,
            rotation_deg,
        },
        op: SdfCombine::Union,
        smooth_k: k,
        mirror_x,
    }
}

fn s_ell(
    center: [f32; 3],
    radii: [f32; 3],
    rotation_deg: [f32; 3],
    k: f32,
    mirror_x: bool,
) -> SdfNode {
    SdfNode {
        shape: SdfShape::Ellipsoid {
            center,
            radii,
            rotation_deg,
        },
        op: SdfCombine::Subtract,
        smooth_k: k,
        mirror_x,
    }
}

fn u_sphere(center: [f32; 3], radius: f32, k: f32, mirror_x: bool) -> SdfNode {
    SdfNode {
        shape: SdfShape::Sphere { center, radius },
        op: SdfCombine::Union,
        smooth_k: k,
        mirror_x,
    }
}

/// Sculpted 3D Heroic Head (cranium, jaw, chin, cheekbones, protruding brow ridge,
/// carved eye sockets with eyeballs, sculpted nose bridge, mouth crease, and ears).
pub fn push_sculpted_hero_head(nodes: &mut Vec<SdfNode>, neck_z: f32, head_scale: f32) {
    let s = head_scale;
    let hz = neck_z + 0.165 * s;
    // Cranium dome
    nodes.push(u_ell([0.0, 0.012 * s, hz + 0.045 * s], [0.108 * s, 0.125 * s, 0.122 * s], [0.0; 3], 0.03 * s, false));
    // Sculpted chiseled jaw & chin tapering forward (-Y)
    nodes.push(u_cap([0.0, -0.012 * s, hz + 0.01 * s], [0.0, -0.042 * s, hz - 0.088 * s], 0.082 * s, 0.048 * s, 0.035 * s, false));
    // Cheekbones (zygomatic arches)
    nodes.push(u_ell([0.068 * s, -0.055 * s, hz - 0.012 * s], [0.046 * s, 0.050 * s, 0.042 * s], [0.0, 0.0, -14.0], 0.025 * s, true));
    // Strong brow ridge overhanging eyes
    nodes.push(u_cap([-0.068 * s, -0.095 * s, hz + 0.036 * s], [0.068 * s, -0.095 * s, hz + 0.036 * s], 0.024 * s, 0.024 * s, 0.020 * s, false));
    // Carved recessed 3D eye sockets!
    nodes.push(s_ell([0.040 * s, -0.106 * s, hz + 0.010 * s], [0.028 * s, 0.030 * s, 0.020 * s], [0.0; 3], 0.012 * s, true));
    // Subtle eyeballs seated inside carved eye sockets
    nodes.push(u_sphere([0.040 * s, -0.086 * s, hz + 0.010 * s], 0.016 * s, 0.004 * s, true));
    // Sculpted nose bridge & tip
    nodes.push(u_cap([0.0, -0.098 * s, hz + 0.024 * s], [0.0, -0.122 * s, hz - 0.024 * s], 0.016 * s, 0.019 * s, 0.012 * s, false));
    // Subtle mouth/lip shadow groove
    nodes.push(s_ell([0.0, -0.096 * s, hz - 0.054 * s], [0.036 * s, 0.014 * s, 0.008 * s], [0.0; 3], 0.006 * s, false));
    // Ears
    nodes.push(u_ell([0.106 * s, 0.005 * s, hz + 0.005 * s], [0.020 * s, 0.026 * s, 0.038 * s], [0.0, 0.0, 12.0], 0.010 * s, true));
}

/// Sculpted 3D Anatomical Skull (deeply carved hollow eye sockets, nasal aperture,
/// zygomatic cheekbones, upper maxilla teeth ridge, and angular mandible jawbone!).
pub fn push_sculpted_skull(nodes: &mut Vec<SdfNode>, base_z: f32, s: f32) {
    let cz = base_z + 0.175 * s;
    // Cranial vault
    nodes.push(u_ell([0.0, 0.018 * s, cz + 0.048 * s], [0.112 * s, 0.132 * s, 0.118 * s], [0.0; 3], 0.025 * s, false));
    // Strong overhanging brow ridge
    nodes.push(u_cap([-0.072 * s, -0.098 * s, cz + 0.032 * s], [0.072 * s, -0.098 * s, cz + 0.032 * s], 0.024 * s, 0.024 * s, 0.018 * s, false));
    // Pronounced zygomatic cheekbones
    nodes.push(u_ell([0.076 * s, -0.068 * s, cz - 0.016 * s], [0.044 * s, 0.048 * s, 0.036 * s], [0.0, 0.0, -18.0], 0.018 * s, true));
    // Upper maxilla / tooth arcade
    nodes.push(u_ell([0.0, -0.076 * s, cz - 0.048 * s], [0.062 * s, 0.052 * s, 0.036 * s], [0.0; 3], 0.014 * s, false));
    // Angular mandible jawbone + chin
    nodes.push(u_cap([0.064 * s, -0.018 * s, cz - 0.045 * s], [0.042 * s, -0.078 * s, cz - 0.092 * s], 0.020 * s, 0.022 * s, 0.012 * s, true));
    nodes.push(u_cap([-0.040 * s, -0.082 * s, cz - 0.092 * s], [0.040 * s, -0.082 * s, cz - 0.092 * s], 0.024 * s, 0.024 * s, 0.014 * s, false));
    // DEEP 3D CARVED HOLLOW EYE SOCKETS!
    nodes.push(s_ell([0.046 * s, -0.108 * s, cz + 0.002 * s], [0.036 * s, 0.055 * s, 0.032 * s], [0.0; 3], 0.008 * s, true));
    // DEEP 3D CARVED INVERTED-HEART NASAL APERTURE!
    nodes.push(s_ell([0.0, -0.118 * s, cz - 0.024 * s], [0.018 * s, 0.042 * s, 0.026 * s], [0.0; 3], 0.006 * s, false));
    // Hollow cheek-temple indentations beneath zygomatic arch
    nodes.push(s_ell([0.092 * s, -0.042 * s, cz - 0.058 * s], [0.032 * s, 0.044 * s, 0.028 * s], [0.0; 3], 0.008 * s, true));
    // Mouth grin cavity between maxilla and mandible
    nodes.push(s_ell([0.0, -0.105 * s, cz - 0.072 * s], [0.048 * s, 0.028 * s, 0.011 * s], [0.0; 3], 0.004 * s, false));
}

fn build_humanoid_nodes(bulk: f32, stance: f32, caster: bool) -> (Vec<SdfNode>, CharacterSockets) {
    let b = bulk.clamp(0.75, 1.45);
    let st = stance.clamp(0.75, 1.45);
    // Wide heroic A-stance matching stylized RPG reference silhouettes!
    let foot_x = (if caster { 0.205 } else { 0.255 }) * st;
    let knee_x = (if caster { 0.175 } else { 0.215 }) * st;
    let sh_x = (if caster { 0.245 } else { 0.285 }) * b;
    let elb_x = sh_x + (if caster { 0.115 } else { 0.135 });
    let hand_x = sh_x + (if caster { 0.155 } else { 0.175 });
    let waist_r = (if caster { 0.132 } else { 0.148 }) * b;
    let chest_r = (if caster { 0.198 } else { 0.242 }) * b;

    let mut nodes: Vec<SdfNode> = Vec::with_capacity(52);

    // 1. Wide heroic combat A-stance legs (angled thighs, defined knees, athletic calves, planted outward-turned boots)
    nodes.push(u_ell([0.0, 0.01, 0.87], [0.165 * b, 0.122 * b, 0.122], [0.0; 3], 0.036, false));
    // Thighs flaring outward from pelvis to wide knees
    nodes.push(u_cap([0.115 * b, 0.00, 0.86], [knee_x, -0.025, 0.49], 0.094 * b, 0.072 * b, 0.032, true));
    // Kneecaps
    nodes.push(u_sphere([knee_x, -0.044, 0.495], 0.055 * b, 0.018, true));
    // Shins angling down & slightly outward to firmly planted feet
    nodes.push(u_cap([knee_x, -0.020, 0.48], [foot_x, 0.012, 0.11], 0.070 * b, 0.050 * b, 0.025, true));
    // Athletic calf muscle fullness
    nodes.push(u_ell([0.5 * (knee_x + foot_x), 0.035, 0.34], [0.058 * b, 0.062 * b, 0.105], [8.0, 0.0, 0.0], 0.022, true));
    // Planted feet angled slightly outward
    nodes.push(u_cap([foot_x, 0.028, 0.055], [foot_x + 0.035, -0.140, 0.045], 0.054 * b, 0.048 * b, 0.020, true));

    // 2. Dramatic heroic V-taper torso (narrow waist -> broad sculpted ribcage -> pectorals -> trapezius)
    nodes.push(u_cap([0.0, 0.005, 0.88], [0.0, -0.008, 1.35], waist_r, chest_r * 0.88, 0.040, false));
    nodes.push(u_ell([0.0, -0.015, 1.30], [chest_r, 0.146 * b, 0.168], [0.0; 3], 0.040, false));
    nodes.push(u_ell([0.098 * b, -0.102 * b, 1.31], [0.098 * b, 0.062 * b, 0.084], [0.0, 0.0, -10.0], 0.028, true));
    nodes.push(u_cap([sh_x * 0.85, 0.010, 1.37], [0.0, 0.015, 1.49], 0.082 * b, 0.072 * b, 0.034, true));
    // Distinct neck column
    nodes.push(u_cap([0.0, 0.005, 1.43], [0.0, 0.0, 1.56], 0.068 * b, 0.060 * b, 0.024, false));

    // 3. Confident heroic A-stance arms (angled out clearly from torso, elbows bent forward, sculpted hands!)
    nodes.push(u_ell([sh_x, 0.0, 1.37], [0.094 * b, 0.088 * b, 0.098 * b], [0.0; 3], 0.028, true));
    nodes.push(u_cap([sh_x, 0.0, 1.36], [elb_x, 0.025, 1.11], 0.065 * b, 0.056 * b, 0.024, true));
    nodes.push(u_cap([elb_x, 0.025, 1.11], [hand_x, -0.090, 0.89], 0.056 * b, 0.043 * b, 0.020, true));
    // Sculpted heroic hands with distinct thumb & finger volume
    nodes.push(u_ell([hand_x, -0.118, 0.85], [0.044 * b, 0.050 * b, 0.060 * b], [12.0, 0.0, 0.0], 0.014, true));
    nodes.push(u_cap([hand_x - 0.032 * b, -0.110, 0.86], [hand_x - 0.048 * b, -0.152, 0.822], 0.018 * b, 0.014 * b, 0.010, true));

    // 4. Heroic stylized 1:6.5 ratio sculpted 3D head!
    push_sculpted_hero_head(&mut nodes, 1.54, 1.12);

    // 5. Flatten boot/foot soles cleanly at z = 0.0
    nodes.push(SdfNode {
        shape: SdfShape::HalfSpace {
            origin: [0.0, 0.0, 0.0],
            normal: [0.0, 0.0, -1.0],
        },
        op: SdfCombine::Intersect,
        smooth_k: 0.008,
        mirror_x: false,
    });

    let sockets = CharacterSockets {
        hips: [0.0, 0.0, 0.88],
        spine: [0.0, 0.0, 1.09],
        chest: [0.0, -0.01, 1.30],
        neck: [0.0, 0.0, 1.49],
        head: [0.0, 0.0, 1.72],
        shoulder_l: [sh_x, 0.0, 1.37],
        shoulder_r: [-sh_x, 0.0, 1.37],
        elbow_l: [elb_x, 0.025, 1.11],
        elbow_r: [-elb_x, 0.025, 1.11],
        hand_l: [hand_x, -0.118, 0.85],
        hand_r: [-hand_x, -0.118, 0.85],
        knee_l: [knee_x, -0.025, 0.49],
        knee_r: [-knee_x, -0.025, 0.49],
        foot_l: [foot_x, -0.04, 0.04],
        foot_r: [-foot_x, -0.04, 0.04],
    };
    (nodes, sockets)
}

fn build_skeleton_nodes(stance: f32) -> (Vec<SdfNode>, CharacterSockets) {
    let st = stance.clamp(0.8, 1.40);
    let foot_x = 0.255 * st;
    let knee_x = 0.205 * st;
    let mut nodes: Vec<SdfNode> = Vec::with_capacity(72);

    // Wide combat A-stance skeletal feet with flared toe phalanges
    nodes.push(u_cap([foot_x, 0.025, 0.032], [foot_x + 0.035, -0.135, 0.024], 0.034, 0.028, 0.012, true));
    // Tibia & chunky knee/ankle condyles
    nodes.push(u_cap([foot_x, 0.008, 0.04], [knee_x, -0.018, 0.49], 0.027, 0.029, 0.010, true));
    nodes.push(u_ell([knee_x, -0.018, 0.50], [0.042, 0.042, 0.035], [0.0; 3], 0.012, true));
    // Angled femurs from wide knees to hip sockets
    nodes.push(u_cap([knee_x, -0.015, 0.51], [0.135, 0.0, 0.86], 0.030, 0.032, 0.012, true));

    // Sculpted Iliac Pelvis (broad winged hip crests + sacrum + hollow pelvic bowl!)
    nodes.push(u_ell([0.0, 0.01, 0.87], [0.175, 0.098, 0.090], [0.0; 3], 0.024, false));
    nodes.push(u_ell([0.125, -0.01, 0.93], [0.072, 0.078, 0.072], [0.0, 18.0, 0.0], 0.022, true));
    nodes.push(s_ell([0.0, -0.02, 0.83], [0.082, 0.088, 0.056], [0.0; 3], 0.010, false));

    // Articulated vertebral column (pelvis up to cranium)
    nodes.push(u_cap([0.0, 0.055, 0.90], [0.0, 0.022, 1.62], 0.036, 0.032, 0.014, false));
    for i in 0..8 {
        let z = 0.96 + i as f32 * 0.074;
        let y = 0.058 + (i as f32 * 0.35).sin() * 0.012;
        nodes.push(u_ell([0.0, y, z], [0.046, 0.048, 0.030], [0.0; 3], 0.012, false));
    }

    // Broad sculpted sternum & wide curved clavicles
    nodes.push(u_cap([0.0, -0.118, 1.15], [0.0, -0.105, 1.46], 0.030, 0.042, 0.014, false));
    nodes.push(SdfNode {
        shape: SdfShape::CurveTube {
            points: vec![
                [0.01, -0.102, 1.455, 0.026],
                [0.14, -0.062, 1.470, 0.026],
                [0.275, 0.005, 1.425, 0.032],
            ],
            closed: false,
            smooth_k: 0.010,
        },
        op: SdfCombine::Union,
        smooth_k: 0.014,
        mirror_x: true,
    });

    // 5 BOLD WIDELY-SPACED CURVED 3D COSTAL RIBS (clean open air gaps between every rib!)
    let rib_specs = [
        (1.410, 0.188, 0.118, true),
        (1.335, 0.215, 0.132, true),
        (1.260, 0.220, 0.136, true),
        (1.185, 0.200, 0.124, true),
        (1.110, 0.168, 0.102, false),
    ];
    for &(rz, rx, ry, attached) in &rib_specs {
        let mut pts = vec![
            [0.025, 0.068, rz + 0.018, 0.023],
            [rx * 0.78, 0.045, rz + 0.012, 0.023],
            [rx, -ry * 0.22, rz, 0.023],
            [rx * 0.68, -ry, rz - 0.012, 0.022],
        ];
        if attached {
            pts.push([0.022, -ry * 0.90, rz - 0.016, 0.022]);
        }
        nodes.push(SdfNode {
            shape: SdfShape::CurveTube {
                points: pts,
                closed: false,
                smooth_k: 0.008,
            },
            op: SdfCombine::Union,
            smooth_k: 0.010,
            mirror_x: true,
        });
    }

    // Wide heroic bony arms with bold knobby shoulder/elbow/wrist condyles & clawed hands
    nodes.push(u_sphere([0.280, 0.005, 1.41], 0.048, 0.014, true));
    nodes.push(u_cap([0.280, 0.005, 1.40], [0.380, 0.025, 1.11], 0.032, 0.030, 0.012, true));
    nodes.push(u_sphere([0.380, 0.025, 1.11], 0.042, 0.012, true));
    nodes.push(u_cap([0.380, 0.025, 1.10], [0.425, -0.095, 0.85], 0.030, 0.028, 0.010, true));
    nodes.push(u_ell([0.430, -0.118, 0.82], [0.042, 0.046, 0.054], [0.0; 3], 0.012, true));

    // OVERSIZED HEROIC GRINNING 3D ANATOMICAL SKULL (matches reference Skeleton ratio!)
    push_sculpted_skull(&mut nodes, 1.54, 1.18);

    // Flat soles
    nodes.push(SdfNode {
        shape: SdfShape::HalfSpace {
            origin: [0.0, 0.0, 0.0],
            normal: [0.0, 0.0, -1.0],
        },
        op: SdfCombine::Intersect,
        smooth_k: 0.005,
        mirror_x: false,
    });

    let sockets = CharacterSockets {
        hips: [0.0, 0.0, 0.88],
        spine: [0.0, 0.04, 1.10],
        chest: [0.0, 0.02, 1.30],
        neck: [0.0, 0.02, 1.50],
        head: [0.0, 0.0, 1.74],
        shoulder_l: [0.280, 0.0, 1.41],
        shoulder_r: [-0.280, 0.0, 1.41],
        elbow_l: [0.380, 0.025, 1.11],
        elbow_r: [-0.380, 0.025, 1.11],
        hand_l: [0.430, -0.118, 0.82],
        hand_r: [-0.430, -0.118, 0.82],
        knee_l: [knee_x, -0.018, 0.50],
        knee_r: [-knee_x, -0.018, 0.50],
        foot_l: [foot_x, -0.04, 0.03],
        foot_r: [-foot_x, -0.04, 0.03],
    };
    (nodes, sockets)
}

fn build_beast_nodes(bulk: f32, stance: f32) -> (Vec<SdfNode>, CharacterSockets) {
    let b = bulk.clamp(0.8, 1.4);
    let sx = 0.235 * stance.clamp(0.8, 1.40);
    let mut nodes: Vec<SdfNode> = Vec::with_capacity(56);

    // Wide ferocious digitigrade hind legs (clawed paws -> forward tibia -> high rear hock -> muscular thigh!)
    nodes.push(u_cap([sx, 0.02, 0.042], [sx + 0.03, -0.145, 0.034], 0.056 * b, 0.050 * b, 0.016, true));
    nodes.push(u_cap([sx, 0.00, 0.06], [sx * 0.96, 0.135, 0.36], 0.046 * b, 0.056 * b, 0.020, true));
    nodes.push(u_cap([sx * 0.96, 0.135, 0.36], [sx * 0.86, -0.055, 0.64], 0.066 * b, 0.098 * b, 0.028, true));
    nodes.push(u_cap([sx * 0.86, -0.055, 0.64], [0.125, 0.02, 0.83], 0.096 * b, 0.092 * b, 0.032, true));

    // Lean muscular hunched predator torso (sharp waist pinch -> broad hunched chest/shoulders -> distinct neck break!)
    nodes.push(u_ell([0.0, 0.02, 0.83], [0.155 * b, 0.122 * b, 0.115], [0.0; 3], 0.034, false));
    nodes.push(u_cap([0.0, 0.01, 0.84], [0.0, -0.09, 1.32], 0.138 * b, 0.215 * b, 0.040, false));
    nodes.push(u_ell([0.0, -0.08, 1.30], [0.245 * b, 0.170 * b, 0.160], [16.0, 0.0, 0.0], 0.038, false));
    // Sculpted predator pecs & shoulder deltoids
    nodes.push(u_ell([0.105 * b, -0.185 * b, 1.28], [0.095 * b, 0.068 * b, 0.080], [0.0, 0.0, -14.0], 0.026, true));
    // Distinct muscular arched neck separating torso from hyena head!
    nodes.push(u_cap([0.0, -0.08, 1.36], [0.0, -0.18, 1.54], 0.095 * b, 0.078 * b, 0.026, false));

    // Wide ape-like muscular predator arms & heavy clawed fists
    nodes.push(u_ell([0.265 * b, -0.09, 1.33], [0.098 * b, 0.092 * b, 0.100 * b], [0.0; 3], 0.028, true));
    nodes.push(u_cap([0.265 * b, -0.09, 1.32], [0.390 * b, -0.08, 1.04], 0.072 * b, 0.060 * b, 0.024, true));
    nodes.push(u_cap([0.390 * b, -0.08, 1.04], [0.415 * b, -0.20, 0.78], 0.062 * b, 0.048 * b, 0.020, true));
    nodes.push(u_ell([0.420 * b, -0.228, 0.75], [0.052 * b, 0.056 * b, 0.064 * b], [0.0; 3], 0.014, true));

    // FEROCIOUS SNARLING HYENA HEAD (crisp cranium, long ridged muzzle, wide-open hinged lower jaw!)
    nodes.push(u_ell([0.0, -0.20, 1.58], [0.125, 0.135, 0.115], [0.0; 3], 0.024, false));
    // Strong angled brow ridges overhanging eyes
    nodes.push(u_cap([0.025, -0.27, 1.63], [0.098, -0.24, 1.61], 0.028, 0.024, 0.014, true));
    // Prominent cheek jowls
    nodes.push(u_ell([0.095, -0.21, 1.54], [0.052, 0.064, 0.048], [0.0, 0.0, -18.0], 0.018, true));
    // Long protruding upper canine muzzle & nose bridge (extends far forward to -0.43!)
    nodes.push(u_cap([0.0, -0.24, 1.57], [0.0, -0.42, 1.545], 0.074, 0.048, 0.016, false));
    // Wide-open snarling lower jaw angled downward so ivory fangs gleam clearly!
    nodes.push(u_cap([0.0, -0.23, 1.48], [0.0, -0.385, 1.425], 0.054, 0.034, 0.012, false));
    // Deep carved mouth cavity separating upper muzzle and lower jaw
    nodes.push(s_ell([0.0, -0.33, 1.485], [0.065, 0.088, 0.032], [10.0, 0.0, 0.0], 0.008, false));
    // Deep carved angry eye sockets
    nodes.push(s_ell([0.062, -0.29, 1.60], [0.032, 0.042, 0.028], [0.0; 3], 0.006, true));
    // Tall sharp swept-back triangular hyena ears!
    nodes.push(u_cap([0.090, -0.17, 1.66], [0.195, -0.07, 1.88], 0.046, 0.009, 0.012, true));
    nodes.push(s_ell([0.135, -0.155, 1.75], [0.024, 0.032, 0.056], [-18.0, 0.0, -24.0], 0.006, true));

    nodes.push(SdfNode {
        shape: SdfShape::HalfSpace {
            origin: [0.0, 0.0, 0.0],
            normal: [0.0, 0.0, -1.0],
        },
        op: SdfCombine::Intersect,
        smooth_k: 0.008,
        mirror_x: false,
    });

    let sockets = CharacterSockets {
        hips: [0.0, 0.01, 0.83],
        spine: [0.0, -0.04, 1.07],
        chest: [0.0, -0.08, 1.30],
        neck: [0.0, -0.14, 1.47],
        head: [0.0, -0.22, 1.58],
        shoulder_l: [0.265 * b, -0.09, 1.33],
        shoulder_r: [-0.265 * b, -0.09, 1.33],
        elbow_l: [0.390 * b, -0.08, 1.04],
        elbow_r: [-0.390 * b, -0.08, 1.04],
        hand_l: [0.420 * b, -0.228, 0.75],
        hand_r: [-0.420 * b, -0.228, 0.75],
        knee_l: [sx * 0.86, -0.055, 0.64],
        knee_r: [-sx * 0.86, -0.055, 0.64],
        foot_l: [sx, -0.04, 0.03],
        foot_r: [-sx, -0.04, 0.03],
    };
    (nodes, sockets)
}

fn scale_sockets(s: CharacterSockets, k: f32) -> CharacterSockets {
    let sc = |p: [f32; 3]| [p[0] * k, p[1] * k, p[2] * k];
    CharacterSockets {
        hips: sc(s.hips),
        spine: sc(s.spine),
        chest: sc(s.chest),
        neck: sc(s.neck),
        head: sc(s.head),
        shoulder_l: sc(s.shoulder_l),
        shoulder_r: sc(s.shoulder_r),
        elbow_l: sc(s.elbow_l),
        elbow_r: sc(s.elbow_r),
        hand_l: sc(s.hand_l),
        hand_r: sc(s.hand_r),
        knee_l: sc(s.knee_l),
        knee_r: sc(s.knee_r),
        foot_l: sc(s.foot_l),
        foot_r: sc(s.foot_r),
    }
}

pub fn build_character_base(opts: &CharacterBaseOptions) -> Result<CharacterBaseOutput, ModelError> {
    let (nodes, base_sockets, scale_mul) = match opts.archetype {
        CharacterArchetype::HeroicHumanoid => {
            let (n, s) = build_humanoid_nodes(opts.bulk, opts.stance_width, false);
            (n, s, opts.height_scale)
        }
        CharacterArchetype::HeroicCaster => {
            let (n, s) = build_humanoid_nodes(opts.bulk * 0.92, opts.stance_width * 0.92, true);
            (n, s, opts.height_scale * 1.03)
        }
        CharacterArchetype::AnatomicalSkeleton => {
            let (n, s) = build_skeleton_nodes(opts.stance_width);
            (n, s, opts.height_scale)
        }
        CharacterArchetype::DigitigradeBeast => {
            let (n, s) = build_beast_nodes(opts.bulk, opts.stance_width);
            (n, s, opts.height_scale * 0.96)
        }
        CharacterArchetype::DreadOverlord => {
            // Lean broad-shouldered gothic titan proportions (wide athletic stance, crisp V-taper!)
            let (n, s) = build_humanoid_nodes(opts.bulk * 1.04, opts.stance_width * 1.15, false);
            (n, s, opts.height_scale * 1.32)
        }
    };

    let sdf_out = build_sdf_sculpt(&SdfSculptOptions {
        nodes,
        resolution: opts.resolution,
        taubin_iterations: 3,
        surface_project_steps: 2,
        auto_smooth_deg: 46.0,
        uv_mode: SdfUvMode::Cylindrical,
        uv_scale: 1.0,
        material: opts.material,
        bounds_min: None,
        bounds_max: None,
        bake_curvature_vcolor: opts.bake_curvature_vcolor,
    })?;

    let mut mesh = sdf_out.mesh;
    let k = scale_mul.clamp(0.4, 3.0);
    if (k - 1.0).abs() > 1e-4 {
        for p in mesh.vertices.values_mut() {
            p[0] *= k;
            p[1] *= k;
            p[2] *= k;
        }
    }
    // Ground feet cleanly at z = 0.0
    let min_z = mesh
        .vertices
        .values()
        .map(|p| p[2])
        .fold(f32::INFINITY, f32::min);
    if min_z.is_finite() && min_z.abs() > 1e-4 {
        for p in mesh.vertices.values_mut() {
            p[2] -= min_z;
        }
    }
    let mut bmin = [f32::INFINITY; 3];
    let mut bmax = [f32::NEG_INFINITY; 3];
    for p in mesh.vertices.values() {
        for i in 0..3 {
            bmin[i] = bmin[i].min(p[i]);
            bmax[i] = bmax[i].max(p[i]);
        }
    }

    Ok(CharacterBaseOutput {
        mesh,
        sockets: scale_sockets(base_sockets, k),
        archetype: opts.archetype,
        bounds_min: bmin,
        bounds_max: bmax,
    })
}
