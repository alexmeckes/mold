//! Sampled star-shaped root buttresses joined to one circular trunk collar.
use super::*;
use std::f64::consts::{PI, TAU};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RootFlareLobe {
    pub angle: f64,
    pub reach: f64,
    /// Angular half-width, in radians, of a compact cosine-squared lobe.
    pub angular_width: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RootFlareParams {
    pub origin: [f64; 3],
    pub height: f64,
    pub trunk_radius: f64,
    pub base_radius: f64,
    pub rotation: f64,
    pub radial_segments: u32,
    pub height_segments: u32,
    pub lobes: Vec<RootFlareLobe>,
    pub cap_top: bool,
    pub material: u32,
}

fn base_radius(p: &RootFlareParams, theta: f64) -> f64 {
    p.base_radius
        + p.lobes
            .iter()
            .map(|l| {
                let delta = (theta - l.angle.rem_euclid(TAU) + PI).rem_euclid(TAU) - PI;
                if delta.abs() < l.angular_width {
                    l.reach * (delta * PI / (2. * l.angular_width)).cos().powi(2)
                } else {
                    0.
                }
            })
            .sum::<f64>()
}

pub(crate) fn plan(source: &PolyMesh, p: &RootFlareParams) -> Result<OperationPlan, ModelError> {
    if p.origin
        .iter()
        .chain([&p.height, &p.trunk_radius, &p.base_radius, &p.rotation])
        .any(|v| !v.is_finite())
        || p.height <= 0.
        || p.trunk_radius <= 0.
        || p.base_radius < p.trunk_radius
        || !(8..=128).contains(&p.radial_segments)
        || !(1..=16).contains(&p.height_segments)
        || p.lobes.len() > 16
    {
        return Err(invalid(
            "root flare requires finite controls, positive height/trunk radius, base radius >= trunk radius, 8..128 radial and 1..16 height segments, at most 16 lobes",
        ));
    }
    let n = p.radial_segments as usize;
    let rows = p.height_segments as usize;
    for l in &p.lobes {
        if ![l.angle, l.reach, l.angular_width]
            .iter()
            .all(|v| v.is_finite())
            || l.reach <= 0.
            || l.angular_width < TAU / n as f64
            || l.angular_width > PI
        {
            return Err(invalid(
                "root flare lobes require positive finite reach and angular half-width between one sample interval and pi",
            ));
        }
    }
    let radii = (0..n)
        .map(|i| base_radius(p, TAU * i as f64 / n as f64))
        .collect::<Vec<_>>();
    let mut mesh = source.clone();
    let mut represented = BTreeSet::new();
    let mut vertex = |q: [f64; 3]| -> Result<VertexId, ModelError> {
        let q = q.map(|v| v as f32);
        if q.iter().any(|v| !v.is_finite())
            || !represented.insert(q.map(|v| if v == 0. { 0 } else { v.to_bits() }))
        {
            return Err(unsupported(
                "root flare positions collapse or overflow at represented boundary",
            ));
        }
        add_vertex(&mut mesh, q)
    };
    let mut rings = Vec::new();
    for j in 0..=rows {
        let t = j as f64 / rows as f64;
        let mut ring = Vec::new();
        for (i, &base) in radii.iter().enumerate() {
            let theta = p.rotation.rem_euclid(TAU) + TAU * i as f64 / n as f64;
            let r = if j == rows {
                p.trunk_radius
            } else {
                p.trunk_radius + (base - p.trunk_radius) * (1. - t).powi(2)
            };
            ring.push(vertex([
                p.origin[0] + r * theta.cos(),
                p.origin[1] + r * theta.sin(),
                p.origin[2] + p.height * t,
            ])?);
        }
        rings.push(ring);
    }
    let bottom = vertex(p.origin)?;
    let top = if p.cap_top {
        Some(vertex([p.origin[0], p.origin[1], p.origin[2] + p.height])?)
    } else {
        None
    };
    let mut roles: BTreeMap<String, Vec<FaceId>> = ["faces", "sides", "bottom", "top", "collar"]
        .into_iter()
        .map(|r| (r.into(), Vec::new()))
        .collect();
    let mut face =
        |v: Vec<VertexId>, uv: Vec<[f32; 2]>, role: &str, collar: bool| -> Result<(), ModelError> {
            let id = add_face(&mut mesh, v, uv, p.material)?;
            roles.get_mut("faces").unwrap().push(id);
            roles.get_mut(role).unwrap().push(id);
            if collar {
                roles.get_mut("collar").unwrap().push(id);
            }
            Ok(())
        };
    for j in 0..rows {
        for i in 0..n {
            let next = (i + 1) % n;
            let a = [i as f32 / n as f32, j as f32 / rows as f32];
            let b = [(i + 1) as f32 / n as f32, a[1]];
            let c = [b[0], (j + 1) as f32 / rows as f32];
            let d = [a[0], c[1]];
            face(
                vec![rings[j][i], rings[j][next], rings[j + 1][next]],
                vec![a, b, c],
                "sides",
                j + 1 == rows,
            )?;
            face(
                vec![rings[j][i], rings[j + 1][next], rings[j + 1][i]],
                vec![a, c, d],
                "sides",
                j + 1 == rows,
            )?;
        }
    }
    for i in 0..n {
        let next = (i + 1) % n;
        let uv = |k: usize, r: f64| {
            let t = p.rotation.rem_euclid(TAU) + TAU * k as f64 / n as f64;
            [(r * t.cos()) as f32, (r * t.sin()) as f32]
        };
        face(
            vec![bottom, rings[0][next], rings[0][i]],
            vec![[0., 0.], uv(next, radii[next]), uv(i, radii[i])],
            "bottom",
            false,
        )?;
        if let Some(top) = top {
            face(
                vec![top, rings[rows][i], rings[rows][next]],
                vec![[0., 0.], uv(i, p.trunk_radius), uv(next, p.trunk_radius)],
                "top",
                false,
            )?;
        }
    }
    // Preserve the authored star-shaped surface at ordinary representation:
    // every ring sector must retain positive area about its represented axis,
    // and both side triangles must still face their radial exterior.
    let axis = p.origin.map(|v| v as f32);
    for ring in &rings {
        for i in 0..n {
            let a = mesh.vertices[&ring[i]];
            let b = mesh.vertices[&ring[(i + 1) % n]];
            let cross = (a[0] as f64 - axis[0] as f64) * (b[1] as f64 - axis[1] as f64)
                - (a[1] as f64 - axis[1] as f64) * (b[0] as f64 - axis[0] as f64);
            if cross <= 0. {
                return Err(unsupported(
                    "root flare represented ring sector collapses or reverses",
                ));
            }
        }
    }
    for id in &roles["sides"] {
        let f = &mesh.faces[id];
        let q = f
            .vertices
            .iter()
            .map(|id| mesh.vertices[id].map(f64::from))
            .collect::<Vec<_>>();
        let normal = cross(
            std::array::from_fn(|k| q[1][k] - q[0][k]),
            std::array::from_fn(|k| q[2][k] - q[0][k]),
        );
        let radial = [
            (q[0][0] + q[1][0] + q[2][0]) / 3. - axis[0] as f64,
            (q[0][1] + q[1][1] + q[2][1]) / 3. - axis[1] as f64,
            0.,
        ];
        if dot(normal, radial) <= 0. {
            return Err(unsupported(
                "root flare represented side collapses or reverses",
            ));
        }
    }
    rebuild_edges(&mut mesh)?;
    let mut seams = BTreeSet::new();
    for j in 0..rows {
        seams.insert(key([rings[j][0], rings[j + 1][0]]));
    }
    for i in 0..n {
        seams.insert(key([rings[0][i], rings[0][(i + 1) % n]]));
        if p.cap_top {
            seams.insert(key([rings[rows][i], rings[rows][(i + 1) % n]]));
        }
    }
    for edge in mesh.edges.values_mut() {
        if seams.contains(&key(edge.vertices)) {
            edge.seam = true;
        }
    }
    let pairs = (0..n)
        .map(|i| key([rings[rows][i], rings[rows][(i + 1) % n]]))
        .collect();
    let mut out = detail_plan::finish(source, mesh, roles, BTreeMap::new())?;
    boundary_extrude::install_edge_role(&mut out, "collar", &pairs);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn params() -> RootFlareParams {
        RootFlareParams {
            origin: [0., 0., 0.],
            height: 2.,
            trunk_radius: 0.5,
            base_radius: 1.,
            rotation: 0.,
            radial_segments: 16,
            height_segments: 4,
            lobes: vec![RootFlareLobe {
                angle: 0.,
                reach: 1.,
                angular_width: PI / 4.,
            }],
            cap_top: true,
            material: 5,
        }
    }
    fn volume(m: &PolyMesh) -> f64 {
        m.faces
            .values()
            .map(|f| {
                let a = m.vertices[&f.vertices[0]].map(f64::from);
                (1..f.vertices.len() - 1)
                    .map(|i| {
                        dot(
                            a,
                            cross(
                                m.vertices[&f.vertices[i]].map(f64::from),
                                m.vertices[&f.vertices[i + 1]].map(f64::from),
                            ),
                        ) / 6.
                    })
                    .sum::<f64>()
            })
            .sum()
    }
    fn edges(m: &PolyMesh) -> BTreeMap<[VertexId; 2], Vec<[VertexId; 2]>> {
        let mut edges = BTreeMap::<[VertexId; 2], Vec<[VertexId; 2]>>::new();
        for f in m.faces.values() {
            for i in 0..f.vertices.len() {
                let e = [f.vertices[i], f.vertices[(i + 1) % f.vertices.len()]];
                edges.entry(key(e)).or_default().push(e);
            }
        }
        edges
    }
    #[test]
    fn sampled_lobe_area_volume_and_manifold() {
        let p = params();
        let out = plan(&PolyMesh::default(), &p).unwrap();
        let m = &out.topology;
        // Independently known 16-sample cosine-squared lobe: peak 2,
        // neighboring samples 1.5, all other base radii 1.
        let mut base = [1.; 16];
        base[0] = 2.;
        base[1] = 1.5;
        base[15] = 1.5;
        let mut expected = 0.;
        for j in 0..4 {
            let t = j as f64 / 4.;
            let u = (j + 1) as f64 / 4.;
            for i in 0..16 {
                let next = (i + 1) % 16;
                let a = 0.5 + (base[i] - 0.5) * (1. - t).powi(2);
                let b = 0.5 + (base[next] - 0.5) * (1. - t).powi(2);
                let c = 0.5 + (base[i] - 0.5) * (1. - u).powi(2);
                let d = 0.5 + (base[next] - 0.5) * (1. - u).powi(2);
                expected += 0.5 * (TAU / 16.).sin() * (a * b + a * d + c * d) / 6.;
            }
        }
        assert!(
            (volume(m) - expected).abs() < 1e-6,
            "{} {expected}",
            volume(m)
        );
        let area = out.output_roles["bottom"]
            .iter()
            .map(|id| {
                let f = &m.faces[id];
                let a = m.vertices[&f.vertices[1]];
                let b = m.vertices[&f.vertices[2]];
                -(a[0] as f64 * b[1] as f64 - a[1] as f64 * b[0] as f64) / 2.
            })
            .sum::<f64>();
        let expected_area = (0..16)
            .map(|i| base[i] * base[(i + 1) % 16] * (TAU / 16.).sin() / 2.)
            .sum::<f64>();
        assert!((area - expected_area).abs() < 1e-6);
        assert!(
            edges(m)
                .values()
                .all(|e| e.len() == 2 && e[0] == [e[1][1], e[1][0]])
        );
        for id in &out.edge_roles["collar"] {
            for v in out.topology.edges[id].vertices {
                let q = out.topology.vertices[&v];
                assert_eq!(q[2], 2.);
                assert!(((q[0] as f64).hypot(q[1] as f64) - 0.5).abs() < 1e-7);
            }
        }
        assert_eq!(out.edge_roles["collar"].len(), 16);
        assert_eq!(out.output_roles["collar"].len(), 32);
        assert!(
            m.faces
                .values()
                .all(|f| f.vertices.len() == 3 && f.material == 5)
        );
    }
    #[test]
    fn open_collar_and_uv_seam() {
        let mut p = params();
        p.cap_top = false;
        let out = plan(&PolyMesh::default(), &p).unwrap();
        assert!(out.output_roles["top"].is_empty());
        let e = edges(&out.topology);
        assert_eq!(e.values().filter(|e| e.len() == 1).count(), 16);
        assert!(e.values().all(|e| e.len() <= 2));
        assert!(out.output_roles["sides"].iter().any(|id| {
            out.topology.faces[id]
                .corner_uvs
                .iter()
                .any(|uv| uv[0] == 1.)
        }));
    }
    #[test]
    fn rotation_varied_lobes_and_source_preservation() {
        let p = params();
        let source = plan(&PolyMesh::default(), &p).unwrap().topology;
        let mut q = p.clone();
        q.rotation = PI / 2.;
        let rotated = plan(&PolyMesh::default(), &q).unwrap().topology;
        for (id, v) in &source.vertices {
            let w = rotated.vertices[id];
            assert!((w[0] + v[1]).abs() < 1e-6 && (w[1] - v[0]).abs() < 1e-6 && w[2] == v[2]);
        }
        q.origin = [10., 0., 0.];
        q.lobes = vec![
            RootFlareLobe {
                angle: 0.,
                reach: 0.5,
                angular_width: PI / 3.,
            },
            RootFlareLobe {
                angle: PI,
                reach: 0.75,
                angular_width: PI / 2.,
            },
        ];
        let out = plan(&source, &q).unwrap();
        for (id, v) in &source.vertices {
            assert_eq!(out.topology.vertices[id], *v);
        }
        for (id, f) in &source.faces {
            assert_eq!(out.topology.faces[id], *f);
        }
        assert!(volume(&out.topology) > volume(&source));
        q.lobes.clear();
        q.radial_segments = 128;
        q.height_segments = 16;
        let out = plan(&PolyMesh::default(), &q).unwrap();
        assert_eq!(out.edge_roles["collar"].len(), 128);
    }
    #[test]
    fn four_buttress_symmetry() {
        let mut p = params();
        p.lobes = (0..4)
            .map(|i| RootFlareLobe {
                angle: i as f64 * PI / 2.,
                reach: 0.75,
                angular_width: PI / 4.,
            })
            .collect();
        let out = plan(&PolyMesh::default(), &p).unwrap();
        for q in out.topology.vertices.values() {
            assert!(
                out.topology
                    .vertices
                    .values()
                    .any(|r| (r[0] + q[1]).abs() < 1e-6
                        && (r[1] - q[0]).abs() < 1e-6
                        && r[2] == q[2])
            );
        }
    }
    #[test]
    fn rejects_invalid_and_represented_collapse() {
        for i in 0..9 {
            let mut p = params();
            match i {
                0 => p.height = 0.,
                1 => p.base_radius = 0.1,
                2 => p.radial_segments = 7,
                3 => p.height_segments = 17,
                4 => p.lobes[0].angular_width = 0.01,
                5 => p.lobes[0].reach = -1.,
                6 => p.origin = [1e15; 3],
                7 => p.height = 1e-50,
                _ => p.trunk_radius = f64::NAN,
            };
            assert!(plan(&PolyMesh::default(), &p).is_err());
        }
    }
}
