use mesh_model::boolean::{
    ArrangementBooleanKind, ArrangementOptions, BooleanMode, ImplicitArena,
    MAX_ARRANGEMENT_TRIANGLES, boolean_arrangement, boolean_arrangement_nary,
    boolean_solid_arrangement, generalized_winding_number,
};
use mesh_model::*;
use std::collections::{BTreeMap, HashMap};
use std::time::Instant;

fn translate_mesh(m: &PolyMesh, offset: [f32; 3]) -> PolyMesh {
    let mut out = m.clone();
    for p in out.vertices.values_mut() {
        p[0] += offset[0];
        p[1] += offset[1];
        p[2] += offset[2];
    }
    out
}

fn rotate_y_mesh(m: &PolyMesh, angle: f32) -> PolyMesh {
    let (s, c) = angle.sin_cos();
    let mut out = m.clone();
    for p in out.vertices.values_mut() {
        let x = p[0] * c + p[2] * s;
        let z = -p[0] * s + p[2] * c;
        p[0] = x;
        p[2] = z;
    }
    out
}

fn box_mesh(size: [f32; 3], offset: [f32; 3]) -> PolyMesh {
    let m = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size }),
        )
        .unwrap(),
    )
    .unwrap();
    translate_mesh(&m, offset)
}

fn cylinder_mesh(radius: f32, height: f32, segments: u32, offset: [f32; 3]) -> PolyMesh {
    let m = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Cylinder {
                radius,
                height,
                segments,
            }),
        )
        .unwrap(),
    )
    .unwrap();
    // Triangulate n-gon caps so arbitrary rotations remain strictly planar in f32.
    let ngons: Vec<FaceId> = m
        .faces
        .iter()
        .filter_map(|(&fid, f)| (f.vertices.len() > 3).then_some(fid))
        .collect();
    let tri = if ngons.is_empty() {
        m
    } else {
        evaluate_reference(&plan(&m, &Operation::TriangulateFaces { faces: ngons }).unwrap())
            .unwrap()
    };
    translate_mesh(&tri, offset)
}

