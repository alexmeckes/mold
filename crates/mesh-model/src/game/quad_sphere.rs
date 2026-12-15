//! Six cube patches projected onto an ellipsoid, sharing integer lattice samples.
use super::*;

pub(super) fn append(
    m: &mut PolyMesh,
    radii: [f32; 3],
    divisions: u32,
    material: u32,
    origin: [f32; 3],
) -> Result<BTreeMap<String, Vec<FaceId>>, ModelError> {
    if radii.iter().any(|r| !r.is_finite() || *r <= 0.)
        || origin.iter().any(|x| !x.is_finite())
        || !(1..=16).contains(&divisions)
    {
        return Err(invalid(
            "quad_sphere requires finite positive radii and divisions 1..16",
        ));
    }
    let feature_scale =
        radii.iter().copied().fold(f32::INFINITY, f32::min) as f64 / divisions as f64;
    let tolerance = feature_scale * 2e-6;
    let mut samples = BTreeMap::<[u32; 3], VertexId>::new();
    let mut positions = BTreeSet::new();
    let mut roles = BTreeMap::<String, Vec<FaceId>>::new();
    roles.insert("faces".into(), vec![]);
    for axis in 0..3 {
        let u = (axis + 1) % 3;
        let v = (axis + 2) % 3;
        for side in [0, divisions] {
            let role = match (axis, side == 0) {
                (0, true) => "left",
                (0, false) => "right",
                (1, true) => "front",
                (1, false) => "back",
                (2, true) => "bottom",
                _ => "top",
            };
            roles.insert(role.into(), vec![]);
            for j in 0..divisions {
                for i in 0..divisions {
                    let mut vertices = Vec::with_capacity(4);
                    let mut uvs = Vec::with_capacity(4);
                    for [a, b] in [[i, j], [i + 1, j], [i + 1, j + 1], [i, j + 1]] {
                        let mut q = [0; 3];
                        q[axis] = side;
                        q[u] = a;
                        q[v] = b;
                        let id = if let Some(&id) = samples.get(&q) {
                            id
                        } else {
                            // Normalization in f64 preserves the authored radius and
                            // allows odd divisions without asymmetric seam rounding.
                            let direction = q.map(|x| 2. * x as f64 / divisions as f64 - 1.);
                            let length = dot(direction, direction).sqrt();
                            let local: [f64; 3] =
                                std::array::from_fn(|k| radii[k] as f64 * direction[k] / length);
                            let p: [f32; 3] =
                                std::array::from_fn(|k| (origin[k] as f64 + local[k]) as f32);
                            if (0..3).any(|k| {
                                !p[k].is_finite()
                                    || (p[k] as f64 - origin[k] as f64 - local[k]).abs() > tolerance
                            }) {
                                return Err(invalid(
                                    "quad_sphere exceeds coordinate precision at origin",
                                ));
                            }
                            if !positions.insert(p.map(|x| if x == 0. { 0 } else { x.to_bits() })) {
                                return Err(invalid(
                                    "quad_sphere samples collapse at coordinate precision",
                                ));
                            }
                            let id = add_vertex(m, p)?;
                            samples.insert(q, id);
                            id
                        };
                        vertices.push(id);
                        uvs.push([a as f32 / divisions as f32, b as f32 / divisions as f32]);
                    }
                    if side == 0 {
                        vertices.reverse();
                        uvs.reverse();
                        for uv in &mut uvs {
                            uv[0] = 1. - uv[0];
                        }
                    }
                    let center: [f64; 3] = std::array::from_fn(|k| {
                        vertices
                            .iter()
                            .map(|id| m.vertices[id][k] as f64 - origin[k] as f64)
                            .sum::<f64>()
                            * 0.25
                    });
                    for [a, b, c] in [[0, 1, 2], [0, 2, 3]] {
                        let n = cross(
                            sub(m.vertices[&vertices[b]], m.vertices[&vertices[a]]),
                            sub(m.vertices[&vertices[c]], m.vertices[&vertices[a]]),
                        );
                        if !dot(n, center).is_finite()
                            || dot(n, center) <= 0.
                            || dot(n, n).sqrt() <= feature_scale * feature_scale * 1e-8
                        {
                            return Err(invalid(
                                "quad_sphere represented face is not outward and nondegenerate",
                            ));
                        }
                    }
                    let id = add_face(m, vertices, uvs, material)?;
                    let face = m.faces.get_mut(&id).unwrap();
                    face.shading = FaceShading::Smooth;
                    // Unequal radii and odd lattice divisions can produce warped
                    // quads. Retain the explicit triangle interpretation.
                    face.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
                    roles.get_mut(role).unwrap().push(id);
                    roles.get_mut("faces").unwrap().push(id);
                }
            }
        }
    }
    // Keep six chart domains even at cube edges where corner UVs coincide.
    let lattice = samples
        .iter()
        .map(|(&q, &id)| (id, q))
        .collect::<BTreeMap<_, _>>();
    rebuild_edges(m)?;
    for edge in m.edges.values_mut() {
        if let (Some(a), Some(b)) = (
            lattice.get(&edge.vertices[0]),
            lattice.get(&edge.vertices[1]),
        ) {
            let fixed = (0..3)
                .filter(|&k| a[k] == b[k] && (a[k] == 0 || a[k] == divisions))
                .count();
            if fixed >= 2 {
                edge.seam = true;
            }
        }
    }
    Ok(roles)
}
