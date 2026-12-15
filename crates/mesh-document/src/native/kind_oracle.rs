//! Independent historical predicates for shared ledger-index equivalence tests.
use serde::Serialize;

pub(super) fn uses_angled<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(m) => {
                m.get("kind")
                    .and_then(|v| v.as_str())
                    .is_some_and(|k| matches!(k, "plane_cut" | "face_feature" | "fillet_edges"))
                    || m.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed angled data serializes"))
}

pub(super) fn uses_modular<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()).is_some_and(|k| {
                    matches!(
                        k,
                        "game_connect"
                            | "quad_bridge"
                            | "grid_fill"
                            | "bezier_sweep"
                            | "connected_unwrap"
                            | "unwrap_charts"
                            | "texel_density"
                    )
                }) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed modular data serializes"))
}

pub(super) fn uses_articulated<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()).is_some_and(|k| {
                    matches!(
                        k,
                        "duplicate_region"
                            | "separate_region"
                            | "cut_region"
                            | "connect_corners"
                            | "prismatic_fillet"
                            | "unwrap_disk"
                    )
                }) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed articulated data serializes"))
}

pub(super) fn uses_curved<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()).is_some_and(|k| {
                    matches!(
                        k,
                        "subdivide_semi_sharp"
                            | "local_bevel"
                            | "conform"
                            | "lattice"
                            | "conformal_uv"
                            | "stitch_uv"
                            | "pack_uv_density"
                            | "straighten_planar_uv"
                            | "unfold_uv_strip"
                    )
                }) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed curved modeling data serializes"))
}

pub(super) fn uses_detailing<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()).is_some_and(|k| {
                    matches!(
                        k,
                        "surface_region" | "surface_cut" | "conform_surface" | "multi_sweep"
                    )
                }) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed detailing data serializes"))
}

pub(super) fn uses_attachments<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("surface_attach")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed attachment serializes"))
}

pub(super) fn uses_prismatic_bevel<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("prismatic_bevel")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed prismatic bevel data serializes"))
}

pub(super) fn uses_curved_quad_editing<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind")
                    .and_then(|v| v.as_str())
                    .is_some_and(|k| matches!(k, "curved_loop_cut_reprofile" | "curved_edge_slide"))
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed curved quad data serializes"))
}

pub(super) fn uses_opening_rim<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("opening_rim")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed capability data serializes"))
}

pub(super) fn uses_fitted_panels<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("fitted_panel")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed fitted panel data serializes"))
}

pub(super) fn uses_concave_offsets<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("profile_offset_miter")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed offset data serializes"))
}

pub(super) fn uses_shaped_opening_rim<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("shaped_opening_rim")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed capability data serializes"))
}

pub(super) fn uses_panel_seats<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("panel_seat")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed panel seat data serializes"))
}

pub(super) fn uses_profile_append<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("append_profile")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed profile append serializes"))
}

pub(super) fn uses_edited_opening_rim<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("edited_opening_rim")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed capability data serializes"))
}

pub(super) fn uses_connected_bevel<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("connected_bevel")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed connected bevel data serializes"))
}

pub(super) fn uses_rounded_bevel<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("rounded_bevel")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed rounded bevel data serializes"))
}

pub(super) fn uses_feature_finishing<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some("pocket_finish" | "raised_profile" | "path_feature")
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(array) => array.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed feature finishing data serializes"))
}

pub(super) fn uses_mesh_edit_primitives<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "split_edges"
                            | "merge_vertices"
                            | "bevel_vertices"
                            | "extrude_edges"
                            | "extrude_region_transform"
                            | "vertex_bounds"
                    )
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(array) => array.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed mesh editing data serializes"))
}

pub(super) fn uses_local_mesh_modeling<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "subdivide_faces"
                            | "inset_faces_individual"
                            | "extrude_faces_individual"
                            | "dissolve_vertices"
                            | "dissolve_edges_region"
                            | "dissolve_faces"
                            | "knife_path"
                    )
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(array) => array.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed local modeling data serializes"))
}

