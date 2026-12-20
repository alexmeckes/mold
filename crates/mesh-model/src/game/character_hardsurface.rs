//! Stylized Hard-Surface Armor, Faceted Garments, Sculpted Fur Tufts &
//! Fantasy Weapons (Mold Phase 29).
//!
//! Complements Mold's organic SDF Surface-Net sculptor (`sdf_sculpt`) with
//! crisp, beveled, angular polygonal geometry that produces razor-sharp
//! specular edge highlights, clean silhouette plane breaks, and exact
//! `[0..1] x [0..1]` parametric UV0 layouts for border trims, emblems, runes,
//! and hand-painted stylized PBR shading.
//!
//! Coordinate convention (Mold Z-up):
//!   +Z = Up
//!   -Y = Character FRONT
//!   -X = Character RIGHT (weapon hand)
//!   +X = Character LEFT (shield / off-hand)

use super::*;
use std::f32::consts::TAU;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LoftRing {
    /// Ring center in character Z-up coordinates.
    pub center: [f32; 3],
    /// Half-width along ring local X (left/right).
    pub rx: f32,
    /// Half-depth along ring local Y (front/back).
    pub ry: f32,
    /// Local Euler XYZ rotation in degrees (tilts ring plane).
    #[serde(default)]
    pub rot_deg: [f32; 3],
    /// Sharp V-keel protruding forward (-Y) for medieval cuirass/greave/helm ridges.
    #[serde(default)]
    pub front_ridge: f32,
    /// Dorsal keel protruding backward (+Y).
    #[serde(default)]
    pub back_ridge: f32,
    /// Side flare/keel along +/-X (for flared pauldrons, cuffs, wings).
    #[serde(default)]
    pub side_ridge: f32,
    /// Vertical faceted cloth pleats around the ring.
    #[serde(default)]
    pub pleat_count: u32,
    #[serde(default)]
    pub pleat_amp: f32,
    /// Jagged sawtooth Z-displacement for tattered robes, capes, and loincloths.
    #[serde(default)]
    pub tatter_count: u32,
    #[serde(default)]
    pub tatter_amp: f32,
    /// Flattens the back (+Y) when > 0 (0..1) or front (-Y) when < 0.
    #[serde(default)]
    pub flatten_back: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WeaponPreset {
    #[default]
    BroadswordBlade,
    BroadswordHilt,
    WarhammerHead,
    WarhammerHaft,
    GnarledStaffWood,
    StaffCrystalCluster,
    GreataxeBlades,
    GreataxeEmberEdge,
    GreataxeHaft,
    SpikedClubWood,
    SpikedClubSpikes,
    LanternCage,
    LanternCore,
    KiteShieldBody,
    KiteShieldRimAndBoss,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CharacterPartSpec {
    /// Multi-ring faceted loft: closed tube, solid beveled shell, or open-arc wrap
    /// (armor pauldrons, cuirass, greaves, boots, faceted robes, pointed hoods, capes).
    FacetedLoft {
        rings: Vec<LoftRing>,
        /// Radial segments (6-10 for crisp angular stylized facets, 12-16 for curved armor).
        #[serde(default = "default_sides")]
        sides: u32,
        /// Angular span in degrees (360 = full wrap; < 360 = open cape/hood/coat/pauldron).
        #[serde(default = "default_arc")]
        arc_deg: f32,
        /// Center angle in degrees (0 = front -Y, 180 = back +Y, 90 = +X, -90 = -X).
        #[serde(default)]
        arc_center_deg: f32,
        /// Wall thickness for double-sided solid shells; 0.0 creates capped solid volume.
        #[serde(default)]
        thickness: f32,
        #[serde(default = "default_true")]
        cap_top: bool,
        #[serde(default = "default_true")]
        cap_bottom: bool,
        /// Pointed apex offset along +Z/-Z when capping solid volumes (crystals, spikes, horns).
        #[serde(default)]
        top_point_offset: f32,
        #[serde(default)]
        bottom_point_offset: f32,
        /// Flat-shaded faceted look vs smooth with sharp creases.
        #[serde(default)]
        flat_shaded: bool,
    },
    /// Curved or flat beveled armor plate from a 2D polygon outline (chevron chest plates,
    /// overlapping tassets, diamond knee-cops, belt buckles, brow plates, cheek guards).
    ArmorPlate {
        /// Counter-clockwise 2D outline in plate local `(x, z)` meters.
        outline: Vec<[f32; 2]>,
        /// World center of plate.
        center: [f32; 3],
        /// Euler XYZ rotation in degrees (default faces -Y front).
        #[serde(default)]
        rot_deg: [f32; 3],
        /// Plate depth thickness along local Y.
        #[serde(default = "default_plate_thick")]
        thickness: f32,
        /// Chamfer bevel width (fraction of radial inset, 0.05..0.45).
        #[serde(default = "default_bevel")]
        bevel_inset: f32,
        /// Raised bevel peak height on the front face.
        #[serde(default = "default_bevel_rise")]
        bevel_rise: f32,
        /// Raised vertical central ridge protruding along -Y at x = 0.
        #[serde(default)]
        center_ridge: f32,
        /// Optional cylindrical bend radius around Z (wraps plate cleanly around torso/limb!).
        #[serde(default)]
        bend_radius: f32,
        #[serde(default = "default_true")]
        flat_shaded: bool,
    },
    /// Layered shingles of bold angular low-poly fur tufts / mane spikes along a 3D curve
    /// (Warrior wolf-fur shoulder mantle, Gnoll spiky hyena dorsal mane, collar ruffs).
    FurTuftCluster {
        /// Spine control points `[x, y, z, scale]` along which tufts sprout.
        curve: Vec<[f32; 4]>,
        #[serde(default = "default_tuft_count")]
        tuft_count: u32,
        #[serde(default = "default_layers")]
        layers: u32,
        #[serde(default = "default_tuft_len")]
        tuft_length: f32,
        #[serde(default = "default_tuft_wid")]
        tuft_width: f32,
        /// Outward + downward direction bias `[x, y, z]` (normalized automatically).
        #[serde(default = "default_fur_dir")]
        outward_dir: [f32; 3],
        /// Downward droop amount along -Z.
        #[serde(default = "default_droop")]
        droop: f32,
        #[serde(default = "default_seed")]
        seed: u32,
    },
    /// Purpose-built crisp faceted fantasy weapon/shield component.
    StylizedWeapon {
        preset: WeaponPreset,
        /// World placement origin (typically hand socket).
        origin: [f32; 3],
        /// Euler XYZ rotation in degrees.
        #[serde(default)]
        rot_deg: [f32; 3],
        #[serde(default = "default_one")]
        scale: f32,
        /// Adds chipped notches to sword blades (e.g. skeleton's rusted blade).
        #[serde(default)]
        notched: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CharacterPartOptions {
    pub spec: CharacterPartSpec,
    #[serde(default)]
    pub mirror_x: bool,
    #[serde(default = "default_crease_deg")]
    pub crease_deg: f32,
    /// Phase 31: Crease-preserving Loop subdivision levels (0 = low-poly, 1 = WoW medium-poly, 2 = high-detail).
    #[serde(default)]
    pub subdiv_levels: u32,
    #[serde(default)]
    pub material: u32,
}

fn default_sides() -> u32 {
    10
}
fn default_arc() -> f32 {
    360.0
}
fn default_true() -> bool {
    true
}
fn default_plate_thick() -> f32 {
    0.022
}
fn default_bevel() -> f32 {
    0.18
}
fn default_bevel_rise() -> f32 {
    0.012
}
fn default_tuft_count() -> u32 {
    12
}
fn default_layers() -> u32 {
    2
}
fn default_tuft_len() -> f32 {
    0.15
}
fn default_tuft_wid() -> f32 {
    0.055
}
fn default_fur_dir() -> [f32; 3] {
    [0.0, 0.0, -1.0]
}
fn default_droop() -> f32 {
    0.55
}
fn default_seed() -> u32 {
    42
}
fn default_one() -> f32 {
    1.0
}
fn default_crease_deg() -> f32 {
    24.0
}

// ---------------------------------------------------------------------------
// Math & Mesh Assembly Helpers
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
fn norm3(v: [f32; 3]) -> [f32; 3] {
    let l = dot3(v, v).sqrt();
    if l > 1e-8 {
        [v[0] / l, v[1] / l, v[2] / l]
    } else {
        [0.0, -1.0, 0.0]
    }
}

fn rot_euler_xyz(v: [f32; 3], deg: [f32; 3]) -> [f32; 3] {
    let (rx, ry, rz) = (deg[0].to_radians(), deg[1].to_radians(), deg[2].to_radians());
    let (sx, cx) = rx.sin_cos();
    let (sy, cy) = ry.sin_cos();
    let (sz, cz) = rz.sin_cos();
    // X
    let y1 = v[1] * cx - v[2] * sx;
    let z1 = v[1] * sx + v[2] * cx;
    let x1 = v[0];
    // Y
    let x2 = x1 * cy + z1 * sy;
    let z2 = -x1 * sy + z1 * cy;
    let y2 = y1;
    // Z
    let x3 = x2 * cz - y2 * sz;
    let y3 = x2 * sz + y2 * cz;
    [x3, y3, z2]
}

#[inline]
fn hash_u32(mut x: u32) -> f32 {
    x = x.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    let w = ((x >> ((x >> 28).wrapping_add(4))) ^ x).wrapping_mul(277_803_737);
    let r = (w >> 22) ^ w;
    (r & 0x00ff_ffff) as f32 / 16_777_215.0
}

struct PartBuilder {
    positions: Vec<[f32; 3]>,
    tris: Vec<([usize; 3], [[f32; 2]; 3], FaceShading)>,
}

impl PartBuilder {
    fn new() -> Self {
        Self {
            positions: Vec::new(),
            tris: Vec::new(),
        }
    }

    fn add_vert(&mut self, p: [f32; 3]) -> usize {
        let idx = self.positions.len();
        self.positions.push(p);
        idx
    }

    fn add_tri(&mut self, i0: usize, i1: usize, i2: usize, uvs: [[f32; 2]; 3], shading: FaceShading) {
        if i0 == i1 || i1 == i2 || i2 == i0 {
            return;
        }
        let p0 = self.positions[i0];
        let p1 = self.positions[i1];
        let p2 = self.positions[i2];
        let n = cross3(sub3(p1, p0), sub3(p2, p0));
        if dot3(n, n) < 1e-13 {
            return;
        }
        self.tris.push(([i0, i1, i2], uvs, shading));
    }

    fn add_quad(
        &mut self,
        i0: usize,
        i1: usize,
        i2: usize,
        i3: usize,
        uvs: [[f32; 2]; 4],
        shading: FaceShading,
    ) {
        self.add_tri(i0, i1, i2, [uvs[0], uvs[1], uvs[2]], shading);
        self.add_tri(i0, i2, i3, [uvs[0], uvs[2], uvs[3]], shading);
    }

    /// Appends a mirrored copy across X = 0 (flipping triangle winding so normals stay outward!).
    fn append_mirrored_x(&mut self) {
        let base_v = self.positions.len();
        let orig_t = self.tris.len();
        for i in 0..base_v {
            let p = self.positions[i];
            self.positions.push([-p[0], p[1], p[2]]);
        }
        for i in 0..orig_t {
            let (tri, uvs, sh) = self.tris[i];
            self.tris.push((
                [tri[0] + base_v, tri[2] + base_v, tri[1] + base_v],
                [uvs[0], uvs[2], uvs[1]],
                sh,
            ));
        }
    }

    /// Transforms all vertices in-place by scale, rotation, and translation.
    fn transform(&mut self, origin: [f32; 3], rot_deg: [f32; 3], scale: f32) {
        for p in &mut self.positions {
            let s = mul3(*p, scale);
            let r = rot_euler_xyz(s, rot_deg);
            *p = add3(r, origin);
        }
    }

    fn into_polymesh(self, material: u32, crease_deg: f32) -> Result<PolyMesh, ModelError> {
        if self.positions.is_empty() || self.tris.is_empty() {
            return Err(invalid("character part produced empty geometry"));
        }
        // Ensure consistent outward orientation on closed parts via signed volume check per component?
        // All generators below emit outward CCW winding directly.
        let mut mesh = PolyMesh::default();
        let mut vids = Vec::with_capacity(self.positions.len());
        for p in &self.positions {
            let id = VertexId(mesh.next_id);
            mesh.next_id += 1;
            mesh.vertices.insert(id, *p);
            vids.push(id);
        }

        // Strict oriented-manifold edge filter so no degenerate duplicate edge ever slips in.
        let mut dir_edges = std::collections::HashSet::<(usize, usize)>::new();
        let mut face_normals: Vec<[f32; 3]> = Vec::with_capacity(self.tris.len());
        let mut edge_to_faces: std::collections::HashMap<(u64, u64), Vec<usize>> =
            std::collections::HashMap::new();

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

        // Prune any unused vertices
        let mut used_v = std::collections::HashSet::<VertexId>::new();
        for f in mesh.faces.values() {
            for &v in &f.vertices {
                used_v.insert(v);
            }
        }
        mesh.vertices.retain(|vid, _| used_v.contains(vid));

        rebuild_edges(&mut mesh)?;

        // Tag crisp stylized hard-edge creases based on dihedral angle!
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
// 1. FacetedLoft Builder
// ---------------------------------------------------------------------------

fn sample_loft_ring(
    ring: &LoftRing,
    sides: usize,
    arc_deg: f32,
    arc_center_deg: f32,
) -> (Vec<[f32; 3]>, Vec<[f32; 3]>) {
    let closed = arc_deg >= 359.5;
    let count = if closed { sides } else { sides + 1 };
    let arc_rad = arc_deg.clamp(15.0, 360.0).to_radians();
    let center_rad = arc_center_deg.to_radians();
    let start_rad = if closed {
        center_rad
    } else {
        center_rad - 0.5 * arc_rad
    };

    let mut pts = Vec::with_capacity(count);
    let mut rad_dirs = Vec::with_capacity(count);
    for i in 0..count {
        let t = if closed {
            i as f32 / sides as f32
        } else {
            i as f32 / sides as f32
        };
        let ang = start_rad + t * arc_rad;
        // Angle 0 => FRONT (-Y); angle +90 => LEFT (+X); angle 180 => BACK (+Y); -90 => RIGHT (-X)
        let sx = ang.sin();
        let sy = -ang.cos();

        let mut px = sx * ring.rx;
        let mut py = sy * ring.ry;
        let mut pz = 0.0f32;

        // Optional back flattening
        if ring.flatten_back > 0.0 && py > 0.0 {
            py *= 1.0 - ring.flatten_back.clamp(0.0, 0.95);
        } else if ring.flatten_back < 0.0 && py < 0.0 {
            py *= 1.0 - (-ring.flatten_back).clamp(0.0, 0.95);
        }

        // Sharp front V-keel ridge (-Y)
        if ring.front_ridge.abs() > 1e-5 && sy < 0.0 {
            let k = (-sy).powf(2.4);
            py -= ring.front_ridge * k;
        }
        // Dorsal ridge (+Y)
        if ring.back_ridge.abs() > 1e-5 && sy > 0.0 {
            let k = sy.powf(2.4);
            py += ring.back_ridge * k;
        }
        // Side ridges (+/-X)
        if ring.side_ridge.abs() > 1e-5 {
            let k = sx.abs().powf(2.2);
            px += sx.signum() * ring.side_ridge * k;
        }
        // Faceted vertical pleats
        if ring.pleat_count > 0 && ring.pleat_amp.abs() > 1e-5 {
            // Triangle wave for crisp angular low-poly cloth folds!
            let phase = (t * ring.pleat_count as f32).fract();
            let tri_w = 1.0 - 4.0 * (phase - 0.5).abs();
            let dir = norm3([px, py, 0.0]);
            px += dir[0] * ring.pleat_amp * tri_w;
            py += dir[1] * ring.pleat_amp * tri_w;
        }
        // Tattered jagged hem displacement along Z
        if ring.tatter_count > 0 && ring.tatter_amp.abs() > 1e-5 {
            let phase = (t * ring.tatter_count as f32).fract();
            let saw = 1.0 - 2.0 * (phase - 0.5).abs(); // sharp inverted V spikes!
            let jitter = 0.72 + 0.56 * hash_u32(i as u32 * 131 + ring.tatter_count * 17);
            pz -= ring.tatter_amp * saw * jitter;
        }

        let local_p = [px, py, pz];
        let rot_p = rot_euler_xyz(local_p, ring.rot_deg);
        pts.push(add3(ring.center, rot_p));

        let local_d = norm3([sx / ring.rx.max(1e-4), sy / ring.ry.max(1e-4), 0.0]);
        rad_dirs.push(norm3(rot_euler_xyz(local_d, ring.rot_deg)));
    }
    (pts, rad_dirs)
}

fn build_faceted_loft(
    pb: &mut PartBuilder,
    rings: &[LoftRing],
    sides: u32,
    arc_deg: f32,
    arc_center_deg: f32,
    thickness: f32,
    cap_top: bool,
    cap_bottom: bool,
    top_point_offset: f32,
    bottom_point_offset: f32,
    flat_shaded: bool,
) -> Result<(), ModelError> {
    if rings.len() < 2 {
        return Err(invalid("faceted_loft requires at least 2 rings"));
    }
    let sides = (sides as usize).clamp(3, 64);
    let closed = arc_deg >= 359.5;
    let cols = if closed { sides } else { sides + 1 };
    let rows = rings.len();
    let shading = if flat_shaded {
        FaceShading::Flat
    } else {
        FaceShading::Smooth
    };

    // Determine vertical direction so outward winding is ALWAYS consistent (+Z bottom->top or top->bottom)
    let z_first = rings[0].center[2];
    let z_last = rings[rows - 1].center[2];
    let flip_order = z_last < z_first;
    let ordered: Vec<&LoftRing> = if flip_order {
        rings.iter().rev().collect()
    } else {
        rings.iter().collect()
    };

    let mut outer_pts: Vec<Vec<[f32; 3]>> = Vec::with_capacity(rows);
    let mut ring_dirs: Vec<Vec<[f32; 3]>> = Vec::with_capacity(rows);
    for r in &ordered {
        let (pts, dirs) = sample_loft_ring(r, sides, arc_deg, arc_center_deg);
        outer_pts.push(pts);
        ring_dirs.push(dirs);
    }

    // Add outer vertices
    let mut outer_ids: Vec<Vec<usize>> = Vec::with_capacity(rows);
    for r in 0..rows {
        let mut row_ids = Vec::with_capacity(cols);
        for c in 0..cols {
            row_ids.push(pb.add_vert(outer_pts[r][c]));
        }
        outer_ids.push(row_ids);
    }

    // Outer skin quads: bottom->top, angle goes CCW around +Z (front -Y -> left +X -> back +Y -> right -X).
    // From outside looking in, (r, c) -> (r, c+1) is rightward (+tangent), (r, c) -> (r+1, c) is upward (+Z),
    // so CCW outward quad is (r, c), (r, c+1), (r+1, c+1), (r+1, c)!
    let segs = if closed { sides } else { sides };
    for r in 0..(rows - 1) {
        let v0 = 1.0 - (r as f32 / (rows - 1) as f32);
        let v1 = 1.0 - ((r + 1) as f32 / (rows - 1) as f32);
        for c in 0..segs {
            let cn = if closed { (c + 1) % cols } else { c + 1 };
            let u0 = c as f32 / segs as f32;
            let u1 = (c + 1) as f32 / segs as f32;
            pb.add_quad(
                outer_ids[r][c],
                outer_ids[r][cn],
                outer_ids[r + 1][cn],
                outer_ids[r + 1][c],
                [[u0, v0], [u1, v0], [u1, v1], [u0, v1]],
                shading,
            );
        }
    }

    if thickness > 1e-4 {
        // Double-walled solid watertight shell!
        let mut inner_ids: Vec<Vec<usize>> = Vec::with_capacity(rows);
        for r in 0..rows {
            let mut row_ids = Vec::with_capacity(cols);
            for c in 0..cols {
                let p_in = sub3(outer_pts[r][c], mul3(ring_dirs[r][c], thickness));
                row_ids.push(pb.add_vert(p_in));
            }
            inner_ids.push(row_ids);
        }
        // Inner wall (reversed winding so normals point inward into the hollow cavity)
        for r in 0..(rows - 1) {
            let v0 = 1.0 - (r as f32 / (rows - 1) as f32);
            let v1 = 1.0 - ((r + 1) as f32 / (rows - 1) as f32);
            for c in 0..segs {
                let cn = if closed { (c + 1) % cols } else { c + 1 };
                let u0 = c as f32 / segs as f32;
                let u1 = (c + 1) as f32 / segs as f32;
                pb.add_quad(
                    inner_ids[r][c],
                    inner_ids[r + 1][c],
                    inner_ids[r + 1][cn],
                    inner_ids[r][cn],
                    [[u0, v0], [u0, v1], [u1, v1], [u1, v0]],
                    shading,
                );
            }
        }
        // Bottom rim cap (r = 0, normal points -Z)
        for c in 0..segs {
            let cn = if closed { (c + 1) % cols } else { c + 1 };
            let u0 = c as f32 / segs as f32;
            let u1 = (c + 1) as f32 / segs as f32;
            pb.add_quad(
                outer_ids[0][c],
                inner_ids[0][c],
                inner_ids[0][cn],
                outer_ids[0][cn],
                [[u0, 0.99], [u0, 1.0], [u1, 1.0], [u1, 0.99]],
                FaceShading::Flat,
            );
        }
        // Top rim cap (r = rows - 1, normal points +Z)
        let rt = rows - 1;
        for c in 0..segs {
            let cn = if closed { (c + 1) % cols } else { c + 1 };
            let u0 = c as f32 / segs as f32;
            let u1 = (c + 1) as f32 / segs as f32;
            pb.add_quad(
                outer_ids[rt][c],
                outer_ids[rt][cn],
                inner_ids[rt][cn],
                inner_ids[rt][c],
                [[u0, 0.01], [u1, 0.01], [u1, 0.0], [u0, 0.0]],
                FaceShading::Flat,
            );
        }
        // Side edge caps when open arc!
        if !closed {
            for r in 0..(rows - 1) {
                let v0 = 1.0 - (r as f32 / (rows - 1) as f32);
                let v1 = 1.0 - ((r + 1) as f32 / (rows - 1) as f32);
                // Start edge (c = 0)
                pb.add_quad(
                    inner_ids[r][0],
                    outer_ids[r][0],
                    outer_ids[r + 1][0],
                    inner_ids[r + 1][0],
                    [[0.0, v0], [0.02, v0], [0.02, v1], [0.0, v1]],
                    FaceShading::Flat,
                );
                // End edge (c = cols - 1)
                let ce = cols - 1;
                pb.add_quad(
                    outer_ids[r][ce],
                    inner_ids[r][ce],
                    inner_ids[r + 1][ce],
                    outer_ids[r + 1][ce],
                    [[0.98, v0], [1.0, v0], [1.0, v1], [0.98, v1]],
                    FaceShading::Flat,
                );
            }
        }
    } else if closed {
        // Solid capped volume!
        if cap_bottom {
            let mut avg = [0.0f32; 3];
            for p in &outer_pts[0] {
                avg = add3(avg, *p);
            }
            avg = mul3(avg, 1.0 / cols as f32);
            avg[2] -= bottom_point_offset;
            let bc = pb.add_vert(avg);
            for c in 0..segs {
                let cn = (c + 1) % cols;
                let u0 = c as f32 / segs as f32;
                let u1 = (c + 1) as f32 / segs as f32;
                pb.add_tri(
                    bc,
                    outer_ids[0][cn],
                    outer_ids[0][c],
                    [[0.5, 1.0], [u1, 0.96], [u0, 0.96]],
                    FaceShading::Flat,
                );
            }
        }
        if cap_top {
            let rt = rows - 1;
            let mut avg = [0.0f32; 3];
            for p in &outer_pts[rt] {
                avg = add3(avg, *p);
            }
            avg = mul3(avg, 1.0 / cols as f32);
            avg[2] += top_point_offset;
            let tc = pb.add_vert(avg);
            for c in 0..segs {
                let cn = (c + 1) % cols;
                let u0 = c as f32 / segs as f32;
                let u1 = (c + 1) as f32 / segs as f32;
                pb.add_tri(
                    tc,
                    outer_ids[rt][c],
                    outer_ids[rt][cn],
                    [[0.5, 0.0], [u0, 0.04], [u1, 0.04]],
                    FaceShading::Flat,
                );
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// 2. Beveled ArmorPlate Builder
// ---------------------------------------------------------------------------

fn build_armor_plate(
    pb: &mut PartBuilder,
    outline: &[[f32; 2]],
    center: [f32; 3],
    rot_deg: [f32; 3],
    thickness: f32,
    bevel_inset: f32,
    bevel_rise: f32,
    center_ridge: f32,
    bend_radius: f32,
    flat_shaded: bool,
) -> Result<(), ModelError> {
    if outline.len() < 3 {
        return Err(invalid("armor_plate requires at least 3 outline points"));
    }
    let shading = if flat_shaded {
        FaceShading::Flat
    } else {
        FaceShading::Smooth
    };
    let n = outline.len();
    // Ensure outline is CCW in (x, z)
    let mut area2 = 0.0f32;
    let mut cx = 0.0f32;
    let mut cz = 0.0f32;
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut min_z = f32::INFINITY;
    let mut max_z = f32::NEG_INFINITY;
    for i in 0..n {
        let a = outline[i];
        let b = outline[(i + 1) % n];
        area2 += a[0] * b[1] - b[0] * a[1];
        cx += a[0];
        cz += a[1];
        min_x = min_x.min(a[0]);
        max_x = max_x.max(a[0]);
        min_z = min_z.min(a[1]);
        max_z = max_z.max(a[1]);
    }
    cx /= n as f32;
    cz /= n as f32;
    let span_x = (max_x - min_x).max(1e-4);
    let span_z = (max_z - min_z).max(1e-4);

    let pts: Vec<[f32; 2]> = if area2 < 0.0 {
        outline.iter().rev().copied().collect()
    } else {
        outline.to_vec()
    };

    let map_pt = |x: f32, y_local: f32, z: f32| -> [f32; 3] {
        // Optional cylindrical bend around Z axis curving backward (+Y) as |x| increases!
        let p = if bend_radius.abs() > 1e-3 {
            let r = bend_radius;
            let ang = x / r;
            let bx = r * ang.sin();
            let by = y_local + r * (1.0 - ang.cos());
            [bx, by, z]
        } else {
            [x, y_local, z]
        };
        add3(center, rot_euler_xyz(p, rot_deg))
    };

    let uv_of = |x: f32, z: f32| -> [f32; 2] {
        [(x - min_x) / span_x, 1.0 - (z - min_z) / span_z]
    };

    let inset = bevel_inset.clamp(0.04, 0.45);
    let half_t = 0.5 * thickness.max(0.004);

    let mut back_ring = Vec::with_capacity(n);
    let mut rim_ring = Vec::with_capacity(n);
    let mut inner_ring = Vec::with_capacity(n);
    let mut rim_uvs = Vec::with_capacity(n);
    let mut inner_uvs = Vec::with_capacity(n);

    for &[x, z] in &pts {
        let ix = cx + (x - cx) * (1.0 - inset);
        let iz = cz + (z - cz) * (1.0 - inset);
        let ridge_rim = center_ridge * (1.0 - ((x - cx).abs() / (0.5 * span_x)).min(1.0)).powf(1.6);
        let ridge_in = center_ridge * (1.0 - ((ix - cx).abs() / (0.5 * span_x)).min(1.0)).powf(1.6);

        back_ring.push(pb.add_vert(map_pt(x, half_t, z)));
        rim_ring.push(pb.add_vert(map_pt(x, -half_t - ridge_rim * 0.35, z)));
        inner_ring.push(pb.add_vert(map_pt(ix, -half_t - bevel_rise - ridge_in, iz)));
        rim_uvs.push(uv_of(x, z));
        inner_uvs.push(uv_of(ix, iz));
    }

    let front_center = pb.add_vert(map_pt(cx, -half_t - bevel_rise - center_ridge, cz));
    let back_center = pb.add_vert(map_pt(cx, half_t, cz));
    let c_uv = uv_of(cx, cz);

    // Since plate faces -Y (front), looking from -Y toward +Y:
    // +X is to the viewer's RIGHT, +Z is UP. So CCW in (x, z) has outward normal pointing -Y!
    // Wait: cross((+1,0,0), (0,0,+1)) = (0, -1, 0) = -Y! YES! CCW in (x, z) faces -Y!
    for i in 0..n {
        let j = (i + 1) % n;
        // Front center face
        pb.add_tri(
            front_center,
            inner_ring[i],
            inner_ring[j],
            [c_uv, inner_uvs[i], inner_uvs[j]],
            shading,
        );
        // Front beveled chamfer slope
        pb.add_quad(
            rim_ring[i],
            rim_ring[j],
            inner_ring[j],
            inner_ring[i],
            [rim_uvs[i], rim_uvs[j], inner_uvs[j], inner_uvs[i]],
            FaceShading::Flat,
        );
        // Side thickness edge
        pb.add_quad(
            back_ring[i],
            back_ring[j],
            rim_ring[j],
            rim_ring[i],
            [rim_uvs[i], rim_uvs[j], rim_uvs[j], rim_uvs[i]],
            FaceShading::Flat,
        );
        // Back face (+Y normal => CW in (x, z))
        pb.add_tri(
            back_center,
            back_ring[j],
            back_ring[i],
            [c_uv, rim_uvs[j], rim_uvs[i]],
            FaceShading::Flat,
        );
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// 3. Stylized Jagged FurTuftCluster Builder
// ---------------------------------------------------------------------------

fn sample_curve4(curve: &[[f32; 4]], t: f32) -> ([f32; 3], f32, [f32; 3]) {
    let n = curve.len();
    let f = (t.clamp(0.0, 1.0)) * (n - 1) as f32;
    let i0 = (f.floor() as usize).min(n - 2);
    let i1 = i0 + 1;
    let a = f - i0 as f32;
    let p0 = [curve[i0][0], curve[i0][1], curve[i0][2]];
    let p1 = [curve[i1][0], curve[i1][1], curve[i1][2]];
    let pos = add3(mul3(p0, 1.0 - a), mul3(p1, a));
    let sc = curve[i0][3] * (1.0 - a) + curve[i1][3] * a;
    let tan = norm3(sub3(p1, p0));
    (pos, sc.max(0.2), tan)
}

fn add_sculpted_tuft(
    pb: &mut PartBuilder,
    root: [f32; 3],
    dir: [f32; 3],
    side_axis: [f32; 3],
    length: f32,
    width: f32,
    thickness: f32,
) {
    let fwd = norm3(dir);
    let right = norm3(side_axis);
    let up = norm3(cross3(fwd, right));
    let right = norm3(cross3(up, fwd));

    // Crisp 4-sided diamond prism tapering to a sharp chiseled tip (exact Blizzard/EQ stylized fur lock!)
    let hw0 = width * 0.52;
    let ht0 = thickness * 0.55;
    let hw1 = width * 0.62;
    let ht1 = thickness * 0.45;
    let p_mid = add3(root, mul3(fwd, length * 0.42));
    let p_tip = add3(root, mul3(fwd, length));
    let p_base_center = sub3(root, mul3(fwd, length * 0.14));

    let ring_at = |pb: &mut PartBuilder, c: [f32; 3], hw: f32, ht: f32| -> [usize; 4] {
        [
            pb.add_vert(add3(c, mul3(up, ht))),
            pb.add_vert(add3(c, mul3(right, hw))),
            pb.add_vert(sub3(c, mul3(up, ht))),
            pb.add_vert(sub3(c, mul3(right, hw))),
        ]
    };

    let r0 = ring_at(pb, root, hw0, ht0);
    let r1 = ring_at(pb, p_mid, hw1, ht1);
    let tip = pb.add_vert(p_tip);
    let base = pb.add_vert(p_base_center);

    for k in 0..4 {
        let kn = (k + 1) % 4;
        let u0 = k as f32 * 0.25;
        let u1 = (k + 1) as f32 * 0.25;
        // Root cap
        pb.add_tri(base, r0[k], r0[kn], [[0.5, 0.0], [u0, 0.08], [u1, 0.08]], FaceShading::Flat);
        // Mid shaft (v: 0.08 -> 0.52)
        pb.add_quad(
            r0[k],
            r1[k],
            r1[kn],
            r0[kn],
            [[u0, 0.08], [u0, 0.52], [u1, 0.52], [u1, 0.08]],
            FaceShading::Flat,
        );
        // Tapered sharp fur tip (v: 0.52 -> 1.0)
        pb.add_tri(
            r1[k],
            tip,
            r1[kn],
            [[u0, 0.52], [0.5 * (u0 + u1), 1.0], [u1, 0.52]],
            FaceShading::Flat,
        );
    }
}

fn build_fur_tuft_cluster(
    pb: &mut PartBuilder,
    curve: &[[f32; 4]],
    tuft_count: u32,
    layers: u32,
    tuft_length: f32,
    tuft_width: f32,
    outward_dir: [f32; 3],
    droop: f32,
    seed: u32,
) -> Result<(), ModelError> {
    if curve.len() < 2 {
        return Err(invalid("fur_tuft_cluster requires at least 2 curve points"));
    }
    let count = tuft_count.clamp(2, 64);
    let layers = layers.clamp(1, 4);
    let out_bias = norm3(outward_dir);

    for layer in 0..layers {
        let lf = layer as f32 / layers.max(1) as f32;
        let layer_z_off = lf * tuft_length * 0.26;
        let layer_len_scale = 1.0 - lf * 0.22;
        for i in 0..count {
            let jitter = (hash_u32(seed + layer * 97 + i * 31) - 0.5) * 0.55 / count as f32;
            let t = ((i as f32 + 0.5 + lf * 0.45) / count as f32 + jitter).clamp(0.02, 0.98);
            let (mut pos, sc, tan) = sample_curve4(curve, t);
            pos[2] += layer_z_off;

            // Compute radial outward vector from curve center + outward_dir bias
            let mut rad = norm3([pos[0], pos[1], 0.0]);
            if dot3(rad, rad) < 0.1 {
                rad = out_bias;
            }
            let h1 = hash_u32(seed + layer * 313 + i * 73) - 0.5;
            let h2 = hash_u32(seed + layer * 521 + i * 113) - 0.5;
            let dir = norm3([
                rad[0] * 0.72 + out_bias[0] * 0.45 + h1 * 0.24,
                rad[1] * 0.72 + out_bias[1] * 0.45 + h2 * 0.24,
                out_bias[2] * 0.35 - droop + lf * 0.22 + h1 * 0.14,
            ]);
            let len = tuft_length * sc * layer_len_scale * (0.85 + 0.35 * hash_u32(seed + i * 53 + layer * 19));
            let wid = tuft_width * sc * (0.88 + 0.26 * hash_u32(seed + i * 89 + layer * 41));
            add_sculpted_tuft(pb, pos, dir, tan, len, wid, wid * 0.58);
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// 4. StylizedWeapon Crisp Hard-Surface Presets
// ---------------------------------------------------------------------------

fn build_stylized_weapon(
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
                LoftRing { center: [0.0, 0.0, 0.12], rx: 0.044, ry: 0.015, rot_deg: [0.0; 3], front_ridge: 0.004, back_ridge: 0.004, side_ridge: 0.006, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                LoftRing { center: [0.0, 0.0, 0.42], rx: 0.041, ry: 0.014, rot_deg: [0.0; 3], front_ridge: 0.004, back_ridge: 0.004, side_ridge: 0.006, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                LoftRing { center: [0.0, 0.0, 0.72], rx: 0.036, ry: 0.012, rot_deg: [0.0; 3], front_ridge: 0.003, back_ridge: 0.003, side_ridge: 0.005, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                LoftRing { center: [0.0, 0.0, 0.92], rx: 0.024, ry: 0.009, rot_deg: [0.0; 3], front_ridge: 0.002, back_ridge: 0.002, side_ridge: 0.004, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
            ];
            if notched {
                rings[1].rx = 0.033;
                rings[1].center[0] = 0.006;
                rings[2].rx = 0.029;
                rings[2].center[0] = -0.005;
            }
            build_faceted_loft(&mut local, &rings, 4, 360.0, 0.0, 0.0, true, true, 0.14, 0.0, true)?;
        }
        WeaponPreset::BroadswordHilt => {
            // Grip (-0.12 -> 0.11)
            let grip = vec![
                LoftRing { center: [0.0, 0.0, -0.14], rx: 0.021, ry: 0.019, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                LoftRing { center: [0.0, 0.0, 0.11], rx: 0.023, ry: 0.021, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
            ];
            build_faceted_loft(&mut local, &grip, 8, 360.0, 0.0, 0.0, true, true, 0.0, 0.0, true)?;
            // Faceted diamond pommel
            let pommel = vec![
                LoftRing { center: [0.0, 0.0, -0.22], rx: 0.022, ry: 0.022, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                LoftRing { center: [0.0, 0.0, -0.18], rx: 0.036, ry: 0.036, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                LoftRing { center: [0.0, 0.0, -0.13], rx: 0.022, ry: 0.022, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
            ];
            build_faceted_loft(&mut local, &pommel, 6, 360.0, 0.0, 0.0, true, true, 0.02, 0.03, true)?;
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
                LoftRing { center: [0.0, 0.0, -0.135], rx: 0.068, ry: 0.068, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                LoftRing { center: [0.0, 0.0, -0.105], rx: 0.086, ry: 0.086, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                LoftRing { center: [0.0, 0.0, -0.055], rx: 0.074, ry: 0.074, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                LoftRing { center: [0.0, 0.0, 0.055], rx: 0.074, ry: 0.074, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                LoftRing { center: [0.0, 0.0, 0.105], rx: 0.086, ry: 0.086, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                LoftRing { center: [0.0, 0.0, 0.135], rx: 0.068, ry: 0.068, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
            ];
            let mut head = PartBuilder::new();
            build_faceted_loft(&mut head, &head_rings, 8, 360.0, 22.5, 0.0, true, true, 0.012, 0.012, true)?;
            head.transform([0.0, 0.0, 0.44], [0.0, 90.0, 0.0], 1.0);
            // Copy head into local
            for p in head.positions {
                local.add_vert(p);
            }
            local.tris.extend(head.tris);
            // Top finial spike
            let spike = vec![
                LoftRing { center: [0.0, 0.0, 0.51], rx: 0.032, ry: 0.032, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                LoftRing { center: [0.0, 0.0, 0.55], rx: 0.018, ry: 0.018, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
            ];
            build_faceted_loft(&mut local, &spike, 4, 360.0, 0.0, 0.0, true, true, 0.045, 0.0, true)?;
        }
        WeaponPreset::WarhammerHaft => {
            let haft = vec![
                LoftRing { center: [0.0, 0.0, -0.18], rx: 0.032, ry: 0.032, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                LoftRing { center: [0.0, 0.0, -0.13], rx: 0.023, ry: 0.023, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                LoftRing { center: [0.0, 0.0, 0.36], rx: 0.026, ry: 0.026, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                LoftRing { center: [0.0, 0.0, 0.51], rx: 0.036, ry: 0.036, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
            ];
            build_faceted_loft(&mut local, &haft, 8, 360.0, 0.0, 0.0, true, true, 0.0, 0.025, true)?;
        }
        WeaponPreset::GnarledStaffWood => {
            // Twisted, gnarled organic faceted wizard staff (z: 0.0 .. 1.82) + 3 dramatic claw prongs!
            let shaft = vec![
                LoftRing { center: [0.0, 0.0, 0.00], rx: 0.022, ry: 0.022, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                LoftRing { center: [0.015, 0.005, 0.45], rx: 0.025, ry: 0.024, rot_deg: [0.0, 0.0, 15.0], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                LoftRing { center: [-0.012, -0.008, 0.92], rx: 0.027, ry: 0.026, rot_deg: [0.0, 0.0, -10.0], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                LoftRing { center: [0.020, 0.010, 1.38], rx: 0.032, ry: 0.030, rot_deg: [0.0, 0.0, 20.0], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                LoftRing { center: [-0.006, 0.0, 1.68], rx: 0.044, ry: 0.042, rot_deg: [0.0, 0.0, 0.0], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
            ];
            build_faceted_loft(&mut local, &shaft, 7, 360.0, 0.0, 0.0, true, true, 0.02, 0.02, true)?;
            // 3 gnarled wooden embracing prongs cradling the giant cyan crystal!
            for (ang_deg, h_tip) in [(0.0f32, 2.04f32), (125.0, 1.98), (245.0, 2.01)] {
                let rad = ang_deg.to_radians();
                let (cx, sy) = (rad.cos(), rad.sin());
                let prong = vec![
                    LoftRing { center: [cx * 0.028, sy * 0.028, 1.63], rx: 0.024, ry: 0.024, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                    LoftRing { center: [cx * 0.095, sy * 0.095, 1.82], rx: 0.018, ry: 0.018, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                    LoftRing { center: [cx * 0.068, sy * 0.068, h_tip], rx: 0.010, ry: 0.010, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                ];
                build_faceted_loft(&mut local, &prong, 5, 360.0, 0.0, 0.0, true, true, 0.035, 0.0, true)?;
            }
        }
        WeaponPreset::StaffCrystalCluster => {
            // HUGE dramatic blazing diamond-faceted cyan crystal (matches reference Enchanter!)
            let main_c = vec![
                LoftRing { center: [0.0, 0.0, 1.72], rx: 0.032, ry: 0.028, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                LoftRing { center: [0.0, 0.0, 1.92], rx: 0.092, ry: 0.078, rot_deg: [0.0; 3], front_ridge: 0.010, back_ridge: 0.010, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                LoftRing { center: [0.0, 0.0, 2.04], rx: 0.068, ry: 0.058, rot_deg: [0.0; 3], front_ridge: 0.008, back_ridge: 0.008, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
            ];
            build_faceted_loft(&mut local, &main_c, 6, 360.0, 0.0, 0.0, true, true, 0.22, 0.04, true)?;
            // Secondary angled shard
            let shard = vec![
                LoftRing { center: [-0.068, -0.01, 1.82], rx: 0.018, ry: 0.016, rot_deg: [0.0, -18.0, 0.0], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                LoftRing { center: [-0.105, -0.01, 1.97], rx: 0.036, ry: 0.030, rot_deg: [0.0, -18.0, 0.0], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
            ];
            build_faceted_loft(&mut local, &shard, 5, 360.0, 0.0, 0.0, true, true, 0.11, 0.03, true)?;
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
                LoftRing { center: [0.0, 0.0, 2.08], rx: 0.055, ry: 0.032, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                LoftRing { center: [0.0, 0.0, 2.24], rx: 0.032, ry: 0.018, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
            ];
            build_faceted_loft(&mut local, &fin, 4, 360.0, 0.0, 0.0, true, true, 0.24, 0.0, true)?;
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
                LoftRing { center: [0.0, 0.0, 0.04], rx: 0.046, ry: 0.046, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                LoftRing { center: [0.0, 0.0, 0.14], rx: 0.032, ry: 0.032, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                LoftRing { center: [0.0, 0.0, 1.64], rx: 0.036, ry: 0.036, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                LoftRing { center: [0.0, 0.0, 2.12], rx: 0.052, ry: 0.048, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
            ];
            build_faceted_loft(&mut local, &haft, 8, 360.0, 0.0, 0.0, true, true, 0.02, 0.04, true)?;
        }
        WeaponPreset::SpikedClubWood => {
            let club = vec![
                LoftRing { center: [0.0, 0.0, -0.14], rx: 0.026, ry: 0.026, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                LoftRing { center: [0.0, 0.0, 0.12], rx: 0.030, ry: 0.030, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                LoftRing { center: [0.0, 0.0, 0.44], rx: 0.056, ry: 0.052, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                LoftRing { center: [0.0, 0.0, 0.72], rx: 0.088, ry: 0.082, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                LoftRing { center: [0.0, 0.0, 0.84], rx: 0.068, ry: 0.064, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
            ];
            build_faceted_loft(&mut local, &club, 8, 360.0, 0.0, 0.0, true, true, 0.03, 0.02, true)?;
        }
        WeaponPreset::SpikedClubSpikes => {
            // Forged iron bands + 10 sharp jagged bone/iron spikes bristling from the club head!
            for &z_band in &[0.52f32, 0.72f32] {
                let r = if z_band > 0.6 { 0.092 } else { 0.068 };
                let band = vec![
                    LoftRing { center: [0.0, 0.0, z_band - 0.022], rx: r, ry: r, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                    LoftRing { center: [0.0, 0.0, z_band + 0.022], rx: r, ry: r, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                ];
                build_faceted_loft(&mut local, &band, 8, 360.0, 0.0, 0.0, true, true, 0.0, 0.0, true)?;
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
                LoftRing { center: [0.0, 0.0, -0.10], rx: 0.092, ry: 0.092, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                LoftRing { center: [0.0, 0.0, -0.05], rx: 0.048, ry: 0.048, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                LoftRing { center: [0.0, 0.0, 0.00], rx: 0.022, ry: 0.022, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
            ];
            build_faceted_loft(&mut local, &roof, 4, 360.0, 45.0, 0.0, true, true, 0.02, 0.0, true)?;
            let base = vec![
                LoftRing { center: [0.0, 0.0, -0.32], rx: 0.078, ry: 0.078, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                LoftRing { center: [0.0, 0.0, -0.28], rx: 0.088, ry: 0.088, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
            ];
            build_faceted_loft(&mut local, &base, 4, 360.0, 45.0, 0.0, true, true, 0.0, 0.02, true)?;
            // 4 crisp corner struts
            for (sx, sy) in [(1.0f32, 1.0f32), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)] {
                let strut = vec![
                    LoftRing { center: [sx * 0.056, sy * 0.056, -0.28], rx: 0.011, ry: 0.011, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                    LoftRing { center: [sx * 0.060, sy * 0.060, -0.10], rx: 0.011, ry: 0.011, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                ];
                build_faceted_loft(&mut local, &strut, 4, 360.0, 0.0, 0.0, true, true, 0.0, 0.0, true)?;
            }
        }
        WeaponPreset::LanternCore => {
            let core = vec![
                LoftRing { center: [0.0, 0.0, -0.275], rx: 0.054, ry: 0.054, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
                LoftRing { center: [0.0, 0.0, -0.105], rx: 0.058, ry: 0.058, rot_deg: [0.0; 3], front_ridge: 0.0, back_ridge: 0.0, side_ridge: 0.0, pleat_count: 0, pleat_amp: 0.0, tatter_count: 0, tatter_amp: 0.0, flatten_back: 0.0 },
            ];
            build_faceted_loft(&mut local, &core, 4, 360.0, 45.0, 0.0, true, true, 0.0, 0.0, true)?;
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

// ---------------------------------------------------------------------------
// Public Entry Point
// ---------------------------------------------------------------------------

pub fn build_character_part(opts: &CharacterPartOptions) -> Result<PolyMesh, ModelError> {
    let mut pb = PartBuilder::new();
    match &opts.spec {
        CharacterPartSpec::FacetedLoft {
            rings,
            sides,
            arc_deg,
            arc_center_deg,
            thickness,
            cap_top,
            cap_bottom,
            top_point_offset,
            bottom_point_offset,
            flat_shaded,
        } => {
            build_faceted_loft(
                &mut pb,
                rings,
                *sides,
                *arc_deg,
                *arc_center_deg,
                *thickness,
                *cap_top,
                *cap_bottom,
                *top_point_offset,
                *bottom_point_offset,
                *flat_shaded,
            )?;
        }
        CharacterPartSpec::ArmorPlate {
            outline,
            center,
            rot_deg,
            thickness,
            bevel_inset,
            bevel_rise,
            center_ridge,
            bend_radius,
            flat_shaded,
        } => {
            build_armor_plate(
                &mut pb,
                outline,
                *center,
                *rot_deg,
                *thickness,
                *bevel_inset,
                *bevel_rise,
                *center_ridge,
                *bend_radius,
                *flat_shaded,
            )?;
        }
        CharacterPartSpec::FurTuftCluster {
            curve,
            tuft_count,
            layers,
            tuft_length,
            tuft_width,
            outward_dir,
            droop,
            seed,
        } => {
            build_fur_tuft_cluster(
                &mut pb,
                curve,
                *tuft_count,
                *layers,
                *tuft_length,
                *tuft_width,
                *outward_dir,
                *droop,
                *seed,
            )?;
        }
        CharacterPartSpec::StylizedWeapon {
            preset,
            origin,
            rot_deg,
            scale,
            notched,
        } => {
            build_stylized_weapon(&mut pb, *preset, *origin, *rot_deg, *scale, *notched)?;
        }
    }

    if opts.subdiv_levels > 0 {
        super::character_sculpt_mesh::subdivide_creased_triangles(
            &mut pb.positions,
            &mut pb.tris,
            opts.subdiv_levels,
            opts.crease_deg,
        );
    }
    if opts.mirror_x {
        pb.append_mirrored_x();
    }
    pb.into_polymesh(opts.material, opts.crease_deg)
}
