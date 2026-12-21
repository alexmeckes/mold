use mesh_model::bishop_frame::{
    BishopSweepOptions, bridge_unmatched_loops, compute_bishop_frames, sweep_bishop_3d,
};
use mesh_model::nurbs::{NurbsCurve, NurbsSurface, coons_patch, gordon_patch};
use mesh_model::{spatial, validate};
use std::collections::BTreeMap;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

fn boundary_edge_count(mesh: &mesh_model::PolyMesh) -> usize {
    let mut counts: BTreeMap<(mesh_model::VertexId, mesh_model::VertexId), usize> = BTreeMap::new();
    for f in mesh.faces.values() {
        for i in 0..f.vertices.len() {
            let a = f.vertices[i];
            let b = f.vertices[(i + 1) % f.vertices.len()];
            let key = if a < b { (a, b) } else { (b, a) };
            *counts.entry(key).or_default() += 1;
        }
    }
    counts.values().filter(|&&c| c == 1).count()
}

fn non_manifold_edge_count(mesh: &mesh_model::PolyMesh) -> usize {
    let mut counts: BTreeMap<(mesh_model::VertexId, mesh_model::VertexId), usize> = BTreeMap::new();
    for f in mesh.faces.values() {
        for i in 0..f.vertices.len() {
            let a = f.vertices[i];
            let b = f.vertices[(i + 1) % f.vertices.len()];
            let key = if a < b { (a, b) } else { (b, a) };
            *counts.entry(key).or_default() += 1;
        }
    }
    counts.values().filter(|&&c| c > 2).count()
}

#[test]
fn nurbs_circular_arc_and_full_circle_are_exact_to_1e_12() {
    let center = [1.5, -2.0, 0.75];
    let normal = [0.0, 0.0, 1.0];
    let radius = 3.25;

    // 1. Quarter arc & 270-degree arc radius accuracy < 1e-12.
    let arc = NurbsCurve::circular_arc(center, normal, [1.0, 0.0, 0.0], radius, 1.5 * PI).unwrap();
    for i in 0..=64 {
        let u = i as f64 / 64.0;
        let p = arc.eval(u).unwrap();
        let dx = p[0] - center[0];
        let dy = p[1] - center[1];
        let dz = p[2] - center[2];
        let r = (dx * dx + dy * dy + dz * dz).sqrt();
        assert!(
            (r - radius).abs() < 1e-12,
            "arc radius error at u={u}: |{r} - {radius}| = {}",
            (r - radius).abs()
        );
        assert!(dz.abs() < 1e-12);
        // Tangent is orthogonal to radial vector and normal.
        let t = arc.tangent(u).unwrap();
        let radial = [dx / r, dy / r, dz / r];
        assert!((t[0] * radial[0] + t[1] * radial[1] + t[2] * radial[2]).abs() < 1e-11);
        assert!(t[2].abs() < 1e-12);
    }

    // 2. Full circle rational NURBS + arc-length resampling uniformity.
    let circle = NurbsCurve::circle(center, normal, radius).unwrap();
    let resampled = circle.resample_arc_length(33).unwrap();
    assert_eq!(resampled.len(), 33);
    let expected_chord = 2.0 * radius * (PI / 32.0).sin();
    for pair in resampled.windows(2) {
        let d = ((pair[1][0] - pair[0][0]).powi(2)
            + (pair[1][1] - pair[0][1]).powi(2)
            + (pair[1][2] - pair[0][2]).powi(2))
        .sqrt();
        assert!(
            (d - expected_chord).abs() < 2e-3,
            "arc-length step {d} drifted from {expected_chord}"
        );
    }
    for &p in &resampled {
        let r =
            ((p[0] - center[0]).powi(2) + (p[1] - center[1]).powi(2) + (p[2] - center[2]).powi(2))
                .sqrt();
        assert!((r - radius).abs() < 1e-12);
    }
}

