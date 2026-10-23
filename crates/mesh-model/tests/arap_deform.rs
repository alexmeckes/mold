use mesh_model::arap_deform::{Handle, Params, build, build_with_report};
use mesh_model::*;

const IDENTITY: [[f32; 3]; 3] = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
fn import(text: &str) -> PolyMesh {
    obj::import_obj(text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh
}
fn all(mesh: &PolyMesh) -> Vec<VertexId> {
    mesh.vertices.keys().copied().collect()
}
fn handle(vertices: Vec<VertexId>, matrix: [[f32; 3]; 3], offset: [f32; 3]) -> Handle {
    Handle {
        vertices,
        center: [0.; 3],
        matrix,
        offset,
    }
}
fn params() -> Params {
    Params {
        iterations: 256,
        tolerance: 1e-4,
    }
}
fn at(mesh: &PolyMesh, point: [f32; 3]) -> VertexId {
    *mesh.vertices.iter().find(|(_, p)| **p == point).unwrap().0
}
fn tube() -> PolyMesh {
    let mut text = String::new();
    for x in 0..=6 {
        for [y, z] in [[-0.25, -0.25], [0.25, -0.25], [0.25, 0.25], [-0.25, 0.25]] {
            text.push_str(&format!("v {x} {y} {z}\n"));
        }
    }
    text.push_str("f 4 3 2 1\n");
    for x in 0..6 {
        for k in 0..4 {
            let a = x * 4 + k + 1;
            let b = x * 4 + (k + 1) % 4 + 1;
            text.push_str(&format!("f {a} {b} {} {}\n", b + 4, a + 4));
        }
    }
    text.push_str("f 25 26 27 28\n");
    let mut mesh = import(&text);
    for face in mesh.faces.values_mut() {
        face.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    }
    validate(&mesh).unwrap();
    mesh
}
fn finger_handles(mesh: &PolyMesh) -> (Vec<VertexId>, Vec<Handle>) {
    let pins = mesh
        .vertices
        .iter()
        .filter_map(|(&v, p)| (p[0] <= 1.).then_some(v))
        .collect();
    let angle = 30f32.to_radians();
    let h = Handle {
        vertices: mesh
            .vertices
            .iter()
            .filter_map(|(&v, p)| (p[0] == 6.).then_some(v))
            .collect(),
        center: [3., 0., 0.],
        matrix: [
            [angle.cos(), -angle.sin(), 0.],
            [angle.sin(), angle.cos(), 0.],
            [0., 0., 1.],
        ],
        offset: [0.; 3],
    };
    (pins, vec![h])
}
fn assert_close(a: [f32; 3], b: [f32; 3], tol: f32) {
    for k in 0..3 {
        assert!((a[k] - b[k]).abs() <= tol, "{a:?} != {b:?}");
    }
}
fn affine(h: &Handle, p: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| {
        h.center[i]
            + h.offset[i]
            + (0..3)
                .map(|j| h.matrix[i][j] * (p[j] - h.center[j]))
                .sum::<f32>()
    })
}

#[test]
fn proper_rigid_motion_with_free_vertices_including_half_turn_and_out_of_plane() {
    let mesh = tube();
    let base = mesh
        .vertices
        .iter()
        .filter_map(|(&v, p)| (p[0] == 0.).then_some(v))
        .collect::<Vec<_>>();
    for matrix in [
        [[-1., 0., 0.], [0., 1., 0.], [0., 0., -1.]],
        [[0., 0., 1.], [1., 0., 0.], [0., 1., 0.]],
    ] {
        let h = handle(base.clone(), matrix, [3., -2., 5.]);
        let (plan, report) = build_with_report(
            &mesh,
            &all(&mesh),
            &[],
            std::slice::from_ref(&h),
            &Params {
                iterations: 2,
                tolerance: 1e-7,
            },
        )
        .unwrap();
        let out = evaluate_reference(&plan).unwrap();
        for (&v, &p) in &mesh.vertices {
            assert_close(out.vertices[&v], affine(&h, p), 1e-6);
        }
        assert!(report.energy < 1e-20, "{report:?}");
        assert!(report.stationarity_residual < 1e-12);
        assert_eq!(report.iterations, 1);
        assert_eq!(out.faces, mesh.faces);
        assert_eq!(out.edges, mesh.edges);
        assert_eq!(out.next_id, mesh.next_id);
    }
}

