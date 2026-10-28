//! Exact terrain-cut retaining-wall solids on bounded mitered centerlines.
use super::*;
use crate::terrain_footprint::triangles;
use crate::terrain_strip::{
    Rational, RationalPoint, exact_polygons, rational_area, rational_height,
};
use num_traits::{ToPrimitive, Zero};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RetainingWallTopMode {
    Sloped,
    Stepped,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RetainingWallParams {
    pub path: Vec<[f64; 2]>,
    pub thickness: f64,
    /// Sloped: one elevation per path vertex. Stepped: one per segment.
    pub top_elevations: Vec<f64>,
    pub top_mode: RetainingWallTopMode,
    pub vertical_offset: f64,
    pub material: u32,
}

type SkinEdge = (VertexId, VertexId, VertexId, VertexId);
fn plane(q: [[f64; 2]; 3], z: [f64; 3]) -> Result<[Rational; 3], ModelError> {
    let q = q.map(|p| p.map(|v| Rational::from_float(v).unwrap()));
    let z = z.map(|v| Rational::from_float(v).unwrap());
    let a = [&q[1][0] - &q[0][0], &q[1][1] - &q[0][1]];
    let b = [&q[2][0] - &q[0][0], &q[2][1] - &q[0][1]];
    let det = &a[0] * &b[1] - &a[1] * &b[0];
    if det <= Rational::zero() {
        return Err(unsupported("wall strip folds or degenerates at a turn"));
    }
    let dx = ((&z[1] - &z[0]) * &b[1] - (&z[2] - &z[0]) * &a[1]) / &det;
    let dy = (&a[0] * (&z[2] - &z[0]) - &b[0] * (&z[1] - &z[0])) / det;
    Ok([&z[0] - &dx * &q[0][0] - &dy * &q[0][1], dx, dy])
}

pub(crate) fn plan(
    source: &PolyMesh,
    faces: &[FaceId],
    p: &RetainingWallParams,
) -> Result<OperationPlan, ModelError> {
    let n = p.path.len();
    if !(2..=32).contains(&n)
        || p.path
            .iter()
            .flatten()
            .chain(p.top_elevations.iter())
            .any(|v| !v.is_finite())
        || !p.thickness.is_finite()
        || p.thickness <= 0.
        || !p.vertical_offset.is_finite()
        || p.top_elevations.len()
            != match p.top_mode {
                RetainingWallTopMode::Sloped => n,
                RetainingWallTopMode::Stepped => n - 1,
            }
    {
        return Err(invalid(
            "wall requires 2..32 finite path points, positive thickness and one top per station (sloped) or segment (stepped)",
        ));
    }
    let mut normals = Vec::new();
    for w in p.path.windows(2) {
        let d = [w[1][0] - w[0][0], w[1][1] - w[0][1]];
        let l = d[0].hypot(d[1]);
        if l <= 0. || !l.is_finite() {
            return Err(invalid("wall path contains a zero or nonfinite segment"));
        }
        normals.push([-d[1] / l, d[0] / l]);
    }
    let mut left = Vec::new();
    let mut right = Vec::new();
    for i in 0..n {
        let v = if i == 0 {
            normals[0]
        } else if i == n - 1 {
            normals[n - 2]
        } else {
            let a = normals[i - 1];
            let b = normals[i];
            let den = 1. + a[0] * b[0] + a[1] * b[1];
            if den <= 0. {
                return Err(unsupported("wall path reverses direction"));
            }
            [(a[0] + b[0]) / den, (a[1] + b[1]) / den]
        };
        if v[0].hypot(v[1]) > 10. {
            return Err(unsupported("wall miter exceeds ten half-widths"));
        }
        left.push(std::array::from_fn(|k| {
            p.path[i][k] + v[k] * p.thickness / 2.
        }));
        right.push(std::array::from_fn(|k| {
            p.path[i][k] - v[k] * p.thickness / 2.
        }));
    }
    if left.iter().chain(&right).flatten().any(|v| !v.is_finite()) {
        return Err(unsupported("wall footprint exceeds finite coordinates"));
    }
    // Remove exactly collinear station corners only for the simple-footprint audit.
    let mut boundary = right.clone();
    boundary.extend(left.iter().rev().copied());
    loop {
        let i = (0..boundary.len()).find(|&i| {
            terrain_strip::orient(
                boundary[(i + boundary.len() - 1) % boundary.len()],
                boundary[i],
                boundary[(i + 1) % boundary.len()],
            ) == 0
        });
        if let Some(i) = i {
            boundary.remove(i);
            if boundary.len() < 3 {
                return Err(unsupported("wall footprint degenerates"));
            }
        } else {
            break;
        }
    }
    terrain_footprint::polygon_triangles(&boundary, 64)?;
    let (_, ts) = triangles(source, faces)?;
    let offset = Rational::from_float(p.vertical_offset).unwrap();
    let mut mesh = source.clone();
    let mut low = BTreeMap::<RationalPoint, (VertexId, Rational)>::new();
    let mut high = BTreeMap::<(RationalPoint, Rational), VertexId>::new();
    let mut represented = BTreeMap::<[u32; 3], (RationalPoint, Rational)>::new();
    let mut columns = BTreeMap::<VertexId, Vec<VertexId>>::new();
    let mut edges = BTreeMap::<[VertexId; 2], Vec<SkinEdge>>::new();
    let mut top = Vec::new();
    let mut bottom = Vec::new();
    for i in 0..n - 1 {
        let q = [right[i], right[i + 1], left[i + 1], left[i]];
        let z = match p.top_mode {
            RetainingWallTopMode::Sloped => [
                p.top_elevations[i],
                p.top_elevations[i + 1],
                p.top_elevations[i + 1],
                p.top_elevations[i],
            ],
            RetainingWallTopMode::Stepped => [p.top_elevations[i]; 4],
        };
        for indices in [[0, 1, 2], [0, 2, 3]] {
            let triangle = indices.map(|k| q[k]);
            let plane = plane(triangle, indices.map(|k| z[k]))?;
            let cuts = exact_polygons(&triangle, &ts).ok_or_else(|| {
                unsupported("wall footprint is not fully covered by selected terrain")
            })?;
            for (parent, mut poly) in cuts {
                if poly.len() < 3 || rational_area(&poly).to_f64().is_none_or(|a| a <= 1e-12) {
                    return Err(unsupported("wall terrain cut creates a grazing fragment"));
                }
                let count = poly.len();
                let center = std::array::from_fn(|k| {
                    poly.iter().map(|v| v[k].clone()).sum::<Rational>()
                        / Rational::from_integer(count.into())
                });
                poly.push(center);
                let mut pair = Vec::new();
                for xy in &poly {
                    let terrain = rational_height(xy, ts[parent]);
                    let upper = &plane[0] + &plane[1] * &xy[0] + &plane[2] * &xy[1];
                    if upper <= terrain {
                        return Err(unsupported(
                            "wall top must remain strictly above terrain everywhere",
                        ));
                    }
                    let mut vertex = |height: &Rational| -> Result<VertexId, ModelError> {
                        let actual = height + &offset;
                        let xyz = [
                            xy[0].to_f64().unwrap(),
                            xy[1].to_f64().unwrap(),
                            actual.to_f64().unwrap(),
                        ]
                        .map(|v| v as f32);
                        if xyz.iter().any(|v| !v.is_finite()) {
                            return Err(unsupported("wall coordinates are not representable"));
                        }
                        let identity = (xy.clone(), actual);
                        let key = xyz.map(f32::to_bits);
                        if represented.get(&key).is_some_and(|old| old != &identity) {
                            return Err(unsupported(
                                "distinct wall controls collapse at represented boundary",
                            ));
                        }
                        represented.insert(key, identity);
                        add_vertex(&mut mesh, xyz)
                    };
                    let b = if let Some((id, old)) = low.get(xy) {
                        if old != &terrain {
                            return Err(unsupported(
                                "wall terrain has inconsistent shared heights",
                            ));
                        }
                        *id
                    } else {
                        let id = vertex(&terrain)?;
                        low.insert(xy.clone(), (id, terrain.clone()));
                        columns.insert(id, vec![id]);
                        id
                    };
                    let a = if let Some(id) = high.get(&(xy.clone(), upper.clone())) {
                        *id
                    } else {
                        let id = vertex(&upper)?;
                        high.insert((xy.clone(), upper), id);
                        columns.get_mut(&b).unwrap().push(id);
                        id
                    };
                    if mesh.vertices[&a][2] <= mesh.vertices[&b][2] {
                        return Err(unsupported("wall height collapses at represented boundary"));
                    }
                    pair.push((a, b));
                }
                for k in 0..count {
                    let j = (k + 1) % count;
                    top.push(add_face(
                        &mut mesh,
                        vec![pair[count].0, pair[k].0, pair[j].0],
                        vec![[0.; 2]; 3],
                        p.material,
                    )?);
                    bottom.push(add_face(
                        &mut mesh,
                        vec![pair[count].1, pair[j].1, pair[k].1],
                        vec![[0.; 2]; 3],
                        p.material,
                    )?);
                    edges
                        .entry(key([pair[k].1, pair[j].1]))
                        .or_default()
                        .push((pair[k].1, pair[j].1, pair[k].0, pair[j].0));
                }
                if top.len() > 16384 {
                    return Err(unsupported("wall exceeds 16384 skin triangles"));
                }
            }
        }
    }
    // The shared bottom supplies one connected projected disk even when the
    // authored top has steps. Reverse only an audit copy to get upward winding.
    let mut audit = mesh.clone();
    for id in &bottom {
        audit.faces.get_mut(id).unwrap().vertices.reverse();
    }
    terrain_strip::audit_top_disk(&audit, &bottom)?;
    let mut side_loops = Vec::new();
    for es in edges.values() {
        match *es.as_slice() {
            [(a, b, u, v)] => side_loops.push((vec![v, u, a, b], vec![b, a, a, b])),
            [(a, b, u, v), (c, d, w, x)] => {
                if a != d || b != c {
                    return Err(unsupported(
                        "wall footprint overlaps or has inconsistent orientation",
                    ));
                }
                if u == x && v == w {
                    continue;
                }
                let du = mesh.vertices[&u][2] - mesh.vertices[&x][2];
                let dv = mesh.vertices[&v][2] - mesh.vertices[&w][2];
                if du * dv <= 0. {
                    return Err(unsupported(
                        "wall top skins cross or partially collapse at a step",
                    ));
                }
                if du > 0. {
                    side_loops.push((vec![v, u, x, w], vec![b, a, a, b]));
                } else {
                    side_loops.push((vec![x, w, v, u], vec![a, b, b, a]));
                }
            }
            _ => return Err(unsupported("wall footprint has nonmanifold terrain cuts")),
        }
    }
    let mut sides = Vec::new();
    for (ring, cols) in side_loops {
        let mut expanded = Vec::new();
        for i in 0..ring.len() {
            let a = ring[i];
            let b = ring[(i + 1) % ring.len()];
            expanded.push(a);
            if cols[i] == cols[(i + 1) % ring.len()] {
                let za = mesh.vertices[&a][2];
                let zb = mesh.vertices[&b][2];
                let mut mid = columns[&cols[i]]
                    .iter()
                    .copied()
                    .filter(|v| {
                        let z = mesh.vertices[v][2];
                        z > za.min(zb) && z < za.max(zb)
                    })
                    .collect::<Vec<_>>();
                mid.sort_by(|a, b| mesh.vertices[a][2].total_cmp(&mesh.vertices[b][2]));
                if za > zb {
                    mid.reverse();
                }
                expanded.extend(mid);
            }
        }
        let len = expanded.len();
        sides.push(add_face(
            &mut mesh,
            expanded,
            vec![[0.; 2]; len],
            p.material,
        )?);
    }
    if top.len() + bottom.len() + sides.len() > 32768 {
        return Err(unsupported("wall exceeds 32768 generated faces"));
    }
    rebuild_edges(&mut mesh)?;
    let all = top.iter().chain(&bottom).chain(&sides).copied().collect();
    detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([
            ("faces".into(), all),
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
    fn fixture() -> (PolyMesh, Vec<FaceId>) {
        let mut m = PolyMesh::default();
        let rows =
            [-4., 0., 4.].map(|x| [-4., 4.].map(|y| add_vertex(&mut m, [x, y, 0.25 * x]).unwrap()));
        for i in 0..2 {
            let [a, b] = rows[i];
            let [c, d] = rows[i + 1];
            for v in [vec![a, c, d], vec![a, d, b]] {
                add_face(&mut m, v, vec![[0.; 2]; 3], 1).unwrap();
            }
        }
        rebuild_edges(&mut m).unwrap();
        let f = m.faces.keys().copied().collect();
        (m, f)
    }
    fn params() -> RetainingWallParams {
        RetainingWallParams {
            path: vec![[-2., 0.], [0., 0.], [2., 0.]],
            thickness: 0.5,
            top_elevations: vec![2., 3.],
            top_mode: RetainingWallTopMode::Stepped,
            vertical_offset: 5.,
            material: 4,
        }
    }
    fn check(m: &PolyMesh, faces: &[FaceId]) -> f64 {
        let mut edges = BTreeMap::<[VertexId; 2], Vec<[VertexId; 2]>>::new();
        let mut volume = 0.;
        for id in faces {
            let v = &m.faces[id].vertices;
            let a = m.vertices[&v[0]].map(f64::from);
            for i in 1..v.len() - 1 {
                volume += dot(
                    a,
                    cross(
                        m.vertices[&v[i]].map(f64::from),
                        m.vertices[&v[i + 1]].map(f64::from),
                    ),
                ) / 6.;
            }
            for i in 0..v.len() {
                let e = [v[i], v[(i + 1) % v.len()]];
                edges.entry(key(e)).or_default().push(e);
            }
        }
        assert!(
            edges
                .values()
                .all(|es| es.len() == 2 && es[0] == [es[1][1], es[1][0]])
        );
        volume
    }
    #[test]
    fn stepped_wall_exact_bottom_closed_and_volume() {
        let (m, f) = fixture();
        let out = plan(&m, &f, &params()).unwrap();
        assert!((check(&out.topology, &out.output_roles["faces"]) - 5.).abs() < 1e-6);
        for id in &out.output_roles["bottom"] {
            for v in &out.topology.faces[id].vertices {
                let q = out.topology.vertices[v];
                assert_eq!(q[2], 5. + 0.25 * q[0]);
                assert!(q[1].abs() <= 0.25);
            }
        }
        for (id, q) in &m.vertices {
            assert_eq!(out.topology.vertices[id], *q);
        }
        for (id, q) in &m.faces {
            assert_eq!(out.topology.faces[id], *q);
        }
    }
    #[test]
    fn sloped_top_and_turns() {
        let (m, f) = fixture();
        let mut p = params();
        p.top_mode = RetainingWallTopMode::Sloped;
        p.top_elevations = vec![2., 2.5, 3.];
        let out = plan(&m, &f, &p).unwrap();
        assert!((check(&out.topology, &out.output_roles["faces"]) - 5.).abs() < 1e-6);
        for id in &out.output_roles["top"] {
            for v in &out.topology.faces[id].vertices {
                let q = out.topology.vertices[v];
                assert_eq!(q[2], 7.5 + q[0] * 0.25);
            }
        }
        p.path = vec![[-2., -1.], [0., -1.], [1., 1.]];
        let out = plan(&m, &f, &p).unwrap();
        assert!(check(&out.topology, &out.output_roles["faces"]) > 0.);
    }
    #[test]
    fn reversed_steps_close_both_sides_of_low_segment() {
        let (m, f) = fixture();
        let mut p = params();
        p.path = vec![[-3., 0.], [-1., 0.], [1., 0.], [3., 0.]];
        p.top_elevations = vec![3., 2., 3.];
        let out = plan(&m, &f, &p).unwrap();
        assert!((check(&out.topology, &out.output_roles["faces"]) - 8.).abs() < 1e-6);
    }
    #[test]
    fn wall_rejections() {
        let (m, f) = fixture();
        let p = params();
        for i in 0..7 {
            let mut q = p.clone();
            match i {
                0 => q.thickness = 0.,
                1 => q.path[1] = q.path[0],
                2 => q.top_elevations = vec![0., 0.],
                3 => q.path[2] = [-3., 0.],
                4 => q.path[2] = [9., 0.],
                5 => q.top_elevations.pop().map(|_| ()).unwrap(),
                _ => q.vertical_offset = f64::INFINITY,
            };
            assert!(plan(&m, &f, &q).is_err(), "case {i}");
        }
    }
}
