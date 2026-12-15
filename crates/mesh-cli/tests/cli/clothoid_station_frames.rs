use super::{Client, json};
#[test]
fn reference_analytic_clothoid_station_frames_discovery_and_atomic_conflict() {
    let mut c = Client::reference();
    for detail in ["compact", "full"] {
        let response=c.send(json!({"command":"describe_operation","operation":"sweep_path_resources","detail":detail}));
        assert_eq!(response["ok"], true, "{response}");
        let text = response["result"].to_string();
        assert!(
            text.contains("station_frames")
                && text.contains("analytic_clothoid")
                && text.contains("sweep_station_tangents_v1"),
            "{text}"
        );
    }
    let program = json!({"version":1,"parameters":{"length":{"value":2,"min":1.7,"max":2.4}},"steps":[{"name":"route","action":{"kind":"define_clothoid","start":[0,0,0],"start_direction":[1,0,0],"normal":[0,0,1],"length":{"parameter":"length"},"start_curvature":0,"end_curvature":0.3,"segments":8}},{"name":"section","action":{"kind":"define_profile","outer":{"kind":"polygon","points":[[-0.1,-0.1],[0.1,-0.1],[0.1,0.1],[-0.1,0.1]]},"holes":[]}},{"name":"sweep","action":{"kind":"sweep_path_resources","path":"route","profile":"section","up":[0,0,1],"station_frames":"analytic_clothoid","capped":true,"material":0}}]});
    let define=c.send(json!({"command":"apply","expected_revision":0,"request_id":"source","commands":[{"command":"define_program","program":program}],"detail":"compact"}));
    assert_eq!(define["ok"], true, "{define}");
    let before = c.send(json!({"command":"get_mesh"}));
    let mut bad = program.clone();
    bad["steps"][2]["action"]["end_tangent"] = json!([1, 0, 0]);
    let rejected=c.send(json!({"command":"apply","expected_revision":1,"request_id":"conflict","commands":[{"command":"replace_program","program":bad}],"detail":"compact"}));
    assert_eq!(rejected["ok"], false, "{rejected}");
    assert!(rejected.to_string().contains("cannot be combined"));
    assert_eq!(c.send(json!({"command":"get_mesh"})), before);
    let changed=c.send(json!({"command":"apply","expected_revision":1,"request_id":"native-edit","commands":[{"command":"set_parameters","values":{"length":2.3}}],"detail":"compact"}));
    assert_eq!(changed["ok"], true, "{changed}");
    assert_ne!(c.send(json!({"command":"get_mesh"})), before);
    let unsupported =
        c.send(json!({"command":"describe_command","command_name":"sweep_path_resources"}));
    assert_eq!(unsupported["ok"], false);
    let bad_value=c.send(json!({"command":"apply","expected_revision":2,"request_id":"bad-enum","commands":[{"command":"replace_program","program":{"version":1,"parameters":{},"steps":[{"name":"s","action":{"kind":"sweep_path_resources","path":"x","profile":"y","up":[0,0,1],"station_frames":"inferred","capped":true,"material":0}}]}}]}));
    assert_eq!(bad_value["ok"], false);
}
