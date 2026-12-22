//! Ordinary indexed surfaces retain authored coordinates and topology through native replay.
use mesh_document::{program::Program, *};
use mesh_model::{Operation, OperationPlan, PolyMesh};
use serde_json::{Value, json};
use std::collections::BTreeMap;
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "indexed-surface-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        mesh_model::evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn params() -> Value {
    json!({"positions":[[0,0,0],[2,0,0],[2,1,0],[0,1,0]],"faces":[[0,1,2,3]],"face_groups":{"panel":[0]},"vertex_groups":{"handle":[2]},"coordinate_bound":10,"max_rounding_error":1e-6,"material":7})
}
fn operation(p: Value) -> Operation {
    serde_json::from_value(json!({"kind":"indexed_surface","parameters":{"params":p}})).unwrap()
}
fn plan(p: Value) -> std::result::Result<OperationPlan, mesh_model::ModelError> {
    mesh_model::plan(&PolyMesh::default(), &operation(p))
}
#[test]
fn indexed_surface_polygons_groups_and_discovery_preserve_authored_topology() {
    let p = plan(params()).unwrap();
    let m = mesh_model::evaluate_reference(&p).unwrap();
    assert_eq!((m.vertices.len(), m.faces.len(), m.edges.len()), (4, 1, 4));
    let face = m.faces.values().next().unwrap();
    assert_eq!(face.material, 7);
    assert!(face.quad_diagonal.is_none());
    assert_eq!(face.corner_uvs, vec![[0., 0.]; 4]);
    assert_eq!(
        p.vertex_roles["group_handle"],
        vec![p.vertex_roles["points"][2]]
    );
    let corners = face
        .vertices
        .iter()
        .map(|v| m.vertices[v])
        .collect::<Vec<_>>();
    assert_eq!(
        corners,
        vec![[0., 0., 0.], [2., 0., 0.], [2., 1., 0.], [0., 1., 0.]]
    );
    let description = mesh_document::schema::describe_operation("indexed_surface").unwrap();
    assert!(description["schemas"]["selection_operation"].is_null());
    assert!(description["schemas"]["program_edit"].is_null());
    assert!(description["schemas"]["program_action"].is_object());
    let example: Operation =
        serde_json::from_value(description["examples"]["direct_operation"].clone()).unwrap();
    mesh_model::plan(&PolyMesh::default(), &example).unwrap();
    assert!(
        serde_json::from_value::<Operation>(json!({"kind":"indexed_surface","params":params()}))
            .is_err()
    );
}
#[test]
fn indexed_surface_native_reopen_coordinate_parameter_edit_and_atomic_rejection() {
    let mut p = params();
    // Both right corners share a retained width control, preserving planarity.
    p["positions"][1][0] = json!({"parameter":"width"});
    p["positions"][2][0] = json!({"parameter":"width"});
    let definition:Program=serde_json::from_value(json!({"version":1,"parameters":{"width":{"value":2.0000000000000004,"min":0,"max":20}},"steps":[{"name":"sheet","action":{"kind":"indexed_surface","params":p}}]})).unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "construct",
        vec![Command::DefineProgram {
            program: definition.clone(),
        }],
        &mut Reference,
    )
    .unwrap();
    assert_eq!(d.content().outputs["sheet.group_panel"].entities.len(), 1);
    assert_eq!(
        d.content().outputs["sheet.vertices.group_handle"]
            .entities
            .len(),
        1
    );
    assert_eq!(
        d.content().outputs["sheet.vertices.points"].entities.len(),
        4
    );
    let directory = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../artifacts/local")
        .join(format!(
            "indexed-surface-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("surface.mesh.json");
    d.save(&path).unwrap();
    let mut reopened = Document::load(&path).unwrap();
    assert_eq!(
        reopened.content().program.as_ref().unwrap().definition,
        definition
    );
    reopened
        .apply_commands(
            "width",
            vec![Command::SetParameters {
                values: BTreeMap::from([("width".into(), 3.)]),
            }],
            &mut Reference,
        )
        .unwrap();
    assert!(
        reopened
            .mesh()
            .vertices
            .values()
            .any(|q| *q == [3., 1., 0.])
    );
    assert_eq!(
        reopened.content().outputs["sheet.vertices.group_handle"]
            .entities
            .len(),
        1
    );
    let prior = reopened.to_json().unwrap();
    for width in [0., 11.] {
        assert!(
            reopened
                .apply_commands(
                    "invalid",
                    vec![Command::SetParameters {
                        values: BTreeMap::from([("width".into(), width)])
                    }],
                    &mut Reference
                )
                .is_err()
        );
        assert_eq!(reopened.to_json().unwrap(), prior);
    }
    assert_eq!(
        Document::from_json(&reopened.to_current_json().unwrap())
            .unwrap()
            .content(),
        reopened.content()
    );
    std::fs::remove_dir_all(directory).unwrap();
}
#[test]
fn indexed_surface_invalid_structure_precision_contacts_and_budget_reject() {
    for faces in [
        json!([]),
        json!([[0, 1]]),
        json!([[0, 1, 2, 0]]),
        json!([[0, 1, 2, 4]]),
        json!([[0, 1, 2]]),
    ] {
        let mut p = params();
        p["faces"] = faces;
        assert!(plan(p).is_err());
    }
    for (key, value) in [
        ("face_groups", json!({"bad":[1]})),
        ("face_groups", json!({"bad":[0,0]})),
        ("face_groups", json!({"bad":[]})),
        ("vertex_groups", json!({"bad":[4]})),
        ("vertex_groups", json!({"bad.name":[0]})),
    ] {
        let mut p = params();
        p[key] = value;
        assert!(plan(p).is_err());
    }
    let mut p = params();
    p["positions"][2][2] = json!(0.1);
    assert!(plan(p.clone()).is_err(), "warped quad must reject");
    p["faces"] = json!([[0, 1, 2], [0, 2, 3]]);
    assert!(plan(p).is_ok(), "explicit authored triangles may fold");
    let mut p = params();
    p["positions"] = json!([[0, 0, 0], [2, 1, 0], [2, 0, 0], [0, 1, 0]]);
    assert!(plan(p).is_err(), "bow tie");
    let mut p = params();
    p["faces"] = json!([[0, 1, 2], [0, 3, 2]]);
    assert!(plan(p).is_err(), "inconsistent shared winding");
    for (key, value) in [
        ("coordinate_bound", json!(0)),
        ("coordinate_bound", json!(1)),
        ("max_rounding_error", json!(-1)),
    ] {
        let mut p = params();
        p[key] = value;
        assert!(plan(p).is_err());
    }
    let mut p = params();
    p["positions"][0][0] = json!(0.1);
    p["max_rounding_error"] = json!(0);
    assert!(plan(p).is_err());
    let mut p = params();
    p["positions"][0][0] = json!(1e-300);
    assert!(plan(p).is_err());
    let mut p = params();
    p["positions"] = json!(vec![[0., 0., 0.]; 16_385]);
    assert!(plan(p).is_err());
    let mut p = params();
    p["faces"] = json!(vec![vec![0u32, 1, 2]; 16_385]);
    assert!(plan(p).is_err());
    let mut p = params();
    p["faces"] = json!([vec![0u32; 65]]);
    assert!(plan(p).is_err());
    let mut p = params();
    p["positions"] = json!(vec![[0., 0., 0.]; 64]);
    p["faces"] = json!(vec![(0..64u32).collect::<Vec<_>>(); 1025]);
    assert!(plan(p).unwrap_err().to_string().contains("65536 corners"));
    let oversized_source = PolyMesh {
        vertices: (1..=100_000u64).map(|i| (i.into(), [0., 0., 0.])).collect(),
        ..Default::default()
    };
    assert!(
        mesh_model::plan(&oversized_source, &operation(params()))
            .unwrap_err()
            .to_string()
            .contains("entity or derived triangle budgets")
    );
    let p = operation(params());
    let source = PolyMesh {
        next_id: u64::MAX,
        ..Default::default()
    };
    assert!(mesh_model::plan(&source, &p).is_err());
}
#[test]
fn indexed_surface_append_retains_unrelated_geometry_and_attributes() {
    let mut source = mesh_model::evaluate_reference(&plan(params()).unwrap()).unwrap();
    for q in source.vertices.values_mut() {
        q[2] += 3.;
    }
    for f in source.faces.values_mut() {
        f.shading = mesh_model::FaceShading::Smooth;
        f.corner_uvs = vec![[0.2, 0.7]; 4];
    }
    for e in source.edges.values_mut() {
        e.seam = true;
        e.crease = 0.7;
    }
    let face = *source.faces.keys().next().unwrap();
    source
        .game_attributes
        .colors
        .insert(face, vec![[0.1, 0.2, 0.3, 1.]; 4]);
    source.game_attributes.uv1.insert(face, vec![[0.4, 0.5]; 4]);
    let appended =
        mesh_model::evaluate_reference(&mesh_model::plan(&source, &operation(params())).unwrap())
            .unwrap();
    for (id, q) in &source.vertices {
        assert_eq!(&appended.vertices[id], q);
    }
    for (id, f) in &source.faces {
        assert_eq!(&appended.faces[id], f);
    }
    for (id, e) in &source.edges {
        assert_eq!(&appended.edges[id], e);
    }
    assert_eq!(appended.game_attributes, source.game_attributes);
    assert!(
        mesh_model::plan(&appended, &operation(params())).is_err(),
        "coincident independent append must reject"
    );
}

#[test]
fn indexed_surface_closed_cube_and_concave_polygon_have_independent_area_volume() {
    let mut p = params();
    p["positions"] = json!([
        [0, 0, 0],
        [2, 0, 0],
        [2, 1, 0],
        [0, 1, 0],
        [0, 0, 3],
        [2, 0, 3],
        [2, 1, 3],
        [0, 1, 3]
    ]);
    p["faces"] = json!([
        [3, 2, 1, 0],
        [4, 5, 6, 7],
        [0, 1, 5, 4],
        [1, 2, 6, 5],
        [2, 3, 7, 6],
        [3, 0, 4, 7]
    ]);
    let m = mesh_model::evaluate_reference(&plan(p).unwrap()).unwrap();
    let mut volume = 0f64;
    for f in m.faces.values() {
        let q = f
            .vertices
            .iter()
            .map(|v| m.vertices[v].map(f64::from))
            .collect::<Vec<_>>();
        for i in 1..q.len() - 1 {
            let (a, b, c) = (q[0], q[i], q[i + 1]);
            volume += (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.;
        }
    }
    assert!((volume - 6.).abs() < 1e-12);
    let mut incidence = BTreeMap::new();
    for f in m.faces.values() {
        for i in 0..f.vertices.len() {
            let mut edge = [f.vertices[i], f.vertices[(i + 1) % f.vertices.len()]];
            edge.sort();
            *incidence.entry(edge).or_insert(0usize) += 1;
        }
    }
    assert!(incidence.values().all(|&n| n == 2));
    let mut p = params();
    p["positions"] = json!([[0, 0, 0], [2, 0, 0], [2, 2, 0], [1, 1, 0], [0, 2, 0]]);
    p["faces"] = json!([[0, 1, 2, 3, 4]]);
    let m = mesh_model::evaluate_reference(&plan(p).unwrap()).unwrap();
    let f = m.faces.values().next().unwrap();
    assert_eq!(f.vertices.len(), 5);
    let q = f.vertices.iter().map(|v| m.vertices[v]).collect::<Vec<_>>();
    let area = (0..q.len())
        .map(|i| {
            let j = (i + 1) % q.len();
            f64::from(q[i][0]) * f64::from(q[j][1]) - f64::from(q[i][1]) * f64::from(q[j][0])
        })
        .sum::<f64>()
        / 2.;
    assert_eq!(area, 3.);
}
