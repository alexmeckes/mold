use mesh_model::{
    game::{GameOperation, Surface},
    *,
};
use std::collections::{BTreeMap, BTreeSet};

fn operation(
    diameter: f32,
    rise: f32,
    segments: u32,
    rings: u32,
    capped: bool,
    origin: [f32; 3],
) -> Operation {
    Operation::Game(GameOperation::Create {
        surface: Surface::SphericalCap {
            rim_diameter: f64::from(diameter),
            rise: f64::from(rise),
            segments,
            rings,
            capped,
        },
        origin,
        material: 7,
    })
}

#[test]
fn cap_has_independent_sphere_metric_exact_apex_and_oriented_boundary() {
    for (segments, rings) in [(3, 1), (7, 3), (16, 8), (64, 32)] {
        for rise in [0.05f32, 0.5, 2.] {
            for capped in [false, true] {
                let origin = [0.25, -0.5, 0.];
                let p = plan(
                    &PolyMesh::default(),
                    &operation(4., rise, segments, rings, capped, origin),
                )
                .unwrap();
                let m = evaluate_reference(&p).unwrap();
                validate(&m).unwrap();
                let s = segments as usize;
                let r = rings as usize;
                assert_eq!(m.vertices.len(), s * r + 1);
                assert_eq!(p.output_roles["dome"].len(), s * r);
                assert_eq!(p.output_roles["faces"].len(), m.faces.len());
                assert_eq!(p.vertex_roles["rim"].len(), s);
                assert_eq!(p.edge_roles["rim"].len(), s);
                assert_eq!(p.vertex_roles["apex"].len(), 1);
                assert_eq!(
                    m.vertices[&p.vertex_roles["apex"][0]],
                    [origin[0], origin[1], origin[2] + rise]
                );
                let rim: BTreeSet<_> = p.vertex_roles["rim"].iter().copied().collect();
                let h = f64::from(rise);
                let radius = (4. + h * h) / (2. * h);
                // The sphere center follows from the sagitta and rim radius, independently
                // of the constructor's parameterization or ring spacing.
                let center_z = h - radius;
                for (&id, q) in &m.vertices {
                    let [x, y, z] = std::array::from_fn(|k| f64::from(q[k]) - f64::from(origin[k]));
                    let residual = x * x + y * y + (z - center_z).powi(2) - radius * radius;
                    assert!(residual.abs() < 2e-5, "sphere residual {residual}");
                    assert!(z >= -1e-7 && z <= h + 1e-7);
                    if rim.contains(&id) {
                        assert_eq!(q[2], origin[2]);
                        assert!((x * x + y * y - 4.).abs() < 2e-6);
                    }
                }
                let mut incidence: BTreeMap<[VertexId; 2], Vec<bool>> = BTreeMap::new();
                let mut dome_uvs = BTreeMap::new();
                for (&id, face) in &m.faces {
                    assert_eq!(face.material, 7);
                    assert_eq!(face.corner_uvs.len(), face.vertices.len());
                    assert!(
                        face.corner_uvs
                            .iter()
                            .flatten()
                            .all(|v| v.is_finite() && (0.0..=1.0).contains(v))
                    );
                    let mut normal = [0f64; 3];
                    let mut center = [0f64; 3];
                    for i in 0..face.vertices.len() {
                        let a = m.vertices[&face.vertices[i]].map(f64::from);
                        let b = m.vertices[&face.vertices[(i + 1) % face.vertices.len()]]
                            .map(f64::from);
                        for k in 0..3 {
                            normal[k] += (a[(k + 1) % 3] - b[(k + 1) % 3])
                                * (a[(k + 2) % 3] + b[(k + 2) % 3]);
                            center[k] += (a[k] - f64::from(origin[k])) / face.vertices.len() as f64;
                        }
                        let mut edge = [
                            face.vertices[i],
                            face.vertices[(i + 1) % face.vertices.len()],
                        ];
                        let forward = edge[0] < edge[1];
                        edge.sort();
                        incidence.entry(edge).or_default().push(forward);
                    }
                    if p.output_roles["dome"].contains(&id) {
                        for (&vertex, &uv) in face.vertices.iter().zip(&face.corner_uvs) {
                            if let Some(old) = dome_uvs.insert(vertex, uv) {
                                assert_eq!(uv, old);
                            }
                        }
                        let [a, b, c] = [0, 1, 2].map(|i| face.corner_uvs[i]);
                        assert!((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]) > 0.);
                        assert!(matches!(face.vertices.len(), 3 | 4));
                        if face.vertices.len() == 4 {
                            assert!(face.quad_diagonal.is_some());
                        }
                        center[2] -= center_z;
                        assert!((0..3).map(|k| center[k] * normal[k]).sum::<f64>() > 0.);
                    } else {
                        assert!(capped && p.output_roles["base"].contains(&id));
                        assert!(normal[2] < 0.);
                        let uv_area: f32 = (0..face.corner_uvs.len())
                            .map(|i| {
                                let a = face.corner_uvs[i];
                                let b = face.corner_uvs[(i + 1) % face.corner_uvs.len()];
                                a[0] * b[1] - a[1] * b[0]
                            })
                            .sum();
                        assert!(uv_area > 0., "base UV winding {uv_area}");
                        assert!(face.vertices.iter().all(|v| rim.contains(v)));
                    }
                }
                let boundary: BTreeSet<_> = incidence
                    .iter()
                    .filter(|(_, uses)| uses.len() == 1)
                    .map(|(e, _)| *e)
                    .collect();
                assert_eq!(boundary.len(), if capped { 0 } else { s });
                assert!(
                    incidence
                        .values()
                        .all(|uses| uses.len() == 1 || (uses.len() == 2 && uses[0] != uses[1]))
                );
                for edge in &p.edge_roles["rim"] {
                    let mut vertices = m.edges[edge].vertices;
                    assert!(vertices.iter().all(|v| rim.contains(v)));
                    vertices.sort();
                    assert_eq!(incidence[&vertices].len(), if capped { 2 } else { 1 });
                }
                if capped {
                    assert!(!p.output_roles["base"].is_empty());
                } else {
                    assert!(p.output_roles.get("base").is_none_or(Vec::is_empty));
                }
            }
        }
    }
}

