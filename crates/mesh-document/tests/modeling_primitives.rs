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
fn fixture(name: &str) -> Program {
    serde_json::from_str(
        &std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
                "../../artifacts/modeling-primitives/{name}-program.json"
            )),
        )
        .unwrap(),
    )
    .unwrap()
}
fn volume(m: &PolyMesh) -> f64 {
    let t = triangulate(m).unwrap();
    t.mesh
        .triangles
        .iter()
        .map(|f| {
            let [a, b, c] = f.map(|i| t.mesh.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
fn expected(w: f64, h: f64, wall: f64, floor: f64) -> f64 {
    let pi = std::f64::consts::PI;
    let area = w * 6. - 2.;
    let perimeter = 2. * w + 4. + 4. * 2f64.sqrt();
    let inner = area - perimeter * wall + (8. * (pi / 8.).tan()) * wall * wall;
    area * h - inner * (h - floor) + 2. * (1.3 - floor) + 6. * floor
}
#[test]
fn enclosure_regenerates_named_floor_and_reopens_atomically() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let mut e = Reference::default();
    d.apply_commands(
        "define",
        vec![Command::DefineProgram {
            program: fixture("enclosure"),
        }],
        &mut e,
    )
    .unwrap();
    assert!((volume(d.mesh()) - expected(10., 3., 0.5, 0.5)).abs() < 2e-4);
    let before = d.content().clone();
    for (i, v) in [0., 3.].into_iter().enumerate() {
        assert!(
            d.apply_commands(
                format!("bad{i}"),
                vec![Command::SetParameters {
                    values: BTreeMap::from([("wall".into(), v)])
                }],
                &mut e
            )
            .is_err()
        );
        assert_eq!(d.content(), &before);
    }
    d.apply_commands(
        "resize",
        vec![Command::SetParameters {
            values: BTreeMap::from([
                ("width".into(), 11.),
                ("height".into(), 3.5),
                ("wall".into(), 0.6),
                ("floor".into(), 0.6),
            ]),
        }],
        &mut e,
    )
    .unwrap();
    assert!((volume(d.mesh()) - expected(11., 3.5, 0.6, 0.6)).abs() < 2e-4);
    assert!(
        !d.content().outputs["cavity.operand.rise.bottom"]
            .entities
            .is_empty()
    );
    for r in &d.content().outputs["cavity.operand.rise.bottom"].entities {
        if let EntityRef::Face(id) = r {
            assert_eq!(d.mesh().faces[id].material, 2);
            assert!(
                d.mesh().faces[id]
                    .vertices
                    .iter()
                    .all(|v| (d.mesh().vertices[v][2] - 0.6).abs() < 1e-6)
            );
        }
    }
    let after = d.content().clone();
    d.undo().unwrap();
    assert_eq!(d.content(), &before);
    d.redo().unwrap();
    assert_eq!(d.content(), &after);
    let reopened = Document::from_json(&d.to_json().unwrap()).unwrap();
    assert_eq!(reopened.content(), &after);
}
#[test]
fn closed_sweep_chamfer_and_deformation_programs_run_and_roundtrip() {
    for name in ["cup", "gasket", "chamfer", "deform"] {
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply_commands(
            name,
            vec![Command::DefineProgram {
                program: fixture(name),
            }],
            &mut Reference::default(),
        )
        .unwrap();
        assert!(volume(d.mesh()) > 0.);
        assert_eq!(
            Document::from_json(&d.to_json().unwrap())
                .unwrap()
                .content(),
            d.content()
        );
    }
}
fn without_new(d: &Document) -> String {
    let mut s: State = serde_json::from_value(
        serde_json::from_str::<serde_json::Value>(&d.to_json().unwrap()).unwrap()["payload"]
            .clone(),
    )
    .unwrap();
    s.capabilities.retain(|c| {
        c != "modeling_primitives_v1"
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
#[test]
fn new_capability_guards_nested_profiles_and_abandoned_raw_requests() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    assert!(Document::from_json(&without_new(&d)).is_ok());
    let mut e = Reference::default();
    d.apply_commands(
        "new",
        vec![Command::DefineProgram {
            program: fixture("gasket"),
        }],
        &mut e,
    )
    .unwrap();
    assert!(
        Document::from_json(&without_new(&d))
            .err()
            .unwrap()
            .to_string()
            .contains("modeling_primitives_v1")
    );
    d.undo().unwrap();
    d.apply(
        "branch",
        vec![Operation::Primitive(Primitive::Box { size: [1.; 3] })],
        &mut e,
    )
    .unwrap();
    assert!(Document::from_json(&without_new(&d)).is_err());
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply(
        "raw",
        vec![Operation::Primitive(Primitive::Profile {
            profile: mesh_model::profile::Profile {
                outer: mesh_model::profile::ProfileShape::RegularPolygon {
                    center: [0.; 2],
                    radius: 1.,
                    sides: 6,
                    rotation_degrees: 0.,
                },
                holes: vec![],
            },
        })],
        &mut e,
    )
    .unwrap();
    assert!(Document::from_json(&without_new(&d)).is_err());
}