/// Deterministic triangulated UV sphere with `slices * (stacks - 1) * 2` triangles.
fn uv_sphere_mesh(radius: f32, slices: usize, stacks: usize, center: [f32; 3]) -> PolyMesh {
    assert!(slices >= 3 && stacks >= 3);
    let mut mesh = PolyMesh::default();
    let mut alloc_v = |p: [f32; 3]| -> VertexId {
        let id = VertexId(mesh.next_id);
        mesh.next_id += 1;
        mesh.vertices.insert(id, p);
        id
    };

    let top = alloc_v([center[0], center[1] + radius, center[2]]);
    let bottom = alloc_v([center[0], center[1] - radius, center[2]]);

    let mut rings: Vec<Vec<VertexId>> = Vec::with_capacity(stacks - 1);
    for st in 1..stacks {
        let phi = std::f64::consts::PI * (st as f64) / (stacks as f64);
        let y = (phi.cos() * f64::from(radius)) as f32;
        let r = phi.sin() * f64::from(radius);
        let mut ring = Vec::with_capacity(slices);
        for sl in 0..slices {
            let theta = 2.0 * std::f64::consts::PI * (sl as f64) / (slices as f64);
            let x = (theta.cos() * r) as f32;
            let z = (theta.sin() * r) as f32;
            ring.push(alloc_v([center[0] + x, center[1] + y, center[2] + z]));
        }
        rings.push(ring);
    }

    let mut add_tri =
        |a: VertexId, b: VertexId, c: VertexId, u0: [f32; 2], u1: [f32; 2], u2: [f32; 2]| {
            let id = FaceId(mesh.next_id);
            mesh.next_id += 1;
            mesh.faces.insert(
                id,
                PolyFace {
                    quad_diagonal: None,
                    shading: FaceShading::Smooth,
                    vertices: vec![a, b, c],
                    corner_uvs: vec![u0, u1, u2],
                    material: 0,
                    hole_starts: Vec::new(),
                    hole_names: Vec::new(),
                },
            );
        };

    // Note: right-handed outward winding around +Y pole: theta increases from +X toward +Z,
    // which is CW looking down from +Y, so outward top cap is (top, ring[next], ring[cur]).
    for sl in 0..slices {
        let next = (sl + 1) % slices;
        let u0 = sl as f32 / slices as f32;
        let u1 = (sl + 1) as f32 / slices as f32;
        let v1 = 1.0 / stacks as f32;
        add_tri(
            top,
            rings[0][next],
            rings[0][sl],
            [0.5, 0.0],
            [u1, v1],
            [u0, v1],
        );
    }
    for st in 0..rings.len() - 1 {
        let v0 = (st + 1) as f32 / stacks as f32;
        let v1 = (st + 2) as f32 / stacks as f32;
        for sl in 0..slices {
            let next = (sl + 1) % slices;
            let u0 = sl as f32 / slices as f32;
            let u1 = (sl + 1) as f32 / slices as f32;
            let a = rings[st][sl];
            let b = rings[st][next];
            let c = rings[st + 1][next];
            let d = rings[st + 1][sl];
            add_tri(a, b, c, [u0, v0], [u1, v0], [u1, v1]);
            add_tri(a, c, d, [u0, v0], [u1, v1], [u0, v1]);
        }
    }
    let last = rings.len() - 1;
    let v_last = (stacks - 1) as f32 / stacks as f32;
    for sl in 0..slices {
        let next = (sl + 1) % slices;
        let u0 = sl as f32 / slices as f32;
        let u1 = (sl + 1) as f32 / slices as f32;
        add_tri(
            bottom,
            rings[last][sl],
            rings[last][next],
            [0.5, 1.0],
            [u0, v_last],
            [u1, v_last],
        );
    }

    // Build edges so `validate_operand_solid` sees a complete closed mesh.
    let mut edge_set = BTreeMap::<[VertexId; 2], ()>::new();
    for f in mesh.faces.values() {
        for i in 0..3 {
            let a = f.vertices[i];
            let b = f.vertices[(i + 1) % 3];
            let k = if a < b { [a, b] } else { [b, a] };
            edge_set.insert(k, ());
        }
    }
    for pair in edge_set.keys().copied() {
        let eid = EdgeId(mesh.next_id);
        mesh.next_id += 1;
        mesh.edges.insert(
            eid,
            PolyEdge {
                vertices: pair,
                seam: false,
                crease: 0.0,
            },
        );
    }

    validate(&mesh).expect("generated uv sphere must validate");
    mesh
}

fn signed_volume(m: &PolyMesh) -> f64 {
    let t = triangulate(m).unwrap();
    t.mesh
        .triangles
        .iter()
        .map(|f| {
            let p = f.map(|i| t.mesh.positions[i as usize].map(f64::from));
            (p[0][0] * (p[1][1] * p[2][2] - p[1][2] * p[2][1])
                + p[0][1] * (p[1][2] * p[2][0] - p[1][0] * p[2][2])
                + p[0][2] * (p[1][0] * p[2][1] - p[1][1] * p[2][0]))
                / 6.0
        })
        .sum()
}

fn boundary_edge_count(m: &PolyMesh) -> usize {
    let mut counts = HashMap::<[VertexId; 2], usize>::new();
    for f in m.faces.values() {
        for (i, j) in f.boundary_corner_pairs().unwrap() {
            let a = f.vertices[i];
            let b = f.vertices[j];
            let k = if a < b { [a, b] } else { [b, a] };
            *counts.entry(k).or_insert(0) += 1;
        }
    }
    counts.values().filter(|&&c| c == 1).count()
}

