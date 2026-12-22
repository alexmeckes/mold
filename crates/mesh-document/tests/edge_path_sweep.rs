use mesh_document::{
    program::{Program, Scalar},
    *,
};
use mesh_model::{OperationPlan, PolyMesh, VertexId};
use serde_json::{Value, json};
use std::collections::BTreeMap;
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "source-edge-sweep-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        mesh_model::evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../../docs/examples/edge-path-sweep/program.json"
    ))
    .unwrap()
}
fn program(v: Value) -> Program {
    serde_json::from_value(v).unwrap()
}
fn vertices(c: &Content, role: &str) -> Vec<VertexId> {
    c.outputs[role]
        .entities
        .iter()
        .map(|r| match r {
            EntityRef::Vertex(v) => *v,
            _ => panic!("wrong vertex role"),
        })
        .collect()
}
fn check(c: &Content, width: f64) {
    let guide = vertices(c, "bead.vertices.guide");
    let created = vertices(c, "bead.vertices.created");
    assert_eq!(guide.len(), 32);
    assert_eq!(created.len(), 32 * 8);
    let points = guide
        .iter()
        .map(|v| c.mesh.vertices[v].map(f64::from))
        .collect::<Vec<_>>();
    assert!((points[0][0] - width / 2.).abs() <= 1e-7);
    assert!(points.iter().all(|p| p[2] == 0.));
    let q = 0.5_f64.sqrt();
    let section = [
        [1., 0.],
        [q, q],
        [0., 1.],
        [-q, q],
        [-1., 0.],
        [-q, -q],
        [0., -1.],
        [q, -q],
    ];
    let norm = |v: [f64; 3]| {
        let length = v[0].hypot(v[1]).hypot(v[2]);
        v.map(|x| x / length)
    };
    for i in 0..32 {
        let ring = vertices(c, &format!("bead.vertices.ring_{i}"));
        assert_eq!(ring.as_slice(), &created[i * 8..(i + 1) * 8]);
        let before = norm(std::array::from_fn(|k| {
            points[i][k] - points[(i + 31) % 32][k]
        }));
        let after = norm(std::array::from_fn(|k| {
            points[(i + 1) % 32][k] - points[i][k]
        }));
        let tangent = norm(std::array::from_fn(|k| before[k] + after[k]));
        let x = [-tangent[1], tangent[0], 0.];
        for (vertex, local) in ring.iter().zip(section) {
            let p = c.mesh.vertices[vertex].map(f64::from);
            let expected = std::array::from_fn::<_, 3, _>(|k| {
                points[i][k]
                    + 0.04 * local[0] * x[k]
                    + if k == 2 { 0.08 + 0.04 * local[1] } else { 0. }
            });
            assert!(
                p.iter().zip(expected).all(|(a, b)| (a - b).abs() < 2e-7),
                "station{i}: {p:?} expected{expected:?}"
            );
            assert!(p[2] >= 0.03999999, "positive panel clearance");
        }
    }
    let walls = &c.outputs["bead.sweep"].entities;
    assert_eq!(walls.len(), 32 * 8 * 2);
    for r in walls {
        let EntityRef::Face(f) = r else {
            panic!("wrong face role")
        };
        assert_eq!(c.mesh.faces[f].material, 3);
    }
}
#[test]
fn source_edge_sweep_editable_hatch_uses_actual_guide_preview_replay_regeneration_and_native() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let command = Command::DefineProgram {
        program: program(fixture()),
    };
    d.apply_commands("bead", vec![command.clone()], &mut Reference)
        .unwrap();
    check(d.content(), 2.4);
    assert!(
        d.apply_commands("bead", vec![command], &mut Reference)
            .unwrap()
            .replayed
    );
    let before = d.content().clone();
    let changes = vec![Command::SetParameters {
        values: BTreeMap::from([("width".into(), 2.7)]),
    }];
    let pending = d
        .prepare_commands("wider", changes.clone(), &mut Reference)
        .unwrap();
    assert_eq!(d.content(), &before);
    check(pending.preview(), 2.7);
    d.commit(pending).unwrap();
    check(d.content(), 2.7);
    assert!(
        d.apply_commands("wider", changes, &mut Reference)
            .unwrap()
            .replayed
    );
    d.undo().unwrap();
    check(d.content(), 2.4);
    d.redo().unwrap();
    check(d.content(), 2.7);
    let reopened = Document::from_json(&d.to_json().unwrap()).unwrap();
    assert_eq!(reopened.content(), d.content());
    check(reopened.content(), 2.7);
}
#[test]
fn source_edge_sweep_rejects_anchor_counts_nonadjacency_resource_and_contact_atomically() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "bead",
        vec![Command::DefineProgram {
            program: program(fixture()),
        }],
        &mut Reference,
    )
    .unwrap();
    let before = d.content().clone();
    let revision = d.revision();
    let mut bads = vec![];
    let mut bad = fixture();
    bad["steps"][1]["action"]["operation"]["params"]["ordering"]["seam"]["max_count"] = json!(2);
    bads.push(bad);
    let mut bad = fixture();
    bad["steps"][0]["action"]["params"]["vertex_groups"]["next"] = json!([16]);
    bads.push(bad);
    let mut bad = fixture();
    bad["steps"][1]["action"]["operation"]["params"]["initial_up"] = json!([0, 1, 0]);
    bads.push(bad);
    let mut bad = fixture();
    bad["steps"][1]["action"]["operation"]["params"]["twist_degrees"] = json!(90);
    bads.push(bad);
    let mut bad = fixture();
    for point in bad["steps"][1]["action"]["operation"]["params"]["section"]
        .as_array_mut()
        .unwrap()
    {
        point[1]["offset"] = json!(0);
    }
    bads.push(bad);
    let mut bad = fixture();
    bad["steps"][1]["action"]["operation"]["params"]["section"] =
        json!(vec![[json!({"parameter":"missing"}), json!(0)]; 33]);
    bads.push(bad);
    for (i, bad) in bads.into_iter().enumerate() {
        assert!(
            d.apply_commands(
                format!("bad{i}"),
                vec![Command::ReplaceProgram {
                    program: program(bad)
                }],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), revision);
    }
}
#[test]
fn source_edge_sweep_named_selection_preserves_source_ids_and_fields_and_open_program_binds() {
    let value = fixture();
    let definition = program(value.clone());
    let mut source = value.clone();
    source["steps"].as_array_mut().unwrap().truncate(1);
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "source",
        vec![
            Command::DefineProgram {
                program: program(source),
            },
            Command::BakeProgram {},
        ],
        &mut Reference,
    )
    .unwrap();
    let original = d.mesh().clone();
    let params = &value["steps"][1]["action"]["operation"]["params"];
    let section = params["section"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            std::array::from_fn(|k| {
                let scalar = serde_json::from_value::<Scalar>(p[k].clone()).unwrap();
                let values: std::collections::BTreeMap<String, f64> = definition
                    .parameters
                    .iter()
                    .map(|(name, param)| (name.clone(), param.value))
                    .collect();
                scalar.eval(&values).unwrap()
            })
        })
        .collect();
    let controls = program_edge_path_sweep::SelectionParams {
        ordering: program_edge_path_sweep::SelectionOrdering::Closed {
            seam: "hatch.vertices.group_seam".into(),
            next: "hatch.vertices.group_next".into(),
        },
        section,
        initial_up: [0., 0., 1.],
        twist_degrees: 0.,
        material: 3,
    };
    let target = serde_json::from_value(value["steps"][1]["action"]["target"].clone()).unwrap();
    d.apply_commands(
        "selection",
        vec![Command::ApplyToTarget {
            target,
            operation: SelectionOperation::EdgePathSweep {
                params: Box::new(controls),
            },
            output_prefix: Some("bead".into()),
        }],
        &mut Reference,
    )
    .unwrap();
    check(d.content(), 2.4);
    for (id, p) in &original.vertices {
        assert_eq!(d.mesh().vertices[id], *p);
    }
    for (id, f) in &original.faces {
        assert_eq!(d.mesh().faces[id], *f);
    }
    for (id, e) in &original.edges {
        assert_eq!(d.mesh().edges[id], *e);
    }
    let mut open = fixture();
    open["steps"][0]["action"]["params"]["positions"] =
        json!([[0, 0, 0], [2, 0, 0], [2, 1, 0], [0, 1, 0]]);
    open["steps"][0]["action"]["params"]["faces"] = json!([[0, 1, 2, 3]]);
    open["steps"][1]["action"]["target"] = json!({"source":{"kind":"query","query":{"kind":"edge_bounds","min":[0,0,0],"max":[2,0,0],"mode":"contained"}},"entity_kind":"edge","min_count":1,"max_count":1});
    open["steps"][1]["action"]["operation"]["params"]["ordering"] = json!({"kind":"open","start":value["steps"][1]["action"]["operation"]["params"]["ordering"]["seam"]});
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "open",
        vec![Command::DefineProgram {
            program: program(open),
        }],
        &mut Reference,
    )
    .unwrap();
    assert_eq!(d.resolve_selection("bead.vertices.guide").unwrap().len(), 2);
    assert_eq!(d.resolve_selection("bead.start_cap").unwrap().len(), 1);
    assert_eq!(d.resolve_selection("bead.end_cap").unwrap().len(), 1);
}
