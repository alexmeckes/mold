//! Bounded editable linear-blend skinning. Bindings are revision/content scoped;
//! deformation produces a derived triangle snapshot and never changes the cage.
use crate::{assembly::Frame, *};
use serde_json::{Value, json};

pub const MAX_BONES: usize = 256;
pub const MAX_INFLUENCES: usize = 4;
pub const MAX_MORPHS: usize = 64;
pub const MAX_KEYS: usize = 16_384;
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
pub use mold_runtime::{Clip, ClipEvent, ClipEventKind, Pose, PoseKey};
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
/// Convenience alias matching game-pipeline terminology for a bound skinned character definition.
pub type CharacterSkin = Definition;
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
struct Fnv1a64(u64);
impl Fnv1a64 {
    #[inline]
    fn new() -> Self {
        Self(0xcbf29ce484222325)
    }
    #[inline]
    fn write_bytes(&mut self, bytes: &[u8]) {
        let mut h = self.0;
        for &b in bytes {
            h = (h ^ u64::from(b)).wrapping_mul(0x100000001b3);
        }
        self.0 = h;
    }
    #[inline]
    fn write_u8(&mut self, v: u8) {
        self.0 = (self.0 ^ u64::from(v)).wrapping_mul(0x100000001b3);
    }
    #[inline]
    fn write_u32(&mut self, v: u32) {
        self.write_bytes(&v.to_le_bytes());
    }
    #[inline]
    fn write_u64(&mut self, v: u64) {
        self.write_bytes(&v.to_le_bytes());
    }
    #[inline]
    fn write_f32(&mut self, v: f32) {
        self.write_u32(v.to_bits());
    }
    fn finish(self) -> String {
        format!("fnv1a64:{:016x}", self.0)
    }
}
/// Direct deterministic binary content fingerprint of all `PolyMesh` fields in
/// canonical `BTreeMap` order. Zero heap allocations beyond the final digest string.
pub(crate) fn rest_content_fingerprint(source: &PolyMesh) -> String {
    let mut content = Fnv1a64::new();
    content.write_bytes(b"PolyMeshBinV1");
    content.write_u64(source.next_id);

    content.write_u64(source.vertices.len() as u64);
    for (&vid, &p) in &source.vertices {
        content.write_u64(vid.0);
        content.write_f32(p[0]);
        content.write_f32(p[1]);
        content.write_f32(p[2]);
    }

    content.write_u64(source.faces.len() as u64);
    for (&fid, f) in &source.faces {
        content.write_u64(fid.0);
        let diag = match f.quad_diagonal {
            None => 0u8,
            Some(QuadDiagonal::ZeroTwo) => 1u8,
            Some(QuadDiagonal::OneThree) => 2u8,
        };
        let shading = match f.shading {
            FaceShading::Flat => 0u8,
            FaceShading::Smooth => 1u8,
        };
        content.write_u8(diag);
        content.write_u8(shading);
        content.write_u32(f.material);
        content.write_u64(f.vertices.len() as u64);
        for &v in &f.vertices {
            content.write_u64(v.0);
        }
        content.write_u64(f.corner_uvs.len() as u64);
        for &uv in &f.corner_uvs {
            content.write_f32(uv[0]);
            content.write_f32(uv[1]);
        }
        content.write_u64(f.hole_starts.len() as u64);
        for &s in &f.hole_starts {
            content.write_u32(s);
        }
        content.write_u64(f.hole_names.len() as u64);
        for name in &f.hole_names {
            content.write_u64(name.len() as u64);
            content.write_bytes(name.as_bytes());
        }
    }

    content.write_u64(source.edges.len() as u64);
    for (&eid, e) in &source.edges {
        content.write_u64(eid.0);
        content.write_u64(e.vertices[0].0);
        content.write_u64(e.vertices[1].0);
        content.write_u8(u8::from(e.seam));
        content.write_f32(e.crease);
    }

    content.write_u64(source.game_attributes.colors.len() as u64);
    for (&fid, vals) in &source.game_attributes.colors {
        content.write_u64(fid.0);
        content.write_u64(vals.len() as u64);
        for &rgba in vals {
            content.write_f32(rgba[0]);
            content.write_f32(rgba[1]);
            content.write_f32(rgba[2]);
            content.write_f32(rgba[3]);
        }
    }

    content.write_u64(source.game_attributes.uv1.len() as u64);
    for (&fid, vals) in &source.game_attributes.uv1 {
        content.write_u64(fid.0);
        content.write_u64(vals.len() as u64);
        for &uv in vals {
            content.write_f32(uv[0]);
            content.write_f32(uv[1]);
        }
    }

    content.finish()
}
fn binding(source: &PolyMesh, revision: u64) -> Result<Binding, ModelError> {
    binding_with_triangulation(source, revision).map(|(b, _)| b)
}
fn binding_with_triangulation(
    source: &PolyMesh,
    revision: u64,
) -> Result<(Binding, Triangulation), ModelError> {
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
    let vert_lookup = fast_hash::VertexLookup::from_vertices(&source.vertices);
    let mut corners = 0usize;
    let mut triangles = 0usize;
    for f in source.faces.values() {
        if f.hole_starts.is_empty() && f.hole_names.is_empty() {
            if !(3..=64).contains(&f.vertices.len()) {
                return Err(unsupported("each profile boundary requires 3..64 corners"));
            }
        } else {
            f.ring_ranges()?;
        }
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
            || f.vertices.iter().any(|&v| vert_lookup.get(v).is_none())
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
    spatial::remember_validated_mesh(source);
    let t = triangulate(source)?;
    if t.mesh.triangles.len() > 200_000 {
        return Err(unsupported("character triangle budget 200000"));
    }
    let mut topo = Fnv1a64::new();
    for v in source.vertices.keys() {
        topo.write_u64(v.0);
    }
    for (id, f) in &source.faces {
        topo.write_u64(id.0);
        topo.write_u64(f.vertices.len() as u64);
        for v in &f.vertices {
            topo.write_u64(v.0);
        }
        topo.write_u64(f.hole_starts.len() as u64);
        for &s in &f.hole_starts {
            topo.write_u32(s);
        }
    }
    for tri in &t.mesh.triangles {
        for &v in tri {
            topo.write_u32(v);
        }
    }
    let topology_fingerprint = topo.finish();
    let b = Binding {
        source_revision: revision,
        vertex_count: source.vertices.len(),
        topology_fingerprint,
        rest_fingerprint: rest_content_fingerprint(source),
    };
    Ok((b, t))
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
    let computed_binding = binding(source, revision)?;
    let d = Definition {
        version: 1,
        binding: computed_binding.clone(),
        bones,
        weights: weights
            .iter()
            .map(|w| normalize(w, count))
            .collect::<Result<_, _>>()?,
        morph_targets: vec![],
        clips: vec![],
    };
    validate_definition_with_binding(&computed_binding, &d)?;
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
    d.binding = b.clone();
    validate_definition_with_binding(&b, &d)?;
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
    validate_and_triangulate(source, revision, d).map(|_| ())
}
pub(crate) fn validate_and_triangulate(
    source: &PolyMesh,
    revision: u64,
    d: &Definition,
) -> Result<(Binding, Triangulation), ModelError> {
    if d.version != 1 {
        return Err(invalid(
            "unsupported character definition version; expected 1",
        ));
    }
    let (computed_binding, t) = binding_with_triangulation(source, revision)?;
    validate_definition_with_binding(&computed_binding, d)?;
    Ok((computed_binding, t))
}
pub(crate) fn validate_definition_with_binding(
    computed_binding: &Binding,
    d: &Definition,
) -> Result<(), ModelError> {
    if d.version != 1 {
        return Err(invalid(
            "unsupported character definition version; expected 1",
        ));
    }
    if computed_binding != &d.binding {
        return Err(invalid(
            "stale character source revision, topology or rest content; explicitly rebind or transfer",
        ));
    }
    if d.bones.is_empty()
        || d.bones.len() > MAX_BONES
        || d.weights.len() != computed_binding.vertex_count
        || d.morph_targets.len() > MAX_MORPHS
        || d.clips.len() > 32
    {
        return Err(invalid("character bone/weight/morph/clip budget or count"));
    }
    let mut names = fast_hash::set_with_capacity(d.bones.len());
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
        let fast_valid = !w.is_empty() && w.len() <= MAX_INFLUENCES && {
            let mut prev_bone: Option<u32> = None;
            let mut sum = 0.0f64;
            let mut ok = true;
            for inf in w {
                if inf.bone as usize >= d.bones.len()
                    || !inf.weight.is_finite()
                    || inf.weight <= 0.0
                    || prev_bone.is_some_and(|p| p >= inf.bone)
                {
                    ok = false;
                    break;
                }
                prev_bone = Some(inf.bone);
                sum += f64::from(inf.weight);
            }
            ok && (sum - 1.0).abs() <= 1e-6
        };
        if !fast_valid {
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
    }
    names.clear();
    let mut delta_count = 0usize;
    let mut seen_stamp = if d.morph_targets.is_empty() {
        Vec::new()
    } else {
        vec![0u32; d.weights.len()]
    };
    for (mi, m) in d.morph_targets.iter().enumerate() {
        valid_name(&m.name)?;
        if !names.insert(&m.name) {
            return Err(invalid("duplicate morph name"));
        }
        let stamp = (mi as u32) + 1;
        delta_count += m.deltas.len();
        if delta_count > 1_000_000 {
            return Err(unsupported("total sparse morph delta budget 1000000"));
        }
        for v in &m.deltas {
            let vi = v.vertex as usize;
            if vi >= d.weights.len()
                || seen_stamp[vi] == stamp
                || v.offset.iter().any(|x| !x.is_finite() || x.abs() > 1e6)
            {
                return Err(invalid(
                    "morph deltas require unique live ordered-vertex indices and finite offsets",
                ));
            }
            seen_stamp[vi] = stamp;
        }
    }
    names.clear();
    let mut key_count = 0;
    for c in &d.clips {
        valid_name(&c.name)?;
        key_count += c.keys.len();
        if !names.insert(&c.name) || c.keys.is_empty() || key_count > MAX_KEYS {
            return Err(invalid(format!(
                "unique clips require keys; total key budget {MAX_KEYS}"
            )));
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
        for ev in &c.events {
            valid_name(&ev.name)?;
            if !ev.time.is_finite() || ev.time < 0. || !ev.weight.is_finite() {
                return Err(invalid(
                    "clip events require finite nonnegative time and finite weight",
                ));
            }
            if let Some(ref b) = ev.bone {
                valid_name(b)?;
            }
            if let ClipEventKind::Custom(ref tag) = ev.kind {
                valid_name(tag)?;
            }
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
    let (computed_binding, _) = validate_and_triangulate(source, revision, d)?;
    if edits.is_empty() || edits.len() > d.weights.len() {
        return Err(invalid("weight edits require 1..vertex_count entries"));
    }
    let mut out = d.clone();
    let mut seen = vec![false; d.weights.len()];
    for e in edits {
        let vi = e.vertex as usize;
        if vi >= d.weights.len() || seen[vi] {
            return Err(invalid(
                "weight edits require unique live ordered-vertex indices",
            ));
        }
        seen[vi] = true;
        out.weights[vi] = normalize(&e.influences, d.bones.len())?;
    }
    validate_definition_with_binding(&computed_binding, &out)?;
    Ok(out)
}
/// Replace/add one sparse target while retaining the editable source cage.
pub fn set_morph(
    source: &PolyMesh,
    revision: u64,
    d: &Definition,
    target: MorphTarget,
) -> Result<Definition, ModelError> {
    let (computed_binding, _) = validate_and_triangulate(source, revision, d)?;
    let mut out = d.clone();
    if let Some(m) = out.morph_targets.iter_mut().find(|m| m.name == target.name) {
        *m = target;
    } else {
        out.morph_targets.push(target);
    }
    validate_definition_with_binding(&computed_binding, &out)?;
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
    #[inline]
    fn vector(&self, p: [f64; 3]) -> [f64; 3] {
        std::array::from_fn(|i| (0..3).map(|j| self.rotation[i][j] * p[j]).sum())
    }
    #[inline]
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
fn triangle_mesh_from_triangulation(
    source: &PolyMesh,
    t: &Triangulation,
) -> Result<PolyMesh, ModelError> {
    let mut m = PolyMesh {
        vertices: source.vertices.clone(),
        next_id: source.next_id,
        ..PolyMesh::default()
    };
    let has_colors = !source.game_attributes.colors.is_empty();
    let has_uv1 = !source.game_attributes.uv1.is_empty();
    let mut cached_face: Option<(FaceId, &PolyFace)> = None;
    for (ti, (&face_id, &tri)) in t.triangle_faces.iter().zip(&t.mesh.triangles).enumerate() {
        let f = match cached_face {
            Some((cid, cf)) if cid == face_id => cf,
            _ => {
                let cf = &source.faces[&face_id];
                cached_face = Some((face_id, cf));
                cf
            }
        };
        let face = FaceId(m.next_id);
        m.next_id = m
            .next_id
            .checked_add(1)
            .ok_or_else(|| invalid("ID overflow in triangle snapshot"))?;
        let tri_vids = tri.map(|idx| t.vertex_ids[idx as usize]);
        m.faces.insert(
            face,
            PolyFace {
                vertices: tri_vids.to_vec(),
                corner_uvs: t.mesh.corner_uvs[ti].to_vec(),
                material: f.material,
                shading: f.shading,
                quad_diagonal: None,
                hole_starts: vec![],
                hole_names: vec![],
            },
        );
        if has_colors && let Some(c) = source.game_attributes.colors.get(&face_id) {
            m.game_attributes.colors.insert(
                face,
                tri_vids
                    .map(|vid| {
                        let corner = f.vertices.iter().position(|&fv| fv == vid).unwrap();
                        c[corner]
                    })
                    .to_vec(),
            );
        }
        if has_uv1 && let Some(c) = source.game_attributes.uv1.get(&face_id) {
            m.game_attributes.uv1.insert(
                face,
                tri_vids
                    .map(|vid| {
                        let corner = f.vertices.iter().position(|&fv| fv == vid).unwrap();
                        c[corner]
                    })
                    .to_vec(),
            );
        }
    }
    rebuild_edges(&mut m)?;
    let has_edge_meta = source.edges.values().any(|e| e.crease != 0.0 || e.seam);
    if has_edge_meta {
        let mut source_edges = fast_hash::map_with_capacity(source.edges.len());
        for e in source.edges.values() {
            if e.crease != 0.0 || e.seam {
                source_edges.insert(key(e.vertices), (e.crease, e.seam));
            }
        }
        for edge in m.edges.values_mut() {
            if let Some(&(crease, seam)) = source_edges.get(&key(edge.vertices)) {
                edge.crease = crease;
                edge.seam = seam;
            }
        }
    }
    Ok(m)
}
#[inline]
fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|k| a[k] - b[k])
}
fn closed(triangles: &[[u32; 3]]) -> bool {
    let mut edges = fast_hash::map_with_capacity::<[u32; 2], (u8, u8)>(triangles.len() * 3 / 2 + 1);
    for t in triangles {
        for i in 0..3 {
            let a = t[i];
            let b = t[(i + 1) % 3];
            let entry = edges.entry([a.min(b), a.max(b)]).or_insert((0, 0));
            if a < b {
                entry.0 = entry.0.saturating_add(1);
            } else {
                entry.1 = entry.1.saturating_add(1);
            }
        }
    }
    edges.values().all(|&(fwd, rev)| fwd == 1 && rev == 1)
}
pub(crate) fn poses_bit_eq(a: &Pose, b: &Pose) -> bool {
    if a.local_transforms.len() != b.local_transforms.len()
        || a.morph_weights.len() != b.morph_weights.len()
    {
        return false;
    }
    for (fa, fb) in a.local_transforms.iter().zip(&b.local_transforms) {
        for k in 0..3 {
            if fa.translation[k].to_bits() != fb.translation[k].to_bits() {
                return false;
            }
            for j in 0..3 {
                if fa.rotation[k][j].to_bits() != fb.rotation[k][j].to_bits() {
                    return false;
                }
            }
        }
    }
    for ((ka, va), (kb, vb)) in a.morph_weights.iter().zip(&b.morph_weights) {
        if ka != kb || va.to_bits() != vb.to_bits() {
            return false;
        }
    }
    true
}
fn pose_bit_hash(pose: &Pose) -> u64 {
    let mut h = Fnv1a64::new();
    h.write_bytes(&(pose.local_transforms.len() as u64).to_le_bytes());
    for f in &pose.local_transforms {
        for &t in &f.translation {
            h.write_bytes(&t.to_bits().to_le_bytes());
        }
        for row in &f.rotation {
            for &r in row {
                h.write_bytes(&r.to_bits().to_le_bytes());
            }
        }
    }
    h.write_bytes(&(pose.morph_weights.len() as u64).to_le_bytes());
    for (k, v) in &pose.morph_weights {
        h.write_bytes(k.as_bytes());
        h.write_bytes(&[0xff]);
        h.write_bytes(&v.to_bits().to_le_bytes());
    }
    h.0
}
pub(crate) fn deduplicate_poses<'a>(poses: &[&'a Pose]) -> (Vec<&'a Pose>, Vec<usize>) {
    let mut unique: Vec<&'a Pose> = Vec::with_capacity(poses.len());
    let mut mapping: Vec<usize> = Vec::with_capacity(poses.len());
    let mut buckets = fast_hash::map_with_capacity::<u64, Vec<usize>>(poses.len());
    for &pose in poses {
        let hash = pose_bit_hash(pose);
        let bucket = buckets.entry(hash).or_default();
        if let Some(&existing) = bucket.iter().find(|&&u| poses_bit_eq(unique[u], pose)) {
            mapping.push(existing);
        } else {
            let idx = unique.len();
            unique.push(pose);
            bucket.push(idx);
            mapping.push(idx);
        }
    }
    (unique, mapping)
}
/// Precomputed rest-geometry and inverse-bind context for evaluating one or many poses
/// on a validated `(source, revision, definition)` without repeating source validation,
/// triangulation, or snapshot-topology construction.
pub struct DeformContext {
    binding: Binding,
    triangulation: Triangulation,
    rest_positions_f64: Vec<[f64; 3]>,
    rest_tri_normals: Vec<[f64; 3]>,
    rest_tri_normal_lens: Vec<f64>,
    rest_tri_edge_lens: Vec<[f64; 3]>,
    minimum_edge: f64,
    closed_oriented_topology: bool,
    rest_signed_volume: f64,
    rest_worlds: Vec<DFrame>,
    rest_worlds_inv: Vec<DFrame>,
    snapshot_template: PolyMesh,
}
impl DeformContext {
    pub fn new(source: &PolyMesh, revision: u64, d: &Definition) -> Result<Self, ModelError> {
        let (computed_binding, triangulation) = validate_and_triangulate(source, revision, d)?;
        Self::from_validated(source, computed_binding, triangulation, d)
    }
    pub(crate) fn from_validated(
        source: &PolyMesh,
        binding: Binding,
        triangulation: Triangulation,
        d: &Definition,
    ) -> Result<Self, ModelError> {
        let rest_positions_f64: Vec<[f64; 3]> = triangulation
            .mesh
            .positions
            .iter()
            .map(|p| p.map(f64::from))
            .collect();
        let tri_count = triangulation.mesh.triangles.len();
        let mut rest_tri_normals = Vec::with_capacity(tri_count);
        let mut rest_tri_normal_lens = Vec::with_capacity(tri_count);
        let mut rest_tri_edge_lens = Vec::with_capacity(tri_count);
        let mut minimum_edge = f64::INFINITY;
        let mut rest_signed_volume = 0.0f64;
        for tri in &triangulation.mesh.triangles {
            let p0 = rest_positions_f64[tri[0] as usize];
            let p1 = rest_positions_f64[tri[1] as usize];
            let p2 = rest_positions_f64[tri[2] as usize];
            rest_signed_volume += dot(p0, cross(p1, p2)) / 6.;
            let rn = cross(sub(p1, p0), sub(p2, p0));
            let rlen = dot(rn, rn).sqrt();
            rest_tri_normals.push(rn);
            rest_tri_normal_lens.push(rlen);
            let e0 = sub(p0, p1);
            let e1 = sub(p1, p2);
            let e2 = sub(p2, p0);
            let l0 = dot(e0, e0).sqrt();
            let l1 = dot(e1, e1).sqrt();
            let l2 = dot(e2, e2).sqrt();
            minimum_edge = minimum_edge.min(l0).min(l1).min(l2);
            rest_tri_edge_lens.push([l0, l1, l2]);
        }
        let closed_oriented_topology = closed(&triangulation.mesh.triangles);
        let rest_worlds = world64(d, &Pose::default());
        let rest_worlds_inv = rest_worlds.iter().map(DFrame::inverse).collect();
        let snapshot_template = triangle_mesh_from_triangulation(source, &triangulation)?;
        Ok(Self {
            binding,
            triangulation,
            rest_positions_f64,
            rest_tri_normals,
            rest_tri_normal_lens,
            rest_tri_edge_lens,
            minimum_edge,
            closed_oriented_topology,
            rest_signed_volume,
            rest_worlds,
            rest_worlds_inv,
            snapshot_template,
        })
    }
    /// Validates a derived definition (e.g., after adding clips or morph targets)
    /// against the binding already certified for this immutable `(source, revision)`.
    pub fn validate_definition(&self, d: &Definition) -> Result<(), ModelError> {
        validate_definition_with_binding(&self.binding, d)
    }
    pub(crate) fn triangulation(&self) -> &Triangulation {
        &self.triangulation
    }
    pub(crate) fn rest_positions_f64(&self) -> &[[f64; 3]] {
        &self.rest_positions_f64
    }
    pub(crate) fn minimum_edge(&self) -> f64 {
        self.minimum_edge
    }
    pub(crate) fn rest_worlds_inv(&self) -> &[DFrame] {
        &self.rest_worlds_inv
    }
    fn world64_for_pose(&self, d: &Definition, p: &Pose) -> Vec<DFrame> {
        if p.local_transforms.is_empty() {
            return self.rest_worlds.clone();
        }
        world64(d, p)
    }
    fn skin_frames_from_posed(&self, posed: &[DFrame]) -> Vec<DFrame> {
        posed
            .iter()
            .zip(self.rest_worlds.iter().zip(&self.rest_worlds_inv))
            .map(|(a, (b, b_inv))| {
                if a.rotation == b.rotation && a.translation == b.translation {
                    DFrame::identity()
                } else {
                    a.compose(b_inv)
                }
            })
            .collect()
    }
    fn compute_positions(
        &self,
        d: &Definition,
        p: &Pose,
        frames: &[DFrame],
    ) -> Result<Vec<[f32; 3]>, ModelError> {
        let v_count = self.rest_positions_f64.len();
        let mut has_active_morph = false;
        let mut morph_displacements = Vec::new();
        if !p.morph_weights.is_empty() && !d.morph_targets.is_empty() {
            morph_displacements.resize(v_count, [0f64; 3]);
            for m in &d.morph_targets {
                let weight = f64::from(p.morph_weights.get(&m.name).copied().unwrap_or(0.));
                if weight == 0.0 {
                    continue;
                }
                has_active_morph = true;
                for delta in &m.deltas {
                    let dst = &mut morph_displacements[delta.vertex as usize];
                    dst[0] += f64::from(delta.offset[0]) * weight;
                    dst[1] += f64::from(delta.offset[1]) * weight;
                    dst[2] += f64::from(delta.offset[2]) * weight;
                }
            }
        }
        let mut positions = Vec::with_capacity(v_count);
        let max_round_err = self.minimum_edge * 1e-3;
        if !has_active_morph {
            for (i, &rest_p) in self.rest_positions_f64.iter().enumerate() {
                let point = [rest_p[0] + 0.0, rest_p[1] + 0.0, rest_p[2] + 0.0];
                let mut accum = [0f64; 3];
                for influence in &d.weights[i] {
                    let frame = &frames[influence.bone as usize];
                    let transformed = frame.point(point);
                    let w = f64::from(influence.weight);
                    accum[0] += w * transformed[0];
                    accum[1] += w * transformed[1];
                    accum[2] += w * transformed[2];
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
                    .any(|(a, b)| (*a - f64::from(b)).abs() > max_round_err)
                {
                    return Err(unsupported(
                        "posed character exceeds minimum-rest-edge-relative f32 rounding bound 1e-3 (mesh likely contains a microscopic sliver edge; run remesh_mesh or repair_mesh first)",
                    ));
                }
                positions.push(position);
            }
        } else {
            for (i, &rest_p) in self.rest_positions_f64.iter().enumerate() {
                let disp = morph_displacements[i];
                let point = [
                    rest_p[0] + disp[0],
                    rest_p[1] + disp[1],
                    rest_p[2] + disp[2],
                ];
                let mut accum = [0f64; 3];
                if disp == [0.0, 0.0, 0.0] {
                    for influence in &d.weights[i] {
                        let frame = &frames[influence.bone as usize];
                        let transformed = frame.point(point);
                        let w = f64::from(influence.weight);
                        accum[0] += w * transformed[0];
                        accum[1] += w * transformed[1];
                        accum[2] += w * transformed[2];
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
                        .any(|(a, b)| (*a - f64::from(b)).abs() > max_round_err)
                    {
                        return Err(unsupported(
                            "posed character exceeds minimum-rest-edge-relative f32 rounding bound 1e-3 (mesh likely contains a microscopic sliver edge; run remesh_mesh or repair_mesh first)",
                        ));
                    }
                    positions.push(position);
                } else {
                    let mut base = [0f64; 3];
                    let mut movement = [0f64; 3];
                    for influence in &d.weights[i] {
                        let frame = &frames[influence.bone as usize];
                        let transformed = frame.point(point);
                        let original = frame.point(rest_p);
                        let delta = frame.vector(disp);
                        let w = f64::from(influence.weight);
                        for k in 0..3 {
                            accum[k] += w * transformed[k];
                            base[k] += w * original[k];
                            movement[k] += w * delta[k];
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
                        .any(|(a, b)| (*a - f64::from(b)).abs() > max_round_err)
                    {
                        return Err(unsupported(
                            "posed character exceeds minimum-rest-edge-relative f32 rounding bound 1e-3 (mesh likely contains a microscopic sliver edge; run remesh_mesh or repair_mesh first)",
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
            }
        }
        Ok(positions)
    }
    pub(crate) fn deform_positions_only(
        &self,
        d: &Definition,
        p: &Pose,
    ) -> Result<(Vec<[f32; 3]>, Vec<DFrame>), ModelError> {
        validate_pose(d, p)?;
        let posed = self.world64_for_pose(d, p);
        let frames = self.skin_frames_from_posed(&posed);
        let positions = self.compute_positions(d, p, &frames)?;
        Ok((positions, posed))
    }
    pub(crate) fn clone_snapshot_template(&self) -> PolyMesh {
        self.snapshot_template.clone()
    }
    #[allow(clippy::type_complexity)]
    pub(crate) fn evaluate_pose_core(
        &self,
        d: &Definition,
        p: &Pose,
        need_normals: bool,
    ) -> Result<(Vec<[f32; 3]>, Vec<[[f32; 3]; 3]>, PoseReport, Vec<DFrame>), ModelError> {
        let mut snapshot = self.snapshot_template.clone();
        self.evaluate_pose_core_with_scratch(d, p, need_normals, &mut snapshot)
    }
    #[allow(clippy::type_complexity)]
    pub(crate) fn evaluate_pose_core_with_scratch(
        &self,
        d: &Definition,
        p: &Pose,
        need_normals: bool,
        snapshot: &mut PolyMesh,
    ) -> Result<(Vec<[f32; 3]>, Vec<[[f32; 3]; 3]>, PoseReport, Vec<DFrame>), ModelError> {
        validate_pose(d, p)?;
        let posed = self.world64_for_pose(d, p);
        let frames = self.skin_frames_from_posed(&posed);
        let positions = self.compute_positions(d, p, &frames)?;
        let (mut report, mut corner_normals) =
            self.evaluate_triangles(d, &frames, &positions, need_normals);
        if report.collapsed_triangles.is_empty() {
            for ((_, dst), &pos) in snapshot.vertices.iter_mut().zip(&positions) {
                *dst = pos;
            }
            match spatial::check_intersections(snapshot) {
                Ok(v) => report.intersections = v,
                Err(e) => report.intersection_check_error = Some(e.to_string()),
            }
            if need_normals && let Ok(ns) = shading::corner_normals(snapshot) {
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
        Ok((positions, corner_normals, report, posed))
    }
    fn evaluate_triangles(
        &self,
        d: &Definition,
        frames: &[DFrame],
        positions: &[[f32; 3]],
        need_normals: bool,
    ) -> (PoseReport, Vec<[[f32; 3]; 3]>) {
        let tri_count = self.triangulation.mesh.triangles.len();
        let mut report = PoseReport {
            triangle_count: tri_count,
            collapsed_triangles: vec![],
            reversed_triangles: vec![],
            undefined_orientation_triangles: vec![],
            max_edge_stretch: Some(1.),
            closed_oriented_topology: self.closed_oriented_topology,
            rest_signed_volume: self.rest_signed_volume,
            posed_signed_volume: 0.0,
            intersections: vec![],
            intersection_check_error: None,
            geometry_valid: false,
        };
        let mut corner_normals = if need_normals {
            Vec::with_capacity(tri_count)
        } else {
            Vec::new()
        };
        let mut posed_signed_volume = 0.0f64;
        for (ti, tri) in self.triangulation.mesh.triangles.iter().enumerate() {
            let pos = tri.map(|i| positions[i as usize].map(f64::from));
            posed_signed_volume += dot(pos[0], cross(pos[1], pos[2])) / 6.;
            let rn = self.rest_tri_normals[ti];
            let rlen = self.rest_tri_normal_lens[ti];
            let rest_edges = self.rest_tri_edge_lens[ti];
            let pn = cross(sub(pos[1], pos[0]), sub(pos[2], pos[0]));
            let plen = dot(pn, pn).sqrt();
            let mut expected = [0.; 3];
            for &i in tri {
                for w in &d.weights[i as usize] {
                    let r = &frames[w.bone as usize].rotation;
                    let weight = f64::from(w.weight);
                    for k in 0..3 {
                        expected[k] +=
                            weight * (r[k][0] * rn[0] + r[k][1] * rn[1] + r[k][2] * rn[2]) / 3.;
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
            if need_normals {
                let n = if plen > 0. {
                    pn.map(|x| (x / plen) as f32)
                } else {
                    [0.; 3]
                };
                corner_normals.push([n; 3]);
            }
            for k in 0..3 {
                let a = rest_edges[k];
                let d_edge = sub(pos[k], pos[(k + 1) % 3]);
                let b = dot(d_edge, d_edge).sqrt();
                if b == 0. {
                    report.max_edge_stretch = None;
                } else if let Some(v) = &mut report.max_edge_stretch {
                    *v = v.max((a / b).max(b / a));
                }
            }
        }
        report.posed_signed_volume = posed_signed_volume;
        (report, corner_normals)
    }
    #[allow(clippy::type_complexity)]
    fn collect_corner_attributes(
        &self,
        source: &PolyMesh,
    ) -> (Vec<[[f32; 2]; 3]>, Vec<[[f32; 4]; 3]>, Vec<u32>) {
        let tri_count = self.triangulation.mesh.triangles.len();
        let has_uv1 = !source.game_attributes.uv1.is_empty();
        let has_colors = !source.game_attributes.colors.is_empty();
        let mut corner_uv1 = if has_uv1 {
            Vec::with_capacity(tri_count)
        } else {
            vec![[[0.; 2]; 3]; tri_count]
        };
        let mut corner_colors = if has_colors {
            Vec::with_capacity(tri_count)
        } else {
            vec![[[1.; 4]; 3]; tri_count]
        };
        let mut materials = Vec::with_capacity(tri_count);
        let mut cached_face: Option<(FaceId, &PolyFace)> = None;
        for (&face_id, &tri) in self
            .triangulation
            .triangle_faces
            .iter()
            .zip(&self.triangulation.mesh.triangles)
        {
            let f = match cached_face {
                Some((cid, cf)) if cid == face_id => cf,
                _ => {
                    let cf = &source.faces[&face_id];
                    cached_face = Some((face_id, cf));
                    cf
                }
            };
            materials.push(f.material);
            if has_uv1 {
                let uv1 = source.game_attributes.uv1.get(&face_id);
                corner_uv1.push(tri.map(|vi| {
                    uv1.map_or([0.; 2], |v| {
                        let vid = self.triangulation.vertex_ids[vi as usize];
                        let corner = f.vertices.iter().position(|&fv| fv == vid).unwrap();
                        v[corner]
                    })
                }));
            }
            if has_colors {
                let colors = source.game_attributes.colors.get(&face_id);
                corner_colors.push(tri.map(|vi| {
                    colors.map_or([1.; 4], |v| {
                        let vid = self.triangulation.vertex_ids[vi as usize];
                        let corner = f.vertices.iter().position(|&fv| fv == vid).unwrap();
                        v[corner]
                    })
                }));
            }
        }
        (corner_uv1, corner_colors, materials)
    }
    pub fn deform_pose(
        &self,
        source: &PolyMesh,
        d: &Definition,
        p: &Pose,
    ) -> Result<Deformed, ModelError> {
        let (positions, corner_normals, report, _) = self.evaluate_pose_core(d, p, true)?;
        let (corner_uv1, corner_colors, materials) = self.collect_corner_attributes(source);
        Ok(Deformed {
            positions,
            triangles: self.triangulation.mesh.triangles.clone(),
            corner_normals,
            corner_uvs: self.triangulation.mesh.corner_uvs.clone(),
            corner_uv1,
            corner_colors,
            materials,
            report,
        })
    }
    fn deform_pose_owned(
        mut self,
        source: &PolyMesh,
        d: &Definition,
        p: &Pose,
    ) -> Result<Deformed, ModelError> {
        validate_pose(d, p)?;
        let posed = self.world64_for_pose(d, p);
        let frames = self.skin_frames_from_posed(&posed);
        let positions = self.compute_positions(d, p, &frames)?;
        let (mut report, mut corner_normals) =
            self.evaluate_triangles(d, &frames, &positions, true);
        if report.collapsed_triangles.is_empty() {
            for ((_, dst), &pos) in self.snapshot_template.vertices.iter_mut().zip(&positions) {
                *dst = pos;
            }
            match spatial::check_intersections(&self.snapshot_template) {
                Ok(v) => report.intersections = v,
                Err(e) => report.intersection_check_error = Some(e.to_string()),
            }
            if let Ok(ns) = shading::corner_normals(&self.snapshot_template) {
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
        let (corner_uv1, corner_colors, materials) = self.collect_corner_attributes(source);
        Ok(Deformed {
            positions,
            triangles: self.triangulation.mesh.triangles,
            corner_normals,
            corner_uvs: self.triangulation.mesh.corner_uvs,
            corner_uv1,
            corner_colors,
            materials,
            report,
        })
    }
    pub fn deform_pose_report(&self, d: &Definition, p: &Pose) -> Result<PoseReport, ModelError> {
        let (_, _, report, _) = self.evaluate_pose_core(d, p, false)?;
        Ok(report)
    }
    pub fn deform_pose_report_and_positions(
        &self,
        d: &Definition,
        p: &Pose,
    ) -> Result<(Vec<[f32; 3]>, PoseReport), ModelError> {
        let (positions, _, report, _) = self.evaluate_pose_core(d, p, false)?;
        Ok((positions, report))
    }
    pub fn validate_poses_parallel(
        &self,
        d: &Definition,
        poses: &[&Pose],
    ) -> Result<Vec<PoseReport>, ModelError> {
        if poses.is_empty() {
            return Ok(Vec::new());
        }
        let (unique_poses, mapping) = deduplicate_poses(poses);
        let threads = spatial::cached_parallelism();
        let worker_count = threads.min(unique_poses.len());
        let unique_reports: Vec<PoseReport> = if worker_count <= 1 {
            let mut snapshot = self.clone_snapshot_template();
            unique_poses
                .iter()
                .map(|pose| {
                    self.evaluate_pose_core_with_scratch(d, pose, false, &mut snapshot)
                        .map(|(_, _, report, _)| report)
                })
                .collect::<Result<Vec<_>, _>>()?
        } else {
            let next_idx = std::sync::atomic::AtomicUsize::new(0);
            let worker_results: Vec<Vec<(usize, Result<PoseReport, ModelError>)>> =
                std::thread::scope(|scope| {
                    let next_ref = &next_idx;
                    let unique_ref = &unique_poses;
                    let mut handles = Vec::with_capacity(worker_count - 1);
                    for _ in 1..worker_count {
                        handles.push(scope.spawn(move || {
                            let mut local = Vec::new();
                            let mut snapshot: Option<PolyMesh> = None;
                            loop {
                                let u = next_ref.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                                if u >= unique_ref.len() {
                                    break;
                                }
                                let scratch =
                                    snapshot.get_or_insert_with(|| self.clone_snapshot_template());
                                let res = self
                                    .evaluate_pose_core_with_scratch(
                                        d,
                                        unique_ref[u],
                                        false,
                                        scratch,
                                    )
                                    .map(|(_, _, report, _)| report);
                                local.push((u, res));
                            }
                            local
                        }));
                    }
                    let mut main_local = Vec::new();
                    let mut snapshot: Option<PolyMesh> = None;
                    loop {
                        let u = next_ref.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if u >= unique_ref.len() {
                            break;
                        }
                        let scratch =
                            snapshot.get_or_insert_with(|| self.clone_snapshot_template());
                        let res = self
                            .evaluate_pose_core_with_scratch(d, unique_ref[u], false, scratch)
                            .map(|(_, _, report, _)| report);
                        main_local.push((u, res));
                    }
                    let mut all = Vec::with_capacity(worker_count);
                    all.push(main_local);
                    for h in handles {
                        all.push(h.join().expect("character skinning pose worker panicked"));
                    }
                    all
                });
            let mut slots: Vec<Option<Result<PoseReport, ModelError>>> =
                (0..unique_poses.len()).map(|_| None).collect();
            for chunk in worker_results {
                for (u, res) in chunk {
                    slots[u] = Some(res);
                }
            }
            let mut reports = Vec::with_capacity(unique_poses.len());
            for slot in slots {
                reports.push(slot.expect("missing pose validation slot")?);
            }
            reports
        };
        Ok(mapping
            .into_iter()
            .map(|u| unique_reports[u].clone())
            .collect())
    }
    /// Validates and atomically adds or replaces a [`MorphTarget`] on `def` using this
    /// precomputed context, avoiding redundant source validation and triangulation.
    pub fn add_or_replace_morph_target(
        &self,
        def: &mut Definition,
        target: MorphTarget,
    ) -> Result<PoseReport, ModelError> {
        valid_name(&target.name)?;
        if target.deltas.is_empty() {
            return Err(invalid("morph target requires at least one delta"));
        }
        let v_count = self.binding.vertex_count;
        let mut seen = vec![false; v_count];
        for delta in &target.deltas {
            let vi = delta.vertex as usize;
            if vi >= v_count
                || seen[vi]
                || delta.offset.iter().any(|x| !x.is_finite() || x.abs() > 1e6)
            {
                return Err(invalid(
                    "morph target deltas require unique in-bounds vertex indices and finite offsets",
                ));
            }
            seen[vi] = true;
        }
        let target_name = target.name.clone();
        let mut candidate = def.clone();
        if let Some(existing) = candidate
            .morph_targets
            .iter_mut()
            .find(|m| m.name == target_name)
        {
            *existing = target;
        } else {
            if candidate.morph_targets.len() >= MAX_MORPHS {
                return Err(invalid(format!(
                    "morph target count exceeds MAX_MORPHS ({MAX_MORPHS})"
                )));
            }
            candidate.morph_targets.push(target);
        }
        self.validate_definition(&candidate)?;
        let unit_pose = Pose {
            morph_weights: BTreeMap::from([(target_name, 1.0)]),
            ..Pose::default()
        };
        let report = self.deform_pose_report(&candidate, &unit_pose)?;
        if !report.geometry_valid {
            return Err(invalid(
                "morph target failed unit-weight geometry validation",
            ));
        }
        def.morph_targets = candidate.morph_targets;
        Ok(report)
    }
}
/// Batch-validates a list of poses in parallel using a single precomputed [`DeformContext`].
/// Deduplicates bit-identical poses and returns the first error in deterministic index order.
pub fn validate_poses_parallel(
    source: &PolyMesh,
    revision: u64,
    d: &Definition,
    poses: &[&Pose],
) -> Result<Vec<PoseReport>, ModelError> {
    let ctx = DeformContext::new(source, revision, d)?;
    ctx.validate_poses_parallel(d, poses)
}
/// Batch-validates all keyframes of `clip` in parallel using a single [`DeformContext`].
pub fn validate_clip_poses(
    source: &PolyMesh,
    revision: u64,
    d: &Definition,
    clip: &Clip,
) -> Result<Vec<PoseReport>, ModelError> {
    let poses: Vec<&Pose> = clip.keys.iter().map(|k| &k.pose).collect();
    validate_poses_parallel(source, revision, d, &poses)
}
/// Morph in bind space, then linear-blend skin. Invalid finite poses return an
/// inspectable report; a collapsed normal is represented by [0,0,0].
pub fn deform(
    source: &PolyMesh,
    revision: u64,
    d: &Definition,
    p: &Pose,
) -> Result<Deformed, ModelError> {
    spatial::with_intersection_audit_reuse(|| {
        let (computed_binding, triangulation) = validate_and_triangulate(source, revision, d)?;
        validate_pose(d, p)?;
        let ctx = DeformContext::from_validated(source, computed_binding, triangulation, d)?;
        ctx.deform_pose_owned(source, d, p)
    })
}

#[inline]
fn dqs_quat_dot(a: [f64; 4], b: [f64; 4]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3]
}

#[inline]
fn dqs_quat_mul(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

fn dqs_quat_from_mat3(r: [[f64; 3]; 3]) -> [f64; 4] {
    let trace = r[0][0] + r[1][1] + r[2][2];
    let q = if trace > 0.0 {
        let s = (trace + 1.0).sqrt() * 2.0;
        [
            (r[2][1] - r[1][2]) / s,
            (r[0][2] - r[2][0]) / s,
            (r[1][0] - r[0][1]) / s,
            0.25 * s,
        ]
    } else if r[0][0] > r[1][1] && r[0][0] > r[2][2] {
        let s = (1.0 + r[0][0] - r[1][1] - r[2][2]).max(0.0).sqrt() * 2.0;
        [
            0.25 * s,
            (r[0][1] + r[1][0]) / s,
            (r[0][2] + r[2][0]) / s,
            (r[2][1] - r[1][2]) / s,
        ]
    } else if r[1][1] > r[2][2] {
        let s = (1.0 + r[1][1] - r[0][0] - r[2][2]).max(0.0).sqrt() * 2.0;
        [
            (r[0][1] + r[1][0]) / s,
            0.25 * s,
            (r[1][2] + r[2][1]) / s,
            (r[0][2] - r[2][0]) / s,
        ]
    } else {
        let s = (1.0 + r[2][2] - r[0][0] - r[1][1]).max(0.0).sqrt() * 2.0;
        [
            (r[0][2] + r[2][0]) / s,
            (r[1][2] + r[2][1]) / s,
            0.25 * s,
            (r[1][0] - r[0][1]) / s,
        ]
    };
    let len = dqs_quat_dot(q, q).sqrt();
    if len > 1e-15 && len.is_finite() {
        [q[0] / len, q[1] / len, q[2] / len, q[3] / len]
    } else {
        [0.0, 0.0, 0.0, 1.0]
    }
}

fn dqs_mat3_from_quat(q: [f64; 4]) -> [[f64; 3]; 3] {
    let [x, y, z, w] = q;
    [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y - z * w),
            2.0 * (x * z + y * w),
        ],
        [
            2.0 * (x * y + z * w),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z - x * w),
        ],
        [
            2.0 * (x * z - y * w),
            2.0 * (y * z + x * w),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ]
}

/// Morph in bind space, then deform using **Dual-Quaternion Skinning (DQS)** (Kavan et al. 2008)
/// with antipodal shortest-path hemisphere alignment.
///
/// Unlike linear-blend skinning (LBS), blended dual quaternions remain pure rigid transforms
/// (`det(R) = +1`), preserving joint cross-sectional volume under large 120°–180° limb twists
/// without candy-wrapper collapse.
pub fn deform_mesh_dqs(
    source: &PolyMesh,
    skin: &CharacterSkin,
    pose: &Pose,
) -> Result<Deformed, ModelError> {
    let revision = skin.binding.source_revision;
    let (computed_binding, triangulation) = validate_and_triangulate(source, revision, skin)?;
    validate_pose(skin, pose)?;
    let mut ctx = DeformContext::from_validated(source, computed_binding, triangulation, skin)?;
    let posed = ctx.world64_for_pose(skin, pose);
    let frames = ctx.skin_frames_from_posed(&posed);

    // Convert every bone's rigid skinning frame `(R, t)` to unit dual quaternion `(q_r, q_d)`.
    let dual_quats: Vec<([f64; 4], [f64; 4])> = frames
        .iter()
        .map(|f| {
            let qr = dqs_quat_from_mat3(f.rotation);
            let tq = [f.translation[0], f.translation[1], f.translation[2], 0.0];
            let qd_raw = dqs_quat_mul(tq, qr);
            let qd = [
                0.5 * qd_raw[0],
                0.5 * qd_raw[1],
                0.5 * qd_raw[2],
                0.5 * qd_raw[3],
            ];
            (qr, qd)
        })
        .collect();

    // Apply bind-space morph target displacements first.
    let v_count = ctx.rest_positions_f64.len();
    let mut morph_displacements = vec![[0.0f64; 3]; v_count];
    if !pose.morph_weights.is_empty() && !skin.morph_targets.is_empty() {
        for m in &skin.morph_targets {
            let weight = f64::from(pose.morph_weights.get(&m.name).copied().unwrap_or(0.0));
            if weight == 0.0 {
                continue;
            }
            for delta in &m.deltas {
                let dst = &mut morph_displacements[delta.vertex as usize];
                dst[0] += f64::from(delta.offset[0]) * weight;
                dst[1] += f64::from(delta.offset[1]) * weight;
                dst[2] += f64::from(delta.offset[2]) * weight;
            }
        }
    }

    let mut positions = Vec::with_capacity(v_count);
    for (i, &rest_p) in ctx.rest_positions_f64.iter().enumerate() {
        let disp = morph_displacements[i];
        let point = [
            rest_p[0] + disp[0],
            rest_p[1] + disp[1],
            rest_p[2] + disp[2],
        ];
        let influences = &skin.weights[i];
        // Pick highest-weight influence as pivot for antipodal hemisphere alignment.
        let pivot_bone = influences
            .iter()
            .max_by(|a, b| {
                a.weight
                    .total_cmp(&b.weight)
                    .then_with(|| b.bone.cmp(&a.bone))
            })
            .map(|inf| inf.bone as usize)
            .unwrap_or(0);
        let q_pivot = dual_quats[pivot_bone].0;

        let mut br = [0.0f64; 4];
        let mut bd = [0.0f64; 4];
        for inf in influences {
            let (qr, qd) = dual_quats[inf.bone as usize];
            let sign = if dqs_quat_dot(qr, q_pivot) < 0.0 {
                -1.0
            } else {
                1.0
            };
            let w = sign * f64::from(inf.weight);
            for k in 0..4 {
                br[k] += w * qr[k];
                bd[k] += w * qd[k];
            }
        }

        let norm_r = dqs_quat_dot(br, br).sqrt();
        let transformed = if norm_r > 1e-12 && norm_r.is_finite() {
            let inv_r = 1.0 / norm_r;
            let qr = [br[0] * inv_r, br[1] * inv_r, br[2] * inv_r, br[3] * inv_r];
            // Enforce exact Plücker dual-quaternion orthogonality `dot(qr, qd) = 0`.
            let rd_proj = dqs_quat_dot(br, bd) * inv_r;
            let qd = [
                (bd[0] - qr[0] * rd_proj) * inv_r,
                (bd[1] - qr[1] * rd_proj) * inv_r,
                (bd[2] - qr[2] * rd_proj) * inv_r,
                (bd[3] - qr[3] * rd_proj) * inv_r,
            ];
            let rot = dqs_mat3_from_quat(qr);
            let qr_conj = [-qr[0], -qr[1], -qr[2], qr[3]];
            let tq = dqs_quat_mul(qd, qr_conj);
            let t = [2.0 * tq[0], 2.0 * tq[1], 2.0 * tq[2]];
            std::array::from_fn(|r| {
                rot[r][0] * point[0] + rot[r][1] * point[1] + rot[r][2] * point[2] + t[r]
            })
        } else {
            point
        };

        let position = transformed.map(|x| x as f32);
        if position.iter().any(|x| !x.is_finite() || x.abs() > 1e6) {
            return Err(unsupported(
                "DQS posed character coordinates exceed finite 1e6 bound",
            ));
        }
        positions.push(position);
    }

    let (mut report, mut corner_normals) = ctx.evaluate_triangles(skin, &frames, &positions, true);
    if report.collapsed_triangles.is_empty() {
        for ((_, dst), &pos) in ctx.snapshot_template.vertices.iter_mut().zip(&positions) {
            *dst = pos;
        }
        match spatial::check_intersections(&ctx.snapshot_template) {
            Ok(v) => report.intersections = v,
            Err(e) => report.intersection_check_error = Some(e.to_string()),
        }
        if let Ok(ns) = shading::corner_normals(&ctx.snapshot_template) {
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
    let (corner_uv1, corner_colors, materials) = ctx.collect_corner_attributes(source);
    Ok(Deformed {
        positions,
        triangles: ctx.triangulation.mesh.triangles,
        corner_normals,
        corner_uvs: ctx.triangulation.mesh.corner_uvs,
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
    spatial::with_intersection_audit_reuse(|| {
        let (computed_binding, triangulation) = validate_and_triangulate(source, revision, d)?;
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
        validate_pose(d, &key.pose)?;
        let ctx = DeformContext::from_validated(source, computed_binding, triangulation, d)?;
        ctx.deform_pose_owned(source, d, &key.pose)
    })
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
    spatial::with_intersection_audit_reuse(|| {
        let (_, t) = validate_and_triangulate(source, source_revision, d)?;
        let target_binding = binding(target, target_revision)?;
        if !max_distance.is_finite() || max_distance < 0. {
            return Err(invalid("transfer max_distance must be finite nonnegative"));
        }
        let index = spatial::SpatialIndex::new(source)?;
        let target_points: Vec<[f64; 3]> =
            target.vertices.values().map(|p| p.map(f64::from)).collect();
        let hits = index.nearest_batch(&target_points)?;
        let mut weights = Vec::with_capacity(hits.len());
        for hit_opt in hits {
            let hit = hit_opt.ok_or_else(|| invalid("transfer source has no triangles"))?;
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
        let out = Definition {
            version: 1,
            binding: target_binding.clone(),
            bones: d.bones.clone(),
            weights,
            morph_targets: vec![],
            clips: vec![],
        };
        validate_definition_with_binding(&target_binding, &out)?;
        Ok(out)
    })
}
mod auto_rig;
pub use auto_rig::*;
pub mod cloth_sim;
mod combat_stances;
pub use cloth_sim::*;
mod export;
pub use export::{glb, glb_with_textures};
pub mod foot_ik;
pub use foot_ik::*;
mod physics;
pub use physics::*;
pub mod retarget;
pub use retarget::*;
pub mod runtime;
pub use runtime::*;
mod transfer;
pub use transfer::*;
