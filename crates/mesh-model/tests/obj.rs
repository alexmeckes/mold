use mesh_model::obj::{ImportOptions, RepairPolicy, import_obj};
// Independently handwritten adjacent quads, shared geometry but disjoint UV charts.
const SEAM: &str = "v 0 0 0\nv 1 0 0\nv 2 0 0\nv 0 1 0\nv 1 1 0\nv 2 1 0\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nvt 2 0\nvt 3 0\nvt 3 1\nvt 2 1\nusemtl wood\nf 1/1 2/2 5/3 4/4\nusemtl metal\nf -5/5 -4/6 -1/7 -2/8\n";
#[test]
fn polygon_negative_indices_seams_materials_and_allocator() {
    let r = import_obj(SEAM, &ImportOptions::default(), 100).unwrap();
    assert_eq!(r.mesh.vertices.len(), 6);
    assert_eq!(r.mesh.faces.len(), 2);
    assert!(r.mesh.faces.values().all(|f| f.vertices.len() == 4));
    assert_eq!(r.materials[&1], "wood");
    assert_eq!(r.materials[&2], "metal");
    assert_eq!(r.mesh.edges.values().filter(|e| e.seam).count(), 1);
    assert!(r.mesh.vertices.keys().all(|id| id.0 >= 100));
    assert_eq!(r.face_lines.len(), 2);
    assert!(r.diagnostics.is_empty());
    mesh_model::validate(&r.mesh).unwrap();
}
#[test]
fn explicit_scale_triangulation_and_rounding_policy() {
    let options = ImportOptions {
        units_scale: 0.01,
        triangulate: true,
        ..Default::default()
    };
    let r = import_obj(SEAM, &options, 1).unwrap();
    assert_eq!(r.mesh.faces.len(), 4);
    assert!(r.mesh.faces.values().all(|f| f.vertices.len() == 3));
    assert!((r.mesh.vertices.values().map(|v| v[0]).fold(0f32, f32::max) - 0.02).abs() < 1e-8);
    assert_eq!(r.mesh.edges.values().filter(|e| e.seam).count(), 1);
    let options = ImportOptions {
        max_rounding_error: 0.,
        ..Default::default()
    };
    assert!(import_obj("v 0 0 0\nv 0.1 0 0\nv 0 1 0\nf 1 2 3\n", &options, 1).is_err());
}
#[test]
fn authored_normals_and_metadata_are_explicitly_diagnosed() {
    let text = "o panel\ng shell\nmtllib absent.mtl\ns 1\nv 0 0 0\nv 1 0 0\nv 0 1 0\nvn 0 0 1\nf 1//1 2//1 3//1\n";
    let r = import_obj(text, &Default::default(), 1).unwrap();
    assert!(
        r.diagnostics
            .iter()
            .any(|d| d.condition == "normal_attribute_dropped")
    );
    assert!(
        r.diagnostics
            .iter()
            .any(|d| d.condition == "external_material_library_not_loaded")
    );
    assert!(
        r.diagnostics
            .iter()
            .any(|d| d.condition == "missing_uv_zero_default")
    );
}
#[test]
fn malformed_unsafe_and_unsupported_inputs_are_rejected() {
    for text in [
        "v NaN 0 0\n",
        "v inf 0 0\n",
        "v 1000001 0 0\n",
        "v 0 0 0\nf 1 2 3\n",
        "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 0 2 3\n",
        "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1/0 2 3\n",
        "curv 0 1 1 2 3\n",
        "v 0 0 0 1 0 0\n",
    ] {
        let e = import_obj(text, &Default::default(), 1).unwrap_err();
        assert!(!e.condition.is_empty());
        assert!(e.line.is_some() || e.condition == "missing_surface");
    }
    assert!(import_obj(SEAM, &Default::default(), 0).is_err());
}
#[test]
fn nonmanifold_geometry_and_repeated_polygons_are_not_repaired() {
    let text = "v 0 0 0\nv 1 0 0\nv 0 1 0\nv 0 -1 0\nv 0 0 1\nf 1 2 3\nf 2 1 4\nf 1 2 5\n";
    assert_eq!(
        import_obj(text, &Default::default(), 1)
            .unwrap_err()
            .condition,
        "validation_failed"
    );
    let repeated = "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\nf 1 2 3\n";
    assert!(import_obj(repeated, &Default::default(), 1).is_err());
}
#[test]
fn intersecting_surfaces_report_source_line_and_persistent_face() {
    let text = "v -1 -1 0\nv 1 -1 0\nv 0 1 0\nv 0 0 -1\nv 0 0 1\nv 0 2 0\nf 1 2 3\nf 4 5 6\n";
    let error = import_obj(text, &Default::default(), 1).unwrap_err();
    assert_eq!(error.condition, "spatial_intersection");
    assert!(matches!(error.line, Some(7 | 8)));
    assert_eq!(error.entity.as_ref().unwrap().kind, "face");
    assert!(error.entity.unwrap().persistent_id.is_some());
}
#[test]
fn exported_numeric_material_names_preserve_ids() {
    let text = "v 0 0 0\nv 1 0 0\nv 0 1 0\nusemtl material_0\nf 1 2 3\n";
    let result = import_obj(text, &Default::default(), 1).unwrap();
    assert_eq!(result.mesh.faces.values().next().unwrap().material, 0);
    assert_eq!(result.materials[&0], "material_0");
}

