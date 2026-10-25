use super::*;

struct BackgroundSample {
    relief: f64,
    normal: [f64; 3],
    point: [f64; 3],
}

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
    let background = params
        .background
        .as_ref()
        .map(character_topology::filtered_reference)
        .transpose()?;
    let relief = |points: &[[f64; 3]]| -> Result<Vec<BackgroundSample>, ModelError> {
        let Some(target) = &background else {
            return Ok(vec![]);
        };
        let reference = params.background.as_ref().unwrap();
        let report = conform::inspect_projection_with_geometric_normals(
            target,
            points,
            &conform::Projection::Nearest,
            reference.max_distance,
            conform::NormalPolicy::HitTriangle,
            conform::AmbiguityPolicy::Reject,
            params.background_normal == BackgroundNormalPolicy::AreaWeightedGeometric,
        )?;
        report
            .samples
            .iter()
            .zip(points)
            .map(|(hit, point)| {
                let hit = hit.as_ref().ok_or_else(|| {
                    unsupported("dimensional background projection misses within max_distance")
                })?;
                if dot(hit.normal, normal) <= 0.5 {
                    return Err(unsupported(
                        "dimensional background projection requires aligned oriented normals",
                    ));
                }
                Ok(BackgroundSample {
                    relief: dot(sub(*point, hit.point), hit.normal),
                    normal: hit.normal,
                    point: hit.point,
                })
            })
            .collect()
    };
    let point_relief = relief(points)?;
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
        let projected_relief = relief(&samples)?;
        if background.is_some() {
            for (coordinate, height) in coordinates.iter_mut().zip(projected_relief) {
                coordinate.1 = height.relief;
            }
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
                if background.is_some() {
                    p.1
                } else {
                    p.1 - (first.1 * (1. - t) + last.1 * t)
                }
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
            return Err(unsupported(if background.is_some() {
                "dimensional junction incoming section crosses its explicit background with mixed signed relief"
            } else {
                "dimensional junction incoming section crosses its straight lip baseline; curved or scalloped backgrounds with mixed signed heights are unsupported"
            }));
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
        let targets = if let Some(bands) = &dimensions.bands {
            band_targets(&coordinates, bands, dimensions, params.anchor_tolerance)?
        } else {
            arclength
                .into_iter()
                .map(|s| channel_sample(s / length, dimensions))
                .collect::<Vec<_>>()
        };
        frames.push((
            midpoint,
            axis,
            transverse.map(|v| v * orientation),
            coordinates,
            targets,
            dimensions,
        ));
    }
    let mut shifted = vec![];
    let mut desired_relief = vec![];
    for (point_index, point) in points.iter_mut().enumerate() {
        let original = *point;
        let mut delta = [0.; 3];
        let mut total = 0.;
        let mut relief_delta = 0.;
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
            let z = if background.is_some() {
                point_relief[point_index].relief
            } else {
                dot(local, normal)
            };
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
            let relief_normal = if background.is_some() {
                point_relief[point_index].normal
            } else {
                normal
            };
            let transverse = if background.is_some() {
                background_transverse(*transverse, relief_normal)?
            } else {
                *transverse
            };
            for k in 0..3 {
                delta[k] += weight
                    * blend
                    * ((target_x - old_x) * transverse[k]
                        + if background.is_none() {
                            (target_z - old_z) * normal[k]
                        } else {
                            0.
                        });
            }
            relief_delta += weight * blend * (target_z - old_z);
            total += weight;
        }
        if total > 0. {
            for k in 0..3 {
                point[k] += delta[k] / total;
            }
        }
        if background.is_some() {
            let sample = &point_relief[point_index];
            let displacement = sub(*point, original);
            shifted.push(std::array::from_fn(|k| sample.point[k] + displacement[k]));
            desired_relief.push(sample.relief + if total > 0. { relief_delta / total } else { 0. });
        }
    }
    if background.is_some() {
        // Resample the immutable background after transverse motion. This avoids
        // carrying a tangent-plane baseline across a curved reference.
        let projected = relief(&shifted)?;
        for ((point, sample), desired) in points.iter_mut().zip(projected).zip(desired_relief) {
            *point = std::array::from_fn(|k| sample.point[k] + desired * sample.normal[k]);
        }
    }
    Ok(())
}

