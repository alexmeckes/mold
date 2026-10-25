use mesh_model::{
    generated_pole_patch::{self, Params},
    *,
};
use std::collections::BTreeSet;

fn fan(curved: bool) -> PolyMesh {
    let mut text = "v 0 0 0\n".to_string();
    for i in 0..32 {
        let t = i as f64 * std::f64::consts::TAU / 32.;
        text.push_str(&format!("v {} {} 0\n", 4. * t.cos(), 4. * t.sin()));
    }
    for i in 0..16 {
        text.push_str(&format!(
            "f 1 {} {} {}\n",
            2 + 2 * i,
            3 + 2 * i,
            2 + (2 * i + 2) % 32
        ));
    }
    let mut mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for point in mesh.vertices.values_mut() {
        if curved {
            point[2] = 0.01 * point[0] * point[1];
        }
    }
    for face in mesh.faces.values_mut() {
        face.material = 7;
        face.shading = FaceShading::Smooth;
        face.corner_uvs = face
            .vertices
            .iter()
            .map(|v| {
                let p = mesh.vertices[v];
                [0.5 + p[0] / 8., 0.5 + p[1] / 8.]
            })
            .collect();
        if curved {
            face.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        }
    }
    validate(&mesh).unwrap();
    mesh
}
fn params(mesh: &PolyMesh) -> Params {
    Params {
        boundary_anchor: mesh.vertices[&VertexId(2)].map(f64::from),
        anchor_tolerance: 1e-5,
        short_side: 4,
        pole_cell: [1, 5],
        iterations: 4096,
        tolerance: 1e-5,
        max_distance: 0.25,
        reference: None,
    }
}
#[test]
fn replaces_high_valence_fan_with_distributed_poles_on_curved_source() {
    for curved in [false, true] {
        let source = fan(curved);
        let faces = source.faces.keys().copied().collect::<Vec<_>>();
        let plan = generated_pole_patch::build(&source, &faces, &params(&source)).unwrap();
        let result = evaluate_reference(&plan).unwrap();
        validate(&result).unwrap();
        assert_eq!(plan.output_roles["patch"].len(), 48);
        assert_eq!(plan.vertex_roles["interior"].len(), 33);
        assert_eq!(plan.vertex_roles["poles_3"].len(), 2);
        assert_eq!(plan.vertex_roles["poles_5"].len(), 2);
        for v in &plan.vertex_roles["boundary"] {
            assert_eq!(source.vertices[v], result.vertices[v]);
        }
        assert!(!result.vertices.contains_key(&VertexId(1)));
        for face in result.faces.values() {
            assert_eq!(face.vertices.len(), 4);
            assert_eq!(face.material, 7);
        }
        for v in &plan.vertex_roles["interior"] {
            let degree = result
                .edges
                .values()
                .filter(|e| e.vertices.contains(v))
                .count();
            assert!((3..=5).contains(&degree));
        }
        assert_eq!(
            plan,
            generated_pole_patch::build(&source, &faces, &params(&source)).unwrap()
        );
    }
}
#[test]
fn invalid_controls_and_inherited_attribute_guards_reject() {
    let source = fan(false);
    let faces = source.faces.keys().copied().collect::<Vec<_>>();
    let good = params(&source);
    let mut bad = good.clone();
    bad.pole_cell = [0, 5];
    assert!(generated_pole_patch::build(&source, &faces, &bad).is_err());
    bad = good.clone();
    bad.short_side = 16;
    assert!(generated_pole_patch::build(&source, &faces, &bad).is_err());
    bad = good.clone();
    bad.iterations = 1;
    assert!(generated_pole_patch::build(&source, &faces, &bad).is_err());
    bad = good.clone();
    bad.max_distance = f64::MIN_POSITIVE;
    assert!(generated_pole_patch::build(&source, &faces, &bad).is_err());
    bad = good.clone();
    bad.boundary_anchor = [0., 0., 0.];
    assert!(generated_pole_patch::build(&source, &faces, &bad).is_err());
    // Authored f64 anchor differences remain significant below one f32 ulp.
    bad = good.clone();
    bad.boundary_anchor[0] += 1e-9;
    bad.anchor_tolerance = 1e-10;
    assert!(generated_pole_patch::build(&source, &faces, &bad).is_err());
    let mut mixed = source.clone();
    mixed.faces.get_mut(&faces[0]).unwrap().material = 8;
    assert!(generated_pole_patch::build(&mixed, &faces, &good).is_err());
    let mut marked = source.clone();
    marked
        .edges
        .values_mut()
        .find(|e| e.vertices.contains(&VertexId(1)))
        .unwrap()
        .crease = 1.;
    assert!(generated_pole_patch::build(&marked, &faces, &good).is_err());
    let mut seam = source.clone();
    seam.edges
        .values_mut()
        .find(|e| e.vertices.contains(&VertexId(1)))
        .unwrap()
        .seam = true;
    assert!(generated_pole_patch::build(&seam, &faces, &good).is_err());
    let mut duplicates = faces.clone();
    duplicates.push(faces[0]);
    assert!(generated_pole_patch::build(&source, &duplicates, &good).is_err());
    assert_eq!(
        source.faces.keys().copied().collect::<BTreeSet<_>>(),
        faces.into_iter().collect()
    );
}

#[test]
fn pole_cell_controls_layout_and_distance_certificate_is_binding() {
    let source = fan(true);
    let faces = source.faces.keys().copied().collect::<Vec<_>>();
    let base = params(&source);
    let first = generated_pole_patch::build(&source, &faces, &base).unwrap();
    let mut moved = base.clone();
    moved.pole_cell = [1, 3];
    let second = generated_pole_patch::build(&source, &faces, &moved).unwrap();
    assert_ne!(first.topology, second.topology);
    assert_eq!(second.vertex_roles["poles_3"].len(), 2);
    assert_eq!(second.vertex_roles["poles_5"].len(), 2);
    let mut tight = base;
    tight.max_distance = 1e-5;
    assert!(generated_pole_patch::build(&source, &faces, &tight).is_err());
}
