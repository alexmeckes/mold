//! Transactional multi-object scene graph with deterministic parent hierarchies
//! and geometric mating constraints (`FaceToFace`, `Coaxial`, `SnapToSurface`).

use crate::{DocumentError, GameAssetState, Result};
use mesh_model::{PolyMesh, assembly::Frame, spatial::SpatialIndex};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Maximum number of nodes allowed in a transactional [`SceneGraph`].
pub const MAX_SCENE_NODES: usize = 256;

/// Deterministic geometric mating constraint positioning one [`SceneNode`] relative to another.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum MateConstraint {
    /// Aligns `source_normal` to oppose `target_face_normal` (`-target_face_normal`) and seats
    /// the source support face flush at `target_face_point + gap * target_face_normal`.
    FaceToFace {
        target_node: String,
        source_normal: [f32; 3],
        target_face_point: [f32; 3],
        target_face_normal: [f32; 3],
        #[serde(default)]
        gap: f32,
    },
    /// Aligns `source_axis` collinearly with the target axis `(target_axis_origin, target_axis_dir)`
    /// shifted along the target axis by `axial_offset`.
    Coaxial {
        target_node: String,
        source_axis: [f32; 3],
        target_axis_origin: [f32; 3],
        target_axis_dir: [f32; 3],
        #[serde(default)]
        axial_offset: f32,
    },
    /// Casts a world-space ray `(ray_origin, ray_dir)` against `target_node`'s BVH surface,
    /// placing the node at `hit_point + offset * surface_normal` and optionally aligning local
    /// `+Z` with the hit surface normal.
    SnapToSurface {
        target_node: String,
        ray_origin: [f32; 3],
        ray_dir: [f32; 3],
        #[serde(default)]
        normal_align: bool,
        #[serde(default)]
        offset: f32,
    },
}

impl MateConstraint {
    /// Returns the name of the referenced target node.
    pub fn target_node(&self) -> &str {
        match self {
            Self::FaceToFace { target_node, .. }
            | Self::Coaxial { target_node, .. }
            | Self::SnapToSurface { target_node, .. } => target_node,
        }
    }

    /// Validates finiteness and non-zero direction vectors.
    pub fn validate(&self) -> Result<()> {
        match self {
            Self::FaceToFace {
                target_node,
                source_normal,
                target_face_point,
                target_face_normal,
                gap,
            } => {
                if !valid_node_name(target_node) {
                    return Err(DocumentError::Invalid(
                        "invalid mate target_node name".into(),
                    ));
                }
                if source_normal
                    .iter()
                    .chain(target_face_point)
                    .chain(target_face_normal)
                    .any(|v| !v.is_finite())
                    || !gap.is_finite()
                {
                    return Err(DocumentError::Invalid(
                        "FaceToFace mate parameters must be finite".into(),
                    ));
                }
                if try_unit3(source_normal.map(f64::from)).is_none()
                    || try_unit3(target_face_normal.map(f64::from)).is_none()
                {
                    return Err(DocumentError::Invalid(
                        "FaceToFace mate requires non-zero source and target normals".into(),
                    ));
                }
            }
            Self::Coaxial {
                target_node,
                source_axis,
                target_axis_origin,
                target_axis_dir,
                axial_offset,
            } => {
                if !valid_node_name(target_node) {
                    return Err(DocumentError::Invalid(
                        "invalid mate target_node name".into(),
                    ));
                }
                if source_axis
                    .iter()
                    .chain(target_axis_origin)
                    .chain(target_axis_dir)
                    .any(|v| !v.is_finite())
                    || !axial_offset.is_finite()
                {
                    return Err(DocumentError::Invalid(
                        "Coaxial mate parameters must be finite".into(),
                    ));
                }
                if try_unit3(source_axis.map(f64::from)).is_none()
                    || try_unit3(target_axis_dir.map(f64::from)).is_none()
                {
                    return Err(DocumentError::Invalid(
                        "Coaxial mate requires non-zero source and target axes".into(),
                    ));
                }
            }
            Self::SnapToSurface {
                target_node,
                ray_origin,
                ray_dir,
                offset,
                ..
            } => {
                if !valid_node_name(target_node) {
                    return Err(DocumentError::Invalid(
                        "invalid mate target_node name".into(),
                    ));
                }
                if ray_origin.iter().chain(ray_dir).any(|v| !v.is_finite()) || !offset.is_finite() {
                    return Err(DocumentError::Invalid(
                        "SnapToSurface mate parameters must be finite".into(),
                    ));
                }
                if try_unit3(ray_dir.map(f64::from)).is_none() {
                    return Err(DocumentError::Invalid(
                        "SnapToSurface mate requires a non-zero ray_dir".into(),
                    ));
                }
            }
        }
        Ok(())
    }
}

