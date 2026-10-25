use mesh_model::{
    authored_surface_profiles::{
        self, Ending, EndingStyle, FinishedParams, Node, Outlet, Params, Path, Section,
    },
    quad_profile_network::WallKnot,
    *,
};
fn source(curved: bool) -> (PolyMesh, Vec<FaceId>) {
    let mut text = String::new();
    for y in -4..=4 {
        for x in -4..=4 {
            text.push_str(&format!(
                "v {} {} {}\n",
                x * 2,
                y * 2,
                if curved { (x * x) as f64 / 32. } else { 0. }
            ));
        }
    }
    for y in 0..8 {
        for x in 0..8 {
            let a = y * 9 + x + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 10, a + 9));
        }
    }
    let mut mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    decorate(&mut mesh);
    let faces = mesh.faces.keys().copied().collect();
    (mesh, faces)
}
fn node(x: f64, y: f64, radius: f64) -> Node {
    Node {
        position: [x, y, 0.],
        radius,
        width: None,
        floor_width: None,
        depth: None,
    }
}
fn params() -> Params {
    Params {
        nodes: vec![node(-2.25, 0.375, 0.), node(2.25, 0.375, 0.)],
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

fn finished(base: Params) -> FinishedParams {
    FinishedParams {
        base,
        interior: None,
        junction: None,
        endings: vec![],
        outlets: vec![],
    }
}
#[test]
fn rounded_and_tapered_curved_endings_construct_valid_profiled_quads() {
    let (source, faces) = source(true);
    for style in [EndingStyle::Rounded, EndingStyle::Tapered] {
        let mut f = finished(params());
        f.base.section.floor_collar = 0.1875;
        f.endings.push(Ending {
            node: 0,
            style,
            length: 1.5,
            tip_width: 0.625,
            depth_fraction: 0.5,
            segments: 2,
        });
        let plan = authored_surface_profiles::build_finished(&source, &faces, &f).unwrap();
        validate(&evaluate_reference(&plan).unwrap()).unwrap();
        let mut cap_samples = 0;
        for v in &plan.vertex_roles["profile_0"] {
            let q = footprint(&plan, *v);
            if q[0] < -2.25 - 1e-5 {
                let ellipse = ((q[0] + 2.25) / 1.25).powi(2) + ((q[1] - 0.375) / 0.375).powi(2);
                assert!(
                    (ellipse - 1.).abs() < 2e-5,
                    "cap sample {q:?} is not on its analytical ellipse"
                );
                let latitude = (q[1] - 0.375) / 0.375;
                assert!(latitude.abs() < 2e-5 || (latitude.abs() - 0.75).abs() < 2e-5);
                cap_samples += 1;
            }
        }
        assert!(cap_samples >= 3);
    }
}

fn fine_source(curved: bool) -> (PolyMesh, Vec<FaceId>) {
    let mut text = String::new();
    for y in -8..=8 {
        for x in -8..=8 {
            text.push_str(&format!(
                "v {x} {y} {}\n",
                if curved { (x * x) as f64 / 128. } else { 0. }
            ));
        }
    }
    for y in 0..16 {
        for x in 0..16 {
            let a = y * 17 + x + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 18, a + 17));
        }
    }
    let mut mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    decorate(&mut mesh);
    let faces = mesh.faces.keys().copied().collect();
    (mesh, faces)
}

fn cycle_params() -> Params {
    let mut p = params();
    p.nodes = vec![
        node(-3.5, -4.5, 1.5),
        node(3.5, -4.5, 1.5),
        node(3.5, 4.5, 1.5),
        node(0., 3.5, 3.),
        node(-3.5, 4.5, 1.5),
        node(-3.5, 0., 0.),
        node(-5.5, 0., 0.),
    ];
    p.paths = vec![
        Path {
            nodes: (0..6).collect(),
            closed: true,
        },
        Path {
            nodes: vec![5, 6],
            closed: false,
        },
    ];
    p.section = Section {
        width: 0.875,
        floor_width: 0.5,
        depth: 0.5,
        wall_profile: vec![WallKnot {
            offset: 0.1875,
            depth: 0.25,
        }],
        floor_collar: 0.25,
        shoulder_collar: 0.25,
        max_displacement: 1.,
    };
    p.nodes[6].depth = Some(0.4375);
    p
}

