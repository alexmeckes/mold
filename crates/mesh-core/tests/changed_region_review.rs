use mesh_core::{Mesh, PreparedValidation, validate_mesh};

fn grid(n: u32) -> Mesh {
    let positions = (0..=n)
        .flat_map(|y| (0..=n).map(move |x| [x as f32, y as f32, 0.]))
        .collect();
    let mut triangles = vec![];
    for y in 0..n {
        for x in 0..n {
            let a = y * (n + 1) + x;
            triangles.extend([[a, a + 1, a + n + 2], [a, a + n + 2, a + n + 1]]);
        }
    }
    Mesh {
        positions,
        corner_uvs: vec![[[0.; 2]; 3]; triangles.len()],
        triangles,
    }
}

fn compare(prepared: &PreparedValidation, mesh: &Mesh) {
    let reference = validate_mesh(mesh);
    let (region, _) = prepared.validate(mesh);
    assert_eq!(
        reference.is_ok(),
        region.is_ok(),
        "reference={reference:?}, changed_region={region:?}, mesh={mesh:?}"
    );
}

#[test]
fn changed_region_checks_unmodified_neighbors_and_owns_its_base() {
    let mut source = grid(4);
    let prepared = PreparedValidation::new(&source).unwrap();
    let original = source.clone();
    // Mutating the caller's source must never silently alter the cached premise.
    source.positions[0][0] = f32::NAN;
    compare(&prepared, &source);
    let (result, _) = prepared.validate(&original);
    result.unwrap();

    // Distant boundary corners are identified without shrinking the mesh. The
    // unchanged face graph is globally connected, but the touched vertex fan is not.
    let mut pinched = original.clone();
    for triangle in &mut pinched.triangles {
        for vertex in triangle {
            if *vertex == 24 {
                *vertex = 0;
            }
        }
    }
    let (result, stats) = prepared.validate(&pinched);
    assert!(result.is_err());
    assert!(!stats.used_fallback);
    compare(&prepared, &pinched);

    // Duplicate a distant unchanged face. Checking only changed/changed pairs
    // would miss the duplicate against cached base incidence.
    let mut duplicate = original.clone();
    duplicate.triangles[0] = duplicate.triangles[31];
    let (result, stats) = prepared.validate(&duplicate);
    assert!(result.is_err());
    assert!(!stats.used_fallback);
    compare(&prepared, &duplicate);

    // A disconnected appended component is valid; global connectivity is not
    // part of the surface contract.
    let mut disconnected = original.clone();
    let offset = disconnected.positions.len() as u32;
    disconnected
        .positions
        .extend([[10., 0., 0.], [11., 0., 0.], [10., 1., 0.]]);
    disconnected
        .triangles
        .push([offset, offset + 1, offset + 2]);
    disconnected.corner_uvs.push([[0.; 2]; 3]);
    let (result, stats) = prepared.validate(&disconnected);
    result.unwrap();
    assert!(!stats.used_fallback);
    compare(&prepared, &disconnected);
}

#[test]
fn arbitrary_materialized_output_matches_full_validation() {
    let base = grid(5);
    let prepared = PreparedValidation::new(&base).unwrap();
    let mut seed = 0xa68f_12c7_u32;
    for _ in 0..2048 {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let mut mesh = base.clone();
        let fi = seed as usize % mesh.triangles.len();
        let vi = (seed >> 10) as usize % mesh.positions.len();
        match (seed >> 20) % 14 {
            0 => mesh.triangles[fi].swap(0, 1),
            1 => mesh.triangles[fi][vi % 3] = (seed >> 8) % 40,
            2 => mesh.triangles[fi] = mesh.triangles[(fi + 17) % mesh.triangles.len()],
            3 => mesh.corner_uvs[fi][vi % 3][0] = f32::from_bits(seed),
            4 => mesh.positions[vi][0] = f32::from_bits(seed),
            5 => {
                mesh.triangles.remove(fi);
                mesh.corner_uvs.remove(fi);
            }
            6 => {
                mesh.triangles.push(mesh.triangles[fi]);
                mesh.corner_uvs.push(mesh.corner_uvs[fi]);
            }
            7 => mesh.positions.push([f32::from_bits(seed), 0., 0.]),
            8 => {
                mesh.triangles[fi].rotate_left(1);
                mesh.corner_uvs[fi].rotate_left(1);
            }
            9 => {
                mesh.triangles.swap(fi, (fi + 1) % base.triangles.len());
                mesh.corner_uvs.swap(fi, (fi + 1) % base.triangles.len());
            }
            10 => mesh.corner_uvs[fi][vi % 3][0] = f32::NAN,
            11 => {
                mesh.corner_uvs.pop();
            }
            12 => {
                mesh.positions.pop();
            }
            _ => mesh.triangles[fi][vi % 3] = u32::MAX,
        }
        compare(&prepared, &mesh);
    }
}

#[test]
fn large_edits_fall_back_but_high_valence_fans_remain_complete() {
    let base = grid(5);
    let prepared = PreparedValidation::new(&base).unwrap();
    let mut edited = base.clone();
    for triangle in edited.triangles.iter_mut().take(33) {
        triangle.rotate_left(1);
    }
    let (result, stats) = prepared.validate(&edited);
    result.unwrap();
    assert!(stats.used_fallback);
    compare(&prepared, &edited);

    let n = 256;
    let mut positions = vec![[0., 0., 0.]];
    for i in 0..n {
        let angle = i as f32 * std::f32::consts::TAU / n as f32;
        positions.push([angle.cos(), angle.sin(), 0.]);
    }
    let mut fan = Mesh {
        positions,
        triangles: (0..n)
            .map(|i| [0, i as u32 + 1, ((i + 1) % n) as u32 + 1])
            .collect(),
        corner_uvs: vec![[[0.; 2]; 3]; n],
    };
    let prepared = PreparedValidation::new(&fan).unwrap();
    fan.corner_uvs[0][0] = [1., 1.];
    let (result, stats) = prepared.validate(&fan);
    result.unwrap();
    assert!(!stats.used_fallback);
    assert_eq!(stats.changed_faces, 1);
    assert_eq!(stats.affected_vertices, 3);
    compare(&prepared, &fan);
}
