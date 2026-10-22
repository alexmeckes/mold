//! Discoverable input shapes and explicit semantic contracts for API clients.
//! Schemas describe syntax; planning still checks geometry, bounds and topology.
use serde_json::{Value, json};

pub fn bundle() -> Value {
    json!({
        "schema_version": 1,
        "dialect": "https://json-schema.org/draft/2020-12/schema",
        "schemas": {
            "command": schemars::schema_for!(crate::Command),
            "operation": schemars::schema_for!(mesh_model::Operation),
            "selection_operation": schemars::schema_for!(crate::SelectionOperation),
            "program": schemars::schema_for!(crate::program::Program),
            "query": schemars::schema_for!(mesh_model::queries::Query),
            "mesh": schemars::schema_for!(mesh_model::PolyMesh),
            "revision_ref": schemars::schema_for!(crate::RevisionRef),
            "assembly": schemars::schema_for!(crate::assembly::Spec),
            "assembly_output": schemars::schema_for!(mesh_model::assembly::Output),
            "collision": schemars::schema_for!(mesh_model::collision::Spec),
            "collision_output": schemars::schema_for!(mesh_model::collision::Output),
            "rig": schemars::schema_for!(mesh_model::articulated::Rig),
            "posed_assembly": schemars::schema_for!(mesh_model::articulated::Posed),
            "surface_path_report": schemars::schema_for!(mesh_model::surface_path::PathReport),
            "fitted_panel_report": schemars::schema_for!(mesh_model::fitted_panel::Report),
            "projection_report": schemars::schema_for!(mesh_model::conform::ProjectionReport),
            "uv_diagnostics": schemars::schema_for!(mesh_model::game::uv_diagnostics::Report),
            "glb_options": schemars::schema_for!(mesh_model::game::export::Options)
        },
        "contracts": contracts(),
        "game_contracts": game_contracts(),
        "derived_asset_contracts": {
            "generate_lods": "CPU midpoint collapse; <=2048 vertices/4096 source polygons, <=4096 candidate attempts, 1..8 decreasing targets. Pins boundaries, seams, creases, material/shading and UV/color discontinuities. Interpolates continuous corner attributes. Reports actual counts and target_reached. max_error bounds original cluster vertices relative to their representative, not Hausdorff surface distance.",
            "extract_region": "Read-only named face extraction preserving IDs and all attributes; explicit cap=open only, no inferred closing surfaces.",
            "project_surface_path": "Read-only directional projection of planar open/closed polylines into actual per-triangle intervals; selected single-valued disk <=128 triangles. Rejects uncovered, layered, grazing and out-of-range intervals; <=4096 trace pieces. Coordinates are f64 diagnostics, not new topology.",
            "inspect_fitted_panel": "Read-only full candidate fitting and validation from complete open source faces and disjoint selected target faces; source-to-hit contacts, achieved near/far normal offsets, thickness, panel bounds, conservative represented-triangle separation bounds. Same validation as atomic fitted_panel. Inspection errors leave revision and allocator unchanged.",
            "inspect_projection": "Read-only selected target projection samples, barycentrics, split-normal interpolation and incident-feature normal disagreement. Canonical reports ambiguity; reject policy aborts. Near-feature threshold is barycentric, not a global distance guarantee.",
            "uv_diagnostics": "Selected triangle/chart UV areas, singular-value stretch, texel density and numerically polygon-clipped positive-area UV overlaps; <=2048 triangles. Summed chart coverage counts multiplicity, not union coverage.",
            "pose_assembly": "Separate rig manifest, one link per instance, acyclic rigid hierarchy, hinge radians and slider distances, proper unit axes and bounded joint values. Attached explicit collision follows posed instance frames. No skinning, physics, contact or swept collision certification.",
            "sample_assembly_clip": "Scalar linear or step tracks with strictly increasing nonnegative times; endpoint clamped sampling, untracked joints reset to defaults. Read-only current-revision assembly resolution.",
            "export_articulated_glb": "Reusable meshes, preserved rigid hierarchy, pivot helper nodes and TRS keyframe animation. LINEAR adjacent hinge angles >=pi rejected to preserve scalar interpolation. Collision available through pose API, not embedded physics. Same textures and root axis conversion as assembly GLB.",
            "assemble": "Separate portable manifest resolves named document face selections at current revision. Rigid proper frames, local pivots and local sockets, ordered socket snapping, reusable instances. Assembly instances may overlap; no implicit union or document mutation.",
            "export_assembly_glb": "Reusable named meshes, instance and socket nodes, one Z-up to Y-up root conversion. Local part pivots; global options pivot must be zero. External textures remain URI references.",
            "build_collision": "Explicit named compound boxes, tessellated spheres/capsules and owned convex hulls (4..64 input points), <=64 parts, proper rigid frames. No automatic decomposition or fitting; curved tessellation is inscribed, not guaranteed conservative.",
            "collision_ray_cast": "Validates compound convex output and ray; returns nearest triangle surface hit with part name. Read-only CPU query.",
            "collision_proxies": "CPU per-component axis-aligned enclosing boxes, <=256 components, explicit positive minimum thickness; no convex decomposition.",
            "export_glb": "Owned glTF 2.0 binary export, split triangle corners, material groups, UV0/UV1, linear RGBA, area-weighted split normals and triangle tangents. Z-up to Y-up root rotation; pivot rebases positions. External URI textures and explicit alpha modes; Audited MikkTSpace tangents for compatible UV0 and geometry; normal mapping rejects undefined or invalid tangent frames. Other materials may use explicitly marked ORTHOGONAL_FALLBACK frames, which are not normal-map compatible. No texture embedding or skinning."
        },
        "semantics": {
            "curved_quad_editing": "curved_loop_cut_reprofile samples represented edges, then changes interiors to explicit zero_two child quads; curved_edge_slide deforms along explicit rails preserving authored corner values. Exact declared fold checks and source triangle orientation guards; no bilinear or exact surface preservation. UV0/UV1/colors and crease/seam descendants preserved; 128 cut faces/edges, 256 slide faces.",
            "panel_seats": "panel_seat derives a closed stepped annular receiver with a real recessed support shelf, matching inset cover and optional gasket from one isolated concave XY outline. Separate authoring parts; assembly removes explicit Z spacing for contact. Named seat/lip/cover/gasket roles; bounded offsets and fit/precision/intersection validation; panel_seats_v1 capability.",
            "connected_bevel": "Uniform chamfer on 1..64 connected edges in closed trivalent endpoint neighborhoods, including convex/reentrant edges; simple planar touched faces, explicit 2/3-edge miter junction panels, retained degree1 cap terminations. Signed affine retained-chart interpolation; generated UV1=UV0 and lowest-ID parent face corner-mean color; full exact candidate intersection validation; connected_bevel_v1 native capability.",
            "finishing_attributes": "Optional attribute_policy=generated_charts on prismatic_bevel/bevel_profile: retained parent-chart interpolation; fresh generated UV1=strip UV0; colors sample lower-ID side face edge endpoints, repeat across profile, interpolate linear RGBA along length. No cross-chart averaging. All-or-none optional channels on both side faces; explicit generated chart seams, surviving source seam descendants. Legacy field omission unchanged; finishing_attributes_v1 native capability.",
            "validation": "Schema validity is necessary, not sufficient. Planning checks geometry, parameter relationships, precision and work budgets; configured execution and full mesh validation precede atomic publication.",
            "ids": "u64 JSON integers; use lossless parsing above 2^53. Mesh map keys are canonical unsigned decimal strings. Regeneration allocates fresh IDs; use revision-scoped refs or named outputs.",
            "program": "Ordered named outputs and count-checked semantic queries; scalar parameters are bounded affine references. No arbitrary code. 128 steps total, 64 parameters, 16 bodies.",
            "roles": "Listed face roles are operation-specific and may be empty. Actual operation plans expose output_roles, vertex_roles and edge_roles. Document outputs prefix vertex_roles with vertices. and edge_roles with edges. Use face_edges/face_vertices program queries for face-to-element conversion; arbitrary face roles do not imply corresponding vertex/edge groups.",
            "global_limits": {"vertices":100000,"faces":100000,"corners_per_face":1024,"corners_per_boundary":64,"holes_per_face":16},
            "gpu": "CPU topology planning, exact clipping and validation; configured GPU constructs final recipes. No optimization changes in this milestone."
        }
    })
}