pub(super) fn uses_topology_editing<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "triangulate_faces"
                            | "triangles_to_quads"
                            | "vertex_slide"
                            | "rip_edges"
                            | "rip_vertices"
                    )
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed topology editing data serializes"))
}

pub(super) fn uses_mesh_shaping<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some("shrink_fatten" | "circularize_loop" | "space_loop" | "spin_extrude")
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed mesh shaping data serializes"))
}

pub(super) fn uses_edge_frame_primitives<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some("offset_edge_loop" | "wireframe" | "rounded_bevel_vertices" | "spherize")
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed edge-frame data serializes"))
}

pub(super) fn uses_loop_connections<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "offset_internal_edge_loop"
                            | "resample_boundary"
                            | "curved_bridge"
                            | "surface_wireframe"
                    )
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed loop-connection data serializes"))
}

pub(super) fn uses_boundary_shapes<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "extrude_along_curve"
                            | "offset_edge_chain"
                            | "custom_profile_bevel"
                            | "guided_quad_fill"
                    )
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed boundary-shape data serializes"))
}

pub(super) fn uses_elbow_modeling<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "attached_loft"
                            | "nonplanar_quad_fill"
                            | "variable_shell"
                            | "angled_profile_bevel"
                    )
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed modeling data serializes"))
}

pub(super) fn uses_shoulder_modeling<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "variable_profile_bevel"
                            | "surface_matched_bridge"
                            | "surface_matched_fill"
                            | "quad_shell"
                            | "branch_surface"
                    )
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed modeling data serializes"))
}

pub(super) fn uses_wrist_topology<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "tapered_profile_bevel"
                            | "quad_transition_bridge"
                            | "quad_resample_boundary"
                            | "offset_surface_edge_loop"
                    )
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed modeling data serializes"))
}

pub(super) fn uses_character_modeling<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "character_shape"
                            | "quad_rotate_edge"
                            | "retopo_draw_quad"
                            | "retopo_extrude_quad"
                            | "retopo_relax"
                    )
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed character data serializes"))
}

pub(super) fn uses_organic_character_tools<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some("retopo_strip" | "retopo_bridge" | "retopo_patch" | "remesh_triangles")
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed organic character data serializes"))
}

pub(super) fn uses_anatomy_modeling_tools<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some("surface_trace" | "curve_sculpt" | "arap_deform" | "quad_junction")
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed anatomy data serializes"))
}

pub(super) fn uses_facial_modeling_tools<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "surface_offset_band"
                            | "irregular_quad_fill"
                            | "remesh_density"
                            | "volume_arap"
                    )
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed facial data serializes"))
}

pub(super) fn uses_subdivision_topology_tools<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some("quad_patch_replace" | "quad_inset_band" | "quad_strip_remove")
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed subdivision topology data serializes"))
}

pub(super) fn uses_quad_region_inset<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("quad_region_inset")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed region inset data serializes"))
}

pub(super) fn uses_curved_region_extrusion<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("extrude_curved_region")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed curved extrusion serializes"))
}

pub(super) fn uses_fit_loop_curve<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("fit_loop_curve")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed fit loop curve data serializes"))
}

pub(super) fn uses_extrude_normal_region<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("extrude_normal_region")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed normal extrusion serializes"))
}

pub(super) fn uses_inset_curved_region<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("inset_curved_region")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed region inset data serializes"))
}

pub(super) fn uses_fit_patch_boundary<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("fit_patch_boundary")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed patch fitting serializes"))
}

pub(super) fn uses_solved_quad_junction<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("solved_quad_junction")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed solved junction serializes"))
}

pub(super) fn uses_fit_edge_chain<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("fit_edge_chain")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed fit edge chain data serializes"))
}

pub(super) fn uses_partial_quad_strip_remove<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("partial_quad_strip_remove")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed partial strip data serializes"))
}

pub(super) fn uses_solved_partial_quad_strip_remove<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("solved_partial_quad_strip_remove")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed partial strip data serializes"))
}

