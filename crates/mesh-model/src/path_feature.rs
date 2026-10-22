//! Bounded, integrated grooves and ribs along explicit planar open polylines.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Feature {
    Groove { depth: f32 },
    Rib { height: f32 },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub anchor: [f32; 3],
    pub tangent: [f32; 3],
    /// Open polyline in the selected face's anchor/tangent frame, 2..32 points.
    pub path: Vec<[f32; 2]>,
    /// Full strip width. Ends are butt caps and corners are bounded miters.
    pub width: f32,
    pub feature: Feature,
    /// Name of the footprint hole retained on the source face.
    pub name: String,
}

fn delta(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}
fn dot2(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

/// Construct a simple constant-width miter strip. Audits run before the footprint
/// reaches the solid editor: a positive final polygon area alone would not detect
/// a short segment whose inner offset has reversed direction.
fn footprint(path: &[[f32; 2]], width: f32) -> Result<ProfileShape, ModelError> {
    if !(2..=32).contains(&path.len()) || path.iter().flatten().any(|v| !v.is_finite()) {
        return Err(invalid(
            "path feature requires 2..32 finite open polyline points",
        ));
    }
    if !width.is_finite() || width <= 0. {
        return Err(invalid("path feature width must be finite and positive"));
    }
    let mut directions = vec![];
    let mut scale = f64::from(width);
    for (i, edge) in path.windows(2).enumerate() {
        let d = delta(edge[1].map(f64::from), edge[0].map(f64::from));
        let length = dot2(d, d).sqrt();
        if length == 0. {
            return Err(invalid("path feature has a zero-length segment"));
        }
        scale = scale.min(length);
        directions.push(d.map(|v| v / length));
        for j in (i + 2)..path.len() - 1 {
            if intersect(edge[0], edge[1], path[j], path[j + 1]) {
                return Err(invalid("path feature centerline crosses or touches itself"));
            }
        }
    }
    let normals = directions.iter().map(|d| [-d[1], d[0]]).collect::<Vec<_>>();
    let half = f64::from(width) * 0.5;
    let mut sides = [vec![], vec![]];
    for (i, point) in path.iter().enumerate() {
        let offset = if i == 0 {
            normals[0].map(|v| half * v)
        } else if i + 1 == path.len() {
            normals[i - 1].map(|v| half * v)
        } else {
            let denominator = 1. + dot2(directions[i - 1], directions[i]);
            if denominator <= 0. {
                return Err(invalid("path feature reverses direction at a corner"));
            }
            let offset =
                std::array::from_fn(|k| half * (normals[i - 1][k] + normals[i][k]) / denominator);
            if dot2(offset, offset).sqrt() > 4. * half {
                return Err(unsupported("path feature miter exceeds four half-widths"));
            }
            offset
        };
        let point = point.map(f64::from);
        sides[0].push(std::array::from_fn(|k| point[k] - offset[k]));
        sides[1].push(std::array::from_fn(|k| point[k] + offset[k]));
    }
    for side in &sides {
        for (i, edge) in side.windows(2).enumerate() {
            let d = delta(edge[1], edge[0]);
            if dot2(d, directions[i]) <= 0. {
                return Err(invalid(
                    "path feature inner offset collapses or reverses a segment",
                ));
            }
            scale = scale.min(dot2(d, d).sqrt());
        }
    }
    let mut points = Vec::with_capacity(path.len() * 2);
    for point in sides[0].iter().chain(sides[1].iter().rev()) {
        let rounded = point.map(|v| v as f32);
        if point.iter().zip(rounded).any(|(a, b)| {
            !b.is_finite() || a.abs() > scale * 1e8 || (a - f64::from(b)).abs() > scale * 2e-6
        }) {
            return Err(unsupported(
                "path feature dimension-relative f32 precision bound",
            ));
        }
        points.push(rounded);
    }
    // Exact represented-f32 predicates reject contacts as well as crossings.
    profile::check(&points, std::slice::from_ref(&(0..points.len())))?;
    Ok(ProfileShape::Polygon { points })
}

pub(crate) fn build(
    source: &PolyMesh,
    face: FaceId,
    p: &Params,
) -> Result<OperationPlan, ModelError> {
    let profile = footprint(&p.path, p.width)?;
    match p.feature {
        Feature::Groove { depth } => profile_pocket::build(
            source,
            face,
            &profile_pocket::Params {
                anchor: p.anchor,
                tangent: p.tangent,
                profile,
                termination: profile_pocket::Termination::Blind { depth },
                name: p.name.clone(),
            },
        ),
        Feature::Rib { height } => raised_profile::build(
            source,
            face,
            &raised_profile::Params {
                anchor: p.anchor,
                tangent: p.tangent,
                profile,
                height,
                name: p.name.clone(),
            },
        ),
    }
}
