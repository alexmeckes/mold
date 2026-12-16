//! A spherical dome sampled at uniform meridional arc angles.
use super::*;

type Roles = (
    BTreeMap<String, Vec<FaceId>>,
    BTreeMap<String, Vec<VertexId>>,
);

#[allow(clippy::too_many_arguments)]
pub(super) fn append(
    m: &mut PolyMesh,
    diameter: f64,
    rise: f64,
    segments: u32,
    rings: u32,
    capped: bool,
    material: u32,
    origin: [f32; 3],
) -> Result<Roles, ModelError> {
    let a = diameter * 0.5;
    let h = rise;
    if !(a as f32).is_finite()
        || a as f32 <= 0.
        || h as f32 <= 0.
        || !h.is_finite()
        || h <= 0.
        || h > a
        || origin.iter().any(|x| !x.is_finite())
        || !(3..=64).contains(&segments)
        || !(1..=32).contains(&rings)
    {
        return Err(invalid(
            "spherical_cap requires finite positive rim_diameter, 0 < rise <= rim_diameter/2, segments 3..64 and rings 1..32",
        ));
    }
    let theta = 2. * (h / a).atan();
    let mut ideal = BTreeMap::<VertexId, [f64; 3]>::new();
    let mut unique = BTreeSet::new();
    let tolerance = [a, a, h].map(|s| 2e-6 * s / rings as f64);
    let mut sample = |local: [f64; 3]| -> Result<VertexId, ModelError> {
        // Add the world origin in f64, then round exactly once to ordinary storage.
        let p: [f32; 3] = std::array::from_fn(|k| (origin[k] as f64 + local[k]) as f32);
        if (0..3).any(|k| {
            !p[k].is_finite() || (p[k] as f64 - origin[k] as f64 - local[k]).abs() > tolerance[k]
        }) {
            return Err(invalid(
                "spherical_cap exceeds coordinate precision at origin",
            ));
        }
        if !unique.insert(p.map(|x| if x == 0. { 0 } else { x.to_bits() })) {
            return Err(invalid(
                "spherical_cap samples collapse at coordinate precision",
            ));
        }
        let id = add_vertex(m, p)?;
        ideal.insert(id, local);
        Ok(id)
    };
    let mut bands = Vec::new();
    for j in 0..rings {
        let t = 1. - j as f64 / rings as f64;
        // These ratios avoid subtracting the very large sphere radius for a
        // shallow cap. The explicit rim controls are independent of rise.
        let radius = if j == 0 {
            a
        } else {
            a * (t * theta).sin() / theta.sin()
        };
        let z = if j == 0 {
            0.
        } else {
            let q = (t * theta * 0.5).sin() / (theta * 0.5).sin();
            h * (1. - q * q)
        };
        let mut band = Vec::new();
        for i in 0..segments {
            let (sin, cos) = crate::profile::sin_cos_degrees(360. * i as f64 / segments as f64);
            band.push(sample([radius * cos, radius * sin, z])?);
        }
        bands.push(band);
    }
    let apex = sample([0., 0., h])?;
    let mut roles = BTreeMap::from([("faces".into(), vec![]), ("dome".into(), vec![])]);
    let mut emit = |vertices: Vec<VertexId>, dome: bool| -> Result<(), ModelError> {
        // Compare every represented fan triangle with the authored f64 shape.
        // A coordinate bound alone cannot detect local collapse or inversion.
        for i in 1..vertices.len() - 1 {
            let ids = [vertices[0], vertices[i], vertices[i + 1]];
            let difference =
                |b: VertexId| std::array::from_fn(|k| ideal[&b][k] - ideal[&ids[0]][k]);
            let expected = cross(difference(ids[1]), difference(ids[2]));
            let actual = cross(
                sub(m.vertices[&ids[1]], m.vertices[&ids[0]]),
                sub(m.vertices[&ids[2]], m.vertices[&ids[0]]),
            );
            let area = dot(expected, expected).sqrt();
            let delta = std::array::from_fn::<_, 3, _>(|k| actual[k] - expected[k]);
            if !area.is_finite()
                || area <= 0.
                || dot(actual, expected) <= 0.
                || dot(delta, delta).sqrt() > area * 1e-4
            {
                return Err(invalid(
                    "spherical_cap represented face is distorted or degenerate",
                ));
            }
        }
        // A single planar disk chart gives the apex one UV and has no meridian seam.
        let v_sign = if dome { 1. } else { -1. };
        let uvs = vertices
            .iter()
            .map(|id| {
                let p = ideal[id];
                [
                    (0.5 + p[0] / diameter) as f32,
                    (0.5 + v_sign * p[1] / diameter) as f32,
                ]
            })
            .collect();
        let id = add_face(m, vertices, uvs, material)?;
        let face = m.faces.get_mut(&id).unwrap();
        face.shading = if dome {
            FaceShading::Smooth
        } else {
            FaceShading::Flat
        };
        if face.vertices.len() == 4 {
            face.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        }
        roles.get_mut("faces").unwrap().push(id);
        roles
            .entry(if dome { "dome" } else { "base" }.into())
            .or_default()
            .push(id);
        Ok(())
    };
    for j in 0..rings as usize {
        for i in 0..segments as usize {
            let next = (i + 1) % segments as usize;
            let mut vertices = vec![bands[j][i], bands[j][next]];
            if j + 1 == rings as usize {
                vertices.push(apex);
            } else {
                vertices.extend([bands[j + 1][next], bands[j + 1][i]]);
            }
            emit(vertices, true)?;
        }
    }
    if capped {
        emit(bands[0].iter().rev().copied().collect(), false)?;
    }
    Ok((
        roles,
        BTreeMap::from([
            ("rim".into(), bands[0].clone()),
            ("apex".into(), vec![apex]),
        ]),
    ))
}
