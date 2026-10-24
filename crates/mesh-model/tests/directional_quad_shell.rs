use mesh_model::directional_quad_shell::DirectionalQuadShellParams;
use mesh_model::variable_shell::ShellPlacement;
use mesh_model::*;
use std::collections::{BTreeMap, BTreeSet};

fn fixture(points: &[[f32; 3]], faces: &[Vec<usize>]) -> PolyMesh {
    let mut m = PolyMesh::default();
    for (i, &p) in points.iter().enumerate() {
        m.vertices.insert(VertexId(i as u64 + 1), p);
    }
    m.next_id = points.len() as u64 + 1;
    for corners in faces {
        let id = FaceId(m.next_id);
        m.next_id += 1;
        m.faces.insert(
            id,
            PolyFace {
                vertices: corners.iter().map(|&i| VertexId(i as u64 + 1)).collect(),
                corner_uvs: (0..corners.len())
                    .map(|i| [i as f32, (i % 2) as f32])
                    .collect(),
                material: 7,
                shading: FaceShading::Smooth,
                quad_diagonal: None,
                hole_starts: vec![],
                hole_names: vec![],
            },
        );
    }
    edges(&mut m);
    m
}
fn edges(m: &mut PolyMesh) {
    m.edges.clear();
    let mut pairs = BTreeSet::new();
    for f in m.faces.values() {
        for (i, j) in f.boundary_corner_pairs().unwrap() {
            let mut pair = [f.vertices[i], f.vertices[j]];
            pair.sort();
            pairs.insert(pair);
        }
    }
    for pair in pairs {
        let id = EdgeId(m.next_id);
        m.next_id += 1;
        m.edges.insert(
            id,
            PolyEdge {
                vertices: pair,
                seam: true,
                crease: 0.625,
            },
        );
    }
}
fn plane() -> PolyMesh {
    fixture(
        &[[-2., -1., 0.], [2., -1., 0.], [2., 1., 0.], [-2., 1., 0.]],
        &[vec![0, 1, 2, 3]],
    )
}
fn params() -> DirectionalQuadShellParams {
    DirectionalQuadShellParams {
        thickness: 0.0625,
        placement: ShellPlacement::Centered,
        direction: [0., 0., 1.],
    }
}
fn operation(source: &PolyMesh, params: DirectionalQuadShellParams) -> Operation {
    Operation::DirectionalQuadShell {
        faces: source.faces.keys().copied().collect(),
        params,
    }
}
fn volume(m: &PolyMesh) -> f64 {
    let t = triangulate(m).unwrap();
    t.mesh
        .triangles
        .iter()
        .map(|tri| {
            let [a, b, c] = tri.map(|i| t.mesh.positions[i as usize].map(f64::from));
            dot(a, cross(b, c)) / 6.
        })
        .sum()
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|k| a[k] * b[k]).sum()
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|k| a[k] - b[k])
}
fn check(
    source: &PolyMesh,
    controls: DirectionalQuadShellParams,
    expected_volume: f64,
) -> OperationPlan {
    let before = source.clone();
    let plan = plan(source, &operation(source, controls.clone())).unwrap();
    assert_eq!(*source, before);
    let out = evaluate_reference(&plan).unwrap();
    validate(&out).unwrap();
    assert!(
        out.faces
            .values()
            .all(|f| f.vertices.len() == 4 && f.quad_diagonal.is_some())
    );
    let mut incidence = BTreeMap::<[VertexId; 2], (usize, i32)>::new();
    for f in out.faces.values() {
        for (i, j) in f.boundary_corner_pairs().unwrap() {
            let mut pair = [f.vertices[i], f.vertices[j]];
            let sign = if pair[0] < pair[1] { 1 } else { -1 };
            pair.sort();
            let x = incidence.entry(pair).or_default();
            x.0 += 1;
            x.1 += sign;
        }
    }
    assert!(incidence.values().all(|&x| x == (2, 0)));
    assert!((volume(&out) - expected_volume).abs() < expected_volume * 2e-5);
    let norm = dot(controls.direction, controls.direction).sqrt();
    let direction = controls.direction.map(|x| x / norm);
    let factors = match controls.placement {
        ShellPlacement::Inward => [0., -1.],
        ShellPlacement::Outward => [1., 0.],
        ShellPlacement::Centered => [0.5, -0.5],
    };
    let mut separation = BTreeMap::new();
    for (&front, &back) in plan.vertex_roles["front"]
        .iter()
        .zip(&plan.vertex_roles["back"])
    {
        let original = source.vertices[&front].map(f64::from);
        let a = out.vertices[&front].map(f64::from);
        let b = out.vertices[&back].map(f64::from);
        let delta = sub(a, b);
        // An independently authored ray, not a re-evaluation of planner normals.
        for k in 0..3 {
            assert!(
                (delta[k] - controls.thickness * direction[k]).abs() < 1e-6 * controls.thickness
            );
            assert!(
                (a[k] - original[k] - factors[0] * controls.thickness * direction[k]).abs()
                    < 1e-6 * controls.thickness
            );
            assert!(
                (b[k] - original[k] - factors[1] * controls.thickness * direction[k]).abs()
                    < 1e-6 * controls.thickness
            );
        }
        separation.insert(front, delta);
    }
    // Each source triangle's signed normal-plane separation differs from the
    // authored directional distance. Audit the stated geometric semantics.
    for f in source.faces.values() {
        let corners = &f.vertices;
        let p = [corners[0], corners[1], corners[2]].map(|v| source.vertices[&v].map(f64::from));
        let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
        let n = n.map(|x| x / dot(n, n).sqrt());
        let expected = controls.thickness * dot(n, direction);
        assert!(expected > 0.);
        for v in corners {
            assert!((dot(n, separation[v]) - expected).abs() < controls.thickness * 1e-6);
        }
    }
    plan
}
#[test]
fn dimensional_and_oblique_direction_preserve_profile_with_independent_volume_and_plane_distance() {
    for scale in [0.25, 1., 4.] {
        let mut source = fixture(
            &[
                [-2., -1., -1.],
                [0., -1., 0.],
                [2., -1., 1.],
                [-2., 1., -1.],
                [0., 1., 0.],
                [2., 1., 1.],
            ],
            &[vec![0, 1, 4, 3], vec![1, 2, 5, 4]],
        );
        for p in source.vertices.values_mut() {
            *p = p.map(|x| x * scale);
        }
        for placement in [
            ShellPlacement::Inward,
            ShellPlacement::Outward,
            ShellPlacement::Centered,
        ] {
            let controls = DirectionalQuadShellParams {
                thickness: 0.3125 * f64::from(scale),
                placement,
                direction: [3., 0., 4.],
            };
            // Projected XY area 8*s²; vertical component minus slope times
            // horizontal component = .8 - .5*.6 = .5.
            check(
                &source,
                controls,
                8. * f64::from(scale).powi(3) * 0.3125 * 0.5,
            );
        }
    }
}
#[test]
fn axis_shell_keeps_quad_fields_and_source_diagonal() {
    let mut source = plane();
    let parent = *source.faces.keys().next().unwrap();
    source.faces.get_mut(&parent).unwrap().quad_diagonal = Some(QuadDiagonal::OneThree);
    source
        .game_attributes
        .uv1
        .insert(parent, vec![[0.25, 0.5]; 4]);
    source
        .game_attributes
        .colors
        .insert(parent, vec![[0.25, 0.5, 0.75, 1.]; 4]);
    let p = check(&source, params(), 8. * 0.0625);
    let out = evaluate_reference(&p).unwrap();
    let back_to_front = p.vertex_roles["back"]
        .iter()
        .copied()
        .zip(p.vertex_roles["front"].iter().copied())
        .collect::<BTreeMap<_, _>>();
    for role in ["front", "back"] {
        let f = &out.faces[&p.output_roles[role][0]];
        let mut diag = match f.quad_diagonal.unwrap() {
            QuadDiagonal::ZeroTwo => [f.vertices[0], f.vertices[2]],
            QuadDiagonal::OneThree => [f.vertices[1], f.vertices[3]],
        };
        diag = diag.map(|v| back_to_front.get(&v).copied().unwrap_or(v));
        assert!(
            diag.contains(&source.faces[&parent].vertices[1])
                && diag.contains(&source.faces[&parent].vertices[3])
        );
        assert_eq!(f.shading, FaceShading::Smooth);
        for (i, v) in f.vertices.iter().enumerate() {
            let root = back_to_front.get(v).unwrap_or(v);
            let corner = source.faces[&parent]
                .vertices
                .iter()
                .position(|x| x == root)
                .unwrap();
            assert_eq!(f.corner_uvs[i], source.faces[&parent].corner_uvs[corner]);
            assert_eq!(
                out.game_attributes.uv1[&p.output_roles[role][0]][i],
                [0.25, 0.5]
            );
            assert_eq!(
                out.game_attributes.colors[&p.output_roles[role][0]][i],
                [0.25, 0.5, 0.75, 1.]
            );
        }
    }
}
#[test]
fn bad_directions_precision_and_contact_reject_without_mutating_source() {
    let source = plane();
    let before = source.clone();
    for direction in [
        [0.; 3],
        [0., 0., -1.],
        [1., 0., 0.],
        [f64::NAN, 0., 1.],
        [0., f64::INFINITY, 1.],
    ] {
        assert!(
            plan(
                &source,
                &operation(
                    &source,
                    DirectionalQuadShellParams {
                        direction,
                        ..params()
                    }
                )
            )
            .is_err()
        );
        assert_eq!(source, before);
    }
    for thickness in [0., -1., f64::NAN, f64::INFINITY, 1e-25] {
        assert!(
            plan(
                &source,
                &operation(
                    &source,
                    DirectionalQuadShellParams {
                        thickness,
                        ..params()
                    }
                )
            )
            .is_err()
        );
    }
    let touching = fixture(
        &[
            [-2., -1., 0.],
            [2., -1., 0.],
            [2., 1., 0.],
            [-2., 1., 0.],
            [-2., -1., 0.125],
            [2., -1., 0.125],
            [2., 1., 0.125],
            [-2., 1., 0.125],
        ],
        &[vec![0, 1, 2, 3], vec![4, 5, 6, 7]],
    );
    let before = touching.clone();
    let op = Operation::DirectionalQuadShell {
        faces: vec![*touching.faces.keys().next().unwrap()],
        params: DirectionalQuadShellParams {
            thickness: 0.25,
            ..params()
        },
    };
    assert!(plan(&touching, &op).is_err());
    assert_eq!(touching, before);
}

