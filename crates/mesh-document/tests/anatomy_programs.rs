use mesh_document::{program::Program, *};
use mesh_model::*;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-reference"
    }
    fn execute(&mut self, plan: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        evaluate_reference(plan).map_err(|e| e.to_string())
    }
}
fn imported(text: &str) -> PolyMesh {
    obj::import_obj(text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh
}
fn square() -> PolyMesh {
    let mut mesh = imported("v 0 0 0\nv 2 0 0\nv 2 2 0\nv 0 2 0\nf 1 2 3\nf 1 3 4\n");
    for (i, f) in mesh.faces.values_mut().enumerate() {
        f.material = (i as u32 + 1) * 10;
    }
    attributes(&mut mesh);
    mesh
}
fn attributes(mesh: &mut PolyMesh) {
    for (&id, f) in &mut mesh.faces {
        f.shading = FaceShading::Smooth;
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| [mesh.vertices[v][0] / 4., mesh.vertices[v][1] / 4.])
            .collect();
        mesh.game_attributes.uv1.insert(id, f.corner_uvs.clone());
        mesh.game_attributes.colors.insert(
            id,
            f.corner_uvs
                .iter()
                .map(|p| [p[0], p[1], 0.25, 1.])
                .collect(),
        );
    }
}
fn query_target(query: Value, count: usize, kind: &str) -> Value {
    json!({"source":{"kind":"query","query":query},"entity_kind":kind,"min_count":count,"max_count":count})
}
fn material(n: u32, count: usize) -> Value {
    query_target(json!({"kind":"material","material":n}), count, "face")
}
fn vertex(point: [f32; 3]) -> Value {
    query_target(
        json!({"kind":"vertex_bounds","min":point,"max":point}),
        1,
        "vertex",
    )
}
fn define(value: Value) -> Command {
    Command::DefineProgram {
        program: serde_json::from_value::<Program>(value).unwrap(),
    }
}
fn update(name: &str, value: f64) -> Vec<Command> {
    vec![Command::SetParameters {
        values: BTreeMap::from([(name.into(), value)]),
    }]
}
fn at(mesh: &PolyMesh, point: [f32; 3]) -> VertexId {
    *mesh.vertices.iter().find(|(_, p)| **p == point).unwrap().0
}
fn mesh_after_native_regeneration(d: &mut Document, commands: Vec<Command>) -> PolyMesh {
    let mut loaded = Document::from_json(&d.to_json().unwrap()).unwrap();
    d.apply_commands("regenerate", commands.clone(), &mut Reference)
        .unwrap();
    loaded
        .apply_commands("regenerate", commands.clone(), &mut Reference)
        .unwrap();
    assert_eq!(d.content(), loaded.content());
    let content = d.content().clone();
    assert!(
        d.apply_commands("regenerate", commands, &mut Reference)
            .unwrap()
            .replayed
    );
    assert_eq!(d.content(), &content);
    d.mesh().clone()
}

#[test]
fn program_scalar_json_preserves_the_f64_bits_required_by_native_checksums() {
    // These harmonic guide literals previously parsed one ULP away from the
    // saved value, changing the typed native payload and failing its checksum.
    for (value, bits) in [
        (1.0530884041331803, 0x3ff0_d973_39f8_c80d_u64),
        (2.6048679678530426, 0x4004_d6c5_0462_9d48_u64),
    ] {
        let scalar = program::Scalar::Literal(value);
        let text = serde_json::to_string(&scalar).unwrap();
        let decoded: program::Scalar = serde_json::from_str(&text).unwrap();
        let program::Scalar::Literal(decoded) = decoded else {
            panic!("literal changed scalar kind")
        };
        assert_eq!(decoded.to_bits(), bits);
    }
}

