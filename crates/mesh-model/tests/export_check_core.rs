use mesh_model::export_checks::{
    ObjMesh, check_landmarks, check_obj, check_self_intersections, read_obj,
    require_positive_volume,
};
use serde_json::json;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

fn tetrahedron() -> ObjMesh {
    ObjMesh {
        positions: vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
        ],
        triangles: vec![[0, 2, 1], [0, 1, 3], [1, 2, 3], [2, 0, 3]],
    }
}

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!(
            "../../artifacts/local/export-check-obj-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn parser_preserves_binary64_coordinates_and_resolves_relative_attributes() {
    let scratch = Scratch::new();
    let path = scratch.0.join("mesh.obj");
    let source = concat!(
        "v 1_000.0000000000001 ٠ -0.0 1\n",
        "v 1001 0 0\n",
        "v 1000 1 0\n",
        "vt 0.25\n",
        "vn 0 0 1\n",
        "f -3/-1/-1 -2//1 +3/1/1 # indexed triangle\n",
    );
    fs::write(&path, source).unwrap();
    let mesh = read_obj(&path).unwrap();
    assert_eq!(
        mesh.positions[0][0].to_bits(),
        1000.0_f64.next_up().to_bits()
    );
    assert_eq!(mesh.positions[0][2].to_bits(), (-0.0_f64).to_bits());
    assert_eq!(mesh.triangles, [[0, 1, 2]]);

    for (text, failure) in [
        ("f 1/2/1 2 3", "texture index '2' out of range"),
        ("f 0 2 3", "vertex index '0' out of range"),
        ("f 1// 2 3", "incomplete face corner '1//'"),
        ("f 1 2 3 1", "audit requires already triangulated f records"),
        ("v +inf 0 0", "coordinates must be finite and abs <= 1e+90"),
        ("v 1_.0 0 0", "expected numeric coordinates"),
        ("v 0 0 0 2", "requires homogeneous vertex weight 1"),
    ] {
        fs::write(&path, format!("{source}{text}\n")).unwrap();
        let error = read_obj(&path).unwrap_err();
        assert!(error.contains(":7: "), "{error}");
        assert!(error.contains(failure), "{error}");
    }
    fs::write(&path, vec![b'#'; 16 * 1024 + 1]).unwrap();
    assert!(
        read_obj(&path)
            .unwrap_err()
            .contains("line exceeds 16384 bytes")
    );
}

#[test]
fn topology_distinguishes_exact_expectations_and_geometric_duplicates() {
    let mut mesh = tetrahedron();
    let expected = json!({"counts": {"vertices": 4, "edges": 6}, "topology": {"closed": true},
        "signed_volume": 1.0 / 6.0});
    let report = check_obj(&mesh, Some(&expected)).unwrap();
    assert_eq!(report["ok"], true);
    assert_eq!(report["topology"]["euler_characteristic"], 2);
    let wrong = json!({"signed_volume": (1.0_f64 / 6.0).next_up()});
    let report = check_obj(&mesh, Some(&wrong)).unwrap();
    assert_eq!(report["ok"], false);
    assert_eq!(report["expected_mismatches"][0]["field"], "signed_volume");

    mesh.positions.push([-0.0, 0.0, 0.0]);
    mesh.triangles.push([4, 2, 1]);
    let report = check_obj(&mesh, None).unwrap();
    assert_eq!(report["counts"]["duplicate_triangles"], 0);
    assert_eq!(report["counts"]["geometric_duplicate_triangles"], 1);
    assert_eq!(report["counts"]["duplicate_position_vertices"], 1);
    assert_eq!(report["signed_volume"], json!(null));
}

#[test]
fn exact_volume_preserves_sign_after_diagnostic_cancellation() {
    let mut mesh = tetrahedron();
    let mut other = tetrahedron();
    for point in &mut other.positions {
        point[0] += 2.0;
        point[2] *= 1.0_f64.next_down();
    }
    mesh.positions.extend(other.positions);
    mesh.triangles.extend(
        other
            .triangles
            .into_iter()
            .map(|[a, b, c]| [a + 4, c + 4, b + 4]),
    );
    let report = check_obj(&mesh, None).unwrap();
    assert_eq!(report["ok"], true);
    assert_eq!(report["signed_volume"], 0.0);
    assert!(require_positive_volume(&mesh).is_ok());
    for face in &mut mesh.triangles {
        face.swap(1, 2);
    }
    assert_eq!(
        require_positive_volume(&mesh).unwrap_err(),
        "material queries require positive exact net signed volume"
    );
}

