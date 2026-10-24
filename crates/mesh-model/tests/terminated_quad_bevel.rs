use mesh_model::{terminated_quad_bevel::*, *};
use std::collections::{BTreeMap, BTreeSet};
fn strip() -> (PolyMesh, Vec<EdgeId>) {
    strip_spans(12)
}
fn strip_spans(spans: i32) -> (PolyMesh, Vec<EdgeId>) {
    let mut text = String::new();
    for y in -1..spans + 2 {
        for x in [-2f64, 0., 2.] {
            text.push_str(&format!("v {x} {y} {}\n", -x.abs()));
        }
    }
    for y in 0..spans + 2 {
        for x in 0..2 {
            let a = y * 3 + x + 1;
            text.push_str(&format!("f {} {} {} {}\n", a, a + 1, a + 4, a + 3));
        }
    }
    let mut m = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for (&id, f) in &mut m.faces {
        f.material = 4;
        f.shading = FaceShading::Smooth;
        m.game_attributes.uv1.insert(id, f.corner_uvs.clone());
        m.game_attributes
            .colors
            .insert(id, vec![[0.2, 0.4, 0.6, 1.]; 4]);
    }
    let e = m
        .edges
        .iter()
        .filter_map(|(id, e)| {
            e.vertices
                .iter()
                .all(|v| m.vertices[v][0] == 0. && (0. ..=spans as f32).contains(&m.vertices[v][1]))
                .then_some(*id)
        })
        .collect();
    (m, e)
}
fn params() -> Params {
    Params {
        width: 0.3,
        profile: (0..7)
            .map(|i| {
                let t = f64::from(i) / 6.;
                [(1. - t).powi(2), t * t]
            })
            .collect(),
        start_length: 5.,
        end_length: 5.,
        start_poles: vec![2.0.into(), 4.0.into()],
        end_poles: vec![2.0.into(), 4.0.into()],
    }
}
#[test]
fn distributed_termination_is_connected_all_quads_with_actual_five_three_poles() {
    let (s, e) = strip();
    let p = build(&s, &e, &params()).unwrap();
    let m = evaluate_reference(&p).unwrap();
    for (&id, face) in &s.faces {
        if face.vertices.iter().all(|v| s.vertices[v][1] <= 0.)
            || face.vertices.iter().all(|v| s.vertices[v][1] >= 12.)
        {
            assert_eq!(&m.faces[&id], face);
            assert_eq!(
                m.game_attributes.uv1.get(&id),
                s.game_attributes.uv1.get(&id)
            );
            assert_eq!(
                m.game_attributes.colors.get(&id),
                s.game_attributes.colors.get(&id)
            );
        }
    }
    validate(&m).unwrap();
    assert!(m.faces.values().all(|f| f.vertices.len() == 4));
    for (role, valence) in [("poles_five", 5), ("poles_three", 3)] {
        assert_eq!(p.vertex_roles[role].len(), 4);
        for v in &p.vertex_roles[role] {
            assert_eq!(
                m.edges.values().filter(|e| e.vertices.contains(v)).count(),
                valence,
                "{role} {v:?}"
            );
        }
    }
    let y = p.vertex_roles["poles_five"]
        .iter()
        .map(|v| m.vertices[v][1] as i32)
        .collect::<BTreeSet<_>>();
    assert_eq!(y, BTreeSet::from([2, 4, 8, 10]));
    let mut seen = BTreeSet::new();
    let mut pending = vec![*m.faces.keys().next().unwrap()];
    while let Some(id) = pending.pop() {
        if seen.insert(id) {
            let f = &m.faces[&id];
            for (&other, g) in &m.faces {
                if f.vertices.iter().any(|v| g.vertices.contains(v)) && !seen.contains(&other) {
                    pending.push(other);
                }
            }
        }
    }
    assert_eq!(seen.len(), m.faces.len());
    for i in 0..7 {
        let vertices = &p.vertex_roles[&format!("profile_{i}")];
        assert!(!vertices.is_empty());
    }
    for v in &p.vertex_roles["rail_left"] {
        let q = m.vertices[v];
        let setback = (q[0].abs() as f64) * 2f64.sqrt();
        let w = 0.3
            * (f64::from(q[1]) / 5.)
                .min((12. - f64::from(q[1])) / 5.)
                .min(1.);
        assert!((setback - w).abs() < 1e-7);
    }
    assert!(
        m.faces
            .values()
            .all(|f| f.material == 4 && f.shading == FaceShading::Smooth)
    );
    assert_eq!(m.game_attributes.uv1.len(), m.faces.len());
    assert_eq!(m.game_attributes.colors.len(), m.faces.len());
    assert!(
        m.game_attributes
            .colors
            .values()
            .flatten()
            .all(|c| *c == [0.2, 0.4, 0.6, 1.])
    );
    let incidence = m
        .faces
        .values()
        .flat_map(|f| {
            (0..4).map(|i| {
                let mut p = [f.vertices[i], f.vertices[(i + 1) % 4]];
                p.sort();
                p
            })
        })
        .fold(BTreeMap::new(), |mut counts, e| {
            *counts.entry(e).or_insert(0) += 1;
            counts
        });
    assert!(incidence.values().all(|n| *n <= 2));
}
#[test]
fn bounds_reject_missing_unordered_overlapping_and_unresolvable_poles() {
    let (s, e) = strip();
    for change in 0..6 {
        let mut p = params();
        match change {
            0 => p.start_poles.clear(),
            1 => p.start_poles = vec![4.0.into(), 2.0.into()],
            2 => p.start_poles = vec![2.0.into(), 3.0.into()],
            3 => p.start_poles[0] = 2.5.into(),
            4 => p.start_length = 8.,
            _ => p.width = 2.,
        };
        assert!(build(&s, &e, &p).is_err(), "case {change}");
    }
}

