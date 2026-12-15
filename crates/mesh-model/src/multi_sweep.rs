//! Connected, explicitly sampled cubic sweeps with an owned polygon section.
//!
//! Guarantees concern the represented mesh, not unsampled points on the cubics.
//! Spans share one ring. This constructor has no closed-path support.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Span {
    pub control_points: [[f32; 3]; 4],
    pub segments: u32,
    /// Positive anisotropic section scales, interpolated as cubic Bezier values.
    pub scale: [[f32; 2]; 4],
    /// Cubic Bezier rotation controls, in radians about the path tangent.
    pub twist: [f32; 4],
}
/// Longitudinal sidewall material coordinates; geometry and cap UVs are unaffected.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum SideVPolicy {
    #[default]
    ChordDistance,
    StationIndex,
}
impl SideVPolicy {
    pub fn is_default(&self) -> bool {
        *self == Self::ChordDistance
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    #[serde(default, skip_serializing_if = "SideVPolicy::is_default")]
    pub side_v_policy: SideVPolicy,
    /// Simple counterclockwise outer polygon, without a repeated closing point.
    pub profile: Vec<[f32; 2]>,
    /// Named holes, sampled and normalized clockwise by the owned profile machinery.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub holes: Vec<profile::ProfileHole>,
    pub spans: Vec<Span>,
    pub up: [f32; 3],
    pub capped: bool,
    #[serde(default)]
    pub material: u32,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Output {
    pub mesh: PolyMesh,
    pub roles: BTreeMap<String, Vec<FaceId>>,
}
fn unit(v: [f64; 3]) -> Result<[f64; 3], ModelError> {
    let length = v[0].hypot(v[1]).hypot(v[2]);
    if !length.is_finite() || length == 0. {
        return Err(invalid(
            "multi sweep has a zero or nonfinite sampled direction",
        ));
    }
    Ok(v.map(|x| x / length))
}
fn cubic<const N: usize>(p: [[f64; N]; 4], t: f64) -> [f64; N] {
    let u = 1. - t;
    std::array::from_fn(|k| {
        p[0][k] * u.powi(3)
            + 3. * p[1][k] * u * u * t
            + 3. * p[2][k] * u * t * t
            + p[3][k] * t.powi(3)
    })
}
fn derivative(s: &Span, t: f64) -> [f64; 3] {
    let u = 1. - t;
    std::array::from_fn(|k| {
        let c = s.control_points.map(|p| f64::from(p[k]));
        3. * (u * u * (c[1] - c[0]) + 2. * u * t * (c[2] - c[1]) + t * t * (c[3] - c[2]))
    })
}
struct Station {
    point: [f64; 3],
    tangent: [f64; 3],
    scale: [f64; 2],
    twist: f64,
    distance: f64,
}
/// Builds independently owned geometry. No source UV1/color channels are invented.
///
/// Bounds: 1..16 spans, 2..128 intervals/span, <=512 total intervals,
/// 3..64 corners per loop, <=16 named holes, <=256 total section corners,
/// <=8192 vertices. Joins require identical endpoint
/// position/scale/twist controls and unit-tangent dot >= 1-1e-6. Adjacent sampled
/// tangents must have positive dot; sampled twist changes must be <= pi/2.
/// All twist controls are within +/-32*pi. Initial up must have a perpendicular
/// projection longer than 1e-8 of its length. Complete mesh validation rejects
/// represented degeneracy, overlapping/touching surfaces and self intersections.
/// Caps use the original profile coordinates as UV0; side UV0 is normalized
/// profile perimeter and sampled centerline arclength, with a corner UV seam.
pub fn build(params: &Params) -> Result<Output, ModelError> {
    let Params {
        side_v_policy,
        profile,
        spans,
        holes,
        up,
        capped,
        material,
    } = params;
    if !(1..=16).contains(&spans.len()) || !(3..=64).contains(&profile.len()) {
        return Err(unsupported(
            "multi sweep requires 1..16 spans and 3..64 profile corners",
        ));
    }
    if spans[0].control_points[0] == spans.last().unwrap().control_points[3] {
        return Err(unsupported(
            "multi sweep open path must have distinct endpoints; closed paths are unsupported",
        ));
    }
    let intervals: u32 = spans.iter().map(|s| s.segments.min(513)).sum();
    if spans.iter().any(|s| !(2..=128).contains(&s.segments))
        || intervals > 512
        || (intervals as usize + 1) * profile.len() > 8192
    {
        return Err(unsupported("multi sweep sampling budget exceeded"));
    }
    if up
        .iter()
        .chain(profile.iter().flatten())
        .any(|v| !v.is_finite())
        || spans.iter().any(|s| {
            s.control_points
                .iter()
                .flatten()
                .chain(s.scale.iter().flatten())
                .chain(s.twist.iter())
                .any(|v| !v.is_finite())
                || s.scale.iter().flatten().any(|v| *v <= 0.)
                || s.twist
                    .iter()
                    .any(|v| f64::from(*v).abs() > 32. * std::f64::consts::PI)
        })
    {
        return Err(invalid(
            "multi sweep requires finite controls, positive scales and twist within +/-32*pi radians",
        ));
    }
    // Reuse the exact bounded polygon predicates and triangulation contract.
    let mut check = PolyMesh::default();
    profile::append(
        &mut check,
        &profile::Profile {
            outer: profile::ProfileShape::Polygon {
                points: profile.clone(),
            },
            holes: holes.clone(),
        },
    )?;
    rebuild_edges(&mut check)?;
    validate(&check)?;
    let area: f64 = profile
        .iter()
        .zip(profile.iter().cycle().skip(1))
        .map(|(a, b)| f64::from(a[0]) * f64::from(b[1]) - f64::from(a[1]) * f64::from(b[0]))
        .sum();
    if area <= 0. {
        return Err(invalid("multi sweep profile must be counterclockwise"));
    }
    let section = check.faces.values().next().unwrap();
    let profile = &section.corner_uvs;
    let ranges = section.ring_ranges()?;
    if profile.len() > 256 || (intervals as usize + 1) * profile.len() > 8192 {
        return Err(unsupported("multi sweep all-loop sampling budget exceeded"));
    }
    for pair in spans.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        if a.control_points[3] != b.control_points[0]
            || a.scale[3] != b.scale[0]
            || a.twist[3] != b.twist[0]
            || dot(unit(derivative(a, 1.))?, unit(derivative(b, 0.))?) < 1. - 1e-6
        {
            return Err(invalid(
                "multi sweep spans require shared endpoint position/scale/twist and aligned endpoint tangents",
            ));
        }
    }
    let mut stations: Vec<Station> = vec![];
    for (span_index, s) in spans.iter().enumerate() {
        for i in 0..=s.segments {
            if span_index > 0 && i == 0 {
                continue;
            }
            let t = f64::from(i) / f64::from(s.segments);
            let point = cubic(s.control_points.map(|p| p.map(f64::from)), t);
            let tangent = unit(derivative(s, t))?;
            let scale = cubic(s.scale.map(|p| p.map(f64::from)), t);
            let twist = cubic(s.twist.map(|v| [f64::from(v)]), t)[0];
            let mut distance = 0.;
            if let Some(prev) = stations.last() {
                if dot(prev.tangent, tangent) <= 0.
                    || (twist - prev.twist).abs() > std::f64::consts::FRAC_PI_2
                {
                    return Err(unsupported(
                        "multi sweep sampled turn >=90 degrees or twist step >pi/2; increase sampling or split the curve",
                    ));
                }
                let delta: [f64; 3] = std::array::from_fn(|k| point[k] - prev.point[k]);
                let length = delta[0].hypot(delta[1]).hypot(delta[2]);
                if length == 0. {
                    return Err(invalid("multi sweep has repeated sampled centers"));
                }
                distance = prev.distance + length;
            }
            stations.push(Station {
                point,
                tangent,
                scale,
                twist,
                distance,
            });
        }
    }
    let mut normal = unit(up.map(f64::from))?;
    let initial = stations[0].tangent;
    normal = std::array::from_fn(|k| normal[k] - dot(normal, initial) * initial[k]);
    if dot(normal, normal) <= 1e-16 {
        return Err(invalid(
            "multi sweep up is parallel or too close to the initial tangent",
        ));
    }
    normal = unit(normal)?;
    let mut mesh = PolyMesh::default();
    let mut rings = vec![];
    let mut old_tangent = initial;
    for s in &stations {
        let axis = cross(old_tangent, s.tangent);
        let c = dot(old_tangent, s.tangent);
        let ax = cross(axis, normal);
        let axax = cross(axis, ax);
        normal = std::array::from_fn(|k| normal[k] + ax[k] + axax[k] / (1. + c));
        normal = unit(std::array::from_fn(|k| {
            normal[k] - dot(normal, s.tangent) * s.tangent[k]
        }))?;
        let binormal = cross(s.tangent, normal);
        let (sin, cos) = s.twist.sin_cos();
        let mut ring = vec![];
        for p in profile {
            let x = f64::from(p[0]) * s.scale[0];
            let y = f64::from(p[1]) * s.scale[1];
            let xx = x * cos - y * sin;
            let yy = x * sin + y * cos;
            let position: [f64; 3] =
                std::array::from_fn(|k| s.point[k] + xx * normal[k] + yy * binormal[k]);
            let rounded = position.map(|v| v as f32);
            if rounded.iter().any(|v| !v.is_finite()) {
                return Err(invalid("multi sweep positions exceed f32 range"));
            }
            ring.push(add_vertex(&mut mesh, rounded)?);
        }
        rings.push(ring);
        old_tangent = s.tangent;
    }
    let length = stations.last().unwrap().distance;
    let mut sides = vec![];
    let mut roles = BTreeMap::new();
    for (loop_index, range) in ranges.iter().enumerate() {
        let mut perimeter = vec![0.];
        for j in range.clone() {
            let n = if j + 1 == range.end {
                range.start
            } else {
                j + 1
            };
            let a = profile[j];
            let b = profile[n];
            perimeter.push(
                perimeter.last().unwrap()
                    + (f64::from(a[0]) - f64::from(b[0])).hypot(f64::from(a[1]) - f64::from(b[1])),
            );
        }
        let total = *perimeter.last().unwrap();
        let mut loop_faces = vec![];
        for i in 0..rings.len() - 1 {
            let (v0, v1) = match side_v_policy {
                SideVPolicy::ChordDistance => (
                    (stations[i].distance / length) as f32,
                    (stations[i + 1].distance / length) as f32,
                ),
                SideVPolicy::StationIndex => (
                    (i as f64 / (rings.len() - 1) as f64) as f32,
                    ((i + 1) as f64 / (rings.len() - 1) as f64) as f32,
                ),
            };
            for j in range.clone() {
                let n = if j + 1 == range.end {
                    range.start
                } else {
                    j + 1
                };
                let u0 = (perimeter[j - range.start] / total) as f32;
                let u1 = (perimeter[j - range.start + 1] / total) as f32;
                let id = add_face(
                    &mut mesh,
                    vec![rings[i][j], rings[i][n], rings[i + 1][n], rings[i + 1][j]],
                    vec![[u0, v0], [u1, v0], [u1, v1], [u0, v1]],
                    *material,
                )?;
                mesh.faces.get_mut(&id).unwrap().quad_diagonal = Some(QuadDiagonal::ZeroTwo);
                loop_faces.push(id);
            }
        }
        sides.extend(&loop_faces);
        roles.insert(
            if loop_index == 0 {
                "outer_side_faces".into()
            } else {
                format!("hole_{}_side_faces", holes[loop_index - 1].name)
            },
            loop_faces,
        );
    }
    roles.insert("side_faces".into(), sides);
    for (name, index, reverse) in [("start_cap", 0, true), ("end_cap", rings.len() - 1, false)] {
        let mut faces = vec![];
        if *capped {
            let mut ring = rings[index].clone();
            let mut uv = profile.clone();
            if reverse {
                for range in &ranges {
                    ring[range.clone()].reverse();
                    uv[range.clone()].reverse();
                }
            }
            let id = add_face(&mut mesh, ring, uv, *material)?;
            let cap = mesh.faces.get_mut(&id).unwrap();
            cap.hole_starts = section.hole_starts.clone();
            cap.hole_names = section.hole_names.clone();
            faces.push(id);
        }
        roles.insert(name.into(), faces);
    }
    rebuild_edges(&mut mesh)?;
    // Profile seam and cap rims are intentional UV discontinuities.
    for edge in mesh.edges.values_mut() {
        let seam = rings.windows(2).any(|r| {
            ranges
                .iter()
                .any(|range| key([r[0][range.start], r[1][range.start]]) == edge.vertices)
        });
        let cap = (*capped)
            && [0, rings.len() - 1].iter().any(|&i| {
                rings[i].contains(&edge.vertices[0]) && rings[i].contains(&edge.vertices[1])
            });
        edge.seam = seam || cap;
    }
    validate(&mesh)?;
    roles.insert("faces".into(), mesh.faces.keys().copied().collect());
    Ok(Output { mesh, roles })
}
