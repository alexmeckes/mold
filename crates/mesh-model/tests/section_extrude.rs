use mesh_model::{plane_trim::Plane, section_extrude::Params, *};
use std::collections::{BTreeMap, BTreeSet};
fn source() -> PolyMesh {
    let params =
        serde_json::from_str(include_str!("fixtures/section-mating-source.params.json")).unwrap();
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::IndexedSurface {
                params: Box::new(params),
            },
        )
        .unwrap(),
    )
    .unwrap()
}
fn params(height: f64) -> Params {
    Params {
        plane: Plane {
            origin: [0., 0., height],
            normal: [-0.75, 0., 1.],
        },
        start_offset: 6.25,
        thickness: 0.3125,
        material: 71,
        coordinate_bound: 32.,
        max_rounding_error: 0.,
    }
}
fn op(m: &PolyMesh, p: Params) -> Operation {
    Operation::ExtrudeSection {
        faces: m.faces.keys().copied().collect(),
        params: Box::new(p),
    }
}
fn volume(m: &PolyMesh) -> f64 {
    let t = triangulate(m).unwrap();
    t.mesh
        .triangles
        .iter()
        .map(|q| {
            let [a, b, c] = q.map(|i| t.mesh.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
fn preserved(source: &PolyMesh, out: &PolyMesh) {
    for (&id, p) in &source.vertices {
        assert_eq!(p.map(f32::to_bits), out.vertices[&id].map(f32::to_bits));
    }
    for (&id, f) in &source.faces {
        assert_eq!(
            serde_json::to_vec(f).unwrap(),
            serde_json::to_vec(&out.faces[&id]).unwrap()
        );
        assert_eq!(
            serde_json::to_vec(&source.game_attributes.uv1.get(&id)).unwrap(),
            serde_json::to_vec(&out.game_attributes.uv1.get(&id)).unwrap()
        );
        assert_eq!(
            serde_json::to_vec(&source.game_attributes.colors.get(&id)).unwrap(),
            serde_json::to_vec(&out.game_attributes.colors.get(&id)).unwrap()
        );
    }
    for (&id, e) in &source.edges {
        assert_eq!(
            serde_json::to_vec(e).unwrap(),
            serde_json::to_vec(&out.edges[&id]).unwrap()
        );
    }
}
fn expected(height: f64, offset: f64) -> BTreeSet<[u32; 3]> {
    let t = height / 2.;
    let rings = [(2. - t, 1. - t / 4.), (0.625 - t / 4., 0.375 - t / 8.)];
    let mut out = BTreeSet::new();
    for (x, y) in rings {
        for off in [offset, offset + 0.3125] {
            for (a, b) in [(-x, -y), (x, -y), (x, y), (-x, y)] {
                out.insert(
                    [
                        (a - 0.6 * off) as f32,
                        b as f32,
                        (height + 0.75 * a + 0.8 * off) as f32,
                    ]
                    .map(f32::to_bits),
                );
            }
        }
    }
    out
}
#[test]
fn world_section_extrusion_matches_two_independent_oblique_annular_spacers() {
    let source = source();
    assert_eq!(
        (
            source.vertices.len(),
            source.edges.len(),
            source.faces.len()
        ),
        (16, 32, 16)
    );
    assert!((volume(&source) - 451. / 48.).abs() < 1e-12);
    let before = serde_json::to_vec(&source).unwrap();
    for (height, wanted) in [(0.5, 18525. / 8192.), (1.5, 11425. / 8192.)] {
        let planned = plan(&source, &op(&source, params(height))).unwrap();
        let out = evaluate_reference(&planned).unwrap();
        validate(&out).unwrap();
        assert!(planned.literal_positions);
        preserved(&source, &out);
        assert_eq!(
            (out.vertices.len(), out.edges.len(), out.faces.len()),
            (32, 72, 40)
        );
        assert_eq!(triangulate(&out).unwrap().mesh.triangles.len(), 64);
        assert!((volume(&out) - volume(&source) - wanted).abs() < 1e-12);
        for (name, count) in [
            ("faces", 24),
            ("bottom", 8),
            ("top", 8),
            ("walls", 8),
            ("outer_walls", 4),
            ("hole_0", 4),
            ("untouched", 16),
        ] {
            assert_eq!(planned.output_roles[name].len(), count, "{name}");
        }
        let created = &planned.vertex_roles["created"];
        assert_eq!(created.len(), 16);
        assert_eq!(
            created
                .iter()
                .map(|v| out.vertices[v].map(f32::to_bits))
                .collect::<BTreeSet<_>>(),
            expected(height, 6.25)
        );
        assert!(created.iter().all(|v| v.0 >= source.next_id));
        let section = plane_trim::inspect_section(
            &source,
            &source.faces.keys().copied().collect::<Vec<_>>(),
            &params(height).plane,
        )
        .unwrap();
        assert_eq!(
            planned.output_roles["section_sources"],
            section.regions[0].source_faces
        );
        assert_eq!(planned.output_roles["section_sources"].len(), 8);
        for id in &planned.output_roles["walls"] {
            assert_eq!(out.faces[id].vertices.len(), 4);
            assert_eq!(out.faces[id].quad_diagonal, Some(QuadDiagonal::ZeroTwo));
            assert_eq!(
                face_triangles(&out, &out.faces[id]).unwrap(),
                vec![[0, 1, 2], [0, 2, 3]]
            );
        }
        for id in &planned.output_roles["faces"] {
            let f = &out.faces[id];
            assert_eq!(f.material, 71);
            assert_eq!(f.shading, FaceShading::Flat);
            assert!(!out.game_attributes.uv1.contains_key(id));
            assert!(!out.game_attributes.colors.contains_key(id));
        }
        assert_uv(&planned, 8, 2);
        let mut derived = out.clone();
        let new_faces = planned.output_roles["faces"]
            .iter()
            .copied()
            .collect::<BTreeSet<_>>();
        let new_vertices = created.iter().copied().collect::<BTreeSet<_>>();
        derived.faces.retain(|id, _| new_faces.contains(id));
        derived.vertices.retain(|id, _| new_vertices.contains(id));
        derived
            .edges
            .retain(|_, e| e.vertices.iter().all(|v| new_vertices.contains(v)));
        let index = spatial::SpatialIndex::new(&derived).unwrap();
        let direction = [0.6, 0., -0.8];
        let ahead = 6.25 + 0.3125 + 1.;
        assert!(
            index
                .ray_cast([-0.6 * ahead, 0., height + 0.8 * ahead], direction)
                .unwrap()
                .is_none()
        );
        let band = index
            .ray_cast(
                [1. - 0.6 * ahead, 0., height + 0.75 + 0.8 * ahead],
                direction,
            )
            .unwrap()
            .unwrap();
        assert!(planned.output_roles["top"].contains(&band.face));
    }
    assert_eq!(before, serde_json::to_vec(&source).unwrap());
}
#[test]
fn normal_only_detachment_negative_offset_and_original_records_stay_exact() {
    let mut m = source();
    for point in m.vertices.values_mut() {
        point[1] += 1.;
        if point[1] == 0. {
            point[1] = -0.;
        }
    }
    for f in m.faces.values_mut() {
        f.corner_uvs[0][0] = -0.;
    }
    for (&id, f) in &m.faces {
        m.game_attributes.uv1.insert(
            id,
            f.vertices
                .iter()
                .map(|v| [m.vertices[v][0], m.vertices[v][1]])
                .collect(),
        );
        m.game_attributes.colors.insert(
            id,
            (0..f.vertices.len())
                .map(|i| [i as f32 / 4., 0.25, 0.75, 1.])
                .collect(),
        );
    }
    for e in m.edges.values_mut() {
        e.vertices.reverse();
        e.seam = true;
        e.crease = -0.;
    }
    let mut orphaned = m.clone();
    let isolated = VertexId(orphaned.next_id);
    orphaned.next_id += 1;
    orphaned.vertices.insert(isolated, [23., -0., -1.]);
    let error = plan(&orphaned, &op(&orphaned, params(0.5))).unwrap_err();
    assert!(error.to_string().contains("isolated vertex"), "{error}");
    validate(&m).unwrap();
    for offset in [1.25, -6.25] {
        let mut p = params(0.5);
        p.start_offset = offset;
        let planned = plan(&m, &op(&m, p)).unwrap();
        let out = evaluate_reference(&planned).unwrap();
        preserved(&m, &out);
        assert!((volume(&out) - volume(&m) - 18525. / 8192.).abs() < 1e-12);
        if offset == 1.25 {
            let created = &planned.vertex_roles["created"];
            for axis in 0..3 {
                let old = m
                    .faces
                    .values()
                    .flat_map(|f| f.vertices.iter())
                    .map(|v| m.vertices[v][axis])
                    .collect::<Vec<_>>();
                let new = created
                    .iter()
                    .map(|v| out.vertices[v][axis])
                    .collect::<Vec<_>>();
                assert!(
                    old.iter().copied().fold(f32::NEG_INFINITY, f32::max)
                        >= new.iter().copied().fold(f32::INFINITY, f32::min)
                );
                assert!(
                    new.iter().copied().fold(f32::NEG_INFINITY, f32::max)
                        >= old.iter().copied().fold(f32::INFINITY, f32::min)
                );
            }
        }
    }
}
fn cube() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap()
}
#[track_caller]
fn rejected(m: &PolyMesh, operation: Operation) -> ModelError {
    let before = serde_json::to_vec(m).unwrap();
    let error = plan(m, &operation)
        .err()
        .expect("invalid section extrusion accepted");
    assert_eq!(before, serde_json::to_vec(m).unwrap());
    error
}
#[test]
fn exact_touch_and_rounding_closed_gap_reject_without_epsilon() {
    let m = cube();
    let p = Params {
        plane: Plane {
            origin: [0.; 3],
            normal: [0., 0., 1.],
        },
        start_offset: 1.,
        thickness: 0.25,
        material: 71,
        coordinate_bound: 4.,
        max_rounding_error: 1e-6,
    };
    for offset in [0., 1., f64::from_bits(1f64.to_bits() + 1)] {
        let mut q = p.clone();
        q.start_offset = offset;
        let e = rejected(&m, op(&m, q));
        assert!(e.to_string().contains("gap"), "{e}");
    }
    let mut gap = p.clone();
    gap.start_offset = f64::from(f32::from_bits(1f32.to_bits() + 1));
    let good = plan(&m, &op(&m, gap)).unwrap();
    evaluate_reference(&good).unwrap();
    let mut lower = p;
    lower.start_offset = -1.5;
    let out = evaluate_reference(&plan(&m, &op(&m, lower)).unwrap()).unwrap();
    assert!((volume(&out) - 9.).abs() < 1e-12);
}
#[test]
fn invalid_controls_domains_and_unresolved_layers_reject_atomically() {
    let m = source();
    let mut bad = Vec::new();
    for thickness in [0., -1., f64::NAN, f64::from_bits(1)] {
        let mut p = params(0.5);
        p.thickness = thickness;
        bad.push(p);
    }
    for offset in [f64::INFINITY, f64::NAN] {
        let mut p = params(0.5);
        p.start_offset = offset;
        bad.push(p);
    }
    let mut p = params(0.5);
    p.coordinate_bound = 4.;
    bad.push(p);
    let mut p = params(0.5);
    p.max_rounding_error = -1.;
    bad.push(p);
    let mut p = params(0.5);
    p.start_offset = 6.3;
    bad.push(p);
    let mut p = params(0.5);
    p.plane.normal = [0.; 3];
    bad.push(p);
    for p in bad {
        rejected(&m, op(&m, p));
    }
    let ids = m.faces.keys().copied().collect::<Vec<_>>();
    rejected(
        &m,
        Operation::ExtrudeSection {
            faces: ids[..15].to_vec(),
            params: Box::new(params(0.5)),
        },
    );
    let mut both = cube();
    let original = both.clone();
    let shift = both.next_id;
    for (&id, p) in &original.vertices {
        both.vertices
            .insert(VertexId(id.0 + shift), [p[0] + 4., p[1], p[2]]);
    }
    for (&id, f) in &original.faces {
        let mut f = f.clone();
        for v in &mut f.vertices {
            v.0 += shift;
        }
        both.faces.insert(FaceId(id.0 + shift), f);
    }
    for (&id, e) in &original.edges {
        let mut e = e.clone();
        for v in &mut e.vertices {
            v.0 += shift;
        }
        both.edges.insert(EdgeId(id.0 + shift), e);
    }
    both.next_id = 2 * shift;
    validate(&both).unwrap();
    let mut p = params(0.);
    p.plane.normal = [0., 0., 1.];
    let error = rejected(&both, op(&both, p));
    assert!(
        error.to_string().contains("exactly one section region"),
        "{error}"
    );
}
#[test]
fn source_height_edit_recomputes_world_section_instead_of_reusing_a_copied_profile() {
    let mut params_source: indexed_surface::Params =
        serde_json::from_str(include_str!("fixtures/section-mating-source.params.json")).unwrap();
    for i in [4, 5, 6, 7, 12, 13, 14, 15] {
        params_source.positions[i][2] += 2.;
    }
    let m = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::IndexedSurface {
                params: Box::new(params_source),
            },
        )
        .unwrap(),
    )
    .unwrap();
    let out = evaluate_reference(&plan(&m, &op(&m, params(1.5))).unwrap()).unwrap();
    assert!((volume(&m) - 451. / 24.).abs() < 1e-12);
    assert!((volume(&out) - volume(&m) - 66475. / 32768.).abs() < 1e-12);
    let before = source();
    let prior = plan(&before, &op(&before, params(1.5))).unwrap();
    let old = prior.vertex_roles["created"]
        .iter()
        .map(|v| prior.topology.vertices[v].map(f32::to_bits))
        .collect::<BTreeSet<_>>();
    let new = out
        .vertices
        .iter()
        .filter(|(id, _)| !m.vertices.contains_key(*id))
        .map(|(_, p)| p.map(f32::to_bits))
        .collect::<BTreeSet<_>>();
    assert_ne!(old, new);
}
#[test]
fn world_targets_round_once_and_do_not_use_a_binary32_local_sketch() {
    let m = source();
    let mut p = params(0.5);
    p.start_offset = 6.3;
    p.max_rounding_error = 1e-6;
    let report =
        plane_trim::inspect_section(&m, &m.faces.keys().copied().collect::<Vec<_>>(), &p.plane)
            .unwrap();
    let region = &report.regions[0];
    let world = region
        .outer
        .iter()
        .chain(region.holes.iter().flatten())
        .collect::<Vec<_>>();
    let local = region
        .profile
        .outer
        .iter()
        .chain(region.profile.holes.iter().flat_map(|h| &h.points))
        .collect::<Vec<_>>();
    let mut exact = BTreeSet::new();
    let mut wrong = BTreeSet::new();
    for off in [p.start_offset, p.start_offset + p.thickness] {
        for (point, xy) in world.iter().zip(&local) {
            exact.insert(
                std::array::from_fn::<_, 3, _>(|k| {
                    (point[k] + report.frame.normal[k] * off) as f32
                })
                .map(f32::to_bits),
            );
            wrong.insert(
                std::array::from_fn::<_, 3, _>(|k| {
                    report.frame.origin[k] as f32
                        + report.frame.x[k] as f32 * xy[0] as f32
                        + report.frame.y[k] as f32 * xy[1] as f32
                        + report.frame.normal[k] as f32 * off as f32
                })
                .map(f32::to_bits),
            );
        }
    }
    assert_ne!(
        exact, wrong,
        "negative control must expose premature narrowing"
    );
    let planned = plan(&m, &op(&m, p)).unwrap();
    assert_eq!(
        planned.vertex_roles["created"]
            .iter()
            .map(|v| planned.topology.vertices[v].map(f32::to_bits))
            .collect::<BTreeSet<_>>(),
        exact
    );
}
#[test]
fn world_x_only_gap_is_valid_even_when_the_normal_intervals_overlap() {
    let mut s: indexed_surface::Params =
        serde_json::from_str(include_str!("fixtures/section-mating-source.params.json")).unwrap();
    for i in [4, 5, 6, 7, 12, 13, 14, 15] {
        s.positions[i][2] += 10.;
    }
    let m = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::IndexedSurface {
                params: Box::new(s),
            },
        )
        .unwrap(),
    )
    .unwrap();
    let p = params(3.75);
    let planned = plan(&m, &op(&m, p)).unwrap();
    let out = evaluate_reference(&planned).unwrap();
    preserved(&m, &out);
    let made = planned.vertex_roles["created"]
        .iter()
        .map(|v| out.vertices[v].map(f64::from))
        .collect::<Vec<_>>();
    let old = m
        .vertices
        .values()
        .map(|p| p.map(f64::from))
        .collect::<Vec<_>>();
    let minimum =
        |p: &[[f64; 3]], axis: usize| p.iter().map(|p| p[axis]).fold(f64::INFINITY, f64::min);
    let maximum =
        |p: &[[f64; 3]], axis: usize| p.iter().map(|p| p[axis]).fold(f64::NEG_INFINITY, f64::max);
    assert_eq!(minimum(&old, 0) - maximum(&made, 0), 1. / 16.);
    let dot = |p: &[f64; 3]| -0.6 * p[0] + 0.8 * p[2];
    let a = old.iter().map(dot).fold(f64::NEG_INFINITY, f64::max);
    let b = made.iter().map(dot).fold(f64::INFINITY, f64::min);
    assert!(a > b);
    for axis in [1, 2] {
        assert!(maximum(&old, axis) >= minimum(&made, axis));
        assert!(maximum(&made, axis) >= minimum(&old, axis));
    }
}
fn pair(mut a: [VertexId; 2]) -> [VertexId; 2] {
    a.sort();
    a
}
fn assert_uv(p: &OperationPlan, corners: usize, rims: usize) {
    let m = &p.topology;
    let caps = p.output_roles["bottom"]
        .iter()
        .chain(&p.output_roles["top"])
        .copied()
        .collect::<BTreeSet<_>>();
    let walls = p.output_roles["walls"]
        .iter()
        .copied()
        .collect::<BTreeSet<_>>();
    let mut owners = BTreeMap::<[VertexId; 2], Vec<FaceId>>::new();
    for id in &p.output_roles["faces"] {
        let f = &m.faces[id];
        for t in face_triangles(m, f).unwrap() {
            let uv = t.map(|i| f.corner_uvs[i]);
            assert_eq!(
                mesh_core::orient2d_filtered(uv[0], uv[1], uv[2]).unwrap(),
                1,
                "{id:?}"
            );
        }
        for (a, b) in f.boundary_corner_pairs().unwrap() {
            owners
                .entry(pair([f.vertices[a], f.vertices[b]]))
                .or_default()
                .push(*id);
        }
    }
    let (mut seams, mut wraps, mut cap_joins, mut wall_joins) = (0, 0, 0, 0);
    for edge in m.edges.values() {
        let Some(ids) = owners.get(&pair(edge.vertices)) else {
            continue;
        };
        assert_eq!(ids.len(), 2);
        let corner = |face: FaceId, v: VertexId| {
            let f = &m.faces[&face];
            f.corner_uvs[f.vertices.iter().position(|&i| i == v).unwrap()]
        };
        let cap_count = ids.iter().filter(|id| caps.contains(id)).count();
        if edge.seam {
            seams += 1;
            assert_eq!(edge.crease.to_bits(), 0f32.to_bits());
        }
        if cap_count == 2 {
            assert!(!edge.seam);
            cap_joins += 1;
            for v in edge.vertices {
                assert_eq!(
                    corner(ids[0], v).map(f32::to_bits),
                    corner(ids[1], v).map(f32::to_bits)
                );
            }
        } else if cap_count == 1 {
            assert!(edge.seam);
        } else {
            assert!(ids.iter().all(|id| walls.contains(id)));
            if edge.seam {
                wraps += 1;
                for v in edge.vertices {
                    let a = corner(ids[0], v);
                    let b = corner(ids[1], v);
                    assert_eq!(a[1], b[1]);
                    assert!((a[0] == 0. && b[0] == 1.) || (a[0] == 1. && b[0] == 0.));
                }
            } else {
                wall_joins += 1;
                for v in edge.vertices {
                    assert_eq!(
                        corner(ids[0], v).map(f32::to_bits),
                        corner(ids[1], v).map(f32::to_bits)
                    );
                }
            }
        }
    }
    assert_eq!(seams, 2 * corners + rims);
    assert_eq!(wraps, rims);
    assert!(cap_joins > 0);
    assert_eq!(wall_joins, corners - rims);
}
#[test]
fn two_holes_have_coherent_cap_charts_wall_strips_and_exact_seam_roles() {
    let profile = Profile {
        outer: ProfileShape::Rectangle {
            center: [0.; 2],
            size: [6., 4.],
        },
        holes: vec![
            ProfileHole {
                name: "left".into(),
                shape: ProfileShape::Rectangle {
                    center: [-1.5, 0.],
                    size: [1.; 2],
                },
            },
            ProfileHole {
                name: "right".into(),
                shape: ProfileShape::Rectangle {
                    center: [1.5, 0.],
                    size: [1.; 2],
                },
            },
        ],
    };
    let flat = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile { profile }),
        )
        .unwrap(),
    )
    .unwrap();
    let face = *flat.faces.keys().next().unwrap();
    let solid =
        evaluate_reference(&plan(&flat, &Operation::ExtrudeProfile { face, height: 2. }).unwrap())
            .unwrap();
    let m = evaluate_reference(
        &plan(
            &solid,
            &Operation::TriangulateFaces {
                faces: solid.faces.keys().copied().collect(),
            },
        )
        .unwrap(),
    )
    .unwrap();
    validate(&m).unwrap();
    let p = Params {
        plane: Plane {
            origin: [0., 0., 1.],
            normal: [0., 0., 1.],
        },
        start_offset: 3.,
        thickness: 0.3125,
        material: 71,
        coordinate_bound: 32.,
        max_rounding_error: 0.,
    };
    let planned = plan(&m, &op(&m, p)).unwrap();
    assert_uv(&planned, 12, 3);
    assert_eq!(planned.output_roles["faces"].len(), 40);
    assert_eq!(planned.output_roles["walls"].len(), 12);
    assert_eq!(planned.output_roles["hole_0"].len(), 4);
    assert_eq!(planned.output_roles["hole_1"].len(), 4);
    for name in ["bottom", "top"] {
        let mut total = 0.;
        for id in &planned.output_roles[name] {
            let f = &planned.topology.faces[id];
            let [a, b, c] = <[VertexId; 3]>::try_from(f.vertices.as_slice())
                .unwrap()
                .map(|v| {
                    f.corner_uvs[f.vertices.iter().position(|&x| x == v).unwrap()].map(f64::from)
                });
            total += ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) / 2.;
        }
        assert!((total - 11. / 18.).abs() < 1e-6);
    }
}
