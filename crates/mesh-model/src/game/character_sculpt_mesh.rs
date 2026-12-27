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
use std::collections::{BTreeMap, BTreeSet};
use std::f32::consts::{PI, TAU};

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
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

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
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

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum HandPose {
    #[default]
    OpenRelaxed,
    WeaponGrip,
    Fist,
    ClawedBeast,
    SkeletalBony,
}

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum BootStyle {
    #[default]
    ArmoredSabaton,
    WizardLeather,
    SkeletalFoot,
    BeastPaw,
}

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum SkullPartKind {
    #[default]
    CraniumAndJaw,
    DarkSockets,
    TeethRow,
}

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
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
            self.tri(
                top,
                rings[0][iu],
                rings[0][inx],
                [[0.5, 0.0], [u0, 0.1], [u1, 0.1]],
                sh,
            );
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
            self.tri(
                bot,
                rings[last][inx],
                rings[last][iu],
                [[0.5, 1.0], [u1, 0.9], [u0, 0.9]],
                sh,
            );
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
            let uvs = [
                frontal_uv(self.positions[a]),
                frontal_uv(self.positions[b]),
                frontal_uv(self.positions[c]),
            ];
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
            let uvs = [
                frontal_uv(self.positions[a]),
                frontal_uv(self.positions[b]),
                frontal_uv(self.positions[c]),
            ];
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

        let mut dir_edges = BTreeSet::<(usize, usize)>::new();
        let mut face_normals: Vec<[f32; 3]> = Vec::with_capacity(self.tris.len());
        let mut edge_to_faces: BTreeMap<(u64, u64), Vec<usize>> = BTreeMap::new();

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

        let mut used_v = BTreeSet::<VertexId>::new();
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
            if let Some(adj) = edge_to_faces.get(&key)
                && adj.len() == 2
                && dot3(face_normals[adj[0]], face_normals[adj[1]]) < cos_thresh
            {
                edge.crease = 1.0;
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
type SculptTri = ([usize; 3], [[f32; 2]; 3], FaceShading);

pub(crate) fn subdivide_creased_triangles(
    positions: &mut Vec<[f32; 3]>,
    tris: &mut Vec<SculptTri>,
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
        let mut edge_tris: BTreeMap<(usize, usize), Vec<(usize, usize)>> = BTreeMap::new();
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
        let mut edge_mid_idx: BTreeMap<(usize, usize), usize> = BTreeMap::new();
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
        let mid_uv =
            |a: [f32; 2], b: [f32; 2]| -> [f32; 2] { [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1])] };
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

#[allow(clippy::too_many_arguments)]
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

#[path = "character_sculpt_heads.rs"]
mod heads;
#[path = "character_sculpt_parts.rs"]
mod parts;
use heads::*;
use parts::*;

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
            build_sculpted_head(
                &mut acc,
                *center,
                *scale,
                *part,
                *jaw_width,
                *brow_intensity,
                *flat_shaded,
            )?;
        }
        SculptMeshSpec::SculptedHand {
            wrist,
            palm_dir,
            thumb_dir,
            scale,
            pose,
            armored,
        } => {
            build_sculpted_hand(
                &mut acc, *wrist, *palm_dir, *thumb_dir, *scale, *pose, *armored,
            )?;
        }
        SculptMeshSpec::SculptedBoot {
            ankle,
            toe_yaw_deg,
            scale,
            style,
        } => {
            build_sculpted_boot(&mut acc, *ankle, *toe_yaw_deg, *scale, *style)?;
        }
        SculptMeshSpec::SculptedSkull {
            center,
            scale,
            part,
        } => {
            build_sculpted_skull(&mut acc, *center, *scale, *part)?;
        }
        SculptMeshSpec::SculptedSkeletonTorso { hips_z, scale } => {
            build_sculpted_skeleton_torso(&mut acc, *hips_z, *scale)?;
        }
        SculptMeshSpec::SculptedGnollHead {
            center,
            scale,
            part,
        } => {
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
