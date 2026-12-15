use mesh_model::export_checks::{
    ObjMesh, check_box_difference, check_box_union, check_extruded_profile, check_panels,
    check_plane_capped_profile, check_plane_capped_profile_with_error,
};
use serde_json::json;

const CUBE_FACES: [[usize; 4]; 6] = [
    [3, 2, 1, 0],
    [4, 5, 6, 7],
    [0, 1, 5, 4],
    [1, 2, 6, 5],
    [2, 3, 7, 6],
    [3, 0, 4, 7],
];

fn prism(xy: &[[f64; 2]], lower: [f64; 3], upper: [f64; 3]) -> Vec<[f64; 3]> {
    [lower, upper]
        .into_iter()
        .flat_map(|[a, b, c]| xy.iter().map(move |&[x, y]| [x, y, (a + b * x) + c * y]))
        .collect()
}

fn quad([a, b, c, d]: [usize; 4], alternate: bool) -> [[usize; 3]; 2] {
    if alternate {
        [[a, b, d], [b, c, d]]
    } else {
        [[a, b, c], [a, c, d]]
    }
}

fn cube(alternate: bool) -> ObjMesh {
    ObjMesh {
        positions: prism(
            &[[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]],
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
        ),
        triangles: CUBE_FACES
            .into_iter()
            .flat_map(|f| quad(f, alternate))
            .collect(),
    }
}

#[test]
fn cage_and_box_accept_alternate_diagonals_and_reject_reversed_winding() {
    for alternate in [false, true] {
        let mut mesh = cube(alternate);
        let panels = json!({"vertices":mesh.positions,"faces":CUBE_FACES,"tolerance":0});
        let boxes = json!({"boxes":[{"min":[0,0,0],"max":[4,4,1]}],
            "tolerance":0,"grid_panels":true});
        let cage = check_panels(&mesh, &panels).unwrap();
        assert_eq!(cage["ok"], true, "{cage}");
        let union = check_box_union(&mesh, &boxes).unwrap();
        assert_eq!(union["ok"], true, "{union}");
        assert_eq!(union["grid_panels"]["status"], "checked");
        assert_eq!(union["counts"]["distance_pairs"], 12 * 6 * 16);
        for triangle in &mut mesh.triangles {
            triangle.swap(0, 1);
        }
        let cage = check_panels(&mesh, &panels).unwrap();
        assert_eq!(cage["ok"], false);
        assert_eq!(cage["issues"][0]["code"], "panel_orientation_or_coverage");
        let union = check_box_union(&mesh, &boxes).unwrap();
        assert_eq!(union["ok"], false);
        assert_eq!(
            union["surface"]["triangles_without_outward_match_count"],
            12
        );
    }
}

#[test]
fn box_difference_checks_removed_volume_and_effective_cut() {
    let mesh = cube(false);
    let mut options = json!({"boxes":[{"min":[0,0,0],"max":[4,4,2]}],
        "cutters":[{"min":[0,0,1],"max":[4,4,2]}],"tolerance":0,"grid_panels":true});
    let result = check_box_difference(&mesh, &options).unwrap();
    assert_eq!(result["ok"], true, "{result}");
    assert_eq!(result["counts"]["removed_cells"], 1);
    assert_eq!(result["counts"]["actual_euler_characteristic"], 2);
    options["cutters"][0] = json!({"min":[0,0,3],"max":[4,4,4]});
    assert!(
        check_box_difference(&mesh, &options)
            .unwrap_err()
            .contains("effective")
    );
}

