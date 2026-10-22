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

fn program() -> Program {
    serde_json::from_str(include_str!(
        "../../../artifacts/mesh-edit-primitives/program.json"
    ))
    .unwrap()
}
fn volume(m: &PolyMesh) -> f64 {
    let t = triangulate(m).unwrap();
    t.mesh
        .triangles
        .iter()
        .map(|f| {
            let [a, b, c] = f.map(|i| t.mesh.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
fn audit_open(m: &PolyMesh, height: f32) {
    validate(m).unwrap();
    spatial::reject_intersections(m).unwrap();
    let mut incidence = BTreeMap::new();
    for f in m.faces.values() {
        for (i, j) in f.boundary_corner_pairs().unwrap() {
            let mut pair = [f.vertices[i], f.vertices[j]];
            pair.sort();
            incidence
                .entry(pair)
                .or_insert_with(Vec::new)
                .push((f.vertices[i], f.vertices[j]));
        }
    }
    let mut boundary = 0;
    for (pair, owners) in &incidence {
        match owners.as_slice() {
            [_] => {
                boundary += 1;
                for v in pair {
                    assert!((m.vertices[v][2] - (1.5 + height)).abs() < 1e-6);
                }
            }
            [a, b] => assert_eq!(*a, (b.1, b.0)),
            _ => panic!("nonmanifold incidence"),
        }
    }
    assert_eq!(boundary, 4);
    assert_eq!(
        m.vertices.len() as isize - m.edges.len() as isize + m.faces.len() as isize,
        1
    );
}
#[test]
fn primitive_workflow_reference_has_analytic_volume_before_opening_and_rejects_atomically() {
    let mut p = program();
    p.steps.truncate(5);
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "solid",
        vec![Command::DefineProgram { program: p }],
        &mut Reference,
    )
    .unwrap();
    let expected = 8. - 0.2f64.powi(3) / 6. + 4. * (1. + 0.75 + 0.75 * 0.75) / 3.;
    assert!((volume(d.mesh()) - expected).abs() < 2e-6);
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "open",
        vec![Command::DefineProgram { program: program() }],
        &mut Reference,
    )
    .unwrap();
    audit_open(d.mesh(), 1.);
    let before = d.content().clone();
    let revision = d.revision();
    assert!(
        d.apply_commands(
            "invalid",
            vec![Command::SetParameters {
                values: BTreeMap::from([("width".into(), 0.8)])
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
}
#[test]
fn all_five_primitives_compose_on_gpu_with_semantic_regeneration_and_native_continuation() {
    let context = GpuContext::new().expect("actual GPU required");
    let executor = GpuModelExecutor::new(&context).unwrap();
    let mut gpu = Gpu { context, executor };
    eprintln!("primitive workflow backend: {}", gpu.backend_name());
    let mut a = Document::new(PolyMesh::default()).unwrap();
    let mut b = Document::new(PolyMesh::default()).unwrap();
    for (i, command) in [
        Command::DefineProgram { program: program() },
        Command::SetParameters {
            values: BTreeMap::from([
                ("height".into(), 1.5),
                ("twist".into(), 30.),
                ("width".into(), 0.3),
            ]),
        },
    ]
    .into_iter()
    .enumerate()
    {
        a.apply_commands(format!("step{i}"), vec![command.clone()], &mut gpu)
            .unwrap();
        b.apply_commands(format!("step{i}"), vec![command], &mut Reference)
            .unwrap();
        assert_eq!(a.mesh(), b.mesh());
        assert_eq!(a.content().outputs, b.content().outputs);
        audit_open(a.mesh(), if i == 0 { 1. } else { 1.5 });
        a = Document::from_json(&a.to_json().unwrap()).unwrap();
        b = Document::from_json(&b.to_json().unwrap()).unwrap();
    }
    a.undo().unwrap();
    b.undo().unwrap();
    assert_eq!(a.mesh(), b.mesh());
    audit_open(a.mesh(), 1.);
    a.redo().unwrap();
    b.redo().unwrap();
    assert_eq!(a.mesh(), b.mesh());
    audit_open(a.mesh(), 1.5);
}