#[test]
fn rounded_border_composes_guided_interior_branch_blend_and_shared_outlet() {
    let (source, faces) = fine_source(true);
    let mut f = finished(cycle_params());

    f.interior = Some(authored_surface_profiles::InteriorFill {
        rows: 2,
        pole: [0., 0., 0.],
        guides: vec![],
    });
    let original = authored_surface_profiles::build_finished(&source, &faces, &f).unwrap();
    assert!(!original.output_roles["interior_fill"].is_empty());
    validate(&evaluate_reference(&original).unwrap()).unwrap();
    f.base.section.floor_collar = 0.1875;
    f.junction = Some(authored_surface_profiles::JunctionBlend {
        radius: 0.75,
        support_spacing: 0.5,
        pole_offset: [0., 0.],
        segments: 2,
    });
    // Move branch endpoint outward so the physical blend footprint has room.
    f.base.nodes[6].position[0] = -8.;
    f.base.nodes[6].width = Some(1.75);
    f.base.nodes[6].floor_width = Some(0.875);
    f.outlets.push(Outlet {
        node: 6,
        tolerance: 1e-7,
    });
    let plan = authored_surface_profiles::build_finished(&source, &faces, &f).unwrap();
    assert!(!plan.output_roles["junction_blend"].is_empty());
    validate(&evaluate_reference(&plan).unwrap()).unwrap();
    assert_eq!(plan.vertex_roles["junction_support"].len(), 2);
    let support = plan.vertex_roles["junction_support"]
        .iter()
        .map(|v| footprint(&plan, *v))
        .collect::<Vec<_>>();
    assert!((support[0][0] + 5.875).abs() < 2e-5);
    assert!((support[1][0] + 6.375).abs() < 2e-5);
    assert!((support[0][0] - support[1][0] - 0.5).abs() < 2e-5);
    assert!(support.iter().all(|q| q[1].abs() < 2e-5));
    let floor_rail = plan.vertex_roles["profile_0"]
        .iter()
        .map(|v| footprint(&plan, *v))
        .collect::<Vec<_>>();
    assert!(
        floor_rail
            .iter()
            .filter(|q| (q[0] + 5.875).abs() < 2e-5)
            .all(|q| (q[1].abs() - 0.5).abs() < 2e-5)
    );
    let mut incoming = 0;
    for q in floor_rail.iter().filter(|q| q[0] <= -6.375 + 1e-5) {
        let baseline_floor = 0.5 + (0.875 - 0.5) * (-3.5 - q[0]) / 4.5;
        assert!(
            (q[1].abs() - baseline_floor).abs() < 2e-5,
            "incoming section changed outside second support row: {q:?}"
        );
        incoming += 1;
    }
    assert!(incoming >= 4);
    let center = [-4.75, 1.25];
    let radius = 0.75;
    let witnesses = plan.vertex_roles["profile_0"]
        .iter()
        .filter(|v| {
            let q = footprint(&plan, **v);
            ((q[0] - center[0]).hypot(q[1] - center[1]) - radius).abs() < 2e-5
        })
        .count();
    assert!(
        witnesses >= 3,
        "circular fillet has only {witnesses} samples"
    );
    for v in &original.vertex_roles["turns"] {
        assert_eq!(original.topology.vertices[v], plan.topology.vertices[v]);
    }
    for v in plan.output_roles["shoulders"]
        .iter()
        .flat_map(|id| plan.topology.faces[id].vertices.iter())
    {
        let q = footprint(&plan, *v);
        let a = q[0].floor();
        let t = q[0] - a;
        let z = ((1. - t) * a * a + t * (a + 1.) * (a + 1.)) / 128.;
        let p = plan.topology.vertices[v];
        assert!((f64::from(p[0]) - q[0]).hypot(f64::from(p[1]) - q[1]) < 3e-6);
        assert!((f64::from(p[2]) - z).abs() < 3e-6);
    }
    for control in 0..3 {
        let mut changed = f.clone();
        match control {
            0 => changed.junction.as_mut().unwrap().radius = 0.875,
            1 => changed.junction.as_mut().unwrap().support_spacing = 0.625,
            _ => changed.junction.as_mut().unwrap().pole_offset = [0.03125, 0.015625],
        };
        let changed = authored_surface_profiles::build_finished(&source, &faces, &changed).unwrap();
        assert_ne!(plan.topology.vertices, changed.topology.vertices);
        if control == 2 {
            let q = footprint(&changed, changed.vertex_roles["junction_poles"][0]);
            assert!((q[0] + 3.46875).hypot(q[1] - 0.015625) < 2e-5);
        }
    }
    let before = source.clone();
    for case in 0..3 {
        let mut bad = f.clone();
        match case {
            0 => bad.base.nodes[4].width = Some(0.9375),
            1 => bad.junction.as_mut().unwrap().radius = 10.,
            _ => bad.junction.as_mut().unwrap().pole_offset = [1., 0.],
        };
        assert!(authored_surface_profiles::build_finished(&source, &faces, &bad).is_err());
        assert_eq!(source, before);
    }
}

