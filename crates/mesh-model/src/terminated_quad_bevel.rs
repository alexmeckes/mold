//! Progressive all-quad bevel endings with explicitly placed 5/3 pole pairs.
use super::*;

/// An inward arclength or an exact source-chain vertex anchor.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(untagged, deny_unknown_fields)]
pub enum Pole<T, S> {
    Distance(S),
    Vertex { vertex: T },
}
impl From<f64> for Pole<VertexId, f64> {
    fn from(distance: f64) -> Self {
        Self::Distance(distance)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub width: f64,
    pub profile: Vec<[f64; 2]>,
    pub start_length: f64,
    pub end_length: f64,
    /// Inward arclength or source-chain vertex of each valence-five pole.
    /// Its paired valence-three pole occupies the next inward source station.
    pub start_poles: Vec<Pole<VertexId, f64>>,
    pub end_poles: Vec<Pole<VertexId, f64>>,
}

pub fn build(
    source: &PolyMesh,
    edges: &[EdgeId],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    if source.edges.len() > 32768 {
        return Err(unsupported(
            "terminated quad bevel exceeds 32768 source edges",
        ));
    }
    boundary_extrude::source_budget(source)?;
    let samples = params.profile.len();
    if !(3..=17).contains(&samples) || samples % 2 != 1 {
        return Err(invalid(
            "terminated quad bevel requires an odd 3..17 profile samples",
        ));
    }
    let (row, closed) = quad_chain_bevel::ordered(source, edges)?;
    if closed {
        return Err(unsupported("terminated quad bevel requires an open chain"));
    }
    let mut distances = vec![0.];
    for pair in row.windows(2) {
        let a = source.vertices[&pair[0]].map(f64::from);
        let b = source.vertices[&pair[1]].map(f64::from);
        let length = a
            .iter()
            .zip(b)
            .map(|(a, b)| (*a - b).powi(2))
            .sum::<f64>()
            .sqrt();
        distances.push(distances.last().unwrap() + length);
    }
    let total = *distances.last().unwrap();
    if !params.start_length.is_finite()
        || !params.end_length.is_finite()
        || params.start_length <= 0.
        || params.end_length <= 0.
        || params.start_length + params.end_length > total
    {
        return Err(invalid(
            "terminated quad bevel transition lengths must be positive finite and sum to at most chain arclength",
        ));
    }
    let resolve = |poles: &[Pole<VertexId, f64>],
                   length: f64,
                   end: bool|
     -> Result<Vec<usize>, ModelError> {
        if poles.len() != (samples - 3) / 2 {
            return Err(invalid(
                "terminated quad bevel needs (profile_samples-3)/2 pole distances per end",
            ));
        }
        let inward = if end {
            distances
                .iter()
                .rev()
                .map(|d| total - d)
                .collect::<Vec<_>>()
        } else {
            distances.clone()
        };
        let mut indices = Vec::new();
        for pole in poles {
            let (i, distance) = match pole {
                Pole::Distance(distance) => {
                    let matches = inward
                        .iter()
                        .enumerate()
                        .filter_map(|(i, d)| ((*d - *distance).abs() <= total * 1e-12).then_some(i))
                        .collect::<Vec<_>>();
                    if matches.len() != 1 {
                        return Err(unsupported(
                            "terminated quad bevel pole distances must uniquely match existing source stations",
                        ));
                    }
                    (matches[0], *distance)
                }
                Pole::Vertex { vertex } => {
                    let index = row.iter().position(|v| v == vertex).ok_or_else(|| {
                        unsupported(
                            "terminated quad bevel pole vertex must belong to the selected chain",
                        )
                    })?;
                    let i = if end { row.len() - 1 - index } else { index };
                    (i, inward[i])
                }
            };
            if !distance.is_finite() || distance <= 0. || distance >= length {
                return Err(invalid(
                    "terminated quad bevel poles must lie strictly inside their transition length",
                ));
            }
            // Keep one regular quad row between pairs, and retain both tip and
            // full-width rows; pole pairs never coincide or cross either end.
            if i < 2
                || i + 2 >= row.len()
                || inward[i + 1] > length
                || indices.last().is_some_and(|previous| i < *previous + 2)
            {
                return Err(unsupported(
                    "terminated quad bevel pole pairs require a preceding row, an inward station within the transition, and two-station spacing",
                ));
            }
            indices.push(i);
        }
        Ok(indices)
    };
    let start = resolve(&params.start_poles, params.start_length, false)?;
    let end = resolve(&params.end_poles, params.end_length, true)?;
    let n = row.len();
    if let (Some(a), Some(b)) = (start.last(), end.last())
        && a + 1 >= n - 2 - b
    {
        return Err(unsupported(
            "terminated quad bevel needs two full-profile stations between opposed pole pairs",
        ));
    }
    let center = samples / 2;
    let active = (0..n)
        .map(|i| {
            if i == 0 || i + 1 == n {
                return vec![center];
            }
            let a = 3 + 2 * start.iter().filter(|p| i > **p).count();
            let b = 3 + 2 * end.iter().filter(|p| n - 1 - i > **p).count();
            let count = a.min(b);
            let removed = (samples - count) / 2;
            (0..samples)
                .filter(|j| {
                    *j == 0 || *j + 1 == samples || *j == center || j.abs_diff(center) > removed
                })
                .collect()
        })
        .collect::<Vec<Vec<usize>>>();
    if active
        .windows(2)
        .any(|p| p[0].len().abs_diff(p[1].len()) > 2)
        || !active.iter().any(|a| a.len() == samples)
    {
        return Err(unsupported(
            "terminated quad bevel end regions need a full-profile station between the pole sequences",
        ));
    }
    let widths = distances
        .iter()
        .map(|d| {
            params.width
                * (d / params.start_length)
                    .min((total - d) / params.end_length)
                    .min(1.)
        })
        .collect();
    let mut result = quad_chain_bevel::build_with_controls(
        source,
        edges,
        &quad_chain_bevel::Params {
            width: params.width,
            profile: params.profile.clone(),
        },
        Some(&controlled_quad_bevel::Resolved {
            widths,
            capped: false,
            quad_ends: false,
            active_samples: Some(active),
        }),
    )?;
    // Profile-center role is present at every station, including both retained tips.
    let centers = result.vertex_roles[&format!("profile_{center}")].clone();
    let five = start
        .iter()
        .map(|i| centers[*i])
        .chain(end.iter().map(|i| centers[n - 1 - *i]))
        .collect();
    let three = start
        .iter()
        .map(|i| centers[*i + 1])
        .chain(end.iter().map(|i| centers[n - 2 - *i]))
        .collect();
    result.vertex_roles.insert("poles_five".into(), five);
    result.vertex_roles.insert("poles_three".into(), three);
    result.vertex_roles.insert("start".into(), vec![row[0]]);
    result.vertex_roles.insert("end".into(), vec![row[n - 1]]);
    result.vertex_roles.insert("width_stations".into(), vec![]);
    let termination_faces = result.output_roles["bevel"]
        .iter()
        .filter(|id| {
            let face = &result.topology.faces[id];
            face.vertices.iter().any(|v| {
                result.vertex_roles["poles_five"].contains(v)
                    || result.vertex_roles["poles_three"].contains(v)
            })
        })
        .copied()
        .chain(result.output_roles["tips"].iter().copied())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    result
        .output_roles
        .insert("transitions".into(), termination_faces);
    Ok(result)
}