fn curved_fixture() -> (PolyMesh, Vec<FaceId>, Vec<EdgeId>) {
    let mut text = String::new();
    for y in [-4.875, -3.875, -2.625, -1.625, -1.] {
        for x in [-1.5, -0.75, 0., 0.75, 1.5] {
            text.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for j in 0..4 {
        for i in 0..4 {
            let a = j * 5 + i + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 6, a + 5));
        }
    }
    let mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    let ids: Vec<_> = [[0., -2.625, 0.], [0., -1.625, 0.]]
        .iter()
        .map(|q| *mesh.vertices.iter().find(|(_, p)| *p == q).unwrap().0)
        .collect();
    let edge = *mesh
        .edges
        .iter()
        .find(|(_, e)| ids.iter().all(|v| e.vertices.contains(v)))
        .unwrap()
        .0;
    let faces = mesh.faces.keys().copied().collect();
    (mesh, faces, vec![edge])
}
fn refined_params() -> mesh_model::quad_profile_network::RefinedParams {
    mesh_model::quad_profile_network::RefinedParams {
        profile: mesh_model::quad_profile_network::Params {
            width: 0.3125,
            floor_width: 0.25,
            depth: 0.25,
            support: vec![],
            max_displacement: 0.3,
            stations: vec![],
            cap: mesh_model::quad_profile_network::Cap::Taper { length: 0.25 },
        },
        floor_collar: 0.0625,
        shoulder_collar: 0.03125,
        cap_pole: Some(0.5),
    }
}