pub(super) fn uses_quad_pole_relocate<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("quad_pole_relocate")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed pole relocation data serializes"))
}

pub(super) fn uses_partial_quad_strip_insert<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()).is_some_and(|kind| {
                    matches!(
                        kind,
                        "partial_quad_strip_insert" | "solved_partial_quad_strip_insert"
                    )
                }) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed partial strip data serializes"))
}

pub(super) fn uses_quad_pole_route<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("quad_pole_route")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed quad pole route serializes"))
}

pub(super) fn uses_quad_support_rows<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()).is_some_and(|kind| {
                    matches!(kind, "solved_quad_strip_insert" | "profile_quad_row")
                }) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed support row data serializes"))
}

pub(super) fn uses_subdivision_patch_fair<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("subdivision_patch_fair")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed partial strip data serializes"))
}

pub(super) fn uses_subdivision_surface_control<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                matches!(
                    o.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "subdivision_surface_handles"
                            | "subdivision_contour_fit"
                            | "subdivision_patch_fit"
                    )
                ) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed surface control data serializes"))
}

pub(super) fn uses_subdivision_form_controls<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                matches!(
                    o.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "subdivision_directional_handles"
                            | "subdivision_frame_fit"
                            | "subdivision_view_contour_fit"
                    )
                ) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed surface control data serializes"))
}

pub(super) fn uses_subdivision_constrained_form<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                matches!(
                    o.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "subdivision_joint_fit"
                            | "subdivision_constrained_fair"
                            | "subdivision_curve_brush"
                            | "subdivision_contour_spacing"
                    )
                ) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed surface control data serializes"))
}

pub(super) fn uses_flexible_quad_connections<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some("adaptive_quad_bridge" | "guided_irregular_quad_fill")
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed flexible quad data serializes"))
}

pub(super) fn uses_curved_modeling_tools<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some("inset_surface_region" | "bevel_quad_chain")
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed curved modeling data serializes"))
}

pub(super) fn uses_controlled_curved_bevels<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some("bevel_quad_chain_controlled" | "bevel_quad_corner")
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed controlled curved bevel data serializes"))
}

pub(super) fn uses_connected_curved_bevels<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "insert_quad_chain_stations"
                            | "bevel_quad_chains_connected"
                            | "bevel_quad_chain_terminated"
                    )
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed connected curved bevel data serializes"))
}

pub(super) fn uses_quad_bevel_routes<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("bevel_quad_route")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed quad bevel route data serializes"))
}

pub(super) fn uses_quad_detail_graphs<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("quad_detail_graph")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed quad detail graph data serializes"))
}

pub(super) fn uses_quad_profile_graphs<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("quad_profile_graph")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed quad profile graph data serializes"))
}

pub(super) fn uses_quad_profile_networks<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("quad_profile_network")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed quad profile network data serializes"))
}

pub(super) fn uses_profile_transition_controls<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                matches!(
                    o.get("kind").and_then(|v| v.as_str()),
                    Some("quad_profile_network_refined" | "subdivision_crease_fair")
                ) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed transition control data serializes"))
}

pub(super) fn uses_curved_profile_sections<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("quad_profile_network_curved")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed curved profile data serializes"))
}

pub(super) fn uses_modeling_composition<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                matches!(
                    o.get("kind").and_then(|v| v.as_str()),
                    Some("quad_profile_network_blended" | "directional_quad_shell")
                ) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed composition data serializes"))
}

pub(super) fn uses_extended_profiles<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("quad_profile_network_extended")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed extended profile data serializes"))
}

pub(super) fn uses_surface_profiles<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("surface_profile_network")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed extended profile data serializes"))
}

pub(super) fn uses_surface_profile_paths<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("surface_profile_paths")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed authored surface profile data serializes"))
}

pub(super) fn uses_authored_path_finishing<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()) == Some("surface_profile_paths_finished")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed authored path finishing data serializes"))
}

