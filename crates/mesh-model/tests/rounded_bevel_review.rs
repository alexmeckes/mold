//! Independent cylinder and closed-surface checks for the rounded-edge contract.
use mesh_model::*;
use std::collections::{BTreeMap, BTreeSet};

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|k| a[k] - b[k])
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.into_iter().zip(b).map(|(x, y)| x * y).sum()
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn unit(a: [f64; 3]) -> [f64; 3] {
    let l = dot(a, a).sqrt();
    a.map(|x| x / l)
}
fn normal(mesh: &PolyMesh, face: FaceId) -> [f64; 3] {
    let f = &mesh.faces[&face];
    let origin = mesh.vertices[&f.vertices[0]].map(f64::from);
    let mut area = [0.; 3];
    for pair in f.vertices[1..].windows(2) {
        let n = cross(
            sub(mesh.vertices[&pair[0]].map(f64::from), origin),
            sub(mesh.vertices[&pair[1]].map(f64::from), origin),
        );
        for k in 0..3 {
            area[k] += n[k];
        }
    }
    unit(area)
}
fn box_mesh(skew: bool) -> PolyMesh {
    let mut m = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap();
    if skew {
        for p in m.vertices.values_mut() {
            *p = [p[0] + 0.25 * p[1] + 0.125 * p[2], p[1] + 0.25 * p[2], p[2]];
        }
    }
    validate(&m).unwrap();
    m
}

/// Compute the cylinder from source support planes, not planner sample recipes.
fn audit_cylinders(source: &PolyMesh, p: &OperationPlan, width: f64, segments: usize) {
    let mesh = evaluate_reference(p).unwrap();
    let mut uses = BTreeMap::<[VertexId; 2], Vec<(VertexId, VertexId)>>::new();
    for face in mesh.faces.values() {
        for (i, j) in face.boundary_corner_pairs().unwrap() {
            let pair = (face.vertices[i], face.vertices[j]);
            let mut key = [pair.0, pair.1];
            key.sort();
            uses.entry(key).or_default().push(pair);
        }
    }
    for users in uses.values() {
        assert_eq!(users.len(), 2, "open or nonmanifold boundary");
        assert_eq!(users[0], (users[1].1, users[1].0), "inconsistent winding");
    }
    assert_eq!(
        mesh.vertices.len() as isize - mesh.edges.len() as isize + mesh.faces.len() as isize,
        2
    );
    let mut groups = BTreeMap::<Vec<FaceId>, BTreeSet<VertexId>>::new();
    for fid in &p.output_roles["bevel_faces"] {
        let mut parents = p.provenance[fid].clone();
        parents.sort();
        parents.dedup();
        assert_eq!(parents.len(), 2);
        groups
            .entry(parents)
            .or_default()
            .extend(&mesh.faces[fid].vertices);
    }
    for (parents, vertices) in groups {
        let common = source.faces[&parents[0]]
            .vertices
            .iter()
            .copied()
            .filter(|v| source.faces[&parents[1]].vertices.contains(v))
            .collect::<Vec<_>>();
        assert_eq!(common.len(), 2);
        let origin = source.vertices[&common[0]].map(f64::from);
        let axis = unit(sub(source.vertices[&common[1]].map(f64::from), origin));
        let normals = parents
            .iter()
            .map(|f| normal(source, *f))
            .collect::<Vec<_>>();
        let c = dot(normals[0], normals[1]);
        let first = &source.faces[&parents[0]];
        let (a, b) = first
            .boundary_corner_pairs()
            .unwrap()
            .into_iter()
            .find_map(|(i, j)| {
                let (a, b) = (first.vertices[i], first.vertices[j]);
                (common.contains(&a) && common.contains(&b)).then_some((a, b))
            })
            .unwrap();
        let direction = unit(sub(
            source.vertices[&b].map(f64::from),
            source.vertices[&a].map(f64::from),
        ));
        let sign = dot(cross(normals[0], direction), normals[1]).signum();
        assert_ne!(sign, 0.);
        let radius = width * ((1. + c) / (1. - c)).sqrt();
        let center: [f64; 3] = std::array::from_fn(|k| {
            origin[k] + sign * radius / (1. + c) * (normals[0][k] + normals[1][k])
        });
        let mut touched = [0usize; 2];
        for v in vertices {
            let point = mesh.vertices[&v].map(f64::from);
            let d = sub(point, center);
            let axial = dot(d, axis);
            let radial: [f64; 3] = std::array::from_fn(|k| d[k] - axial * axis[k]);
            assert!(
                (dot(radial, radial).sqrt() - radius).abs() < width * 2e-5,
                "strip vertex {v:?} is not on expected cylinder"
            );
            for side in 0..2 {
                if dot(sub(point, origin), normals[side]).abs() < width * 2e-5 {
                    touched[side] += 1;
                    assert!(
                        -sign * dot(unit(radial), normals[side]) > 1. - 1e-6,
                        "circle is not tangent to original face"
                    );
                }
            }
        }
        assert_eq!(
            touched,
            [2, 2],
            "each strip must have exactly two endpoints on each support plane at {segments} segments"
        );
    }
}

