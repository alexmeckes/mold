//! Resource programs must reach actual GPU recipes with reference-identical output.
use mesh_document::{Command, Document, Executor, program::Program};
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::{OperationPlan, PolyMesh, evaluate_reference};
use std::collections::BTreeMap;

struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "explicit-test-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> Result<PolyMesh, String> {
        evaluate_reference(p).map_err(|e| e.to_string())
    }
}
struct Actual<'a> {
    context: &'a GpuContext,
    executor: GpuModelExecutor,
    calls: usize,
}
impl Executor for Actual<'_> {
    fn backend_name(&self) -> &str {
        "actual-gpu-resource-test"
    }
    fn execute(&mut self, p: &OperationPlan) -> Result<PolyMesh, String> {
        self.calls += 1;
        self.executor
            .execute(self.context, p)
            .map_err(|e| e.to_string())
    }
}

#[test]
fn actual_gpu_shared_curve_profile_program_matches_reference_after_parameter_edit() {
    let context = GpuContext::new().unwrap();
    eprintln!(
        "actual reusable resource adapter: {:?}",
        context.adapter_info()
    );
    let mut gpu = Actual {
        context: &context,
        executor: GpuModelExecutor::new(&context).unwrap(),
        calls: 0,
    };
    let mut reference = Reference;
    let program: Program = serde_json::from_str(include_str!(
        "../../../docs/examples/reusable-curves-profiles/program.json"
    ))
    .unwrap();
    let mut actual = Document::new(PolyMesh::default()).unwrap();
    let mut expected = Document::new(PolyMesh::default()).unwrap();
    let commands = vec![Command::DefineProgram { program }];
    actual
        .apply_commands("define", commands.clone(), &mut gpu)
        .unwrap();
    expected
        .apply_commands("define", commands, &mut reference)
        .unwrap();
    assert_eq!(actual.mesh(), expected.mesh());
    assert!(
        gpu.calls >= 4,
        "resource consumers must dispatch real recipes"
    );
    let original = actual.mesh().clone();
    let edit = vec![Command::SetParameters {
        values: BTreeMap::from([("width".into(), 1.25), ("length".into(), 4.)]),
    }];
    actual
        .apply_commands("edit", edit.clone(), &mut gpu)
        .unwrap();
    expected
        .apply_commands("edit", edit, &mut reference)
        .unwrap();
    assert_eq!(actual.mesh(), expected.mesh());
    assert_ne!(actual.mesh(), &original);
    for name in ["tube_a", "tube_b", "solid_a", "unrelated"] {
        assert!(
            !actual
                .resolve_faces(&format!("${name}.faces"))
                .unwrap()
                .is_empty()
        );
    }
}

#[test]
fn actual_gpu_nonplanar_shared_path_matches_reference() {
    let context = GpuContext::new().unwrap();
    eprintln!(
        "actual nonplanar resource adapter: {:?}",
        context.adapter_info()
    );
    let mut gpu = Actual {
        context: &context,
        executor: GpuModelExecutor::new(&context).unwrap(),
        calls: 0,
    };
    let mut reference = Reference;
    let mut wire: serde_json::Value = serde_json::from_str(include_str!(
        "../../../docs/examples/reusable-curves-profiles/program.json"
    ))
    .unwrap();
    // Two independent transverse bends make this cubic nonplanar. Both hollow
    // and solid consumers share the same authored path.
    wire["steps"][0]["action"]["spans"][0]["control_points"] =
        serde_json::json!([[0, 0, 0], [0.25, 0, 1], [0.25, 0.25, 2], [0, 0.5, 3]]);
    let program: Program = serde_json::from_value(wire).unwrap();
    let diagnostic = program.inspect_curve("rail_a").unwrap();
    assert_eq!(diagnostic.samples.len(), 7);
    assert_eq!(diagnostic.samples[3].position, [0.1875, 0.15625, 1.5]);
    let mut actual = Document::new(PolyMesh::default()).unwrap();
    let mut expected = Document::new(PolyMesh::default()).unwrap();
    let commands = vec![Command::DefineProgram { program }];
    actual
        .apply_commands("bent", commands.clone(), &mut gpu)
        .unwrap();
    expected
        .apply_commands("bent", commands, &mut reference)
        .unwrap();
    assert_eq!(actual.mesh(), expected.mesh());
    assert!(gpu.calls >= 4);
}
