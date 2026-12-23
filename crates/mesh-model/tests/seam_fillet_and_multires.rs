use mesh_model::game::{
    MultiresBrushKind, MultiresBrushOp, MultiresMesh, SmartUvOptions, smart_unwrap_and_pack,
};
use mesh_model::{
    BooleanKind, FaceId, Operation, PolyMesh, Primitive, SeamFilletOptions,
    boolean_with_seam_fillet, plan_and_evaluate, validate,
};

const IDENTITY: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

fn make_box_at(size: [f32; 3], offset: [f32; 3]) -> PolyMesh {
    let (_, base) = plan_and_evaluate(
        &PolyMesh::default(),
        &Operation::Primitive(Primitive::Box { size }),
    )
    .expect("box primitive");
    if offset == [0.0, 0.0, 0.0] {
        return base;
    }
    let verts: Vec<_> = base.vertices.keys().copied().collect();
    let (_, moved) = plan_and_evaluate(
        &base,
        &Operation::Transform {
            vertices: verts,
            matrix: IDENTITY,
            offset,
        },
    )
    .expect("translate box");
    moved
}

fn make_cylinder_at(radius: f32, height: f32, segments: u32, offset: [f32; 3]) -> PolyMesh {
    let (_, base) = plan_and_evaluate(
        &PolyMesh::default(),
        &Operation::Primitive(Primitive::Cylinder {
            radius,
            height,
            segments,
        }),
    )
    .expect("cylinder primitive");
    if offset == [0.0, 0.0, 0.0] {
        return base;
    }
    let verts: Vec<_> = base.vertices.keys().copied().collect();
    let (_, moved) = plan_and_evaluate(
        &base,
        &Operation::Transform {
            vertices: verts,
            matrix: IDENTITY,
            offset,
        },
    )
    .expect("translate cylinder");
    moved
}

#[test]
fn boolean_with_seam_fillet_union_and_difference_produce_validated_fillets_deterministically() {
    let opts = SeamFilletOptions {
        width: 0.05,
        segments: 2,
        profile: 0.5,
        auto_clamp: true,
    };

    // 1. Box ∪ Box (offset overlapping L-block)
    let box_a = make_box_at([2.0, 2.0, 1.0], [0.0, 0.0, 0.0]);
    let box_b = make_box_at([1.0, 1.0, 2.0], [0.35, 0.35, 0.45]);
    let (union_a, rep_ua) =
        boolean_with_seam_fillet(&box_a, &box_b, BooleanKind::Union, &opts).expect("union fillet");
    let (union_b, rep_ub) = boolean_with_seam_fillet(&box_a, &box_b, BooleanKind::Union, &opts)
        .expect("union fillet repeat");

    validate(&union_a).expect("filleted union must pass validate()");
    assert_eq!(
        union_a, union_b,
        "union seam fillet must be bit-exact deterministic"
    );
    assert_eq!(rep_ua, rep_ub);
    assert!(
        rep_ua.seam_edge_count > 0,
        "expected intersection seam edges"
    );
    assert!(
        rep_ua.filleted_edge_count > 0,
        "expected filleted seam edges (rep_ua={rep_ua:?})"
    );
    assert!(
        rep_ua.face_count_after > rep_ua.face_count_before,
        "expected bevel strip faces along seam ({} -> {})",
        rep_ua.face_count_before,
        rep_ua.face_count_after
    );

    // 2. Box \ Cylinder (drilled bore with auto-filleted rim)
    let plate = make_box_at([2.0, 2.0, 0.8], [0.0, 0.0, 0.0]);
    let bore = make_cylinder_at(0.45, 1.6, 16, [0.0, 0.0, 0.0]);
    let (diff_mesh, rep_d) =
        boolean_with_seam_fillet(&plate, &bore, BooleanKind::Difference, &opts)
            .expect("difference fillet");
    validate(&diff_mesh).expect("filleted difference must pass validate()");
    assert!(
        rep_d.seam_edge_count >= 16,
        "expected full cylinder seam loop"
    );
    assert!(
        rep_d.filleted_edge_count > 0,
        "expected filleted difference seam edges (rep_d={rep_d:?})"
    );
    assert!(rep_d.face_count_after > rep_d.face_count_before);

    // 3. Box ∩ Box (intersection with chamfered profile = 0.0)
    let chamfer_opts = SeamFilletOptions {
        width: 0.04,
        segments: 1,
        profile: 0.0,
        auto_clamp: true,
    };
    let (inter_mesh, rep_i) =
        boolean_with_seam_fillet(&box_a, &box_b, BooleanKind::Intersection, &chamfer_opts)
            .expect("intersection chamfer");
    validate(&inter_mesh).expect("filleted intersection must pass validate()");
    assert!(rep_i.seam_edge_count > 0);
    assert!(rep_i.filleted_edge_count > 0);

    println!(
        "Seam-fillet Union: seams={}, filleted={}, faces {}->{}, eff_w={:.4}..={:.4}",
        rep_ua.seam_edge_count,
        rep_ua.filleted_edge_count,
        rep_ua.face_count_before,
        rep_ua.face_count_after,
        rep_ua.effective_min_width,
        rep_ua.effective_max_width
    );
    println!(
        "Seam-fillet Difference (Box-Cyl): seams={}, filleted={}, faces {}->{}, eff_w={:.4}..={:.4}",
        rep_d.seam_edge_count,
        rep_d.filleted_edge_count,
        rep_d.face_count_before,
        rep_d.face_count_after,
        rep_d.effective_min_width,
        rep_d.effective_max_width
    );
}