pub fn game_contracts() -> Value {
    serde_json::from_str(include_str!("game-contracts.json")).expect("checked-in game contracts")
}

pub fn contracts() -> Value {
    serde_json::from_str(include_str!("operation-contracts.json")).expect("checked-in contracts")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn game_surface_and_edit_variants_have_contracts() {
        let contracts = bundle()["game_contracts"].clone();
        for schema in [
            serde_json::to_value(schemars::schema_for!(mesh_model::game::Surface)).unwrap(),
            serde_json::to_value(schemars::schema_for!(mesh_model::game::Edit)).unwrap(),
        ] {
            for variant in schema["oneOf"].as_array().unwrap() {
                let name = variant["properties"]["kind"]["const"].as_str().unwrap();
                assert!(contracts[name]["constraints"].is_string(), "{name}");
            }
        }
        assert!(contracts["stitch_mesh"].is_object());
        assert!(contracts["bridge_loops"].is_object());
    }
    #[test]
    fn every_operation_has_a_semantic_contract_and_deserializable_example() {
        let schema = serde_json::to_value(schemars::schema_for!(mesh_model::Operation)).unwrap();
        let contracts = contracts();
        let variants = schema["oneOf"].as_array().unwrap();
        assert_eq!(variants.len(), contracts.as_object().unwrap().len());
        for v in variants {
            let name = v["properties"]["kind"]["const"].as_str().unwrap();
            let c = &contracts[name];
            assert!(c["selection"].is_string(), "{name}");
            assert!(!c["constraints"].as_array().unwrap().is_empty(), "{name}");
            assert!(c["face_roles"].is_array(), "{name}");
            let op: mesh_model::Operation = serde_json::from_value(c["example"].clone())
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(serde_json::to_value(op).unwrap()["kind"], name);
        }
    }
}
