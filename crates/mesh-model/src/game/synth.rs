//! Procedural PBR material synthesizer (albedo, metallic-roughness, detail normal, AO).
use super::*;

/// Built-in procedural PBR material presets evaluated seamlessly in 3D object space.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum MaterialPreset {
    #[default]
    PaintedMetal,
    BrushedMetal,
    WeatheredStone,
    WoodGrain,
    Concrete,
    ScifiPanel,
}

/// Optional directional/weathering top-coat layer composited over the base material preset.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TopCoatKind {
    Snow,
    Moss,
    Dust,
    RustStreaks,
}

/// Parameters controlling deterministic procedural PBR texture synthesis in UV0 space.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct MaterialSynthOptions {
    pub preset: MaterialPreset,
    pub resolution: u32,
    pub scale: f32,
    pub seed: u32,
    pub base_color: Option<[f32; 3]>,
    pub secondary_color: Option<[f32; 3]>,
    pub wear_amount: f32,
    pub grime_amount: f32,
    pub bump_strength: f32,
    pub roughness_bias: f32,
    pub ao_samples: u32,
    pub dilation_px: u32,
    pub top_coat: Option<TopCoatKind>,
    pub top_coat_amount: f32,
    pub top_coat_threshold: f32,
}

impl Default for MaterialSynthOptions {
    fn default() -> Self {
        Self {
            preset: MaterialPreset::PaintedMetal,
            resolution: 256,
            scale: 4.0,
            seed: 42,
            base_color: None,
            secondary_color: None,
            wear_amount: 0.45,
            grime_amount: 0.35,
            bump_strength: 0.35,
            roughness_bias: 0.0,
            ao_samples: 12,
            dilation_px: 4,
            top_coat: None,
            top_coat_amount: 0.5,
            top_coat_threshold: 0.45,
        }
    }
}

/// Synthesized glTF-compatible PBR PNG maps and rasterization statistics.
#[derive(Clone, Debug, PartialEq)]
pub struct SynthesizedMaterialMaps {
    pub preset: MaterialPreset,
    pub resolution: u32,
    pub albedo_png: Vec<u8>,
    pub metallic_roughness_png: Vec<u8>,
    pub normal_png: Vec<u8>,
    pub ao_png: Vec<u8>,
    pub coverage: f32,
    pub mean_ao: f32,
    pub mean_roughness: f32,
    pub mean_metallic: f32,
    pub rasterized_texels: usize,
}

#[derive(Clone, Copy)]
struct EvalContext {
    preset: MaterialPreset,
    scale: f64,
    seed: u32,
    base_color: Option<[f64; 3]>,
    secondary_color: Option<[f64; 3]>,
    wear_amount: f64,
    grime_amount: f64,
    roughness_bias: f64,
    top_coat: Option<TopCoatKind>,
    top_coat_amount: f64,
    top_coat_threshold: f64,
}

#[derive(Clone, Copy)]
struct PbrSample {
    albedo: [f64; 3],
    roughness: f64,
    metallic: f64,
    height: f64,
}

const GRAD3: [[f64; 3]; 16] = [
    [1.0, 1.0, 0.0],
    [-1.0, 1.0, 0.0],
    [1.0, -1.0, 0.0],
    [-1.0, -1.0, 0.0],
    [1.0, 0.0, 1.0],
    [-1.0, 0.0, 1.0],
    [1.0, 0.0, -1.0],
    [-1.0, 0.0, -1.0],
    [0.0, 1.0, 1.0],
    [0.0, -1.0, 1.0],
    [0.0, 1.0, -1.0],
    [0.0, -1.0, -1.0],
    [1.0, 1.0, 0.0],
    [-1.0, 1.0, 0.0],
    [0.0, -1.0, 1.0],
    [0.0, -1.0, -1.0],
];

