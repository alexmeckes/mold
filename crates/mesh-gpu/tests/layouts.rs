use mesh_core::Mesh;
use mesh_gpu::{GpuContext, layouts::LayoutComparison};
fn verify(mesh: Mesh, patch_size: usize) {
    let original = mesh.clone();
    let ctx = GpuContext::new().expect("GPU required");
    let c = LayoutComparison::new(&ctx, &mesh, patch_size).unwrap();
    let mut expected = std::collections::BTreeMap::<[u32; 2], Vec<u32>>::new();
    for (f, t) in mesh.triangles.iter().enumerate() {
        for i in 0..3 {
            let a = t[i];
            let b = t[(i + 1) % 3];
            expected
                .entry([a.min(b), a.max(b)])
                .or_default()
                .push(f as u32);
        }
    }
    let r = c.query(&ctx, c.edges()).unwrap();
    let want: Vec<_> = expected
        .values()
        .map(|f| [f[0], *f.get(1).unwrap_or(&u32::MAX)])
        .collect();
    assert_eq!(r.indexed.faces, want);
    assert_eq!(r.patched.faces, want);
    assert_eq!(mesh, original);
    if patch_size == 1 && mesh.triangles.len() > 1 {
        assert!(c.patched_storage.crossing_edges > 0);
        assert_eq!(
            c.patched_storage.crossing_edges,
            c.patched_storage.duplicate_edge_records
        );
        assert!(c.patched_storage.halo_faces > 0);
    }
    let reverse: Vec<_> = c.edges().iter().rev().map(|e| [e[1], e[0]]).collect();
    let rr = c.query(&ctx, &reverse).unwrap();
    assert_eq!(
        rr.indexed.faces,
        want.iter().rev().copied().collect::<Vec<_>>()
    );
    assert_eq!(rr.patched.faces, rr.indexed.faces);
    assert!(c.query(&ctx, &[[0, u32::MAX]]).is_err());
}
#[test]
fn open_grid_boundaries_crossings_and_corner_seams() {
    let mut m = Mesh {
        positions: vec![],
        triangles: vec![],
        corner_uvs: vec![],
    };
    for y in 0..4 {
        for x in 0..5 {
            m.positions.push([x as f32, y as f32, 0.]);
        }
    }
    for y in 0..3 {
        for x in 0..4 {
            let a = y * 5 + x;
            m.triangles.extend([[a, a + 1, a + 6], [a, a + 6, a + 5]]);
        }
    }
    m.corner_uvs = (0..m.triangles.len())
        .map(|i| [[i as f32, 0.], [i as f32, 1.], [i as f32, 2.]])
        .collect();
    verify(m.clone(), 1);
    verify(m, 7);
}
#[test]
fn closed_tetrahedron() {
    verify(
        Mesh {
            positions: vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            triangles: vec![[0, 2, 1], [0, 1, 3], [1, 2, 3], [2, 0, 3]],
            corner_uvs: vec![[[0., 0.]; 3]; 4],
        },
        1,
    );
}
#[test]
fn single_boundary_triangle() {
    verify(
        Mesh {
            positions: vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
            triangles: vec![[0, 1, 2]],
            corner_uvs: vec![[[0., 0.]; 3]],
        },
        4,
    );
}
