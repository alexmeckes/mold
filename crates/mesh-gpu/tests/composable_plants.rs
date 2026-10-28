use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::{
    branch_graph::BranchGraphParams, leaf_blade::LeafTip, plant_rosette::*, shaped_leaf::*, *,
};

#[test]
fn actual_gpu_composable_plant_constructors_match_reference() {
    let ctx = GpuContext::new().unwrap();
    eprintln!("actual GPU adapter: {:?}", ctx.adapter_info());
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let mut cases = Vec::new();
    let graph = graph_fixture();
    cases.push((
        "two_plane_graph_open_root",
        Operation::BranchGraph {
            params: graph.clone(),
        },
    ));
    let mut capped = graph;
    for n in &mut capped.nodes {
        if n.name == "root"
            && let mesh_model::branch_graph::BranchGraphNodeKind::Terminal { cap, .. } = &mut n.kind
        {
            *cap = true;
        }
    }
    cases.push((
        "two_plane_graph_capped_root",
        Operation::BranchGraph { params: capped },
    ));
    let station = |y, left_width, right_width| ShapedLeafStation {
        position: [0., y, 0.],
        left_width,
        right_width,
        camber: 0.,
        twist: 0.,
    };
    let outline = |span, fraction, left_width, right_width| LeafOutlineSample {
        span,
        fraction,
        left_width,
        right_width,
    };
    let leaf = ShapedLeafParams {
        stations: vec![
            station(0., 0.2, 0.1),
            station(1., 0.5, 0.3),
            station(2., 0., 0.),
        ],
        outline: vec![
            outline(0, 0.25, 0.4, 0.15),
            outline(0, 0.5, 0.25, 0.1),
            outline(0, 0.75, 0.6, 0.35),
            outline(1, 0.25, 0.45, 0.3),
            outline(1, 0.5, 0.2, 0.15),
            outline(1, 0.75, 0.25, 0.1),
        ],
        up: [0., 0., 1.],
        tip: LeafTip::Pointed,
        material: 5,
    };
    cases.push((
        "asymmetric_lobed_pointed_leaf",
        Operation::ShapedLeaf {
            params: leaf.clone(),
        },
    ));
    let mut rounded = leaf;
    rounded.tip = LeafTip::Rounded;
    rounded.stations[2].left_width = 0.2;
    rounded.stations[2].right_width = 0.1;
    cases.push((
        "asymmetric_lobed_rounded_leaf",
        Operation::ShapedLeaf { params: rounded },
    ));
    let rosette = PlantRosetteParams {
        origin: [0.; 3],
        base_radius: 0.08,
        segments: 6,
        blades: (0..5)
            .map(|i| RosetteBlade {
                angle: std::f64::consts::TAU * i as f64 / 5.,
                spread: 0.15,
                lean: 0.2,
                height: 1.,
                curl: -0.03,
                width: 0.04,
                camber: 0.01,
                twist: -0.15,
            })
            .collect(),
        material: 4,
    };
    cases.push((
        "connected_grass_tuft",
        Operation::PlantRosette {
            params: rosette.clone(),
        },
    ));
    let mut broad = rosette;
    for b in &mut broad.blades {
        b.width = 0.2;
        b.lean = 0.7;
        b.height = 0.4;
        b.curl = 0.05;
        b.camber = 0.015;
        b.twist = 0.1;
    }
    cases.push((
        "connected_broad_rosette",
        Operation::PlantRosette { params: broad },
    ));
    for (name, op) in cases {
        eprintln!("checking actual GPU composable plant case: {name}");
        let plan = plan(&PolyMesh::default(), &op).unwrap();
        let reference = evaluate_reference(&plan).unwrap();
        let actual = gpu.evaluate(&ctx, &plan).unwrap().finish(&ctx).unwrap();
        assert_eq!(actual.mesh(), &reference, "{name}");
        assert!(!plan.output_roles["faces"].is_empty());
        if let Operation::PlantRosette { params } = &op {
            assert_eq!(
                plan.edge_roles["attachments"].len(),
                params.blades.len() * 2
            );
        }
    }
}