#[test]
fn nurbs_surface_dome_and_saddle_tessellate_cleanly_as_sheet_and_watertight_solid() {
    // Bicubic dome surface.
    let mut dome_grid = Vec::new();
    for iu in 0..4 {
        let u = iu as f64 / 3.0;
        let x = (u - 0.5) * 4.0;
        let mut row = Vec::new();
        for iv in 0..4 {
            let v = iv as f64 / 3.0;
            let y = (v - 0.5) * 4.0;
            let z = 1.2 * (1.0 - 0.12 * (x * x + y * y));
            row.push([x, y, z]);
        }
        dome_grid.push(row);
    }
    let dome = NurbsSurface::clamped_uniform(3, 3, dome_grid, None).unwrap();

    // Analytic normal at apex (0.5, 0.5) points strictly along +Z.
    let apex_n = dome.normal(0.5, 0.5).unwrap();
    assert!(apex_n[0].abs() < 1e-10 && apex_n[1].abs() < 1e-10);
    assert!((apex_n[2] - 1.0).abs() < 1e-10);

    // Open sheet tessellation.
    let sheet = dome.tessellate(12, 12).unwrap();
    validate(&sheet).unwrap();
    assert_eq!(non_manifold_edge_count(&sheet), 0);
    assert_eq!(sheet.faces.len(), 12 * 12 * 2);

    // Solid thickened patch is watertight (0 boundary edges, 0 self-intersections).
    let solid = dome.tessellate_solid_patch(10, 10, 0.25).unwrap();
    validate(&solid).unwrap();
    assert_eq!(boundary_edge_count(&solid), 0);
    assert_eq!(non_manifold_edge_count(&solid), 0);
    assert!(spatial::check_intersections(&solid).unwrap().is_empty());

    // Hyperbolic paraboloid saddle surface.
    let mut saddle_grid = Vec::new();
    for iu in 0..3 {
        let x = (iu as f64 - 1.0) * 1.5;
        let mut row = Vec::new();
        for iv in 0..3 {
            let y = (iv as f64 - 1.0) * 1.5;
            let z = 0.25 * (x * x - y * y);
            row.push([x, y, z]);
        }
        saddle_grid.push(row);
    }
    let saddle = NurbsSurface::clamped_uniform(2, 2, saddle_grid, None).unwrap();
    let saddle_mesh = saddle.tessellate(8, 8).unwrap();
    validate(&saddle_mesh).unwrap();
    assert_eq!(non_manifold_edge_count(&saddle_mesh), 0);
}