#[inline]
fn sub64(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn add64(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
fn scale64(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

#[inline]
fn normalize64(v: [f64; 3]) -> Option<[f64; 3]> {
    let len = dot(v, v).sqrt();
    if len.is_finite() && len > 1e-12 {
        Some([v[0] / len, v[1] / len, v[2] / len])
    } else {
        None
    }
}

#[inline]
fn orthonormal_basis(n: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let axis = if n[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let u = normalize64(cross(axis, n)).unwrap_or([1.0, 0.0, 0.0]);
    let v = cross(n, u);
    (u, v)
}

#[inline]
fn float_to_u8(v: f64) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

#[inline]
fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

#[inline]
fn lerp_rgb(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        lerp(a[0], b[0], t),
        lerp(a[1], b[1], t),
        lerp(a[2], b[2], t),
    ]
}

#[inline]
fn scale_rgb(c: [f64; 3], s: f64) -> [f64; 3] {
    [
        (c[0] * s).clamp(0.0, 1.0),
        (c[1] * s).clamp(0.0, 1.0),
        (c[2] * s).clamp(0.0, 1.0),
    ]
}

#[inline]
fn smoothstep(edge0: f64, edge1: f64, x: f64) -> f64 {
    let denom = edge1 - edge0;
    if denom.abs() <= 1e-12 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = ((x - edge0) / denom).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn fade(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

#[inline]
fn hash3_u32(ix: i32, iy: i32, iz: i32, seed: u32) -> u32 {
    let mut h = (ix as u32).wrapping_mul(0x9E37_79B1)
        ^ (iy as u32).wrapping_mul(0x85EB_CA77)
        ^ (iz as u32).wrapping_mul(0xC2B2_AE3D)
        ^ seed.wrapping_mul(0x27D4_EB2F);
    h ^= h >> 15;
    h = h.wrapping_mul(0x85EB_CA6B);
    h ^= h >> 13;
    h = h.wrapping_mul(0xC2B2_AE35);
    h ^= h >> 16;
    h
}

#[inline]
fn hash3_f64(ix: i32, iy: i32, iz: i32, seed: u32) -> f64 {
    f64::from(hash3_u32(ix, iy, iz, seed)) * (1.0 / 4_294_967_296.0)
}

#[inline]
fn grad_dot(cell: [i32; 3], delta: [f64; 3], seed: u32) -> f64 {
    let g = GRAD3[(hash3_u32(cell[0], cell[1], cell[2], seed) & 15) as usize];
    g[0] * delta[0] + g[1] * delta[1] + g[2] * delta[2]
}

/// Deterministic 3D gradient noise in `[0.0, 1.0]`.
fn noise3(p: [f64; 3], seed: u32) -> f64 {
    let x0 = p[0].floor() as i32;
    let y0 = p[1].floor() as i32;
    let z0 = p[2].floor() as i32;
    let fx = p[0] - f64::from(x0);
    let fy = p[1] - f64::from(y0);
    let fz = p[2] - f64::from(z0);
    let u = fade(fx);
    let v = fade(fy);
    let w = fade(fz);

    let x1 = x0.wrapping_add(1);
    let y1 = y0.wrapping_add(1);
    let z1 = z0.wrapping_add(1);

    let n000 = grad_dot([x0, y0, z0], [fx, fy, fz], seed);
    let n100 = grad_dot([x1, y0, z0], [fx - 1.0, fy, fz], seed);
    let n010 = grad_dot([x0, y1, z0], [fx, fy - 1.0, fz], seed);
    let n110 = grad_dot([x1, y1, z0], [fx - 1.0, fy - 1.0, fz], seed);
    let n001 = grad_dot([x0, y0, z1], [fx, fy, fz - 1.0], seed);
    let n101 = grad_dot([x1, y0, z1], [fx - 1.0, fy, fz - 1.0], seed);
    let n011 = grad_dot([x0, y1, z1], [fx, fy - 1.0, fz - 1.0], seed);
    let n111 = grad_dot([x1, y1, z1], [fx - 1.0, fy - 1.0, fz - 1.0], seed);

    let nx00 = lerp(n000, n100, u);
    let nx10 = lerp(n010, n110, u);
    let nx01 = lerp(n001, n101, u);
    let nx11 = lerp(n011, n111, u);

    let nxy0 = lerp(nx00, nx10, v);
    let nxy1 = lerp(nx01, nx11, v);

    let raw = lerp(nxy0, nxy1, w);
    (0.5 + 0.7 * raw).clamp(0.0, 1.0)
}

/// Multi-octave 3D fractional Brownian motion in `[0.0, 1.0]`.
fn fbm3(p: [f64; 3], seed: u32, octaves: u32) -> f64 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut norm = 0.0;
    let mut freq = 1.0;
    for oct in 0..octaves {
        let q = [p[0] * freq, p[1] * freq, p[2] * freq];
        let oct_seed = seed.wrapping_add(oct.wrapping_mul(0x9E37_79B9));
        sum += amp * noise3(q, oct_seed);
        norm += amp;
        freq *= 2.03;
        amp *= 0.5;
    }
    if norm > 0.0 {
        (sum / norm).clamp(0.0, 1.0)
    } else {
        0.5
    }
}

/// Deterministic 3D Worley/Voronoi cellular distances `(f1, f2 - f1)`.
fn voronoi3(p: [f64; 3], seed: u32) -> (f64, f64) {
    let ix = p[0].floor() as i32;
    let iy = p[1].floor() as i32;
    let iz = p[2].floor() as i32;
    let mut f1_sq = f64::INFINITY;
    let mut f2_sq = f64::INFINITY;
    for dz in -1..=1 {
        let cz = iz.wrapping_add(dz);
        for dy in -1..=1 {
            let cy = iy.wrapping_add(dy);
            for dx in -1..=1 {
                let cx = ix.wrapping_add(dx);
                let jx = hash3_f64(cx, cy, cz, seed);
                let jy = hash3_f64(cx, cy, cz, seed.wrapping_add(0x632B_E59B));
                let jz = hash3_f64(cx, cy, cz, seed.wrapping_add(0x8CB9_2BA7));
                let px = f64::from(cx) + 0.1 + 0.8 * jx;
                let py = f64::from(cy) + 0.1 + 0.8 * jy;
                let pz = f64::from(cz) + 0.1 + 0.8 * jz;
                let ddx = px - p[0];
                let ddy = py - p[1];
                let ddz = pz - p[2];
                let d2 = ddx * ddx + ddy * ddy + ddz * ddz;
                if d2 < f1_sq {
                    f2_sq = f1_sq;
                    f1_sq = d2;
                } else if d2 < f2_sq {
                    f2_sq = d2;
                }
            }
        }
    }
    let f1 = f1_sq.sqrt();
    let f2 = f2_sq.sqrt();
    (f1, (f2 - f1).max(0.0))
}

#[inline]
fn texel_angle(x: u32, y: u32, seed: u32) -> f64 {
    let mut h =
        x.wrapping_mul(0x9E37_79B9) ^ y.wrapping_mul(0x85EB_CA6B) ^ seed.wrapping_mul(0x27D4_EB2F);
    h ^= h >> 13;
    h = h.wrapping_mul(0xC2B2_AE35);
    h ^= h >> 16;
    (f64::from(h) / f64::from(u32::MAX)) * std::f64::consts::TAU
}

#[inline]
fn worker_count() -> usize {
    std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1)
        .clamp(1, 16)
}

#[inline]
fn to_norm_pos(pos: [f64; 3], bbox_center: [f64; 3], inv_diag: f64) -> [f64; 3] {
    [
        (pos[0] - bbox_center[0]) * inv_diag,
        (pos[1] - bbox_center[1]) * inv_diag,
        (pos[2] - bbox_center[2]) * inv_diag,
    ]
}

#[derive(Clone, Copy)]
struct TexelHit {
    tri: u32,
    b0: f64,
    b1: f64,
    b2: f64,
}

impl TexelHit {
    const EMPTY: Self = Self {
        tri: u32::MAX,
        b0: 0.0,
        b1: 0.0,
        b2: 0.0,
    };
}

#[derive(Clone, Copy)]
struct SynthTriData {
    p0: [f64; 3],
    p1: [f64; 3],
    p2: [f64; 3],
    n_g: [f64; 3],
    basis_u: [f64; 3],
    basis_v: [f64; 3],
    ns0: [f64; 3],
    ns1: [f64; 3],
    ns2: [f64; 3],
    k: [f64; 3],
    tri_t: [f64; 3],
    tri_sign: f64,
}

#[derive(Clone, Copy)]
struct BvhTri {
    p0: [f64; 3],
    e1: [f64; 3],
    e2: [f64; 3],
    min: [f64; 3],
    max: [f64; 3],
    centroid: [f64; 3],
    orig_idx: u32,
}

struct BvhNode {
    min: [f64; 3],
    max: [f64; 3],
    left_or_first: u32,
    right_or_count: u32,
    is_leaf: bool,
}

struct Bvh {
    nodes: Vec<BvhNode>,
    tris: Vec<BvhTri>,
}

impl Bvh {
    fn build(mut tris: Vec<BvhTri>) -> Self {
        let mut nodes = Vec::with_capacity(tris.len().saturating_mul(2).max(1));
        if !tris.is_empty() {
            let len = tris.len();
            Self::build_node(&mut nodes, &mut tris, 0, len, 0);
        }
        Self { nodes, tris }
    }

    fn build_node(
        nodes: &mut Vec<BvhNode>,
        tris: &mut [BvhTri],
        start: usize,
        len: usize,
        depth: u32,
    ) -> u32 {
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        let mut cmin = [f64::INFINITY; 3];
        let mut cmax = [f64::NEG_INFINITY; 3];
        for t in &tris[start..start + len] {
            for k in 0..3 {
                min[k] = min[k].min(t.min[k]);
                max[k] = max[k].max(t.max[k]);
                cmin[k] = cmin[k].min(t.centroid[k]);
                cmax[k] = cmax[k].max(t.centroid[k]);
            }
        }
        if len <= 4 || depth >= 48 {
            let idx = nodes.len() as u32;
            nodes.push(BvhNode {
                min,
                max,
                left_or_first: start as u32,
                right_or_count: len as u32,
                is_leaf: true,
            });
            return idx;
        }
        let ext = [cmax[0] - cmin[0], cmax[1] - cmin[1], cmax[2] - cmin[2]];
        let axis = if ext[0] >= ext[1] && ext[0] >= ext[2] {
            0
        } else if ext[1] >= ext[2] {
            1
        } else {
            2
        };
        let mid = len / 2;
        tris[start..start + len].select_nth_unstable_by(mid, |a, b| {
            a.centroid[axis]
                .total_cmp(&b.centroid[axis])
                .then_with(|| a.orig_idx.cmp(&b.orig_idx))
        });
        let idx = nodes.len() as u32;
        nodes.push(BvhNode {
            min,
            max,
            left_or_first: 0,
            right_or_count: 0,
            is_leaf: false,
        });
        let left = Self::build_node(nodes, tris, start, mid, depth + 1);
        let right = Self::build_node(nodes, tris, start + mid, len - mid, depth + 1);
        nodes[idx as usize].left_or_first = left;
        nodes[idx as usize].right_or_count = right;
        idx
    }

    fn closest_hit(&self, origin: [f64; 3], dir: [f64; 3], t_min: f64, t_max: f64) -> Option<f64> {
        if self.nodes.is_empty() {
            return None;
        }
        let mut best_t = t_max;
        let mut hit_any = false;
        let mut stack = [0u32; 64];
        let mut sp = 1usize;
        stack[0] = 0;
        while sp > 0 {
            sp -= 1;
            let node = &self.nodes[stack[sp] as usize];
            if !aabb_hit(node.min, node.max, origin, dir, t_min, best_t) {
                continue;
            }
            if node.is_leaf {
                let start = node.left_or_first as usize;
                let end = start + node.right_or_count as usize;
                for tri in &self.tris[start..end] {
                    if let Some(t) = intersect_tri(tri, origin, dir, t_min, best_t)
                        && (!hit_any || t < best_t)
                    {
                        best_t = t;
                        hit_any = true;
                    }
                }
            } else if sp + 2 <= stack.len() {
                stack[sp] = node.right_or_count;
                stack[sp + 1] = node.left_or_first;
                sp += 2;
            }
        }
        hit_any.then_some(best_t)
    }
}

#[inline]
fn aabb_hit(
    min: [f64; 3],
    max: [f64; 3],
    origin: [f64; 3],
    dir: [f64; 3],
    t_min: f64,
    t_max: f64,
) -> bool {
    let mut lo = t_min;
    let mut hi = t_max;
    for k in 0..3 {
        if dir[k].abs() <= 1e-15 {
            if origin[k] < min[k] || origin[k] > max[k] {
                return false;
            }
        } else {
            let inv = 1.0 / dir[k];
            let mut t0 = (min[k] - origin[k]) * inv;
            let mut t1 = (max[k] - origin[k]) * inv;
            if t0 > t1 {
                std::mem::swap(&mut t0, &mut t1);
            }
            lo = lo.max(t0);
            hi = hi.min(t1);
            if lo > hi {
                return false;
            }
        }
    }
    true
}

#[inline]
fn intersect_tri(
    tri: &BvhTri,
    origin: [f64; 3],
    dir: [f64; 3],
    t_min: f64,
    t_max: f64,
) -> Option<f64> {
    let pvec = cross(dir, tri.e2);
    let det = dot(tri.e1, pvec);
    if det.abs() <= 1e-12 {
        return None;
    }
    let inv_det = 1.0 / det;
    let tvec = sub64(origin, tri.p0);
    let u = dot(tvec, pvec) * inv_det;
    if !(-1e-7..=1.0 + 1e-7).contains(&u) {
        return None;
    }
    let qvec = cross(tvec, tri.e1);
    let v = dot(dir, qvec) * inv_det;
    if v < -1e-7 || u + v > 1.0 + 1e-7 {
        return None;
    }
    let t = dot(tri.e2, qvec) * inv_det;
    (t_min..=t_max).contains(&t).then_some(t)
}

fn build_mesh_bvh(triangulation: &Triangulation) -> Bvh {
    let tri_count = triangulation.mesh.triangles.len();
    let mut bvh_tris = Vec::with_capacity(tri_count);
    for (ti, tri) in triangulation.mesh.triangles.iter().enumerate() {
        let p0 = triangulation.mesh.positions[tri[0] as usize].map(f64::from);
        let p1 = triangulation.mesh.positions[tri[1] as usize].map(f64::from);
        let p2 = triangulation.mesh.positions[tri[2] as usize].map(f64::from);
        let e1 = sub64(p1, p0);
        let e2 = sub64(p2, p0);
        let cr = cross(e1, e2);
        if dot(cr, cr) <= 1e-24 {
            continue;
        }
        let min = [
            p0[0].min(p1[0]).min(p2[0]),
            p0[1].min(p1[1]).min(p2[1]),
            p0[2].min(p1[2]).min(p2[2]),
        ];
        let max = [
            p0[0].max(p1[0]).max(p2[0]),
            p0[1].max(p1[1]).max(p2[1]),
            p0[2].max(p1[2]).max(p2[2]),
        ];
        let centroid = [
            (p0[0] + p1[0] + p2[0]) / 3.0,
            (p0[1] + p1[1] + p2[1]) / 3.0,
            (p0[2] + p1[2] + p2[2]) / 3.0,
        ];
        bvh_tris.push(BvhTri {
            p0,
            e1,
            e2,
            min,
            max,
            centroid,
            orig_idx: ti as u32,
        });
    }
    Bvh::build(bvh_tris)
}

fn cosine_hemisphere_samples(count: u32) -> Vec<[f64; 3]> {
    let golden_angle = std::f64::consts::PI * (3.0 - 5.0_f64.sqrt());
    let lz_min_sq = 0.08_f64 * 0.08_f64;
    let mut dirs = Vec::with_capacity(count as usize);
    for i in 0..count {
        let u = (f64::from(i) + 0.5) / f64::from(count);
        let z_sq = lz_min_sq + (1.0 - lz_min_sq) * (1.0 - u);
        let lz = z_sq.sqrt();
        let r = (1.0 - z_sq).max(0.0).sqrt();
        let phi = golden_angle * (f64::from(i) + 0.5);
        let (s, c) = phi.sin_cos();
        dirs.push([r * c, r * s, lz]);
    }
    dirs
}

fn compute_vertex_curvatures(
    mesh: &PolyMesh,
    triangulation: &Triangulation,
) -> Result<Vec<f64>, ModelError> {
    let num_verts = triangulation.mesh.positions.len();
    let mut v_normals = vec![[0.0_f64; 3]; num_verts];
    for tri in &triangulation.mesh.triangles {
        let idx = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
        let p0 = triangulation.mesh.positions[idx[0]].map(f64::from);
        let p1 = triangulation.mesh.positions[idx[1]].map(f64::from);
        let p2 = triangulation.mesh.positions[idx[2]].map(f64::from);
        let n = cross(sub64(p1, p0), sub64(p2, p0));
        for vi in idx {
            v_normals[vi][0] += n[0];
            v_normals[vi][1] += n[1];
            v_normals[vi][2] += n[2];
        }
    }

    let vid_to_idx: BTreeMap<VertexId, usize> = triangulation
        .vertex_ids
        .iter()
        .enumerate()
        .map(|(i, &vid)| (vid, i))
        .collect();
    let mut neighbors = vec![BTreeSet::<usize>::new(); num_verts];
    for face in mesh.faces.values() {
        face.for_each_boundary_edge(|[va, vb]| {
            if let (Some(&ia), Some(&ib)) = (vid_to_idx.get(&va), vid_to_idx.get(&vb))
                && ia != ib
            {
                neighbors[ia].insert(ib);
                neighbors[ib].insert(ia);
            }
        })?;
    }

    let mut curvatures = vec![0.0_f64; num_verts];
    for vi in 0..num_verts {
        let Some(n_v) = normalize64(v_normals[vi]) else {
            continue;
        };
        if neighbors[vi].is_empty() {
            continue;
        }
        let v_pos = triangulation.mesh.positions[vi].map(f64::from);
        let mut offset_sum = [0.0_f64; 3];
        let mut edge_len_sum = 0.0_f64;
        for &ni in &neighbors[vi] {
            let diff = sub64(triangulation.mesh.positions[ni].map(f64::from), v_pos);
            offset_sum[0] += diff[0];
            offset_sum[1] += diff[1];
            offset_sum[2] += diff[2];
            edge_len_sum += dot(diff, diff).sqrt();
        }
        if edge_len_sum > 1e-12 {
            // Convex exposed edges yield positive curvature; concave crevices yield negative.
            curvatures[vi] = (-dot(offset_sum, n_v) / edge_len_sum).clamp(-1.0, 1.0);
        }
    }
    Ok(curvatures)
}

fn mesh_bbox(positions: &[[f32; 3]]) -> ([f64; 3], f64) {
    let mut bbox_min = [f64::INFINITY; 3];
    let mut bbox_max = [f64::NEG_INFINITY; 3];
    for p in positions {
        for k in 0..3 {
            let v = f64::from(p[k]);
            bbox_min[k] = bbox_min[k].min(v);
            bbox_max[k] = bbox_max[k].max(v);
        }
    }
    let center = [
        0.5 * (bbox_min[0] + bbox_max[0]),
        0.5 * (bbox_min[1] + bbox_max[1]),
        0.5 * (bbox_min[2] + bbox_max[2]),
    ];
    let diag_vec = sub64(bbox_max, bbox_min);
    let diag = dot(diag_vec, diag_vec).sqrt();
    (center, diag)
}

fn evaluate_preset(
    pos_obj: [f64; 3],
    normal: [f64; 3],
    ao: f64,
    curv: f64,
    ctx: &EvalContext,
) -> PbrSample {
    let p = scale64(pos_obj, ctx.scale);
    let seed = ctx.seed;
    let convex = curv.clamp(0.0, 1.0);
    let concave = (-curv).clamp(0.0, 1.0);
    let occlusion = (1.0 - ao).clamp(0.0, 1.0);

    let base_sample = match ctx.preset {
        MaterialPreset::PaintedMetal => {
            let base = ctx.base_color.unwrap_or([0.20, 0.34, 0.48]);
            let secondary = ctx.secondary_color.unwrap_or([0.76, 0.78, 0.80]);
            let chip_fbm = fbm3(scale64(p, 1.4), seed, 4);
            let (vf1, vedge) = voronoi3(scale64(p, 2.2), seed ^ 0x1111_2222);
            let micro = fbm3(scale64(p, 6.5), seed ^ 0x3333_4444, 3);

            let flake_edge = 1.0 - smoothstep(0.0, 0.28, vedge);
            let wear_signal = convex * 0.85 + (chip_fbm - 0.35) * 0.55 + flake_edge * 0.25;
            let wear_mask = (smoothstep(0.42, 0.72, wear_signal) * ctx.wear_amount).clamp(0.0, 1.0);

            let cavity = occlusion + concave * 0.45;
            let grime =
                (smoothstep(0.10, 0.65, cavity) * (0.65 + 0.35 * chip_fbm) * ctx.grime_amount)
                    .clamp(0.0, 1.0);

            let paint_col = scale_rgb(base, 0.92 + 0.16 * micro);
            let metal_col = scale_rgb(secondary, 0.94 + 0.12 * vf1.min(1.0));
            let albedo = lerp_rgb(
                lerp_rgb(paint_col, metal_col, wear_mask),
                [0.08, 0.07, 0.06],
                grime * 0.75,
            );
            let metallic = (lerp(0.15, 0.92, wear_mask) * (1.0 - grime * 0.65)).clamp(0.0, 1.0);
            let roughness = (lerp(0.38, 0.22, wear_mask)
                + (micro - 0.5) * 0.06
                + grime * 0.42
                + ctx.roughness_bias)
                .clamp(0.04, 1.0);
            let height = (1.0 - wear_mask) * 0.35 + (micro - 0.5) * 0.08 * (1.0 - wear_mask * 0.5)
                - grime * 0.04;
            PbrSample {
                albedo,
                roughness,
                metallic,
                height,
            }
        }
        MaterialPreset::BrushedMetal => {
            let base = ctx.base_color.unwrap_or([0.72, 0.75, 0.78]);
            let secondary = ctx.secondary_color.unwrap_or([0.52, 0.56, 0.60]);
            let p_brush = [p[0] * 0.35, p[1] * 6.0, p[2] * 6.0];
            let streaks = fbm3(p_brush, seed, 4);
            let fine = fbm3(
                [p[0] * 0.70, p[1] * 14.0, p[2] * 14.0],
                seed ^ 0x5555_6666,
                2,
            );

            let edge_polish = (smoothstep(0.25, 0.75, convex) * ctx.wear_amount).clamp(0.0, 1.0);
            let cavity = occlusion + concave * 0.40;
            let grime = (smoothstep(0.12, 0.70, cavity) * ctx.grime_amount).clamp(0.0, 1.0);

            let mut albedo = lerp_rgb(secondary, base, (0.35 + 0.65 * streaks).clamp(0.0, 1.0));
            albedo = lerp_rgb(albedo, [0.90, 0.92, 0.95], edge_polish * 0.25);
            albedo = lerp_rgb(albedo, [0.12, 0.12, 0.11], grime * 0.65);

            let metallic = (lerp(0.90, 0.96, streaks) - grime * 0.12).clamp(0.0, 1.0);
            let roughness = (lerp(0.20, 0.38, 1.0 - streaks) + (fine - 0.5) * 0.06
                - edge_polish * 0.06
                + grime * 0.35
                + ctx.roughness_bias)
                .clamp(0.04, 1.0);
            let height = streaks * 0.18 + fine * 0.08;
            PbrSample {
                albedo,
                roughness,
                metallic,
                height,
            }
        }
        MaterialPreset::WeatheredStone => {
            let base = ctx.base_color.unwrap_or([0.48, 0.46, 0.42]);
            let secondary = ctx.secondary_color.unwrap_or([0.26, 0.36, 0.22]);
            let macro_n = fbm3(scale64(p, 0.85), seed, 4);
            let detail_n = fbm3(scale64(p, 3.2), seed ^ 0x7777_8888, 3);
            let (vf1, vedge) = voronoi3(scale64(p, 1.6), seed ^ 0x2222_9999);

            let crack_mask = 1.0 - smoothstep(0.02, 0.14, vedge);
            let edge_wear = (smoothstep(0.20, 0.70, convex) * ctx.wear_amount).clamp(0.0, 1.0);
            let cavity = occlusion * 0.80 + concave * 0.50 + crack_mask * 0.35;
            let moss_mask = (smoothstep(0.18, 0.68, cavity + (macro_n - 0.45) * 0.45)
                * ctx.grime_amount)
                .clamp(0.0, 1.0);

            let mut stone_col = scale_rgb(base, 0.78 + 0.32 * macro_n + 0.14 * detail_n);
            stone_col = lerp_rgb(stone_col, scale_rgb(base, 1.32), edge_wear * 0.55);
            stone_col = scale_rgb(stone_col, 1.0 - crack_mask * 0.45);
            let albedo = lerp_rgb(
                stone_col,
                scale_rgb(secondary, 0.85 + 0.30 * detail_n),
                moss_mask * 0.82,
            );

            let metallic = 0.0;
            let roughness = (lerp(
                0.78,
                0.96,
                (0.50 * detail_n + 0.30 * crack_mask + 0.20 * moss_mask).clamp(0.0, 1.0),
            ) - edge_wear * 0.05
                + ctx.roughness_bias)
                .clamp(0.04, 1.0);
            let height =
                macro_n * 0.45 + detail_n * 0.22 + (1.0 - vf1.min(1.0)) * 0.12 - crack_mask * 0.35;
            PbrSample {
                albedo,
                roughness,
                metallic,
                height,
            }
        }
        MaterialPreset::WoodGrain => {
            let base = ctx.base_color.unwrap_or([0.52, 0.34, 0.18]);
            let secondary = ctx.secondary_color.unwrap_or([0.28, 0.16, 0.08]);
            let warp = (fbm3(scale64(p, 1.1), seed, 3) - 0.5) * 0.85;
            let radial = p[0].hypot(p[1]) + warp;
            let ring_wave = (radial * 18.0).sin() * 0.5 + 0.5;
            let rings = smoothstep(0.15, 0.88, ring_wave);
            let fiber = fbm3([p[0] * 8.0, p[1] * 8.0, p[2] * 0.65], seed ^ 0x4444_AAAA, 3);

            let edge_wear = (smoothstep(0.25, 0.75, convex) * ctx.wear_amount).clamp(0.0, 1.0);
            let cavity = occlusion + concave * 0.40;
            let grime = (smoothstep(0.15, 0.70, cavity) * ctx.grime_amount).clamp(0.0, 1.0);

            let mut wood = lerp_rgb(
                secondary,
                base,
                (rings * 0.72 + fiber * 0.28).clamp(0.0, 1.0),
            );
            wood = lerp_rgb(wood, scale_rgb(base, 1.20), edge_wear * 0.30);
            let albedo = lerp_rgb(wood, [0.10, 0.07, 0.05], grime * 0.65);

            let metallic = 0.0;
            let roughness = (lerp(
                0.52,
                0.78,
                (1.0 - rings * 0.55 + (fiber - 0.5) * 0.30).clamp(0.0, 1.0),
            ) - edge_wear * 0.08
                + grime * 0.20
                + ctx.roughness_bias)
                .clamp(0.04, 1.0);
            let height = rings * 0.22 + fiber * 0.14;
            PbrSample {
                albedo,
                roughness,
                metallic,
                height,
            }
        }
        MaterialPreset::Concrete => {
            let base = ctx.base_color.unwrap_or([0.58, 0.57, 0.54]);
            let secondary = ctx.secondary_color.unwrap_or([0.38, 0.37, 0.35]);
            let blotch = fbm3(scale64(p, 0.75), seed, 4);
            let speckle = fbm3(scale64(p, 11.0), seed ^ 0x9999_1111, 3);
            let (vf1, _vedge) = voronoi3(scale64(p, 4.5), seed ^ 0xBBBB_3333);

            let pore = 1.0 - smoothstep(0.0, 0.22, vf1);
            let edge_wear = (smoothstep(0.25, 0.75, convex) * ctx.wear_amount).clamp(0.0, 1.0);
            let cavity = occlusion + concave * 0.45;
            let grime = (smoothstep(0.12, 0.68, cavity + (1.0 - blotch) * 0.25) * ctx.grime_amount)
                .clamp(0.0, 1.0);

            let mut col = lerp_rgb(
                secondary,
                base,
                (0.30 + 0.55 * blotch + 0.25 * (speckle - 0.5)).clamp(0.0, 1.0),
            );
            col = lerp_rgb(col, scale_rgb(base, 1.18), edge_wear * 0.40);
            col = scale_rgb(col, 1.0 - pore * 0.35);
            let albedo = lerp_rgb(col, [0.16, 0.16, 0.15], grime * 0.55);

            let metallic = 0.0;
            let roughness = (lerp(
                0.80,
                0.98,
                (0.45 * speckle + 0.35 * pore + 0.20 * grime).clamp(0.0, 1.0),
            ) + ctx.roughness_bias)
                .clamp(0.04, 1.0);
            let height = blotch * 0.18 + speckle * 0.14 - pore * 0.32;
            PbrSample {
                albedo,
                roughness,
                metallic,
                height,
            }
        }
        MaterialPreset::ScifiPanel => {
            let base = ctx.base_color.unwrap_or([0.24, 0.28, 0.33]);
            let secondary = ctx.secondary_color.unwrap_or([0.70, 0.74, 0.78]);
            let gp = [p[0] * 1.25 + 0.37, p[1] * 1.25 + 0.37, p[2] * 1.25 + 0.37];
            let mut seam = 0.0_f64;
            let mut bevel = 0.0_f64;
            for k in 0..3 {
                let axis_vis = 1.0 - smoothstep(0.68, 0.94, normal[k].abs());
                let f = gp[k].rem_euclid(1.0);
                let d = f.min(1.0 - f);
                let s = (1.0 - smoothstep(0.018, 0.042, d)) * axis_vis;
                let b = (1.0 - smoothstep(0.042, 0.085, d)) * axis_vis;
                seam = seam.max(s);
                bevel = bevel.max(b);
            }
            let panel_val = hash3_f64(
                gp[0].floor() as i32,
                gp[1].floor() as i32,
                gp[2].floor() as i32,
                seed ^ 0xC0DE_1234,
            );
            let micro = fbm3(scale64(p, 5.0), seed, 3);

            let edge_signal =
                convex * 0.90 + (bevel - seam).max(0.0) * 0.35 + (micro - 0.40) * 0.35;
            let wear_mask = (smoothstep(0.32, 0.68, edge_signal) * ctx.wear_amount).clamp(0.0, 1.0);
            let cavity = occlusion + concave * 0.40 + seam * 0.70;
            let grime = (smoothstep(0.12, 0.72, cavity) * ctx.grime_amount).clamp(0.0, 1.0);

            let panel_col = scale_rgb(base, 0.92 + 0.16 * panel_val + 0.08 * (micro - 0.5));
            let mut col = lerp_rgb(panel_col, secondary, wear_mask);
            col = scale_rgb(col, 1.0 - seam * 0.62);
            let albedo = lerp_rgb(col, [0.06, 0.07, 0.08], grime * 0.60);

            let metallic = (lerp(
                0.72,
                0.92,
                (wear_mask * 0.65 + (1.0 - seam) * 0.35).clamp(0.0, 1.0),
            ) * (1.0 - grime * 0.25))
                .clamp(0.0, 1.0);
            let roughness = (lerp(
                0.26,
                0.52,
                ((1.0 - wear_mask) * 0.55 + seam * 0.35 + (micro - 0.5) * 0.15).clamp(0.0, 1.0),
            ) + grime * 0.22
                + ctx.roughness_bias)
                .clamp(0.04, 1.0);
            let height = (1.0 - bevel * 0.25 - seam * 0.55) * 0.50 + (micro - 0.5) * 0.05;
            PbrSample {
                albedo,
                roughness,
                metallic,
                height,
            }
        }
    };

    if ctx.top_coat.is_none() || ctx.top_coat_amount <= 0.0 {
        return base_sample;
    }

    apply_top_coat(base_sample, p, normal, ao, curv, ctx)
}

fn apply_top_coat(
    base: PbrSample,
    p: [f64; 3],
    n: [f64; 3],
    ao: f64,
    curv: f64,
    ctx: &EvalContext,
) -> PbrSample {
    let Some(coat) = ctx.top_coat else {
        return base;
    };
    let amount = ctx.top_coat_amount;
    if amount <= 0.0 {
        return base;
    }
    let threshold = ctx.top_coat_threshold;
    let seed = ctx.seed;

    let (mask, coat_albedo, coat_roughness, coat_metallic, height_delta) = match coat {
        TopCoatKind::Snow => {
            let fbm = fbm3(scale64(p, 1.35), seed.wrapping_add(37), 4);
            let micro = fbm3(scale64(p, 6.0), seed.wrapping_add(53), 3);
            let mask = (smoothstep(
                threshold - 0.12,
                threshold + 0.18,
                n[2] + (fbm - 0.5) * 0.25,
            ) * amount)
                .clamp(0.0, 1.0);
            (
                mask,
                [0.92, 0.95, 0.98],
                0.66 + 0.12 * micro,
                0.0,
                (0.18 + 0.08 * (micro - 0.5)) * mask,
            )
        }
        TopCoatKind::Moss => {
            let fbm = fbm3(scale64(p, 1.35), seed.wrapping_add(37), 4);
            let micro = fbm3(scale64(p, 6.0), seed.wrapping_add(53), 3);
            let mask = (smoothstep(
                threshold - 0.18,
                threshold + 0.22,
                n[2] + (1.0 - ao) * 0.35 + (fbm - 0.5) * 0.35,
            ) * amount)
                .clamp(0.0, 1.0);
            (
                mask,
                [
                    (0.15 + 0.10 * fbm).clamp(0.0, 1.0),
                    (0.33 + 0.10 * micro).clamp(0.0, 1.0),
                    0.12,
                ],
                0.86 + 0.08 * micro,
                0.0,
                (0.10 + 0.06 * (micro - 0.5)) * mask,
            )
        }
        TopCoatKind::Dust => {
            let fbm = fbm3(scale64(p, 1.35), seed.wrapping_add(37), 4);
            let mask = (smoothstep(
                threshold - 0.2,
                threshold + 0.25,
                n[2] * 0.8 + (1.0 - ao) * 0.35 + (fbm - 0.5) * 0.2,
            ) * amount)
                .clamp(0.0, 1.0);
            (
                mask,
                [0.66, 0.61, 0.53],
                0.90,
                0.0,
                (0.04 + 0.03 * (fbm - 0.5)) * mask,
            )
        }
        TopCoatKind::RustStreaks => {
            let fbm = fbm3(
                [p[0] * 3.5, p[1] * 3.5, p[2] * 0.55],
                seed.wrapping_add(71),
                4,
            );
            let side_upper_bias = 1.0 - (-n[2]).max(0.0) * 0.5;
            let signal = (fbm + curv.max(0.0) * 0.45 + (1.0 - ao) * 0.45) * side_upper_bias;
            let mask =
                (smoothstep(threshold - 0.15, threshold + 0.25, signal) * amount).clamp(0.0, 1.0);
            (
                mask,
                [
                    (0.42 + 0.14 * fbm).clamp(0.0, 1.0),
                    (0.17 + 0.09 * fbm).clamp(0.0, 1.0),
                    0.07,
                ],
                0.84,
                0.08,
                -0.05 * mask,
            )
        }
    };

    PbrSample {
        albedo: lerp_rgb(base.albedo, coat_albedo, mask),
        roughness: lerp(base.roughness, coat_roughness, mask).clamp(0.04, 1.0),
        metallic: lerp(base.metallic, coat_metallic, mask).clamp(0.0, 1.0),
        height: base.height + height_delta,
    }
}

fn dilate_four_maps(res: usize, passes: u32, filled: &mut [bool], mut buffers: [&mut [u8]; 4]) {
    if passes == 0 {
        return;
    }
    let total = res * res;
    let mut next_filled = vec![false; total];
    let mut next_bufs: [Vec<u8>; 4] = std::array::from_fn(|i| buffers[i].to_vec());

    for _ in 0..passes {
        next_filled.copy_from_slice(filled);
        for (next_buf, buf) in next_bufs.iter_mut().zip(&buffers) {
            next_buf.copy_from_slice(buf);
        }

        let mut any_changed = false;
        for y in 0..res {
            let y_lo = y.saturating_sub(1);
            let y_hi = (y + 1).min(res - 1);
            for x in 0..res {
                let idx = y * res + x;
                if filled[idx] {
                    continue;
                }
                let x_lo = x.saturating_sub(1);
                let x_hi = (x + 1).min(res - 1);
                let mut count = 0u32;
                let mut acc = [[0u32; 3]; 4];

                for ny in y_lo..=y_hi {
                    let row = ny * res;
                    for nx in x_lo..=x_hi {
                        if nx == x && ny == y {
                            continue;
                        }
                        let nidx = row + nx;
                        if !filled[nidx] {
                            continue;
                        }
                        count += 1;
                        let off = nidx * 3;
                        for (b_acc, buf) in acc.iter_mut().zip(&buffers) {
                            b_acc[0] += u32::from(buf[off]);
                            b_acc[1] += u32::from(buf[off + 1]);
                            b_acc[2] += u32::from(buf[off + 2]);
                        }
                    }
                }
                if count == 0 {
                    continue;
                }
                any_changed = true;
                next_filled[idx] = true;
                let off = idx * 3;
                let half = count / 2;
                for (b_acc, next_buf) in acc.iter().zip(&mut next_bufs) {
                    next_buf[off] = ((b_acc[0] + half) / count) as u8;
                    next_buf[off + 1] = ((b_acc[1] + half) / count) as u8;
                    next_buf[off + 2] = ((b_acc[2] + half) / count) as u8;
                }
            }
        }

        filled.copy_from_slice(&next_filled);
        for (buf, next_buf) in buffers.iter_mut().zip(&next_bufs) {
            buf.copy_from_slice(next_buf);
        }
        if !any_changed {
            break;
        }
    }
}

fn encode_rgb_png(resolution: u32, rgb: &[u8]) -> Result<Vec<u8>, ModelError> {
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, resolution, resolution);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| invalid(format!("failed to write PNG header: {e}")))?;
        writer
            .write_image_data(rgb)
            .map_err(|e| invalid(format!("failed to encode PNG image: {e}")))?;
    }
    Ok(bytes)
}

