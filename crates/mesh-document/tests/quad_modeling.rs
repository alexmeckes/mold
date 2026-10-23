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
fn without_quad_capability(d: &Document) -> String {
    let mut s: State = serde_json::from_value(
        serde_json::from_str::<serde_json::Value>(&d.to_json().unwrap()).unwrap()["payload"]
            .clone(),
    )
    .unwrap();
    s.capabilities.retain(|c| {
        c != "quad_modeling_v1"
            && c != "solid_tools_v1"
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
fn program() -> Program {
    serde_json::from_value(json!({"version":1,"parameters":{
        "cut":{"value":0.5,"min":0,"max":1},"slide":{"value":0.25,"min":0,"max":1}
    },"steps":[
        {"name":"body","action":{"kind":"box","size":[4,4,4]}},
        {"name":"cut","action":{"kind":"edit","target":{"source":{"kind":"query","query":{"kind":"edge_bounds","min":[-2,-2,-2],"max":[-2,-2,2],"mode":"contained"}},"entity_kind":"edge","min_count":1,"max_count":1},"operation":{"kind":"loop_cut","factor":{"parameter":"cut"}}}},
        {"name":"slide","action":{"kind":"edit","target":{"source":{"kind":"output","step":"cut","role":"edges.cut_edges"},"entity_kind":"edge","min_count":4,"max_count":4},"operation":{"kind":"edge_slide","direction":[0,0,1],"min_dot":0.99,"factor":{"parameter":"slide"}}}},
        {"name":"smooth","action":{"kind":"edit","target":{"source":{"kind":"query","query":{"kind":"material","material":0}},"entity_kind":"face","min_count":10,"max_count":10},"operation":{"kind":"set_face_shading","shading":"smooth"}}}
    ]})).unwrap()
}
#[test]
fn quad_program_regenerates_semantic_rails_and_rejects_atomically() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let mut e = Reference::default();
    assert!(Document::from_json(&without_quad_capability(&d)).is_ok());
    d.apply_commands(
        "define",
        vec![Command::DefineProgram { program: program() }],
        &mut e,
    )
    .unwrap();
    assert_eq!(d.mesh().vertices.len(), 12);
    assert_eq!(d.mesh().faces.len(), 10);
    assert!(
        d.mesh()
            .faces
            .values()
            .all(|f| f.vertices.len() == 4 && f.shading == FaceShading::Smooth)
    );
    assert_eq!(
        d.mesh().vertices.values().filter(|p| p[2] == 0.5).count(),
        4
    );
    let old = d.content().clone();
    let revision = d.revision();
    for (key, value) in [("cut", 0.), ("cut", 1.), ("slide", 1.)] {
        assert!(
            d.apply_commands(
                format!("invalid-{key}-{value}"),
                vec![Command::SetParameters {
                    values: BTreeMap::from([(key.into(), value)])
                }],
                &mut e
            )
            .is_err()
        );
        assert_eq!(d.content(), &old);
        assert_eq!(d.revision(), revision);
    }
    let commands = vec![Command::SetParameters {
        values: BTreeMap::from([("cut".into(), 0.25)]),
    }];
    d.apply_commands("change", commands.clone(), &mut e)
        .unwrap();
    assert_eq!(
        d.mesh().vertices.values().filter(|p| p[2] == -0.25).count(),
        4
    );
    let changed = d.content().clone();
    let calls = e.calls;
    d.apply_commands("change", commands, &mut e).unwrap();
    assert_eq!(e.calls, calls);
    d.undo().unwrap();
    assert_eq!(d.content(), &old);
    d.redo().unwrap();
    assert_eq!(d.content(), &changed);
    let mut loaded = Document::from_json(&d.to_json().unwrap()).unwrap();
    assert_eq!(loaded.content(), d.content());
    loaded
        .apply_commands(
            "after-reopen",
            vec![Command::SetParameters {
                values: BTreeMap::from([("slide".into(), 0.5)]),
            }],
            &mut e,
        )
        .unwrap();
    assert_eq!(
        loaded
            .mesh()
            .vertices
            .values()
            .filter(|p| p[2] == 0.5)
            .count(),
        4
    );
    assert!(
        Document::from_json(&without_quad_capability(&d))
            .err()
            .unwrap()
            .to_string()
            .contains("requires quad_modeling_v1")
    );
    d.undo().unwrap();
    d.undo().unwrap();
    d.apply(
        "branch",
        vec![Operation::Primitive(Primitive::Plane { size: [2.; 2] })],
        &mut e,
    )
    .unwrap();
    assert!(d.content().program.is_none());
    assert!(
        Document::from_json(&without_quad_capability(&d))
            .err()
            .unwrap()
            .to_string()
            .contains("requires quad_modeling_v1")
    );
}
#[test]
fn declared_quad_surface_and_shading_survive_native_persistence_and_guard_old_edits() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let mut e = Reference::default();
    d.apply(
        "plane",
        vec![Operation::Primitive(Primitive::Plane { size: [2.; 2] })],
        &mut e,
    )
    .unwrap();
    let face = *d.mesh().faces.keys().next().unwrap();
    let vertex = d.mesh().faces[&face].vertices[2];
    d.apply(
        "declare",
        vec![
            Operation::SetQuadDiagonal {
                faces: vec![face],
                diagonal: Some(QuadDiagonal::ZeroTwo),
            },
            Operation::SetFaceShading {
                faces: vec![face],
                shading: FaceShading::Smooth,
            },
        ],
        &mut e,
    )
    .unwrap();
    d.apply(
        "warp",
        vec![Operation::Transform {
            vertices: vec![vertex],
            matrix: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            offset: [0., 0., 0.3],
        }],
        &mut e,
    )
    .unwrap();
    let before = d.content().clone();
    assert_eq!(
        face_triangles(d.mesh(), &d.mesh().faces[&face]).unwrap(),
        vec![[0, 1, 2], [0, 2, 3]]
    );
    for op in [
        Operation::SetQuadDiagonal {
            faces: vec![face],
            diagonal: None,
        },
        Operation::Inset {
            face,
            distance: 0.1,
        },
    ] {
        assert!(d.apply("invalid", vec![op], &mut e).is_err());
        assert_eq!(d.content(), &before);
    }
    assert!(
        Document::from_json(&without_quad_capability(&d))
            .err()
            .unwrap()
            .to_string()
            .contains("requires quad_modeling_v1")
    );
    let loaded = Document::from_json(&d.to_json().unwrap()).unwrap();
    assert_eq!(loaded.content(), d.content());
    let standalone = Document::new(d.mesh().clone()).unwrap();
    assert!(
        Document::from_json(&without_quad_capability(&standalone))
            .err()
            .unwrap()
            .to_string()
            .contains("requires quad_modeling_v1")
    );
}
#[test]
fn seed_ids_are_forbidden_in_programs_and_ambiguous_slide_direction_rejects() {
    let mut p = program();
    if let program::Action::Edit { target, .. } = &mut p.steps[1].action {
        target.source = program::Source::Query {
            query: queries::Query::EdgeRing { edge: EdgeId(1) },
        };
    }
    assert!(p.validate().is_err());
    let mut p = program();
    if let program::Action::Edit {
        operation: program::Edit::EdgeSlide { min_dot, .. },
        ..
    } = &mut p.steps[2].action
    {
        *min_dot = 0.;
    }
    // +Z still resolves exactly one outside neighbor; zero direction is invalid.
    if let program::Action::Edit {
        operation: program::Edit::EdgeSlide { direction, .. },
        ..
    } = &mut p.steps[2].action
    {
        *direction = std::array::from_fn(|_| program::Scalar::Literal(0.));
    }
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let mut e = Reference::default();
    assert!(
        d.apply_commands(
            "invalid-program",
            vec![Command::DefineProgram { program: p }],
            &mut e
        )
        .is_err()
    );
    assert!(d.mesh().faces.is_empty());
    assert_eq!(d.revision(), 0);
    let mut ambiguous = program();
    if let program::Action::Edit {
        operation: program::Edit::EdgeSlide {
            direction, min_dot, ..
        },
        ..
    } = &mut ambiguous.steps[2].action
    {
        *direction = [
            program::Scalar::Literal(1.),
            program::Scalar::Literal(0.),
            program::Scalar::Literal(0.),
        ];
        *min_dot = 0.;
    }
    let error = d
        .apply_commands(
            "ambiguous-program",
            vec![Command::DefineProgram { program: ambiguous }],
            &mut e,
        )
        .unwrap_err();
    assert!(error.to_string().contains("step_execution_failed"));
    assert!(d.mesh().faces.is_empty());
    assert_eq!(d.revision(), 0);
    assert!(
        serde_json::from_value::<Operation>(
            json!({"kind":"loop_cut","parameters":{"edge":1,"factor":0.5,"automatic":true}})
        )
        .is_err()
    );
}

fn curved_quad_base() -> PolyMesh {
    let mut m = PolyMesh {
        vertices: [
            (1, [0., 0., 0.]),
            (2, [1., 0., 0.]),
            (3, [1., 1., 0.6]),
            (4, [0., 1., 0.]),
        ]
        .into_iter()
        .map(|(id, p)| (VertexId(id), p))
        .collect(),
        next_id: 10,
        ..PolyMesh::default()
    };
    m.faces.insert(
        FaceId(5),
        PolyFace {
            vertices: vec![VertexId(1), VertexId(2), VertexId(3), VertexId(4)],
            corner_uvs: vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
            material: 3,
            hole_starts: vec![],
            hole_names: vec![],
            quad_diagonal: Some(QuadDiagonal::ZeroTwo),
            shading: FaceShading::Smooth,
        },
    );
    for (i, [a, b]) in [[1, 2], [2, 3], [3, 4], [4, 1]].into_iter().enumerate() {
        m.edges.insert(
            EdgeId(6 + i as u64),
            PolyEdge {
                vertices: [VertexId(a), VertexId(b)],
                seam: i == 0,
                crease: if i == 0 { 0.75 } else { 0. },
            },
        );
    }
    m.game_attributes
        .uv1
        .insert(FaceId(5), vec![[0., 0.], [2., 0.], [2., 2.], [0., 2.]]);
    m.game_attributes.colors.insert(
        FaceId(5),
        vec![
            [1., 0., 0., 1.],
            [0., 1., 0., 1.],
            [0., 0., 1., 1.],
            [1., 1., 1., 1.],
        ],
    );
    validate(&m).unwrap();
    m
}
fn remove_curved_quad_capability(d: &Document) -> String {
    let mut state: State = serde_json::from_value(
        serde_json::from_str::<serde_json::Value>(&d.to_json().unwrap()).unwrap()["payload"]
            .clone(),
    )
    .unwrap();
    state.capabilities.retain(|c| {
        c != "curved_quad_editing_v1"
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
            && c != "finishing_attributes_v1"
            && c != "fitted_panels_v1"
    });
    let hash = serde_json::to_vec(&state)
        .unwrap()
        .iter()
        .fold(0xcbf29ce484222325u64, |h, b| {
            (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
        });
    serde_json::to_string(
        &json!({"schema":1,"checksum":format!("fnv1a64:{hash:016x}"),"payload":state}),
    )
    .unwrap()
}
#[test]
fn curved_support_program_regenerates_retains_attributes_and_guards_history_capability() {
    let mut d = Document::new(curved_quad_base()).unwrap();
    let mut e = Reference::default();
    assert!(Document::from_json(&remove_curved_quad_capability(&d)).is_ok());
    let definition: Program = serde_json::from_str(include_str!(
        "../../../artifacts/curved-quad-editing/support-program.json"
    ))
    .unwrap();
    d.apply_commands(
        "curved-define",
        vec![Command::DefineProgram {
            program: definition,
        }],
        &mut e,
    )
    .unwrap();
    assert_eq!(d.mesh().faces.len(), 4);
    assert_eq!(d.mesh().game_attributes.uv1.len(), 4);
    assert_eq!(d.mesh().game_attributes.colors.len(), 4);
    assert!(Document::from_json(&remove_curved_quad_capability(&d)).is_err());
    let stored = d.to_json().unwrap();
    let reopened = Document::from_json(&stored).unwrap();
    assert_eq!(reopened.content(), d.content());
    d.apply_commands(
        "curved-params",
        vec![Command::SetParameters {
            values: BTreeMap::from([
                ("cut".into(), 0.3),
                ("slide".into(), 0.1),
                ("support".into(), 0.3),
            ]),
        }],
        &mut e,
    )
    .unwrap();
    assert_eq!(d.mesh().faces.len(), 4);
    let before = d.content().clone();
    assert!(
        d.apply_commands(
            "bad-curved",
            vec![Command::SetParameters {
                values: BTreeMap::from([("cut".into(), 1.)])
            }],
            &mut e
        )
        .is_err()
    );
    assert_eq!(d.content(), &before);
    d.undo().unwrap();
    d.undo().unwrap();
    // New commands survive in abandoned history/request receipts even though
    // current geometry is again the original declared quad.
    assert!(Document::from_json(&remove_curved_quad_capability(&d)).is_err());
    d.apply(
        "abandon-curved",
        vec![Operation::SetMaterial {
            faces: d.mesh().faces.keys().copied().collect(),
            material: 8,
        }],
        &mut e,
    )
    .unwrap();
    assert!(d.content().program.is_none());
    // Truncating redo history still leaves the original definition in request
    // deduplication data, which must independently retain the capability.
    assert!(Document::from_json(&remove_curved_quad_capability(&d)).is_err());
}