fn assert_clean_solid(m: &PolyMesh, context: &str) {
    validate(m).unwrap_or_else(|e| panic!("{context}: validate failed: {e}"));
    assert_eq!(
        boundary_edge_count(m),
        0,
        "{context}: expected watertight solid (0 boundary edges)"
    );
    let hits = spatial::check_intersections(m)
        .unwrap_or_else(|e| panic!("{context}: spatial check failed: {e}"));
    assert!(
        hits.is_empty(),
        "{context}: expected 0 self-intersections, got {} ({:?})",
        hits.len(),
        &hits[..hits.len().min(4)]
    );
}

#[test]
fn filtered_predicates_and_implicit_points() {
    assert_eq!(MAX_ARRANGEMENT_TRIANGLES, 100_000);
    // Test ImplicitArena LPI, TPI, CoplanarCross, and 1-ULP orientation predicates.
    let pts = [
        [0.0f32, 0.0, 0.0],
        [2.0, 0.0, 0.0],
        [0.0, 2.0, 0.0],
        [0.5, 0.5, -1.0],
        [0.5, 0.5, 1.0],
        [0.0, 0.0, 2.0],
        [1.0, 0.0, 0.0],
        [1.0, 2.0, 0.0],
        [0.0, 1.0, 0.0],
        [2.0, 1.0, 0.0],
    ];
    let mut arena = ImplicitArena::new(&pts);
    // LPI of vertical edge (3,4) with z=0 plane (0,1,2) -> exact (0.5, 0.5, 0.0).
    let lpi = arena.add_lpi([3, 4], [0, 1, 2]).unwrap();
    assert_eq!(arena.eval_f32(lpi).unwrap(), [0.5, 0.5, 0.0]);
    // Coplanar cross of x=1 edge (6,7) and y=1 edge (8,9) -> exact (1.0, 1.0, 0.0).
    let cross = arena.add_coplanar_cross([6, 7], [8, 9], [0, 1]).unwrap();
    assert_eq!(arena.eval_f32(cross).unwrap(), [1.0, 1.0, 0.0]);
    // Exact orient2d on (0,0), (0.5,0.5), (1,1) must be strictly 0!
    assert_eq!(arena.orient2d(0, lpi, cross, [0, 1]), 0);
    // 1-ULP perturbation off the z=0 plane must be detected with exact sign.
    let eps = 0.0f32.next_up();
    let v_up = arena.add_explicit([0.5, 0.5, eps]);
    let v_dn = arena.add_explicit([0.5, 0.5, -eps]);
    assert_eq!(arena.orient3d(0, 1, 2, v_up), -1);
    assert_eq!(arena.orient3d(0, 1, 2, v_dn), 1);
    assert_eq!(arena.orient3d(0, 1, 2, lpi), 0);
}