#[test]
fn landmarks_measure_only_used_vertices_and_keep_first_tie() {
    let mut mesh = tetrahedron();
    mesh.positions.push([2.0, 2.0, 2.0]);
    let report = check_landmarks(
        &mesh,
        &json!({
            "points": [[0, 0, 0], [0, 0, 0]], "tolerance": 0, "cover_all": true
        }),
    )
    .unwrap();
    assert_eq!(report["ok"], false);
    assert_eq!(report["landmark_index"], 0);
    assert_eq!(report["obj_vertex_number"], 2);
    assert_eq!(report["used_vertices"], 4);
    assert_eq!(report["vertex_to_landmark_max"], 1.0);
    assert!(
        check_landmarks(
            &mesh,
            &json!({
                "points": [[0, 0, 9007199254740993_u64]], "tolerance": 0
            })
        )
        .is_err()
    );
}

#[test]
fn exact_contact_preserves_ulp_gaps_and_shared_index_rules() {
    assert_eq!(
        check_self_intersections(&tetrahedron()).unwrap()["ok"],
        true
    );
    let mut mesh = ObjMesh {
        positions: vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.5, 0.5_f64.next_up(), 0.0],
            [1.5, 0.5, 0.0],
            [0.5, 1.5, 0.0],
        ],
        triangles: vec![[0, 1, 2], [3, 4, 5]],
    };
    assert_eq!(check_self_intersections(&mesh).unwrap()["ok"], true);
    mesh.positions[3][1] = 0.5;
    assert_eq!(
        check_self_intersections(&mesh).unwrap()["issues"],
        json!([
            {"code": "improper_point_contact", "count": 1, "samples": [[1, 2]]}
        ])
    );
    mesh.positions[3][1] = 0.5_f64.next_down();
    assert_eq!(
        check_self_intersections(&mesh).unwrap()["issues"][0]["code"],
        "coplanar_area_overlap"
    );
    mesh.positions[3..].copy_from_slice(&[[0.25, 0.25, -1.0], [0.25, 0.25, 1.0], [0.5, 0.25, 0.0]]);
    assert_eq!(
        check_self_intersections(&mesh).unwrap()["issues"][0]["code"],
        "improper_segment_contact"
    );
}

#[test]
fn contact_budget_rejects_instead_of_returning_a_partial_audit() {
    let mut mesh = tetrahedron();
    mesh.triangles = vec![mesh.triangles[0]; 448];
    assert_eq!(
        check_self_intersections(&mesh).unwrap_err(),
        "Triangle contact audit exceeds 100000 exact candidates"
    );
    mesh.triangles.resize(1001, mesh.triangles[0]);
    assert_eq!(
        check_self_intersections(&mesh).unwrap_err(),
        "Triangle contact audit requires 1 to 1000 triangles"
    );
}

