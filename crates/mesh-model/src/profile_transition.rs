//! Explicit corner-preserving correspondence and sampled-path loft placement.
//! These constructors retain f64 authoring data and audit the ordinary f32 boundary.
use super::*;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TransitionLoop {
    pub points: Vec<[f64; 2]>,
    /// Positive intervals on every authored edge, including the closing edge.
    pub edge_intervals: Vec<u32>,
    /// Left rotation of the sampled loop after winding normalization.
    pub seam_offset: u32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TransitionHole {
    pub name: String,
    pub boundary: TransitionLoop,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TransitionProfile {
    pub outer: TransitionLoop,
    pub holes: Vec<TransitionHole>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TransitionSection {
    pub profile: TransitionProfile,
    pub origin: [f64; 3],
    pub axis_u: [f64; 3],
    pub axis_v: [f64; 3],
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PathLoftStation {
    pub distance: f64,
    pub rotation_degrees: f64,
    pub profile: TransitionProfile,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PathLoftParams {
    pub path: Vec<[f64; 3]>,
    pub initial_up: [f64; 3],
    pub stations: Vec<PathLoftStation>,
}
fn on_segment(a: [f64; 2], b: [f64; 2], p: [f64; 2]) -> bool {
    terrain_strip::orient(a, b, p) == 0
        && (0..2).all(|k| p[k] >= a[k].min(b[k]) && p[k] <= a[k].max(b[k]))
}
fn intersects(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> bool {
    let (x, y, z, w) = (
        terrain_strip::orient(a, b, c),
        terrain_strip::orient(a, b, d),
        terrain_strip::orient(c, d, a),
        terrain_strip::orient(c, d, b),
    );
    (x * y < 0 && z * w < 0)
        || on_segment(a, b, c)
        || on_segment(a, b, d)
        || on_segment(c, d, a)
        || on_segment(c, d, b)
}
fn simple(points: &[[f64; 2]]) -> Result<(), ModelError> {
    if !(3..=64).contains(&points.len()) || points.iter().flatten().any(|v| !v.is_finite()) {
        return Err(invalid(
            "transition authored loop requires 3..64 finite points",
        ));
    }
    for i in 0..points.len() {
        let next = (i + 1) % points.len();
        let prev = (i + points.len() - 1) % points.len();
        if points[i] == points[next]
            || (terrain_strip::orient(points[prev], points[i], points[next]) == 0
                && (on_segment(points[prev], points[i], points[next])
                    || on_segment(points[i], points[next], points[prev])))
        {
            return Err(invalid(
                "transition authored loop has collapsed or reversing edges",
            ));
        }
        for j in i + 1..points.len() {
            if j == next || (j + 1) % points.len() == i {
                continue;
            }
            if intersects(
                points[i],
                points[next],
                points[j],
                points[(j + 1) % points.len()],
            ) {
                return Err(invalid("transition authored loop crosses or touches"));
            }
        }
    }
    Ok(())
}
fn inside(ring: &[[f64; 2]], p: [f64; 2]) -> bool {
    let mut winding = 0;
    for i in 0..ring.len() {
        let a = ring[i];
        let b = ring[(i + 1) % ring.len()];
        let sign = terrain_strip::orient(a, b, p);
        if a[1] <= p[1] && b[1] > p[1] && sign > 0 {
            winding += 1;
        }
        if a[1] > p[1] && b[1] <= p[1] && sign < 0 {
            winding -= 1;
        }
    }
    winding != 0
}
fn placements(rings: &[&[[f64; 2]]]) -> Result<(), ModelError> {
    for (i, a) in rings.iter().enumerate() {
        simple(a)?;
        for b in &rings[..i] {
            for j in 0..a.len() {
                for k in 0..b.len() {
                    if intersects(a[j], a[(j + 1) % a.len()], b[k], b[(k + 1) % b.len()]) {
                        return Err(invalid("transition authored boundaries cross or touch"));
                    }
                }
            }
        }
        if i > 0
            && (!inside(rings[0], a[0])
                || rings[1..i]
                    .iter()
                    .any(|b| inside(b, a[0]) || inside(a, b[0])))
        {
            return Err(invalid(
                "transition authored holes must be disjoint and strictly inside outer boundary",
            ));
        }
    }
    Ok(())
}
fn loop_bounds(p: &TransitionLoop) -> Result<(), ModelError> {
    if !(3..=64).contains(&p.points.len()) || p.edge_intervals.len() != p.points.len() {
        return Err(unsupported(
            "transition authored loop requires 3..64 corners and matching interval count",
        ));
    }
    if p.edge_intervals.iter().any(|&v| v == 0 || v > 64)
        || p.edge_intervals.iter().map(|&v| v as usize).sum::<usize>() > 64
    {
        return Err(unsupported(
            "transition sampled loop exceeds positive interval or 64 corner budget",
        ));
    }
    Ok(())
}
fn profile_bounds(p: &TransitionProfile) -> Result<(), ModelError> {
    if p.holes.len() > 16 {
        return Err(unsupported("transition profiles support at most 16 holes"));
    }
    loop_bounds(&p.outer)?;
    for h in &p.holes {
        if h.name.is_empty()
            || h.name.len() > 64
            || !h
                .name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
        {
            return Err(invalid(
                "transition hole names require 1..64 ASCII alphanumeric/_.- bytes",
            ));
        }
        loop_bounds(&h.boundary)?;
    }
    Ok(())
}
fn sampled_loop(p: &TransitionLoop, outer: bool) -> Result<Vec<[f64; 2]>, ModelError> {
    if !(3..=64).contains(&p.points.len())
        || p.points.len() != p.edge_intervals.len()
        || p.points.iter().flatten().any(|v| !v.is_finite())
        || p.edge_intervals.iter().any(|&v| v == 0 || v > 64)
    {
        return Err(invalid(
            "transition loop requires 3..64 finite corners and one positive bounded interval count per edge",
        ));
    }
    simple(&p.points)?;
    let count: usize = p.edge_intervals.iter().map(|&v| v as usize).sum();
    if count > 64 || p.seam_offset as usize >= count {
        return Err(invalid(
            "transition sampled loop exceeds 64 corners or seam domain",
        ));
    }
    let mut points = Vec::with_capacity(count);
    for i in 0..p.points.len() {
        let a = p.points[i];
        let b = p.points[(i + 1) % p.points.len()];
        if a == b {
            return Err(invalid("transition authored edge is collapsed"));
        }
        for j in 0..p.edge_intervals[i] {
            // Keep every authored corner bit-for-bit; interpolate only interior samples.
            points.push(if j == 0 {
                a
            } else {
                let t = f64::from(j) / f64::from(p.edge_intervals[i]);
                std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t)
            });
        }
    }
    simple(&points)?;
    let area = terrain_strip::rational_area(&terrain_strip::rational_polygon(&points));
    let zero = num_rational::BigRational::from_integer(0.into());
    if area == zero {
        return Err(invalid("transition loop has zero signed area"));
    }
    if (area > zero) != outer {
        points.reverse();
    }
    points.rotate_left(p.seam_offset as usize);
    Ok(points)
}
/// Normalized seam-rotated outer boundary (empty name), followed by named holes.
pub type SampledTransitionLoops = Vec<(String, Vec<[f64; 2]>)>;
pub fn sampled_loops(p: &TransitionProfile) -> Result<SampledTransitionLoops, ModelError> {
    profile_bounds(p)?;
    let mut holes = p.holes.iter().collect::<Vec<_>>();
    holes.sort_by(|a, b| a.name.cmp(&b.name));
    if holes.iter().any(|h| h.name.is_empty()) || holes.windows(2).any(|h| h[0].name == h[1].name) {
        return Err(invalid("transition hole names must be nonempty and unique"));
    }
    let authored = std::iter::once(p.outer.points.as_slice())
        .chain(holes.iter().map(|h| h.boundary.points.as_slice()))
        .collect::<Vec<_>>();
    placements(&authored)?;
    let mut out = vec![(String::new(), sampled_loop(&p.outer, true)?)];
    for h in holes {
        out.push((h.name.clone(), sampled_loop(&h.boundary, false)?));
    }
    placements(&out.iter().map(|(_, p)| p.as_slice()).collect::<Vec<_>>())?;
    Ok(out)
}
fn extent(points: &[[f64; 2]]) -> f64 {
    let a = points[0];
    points
        .iter()
        .map(|p| (p[0] - a[0]).hypot(p[1] - a[1]))
        .fold(0., f64::max)
}
/// Samples explicit edges, retaining every corner and matching holes by name.
/// Rejection at the ordinary boundary never rewrites the authored profile.
pub fn resample(p: &TransitionProfile) -> Result<Profile, ModelError> {
    let rings = sampled_loops(p)?;
    let convert = |points: &[[f64; 2]]| -> Result<ProfileShape, ModelError> {
        let scale = extent(points);
        let mut out = vec![];
        for p in points {
            let q = p.map(|v| v as f32);
            if p.iter().zip(q).any(|(a, b)| {
                !b.is_finite()
                    || (*a != 0. && b == 0.)
                    || a.abs() > scale * 1e8
                    || (*a - f64::from(b)).abs() > scale * 2e-6
            }) {
                return Err(unsupported(
                    "transition profile exceeds ordinary boundary precision bounds",
                ));
            }
            out.push(q);
        }
        Ok(ProfileShape::Polygon { points: out })
    };
    let profile = Profile {
        outer: convert(&rings[0].1)?,
        holes: rings[1..]
            .iter()
            .map(|(name, points)| {
                Ok(ProfileHole {
                    name: name.clone(),
                    shape: convert(points)?,
                })
            })
            .collect::<Result<_, ModelError>>()?,
    };
    let mut scratch = PolyMesh::default();
    profile::append(&mut scratch, &profile)?;
    Ok(profile)
}
/// Converts an existing represented profile into an explicit correspondence recipe.
pub fn from_profile(
    profile: &Profile,
    edge_intervals: &[Vec<u32>],
    seam_offsets: &[u32],
) -> Result<TransitionProfile, ModelError> {
    let mut scratch = PolyMesh::default();
    profile::append(&mut scratch, profile)?;
    let face = scratch.faces.values().next().unwrap();
    let ranges = face.ring_ranges()?;
    if edge_intervals.len() != ranges.len() || seam_offsets.len() != ranges.len() {
        return Err(invalid(
            "transition correspondence needs counts and seam for every loop",
        ));
    }
    let boundaries = ranges
        .iter()
        .enumerate()
        .map(|(i, r)| TransitionLoop {
            points: face.vertices[r.clone()]
                .iter()
                .map(|v| {
                    let p = scratch.vertices[v];
                    [f64::from(p[0]), f64::from(p[1])]
                })
                .collect(),
            edge_intervals: edge_intervals[i].clone(),
            seam_offset: seam_offsets[i],
        })
        .collect::<Vec<_>>();
    let p = TransitionProfile {
        outer: boundaries[0].clone(),
        holes: face
            .hole_names
            .iter()
            .enumerate()
            .map(|(i, name)| TransitionHole {
                name: name.clone(),
                boundary: boundaries[i + 1].clone(),
            })
            .collect(),
    };
    resample(&p)?;
    Ok(p)
}
fn difference(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}
fn unit(v: [f64; 3]) -> Result<[f64; 3], ModelError> {
    let n = v[0].hypot(v[1]).hypot(v[2]);
    if !n.is_finite() || n <= 1e-12 {
        return Err(invalid("path loft frame direction is collapsed"));
    }
    Ok(v.map(|x| x / n))
}
fn project(v: [f64; 3], t: [f64; 3]) -> Result<[f64; 3], ModelError> {
    let d = dot(v, t);
    unit(std::array::from_fn(|i| v[i] - d * t[i]))
}
/// Uses outgoing chord frames at path corners, final incoming frame at the endpoint.
/// Minimal rotations transport the initial projected local Y; no fallback axis exists.
pub fn path_sections(p: &PathLoftParams) -> Result<Vec<TransitionSection>, ModelError> {
    if !(2..=513).contains(&p.path.len()) {
        return Err(unsupported("path loft requires 2..513 path points"));
    }
    if !(2..=32).contains(&p.stations.len()) || p.initial_up.iter().any(|x| !x.is_finite()) {
        return Err(invalid(
            "path loft requires 2..32 stations and finite initial up",
        ));
    }
    // Reject every oversized resource before copying any authored path or profile.
    for station in &p.stations {
        profile_bounds(&station.profile)?;
    }
    let length = authored_path::validate(&authored_path::Path {
        points: p.path.clone(),
    })?;
    let mut previous = None;
    for station in &p.stations {
        if !station.distance.is_finite()
            || station.distance < 0.
            || station.distance > length
            || previous.is_some_and(|d| station.distance <= d)
            || !station.rotation_degrees.is_finite()
            || station.rotation_degrees.abs() > 3600.
        {
            return Err(invalid(
                "path loft stations require increasing in-domain distances and bounded finite rotations",
            ));
        }
        previous = Some(station.distance);
        resample(&station.profile)?;
    }
    let mut distances = vec![0.];
    let mut tangents = vec![];
    for pair in p.path.windows(2) {
        let d = difference(pair[1], pair[0]);
        let t = unit(d)?;
        distances.push(distances.last().unwrap() + d[0].hypot(d[1]).hypot(d[2]));
        tangents.push(t);
    }
    let mut ups = vec![project(unit(p.initial_up)?, tangents[0])?];
    for i in 1..tangents.len() {
        let a = tangents[i - 1];
        let b = tangents[i];
        let c = dot(a, b).clamp(-1., 1.);
        if c <= -1. + 1e-10 {
            return Err(invalid("path loft cannot transport reversing frames"));
        }
        let v = cross(a, b);
        let first = cross(v, ups[i - 1]);
        let second = cross(v, first);
        ups.push(project(
            std::array::from_fn(|k| ups[i - 1][k] + first[k] + second[k] / (1. + c)),
            b,
        )?);
    }
    let mut out = vec![];
    for s in &p.stations {
        let i = distances
            .partition_point(|&d| d <= s.distance)
            .saturating_sub(1)
            .min(tangents.len() - 1);
        let origin = if s.distance == length {
            *p.path.last().unwrap()
        } else if s.distance == distances[i] {
            p.path[i]
        } else {
            std::array::from_fn(|k| p.path[i][k] + tangents[i][k] * (s.distance - distances[i]))
        };
        let y = ups[i];
        let x = cross(y, tangents[i]);
        let (sin, cos) = s.rotation_degrees.to_radians().sin_cos();
        out.push(TransitionSection {
            profile: s.profile.clone(),
            origin,
            axis_u: std::array::from_fn(|k| cos * x[k] + sin * y[k]),
            axis_v: std::array::from_fn(|k| -sin * x[k] + cos * y[k]),
        });
    }
    Ok(out)
}
pub(crate) fn apply(
    source: &PolyMesh,
    out: &mut PolyMesh,
    sections: &[TransitionSection],
    material: u32,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<loft::LoftOutput, ModelError> {
    if !(2..=32).contains(&sections.len()) {
        return Err(invalid("profile transition requires 2..32 sections"));
    }
    let mut converted = vec![];
    let mut topology = None;
    for s in sections {
        if s.origin
            .iter()
            .chain(&s.axis_u)
            .chain(&s.axis_v)
            .any(|v| !v.is_finite())
            || (dot(s.axis_u, s.axis_u) - 1.).abs() > 1e-10
            || (dot(s.axis_v, s.axis_v) - 1.).abs() > 1e-10
            || dot(s.axis_u, s.axis_v).abs() > 1e-10
        {
            return Err(invalid(
                "transition section requires finite orthonormal axes within 1e-10",
            ));
        }
        let rings = sampled_loops(&s.profile)?;
        let signature = rings
            .iter()
            .map(|(name, p)| (name.clone(), p.len()))
            .collect::<Vec<_>>();
        if topology.as_ref().is_some_and(|t| *t != signature) {
            return Err(invalid(
                "transition sections require equal sampled counts and matching named holes",
            ));
        }
        topology = Some(signature);
        let profile = resample(&s.profile)?;
        let origin = s.origin.map(|v| v as f32);
        let axis_u = s.axis_u.map(|v| v as f32);
        let axis_v = s.axis_v.map(|v| v as f32);
        if s.origin
            .iter()
            .chain(&s.axis_u)
            .chain(&s.axis_v)
            .any(|&v| !((v as f32).is_finite()) || (v != 0. && v as f32 == 0.))
        {
            return Err(unsupported(
                "transition section frame loses nonzero authored coordinate at ordinary boundary",
            ));
        }

        for (_, points) in rings {
            let scale = extent(&points);
            for p in points {
                let q = p.map(|v| v as f32);
                for i in 0..3 {
                    let exact = s.origin[i] + s.axis_u[i] * p[0] + s.axis_v[i] * p[1];
                    let represented = (axis_u[i] * q[0] + axis_v[i] * q[1]) + origin[i];
                    if !represented.is_finite()
                        || (exact != 0. && represented == 0.)
                        || exact.abs() > scale * 1e8
                        || (exact - f64::from(represented)).abs() > scale * 2e-6
                    {
                        return Err(unsupported(
                            "transition world target exceeds ordinary boundary precision bounds",
                        ));
                    }
                }
            }
        }
        converted.push(LoftSection {
            profile,
            origin,
            axis_u,
            axis_v,
            seam_offsets: vec![],
        });
    }
    loft::apply(source, out, &converted, material, recipes, provenance)
}
