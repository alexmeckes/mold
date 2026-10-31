//! Independent represented-surface, solid-volume and configured-device evidence.
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::{
    EdgeId, FaceId, FaceShading, PolyEdge, PolyFace, QuadDiagonal, VertexId,
    precise::{
        self, PreciseMeshV1, PreciseOperationPlanV1, connections, constructors, profile_solid,
    },
};
use std::collections::BTreeMap;

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.into_iter().zip(b).map(|(x, y)| x * y).sum()
}
fn triangles(mesh: &PreciseMeshV1) -> Vec<[[f64; 3]; 3]> {
    mesh.faces
        .values()
        .flat_map(|f| {
            let indices = match (f.vertices.len(), f.quad_diagonal) {
                (3, _) => vec![[0, 1, 2]],
                (4, Some(QuadDiagonal::OneThree)) => vec![[0, 1, 3], [1, 2, 3]],
                (4, _) => vec![[0, 1, 2], [0, 2, 3]],
                _ => panic!("connection fixture requires triangles or quads"),
            };
            indices
                .into_iter()
                .map(|t| t.map(|i| mesh.vertices[&f.vertices[i]]))
                .collect::<Vec<_>>()
        })
        .collect()
}
fn area(mesh: &PreciseMeshV1) -> f64 {
    triangles(mesh)
        .into_iter()
        .map(|[a, b, c]| dot(cross(sub(b, a), sub(c, a)), cross(sub(b, a), sub(c, a))).sqrt() * 0.5)
        .sum()
}
fn volume(mesh: &PreciseMeshV1) -> f64 {
    let origin = *mesh.vertices.values().next().unwrap();
    triangles(mesh)
        .into_iter()
        .map(|[a, b, c]| dot(sub(a, origin), cross(sub(b, origin), sub(c, origin))) / 6.)
        .sum()
}
fn incidence(mesh: &PreciseMeshV1) -> BTreeMap<[VertexId; 2], Vec<[VertexId; 2]>> {
    let mut incidence = BTreeMap::<_, Vec<_>>::new();
    for f in mesh.faces.values() {
        for (a, b) in f.boundary_corner_pairs().unwrap() {
            let directed = [f.vertices[a], f.vertices[b]];
            let mut pair = directed;
            pair.sort();
            incidence.entry(pair).or_default().push(directed);
        }
    }
    incidence
}
fn closed_duct(mesh: &PreciseMeshV1, expected: f64) {
    assert!(
        (volume(mesh) - expected).abs() < 1e-10,
        "volume {} != {expected}",
        volume(mesh)
    );
    assert_eq!(
        mesh.vertices.len() as i64 - mesh.edges.len() as i64 + mesh.faces.len() as i64,
        0
    );
    assert!(
        incidence(mesh)
            .values()
            .all(|p| p.len() == 2 && p[0] == [p[1][1], p[1][0]])
    );
    // Independently walk face incidence through shared vertices. Volume and
    // Euler characteristic alone do not distinguish one duct from two tori.
    let mut by_vertex = BTreeMap::<VertexId, Vec<FaceId>>::new();
    for (id, face) in &mesh.faces {
        for vertex in &face.vertices {
            by_vertex.entry(*vertex).or_default().push(*id);
        }
    }
    let mut unseen = mesh
        .faces
        .keys()
        .copied()
        .collect::<std::collections::BTreeSet<_>>();
    let mut components = 0;
    while let Some(seed) = unseen.pop_first() {
        components += 1;
        let mut pending = vec![seed];
        while let Some(id) = pending.pop() {
            for vertex in &mesh.faces[&id].vertices {
                for adjacent in &by_vertex[vertex] {
                    if unseen.remove(adjacent) {
                        pending.push(*adjacent);
                    }
                }
            }
        }
    }
    assert_eq!(components, 1);
}
fn execute(plan: &PreciseOperationPlanV1, ctx: Option<&GpuContext>) -> PreciseMeshV1 {
    let reference = precise::execute_reference(plan).unwrap();
    let actual = if let Some(ctx) = ctx {
        let (mesh, stats) = GpuModelExecutor::new(ctx)
            .unwrap()
            .execute_precise_with_stats(ctx, plan)
            .unwrap();
        assert_eq!(stats.constructed_vertices, plan.positions.len());
        assert_eq!(
            stats.geometry_readback_bytes,
            (plan.positions.len() * 24) as u64
        );
        if plan.positions.is_empty() {
            assert!(
                [
                    stats.source_bytes,
                    stats.plan_bytes,
                    stats.output_bytes,
                    stats.geometry_readback_bytes,
                    stats.peak_bytes
                ]
                .into_iter()
                .all(|n| n == 0)
            );
            assert!(
                [
                    stats.constructed_vertices,
                    stats.constructed_faces,
                    stats.constructed_corners,
                    stats.compact_caps,
                    stats.compact_sides,
                    stats.copied_faces
                ]
                .into_iter()
                .all(|n| n == 0)
            );
            assert!(!stats.reused_resident_source);
        } else {
            assert!(stats.plan_bytes > 0 && stats.output_bytes > 0 && stats.peak_bytes > 0);
        }
        mesh
    } else {
        reference.clone()
    };
    assert_eq!(
        serde_json::to_vec(&actual).unwrap(),
        serde_json::to_vec(&reference).unwrap()
    );
    precise::validate(&actual).unwrap();
    actual
}
fn warped() -> PreciseMeshV1 {
    let vertices = BTreeMap::from([
        (VertexId(1), [0., 0., 0.]),
        (VertexId(2), [2., 0., 0.]),
        (VertexId(3), [2., 2., 1.]),
        (VertexId(4), [0., 2., 0.]),
    ]);
    let face = PolyFace {
        vertices: vec![VertexId(1), VertexId(2), VertexId(3), VertexId(4)],
        corner_uvs: vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
        material: 9,
        shading: FaceShading::Smooth,
        hole_starts: vec![],
        hole_names: vec![],
        quad_diagonal: Some(QuadDiagonal::ZeroTwo),
    };
    let mut mesh = PreciseMeshV1 {
        vertices,
        faces: BTreeMap::from([(FaceId(5), face)]),
        edges: BTreeMap::new(),
        next_id: 10,
        game_attributes: Default::default(),
    };
    for (i, pair) in [[1, 2], [2, 3], [3, 4], [4, 1]].into_iter().enumerate() {
        let mut pair = pair.map(VertexId);
        pair.sort();
        mesh.edges.insert(
            EdgeId(6 + i as u64),
            PolyEdge {
                vertices: pair,
                seam: true,
                crease: 0.375,
            },
        );
    }
    let points = mesh.faces[&FaceId(5)]
        .vertices
        .iter()
        .map(|v| mesh.vertices[v])
        .collect::<Vec<_>>();
    mesh.game_attributes.uv1.insert(
        FaceId(5),
        points
            .iter()
            .map(|p| [(p[0] + 0.125) as f32, (1.5 * p[1] - 0.25) as f32])
            .collect(),
    );
    mesh.game_attributes.colors.insert(
        FaceId(5),
        points
            .iter()
            .map(|p| [(p[0] / 2.) as f32, (p[1] / 2.) as f32, 0.25, 1.])
            .collect(),
    );
    precise::validate(&mesh).unwrap();
    mesh
}
fn affine_fields(mesh: &PreciseMeshV1) {
    for (id, f) in &mesh.faces {
        assert_eq!(f.material, 9);
        assert_eq!(f.shading, FaceShading::Smooth);
        for (i, v) in f.vertices.iter().enumerate() {
            let p = mesh.vertices[v];
            let expected_uv = [p[0] / 2., p[1] / 2.];
            let expected_uv1 = [p[0] + 0.125, 1.5 * p[1] - 0.25];
            let expected_color = [p[0] / 2., p[1] / 2., 0.25, 1.];
            for (actual, expected) in f.corner_uvs[i].iter().zip(expected_uv) {
                assert!((f64::from(*actual) - expected).abs() < 2e-7);
            }
            for (actual, expected) in mesh.game_attributes.uv1[id][i].iter().zip(expected_uv1) {
                assert!((f64::from(*actual) - expected).abs() < 5e-7);
            }
            for (k, value) in expected_color.into_iter().enumerate() {
                assert!((f64::from(mesh.game_attributes.colors[id][i][k]) - value).abs() < 2e-7);
            }
            // Independent analytical chart for the retained ZeroTwo fold.
            assert!((p[2] - 0.5 * p[0].min(p[1])).abs() < 1e-12);
        }
    }
    for t in triangles(mesh) {
        let c = std::array::from_fn::<_, 3, _>(|i| (t[0][i] + t[1][i] + t[2][i]) / 3.);
        assert!((c[2] - 0.5 * c[0].min(c[1])).abs() < 1e-12);
    }
}
fn exercise_warped(ctx: Option<&GpuContext>) {
    let source = warped();
    assert!((area(&source) - 2. * 5f64.sqrt()).abs() < 1e-12);
    let mut alternate = source.clone();
    alternate.faces.get_mut(&FaceId(5)).unwrap().quad_diagonal = Some(QuadDiagonal::OneThree);
    precise::validate(&alternate).unwrap();
    assert!((area(&alternate) - (2. + 6f64.sqrt())).abs() < 1e-12);
    assert!((area(&alternate) - area(&source)).abs() > 0.02);
    for count in [8, 12] {
        let plan = connections::resample_boundary(
            &source,
            &source.edges.keys().copied().collect::<Vec<_>>(),
            &connections::ResampleParams {
                anchors: vec![[0., 0., 0.]],
                count,
            },
        )
        .unwrap();
        let refined = execute(&plan, ctx);
        assert_eq!(plan.vertex_roles["loop_0"].len(), count as usize);
        assert_eq!(plan.positions.len(), count as usize - 4);
        for (id, p) in &source.vertices {
            assert_eq!(refined.vertices[id].map(f64::to_bits), p.map(f64::to_bits));
        }
        let diagonal = refined
            .edges
            .values()
            .find(|e| e.vertices == [VertexId(1), VertexId(3)])
            .unwrap();
        assert!(!diagonal.seam);
        assert_eq!(diagonal.crease, 0.);
        assert_eq!(incidence(&refined)[&[VertexId(1), VertexId(3)]].len(), 2);
        for e in &plan.edge_roles["loop_0"] {
            assert!(refined.edges[e].seam);
            assert_eq!(refined.edges[e].crease, 0.375);
        }
        assert!((area(&refined) - 2. * 5f64.sqrt()).abs() < 1e-11);
        affine_fields(&refined);
    }
}
fn profile() -> profile_solid::ProfileSource {
    serde_json::from_value(serde_json::json!({
        "outer":[[-2.,-2.],[2.,-2.],[2.,2.],[-2.,2.]],
        "holes":[{"name":"bore","points":[[-1.,-1.],[-1.,1.],[1.,1.],[1.,-1.]]}],
        "material":7,"shading":"flat","colors":vec![[0.25,0.5,0.75,1.];8],"uv1":true
    }))
    .unwrap()
}
fn tube(source: &PreciseMeshV1, start: f64, end: f64) -> PreciseOperationPlanV1 {
    constructors::profile_sweep(
        source,
        &profile(),
        &constructors::SweepParams {
            path: vec![[0., 0., start], [0., 0., end]],
            up: [0., 1., 0.],
            cap_ends: true,
        },
    )
    .unwrap()
}
fn constant_fields(mesh: &PreciseMeshV1) {
    assert_eq!(mesh.game_attributes.colors.len(), mesh.faces.len());
    assert_eq!(mesh.game_attributes.uv1.len(), mesh.faces.len());
    for (id, f) in &mesh.faces {
        assert_eq!(f.material, 7);
        assert_eq!(f.shading, FaceShading::Flat);
        assert!(
            mesh.game_attributes.colors[id]
                .iter()
                .all(|c| *c == [0.25, 0.5, 0.75, 1.])
        );
    }
}
fn preserve_faces(source: &PreciseMeshV1, result: &PreciseMeshV1) {
    for (id, f) in &source.faces {
        assert_eq!(&result.faces[id], f);
        assert_eq!(
            result.game_attributes.colors[id],
            source.game_attributes.colors[id]
        );
        assert_eq!(
            result.game_attributes.uv1[id],
            source.game_attributes.uv1[id]
        );
    }
}
fn exercise_hollow(ctx: Option<&GpuContext>) {
    let first = tube(&PreciseMeshV1::default(), 0., 2.);
    let first_mesh = execute(&first, ctx);
    closed_duct(&first_mesh, 24.);
    constant_fields(&first_mesh);
    // Remove and refill a genuine annular lower cap independently of the join.
    let lower_open = connections::open_boundary(
        &first_mesh,
        &first.output_roles["start_cap"],
        &connections::OpenParams {},
    )
    .unwrap();
    assert!(lower_open.positions.is_empty());
    let lower_mesh = execute(&lower_open, ctx);
    let recap = connections::cap_boundary(
        &lower_mesh,
        &lower_open.edge_roles["boundary"],
        &connections::CapParams {
            anchors: vec![[-2., -2., 0.], [-1., -1., 0.]],
            material: 7,
            shading: FaceShading::Flat,
        },
    )
    .unwrap();
    assert!(recap.positions.is_empty());
    let recapped = execute(&recap, ctx);
    closed_duct(&recapped, 24.);
    constant_fields(&recapped);
    preserve_faces(&lower_mesh, &recapped);
    for (id, p) in &first_mesh.vertices {
        assert_eq!(recapped.vertices[id].map(f64::to_bits), p.map(f64::to_bits));
    }
    for id in &recap.output_roles["cap"] {
        for (a, b) in recapped.faces[id].boundary_corner_pairs().unwrap() {
            let mut pair = [
                recapped.faces[id].vertices[a],
                recapped.faces[id].vertices[b],
            ];
            pair.sort();
            assert!(
                recapped
                    .edges
                    .values()
                    .find(|e| e.vertices == pair)
                    .unwrap()
                    .seam
            );
        }
    }
    let second = tube(&first_mesh, 2.125, 4.125);
    let combined = execute(&second, ctx);
    let mut caps = first.output_roles["end_cap"].clone();
    caps.extend(&second.output_roles["start_cap"]);
    let opened = connections::open_boundary(&combined, &caps, &connections::OpenParams {}).unwrap();
    assert!(opened.positions.is_empty());
    let source = execute(&opened, ctx);
    let first_edges = &first.edge_roles["end"];
    let second_edges = &second.edge_roles["start"];
    let first_anchors = vec![[-2., -2., 2.], [-1., -1., 2.]];
    let second_anchors = vec![[-2., -2., 2.125], [-1., -1., 2.125]];
    let bridge = connections::bridge_loops(
        &source,
        first_edges,
        second_edges,
        &connections::BridgeParams {
            first_anchors: first_anchors.clone(),
            second_anchors: second_anchors.clone(),
            seam_offsets: vec![0, 0],
            material: 7,
            shading: FaceShading::Flat,
        },
    )
    .unwrap();
    assert!(bridge.positions.is_empty());
    let bridged = execute(&bridge, ctx);
    closed_duct(&bridged, 49.5);
    constant_fields(&bridged);
    preserve_faces(&source, &bridged);
    assert_eq!(bridge.output_roles["faces"].len(), 8);
    for (id, p) in &source.vertices {
        assert_eq!(bridged.vertices[id].map(f64::to_bits), p.map(f64::to_bits));
    }
    for placement in [
        connections::StitchPlacement::First,
        connections::StitchPlacement::Second,
        connections::StitchPlacement::Midpoint,
    ] {
        let plan = connections::stitch_loops(
            &source,
            first_edges,
            second_edges,
            &connections::StitchParams {
                first_anchors: first_anchors.clone(),
                second_anchors: second_anchors.clone(),
                seam_offsets: vec![0, 0],
                placement,
                max_displacement: 0.125,
            },
        )
        .unwrap();
        assert_eq!(
            plan.positions.len(),
            if placement == connections::StitchPlacement::First {
                0
            } else {
                8
            }
        );
        let stitched = execute(&plan, ctx);
        let seam_z: f64 = match placement {
            connections::StitchPlacement::First => 2.,
            connections::StitchPlacement::Second => 2.125,
            connections::StitchPlacement::Midpoint => 2.0625,
            connections::StitchPlacement::Exact => unreachable!(),
        };
        assert_eq!(plan.vertex_roles["kept"].len(), 8);
        for id in &plan.vertex_roles["kept"] {
            let p = stitched.vertices[id];
            assert_eq!(p[0].to_bits(), source.vertices[id][0].to_bits());
            assert_eq!(p[1].to_bits(), source.vertices[id][1].to_bits());
            assert_eq!(p[2].to_bits(), seam_z.to_bits());
        }
        closed_duct(&stitched, 49.5);
        constant_fields(&stitched);
        for (id, p) in &source.vertices {
            if p[2] == 0. || p[2] == 4.125 {
                assert_eq!(stitched.vertices[id].map(f64::to_bits), p.map(f64::to_bits));
            }
        }
        for (id, f) in &source.faces {
            let actual = &stitched.faces[id];
            assert_eq!(actual.corner_uvs, f.corner_uvs);
            assert_eq!(actual.material, f.material);
            assert_eq!(actual.shading, f.shading);
            assert_eq!(actual.quad_diagonal, f.quad_diagonal);
            assert_eq!(
                stitched.game_attributes.colors[id],
                source.game_attributes.colors[id]
            );
            assert_eq!(
                stitched.game_attributes.uv1[id],
                source.game_attributes.uv1[id]
            );
        }
    }
}
fn exercise(ctx: Option<&GpuContext>) {
    exercise_warped(ctx);
    exercise_hollow(ctx);
}
#[test]
fn precise_connection_reference_oracles() {
    exercise(None);
}
#[test]
fn precise_connection_actual_device_matches_reference() {
    let ctx = GpuContext::new().unwrap();
    eprintln!("precise connections adapter: {:?}", ctx.adapter_info());
    exercise(Some(&ctx));
}
