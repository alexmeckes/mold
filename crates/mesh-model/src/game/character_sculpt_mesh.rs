//! Mold Phase 30 — Studio-Grade Quad-Topology Stylized Character Sculptor.
//!
//! Replaces blobby voxel approximations and disconnected floating boxes with
//! true artist-grade low-poly stylized geometry:
//!   - `BoneTube`: Parallel-transport loft along any 3D bone spline with rich
//!     cross-section profiles, sharp creases, and optional Catmull-Clark/faceted polish.
//!   - `SculptedHead`: Explicit clean stylized low-poly human head (brow shelf,
//!     recessed eye sockets, chiseled nose & cheekbones, lips, strong jawline, ears)
//!     plus companion 3D sclera, iris, eyebrows, and sculpted hair/beard locks.
//!   - `SculptedHand`: Articulated 5-finger stylized hands & armored gauntlets
//!     (open relaxed, weapon-gripping fist, clawed beast hand, bony skeleton hand).
//!   - `SculptedBoot`: Grounded outward-turned stylized boots (armored sabaton,
//!     pointed leather wizard boot, skeletal foot with toes, clawed digitigrade paw).
//!   - `SculptedSkull` & `SculptedRibcage`: Razor-crisp faceted anatomical skeleton
//!     with deep hollowed sockets, sculpted teeth, clean curved ribs, spine, clavicles,
//!     scapulae, and pelvis — zero voxel wobble.
//!   - `SculptedGnollHead`: Chiseled stylized hyena predator head with sharp snout,
//!     open snarling jaw, fangs, cheek tufts, furrowed brows, and hollowed notched ears.
//!
//! Coordinate convention (Mold Z-up):
//!   +Z = Up (soles flush on z = 0.0)
//!   -Y = Character FRONT
//!   -X = Character RIGHT (weapon hand)
//!   +X = Character LEFT (shield / off-hand)

