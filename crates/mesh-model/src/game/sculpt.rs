//! Agent-first organic sculpting brushes and deterministic procedural 3D noise displacement.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SculptBrushKind {
    Inflate,
    Deflate,
    Grab,
    Crease,
    Pinch,
    Flatten,
    Smooth,
}

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum SculptFalloff {
    #[default]
    Smooth,
    Linear,
    Sharp,
    Constant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SculptSymmetry {
    X,
    Y,
    Z,
}

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum SculptNoiseKind {
    #[default]
    Fbm,
    Ridged,
    Voronoi,
    RockFacet,
}

pub(super) struct SculptStrokeParams<'a> {
    pub brush: SculptBrushKind,
    pub stroke: &'a [[f32; 3]],
    pub radius: f32,
    pub strength: f32,
    pub delta: Option<[f32; 3]>,
    pub falloff: SculptFalloff,
    pub symmetry: Option<SculptSymmetry>,
}

pub(super) struct SculptNoiseParams {
    pub kind: SculptNoiseKind,
    pub amplitude: f32,
    pub frequency: f32,
    pub octaves: u32,
    pub lacunarity: f32,
    pub gain: f32,
    pub seed: u32,
    pub symmetry: Option<SculptSymmetry>,
    pub center: Option<[f32; 3]>,
    pub radius: Option<f32>,
}

