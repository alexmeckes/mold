//! Closed cuff: unequal rails, periodic source distance and wrap-around pin taper.
use mesh_model::*;
use serde_json::{Value, json};
fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../../docs/examples/cyclic-quad-row/program.json"
    ))
    .unwrap()
}
fn source() -> PolyMesh {
    let p = fixture();
    let p = &p["steps"][0]["action"]["params"];
    let mut text = String::new();
    for point in p["positions"].as_array().unwrap() {
        text += &format!("v {} {} {}\n", point[0], point[1], point[2]);
    }
    for face in p["faces"].as_array().unwrap() {
        text += "f";
        for i in face.as_array().unwrap() {
            text += &format!(" {}", i.as_u64().unwrap() + 1);
        }
        text += "\n";
    }
    let mut m = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for (&id, f) in &mut m.faces {
        f.material = 3;
        f.shading = FaceShading::Smooth;
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        m.game_attributes
            .uv1
            .insert(id, vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]]);
        m.game_attributes
            .colors
            .insert(id, vec![[0.1, 0.2, 0.3, 1.]; 4]);
    }
    for e in m.edges.values_mut() {
        e.seam = true;
        e.crease = 0.25;
    }
    validate(&m).unwrap();
    m
}
fn controls() -> profile_quad_row::Params {
    let mut p = fixture()["steps"][1]["action"]["operation"]["params"].clone();
    p["profile"][0]["distance"] = json!(0.06);
    p["profile"][4]["distance"] = json!(0.06);
    serde_json::from_value(p).unwrap()
}
fn row_edges(m: &PolyMesh) -> Vec<EdgeId> {
    m.edges
        .iter()
        .filter_map(|(id, e)| {
            e.vertices
                .iter()
                .all(|v| m.vertices[v][2] == 0.)
                .then_some(*id)
        })
        .collect()
}
fn check(m: &PolyMesh, out: &PolyMesh, ordered: &[VertexId], seam: f64) {
    let values = [seam, 0.1_f32 as f64, 0.08_f32 as f64, 0.04_f32 as f64, seam];
    for (i, v) in ordered.iter().enumerate() {
        let at = i as f64 / 8.;
        let segment = (at * 4.).floor() as usize;
        let t = at * 4. - segment as f64;
        let profile = values[segment] * (1. - t) + values[segment + 1] * t;
        let to_pin = (i as f64 - 7.).abs();
        let nearest = to_pin.min(8. - to_pin);
        let expected = profile * (nearest / 2.).min(1.);
        let delta = f64::from(out.vertices[v][2]) - f64::from(m.vertices[v][2]);
        assert!(
            (delta - expected).abs() < 1e-8,
            "station{i}: {delta} vs {expected}"
        );
        assert_eq!(out.vertices[v][..2], m.vertices[v][..2]);
    }
}
#[test]
fn cyclic_profile_cuff_moves_seam_wraps_taper_and_preserves_every_attached_field() {
    let m = source();
    let edges = row_edges(&m);
    let p = controls();
    let plan = profile_quad_row::build(&m, &edges, &p).unwrap();
    let out = evaluate_reference(&plan).unwrap();
    let row = &plan.vertex_roles["row"];
    assert_eq!(row.len(), 8);
    assert_eq!(plan.edge_roles["row"].len(), 8);
    assert_eq!(plan.vertex_roles["pinned"], vec![row[7]]);
    assert_eq!(plan.vertex_roles["moved"].len(), 7);
    assert_eq!(m.vertices[&row[0]], [1., 0., 0.]);
    assert_eq!(m.vertices[&row[1]], [1., 1., 0.]);
    check(&m, &out, row, f64::from(0.06_f32));
    assert!((f64::from(out.vertices[&row[0]][2]) - 0.03).abs() < 1e-8);
    assert_eq!(out.faces, m.faces);
    assert_eq!(out.edges, m.edges);
    assert_eq!(out.game_attributes, m.game_attributes);
    for (id, p) in &m.vertices {
        if !row.contains(id) {
            assert_eq!(out.vertices[id], *p);
        }
    }
    let mut reversed = edges.clone();
    reversed.reverse();
    assert_eq!(
        evaluate_reference(&profile_quad_row::build(&m, &reversed, &p).unwrap()).unwrap(),
        out
    );
    let mut no_pins = p.clone();
    no_pins.pin_anchors.clear();
    no_pins.rails.push(profile_quad_row::Rail {
        vertex_anchor: m.vertices[&row[7]],
        toward_anchor: [1., -1., 1.25],
    });
    let free = evaluate_reference(&profile_quad_row::build(&m, &edges, &no_pins).unwrap()).unwrap();
    assert!((f64::from(free.vertices[&row[0]][2]) - f64::from(0.06_f32)).abs() < 1e-8);
}
#[test]
fn cyclic_profile_rejects_bad_periodic_profiles_order_rails_budgets_and_unresolved_placement() {
    let m = source();
    let edges = row_edges(&m);
    let p = controls();
    let mut bad = p.clone();
    bad.cyclic = None;
    bad.start_anchor = Some([1., 0., 0.]);
    assert!(
        profile_quad_row::build(&m, &edges, &bad)
            .unwrap_err()
            .to_string()
            .contains("open edge path")
    );
    let mut bad = p.clone();
    bad.profile.last_mut().unwrap().distance =
        f32::from_bits(bad.profile[0].distance.to_bits() + 1);
    assert!(profile_quad_row::build(&m, &edges, &bad).is_err());
    let mut bad = p.clone();
    bad.cyclic.as_mut().unwrap().direction_anchor = [1., 0.5, 0.];
    bad.anchor_tolerance = 0.6;
    assert!(profile_quad_row::build(&m, &edges, &bad).is_err());
    let mut bad = p.clone();
    bad.cyclic.as_mut().unwrap().direction_anchor = [-1., 0., 0.];
    assert!(profile_quad_row::build(&m, &edges, &bad).is_err());
    let mut bad = p.clone();
    bad.cyclic.as_mut().unwrap().seam_anchor = [0.5, 1., 0.];
    bad.cyclic.as_mut().unwrap().ordering_tolerance = 0.6;
    assert!(profile_quad_row::build(&m, &edges, &bad).is_err());
    let mut bad = p.clone();
    bad.rails.pop();
    assert!(profile_quad_row::build(&m, &edges, &bad).is_err());
    let mut bad = p.clone();
    bad.pin_anchors.push(bad.pin_anchors[0]);
    assert!(profile_quad_row::build(&m, &edges, &bad).is_err());
    let mut bad = p.clone();
    for s in &mut bad.profile {
        s.distance = 2.;
    }
    assert!(profile_quad_row::build(&m, &edges, &bad).is_err());
    let mut bad = p.clone();
    bad.max_distance = 0.;
    assert!(profile_quad_row::build(&m, &edges, &bad).is_err());
    assert!(profile_quad_row::build(&m, &edges[..7], &p).is_err());
    let mut shifted = m.clone();
    for v in shifted.vertices.values_mut() {
        v[2] += 100000.;
    }
    let mut bad = p.clone();
    bad.cyclic.as_mut().unwrap().seam_anchor[2] += 100000.;
    bad.cyclic.as_mut().unwrap().direction_anchor[2] += 100000.;
    for v in &mut bad.pin_anchors {
        v[2] += 100000.;
    }
    for r in &mut bad.rails {
        r.vertex_anchor[2] += 100000.;
        r.toward_anchor[2] += 100000.;
    }
    assert!(profile_quad_row::build(&shifted, &row_edges_at(&shifted, 100000.), &bad).is_err());
}
fn row_edges_at(m: &PolyMesh, z: f32) -> Vec<EdgeId> {
    m.edges
        .iter()
        .filter_map(|(id, e)| {
            e.vertices
                .iter()
                .all(|v| m.vertices[v][2] == z)
                .then_some(*id)
        })
        .collect()
}

