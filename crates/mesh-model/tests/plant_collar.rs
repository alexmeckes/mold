use mesh_model::{branch_graph::BranchGraphParams, root_flare::*, *};
use std::collections::{BTreeMap, BTreeSet};
fn graph() -> BranchGraphParams {
    serde_json::from_str(r#"{"radial_segments":8,"collar_segments":3,"material":6,"nodes":[{"name":"root","position":[0,0,0.5],"kind":"terminal","radius":0.35,"cap":false},{"name":"fork_a","position":[0,0,3],"kind":"fork","normal":[0,1,0],"radius":0.25},{"name":"fork_b","position":[-4,0,7],"kind":"fork","normal":[1,1,1],"radius":0.25},{"name":"tip_a","position":[3,0,5.5],"kind":"terminal","radius":0.12,"cap":true},{"name":"tip_b","position":[-7,3,7],"kind":"terminal","radius":0.1,"cap":true},{"name":"tip_c","position":[-4,-3,10],"kind":"terminal","radius":0.1,"cap":true}],"edges":[{"name":"trunk","start":"root","end":"fork_a","stations":[{"center":[0,0,0.5],"radius":0.35,"up":[0,1,0]},{"center":[0,0,1],"radius":0.3,"up":[0,1,0]},{"center":[0,0,2],"radius":0.25,"up":[0,1,0]}]},{"name":"arm_a","start":"fork_a","end":"tip_a","stations":[{"center":[1,0,4],"radius":0.25,"up":[0,1,0]},{"center":[2,0,5],"radius":0.2,"up":[0,1,0]},{"center":[3,0,5.5],"radius":0.12,"up":[0,1,0]}]},{"name":"stem","start":"fork_a","end":"fork_b","stations":[{"center":[-1,0,4],"radius":0.25,"up":[0,1,0]},{"center":[-2,0,5],"radius":0.22,"up":[0.5,1,0.5]},{"center":[-3,0,6],"radius":0.25,"up":[1,1,1]}]},{"name":"arm_b","start":"fork_b","end":"tip_b","stations":[{"center":[-5,1,7],"radius":0.25,"up":[1,1,1]},{"center":[-6,2,7],"radius":0.2,"up":[1,1,1]},{"center":[-7,3,7],"radius":0.1,"up":[1,1,1]}]},{"name":"arm_c","start":"fork_b","end":"tip_c","stations":[{"center":[-4,-1,8],"radius":0.25,"up":[1,1,1]},{"center":[-4,-2,9],"radius":0.2,"up":[1,1,1]},{"center":[-4,-3,10],"radius":0.1,"up":[1,1,1]}]}]}"#).unwrap()
}
fn fixture(radius: f64) -> (PolyMesh, Operation) {
    let mut graph = graph();
    for n in &mut graph.nodes {
        if n.name == "root"
            && let mesh_model::branch_graph::BranchGraphNodeKind::Terminal { radius: r, .. } =
                &mut n.kind
        {
            *r = radius;
        }
    }
    graph
        .edges
        .iter_mut()
        .find(|e| e.name == "trunk")
        .unwrap()
        .stations[0]
        .radius = radius;
    let a = plan(
        &PolyMesh::default(),
        &Operation::BranchGraph { params: graph },
    )
    .unwrap();
    let first = a.edge_roles["node.root.collar"].clone();
    let p = RootFlareParams {
        origin: [0.; 3],
        height: 0.25,
        trunk_radius: radius,
        base_radius: 0.6,
        rotation: 0.,
        radial_segments: 8,
        height_segments: 4,
        lobes: vec![RootFlareLobe {
            angle: 0.,
            reach: 0.15,
            angular_width: std::f64::consts::PI / 4.,
        }],
        cap_top: false,
        material: 7,
    };
    let b = plan(&a.topology, &Operation::RootFlare { params: p }).unwrap();
    let second = b.edge_roles["collar"].clone();
    let mut source = evaluate_reference(&b).unwrap();
    for (&id, face) in &source.faces {
        source
            .game_attributes
            .uv1
            .insert(id, face.corner_uvs.clone());
        source
            .game_attributes
            .colors
            .insert(id, vec![[0.2, 0.4, 0.6, 1.]; face.vertices.len()]);
    }
    for edge in source.edges.values_mut() {
        edge.crease = 0.25;
    }
    let op = Operation::CurvedBridge {
        first: second,
        second: first,
        first_anchor: [0., radius as f32, 0.25],
        second_anchor: [0., radius as f32, 0.5],
        anchor_tolerance: 1e-5,
        controls: [[0., 0., 0.3125], [0., 0., 0.4375]],
        segments: 2,
        bulge_scale: 1.,
        twist_radians: 0.,
    };
    (source, op)
}
#[test]
fn root_flare_and_graph_share_closed_collar_without_source_changes() {
    for radius in [0.35, 0.4] {
        let (source, op) = fixture(radius);
        let p = plan(&source, &op).unwrap();
        let m = evaluate_reference(&p).unwrap();
        for (id, v) in &source.vertices {
            assert_eq!(m.vertices[id], *v);
        }
        for (id, f) in &source.faces {
            assert_eq!(m.faces[id], *f);
        }
        for (id, e) in &source.edges {
            assert_eq!(m.edges[id], *e);
        }
        for (id, uv) in &source.game_attributes.uv1 {
            assert_eq!(m.game_attributes.uv1[id], *uv);
        }
        for (id, colors) in &source.game_attributes.colors {
            assert_eq!(m.game_attributes.colors[id], *colors);
        }
        for id in &p.output_roles["bridge"] {
            assert_eq!(m.game_attributes.uv1[id].len(), 4);
            assert_eq!(m.game_attributes.colors[id], vec![[0.2, 0.4, 0.6, 1.]; 4]);
        }
        let mut edges = BTreeMap::<[VertexId; 2], Vec<[VertexId; 2]>>::new();
        let mut graph = BTreeMap::<VertexId, BTreeSet<VertexId>>::new();
        for f in m.faces.values() {
            for i in 0..f.vertices.len() {
                let e = [f.vertices[i], f.vertices[(i + 1) % f.vertices.len()]];
                let key = if e[0] < e[1] { e } else { [e[1], e[0]] };
                edges.entry(key).or_default().push(e);
                graph.entry(e[0]).or_default().insert(e[1]);
                graph.entry(e[1]).or_default().insert(e[0]);
            }
        }
        assert!(
            edges
                .values()
                .all(|e| e.len() == 2 && e[0] == [e[1][1], e[1][0]])
        );
        assert_eq!(m.vertices.len() + m.faces.len(), m.edges.len() + 2);
        let mut seen = BTreeSet::new();
        let mut queue = vec![*m.vertices.keys().next().unwrap()];
        while let Some(v) = queue.pop() {
            if seen.insert(v) {
                queue.extend(graph[&v].iter().copied());
            }
        }
        assert_eq!(seen.len(), m.vertices.len());
        assert_eq!(p.vertex_roles["first"].len(), 8);
        assert_eq!(p.vertex_roles["second"].len(), 8);
        assert_eq!(p.vertex_roles["inserted"].len(), 8);
        assert_eq!(p.output_roles["bridge"].len(), 16);
        for role in ["first", "second"] {
            for id in &p.edge_roles[role] {
                let e = &m.edges[id];
                let key = if e.vertices[0] < e.vertices[1] {
                    e.vertices
                } else {
                    [e.vertices[1], e.vertices[0]]
                };
                assert_eq!(edges[&key].len(), 2);
            }
        }
    }
}
