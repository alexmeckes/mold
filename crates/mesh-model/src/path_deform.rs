//! Topology-preserving deformation onto an explicit sampled open path.
//! Longitudinal distances refer to polyline chords. At a station the outgoing
//! segment frame applies (the final endpoint uses the incoming frame).
use super::*;

type Point = [f64; 3];
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PathLengthPolicy {
    Stretch,
    PreserveDistance,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PathDeformParams {
    pub path: Vec<Point>,
    pub anchor: Point,
    pub source_forward: Point,
    pub source_up: Point,
    pub target_up: Point,
    pub source_domain: [f64; 2],
    pub length_policy: PathLengthPolicy,
}
fn subtract(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}
fn unit(v: Point) -> Result<Point, ModelError> {
    let n = v[0].hypot(v[1]).hypot(v[2]);
    if v.iter().any(|x| !x.is_finite()) || !n.is_finite() || n <= 1e-12 {
        return Err(invalid(
            "path deformation requires finite nonzero frame axes",
        ));
    }
    Ok(v.map(|x| x / n))
}
fn up_axis(up: Point, forward: Point) -> Result<Point, ModelError> {
    let up = unit(up)?;
    let d = dot(up, forward);
    unit(std::array::from_fn(|i| up[i] - d * forward[i]))
}
pub(crate) fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    p: &PathDeformParams,
) -> Result<OperationPlan, ModelError> {
    if faces.len() > 65536 {
        return Err(unsupported(
            "path deformation supports at most 65536 selected faces",
        ));
    }
    let (selected, vertices) = repetition::complete_selection(source, faces)?;
    let path = authored_path::Path {
        points: p.path.clone(),
    };
    let length = authored_path::validate(&path)?;
    let [start, end] = p.source_domain;
    if p.anchor.iter().any(|x| !x.is_finite())
        || !start.is_finite()
        || !end.is_finite()
        || end <= start
        || !(end - start).is_finite()
    {
        return Err(invalid(
            "path deformation requires a finite anchor and increasing source domain",
        ));
    }
    if matches!(p.length_policy, PathLengthPolicy::PreserveDistance) && end - start > length {
        return Err(invalid(
            "preserve-distance source domain exceeds sampled path length",
        ));
    }
    let forward = unit(p.source_forward)?;
    let up = up_axis(p.source_up, forward)?;
    let right = cross(up, forward);
    let mut distances = vec![0.];
    let mut tangents = Vec::new();
    for pair in p.path.windows(2) {
        let delta = subtract(pair[1], pair[0]);
        tangents.push(unit(delta)?);
        distances.push(distances.last().unwrap() + delta[0].hypot(delta[1]).hypot(delta[2]));
    }
    let mut ups = vec![up_axis(p.target_up, tangents[0])?];
    for i in 1..tangents.len() {
        let a = tangents[i - 1];
        let b = tangents[i];
        let c = dot(a, b).clamp(-1., 1.);
        if c <= -1. + 1e-10 {
            return Err(invalid(
                "path deformation cannot transport a reversing frame",
            ));
        }
        let v = cross(a, b);
        let first = cross(v, ups[i - 1]);
        let second = cross(v, first);
        ups.push(up_axis(
            std::array::from_fn(|k| ups[i - 1][k] + first[k] + second[k] / (1. + c)),
            b,
        )?);
    }
    let mut mesh = source.clone();
    let mut rotations = BTreeMap::new();
    for &id in &vertices {
        let delta = subtract(source.vertices[&id].map(f64::from), p.anchor);
        let longitudinal = dot(delta, forward);
        if longitudinal < start || longitudinal > end {
            return Err(invalid(
                "selected vertex lies outside frozen source longitudinal domain",
            ));
        }
        let distance = match p.length_policy {
            PathLengthPolicy::Stretch => (longitudinal - start) / (end - start) * length,
            PathLengthPolicy::PreserveDistance => longitudinal - start,
        };
        let segment = distances
            .partition_point(|d| *d <= distance)
            .saturating_sub(1)
            .min(tangents.len() - 1);
        let f = tangents[segment];
        let u = ups[segment];
        let r = cross(u, f);
        let center = if distance == 0. {
            p.path[0]
        } else if distance == length {
            *p.path.last().unwrap()
        } else {
            std::array::from_fn(|k| p.path[segment][k] + (distance - distances[segment]) * f[k])
        };
        let position: Point =
            std::array::from_fn(|k| center[k] + dot(delta, up) * u[k] + dot(delta, right) * r[k]);
        let represented = position.map(|x| x as f32);
        if represented
            .iter()
            .zip(position)
            .any(|(&a, b)| !a.is_finite() || (b != 0. && a == 0.))
        {
            return Err(invalid(
                "path deformation exceeds represented f32 precision range",
            ));
        }
        mesh.vertices.insert(id, represented);
        rotations.insert(
            id,
            std::array::from_fn::<_, 3, _>(|i| {
                std::array::from_fn::<_, 3, _>(|j| {
                    r[i] * right[j] + u[i] * up[j] + f[i] * forward[j]
                })
            }),
        );
    }
    // Audit every represented source triangle in the transported local frame.
    // This intentionally rejects overly coarse bends rather than adding triangles.
    for id in &selected {
        let face = &source.faces[id];
        for t in face_triangles(source, face)? {
            let ids = t.map(|i| face.vertices[i]);
            let old = ids.map(|v| source.vertices[&v]);
            let new = ids.map(|v| mesh.vertices[&v]);
            let old_normal = cross(sub(old[1], old[0]), sub(old[2], old[0]));
            let new_normal = cross(sub(new[1], new[0]), sub(new[2], new[0]));
            for vertex in ids {
                let rotated = rotations[&vertex].map(|row| dot(row, old_normal));
                if dot(rotated, new_normal)
                    <= 1e-12
                        * dot(old_normal, old_normal).sqrt()
                        * dot(new_normal, new_normal).sqrt()
                {
                    return Err(invalid(
                        "path deformation folds or reverses a represented triangle",
                    ));
                }
            }
        }
    }
    validate(&mesh)?;
    let mut plan = game::explicit_plan(
        source,
        mesh,
        BTreeMap::from([("target".into(), selected.iter().copied().collect())]),
    )?;
    plan.vertex_roles
        .insert("target".into(), vertices.iter().copied().collect());
    plan.edge_roles.insert(
        "target".into(),
        source
            .edges
            .iter()
            .filter(|(_, e)| e.vertices.iter().all(|v| vertices.contains(v)))
            .map(|(&id, _)| id)
            .collect(),
    );
    plan.provenance
        .extend(selected.into_iter().map(|id| (id, vec![id])));
    Ok(plan)
}
