//! Reusable parts and rigid socket placement, independent of modeling history.
use super::*;
mod translation_precision;
pub use translation_precision::{OffsetTranslation, validate_offset_translation};
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Frame {
    pub translation: [f32; 3],
    pub rotation: [[f32; 3]; 3],
}
impl Default for Frame {
    fn default() -> Self {
        Self {
            translation: [0.; 3],
            rotation: IDENTITY,
        }
    }
}
impl Frame {
    pub fn validate(&self) -> Result<(), ModelError> {
        if self
            .translation
            .iter()
            .chain(self.rotation.iter().flatten())
            .any(|x| !x.is_finite())
        {
            return Err(invalid("assembly frame must be finite"));
        }
        for i in 0..3 {
            for j in 0..3 {
                let d = (0..3)
                    .map(|k| self.rotation[k][i] as f64 * self.rotation[k][j] as f64)
                    .sum::<f64>();
                if (d - if i == j { 1. } else { 0. }).abs() > 1e-5 {
                    return Err(invalid("assembly frame requires orthonormal rotation"));
                }
            }
        }
        let a = self.rotation[0].map(f64::from);
        let b = self.rotation[1].map(f64::from);
        let c = self.rotation[2].map(f64::from);
        if dot(a, cross(b, c)) < 0.99999 {
            return Err(invalid("assembly rotation must preserve handedness"));
        }
        Ok(())
    }
    pub fn transform_point(&self, p: [f32; 3]) -> [f32; 3] {
        std::array::from_fn(|i| {
            self.translation[i] + (0..3).map(|j| self.rotation[i][j] * p[j]).sum::<f32>()
        })
    }
    pub fn compose(&self, b: &Self) -> Self {
        Self {
            translation: self.transform_point(b.translation),
            rotation: std::array::from_fn(|i| {
                std::array::from_fn(|j| {
                    (0..3).map(|k| self.rotation[i][k] * b.rotation[k][j]).sum()
                })
            }),
        }
    }
    pub fn inverse(&self) -> Self {
        let rotation = std::array::from_fn(|i| std::array::from_fn(|j| self.rotation[j][i]));
        Self {
            translation: std::array::from_fn(|i| {
                -(0..3)
                    .map(|j| rotation[i][j] * self.translation[j])
                    .sum::<f32>()
            }),
            rotation,
        }
    }
}
/// Convert authored f64 frame components once, with an explicit absolute
/// per-component conversion bound. Rotation validity remains independently guarded.
pub fn checked_frame(
    translation: [f64; 3],
    rotation: [[f64; 3]; 3],
    tolerance: f64,
) -> Result<Frame, ModelError> {
    if !tolerance.is_finite() || tolerance < 0. {
        return Err(invalid(
            "frame conversion tolerance must be finite and nonnegative",
        ));
    }
    let convert = |x: f64| -> Result<f32, ModelError> {
        let y = x as f32;
        if !x.is_finite()
            || !y.is_finite()
            || (x != 0. && y == 0.)
            || (f64::from(y) - x).abs() > tolerance
        {
            return Err(invalid(
                "frame f64-to-f32 conversion exceeds authored tolerance or representable range",
            ));
        }
        Ok(y)
    };
    let mut frame = Frame::default();
    for i in 0..3 {
        frame.translation[i] = convert(translation[i])?;
        for (dst, &src) in frame.rotation[i].iter_mut().zip(&rotation[i]) {
            *dst = convert(src)?;
        }
    }
    frame.validate()?;
    Ok(frame)
}

/// Rotate a represented immutable base frame in world coordinates about an
/// authored f64 pivot and unit axis. Angles are radians; axes are never normalized.
pub fn pivoted_frame(
    base: &Frame,
    pivot: [f64; 3],
    axis: [f64; 3],
    angle: f64,
    tolerance: f64,
) -> Result<Frame, ModelError> {
    base.validate()?;
    let (translation, rotation) = pivoted_components(
        base.translation.map(f64::from),
        base.rotation.map(|r| r.map(f64::from)),
        pivot,
        axis,
        angle,
    )?;
    checked_frame(translation, rotation, tolerance)
}