/// Unit chart-coordinate movement tangent to the actual background normal.
/// Its projection onto the chart's transverse axis is exactly one; width edits
/// therefore preserve the chart width without changing signed relief.
fn background_transverse(transverse: [f64; 3], normal: [f64; 3]) -> Result<[f64; 3], ModelError> {
    let alignment = dot(transverse, normal);
    let denominator = 1. - alignment * alignment;
    if !denominator.is_finite() || denominator <= 1e-8 {
        return Err(unsupported(
            "dimensional background transverse chart is unresolved",
        ));
    }
    Ok(std::array::from_fn(|k| {
        (transverse[k] - alignment * normal[k]) / denominator
    }))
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

/// Recipe-local bands preserve the authored floor and collar width proportions.
pub(super) fn band_targets(
    row: &[(f64, f64, usize)],
    bands: &PhysicalBands,
    p: &Incoming,
    tolerance: f64,
) -> Result<Vec<[f64; 2]>, ModelError> {
    let spans = bands.spans.map(|s| [s[0] as usize, s[1] as usize]);
    if spans[0][0] != 0
        || spans[8][1] != row.len() - 1
        || spans.iter().enumerate().any(|(i, s)| {
            s[0] > s[1] || s[1] >= row.len() || (matches!(i, 0 | 2 | 4 | 6 | 8) && s[0] == s[1])
        })
        || spans.windows(2).any(|s| s[0][1] != s[1][0])
    {
        return Err(invalid(
            "dimensional physical bands must cover the complete incoming row in nine contiguous spans; only collars may be empty",
        ));
    }
    let left = spans[2][0];
    let right = spans[6][1];
    let width = row[right].0 - row[left].0;
    let floor_depth = -row[spans[4][0]].1 * p.depth.signum();
    if width <= tolerance
        || floor_depth <= tolerance
        || row[spans[4][1]].0 - row[spans[4][0]].0 <= tolerance
    {
        return Err(unsupported(
            "dimensional physical bands require resolved physical width and floor relief",
        ));
    }
    if row.iter().any(|pnt| pnt.1 * p.depth.signum() > tolerance) {
        return Err(unsupported(
            "dimensional physical band relief opposes the requested signed depth",
        ));
    }
    let midpoint = (row[left].0 + row[right].0) * 0.5;
    let mut targets = row
        .iter()
        .map(|pnt| {
            [
                midpoint + (pnt.0 - midpoint) * p.width / width,
                pnt.1 * p.depth.abs() / floor_depth,
            ]
        })
        .collect::<Vec<_>>();
    fillet(
        row,
        &mut targets,
        spans[1],
        spans[2],
        p.shoulder_radius,
        tolerance,
    )?;
    fillet(
        row,
        &mut targets,
        spans[6],
        spans[7],
        p.shoulder_radius,
        tolerance,
    )?;
    Ok(targets)
}

/// Split the true circular fillet at its angular midpoint between adjacent
/// authored bands. Each band's source arclength fractions remain unchanged.
fn fillet(
    row: &[(f64, f64, usize)],
    targets: &mut [[f64; 2]],
    incoming: [usize; 2],
    outgoing: [usize; 2],
    radius: f64,
    tolerance: f64,
) -> Result<(), ModelError> {
    let [start, corner] = incoming;
    let [join, end] = outgoing;
    if corner != join || start == corner || corner == end {
        return Err(unsupported(
            "physical radius requires nonempty collar and wall bands",
        ));
    }
    let a = targets[start];
    let c = targets[corner];
    let b = targets[end];
    let u = [c[0] - a[0], c[1] - a[1]];
    let v = [b[0] - c[0], b[1] - c[1]];
    let lu = u[0].hypot(u[1]);
    let lv = v[0].hypot(v[1]);
    if lu <= tolerance || lv <= tolerance {
        return Err(unsupported("physical radius has unresolved adjacent bands"));
    }
    let u = u.map(|x| x / lu);
    let v = v.map(|x| x / lv);
    let turn = (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1]);
    if turn.abs() <= tolerance || turn.abs() >= std::f64::consts::PI - tolerance {
        return Err(unsupported(
            "physical radius requires a resolved nonreversing shoulder corner",
        ));
    }
    let trim = radius * (turn.abs() * 0.5).tan();
    if trim >= lu - tolerance || trim >= lv - tolerance {
        return Err(unsupported(
            "requested physical radius exceeds available collar or wall space",
        ));
    }
    // Authored bands must actually be straight in the physical relief chart.
    for ([lo, hi], origin, direction) in [(incoming, a, u), (outgoing, c, v)] {
        for point in &targets[lo..=hi] {
            let d = [point[0] - origin[0], point[1] - origin[1]];
            if (d[0] * direction[1] - d[1] * direction[0]).abs() > tolerance {
                return Err(unsupported(
                    "physical radius requires straight sampled collar and wall bands",
                ));
            }
        }
    }
    let tangent = [c[0] - trim * u[0], c[1] - trim * u[1]];
    let center = [
        tangent[0] - turn.signum() * radius * u[1],
        tangent[1] + turn.signum() * radius * u[0],
    ];
    let angle = (tangent[1] - center[1]).atan2(tangent[0] - center[0]);
    let arc_length = radius * turn.abs();
    let point_at = |distance: f64| {
        if distance <= lu - trim {
            [a[0] + distance * u[0], a[1] + distance * u[1]]
        } else if distance < lu - trim + arc_length {
            let angle = angle + turn.signum() * (distance - (lu - trim)) / radius;
            [
                center[0] + radius * angle.cos(),
                center[1] + radius * angle.sin(),
            ]
        } else {
            let distance = distance - (lu - trim + arc_length);
            [
                c[0] + trim * v[0] + distance * v[0],
                c[1] + trim * v[1] + distance * v[1],
            ]
        }
    };
    for ([lo, hi], offset, length) in [
        (incoming, 0., lu - trim + arc_length * 0.5),
        (
            outgoing,
            lu - trim + arc_length * 0.5,
            lv - trim + arc_length * 0.5,
        ),
    ] {
        let mut lengths = vec![0.];
        for i in lo..hi {
            lengths.push(
                lengths.last().unwrap() + (row[i + 1].0 - row[i].0).hypot(row[i + 1].1 - row[i].1),
            );
        }
        let total = *lengths.last().unwrap();
        if total <= tolerance {
            return Err(unsupported(
                "physical radius band has unresolved source arclength",
            ));
        }
        for (i, d) in lengths.into_iter().enumerate() {
            targets[lo + i] = point_at(offset + length * d / total);
        }
    }
    Ok(())
}

