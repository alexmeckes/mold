use mesh_model::*;

#[test]
fn several_holes_and_a_bent_strip_have_a_complete_nonoverlapping_triangulation() {
    let profile = Profile {
        outer: ProfileShape::Rectangle {
            center: [0.; 2],
            size: [8., 6.],
        },
        holes: vec![
            ProfileHole {
                name: "status".into(),
                shape: ProfileShape::Polygon {
                    points: vec![
                        [-3.25, -0.85],
                        [-3.1, -1.],
                        [-2.95, -0.85],
                        [-2.95, 0.85],
                        [-3.1, 1.],
                        [-3.25, 0.85],
                    ],
                },
            },
            ProfileHole {
                name: "hatch".into(),
                shape: ProfileShape::Polygon {
                    points: vec![
                        [-2.25, -1.5],
                        [-1.9125, -1.7],
                        [1.9125, -1.7],
                        [2.25, -1.5],
                        [2.25, 1.5],
                        [1.9125, 1.7],
                        [-1.9125, 1.7],
                        [-2.25, 1.5],
                    ],
                },
            },
            ProfileHole {
                name: "pad0".into(),
                shape: ProfileShape::Rectangle {
                    center: [3.15, -2.],
                    size: [0.6; 2],
                },
            },
            ProfileHole {
                name: "pad1".into(),
                shape: ProfileShape::Rectangle {
                    center: [3.15, 2.],
                    size: [0.6; 2],
                },
            },
            ProfileHole {
                name: "line".into(),
                shape: ProfileShape::Polygon {
                    points: vec![
                        [-2.5, -2.56],
                        [2.2248528, -2.56],
                        [2.5424263, -2.2424264],
                        [2.4575737, -2.1575737],
                        [2.1751473, -2.44],
                        [-2.5, -2.44],
                    ],
                },
            },
        ],
    };
    for permutation in 0..10 {
        let mut profile = profile.clone();
        profile.holes.rotate_left(permutation / 2);
        if permutation % 2 != 0 {
            profile.holes.reverse();
        }
        let mesh = evaluate_reference(
            &plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Profile { profile }),
            )
            .unwrap(),
        )
        .unwrap();
        verify(&mesh, 1.);
        let mut reversed = mesh.clone();
        for face in reversed.faces.values_mut() {
            let mut starts = vec![0];
            starts.extend(face.hole_starts.iter().map(|i| *i as usize));
            starts.push(face.vertices.len());
            for bounds in starts.windows(2) {
                face.vertices[bounds[0]..bounds[1]].reverse();
                face.corner_uvs[bounds[0]..bounds[1]].reverse();
            }
        }
        verify(&reversed, -1.);
    }
}
fn cross(a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}
fn strictly_inside(t: [[f64; 3]; 3], p: [f64; 3], sign: f64) -> bool {
    (0..3).all(|i| cross(t[i], t[(i + 1) % 3], p) * sign > 0.)
}
fn verify(mesh: &PolyMesh, sign: f64) {
    validate(mesh).unwrap();
    let triangles = triangulate(mesh).unwrap();
    let face = mesh.faces.values().next().unwrap();
    assert_eq!(
        triangles.mesh.triangles.len(),
        face.vertices.len() + 2 * face.hole_names.len() - 2
    );
    let pairs = face.boundary_corner_pairs().unwrap();
    let boundary_area: f64 = pairs
        .iter()
        .map(|&(i, j)| {
            let a = mesh.vertices[&face.vertices[i]];
            let b = mesh.vertices[&face.vertices[j]];
            (f64::from(a[0]) * f64::from(b[1]) - f64::from(a[1]) * f64::from(b[0])) / 2.
        })
        .sum();
    let mut starts = vec![0];
    starts.extend(face.hole_starts.iter().map(|i| *i as usize));
    starts.push(face.vertices.len());
    let area: f64 = triangles
        .mesh
        .triangles
        .iter()
        .map(|t| {
            let triangle = t.map(|i| triangles.mesh.positions[i as usize].map(f64::from));
            let [a, b, c] = triangle;
            let signed = cross(a, b, c) / 2.;
            assert!(signed * sign > 0.);
            let center = std::array::from_fn(|i| (a[i] + b[i] + c[i]) / 3.);
            for bounds in starts[1..].windows(2) {
                let mut winding = 0;
                for i in bounds[0]..bounds[1] {
                    let j = if i + 1 == bounds[1] { bounds[0] } else { i + 1 };
                    let h = mesh.vertices[&face.vertices[i]].map(f64::from);
                    let k = mesh.vertices[&face.vertices[j]].map(f64::from);
                    if h[1] <= center[1] && k[1] > center[1] && cross(h, k, center) > 0. {
                        winding += 1;
                    }
                    if h[1] > center[1] && k[1] <= center[1] && cross(h, k, center) < 0. {
                        winding -= 1;
                    }
                    assert!(
                        !(cross(a, b, h) * sign > 0.
                            && cross(b, c, h) * sign > 0.
                            && cross(c, a, h) * sign > 0.),
                        "triangle encloses a hole vertex"
                    );
                    for e in 0..3 {
                        let u = triangle[e];
                        let v = triangle[(e + 1) % 3];
                        assert!(
                            !(cross(u, v, h) * cross(u, v, k) < 0.
                                && cross(h, k, u) * cross(h, k, v) < 0.),
                            "triangle edge crosses a hole"
                        );
                    }
                }
                assert_eq!(winding, 0, "triangle centroid is inside a hole");
            }
            signed
        })
        .sum();
    assert!((area - boundary_area).abs() < 1e-10);
    let projected = triangles
        .mesh
        .triangles
        .iter()
        .map(|t| t.map(|i| triangles.mesh.positions[i as usize].map(f64::from)))
        .collect::<Vec<_>>();
    for (i, a) in projected.iter().enumerate() {
        for b in &projected[i + 1..] {
            for (a, b) in [(a, b), (b, a)] {
                for p in a {
                    assert!(
                        !strictly_inside(*b, *p, sign),
                        "overlapping triangle vertex"
                    );
                }
                let center = std::array::from_fn(|k| (a[0][k] + a[1][k] + a[2][k]) / 3.);
                assert!(
                    !strictly_inside(*b, center, sign),
                    "overlapping triangle centroid"
                );
                for e in 0..3 {
                    for f in 0..3 {
                        let (u, v, h, k) = (a[e], a[(e + 1) % 3], b[f], b[(f + 1) % 3]);
                        assert!(
                            !(cross(u, v, h) * cross(u, v, k) < 0.
                                && cross(h, k, u) * cross(h, k, v) < 0.),
                            "crossing triangle edges"
                        );
                    }
                }
            }
        }
    }
}
