//! Composed named sampled paths must dispatch actual recipes and preserve details.
use mesh_document::{Command, Document, Executor, program::Program};
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::{OperationPlan, PolyMesh, evaluate_reference};
use std::collections::{BTreeMap, BTreeSet};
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
        "actual-gpu-path-test"
    }
    fn execute(&mut self, p: &OperationPlan) -> Result<PolyMesh, String> {
        self.calls += 1;
        self.executor
            .execute(self.context, p)
            .map_err(|e| e.to_string())
    }
}
fn fixture() -> Program {
    serde_json::from_str(include_str!(
        "../../../docs/examples/path-shaping/program.json"
    ))
    .unwrap()
}

#[test]
fn actual_gpu_path_shaping_matches_reference_and_preserves_ribbed_panel() {
    let context = GpuContext::new().unwrap();
    eprintln!("actual path-shaping adapter: {:?}", context.adapter_info());
    let mut gpu = Actual {
        context: &context,
        executor: GpuModelExecutor::new(&context).unwrap(),
        calls: 0,
    };
    let mut reference = Reference;
    let program = fixture();
    let mut source_program = program.clone();
    let stop = source_program
        .steps
        .iter()
        .position(|s| s.name == "panel")
        .unwrap();
    source_program.steps.truncate(stop);
    let mut source = Document::new(PolyMesh::default()).unwrap();
    source
        .apply_commands(
            "source",
            vec![Command::DefineProgram {
                program: source_program,
            }],
            &mut reference,
        )
        .unwrap();
    let mut panel_faces = source.resolve_faces("$panel_source.outer_walls").unwrap();
    panel_faces.extend(source.resolve_faces("$panel_triangles.faces").unwrap());
    assert_eq!(panel_faces.len(), 396);
    let panel_vertices: BTreeSet<_> = panel_faces
        .iter()
        .flat_map(|f| source.mesh().faces[f].vertices.iter().copied())
        .collect();
    assert_eq!(panel_vertices.len(), 200);
    let panel_edges: Vec<_> = source
        .mesh()
        .edges
        .iter()
        .filter(|(_, e)| e.vertices.iter().all(|v| panel_vertices.contains(v)))
        .map(|(id, e)| (*id, e.clone()))
        .collect();
    assert_eq!(panel_edges.len(), 594);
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
        gpu.calls >= 14,
        "construction, triangulation, deformation and staging dispatch"
    );
    for f in &panel_faces {
        assert_eq!(source.mesh().faces[f], actual.mesh().faces[f]);
        assert_eq!(actual.mesh().faces[f].material, 1);
    }
    for (id, e) in &panel_edges {
        assert_eq!(actual.mesh().edges[id], *e);
    }
    for id in &panel_vertices {
        assert!(actual.mesh().vertices.contains_key(id));
    }
    let original = actual.mesh().clone();
    let unrelated = actual.resolve_faces("$unrelated.faces").unwrap();
    let unrelated_vertices: BTreeSet<_> = unrelated
        .iter()
        .flat_map(|f| original.faces[f].vertices.iter().copied())
        .collect();
    let edit = vec![Command::SetParameters {
        values: BTreeMap::from([("radius".into(), 1.), ("opening_width".into(), 1.)]),
    }];
    actual
        .apply_commands("edit", edit.clone(), &mut gpu)
        .unwrap();
    expected
        .apply_commands("edit", edit, &mut reference)
        .unwrap();
    assert_eq!(actual.mesh(), expected.mesh());
    assert_ne!(actual.mesh(), &original);
    // Program regeneration allocates fresh IDs. Re-resolve semantic outputs and
    // compare the complete unchanged part under its bijective vertex mapping.
    let new_faces = actual.resolve_faces("$unrelated.faces").unwrap();
    let new_vertices: BTreeSet<_> = new_faces
        .iter()
        .flat_map(|f| actual.mesh().faces[f].vertices.iter().copied())
        .collect();
    assert_eq!(unrelated_vertices.len(), new_vertices.len());
    assert_eq!(unrelated.len(), new_faces.len());
    let mapping: BTreeMap<_, _> = unrelated_vertices
        .iter()
        .copied()
        .zip(new_vertices.iter().copied())
        .collect();
    for (old, new) in &mapping {
        assert_eq!(actual.mesh().vertices[new], original.vertices[old]);
    }
    for (old, new) in unrelated.iter().zip(&new_faces) {
        let mut remapped = original.faces[old].clone();
        remapped.vertices = remapped.vertices.iter().map(|v| mapping[v]).collect();
        assert_eq!(actual.mesh().faces[new], remapped);
    }
    assert_eq!(actual.resolve_faces("$panel.target").unwrap().len(), 396);
}
