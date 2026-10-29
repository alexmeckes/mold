//! Configured-executor parity for explicit quads, welded chains and variable sections.
//! This deliberately tests the unshelled roof prefix; shell acceptance is a separate gate.
use mesh_document::{
    Command, Document, Executor,
    program::{Action, Program},
};
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::{
    OpenSectionSweepParams, Operation, OperationPlan, PolyMesh, QuadDiagonal, SurfaceTopology,
    evaluate_reference,
};
use std::collections::BTreeMap;

struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "explicit-connected-surfaces-reference"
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
        "actual-gpu-connected-surfaces-test"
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
        "../../../docs/examples/connected-surfaces/program.json"
    ))
    .unwrap()
}
fn roof() -> Program {
    let mut p = fixture();
    let end = p.steps.iter().position(|s| s.name == "fascia").unwrap();
    p.steps.truncate(end + 1);
    p
}
fn gutter() -> Program {
    let mut p = fixture();
    p.steps.retain(|s| {
        s.name == "gutter"
            || matches!(
                s.action,
                Action::DefinePath { .. }
                    | Action::DefineOpenSection { .. }
                    | Action::DefineProfile { .. }
                    | Action::ResampleProfile { .. }
                    | Action::SampleCurvePath { .. }
                    | Action::DerivePath { .. }
                    | Action::JoinPaths { .. }
            )
    });
    p
}
fn changed_roof() -> BTreeMap<String, f64> {
    BTreeMap::from([
        ("width".into(), 5.),
        ("curvature".into(), 0.5),
        ("fascia_drop".into(), 0.5),
        ("lip_width".into(), 0.3),
    ])
}
fn changed_gutter() -> BTreeMap<String, f64> {
    BTreeMap::from([
        ("width".into(), 5.),
        ("curvature".into(), 0.5),
        ("gutter_start_width".into(), 0.35),
        ("gutter_end_width".into(), 0.5),
        ("gutter_start_depth".into(), 0.16),
        ("gutter_end_depth".into(), 0.25),
    ])
}
fn define(p: Program, executor: &mut impl Executor) -> Document {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "define",
        vec![Command::DefineProgram { program: p }],
        executor,
    )
    .unwrap();
    d
}
fn same(a: &Document, b: &Document) {
    assert_eq!(a.mesh(), b.mesh());
    assert_eq!(a.content().outputs, b.content().outputs);
    assert_eq!(a.content().selections, b.content().selections);
}
fn quad_counts(d: &Document, vertices: usize, faces: usize) {
    assert_eq!(d.mesh().vertices.len(), vertices);
    assert_eq!(d.mesh().faces.len(), faces);
    assert!(
        d.mesh()
            .faces
            .values()
            .all(|f| f.vertices.len() == 4 && f.quad_diagonal == Some(QuadDiagonal::ZeroTwo))
    );
    mesh_model::validate(d.mesh()).unwrap();
}
fn boundary_roles(d: &Document, name: &str, rows: usize, columns: usize) {
    for (role, count) in [
        ("left", rows),
        ("right", rows),
        ("start", columns),
        ("end", columns),
    ] {
        assert_eq!(
            d.resolve_selection(&format!("${name}.vertices.{role}"))
                .unwrap()
                .len(),
            count
        );
        assert_eq!(
            d.resolve_selection(&format!("${name}.edges.{role}"))
                .unwrap()
                .len(),
            count - 1
        );
    }
}
fn welded(d: &Document) {
    for role in ["$roof_sheet.edges.right", "$lip_sheet.edges.left"] {
        let refs = d.resolve_selection(role).unwrap();
        assert_eq!(refs.len(), 4);
        for r in refs {
            // Resolve the semantic chain through its retained edge selection, without authored IDs.
            let mesh_document::EntityRef::Edge(id) = r.entity else {
                panic!("expected edge role");
            };
            let edge = &d.mesh().edges[&id];
            let owners = d
                .mesh()
                .faces
                .values()
                .filter(|f| {
                    f.boundary_corner_pairs().unwrap().iter().any(|&(i, j)| {
                        let mut a = [f.vertices[i], f.vertices[j]];
                        let mut b = edge.vertices;
                        a.sort();
                        b.sort();
                        a == b
                    })
                })
                .count();
            assert_eq!(owners, 2);
        }
    }
}
fn source_preservation(
    mut p: Program,
    changes: &BTreeMap<String, f64>,
    executor: &mut impl Executor,
) {
    for (name, value) in changes {
        p.parameters.get_mut(name).unwrap().value = *value;
    }
    let mut before = p.clone();
    assert_eq!(before.steps.pop().unwrap().name, "fascia");
    let source = define(before, executor);
    let full = define(p, executor);
    for (id, v) in &source.mesh().vertices {
        assert_eq!(&full.mesh().vertices[id], v);
    }
    for (id, f) in &source.mesh().faces {
        assert_eq!(&full.mesh().faces[id], f);
    }
    for (id, e) in &source.mesh().edges {
        assert_eq!(&full.mesh().edges[id], e);
    }
    for (id, uv) in &source.mesh().game_attributes.uv1 {
        assert_eq!(&full.mesh().game_attributes.uv1[id], uv);
    }
    for (id, color) in &source.mesh().game_attributes.colors {
        assert_eq!(&full.mesh().game_attributes.colors[id], color);
    }
    quad_counts(&full, 35, 24);
    welded(&full);
}
fn exercise(executor: &mut impl Executor) {
    for (p, changes, vertices, faces) in [
        (roof(), changed_roof(), 35, 24),
        (gutter(), changed_gutter(), 20, 12),
    ] {
        let is_roof = faces == 24;
        let mut actual = define(p.clone(), executor);
        let mut reference = define(p, &mut Reference);
        same(&actual, &reference);
        quad_counts(&actual, vertices, faces);
        if is_roof {
            welded(&actual);
            boundary_roles(&actual, "roof_sheet", 5, 5);
            boundary_roles(&actual, "lip_sheet", 5, 2);
        } else {
            boundary_roles(&actual, "gutter", 5, 4);
        }
        let baseline = actual.mesh().clone();
        let edit = vec![Command::SetParameters { values: changes }];
        actual
            .apply_commands("changed", edit.clone(), executor)
            .unwrap();
        reference
            .apply_commands("changed", edit, &mut Reference)
            .unwrap();
        same(&actual, &reference);
        quad_counts(&actual, vertices, faces);
        assert_ne!(actual.mesh(), &baseline);
        if is_roof {
            welded(&actual);
            boundary_roles(&actual, "roof_sheet", 5, 5);
            boundary_roles(&actual, "lip_sheet", 5, 2);
        } else {
            boundary_roles(&actual, "gutter", 5, 4);
        }
    }
    source_preservation(roof(), &BTreeMap::new(), executor);
    source_preservation(roof(), &changed_roof(), executor);
    let operation = Operation::OpenSectionSweep {
        params: OpenSectionSweepParams {
            path: vec![[0., 0., 0.], [0., 2., 0.], [0., 4., 0.]],
            section: vec![[-1., 0.], [-1., -1.], [1., -1.], [1., 0.]],
            initial_up: [0., 0., 1.],
            topology: SurfaceTopology::Quads,
            material: 3,
        },
    };
    let p = mesh_model::plan(&PolyMesh::default(), &operation).unwrap();
    let actual = executor.execute(&p).unwrap();
    let expected = evaluate_reference(&p).unwrap();
    assert_eq!(actual, expected);
    assert_eq!(actual.vertices.len(), 12);
    assert_eq!(actual.faces.len(), 6);
    assert!(
        actual
            .faces
            .values()
            .all(|f| f.quad_diagonal == Some(QuadDiagonal::ZeroTwo))
    );
    assert_eq!(p.vertex_roles["start"].len(), 4);
    assert_eq!(p.edge_roles["left"].len(), 2);
}
#[test]
fn reference_connected_surfaces_regenerate_and_preserve_welded_sources() {
    exercise(&mut Reference);
}
#[test]
fn actual_gpu_connected_surfaces_match_reference_after_regeneration() {
    let context = GpuContext::new().unwrap();
    eprintln!(
        "actual connected surfaces adapter: {:?}",
        context.adapter_info()
    );
    let mut executor = Actual {
        context: &context,
        executor: GpuModelExecutor::new(&context).unwrap(),
        calls: 0,
    };
    exercise(&mut executor);
    assert!(executor.calls > 0);
    eprintln!(
        "actual connected surfaces GPU recipe dispatches: {}",
        executor.calls
    );
}
