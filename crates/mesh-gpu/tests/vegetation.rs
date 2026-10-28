use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::{branch_network::*, frond::*, leaf_blade::*, root_flare::*, *};

#[test]
fn actual_gpu_vegetation_constructors_match_reference() {
    let ctx = GpuContext::new().unwrap();
    eprintln!("actual GPU adapter: {:?}", ctx.adapter_info());
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let mut cases = Vec::new();
    let leaf = LeafBladeParams {
        stations: vec![
            LeafStation {
                position: [0., 0., 0.],
                width: 0.5,
                camber: 0.,
                twist: 0.,
            },
            LeafStation {
                position: [0., 1., 0.],
                width: 1.,
                camber: 0.,
                twist: 0.,
            },
            LeafStation {
                position: [0., 2., 0.],
                width: 0.,
                camber: 0.,
                twist: 0.,
            },
        ],
        up: [0., 0., 1.],
        tip: LeafTip::Pointed,
        material: 5,
    };
    cases.push((
        "pointed_leaf",
        Operation::LeafBlade {
            params: leaf.clone(),
        },
    ));
    let mut rounded = leaf;
    rounded.tip = LeafTip::Rounded;
    rounded.stations[2].width = 0.5;
    rounded.stations[1].camber = 0.1;
    rounded.stations[1].twist = 0.2;
    cases.push((
        "rounded_cambered_twisted_leaf",
        Operation::LeafBlade { params: rounded },
    ));
    let frond = FrondParams {
        origin: [0.; 3],
        direction: [0., 1., 0.],
        up: [0., 0., 1.],
        length: 8.,
        arch: 0.2,
        rachis_width: 0.2,
        leaflet_pairs: 3,
        arrangement: LeafletArrangement::Paired,
        start_fraction: 0.2,
        end_fraction: 0.8,
        leaflet_length: 1.5,
        leaflet_width: 0.7,
        root_span: 0.3,
        forward_angle: 0.15,
        leaflet_camber: 0.1,
        taper: 0.5,
        material: 5,
    };
    cases.push((
        "paired_frond",
        Operation::Frond {
            params: frond.clone(),
        },
    ));
    let mut alternating = frond;
    alternating.arrangement = LeafletArrangement::Alternating;
    cases.push((
        "alternating_frond",
        Operation::Frond {
            params: alternating,
        },
    ));
    let flare = RootFlareParams {
        origin: [0.; 3],
        height: 2.,
        trunk_radius: 0.5,
        base_radius: 1.,
        rotation: 0.2,
        radial_segments: 16,
        height_segments: 4,
        lobes: vec![
            RootFlareLobe {
                angle: 0.,
                reach: 1.,
                angular_width: std::f64::consts::PI / 4.,
            },
            RootFlareLobe {
                angle: std::f64::consts::PI,
                reach: 0.5,
                angular_width: std::f64::consts::PI / 3.,
            },
        ],
        cap_top: true,
        material: 5,
    };
    cases.push((
        "capped_root_flare",
        Operation::RootFlare {
            params: flare.clone(),
        },
    ));
    let mut open = flare;
    open.cap_top = false;
    cases.push((
        "open_collar_root_flare",
        Operation::RootFlare { params: open },
    ));
    let arm = |a, b, c| BranchNetworkArm {
        stations: vec![
            BranchNetworkStation {
                center: a,
                radius: 0.25,
            },
            BranchNetworkStation {
                center: b,
                radius: 0.2,
            },
            BranchNetworkStation {
                center: c,
                radius: 0.1,
            },
        ],
    };
    let branch = BranchNetworkParams {
        junction: [0., 0., 3.],
        junction_radius: 0.25,
        collar_segments: 3,
        radial_segments: 8,
        arms: [
            arm([0., 2.], [0., 1.], [0.15, 0.25]),
            arm([1., 4.], [2., 5.], [2.7, 6.2]),
            arm([-1., 4.], [-2., 5.], [-2.7, 6.]),
        ],
        material: 9,
    };
    cases.push((
        "curved_tapered_branch_network_n8",
        Operation::BranchNetwork {
            params: branch.clone(),
        },
    ));
    let mut short = branch;
    for arm in &mut short.arms {
        arm.stations.truncate(2);
    }
    cases.push((
        "two_station_branch_network_n8",
        Operation::BranchNetwork { params: short },
    ));
    for (name, op) in cases {
        eprintln!("checking actual GPU vegetation case: {name}");
        let plan = plan(&PolyMesh::default(), &op).unwrap();
        let reference = evaluate_reference(&plan).unwrap();
        let actual = gpu.evaluate(&ctx, &plan).unwrap().finish(&ctx).unwrap();
        assert_eq!(actual.mesh(), &reference, "{name}");
        assert!(!plan.output_roles["faces"].is_empty());
        if let Operation::RootFlare { params } = op {
            assert_eq!(
                plan.edge_roles["collar"].len(),
                params.radial_segments as usize
            );
            assert_eq!(plan.output_roles["top"].is_empty(), !params.cap_top);
        }
    }
}
