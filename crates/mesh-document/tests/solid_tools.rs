use mesh_document::{program::Program, *};
use mesh_model::*;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;
#[derive(Default)]
struct Reference {
    calls: usize,
}
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        self.calls += 1;
        evaluate_reference(p).map_err(|e| e.to_string())
    }
}
#[derive(Serialize, Deserialize)]
struct State {
    document_id: String,
    schema: u32,
    capabilities: Vec<String>,
    revision: u64,
    next_id: u64,
    content: Content,
    history: Vec<Entry>,
    cursor: usize,
    requests: BTreeMap<String, Request>,
}
#[derive(Serialize, Deserialize)]
struct Entry {
    before: Content,
    after: Content,
    commands: Vec<Command>,
    receipt: CommitReceipt,
    operation_version: u32,
}
#[derive(Serialize, Deserialize)]
struct Request {
    commands: Vec<Command>,
    receipt: CommitReceipt,
}
fn without_solid_capability(d: &Document) -> String {
    let mut s: State = serde_json::from_value(
        serde_json::from_str::<serde_json::Value>(&d.to_json().unwrap()).unwrap()["payload"]
            .clone(),
    )
    .unwrap();
    s.capabilities.retain(|c| {
        c != "solid_tools_v1"
            && c != "composable_solids_v1"
            && c != "modeling_primitives_v1"
            && c != "mechanical_modeling_v1"
            && c != "angled_modeling_v1"
            && c != "game_assets_v1"
            && c != "modular_game_assets_v1"
            && c != "articulated_game_assets_v1"
            && c != "curved_hard_surface_v1"
            && c != "surface_detailing_v1"
            && c != "shell_finishing_v1"
            && c != "opening_rims_v1"
            && c != "shaped_opening_rims_v1"
            && c != "concave_profile_offsets_v1"
            && c != "panel_seats_v1"
            && c != "profile_append_v1"
            && c != "edited_opening_rims_v1"
            && c != "connected_bevel_v1"
            && c != "rounded_bevel_v1"
            && c != "integrated_pockets_v1"
            && c != "feature_finishing_v1"
            && c != "closed_features_v1"
            && c != "mesh_edit_primitives_v1"
            && c != "local_mesh_modeling_v1"
            && c != "topology_editing_v1"
            && c != "mesh_shaping_v1"
            && c != "edge_frame_primitives_v1"
            && c != "loop_connections_v1"
            && c != "boundary_shape_primitives_v1"
            && c != "elbow_modeling_primitives_v1"
            && c != "shoulder_modeling_primitives_v1"
            && c != "wrist_topology_primitives_v1"
            && c != "character_modeling_v1"
            && c != "organic_character_tools_v1"
            && c != "anatomy_modeling_tools_v1"
            && c != "facial_modeling_tools_v1"
            && c != "subdivision_topology_tools_v1"
            && c != "quad_region_inset_v1"
            && c != "curved_region_extrusion_v1"
            && c != "fit_loop_curve_v1"
            && c != "extrude_normal_region_v1"
            && c != "inset_curved_region_v1"
            && c != "fit_patch_boundary_v1"
            && c != "solved_quad_junction_v1"
            && c != "fit_edge_chain_v1"
            && c != "partial_quad_strip_remove_v1"
            && c != "solved_partial_quad_strip_remove_v1"
            && c != "quad_pole_relocate_v1"
            && c != "partial_quad_strip_insert_v1"
            && c != "quad_pole_route_v1"
            && c != "quad_support_rows_v1"
            && c != "subdivision_patch_fair_v1"
            && c != "curved_quad_editing_v1"
            && c != "surface_attachments_v1"
            && c != "finishing_attributes_v1"
            && c != "fitted_panels_v1"
            && c != "prismatic_bevel_v1"
    });
    let hash = serde_json::to_vec(&s)
        .unwrap()
        .iter()
        .fold(0xcbf29ce484222325u64, |h, b| {
            (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
        });
    serde_json::to_string(
        &json!({"schema":1,"checksum":format!("fnv1a64:{hash:016x}"),"payload":s}),
    )
    .unwrap()
}

fn apply_program(p: serde_json::Value) -> (Document, Reference) {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let mut e = Reference::default();
    d.apply_commands(
        "define",
        vec![Command::DefineProgram {
            program: serde_json::from_value(p).unwrap(),
        }],
        &mut e,
    )
    .unwrap();
    (d, e)
}
fn volume(m: &PolyMesh) -> f64 {
    m.faces
        .values()
        .flat_map(|f| {
            face_triangles(m, f)
                .unwrap()
                .into_iter()
                .map(move |t| t.map(|i| m.vertices[&f.vertices[i]].map(f64::from)))
        })
        .map(|[a, b, c]| {
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
fn persisted(d: &Document) {
    assert_eq!(
        Document::from_json(&d.to_json().unwrap())
            .unwrap()
            .content(),
        d.content()
    );
    let error = Document::from_json(&without_solid_capability(d))
        .err()
        .unwrap();
    assert!(
        error.to_string().contains("requires solid_tools_v1"),
        "{error}"
    );
}
#[test]
fn parameterized_hollow_loft_regeneration_is_atomic_and_persistent() {
    let section = |z: serde_json::Value| json!({"outer":{"kind":"rectangle","center":[0,0],"size":[4,4]},"holes":[{"name":"bore","shape":{"kind":"rectangle","center":[0,0],"size":[2,2]}}],"origin":[0,0,z],"axis_u":[1,0,0],"axis_v":[0,1,0]});
    let p = json!({"version":1,"parameters":{"length":{"value":3,"min":0,"max":8}},"steps":[{"name":"duct","action":{"kind":"loft","sections":[section(json!(0)),section(json!({"parameter":"length"}))],"material":7}}]});
    let (mut d, mut e) = apply_program(p);
    assert!((volume(d.mesh()) - 36.).abs() < 1e-5);
    assert!(d.mesh().faces.values().all(|f| f.material == 7));
    let before = d.content().clone();
    let revision = d.revision();
    assert!(
        d.apply_commands(
            "invalid",
            vec![Command::SetParameters {
                values: BTreeMap::from([("length".into(), 0.)])
            }],
            &mut e
        )
        .is_err()
    );
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
    let commands = vec![Command::SetParameters {
        values: BTreeMap::from([("length".into(), 4.)]),
    }];
    d.apply_commands("resize", commands.clone(), &mut e)
        .unwrap();
    assert!((volume(d.mesh()) - 48.).abs() < 1e-5);
    let calls = e.calls;
    d.apply_commands("resize", commands, &mut e).unwrap();
    assert_eq!(calls, e.calls);
    let after = d.content().clone();
    d.undo().unwrap();
    assert_eq!(d.content(), &before);
    d.redo().unwrap();
    assert_eq!(d.content(), &after);
    persisted(&d);
    d.undo().unwrap();
    d.undo().unwrap();
    d.apply(
        "branch",
        vec![Operation::Primitive(Primitive::Box { size: [1.; 3] })],
        &mut e,
    )
    .unwrap();
    assert!(d.content().program.is_none());
    persisted(&d);
}
#[test]
fn boolean_program_all_modes_parameters_cut_material_and_invalid_operand() {
    for (mode, expected, resized) in [
        ("union", 12., 14.),
        ("difference", 4., 6.),
        ("intersection", 4., 2.),
    ] {
        let p = json!({"version":1,"parameters":{"offset":{"value":1,"min":0,"max":4}},"steps":[
            {"name":"body","action":{"kind":"box","size":[2,2,2]}},
            {"name":"result","action":{"kind":"boolean","mode":mode,"operand":{"kind":"box","size":[2,2,2]},"matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[{"parameter":"offset"},0,0],"material":9}}
        ]});
        let (mut d, mut e) = apply_program(p.clone());
        assert!((volume(d.mesh()) - expected).abs() < 1e-5, "{mode}");
        assert!(d.mesh().faces.values().any(|f| f.material == 9));
        d.apply_commands(
            "shift",
            vec![Command::SetParameters {
                values: BTreeMap::from([("offset".into(), 1.5)]),
            }],
            &mut e,
        )
        .unwrap();
        assert!((volume(d.mesh()) - resized).abs() < 1e-5, "{mode}");
        persisted(&d);
        let mut invalid = p;
        invalid["steps"][1]["action"]["operand"] = invalid["steps"][1]["action"].clone();
        assert!(
            serde_json::from_value::<Program>(invalid)
                .unwrap()
                .validate()
                .is_err()
        );
    }
}
#[test]
fn repeated_components_regenerate_and_collisions_leave_revision_unchanged() {
    for op in [
        json!({"kind":"linear_array","offset":[{"parameter":"spacing"},0,0],"count":3}),
        json!({"kind":"mirror","origin":[{"parameter":"spacing"},0,0],"normal":[1,0,0],"keep_original":true}),
        json!({"kind":"radial_array","axis_origin":[{"parameter":"spacing"},0,0],"axis_direction":[0,0,1],"step_degrees":90,"count":4}),
    ] {
        let count = match op["kind"].as_str().unwrap() {
            "linear_array" => 3,
            "mirror" => 2,
            _ => 4,
        };
        let p = json!({"version":1,"parameters":{"spacing":{"value":3,"min":0,"max":5}},"steps":[
            {"name":"body","action":{"kind":"box","size":[2,2,2]}},
            {"name":"pattern","action":{"kind":"edit","target":{"source":{"kind":"output","step":"body","role":"faces"},"entity_kind":"face","min_count":6,"max_count":6},"operation":op}}
        ]});
        let (mut d, mut e) = apply_program(p);
        assert!((volume(d.mesh()) - 8. * count as f64).abs() < 1e-4);
        persisted(&d);
        let before = d.content().clone();
        let revision = d.revision();
        assert!(
            d.apply_commands(
                "collision",
                vec![Command::SetParameters {
                    values: BTreeMap::from([("spacing".into(), 0.)])
                }],
                &mut e
            )
            .is_err()
        );
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), revision);
    }
}
#[test]
fn subdivision_program_two_passes_and_selection_capability_history() {
    let target = |step: &str, count| json!({"source":{"kind":"output","step":step,"role":"faces"},"entity_kind":"face","min_count":count,"max_count":count});
    let p = json!({"version":1,"parameters":{},"steps":[
        {"name":"box","action":{"kind":"box","size":[2,2,2]}},
        {"name":"first","action":{"kind":"edit","target":target("box",6),"operation":{"kind":"subdivide"}}},
        {"name":"second","action":{"kind":"edit","target":target("first",24),"operation":{"kind":"subdivide"}}}
    ]});
    let (mut d, mut e) = apply_program(p);
    assert_eq!(d.mesh().faces.len(), 96);
    persisted(&d);
    assert!(
        d.mesh()
            .faces
            .values()
            .all(|f| f.vertices.len() == 4 && f.quad_diagonal.is_some())
    );
    d.undo().unwrap();
    d.apply(
        "branch",
        vec![Operation::Primitive(Primitive::Plane { size: [2.; 2] })],
        &mut e,
    )
    .unwrap();
    persisted(&d);
    let mut plain = Document::new(PolyMesh::default()).unwrap();
    assert!(Document::from_json(&without_solid_capability(&plain)).is_ok());
    plain
        .apply(
            "plane",
            vec![Operation::Primitive(Primitive::Plane { size: [2.; 2] })],
            &mut e,
        )
        .unwrap();
    plain
        .apply_commands(
            "select",
            vec![Command::SelectQuery {
                name: "all".into(),
                query: queries::Query::Material { material: 0 },
            }],
            &mut e,
        )
        .unwrap();
    plain
        .apply_commands(
            "subdivide",
            vec![Command::ApplyToSelection {
                name: "all".into(),
                operation: SelectionOperation::Subdivide {},
                output_prefix: Some("result".into()),
            }],
            &mut e,
        )
        .unwrap();
    persisted(&plain);
}
