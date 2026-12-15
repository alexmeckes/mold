//! A rounded cuboid with six retained planar panels and welded curved patches.
use super::*;

type Sample = ([i32; 3], [u32; 3]);

pub(super) fn append(
    m: &mut PolyMesh,
    size: [f32; 3],
    radius: f32,
    segments: u32,
    material: u32,
    origin: [f32; 3],
) -> Result<BTreeMap<String, Vec<FaceId>>, ModelError> {
    if origin.iter().any(|x| !x.is_finite())
        || size.iter().any(|x| !x.is_finite() || *x <= 0.)
        || !radius.is_finite()
        || radius <= 0.
        || size.iter().any(|x| radius as f64 >= *x as f64 * 0.5)
        || !(1..=16).contains(&segments)
    {
        return Err(invalid(
            "rounded_box requires finite positive size, 0 < radius < min(size)/2 and 1..16 segments",
        ));
    }
    let core = size.map(|x| x as f64 * 0.5 - radius as f64);
    let feature_scale = core
        .iter()
        .copied()
        .fold(radius as f64, f64::min)
        .min(2. * radius as f64 * (std::f64::consts::FRAC_PI_4 / segments as f64).sin());
    let tolerance = 2e-6 * feature_scale;
    let mut samples = BTreeMap::<Sample, VertexId>::new();
    let mut positions = BTreeSet::new();
    let mut roles = BTreeMap::<String, Vec<FaceId>>::new();
    for name in [
        "top",
        "bottom",
        "side_faces",
        "edge_bands",
        "corner_patches",
    ] {
        roles.insert(name.into(), vec![]);
    }
    // Integer normal coordinates make every patch boundary share exactly the
    // same sample, independent of floating point coordinate comparisons.
    let mut emit =
        |samples_for_face: Vec<Sample>, role: &str, smooth: bool| -> Result<(), ModelError> {
            let mut vertices = Vec::new();
            for sample @ (sign, q) in samples_for_face {
                let id = if let Some(id) = samples.get(&sample) {
                    *id
                } else {
                    let d = q.map(|v| {
                        if v == segments {
                            1.
                        } else {
                            (v as f64 * std::f64::consts::FRAC_PI_2 / segments as f64).sin()
                        }
                    });
                    let length = dot(d, d).sqrt();
                    let local: [f64; 3] = std::array::from_fn(|k| {
                        sign[k] as f64 * (core[k] + radius as f64 * d[k] / length)
                    });
                    let p: [f32; 3] = std::array::from_fn(|k| (origin[k] as f64 + local[k]) as f32);
                    if (0..3).any(|k| {
                        !p[k].is_finite()
                            || ((p[k] as f64 - origin[k] as f64) - local[k]).abs() > tolerance
                    }) {
                        return Err(invalid(
                            "rounded_box exceeds coordinate precision at origin",
                        ));
                    }
                    let bits = p.map(|x| if x == 0. { 0 } else { x.to_bits() });
                    if !positions.insert(bits) {
                        return Err(invalid(
                            "rounded_box samples collapse at coordinate precision",
                        ));
                    }
                    let id = add_vertex(m, p)?;
                    samples.insert(sample, id);
                    id
                };
                vertices.push(id);
            }
            let a = m.vertices[&vertices[0]];
            let n = cross(
                sub(m.vertices[&vertices[1]], a),
                sub(m.vertices[&vertices[2]], a),
            );
            let center: [f64; 3] = std::array::from_fn(|k| {
                vertices
                    .iter()
                    .map(|v| m.vertices[v][k] as f64 - origin[k] as f64)
                    .sum::<f64>()
                    / vertices.len() as f64
            });
            let orientation = dot(n, center);
            if !orientation.is_finite()
                || orientation == 0.
                || dot(n, n).sqrt() <= feature_scale * feature_scale * 1e-8
            {
                return Err(invalid("rounded_box has degenerate represented face"));
            }
            if orientation < 0. {
                vertices.reverse();
            }
            let a = m.vertices[&vertices[0]];
            for i in 1..vertices.len() - 1 {
                let fan_normal = cross(
                    sub(m.vertices[&vertices[i]], a),
                    sub(m.vertices[&vertices[i + 1]], a),
                );
                if dot(fan_normal, center) <= 0.
                    || dot(fan_normal, fan_normal).sqrt() <= feature_scale * feature_scale * 1e-8
                {
                    return Err(invalid(
                        "rounded_box represented face is not outward and nondegenerate",
                    ));
                }
            }
            let uv = (0..vertices.len())
                .map(|i| match i {
                    0 => [0., 0.],
                    1 => [1., 0.],
                    2 => [1., 1.],
                    _ => [0., 1.],
                })
                .collect();
            let id = add_face(m, vertices, uv, material)?;
            if smooth {
                m.faces.get_mut(&id).unwrap().shading = FaceShading::Smooth;
            }
            roles.get_mut(role).unwrap().push(id);
            Ok(())
        };
    for axis in 0..3 {
        let u = (axis + 1) % 3;
        let v = (axis + 2) % 3;
        for side in [-1, 1] {
            let mut q = [0; 3];
            q[axis] = segments;
            let panel = [[-1, -1], [1, -1], [1, 1], [-1, 1]].map(|[a, b]| {
                let mut sign = [side; 3];
                sign[u] = a;
                sign[v] = b;
                (sign, q)
            });
            emit(
                panel.to_vec(),
                if axis == 2 {
                    if side == 1 { "top" } else { "bottom" }
                } else {
                    "side_faces"
                },
                false,
            )?;
        }
        // Axis is the straight direction of each quarter cylinder.
        for su in [-1, 1] {
            for sv in [-1, 1] {
                for i in 0..segments {
                    let band = [(-1, i), (1, i), (1, i + 1), (-1, i + 1)].map(|(s, t)| {
                        let mut sign = [1; 3];
                        sign[axis] = s as i32;
                        sign[u] = su;
                        sign[v] = sv;
                        let mut q = [0; 3];
                        q[u] = segments - t;
                        q[v] = t;
                        (sign, q)
                    });
                    emit(band.to_vec(), "edge_bands", true)?;
                }
            }
        }
    }
    for sx in [-1, 1] {
        for sy in [-1, 1] {
            for sz in [-1, 1] {
                let sign = [sx, sy, sz];
                for i in 0..segments {
                    for j in 0..segments - i {
                        let q = |a, b| (sign, [a, b, segments - a - b]);
                        emit(
                            vec![q(i, j), q(i + 1, j), q(i, j + 1)],
                            "corner_patches",
                            true,
                        )?;
                        if i + j + 1 < segments {
                            emit(
                                vec![q(i + 1, j), q(i + 1, j + 1), q(i, j + 1)],
                                "corner_patches",
                                true,
                            )?;
                        }
                    }
                }
            }
        }
    }
    Ok(roles)
}
