//! Physical rail advances with a source-arclength profile and pinned landmarks.
use super::*;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Rail {
    pub vertex_anchor: [f32; 3],
    pub toward_anchor: [f32; 3],
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sample {
    pub at: f32,
    pub distance: f32,
}
/// Explicit f64 cyclic ordering over exact represented source coordinates.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CyclicRow {
    pub seam_anchor: [f64; 3],
    pub direction_anchor: [f64; 3],
    pub ordering_tolerance: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(transform = ordering_schema)]
pub struct Params {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_anchor: Option<[f32; 3]>,
    pub anchor_tolerance: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cyclic: Option<CyclicRow>,
    #[serde(default)]
    pub pin_anchors: Vec<[f32; 3]>,
    pub rails: Vec<Rail>,
    pub profile: Vec<Sample>,
    pub taper_length: f32,
    pub max_distance: f32,
}
/// Shared machine-readable XOR for native and Scalar row ordering. Serde treats
/// a missing Option and an explicit null identically; only a non-null value
/// selects a form. Keep all independently derived properties/required fields.
#[doc(hidden)]
pub fn ordering_schema(schema: &mut schemars::Schema) {
    schema.insert(
        "oneOf".into(),
        serde_json::json!([
            {
                "required": ["start_anchor"],
                "properties": {
                    "start_anchor": {"not": {"type": "null"}},
                    "cyclic": {"type": "null"}
                }
            },
            {
                "required": ["cyclic"],
                "properties": {
                    "cyclic": {"not": {"type": "null"}},
                    "start_anchor": {"type": "null"}
                }
            }
        ]),
    );
}
fn ordering_anchor(
    source: &PolyMesh,
    vertices: &BTreeSet<VertexId>,
    point: [f64; 3],
    tolerance: f64,
) -> Result<VertexId, ModelError> {
    if point.iter().any(|x| !x.is_finite()) || !tolerance.is_finite() || tolerance <= 0. {
        return Err(invalid(
            "cyclic ordering requires finite f64 anchors and positive finite ordering_tolerance",
        ));
    }
    let matches = vertices
        .iter()
        .copied()
        .filter(|v| {
            let p = source.vertices[v].map(f64::from);
            (p[0] - point[0])
                .hypot(p[1] - point[1])
                .hypot(p[2] - point[2])
                <= tolerance
        })
        .collect::<Vec<_>>();
    if matches.len() != 1 {
        return Err(invalid(
            "cyclic ordering anchor must uniquely identify one eligible vertex",
        ));
    }
    Ok(matches[0])
}
fn ordered_cycle(
    source: &PolyMesh,
    edges: &[EdgeId],
    cyclic: &CyclicRow,
) -> Result<Vec<VertexId>, ModelError> {
    if !(3..=33).contains(&edges.len())
        || edges.iter().collect::<BTreeSet<_>>().len() != edges.len()
    {
        return Err(invalid("cyclic row requires 3..33 distinct edges"));
    }
    let mut graph: BTreeMap<VertexId, BTreeSet<VertexId>> = BTreeMap::new();
    for id in edges {
        let e = source
            .edges
            .get(id)
            .ok_or_else(|| invalid("missing cyclic row edge"))?;
        graph
            .entry(e.vertices[0])
            .or_default()
            .insert(e.vertices[1]);
        graph
            .entry(e.vertices[1])
            .or_default()
            .insert(e.vertices[0]);
    }
    if graph.values().any(|g| g.len() != 2) {
        return Err(invalid(
            "cyclic row must be one unbranched closed edge cycle",
        ));
    }
    let selected = graph.keys().copied().collect();
    let seam = ordering_anchor(
        source,
        &selected,
        cyclic.seam_anchor,
        cyclic.ordering_tolerance,
    )?;
    let next = ordering_anchor(
        source,
        &graph[&seam],
        cyclic.direction_anchor,
        cyclic.ordering_tolerance,
    )?;
    let mut row = vec![seam];
    let mut previous = seam;
    let mut current = next;
    while current != seam {
        if row.contains(&current) {
            return Err(invalid("cyclic row repeats a vertex before closing"));
        }
        row.push(current);
        let next = *graph[&current].iter().find(|&&v| v != previous).unwrap();
        previous = current;
        current = next;
    }
    if row.len() != edges.len() {
        return Err(invalid("cyclic row selection must be connected"));
    }
    Ok(row)
}
pub fn build(source: &PolyMesh, edges: &[EdgeId], p: &Params) -> Result<OperationPlan, ModelError> {
    if !(2..=32).contains(&p.profile.len())
        || p.profile[0].at != 0.
        || p.profile.last().unwrap().at != 1.
        || p.profile.iter().any(|s| {
            !s.at.is_finite() || !s.distance.is_finite() || s.distance < 0. || s.distance > 1e6
        })
        || p.profile.windows(2).any(|s| s[0].at >= s[1].at)
        || !p.taper_length.is_finite()
        || p.taper_length < 0.
        || p.taper_length > 1e6
        || !p.max_distance.is_finite()
        || p.max_distance <= 0.
        || p.max_distance > 1e6
        || p.pin_anchors.len() > 32
        || p.rails.len() > 32
    {
        return Err(invalid(
            "profile row requires2..32 increasing samples spanning0..1, finite nonnegative physical distances/taper<=1e6 and max_distance in(0,1e6]",
        ));
    }
    boundary_extrude::source_budget(source)?;
    if source.edges.len() > 32768 {
        return Err(unsupported("profile row source exceeds32768 edges"));
    }
    if p.cyclic.is_some() == p.start_anchor.is_some() {
        return Err(invalid(
            "profile row requires exactly one ordering form: start_anchor or cyclic",
        ));
    }
    if p.cyclic.is_some() && p.profile[0].distance != p.profile.last().unwrap().distance {
        return Err(invalid(
            "cyclic row profile distances must agree exactly at 0 and 1",
        ));
    }
    let row = match &p.cyclic {
        Some(cyclic) => ordered_cycle(source, edges, cyclic)?,
        None => {
            quad_support_rows::ordered(source, edges, p.start_anchor.unwrap(), p.anchor_tolerance)?
        }
    };
    let selected = row.iter().copied().collect::<BTreeSet<_>>();
    let mut pins = if p.cyclic.is_some() {
        BTreeSet::new()
    } else {
        BTreeSet::from([row[0], *row.last().unwrap()])
    };
    for &anchor in &p.pin_anchors {
        let v = quad_support_rows::anchor(source, &selected, anchor, p.anchor_tolerance)?;
        if !pins.insert(v) {
            return Err(invalid(if p.cyclic.is_some() {
                "cyclic row pin anchors must be distinct row landmarks"
            } else {
                "profile row pin anchors must be distinct interior landmarks; endpoints are pinned automatically"
            }));
        }
    }
    if p.cyclic.is_some() && row.len() - pins.len() > 32 {
        return Err(unsupported(
            "cyclic row supports at most 32 movable vertices; a 33-vertex cycle requires an explicit pin",
        ));
    }
    let mut arclength = vec![0.];
    for pair in row.windows(2) {
        let d = sub(source.vertices[&pair[0]], source.vertices[&pair[1]]);
        arclength.push(arclength.last().unwrap() + dot(d, d).sqrt());
    }
    let mut length = *arclength.last().unwrap();
    if p.cyclic.is_some() {
        let closing = sub(
            source.vertices[row.last().unwrap()],
            source.vertices[&row[0]],
        );
        length += dot(closing, closing).sqrt();
    }
    let off_row = source
        .vertices
        .keys()
        .filter(|v| !selected.contains(v))
        .copied()
        .collect::<BTreeSet<_>>();
    let edge_pairs = source
        .edges
        .values()
        .map(|e| key(e.vertices))
        .collect::<BTreeSet<_>>();
    let mut rails = BTreeMap::new();
    for rail in &p.rails {
        let from =
            quad_support_rows::anchor(source, &selected, rail.vertex_anchor, p.anchor_tolerance)?;
        let to =
            quad_support_rows::anchor(source, &off_row, rail.toward_anchor, p.anchor_tolerance)?;
        if pins.contains(&from)
            || !edge_pairs.contains(&key([from, to]))
            || rails.insert(from, to).is_some()
        {
            return Err(invalid(
                "profile rails must uniquely cover unpinned row vertices with adjacent off-row targets",
            ));
        }
    }
    if rails.len() != row.len() - pins.len() {
        return Err(invalid(
            "profile rails must cover every unpinned row vertex exactly once",
        ));
    }
    let affected = source
        .faces
        .iter()
        .filter_map(|(id, f)| {
            f.vertices
                .iter()
                .any(|v| rails.contains_key(v))
                .then_some(*id)
        })
        .collect::<Vec<_>>();
    if affected.len() > 256 {
        return Err(unsupported("profile row exceeds256 affected faces"));
    }
    let mut precise = BTreeMap::new();
    let mut mesh = source.clone();
    let mut moved = vec![];
    for (i, &v) in row.iter().enumerate() {
        if pins.contains(&v) {
            continue;
        }
        let at = arclength[i] / length;
        let span = p
            .profile
            .windows(2)
            .find(|s| at >= f64::from(s[0].at) && at <= f64::from(s[1].at))
            .unwrap();
        let t = (at - f64::from(span[0].at)) / (f64::from(span[1].at) - f64::from(span[0].at));
        let distance = f64::from(span[0].distance) * (1. - t) + f64::from(span[1].distance) * t;
        let nearest = row
            .iter()
            .enumerate()
            .filter(|(_, v)| pins.contains(v))
            .map(|(j, _)| {
                let distance = (arclength[i] - arclength[j]).abs();
                if p.cyclic.is_some() {
                    distance.min(length - distance)
                } else {
                    distance
                }
            })
            .fold(f64::INFINITY, f64::min);
        let taper = if p.taper_length == 0. {
            1.
        } else {
            (nearest / f64::from(p.taper_length)).min(1.)
        };
        let distance = distance * taper;
        let toward = rails[&v];
        let delta = sub(source.vertices[&toward], source.vertices[&v]);
        let rail_length = dot(delta, delta).sqrt();
        if distance >= rail_length * (1. - 1e-6) {
            return Err(unsupported(
                "profile physical advance must remain strictly inside each frozen rail",
            ));
        }
        let target = std::array::from_fn(|k| {
            f64::from(source.vertices[&v][k]) + delta[k] * (distance / rail_length)
        });
        precise.insert(v, target);
    }
    let mut ideal_features = rails
        .keys()
        .map(|&v| (v, f64::INFINITY))
        .collect::<BTreeMap<_, _>>();
    for id in &affected {
        let face = &source.faces[id];
        quad_edit::eligible_quad(source, face, true)?;
        let mut feature = f64::INFINITY;
        for triangle in face_triangles(source, face)? {
            let old = triangle.map(|i| source.vertices[&face.vertices[i]].map(f64::from));
            let target = triangle.map(|i| {
                precise
                    .get(&face.vertices[i])
                    .copied()
                    .unwrap_or(source.vertices[&face.vertices[i]].map(f64::from))
            });
            let difference = |a: [f64; 3], b: [f64; 3]| std::array::from_fn(|k| a[k] - b[k]);
            let before = cross(difference(old[1], old[0]), difference(old[2], old[0]));
            let after = cross(
                difference(target[1], target[0]),
                difference(target[2], target[0]),
            );
            if dot(before, after) <= 0. {
                return Err(unsupported(
                    "profile ideal target would invert or collapse a source triangle",
                ));
            }
            let area = dot(after, after).sqrt();
            for i in 0..3 {
                let d = difference(target[i], target[(i + 1) % 3]);
                let edge = dot(d, d).sqrt();
                feature = feature.min(edge).min(area / edge);
            }
        }
        for v in &face.vertices {
            if let Some(scale) = ideal_features.get_mut(v) {
                *scale = scale.min(feature);
            }
        }
    }
    // Audit the original and represented candidate separately; use the smallest
    // incident source/candidate edge or triangle altitude for each moved vertex.
    let mut features = BTreeMap::new();
    for &v in rails.keys() {
        let incident = affected
            .iter()
            .filter(|id| source.faces[id].vertices.contains(&v))
            .copied()
            .collect::<Vec<_>>();
        let scale = quad_support_rows::feature_scale(source, &incident)?.min(ideal_features[&v]);
        features.insert(v, scale);
        let point = boundary_extrude::represented(precise[&v], scale)?;
        if point != source.vertices[&v] {
            moved.push(v);
        }
        mesh.vertices.insert(v, point);
    }
    if moved.is_empty() {
        return Err(unsupported(
            "profile row must produce at least one represented movement",
        ));
    }
    for id in &affected {
        quad_edit::eligible_quad(source, &source.faces[id], true)?;
        quad_edit::eligible_quad(&mesh, &mesh.faces[id], true)?;
        for triangle in face_triangles(source, &source.faces[id])? {
            let before = triangle.map(|i| source.vertices[&source.faces[id].vertices[i]]);
            let after = triangle.map(|i| mesh.vertices[&mesh.faces[id].vertices[i]]);
            if dot(
                cross(sub(before[1], before[0]), sub(before[2], before[0])),
                cross(sub(after[1], after[0]), sub(after[2], after[0])),
            ) <= 0.
            {
                return Err(unsupported(
                    "profile row would invert or collapse a source triangle",
                ));
            }
        }
    }
    for &v in rails.keys() {
        let incident = affected
            .iter()
            .filter(|id| source.faces[id].vertices.contains(&v))
            .copied()
            .collect::<Vec<_>>();
        let scale = features[&v].min(quad_support_rows::feature_scale(&mesh, &incident)?);
        if boundary_extrude::represented(precise[&v], scale)? != mesh.vertices[&v] {
            return Err(unsupported(
                "profile row failed final represented-feature audit",
            ));
        }
    }
    quad_patch_replace::audit_distance(source, &affected, &mesh, &affected, p.max_distance)?;
    let provenance = affected.iter().map(|id| (*id, vec![*id])).collect();
    let mut plan = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([("faces".into(), affected)]),
        provenance,
    )?;
    plan.vertex_roles.insert("row".into(), row.clone());
    plan.vertex_roles.insert("moved".into(), moved);
    plan.vertex_roles.insert(
        "pinned".into(),
        row.iter().filter(|v| pins.contains(v)).copied().collect(),
    );
    let mut ordered_edges = row
        .windows(2)
        .map(|pair| {
            *source
                .edges
                .iter()
                .find(|(_, e)| key(e.vertices) == key([pair[0], pair[1]]))
                .unwrap()
                .0
        })
        .collect::<Vec<_>>();
    if p.cyclic.is_some() {
        ordered_edges.push(
            *source
                .edges
                .iter()
                .find(|(_, e)| key(e.vertices) == key([*row.last().unwrap(), row[0]]))
                .unwrap()
                .0,
        );
    }
    plan.edge_roles.insert("row".into(), ordered_edges);
    Ok(plan)
}
