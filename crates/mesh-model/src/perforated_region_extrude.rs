//! Local multi-rim curved patch extrusion. Inner cycles are explicit source-edge
//! targets; the selected patch must have one simple projected outer boundary.
use super::*;
use num_rational::BigRational as R;
use num_traits::Zero;

pub use curved_region_extrude::Params;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NamedHole {
    pub name: String,
    pub edges: Vec<EdgeId>,
}
type Incidence = BTreeMap<[VertexId; 2], Vec<(FaceId, VertexId, VertexId)>>;

pub(crate) fn region(
    source: &PolyMesh,
    ids: &[FaceId],
    holes: &[NamedHole],
    direction: [f32; 3],
    operation: &str,
) -> Result<region::Region, ModelError> {
    if !(1..=1024).contains(&ids.len()) {
        return Err(invalid(format!(
            "{operation} requires 1..1024 selected face IDs"
        )));
    }
    if !(1..=16).contains(&holes.len()) {
        return Err(invalid(format!(
            "{operation} requires 1..16 explicitly named inner rims"
        )));
    }
    if holes
        .iter()
        .any(|hole| !(3..=64).contains(&hole.edges.len()))
    {
        return Err(invalid(format!(
            "{operation} named rims require 3..64 edge IDs"
        )));
    }
    let faces = select_faces(source, ids)?;
    if faces.len() > 1024 {
        return Err(unsupported("region exceeds 1024 selected faces"));
    }
    let length = dot(direction.map(f64::from), direction.map(f64::from)).sqrt();
    if !length.is_finite() || length == 0. {
        return Err(invalid(
            "curved region direction must be finite and nonzero",
        ));
    }
    let normal = direction.map(|v| f64::from(v) / length);
    // Use a stable exact represented world-axis chart, not a rounded dot-product
    // projection. Requiring every physical triangle to have this orientation is
    // a conservative graph domain in addition to the authored direction guard.
    let drop = (0..3)
        .max_by(|&a, &b| direction[a].abs().total_cmp(&direction[b].abs()))
        .unwrap();
    let axes = match drop {
        0 => [1, 2],
        1 => [2, 0],
        _ => [0, 1],
    };
    let sign = if direction[drop] > 0. { 1 } else { -1 };
    let project = |v: VertexId| {
        let p = source.vertices[&v];
        axes.map(|k| if p[k] == 0. { 0. } else { p[k] })
    };
    let mut incidence = Incidence::new();
    let mut uv = BTreeMap::new();
    let mut incident = BTreeMap::<VertexId, BTreeSet<FaceId>>::new();
    for &id in &faces {
        let f = &source.faces[&id];
        if !(3..=4).contains(&f.vertices.len()) || !f.hole_starts.is_empty() {
            return Err(unsupported(format!(
                "{operation} requires simple triangle/quad patch faces"
            )));
        }
        for t in face_triangles(source, f)? {
            let q = t.map(|i| source.vertices[&f.vertices[i]]);
            let n = cross(sub(q[1], q[0]), sub(q[2], q[0]));
            if dot(n, normal) <= dot(n, n).sqrt() * 1e-7 {
                return Err(unsupported(
                    "curved region triangles must face the authored direction",
                ));
            }
            let [a, b, c] = t.map(|i| project(f.vertices[i]));
            if mesh_core::orient2d(a, b, c).map_err(|e| invalid(e.to_string()))? != sign {
                return Err(unsupported(format!(
                    "{operation} patch folds or collapses in its dominant-axis projection"
                )));
            }
        }
        for (i, &v) in f.vertices.iter().enumerate() {
            uv.insert(v, f.corner_uvs[i]);
            incident.entry(v).or_default().insert(id);
        }
        for (i, j) in f.boundary_corner_pairs()? {
            let (a, b) = (f.vertices[i], f.vertices[j]);
            incidence.entry(key([a, b])).or_default().push((id, a, b));
        }
    }
    let mut next = BTreeMap::new();
    let mut owners = BTreeMap::new();
    let mut adjacent = BTreeMap::<FaceId, Vec<FaceId>>::new();
    let mut links = BTreeMap::<VertexId, Vec<(FaceId, FaceId)>>::new();
    for (&pair, entries) in &incidence {
        match entries.as_slice() {
            &[(face, a, b)] => {
                if next.insert(a, b).is_some() {
                    return Err(unsupported(format!("{operation} boundary branches")));
                }
                owners.insert(pair, face);
            }
            &[(left, a, b), (right, c, d)] if a == d && b == c => {
                adjacent.entry(left).or_default().push(right);
                adjacent.entry(right).or_default().push(left);
                for v in pair {
                    links.entry(v).or_default().push((left, right));
                }
            }
            _ => {
                return Err(unsupported(format!(
                    "{operation} requires consistently oriented manifold selected edges"
                )));
            }
        }
    }
    if next.values().collect::<BTreeSet<_>>().len() != next.len() {
        return Err(unsupported(format!(
            "{operation} incoming boundary branches"
        )));
    }
    let mut reached = BTreeSet::new();
    let mut pending = vec![*faces.first().unwrap()];
    while let Some(id) = pending.pop() {
        if reached.insert(id) {
            pending.extend(adjacent.get(&id).into_iter().flatten());
        }
    }
    if reached != faces {
        return Err(unsupported(format!(
            "{operation} selected faces must be edge connected"
        )));
    }
    // A selected fan must also be connected; whole-source manifold validation
    // alone does not prove this for a partial patch.
    for (&v, around) in &incident {
        let mut adjacency = BTreeMap::<FaceId, Vec<FaceId>>::new();
        for &(a, b) in links.get(&v).into_iter().flatten() {
            adjacency.entry(a).or_default().push(b);
            adjacency.entry(b).or_default().push(a);
        }
        let mut reached = BTreeSet::new();
        let mut pending = vec![*around.first().unwrap()];
        while let Some(id) = pending.pop() {
            if reached.insert(id) {
                pending.extend(adjacency.get(&id).into_iter().flatten());
            }
        }
        if reached != *around {
            return Err(unsupported(format!(
                "{operation} rejects disconnected selected vertex fans"
            )));
        }
    }
    let mut rings = vec![];
    while let Some((&start, _)) = next.first_key_value() {
        let mut ring = vec![];
        let mut cursor = start;
        loop {
            ring.push(cursor);
            cursor = next
                .remove(&cursor)
                .ok_or_else(|| unsupported(format!("{operation} rim is open or pinched")))?;
            if cursor == start {
                break;
            }
            if ring.len() > 64 {
                return Err(unsupported(format!(
                    "{operation} rims require 3..64 vertices"
                )));
            }
        }
        if !(3..=64).contains(&ring.len()) {
            return Err(unsupported(format!(
                "{operation} rims require 3..64 vertices"
            )));
        }
        rings.push(ring);
    }
    if rings.len() != holes.len() + 1
        || incident.len() as isize - incidence.len() as isize + faces.len() as isize
            != 1 - holes.len() as isize
    {
        return Err(unsupported(format!(
            "{operation} needs exactly one outer rim and every declared inner cycle"
        )));
    }
    let by_pair = source
        .edges
        .iter()
        .map(|(&id, e)| (key(e.vertices), id))
        .collect::<BTreeMap<_, _>>();
    let edge_sets = rings
        .iter()
        .map(|ring| {
            ring.iter()
                .enumerate()
                .map(|(i, &a)| by_pair[&key([a, ring[(i + 1) % ring.len()]])])
                .collect::<BTreeSet<_>>()
        })
        .collect::<Vec<_>>();
    let mut names = BTreeSet::new();
    let mut used = BTreeSet::new();
    let mut ordered = vec![];
    for hole in holes {
        if hole.name.is_empty()
            || hole.name.len() > 64
            || !hole
                .name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
            || !names.insert(hole.name.clone())
        {
            return Err(invalid(format!(
                "{operation} inner names must be unique ASCII alphanumeric/_.- strings of 1..64 bytes"
            )));
        }
        let edges = hole.edges.iter().copied().collect::<BTreeSet<_>>();
        if !(3..=64).contains(&edges.len()) || edges.len() != hole.edges.len() {
            return Err(invalid(format!(
                "{operation} named rims require 3..64 distinct live edges"
            )));
        }
        let index = edge_sets
            .iter()
            .position(|rim| rim == &edges)
            .ok_or_else(|| {
                invalid(format!(
                    "{operation} named target must equal one whole selected boundary cycle"
                ))
            })?;
        if !used.insert(index) {
            return Err(invalid(format!("{operation} named inner rims overlap")));
        }
        ordered.push(rings[index].clone());
    }
    let outer = (0..rings.len()).find(|i| !used.contains(i)).unwrap();
    ordered.insert(0, rings[outer].clone());
    let points = ordered
        .iter()
        .flatten()
        .map(|&v| project(v).map(f64::from))
        .collect::<Vec<_>>();
    let mut offset = 0;
    let ranges = ordered
        .iter()
        .map(|ring| {
            let range = offset..offset + ring.len();
            offset += ring.len();
            range
        })
        .collect::<Vec<_>>();
    check_chart(&points, &ranges, sign, operation)?;
    // Positive local triangle orientation + connected fans + a simple outer and
    // disjoint opposite inner boundaries give degree one in the projected
    // polygon. Overlap or a folded cover would have degree >1; no triangle-pair
    // approximation or tolerance-based projection is needed.
    Ok(region::Region {
        faces,
        rings: ordered,
        owners,
        uv,
        normal,
        hole_names: holes.iter().map(|h| h.name.clone()).collect(),
    })
}

