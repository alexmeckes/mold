use mesh_model::{
    plane_trim::{KeepSide, Params, Plane},
    *,
};
use std::collections::BTreeMap;
fn housing() -> PolyMesh {
    serde_json::from_str(include_str!(
        "fixtures/plane-trim-attributed-housing.mesh.json"
    ))
    .unwrap()
}
fn params() -> Params {
    Params {
        plane: Plane {
            origin: [0., 0., 1.],
            normal: [-0.125, -0.0625, 1.],
        },
        keep: KeepSide::Negative,
        cap: true,
        material: 9,
        max_rounding_error: 1e-7,
    }
}
fn with_triangle(source: &PolyMesh, positions: Vec<[f64; 3]>) -> PolyMesh {
    evaluate_reference(
        &plan(
            source,
            &Operation::IndexedSurface {
                params: Box::new(indexed_surface::Params {
                    positions,
                    faces: vec![vec![0, 1, 2]],
                    face_groups: BTreeMap::new(),
                    vertex_groups: BTreeMap::new(),
                    coordinate_bound: 4.,
                    max_rounding_error: 0.,
                    material: 4,
                }),
            },
        )
        .unwrap(),
    )
    .unwrap()
}
fn trim(
    source: &PolyMesh,
    selected: &PolyMesh,
    params: Params,
) -> Result<OperationPlan, ModelError> {
    let before = serde_json::to_vec(source).unwrap();
    let result = plan(
        source,
        &Operation::PlaneTrim {
            faces: selected.faces.keys().copied().collect(),
            params: Box::new(params),
        },
    );
    assert_eq!(before, serde_json::to_vec(source).unwrap());
    result
}
fn sheet(offset: f64) -> Vec<[f64; 3]> {
    vec![
        [-1.25, -0.125, 0.8359375 + offset],
        [-0.75, -0.125, 0.8984375 + offset],
        [-1., 0.125, 0.8828125 + offset],
    ]
}
#[test]
fn ideal_cap_rejects_coplanar_contact_despite_published_rounding_gap() {
    let source = housing();
    let contact = with_triangle(&source, sheet(0.));
    validate(&contact).unwrap();
    let error = trim(&contact, &source, params())
        .err()
        .expect("ideal cap contact accepted");
    assert!(error.to_string().contains("exact cap contacts"), "{error}");
    // No cap is authored in this control; the unrelated interior sheet survives.
    let mut p = params();
    p.cap = false;
    trim(&contact, &source, p).unwrap();
}
#[test]
fn exact_cap_keeps_real_gaps_and_the_through_port_clear() {
    let source = housing();
    for dz in [-2f64.powi(-20), 2f64.powi(-20)] {
        let separate = with_triangle(&source, sheet(dz));
        validate(&separate).unwrap();
        let plan = trim(&separate, &source, params()).unwrap();
        assert_eq!(plan.output_roles["untouched"].len(), 1);
    }
    let bore = with_triangle(
        &source,
        vec![
            [-0.125, -0.125, 0.9765625],
            [0.125, -0.125, 1.0078125],
            [0., 0.125, 1.0078125],
        ],
    );
    validate(&bore).unwrap();
    let plan = trim(&bore, &source, params()).unwrap();
    assert_eq!(plan.output_roles["untouched"].len(), 1);
}
#[test]
fn exact_cap_rejects_transverse_point_and_edge_contacts() {
    let source = housing();
    // All triangles are strictly interior to the original housing walls. Vary
    // signed distances from the authored plane, including point/edge tangencies.
    for dz in [
        [-0.03125, 0.03125, 0.03125],
        [0., 0.03125, 0.03125],
        [0., 0., 0.03125],
    ] {
        let mut points = sheet(0.);
        for i in 0..3 {
            points[i][2] += dz[i];
        }
        let contact = with_triangle(&source, points);
        validate(&contact).unwrap();
        let error = trim(&contact, &source, params())
            .err()
            .expect("cap contact accepted");
        let message = error.to_string();
        assert!(
            message.contains("contact") || message.contains("intersection"),
            "{message}"
        );
    }
}
