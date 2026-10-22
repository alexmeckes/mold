//! Sampled deformations around local Z, with existing identities and surface definitions.
use super::*;
pub use crate::lattice::Outside as LatticeOutside;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Deformation {
    /// Bernstein displacement FFD, absolute controls indexed x-fastest.
    Lattice {
        min: [f32; 3],
        max: [f32; 3],
        resolution: [u32; 3],
        control_points: Vec<[f32; 3]>,
        outside: LatticeOutside,
    },
    Bend {
        origin: [f32; 3],
        length: f32,
        angle_degrees: f32,
    },
    Twist {
        origin: [f32; 3],
        length: f32,
        angle_degrees: f32,
    },
    Taper {
        origin: [f32; 3],
        length: f32,
        factor: f32,
    },
}
pub(crate) fn apply(
    source: &PolyMesh,
    vertices: &[VertexId],
    deformation: &Deformation,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
) -> Result<(), ModelError> {
    let selected = vertices.iter().copied().collect::<BTreeSet<_>>();
    if selected.is_empty()
        || selected.len() != vertices.len()
        || selected.len() > 100_000
        || selected.iter().any(|v| !source.vertices.contains_key(v))
    {
        return Err(invalid(
            "deformation requires 1..100000 unique existing vertices",
        ));
    }
    if source.faces.values().any(|f| {
        f.vertices.iter().any(|v| selected.contains(v))
            && f.vertices.iter().any(|v| !selected.contains(v))
    }) {
        return Err(unsupported("deformation requires complete components"));
    }
    if let Deformation::Lattice {
        min,
        max,
        resolution,
        control_points,
        outside,
    } = deformation
    {
        return crate::lattice::apply(
            source,
            &selected,
            *min,
            *max,
            *resolution,
            control_points,
            *outside,
            recipes,
        );
    }
    let (origin, length, amount) = match *deformation {
        Deformation::Lattice { .. } => unreachable!("lattice handled above"),
        Deformation::Bend {
            origin,
            length,
            angle_degrees,
        }
        | Deformation::Twist {
            origin,
            length,
            angle_degrees,
        } => (origin, length, angle_degrees),
        Deformation::Taper {
            origin,
            length,
            factor,
        } => (origin, length, factor),
    };
    if origin.iter().any(|x| !x.is_finite())
        || !length.is_finite()
        || length <= 0.
        || !amount.is_finite()
    {
        return Err(invalid(
            "deformation requires finite origin, positive length and finite amount",
        ));
    }
    match deformation {
        Deformation::Bend { .. } if amount.abs() > 180. => {
            return Err(unsupported("bend angle must be within +/-180 degrees"));
        }
        Deformation::Twist { .. } if amount.abs() > 3600. => {
            return Err(unsupported("twist angle must be within +/-3600 degrees"));
        }
        Deformation::Taper { .. } if !(0.01..=100.).contains(&amount) => {
            return Err(unsupported("taper factor must be within 0.01..100"));
        }
        _ => {}
    }
    if origin
        .iter()
        .chain(selected.iter().flat_map(|v| source.vertices[v].iter()))
        .any(|v| f64::from(v.abs()) > f64::from(length) * 1e8)
    {
        return Err(unsupported(
            "deformation exceeds length-relative coordinate audit range 1e8",
        ));
    }
    let l = f64::from(length);
    let angle = f64::from(amount).to_radians();
    if !matches!(deformation, Deformation::Taper { .. })
        && source
            .edges
            .values()
            .filter(|e| selected.contains(&e.vertices[0]))
            .any(|e| {
                (f64::from(source.vertices[&e.vertices[0]][2])
                    - f64::from(source.vertices[&e.vertices[1]][2]))
                .abs()
                    / l
                    * f64::from(amount.abs())
                    > 90.
            })
    {
        return Err(unsupported(
            "deformation exceeds 90 degrees per source edge; subdivide first",
        ));
    }
    for id in selected {
        let p = std::array::from_fn::<_, 3, _>(|k| {
            f64::from(source.vertices[&id][k]) - f64::from(origin[k])
        });
        if p[2].abs() > l / 2. + l * 1e-7 {
            return Err(unsupported(
                "deformation vertices must lie within centered length interval",
            ));
        }
        let theta = angle * p[2] / l;
        let q = match deformation {
            Deformation::Twist { .. } => [
                p[0] * theta.cos() - p[1] * theta.sin(),
                p[0] * theta.sin() + p[1] * theta.cos(),
                p[2],
            ],
            Deformation::Taper { .. } => {
                let s = 1. + (f64::from(amount) - 1.) * (p[2] / l + 0.5);
                [p[0] * s, p[1] * s, p[2]]
            }
            Deformation::Bend { .. } if angle != 0. => {
                let k = angle / l;
                if 1. + k * p[0] <= 0. {
                    return Err(unsupported("bend crosses its curvature center"));
                }
                let x = p[0] * theta.cos() - 2. * (theta / 2.).sin().powi(2) / k;
                [x, p[1], p[0] * theta.sin() + theta.sin() / k]
            }
            _ => p,
        };
        let expected = std::array::from_fn::<_, 3, _>(|k| q[k] + f64::from(origin[k]));
        let position = expected.map(|x| x as f32);
        if expected
            .iter()
            .zip(position)
            .any(|(a, b)| !b.is_finite() || (*a - f64::from(b)).abs() > l * 2e-6)
        {
            return Err(unsupported(
                "deformation exceeds f32 length-relative error bound",
            ));
        }
        recipes.insert(
            id,
            PositionRecipe {
                vertex: id,
                terms: vec![],
                matrix: IDENTITY,
                offset: position,
            },
        );
    }
    Ok(())
}
