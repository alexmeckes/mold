#![forbid(unsafe_code)]

use mesh_model::{
    BooleanKind, EdgeId, FaceShading, Operation, PolyEdge, PolyFace, PolyMesh, Primitive, Profile,
    ProfileHole, ProfileShape, VertexId,
    bevel_planner::compute_safe_bevel_width,
    collision::{
        AutoCollisionMode, VhacdOptions, contains, decompose_convex_vhacd, fit_collision,
        fitted_parts_to_output, ray_cast, validate_output,
    },
    evaluate_reference,
    general_bevel::general_bevel_edges,
    plan, plan_and_evaluate, spatial, validate,
};

const IDENTITY_MAT: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

fn make_box(size: [f32; 3]) -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size }),
        )
        .expect("box plan"),
    )
    .expect("box eval")
}

fn translate_mesh(mesh: &PolyMesh, offset: [f32; 3]) -> PolyMesh {
    let vertices: Vec<VertexId> = mesh.vertices.keys().copied().collect();
    plan_and_evaluate(
        mesh,
        &Operation::Transform {
            vertices,
            matrix: IDENTITY_MAT,
            offset,
        },
    )
    .expect("translate")
    .1
}

fn boolean_mesh(a: &PolyMesh, b: &PolyMesh, kind: BooleanKind) -> PolyMesh {
    plan_and_evaluate(
        a,
        &Operation::Boolean {
            kind,
            operand: Box::new(b.clone()),
        },
    )
    .expect("boolean op")
    .1
}

/// Build a closed wall with a pass-through rectangular doorway opening:
/// Wall X in [-3, 3], Y in [-0.5, 0.5], Z in [0, 3.2];
/// Doorway opening X in [-1.0, 1.0], Y through-cut, Z in [0, 2.2].
fn make_doorway_wall() -> PolyMesh {
    let wall = translate_mesh(&make_box([6.0, 1.0, 3.2]), [0.0, 0.0, 1.6]);
    let opening = translate_mesh(&make_box([2.0, 2.0, 2.4]), [0.0, 0.0, 1.0]);
    let res = boolean_mesh(&wall, &opening, BooleanKind::Difference);
    validate(&res).expect("valid doorway wall");
    res
}

/// Build a concave U-channel trough:
/// Outer X in [-2, 2], Y in [-1, 1], Z in [0, 2];
/// Inner open slot X in [-1.0, 1.0], Y through, Z in [0.6, 2.5].
fn make_u_channel() -> PolyMesh {
    let outer = translate_mesh(&make_box([4.0, 2.0, 2.0]), [0.0, 0.0, 1.0]);
    let cutout = translate_mesh(&make_box([2.0, 3.0, 2.0]), [0.0, 0.0, 1.6]);
    let res = boolean_mesh(&outer, &cutout, BooleanKind::Difference);
    validate(&res).expect("valid U-channel");
    res
}

/// Build a concave L-bracket via Boolean difference.
fn make_l_bracket() -> PolyMesh {
    let block = translate_mesh(&make_box([3.0, 1.5, 3.0]), [1.5, 0.0, 1.5]);
    let notch = translate_mesh(&make_box([2.4, 2.5, 2.4]), [2.2, 0.0, 2.2]);
    let res = boolean_mesh(&block, &notch, BooleanKind::Difference);
    validate(&res).expect("valid L-bracket");
    res
}