#[test]
fn termination_continues_through_shell_then_subdivision() {
    let (s, e) = strip();
    let mut controls = params();
    controls.width = 1.;
    let mut m = evaluate_reference(&build(&s, &e, &controls).unwrap()).unwrap();
    for v in m.vertices.values_mut() {
        v[1] -= 6.;
    }
    let shell = evaluate_reference(
        &plan(
            &m,
            &Operation::QuadShell {
                faces: m.faces.keys().copied().collect(),
                params: quad_shell::QuadShellParams {
                    thickness: 0.15,
                    placement: variable_shell::ShellPlacement::Outward,
                    weights: vec![],
                },
            },
        )
        .unwrap(),
    )
    .unwrap();
    validate(&shell).unwrap();
    assert!(shell.faces.values().all(|f| f.vertices.len() == 4));
    for edge in shell.edges.values() {
        assert_eq!(
            shell
                .faces
                .values()
                .filter(|f| f.vertices.contains(&edge.vertices[0])
                    && f.vertices.contains(&edge.vertices[1]))
                .count(),
            2
        );
    }
    let divided = evaluate_reference(
        &plan(
            &shell,
            &Operation::Subdivide {
                faces: shell.faces.keys().copied().collect(),
            },
        )
        .unwrap(),
    )
    .unwrap();
    validate(&divided).unwrap();
    assert!(divided.faces.values().all(|f| f.vertices.len() == 4));
}
#[test]
fn termination_policies_precision_and_malformed_sources_are_bounded() {
    let (mut s, e) = strip();
    let transverse = *s
        .edges
        .iter()
        .find(|(_, edge)| {
            edge.vertices.iter().all(|v| s.vertices[v][1] == 6.)
                && edge.vertices.iter().any(|v| s.vertices[v][0] == 0.)
        })
        .unwrap()
        .0;
    s.edges.get_mut(&transverse).unwrap().crease = 0.6;
    s.edges.get_mut(&transverse).unwrap().seam = true;
    let p = build(&s, &e, &params()).unwrap();
    let outer = s.edges[&transverse]
        .vertices
        .iter()
        .find(|v| s.vertices[v][0] != 0.)
        .unwrap();
    assert!(
        p.topology
            .edges
            .values()
            .any(|e| e.vertices.contains(outer) && e.crease == 0.6 && e.seam)
    );
    s.edges.get_mut(&e[0]).unwrap().seam = true;
    assert!(build(&s, &e, &params()).is_err());
    s.edges.get_mut(&e[0]).unwrap().seam = false;
    let before = s.clone();
    let mut tiny = params();
    tiny.width = 1e-14;
    assert!(build(&s, &e, &tiny).is_err());
    assert_eq!(s, before);
    let mut bad = s.clone();
    bad.vertices.remove(&bad.edges[&e[0]].vertices[0]);
    assert!(build(&bad, &e, &params()).is_err());
    let mut shifted = s.clone();
    for v in shifted.vertices.values_mut() {
        v[0] += 1e7;
    }
    assert!(build(&shifted, &e, &params()).is_err());
}
#[test]
fn opposing_pole_pairs_must_not_share_a_three_valent_pole() {
    let (s, e) = strip();
    let shortened = e
        .iter()
        .filter(|id| s.edges[id].vertices.iter().all(|v| s.vertices[v][1] <= 10.))
        .copied()
        .collect::<Vec<_>>();
    assert!(build(&s, &shortened, &params()).is_err());
}
#[test]
fn every_supported_profile_size_has_exact_pole_valences_and_quad_cells() {
    let (s, e) = strip_spans(36);
    for samples in (3..=17).step_by(2) {
        let count = (samples - 3) / 2;
        let poles = (1..=count)
            .map(|i| ((2 * i) as f64).into())
            .collect::<Vec<_>>();
        let p = Params {
            width: 0.3,
            profile: (0..samples)
                .map(|i| {
                    let t = i as f64 / (samples - 1) as f64;
                    [(1. - t).powi(2), t * t]
                })
                .collect(),
            start_length: 15.,
            end_length: 15.,
            start_poles: poles.clone(),
            end_poles: poles,
        };
        let out = build(&s, &e, &p).unwrap();
        assert!(out.topology.faces.values().all(|f| f.vertices.len() == 4));
        for (role, valence) in [("poles_five", 5), ("poles_three", 3)] {
            assert_eq!(out.vertex_roles[role].len(), 2 * count);
            for v in &out.vertex_roles[role] {
                assert_eq!(
                    out.topology
                        .edges
                        .values()
                        .filter(|e| e.vertices.contains(v))
                        .count(),
                    valence,
                    "S={samples} role={role}"
                );
            }
        }
    }
}
#[test]
fn varying_fields_keep_parent_charts_and_sample_every_transition_corner() {
    let (mut s, e) = strip();
    for (&id, f) in &mut s.faces {
        let uv = f
            .vertices
            .iter()
            .map(|v| {
                let p = s.vertices[v];
                [p[0] + id.0 as f32, p[1]]
            })
            .collect::<Vec<_>>();
        f.corner_uvs = uv.clone();
        s.game_attributes.uv1.insert(id, uv);
        s.game_attributes.colors.insert(
            id,
            f.vertices
                .iter()
                .map(|v| {
                    let p = s.vertices[v];
                    [(p[0] + 2.) / 4., (p[1] + 1.) / 16., 0.5, 1.]
                })
                .collect(),
        );
    }
    let p = build(&s, &e, &params()).unwrap();
    let m = evaluate_reference(&p).unwrap();
    for id in &p.output_roles["shoulders"] {
        let f = &m.faces[id];
        let parent = p.provenance[id][0];
        for (i, v) in f.vertices.iter().enumerate() {
            let q = m.vertices[v];
            let expected = [q[0] + parent.0 as f32, q[1]];
            for (a, b) in f.corner_uvs[i].iter().zip(expected) {
                assert!((*a - b).abs() < 2e-5);
            }
            assert_eq!(f.corner_uvs[i], m.game_attributes.uv1[id][i]);
        }
    }
    for (&id, colors) in &m.game_attributes.colors {
        for (v, c) in m.faces[&id].vertices.iter().zip(colors) {
            let q = m.vertices[v];
            let expected = [(q[0] + 2.) / 4., (q[1] + 1.) / 16., 0.5, 1.];
            for (a, b) in c.iter().zip(expected) {
                assert!((*a - b).abs() < 1e-6);
            }
        }
    }
}
