//! Real recipe dispatch for matched rails, open sections and profile-changing lofts.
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
        "actual-gpu-rail-surface-test"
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
        "../../../docs/examples/rail-guided-surfaces/program.json"
    ))
    .unwrap()
}
fn changed() -> BTreeMap<String, f64> {
    BTreeMap::from([
        ("width".into(), 5.),
        ("curvature".into(), 0.65),
        ("arch".into(), 0.3),
        ("gutter_width".into(), 0.4),
        ("gutter_depth".into(), 0.22),
        ("beam_radius".into(), 0.2),
        ("beam_width".into(), 0.32),
        ("beam_height".into(), 0.36),
    ])
}
fn topology(doc: &Document) {
    for (name, faces, vertices, edges, open) in [
        ("roof", 32, 25, 56, true),
        ("gutter_left", 18, 16, 33, true),
        ("gutter_right", 18, 16, 33, true),
        ("beam", 18, 24, 40, false),
        ("unrelated", 10, 8, 16, false),
    ] {
        let ids = doc.resolve_faces(&format!("${name}.faces")).unwrap();
        assert_eq!(ids.len(), faces);
        let selected: BTreeSet<_> = ids
            .iter()
            .flat_map(|f| doc.mesh().faces[f].vertices.iter().copied())
            .collect();
        assert_eq!(selected.len(), vertices);
        let mut incidence = BTreeMap::new();
        for id in &ids {
            let f = &doc.mesh().faces[id];
            if open {
                assert_eq!(f.vertices.len(), 3);
            }
            for i in 0..f.vertices.len() {
                let mut pair = [f.vertices[i], f.vertices[(i + 1) % f.vertices.len()]];
                pair.sort();
                *incidence.entry(pair).or_insert(0) += 1;
            }
        }
        assert_eq!(incidence.len(), edges);
        assert!(incidence.values().all(|n| *n == 1 || *n == 2));
        assert_eq!(
            vertices as isize - edges as isize + faces as isize,
            if open { 1 } else { 2 }
        );
        assert_eq!(
            incidence.values().filter(|n| **n == 1).count(),
            if name == "roof" {
                16
            } else if open {
                12
            } else {
                0
            }
        );
        if open {
            let stations = if name == "roof" { 5 } else { 4 };
            let section = if name == "roof" { 5 } else { 4 };
            for (role, count) in [
                ("left", stations),
                ("right", stations),
                ("start", section),
                ("end", section),
            ] {
                assert_eq!(
                    doc.resolve_selection(&format!("${name}.vertices.{role}"))
                        .unwrap()
                        .len(),
                    count
                );
                assert_eq!(
                    doc.resolve_selection(&format!("${name}.edges.{role}"))
                        .unwrap()
                        .len(),
                    count - 1
                );
            }
        }
    }
}
fn unrelated(doc: &Document) -> Vec<[f32; 3]> {
    let ids = doc.resolve_faces("$unrelated.faces").unwrap();
    let ids: BTreeSet<_> = ids
        .iter()
        .flat_map(|f| doc.mesh().faces[f].vertices.iter().copied())
        .collect();
    ids.into_iter().map(|id| doc.mesh().vertices[&id]).collect()
}
fn exercise(executor: &mut impl Executor) {
    let mut actual = Document::new(PolyMesh::default()).unwrap();
    let mut expected = Document::new(PolyMesh::default()).unwrap();
    let mut reference = Reference;
    let define = vec![Command::DefineProgram { program: fixture() }];
    actual
        .apply_commands("define", define.clone(), executor)
        .unwrap();
    expected
        .apply_commands("define", define, &mut reference)
        .unwrap();
    assert_eq!(actual.mesh(), expected.mesh());
    topology(&actual);
    let first = actual.mesh().clone();
    let preserved = unrelated(&actual);
    let edit = vec![Command::SetParameters { values: changed() }];
    actual
        .apply_commands("edit", edit.clone(), executor)
        .unwrap();
    expected
        .apply_commands("edit", edit, &mut reference)
        .unwrap();
    assert_eq!(actual.mesh(), expected.mesh());
    assert_ne!(actual.mesh(), &first);
    topology(&actual);
    assert_eq!(unrelated(&actual), preserved);
}
#[test]
fn reference_rail_guided_fixture_has_open_sheets_closed_support_and_boundary_roles() {
    exercise(&mut Reference);
}
#[test]
fn actual_gpu_rail_guided_fixture_matches_reference_after_regeneration() {
    let context = GpuContext::new().unwrap();
    eprintln!("actual rail surfaces adapter: {:?}", context.adapter_info());
    let mut gpu = Actual {
        context: &context,
        executor: GpuModelExecutor::new(&context).unwrap(),
        calls: 0,
    };
    exercise(&mut gpu);
    assert!(gpu.calls >= 20);
}
