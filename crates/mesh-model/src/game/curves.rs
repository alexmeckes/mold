use super::*;
/// Cubic sampling and minimal-rotation frame transport. New faces have UV0;
/// optional source channels remain unchanged and are not invented for new faces.
#[allow(clippy::too_many_arguments)]
pub(super) fn sweep(
    m: &mut PolyMesh,
    cp: [[f32; 3]; 4],
    segments: u32,
    sides: u32,
    radius: [f32; 2],
    width: [f32; 2],
    roll: [f32; 2],
    up: [f32; 3],
    capped: bool,
    mat: u32,
) -> Result<(), ModelError> {
    if !(1..=256).contains(&segments) || !(3..=64).contains(&sides) || (segments + 1) * sides > 8192
    {
        return Err(unsupported(
            "sweep sampling budget: segments 1..256, sides 3..64, vertices <=8192",
        ));
    }
    if cp
        .iter()
        .flatten()
        .chain(radius.iter())
        .chain(width.iter())
        .chain(roll.iter())
        .chain(up.iter())
        .any(|x| !x.is_finite())
        || radius.iter().chain(width.iter()).any(|x| *x <= 0.)
    {
        return Err(invalid(
            "finite curve controls and positive endpoint radii/widths required",
        ));
    }
    let mut frame = unit(up.map(f64::from))?;
    let mut prev = None;
    let mut rings = vec![];
    for i in 0..=segments {
        let t = i as f64 / segments as f64;
        let u = 1. - t;
        let p: [f64; 3] = std::array::from_fn(|k| {
            u * u * u * cp[0][k] as f64
                + 3. * u * u * t * cp[1][k] as f64
                + 3. * u * t * t * cp[2][k] as f64
                + t * t * t * cp[3][k] as f64
        });
        let tangent = unit(std::array::from_fn(|k| {
            3. * u * u * (cp[1][k] - cp[0][k]) as f64
                + 6. * u * t * (cp[2][k] - cp[1][k]) as f64
                + 3. * t * t * (cp[3][k] - cp[2][k]) as f64
        }))?;
        if let Some(old) = prev {
            let axis = cross(old, tangent);
            let c = dot(old, tangent);
            if c < -0.999999 {
                return Err(unsupported("sweep tangent reverses; split curve"));
            }
            let axf = cross(axis, frame);
            let axaxf = cross(axis, axf);
            frame = std::array::from_fn(|k| frame[k] + axf[k] + axaxf[k] / (1. + c));
        }
        frame = unit(std::array::from_fn(|k| {
            frame[k] - dot(frame, tangent) * tangent[k]
        }))?;
        let binormal = cross(tangent, frame);
        let angle = roll[0] as f64 * (1. - t) + roll[1] as f64 * t;
        let r = radius[0] as f64 * (1. - t) + radius[1] as f64 * t;
        let w = width[0] as f64 * (1. - t) + width[1] as f64 * t;
        let mut ring = vec![];
        for j in 0..sides {
            let a = j as f64 / sides as f64 * std::f64::consts::TAU;
            let x = a.cos() * w;
            let y = a.sin() * r;
            let xx = x * angle.cos() - y * angle.sin();
            let yy = x * angle.sin() + y * angle.cos();
            ring.push(add_vertex(
                m,
                std::array::from_fn(|k| (p[k] + xx * frame[k] + yy * binormal[k]) as f32),
            )?);
        }
        rings.push(ring);
        prev = Some(tangent);
    }
    for i in 0..segments as usize {
        for j in 0..sides as usize {
            let n = (j + 1) % sides as usize;
            let uv = vec![
                [j as f32 / sides as f32, i as f32 / segments as f32],
                [(j + 1) as f32 / sides as f32, i as f32 / segments as f32],
                [
                    (j + 1) as f32 / sides as f32,
                    (i + 1) as f32 / segments as f32,
                ],
                [j as f32 / sides as f32, (i + 1) as f32 / segments as f32],
            ];
            let f = add_face(
                m,
                vec![rings[i][j], rings[i][n], rings[i + 1][n], rings[i + 1][j]],
                uv,
                mat,
            )?;
            m.faces.get_mut(&f).unwrap().quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        }
    }
    if capped {
        for (idx, reverse) in [(0, true), (segments as usize, false)] {
            let mut vs = rings[idx].clone();
            if reverse {
                vs.reverse();
            }
            let uv = vs
                .iter()
                .enumerate()
                .map(|(j, _)| {
                    let a = j as f32 / sides as f32 * std::f32::consts::TAU;
                    [0.5 + 0.5 * a.cos(), 0.5 + 0.5 * a.sin()]
                })
                .collect();
            add_face(m, vs, uv, mat)?;
        }
    }
    Ok(())
}
