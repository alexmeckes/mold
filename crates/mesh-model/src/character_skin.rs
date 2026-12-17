//! Bounded editable linear-blend skinning. Bindings are revision/content scoped;
//! deformation produces a derived triangle snapshot and never changes the cage.
use crate::{assembly::Frame, *};
use serde_json::{Value, json};

pub const MAX_BONES: usize = 256;
pub const MAX_INFLUENCES: usize = 4;
pub const MAX_MORPHS: usize = 64;
pub const MAX_KEYS: usize = 1024;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub source_revision: u64,
    pub vertex_count: usize,
    pub topology_fingerprint: String,
    pub rest_fingerprint: String,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Bone {
    pub name: String,
    /// Parents precede children; multiple roots are allowed.
    pub parent: Option<u32>,
    pub rest_local: Frame,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Influence {
    pub bone: u32,
    pub weight: f32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MorphDelta {
    pub vertex: u32,
    pub offset: [f32; 3],
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MorphTarget {
    pub name: String,
    pub deltas: Vec<MorphDelta>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Pose {
    /// Absolute local transforms; empty means all rest transforms.
    #[serde(default)]
    pub local_transforms: Vec<Frame>,
    #[serde(default)]
    pub morph_weights: BTreeMap<String, f32>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PoseKey {
    pub time: f32,
    pub pose: Pose,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Clip {
    pub name: String,
    /// Discrete STEP keys. No continuous-time safety claim.
    pub keys: Vec<PoseKey>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub version: u32,
    pub binding: Binding,
    pub bones: Vec<Bone>,
    /// One normalized set per source vertex in ascending VertexId order.
    pub weights: Vec<Vec<Influence>>,
    #[serde(default)]
    pub morph_targets: Vec<MorphTarget>,
    #[serde(default)]
    pub clips: Vec<Clip>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WeightEdit {
    pub vertex: u32,
    pub influences: Vec<Influence>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct PoseReport {
    pub triangle_count: usize,
    pub collapsed_triangles: Vec<usize>,
    /// Relative to the skinned rest normal, not a fixed world-space normal.
    pub reversed_triangles: Vec<usize>,
    pub undefined_orientation_triangles: Vec<usize>,
    /// Max(max(posed/rest, rest/posed)) across represented triangle edges.
    /// None when an edge collapses.
    pub max_edge_stretch: Option<f64>,
    pub closed_oriented_topology: bool,
    pub rest_signed_volume: f64,
    pub posed_signed_volume: f64,
    /// Exact represented-f32 contact audit, capped at 64 diagnostics.
    pub intersections: Vec<spatial::IntersectionDiagnostic>,
    pub intersection_check_error: Option<String>,
    pub geometry_valid: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Deformed {
    pub positions: Vec<[f32; 3]>,
    pub triangles: Vec<[u32; 3]>,
    pub corner_normals: Vec<[[f32; 3]; 3]>,
    pub corner_uvs: Vec<[[f32; 2]; 3]>,
    pub corner_uv1: Vec<[[f32; 2]; 3]>,
    pub corner_colors: Vec<[[f32; 4]; 3]>,
    pub materials: Vec<u32>,
    pub report: PoseReport,
}
fn valid_name(s: &str) -> Result<(), ModelError> {
    if s.is_empty() || s.len() > 128 || s.chars().any(char::is_control) {
        return Err(invalid("character names require 1..128 non-control bytes"));
    }
    Ok(())
}
fn fingerprint(bytes: &[u8]) -> String {
    // Deterministic FNV-1a, an identity guard rather than a cryptographic digest.
    let hash = bytes.iter().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
    });
    format!("fnv1a64:{hash:016x}")
}
fn binding(source: &PolyMesh, revision: u64) -> Result<Binding, ModelError> {
    if source.vertices.is_empty()
        || source.vertices.len() > 100_000
        || source.faces.is_empty()
        || source.faces.len() > 100_000
        || source.edges.len() > 600_000
        || source.game_attributes.colors.len() > source.faces.len()
        || source.game_attributes.uv1.len() > source.faces.len()
    {
        return Err(unsupported("character source entity/attribute budget"));
    }
    let mut corners = 0usize;
    let mut triangles = 0usize;
    for f in source.faces.values() {
        f.ring_ranges()?;
        corners = corners
            .checked_add(f.vertices.len())
            .ok_or_else(|| unsupported("character corner budget overflow"))?;
        triangles = triangles
            .checked_add(f.vertices.len().saturating_sub(2) + f.hole_starts.len() * 2)
            .ok_or_else(|| unsupported("character triangle budget overflow"))?;
        if corners > 600_000 || triangles > 200_000 {
            return Err(unsupported(
                "character source budget: 600000 corners, 200000 triangles",
            ));
        }
        if f.corner_uvs.len() != f.vertices.len()
            || f.vertices.iter().any(|v| !source.vertices.contains_key(v))
        {
            return Err(invalid(
                "character source requires live face vertices and matching corner UVs",
            ));
        }
    }
    if source
        .vertices
        .values()
        .flatten()
        .any(|x| !x.is_finite() || x.abs() > 1e6)
    {
        return Err(invalid(
            "character source coordinates must be finite and within 1e6",
        ));
    }
    if source.vertices.is_empty() || source.faces.is_empty() || source.vertices.len() > 100_000 {
        return Err(invalid(
            "character requires a nonempty cage with <=100000 vertices",
        ));
    }
    crate::validate(source)?;
    let t = triangulate(source)?;
    if t.mesh.triangles.len() > 200_000 {
        return Err(unsupported("character triangle budget 200000"));
    }
    let mut bytes = vec![];
    for v in source.vertices.keys() {
        bytes.extend(v.0.to_le_bytes());
    }
    for (id, f) in &source.faces {
        bytes.extend(id.0.to_le_bytes());
        bytes.extend((f.vertices.len() as u64).to_le_bytes());
        for v in &f.vertices {
            bytes.extend(v.0.to_le_bytes());
        }
        bytes.extend((f.hole_starts.len() as u64).to_le_bytes());
        for s in &f.hole_starts {
            bytes.extend(s.to_le_bytes());
        }
    }
    for tri in &t.mesh.triangles {
        for v in tri {
            bytes.extend(v.to_le_bytes());
        }
    }
    let topology_fingerprint = fingerprint(&bytes);
    let content = serde_json::to_vec(source).map_err(|e| invalid(e.to_string()))?;
    Ok(Binding {
        source_revision: revision,
        vertex_count: source.vertices.len(),
        topology_fingerprint,
        rest_fingerprint: fingerprint(&content),
    })
}
fn normalize(values: &[Influence], bones: usize) -> Result<Vec<Influence>, ModelError> {
    if values.is_empty() || values.len() > MAX_BONES {
        return Err(invalid("influence input requires 1..256 entries"));
    }
    let mut merged = BTreeMap::<u32, f64>::new();
    for v in values {
        if v.bone as usize >= bones || !v.weight.is_finite() || v.weight < 0. {
            return Err(invalid(
                "influences require live bones and finite nonnegative weights",
            ));
        }
        *merged.entry(v.bone).or_default() += f64::from(v.weight);
    }
    merged.retain(|_, v| *v > 0.);
    if merged.is_empty() || merged.len() > MAX_INFLUENCES {
        return Err(invalid(
            "each vertex requires 1..4 positive influences (no implicit pruning)",
        ));
    }
    let total = merged.values().sum::<f64>();
    Ok(merged
        .into_iter()
        .map(|(bone, weight)| Influence {
            bone,
            weight: (weight / total) as f32,
        })
        .collect())
}
/// Creates a new explicit binding and normalizes weights without pruning bones.
pub fn bind(
    source: &PolyMesh,
    revision: u64,
    bones: Vec<Bone>,
    weights: Vec<Vec<Influence>>,
) -> Result<Definition, ModelError> {
    let count = bones.len();
    let d = Definition {
        version: 1,
        binding: binding(source, revision)?,
        bones,
        weights: weights
            .iter()
            .map(|w| normalize(w, count))
            .collect::<Result<_, _>>()?,
        morph_targets: vec![],
        clips: vec![],
    };
    validate(source, revision, &d)?;
    Ok(d)
}
/// Explicitly rebinds unchanged vertex correspondence after rest/revision edits.
/// Topology changes require authored weights or explicit surface transfer.
pub fn rebind(
    source: &PolyMesh,
    revision: u64,
    definition: &Definition,
) -> Result<Definition, ModelError> {
    let b = binding(source, revision)?;
    if b.topology_fingerprint != definition.binding.topology_fingerprint
        || b.vertex_count != definition.binding.vertex_count
    {
        return Err(invalid(
            "rebind topology/correspondence changed; use explicit transfer",
        ));
    }
    let mut d = definition.clone();
    d.binding = b;
    validate(source, revision, &d)?;
    Ok(d)
}
pub(crate) fn validate_pose(d: &Definition, p: &Pose) -> Result<(), ModelError> {
    if !p.local_transforms.is_empty() && p.local_transforms.len() != d.bones.len() {
        return Err(invalid("pose transforms must be empty or cover every bone"));
    }
    for f in &p.local_transforms {
        validate_frame(f)?;
    }
    for (name, w) in &p.morph_weights {
        if !w.is_finite() || w.abs() > 16. || !d.morph_targets.iter().any(|m| &m.name == name) {
            return Err(invalid(
                "pose morph weights require a known target and finite magnitude <=16",
            ));
        }
    }
    Ok(())
}
pub fn validate(source: &PolyMesh, revision: u64, d: &Definition) -> Result<(), ModelError> {
    if d.version != 1 {
        return Err(invalid(
            "unsupported character definition version; expected 1",
        ));
    }
    if binding(source, revision)? != d.binding {
        return Err(invalid(
            "stale character source revision, topology or rest content; explicitly rebind or transfer",
        ));
    }
    if d.bones.is_empty()
        || d.bones.len() > MAX_BONES
        || d.weights.len() != source.vertices.len()
        || d.morph_targets.len() > MAX_MORPHS
        || d.clips.len() > 32
    {
        return Err(invalid("character bone/weight/morph/clip budget or count"));
    }
    let mut names = BTreeSet::new();
    for (i, b) in d.bones.iter().enumerate() {
        valid_name(&b.name)?;
        validate_frame(&b.rest_local)?;
        if !names.insert(&b.name) || b.parent.is_some_and(|p| p as usize >= i) {
            return Err(invalid(
                "bone names must be unique and parents must precede children",
            ));
        }
    }
    for w in &d.weights {
        let norm = normalize(w, d.bones.len())?;
        if norm.len() != w.len()
            || w.windows(2).any(|p| p[0].bone >= p[1].bone)
            || w.iter().any(|v| v.weight <= 0.)
            || (w.iter().map(|v| f64::from(v.weight)).sum::<f64>() - 1.).abs() > 1e-6
        {
            return Err(invalid(
                "stored influences must be unique sorted positive normalized sets of 1..4",
            ));
        }
    }
    names.clear();
    let mut delta_count = 0usize;
    for m in &d.morph_targets {
        valid_name(&m.name)?;
        if !names.insert(&m.name) {
            return Err(invalid("duplicate morph name"));
        }
        let mut vertices = BTreeSet::new();
        delta_count += m.deltas.len();
        if delta_count > 1_000_000 {
            return Err(unsupported("total sparse morph delta budget 1000000"));
        }
        for v in &m.deltas {
            if v.vertex as usize >= d.weights.len()
                || !vertices.insert(v.vertex)
                || v.offset.iter().any(|x| !x.is_finite() || x.abs() > 1e6)
            {
                return Err(invalid(
                    "morph deltas require unique live ordered-vertex indices and finite offsets",
                ));
            }
        }
    }
    names.clear();
    let mut key_count = 0;
    for c in &d.clips {
        valid_name(&c.name)?;
        key_count += c.keys.len();
        if !names.insert(&c.name) || c.keys.is_empty() || key_count > MAX_KEYS {
            return Err(invalid("unique clips require keys; total key budget 1024"));
        }
        for k in &c.keys {
            if !k.time.is_finite() || k.time < 0. {
                return Err(invalid("clip key times must be finite nonnegative"));
            }
            validate_pose(d, &k.pose)?;
        }
        if c.keys.windows(2).any(|k| k[0].time >= k[1].time) {
            return Err(invalid("clip times must increase strictly"));
        }
    }
    Ok(())
}
pub fn edit_weights(
    source: &PolyMesh,
    revision: u64,
    d: &Definition,
    edits: &[WeightEdit],
) -> Result<Definition, ModelError> {
    validate(source, revision, d)?;
    if edits.is_empty() || edits.len() > d.weights.len() {
        return Err(invalid("weight edits require 1..vertex_count entries"));
    }
    let mut out = d.clone();
    let mut seen = BTreeSet::new();
    for e in edits {
        if e.vertex as usize >= d.weights.len() || !seen.insert(e.vertex) {
            return Err(invalid(
                "weight edits require unique live ordered-vertex indices",
            ));
        }
        out.weights[e.vertex as usize] = normalize(&e.influences, d.bones.len())?;
    }
    validate(source, revision, &out)?;
    Ok(out)
}
/// Replace/add one sparse target while retaining the editable source cage.
pub fn set_morph(
    source: &PolyMesh,
    revision: u64,
    d: &Definition,
    target: MorphTarget,
) -> Result<Definition, ModelError> {
    validate(source, revision, d)?;
    let mut out = d.clone();
    if let Some(m) = out.morph_targets.iter_mut().find(|m| m.name == target.name) {
        *m = target;
    } else {
        out.morph_targets.push(target);
    }
    validate(source, revision, &out)?;
    Ok(out)
}
fn validate_frame(f: &Frame) -> Result<(), ModelError> {
    f.validate()?;
    if f.translation.iter().any(|x| x.abs() > 1e6) {
        return Err(invalid("character bone translations must be within 1e6"));
    }
    Ok(())
}
// Canonical character rotations use the same represented quaternion as glTF
// node/animation payloads. Accepted Frame roundoff must not become rest scale.
fn quaternion(frame: &Frame) -> [f32; 4] {
    let r = frame.rotation.map(|row| row.map(f64::from));
    let trace = r[0][0] + r[1][1] + r[2][2];
    let q = if trace > 0. {
        let s = (trace + 1.).sqrt() * 2.;
        [
            (r[2][1] - r[1][2]) / s,
            (r[0][2] - r[2][0]) / s,
            (r[1][0] - r[0][1]) / s,
            0.25 * s,
        ]
    } else if r[0][0] > r[1][1] && r[0][0] > r[2][2] {
        let s = (1. + r[0][0] - r[1][1] - r[2][2]).max(0.).sqrt() * 2.;
        [
            0.25 * s,
            (r[0][1] + r[1][0]) / s,
            (r[0][2] + r[2][0]) / s,
            (r[2][1] - r[1][2]) / s,
        ]
    } else if r[1][1] > r[2][2] {
        let s = (1. + r[1][1] - r[0][0] - r[2][2]).max(0.).sqrt() * 2.;
        [
            (r[0][1] + r[1][0]) / s,
            0.25 * s,
            (r[1][2] + r[2][1]) / s,
            (r[0][2] - r[2][0]) / s,
        ]
    } else {
        let s = (1. + r[2][2] - r[0][0] - r[1][1]).max(0.).sqrt() * 2.;
        [
            (r[0][2] + r[2][0]) / s,
            (r[1][2] + r[2][1]) / s,
            0.25 * s,
            (r[1][0] - r[0][1]) / s,
        ]
    };
    let length = q.iter().map(|x| x * x).sum::<f64>().sqrt();
    q.map(|x| (x / length) as f32)
}
#[derive(Clone)]
pub(crate) struct DFrame {
    pub(crate) translation: [f64; 3],
    pub(crate) rotation: [[f64; 3]; 3],
}
impl DFrame {
    fn from(f: &Frame) -> Self {
        Self {
            translation: f.translation.map(f64::from),
            rotation: {
                let [x, y, z, w] = quaternion(f).map(f64::from);
                [
                    [
                        1. - 2. * (y * y + z * z),
                        2. * (x * y - z * w),
                        2. * (x * z + y * w),
                    ],
                    [
                        2. * (x * y + z * w),
                        1. - 2. * (x * x + z * z),
                        2. * (y * z - x * w),
                    ],
                    [
                        2. * (x * z - y * w),
                        2. * (y * z + x * w),
                        1. - 2. * (x * x + y * y),
                    ],
                ]
            },
        }
    }
    fn identity() -> Self {
        Self::from(&Frame::default())
    }
    fn vector(&self, p: [f64; 3]) -> [f64; 3] {
        std::array::from_fn(|i| (0..3).map(|j| self.rotation[i][j] * p[j]).sum())
    }
    fn point(&self, p: [f64; 3]) -> [f64; 3] {
        let r = self.vector(p);
        std::array::from_fn(|i| r[i] + self.translation[i])
    }
    fn compose(&self, b: &Self) -> Self {
        Self {
            translation: self.point(b.translation),
            rotation: std::array::from_fn(|i| {
                std::array::from_fn(|j| {
                    (0..3).map(|k| self.rotation[i][k] * b.rotation[k][j]).sum()
                })
            }),
        }
    }
    fn inverse(&self) -> Self {
        // A represented f32 quaternion is only approximately unit length. Use
        // the actual canonical matrix inverse, never assume transpose is exact.
        let r = self.rotation;
        let cofactors = [cross(r[1], r[2]), cross(r[2], r[0]), cross(r[0], r[1])];
        let det = dot(r[0], cofactors[0]);
        let rotation = std::array::from_fn(|i| std::array::from_fn(|j| cofactors[j][i] / det));
        let mut result = Self {
            translation: [0.; 3],
            rotation,
        };
        result.translation = result.vector(self.translation).map(|x| -x);
        result
    }
}
fn world64(d: &Definition, p: &Pose) -> Vec<DFrame> {
    let mut out: Vec<DFrame> = vec![];
    for (i, b) in d.bones.iter().enumerate() {
        let f = DFrame::from(p.local_transforms.get(i).unwrap_or(&b.rest_local));
        out.push(
            b.parent
                .map_or(f.clone(), |parent| out[parent as usize].compose(&f)),
        );
    }
    out
}
pub(crate) fn skin_frames(d: &Definition, p: &Pose) -> Vec<DFrame> {
    let rest = world64(d, &Pose::default());
    let posed = world64(d, p);
    posed
        .into_iter()
        .zip(rest)
        .map(|(a, b)| {
            if a.rotation == b.rotation && a.translation == b.translation {
                DFrame::identity()
            } else {
                a.compose(&b.inverse())
            }
        })
        .collect()
}
fn triangle_mesh(source: &PolyMesh, positions: &[[f32; 3]]) -> Result<PolyMesh, ModelError> {
    let ids = source.vertices.keys().copied().collect::<Vec<_>>();
    let indices = ids
        .iter()
        .enumerate()
        .map(|(i, v)| (*v, i))
        .collect::<BTreeMap<_, _>>();
    let mut m = PolyMesh {
        vertices: source
            .vertices
            .iter()
            .map(|(&id, _)| (id, positions[indices[&id]]))
            .collect(),
        next_id: source.next_id,
        ..PolyMesh::default()
    };
    for (id, f) in &source.faces {
        for t in face_triangles(source, f)? {
            let face = FaceId(m.next_id);
            m.next_id = m
                .next_id
                .checked_add(1)
                .ok_or_else(|| invalid("ID overflow in triangle snapshot"))?;
            m.faces.insert(
                face,
                PolyFace {
                    vertices: t.map(|i| f.vertices[i]).to_vec(),
                    corner_uvs: t.map(|i| f.corner_uvs[i]).to_vec(),
                    material: f.material,
                    shading: f.shading,
                    quad_diagonal: None,
                    hole_starts: vec![],
                    hole_names: vec![],
                },
            );
            if let Some(c) = source.game_attributes.colors.get(id) {
                m.game_attributes
                    .colors
                    .insert(face, t.map(|i| c[i]).to_vec());
            }
            if let Some(c) = source.game_attributes.uv1.get(id) {
                m.game_attributes.uv1.insert(face, t.map(|i| c[i]).to_vec());
            }
        }
    }
    rebuild_edges(&mut m)?;
    let source_edges = source
        .edges
        .values()
        .map(|e| (key(e.vertices), e))
        .collect::<BTreeMap<_, _>>();
    for edge in m.edges.values_mut() {
        if let Some(old) = source_edges.get(&key(edge.vertices)) {
            edge.crease = old.crease;
            edge.seam = old.seam;
        }
    }
    Ok(m)
}
fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|k| a[k] - b[k])
}
fn volume(positions: &[[f32; 3]], triangles: &[[u32; 3]]) -> f64 {
    triangles
        .iter()
        .map(|t| {
            let p = t.map(|i| positions[i as usize].map(f64::from));
            dot(p[0], cross(p[1], p[2])) / 6.
        })
        .sum()
}
fn closed(triangles: &[[u32; 3]]) -> bool {
    let mut edges = BTreeMap::<[u32; 2], Vec<bool>>::new();
    for t in triangles {
        for i in 0..3 {
            let a = t[i];
            let b = t[(i + 1) % 3];
            edges.entry([a.min(b), a.max(b)]).or_default().push(a < b);
        }
    }
    edges.values().all(|v| v.len() == 2 && v[0] != v[1])
}
/// Morph in bind space, then linear-blend skin. Invalid finite poses return an
/// inspectable report; a collapsed normal is represented by [0,0,0].
pub fn deform(
    source: &PolyMesh,
    revision: u64,
    d: &Definition,
    p: &Pose,
) -> Result<Deformed, ModelError> {
    validate(source, revision, d)?;
    validate_pose(d, p)?;
    let t = triangulate(source)?;
    let frames = skin_frames(d, p);
    let mut morphed = t
        .mesh
        .positions
        .iter()
        .map(|p| p.map(f64::from))
        .collect::<Vec<_>>();
    let mut morph_displacements = vec![[0f64; 3]; morphed.len()];
    for m in &d.morph_targets {
        let weight = f64::from(p.morph_weights.get(&m.name).copied().unwrap_or(0.));
        for delta in &m.deltas {
            for (coordinate, offset) in morph_displacements[delta.vertex as usize]
                .iter_mut()
                .zip(delta.offset)
            {
                *coordinate += f64::from(offset) * weight;
            }
        }
    }
    for (point, delta) in morphed.iter_mut().zip(&morph_displacements) {
        for k in 0..3 {
            point[k] += delta[k];
        }
    }
    let minimum_edge = t
        .mesh
        .triangles
        .iter()
        .flat_map(|tri| (0..3).map(move |k| (tri[k], tri[(k + 1) % 3])))
        .map(|(a, b)| {
            let delta = sub(
                t.mesh.positions[a as usize].map(f64::from),
                t.mesh.positions[b as usize].map(f64::from),
            );
            dot(delta, delta).sqrt()
        })
        .fold(f64::INFINITY, f64::min);
    let mut positions = vec![];
    for (i, point) in morphed.iter().enumerate() {
        let mut accum = [0f64; 3];
        let mut base = [0f64; 3];
        let mut movement = [0f64; 3];
        for influence in &d.weights[i] {
            let frame = &frames[influence.bone as usize];
            let transformed = frame.point(*point);
            let original = frame.point(t.mesh.positions[i].map(f64::from));
            let delta = frame.vector(morph_displacements[i]);
            for k in 0..3 {
                accum[k] += f64::from(influence.weight) * transformed[k];
                base[k] += f64::from(influence.weight) * original[k];
                movement[k] += f64::from(influence.weight) * delta[k];
            }
        }
        let position = accum.map(|x| x as f32);
        if position.iter().any(|x| !x.is_finite() || x.abs() > 1e6) {
            return Err(unsupported(
                "posed character coordinates exceed finite 1e6 bound",
            ));
        }
        if accum
            .iter()
            .zip(position)
            .any(|(a, b)| (*a - f64::from(b)).abs() > minimum_edge * 2e-6)
        {
            return Err(unsupported(
                "posed character exceeds minimum-rest-edge-relative f32 rounding bound 2e-6",
            ));
        }
        for k in 0..3 {
            if movement[k] != 0. && position[k] == base[k] as f32 {
                return Err(unsupported(
                    "active morph displacement is unresolved in represented f32 pose",
                ));
            }
        }
        positions.push(position);
    }
    let mut report = PoseReport {
        triangle_count: t.mesh.triangles.len(),
        collapsed_triangles: vec![],
        reversed_triangles: vec![],
        undefined_orientation_triangles: vec![],
        max_edge_stretch: Some(1.),
        closed_oriented_topology: closed(&t.mesh.triangles),
        rest_signed_volume: volume(&t.mesh.positions, &t.mesh.triangles),
        posed_signed_volume: volume(&positions, &t.mesh.triangles),
        intersections: vec![],
        intersection_check_error: None,
        geometry_valid: false,
    };
    let mut corner_normals = vec![];
    for (ti, tri) in t.mesh.triangles.iter().enumerate() {
        let rest = tri.map(|i| t.mesh.positions[i as usize].map(f64::from));
        let pos = tri.map(|i| positions[i as usize].map(f64::from));
        let rn = cross(sub(rest[1], rest[0]), sub(rest[2], rest[0]));
        let pn = cross(sub(pos[1], pos[0]), sub(pos[2], pos[0]));
        let plen = dot(pn, pn).sqrt();
        let rlen = dot(rn, rn).sqrt();
        let mut expected = [0.; 3];
        for i in tri {
            for w in &d.weights[*i as usize] {
                let r = &frames[w.bone as usize].rotation;
                for k in 0..3 {
                    expected[k] +=
                        f64::from(w.weight) * (0..3).map(|j| r[k][j] * rn[j]).sum::<f64>() / 3.;
                }
            }
        }
        let elen = dot(expected, expected).sqrt();
        if plen <= rlen * 1e-10 {
            report.collapsed_triangles.push(ti);
        } else if elen <= rlen * 1e-10 || dot(pn, expected).abs() <= plen * elen * 1e-10 {
            report.undefined_orientation_triangles.push(ti);
        } else if dot(pn, expected) < 0. {
            report.reversed_triangles.push(ti);
        }
        let n = if plen > 0. {
            pn.map(|x| (x / plen) as f32)
        } else {
            [0.; 3]
        };
        corner_normals.push([n; 3]);
        for k in 0..3 {
            let a = dot(
                sub(rest[k], rest[(k + 1) % 3]),
                sub(rest[k], rest[(k + 1) % 3]),
            )
            .sqrt();
            let b = dot(sub(pos[k], pos[(k + 1) % 3]), sub(pos[k], pos[(k + 1) % 3])).sqrt();
            if b == 0. {
                report.max_edge_stretch = None;
            } else if let Some(v) = &mut report.max_edge_stretch {
                *v = v.max((a / b).max(b / a));
            }
        }
    }
    let snapshot = triangle_mesh(source, &positions)?;
    if report.collapsed_triangles.is_empty() {
        match spatial::check_intersections(&snapshot) {
            Ok(v) => report.intersections = v,
            Err(e) => report.intersection_check_error = Some(e.to_string()),
        }
        if let Ok(ns) = shading::corner_normals(&snapshot) {
            corner_normals = ns;
        }
    } else {
        report.intersection_check_error =
            Some("intersection audit unavailable for collapsed triangles".into());
    }
    report.geometry_valid = report.collapsed_triangles.is_empty()
        && report.reversed_triangles.is_empty()
        && report.undefined_orientation_triangles.is_empty()
        && report.intersections.is_empty()
        && report.intersection_check_error.is_none();
    let mut corner_uv1 = vec![];
    let mut corner_colors = vec![];
    let mut materials = vec![];
    for (id, f) in &source.faces {
        for tri in face_triangles(source, f)? {
            corner_uv1
                .push(tri.map(|i| source.game_attributes.uv1.get(id).map_or([0.; 2], |v| v[i])));
            corner_colors.push(tri.map(|i| {
                source
                    .game_attributes
                    .colors
                    .get(id)
                    .map_or([1.; 4], |v| v[i])
            }));
            materials.push(f.material);
        }
    }
    Ok(Deformed {
        positions,
        triangles: t.mesh.triangles,
        corner_normals,
        corner_uvs: t.mesh.corner_uvs,
        corner_uv1,
        corner_colors,
        materials,
        report,
    })
}
/// STEP sampling, clamped to the first/last key. Samples the same full poses
/// exported as glTF animation keys; no interpolation-time contact guarantee.
pub fn sample_clip(
    source: &PolyMesh,
    revision: u64,
    d: &Definition,
    name: &str,
    time: f32,
) -> Result<Deformed, ModelError> {
    validate(source, revision, d)?;
    if !time.is_finite() {
        return Err(invalid("clip time must be finite"));
    }
    let c = d
        .clips
        .iter()
        .find(|c| c.name == name)
        .ok_or_else(|| invalid("unknown character clip"))?;
    let key = c
        .keys
        .iter()
        .rev()
        .find(|k| k.time <= time)
        .unwrap_or(&c.keys[0]);
    deform(source, revision, d, &key.pose)
}
/// Nearest represented source-triangle interpolation, not nearest vertex or
/// infinite plane interpolation. Rejects out-of-distance and >4-bone blends.
pub fn transfer_weights(
    source: &PolyMesh,
    source_revision: u64,
    d: &Definition,
    target: &PolyMesh,
    target_revision: u64,
    max_distance: f64,
) -> Result<Definition, ModelError> {
    validate(source, source_revision, d)?;
    binding(target, target_revision)?;
    if !max_distance.is_finite() || max_distance < 0. {
        return Err(invalid("transfer max_distance must be finite nonnegative"));
    }
    let index = spatial::SpatialIndex::new(source)?;
    let t = triangulate(source)?;
    let mut weights = vec![];
    for position in target.vertices.values() {
        let hit = index
            .nearest(position.map(f64::from))?
            .ok_or_else(|| invalid("transfer source has no triangles"))?;
        if hit.distance > max_distance {
            return Err(invalid("weight transfer exceeds max_distance"));
        }
        let tri = t.mesh.triangles[hit.triangle];
        let p = tri.map(|i| t.mesh.positions[i as usize].map(f64::from));
        let a = sub(p[1], p[0]);
        let b = sub(p[2], p[0]);
        let q = sub(hit.point, p[0]);
        let aa = dot(a, a);
        let ab = dot(a, b);
        let bb = dot(b, b);
        let den = aa * bb - ab * ab;
        if den <= 0. || !den.is_finite() {
            return Err(unsupported("ill-conditioned barycentric weight transfer"));
        }
        let v = (bb * dot(q, a) - ab * dot(q, b)) / den;
        let w = (aa * dot(q, b) - ab * dot(q, a)) / den;
        let bary = [1. - v - w, v, w];
        if bary
            .iter()
            .any(|x| !x.is_finite() || *x < -1e-7 || *x > 1. + 1e-7)
        {
            return Err(unsupported("nearest-triangle barycentric precision bound"));
        }
        let mut merged = BTreeMap::<u32, f64>::new();
        for k in 0..3 {
            for influence in &d.weights[tri[k] as usize] {
                *merged.entry(influence.bone).or_default() +=
                    bary[k].clamp(0., 1.) * f64::from(influence.weight);
            }
        }
        let values = merged
            .into_iter()
            .filter(|(_, w)| *w > 0.)
            .map(|(bone, weight)| Influence {
                bone,
                weight: weight as f32,
            })
            .collect::<Vec<_>>();
        weights.push(normalize(&values, d.bones.len())?);
    }
    bind(target, target_revision, d.bones.clone(), weights)
}
mod auto_rig;
pub use auto_rig::*;
mod export;
pub use export::glb;
