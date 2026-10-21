//! Exact rational BSP for bounded convex input solids. Clipping/connectivity
//! are host work; final rounded constants are GPU construction recipes.
use super::*;
use num_bigint::BigInt;
use num_rational::BigRational as R;
pub const MAX_INPUT_TRIANGLES: usize = 256;
pub const MAX_OUTPUT_POLYGONS: usize = 4096;
pub const MAX_WORK: usize = 1_000_000;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BooleanKind {
    Union,
    Difference,
    Intersection,
}
pub(crate) struct BooleanOutput {
    pub roles: BTreeMap<String, Vec<FaceId>>,
}
#[derive(Clone, Copy)]
enum Origin {
    Source(FaceId),
    Operand,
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
    polygons: Vec<Polygon>,
    front: Option<Box<Node>>,
    back: Option<Box<Node>>,
}
struct Budget {
    work: usize,
    fragments: usize,
}
impl Budget {
    fn tick(&mut self) -> Result<(), ModelError> {
        self.work += 1;
        if self.work > MAX_WORK {
            return Err(unsupported("Boolean exact clipping work budget exceeded"));
        }
        Ok(())
    }
}
fn integer(v: f32) -> BigInt {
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
        let top = (n >> shift as usize).to_string().parse::<f64>().unwrap();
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
impl Plane {
    fn distance(&self, p: &[R; 3]) -> R {
        (0..3)
            .map(|i| R::from_integer(self.n[i].clone()) * &p[i])
            .sum::<R>()
            - R::from_integer(self.w.clone())
    }
    fn flip(&mut self) {
        self.n = self.n.clone().map(|x| -x);
        self.w = -self.w.clone();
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
        let ds = p.v.iter().map(|v| self.distance(&v.p)).collect::<Vec<_>>();
        let zero = R::from_integer(BigInt::from(0));
        let types = ds
            .iter()
            .map(|d| {
                if *d > zero {
                    1
                } else if *d < zero {
                    2
                } else {
                    0
                }
            })
            .collect::<Vec<_>>();
        let all = types.iter().fold(0, |a, b| a | b);
        match all {
            0 => {
                let dot = (0..3).map(|i| &self.n[i] * &p.plane.n[i]).sum::<BigInt>();
                if dot > BigInt::from(0) {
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
                let mut f = vec![];
                let mut b = vec![];
                for i in 0..p.v.len() {
                    let j = (i + 1) % p.v.len();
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
                for (v, target) in [(f, front), (b, back)] {
                    if v.len() > 64 {
                        return Err(unsupported(
                            "Boolean intermediate polygon exceeds 64 corners",
                        ));
                    }
                    if v.len() >= 3 {
                        let mut child = p.clone();
                        child.v = v;
                        target.push(child);
                    }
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
        if polygons.is_empty() {
            return Ok(());
        }
        if self.plane.is_none() {
            self.plane = Some(polygons[0].plane.clone());
        }
        let mut f = vec![];
        let mut back = vec![];
        for p in polygons {
            let mut cf = vec![];
            let mut cb = vec![];
            self.plane
                .as_ref()
                .unwrap()
                .split(p, &mut cf, &mut cb, &mut f, &mut back, b)?;
            self.polygons.extend(cf);
            self.polygons.extend(cb);
        }
        if !f.is_empty() {
            self.front
                .get_or_insert_with(Default::default)
                .build(f, b)?;
        }
        if !back.is_empty() {
            self.back
                .get_or_insert_with(Default::default)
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
        for p in polygons {
            let mut cf = vec![];
            let mut cb = vec![];
            plane.split(p, &mut cf, &mut cb, &mut f, &mut back, b)?;
            f.extend(cf);
            back.extend(cb);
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
    fn all(&self) -> Vec<Polygon> {
        let mut p = self.polygons.clone();
        if let Some(n) = &self.front {
            p.extend(n.all());
        }
        if let Some(n) = &self.back {
            p.extend(n.all());
        }
        p
    }
}
fn input(m: &PolyMesh, source: bool) -> Result<Vec<Polygon>, ModelError> {
    if m.vertices.len() > 256 || m.faces.len() > 256 {
        return Err(unsupported(
            "Boolean exceeds 256 input vertices/faces per solid",
        ));
    }
    validate(m)?;
    let used = m
        .faces
        .values()
        .flat_map(|f| f.vertices.iter().copied())
        .collect::<BTreeSet<_>>();
    if m.faces.is_empty() {
        return Err(unsupported(
            "Boolean requires nonempty closed convex solids",
        ));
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
    let mut out = vec![];
    for (&id, f) in &m.faces {
        for t in face_triangles(m, f)? {
            if out.len() >= MAX_INPUT_TRIANGLES {
                return Err(unsupported("Boolean exceeds 256 input triangles per solid"));
            }
            let p = t.map(|i| m.vertices[&f.vertices[i]].map(integer));
            let a = std::array::from_fn::<_, 3, _>(|i| &p[1][i] - &p[0][i]);
            let c = std::array::from_fn::<_, 3, _>(|i| &p[2][i] - &p[0][i]);
            let n = [
                &a[1] * &c[2] - &a[2] * &c[1],
                &a[2] * &c[0] - &a[0] * &c[2],
                &a[0] * &c[1] - &a[1] * &c[0],
            ];
            let w = (0..3).map(|i| &n[i] * &p[0][i]).sum();
            let plane = Plane { n, w };
            for id in &used {
                let vertex = m.vertices[id].map(rational);
                if plane.distance(&vertex) > R::from_integer(BigInt::from(0)) {
                    return Err(unsupported(
                        "Boolean inputs must be outward-oriented convex solids; nonconvex or inward source is unsupported",
                    ));
                }
            }
            out.push(Polygon {
                v: t.iter()
                    .map(|&i| V {
                        p: m.vertices[&f.vertices[i]].map(rational),
                        uv: f.corner_uvs[i].map(rational),
                    })
                    .collect(),
                plane,
                origin: if source {
                    Origin::Source(id)
                } else {
                    Origin::Operand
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
    let zero = R::from_integer(BigInt::from(0));
    let one = R::from_integer(BigInt::from(1));
    for polygon in polygons {
        let mut vertices = vec![];
        for i in 0..polygon.v.len() {
            let a = &polygon.v[i];
            let b = &polygon.v[(i + 1) % polygon.v.len()];
            if a.p == b.p {
                continue;
            }
            vertices.push(a.clone());
            let d = std::array::from_fn::<_, 3, _>(|k| &b.p[k] - &a.p[k]);
            let axis = (0..3).find(|&k| d[k] != zero).unwrap();
            let mut added = vec![];
            for p in &points {
                budget.tick()?;
                let t = (&p[axis] - &a.p[axis]) / &d[axis];
                if t > zero && t < one && (0..3).all(|k| &a.p[k] + &t * &d[k] == p[k]) {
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
pub(crate) fn apply(
    source: &PolyMesh,
    out: &mut PolyMesh,
    kind: BooleanKind,
    operand: &PolyMesh,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<BooleanOutput, ModelError> {
    let mut budget = Budget {
        work: 0,
        fragments: 0,
    };
    let mut a = Node::default();
    a.build(input(source, true)?, &mut budget)?;
    let mut b = Node::default();
    b.build(input(operand, false)?, &mut budget)?;
    match kind {
        BooleanKind::Union => {
            a.clip_to(&b, &mut budget)?;
            b.clip_to(&a, &mut budget)?;
            b.invert();
            b.clip_to(&a, &mut budget)?;
            b.invert();
            a.build(b.all(), &mut budget)?;
        }
        BooleanKind::Difference => {
            a.invert();
            a.clip_to(&b, &mut budget)?;
            b.clip_to(&a, &mut budget)?;
            b.invert();
            b.clip_to(&a, &mut budget)?;
            b.invert();
            a.build(b.all(), &mut budget)?;
            a.invert();
        }
        BooleanKind::Intersection => {
            a.invert();
            b.clip_to(&a, &mut budget)?;
            b.invert();
            a.clip_to(&b, &mut budget)?;
            b.clip_to(&a, &mut budget)?;
            a.build(b.all(), &mut budget)?;
            a.invert();
        }
    }
    let mut polygons = a.all();
    if polygons.len() > MAX_OUTPUT_POLYGONS {
        return Err(unsupported("Boolean exceeds 4096 output polygons"));
    }
    conform(&mut polygons, &mut budget)?;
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
        match polygon.origin {
            Origin::Source(id) => {
                provenance.insert(face, vec![id]);
                roles.get_mut("source_surfaces").unwrap().push(face);
            }
            Origin::Operand => {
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
        .map(|(p, &id)| (id, p))
        .collect::<BTreeMap<_, _>>();
    let authored = source
        .edges
        .values()
        .map(|e| (source, e))
        .chain(operand.edges.values().map(|e| (operand, e)))
        .filter(|(_, e)| e.seam || e.crease > 0.)
        .map(|(m, e)| {
            (
                m.vertices[&e.vertices[0]].map(rational),
                m.vertices[&e.vertices[1]].map(rational),
                e.seam,
                e.crease,
            )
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
        for (a, b, s, c) in &authored {
            budget.tick()?;
            if on_segment_exact(a, b, exact_by_id[&pair[0]])
                && on_segment_exact(a, b, exact_by_id[&pair[1]])
            {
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
    Ok(BooleanOutput { roles })
}

fn on_segment_exact(a: &[R; 3], b: &[R; 3], p: &[R; 3]) -> bool {
    let zero = R::from_integer(BigInt::from(0));
    let one = R::from_integer(BigInt::from(1));
    let Some(axis) = (0..3).find(|&i| a[i] != b[i]) else {
        return false;
    };
    let t = (&p[axis] - &a[axis]) / (&b[axis] - &a[axis]);
    t >= zero && t <= one && (0..3).all(|i| &a[i] + &t * (&b[i] - &a[i]) == p[i])
}