#[test]
fn changing_rise_preserves_the_exact_authored_rim() {
    let mut baseline = None;
    for rise in [0.025, 0.1, 0.8, 2.] {
        let p = plan(
            &PolyMesh::default(),
            &operation(4., rise, 11, 5, false, [0.; 3]),
        )
        .unwrap();
        let m = evaluate_reference(&p).unwrap();
        let rim: BTreeSet<_> = p.vertex_roles["rim"]
            .iter()
            .map(|id| m.vertices[id].map(f32::to_bits))
            .collect();
        if let Some(previous) = &baseline {
            assert_eq!(&rim, previous);
        }
        baseline = Some(rim);
    }
}

#[test]
fn invalid_controls_and_precision_loss_reject_without_changing_source() {
    let source = PolyMesh::default();
    let before = source.clone();
    for segments in [0, 1, 2, 65, u32::MAX] {
        assert!(plan(&source, &operation(4., 1., segments, 3, true, [0.; 3])).is_err());
    }
    for rings in [0, 33, u32::MAX] {
        assert!(plan(&source, &operation(4., 1., 7, rings, true, [0.; 3])).is_err());
    }
    for (diameter, rise) in [
        (0., 1.),
        (-1., 1.),
        (f32::NAN, 1.),
        (f32::INFINITY, 1.),
        (4., 0.),
        (4., -1.),
        (4., f32::NAN),
        (4., f32::INFINITY),
        (4., 2.001),
    ] {
        assert!(plan(&source, &operation(diameter, rise, 7, 3, false, [0.; 3])).is_err());
    }
    for origin in [
        [f32::NAN, 0., 0.],
        [f32::INFINITY, 0., 0.],
        [1e20, 0., 0.],
        [0., 0., 1e20],
    ] {
        assert!(plan(&source, &operation(4., 1., 7, 3, false, origin)).is_err());
    }
    assert_eq!(source, before);
}