/// One named object inside a transactional multi-object [`SceneGraph`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SceneNode {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    pub mesh: PolyMesh,
    #[serde(default)]
    pub local_transform: Frame,
    #[serde(default, skip_serializing_if = "GameAssetState::is_empty")]
    pub game_assets: GameAssetState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mate: Option<MateConstraint>,
}

/// Deterministic hierarchical multi-object scene graph stored transactionally in [`crate::Content`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SceneGraph {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub nodes: BTreeMap<String, SceneNode>,
}

fn valid_node_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control)
}

#[inline]
fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn cross3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[inline]
fn add3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn scale3(v: [f64; 3], s: f64) -> [f64; 3] {
    [v[0] * s, v[1] * s, v[2] * s]
}

fn try_unit3(v: [f64; 3]) -> Option<[f64; 3]> {
    let len = dot3(v, v).sqrt();
    if len.is_finite() && len > 1e-12 {
        Some(scale3(v, 1.0 / len))
    } else {
        None
    }
}

fn mat3_mul_vec(r: [[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| r[i][0] * v[0] + r[i][1] * v[1] + r[i][2] * v[2])
}

/// Minimum-angle right-handed orthonormal rotation matrix mapping unit vector `from` onto `to`.
fn rotation_aligning(from: [f64; 3], to: [f64; 3]) -> [[f64; 3]; 3] {
    let c = dot3(from, to).clamp(-1.0, 1.0);
    if c > 1.0 - 1e-12 {
        return [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    }
    if c < -1.0 + 1e-12 {
        // 180-degree rotation around a deterministic axis perpendicular to `from`.
        let ref_axis = if from[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let axis = try_unit3(cross3(from, ref_axis)).unwrap_or([0.0, 0.0, 1.0]);
        let [x, y, z] = axis;
        return [
            [2.0 * x * x - 1.0, 2.0 * x * y, 2.0 * x * z],
            [2.0 * y * x, 2.0 * y * y - 1.0, 2.0 * y * z],
            [2.0 * z * x, 2.0 * z * y, 2.0 * z * z - 1.0],
        ];
    }
    let v = cross3(from, to);
    let s = dot3(v, v).sqrt();
    let axis = scale3(v, 1.0 / s);
    let [x, y, z] = axis;
    let one_c = 1.0 - c;
    [
        [
            c + x * x * one_c,
            x * y * one_c - z * s,
            x * z * one_c + y * s,
        ],
        [
            y * x * one_c + z * s,
            c + y * y * one_c,
            y * z * one_c - x * s,
        ],
        [
            z * x * one_c - y * s,
            z * y * one_c + x * s,
            c + z * z * one_c,
        ],
    ]
}

fn frame_bit_eq(a: &Frame, b: &Frame) -> bool {
    a.translation.map(f32::to_bits) == b.translation.map(f32::to_bits)
        && a.rotation
            .iter()
            .flatten()
            .zip(b.rotation.iter().flatten())
            .all(|(x, y)| x.to_bits() == y.to_bits())
}

fn mate_bit_eq(a: &Option<MateConstraint>, b: &Option<MateConstraint>) -> bool {
    match (a, b) {
        (None, None) => true,
        (
            Some(MateConstraint::FaceToFace {
                target_node: t1,
                source_normal: s1,
                target_face_point: p1,
                target_face_normal: n1,
                gap: g1,
            }),
            Some(MateConstraint::FaceToFace {
                target_node: t2,
                source_normal: s2,
                target_face_point: p2,
                target_face_normal: n2,
                gap: g2,
            }),
        ) => {
            t1 == t2
                && s1.map(f32::to_bits) == s2.map(f32::to_bits)
                && p1.map(f32::to_bits) == p2.map(f32::to_bits)
                && n1.map(f32::to_bits) == n2.map(f32::to_bits)
                && g1.to_bits() == g2.to_bits()
        }
        (
            Some(MateConstraint::Coaxial {
                target_node: t1,
                source_axis: s1,
                target_axis_origin: o1,
                target_axis_dir: d1,
                axial_offset: a1,
            }),
            Some(MateConstraint::Coaxial {
                target_node: t2,
                source_axis: s2,
                target_axis_origin: o2,
                target_axis_dir: d2,
                axial_offset: a2,
            }),
        ) => {
            t1 == t2
                && s1.map(f32::to_bits) == s2.map(f32::to_bits)
                && o1.map(f32::to_bits) == o2.map(f32::to_bits)
                && d1.map(f32::to_bits) == d2.map(f32::to_bits)
                && a1.to_bits() == a2.to_bits()
        }
        (
            Some(MateConstraint::SnapToSurface {
                target_node: t1,
                ray_origin: o1,
                ray_dir: d1,
                normal_align: na1,
                offset: off1,
            }),
            Some(MateConstraint::SnapToSurface {
                target_node: t2,
                ray_origin: o2,
                ray_dir: d2,
                normal_align: na2,
                offset: off2,
            }),
        ) => {
            t1 == t2
                && o1.map(f32::to_bits) == o2.map(f32::to_bits)
                && d1.map(f32::to_bits) == d2.map(f32::to_bits)
                && na1 == na2
                && off1.to_bits() == off2.to_bits()
        }
        _ => false,
    }
}

fn face_unit_normal(mesh: &PolyMesh, face_id: mesh_model::FaceId) -> Option<[f64; 3]> {
    let face = mesh.faces.get(&face_id)?;
    let outer_end = face
        .hole_starts
        .first()
        .copied()
        .map_or(face.vertices.len(), |s| s as usize)
        .min(face.vertices.len());
    if outer_end < 3 {
        return None;
    }
    let mut n = [0.0_f64; 3];
    for i in 0..outer_end {
        let a = mesh.vertices.get(&face.vertices[i])?.map(f64::from);
        let b = mesh
            .vertices
            .get(&face.vertices[(i + 1) % outer_end])?
            .map(f64::from);
        n[0] += (a[1] - b[1]) * (a[2] + b[2]);
        n[1] += (a[2] - b[2]) * (a[0] + b[0]);
        n[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    try_unit3(n)
}

impl SceneGraph {
    /// Returns `true` when the scene graph contains no nodes.
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Bit-exact structural comparison used for checkpoint deduplication.
    pub fn bit_eq(&self, other: &Self, mesh_eq: impl Fn(&PolyMesh, &PolyMesh) -> bool) -> bool {
        if self.nodes.len() != other.nodes.len() {
            return false;
        }
        self.nodes
            .iter()
            .zip(&other.nodes)
            .all(|((ka, a), (kb, b))| {
                ka == kb
                    && a.name == b.name
                    && a.parent == b.parent
                    && frame_bit_eq(&a.local_transform, &b.local_transform)
                    && a.game_assets.bit_eq(&b.game_assets)
                    && mate_bit_eq(&a.mate, &b.mate)
                    && mesh_eq(&a.mesh, &b.mesh)
            })
    }

    /// Validates names, parent references, acyclicity, local transforms, mating metadata,
    /// and optionally each node's `PolyMesh`.
    pub fn validate_with(&self, validate_meshes: bool) -> Result<()> {
        if self.nodes.len() > MAX_SCENE_NODES {
            return Err(DocumentError::Invalid(format!(
                "scene_graph exceeds maximum {MAX_SCENE_NODES} nodes"
            )));
        }
        for (key, node) in &self.nodes {
            if !valid_node_name(key) || key != &node.name {
                return Err(DocumentError::Invalid(format!(
                    "scene node key '{key}' must be valid and match node.name '{}'",
                    node.name
                )));
            }
            node.local_transform
                .validate()
                .map_err(|e| DocumentError::Invalid(format!("node '{key}' frame: {e}")))?;
            if let Some(parent) = &node.parent {
                if parent == key {
                    return Err(DocumentError::Invalid(format!(
                        "scene node '{key}' cannot be its own parent"
                    )));
                }
                if !self.nodes.contains_key(parent) {
                    return Err(DocumentError::Invalid(format!(
                        "scene node '{key}' references missing parent '{parent}'"
                    )));
                }
            }
            if let Some(mate) = &node.mate {
                mate.validate()?;
                let target = mate.target_node();
                if target == key {
                    return Err(DocumentError::Invalid(format!(
                        "scene node '{key}' cannot mate to itself"
                    )));
                }
                if !self.nodes.contains_key(target) {
                    return Err(DocumentError::Invalid(format!(
                        "scene node '{key}' mate references missing target '{target}'"
                    )));
                }
            }
            if validate_meshes {
                mesh_model::validate(&node.mesh).map_err(DocumentError::Model)?;
            }
        }
        // Detect parent cycles deterministically.
        for start in self.nodes.keys() {
            let mut visited = BTreeSet::new();
            let mut cur = Some(start.as_str());
            while let Some(name) = cur {
                if !visited.insert(name) {
                    return Err(DocumentError::Invalid(format!(
                        "scene_graph parent hierarchy contains a cycle involving '{name}'"
                    )));
                }
                cur = self.nodes.get(name).and_then(|n| n.parent.as_deref());
            }
        }
        Ok(())
    }

    /// Full validation including every node's `PolyMesh`.
    pub fn validate(&self) -> Result<()> {
        self.validate_with(true)
    }

    /// Resolves world-space [`Frame`] transforms for every node via deterministic root-to-child
    /// composition (`parent_world.compose(&node.local_transform)`).
    pub fn resolve_world_transforms(&self) -> Result<BTreeMap<String, Frame>> {
        self.validate_with(false)?;
        let mut resolved: BTreeMap<String, Frame> = BTreeMap::new();
        for name in self.nodes.keys() {
            resolve_node_world(self, name, &mut resolved)?;
        }
        Ok(resolved)
    }

    /// Computes the local [`Frame`] for `node_name` satisfying `mate` against the target node's
    /// current world transform and geometry.
    pub fn solve_mate_constraint(&self, node_name: &str, mate: &MateConstraint) -> Result<Frame> {
        mate.validate()?;
        let node = self
            .nodes
            .get(node_name)
            .ok_or_else(|| DocumentError::Invalid(format!("unknown scene node '{node_name}'")))?;
        let target_name = mate.target_node();
        if target_name == node_name {
            return Err(DocumentError::Invalid(format!(
                "scene node '{node_name}' cannot mate to itself"
            )));
        }
        let target = self.nodes.get(target_name).ok_or_else(|| {
            DocumentError::Invalid(format!("unknown mate target node '{target_name}'"))
        })?;
        let worlds = self.resolve_world_transforms()?;
        let target_world = &worlds[target_name];
        let target_rot64 = target_world.rotation.map(|row| row.map(f64::from));

        let desired_world = match mate {
            MateConstraint::FaceToFace {
                source_normal,
                target_face_point,
                target_face_normal,
                gap,
                ..
            } => {
                let src_n = try_unit3(source_normal.map(f64::from))
                    .ok_or_else(|| DocumentError::Invalid("zero source_normal".into()))?;
                let tgt_n_local = try_unit3(target_face_normal.map(f64::from))
                    .ok_or_else(|| DocumentError::Invalid("zero target_face_normal".into()))?;
                let tgt_n_world = try_unit3(mat3_mul_vec(target_rot64, tgt_n_local))
                    .ok_or_else(|| DocumentError::Invalid("degenerate target normal".into()))?;
                let tgt_pt_world = target_world
                    .transform_point(*target_face_point)
                    .map(f64::from);

                let opposing = scale3(tgt_n_world, -1.0);
                let r_align = rotation_aligning(src_n, opposing);

                // Find the centroid of the source support face along `opposing` (`R_align * src_n`).
                let support_centroid = if node.mesh.vertices.is_empty() {
                    [0.0_f64; 3]
                } else {
                    let rotated_pts: Vec<[f64; 3]> = node
                        .mesh
                        .vertices
                        .values()
                        .map(|p| mat3_mul_vec(r_align, p.map(f64::from)))
                        .collect();
                    let max_proj = rotated_pts
                        .iter()
                        .map(|&p| dot3(p, opposing))
                        .fold(f64::NEG_INFINITY, f64::max);
                    let mut sum = [0.0_f64; 3];
                    let mut count = 0usize;
                    for &p in &rotated_pts {
                        if (dot3(p, opposing) - max_proj).abs() <= 1e-4 {
                            sum = add3(sum, p);
                            count += 1;
                        }
                    }
                    if count > 0 {
                        scale3(sum, 1.0 / (count as f64))
                    } else {
                        [0.0; 3]
                    }
                };

                let target_anchor = add3(tgt_pt_world, scale3(tgt_n_world, f64::from(*gap)));
                let translation = sub3(target_anchor, support_centroid).map(|v| v as f32);
                let rotation = r_align.map(|row| row.map(|v| v as f32));
                Frame {
                    translation,
                    rotation,
                }
            }
            MateConstraint::Coaxial {
                source_axis,
                target_axis_origin,
                target_axis_dir,
                axial_offset,
                ..
            } => {
                let src_a = try_unit3(source_axis.map(f64::from))
                    .ok_or_else(|| DocumentError::Invalid("zero source_axis".into()))?;
                let tgt_a_local = try_unit3(target_axis_dir.map(f64::from))
                    .ok_or_else(|| DocumentError::Invalid("zero target_axis_dir".into()))?;
                let tgt_a_world = try_unit3(mat3_mul_vec(target_rot64, tgt_a_local))
                    .ok_or_else(|| DocumentError::Invalid("degenerate target axis".into()))?;
                let tgt_origin_world = target_world
                    .transform_point(*target_axis_origin)
                    .map(f64::from);

                let r_align = rotation_aligning(src_a, tgt_a_world);

                // Bounding-box center of rotated source mesh lies on the aligned source axis.
                let src_center = if node.mesh.vertices.is_empty() {
                    [0.0_f64; 3]
                } else {
                    let mut lo = [f64::INFINITY; 3];
                    let mut hi = [f64::NEG_INFINITY; 3];
                    for p in node.mesh.vertices.values() {
                        let rp = mat3_mul_vec(r_align, p.map(f64::from));
                        for k in 0..3 {
                            lo[k] = lo[k].min(rp[k]);
                            hi[k] = hi[k].max(rp[k]);
                        }
                    }
                    [
                        0.5 * (lo[0] + hi[0]),
                        0.5 * (lo[1] + hi[1]),
                        0.5 * (lo[2] + hi[2]),
                    ]
                };

                let target_pt = add3(
                    tgt_origin_world,
                    scale3(tgt_a_world, f64::from(*axial_offset)),
                );
                let translation = sub3(target_pt, src_center).map(|v| v as f32);
                let rotation = r_align.map(|row| row.map(|v| v as f32));
                Frame {
                    translation,
                    rotation,
                }
            }
            MateConstraint::SnapToSurface {
                ray_origin,
                ray_dir,
                normal_align,
                offset,
                ..
            } => {
                let target_inv = target_world.inverse();
                let inv_rot64 = target_inv.rotation.map(|row| row.map(f64::from));
                let local_origin = target_inv.transform_point(*ray_origin).map(f64::from);
                let local_dir = mat3_mul_vec(inv_rot64, ray_dir.map(f64::from));

                let index = SpatialIndex::new(&target.mesh).map_err(DocumentError::Model)?;
                let hit = index
                    .ray_cast(local_origin, local_dir)
                    .map_err(DocumentError::Model)?
                    .ok_or_else(|| {
                        DocumentError::Invalid(format!(
                            "SnapToSurface ray did not intersect target node '{target_name}'"
                        ))
                    })?;

                let hit_world = target_world
                    .transform_point(hit.point.map(|v| v as f32))
                    .map(f64::from);
                let local_normal = face_unit_normal(&target.mesh, hit.face).unwrap_or_else(|| {
                    try_unit3(scale3(local_dir, -1.0)).unwrap_or([0.0, 0.0, 1.0])
                });
                let hit_normal_world =
                    try_unit3(mat3_mul_vec(target_rot64, local_normal)).unwrap_or([0.0, 0.0, 1.0]);

                let rotation = if *normal_align {
                    rotation_aligning([0.0, 0.0, 1.0], hit_normal_world)
                        .map(|row| row.map(|v| v as f32))
                } else {
                    node.local_transform.rotation
                };
                let translation =
                    add3(hit_world, scale3(hit_normal_world, f64::from(*offset))).map(|v| v as f32);
                Frame {
                    translation,
                    rotation,
                }
            }
        };

        desired_world
            .validate()
            .map_err(|e| DocumentError::Invalid(format!("mated frame invalid: {e}")))?;

        let local = if let Some(parent_name) = &node.parent {
            let parent_world = &worlds[parent_name];
            parent_world.inverse().compose(&desired_world)
        } else {
            desired_world
        };
        local
            .validate()
            .map_err(|e| DocumentError::Invalid(format!("mated local frame invalid: {e}")))?;
        Ok(local)
    }
}

fn resolve_node_world(
    graph: &SceneGraph,
    name: &str,
    resolved: &mut BTreeMap<String, Frame>,
) -> Result<Frame> {
    if let Some(existing) = resolved.get(name) {
        return Ok(existing.clone());
    }
    let node = graph
        .nodes
        .get(name)
        .ok_or_else(|| DocumentError::Invalid(format!("unknown scene node '{name}'")))?;
    let world = match &node.parent {
        None => node.local_transform.clone(),
        Some(parent) => {
            let parent_world = resolve_node_world(graph, parent, resolved)?;
            parent_world.compose(&node.local_transform)
        }
    };
    resolved.insert(name.to_owned(), world.clone());
    Ok(world)
}