pub(super) fn uses_surface_topology_transitions<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                matches!(
                    o.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "generated_pole_patch"
                            | "controlled_shoulder_transition"
                            | "tangent_junction_patch"
                    )
                ) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed surface topology data serializes"))
}

pub(super) fn uses_full_profile_junctions<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                matches!(
                    o.get("kind").and_then(|v| v.as_str()),
                    Some("boundary_row_control" | "profile_junction_patch")
                ) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed full profile junction data serializes"))
}

pub(super) fn uses_dimensional_junction_modeling<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some("dimensional_profile_junction" | "boundary_blending_rows")
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(array) => array.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed dimensional junction data serializes"))
}

pub(super) fn uses_planar_offsets<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                matches!(
                    o.get("kind").and_then(|v| v.as_str()),
                    Some("profile_offset_joined" | "profile_offset_band")
                ) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed planar offset data serializes"))
}

pub(super) fn uses_profile_solids<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                matches!(
                    o.get("kind").and_then(|v| v.as_str()),
                    Some("profile_extrude_draft" | "profile_extrude_stepped" | "profile_hollow")
                ) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed profile solid data serializes"))
}

pub(super) fn uses_terrain_modeling<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                matches!(
                    o.get("kind").and_then(|v| v.as_str()),
                    Some("heightfield" | "terrain_strip")
                ) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed terrain modeling data serializes"))
}

pub(super) fn uses_site_modeling<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                matches!(
                    o.get("kind").and_then(|v| v.as_str()),
                    Some("terrain_grade" | "terrain_footprint" | "terrain_network")
                ) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed site geometry serializes"))
}

pub(super) fn uses_site_access<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                matches!(
                    o.get("kind").and_then(|v| v.as_str()),
                    Some("terrain_corridor" | "terrain_earthwork" | "retaining_wall" | "stairs")
                ) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed site access serializes"))
}

pub(super) fn uses_building_shell<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                matches!(
                    o.get("kind").and_then(|v| v.as_str()),
                    Some("wall_path" | "building_roof" | "stair_flights")
                ) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed building shell serializes"))
}

pub(super) fn uses_vegetation<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                matches!(
                    o.get("kind").and_then(|v| v.as_str()),
                    Some("branch_network" | "leaf_blade" | "frond" | "root_flare")
                ) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed vegetation serializes"))
}

pub(super) fn uses_composable_plants<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                matches!(
                    o.get("kind").and_then(|v| v.as_str()),
                    Some("branch_graph" | "shaped_leaf" | "plant_rosette")
                ) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed composable plant serializes"))
}

pub(super) fn uses_reusable_resources<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                matches!(
                    o.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "define_curve"
                            | "define_profile"
                            | "sweep_resources"
                            | "append_profile_resource"
                    )
                ) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed resources serialize"))
}

pub(super) fn uses_curve_driven<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                matches!(
                    o.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "define_closed_curve"
                            | "derive_curve"
                            | "closed_sweep_resources"
                            | "loft_resources"
                            | "curve_repeat_resource"
                            | "closed_curve_sweep"
                    )
                ) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed curve driven data serializes"))
}

pub(super) fn uses_path_shaping<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                matches!(
                    o.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "define_path"
                            | "sample_curve_path"
                            | "derive_path"
                            | "join_paths"
                            | "sweep_path_resources"
                            | "path_repeat_resource"
                            | "path_deform_resource"
                            | "path_deform"
                            | "open_path_sweep"
                    )
                ) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed path shaping data serializes"))
}

pub(super) fn uses_rail_guided_surfaces<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                matches!(
                    o.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "resample_profile"
                            | "define_open_section"
                            | "profile_transition_resources"
                            | "path_loft_resources"
                            | "two_rail_sweep_resources"
                            | "open_section_sweep_resources"
                            | "profile_transition"
                            | "path_loft"
                            | "two_rail_sweep"
                            | "open_section_sweep"
                    )
                ) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed rail surface data serializes"))
}

