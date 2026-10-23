use mesh_model::*;
use std::collections::BTreeMap;

fn capped_collar() -> PolyMesh {
    let mut obj = String::new();
    for z in [2f32, 2.3] {
        for i in 0..16 {
            let angle = i as f64 * std::f64::consts::TAU / 16.;
            let x = (0.16 * angle.cos()) as f32;
            let y = (0.16 * angle.sin()) as f32;
            obj.push_str(&format!("v {x} {y} {z}\n"));
        }
    }
    obj.push_str("f 16 15 14 13 12 11 10 9 8 7 6 5 4 3 2 1\nf 17 18 19 20 21 22 23 24 25 26 27 28 29 30 31 32\n");
    for i in 0..16 {
        obj.push_str(&format!(
            "f {} {} {} {}\n",
            i + 1,
            (i + 1) % 16 + 1,
            (i + 1) % 16 + 17,
            i + 17
        ));
    }
    obj::import_obj(&obj, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh
}
fn minimum_edge(mesh: &PolyMesh) -> f64 {
    mesh.edges
        .values()
        .map(|e| {
            let [a, b] = e.vertices.map(|v| mesh.vertices[&v].map(f64::from));
            (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt()
        })
        .fold(f64::INFINITY, f64::min)
}
fn independent_vertex_target(mesh: &PolyMesh, v: VertexId) -> [f64; 3] {
    let faces: Vec<_> = mesh
        .faces
        .values()
        .filter(|f| f.vertices.contains(&v))
        .collect();
    let edges: Vec<_> = mesh
        .edges
        .values()
        .filter(|e| e.vertices.contains(&v))
        .collect();
    assert_eq!(faces.len(), 3);
    assert_eq!(edges.len(), 3);
    let n = 3.;
    std::array::from_fn(|k| {
        let face_mean = faces
            .iter()
            .map(|f| {
                f.vertices
                    .iter()
                    .map(|v| f64::from(mesh.vertices[v][k]))
                    .sum::<f64>()
                    / f.vertices.len() as f64
            })
            .sum::<f64>()
            / n;
        let midpoint_mean = edges
            .iter()
            .map(|e| {
                e.vertices
                    .iter()
                    .map(|v| f64::from(mesh.vertices[v][k]))
                    .sum::<f64>()
                    * 0.5
            })
            .sum::<f64>()
            / n;
        (face_mean + 2. * midpoint_mean) / n
    })
}
fn old_absolute_sum(mesh: &PolyMesh, v: VertexId) -> (usize, [f32; 3]) {
    let mut weights = BTreeMap::<VertexId, f64>::new();
    for face in mesh.faces.values().filter(|f| f.vertices.contains(&v)) {
        for &p in &face.vertices {
            *weights.entry(p).or_default() += (1. / face.vertices.len() as f64) / 9.;
        }
    }
    for edge in mesh.edges.values().filter(|e| e.vertices.contains(&v)) {
        for p in edge.vertices {
            *weights.entry(p).or_default() += 1. / 9.;
        }
    }
    let mut result = [0f32; 3];
    for (p, w) in &weights {
        for (k, value) in result.iter_mut().enumerate() {
            *value += mesh.vertices[p][k] * (*w as f32);
        }
    }
    (weights.len(), result)
}
#[test]
fn sixteen_corner_caps_and_nineteen_term_vertex_masks_round_once_with_the_original_error_bound() {
    let mesh = capped_collar();
    let original = mesh.clone();
    let tolerance = minimum_edge(&mesh) * 1e-5;
    let faces: Vec<_> = mesh.faces.keys().copied().collect();
    let mut old_sum_would_reject = false;
    for &v in mesh.vertices.keys() {
        let expected = independent_vertex_target(&mesh, v);
        let (count, old) = old_absolute_sum(&mesh, v);
        assert_eq!(count, 19);
        old_sum_would_reject |= (0..3).any(|k| (f64::from(old[k]) - expected[k]).abs() > tolerance);
    }
    assert!(
        old_sum_would_reject,
        "fixture must expose accumulated absolute-f32 stencil error"
    );
    for operation in [
        Operation::Subdivide {
            faces: faces.clone(),
        },
        Operation::SubdivideSemiSharp {
            faces: faces.clone(),
            decay: 0.25,
        },
    ] {
        let plan = plan(&mesh, &operation).unwrap();
        assert!(plan.positions.iter().all(|p| p.terms.is_empty()));
        let output = evaluate_reference(&plan).unwrap();
        for &v in mesh.vertices.keys() {
            let expected = independent_vertex_target(&mesh, v);
            for (k, &value) in output.vertices[&v].iter().enumerate() {
                assert!((f64::from(value) - expected[k]).abs() <= tolerance);
            }
        }
        let lower_center = output
            .vertices
            .values()
            .find(|p| p[0].abs() < 1e-7 && p[1].abs() < 1e-7 && p[2] == 2.)
            .unwrap();
        let upper_center = output
            .vertices
            .values()
            .find(|p| p[0].abs() < 1e-7 && p[1].abs() < 1e-7 && p[2] == 2.3)
            .unwrap();
        assert_eq!(lower_center[2], 2.);
        assert_eq!(upper_center[2], 2.3);
        assert_eq!(output.faces.len(), 96);
        validate(&output).unwrap();
    }
    assert_eq!(mesh, original);
}
#[test]
fn genuinely_unrepresentable_distant_collar_still_rejects_without_mutation() {
    let mut mesh = capped_collar();
    for p in mesh.vertices.values_mut() {
        p[2] += 1e6;
    }
    let original = mesh.clone();
    let error = plan(
        &mesh,
        &Operation::Subdivide {
            faces: mesh.faces.keys().copied().collect(),
        },
    )
    .unwrap_err()
    .to_string();
    assert!(
        error.contains("error bound") || error.contains("numeric audit"),
        "{error}"
    );
    assert_eq!(mesh, original);
}