#[test]
fn exact_cad_parity_coplanar_and_one_ulp_offset() {
    let one_ulp_x = 1.0f32.next_up();
    let cases = [
        ("crossing", [1.0, 0.0, 0.0], [2.0; 3], [12.0, 4.0, 4.0]),
        ("touching_wall", [2.0, 0.0, 0.0], [2.0; 3], [16.0, 8.0, 0.0]),
        (
            "coplanar_inset",
            [0.5, 0.0, 0.0],
            [1.0, 2.0, 2.0],
            [8.0, 4.0, 4.0],
        ),
        ("cavity", [0.0, 0.0, 0.0], [1.0; 3], [8.0, 7.0, 1.0]),
        ("disjoint", [4.0, 0.0, 0.0], [2.0; 3], [16.0, 8.0, 0.0]),
        (
            "one_ulp_near_coplanar",
            [one_ulp_x, 0.0, 0.0],
            [2.0, 2.0, 2.0],
            [
                12.0 + 4.0 * f64::from(one_ulp_x - 1.0),
                4.0 + 4.0 * f64::from(one_ulp_x - 1.0),
                4.0 - 4.0 * f64::from(one_ulp_x - 1.0),
            ],
        ),
    ];

    for (label, offset, op_size, expected_vols) in cases {
        let a = box_mesh([2.0; 3], [0.0; 3]);
        let b = box_mesh(op_size, offset);
        for (kind, expected_vol) in [
            (BooleanKind::Union, expected_vols[0]),
            (BooleanKind::Difference, expected_vols[1]),
            (BooleanKind::Intersection, expected_vols[2]),
        ] {
            let res = boolean_solid_arrangement(&a, &b, kind);
            if expected_vol == 0.0 {
                assert!(
                    res.is_err(),
                    "{label}/{kind:?}: expected empty result error"
                );
                continue;
            }
            let report = res.unwrap_or_else(|e| panic!("{label}/{kind:?} failed: {e}"));
            assert_clean_solid(&report.mesh, &format!("{label}/{kind:?}"));
            let vol = signed_volume(&report.mesh);
            assert!(
                (vol - expected_vol).abs() < 1e-4,
                "{label}/{kind:?}: expected volume {expected_vol:.6}, got {vol:.6}"
            );
            // Cross-check parity with legacy `Operation::BooleanSolid`!
            let legacy_plan = plan(
                &a,
                &Operation::BooleanSolid {
                    kind,
                    operand: Box::new(b.clone()),
                    operand_roles: BTreeMap::new(),
                },
            )
            .unwrap();
            let legacy_mesh = evaluate_reference(&legacy_plan).unwrap();
            let legacy_vol = signed_volume(&legacy_mesh);
            assert!(
                (vol - legacy_vol).abs() < 1e-4,
                "{label}/{kind:?}: arrangement vol {vol:.6} != legacy BSP vol {legacy_vol:.6}"
            );
        }
    }
}

#[test]
fn pinch_edge_and_pinch_vertex_kissing_cubes_disambiguate_to_manifold() {
    // 1. Shared edge contact: [0,2]^3 and [2,4] x [2,4] x [0,2] share vertical edge (2,2,0)-(2,2,2).
    let a = box_mesh([2.0; 3], [1.0, 1.0, 1.0]);
    let b_edge = box_mesh([2.0; 3], [3.0, 3.0, 1.0]);
    let edge_report = boolean_arrangement(
        &a,
        &b_edge,
        ArrangementBooleanKind::Union,
        ArrangementOptions::default(),
    )
    .expect("kissing-edge union must disambiguate cleanly");
    assert_clean_solid(&edge_report.mesh, "kissing_edge_union");
    assert!(
        edge_report.pinch_disambiguations > 0,
        "expected pinch edge disambiguation to trigger"
    );
    let vol = signed_volume(&edge_report.mesh);
    assert!((vol - 16.0).abs() < 1e-3, "expected vol 16.0, got {vol}");

    // 2. Shared vertex contact: [0,2]^3 and [2,4]^3 share single corner vertex (2,2,2).
    let b_vert = box_mesh([2.0; 3], [3.0, 3.0, 3.0]);
    let vert_report = boolean_arrangement(
        &a,
        &b_vert,
        ArrangementBooleanKind::Union,
        ArrangementOptions::default(),
    )
    .expect("kissing-vertex union must disambiguate cleanly");
    assert_clean_solid(&vert_report.mesh, "kissing_vertex_union");
    assert!(
        vert_report.pinch_disambiguations > 0,
        "expected pinch vertex disambiguation to trigger"
    );
    let vol_v = signed_volume(&vert_report.mesh);
    assert!(
        (vol_v - 16.0).abs() < 1e-3,
        "expected vol 16.0, got {vol_v}"
    );
}

