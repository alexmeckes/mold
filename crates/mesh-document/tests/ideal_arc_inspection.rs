use mesh_document::{program::Program, program_paths::PathParameterization, *};
use mesh_model::{OperationPlan, PolyMesh};
use serde_json::json;
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        mesh_model::evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn fixture() -> Program {
    serde_json::from_value(json!({"version":1,"parameters":{"radius":{"value":2,"min":1,"max":3}},"steps":[
        {"name":"source","action":{"kind":"define_arc","center":[0.125,-0.25,0.5],"start_direction":[3,0,0],"normal":[0,-2,0],"radius":{"parameter":"radius"},"sweep_degrees":-90,"segments_per_quarter":8}},
        {"name":"derived","action":{"kind":"derive_path","path":"source","edit":{"kind":"trim","start":0.25,"end":1.5}}},
        {"name":"sampled","action":{"kind":"define_path","points":[[0,0,0],[1,0,0]]}}
    ]})).unwrap()
}
#[test]
fn ideal_arc_report_preserves_sampled_bytes_order_duplicates_and_f64() {
    let p = fixture();
    let legacy = p.inspect_path("source", &[0.]).unwrap();
    assert_eq!(
        serde_json::to_vec(&legacy).unwrap(),
        serde_json::to_vec(
            &p.inspect_path_with_parameterization("source", &[0.], None)
                .unwrap()
        )
        .unwrap()
    );
    assert!(
        serde_json::to_value(&legacy)
            .unwrap()
            .get("parameterization")
            .is_none()
    );
    let length = std::f64::consts::PI;
    assert!(legacy.length < length);
    assert!(p.inspect_path("source", &[length]).is_err());
    let distances = [length, 0., 0.123456789123, 1.25, 0.123456789123, length];
    let ideal = p
        .inspect_path_with_parameterization(
            "source",
            &distances,
            Some(PathParameterization::IdealArcArclength),
        )
        .unwrap();
    assert_eq!(ideal.points, legacy.points);
    assert_eq!(ideal.length, length);
    assert_eq!(ideal.samples[0], ideal.samples[5]);
    assert_eq!(ideal.samples[2], ideal.samples[4]);
    assert_eq!(ideal.samples[0].position, [0.125, -0.25, -1.5]);
    assert_eq!(ideal.samples[0].tangent, [-1., 0., 0.]);
    for (sample, d) in ideal.samples.iter().zip(distances) {
        assert_eq!(sample.distance, d);
    }
    let theta = -distances[2] / 2.;
    assert!((ideal.samples[2].position[0] - (0.125 + 2. * theta.cos())).abs() < 1e-14);
    assert!((ideal.samples[2].position[2] - (0.5 + 2. * theta.sin())).abs() < 1e-14);
}
#[test]
fn ideal_arc_source_domain_and_document_guards_preserve_state() {
    let p = fixture();
    let mode = Some(PathParameterization::IdealArcArclength);
    for name in ["missing", "derived", "sampled"] {
        assert!(
            p.inspect_path_with_parameterization(name, &[], mode)
                .is_err()
        );
    }
    for distances in [
        vec![-f64::MIN_POSITIVE],
        vec![f64::NAN],
        vec![f64::INFINITY],
        vec![f64::from_bits(std::f64::consts::PI.to_bits() + 1)],
        vec![0.; 514],
    ] {
        assert!(
            p.inspect_path_with_parameterization("source", &distances, mode)
                .is_err()
        );
    }
    assert_eq!(
        p.inspect_path_with_parameterization("source", &vec![0.; 513], mode)
            .unwrap()
            .samples
            .len(),
        513
    );
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "define",
        vec![Command::DefineProgram { program: p }],
        &mut Reference,
    )
    .unwrap();
    let before = d.to_json().unwrap();
    let id = d.id().to_owned();
    for (identity, revision) in [("wrong", 1), (id.as_str(), 0)] {
        assert!(
            d.inspect_document_path_with_parameterization(identity, revision, "source", &[], mode)
                .is_err()
        );
    }
    assert_eq!(
        d.inspect_document_path_with_parameterization(
            &id,
            1,
            "source",
            &[std::f64::consts::PI, 0.],
            mode
        )
        .unwrap()
        .length,
        std::f64::consts::PI
    );
    assert_eq!(d.to_json().unwrap(), before);
}