#[test]
fn planar_rank_two_fan_has_independent_uniform_scaling_and_energy_oracle() {
    let mesh = import(
        "v 0 0 0\nv 1 1 0\nv -1 1 0\nv -1 -1 0\nv 1 -1 0\nf 1 2 3\nf 1 3 4\nf 1 4 5\nf 1 5 2\n",
    );
    let center = at(&mesh, [0.; 3]);
    let fixed = all(&mesh).into_iter().filter(|v| *v != center).collect();
    let h = handle(
        fixed,
        [[1.25, 0., 0.], [0., 1.25, 0.], [0., 0., 1.25]],
        [0.; 3],
    );
    let (plan, report) = build_with_report(
        &mesh,
        &all(&mesh),
        &[],
        &[h],
        &Params {
            iterations: 2,
            tolerance: 1e-7,
        },
    )
    .unwrap();
    let out = evaluate_reference(&plan).unwrap();
    assert_close(out.vertices[&center], [0.; 3], 1e-7);
    // Eight directed spokes of squared length 2 plus eight directed boundary
    // edges of squared length 4: (16 + 32) * (1.25 - 1)^2 = 3.
    assert!((report.energy - 3.).abs() < 1e-10, "{report:?}");
    assert!(report.linear_residual < 1e-13 && report.stationarity_residual < 1e-13);
}

#[test]
fn segmented_finger_bends_with_exact_pins_handles_fields_and_determinism() {
    let mut mesh = tube();
    for (&id, f) in &mut mesh.faces {
        f.shading = FaceShading::Smooth;
        f.material = 7;
        mesh.game_attributes.uv1.insert(id, f.corner_uvs.clone());
        mesh.game_attributes
            .colors
            .insert(id, vec![[0.1, 0.2, 0.3, 1.]; 4]);
    }
    for e in mesh.edges.values_mut() {
        e.crease = 0.3;
        e.seam = true;
    }
    let before = mesh.clone();
    let (pins, handles) = finger_handles(&mesh);
    let (plan, report) = build_with_report(&mesh, &all(&mesh), &pins, &handles, &params()).unwrap();
    let (again, again_report) =
        build_with_report(&mesh, &all(&mesh), &pins, &handles, &params()).unwrap();
    let out = evaluate_reference(&plan).unwrap();
    assert_eq!(out, evaluate_reference(&again).unwrap());
    assert_eq!(report, again_report);
    assert!(report.energy < report.initial_energy * 0.9, "{report:?}");
    assert!(
        report.max_step <= 1e-4
            && report.stationarity_residual <= 1e-4
            && report.linear_residual < 1e-9
    );
    for &v in &pins {
        assert_eq!(out.vertices[&v], mesh.vertices[&v]);
    }
    for &v in &handles[0].vertices {
        assert_close(
            out.vertices[&v],
            affine(&handles[0], mesh.vertices[&v]),
            1e-6,
        );
    }
    assert!(out.vertices[&at(&mesh, [3., 0.25, 0.25])][1] > 0.35);
    assert_eq!(out.faces, mesh.faces);
    assert_eq!(out.edges, mesh.edges);
    assert_eq!(out.game_attributes, mesh.game_attributes);
    assert_eq!(plan.vertex_roles["pinned"], pins);
    assert_eq!(plan.vertex_roles["handles"], handles[0].vertices);
    assert_eq!(mesh, before);
}