use super::*;
use std::collections::{HashMap, HashSet};
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CrossSectionKind {
    #[default]
    Ellipse,
    Shield,
    Diamond,
    OctagonBevel,
    HexRobe,
    SquareBevel,
    BoneCondyle,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BoneStation {
    pub pos: [f32; 3],
    pub rx: f32,
    #[serde(default)]
    pub ry: Option<f32>,
    #[serde(default)]
    pub profile: CrossSectionKind,
    #[serde(default)]
    pub twist_deg: f32,
    #[serde(default)]
    pub front_ridge: f32,
    #[serde(default)]
    pub back_ridge: f32,
    #[serde(default)]
    pub side_ridge: f32,
    #[serde(default)]
    pub pleat_count: u32,
    #[serde(default)]
    pub pleat_amp: f32,
    #[serde(default)]
    pub tatter_count: u32,
    #[serde(default)]
    pub tatter_amp: f32,
    #[serde(default)]
    pub flatten_back: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum HeadPartKind {
    #[default]
    SkinHead,
    Eyelids,
    EyeSclera,
    EyeIris,
    Eyebrows,
    HairBangs,
    BeardShort,
    BeardFull,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum HandPose {
    #[default]
    OpenRelaxed,
    WeaponGrip,
    Fist,
    ClawedBeast,
    SkeletalBony,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BootStyle {
    #[default]
    ArmoredSabaton,
    WizardLeather,
    SkeletalFoot,
    BeastPaw,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SkullPartKind {
    #[default]
    CraniumAndJaw,
    DarkSockets,
    TeethRow,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GnollHeadPartKind {
    #[default]
    FurHead,
    WetNoseAndMouth,
    GlowingEyes,
    IvoryFangs,
    InnerEars,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SculptMeshSpec {
    /// Parallel-transport bone-aligned loft along any 3D curve (arms, sleeves, vambraces,
    /// legs, greaves, torso armor, robes, hoods, capes, horns, staffs, ribs).
    BoneTube {
        stations: Vec<BoneStation>,
        #[serde(default = "default_tube_sides")]
        sides: u32,
        #[serde(default = "default_arc_full")]
        arc_deg: f32,
        #[serde(default)]
        arc_center_deg: f32,
        #[serde(default)]
        thickness: f32,
        #[serde(default = "default_true")]
        cap_start: bool,
        #[serde(default = "default_true")]
        cap_end: bool,
        #[serde(default)]
        start_point_offset: f32,
        #[serde(default)]
        end_point_offset: f32,
        /// Optional preferred forward reference axis (defaults to character front `[0, -1, 0]`).
        #[serde(default = "default_fwd_axis")]
        forward_hint: [f32; 3],
        #[serde(default)]
        flat_shaded: bool,
    },
    /// Explicit clean stylized low-poly human head + companion 3D facial features.
    SculptedHead {
        center: [f32; 3],
        #[serde(default = "default_one")]
        scale: f32,
        #[serde(default)]
        part: HeadPartKind,
        #[serde(default = "default_jaw")]
        jaw_width: f32,
        #[serde(default = "default_one")]
        brow_intensity: f32,
        #[serde(default)]
        flat_shaded: bool,
    },
    /// Articulated 5-finger stylized hand or armored gauntlet locked to wrist socket.
    SculptedHand {
        wrist: [f32; 3],
        /// Direction from wrist toward knuckles/fingertips.
        palm_dir: [f32; 3],
        /// Direction toward thumb side (inward/forward).
        thumb_dir: [f32; 3],
        #[serde(default = "default_one")]
        scale: f32,
        #[serde(default)]
        pose: HandPose,
        #[serde(default)]
        armored: bool,
    },
    /// Grounded stylized boot/foot/paw with flat sole on z = 0 and outward hero turn.
    SculptedBoot {
        ankle: [f32; 3],
        #[serde(default = "default_toe_yaw")]
        toe_yaw_deg: f32,
        #[serde(default = "default_one")]
        scale: f32,
        #[serde(default)]
        style: BootStyle,
    },
    /// Razor-crisp faceted anatomical skeleton skull (zero marching-cubes wobble!).
    SculptedSkull {
        center: [f32; 3],
        #[serde(default = "default_one")]
        scale: f32,
        #[serde(default)]
        part: SkullPartKind,
    },
    /// Clean faceted anatomical skeleton ribcage, spine, sternum, clavicles, scapulae & pelvis!
    SculptedSkeletonTorso {
        hips_z: f32,
        #[serde(default = "default_one")]
        scale: f32,
    },
    /// Chiseled low-poly stylized hyena warrior head (sharp snout, open snarling jaw, fangs, ears).
    SculptedGnollHead {
        center: [f32; 3],
        #[serde(default = "default_one")]
        scale: f32,
        #[serde(default)]
        part: GnollHeadPartKind,
    },
    /// Phase 31: Swept 3D rolled metallic rim molding along any 3D curve (pauldrons, cuirass, helm, shield, cuffs).
    RolledTrim {
        points: Vec<[f32; 3]>,
        #[serde(default = "default_trim_radius")]
        radius: f32,
        #[serde(default)]
        closed: bool,
        #[serde(default = "default_trim_sides")]
        sides: u32,
        #[serde(default)]
        flat_shaded: bool,
    },
    /// Phase 31: Arc-length-distributed 3D forged rivets/studs along any 3D polyline.
    RivetLine {
        points: Vec<[f32; 3]>,
        #[serde(default = "default_rivet_count")]
        count: u32,
        #[serde(default = "default_rivet_radius")]
        radius: f32,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SculptMeshOptions {
    pub spec: SculptMeshSpec,
    #[serde(default)]
    pub mirror_x: bool,
    #[serde(default = "default_crease")]
    pub crease_deg: f32,
    /// Phase 31: Crease-preserving Loop subdivision levels (0 = low-poly, 1 = WoW medium-poly, 2 = smooth high-detail).
    #[serde(default)]
    pub subdiv_levels: u32,
    #[serde(default)]
    pub material: u32,
}

fn default_trim_radius() -> f32 {
    0.012
}
fn default_trim_sides() -> u32 {
    6
}
fn default_rivet_count() -> u32 {
    7
}
fn default_rivet_radius() -> f32 {
    0.010
}

fn default_tube_sides() -> u32 {
    10
}
fn default_arc_full() -> f32 {
    360.0
}
fn default_true() -> bool {
    true
}
fn default_fwd_axis() -> [f32; 3] {
    [0.0, -1.0, 0.0]
}
fn default_one() -> f32 {
    1.0
}
fn default_jaw() -> f32 {
    0.92
}
fn default_toe_yaw() -> f32 {
    18.0
}
fn default_crease() -> f32 {
    26.0
}

// ---------------------------------------------------------------------------
// Math & Manifold Builder
// ---------------------------------------------------------------------------

#[inline]
fn add3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
#[inline]
fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
#[inline]
fn mul3(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}
#[inline]
fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
#[inline]
fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
#[inline]
fn len3(v: [f32; 3]) -> f32 {
    dot3(v, v).sqrt()
}
#[inline]
fn norm3(v: [f32; 3]) -> [f32; 3] {
    let l = len3(v);
    if l > 1e-8 {
        [v[0] / l, v[1] / l, v[2] / l]
    } else {
        [0.0, -1.0, 0.0]
    }
}
#[inline]
fn hash_u32(mut x: u32) -> f32 {
    x = x.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    let w = ((x >> ((x >> 28).wrapping_add(4))) ^ x).wrapping_mul(277_803_737);
    let r = (w >> 22) ^ w;
    (r & 0x00ff_ffff) as f32 / 16_777_215.0
}

struct MeshAcc {
    positions: Vec<[f32; 3]>,
    tris: Vec<([usize; 3], [[f32; 2]; 3], FaceShading)>,
}

impl MeshAcc {
    fn new() -> Self {
        Self {
            positions: Vec::new(),
            tris: Vec::new(),
        }
    }

    fn v(&mut self, p: [f32; 3]) -> usize {
        let i = self.positions.len();
        self.positions.push(p);
        i
    }

    fn tri(&mut self, i0: usize, i1: usize, i2: usize, uvs: [[f32; 2]; 3], sh: FaceShading) {
        if i0 == i1 || i1 == i2 || i2 == i0 {
            return;
        }
        let n = cross3(
            sub3(self.positions[i1], self.positions[i0]),
            sub3(self.positions[i2], self.positions[i0]),
        );
        if dot3(n, n) < 1e-13 {
            return;
        }
        self.tris.push(([i0, i1, i2], uvs, sh));
    }

    fn quad(
        &mut self,
        i0: usize,
        i1: usize,
        i2: usize,
        i3: usize,
        uvs: [[f32; 2]; 4],
        sh: FaceShading,
    ) {
        self.tri(i0, i1, i2, [uvs[0], uvs[1], uvs[2]], sh);
        self.tri(i0, i2, i3, [uvs[0], uvs[2], uvs[3]], sh);
    }

    fn add_ellipsoid(
        &mut self,
        center: [f32; 3],
        radii: [f32; 3],
        u_segs: usize,
        v_segs: usize,
        sh: FaceShading,
    ) {
        let u_segs = u_segs.max(4);
        let v_segs = v_segs.max(3);
        let mut rings: Vec<Vec<usize>> = Vec::with_capacity(v_segs - 1);
        for iv in 1..v_segs {
            let phi = PI * (iv as f32 / v_segs as f32);
            let sp = phi.sin();
            let cp = phi.cos();
            let mut row = Vec::with_capacity(u_segs);
            for iu in 0..u_segs {
                let th = TAU * (iu as f32 / u_segs as f32);
                let x = center[0] + radii[0] * sp * th.sin();
                let y = center[1] - radii[1] * sp * th.cos();
                let z = center[2] + radii[2] * cp;
                row.push(self.v([x, y, z]));
            }
            rings.push(row);
        }
        let top = self.v([center[0], center[1], center[2] + radii[2]]);
        let bot = self.v([center[0], center[1], center[2] - radii[2]]);
        // Top cap (outward CCW around +Z: top -> ring[0][i] -> ring[0][i+1])
        for iu in 0..u_segs {
            let inx = (iu + 1) % u_segs;
            let u0 = iu as f32 / u_segs as f32;
            let u1 = (iu + 1) as f32 / u_segs as f32;
            self.tri(top, rings[0][iu], rings[0][inx], [[0.5, 0.0], [u0, 0.1], [u1, 0.1]], sh);
        }
        // Body rings (phi increases downward -> +Z is UP so rings[r] is ABOVE rings[r+1])
        for r in 0..(rings.len() - 1) {
            let v0 = (r + 1) as f32 / v_segs as f32;
            let v1 = (r + 2) as f32 / v_segs as f32;
            for iu in 0..u_segs {
                let inx = (iu + 1) % u_segs;
                let u0 = iu as f32 / u_segs as f32;
                let u1 = (iu + 1) as f32 / u_segs as f32;
                self.quad(
                    rings[r + 1][iu],
                    rings[r + 1][inx],
                    rings[r][inx],
                    rings[r][iu],
                    [[u0, v1], [u1, v1], [u1, v0], [u0, v0]],
                    sh,
                );
            }
        }
        // Bottom cap
        let last = rings.len() - 1;
        for iu in 0..u_segs {
            let inx = (iu + 1) % u_segs;
            let u0 = iu as f32 / u_segs as f32;
            let u1 = (iu + 1) as f32 / u_segs as f32;
            self.tri(bot, rings[last][inx], rings[last][iu], [[0.5, 1.0], [u1, 0.9], [u0, 0.9]], sh);
        }
    }

    fn add_frontal_iris_dome(
        &mut self,
        center: [f32; 3],
        radii: [f32; 3],
        u_segs: usize,
        v_segs: usize,
        sh: FaceShading,
    ) {
        // Curved eyeball-front iris dome with exact frontal planar UV [0..1] x [0..1] centered on (0.5, 0.5)
        // so `StylizedEye` renders crisp limbal ring, radial iris fibers, deep pupil, and studio catchlights!
        let u_segs = u_segs.max(8);
        let v_segs = v_segs.max(4);
        let mut rings: Vec<Vec<usize>> = Vec::with_capacity(v_segs - 1);
        for iv in 1..v_segs {
            let phi = PI * (iv as f32 / v_segs as f32);
            let sp = phi.sin();
            let cp = phi.cos();
            let mut row = Vec::with_capacity(u_segs);
            for iu in 0..u_segs {
                let th = TAU * (iu as f32 / u_segs as f32);
                let x = center[0] + radii[0] * sp * th.sin();
                let y = center[1] - radii[1] * sp * th.cos();
                let z = center[2] + radii[2] * cp;
                row.push(self.v([x, y, z]));
            }
            rings.push(row);
        }
        let top = self.v([center[0], center[1], center[2] + radii[2]]);
        let bot = self.v([center[0], center[1], center[2] - radii[2]]);

        let frontal_uv = |pos: [f32; 3]| -> [f32; 2] {
            let u = (0.5 + (pos[0] - center[0]) / (radii[0].max(1e-5) * 2.0)).clamp(0.0, 1.0);
            let v = (0.5 - (pos[2] - center[2]) / (radii[2].max(1e-5) * 2.0)).clamp(0.0, 1.0);
            [u, v]
        };

        for iu in 0..u_segs {
            let inx = (iu + 1) % u_segs;
            let a = top;
            let b = rings[0][iu];
            let c = rings[0][inx];
            let uvs = [frontal_uv(self.positions[a]), frontal_uv(self.positions[b]), frontal_uv(self.positions[c])];
            self.tri(a, b, c, uvs, sh);
        }
        for r in 0..(rings.len() - 1) {
            for iu in 0..u_segs {
                let inx = (iu + 1) % u_segs;
                let a = rings[r + 1][iu];
                let b = rings[r + 1][inx];
                let c = rings[r][inx];
                let d = rings[r][iu];
                let uvs = [
                    frontal_uv(self.positions[a]),
                    frontal_uv(self.positions[b]),
                    frontal_uv(self.positions[c]),
                    frontal_uv(self.positions[d]),
                ];
                self.quad(a, b, c, d, uvs, sh);
            }
        }
        let last = rings.len() - 1;
        for iu in 0..u_segs {
            let inx = (iu + 1) % u_segs;
            let a = bot;
            let b = rings[last][inx];
            let c = rings[last][iu];
            let uvs = [frontal_uv(self.positions[a]), frontal_uv(self.positions[b]), frontal_uv(self.positions[c])];
            self.tri(a, b, c, uvs, sh);
        }
    }

    fn append_mirrored_x(&mut self) {
        let bv = self.positions.len();
        let ot = self.tris.len();
        for i in 0..bv {
            let p = self.positions[i];
            self.positions.push([-p[0], p[1], p[2]]);
        }
        for i in 0..ot {
            let (tri, uvs, sh) = self.tris[i];
            self.tris.push((
                [tri[0] + bv, tri[2] + bv, tri[1] + bv],
                [uvs[0], uvs[2], uvs[1]],
                sh,
            ));
        }
    }

    fn into_polymesh(self, material: u32, crease_deg: f32) -> Result<PolyMesh, ModelError> {
        if self.positions.is_empty() || self.tris.is_empty() {
            return Err(invalid("sculpt mesh produced empty geometry"));
        }
        let mut mesh = PolyMesh::default();
        let mut vids = Vec::with_capacity(self.positions.len());
        for p in &self.positions {
            let id = VertexId(mesh.next_id);
            mesh.next_id += 1;
            mesh.vertices.insert(id, *p);
            vids.push(id);
        }

        let mut dir_edges = HashSet::<(usize, usize)>::new();
        let mut face_normals: Vec<[f32; 3]> = Vec::with_capacity(self.tris.len());
        let mut edge_to_faces: HashMap<(u64, u64), Vec<usize>> = HashMap::new();

        for (tri, uvs, shading) in &self.tris {
            let e0 = (tri[0], tri[1]);
            let e1 = (tri[1], tri[2]);
            let e2 = (tri[2], tri[0]);
            if dir_edges.contains(&e0) || dir_edges.contains(&e1) || dir_edges.contains(&e2) {
                continue;
            }
            dir_edges.insert(e0);
            dir_edges.insert(e1);
            dir_edges.insert(e2);

            let p0 = self.positions[tri[0]];
            let p1 = self.positions[tri[1]];
            let p2 = self.positions[tri[2]];
            let n = norm3(cross3(sub3(p1, p0), sub3(p2, p0)));
            let f_idx = face_normals.len();
            face_normals.push(n);

            let fv = vec![vids[tri[0]], vids[tri[1]], vids[tri[2]]];
            for k in 0..3 {
                let a = fv[k].0;
                let b = fv[(k + 1) % 3].0;
                let key = if a < b { (a, b) } else { (b, a) };
                edge_to_faces.entry(key).or_default().push(f_idx);
            }
            let fid = FaceId(mesh.next_id);
            mesh.next_id += 1;
            mesh.faces.insert(
                fid,
                PolyFace {
                    vertices: fv,
                    corner_uvs: uvs.to_vec(),
                    material,
                    shading: *shading,
                    quad_diagonal: None,
                    hole_starts: Vec::new(),
                    hole_names: Vec::new(),
                },
            );
        }

        let mut used_v = HashSet::<VertexId>::new();
        for f in mesh.faces.values() {
            for &v in &f.vertices {
                used_v.insert(v);
            }
        }
        mesh.vertices.retain(|vid, _| used_v.contains(vid));
        rebuild_edges(&mut mesh)?;

        let cos_thresh = crease_deg.clamp(5.0, 89.0).to_radians().cos();
        for edge in mesh.edges.values_mut() {
            let a = edge.vertices[0].0;
            let b = edge.vertices[1].0;
            let key = if a < b { (a, b) } else { (b, a) };
            if let Some(adj) = edge_to_faces.get(&key) {
                if adj.len() == 2 {
                    let d = dot3(face_normals[adj[0]], face_normals[adj[1]]);
                    if d < cos_thresh {
                        edge.crease = 1.0;
                    }
                }
            }
        }
        Ok(mesh)
    }
}

// ---------------------------------------------------------------------------
// Phase 31: Shared Crease-Preserving Loop Subdivision (WoW Medium-Poly!)
// ---------------------------------------------------------------------------

/// Performs `levels` (0..=2) passes of crease-preserving Loop subdivision on a triangle
/// soup while preserving sharp armor bevel edges (`dihedral >= crease_deg`), corner darts,
/// smooth curvature along crease rims, and exact per-corner UV0 interpolation.
pub(crate) fn subdivide_creased_triangles(
    positions: &mut Vec<[f32; 3]>,
    tris: &mut Vec<([usize; 3], [[f32; 2]; 3], FaceShading)>,
    levels: u32,
    crease_deg: f32,
) {
    let levels = levels.min(2);
    if levels == 0 || tris.is_empty() || positions.is_empty() {
        return;
    }
    let cos_thresh = crease_deg.clamp(5.0, 89.0).to_radians().cos();

    for _ in 0..levels {
        if tris.len() > 28_000 {
            break;
        }
        let n_verts = positions.len();
        let mut face_nrm: Vec<[f32; 3]> = Vec::with_capacity(tris.len());
        // Undirected edge (min, max) -> list of (tri_idx, opposite_vert)
        let mut edge_tris: HashMap<(usize, usize), Vec<(usize, usize)>> =
            HashMap::with_capacity(tris.len() * 2);
        let mut nbrs: Vec<Vec<usize>> = vec![Vec::new(); n_verts];

        for (ti, &(t, _, _)) in tris.iter().enumerate() {
            let p0 = positions[t[0]];
            let p1 = positions[t[1]];
            let p2 = positions[t[2]];
            face_nrm.push(norm3(cross3(sub3(p1, p0), sub3(p2, p0))));
            for k in 0..3 {
                let u = t[k];
                let v = t[(k + 1) % 3];
                let opp = t[(k + 2) % 3];
                let key = if u < v { (u, v) } else { (v, u) };
                edge_tris.entry(key).or_default().push((ti, opp));
                if !nbrs[u].contains(&v) {
                    nbrs[u].push(v);
                }
                if !nbrs[v].contains(&u) {
                    nbrs[v].push(u);
                }
            }
        }

        // Classify sharp/crease/boundary edges and record crease neighbors per vertex
        let mut crease_nbrs: Vec<Vec<usize>> = vec![Vec::new(); n_verts];
        let mut edge_mid_idx: HashMap<(usize, usize), usize> =
            HashMap::with_capacity(edge_tris.len());
        let mut new_positions: Vec<[f32; 3]> = vec![[0.0; 3]; n_verts];

        for (&(u, v), adj) in &edge_tris {
            let is_sharp = if adj.len() != 2 {
                true
            } else {
                dot3(face_nrm[adj[0].0], face_nrm[adj[1].0]) < cos_thresh
            };
            if is_sharp {
                if !crease_nbrs[u].contains(&v) {
                    crease_nbrs[u].push(v);
                }
                if !crease_nbrs[v].contains(&u) {
                    crease_nbrs[v].push(u);
                }
            }
        }

        // 1. Update original vertex positions (Loop smooth / OpenSubdiv semi-sharp crease / corner pin)
        for v in 0..n_verts {
            let p = positions[v];
            let cn = &crease_nbrs[v];
            if cn.len() >= 3 || cn.len() == 1 || nbrs[v].is_empty() {
                // Corner pin or crease dart
                new_positions[v] = p;
            } else if cn.len() == 2 {
                // Smooth along sharp crease curve without losing crispness across it!
                let p0 = positions[cn[0]];
                let p1 = positions[cn[1]];
                new_positions[v] = [
                    0.75 * p[0] + 0.125 * (p0[0] + p1[0]),
                    0.75 * p[1] + 0.125 * (p0[1] + p1[1]),
                    0.75 * p[2] + 0.125 * (p0[2] + p1[2]),
                ];
            } else {
                let n = nbrs[v].len();
                let beta = if n == 3 {
                    3.0 / 16.0
                } else {
                    3.0 / (8.0 * n as f32)
                };
                let w_self = 1.0 - (n as f32) * beta;
                let mut acc = mul3(p, w_self);
                for &u in &nbrs[v] {
                    acc = add3(acc, mul3(positions[u], beta));
                }
                new_positions[v] = acc;
            }
        }

        // 2. Allocate edge-midpoint vertices
        for (&(u, v), adj) in &edge_tris {
            let is_sharp = if adj.len() != 2 {
                true
            } else {
                dot3(face_nrm[adj[0].0], face_nrm[adj[1].0]) < cos_thresh
            };
            let pu = positions[u];
            let pv = positions[v];
            let mid = if is_sharp {
                mul3(add3(pu, pv), 0.5)
            } else {
                let po0 = positions[adj[0].1];
                let po1 = positions[adj[1].1];
                [
                    0.375 * (pu[0] + pv[0]) + 0.125 * (po0[0] + po1[0]),
                    0.375 * (pu[1] + pv[1]) + 0.125 * (po0[1] + po1[1]),
                    0.375 * (pu[2] + pv[2]) + 0.125 * (po0[2] + po1[2]),
                ]
            };
            let idx = new_positions.len();
            new_positions.push(mid);
            edge_mid_idx.insert((u, v), idx);
        }

        // 3. Emit 4 sub-triangles per triangle (smooth shading; sharp creases get edge.crease = 1.0!)
        let mut new_tris: Vec<([usize; 3], [[f32; 2]; 3], FaceShading)> =
            Vec::with_capacity(tris.len() * 4);
        let mid_uv = |a: [f32; 2], b: [f32; 2]| -> [f32; 2] { [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1])] };
        let ek = |a: usize, b: usize| if a < b { (a, b) } else { (b, a) };

        for &(t, uvs, _) in tris.iter() {
            let [a, b, c] = t;
            let mab = edge_mid_idx[&ek(a, b)];
            let mbc = edge_mid_idx[&ek(b, c)];
            let mca = edge_mid_idx[&ek(c, a)];
            let uab = mid_uv(uvs[0], uvs[1]);
            let ubc = mid_uv(uvs[1], uvs[2]);
            let uca = mid_uv(uvs[2], uvs[0]);
            new_tris.push(([a, mab, mca], [uvs[0], uab, uca], FaceShading::Smooth));
            new_tris.push(([mab, b, mbc], [uab, uvs[1], ubc], FaceShading::Smooth));
            new_tris.push(([mca, mbc, c], [uca, ubc, uvs[2]], FaceShading::Smooth));
            new_tris.push(([mab, mbc, mca], [uab, ubc, uca], FaceShading::Smooth));
        }

        *positions = new_positions;
        *tris = new_tris;
    }
}

// ---------------------------------------------------------------------------
// 1. Parallel-Transport BoneTube Builder
// ---------------------------------------------------------------------------

fn profile_point(kind: CrossSectionKind, ang: f32) -> (f32, f32) {
    // ang = 0 -> front (-Y local: (0, 1) along local Forward!), ang = +90 -> local Right (+1, 0)
    let sx = ang.sin();
    let sy = ang.cos();
    match kind {
        CrossSectionKind::Ellipse => (sx, sy),
        CrossSectionKind::Diamond => {
            let d = sx.abs() + sy.abs();
            (sx / d.max(1e-4), sy / d.max(1e-4))
        }
        CrossSectionKind::SquareBevel => {
            // Superellipse n=4 for crisp chamfered medieval box armor!
            let r = (sx.abs().powi(4) + sy.abs().powi(4)).powf(-0.25);
            (sx * r, sy * r)
        }
        CrossSectionKind::OctagonBevel => {
            let r = (sx.abs().powi(6) + sy.abs().powi(6)).powf(-1.0 / 6.0);
            (sx * r * 0.94 + sx * 0.06, sy * r * 0.94 + sy * 0.06)
        }
        CrossSectionKind::Shield => {
            // Rounded front curve with angular tapered back & slight front keel
            let back_flat = if sy < 0.0 { 0.72 } else { 1.08 };
            (sx * 1.04, sy * back_flat)
        }
        CrossSectionKind::HexRobe => {
            // Subtle hexagonal architectural drapery cross-section
            let facet = 1.0 + 0.06 * (ang * 6.0).cos();
            (sx * facet, sy * facet)
        }
        CrossSectionKind::BoneCondyle => {
            // Bi-lobed bone epiphysis / joint condyle shape!
            let lobe = 1.0 + 0.22 * (ang * 2.0).cos() - 0.10 * (ang * 4.0).cos();
            (sx * lobe, sy * lobe * 0.86)
        }
    }
}

fn build_bone_tube(
    acc: &mut MeshAcc,
    stations: &[BoneStation],
    sides: u32,
    arc_deg: f32,
    arc_center_deg: f32,
    thickness: f32,
    cap_start: bool,
    cap_end: bool,
    start_point_offset: f32,
    end_point_offset: f32,
    forward_hint: [f32; 3],
    flat_shaded: bool,
) -> Result<(), ModelError> {
    if stations.len() < 2 {
        return Err(invalid("bone_tube requires at least 2 stations"));
    }
    let sides = (sides as usize).clamp(3, 48);
    let closed = arc_deg >= 359.5;
    let cols = if closed { sides } else { sides + 1 };
    let rows = stations.len();
    let shading = if flat_shaded {
        FaceShading::Flat
    } else {
        FaceShading::Smooth
    };

    // Compute smooth tangents at every station
    let mut tangents: Vec<[f32; 3]> = Vec::with_capacity(rows);
    for i in 0..rows {
        let t = if i == 0 {
            sub3(stations[1].pos, stations[0].pos)
        } else if i == rows - 1 {
            sub3(stations[rows - 1].pos, stations[rows - 2].pos)
        } else {
            sub3(stations[i + 1].pos, stations[i - 1].pos)
        };
        tangents.push(norm3(t));
    }

    // Build parallel-transport orthonormal frames (right, fwd, tan)
    // Convention: cross(right, fwd) == +tan!
    // Check: when tan = (0,0,+1) (up) and fwd = (0,-1,0) (character front):
    // right = cross(fwd, tan) = cross((0,-1,0), (0,0,1)) = (-1, 0, 0) -> wait:
    // we want +right = (+1, 0, 0) (character LEFT) so cross(right, fwd) = cross((1,0,0),(0,-1,0)) = (0,0,-1) = -tan!
    // Let's keep right = cross(tan, fwd) => cross((0,0,1), (0,-1,0)) = (+1, 0, 0) = +X!
    // And cross(fwd, right) = cross((0,-1,0), (1,0,0)) = (0, 0, +1) = +tan!
    // So around +tan, angle going from fwd (0 deg) toward +right (+90 deg) is CCW looking down +tan!
    // Wait: let's verify outward normal!
    // At angle=0, pos = +fwd. dP/d_ang = +right. dP/d_row = +tan.
    // cross(dP/d_ang, dP/d_row) = cross(+right, +tan) = -fwd (INWARD)!
    // So cross(dP/d_row, dP/d_ang) = cross(+tan, +right) = +fwd (OUTWARD)!
    // Therefore outward CCW quad is (r, c), (r+1, c), (r+1, c+1), (r, c+1)!
    let mut frames: Vec<([f32; 3], [f32; 3], [f32; 3])> = Vec::with_capacity(rows);
    let mut prev_t = tangents[0];
    let hint = norm3(forward_hint);
    let mut fwd = sub3(hint, mul3(prev_t, dot3(hint, prev_t)));
    if len3(fwd) < 1e-4 {
        let alt = if prev_t[0].abs() < 0.8 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 0.0, 1.0]
        };
        fwd = sub3(alt, mul3(prev_t, dot3(alt, prev_t)));
    }
    fwd = norm3(fwd);
    let mut right = norm3(cross3(prev_t, fwd));
    fwd = norm3(cross3(right, prev_t));
    // Re-check cross(prev_t, fwd) == +right:
    // If prev_t=(0,0,1), hint=(0,-1,0): fwd=(0,-1,0), right=cross((0,0,1),(0,-1,0))=(1,0,0).
    // cross(right, prev_t) = cross((1,0,0),(0,0,1)) = (0,-1,0) = fwd! Exact!
    frames.push((right, fwd, prev_t));

    for i in 1..rows {
        let cur_t = tangents[i];
        let axis = cross3(prev_t, cur_t);
        let sin_a = len3(axis);
        let cos_a = dot3(prev_t, cur_t).clamp(-1.0, 1.0);
        if sin_a > 1e-5 {
            let k = mul3(axis, 1.0 / sin_a);
            let ang = sin_a.atan2(cos_a);
            let (sa, ca) = ang.sin_cos();
            let rot_vec = |v: [f32; 3]| -> [f32; 3] {
                let kdv = dot3(k, v);
                let kxv = cross3(k, v);
                [
                    v[0] * ca + kxv[0] * sa + k[0] * kdv * (1.0 - ca),
                    v[1] * ca + kxv[1] * sa + k[1] * kdv * (1.0 - ca),
                    v[2] * ca + kxv[2] * sa + k[2] * kdv * (1.0 - ca),
                ]
            };
            fwd = rot_vec(fwd);
        }
        fwd = norm3(sub3(fwd, mul3(cur_t, dot3(fwd, cur_t))));
        right = norm3(cross3(cur_t, fwd));
        fwd = norm3(cross3(right, cur_t));
        frames.push((right, fwd, cur_t));
        prev_t = cur_t;
    }

    let arc_rad = arc_deg.clamp(15.0, 360.0).to_radians();
    let center_rad = arc_center_deg.to_radians();
    let start_rad = if closed {
        center_rad
    } else {
        center_rad - 0.5 * arc_rad
    };

    let mut outer_pts: Vec<Vec<[f32; 3]>> = Vec::with_capacity(rows);
    let mut outer_dirs: Vec<Vec<[f32; 3]>> = Vec::with_capacity(rows);
    let mut outer_ids: Vec<Vec<usize>> = Vec::with_capacity(rows);

    for r in 0..rows {
        let st = &stations[r];
        let (base_right, base_fwd, tan) = frames[r];
        // Apply per-station twist around tangent
        let (st_w, ct_w) = st.twist_deg.to_radians().sin_cos();
        let right = add3(mul3(base_right, ct_w), mul3(base_fwd, st_w));
        let fwd = add3(mul3(base_fwd, ct_w), mul3(base_right, -st_w));

        let rx = st.rx.max(0.001);
        let ry = st.ry.unwrap_or(rx).max(0.001);
        let mut r_pts = Vec::with_capacity(cols);
        let mut r_dirs = Vec::with_capacity(cols);
        let mut r_ids = Vec::with_capacity(cols);

        for c in 0..cols {
            let t = c as f32 / sides as f32;
            let ang = start_rad + t * arc_rad;
            let (ux, uy) = profile_point(st.profile, ang);
            let mut px = ux * rx;
            let mut py = uy * ry;
            let mut pz = 0.0f32;

            if st.flatten_back > 0.0 && py < 0.0 {
                py *= 1.0 - st.flatten_back.clamp(0.0, 0.92);
            } else if st.flatten_back < 0.0 && py > 0.0 {
                py *= 1.0 - (-st.flatten_back).clamp(0.0, 0.92);
            }
            if st.front_ridge.abs() > 1e-5 && uy > 0.0 {
                py += st.front_ridge * uy.powf(2.4);
            }
            if st.back_ridge.abs() > 1e-5 && uy < 0.0 {
                py -= st.back_ridge * (-uy).powf(2.4);
            }
            if st.side_ridge.abs() > 1e-5 {
                px += ux.signum() * st.side_ridge * ux.abs().powf(2.2);
            }
            if st.pleat_count > 0 && st.pleat_amp.abs() > 1e-5 {
                let phase = (t * st.pleat_count as f32).fract();
                let tri_w = 1.0 - 4.0 * (phase - 0.5).abs();
                let dlen = (px * px + py * py).sqrt().max(1e-4);
                px += (px / dlen) * st.pleat_amp * tri_w;
                py += (py / dlen) * st.pleat_amp * tri_w;
            }
            if st.tatter_count > 0 && st.tatter_amp.abs() > 1e-5 {
                let phase = (t * st.tatter_count as f32).fract();
                let saw = 1.0 - 2.0 * (phase - 0.5).abs();
                let j = 0.74 + 0.52 * hash_u32(c as u32 * 137 + st.tatter_count * 19);
                pz -= st.tatter_amp * saw * j;
            }

            let wp = add3(
                st.pos,
                add3(add3(mul3(right, px), mul3(fwd, py)), mul3(tan, pz)),
            );
            let out_d = norm3(add3(mul3(right, ux / rx), mul3(fwd, uy / ry)));
            r_pts.push(wp);
            r_dirs.push(out_d);
            r_ids.push(acc.v(wp));
        }
        outer_pts.push(r_pts);
        outer_dirs.push(r_dirs);
        outer_ids.push(r_ids);
    }

    // Outer skin quads: outward CCW is (r, c), (r+1, c), (r+1, cn), (r, cn)
    for r in 0..(rows - 1) {
        let v0 = r as f32 / (rows - 1) as f32;
        let v1 = (r + 1) as f32 / (rows - 1) as f32;
        for c in 0..sides {
            let cn = if closed { (c + 1) % cols } else { c + 1 };
            let u0 = c as f32 / sides as f32;
            let u1 = (c + 1) as f32 / sides as f32;
            acc.quad(
                outer_ids[r][c],
                outer_ids[r + 1][c],
                outer_ids[r + 1][cn],
                outer_ids[r][cn],
                [[u0, v0], [u0, v1], [u1, v1], [u1, v0]],
                shading,
            );
        }
    }

    if thickness > 1e-4 {
        let mut inner_ids: Vec<Vec<usize>> = Vec::with_capacity(rows);
        for r in 0..rows {
            let mut row = Vec::with_capacity(cols);
            for c in 0..cols {
                row.push(acc.v(sub3(outer_pts[r][c], mul3(outer_dirs[r][c], thickness))));
            }
            inner_ids.push(row);
        }
        for r in 0..(rows - 1) {
            let v0 = r as f32 / (rows - 1) as f32;
            let v1 = (r + 1) as f32 / (rows - 1) as f32;
            for c in 0..sides {
                let cn = if closed { (c + 1) % cols } else { c + 1 };
                let u0 = c as f32 / sides as f32;
                let u1 = (c + 1) as f32 / sides as f32;
                acc.quad(
                    inner_ids[r][c],
                    inner_ids[r][cn],
                    inner_ids[r + 1][cn],
                    inner_ids[r + 1][c],
                    [[u0, v0], [u1, v0], [u1, v1], [u0, v1]],
                    shading,
                );
            }
        }
        // Start rim (r = 0, normal -tan)
        for c in 0..sides {
            let cn = if closed { (c + 1) % cols } else { c + 1 };
            let u0 = c as f32 / sides as f32;
            let u1 = (c + 1) as f32 / sides as f32;
            acc.quad(
                outer_ids[0][c],
                outer_ids[0][cn],
                inner_ids[0][cn],
                inner_ids[0][c],
                [[u0, 0.0], [u1, 0.0], [u1, 0.02], [u0, 0.02]],
                FaceShading::Flat,
            );
        }
        // End rim (r = rows - 1, normal +tan)
        let rt = rows - 1;
        for c in 0..sides {
            let cn = if closed { (c + 1) % cols } else { c + 1 };
            let u0 = c as f32 / sides as f32;
            let u1 = (c + 1) as f32 / sides as f32;
            acc.quad(
                outer_ids[rt][c],
                inner_ids[rt][c],
                inner_ids[rt][cn],
                outer_ids[rt][cn],
                [[u0, 0.98], [u0, 1.0], [u1, 1.0], [u1, 0.98]],
                FaceShading::Flat,
            );
        }
        if !closed {
            for r in 0..(rows - 1) {
                let v0 = r as f32 / (rows - 1) as f32;
                let v1 = (r + 1) as f32 / (rows - 1) as f32;
                acc.quad(
                    outer_ids[r][0],
                    inner_ids[r][0],
                    inner_ids[r + 1][0],
                    outer_ids[r + 1][0],
                    [[0.0, v0], [0.02, v0], [0.02, v1], [0.0, v1]],
                    FaceShading::Flat,
                );
                let ce = cols - 1;
                acc.quad(
                    inner_ids[r][ce],
                    outer_ids[r][ce],
                    outer_ids[r + 1][ce],
                    inner_ids[r + 1][ce],
                    [[0.98, v0], [1.0, v0], [1.0, v1], [0.98, v1]],
                    FaceShading::Flat,
                );
            }
        }
    } else if closed {
        if cap_start {
            let p0 = sub3(stations[0].pos, mul3(frames[0].2, start_point_offset));
            let c0 = acc.v(p0);
            for c in 0..sides {
                let cn = (c + 1) % cols;
                let u0 = c as f32 / sides as f32;
                let u1 = (c + 1) as f32 / sides as f32;
                acc.tri(
                    c0,
                    outer_ids[0][c],
                    outer_ids[0][cn],
                    [[0.5, 0.0], [u0, 0.04], [u1, 0.04]],
                    FaceShading::Flat,
                );
            }
        }
        if cap_end {
            let rt = rows - 1;
            let pe = add3(stations[rt].pos, mul3(frames[rt].2, end_point_offset));
            let ce = acc.v(pe);
            for c in 0..sides {
                let cn = (c + 1) % cols;
                let u0 = c as f32 / sides as f32;
                let u1 = (c + 1) as f32 / sides as f32;
                acc.tri(
                    ce,
                    outer_ids[rt][cn],
                    outer_ids[rt][c],
                    [[0.5, 1.0], [u1, 0.96], [u0, 0.96]],
                    FaceShading::Flat,
                );
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// 2. SculptedHead — Clean Stylized Low-Poly Human Head + 3D Eyes/Brows/Hair!
// ---------------------------------------------------------------------------

fn build_sculpted_head(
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
                (-0.175, 0.064, 0.062, 0.066, 0.012), // 0: neck base
                (-0.145, 0.066, 0.072, 0.068, 0.006), // 1: under-chin / neck
                (-0.118, 0.058 * jw, 0.098, 0.072, -0.008), // 2: sharp chin tip
                (-0.092, 0.082 * jw, 0.106, 0.084, -0.006), // 3: jaw corner / lower lip
                (-0.066, 0.092 * jw, 0.112, 0.094, -0.004), // 4: mouth / lips
                (-0.042, 0.098, 0.114, 0.104, -0.002), // 5: upper lip / philtrum
                (-0.018, 0.106, 0.116, 0.112, 0.000), // 6: nose base / cheekbones
                (0.004, 0.108, 0.112, 0.118, 0.002), // 7: lower eye rim / cheekbone peak
                (0.024, 0.105, 0.108, 0.122, 0.004), // 8: eye socket centerline
                (0.046, 0.108, 0.118, 0.125, 0.004), // 9: strong overhanging brow ridge
                (0.074, 0.108, 0.114, 0.126, 0.006), // 10: forehead
                (0.102, 0.102, 0.106, 0.122, 0.008), // 11: upper forehead
                (0.126, 0.088, 0.090, 0.108, 0.010), // 12: cranium curve
                (0.144, 0.064, 0.066, 0.080, 0.012), // 13: crown
                (0.156, 0.032, 0.034, 0.040, 0.012), // 14: crown cap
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
                            5 => 0.012, // nose underside
                            6 => 0.032, // crisp sculpted nose tip!
                            7 => 0.024, // nose bridge
                            8 => 0.015, // nasion between eyes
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
                acc.tri(tc, grid[rows - 1][c], grid[rows - 1][cn], [[0.5, 0.0], [0.5, 0.02], [0.5, 0.02]], sh);
                acc.tri(bc, grid[0][cn], grid[0][c], [[0.5, 1.0], [0.5, 0.98], [0.5, 0.98]], sh);
            }
            // Sculpted Stylized Ears!
            for &side in &[-1.0f32, 1.0f32] {
                acc.add_ellipsoid(
                    [center[0] + side * 0.106 * s, center[1] + 0.012 * s, center[2] + 0.014 * s],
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
                    BoneStation { pos: [center[0] + side * 0.024 * s, center[1] - 0.103 * s, center[2] + 0.024 * s], rx: 0.0045 * s, ry: Some(0.0065 * s), profile: CrossSectionKind::Ellipse, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                    BoneStation { pos: [center[0] + side * 0.036 * s, center[1] - 0.111 * s, center[2] + 0.032 * s], rx: 0.0060 * s, ry: Some(0.0080 * s), profile: CrossSectionKind::Ellipse, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                    BoneStation { pos: [center[0] + side * 0.050 * s, center[1] - 0.108 * s, center[2] + 0.031 * s], rx: 0.0058 * s, ry: Some(0.0076 * s), profile: CrossSectionKind::Ellipse, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                    BoneStation { pos: [center[0] + side * 0.062 * s, center[1] - 0.097 * s, center[2] + 0.025 * s], rx: 0.0042 * s, ry: Some(0.0060 * s), profile: CrossSectionKind::Ellipse, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                ];
                build_bone_tube(acc, &upper, 6, 360.0, 0.0, 0.0, true, true, 0.002 * s, 0.002 * s, [0.0, 0.0, 1.0], false)?;

                // Subtle lower lid rim cradling the sclera
                let lower = vec![
                    BoneStation { pos: [center[0] + side * 0.026 * s, center[1] - 0.101 * s, center[2] + 0.017 * s], rx: 0.0032 * s, ry: Some(0.0050 * s), profile: CrossSectionKind::Ellipse, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                    BoneStation { pos: [center[0] + side * 0.043 * s, center[1] - 0.107 * s, center[2] + 0.012 * s], rx: 0.0042 * s, ry: Some(0.0060 * s), profile: CrossSectionKind::Ellipse, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                    BoneStation { pos: [center[0] + side * 0.060 * s, center[1] - 0.095 * s, center[2] + 0.018 * s], rx: 0.0030 * s, ry: Some(0.0048 * s), profile: CrossSectionKind::Ellipse, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                ];
                build_bone_tube(acc, &lower, 6, 360.0, 0.0, 0.0, true, true, 0.002 * s, 0.002 * s, [0.0, 0.0, -1.0], false)?;
            }
        }
        HeadPartKind::EyeSclera => {
            for &side in &[-1.0f32, 1.0f32] {
                acc.add_ellipsoid(
                    [center[0] + side * 0.043 * s, center[1] - 0.092 * s, center[2] + 0.022 * s],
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
                    [center[0] + side * 0.042 * s, center[1] - 0.103 * s, center[2] + 0.022 * s],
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
                    BoneStation { pos: [center[0] + side * 0.015 * s, center[1] - 0.118 * s, center[2] + 0.041 * s], rx: 0.0085 * s, ry: Some(0.0105 * s), profile: CrossSectionKind::SquareBevel, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                    BoneStation { pos: [center[0] + side * 0.046 * s, center[1] - 0.115 * s, center[2] + 0.049 * s], rx: 0.0105 * s, ry: Some(0.0115 * s), profile: CrossSectionKind::SquareBevel, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                    BoneStation { pos: [center[0] + side * 0.077 * s, center[1] - 0.096 * s, center[2] + 0.045 * s], rx: 0.0065 * s, ry: Some(0.0075 * s), profile: CrossSectionKind::SquareBevel, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                ];
                build_bone_tube(acc, &st, 6, 360.0, 0.0, 0.0, true, true, 0.004 * s, 0.004 * s, [0.0, 0.0, 1.0], flat_shaded)?;
            }
        }
        HeadPartKind::HairBangs => {
            // Phase 31: 9 lush chunky WoW-style layered sweeping hair locks framing crown, forehead, temples & cheeks!
            let lock_specs: [([f32; 3], [f32; 3], [f32; 3], f32); 9] = [
                // Center-left & center-right sweeping forehead fringe
                ([-0.008, -0.040, 0.140], [-0.025, -0.118, 0.095], [-0.048, -0.124, 0.044], 0.038),
                ([0.026, -0.040, 0.138], [0.046, -0.116, 0.092], [0.070, -0.108, 0.040], 0.036),
                ([0.002, -0.025, 0.148], [0.015, -0.108, 0.108], [0.028, -0.122, 0.056], 0.030),
                // Swept temple locks framing eyes
                ([-0.044, -0.045, 0.132], [-0.076, -0.104, 0.082], [-0.096, -0.084, 0.018], 0.034),
                ([0.052, -0.042, 0.130], [0.088, -0.096, 0.078], [0.104, -0.070, 0.012], 0.034),
                // Lush sideburn / cheek framing locks descending past ears
                ([-0.062, -0.018, 0.118], [-0.104, -0.068, 0.060], [-0.110, -0.042, -0.028], 0.032),
                ([0.062, -0.018, 0.118], [0.104, -0.068, 0.060], [0.110, -0.042, -0.028], 0.032),
                // Upper-back side sweep locks (bridges hair cleanly into hood/collar!)
                ([-0.056, 0.038, 0.115], [-0.108, 0.020, 0.042], [-0.102, 0.028, -0.058], 0.036),
                ([0.056, 0.038, 0.115], [0.108, 0.020, 0.042], [0.102, 0.028, -0.058], 0.036),
            ];
            for (p0, p1, p2, r) in lock_specs {
                let st = vec![
                    BoneStation { pos: add3(center, mul3(p0, s)), rx: r * s, ry: Some(r * 0.68 * s), profile: CrossSectionKind::Shield, twist_deg: 0.0, front_ridge: r * 0.22 * s, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.25 },
                    BoneStation { pos: add3(center, mul3(p1, s)), rx: r * 0.90 * s, ry: Some(r * 0.56 * s), profile: CrossSectionKind::Shield, twist_deg: 0.0, front_ridge: r * 0.20 * s, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.25 },
                    BoneStation { pos: add3(center, mul3(p2, s)), rx: r * 0.26 * s, ry: Some(r * 0.22 * s), profile: CrossSectionKind::Diamond, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                ];
                build_bone_tube(acc, &st, 6, 360.0, 0.0, 0.0, true, true, 0.0, 0.022 * s, [0.0, -1.0, 0.0], flat_shaded)?;
            }
        }
        HeadPartKind::BeardShort => {
            let st = vec![
                BoneStation { pos: add3(center, [0.0, -0.032 * s, -0.155 * s]), rx: 0.056 * s, ry: Some(0.055 * s), profile: CrossSectionKind::Shield, twist_deg: 0.0, front_ridge: 0.012 * s, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.4 },
                BoneStation { pos: add3(center, [0.0, -0.022 * s, -0.095 * s]), rx: 0.094 * s, ry: Some(0.088 * s), profile: CrossSectionKind::Shield, twist_deg: 0.0, front_ridge: 0.010 * s, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.5 },
            ];
            build_bone_tube(acc, &st, 8, 210.0, 0.0, 0.014 * s, true, true, 0.0, 0.0, [0.0, -1.0, 0.0], flat_shaded)?;
        }
        HeadPartKind::BeardFull => {
            // Sculpted contoured heroic jawline beard + drooping mustache!
            let beard = vec![
                BoneStation { pos: add3(center, [0.0, -0.048 * s, -0.185 * s]), rx: 0.032 * s, ry: Some(0.042 * s), profile: CrossSectionKind::Shield, twist_deg: 0.0, front_ridge: 0.018 * s, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.45 },
                BoneStation { pos: add3(center, [0.0, -0.036 * s, -0.132 * s]), rx: 0.072 * s, ry: Some(0.076 * s), profile: CrossSectionKind::Shield, twist_deg: 0.0, front_ridge: 0.016 * s, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.45 },
                BoneStation { pos: add3(center, [0.0, -0.022 * s, -0.078 * s]), rx: 0.100 * s, ry: Some(0.094 * s), profile: CrossSectionKind::Shield, twist_deg: 0.0, front_ridge: 0.008 * s, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.50 },
            ];
            build_bone_tube(acc, &beard, 10, 220.0, 0.0, 0.016 * s, true, true, 0.0, 0.0, [0.0, -1.0, 0.0], flat_shaded)?;
            for &side in &[-1.0f32, 1.0f32] {
                let stache = vec![
                    BoneStation { pos: add3(center, [side * 0.006 * s, -0.118 * s, -0.046 * s]), rx: 0.011 * s, ry: Some(0.012 * s), profile: CrossSectionKind::Ellipse, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                    BoneStation { pos: add3(center, [side * 0.036 * s, -0.110 * s, -0.056 * s]), rx: 0.012 * s, ry: Some(0.012 * s), profile: CrossSectionKind::Ellipse, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                    BoneStation { pos: add3(center, [side * 0.058 * s, -0.094 * s, -0.080 * s]), rx: 0.008 * s, ry: Some(0.009 * s), profile: CrossSectionKind::Ellipse, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                ];
                build_bone_tube(acc, &stache, 6, 360.0, 0.0, 0.0, true, true, 0.003 * s, 0.006 * s, [0.0, -1.0, 0.0], flat_shaded)?;
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// 3. SculptedHand — Real Articulated 5-Finger Stylized Hands & Gauntlets!
// ---------------------------------------------------------------------------

fn build_sculpted_hand(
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
        BoneStation { pos: wrist, rx: (if bony { 0.024 } else { 0.036 }) * bulk, ry: Some((if bony { 0.018 } else { 0.026 }) * bulk), profile: CrossSectionKind::SquareBevel, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
        BoneStation { pos: add3(wrist, mul3(fwd, 0.045 * bulk)), rx: (if bony { 0.034 } else { 0.046 }) * bulk, ry: Some((if bony { 0.018 } else { 0.024 }) * bulk), profile: CrossSectionKind::SquareBevel, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
        BoneStation { pos: p_knuckle, rx: (if bony { 0.036 } else { 0.048 }) * bulk, ry: Some((if bony { 0.016 } else { 0.022 }) * bulk), profile: CrossSectionKind::SquareBevel, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
    ];
    build_bone_tube(acc, &palm_st, 6, 360.0, 0.0, 0.0, true, true, 0.008 * bulk, 0.006 * bulk, back, true)?;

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
        let f_r = (if bony { 0.0065 } else if beast { 0.012 } else { 0.010 }) * bulk;
        let k0 = add3(p_knuckle, mul3(side, f_off));
        // Proximal phalanx angles slightly inward (-back)
        let d1 = norm3(sub3(fwd, mul3(back, curl * 0.45)));
        let k1 = add3(k0, mul3(d1, f_len * 0.52));
        // Distal phalanx curls cleanly around grip!
        let d2 = norm3(sub3(mul3(fwd, (1.0 - curl * 0.75).max(-0.6)), mul3(back, 0.6 + curl * 0.6)));
        let k2 = add3(k1, mul3(d2, f_len * 0.52));
        let f_st = vec![
            BoneStation { pos: k0, rx: f_r, ry: Some(f_r), profile: CrossSectionKind::SquareBevel, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
            BoneStation { pos: k1, rx: f_r * 0.90, ry: Some(f_r * 0.90), profile: CrossSectionKind::SquareBevel, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
            BoneStation { pos: k2, rx: f_r * (if beast { 0.30 } else { 0.72 }), ry: Some(f_r * (if beast { 0.30 } else { 0.72 })), profile: CrossSectionKind::SquareBevel, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
        ];
        build_bone_tube(acc, &f_st, 5, 360.0, 0.0, 0.0, true, true, 0.0, if beast { 0.026 * bulk } else { 0.005 * bulk }, back, true)?;
    }

    // 3. Opposable articulated thumb!
    let t0 = add3(add3(wrist, mul3(fwd, 0.032 * bulk)), mul3(side, 0.036 * bulk));
    let t1 = add3(t0, add3(mul3(fwd, 0.034 * bulk), add3(mul3(side, 0.028 * bulk), mul3(back, -0.022 * bulk))));
    let t2 = add3(t1, add3(mul3(fwd, 0.028 * bulk), add3(mul3(side, (if curl > 0.8 { -0.024 } else { 0.012 }) * bulk), mul3(back, -0.026 * bulk))));
    let t_r = (if bony { 0.008 } else { 0.0125 }) * bulk;
    let th_st = vec![
        BoneStation { pos: t0, rx: t_r, ry: Some(t_r), profile: CrossSectionKind::SquareBevel, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
        BoneStation { pos: t1, rx: t_r * 0.92, ry: Some(t_r * 0.92), profile: CrossSectionKind::SquareBevel, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
        BoneStation { pos: t2, rx: t_r * 0.72, ry: Some(t_r * 0.72), profile: CrossSectionKind::SquareBevel, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
    ];
    build_bone_tube(acc, &th_st, 5, 360.0, 0.0, 0.0, true, true, 0.0, 0.006 * bulk, back, true)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// 4. SculptedBoot — Grounded Outward-Turned Stylized Boots & Claws!
// ---------------------------------------------------------------------------

fn build_sculpted_boot(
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
            let heel_c = add3([ankle[0], ankle[1], z0 + h_instep * 0.52], mul3(fwd, len_back));
            let arch_c = add3([ankle[0], ankle[1], z0 + h_instep * 0.58], mul3(fwd, 0.015 * s));
            let ball_c = add3([ankle[0], ankle[1], z0 + h_toe * 0.62], mul3(fwd, len_mid));
            let toe_c = add3([ankle[0], ankle[1], z0 + h_toe * 0.45], mul3(fwd, len_toe));

            let st = vec![
                BoneStation { pos: heel_c, rx: w_heel, ry: Some(h_instep * 0.52), profile: CrossSectionKind::SquareBevel, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.55 },
                BoneStation { pos: arch_c, rx: w_heel * 1.06, ry: Some(h_instep * 0.62), profile: CrossSectionKind::SquareBevel, twist_deg: 0.0, front_ridge: 0.014 * s, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.62 },
                BoneStation { pos: ball_c, rx: w_ball, ry: Some(h_toe * 0.64), profile: CrossSectionKind::SquareBevel, twist_deg: 0.0, front_ridge: 0.016 * s, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.68 },
                BoneStation { pos: toe_c, rx: w_toe, ry: Some(h_toe * 0.44), profile: CrossSectionKind::SquareBevel, twist_deg: 0.0, front_ridge: 0.012 * s, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.72 },
            ];
            build_bone_tube(acc, &st, 8, 360.0, 0.0, 0.0, true, true, 0.012 * s, 0.025 * s, [0.0, 0.0, 1.0], true)?;

            // Ankle collar cuff rising to meet greave
            let cuff = vec![
                BoneStation { pos: [ankle[0], ankle[1], z0 + h_instep * 0.72], rx: w_heel * 0.98, ry: Some(w_heel * 1.05), profile: CrossSectionKind::OctagonBevel, twist_deg: 0.0, front_ridge: 0.016 * s, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                BoneStation { pos: [ankle[0], ankle[1], az + 0.055 * s], rx: w_heel * 1.12, ry: Some(w_heel * 1.15), profile: CrossSectionKind::OctagonBevel, twist_deg: 0.0, front_ridge: 0.020 * s, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
            ];
            build_bone_tube(acc, &cuff, 8, 360.0, 0.0, 0.0, true, true, 0.0, 0.0, fwd, true)?;
        }
        BootStyle::SkeletalFoot => {
            // Bony heel calcaneus + 3 splayed bony metatarsal/toe rays!
            let heel = vec![
                BoneStation { pos: add3([ankle[0], ankle[1], 0.025 * s], mul3(fwd, -0.055 * s)), rx: 0.026 * s, ry: Some(0.024 * s), profile: CrossSectionKind::BoneCondyle, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                BoneStation { pos: add3([ankle[0], ankle[1], 0.036 * s], mul3(fwd, 0.045 * s)), rx: 0.034 * s, ry: Some(0.026 * s), profile: CrossSectionKind::BoneCondyle, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
            ];
            build_bone_tube(acc, &heel, 6, 360.0, 0.0, 0.0, true, true, 0.01 * s, 0.01 * s, [0.0, 0.0, 1.0], true)?;
            for (lat, len) in [(-0.024f32, 0.145f32), (0.0, 0.165), (0.024, 0.140)] {
                let p0 = add3(add3([ankle[0], ankle[1], 0.030 * s], mul3(fwd, 0.030 * s)), mul3(right, lat * 0.65 * s));
                let p1 = add3(add3([ankle[0], ankle[1], 0.018 * s], mul3(fwd, len * s)), mul3(right, lat * 1.15 * s));
                let toe = vec![
                    BoneStation { pos: p0, rx: 0.011 * s, ry: Some(0.010 * s), profile: CrossSectionKind::Ellipse, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                    BoneStation { pos: p1, rx: 0.008 * s, ry: Some(0.008 * s), profile: CrossSectionKind::Ellipse, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                ];
                build_bone_tube(acc, &toe, 5, 360.0, 0.0, 0.0, true, true, 0.0, 0.014 * s, [0.0, 0.0, 1.0], true)?;
            }
        }
        BootStyle::BeastPaw => {
            // Heavy muscular beast paw pad + 3 forward clawed digits!
            let pad = vec![
                BoneStation { pos: add3([ankle[0], ankle[1], 0.042 * s], mul3(fwd, -0.05 * s)), rx: 0.056 * s, ry: Some(0.042 * s), profile: CrossSectionKind::Ellipse, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.5 },
                BoneStation { pos: add3([ankle[0], ankle[1], 0.036 * s], mul3(fwd, 0.085 * s)), rx: 0.068 * s, ry: Some(0.036 * s), profile: CrossSectionKind::Ellipse, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.6 },
            ];
            build_bone_tube(acc, &pad, 7, 360.0, 0.0, 0.0, true, true, 0.015 * s, 0.015 * s, [0.0, 0.0, 1.0], true)?;
            for (lat, len) in [(-0.042f32, 0.165f32), (0.0, 0.185), (0.042, 0.165)] {
                let p0 = add3(add3([ankle[0], ankle[1], 0.032 * s], mul3(fwd, 0.075 * s)), mul3(right, lat * 0.8 * s));
                let p1 = add3(add3([ankle[0], ankle[1], 0.018 * s], mul3(fwd, len * s)), mul3(right, lat * 1.15 * s));
                let toe = vec![
                    BoneStation { pos: p0, rx: 0.020 * s, ry: Some(0.018 * s), profile: CrossSectionKind::Diamond, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                    BoneStation { pos: p1, rx: 0.010 * s, ry: Some(0.010 * s), profile: CrossSectionKind::Diamond, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                ];
                build_bone_tube(acc, &toe, 5, 360.0, 0.0, 0.0, true, true, 0.0, 0.032 * s, [0.0, 0.0, 1.0], true)?;
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// 5. SculptedSkull & SculptedSkeletonTorso (Razor-Crisp Faceted Skeleton!)
// ---------------------------------------------------------------------------

fn build_sculpted_skull(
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
                (0.008, 0.106, 0.108, 0.114), // 3: lower eye socket rim
                (0.032, 0.102, 0.102, 0.126), // 4: deep eye sockets
                (0.056, 0.112, 0.120, 0.130), // 5: sharp bony brow ridge!
                (0.084, 0.114, 0.116, 0.132), // 6: forehead
                (0.112, 0.106, 0.106, 0.124), // 7: upper vault
                (0.136, 0.088, 0.088, 0.104), // 8: cranium top
                (0.154, 0.058, 0.058, 0.068), // 9: crown
                (0.164, 0.025, 0.025, 0.030), // 10: apex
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
                    acc.quad(grid[r][c], grid[r][cn], grid[r + 1][cn], grid[r + 1][c], [[u0, v0], [u1, v0], [u1, v1], [u0, v1]], FaceShading::Flat);
                }
            }
            let tc = acc.v([center[0], center[1] + 0.015 * s, center[2] + 0.170 * s]);
            let bc = acc.v([center[0], center[1] + 0.010 * s, center[2] - 0.072 * s]);
            for c in 0..u_segs {
                let cn = (c + 1) % u_segs;
                acc.tri(tc, grid[nr - 1][c], grid[nr - 1][cn], [[0.5, 0.0], [0.5, 0.02], [0.5, 0.02]], FaceShading::Flat);
                acc.tri(bc, grid[0][cn], grid[0][c], [[0.5, 1.0], [0.5, 0.98], [0.5, 0.98]], FaceShading::Flat);
            }
            // 2. Articulated Grinning Mandible Jawbone (clean U-arch!)
            let jaw_pts = vec![
                BoneStation { pos: add3(center, [-0.074 * s, -0.010 * s, -0.025 * s]), rx: 0.018 * s, ry: Some(0.022 * s), profile: CrossSectionKind::SquareBevel, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                BoneStation { pos: add3(center, [-0.056 * s, -0.068 * s, -0.104 * s]), rx: 0.020 * s, ry: Some(0.022 * s), profile: CrossSectionKind::SquareBevel, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                BoneStation { pos: add3(center, [0.0, -0.095 * s, -0.114 * s]), rx: 0.022 * s, ry: Some(0.026 * s), profile: CrossSectionKind::SquareBevel, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                BoneStation { pos: add3(center, [0.056 * s, -0.068 * s, -0.104 * s]), rx: 0.020 * s, ry: Some(0.022 * s), profile: CrossSectionKind::SquareBevel, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                BoneStation { pos: add3(center, [0.074 * s, -0.010 * s, -0.025 * s]), rx: 0.018 * s, ry: Some(0.022 * s), profile: CrossSectionKind::SquareBevel, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
            ];
            build_bone_tube(acc, &jaw_pts, 6, 360.0, 0.0, 0.0, true, true, 0.0, 0.0, [0.0, 0.0, 1.0], true)?;
        }
        SkullPartKind::DarkSockets => {
            // Pitch-black recessed hollow eye sockets + dark nasal triangle + mouth shadow!
            for &side in &[-1.0f32, 1.0f32] {
                acc.add_ellipsoid(
                    [center[0] + side * 0.046 * s, center[1] - 0.076 * s, center[2] + 0.028 * s],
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
                    [center[0] + x * 0.92, center[1] + y_arch + 0.004 * s, center[2] - 0.095 * s],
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

fn build_sculpted_skeleton_torso(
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
            BoneStation { pos: [0.0, y, z], rx: r, ry: Some(r * 1.10), profile: CrossSectionKind::BoneCondyle, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.018 * s, side_ridge: 0.010 * s, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 }
        })
        .collect();
    build_bone_tube(acc, &spine, 7, 360.0, 0.0, 0.0, true, true, 0.01 * s, 0.01 * s, [0.0, -1.0, 0.0], true)?;

    // 2. Sculpted Faceted Sternum Breastbone
    let sternum = vec![
        BoneStation { pos: [0.0, -0.105 * s, hips_z + 0.28 * s], rx: 0.022 * s, ry: Some(0.014 * s), profile: CrossSectionKind::Diamond, twist_deg: 0.0, front_ridge: 0.008 * s, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
        BoneStation { pos: [0.0, -0.118 * s, hips_z + 0.44 * s], rx: 0.036 * s, ry: Some(0.016 * s), profile: CrossSectionKind::SquareBevel, twist_deg: 0.0, front_ridge: 0.010 * s, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
        BoneStation { pos: [0.0, -0.102 * s, hips_z + 0.57 * s], rx: 0.048 * s, ry: Some(0.018 * s), profile: CrossSectionKind::SquareBevel, twist_deg: 0.0, front_ridge: 0.010 * s, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
    ];
    build_bone_tube(acc, &sternum, 6, 360.0, 0.0, 0.0, true, true, 0.02 * s, 0.01 * s, [0.0, -1.0, 0.0], true)?;

    // 3. Curved Clavicles & 5 Clean Pairs of Arched Costal Ribs (razor-crisp gaps between EVERY rib!)
    for &side in &[-1.0f32, 1.0f32] {
        let clav = vec![
            BoneStation { pos: [side * 0.03 * s, -0.102 * s, hips_z + 0.565 * s], rx: 0.016 * s, ry: Some(0.015 * s), profile: CrossSectionKind::BoneCondyle, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
            BoneStation { pos: [side * 0.14 * s, -0.068 * s, hips_z + 0.585 * s], rx: 0.015 * s, ry: Some(0.014 * s), profile: CrossSectionKind::Ellipse, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
            BoneStation { pos: [side * 0.275 * s, 0.005 * s, hips_z + 0.545 * s], rx: 0.024 * s, ry: Some(0.022 * s), profile: CrossSectionKind::BoneCondyle, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
        ];
        build_bone_tube(acc, &clav, 6, 360.0, 0.0, 0.0, true, true, 0.0, 0.0, [0.0, 0.0, 1.0], true)?;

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
                BoneStation { pos: [side * 0.025 * s, 0.068 * s, rz + 0.018 * s], rx: 0.013 * s, ry: Some(0.017 * s), profile: CrossSectionKind::SquareBevel, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                BoneStation { pos: [side * rx * 0.80 * s, 0.048 * s, rz + 0.012 * s], rx: 0.012 * s, ry: Some(0.017 * s), profile: CrossSectionKind::SquareBevel, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                BoneStation { pos: [side * rx * s, -ry * 0.24 * s, rz], rx: 0.012 * s, ry: Some(0.018 * s), profile: CrossSectionKind::SquareBevel, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                BoneStation { pos: [side * rx * 0.66 * s, -ry * s, rz - 0.014 * s], rx: 0.012 * s, ry: Some(0.016 * s), profile: CrossSectionKind::SquareBevel, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
            ];
            if attached {
                pts.push(BoneStation { pos: [side * 0.022 * s, -ry * 0.90 * s, rz - 0.018 * s], rx: 0.011 * s, ry: Some(0.014 * s), profile: CrossSectionKind::SquareBevel, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 });
            }
            build_bone_tube(acc, &pts, 5, 360.0, 0.0, 0.0, true, true, 0.0, 0.008 * s, [0.0, 0.0, 1.0], true)?;
        }

        // Winged Iliac Pelvis Crests!
        let ilium = vec![
            BoneStation { pos: [side * 0.03 * s, 0.04 * s, hips_z - 0.04 * s], rx: 0.036 * s, ry: Some(0.028 * s), profile: CrossSectionKind::SquareBevel, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
            BoneStation { pos: [side * 0.145 * s, 0.01 * s, hips_z + 0.04 * s], rx: 0.068 * s, ry: Some(0.034 * s), profile: CrossSectionKind::Shield, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
            BoneStation { pos: [side * 0.135 * s, -0.02 * s, hips_z - 0.06 * s], rx: 0.044 * s, ry: Some(0.030 * s), profile: CrossSectionKind::BoneCondyle, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
        ];
        build_bone_tube(acc, &ilium, 6, 360.0, 0.0, 0.0, true, true, 0.0, 0.0, [0.0, -1.0, 0.0], true)?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// 6. SculptedGnollHead — Chiseled Stylized Hyena Warrior Head!
// ---------------------------------------------------------------------------

fn build_sculpted_gnoll_head(
    acc: &mut MeshAcc,
    center: [f32; 3],
    s: f32,
    part: GnollHeadPartKind,
) -> Result<(), ModelError> {
    match part {
        GnollHeadPartKind::FurHead => {
            // 1. Angular chiseled canine skull + tapered snout (clean BoneTube along -Y!)
            let head_st = vec![
                BoneStation { pos: add3(center, [0.0, 0.12 * s, 0.02 * s]), rx: 0.095 * s, ry: Some(0.085 * s), profile: CrossSectionKind::OctagonBevel, twist_deg: 0.0, front_ridge: 0.025 * s, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                BoneStation { pos: add3(center, [0.0, 0.01 * s, 0.03 * s]), rx: 0.135 * s, ry: Some(0.118 * s), profile: CrossSectionKind::OctagonBevel, twist_deg: 0.0, front_ridge: 0.028 * s, back_ridge: 0.0, side_ridge: 0.025 * s, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                BoneStation { pos: add3(center, [0.0, -0.09 * s, 0.02 * s]), rx: 0.105 * s, ry: Some(0.088 * s), profile: CrossSectionKind::SquareBevel, twist_deg: 0.0, front_ridge: 0.024 * s, back_ridge: 0.0, side_ridge: 0.018 * s, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.25 },
                BoneStation { pos: add3(center, [0.0, -0.21 * s, 0.005 * s]), rx: 0.068 * s, ry: Some(0.056 * s), profile: CrossSectionKind::SquareBevel, twist_deg: 0.0, front_ridge: 0.018 * s, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.35 },
                BoneStation { pos: add3(center, [0.0, -0.285 * s, -0.002 * s]), rx: 0.048 * s, ry: Some(0.040 * s), profile: CrossSectionKind::SquareBevel, twist_deg: 0.0, front_ridge: 0.010 * s, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.35 },
            ];
            build_bone_tube(acc, &head_st, 8, 360.0, 0.0, 0.0, true, true, 0.02 * s, 0.012 * s, [0.0, 0.0, 1.0], true)?;

            // 2. Open snarling lower jaw angled downward!
            let jaw_st = vec![
                BoneStation { pos: add3(center, [0.0, -0.04 * s, -0.055 * s]), rx: 0.072 * s, ry: Some(0.042 * s), profile: CrossSectionKind::SquareBevel, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                BoneStation { pos: add3(center, [0.0, -0.15 * s, -0.105 * s]), rx: 0.056 * s, ry: Some(0.032 * s), profile: CrossSectionKind::SquareBevel, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                BoneStation { pos: add3(center, [0.0, -0.245 * s, -0.135 * s]), rx: 0.038 * s, ry: Some(0.024 * s), profile: CrossSectionKind::SquareBevel, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
            ];
            build_bone_tube(acc, &jaw_st, 6, 360.0, 0.0, 0.0, true, true, 0.0, 0.014 * s, [0.0, 0.0, 1.0], true)?;

            // 3. Fierce Angled Brow Plates + Tall Swept Notched Hyena Ears + Swept Cheek-Fur Tufts!
            for &side in &[-1.0f32, 1.0f32] {
                let brow = vec![
                    BoneStation { pos: add3(center, [side * 0.022 * s, -0.105 * s, 0.068 * s]), rx: 0.018 * s, ry: Some(0.016 * s), profile: CrossSectionKind::SquareBevel, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                    BoneStation { pos: add3(center, [side * 0.095 * s, -0.072 * s, 0.088 * s]), rx: 0.022 * s, ry: Some(0.018 * s), profile: CrossSectionKind::SquareBevel, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                ];
                build_bone_tube(acc, &brow, 5, 360.0, 0.0, 0.0, true, true, 0.008 * s, 0.01 * s, [0.0, 0.0, 1.0], true)?;

                // Tall pointed swept hyena ears!
                let ear = vec![
                    BoneStation { pos: add3(center, [side * 0.082 * s, 0.015 * s, 0.095 * s]), rx: 0.044 * s, ry: Some(0.024 * s), profile: CrossSectionKind::Diamond, twist_deg: side * -22.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                    BoneStation { pos: add3(center, [side * 0.145 * s, 0.062 * s, 0.225 * s]), rx: 0.032 * s, ry: Some(0.014 * s), profile: CrossSectionKind::Diamond, twist_deg: side * -22.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                    BoneStation { pos: add3(center, [side * 0.175 * s, 0.095 * s, 0.305 * s]), rx: 0.010 * s, ry: Some(0.006 * s), profile: CrossSectionKind::Diamond, twist_deg: side * -22.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                ];
                build_bone_tube(acc, &ear, 4, 360.0, 0.0, 0.0, true, true, 0.0, 0.028 * s, [0.0, -1.0, 0.0], true)?;

                // Jagged swept cheek fur tufts!
                let cheek = vec![
                    BoneStation { pos: add3(center, [side * 0.105 * s, -0.01 * s, -0.015 * s]), rx: 0.038 * s, ry: Some(0.028 * s), profile: CrossSectionKind::Diamond, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                    BoneStation { pos: add3(center, [side * 0.185 * s, 0.045 * s, -0.045 * s]), rx: 0.012 * s, ry: Some(0.010 * s), profile: CrossSectionKind::Diamond, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                ];
                build_bone_tube(acc, &cheek, 4, 360.0, 0.0, 0.0, true, true, 0.0, 0.032 * s, [0.0, 0.0, 1.0], true)?;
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
                        BoneStation { pos: add3(center, [side * x * s, y * s, z0 * s]), rx: r * s, ry: Some(r * s), profile: CrossSectionKind::Diamond, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                        BoneStation { pos: add3(center, [side * x * s, y * s, z1 * s]), rx: r * 0.25 * s, ry: Some(r * 0.25 * s), profile: CrossSectionKind::Diamond, twist_deg: 0.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                    ];
                    build_bone_tube(acc, &f_st, 4, 360.0, 0.0, 0.0, true, true, 0.0, 0.014 * s, [0.0, -1.0, 0.0], true)?;
                }
            }
        }
        GnollHeadPartKind::InnerEars => {
            for &side in &[-1.0f32, 1.0f32] {
                let ear = vec![
                    BoneStation { pos: add3(center, [side * 0.088 * s, 0.004 * s, 0.110 * s]), rx: 0.026 * s, ry: Some(0.010 * s), profile: CrossSectionKind::Diamond, twist_deg: side * -22.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                    BoneStation { pos: add3(center, [side * 0.142 * s, 0.048 * s, 0.220 * s]), rx: 0.016 * s, ry: Some(0.006 * s), profile: CrossSectionKind::Diamond, twist_deg: side * -22.0, front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                ];
                build_bone_tube(acc, &ear, 4, 360.0, 0.0, 0.0, true, true, 0.0, 0.018 * s, [0.0, -1.0, 0.0], true)?;
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// 7. Phase 31: 3D Rolled Armor Trim Moldings & Forged Rivet Lines!
// ---------------------------------------------------------------------------

fn build_rolled_trim(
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

    for i in 1..n {
        let cur_t = tangents[i];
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
        for i in 0..n {
            twist_per_ring[i] = -err_ang * (i as f32 / n as f32);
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
            let wp = add3(
                points[i],
                add3(mul3(rr, ux * r), mul3(ff, uy * r)),
            );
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
            acc.tri(c0, ring_ids[0][c], ring_ids[0][cn], [[0.5, 0.0], [0.2, 0.05], [0.8, 0.05]], FaceShading::Smooth);
            acc.tri(ce, ring_ids[n - 1][cn], ring_ids[n - 1][c], [[0.5, 1.0], [0.8, 0.95], [0.2, 0.95]], FaceShading::Smooth);
        }
    }
    Ok(())
}

fn build_rivet_line(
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

// ---------------------------------------------------------------------------
// Public Entry Point
// ---------------------------------------------------------------------------

pub fn build_sculpt_mesh(opts: &SculptMeshOptions) -> Result<PolyMesh, ModelError> {
    let mut acc = MeshAcc::new();
    match &opts.spec {
        SculptMeshSpec::BoneTube {
            stations,
            sides,
            arc_deg,
            arc_center_deg,
            thickness,
            cap_start,
            cap_end,
            start_point_offset,
            end_point_offset,
            forward_hint,
            flat_shaded,
        } => {
            build_bone_tube(
                &mut acc,
                stations,
                *sides,
                *arc_deg,
                *arc_center_deg,
                *thickness,
                *cap_start,
                *cap_end,
                *start_point_offset,
                *end_point_offset,
                *forward_hint,
                *flat_shaded,
            )?;
        }
        SculptMeshSpec::SculptedHead {
            center,
            scale,
            part,
            jaw_width,
            brow_intensity,
            flat_shaded,
        } => {
            build_sculpted_head(&mut acc, *center, *scale, *part, *jaw_width, *brow_intensity, *flat_shaded)?;
        }
        SculptMeshSpec::SculptedHand {
            wrist,
            palm_dir,
            thumb_dir,
            scale,
            pose,
            armored,
        } => {
            build_sculpted_hand(&mut acc, *wrist, *palm_dir, *thumb_dir, *scale, *pose, *armored)?;
        }
        SculptMeshSpec::SculptedBoot {
            ankle,
            toe_yaw_deg,
            scale,
            style,
        } => {
            build_sculpted_boot(&mut acc, *ankle, *toe_yaw_deg, *scale, *style)?;
        }
        SculptMeshSpec::SculptedSkull { center, scale, part } => {
            build_sculpted_skull(&mut acc, *center, *scale, *part)?;
        }
        SculptMeshSpec::SculptedSkeletonTorso { hips_z, scale } => {
            build_sculpted_skeleton_torso(&mut acc, *hips_z, *scale)?;
        }
        SculptMeshSpec::SculptedGnollHead { center, scale, part } => {
            build_sculpted_gnoll_head(&mut acc, *center, *scale, *part)?;
        }
        SculptMeshSpec::RolledTrim {
            points,
            radius,
            closed,
            sides,
            flat_shaded,
        } => {
            build_rolled_trim(&mut acc, points, *radius, *closed, *sides, *flat_shaded)?;
        }
        SculptMeshSpec::RivetLine {
            points,
            count,
            radius,
        } => {
            build_rivet_line(&mut acc, points, *count, *radius)?;
        }
    }

    if opts.subdiv_levels > 0 {
        subdivide_creased_triangles(
            &mut acc.positions,
            &mut acc.tris,
            opts.subdiv_levels,
            opts.crease_deg,
        );
    }
    if opts.mirror_x {
        acc.append_mirrored_x();
    }
    acc.into_polymesh(opts.material, opts.crease_deg)
}
