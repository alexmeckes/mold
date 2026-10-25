//! Independent contracts for authored paths on selected source patches.
use mesh_model::{
    authored_surface_profiles::{self, Node, Params, Path, Section},
    quad_profile_network::WallKnot,
    *,
};
use std::collections::{BTreeMap, BTreeSet};

fn source(curved: bool) -> PolyMesh {
    let mut obj = String::new();
    for y in -4..=4 {
        for x in -4..=4 {
            let z = if curved { f64::from(x * x) / 32. } else { 0. };
            obj.push_str(&format!("v {} {} {z}\n", x * 2, y * 2));
        }
    }
    for y in 0..8 {
        for x in 0..8 {
            let a = y * 9 + x + 1;
            obj.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 10, a + 9));
        }
    }
    let mut mesh = obj::import_obj(&obj, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for (id, face) in &mut mesh.faces {
        face.material = 7;
        face.shading = FaceShading::Smooth;
        face.corner_uvs = face
            .vertices
            .iter()
            .map(|v| {
                let p = mesh.vertices[v];
                [p[0] / 16. + 0.5, p[1] / 16. + 0.5]
            })
            .collect();
        mesh.game_attributes
            .uv1
            .insert(*id, face.corner_uvs.clone());
        mesh.game_attributes.colors.insert(
            *id,
            face.corner_uvs
                .iter()
                .map(|uv| [uv[0], uv[1], 0.25, 1.])
                .collect(),
        );
    }
    mesh
}
fn params() -> Params {
    Params {
        nodes: [-2.25, 2.25]
            .into_iter()
            .map(|x| Node {
                position: [x, 0.375, 0.],
                radius: 0.,
                width: None,
                floor_width: None,
                depth: None,
            })
            .collect(),
        paths: vec![Path {
            nodes: vec![0, 1],
            closed: false,
        }],
        section: Section {
            width: 0.625,
            floor_width: 0.375,
            depth: 0.25,
            wall_profile: vec![WallKnot {
                offset: 0.125,
                depth: 0.125,
            }],
            floor_collar: 0.125,
            shoulder_collar: 0.25,
            max_displacement: 0.5,
        },
        turn_segments: 2,
        direction: [0., 0., 1.],
        max_normal_angle_degrees: 30.,
        max_source_deviation: 0.25,
    }
}
fn all_faces(mesh: &PolyMesh) -> Vec<FaceId> {
    mesh.faces.keys().copied().collect()
}
fn selected_patch(mesh: &PolyMesh) -> Vec<FaceId> {
    mesh.faces
        .iter()
        .filter(|(_, f)| {
            f.vertices.iter().all(|v| {
                let p = mesh.vertices[v];
                p[0].abs() <= 6. && p[1].abs() <= 6.
            })
        })
        .map(|(id, _)| *id)
        .collect()
}
fn selected_incidence(mesh: &PolyMesh, faces: &[FaceId]) -> BTreeMap<[VertexId; 2], usize> {
    let mut incidence = BTreeMap::new();
    for face in faces {
        let f = &mesh.faces[face];
        for i in 0..f.vertices.len() {
            let mut pair = [f.vertices[i], f.vertices[(i + 1) % f.vertices.len()]];
            pair.sort();
            *incidence.entry(pair).or_default() += 1;
        }
    }
    incidence
}

