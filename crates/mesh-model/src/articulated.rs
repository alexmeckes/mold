//! Immutable rigid hierarchy, bounded joints, scalar keyframe clips and attached
//! collision. No skinning, dynamics or inter-instance contact validation.
use super::*;
use crate::assembly::{self, Frame};
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum JointKind {
    Hinge { axis: [f32; 3], pivot: [f32; 3] },
    Slider { axis: [f32; 3] },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Joint {
    pub name: String,
    pub kind: JointKind,
    pub min: f32,
    pub max: f32,
    pub default: f32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub instance: String,
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub joint: Option<Joint>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Interpolation {
    #[default]
    Linear,
    Step,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Keyframe {
    pub time: f32,
    pub value: f32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Track {
    pub joint: String,
    pub keys: Vec<Keyframe>,
    #[serde(default)]
    pub interpolation: Interpolation,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Clip {
    pub name: String,
    pub tracks: Vec<Track>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Attachment {
    pub name: String,
    pub instance: String,
    pub shape: collision::Shape,
    pub frame: Frame,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Rig {
    pub links: Vec<Link>,
    #[serde(default)]
    pub clips: Vec<Clip>,
    #[serde(default)]
    pub colliders: Vec<Attachment>,
}
#[derive(Clone, Debug, PartialEq, Serialize, schemars::JsonSchema)]
pub struct JointState {
    pub instance: String,
    pub value: f32,
    /// Posed parent-to-joint anchor before joint motion, in kernel world coordinates.
    pub world_frame: Frame,
}
#[derive(Clone, Debug, PartialEq, Serialize, schemars::JsonSchema)]
pub struct Posed {
    pub assembly: assembly::Output,
    pub local_frames: BTreeMap<String, Frame>,
    pub joints: BTreeMap<String, JointState>,
    pub collision: Option<collision::Output>,
}
fn valid_name(n: &str) -> Result<(), ModelError> {
    if n.is_empty() || n.len() > 128 || n.chars().any(char::is_control) {
        Err(invalid("rig names require 1..128 non-control characters"))
    } else {
        Ok(())
    }
}
impl Joint {
    pub fn pivot(&self) -> [f32; 3] {
        match self.kind {
            JointKind::Hinge { pivot, .. } => pivot,
            JointKind::Slider { .. } => [0.; 3],
        }
    }
    pub fn axis(&self) -> [f32; 3] {
        match self.kind {
            JointKind::Hinge { axis, .. } | JointKind::Slider { axis } => axis,
        }
    }
    fn check_value(&self, v: f32) -> Result<(), ModelError> {
        if !v.is_finite() || v < self.min || v > self.max {
            Err(invalid("joint value is nonfinite or outside limits"))
        } else {
            Ok(())
        }
    }
    /// Motion is expressed in the instance's unposed local frame. Hinge values are radians.
    pub fn motion(&self, value: f32) -> Frame {
        match self.kind {
            JointKind::Slider { axis } => Frame {
                translation: axis.map(|x| x * value),
                ..Frame::default()
            },
            JointKind::Hinge { axis, .. } => {
                let [x, y, z] = axis;
                let c = value.cos();
                let s = value.sin();
                let t = 1. - c;
                Frame {
                    translation: [0.; 3],
                    rotation: [
                        [t * x * x + c, t * x * y - s * z, t * x * z + s * y],
                        [t * x * y + s * z, t * y * y + c, t * y * z - s * x],
                        [t * x * z - s * y, t * y * z + s * x, t * z * z + c],
                    ],
                }
            }
        }
    }
}
/// Validated topological order and bind-local frames, useful to asset exporters.
pub struct Layout<'a> {
    pub links: Vec<&'a Link>,
    pub rest: BTreeMap<String, Frame>,
    pub joints: BTreeMap<String, &'a Joint>,
}
pub fn layout<'a>(base: &assembly::Output, rig: &'a Rig) -> Result<Layout<'a>, ModelError> {
    assembly::validate_output(base)?;
    if rig.links.len() != base.instances.len()
        || rig.links.len() > 1024
        || rig.clips.len() > 16
        || rig.colliders.len() > 64
    {
        return Err(invalid(
            "rig requires exactly one link per instance, <=16 clips and <=64 colliders",
        ));
    }
    let instances = base
        .instances
        .iter()
        .map(|i| (i.name.as_str(), i))
        .collect::<BTreeMap<_, _>>();
    let mut links = BTreeMap::new();
    let mut joints = BTreeMap::new();
    for link in &rig.links {
        valid_name(&link.instance)?;
        if !instances.contains_key(link.instance.as_str())
            || links.insert(link.instance.as_str(), link).is_some()
        {
            return Err(invalid("rig link references missing or duplicate instance"));
        }
        if let Some(parent) = &link.parent
            && (parent == &link.instance || !instances.contains_key(parent.as_str()))
        {
            return Err(invalid("invalid rig parent"));
        }
        if let Some(j) = &link.joint {
            valid_name(&j.name)?;
            if joints.insert(j.name.clone(), j).is_some()
                || !j.min.is_finite()
                || !j.max.is_finite()
                || j.min > j.max
            {
                return Err(invalid("invalid joint name/limits"));
            }
            j.check_value(j.default)?;
            let axis = j.axis();
            let n = axis.iter().map(|x| (*x as f64).powi(2)).sum::<f64>();
            if axis.iter().chain(j.pivot().iter()).any(|x| !x.is_finite()) || (n - 1.).abs() > 1e-5
            {
                return Err(invalid(
                    "joint axis must be a finite unit direction and pivot finite",
                ));
            }
        }
    }
    let mut ordered = vec![];
    let mut done = BTreeSet::new();
    while ordered.len() < links.len() {
        let before = ordered.len();
        for (name, link) in &links {
            if !done.contains(name)
                && link
                    .parent
                    .as_ref()
                    .is_none_or(|p| done.contains(&p.as_str()))
            {
                done.insert(*name);
                ordered.push(*link);
            }
        }
        if ordered.len() == before {
            return Err(invalid("rig hierarchy contains a cycle"));
        }
    }
    let mut rest = BTreeMap::new();
    for link in &ordered {
        let world = &instances[link.instance.as_str()].frame;
        let local = if let Some(p) = &link.parent {
            instances[p.as_str()].frame.inverse().compose(world)
        } else {
            world.clone()
        };
        local.validate()?;
        rest.insert(link.instance.clone(), local);
    }
    let mut clip_names = BTreeSet::new();
    let mut total_keys = 0;
    for clip in &rig.clips {
        valid_name(&clip.name)?;
        if !clip_names.insert(&clip.name) || clip.tracks.is_empty() || clip.tracks.len() > 128 {
            return Err(invalid("clips require unique names and 1..128 tracks"));
        }
        let mut tracks = BTreeSet::new();
        for track in &clip.tracks {
            let j = joints
                .get(&track.joint)
                .ok_or_else(|| invalid("clip references missing joint"))?;
            if !tracks.insert(&track.joint) || track.keys.is_empty() || track.keys.len() > 1024 {
                return Err(invalid(
                    "clip requires unique joint tracks with 1..1024 keys",
                ));
            }
            total_keys += track.keys.len();
            if total_keys > 8192 {
                return Err(unsupported("rig clip key budget 8192"));
            }
            for (i, k) in track.keys.iter().enumerate() {
                j.check_value(k.value)?;
                if !k.time.is_finite()
                    || k.time < 0.
                    || k.time > 86400.
                    || i > 0 && k.time <= track.keys[i - 1].time
                {
                    return Err(invalid(
                        "key times must be strictly increasing in 0..86400 seconds",
                    ));
                }
                if i > 0
                    && matches!(j.kind, JointKind::Hinge { .. })
                    && track.interpolation == Interpolation::Linear
                    && (k.value - track.keys[i - 1].value).abs() >= std::f32::consts::PI
                {
                    return Err(unsupported(
                        "linear hinge intervals must rotate less than pi; add intermediate keys",
                    ));
                }
            }
        }
    }
    let mut names = BTreeSet::new();
    for a in &rig.colliders {
        valid_name(&a.name)?;
        if !names.insert(&a.name) || !instances.contains_key(a.instance.as_str()) {
            return Err(invalid("duplicate collider or missing attached instance"));
        }
        a.frame.validate()?;
    }
    Ok(Layout {
        links: ordered,
        rest,
        joints,
    })
}
pub fn pose(
    base: &assembly::Output,
    rig: &Rig,
    values: &BTreeMap<String, f32>,
) -> Result<Posed, ModelError> {
    let l = layout(base, rig)?;
    pose_with_layout(base, rig, &l, values)
}
fn pose_with_layout(
    base: &assembly::Output,
    rig: &Rig,
    l: &Layout<'_>,
    values: &BTreeMap<String, f32>,
) -> Result<Posed, ModelError> {
    for (name, v) in values {
        l.joints
            .get(name)
            .ok_or_else(|| invalid("pose references missing joint"))?
            .check_value(*v)?;
    }
    let mut worlds = BTreeMap::<String, Frame>::new();
    let mut locals = BTreeMap::new();
    let mut joints = BTreeMap::new();
    for link in &l.links {
        let parent = link
            .parent
            .as_ref()
            .map(|p| worlds[p].clone())
            .unwrap_or_default();
        let rest = &l.rest[&link.instance];
        let local = if let Some(j) = &link.joint {
            let value = *values.get(&j.name).unwrap_or(&j.default);
            let anchor = Frame {
                translation: j.pivot(),
                ..Frame::default()
            };
            let joint_anchor = rest.compose(&anchor);
            let world_frame = parent.compose(&joint_anchor);
            world_frame.validate()?;
            joints.insert(
                j.name.clone(),
                JointState {
                    instance: link.instance.clone(),
                    value,
                    world_frame,
                },
            );
            joint_anchor
                .compose(&j.motion(value))
                .compose(&anchor.inverse())
        } else {
            rest.clone()
        };
        let world = parent.compose(&local);
        world.validate()?;
        worlds.insert(link.instance.clone(), world);
        locals.insert(link.instance.clone(), local);
    }
    let mut assembly = base.clone();
    for i in &mut assembly.instances {
        i.frame = worlds[&i.name].clone();
    }
    assembly::validate_output(&assembly)?;
    let collision = if rig.colliders.is_empty() {
        None
    } else {
        let spec = collision::Spec {
            parts: rig
                .colliders
                .iter()
                .map(|a| collision::Part {
                    name: a.name.clone(),
                    shape: a.shape.clone(),
                    frame: worlds[&a.instance].compose(&a.frame),
                })
                .collect(),
        };
        Some(collision::build(&spec)?)
    };
    Ok(Posed {
        assembly,
        local_frames: locals,
        joints,
        collision,
    })
}
/// Clamp before/after each track's key range; interpolate scalar joint values.
/// LINEAR hinges export as quaternion interpolation, with each interval < pi.
pub fn sample_clip(
    base: &assembly::Output,
    rig: &Rig,
    clip: &str,
    time: f32,
) -> Result<Posed, ModelError> {
    let l = layout(base, rig)?;
    if !time.is_finite() || time < 0. {
        return Err(invalid("clip sample time must be finite and nonnegative"));
    }
    let clip = rig
        .clips
        .iter()
        .find(|c| c.name == clip)
        .ok_or_else(|| invalid("missing clip"))?;
    let values = clip
        .tracks
        .iter()
        .map(|t| (t.joint.clone(), sample_track(t, time)))
        .collect();
    pose_with_layout(base, rig, &l, &values)
}
fn sample_track(track: &Track, time: f32) -> f32 {
    if time <= track.keys[0].time {
        return track.keys[0].value;
    }
    for pair in track.keys.windows(2) {
        if time < pair[1].time {
            return if track.interpolation == Interpolation::Step {
                pair[0].value
            } else {
                let t = (time - pair[0].time) / (pair[1].time - pair[0].time);
                pair[0].value * (1. - t) + pair[1].value * t
            };
        }
    }
    track.keys.last().unwrap().value
}
