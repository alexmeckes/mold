use mesh_model::{
    game::{Edit, GameOperation},
    stitch_boundary_loops::Params,
    *,
};
use std::collections::{BTreeMap, BTreeSet};
const FROZEN: &str = include_str!("fixtures/fine-collar-open-components.mesh.json");
fn source() -> PolyMesh {
    assert_eq!(
        FROZEN
            .bytes()
            .fold(0xcbf29ce484222325u64, |hash, byte| (hash ^ u64::from(byte))
                .wrapping_mul(0x100000001b3)),
        0xc67a98dd149443da
    );
    serde_json::from_str(FROZEN).unwrap()
}
fn pair(mut p: [VertexId; 2]) -> [VertexId; 2] {
    p.sort();
    p
}
fn incidence(m: &PolyMesh) -> BTreeMap<[VertexId; 2], usize> {
    let mut result = BTreeMap::new();
    for face in m.faces.values() {
        for (i, j) in face.boundary_corner_pairs().unwrap() {
            *result
                .entry(pair([face.vertices[i], face.vertices[j]]))
                .or_default() += 1;
        }
    }
    result
}
fn rim(m: &PolyMesh, z: f32) -> Vec<EdgeId> {
    let counts = incidence(m);
    m.edges
        .iter()
        .filter(|(_, e)| {
            counts[&pair(e.vertices)] == 1 && e.vertices.iter().all(|v| m.vertices[v][2] == z)
        })
        .map(|(&id, _)| id)
        .collect()
}
fn vertex(m: &PolyMesh, point: [f32; 3]) -> VertexId {
    *m.vertices.iter().find(|(_, p)| **p == point).unwrap().0
}
fn controls(m: &PolyMesh) -> Operation {
    Operation::StitchBoundaryLoops {
        primary: rim(m, 1.),
        moving: rim(m, 1.125),
        params: Box::new(Params {
            primary_start: vertex(m, [-1., -0.5, 1.]),
            moving_start: vertex(m, [-1., -0.5, 1.125]),
            max_displacement: 0.125,
        }),
    }
}
fn rejected(m: &PolyMesh, op: &Operation) -> ModelError {
    let before = serde_json::to_vec(m).unwrap();
    let e = plan(m, op).unwrap_err();
    assert_eq!(before, serde_json::to_vec(m).unwrap());
    e
}
fn volume(mesh: &PolyMesh) -> f64 {
    let m = triangulate(mesh).unwrap();
    m.mesh
        .triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| m.mesh.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
fn preserved(m: &PolyMesh, p: &OperationPlan) {
    let out = evaluate_reference(p).unwrap();
    let fixed = &p.vertex_roles["seam"];
    let map = m
        .vertices
        .iter()
        .filter(|(_, q)| q[2] == 1.125)
        .map(|(&id, point)| {
            let target = *fixed
                .iter()
                .find(|v| out.vertices[*v][0..2] == point[0..2])
                .unwrap();
            (id, target)
        })
        .collect::<BTreeMap<_, _>>();
    let remap = |v: VertexId| *map.get(&v).unwrap_or(&v);
    assert_eq!(out.next_id, m.next_id);
    assert_eq!(out.faces.len(), m.faces.len());
    assert_eq!(out.vertices.len(), m.vertices.len() - 5);
    assert_eq!(out.edges.len(), m.edges.len() - 5);
    for (&id, point) in &m.vertices {
        if map.contains_key(&id) {
            assert!(!out.vertices.contains_key(&id));
        } else {
            assert_eq!(point.map(f32::to_bits), out.vertices[&id].map(f32::to_bits));
        }
    }
    for (&id, face) in &m.faces {
        let mut expected = face.clone();
        expected.vertices = expected.vertices.into_iter().map(remap).collect();
        assert_eq!(
            serde_json::to_vec(&expected).unwrap(),
            serde_json::to_vec(&out.faces[&id]).unwrap()
        );
        assert_eq!(
            face_triangles(m, face).unwrap(),
            face_triangles(&out, &out.faces[&id]).unwrap()
        );
        assert_eq!(p.provenance[&id], [id]);
    }
    assert_eq!(
        serde_json::to_vec(&m.game_attributes).unwrap(),
        serde_json::to_vec(&out.game_attributes).unwrap()
    );
    let retired = rim(m, 1.125);
    for (&id, e) in &m.edges {
        if retired.contains(&id) {
            assert!(!out.edges.contains_key(&id));
        } else {
            let mut expected = e.clone();
            expected.vertices = expected.vertices.map(remap);
            assert_eq!(
                serde_json::to_vec(&expected).unwrap(),
                serde_json::to_vec(&out.edges[&id]).unwrap()
            );
        }
    }
}
fn reverse_ids(m: &PolyMesh) -> PolyMesh {
    let v = |id: VertexId| VertexId(m.next_id - id.0);
    let f = |id: FaceId| FaceId(m.next_id - id.0);
    PolyMesh {
        vertices: m.vertices.iter().map(|(&id, &p)| (v(id), p)).collect(),
        faces: m
            .faces
            .iter()
            .map(|(&id, face)| {
                let mut face = face.clone();
                face.vertices = face.vertices.into_iter().map(v).collect();
                (f(id), face)
            })
            .collect(),
        edges: m
            .edges
            .iter()
            .map(|(&id, edge)| {
                let mut e = edge.clone();
                e.vertices = e.vertices.map(v);
                (EdgeId(m.next_id - id.0), e)
            })
            .collect(),
        game_attributes: game::Attributes {
            uv1: m
                .game_attributes
                .uv1
                .iter()
                .map(|(&id, uv)| (f(id), uv.clone()))
                .collect(),
            colors: m
                .game_attributes
                .colors
                .iter()
                .map(|(&id, colors)| (f(id), colors.clone()))
                .collect(),
        },
        next_id: m.next_id,
    }
}
#[test]
fn real_fine_collar_selectively_stitches_where_global_weld_rejects() {
    let m = source();
    assert_eq!(
        (m.vertices.len(), m.edges.len(), m.faces.len()),
        (35, 60, 27)
    );
    let e = rejected(
        &m,
        &Operation::Game(GameOperation::Edit {
            faces: m.faces.keys().copied().collect(),
            edit: Edit::Weld { tolerance: 0.125 },
        }),
    );
    assert!(
        e.to_string().contains("weld only joins boundary vertices"),
        "{e}"
    );
    for source in [m.clone(), reverse_ids(&m)] {
        let op = controls(&source);
        let p = plan(&source, &op).unwrap();
        assert!(p.literal_positions);
        preserved(&source, &p);
        let out = evaluate_reference(&p).unwrap();
        assert_eq!(
            (out.vertices.len(), out.edges.len(), out.faces.len()),
            (30, 55, 27)
        );
        assert!((volume(&out) - 4.3865966796875).abs() < 2e-14);
        assert!(incidence(&out).values().all(|&n| n == 2));
        assert_eq!(p.output_roles["faces"].len(), 10);
        assert_eq!(p.output_roles["primary"].len(), 5);
        assert_eq!(p.output_roles["moving"].len(), 5);
        assert_eq!(p.vertex_roles["seam"].len(), 5);
        assert_eq!(p.edge_roles["seam"].len(), 5);
        let Operation::StitchBoundaryLoops { params, .. } = &op else {
            unreachable!()
        };
        assert_eq!(p.vertex_roles["seam"][0], params.primary_start);
        assert!(
            out.vertices.values().filter(|v| v[2] == 1.1875).count() == 5,
            "narrow collar row stays untouched"
        );
        validate(&out).unwrap();
        let encoded = serde_json::to_string(&op).unwrap();
        assert_eq!(op, serde_json::from_str::<Operation>(&encoded).unwrap());
    }
}
#[test]
fn stitch_preserves_both_sides_corner_fields_explicit_diagonals_and_signed_zero() {
    let mut m = source();
    for (&id, f) in &mut m.faces {
        if f.vertices.len() == 4 {
            f.quad_diagonal = Some(QuadDiagonal::OneThree);
        }
        f.shading = FaceShading::Smooth;
        f.corner_uvs = (0..f.vertices.len())
            .map(|i| [i as f32 / 8., -0.])
            .collect();
        m.game_attributes
            .uv1
            .insert(id, vec![[-0., 0.25]; f.vertices.len()]);
        m.game_attributes
            .colors
            .insert(id, vec![[0.25, 0.5, 0.75, 1.]; f.vertices.len()]);
    }
    for e in m.edges.values_mut() {
        e.seam = true;
        e.crease = -0.;
    }
    let mut op = controls(&m);
    let p = plan(&m, &op).unwrap();
    preserved(&m, &p);
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(
        out.faces
            .values()
            .map(|f| f.material)
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([2, 7])
    );
    assert!(
        p.edge_roles["seam"]
            .iter()
            .all(|id| out.edges[id].crease.to_bits() == (-0f32).to_bits())
    );
    if let Operation::StitchBoundaryLoops {
        primary, moving, ..
    } = &mut op
    {
        primary.reverse();
        moving.rotate_left(2);
    }
    let reordered = plan(&m, &op).unwrap();
    assert_eq!(
        serde_json::to_vec(&p.topology).unwrap(),
        serde_json::to_vec(&reordered.topology).unwrap()
    );
    // Primary seam +/-0 payloads are retained even though source matching treats
    // physical zero signs equally. Keep all original unrelated positions literal.
    for point in m.vertices.values_mut() {
        point[2] -= 1.;
        if point[2] == 0. {
            point[2] = -0.;
        }
    }
    let shifted = plan(&m, &op).unwrap();
    let out = evaluate_reference(&shifted).unwrap();
    for id in &shifted.vertex_roles["seam"] {
        assert_eq!(out.vertices[id][2].to_bits(), (-0f32).to_bits());
    }
}
#[test]
fn stitch_exact_combined_gap_bound_is_separate_from_shape_conditioning() {
    let mut m = source();
    let mut op = controls(&m);
    let moving_vertices = m
        .faces
        .values()
        .filter(|f| f.material == 7)
        .flat_map(|f| f.vertices.iter().copied())
        .collect::<BTreeSet<_>>();
    for id in moving_vertices {
        let point = m.vertices.get_mut(&id).unwrap();
        point[0] += 3. / 32.;
        if point[2] == 1.1875 {
            point[2] = 1.125 + 1. / 64.;
        }
    }
    let Operation::StitchBoundaryLoops { params, .. } = &mut op else {
        unreachable!()
    };
    params.max_displacement = 5. / 32.;
    validate(&m).unwrap();
    let p = plan(&m, &op).unwrap();
    let out = evaluate_reference(&p).unwrap();
    let expected = [
        (0., 1.),
        (1., 1.),
        (1.125 + 1. / 64., 1.),
        (1.5, 1.125),
        (1.875, 1.),
        (2.25, 1.),
    ]
    .windows(2)
    .map(|p| (p[1].0 - p[0].0) * (p[0].1 * p[0].1 + p[0].1 * p[1].1 + p[1].1 * p[1].1) / 3.)
    .sum::<f64>()
        * 1.875;
    assert!((volume(&out) - expected).abs() < 2e-14);
    for (&id, point) in &m.vertices {
        if out.vertices.contains_key(&id) {
            assert_eq!(point.map(f32::to_bits), out.vertices[&id].map(f32::to_bits));
        }
    }
    let mut below = op.clone();
    if let Operation::StitchBoundaryLoops { params, .. } = &mut below {
        params.max_displacement = params.max_displacement.next_down();
    }
    assert!(
        rejected(&m, &below)
            .to_string()
            .contains("authored f64 max_displacement")
    );
    // The same exactly represented motion can independently fail conditioning.
    // A large dyadic translation is not permission to waive that guard.
    for point in m.vertices.values_mut() {
        point[0] += 65536.;
    }
    validate(&m).unwrap();
    assert!(
        rejected(&m, &op)
            .to_string()
            .contains("dimension-relative f32 target resolution")
    );
}
#[test]
fn stitch_rejects_wrong_targets_policy_conflicts_and_capacity_atomically() {
    let m = source();
    let op = controls(&m);
    let Operation::StitchBoundaryLoops {
        primary,
        moving,
        params,
    } = &op
    else {
        unreachable!()
    };
    let make = |a: Vec<EdgeId>, b: Vec<EdgeId>, p: Params| Operation::StitchBoundaryLoops {
        primary: a,
        moving: b,
        params: Box::new(p),
    };
    let mut wrong_start = (**params).clone();
    wrong_start.moving_start = params.primary_start;
    rejected(&m, &make(primary.clone(), moving.clone(), wrong_start));
    let mut shifted = (**params).clone();
    shifted.moving_start = m.edges[&moving[0]]
        .vertices
        .into_iter()
        .find(|id| *id != params.moving_start)
        .unwrap();
    assert!(
        rejected(&m, &make(primary.clone(), moving.clone(), shifted))
            .to_string()
            .contains("max_displacement")
    );
    let mut wrong_kind = primary.clone();
    wrong_kind[0] = EdgeId(m.faces.keys().next().unwrap().0);
    rejected(&m, &make(wrong_kind, moving.clone(), (**params).clone()));
    let mut duplicate = primary.clone();
    duplicate[1] = duplicate[0];
    rejected(&m, &make(duplicate, moving.clone(), (**params).clone()));
    rejected(
        &m,
        &make(primary[..4].to_vec(), moving.clone(), (**params).clone()),
    );
    rejected(
        &m,
        &make(
            vec![primary[0]; 65],
            vec![moving[0]; 65],
            (**params).clone(),
        ),
    );
    let counts = incidence(&m);
    let interior = *m
        .edges
        .iter()
        .find(|(_, e)| counts[&pair(e.vertices)] == 2)
        .unwrap()
        .0;
    let mut bad = primary.clone();
    bad[0] = interior;
    assert!(
        rejected(&m, &make(bad, moving.clone(), (**params).clone()))
            .to_string()
            .contains("exactly one incident")
    );
    rejected(
        &m,
        &make(primary.clone(), primary.clone(), (**params).clone()),
    );
    for limit in [-1., f64::INFINITY, f64::NAN, 1e6 + 1.] {
        let mut p = (**params).clone();
        p.max_displacement = limit;
        rejected(&m, &make(primary.clone(), moving.clone(), p));
    }
    for (seam, crease) in [(true, 0.), (false, 0.5), (false, -0.)] {
        let mut changed = m.clone();
        let edge = changed.edges.get_mut(&moving[0]).unwrap();
        edge.seam = seam;
        edge.crease = crease;
        assert!(rejected(&changed, &op).to_string().contains("bit-for-bit"));
    }
    let mut too_small = (**params).clone();
    too_small.max_displacement = 0.125f64.next_down();
    assert!(
        rejected(&m, &make(primary.clone(), moving.clone(), too_small))
            .to_string()
            .contains("authored f64")
    );
    let mut oversized = m.clone();
    while oversized.faces.len() <= 4096 {
        oversized.faces.insert(
            FaceId(oversized.next_id),
            m.faces.values().next().unwrap().clone(),
        );
        oversized.next_id += 1;
    }
    assert!(
        rejected(&oversized, &op)
            .to_string()
            .contains("source exceeds")
    );
    // Removing the duct end cap creates another rim on the primary component.
    let mut one_component = m.clone();
    one_component
        .faces
        .retain(|_, f| !f.vertices.iter().all(|v| m.vertices[v][2] == 0.));
    validate(&one_component).unwrap();
    let mut p = (**params).clone();
    p.moving_start = vertex(&m, [-1., -0.5, 0.]);
    p.max_displacement = 1.;
    let e = rejected(
        &one_component,
        &make(primary.clone(), rim(&one_component, 0.), p),
    );
    assert!(
        e.to_string()
            .contains("distinct complete source face components")
    );
}
fn indexed(source: &PolyMesh, positions: Vec<[f64; 3]>, faces: Vec<Vec<u32>>) -> PolyMesh {
    evaluate_reference(
        &plan(
            source,
            &Operation::IndexedSurface {
                params: Box::new(indexed_surface::Params {
                    positions,
                    faces,
                    face_groups: BTreeMap::new(),
                    vertex_groups: BTreeMap::new(),
                    coordinate_bound: 16.,
                    max_rounding_error: 0.,
                    material: 9,
                }),
            },
        )
        .unwrap(),
    )
    .unwrap()
}
#[test]
fn stitch_rejects_unrelated_edge_reuse_and_retains_exact_contact_audit() {
    // Two triangulated published disks have an interior chord in addition to
    // their selected rim. Coalescing those unselected chord IDs is forbidden.
    let disks = indexed(
        &PolyMesh::default(),
        vec![
            [-1., -1., 0.],
            [1., -1., 0.],
            [1., 1., 0.],
            [-1., 1., 0.],
            [-1., -1., 0.125],
            [1., -1., 0.125],
            [1., 1., 0.125],
            [-1., 1., 0.125],
        ],
        vec![vec![0, 1, 2], vec![0, 2, 3], vec![4, 6, 5], vec![4, 7, 6]],
    );
    let op = Operation::StitchBoundaryLoops {
        primary: rim(&disks, 0.),
        moving: rim(&disks, 0.125),
        params: Box::new(Params {
            primary_start: vertex(&disks, [-1., -1., 0.]),
            moving_start: vertex(&disks, [-1., -1., 0.125]),
            max_displacement: 0.125,
        }),
    };
    assert!(
        rejected(&disks, &op)
            .to_string()
            .contains("reuse an unrelated edge")
    );
    let base = source();
    let op = controls(&base);
    for first_y in [-0.5, (-0.5f32).next_up()] {
        let m = indexed(
            &base,
            vec![
                [-0.25, f64::from(first_y), 1.0625],
                [0.25, f64::from((-0.5f32).next_down()), 1.0625],
                [0., -0.625, 1.0625],
            ],
            vec![vec![0, 1, 2]],
        );
        let error = rejected(&m, &op);
        let ModelError::Intersection { diagnostics, .. } = error else {
            panic!("expected the stitched collar to contact the obstacle: {error}");
        };
        let obstacle = *m.faces.last_key_value().unwrap().0;
        assert!(!diagnostics.is_empty());
        assert!(diagnostics.iter().all(|d| {
            d.faces.contains(&obstacle) && d.faces.iter().any(|id| base.faces.contains_key(id))
        }));
    }
    let clear = indexed(
        &base,
        vec![
            [-0.25, f64::from((-0.5f32).next_down()), 1.0625],
            [0.25, f64::from((-0.5f32).next_down()), 1.0625],
            [0., -0.625, 1.0625],
        ],
        vec![vec![0, 1, 2]],
    );
    validate(&evaluate_reference(&plan(&clear, &op).unwrap()).unwrap()).unwrap();
}
#[test]
fn stitch_rejects_incident_orientation_collapse_and_nonplanarity_without_repairing_faces() {
    let base = source();
    let mut op = controls(&base);
    if let Operation::StitchBoundaryLoops { params, .. } = &mut op {
        params.max_displacement = 5.;
    }
    for top in [1.25, 1.1875] {
        let mut m = base.clone();
        let primary_vertices = m
            .faces
            .values()
            .filter(|f| f.material == 2)
            .flat_map(|f| f.vertices.iter().copied())
            .collect::<BTreeSet<_>>();
        for id in primary_vertices {
            let p = m.vertices.get_mut(&id).unwrap();
            p[0] += 4.;
            if p[2] == 1. {
                p[2] = top;
            }
        }
        for f in m.faces.values_mut() {
            if f.vertices.len() == 4 {
                f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
            }
        }
        validate(&m).unwrap();
        let e = rejected(&m, &op);
        assert!(
            e.to_string().contains("inverts") || e.to_string().contains("degenerate"),
            "{e}"
        );
    }
    let mut warped = base.clone();
    let mut controlled = controls(&warped);
    if let Operation::StitchBoundaryLoops { params, .. } = &mut controlled {
        warped.vertices.get_mut(&params.primary_start).unwrap()[0] += 0.0625;
        params.max_displacement = 0.25;
    }
    for f in warped.faces.values_mut() {
        if f.material == 2 && f.vertices.len() == 4 {
            f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        }
    }
    validate(&warped).unwrap();
    assert!(
        rejected(&warped, &controlled)
            .to_string()
            .contains("nonplanar")
    );
}