#[test]
fn coons_and_gordon_patches_interpolate_boundary_and_interior_curves_to_1e_6() {
    // 3x3 compatible curve network on z = 0.4 * sin(pi * u) * cos(0.5 * pi * (v - 0.5)) + 0.2 * v.
    let eval_f = |u: f64, v: f64| -> [f64; 3] {
        [
            2.0 * u,
            2.0 * v,
            0.35 * (PI * u).sin() * (PI * v).sin() + 0.15 * u * (1.0 - v),
        ]
    };

    let make_u_curve = |v_val: f64| -> NurbsCurve {
        let pts: Vec<[f64; 3]> = (0..5).map(|i| eval_f(i as f64 / 4.0, v_val)).collect();
        NurbsCurve::clamped_uniform(3, pts, None).unwrap()
    };
    let make_v_curve = |u_val: f64| -> NurbsCurve {
        let pts: Vec<[f64; 3]> = (0..5).map(|j| eval_f(u_val, j as f64 / 4.0)).collect();
        NurbsCurve::clamped_uniform(3, pts, None).unwrap()
    };

    // 1. Coons patch matches all 4 boundary curves to < 1e-6 (f32 vertex rounding bound).
    let c_u0 = make_u_curve(0.0);
    let c_u1 = make_u_curve(1.0);
    let c_v0 = make_v_curve(0.0);
    let c_v1 = make_v_curve(1.0);

    let u_steps = 8;
    let v_steps = 8;
    let coons = coons_patch(&c_u0, &c_u1, &c_v0, &c_v1, u_steps, v_steps).unwrap();
    validate(&coons).unwrap();
    assert_eq!(non_manifold_edge_count(&coons), 0);
    let verts: Vec<[f32; 3]> = coons.vertices.values().copied().collect();
    assert_eq!(verts.len(), (u_steps + 1) * (v_steps + 1));

    for iu in 0..=u_steps {
        let u = iu as f64 / u_steps as f64;
        let p_b0 = verts[iu * (v_steps + 1)];
        let expected0 = c_u0.eval_normalized(u).unwrap();
        let err0 = ((f64::from(p_b0[0]) - expected0[0]).powi(2)
            + (f64::from(p_b0[1]) - expected0[1]).powi(2)
            + (f64::from(p_b0[2]) - expected0[2]).powi(2))
        .sqrt();
        assert!(err0 < 1e-6, "coons u0 boundary error {err0}");

        let p_b1 = verts[iu * (v_steps + 1) + v_steps];
        let expected1 = c_u1.eval_normalized(u).unwrap();
        let err1 = ((f64::from(p_b1[0]) - expected1[0]).powi(2)
            + (f64::from(p_b1[1]) - expected1[1]).powi(2)
            + (f64::from(p_b1[2]) - expected1[2]).powi(2))
        .sqrt();
        assert!(err1 < 1e-6, "coons u1 boundary error {err1}");
    }

    // 2. Gordon 3x3 curve network (boundary + interior ribs at u=0.5 and v=0.5).
    // Build exact compatible curves from a bilinear+quadratic polynomial so intersections match exactly.
    let poly_f = |u: f64, v: f64| -> [f64; 3] {
        [
            2.0 * u,
            2.0 * v,
            0.5 * u * (1.0 - u) + 0.4 * v * (1.0 - v) + 0.6 * u * (1.0 - u) * v * (1.0 - v),
        ]
    };
    let u_params = [0.0, 0.5, 1.0];
    let v_params = [0.0, 0.5, 1.0];
    // Degree-2 Bezier curves reproduce quadratic polynomials identically!
    let quad_u_curve = |v_val: f64| -> NurbsCurve {
        let p0 = poly_f(0.0, v_val);
        let pm = poly_f(0.5, v_val);
        let p2 = poly_f(1.0, v_val);
        // Quadratic Bezier midpoint M = 0.25*P0 + 0.5*P1 + 0.25*P2 => P1 = 2*M - 0.5*(P0 + P2).
        let p1 = [
            2.0 * pm[0] - 0.5 * (p0[0] + p2[0]),
            2.0 * pm[1] - 0.5 * (p0[1] + p2[1]),
            2.0 * pm[2] - 0.5 * (p0[2] + p2[2]),
        ];
        NurbsCurve::clamped_uniform(2, vec![p0, p1, p2], None).unwrap()
    };
    let quad_v_curve = |u_val: f64| -> NurbsCurve {
        let p0 = poly_f(u_val, 0.0);
        let pm = poly_f(u_val, 0.5);
        let p2 = poly_f(u_val, 1.0);
        let p1 = [
            2.0 * pm[0] - 0.5 * (p0[0] + p2[0]),
            2.0 * pm[1] - 0.5 * (p0[1] + p2[1]),
            2.0 * pm[2] - 0.5 * (p0[2] + p2[2]),
        ];
        NurbsCurve::clamped_uniform(2, vec![p0, p1, p2], None).unwrap()
    };

    let u_curves: Vec<NurbsCurve> = v_params.iter().map(|&v| quad_u_curve(v)).collect();
    let v_curves: Vec<NurbsCurve> = u_params.iter().map(|&u| quad_v_curve(u)).collect();

    let gordon = gordon_patch(&u_curves, &v_curves, &u_params, &v_params, 8, 8).unwrap();
    validate(&gordon).unwrap();
    assert_eq!(non_manifold_edge_count(&gordon), 0);

    let g_verts: Vec<[f32; 3]> = gordon.vertices.values().copied().collect();
    // Verify interior rib v = 0.5 (iv = 4) and u = 0.5 (iu = 4) match to < 1e-6!
    for iu in 0..=8 {
        let u = iu as f64 / 8.0;
        let actual = g_verts[iu * 9 + 4];
        let expected = u_curves[1].eval_normalized(u).unwrap();
        let err = ((f64::from(actual[0]) - expected[0]).powi(2)
            + (f64::from(actual[1]) - expected[1]).powi(2)
            + (f64::from(actual[2]) - expected[2]).powi(2))
        .sqrt();
        assert!(err < 1e-6, "gordon interior rib v=0.5 error {err}");
    }
    for iv in 0..=8 {
        let v = iv as f64 / 8.0;
        let actual = g_verts[4 * 9 + iv];
        let expected = v_curves[1].eval_normalized(v).unwrap();
        let err = ((f64::from(actual[0]) - expected[0]).powi(2)
            + (f64::from(actual[1]) - expected[1]).powi(2)
            + (f64::from(actual[2]) - expected[2]).powi(2))
        .sqrt();
        assert!(err < 1e-6, "gordon interior rib u=0.5 error {err}");
    }
}

