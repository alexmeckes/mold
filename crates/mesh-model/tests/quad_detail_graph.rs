use mesh_model::{
    quad_detail_graph::{Node, Params},
    *,
};
use std::collections::{BTreeMap, BTreeSet};

fn grid() -> PolyMesh {
    let mut obj = String::new();
    for y in -3..=3 {
        for x in -3..=3 {
            obj.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for y in 0..6 {
        for x in 0..6 {
            let a = y * 7 + x + 1;
            obj.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 8, a + 7));
        }
    }
    obj::import_obj(&obj, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh
}
fn vertex(m: &PolyMesh, p: [f32; 3]) -> VertexId {
    *m.vertices.iter().find(|(_, q)| **q == p).unwrap().0
}
fn graph(m: &PolyMesh, arms: &[[f32; 3]]) -> (Vec<EdgeId>, Params) {
    let center = vertex(m, [0., 0., 0.]);
    let tips = arms.iter().map(|p| vertex(m, *p)).collect::<Vec<_>>();
    let edges = tips
        .iter()
        .map(|v| {
            *m.edges
                .iter()
                .find(|(_, e)| e.vertices.contains(v) && e.vertices.contains(&center))
                .unwrap()
                .0
        })
        .collect();
    let nodes = std::iter::once(center)
        .chain(tips)
        .map(|v| Node {
            vertex: v,
            depth: -0.1,
            width: None,
        })
        .collect();
    (
        edges,
        Params {
            width: 0.4,
            nodes,
            subdivisions: 4,
            max_displacement: 0.2,
        },
    )
}
fn apply(m: &PolyMesh, edges: Vec<EdgeId>, params: Params) -> OperationPlan {
    plan(m, &Operation::QuadDetailGraph { edges, params }).unwrap()
}
fn edge_owners(m: &PolyMesh) -> BTreeMap<[VertexId; 2], usize> {
    let mut result = BTreeMap::new();
    for f in m.faces.values() {
        for i in 0..4 {
            let mut p = [f.vertices[i], f.vertices[(i + 1) % 4]];
            p.sort();
            *result.entry(p).or_default() += 1;
        }
    }
    result
}
#[test]
fn t_and_x_refine_one_attached_disk_without_branch_overdepth() {
    for arms in [
        vec![[-1., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
        vec![[-1., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., -1., 0.]],
    ] {
        let source = grid();
        let (edges, params) = graph(&source, &arms);
        let p = apply(&source, edges, params);
        let out = evaluate_reference(&p).unwrap();
        validate(&out).unwrap();
        assert_eq!(out.faces.len(), 36 * 16);
        assert_eq!(out.vertices.len(), 25 * 25);
        assert!(out.faces.values().all(|f| f.vertices.len() == 4));
        assert!(edge_owners(&out).values().all(|n| *n == 1 || *n == 2));
        assert_eq!(
            out.vertices.len() as isize - out.edges.len() as isize + out.faces.len() as isize,
            1
        );
        let center = vertex(&source, [0., 0., 0.]);
        assert!((out.vertices[&center][2] + 0.1).abs() < 1e-7);
        assert!(
            out.vertices
                .values()
                .all(|v| v[2] >= -0.10000001 && v[2] <= 0.)
        );
        assert_eq!(p.vertex_roles["junctions"], vec![center]);
        assert!(!p.output_roles["junctions"].is_empty());
        assert_eq!(p.edge_roles["graph"].len(), arms.len() * 4);
        for (pair, n) in edge_owners(&out) {
            if n == 1 {
                for v in pair {
                    assert_eq!(out.vertices[&v][2], 0.);
                }
            }
        }
        for (id, v) in &source.vertices {
            if v[0].abs() == 3. || v[1].abs() == 3. {
                assert_eq!(out.vertices[id], *v);
            }
        }
    }
}
#[test]
fn signed_depth_and_variable_width_follow_independent_smoothstep_samples() {
    let source = grid();
    let (edges, mut params) = graph(&source, &[[-1., 0., 0.], [1., 0., 0.], [0., 1., 0.]]);
    for n in &mut params.nodes {
        n.depth = 0.12;
        n.width = Some(0.45);
        if source.vertices[&n.vertex][0] == -1. {
            n.depth = -0.12;
            n.width = Some(0.3);
        }
    }
    let out = evaluate_reference(&apply(&source, edges, params)).unwrap();
    let at = |x: f32, y: f32| {
        out.vertices
            .values()
            .find(|p| p[0] == x && p[1] == y)
            .unwrap()[2] as f64
    };
    let s = 0.25_f64.powi(2) * (3. - 2. * 0.25);
    let depth = -0.12 + 0.24 * s;
    let width = 0.3 + 0.15 * s;
    assert!((at(-0.75, 0.) - depth).abs() < 1e-7);
    assert!((at(-0.75, 0.25) - depth * (1. - (0.25 / width).powi(2)).powi(2)).abs() < 1e-7);
    assert!((at(0., 0.) - 0.12).abs() < 1e-7);
    assert!(out.vertices.values().any(|p| p[2] < 0.));
    assert!(out.vertices.values().any(|p| p[2] > 0.));
}
#[test]
fn genuine_nonorthogonal_y_uses_a_valence_three_quad_source_star() {
    let root3 = 3_f64.sqrt();
    let points = [
        [0., 0., 0.],
        [1., 0., 0.],
        [-0.5, root3 / 2., 0.],
        [-0.5, -root3 / 2., 0.],
        [0.5, root3 / 2., 0.],
        [-1., 0., 0.],
        [0.5, -root3 / 2., 0.],
    ];
    let mut text = String::new();
    for p in points {
        text.push_str(&format!("v {} {} {}\n", p[0], p[1], p[2]));
    }
    text.push_str("f 1 2 5 3\nf 1 3 6 4\nf 1 4 7 2\n");
    let coarse = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    let faces = coarse.faces.keys().copied().collect();
    let source = evaluate_reference(
        &plan(&coarse, &Operation::SubdivideFaces { faces, segments: 2 }).unwrap(),
    )
    .unwrap();
    let center = vertex(&source, [0., 0., 0.]);
    let edges = source
        .edges
        .iter()
        .filter(|(_, e)| e.vertices.contains(&center))
        .map(|(e, _)| *e)
        .collect::<Vec<_>>();
    assert_eq!(edges.len(), 3);
    let vertices = edges
        .iter()
        .flat_map(|e| source.edges[e].vertices)
        .collect::<BTreeSet<_>>();
    let nodes = vertices
        .into_iter()
        .map(|vertex| Node {
            vertex,
            depth: -0.02,
            width: None,
        })
        .collect();
    let p = apply(
        &source,
        edges,
        Params {
            width: 0.12,
            nodes,
            subdivisions: 4,
            max_displacement: 0.05,
        },
    );
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(out.faces.len(), 12 * 16);
    validate(&out).unwrap();
    assert_eq!(
        out.edges
            .values()
            .filter(|e| e.vertices.contains(&center))
            .count(),
        3
    );
    assert!((out.vertices[&center][2] + 0.02).abs() < 1e-7);
}
#[test]
fn invalid_graph_controls_and_boundary_support_reject_without_mutation() {
    let source = grid();
    let saved = source.clone();
    let (edges, params) = graph(&source, &[[-1., 0., 0.], [1., 0., 0.], [0., 1., 0.]]);
    let mut bad = params.clone();
    bad.nodes.pop();
    assert!(
        plan(
            &source,
            &Operation::QuadDetailGraph {
                edges: edges.clone(),
                params: bad
            }
        )
        .is_err()
    );
    let mut bad = params.clone();
    bad.width = 4.;
    assert!(
        plan(
            &source,
            &Operation::QuadDetailGraph {
                edges: edges.clone(),
                params: bad
            }
        )
        .is_err()
    );
    let mut bad = params.clone();
    bad.nodes[0].depth = 0.3;
    assert!(
        plan(
            &source,
            &Operation::QuadDetailGraph {
                edges: edges.clone(),
                params: bad
            }
        )
        .is_err()
    );
    let mut bad = params.clone();
    bad.subdivisions = 5;
    assert!(plan(&source, &Operation::QuadDetailGraph { edges, params: bad }).is_err());
    assert_eq!(source, saved);
}
#[test]
fn fields_edge_policies_and_disconnected_component_are_preserved() {
    let mut source = grid();
    for (&id, f) in &mut source.faces {
        f.material = (id.0 % 3) as u32;
        f.shading = FaceShading::Smooth;
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| {
                let p = source.vertices[v];
                [p[0], p[1]]
            })
            .collect();
        source.game_attributes.uv1.insert(
            id,
            f.corner_uvs
                .iter()
                .map(|p| [2. * p[0], 2. * p[1]])
                .collect(),
        );
        source
            .game_attributes
            .colors
            .insert(id, vec![[0.2, 0.4, 0.6, 1.]; 4]);
    }
    // An unrelated face carries its own IDs and fields through the graph edit.
    let mut vertices = vec![];
    for p in [[10., 0., 0.], [11., 0., 0.], [11., 1., 0.], [10., 1., 0.]] {
        let v = VertexId(source.next_id);
        source.next_id += 1;
        source.vertices.insert(v, p);
        vertices.push(v);
    }
    let outside = FaceId(source.next_id);
    source.next_id += 1;
    source.faces.insert(
        outside,
        PolyFace {
            vertices: vertices.clone(),
            corner_uvs: vec![[0., 0.]; 4],
            material: 17,
            shading: FaceShading::Flat,
            quad_diagonal: None,
            hole_starts: vec![],
            hole_names: vec![],
        },
    );
    for i in 0..4 {
        let e = EdgeId(source.next_id);
        source.next_id += 1;
        source.edges.insert(
            e,
            PolyEdge {
                vertices: [vertices[i], vertices[(i + 1) % 4]],
                seam: false,
                crease: 0.,
            },
        );
    }
    let (edges, params) = graph(&source, &[[-1., 0., 0.], [1., 0., 0.], [0., 1., 0.]]);
    source.edges.get_mut(&edges[0]).unwrap().seam = true;
    source.edges.get_mut(&edges[0]).unwrap().crease = 0.75;
    validate(&source).unwrap();
    let p = apply(&source, edges, params);
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(out.faces[&outside], source.faces[&outside]);
    for v in vertices {
        assert_eq!(out.vertices[&v], source.vertices[&v]);
    }
    assert_eq!(
        out.edges
            .values()
            .filter(|e| e.seam && e.crease == 0.75)
            .count(),
        4
    );
    for f in &p.output_roles["faces"] {
        let parent = &source.faces[&p.provenance[f][0]];
        let child = &out.faces[f];
        assert_eq!(child.material, parent.material);
        assert_eq!(child.shading, parent.shading);
        assert_eq!(out.game_attributes.colors[f], vec![[0.2, 0.4, 0.6, 1.]; 4]);
        for (i, v) in child.vertices.iter().enumerate() {
            let position = out.vertices[v];
            assert_eq!(child.corner_uvs[i], [position[0], position[1]]);
            assert_eq!(
                out.game_attributes.uv1[f][i],
                [2. * position[0], 2. * position[1]]
            );
        }
    }
}
fn error(source: &PolyMesh, edges: Vec<EdgeId>, params: Params) -> String {
    plan(source, &Operation::QuadDetailGraph { edges, params })
        .err()
        .unwrap()
        .to_string()
}
#[test]
fn topology_selection_and_resource_contracts_reject() {
    let source = grid();
    let (edges, params) = graph(&source, &[[-1., 0., 0.], [1., 0., 0.], [0., 1., 0.]]);
    let mut missing = edges.clone();
    missing[0] = EdgeId(u64::MAX);
    assert!(error(&source, missing, params.clone()).contains("missing"));
    let mut duplicate = edges.clone();
    duplicate[0] = duplicate[1];
    assert!(error(&source, duplicate, params.clone()).contains("distinct"));
    let mut duplicate = params.clone();
    duplicate.nodes[1] = duplicate.nodes[0].clone();
    assert!(error(&source, edges.clone(), duplicate).contains("distinct"));
    let mut wrong = params.clone();
    wrong.nodes[1].vertex = VertexId(u64::MAX);
    assert!(error(&source, edges.clone(), wrong).contains("every graph vertex"));
    assert!(error(&source, edges[..2].to_vec(), params.clone()).contains("junction"));
    let mut disconnected = edges.clone();
    let a = vertex(&source, [1., 1., 0.]);
    let b = vertex(&source, [2., 1., 0.]);
    disconnected.push(
        *source
            .edges
            .iter()
            .find(|(_, e)| e.vertices.contains(&a) && e.vertices.contains(&b))
            .unwrap()
            .0,
    );
    assert!(error(&source, disconnected, params.clone()).contains("connected"));
    let mut boundary_edges = edges.clone();
    let mut boundary_params = params.clone();
    for y in 1..3 {
        let a = vertex(&source, [0., y as f32, 0.]);
        let b = vertex(&source, [0., (y + 1) as f32, 0.]);
        boundary_edges.push(
            *source
                .edges
                .iter()
                .find(|(_, e)| e.vertices.contains(&a) && e.vertices.contains(&b))
                .unwrap()
                .0,
        );
        boundary_params.nodes.push(Node {
            vertex: b,
            depth: -0.1,
            width: None,
        });
    }
    assert!(error(&source, boundary_edges, boundary_params).contains("interior"));
    let mut nonplanar = source.clone();
    for p in nonplanar.vertices.values_mut() {
        p[2] = 0.1 * p[0].abs();
    }
    assert!(error(&nonplanar, edges.clone(), params.clone()).contains("one plane"));
    let mut oversized = params.clone();
    oversized.subdivisions = 16;
    assert!(error(&source, edges.clone(), oversized).contains("result"));
    let mut represented = params;
    represented.max_displacement = 0.1;
    assert!(error(&source, edges, represented).contains("represented displacement"));
}
#[test]
fn opposite_sign_overlap_is_bounded_symmetric_and_boundary_cancellation_cannot_bypass_clearance() {
    let source = grid();
    let (edges, mut params) = graph(&source, &[[-1., 0., 0.], [1., 0., 0.], [0., 1., 0.]]);
    params.subdivisions = 8;
    for n in &mut params.nodes {
        let p = source.vertices[&n.vertex];
        n.depth = if p[0] < 0. {
            0.12
        } else if p[1] > 0. {
            -0.12
        } else {
            0.
        };
    }
    let out = evaluate_reference(&apply(&source, edges.clone(), params.clone())).unwrap();
    let at = |x: f32, y: f32| {
        out.vertices
            .values()
            .find(|p| p[0] == x && p[1] == y)
            .unwrap()[2] as f64
    };
    assert!(at(-0.25, 0.25).abs() < 1e-10);
    let a = at(-0.25, 0.125);
    let b = at(-0.125, 0.25);
    assert!(a > 0. && b < 0.);
    assert!((a + b).abs() < 1e-9);
    assert!((a - b).abs() < 0.04);
    assert!(out.vertices.values().all(|p| p[2].abs() <= 0.12000001));
    params.width = 4.;
    for n in &mut params.nodes {
        n.depth = 0.;
    }
    // Zero heights cancel identically, but support still violates the invariant.
    assert!(error(&source, edges, params).contains("support must clear"));
}
#[test]
fn graph_roles_are_exact_ancestry_on_a_narrow_quad_row() {
    // The nearby unselected row lies inside the former spatial role tolerance.
    // Dyadic coordinates and zero relief isolate ancestry from shape rounding.
    let ys = [-3., -2., -1., 0., 2_f64.powi(-20), 1., 2., 3.];
    let mut text = String::new();
    for y in ys {
        for x in -3..=3 {
            text.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for y in 0..ys.len() - 1 {
        for x in 0..6 {
            let a = y * 7 + x + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 8, a + 7));
        }
    }
    let source = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    let (edges, mut params) = graph(&source, &[[-1., 0., 0.], [1., 0., 0.], [0., -1., 0.]]);
    for n in &mut params.nodes {
        n.depth = 0.;
    }
    let p = apply(&source, edges.clone(), params);
    for (i, original) in edges.iter().enumerate() {
        let descendants = &p.edge_roles[&format!("graph_{i}")];
        assert_eq!(descendants.len(), 4);
        let mut degrees = BTreeMap::new();
        for edge in descendants {
            for v in p.topology.edges[edge].vertices {
                *degrees.entry(v).or_insert(0) += 1;
            }
        }
        let endpoints = degrees
            .iter()
            .filter(|(_, degree)| **degree == 1)
            .map(|(v, _)| *v)
            .collect::<BTreeSet<_>>();
        assert_eq!(
            endpoints,
            source.edges[original].vertices.into_iter().collect()
        );
        assert!(degrees.values().all(|degree| *degree == 1 || *degree == 2));
        if i < 2 {
            assert!(degrees.keys().all(|v| p.topology.vertices[v][1] == 0.));
        }
    }
    assert_eq!(p.edge_roles["graph"].len(), 12);
}