#[test]
fn multires_sculpt_preserves_fine_tangent_detail_across_coarse_edits_and_bakes_maps() {
    let mut base = make_box_at([1.6, 1.6, 1.6], [0.0, 0.0, 0.0]);
    let all_faces: Vec<FaceId> = base.faces.keys().copied().collect();
    smart_unwrap_and_pack(&mut base, &all_faces, &SmartUvOptions::default()).expect("unwrap base");

    let mut multires = MultiresMesh::from_base(base.clone(), 2).expect("multires level 2");
    let unsculpted_l2 = multires.evaluate_level(2).expect("eval unsculpted L2");
    assert_eq!(unsculpted_l2.faces.len(), base.faces.len() * 16);

    // Apply symmetric inflate + crease + noise strokes at level 2.
    let s1 = multires
        .apply_sculpt_brush(
            2,
            MultiresBrushOp {
                kind: MultiresBrushKind::Inflate,
                center: [0.35, 0.0, 0.7],
                radius: 0.55,
                strength: 0.14,
                symmetry_x: true,
                ..MultiresBrushOp::default()
            },
        )
        .expect("inflate stroke");
    assert!(s1.affected_vertices > 0 && s1.max_displacement > 0.05);

    let s2 = multires
        .apply_sculpt_brush(
            2,
            MultiresBrushOp {
                kind: MultiresBrushKind::Crease,
                center: [0.0, 0.65, 0.1],
                radius: 0.45,
                strength: 0.09,
                ..MultiresBrushOp::default()
            },
        )
        .expect("crease stroke");
    assert!(s2.affected_vertices > 0);

    let s3 = multires
        .apply_sculpt_brush(
            2,
            MultiresBrushOp {
                kind: MultiresBrushKind::Noise,
                center: [0.0, 0.0, -0.7],
                radius: 0.7,
                strength: 0.06,
                noise_frequency: 5.0,
                noise_seed: 13,
                ..MultiresBrushOp::default()
            },
        )
        .expect("noise stroke");
    assert!(s3.affected_vertices > 0);

    // Verify JSON serde roundtrip + determinism.
    let json_text = serde_json::to_string(&multires).expect("serialize multires");
    let restored: MultiresMesh = serde_json::from_str(&json_text).expect("deserialize multires");
    assert_eq!(multires, restored);

    // Apply coarse level-0 edit (stretch Z by 1.35x and shear X by 0.2*Z) and verify fine
    // tangent-space detail survives on the deformed level-2 surface!
    let mut edited_l0 = base.clone();
    for pos in edited_l0.vertices.values_mut() {
        pos[0] += 0.2 * pos[2];
        pos[2] *= 1.35;
    }
    let unsculpted_deformed = MultiresMesh::from_base(edited_l0.clone(), 2)
        .expect("unsculpted deformed multires")
        .evaluate_level(2)
        .expect("eval unsculpted deformed L2");

    multires
        .apply_coarse_edit(edited_l0)
        .expect("apply coarse edit preserving detail");
    let sculpted_deformed = multires
        .evaluate_level(2)
        .expect("eval sculpted deformed L2");
    validate(&sculpted_deformed).expect("sculpted deformed L2 valid");

    let mut max_preserved_detail = 0.0_f64;
    let mut detail_verts = 0usize;
    for (vid, p_sculpt) in &sculpted_deformed.vertices {
        let p_base = unsculpted_deformed.vertices[vid];
        let dx = f64::from(p_sculpt[0] - p_base[0]);
        let dy = f64::from(p_sculpt[1] - p_base[1]);
        let dz = f64::from(p_sculpt[2] - p_base[2]);
        let dist = (dx * dx + dy * dy + dz * dz).sqrt();
        if dist > 1e-3 {
            detail_verts += 1;
            max_preserved_detail = max_preserved_detail.max(dist);
        }
    }
    assert!(
        detail_verts >= 10 && max_preserved_detail > 0.05,
        "expected fine detail preserved after coarse deformation (verts={detail_verts}, max={max_preserved_detail:.4})"
    );

    // Bake level-2 sculpted detail down to level-0 UV0 normal + height + AO PNGs.
    let baked = multires
        .bake_multires_maps(128)
        .expect("bake multires maps");
    assert_eq!(baked.resolution, 128);
    assert!(baked.normal_png.starts_with(b"\x89PNG"));
    assert!(baked.height_png.starts_with(b"\x89PNG"));
    assert!(baked.ao_png.starts_with(b"\x89PNG"));
    assert!(baked.coverage > 0.3);

    // Verify tangent-space normal map is non-flat and height map has meaningful displacement range.
    let non_flat_normals = baked
        .normal_rgb
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|px| px[0].abs_diff(128) > 6 || px[1].abs_diff(128) > 6)
        .count();
    let min_h = baked.height_gray.iter().copied().min().unwrap_or(128);
    let max_h = baked.height_gray.iter().copied().max().unwrap_or(128);
    assert!(
        non_flat_normals > 300,
        "expected non-flat multires baked normal map (non_flat={non_flat_normals})"
    );
    assert!(
        max_h.saturating_sub(min_h) >= 20,
        "expected meaningful multires height range (min={min_h}, max={max_h})"
    );

    println!(
        "Multires L0->L2: verts={}, detail_verts_after_coarse_edit={}, max_detail={max_preserved_detail:.4}, bake(128px): non_flat_normals={non_flat_normals}, height={min_h}..={max_h}, coverage={:.2}",
        sculpted_deformed.vertices.len(),
        detail_verts,
        baked.coverage
    );
}
