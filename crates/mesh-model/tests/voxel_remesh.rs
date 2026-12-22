use mesh_model::game::voxel_remesh::{
    VoxelRemeshOptions, shell_closed_solid, voxel_remesh_mesh, voxel_remesh_soup,
};
use mesh_model::*;
use std::collections::HashMap;
use std::time::Instant;

fn box_mesh(size: [f32; 3], offset: [f32; 3]) -> PolyMesh {
    let mut m = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size }),
        )
        .unwrap(),
    )
    .unwrap();
    for p in m.vertices.values_mut() {
        p[0] += offset[0];
        p[1] += offset[1];
        p[2] += offset[2];
    }
    m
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

fn mesh_aabb(m: &PolyMesh) -> ([f32; 3], [f32; 3]) {
    let mut lo = [f32::INFINITY; 3];
    let mut hi = [f32::NEG_INFINITY; 3];
    for p in m.vertices.values() {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (lo, hi)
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

fn connected_shell_count(m: &PolyMesh) -> usize {
    let mut adj: HashMap<VertexId, Vec<VertexId>> = HashMap::new();
    for f in m.faces.values() {
        for (i, j) in f.boundary_corner_pairs().unwrap() {
            let a = f.vertices[i];
            let b = f.vertices[j];
            adj.entry(a).or_default().push(b);
            adj.entry(b).or_default().push(a);
        }
    }
    let mut visited = std::collections::HashSet::new();
    let mut shells = 0usize;
    for &seed in m.vertices.keys() {
        if !visited.insert(seed) {
            continue;
        }
        shells += 1;
        let mut stack = vec![seed];
        while let Some(v) = stack.pop() {
            if let Some(nbs) = adj.get(&v) {
                for &nb in nbs {
                    if visited.insert(nb) {
                        stack.push(nb);
                    }
                }
            }
        }
    }
    shells
}

fn assert_watertight_clean(m: &PolyMesh, context: &str) {
    validate(m).unwrap_or_else(|e| panic!("{context}: validate failed: {e}"));
    assert_eq!(
        boundary_edge_count(m),
        0,
        "{context}: expected 0 boundary edges (watertight)"
    );
    let hits = spatial::check_intersections(m)
        .unwrap_or_else(|e| panic!("{context}: spatial check failed: {e}"));
    assert!(
        hits.is_empty(),
        "{context}: expected 0 self-intersections, got {}",
        hits.len()
    );
}

/// Append a box triangle soup `[min, max]` into `(positions, triangles)`, optionally skipping one face
/// (`skip_face: Some(0..6)`) or adding a T-junction split to simulate dirty/non-manifold input.
fn append_box_soup(
    positions: &mut Vec<[f32; 3]>,
    triangles: &mut Vec<[usize; 3]>,
    lo: [f32; 3],
    hi: [f32; 3],
    skip_face: Option<usize>,
    add_tjunction: bool,
) {
    let base = positions.len();
    positions.extend_from_slice(&[
        [lo[0], lo[1], lo[2]], // 0
        [hi[0], lo[1], lo[2]], // 1
        [hi[0], hi[1], lo[2]], // 2
        [lo[0], hi[1], lo[2]], // 3
        [lo[0], lo[1], hi[2]], // 4
        [hi[0], lo[1], hi[2]], // 5
        [hi[0], hi[1], hi[2]], // 6
        [lo[0], hi[1], hi[2]], // 7
    ]);
    // Outward CCW quads for each of the 6 box faces.
    let quads = [
        [0, 3, 2, 1], // -Z
        [4, 5, 6, 7], // +Z
        [0, 1, 5, 4], // -Y
        [3, 7, 6, 2], // +Y
        [0, 4, 7, 3], // -X
        [1, 2, 6, 5], // +X
    ];
    for (fi, q) in quads.iter().enumerate() {
        if skip_face == Some(fi) {
            continue;
        }
        let v = q.map(|i| base + i);
        if add_tjunction && fi == 1 {
            // Split edge (v[0], v[1]) with a midpoint T-junction vertex not shared by adjacent face!
            let mid_idx = positions.len();
            let p0 = positions[v[0]];
            let p1 = positions[v[1]];
            positions.push([
                0.5 * (p0[0] + p1[0]),
                0.5 * (p0[1] + p1[1]),
                0.5 * (p0[2] + p1[2]),
            ]);
            triangles.push([v[0], mid_idx, v[3]]);
            triangles.push([mid_idx, v[1], v[2]]);
            triangles.push([mid_idx, v[2], v[3]]);
        } else {
            triangles.push([v[0], v[1], v[2]]);
            triangles.push([v[0], v[2], v[3]]);
        }
    }
}

#[test]
fn dirty_nonmanifold_open_self_intersecting_soup_repairs_to_watertight_manifold() {
    let mut positions = Vec::new();
    let mut triangles = Vec::new();

    // Box A: [-1, 1]^3 with a T-junction on +Z face AND a small missing face on +X (overlap covers it).
    append_box_soup(
        &mut positions,
        &mut triangles,
        [-1.0, -1.0, -1.0],
        [1.0, 1.0, 1.0],
        Some(5), // missing +X face (open!)
        true,    // T-junction on +Z!
    );
    // Box B: [0, 2] x [-0.8, 0.8] x [-0.8, 0.8] deeply self-intersecting Box A!
    append_box_soup(
        &mut positions,
        &mut triangles,
        [0.0, -0.8, -0.8],
        [2.0, 0.8, 0.8],
        None,
        false,
    );
    // Add a stray non-manifold interior fin triangle and a degenerate zero-area triangle!
    let fin_base = positions.len();
    positions.extend_from_slice(&[[0.0, 0.0, 0.0], [0.5, 0.0, 0.0], [0.0, 0.5, 0.0]]);
    triangles.push([fin_base, fin_base + 1, fin_base + 2]);
    triangles.push([0, 0, 1]); // degenerate

    let t0 = Instant::now();
    let res = voxel_remesh_soup(
        &positions,
        &triangles,
        &VoxelRemeshOptions {
            resolution: 32,
            ..VoxelRemeshOptions::default()
        },
    )
    .expect("dirty soup shrinkwrap repair must succeed");
    let elapsed = t0.elapsed();

    assert_watertight_clean(&res.mesh, "dirty_soup_repair");
    assert_eq!(
        connected_shell_count(&res.mesh),
        1,
        "repaired overlapping soup should fuse into 1 clean watertight shell"
    );

    // Analytical union volume: Box A (8.0) + Box B outside A (1.0 * 1.6 * 1.6 = 2.56) = 10.56.
    let vol = signed_volume(&res.mesh);
    assert!(
        (vol - 10.56).abs() < 0.75,
        "repaired volume {vol:.3} should approximate 10.56"
    );
    eprintln!(
        "[bench] dirty soup repair (res=32): {elapsed:.2?} -> {} verts, {} tris, vol={vol:.3}",
        res.vertex_count, res.triangle_count
    );

    // Also test dirty PolyMesh (with missing face -> fails `validate()`) directly through `voxel_remesh_mesh`!
    let mut dirty_mesh = box_mesh([2.0; 3], [0.0; 3]);
    let first_face = *dirty_mesh.faces.keys().next().unwrap();
    dirty_mesh.faces.remove(&first_face);
    // `dirty_mesh` is open (has boundary edges); `voxel_remesh_mesh` must still produce a watertight solid!
    let res_mesh = voxel_remesh_mesh(
        &dirty_mesh,
        &VoxelRemeshOptions {
            resolution: 28,
            ..VoxelRemeshOptions::default()
        },
    )
    .expect("open PolyMesh shrinkwrap repair must succeed");
    assert_watertight_clean(&res_mesh.mesh, "open_polymesh_repair");
    let open_vol = signed_volume(&res_mesh.mesh);
    assert!(
        open_vol > 5.0 && open_vol < 9.0,
        "repaired open box volume {open_vol:.3} should be near 8.0"
    );
}

#[test]
fn arbitrary_3d_solid_offset_expand_and_shrink() {
    let cube = box_mesh([2.0; 3], [0.0; 3]); // [-1, 1]^3, vol = 8.0

    // 1. Outward expansion by +0.15 -> expected AABB ~[-1.15, 1.15]^3, rounded-box volume ~ 11.9
    let expanded = voxel_remesh_mesh(
        &cube,
        &VoxelRemeshOptions {
            resolution: 32,
            offset: 0.15,
            ..VoxelRemeshOptions::default()
        },
    )
    .expect("outward +0.15 offset must succeed");
    assert_watertight_clean(&expanded.mesh, "offset_expand");
    let (exp_lo, exp_hi) = mesh_aabb(&expanded.mesh);
    let exp_vol = signed_volume(&expanded.mesh);
    for k in 0..3 {
        assert!(
            exp_lo[k] < -1.10 && exp_hi[k] > 1.10,
            "axis {k}: expected expanded bounds beyond ±1.10, got [{}, {}]",
            exp_lo[k],
            exp_hi[k]
        );
    }
    assert!(
        exp_vol > 10.5 && exp_vol < 13.0,
        "expanded volume {exp_vol:.3} should be strictly larger than 8.0 (near ~11.8)"
    );

    // 2. Inward shrink by -0.10 -> expected AABB ~[-0.90, 0.90]^3, vol ~ 1.8^3 = 5.832
    let shrunk = voxel_remesh_mesh(
        &cube,
        &VoxelRemeshOptions {
            resolution: 32,
            offset: -0.10,
            ..VoxelRemeshOptions::default()
        },
    )
    .expect("inward -0.10 offset must succeed");
    assert_watertight_clean(&shrunk.mesh, "offset_shrink");
    let (shr_lo, shr_hi) = mesh_aabb(&shrunk.mesh);
    let shr_vol = signed_volume(&shrunk.mesh);
    for k in 0..3 {
        assert!(
            shr_lo[k] > -0.96 && shr_hi[k] < 0.96,
            "axis {k}: expected shrunk bounds inside ±0.96, got [{}, {}]",
            shr_lo[k],
            shr_hi[k]
        );
    }
    assert!(
        shr_vol > 4.8 && shr_vol < 6.6,
        "shrunk volume {shr_vol:.3} should be strictly smaller than 8.0 (near 5.832)"
    );
    eprintln!(
        "[bench] offset +0.15 vol={exp_vol:.3} (bbox [{:.2},{:.2}]), offset -0.10 vol={shr_vol:.3} (bbox [{:.2},{:.2}])",
        exp_lo[0], exp_hi[0], shr_lo[0], shr_hi[0]
    );
}

#[test]
fn closed_solid_hollowing_on_concave_l_shape_and_box() {
    // 1. Hollow a 2×2×2 box with wall thickness 0.35.
    let cube = box_mesh([2.0; 3], [0.0; 3]);
    let t0 = Instant::now();
    let hollow_box = shell_closed_solid(&cube, 0.35, 36).expect("shell_closed_solid on box failed");
    let elapsed_box = t0.elapsed();
    assert_watertight_clean(&hollow_box.mesh, "hollow_box");
    // Must contain TWO disconnected shells: outer shell (positive vol) + inner cavity (negative vol)!
    assert_eq!(
        connected_shell_count(&hollow_box.mesh),
        2,
        "hollowed closed box must have outer shell + inner cavity (2 shells)"
    );
    let box_net_vol = signed_volume(&hollow_box.mesh);
    // Exact hollow box volume: 2.0^3 - (2.0 - 0.7)^3 = 8.0 - 2.197 = 5.803.
    assert!(
        box_net_vol > 4.0 && box_net_vol < 7.2,
        "hollow box net volume {box_net_vol:.3} must be positive and smaller than 8.0 (near 5.80)"
    );

    // 2. Hollow a concave L-shaped solid built via exact union of two overlapping boxes!
    let leg_a = box_mesh([2.0, 4.0, 2.0], [0.0, 0.0, 0.0]);
    let leg_b = box_mesh([4.0, 2.0, 2.0], [1.0, -1.0, 0.0]);
    let l_shape = boolean_solid_arrangement(&leg_a, &leg_b, BooleanKind::Union)
        .unwrap()
        .mesh;
    let l_solid_vol = signed_volume(&l_shape); // 16 + 16 - 8 = 24.0
    assert!((l_solid_vol - 24.0).abs() < 1e-3);

    let t1 = Instant::now();
    let hollow_l = shell_closed_solid(&l_shape, 0.40, 40).expect("shell_closed_solid on L failed");
    let elapsed_l = t1.elapsed();
    assert_watertight_clean(&hollow_l.mesh, "hollow_concave_l_shape");
    assert_eq!(
        connected_shell_count(&hollow_l.mesh),
        2,
        "hollowed concave L-shape must have outer shell + inner cavity (2 shells)"
    );
    let l_net_vol = signed_volume(&hollow_l.mesh);
    assert!(
        l_net_vol > 10.0 && l_net_vol < l_solid_vol - 3.0,
        "hollow concave L-shape net volume {l_net_vol:.3} must be positive and strictly smaller than {l_solid_vol:.3}"
    );
    eprintln!(
        "[bench] shell_closed_solid box (res=36, t=0.35): {elapsed_box:.2?} vol={box_net_vol:.3} ({} tris); concave L-shape (res=40, t=0.40): {elapsed_l:.2?} vol={l_net_vol:.3}/{l_solid_vol:.1} ({} tris)",
        hollow_box.triangle_count, hollow_l.triangle_count
    );
}

#[test]
fn bit_exact_determinism_across_repeated_runs() {
    let cube = box_mesh([2.0; 3], [0.0; 3]);
    let opts = VoxelRemeshOptions {
        resolution: 24,
        offset: 0.1,
        shell_thickness: Some(0.35),
        smooth_iterations: 2,
        project_to_surface: true,
        winding_threshold: 0.5,
    };
    let a = voxel_remesh_mesh(&cube, &opts).unwrap();
    let b = voxel_remesh_mesh(&cube, &opts).unwrap();
    assert_eq!(
        serde_json::to_vec(&a.mesh).unwrap(),
        serde_json::to_vec(&b.mesh).unwrap(),
        "repeated voxel_remesh_mesh runs must be bit-exact identical"
    );
    assert_eq!(a.grid_dims, b.grid_dims);
    assert_eq!(a.vertex_count, b.vertex_count);
    assert_eq!(a.triangle_count, b.triangle_count);
}

#[test]
fn centered_shell_thickness_and_error_guards() {
    // Centered shell via `|sdf(p)| - t/2 = 0` (`offset = 0.0`, `shell_thickness = Some(0.30)`).
    let cube = box_mesh([2.0; 3], [0.0; 3]);
    let centered = voxel_remesh_mesh(
        &cube,
        &VoxelRemeshOptions {
            resolution: 32,
            offset: 0.0,
            shell_thickness: Some(0.30),
            smooth_iterations: 1,
            project_to_surface: true,
            winding_threshold: 0.5,
        },
    )
    .expect("centered shell_thickness must succeed");
    assert_watertight_clean(&centered.mesh, "centered_shell");
    assert_eq!(connected_shell_count(&centered.mesh), 2);
    let (lo, hi) = mesh_aabb(&centered.mesh);
    // Outer wall sits at ±(1.0 + 0.15) = ±1.15.
    assert!(lo[0] < -1.10 && hi[0] > 1.10);
    let vol = signed_volume(&centered.mesh);
    assert!(vol > 5.0 && vol < 8.5, "centered shell vol={vol:.3}");

    // Error guards on invalid inputs.
    assert!(voxel_remesh_soup(&[], &[], &VoxelRemeshOptions::default()).is_err());
    assert!(
        voxel_remesh_mesh(
            &cube,
            &VoxelRemeshOptions {
                shell_thickness: Some(-0.1),
                ..VoxelRemeshOptions::default()
            }
        )
        .is_err()
    );
    assert!(
        voxel_remesh_mesh(
            &cube,
            &VoxelRemeshOptions {
                offset: f32::NAN,
                ..VoxelRemeshOptions::default()
            }
        )
        .is_err()
    );
    assert!(shell_closed_solid(&cube, 0.0, 24).is_err());
}
