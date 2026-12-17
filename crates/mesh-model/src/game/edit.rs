use super::*;
fn bounded(x: f32) -> Result<(), ModelError> {
    if !x.is_finite() || !(0.0..=1.0).contains(&x) {
        Err(invalid("strength must be finite in 0..1"))
    } else {
        Ok(())
    }
}
fn complete(m: &PolyMesh, fs: &[FaceId], vs: &BTreeSet<VertexId>) -> Result<(), ModelError> {
    if m.faces
        .iter()
        .any(|(id, f)| !fs.contains(id) && f.vertices.iter().any(|v| vs.contains(v)))
    {
        Err(unsupported(
            "operation requires complete selected components",
        ))
    } else {
        Ok(())
    }
}
pub(super) fn boundary_loops(
    m: &PolyMesh,
    fs: &[FaceId],
) -> Result<Vec<Vec<VertexId>>, ModelError> {
    let count = counts(m)?;
    let mut next = BTreeMap::new();
    for id in fs {
        let f = &m.faces[id];
        for (i, j) in f.boundary_corner_pairs()? {
            let (a, b) = (f.vertices[i], f.vertices[j]);
            if count[&key([a, b])] == 1 && next.insert(a, b).is_some() {
                return Err(unsupported("branched boundary"));
            }
        }
    }
    let mut loops = vec![];
    while let Some((&start, _)) = next.first_key_value() {
        let mut ring = vec![];
        let mut cur = start;
        loop {
            ring.push(cur);
            cur = next
                .remove(&cur)
                .ok_or_else(|| unsupported("open boundary chain"))?;
            if cur == start {
                break;
            }
            if ring.len() > 512 {
                return Err(unsupported("boundary budget 512"));
            }
        }
        if ring.len() < 3 {
            return Err(invalid("short boundary"));
        }
        loops.push(ring);
    }
    Ok(loops)
}
pub(super) fn move_vertices(
    m: &mut PolyMesh,
    vs: &BTreeSet<VertexId>,
    mut f: impl FnMut(VertexId, [f32; 3]) -> Result<[f32; 3], ModelError>,
) -> Result<(), ModelError> {
    for &v in vs {
        let p = f(v, m.vertices[&v])?;
        if p.iter().any(|x| !x.is_finite()) {
            return Err(invalid("nonfinite deformation"));
        }
        m.vertices.insert(v, p);
    }
    for face in m.faces.values_mut() {
        if face.vertices.len() == 4
            && face.hole_starts.is_empty()
            && face.vertices.iter().any(|v| vs.contains(v))
        {
            face.quad_diagonal.get_or_insert(QuadDiagonal::ZeroTwo);
        }
    }
    Ok(())
}
fn weld(m: &mut PolyMesh, vs: &BTreeSet<VertexId>, tolerance: f32) -> Result<(), ModelError> {
    weld_partition(m, vs, tolerance, None)
}
fn weld_partition(
    m: &mut PolyMesh,
    vs: &BTreeSet<VertexId>,
    tolerance: f32,
    source_partition: Option<&BTreeSet<VertexId>>,
) -> Result<(), ModelError> {
    if !tolerance.is_finite() || tolerance < 0. || vs.len() > 4096 {
        return Err(invalid(
            "weld needs nonnegative finite tolerance and <=4096 vertices",
        ));
    }
    let count = counts(m)?;
    let boundary = m
        .edges
        .values()
        .filter(|e| count[&key(e.vertices)] == 1)
        .flat_map(|e| e.vertices)
        .collect::<BTreeSet<_>>();
    let mut remap = BTreeMap::new();
    let mut reps = vec![];
    for &v in vs {
        let found = reps.iter().copied().find(|r| {
            if source_partition.is_some_and(|s| s.contains(&v) == s.contains(r)) {
                return false;
            }
            let d = sub(m.vertices[&v], m.vertices[r]);
            dot(d, d) <= f64::from(tolerance).powi(2)
        });
        if let Some(r) = found {
            if !boundary.contains(&v) || !boundary.contains(&r) {
                return Err(unsupported("weld only joins boundary vertices"));
            }
            remap.insert(v, r);
        } else {
            reps.push(v);
        }
    }
    for face in m.faces.values_mut() {
        for v in &mut face.vertices {
            if let Some(&r) = remap.get(v) {
                *v = r;
            }
        }
        if face.vertices.iter().collect::<BTreeSet<_>>().len() != face.vertices.len() {
            return Err(unsupported(
                "weld would collapse a face; use simplification instead",
            ));
        }
    }
    let mut policies = BTreeMap::<_, (bool, f32)>::new();
    for e in m.edges.values() {
        let pair = key(e.vertices.map(|v| *remap.get(&v).unwrap_or(&v)));
        let p = policies.entry(pair).or_default();
        p.0 |= e.seam;
        p.1 = p.1.max(e.crease);
    }
    prune(m);
    rebuild_edges(m)?;
    for e in m.edges.values_mut() {
        if let Some(&(s, c)) = policies.get(&key(e.vertices)) {
            e.seam = s;
            e.crease = c;
        }
    }
    Ok(())
}
pub(super) fn apply(
    m: &mut PolyMesh,
    fs: &[FaceId],
    edit: &Edit,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<BTreeMap<String, Vec<FaceId>>, ModelError> {
    let vs = vertices(m, fs)?;
    let mut roles = BTreeMap::from([("faces".into(), fs.to_vec())]);
    match edit {
        Edit::ConformalUv { channel, pins } => {
            uv_authoring::conformal(m, fs, *channel, pins)?;
        }
        Edit::StitchUv {
            channel,
            face_index,
            corner,
        } => uv_authoring::stitch(m, fs, *channel, *face_index, *corner)?,
        Edit::PackUvDensity {
            channel,
            pixels_per_unit,
            texture_size,
            padding_pixels,
        } => uv_authoring::pack_density(
            m,
            fs,
            *channel,
            *pixels_per_unit,
            *texture_size,
            *padding_pixels,
        )?,
        Edit::DuplicateRegion { offset, cap } => {
            return region_edit::relocate(m, fs, *offset, false, *cap, provenance);
        }
        Edit::SeparateRegion { offset, cap } => {
            return region_edit::relocate(m, fs, *offset, true, *cap, provenance);
        }
        Edit::CutRegion { origin, normal } => {
            return region_edit::cut(m, fs, *origin, *normal, provenance);
        }
        Edit::ConnectCorners { first, second } => {
            return region_edit::connect(m, fs, *first, *second, provenance);
        }
        Edit::UnwrapDisk { channel, padding } => curved_uv::unwrap(m, fs, *channel, *padding)?,
        Edit::UnwrapCharts { padding, channel } => uv::unwrap_charts(m, fs, *padding, *channel)?,
        Edit::UnfoldUvStrip {
            channel,
            texture_size,
            pixels_per_unit,
            start_edge,
            anchor,
            seam_edge,
            rows,
            seam_path,
        } => uv_strip::unfold_strip(
            m,
            fs,
            *channel,
            *texture_size,
            *pixels_per_unit,
            *start_edge,
            *anchor,
            *seam_edge,
            *rows,
            seam_path,
        )?,
        Edit::StraightenPlanarUv {
            channel,
            texture_size,
            pixels_per_unit,
            direction_edge,
            anchor,
        } => uv::straighten_planar(
            m,
            fs,
            *channel,
            *texture_size,
            *pixels_per_unit,
            *direction_edge,
            *anchor,
        )?,
        Edit::TexelDensity {
            channel,
            pixels_per_unit,
            texture_size,
        } => uv::texel_density(m, fs, *channel, *pixels_per_unit, *texture_size)?,
        Edit::Weld { tolerance } => weld(m, &vs, *tolerance)?,
        Edit::MirrorWeld {
            origin,
            normal: n,
            tolerance,
        } => {
            complete(m, fs, &vs)?;
            if !m.game_attributes.is_empty() {
                return Err(unsupported("mirror before authoring colors/UV1"));
            }
            if !tolerance.is_finite() || *tolerance < 0. || origin.iter().any(|x| !x.is_finite()) {
                return Err(invalid("invalid mirror plane/tolerance"));
            }
            let n = unit(n.map(f64::from))?;
            let mut map = BTreeMap::new();
            let count = counts(m)?;
            let border = m
                .edges
                .values()
                .filter(|e| count[&key(e.vertices)] == 1)
                .flat_map(|e| e.vertices)
                .collect::<BTreeSet<_>>();
            let mut side = 0.;
            for &v in &vs {
                let p = m.vertices[&v];
                let d = dot(sub(p, *origin), n);
                if d.abs() <= *tolerance as f64 {
                    if !border.contains(&v) {
                        return Err(unsupported("mirror centerline must be a surface boundary"));
                    }
                    m.vertices
                        .insert(v, std::array::from_fn(|k| (p[k] as f64 - d * n[k]) as f32));
                    map.insert(v, v);
                } else {
                    if side != 0. && d * side < 0. {
                        return Err(unsupported("mirror input crosses plane"));
                    }
                    side = d;
                    map.insert(
                        v,
                        add_vertex(
                            m,
                            std::array::from_fn(|k| (p[k] as f64 - 2. * d * n[k]) as f32),
                        )?,
                    );
                }
            }
            if side == 0. {
                return Err(invalid("surface lies entirely on mirror plane"));
            }
            let mut mirrored = vec![];
            for id in fs {
                let mut f = m.faces[id].clone();
                f.vertices = f.vertices.iter().rev().map(|v| map[v]).collect();
                f.corner_uvs.reverse();
                if f.quad_diagonal.is_some() {
                    f.quad_diagonal = Some(match f.quad_diagonal.unwrap() {
                        QuadDiagonal::ZeroTwo => QuadDiagonal::OneThree,
                        QuadDiagonal::OneThree => QuadDiagonal::ZeroTwo,
                    });
                }
                if !f.hole_starts.is_empty() {
                    return Err(unsupported("mirror-weld currently requires unholed faces"));
                }
                let id = FaceId(alloc(m)?);
                m.faces.insert(id, f);
                mirrored.push(id);
            }
            let old = m.edges.values().cloned().collect::<Vec<_>>();
            rebuild_edges(m)?;
            for e in old {
                if e.vertices.iter().all(|v| vs.contains(v)) {
                    let pair = key(e.vertices.map(|v| map[&v]));
                    if let Some(new) = m.edges.values_mut().find(|e| key(e.vertices) == pair) {
                        new.seam = e.seam;
                        new.crease = e.crease;
                    }
                }
            }
            roles.insert("mirrored".into(), mirrored.clone());
            roles.get_mut("faces").unwrap().extend(mirrored);
        }
        Edit::FillBoundaries { material } => {
            complete(m, fs, &vs)?;
            let loops = boundary_loops(m, fs)?;
            if loops.is_empty() {
                return Err(invalid("no boundary to fill"));
            }
            let mut caps = vec![];
            for mut ring in loops {
                if ring.len() > 64 {
                    return Err(unsupported("fill boundary cap budget 64"));
                }
                ring.reverse();
                let f = add_face(m, ring.clone(), vec![[0.; 2]; ring.len()], *material)?;
                let (uv, _) = face_projection(m, &m.faces[&f])?;
                m.faces.get_mut(&f).unwrap().corner_uvs = uv;
                caps.push(f);
            }
            roles.insert("caps".into(), caps);
        }
        Edit::Solidify {
            thickness,
            material,
        } => {
            complete(m, fs, &vs)?;
            let source = m.clone();
            if !thickness.is_finite() || *thickness <= 0. {
                return Err(invalid("positive finite thickness required"));
            }
            let loops = boundary_loops(m, fs)?;
            if loops.is_empty() {
                return Err(unsupported("solidify requires an open surface"));
            }
            if fs.iter().any(|f| !m.faces[f].hole_starts.is_empty()) {
                return Err(unsupported(
                    "solidify requires unholed faces; ring surfaces are supported",
                ));
            }
            let mut normals = BTreeMap::<VertexId, [f64; 3]>::new();
            for id in fs {
                let f = &m.faces[id];
                let n = normal(m, f)?;
                for &v in &f.vertices {
                    let sum = normals.entry(v).or_default();
                    for k in 0..3 {
                        sum[k] += n[k];
                    }
                }
            }
            let mut map = BTreeMap::new();
            for &v in &vs {
                let n = unit(normals[&v])?;
                let p = m.vertices[&v];
                map.insert(
                    v,
                    add_vertex(
                        m,
                        std::array::from_fn(|k| (p[k] as f64 - n[k] * *thickness as f64) as f32),
                    )?,
                );
            }
            let mut back = vec![];
            for id in fs {
                let mut f = m.faces[id].clone();
                f.vertices = f.vertices.iter().rev().map(|v| map[v]).collect();
                f.corner_uvs.reverse();
                if let Some(d) = f.quad_diagonal {
                    f.quad_diagonal = Some(match d {
                        QuadDiagonal::ZeroTwo => QuadDiagonal::OneThree,
                        QuadDiagonal::OneThree => QuadDiagonal::ZeroTwo,
                    });
                }
                let parent = *id;
                let id = FaceId(alloc(m)?);
                let n = f.vertices.len();
                m.faces.insert(id, f);
                crate::attribute_transfer::corners(
                    &source,
                    m,
                    parent,
                    id,
                    &(0..n).rev().map(|i| vec![(i, 1.)]).collect::<Vec<_>>(),
                );
                provenance.insert(id, vec![parent]);
                back.push(id);
            }
            let mut rim = vec![];
            for ring in loops {
                for i in 0..ring.len() {
                    let a = ring[i];
                    let b = ring[(i + 1) % ring.len()];
                    let f = add_face(
                        m,
                        vec![b, a, map[&a], map[&b]],
                        vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
                        *material,
                    )?;
                    m.faces.get_mut(&f).unwrap().quad_diagonal = Some(QuadDiagonal::ZeroTwo);
                    let (parent, i, j) = fs
                        .iter()
                        .find_map(|&parent| {
                            let face = &source.faces[&parent];
                            face.boundary_corner_pairs()
                                .ok()?
                                .into_iter()
                                .find_map(|(i, j)| {
                                    (face.vertices[i] == a && face.vertices[j] == b)
                                        .then_some((parent, i, j))
                                })
                        })
                        .ok_or_else(|| invalid("missing solidify boundary owner"))?;
                    crate::attribute_transfer::corners(
                        &source,
                        m,
                        parent,
                        f,
                        &[vec![(j, 1.)], vec![(i, 1.)], vec![(i, 1.)], vec![(j, 1.)]],
                    );
                    if source.game_attributes.uv1.contains_key(&parent) {
                        let delta = sub(source.vertices[&b], source.vertices[&a]);
                        let length = dot(delta, delta).sqrt() as f32;
                        m.game_attributes.uv1.insert(
                            f,
                            vec![
                                [0., 0.],
                                [length, 0.],
                                [length, *thickness],
                                [0., *thickness],
                            ],
                        );
                    }
                    provenance.insert(f, vec![parent]);
                    rim.push(f);
                }
            }
            let old = m.edges.values().cloned().collect::<Vec<_>>();
            rebuild_edges(m)?;
            for e in old {
                if e.vertices.iter().all(|v| vs.contains(v)) {
                    let pair = key(e.vertices.map(|v| map[&v]));
                    if let Some(back) = m.edges.values_mut().find(|e| key(e.vertices) == pair) {
                        back.seam = e.seam;
                        back.crease = e.crease;
                    }
                }
            }
            roles.insert("front".into(), fs.to_vec());
            roles.insert("back".into(), back.clone());
            roles.insert("rim".into(), rim.clone());
            roles
                .get_mut("faces")
                .unwrap()
                .extend(back.into_iter().chain(rim));
        }
        Edit::TransformFalloff {
            center,
            radius,
            matrix,
            offset,
        } => {
            if !radius.is_finite()
                || *radius <= 0.
                || center
                    .iter()
                    .chain(offset)
                    .chain(matrix.iter().flatten())
                    .any(|x| !x.is_finite())
            {
                return Err(invalid(
                    "finite transform and positive falloff radius required",
                ));
            }
            move_vertices(m, &vs, |_, p| {
                let d = sub(p, *center);
                let t = (1. - dot(d, d).sqrt() / *radius as f64).clamp(0., 1.);
                let w = t * t * (3. - 2. * t);
                Ok(std::array::from_fn(|k| {
                    let target = center[k] as f64
                        + offset[k] as f64
                        + (0..3).map(|j| matrix[k][j] as f64 * d[j]).sum::<f64>();
                    (p[k] as f64 + w * (target - p[k] as f64)) as f32
                }))
            })?;
        }
        Edit::Flatten {
            origin,
            normal: n,
            strength,
        } => {
            bounded(*strength)?;
            if origin.iter().any(|x| !x.is_finite()) {
                return Err(invalid("nonfinite plane"));
            }
            let n = unit(n.map(f64::from))?;
            move_vertices(m, &vs, |_, p| {
                let d = dot(sub(p, *origin), n) * *strength as f64;
                Ok(std::array::from_fn(|k| (p[k] as f64 - d * n[k]) as f32))
            })?;
        }
        Edit::Relax {
            iterations,
            strength,
            pin_boundary,
        } => {
            bounded(*strength)?;
            if !(1..=32).contains(iterations) {
                return Err(unsupported("relax iterations 1..32"));
            }
            let count = counts(m)?;
            let mut pins = BTreeSet::new();
            let mut neighbors = BTreeMap::<VertexId, BTreeSet<VertexId>>::new();
            for e in m.edges.values() {
                let [a, b] = e.vertices;
                neighbors.entry(a).or_default().insert(b);
                neighbors.entry(b).or_default().insert(a);
                if e.seam || e.crease > 0. || (*pin_boundary && count[&key(e.vertices)] == 1) {
                    pins.extend([a, b]);
                }
            }
            for _ in 0..*iterations {
                let old = m.vertices.clone();
                move_vertices(m, &vs, |v, p| {
                    if pins.contains(&v) {
                        return Ok(p);
                    }
                    let ns = &neighbors[&v];
                    Ok(std::array::from_fn(|k| {
                        let avg =
                            ns.iter().map(|n| old[n][k] as f64).sum::<f64>() / ns.len() as f64;
                        (p[k] as f64 + (avg - p[k] as f64) * *strength as f64) as f32
                    }))
                })?;
            }
        }
        Edit::Displace {
            amplitude,
            frequency,
            seed,
            direction,
        } => {
            if !amplitude.is_finite() || !frequency.is_finite() || *frequency <= 0. {
                return Err(invalid(
                    "finite displacement and positive frequency required",
                ));
            }
            let n = unit(direction.map(f64::from))?;
            move_vertices(m, &vs, |_, p| {
                let q = p.map(|x| x as f64 * *frequency as f64);
                if q.iter().any(|x| x.abs() > 1e8) {
                    return Err(unsupported("noise coordinate budget exceeded"));
                }
                let cell = q.map(|x| x.floor() as i64);
                let t = std::array::from_fn::<_, 3, _>(|k| {
                    let v = q[k] - cell[k] as f64;
                    v * v * (3. - 2. * v)
                });
                let mut noise = 0.;
                for z in 0..2 {
                    for y in 0..2 {
                        for x in 0..2 {
                            let d = [x, y, z];
                            let mut h = u64::from(*seed);
                            for k in 0..3 {
                                h ^= (cell[k] + d[k]) as u64;
                                h = h.wrapping_mul(0x9e3779b97f4a7c15);
                                h ^= h >> 29;
                            }
                            let value = (h >> 11) as f64 / ((1u64 << 53) - 1) as f64 * 2. - 1.;
                            let w = (0..3)
                                .map(|k| if d[k] == 0 { 1. - t[k] } else { t[k] })
                                .product::<f64>();
                            noise += value * w;
                        }
                    }
                }
                Ok(std::array::from_fn(|k| {
                    (p[k] as f64 + n[k] * noise * *amplitude as f64) as f32
                }))
            })?;
        }
        Edit::ProjectUv {
            projection,
            channel,
        } => uv::project(m, fs, projection, *channel)?,
        Edit::UnwrapPack { padding, channel } => uv::pack(m, fs, *padding, *channel, true)?,
        Edit::SmartUnwrapPack {
            angle_limit_deg,
            margin,
            texel_density,
            texture_size,
        } => {
            uv::smart_unwrap_and_pack(
                m,
                fs,
                &uv::SmartUvOptions {
                    angle_limit_deg: *angle_limit_deg,
                    margin: *margin,
                    texel_density: *texel_density,
                    texture_size: *texture_size,
                },
            )?;
        }
        Edit::PackUv { padding, channel } => uv::pack(m, fs, *padding, *channel, false)?,
        Edit::TrimUv { rect, channel } => uv::trim(m, fs, *rect, *channel)?,
        Edit::SetColors { rgba } => {
            if rgba
                .iter()
                .any(|x| !x.is_finite() || !(0.0..=1.).contains(x))
            {
                return Err(invalid("RGBA must be finite in 0..1"));
            }
            for &f in fs {
                m.game_attributes
                    .colors
                    .insert(f, vec![*rgba; m.faces[&f].vertices.len()]);
            }
        }
        Edit::SculptStroke {
            brush,
            stroke,
            radius,
            strength,
            delta,
            falloff,
            symmetry,
        } => {
            sculpt::sculpt_stroke(
                m,
                &vs,
                &sculpt::SculptStrokeParams {
                    brush: *brush,
                    stroke,
                    radius: *radius,
                    strength: *strength,
                    delta: *delta,
                    falloff: *falloff,
                    symmetry: *symmetry,
                },
            )?;
        }
        Edit::SculptNoise {
            noise_kind: kind,
            amplitude,
            frequency,
            octaves,
            lacunarity,
            gain,
            seed,
            symmetry,
            center,
            radius,
        } => {
            sculpt::sculpt_noise(
                m,
                &vs,
                &sculpt::SculptNoiseParams {
                    kind: *kind,
                    amplitude: *amplitude,
                    frequency: *frequency,
                    octaves: *octaves,
                    lacunarity: *lacunarity,
                    gain: *gain,
                    seed: *seed,
                    symmetry: *symmetry,
                    center: *center,
                    radius: *radius,
                },
            )?;
        }
        Edit::SubdivideLevels { levels } => {
            let source_snapshot = m.clone();
            crate::subdivision::apply_levels(&source_snapshot, m, fs, *levels)?;
            let generated: Vec<FaceId> = m
                .faces
                .keys()
                .copied()
                .filter(|id| !source_snapshot.faces.contains_key(id))
                .collect();
            roles.insert("faces".into(), generated.clone());
            roles.insert("quads".into(), generated);
        }
    }
    Ok(roles)
}
pub(super) fn bridge(
    m: &mut PolyMesh,
    a: &[VertexId],
    b: &[VertexId],
    material: u32,
) -> Result<Vec<FaceId>, ModelError> {
    if !m.game_attributes.is_empty() {
        return Err(unsupported("bridge before authoring colors/UV1"));
    }
    if !(3..=128).contains(&a.len())
        || !(3..=128).contains(&b.len())
        || a.iter().chain(b).collect::<BTreeSet<_>>().len() != a.len() + b.len()
    {
        return Err(invalid(
            "two disjoint unique loops of 3..128 vertices required",
        ));
    }
    let count = counts(m)?;
    for ring in [a, b] {
        for i in 0..ring.len() {
            if count.get(&key([ring[i], ring[(i + 1) % ring.len()]])) != Some(&1) {
                return Err(invalid("bridge loops must follow existing boundary edges"));
            }
        }
    }
    let mut i = 0;
    let mut j = 0;
    let mut out = vec![];
    while i < a.len() || j < b.len() {
        let ni = (i + 1) as f64 / a.len() as f64;
        let nj = (j + 1) as f64 / b.len() as f64;
        let vs = if i < a.len() && (j == b.len() || ni <= nj) {
            let v = vec![a[i % a.len()], a[(i + 1) % a.len()], b[j % b.len()]];
            i += 1;
            v
        } else {
            let v = vec![a[i % a.len()], b[(j + 1) % b.len()], b[j % b.len()]];
            j += 1;
            v
        };
        let uv = vs.iter().map(|_| [0.; 2]).collect();
        out.push(add_face(m, vs, uv, material)?);
    }
    Ok(out)
}

/// Append a separately valid mesh and weld boundaries in the same transaction,
/// so coincident join boundaries need not exist in a published invalid mesh.
pub(super) fn stitch(
    m: &mut PolyMesh,
    operand: &PolyMesh,
    tolerance: f32,
) -> Result<Vec<FaceId>, ModelError> {
    validate(operand)?;
    if operand.vertices.is_empty() || operand.vertices.len() > 4096 || operand.faces.len() > 4096 {
        return Err(invalid("stitch operand requires 1..4096 vertices/faces"));
    }
    let source_ids = m.vertices.keys().copied().collect::<BTreeSet<_>>();
    let mut map = BTreeMap::new();
    for (&id, &p) in &operand.vertices {
        map.insert(id, add_vertex(m, p)?);
    }
    let mut joined = vec![];
    for (&old, f) in &operand.faces {
        let id = FaceId(alloc(m)?);
        let mut f = f.clone();
        f.vertices = f.vertices.iter().map(|v| map[v]).collect();
        m.faces.insert(id, f);
        joined.push(id);
        if let Some(c) = operand.game_attributes.colors.get(&old) {
            m.game_attributes.colors.insert(id, c.clone());
        }
        if let Some(u) = operand.game_attributes.uv1.get(&old) {
            m.game_attributes.uv1.insert(id, u.clone());
        }
    }
    rebuild_edges(m)?;
    for e in operand.edges.values() {
        let pair = key(e.vertices.map(|v| map[&v]));
        if let Some(target) = m.edges.values_mut().find(|e| key(e.vertices) == pair) {
            target.seam = e.seam;
            target.crease = e.crease;
        }
    }
    let count = counts(m)?;
    let border = m
        .edges
        .values()
        .filter(|e| count[&key(e.vertices)] == 1)
        .flat_map(|e| e.vertices)
        .collect();
    weld_partition(m, &border, tolerance, Some(&source_ids))?;
    if !joined
        .iter()
        .any(|f| m.faces[f].vertices.iter().any(|v| source_ids.contains(v)))
    {
        return Err(unsupported(
            "stitch found no source/operand boundary join within tolerance",
        ));
    }
    Ok(joined)
}