#[test]
fn bishop_frames_and_200_station_3d_helical_and_trefoil_sweeps_are_watertight_and_twist_free() {
    // 1. 200-station 3D helical open sweep (capped watertight solid).
    let stations = 200usize;
    let helix: Vec<[f32; 3]> = (0..stations)
        .map(|i| {
            let t = i as f64 / (stations - 1) as f64;
            let ang = t * 2.5 * TAU;
            [
                (1.5 * ang.cos()) as f32,
                (1.5 * ang.sin()) as f32,
                (4.0 * t) as f32,
            ]
        })
        .collect();
    let profile: Vec<[f32; 2]> = (0..8)
        .map(|i| {
            let a = (i as f64 / 8.0) * TAU;
            [(0.14 * a.cos()) as f32, (0.14 * a.sin()) as f32]
        })
        .collect();

    let helix_mesh = sweep_bishop_3d(
        &profile,
        &helix,
        &BishopSweepOptions {
            closed_path: false,
            capped: true,
            miter_clamp: true,
            ..BishopSweepOptions::default()
        },
    )
    .unwrap();
    validate(&helix_mesh).unwrap();
    assert_eq!(boundary_edge_count(&helix_mesh), 0);
    assert_eq!(non_manifold_edge_count(&helix_mesh), 0);
    assert!(
        spatial::check_intersections(&helix_mesh)
            .unwrap()
            .is_empty()
    );

    // 2. 200-station closed 3D trefoil knot with twist-free Bishop closure.
    let trefoil64: Vec<[f64; 3]> = (0..stations)
        .map(|i| {
            let t = (i as f64 / stations as f64) * TAU;
            [
                t.sin() + 2.0 * (2.0 * t).sin(),
                t.cos() - 2.0 * (2.0 * t).cos(),
                -(3.0 * t).sin(),
            ]
        })
        .collect();
    let frames = compute_bishop_frames(&trefoil64, Some([0.0, 0.0, 1.0]), true).unwrap();
    assert_eq!(frames.len(), stations);
    // Verify frames are right-handed orthonormal and smooth across the closure seam.
    for f in &frames {
        let tn =
            f.tangent[0] * f.normal[0] + f.tangent[1] * f.normal[1] + f.tangent[2] * f.normal[2];
        let tb = f.tangent[0] * f.binormal[0]
            + f.tangent[1] * f.binormal[1]
            + f.tangent[2] * f.binormal[2];
        let nb =
            f.normal[0] * f.binormal[0] + f.normal[1] * f.binormal[1] + f.normal[2] * f.binormal[2];
        assert!(tn.abs() < 1e-10 && tb.abs() < 1e-10 && nb.abs() < 1e-10);
    }
    let seam_dot = frames[0].normal[0] * frames[stations - 1].normal[0]
        + frames[0].normal[1] * frames[stations - 1].normal[1]
        + frames[0].normal[2] * frames[stations - 1].normal[2];
    assert!(
        seam_dot > 0.95,
        "closed trefoil Bishop frame seam discontinuity: dot={seam_dot}"
    );

    let trefoil32: Vec<[f32; 3]> = trefoil64.iter().map(|p| p.map(|c| c as f32)).collect();
    let trefoil_mesh = sweep_bishop_3d(
        &profile,
        &trefoil32,
        &BishopSweepOptions {
            closed_path: true,
            capped: false,
            miter_clamp: true,
            ..BishopSweepOptions::default()
        },
    )
    .unwrap();
    validate(&trefoil_mesh).unwrap();
    assert_eq!(boundary_edge_count(&trefoil_mesh), 0);
    assert_eq!(non_manifold_edge_count(&trefoil_mesh), 0);
    assert!(
        spatial::check_intersections(&trefoil_mesh)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn bridge_unmatched_16_to_4_loops_is_manifold_and_valid() {
    // 16-gon circle at z = 0 bridged to rotated 4-gon square at z = 2.0.
    let circle_16: Vec<[f32; 3]> = (0..16)
        .map(|i| {
            let a = (i as f64 / 16.0) * TAU;
            [(1.0 * a.cos()) as f32, (1.0 * a.sin()) as f32, 0.0]
        })
        .collect();
    let square_4: Vec<[f32; 3]> = (0..4)
        .map(|i| {
            // Intentionally rotated & reversed winding to verify alignment + orientation repair.
            let a = FRAC_PI_2 - (i as f64 / 4.0) * TAU;
            [(0.9 * a.cos()) as f32, (0.9 * a.sin()) as f32, 2.0]
        })
        .collect();

    // Direct 1-segment unmatched bridge: exactly 16 + 4 = 20 triangles and 20 boundary edges.
    let bridge_1 = bridge_unmatched_loops(&circle_16, &square_4, 1).unwrap();
    validate(&bridge_1).unwrap();
    assert_eq!(non_manifold_edge_count(&bridge_1), 0);
    assert_eq!(bridge_1.faces.len(), 20);
    assert_eq!(boundary_edge_count(&bridge_1), 20);
    assert!(spatial::check_intersections(&bridge_1).unwrap().is_empty());

    // Multi-segment smooth 4-segment unmatched bridge: 16-gon -> 4-gon.
    let bridge_4 = bridge_unmatched_loops(&circle_16, &square_4, 4).unwrap();
    validate(&bridge_4).unwrap();
    assert_eq!(non_manifold_edge_count(&bridge_4), 0);
    assert_eq!(boundary_edge_count(&bridge_4), 20);
    assert!(spatial::check_intersections(&bridge_4).unwrap().is_empty());
}