fn validate_color_opt(color: Option<[f32; 3]>, field: &str) -> Result<(), ModelError> {
    if let Some(c) = color
        && c.iter()
            .any(|ch| !ch.is_finite() || !(0.0..=1.0).contains(ch))
    {
        return Err(invalid(format!(
            "material synth {field} channels must be finite in 0.0..=1.0"
        )));
    }
    Ok(())
}

fn validate_synth_options(options: &MaterialSynthOptions) -> Result<(), ModelError> {
    if !(64..=1024).contains(&options.resolution) {
        return Err(invalid("material synth resolution must be in 64..=1024"));
    }
    if !options.scale.is_finite() || !(0.1..=64.0).contains(&options.scale) {
        return Err(invalid("material synth scale must be finite in 0.1..=64.0"));
    }
    if !options.wear_amount.is_finite() || !(0.0..=1.0).contains(&options.wear_amount) {
        return Err(invalid(
            "material synth wear_amount must be finite in 0.0..=1.0",
        ));
    }
    if !options.grime_amount.is_finite() || !(0.0..=1.0).contains(&options.grime_amount) {
        return Err(invalid(
            "material synth grime_amount must be finite in 0.0..=1.0",
        ));
    }
    if !options.bump_strength.is_finite() || !(0.0..=2.0).contains(&options.bump_strength) {
        return Err(invalid(
            "material synth bump_strength must be finite in 0.0..=2.0",
        ));
    }
    if !options.roughness_bias.is_finite() || !(-0.5..=0.5).contains(&options.roughness_bias) {
        return Err(invalid(
            "material synth roughness_bias must be finite in -0.5..=0.5",
        ));
    }
    if !(4..=64).contains(&options.ao_samples) {
        return Err(invalid("material synth ao_samples must be in 4..=64"));
    }
    if options.dilation_px > 16 {
        return Err(invalid("material synth dilation_px must be in 0..=16"));
    }
    if !options.top_coat_amount.is_finite() || !(0.0..=1.0).contains(&options.top_coat_amount) {
        return Err(invalid(
            "material synth top_coat_amount must be finite in 0.0..=1.0",
        ));
    }
    if !options.top_coat_threshold.is_finite()
        || !(-1.0..=1.0).contains(&options.top_coat_threshold)
    {
        return Err(invalid(
            "material synth top_coat_threshold must be finite in -1.0..=1.0",
        ));
    }
    validate_color_opt(options.base_color, "base_color")?;
    validate_color_opt(options.secondary_color, "secondary_color")?;
    Ok(())
}