#[test]
fn high_poly_curved_spheres_above_legacy_4096_cap_and_transparent_routing() {
    // Two 80x40 UV spheres: each has 80 * (40 - 1) * 2 = 6,240 triangles (> 4,096 legacy cap!),
    // total 12,480 input triangles across both curved operands.
    let s1 = uv_sphere_mesh(2.0, 80, 40, [0.0, 0.0, 0.0]);
    let s2 = uv_sphere_mesh(2.0, 80, 40, [2.0, 0.0, 0.0]);
    assert!(s1.faces.len() > 4096 && s2.faces.len() > 4096);

    let v1 = signed_volume(&s1);
    let v2 = signed_volume(&s2);
    // Exact lens overlap of two radius-R spheres separated by d=R is (5/12)*pi*R^3.
    let approx_lens = (5.0 / 12.0) * std::f64::consts::PI * 8.0;

    let t0 = Instant::now();
    let diff = boolean_arrangement(
        &s1,
        &s2,
        ArrangementBooleanKind::Difference,
        ArrangementOptions {
            repolygonize: false, // curved triangle mesh
            ..ArrangementOptions::default()
        },
    )
    .expect("12,480-tri curved sphere difference must succeed");
    let elapsed_diff = t0.elapsed();
    assert_clean_solid(&diff.mesh, "12k_sphere_difference");
    let v_diff = signed_volume(&diff.mesh);
    assert!(
        (v_diff - (v1 - approx_lens)).abs() < 0.25,
        "sphere diff vol {v_diff:.4} vs expected {:.4}",
        v1 - approx_lens
    );
    assert!(
        diff.untouched_triangles > diff.split_triangles * 4,
        "expected >80% untouched triangles, got untouched={} split={}",
        diff.untouched_triangles,
        diff.split_triangles
    );
    eprintln!(
        "[bench] 12,480-tri curved sphere Difference: {:.2?} (untouched={}, split={}, out_faces={})",
        elapsed_diff,
        diff.untouched_triangles,
        diff.split_triangles,
        diff.mesh.faces.len()
    );

    // Also test transparent `Operation::BooleanSolid` routing on >4,096-tri curved Union!
    let t1 = Instant::now();
    let p = plan(
        &s1,
        &Operation::BooleanSolid {
            kind: BooleanKind::Union,
            operand: Box::new(s2.clone()),
            operand_roles: BTreeMap::new(),
        },
    )
    .expect("Operation::BooleanSolid must transparently route >4,096-tri meshes");
    let union_mesh = evaluate_reference(&p).unwrap();
    let elapsed_union = t1.elapsed();
    assert_clean_solid(&union_mesh, "12k_sphere_union_via_BooleanSolid");
    let v_union = signed_volume(&union_mesh);
    assert!(
        (v_union - (v1 + v2 - approx_lens)).abs() < 0.3,
        "sphere union vol {v_union:.4} vs expected {:.4}",
        v1 + v2 - approx_lens
    );
    eprintln!(
        "[bench] 12,480-tri curved sphere Union via Operation::BooleanSolid: {:.2?} (out_faces={})",
        elapsed_union,
        union_mesh.faces.len()
    );
}

#[test]
fn chained_five_step_curved_booleans() {
    let mut current = uv_sphere_mesh(3.0, 32, 16, [0.0, 0.0, 0.0]);
    let mut prev_vol = signed_volume(&current);

    let cutters = [
        rotate_y_mesh(&cylinder_mesh(1.1, 8.0, 24, [1.5, 0.0, 0.0]), 0.2),
        rotate_y_mesh(&cylinder_mesh(1.0, 8.0, 24, [-1.5, 0.3, 0.0]), -0.35),
        uv_sphere_mesh(1.3, 24, 12, [0.0, 2.1, 0.4]),
        box_mesh([2.2, 2.2, 6.0], [0.2, -2.0, -0.3]),
    ];

    for (step, tool) in cutters.iter().enumerate() {
        let report = boolean_arrangement(
            &current,
            tool,
            ArrangementBooleanKind::Difference,
            ArrangementOptions {
                repolygonize: false,
                ..ArrangementOptions::default()
            },
        )
        .unwrap_or_else(|e| panic!("chained step {step} failed: {e}"));
        assert_clean_solid(&report.mesh, &format!("chained_step_{step}"));
        let vol = signed_volume(&report.mesh);
        assert!(
            vol > 0.0 && vol < prev_vol - 0.5,
            "step {step}: expected volume strictly less than {prev_vol:.4}, got {vol:.4}"
        );
        prev_vol = vol;
        current = report.mesh;
    }
}

