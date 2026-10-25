use super::*;

pub(super) fn dimension_guides(
    source: &PolyMesh,
    sections: &[Vec<VertexId>],
    params: &Params,
    normal: [f64; 3],
    points: &mut [[f64; 3]],
    center: VertexId,
) -> Result<(), ModelError> {
    let origin = source.vertices[&center].map(f64::from);
    let sub = |a: [f64; 3], b: [f64; 3]| std::array::from_fn(|k| a[k] - b[k]);
    let mut frames = vec![];
    for (ids, dimensions) in sections.iter().zip(&params.incoming) {
        let samples = ids
            .iter()
            .map(|v| source.vertices[v].map(f64::from))
            .collect::<Vec<_>>();
        let midpoint =
            std::array::from_fn(|k| (samples[0][k] + samples[samples.len() - 1][k]) * 0.5);
        // The physical section chord defines its transverse direction. The
        // anchored center chooses inward/outward only: an oblique mouth need
        // not be perpendicular to the vector from its midpoint to that center.
        let chord = sub(samples[samples.len() - 1], samples[0]);
        let transverse = std::array::from_fn(|k| chord[k] - dot(chord, normal) * normal[k]);
        let length = dot(transverse, transverse).sqrt();
        if !length.is_finite() || length <= params.anchor_tolerance {
            return Err(unsupported(
                "dimensional junction section has unresolved transverse chord",
            ));
        }
        let transverse = transverse.map(|v| v / length);
        let mut axis = cross(transverse, normal);
        let outward = dot(axis, sub(midpoint, origin));
        if outward.abs() <= params.anchor_tolerance {
            return Err(unsupported(
                "dimensional junction section has unresolved inward orientation",
            ));
        }
        if outward < 0. {
            axis = axis.map(|v| -v);
        }
        let transverse = cross(normal, axis);
        let mut coordinates = samples
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let local = sub(*p, midpoint);
                (dot(local, transverse), dot(local, normal), i)
            })
            .collect::<Vec<_>>();
        let orientation = if coordinates[0].0 < coordinates[coordinates.len() - 1].0 {
            1.
        } else {
            -1.
        };
        for coordinate in &mut coordinates {
            coordinate.0 *= orientation;
        }
        // Folded or nearly longitudinal incoming rows cannot define a section.
        let width = coordinates.last().unwrap().0 - coordinates[0].0;
        let first = coordinates[0];
        let last = *coordinates.last().unwrap();
        let deviations = coordinates
            .iter()
            .map(|p| {
                let t = if width > 0. {
                    (p.0 - first.0) / width
                } else {
                    0.
                };
                p.1 - (first.1 * (1. - t) + last.1 * t)
            })
            .collect::<Vec<_>>();
        let minimum = deviations.iter().copied().fold(f64::INFINITY, f64::min);
        let maximum = deviations.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        if width <= params.anchor_tolerance {
            return Err(unsupported(
                "dimensional junction incoming section has unresolved width",
            ));
        }
        if minimum.abs().max(maximum.abs()) <= params.anchor_tolerance {
            return Err(unsupported(
                "dimensional junction incoming section has unresolved floor depth",
            ));
        }
        if minimum < -params.anchor_tolerance && maximum > params.anchor_tolerance {
            return Err(unsupported(
                "dimensional junction incoming section crosses its straight lip baseline; curved or scalloped backgrounds with mixed signed heights are unsupported",
            ));
        }
        if coordinates
            .windows(2)
            .any(|p| p[1].0 + params.anchor_tolerance < p[0].0)
        {
            return Err(unsupported(
                "dimensional junction incoming section reverses transverse sample order",
            ));
        }
        if samples
            .iter()
            .any(|p| dot(sub(*p, midpoint), axis).abs() > width * 0.1)
        {
            return Err(unsupported(
                "dimensional junction incoming section exceeds transverse-plane deviation bound",
            ));
        }
        let mut arclength = vec![0.];
        for pair in coordinates.windows(2) {
            arclength.push(
                arclength.last().unwrap() + (pair[1].0 - pair[0].0).hypot(pair[1].1 - pair[0].1),
            );
        }
        let length = *arclength.last().unwrap();
        if length <= params.anchor_tolerance {
            return Err(unsupported(
                "dimensional junction section has unresolved arclength",
            ));
        }
        let targets = arclength
            .into_iter()
            .map(|s| channel_sample(s / length, dimensions))
            .collect::<Vec<_>>();
        frames.push((
            midpoint,
            axis,
            transverse.map(|v| v * orientation),
            coordinates,
            targets,
            dimensions,
        ));
    }
    for point in points {
        let original = *point;
        let mut delta = [0.; 3];
        let mut total = 0.;
        for (midpoint, axis, transverse, source_row, targets, dimensions) in &frames {
            let local = sub(original, *midpoint);
            let inward = -dot(local, *axis);
            if inward <= 0. {
                continue;
            }
            let x = dot(local, *transverse);
            let half_width = (source_row.last().unwrap().0 - source_row[0].0) * 0.5;
            // Branch-local influence falls to zero beyond the mouth footprint;
            // overlapping branch influences are normalized, never accumulated.
            let weight = (1. - (x / (half_width + inward)).abs()).max(0.).powi(2);
            if weight == 0. {
                continue;
            }
            let z = dot(local, normal);
            let (j, t, _) = source_row
                .windows(2)
                .enumerate()
                .map(|(j, pair)| {
                    let dx = pair[1].0 - pair[0].0;
                    let dz = pair[1].1 - pair[0].1;
                    let length_squared = dx * dx + dz * dz;
                    let t = if length_squared > 0. {
                        ((x - pair[0].0) * dx + (z - pair[0].1) * dz) / length_squared
                    } else {
                        0.
                    };
                    let t = t.clamp(0., 1.);
                    let distance =
                        (x - pair[0].0 - t * dx).powi(2) + (z - pair[0].1 - t * dz).powi(2);
                    (j, t, distance)
                })
                .min_by(|a, b| a.2.total_cmp(&b.2).then(a.0.cmp(&b.0)))
                .unwrap();
            let old_x = source_row[j].0 * (1. - t) + source_row[j + 1].0 * t;
            let old_z = source_row[j].1 * (1. - t) + source_row[j + 1].1 * t;
            let target_x = targets[j][0] * (1. - t) + targets[j + 1][0] * t;
            let target_z = targets[j][1] * (1. - t) + targets[j + 1][1] * t;
            let blend = (inward / dimensions.blend_length).clamp(0., 1.);
            let blend = blend * blend * (3. - 2. * blend);
            for k in 0..3 {
                delta[k] += weight
                    * blend
                    * ((target_x - old_x) * transverse[k] + (target_z - old_z) * normal[k]);
            }
            total += weight;
        }
        if total > 0. {
            for k in 0..3 {
                point[k] += delta[k] / total;
            }
        }
    }
    Ok(())
}

/// Equal arclength samples of a channel with straight floor and walls and
/// circular upper shoulders. Width is lip-to-lip; floor depth is positive.
pub(super) fn channel_sample(t: f64, p: &Incoming) -> [f64; 2] {
    let r = p.shoulder_radius;
    let floor = p.width - 2. * r;
    let wall = p.depth.abs() - r;
    let arc = std::f64::consts::FRAC_PI_2 * r;
    let half = arc + wall + floor * 0.5;
    let right = t >= 0.5;
    let distance = if right {
        (1. - t) * 2. * half
    } else {
        t * 2. * half
    };
    let (x, z) = if distance <= arc {
        let angle = distance / r;
        (p.width * 0.5 - r * angle.sin(), -r + r * angle.cos())
    } else if distance <= arc + wall {
        (p.width * 0.5 - r, -r - (distance - arc))
    } else {
        (p.width * 0.5 - r - (distance - arc - wall), -p.depth.abs())
    };
    [if right { x } else { -x }, z * p.depth.signum()]
}