#[test]
fn deform_solution_commutes_with_a_rigid_change_of_world_frame() {
    let mesh = tube();
    let (pins, handles) = finger_handles(&mesh);
    let out = evaluate_reference(&build(&mesh, &all(&mesh), &pins, &handles, &params()).unwrap())
        .unwrap();
    let frame = |p: [f32; 3]| [p[2] + 2., p[0] - 3., p[1] + 1.];
    let mut other = mesh.clone();
    for p in other.vertices.values_mut() {
        *p = frame(*p);
    }
    // Cyclic permutation conjugates a Z rotation into an X rotation.
    let h = &handles[0];
    let m = h.matrix;
    let transformed = Handle {
        vertices: h.vertices.clone(),
        center: frame(h.center),
        matrix: [
            [m[2][2], m[2][0], m[2][1]],
            [m[0][2], m[0][0], m[0][1]],
            [m[1][2], m[1][0], m[1][1]],
        ],
        offset: [h.offset[2], h.offset[0], h.offset[1]],
    };
    let result =
        evaluate_reference(&build(&other, &all(&other), &pins, &[transformed], &params()).unwrap())
            .unwrap();
    for (&v, &p) in &out.vertices {
        assert_close(result.vertices[&v], frame(p), 3e-6);
    }
}

#[test]
fn natural_surrounding_vertices_are_hard_fixed_and_roles_are_counted() {
    let mesh = tube();
    let (_, handles) = finger_handles(&mesh);
    let selected = mesh
        .vertices
        .iter()
        .filter_map(|(&v, p)| (p[0] > 1.).then_some(v))
        .collect::<Vec<_>>();
    let plan = build(&mesh, &selected, &[], &handles, &params()).unwrap();
    let out = evaluate_reference(&plan).unwrap();
    assert_eq!(plan.vertex_roles["fixed_surrounding"].len(), 8);
    for (&v, &p) in &mesh.vertices {
        if p[0] <= 1. {
            assert_eq!(out.vertices[&v], p);
        }
    }
}

#[test]
fn invalid_constraints_singular_transforms_and_exhausted_budget_do_not_mutate() {
    let mesh = tube();
    let before = mesh.clone();
    let (pins, handles) = finger_handles(&mesh);
    assert!(
        build(
            &mesh,
            &all(&mesh),
            &pins,
            &handles,
            &Params {
                iterations: 1,
                tolerance: 1e-7
            }
        )
        .is_err()
    );
    let mut broken = handles.clone();
    broken[0].matrix = [[0.; 3]; 3];
    assert!(build(&mesh, &all(&mesh), &pins, &broken, &params()).is_err());
    let mut broken = handles.clone();
    let duplicate = broken[0].vertices[0];
    broken[0].vertices.push(duplicate);
    assert!(build(&mesh, &all(&mesh), &pins, &broken, &params()).is_err());
    let one = handle(vec![handles[0].vertices[0]], IDENTITY, [0.; 3]);
    assert!(build(&mesh, &all(&mesh), &[], &[one], &params()).is_err());
    let overlap = vec![handles[0].vertices[0]];
    assert!(build(&mesh, &all(&mesh), &overlap, &handles, &params()).is_err());
    let mut ordinary = mesh.clone();
    for f in ordinary.faces.values_mut() {
        f.quad_diagonal = None;
    }
    assert!(build(&ordinary, &all(&ordinary), &pins, &handles, &params()).is_err());
    assert_eq!(mesh, before);
}

#[test]
fn global_candidate_contact_is_rejected_even_against_untouched_component() {
    let mesh = import("v 0 0 0\nv 1 0 0\nv 0 1 0\nv 0 0 1\nv 1 0 1\nv 0 1 1\nf 1 2 3\nf 4 5 6\n");
    let first = mesh
        .vertices
        .iter()
        .filter_map(|(&v, p)| (p[2] == 0.).then_some(v))
        .collect::<Vec<_>>();
    let h = handle(first.clone(), IDENTITY, [0., 0., 1.]);
    let before = mesh.clone();
    assert!(build(&mesh, &first, &[], &[h], &params()).is_err());
    assert_eq!(mesh, before);
}