#[test]
fn nary_sixteen_tool_single_pass_vs_sequential() {
    // 10x10x2 base plate (Z-thickness = 2.0) minus 16 vertical Z-axis cylindrical through-holes in a 4x4 XY grid!
    let plate = box_mesh([10.0, 10.0, 2.0], [0.0, 0.0, 0.0]);
    let mut tools = Vec::with_capacity(16);
    for gx in 0..4 {
        for gy in 0..4 {
            let x = -3.75 + (gx as f32) * 2.5;
            let y = -3.75 + (gy as f32) * 2.5;
            tools.push(cylinder_mesh(0.55, 4.0, 20, [x, y, 0.0]));
        }
    }
    let mut operands: Vec<&PolyMesh> = Vec::with_capacity(17);
    operands.push(&plate);
    for t in &tools {
        operands.push(t);
    }

    let t0 = Instant::now();
    let nary = boolean_arrangement_nary(
        &operands,
        ArrangementBooleanKind::Difference,
        ArrangementOptions::default(),
    )
    .expect("16-tool N-ary single-pass subtraction must succeed");
    let elapsed_nary = t0.elapsed();
    assert_clean_solid(&nary.mesh, "nary_16_tool_difference");

    // Expected volume: plate (200.0) - 16 * (cylinder volume * 2.0/4.0).
    let hole_vol = signed_volume(&tools[0]) * 0.5;
    let expected = 200.0 - 16.0 * hole_vol;
    let actual = signed_volume(&nary.mesh);
    assert!(
        (actual - expected).abs() < 1e-2,
        "16-tool N-ary volume {actual:.5} vs expected {expected:.5}"
    );
    eprintln!(
        "[bench] 16-tool N-ary Difference (16 through-holes): {:.2?} (untouched={}, split={}, out_faces={})",
        elapsed_nary,
        nary.untouched_triangles,
        nary.split_triangles,
        nary.mesh.faces.len()
    );

    // Also verify mutually-overlapping 16-tool N-ary subtraction (4 continuous intersecting tunnels)!
    let plate_h = box_mesh([10.0, 2.0, 10.0], [0.0, 0.0, 0.0]);
    let mut overlap_tools = Vec::with_capacity(16);
    for gx in 0..4 {
        for gz in 0..4 {
            let x = -3.75 + (gx as f32) * 2.5;
            let z = -3.75 + (gz as f32) * 2.5;
            overlap_tools.push(cylinder_mesh(0.55, 4.0, 20, [x, 0.0, z]));
        }
    }
    let mut overlap_ops: Vec<&PolyMesh> = Vec::with_capacity(17);
    overlap_ops.push(&plate_h);
    for t in &overlap_tools {
        overlap_ops.push(t);
    }
    let overlap_nary = boolean_arrangement_nary(
        &overlap_ops,
        ArrangementBooleanKind::Difference,
        ArrangementOptions::default(),
    )
    .expect("16-tool mutually-overlapping N-ary subtraction must succeed");
    assert_clean_solid(&overlap_nary.mesh, "nary_16_overlapping_tunnels");
    let cross_area = signed_volume(&overlap_tools[0]) / 4.0;
    let expected_overlap = 200.0 - 4.0 * 10.0 * cross_area;
    let actual_overlap = signed_volume(&overlap_nary.mesh);
    assert!(
        (actual_overlap - expected_overlap).abs() < 1e-2,
        "16-tool overlapping N-ary volume {actual_overlap:.5} vs expected {expected_overlap:.5}"
    );
}