fn decorate(mesh: &mut PolyMesh) {
    for (id, f) in &mut mesh.faces {
        f.material = 7;
        f.shading = FaceShading::Smooth;
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| {
                let p = mesh.vertices[v];
                [(p[0] + 8.) / 16., (p[1] + 8.) / 16.]
            })
            .collect();
        mesh.game_attributes.uv1.insert(*id, f.corner_uvs.clone());
        mesh.game_attributes.colors.insert(
            *id,
            f.corner_uvs
                .iter()
                .map(|uv| [uv[0], uv[1], 0.25, 1.])
                .collect(),
        );
    }
}
fn footprint(plan: &OperationPlan, v: VertexId) -> [f64; 2] {
    let f = plan
        .topology
        .faces
        .values()
        .find(|f| f.vertices.contains(&v))
        .unwrap();
    let i = f.vertices.iter().position(|id| *id == v).unwrap();
    [
        f64::from(f.corner_uvs[i][0]) * 16. - 8.,
        f64::from(f.corner_uvs[i][1]) * 16. - 8.,
    ]
}
fn outlet_params() -> FinishedParams {
    let mut p = params();
    p.nodes = vec![node(-8., 2., 0.), node(2., 2., 0.)];
    p.section.width = 1.5;
    p.section.floor_width = 0.875;
    p.section.floor_collar = 0.25;
    p.section.shoulder_collar = 0.5;
    p.section.wall_profile[0].offset = 0.3125;
    let mut f = finished(p);
    f.outlets.push(Outlet {
        node: 0,
        tolerance: 1e-7,
    });
    f
}
#[test]
fn disabled_finishing_is_identical_to_the_legacy_plan() {
    let (source, faces) = source(true);
    let p = params();
    let old = authored_surface_profiles::build(&source, &faces, &p).unwrap();
    let new = authored_surface_profiles::build_finished(&source, &faces, &finished(p)).unwrap();
    assert_eq!(old, new);
}
#[test]
fn outlet_is_one_shared_profiled_boundary_and_downstream_shell_subdivision_succeeds() {
    let (source, faces) = source(true);
    let p = outlet_params();
    let result = authored_surface_profiles::build_finished(&source, &faces, &p).unwrap();
    let out = evaluate_reference(&result).unwrap();
    assert_eq!(result.vertex_roles["outlet_joins"].len(), 2);
    for id in &result.vertex_roles["outlet_joins"] {
        assert_eq!(out.vertices[id], source.vertices[id]);
    }
    for id in &result.vertex_roles["outlet_mouth"] {
        let q = footprint(&result, *id);
        assert!((q[0] + 8.).abs() < 1e-5);
        assert!((-1e-5..=4. + 1e-5).contains(&q[1]));
    }
    let mut uses = std::collections::BTreeMap::new();
    for f in out.faces.values() {
        for i in 0..4 {
            let mut pair = [f.vertices[i], f.vertices[(i + 1) % 4]];
            pair.sort();
            *uses.entry(pair).or_insert(0) += 1;
        }
    }
    for e in &result.edge_roles["outlet_mouth"] {
        assert_eq!(uses[&out.edges[e].vertices], 1);
    }
    let shell = plan(
        &out,
        &Operation::DirectionalQuadShell {
            faces: out.faces.keys().copied().collect(),
            params: directional_quad_shell::DirectionalQuadShellParams {
                thickness: 0.125,
                placement: variable_shell::ShellPlacement::Inward,
                direction: [0., 0., 1.],
            },
        },
    )
    .unwrap();
    let closed = evaluate_reference(&shell).unwrap();
    validate(&closed).unwrap();
    let subdiv = plan(
        &closed,
        &Operation::Subdivide {
            faces: closed.faces.keys().copied().collect(),
        },
    )
    .unwrap();
    validate(&evaluate_reference(&subdiv).unwrap()).unwrap();
}

