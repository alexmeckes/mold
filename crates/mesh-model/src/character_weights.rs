//! Bounded weight brushes and explicit posed-target corrective inversion.
use crate::{
    character_skin::{self as skin, *},
    *,
};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WeightNormalization {
    /// Scale only unlocked influences into the mass remaining after exact locks.
    NormalizeUnlocked,
    /// Reject a candidate whose total differs from one by more than 1e-6.
    RequireUnit,
}
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WeightPaint {
    pub seeds: Vec<u32>,
    pub radius: f32,
    pub bone: u32,
    pub target_weight: f32,
    pub strength: f32,
    pub locked_bones: Vec<u32>,
    pub normalization: WeightNormalization,
}
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WeightSmooth {
    pub vertices: Vec<u32>,
    pub factor: f32,
    pub iterations: u32,
    pub locked_bones: Vec<u32>,
    pub normalization: WeightNormalization,
}
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WeightMirrorPair {
    pub source: u32,
    pub target: u32,
}
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WeightMirror {
    /// Explicit geometric correspondence; all reads use the original definition.
    pub pairs: Vec<WeightMirrorPair>,
    /// Every positive source bone used by a pair must have an explicit mapping.
    #[serde(deserialize_with = "deserialize_bone_map")]
    pub bone_map: BTreeMap<u32, u32>,
    pub locked_bones: Vec<u32>,
    pub normalization: WeightNormalization,
}
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PosedTarget {
    pub vertex: u32,
    pub position: [f32; 3],
}
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CorrectiveRequest {
    pub name: String,
    pub targets: Vec<PosedTarget>,
    /// Infinity-norm condition bound, finite in 1..=1e6.
    pub max_condition_number: f64,
    /// Absolute represented-position reconstruction error, positive and <=1.
    pub max_reconstruction_error: f64,
}
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CorrectiveResult {
    pub definition: Definition,
    pub max_reconstruction_error: f64,
    pub max_condition_number: f64,
    pub pose_report: PoseReport,
}
// Internally tagged requests buffer JSON object keys as strings. Decode these
// explicitly rather than depending on serde_json's direct numeric-key adapter.
fn deserialize_bone_map<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<BTreeMap<u32, u32>, D::Error> {
    let entries = BTreeMap::<String, u32>::deserialize(d)?;
    let mut out = BTreeMap::new();
    for (key, target) in entries {
        let bone = key.parse::<u32>().map_err(serde::de::Error::custom)?;
        if key != bone.to_string() {
            return Err(serde::de::Error::custom(
                "bone map keys must be canonical unsigned decimals",
            ));
        }
        out.insert(bone, target);
    }
    Ok(out)
}
fn locks(d: &Definition, values: &[u32]) -> Result<BTreeSet<u32>, ModelError> {
    let out: BTreeSet<_> = values.iter().copied().collect();
    if out.len() != values.len() || out.iter().any(|&b| b as usize >= d.bones.len()) {
        return Err(invalid("locked bones must be unique live bone indices"));
    }
    Ok(out)
}
fn selected(d: &Definition, values: &[u32]) -> Result<BTreeSet<usize>, ModelError> {
    let out: BTreeSet<_> = values.iter().map(|&v| v as usize).collect();
    if out.is_empty()
        || out.len() > 32_768
        || out.len() != values.len()
        || out.iter().any(|&v| v >= d.weights.len())
    {
        return Err(invalid(
            "weight selection requires 1..32768 unique live ordered vertex indices",
        ));
    }
    Ok(out)
}
fn map(w: &[Influence]) -> BTreeMap<u32, f64> {
    w.iter().map(|v| (v.bone, f64::from(v.weight))).collect()
}
fn finish(
    old: &[Influence],
    mut values: BTreeMap<u32, f64>,
    locks: &BTreeSet<u32>,
    normalization: WeightNormalization,
) -> Result<Vec<Influence>, ModelError> {
    values.retain(|bone, _| !locks.contains(bone));
    let locked: Vec<_> = old
        .iter()
        .filter(|v| locks.contains(&v.bone))
        .cloned()
        .collect();
    let locked_sum: f64 = locked.iter().map(|v| f64::from(v.weight)).sum();
    if values.values().any(|v| !v.is_finite() || *v < 0.) {
        return Err(invalid("weight brush produced invalid weights"));
    }
    values.retain(|_, v| *v > 0.);
    let sum: f64 = values.values().sum();
    match normalization {
        WeightNormalization::NormalizeUnlocked => {
            let mass = (1. - locked_sum).max(0.);
            if sum == 0. && mass > 1e-6 {
                return Err(invalid("normalization has no unlocked positive influence"));
            }
            if sum > 0. {
                for v in values.values_mut() {
                    *v *= mass / sum;
                }
            }
        }
        WeightNormalization::RequireUnit => {
            if (locked_sum + sum - 1.).abs() > 1e-6 {
                return Err(invalid("weight brush requires explicit unit total"));
            }
        }
    }
    values.retain(|_, v| *v > 0.);
    if locked.len() + values.len() > MAX_INFLUENCES {
        return Err(invalid(
            "weight brush exceeds four influences; no implicit pruning",
        ));
    }
    let mut out = locked;
    for (bone, value) in values {
        let weight = value as f32;
        if weight == 0. || !weight.is_finite() {
            return Err(unsupported("weight brush influence is unresolved in f32"));
        }
        out.push(Influence { bone, weight });
    }
    out.sort_by_key(|v| v.bone);
    if out.is_empty() || out.len() > MAX_INFLUENCES {
        return Err(invalid(
            "weight brush exceeds four influences; no implicit pruning",
        ));
    }
    Ok(out)
}
fn graph(source: &PolyMesh) -> Result<Vec<Vec<(usize, f64)>>, ModelError> {
    if source.vertices.len() > 16384 || source.edges.len() > 32768 {
        return Err(unsupported(
            "weight brush graph budget 16384 vertices/32768 edges",
        ));
    }
    let ids: BTreeMap<_, _> = source
        .vertices
        .keys()
        .enumerate()
        .map(|(i, v)| (*v, i))
        .collect();
    let mut out = vec![vec![]; ids.len()];
    for e in source.edges.values() {
        let [a, b] = e.vertices.map(|v| ids[&v]);
        let delta = sub(
            source.vertices[&e.vertices[0]],
            source.vertices[&e.vertices[1]],
        );
        let length = dot(delta, delta).sqrt();
        out[a].push((b, length));
        out[b].push((a, length));
    }
    for neighbors in &mut out {
        neighbors.sort_by_key(|v| v.0);
    }
    Ok(out)
}
pub fn paint_weights(
    source: &PolyMesh,
    revision: u64,
    d: &Definition,
    p: &WeightPaint,
) -> Result<Definition, ModelError> {
    skin::validate(source, revision, d)?;
    let seeds = selected(d, &p.seeds)?;
    let locks = locks(d, &p.locked_bones)?;
    if p.bone as usize >= d.bones.len()
        || locks.contains(&p.bone)
        || !p.radius.is_finite()
        || p.radius <= 0.
        || p.radius > 1e6
        || !p.target_weight.is_finite()
        || !(0. ..=1.).contains(&p.target_weight)
        || !p.strength.is_finite()
        || !(0. ..=1.).contains(&p.strength)
    {
        return Err(invalid(
            "paint requires unlocked live bone, positive radius <=1e6 and unit target/strength",
        ));
    }
    let graph = graph(source)?;
    let mut distance = vec![f64::INFINITY; graph.len()];
    let mut queue = std::collections::BinaryHeap::new();
    for seed in seeds {
        distance[seed] = 0.;
        queue.push((std::cmp::Reverse(0u64), std::cmp::Reverse(seed)));
    }
    while let Some((std::cmp::Reverse(bits), std::cmp::Reverse(v))) = queue.pop() {
        let current = f64::from_bits(bits);
        if current > distance[v] {
            continue;
        }
        for &(neighbor, length) in &graph[v] {
            let next = current + length;
            if next < distance[neighbor] && next < f64::from(p.radius) {
                distance[neighbor] = next;
                queue.push((
                    std::cmp::Reverse(next.to_bits()),
                    std::cmp::Reverse(neighbor),
                ));
            }
        }
    }
    let mut out = d.clone();
    for (i, distance) in distance
        .into_iter()
        .enumerate()
        .filter(|(_, v)| *v < f64::from(p.radius))
    {
        let alpha = f64::from(p.strength) * (1. - distance / f64::from(p.radius));
        if alpha == 0. {
            continue;
        }
        let mut values = map(&d.weights[i]);
        let value = values.entry(p.bone).or_default();
        *value += alpha * (f64::from(p.target_weight) - *value);
        if matches!(p.normalization, WeightNormalization::NormalizeUnlocked) {
            let desired = *value;
            let locked_sum: f64 = d.weights[i]
                .iter()
                .filter(|v| locks.contains(&v.bone))
                .map(|v| f64::from(v.weight))
                .sum();
            if desired > 1. - locked_sum {
                return Err(invalid(
                    "painted target weight exceeds mass available after locks",
                ));
            }
            let remaining = (1. - locked_sum - desired).max(0.);
            let other_sum: f64 = values
                .iter()
                .filter(|(bone, _)| **bone != p.bone && !locks.contains(bone))
                .map(|(_, v)| v)
                .sum();
            if other_sum == 0. && remaining > 1e-6 {
                return Err(invalid("paint has no unlocked support for remaining mass"));
            }
            for (bone, value) in &mut values {
                if *bone != p.bone && !locks.contains(bone) {
                    *value = if other_sum > 0. {
                        *value * remaining / other_sum
                    } else {
                        0.
                    };
                }
            }
            out.weights[i] = finish(
                &d.weights[i],
                values,
                &locks,
                WeightNormalization::RequireUnit,
            )?;
        } else {
            out.weights[i] = finish(&d.weights[i], values, &locks, p.normalization)?;
        }
    }
    skin::validate(source, revision, &out)?;
    Ok(out)
}
pub fn smooth_weights(
    source: &PolyMesh,
    revision: u64,
    d: &Definition,
    p: &WeightSmooth,
) -> Result<Definition, ModelError> {
    skin::validate(source, revision, d)?;
    let selected = selected(d, &p.vertices)?;
    let locks = locks(d, &p.locked_bones)?;
    if !p.factor.is_finite()
        || !(0. ..=1.).contains(&p.factor)
        || p.iterations == 0
        || p.iterations > 32
    {
        return Err(invalid("weight smooth factor in 0..1, iterations in 1..32"));
    }
    let graph = graph(source)?;
    let mut out = d.clone();
    for _ in 0..p.iterations {
        let previous = out.weights.clone();
        for &i in &selected {
            if graph[i].is_empty() {
                continue;
            }
            let mut values = map(&previous[i]);
            for value in values.values_mut() {
                *value *= 1. - f64::from(p.factor);
            }
            for &(neighbor, _) in &graph[i] {
                for influence in &previous[neighbor] {
                    *values.entry(influence.bone).or_default() +=
                        f64::from(p.factor) * f64::from(influence.weight) / graph[i].len() as f64;
                }
            }
            out.weights[i] = finish(&previous[i], values, &locks, p.normalization)?;
        }
    }
    skin::validate(source, revision, &out)?;
    Ok(out)
}
pub fn mirror_weights(
    source: &PolyMesh,
    revision: u64,
    d: &Definition,
    p: &WeightMirror,
) -> Result<Definition, ModelError> {
    skin::validate(source, revision, d)?;
    let locks = locks(d, &p.locked_bones)?;
    selected(d, &p.pairs.iter().map(|v| v.target).collect::<Vec<_>>())?;
    if p.bone_map.is_empty()
        || p.bone_map
            .iter()
            .any(|(&a, &b)| a as usize >= d.bones.len() || b as usize >= d.bones.len())
        || p.bone_map.values().collect::<BTreeSet<_>>().len() != p.bone_map.len()
    {
        return Err(invalid(
            "mirror requires a nonempty injective explicit live bone map",
        ));
    }
    let mut out = d.clone();
    for pair in &p.pairs {
        let weights = d
            .weights
            .get(pair.source as usize)
            .ok_or_else(|| invalid("mirror source vertex is missing"))?;
        let mut values = BTreeMap::new();
        for influence in weights {
            let bone = *p
                .bone_map
                .get(&influence.bone)
                .ok_or_else(|| invalid("mirror source influence lacks explicit bone mapping"))?;
            values.insert(bone, f64::from(influence.weight));
        }
        out.weights[pair.target as usize] = finish(
            &d.weights[pair.target as usize],
            values,
            &locks,
            p.normalization,
        )?;
    }
    skin::validate(source, revision, &out)?;
    Ok(out)
}
fn matrix_vector(a: [[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
    a.map(|row| dot(row, v))
}
fn infinity_norm(a: [[f64; 3]; 3]) -> f64 {
    a.map(|row| row.iter().map(|x| x.abs()).sum::<f64>())
        .into_iter()
        .fold(0., f64::max)
}
fn inverse(a: [[f64; 3]; 3], bound: f64) -> Result<([[f64; 3]; 3], f64), ModelError> {
    let cofactors = [cross(a[1], a[2]), cross(a[2], a[0]), cross(a[0], a[1])];
    let det = dot(a[0], cofactors[0]);
    if !det.is_finite() || det.abs() < 1e-15 {
        return Err(unsupported("corrective blended LBS matrix is singular"));
    }
    let inv = std::array::from_fn(|i| std::array::from_fn(|j| cofactors[j][i] / det));
    let condition = infinity_norm(a) * infinity_norm(inv);
    if !condition.is_finite() || condition > bound {
        return Err(unsupported(
            "corrective blended LBS matrix is ill-conditioned",
        ));
    }
    Ok((inv, condition))
}
/// Solve an additive new target at unit weight with all existing morphs retained
/// at their requested pose weights. Existing target names reject to avoid ambiguous
/// replacement semantics. Targets omitted by the request receive zero delta.
pub fn corrective_from_pose(
    source: &PolyMesh,
    revision: u64,
    d: &Definition,
    pose: &Pose,
    p: &CorrectiveRequest,
) -> Result<CorrectiveResult, ModelError> {
    skin::validate(source, revision, d)?;
    skin::validate_pose(d, pose)?;
    if d.morph_targets.iter().any(|m| m.name == p.name) || pose.morph_weights.contains_key(&p.name)
    {
        return Err(invalid(
            "corrective requires a new morph name absent from the pose",
        ));
    }
    if !p.max_condition_number.is_finite()
        || !(1. ..=1e6).contains(&p.max_condition_number)
        || !p.max_reconstruction_error.is_finite()
        || p.max_reconstruction_error <= 0.
        || p.max_reconstruction_error > 1.
    {
        return Err(invalid(
            "corrective requires condition bound 1..1e6 and error bound in (0,1]",
        ));
    }
    selected(d, &p.targets.iter().map(|t| t.vertex).collect::<Vec<_>>())?;
    let frames = skin::skin_frames(d, pose);
    let positions: Vec<_> = source.vertices.values().copied().collect();
    let mut deltas = vec![];
    let mut max_condition = 0f64;
    for target in &p.targets {
        if target
            .position
            .iter()
            .any(|x| !x.is_finite() || x.abs() > 1e6)
        {
            return Err(invalid(
                "corrective target positions require finite coordinates within 1e6",
            ));
        }
        let i = target.vertex as usize;
        let mut matrix = [[0.; 3]; 3];
        let mut translation = [0.; 3];
        for influence in &d.weights[i] {
            let frame = &frames[influence.bone as usize];
            for (row, translation) in translation.iter_mut().enumerate() {
                *translation += f64::from(influence.weight) * frame.translation[row];
                for (column, value) in matrix[row].iter_mut().enumerate() {
                    *value += f64::from(influence.weight) * frame.rotation[row][column];
                }
            }
        }
        let (inverse, condition) = inverse(matrix, p.max_condition_number)?;
        max_condition = max_condition.max(condition);
        let rhs = std::array::from_fn(|k| f64::from(target.position[k]) - translation[k]);
        let desired_rest = matrix_vector(inverse, rhs);
        let mut previous = positions[i].map(f64::from);
        for m in &d.morph_targets {
            let weight = f64::from(pose.morph_weights.get(&m.name).copied().unwrap_or(0.));
            if let Some(delta) = m.deltas.iter().find(|delta| delta.vertex == target.vertex) {
                for (k, coordinate) in previous.iter_mut().enumerate() {
                    *coordinate += weight * f64::from(delta.offset[k]);
                }
            }
        }
        let offset = std::array::from_fn(|k| (desired_rest[k] - previous[k]) as f32);
        if offset != [0.; 3] {
            deltas.push(MorphDelta {
                vertex: target.vertex,
                offset,
            });
        }
    }
    let definition = skin::set_morph(
        source,
        revision,
        d,
        MorphTarget {
            name: p.name.clone(),
            deltas,
        },
    )?;
    let mut check_pose = pose.clone();
    check_pose.morph_weights.insert(p.name.clone(), 1.);
    // Independent forward reconstruction uses the canonical public deformation
    // path, including existing morphs, f32 placement and geometry diagnostics.
    let reconstructed = skin::deform(source, revision, &definition, &check_pose)?;
    let maximum = p
        .targets
        .iter()
        .map(|target| {
            let delta = sub(
                reconstructed.positions[target.vertex as usize],
                target.position,
            );
            dot(delta, delta).sqrt()
        })
        .fold(0., f64::max);
    if maximum > p.max_reconstruction_error {
        return Err(unsupported(
            "corrective forward reconstruction exceeds requested tolerance",
        ));
    }
    Ok(CorrectiveResult {
        definition,
        max_reconstruction_error: maximum,
        max_condition_number: max_condition,
        pose_report: reconstructed.report,
    })
}