const DUPLICATE_SEAM: &str = "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nv 1 -0 0\nv 2 0 0\nv 2 1 0\nv 1 1 -0\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nvt 2 0\nvt 3 0\nvt 3 1\nvt 2 1\nusemtl wood\nf 1/1 2/2 3/3 4/4\nusemtl metal\nf 5/5 6/6 7/7 8/8\n";
#[test]
fn explicit_exact_weld_preserves_uv_seams_materials_and_reserves_merged_ids() {
    assert_eq!(
        import_obj(DUPLICATE_SEAM, &Default::default(), 100)
            .unwrap_err()
            .condition,
        "spatial_intersection"
    );
    let options = ImportOptions {
        repair: RepairPolicy::WeldExact,
        ..Default::default()
    };
    let r = import_obj(DUPLICATE_SEAM, &options, 100).unwrap();
    assert_eq!(r.source_vertex_count, 8);
    assert_eq!(r.mesh.vertices.len(), 6);
    assert_eq!(r.mesh.faces.len(), 2);
    assert_eq!(r.welded_vertices.len(), 2);
    assert_eq!(r.mesh.edges.values().filter(|e| e.seam).count(), 1);
    assert_eq!(r.materials[&1], "wood");
    assert_eq!(r.materials[&2], "metal");
    let diagnostics = r
        .diagnostics
        .iter()
        .filter(|d| d.condition == "exact_vertex_weld")
        .collect::<Vec<_>>();
    assert_eq!(diagnostics.len(), 2);
    for d in diagnostics {
        let source = d.entity.as_ref().unwrap().persistent_id.unwrap();
        let destination = d.destination.as_ref().unwrap().persistent_id.unwrap();
        assert_eq!(
            r.welded_vertices[&mesh_model::VertexId(source)].0,
            destination
        );
        assert!(!r.mesh.vertices.contains_key(&mesh_model::VertexId(source)));
        assert!(r.mesh.next_id > source);
        assert!(d.line.is_some());
    }
    assert_eq!(
        r.mesh
            .faces
            .values()
            .map(|f| f.corner_uvs.clone())
            .collect::<Vec<_>>(),
        vec![
            vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
            vec![[2., 0.], [3., 0.], [3., 1.], [2., 1.]]
        ]
    );
    mesh_model::validate(&r.mesh).unwrap();
}
#[test]
fn explicit_weld_never_removes_unsafe_faces_or_repairs_nonmanifold_edges() {
    let options = ImportOptions {
        repair: RepairPolicy::WeldExact,
        ..Default::default()
    };
    let collapsed = "v 0 0 0\nv -0 0 0\nv 0 1 0\nf 1 2 3\n";
    assert_eq!(
        import_obj(collapsed, &options, 1).unwrap_err().condition,
        "validation_failed"
    );
    let nonmanifold = "v 0 0 0\nv 1 0 0\nv 0 1 0\nv 1 0 0\nv 0 0 0\nv 0 -1 0\nv 0 0 0\nv 1 0 0\nv 0 0 1\nf 1 2 3\nf 4 5 6\nf 7 8 9\n";
    assert_eq!(
        import_obj(nonmanifold, &options, 1).unwrap_err().condition,
        "validation_failed"
    );
}
#[test]
fn metadata_warning_record_and_material_budgets_are_explicit() {
    use mesh_model::obj::{MAX_MATERIALS, MAX_METADATA_DIAGNOSTICS, MAX_RECORDS};
    let triangle = "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n";
    let text = "g metadata\n".repeat(MAX_METADATA_DIAGNOSTICS + 7) + triangle;
    let result = import_obj(&text, &Default::default(), 1).unwrap();
    assert_eq!(result.diagnostics.len(), MAX_METADATA_DIAGNOSTICS + 1);
    assert_eq!(
        result.diagnostics.last().unwrap().condition,
        "metadata_diagnostics_truncated"
    );
    assert_eq!(result.suppressed_metadata_diagnostics, 8);
    let text = "g a\n".repeat(MAX_RECORDS + 1) + triangle;
    assert_eq!(
        import_obj(&text, &Default::default(), 1)
            .unwrap_err()
            .condition,
        "record_budget"
    );
    let mut text = (0..MAX_MATERIALS)
        .map(|i| format!("usemtl unique_{i}\n"))
        .collect::<String>();
    text.push_str(triangle);
    assert_eq!(
        import_obj(&text, &Default::default(), 1)
            .unwrap_err()
            .condition,
        "material_budget"
    );
}
#[test]
fn triangulation_expansion_is_rejected_before_constructing_derived_faces() {
    let mut text = "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\n".to_owned();
    text.push_str(&"f 1 2 3 4\n".repeat(mesh_model::obj::MAX_ITEMS / 2 + 1));
    let options = ImportOptions {
        triangulate: true,
        ..Default::default()
    };
    let error = import_obj(&text, &options, 1).unwrap_err();
    assert_eq!(error.condition, "derived_face_budget");
    assert!(error.message.contains("100002"));
}
