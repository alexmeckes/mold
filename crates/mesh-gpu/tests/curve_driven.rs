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
fn actual_gpu_curve_driven_walkway_matches_reference_after_shared_edit() {
    let context = GpuContext::new().unwrap();
    eprintln!("actual curve-driven adapter: {:?}", context.adapter_info());
    let mut gpu = Actual {
        context: &context,
        executor: GpuModelExecutor::new(&context).unwrap(),
        calls: 0,
    };
    let mut reference = Reference;
    let program: Program = serde_json::from_str(include_str!(
        "../../../docs/examples/curve-driven-modeling/program.json"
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
    assert!(gpu.calls >= 9, "all consumers dispatch actual recipes");
    let original = actual.mesh().clone();
    let edit = vec![Command::SetParameters {
        values: BTreeMap::from([("bend".into(), 1.4), ("rail_size".into(), 0.075)]),
    }];
    actual
        .apply_commands("edit", edit.clone(), &mut gpu)
        .unwrap();
    expected
        .apply_commands("edit", edit, &mut reference)
        .unwrap();
    assert_eq!(actual.mesh(), expected.mesh());
    assert_ne!(actual.mesh(), &original);
    for name in [
        "deck",
        "rail_left",
        "rail_before",
        "rail_after",
        "posts_left",
        "posts_right",
        "supports",
        "curb",
        "unrelated",
    ] {
        assert!(
            !actual
                .resolve_faces(&format!("${name}.faces"))
                .unwrap()
                .is_empty()
        );
    }
}

#[test]
fn actual_gpu_nonplanar_closed_cubic_sweep_matches_reference() {
    let context = GpuContext::new().unwrap();
    eprintln!(
        "actual nonplanar closed adapter: {:?}",
        context.adapter_info()
    );
    let mut gpu = Actual {
        context: &context,
        executor: GpuModelExecutor::new(&context).unwrap(),
        calls: 0,
    };
    let mut reference = Reference;
    let mut wire: serde_json::Value = serde_json::from_str(include_str!(
        "../../../docs/examples/curve-driven-modeling/program.json"
    ))
    .unwrap();
    // Lift opposite quarter points; adjacent control-point lifts preserve exact
    // endpoint/tangent joins and make the closed four-span path nonplanar.
    let spans = wire["steps"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|s| s["name"] == "curb_path")
        .unwrap()["action"]["spans"]
        .as_array_mut()
        .unwrap();
    for (span, heights) in spans.iter_mut().zip([
        [0., 0., 0.3, 0.3],
        [0.3, 0.3, 0., 0.],
        [0., 0., -0.2, -0.2],
        [-0.2, -0.2, 0., 0.],
    ]) {
        for (point, y) in span["control_points"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .zip(heights)
        {
            point[1] = serde_json::json!(y);
        }
    }
    wire["steps"].as_array_mut().unwrap().retain(|s| {
        ["curb_path", "curb_section", "curb", "curb_stage"]
            .iter()
            .any(|name| s["name"] == *name)
    });
    let program: Program = serde_json::from_value(wire).unwrap();
    let diagnostic = program.inspect_curve("curb_path").unwrap();
    assert!(diagnostic.samples.iter().any(|s| s.position[1] > 0.2));
    assert!(diagnostic.samples.iter().any(|s| s.position[1] < -0.1));
    let mut actual = Document::new(PolyMesh::default()).unwrap();
    let mut expected = Document::new(PolyMesh::default()).unwrap();
    let commands = vec![Command::DefineProgram { program }];
    actual
        .apply_commands("nonplanar", commands.clone(), &mut gpu)
        .unwrap();
    expected
        .apply_commands("nonplanar", commands, &mut reference)
        .unwrap();
    assert_eq!(actual.mesh(), expected.mesh());
    assert!(gpu.calls >= 1);
}