pub(super) fn uses_surface_triangle_cutting<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some("split_surface_edges" | "knife_surface_path" | "cut_surface_loop")
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(array) => array.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed surface cutting data serializes"))
}

pub(super) fn uses_local_topology_cleanup<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some("collapse_edge_to" | "rotate_triangle_edge")
                ) || object.values().any(visit)
            }
            serde_json::Value::Array(array) => array.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed local topology cleanup data serializes"))
}

pub(super) fn uses_game<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.contains_key("game_attributes")
                    || o.get("kind")
                        .and_then(|v| v.as_str())
                        .is_some_and(|s| matches!(s, "game" | "game_surface" | "game_connect"))
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed game data serializes"))
}

pub(super) fn uses_shell_finishing<T: Serialize>(data: &T) -> bool {
    fn nonempty_holes(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("holes")
                    .and_then(|v| v.as_array())
                    .is_some_and(|a| !a.is_empty())
                    || o.values().any(nonempty_holes)
            }
            serde_json::Value::Array(a) => a.iter().any(nonempty_holes),
            _ => false,
        }
    }
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("kind").and_then(|v| v.as_str()).is_some_and(|k| {
                    matches!(k, "shell_finish" | "curve_repeat")
                        || (k == "multi_sweep" && nonempty_holes(v))
                }) || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed shell finishing data serializes"))
}

pub(super) fn uses_finishing_attributes<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("attribute_policy").and_then(|v| v.as_str()) == Some("generated_charts")
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed capability data serializes"))
}

pub(super) fn uses_integrated_pockets<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                let kind = o.get("kind").and_then(|v| v.as_str());
                matches!(kind, Some("profile_pocket" | "integrated_panel_seat"))
                    || (matches!(kind, Some("inset_region" | "extrude_region"))
                        && (o.get("attribute_policy").or_else(|| {
                            o.get("parameters").and_then(|p| p.get("attribute_policy"))
                        }))
                        .and_then(|v| v.as_str())
                            == Some("generated_charts"))
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed pocket data serializes"))
}

pub(super) fn uses_closed_features<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some(
                        "closed_path_feature"
                            | "edge_flange"
                            | "feature_pattern"
                            | "define_component"
                            | "component"
                    )
                ) || matches!(
                    object.get("command").and_then(|v| v.as_str()),
                    Some("define_component" | "remove_component")
                ) || object
                    .get("components")
                    .and_then(|v| v.as_object())
                    .is_some_and(|v| !v.is_empty())
                    || object.values().any(visit)
            }
            serde_json::Value::Array(array) => array.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed closed feature data serializes"))
}

pub(super) fn uses_semantic_targets<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                matches!(
                    object.get("command").and_then(|v| v.as_str()),
                    Some("select_target" | "apply_to_target")
                ) || (object.contains_key("source")
                    && object.contains_key("entity_kind")
                    && object.get("source").is_some_and(|source| {
                        matches!(
                            source.get("kind").and_then(|v| v.as_str()),
                            Some(
                                "named"
                                    | "boundary_edges"
                                    | "adjacent_faces"
                                    | "edges"
                                    | "vertices"
                                    | "union"
                                    | "intersection"
                                    | "difference"
                            )
                        )
                    }))
                    || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    serde_json::to_value(data).is_ok_and(|value| visit(&value))
}

