//! Bounded directional paths on single-valued disk patches. All clipping is
//! performed in a perpendicular plane; this is not a geodesic curve tool.
use super::*;
type P2 = [f64; 2];
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct TracePiece {
    pub segment: usize,
    pub face: FaceId,
    pub triangle: usize,
    pub start_t: f64,
    pub end_t: f64,
    pub start: [f64; 3],
    pub end: [f64; 3],
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct PathReport {
    pub closed: bool,
    pub pieces: Vec<TracePiece>,
}
#[derive(Clone, Debug)]
pub struct CutOutput {
    pub mesh: PolyMesh,
    pub inside: Vec<FaceId>,
    pub outside: Vec<FaceId>,
    pub boundary: Vec<EdgeId>,
    pub provenance: BTreeMap<FaceId, Vec<FaceId>>,
}
#[derive(Clone)]
struct Triangle {
    face: FaceId,
    index: usize,
    corners: [usize; 3],
    ids: [VertexId; 3],
    xyz: [[f64; 3]; 3],
    xy: [P2; 3],
}
struct Patch {
    triangles: Vec<Triangle>,
    u: [f64; 3],
    v: [f64; 3],
    direction: [f64; 3],
    scale: f64,
}
fn dsub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|k| a[k] - b[k])
}
fn side(a: P2, b: P2, p: P2) -> f64 {
    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
}
fn area(p: &[P2]) -> f64 {
    if p.len() < 3 {
        return 0.;
    }
    (1..p.len() - 1)
        .map(|i| side(p[0], p[i], p[i + 1]))
        .sum::<f64>()
        * 0.5
}
fn clip(poly: &[P2], a: P2, b: P2, inside: bool) -> Vec<P2> {
    let mut out = vec![];
    if poly.is_empty() {
        return out;
    }
    for i in 0..poly.len() {
        let p = poly[i];
        let q = poly[(i + 1) % poly.len()];
        let x = side(a, b, p) * if inside { 1. } else { -1. };
        let y = side(a, b, q) * if inside { 1. } else { -1. };
        if x >= 0. {
            out.push(p);
        }
        if (x > 0. && y < 0.) || (x < 0. && y > 0.) {
            let t = x / (x - y);
            out.push(std::array::from_fn(|k| p[k] + (q[k] - p[k]) * t));
        }
    }
    out.dedup_by(|a, b| *a == *b);
    if out.len() > 1 && out[0] == out[out.len() - 1] {
        out.pop();
    }
    out
}
impl Patch {
    fn xy(&self, p: [f64; 3]) -> P2 {
        [dot(p, self.u), dot(p, self.v)]
    }
    fn new(m: &PolyMesh, faces: &[FaceId], direction: [f32; 3]) -> Result<Self, ModelError> {
        validate(m)?;
        let selected = faces.iter().copied().collect::<BTreeSet<_>>();
        if selected.is_empty()
            || selected.len() != faces.len()
            || selected.len() > 128
            || m.faces.len() > 2048
            || selected.iter().any(|id| !m.faces.contains_key(id))
        {
            return Err(unsupported(
                "surface path requires1..128 unique live faces and source<=2048 faces",
            ));
        }
        let d = direction.map(f64::from);
        let l = dot(d, d).sqrt();
        if !l.is_finite() || l <= 0. {
            return Err(invalid("surface path requires finite nonzero direction"));
        }
        let d = d.map(|x| x / l);
        let k = (0..3)
            .min_by(|a, b| d[*a].abs().total_cmp(&d[*b].abs()))
            .unwrap();
        let mut axis = [0.; 3];
        axis[k] = 1.;
        let u = cross(d, axis);
        let length = dot(u, u).sqrt();
        let u = u.map(|x| x / length);
        let v = cross(d, u);
        let mut patch = Self {
            triangles: vec![],
            u,
            v,
            direction: d,
            scale: 0.,
        };
        let mut incidence = BTreeMap::<[VertexId; 2], Vec<usize>>::new();
        let mut vertices = BTreeSet::new();
        let mut all_index = 0;
        for (&id, f) in &m.faces {
            for corners in face_triangles(m, f)? {
                if selected.contains(&id) {
                    let ids = corners.map(|k| f.vertices[k]);
                    let xyz = ids.map(|v| m.vertices[&v].map(f64::from));
                    let xy = xyz.map(|p| patch.xy(p));
                    for k in 0..3 {
                        vertices.insert(ids[k]);
                        incidence
                            .entry(key([ids[k], ids[(k + 1) % 3]]))
                            .or_default()
                            .push(patch.triangles.len());
                    }
                    patch.triangles.push(Triangle {
                        face: id,
                        index: all_index,
                        corners,
                        ids,
                        xyz,
                        xy,
                    });
                }
                all_index += 1;
            }
        }
        if patch.triangles.is_empty() || patch.triangles.len() > 128 || all_index > 4096 {
            return Err(unsupported(
                "surface path patch<=128 and source<=4096 derived triangles",
            ));
        }
        patch.scale = patch
            .triangles
            .iter()
            .flat_map(|t| {
                (0..3).map(move |k| {
                    let a = t.xy[k];
                    let b = t.xy[(k + 1) % 3];
                    (a[0] - b[0]).hypot(a[1] - b[1])
                })
            })
            .fold(0., f64::max);
        let min_area = patch.scale * patch.scale * 1e-10;
        if !patch.scale.is_finite()
            || patch.scale <= 0.
            || patch
                .triangles
                .iter()
                .any(|t| area(&t.xy).abs() <= min_area)
        {
            return Err(unsupported(
                "surface path grazing/degenerate projected triangle (relative area<=1e-10)",
            ));
        }
        let sign = area(&patch.triangles[0].xy).signum();
        if patch.triangles.iter().any(|t| area(&t.xy).signum() != sign) {
            return Err(unsupported("surface path patch folds in projection"));
        }
        for i in 0..patch.triangles.len() {
            for j in 0..i {
                let a = &patch.triangles[i];
                let b = &patch.triangles[j];
                let mut p = a.xy.to_vec();
                for k in 0..3 {
                    let (x, y) = if sign > 0. {
                        (b.xy[k], b.xy[(k + 1) % 3])
                    } else {
                        (b.xy[(k + 1) % 3], b.xy[k])
                    };
                    p = clip(&p, x, y, true);
                }
                if area(&p).abs() > min_area {
                    return Err(unsupported(
                        "surface path multi-layer/overlapping projection",
                    ));
                }
            }
        }
        let mut boundary = BTreeMap::<VertexId, Vec<VertexId>>::new();
        let mut links = vec![vec![]; patch.triangles.len()];
        for (e, fs) in &incidence {
            match fs.as_slice() {
                [a, b] => {
                    links[*a].push(*b);
                    links[*b].push(*a);
                }
                [_] => {
                    boundary.entry(e[0]).or_default().push(e[1]);
                    boundary.entry(e[1]).or_default().push(e[0]);
                }
                _ => return Err(unsupported("surface path nonmanifold patch")),
            }
        }
        let mut reached = BTreeSet::new();
        let mut pending = vec![0];
        while let Some(i) = pending.pop() {
            if reached.insert(i) {
                pending.extend(&links[i]);
            }
        }
        if reached.len() != patch.triangles.len()
            || vertices.len() + patch.triangles.len() != incidence.len() + 1
            || boundary.is_empty()
            || boundary.values().any(|v| v.len() != 2)
        {
            return Err(unsupported("surface path requires connected disk patch"));
        }
        Ok(patch)
    }
    fn weights(&self, t: &Triangle, p: P2) -> [f64; 3] {
        let det = side(t.xy[0], t.xy[1], t.xy[2]);
        let b = side(t.xy[0], p, t.xy[2]) / det;
        let c = side(t.xy[0], t.xy[1], p) / det;
        [1. - b - c, b, c]
    }
    fn world(&self, t: &Triangle, p: P2) -> [f64; 3] {
        let w = self.weights(t, p);
        std::array::from_fn(|k| (0..3).map(|j| t.xyz[j][k] * w[j]).sum())
    }
    fn path(
        &self,
        path: &[[f32; 3]],
        closed: bool,
        max_distance: f32,
    ) -> Result<Vec<P2>, ModelError> {
        if path.len() < if closed { 3 } else { 2 }
            || path.len() > 64
            || path.iter().flatten().any(|x| !x.is_finite())
            || !max_distance.is_finite()
            || max_distance <= 0.
            || max_distance > 1e6
        {
            return Err(invalid(
                "surface path requires2..64 open or3..64 closed finite points and distance in(0,1e6]",
            ));
        }
        let h = dot(path[0].map(f64::from), self.direction);
        if path
            .iter()
            .any(|p| (dot(p.map(f64::from), self.direction) - h).abs() > self.scale * 1e-6)
        {
            return Err(unsupported(
                "surface path points must lie on plane perpendicular to direction (relative tolerance1e-6)",
            ));
        }
        let xy = path
            .iter()
            .map(|p| self.xy(p.map(f64::from)))
            .collect::<Vec<_>>();
        if (0..if closed { xy.len() } else { xy.len() - 1 }).any(|i| {
            let j = (i + 1) % xy.len();
            (xy[i][0] - xy[j][0]).hypot(xy[i][1] - xy[j][1]) <= self.scale * 1e-7
        }) {
            return Err(unsupported("surface path repeated/tiny segment"));
        }
        Ok(xy)
    }
}
/// Trace actual per-triangle pieces of an open or closed planar polyline.
/// All segments must be covered exactly once by the projected disk; no missing
/// intervals, layered hits, grazing triangles or backward/out-of-range rays.
pub fn project_path(
    source: &PolyMesh,
    faces: &[FaceId],
    path: &[[f32; 3]],
    closed: bool,
    direction: [f32; 3],
    max_distance: f32,
) -> Result<PathReport, ModelError> {
    let patch = Patch::new(source, faces, direction)?;
    let xy = patch.path(path, closed, max_distance)?;
    trace(&patch, path, &xy, closed, max_distance)
}
fn trace(
    patch: &Patch,
    path: &[[f32; 3]],
    xy: &[P2],
    closed: bool,
    max_distance: f32,
) -> Result<PathReport, ModelError> {
    let mut pieces = vec![];
    for segment in 0..if closed { xy.len() } else { xy.len() - 1 } {
        let next = (segment + 1) % xy.len();
        let a = xy[segment];
        let b = xy[next];
        let mut found = vec![];
        for t in &patch.triangles {
            // Independent edge functions preserve exact shared-edge zeros.
            // Computing w0 as 1-w1-w2 introduces cancellation: a zero at
            // one endpoint and -epsilon at the other clips an entire edge.
            let edge_weights = |p| {
                let det = side(t.xy[0], t.xy[1], t.xy[2]);
                [
                    side(t.xy[1], t.xy[2], p) / det,
                    side(t.xy[2], t.xy[0], p) / det,
                    side(t.xy[0], t.xy[1], p) / det,
                ]
            };
            let wa = edge_weights(a);
            let wb = edge_weights(b);
            let mut lo: f64 = 0.;
            let mut hi: f64 = 1.;
            for k in 0..3 {
                let delta = wb[k] - wa[k];
                if delta > 0. {
                    lo = lo.max(-wa[k] / delta);
                } else if delta < 0. {
                    hi = hi.min(-wa[k] / delta);
                } else if wa[k] < -1e-12 {
                    hi = -1.;
                }
            }
            if hi - lo <= 1e-10 {
                continue;
            }
            let start = patch.world(t, std::array::from_fn(|k| a[k] + (b[k] - a[k]) * lo));
            let end = patch.world(t, std::array::from_fn(|k| a[k] + (b[k] - a[k]) * hi));
            for (time, point) in [(lo, start), (hi, end)] {
                let origin = std::array::from_fn(|k| {
                    f64::from(path[segment][k])
                        + (f64::from(path[next][k]) - f64::from(path[segment][k])) * time
                });
                let distance = dot(dsub(point, origin), patch.direction);
                if distance < -patch.scale * 1e-8
                    || distance > f64::from(max_distance) + patch.scale * 1e-8
                {
                    return Err(unsupported(
                        "surface path ray is backward or exceeds max_distance",
                    ));
                }
            }
            found.push(TracePiece {
                segment,
                face: t.face,
                triangle: t.index,
                start_t: lo,
                end_t: hi,
                start,
                end,
            });
        }
        found.sort_by(|a, b| {
            a.start_t
                .total_cmp(&b.start_t)
                .then(a.face.cmp(&b.face))
                .then(a.triangle.cmp(&b.triangle))
        });
        // A segment exactly on a shared edge has duplicate intervals; retain
        // canonical owner only when both entire intervals and 3D endpoints agree.
        let mut accepted: Vec<TracePiece> = vec![];
        for p in found {
            if let Some(last) = accepted.last()
                && (last.start_t - p.start_t).abs() < 1e-9
                && (last.end_t - p.end_t).abs() < 1e-9
                && dot(dsub(last.start, p.start), dsub(last.start, p.start)).sqrt()
                    < patch.scale * 1e-8
                && dot(dsub(last.end, p.end), dsub(last.end, p.end)).sqrt() < patch.scale * 1e-8
            {
                continue;
            }
            accepted.push(p);
        }
        let mut end = 0.;
        for p in &accepted {
            if (p.start_t - end).abs() > 1e-8 {
                return Err(unsupported(
                    "surface path uncovered or multiply-covered segment interval",
                ));
            }
            end = p.end_t;
        }
        if (end - 1.).abs() > 1e-8 {
            return Err(unsupported("surface path leaves selected patch"));
        }
        pieces.extend(accepted);
    }
    if pieces.len() > 4096 {
        return Err(unsupported("surface path trace exceeds4096 pieces"));
    }
    Ok(PathReport { closed, pieces })
}
#[derive(Clone)]
struct Piece {
    parent: FaceId,
    corners: [usize; 3],
    ids: Vec<VertexId>,
    inside: bool,
}
/// Cut a strictly convex 3..16 point closed footprint through a directional,
/// single-valued disk patch. Output is conforming triangles, with actual shared
/// contour edges and inside/outside roles. All original charts are barycentrically
/// interpolated in their own source triangle. New contour edges are seams;
/// original edge seam/crease values survive subdivision. No geodesic or
/// constant-width promise. Near-degenerate arrangements reject atomically.
pub fn cut(
    source: &PolyMesh,
    faces: &[FaceId],
    path: &[[f32; 3]],
    direction: [f32; 3],
    max_distance: f32,
) -> Result<CutOutput, ModelError> {
    let patch = Patch::new(source, faces, direction)?;
    let mut xy = patch.path(path, true, max_distance)?;
    if xy.len() > 16 {
        return Err(unsupported(
            "surface cut supports3..16 strictly convex points",
        ));
    }
    let signed = area(&xy);
    let tolerance = patch.scale * patch.scale * 1e-10;
    if signed.abs() <= tolerance {
        return Err(unsupported("surface cut degenerate footprint"));
    }
    if signed < 0. {
        xy.reverse();
    }
    for i in 0..xy.len() {
        if side(xy[i], xy[(i + 1) % xy.len()], xy[(i + 2) % xy.len()]) <= tolerance {
            return Err(unsupported(
                "surface cut requires strictly convex footprint",
            ));
        }
    }
    // Nonadjacent crossing edges of a star polygon can have locally consistent
    // turns; global halfplane containment is the stronger convexity condition.
    for i in 0..xy.len() {
        for j in 0..xy.len() {
            if j != i
                && j != (i + 1) % xy.len()
                && side(xy[i], xy[(i + 1) % xy.len()], xy[j]) <= tolerance
            {
                return Err(unsupported(
                    "surface cut requires simple strictly convex footprint",
                ));
            }
        }
    }
    let trace_xy = patch.path(path, true, max_distance)?;
    trace(&patch, path, &trace_xy, true, max_distance)?;
    // Closed contour must stay away from patch boundary, so the output inside
    // region is an ordinary disk rather than a clipped/notched footprint.
    let mut edges = BTreeMap::<[VertexId; 2], usize>::new();
    for t in &patch.triangles {
        for k in 0..3 {
            *edges
                .entry(key([t.ids[k], t.ids[(k + 1) % 3]]))
                .or_default() += 1;
        }
    }
    for (e, count) in edges {
        if count == 1 {
            let a = patch.xy(source.vertices[&e[0]].map(f64::from));
            let b = patch.xy(source.vertices[&e[1]].map(f64::from));
            for i in 0..xy.len() {
                if segments_touch(a, b, xy[i], xy[(i + 1) % xy.len()], patch.scale * 1e-7) {
                    return Err(unsupported(
                        "surface cut contour touches/crosses patch boundary (relative clearance1e-7)",
                    ));
                }
            }
        }
    }
    let mut mesh = source.clone();
    let mut nodes = patch
        .triangles
        .iter()
        .flat_map(|t| t.ids)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|id| (patch.xy(source.vertices[&id].map(f64::from)), id))
        .collect::<Vec<_>>();
    let initial = nodes.len();
    let mut pieces = vec![];
    let mut covered = 0.;
    for t in &patch.triangles {
        let mut remaining = t.xy.to_vec();
        let mut fragments = vec![];
        for i in 0..xy.len() {
            let a = xy[i];
            let b = xy[(i + 1) % xy.len()];
            let outside = clip(&remaining, a, b, false);
            if area(&outside).abs() > tolerance {
                fragments.push((outside, false));
            }
            remaining = clip(&remaining, a, b, true);
            if remaining.is_empty() {
                break;
            }
        }
        if area(&remaining).abs() > tolerance {
            covered += area(&remaining).abs();
            fragments.push((remaining, true));
        }
        let fragment_area: f64 = fragments.iter().map(|(p, _)| area(p).abs()).sum();
        if (fragment_area - area(&t.xy).abs()).abs() > area(&t.xy).abs() * 1e-8 {
            return Err(unsupported("surface cut lost a sliver during clipping"));
        }
        for (polygon, inside) in fragments {
            let mut ids = vec![];
            for p in polygon {
                let id = if let Some((_, id)) = nodes
                    .iter()
                    .find(|(q, _)| (p[0] - q[0]).hypot(p[1] - q[1]) <= patch.scale * 1e-9)
                {
                    *id
                } else {
                    let expected = patch.world(t, p);
                    let rounded = expected.map(|x| x as f32);
                    if rounded.iter().any(|x| !x.is_finite())
                        || expected
                            .iter()
                            .zip(rounded)
                            .any(|(a, b)| (*a - f64::from(b)).abs() > patch.scale * 1e-6)
                    {
                        return Err(unsupported(
                            "surface cut f32 position error exceeds relative1e-6",
                        ));
                    }
                    let id = add_vertex(&mut mesh, rounded)?;
                    nodes.push((p, id));
                    id
                };
                if ids.last() != Some(&id) {
                    ids.push(id);
                }
            }
            if ids.len() > 1 && ids.first() == ids.last() {
                ids.pop();
            }
            if ids.len() < 3 {
                return Err(unsupported("surface cut collapsed clipped cell"));
            }
            pieces.push(Piece {
                parent: t.face,
                corners: t.corners,
                ids,
                inside,
            });
        }
    }
    if (covered - area(&xy)).abs() > area(&xy) * 1e-7 {
        return Err(unsupported(
            "surface cut footprint is not completely covered",
        ));
    }
    let selected = faces.iter().copied().collect::<BTreeSet<_>>();
    let generated = nodes[initial..]
        .iter()
        .map(|(_, id)| *id)
        .collect::<Vec<_>>();
    // Include adjacent unselected triangles only when an existing edge was
    // split by an auxiliary clip line. This closes T-junctions at patch borders.
    let mut replaced = selected.clone();
    for (&id, f) in &source.faces {
        if !selected.contains(&id) {
            let affected = f.boundary_corner_pairs()?.iter().any(|&(a, b)| {
                generated.iter().any(|v| {
                    segment_time(
                        mesh.vertices[&f.vertices[a]],
                        mesh.vertices[&f.vertices[b]],
                        mesh.vertices[v],
                        patch.scale,
                    )
                    .is_some()
                })
            });
            if affected {
                replaced.insert(id);
                for corners in face_triangles(source, f)? {
                    pieces.push(Piece {
                        parent: id,
                        corners,
                        ids: corners.map(|k| f.vertices[k]).to_vec(),
                        inside: false,
                    });
                }
            }
        }
    }
    let all_new = generated.clone();
    for piece in &mut pieces {
        let old = piece.ids.clone();
        let mut conformed = vec![];
        for i in 0..old.len() {
            let a = old[i];
            let b = old[(i + 1) % old.len()];
            conformed.push(a);
            let mut inserts = all_new
                .iter()
                .filter(|v| **v != a && **v != b)
                .filter_map(|v| {
                    segment_time(
                        mesh.vertices[&a],
                        mesh.vertices[&b],
                        mesh.vertices[v],
                        patch.scale,
                    )
                    .map(|t| (t, *v))
                })
                .collect::<Vec<_>>();
            inserts.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            conformed.extend(inserts.into_iter().map(|(_, v)| v));
        }
        conformed.dedup();
        piece.ids = conformed;
    }
    for id in &replaced {
        mesh.faces.remove(id);
        mesh.game_attributes.uv1.remove(id);
        mesh.game_attributes.colors.remove(id);
    }
    let mut inside = vec![];
    let mut outside = vec![];
    let mut provenance = BTreeMap::new();
    for piece in pieces {
        let parent = &source.faces[&piece.parent];
        let polygon = PolyFace {
            vertices: piece.ids.clone(),
            corner_uvs: vec![[0.; 2]; piece.ids.len()],
            material: parent.material,
            shading: parent.shading,
            quad_diagonal: None,
            hole_starts: vec![],
            hole_names: vec![],
        };
        for indices in face_triangles(&mesh, &polygon)? {
            let ids = indices.map(|k| piece.ids[k]);
            let xyz = piece
                .corners
                .map(|k| source.vertices[&parent.vertices[k]].map(f64::from));
            let weights = ids
                .map(|id| transfer_weights(mesh.vertices[&id].map(f64::from), xyz, patch.scale))
                .into_iter()
                .collect::<Result<Vec<_>, _>>()?;
            let uv = weights
                .iter()
                .map(|w| interpolate(&parent.corner_uvs, piece.corners, *w))
                .collect();
            let id = add_face(&mut mesh, ids.to_vec(), uv, parent.material)?;
            mesh.faces.get_mut(&id).unwrap().shading = parent.shading;
            if let Some(uv) = source.game_attributes.uv1.get(&piece.parent) {
                mesh.game_attributes.uv1.insert(
                    id,
                    weights
                        .iter()
                        .map(|w| interpolate(uv, piece.corners, *w))
                        .collect(),
                );
            }
            if let Some(colors) = source.game_attributes.colors.get(&piece.parent) {
                mesh.game_attributes.colors.insert(
                    id,
                    weights
                        .iter()
                        .map(|w| interpolate(colors, piece.corners, *w))
                        .collect(),
                );
            }
            provenance.insert(id, vec![piece.parent]);
            if selected.contains(&piece.parent) {
                if piece.inside {
                    inside.push(id);
                } else {
                    outside.push(id);
                }
            }
        }
    }
    if mesh.faces.len() > 4096 || mesh.vertices.len() > 4096 {
        return Err(unsupported("surface cut output exceeds4096 faces/vertices"));
    }
    rebuild_edges(&mut mesh)?;
    let mut boundary = vec![];
    for (&id, e) in &mut mesh.edges {
        for old in source.edges.values() {
            if e.vertices.iter().all(|v| {
                *v == old.vertices[0]
                    || *v == old.vertices[1]
                    || segment_time(
                        source.vertices[&old.vertices[0]],
                        source.vertices[&old.vertices[1]],
                        mesh.vertices[v],
                        patch.scale,
                    )
                    .is_some()
            }) {
                e.seam = old.seam;
                e.crease = old.crease;
                break;
            }
        }
        let owners = mesh
            .faces
            .iter()
            .filter(|(_, f)| {
                f.vertices.contains(&e.vertices[0]) && f.vertices.contains(&e.vertices[1])
            })
            .map(|(id, _)| inside.contains(id))
            .collect::<Vec<_>>();
        if owners.contains(&true) && owners.contains(&false) {
            e.seam = true;
            boundary.push(id);
        }
    }
    if inside.is_empty() || boundary.len() < 3 {
        return Err(unsupported("surface cut produced no closed inside region"));
    }
    let mut contour = BTreeMap::<VertexId, Vec<VertexId>>::new();
    for id in &boundary {
        let e = &mesh.edges[id];
        contour
            .entry(e.vertices[0])
            .or_default()
            .push(e.vertices[1]);
        contour
            .entry(e.vertices[1])
            .or_default()
            .push(e.vertices[0]);
    }
    let mut reached = BTreeSet::new();
    let mut pending = vec![*contour.keys().next().unwrap()];
    while let Some(v) = pending.pop() {
        if reached.insert(v) {
            pending.extend(&contour[&v]);
        }
    }
    if contour.values().any(|v| v.len() != 2) || reached.len() != contour.len() {
        return Err(unsupported(
            "surface cut contour is not one closed manifold loop",
        ));
    }

    // The complete replacement patch must still be one triangulated disk.
    // This catches dropped numerical slivers as holes or missing source nodes.
    let patch_faces = inside
        .iter()
        .chain(&outside)
        .copied()
        .collect::<BTreeSet<_>>();
    let mut patch_edges = BTreeMap::<[VertexId; 2], usize>::new();
    let mut patch_vertices = BTreeSet::new();
    for id in &patch_faces {
        let f = &mesh.faces[id];
        for k in 0..3 {
            patch_vertices.insert(f.vertices[k]);
            *patch_edges
                .entry(key([f.vertices[k], f.vertices[(k + 1) % 3]]))
                .or_default() += 1;
        }
    }
    let original_vertices = patch
        .triangles
        .iter()
        .flat_map(|t| t.ids)
        .collect::<BTreeSet<_>>();
    let mut border = BTreeMap::<VertexId, usize>::new();
    for (edge, owners) in &patch_edges {
        if *owners == 1 {
            for v in edge {
                *border.entry(*v).or_default() += 1;
            }
        }
    }
    if patch_vertices.len() + patch_faces.len() != patch_edges.len() + 1
        || !original_vertices.is_subset(&patch_vertices)
        || patch_edges.values().any(|n| *n > 2)
        || border.values().any(|n| *n != 2)
    {
        return Err(unsupported(
            "surface cut replacement lost disk topology or a source vertex",
        ));
    }
    validate(&mesh)?;
    Ok(CutOutput {
        mesh,
        inside,
        outside,
        boundary,
        provenance,
    })
}
fn segment_time(a: [f32; 3], b: [f32; 3], p: [f32; 3], scale: f64) -> Option<f64> {
    let a = a.map(f64::from);
    let d = dsub(b.map(f64::from), a);
    let v = dsub(p.map(f64::from), a);
    let length = dot(d, d);
    if length <= 0. {
        return None;
    }
    let t = dot(v, d) / length;
    if t <= 1e-8 || t >= 1. - 1e-8 {
        return None;
    }
    let error = std::array::from_fn(|k| v[k] - d[k] * t);
    (dot(error, error).sqrt() <= scale * 2e-7).then_some(t)
}
fn interpolate<const N: usize>(values: &[[f32; N]], corners: [usize; 3], w: [f64; 3]) -> [f32; N] {
    std::array::from_fn(|k| {
        if (1..3).all(|i| values[corners[i]][k] == values[corners[0]][k]) {
            values[corners[0]][k]
        } else {
            (0..3)
                .map(|j| f64::from(values[corners[j]][k]) * w[j])
                .sum::<f64>() as f32
        }
    })
}

