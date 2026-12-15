use mesh_document::{program::Program, *};
use mesh_model::{Operation, OperationPlan, PolyMesh, plane_capped_profile::Params};
use serde_json::{Value, json};
use std::collections::BTreeMap;
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "plane-capped-profile-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        mesh_model::evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn action() -> Value {
    mesh_document::schema::describe_operation("plane_capped_profile").unwrap()["examples"]["program_action"].clone()
}
fn program(a: Value) -> Program {
    serde_json::from_value(json!({"version":1,"parameters":{"height":{"value":2,"min":-2,"max":4}},"steps":[{"name":"solid","action":a}]})).unwrap()
}
fn params() -> Params {
    serde_json::from_value(action()["params"].clone()).unwrap()
}
fn build(p: &Params) -> std::result::Result<OperationPlan, mesh_model::ModelError> {
    mesh_model::plan(
        &PolyMesh::default(),
        &Operation::IndexedSurface {
            params: Box::new(p.lower()?),
        },
    )
}
#[test]
fn concave_outer_two_different_holes_preserve_indices_groups_and_material() {
    let mut p = params();
    p.material = 9;
    let lower = p.lower().unwrap();
    let n = p.outer.len() + p.holes.iter().map(|h| h.points.len()).sum::<usize>();
    assert_eq!(n, 13);
    assert_eq!(lower.positions.len(), 26);
    assert_eq!(&lower.positions[0][..2], &p.outer[0]);
    assert_eq!(&lower.positions[p.outer.len()][..2], &p.holes[0].points[0]);
    assert_eq!(
        lower.vertex_groups["hole_square"],
        vec![6, 7, 8, 9, 19, 20, 21, 22]
    );
    assert_eq!(lower.face_groups["top"].len(), 15);
    assert_eq!(lower.face_groups["bottom"].len(), 15);
    assert_eq!(lower.face_groups["walls"].len(), 13);
    assert_eq!(lower.face_groups["hole_triangle"].len(), 3);
    let plan = build(&p).unwrap();
    let m = mesh_model::evaluate_reference(&plan).unwrap();
    mesh_model::validate(&m).unwrap();
    assert_eq!((m.vertices.len(), m.faces.len()), (26, 43));
    assert!(m.faces.values().all(|f| f.material == 9));
    let mut incidence = BTreeMap::new();
    for face in m.faces.values() {
        for i in 0..face.vertices.len() {
            let a = face.vertices[i];
            let b = face.vertices[(i + 1) % face.vertices.len()];
            *incidence.entry((a.min(b), a.max(b))).or_insert(0usize) += 1;
        }
    }
    assert!(incidence.values().all(|&n| n == 2));
    // Affine thickness is 2+y/4 over outer area 38 minus areas 1 and 1/2.
    let t = mesh_model::triangulate(&m).unwrap();
    assert_eq!(t.triangle_faces.len(), 56);
    let volume = t
        .mesh
        .triangles
        .iter()
        .map(|triangle| {
            let [a, b, c] = triangle.map(|i| t.mesh.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum::<f64>();
    assert!((volume - 2303. / 24.).abs() < 1e-10);
}
#[test]
fn retained_scalar_parameter_edit_reopen_and_strict_atomic_rejection() {
    let mut a = action();
    a["params"]["upper"][0] = json!({"parameter":"height"});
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
    let native = d.to_json().unwrap();
    assert!(native.contains("plane_capped_profile_v1"));
    let mut d = Document::from_json(&native).unwrap();
    assert_eq!(d.content().program.as_ref().unwrap().definition, definition);
    d.apply_commands(
        "raise",
        vec![Command::SetParameters {
            values: BTreeMap::from([("height".into(), 3.)]),
        }],
        &mut Reference,
    )
    .unwrap();
    assert_eq!(
        d.content().outputs["solid.group_hole_square"]
            .entities
            .len(),
        4
    );
    assert_eq!(
        d.content().outputs["solid.vertices.group_hole_triangle"]
            .entities
            .len(),
        6
    );
    assert!(d.mesh().vertices.values().any(|v| *v == [0., 0., 3.]));
    let before = d.to_json().unwrap();
    assert!(
        d.apply_commands(
            "bad",
            vec![Command::SetParameters {
                values: BTreeMap::from([("height".into(), -1.)])
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.to_json().unwrap(), before);
    assert_eq!(
        Document::from_json(&d.to_current_json().unwrap())
            .unwrap()
            .content(),
        d.content()
    );
}
#[test]
fn exact_authored_and_represented_guards_reject_without_repair() {
    for kind in 0..9 {
        let mut p = params();
        match kind {
            0 => p.outer.reverse(),
            1 => p.holes[0].points.reverse(),
            2 => p.holes[1].name = p.holes[0].name.clone(),
            3 => p.holes[0].points[0] = [0., 0.],
            4 => p.outer[1] = p.outer[0],
            5 => p.upper = p.lower,
            6 => p.coordinate_bound = 1.,
            7 => p.outer[1][0] = f64::NAN,
            8 => p.holes[1].points = p.holes[0].points.clone(),
            _ => unreachable!(),
        };
        assert!(build(&p).is_err(), "case {kind}");
    }
    let mut p = params();
    p.holes.clear();
    p.outer = vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
    p.lower = [0., 0., 0.];
    p.upper = [1., 0., 0.];
    build(&p).unwrap();
    // Authored touching/crossing at a tiny coordinate must reject before
    // conversion rather than silently changing the authored topology.
    p.outer = vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.], [1e-50, 0.]];
    assert!(p.lower().is_err());
    let mut p = params();
    p.outer[0][0] = 0.1;
    p.max_rounding_error = 0.;
    assert!(build(&p).is_err());
}
#[test]
fn f64_plane_arithmetic_and_program_only_discovery() {
    let mut p = params();
    p.holes.clear();
    p.outer = vec![[1., 0.], [2., 0.], [2., 1.], [1., 1.]];
    p.lower = [-2., 0., 0.];
    p.upper = [1e16, -1e16, 1.];
    // X=1: (1e16-1e16)+y preserves the authored order; x=2 crosses lower.
    assert!(p.lower().is_err());
    p.outer = vec![[1., 0.], [2., 0.], [1., 1.]];
    p.lower = [-3e16, 0., 0.];
    p.coordinate_bound = 1e17;
    p.max_rounding_error = 1e10;
    let lowered = p.lower().unwrap();
    assert_eq!(lowered.positions[3][2], 0.);
    assert_eq!(lowered.positions[5][2], 1.);
    let description = mesh_document::schema::describe_operation("plane_capped_profile").unwrap();
    assert!(description["schemas"]["operation"].is_null());
    assert!(description["schemas"]["program_action"].is_object());
    let mut a = action();
    a["params"]["unknown"] = json!(1);
    assert!(serde_json::from_value::<mesh_document::program::Action>(a).is_err());
}

#[test]
fn nonzero_underflow_and_single_corner_collapsed_height_reject() {
    let mut p = params();
    p.outer[0][0] = 1e-50;
    assert!(p.lower().is_err());
    let mut p = params();
    p.lower = [1e-50, 0., 0.];
    assert!(p.lower().is_err());
    let mut p = params();
    p.lower = [1., 0., 0.];
    p.upper = [1. + 1e-10, 0., 0.25];
    assert!(p.lower().is_err());
    let mut p = params();
    p.holes[0].name = "outer".into();
    assert!(p.lower().is_err());
}

#[test]
fn cap_policy_default_serialization_and_discovery_preserve_legacy() {
    use mesh_model::plane_capped_profile::CapTriangulation;
    let legacy = params();
    assert_eq!(legacy.cap_triangulation, CapTriangulation::LegacyFirstEar);
    let mut explicit = action();
    explicit["params"]["cap_triangulation"] = json!("legacy_first_ear");
    let explicit: Params = serde_json::from_value(explicit["params"].clone()).unwrap();
    assert_eq!(legacy.lower().unwrap(), explicit.lower().unwrap());
    let serialized = serde_json::to_value(&explicit).unwrap();
    assert_eq!(serialized, serde_json::to_value(&legacy).unwrap());
    assert!(serialized.get("cap_triangulation").is_none());
    let description = mesh_document::schema::describe_operation("plane_capped_profile").unwrap();
    let schema = description["schemas"]["program_action"].to_string();
    assert!(schema.contains("cap_triangulation"));
    assert!(schema.contains("quality_ears_v1"));
    assert!(schema.contains("legacy_first_ear"));
    let mut invalid = action();
    invalid["params"]["cap_triangulation"] = json!("quality_ears_v2");
    assert!(serde_json::from_value::<mesh_document::program::Action>(invalid).is_err());
}

#[test]
fn quality_cap_policy_retains_reopens_and_regenerates() {
    let mut a = action();
    a["params"]["cap_triangulation"] = json!("quality_ears_v1");
    a["params"]["upper"][0] = json!({"parameter":"height"});
    let definition = program(a);
    let mut document = Document::new(PolyMesh::default()).unwrap();
    document
        .apply_commands(
            "build-quality",
            vec![Command::DefineProgram {
                program: definition.clone(),
            }],
            &mut Reference,
        )
        .unwrap();
    let native = document.to_json().unwrap();
    assert!(native.contains("plane_capped_profile_quality_ears_v1"));
    assert!(native.contains("quality_ears_v1"));
    let mut reopened = Document::from_json(&native).unwrap();
    assert_eq!(reopened.content(), document.content());
    assert_eq!(
        reopened.content().program.as_ref().unwrap().definition,
        definition
    );
    reopened
        .apply_commands(
            "raise-quality",
            vec![Command::SetParameters {
                values: BTreeMap::from([("height".into(), 3.)]),
            }],
            &mut Reference,
        )
        .unwrap();
    assert_eq!(
        reopened.content().outputs["solid.group_top"].entities.len(),
        15
    );
    assert!(
        reopened
            .mesh()
            .vertices
            .values()
            .any(|v| *v == [0., 0., 3.])
    );
    let current = reopened.to_current_json().unwrap();
    assert_eq!(
        Document::from_json(&current).unwrap().content(),
        reopened.content()
    );
    reopened.undo().unwrap();
    reopened.redo().unwrap();
    assert_eq!(
        Document::from_json(&reopened.to_json().unwrap())
            .unwrap()
            .content(),
        reopened.content()
    );
}
