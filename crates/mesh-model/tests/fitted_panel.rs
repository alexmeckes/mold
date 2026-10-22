use mesh_model::{fitted_panel::*, *};
use std::collections::BTreeSet;

fn create(mesh: &PolyMesh, size: [f32; 2], divisions: [u32; 2], z: f32, material: u32) -> PolyMesh {
    evaluate_reference(
        &plan(
            mesh,
            &Operation::Game(game::GameOperation::Create {
                surface: game::Surface::Grid { size, divisions },
                origin: [0., 0., z],
                material,
            }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn fixture(curved: bool) -> (PolyMesh, Vec<FaceId>, Vec<FaceId>) {
    let mut m = create(&PolyMesh::default(), [4., 4.], [8, 2], 0., 0);
    if curved {
        for v in m.vertices.values_mut() {
            v[2] = -0.15 * v[0] * v[0];
        }
        for f in m.faces.values_mut() {
            f.shading = FaceShading::Smooth;
        }
    }
    let target = m.faces.keys().copied().collect::<Vec<_>>();
    let m = create(&m, [1.6, 1.4], [4, 2], 2., 7);
    let faces = m
        .faces
        .keys()
        .filter(|f| !target.contains(f))
        .copied()
        .collect();
    (m, faces, target)
}
fn params() -> Params {
    Params {
        projection: conform::Projection::Directional {
            direction: [0., 0., -1.],
        },
        max_distance: 4.,
        clearance: 0.08,
        minimum_separation: 0.04,
        thickness: 0.12,
        normal_policy: conform::NormalPolicy::InterpolatedSmooth,
        ambiguity: conform::AmbiguityPolicy::Reject,
        material: 9,
    }
}
fn operation(faces: &[FaceId], target: &[FaceId], params: Params) -> Operation {
    Operation::FittedPanel {
        faces: faces.to_vec(),
        target_faces: target.to_vec(),
        params,
    }
}
#[test]
fn curved_fit_preserves_varying_corner_channels_and_builds_closed_rims() {
    let (mut m, faces, target) = fixture(true);
    for (fi, id) in faces.iter().enumerate() {
        let f = m.faces.get_mut(id).unwrap();
        f.corner_uvs = (0..4)
            .map(|i| [fi as f32 + i as f32 / 7., i as f32 / 5.])
            .collect();
        m.game_attributes.uv1.insert(
            *id,
            (0..4)
                .map(|i| [fi as f32 / 19. + i as f32 / 13., i as f32 / 11.])
                .collect(),
        );
        m.game_attributes.colors.insert(
            *id,
            (0..4)
                .map(|i| [fi as f32 / 9., i as f32 / 4., 0.2, 1.])
                .collect(),
        );
    }
    let original = m.clone();
    let p = params();
    let plan = plan(&m, &operation(&faces, &target, p.clone())).unwrap();
    let out = evaluate_reference(&plan).unwrap();
    let report = inspect(&m, &faces, &target, &p).unwrap();
    assert_eq!(m, original);
    for f in &target {
        assert_eq!(out.faces[f], m.faces[f]);
        for v in &m.faces[f].vertices {
            assert_eq!(out.vertices[v], m.vertices[v]);
        }
    }
    assert!(report.minimum_separation_lower_bound >= p.minimum_separation as f64);
    assert!(report.minimum_separation_lower_bound <= report.minimum_separation_upper_bound);
    let panel_faces = &plan.output_roles["faces"];
    let panel = game::extract(&out, panel_faces, game::RegionCap::Open).unwrap();
    assert!(
        queries::evaluate(&panel, &queries::Query::BoundaryLoops {})
            .unwrap()
            .boundary_loops
            .is_empty()
    );
    spatial::reject_intersections(&out).unwrap();
    // Independent analytic hit heights: target is piecewise linear in x.
    for contact in &report.contacts {
        let x = contact.source[0] as f64;
        let lo = (x / 0.5).floor() * 0.5;
        let hi = lo + 0.5;
        let t = (x - lo) / (hi - lo);
        let z = -0.15 * ((1. - t) * lo * lo + t * hi * hi);
        assert!((contact.hit.point[0] - x).abs() < 1e-6);
        assert!((contact.hit.point[2] - z).abs() < 1e-6);
        for k in 0..3 {
            assert!(
                (contact.near[k] as f64
                    - contact.hit.point[k]
                    - contact.hit.normal[k] * p.clearance as f64)
                    .abs()
                    < 2e-6
            );
            assert!(
                (contact.far[k] as f64
                    - contact.near[k] as f64
                    - contact.hit.normal[k] * p.thickness as f64)
                    .abs()
                    < 2e-6
            );
        }
        assert!((contact.achieved_thickness - p.thickness as f64).abs() < 2e-6);
    }
    for (&front, &back) in faces.iter().zip(&plan.output_roles["back"]) {
        assert_eq!(out.faces[&front].corner_uvs, m.faces[&front].corner_uvs);
        assert_eq!(
            out.game_attributes.uv1[&front],
            m.game_attributes.uv1[&front]
        );
        assert_eq!(
            out.game_attributes.colors[&front],
            m.game_attributes.colors[&front]
        );
        assert_eq!(
            out.faces[&back].corner_uvs,
            m.faces[&front]
                .corner_uvs
                .iter()
                .rev()
                .copied()
                .collect::<Vec<_>>()
        );
        assert_eq!(
            out.game_attributes.uv1[&back],
            m.game_attributes.uv1[&front]
                .iter()
                .rev()
                .copied()
                .collect::<Vec<_>>()
        );
        assert_eq!(
            out.game_attributes.colors[&back],
            m.game_attributes.colors[&front]
                .iter()
                .rev()
                .copied()
                .collect::<Vec<_>>()
        );
    }
    for rim in &plan.output_roles["rim"] {
        let f = &out.faces[rim];
        assert_eq!(f.material, 9);
        assert_eq!(out.game_attributes.uv1[rim], f.corner_uvs);
        assert!(f.corner_uvs[1][0] > f.corner_uvs[0][0]);
        assert!((f.corner_uvs[2][1] - p.thickness).abs() < 1e-6);
        let colors = &out.game_attributes.colors[rim];
        let parent = plan.provenance[rim][0];
        let owner = &m.faces[&parent];
        for (i, color) in colors.iter().enumerate().take(2) {
            let corner = owner
                .vertices
                .iter()
                .position(|v| *v == f.vertices[i])
                .unwrap();
            assert_eq!(*color, m.game_attributes.colors[&parent][corner]);
        }
        assert_eq!(colors[0], colors[3]);
        assert_eq!(colors[1], colors[2]);
        assert_ne!(colors[0], colors[1]);
        let ids = f.vertices.iter().copied().collect::<BTreeSet<_>>();
        assert!(
            out.edges
                .values()
                .filter(|e| e.vertices.iter().all(|v| ids.contains(v)))
                .all(|e| e.seam)
        );
    }
}
#[test]
fn planar_separation_bounds_and_explicit_policies() {
    let (m, faces, target) = fixture(false);
    let p = params();
    let r = inspect(&m, &faces, &target, &p).unwrap();
    assert!((r.minimum_separation_lower_bound - p.clearance as f64).abs() < 1e-6);
    for c in &r.contacts {
        assert!((c.near[2] - p.clearance).abs() < 1e-6);
        assert!((c.far[2] - p.clearance - p.thickness).abs() < 1e-6);
    }
    let mut bad = p.clone();
    bad.max_distance = 0.01;
    assert!(
        plan(&m, &operation(&faces, &target, bad))
            .unwrap_err()
            .to_string()
            .contains("missed vertex")
    );
    let mut bad = p.clone();
    bad.projection = conform::Projection::Directional {
        direction: [0., 0., 0.],
    };
    assert!(plan(&m, &operation(&faces, &target, bad)).is_err());
    let mut bad = p.clone();
    bad.minimum_separation = p.clearance + 0.01;
    assert!(plan(&m, &operation(&faces, &target, bad)).is_err());
    let mut nearest = p;
    nearest.projection = conform::Projection::Nearest;
    inspect(&m, &faces, &target, &nearest).unwrap();
    assert!(plan(&m, &operation(&faces[..1], &target, params())).is_err());
}
#[test]
fn positive_nonintersecting_sidewall_gap_below_required_separation_rejects() {
    let (m, faces, mut target) = fixture(false);
    // Add a separate narrow vertical target sheet 0.03 from the panel rim.
    // It lies outside every projection ray and still constrains the full panel.
    let mut m = create(&m, [0.12, 0.1], [1, 1], 3., 5);
    let guard = *m.faces.keys().last().unwrap();
    let vs = m.faces[&guard].vertices.clone();
    for (i, &v) in vs.iter().enumerate() {
        let pos = m.vertices.get_mut(&v).unwrap();
        let xy = [
            [0.83, -0.2, 0.06],
            [0.83, 0.2, 0.06],
            [0.83, 0.2, 0.22],
            [0.83, -0.2, 0.22],
        ];
        *pos = xy[i];
    }
    target.push(guard);
    validate(&m).unwrap();
    let e = plan(&m, &operation(&faces, &target, params()))
        .unwrap_err()
        .to_string();
    assert!(e.contains("minimum_separation certificate failed"), "{e}");
    // Moving the guard into the represented sidewall must instead produce an
    // exact intersection witness, including contact in the sidewall interior.
    for v in vs {
        m.vertices.get_mut(&v).unwrap()[0] = 0.8;
    }
    assert!(matches!(
        plan(&m, &operation(&faces, &target, params())).unwrap_err(),
        ModelError::Intersection { .. }
    ));
}
#[test]
fn concave_fold_and_oppositely_wound_source_reject() {
    let (mut m, faces, target) = fixture(false);
    for (&v, pos) in m.vertices.iter_mut() {
        if target.iter().any(|f| m.faces[f].vertices.contains(&v)) {
            pos[2] = 0.8 * pos[0].abs();
        }
    }
    let mut p = params();
    p.thickness = 1.8;
    p.normal_policy = conform::NormalPolicy::HitTriangle;
    p.ambiguity = conform::AmbiguityPolicy::Canonical;
    assert!(plan(&m, &operation(&faces, &target, p)).is_err());
    let (mut m, faces, target) = fixture(false);
    for f in &faces {
        let f = m.faces.get_mut(f).unwrap();
        f.vertices.reverse();
        f.corner_uvs.reverse();
    }
    let e = plan(&m, &operation(&faces, &target, params()))
        .unwrap_err()
        .to_string();
    assert!(e.contains("opposes target normal"), "{e}");
}

#[test]
fn distant_noncollapsing_f32_panel_rejects_inaccurate_clearance_and_thickness() {
    let (mut m, faces, target) = fixture(false);
    for pos in m.vertices.values_mut() {
        pos[2] += 1_000_000.;
    }
    let mut p = params();
    p.max_distance = 1_000_000.;
    p.clearance = 0.085;
    p.thickness = 0.04;
    p.minimum_separation = 0.01;
    p.normal_policy = conform::NormalPolicy::HitTriangle;
    p.ambiguity = conform::AmbiguityPolicy::Canonical;
    // Before the local audit this produced a valid closed mesh with near=.0625,
    // far=.125 and actual thickness=.0625: 56.25% error despite no intersections.
    let error = inspect(&m, &faces, &target, &p).unwrap_err().to_string();
    assert!(error.contains("local offset audit failed"), "{error}");
}