#[test]
fn profile_checks_exact_planes_after_sampled_audit() {
    let mut mesh = cube(false);
    let spec = json!({"outer":{"min":[0,0],"max":[4,4]},"holes":[],
        "axis":"Z","interval":[0,1],"tolerance":1e-6});
    let exact = check_extruded_profile(&mesh, &spec).unwrap();
    assert_eq!(exact["ok"], true, "{exact}");
    assert_eq!(
        exact["coverage"]["transport_policy"],
        "sorted_axis_plane_bijection_v1"
    );
    for p in &mut mesh.positions {
        p[2] += 1e-8;
    }
    let shifted = check_extruded_profile(&mesh, &spec).unwrap();
    assert_eq!(shifted["ok"], true, "{shifted}");
    assert_eq!(
        shifted["coverage"]["transport_max_axis_displacement"][2],
        1e-8
    );
    for p in &mut mesh.positions {
        p[0] += 7.5e-7;
        p[1] += 7.5e-7;
    }
    let displaced = check_extruded_profile(&mesh, &spec).unwrap();
    assert_eq!(displaced["coverage"]["reason"], "prerequisite_failed");
    let mut mesh = cube(false);
    mesh.positions[4][2] += 1e-8;
    let warped = check_extruded_profile(&mesh, &spec).unwrap();
    assert_eq!(
        warped["coverage"]["reason"],
        "triangle_not_exactly_axis_planar"
    );
}

#[test]
fn plane_caps_keep_hole_boundary_and_verify_authored_precision() {
    let xy = [
        [0., 0.],
        [4., 0.],
        [4., 4.],
        [0., 4.],
        [1., 1.],
        [1., 3.],
        [3., 3.],
        [3., 1.],
    ];
    let lower = [0., 0.125, 0.];
    let upper = [1., 0.25, 0.125];
    let mut spec = json!({"outer":xy[..4],"holes":[{"name":"opening","points":xy[4..]}],
        "lower":lower,"upper":upper,"tolerance":0,"max_triangles":32});
    for alternate in [false, true] {
        let cap: Vec<_> = [[0, 1, 7, 4], [1, 2, 6, 7], [2, 3, 5, 6], [3, 0, 4, 5]]
            .into_iter()
            .flat_map(|f| quad(f, alternate))
            .collect();
        let triangles = cap
            .iter()
            .map(|&[a, b, c]| [c, b, a])
            .chain(cap.iter().map(|t| t.map(|i| i + 8)))
            .chain(
                [
                    [0, 1],
                    [1, 2],
                    [2, 3],
                    [3, 0],
                    [4, 5],
                    [5, 6],
                    [6, 7],
                    [7, 4],
                ]
                .into_iter()
                .flat_map(|[a, b]| quad([a, b, b + 8, a + 8], alternate)),
            )
            .collect();
        let mut mesh = ObjMesh {
            positions: prism(&xy, lower, upper),
            triangles,
        };
        let report = check_plane_capped_profile(&mesh, &spec).unwrap();
        assert_eq!(report["ok"], true, "{report}");
        assert_eq!(report["obj"]["signed_volume"], 18.0);
        mesh.triangles[0].swap(0, 1);
        let report = check_plane_capped_profile(&mesh, &spec).unwrap();
        assert_eq!(report["issues"][0], "invalid_cap_triangle_orientation");
    }
    let report = check_plane_capped_profile_with_error(Err("invalid OBJ"), &spec).unwrap();
    assert_eq!(report["issues"][0], "invalid OBJ");
    spec["max_rounding_error"] = json!(0);
    spec["upper"][0] = json!(1.1);
    let error = check_plane_capped_profile_with_error(Err("invalid OBJ"), &spec).unwrap_err();
    assert!(error.contains("max_rounding_error"));
}

#[test]
fn surface_options_reject_extra_keys_and_non_lossless_numbers() {
    let mesh = cube(false);
    let mut spec = json!({"boxes":[{"min":[0,0,0],"max":[4,4,1]}],"tolerance":0});
    spec["sampling"] = json!(true);
    assert_eq!(
        check_box_union(&mesh, &spec).unwrap_err(),
        "unknown checker option sampling"
    );
    let spec = json!({"boxes":[{"min":[0,0,0],"max":[9007199254740993_u64,4,1]}],"tolerance":0});
    assert!(
        check_box_union(&mesh, &spec)
            .unwrap_err()
            .contains("losslessly representable")
    );
    let spec = json!({"boxes":[{"min":[0,0,0],"max":[1e31,4,1]}],"tolerance":0});
    assert!(
        check_box_union(&mesh, &spec)
            .unwrap_err()
            .contains("abs <= 1e30")
    );
}
