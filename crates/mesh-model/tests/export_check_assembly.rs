use mesh_model::export_checks::check_assembly;
use serde_json::{Value, json};

fn evidence() -> (Value, Value) {
    let bounds = json!({"min": [0.0, 0.0, 0.0], "max": [2.0, 1.0, 1.0]});
    let decoded = json!({
        "ok": true,
        "coordinate_system": "native_z_up_metres",
        "counts": {"drawn_triangles": 12},
        "instances": [
            {"name": "beam", "bounds": bounds, "counts": {"closed_outward": true, "signed_volume": 2.0}}
        ]
    });
    let retained = json!({"instances": [{"name": "beam", "bounds": bounds}]});
    (decoded, retained)
}

#[test]
fn assembly_reports_signed_separation_and_inclusive_tolerance() {
    let (decoded, retained) = evidence();
    let mut spec = json!({
        "tolerance": 0.125,
        "closed_outward": true,
        "max_triangles": 12,
        "distances": [{"axis": "x", "from": ["beam", "max"], "to": ["beam", "min"], "metres": -1.875}],
    });
    let report = check_assembly(&decoded, &spec, &retained).unwrap();
    assert_eq!(report["bounds_reference"], "retained_native");
    assert_eq!(report["instances"]["beam"]["max_bounds_error_metres"], 0.0);
    assert_eq!(report["instances"]["beam"]["signed_volume"], 2.0);
    assert_eq!(report["distances"][0]["actual_metres"], -2.0);
    assert_eq!(report["distances"][0]["signed_error_metres"], -0.125);
    assert_eq!(report["distances"][0]["error_metres"], 0.125);
    spec["max_triangles"] = json!({"integer": "18446744073709551617"});
    assert!(check_assembly(&decoded, &spec, &retained).is_ok());
    spec["tolerance"] = json!(0.125_f64.next_down());
    let error = check_assembly(&decoded, &spec, &retained).unwrap_err();
    assert!(
        error.contains(
            "distance assertion 0 on x: ['beam', 'max'] to ['beam', 'min'] measured -2.0 m"
        )
    );
}

#[test]
fn assembly_validates_instance_domain_and_combines_authored_rejections() {
    let (mut decoded, retained) = evidence();
    let mut spec = json!({
        "tolerance": 0.0,
        "bounds": {"beam": {"min": [0, 0, 0], "max": [3, 1, 1]}},
        "closed_outward": true,
        "max_triangles": 11,
    });
    decoded["instances"][0]["counts"]["closed_outward"] = json!(false);
    assert_eq!(
        check_assembly(&decoded, &spec, &retained).unwrap_err(),
        "Assembly export checks failed: beam: bounds differ beyond explicit tolerance; beam: GLB is not a closed outward manifold; GLB exceeds max_triangles"
    );
    spec["bounds"] = json!({"other": {"min": [0, 0, 0], "max": [3, 1, 1]}});
    assert_eq!(
        check_assembly(&decoded, &spec, &retained).unwrap_err(),
        "Expected bounds must name exactly every drawn GLB instance"
    );
    decoded["instances"][0]["name"] = json!("other");
    assert_eq!(
        check_assembly(&decoded, &spec, &retained).unwrap_err(),
        "GLB instance names differ from retained native assembly"
    );
}
