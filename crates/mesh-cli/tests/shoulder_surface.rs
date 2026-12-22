//! Surface cuts composed on a frozen warped shoulder patch, on reference and GPU.
use mesh_document::{Command as DocCommand, Document, EntityRef, Executor, Selection};
use mesh_model::*;
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "explicit-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> Result<PolyMesh, String> {
        evaluate_reference(p).map_err(|e| e.to_string())
    }
}
struct Client {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    revision: u64,
    transcript: Vec<Value>,
}
impl Client {
    fn new(reference: bool) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_mesh-cli"));
        command.arg("run");
        if reference {
            command.arg("--reference");
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        Self {
            input: child.stdin.take().unwrap(),
            output: BufReader::new(child.stdout.take().unwrap()),
            child,
            revision: 1,
            transcript: vec![],
        }
    }
    fn send(&mut self, request: Value) -> Value {
        writeln!(self.input, "{request}").unwrap();
        self.input.flush().unwrap();
        let mut line = String::new();
        assert!(self.output.read_line(&mut line).unwrap() > 0);
        let response: Value = serde_json::from_str(&line).unwrap();
        self.transcript
            .push(json!({"request":request,"response":response}));
        assert_eq!(response["ok"], true, "{request}: {response}");
        response["result"].clone()
    }
    fn apply(&mut self, id: &str, commands: Value) {
        self.send(json!({"command":"apply","request_id":id,"expected_revision":self.revision,"commands":commands}));
        self.revision += 1;
    }
    fn mesh(&mut self) -> PolyMesh {
        serde_json::from_value(self.send(json!({"command":"get_mesh"}))["mesh"].clone()).unwrap()
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
fn save(path: impl AsRef<Path>, value: &impl serde::Serialize) {
    fs::write(path, serde_json::to_vec_pretty(value).unwrap()).unwrap();
}

fn fixture() -> (Document, PolyMesh) {
    let mut mesh = PolyMesh::default();
    let mut vertices = [[VertexId(0); 3]; 3];
    for (y, row) in vertices.iter_mut().enumerate() {
        for (x, slot) in row.iter_mut().enumerate() {
            *slot = VertexId(mesh.next_id);
            mesh.next_id += 1;
            let (x, y) = (2. * x as f32 - 2., 2. * y as f32 - 2.);
            mesh.vertices
                .insert(*slot, [x, y, 1. - x * x / 16. - y * y / 16. + x * y / 64.]);
        }
    }
    for y in 0..2 {
        for x in 0..2 {
            let id = FaceId(mesh.next_id);
            mesh.next_id += 1;
            let ring = vec![
                vertices[y][x],
                vertices[y][x + 1],
                vertices[y + 1][x + 1],
                vertices[y + 1][x],
            ];
            let uv: Vec<_> = ring
                .iter()
                .map(|v| {
                    let p = mesh.vertices[v];
                    [p[0], p[1]]
                })
                .collect();
            mesh.game_attributes.uv1.insert(
                id,
                uv.iter()
                    .map(|p| [0.25 * p[0] + 0.5, 0.25 * p[1] + 0.5])
                    .collect(),
            );
            mesh.game_attributes
                .colors
                .insert(id, vec![[0.25, 0.5, 0.75, 1.]; 4]);
            mesh.faces.insert(
                id,
                PolyFace {
                    vertices: ring,
                    corner_uvs: uv,
                    material: 2,
                    shading: FaceShading::Smooth,
                    quad_diagonal: Some(QuadDiagonal::ZeroTwo),
                    hole_starts: vec![],
                    hole_names: vec![],
                },
            );
        }
    }
    let mut pairs = BTreeSet::new();
    for f in mesh.faces.values() {
        for (a, b) in f.boundary_corner_pairs().unwrap() {
            let mut pair = [f.vertices[a], f.vertices[b]];
            pair.sort();
            pairs.insert(pair);
        }
    }
    for vertices in pairs {
        let p = vertices.map(|v| mesh.vertices[&v]);
        let border = (p[0][0].abs() == 2. && p[0][0] == p[1][0])
            || (p[0][1].abs() == 2. && p[0][1] == p[1][1]);
        mesh.edges.insert(
            EdgeId(mesh.next_id),
            PolyEdge {
                vertices,
                seam: border,
                crease: if border { 0.5 } else { 0. },
            },
        );
        mesh.next_id += 1;
    }
    validate(&mesh).unwrap();
    let mut document = Document::new(mesh.clone()).unwrap();
    let top_edge = mesh
        .edges
        .iter()
        .find(|(_, e)| e.vertices.iter().all(|v| mesh.vertices[v][1] == 2.))
        .unwrap()
        .0;
    let commands = vec![DocCommand::SetSelection {
        name: "top_edge".into(),
        selection: Selection {
            entities: vec![EntityRef::Edge(*top_edge)],
        },
    }];
    document
        .apply_commands("fixture-names", commands, &mut Reference)
        .unwrap();
    (document, mesh)
}
fn area(mesh: &PolyMesh) -> f64 {
    let t = triangulate(mesh).unwrap();
    t.mesh
        .triangles
        .iter()
        .map(|tri| {
            let [a, b, c] = tri.map(|i| t.mesh.positions[i as usize].map(f64::from));
            let u: [f64; 3] = std::array::from_fn(|i| b[i] - a[i]);
            let v: [f64; 3] = std::array::from_fn(|i| c[i] - a[i]);
            let n = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            n.iter().map(|x| x * x).sum::<f64>().sqrt() * 0.5
        })
        .sum()
}
fn check_preserved(source: &PolyMesh, mesh: &PolyMesh) {
    validate(mesh).unwrap();
    for (id, p) in &source.vertices {
        assert_eq!(mesh.vertices[id], *p);
    }
    assert!((area(source) - area(mesh)).abs() < 1e-8);
    for (id, f) in &mesh.faces {
        for (i, v) in f.vertices.iter().enumerate() {
            let p = mesh.vertices[v];
            assert!(
                (f.corner_uvs[i][0] - p[0]).abs() < 1e-6
                    && (f.corner_uvs[i][1] - p[1]).abs() < 1e-6
            );
            assert_eq!(mesh.game_attributes.colors[id][i], [0.25, 0.5, 0.75, 1.]);
            for (k, coord) in p.iter().enumerate().take(2) {
                assert!((mesh.game_attributes.uv1[id][i][k] - (0.25 * coord + 0.5)).abs() < 1e-6);
            }
        }
    }
    let report = quality::inspect(
        mesh,
        Some(source),
        &quality::Options {
            max_samples_per_direction: 4096,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(report.reference.unwrap().maximum_sampled_distance < 1e-7);
}
// The fixture and all path XY controls are frozen dyadic values. Lift each control
// from its declared source triangle; do not fit controls to a post-edit surface.
fn source_point(mesh: &PolyMesh, xy: [f32; 2]) -> [f32; 3] {
    let t = triangulate(mesh).unwrap();
    let [x, y] = xy.map(f64::from);
    for tri in &t.mesh.triangles {
        let [a, b, c] = tri.map(|i| t.mesh.positions[i as usize].map(f64::from));
        let det = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        let v = ((x - a[0]) * (c[1] - a[1]) - (y - a[1]) * (c[0] - a[0])) / det;
        let w = ((b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0])) / det;
        if v >= 0. && w >= 0. && v + w <= 1. {
            let z = (1. - v - w) * a[2] + v * b[2] + w * c[2];
            assert_eq!(f64::from(z as f32), z, "fixture path must be exact");
            return [xy[0], xy[1], z as f32];
        }
    }
    panic!("fixture control outside source");
}
fn all_faces(mesh: &PolyMesh) -> Value {
    json!({"command":"select_target","name":"domain","target":{
        "source":{"kind":"query","query":{"kind":"face_bounds","min":[-2,-2,0],"max":[2,2,2],"mode":"contained"}},
        "entity_kind":"face","min_count":mesh.faces.len(),"max_count":mesh.faces.len()}})
}
fn face_output(c: &mut Client, name: &str) -> Vec<FaceId> {
    let result = c.send(json!({"command":"resolve","name":name}));
    result["references"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            let e: EntityRef = serde_json::from_value(r["entity"].clone()).unwrap();
            match e {
                EntityRef::Face(f) => f,
                _ => panic!("expected face role"),
            }
        })
        .collect()
}
fn run(reference: bool, seed: &Path, source: &PolyMesh, out: &Path) -> Vec<PolyMesh> {
    fs::create_dir(out).unwrap();
    let mut c = Client::new(reference);
    let capabilities = c.send(json!({"command":"capabilities"}));
    for operation in [
        "split_surface_edges",
        "knife_surface_path",
        "cut_surface_loop",
    ] {
        let schema = c.send(json!({"command":"describe_operation","operation":operation}));
        assert!(schema["schemas"]["operation"].is_object());
        assert!(schema["schemas"]["selection_operation"].is_object());
        assert!(schema["schemas"]["program_edit"].is_object());
    }
    c.send(json!({"command":"load","path":seed,"expected_revision":0}));
    let mut stages = vec![];
    c.apply("split-edge",json!([{"command":"apply_to_selection","name":"$top_edge","operation":{"kind":"split_surface_edges","fractions":[0.5]},"output_prefix":"split"}]));
    let mesh = c.mesh();
    check_preserved(source, &mesh);
    stages.push(mesh);
    let points = vec![
        [-2., -1.5],
        [-1.5, -1.5],
        [0., -1.5],
        [0.5, -1.5],
        [2., -1.5],
    ]
    .into_iter()
    .map(|p| source_point(source, p))
    .collect::<Vec<_>>();
    c.apply("knife",json!([all_faces(stages.last().unwrap()),{"command":"apply_to_selection","name":"$domain","operation":{"kind":"knife_surface_path","points":points},"output_prefix":"knife"}]));
    let mesh = c.mesh();
    check_preserved(source, &mesh);
    stages.push(mesh);
    let points = vec![
        [-1., -1.],
        [0., -1.],
        [1., -1.],
        [1., 0.],
        [1., 1.],
        [0., 1.],
        [-1., 1.],
        [-1., 0.],
        [-1., -1.],
    ]
    .into_iter()
    .map(|p| source_point(source, p))
    .collect::<Vec<_>>();
    c.apply("panel",json!([all_faces(stages.last().unwrap()),{"command":"apply_to_selection","name":"$domain","operation":{"kind":"cut_surface_loop","points":points},"output_prefix":"panel"},{"command":"select_output","name":"panel_inside","role":"panel.inside"}]));
    let mesh = c.mesh();
    check_preserved(source, &mesh);
    let inside = face_output(&mut c, "$panel_inside");
    let inside_mesh = inside
        .iter()
        .flat_map(|f| mesh.faces[f].vertices.iter())
        .collect::<BTreeSet<_>>();
    assert!(
        inside_mesh
            .iter()
            .all(|v| mesh.vertices[v][0].abs() <= 1. && mesh.vertices[v][1].abs() <= 1.)
    );
    assert!(
        inside_mesh
            .iter()
            .any(|v| mesh.vertices[v][0] == 0. && mesh.vertices[v][1] == 0.)
    );
    stages.push(mesh);
    c.apply("triangulate-panel",json!([{"command":"apply_to_selection","name":"$panel_inside","operation":{"kind":"triangulate_faces"},"output_prefix":"tri_panel"},{"command":"select_output","name":"panel_triangles","role":"tri_panel.faces"}]));
    let mesh = c.mesh();
    check_preserved(source, &mesh);
    stages.push(mesh);
    c.apply("inset",json!([{"command":"apply_to_selection","name":"$panel_triangles","operation":{"kind":"inset_surface_region","params":{"rings":[{"width":0.125,"depth":0}]}},"output_prefix":"seat"},{"command":"select_output","name":"panel_cap","role":"seat.cap"}]));
    let mesh = c.mesh();
    validate(&mesh).unwrap();
    let cap = face_output(&mut c, "$panel_cap");
    let before_cap = cap
        .iter()
        .map(|f| {
            (
                *f,
                mesh.faces[f]
                    .vertices
                    .iter()
                    .map(|v| mesh.vertices[v])
                    .collect::<Vec<_>>(),
            )
        })
        .collect::<std::collections::BTreeMap<_, _>>();
    stages.push(mesh);
    // Keep the authored inset width and source fixed. Refine after inset:
    // the existing inset guard limits width to 20% of its shortest source edge.
    c.apply("refine-border",json!([{"command":"apply_to_selection","name":"$panel.edges.cut","operation":{"kind":"split_surface_edges","fractions":[0.5]},"output_prefix":"border"}]));
    let mesh = c.mesh();
    check_preserved(stages.last().unwrap(), &mesh);
    stages.push(mesh);
    c.apply("raise",json!([{"command":"apply_to_selection","name":"$panel_cap","operation":{"kind":"extrude_curved_region","params":{"offset":[0,0,0.125],"scale":[1,1],"twist_degrees":0,"segments":1,"pivot":[0,0,0],"tangent":[1,0,0],"direction":[0,0,1]}},"output_prefix":"raised"}]));
    let final_mesh = c.mesh();
    validate(&final_mesh).unwrap();
    for (f, points) in before_cap {
        for (v, p) in final_mesh.faces[&f].vertices.iter().zip(points) {
            let after = final_mesh.vertices[v];
            assert_eq!(after[0], p[0]);
            assert_eq!(after[1], p[1]);
            assert!((f64::from(after[2]) - f64::from(p[2]) - 0.125).abs() < 1e-7);
        }
    }
    for (v, p) in &source.vertices {
        if p[0].abs() == 2. || p[1].abs() == 2. {
            assert_eq!(final_mesh.vertices[v], *p);
        }
    }
    assert!(
        final_mesh
            .faces
            .keys()
            .all(|id| final_mesh.game_attributes.uv1.contains_key(id)
                && final_mesh.game_attributes.colors.contains_key(id))
    );
    stages.push(final_mesh.clone());
    let native = out.join("final.mesh.json");
    c.send(json!({"command":"save","path":native}));
    assert_eq!(Document::load(&native).unwrap().mesh(), &final_mesh);
    c.send(json!({"command":"view","path":out.join("viewer.html")}));
    for (i, mesh) in stages.iter().enumerate() {
        save(out.join(format!("stage-{i}.json")), mesh);
    }
    save(out.join("transcript.json"), &c.transcript);
    save(
        out.join("summary.json"),
        &json!({"reference":reference,"capabilities":capabilities,"stages":stages.len(),"cut_refine_surface_fields_preserved":true,"native_roundtrip_exact":true,"panel_raise":0.125,"final_vertices":final_mesh.vertices.len(),"final_faces":final_mesh.faces.len(),"final_triangles":triangulate(&final_mesh).unwrap().mesh.triangles.len(),"scope":"open faceted shoulder patch; no thickness or rendered appearance certification"}),
    );
    stages
}
#[test]
fn shoulder_surface_split_cut_refine_inset_and_raise() {
    let retained = std::env::var_os("GEOMETRY_SHOULDER_REPORT_DIR");
    let out = retained.as_ref().map(PathBuf::from).unwrap_or_else(|| {
        std::env::temp_dir().join(format!(
            "geometry-shoulder-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    });
    assert!(!out.exists(), "workflow output must be fresh");
    fs::create_dir_all(&out).unwrap();
    let out = fs::canonicalize(out).unwrap();
    let (document, source) = fixture();
    let seed = out.join("seed.mesh.json");
    document.save(&seed).unwrap();
    save(out.join("source.json"), &source);
    let cpu = run(true, &seed, &source, &out.join("reference"));
    let gpu = run(false, &seed, &source, &out.join("gpu"));
    assert_eq!(gpu, cpu);
    save(
        out.join("summary.json"),
        &json!({"stages":cpu.len(),"reference_gpu_exact":true,"all_audits_passed":true}),
    );
    if retained.is_none() {
        fs::remove_dir_all(out).unwrap();
    }
}
