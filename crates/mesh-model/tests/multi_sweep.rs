use mesh_model::{multi_sweep::*, *};
use std::collections::BTreeMap;
fn params() -> Params {
    Params {
        side_v_policy: SideVPolicy::default(),
        holes: vec![],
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
        side_v_policy: SideVPolicy::default(),
        holes: vec![],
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

fn hollow() -> Params {
    let mut p = params();
    p.profile = vec![[-0.2, -0.2], [0.2, -0.2], [0.2, 0.2], [-0.2, 0.2]];
    p.holes = vec![profile::ProfileHole {
        name: "bore".into(),
        shape: profile::ProfileShape::Rectangle {
            center: [0., 0.],
            size: [0.2, 0.2],
        },
    }];
    p
}
fn signed_volume(m: &PolyMesh) -> f64 {
    let mut volume = 0.;
    for f in m.faces.values() {
        for t in face_triangles(m, f).unwrap() {
            let [a, b, c] = t.map(|i| m.vertices[&f.vertices[i]].map(f64::from));
            volume += (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.;
        }
    }
    volume
}
#[test]
fn hollow_bent_variable_scale_twist_is_closed_and_has_named_walls() {
    let p = hollow();
    let out = build(&p).unwrap();
    closed(&out.mesh);
    validate(&out.mesh).unwrap();
    assert_eq!(out.roles["hole_bore_side_faces"].len(), 32 * 4);
    assert_eq!(out.roles["outer_side_faces"].len(), 32 * 4);
    assert_eq!(
        out.mesh.edges.values().filter(|e| e.seam).count(),
        32 * 2 + 16
    );
    for name in ["start_cap", "end_cap"] {
        let cap = &out.mesh.faces[&out.roles[name][0]];
        assert_eq!(cap.hole_starts, vec![4]);
        assert_eq!(cap.hole_names, vec!["bore"]);
        // Every cap triangle's centroid avoids the square bore in its own UV plane.
        for t in face_triangles(&out.mesh, cap).unwrap() {
            let q: [f32; 2] =
                std::array::from_fn(|k| t.iter().map(|&i| cap.corner_uvs[i][k]).sum::<f32>() / 3.);
            assert!(q[0].abs() >= 0.1 - 1e-6 || q[1].abs() >= 0.1 - 1e-6);
        }
    }
    let vertices: Vec<_> = out.mesh.vertices.values().collect();
    for ring in vertices.as_chunks::<8>().0 {
        let center: [f64; 3] =
            std::array::from_fn(|k| ring[..4].iter().map(|p| f64::from(p[k])).sum::<f64>() / 4.);
        for j in 0..4 {
            for k in 0..3 {
                assert!(
                    (f64::from(ring[7 - j][k])
                        - center[k]
                        - 0.5 * (f64::from(ring[j][k]) - center[k]))
                        .abs()
                        < 1e-6
                );
            }
            let thickness = (0..3)
                .map(|k| f64::from(ring[j][k] - ring[7 - j][k]).powi(2))
                .sum::<f64>()
                .sqrt();
            assert!(thickness > 0.08);
        }
    }
    assert!(signed_volume(&out.mesh) > 0.);
}
#[test]
fn two_bores_have_exact_straight_annular_volume_and_cap_area() {
    let mut p = hollow();
    p.spans.truncate(1);
    p.spans[0].control_points = [[0., 0., 0.], [0., 0., 1.], [0., 0., 2.], [0., 0., 3.]];
    p.spans[0].scale = [[1.; 2]; 4];
    p.spans[0].twist = [0.; 4];
    p.holes = [-0.1, 0.1]
        .iter()
        .enumerate()
        .map(|(i, &x)| profile::ProfileHole {
            name: format!("bore{i}"),
            shape: profile::ProfileShape::Rectangle {
                center: [x, 0.],
                size: [0.1, 0.2],
            },
        })
        .collect();
    let out = build(&p).unwrap();
    closed(&out.mesh);
    assert!((signed_volume(&out.mesh) - (0.16 - 0.04) * 3.).abs() < 1e-7);
    let f = &out.mesh.faces[&out.roles["end_cap"][0]];
    let area: f64 = face_triangles(&out.mesh, f)
        .unwrap()
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| f.corner_uvs[i].map(f64::from));
            ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() / 2.
        })
        .sum();
    assert!((area - 0.12).abs() < 1e-7);
    // Infinite +Z rays through both bores miss every represented triangle,
    // while an interior material ray crosses the two annular end caps.
    let vertices = &out.mesh.vertices;
    let ray_hits = |point: [f64; 2]| {
        out.mesh
            .faces
            .values()
            .flat_map(|f| {
                face_triangles(&out.mesh, f)
                    .unwrap()
                    .into_iter()
                    .map(move |t| t.map(|i| vertices[&f.vertices[i]].map(f64::from)))
            })
            .filter(|[a, b, c]| {
                let cross = |u: [f64; 2], v: [f64; 2]| u[0] * v[1] - u[1] * v[0];
                let ab = [b[0] - a[0], b[1] - a[1]];
                let ac = [c[0] - a[0], c[1] - a[1]];
                let ap = [point[0] - a[0], point[1] - a[1]];
                let determinant = cross(ab, ac);
                if determinant.abs() < 1e-12 {
                    return false;
                }
                let u = cross(ap, ac) / determinant;
                let v = cross(ab, ap) / determinant;
                u >= -1e-9 && v >= -1e-9 && u + v <= 1. + 1e-9
            })
            .count()
    };
    assert_eq!(ray_hits([-0.1, 0.013]), 0);
    assert_eq!(ray_hits([0.1, 0.013]), 0);
    assert_eq!(ray_hits([0.003, 0.017]), 2);
}
#[test]
fn holes_reject_outside_intersections_and_budget_without_mutation() {
    let base = hollow();
    for center in [[0.3, 0.], [0.15, 0.]] {
        let mut p = base.clone();
        p.holes[0].shape = profile::ProfileShape::Rectangle {
            center,
            size: [0.2, 0.2],
        };
        let saved = p.clone();
        assert!(build(&p).is_err());
        assert_eq!(p, saved);
    }
    let mut p = base.clone();
    p.holes.push(p.holes[0].clone());
    p.holes[1].name = "overlap".into();
    assert!(build(&p).is_err());
    let mut p = base;
    p.spans[0].segments = 128;
    p.spans[1].segments = 128;
    p.holes[0].shape = profile::ProfileShape::Circle {
        center: [0., 0.],
        radius: 0.1,
        segments: 64,
    };
    assert!(build(&p).is_err());
}
#[test]
fn legacy_serialized_sweep_has_identical_mesh_when_holes_omitted() {
    let p = params();
    let value = serde_json::to_value(&p).unwrap();
    assert!(value.get("holes").is_none());
    let decoded: Params = serde_json::from_value(value).unwrap();
    assert_eq!(build(&p).unwrap().mesh, build(&decoded).unwrap().mesh);
}

