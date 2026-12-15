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
fn fixture(k0: f64, k1: f64) -> Program {
    serde_json::from_value(json!({"version":1,"parameters":{},"steps":[
        {"name":"source","action":{"kind":"define_clothoid","start":[0.125,-0.25,0],"start_direction":[0.8,0.6,0],"normal":[0,0,1],"length":2,"start_curvature":k0,"end_curvature":k1,"segments":32}},
        {"name":"trimmed","action":{"kind":"derive_path","path":"source","edit":{"kind":"trim","start":0.25,"end":1.5}}}
    ]})).unwrap()
}
#[test]
fn ideal_clothoid_inspection_preserves_legacy_points_and_caller_order() {
    for (k0, k1) in [(0., 0.5), (-0.35, 0.28), (0.2, -0.4)] {
        let p = fixture(k0, k1);
        let legacy = p.inspect_path("source", &[0.]).unwrap();
        assert!(legacy.length < 2.);
        assert!(
            serde_json::to_value(&legacy)
                .unwrap()
                .get("parameterization")
                .is_none()
        );
        assert_eq!(
            legacy,
            p.inspect_path_with_parameterization("source", &[0.], None)
                .unwrap()
        );
        assert!(p.inspect_path("source", &[2.]).is_err());
        let distances = [2., 0., 0.125, 1.5, 0.125, 2.];
        let report = p
            .inspect_path_with_parameterization(
                "source",
                &distances,
                Some(PathParameterization::IdealClothoidArclength),
            )
            .unwrap();
        assert_eq!(report.points, legacy.points);
        assert_eq!(report.length, 2.);
        assert_eq!(
            report.parameterization,
            Some(PathParameterization::IdealClothoidArclength)
        );
        assert_eq!(report.samples[0].position, *report.points.last().unwrap());
        assert_eq!(report.samples[0], report.samples[5]);
        assert_eq!(report.samples[2], report.samples[4]);
        let sampler = mesh_model::clothoid::Sampler::new(
            [0.125, -0.25, 0.],
            [0.8, 0.6, 0.],
            [0., 0., 1.],
            2.,
            k0,
            k1,
            32,
        )
        .unwrap();
        for (sample, distance) in report.samples.iter().zip(distances) {
            assert_eq!(sample.distance, distance);
            assert_eq!(*sample, sampler.evaluate_many(&[distance]).unwrap()[0]);
        }
    }
}
#[test]
fn ideal_clothoid_inspection_domain_scope_and_guards_are_read_only() {
    let p = fixture(0., 0.5);
    let mode = Some(PathParameterization::IdealClothoidArclength);
    for name in ["trimmed", "missing"] {
        assert!(
            p.inspect_path_with_parameterization(name, &[], mode)
                .is_err()
        );
    }
    for distances in [
        vec![-0.1],
        vec![2.00001],
        vec![f64::NAN],
        vec![f64::INFINITY],
        vec![0.; 514],
    ] {
        assert!(
            p.inspect_path_with_parameterization("source", &distances, mode)
                .is_err()
        );
    }
    assert_eq!(
        p.inspect_path_with_parameterization("source", &vec![2.; 513], mode)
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
    assert!(
        d.inspect_document_path_with_parameterization("wrong", 1, "source", &[2.], mode)
            .is_err()
    );
    assert!(
        d.inspect_document_path_with_parameterization(&id, 0, "source", &[2.], mode)
            .is_err()
    );
    let ideal = d
        .inspect_document_path_with_parameterization(&id, 1, "source", &[2., 0., 2.], mode)
        .unwrap();
    assert_eq!(ideal.length, 2.);
    assert_eq!(d.to_json().unwrap(), before);
    let mut wrong: serde_json::Value = serde_json::to_value(fixture(0., 0.5)).unwrap();
    wrong["steps"][0]["action"] = json!({"kind":"define_path","points":[[0,0,0],[1,0,0],[1,1,0]]});
    let wrong: Program = serde_json::from_value(wrong).unwrap();
    assert!(
        wrong
            .inspect_path_with_parameterization("source", &[], mode)
            .is_err()
    );
}