/// Synthesize deterministic procedural PBR texture maps (albedo, metallic-roughness,
/// tangent-space detail normal, ambient occlusion) into UV0 space as RGB 8-bit PNGs.
pub fn synthesize_pbr_material(
    mesh: &PolyMesh,
    options: &MaterialSynthOptions,
) -> Result<SynthesizedMaterialMaps, ModelError> {
    synthesize_pbr_material_with_workers(mesh, options, worker_count())
}

fn synthesize_pbr_material_with_workers(
    mesh: &PolyMesh,
    options: &MaterialSynthOptions,
    workers: usize,
) -> Result<SynthesizedMaterialMaps, ModelError> {
    validate_synth_options(options)?;
    if mesh.faces.is_empty() || mesh.vertices.is_empty() {
        return Err(invalid("material synthesis requires a nonempty mesh"));
    }
    validate(mesh)?;

    let (triangulation, corner_normals) = crate::shading::triangulate_with_corner_normals(mesh)?;
    let tri_count = triangulation.mesh.triangles.len();
    if tri_count == 0 || corner_normals.len() != tri_count {
        return Err(invalid(
            "material synthesis triangulation/attribute count mismatch",
        ));
    }

    let (bbox_center, bbox_diag) = mesh_bbox(&triangulation.mesh.positions);
    let safe_diag = bbox_diag.max(1e-4);
    let inv_diag = 1.0 / safe_diag;
    let ao_radius = (0.35 * safe_diag).max(1e-4);
    let ray_eps = 1e-4 * bbox_diag.max(1e-3);
    let eps_norm = 0.004_f64;
    let eps_world = eps_norm * safe_diag;

    let bvh = build_mesh_bvh(&triangulation);
    let vertex_curvatures = compute_vertex_curvatures(mesh, &triangulation)?;
    let hemi_dirs = cosine_hemisphere_samples(options.ao_samples);

    let ctx = EvalContext {
        preset: options.preset,
        scale: f64::from(options.scale),
        seed: options.seed,
        base_color: options.base_color.map(|c| c.map(f64::from)),
        secondary_color: options.secondary_color.map(|c| c.map(f64::from)),
        wear_amount: f64::from(options.wear_amount),
        grime_amount: f64::from(options.grime_amount),
        roughness_bias: f64::from(options.roughness_bias),
        top_coat: options.top_coat,
        top_coat_amount: f64::from(options.top_coat_amount),
        top_coat_threshold: f64::from(options.top_coat_threshold),
    };
    let bump_strength = f64::from(options.bump_strength);

    let res = options.resolution as usize;
    let res_f = f64::from(options.resolution);
    let total_texels = res * res;
    let mut filled = vec![false; total_texels];
    let mut texel_hits = vec![TexelHit::EMPTY; total_texels];
    let mut tri_data = Vec::with_capacity(tri_count);
    let mut albedo_buf = vec![128u8; total_texels * 3];
    let mut mr_buf = vec![0u8; total_texels * 3];
    for px in mr_buf.as_chunks_mut::<3>().0 {
        px[0] = 255;
        px[1] = 180;
        px[2] = 0;
    }
    let mut norm_buf = vec![0u8; total_texels * 3];
    for px in norm_buf.as_chunks_mut::<3>().0 {
        px[0] = 128;
        px[1] = 128;
        px[2] = 255;
    }
    let mut ao_buf = vec![255u8; total_texels * 3];

    // Pass 1 (single-threaded): deterministic UV triangle rasterization with exact f64 barycentrics.
    let mut rasterized_texels = 0usize;
    let res_i = res as i64;
    for (ti, tri) in triangulation.mesh.triangles.iter().enumerate() {
        let idx0 = tri[0] as usize;
        let idx1 = tri[1] as usize;
        let idx2 = tri[2] as usize;
        let p0 = triangulation.mesh.positions[idx0].map(f64::from);
        let p1 = triangulation.mesh.positions[idx1].map(f64::from);
        let p2 = triangulation.mesh.positions[idx2].map(f64::from);
        let e1 = sub64(p1, p0);
        let e2 = sub64(p2, p0);
        let Some(n_g) = normalize64(cross(e1, e2)) else {
            continue;
        };

        let uv = triangulation.mesh.corner_uvs[ti];
        let uv0 = [f64::from(uv[0][0]), f64::from(uv[0][1])];
        let uv1 = [f64::from(uv[1][0]), f64::from(uv[1][1])];
        let uv2 = [f64::from(uv[2][0]), f64::from(uv[2][1])];

        let du1 = uv1[0] - uv0[0];
        let dv1 = uv1[1] - uv0[1];
        let du2 = uv2[0] - uv0[0];
        let dv2 = uv2[1] - uv0[1];
        let denom = du1 * dv2 - dv1 * du2;
        if denom.abs() <= 1e-14 {
            continue;
        }
        let inv_denom = 1.0 / denom;

        let min_u = uv0[0].min(uv1[0]).min(uv2[0]);
        let max_u = uv0[0].max(uv1[0]).max(uv2[0]);
        let min_v = uv0[1].min(uv1[1]).min(uv2[1]);
        let max_v = uv0[1].max(uv1[1]).max(uv2[1]);
        if max_u < 0.0 || min_u > 1.0 || max_v < 0.0 || min_v > 1.0 {
            continue;
        }

        let x_min = ((min_u * res_f).floor() as i64 - 1).clamp(0, res_i - 1) as usize;
        let x_max = ((max_u * res_f).ceil() as i64 + 1).clamp(0, res_i - 1) as usize;
        let y_min = ((min_v * res_f).floor() as i64 - 1).clamp(0, res_i - 1) as usize;
        let y_max = ((max_v * res_f).ceil() as i64 + 1).clamp(0, res_i - 1) as usize;

        let mut data_idx: Option<u32> = None;
        for y in y_min..=y_max {
            let pv = (y as f64 + 0.5) / res_f;
            let dv = pv - uv0[1];
            let row = y * res;
            for x in x_min..=x_max {
                let texel_idx = row + x;
                if filled[texel_idx] {
                    continue;
                }
                let pu = (x as f64 + 0.5) / res_f;
                let du = pu - uv0[0];
                let w1 = (du * dv2 - dv * du2) * inv_denom;
                let w2 = (du1 * dv - dv1 * du) * inv_denom;
                let w0 = 1.0 - w1 - w2;
                if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                    continue;
                }
                let c0 = w0.max(0.0);
                let c1 = w1.max(0.0);
                let c2 = w2.max(0.0);
                let w_sum = c0 + c1 + c2;
                let (b0, b1, b2) = if w_sum > 0.0 {
                    (c0 / w_sum, c1 / w_sum, c2 / w_sum)
                } else {
                    (1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0)
                };

                let tri_idx = *data_idx.get_or_insert_with(|| {
                    let idx = tri_data.len() as u32;
                    let (basis_u, basis_v) = orthonormal_basis(n_g);
                    let dp_du = [
                        (e1[0] * dv2 - e2[0] * dv1) * inv_denom,
                        (e1[1] * dv2 - e2[1] * dv1) * inv_denom,
                        (e1[2] * dv2 - e2[2] * dv1) * inv_denom,
                    ];
                    let dp_dv = [
                        (e2[0] * du1 - e1[0] * du2) * inv_denom,
                        (e2[1] * du1 - e1[1] * du2) * inv_denom,
                        (e2[2] * du1 - e1[2] * du2) * inv_denom,
                    ];
                    let proj_g = dot(dp_du, n_g);
                    let tri_t_orth = [
                        dp_du[0] - n_g[0] * proj_g,
                        dp_du[1] - n_g[1] * proj_g,
                        dp_du[2] - n_g[2] * proj_g,
                    ];
                    let tri_t = normalize64(tri_t_orth).unwrap_or(basis_u);
                    let tri_sign = if dot(cross(n_g, tri_t), dp_dv) < 0.0 {
                        -1.0
                    } else {
                        1.0
                    };
                    tri_data.push(SynthTriData {
                        p0,
                        p1,
                        p2,
                        n_g,
                        basis_u,
                        basis_v,
                        ns0: corner_normals[ti][0].map(f64::from),
                        ns1: corner_normals[ti][1].map(f64::from),
                        ns2: corner_normals[ti][2].map(f64::from),
                        k: [
                            vertex_curvatures[idx0],
                            vertex_curvatures[idx1],
                            vertex_curvatures[idx2],
                        ],
                        tri_t,
                        tri_sign,
                    });
                    idx
                });

                filled[texel_idx] = true;
                rasterized_texels += 1;
                texel_hits[texel_idx] = TexelHit {
                    tri: tri_idx,
                    b0,
                    b1,
                    b2,
                };
            }
        }
    }

    if rasterized_texels == 0 {
        return Err(invalid(
            "material synthesis requires non-degenerate UV0 coverage",
        ));
    }

    // Pass 2 (multi-core): evaluate AO, 3D procedural PBR, and finite-difference normals in parallel.
    let workers = workers.clamp(1, 16);
    let rows_per_worker = res.div_ceil(workers);
    let row_bytes = rows_per_worker * res * 3;
    let mut row_sums = vec![[0.0_f64; 3]; res];

    let bvh_ref = &bvh;
    let hemi_dirs = hemi_dirs.as_slice();
    let tri_data = tri_data.as_slice();

    let mut albedo_chunks = albedo_buf.chunks_mut(row_bytes);
    let mut mr_chunks = mr_buf.chunks_mut(row_bytes);
    let mut norm_chunks = norm_buf.chunks_mut(row_bytes);
    let mut ao_chunks = ao_buf.chunks_mut(row_bytes);

    std::thread::scope(|scope| {
        for (chunk_idx, (hits_chunk, sums_chunk)) in texel_hits
            .chunks(rows_per_worker * res)
            .zip(row_sums.chunks_mut(rows_per_worker))
            .enumerate()
        {
            let y_start = chunk_idx * rows_per_worker;
            let (Some(albedo_slice), Some(mr_slice), Some(norm_slice), Some(ao_slice)) = (
                albedo_chunks.next(),
                mr_chunks.next(),
                norm_chunks.next(),
                ao_chunks.next(),
            ) else {
                continue;
            };

            scope.spawn(move || {
                for (local_y, row_sum_slot) in sums_chunk.iter_mut().enumerate() {
                    let y = y_start + local_y;
                    let local_row = local_y * res;
                    let mut row_ao = 0.0_f64;
                    let mut row_rough = 0.0_f64;
                    let mut row_metal = 0.0_f64;

                    for x in 0..res {
                        let local_idx = local_row + x;
                        let hit = hits_chunk[local_idx];
                        if hit.tri == u32::MAX {
                            continue;
                        }
                        let td = &tri_data[hit.tri as usize];
                        let (b0, b1, b2) = (hit.b0, hit.b1, hit.b2);
                        let local_off = local_idx * 3;

                        let pos = [
                            b0 * td.p0[0] + b1 * td.p1[0] + b2 * td.p2[0],
                            b0 * td.p0[1] + b1 * td.p1[1] + b2 * td.p2[1],
                            b0 * td.p0[2] + b1 * td.p1[2] + b2 * td.p2[2],
                        ];
                        let n_s = normalize64([
                            b0 * td.ns0[0] + b1 * td.ns1[0] + b2 * td.ns2[0],
                            b0 * td.ns0[1] + b1 * td.ns1[1] + b2 * td.ns2[1],
                            b0 * td.ns0[2] + b1 * td.ns1[2] + b2 * td.ns2[2],
                        ])
                        .unwrap_or(td.n_g);
                        let curv = (b0 * td.k[0] + b1 * td.k[1] + b2 * td.k[2]).clamp(-1.0, 1.0);

                        // Exact cosine-weighted hemisphere AO via BVH.
                        let origin = add64(pos, scale64(td.n_g, ray_eps));
                        let (sin_a, cos_a) = texel_angle(x as u32, y as u32, ctx.seed).sin_cos();
                        let u_rot = [
                            td.basis_u[0] * cos_a + td.basis_v[0] * sin_a,
                            td.basis_u[1] * cos_a + td.basis_v[1] * sin_a,
                            td.basis_u[2] * cos_a + td.basis_v[2] * sin_a,
                        ];
                        let v_rot = [
                            -td.basis_u[0] * sin_a + td.basis_v[0] * cos_a,
                            -td.basis_u[1] * sin_a + td.basis_v[1] * cos_a,
                            -td.basis_u[2] * sin_a + td.basis_v[2] * cos_a,
                        ];
                        let mut vis_sum = 0.0_f64;
                        for &[lx, ly, lz] in hemi_dirs {
                            let dir = [
                                u_rot[0] * lx + v_rot[0] * ly + td.n_g[0] * lz,
                                u_rot[1] * lx + v_rot[1] * ly + td.n_g[1] * lz,
                                u_rot[2] * lx + v_rot[2] * ly + td.n_g[2] * lz,
                            ];
                            if let Some(hit_t) = bvh_ref.closest_hit(origin, dir, 1e-9, ao_radius) {
                                let atten = (1.0 - hit_t / ao_radius).clamp(0.0, 1.0);
                                vis_sum += 1.0 - atten;
                            } else {
                                vis_sum += 1.0;
                            }
                        }
                        let ao = (vis_sum / hemi_dirs.len() as f64).clamp(0.0, 1.0);

                        // Orthonormal tangent basis (t, b, n_s) with degenerate fallback.
                        let proj_s = dot(td.tri_t, n_s);
                        let t_orth = [
                            td.tri_t[0] - n_s[0] * proj_s,
                            td.tri_t[1] - n_s[1] * proj_s,
                            td.tri_t[2] - n_s[2] * proj_s,
                        ];
                        let t_vec = normalize64(t_orth).unwrap_or_else(|| orthonormal_basis(n_s).0);
                        let b_vec = scale64(cross(n_s, t_vec), td.tri_sign);

                        let pos_norm = to_norm_pos(pos, bbox_center, inv_diag);
                        let sample = evaluate_preset(pos_norm, n_s, ao, curv, &ctx);

                        // Central finite differences of procedural height along t and b.
                        let ts_n = if bump_strength > 0.0 {
                            let h_tp = evaluate_preset(
                                to_norm_pos(
                                    add64(pos, scale64(t_vec, eps_world)),
                                    bbox_center,
                                    inv_diag,
                                ),
                                n_s,
                                ao,
                                curv,
                                &ctx,
                            )
                            .height;
                            let h_tm = evaluate_preset(
                                to_norm_pos(
                                    sub64(pos, scale64(t_vec, eps_world)),
                                    bbox_center,
                                    inv_diag,
                                ),
                                n_s,
                                ao,
                                curv,
                                &ctx,
                            )
                            .height;
                            let h_bp = evaluate_preset(
                                to_norm_pos(
                                    add64(pos, scale64(b_vec, eps_world)),
                                    bbox_center,
                                    inv_diag,
                                ),
                                n_s,
                                ao,
                                curv,
                                &ctx,
                            )
                            .height;
                            let h_bm = evaluate_preset(
                                to_norm_pos(
                                    sub64(pos, scale64(b_vec, eps_world)),
                                    bbox_center,
                                    inv_diag,
                                ),
                                n_s,
                                ao,
                                curv,
                                &ctx,
                            )
                            .height;
                            let inv_two_eps = 1.0 / (2.0 * eps_norm);
                            let dh_dt = (h_tp - h_tm) * inv_two_eps;
                            let dh_db = (h_bp - h_bm) * inv_two_eps;
                            normalize64([-dh_dt * bump_strength, -dh_db * bump_strength, 1.0])
                                .unwrap_or([0.0, 0.0, 1.0])
                        } else {
                            [0.0, 0.0, 1.0]
                        };

                        let ao_u8 = float_to_u8(ao);
                        let rough_u8 = float_to_u8(sample.roughness);
                        let metal_u8 = float_to_u8(sample.metallic);

                        albedo_slice[local_off] = float_to_u8(sample.albedo[0]);
                        albedo_slice[local_off + 1] = float_to_u8(sample.albedo[1]);
                        albedo_slice[local_off + 2] = float_to_u8(sample.albedo[2]);

                        // glTF 2.0 metallicRoughnessTexture: R = occlusion, G = roughness, B = metallic.
                        mr_slice[local_off] = ao_u8;
                        mr_slice[local_off + 1] = rough_u8;
                        mr_slice[local_off + 2] = metal_u8;

                        norm_slice[local_off] = float_to_u8(ts_n[0] * 0.5 + 0.5);
                        norm_slice[local_off + 1] = float_to_u8(ts_n[1] * 0.5 + 0.5);
                        norm_slice[local_off + 2] = float_to_u8(ts_n[2] * 0.5 + 0.5);

                        ao_slice[local_off] = ao_u8;
                        ao_slice[local_off + 1] = ao_u8;
                        ao_slice[local_off + 2] = ao_u8;

                        row_ao += ao;
                        row_rough += sample.roughness;
                        row_metal += sample.metallic;
                    }

                    *row_sum_slot = [row_ao, row_rough, row_metal];
                }
            });
        }
    });

    let mut ao_sum = 0.0_f64;
    let mut roughness_sum = 0.0_f64;
    let mut metallic_sum = 0.0_f64;
    for [r_ao, r_rough, r_metal] in row_sums {
        ao_sum += r_ao;
        roughness_sum += r_rough;
        metallic_sum += r_metal;
    }

    dilate_four_maps(
        res,
        options.dilation_px,
        &mut filled,
        [&mut albedo_buf, &mut mr_buf, &mut norm_buf, &mut ao_buf],
    );

    let albedo_png = encode_rgb_png(options.resolution, &albedo_buf)?;
    let metallic_roughness_png = encode_rgb_png(options.resolution, &mr_buf)?;
    let normal_png = encode_rgb_png(options.resolution, &norm_buf)?;
    let ao_png = encode_rgb_png(options.resolution, &ao_buf)?;

    let denom = rasterized_texels as f64;
    Ok(SynthesizedMaterialMaps {
        preset: options.preset,
        resolution: options.resolution,
        albedo_png,
        metallic_roughness_png,
        normal_png,
        ao_png,
        coverage: (denom / total_texels as f64) as f32,
        mean_ao: (ao_sum / denom) as f32,
        mean_roughness: (roughness_sum / denom) as f32,
        mean_metallic: (metallic_sum / denom) as f32,
        rasterized_texels,
    })
}