/// Build a regular octahedron (every vertex has valence 4!).
fn make_octahedron(radius: f32) -> PolyMesh {
    let mut mesh = PolyMesh::default();
    let coords = [
        [radius, 0.0, 0.0],  // 1: +X
        [0.0, radius, 0.0],  // 2: +Y
        [-radius, 0.0, 0.0], // 3: -X
        [0.0, -radius, 0.0], // 4: -Y
        [0.0, 0.0, radius],  // 5: +Z
        [0.0, 0.0, -radius], // 6: -Z
    ];
    let mut next_id = 1u64;
    for pos in coords {
        mesh.vertices.insert(VertexId(next_id), pos);
        next_id += 1;
    }
    let tris = [
        [1, 2, 5],
        [2, 3, 5],
        [3, 4, 5],
        [4, 1, 5],
        [2, 1, 6],
        [3, 2, 6],
        [4, 3, 6],
        [1, 4, 6],
    ];
    for [a, b, c] in tris {
        mesh.faces.insert(
            mesh_model::FaceId(next_id),
            PolyFace {
                vertices: vec![VertexId(a), VertexId(b), VertexId(c)],
                corner_uvs: vec![[0.0, 0.0]; 3],
                material: 0,
                shading: FaceShading::Flat,
                quad_diagonal: None,
                hole_starts: Vec::new(),
                hole_names: Vec::new(),
            },
        );
        next_id += 1;
    }
    let mut edge_set = std::collections::BTreeSet::<[VertexId; 2]>::new();
    for [a, b, c] in tris {
        for [u, v] in [[a, b], [b, c], [c, a]] {
            let k = if u < v {
                [VertexId(u), VertexId(v)]
            } else {
                [VertexId(v), VertexId(u)]
            };
            edge_set.insert(k);
        }
    }
    for pair in edge_set {
        mesh.edges.insert(
            EdgeId(next_id),
            PolyEdge {
                vertices: pair,
                seam: false,
                crease: 0.0,
            },
        );
        next_id += 1;
    }
    mesh.next_id = next_id;
    validate(&mesh).expect("valid octahedron");
    mesh
}

fn assert_watertight_valid(mesh: &PolyMesh, label: &str) {
    validate(mesh).unwrap_or_else(|e| panic!("{label}: validate failed: {e}"));
    // Verify closed 2-manifold edge incidence (0 boundary edges).
    let mut inc = std::collections::BTreeMap::<[VertexId; 2], usize>::new();
    for f in mesh.faces.values() {
        for (i, j) in f.boundary_corner_pairs().expect("boundary_corner_pairs") {
            let a = f.vertices[i];
            let b = f.vertices[j];
            let k = if a < b { [a, b] } else { [b, a] };
            *inc.entry(k).or_default() += 1;
        }
    }
    assert!(
        !inc.is_empty() && inc.values().all(|&c| c == 2),
        "{label}: expected closed watertight 2-manifold mesh"
    );
    let hits = spatial::check_intersections(mesh)
        .unwrap_or_else(|e| panic!("{label}: intersection check failed: {e}"));
    assert!(
        hits.is_empty(),
        "{label}: expected 0 self-intersections, got {}",
        hits.len()
    );
}

