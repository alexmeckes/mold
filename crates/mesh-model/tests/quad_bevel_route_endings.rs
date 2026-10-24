use mesh_model::{
    controlled_quad_bevel::{Interpolation, StationAnchor, WidthControl, WidthStation},
    quad_bevel_route_controls::*,
    terminated_quad_bevel::Pole,
    *,
};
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
        width: WidthControl::Constant { width: 0.3 },
        profile: (0..7)
            .map(|i| {
                let t = f64::from(i) / 6.;
                [(1. - t).powi(2), t * t]
            })
            .collect(),
        corner_support: vec![],
        pole_offset: 0,
        corner_bias: 0.,
        start: Some(Ending {
            length: 5.,
            poles: vec![2.0.into(), 4.0.into()],
        }),
        end: Some(Ending {
            length: 5.,
            poles: vec![2.0.into(), 4.0.into()],
        }),
    }
}
#[test]
fn route_progressive_endings_have_independent_pole_valences_and_tapers() {
    let (source, edges) = strip();
    let plan = plan(
        &source,
        &Operation::BevelQuadRoute {
            edges,
            params: params(),
        },
    )
    .unwrap();
    let mesh = evaluate_reference(&plan).unwrap();
    validate(&mesh).unwrap();
    assert!(mesh.faces.values().all(|f| f.vertices.len() == 4));
    for (role, valence) in [("poles_five", 5), ("poles_three", 3)] {
        assert_eq!(plan.vertex_roles[role].len(), 4);
        for vertex in &plan.vertex_roles[role] {
            assert_eq!(
                mesh.edges
                    .values()
                    .filter(|e| e.vertices.contains(vertex))
                    .count(),
                valence
            );
        }
    }
    for vertex in &plan.vertex_roles["rail_left"] {
        let point = mesh.vertices[vertex];
        let expected = 0.3
            * (f64::from(point[1]) / 5.)
                .min((12. - f64::from(point[1])) / 5.)
                .min(1.);
        assert!((f64::from(point[0]).abs() * 2f64.sqrt() - expected).abs() < 1e-7);
    }
}
#[test]
fn semantic_width_and_pole_anchors_match_existing_source_stations() {
    let (source, edges) = strip();
    let at = |y: f32| {
        *source
            .vertices
            .iter()
            .find(|(_, p)| p[0] == 0. && p[1] == y)
            .unwrap()
            .0
    };
    let mut controls = params();
    controls.start.as_mut().unwrap().poles = vec![
        Pole::Vertex { vertex: at(2.) },
        Pole::Vertex { vertex: at(4.) },
    ];
    controls.end.as_mut().unwrap().poles = vec![
        Pole::Vertex { vertex: at(10.) },
        Pole::Vertex { vertex: at(8.) },
    ];
    controls.width = WidthControl::Stations {
        stations: vec![
            WidthStation {
                anchor: StationAnchor::Vertex { vertex: at(0.) },
                width: 0.2,
            },
            WidthStation {
                anchor: StationAnchor::Vertex { vertex: at(6.) },
                width: 0.4,
            },
            WidthStation {
                anchor: StationAnchor::Vertex { vertex: at(12.) },
                width: 0.2,
            },
        ],
        interpolation: Interpolation::SmoothStep,
    };
    let result = plan(
        &source,
        &Operation::BevelQuadRoute {
            edges,
            params: controls,
        },
    )
    .unwrap();
    assert_eq!(result.vertex_roles["width_stations"].len(), 9);
    assert!(
        result.vertex_roles["width_stations"]
            .iter()
            .all(|v| result.topology.vertices.contains_key(v))
    );
    let mesh = evaluate_reference(&result).unwrap();
    validate(&mesh).unwrap();
    for vertex in &result.vertex_roles["rail_left"] {
        let point = mesh.vertices[vertex];
        let distance = f64::from(point[1]);
        let t = distance.min(12. - distance) / 6.;
        let baseline = 0.2 + 0.2 * t * t * (3. - 2. * t);
        let expected = baseline * (distance / 5.).min((12. - distance) / 5.).min(1.);
        assert!((f64::from(point[0]).abs() * 2f64.sqrt() - expected).abs() < 1e-7);
    }
}
#[test]
fn route_rejects_unmatched_poles_bad_spacing_and_missing_endings() {
    let (source, edges) = strip();
    for case in 0..7 {
        let mut p = params();
        match case {
            0 => p.start = None,
            1 => p.start.as_mut().unwrap().poles[0] = 2.25.into(),
            2 => p.start.as_mut().unwrap().poles[1] = 3.0.into(),
            3 => p.end.as_mut().unwrap().length = 9.,
            4 => p.corner_support = vec![0.7, 0.3],
            5 => p.corner_bias = f64::NAN,
            _ => {
                p.start.as_mut().unwrap().poles[0] = Pole::Vertex {
                    vertex: VertexId::from(u64::MAX),
                }
            }
        };
        assert!(
            plan(
                &source,
                &Operation::BevelQuadRoute {
                    edges: edges.clone(),
                    params: p
                }
            )
            .is_err(),
            "case {case}"
        );
    }
}

#[test]
fn route_termination_continues_through_shell_then_subdivision() {
    let (s, e) = strip();
    let mut controls = params();
    controls.width = WidthControl::Constant { width: 1. };
    let mut m = evaluate_reference(
        &plan(
            &s,
            &Operation::BevelQuadRoute {
                edges: e,
                params: controls,
            },
        )
        .unwrap(),
    )
    .unwrap();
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