/// Attach synthesized PBR PNG maps to a glTF `Material` and insert all 4 PNG
/// buffers into `EmbeddedTextures` with unit factor multipliers.
pub fn apply_synthesized_maps_to_material(
    material: &mut crate::game::export::Material,
    name_prefix: &str,
    maps: &SynthesizedMaterialMaps,
    embedded: &mut crate::game::export::EmbeddedTextures,
) {
    let albedo_uri = format!("{name_prefix}_albedo.png");
    let mr_uri = format!("{name_prefix}_mr.png");
    let normal_uri = format!("{name_prefix}_normal.png");
    let ao_uri = format!("{name_prefix}_ao.png");

    material.base_color = [1.0, 1.0, 1.0, 1.0];
    material.metallic = 1.0;
    material.roughness = 1.0;
    material.normal_scale = Some(1.0);
    material.occlusion_strength = Some(1.0);
    material.base_color_texture = Some(crate::game::export::TextureReference {
        uri: albedo_uri.clone(),
        tex_coord: 0,
    });
    material.metallic_roughness_texture = Some(crate::game::export::TextureReference {
        uri: mr_uri.clone(),
        tex_coord: 0,
    });
    material.normal_texture = Some(crate::game::export::TextureReference {
        uri: normal_uri.clone(),
        tex_coord: 0,
    });
    material.occlusion_texture = Some(crate::game::export::TextureReference {
        uri: ao_uri.clone(),
        tex_coord: 0,
    });

    embedded.insert(albedo_uri, maps.albedo_png.clone());
    embedded.insert(mr_uri, maps.metallic_roughness_png.clone());
    embedded.insert(normal_uri, maps.normal_png.clone());
    embedded.insert(ao_uri, maps.ao_png.clone());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::export::{
        AssetBundle, EmbeddedTextures, Material, Options, glb_bundle, validate_embedded_textures,
    };
    use serde_json::{Value, json};

    const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

    fn beveled_unwrapped_box() -> PolyMesh {
        let box_mesh = evaluate_reference(
            &crate::plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Box {
                    size: [4.0, 3.0, 2.0],
                }),
            )
            .unwrap(),
        )
        .unwrap();
        let top = select_normal(&box_mesh, [0.0, 0.0, 1.0], 0.999).unwrap()[0];
        let inset = evaluate_reference(
            &crate::plan(
                &box_mesh,
                &Operation::Inset {
                    face: top,
                    distance: 0.4,
                },
            )
            .unwrap(),
        )
        .unwrap();
        let pocket = evaluate_reference(
            &crate::plan(
                &inset,
                &Operation::Extrude {
                    faces: vec![top],
                    offset: [0.0, 0.0, -0.8],
                },
            )
            .unwrap(),
        )
        .unwrap();
        let edge = *pocket
            .edges
            .iter()
            .find(|(_, e)| {
                e.vertices.iter().all(|v| {
                    (pocket.vertices[v][2] - (-1.0)).abs() < 1e-4
                        && (pocket.vertices[v][1] - (-1.5)).abs() < 1e-4
                })
            })
            .unwrap()
            .0;
        let mut beveled = evaluate_reference(
            &crate::plan(&pocket, &Operation::Bevel { edge, width: 0.2 }).unwrap(),
        )
        .unwrap();
        let faces: Vec<FaceId> = beveled.faces.keys().copied().collect();
        smart_unwrap_and_pack(&mut beveled, &faces, &SmartUvOptions::default()).unwrap();
        beveled
    }

    #[test]
    fn synthesize_all_six_presets_produce_valid_pngs_and_distinct_pbr_stats() {
        let mesh = beveled_unwrapped_box();
        let presets = [
            MaterialPreset::PaintedMetal,
            MaterialPreset::BrushedMetal,
            MaterialPreset::WeatheredStone,
            MaterialPreset::WoodGrain,
            MaterialPreset::Concrete,
            MaterialPreset::ScifiPanel,
        ];

        let mut results = Vec::with_capacity(presets.len());
        for preset in presets {
            let opts = MaterialSynthOptions {
                preset,
                resolution: 64,
                ..MaterialSynthOptions::default()
            };
            let maps = synthesize_pbr_material(&mesh, &opts).unwrap();
            let maps_again = synthesize_pbr_material(&mesh, &opts).unwrap();
            assert_eq!(
                maps, maps_again,
                "synthesis must be bit-exact deterministic for {preset:?}"
            );

            assert_eq!(maps.preset, preset);
            assert_eq!(maps.resolution, 64);
            assert!(maps.rasterized_texels > 0);
            assert!(
                maps.coverage > 0.2 && maps.coverage <= 1.0,
                "unexpected coverage for {preset:?}: {}",
                maps.coverage
            );
            assert!(maps.mean_ao > 0.1 && maps.mean_ao <= 1.0);
            assert!(maps.mean_roughness >= 0.04 && maps.mean_roughness <= 1.0);
            assert!(maps.mean_metallic >= 0.0 && maps.mean_metallic <= 1.0);

            for (label, png_bytes) in [
                ("albedo", &maps.albedo_png),
                ("metallic_roughness", &maps.metallic_roughness_png),
                ("normal", &maps.normal_png),
                ("ao", &maps.ao_png),
            ] {
                assert!(
                    png_bytes.starts_with(PNG_SIG),
                    "{preset:?} {label} PNG missing valid signature"
                );
            }
            results.push(maps);
        }

        let brushed = &results[1];
        let stone = &results[2];
        assert!(
            brushed.mean_metallic > stone.mean_metallic + 0.5,
            "expected BrushedMetal ({}) to be significantly more metallic than WeatheredStone ({})",
            brushed.mean_metallic,
            stone.mean_metallic
        );
    }

    #[test]
    fn synthesized_material_embeds_four_pbr_textures_in_valid_glb_bundle() {
        let mesh = beveled_unwrapped_box();
        let opts = MaterialSynthOptions {
            preset: MaterialPreset::PaintedMetal,
            resolution: 64,
            ..MaterialSynthOptions::default()
        };
        let maps = synthesize_pbr_material(&mesh, &opts).unwrap();

        let mut material = Material {
            name: Some("painted_box".into()),
            ..Default::default()
        };
        let mut embedded = EmbeddedTextures::new();
        apply_synthesized_maps_to_material(&mut material, "painted_box", &maps, &mut embedded);
        assert_eq!(embedded.len(), 4);

        let mut export_options = Options::default();
        export_options.materials.insert(0, material);
        validate_embedded_textures(&mesh, &export_options, &embedded).unwrap();

        let bundle = AssetBundle {
            asset_name: "painted_box",
            lod0: &mesh,
            lods: &[],
            colliders: &[],
        };
        let glb = glb_bundle(&bundle, &export_options, &embedded).unwrap();
        let check = crate::export_checks::check_glb_bytes(&glb).unwrap();
        assert_eq!(check["ok"], json!(true), "{check}");

        let json_len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        let doc: Value = serde_json::from_slice(&glb[20..20 + json_len]).unwrap();
        assert_eq!(
            doc["images"].as_array().map(Vec::len),
            Some(4),
            "expected 4 distinct embedded PBR images in GLB"
        );
        let mat0 = &doc["materials"][0];
        assert!(mat0["pbrMetallicRoughness"]["baseColorTexture"]["index"].is_number());
        assert!(mat0["pbrMetallicRoughness"]["metallicRoughnessTexture"]["index"].is_number());
        assert!(mat0["normalTexture"]["index"].is_number());
        assert!(mat0["occlusionTexture"]["index"].is_number());
    }

    #[test]
    fn synthesize_multicore_matches_single_threaded_bit_exact() {
        let mesh = beveled_unwrapped_box();
        let opts = MaterialSynthOptions {
            preset: MaterialPreset::ScifiPanel,
            resolution: 64,
            ao_samples: 8,
            ..MaterialSynthOptions::default()
        };
        let single = synthesize_pbr_material_with_workers(&mesh, &opts, 1).unwrap();
        let multi = synthesize_pbr_material_with_workers(&mesh, &opts, 4).unwrap();
        assert_eq!(
            single, multi,
            "material synthesis must be bit-exact independent of worker count"
        );
    }

    #[test]
    fn synthesize_top_coat_layers_modify_pbr_and_preserve_none_bit_exact() {
        let mesh = beveled_unwrapped_box();
        let base_opts = MaterialSynthOptions {
            preset: MaterialPreset::PaintedMetal,
            resolution: 64,
            ao_samples: 8,
            ..MaterialSynthOptions::default()
        };
        let base_maps = synthesize_pbr_material(&mesh, &base_opts).unwrap();

        // top_coat: None must stay 100% bit-exact regardless of amount/threshold.
        let none_maps = synthesize_pbr_material(
            &mesh,
            &MaterialSynthOptions {
                top_coat: None,
                top_coat_amount: 0.95,
                top_coat_threshold: -0.25,
                ..base_opts.clone()
            },
        )
        .unwrap();
        assert_eq!(
            none_maps, base_maps,
            "top_coat: None must preserve bit-exact output"
        );

        // top_coat_amount == 0.0 must also skip top-coat logic bit-exactly.
        let zero_amount_maps = synthesize_pbr_material(
            &mesh,
            &MaterialSynthOptions {
                top_coat: Some(TopCoatKind::Snow),
                top_coat_amount: 0.0,
                top_coat_threshold: -0.5,
                ..base_opts.clone()
            },
        )
        .unwrap();
        assert_eq!(
            zero_amount_maps, base_maps,
            "top_coat_amount == 0.0 must preserve bit-exact output"
        );

        // Backward-compatible JSON deserialization defaults and snake_case TopCoatKind parsing.
        let legacy: MaterialSynthOptions =
            serde_json::from_value(json!({ "preset": "painted_metal" })).unwrap();
        assert_eq!(legacy.top_coat, None);
        assert!((legacy.top_coat_amount - 0.5).abs() < 1e-6);
        assert!((legacy.top_coat_threshold - 0.45).abs() < 1e-6);
        let rust_opt: MaterialSynthOptions =
            serde_json::from_value(json!({ "top_coat": "rust_streaks" })).unwrap();
        assert_eq!(rust_opt.top_coat, Some(TopCoatKind::RustStreaks));

        // Validation rejects out-of-range and non-finite top_coat parameters.
        for bad_opts in [
            MaterialSynthOptions {
                top_coat_amount: -0.01,
                ..base_opts.clone()
            },
            MaterialSynthOptions {
                top_coat_amount: 1.01,
                ..base_opts.clone()
            },
            MaterialSynthOptions {
                top_coat_amount: f32::NAN,
                ..base_opts.clone()
            },
            MaterialSynthOptions {
                top_coat_threshold: -1.01,
                ..base_opts.clone()
            },
            MaterialSynthOptions {
                top_coat_threshold: 1.01,
                ..base_opts.clone()
            },
            MaterialSynthOptions {
                top_coat_threshold: f32::INFINITY,
                ..base_opts.clone()
            },
        ] {
            assert!(
                synthesize_pbr_material(&mesh, &bad_opts).is_err(),
                "expected invalid top_coat options to fail: {bad_opts:?}"
            );
        }

        let coats = [
            TopCoatKind::Snow,
            TopCoatKind::Moss,
            TopCoatKind::Dust,
            TopCoatKind::RustStreaks,
        ];
        let mut coat_maps = Vec::with_capacity(coats.len());
        for coat in coats {
            let opts = MaterialSynthOptions {
                top_coat: Some(coat),
                top_coat_amount: 0.85,
                top_coat_threshold: 0.35,
                ..base_opts.clone()
            };
            let maps = synthesize_pbr_material(&mesh, &opts).unwrap();
            let maps_again = synthesize_pbr_material(&mesh, &opts).unwrap();
            assert_eq!(
                maps, maps_again,
                "top coat {coat:?} synthesis must be bit-exact deterministic"
            );

            for (label, png_bytes) in [
                ("albedo", &maps.albedo_png),
                ("metallic_roughness", &maps.metallic_roughness_png),
                ("normal", &maps.normal_png),
                ("ao", &maps.ao_png),
            ] {
                assert!(
                    png_bytes.starts_with(PNG_SIG),
                    "{coat:?} {label} PNG missing valid signature"
                );
            }

            assert_ne!(
                maps.albedo_png, base_maps.albedo_png,
                "{coat:?} must modify albedo map"
            );
            assert_ne!(
                maps.metallic_roughness_png, base_maps.metallic_roughness_png,
                "{coat:?} must modify metallic-roughness map"
            );
            assert_ne!(
                maps.normal_png, base_maps.normal_png,
                "{coat:?} must modify detail normal map via height delta"
            );
            assert_eq!(
                maps.ao_png, base_maps.ao_png,
                "{coat:?} must keep geometric AO map unchanged"
            );
            assert!(
                maps.mean_metallic < base_maps.mean_metallic,
                "{coat:?} must lower PaintedMetal mean_metallic ({} vs {})",
                maps.mean_metallic,
                base_maps.mean_metallic
            );
            assert!(
                maps.mean_roughness > base_maps.mean_roughness,
                "{coat:?} must raise PaintedMetal mean_roughness ({} vs {})",
                maps.mean_roughness,
                base_maps.mean_roughness
            );
            coat_maps.push((coat, maps));
        }

        for i in 0..coat_maps.len() {
            for j in (i + 1)..coat_maps.len() {
                assert_ne!(
                    coat_maps[i].1.albedo_png, coat_maps[j].1.albedo_png,
                    "top coats {:?} and {:?} must produce distinct albedo maps",
                    coat_maps[i].0, coat_maps[j].0
                );
            }
        }
    }
}
