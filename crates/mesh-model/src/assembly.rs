//! Reusable parts and rigid socket placement, independent of modeling history.
use super::*;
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
    for i in &spec.instances {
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
    validate_output(&out)?;
    Ok(out)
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
        name(n)?;
        validate(&p.mesh)?;
        if p.mesh.faces.is_empty() {
            return Err(invalid("assembly parts require a nonempty surface"));
        }
        if p.pivot.iter().any(|x| !x.is_finite()) || p.sockets.len() > 128 {
            return Err(invalid("invalid part pivot/socket budget"));
        }
        for (n, f) in &p.sockets {
            name(n)?;
            f.validate()?;
        }
    }
    let mut names = BTreeSet::new();
    for i in &out.instances {
        name(&i.name)?;
        if !names.insert(&i.name) || !out.parts.contains_key(&i.part) {
            return Err(invalid("duplicate instance or missing part"));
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
