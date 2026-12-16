//! Exact rational BSP for bounded, orientation-certified solids. Clipping/connectivity
//! are host work; final rounded constants are GPU construction recipes.
use super::*;
use num_bigint::BigInt;
use num_rational::BigRational as R;
use num_traits::{One, Signed, ToPrimitive, Zero};
use std::collections::HashMap;
mod attributed;
pub const MAX_INPUT_TRIANGLES: usize = 256;
pub const MAX_SOURCE_TRIANGLES: usize = 2048;
pub const MAX_OUTPUT_POLYGONS: usize = 4096;
pub const MAX_WORK: usize = 1_000_000;
pub const MAX_SOLID_WORK: usize = 4_000_000;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BooleanKind {
    Union,
    Difference,
    Intersection,
}
pub(crate) struct BooleanOutput {
    pub roles: BTreeMap<String, Vec<FaceId>>,
    pub edge_roles: BTreeMap<String, Vec<[VertexId; 2]>>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Origin {
    Source(FaceId),
    Operand(FaceId),
}
#[derive(Clone)]
struct V {
    p: [R; 3],
    uv: [R; 2],
}
#[derive(Clone)]
struct Plane {
    n: [BigInt; 3],
    w: BigInt,
    n_f64: [f64; 3],
    w_f64: f64,
    approx_ok: bool,
}
#[derive(Clone)]
struct Polygon {
    v: Vec<V>,
    plane: Plane,
    origin: Origin,
    material: u32,
    shading: FaceShading,
}
#[derive(Default)]
struct Node {
    plane: Option<Plane>,
    depth: usize,
    polygons: Vec<Polygon>,
    front: Option<Box<Node>>,
    back: Option<Box<Node>>,
}
struct Budget {
    limit: usize,
    depth_limit: usize,
    work: usize,
    fragments: usize,
}
impl Budget {
    fn tick(&mut self) -> Result<(), ModelError> {
        self.work += 1;
        if self.work > self.limit {
            return Err(unsupported("Boolean exact clipping work budget exceeded"));
        }
        Ok(())
    }
}
pub(crate) fn integer(v: f32) -> BigInt {
    let b = v.to_bits();
    let e = (b >> 23) & 255;
    let m = b & 0x7fffff;
    let n = if e == 0 {
        BigInt::from(m)
    } else {
        BigInt::from(m | 0x800000) << ((e - 1) as usize)
    };
    if b >> 31 != 0 { -n } else { n }
}
fn rational(v: f32) -> R {
    R::from_integer(integer(v))
}
fn rounded(v: &R) -> Result<f32, ModelError> {
    fn scaled(n: &BigInt) -> (f64, i64) {
        let bits = n.bits();
        let shift = bits.saturating_sub(53);
        let top = (n >> shift as usize).to_i64().unwrap() as f64;
        (top, shift as i64)
    }
    let (a, ea) = scaled(v.numer());
    let (b, eb) = scaled(v.denom());
    let p = ((a / b) * 2f64.powi((ea - eb - 149) as i32)) as f32;
    if !p.is_finite() {
        return Err(unsupported(
            "Boolean rational output is outside finite f32 coordinates",
        ));
    }
    Ok(if p == 0. { 0. } else { p })
}
fn rational_approx_f64(r: &R) -> Option<f64> {
    if r.denom().is_one() {
        let f = r.numer().to_f64()?;
        return f.is_finite().then_some(f);
    }
    let n = r.numer();
    let d = r.denom();
    if n.bits() <= 1000 && d.bits() <= 1000 {
        let nf = n.to_f64()?;
        let df = d.to_f64()?;
        let q = nf / df;
        return (q.is_finite() && (q == 0.0 || q.is_normal())).then_some(q);
    }
    None
}
fn point_approx_f64(p: &[R; 3]) -> Option<[f64; 3]> {
    Some([
        rational_approx_f64(&p[0])?,
        rational_approx_f64(&p[1])?,
        rational_approx_f64(&p[2])?,
    ])
}
fn aabb_contains_approx(a: [f64; 3], b: [f64; 3], p: [f64; 3]) -> bool {
    for k in 0..3 {
        let lo = a[k].min(b[k]);
        let hi = a[k].max(b[k]);
        let pad = 16.0 * f64::EPSILON * lo.abs().max(hi.abs()).max(p[k].abs());
        if p[k] < lo - pad || p[k] > hi + pad {
            return false;
        }
    }
    true
}
impl Plane {
    fn new(n: [BigInt; 3], w: BigInt) -> Self {
        let n_f64 = [
            n[0].to_f64().unwrap_or(f64::INFINITY),
            n[1].to_f64().unwrap_or(f64::INFINITY),
            n[2].to_f64().unwrap_or(f64::INFINITY),
        ];
        let w_f64 = w.to_f64().unwrap_or(f64::INFINITY);
        let approx_ok = n_f64.iter().all(|x| x.is_finite()) && w_f64.is_finite();
        Self {
            n,
            w,
            n_f64,
            w_f64,
            approx_ok,
        }
    }
    /// Certified f64 sign of plane distance: 1 = strictly front, 2 = strictly back,
    /// 0 = indeterminate or near-coplanar (must evaluate exactly).
    fn certified_sign_f64(&self, p: &[R; 3]) -> u8 {
        if !self.approx_ok {
            return 0;
        }
        let Some(pf) = point_approx_f64(p) else {
            return 0;
        };
        let t0 = self.n_f64[0] * pf[0];
        let t1 = self.n_f64[1] * pf[1];
        let t2 = self.n_f64[2] * pf[2];
        let tw = self.w_f64;
        let d_hat = ((t0 + t1) + t2) - tw;
        let mag = t0.abs() + t1.abs() + t2.abs() + tw.abs();
        if !d_hat.is_finite() || !mag.is_finite() {
            return 0;
        }
        let err = 32.0 * f64::EPSILON * mag;
        if d_hat > err {
            1
        } else if d_hat < -err {
            2
        } else {
            0
        }
    }
    fn distance(&self, p: &[R; 3]) -> R {
        if p[0].denom().is_one() && p[1].denom().is_one() && p[2].denom().is_one() {
            let d =
                &self.n[0] * p[0].numer() + &self.n[1] * p[1].numer() + &self.n[2] * p[2].numer()
                    - &self.w;
            return R::from_integer(d);
        }
        (0..3)
            .map(|i| R::from_integer(self.n[i].clone()) * &p[i])
            .sum::<R>()
            - R::from_integer(self.w.clone())
    }
    fn flip(&mut self) {
        for x in &mut self.n {
            *x = -std::mem::take(x);
        }
        self.w = -std::mem::take(&mut self.w);
        self.n_f64 = self.n_f64.map(|x| -x);
        self.w_f64 = -self.w_f64;
    }
    fn split(
        &self,
        p: Polygon,
        cf: &mut Vec<Polygon>,
        cb: &mut Vec<Polygon>,
        front: &mut Vec<Polygon>,
        back: &mut Vec<Polygon>,
        budget: &mut Budget,
    ) -> Result<(), ModelError> {
        budget.tick()?;
        if self.approx_ok && !p.v.is_empty() {
            let first = self.certified_sign_f64(&p.v[0].p);
            if first != 0
                && p.v[1..]
                    .iter()
                    .all(|v| self.certified_sign_f64(&v.p) == first)
            {
                if first == 1 {
                    front.push(p);
                } else {
                    back.push(p);
                }
                return Ok(());
            }
        }
        let n = p.v.len();
        let ds = p.v.iter().map(|v| self.distance(&v.p)).collect::<Vec<_>>();
        let mut stack_types = [0u8; 64];
        let mut heap_types = Vec::new();
        let types: &mut [u8] = if n <= 64 {
            &mut stack_types[..n]
        } else {
            heap_types.resize(n, 0);
            &mut heap_types
        };
        let mut all = 0u8;
        for (slot, d) in types.iter_mut().zip(&ds) {
            let t = if d.is_positive() {
                1
            } else if d.is_negative() {
                2
            } else {
                0
            };
            *slot = t;
            all |= t;
        }
        match all {
            0 => {
                let dot = (0..3).map(|i| &self.n[i] * &p.plane.n[i]).sum::<BigInt>();
                if dot.is_positive() {
                    cf.push(p)
                } else {
                    cb.push(p)
                }
            }
            1 => front.push(p),
            2 => back.push(p),
            _ => {
                budget.fragments += 2;
                if budget.fragments > 8192 {
                    return Err(unsupported("Boolean exceeds 8192 intermediate fragments"));
                }
                let mut f = Vec::with_capacity(n + 1);
                let mut b = Vec::with_capacity(n + 1);
                for i in 0..n {
                    let j = (i + 1) % n;
                    if types[i] != 2 {
                        f.push(p.v[i].clone());
                    }
                    if types[i] != 1 {
                        b.push(p.v[i].clone());
                    }
                    if types[i] | types[j] == 3 {
                        let t = &ds[i] / (&ds[i] - &ds[j]);
                        let v = V {
                            p: std::array::from_fn(|k| {
                                &p.v[i].p[k] + &t * (&p.v[j].p[k] - &p.v[i].p[k])
                            }),
                            uv: std::array::from_fn(|k| {
                                &p.v[i].uv[k] + &t * (&p.v[j].uv[k] - &p.v[i].uv[k])
                            }),
                        };
                        if v.p
                            .iter()
                            .chain(&v.uv)
                            .any(|r| r.numer().bits() > 4096 || r.denom().bits() > 4096)
                        {
                            return Err(unsupported("Boolean exact rational bit budget exceeded"));
                        }
                        f.push(v.clone());
                        b.push(v);
                    }
                }
                if f.len() > 64 || b.len() > 64 {
                    return Err(unsupported(
                        "Boolean intermediate polygon exceeds 64 corners",
                    ));
                }
                let origin = p.origin;
                let material = p.material;
                let shading = p.shading;
                let plane = p.plane;
                if f.len() >= 3 && b.len() >= 3 {
                    front.push(Polygon {
                        v: f,
                        plane: plane.clone(),
                        origin,
                        material,
                        shading,
                    });
                    back.push(Polygon {
                        v: b,
                        plane,
                        origin,
                        material,
                        shading,
                    });
                } else if f.len() >= 3 {
                    front.push(Polygon {
                        v: f,
                        plane,
                        origin,
                        material,
                        shading,
                    });
                } else if b.len() >= 3 {
                    back.push(Polygon {
                        v: b,
                        plane,
                        origin,
                        material,
                        shading,
                    });
                }
            }
        }
        Ok(())
    }
}
impl Polygon {
    fn flip(&mut self) {
        self.v.reverse();
        self.plane.flip();
    }
}
impl Node {
    fn build(&mut self, polygons: Vec<Polygon>, b: &mut Budget) -> Result<(), ModelError> {
        if self.depth > b.depth_limit {
            return Err(unsupported("Boolean BSP exceeds depth budget"));
        }
        if polygons.is_empty() {
            return Ok(());
        }
        if self.plane.is_none() {
            self.plane = Some(polygons[0].plane.clone());
        }
        let mut f = vec![];
        let mut back = vec![];
        let mut cf = vec![];
        let mut cb = vec![];
        let plane = self.plane.as_ref().unwrap();
        for p in polygons {
            cf.clear();
            cb.clear();
            plane.split(p, &mut cf, &mut cb, &mut f, &mut back, b)?;
            self.polygons.append(&mut cf);
            self.polygons.append(&mut cb);
        }
        if !f.is_empty() {
            self.front
                .get_or_insert_with(|| {
                    Box::new(Node {
                        depth: self.depth + 1,
                        ..Default::default()
                    })
                })
                .build(f, b)?;
        }
        if !back.is_empty() {
            self.back
                .get_or_insert_with(|| {
                    Box::new(Node {
                        depth: self.depth + 1,
                        ..Default::default()
                    })
                })
                .build(back, b)?;
        }
        Ok(())
    }
    fn invert(&mut self) {
        for p in &mut self.polygons {
            p.flip();
        }
        if let Some(p) = &mut self.plane {
            p.flip();
        }
        if let Some(n) = &mut self.front {
            n.invert();
        }
        if let Some(n) = &mut self.back {
            n.invert();
        }
        std::mem::swap(&mut self.front, &mut self.back);
    }
    fn clip(&self, polygons: Vec<Polygon>, b: &mut Budget) -> Result<Vec<Polygon>, ModelError> {
        let Some(plane) = &self.plane else {
            return Ok(polygons);
        };
        let mut f = vec![];
        let mut back = vec![];
        let mut cf = vec![];
        let mut cb = vec![];
        for p in polygons {
            cf.clear();
            cb.clear();
            plane.split(p, &mut cf, &mut cb, &mut f, &mut back, b)?;
            f.append(&mut cf);
            back.append(&mut cb);
        }
        if let Some(n) = &self.front {
            f = n.clip(f, b)?;
        }
        if let Some(n) = &self.back {
            back = n.clip(back, b)?;
        } else {
            back.clear();
        }
        f.extend(back);
        Ok(f)
    }
    fn clip_to(&mut self, other: &Node, b: &mut Budget) -> Result<(), ModelError> {
        self.polygons = other.clip(std::mem::take(&mut self.polygons), b)?;
        if let Some(n) = &mut self.front {
            n.clip_to(other, b)?;
        }
        if let Some(n) = &mut self.back {
            n.clip_to(other, b)?;
        }
        Ok(())
    }
    fn into_all(self, out: &mut Vec<Polygon>) {
        out.extend(self.polygons);
        if let Some(n) = self.front {
            n.into_all(out);
        }
        if let Some(n) = self.back {
            n.into_all(out);
        }
    }
}
fn input(
    m: &PolyMesh,
    source: bool,
    require_convex: bool,
    preserve_polygons: bool,
) -> Result<Vec<Polygon>, ModelError> {
    let limit = if require_convex { 256 } else { 2048 };
    if m.vertices.len() > limit || m.faces.len() > limit {
        return Err(unsupported(
            "Boolean exceeds 256 input vertices/faces for convex operands or 2048 for general solids",
        ));
    }
    validate(m)?;
    let used = m
        .faces
        .values()
        .flat_map(|f| f.vertices.iter().copied())
        .collect::<BTreeSet<_>>();
    if m.faces.is_empty() {
        return Err(unsupported("Boolean requires nonempty closed solids"));
    }
    let mut incidence = BTreeMap::new();
    for f in m.faces.values() {
        if f.quad_diagonal.is_some() {
            return Err(unsupported(
                "Boolean inputs require planar faces, not declared quad surfaces",
            ));
        }
        for (i, j) in f.boundary_corner_pairs()? {
            *incidence
                .entry(key([f.vertices[i], f.vertices[j]]))
                .or_insert(0) += 1;
        }
    }
    if incidence.values().any(|&n| n != 2) {
        return Err(unsupported("Boolean inputs must be closed solids"));
    }
    if !require_convex {
        super::solid_orientation::certify(m)?;
    }
    let mut out = vec![];
    let mut triangle_count = 0;
    for (&id, f) in &m.faces {
        let triangles = face_triangles(m, f)?;
        triangle_count += triangles.len();
        if triangle_count
            > if require_convex {
                MAX_INPUT_TRIANGLES
            } else {
                MAX_SOURCE_TRIANGLES
            }
        {
            return Err(unsupported(
                "Boolean exceeds input triangle budget (256 convex, 2048 general)",
            ));
        }
        let plane_for = |t: [usize; 3]| {
            let p = t.map(|i| m.vertices[&f.vertices[i]].map(integer));
            let a = std::array::from_fn::<_, 3, _>(|i| &p[1][i] - &p[0][i]);
            let b = std::array::from_fn::<_, 3, _>(|i| &p[2][i] - &p[0][i]);
            let n = [
                &a[1] * &b[2] - &a[2] * &b[1],
                &a[2] * &b[0] - &a[0] * &b[2],
                &a[0] * &b[1] - &a[1] * &b[0],
            ];
            let w = (0..3).map(|i| &n[i] * &p[0][i]).sum();
            Plane::new(n, w)
        };
        let first = plane_for(triangles[0]);
        let zero = R::from_integer(BigInt::from(0));
        // Preserve exact planar convex boundaries. Artificial triangle diagonals
        // otherwise create extra rounded vertices that change later clipping planes.
        let planar = f
            .vertices
            .iter()
            .all(|v| first.distance(&m.vertices[v].map(rational)) == zero);
        let convex = (0..f.vertices.len()).all(|i| {
            let p = plane_for([i, (i + 1) % f.vertices.len(), (i + 2) % f.vertices.len()]);
            (0..3).map(|k| &p.n[k] * &first.n[k]).sum::<BigInt>() >= BigInt::from(0)
        });
        let polygons = if preserve_polygons && f.hole_starts.is_empty() && planar && convex {
            vec![(0..f.vertices.len()).collect::<Vec<_>>()]
        } else {
            triangles.into_iter().map(|t| t.to_vec()).collect()
        };
        for corners in polygons {
            let plane = if corners.len() == 3 {
                plane_for([corners[0], corners[1], corners[2]])
            } else {
                first.clone()
            };
            for id in used.iter().filter(|_| require_convex) {
                if plane.distance(&m.vertices[id].map(rational)) > zero {
                    return Err(unsupported(
                        "Boolean operand/source requires outward-oriented convex solid",
                    ));
                }
            }
            out.push(Polygon {
                v: corners
                    .iter()
                    .map(|&i| V {
                        p: m.vertices[&f.vertices[i]].map(rational),
                        uv: f.corner_uvs[i].map(rational),
                    })
                    .collect(),
                plane,
                origin: if source {
                    Origin::Source(id)
                } else {
                    Origin::Operand(id)
                },
                material: f.material,
                shading: f.shading,
            });
        }
    }
    Ok(out)
}
fn conform(polygons: &mut [Polygon], budget: &mut Budget) -> Result<(), ModelError> {
    let points = polygons
        .iter()
        .flat_map(|p| p.v.iter().map(|v| v.p.clone()))
        .collect::<BTreeSet<_>>();
    if points.len() > 4096 {
        return Err(unsupported("Boolean exceeds 4096 exact output vertices"));
    }
    let points: Vec<([R; 3], Option<[f64; 3]>)> = points
        .into_iter()
        .map(|p| {
            let approx = point_approx_f64(&p);
            (p, approx)
        })
        .collect();
    let one = R::one();
    for polygon in polygons {
        let mut vertices = vec![];
        for i in 0..polygon.v.len() {
            let a = &polygon.v[i];
            let b = &polygon.v[(i + 1) % polygon.v.len()];
            if a.p == b.p {
                continue;
            }
            vertices.push(a.clone());
            let a_f64 = point_approx_f64(&a.p);
            let b_f64 = point_approx_f64(&b.p);
            let d = std::array::from_fn::<_, 3, _>(|k| &b.p[k] - &a.p[k]);
            let axis = (0..3).find(|&k| !d[k].is_zero()).unwrap();
            let mut added = vec![];
            for (p, p_f64) in &points {
                budget.tick()?;
                if let (Some(af), Some(bf), Some(pf)) = (a_f64, b_f64, *p_f64)
                    && !aabb_contains_approx(af, bf, pf)
                {
                    continue;
                }
                let t = (&p[axis] - &a.p[axis]) / &d[axis];
                if t.is_positive() && t < one && (0..3).all(|k| &a.p[k] + &t * &d[k] == p[k]) {
                    added.push((t, p));
                }
            }
            added.sort_by(|a, b| a.0.cmp(&b.0));
            for (t, p) in added {
                let uv = std::array::from_fn(|k| &a.uv[k] + &t * (&b.uv[k] - &a.uv[k]));
                if uv
                    .iter()
                    .any(|r| r.numer().bits() > 4096 || r.denom().bits() > 4096)
                {
                    return Err(unsupported(
                        "Boolean conforming UV exceeds exact rational bit budget",
                    ));
                }
                vertices.push(V { p: p.clone(), uv });
            }
        }
        if vertices.len() > 64 {
            return Err(unsupported(
                "Boolean conforming face exceeds 64 boundary corners",
            ));
        }
        polygon.v = vertices;
    }
    Ok(())
}
/// Remove artificial BSP partitions on the same authored face before rounding.
/// This is an exact boundary union: no positions move, no cross-origin/attribute
/// seams merge, and unions with multiple loops or branching boundaries stay split.
fn reconstruct_planar(
    polygons: &mut Vec<Polygon>,
    authored: &BTreeSet<[R; 3]>,
    budget: &mut Budget,
) -> Result<(), ModelError> {
    // Deduplicate unique points in canonical ascending [R; 3] order so usize IDs
    // preserve exact lexicographical ordering for deterministic loop start choice.
    let point_table = polygons
        .iter()
        .flat_map(|p| p.v.iter().map(|v| v.p.clone()))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let point_id: BTreeMap<&[R; 3], usize> = point_table
        .iter()
        .enumerate()
        .map(|(i, p)| (p, i))
        .collect();
    let mut poly_ids: Vec<Vec<usize>> = polygons
        .iter()
        .map(|p| p.v.iter().map(|v| point_id[&v.p]).collect())
        .collect();
    let mut owners = HashMap::<(usize, usize), usize>::new();
    let mut candidates = BTreeSet::new();
    loop {
        owners.clear();
        candidates.clear();
        for (i, ids) in poly_ids.iter().enumerate() {
            let n = ids.len();
            for k in 0..n {
                budget.tick()?;
                let a = ids[k];
                let b = ids[(k + 1) % n];
                if let Some(&j) = owners.get(&(b, a)) {
                    candidates.insert((j, i));
                }
                owners.insert((a, b), i);
            }
        }
        let mut merged = None;
        for &(a, b) in &candidates {
            budget.tick()?;
            let x = &polygons[a];
            let y = &polygons[b];
            if x.origin != y.origin
                || x.material != y.material
                || x.shading != y.shading
                || y.v.iter().any(|v| !x.plane.distance(&v.p).is_zero())
                || !(0..3)
                    .map(|i| &x.plane.n[i] * &y.plane.n[i])
                    .sum::<BigInt>()
                    .is_positive()
            {
                continue;
            }
            let mut edges = HashMap::<(usize, usize), &V>::new();
            let mut uvs = HashMap::<usize, &[R; 2]>::new();
            let mut compatible = true;
            for (p, ids) in [(x, &poly_ids[a]), (y, &poly_ids[b])] {
                let n = p.v.len();
                for i in 0..n {
                    let v_id = ids[i];
                    let w_id = ids[(i + 1) % n];
                    let v = &p.v[i];
                    if uvs.insert(v_id, &v.uv).is_some_and(|old| *old != v.uv) {
                        compatible = false;
                    }
                    if edges.remove(&(w_id, v_id)).is_none()
                        && edges.insert((v_id, w_id), v).is_some()
                    {
                        compatible = false;
                    }
                }
            }
            if !compatible || edges.len() < 3 || edges.len() > 64 {
                continue;
            }
            let mut next = BTreeMap::<usize, (usize, &V)>::new();
            for (&(p_id, q_id), &v) in &edges {
                if next.insert(p_id, (q_id, v)).is_some() {
                    compatible = false;
                }
            }
            if !compatible {
                continue;
            }
            let start = *next.first_key_value().unwrap().0;
            let mut cursor = start;
            let mut ring = Vec::with_capacity(next.len());
            let mut ring_ids = Vec::with_capacity(next.len());
            while let Some((q, v)) = next.remove(&cursor) {
                ring.push(v.clone());
                ring_ids.push(cursor);
                cursor = q;
            }
            if cursor != start || !next.is_empty() {
                continue;
            }
            let polygon = Polygon {
                v: ring,
                plane: x.plane.clone(),
                origin: x.origin,
                material: x.material,
                shading: x.shading,
            };
            merged = Some((a, b, polygon, ring_ids));
            break;
        }
        if let Some((a, b, p, ids)) = merged {
            polygons[a] = p;
            polygons.remove(b);
            poly_ids[a] = ids;
            poly_ids.remove(b);
        } else {
            break;
        }
    }
    // Remove exact, UV-affine subdivisions. A final conformity pass restores
    // any point still required by a neighboring boundary.
    let one = R::one();
    for p in polygons {
        loop {
            for _ in &p.v {
                budget.tick()?;
            }
            let n = p.v.len();
            let removable = (0..n).find(|&i| {
                if n <= 3 {
                    return false;
                }
                let a = &p.v[(i + n - 1) % n];
                let b = &p.v[i];
                let c = &p.v[(i + 1) % n];
                if authored.contains(&b.p) {
                    return false;
                }
                let Some(k) = (0..3).find(|&k| a.p[k] != c.p[k]) else {
                    return false;
                };
                let t = (&b.p[k] - &a.p[k]) / (&c.p[k] - &a.p[k]);
                t.is_positive()
                    && t < one
                    && (0..3).all(|k| &a.p[k] + &t * (&c.p[k] - &a.p[k]) == b.p[k])
                    && (0..2).all(|k| &a.uv[k] + &t * (&c.uv[k] - &a.uv[k]) == b.uv[k])
            });
            if let Some(i) = removable {
                p.v.remove(i);
            } else {
                break;
            }
        }
    }
    Ok(())
}

/// A represented-coordinate quotient requires connected vertex groups with local
/// Euler value one, unchanged component Euler characteristics, and closed edges.
/// This adds no displacement beyond ordinary f32 rounding and never epsilon-welds.
fn coalesce_rounding(polygons: &mut Vec<Polygon>) -> Result<usize, ModelError> {
    let points = polygons
        .iter()
        .flat_map(|p| p.v.iter().map(|v| v.p.clone()))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let ids = points
        .iter()
        .enumerate()
        .map(|(i, p)| (p.clone(), i))
        .collect::<BTreeMap<_, _>>();
    let faces = polygons
        .iter()
        .map(|p| p.v.iter().map(|v| ids[&v.p]).collect::<Vec<_>>())
        .collect::<Vec<_>>();
    let mut groups = BTreeMap::<[u32; 3], Vec<usize>>::new();
    for (i, p) in points.iter().enumerate() {
        groups
            .entry([
                rounded(&p[0])?.to_bits(),
                rounded(&p[1])?.to_bits(),
                rounded(&p[2])?.to_bits(),
            ])
            .or_default()
            .push(i);
    }
    if groups.len() == points.len() {
        return Ok(0);
    }
    let edges_of = |faces: &[Vec<usize>]| -> Result<BTreeSet<[usize; 2]>, ModelError> {
        let mut counts = BTreeMap::<[usize; 2], (usize, i32)>::new();
        for f in faces {
            for i in 0..f.len() {
                let a = f[i];
                let b = f[(i + 1) % f.len()];
                let e = if a < b { [a, b] } else { [b, a] };
                let c = counts.entry(e).or_default();
                c.0 += 1;
                c.1 += if a < b { 1 } else { -1 };
            }
        }
        if counts.values().any(|&(n, w)| n != 2 || w != 0) {
            return Err(unsupported(
                "Boolean rounding quotient requires closed consistently oriented edges",
            ));
        }
        Ok(counts.into_keys().collect())
    };
    let edges = edges_of(&faces)?;
    let mut neighbors = vec![vec![]; points.len()];
    for &[a, b] in &edges {
        neighbors[a].push(b);
        neighbors[b].push(a);
    }
    let mut components = vec![usize::MAX; points.len()];
    let mut count = 0;
    for seed in 0..points.len() {
        if components[seed] != usize::MAX {
            continue;
        }
        let mut pending = vec![seed];
        components[seed] = count;
        while let Some(v) = pending.pop() {
            for &next in &neighbors[v] {
                if components[next] == usize::MAX {
                    components[next] = count;
                    pending.push(next);
                }
            }
        }
        count += 1;
    }
    let mut mapped = (0..points.len()).collect::<Vec<_>>();
    for group in groups.values().filter(|g| g.len() > 1) {
        let members = group.iter().copied().collect::<BTreeSet<_>>();
        let mut visited = BTreeSet::from([group[0]]);
        let mut pending = vec![group[0]];
        while let Some(v) = pending.pop() {
            for &next in &neighbors[v] {
                if members.contains(&next) && visited.insert(next) {
                    pending.push(next);
                }
            }
        }
        if visited.len() != group.len() {
            return Err(unsupported("Boolean f32 collision joins nonlocal vertices"));
        }
        let e = edges
            .iter()
            .filter(|[a, b]| members.contains(a) && members.contains(b))
            .count();
        let f = faces
            .iter()
            .filter(|f| f.iter().all(|v| members.contains(v)))
            .count();
        if group.len() as isize - e as isize + f as isize != 1 {
            return Err(unsupported(
                "Boolean f32 collision contracts noncontractible topology",
            ));
        }
        for &v in group {
            mapped[v] = group[0];
        }
    }
    let mut after = vec![];
    let mut kept = vec![];
    for (index, f) in faces.iter().enumerate() {
        let mut ring = vec![];
        let mut corners = vec![];
        for (corner, &v) in f.iter().enumerate() {
            let v = mapped[v];
            if ring.last() != Some(&v) {
                ring.push(v);
                corners.push(corner);
            }
        }
        if ring.len() > 1 && ring.first() == ring.last() {
            ring.pop();
            corners.pop();
        }
        if ring.len() < 3 {
            continue;
        }
        if ring.iter().copied().collect::<BTreeSet<_>>().len() != ring.len() {
            return Err(unsupported("Boolean rounding quotient pinches a face"));
        }
        let polygon = Polygon {
            v: corners
                .into_iter()
                .zip(&ring)
                .map(|(i, &v)| V {
                    p: points[v].clone(),
                    uv: polygons[index].v[i].uv.clone(),
                })
                .collect(),
            plane: polygons[index].plane.clone(),
            origin: polygons[index].origin,
            material: polygons[index].material,
            shading: polygons[index].shading,
        };
        kept.push(polygon);
        after.push(ring);
    }
    let new_edges = edges_of(&after)?;
    let signature = |faces: &[Vec<usize>], edges: &BTreeSet<[usize; 2]>| {
        let mut result = vec![0isize; count];
        let vertices = faces.iter().flatten().copied().collect::<BTreeSet<_>>();
        for v in vertices {
            result[components[v]] += 1;
        }
        for [a, _] in edges {
            result[components[*a]] -= 1;
        }
        for f in faces {
            result[components[f[0]]] += 1;
        }
        result
    };
    if signature(&faces, &edges) != signature(&after, &new_edges) {
        return Err(unsupported(
            "Boolean rounding quotient changes shell Euler characteristic",
        ));
    }
    let present = after
        .iter()
        .map(|f| components[f[0]])
        .collect::<BTreeSet<_>>();
    if present.len() != count {
        return Err(unsupported("Boolean rounding quotient removes a shell"));
    }
    // Each original shell must remain connected after the quotient.
    let mut remaining = after.iter().flatten().copied().collect::<BTreeSet<_>>();
    let mut components_after = BTreeSet::new();
    let mut adjacency = BTreeMap::<usize, Vec<usize>>::new();
    for &[a, b] in &new_edges {
        adjacency.entry(a).or_default().push(b);
        adjacency.entry(b).or_default().push(a);
    }
    while let Some(seed) = remaining.pop_first() {
        if !components_after.insert(components[seed]) {
            return Err(unsupported("Boolean rounding quotient disconnects a shell"));
        }
        let mut pending = vec![seed];
        while let Some(v) = pending.pop() {
            for &next in &adjacency[&v] {
                if remaining.remove(&next) {
                    pending.push(next);
                }
            }
        }
    }
    *polygons = kept;
    Ok(points.len() - groups.len())
}

pub(crate) fn apply(
    source: &PolyMesh,
    out: &mut PolyMesh,
    kind: BooleanKind,
    operand: &PolyMesh,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<BooleanOutput, ModelError> {
    apply_impl(
        source,
        out,
        kind,
        operand,
        &BTreeMap::new(),
        true,
        false,
        recipes,
        provenance,
    )
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_solid(
    source: &PolyMesh,
    out: &mut PolyMesh,
    kind: BooleanKind,
    operand: &PolyMesh,
    operand_roles: &BTreeMap<String, Vec<FaceId>>,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<BooleanOutput, ModelError> {
    apply_impl(
        source,
        out,
        kind,
        operand,
        operand_roles,
        false,
        false,
        recipes,
        provenance,
    )
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_attributed_solid(
    source: &PolyMesh,
    out: &mut PolyMesh,
    kind: BooleanKind,
    operand: &PolyMesh,
    operand_roles: &BTreeMap<String, Vec<FaceId>>,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<BooleanOutput, ModelError> {
    apply_impl(
        source,
        out,
        kind,
        operand,
        operand_roles,
        false,
        true,
        recipes,
        provenance,
    )
}
#[allow(clippy::too_many_arguments)]
fn apply_impl(
    source: &PolyMesh,
    out: &mut PolyMesh,
    kind: BooleanKind,
    operand: &PolyMesh,
    operand_roles: &BTreeMap<String, Vec<FaceId>>,
    convex_source: bool,
    with_attributes: bool,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<BooleanOutput, ModelError> {
    if operand_roles.len() > 128
        || operand_roles.iter().any(|(name, ids)| {
            name.is_empty()
                || name.len() > 80
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.')
                || ids.len() > MAX_SOURCE_TRIANGLES
                || ids.iter().any(|id| !operand.faces.contains_key(id))
        })
    {
        return Err(invalid("invalid Boolean operand roles"));
    }
    let mut budget = Budget {
        limit: if convex_source {
            MAX_WORK
        } else {
            MAX_SOLID_WORK
        },
        depth_limit: if convex_source { 512 } else { 192 },
        work: 0,
        fragments: 0,
    };
    let mut a = Node::default();
    a.build(
        input(source, true, convex_source, !convex_source)?,
        &mut budget,
    )?;
    let mut b = Node::default();
    b.build(
        input(operand, false, convex_source, !convex_source)?,
        &mut budget,
    )?;
    let mut charts = with_attributes.then(|| attributed::Charts::new(source, operand));
    match kind {
        BooleanKind::Union => {
            a.clip_to(&b, &mut budget)?;
            b.clip_to(&a, &mut budget)?;
            b.invert();
            b.clip_to(&a, &mut budget)?;
            b.invert();
            let mut b_polygons = Vec::new();
            b.into_all(&mut b_polygons);
            a.build(b_polygons, &mut budget)?;
        }
        BooleanKind::Difference => {
            a.invert();
            a.clip_to(&b, &mut budget)?;
            b.clip_to(&a, &mut budget)?;
            b.invert();
            b.clip_to(&a, &mut budget)?;
            b.invert();
            let mut b_polygons = Vec::new();
            b.into_all(&mut b_polygons);
            a.build(b_polygons, &mut budget)?;
            a.invert();
        }
        BooleanKind::Intersection => {
            a.invert();
            b.clip_to(&a, &mut budget)?;
            b.invert();
            a.clip_to(&b, &mut budget)?;
            b.clip_to(&a, &mut budget)?;
            let mut b_polygons = Vec::new();
            b.into_all(&mut b_polygons);
            a.build(b_polygons, &mut budget)?;
            a.invert();
        }
    }
    let mut polygons = Vec::new();
    a.into_all(&mut polygons);
    if polygons.len() > MAX_OUTPUT_POLYGONS {
        return Err(unsupported("Boolean exceeds 4096 output polygons"));
    }
    conform(&mut polygons, &mut budget)?;
    if convex_source {
        return materialize(
            source,
            out,
            kind,
            operand,
            operand_roles,
            polygons,
            charts.as_mut(),
            &mut budget,
            recipes,
            provenance,
        );
    }
    // Preserve the accepted fragment representation whenever it passes all
    // geometry and shell checks. Reconstruction is an explicit second bounded
    // representation of the SAME exact CSG result, never a relaxed validator or
    // executor fallback. Both attempts share the clipping budget.
    let mut candidate = out.clone();
    let mut candidate_recipes = BTreeMap::new();
    let mut candidate_provenance = BTreeMap::new();
    let mut original = polygons.clone();
    let first = (|| {
        if let Some(charts) = &charts {
            charts.reject_coalescing(&original, &mut budget)?;
        }
        coalesce_rounding(&mut original)?;
        let roles = materialize(
            source,
            &mut candidate,
            kind,
            operand,
            operand_roles,
            original,
            charts.as_mut(),
            &mut budget,
            &mut candidate_recipes,
            &mut candidate_provenance,
        )?;
        rebuild_edges(&mut candidate)?;
        validate(&candidate)?;
        super::solid_orientation::certify(&candidate)?;
        Ok::<_, ModelError>(roles)
    })();
    match first {
        Ok(roles) => {
            *out = candidate;
            *recipes = candidate_recipes;
            *provenance = candidate_provenance;
            return Ok(roles);
        }
        Err(e)
            if budget.work > budget.limit
                || charts
                    .as_ref()
                    .is_some_and(attributed::Charts::invalid_chart) =>
        {
            return Err(e);
        }
        Err(_) => {}
    }
    // Preserve protected attribute endpoints while removing only exact UV-affine
    // subdivisions. Every retained authored face boundary still keeps its origin.
    let authored = source
        .edges
        .values()
        .map(|e| (source, e))
        .chain(operand.edges.values().map(|e| (operand, e)))
        .filter(|(_, e)| e.seam || e.crease > 0.)
        .flat_map(|(m, e)| e.vertices.map(|v| m.vertices[&v].map(rational)))
        .collect();
    reconstruct_planar(&mut polygons, &authored, &mut budget)?;
    conform(&mut polygons, &mut budget)?;
    if let Some(charts) = &charts {
        charts.reject_coalescing(&polygons, &mut budget)?;
    }
    coalesce_rounding(&mut polygons)?;
    // Internal attempts never publish IDs, but keep allocation monotonic anyway.
    out.next_id = out.next_id.max(candidate.next_id);
    let roles = materialize(
        source,
        out,
        kind,
        operand,
        operand_roles,
        polygons,
        charts.as_mut(),
        &mut budget,
        recipes,
        provenance,
    )?;
    rebuild_edges(out)?;
    validate(out)?;
    super::solid_orientation::certify(out)?;
    Ok(roles)
}

#[allow(clippy::too_many_arguments)]
fn materialize(
    source: &PolyMesh,
    out: &mut PolyMesh,
    kind: BooleanKind,
    operand: &PolyMesh,
    operand_roles: &BTreeMap<String, Vec<FaceId>>,
    polygons: Vec<Polygon>,
    mut charts: Option<&mut attributed::Charts<'_>>,
    budget: &mut Budget,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<BooleanOutput, ModelError> {
    out.game_attributes = game::Attributes::default();
    out.vertices.clear();
    out.faces.clear();
    out.edges.clear();
    recipes.clear();
    provenance.clear();
    let mut ids = BTreeMap::<[R; 3], VertexId>::new();
    let mut represented = BTreeMap::<[u32; 3], [R; 3]>::new();
    let mut roles = BTreeMap::from([
        ("faces".into(), vec![]),
        ("source_surfaces".into(), vec![]),
        ("operand_surfaces".into(), vec![]),
        ("cut_surfaces".into(), vec![]),
    ]);
    let mut face_origin = BTreeMap::new();
    for polygon in polygons {
        let mut vertices = vec![];
        let mut uvs = vec![];
        for v in &polygon.v {
            let id = if let Some(id) = ids.get(&v.p) {
                *id
            } else {
                let position = [rounded(&v.p[0])?, rounded(&v.p[1])?, rounded(&v.p[2])?];
                let bits = position.map(f32::to_bits);
                if represented.get(&bits).is_some_and(|p| *p != v.p) {
                    return Err(unsupported(
                        "distinct exact Boolean vertices collapse under f32 rounding",
                    ));
                }
                represented.insert(bits, v.p.clone());
                let id = add_vertex(out, position)?;
                recipes.insert(
                    id,
                    PositionRecipe {
                        vertex: id,
                        terms: vec![],
                        matrix: IDENTITY,
                        offset: position,
                    },
                );
                ids.insert(v.p.clone(), id);
                id
            };
            vertices.push(id);
            uvs.push([rounded(&v.uv[0])?, rounded(&v.uv[1])?]);
        }
        let face = add_face(out, vertices, uvs, polygon.material)?;
        out.faces.get_mut(&face).unwrap().shading = polygon.shading;
        roles.get_mut("faces").unwrap().push(face);
        face_origin.insert(face, matches!(polygon.origin, Origin::Source(_)));
        if let Some(charts) = &mut charts {
            charts.transfer(&polygon, out, face, budget)?;
        }
        match polygon.origin {
            Origin::Source(id) => {
                if charts.is_none() {
                    attribute_transfer::boolean_face(source, out, id, face)?;
                }
                provenance.insert(face, vec![id]);
                roles.get_mut("source_surfaces").unwrap().push(face);
            }
            Origin::Operand(parent) => {
                if charts.is_none() {
                    attribute_transfer::boolean_face(operand, out, parent, face)?;
                }
                for (name, parents) in operand_roles {
                    if parents.contains(&parent) {
                        roles
                            .entry(format!("operand.{name}"))
                            .or_default()
                            .push(face);
                    }
                }
                provenance.insert(face, vec![]);
                roles.get_mut("operand_surfaces").unwrap().push(face);
                if kind == BooleanKind::Difference {
                    roles.get_mut("cut_surfaces").unwrap().push(face);
                }
            }
        }
    }
    // Preserve attributes only where an output edge is an exact subsegment of
    // an authored input edge. Newly introduced clipping seams default sharpness0.
    let exact_by_id = ids
        .iter()
        .map(|(p, &id)| (id, (p, point_approx_f64(p))))
        .collect::<HashMap<_, _>>();
    let authored = source
        .edges
        .values()
        .map(|e| (source, e))
        .chain(operand.edges.values().map(|e| (operand, e)))
        .filter(|(_, e)| e.seam || e.crease > 0.)
        .map(|(m, e)| {
            let a = m.vertices[&e.vertices[0]].map(rational);
            let b = m.vertices[&e.vertices[1]].map(rational);
            let af = point_approx_f64(&a);
            let bf = point_approx_f64(&b);
            (a, b, af, bf, e.seam, e.crease)
        })
        .collect::<Vec<_>>();
    let mut pairs = BTreeSet::new();
    let mut charts = BTreeMap::new();
    let mut chart_seams = BTreeSet::new();
    for f in out.faces.values() {
        for (i, j) in f.boundary_corner_pairs()? {
            let pair = key([f.vertices[i], f.vertices[j]]);
            pairs.insert(pair);
            let uv = if f.vertices[i] < f.vertices[j] {
                [f.corner_uvs[i], f.corner_uvs[j]]
            } else {
                [f.corner_uvs[j], f.corner_uvs[i]]
            };
            if let Some(old) = charts.insert(pair, uv)
                && old != uv
            {
                chart_seams.insert(pair);
            }
        }
    }
    for pair in pairs {
        let mut seam = chart_seams.contains(&pair);
        let mut crease = 0f32;
        let (p0, p0f) = exact_by_id[&pair[0]];
        let (p1, p1f) = exact_by_id[&pair[1]];
        for (a, b, af, bf, s, c) in &authored {
            budget.tick()?;
            if let (Some(af), Some(bf), Some(p0f), Some(p1f)) = (*af, *bf, p0f, p1f)
                && (!aabb_contains_approx(af, bf, p0f) || !aabb_contains_approx(af, bf, p1f))
            {
                continue;
            }
            if on_segment_exact(a, b, p0) && on_segment_exact(a, b, p1) {
                seam |= *s;
                crease = crease.max(*c);
            }
        }
        if seam || crease > 0. {
            let id = EdgeId(alloc(out)?);
            out.edges.insert(
                id,
                PolyEdge {
                    vertices: pair,
                    seam,
                    crease,
                },
            );
        }
    }
    let mut incident = BTreeMap::<[VertexId; 2], Vec<bool>>::new();
    for (id, f) in &out.faces {
        for (i, j) in f.boundary_corner_pairs()? {
            incident
                .entry(key([f.vertices[i], f.vertices[j]]))
                .or_default()
                .push(face_origin[id]);
        }
    }
    let intersections = incident
        .into_iter()
        .filter(|(_, o)| o.len() == 2 && o[0] != o[1])
        .map(|(e, _)| e)
        .collect();
    Ok(BooleanOutput {
        roles,
        edge_roles: BTreeMap::from([("intersection".into(), intersections)]),
    })
}

fn on_segment_exact(a: &[R; 3], b: &[R; 3], p: &[R; 3]) -> bool {
    let one = R::one();
    let Some(axis) = (0..3).find(|&i| a[i] != b[i]) else {
        return false;
    };
    let t = (&p[axis] - &a[axis]) / (&b[axis] - &a[axis]);
    !t.is_negative() && t <= one && (0..3).all(|i| &a[i] + &t * (&b[i] - &a[i]) == p[i])
}

/// Exact subsegment descendants, bounded to avoid unbounded named-selection transfer.
pub fn edge_descendants(
    source: &PolyMesh,
    output: &PolyMesh,
    requested: &BTreeSet<EdgeId>,
) -> Result<BTreeMap<EdgeId, Vec<EdgeId>>, ModelError> {
    if requested.len().saturating_mul(output.edges.len()) > 4_000_000 {
        return Err(unsupported("Boolean edge ancestry exceeds 4m pair budget"));
    }
    let mut result = BTreeMap::new();
    for (id, e) in source.edges.iter().filter(|(id, _)| requested.contains(id)) {
        let a_f32 = source.vertices[&e.vertices[0]];
        let b_f32 = source.vertices[&e.vertices[1]];
        let lo = std::array::from_fn::<_, 3, _>(|k| a_f32[k].min(b_f32[k]));
        let hi = std::array::from_fn::<_, 3, _>(|k| a_f32[k].max(b_f32[k]));
        let mut ab_rat: Option<([R; 3], [R; 3])> = None;
        let mut children = Vec::new();
        for (cid, child) in &output.edges {
            let c0 = output.vertices[&child.vertices[0]];
            let c1 = output.vertices[&child.vertices[1]];
            if (0..3).any(|k| c0[k] < lo[k] || c0[k] > hi[k] || c1[k] < lo[k] || c1[k] > hi[k]) {
                continue;
            }
            let (a, b) = ab_rat.get_or_insert_with(|| (a_f32.map(rational), b_f32.map(rational)));
            if on_segment_exact(a, b, &c0.map(rational))
                && on_segment_exact(a, b, &c1.map(rational))
            {
                children.push(*cid);
            }
        }
        result.insert(*id, children);
    }
    Ok(result)
}

#[cfg(test)]
mod rounding_tests {
    use super::*;
    fn cube_polygons() -> Vec<Polygon> {
        let mesh = evaluate_reference(
            &plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
            )
            .unwrap(),
        )
        .unwrap();
        input(&mesh, true, true, true).unwrap()
    }
    #[test]
    fn rounding_quotient_removes_only_a_collapsed_edge_subdivision() {
        let mut polygons = cube_polygons();
        let a = polygons[0].v[0].p.clone();
        let b = polygons[0].v[1].p.clone();
        let t = R::new(BigInt::from(1), BigInt::from(1) << 30usize);
        let p = std::array::from_fn(|k| &a[k] + &t * (&b[k] - &a[k]));
        let mut inserted = 0;
        for polygon in &mut polygons {
            let found = (0..polygon.v.len()).find(|&i| {
                let j = (i + 1) % polygon.v.len();
                (polygon.v[i].p == a && polygon.v[j].p == b)
                    || (polygon.v[i].p == b && polygon.v[j].p == a)
            });
            if let Some(i) = found {
                polygon.v.insert(
                    i + 1,
                    V {
                        p: p.clone(),
                        uv: polygon.v[i].uv.clone(),
                    },
                );
                inserted += 1;
            }
        }
        assert_eq!(inserted, 2);
        assert_eq!(coalesce_rounding(&mut polygons).unwrap(), 1);
        assert_eq!(polygons.len(), 6);
        assert!(polygons.iter().all(|p| p.v.len() == 4));
        assert!(
            polygons
                .iter()
                .flat_map(|p| p.v.iter())
                .flat_map(|v| v.p.iter())
                .all(|x| rounded(x).unwrap().abs() == 1.)
        );
    }
    #[test]
    fn rounding_quotient_rejects_nonlocal_collisions_and_shell_collapse() {
        let mut polygons = cube_polygons();
        let a = polygons[0].v[0].p.clone();
        let b = a.clone().map(|v| -v);
        let epsilon = R::from_integer(BigInt::from(1) << 110usize);
        for p in &mut polygons {
            for v in &mut p.v {
                if v.p == b {
                    v.p = std::array::from_fn(|k| &a[k] + &epsilon);
                }
            }
        }
        assert!(
            coalesce_rounding(&mut polygons)
                .unwrap_err()
                .to_string()
                .contains("nonlocal")
        );
        let mut polygons = cube_polygons();
        for p in &mut polygons {
            for v in &mut p.v {
                v.p = std::array::from_fn(|k| {
                    rational(1.) + &v.p[k] / R::from_integer(BigInt::from(1) << 30usize)
                });
            }
        }
        assert!(
            coalesce_rounding(&mut polygons)
                .unwrap_err()
                .to_string()
                .contains("noncontractible")
        );
    }
    #[test]
    fn reconstruction_preserves_authored_boundaries_and_uv_discontinuities() {
        let polygon = cube_polygons().remove(0);
        assert_eq!(polygon.v.len(), 4);
        let mut a = polygon.clone();
        a.v = [0, 1, 2].map(|i| polygon.v[i].clone()).to_vec();
        let mut b = polygon.clone();
        b.v = [0, 2, 3].map(|i| polygon.v[i].clone()).to_vec();
        let pair = vec![a, b];
        let run = |mut p: Vec<Polygon>| {
            let mut budget = Budget {
                limit: 10000,
                depth_limit: 192,
                work: 0,
                fragments: 0,
            };
            reconstruct_planar(&mut p, &BTreeSet::new(), &mut budget).unwrap();
            p
        };
        let merged = run(pair.clone());
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].v.len(), 4);
        for variant in 0..4 {
            let mut p = pair.clone();
            match variant {
                0 => p[1].origin = Origin::Operand(FaceId(999)),
                1 => p[1].material += 1,
                2 => p[1].shading = FaceShading::Smooth,
                _ => {
                    for v in &mut p[1].v {
                        v.uv[0] += rational(1.);
                    }
                }
            }
            assert_eq!(run(p).len(), 2);
        }
    }
    #[test]
    fn reconstruction_keeps_protected_collinear_attribute_endpoints() {
        let mut p = cube_polygons().remove(0);
        let two = R::from_integer(BigInt::from(2));
        let mid = V {
            p: std::array::from_fn(|k| (&p.v[0].p[k] + &p.v[1].p[k]) / &two),
            uv: std::array::from_fn(|k| (&p.v[0].uv[k] + &p.v[1].uv[k]) / &two),
        };
        let protected = BTreeSet::from([mid.p.clone()]);
        p.v.insert(1, mid);
        let mut kept = vec![p.clone()];
        let mut simplified = vec![p];
        let mut budget = Budget {
            limit: 10000,
            depth_limit: 192,
            work: 0,
            fragments: 0,
        };
        reconstruct_planar(&mut kept, &protected, &mut budget).unwrap();
        reconstruct_planar(&mut simplified, &BTreeSet::new(), &mut budget).unwrap();
        assert_eq!(kept[0].v.len(), 5);
        assert_eq!(simplified[0].v.len(), 4);
    }
}

/// Side of an oriented plane. Both publishes separated components in one mesh.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CutSide {
    Positive,
    Negative,
    Both,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn cut(
    source: &PolyMesh,
    out: &mut PolyMesh,
    origin: [f32; 3],
    normal: [f32; 3],
    keep: CutSide,
    cap: bool,
    material: u32,
    separation: f32,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<BTreeMap<String, Vec<FaceId>>, ModelError> {
    if origin.iter().chain(&normal).any(|x| !x.is_finite())
        || normal == [0.; 3]
        || !separation.is_finite()
        || separation < 0.
        || (keep == CutSide::Both && separation == 0.)
        || (keep != CutSide::Both && separation != 0.)
    {
        return Err(invalid(
            "plane cut requires finite origin, nonzero normal, and positive separation only when retaining both sides",
        ));
    }
    let n = normal.map(integer);
    let p = origin.map(integer);
    let w = (0..3).map(|k| &n[k] * &p[k]).sum();
    let plane = Plane::new(n, w);
    let mut budget = Budget {
        limit: MAX_SOLID_WORK,
        depth_limit: 192,
        work: 0,
        fragments: 0,
    };
    let mut positive = vec![];
    let mut negative = vec![];
    let mut cf = vec![];
    let mut cb = vec![];
    for polygon in input(source, true, false, true)? {
        cf.clear();
        cb.clear();
        plane.split(
            polygon,
            &mut cf,
            &mut cb,
            &mut positive,
            &mut negative,
            &mut budget,
        )?;
        // A coplanar outward face bounds material on its inward side.
        negative.append(&mut cf);
        positive.append(&mut cb);
    }
    out.vertices.clear();
    out.faces.clear();
    out.edges.clear();
    recipes.clear();
    provenance.clear();
    let mut roles = BTreeMap::from([
        ("faces".into(), vec![]),
        ("positive".into(), vec![]),
        ("negative".into(), vec![]),
        ("caps".into(), vec![]),
    ]);
    let len = dot(normal.map(f64::from), normal.map(f64::from)).sqrt();
    let unit = normal.map(|x| f64::from(x) / len);
    for (side, mut polygons) in [(CutSide::Positive, positive), (CutSide::Negative, negative)] {
        if keep != CutSide::Both && keep != side {
            continue;
        }
        conform(&mut polygons, &mut budget)?;
        let mut half = PolyMesh {
            next_id: out.next_id,
            ..PolyMesh::default()
        };
        let mut pr = BTreeMap::new();
        let mut pv = BTreeMap::new();
        materialize(
            source,
            &mut half,
            BooleanKind::Intersection,
            &PolyMesh::default(),
            &BTreeMap::new(),
            polygons,
            None,
            &mut budget,
            &mut pr,
            &mut pv,
        )?;
        let sign = if side == CutSide::Positive { 1. } else { -1. };
        if cap {
            let caps = cap_boundaries(&mut half, unit.map(|x| -sign * x), material)?;
            roles.get_mut("caps").unwrap().extend(&caps);
            for id in caps {
                pv.insert(id, vec![]);
            }
        }
        if separation > 0. {
            for (&v, p) in &mut half.vertices {
                *p = std::array::from_fn(|k| {
                    (f64::from(p[k]) + sign * unit[k] * f64::from(separation) * 0.5) as f32
                });
                pr.get_mut(&v).unwrap().offset = *p;
            }
        }
        rebuild_edges(&mut half)?;
        validate(&half)?;
        if cap {
            super::solid_orientation::certify(&half)?;
        }
        let name = if side == CutSide::Positive {
            "positive"
        } else {
            "negative"
        };
        roles.get_mut(name).unwrap().extend(half.faces.keys());
        roles.get_mut("faces").unwrap().extend(half.faces.keys());
        out.next_id = half.next_id;
        out.vertices.extend(half.vertices);
        out.faces.extend(half.faces);
        out.edges.extend(half.edges);
        recipes.extend(pr);
        provenance.extend(pv);
    }
    Ok(roles)
}

// Cap every boundary cycle, grouping holes by exact projected containment. The
// source was closed, so every newly open boundary belongs to the cutting plane.
fn cap_boundaries(
    m: &mut PolyMesh,
    normal: [f64; 3],
    material: u32,
) -> Result<Vec<FaceId>, ModelError> {
    let mut incidence = BTreeMap::<[VertexId; 2], Vec<[VertexId; 2]>>::new();
    for f in m.faces.values() {
        for (i, j) in f.boundary_corner_pairs()? {
            let e = [f.vertices[i], f.vertices[j]];
            incidence.entry(key(e)).or_default().push(e);
        }
    }
    let mut next = BTreeMap::new();
    for es in incidence.values().filter(|es| es.len() == 1) {
        if next.insert(es[0][1], es[0][0]).is_some() {
            return Err(unsupported("cut boundary branches"));
        }
    }
    let mut rings = vec![];
    while let Some((&start, _)) = next.first_key_value() {
        let mut ring = vec![];
        let mut v = start;
        loop {
            ring.push(v);
            v = next
                .remove(&v)
                .ok_or_else(|| unsupported("cut boundary is open or pinched"))?;
            if v == start {
                break;
            }
        }
        if !(3..=64).contains(&ring.len()) || rings.len() >= 64 {
            return Err(unsupported(
                "cut cap exceeds 64 rings or 3..64 corners per ring",
            ));
        }
        rings.push(ring);
    }
    let axis = (0..3)
        .max_by(|&a, &b| normal[a].abs().total_cmp(&normal[b].abs()))
        .unwrap();
    let u = (axis + 1) % 3;
    let v = (axis + 2) % 3;
    let point = |id: VertexId| [rational(m.vertices[&id][u]), rational(m.vertices[&id][v])];
    let projected = rings
        .iter()
        .map(|r| r.iter().map(|&id| point(id)).collect::<Vec<_>>())
        .collect::<Vec<_>>();
    let zero = R::from_integer(BigInt::from(0));
    let outer = projected
        .iter()
        .map(|r| {
            let area = (0..r.len())
                .map(|i| &r[i][0] * &r[(i + 1) % r.len()][1] - &r[i][1] * &r[(i + 1) % r.len()][0])
                .sum::<R>();
            if area == zero {
                return Err(unsupported("cut cap has zero projected area"));
            }
            Ok((area > zero) == (normal[axis] > 0.))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let contains = |r: &Vec<[R; 2]>, p: &[R; 2]| {
        let mut inside = false;
        for i in 0..r.len() {
            let a = &r[i];
            let b = &r[(i + 1) % r.len()];
            if (a[1] > p[1]) != (b[1] > p[1]) {
                let x = &a[0] + (&p[1] - &a[1]) * (&b[0] - &a[0]) / (&b[1] - &a[1]);
                if p[0] < x {
                    inside = !inside;
                }
            }
        }
        inside
    };
    let mut holes = BTreeMap::<usize, Vec<usize>>::new();
    for i in 0..rings.len() {
        if outer[i] {
            continue;
        }
        // Choose the innermost containing outer loop (nested solid islands allowed).
        let candidates = (0..rings.len())
            .filter(|&j| outer[j] && contains(&projected[j], &projected[i][0]))
            .collect::<Vec<_>>();
        let owner = candidates
            .iter()
            .copied()
            .find(|&j| {
                !candidates
                    .iter()
                    .any(|&k| k != j && contains(&projected[j], &projected[k][0]))
            })
            .ok_or_else(|| unsupported("cut hole has no unambiguous containing cap"))?;
        holes.entry(owner).or_default().push(i);
    }
    let mut caps = vec![];
    for i in 0..rings.len() {
        if !outer[i] {
            continue;
        }
        let mut vertices = rings[i].clone();
        let mut starts = vec![];
        for &h in holes.get(&i).into_iter().flatten() {
            starts.push(vertices.len() as u32);
            vertices.extend(&rings[h]);
        }
        if starts.len() > 16 {
            return Err(unsupported("cut cap exceeds 16 holes"));
        }
        let uv = vertices
            .iter()
            .map(|id| [m.vertices[id][u], m.vertices[id][v]])
            .collect();
        let id = add_face(m, vertices, uv, material)?;
        let f = m.faces.get_mut(&id).unwrap();
        f.hole_names = (0..starts.len()).map(|i| format!("cut_hole_{i}")).collect();
        f.hole_starts = starts;
        caps.push(id);
    }
    rebuild_edges(m)?;
    for e in m.edges.values_mut() {
        if incidence
            .get(&key(e.vertices))
            .is_some_and(|es| es.len() == 1)
        {
            e.seam = true;
        }
    }
    Ok(caps)
}