#[test]
fn reentrant_and_convex_strips_in_one_network_obey_signed_cylinder_geometry() {
    let profile = Profile {
        outer: ProfileShape::Polygon {
            points: vec![
                [-3., -2.],
                [3., -2.],
                [3., 2.],
                [2., 2.],
                [2., -1.],
                [-2., -1.],
                [-2., 2.],
                [-3., 2.],
            ],
        },
        holes: vec![],
    };
    let flat = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile { profile }),
        )
        .unwrap(),
    )
    .unwrap();
    let source = evaluate_reference(
        &plan(
            &flat,
            &Operation::ExtrudeProfile {
                face: *flat.faces.keys().next().unwrap(),
                height: 0.5,
            },
        )
        .unwrap(),
    )
    .unwrap();
    let edges = source
        .edges
        .iter()
        .filter_map(|(&id, e)| {
            e.vertices
                .iter()
                .all(|v| source.vertices[v][0] >= -2.01)
                .then_some(id)
        })
        .collect::<Vec<_>>();
    assert_eq!(edges.len(), 16);
    for segments in [3, 8] {
        let p = plan(
            &source,
            &Operation::RoundedBevel {
                edges: edges.clone(),
                width: 0.04,
                segments,
            },
        )
        .unwrap();
        audit_cylinders(&source, &p, f64::from(0.04f32), segments as usize);
    }
}

#[test]
fn entire_orthogonal_and_oblique_box_networks_have_circular_tangent_strips() {
    for skew in [false, true] {
        let source = box_mesh(skew);
        for segments in [2, 5, 16] {
            let p = plan(
                &source,
                &Operation::RoundedBevel {
                    edges: source.edges.keys().copied().collect(),
                    width: 0.125,
                    segments,
                },
            )
            .unwrap();
            audit_cylinders(&source, &p, 0.125, segments as usize);
            assert_eq!(p.output_roles["bevel_faces"].len(), 12 * segments as usize);
        }
    }
}

#[test]
fn oblique_partial_chain_has_planar_retained_caps_and_preserves_input() {
    let source = box_mesh(true);
    let original = source.clone();
    let vertex = *source.vertices.keys().next().unwrap();
    let star = source
        .edges
        .iter()
        .filter_map(|(id, e)| e.vertices.contains(&vertex).then_some(*id))
        .collect::<Vec<_>>();
    for count in [1, 2, 3] {
        let p = plan(
            &source,
            &Operation::RoundedBevel {
                edges: star[..count].to_vec(),
                width: 0.125,
                segments: 5,
            },
        )
        .unwrap_or_else(|error| panic!("partial star count {count}: {error:?}"));
        audit_cylinders(&source, &p, 0.125, 5);
        let mesh = evaluate_reference(&p).unwrap();
        for fid in &p.output_roles["termination_faces"] {
            let n = normal(&source, *fid);
            let origin = source.vertices[&source.faces[fid].vertices[0]].map(f64::from);
            for v in &mesh.faces[fid].vertices {
                assert!(dot(sub(mesh.vertices[v].map(f64::from), origin), n).abs() < 2e-6);
            }
        }
        assert_eq!(source, original);
    }
}

#[test]
fn compatible_three_way_corners_are_spherical_and_refine_with_segment_count() {
    let source = box_mesh(false);
    let width = 0.25f32;
    let mut errors = Vec::new();
    for segments in [2, 8] {
        let p = plan(
            &source,
            &Operation::RoundedBevel {
                edges: source.edges.keys().copied().collect(),
                width,
                segments,
            },
        )
        .unwrap();
        let mesh = evaluate_reference(&p).unwrap();
        let mut largest_chord_error = 0f64;
        for fid in &p.output_roles["junction_faces"] {
            let parents = &p.provenance[fid];
            assert_eq!(parents.len(), 3);
            let corner = source.faces[&parents[0]]
                .vertices
                .iter()
                .find(|v| parents.iter().all(|f| source.faces[f].vertices.contains(v)))
                .unwrap();
            let center = source.vertices[corner].map(|x| f64::from(x) * (1. - f64::from(width)));
            let face = &mesh.faces[fid];
            for v in &face.vertices {
                let radial = sub(mesh.vertices[v].map(f64::from), center);
                assert!(
                    (dot(radial, radial).sqrt() - f64::from(width)).abs() < 2e-6,
                    "compatible corner vertex must lie on the expected sphere"
                );
            }
            for triangle in face_triangles(&mesh, face).unwrap() {
                let points = triangle.map(|i| mesh.vertices[&face.vertices[i]].map(f64::from));
                let midpoint: [f64; 3] =
                    std::array::from_fn(|k| points.iter().map(|v| v[k]).sum::<f64>() / 3.);
                let radial = sub(midpoint, center);
                let area = cross(sub(points[1], points[0]), sub(points[2], points[0]));
                assert!(dot(area, radial) > 0., "corner triangle must face outward");
                largest_chord_error =
                    largest_chord_error.max(f64::from(width) - dot(radial, radial).sqrt());
            }
        }
        errors.push(largest_chord_error);
    }
    assert!(
        errors[1] < errors[0] * 0.35,
        "corner error must refine with samples: {errors:?}"
    );
}
