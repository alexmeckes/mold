//! Exact rational BSP for bounded solids with convex operands. Clipping/connectivity
//! are host work; final rounded constants are GPU construction recipes.
use super::*;
use num_bigint::BigInt;
use num_rational::BigRational as R;
pub const MAX_INPUT_TRIANGLES: usize = 256;
pub const MAX_SOURCE_TRIANGLES: usize = 2048;
pub const MAX_OUTPUT_POLYGONS: usize = 4096;
pub const MAX_WORK: usize = 1_000_000;
pub const MAX_SOLID_WORK: usize = 4_000_000;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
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
#[derive(Clone, Copy)]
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
fn input(
    m: &PolyMesh,
    source: bool,
    require_convex: bool,
    preserve_polygons: bool,
) -> Result<Vec<Polygon>, ModelError> {
    let limit = if require_convex { 256 } else { 2048 };
    if m.vertices.len() > limit || m.faces.len() > limit {
        return Err(unsupported(
            "Boolean exceeds 256 input vertices/faces for convex operands or 2048 for source solids",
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
                "Boolean exceeds input triangle budget (256 convex, 2048 source)",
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
            Plane { n, w }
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
        let mut polygon = polygons[index].clone();
        polygon.v = corners
            .into_iter()
            .zip(&ring)
            .map(|(i, &v)| V {
                p: points[v].clone(),
                uv: polygons[index].v[i].uv.clone(),
            })
            .collect();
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
                || ids.len() > 256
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
    b.build(input(operand, false, true, !convex_source)?, &mut budget)?;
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
    if !convex_source {
        coalesce_rounding(&mut polygons)?;
    }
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
        match polygon.origin {
            Origin::Source(id) => {
                provenance.insert(face, vec![id]);
                roles.get_mut("source_surfaces").unwrap().push(face);
            }
            Origin::Operand(parent) => {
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
    let zero = R::from_integer(BigInt::from(0));
    let one = R::from_integer(BigInt::from(1));
    let Some(axis) = (0..3).find(|&i| a[i] != b[i]) else {
        return false;
    };
    let t = (&p[axis] - &a[axis]) / (&b[axis] - &a[axis]);
    t >= zero && t <= one && (0..3).all(|i| &a[i] + &t * (&b[i] - &a[i]) == p[i])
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
        let a = source.vertices[&e.vertices[0]].map(rational);
        let b = source.vertices[&e.vertices[1]].map(rational);
        let children = output
            .edges
            .iter()
            .filter(|(_, child)| {
                child
                    .vertices
                    .iter()
                    .all(|v| on_segment_exact(&a, &b, &output.vertices[v].map(rational)))
            })
            .map(|(id, _)| *id)
            .collect();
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
}
