use mesh_model::branch_surface::BranchSurfaceParams;
use mesh_model::quad_shell::QuadShellParams;
use mesh_model::variable_shell::ShellPlacement;
use mesh_model::*;
use std::collections::{BTreeMap, BTreeSet};

fn fixture() -> (PolyMesh, [Vec<EdgeId>; 3], BranchSurfaceParams) {
    let mut mesh = PolyMesh::default();
    let dirs = [[1., 0., 0.], [-0.5, 0.8660254, 0.], [-0.5, -0.8660254, 0.]];
    let mut loops = [vec![], vec![], vec![]];
    let mut anchors = [[0.; 3]; 3];
    for i in 0..3 {
        let d = dirs[i];
        let cp = [2., 2.3333333, 2.6666667, 3.].map(|r| d.map(|x| x * r));
        let p = plan(
            &mesh,
            &Operation::Game(game::GameOperation::Create {
                surface: game::Surface::BezierSweep {
                    control_points: cp,
                    segments: 1,
                    sides: 4,
                    radius: [0.5; 2],
                    width: [0.5; 2],
                    roll: [0.; 2],
                    up: [0., 0., 1.],
                    capped: false,
                },
                origin: [0.; 3],
                material: i as u32 + 1,
            }),
        )
        .unwrap();
        mesh = evaluate_reference(&p).unwrap();
        anchors[i] = [2. * d[0], 2. * d[1], 0.5];
        loops[i] = mesh
            .edges
            .iter()
            .filter(|(_, e)| {
                e.vertices.iter().all(|v| {
                    let p = mesh.vertices[v];
                    (p[0] * d[0] + p[1] * d[1] - 2.).abs() < 1e-5
                })
            })
            .map(|(&id, _)| id)
            .collect();
    }
    let params = BranchSurfaceParams {
        anchors,
        anchor_tolerance: 0.01,
        segments: 3,
        junction_paths: [
            vec![[0., 0., 0.5], [0.5, -0.8660254, 0.], [0., 0., -0.5]],
            vec![[0., 0., 0.5], [0.5, 0.8660254, 0.], [0., 0., -0.5]],
            vec![[0., 0., 0.5], [-1., 0., 0.], [0., 0., -0.5]],
        ],
    };
    (mesh, loops, params)
}
fn operation(loops: &[Vec<EdgeId>; 3], params: BranchSurfaceParams) -> Operation {
    Operation::BranchSurface {
        first: loops[0].clone(),
        second: loops[1].clone(),
        third: loops[2].clone(),
        params,
    }
}
#[test]
fn y_junction_preserves_ports_and_publishes_one_all_quad_pair_of_pants() {
    let (source, loops, params) = fixture();
    let before = source.clone();
    let p = plan(&source, &operation(&loops, params)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    validate(&out).unwrap();
    assert_eq!(source, before);
    assert_eq!(p.output_roles["faces"].len(), 36);
    assert_eq!(out.faces.len(), 48);
    assert!(
        out.faces
            .values()
            .all(|f| f.vertices.len() == 4 && f.quad_diagonal.is_some())
    );
    for (&id, f) in &source.faces {
        assert_eq!(&out.faces[&id], f);
    }
    for (&id, p) in &source.vertices {
        assert_eq!(&out.vertices[&id], p);
    }
    for (&id, e) in &source.edges {
        assert_eq!(&out.edges[&id], e);
    }
    for vertex in &p.vertex_roles["junction_ends"] {
        assert_eq!(
            out.edges
                .values()
                .filter(|edge| edge.vertices.contains(vertex))
                .count(),
            6,
        );
        assert_eq!(
            out.faces
                .values()
                .filter(|face| face.vertices.contains(vertex))
                .count(),
            6,
        );
    }
    // Euler characteristic -1 is independent of construction counts and catches
    // disconnected bridges, missing seam welds and accidental genus additions.
    assert_eq!(
        out.vertices.len() as isize - out.edges.len() as isize + out.faces.len() as isize,
        -1
    );
    let mut incident = BTreeMap::<[VertexId; 2], Vec<FaceId>>::new();
    for (&id, f) in &out.faces {
        for (i, j) in f.boundary_corner_pairs().unwrap() {
            let mut pair = [f.vertices[i], f.vertices[j]];
            pair.sort();
            incident.entry(pair).or_default().push(id);
        }
    }
    assert_eq!(incident.values().filter(|x| x.len() == 1).count(), 12);
    let mut seen = BTreeSet::new();
    let mut stack = vec![*out.faces.keys().next().unwrap()];
    while let Some(f) = stack.pop() {
        if !seen.insert(f) {
            continue;
        }
        let f = &out.faces[&f];
        for (i, j) in f.boundary_corner_pairs().unwrap() {
            let mut pair = [f.vertices[i], f.vertices[j]];
            pair.sort();
            stack.extend(incident[&pair].iter().copied());
        }
    }
    assert_eq!(seen.len(), out.faces.len());
    for (i, port) in loops.iter().enumerate() {
        assert_eq!(p.edge_roles[&format!("seam.{i}")].len(), 2);
        assert_eq!(&p.edge_roles[&format!("port.{i}")], port);
    }
    // A downstream shell can consume the entire connected Y sheet without
    // converting the authored branch quads into triangle polygons.
    let shell = plan(
        &out,
        &Operation::QuadShell {
            faces: out.faces.keys().copied().collect(),
            params: QuadShellParams {
                thickness: 0.16,
                placement: ShellPlacement::Outward,
                weights: vec![],
            },
        },
    )
    .unwrap();
    let closed = evaluate_reference(&shell).unwrap();
    validate(&closed).unwrap();
    assert!(closed.faces.values().all(|f| f.vertices.len() == 4));
    assert_eq!(shell.output_roles["rim"].len(), 12);
}
#[test]
fn invalid_correspondence_overlaps_bounds_and_guides_are_atomic() {
    let (source, loops, params) = fixture();
    let before = source.clone();
    let mut cases = Vec::new();
    let mut p = params.clone();
    p.junction_paths[1][0][2] += 0.01;
    cases.push(operation(&loops, p));
    let mut p = params.clone();
    p.junction_paths[1] = p.junction_paths[0].clone();
    cases.push(operation(&loops, p));
    let mut p = params.clone();
    p.junction_paths[0][1] = p.junction_paths[0][0];
    cases.push(operation(&loops, p));
    let mut p = params.clone();
    p.segments = 17;
    cases.push(operation(&loops, p));
    let mut p = params.clone();
    p.anchors[0] = [100.; 3];
    cases.push(operation(&loops, p));
    let mut p = params.clone();
    p.junction_paths[0][1][0] = 1e20;
    cases.push(operation(&loops, p));
    let mut l = loops.clone();
    l[1] = l[0].clone();
    cases.push(operation(&l, params.clone()));
    let mut l = loops.clone();
    l[2].pop();
    cases.push(operation(&l, params));
    for op in cases {
        assert!(plan(&source, &op).is_err());
        assert_eq!(source, before);
    }
}

#[test]
fn collar_fields_follow_exact_owner_endpoints_and_policies() {
    let (mut source, loops, params) = fixture();
    for (&id, f) in &source.faces {
        source.game_attributes.uv1.insert(id, f.corner_uvs.clone());
        source.game_attributes.colors.insert(
            id,
            (0..4)
                .map(|i| [i as f32 / 4., id.0 as f32 / 100., 0.5, 1.])
                .collect(),
        );
    }
    let p = plan(&source, &operation(&loops, params)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    for i in 0..3 {
        let vertices = &p.vertex_roles[&format!("port.{i}")];
        for (sample, &id) in p.output_roles[&format!("port.{i}.faces")]
            .iter()
            .enumerate()
        {
            let k = sample % 4;
            let j = (k + 1) % 4;
            let owner = p.provenance[&id][0];
            let parent = &source.faces[&owner];
            let sample_color = |v| {
                source.game_attributes.colors[&owner]
                    [parent.vertices.iter().position(|x| *x == v).unwrap()]
            };
            assert_eq!(
                out.game_attributes.colors[&id],
                vec![
                    sample_color(vertices[j]),
                    sample_color(vertices[k]),
                    sample_color(vertices[k]),
                    sample_color(vertices[j])
                ]
            );
            assert_eq!(out.game_attributes.uv1[&id], out.faces[&id].corner_uvs);
            assert_eq!(out.faces[&id].material, parent.material);
            assert_eq!(out.faces[&id].shading, parent.shading);
        }
    }
    for (&id, edge) in &source.edges {
        assert_eq!(&out.edges[&id], edge);
    }
    for (&id, edge) in &out.edges {
        if !source.edges.contains_key(&id) {
            assert!(edge.seam);
            assert_eq!(edge.crease, 0.);
        }
    }
}
