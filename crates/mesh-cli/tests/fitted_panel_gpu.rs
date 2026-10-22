//! Real GPU publication/replay of fitted panels; no implicit reference fallback.
use mesh_document::{program::Program, *};
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;
use std::collections::BTreeMap;
struct Gpu {
    context: GpuContext,
    executor: GpuModelExecutor,
}
impl Executor for Gpu {
    fn backend_name(&self) -> &str {
        self.executor.backend_name()
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        self.executor
            .execute(&self.context, p)
            .map_err(|e| e.to_string())
    }
}
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        evaluate_reference(p).map_err(|e| e.to_string())
    }
}
#[test]
fn fitted_panel_gpu_matches_reference_replay_and_read_only_candidate_report() {
    let context = GpuContext::new().expect("real GPU required");
    let executor = GpuModelExecutor::new(&context).unwrap();
    let mut gpu = Gpu { context, executor };
    let program: Program = serde_json::from_str(include_str!(
        "../../../artifacts/fitted-panels/panel-program.json"
    ))
    .unwrap();
    let mut a = Document::new(PolyMesh::default()).unwrap();
    let mut b = Document::new(PolyMesh::default()).unwrap();
    for (i, command) in [
        Command::DefineProgram {
            program: program.clone(),
        },
        Command::SetParameters {
            values: BTreeMap::from([("clearance".into(), 0.06), ("thickness".into(), 0.1)]),
        },
    ]
    .into_iter()
    .enumerate()
    {
        a.apply_commands(format!("gpu{i}"), vec![command.clone()], &mut gpu)
            .unwrap();
        b.apply_commands(format!("ref{i}"), vec![command], &mut Reference)
            .unwrap();
        assert_eq!(a.mesh().faces, b.mesh().faces);
        assert_eq!(a.mesh().edges, b.mesh().edges);
        assert_eq!(a.mesh().game_attributes, b.mesh().game_attributes);
        assert_eq!(a.content().outputs, b.content().outputs);
        for (id, v) in &a.mesh().vertices {
            for (actual, expected) in v.iter().zip(b.mesh().vertices[id]) {
                assert!((actual - expected).abs() < 2e-6);
            }
        }
        spatial::reject_intersections(a.mesh()).unwrap();
    }
    let mut pre = program;
    pre.steps.pop();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "pre",
        vec![Command::DefineProgram { program: pre }],
        &mut gpu,
    )
    .unwrap();
    let source = d.resolve_faces("sheet.faces").unwrap();
    let target = d.resolve_faces("receiver.front").unwrap();
    let params = fitted_panel::Params {
        projection: conform::Projection::Directional {
            direction: [0., 0., -1.],
        },
        max_distance: 3.,
        clearance: 0.04,
        minimum_separation: 0.02,
        thickness: 0.08,
        normal_policy: conform::NormalPolicy::InterpolatedSmooth,
        ambiguity: conform::AmbiguityPolicy::Reject,
        material: 2,
    };
    let report = fitted_panel::inspect(d.mesh(), &source, &target, &params).unwrap();
    let p = plan(
        d.mesh(),
        &Operation::FittedPanel {
            faces: source,
            target_faces: target,
            params,
        },
    )
    .unwrap();
    let actual = gpu.execute(&p).unwrap();
    for c in report.contacts {
        assert_eq!(actual.vertices[&c.vertex], c.far);
    }
    assert!(report.minimum_separation_lower_bound >= 0.02);
    assert_eq!(
        Document::from_json(&a.to_json().unwrap())
            .unwrap()
            .content(),
        a.content()
    );
}
