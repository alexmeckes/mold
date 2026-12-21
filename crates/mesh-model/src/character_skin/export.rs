//! glTF skin payload, retaining the ordinary exporter's seam/material splitting.
use super::*;
fn floats_fixed<const N: usize>(
    root: &mut Value,
    data: &mut Vec<u8>,
    values: &[[f32; N]],
    kind: &str,
    bounds: bool,
) -> usize {
    let start = data.len();
    let byte_len = values.len() * N * 4;
    data.resize(start + byte_len, 0);
    let dst = &mut data[start..];
    let mut off = 0;
    for v in values {
        for &x in v {
            dst[off..off + 4].copy_from_slice(&x.to_le_bytes());
            off += 4;
        }
    }
    let view = root["bufferViews"].as_array().unwrap().len();
    root["bufferViews"]
        .as_array_mut()
        .unwrap()
        .push(json!({"buffer":0,"byteOffset":start,"byteLength":byte_len}));
    let index = root["accessors"].as_array().unwrap().len();
    let mut a = json!({"bufferView":view,"componentType":5126,"count":values.len(),"type":kind});
    if bounds {
        let mut lo = [f32::INFINITY; N];
        let mut hi = [f32::NEG_INFINITY; N];
        for v in values {
            for ((lo_i, hi_i), &v_i) in lo.iter_mut().zip(&mut hi).zip(v) {
                *lo_i = lo_i.min(v_i);
                *hi_i = hi_i.max(v_i);
            }
        }
        a["min"] = json!(lo.as_slice());
        a["max"] = json!(hi.as_slice());
    }
    root["accessors"].as_array_mut().unwrap().push(a);
    index
}
fn vertex_buffer(root: &mut Value, accessor: usize) {
    let view = root["accessors"][accessor]["bufferView"].as_u64().unwrap() as usize;
    root["bufferViews"][view]["target"] = json!(34962);
}
fn joints(root: &mut Value, data: &mut Vec<u8>, values: &[[u16; 4]]) -> usize {
    let start = data.len();
    let byte_len = values.len() * 8;
    data.resize(start + byte_len, 0);
    let dst = &mut data[start..];
    let mut off = 0;
    for v in values {
        for &x in v {
            dst[off..off + 2].copy_from_slice(&x.to_le_bytes());
            off += 2;
        }
    }
    let view = root["bufferViews"].as_array().unwrap().len();
    root["bufferViews"]
        .as_array_mut()
        .unwrap()
        .push(json!({"buffer":0,"byteOffset":start,"byteLength":byte_len,"target":34962}));
    let index = root["accessors"].as_array().unwrap().len();
    root["accessors"]
        .as_array_mut()
        .unwrap()
        .push(json!({"bufferView":view,"componentType":5123,"count":values.len(),"type":"VEC4"}));
    index
}
fn matrix(f: &DFrame) -> [f32; 16] {
    let r = f.rotation.map(|r| r.map(|x| x as f32));
    let t = f.translation.map(|x| x as f32);
    [
        r[0][0], r[1][0], r[2][0], 0., r[0][1], r[1][1], r[2][1], 0., r[0][2], r[1][2], r[2][2],
        0., t[0], t[1], t[2], 1.,
    ]
}
fn inverse_to_f64_cols(inverse: &[[f32; 16]]) -> Vec<[f64; 12]> {
    inverse
        .iter()
        .map(|m| {
            [
                f64::from(m[0]),
                f64::from(m[4]),
                f64::from(m[8]),
                f64::from(m[12]),
                f64::from(m[1]),
                f64::from(m[5]),
                f64::from(m[9]),
                f64::from(m[13]),
                f64::from(m[2]),
                f64::from(m[6]),
                f64::from(m[10]),
                f64::from(m[14]),
            ]
        })
        .collect()
}
fn audit_encoded_pose_fast(
    rest_positions: &[[f64; 3]],
    d: &Definition,
    pose: &Pose,
    posed: &[DFrame],
    inverse_f64: &[[f64; 12]],
    expected: &[[f32; 3]],
    feature: f64,
) -> Result<(), ModelError> {
    let has_active_morph = !pose.morph_weights.is_empty()
        && d.morph_targets
            .iter()
            .any(|t| pose.morph_weights.get(&t.name).copied().unwrap_or(0.) != 0.);
    let morphed_points;
    let points: &[[f64; 3]] = if has_active_morph {
        let mut pts = rest_positions.to_vec();
        for target in &d.morph_targets {
            let weight = f64::from(pose.morph_weights.get(&target.name).copied().unwrap_or(0.));
            if weight == 0.0 {
                continue;
            }
            for delta in &target.deltas {
                let dst = &mut pts[delta.vertex as usize];
                dst[0] += f64::from(delta.offset[0]) * weight;
                dst[1] += f64::from(delta.offset[1]) * weight;
                dst[2] += f64::from(delta.offset[2]) * weight;
            }
        }
        morphed_points = pts;
        &morphed_points
    } else {
        rest_positions
    };
    let tol = feature * 1e-3;
    for (i, &p) in points.iter().enumerate() {
        let mut actual = [0f64; 3];
        for influence in &d.weights[i] {
            let bone = influence.bone as usize;
            let e = &inverse_f64[bone];
            let local = [
                e[0] * p[0] + e[1] * p[1] + e[2] * p[2] + e[3],
                e[4] * p[0] + e[5] * p[1] + e[6] * p[2] + e[7],
                e[8] * p[0] + e[9] * p[1] + e[10] * p[2] + e[11],
            ];
            let transformed = posed[bone].point(local);
            let w = f64::from(influence.weight);
            actual[0] += w * transformed[0];
            actual[1] += w * transformed[1];
            actual[2] += w * transformed[2];
        }
        if actual
            .iter()
            .zip(expected[i])
            .any(|(a, b)| !a.is_finite() || (*a - f64::from(b)).abs() > tol)
        {
            return Err(unsupported(
                "encoded f32 inverse bind/skin payload exceeds minimum-rest-edge-relative GLB pose parity bound 1e-3",
            ));
        }
    }
    Ok(())
}
fn is_rest_pose(d: &Definition, pose: &Pose) -> bool {
    if pose.morph_weights.values().any(|&w| w != 0.0) {
        return false;
    }
    pose.local_transforms.iter().zip(&d.bones).all(|(f, b)| {
        f.translation.map(f32::to_bits) == b.rest_local.translation.map(f32::to_bits)
            && f.rotation.map(|r| r.map(f32::to_bits))
                == b.rest_local.rotation.map(|r| r.map(f32::to_bits))
    })
}
enum ExportTask {
    ClipPose(usize),
    MorphPose(usize),
}
enum ClipCheckOutcome {
    Valid,
    InvalidGeometry,
    Err(ModelError),
}
enum TaskOutput {
    Clip(usize, ClipCheckOutcome),
    Morph(usize, Result<Vec<[[f32; 3]; 3]>, ModelError>),
}
/// Real glTF skin, sparse-authored morphs exported as dense seam-split targets,
/// inverse binds and STEP joint/morph animation. Global export pivot must be zero.
/// Rejects invalid key poses; validation describes keys, not interpolation paths.
pub fn glb(
    source: &PolyMesh,
    revision: u64,
    d: &Definition,
    options: &game::export::Options,
) -> Result<Vec<u8>, ModelError> {
    glb_with_textures(
        source,
        revision,
        d,
        options,
        &game::export::EmbeddedTextures::new(),
    )
}
/// Same as [`glb`], embedding explicit validated PNG assets directly into the
/// GLB binary buffer chunk (`bufferView` + `image/png`) instead of external URIs.
/// An empty `textures` map preserves the external-URI behavior of [`glb`].
pub fn glb_with_textures(
    source: &PolyMesh,
    revision: u64,
    d: &Definition,
    options: &game::export::Options,
    textures: &game::export::EmbeddedTextures,
) -> Result<Vec<u8>, ModelError> {
    spatial::with_intersection_audit_reuse(|| {
        glb_with_textures_inner(source, revision, d, options, textures)
    })
}
fn glb_with_textures_inner(
    source: &PolyMesh,
    revision: u64,
    d: &Definition,
    options: &game::export::Options,
    textures: &game::export::EmbeddedTextures,
) -> Result<Vec<u8>, ModelError> {
    let (computed_binding, triangulation) = validate_and_triangulate(source, revision, d)?;
    if options.pivot != [0.; 3] {
        return Err(invalid(
            "character export requires zero pivot; bind the cage in its intended local space",
        ));
    }

    let mut all_clip_poses: Vec<&Pose> = Vec::new();
    let mut clip_key_meta: Vec<(usize, usize)> = Vec::new();
    for (ci, c) in d.clips.iter().enumerate() {
        for (ki, k) in c.keys.iter().enumerate() {
            all_clip_poses.push(&k.pose);
            clip_key_meta.push((ci, ki));
        }
    }
    let (unique_clip_poses, clip_mapping) = deduplicate_poses(&all_clip_poses);

    let threads = spatial::cached_parallelism();
    let (ctx, inverse, morph_budget_ok, morph_poses_len, all_outputs, base_glb_parts_result) =
        if threads <= 1 {
            let ctx = DeformContext::from_validated(source, computed_binding, triangulation, d)?;
            let feature = ctx.minimum_edge();
            let inverse: Vec<[f32; 16]> = ctx.rest_worlds_inv().iter().map(matrix).collect();
            let inverse_f64 = inverse_to_f64_cols(&inverse);
            let rest_pose = Pose::default();
            let (rest_positions, rest_posed) = ctx.deform_positions_only(d, &rest_pose)?;
            audit_encoded_pose_fast(
                ctx.rest_positions_f64(),
                d,
                &rest_pose,
                &rest_posed,
                &inverse_f64,
                &rest_positions,
                feature,
            )?;
            let rest_matches_source = rest_positions
                .iter()
                .zip(&ctx.triangulation().mesh.positions)
                .all(|(a, b)| a.map(f32::to_bits) == b.map(f32::to_bits));

            let morph_budget_ok = ctx
                .triangulation()
                .mesh
                .triangles
                .len()
                .checked_mul(3)
                .and_then(|v| v.checked_mul(d.morph_targets.len()))
                .is_some_and(|n| n <= 8_000_000);
            let morph_poses: Vec<Pose> = if morph_budget_ok {
                d.morph_targets
                    .iter()
                    .map(|target| Pose {
                        morph_weights: BTreeMap::from([(target.name.clone(), 1.)]),
                        ..Pose::default()
                    })
                    .collect()
            } else {
                Vec::new()
            };

            let mut tasks = Vec::with_capacity(unique_clip_poses.len() + morph_poses.len());
            if morph_budget_ok && !d.morph_targets.is_empty() {
                for m in 0..morph_poses.len() {
                    tasks.push(ExportTask::MorphPose(m));
                }
            }
            for u in 0..unique_clip_poses.len() {
                tasks.push(ExportTask::ClipPose(u));
            }

            let mut snapshot = None;
            let outputs: Vec<TaskOutput> = tasks
            .iter()
            .map(|task| match *task {
                ExportTask::ClipPose(u) => {
                    let pose = unique_clip_poses[u];
                    if rest_matches_source && is_rest_pose(d, pose) {
                        return TaskOutput::Clip(u, ClipCheckOutcome::Valid);
                    }
                    let scratch = snapshot.get_or_insert_with(|| ctx.clone_snapshot_template());
                    let outcome = match ctx.evaluate_pose_core_with_scratch(d, pose, false, scratch)
                    {
                        Err(e) => ClipCheckOutcome::Err(e),
                        Ok((positions, _, report, posed)) => {
                            if !report.geometry_valid {
                                ClipCheckOutcome::InvalidGeometry
                            } else {
                                match audit_encoded_pose_fast(
                                    ctx.rest_positions_f64(),
                                    d,
                                    pose,
                                    &posed,
                                    &inverse_f64,
                                    &positions,
                                    feature,
                                ) {
                                    Ok(()) => ClipCheckOutcome::Valid,
                                    Err(e) => ClipCheckOutcome::Err(e),
                                }
                            }
                        }
                    };
                    TaskOutput::Clip(u, outcome)
                }
                ExportTask::MorphPose(m) => {
                    let pose = &morph_poses[m];
                    let scratch = snapshot.get_or_insert_with(|| ctx.clone_snapshot_template());
                    let res = match ctx.evaluate_pose_core_with_scratch(d, pose, true, scratch) {
                        Err(e) => Err(e),
                        Ok((positions, normals, report, posed)) => {
                            if !report.geometry_valid {
                                Err(invalid(
                                    "character export requires each unit morph target to be valid",
                                ))
                            } else {
                                match audit_encoded_pose_fast(
                                    ctx.rest_positions_f64(),
                                    d,
                                    pose,
                                    &posed,
                                    &inverse_f64,
                                    &positions,
                                    feature,
                                ) {
                                    Ok(()) => Ok(normals),
                                    Err(e) => Err(e),
                                }
                            }
                        }
                    };
                    TaskOutput::Morph(m, res)
                }
            })
            .collect();
            let base_glb =
                game::export::glb_parts_validated_with_textures(source, options, textures, "asset");
            (
                ctx,
                inverse,
                morph_budget_ok,
                morph_poses.len(),
                vec![outputs],
                base_glb,
            )
        } else {
            std::thread::scope(|scope| {
                // Overlap base GLB generation (normals + MikkTSpace + PNG validation)
                // immediately with DeformContext construction and parallel pose audits.
                let base_glb_handle = scope.spawn(|| {
                    game::export::glb_parts_validated_with_textures(
                        source, options, textures, "asset",
                    )
                });

                let ctx =
                    DeformContext::from_validated(source, computed_binding, triangulation, d)?;
                let feature = ctx.minimum_edge();
                let inverse: Vec<[f32; 16]> = ctx.rest_worlds_inv().iter().map(matrix).collect();
                let inverse_f64 = inverse_to_f64_cols(&inverse);
                let rest_pose = Pose::default();
                let (rest_positions, rest_posed) = ctx.deform_positions_only(d, &rest_pose)?;
                audit_encoded_pose_fast(
                    ctx.rest_positions_f64(),
                    d,
                    &rest_pose,
                    &rest_posed,
                    &inverse_f64,
                    &rest_positions,
                    feature,
                )?;
                let rest_matches_source = rest_positions
                    .iter()
                    .zip(&ctx.triangulation().mesh.positions)
                    .all(|(a, b)| a.map(f32::to_bits) == b.map(f32::to_bits));

                let morph_budget_ok = ctx
                    .triangulation()
                    .mesh
                    .triangles
                    .len()
                    .checked_mul(3)
                    .and_then(|v| v.checked_mul(d.morph_targets.len()))
                    .is_some_and(|n| n <= 8_000_000);
                let morph_poses: Vec<Pose> = if morph_budget_ok {
                    d.morph_targets
                        .iter()
                        .map(|target| Pose {
                            morph_weights: BTreeMap::from([(target.name.clone(), 1.)]),
                            ..Pose::default()
                        })
                        .collect()
                } else {
                    Vec::new()
                };

                let mut tasks = Vec::with_capacity(unique_clip_poses.len() + morph_poses.len());
                if morph_budget_ok && !d.morph_targets.is_empty() {
                    for m in 0..morph_poses.len() {
                        tasks.push(ExportTask::MorphPose(m));
                    }
                }
                for u in 0..unique_clip_poses.len() {
                    tasks.push(ExportTask::ClipPose(u));
                }

                let run_task = |task: &ExportTask, snapshot: &mut Option<PolyMesh>| -> TaskOutput {
                    match *task {
                        ExportTask::ClipPose(u) => {
                            let pose = unique_clip_poses[u];
                            if rest_matches_source && is_rest_pose(d, pose) {
                                return TaskOutput::Clip(u, ClipCheckOutcome::Valid);
                            }
                            let scratch =
                                snapshot.get_or_insert_with(|| ctx.clone_snapshot_template());
                            let outcome = match ctx
                                .evaluate_pose_core_with_scratch(d, pose, false, scratch)
                            {
                                Err(e) => ClipCheckOutcome::Err(e),
                                Ok((positions, _, report, posed)) => {
                                    if !report.geometry_valid {
                                        ClipCheckOutcome::InvalidGeometry
                                    } else {
                                        match audit_encoded_pose_fast(
                                            ctx.rest_positions_f64(),
                                            d,
                                            pose,
                                            &posed,
                                            &inverse_f64,
                                            &positions,
                                            feature,
                                        ) {
                                            Ok(()) => ClipCheckOutcome::Valid,
                                            Err(e) => ClipCheckOutcome::Err(e),
                                        }
                                    }
                                }
                            };
                            TaskOutput::Clip(u, outcome)
                        }
                        ExportTask::MorphPose(m) => {
                            let pose = &morph_poses[m];
                            let scratch =
                                snapshot.get_or_insert_with(|| ctx.clone_snapshot_template());
                            let res = match ctx
                                .evaluate_pose_core_with_scratch(d, pose, true, scratch)
                            {
                                Err(e) => Err(e),
                                Ok((positions, normals, report, posed)) => {
                                    if !report.geometry_valid {
                                        Err(invalid(
                                            "character export requires each unit morph target to be valid",
                                        ))
                                    } else {
                                        match audit_encoded_pose_fast(
                                            ctx.rest_positions_f64(),
                                            d,
                                            pose,
                                            &posed,
                                            &inverse_f64,
                                            &positions,
                                            feature,
                                        ) {
                                            Ok(()) => Ok(normals),
                                            Err(e) => Err(e),
                                        }
                                    }
                                }
                            };
                            TaskOutput::Morph(m, res)
                        }
                    }
                };

                let worker_count = threads.saturating_sub(1).min(tasks.len());
                let all_outputs = if worker_count == 0 {
                    let mut snapshot = None;
                    let outputs: Vec<TaskOutput> =
                        tasks.iter().map(|t| run_task(t, &mut snapshot)).collect();
                    vec![outputs]
                } else {
                    let next_task = std::sync::atomic::AtomicUsize::new(0);
                    std::thread::scope(|inner| {
                        let next_ref = &next_task;
                        let tasks_ref = &tasks;
                        let run_ref = &run_task;
                        let mut handles = Vec::with_capacity(worker_count);
                        for _ in 0..worker_count {
                            handles.push(inner.spawn(move || {
                                let mut local = Vec::new();
                                let mut snapshot = None;
                                loop {
                                    let idx =
                                        next_ref.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                                    if idx >= tasks_ref.len() {
                                        break;
                                    }
                                    local.push(run_ref(&tasks_ref[idx], &mut snapshot));
                                }
                                local
                            }));
                        }
                        let mut main_local = Vec::new();
                        let mut snapshot = None;
                        loop {
                            let idx = next_ref.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            if idx >= tasks_ref.len() {
                                break;
                            }
                            main_local.push(run_ref(&tasks_ref[idx], &mut snapshot));
                        }
                        let mut outputs = Vec::with_capacity(worker_count + 1);
                        outputs.push(main_local);
                        for h in handles {
                            outputs.push(h.join().expect("character export worker panicked"));
                        }
                        outputs
                    })
                };

                let base_glb = base_glb_handle
                    .join()
                    .expect("character base GLB worker panicked");
                Ok::<_, ModelError>((
                    ctx,
                    inverse,
                    morph_budget_ok,
                    morph_poses.len(),
                    all_outputs,
                    base_glb,
                ))
            })?
        };

    let mut clip_outcomes: Vec<Option<ClipCheckOutcome>> =
        (0..unique_clip_poses.len()).map(|_| None).collect();
    type MorphOutcome = Option<Result<Vec<[[f32; 3]; 3]>, ModelError>>;
    let mut morph_outcomes: Vec<MorphOutcome> = (0..morph_poses_len).map(|_| None).collect();
    for chunk in all_outputs {
        for out in chunk {
            match out {
                TaskOutput::Clip(u, outcome) => clip_outcomes[u] = Some(outcome),
                TaskOutput::Morph(m, res) => morph_outcomes[m] = Some(res),
            }
        }
    }

    for (idx, &(ci, ki)) in clip_key_meta.iter().enumerate() {
        let u = clip_mapping[idx];
        match clip_outcomes[u].as_ref().expect("missing clip outcome") {
            ClipCheckOutcome::Valid => {}
            ClipCheckOutcome::InvalidGeometry => {
                let c = &d.clips[ci];
                let k = &c.keys[ki];
                return Err(invalid(format!(
                    "character clip {} contains invalid key pose at {}",
                    c.name, k.time
                )));
            }
            ClipCheckOutcome::Err(_) => {
                if let Some(ClipCheckOutcome::Err(e)) = clip_outcomes[u].take() {
                    return Err(e);
                }
            }
        }
    }
    if !morph_budget_ok {
        return Err(unsupported(
            "character dense exported morph corner budget 8000000",
        ));
    }
    let mut morph_normals = Vec::with_capacity(d.morph_targets.len());
    for slot in morph_outcomes {
        morph_normals.push(slot.expect("missing morph outcome")?);
    }

    let (mut root, mut data, base_normals) = base_glb_parts_result?;
    let mut groups = BTreeMap::<u32, Vec<([u32; 3], usize)>>::new();
    let mut cached_face: Option<(FaceId, u32)> = None;
    for (ti, (&face_id, &tri)) in ctx
        .triangulation()
        .triangle_faces
        .iter()
        .zip(&ctx.triangulation().mesh.triangles)
        .enumerate()
    {
        let material = match cached_face {
            Some((cid, mat)) if cid == face_id => mat,
            _ => {
                let mat = source.faces[&face_id].material;
                cached_face = Some((face_id, mat));
                mat
            }
        };
        groups.entry(material).or_default().push((tri, ti));
    }
    let v_count = d.weights.len();
    let packed_skin: Vec<([u16; 4], [f32; 4])> = d
        .weights
        .iter()
        .map(|influences| {
            let mut j = [0u16; 4];
            let mut w = [0.0f32; 4];
            for (k, influence) in influences.iter().enumerate() {
                j[k] = influence.bone as u16;
                w[k] = influence.weight;
            }
            (j, w)
        })
        .collect();
    let morph_dense_offsets: Vec<Vec<[f32; 3]>> = d
        .morph_targets
        .iter()
        .map(|morph| {
            let mut offsets = vec![[0.0f32; 3]; v_count];
            for delta in &morph.deltas {
                offsets[delta.vertex as usize] = delta.offset;
            }
            offsets
        })
        .collect();
    let mut js_buf = Vec::new();
    let mut ws_buf = Vec::new();
    let mut pos_buf = Vec::new();
    let mut norm_buf = Vec::new();
    let total_corners = ctx.triangulation().mesh.triangles.len() * 3;
    let total_clip_keys: usize = d.clips.iter().map(|c| c.keys.len()).sum();
    let anim_bytes = total_clip_keys * (4 + d.bones.len() * 28 + d.morph_targets.len() * 4);
    let extra_bytes =
        total_corners * (8 + 16 + d.morph_targets.len() * 24) + inverse.len() * 64 + anim_bytes;
    data.reserve(extra_bytes);
    for (primitive, tris) in groups.into_values().enumerate() {
        let corner_count = tris.len() * 3;
        js_buf.clear();
        ws_buf.clear();
        js_buf.reserve(corner_count);
        ws_buf.reserve(corner_count);
        for &(tri, _) in &tris {
            for &v in &tri {
                let (j, w) = packed_skin[v as usize];
                js_buf.push(j);
                ws_buf.push(w);
            }
        }
        let ja = joints(&mut root, &mut data, &js_buf);
        let wa = floats_fixed(&mut root, &mut data, &ws_buf, "VEC4", false);
        vertex_buffer(&mut root, wa);
        root["meshes"][0]["primitives"][primitive]["attributes"]["JOINTS_0"] = json!(ja);
        root["meshes"][0]["primitives"][primitive]["attributes"]["WEIGHTS_0"] = json!(wa);
        let mut targets = Vec::with_capacity(d.morph_targets.len());
        for (mi, offsets) in morph_dense_offsets.iter().enumerate() {
            pos_buf.clear();
            norm_buf.clear();
            pos_buf.reserve(corner_count);
            norm_buf.reserve(corner_count);
            let m_normals = &morph_normals[mi];
            for &(tri, ti) in &tris {
                let mn_tri = m_normals[ti];
                let bn_tri = base_normals[ti];
                for c in 0..3 {
                    pos_buf.push(offsets[tri[c] as usize]);
                    let mn = mn_tri[c];
                    let bn = bn_tri[c];
                    norm_buf.push([mn[0] - bn[0], mn[1] - bn[1], mn[2] - bn[2]]);
                }
            }
            let pa = floats_fixed(&mut root, &mut data, &pos_buf, "VEC3", true);
            let na = floats_fixed(&mut root, &mut data, &norm_buf, "VEC3", false);
            vertex_buffer(&mut root, pa);
            vertex_buffer(&mut root, na);
            targets.push(json!({"POSITION":pa,"NORMAL":na}));
        }
        if !targets.is_empty() {
            root["meshes"][0]["primitives"][primitive]["targets"] = json!(targets);
        }
    }
    if !d.morph_targets.is_empty() {
        root["meshes"][0]["weights"] = json!(vec![0.; d.morph_targets.len()]);
        root["meshes"][0]["extras"]["targetNames"] =
            json!(d.morph_targets.iter().map(|m| &m.name).collect::<Vec<_>>());
    }
    let inverse_accessor = floats_fixed(&mut root, &mut data, &inverse, "MAT4", false);
    let mut nodes = vec![
        json!({"name":"character","rotation":[-std::f64::consts::FRAC_1_SQRT_2,0.,0.,std::f64::consts::FRAC_1_SQRT_2],"children":[]}),
        json!({"name":"skin","mesh":0,"skin":0}),
    ];
    for b in &d.bones {
        nodes.push(json!({"name":b.name,"translation":b.rest_local.translation,"rotation":quaternion(&b.rest_local),"children":[]}));
    }
    for (i, b) in d.bones.iter().enumerate() {
        let parent = b.parent.map_or(0, |p| p as usize + 2);
        nodes[parent]["children"]
            .as_array_mut()
            .unwrap()
            .push(json!(i + 2));
    }
    for node in &mut nodes {
        if node["children"].as_array().is_some_and(Vec::is_empty) {
            node.as_object_mut().unwrap().remove("children");
        }
    }
    root["nodes"] = json!(nodes);
    root["scenes"][0]["nodes"] = json!([0, 1]);
    root["skins"] = json!([{"joints":(2..d.bones.len()+2).collect::<Vec<_>>(),"inverseBindMatrices":inverse_accessor,"name":"character_skin"}]);
    let mut animations = Vec::with_capacity(d.clips.len());
    for clip in &d.clips {
        let times: Vec<[f32; 1]> = clip.keys.iter().map(|k| [k.time]).collect();
        let input = floats_fixed(&mut root, &mut data, &times, "SCALAR", true);
        let mut samplers =
            Vec::with_capacity(d.bones.len() * 2 + usize::from(!d.morph_targets.is_empty()));
        let mut channels =
            Vec::with_capacity(d.bones.len() * 2 + usize::from(!d.morph_targets.is_empty()));
        for (i, b) in d.bones.iter().enumerate() {
            let translations: Vec<[f32; 3]> = clip
                .keys
                .iter()
                .map(|k| {
                    k.pose
                        .local_transforms
                        .get(i)
                        .unwrap_or(&b.rest_local)
                        .translation
                })
                .collect();
            let t_output = floats_fixed(&mut root, &mut data, &translations, "VEC3", false);
            let t_sampler = samplers.len();
            samplers.push(json!({"input":input,"output":t_output,"interpolation":"STEP"}));
            channels.push(json!({"sampler":t_sampler,"target":{"node":i+2,"path":"translation"}}));

            let rotations: Vec<[f32; 4]> = clip
                .keys
                .iter()
                .map(|k| quaternion(k.pose.local_transforms.get(i).unwrap_or(&b.rest_local)))
                .collect();
            let r_output = floats_fixed(&mut root, &mut data, &rotations, "VEC4", false);
            let r_sampler = samplers.len();
            samplers.push(json!({"input":input,"output":r_output,"interpolation":"STEP"}));
            channels.push(json!({"sampler":r_sampler,"target":{"node":i+2,"path":"rotation"}}));
        }
        if !d.morph_targets.is_empty() {
            let values: Vec<[f32; 1]> = clip
                .keys
                .iter()
                .flat_map(|k| {
                    d.morph_targets
                        .iter()
                        .map(|m| [k.pose.morph_weights.get(&m.name).copied().unwrap_or(0.)])
                })
                .collect();
            let output = floats_fixed(&mut root, &mut data, &values, "SCALAR", false);
            let sampler = samplers.len();
            samplers.push(json!({"input":input,"output":output,"interpolation":"STEP"}));
            channels.push(json!({"sampler":sampler,"target":{"node":1,"path":"weights"}}));
        }
        animations.push(json!({"name":clip.name,"samplers":samplers,"channels":channels}));
    }
    if !animations.is_empty() {
        root["animations"] = json!(animations);
    }
    root["meshes"][0]["extras"]["geometryCharacterBinding"] = json!(d.binding);
    root["buffers"][0]["byteLength"] = json!(data.len());
    let mut encoded = serde_json::to_vec(&root).map_err(|e| invalid(e.to_string()))?;
    while encoded.len() % 4 != 0 {
        encoded.push(b' ');
    }
    while data.len() % 4 != 0 {
        data.push(0);
    }
    let size = u32::try_from(28 + encoded.len() + data.len())
        .map_err(|_| unsupported("character GLB exceeds u32 size"))?;
    let mut out = Vec::with_capacity(size as usize);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&(encoded.len() as u32).to_le_bytes());
    out.extend_from_slice(&0x4e4f534au32.to_le_bytes());
    out.extend_from_slice(&encoded);
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&0x004e4942u32.to_le_bytes());
    out.extend_from_slice(&data);
    Ok(out)
}
