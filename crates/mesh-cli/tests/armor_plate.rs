//! One bounded composition of vertex cuts, physical refinement and panel finishing.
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
    let mut vertices = [[VertexId(0); 5]; 5];
    for (y, row) in vertices.iter_mut().enumerate() {
        for (x, slot) in row.iter_mut().enumerate() {
            *slot = VertexId(mesh.next_id);
            mesh.next_id += 1;
            let corner = (x == 0 || x == 4) && (y == 0 || y == 4);
            mesh.vertices.insert(
                *slot,
                [x as f32 - 2., y as f32 - 2., if corner { 0.25 } else { 0. }],
            );
        }
    }
    let mut ordinary = vec![];
    let mut panel = None;
    let mut curved = None;
    for y in 0..4 {
        for x in 0..4 {
            let id = FaceId(mesh.next_id);
            mesh.next_id += 1;
            let ring = vec![
                vertices[y][x],
                vertices[y][x + 1],
                vertices[y + 1][x + 1],
                vertices[y + 1][x],
            ];
            let warped = (x == 0 || x == 3) && (y == 0 || y == 3);
            let uv = ring
                .iter()
                .map(|v| {
                    let p = mesh.vertices[v];
                    [p[0], p[1]]
                })
                .collect::<Vec<_>>();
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
                    quad_diagonal: warped.then_some(QuadDiagonal::ZeroTwo),
                    hole_starts: vec![],
                    hole_names: vec![],
                },
            );
            if !warped {
                ordinary.push(id);
            }
            if x == 1 && y == 2 {
                panel = Some(id);
            }
            if x == 0 && y == 3 {
                curved = Some(id);
            }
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
    let mut commands = vec![];
    for (name, ids) in [
        ("cut_domain", ordinary),
        ("panel_seed", vec![panel.unwrap()]),
        ("curved_corner", vec![curved.unwrap()]),
    ] {
        commands.push(DocCommand::SetSelection {
            name: name.into(),
            selection: Selection::faces(ids),
        });
    }
    for (name, v) in [
        ("path_start", vertices[1][0]),
        ("path_mid", vertices[2][2]),
        ("path_end", vertices[3][4]),
    ] {
        commands.push(DocCommand::SetSelection {
            name: name.into(),
            selection: Selection {
                entities: vec![EntityRef::Vertex(v)],
            },
        });
    }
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
fn run(reference: bool, seed: &Path, source: &PolyMesh, out: &Path) -> Vec<PolyMesh> {
    fs::create_dir(out).unwrap();
    let mut c = Client::new(reference);
    let capabilities = c.send(json!({"command":"capabilities"}));
    for op in [
        "connect_vertex_path",
        "knife_vertex_path",
        "subdivide_surface_faces",
    ] {
        let schema = c.send(json!({"command":"describe_operation","operation":op}));
        assert!(schema["schemas"]["operation"].is_object());
    }
    c.send(json!({"command":"load","path":seed,"expected_revision":0}));
    let mut stages = vec![];
    c.apply("connect",json!([{"command":"apply_to_selection","name":"$cut_domain","operation":{"kind":"connect_vertex_path","vertices":["$path_start","$path_mid","$path_end"]},"output_prefix":"route"}]));
    let mesh = c.mesh();
    check_preserved(source, &mesh);
    stages.push(mesh);
    c.apply("panel-cut",json!([{"command":"apply_to_selection","name":"$panel_seed","operation":{"kind":"knife_vertex_path","points":[[-1,0,0],[0,1,0]]},"output_prefix":"panel"},{"command":"select_output","name":"panel_patch","role":"panel.cut_faces"}]));
    let mesh = c.mesh();
    check_preserved(source, &mesh);
    stages.push(mesh);
    c.apply("refine",json!([{"command":"apply_to_selection","name":"$curved_corner","operation":{"kind":"subdivide_surface_faces","segments":2},"output_prefix":"refined"}]));
    let mesh = c.mesh();
    check_preserved(source, &mesh);
    stages.push(mesh);
    c.apply("inset",json!([{"command":"apply_to_selection","name":"$panel_patch","operation":{"kind":"inset_surface_region","params":{"rings":[{"width":0.125,"depth":0}]}},"output_prefix":"seat"},{"command":"select_output","name":"panel_cap","role":"seat.cap"}]));
    stages.push(c.mesh());
    c.apply("raise",json!([{"command":"apply_to_selection","name":"$panel_cap","operation":{"kind":"extrude_curved_region","params":{"offset":[0,0,0.125],"scale":[1,1],"twist_degrees":0,"segments":1,"pivot":[-0.5,0.5,0],"tangent":[1,0,0],"direction":[0,0,1]}},"output_prefix":"raised"}]));
    let final_mesh = c.mesh();
    validate(&final_mesh).unwrap();
    assert_eq!(final_mesh.vertices.len(), 40);
    assert_eq!(final_mesh.faces.len(), 36);
    assert_eq!(triangulate(&final_mesh).unwrap().mesh.triangles.len(), 60);
    assert!((area(&final_mesh) - area(source) - 0.375).abs() < 1e-6);
    for (v, p) in &source.vertices {
        assert_eq!(final_mesh.vertices[v], *p);
    }
    assert_eq!(
        final_mesh
            .faces
            .values()
            .filter(|f| f
                .vertices
                .iter()
                .all(|v| final_mesh.vertices[v][2] == 0.125))
            .count(),
        2
    );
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
    let reopened = Document::load(&native).unwrap();
    assert_eq!(reopened.mesh(), &final_mesh);
    c.send(json!({"command":"view","path":out.join("viewer.html")}));
    for (i, mesh) in stages.iter().enumerate() {
        save(out.join(format!("stage-{i}.json")), mesh);
    }
    save(out.join("transcript.json"), &c.transcript);
    save(
        out.join("summary.json"),
        &json!({"reference":reference,"capabilities":capabilities,"stages":stages.len(),"source_vertices_preserved":true,"cut_and_refine_surface_fields_preserved":true,"added_panel_wall_area":area(&final_mesh)-area(source),"native_roundtrip_exact":true,"scope":"open faceted armor surface with raised inset panel; no solid thickness or rendered material certification"}),
    );
    stages
}
#[test]
fn curved_armor_plate_vertex_cuts_refinement_and_panel_finishing() {
    let retained = std::env::var_os("GEOMETRY_ARMOR_REPORT_DIR");
    let out = retained.as_ref().map(PathBuf::from).unwrap_or_else(|| {
        std::env::temp_dir().join(format!(
            "geometry-armor-{}-{}",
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
    assert_eq!(
        gpu, cpu,
        "all materialized stage meshes must match reference exactly"
    );
    save(
        out.join("summary.json"),
        &json!({"stages":5,"reference_gpu_exact":true,"all_audits_passed":true,"source_vertices":source.vertices.len(),"source_faces":source.faces.len(),"final_vertices":cpu.last().unwrap().vertices.len(),"final_faces":cpu.last().unwrap().faces.len()}),
    );
    if retained.is_none() {
        fs::remove_dir_all(out).unwrap();
    }
}
