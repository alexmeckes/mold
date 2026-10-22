use mesh_model::{multi_sweep::*, *};
use std::collections::BTreeMap;
fn params() -> Params {
    Params {
        // Concave gasket section; supports more than elliptical cables.
        profile: vec![
            [-0.12, -0.08],
            [0.12, -0.08],
            [0.12, 0.08],
            [0.02, 0.08],
            [0.02, 0.02],
            [-0.12, 0.02],
        ],
        spans: vec![
            Span {
                control_points: [[0., 0., 0.], [0., 0., 1.], [0.2, 0., 2.], [1., 0., 3.]],
                segments: 16,
                scale: [[1., 1.], [1.2, 0.8], [0.8, 1.1], [1., 1.]],
                twist: [0., 0.1, 0.2, 0.3],
            },
            Span {
                control_points: [[1., 0., 3.], [1.8, 0., 4.], [2., 1., 4.5], [2., 2., 5.]],
                segments: 16,
                scale: [[1., 1.], [0.8, 1.1], [1.3, 0.9], [1.2, 1.]],
                twist: [0.3, 0.4, 0.5, 0.6],
            },
        ],
        up: [1., 0., 0.],
        capped: true,
        material: 7,
    }
}
fn closed(m: &PolyMesh) {
    let mut uses = BTreeMap::new();
    for f in m.faces.values() {
        for (a, b) in f.boundary_corner_pairs().unwrap() {
            let mut edge = [f.vertices[a], f.vertices[b]];
            edge.sort();
            *uses.entry(edge).or_insert(0) += 1;
        }
    }
    assert!(uses.values().all(|&n| n == 2));
}
#[test]
fn connected_nonplanar_concave_variable_section_and_twist() {
    let p = params();
    let out = build(&p).unwrap();
    validate(&out.mesh).unwrap();
    closed(&out.mesh);
    assert_eq!(out, build(&p).unwrap());
    assert_eq!(out.mesh.vertices.len(), 33 * 6);
    assert_eq!(out.roles["side_faces"].len(), 32 * 6);
    assert_eq!(out.roles["start_cap"].len(), 1);
    assert_eq!(out.roles["end_cap"].len(), 1);
    assert!(out.mesh.game_attributes.is_empty());
    for id in &out.roles["side_faces"] {
        let f = &out.mesh.faces[id];
        assert_eq!(f.material, 7);
        assert_eq!(f.quad_diagonal, Some(QuadDiagonal::ZeroTwo));
        assert!(
            f.corner_uvs
                .iter()
                .flatten()
                .all(|x| (0.0..=1.0).contains(x))
        );
    }
    // The shared span endpoint ring has four incident side faces per corner,
    // rather than duplicate disconnected coincident rings or a cap at the join.
    let seam_ring: Vec<_> = out
        .mesh
        .vertices
        .keys()
        .copied()
        .skip(16 * 6)
        .take(6)
        .collect();
    for v in seam_ring {
        assert_eq!(
            out.mesh
                .faces
                .values()
                .filter(|f| f.vertices.contains(&v))
                .count(),
            4
        );
    }
    let seams = out.mesh.edges.values().filter(|e| e.seam).count();
    assert_eq!(seams, 32 + 12);
}
#[test]
fn controls_are_cubic_scales_and_radian_twist_not_endpoint_only() {
    let mut p = params();
    p.spans.truncate(1);
    p.profile = vec![[0., 0.], [0.1, 0.], [0., 0.1]];
    p.spans[0].control_points = [[0., 0., 0.], [0., 0., 1.], [0., 0., 2.], [0., 0., 3.]];
    p.spans[0].scale = [[1., 1.], [2., 1.], [2., 1.], [1., 1.]];
    p.spans[0].twist = [0.; 4];
    let out = build(&p).unwrap();
    let vertices: Vec<_> = out.mesh.vertices.values().collect();
    assert!((vertices[8 * 3 + 1][0] - 0.175).abs() < 1e-6);
    assert_eq!(vertices[8 * 3 + 1][2], 1.5);
    p.spans[0].scale = [[1.; 2]; 4];
    p.spans[0].twist = [
        0.,
        std::f32::consts::FRAC_PI_2,
        std::f32::consts::FRAC_PI_2,
        0.,
    ];
    let out = build(&p).unwrap();
    let v = out.mesh.vertices.values().nth(8 * 3 + 1).unwrap();
    let angle = 3. * std::f32::consts::PI / 8.;
    assert!((v[0] - 0.1 * angle.cos()).abs() < 1e-6);
    assert!((v[1] - 0.1 * angle.sin()).abs() < 1e-6);
}
#[test]
fn flat_rectangle_and_open_sweep_have_expected_boundaries() {
    let mut p = params();
    p.capped = false;
    let out = build(&p).unwrap();
    assert!(out.roles["start_cap"].is_empty());
    assert!(out.roles["end_cap"].is_empty());
    let mut uses = BTreeMap::new();
    for f in out.mesh.faces.values() {
        for (a, b) in f.boundary_corner_pairs().unwrap() {
            let mut e = [f.vertices[a], f.vertices[b]];
            e.sort();
            *uses.entry(e).or_insert(0) += 1;
        }
    }
    assert_eq!(uses.values().filter(|&&n| n == 1).count(), 12);
}
#[test]
fn invalid_join_profile_scales_and_sampling_are_rejected() {
    let base = params();
    let mut cases = vec![];
    let mut p = base.clone();
    p.spans[1].control_points[0][0] += 0.1;
    cases.push(p);
    let mut p = base.clone();
    p.spans[1].control_points[1] = [1., 1., 3.];
    cases.push(p);
    let mut p = base.clone();
    p.spans[1].scale[0][0] = 2.;
    cases.push(p);
    let mut p = base.clone();
    p.spans[1].twist[0] = 0.;
    cases.push(p);
    let mut p = base.clone();
    p.profile.reverse();
    cases.push(p);
    let mut p = base.clone();
    p.profile = vec![[0., 0.], [1., 1.], [0., 1.], [1., 0.]];
    cases.push(p);
    let mut p = base.clone();
    p.profile[1] = p.profile[0];
    cases.push(p);
    let mut p = base.clone();
    p.spans[0].scale[1][0] = 0.;
    cases.push(p);
    let mut p = base.clone();
    p.spans[0].twist[1] = f32::INFINITY;
    cases.push(p);
    let mut p = base.clone();
    p.spans[0].segments = u32::MAX;
    cases.push(p);
    let mut p = base.clone();
    p.up = [0.; 3];
    cases.push(p);
    let mut p = base.clone();
    p.up = [0., 0., 1.];
    cases.push(p);
    let mut p = base.clone();
    p.spans[0].control_points[1] = p.spans[0].control_points[0];
    cases.push(p);
    for (i, p) in cases.into_iter().enumerate() {
        assert!(build(&p).is_err(), "invalid case {i}");
    }
    assert_eq!(base, params());
}
#[test]
fn represented_selfintersection_and_sampled_reversal_rejected() {
    let mut p = params();
    p.spans.truncate(1);
    p.spans[0].segments = 8;
    p.spans[0].control_points = [[0., 0., 0.], [0., 0., 4.], [0., 0., -4.], [0., 0., 1.]];
    assert!(build(&p).is_err());
    // Closed centerline through identical end rings creates unsupported contact.
    p.spans[0].control_points = [[0., 0., 0.], [0., 0., 2.], [2., 0., 0.], [0., 0., 0.]];
    p.spans[0].segments = 64;
    assert!(build(&p).is_err());
    // f32 representation cannot carry a tiny section at this translated origin.
    let mut p = params();
    for s in &mut p.spans {
        for cp in &mut s.control_points {
            for x in cp {
                *x += 1e20;
            }
        }
    }
    assert!(build(&p).is_err());
}
#[test]
fn operation_appends_without_losing_source_attributes_and_is_atomic() {
    let mut source = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Plane { size: [1., 1.] }),
        )
        .unwrap(),
    )
    .unwrap();
    for (&id, f) in &source.faces {
        source
            .game_attributes
            .uv1
            .insert(id, vec![[0.2, 0.3]; f.vertices.len()]);
        source
            .game_attributes
            .colors
            .insert(id, vec![[0.1, 0.2, 0.3, 1.]; f.vertices.len()]);
    }
    let mut p = params();
    for s in &mut p.spans {
        for cp in &mut s.control_points {
            cp[0] += 4.;
        }
    }
    let op = plan(&source, &Operation::MultiSweep { params: p.clone() }).unwrap();
    let out = evaluate_reference(&op).unwrap();
    validate(&out).unwrap();
    for (&id, f) in &source.faces {
        assert_eq!(&out.faces[&id], f);
        assert_eq!(
            out.game_attributes.uv1[&id],
            source.game_attributes.uv1[&id]
        );
        assert_eq!(
            out.game_attributes.colors[&id],
            source.game_attributes.colors[&id]
        );
    }
    assert_eq!(out.game_attributes.uv1.len(), source.faces.len());
    assert_eq!(op.output_roles["side_faces"].len(), 192);
    for f in &op.output_roles["faces"] {
        assert!(op.provenance.get(f).is_none_or(|p| p.is_empty()));
    }
    let unchanged = source.clone();
    p.spans[1].scale[0][0] = 0.;
    assert!(plan(&source, &Operation::MultiSweep { params: p }).is_err());
    assert_eq!(source, unchanged);
}
#[test]
fn coincident_path_endpoints_reject_even_for_disjoint_offset_sections() {
    let p = Params {
        profile: vec![[3., 0.], [3.1, 0.], [3.1, 0.1], [3., 0.1]],
        spans: vec![Span {
            control_points: [[0., 0., 0.], [0., 0., 30.], [30., 0., 0.], [0., 0., 0.]],
            segments: 128,
            scale: [[1.; 2]; 4],
            twist: [0., 0., 0., std::f32::consts::FRAC_PI_2],
        }],
        up: [1., 0., 0.],
        capped: true,
        material: 0,
    };
    // The planar centerline transports initial +X normal into final +Z;
    // final pi/2 twist puts the section's X offset on +Y. Start section is
    // x>=3,y<=.1,z=0; end section is x=0,y>=3,z>=-.1: they are disjoint.
    assert!(p.profile.iter().all(|v| v[0] >= 3. && v[1] <= 0.1));
    for start in &p.profile {
        for end in &p.profile {
            let distance_squared = start[0].powi(2) + (start[1] - end[0]).powi(2) + end[1].powi(2);
            assert!(distance_squared > 16.);
        }
    }
    let error = build(&p).unwrap_err().to_string();
    assert!(error.contains("distinct endpoints"), "{error}");
}
