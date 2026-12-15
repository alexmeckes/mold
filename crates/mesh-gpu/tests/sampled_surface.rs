use mesh_document::{Command, Document, Executor, program::Program};
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::{OperationPlan, PolyMesh};
use serde_json::json;
use std::collections::BTreeMap;

struct Actual<'a> {
    context: &'a GpuContext,
    executor: GpuModelExecutor,
}
impl Executor for Actual<'_> {
    fn backend_name(&self) -> &str {
        "sampled-surface-actual-gpu"
    }
    fn execute(&mut self, p: &OperationPlan) -> Result<PolyMesh, String> {
        let actual = self
            .executor
            .execute(self.context, p)
            .map_err(|e| e.to_string())?;
        assert_eq!(actual, mesh_model::evaluate_reference(p).unwrap());
        Ok(actual)
    }
}
#[test]
fn actual_gpu_native_surface_parameter_edit_matches_independent_vertex_expectations() {
    let context = GpuContext::new().unwrap();
    eprintln!("sampled_surface adapter: {:?}", context.adapter_info());
    let mut executor = Actual {
        context: &context,
        executor: GpuModelExecutor::new(&context).unwrap(),
    };
    let program:Program=serde_json::from_value(json!({"version":1,"parameters":{"height":{"value":0.5,"min":0,"max":2}},"steps":[{"name":"surface","action":{"kind":"sampled_surface","params":{"u":{"range":[0,1],"segments":2,"periodic":false},"v":{"range":[0,1],"segments":2,"periodic":false},"position":[{"op":"u"},{"op":"v"},{"op":"mul","left":{"op":"scalar","value":{"parameter":"height"}},"right":{"op":"mul","left":{"op":"u"},"right":{"op":"v"}}}],"orientation":"u_cross_v","coordinate_bound":10,"max_rounding_error":1e-6,"material":3}}}]})).unwrap();
    let mut document = Document::new(PolyMesh::default()).unwrap();
    document
        .apply_commands(
            "build",
            vec![Command::DefineProgram { program }],
            &mut executor,
        )
        .unwrap();
    let mut reopened = Document::from_json(&document.to_json().unwrap()).unwrap();
    reopened
        .apply_commands(
            "edit",
            vec![Command::SetParameters {
                values: BTreeMap::from([("height".into(), 2.)]),
            }],
            &mut executor,
        )
        .unwrap();
    assert_eq!(reopened.mesh().vertices.len(), 9);
    assert_eq!(reopened.mesh().faces.len(), 8);
    for p in reopened.mesh().vertices.values() {
        assert_eq!(p[2], 2. * p[0] * p[1]);
    }
    assert!(
        reopened
            .mesh()
            .vertices
            .values()
            .any(|p| *p == [1., 1., 2.])
    );
    mesh_model::validate(reopened.mesh()).unwrap();
}