#[test]
fn vhacd_keeps_doorway_archway_opening_completely_clear() {
    let doorway = make_doorway_wall();
    let opts = VhacdOptions {
        max_hulls: 8,
        max_concavity: 0.02,
        max_vertices_per_hull: 32,
        resolution_splits: 8,
    };

    let hulls = decompose_convex_vhacd(&doorway, &opts).expect("VHACD on doorway");
    let hulls_repeat = decompose_convex_vhacd(&doorway, &opts).expect("VHACD deterministic repeat");
    assert_eq!(hulls.len(), hulls_repeat.len());
    assert!(
        hulls.len() >= 3,
        "doorway wall requires at least 3 convex hulls (left/right jambs + lintel), got {}",
        hulls.len()
    );

    let output = fitted_parts_to_output(&hulls);
    validate_output(&output).expect("all VHACD hulls must be valid convex solids");

    // Verify a single convex hull seals the doorway, while VHACD leaves it completely clear!
    let single = fit_collision(&doorway, AutoCollisionMode::ConvexHull, 1, 32, 0.02, "door")
        .expect("single convex hull");
    let single_out = fitted_parts_to_output(&single.parts);
    assert!(
        contains(&single_out, [0.0, 0.0, 1.1]).expect("contains single"),
        "single convex hull should seal doorway center"
    );

    // Point probes inside the doorway opening must NOT be inside any VHACD hull.
    for probe in [
        [0.0, 0.0, 1.1],
        [-0.5, 0.0, 1.0],
        [0.5, 0.0, 1.5],
        [0.0, 0.0, 0.4],
    ] {
        assert!(
            !contains(&output, probe).expect("contains probe"),
            "VHACD hull wrongly sealed doorway at probe {probe:?}"
        );
    }

    // Rays passing straight through the doorway opening along +Y must hit 0 hulls!
    for z in [0.4, 1.1, 1.7] {
        let hit = ray_cast(&output, [0.0, -3.0, z], [0.0, 1.0, 0.0]).expect("ray_cast");
        assert!(
            hit.is_none(),
            "ray through doorway at z={z} should hit 0 VHACD hulls, got {hit:?}"
        );
    }

    // Rays aimed at the solid left jamb, right jamb, and upper lintel MUST hit hulls!
    for (label, origin) in [
        ("left_jamb", [-2.0, -3.0, 1.0]),
        ("right_jamb", [2.0, -3.0, 1.0]),
        ("lintel", [0.0, -3.0, 2.7]),
    ] {
        let hit = ray_cast(&output, origin, [0.0, 1.0, 0.0]).expect("solid ray_cast");
        assert!(
            hit.is_some(),
            "expected ray hitting solid {label} to intersect a VHACD hull"
        );
    }
}

#[test]
fn vhacd_keeps_u_channel_and_l_bracket_concavities_open() {
    for (name, mesh, empty_probes, ray_origin, ray_dir) in [
        (
            "u_channel",
            make_u_channel(),
            vec![[0.0, 0.0, 1.4], [-0.4, 0.0, 1.4], [0.4, 0.0, 1.4]],
            [0.0, -3.0, 1.4],
            [0.0, 1.0, 0.0],
        ),
        (
            "l_bracket",
            make_l_bracket(),
            vec![[2.0, 0.0, 2.0], [2.4, 0.0, 2.4]],
            [2.0, -3.0, 2.0],
            [0.0, 1.0, 0.0],
        ),
    ] {
        let fitted =
            fit_collision(&mesh, AutoCollisionMode::Vhacd, 8, 32, 0.02, name).expect("fit Vhacd");
        assert_eq!(
            fitted.containment_ratio, 1.0,
            "{name}: all vertices must be contained"
        );
        assert!(
            fitted.parts.len() >= 2,
            "{name}: expected >= 2 convex parts, got {}",
            fitted.parts.len()
        );
        let single = fit_collision(&mesh, AutoCollisionMode::ConvexHull, 1, 32, 0.02, name)
            .expect("single hull");
        assert!(
            fitted.total_volume < single.total_volume * 0.85,
            "{name}: VHACD volume {} should be strictly tighter than single hull {}",
            fitted.total_volume,
            single.total_volume
        );
        let out = fitted_parts_to_output(&fitted.parts);
        for probe in empty_probes {
            assert!(
                !contains(&out, probe).expect("contains"),
                "{name}: concave cavity sealed at {probe:?}"
            );
        }
        assert!(
            ray_cast(&out, ray_origin, ray_dir).expect("ray").is_none(),
            "{name}: ray through open cavity should hit 0 hulls"
        );
    }
}