#[cfg(test)]
mod physical_band_tests {
    use super::*;

    fn fixture() -> (Vec<(f64, f64, usize)>, PhysicalBands, Incoming) {
        let row = [
            (-2., 0.),
            (-1.8, -0.05),
            (-1.6, -0.2),
            (-1.6, -0.5),
            (-1.6, -0.8),
            (-1.3, -1.),
            (-0.65, -1.),
            (0., -1.),
            (0.65, -1.),
            (1.3, -1.),
            (1.6, -0.8),
            (1.6, -0.5),
            (1.6, -0.2),
            (1.8, -0.05),
            (2., 0.),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, (x, z))| (x, z, i))
        .collect();
        let bands = PhysicalBands {
            spans: [
                [0, 1],
                [1, 2],
                [2, 4],
                [4, 5],
                [5, 9],
                [9, 10],
                [10, 12],
                [12, 13],
                [13, 14],
            ],
        };
        let p = Incoming {
            bands: Some(bands.clone()),
            boundary_start: 0,
            boundary_count: 15,
            width: 3.2,
            depth: 1.,
            shoulder_radius: 0.2,
            blend_length: 2.,
        };
        (row, bands, p)
    }

    #[test]
    fn physical_bands_preserve_floor_and_outer_collar_proportions() {
        let (row, bands, p) = fixture();
        let target = band_targets(&row, &bands, &p, 1e-8).unwrap();
        for i in [0, 1, 4, 5, 6, 7, 8, 9, 10, 13, 14] {
            assert!((row[i].0 - target[i][0]).abs() < 1e-12);
            assert!((row[i].1 - target[i][1]).abs() < 1e-12);
        }
        assert_ne!(target[2], [row[2].0, row[2].1]);
    }

    #[test]
    fn width_motion_on_tilted_background_preserves_relief_and_chart_width() {
        let normal = [0.6, 0., 0.8];
        let transverse = [1., 0., 0.];
        let displacement = background_transverse(transverse, normal)
            .unwrap()
            .map(|x| x * 0.25);
        assert!(dot(displacement, normal).abs() < 1e-14);
        assert!((dot(displacement, transverse) - 0.25).abs() < 1e-14);
        // The previous global-transverse displacement would add 0.15 relief.
        assert!((dot([0.25, 0., 0.], normal) - 0.15).abs() < 1e-14);
        assert!(background_transverse(normal, normal).is_err());
    }

    #[test]
    fn asymmetric_outer_collars_keep_virtual_width_center_fixed() {
        let (mut row, bands, mut p) = fixture();
        row[0].0 -= 0.7;
        for point in &mut row {
            point.0 += 0.35;
        }
        p.width *= 1.1;
        let target = band_targets(&row, &bands, &p, 1e-8).unwrap();
        assert!((target[7][0] - 0.35).abs() < 1e-12);
        assert!((target[0][0] - (0.35 + (row[0].0 - 0.35) * 1.1)).abs() < 1e-12);
    }

    #[test]
    fn physical_bands_reject_missing_or_overlapping_source_spans() {
        let (row, mut bands, p) = fixture();
        bands.spans[3][0] = 3;
        assert!(band_targets(&row, &bands, &p, 1e-8).is_err());
        bands.spans[3] = [4, 5];
        bands.spans[8][1] = 13;
        assert!(band_targets(&row, &bands, &p, 1e-8).is_err());
    }

    #[test]
    fn physical_bands_edit_width_depth_and_radius_without_erasing_collars() {
        let (row, bands, mut p) = fixture();
        let baseline = band_targets(&row, &bands, &p, 1e-8).unwrap();
        p.width *= 1.1;
        p.depth *= 1.1;
        p.shoulder_radius *= 1.1;
        let target = band_targets(&row, &bands, &p, 1e-8).unwrap();
        for (sample, actual) in baseline.iter().zip(target) {
            assert!((sample[0] * 1.1 - actual[0]).abs() < 1e-12);
            assert!((sample[1] * 1.1 - actual[1]).abs() < 1e-12);
        }
    }
}