#[test]
fn verifier_json_preserves_integers_and_rejects_ambiguous_input() {
    use mesh_model::export_checks::json_input::parse_lossless;

    let value = parse_lossless(
        r#"{"small":9007199254740993,"huge":1208925819614629174706176,"negative":-1208925819614629174706176,"decimal":1208925819614629174706177.0}"#,
    )
    .unwrap();
    assert_eq!(value["small"].as_u64(), Some(9_007_199_254_740_993));
    assert_eq!(value["huge"].as_f64(), Some(2.0_f64.powi(80)));
    assert_eq!(value["negative"].as_f64(), Some(-2.0_f64.powi(80)));
    assert_eq!(value["decimal"].as_f64(), Some(2.0_f64.powi(80)));
    for bad in ["1208925819614629174706177", "-9223372036854775809"] {
        assert!(
            parse_lossless(bad)
                .unwrap_err()
                .contains("exactly representable")
        );
    }
    assert_eq!(
        parse_lossless(r#""\"1208925819614629174706177""#).unwrap(),
        "\"1208925819614629174706177"
    );
    assert!(
        parse_lossless(r#"{"a":1,"\u0061":2}"#)
            .unwrap_err()
            .contains("duplicate JSON key")
    );
    assert!(parse_lossless(&format!("{}0{}", "[".repeat(130), "]".repeat(130))).is_err());
    assert!(parse_lossless("[1] [2]").is_err());
}

#[test]
fn inline_mesh_cannot_round_integer_coordinates_or_index_outside_positions() {
    let unrepresentable = json!({
        "positions": [[9_007_199_254_740_993_u64, 0, 0]],
        "triangles": [],
    });
    assert!(
        serde_json::from_value::<ObjMesh>(unrepresentable)
            .unwrap_err()
            .to_string()
            .contains("representable coordinates")
    );

    let invalid = ObjMesh {
        positions: vec![[0.0; 3]],
        triangles: vec![[0, 1, 2]],
    };
    for result in [
        check_obj(&invalid, None),
        check_self_intersections(&invalid),
        check_landmarks(&invalid, &json!({"points": [[0, 0, 0]], "tolerance": 0})),
    ] {
        assert_eq!(result.unwrap_err(), "triangle vertex index out of range");
    }
    assert_eq!(
        require_positive_volume(&invalid).unwrap_err(),
        "triangle vertex index out of range"
    );
}

fn field_snapshot() -> serde_json::Value {
    let vertices = [
        (u64::MAX - 3, [0., 0., 0.]),
        (u64::MAX - 2, [1., 0., 1.]),
        (u64::MAX - 1, [1., 1., 1.]),
        (u64::MAX, [0., 1., 0.]),
    ];
    let [a, b, c, d] = vertices.map(|(id, _)| id);
    let vertex_details: serde_json::Map<_, _> = vertices
        .into_iter()
        .map(|(id, point)| (id.to_string(), json!(point)))
        .collect();
    let face_entities = json!([{"kind":"face","id":100},{"kind":"face","id":101}]);
    let vertex_entities = [d, c, b, a].map(|id| json!({"kind":"vertex","id":id}));
    json!({
        "program": {"version":1,"parameters":{},"steps":[{"name":"field","action":{
            "kind":"sampled_surface","params":{
                "u":{"range":[0,1],"segments":1,"periodic":false},
                "v":{"range":[0,1],"segments":1,"periodic":false},
                "position":[{"op":"u"},{"op":"v"},{"op":"mul","left":{"op":"u"},"right":{"op":"u"}}],
                "orientation":"u_cross_v","coordinate_bound":10,"max_rounding_error":0,"material":7
            }
        }}]},
        "mesh": {"vertices":4,"faces":2,"triangles":2,"vertex_details":vertex_details,"face_details":[
            {"id":100,"vertices":[a,b,c],"corner_uvs":[[0,0],[1,0],[1,1]],"hole_starts":[],"material":7},
            {"id":101,"vertices":[c,d,a],"corner_uvs":[[1,1],[0,1],[0,0]],"hole_starts":[],"material":7},
        ]},
        "outputs": {
            "field.faces":{"entities":face_entities},
            "field.surface":{"entities":face_entities},
            "field.vertices.samples":{"entities":vertex_entities},
        },
    })
}

#[test]
fn field_checks_xyz_correspondence_and_lossless_native_associations() {
    use mesh_model::export_checks::check_field;

    let mut snapshot = field_snapshot();
    let report = check_field(&snapshot, Some(&json!(0.25))).unwrap();
    assert_eq!(report["max_error"], 0.25);
    assert_eq!(report["probes"], 14);
    assert_eq!(
        report["worst"],
        json!({"face":100,"probe":3,"uv":[0.5,0.0]})
    );
    assert!(
        check_field(&snapshot, Some(&json!(0.25_f64.next_down())))
            .unwrap_err()
            .contains("exceeds max_error")
    );
    snapshot["mesh"]["face_details"][0]["corner_uvs"][0][0] = json!(0.5);
    assert!(
        check_field(&snapshot, None)
            .unwrap_err()
            .contains("not native normalized lattice provenance")
    );
}

#[test]
fn field_large_errors_stay_finite_and_expression_failures_reject() {
    use mesh_model::export_checks::check_field;

    let mut snapshot = field_snapshot();
    let params = &mut snapshot["program"]["steps"][0]["action"]["params"];
    params["coordinate_bound"] = json!(1.0e308);
    params["position"][2] = json!({"op":"scalar","value":1.0e308});
    let report = check_field(&snapshot, None).unwrap();
    assert_eq!(report["max_error"], 1.0e308);
    assert_eq!(report["rms_error"], 1.0e308);

    let mut snapshot = field_snapshot();
    snapshot["program"]["steps"][0]["action"]["params"]["position"][2] =
        json!({"op":"div","left":{"op":"scalar","value":1},"right":{"op":"u"}});
    assert!(
        check_field(&snapshot, None)
            .unwrap_err()
            .contains("division by zero at probe")
    );
}
