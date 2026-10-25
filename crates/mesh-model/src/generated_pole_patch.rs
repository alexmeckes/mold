//! Generated bounded rectangular pole-quartet disks with a fixed source boundary.
use super::*;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params<S = f64> {
    pub boundary_anchor: [S; 3],
    pub anchor_tolerance: S,
    /// Rectangular grid width; height is half the boundary count minus this.
    pub short_side: u32,
    /// Lower-left cell of the two-cell interior edge rotation.
    pub pole_cell: [u32; 2],
    /// Conservative bidirectional represented-surface distance bound.
    pub max_distance: S,
    pub iterations: u32,
    /// Maximum graph fixed-point residual, divided by minimum boundary edge length.
    pub tolerance: S,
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
            "generated pole patch requires 1..64 faces, iterations 1..4096, tolerance (0,1], and finite anchor with positive tolerance",
        ));
    }
    if !params.max_distance.is_finite() || params.max_distance <= 0. || params.max_distance > 1e6 {
        return Err(invalid(
            "generated pole patch max_distance must be in (0,1e6]",
        ));
    }
    let floor_bound = |value: f64| -> Result<f32, ModelError> {
        let represented = value as f32;
        let bounded = if f64::from(represented) > value {
            represented.next_down()
        } else {
            represented
        };
        if bounded <= 0. || !bounded.is_finite() {
            return Err(unsupported(
                "generated pole patch bound is unresolved in represented precision",
            ));
        }
        Ok(bounded)
    };
    let max_distance = floor_bound(params.max_distance)?;
    boundary_extrude::source_budget(source)?;
    let selected = select_faces(source, faces)?;
    if selected.len() != faces.len() {
        return Err(invalid("generated pole patch faces must be distinct"));
    }
    let original = selected
        .iter()
        .map(|id| {
            let f = &source.faces[id];
            if f.vertices.len() != 4 || !f.hole_starts.is_empty() {
                return Err(unsupported(
                    "generated pole patch requires source quads without holes",
                ));
            }
            Ok(f.vertices.clone())
        })
        .collect::<Result<Vec<_>, ModelError>>()?;
    let (mut boundary, _) = quad_junction::disk(&original, None)?;
    if !(16..=64).contains(&boundary.len()) || !boundary.len().is_multiple_of(2) {
        return Err(unsupported(
            "generated pole patch requires an even boundary count in 16..64",
        ));
    }
    let mut ranked = boundary
        .iter()
        .map(|&v| {
            let d: [f64; 3] = std::array::from_fn(|k| {
                f64::from(source.vertices[&v][k]) - params.boundary_anchor[k]
            });
            (dot(d, d), v)
        })
        .collect::<Vec<_>>();
    ranked.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    if !ranked[0].0.is_finite()
        || ranked[0].0 > params.anchor_tolerance.powi(2)
        || (ranked[1].0 - ranked[0].0).abs() <= ranked[1].0.max(f64::MIN_POSITIVE) * 1e-12
    {
        return Err(invalid(
            "generated pole patch anchor must uniquely match the boundary",
        ));
    }
    let start = boundary.iter().position(|v| *v == ranked[0].1).unwrap();
    boundary.rotate_left(start);
    let boundary_count = boundary.len();
    let width = params.short_side as usize;
    let height = (boundary_count / 2).saturating_sub(width);
    let [x, y] = params.pole_cell.map(|v| v as usize);
    if width < 4
        || height < 3
        || width * height > 64
        || x < 1
        || x + 2 >= width
        || y < 1
        || y + 1 >= height
    {
        return Err(unsupported(
            "generated pole patch requires width>=4, height>=3, at most 64 quads and a fully interior two-cell pole rotation",
        ));
    }
    let (quads, count) = layout(width, height, x, y);
    let topology = quad_junction::QuadJunctionTopology::Authored {
        quads: quads.clone(),
    };
    let mut neighbors = vec![BTreeSet::new(); count];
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
    let scale = (0..boundary_count)
        .map(|i| {
            (0..3)
                .map(|k| (points[i][k] - points[(i + 1) % boundary_count][k]).powi(2))
                .sum::<f64>()
                .sqrt()
        })
        .fold(f64::INFINITY, f64::min);
    if !scale.is_finite() || scale <= 0. {
        return Err(invalid("generated pole patch has invalid boundary scale"));
    }
    for &point in &points {
        boundary_extrude::represented(point, scale)?;
    }
    let center =
        std::array::from_fn(|k| points.iter().map(|p| p[k]).sum::<f64>() / boundary_count as f64);
    points.extend(std::iter::repeat_n(center, count - boundary_count));
    let fixed_point = |points: &[[f64; 3]]| -> Result<Vec<[f64; 3]>, ModelError> {
        let mut next = (boundary_count..count)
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
                &next
                    .iter()
                    .map(|&p| boundary_extrude::represented(p, scale))
                    .collect::<Result<Vec<_>, _>>()?,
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
            .zip(&points[boundary_count..])
            .map(|(a, b)| (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt())
            .fold(0., f64::max)
            / scale;
        points[boundary_count..].copy_from_slice(&next);
        if residual <= params.tolerance {
            converged = true;
            break;
        }
    }
    if !converged {
        return Err(unsupported(
            "generated pole patch did not converge within iterations",
        ));
    }
    // Certify the represented output itself, including a fresh projected update.
    // Projection onto a nonconvex reference need not be nonexpansive.
    let precise = points[boundary_count..].to_vec();
    let interior = points[boundary_count..]
        .iter()
        .map(|&p| boundary_extrude::represented(p, scale))
        .collect::<Result<Vec<_>, _>>()?;
    for (point, represented) in points[boundary_count..].iter_mut().zip(&interior) {
        *point = represented.map(f64::from);
    }
    let next = fixed_point(&points)?;
    let residual = next
        .iter()
        .zip(&points[boundary_count..])
        .map(|(a, b)| (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt())
        .fold(0., f64::max)
        / scale;
    if !residual.is_finite() || residual > params.tolerance {
        return Err(unsupported(
            "generated pole patch represented output fails fixed-point tolerance",
        ));
    }
    // The common replacement gate retains fields and boundary, certifies the
    // represented surface distance, and rejects unsupported contacts or folds.
    let plan = quad_patch_replace::build(
        source,
        faces,
        &quad_patch_replace::QuadPatchReplaceParams {
            boundary_anchor: source.vertices[&boundary[0]],
            anchor_tolerance: floor_bound(params.anchor_tolerance.min(scale))?,
            interior_points: interior,
            topology,
            max_distance,
            reference: None,
        },
    )?;
    let targets = plan.vertex_roles["interior"]
        .iter()
        .copied()
        .zip(precise)
        .collect::<BTreeMap<_, _>>();
    boundary_resample::audit(&plan.topology, &targets, &plan.output_roles["patch"])?;
    Ok(plan)
}

/// A width-by-height grid, with one interior edge rotated across its hexagon.
/// This removes two degree-four incidences and adds two, producing a 3/5 quartet.
fn layout(width: usize, height: usize, pole_x: usize, middle: usize) -> (Vec<[u32; 4]>, usize) {
    let boundary = 2 * (width + height);
    let index = |x: usize, y: usize| -> u32 {
        if y == 0 {
            x as u32
        } else if x == width {
            (width + y) as u32
        } else if y == height {
            (2 * width + height - x) as u32
        } else if x == 0 {
            (boundary - y) as u32
        } else {
            (boundary + (y - 1) * (width - 1) + x - 1) as u32
        }
    };
    let mut quads = Vec::new();
    for y in 0..height {
        for x in 0..width {
            if y == middle && (x == pole_x || x == pole_x + 1) {
                continue;
            }
            quads.push([
                index(x, y),
                index(x + 1, y),
                index(x + 1, y + 1),
                index(x, y + 1),
            ]);
        }
    }
    quads.push([
        index(pole_x, middle),
        index(pole_x + 1, middle),
        index(pole_x + 2, middle),
        index(pole_x + 2, middle + 1),
    ]);
    quads.push([
        index(pole_x, middle),
        index(pole_x + 2, middle + 1),
        index(pole_x + 1, middle + 1),
        index(pole_x, middle + 1),
    ]);
    (quads, boundary + (width - 1) * (height - 1))
}
