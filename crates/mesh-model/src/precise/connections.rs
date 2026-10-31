//! Explicit, bounded binary64 boundary connections. Selection is exact and
//! correspondence is declared; no nearest-point welding or hidden resampling.
use super::*;
use num_bigint::BigInt;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpenParams {}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CapParams {
    /// First ring is the outer boundary; subsequent rings are holes.
    pub anchors: Vec<[f64; 3]>,
    #[serde(default)]
    pub material: u32,
    #[serde(default)]
    pub shading: FaceShading,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ResampleParams {
    pub anchors: Vec<[f64; 3]>,
    /// A positive integral refinement of every selected loop, retaining corners.
    pub count: u32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BridgeParams {
    pub first_anchors: Vec<[f64; 3]>,
    pub second_anchors: Vec<[f64; 3]>,
    #[serde(default)]
    pub seam_offsets: Vec<u32>,
    #[serde(default)]
    pub material: u32,
    #[serde(default)]
    pub shading: FaceShading,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StitchPlacement {
    Exact,
    First,
    Second,
    Midpoint,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StitchParams {
    pub first_anchors: Vec<[f64; 3]>,
    pub second_anchors: Vec<[f64; 3]>,
    #[serde(default)]
    pub seam_offsets: Vec<u32>,
    pub placement: StitchPlacement,
    pub max_displacement: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StitchMotionPair {
    pub kept: VertexId,
    pub removed: VertexId,
    pub first: [f64; 3],
    pub second: [f64; 3],
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StitchMotionCheck {
    pub pairs: Vec<StitchMotionPair>,
    pub max_displacement: f64,
}

type Pair = [VertexId; 2];
type Owner = (FaceId, usize, usize);
fn incidence(m: &PreciseMeshV1) -> Result<BTreeMap<Pair, Vec<Owner>>, ModelError> {
    let mut owners = BTreeMap::<Pair, Vec<Owner>>::new();
    for (&id, f) in &m.faces {
        for (a, b) in f.boundary_corner_pairs()? {
            owners
                .entry(key([f.vertices[a], f.vertices[b]]))
                .or_default()
                .push((id, a, b));
        }
    }
    Ok(owners)
}
#[derive(Clone)]
struct Loop {
    vertices: Vec<VertexId>,
}
fn ordered_loops(m: &PreciseMeshV1, edges: &[EdgeId]) -> Result<Vec<Loop>, ModelError> {
    if edges.is_empty()
        || edges.len() > 1024
        || edges.iter().copied().collect::<BTreeSet<_>>().len() != edges.len()
    {
        return Err(invalid(
            "precise boundary requires unique bounded edge targets",
        ));
    }
    let owners = incidence(m)?;
    let mut outgoing = BTreeMap::new();
    let mut incoming = BTreeSet::new();
    for id in edges {
        let edge = m
            .edges
            .get(id)
            .ok_or_else(|| invalid("missing precise boundary edge"))?;
        let owner = &owners[&key(edge.vertices)];
        if owner.len() != 1 {
            return Err(unsupported(
                "precise connection targets must be free boundary edges",
            ));
        }
        let (face, a, b) = owner[0];
        let f = &m.faces[&face];
        let (a, b) = (f.vertices[a], f.vertices[b]);
        if outgoing.insert(a, b).is_some() || !incoming.insert(b) {
            return Err(unsupported("precise boundary branches or touches itself"));
        }
    }
    if outgoing.keys().copied().collect::<BTreeSet<_>>() != incoming {
        return Err(unsupported(
            "precise boundary target must contain complete closed loops",
        ));
    }
    let mut unused = outgoing.keys().copied().collect::<BTreeSet<_>>();
    let mut loops = vec![];
    while let Some(&start) = unused.first() {
        let mut vertices = vec![];
        let mut v = start;
        loop {
            if !unused.remove(&v) {
                return Err(invalid("repeated boundary vertex"));
            }
            vertices.push(v);
            v = outgoing[&v];
            if v == start {
                break;
            }
        }
        if !(3..=128).contains(&vertices.len()) {
            return Err(unsupported("precise boundary loops require 3..128 corners"));
        }
        loops.push(Loop { vertices });
        if loops.len() > 16 {
            return Err(unsupported("precise connection permits at most 16 loops"));
        }
    }
    Ok(loops)
}
fn selected_loops(
    m: &PreciseMeshV1,
    edges: &[EdgeId],
    anchors: &[[f64; 3]],
) -> Result<Vec<Loop>, ModelError> {
    if edges.len() > 256
        || anchors.is_empty()
        || anchors.len() > 16
        || anchors.iter().flatten().any(|x| !x.is_finite())
    {
        return Err(invalid(
            "precise connection requires 1..256 edges and 1..16 finite exact anchors",
        ));
    }
    let mut loops = ordered_loops(m, edges)?;
    let mut result = vec![];
    if anchors.len() != loops.len() {
        return Err(invalid("one exact anchor required per selected loop"));
    }
    for anchor in anchors {
        let hits = loops
            .iter()
            .enumerate()
            .flat_map(|(i, l)| {
                l.vertices
                    .iter()
                    .enumerate()
                    .filter_map(move |(k, v)| (m.vertices[v] == *anchor).then_some((i, k)))
            })
            .collect::<Vec<_>>();
        if hits.len() != 1 {
            return Err(unsupported(
                "boundary anchor must equal exactly one retained source vertex, without fuzzy matching",
            ));
        }
        let (i, k) = hits[0];
        let mut l = loops.remove(i);
        l.vertices.rotate_left(k);
        result.push(l);
    }
    Ok(result)
}
fn loop_pairs(l: &Loop) -> impl Iterator<Item = Pair> + '_ {
    (0..l.vertices.len()).map(|i| [l.vertices[i], l.vertices[(i + 1) % l.vertices.len()]])
}
fn boundary_owner(m: &PreciseMeshV1, pair: Pair) -> Result<Owner, ModelError> {
    let owners = incidence(m)?;
    let v = &owners[&key(pair)];
    if v.len() != 1 {
        return Err(invalid(
            "connection source edge lost unique boundary ownership",
        ));
    }
    Ok(v[0])
}
fn corner_at(m: &PreciseMeshV1, owner: Owner, v: VertexId) -> usize {
    let f = &m.faces[&owner.0];
    if f.vertices[owner.1] == v {
        owner.1
    } else {
        owner.2
    }
}
fn distance_lower(n: BigInt, d: BigInt) -> f64 {
    if n <= BigInt::from(0) || d <= BigInt::from(0) {
        return 0.;
    }
    let e = (n.bits() as i64 - 1 - d.bits() as i64 - 2148).div_euclid(2);
    match e {
        ..=-1075 => 0.,
        -1074..=-1023 => f64::from_bits(1u64 << (e + 1074)),
        -1022..=1023 => f64::from_bits(((e + 1023) as u64) << 52),
        _ => f64::INFINITY,
    }
}
fn exact_sub(a: &[BigInt; 3], b: &[BigInt; 3]) -> [BigInt; 3] {
    std::array::from_fn(|i| &a[i] - &b[i])
}
fn exact_dot(a: &[BigInt; 3], b: &[BigInt; 3]) -> BigInt {
    (0..3).map(|i| &a[i] * &b[i]).sum()
}
fn motion_within(target: [f64; 3], origin: [f64; 3], squared_radius: &BigInt) -> bool {
    let delta = exact_sub(
        &target.map(spatial::dyadic64),
        &origin.map(spatial::dyadic64),
    );
    exact_dot(&delta, &delta) <= *squared_radius
}
fn motion_shape(check: &StitchMotionCheck) -> Result<(), ModelError> {
    if check.pairs.is_empty()
        || check.pairs.len() > 256
        || !check.max_displacement.is_finite()
        || check.max_displacement < 0.
        || check.max_displacement > 1e6
        || check
            .pairs
            .iter()
            .flat_map(|p| p.first.iter().chain(&p.second))
            .any(|x| !x.is_finite())
        || check
            .pairs
            .iter()
            .flat_map(|p| [p.kept, p.removed])
            .collect::<BTreeSet<_>>()
            .len()
            != 2 * check.pairs.len()
    {
        return Err(invalid(
            "invalid bounded, unique stitch-motion endpoint check",
        ));
    }
    Ok(())
}
pub(super) fn check_stitch_motion_binding(
    source: &PreciseMeshV1,
    topology: &PreciseMeshV1,
    check: &StitchMotionCheck,
) -> Result<(), ModelError> {
    motion_shape(check)?;
    for p in &check.pairs {
        if source.vertices.get(&p.kept).map(|q| q.map(f64::to_bits))
            != Some(p.first.map(f64::to_bits))
            || source.vertices.get(&p.removed).map(|q| q.map(f64::to_bits))
                != Some(p.second.map(f64::to_bits))
            || !topology.vertices.contains_key(&p.kept)
            || topology.vertices.contains_key(&p.removed)
        {
            return Err(invalid(
                "stitch-motion endpoints differ from immutable plan source or welded topology",
            ));
        }
    }
    Ok(())
}
pub(super) fn check_stitch_motion(
    mesh: &PreciseMeshV1,
    check: &StitchMotionCheck,
) -> Result<(), ModelError> {
    motion_shape(check)?;
    let radius = spatial::dyadic64(check.max_displacement);
    let squared_radius = &radius * &radius;
    for p in &check.pairs {
        let target = mesh
            .vertices
            .get(&p.kept)
            .ok_or_else(|| invalid("stitch-motion kept vertex is missing"))?;
        if target.iter().any(|x| !x.is_finite())
            || mesh.vertices.contains_key(&p.removed)
            || !motion_within(*target, p.first, &squared_radius)
            || !motion_within(*target, p.second, &squared_radius)
        {
            return Err(unsupported(
                "precise stitch decoded placement exceeds exact original-endpoint displacement bound",
            ));
        }
    }
    Ok(())
}
fn endpoint_distance(p: &[BigInt; 3], a: &[BigInt; 3], b: &[BigInt; 3]) -> f64 {
    let u = exact_sub(b, a);
    let q = exact_sub(p, a);
    let uu = exact_dot(&u, &u);
    let qu = exact_dot(&q, &u);
    if qu <= BigInt::from(0) {
        distance_lower(exact_dot(&q, &q), BigInt::from(1))
    } else if qu >= uu {
        let q = exact_sub(p, b);
        distance_lower(exact_dot(&q, &q), BigInt::from(1))
    } else {
        distance_lower(exact_dot(&q, &q) * &uu - &qu * &qu, uu)
    }
}
fn loop_feature(m: &PreciseMeshV1, loops: &[Loop]) -> Result<f64, ModelError> {
    let pairs = loops.iter().flat_map(loop_pairs).collect::<Vec<_>>();
    let points = pairs
        .iter()
        .flatten()
        .map(|v| (*v, m.vertices[v].map(spatial::dyadic64)))
        .collect::<BTreeMap<_, _>>();
    let mut feature = f64::INFINITY;
    for (i, [a, b]) in pairs.iter().copied().enumerate() {
        feature = feature.min(endpoint_distance(&points[&a], &points[&b], &points[&b]));
        for [c, d] in pairs[i + 1..].iter().copied() {
            for (p, u, v) in [(a, c, d), (b, c, d), (c, a, b), (d, a, b)] {
                if p != u && p != v {
                    feature = feature.min(endpoint_distance(&points[&p], &points[&u], &points[&v]));
                }
            }
            if [c, d].contains(&a) || [c, d].contains(&b) {
                continue;
            }
            // Interior/interior closest points are needed for skew 3D segments.
            let u = exact_sub(&points[&b], &points[&a]);
            let v = exact_sub(&points[&d], &points[&c]);
            let w = exact_sub(&points[&a], &points[&c]);
            let aa = exact_dot(&u, &u);
            let bb = exact_dot(&u, &v);
            let cc = exact_dot(&v, &v);
            let dd = exact_dot(&u, &w);
            let ee = exact_dot(&v, &w);
            let den = &aa * &cc - &bb * &bb;
            if den > BigInt::from(0) {
                let s = &bb * &ee - &cc * &dd;
                let t = &aa * &ee - &bb * &dd;
                if s >= BigInt::from(0) && s <= den && t >= BigInt::from(0) && t <= den {
                    feature = feature.min(distance_lower(
                        exact_dot(&w, &w) * &den + s * dd - t * ee,
                        den,
                    ));
                }
            }
        }
    }
    if !feature.is_finite() || feature <= 0. {
        return Err(unsupported(
            "precise connection boundary clearance is collapsed or unauditable",
        ));
    }
    Ok(feature)
}
fn closed_checks(
    mesh: &PreciseMeshV1,
    touched: &[FaceId],
) -> Result<Vec<PreciseGeometryCheckV1>, ModelError> {
    let owners = incidence(mesh)?;
    let mut vertex_faces = BTreeMap::<VertexId, Vec<FaceId>>::new();
    for (&id, f) in &mesh.faces {
        for &v in &f.vertices {
            vertex_faces.entry(v).or_default().push(id);
        }
    }
    let mut seen = BTreeSet::<FaceId>::new();
    let mut checks = vec![];
    for &root in touched {
        if seen.contains(&root) {
            continue;
        }
        let mut component = BTreeSet::new();
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            if !component.insert(id) {
                continue;
            }
            for v in &mesh.faces[&id].vertices {
                stack.extend(
                    vertex_faces[v]
                        .iter()
                        .filter(|f| !component.contains(*f))
                        .copied(),
                );
            }
        }
        seen.extend(component.iter().copied());
        let closed = component.iter().all(|id| {
            mesh.faces[id]
                .boundary_corner_pairs()
                .unwrap()
                .iter()
                .all(|&(a, b)| {
                    owners[&key([mesh.faces[id].vertices[a], mesh.faces[id].vertices[b]])].len()
                        == 2
                })
        });
        if closed {
            if component.len() > 8192 || checks.len() >= 16 {
                return Err(unsupported(
                    "precise connection closed-component certificate budget",
                ));
            }
            checks.push(PreciseGeometryCheckV1::ConstructedSolid {
                faces: component.into_iter().collect(),
            });
        }
    }
    Ok(checks)
}
struct Builder {
    source: PreciseMeshV1,
    mesh: PreciseMeshV1,
    positions: Vec<PrecisePositionRecipeV1>,
    faces: BTreeMap<String, Vec<FaceId>>,
    vertices: BTreeMap<String, Vec<VertexId>>,
    edges: BTreeMap<String, Vec<Pair>>,
    provenance: BTreeMap<FaceId, Vec<FaceId>>,
    attributes: BTreeMap<Pair, (bool, f32)>,
    scale: f64,
    checks: Vec<PreciseGeometryCheckV1>,
}
impl Builder {
    fn new(source: &PreciseMeshV1) -> Result<Self, ModelError> {
        validate(source)?;
        Ok(Self {
            source: source.clone(),
            mesh: source.clone(),
            positions: vec![],
            faces: BTreeMap::from([("faces".into(), vec![])]),
            vertices: BTreeMap::new(),
            edges: BTreeMap::new(),
            provenance: BTreeMap::new(),
            attributes: BTreeMap::new(),
            scale: f64::INFINITY,
            checks: vec![],
        })
    }
    fn alloc(&mut self) -> Result<u64, ModelError> {
        let id = self.mesh.next_id;
        self.mesh.next_id = id
            .checked_add(1)
            .ok_or_else(|| invalid("precise connection ID space exhausted"))?;
        Ok(id)
    }
    fn remove_face(&mut self, id: FaceId) {
        self.mesh.faces.remove(&id);
        self.mesh.game_attributes.colors.remove(&id);
        self.mesh.game_attributes.uv1.remove(&id);
    }
    fn position(&mut self, id: VertexId, anchor_id: VertexId, target: [f64; 3]) {
        let anchor = self.source.vertices[&anchor_id];
        let delta = sub(target, anchor);
        let residual = delta.map(|x| x as f32);
        let offset = std::array::from_fn(|i| (delta[i] - f64::from(residual[i])) as f32);
        self.mesh.vertices.insert(id, target);
        self.positions.push(PrecisePositionRecipeV1 {
            vertex: id,
            anchor_vertex: anchor_id,
            anchor,
            residual,
            offset,
            target,
            max_error: 1.,
        });
    }
    fn face(
        &mut self,
        vertices: Vec<VertexId>,
        uv: Vec<[f32; 2]>,
        material: u32,
        shading: FaceShading,
        parent: Option<FaceId>,
    ) -> Result<FaceId, ModelError> {
        let id = FaceId(self.alloc()?);
        let diagonal = (vertices.len() == 4).then_some(QuadDiagonal::ZeroTwo);
        self.mesh.faces.insert(
            id,
            PolyFace {
                vertices,
                corner_uvs: uv,
                material,
                shading,
                hole_starts: vec![],
                hole_names: vec![],
                quad_diagonal: diagonal,
            },
        );
        self.faces.get_mut("faces").unwrap().push(id);
        if let Some(p) = parent {
            self.provenance.insert(id, vec![p]);
        }
        Ok(id)
    }
    fn loop_role(&mut self, name: String, l: &Loop) {
        self.vertices.insert(name.clone(), l.vertices.clone());
        self.edges.insert(name, loop_pairs(l).collect());
    }
    fn finish(mut self) -> Result<PreciseOperationPlanV1, ModelError> {
        if self.mesh.vertices.len() > 100000
            || self.mesh.faces.len() > 100000
            || self.positions.len() > 2048
            || self.faces["faces"].len() > 4096
        {
            return Err(unsupported(
                "precise connection entity/refinement budget exceeded",
            ));
        }
        super::subdivision::rebuild_edges(&mut self.mesh, &self.attributes)?;
        let global = super::dimensional::feature(
            &self.mesh,
            &self.mesh.faces.keys().copied().collect::<Vec<_>>(),
        )?;
        let scale = global.min(self.scale);
        if self.positions.iter().any(|r| {
            r.anchor
                .iter()
                .chain(&r.target)
                .any(|x| !x.is_finite() || x.abs() > scale * 1e8)
        }) {
            return Err(unsupported(
                "precise connection exceeds source-clearance-relative coordinate range 1e8",
            ));
        }
        for r in &mut self.positions {
            r.max_error = scale * 1e-12;
        }
        let table = self
            .mesh
            .edges
            .iter()
            .map(|(id, e)| (key(e.vertices), *id))
            .collect::<BTreeMap<_, _>>();
        let edge_roles = self
            .edges
            .into_iter()
            .map(|(name, pairs)| {
                let ids = pairs
                    .iter()
                    .map(|p| {
                        table
                            .get(&key(*p))
                            .copied()
                            .ok_or_else(|| invalid("connection role edge absent"))
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                Ok((name, ids))
            })
            .collect::<Result<BTreeMap<_, _>, ModelError>>()?;
        let mut geometry_checks = closed_checks(&self.mesh, &self.faces["faces"])?;
        geometry_checks.extend(self.checks);
        let plan = PreciseOperationPlanV1 {
            source: self.source,
            topology: self.mesh,
            positions: self.positions,
            authored_anchors: BTreeMap::new(),
            geometry_checks,
            audit: None,
            output_roles: self.faces,
            vertex_roles: self.vertices,
            edge_roles,
            provenance: self.provenance,
        };
        validate_plan(&plan)?;
        execute_reference(&plan)?;
        Ok(plan)
    }
}
/// Remove selected cap regions atomically, retaining all other faces and all
/// source vertices, including vertices made isolated by removal. Their persistent
/// IDs and binary64 coordinates remain available; no implicit cleanup is performed.
pub fn open_boundary(
    source: &PreciseMeshV1,
    faces: &[FaceId],
    _: &OpenParams,
) -> Result<PreciseOperationPlanV1, ModelError> {
    let mut b = Builder::new(source)?;
    if faces.is_empty()
        || faces.len() > 256
        || faces.iter().copied().collect::<BTreeSet<_>>().len() != faces.len()
        || faces.iter().any(|f| !source.faces.contains_key(f))
    {
        return Err(invalid("precise open requires 1..256 unique live faces"));
    }
    let selected = faces.iter().copied().collect::<BTreeSet<_>>();
    let old = incidence(source)?;
    for id in faces {
        b.remove_face(*id);
    }
    let remaining = incidence(&b.mesh)?;
    let mut boundary = vec![];
    let mut adjacent = BTreeSet::new();
    for (id, e) in &source.edges {
        if let Some(o) = remaining.get(&key(e.vertices))
            && o.len() == 1
            && old[&key(e.vertices)]
                .iter()
                .any(|x| selected.contains(&x.0))
        {
            boundary.push(*id);
            adjacent.insert(o[0].0);
        }
    }
    let loops = ordered_loops(&b.mesh, &boundary)?;
    let mut all_vertices = vec![];
    let mut all_edges = vec![];
    for (i, l) in loops.iter().enumerate() {
        b.loop_role(format!("boundary_{i}"), l);
        all_vertices.extend(&l.vertices);
        all_edges.extend(loop_pairs(l));
    }
    b.vertices.insert("boundary".into(), all_vertices);
    b.edges.insert("boundary".into(), all_edges);
    b.faces
        .insert("faces".into(), adjacent.into_iter().collect());
    b.finish()
}
/// Fill one planar outer loop and its holes, reversing existing boundary traversal.
pub fn cap_boundary(
    source: &PreciseMeshV1,
    edges: &[EdgeId],
    params: &CapParams,
) -> Result<PreciseOperationPlanV1, ModelError> {
    let mut b = Builder::new(source)?;
    let loops = selected_loops(source, edges, &params.anchors)?;
    b.scale = loop_feature(source, &loops)?;
    let outer = &loops[0].vertices;
    let base = source.vertices[&outer[0]];
    let mut n = [0.; 3];
    for p in outer[1..].windows(2) {
        let q = cross(
            sub(source.vertices[&p[0]], base),
            sub(source.vertices[&p[1]], base),
        );
        for k in 0..3 {
            n[k] += q[k];
        }
    }
    if norm(n) == 0. || !norm(n).is_finite() {
        return Err(unsupported(
            "precise cap outer boundary has collapsed plane",
        ));
    }
    n = n.map(|x| x / norm(n));
    let drop = (0..3)
        .max_by(|&i, &j| n[i].abs().total_cmp(&n[j].abs()))
        .unwrap();
    let mut axes = match drop {
        0 => [1, 2],
        1 => [2, 0],
        _ => [0, 1],
    };
    // The projected cap is CCW while its boundary opposes the source traversal.
    if n[drop] > 0. {
        axes.swap(0, 1);
    }
    let mut points = vec![];
    let mut vertices = vec![];
    let mut ranges = vec![];
    for l in &loops {
        let start = points.len();
        for &v in &l.vertices {
            let p = source.vertices[&v];
            if dot(sub(p, base), n).abs() > b.scale * 1e-10 {
                return Err(unsupported(
                    "precise cap requires a common planar boundary within feature-relative 1e-10",
                ));
            }
            points.push([p[axes[0]], p[axes[1]]]);
            vertices.push(v);
        }
        ranges.push(start..points.len());
    }
    // Source boundary winds clockwise in this chart; reverse each ring for cap.
    for r in &ranges {
        points[r.clone()].reverse();
        vertices[r.clone()].reverse();
    }
    let triangles =
        super::profile_triangulation::triangulate_connection_boundaries(&points, &ranges, 1.)?;
    let mut colors_by_vertex = BTreeMap::new();
    let mut color_presence = BTreeSet::new();
    let mut uv1_presence = BTreeSet::new();
    for l in &loops {
        for pair in loop_pairs(l) {
            let o = boundary_owner(source, pair)?;
            color_presence.insert(source.game_attributes.colors.contains_key(&o.0));
            uv1_presence.insert(source.game_attributes.uv1.contains_key(&o.0));
            if let Some(colors) = source.game_attributes.colors.get(&o.0) {
                for v in pair {
                    let color = colors[corner_at(source, o, v)];
                    if colors_by_vertex
                        .insert(v, color)
                        .is_some_and(|old| old != color)
                    {
                        return Err(unsupported(
                            "precise cap rejects ambiguous incoming/outgoing boundary corner colors",
                        ));
                    }
                }
            }
        }
    }
    if color_presence.len() > 1 || uv1_presence.len() > 1 {
        return Err(unsupported(
            "precise cap requires consistent boundary corner attribute channels",
        ));
    }
    for t in triangles {
        let ids = t.map(|i| vertices[i]);
        let id = b.face(
            ids.to_vec(),
            vec![[0., 0.], [1., 0.], [0., 1.]],
            params.material,
            params.shading,
            None,
        )?;
        if color_presence.contains(&true) {
            b.mesh
                .game_attributes
                .colors
                .insert(id, ids.iter().map(|v| colors_by_vertex[v]).collect());
        }
        if uv1_presence.contains(&true) {
            b.mesh
                .game_attributes
                .uv1
                .insert(id, vec![[0., 0.], [1., 0.], [0., 1.]]);
        }
        // Every cap triangle owns an independent unit UV0/UV1 chart.
        for i in 0..3 {
            let pair = key([ids[i], ids[(i + 1) % 3]]);
            let crease = source
                .edges
                .values()
                .find(|e| key(e.vertices) == pair)
                .map_or(0., |e| e.crease);
            b.attributes.insert(pair, (true, crease));
        }
        for (i, l) in loops.iter().enumerate() {
            if ids.iter().any(|v| l.vertices.contains(v)) {
                b.faces.entry(format!("loop_{i}")).or_default().push(id);
            }
        }
    }
    b.faces.insert("cap".into(), b.faces["faces"].clone());
    for (i, l) in loops.iter().enumerate() {
        b.loop_role(format!("loop_{i}"), l);
        for p in loop_pairs(l) {
            let e = source
                .edges
                .values()
                .find(|e| key(e.vertices) == key(p))
                .unwrap();
            b.attributes.insert(key(p), (true, e.crease));
        }
    }
    b.finish()
}
/// Refine selected boundary edges and their incident represented triangles.
pub fn resample_boundary(
    source: &PreciseMeshV1,
    edges: &[EdgeId],
    params: &ResampleParams,
) -> Result<PreciseOperationPlanV1, ModelError> {
    let mut b = Builder::new(source)?;
    let loops = selected_loops(source, edges, &params.anchors)?;
    b.scale = loop_feature(source, &loops)?;
    let count = params.count as usize;
    if !(3..=128).contains(&count)
        || loops
            .iter()
            .any(|l| !count.is_multiple_of(l.vertices.len()) || count / l.vertices.len() > 8)
    {
        return Err(unsupported(
            "precise resample count must be an integral 1..8 refinement of each 3..128-corner source loop",
        ));
    }
    let mut insertions = BTreeMap::<Pair, Vec<VertexId>>::new();
    let mut weights = BTreeMap::<VertexId, (VertexId, VertexId, f64)>::new();
    let mut refined = vec![];
    let mut originals = vec![];
    let mut added = vec![];
    let mut source_faces = vec![];
    for l in &loops {
        let mut row = vec![];
        let mut local = BTreeSet::new();
        let factor = count / l.vertices.len();
        for [a, c] in loop_pairs(l) {
            row.push(a);
            originals.push(a);
            let edge = source
                .edges
                .values()
                .find(|e| key(e.vertices) == key([a, c]))
                .unwrap();
            let mut chain = vec![a];
            let owner = boundary_owner(source, [a, c])?;
            local.insert(owner.0);
            for k in 1..factor {
                let t = k as f64 / factor as f64;
                let target = std::array::from_fn(|i| {
                    source.vertices[&a][i] + (source.vertices[&c][i] - source.vertices[&a][i]) * t
                });
                let v = VertexId(b.alloc()?);
                b.position(v, a, target);
                row.push(v);
                chain.push(v);
                added.push(v);
                weights.insert(v, (a, c, t));
            }
            chain.push(c);
            for w in chain.windows(2) {
                b.attributes
                    .insert(key([w[0], w[1]]), (edge.seam, edge.crease));
            }
            let mut middle = chain[1..chain.len() - 1].to_vec();
            if a > c {
                middle.reverse();
            }
            insertions.insert(key([a, c]), middle);
        }
        refined.push(Loop { vertices: row });
        source_faces.push(local);
    }
    let affected = source_faces
        .iter()
        .flatten()
        .copied()
        .collect::<BTreeSet<_>>();
    let mut children = BTreeMap::<FaceId, Vec<FaceId>>::new();
    for &parent in &affected {
        let f = &source.faces[&parent];
        let mut ts = face_indices(source, f)?
            .into_iter()
            .map(|t| t.map(|i| f.vertices[i]))
            .collect::<Vec<_>>();
        for (pair, inside) in &insertions {
            if inside.is_empty() {
                continue;
            }
            let mut next = vec![];
            for tri in ts {
                let hit = (0..3).find(|&k| key([tri[k], tri[(k + 1) % 3]]) == *pair);
                if let Some(k) = hit {
                    let a = tri[k];
                    let c = tri[(k + 1) % 3];
                    let third = tri[(k + 2) % 3];
                    let mut chain = inside.clone();
                    if a > c {
                        chain.reverse();
                    }
                    chain.insert(0, a);
                    chain.push(c);
                    for w in chain.windows(2) {
                        next.push([w[0], w[1], third]);
                    }
                } else {
                    next.push(tri);
                }
            }
            ts = next;
        }
        b.remove_face(parent);
        for tri in ts {
            let ws = tri
                .iter()
                .map(|v| {
                    if let Some(i) = f.vertices.iter().position(|q| q == v) {
                        vec![(i, 1.)]
                    } else {
                        let (a, c, t) = weights[v];
                        let i = f.vertices.iter().position(|q| *q == a).unwrap();
                        let j = f.vertices.iter().position(|q| *q == c).unwrap();
                        vec![(i, (1. - t) as f32), (j, t as f32)]
                    }
                })
                .collect::<Vec<_>>();
            let uv = ws
                .iter()
                .map(|w| attribute_transfer::weighted(&f.corner_uvs, w))
                .collect();
            let id = b.face(tri.to_vec(), uv, f.material, f.shading, Some(parent))?;
            if let Some(colors) = source.game_attributes.colors.get(&parent) {
                b.mesh.game_attributes.colors.insert(
                    id,
                    ws.iter()
                        .map(|w| attribute_transfer::weighted(colors, w))
                        .collect(),
                );
            }
            if let Some(uv1) = source.game_attributes.uv1.get(&parent) {
                b.mesh.game_attributes.uv1.insert(
                    id,
                    ws.iter()
                        .map(|w| attribute_transfer::weighted(uv1, w))
                        .collect(),
                );
            }
            children.entry(parent).or_default().push(id);
        }
        // The original represented diagonal remains an explicit internal edge.
        if f.vertices.len() == 4 {
            let diagonal = face_indices(source, f)?;
            let common = diagonal[0]
                .iter()
                .filter(|i| diagonal[1].contains(i))
                .map(|i| f.vertices[*i])
                .collect::<Vec<_>>();
            b.attributes
                .entry(key([common[0], common[1]]))
                .or_insert((false, 0.));
        }
    }
    for (i, l) in refined.iter().enumerate() {
        b.loop_role(format!("loop_{i}"), l);
        b.faces.insert(
            format!("loop_{i}"),
            source_faces[i]
                .iter()
                .flat_map(|f| children[f].iter().copied())
                .collect(),
        );
    }
    b.faces.insert("replaced".into(), b.faces["faces"].clone());
    b.vertices.insert("originals".into(), originals);
    b.vertices.insert("new".into(), added);
    b.finish()
}
fn matched(
    source: &PreciseMeshV1,
    first: &[EdgeId],
    second: &[EdgeId],
    a: &[[f64; 3]],
    c: &[[f64; 3]],
    offsets: &[u32],
) -> Result<(Vec<Loop>, Vec<Loop>), ModelError> {
    let first = selected_loops(source, first, a)?;
    let mut second = selected_loops(source, second, c)?;
    if first.len() != second.len() || (!offsets.is_empty() && offsets.len() != first.len()) {
        return Err(invalid(
            "precise connection requires paired loops and empty or paired seam offsets",
        ));
    }
    let all = first
        .iter()
        .chain(&second)
        .flat_map(|l| &l.vertices)
        .copied()
        .collect::<Vec<_>>();
    if all.iter().copied().collect::<BTreeSet<_>>().len() != all.len() {
        return Err(unsupported(
            "paired connection boundaries must have disjoint source vertices",
        ));
    }
    for (i, (a, c)) in first.iter().zip(&mut second).enumerate() {
        let n = a.vertices.len();
        let offset = offsets.get(i).copied().unwrap_or(0) as usize;
        if n != c.vertices.len() || offset >= n {
            return Err(unsupported(
                "precise connection requires matched loop counts and in-range explicit seam offsets",
            ));
        }
        let old = c.vertices.clone();
        c.vertices = (0..n).map(|k| old[(offset + n - k) % n]).collect();
    }
    Ok((first, second))
}
/// Bridge matched oriented free loops atomically, including paired hollow walls.
pub fn bridge_loops(
    source: &PreciseMeshV1,
    first: &[EdgeId],
    second: &[EdgeId],
    params: &BridgeParams,
) -> Result<PreciseOperationPlanV1, ModelError> {
    let mut b = Builder::new(source)?;
    let (a, c) = matched(
        source,
        first,
        second,
        &params.first_anchors,
        &params.second_anchors,
        &params.seam_offsets,
    )?;
    b.scale = loop_feature(source, &a)?.min(loop_feature(source, &c)?);
    for (k, (a, c)) in a.iter().zip(&c).enumerate() {
        for i in 0..a.vertices.len() {
            let j = (i + 1) % a.vertices.len();
            let vertices = [a.vertices[j], a.vertices[i], c.vertices[i], c.vertices[j]];
            let oa = boundary_owner(source, [a.vertices[i], a.vertices[j]])?;
            let oc = boundary_owner(source, [c.vertices[i], c.vertices[j]])?;
            if source.game_attributes.colors.contains_key(&oa.0)
                != source.game_attributes.colors.contains_key(&oc.0)
                || source.game_attributes.uv1.contains_key(&oa.0)
                    != source.game_attributes.uv1.contains_key(&oc.0)
            {
                return Err(unsupported(
                    "precise bridge requires matching endpoint corner attribute channels",
                ));
            }
            let id = b.face(
                vertices.to_vec(),
                vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
                params.material,
                params.shading,
                None,
            )?;
            b.faces.entry(format!("loop_{k}")).or_default().push(id);
            let owners = [oa, oa, oc, oc];
            if source.game_attributes.colors.contains_key(&oa.0) {
                b.mesh.game_attributes.colors.insert(
                    id,
                    vertices
                        .iter()
                        .zip(owners)
                        .map(|(v, o)| source.game_attributes.colors[&o.0][corner_at(source, o, *v)])
                        .collect(),
                );
            }
            if source.game_attributes.uv1.contains_key(&oa.0) {
                b.mesh.game_attributes.uv1.insert(
                    id,
                    vertices
                        .iter()
                        .zip(owners)
                        .map(|(v, o)| source.game_attributes.uv1[&o.0][corner_at(source, o, *v)])
                        .collect(),
                );
            }
            for e in [
                [vertices[0], vertices[1]],
                [vertices[1], vertices[2]],
                [vertices[2], vertices[3]],
                [vertices[3], vertices[0]],
            ] {
                let crease = source
                    .edges
                    .values()
                    .find(|x| key(x.vertices) == key(e))
                    .map_or(0., |e| e.crease);
                b.attributes.insert(key(e), (true, crease));
            }
        }
        b.loop_role(format!("loop_{k}.first"), a);
        b.loop_role(format!("loop_{k}.second"), c);
    }
    b.finish()
}
/// Explicit correspondence plus bounded declared placement, welded in one plan.
pub fn stitch_loops(
    source: &PreciseMeshV1,
    first: &[EdgeId],
    second: &[EdgeId],
    params: &StitchParams,
) -> Result<PreciseOperationPlanV1, ModelError> {
    let mut b = Builder::new(source)?;
    let (a, c) = matched(
        source,
        first,
        second,
        &params.first_anchors,
        &params.second_anchors,
        &params.seam_offsets,
    )?;
    if !params.max_displacement.is_finite()
        || params.max_displacement < 0.
        || params.max_displacement > 1e6
    {
        return Err(invalid(
            "precise stitch requires finite displacement bound in [0, 1e6]",
        ));
    }
    b.scale = loop_feature(source, &a)?.min(loop_feature(source, &c)?);
    let mut replacement = BTreeMap::new();
    let mut kept = vec![];
    let radius = spatial::dyadic64(params.max_displacement);
    let squared_radius = &radius * &radius;
    let mut motion = StitchMotionCheck {
        pairs: vec![],
        max_displacement: params.max_displacement,
    };
    for (k, (a, c)) in a.iter().zip(&c).enumerate() {
        for (&x, &y) in a.vertices.iter().zip(&c.vertices) {
            let p = source.vertices[&x];
            let q = source.vertices[&y];
            let target = match params.placement {
                StitchPlacement::Exact => {
                    if p != q {
                        return Err(unsupported(
                            "exact stitch requires already identical coordinates; source contact validation still applies",
                        ));
                    }
                    p
                }
                StitchPlacement::First => p,
                StitchPlacement::Second => q,
                StitchPlacement::Midpoint => std::array::from_fn(|i| p[i] + (q[i] - p[i]) * 0.5),
            };
            if !motion_within(target, p, &squared_radius)
                || !motion_within(target, q, &squared_radius)
            {
                return Err(unsupported(
                    "precise stitch declared placement exceeds original-vertex displacement bound",
                ));
            }
            replacement.insert(y, x);
            motion.pairs.push(StitchMotionPair {
                kept: x,
                removed: y,
                first: p,
                second: q,
            });
            kept.push(x);
            if target != p {
                b.position(x, x, target);
            }
        }
        for i in 0..a.vertices.len() {
            let j = (i + 1) % a.vertices.len();
            let ka = key([a.vertices[i], a.vertices[j]]);
            let kc = key([c.vertices[i], c.vertices[j]]);
            let ea = source
                .edges
                .values()
                .find(|e| key(e.vertices) == ka)
                .unwrap();
            let ec = source
                .edges
                .values()
                .find(|e| key(e.vertices) == kc)
                .unwrap();
            if ea.crease != ec.crease {
                return Err(unsupported(
                    "precise stitch rejects conflicting seam crease weights",
                ));
            }
            b.attributes.insert(ka, (true, ea.crease));
        }
        b.loop_role(format!("loop_{k}"), a);
    }
    let mut changed = BTreeSet::new();
    for (&id, f) in &mut b.mesh.faces {
        for v in &mut f.vertices {
            if let Some(x) = replacement.get(v) {
                *v = *x;
                changed.insert(id);
            } else if kept.contains(v) && b.positions.iter().any(|r| r.vertex == *v) {
                changed.insert(id);
            }
        }
    }
    for &v in replacement.keys() {
        b.mesh.vertices.remove(&v);
    }
    for e in source.edges.values() {
        let p = e
            .vertices
            .map(|v| replacement.get(&v).copied().unwrap_or(v));
        if p[0] == p[1] {
            return Err(unsupported("precise stitch collapses a source edge"));
        }
        let entry = b.attributes.entry(key(p)).or_insert((e.seam, e.crease));
        if entry.1 != e.crease {
            return Err(unsupported(
                "precise stitch merges conflicting crease weights",
            ));
        }
        entry.0 |= e.seam;
    }
    b.faces
        .insert("faces".into(), changed.into_iter().collect());
    b.vertices.insert("kept".into(), kept);
    b.checks
        .push(PreciseGeometryCheckV1::StitchMotion { check: motion });
    b.finish()
}

#[cfg(test)]
mod tests {
    use super::super::constructors::{SweepParams, profile_sweep};
    use super::*;
    fn profile(hole: bool) -> profile_solid::ProfileSource {
        profile_solid::ProfileSource {
            outer: vec![[-2., -2.], [2., -2.], [2., 2.], [-2., 2.]],
            holes: if hole {
                vec![profile_solid::ProfileHole {
                    name: "bore".into(),
                    points: vec![[-1., -1.], [-1., 1.], [1., 1.], [1., -1.]],
                }]
            } else {
                vec![]
            },
            detail_roles: false,
            material: 7,
            shading: FaceShading::Smooth,
            colors: Some(
                (0..if hole { 8 } else { 4 })
                    .map(|i| [i as f32 / 8., 0.5, 0.25, 1.])
                    .collect(),
            ),
            uv1: true,
        }
    }
    fn tube(source: &PreciseMeshV1, z: f64, h: f64, hole: bool) -> PreciseOperationPlanV1 {
        profile_sweep(
            source,
            &profile(hole),
            &SweepParams {
                path: vec![[0., 0., z], [0., 0., z + h]],
                up: [0., 1., 0.],
                cap_ends: true,
            },
        )
        .unwrap()
    }
    fn volume(m: &PreciseMeshV1) -> f64 {
        let o = *m.vertices.values().next().unwrap();
        triangles(m)
            .unwrap()
            .iter()
            .map(|(_, _, p)| dot(sub(p[0], o), cross(sub(p[1], o), sub(p[2], o))) / 6.)
            .sum()
    }
    fn closed(m: &PreciseMeshV1) {
        assert!(
            incidence(m)
                .unwrap()
                .values()
                .all(|owners| owners.len() == 2)
        );
    }
    fn edges_at(plan: &PreciseOperationPlanV1, anchors: &[[f64; 3]]) -> Vec<EdgeId> {
        anchors
            .iter()
            .flat_map(|p| {
                let name = plan
                    .vertex_roles
                    .iter()
                    .find(|(n, vs)| {
                        !n.contains('.')
                            && n.starts_with("boundary_")
                            && vs.iter().any(|v| plan.topology.vertices[v] == *p)
                    })
                    .unwrap()
                    .0;
                plan.edge_roles[name].clone()
            })
            .collect()
    }
    #[test]
    fn annular_cap_open_and_fill_preserve_vertices_attributes_and_volume() {
        let original = tube(&PreciseMeshV1::default(), 0., 2., true);
        let m = execute_reference(&original).unwrap();
        let opened =
            open_boundary(&m, &original.output_roles["start_cap"], &OpenParams {}).unwrap();
        assert_eq!(opened.edge_roles["boundary"].len(), 8);
        let s = execute_reference(&opened).unwrap();
        let anchors = vec![[-2., -2., 0.], [-1., -1., 0.]];
        let cap = cap_boundary(
            &s,
            &opened.edge_roles["boundary"],
            &CapParams {
                anchors,
                material: 7,
                shading: FaceShading::Smooth,
            },
        )
        .unwrap();
        let result = execute_reference(&cap).unwrap();
        closed(&result);
        assert!((volume(&result) - 24.).abs() < 1e-10);
        for (id, p) in &m.vertices {
            assert_eq!(result.vertices[id].map(f64::to_bits), p.map(f64::to_bits));
        }
        for (&id, f) in &s.faces {
            assert_eq!(&result.faces[&id], f);
            assert_eq!(
                result.game_attributes.colors[&id],
                s.game_attributes.colors[&id]
            );
            assert_eq!(result.game_attributes.uv1[&id], s.game_attributes.uv1[&id]);
        }
        assert_eq!(cap.output_roles["cap"].len(), 8);
    }
    fn warped() -> PreciseMeshV1 {
        let mut m = PreciseMeshV1 {
            vertices: BTreeMap::from([
                (VertexId(1), [0., 0., 0.]),
                (VertexId(2), [2., 0., 0.]),
                (VertexId(3), [2., 2., 1.]),
                (VertexId(4), [0., 2., 0.]),
            ]),
            ..Default::default()
        };
        m.faces.insert(
            FaceId(5),
            PolyFace {
                vertices: vec![VertexId(1), VertexId(2), VertexId(3), VertexId(4)],
                corner_uvs: vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
                material: 9,
                shading: FaceShading::Smooth,
                hole_starts: vec![],
                hole_names: vec![],
                quad_diagonal: Some(QuadDiagonal::ZeroTwo),
            },
        );
        m.game_attributes.colors.insert(
            FaceId(5),
            vec![
                [0., 0., 0.25, 1.],
                [1., 0., 0.25, 1.],
                [1., 1., 0.25, 1.],
                [0., 1., 0.25, 1.],
            ],
        );
        m.game_attributes
            .uv1
            .insert(FaceId(5), m.faces[&FaceId(5)].corner_uvs.clone());
        m.next_id = 6;
        super::super::subdivision::rebuild_edges(&mut m, &BTreeMap::new()).unwrap();
        for e in m.edges.values_mut() {
            e.seam = true;
            e.crease = 0.375;
        }
        validate(&m).unwrap();
        m
    }
    #[test]
    fn warped_boundary_refinement_retains_physical_diagonal_surface_area_and_fields() {
        let source = warped();
        let edges = source.edges.keys().copied().collect::<Vec<_>>();
        for count in [8, 12] {
            let p = resample_boundary(
                &source,
                &edges,
                &ResampleParams {
                    anchors: vec![[0., 0., 0.]],
                    count,
                },
            )
            .unwrap();
            let m = execute_reference(&p).unwrap();
            assert_eq!(p.vertex_roles["loop_0"].len(), count as usize);
            for (v, q) in &source.vertices {
                assert_eq!(m.vertices[v].map(f64::to_bits), q.map(f64::to_bits));
            }
            let diagonal = m
                .edges
                .values()
                .find(|e| key(e.vertices) == [VertexId(1), VertexId(3)])
                .unwrap();
            assert!(!diagonal.seam);
            assert_eq!(diagonal.crease, 0.);
            let ts = triangles(&m).unwrap();
            let area = ts
                .iter()
                .map(|(_, _, q)| norm(cross(sub(q[1], q[0]), sub(q[2], q[0]))) / 2.)
                .sum::<f64>();
            assert!((area - 2. * 5f64.sqrt()).abs() < 1e-11);
            for q in m.vertices.values() {
                assert!((q[2] - 0.5 * q[0].min(q[1])).abs() < 1e-12);
            }
            for (&id, f) in &m.faces {
                assert_eq!(f.material, 9);
                assert_eq!(f.shading, FaceShading::Smooth);
                for (i, v) in f.vertices.iter().enumerate() {
                    let q = m.vertices[v];
                    let expected = [(q[0] / 2.) as f32, (q[1] / 2.) as f32];
                    for (k, expected) in expected.iter().enumerate() {
                        assert!((f.corner_uvs[i][k] - expected).abs() < 1e-6);
                        assert!((m.game_attributes.uv1[&id][i][k] - expected).abs() < 1e-6);
                        assert!((m.game_attributes.colors[&id][i][k] - expected).abs() < 1e-6);
                    }
                }
            }
            for id in &p.edge_roles["loop_0"] {
                assert!(m.edges[id].seam);
                assert_eq!(m.edges[id].crease, 0.375);
            }
        }
    }
    fn opened_pair(hole: bool) -> (PreciseOperationPlanV1, Vec<[f64; 3]>, Vec<[f64; 3]>) {
        let first = tube(&PreciseMeshV1::default(), 0., 2., hole);
        let m = execute_reference(&first).unwrap();
        let second = tube(&m, 2.125, 2., hole);
        let m = execute_reference(&second).unwrap();
        let caps = first.output_roles["end_cap"]
            .iter()
            .chain(&second.output_roles["start_cap"])
            .copied()
            .collect::<Vec<_>>();
        let opened = open_boundary(&m, &caps, &OpenParams {}).unwrap();
        let a = if hole {
            vec![[-2., -2., 2.], [-1., -1., 2.]]
        } else {
            vec![[-2., -2., 2.]]
        };
        let b = if hole {
            vec![[-2., -2., 2.125], [-1., -1., 2.125]]
        } else {
            vec![[-2., -2., 2.125]]
        };
        (opened, a, b)
    }
    #[test]
    fn paired_hollow_resample_and_bridge_restore_one_closed_duct() {
        let (opened, a, c) = opened_pair(true);
        let source = execute_reference(&opened).unwrap();
        let all = a.iter().chain(&c).copied().collect::<Vec<_>>();
        let edges = edges_at(&opened, &all);
        for count in [8, 12] {
            let p = resample_boundary(
                &source,
                &edges,
                &ResampleParams {
                    anchors: all.clone(),
                    count,
                },
            )
            .unwrap();
            let m = execute_reference(&p).unwrap();
            let first = p.edge_roles["loop_0"]
                .iter()
                .chain(&p.edge_roles["loop_1"])
                .copied()
                .collect::<Vec<_>>();
            let second = p.edge_roles["loop_2"]
                .iter()
                .chain(&p.edge_roles["loop_3"])
                .copied()
                .collect::<Vec<_>>();
            let b = bridge_loops(
                &m,
                &first,
                &second,
                &BridgeParams {
                    first_anchors: a.clone(),
                    second_anchors: c.clone(),
                    seam_offsets: vec![],
                    material: 7,
                    shading: FaceShading::Smooth,
                },
            )
            .unwrap();
            let joined = execute_reference(&b).unwrap();
            closed(&joined);
            assert!((volume(&joined) - 49.5).abs() < 1e-9);
            assert_eq!(b.output_roles["faces"].len(), 2 * count as usize);
            for (v, q) in &source.vertices {
                assert_eq!(joined.vertices[v].map(f64::to_bits), q.map(f64::to_bits));
            }
            assert_eq!(
                joined.vertices.len() as i64 - joined.edges.len() as i64
                    + joined.faces.len() as i64,
                0
            );
        }
    }
    #[test]
    fn explicit_stitch_placement_is_atomic_audited_and_attribute_preserving() {
        let (opened, a, c) = opened_pair(false);
        let source = execute_reference(&opened).unwrap();
        let first = edges_at(&opened, &a);
        let second = edges_at(&opened, &c);
        for placement in [
            StitchPlacement::First,
            StitchPlacement::Second,
            StitchPlacement::Midpoint,
        ] {
            let p = stitch_loops(
                &source,
                &first,
                &second,
                &StitchParams {
                    first_anchors: a.clone(),
                    second_anchors: c.clone(),
                    seam_offsets: vec![],
                    placement,
                    max_displacement: 0.125,
                },
            )
            .unwrap();
            let m = execute_reference(&p).unwrap();
            closed(&m);
            assert_eq!(m.vertices.len(), 12);
            assert!((volume(&m) - 66.).abs() < 1e-10);
            if placement == StitchPlacement::Midpoint {
                assert_eq!(p.positions.len(), 4);
                assert!(
                    p.vertex_roles["kept"]
                        .iter()
                        .all(|v| m.vertices[v][2] == 2.0625)
                );
            }
            for (id, colors) in &source.game_attributes.colors {
                assert_eq!(&m.game_attributes.colors[id], colors);
            }
            for (id, uv) in &source.game_attributes.uv1 {
                assert_eq!(&m.game_attributes.uv1[id], uv);
            }
        }
        let error = stitch_loops(
            &source,
            &first,
            &second,
            &StitchParams {
                first_anchors: a.clone(),
                second_anchors: c.clone(),
                seam_offsets: vec![],
                placement: StitchPlacement::First,
                max_displacement: 0.01,
            },
        );
        assert!(error.is_err());
        let error = stitch_loops(
            &source,
            &first,
            &second,
            &StitchParams {
                first_anchors: a,
                second_anchors: c,
                seam_offsets: vec![],
                placement: StitchPlacement::Exact,
                max_displacement: 0.125,
            },
        );
        assert!(error.is_err());
    }
    #[test]
    fn invalid_partial_targets_counts_anchors_caps_and_crease_conflicts_reject() {
        let source = warped();
        let edges = source.edges.keys().copied().collect::<Vec<_>>();
        let before = source.clone();
        assert!(
            resample_boundary(
                &source,
                &edges[..3],
                &ResampleParams {
                    anchors: vec![[0., 0., 0.]],
                    count: 8
                }
            )
            .is_err()
        );
        assert!(
            resample_boundary(
                &source,
                &edges,
                &ResampleParams {
                    anchors: vec![[0., 0., 0.]],
                    count: 10
                }
            )
            .is_err()
        );
        assert!(
            resample_boundary(
                &source,
                &edges,
                &ResampleParams {
                    anchors: vec![[0., 0., 1e-16]],
                    count: 8
                }
            )
            .is_err()
        );
        assert!(
            cap_boundary(
                &source,
                &edges,
                &CapParams {
                    anchors: vec![[0., 0., 0.]],
                    material: 0,
                    shading: FaceShading::Flat
                }
            )
            .is_err()
        );
        assert_eq!(source, before);
        let (opened, a, c) = opened_pair(false);
        let mut m = execute_reference(&opened).unwrap();
        let first = edges_at(&opened, &a);
        let second = edges_at(&opened, &c);
        m.edges.get_mut(&second[0]).unwrap().crease = 0.5;
        assert!(
            stitch_loops(
                &m,
                &first,
                &second,
                &StitchParams {
                    first_anchors: a,
                    second_anchors: c,
                    seam_offsets: vec![],
                    placement: StitchPlacement::First,
                    max_displacement: 0.125
                }
            )
            .is_err()
        );
    }

    #[test]
    fn cap_rejects_ambiguous_colors_but_preserves_existing_uv_seams() {
        let original = tube(&PreciseMeshV1::default(), 0., 2., true);
        let m = execute_reference(&original).unwrap();
        let opened =
            open_boundary(&m, &original.output_roles["start_cap"], &OpenParams {}).unwrap();
        let mut source = execute_reference(&opened).unwrap();
        let edges = &opened.edge_roles["boundary"];
        let loops = selected_loops(&source, edges, &[[-2., -2., 0.], [-1., -1., 0.]]).unwrap();
        let pair = loop_pairs(&loops[0]).next().unwrap();
        let owner = boundary_owner(&source, pair).unwrap();
        let corner = corner_at(&source, owner, pair[0]);
        source.faces.get_mut(&owner.0).unwrap().corner_uvs[corner] = [17., 23.];
        source.game_attributes.uv1.get_mut(&owner.0).unwrap()[corner] = [31., 37.];
        let params = CapParams {
            anchors: vec![[-2., -2., 0.], [-1., -1., 0.]],
            material: 7,
            shading: FaceShading::Smooth,
        };
        let plan = cap_boundary(&source, edges, &params).unwrap();
        let result = execute_reference(&plan).unwrap();
        for (&id, f) in &source.faces {
            assert_eq!(&result.faces[&id], f);
            assert_eq!(
                result.game_attributes.uv1[&id],
                source.game_attributes.uv1[&id]
            );
        }
        for id in &plan.output_roles["cap"] {
            let face = &result.faces[id];
            assert_eq!(face.corner_uvs, vec![[0., 0.], [1., 0.], [0., 1.]]);
            assert_eq!(result.game_attributes.uv1[id], face.corner_uvs);
            for (a, b) in face.boundary_corner_pairs().unwrap() {
                let pair = key([face.vertices[a], face.vertices[b]]);
                assert!(
                    result
                        .edges
                        .values()
                        .find(|e| key(e.vertices) == pair)
                        .unwrap()
                        .seam
                );
            }
        }
        source.game_attributes.colors.get_mut(&owner.0).unwrap()[corner] = [0.9, 0.8, 0.7, 1.];
        let before = source.clone();
        let error = cap_boundary(&source, edges, &params).unwrap_err();
        assert!(
            error.to_string().contains("ambiguous incoming/outgoing"),
            "{error}"
        );
        assert_eq!(source, before);
    }

    #[test]
    fn opening_a_cap_retains_newly_isolated_interior_vertices_exactly() {
        let original = tube(&PreciseMeshV1::default(), 0., 2., false);
        let mut source = execute_reference(&original).unwrap();
        let ring = &original.vertex_roles["row_0"];
        for id in &original.output_roles["start_cap"] {
            source.faces.remove(id);
            source.game_attributes.colors.remove(id);
            source.game_attributes.uv1.remove(id);
        }
        let center = VertexId(source.next_id);
        source.next_id += 1;
        let center_position = [0., 0., 0.];
        source.vertices.insert(center, center_position);
        let mut caps = vec![];
        for i in 0..ring.len() {
            let id = FaceId(source.next_id);
            source.next_id += 1;
            source.faces.insert(
                id,
                PolyFace {
                    vertices: vec![ring[(i + 1) % ring.len()], ring[i], center],
                    corner_uvs: vec![[0., 0.], [1., 0.], [0., 1.]],
                    material: 7,
                    shading: FaceShading::Smooth,
                    hole_starts: vec![],
                    hole_names: vec![],
                    quad_diagonal: None,
                },
            );
            caps.push(id);
        }
        super::super::subdivision::rebuild_edges(&mut source, &BTreeMap::new()).unwrap();
        validate(&source).unwrap();
        closed(&source);
        let plan = open_boundary(&source, &caps, &OpenParams {}).unwrap();
        let result = execute_reference(&plan).unwrap();
        assert_eq!(
            result.vertices[&center].map(f64::to_bits),
            center_position.map(f64::to_bits)
        );
        assert!(!result.faces.values().any(|f| f.vertices.contains(&center)));
        assert!(!result.edges.values().any(|e| e.vertices.contains(&center)));
        assert!(!plan.vertex_roles["boundary"].contains(&center));
        assert_eq!(result.vertices.len(), source.vertices.len());
        for (id, p) in &source.vertices {
            assert_eq!(result.vertices[id].map(f64::to_bits), p.map(f64::to_bits));
        }
    }

    #[test]
    fn decoded_stitch_motion_rejects_in_bound_recipe_error_against_both_original_ends() {
        let (opened, a, c) = opened_pair(false);
        let source = execute_reference(&opened).unwrap();
        let plan = stitch_loops(
            &source,
            &edges_at(&opened, &a),
            &edges_at(&opened, &c),
            &StitchParams {
                first_anchors: a,
                second_anchors: c,
                seam_offsets: vec![],
                placement: StitchPlacement::Midpoint,
                max_displacement: 0.0625,
            },
        )
        .unwrap();
        validate_plan(&plan).unwrap();
        let baseline = plan
            .positions
            .iter()
            .map(evaluate_residual_pair)
            .collect::<Vec<_>>();
        publish(&plan, &baseline).unwrap();
        for perturbation in [-1e-14f32, 1e-14f32] {
            let mut output = baseline.clone();
            output[0][1][2] += perturbation;
            let recipe = &plan.positions[0];
            let decoded = decode_residual_pair(recipe.anchor, output[0]);
            assert!((decoded[2] - recipe.target[2]).abs() <= recipe.max_error);
            let error = publish(&plan, &output).unwrap_err();
            assert!(
                error
                    .to_string()
                    .contains("decoded placement exceeds exact original-endpoint"),
                "{error}"
            );
        }
    }
    #[test]
    fn stitch_motion_endpoints_are_bound_to_immutable_source_and_unique_topology() {
        let (opened, a, c) = opened_pair(false);
        let source = execute_reference(&opened).unwrap();
        let plan = stitch_loops(
            &source,
            &edges_at(&opened, &a),
            &edges_at(&opened, &c),
            &StitchParams {
                first_anchors: a,
                second_anchors: c,
                seam_offsets: vec![],
                placement: StitchPlacement::Midpoint,
                max_displacement: 0.0625,
            },
        )
        .unwrap();
        let check_index = plan
            .geometry_checks
            .iter()
            .position(|c| matches!(c, PreciseGeometryCheckV1::StitchMotion { .. }))
            .unwrap();
        for first in [false, true] {
            let mut forged = plan.clone();
            let PreciseGeometryCheckV1::StitchMotion { check } =
                &mut forged.geometry_checks[check_index]
            else {
                unreachable!()
            };
            let endpoint = if first {
                &mut check.pairs[0].first
            } else {
                &mut check.pairs[0].second
            };
            endpoint[2] = f64::from_bits(endpoint[2].to_bits() - 1);
            let error = validate_plan(&forged).unwrap_err();
            assert!(
                error.to_string().contains("immutable plan source"),
                "{error}"
            );
        }
        let mut forged = plan.clone();
        let PreciseGeometryCheckV1::StitchMotion { check } =
            &mut forged.geometry_checks[check_index]
        else {
            unreachable!()
        };
        let kept = check.pairs[0].kept;
        forged.source.vertices.get_mut(&kept).unwrap()[2] = f64::from_bits(2f64.to_bits() - 1);
        let error = validate_plan(&forged).unwrap_err();
        assert!(
            error.to_string().contains("immutable plan source"),
            "{error}"
        );
        let mut forged = plan;
        let PreciseGeometryCheckV1::StitchMotion { check } =
            &mut forged.geometry_checks[check_index]
        else {
            unreachable!()
        };
        check.pairs.push(check.pairs[0].clone());
        let error = validate_plan(&forged).unwrap_err();
        assert!(error.to_string().contains("bounded, unique"), "{error}");
    }
    #[test]
    fn stitch_motion_squared_metric_rejects_distance_hidden_by_rounded_sqrt() {
        let target = [1., 1e-8, 0.];
        assert_eq!(norm(target), 1.);
        let radius = spatial::dyadic64(1.);
        assert!(!motion_within(target, [0.; 3], &(&radius * &radius)));
        assert!(motion_within([1., 0., 0.], [0.; 3], &(&radius * &radius)));
    }

    #[test]
    fn trig_octagon_third_refinement_caps_without_collapsed_last_ear() {
        let mut authored = profile(true);
        authored.outer = (0..8)
            .map(|i| {
                let a = std::f64::consts::TAU * i as f64 / 8.;
                [2. * a.cos(), 2. * a.sin()]
            })
            .collect();
        authored.holes[0].points = (0..8)
            .map(|i| {
                let a = -std::f64::consts::TAU * i as f64 / 8.;
                [a.cos(), a.sin()]
            })
            .collect();
        authored.colors = Some(vec![[0.2, 0.4, 0.8, 1.]; 16]);
        let original = profile_sweep(
            &PreciseMeshV1::default(),
            &authored,
            &SweepParams {
                path: vec![[0., 0., 0.], [0., 0., 2.]],
                up: [0., 1., 0.],
                cap_ends: true,
            },
        )
        .unwrap();
        let initial = execute_reference(&original).unwrap();
        let open =
            open_boundary(&initial, &original.output_roles["end_cap"], &OpenParams {}).unwrap();
        let source = execute_reference(&open).unwrap();
        let anchors = vec![[2., 0., 2.], [1., 0., 2.]];
        for count in [16, 24] {
            let refined = resample_boundary(
                &source,
                &original.edge_roles["end"],
                &ResampleParams {
                    anchors: anchors.clone(),
                    count,
                },
            )
            .unwrap_or_else(|e| panic!("refine count{count}: {e}"));
            let refined_mesh = execute_reference(&refined).unwrap();
            let edges = refined.edge_roles["loop_0"]
                .iter()
                .chain(&refined.edge_roles["loop_1"])
                .copied()
                .collect::<Vec<_>>();
            let cap = cap_boundary(
                &refined_mesh,
                &edges,
                &CapParams {
                    anchors: anchors.clone(),
                    material: 7,
                    shading: FaceShading::Smooth,
                },
            )
            .unwrap_or_else(|e| panic!("cap count{count}: {e}"));
            let result = execute_reference(&cap).unwrap();
            closed(&result);
            assert!((volume(&result) - 12. * 2f64.sqrt()).abs() < 1e-10);
            for (id, p) in &initial.vertices {
                assert_eq!(result.vertices[id].map(f64::to_bits), p.map(f64::to_bits));
            }
        }
    }
}