pub(super) fn uses_goals<T: Serialize>(data: &T) -> bool {
    fn visit(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(o) => {
                o.get("command").and_then(|v| v.as_str()) == Some("check_goals")
                    || o.get("goals").is_some_and(|v| !v.is_null())
                    || o.values().any(visit)
            }
            serde_json::Value::Array(a) => a.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed goal data serializes"))
}

pub(super) fn uses_curved_dimensional_sections<T: Serialize>(data: &T) -> bool {
    fn curved_params(value: &serde_json::Value) -> bool {
        value.get("background").is_some_and(|v| !v.is_null())
            || value
                .get("background_normal")
                .is_some_and(|v| !v.is_null() && v.as_str() != Some("hit_triangle"))
            || value
                .get("incoming")
                .and_then(|v| v.as_array())
                .is_some_and(|sections| {
                    sections
                        .iter()
                        .any(|section| section.get("bands").is_some_and(|v| !v.is_null()))
                })
    }
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                (object.get("kind").and_then(|v| v.as_str())
                    == Some("dimensional_profile_junction")
                    && (object.get("params").is_some_and(curved_params)
                        || object
                            .get("parameters")
                            .and_then(|v| v.get("params"))
                            .is_some_and(curved_params)))
                    || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed curved dimensional section data serializes"))
}

pub(super) fn uses_dimensional_normal_charts<T: Serialize>(data: &T) -> bool {
    fn mapped(value: &serde_json::Value) -> bool {
        value
            .get("background_mapping")
            .is_some_and(|v| !v.is_null() && v.as_str() != Some("nearest"))
    }
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                (object.get("kind").and_then(|v| v.as_str())
                    == Some("dimensional_profile_junction")
                    && (object.get("params").is_some_and(mapped)
                        || object
                            .get("parameters")
                            .and_then(|v| v.get("params"))
                            .is_some_and(mapped)))
                    || object.values().any(visit)
            }
            serde_json::Value::Array(values) => values.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed dimensional normal chart data serializes"))
}

pub(super) fn uses_connected_surfaces<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                let kind = object.get("kind").and_then(|v| v.as_str());
                let new_operation = matches!(
                    kind,
                    Some(
                        "variable_open_sweep"
                            | "variable_open_sweep_resources"
                            | "attached_chain_loft"
                    )
                );
                let quad_surface = matches!(
                    kind,
                    Some(
                        "two_rail_sweep"
                            | "open_section_sweep"
                            | "two_rail_sweep_resources"
                            | "open_section_sweep_resources"
                    )
                ) && (object.get("topology").and_then(|v| v.as_str())
                    == Some("quads")
                    || object
                        .get("parameters")
                        .and_then(|v| v.get("params"))
                        .and_then(|v| v.get("topology"))
                        .and_then(|v| v.as_str())
                        == Some("quads"));
                new_operation || quad_surface || object.values().any(visit)
            }
            serde_json::Value::Array(array) => array.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed connected surface data serializes"))
}

pub(super) fn uses_remesh_quality<T: Serialize>(data: &T) -> bool {
    fn visit(value: &serde_json::Value) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                (matches!(
                    object.get("kind").and_then(|v| v.as_str()),
                    Some("remesh_triangles" | "remesh_density")
                ) && object
                    .get("params")
                    .or_else(|| object.get("parameters").and_then(|p| p.get("params")))
                    .and_then(|p| p.get("quality"))
                    .is_some_and(|q| !q.is_null()))
                    || object.values().any(visit)
            }
            serde_json::Value::Array(array) => array.iter().any(visit),
            _ => false,
        }
    }
    visit(&serde_json::to_value(data).expect("typed remesh data serializes"))
}

pub(super) fn uses_vertex_paths<T: Serialize>(data: &T) -> bool {
    uses_expanded_local_modeling(data, true)
}

pub(super) fn uses_physical_refinement<T: Serialize>(data: &T) -> bool {
    uses_expanded_local_modeling(data, false)
}

pub(super) fn uses_expanded_local_modeling<T: Serialize>(data: &T, vertex_paths: bool) -> bool {
    fn visit(value: &serde_json::Value, vertex_paths: bool) -> bool {
        match value {
            serde_json::Value::Object(object) => {
                let kind = object.get("kind").and_then(|v| v.as_str());
                (if vertex_paths {
                    matches!(kind, Some("knife_vertex_path" | "connect_vertex_path"))
                } else {
                    kind == Some("subdivide_surface_faces")
                }) || object.values().any(|value| visit(value, vertex_paths))
            }
            serde_json::Value::Array(array) => array.iter().any(|value| visit(value, vertex_paths)),
            _ => false,
        }
    }
    visit(
        &serde_json::to_value(data).expect("typed local modeling data serializes"),
        vertex_paths,
    )
}
