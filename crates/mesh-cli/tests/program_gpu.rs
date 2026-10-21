//! Real device execution of regenerated construction programs against the explicit
//! reference executor, with geometry checks independent of either implementation.
use mesh_document::{Command, Document, ExecutionFailure, Executor, program::Program};
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::{OperationPlan, PolyMesh};
use serde_json::json;
use std::collections::BTreeMap;

struct Gpu {
    context: GpuContext,
    executor: GpuModelExecutor,
}
impl Executor for Gpu {
    fn backend_name(&self) -> &str {
        self.executor.backend_name()
    }
    fn execute(&mut self, p: &OperationPlan) -> Result<PolyMesh, String> {
        self.executor
            .execute(&self.context, p)
            .map_err(|e| e.to_string())
    }
    fn execute_detailed(&mut self, p: &OperationPlan) -> Result<PolyMesh, ExecutionFailure> {
        self.executor
            .execute(&self.context, p)
            .map_err(|e| match e {
                mesh_gpu::GpuError::Model(source) => ExecutionFailure::Model(source),
                other => ExecutionFailure::Backend(other.to_string()),
            })
    }
}
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "independent-explicit-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> Result<PolyMesh, String> {
        mesh_model::evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn gpu() -> Gpu {
    let context = GpuContext::new().expect("real GPU required");
    let executor = GpuModelExecutor::new(&context).unwrap();
    Gpu { context, executor }
}
fn compare(a: &Document, b: &Document) {
    assert_eq!(a.mesh().faces, b.mesh().faces);
    assert_eq!(a.mesh().edges, b.mesh().edges);
    assert_eq!(a.mesh().next_id, b.mesh().next_id);
    assert_eq!(a.content().outputs, b.content().outputs);
    assert_eq!(a.content().program, b.content().program);
    assert_eq!(
        a.mesh().vertices.keys().collect::<Vec<_>>(),
        b.mesh().vertices.keys().collect::<Vec<_>>()
    );
    for (id, pos) in &a.mesh().vertices {
        for (x, y) in pos.iter().zip(b.mesh().vertices[id]) {
            assert!((x - y).abs() < 1e-5);
        }
    }
    mesh_model::validate(a.mesh()).unwrap();
}
fn parameter(value: f64, min: f64, max: f64) -> serde_json::Value {
    json!({"value":value,"min":min,"max":max})
}
fn update(name: &str, value: f64) -> Command {
    Command::SetParameters {
        values: BTreeMap::from([(name.into(), value)]),
    }
}

#[test]
fn device_regeneration_matches_reference_on_cylinder_and_imported_plane() {
    let mut g = gpu();
    let mut r = Reference;
    // Different primitive family, with a dependent material query and analytic
    // bounding cylinder dimensions. No numerical entity IDs are supplied.
    let p:Program=serde_json::from_value(json!({"version":1,"parameters":{
        "radius":parameter(1.,0.1,4.),"height":parameter(2.,0.1,8.)},"steps":[
        {"name":"body","action":{"kind":"cylinder","radius":{"parameter":"radius"},"height":{"parameter":"height"},"segments":8}},
        {"name":"lid_color","action":{"kind":"edit","target":{"source":{"kind":"query","query":{"kind":"normal","direction":[0,0,1],"min_dot":0.999}},"entity_kind":"face","min_count":1,"max_count":1},"operation":{"kind":"set_material","material":7}}}
    ]})).unwrap();
    let mut a = Document::new(PolyMesh::default()).unwrap();
    let mut b = Document::new(PolyMesh::default()).unwrap();
    for (i, command) in [
        Command::DefineProgram { program: p },
        update("radius", 1.5),
        update("height", 3.),
    ]
    .into_iter()
    .enumerate()
    {
        a.apply_commands(format!("cylinder-{i}"), vec![command.clone()], &mut g)
            .unwrap();
        b.apply_commands(format!("cylinder-{i}"), vec![command], &mut r)
            .unwrap();
        compare(&a, &b);
        assert_eq!(
            a.mesh().faces.values().filter(|f| f.material == 7).count(),
            1
        );
    }
    for axis in 0..3 {
        let max = a
            .mesh()
            .vertices
            .values()
            .map(|p| p[axis])
            .fold(f32::NEG_INFINITY, f32::max);
        let min = a
            .mesh()
            .vertices
            .values()
            .map(|p| p[axis])
            .fold(f32::INFINITY, f32::min);
        assert!((max - 1.5).abs() < 1e-5 && (min + 1.5).abs() < 1e-5);
    }
    // Start on a hand-authored imported panel, preserving base vertex identities,
    // UV seams/corner data, and material across every regeneration.
    let base=mesh_model::obj::import_obj("v 0 0 0\nv 2 0 0\nv 2 1 0\nv 0 1 0\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nusemtl panel\nf 1/1 2/2 3/3 4/4\n",&Default::default(),1).unwrap().mesh;
    let p:Program=serde_json::from_value(json!({"version":1,"parameters":{"lift":parameter(0.5,-2.,2.)},"steps":[
        {"name":"lift","action":{"kind":"edit","target":{"source":{"kind":"face_vertices","query":{"kind":"normal","direction":[0,0,1],"min_dot":0.999}},"entity_kind":"vertex","min_count":4,"max_count":4},"operation":{"kind":"transform","matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[0,0,{"parameter":"lift"}]}}}
    ]})).unwrap();
    let mut a = Document::new(base.clone()).unwrap();
    let mut b = Document::new(base.clone()).unwrap();
    for (i, command) in [
        Command::DefineProgram { program: p },
        update("lift", 1.25),
        update("lift", -0.25),
    ]
    .into_iter()
    .enumerate()
    {
        a.apply_commands(format!("panel-{i}"), vec![command.clone()], &mut g)
            .unwrap();
        b.apply_commands(format!("panel-{i}"), vec![command], &mut r)
            .unwrap();
        compare(&a, &b);
        assert_eq!(a.mesh().faces, base.faces);
        assert_eq!(a.mesh().edges, base.edges);
    }
    for (id, p) in &a.mesh().vertices {
        assert_eq!(p[0], base.vertices[id][0]);
        assert_eq!(p[1], base.vertices[id][1]);
        assert_eq!(p[2], -0.25);
    }
    let before = a.content().clone();
    a = Document::from_json(&a.to_json().unwrap()).unwrap();
    assert_eq!(a.content(), &before);
    a.apply_commands("loaded-lift", vec![update("lift", 0.75)], &mut g)
        .unwrap();
    assert!(a.mesh().vertices.values().all(|p| p[2] == 0.75));
}
