//! Bounded axial and face-local mechanical features using owned exact Boolean tools.
use super::*;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    PositiveX,
    NegativeX,
    PositiveY,
    NegativeY,
    PositiveZ,
    NegativeZ,
}
impl Axis {
    pub fn matrix(self) -> [[f32; 3]; 3] {
        match self {
            Self::PositiveZ => IDENTITY,
            Self::NegativeZ => [[1., 0., 0.], [0., -1., 0.], [0., 0., -1.]],
            Self::PositiveX => [[0., 0., 1.], [1., 0., 0.], [0., 1., 0.]],
            Self::NegativeX => [[0., 0., -1.], [1., 0., 0.], [0., -1., 0.]],
            Self::PositiveY => [[1., 0., 0.], [0., 0., 1.], [0., -1., 0.]],
            Self::NegativeY => [[1., 0., 0.], [0., 0., -1.], [0., 1., 0.]],
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum MechanicalFeature {
    Counterbore {
        bore_radius: f32,
        head_radius: f32,
        depth: f32,
        head_depth: f32,
        segments: u32,
    },
    Countersink {
        bore_radius: f32,
        head_radius: f32,
        depth: f32,
        sink_depth: f32,
        segments: u32,
    },
    HollowBoss {
        outer_radius: f32,
        bore_radius: f32,
        height: f32,
        floor: f32,
        segments: u32,
    },
}
struct Stage {
    name: &'static str,
    mode: BooleanKind,
    r0: f32,
    r1: f32,
    z: f64,
    height: f64,
    segments: u32,
}
fn stages(feature: &MechanicalFeature) -> Result<Vec<Stage>, ModelError> {
    let (small, large, height, part, segments, boss, sink) = match *feature {
        MechanicalFeature::Counterbore {
            bore_radius,
            head_radius,
            depth,
            head_depth,
            segments,
        } => (
            bore_radius,
            head_radius,
            depth,
            head_depth,
            segments,
            false,
            false,
        ),
        MechanicalFeature::Countersink {
            bore_radius,
            head_radius,
            depth,
            sink_depth,
            segments,
        } => (
            bore_radius,
            head_radius,
            depth,
            sink_depth,
            segments,
            false,
            true,
        ),
        MechanicalFeature::HollowBoss {
            outer_radius,
            bore_radius,
            height,
            floor,
            segments,
        } => (
            bore_radius,
            outer_radius,
            height,
            floor,
            segments,
            true,
            false,
        ),
    };
    if [small, large, height, part].iter().any(|v| !v.is_finite())
        || small <= 0.
        || large <= small
        || height <= 0.
        || part < 0.
        || part >= height
        || (!boss && part == 0.)
        || !(4..=32).contains(&segments)
    {
        return Err(invalid(
            "mechanical feature requires outer/head radius > bore radius > 0, depth/height > secondary depth >= 0, positive recess depth, and 4..32 segments",
        ));
    }
    if boss {
        Ok(vec![
            Stage {
                name: "boss",
                mode: BooleanKind::Union,
                r0: large,
                r1: large,
                z: 0.,
                height: f64::from(height),
                segments,
            },
            Stage {
                name: "bore",
                mode: BooleanKind::Difference,
                r0: small,
                r1: small,
                z: f64::from(part),
                height: f64::from(height) - f64::from(part),
                segments,
            },
        ])
    } else {
        Ok(vec![
            Stage {
                name: "shaft",
                mode: BooleanKind::Difference,
                r0: small,
                r1: small,
                z: 0.,
                height: f64::from(height),
                segments,
            },
            Stage {
                name: "head",
                mode: BooleanKind::Difference,
                r0: large,
                r1: if sink { small } else { large },
                z: 0.,
                height: f64::from(part),
                segments,
            },
        ])
    }
}
/// Parameter-only validation, also used before program execution.
pub fn validate_feature(feature: &MechanicalFeature) -> Result<(), ModelError> {
    stages(feature).map(|_| ())
}
fn tool(
    stage: &Stage,
    origin: [f32; 3],
    matrix: [[f64; 3]; 3],
    material: u32,
) -> Result<(PolyMesh, BTreeMap<String, Vec<FaceId>>), ModelError> {
    let (m, roles) = tool_rings(
        &[(stage.r0, stage.z), (stage.r1, stage.z + stage.height)],
        &["surface"],
        stage.segments,
        f64::from(stage.r0.min(stage.r1)).min(stage.height),
        origin,
        matrix,
        material,
    )?;
    Ok((
        m,
        roles
            .into_iter()
            .map(|(k, v)| (k.strip_prefix("surface.").unwrap().to_string(), v))
            .collect(),
    ))
}
#[allow(clippy::too_many_arguments)]
fn tool_rings(
    samples: &[(f32, f64)],
    labels: &[&str],
    segments: u32,
    scale: f64,
    origin: [f32; 3],
    matrix: [[f64; 3]; 3],
    material: u32,
) -> Result<(PolyMesh, BTreeMap<String, Vec<FaceId>>), ModelError> {
    let mut m = PolyMesh::default();
    let mut rings = vec![];
    let mut cap_uv = BTreeMap::new();

    for &(radius, z) in samples {
        let mut profile = PolyMesh::default();
        primitive_mesh(
            &mut profile,
            &Primitive::Profile {
                profile: Profile {
                    outer: ProfileShape::RegularPolygon {
                        center: [0.; 2],
                        radius,
                        sides: segments,
                        rotation_degrees: 0.,
                    },
                    holes: vec![],
                },
            },
        )?;
        let f = profile.faces.values().next().unwrap();
        let mut ring = vec![];
        for v in &f.vertices {
            let p = profile.vertices[v];
            let local = [f64::from(p[0]), f64::from(p[1]), z];
            let precise = std::array::from_fn::<_, 3, _>(|k| {
                f64::from(origin[k]) + (0..3).map(|i| matrix[k][i] * local[i]).sum::<f64>()
            });
            let q = precise.map(|x| x as f32);
            if precise.iter().zip(q).any(|(a, b)| {
                !b.is_finite() || a.abs() > scale * 1e8 || (a - f64::from(b)).abs() > scale * 2e-6
            }) {
                return Err(unsupported(
                    "mechanical feature placement exceeds dimension-relative f32 precision bound",
                ));
            }
            let id = add_vertex(&mut m, q)?;
            cap_uv.insert(id, [p[0], p[1]]);
            ring.push(id);
        }
        rings.push(ring);
    }
    let mut roles = BTreeMap::new();
    let n = segments as usize;
    for (name, vs) in [
        (
            format!("{}.bottom", labels[0]),
            rings[0].iter().rev().copied().collect::<Vec<_>>(),
        ),
        (
            format!("{}.top", labels[labels.len() - 1]),
            rings[rings.len() - 1].clone(),
        ),
    ] {
        let uv = vs.iter().map(|v| cap_uv[v]).collect();
        let id = add_face(&mut m, vs, uv, material)?;
        roles.insert(name, vec![id]);
    }
    for (r, label) in labels.iter().enumerate() {
        let mut wall = vec![];
        for i in 0..n {
            let j = (i + 1) % n;
            wall.push(add_face(
                &mut m,
                vec![rings[r][i], rings[r][j], rings[r + 1][j], rings[r + 1][i]],
                vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
                material,
            )?);
        }
        roles
            .entry(format!("{label}.wall"))
            .or_insert_with(Vec::new)
            .extend(wall);
    }
    rebuild_edges(&mut m)?;
    validate(&m)?;
    Ok((m, roles))
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply(
    source: &PolyMesh,
    out: &mut PolyMesh,
    feature: &MechanicalFeature,
    origin: [f32; 3],
    axis: Axis,
    material: u32,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<BTreeMap<String, Vec<FaceId>>, ModelError> {
    apply_frame(
        source,
        out,
        feature,
        origin,
        axis.matrix().map(|row| row.map(f64::from)),
        material,
        recipes,
        provenance,
    )
}
#[allow(clippy::too_many_arguments)]
fn apply_frame(
    source: &PolyMesh,
    out: &mut PolyMesh,
    feature: &MechanicalFeature,
    origin: [f32; 3],
    matrix: [[f64; 3]; 3],
    material: u32,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<BTreeMap<String, Vec<FaceId>>, ModelError> {
    if origin.iter().any(|v| !v.is_finite()) {
        return Err(invalid("mechanical feature origin must be finite"));
    }
    let mut mesh = source.clone();
    let mut ancestry = source
        .faces
        .keys()
        .map(|&f| (f, vec![f]))
        .collect::<BTreeMap<_, _>>();
    let mut roles = BTreeMap::<String, Vec<FaceId>>::new();
    for stage in stages(feature)? {
        let (operand, operand_roles) = tool(&stage, origin, matrix, material)?;
        let p = plan(
            &mesh,
            &Operation::BooleanSolid {
                kind: stage.mode,
                operand: Box::new(operand),
                operand_roles,
            },
        )?;
        // Composition is planner work. Only the final feature is published by
        // the configured executor; no fallback or intermediate publication.
        let next = evaluate_reference(&p)?;
        for group in roles.values_mut() {
            *group = p
                .provenance
                .iter()
                .filter(|(_, parents)| parents.iter().any(|f| group.contains(f)))
                .map(|(&f, _)| f)
                .collect();
        }
        ancestry = p
            .provenance
            .iter()
            .map(|(&id, parents)| {
                (
                    id,
                    parents
                        .iter()
                        .flat_map(|f| ancestry.get(f).into_iter().flatten().copied())
                        .collect::<BTreeSet<_>>()
                        .into_iter()
                        .collect(),
                )
            })
            .collect();
        for (name, faces) in &p.output_roles {
            if let Some(role) = name.strip_prefix("operand.") {
                roles.insert(format!("{}.{}", stage.name, role), faces.clone());
            }
        }
        mesh = next;
    }
    *out = mesh;
    recipes.clear();
    for (&v, &p) in &out.vertices {
        recipes.insert(
            v,
            PositionRecipe {
                vertex: v,
                terms: vec![],
                matrix: IDENTITY,
                offset: p,
            },
        );
    }
    *provenance = ancestry;
    roles.insert("faces".into(), out.faces.keys().copied().collect());
    Ok(roles)
}

/// A deterministic frame from a planar face, a projected world anchor and tangent.
/// Offsets use tangent, outward-normal cross tangent, outward normal. Bores enter
/// along the inward normal; bosses grow along the outward normal.
#[allow(clippy::too_many_arguments)]
pub(crate) fn on_face(
    source: &PolyMesh,
    out: &mut PolyMesh,
    face: FaceId,
    feature: &MechanicalFeature,
    anchor: [f32; 3],
    tangent: [f32; 3],
    offset: [f32; 3],
    material: u32,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<BTreeMap<String, Vec<FaceId>>, ModelError> {
    if anchor
        .iter()
        .chain(&tangent)
        .chain(&offset)
        .any(|v| !v.is_finite())
    {
        return Err(invalid("face feature frame must be finite"));
    }
    let f = source
        .faces
        .get(&face)
        .ok_or_else(|| invalid("missing feature face"))?;
    if f.quad_diagonal.is_some() {
        return Err(unsupported("face feature requires an ordinary planar face"));
    }
    let tri = face_triangles(source, f)?[0];
    let p = tri.map(|i| source.vertices[&f.vertices[i]]);
    let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
    let n = n.map(|v| v / dot(n, n).sqrt());
    let t = tangent.map(f64::from);
    let x = std::array::from_fn(|k| t[k] - dot(t, n) * n[k]);
    let length = dot(x, x).sqrt();
    if length <= dot(t, t).sqrt() * 1e-6 || length == 0. {
        return Err(invalid(
            "feature tangent must not be parallel to face normal",
        ));
    }
    let x = x.map(|v| v / length);
    let y = cross(n, x);
    let distance = dot(sub(anchor, p[0]), n);
    let precise_origin = std::array::from_fn::<_, 3, _>(|k| {
        f64::from(anchor[k]) - distance * n[k]
            + f64::from(offset[0]) * x[k]
            + f64::from(offset[1]) * y[k]
            + f64::from(offset[2]) * n[k]
    });
    let origin = precise_origin.map(|v| v as f32);
    let mut placement_scale = stages(feature)?
        .iter()
        .map(|s| f64::from(s.r0.min(s.r1)).min(s.height))
        .fold(f64::INFINITY, f64::min);
    match *feature {
        MechanicalFeature::Counterbore {
            depth, head_depth, ..
        } => placement_scale = placement_scale.min(f64::from(depth) - f64::from(head_depth)),
        MechanicalFeature::Countersink {
            depth, sink_depth, ..
        } => placement_scale = placement_scale.min(f64::from(depth) - f64::from(sink_depth)),
        _ => {}
    }
    if precise_origin.iter().zip(origin).any(|(a, b)| {
        !b.is_finite()
            || a.abs() > placement_scale * 1e8
            || (a - f64::from(b)).abs() > placement_scale * 2e-6
    }) {
        return Err(unsupported(
            "face feature anchor/offset exceeds dimension-relative f32 precision bound",
        ));
    }
    let sign = if matches!(feature, MechanicalFeature::HollowBoss { .. }) {
        1.
    } else {
        -1.
    };
    let matrix = std::array::from_fn(|k| [x[k], sign * y[k], sign * n[k]]);
    // A single connected cutter avoids coincident independently rounded shaft
    // and head surfaces on oblique frames. Hollow bosses retain union/subtraction.
    validate_feature(feature)?;
    let (samples, labels, segments, scale) = match *feature {
        MechanicalFeature::Countersink {
            bore_radius,
            head_radius,
            depth,
            sink_depth,
            segments,
        } => (
            vec![
                (head_radius, 0.),
                (bore_radius, f64::from(sink_depth)),
                (bore_radius, f64::from(depth)),
            ],
            vec!["head", "shaft"],
            segments,
            bore_radius.min(sink_depth).min(depth - sink_depth),
        ),
        MechanicalFeature::Counterbore {
            bore_radius,
            head_radius,
            depth,
            head_depth,
            segments,
        } => (
            vec![
                (head_radius, 0.),
                (head_radius, f64::from(head_depth)),
                (bore_radius, f64::from(head_depth)),
                (bore_radius, f64::from(depth)),
            ],
            vec!["head", "head", "shaft"],
            segments,
            bore_radius.min(head_depth).min(depth - head_depth),
        ),
        MechanicalFeature::HollowBoss { .. } => {
            return apply_frame(
                source, out, feature, origin, matrix, material, recipes, provenance,
            );
        }
    };
    let (operand, operand_roles) = tool_rings(
        &samples,
        &labels,
        segments,
        f64::from(scale),
        origin,
        matrix,
        material,
    )?;
    let result = boolean::apply_solid(
        source,
        out,
        BooleanKind::Difference,
        &operand,
        &operand_roles,
        recipes,
        provenance,
    )?;
    Ok(result
        .roles
        .into_iter()
        .map(|(name, ids)| {
            (
                name.strip_prefix("operand.").unwrap_or(&name).to_string(),
                ids,
            )
        })
        .collect())
}

/// Resolve coplanar fragments to one frame, allowing named face selections to
/// survive earlier Boolean splits. This does not merge or edit the selected faces.
pub fn coplanar_frame_face(source: &PolyMesh, faces: &[FaceId]) -> Result<FaceId, ModelError> {
    if faces.is_empty() || faces.len() > 1024 {
        return Err(invalid("feature frame requires 1..1024 coplanar faces"));
    }
    let id = faces[0];
    let first = source
        .faces
        .get(&id)
        .ok_or_else(|| invalid("missing frame face"))?;
    let tri = face_triangles(source, first)?[0];
    let p = tri.map(|i| source.vertices[&first.vertices[i]]);
    let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
    let n = n.map(|x| x / dot(n, n).sqrt());
    for id in faces {
        let f = source
            .faces
            .get(id)
            .ok_or_else(|| invalid("missing frame face"))?;
        if f.quad_diagonal.is_some() {
            return Err(unsupported("feature frame requires ordinary planar faces"));
        }
        let t = face_triangles(source, f)?[0];
        let q = t.map(|i| source.vertices[&f.vertices[i]]);
        let m = cross(sub(q[1], q[0]), sub(q[2], q[0]));
        if dot(n, m) / dot(m, m).sqrt() < 1. - 1e-10 {
            return Err(unsupported(
                "feature frame faces must have matching normals",
            ));
        }
        for v in &f.vertices {
            let d = sub(source.vertices[v], p[0]);
            if dot(d, n).abs() > dot(d, d).sqrt().max(1.) * 1e-7 {
                return Err(unsupported("feature frame faces must be coplanar"));
            }
        }
    }
    Ok(id)
}