fn opening_rim_source() -> (PolyMesh, Vec<FaceId>) {
    let polygons = (0..8)
        .flat_map(|y| {
            (0..8).filter_map(move |x| {
                if (2..4).contains(&x) && (4..6).contains(&y) {
                    None
                } else {
                    let a = y * 9 + x;
                    Some([a, a + 1, a + 10, a + 9])
                }
            })
        })
        .collect::<Vec<_>>();
    let used = polygons
        .iter()
        .flatten()
        .copied()
        .collect::<std::collections::BTreeSet<_>>();
    let mut indices = std::collections::BTreeMap::new();
    let mut obj = String::new();
    for i in used {
        let x = (i % 9) as f64 * 2. - 8.;
        let y = (i / 9) as f64 * 2. - 8.;
        indices.insert(i, indices.len() + 1);
        obj.push_str(&format!("v {x} {y} {}\n", x * x / 128.));
    }
    for p in polygons {
        let p = p.map(|i| indices[&i]);
        obj.push_str(&format!("f {} {} {} {}\n", p[0], p[1], p[2], p[3]));
    }
    let mut mesh = obj::import_obj(&obj, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    decorate(&mut mesh);
    let faces = mesh
        .faces
        .iter()
        .filter(|(_, f)| {
            f.vertices.iter().all(|v| {
                let p = mesh.vertices[v];
                p[0] >= 0. && p[1] >= -4.
            })
        })
        .map(|(id, _)| *id)
        .collect();
    (mesh, faces)
}
#[test]
fn true_opening_rim_outlet_keeps_all_unselected_exterior_fields_exact() {
    let (source, faces) = opening_rim_source();
    let mut f = outlet_params();
    f.base.nodes[0].position[0] = 0.;
    f.base.nodes[1].position[0] = 4.;
    let result = authored_surface_profiles::build_finished(&source, &faces, &f).unwrap();
    let out = evaluate_reference(&result).unwrap();
    validate(&out).unwrap();
    assert!(!result.edge_roles["outlet_mouth"].is_empty());
    for (id, face) in source.faces.iter().filter(|(id, _)| !faces.contains(id)) {
        assert_eq!(&out.faces[id], face);
        assert_eq!(out.game_attributes.uv1[id], source.game_attributes.uv1[id]);
        assert_eq!(
            out.game_attributes.colors[id],
            source.game_attributes.colors[id]
        );
        for v in &face.vertices {
            assert_eq!(out.vertices[v], source.vertices[v]);
        }
    }
    for v in &result.vertex_roles["outlet_mouth"] {
        assert!(footprint(&result, *v)[0].abs() < 1e-5);
    }
}
#[test]
fn outlets_reject_interior_near_boundary_marked_edges_and_attached_patch_borders_atomically() {
    let (source, faces) = source(true);
    let before = source.clone();
    let p = outlet_params();
    for case in 0..4 {
        let mut f = p.clone();
        match case {
            0 => f.base.nodes[0].position[0] += 0.001,
            1 => f.base.nodes[0].position[1] += 1.,
            2 => f.outlets[0].tolerance = 0.1,
            _ => f.outlets[0].node = 1,
        }
        assert!(
            authored_surface_profiles::build_finished(&source, &faces, &f).is_err(),
            "case {case}"
        );
        assert_eq!(source, before);
    }
    let mut marked = source.clone();
    let edge = marked
        .edges
        .values_mut()
        .find(|e| {
            e.vertices.iter().all(|v| {
                let q = source.vertices[v];
                q[0] == -8. && q[1] >= 0. && q[1] <= 4.
            })
        })
        .unwrap();
    edge.seam = true;
    assert!(
        authored_surface_profiles::build_finished(&marked, &faces, &p)
            .unwrap_err()
            .to_string()
            .contains("unmarked actual source-boundary")
    );
    let patch = source
        .faces
        .iter()
        .filter(|(_, face)| {
            face.vertices.iter().all(|v| {
                let q = source.vertices[v];
                q[0] >= -4. && q[0] <= 4. && q[1] >= -4. && q[1] <= 4.
            })
        })
        .map(|(id, _)| *id)
        .collect::<Vec<_>>();
    let mut attached = p;
    attached.base.nodes[0].position = [-4., 0., 0.];
    attached.base.nodes[1].position = [0., 0., 0.];
    let error = authored_surface_profiles::build_finished(&source, &patch, &attached)
        .unwrap_err()
        .to_string();
    assert!(error.contains("actual source-boundary"), "{error}");
    assert_eq!(source, before);
}

#[test]
fn endings_have_distinct_sampled_styles_editable_dimensions_and_order_independent_opposite_ends() {
    let (source, faces) = source(true);
    let mut f = finished(params());
    f.base.section.floor_collar = 0.1875;
    f.base.section.width = 0.75;
    f.base.section.floor_width = 0.5;
    f.base.nodes[0].position[0] = -2.;
    f.endings = vec![Ending {
        node: 0,
        style: EndingStyle::Rounded,
        length: 1.5,
        tip_width: 0.75,
        depth_fraction: 0.5,
        segments: 2,
    }];
    let rounded = authored_surface_profiles::build_finished(&source, &faces, &f).unwrap();
    let tip = rounded.vertex_roles["ending_tips"][0];
    let q = footprint(&rounded, tip);
    assert!((q[0] + 2.).abs() < 1e-5);
    assert!((q[1] - 0.375).abs() < 1e-5);
    let expected_normal = [0.03125, 0., 1.];
    let norm = (1. + 0.03125_f64.powi(2)).sqrt();
    // x=-2 is a source-grid station: height4/128 and averaged normal
    // proportional to [2/64,0,1], independently of generated path topology.
    let actual = rounded.topology.vertices[&tip];
    assert!((f64::from(actual[2]) - (0.03125 + 0.125 / norm)).abs() < 1e-6);
    assert!((f64::from(actual[0]) - (-2. + 0.125 * expected_normal[0] / norm)).abs() < 1e-6);
    let mut tapered = f.clone();
    tapered.endings[0].style = EndingStyle::Tapered;
    let tapered = authored_surface_profiles::build_finished(&source, &faces, &tapered).unwrap();
    assert_ne!(rounded.topology.vertices, tapered.topology.vertices);
    for control in 0..3 {
        let mut changed = f.clone();
        match control {
            0 => changed.endings[0].length = 1.25,
            1 => changed.endings[0].tip_width = 0.6875,
            _ => changed.endings[0].depth_fraction = 0.75,
        };
        let changed = authored_surface_profiles::build_finished(&source, &faces, &changed).unwrap();
        assert_ne!(rounded.topology.vertices, changed.topology.vertices);
    }
    let mut opposite = f.clone();
    opposite.endings.push(Ending {
        node: 1,
        style: EndingStyle::Tapered,
        length: 1.,
        tip_width: 0.75,
        depth_fraction: 0.5,
        segments: 2,
    });
    let a = authored_surface_profiles::build_finished(&source, &faces, &opposite).unwrap();
    opposite.endings.reverse();
    let b = authored_surface_profiles::build_finished(&source, &faces, &opposite).unwrap();
    assert_eq!(a, b);
    for e in &mut opposite.endings {
        e.length = 2.5;
    }
    assert!(
        authored_surface_profiles::build_finished(&source, &faces, &opposite)
            .unwrap_err()
            .to_string()
            .contains("overlap")
    );
}
#[test]
fn curved_concave_structured_rows_follow_quadratic_guides_and_preserve_source_fields() {
    let (source, faces) = fine_source(true);
    let mut f = finished(cycle_params());
    f.interior = Some(authored_surface_profiles::InteriorFill {
        rows: 2,
        pole: [0., 0., 0.],
        guides: vec![],
    });
    let original = authored_surface_profiles::build_finished(&source, &faces, &f).unwrap();
    let station = original.vertex_roles["interior_station_0"][0];
    let q = original.topology.vertices[&station];
    let control = [f64::from(q[0]) * 0.5 + 0.03125, f64::from(q[1]) * 0.5, 0.];
    f.interior
        .as_mut()
        .unwrap()
        .guides
        .push(authored_surface_profiles::InteriorGuide {
            boundary_station: 0,
            control,
        });
    f.interior.as_mut().unwrap().pole = [0.0625, 0.03125, 123.];
    let guided = authored_surface_profiles::build_finished(&source, &faces, &f).unwrap();
    assert_ne!(original.topology.vertices, guided.topology.vertices);
    let t = 1. / 6.;
    let pole = [0.0625, 0.03125];
    let expected = std::array::from_fn::<_, 2, _>(|k| {
        (1. - t) * (1. - t) * f64::from(q[k]) + 2. * t * (1. - t) * control[k] + t * t * pole[k]
    });
    assert!(guided.vertex_roles["interior_rows"].iter().any(|v| {
        let p = guided.topology.vertices[v];
        (f64::from(p[0]) - expected[0]).hypot(f64::from(p[1]) - expected[1]) < 2e-6
    }));
    let center = guided.topology.vertices[&guided.vertex_roles["interior_poles"][0]];
    assert_eq!([center[0], center[1]], [0.0625, 0.03125]);
    for v in guided.vertex_roles["interior_rows"]
        .iter()
        .chain(&guided.vertex_roles["interior_poles"])
    {
        let p = guided.topology.vertices[v];
        let x = f64::from(p[0]);
        let a = x.floor();
        let t = x - a;
        let z = ((1. - t) * a * a + t * (a + 1.) * (a + 1.)) / 128.;
        assert!((f64::from(p[2]) - z).abs() < 2e-6);
        let uv = footprint(&guided, *v);
        assert!((uv[0] - x).hypot(uv[1] - f64::from(p[1])) < 2e-6);
    }
    assert!(
        guided.output_roles["interior_fill"].len()
            > original.vertex_roles["interior_stations"].len()
    );
    let before = source.clone();
    for case in 0..3 {
        let mut bad = f.clone();
        match case {
            0 => bad.interior.as_mut().unwrap().pole = [0., 10., 0.],
            1 => bad.interior.as_mut().unwrap().guides[0].boundary_station = 999,
            _ => bad.interior.as_mut().unwrap().guides[0].control = [100., 100., 0.],
        };
        assert!(authored_surface_profiles::build_finished(&source, &faces, &bad).is_err());
        assert_eq!(source, before);
    }
}

#[test]
fn upper_world_space_variable_section_endings_preserve_their_physical_controls() {
    let (mut source, _) = fine_source(true);
    for p in source.vertices.values_mut() {
        p[1] += 12.;
    }
    let faces = source
        .faces
        .iter()
        .filter(|(_, f)| {
            f.vertices
                .iter()
                .all(|v| source.vertices[v][1] >= 8. && source.vertices[v][1] <= 16.)
        })
        .map(|(id, _)| *id)
        .collect::<Vec<_>>();
    assert_eq!(faces.len(), 128);
    let mut p = cycle_params();
    p.nodes = vec![node(-5.5, 12.375, 0.), node(3.5, 12.375, 0.)];
    p.paths = vec![Path {
        nodes: vec![0, 1],
        closed: false,
    }];
    p.section.depth = -0.5;
    p.section.wall_profile[0].depth = -0.25;
    p.section.floor_collar = 0.25;
    p.nodes[1].width = Some(0.9375);
    p.nodes[1].floor_width = Some(0.5625);
    p.nodes[1].depth = Some(-0.4375);
    let mut f = finished(p);
    f.endings = vec![
        Ending {
            node: 0,
            style: EndingStyle::Rounded,
            length: 1.6875,
            tip_width: 0.765625,
            depth_fraction: 0.5,
            segments: 2,
        },
        Ending {
            node: 1,
            style: EndingStyle::Tapered,
            length: 1.6875,
            tip_width: 0.8203125,
            depth_fraction: 0.5,
            segments: 2,
        },
    ];
    let plan = authored_surface_profiles::build_finished(&source, &faces, &f).unwrap();
    assert!(
        plan.output_roles["faces"].len() <= 322,
        "upper replacement has {} faces, exceeding combined shell budget",
        plan.output_roles["faces"].len()
    );
    let out = evaluate_reference(&plan).unwrap();
    validate(&out).unwrap();
    for (id, face) in source.faces.iter().filter(|(id, _)| !faces.contains(id)) {
        assert_eq!(&out.faces[id], face);
        for v in &face.vertices {
            assert_eq!(out.vertices[v], source.vertices[v]);
        }
    }
    assert_eq!(plan.vertex_roles["ending_tips"].len(), 2);
}

#[test]
fn ending_section_overshoot_rejects_without_changing_source() {
    let (source, faces) = source(false);
    let before = source.clone();
    for sign in [1., -1.] {
        let mut p = params();
        p.nodes[0].position[1] = 0.;
        p.nodes[1].position[1] = 0.;
        p.nodes[1].depth = Some(sign * 0.001);
        p.section.width = 1.25;
        p.section.floor_width = 0.75;
        p.section.depth = sign;
        p.section.wall_profile = vec![WallKnot {
            offset: 0.25,
            depth: sign * 0.5,
        }];
        p.section.floor_collar = 0.25;
        p.section.shoulder_collar = 0.5;
        p.section.max_displacement = 1.;
        let mut f = finished(p);
        f.endings.push(Ending {
            node: 0,
            style: EndingStyle::Rounded,
            length: 3.,
            tip_width: 1.25,
            depth_fraction: 0.001,
            segments: 4,
        });
        // At distance .75 the unmodified formula produces -sign*.00940625.
        let error = authored_surface_profiles::build_finished(&source, &faces, &f).unwrap_err();
        assert!(
            error.to_string().contains("finished sampled sections"),
            "{error}"
        );
        assert_eq!(source, before);
    }
    let mut p = params();
    p.nodes[1].width = Some(0.4);
    p.nodes[1].floor_width = Some(0.251);
    p.section.width = 2.;
    p.section.floor_width = 1.5;
    p.section.floor_collar = 0.25;
    p.section.shoulder_collar = 0.25;
    let mut f = finished(p);
    f.endings.push(Ending {
        node: 0,
        style: EndingStyle::Rounded,
        length: 3.,
        tip_width: 0.251 * 2. / 1.5,
        depth_fraction: 1.,
        segments: 4,
    });
    // Both original floor widths and the tip exceed the collar; a generated
    // station nevertheless falls below .25 under the authored cubic correction.
    let error = authored_surface_profiles::build_finished(&source, &faces, &f).unwrap_err();
    assert!(
        error.to_string().contains("finished sampled sections"),
        "{error}"
    );
    assert_eq!(source, before);
}