#[test]
fn auto_clamp_bevel_handles_oversized_width_cleanly() {
    let cube = make_box([1.0, 1.0, 1.0]);
    let all_edges: Vec<EdgeId> = cube.edges.keys().copied().collect();

    let safe = compute_safe_bevel_width(&cube, &all_edges, 5.0);
    assert!(
        safe > 0.0 && safe <= 0.45,
        "expected safe clamped width <= 0.45 on unit cube, got {safe}"
    );

    let res = general_bevel_edges(&cube, &all_edges, 5.0, 1, true).expect("auto-clamped bevel");
    assert!(
        res.clamped,
        "expected clamped == true for width=5.0 on unit cube"
    );
    assert!(res.applied_width < 0.5 && res.applied_width > 0.05);
    assert_watertight_valid(&res.mesh, "auto-clamped unit cube chamfer");

    // Oversized multi-segment rounded bevel on a thin plate (1.0 x 1.0 x 0.12).
    let plate = make_box([1.0, 1.0, 0.12]);
    let plate_edges: Vec<EdgeId> = plate.edges.keys().copied().collect();
    let plate_res =
        general_bevel_edges(&plate, &plate_edges, 2.0, 3, true).expect("auto-clamped thin plate");
    assert!(plate_res.clamped);
    assert!(plate_res.applied_width < 0.06);
    assert_watertight_valid(&plate_res.mesh, "auto-clamped thin plate rounded bevel");
}

#[test]
fn general_bevel_handles_valence4_octahedron_chamfer_and_rounded() {
    let oct = make_octahedron(1.5);
    let all_edges: Vec<EdgeId> = oct.edges.keys().copied().collect();
    assert_eq!(all_edges.len(), 12);

    // 1-segment chamfer on all 12 edges (every vertex is valence 4!).
    let chamfer =
        general_bevel_edges(&oct, &all_edges, 0.25, 1, true).expect("octahedron valence-4 chamfer");
    assert!(chamfer.mesh.faces.len() > oct.faces.len());
    assert_watertight_valid(&chamfer.mesh, "octahedron valence-4 chamfer");

    // 3-segment rounded fillet on all 12 edges meeting at valence-4 vertices!
    let rounded =
        general_bevel_edges(&oct, &all_edges, 0.2, 3, true).expect("octahedron valence-4 rounded");
    assert!(rounded.mesh.faces.len() > chamfer.mesh.faces.len());
    assert_watertight_valid(&rounded.mesh, "octahedron valence-4 rounded");

    // Partial selection at valence-4 apex: only the 4 edges meeting +Z apex!
    let apex_vid = VertexId(5);
    let apex_edges: Vec<EdgeId> = oct
        .edges
        .iter()
        .filter_map(|(&eid, e)| e.vertices.contains(&apex_vid).then_some(eid))
        .collect();
    assert_eq!(apex_edges.len(), 4);
    let partial =
        general_bevel_edges(&oct, &apex_edges, 0.2, 2, true).expect("valence-4 partial apex bevel");
    assert!(partial.mesh.faces.len() > oct.faces.len());
    assert_watertight_valid(&partial.mesh, "octahedron partial valence-4 apex bevel");
}

