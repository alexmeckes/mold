use mesh_model::{
    quad_profile_network::{self, Cap, Params, RefinedParams},
    *,
};
fn fixture() -> (PolyMesh, Vec<FaceId>, Vec<EdgeId>) {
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
fn params() -> RefinedParams {
    RefinedParams {
        profile: Params {
            width: 0.3125,
            floor_width: 0.25,
            depth: 0.25,
            support: vec![],
            max_displacement: 0.3,
            stations: vec![],
            cap: Cap::Taper { length: 0.25 },
        },
        floor_collar: 0.0625,
        shoulder_collar: 0.03125,
        cap_pole: Some(0.5),
    }
}

fn refined(mesh: &PolyMesh, faces: &[FaceId], edges: &[EdgeId], fraction: f64) -> OperationPlan {
    let mut controls = params();
    controls.cap_pole = Some(fraction);
    quad_profile_network::build_refined(mesh, faces, edges, &controls).unwrap()
}
fn subdivide(mesh: &PolyMesh) -> PolyMesh {
    evaluate_reference(
        &plan(
            mesh,
            &Operation::Subdivide {
                faces: mesh.faces.keys().copied().collect(),
            },
        )
        .unwrap(),
    )
    .unwrap()
}
fn crease_rails(plan: &mut OperationPlan) {
    for role in ["profile_0", "profile_1"] {
        for edge in &plan.edge_roles[role] {
            plan.topology.edges.get_mut(edge).unwrap().crease = 1.;
        }
    }
}
#[test]
fn authored_cap_pole_changes_actual_finite_surface_with_exact_crease_rails() {
    let (mesh, faces, edges) = fixture();
    let mut a = refined(&mesh, &faces, &edges, 0.375);
    let mut b = refined(&mesh, &faces, &edges, 0.625);
    crease_rails(&mut a);
    crease_rails(&mut b);
    let af = subdivide(&a.topology);
    let bf = subdivide(&b.topology);
    assert_eq!(af.faces, bf.faces);
    assert_eq!(af.edges, bf.edges);
    let mut maximum: f64 = 0.;
    for id in &a.vertex_roles["cap_poles"] {
        let delta = (0..3)
            .map(|k| (f64::from(af.vertices[id][k]) - f64::from(bf.vertices[id][k])).powi(2))
            .sum::<f64>()
            .sqrt();
        maximum = maximum.max(delta);
    }
    assert!(
        maximum > 0.01,
        "pole control must change the actual finite surface"
    );
    for role in ["profile_0", "profile_1"] {
        for v in &a.vertex_roles[role] {
            assert_eq!(a.topology.vertices[v], b.topology.vertices[v]);
            assert_eq!(af.vertices[v], bf.vertices[v]);
        }
        for e in &a.edge_roles[role] {
            let endpoints = a.topology.edges[e].vertices;
            let neighbors = |v| {
                af.edges
                    .values()
                    .filter(|edge| edge.vertices.contains(&v))
                    .flat_map(|edge| edge.vertices)
                    .filter(|n| *n != v)
                    .collect::<std::collections::BTreeSet<_>>()
            };
            let first = neighbors(endpoints[0]);
            let second = neighbors(endpoints[1]);
            let common = first.intersection(&second).copied().collect::<Vec<_>>();
            assert_eq!(common.len(), 1);
            assert_eq!(af.vertices[&common[0]], bf.vertices[&common[0]]);
        }
    }
}
#[test]
fn one_refined_taper_disk_fairs_while_exactly_retaining_profile_rails() {
    let (mesh, faces, edges) = fixture();
    let mut cage = refined(&mesh, &faces, &edges, 0.375);
    crease_rails(&mut cage);
    // The named taper output contains both disconnected ends. A geometric
    // half-space selects one six-face disk without generated numeric IDs.
    let cap = cage.output_roles["tapers"]
        .iter()
        .copied()
        .filter(|f| {
            cage.topology.faces[f]
                .vertices
                .iter()
                .all(|v| cage.topology.vertices[v][1] >= -1.625)
        })
        .collect::<Vec<_>>();
    assert_eq!(cap.len(), 6);
    let (fair, report) = subdivision_crease_fair::build_with_report(
        &cage.topology,
        &cap,
        &[],
        &subdivision_crease_fair::Params {
            strength: 1.,
            iterations: 256,
            tolerance: 0.00001,
            max_displacement: 0.05,
        },
    )
    .unwrap();
    assert!(report.bending < report.initial_bending * 0.99);
    assert!(!fair.vertex_roles["moved"].is_empty());
    assert_eq!(fair.topology.faces, cage.topology.faces);
    assert_eq!(fair.topology.edges, cage.topology.edges);
    let before = subdivide(&cage.topology);
    let after = subdivide(&fair.topology);
    for role in ["profile_0", "profile_1"] {
        for v in &cage.vertex_roles[role] {
            assert_eq!(fair.topology.vertices[v], cage.topology.vertices[v]);
            assert_eq!(before.vertices[v], after.vertices[v]);
        }
    }
}