fn check_chart(
    points: &[[f64; 2]],
    ranges: &[std::ops::Range<usize>],
    sign: i8,
    operation: &str,
) -> Result<(), ModelError> {
    precise::profile_triangulation::check(points, ranges)?;
    let mut area = R::zero();
    let outer = &points[ranges[0].clone()];
    for (a, b) in outer
        .iter()
        .zip(outer.iter().cycle().skip(1))
        .take(outer.len())
    {
        area += R::from_float(a[0]).unwrap() * R::from_float(b[1]).unwrap()
            - R::from_float(a[1]).unwrap() * R::from_float(b[0]).unwrap();
    }
    if (area > R::zero()) != (sign > 0) {
        return Err(invalid(format!(
            "{operation} named inner target selects the outer boundary"
        )));
    }
    Ok(())
}

// The triangle must retain a well-resolved orientation from intended f64 to
// published f32. Contacts are then checked on BOTH surfaces using the same
// immutable physical triangles, including protected ordinary polygon holes.
pub(crate) fn audit(
    mesh: &PolyMesh,
    positions: &BTreeMap<VertexId, [f64; 3]>,
    affected: &BTreeSet<FaceId>,
) -> Result<(), ModelError> {
    let bounded = |x: &R| {
        if x.numer().bits() > 4096 || x.denom().bits() > 4096 {
            Err(unsupported(
                "perforated extrusion physical-normal proof exceeds 4096-bit bound",
            ))
        } else {
            Ok(())
        }
    };
    let mut ideal = precise::PreciseMeshV1::from(mesh);
    for (&id, &p) in positions {
        if !ideal.vertices.contains_key(&id)
            || p.iter()
                .any(|x| !x.is_finite() || x.abs() > f64::from(f32::MAX))
        {
            return Err(invalid(
                "perforated extrusion intended positions require live vertices and finite model-domain coordinates",
            ));
        }
        ideal.vertices.insert(id, p);
    }
    let rational = |x: f64| R::from_float(x).expect("finite bounded extrusion target");
    let normal = |points: [[f64; 3]; 3]| {
        let p = points.map(|p| p.map(rational));
        let a = std::array::from_fn::<_, 3, _>(|k| &p[1][k] - &p[0][k]);
        let b = std::array::from_fn::<_, 3, _>(|k| &p[2][k] - &p[0][k]);
        [
            &a[1] * &b[2] - &a[2] * &b[1],
            &a[2] * &b[0] - &a[0] * &b[2],
            &a[0] * &b[1] - &a[1] * &b[0],
        ]
    };
    for id in affected {
        let f = &mesh.faces[id];
        if f.quad_diagonal.is_some() {
            precise::face_indices(&ideal, f)?;
        }
        for t in face_triangles(mesh, f)? {
            let vertices = t.map(|i| f.vertices[i]);
            let intended = vertices.map(|v| {
                positions
                    .get(&v)
                    .copied()
                    .unwrap_or_else(|| mesh.vertices[&v].map(f64::from))
            });
            if intended
                .iter()
                .flatten()
                .any(|x| !x.is_finite() || x.abs() > f64::from(f32::MAX))
            {
                return Err(unsupported(
                    "perforated extrusion intended triangle exceeds finite model domain",
                ));
            }
            let a = normal(intended);
            let b = normal(vertices.map(|v| mesh.vertices[&v].map(f64::from)));
            let d = (0..3).map(|k| &a[k] * &b[k]).sum::<R>();
            let aa = a.iter().map(|x| x * x).sum::<R>();
            let bb = b.iter().map(|x| x * x).sum::<R>();
            for value in a.iter().chain(&b).chain([&d, &aa, &bb]) {
                bounded(value)?;
            }
            let left = &d * &d * R::from_integer(16.into());
            let right = aa * bb;
            bounded(&left)?;
            bounded(&right)?;
            if d <= R::zero() || left <= right {
                return Err(unsupported(
                    "perforated extrusion physical triangle collapses, flips or loses intended-facing cosine 0.25",
                ));
            }
        }
    }
    spatial::reject_intersections_with_positions(mesh, positions)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_projected_chart_rejects_tangency_nested_holes_and_crossings() {
        let square = |a: f64, b: f64, c: f64, d: f64| vec![[a, b], [a, d], [c, d], [c, b]];
        let outer = vec![[-4., -4.], [4., -4.], [4., 4.], [-4., 4.]];
        let first = square(-2., -1., -1., 1.);
        let second = square(1., -1., 2., 1.);
        let points = outer
            .iter()
            .chain(&first)
            .chain(&second)
            .copied()
            .collect::<Vec<_>>();
        check_chart(&points, &[0..4, 4..8, 8..12], 1, "perforated extrusion").unwrap();
        for hole in [
            square(-4., -1., -1., 1.),
            square(-1.75, -0.5, -1.25, 0.5),
            square(-2.5, -0.5, -1.5, 0.5),
        ] {
            let points = outer
                .iter()
                .chain(&first)
                .chain(&hole)
                .copied()
                .collect::<Vec<_>>();
            assert!(check_chart(&points, &[0..4, 4..8, 8..12], 1, "perforated extrusion").is_err());
        }
    }
    fn parallel_triangles(gap: f32) -> (PolyMesh, [FaceId; 2], [Vec<VertexId>; 2]) {
        let mut mesh = PolyMesh::default();
        let mut faces = vec![];
        let mut rings = vec![];
        for z in [0., gap] {
            let ring = [[0., 0., z], [1., 0., z], [0., 1., z]]
                .map(|p| add_vertex(&mut mesh, p).unwrap())
                .to_vec();
            faces.push(add_face(&mut mesh, ring.clone(), vec![[0., 0.]; 3], 0).unwrap());
            rings.push(ring);
        }
        rebuild_edges(&mut mesh).unwrap();
        (mesh, faces.try_into().unwrap(), rings.try_into().unwrap())
    }
    #[test]
    fn intended_contact_cannot_be_hidden_by_a_published_gap_or_an_affected_filter() {
        let (mesh, faces, rings) = parallel_triangles(1. / 1024.);
        validate(&mesh).unwrap();
        let positions = rings[0]
            .iter()
            .map(|&v| {
                let mut p = mesh.vertices[&v].map(f64::from);
                p[2] = 1. / 1024.;
                (v, p)
            })
            .collect();
        // One affected triangle touching a protected one, and two affected
        // triangles touching each other, must both reach the full exact audit.
        for affected in [BTreeSet::from([faces[0]]), BTreeSet::from(faces)] {
            assert!(matches!(
                audit(&mesh, &positions, &affected),
                Err(ModelError::Intersection { .. })
            ));
        }
        let mut actual = mesh.clone();
        for v in &rings[0] {
            actual.vertices.get_mut(v).unwrap()[2] = 1. / 1024.;
        }
        let intended = rings[0]
            .iter()
            .map(|&v| (v, mesh.vertices[&v].map(f64::from)))
            .collect();
        audit(&actual, &intended, &BTreeSet::from([faces[0]])).unwrap();
        assert!(validate(&actual).is_err()); // Published audit is independent.
    }
    #[test]
    fn intended_collapse_and_flip_are_not_accepted_by_clear_contact_geometry() {
        let (mesh, faces, rings) = parallel_triangles(1.);
        let mut positions = BTreeMap::new();
        positions.insert(rings[0][2], mesh.vertices[&rings[0][0]].map(f64::from));
        assert!(audit(&mesh, &positions, &BTreeSet::from([faces[0]])).is_err());
        positions.insert(rings[0][2], [0., -1., 0.]);
        assert!(audit(&mesh, &positions, &BTreeSet::from([faces[0]])).is_err());
    }
}
