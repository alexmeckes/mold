use mesh_model::*;
use std::collections::{BTreeMap, BTreeSet};
fn fixture() -> (PolyMesh, EdgeId, quad_pole_route::Params) {
    let mesh = obj::import_obj(
        include_str!("../../../docs/examples/pole-route-source.obj"),
        &obj::ImportOptions::default(),
        1,
    )
    .unwrap()
    .mesh;
    let params: quad_pole_route::Params = serde_json::from_str(include_str!(
        "../../../docs/examples/pole-route-params.json"
    ))
    .unwrap();
    let result = queries::evaluate(
        &mesh,
        &queries::Query::EdgeBounds {
            min: [-0.151, 0.999, -0.001],
            max: [1.142, 1.351, 0.001],
            mode: queries::BoundsMode::Contained,
        },
    )
    .unwrap();
    assert_eq!(result.edges.len(), 1);
    (mesh, result.edges[0], params)
}
fn degree(mesh: &PolyMesh, v: VertexId) -> usize {
    mesh.edges
        .values()
        .filter(|e| e.vertices.contains(&v))
        .count()
}
fn at(mesh: &PolyMesh, p: [f32; 3]) -> VertexId {
    *mesh.vertices.iter().find(|(_, q)| **q == p).unwrap().0
}
#[test]
fn two_hops_propagate_one_pair_preserve_fields_and_bound_final_surface() {
    let (mut source, seed, params) = fixture();
    for (&id, f) in &mut source.faces {
        f.material = 7;
        f.shading = FaceShading::Smooth;
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| {
                let p = source.vertices[v];
                [p[0] / 8., p[1] / 8.]
            })
            .collect();
        source.game_attributes.uv1.insert(id, f.corner_uvs.clone());
        source
            .game_attributes
            .colors
            .insert(id, vec![[0.2, 0.4, 0.6, 1.]; 4]);
    }
    let plan = quad_pole_route::build(&source, seed, &params).unwrap();
    assert_eq!(evaluate_reference(&plan).unwrap(), plan.topology);
    assert_eq!(source.vertices, plan.topology.vertices);
    assert_eq!(source.faces.len(), plan.topology.faces.len());
    assert_eq!(source.edges.len(), plan.topology.edges.len());
    let three = at(&source, [-1.15, 0., 0.]);
    let five = at(&source, [-1., -1., 0.]);
    assert_eq!(plan.vertex_roles["pole_3"], vec![three]);
    assert_eq!(plan.vertex_roles["pole_5"], vec![five]);
    assert_eq!(
        (degree(&plan.topology, three), degree(&plan.topology, five)),
        (3, 5)
    );
    for p in [[0., 0., 0.], [-0.15, 1., 0.]] {
        assert_eq!(degree(&plan.topology, at(&source, p)), 4);
    }
    for &v in &plan.vertex_roles["initial_poles"] {
        assert_eq!(degree(&plan.topology, v), 4);
    }
    assert_eq!(plan.output_roles["patch"].len(), 4);
    assert_eq!(plan.output_roles["path"], plan.output_roles["patch"]);
    assert_eq!(plan.edge_roles["path"].len(), 2);
    for (&id, f) in &source.faces {
        if !plan.output_roles["patch"].contains(&id) {
            assert_eq!(plan.topology.faces[&id], *f);
        }
        for (i, v) in plan.topology.faces[&id].vertices.iter().enumerate() {
            let (&owner, old) = source
                .faces
                .iter()
                .find(|(_, f)| f.vertices.contains(v))
                .unwrap();
            let j = old.vertices.iter().position(|x| x == v).unwrap();
            assert_eq!(plan.topology.faces[&id].corner_uvs[i], old.corner_uvs[j]);
            assert_eq!(
                plan.topology.game_attributes.uv1[&id][i],
                source.game_attributes.uv1[&owner][j]
            );
        }
    }
    for ids in plan.edge_roles.values() {
        assert!(ids.iter().all(|id| plan.topology.edges.contains_key(id)));
    }
    for ids in plan.vertex_roles.values() {
        assert!(ids.iter().all(|id| plan.topology.vertices.contains_key(id)));
    }
    // Each independently rotated face pair has exactly its two original ancestors.
    for &id in &plan.output_roles["patch"] {
        assert_eq!(plan.provenance[&id].len(), 2);
    }
    let before = source.clone();
    let mut bad = params.clone();
    bad.steps[1].endpoints[0] = [99.; 3];
    assert!(quad_pole_route::build(&source, seed, &bad).is_err());
    assert_eq!(source, before);
}
#[test]
fn rejects_interrupted_unrelated_ambiguous_and_backtracking_routes() {
    let (source, seed, params) = fixture();
    let mut one = params.clone();
    one.steps.truncate(1);
    assert!(quad_pole_route::build(&source, seed, &one).is_err());
    let mut ambiguous = params.clone();
    ambiguous.anchor_tolerance = 1.;
    ambiguous.steps[0].endpoints = [[0.; 3]; 2];
    assert!(quad_pole_route::build(&source, seed, &ambiguous).is_err());
    let first = character_topology::relocate_quad_poles(&source, seed, 1, 0.01).unwrap();
    let last = &first.topology;
    let inserted = first.edge_roles["relocated"][0];
    let reverse = (1..=2)
        .find_map(|rotation| {
            character_topology::relocate_quad_poles(last, inserted, rotation, 0.01)
                .ok()
                .filter(|p| {
                    p.vertex_roles["pole_5"] == vec![first.vertex_roles["previous_poles"][0]]
                        && p.vertex_roles["pole_3"] == vec![first.vertex_roles["previous_poles"][1]]
                })
                .map(|_| (inserted, rotation))
        })
        .unwrap();
    let mut cycle = params.clone();
    cycle.steps[1] = quad_pole_route::Step {
        endpoints: last.edges[&reverse.0].vertices.map(|v| last.vertices[&v]),
        rotation: reverse.1,
    };
    assert!(
        quad_pole_route::build(&source, seed, &cycle)
            .unwrap_err()
            .to_string()
            .contains("revisit")
    );
    // A valid hop on a separate pair must not be accepted as route continuation.
    let text = include_str!("../../../docs/examples/pole-route-source.obj");
    let vertex_lines: Vec<_> = text.lines().filter(|l| l.starts_with("v ")).collect();
    let face_lines: Vec<_> = text.lines().filter(|l| l.starts_with("f ")).collect();
    let mut doubled = vertex_lines.join("\n") + "\n";
    for line in &vertex_lines {
        let p: Vec<f32> = line
            .split_whitespace()
            .skip(1)
            .map(|x| x.parse().unwrap())
            .collect();
        doubled.push_str(&format!("v {} {} {}\n", p[0] + 20., p[1], p[2]));
    }
    doubled.push_str(&(face_lines.join("\n") + "\n"));
    for line in face_lines {
        let ids: Vec<String> = line
            .split_whitespace()
            .skip(1)
            .map(|x| (x.parse::<usize>().unwrap() + vertex_lines.len()).to_string())
            .collect();
        doubled.push_str(&format!("f {}\n", ids.join(" ")));
    }
    let two = obj::import_obj(&doubled, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    let q = queries::evaluate(
        &two,
        &queries::Query::EdgeBounds {
            min: [-0.151, 0.999, -0.001],
            max: [1.142, 1.351, 0.001],
            mode: queries::BoundsMode::Contained,
        },
    )
    .unwrap();
    let mut unrelated = params.clone();
    unrelated.steps[1] = params.steps[0].clone();
    for p in &mut unrelated.steps[1].endpoints {
        p[0] += 20.;
    }
    assert!(
        quad_pole_route::build(&two, q.edges[0], &unrelated)
            .unwrap_err()
            .to_string()
            .contains("same pole pair")
    );
    let mut protected = source.clone();
    let a = at(&protected, [-1., -1., 0.]);
    let b = at(&protected, [-2., -1., 0.]);
    let edge = *protected
        .edges
        .iter()
        .find(|(_, e)| e.vertices.contains(&a) && e.vertices.contains(&b))
        .unwrap()
        .0;
    protected.edges.get_mut(&edge).unwrap().crease = 1.;
    assert!(character_topology::relocate_quad_poles(&protected, seed, 1, 0.01).is_ok());
    assert!(quad_pole_route::build(&protected, seed, &params).is_err());
    // Independent endpoint states identify exactly the intended initial and final defects.
    let degrees: BTreeMap<_, _> = source
        .vertices
        .keys()
        .map(|&v| (v, degree(&source, v)))
        .collect();
    let defects: BTreeSet<_> = degrees
        .iter()
        .filter(|(_, d)| **d == 3 || **d == 5)
        .map(|(&v, _)| v)
        .collect();
    assert!(
        first.vertex_roles["previous_poles"]
            .iter()
            .all(|v| defects.contains(v))
    );
}

#[test]
fn curved_two_hop_surface_bound_is_enforced() {
    let (mut source, seed, mut params) = fixture();
    // Bilinear depth gives nonplanar represented source quads, while preserving
    // a strictly convex XY layout and the same two-hop combinatorial corridor.
    for p in source.vertices.values_mut() {
        p[2] = 0.01 * p[0] * p[1];
    }
    for f in source.faces.values_mut() {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    }
    for step in &mut params.steps {
        for p in &mut step.endpoints {
            p[2] = 0.01 * p[0] * p[1];
        }
    }
    params.max_distance = 0.1;
    let plan = quad_pole_route::build(&source, seed, &params).unwrap();
    assert_eq!(plan.topology.vertices, source.vertices);
    assert_eq!(plan.output_roles["patch"].len(), 4);
    params.max_distance = 0.000001;
    assert!(quad_pole_route::build(&source, seed, &params).is_err());
}
