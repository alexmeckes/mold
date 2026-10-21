//! Reusable bounded axial features composed from owned convex Boolean tools.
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
    axis: Axis,
    material: u32,
) -> Result<(PolyMesh, BTreeMap<String, Vec<FaceId>>), ModelError> {
    let mut m = PolyMesh::default();
    let mut rings = vec![];
    let mut cap_uv = BTreeMap::new();
    let matrix = axis.matrix();
    let scale = f64::from(stage.r0.min(stage.r1)).min(stage.height);
    for (radius, z) in [(stage.r0, stage.z), (stage.r1, stage.z + stage.height)] {
        let mut profile = PolyMesh::default();
        primitive_mesh(
            &mut profile,
            &Primitive::Profile {
                profile: Profile {
                    outer: ProfileShape::RegularPolygon {
                        center: [0.; 2],
                        radius,
                        sides: stage.segments,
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
                f64::from(origin[k])
                    + (0..3)
                        .map(|i| f64::from(matrix[k][i]) * local[i])
                        .sum::<f64>()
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
    let n = stage.segments as usize;
    for (name, vs) in [
        ("bottom", rings[0].iter().rev().copied().collect::<Vec<_>>()),
        ("top", rings[1].clone()),
    ] {
        let uv = vs.iter().map(|v| cap_uv[v]).collect();
        let id = add_face(&mut m, vs, uv, material)?;
        roles.insert(name.into(), vec![id]);
    }
    let mut wall = vec![];
    for i in 0..n {
        let j = (i + 1) % n;
        wall.push(add_face(
            &mut m,
            vec![rings[0][i], rings[0][j], rings[1][j], rings[1][i]],
            vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
            material,
        )?);
    }
    roles.insert("wall".into(), wall);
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
        let (operand, operand_roles) = tool(&stage, origin, axis, material)?;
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
