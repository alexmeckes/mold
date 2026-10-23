//! Deterministic fixed-boundary harmonic placement for two explicit pole layouts.
use super::*;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Topology {
    HorizontalPoleQuartet {},
    VerticalPoleQuartet {},
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub boundary_anchor: [f32; 3],
    pub anchor_tolerance: f32,
    pub topology: Topology,
    pub iterations: u32,
    /// Maximum graph fixed-point residual, divided by minimum boundary edge length.
    pub tolerance: f32,
    #[serde(default)]
    pub reference: Option<character_topology::ReferenceSurface>,
}
pub fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    if !(1..=4096).contains(&params.iterations)
        || !params.tolerance.is_finite()
        || params.tolerance <= 0.
        || params.tolerance > 1.
        || !params.anchor_tolerance.is_finite()
        || params.anchor_tolerance <= 0.
        || params.boundary_anchor.iter().any(|x| !x.is_finite())
        || faces.is_empty()
        || faces.len() > 64
    {
        return Err(invalid(
            "solved quad junction requires 1..64 faces, iterations 1..4096, tolerance (0,1], and finite anchor with positive tolerance",
        ));
    }
    boundary_extrude::source_budget(source)?;
    let selected = select_faces(source, faces)?;
    if selected.len() != faces.len() {
        return Err(invalid("solved quad junction faces must be distinct"));
    }
    let original = selected
        .iter()
        .map(|id| {
            let f = &source.faces[id];
            if f.vertices.len() != 4 || !f.hole_starts.is_empty() {
                return Err(unsupported(
                    "solved quad junction requires source quads without holes",
                ));
            }
            Ok(f.vertices.clone())
        })
        .collect::<Result<Vec<_>, ModelError>>()?;
    let (mut boundary, _) = quad_junction::disk(&original, None)?;
    if boundary.len() != 16 {
        return Err(unsupported(
            "solved quad junction requires sixteen boundary vertices",
        ));
    }
    let mut ranked = boundary
        .iter()
        .map(|&v| {
            let d = sub(source.vertices[&v], params.boundary_anchor);
            (dot(d, d), v)
        })
        .collect::<Vec<_>>();
    ranked.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    if ranked[0].0 > f64::from(params.anchor_tolerance).powi(2)
        || (ranked[1].0 - ranked[0].0).abs() <= ranked[1].0.max(f64::MIN_POSITIVE) * 1e-12
    {
        return Err(invalid(
            "solved quad junction anchor must uniquely match the boundary",
        ));
    }
    let start = boundary.iter().position(|v| *v == ranked[0].1).unwrap();
    boundary.rotate_left(start);
    let topology = match params.topology {
        Topology::HorizontalPoleQuartet {} => {
            quad_junction::QuadJunctionTopology::HorizontalPoleQuartet {}
        }
        Topology::VerticalPoleQuartet {} => {
            quad_junction::QuadJunctionTopology::VerticalPoleQuartet {}
        }
    };
    let quads = topology.quads(16)?;
    let mut neighbors = vec![BTreeSet::new(); 25];
    for q in &quads {
        for k in 0..4 {
            let a = q[k] as usize;
            let b = q[(k + 1) % 4] as usize;
            neighbors[a].insert(b);
            neighbors[b].insert(a);
        }
    }
    let mut points = boundary
        .iter()
        .map(|v| source.vertices[v].map(f64::from))
        .collect::<Vec<_>>();
    let scale = (0..16)
        .map(|i| {
            (0..3)
                .map(|k| (points[i][k] - points[(i + 1) % 16][k]).powi(2))
                .sum::<f64>()
                .sqrt()
        })
        .fold(f64::INFINITY, f64::min);
    if !scale.is_finite() || scale <= 0. {
        return Err(invalid("solved quad junction has invalid boundary scale"));
    }
    for &point in &points {
        boundary_extrude::represented(point, scale)?;
    }
    let center = std::array::from_fn(|k| points.iter().map(|p| p[k]).sum::<f64>() / 16.);
    points.extend(std::iter::repeat_n(center, 9));
    let fixed_point = |points: &[[f64; 3]]| -> Result<Vec<[f64; 3]>, ModelError> {
        let mut next = (16..25)
            .map(|i| {
                std::array::from_fn(|k| {
                    neighbors[i].iter().map(|&j| points[j][k]).sum::<f64>()
                        / neighbors[i].len() as f64
                })
            })
            .collect::<Vec<_>>();
        if let Some(reference) = &params.reference {
            next = character_topology::project(
                reference,
                &next.iter().map(|p| p.map(|x| x as f32)).collect::<Vec<_>>(),
            )?
            .iter()
            .map(|p| p.map(f64::from))
            .collect();
        }
        Ok(next)
    };
    let mut converged = false;
    for _ in 0..params.iterations {
        let next = fixed_point(&points)?;
        let residual = next
            .iter()
            .zip(&points[16..])
            .map(|(a, b)| (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt())
            .fold(0., f64::max)
            / scale;
        points[16..].copy_from_slice(&next);
        if residual <= f64::from(params.tolerance) {
            converged = true;
            break;
        }
    }
    if !converged {
        return Err(unsupported(
            "solved quad junction did not converge within iterations",
        ));
    }
    // Certify the represented output itself, including a fresh projected update.
    // Projection onto a nonconvex reference need not be nonexpansive.
    let interior = points[16..]
        .iter()
        .map(|&p| boundary_extrude::represented(p, scale))
        .collect::<Result<Vec<_>, _>>()?;
    for (point, represented) in points[16..].iter_mut().zip(&interior) {
        *point = represented.map(f64::from);
    }
    let next = fixed_point(&points)?;
    let residual = next
        .iter()
        .zip(&points[16..])
        .map(|(a, b)| (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt())
        .fold(0., f64::max)
        / scale;
    if !residual.is_finite() || residual > f64::from(params.tolerance) {
        return Err(unsupported(
            "solved quad junction represented output fails fixed-point tolerance",
        ));
    }
    // The authored engine independently checks all source/candidate validity,
    // retained boundaries, precision, attributes and spatial intersections.
    quad_junction::build(
        source,
        faces,
        &quad_junction::QuadJunctionPatch {
            boundary_anchor: params.boundary_anchor,
            anchor_tolerance: params.anchor_tolerance,
            interior_points: interior,
            topology,
            reference: None,
        },
    )
}
