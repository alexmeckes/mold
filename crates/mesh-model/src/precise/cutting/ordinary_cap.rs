//! Ordinary-only optional connectivity improvement, after default construction.
//! No retry: the chosen result is still reconstructed and validated normally.
use super::*;
fn spend(b: &mut Budget, n: usize) -> Option<()> {
    let next = b.0.checked_add(n)?;
    if next > MAX_WORK {
        return None;
    }
    b.0 = next;
    Some(())
}
fn small(v: &R) -> bool {
    v.numer().bits() <= 4096 && v.denom().bits() <= 4096
}
fn feature(triangles: &[[VertexId; 3]], point: impl Fn(VertexId) -> [f64; 3]) -> Option<f64> {
    let mut minimum = f64::INFINITY;
    for t in triangles {
        let p = t.map(&point);
        let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
        let area = dot(n, n).sqrt();
        for i in 0..3 {
            let d = sub(p[i], p[(i + 1) % 3]);
            let length = dot(d, d).sqrt();
            minimum = minimum.min(length).min(area / length);
        }
    }
    (minimum > 0. && minimum.is_finite()).then_some(minimum)
}
type Boundary = BTreeSet<(VertexId, VertexId)>;
type Interior = BTreeSet<[VertexId; 2]>;
fn incidence(triangles: &[[VertexId; 3]]) -> Option<(Boundary, Interior)> {
    let mut edges = BTreeMap::<[VertexId; 2], Vec<(VertexId, VertexId)>>::new();
    for t in triangles {
        for i in 0..3 {
            let (a, b) = (t[i], t[(i + 1) % 3]);
            edges.entry(key([a, b])).or_default().push((a, b));
        }
    }
    let (mut boundary, mut interior) = (BTreeSet::new(), BTreeSet::new());
    for (pair, list) in edges {
        match list.as_slice() {
            [edge] => {
                boundary.insert(*edge);
            }
            [a, b] if a.0 == b.1 && a.1 == b.0 => {
                interior.insert(pair);
            }
            _ => return None,
        }
    }
    Some((boundary, interior))
}
fn color_bits(c: Option<[f32; 4]>) -> Option<[u32; 4]> {
    c.map(|c| c.map(f32::to_bits))
}
/// Any failed optional proof keeps the exact default output/diagnostic. Work is
/// charged to the original cut budget; only a completely preflighted cap mutates.
pub(super) fn condition(
    out: &mut Output,
    opposite: Vec<Polygon>,
    source: &PreciseMeshV1,
    authored: f64,
    protected_feature: f64,
    budget: &mut Budget,
) -> Option<()> {
    let ids = &out.roles["caps"];
    if ids.is_empty() || ids.len() != opposite.len() {
        return None;
    }
    spend(budget, ids.len().checked_mul(6)?)?;
    let mut old = Vec::new();
    let mut vertices = BTreeSet::new();
    for id in ids {
        let f = &out.mesh.faces[id];
        let t = <[VertexId; 3]>::try_from(f.vertices.as_slice()).ok()?;
        vertices.extend(t);
        old.push(t);
    }
    let ideal = feature(&old, |v| out.mesh.vertices[&v])?;
    // Any f32 candidate bounds the nearest-f32 error above. This cheap optional
    // screen can miss an improvement, but cannot select a new connectivity.
    let mut upper = R::zero();
    for v in &vertices {
        let p = out.rational_targets.get(v)?;
        for (k, pk) in p.iter().enumerate() {
            let x = out.mesh.vertices[v][k] as f32;
            if !x.is_finite() {
                return None;
            }
            let e = (r(f64::from(x)) - pk).abs();
            if !small(&e) {
                return None;
            }
            upper = upper.max(e);
        }
    }
    if upper <= r(ideal * 2e-6) {
        return None;
    }
    // All extra work fits the SAME remaining budget. An exhausted optional
    // search leaves the old result intact, including every old success.
    spend(
        budget,
        vertices
            .len()
            .checked_mul(110)?
            .checked_add(out.mesh.vertices.len())?
            .checked_add(out.mesh.faces.len().checked_mul(6)?)?
            .checked_add(out.mesh.edges.len())?
            .checked_add(ids.len().checked_mul(24)?)?,
    )?;
    if !authored.is_finite()
        || authored < 0.
        || protected_feature <= 0.
        || protected_feature.is_nan()
        || source
            .vertices
            .values()
            .flatten()
            .any(|&x| f64::from(x as f32).to_bits() != x.to_bits())
    {
        return None;
    }
    if out.rational_targets.keys().any(|v| !vertices.contains(v)) {
        return None;
    }
    let mut rounded = BTreeMap::new();
    let mut exact_vertices = BTreeMap::new();
    let mut error = R::zero();
    for v in &vertices {
        let p = &out.rational_targets[v];
        let q = [
            crate::plane_trim::nearest_f32(&p[0]).ok()?,
            crate::plane_trim::nearest_f32(&p[1]).ok()?,
            crate::plane_trim::nearest_f32(&p[2]).ok()?,
        ];
        for k in 0..3 {
            let e = (r(f64::from(q[k])) - &p[k]).abs();
            if !small(&e) {
                return None;
            }
            error = error.max(e);
        }
        if exact_vertices.insert(p.clone(), *v).is_some() {
            return None;
        }
        rounded.insert(*v, q);
    }
    let default_rounded = feature(&old, |v| rounded[&v].map(f64::from))?;
    let default_feature = ideal.min(default_rounded);
    if error <= r(default_feature * 2e-6) || error > r(authored) {
        return None;
    }
    // Non-cap source facets and protected components must already admit the
    // exact same target errors. Connectivity cannot cure their conditioning.
    let caps = ids.iter().copied().collect::<BTreeSet<_>>();
    let mut other = Vec::new();
    for (&id, f) in &out.mesh.faces {
        if !caps.contains(&id) {
            for t in face_indices(&out.mesh, f).ok()? {
                other.push(t.map(|i| f.vertices[i]));
            }
        }
    }
    let other_ideal = feature(&other, |v| out.mesh.vertices[&v])?;
    let other_actual = feature(&other, |v| {
        rounded
            .get(&v)
            .copied()
            .unwrap_or_else(|| out.mesh.vertices[&v].map(|x| x as f32))
            .map(f64::from)
    })?;
    let other_feature = out
        .source_scale
        .min(protected_feature)
        .min(other_ideal)
        .min(other_actual);
    if error > r(other_feature * 2e-6) {
        return None;
    }
    let max_coordinate = rounded
        .values()
        .flatten()
        .map(|x| f64::from(*x).abs())
        .fold(0., f64::max);
    if max_coordinate > other_feature * 1e8 {
        return None;
    }
    let mut fields = BTreeMap::new();
    for id in ids {
        let f = &out.mesh.faces[id];
        for (i, v) in f.vertices.iter().enumerate() {
            let c = out.mesh.game_attributes.colors.get(id).map(|c| c[i]);
            let uv = out.mesh.game_attributes.uv1.contains_key(id);
            let entry = (color_bits(c), uv);
            if fields.insert(*v, entry).is_some_and(|old| old != entry) {
                return None;
            }
        }
    }
    let p = old[0].map(|v| &out.rational_targets[&v]);
    let normal = ecross(&esub(p[1], p[0]), &esub(p[2], p[0]));
    if normal.iter().all(Zero::is_zero) || normal.iter().any(|x| !small(x)) {
        return None;
    }
    let mut triangles = Vec::new();
    let mut replacements = Vec::new();
    let mut used = BTreeSet::new();
    for (&id, mut poly) in ids.iter().zip(opposite) {
        if poly.parent.is_some() || poly.corners.len() != 3 {
            return None;
        }
        poly.corners.reverse();
        let cs = poly.corners;
        let t = [
            *exact_vertices.get(&cs[0].p)?,
            *exact_vertices.get(&cs[1].p)?,
            *exact_vertices.get(&cs[2].p)?,
        ];
        let n = ecross(&esub(&cs[1].p, &cs[0].p), &esub(&cs[2].p, &cs[0].p));
        let d = edot(&normal, &n);
        if n.iter().any(|x| !small(x)) || !small(&d) || d <= R::zero() {
            return None;
        }
        let presence = (cs[0].color.is_some(), cs[0].uv1.is_some());
        let mut colors = Vec::new();
        for (i, c) in cs.iter().enumerate() {
            if (c.color.is_some(), c.uv1.is_some()) != presence {
                return None;
            }
            let color = c.color.as_ref().map(f32s).transpose().ok()?;
            if fields[&t[i]] != (color_bits(color), c.uv1.is_some()) {
                return None;
            }
            if let Some(color) = color {
                colors.push(color);
            }
        }
        let mut f = out.mesh.faces[&id].clone();
        if f.material != poly.material || f.shading != poly.shading {
            return None;
        }
        f.vertices = t.to_vec();
        f.corner_uvs = vec![[0., 0.], [1., 0.], [0., 1.]];
        used.extend(t);
        triangles.push(t);
        replacements.push((id, f, presence, colors));
    }
    if used != vertices {
        return None;
    }
    let alternative_ideal = feature(&triangles, |v| out.mesh.vertices[&v])?;
    let alternative_rounded = feature(&triangles, |v| rounded[&v].map(f64::from))?;
    let alternative_feature = alternative_ideal.min(alternative_rounded);
    if alternative_ideal <= ideal
        || alternative_rounded <= default_rounded
        || error > r(alternative_feature * 2e-6)
        || max_coordinate > alternative_feature * 1e8
    {
        return None;
    }
    let (old_boundary, old_inside) = incidence(&old)?;
    let (new_boundary, new_inside) = incidence(&triangles)?;
    if old_boundary != new_boundary || old_inside.len() != new_inside.len() {
        return None;
    }
    let removed = old_inside
        .difference(&new_inside)
        .copied()
        .collect::<BTreeSet<_>>();
    let added = new_inside
        .difference(&old_inside)
        .copied()
        .collect::<BTreeSet<_>>();
    if removed.len() != added.len() {
        return None;
    }
    let mut retired = Vec::new();
    for (&id, e) in &out.mesh.edges {
        let pair = key(e.vertices);
        if removed.contains(&pair) {
            if id.0 < source.next_id || !e.seam || e.crease.to_bits() != 0f32.to_bits() {
                return None;
            }
            retired.push((id, pair));
        } else if added.contains(&pair) {
            return None;
        }
    }
    if retired.len() != removed.len() {
        return None;
    }
    let next = out
        .mesh
        .next_id
        .checked_add(u64::try_from(added.len()).ok()?)?;
    // Commit only after every optional proof. Face/vertex/edge counts and all
    // boundary/non-cap records remain fixed; new IDs use the global highwater.
    for (id, f, presence, colors) in replacements {
        if presence.1 {
            out.mesh
                .game_attributes
                .uv1
                .insert(id, f.corner_uvs.clone());
        }
        if presence.0 {
            out.mesh.game_attributes.colors.insert(id, colors);
        }
        out.mesh.faces.insert(id, f);
    }
    for (id, pair) in retired {
        out.mesh.edges.remove(&id);
        out.edge_attributes.remove(&pair);
        out.cap_chart_edges.remove(&pair);
    }
    for pair in added {
        let id = EdgeId(out.mesh.next_id);
        out.mesh.next_id += 1;
        out.mesh.edges.insert(
            id,
            PolyEdge {
                vertices: pair,
                seam: true,
                crease: 0.,
            },
        );
        out.edge_attributes.insert(pair, (true, 0.));
        out.cap_chart_edges.insert(pair);
    }
    debug_assert_eq!(out.mesh.next_id, next);
    Some(())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (PreciseMeshV1, Vec<FaceId>) {
        let mut mesh: crate::PolyMesh = serde_json::from_str(include_str!(
            "../../../tests/fixtures/plane-trim-mixed-components.mesh.json"
        ))
        .unwrap();
        mesh.faces.retain(|_, f| f.material == 5);
        let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
        mesh.game_attributes
            .uv1
            .retain(|id, _| mesh.faces.contains_key(id));
        mesh.game_attributes
            .colors
            .retain(|id, _| mesh.faces.contains_key(id));
        let used = mesh
            .faces
            .values()
            .flat_map(|f| f.vertices.iter().copied())
            .collect::<BTreeSet<_>>();
        mesh.vertices.retain(|id, _| used.contains(id));
        mesh.edges
            .retain(|_, e| e.vertices.iter().all(|v| used.contains(v)));
        (PreciseMeshV1::from(&mesh), faces)
    }
    fn params(keep: crate::boolean::CutSide) -> TrimParams {
        TrimParams {
            plane: Plane {
                origin: [0., 0., 1.125],
                normal: [-0.25, 0.125, 1.],
            },
            keep,
            cap: true,
            material: 79,
        }
    }
    fn ordinary(p: TrimParams, error: f64, protected: f64) -> CutOperation {
        CutOperation::OrdinaryTrimConditioned {
            params: p,
            max_rounding_error: error,
            protected_feature: protected,
        }
    }
    #[test]
    fn conditioned_cap_keeps_old_success_and_no_improvement_outputs_exact() {
        let (source, faces) = fixture();
        for (side, error, protected) in [
            (crate::boolean::CutSide::Negative, 1e-6, f64::INFINITY),
            (crate::boolean::CutSide::Positive, 0., f64::INFINITY),
            (crate::boolean::CutSide::Positive, 1e-6, 1e-12),
        ] {
            let p = params(side);
            let old = compute(&source, &faces, &CutOperation::Trim { params: p.clone() }).unwrap();
            let new = compute(&source, &faces, &ordinary(p, error, protected)).unwrap();
            assert_eq!(
                serde_json::to_vec(&old.mesh).unwrap(),
                serde_json::to_vec(&new.mesh).unwrap()
            );
            assert_eq!(old.roles, new.roles);
            assert_eq!(old.provenance, new.provenance);
            assert_eq!(old.positions, new.positions);
            assert_eq!(old.rational_targets, new.rational_targets);
        }
    }
    #[test]
    fn conditioned_cap_is_bound_and_improves_only_connectivity_with_same_targets() {
        let (source, faces) = fixture();
        let p = params(crate::boolean::CutSide::Positive);
        let old = compute(&source, &faces, &CutOperation::Trim { params: p.clone() }).unwrap();
        let operation = ordinary(p, 1e-6, f64::INFINITY);
        let new = compute(&source, &faces, &operation).unwrap();
        assert_eq!(old.mesh.vertices, new.mesh.vertices);
        assert_eq!(old.positions, new.positions);
        assert_eq!(old.rational_targets, new.rational_targets);
        assert_eq!(old.roles, new.roles);
        assert_eq!(old.provenance, new.provenance);
        let cap = old.roles["caps"].iter().copied().collect::<BTreeSet<_>>();
        assert!(
            cap.iter()
                .any(|id| old.mesh.faces[id].vertices != new.mesh.faces[id].vertices)
        );
        let old_tri = cap
            .iter()
            .map(|id| <[VertexId; 3]>::try_from(old.mesh.faces[id].vertices.as_slice()).unwrap())
            .collect::<Vec<_>>();
        let new_tri = cap
            .iter()
            .map(|id| <[VertexId; 3]>::try_from(new.mesh.faces[id].vertices.as_slice()).unwrap())
            .collect::<Vec<_>>();
        let (_, inside) = incidence(&old_tri).unwrap();
        for (&id, f) in &old.mesh.faces {
            if !cap.contains(&id) {
                assert_eq!(
                    serde_json::to_vec(f).unwrap(),
                    serde_json::to_vec(&new.mesh.faces[&id]).unwrap()
                );
                assert_eq!(
                    old.mesh.game_attributes.uv1.get(&id),
                    new.mesh.game_attributes.uv1.get(&id)
                );
                assert_eq!(
                    old.mesh.game_attributes.colors.get(&id),
                    new.mesh.game_attributes.colors.get(&id)
                );
            }
        }
        for (&id, e) in &old.mesh.edges {
            if !inside.contains(&key(e.vertices)) {
                assert_eq!(
                    serde_json::to_vec(e).unwrap(),
                    serde_json::to_vec(&new.mesh.edges[&id]).unwrap()
                );
            }
        }
        assert_eq!(old.mesh.edges.len(), new.mesh.edges.len());
        assert!(new.mesh.edges.keys().all(|id| id.0 < new.mesh.next_id));
        let error = old
            .rational_targets
            .values()
            .flat_map(|p| {
                (0..3).map(move |k| {
                    let q = crate::plane_trim::nearest_f32(&p[k]).unwrap();
                    (r(f64::from(q)) - &p[k]).abs()
                })
            })
            .max()
            .unwrap();
        assert_eq!(error, R::new(7.into(), 119537664.into()));
        assert!(error > r(feature(&old_tri, |v| old.mesh.vertices[&v]).unwrap() * 2e-6));
        assert!(error < r(feature(&new_tri, |v| new.mesh.vertices[&v]).unwrap() * 2e-6));
        let plan = plan_from_output(&source, &faces, operation, new).unwrap();
        assert!(serde_json::to_value(&plan).is_err()); // Internal binding cannot leak into precise/native wire.
    }
    #[test]
    fn conditioned_cap_wire_budget_and_true_near_tangent_controls() {
        let (source, faces) = fixture();
        let p = params(crate::boolean::CutSide::Positive);
        assert!(serde_json::to_value(ordinary(p.clone(), 1e-6, f64::INFINITY)).is_err());
        assert!(serde_json::from_value::<CutOperation>(serde_json::json!({"kind":"ordinary_trim_conditioned","params":p.clone(),"max_rounding_error":1e-6,"protected_feature":1})).is_err());
        let mut old = compute(&source, &faces, &CutOperation::Trim { params: p.clone() }).unwrap();
        let before = serde_json::to_vec(&old.mesh).unwrap();
        let (_, other) = clip(
            selected(&source, &faces).unwrap(),
            &ExactPlane::new(&p.plane).unwrap(),
            true,
            p.material,
            &mut Budget::default(),
        )
        .unwrap();
        assert!(
            condition(
                &mut old,
                other.into_iter().filter(|p| p.parent.is_none()).collect(),
                &source,
                1e-6,
                f64::INFINITY,
                &mut Budget(MAX_WORK)
            )
            .is_none()
        );
        assert_eq!(before, serde_json::to_vec(&old.mesh).unwrap());
        let mut near = p;
        near.plane = Plane {
            origin: [f64::from_bits(4.5f64.to_bits() - 1), 0., 0.],
            normal: [1., 0., 1.],
        };
        let a = compute(
            &source,
            &faces,
            &CutOperation::Trim {
                params: near.clone(),
            },
        )
        .err()
        .expect("near-tangent default accepted");
        let b = compute(&source, &faces, &ordinary(near, 1e-6, f64::INFINITY))
            .err()
            .expect("near-tangent conditioned accepted");
        assert_eq!(a.to_string(), b.to_string());
    }
}