#[test]
fn xor_and_generalized_winding_on_open_shell() {
    // 1. Xor on two overlapping 2x2x2 cubes (overlap 4.0 -> Xor volume = 8 + 8 - 8 = 8.0).
    let a = box_mesh([2.0; 3], [0.0; 3]);
    let b = box_mesh([2.0; 3], [1.0, 0.0, 0.0]);
    let xor_rep = boolean_arrangement(
        &a,
        &b,
        ArrangementBooleanKind::Xor,
        ArrangementOptions::default(),
    )
    .expect("Xor must succeed");
    assert_clean_solid(&xor_rep.mesh, "xor_overlapping_cubes");
    let xor_vol = signed_volume(&xor_rep.mesh);
    assert!(
        (xor_vol - 8.0).abs() < 1e-4,
        "expected Xor vol 8.0, got {xor_vol}"
    );

    // 2. GeneralizedWinding on an open shell (box with top face removed).
    let mut open_box = box_mesh([4.0; 3], [0.0; 3]);
    let top_fid = open_box
        .faces
        .iter()
        .find_map(|(&fid, f)| {
            let avg_y: f32 = f
                .vertices
                .iter()
                .map(|vid| open_box.vertices[vid][1])
                .sum::<f32>()
                / f.vertices.len() as f32;
            (avg_y > 1.9).then_some(fid)
        })
        .unwrap();
    open_box.faces.remove(&top_fid);

    // Deep inside near bottom of open cup has GWN > 0.5; far outside has GWN < 0.1.
    let w_in = generalized_winding_number(&open_box, [0.0, -1.0, 0.0]).unwrap();
    let w_out = generalized_winding_number(&open_box, [5.0, 0.0, 0.0]).unwrap();
    assert!(
        w_in > 0.65,
        "expected GWN > 0.65 inside open shell, got {w_in}"
    );
    assert!(
        w_out.abs() < 0.1,
        "expected GWN ~0 outside open shell, got {w_out}"
    );

    let cutter = box_mesh([2.0, 2.0, 2.0], [1.5, -1.0, 0.0]);
    let gwn_rep = boolean_arrangement(
        &open_box,
        &cutter,
        ArrangementBooleanKind::Difference,
        ArrangementOptions {
            mode: BooleanMode::GeneralizedWinding,
            repolygonize: false,
            ..ArrangementOptions::default()
        },
    )
    .expect("GeneralizedWinding Boolean on open shell must succeed");
    assert!(!gwn_rep.mesh.faces.is_empty());
}

