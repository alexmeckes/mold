//! Editable two-piece armor panel: all five topology edits and independent shape checks.
use mesh_document::{program::Program, *};
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;
use std::collections::{BTreeMap, BTreeSet};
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
        "../../../artifacts/topology-editing/program.json"
    ))
    .unwrap()
}
fn settings(regenerated: bool) -> (f64, f64, f64, f64) {
    if regenerated {
        (0.375, 0.25, 0.1875, 0.5)
    } else {
        (0.25, 0.125, 0.125, 0.25)
    }
}
fn parameters() -> Command {
    Command::SetParameters {
        values: BTreeMap::from([
            ("factor".into(), 0.375),
            ("top_gap".into(), 0.25),
            ("bottom_gap".into(), 0.1875),
            ("height".into(), 0.5),
        ]),
    }
}
fn rings(factor: f64, top: f64, bottom: f64) -> Vec<Vec<[f64; 2]>> {
    vec![
        vec![[-2., -1.5], [-bottom, -1.5], [-bottom, 0.], [-2., 0.]],
        vec![[0., -1.5], [2., -1.5], [2., 0.], [0., 0.]],
        vec![
            [-2., 0.],
            [-bottom, 0.],
            [-top, 1.5],
            [-2. + 2. * factor, 1.5],
        ],
        vec![[0., 0.], [2., 0.], [2. - 2. * factor, 1.5], [0., 1.5]],
    ]
}
fn signed_area(points: &[[f64; 2]]) -> f64 {
    (0..points.len())
        .map(|i| {
            let a = points[i];
            let b = points[(i + 1) % points.len()];
            a[0] * b[1] - a[1] * b[0]
        })
        .sum::<f64>()
        / 2.
}
fn offset_measures(points: &[[f64; 2]], distance: f64) -> (f64, f64) {
    let mut perimeter = 0.;
    let mut cot = 0.;
    for i in 0..points.len() {
        let a = points[(i + points.len() - 1) % points.len()];
        let b = points[i];
        let c = points[(i + 1) % points.len()];
        let u = [b[0] - a[0], b[1] - a[1]];
        let v = [c[0] - b[0], c[1] - b[1]];
        let lu = u[0].hypot(u[1]);
        let lv = v[0].hypot(v[1]);
        perimeter += lv;
        let cosine = -(u[0] * v[0] + u[1] * v[1]) / (lu * lv);
        let sine = (u[0] * v[1] - u[1] * v[0]).abs() / (lu * lv);
        cot += (1. + cosine) / sine;
    }
    (
        signed_area(points) - perimeter * distance + cot * distance * distance,
        perimeter - 2. * cot * distance,
    )
}
fn projected_contains(mesh: &PolyMesh, point: [f64; 2]) -> bool {
    mesh.faces.values().any(|face| {
        let p = face
            .vertices
            .iter()
            .map(|v| {
                [
                    f64::from(mesh.vertices[v][0]),
                    f64::from(mesh.vertices[v][1]),
                ]
            })
            .collect::<Vec<_>>();
        if signed_area(&p).abs() < 1e-12 {
            return false;
        }
        let mut inside = false;
        for i in 0..p.len() {
            let a = p[i];
            let b = p[(i + 1) % p.len()];
            if (a[1] > point[1]) != (b[1] > point[1])
                && point[0] < (b[0] - a[0]) * (point[1] - a[1]) / (b[1] - a[1]) + a[0]
            {
                inside = !inside;
            }
        }
        inside
    })
}
fn audit(doc: &Document, regenerated: bool, finished: bool) {
    let mesh = doc.mesh();
    validate(mesh).unwrap();
    let (factor, top, bottom, height) = settings(regenerated);
    let expected = 12. - 3. * factor - 0.75 * top - 2.25 * bottom;
    let mut projected = 0.;
    let mut surface = 0.;
    let mut incidence = BTreeMap::<[VertexId; 2], Vec<(FaceId, VertexId, VertexId)>>::new();
    for (&id, face) in &mesh.faces {
        assert!(face.hole_starts.is_empty());
        let points = face
            .vertices
            .iter()
            .map(|v| mesh.vertices[v].map(f64::from))
            .collect::<Vec<_>>();
        let mut normal = [0.; 3];
        for i in 0..points.len() {
            let a = points[i];
            let b = points[(i + 1) % points.len()];
            normal[0] += a[1] * b[2] - a[2] * b[1];
            normal[1] += a[2] * b[0] - a[0] * b[2];
            normal[2] += a[0] * b[1] - a[1] * b[0];
            let a = face.vertices[i];
            let b = face.vertices[(i + 1) % face.vertices.len()];
            let mut pair = [a, b];
            pair.sort();
            incidence.entry(pair).or_default().push((id, a, b));
        }
        assert!(normal[2] >= -1e-6);
        projected += normal[2] / 2.;
        surface += normal.iter().map(|v| v * v).sum::<f64>().sqrt() / 2.;
    }
    assert!(
        (projected - expected).abs() < 2e-5,
        "projected {projected} != {expected}"
    );
    let mut boundary = 0;
    let mut adjacency = BTreeMap::<FaceId, Vec<FaceId>>::new();
    for owners in incidence.values() {
        match owners.as_slice() {
            [_] => boundary += 1,
            [(a, u, v), (b, w, x)] => {
                assert_eq!((*u, *v), (*x, *w));
                adjacency.entry(*a).or_default().push(*b);
                adjacency.entry(*b).or_default().push(*a);
            }
            _ => panic!("nonmanifold edge"),
        }
    }
    assert_eq!(boundary, 12);
    let mut unseen = mesh.faces.keys().copied().collect::<BTreeSet<_>>();
    let mut components = 0;
    while let Some(seed) = unseen.pop_first() {
        components += 1;
        let mut pending = vec![seed];
        while let Some(face) = pending.pop() {
            for &next in adjacency.get(&face).into_iter().flatten() {
                if unseen.remove(&next) {
                    pending.push(next);
                }
            }
        }
    }
    assert_eq!(components, 2);
    assert_eq!(
        mesh.vertices.len() as isize - mesh.edges.len() as isize + mesh.faces.len() as isize,
        2
    );
    assert!(!projected_contains(mesh, [-bottom / 2., -0.75]));
    assert!(!projected_contains(mesh, [-(top + bottom) / 4., 0.75]));
    for x in [-1., 1.] {
        for y in [-0.75, 0.75] {
            assert!(projected_contains(mesh, [x, y]));
        }
    }
    if finished {
        assert_eq!(
            (mesh.vertices.len(), mesh.edges.len(), mesh.faces.len()),
            (44, 78, 36)
        );
        let capids = &doc.content().outputs["raised.cap"].entities;
        assert_eq!(capids.len(), 4);
        let mut cap_area = 0.;
        for raw in capids {
            let EntityRef::Face(id) = raw else {
                panic!("cap role must name faces")
            };
            let f = &mesh.faces[id];
            let points = f
                .vertices
                .iter()
                .map(|v| {
                    let p = mesh.vertices[v];
                    assert!((f64::from(p[2]) - height).abs() < 2e-6);
                    [f64::from(p[0]), f64::from(p[1])]
                })
                .collect::<Vec<_>>();
            cap_area += signed_area(&points);
            assert_eq!(f.material, 2);
        }
        let (expected_cap, perimeter) = rings(factor, top, bottom)
            .iter()
            .map(|r| offset_measures(r, 0.125))
            .fold((0., 0.), |(a, p), (b, q)| (a + b, p + q));
        assert!((cap_area - expected_cap).abs() < 2e-5);
        assert!(
            (surface - (expected + height * perimeter)).abs() < 3e-5,
            "surface {surface} expected {}",
            expected + height * perimeter
        );
        assert_eq!(mesh.game_attributes.uv1.len(), 36);
        assert_eq!(mesh.game_attributes.colors.len(), 36);
    } else {
        assert_eq!(
            (mesh.vertices.len(), mesh.edges.len(), mesh.faces.len()),
            (12, 14, 4)
        );
        assert!((surface - expected).abs() < 2e-5);
    }
}
#[test]
fn armor_panel_reference_has_independent_area_boundaries_aperture_and_finishing() {
    let mut raw = program();
    raw.steps.truncate(8);
    let mut doc = Document::new(PolyMesh::default()).unwrap();
    doc.apply_commands(
        "raw",
        vec![Command::DefineProgram { program: raw }],
        &mut Reference,
    )
    .unwrap();
    audit(&doc, false, false);
    doc.apply_commands("regenerate", vec![parameters()], &mut Reference)
        .unwrap();
    audit(&doc, true, false);
    let mut doc = Document::new(PolyMesh::default()).unwrap();
    doc.apply_commands(
        "finished",
        vec![Command::DefineProgram { program: program() }],
        &mut Reference,
    )
    .unwrap();
    audit(&doc, false, true);
    doc.apply_commands("regenerate", vec![parameters()], &mut Reference)
        .unwrap();
    audit(&doc, true, true);
}
#[test]
fn armor_panel_gpu_reference_preview_native_replay_history_and_rollback() {
    let context = GpuContext::new().expect("actual GPU required");
    eprintln!("actual GPU adapter: {:?}", context.adapter_info());
    let executor = GpuModelExecutor::new(&context).unwrap();
    let mut gpu = Gpu { context, executor };
    let mut a = Document::new(PolyMesh::default()).unwrap();
    let mut b = Document::new(PolyMesh::default()).unwrap();
    for (i, command) in [Command::DefineProgram { program: program() }, parameters()]
        .into_iter()
        .enumerate()
    {
        let before = a.content().clone();
        let revision = a.revision();
        let preview = a
            .prepare_commands(format!("step-{i}"), vec![command.clone()], &mut gpu)
            .unwrap();
        assert_eq!(a.content(), &before);
        assert_eq!(a.revision(), revision);
        a.commit(preview).unwrap();
        b.apply_commands(format!("step-{i}"), vec![command.clone()], &mut Reference)
            .unwrap();
        assert_eq!(a.mesh(), b.mesh());
        assert_eq!(a.content().outputs, b.content().outputs);
        audit(&a, i == 1, true);
        assert!(
            a.apply_commands(format!("step-{i}"), vec![command], &mut gpu)
                .unwrap()
                .replayed
        );
        a = Document::from_json(&a.to_json().unwrap()).unwrap();
        b = Document::from_json(&b.to_json().unwrap()).unwrap();
    }
    let before = a.content().clone();
    let revision = a.revision();
    for (name, value) in [("factor", 0.), ("top_gap", 0.), ("inset", 1.5)] {
        assert!(
            a.apply_commands(
                format!("bad-{name}"),
                vec![Command::SetParameters {
                    values: BTreeMap::from([(name.into(), value)])
                }],
                &mut gpu
            )
            .is_err()
        );
        assert_eq!(a.content(), &before);
        assert_eq!(a.revision(), revision);
    }
    a.undo().unwrap();
    b.undo().unwrap();
    assert_eq!(a.mesh(), b.mesh());
    audit(&a, false, true);
    a.redo().unwrap();
    b.redo().unwrap();
    assert_eq!(a.mesh(), b.mesh());
    audit(&a, true, true);
}
