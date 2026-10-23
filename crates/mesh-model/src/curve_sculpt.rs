//! Curve brushes over face-owned traced intervals and the selected edge graph.
use super::*;
use character_shape::{Falloff, SymmetryConstraint, VertexMaskGroup};
type Point = [f64; 3];
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Brush {
    Pinch,
    Flatten,
    Clay,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sample {
    pub width: f32,
    pub depth: f32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub path: surface_trace::Params,
    /// One control per span endpoint; adjacent spans share their control.
    pub samples: Vec<Sample>,
    pub brush: Brush,
    pub falloff: Falloff,
    pub symmetry: Option<SymmetryConstraint>,
}
fn minus(a: Point, b: Point) -> Point {
    std::array::from_fn(|k| a[k] - b[k])
}
fn plus(a: Point, b: Point) -> Point {
    std::array::from_fn(|k| a[k] + b[k])
}
fn scaled(a: Point, s: f64) -> Point {
    a.map(|x| x * s)
}
fn length(a: Point) -> f64 {
    dot(a, a).sqrt()
}
fn reflect(p: Point, o: Point, n: Point) -> Point {
    minus(p, scaled(n, 2. * dot(minus(p, o), n)))
}
fn falloff(t: f64, f: Falloff) -> f64 {
    let x = (1. - t).clamp(0., 1.);
    match f {
        Falloff::Linear => x,
        Falloff::Smooth => x * x * (3. - 2. * x),
        Falloff::Sharp => x * x,
        Falloff::Constant => {
            if t < 1. {
                1.
            } else {
                0.
            }
        }
    }
}
/// One source-space brush evaluation; pins/masks are effective editable weights.
/// Propagation never crosses edges outside selected faces or seeds another layer.
pub fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    masks: &[VertexMaskGroup],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    let trace = surface_trace::inspect(source, faces, &params.path)?;
    if params.samples.len() != params.path.spans.len() + 1
        || params.samples.iter().any(|s| {
            !s.width.is_finite()
                || s.width <= 0.
                || s.width > 1e6
                || !s.depth.is_finite()
                || s.depth.abs() > s.width * 0.5
        })
    {
        return Err(invalid(
            "curve_sculpt samples require one per span endpoint, width in(0,1e6] and |depth|<=width/2",
        ));
    }
    if params.path.closed && params.samples.first() != params.samples.last() {
        return Err(invalid("curve_sculpt closed endpoint controls must match"));
    }
    let selected = faces
        .iter()
        .flat_map(|id| source.faces[id].vertices.iter().copied())
        .collect::<BTreeSet<_>>();
    let mut weights = selected
        .iter()
        .map(|&v| (v, 1f64))
        .collect::<BTreeMap<_, _>>();
    if masks.len() > 4096 || pins.len() > selected.len() {
        return Err(invalid("curve_sculpt pin/mask budget exceeded"));
    }
    let mut seen = BTreeSet::new();
    let mut entries = 0usize;
    for group in masks {
        entries = entries.saturating_add(group.vertices.len());
        if entries > 4096
            || group.vertices.is_empty()
            || !group.weight.is_finite()
            || !(0. ..=1.).contains(&group.weight)
        {
            return Err(invalid(
                "curve_sculpt masks require finite weights in[0,1] and <=4096 entries",
            ));
        }
        for &v in &group.vertices {
            if !selected.contains(&v) || !seen.insert(v) {
                return Err(invalid(
                    "curve_sculpt mask groups must be disjoint selected vertices",
                ));
            }
            weights.insert(v, f64::from(group.weight));
        }
    }
    seen.clear();
    for &v in pins {
        if !selected.contains(&v) || !seen.insert(v) {
            return Err(invalid(
                "curve_sculpt pins must be unique selected vertices",
            ));
        }
        weights.insert(v, 0.);
    }
    let mut graph = selected
        .iter()
        .map(|&v| (v, BTreeSet::new()))
        .collect::<BTreeMap<_, _>>();
    for id in faces {
        let f = &source.faces[id];
        for i in 0..3 {
            let a = f.vertices[i];
            let b = f.vertices[(i + 1) % 3];
            graph.get_mut(&a).unwrap().insert(b);
            graph.get_mut(&b).unwrap().insert(a);
        }
    }
    let old = source
        .vertices
        .iter()
        .map(|(&id, p)| (id, p.map(f64::from)))
        .collect::<BTreeMap<_, _>>();
    let mut positions = old.clone();
    let mut influences = selected
        .iter()
        .map(|&v| (v, 0f64))
        .collect::<BTreeMap<_, _>>();
    let mut ratios = selected
        .iter()
        .map(|&v| (v, f64::INFINITY))
        .collect::<BTreeMap<_, _>>();
    // Each owning interval seeds only its own corners. A propagated vertex keeps
    // that seed's closest path parameter; this is explicitly an edge-graph field.
    for piece in &trace.pieces {
        let f = &source.faces[&piece.face];
        let normal = cross(
            minus(old[&f.vertices[1]], old[&f.vertices[0]]),
            minus(old[&f.vertices[2]], old[&f.vertices[0]]),
        );
        let normal = scaled(normal, 1. / length(normal));
        let d = minus(piece.end, piece.start);
        let dd = dot(d, d);
        let mut distances = BTreeMap::<VertexId, (f64, f64)>::new();
        let mut queue = BTreeSet::new();
        for &v in &f.vertices {
            let t = (dot(minus(old[&v], piece.start), d) / dd).clamp(0., 1.);
            let distance = length(minus(old[&v], plus(piece.start, scaled(d, t))));
            distances.insert(v, (distance, t));
            queue.insert((distance.to_bits(), v));
        }
        let a = params.samples[piece.span];
        let b = params.samples[piece.span + 1];
        let max_width = f64::from(a.width.max(b.width));
        while let Some((bits, v)) = queue.pop_first() {
            let distance = f64::from_bits(bits);
            let (best, t) = distances[&v];
            if distance != best || distance >= max_width {
                continue;
            }
            for &other in &graph[&v] {
                let next = distance + length(minus(old[&other], old[&v]));
                if next < max_width && distances.get(&other).is_none_or(|(old, _)| next < *old) {
                    if let Some((before, _)) = distances.insert(other, (next, t)) {
                        queue.remove(&(before.to_bits(), other));
                    }
                    queue.insert((next.to_bits(), other));
                }
            }
        }
        for (v, (distance, t)) in distances {
            let path_t = piece.start_t + (piece.end_t - piece.start_t) * t;
            let width = f64::from(a.width) + (f64::from(b.width) - f64::from(a.width)) * path_t;
            let depth = f64::from(a.depth) + (f64::from(b.depth) - f64::from(a.depth)) * path_t;
            let influence = falloff(distance / width, params.falloff) * weights[&v];
            let ratio = distance / width;
            if influence == 0. || ratio >= ratios[&v] {
                continue;
            }
            ratios.insert(v, ratio);
            influences.insert(v, influence);
            let center = plus(piece.start, scaled(d, t));
            let delta = match params.brush {
                Brush::Clay => scaled(normal, depth),
                Brush::Flatten => scaled(normal, depth - dot(minus(old[&v], center), normal)),
                Brush::Pinch => {
                    let toward = minus(center, old[&v]);
                    scaled(
                        minus(toward, scaled(normal, dot(toward, normal))),
                        depth / width,
                    )
                }
            };
            positions.insert(v, plus(old[&v], scaled(delta, influence)));
        }
    }
    let symmetry = params
        .symmetry
        .map(|c| {
            let pairs = character_shape::symmetry_mapping(
                source,
                &selected.iter().copied().collect::<Vec<_>>(),
                c.plane,
                c.tolerance,
            )?;
            if pairs.iter().any(|(a, b)| weights[a] != weights[b]) {
                return Err(invalid(
                    "curve_sculpt symmetry requires matching effective pins/masks",
                ));
            }
            let normal = c.plane.normal.map(f64::from);
            let normal = scaled(normal, 1. / length(normal));
            let origin = c.plane.origin.map(f64::from);
            for (&a, &b) in &pairs {
                if a > b || weights[&a] == 0. {
                    continue;
                }
                let wa = influences[&a];
                let wb = influences[&b];
                if wa == 0. && wb == 0. {
                    continue;
                }
                let p = positions[&a];
                let q = positions[&b];
                let target = if a == b {
                    minus(p, scaled(normal, dot(minus(p, origin), normal)))
                } else if wa > wb {
                    p
                } else if wb > wa {
                    reflect(q, origin, normal)
                } else {
                    scaled(plus(p, reflect(q, origin, normal)), 0.5)
                };
                positions.insert(a, target);
                positions.insert(b, reflect(target, origin, normal));
                influences.insert(a, wa.max(wb));
                influences.insert(b, wa.max(wb));
            }
            Ok((pairs, origin, normal, f64::from(c.tolerance)))
        })
        .transpose()?;
    let mut features = selected
        .iter()
        .map(|&v| (v, f64::INFINITY))
        .collect::<BTreeMap<_, _>>();
    let mut affected = vec![];
    for (&id, f) in &source.faces {
        if !f.vertices.iter().any(|v| selected.contains(v)) {
            continue;
        }
        affected.push(id);
        for corners in face_triangles(source, f)? {
            let ids = corners.map(|i| f.vertices[i]);
            let before = ids.map(|v| old[&v]);
            let after = ids.map(|v| positions[&v]);
            let na = cross(minus(before[1], before[0]), minus(before[2], before[0]));
            let nb = cross(minus(after[1], after[0]), minus(after[2], after[0]));
            if dot(na, nb) <= 0. {
                return Err(unsupported(
                    "curve_sculpt would invert/collapse an incident triangle",
                ));
            }
            for triangle in [before, after] {
                let area = length(cross(
                    minus(triangle[1], triangle[0]),
                    minus(triangle[2], triangle[0]),
                ));
                let mut feature = f64::INFINITY;
                for i in 0..3 {
                    let edge = length(minus(triangle[i], triangle[(i + 1) % 3]));
                    feature = feature.min(edge).min(area / edge);
                }
                for v in ids {
                    if let Some(value) = features.get_mut(&v) {
                        *value = value.min(feature);
                    }
                }
            }
        }
    }
    let mut mesh = source.clone();
    let mut moved = vec![];
    for &v in &selected {
        if positions[&v] == old[&v] {
            continue;
        }
        let p = boundary_extrude::represented(positions[&v], features[&v])?;
        if p != source.vertices[&v] {
            moved.push(v);
            mesh.vertices.insert(v, p);
        }
    }
    // Re-audit the represented geometry, including incident faces outside target.
    for id in &affected {
        let f = &source.faces[id];
        for corners in face_triangles(source, f)? {
            let ids = corners.map(|i| f.vertices[i]);
            let before = ids.map(|v| old[&v]);
            let after = ids.map(|v| mesh.vertices[&v].map(f64::from));
            if dot(
                cross(minus(before[1], before[0]), minus(before[2], before[0])),
                cross(minus(after[1], after[0]), minus(after[2], after[0])),
            ) <= 0.
            {
                return Err(unsupported("curve_sculpt represented triangle inversion"));
            }
            let area = length(cross(minus(after[1], after[0]), minus(after[2], after[0])));
            let mut feature = f64::INFINITY;
            for i in 0..3 {
                let edge = length(minus(after[i], after[(i + 1) % 3]));
                feature = feature.min(edge).min(area / edge);
            }
            for v in ids {
                if let Some(value) = features.get_mut(&v) {
                    *value = value.min(feature);
                }
            }
        }
    }
    for &v in &selected {
        if positions[&v] != old[&v]
            && boundary_extrude::represented(positions[&v], features[&v])? != mesh.vertices[&v]
        {
            return Err(unsupported(
                "curve_sculpt final local-feature precision audit failed",
            ));
        }
    }
    if moved.is_empty() && selected.iter().any(|v| positions[v] != old[v]) {
        return Err(unsupported(
            "curve_sculpt is wholly ineffective after f32 quantization",
        ));
    }
    if let Some((pairs, o, n, tolerance)) = symmetry
        && pairs.iter().any(|(a, b)| {
            length(minus(
                reflect(mesh.vertices[a].map(f64::from), o, n),
                mesh.vertices[b].map(f64::from),
            )) > tolerance
        })
    {
        return Err(unsupported(
            "curve_sculpt represented symmetry exceeds tolerance",
        ));
    }
    let provenance = affected.iter().map(|&id| (id, vec![id])).collect();
    let mut plan = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([("faces".into(), affected)]),
        provenance,
    )?;
    plan.vertex_roles
        .insert("selected".into(), selected.into_iter().collect());
    plan.vertex_roles.insert("moved".into(), moved);
    plan.vertex_roles.insert("pinned".into(), pins.to_vec());
    plan.vertex_roles.insert(
        "influenced".into(),
        influences
            .into_iter()
            .filter_map(|(v, w)| (w > 0.).then_some(v))
            .collect(),
    );
    Ok(plan)
}
