//! Explicit physical-distance open sections with minimal-transport frames.
use super::*;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpenSweepStation {
    pub distance: f64,
    pub rotation_degrees: f64,
    pub section: Vec<[f64; 2]>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VariableOpenSweepParams {
    pub path: Vec<[f64; 3]>,
    pub initial_up: [f64; 3],
    pub stations: Vec<OpenSweepStation>,
    #[serde(default)]
    pub topology: rail_surface::SurfaceTopology,
    pub material: u32,
}
pub(crate) fn plan(
    source: &PolyMesh,
    p: &VariableOpenSweepParams,
) -> Result<OperationPlan, ModelError> {
    rail_surface::sheet(source, &rows(p)?, p.material, p.topology)
}
fn difference(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}
fn unit(v: [f64; 3]) -> Result<[f64; 3], ModelError> {
    let n = v[0].hypot(v[1]).hypot(v[2]);
    if !n.is_finite() || n <= 1e-12 {
        return Err(invalid("variable open sweep frame direction is collapsed"));
    }
    Ok(v.map(|x| x / n))
}
fn project(v: [f64; 3], t: [f64; 3]) -> Result<[f64; 3], ModelError> {
    let d = dot(v, t);
    unit(std::array::from_fn(|i| v[i] - d * t[i]))
}
/// Uses outgoing chord frames at path corners, final incoming frame at the endpoint.
/// Minimal rotations transport the initial projected local Y; no fallback axis exists.
fn rows(p: &VariableOpenSweepParams) -> Result<Vec<Vec<[f64; 3]>>, ModelError> {
    if !(2..=513).contains(&p.path.len()) {
        return Err(unsupported(
            "variable open sweep requires 2..513 path points",
        ));
    }
    if !(2..=32).contains(&p.stations.len()) || p.initial_up.iter().any(|x| !x.is_finite()) {
        return Err(invalid(
            "variable open sweep requires 2..32 stations and finite initial up",
        ));
    }
    // Reject every oversized resource before copying any authored path or profile.
    for station in &p.stations {
        if station.section.len() != p.stations[0].section.len()
            || !(2..=64).contains(&station.section.len())
        {
            return Err(invalid(
                "variable open sweep requires matching 2..64 section vertices",
            ));
        }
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
                "variable open sweep stations require increasing in-domain distances and bounded finite rotations",
            ));
        }
        previous = Some(station.distance);
        rail_surface::section_check(&station.section)?;
        let lowered = station
            .section
            .iter()
            .map(|q| q.map(|v| f64::from(v as f32)))
            .collect::<Vec<_>>();
        if station
            .section
            .iter()
            .flatten()
            .any(|&v| !(v as f32).is_finite() || (v != 0. && v as f32 == 0.))
        {
            return Err(unsupported(
                "variable open sweep section loses authored coordinate at ordinary boundary",
            ));
        }
        rail_surface::section_check(&lowered)?;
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
            return Err(invalid(
                "variable open sweep cannot transport reversing frames",
            ));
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
        let u: [f64; 3] = std::array::from_fn(|k| cos * x[k] + sin * y[k]);
        let v: [f64; 3] = std::array::from_fn(|k| -sin * x[k] + cos * y[k]);
        out.push(
            s.section
                .iter()
                .map(|q| std::array::from_fn(|k| origin[k] + q[0] * u[k] + q[1] * v[k]))
                .collect(),
        );
    }
    Ok(out)
}