fn graph_fixture() -> BranchGraphParams {
    serde_json::from_str(r#"{"radial_segments":8,"collar_segments":3,"material":6,"nodes":[{"name":"root","position":[0,0,0.5],"kind":"terminal","radius":0.35,"cap":false},{"name":"fork_a","position":[0,0,3],"kind":"fork","normal":[0,1,0],"radius":0.25},{"name":"fork_b","position":[-4,0,7],"kind":"fork","normal":[1,1,1],"radius":0.25},{"name":"tip_a","position":[3,0,5.5],"kind":"terminal","radius":0.12,"cap":true},{"name":"tip_b","position":[-7,3,7],"kind":"terminal","radius":0.1,"cap":true},{"name":"tip_c","position":[-4,-3,10],"kind":"terminal","radius":0.1,"cap":true}],"edges":[{"name":"trunk","start":"root","end":"fork_a","stations":[{"center":[0,0,0.5],"radius":0.35,"up":[0,1,0]},{"center":[0,0,1],"radius":0.3,"up":[0,1,0]},{"center":[0,0,2],"radius":0.25,"up":[0,1,0]}]},{"name":"arm_a","start":"fork_a","end":"tip_a","stations":[{"center":[1,0,4],"radius":0.25,"up":[0,1,0]},{"center":[2,0,5],"radius":0.2,"up":[0,1,0]},{"center":[3,0,5.5],"radius":0.12,"up":[0,1,0]}]},{"name":"stem","start":"fork_a","end":"fork_b","stations":[{"center":[-1,0,4],"radius":0.25,"up":[0,1,0]},{"center":[-2,0,5],"radius":0.22,"up":[0.5,1,0.5]},{"center":[-3,0,6],"radius":0.25,"up":[1,1,1]}]},{"name":"arm_b","start":"fork_b","end":"tip_b","stations":[{"center":[-5,1,7],"radius":0.25,"up":[1,1,1]},{"center":[-6,2,7],"radius":0.2,"up":[1,1,1]},{"center":[-7,3,7],"radius":0.1,"up":[1,1,1]}]},{"name":"arm_c","start":"fork_b","end":"tip_c","stations":[{"center":[-4,-1,8],"radius":0.25,"up":[1,1,1]},{"center":[-4,-2,9],"radius":0.2,"up":[1,1,1]},{"center":[-4,-3,10],"radius":0.1,"up":[1,1,1]}]}]}"#).unwrap()
}

#[test]
fn actual_gpu_root_flare_graph_and_curved_collar_match_reference() {
    use mesh_model::root_flare::*;
    let ctx = GpuContext::new().unwrap();
    eprintln!("actual joined collar GPU adapter: {:?}", ctx.adapter_info());
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    for radius in [0.35, 0.4] {
        let mut graph = graph_fixture();
        for node in &mut graph.nodes {
            if node.name == "root"
                && let mesh_model::branch_graph::BranchGraphNodeKind::Terminal { radius: r, .. } =
                    &mut node.kind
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
        let graph_collar = a.edge_roles["node.root.collar"].clone();
        let actual = gpu.evaluate(&ctx, &a).unwrap().finish(&ctx).unwrap();
        assert_eq!(actual.mesh(), &evaluate_reference(&a).unwrap());
        let flare = RootFlareParams {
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
        let b = plan(actual.mesh(), &Operation::RootFlare { params: flare }).unwrap();
        let flare_collar = b.edge_roles["collar"].clone();
        let actual = gpu.evaluate(&ctx, &b).unwrap().finish(&ctx).unwrap();
        assert_eq!(actual.mesh(), &evaluate_reference(&b).unwrap());
        let bridge = Operation::CurvedBridge {
            first: flare_collar,
            second: graph_collar,
            first_anchor: [0., radius as f32, 0.25],
            second_anchor: [0., radius as f32, 0.5],
            anchor_tolerance: 1e-5,
            controls: [[0., 0., 0.3125], [0., 0., 0.4375]],
            segments: 2,
            bulge_scale: 1.,
            twist_radians: 0.,
        };
        let p = plan(actual.mesh(), &bridge).unwrap();
        let joined = gpu.evaluate(&ctx, &p).unwrap().finish(&ctx).unwrap();
        assert_eq!(joined.mesh(), &evaluate_reference(&p).unwrap());
        assert_eq!(p.vertex_roles["inserted"].len(), 8);
        assert_eq!(p.output_roles["bridge"].len(), 16);
        eprintln!("actual joined collar radius {radius} matches reference");
    }
}