fn transfer_weights(p: [f64; 3], t: [[f64; 3]; 3], scale: f64) -> Result<[f64; 3], ModelError> {
    let n = cross(dsub(t[1], t[0]), dsub(t[2], t[0]));
    let length = dot(n, n).sqrt();
    if length <= 0. || !length.is_finite() || dot(dsub(p, t[0]), n).abs() / length > scale * 2e-6 {
        return Err(unsupported(
            "surface cut rounded point left parent triangle plane",
        ));
    }
    let axis = (0..3)
        .max_by(|a, b| n[*a].abs().total_cmp(&n[*b].abs()))
        .unwrap();
    let axes = [(axis + 1) % 3, (axis + 2) % 3];
    let xy = t.map(|p| [p[axes[0]], p[axes[1]]]);
    let p = [p[axes[0]], p[axes[1]]];
    let det = side(xy[0], xy[1], xy[2]);
    let b = side(xy[0], p, xy[2]) / det;
    let c = side(xy[0], xy[1], p) / det;
    let w = [1. - b - c, b, c];
    if w.iter()
        .any(|x| !x.is_finite() || *x < -2e-6 || *x > 1. + 2e-6)
    {
        return Err(unsupported(
            "surface cut rounded point left parent triangle (barycentric tolerance2e-6)",
        ));
    }
    let w = w.map(|x| x.clamp(0., 1.));
    let sum: f64 = w.iter().sum();
    Ok(w.map(|x| x / sum))
}

fn segments_touch(a: P2, b: P2, c: P2, d: P2, epsilon: f64) -> bool {
    if side(a, b, c) * side(a, b, d) < 0. && side(c, d, a) * side(c, d, b) < 0. {
        return true;
    }
    fn distance(p: P2, a: P2, b: P2) -> f64 {
        let v = [b[0] - a[0], b[1] - a[1]];
        let length = v[0] * v[0] + v[1] * v[1];
        if length <= 0. {
            return (p[0] - a[0]).hypot(p[1] - a[1]);
        }
        let t = (((p[0] - a[0]) * v[0] + (p[1] - a[1]) * v[1]) / length).clamp(0., 1.);
        (p[0] - a[0] - v[0] * t).hypot(p[1] - a[1] - v[1] * t)
    }
    distance(a, c, d)
        .min(distance(b, c, d))
        .min(distance(c, a, b))
        .min(distance(d, a, b))
        <= epsilon
}