#[test]
fn true_oblique_projection_preserves_authored_tangent_coordinates_and_normal_depth() {
    // An orthonormal frame with all three normal components nonzero; this is
    // neither an axis permutation nor a comparison against another planner run.
    let x = [0.48, 0.64, -0.6];
    let y = [-0.8, 0.6, 0.];
    let n = [0.36, 0.48, 0.8];
    let rotate = |p: [f64; 3]| std::array::from_fn(|k| x[k] * p[0] + y[k] * p[1] + n[k] * p[2]);
    let mut mesh = source(false);
    for position in mesh.vertices.values_mut() {
        *position = rotate(position.map(f64::from)).map(|v| v as f32);
    }
    let mut p = params();
    // Broad physical bands leave the existing global f32 feature bound
    // meaningful after source and generated positions enter this oblique frame.
    p.section.width *= 2.;
    p.section.floor_width *= 2.;
    p.section.floor_collar *= 2.;
    p.section.shoulder_collar *= 2.;
    p.section.depth *= 2.;
    p.section.max_displacement *= 2.;
    for knot in &mut p.section.wall_profile {
        knot.offset *= 2.;
        knot.depth *= 2.;
    }
    for (node, longitudinal) in p.nodes.iter_mut().zip([17., -23.]) {
        node.position = rotate([node.position[0], node.position[1], longitudinal]);
    }
    p.direction = n;
    let plan = authored_surface_profiles::build(&mesh, &all_faces(&mesh), &p).unwrap();
    let out = evaluate_reference(&plan).unwrap();
    validate(&out).unwrap();
    assert_eq!(plan.vertex_roles["path_samples"].len(), 2);
    let mut tangent_x = Vec::new();
    for id in &plan.vertex_roles["path_samples"] {
        let position = out.vertices[id].map(f64::from);
        let project = |axis: [f64; 3]| (0..3).map(|k| axis[k] * position[k]).sum::<f64>();
        tangent_x.push(project(x));
        assert!((project(y) - 0.375).abs() < 3e-6);
        assert!((project(n) - p.section.depth).abs() < 3e-6);
    }
    tangent_x.sort_by(f64::total_cmp);
    for (actual, expected) in tangent_x.into_iter().zip([-2.25, 2.25]) {
        assert!((actual - expected).abs() < 3e-6);
    }
}

#[test]
fn selected_patch_keeps_attached_exterior_and_marked_perimeter_exact() {
    let mut mesh = source(true);
    let faces = selected_patch(&mesh);
    assert_eq!(faces.len(), 36);
    let incidence = selected_incidence(&mesh, &faces);
    for edge in mesh.edges.values_mut() {
        let mut pair = edge.vertices;
        pair.sort();
        if incidence.get(&pair) == Some(&1) {
            edge.seam = true;
            edge.crease = 0.75;
        }
    }
    let plan = authored_surface_profiles::build(&mesh, &faces, &params()).unwrap();
    let out = evaluate_reference(&plan).unwrap();
    validate(&out).unwrap();
    let selected = faces.iter().copied().collect::<BTreeSet<_>>();
    for (id, face) in mesh.faces.iter().filter(|(id, _)| !selected.contains(id)) {
        assert_eq!(&out.faces[id], face);
        assert_eq!(out.game_attributes.uv1[id], mesh.game_attributes.uv1[id]);
        assert_eq!(
            out.game_attributes.colors[id],
            mesh.game_attributes.colors[id]
        );
        for v in &face.vertices {
            assert_eq!(out.vertices[v], mesh.vertices[v]);
        }
    }
    for (id, edge) in &mesh.edges {
        let mut pair = edge.vertices;
        pair.sort();
        if incidence.get(&pair) == Some(&1) {
            assert_eq!(&out.edges[id], edge);
        }
    }
}

#[test]
fn interior_seam_and_crease_reject_before_retiring_source_fields() {
    let original = source(false);
    let faces = selected_patch(&original);
    let incidence = selected_incidence(&original, &faces);
    let interior = *original
        .edges
        .iter()
        .find(|(_, edge)| {
            let mut pair = edge.vertices;
            pair.sort();
            incidence.get(&pair) == Some(&2)
        })
        .unwrap()
        .0;
    for seam in [true, false] {
        let mut mesh = original.clone();
        let edge = mesh.edges.get_mut(&interior).unwrap();
        if seam {
            edge.seam = true;
        } else {
            edge.crease = 0.75;
        }
        let before = mesh.clone();
        let error = authored_surface_profiles::build(&mesh, &faces, &params())
            .unwrap_err()
            .to_string();
        assert!(error.contains("marked edges"), "{error}");
        assert_eq!(mesh, before);
    }
}

#[test]
fn source_angle_and_zero_depth_deviation_bounds_have_independent_rejections() {
    let mesh = source(true);
    let faces = all_faces(&mesh);
    let p = params();
    authored_surface_profiles::build(&mesh, &faces, &p).unwrap();
    let before = mesh.clone();
    let mut steep = p.clone();
    steep.max_normal_angle_degrees = 1.;
    let error = authored_surface_profiles::build(&mesh, &faces, &steep)
        .unwrap_err()
        .to_string();
    assert!(error.contains("normal angle"), "{error}");
    let mut tight = p;
    tight.max_source_deviation = 1e-9;
    let error = authored_surface_profiles::build(&mesh, &faces, &tight)
        .unwrap_err()
        .to_string();
    assert!(error.contains("max_source_deviation"), "{error}");
    assert_eq!(mesh, before);
}