#[test]
fn shell_already_detailed_curved_profile_before_any_solid_construction() {
    use mesh_model::quad_profile_network::{self, CurvedParams, EndBlend, WallKnot};
    let (base, faces, edges) = curved_fixture();
    let mut refined = refined_params();
    refined.cap_pole = None;
    refined.floor_collar = 0.09375;
    // Retain the standalone curved-profile fixture's original shoulder collar.
    refined.shoulder_collar = 0.03125;
    let profile = quad_profile_network::build_curved(
        &base,
        &faces,
        &edges,
        &CurvedParams {
            refined,
            wall_profile: vec![WallKnot {
                offset: 0.03125,
                depth: 0.1875,
            }],
            end_blend: EndBlend {
                row_spacing: vec![0.5],
                tip_slope: 0.,
                body_slope: 0.,
                pole: 0.375,
            },
        },
    )
    .unwrap();
    let source = evaluate_reference(&profile).unwrap();
    // The prior sampled-normal shell rejects this same detailed geometry.
    assert!(
        plan(
            &source,
            &Operation::QuadShell {
                faces: source.faces.keys().copied().collect(),
                params: mesh_model::quad_shell::QuadShellParams {
                    thickness: 0.0625,
                    placement: ShellPlacement::Centered,
                    weights: vec![]
                }
            }
        )
        .is_err()
    );
    // Translation volume is projected source area times directional separation.
    check(&source, params(), 3. * 3.875 * 0.0625);
}

#[test]
fn direction_magnitude_has_no_geometric_meaning_even_near_f64_limits() {
    let source = plane();
    let baseline = plan(&source, &operation(&source, params())).unwrap();
    for magnitude in [f64::MAX, f64::MIN_POSITIVE, f64::from_bits(1)] {
        let current = plan(
            &source,
            &operation(
                &source,
                DirectionalQuadShellParams {
                    direction: [0., 0., magnitude],
                    ..params()
                },
            ),
        )
        .unwrap();
        assert_eq!(current, baseline);
    }
}