/// Authored f64 rigid-frame components, before ordinary frame conversion.
pub type FrameComponents = ([f64; 3], [[f64; 3]; 3]);
/// Apply an absolute pivoted rotation without prematurely rounding intermediate
/// positions. Call `checked_frame` once after all authored arithmetic.
pub fn pivoted_components(
    base_translation: [f64; 3],
    base_rotation: [[f64; 3]; 3],
    pivot: [f64; 3],
    axis: [f64; 3],
    angle: f64,
) -> Result<FrameComponents, ModelError> {
    if base_translation
        .iter()
        .chain(base_rotation.iter().flatten())
        .any(|v| !v.is_finite())
        || pivot.iter().chain(axis.iter()).any(|v| !v.is_finite())
        || !angle.is_finite()
        || (dot(axis, axis) - 1.).abs() > 1e-10
    {
        return Err(invalid(
            "pivoted frame requires finite pivot/angle and unit axis within 1e-10 squared-length error",
        ));
    }
    if angle == 0. {
        return Ok((base_translation, base_rotation));
    }
    let (s, c) = angle.sin_cos();
    let skew = [
        [0., -axis[2], axis[1]],
        [axis[2], 0., -axis[0]],
        [-axis[1], axis[0], 0.],
    ];
    let r: [[f64; 3]; 3] = std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            c * if i == j { 1. } else { 0. } + (1. - c) * axis[i] * axis[j] + s * skew[i][j]
        })
    });
    let translation = std::array::from_fn(|i| {
        pivot[i]
            + (0..3)
                .map(|j| r[i][j] * (base_translation[j] - pivot[j]))
                .sum::<f64>()
    });
    let rotation = std::array::from_fn(|i| {
        std::array::from_fn(|j| (0..3).map(|k| r[i][k] * base_rotation[k][j]).sum())
    });
    if translation
        .iter()
        .chain(rotation.iter().flatten())
        .any(|v| !v.is_finite())
    {
        return Err(invalid(
            "pivoted frame arithmetic produced nonfinite components",
        ));
    }
    Ok((translation, rotation))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Part {
    pub name: String,
    pub faces: Vec<FaceId>,
    pub pivot: [f32; 3],
    /// Socket frames are already local to the part pivot; pivot is not subtracted again.
    #[serde(default)]
    pub sockets: BTreeMap<String, Frame>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Placement {
    Frame {
        frame: Frame,
    },
    Snap {
        target_instance: String,
        target_socket: String,
        source_socket: String,
    },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Instance {
    pub name: String,
    pub part: String,
    pub placement: Placement,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    pub parts: Vec<Part>,
    pub instances: Vec<Instance>,
}
#[derive(Clone, Debug, PartialEq, Serialize, schemars::JsonSchema)]
pub struct ResolvedPart {
    pub mesh: PolyMesh,
    pub pivot: [f32; 3],
    pub sockets: BTreeMap<String, Frame>,
}
#[derive(Clone, Debug, PartialEq, Serialize, schemars::JsonSchema)]
pub struct ResolvedInstance {
    pub name: String,
    pub part: String,
    pub frame: Frame,
}
#[derive(Clone, Debug, PartialEq, Serialize, schemars::JsonSchema)]
pub struct Output {
    pub parts: BTreeMap<String, ResolvedPart>,
    pub instances: Vec<ResolvedInstance>,
}
/// An immutable assembly whose source meshes and placements have been validated.
/// The owned payload cannot be mutated through this proof, including after clone.
#[derive(Clone, Debug)]
pub struct PreparedOutput(std::sync::Arc<Output>);
impl PreparedOutput {
    /// Validate arbitrary resolved input, including an empty prototype assembly.
    pub fn new(output: Output) -> Result<Self, ModelError> {
        crate::subassemblies::validate_flat(&output)?;
        Ok(Self(std::sync::Arc::new(output)))
    }
    /// Resolve arbitrary part-local meshes and placements with the full source
    /// and placement checks, retaining the validated result as an immutable proof.
    pub fn resolve_parts(
        parts: BTreeMap<String, ResolvedPart>,
        instances: &[Instance],
    ) -> Result<Self, ModelError> {
        let output = resolve_parts(parts, instances)?;
        Ok(Self(std::sync::Arc::new(output)))
    }
    pub fn output(&self) -> &Output {
        &self.0
    }
    /// Replace socket metadata and resolve ordered placements while retaining
    /// exactly this proof's source meshes and pivots. Every source part must have
    /// an entry in `sockets`, including parts with no sockets. The caller cannot
    /// supply or mutate source geometry through this replacement.
    pub fn replace_bindings(
        &self,
        sockets: BTreeMap<String, BTreeMap<String, Frame>>,
        instances: &[Instance],
    ) -> Result<Self, ModelError> {
        if !self.0.parts.keys().eq(sockets.keys()) {
            return Err(invalid("prepared socket maps must match source parts"));
        }
        let mut parts = self.0.parts.clone();
        for (part, sockets) in sockets {
            parts.get_mut(&part).unwrap().sockets = sockets;
        }
        let output = if instances.is_empty() {
            // Staging permits an empty prototype list, with the same metadata
            // checks as validate_flat. Meshes/pivots are retained from this proof.
            for (name, part) in &parts {
                crate::subassemblies::validate_staged_part_metadata(
                    name,
                    part.pivot,
                    &part.sockets,
                )?;
            }
            Output {
                parts,
                instances: vec![],
            }
        } else {
            resolve_parts_internal(parts, instances, true)?
        };
        Ok(Self(std::sync::Arc::new(output)))
    }
}
fn name(n: &str) -> Result<(), ModelError> {
    if n.is_empty() || n.len() > 128 || n.chars().any(|c| c.is_control()) {
        Err(invalid(
            "assembly names require 1..128 non-control characters",
        ))
    } else {
        Ok(())
    }
}
pub fn resolve(source: &PolyMesh, spec: &Spec) -> Result<Output, ModelError> {
    validate(source)?;
    if spec.parts.is_empty()
        || spec.parts.len() > 128
        || spec.instances.is_empty()
        || spec.instances.len() > 1024
    {
        return Err(invalid(
            "assembly requires 1..128 parts and 1..1024 instances",
        ));
    }
    let mut out = Output {
        parts: BTreeMap::new(),
        instances: vec![],
    };
    for p in &spec.parts {
        name(&p.name)?;
        if out.parts.contains_key(&p.name) || p.pivot.iter().any(|x| !x.is_finite()) {
            return Err(invalid("duplicate part or nonfinite pivot"));
        }
        if p.sockets.len() > 128 {
            return Err(unsupported("socket budget 128 per part"));
        }
        for (n, f) in &p.sockets {
            name(n)?;
            f.validate()?;
        }
        let mut m = source.clone();
        let selected = p.faces.iter().copied().collect::<BTreeSet<_>>();
        if selected.is_empty()
            || selected.len() != p.faces.len()
            || selected.iter().any(|f| !m.faces.contains_key(f))
        {
            return Err(invalid("part requires unique live faces"));
        }
        m.faces.retain(|f, _| selected.contains(f));
        m.game_attributes.colors.retain(|f, _| selected.contains(f));
        m.game_attributes.uv1.retain(|f, _| selected.contains(f));
        prune(&mut m);
        rebuild_edges(&mut m)?;
        for point in m.vertices.values_mut() {
            for (component, pivot) in point.iter_mut().zip(p.pivot) {
                *component -= pivot;
            }
        }
        validate(&m)?;
        out.parts.insert(
            p.name.clone(),
            ResolvedPart {
                mesh: m,
                pivot: p.pivot,
                sockets: p.sockets.clone(),
            },
        );
    }
    resolve_parts(out.parts, &spec.instances)
}

/// Resolve placements over independent part-local meshes, without joining their
/// validation domains. `ResolvedPart::mesh` is already local: its informational
/// pivot is not subtracted again. Parts may share IDs and local coordinates.
pub fn resolve_parts(
    parts: BTreeMap<String, ResolvedPart>,
    instances: &[Instance],
) -> Result<Output, ModelError> {
    resolve_parts_internal(parts, instances, false)
}

// `sources_prepared` is available only to this module's immutable proof method;
// public arbitrary-mesh entry points always audit every source mesh.
fn resolve_parts_internal(
    parts: BTreeMap<String, ResolvedPart>,
    instances: &[Instance],
    sources_prepared: bool,
) -> Result<Output, ModelError> {
    if parts.is_empty() || parts.len() > 128 || instances.is_empty() || instances.len() > 1024 {
        return Err(invalid(
            "assembly requires 1..128 parts and 1..1024 instances",
        ));
    }
    // Validate socket frames before using inverse/compose. Full individual mesh
    // validation and placed-position checks still run before returning output.
    for (n, p) in &parts {
        validate_part_metadata(n, p)?;
    }
    let mut out = Output {
        parts,
        instances: vec![],
    };
    for i in instances {
        name(&i.name)?;
        if out.instances.iter().any(|j| j.name == i.name) {
            return Err(invalid("duplicate assembly instance"));
        }
        let part = out
            .parts
            .get(&i.part)
            .ok_or_else(|| invalid("unknown assembly part"))?;
        let frame = match &i.placement {
            Placement::Frame { frame } => {
                frame.validate()?;
                frame.clone()
            }
            Placement::Snap {
                target_instance,
                target_socket,
                source_socket,
            } => {
                let target=out.instances.iter().find(|j|&j.name==target_instance).ok_or_else(||invalid("snap target must be an earlier instance (no forward references/cycles)"))?;
                let target_part = &out.parts[&target.part];
                let target_socket = target_part
                    .sockets
                    .get(target_socket)
                    .ok_or_else(|| invalid("unknown target socket"))?;
                let source_socket = part
                    .sockets
                    .get(source_socket)
                    .ok_or_else(|| invalid("unknown source socket"))?;
                target
                    .frame
                    .compose(target_socket)
                    .compose(&source_socket.inverse())
            }
        };
        frame.validate()?;
        out.instances.push(ResolvedInstance {
            name: i.name.clone(),
            part: i.part.clone(),
            frame,
        });
    }
    if sources_prepared {
        validate_placements(&out, |_| false)?;
    } else {
        validate_output(&out)?;
    }
    Ok(out)
}

fn validate_part_metadata(n: &str, p: &ResolvedPart) -> Result<(), ModelError> {
    name(n)?;
    if p.pivot.iter().any(|x| !x.is_finite()) || p.sockets.len() > 128 {
        return Err(invalid("invalid part pivot/socket budget"));
    }
    for (n, f) in &p.sockets {
        name(n)?;
        f.validate()?;
    }
    Ok(())
}

/// Validate a resolved assembly supplied by a Rust caller before export.
pub fn validate_output(out: &Output) -> Result<(), ModelError> {
    if out.parts.is_empty()
        || out.parts.len() > 128
        || out.instances.is_empty()
        || out.instances.len() > 1024
    {
        return Err(invalid("assembly output budget exceeded"));
    }
    for (n, p) in &out.parts {
        validate_part_metadata(n, p)?;
        validate(&p.mesh)?;
        if p.mesh.faces.is_empty() {
            return Err(invalid("assembly parts require a nonempty surface"));
        }
    }
    validate_placements(out, |_| false)
}

// Only immutable prepared sources may reach this helper without a source audit.
// Reused placements have already passed these exact checks against those sources.
pub(crate) fn validate_placements(
    out: &Output,
    reused: impl Fn(usize) -> bool,
) -> Result<(), ModelError> {
    let mut names = BTreeSet::new();
    for (index, i) in out.instances.iter().enumerate() {
        name(&i.name)?;
        if !names.insert(&i.name) || !out.parts.contains_key(&i.part) {
            return Err(invalid("duplicate instance or missing part"));
        }
        if reused(index) {
            continue;
        }
        i.frame.validate()?;
        for socket in out.parts[&i.part].sockets.values() {
            i.frame.compose(socket).validate()?;
        }
        if out.parts[&i.part]
            .mesh
            .vertices
            .values()
            .any(|p| i.frame.transform_point(*p).iter().any(|v| !v.is_finite()))
        {
            return Err(invalid("assembly world transform overflows positions"));
        }
    }
    Ok(())
}