#[test]
fn barycentric_uv0_uv1_color0_repolygonization_and_determinism() {
    let mut a = box_mesh([2.0; 3], [0.0; 3]);
    let mut b = box_mesh([2.0; 3], [1.0, 0.0, 0.0]);

    // Populate spatially varying (NON-CONSTANT!) per-corner UV1 and COLOR_0 on both operands.
    for m in [&mut a, &mut b] {
        let mut uv1 = BTreeMap::new();
        let mut colors = BTreeMap::new();
        for (&fid, f) in &m.faces {
            let mut u1 = Vec::with_capacity(f.vertices.len());
            let mut cols = Vec::with_capacity(f.vertices.len());
            for &vid in &f.vertices {
                let p = m.vertices[&vid];
                u1.push([(p[0] + 2.0) * 0.25, (p[1] + 2.0) * 0.25]);
                cols.push([
                    ((p[0] + 2.0) / 5.0).clamp(0.0, 1.0),
                    ((p[1] + 2.0) / 5.0).clamp(0.0, 1.0),
                    ((p[2] + 2.0) / 5.0).clamp(0.0, 1.0),
                    1.0,
                ]);
            }
            uv1.insert(fid, u1);
            colors.insert(fid, cols);
        }
        m.game_attributes.uv1 = uv1;
        m.game_attributes.colors = colors;
    }
    // Mark an authored crease/seam edge on source box.
    for e in a.edges.values_mut() {
        let p0 = a.vertices[&e.vertices[0]];
        let p1 = a.vertices[&e.vertices[1]];
        if (p0[0] + 1.0).abs() < 1e-4 && (p1[0] + 1.0).abs() < 1e-4 {
            e.seam = true;
            e.crease = 0.75;
        }
    }

    let rep_poly = boolean_arrangement(
        &a,
        &b,
        ArrangementBooleanKind::Difference,
        ArrangementOptions {
            repolygonize: true,
            ..ArrangementOptions::default()
        },
    )
    .expect("attributed difference with repolygonize must succeed");
    assert_clean_solid(&rep_poly.mesh, "attributed_diff_repoly");
    assert_eq!(
        rep_poly.mesh.game_attributes.uv1.len(),
        rep_poly.mesh.faces.len()
    );
    assert_eq!(
        rep_poly.mesh.game_attributes.colors.len(),
        rep_poly.mesh.faces.len()
    );

    // Verify smooth barycentric accuracy at every corner of every face!
    for (&fid, f) in &rep_poly.mesh.faces {
        let u1 = &rep_poly.mesh.game_attributes.uv1[&fid];
        let cols = &rep_poly.mesh.game_attributes.colors[&fid];
        for (ci, &vid) in f.vertices.iter().enumerate() {
            let p = rep_poly.mesh.vertices[&vid];
            let exp_u1 = [(p[0] + 2.0) * 0.25, (p[1] + 2.0) * 0.25];
            let exp_c = [
                ((p[0] + 2.0) / 5.0).clamp(0.0, 1.0),
                ((p[1] + 2.0) / 5.0).clamp(0.0, 1.0),
                ((p[2] + 2.0) / 5.0).clamp(0.0, 1.0),
                1.0,
            ];
            assert!((u1[ci][0] - exp_u1[0]).abs() < 1e-4 && (u1[ci][1] - exp_u1[1]).abs() < 1e-4);
            for k in 0..4 {
                assert!((cols[ci][k] - exp_c[k]).abs() < 1e-4);
            }
        }
    }

    // Verify intersection edges and preserved authored crease/seam edges.
    assert!(
        !rep_poly.edge_roles["intersection"].is_empty(),
        "expected non-empty intersection edge role"
    );
    assert!(
        rep_poly
            .mesh
            .edges
            .values()
            .any(|e| e.seam && (e.crease - 0.75).abs() < 1e-6),
        "expected authored seam/crease edge to survive"
    );

    // Compare repolygonize=true vs repolygonize=false face count & volume.
    let rep_tri = boolean_arrangement(
        &a,
        &b,
        ArrangementBooleanKind::Difference,
        ArrangementOptions {
            repolygonize: false,
            ..ArrangementOptions::default()
        },
    )
    .unwrap();
    assert!(
        rep_poly.mesh.faces.len() < rep_tri.mesh.faces.len(),
        "repolygonize should merge coplanar triangles ({} vs {})",
        rep_poly.mesh.faces.len(),
        rep_tri.mesh.faces.len()
    );
    assert!((signed_volume(&rep_poly.mesh) - signed_volume(&rep_tri.mesh)).abs() < 1e-6);

    // Bit-exact determinism check across repeated invocations.
    let rep_poly_2 = boolean_arrangement(
        &a,
        &b,
        ArrangementBooleanKind::Difference,
        ArrangementOptions {
            repolygonize: true,
            ..ArrangementOptions::default()
        },
    )
    .unwrap();
    assert_eq!(
        serde_json::to_vec(&rep_poly.mesh).unwrap(),
        serde_json::to_vec(&rep_poly_2.mesh).unwrap(),
        "repeated runs must be bit-exact identical"
    );
    assert_eq!(rep_poly.output_roles, rep_poly_2.output_roles);
    assert_eq!(rep_poly.edge_roles, rep_poly_2.edge_roles);
}
