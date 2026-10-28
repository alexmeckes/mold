//! Bounded straight solid stairs with authored level landings.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StairsParams {
    pub origin: [f64; 2],
    pub direction: [f64; 2],
    pub start_elevation: f64,
    pub end_elevation: f64,
    pub width: f64,
    pub riser_count: u32,
    pub tread_depth: f64,
    pub bottom_elevation: f64,
    pub start_landing: f64,
    pub end_landing: f64,
    pub material: u32,
}

pub(crate) fn plan(source: &PolyMesh, p: &StairsParams) -> Result<OperationPlan, ModelError> {
    let values = [
        p.origin[0],
        p.origin[1],
        p.direction[0],
        p.direction[1],
        p.start_elevation,
        p.end_elevation,
        p.width,
        p.tread_depth,
        p.bottom_elevation,
        p.start_landing,
        p.end_landing,
    ];
    if values.iter().any(|v| !v.is_finite())
        || !(1..=29).contains(&p.riser_count)
        || p.width <= 0.
        || p.tread_depth <= 0.
        || p.start_landing <= 0.
        || p.end_landing <= 0.
        || p.end_elevation <= p.start_elevation
        || p.bottom_elevation >= p.start_elevation
    {
        return Err(invalid(
            "stairs require finite controls, 1..29 ascending risers, positive width/tread/landings and bottom below start",
        ));
    }
    let length = p.direction[0].hypot(p.direction[1]);
    if length <= 0. || !length.is_finite() {
        return Err(invalid("stairs direction must be nonzero"));
    }
    let d = p.direction.map(|v| v / length);
    let n = [-d[1], d[0]];
    let count = p.riser_count as usize;
    // Ascending contour: start landing, one tread per riser, then end landing.
    let mut contour = vec![
        (0., p.start_elevation),
        (p.start_landing, p.start_elevation),
    ];
    let mut kinds = vec!["landings"];
    for i in 0..count {
        let x = p.start_landing + i as f64 * p.tread_depth;
        let z = if i + 1 == count {
            p.end_elevation
        } else {
            p.start_elevation
                + (p.end_elevation - p.start_elevation) * (i + 1) as f64 / count as f64
        };
        contour.push((x, z));
        kinds.push("risers");
        contour.push((p.start_landing + (i + 1) as f64 * p.tread_depth, z));
        kinds.push("treads");
    }
    // The final tread and upper landing share the authored end elevation;
    // retain their semantic boundary as a real edge on top and side faces.
    let run = p.start_landing + count as f64 * p.tread_depth;
    contour.push((run + p.end_landing, p.end_elevation));
    kinds.push("landings");
    let mut mesh = source.clone();
    let mut pairs = Vec::new();
    let mut represented = BTreeSet::new();
    for &(x, z) in &contour {
        let mut pair = Vec::new();
        for s in [-0.5, 0.5] {
            let q = [
                p.origin[0] + d[0] * x + n[0] * p.width * s,
                p.origin[1] + d[1] * x + n[1] * p.width * s,
                z,
            ]
            .map(|v| v as f32);
            if q.iter().any(|v| !v.is_finite()) || !represented.insert(q.map(f32::to_bits)) {
                return Err(unsupported(
                    "stairs controls collapse at represented boundary",
                ));
            }
            pair.push(add_vertex(&mut mesh, q)?);
        }
        pairs.push([pair[0], pair[1]]);
    }
    let mut lower = Vec::new();
    for &x in &[0., run + p.end_landing] {
        let mut pair = Vec::new();
        for s in [-0.5, 0.5] {
            let q = [
                p.origin[0] + d[0] * x + n[0] * p.width * s,
                p.origin[1] + d[1] * x + n[1] * p.width * s,
                p.bottom_elevation,
            ]
            .map(|v| v as f32);
            if q.iter().any(|v| !v.is_finite()) || !represented.insert(q.map(f32::to_bits)) {
                return Err(unsupported(
                    "stairs bottom collapses at represented boundary",
                ));
            }
            pair.push(add_vertex(&mut mesh, q)?);
        }
        lower.push([pair[0], pair[1]]);
    }
    let mut roles: BTreeMap<String, Vec<FaceId>> =
        ["faces", "treads", "risers", "sides", "bottom", "landings"]
            .into_iter()
            .map(|s| (s.into(), Vec::new()))
            .collect();
    let mut face = |vertices: Vec<VertexId>, role: &str| -> Result<(), ModelError> {
        let len = vertices.len();
        let id = add_face(&mut mesh, vertices, vec![[0.; 2]; len], p.material)?;
        roles.get_mut(role).unwrap().push(id);
        roles.get_mut("faces").unwrap().push(id);
        Ok(())
    };
    for i in 0..pairs.len() - 1 {
        face(
            vec![pairs[i][0], pairs[i + 1][0], pairs[i + 1][1], pairs[i][1]],
            kinds[i],
        )?;
    }
    face(
        vec![lower[0][0], pairs[0][0], pairs[0][1], lower[0][1]],
        "sides",
    )?;
    let last = pairs.len() - 1;
    face(
        vec![pairs[last][0], lower[1][0], lower[1][1], pairs[last][1]],
        "sides",
    )?;
    face(
        vec![lower[0][1], lower[1][1], lower[1][0], lower[0][0]],
        "bottom",
    )?;
    let mut left = vec![lower[0][0], lower[1][0]];
    left.extend(pairs.iter().rev().map(|v| v[0]));
    face(left, "sides")?;
    let mut right = vec![lower[1][1], lower[0][1]];
    right.extend(pairs.iter().map(|v| v[1]));
    face(right, "sides")?;
    rebuild_edges(&mut mesh)?;
    detail_plan::finish(source, mesh, roles, BTreeMap::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn params() -> StairsParams {
        StairsParams {
            origin: [0., 0.],
            direction: [1., 0.],
            start_elevation: 1.,
            end_elevation: 3.,
            width: 2.,
            riser_count: 4,
            tread_depth: 0.5,
            bottom_elevation: 0.,
            start_landing: 1.,
            end_landing: 1.,
            material: 3,
        }
    }
    #[test]
    fn stair_dimensions_volume_and_closed_orientation() {
        let p = params();
        let out = plan(&PolyMesh::default(), &p).unwrap();
        let m = &out.topology;
        assert_eq!(out.output_roles["risers"].len(), 4);
        assert_eq!(out.output_roles["treads"].len(), 4);
        assert_eq!(out.output_roles["landings"].len(), 2);
        let mut volume = 0.;
        let mut edges = BTreeMap::<[VertexId; 2], Vec<[VertexId; 2]>>::new();
        for f in m.faces.values() {
            let a = m.vertices[&f.vertices[0]].map(f64::from);
            for i in 1..f.vertices.len() - 1 {
                volume += dot(
                    a,
                    cross(
                        m.vertices[&f.vertices[i]].map(f64::from),
                        m.vertices[&f.vertices[i + 1]].map(f64::from),
                    ),
                ) / 6.;
            }
            for i in 0..f.vertices.len() {
                let e = [f.vertices[i], f.vertices[(i + 1) % f.vertices.len()]];
                edges.entry(key(e)).or_default().push(e);
            }
        }
        assert!((volume - 17.).abs() < 1e-10, "{volume}");
        assert!(
            edges
                .values()
                .all(|e| e.len() == 2 && e[0] == [e[1][1], e[1][0]])
        );
        for f in &out.output_roles["risers"] {
            let q = m.faces[f]
                .vertices
                .iter()
                .map(|v| m.vertices[v])
                .collect::<Vec<_>>();
            assert_eq!((q[0][2] - q[1][2]).abs(), 0.5);
        }
        assert!(m.vertices.values().all(|q| q[0] >= 0.
            && q[0] <= 4.
            && q[1].abs() == 1.
            && q[2] >= 0.
            && q[2] <= 3.));
    }
    #[test]
    fn rotated_flights_and_bounded_maximum_count() {
        for direction in [[3., 4.], [-1., 2.]] {
            let mut p = params();
            p.direction = direction;
            let out = plan(&PolyMesh::default(), &p).unwrap();
            assert_eq!(out.output_roles["risers"].len(), 4);
        }
        let mut p = params();
        p.riser_count = 29;
        p.tread_depth = 0.03125;
        let out = plan(&PolyMesh::default(), &p).unwrap();
        assert_eq!(out.output_roles["risers"].len(), 29);
    }
    #[test]
    fn rejects_invalid_dimensions_and_collapsed_risers() {
        let p = params();
        for k in 0..7 {
            let mut q = p.clone();
            match k {
                0 => q.width = 0.,
                1 => q.end_elevation = 1.,
                2 => q.riser_count = 0,
                3 => q.bottom_elevation = 1.,
                4 => q.direction = [0., 0.],
                5 => q.end_elevation = 1. + 1e-12,
                _ => q.riser_count = 30,
            };
            assert!(plan(&PolyMesh::default(), &q).is_err());
        }
    }
}