#[test]
fn curve_program_regenerates_depth_masks_and_routes_with_exact_pins_and_native_replay() {
    let source = square();
    let pin = at(&source, [0.; 3]);
    let half = at(&source, [2., 0., 0.]);
    let free = at(&source, [2., 2., 0.]);
    let program = json!({"version":1,"parameters":{"depth":{"value":0.2,"min":0.01,"max":0.5},"mask":{"value":0.5,"min":0.,"max":1.}},"steps":[{"name":"sculpt","action":{"kind":"edit","target":material(10,1),"operation":{"kind":"curve_sculpt","pins":vertex([0.;3]),"masks":[{"target":vertex([2.,0.,0.]),"weight":{"parameter":"mask"}}],"params":{"path":{"spans":[{"route":[material(10,1)],"start":[0.8,0.1,0.1],"end":[0.1,0.1,0.8]}],"closed":false,"mark_seam":false},"samples":[{"width":4.,"depth":{"parameter":"depth"}},{"width":4.,"depth":{"parameter":"depth"}}],"brush":"clay","falloff":"constant","symmetry":null}}}}]});
    let mut d = Document::new(source.clone()).unwrap();
    let commands = vec![define(program)];
    d.apply_commands("curve", commands.clone(), &mut Reference)
        .unwrap();
    assert!(
        d.apply_commands("curve", commands, &mut Reference)
            .unwrap()
            .replayed
    );
    assert_eq!(d.mesh().vertices[&pin], source.vertices[&pin]);
    assert!((d.mesh().vertices[&half][2] - 0.1).abs() < 1e-6);
    assert!((d.mesh().vertices[&free][2] - 0.2).abs() < 1e-6);
    assert_eq!(
        d.content().outputs["sculpt.vertices.pinned"].entities.len(),
        1
    );
    let previous = d.content().clone();
    let result = mesh_after_native_regeneration(
        &mut d,
        vec![Command::SetParameters {
            values: BTreeMap::from([("depth".into(), 0.3), ("mask".into(), 0.25)]),
        }],
    );
    assert_eq!(result.vertices[&pin], source.vertices[&pin]);
    assert!((result.vertices[&half][2] - 0.075).abs() < 1e-6);
    assert!((result.vertices[&free][2] - 0.3).abs() < 1e-6);
    assert_eq!(result.faces, source.faces);
    assert_eq!(result.edges, source.edges);
    assert_eq!(result.game_attributes, source.game_attributes);
    let current = d.content().clone();
    let revision = d.revision();
    assert!(
        d.apply_commands("invalid_depth", update("depth", 0.6), &mut Reference)
            .is_err()
    );
    assert_eq!(d.content(), &current);
    assert_eq!(d.revision(), revision);
    d.undo().unwrap();
    assert_eq!(d.content(), &previous);
    d.redo().unwrap();
    assert_eq!(d.content(), &current);
}

