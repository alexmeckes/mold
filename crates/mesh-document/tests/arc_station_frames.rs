//! Fractional, tilted arc sweeps checked against independent circular geometry.
use mesh_document::{Command, Document, Executor, program::Program};
use mesh_model::{OperationPlan, PolyMesh};
use serde_json::{Value, json};
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "arc-station-frame-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> Result<PolyMesh, String> {
        mesh_model::evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn fixture(mode: bool) -> Value {
    let mut sweep = json!({"kind":"sweep_path_resources","path":"route","profile":"section","up":[0,-0.6,0.8],"capped":true,"material":2});
    if mode {
        sweep["station_frames"] = json!("analytic_arc");
    }
    json!({"version":1,"parameters":{"sweep":{"value":137.5,"min":-200,"max":200}},"steps":[
        {"name":"route","action":{"kind":"define_arc","center":[0.125,-0.25,0.5],"normal":[0,-0.6,0.8],"start_direction":[1,0,0],"radius":2,"sweep_degrees":{"parameter":"sweep"},"segments_per_quarter":8}},
        {"name":"section","action":{"kind":"define_profile","outer":{"kind":"polygon","points":[[-0.07,-0.05],[0.07,-0.05],[0.07,0.05],[-0.07,0.05]]},"holes":[]}},
        {"name":"elbow","action":sweep}
    ]})
}
fn definition(v: Value) -> Program {
    serde_json::from_value(v).unwrap()
}
fn document(mode: bool) -> Document {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "source",
        vec![Command::DefineProgram {
            program: definition(fixture(mode)),
        }],
        &mut Reference,
    )
    .unwrap();
    d
}
// Return interior angular error and maximum corner error independently of source helpers.
fn errors(d: &Document, sweep: f64) -> (f64, f64) {
    let vertices: Vec<_> = d.mesh().vertices.values().copied().collect();
    let intervals = (sweep.abs() / 11.25).ceil() as usize;
    assert_eq!(vertices.len(), (intervals + 1) * 4);
    let mut max_angle = 0f64;
    let mut max_position = 0f64;
    let n = [0., -0.6, 0.8];
    let c = [0.125, -0.25, 0.5];
    for (i, ring) in vertices.as_chunks::<4>().0.iter().enumerate() {
        let theta = (if i == intervals {
            sweep
        } else {
            sweep.signum() * i as f64 * 11.25
        })
        .to_radians();
        let (sin, cos) = theta.sin_cos();
        let sign = sweep.signum();
        let radial = [cos, 0.8 * sin, 0.6 * sin];
        let tangent = [-sign * sin, sign * 0.8 * cos, sign * 0.6 * cos];
        for (p, [x, y]) in
            ring.iter()
                .zip([[-0.07, -0.05], [0.07, -0.05], [0.07, 0.05], [-0.07, 0.05]])
        {
            for k in 0..3 {
                max_position = max_position.max(
                    (f64::from(p[k]) - (c[k] + 2. * radial[k] - sign * x * radial[k] + y * n[k]))
                        .abs(),
                );
            }
        }
        if i > 0 && i < intervals {
            let a =
                std::array::from_fn::<_, 3, _>(|k| f64::from(ring[1][k]) - f64::from(ring[0][k]));
            let b =
                std::array::from_fn::<_, 3, _>(|k| f64::from(ring[3][k]) - f64::from(ring[0][k]));
            let axis = [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ];
            let cross = [
                axis[1] * tangent[2] - axis[2] * tangent[1],
                axis[2] * tangent[0] - axis[0] * tangent[2],
                axis[0] * tangent[1] - axis[1] * tangent[0],
            ];
            let dot = axis.iter().zip(tangent).map(|(a, b)| a * b).sum::<f64>();
            max_angle = max_angle.max(cross[0].hypot(cross[1]).hypot(cross[2]).atan2(dot));
        }
    }
    (max_angle, max_position)
}
#[test]
fn analytic_arc_station_frames_improve_fractional_tilted_elbow_and_regenerate_signed_sweeps() {
    let mut analytic = document(true);
    let legacy = document(false);
    let old = errors(&legacy, 137.5);
    let improved = errors(&analytic, 137.5);
    assert!(old.0 > 0.03, "{old:?}");
    assert!(old.1 > 0.001, "{old:?}");
    assert!(improved.0 < 5e-6, "{improved:?}");
    assert!(improved.1 < 5e-7, "{improved:?}");
    for (i, sweep) in [-137.5, 110.00000000000003, -90.].into_iter().enumerate() {
        let edit =
            serde_json::from_value(json!({"command":"set_parameters","values":{"sweep":sweep}}))
                .unwrap();
        analytic
            .apply_commands(format!("edit{i}"), vec![edit], &mut Reference)
            .unwrap();
        let actual = errors(&analytic, sweep);
        assert!(actual.0 < 5e-6, "{sweep} {actual:?}");
        assert!(actual.1 < 5e-7, "{sweep} {actual:?}");
    }
}
#[test]
fn analytic_arc_station_frames_reject_conflicts_wrong_sources_and_scope_atomically() {
    let mut d = document(true);
    let before = d.to_json().unwrap();
    for (field, value) in [
        ("start_tangent", json!([1, 0, 0])),
        ("end_tangent", json!([1, 0, 0])),
        ("endpoint_frames", json!("analytic_arc")),
    ] {
        let mut bad = fixture(true);
        bad["steps"][2]["action"][field] = value;
        let error = d
            .apply_commands(
                format!("bad{field}"),
                vec![Command::ReplaceProgram {
                    program: definition(bad),
                }],
                &mut Reference,
            )
            .unwrap_err()
            .to_string();
        assert!(error.contains("cannot be combined"), "{error}");
        assert_eq!(d.to_json().unwrap(), before);
    }
    for source in [
        json!({"kind":"define_path","points":[[0,0,0],[1,0,0]]}),
        json!({"kind":"define_clothoid","start":[0,0,0],"start_direction":[1,0,0],"normal":[0,0,1],"length":2,"start_curvature":0,"end_curvature":0.2,"segments":8}),
    ] {
        let mut bad = fixture(true);
        bad["steps"][0]["action"] = source;
        let error = d
            .apply_commands(
                "wrong",
                vec![Command::ReplaceProgram {
                    program: definition(bad),
                }],
                &mut Reference,
            )
            .unwrap_err()
            .to_string();
        assert!(error.contains("directly referenced define_arc"), "{error}");
        assert_eq!(d.to_json().unwrap(), before);
    }
    let mut derived = fixture(true);
    derived["steps"].as_array_mut().unwrap().insert(2,json!({"name":"derived","action":{"kind":"derive_path","path":"route","edit":{"kind":"trim","start":0,"end":1}}}));
    derived["steps"][3]["action"]["path"] = json!("derived");
    assert!(
        d.apply_commands(
            "derived",
            vec![Command::ReplaceProgram {
                program: definition(derived)
            }],
            &mut Reference
        )
        .is_err()
    );
    let outer = fixture(true);
    let nested = json!({"version":1,"parameters":outer["parameters"],"steps":[outer["steps"][0],{"name":"body","action":{"kind":"body","steps":[outer["steps"][1],outer["steps"][2]],"outputs":{}}}]});
    assert!(
        d.apply_commands(
            "scope",
            vec![Command::ReplaceProgram {
                program: definition(nested)
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.to_json().unwrap(), before);
    assert!(
        serde_json::to_value(definition(fixture(false))).unwrap()["steps"][2]["action"]
            .get("station_frames")
            .is_none()
    );
}
