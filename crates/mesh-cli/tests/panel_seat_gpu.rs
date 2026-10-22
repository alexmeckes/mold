//! Real GPU publication/replay of shared-outline panel seats.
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
fn panel_seat_gpu_matches_reference_parameter_replay() {
    let context = GpuContext::new().expect("real GPU required");
    let executor = GpuModelExecutor::new(&context).unwrap();
    let mut gpu = Gpu { context, executor };
    let program: Program = serde_json::from_str(include_str!(
        "../../../artifacts/panel-seats/panel-program.json"
    ))
    .unwrap();
    let mut a = Document::new(PolyMesh::default()).unwrap();
    let mut b = Document::new(PolyMesh::default()).unwrap();
    for (i, command) in [
        Command::DefineProgram { program },
        Command::SetParameters {
            values: BTreeMap::from([("gap".into(), 0.06), ("depth".into(), 0.24)]),
        },
    ]
    .into_iter()
    .enumerate()
    {
        a.apply_commands(format!("gpu{i}"), vec![command.clone()], &mut gpu)
            .unwrap();
        b.apply_commands(format!("ref{i}"), vec![command], &mut Reference)
            .unwrap();
        assert_eq!(a.mesh(), b.mesh());
        assert_eq!(a.content().outputs, b.content().outputs);
        spatial::reject_intersections(a.mesh()).unwrap();
        for role in ["seat", "cover", "gasket"] {
            let part = game::extract(
                a.mesh(),
                &a.resolve_faces(&format!("panel.{role}")).unwrap(),
                game::RegionCap::Open,
            )
            .unwrap();
            assert!(
                queries::evaluate(&part, &queries::Query::BoundaryLoops {})
                    .unwrap()
                    .boundary_loops
                    .is_empty()
            );
        }
    }
    assert_eq!(
        Document::from_json(&a.to_json().unwrap())
            .unwrap()
            .content(),
        a.content()
    );
}