#[test]
fn surface_trace_program_rebinds_each_route_target_and_regenerates_scalar_anchors() {
    let source = square();
    let primary = query_target(
        json!({"kind":"face_bounds","min":[0.,0.,0.],"max":[2.,2.,0.],"mode":"contained"}),
        2,
        "face",
    );
    let inverse = json!({"parameter":"height","scale":-1.,"offset":1.});
    let height = json!({"parameter":"height"});
    let program = json!({"version":1,"parameters":{"height":{"value":0.4,"min":0.,"max":1.}},"steps":[{"name":"cut","action":{"kind":"edit","target":primary,"operation":{"kind":"surface_trace","params":{"spans":[{"route":[material(10,1),material(20,1)],"start":[0.,inverse,height],"end":[inverse,0.,height]}],"closed":false,"mark_seam":true}}}}]});
    let mut d = Document::new(source.clone()).unwrap();
    let commands = vec![define(program.clone())];
    d.apply_commands("cut", commands.clone(), &mut Reference)
        .unwrap();
    assert!(
        d.apply_commands("cut", commands, &mut Reference)
            .unwrap()
            .replayed
    );
    assert_eq!(d.content().outputs["cut.edges.cut"].entities.len(), 2);
    let old_inserted = d.content().outputs["cut.vertices.inserted"]
        .entities
        .clone();
    for entity in &old_inserted {
        if let EntityRef::Vertex(v) = entity {
            assert!((d.mesh().vertices[v][1] - 0.8).abs() < 1e-6);
        } else {
            panic!("wrong role")
        }
    }
    let previous = d.content().clone();
    let result = mesh_after_native_regeneration(&mut d, update("height", 0.6));
    assert_eq!(result.vertices.len(), 7);
    for (&v, &p) in &source.vertices {
        assert_eq!(result.vertices[&v], p);
    }
    for entity in &old_inserted {
        if let EntityRef::Vertex(v) = entity {
            assert!(!result.vertices.contains_key(v));
        }
    }
    for entity in &d.content().outputs["cut.vertices.inserted"].entities {
        if let EntityRef::Vertex(v) = entity {
            assert!((result.vertices[v][1] - 1.2).abs() < 1e-6);
        }
    }
    for entity in &d.content().outputs["cut.edges.cut"].entities {
        if let EntityRef::Edge(e) = entity {
            assert!(result.edges[e].seam);
        }
    }
    for (&id, f) in &result.faces {
        for (i, v) in f.vertices.iter().enumerate() {
            let p = result.vertices[v];
            let uv = f.corner_uvs[i];
            assert!((uv[0] - p[0] / 4.).abs() < 1e-6 && (uv[1] - p[1] / 4.).abs() < 1e-6);
            assert_eq!(result.game_attributes.uv1[&id][i], uv);
            let color = result.game_attributes.colors[&id][i];
            assert!((color[0] - uv[0]).abs() < 1e-6 && (color[1] - uv[1]).abs() < 1e-6);
            assert_eq!([color[2], color[3]], [0.25, 1.]);
        }
    }
    let current = d.content().clone();
    let revision = d.revision();
    assert!(
        d.apply_commands("vertex_contact", update("height", 0.), &mut Reference)
            .is_err()
    );
    assert_eq!(d.content(), &current);
    assert_eq!(d.revision(), revision);
    d.undo().unwrap();
    assert_eq!(d.content(), &previous);
    d.redo().unwrap();
    assert_eq!(d.content(), &current);
    let mut wrong = program;
    wrong["steps"][0]["action"]["operation"]["params"]["spans"][0]["route"][0] = query_target(
        json!({"kind":"normal","direction":[0,0,1],"min_dot":0.999}),
        1,
        "face",
    );
    let error = d
        .apply_commands(
            "wrong_route_count",
            vec![Command::ReplaceProgram {
                program: serde_json::from_value(wrong).unwrap(),
            }],
            &mut Reference,
        )
        .unwrap_err();
    assert!(error.to_string().contains("cut"), "{error}");
    assert_eq!(d.content(), &current);
}

fn grid() -> PolyMesh {
    let mut text = String::new();
    for y in 0..5 {
        for x in 0..5 {
            text.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for y in 0..4 {
        for x in 0..4 {
            let a = y * 5 + x + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 6, a + 5));
        }
    }
    let mut mesh = imported(&text);
    for f in mesh.faces.values_mut() {
        f.material = 7;
    }
    attributes(&mut mesh);
    mesh
}
fn quartet_guides() -> Vec<[f64; 3]> {
    let topology = mesh_model::quad_junction::QuadJunctionTopology::HorizontalPoleQuartet {};
    let mut points = vec![];
    points.extend((0..4).map(|x| [x as f64, 0., 0.]));
    points.extend((0..4).map(|y| [4., y as f64, 0.]));
    points.extend((1..=4).rev().map(|x| [x as f64, 4., 0.]));
    points.extend((1..=4).rev().map(|y| [0., y as f64, 0.]));
    for y in 1..4 {
        for x in 1..4 {
            points.push([x as f64, y as f64, 0.]);
        }
    }
    let mut graph = vec![BTreeSet::new(); 25];
    for quad in topology.quads(16).unwrap() {
        for i in 0..4 {
            let a = quad[i] as usize;
            let b = quad[(i + 1) % 4] as usize;
            graph[a].insert(b);
            graph[b].insert(a);
        }
    }
    for _ in 0..500 {
        for i in 16..25 {
            points[i] = std::array::from_fn(|k| {
                graph[i].iter().map(|&j| points[j][k]).sum::<f64>() / graph[i].len() as f64
            });
        }
    }
    points[16..].to_vec()
}