#[test]
fn strict_parameter_deserialization_rejects_unknown_fields() {
    assert!(
        serde_json::from_str::<Params>(r#"{"iterations":10,"tolerance":0.001,"smooth":true}"#)
            .is_err()
    );
    assert!(serde_json::from_str::<Handle>(r#"{"vertices":[],"center":[0,0,0],"matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[0,0,0],"weight":1}"#).is_err());
}

#[test]
fn collinear_anchor_groups_and_unrepresentable_placements_reject() {
    let mesh = tube();
    let anchors = [0., 3., 6.].map(|x| at(&mesh, [x, 0.25, 0.25])).to_vec();
    assert!(
        build(
            &mesh,
            &all(&mesh),
            &[],
            &[handle(anchors, IDENTITY, [0.; 3])],
            &params()
        )
        .is_err()
    );
    let base = mesh
        .vertices
        .iter()
        .filter_map(|(&v, p)| (p[0] == 0.).then_some(v))
        .collect();
    assert!(
        build(
            &mesh,
            &all(&mesh),
            &[],
            &[handle(base, IDENTITY, [1e8, 0., 0.])],
            &params()
        )
        .is_err()
    );
    for p in [
        Params {
            iterations: 0,
            tolerance: 1e-4,
        },
        Params {
            iterations: 257,
            tolerance: 1e-4,
        },
        Params {
            iterations: 10,
            tolerance: 0.,
        },
        Params {
            iterations: 10,
            tolerance: f32::NAN,
        },
    ] {
        assert!(build(&mesh, &all(&mesh), &[], &[], &p).is_err());
    }
}

#[test]
fn dense_global_system_has_an_explicit_free_vertex_budget() {
    let mut text = String::new();
    for y in 0..26 {
        for x in 0..26 {
            text.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for y in 0..25 {
        for x in 0..25 {
            let a = y * 26 + x + 1;
            let b = a + 1;
            let c = a + 27;
            let d = a + 26;
            text.push_str(&format!("f {a} {b} {c}\nf {a} {c} {d}\n"));
        }
    }
    let mesh = import(&text);
    let anchors = vec![
        at(&mesh, [0., 0., 0.]),
        at(&mesh, [25., 0., 0.]),
        at(&mesh, [0., 25., 0.]),
    ];
    let error = build(
        &mesh,
        &all(&mesh),
        &[],
        &[handle(anchors, IDENTITY, [0.; 3])],
        &params(),
    )
    .unwrap_err();
    assert!(error.to_string().contains("512 free vertices"), "{error}");
}

#[test]
fn coupled_free_vertices_satisfy_an_independent_harmonic_uniform_scale_oracle() {
    let mut text = String::new();
    for y in 0..4 {
        for x in 0..4 {
            text.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for y in 0..3 {
        for x in 0..3 {
            let a = y * 4 + x + 1;
            let b = a + 1;
            let c = a + 5;
            let d = a + 4;
            text.push_str(&format!("f {a} {b} {c}\nf {a} {c} {d}\n"));
        }
    }
    let mesh = import(&text);
    let boundary = mesh
        .vertices
        .iter()
        .filter_map(|(&v, p)| (p[0] == 0. || p[0] == 3. || p[1] == 0. || p[1] == 3.).then_some(v))
        .collect();
    let h = handle(
        boundary,
        [[1.125, 0., 0.], [0., 1.125, 0.], [0., 0., 1.125]],
        [0.25, -0.5, 1.],
    );
    let (plan, report) = build_with_report(
        &mesh,
        &all(&mesh),
        &[],
        std::slice::from_ref(&h),
        &Params {
            iterations: 256,
            tolerance: 1e-7,
        },
    )
    .unwrap();
    let out = evaluate_reference(&plan).unwrap();
    // Every interior source vertex is the arithmetic mean of its six graph
    // neighbors. Uniform scaling keeps every local best rotation identity, so
    // the constrained global equations have this independently known solution.
    for (&v, &p) in &mesh.vertices {
        assert_close(out.vertices[&v], affine(&h, p), 2e-6);
    }
    assert!(report.linear_residual < 1e-12 && report.stationarity_residual < 1e-7);
}

#[test]
fn connected_hand_cage_supports_five_independent_distal_handles() {
    use std::collections::{BTreeMap, BTreeSet};
    let mut cells = (0..7)
        .flat_map(|x| (0..6).map(move |y| (x, y)))
        .collect::<BTreeSet<_>>();
    for (x, end) in [(0, 12), (2, 13), (4, 12), (6, 11)] {
        cells.extend((6..end).map(|y| (x, y)));
    }
    cells.extend([-2, -1].into_iter().flat_map(|x| [2, 3].map(|y| (x, y))));
    let points = cells
        .iter()
        .flat_map(|&(x, y)| [(x, y), (x + 1, y), (x + 1, y + 1), (x, y + 1)])
        .collect::<BTreeSet<_>>();
    let mut ids = BTreeMap::new();
    let mut text = String::new();
    for layer in 0..2 {
        for &(x, y) in &points {
            let id = ids.len() + 1;
            ids.insert((x, y, layer), id);
            text.push_str(&format!(
                "v {x} {} {}\n",
                y as f32 / 2.,
                if layer == 0 { -0.3 } else { 0.3 }
            ));
        }
    }
    let mut edge_owners = BTreeMap::<_, Vec<_>>::new();
    for &(x, y) in &cells {
        let ring = [(x, y), (x + 1, y), (x + 1, y + 1), (x, y + 1)];
        let top = ring.map(|(x, y)| ids[&(x, y, 1)]);
        let bottom = ring.map(|(x, y)| ids[&(x, y, 0)]);
        text.push_str(&format!(
            "f {} {} {} {}\nf {} {} {} {}\n",
            top[0], top[1], top[2], top[3], bottom[3], bottom[2], bottom[1], bottom[0]
        ));
        for k in 0..4 {
            let a = ring[k];
            let b = ring[(k + 1) % 4];
            edge_owners
                .entry((a.min(b), a.max(b)))
                .or_default()
                .push((a, b));
        }
    }
    for owners in edge_owners.values().filter(|o| o.len() == 1) {
        let ((x, y), (u, v)) = owners[0];
        let q = [
            ids[&(x, y, 0)],
            ids[&(u, v, 0)],
            ids[&(u, v, 1)],
            ids[&(x, y, 1)],
        ];
        text.push_str(&format!("f {} {} {} {}\n", q[0], q[1], q[2], q[3]));
    }
    let mut mesh = import(&text);
    for f in mesh.faces.values_mut() {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    }
    assert_eq!(mesh.vertices.len(), 220);
    assert_eq!(mesh.faces.len(), 218);
    let pins = mesh
        .vertices
        .iter()
        .filter_map(|(&v, p)| (p[0] >= 0. && p[1] <= 3.).then_some(v))
        .collect::<Vec<_>>();
    let mut handles = vec![];
    for (x, tip, angle) in [
        (0., 6., 20f32),
        (2., 6.5, 30.),
        (4., 6., 25.),
        (6., 5.5, 15.),
    ] {
        let a = angle.to_radians();
        handles.push(Handle {
            vertices: mesh
                .vertices
                .iter()
                .filter_map(|(&v, p)| (p[0] >= x && p[0] <= x + 1. && p[1] == tip).then_some(v))
                .collect(),
            center: [x + 0.5, 3., 0.],
            matrix: [
                [1., 0., 0.],
                [0., a.cos(), -a.sin()],
                [0., a.sin(), a.cos()],
            ],
            offset: [0.; 3],
        });
    }
    let a = 25f32.to_radians();
    handles.push(Handle {
        vertices: mesh
            .vertices
            .iter()
            .filter_map(|(&v, p)| (p[0] == -2.).then_some(v))
            .collect(),
        center: [0., 1.5, 0.],
        matrix: [
            [a.cos(), 0., a.sin()],
            [0., 1., 0.],
            [-a.sin(), 0., a.cos()],
        ],
        offset: [0.; 3],
    });
    let (plan, report) = build_with_report(&mesh, &all(&mesh), &pins, &handles, &params()).unwrap();
    let out = evaluate_reference(&plan).unwrap();
    assert_eq!(plan.vertex_roles["pinned"].len(), 112);
    assert_eq!(plan.vertex_roles["handles"].len(), 22);
    for &v in &pins {
        assert_eq!(out.vertices[&v], mesh.vertices[&v]);
    }
    for h in handles {
        for v in h.vertices.clone() {
            assert_close(out.vertices[&v], affine(&h, mesh.vertices[&v]), 2e-6);
        }
    }
    assert!(report.energy < report.initial_energy);
}

fn octahedron() -> PolyMesh {
    import(
        "v 1 0 0\nv 0 1 0\nv -1 0 0\nv 0 -1 0\nv 0 0 1\nv 0 0 -1\nf 1 2 5\nf 2 3 5\nf 3 4 5\nf 4 1 5\nf 2 1 6\nf 3 2 6\nf 4 3 6\nf 1 4 6\n",
    )
}
fn volume_params(mesh: &PolyMesh) -> mesh_model::arap_deform::VolumeParams {
    mesh_model::arap_deform::VolumeParams {
        iterations: 256,
        tolerance: 1e-5,
        volume_tolerance: 1e-6,
        components: vec![all(mesh)],
    }
}
fn signed_volume(mesh: &PolyMesh) -> f64 {
    let tri = triangulate(mesh).unwrap().mesh;
    tri.triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| tri.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
#[test]
fn volume_constraint_has_independent_octahedron_height_oracle_and_exact_hard_targets() {
    use mesh_model::arap_deform::build_volume_with_report;
    let mesh = octahedron();
    let pins: Vec<_> = mesh
        .vertices
        .iter()
        .filter_map(|(&v, p)| (p[2] == 0.).then_some(v))
        .collect();
    let upper = at(&mesh, [0., 0., 1.]);
    let lower = at(&mesh, [0., 0., -1.]);
    let h = handle(vec![upper], IDENTITY, [0., 0., 0.25]);
    let (plan, report) =
        build_volume_with_report(&mesh, &all(&mesh), &pins, &[h], &volume_params(&mesh)).unwrap();
    let out = evaluate_reference(&plan).unwrap();
    assert_close(out.vertices[&lower], [0., 0., -0.75], 2e-6);
    assert_eq!(out.vertices[&upper], [0., 0., 1.25]);
    for v in pins {
        assert_eq!(out.vertices[&v], mesh.vertices[&v]);
    }
    assert!((signed_volume(&mesh) - 4. / 3.).abs() < 1e-12);
    assert!((signed_volume(&out) - 4. / 3.).abs() < 1e-6);
    assert!(report.arap.converged && report.arap.stationarity_residual < 1e-5);
    assert!(report.arap.represented_stationarity_residual < 1.2e-5);
    assert!(report.components[0].represented_relative_error < 1e-6);
    assert_eq!(out.faces, mesh.faces);
    assert_eq!(out.edges, mesh.edges);
    validate(&out).unwrap();
}
#[test]
fn volume_constraints_reject_open_partial_overlapping_and_infeasible_hard_targets_atomically() {
    use mesh_model::arap_deform::build_volume;
    let mesh = octahedron();
    let before = mesh.clone();
    let mut vp = volume_params(&mesh);
    let h = handle(
        all(&mesh),
        [[1.2, 0., 0.], [0., 1.2, 0.], [0., 0., 1.2]],
        [0.; 3],
    );
    assert!(build_volume(&mesh, &all(&mesh), &[], std::slice::from_ref(&h), &vp).is_err());
    vp.components.push(all(&mesh));
    assert!(build_volume(&mesh, &all(&mesh), &[], std::slice::from_ref(&h), &vp).is_err());
    vp.components.pop();
    vp.components[0].pop();
    assert!(build_volume(&mesh, &all(&mesh), &[], std::slice::from_ref(&h), &vp).is_err());
    let open = import("v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n");
    assert!(
        build_volume(
            &open,
            &all(&open),
            &[],
            &[handle(all(&open), IDENTITY, [0.; 3])],
            &volume_params(&open)
        )
        .is_err()
    );
    assert_eq!(mesh, before);
}
#[test]
fn volume_rigid_motion_preserves_signed_volume_and_near_zero_energy_with_free_vertices() {
    use mesh_model::arap_deform::build_volume_with_report;
    let mesh = octahedron();
    let equator: Vec<_> = mesh
        .vertices
        .iter()
        .filter_map(|(&v, p)| (p[2] == 0.).then_some(v))
        .collect();
    let h = handle(
        equator,
        [[-1., 0., 0.], [0., 1., 0.], [0., 0., -1.]],
        [2., 3., 1.],
    );
    let (plan, report) = build_volume_with_report(
        &mesh,
        &all(&mesh),
        &[],
        std::slice::from_ref(&h),
        &volume_params(&mesh),
    )
    .unwrap();
    let out = evaluate_reference(&plan).unwrap();
    for (&v, &p) in &mesh.vertices {
        assert_close(out.vertices[&v], affine(&h, p), 1e-6);
    }
    assert!(report.arap.energy < 1e-20);
    assert!((signed_volume(&out) - 4. / 3.).abs() < 1e-12);
}

#[test]
fn volume_bent_tube_has_many_coupled_free_vertices_and_audited_kkt_residual() {
    use mesh_model::arap_deform::build_volume_with_report;
    let mesh = tube();
    let (pins, mut handles) = finger_handles(&mesh);
    let a = 10f32.to_radians();
    handles[0].matrix = [
        [a.cos(), -a.sin(), 0.],
        [a.sin(), a.cos(), 0.],
        [0., 0., 1.],
    ];
    let (plan, report) =
        build_volume_with_report(&mesh, &all(&mesh), &pins, &handles, &volume_params(&mesh))
            .unwrap();
    let out = evaluate_reference(&plan).unwrap();
    assert!((signed_volume(&out) - signed_volume(&mesh)).abs() < signed_volume(&mesh).abs() * 1e-6);
    assert!(report.arap.linear_residual < 1e-8);
    assert!(report.arap.stationarity_residual < 1e-5);
    for &v in &pins {
        assert_eq!(out.vertices[&v], mesh.vertices[&v]);
    }
    for &v in &handles[0].vertices {
        assert_close(
            out.vertices[&v],
            affine(&handles[0], mesh.vertices[&v]),
            1e-6,
        );
    }
    assert_eq!(out.faces, mesh.faces);
    assert_eq!(out.edges, mesh.edges);
}
#[test]
fn two_closed_components_preserve_their_own_volumes_without_exchanging_volume() {
    use mesh_model::arap_deform::build_volume_with_report;
    let one = octahedron();
    let mut text = String::new();
    let indices: std::collections::BTreeMap<_, _> = one
        .vertices
        .keys()
        .enumerate()
        .map(|(i, &v)| (v, i + 1))
        .collect();
    for offset in [0., 5.] {
        for p in one.vertices.values() {
            text.push_str(&format!("v {} {} {}\n", p[0] + offset, p[1], p[2]));
        }
    }
    for layer in 0..2 {
        for f in one.faces.values() {
            text.push_str(&format!(
                "f {} {} {}\n",
                indices[&f.vertices[0]] + layer * 6,
                indices[&f.vertices[1]] + layer * 6,
                indices[&f.vertices[2]] + layer * 6
            ));
        }
    }
    let mesh = import(&text);
    let mut vp = volume_params(&mesh);
    vp.components = [false, true]
        .map(|right| {
            mesh.vertices
                .iter()
                .filter_map(|(&v, p)| ((p[0] > 2.) == right).then_some(v))
                .collect()
        })
        .to_vec();
    let pins: Vec<_> = mesh
        .vertices
        .iter()
        .filter_map(|(&v, p)| (p[2] == 0.).then_some(v))
        .collect();
    let handles = vec![
        handle(vec![at(&mesh, [0., 0., 1.])], IDENTITY, [0., 0., 0.25]),
        handle(vec![at(&mesh, [5., 0., 1.])], IDENTITY, [0., 0., -0.125]),
    ];
    let (plan, report) =
        build_volume_with_report(&mesh, &all(&mesh), &pins, &handles, &vp).unwrap();
    let out = evaluate_reference(&plan).unwrap();
    assert_close(
        out.vertices[&at(&mesh, [0., 0., -1.])],
        [0., 0., -0.75],
        2e-6,
    );
    assert_close(
        out.vertices[&at(&mesh, [5., 0., -1.])],
        [5., 0., -1.125],
        2e-6,
    );
    assert_eq!(report.components.len(), 2);
    for c in report.components {
        assert!((c.initial_volume - 4. / 3.).abs() < 1e-12);
        assert!(c.represented_relative_error < 1e-6);
    }
    validate(&out).unwrap();
}
