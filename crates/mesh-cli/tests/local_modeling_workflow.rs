//! Independent solid expectations plus actual GPU replay across the four families.
use mesh_document::{program::Program, *};
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;
use std::collections::BTreeMap;
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        evaluate_reference(p).map_err(|e| e.to_string())
    }
}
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
fn program() -> Program {
    serde_json::from_str(include_str!(
        "../../../artifacts/local-mesh-modeling/program.json"
    ))
    .unwrap()
}
fn audit(d: &Document, height: f64, scale: f64) {
    let m = d.mesh();
    validate(m).unwrap();
    let mut volume = 0.;
    let mut incidence = BTreeMap::new();
    for f in m.faces.values() {
        for (i, j) in f.boundary_corner_pairs().unwrap() {
            let a = f.vertices[i];
            let b = f.vertices[j];
            let mut key = [a, b];
            key.sort();
            incidence.entry(key).or_insert_with(Vec::new).push((a, b));
        }
        for t in face_triangles(m, f).unwrap() {
            let [a, b, c] = t.map(|i| m.vertices[&f.vertices[i]].map(f64::from));
            volume += (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.;
        }
    }
    for owners in incidence.values() {
        assert_eq!(owners.len(), 2);
        assert_eq!(owners[0], (owners[1].1, owners[1].0));
    }
    assert_eq!(
        m.vertices.len() as isize - m.edges.len() as isize + m.faces.len() as isize,
        2
    );
    // Width1.75; the two panel heights sum to1.5 regardless of cut_y.
    let expected = 8. + 2.625 * height * (1. + scale + scale * scale) / 3.;
    assert!(
        (volume - expected).abs() < 2e-5,
        "volume {volume} vs {expected}"
    );
    assert_eq!(d.content().outputs["raised.cap"].entities.len(), 2);
    assert!(
        (m.vertices
            .values()
            .map(|p| f64::from(p[2]))
            .fold(f64::NEG_INFINITY, f64::max)
            - (1. + height))
            .abs()
            < 2e-6
    );
}
#[test]
fn local_modeling_combines_four_families_with_independent_volume_and_atomic_recovery() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "build",
        vec![Command::DefineProgram { program: program() }],
        &mut Reference,
    )
    .unwrap();
    audit(&d, 0.5, 1.);
    let before = d.content().clone();
    let revision = d.revision();
    // A medial-axis event in the narrowed panel must not publish partial replay.
    let mut bad = serde_json::to_value(program()).unwrap();
    bad["steps"][4]["action"]["operation"]["distance"] = serde_json::json!(0.45);
    assert!(
        d.apply_commands(
            "bad",
            vec![Command::ReplaceProgram {
                program: serde_json::from_value(bad).unwrap()
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
}
#[test]
fn local_modeling_actual_gpu_parameter_replay_preview_native_and_history_match_reference() {
    let context = GpuContext::new().expect("actual GPU required");
    let executor = GpuModelExecutor::new(&context).unwrap();
    let mut gpu = Gpu { context, executor };
    eprintln!("local modeling backend: {}", gpu.backend_name());
    let mut a = Document::new(PolyMesh::default()).unwrap();
    let mut b = Document::new(PolyMesh::default()).unwrap();
    for (i, command) in [
        Command::DefineProgram { program: program() },
        Command::SetParameters {
            values: BTreeMap::from([
                ("height".into(), 1.),
                ("scale".into(), 0.75),
                ("cut_y".into(), -0.25),
            ]),
        },
    ]
    .into_iter()
    .enumerate()
    {
        let base = a.content().clone();
        let revision = a.revision();
        let candidate = a
            .prepare_commands(format!("step{i}"), vec![command.clone()], &mut gpu)
            .unwrap();
        assert_eq!(a.content(), &base);
        assert_eq!(a.revision(), revision);
        a.commit(candidate).unwrap();
        b.apply_commands(format!("step{i}"), vec![command], &mut Reference)
            .unwrap();
        assert_eq!(a.mesh(), b.mesh());
        assert_eq!(a.content().outputs, b.content().outputs);
        audit(
            &a,
            if i == 0 { 0.5 } else { 1. },
            if i == 0 { 1. } else { 0.75 },
        );
        a = Document::from_json(&a.to_json().unwrap()).unwrap();
        b = Document::from_json(&b.to_json().unwrap()).unwrap();
    }
    a.undo().unwrap();
    b.undo().unwrap();
    assert_eq!(a.mesh(), b.mesh());
    audit(&a, 0.5, 1.);
    a.redo().unwrap();
    b.redo().unwrap();
    assert_eq!(a.mesh(), b.mesh());
    audit(&a, 1., 0.75);
}