#[test]
fn general_bevel_handles_holed_face_and_boolean_seam_loop() {
    // 0. Explicit holed face (`!face.hole_starts.is_empty()`): extruded plate with circular hole!
    let profile_sheet = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::AppendProfile {
                profile: Profile {
                    outer: ProfileShape::Rectangle {
                        center: [0.0, 0.0],
                        size: [3.0, 3.0],
                    },
                    holes: vec![ProfileHole {
                        name: "center_bore".into(),
                        shape: ProfileShape::Circle {
                            center: [0.0, 0.0],
                            radius: 0.65,
                            segments: 16,
                        },
                    }],
                },
            },
        )
        .expect("holed profile plan"),
    )
    .expect("holed profile eval");
    let profile_face = *profile_sheet.faces.keys().next().expect("profile face");
    let holed_plate = evaluate_reference(
        &plan(
            &profile_sheet,
            &Operation::ExtrudeProfile {
                face: profile_face,
                height: 1.0,
            },
        )
        .expect("holed plate extrude plan"),
    )
    .expect("holed plate extrude eval");
    assert!(
        holed_plate
            .faces
            .values()
            .any(|f| !f.hole_starts.is_empty()),
        "expected ExtrudeProfile with hole to produce an explicit holed face"
    );
    let bore_rim_edges: Vec<EdgeId> = holed_plate
        .edges
        .iter()
        .filter_map(|(&eid, e)| {
            let a = holed_plate.vertices[&e.vertices[0]];
            let b = holed_plate.vertices[&e.vertices[1]];
            let on_top = (a[2] - 1.0).abs() < 1e-3 && (b[2] - 1.0).abs() < 1e-3;
            let on_bore =
                (a[0].hypot(a[1]) - 0.65).abs() < 0.08 && (b[0].hypot(b[1]) - 0.65).abs() < 0.08;
            (on_top && on_bore).then_some(eid)
        })
        .collect();
    assert_eq!(bore_rim_edges.len(), 16);
    let bore_chamfer = general_bevel_edges(&holed_plate, &bore_rim_edges, 0.12, 1, true)
        .expect("bevel explicit holed face inner bore chamfer");
    assert_eq!(bore_chamfer.strategy, "general_topological_bevel");
    assert_watertight_valid(&bore_chamfer.mesh, "explicit holed face inner bore chamfer");

    let bore_fillet = general_bevel_edges(&holed_plate, &bore_rim_edges, 0.10, 2, true)
        .expect("bevel explicit holed face inner bore 2-seg fillet");
    assert_eq!(bore_fillet.strategy, "general_topological_bevel");
    assert_watertight_valid(&bore_fillet.mesh, "explicit holed face inner bore fillet");

    let holed_outer_edges: Vec<EdgeId> = holed_plate
        .edges
        .iter()
        .filter_map(|(&eid, e)| {
            let a = holed_plate.vertices[&e.vertices[0]];
            let b = holed_plate.vertices[&e.vertices[1]];
            let on_top = (a[2] - 1.0).abs() < 1e-3 && (b[2] - 1.0).abs() < 1e-3;
            let on_outer = a[0].abs().max(a[1].abs()) > 1.4 && b[0].abs().max(b[1].abs()) > 1.4;
            (on_top && on_outer).then_some(eid)
        })
        .collect();
    assert_eq!(holed_outer_edges.len(), 4);
    let holed_outer_bevel = general_bevel_edges(&holed_plate, &holed_outer_edges, 0.15, 1, true)
        .expect("bevel outer rim of explicit holed face");
    assert_watertight_valid(&holed_outer_bevel.mesh, "outer rim of explicit holed face");

    // 1. Box minus through-cutter: Boolean intersection seam loop with valence-4+ Boolean-split top face!
    let block = make_box([3.0, 3.0, 1.2]);
    let cutter = make_box([1.2, 1.2, 2.0]);
    let drilled = boolean_mesh(&block, &cutter, BooleanKind::Difference);
    assert_watertight_valid(&drilled, "drilled box boolean");

    // Collect the exact Boolean through-pocket seam edges on the top face (z ≈ +0.6, strictly
    // inside the outer ±1.5 box perimeter, separating the horizontal top plane from vertical walls).
    let mut edge_faces: std::collections::BTreeMap<[VertexId; 2], Vec<mesh_model::FaceId>> =
        std::collections::BTreeMap::new();
    for (&fid, face) in &drilled.faces {
        for (i, j) in face.boundary_corner_pairs().expect("pairs") {
            let a = face.vertices[i];
            let b = face.vertices[j];
            let k = if a < b { [a, b] } else { [b, a] };
            edge_faces.entry(k).or_default().push(fid);
        }
    }
    let face_normal = |m: &PolyMesh, fid: mesh_model::FaceId| -> [f64; 3] {
        let f = &m.faces[&fid];
        let mut n = [0.0f64; 3];
        for i in 0..f.vertices.len() {
            let a = m.vertices[&f.vertices[i]].map(f64::from);
            let b = m.vertices[&f.vertices[(i + 1) % f.vertices.len()]].map(f64::from);
            n[0] += (a[1] - b[1]) * (a[2] + b[2]);
            n[1] += (a[2] - b[2]) * (a[0] + b[0]);
            n[2] += (a[0] - b[0]) * (a[1] + b[1]);
        }
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-12);
        [n[0] / l, n[1] / l, n[2] / l]
    };
    let hole_rim_edges: Vec<EdgeId> = drilled
        .edges
        .iter()
        .filter_map(|(&eid, e)| {
            let a = drilled.vertices[&e.vertices[0]];
            let b = drilled.vertices[&e.vertices[1]];
            let on_top = (a[2] - 0.6).abs() < 1e-3 && (b[2] - 0.6).abs() < 1e-3;
            let inside_outer = a[0].abs().max(a[1].abs()) < 1.2 && b[0].abs().max(b[1].abs()) < 1.2;
            if !on_top || !inside_outer {
                return None;
            }
            let k = if e.vertices[0] < e.vertices[1] {
                e.vertices
            } else {
                [e.vertices[1], e.vertices[0]]
            };
            let adj = edge_faces.get(&k)?;
            if adj.len() != 2 {
                return None;
            }
            let n0 = face_normal(&drilled, adj[0]);
            let n1 = face_normal(&drilled, adj[1]);
            let d = n0[0] * n1[0] + n0[1] * n1[1] + n0[2] * n1[2];
            (d < 0.5).then_some(eid)
        })
        .collect();
    assert!(
        hole_rim_edges.len() >= 4,
        "expected >= 4 Boolean pocket seam edges, found {}",
        hole_rim_edges.len()
    );

    // Bevel the Boolean pocket rim (1-segment chamfer AND 2-segment rounded fillet!).
    let hole_chamfer = general_bevel_edges(&drilled, &hole_rim_edges, 0.12, 1, true)
        .expect("bevel boolean pocket rim chamfer");
    assert!(hole_chamfer.applied_width >= 0.08);
    assert_watertight_valid(&hole_chamfer.mesh, "boolean pocket rim chamfer");

    let hole_fillet = general_bevel_edges(&drilled, &hole_rim_edges, 0.10, 2, true)
        .expect("bevel boolean pocket rim rounded fillet");
    assert!(hole_fillet.applied_width >= 0.08);
    assert_watertight_valid(&hole_fillet.mesh, "boolean pocket rim 2-seg fillet");

    // 2. Concave Boolean union seam (L-shaped stepped block: box ∪ box).
    let base = translate_mesh(&make_box([2.0, 2.0, 1.0]), [0.0, 0.0, 0.5]);
    let tower = translate_mesh(&make_box([1.0, 2.0, 1.5]), [-0.5, 0.0, 1.5]);
    let stepped = boolean_mesh(&base, &tower, BooleanKind::Union);
    assert_watertight_valid(&stepped, "stepped union");

    // Find the concave interior seam edge along x ≈ 0.0, z ≈ 1.0!
    let concave_seam: Vec<EdgeId> = stepped
        .edges
        .iter()
        .filter_map(|(&eid, e)| {
            let a = stepped.vertices[&e.vertices[0]];
            let b = stepped.vertices[&e.vertices[1]];
            let on_seam = a[0].abs() < 1e-3
                && b[0].abs() < 1e-3
                && (a[2] - 1.0).abs() < 1e-3
                && (b[2] - 1.0).abs() < 1e-3;
            on_seam.then_some(eid)
        })
        .collect();
    assert!(
        !concave_seam.is_empty(),
        "expected concave Boolean union seam edge"
    );
    let seam_bevel = general_bevel_edges(&stepped, &concave_seam, 0.15, 2, true)
        .expect("bevel concave boolean union seam");
    assert_watertight_valid(&seam_bevel.mesh, "concave boolean union seam fillet");
}