#[test]
fn cyclic_f64_ordering_keeps_exact_threshold_without_rounding_to_a_source_vertex() {
    let m = source();
    let edges = row_edges(&m);
    let p = controls();
    let tolerance = 2_f64.powi(-26);
    for direction in [false, true] {
        let mut at = p.clone();
        let c = at.cyclic.as_mut().unwrap();
        c.ordering_tolerance = tolerance;
        let anchor = if direction {
            &mut c.direction_anchor
        } else {
            &mut c.seam_anchor
        };
        anchor[0] = 1. + tolerance;
        assert_eq!(anchor[0] as f32, 1.); // A client-side f32 round would erase this guard.
        assert!(profile_quad_row::build(&m, &edges, &at).is_ok());
        let anchor = if direction {
            &mut at.cyclic.as_mut().unwrap().direction_anchor
        } else {
            &mut at.cyclic.as_mut().unwrap().seam_anchor
        };
        anchor[0] = f64::from_bits(anchor[0].to_bits() + 1);
        assert_eq!(anchor[0] as f32, 1.);
        assert!(profile_quad_row::build(&m, &edges, &at).is_err());
    }
    let mut both = p.clone();
    both.start_anchor = Some([1., 0., 0.]);
    assert!(profile_quad_row::build(&m, &edges, &both).is_err());
    let mut neither = p;
    neither.cyclic = None;
    assert!(profile_quad_row::build(&m, &edges, &neither).is_err());
}
