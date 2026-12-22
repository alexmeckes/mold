use mesh_document::{Command, Document, Executor, program::Program};
use mesh_model::{OperationPlan, PolyMesh};
use serde_json::{Value, json};
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "station-frame-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> Result<PolyMesh, String> {
        mesh_model::evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn fixture(mode: bool) -> Value {
    let mut sweep = json!({"kind":"sweep_path_resources","path":"route","profile":"section","up":[0,0,1],"capped":true,"material":2});
    if mode {
        sweep["station_frames"] = json!("analytic_clothoid");
    }
    json!({"version":1,"parameters":{"length":{"value":2,"min":1.7,"max":2.4},"k0":{"value":0,"min":-0.5,"max":0.5},"k1":{"value":0.3333333333333333,"min":-0.5,"max":0.5}},"steps":[
 {"name":"route","action":{"kind":"define_clothoid","start":[0,0,0],"start_direction":[1,0,0],"normal":[0,0,1],"length":{"parameter":"length"},"start_curvature":{"parameter":"k0"},"end_curvature":{"parameter":"k1"},"segments":48}},
 {"name":"section","action":{"kind":"define_profile","outer":{"kind":"polygon","points":[[-0.07,-0.05],[0.07,-0.05],[0.07,0.05],[-0.07,0.05]]},"holes":[]}},
 {"name":"rail","action":sweep}]})
}
fn definition(value: Value) -> Program {
    serde_json::from_value(value).unwrap()
}
fn frame_error(document: &Document, length: f64, k0: f64, k1: f64) -> f64 {
    let vertices = document
        .mesh()
        .vertices
        .values()
        .copied()
        .collect::<Vec<_>>();
    assert_eq!(vertices.len(), 49 * 4);
    let mut maximum = 0f64;
    for (i, ring) in vertices.as_chunks::<4>().0.iter().enumerate() {
        let t = i as f64 / 48.;
        let angle = length * t * (k0 + 0.5 * (k1 - k0) * t);
        let expected = [angle.cos(), angle.sin(), 0.];
        let a = std::array::from_fn::<_, 3, _>(|k| f64::from(ring[1][k]) - f64::from(ring[0][k]));
        let b = std::array::from_fn::<_, 3, _>(|k| f64::from(ring[3][k]) - f64::from(ring[0][k]));
        let n = [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ];
        let norm = n[0].hypot(n[1]).hypot(n[2]);
        let normal = n.map(|x| x / norm);
        let dot = normal
            .into_iter()
            .zip(expected)
            .map(|(a, b)| a * b)
            .sum::<f64>();
        let cross = normal[0] * expected[1] - normal[1] * expected[0];
        maximum = maximum.max(cross.abs().atan2(dot));
    }
    maximum
}
#[test]
fn analytic_clothoid_station_frames_follow_native_edits_all_ring_planes_and_replay() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "source",
        vec![Command::DefineProgram {
            program: definition(fixture(true)),
        }],
        &mut Reference,
    )
    .unwrap();
    for (i, (length, k0, k1)) in [(2., 0., 1. / 3.), (2.3, 0., 1. / 3.5), (2., -0.35, 0.28)]
        .into_iter()
        .enumerate()
    {
        if i > 0 {
            let command: Command = serde_json::from_value(
                json!({"command":"set_parameters","values":{"length":length,"k0":k0,"k1":k1}}),
            )
            .unwrap();
            d.apply_commands(format!("edit{i}"), vec![command], &mut Reference)
                .unwrap();
        }
        assert!(frame_error(&d, length, k0, k1) < 5e-6);
        let text = d.to_json().unwrap();
        let reopened = Document::from_json(&text).unwrap();
        assert_eq!(reopened.mesh(), d.mesh());
        assert!(frame_error(&reopened, length, k0, k1) < 5e-6);
    }
    let mut legacy = Document::new(PolyMesh::default()).unwrap();
    legacy
        .apply_commands(
            "old",
            vec![Command::DefineProgram {
                program: definition(fixture(false)),
            }],
            &mut Reference,
        )
        .unwrap();
    assert!(frame_error(&legacy, 2., 0., 1. / 3.) > 5e-6);
}
#[test]
fn analytic_clothoid_station_frames_conflicts_wrong_sources_and_scope_are_atomic() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "source",
        vec![Command::DefineProgram {
            program: definition(fixture(true)),
        }],
        &mut Reference,
    )
    .unwrap();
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
    let mut wrong = fixture(true);
    wrong["steps"][0]["action"] = json!({"kind":"define_path","points":[[0,0,0],[2,0,0]]});
    let error = d
        .apply_commands(
            "wrong-kind",
            vec![Command::ReplaceProgram {
                program: definition(wrong),
            }],
            &mut Reference,
        )
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("directly referenced define_clothoid"),
        "{error}"
    );
    assert_eq!(d.to_json().unwrap(), before);
    let mut derived = fixture(true);
    derived["steps"].as_array_mut().unwrap().insert(2,json!({"name":"derived","action":{"kind":"derive_path","path":"route","edit":{"kind":"trim","start":0,"end":1}}}));
    derived["steps"][3]["action"]["path"] = json!("derived");
    let error = d
        .apply_commands(
            "derived",
            vec![Command::ReplaceProgram {
                program: definition(derived),
            }],
            &mut Reference,
        )
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("directly referenced define_clothoid"),
        "{error}"
    );
    assert_eq!(d.to_json().unwrap(), before);
    let outer = fixture(true);
    let nested = json!({"version":1,"parameters":outer["parameters"],"steps":[outer["steps"][0],{"name":"body","action":{"kind":"body","steps":[outer["steps"][1],outer["steps"][2]],"outputs":{}}}]});
    assert!(
        d.apply_commands(
            "capture",
            vec![Command::ReplaceProgram {
                program: definition(nested)
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.to_json().unwrap(), before);
    let legacy = definition(fixture(false));
    assert!(
        serde_json::to_value(&legacy).unwrap()["steps"][2]["action"]
            .get("station_frames")
            .is_none()
    );
    let mut null = fixture(false);
    null["steps"][2]["action"]["station_frames"] = Value::Null;
    assert_eq!(definition(null), legacy);
}