#[inline]
fn add64(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
fn sub64(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn scale64(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

#[inline]
fn normalize64(v: [f64; 3]) -> Option<[f64; 3]> {
    let len = dot(v, v).sqrt();
    if len.is_finite() && len > 1e-18 {
        Some([v[0] / len, v[1] / len, v[2] / len])
    } else {
        None
    }
}

#[inline]
fn symmetry_axis(sym: SculptSymmetry) -> usize {
    match sym {
        SculptSymmetry::X => 0,
        SculptSymmetry::Y => 1,
        SculptSymmetry::Z => 2,
    }
}

#[inline]
fn mirror_vec(mut v: [f64; 3], axis: usize) -> [f64; 3] {
    v[axis] = -v[axis];
    v
}

#[inline]
fn eval_falloff(t: f64, falloff: SculptFalloff) -> f64 {
    let t = t.clamp(0.0, 1.0);
    if t <= 0.0 {
        return 0.0;
    }
    match falloff {
        SculptFalloff::Smooth => t * t * (3.0 - 2.0 * t),
        SculptFalloff::Linear => t,
        SculptFalloff::Sharp => t * t * t,
        SculptFalloff::Constant => 1.0,
    }
}

fn closest_point_on_polyline(p: [f64; 3], pts: &[[f64; 3]]) -> ([f64; 3], f64) {
    if pts.len() == 1 {
        let diff = sub64(p, pts[0]);
        return (pts[0], dot(diff, diff).sqrt());
    }
    let mut best_pt = pts[0];
    let mut best_dist_sq = f64::INFINITY;
    for seg in pts.windows(2) {
        let a = seg[0];
        let b = seg[1];
        let ab = sub64(b, a);
        let ap = sub64(p, a);
        let ab_len_sq = dot(ab, ab);
        let u = if ab_len_sq <= 1e-24 {
            0.0
        } else {
            (dot(ap, ab) / ab_len_sq).clamp(0.0, 1.0)
        };
        let c = add64(a, scale64(ab, u));
        let diff = sub64(p, c);
        let d_sq = dot(diff, diff);
        if d_sq < best_dist_sq {
            best_dist_sq = d_sq;
            best_pt = c;
        }
    }
    (best_pt, best_dist_sq.sqrt())
}

fn compute_vertex_normals(m: &PolyMesh) -> Result<BTreeMap<VertexId, [f64; 3]>, ModelError> {
    let mut acc: BTreeMap<VertexId, [f64; 3]> = m.vertices.keys().map(|&v| (v, [0.0; 3])).collect();
    for face in m.faces.values() {
        let ring_len = face
            .hole_starts
            .first()
            .copied()
            .map_or(face.vertices.len(), |s| s as usize);
        if ring_len < 3 {
            continue;
        }
        let ring = &face.vertices[..ring_len];
        let mut centroid = [0.0_f64; 3];
        for &vid in ring {
            let p = m.vertices[&vid];
            centroid = add64(
                centroid,
                [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])],
            );
        }
        centroid = scale64(centroid, 1.0 / ring_len as f64);
        let mut area_normal = [0.0_f64; 3];
        for i in 0..ring_len {
            let pa = m.vertices[&ring[i]].map(f64::from);
            let pb = m.vertices[&ring[(i + 1) % ring_len]].map(f64::from);
            area_normal = add64(area_normal, cross(sub64(pa, centroid), sub64(pb, centroid)));
        }
        for &vid in &face.vertices {
            if let Some(sum) = acc.get_mut(&vid) {
                *sum = add64(*sum, area_normal);
            }
        }
    }
    let mut normals = BTreeMap::new();
    for (vid, sum) in acc {
        normals.insert(vid, normalize64(sum).unwrap_or([0.0; 3]));
    }
    Ok(normals)
}

fn stroke_weight(
    p: [f64; 3],
    pts: &[[f64; 3]],
    radius: f64,
    falloff: SculptFalloff,
) -> ([f64; 3], f64) {
    let (closest, dist) = closest_point_on_polyline(p, pts);
    let t = 1.0 - (dist / radius).clamp(0.0, 1.0);
    (closest, eval_falloff(t, falloff))
}

fn compute_flatten_plane(
    m: &PolyMesh,
    vs: &BTreeSet<VertexId>,
    normals: &BTreeMap<VertexId, [f64; 3]>,
    pts: &[[f64; 3]],
    radius: f64,
    falloff: SculptFalloff,
) -> Option<([f64; 3], [f64; 3])> {
    let mut w_sum = 0.0_f64;
    let mut p_sum = [0.0_f64; 3];
    let mut n_sum = [0.0_f64; 3];
    for &v in vs {
        let p = m.vertices[&v].map(f64::from);
        let (_, w) = stroke_weight(p, pts, radius, falloff);
        if w > 0.0 {
            let n = normals[&v];
            w_sum += w;
            p_sum = add64(p_sum, scale64(p, w));
            n_sum = add64(n_sum, scale64(n, w));
        }
    }
    if w_sum <= 1e-18 {
        return None;
    }
    let avg_p = scale64(p_sum, 1.0 / w_sum);
    let avg_n = normalize64(n_sum)?;
    Some((avg_p, avg_n))
}

struct BrushContext {
    brush: SculptBrushKind,
    radius: f64,
    strength: f64,
    delta: [f64; 3],
    flatten_plane: Option<([f64; 3], [f64; 3])>,
}

impl BrushContext {
    fn displacement(&self, p: [f64; 3], n_v: [f64; 3], closest: [f64; 3], w: f64) -> [f64; 3] {
        if w <= 0.0 {
            return [0.0; 3];
        }
        match self.brush {
            SculptBrushKind::Inflate => scale64(n_v, self.strength * self.radius * 0.25 * w),
            SculptBrushKind::Deflate => scale64(n_v, -(self.strength * self.radius * 0.25 * w)),
            SculptBrushKind::Grab => scale64(self.delta, self.strength * w),
            SculptBrushKind::Crease => {
                let to_closest = sub64(closest, p);
                let to_closest_tangent = sub64(to_closest, scale64(n_v, dot(to_closest, n_v)));
                let inward = scale64(n_v, -(self.strength * self.radius * 0.18 * w));
                let pinch = scale64(to_closest_tangent, 0.35 * self.strength * w);
                add64(inward, pinch)
            }
            SculptBrushKind::Pinch => scale64(sub64(closest, p), 0.5 * self.strength * w),
            SculptBrushKind::Flatten => {
                if let Some((avg_p, avg_n)) = self.flatten_plane {
                    let signed = dot(sub64(p, avg_p), avg_n);
                    scale64(avg_n, -signed * (self.strength.min(1.0) * w))
                } else {
                    [0.0; 3]
                }
            }
            SculptBrushKind::Smooth => [0.0; 3],
        }
    }
}

pub(super) fn sculpt_stroke(
    m: &mut PolyMesh,
    vs: &BTreeSet<VertexId>,
    params: &SculptStrokeParams<'_>,
) -> Result<(), ModelError> {
    if !(1..=64).contains(&params.stroke.len())
        || params.stroke.iter().flatten().any(|x| !x.is_finite())
    {
        return Err(invalid(
            "sculpt_stroke requires 1..=64 finite stroke points",
        ));
    }
    if !params.radius.is_finite() || params.radius <= 0.0 {
        return Err(invalid("sculpt_stroke requires positive finite radius"));
    }
    if !params.strength.is_finite() || !(0.0..=2.0).contains(&params.strength) {
        return Err(invalid(
            "sculpt_stroke requires finite strength in 0.0..=2.0",
        ));
    }
    let delta_a = match params.delta {
        Some(d) => {
            if d.iter().any(|x| !x.is_finite()) {
                return Err(invalid("sculpt_stroke delta must be finite"));
            }
            d.map(f64::from)
        }
        None => {
            if params.brush == SculptBrushKind::Grab {
                return Err(invalid("sculpt_stroke grab brush requires finite delta"));
            }
            [0.0; 3]
        }
    };

    let radius = f64::from(params.radius);
    let strength = f64::from(params.strength);
    let sym_axis = params.symmetry.map(symmetry_axis);
    let pts_a: Vec<[f64; 3]> = params.stroke.iter().map(|p| p.map(f64::from)).collect();
    let pts_b: Option<Vec<[f64; 3]>> =
        sym_axis.map(|axis| pts_a.iter().map(|&p| mirror_vec(p, axis)).collect());
    let delta_b = sym_axis.map(|axis| mirror_vec(delta_a, axis));

    if params.brush == SculptBrushKind::Smooth {
        let edge_counts = counts(m)?;
        let mut boundary = BTreeSet::new();
        let mut neighbors = BTreeMap::<VertexId, BTreeSet<VertexId>>::new();
        for e in m.edges.values() {
            let [a, b] = e.vertices;
            neighbors.entry(a).or_default().insert(b);
            neighbors.entry(b).or_default().insert(a);
            if edge_counts[&key(e.vertices)] == 1 {
                boundary.extend([a, b]);
            }
        }
        let mut weights = BTreeMap::new();
        for &v in vs {
            let p = m.vertices[&v].map(f64::from);
            let (_, w_a) = stroke_weight(p, &pts_a, radius, params.falloff);
            let w_b = pts_b
                .as_deref()
                .map_or(0.0, |pts| stroke_weight(p, pts, radius, params.falloff).1);
            let w_total = (w_a + w_b).min(1.0);
            if w_total > 0.0 {
                weights.insert(v, w_total);
            }
        }
        let relax_scale = 0.5 * strength.min(1.0);
        for _ in 0..2 {
            let old = m.vertices.clone();
            edit::move_vertices(m, vs, |v, p_f32| {
                if boundary.contains(&v) {
                    return Ok(p_f32);
                }
                let Some(&w) = weights.get(&v) else {
                    return Ok(p_f32);
                };
                let Some(ns) = neighbors.get(&v) else {
                    return Ok(p_f32);
                };
                if ns.is_empty() {
                    return Ok(p_f32);
                }
                let p = p_f32.map(f64::from);
                let mut avg = [0.0_f64; 3];
                for &n_id in ns {
                    avg = add64(avg, old[&n_id].map(f64::from));
                }
                avg = scale64(avg, 1.0 / ns.len() as f64);
                let mut disp = scale64(sub64(avg, p), relax_scale * w);
                if let Some(axis) = sym_axis
                    && p[axis].abs() <= 1e-5
                {
                    disp[axis] = 0.0;
                }
                Ok(std::array::from_fn(|k| (p[k] + disp[k]) as f32))
            })?;
        }
        return Ok(());
    }

    let normals = compute_vertex_normals(m)?;
    let flatten_a = if params.brush == SculptBrushKind::Flatten {
        compute_flatten_plane(m, vs, &normals, &pts_a, radius, params.falloff)
    } else {
        None
    };
    let flatten_b = if params.brush == SculptBrushKind::Flatten
        && let Some(pts) = pts_b.as_deref()
    {
        compute_flatten_plane(m, vs, &normals, pts, radius, params.falloff)
    } else {
        None
    };

    let ctx_a = BrushContext {
        brush: params.brush,
        radius,
        strength,
        delta: delta_a,
        flatten_plane: flatten_a,
    };
    let ctx_b = delta_b.map(|db| BrushContext {
        brush: params.brush,
        radius,
        strength,
        delta: db,
        flatten_plane: flatten_b,
    });

    edit::move_vertices(m, vs, |v, p_f32| {
        let p = p_f32.map(f64::from);
        let n_v = normals[&v];
        let (closest_a, w_a) = stroke_weight(p, &pts_a, radius, params.falloff);
        let (closest_b, w_b) = pts_b.as_deref().map_or(([0.0; 3], 0.0), |pts| {
            stroke_weight(p, pts, radius, params.falloff)
        });
        let sum_w = w_a + w_b;
        if sum_w <= 0.0 {
            return Ok(p_f32);
        }
        let (eff_wa, eff_wb) = if sum_w > 1.0 {
            (w_a / sum_w, w_b / sum_w)
        } else {
            (w_a, w_b)
        };
        let disp_a = ctx_a.displacement(p, n_v, closest_a, eff_wa);
        let disp_b = ctx_b
            .as_ref()
            .map_or([0.0; 3], |ctx| ctx.displacement(p, n_v, closest_b, eff_wb));
        let mut disp = add64(disp_a, disp_b);
        if let Some(axis) = sym_axis
            && p[axis].abs() <= 1e-5
        {
            disp[axis] = 0.0;
        }
        Ok(std::array::from_fn(|k| (p[k] + disp[k]) as f32))
    })
}

#[inline]
fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

#[inline]
fn hash_cell_01(x: i64, y: i64, z: i64, seed: u32, channel: u64) -> f64 {
    let mut h = splitmix64(u64::from(seed) ^ channel.wrapping_mul(0x517C_C1B7_2722_0A95));
    h = splitmix64(h ^ (x as u64));
    h = splitmix64(h ^ (y as u64));
    h = splitmix64(h ^ (z as u64));
    (h >> 11) as f64 / ((1u64 << 53) - 1) as f64
}

#[inline]
fn quintic(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

fn value_noise_3d(p: [f64; 3], seed: u32) -> f64 {
    let c = p.map(|x| x.floor() as i64);
    let f = [
        quintic(p[0] - c[0] as f64),
        quintic(p[1] - c[1] as f64),
        quintic(p[2] - c[2] as f64),
    ];
    let mut acc = 0.0_f64;
    for dz in 0..=1_i64 {
        let wz = if dz == 0 { 1.0 - f[2] } else { f[2] };
        for dy in 0..=1_i64 {
            let wy = if dy == 0 { 1.0 - f[1] } else { f[1] };
            for dx in 0..=1_i64 {
                let wx = if dx == 0 { 1.0 - f[0] } else { f[0] };
                let val = hash_cell_01(c[0] + dx, c[1] + dy, c[2] + dz, seed, 0) * 2.0 - 1.0;
                acc += val * wx * wy * wz;
            }
        }
    }
    acc
}

fn fbm_3d(p: [f64; 3], frequency: f64, octaves: u32, lacunarity: f64, gain: f64, seed: u32) -> f64 {
    let mut sum = 0.0_f64;
    let mut amp = 1.0_f64;
    let mut freq = frequency;
    let mut norm = 0.0_f64;
    for oct in 0..octaves {
        let q = [p[0] * freq, p[1] * freq, p[2] * freq];
        sum += value_noise_3d(q, seed.wrapping_add(oct.wrapping_mul(1013))) * amp;
        norm += amp;
        amp *= gain;
        freq *= lacunarity;
    }
    if norm > 0.0 { sum / norm } else { 0.0 }
}

fn ridged_3d(
    p: [f64; 3],
    frequency: f64,
    octaves: u32,
    lacunarity: f64,
    gain: f64,
    seed: u32,
) -> f64 {
    let mut sum = 0.0_f64;
    let mut amp = 1.0_f64;
    let mut freq = frequency;
    let mut norm = 0.0_f64;
    for oct in 0..octaves {
        let q = [p[0] * freq, p[1] * freq, p[2] * freq];
        let n = value_noise_3d(q, seed.wrapping_add(oct.wrapping_mul(1619)));
        let ridge = 1.0 - n.abs();
        let val = 2.0 * ridge * ridge - 1.0;
        sum += val * amp;
        norm += amp;
        amp *= gain;
        freq *= lacunarity;
    }
    if norm > 0.0 { sum / norm } else { 0.0 }
}

fn worley_f1_f2(p: [f64; 3], seed: u32) -> (f64, f64) {
    let base = p.map(|x| x.floor() as i64);
    let mut f1_sq = f64::INFINITY;
    let mut f2_sq = f64::INFINITY;
    for dz in -1..=1_i64 {
        for dy in -1..=1_i64 {
            for dx in -1..=1_i64 {
                let cx = base[0] + dx;
                let cy = base[1] + dy;
                let cz = base[2] + dz;
                let fx = cx as f64 + hash_cell_01(cx, cy, cz, seed, 1);
                let fy = cy as f64 + hash_cell_01(cx, cy, cz, seed, 2);
                let fz = cz as f64 + hash_cell_01(cx, cy, cz, seed, 3);
                let d0 = p[0] - fx;
                let d1 = p[1] - fy;
                let d2 = p[2] - fz;
                let d_sq = d0 * d0 + d1 * d1 + d2 * d2;
                if d_sq < f1_sq {
                    f2_sq = f1_sq;
                    f1_sq = d_sq;
                } else if d_sq < f2_sq {
                    f2_sq = d_sq;
                }
            }
        }
    }
    (f1_sq.sqrt(), f2_sq.sqrt())
}

fn voronoi_3d(
    p: [f64; 3],
    frequency: f64,
    octaves: u32,
    lacunarity: f64,
    gain: f64,
    seed: u32,
) -> f64 {
    let mut sum = 0.0_f64;
    let mut amp = 1.0_f64;
    let mut freq = frequency;
    let mut norm = 0.0_f64;
    for oct in 0..octaves {
        let q = [p[0] * freq, p[1] * freq, p[2] * freq];
        let (f1, f2) = worley_f1_f2(q, seed.wrapping_add(oct.wrapping_mul(2027)));
        let val = (f2 - f1).clamp(0.0, 1.0) * 2.0 - 1.0;
        sum += val * amp;
        norm += amp;
        amp *= gain;
        freq *= lacunarity;
    }
    if norm > 0.0 { sum / norm } else { 0.0 }
}

fn rock_facet_3d(
    p: [f64; 3],
    frequency: f64,
    octaves: u32,
    lacunarity: f64,
    gain: f64,
    seed: u32,
) -> f64 {
    let q = [p[0] * frequency, p[1] * frequency, p[2] * frequency];
    let (f1, _) = worley_f1_f2(q, seed);
    let plateau = ((f1 - 0.5) * 2.0).clamp(-1.0, 1.0);
    let ridge = ridged_3d(
        p,
        frequency,
        octaves,
        lacunarity,
        gain,
        seed.wrapping_add(7919),
    );
    0.65 * plateau + 0.35 * ridge
}

fn eval_noise(kind: SculptNoiseKind, p: [f64; 3], params: &SculptNoiseParams) -> f64 {
    let freq = f64::from(params.frequency);
    let lac = f64::from(params.lacunarity);
    let gain = f64::from(params.gain);
    match kind {
        SculptNoiseKind::Fbm => fbm_3d(p, freq, params.octaves, lac, gain, params.seed),
        SculptNoiseKind::Ridged => ridged_3d(p, freq, params.octaves, lac, gain, params.seed),
        SculptNoiseKind::Voronoi => voronoi_3d(p, freq, params.octaves, lac, gain, params.seed),
        SculptNoiseKind::RockFacet => {
            rock_facet_3d(p, freq, params.octaves, lac, gain, params.seed)
        }
    }
}

pub(super) fn sculpt_noise(
    m: &mut PolyMesh,
    vs: &BTreeSet<VertexId>,
    params: &SculptNoiseParams,
) -> Result<(), ModelError> {
    if !params.amplitude.is_finite() {
        return Err(invalid("sculpt_noise requires finite amplitude"));
    }
    if !params.frequency.is_finite() || params.frequency <= 0.0 {
        return Err(invalid("sculpt_noise requires positive finite frequency"));
    }
    if !(1..=6).contains(&params.octaves) {
        return Err(invalid("sculpt_noise octaves must be in 1..=6"));
    }
    if !params.lacunarity.is_finite() || !(1.0..=4.0).contains(&params.lacunarity) {
        return Err(invalid(
            "sculpt_noise lacunarity must be finite in 1.0..=4.0",
        ));
    }
    if !params.gain.is_finite() || !(0.1..=0.95).contains(&params.gain) {
        return Err(invalid("sculpt_noise gain must be finite in 0.1..=0.95"));
    }
    let scope = match (params.center, params.radius) {
        (None, None) => None,
        (Some(c), Some(r)) => {
            if c.iter().any(|x| !x.is_finite()) || !r.is_finite() || r <= 0.0 {
                return Err(invalid(
                    "sculpt_noise requires finite center and positive finite radius",
                ));
            }
            Some((c.map(f64::from), f64::from(r)))
        }
        _ => {
            return Err(invalid(
                "sculpt_noise center and radius must either both be set or both be omitted",
            ));
        }
    };

    let normals = compute_vertex_normals(m)?;
    let sym_axis = params.symmetry.map(symmetry_axis);
    let amplitude = f64::from(params.amplitude);
    let max_freq =
        f64::from(params.frequency) * f64::from(params.lacunarity).powi(params.octaves as i32 - 1);

    edit::move_vertices(m, vs, |v, p_f32| {
        let p = p_f32.map(f64::from);
        let mut eval_p = p;
        if let Some(axis) = sym_axis {
            eval_p[axis] = eval_p[axis].abs();
        }
        if eval_p
            .iter()
            .any(|&x| !(x * max_freq).is_finite() || (x * max_freq).abs() > 1e8)
        {
            return Err(unsupported("noise coordinate budget exceeded"));
        }
        let w = if let Some((center, radius)) = scope {
            let d_a = sub64(p, center);
            let t_a = (1.0 - dot(d_a, d_a).sqrt() / radius).clamp(0.0, 1.0);
            let w_a = eval_falloff(t_a, SculptFalloff::Smooth);
            if let Some(axis) = sym_axis {
                let d_b = sub64(p, mirror_vec(center, axis));
                let t_b = (1.0 - dot(d_b, d_b).sqrt() / radius).clamp(0.0, 1.0);
                w_a.max(eval_falloff(t_b, SculptFalloff::Smooth))
            } else {
                w_a
            }
        } else {
            1.0
        };
        if w <= 0.0 {
            return Ok(p_f32);
        }
        let noise_val = eval_noise(params.kind, eval_p, params);
        let n_v = normals[&v];
        let mut disp = scale64(n_v, noise_val * amplitude * w);
        if let Some(axis) = sym_axis
            && p[axis].abs() <= 1e-5
        {
            disp[axis] = 0.0;
        }
        Ok(std::array::from_fn(|k| (p[k] + disp[k]) as f32))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_quad_sphere(divisions: u32) -> PolyMesh {
        let plan = game::plan(
            &PolyMesh::default(),
            &GameOperation::Create {
                surface: Surface::QuadSphere {
                    radii: [1.0, 1.0, 1.0],
                    divisions,
                },
                origin: [0.0, 0.0, 0.0],
                material: 0,
            },
        )
        .unwrap();
        evaluate_reference(&plan).unwrap()
    }

    fn apply_edit(mesh: &PolyMesh, edit: Edit) -> PolyMesh {
        let faces: Vec<FaceId> = mesh.faces.keys().copied().collect();
        let plan = game::plan(mesh, &GameOperation::Edit { faces, edit }).unwrap();
        evaluate_reference(&plan).unwrap()
    }

    fn assert_x_mirror_symmetric(mesh: &PolyMesh, tol: f64) {
        for &p in mesh.vertices.values() {
            let mirrored = [-p[0], p[1], p[2]];
            let min_dist = mesh
                .vertices
                .values()
                .map(|&q| {
                    let d = sub(q, mirrored);
                    dot(d, d).sqrt()
                })
                .fold(f64::INFINITY, f64::min);
            assert!(
                min_dist <= tol,
                "vertex {p:?} has no X-mirrored partner within {tol} (closest dist {min_dist})"
            );
        }
    }

    fn max_vertex_displacement(a: &PolyMesh, b: &PolyMesh) -> f64 {
        a.vertices
            .iter()
            .map(|(id, &pa)| {
                let d = sub(b.vertices[id], pa);
                dot(d, d).sqrt()
            })
            .fold(0.0_f64, f64::max)
    }

    #[test]
    fn sculpt_stroke_brushes_with_x_symmetry_are_valid_deterministic_and_symmetric() {
        let sphere = test_quad_sphere(6);

        let strokes = [
            (
                "inflate",
                Edit::SculptStroke {
                    brush: SculptBrushKind::Inflate,
                    stroke: vec![[0.7, 0.2, 0.6], [0.7, -0.2, 0.6]],
                    radius: 0.45,
                    strength: 0.4,
                    delta: None,
                    falloff: SculptFalloff::Smooth,
                    symmetry: Some(SculptSymmetry::X),
                },
            ),
            (
                "crease",
                Edit::SculptStroke {
                    brush: SculptBrushKind::Crease,
                    stroke: vec![[0.65, -0.35, 0.65], [0.65, 0.35, 0.65]],
                    radius: 0.4,
                    strength: 0.35,
                    delta: None,
                    falloff: SculptFalloff::Sharp,
                    symmetry: Some(SculptSymmetry::X),
                },
            ),
            (
                "flatten",
                Edit::SculptStroke {
                    brush: SculptBrushKind::Flatten,
                    stroke: vec![[0.8, 0.0, 0.55]],
                    radius: 0.55,
                    strength: 0.8,
                    delta: None,
                    falloff: SculptFalloff::Smooth,
                    symmetry: Some(SculptSymmetry::X),
                },
            ),
            (
                "grab",
                Edit::SculptStroke {
                    brush: SculptBrushKind::Grab,
                    stroke: vec![[0.85, 0.0, 0.4]],
                    radius: 0.5,
                    strength: 0.8,
                    delta: Some([0.12, 0.05, 0.08]),
                    falloff: SculptFalloff::Smooth,
                    symmetry: Some(SculptSymmetry::X),
                },
            ),
            (
                "smooth",
                Edit::SculptStroke {
                    brush: SculptBrushKind::Smooth,
                    stroke: vec![[0.6, 0.0, 0.75]],
                    radius: 0.55,
                    strength: 0.6,
                    delta: None,
                    falloff: SculptFalloff::Linear,
                    symmetry: Some(SculptSymmetry::X),
                },
            ),
        ];

        for (label, edit) in strokes {
            let out_a = apply_edit(&sphere, edit.clone());
            let out_b = apply_edit(&sphere, edit);
            assert_eq!(out_a, out_b, "{label} stroke must be deterministic");
            validate(&out_a).unwrap_or_else(|e| panic!("{label} failed validate: {e}"));
            let max_disp = max_vertex_displacement(&sphere, &out_a);
            assert!(
                max_disp > 1e-3,
                "{label} should visibly displace vertices (max_disp={max_disp})"
            );
            assert_x_mirror_symmetric(&out_a, 1e-4);
        }
    }

    #[test]
    fn sculpt_noise_kinds_are_valid_deterministic_and_symmetric() {
        let sphere = test_quad_sphere(6);

        for kind in [
            SculptNoiseKind::Fbm,
            SculptNoiseKind::Ridged,
            SculptNoiseKind::Voronoi,
            SculptNoiseKind::RockFacet,
        ] {
            let edit = Edit::SculptNoise {
                noise_kind: kind,
                amplitude: 0.09,
                frequency: 2.2,
                octaves: 3,
                lacunarity: 2.0,
                gain: 0.5,
                seed: 42,
                symmetry: Some(SculptSymmetry::X),
                center: None,
                radius: None,
            };
            let out_a = apply_edit(&sphere, edit.clone());
            let out_b = apply_edit(&sphere, edit);
            assert_eq!(out_a, out_b, "{kind:?} noise must be deterministic");
            validate(&out_a).unwrap_or_else(|e| panic!("{kind:?} failed validate: {e}"));
            let max_disp = max_vertex_displacement(&sphere, &out_a);
            assert!(
                max_disp > 0.01 && max_disp <= 0.095,
                "{kind:?} displacement out of expected range: {max_disp}"
            );
            assert_x_mirror_symmetric(&out_a, 1e-4);
        }
    }

    #[test]
    fn sculpt_validation_rejects_invalid_parameters() {
        let sphere = test_quad_sphere(4);
        let faces: Vec<FaceId> = sphere.faces.keys().copied().collect();

        // Empty stroke
        assert!(
            game::plan(
                &sphere,
                &GameOperation::Edit {
                    faces: faces.clone(),
                    edit: Edit::SculptStroke {
                        brush: SculptBrushKind::Inflate,
                        stroke: vec![],
                        radius: 0.5,
                        strength: 0.5,
                        delta: None,
                        falloff: SculptFalloff::Smooth,
                        symmetry: None,
                    },
                },
            )
            .is_err()
        );

        // Grab without delta
        assert!(
            game::plan(
                &sphere,
                &GameOperation::Edit {
                    faces: faces.clone(),
                    edit: Edit::SculptStroke {
                        brush: SculptBrushKind::Grab,
                        stroke: vec![[0.0, 0.0, 1.0]],
                        radius: 0.5,
                        strength: 0.5,
                        delta: None,
                        falloff: SculptFalloff::Smooth,
                        symmetry: None,
                    },
                },
            )
            .is_err()
        );

        // Invalid noise octaves
        assert!(
            game::plan(
                &sphere,
                &GameOperation::Edit {
                    faces,
                    edit: Edit::SculptNoise {
                        noise_kind: SculptNoiseKind::Fbm,
                        amplitude: 0.1,
                        frequency: 2.0,
                        octaves: 0,
                        lacunarity: 2.0,
                        gain: 0.5,
                        seed: 1,
                        symmetry: None,
                        center: None,
                        radius: None,
                    },
                },
            )
            .is_err()
        );
    }
}
