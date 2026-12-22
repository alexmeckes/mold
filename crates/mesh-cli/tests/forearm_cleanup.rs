//! Authored topology cleanup and panel finishing on a frozen curved forearm patch.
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
            let (x, y) = (2. * x as f32 - 2., 3. * y as f32 - 3.);
            mesh.vertices
                .insert(*slot, [x, y, 1. - x * x / 16. - y * y / 36. + x * y / 128.]);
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
            || (p[0][1].abs() == 3. && p[0][1] == p[1][1]);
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
    document
        .apply_commands(
            "fixture-names",
            vec![DocCommand::SetSelection {
                name: "source".into(),
                selection: Selection::faces(mesh.faces.keys().copied()),
            }],
            &mut Reference,
        )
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
fn target(kind: &str, min: [f64; 3], max: [f64; 3], count: usize, mode: &str) -> Value {
    let mut query = json!({"kind":format!("{kind}_bounds"),"min":min,"max":max});
    if kind != "vertex" {
        query["mode"] = json!(mode);
    }
    json!({"source":{"kind":"query","query":query},"entity_kind":kind,"min_count":count,"max_count":count})
}
fn edit(target: Value, operation: Value, prefix: &str) -> Value {
    json!({"command":"apply_to_target","target":target,"operation":operation,"output_prefix":prefix})
}
fn run(reference: bool, seed: &Path, source: &PolyMesh, out: &Path) -> Vec<PolyMesh> {
    fs::create_dir(out).unwrap();
    let mut c = Client::new(reference);
    let capabilities = c.send(json!({"command":"capabilities"}));
    for operation in ["collapse_edge_to", "rotate_triangle_edge"] {
        let d = c.send(json!({"command":"describe_operation","operation":operation}));
        for form in ["operation", "selection_operation", "program_edit"] {
            assert!(d["schemas"][form].is_object());
        }
    }
    c.send(json!({"command":"load","path":seed,"expected_revision":0}));
    let mut stages = vec![];
    let points = vec![
        [-1., -1.5],
        [0., -1.5],
        [1., -1.5],
        [1., 0.],
        [1., 1.5],
        [0., 1.5],
        [-1., 1.5],
        [-1., 0.],
        [-1., -1.5],
    ]
    .into_iter()
    .map(|p| source_point(source, p))
    .collect::<Vec<_>>();
    c.apply("cut",json!([{"command":"apply_to_selection","name":"$source","operation":{"kind":"cut_surface_loop","points":points},"output_prefix":"panel"}]));
    assert_eq!(face_output(&mut c, "panel.inside").len(), 6);
    let mesh = c.mesh();
    check_preserved(source, &mesh);
    stages.push(mesh);
    c.apply(
        "triangulate-upper-left",
        json!([edit(
            target("face", [-2., 0., 0.], [0., 3., 2.], 4, "contained"),
            json!({"kind":"triangulate_faces"}),
            "tri"
        )]),
    );
    let mesh = c.mesh();
    check_preserved(source, &mesh);
    stages.push(mesh);
    c.apply(
        "split",
        json!([edit(
            target("edge", [-2., 0., 0.], [-1., 0., 2.], 1, "contained"),
            json!({"kind":"split_surface_edges","fractions":[0.5]}),
            "split"
        )]),
    );
    let mesh = c.mesh();
    check_preserved(source, &mesh);
    stages.push(mesh);
    // The split adds boundary corners to logical polygons. Publish the frozen
    // upper-left physical triangles explicitly so this contraction retires a
    // real incident triangle rather than only shortening polygon rings.
    c.apply(
        "triangulate-split-upper-left",
        json!([edit(
            target("face", [-2., 0., 0.], [0., 3., 2.], 6, "contained"),
            json!({"kind":"triangulate_faces"}),
            "split_tri"
        )]),
    );
    let mesh = c.mesh();
    check_preserved(source, &mesh);
    stages.push(mesh);
    c.apply("collapse",json!([
        {"command":"select_target","name":"survivor","target":target("vertex",[-1.,0.,0.],[-1.,0.,2.],1,"contained")},
        edit(target("edge",[-1.5,0.,0.],[-1.,0.,2.],1,"contained"),json!({"kind":"collapse_edge_to","target":{"kind":"vertex","selection":"$survivor"},"max_displacement":0.625}),"clean")
    ]));
    let mesh = c.mesh();
    check_preserved(source, &mesh);
    assert_eq!(
        mesh.vertices.len() + 1,
        stages.last().unwrap().vertices.len()
    );
    assert!(
        mesh.faces.len() < stages.last().unwrap().faces.len(),
        "collapse must retire a triangle"
    );
    stages.push(mesh);
    c.apply("rotate",json!([edit(target("edge",[0.5,0.75,0.],[0.5,0.75,2.],1,"intersects"),json!({"kind":"rotate_triangle_edge","max_deviation":0.03125,"max_normal_angle_degrees":30}),"flow")]));
    let mesh = c.mesh();
    validate(&mesh).unwrap();
    assert_eq!(mesh.vertices, stages.last().unwrap().vertices);
    let quality = quality::inspect(
        &mesh,
        Some(stages.last().unwrap()),
        &quality::Options {
            max_samples_per_direction: 4096,
            ..Default::default()
        },
    )
    .unwrap();
    let distance = quality.reference.unwrap().maximum_sampled_distance;
    assert!(
        distance > 1e-4 && distance <= 0.03125,
        "nonplanar rotation must change surface within supplied bound: {distance}"
    );
    stages.push(mesh);
    // Triangulation retires the cut's inside face IDs. Refresh the same frozen
    // physical panel domain; seven faces were counted after cut + triangulation,
    // before split/collapse/rotation. Cleanup leaves that panel count unchanged.
    c.apply(
        "inset",
        json!([edit(
        target("face",[-1.,-1.5,0.],[1.,1.5,2.],7,"contained"),
        json!({"kind":"inset_surface_region","params":{"rings":[{"width":0.125,"depth":0}]}}),
        "seat"
    ),{"command":"select_output","name":"panel_cap","role":"seat.cap"}]),
    );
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
    c.apply("raise",json!([{"command":"apply_to_selection","name":"$panel_cap","operation":{"kind":"extrude_curved_region","params":{"offset":[0,0,0.125],"scale":[1,1],"twist_degrees":0,"segments":1,"pivot":[0,0,0],"tangent":[1,0,0],"direction":[0,0,1]}},"output_prefix":"raised"}]));
    let mesh = c.mesh();
    validate(&mesh).unwrap();
    for (f, points) in before_cap {
        for (v, p) in mesh.faces[&f].vertices.iter().zip(points) {
            let q = mesh.vertices[v];
            assert_eq!(q[0], p[0]);
            assert_eq!(q[1], p[1]);
            assert!((f64::from(q[2]) - f64::from(p[2]) - 0.125).abs() < 1e-7);
        }
    }
    for (v, p) in &source.vertices {
        if p[0].abs() == 2. || p[1].abs() == 3. {
            assert_eq!(mesh.vertices[v], *p);
        }
    }
    assert!(
        mesh.faces
            .keys()
            .all(|f| mesh.game_attributes.uv1.contains_key(f)
                && mesh.game_attributes.colors.contains_key(f))
    );
    stages.push(mesh.clone());
    let native = out.join("final.mesh.json");
    c.send(json!({"command":"save","path":native}));
    assert_eq!(Document::load(&native).unwrap().mesh(), &mesh);
    c.send(json!({"command":"view","path":out.join("viewer.html")}));
    for (i, m) in stages.iter().enumerate() {
        save(out.join(format!("stage-{i}.json")), m);
    }
    save(out.join("transcript.json"), &c.transcript);
    save(
        out.join("summary.json"),
        &json!({"reference":reference,"capabilities":capabilities,"stages":stages.len(),"final_vertices":mesh.vertices.len(),"final_faces":mesh.faces.len(),"final_triangles":triangulate(&mesh).unwrap().mesh.triangles.len(),"rotation_sampled_distance":distance,"rotation_max_deviation":0.03125,"collapse_max_displacement":0.625,"native_roundtrip_exact":true,"scope":"open faceted forearm panel; intentional bounded rotation surface change, no thickness or rendered appearance claim"}),
    );
    stages
}
#[test]
fn forearm_panel_cut_collapse_rotate_inset_and_raise() {
    let retained = std::env::var_os("GEOMETRY_FOREARM_REPORT_DIR");
    let out = retained.as_ref().map(PathBuf::from).unwrap_or_else(|| {
        std::env::temp_dir().join(format!(
            "geometry-forearm-{}-{}",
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