#[test]
fn quad_junction_program_regenerates_scalar_guides_preserves_boundary_and_native_history() {
    let source = grid();
    let guides = quartet_guides()
        .into_iter()
        .map(|p| json!([p[0],p[1],{"parameter":"bulge"}]))
        .collect::<Vec<_>>();
    let program = json!({"version":1,"parameters":{"bulge":{"value":0.04,"min":0.,"max":0.2}},"steps":[{"name":"junction","action":{"kind":"edit","target":material(7,16),"operation":{"kind":"quad_junction","params":{"boundary_anchor":[0.,0.,0.],"anchor_tolerance":0.0001,"interior_points":guides,"topology":{"kind":"horizontal_pole_quartet"},"reference":null}}}}]});
    let mut d = Document::new(source.clone()).unwrap();
    let commands = vec![define(program)];
    d.apply_commands("quartet", commands.clone(), &mut Reference)
        .unwrap();
    assert!(
        d.apply_commands("quartet", commands, &mut Reference)
            .unwrap()
            .replayed
    );
    assert_eq!(
        d.content().outputs["junction.vertices.poles_3"]
            .entities
            .len(),
        2
    );
    assert_eq!(
        d.content().outputs["junction.vertices.poles_5"]
            .entities
            .len(),
        2
    );
    let previous = d.content().clone();
    let old_interior = d.content().outputs["junction.vertices.interior"]
        .entities
        .clone();
    let result = mesh_after_native_regeneration(&mut d, update("bulge", 0.08));
    assert_eq!((result.vertices.len(), result.faces.len()), (25, 16));
    for entity in old_interior {
        if let EntityRef::Vertex(v) = entity {
            assert!(!result.vertices.contains_key(&v));
        }
    }
    for entity in &d.content().outputs["junction.vertices.interior"].entities {
        if let EntityRef::Vertex(v) = entity {
            assert!((result.vertices[v][2] - 0.08).abs() < 1e-6);
        }
    }
    for entity in &d.content().outputs["junction.vertices.boundary"].entities {
        if let EntityRef::Vertex(v) = entity {
            assert_eq!(result.vertices[v], source.vertices[v]);
        }
    }
    for (&id, f) in &result.faces {
        for (i, v) in f.vertices.iter().enumerate() {
            let p = result.vertices[v];
            let uv = f.corner_uvs[i];
            assert!((uv[0] - p[0] / 4.).abs() < 1e-6 && (uv[1] - p[1] / 4.).abs() < 1e-6);
            assert_eq!(result.game_attributes.uv1[&id][i], uv);
            let color = result.game_attributes.colors[&id][i];
            assert!((color[0] - uv[0]).abs() < 1e-6 && (color[1] - uv[1]).abs() < 1e-6);
            assert_eq!([color[2], color[3]], [0.25, 1.]);
        }
    }
    let current = d.content().clone();
    let revision = d.revision();
    assert!(
        d.apply_commands("too_far", update("bulge", 0.3), &mut Reference)
            .is_err()
    );
    assert_eq!(d.content(), &current);
    assert_eq!(d.revision(), revision);
    d.undo().unwrap();
    assert_eq!(d.content(), &previous);
    d.redo().unwrap();
    assert_eq!(d.content(), &current);
}
