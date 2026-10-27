//! Bounded XY miter strip clipped exactly against represented terrain triangles.
use super::*;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerrainStripParams {
    pub path: Vec<[f64; 2]>,
    pub width: f64,
    pub thickness: Option<f64>,
    pub vertical_offset: f64,
    pub miter_limit: f64,
}
// Exact signs on authored f64 coordinates; a conservative floating filter avoids
// integer work only when rounding cannot affect the determinant sign.
pub(crate) fn orient(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> i8 {
    let x = (b[0] - a[0]) * (c[1] - a[1]);
    let y = (b[1] - a[1]) * (c[0] - a[0]);
    let d = x - y;
    if d.abs() > 8. * f64::EPSILON * (x.abs() + y.abs())
        && d.is_finite()
        && x.abs().max(y.abs()) >= 16. * f64::MIN_POSITIVE
    {
        return if d > 0. { 1 } else { -1 };
    }
    fn dyadic(v: f64) -> num_bigint::BigInt {
        let bits = v.to_bits();
        let e = (bits >> 52) & 2047;
        let m = bits & 0x000f_ffff_ffff_ffff;
        let n = if e == 0 {
            num_bigint::BigInt::from(m)
        } else {
            num_bigint::BigInt::from(m | (1 << 52)) << ((e - 1) as usize)
        };
        if bits >> 63 != 0 { -n } else { n }
    }
    let a = a.map(dyadic);
    let b = b.map(dyadic);
    let c = c.map(dyadic);
    let d = (&b[0] - &a[0]) * (&c[1] - &a[1]) - (&b[1] - &a[1]) * (&c[0] - &a[0]);
    match d.sign() {
        num_bigint::Sign::Minus => -1,
        num_bigint::Sign::NoSign => 0,
        num_bigint::Sign::Plus => 1,
    }
}
pub(crate) fn interiors_overlap(a: &[[f64; 2]], b: &[[f64; 2]]) -> bool {
    ![(a, b), (b, a)].into_iter().any(|(p, q)| {
        (0..p.len()).any(|i| {
            q.iter()
                .all(|&x| orient(p[i], p[(i + 1) % p.len()], x) <= 0)
        })
    })
}
pub(crate) type Rational = num_rational::BigRational;
pub(crate) type RationalPoint = [Rational; 2];
pub(crate) fn rational_polygon(p: &[[f64; 2]]) -> Vec<RationalPoint> {
    p.iter()
        .map(|p| p.map(|x| Rational::from_float(x).expect("finite coordinates")))
        .collect()
}
pub(crate) fn rational_cross(a: &RationalPoint, b: &RationalPoint, c: &RationalPoint) -> Rational {
    (&b[0] - &a[0]) * (&c[1] - &a[1]) - (&b[1] - &a[1]) * (&c[0] - &a[0])
}
pub(crate) fn rational_area(p: &[RationalPoint]) -> Rational {
    use num_traits::Zero;
    let mut sum = Rational::zero();
    for i in 0..p.len() {
        let a = &p[i];
        let b = &p[(i + 1) % p.len()];
        sum += &a[0] * &b[1] - &a[1] * &b[0];
    }
    sum / Rational::from_integer(2.into())
}
/// Exact convex clipping on the original authored coordinate domain.
pub(crate) fn clip_rational(
    subject: &[RationalPoint],
    target: &[RationalPoint],
) -> Vec<RationalPoint> {
    use num_traits::Zero;
    let mut p = subject.to_vec();
    for i in 0..target.len() {
        let a = &target[i];
        let b = &target[(i + 1) % target.len()];
        let old = std::mem::take(&mut p);
        if old.is_empty() {
            break;
        }
        for j in 0..old.len() {
            let x = &old[j];
            let y = &old[(j + 1) % old.len()];
            let dx = rational_cross(a, b, x);
            let dy = rational_cross(a, b, y);
            let inside_x = dx >= Rational::zero();
            let inside_y = dy >= Rational::zero();
            if inside_x {
                p.push(x.clone())
            }
            if inside_x != inside_y {
                let t = &dx / (&dx - &dy);
                p.push(std::array::from_fn(|k| &x[k] + &t * (&y[k] - &x[k])));
            }
        }
    }
    p.dedup();
    if p.len() > 1 && p[0] == p[p.len() - 1] {
        p.pop();
    }
    p
}
pub(crate) fn exact_polygons(
    q: &[[f64; 2]],
    ts: &[[[f64; 3]; 3]],
) -> Option<Vec<(usize, Vec<RationalPoint>)>> {
    use num_traits::Zero;
    let original = rational_polygon(q);
    let mut covered = Rational::zero();
    let mut polygons = Vec::new();
    for (index, t) in ts.iter().enumerate() {
        let triangle = t.map(|p| [p[0], p[1]]);
        if !interiors_overlap(q, &triangle) {
            continue;
        }
        let target = rational_polygon(&triangle);
        let p = clip_rational(&original, &target);
        covered += rational_area(&p);
        polygons.push((index, p));
    }
    (covered == rational_area(&original)).then_some(polygons)
}
pub(crate) fn cross2(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn sub2(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}
pub(crate) fn area(p: &[[f64; 2]]) -> f64 {
    (0..p.len())
        .map(|i| cross2(p[i], p[(i + 1) % p.len()]))
        .sum::<f64>()
        * 0.5
}
pub(crate) fn terrain(
    source: &PolyMesh,
    faces: &[FaceId],
) -> Result<Vec<[[f64; 3]; 3]>, ModelError> {
    validate(source)?;
    if faces.is_empty() || faces.len() > 2048 {
        return Err(invalid("terrain target requires 1..2048 faces"));
    }
    let selected = faces.iter().copied().collect::<BTreeSet<_>>();
    if selected.len() != faces.len() || faces.iter().any(|f| !source.faces.contains_key(f)) {
        return Err(invalid("terrain target has missing or duplicate faces"));
    }
    let t = triangulate(source)?;
    let mut out = Vec::new();
    for (i, indices) in t.mesh.triangles.iter().enumerate() {
        if !selected.contains(&t.triangle_faces[i]) {
            continue;
        }
        let p = indices.map(|v| t.mesh.positions[v as usize].map(f64::from));
        let q = p.map(|x| [x[0], x[1]]);
        if q.iter().flatten().any(|v| !v.is_finite()) || !area(&q).is_finite() || area(&q) <= 1e-12
        {
            return Err(unsupported(
                "terrain triangles must face strictly upward without XY grazing",
            ));
        }
        out.push(p);
    }
    if out.len() > 2048 {
        return Err(unsupported("terrain target exceeds 2048 triangles"));
    }
    for i in 0..out.len() {
        for j in 0..i {
            let a = out[i].map(|v| [v[0], v[1]]);
            let b = out[j].map(|v| [v[0], v[1]]);
            if interiors_overlap(&a, &b) {
                return Err(unsupported(
                    "terrain target has overlapping XY triangle interiors",
                ));
            }
            for (vertices, other) in [(&a, &b), (&b, &a)] {
                for &xy in vertices {
                    if (0..3).all(|k| orient(other[k], other[(k + 1) % 3], xy) >= 0) {
                        // Every boundary contact must have one exact terrain height.
                        sample(xy, &[out[i], out[j]])?;
                    }
                }
            }
        }
    }
    Ok(out)
}
pub(crate) fn rational_height(p: &RationalPoint, t: [[f64; 3]; 3]) -> Rational {
    let r = rational_polygon(&t.map(|x| [x[0], x[1]]));
    let d = rational_cross(&r[0], &r[1], &r[2]);
    let u = rational_cross(&r[0], p, &r[2]) / &d;
    let v = rational_cross(&r[0], &r[1], p) / d;
    let zs = t.map(|x| Rational::from_float(x[2]).expect("finite terrain"));
    &zs[0] + u * (&zs[1] - &zs[0]) + v * (&zs[2] - &zs[0])
}
pub(crate) fn sample(
    p: [f64; 2],
    triangles: &[[[f64; 3]; 3]],
) -> Result<(f64, [f64; 3]), ModelError> {
    if p.iter().any(|v| !v.is_finite()) {
        return Err(invalid("terrain sample coordinates must remain finite"));
    }
    let mut hit: Option<(f64, [f64; 3])> = None;
    let mut exact_height: Option<Rational> = None;
    for &t in triangles {
        let q = t.map(|x| [x[0], x[1]]);
        if (0..3).all(|i| orient(q[i], q[(i + 1) % 3], p) >= 0) {
            use num_traits::ToPrimitive;
            let exact = rational_height(&rational_polygon(&[p])[0], t);
            let z = exact
                .to_f64()
                .ok_or_else(|| unsupported("terrain height is not representable"))?;
            let n = [
                -(t[1][2] - t[0][2]) * (t[2][1] - t[0][1])
                    + (t[2][2] - t[0][2]) * (t[1][1] - t[0][1]),
                -(t[1][0] - t[0][0]) * (t[2][2] - t[0][2])
                    + (t[2][0] - t[0][0]) * (t[1][2] - t[0][2]),
                cross2(sub2(q[1], q[0]), sub2(q[2], q[0])),
            ];
            if exact_height
                .as_ref()
                .is_some_and(|previous| previous != &exact)
            {
                return Err(unsupported("terrain has multiple layers at support"));
            }
            exact_height = Some(exact);
            if hit.is_none() {
                hit = Some((z, n));
            }
        }
    }
    hit.ok_or_else(|| unsupported("terrain support sample misses target"))
}
/// A topological disk audit precedes side generation, so incidental cracks can
/// never become additional capped boundary loops or disconnected closed bodies.
pub(crate) fn audit_top_disk(mesh: &PolyMesh, faces: &[FaceId]) -> Result<(), ModelError> {
    let reject =
        || unsupported("strip top must be one connected oriented disk with one simple boundary");
    if faces.is_empty() {
        return Err(reject());
    }
    let mut vertices = BTreeSet::new();
    let mut edges = BTreeMap::<[VertexId; 2], Vec<(FaceId, [VertexId; 2])>>::new();
    let mut neighbors = BTreeMap::<FaceId, Vec<FaceId>>::new();
    for &id in faces {
        let face = &mesh.faces[&id];
        if face.vertices.len() != 3 {
            return Err(reject());
        }
        let q = face
            .vertices
            .iter()
            .map(|v| {
                let p = mesh.vertices[v];
                [f64::from(p[0]), f64::from(p[1])]
            })
            .collect::<Vec<_>>();
        if orient(q[0], q[1], q[2]) <= 0 {
            return Err(reject());
        }
        vertices.extend(face.vertices.iter().copied());
        neighbors.insert(id, Vec::new());
        for i in 0..3 {
            let edge = [face.vertices[i], face.vertices[(i + 1) % 3]];
            edges.entry(key(edge)).or_default().push((id, edge));
        }
    }
    let mut boundary = BTreeMap::<VertexId, Vec<VertexId>>::new();
    for incident in edges.values() {
        match incident.as_slice() {
            [(_, [a, b])] => {
                boundary.entry(*a).or_default().push(*b);
                boundary.entry(*b).or_default().push(*a);
            }
            [(a, ab), (b, ba)] if ab[0] == ba[1] && ab[1] == ba[0] => {
                neighbors.get_mut(a).unwrap().push(*b);
                neighbors.get_mut(b).unwrap().push(*a);
            }
            _ => return Err(reject()),
        }
    }
    if boundary.is_empty()
        || boundary.values().any(|n| n.len() != 2)
        || vertices.len() + faces.len() != edges.len() + 1
    {
        return Err(reject());
    }
    let mut seen = BTreeSet::new();
    let mut stack = vec![faces[0]];
    while let Some(f) = stack.pop() {
        if seen.insert(f) {
            stack.extend(neighbors[&f].iter().copied());
        }
    }
    if seen.len() != faces.len() {
        return Err(reject());
    }
    let mut seen = BTreeSet::new();
    let mut stack = vec![*boundary.keys().next().unwrap()];
    while let Some(v) = stack.pop() {
        if seen.insert(v) {
            stack.extend(boundary[&v].iter().copied());
        }
    }
    if seen.len() != boundary.len() {
        return Err(reject());
    }
    Ok(())
}
pub(crate) fn plan(
    source: &PolyMesh,
    faces: &[FaceId],
    p: &TerrainStripParams,
) -> Result<OperationPlan, ModelError> {
    if p.path.len() < 2
        || p.path.len() > 64
        || p.path.iter().flatten().any(|x| !x.is_finite())
        || !p.width.is_finite()
        || p.width <= 0.
        || !p.vertical_offset.is_finite()
        || !p.miter_limit.is_finite()
        || p.miter_limit < 1.
        || p.miter_limit > 16.
        || p.thickness.is_some_and(|t| !t.is_finite() || t <= 0.)
    {
        return Err(invalid(
            "strip requires 2..64 finite XY stations, positive width/thickness and miter_limit in [1,16]",
        ));
    }
    let ts = terrain(source, faces)?;
    let mut normals = Vec::new();
    for w in p.path.windows(2) {
        let d = sub2(w[1], w[0]);
        let l = d[0].hypot(d[1]);
        if l <= 1e-8 {
            return Err(invalid("strip stations must be distinct"));
        }
        normals.push([-d[1] / l, d[0] / l]);
    }
    let mut rails = Vec::new();
    for (i, &x) in p.path.iter().enumerate() {
        let n = if i == 0 {
            normals[0]
        } else if i == p.path.len() - 1 {
            normals[i - 1]
        } else {
            let a = normals[i - 1];
            let b = normals[i];
            let d = 1. + a[0] * b[0] + a[1] * b[1];
            if d <= 1e-10 {
                return Err(unsupported("strip reversal rejects"));
            }
            [(a[0] + b[0]) / d, (a[1] + b[1]) / d]
        };
        if n[0].hypot(n[1]) > p.miter_limit {
            return Err(unsupported("strip corner exceeds miter limit"));
        }
        rails.push([
            [x[0] - n[0] * p.width / 2., x[1] - n[1] * p.width / 2.],
            [x[0] + n[0] * p.width / 2., x[1] + n[1] * p.width / 2.],
        ]);
    }
    let mut quads: Vec<Vec<[f64; 2]>> = Vec::new();
    for w in rails.windows(2) {
        let q = vec![w[0][0], w[1][0], w[1][1], w[0][1]];
        if q.iter().flatten().any(|v| !v.is_finite())
            || !area(&q).is_finite()
            || area(&q) <= 1e-12
            || (0..4).any(|i| {
                orient(q[i], q[(i + 1) % 4], q[(i + 2) % 4]) <= 0
                    || cross2(
                        sub2(q[(i + 1) % 4], q[i]),
                        sub2(q[(i + 2) % 4], q[(i + 1) % 4]),
                    ) <= 1e-12
            })
        {
            return Err(unsupported("strip corner folds or collapses segment"));
        }
        for other in &quads {
            if interiors_overlap(&q, other) {
                return Err(unsupported("strip footprint self intersects"));
            }
        }
        quads.push(q);
    }
    let mut mesh = source.clone();
    let mut ids: Vec<([f64; 3], VertexId)> = Vec::new();
    let mut top = Vec::new();
    for q in quads {
        let polygons = exact_polygons(&q, &ts)
            .ok_or_else(|| unsupported("strip footprint is not completely covered by terrain"))?;
        for (index, poly) in polygons {
            let t = ts[index];
            use num_traits::ToPrimitive;
            if poly.len() < 3 || rational_area(&poly).to_f64().is_none_or(|a| a <= 1e-12) {
                return Err(unsupported(
                    "strip crossing creates an unrepresentable terrain sliver",
                ));
            }
            let mut vs = Vec::new();
            for xy in poly {
                let z = rational_height(&xy, t)
                    .to_f64()
                    .ok_or_else(|| unsupported("strip height is not representable"))?;
                let xy = xy.map(|x| x.to_f64().expect("clipped coordinate is finite"));
                let xyz = [xy[0], xy[1], z + p.vertical_offset];
                let id = if let Some((_, id)) = ids
                    .iter()
                    .find(|(v, _)| v.map(|x| x as f32) == xyz.map(|x| x as f32))
                {
                    *id
                } else {
                    let id = add_vertex(&mut mesh, xyz.map(|x| x as f32))?;
                    ids.push((xyz, id));
                    id
                };
                vs.push(id);
            }
            vs.dedup();
            if vs.len() > 1 && vs[0] == vs[vs.len() - 1] {
                vs.pop();
            }
            if vs.len() < 3 {
                return Err(unsupported(
                    "strip crossing collapses at represented boundary",
                ));
            }
            for i in 1..vs.len() - 1 {
                let vertices = vec![vs[0], vs[i], vs[i + 1]];
                let uv = vertices
                    .iter()
                    .map(|v| {
                        let x = mesh.vertices[v];
                        [x[0], x[1]]
                    })
                    .collect();
                top.push(add_face(&mut mesh, vertices, uv, 0)?);
                if top.len() > 16384 {
                    return Err(unsupported("strip exceeds 16384 top triangles"));
                }
            }
        }
    }
    if top.len() > 16384 {
        return Err(unsupported("strip exceeds 16384 top triangles"));
    }
    audit_top_disk(&mesh, &top)?;
    let mut bottom = Vec::new();
    let mut sides = Vec::new();
    if let Some(thickness) = p.thickness {
        let mut lower = BTreeMap::new();
        for &(xyz, id) in &ids {
            lower.insert(
                id,
                add_vertex(
                    &mut mesh,
                    [xyz[0] as f32, xyz[1] as f32, (xyz[2] - thickness) as f32],
                )?,
            );
        }
        let mut boundary = BTreeMap::<[VertexId; 2], Vec<[VertexId; 2]>>::new();
        for &f in &top {
            let face = mesh.faces[&f].clone();
            let vertices = face.vertices.iter().rev().map(|v| lower[v]).collect();
            bottom.push(add_face(
                &mut mesh,
                vertices,
                face.corner_uvs.iter().rev().copied().collect(),
                0,
            )?);
            for i in 0..3 {
                let e = [face.vertices[i], face.vertices[(i + 1) % 3]];
                boundary.entry(key(e)).or_default().push(e);
            }
        }
        for es in boundary.values() {
            if es.len() == 1 {
                let [a, b] = es[0];
                sides.push(add_face(
                    &mut mesh,
                    vec![b, a, lower[&a], lower[&b]],
                    vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
                    0,
                )?)
            } else if es.len() != 2 {
                return Err(unsupported("strip nonmanifold clipping"));
            }
        }
    }
    rebuild_edges(&mut mesh)?;
    let faces = top.iter().chain(&bottom).chain(&sides).copied().collect();
    detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([
            ("faces".into(), faces),
            ("top".into(), top),
            ("bottom".into(), bottom),
            ("sides".into(), sides),
        ]),
        BTreeMap::new(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    pub(super) fn ridge() -> PolyMesh {
        let mut m = PolyMesh::default();
        let mut rows = Vec::new();
        for x in [-2., 0., 2.] {
            rows.push(
                [-2., 2.]
                    .map(|y| add_vertex(&mut m, [x, y, if x == 0. { 1. } else { 0. }]).unwrap()),
            );
        }
        for i in 0..2 {
            let [a, b] = rows[i];
            let [c, d] = rows[i + 1];
            for v in [vec![a, c, d], vec![a, d, b]] {
                add_face(&mut m, v, vec![[0., 0.]; 3], 0).unwrap();
            }
        }
        rebuild_edges(&mut m).unwrap();
        m
    }
    #[test]
    fn exact_membership_rejects_tiny_and_sub_f32_outside_points() {
        let tiny = [[[0., 0., 0.], [2e-6, 0., 0.], [0., 2e-6, 0.]]];
        assert!(sample([-1e-6, 1e-6], &tiny).is_err());
        let normal = [[[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]]];
        assert!(sample([-f64::EPSILON, 0.25], &normal).is_err());
        assert!(sample([0., 0.25], &normal).is_ok());
    }
    #[test]
    fn exact_coverage_rejects_sub_f32_misses_and_tiny_overlapping_layers() {
        let ts = [
            [[0., 0., 0.], [1., 0., 0.], [1., 1., 0.]],
            [[0., 0., 0.], [1., 1., 0.], [0., 1., 0.]],
        ];
        let q = [
            [-f64::EPSILON, 0.25],
            [0.5, 0.25],
            [0.5, 0.75],
            [-f64::EPSILON, 0.75],
        ];
        assert!(exact_polygons(&q, &ts).is_none());
        let tiny = [[0., 0.], [2e-6, 0.], [0., 2e-6]];
        assert!(interiors_overlap(&tiny, &tiny));
        let mut mesh = PolyMesh::default();
        for z in [0., 1.] {
            let vertices =
                tiny.map(|p| add_vertex(&mut mesh, [p[0] as f32, p[1] as f32, z]).unwrap());
            add_face(&mut mesh, vertices.to_vec(), vec![[0., 0.]; 3], 0).unwrap();
        }
        rebuild_edges(&mut mesh).unwrap();
        let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
        assert!(terrain(&mesh, &faces).is_err());
    }
    #[test]
    fn terrain_rejects_discontinuous_heights_along_touching_xy_edges() {
        let mut m = PolyMesh::default();
        for xyz in [
            [[-1., 0., 0.], [0., 0., 0.], [0., 1., 0.]],
            [[0., 0., 1.], [1., 0., 1.], [0., 1., 1.]],
        ] {
            let vertices = xyz.map(|p| add_vertex(&mut m, p).unwrap());
            add_face(&mut m, vertices.to_vec(), vec![[0., 0.]; 3], 0).unwrap();
        }
        rebuild_edges(&mut m).unwrap();
        let faces = m.faces.keys().copied().collect::<Vec<_>>();
        assert!(terrain(&m, &faces).is_err());
    }
    #[test]
    fn nonconforming_target_t_junction_cannot_be_capped_as_a_strip() {
        let mut m = PolyMesh::default();
        let left = [[-2., -1., 0.], [0., -1., 0.], [0., 1., 0.], [-2., 1., 0.]]
            .map(|p| add_vertex(&mut m, p).unwrap());
        let mid = add_vertex(&mut m, [0., 0., 0.]).unwrap();
        let right =
            [[2., -1., 0.], [2., 0., 0.], [2., 1., 0.]].map(|p| add_vertex(&mut m, p).unwrap());
        let triangles = [
            vec![left[0], left[1], left[2]],
            vec![left[0], left[2], left[3]],
            vec![left[1], right[0], right[1]],
            vec![left[1], right[1], mid],
            vec![mid, right[1], right[2]],
            vec![mid, right[2], left[2]],
        ];
        let faces = triangles
            .into_iter()
            .map(|v| add_face(&mut m, v, vec![[0., 0.]; 3], 0).unwrap())
            .collect::<Vec<_>>();
        rebuild_edges(&mut m).unwrap();
        assert!(audit_top_disk(&m, &faces).is_err());
        let p = TerrainStripParams {
            path: vec![[-1., 0.], [1., 0.]],
            width: 1.,
            thickness: Some(0.1),
            vertical_offset: 0.2,
            miter_limit: 4.,
        };
        assert!(plan(&m, &faces, &p).is_err());
    }
    #[test]
    fn strip_cuts_interior_ridge_and_closes_thickness() {
        let m = ridge();
        let faces = m.faces.keys().copied().collect::<Vec<_>>();
        let p = TerrainStripParams {
            path: vec![[-1.5, 0.], [1.5, 0.]],
            width: 1.,
            thickness: Some(0.2),
            vertical_offset: 0.3,
            miter_limit: 4.,
        };
        let plan = plan(&m, &faces, &p).unwrap();
        assert!(plan.output_roles["top"].len() > 2);
        assert!(!plan.output_roles["sides"].is_empty());
        let lower = plan.output_roles["bottom"]
            .iter()
            .flat_map(|f| plan.topology.faces[f].vertices.iter())
            .map(|v| plan.topology.vertices[v])
            .collect::<Vec<_>>();
        for f in &plan.output_roles["top"] {
            for v in &plan.topology.faces[f].vertices {
                let top = plan.topology.vertices[v];
                assert!(lower.iter().any(|b| b[0] == top[0]
                    && b[1] == top[1]
                    && ((top[2] - b[2]) - 0.2).abs() < 1e-6));
            }
        }

        for f in &faces {
            assert_eq!(m.faces[f], plan.topology.faces[f]);
        }
        let top_vertices = plan.output_roles["top"]
            .iter()
            .flat_map(|f| plan.topology.faces[f].vertices.iter())
            .collect::<BTreeSet<_>>();
        assert!(top_vertices.iter().any(|v| {
            let p = plan.topology.vertices[v];
            p[0].abs() < 1e-6 && (p[2] - 1.3).abs() < 1e-6
        }));
        assert!(
            top_vertices
                .iter()
                .all(|v| plan.topology.vertices[v][1].abs() <= 0.5)
        );
    }
    #[test]
    fn winding_miter_strip_has_closed_generated_shell() {
        let m = ridge();
        let faces = m.faces.keys().copied().collect::<Vec<_>>();
        let p = TerrainStripParams {
            path: vec![[-1.5, -1.], [0., 0.], [1.5, 0.5]],
            width: 0.5,
            thickness: Some(0.2),
            vertical_offset: 0.3,
            miter_limit: 4.,
        };
        let result = plan(&m, &faces, &p).unwrap();
        let generated = result
            .output_roles
            .values()
            .flatten()
            .copied()
            .collect::<BTreeSet<_>>();
        assert_eq!(
            result.output_roles["faces"]
                .iter()
                .copied()
                .collect::<BTreeSet<_>>(),
            generated
        );
        assert_eq!(result.output_roles["faces"].len(), generated.len());
        assert!(generated.iter().all(|f| !m.faces.contains_key(f)));
        let mut incidence = BTreeMap::<[VertexId; 2], usize>::new();
        for f in generated {
            let face = &result.topology.faces[&f];
            for (a, b) in face.boundary_corner_pairs().unwrap() {
                *incidence
                    .entry(key([face.vertices[a], face.vertices[b]]))
                    .or_default() += 1;
            }
        }
        assert!(incidence.values().all(|&count| count == 2));
    }
    #[test]
    fn strip_rejects_miss_and_reversal() {
        let m = ridge();
        let f = m.faces.keys().copied().collect::<Vec<_>>();
        let mut p = TerrainStripParams {
            path: vec![[-1., 0.], [1., 0.]],
            width: 10.,
            thickness: None,
            vertical_offset: 0.,
            miter_limit: 4.,
        };
        assert!(plan(&m, &f, &p).is_err());
        p.width = 0.5;
        p.path.push([-1., 0.]);
        assert!(plan(&m, &f, &p).is_err());
    }
}
