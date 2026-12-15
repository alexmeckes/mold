use mesh_document::{program::Program, *};
use mesh_model::{Operation, OperationPlan, PolyMesh};
use serde_json::{Value, json};
use std::collections::BTreeMap;
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "separable-height-grid-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        mesh_model::evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn action() -> Value {
    mesh_document::schema::describe_operation("separable_height_grid").unwrap()["examples"]["program_action"].clone()
}
fn program(action: Value) -> Program {
    serde_json::from_value(json!({"version":1,"parameters":{"base":{"value":1,"min":-2,"max":5}},"steps":[{"name":"relief","action":action}]})).unwrap()
}
#[test]
fn retained_grid_replay_roles_edits_and_atomic_guards() {
    let mut a = action();
    a["params"]["base"] = json!({"parameter":"base"});
    let definition = program(a);
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "build",
        vec![Command::DefineProgram {
            program: definition.clone(),
        }],
        &mut Reference,
    )
    .unwrap();
    assert_eq!((d.mesh().vertices.len(), d.mesh().faces.len()), (8, 6));
    for (role, count) in [
        ("group_top", 1),
        ("group_bottom", 1),
        ("group_walls", 4),
        ("vertices.group_top", 4),
        ("vertices.group_bottom", 4),
    ] {
        assert_eq!(
            d.content().outputs[&format!("relief.{role}")]
                .entities
                .len(),
            count
        );
    }
    assert!(
        d.mesh()
            .faces
            .values()
            .all(|f| f.vertices.len() == 4 && f.quad_diagonal.is_none())
    );
    let native = d.to_json().unwrap();
    assert!(native.contains("separable_height_grid_v1"));
    let mut reopened = Document::from_json(&native).unwrap();
    assert_eq!(
        reopened.content().program.as_ref().unwrap().definition,
        definition
    );
    reopened
        .apply_commands(
            "raise",
            vec![Command::SetParameters {
                values: BTreeMap::from([("base".into(), 2.)]),
            }],
            &mut Reference,
        )
        .unwrap();
    assert!(
        reopened
            .mesh()
            .vertices
            .values()
            .any(|q| *q == [1., 1., 2.375])
    );
    let before = reopened.to_json().unwrap();
    assert!(
        reopened
            .apply_commands(
                "reject",
                vec![Command::SetParameters {
                    values: BTreeMap::from([("base".into(), -1.)])
                }],
                &mut Reference
            )
            .is_err()
    );
    assert_eq!(reopened.to_json().unwrap(), before);
    assert_eq!(
        Document::from_json(&reopened.to_current_json().unwrap())
            .unwrap()
            .content(),
        reopened.content()
    );
}
#[test]
fn grid_lowering_connectivity_f64_order_and_bounded_rejections() {
    let mut p: mesh_model::separable_height_grid::Params =
        serde_json::from_value(action()["params"].clone()).unwrap();
    p.x = vec![0., 1., 3.];
    p.f = vec![0., 0.25, 0.5];
    p.y = vec![0., 2., 3.];
    p.g = vec![0., 0.125, 0.25];
    let lower = p.lower().unwrap();
    assert_eq!(
        lower.faces,
        vec![
            vec![0, 3, 4, 1],
            vec![9, 10, 13, 12],
            vec![1, 4, 5, 2],
            vec![10, 11, 14, 13],
            vec![3, 6, 7, 4],
            vec![12, 13, 16, 15],
            vec![4, 7, 8, 5],
            vec![13, 14, 17, 16],
            vec![0, 1, 10, 9],
            vec![1, 2, 11, 10],
            vec![2, 5, 14, 11],
            vec![5, 8, 17, 14],
            vec![8, 7, 16, 17],
            vec![7, 6, 15, 16],
            vec![6, 3, 12, 15],
            vec![3, 0, 9, 12]
        ]
    );
    mesh_model::plan(
        &PolyMesh::default(),
        &Operation::IndexedSurface {
            params: Box::new(lower),
        },
    )
    .unwrap();
    p.base = 1e16;
    p.f = vec![-1e16; 3];
    p.g = vec![1.; 3];
    assert_eq!(p.lower().unwrap().positions[9][2], 1.);
    for mutate in 0..5 {
        let mut q = p.clone();
        match mutate {
            0 => q.x[1] = 0.,
            1 => q.x = vec![0.; 34],
            2 => q.f.pop().map(|_| ()).unwrap(),
            3 => q.g[0] = f64::INFINITY,
            4 => q.bottom = 1.,
            _ => unreachable!(),
        };
        assert!(q.lower().is_err());
    }
    let mut largest = p.clone();
    largest.x = (0..33).map(|i| i as f64).collect();
    largest.y = largest.x.clone();
    largest.f = vec![0.; 33];
    largest.g = vec![0.; 33];
    largest.base = 1.;
    let bounded = largest.lower().unwrap();
    assert_eq!((bounded.positions.len(), bounded.faces.len()), (2178, 2176));
    let mut a = action();
    a["params"]["coordinate_bound"] = json!(0.5);
    let mut d = Document::new(PolyMesh::default()).unwrap();
    assert!(
        d.apply_commands(
            "bounds",
            vec![Command::DefineProgram {
                program: program(a)
            }],
            &mut Reference
        )
        .is_err()
    );
    assert!(d.mesh().vertices.is_empty());
}
#[test]
fn grid_discovery_is_program_only_and_strict() {
    let d = mesh_document::schema::describe_operation("separable_height_grid").unwrap();
    assert!(d["schemas"]["operation"].is_null());
    assert!(d["schemas"]["program_action"].is_object());
    let mut a = action();
    a["params"]["unknown"] = json!(0);
    assert!(serde_json::from_value::<mesh_document::program::Action>(a).is_err());
}