#[test]
fn side_v_station_index_global_unequal_spans_preserves_everything_else() {
    let mut p = hollow();
    p.spans[1].segments = 8;
    let legacy = build(&p).unwrap();
    p.side_v_policy = SideVPolicy::StationIndex;
    let indexed = build(&p).unwrap();
    assert_eq!(legacy.roles, indexed.roles);
    let mut restored = indexed.mesh.clone();
    let mut changed = false;
    // Both loops contain four edges, and two spans share one station at 16/24.
    for role in ["outer_side_faces", "hole_bore_side_faces"] {
        let faces = &indexed.roles[role];
        assert_eq!(faces.len(), 24 * 4);
        for (j, id) in faces.iter().enumerate() {
            let interval = j / 4;
            let expected = [
                (interval as f64 / 24.) as f32,
                (interval as f64 / 24.) as f32,
                ((interval + 1) as f64 / 24.) as f32,
                ((interval + 1) as f64 / 24.) as f32,
            ];
            let a = &indexed.mesh.faces[id];
            let b = &legacy.mesh.faces[id];
            for (k, &exp) in expected.iter().enumerate() {
                assert_eq!(a.corner_uvs[k][1].to_bits(), exp.to_bits());
                assert_eq!(a.corner_uvs[k][0].to_bits(), b.corner_uvs[k][0].to_bits());
                changed |= a.corner_uvs[k][1] != b.corner_uvs[k][1];
            }
            restored.faces.get_mut(id).unwrap().corner_uvs = b.corner_uvs.clone();
        }
    }
    assert!(changed);
    // Whole-mesh equality also covers caps, coordinates, channels, edge flags,
    // holes, material, shading, triangulation and all non-V data.
    assert_eq!(restored, legacy.mesh);
    closed(&indexed.mesh);
}

#[test]
fn side_v_policy_default_serde_and_direct_operation_contract() {
    let p = params();
    let legacy = serde_json::to_value(&p).unwrap();
    assert!(legacy.get("side_v_policy").is_none());
    let mut explicit = legacy.clone();
    explicit["side_v_policy"] = serde_json::json!("chord_distance");
    let decoded: Params = serde_json::from_value(explicit).unwrap();
    assert_eq!(serde_json::to_value(&decoded).unwrap(), legacy);
    assert_eq!(build(&decoded).unwrap().mesh, build(&p).unwrap().mesh);
    let mut opt_in = legacy.clone();
    opt_in["side_v_policy"] = serde_json::json!("station_index");
    let operation: Operation = serde_json::from_value(
        serde_json::json!({"kind":"multi_sweep","parameters":{"params":opt_in}}),
    )
    .unwrap();
    let direct_plan = plan(&PolyMesh::default(), &operation).unwrap();
    let direct_mesh = evaluate_reference(&direct_plan).unwrap();
    let Operation::MultiSweep { params } = operation else {
        panic!("wrong operation")
    };
    assert_eq!(params.side_v_policy, SideVPolicy::StationIndex);
    assert_eq!(direct_mesh, build(&params).unwrap().mesh);
    assert_eq!(
        serde_json::to_value(&params).unwrap()["side_v_policy"],
        "station_index"
    );
    let mut invalid = legacy;
    invalid["side_v_policy"] = serde_json::json!("station_parameter_guess");
    assert!(serde_json::from_value::<Params>(invalid).is_err());
}
