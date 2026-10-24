//! One Catmull–Clark pass over complete components, with binary/fractional creases.
//! The CPU planner evaluates bounded affine stencils in anchored f64 arithmetic,
//! audits one f32 conversion and emits literal position recipes. The configured
//! executor constructs these recipes; no execution backend fallback is involved.
use super::*;
use crate::repetition::{RepeatOutput, complete_selection};
type Weights = BTreeMap<VertexId, f64>;
fn accumulate(out: &mut Weights, input: &Weights, scale: f64) {
    for (&v, &w) in input {
        *out.entry(v).or_default() += w * scale;
    }
}
fn point(v: VertexId) -> Weights {
    BTreeMap::from([(v, 1.)])
}
fn average(ids: &[VertexId]) -> Weights {
    let scale = 1. / ids.len() as f64;
    ids.iter().map(|&v| (v, scale)).collect()
}
fn recipe(
    source: &PolyMesh,
    tolerance: f64,
    id: VertexId,
    weights: &Weights,
) -> Result<PositionRecipe, ModelError> {
    if weights.len() > 64 {
        return Err(unsupported(
            "subdivision affine stencil exceeds 64 source vertices",
        ));
    }
    if weights.keys().any(|v| {
        source.vertices[v]
            .iter()
            .any(|x| f64::from(*x).abs() > tolerance * 1e13)
    }) {
        return Err(unsupported(
            "subdivision coordinate/edge scale exceeds numeric audit range 1e8",
        ));
    }
    let anchor = source.vertices[weights.keys().next().unwrap()];
    let mut offset = [0f32; 3];
    for (k, &base) in anchor.iter().enumerate() {
        let expected = f64::from(base)
            + weights
                .iter()
                .map(|(v, w)| w * (f64::from(source.vertices[v][k]) - f64::from(base)))
                .sum::<f64>();
        // Absolute f32 weighted sums compound rounding over a high-valence
        // stencil, even when the true target is representable within the
        // unchanged source-edge tolerance. Round the anchored f64 target once.
        let actual = expected as f32;
        if !actual.is_finite() || (f64::from(actual) - expected).abs() > tolerance {
            return Err(unsupported(
                "subdivision stencil exceeds source-edge-relative f32 error bound 1e-5",
            ));
        }
        offset[k] = actual;
    }
    Ok(PositionRecipe {
        vertex: id,
        terms: vec![],
        matrix: IDENTITY,
        offset,
    })
}
// Child recipes already contain their audited literal represented positions.
// Testing the placeholder `out.vertices` here would inspect stale source
// positions and zero-initialized face/edge points instead of the planned child.
fn child_diagonal(
    face: &PolyFace,
    recipes: &BTreeMap<VertexId, PositionRecipe>,
) -> Result<QuadDiagonal, ModelError> {
    let geometry = PolyMesh {
        vertices: face
            .vertices
            .iter()
            .map(|&v| (v, recipes[&v].offset))
            .collect(),
        ..PolyMesh::default()
    };
    if quad::triangles(&geometry, face, QuadDiagonal::ZeroTwo).is_ok() {
        return Ok(QuadDiagonal::ZeroTwo);
    }
    quad::triangles(&geometry, face, QuadDiagonal::OneThree)?;
    Ok(QuadDiagonal::OneThree)
}

fn smooth_weights(
    v: VertexId,
    source: &PolyMesh,
    selected: &BTreeSet<FaceId>,
    vertex_edges: &BTreeMap<VertexId, Vec<[VertexId; 2]>>,
    face_weights: &BTreeMap<FaceId, Weights>,
) -> Result<Weights, ModelError> {
    let edges = &vertex_edges[&v];
    let n = edges.len();
    let incident = selected
        .iter()
        .filter(|f| source.faces[f].vertices.contains(&v))
        .collect::<Vec<_>>();
    if n < 3 || incident.len() != n {
        return Err(unsupported(
            "subdivision smooth vertex requires a complete interior fan",
        ));
    }
    let mut w = Weights::new();
    for f in incident {
        accumulate(&mut w, &face_weights[f], 1. / (n * n) as f64);
    }
    for pair in edges {
        accumulate(&mut w, &average(pair), 2. / (n * n) as f64);
    }
    accumulate(&mut w, &point(v), (n as f64 - 3.) / n as f64);
    Ok(w)
}
pub(crate) fn apply(
    source: &PolyMesh,
    out: &mut PolyMesh,
    faces: &[FaceId],
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<RepeatOutput, ModelError> {
    apply_impl(source, out, faces, None, recipes, provenance)
}
/// Explicit fractional policy. Edge masks blend by sharpness; vertex masks use
/// the second/third strongest incident sharpness for crease/corner blends.
/// Sharpness is bounded to the mesh's 0..1 range and decays on child edges.
pub(crate) fn apply_semi_sharp(
    source: &PolyMesh,
    out: &mut PolyMesh,
    faces: &[FaceId],
    decay: f32,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<RepeatOutput, ModelError> {
    if !decay.is_finite() || !(0.0..=1.0).contains(&decay) {
        return Err(invalid("semi-sharp decay must be finite in 0..1"));
    }
    apply_impl(source, out, faces, Some(decay), recipes, provenance)
}
fn apply_impl(
    source: &PolyMesh,
    out: &mut PolyMesh,
    faces: &[FaceId],
    decay: Option<f32>,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<RepeatOutput, ModelError> {
    let (selected, vertices) = complete_selection(source, faces)?;
    let tolerance = source
        .edges
        .values()
        .filter(|e| e.vertices.iter().all(|v| vertices.contains(v)))
        .map(|e| {
            let d = sub(
                source.vertices[&e.vertices[0]],
                source.vertices[&e.vertices[1]],
            );
            dot(d, d).sqrt()
        })
        .fold(f64::INFINITY, f64::min)
        * 1e-5;
    let mut incidence: BTreeMap<[VertexId; 2], Vec<FaceId>> = BTreeMap::new();
    let mut face_weights = BTreeMap::new();
    let mut face_points = BTreeMap::new();
    let corners = selected
        .iter()
        .map(|f| source.faces[f].vertices.len())
        .sum::<usize>();
    if source.faces.len() + corners > 100000
        || source.vertices.len() + corners + selected.len() > 100000
    {
        return Err(unsupported("subdivision exceeds mesh capacity"));
    }
    for &fid in &selected {
        let f = &source.faces[&fid];
        if !f.hole_starts.is_empty() {
            return Err(unsupported(
                "subdivision does not support holed faces; explicit tessellation is required",
            ));
        }
        for pair in f.boundary_corner_pairs()? {
            incidence
                .entry(key([f.vertices[pair.0], f.vertices[pair.1]]))
                .or_default()
                .push(fid);
        }
        let weights = average(&f.vertices);
        let id = add_vertex(out, [0.; 3])?;
        recipes.insert(id, recipe(source, tolerance, id, &weights)?);
        face_weights.insert(fid, weights);
        face_points.insert(fid, id);
    }
    let edge_lookup = source
        .edges
        .values()
        .map(|e| (key(e.vertices), e))
        .collect::<BTreeMap<_, _>>();
    let mut edge_points = BTreeMap::new();
    let mut hard_neighbors: BTreeMap<VertexId, Vec<VertexId>> = BTreeMap::new();
    let mut vertex_edges: BTreeMap<VertexId, Vec<[VertexId; 2]>> = BTreeMap::new();
    let mut sharp_neighbors: BTreeMap<VertexId, Vec<(VertexId, f64)>> = BTreeMap::new();
    let mut attributes = BTreeMap::new();
    for (&pair, adjacent) in &incidence {
        let e = edge_lookup[&pair];
        if decay.is_none() && e.crease != 0. && e.crease != 1. {
            return Err(unsupported(
                "subdivision supports binary crease values 0 or 1 only",
            ));
        }
        let hard = adjacent.len() == 1 || e.crease == 1.;
        for v in pair {
            vertex_edges.entry(v).or_default().push(pair);
            sharp_neighbors.entry(v).or_default().push((
                if pair[0] == v { pair[1] } else { pair[0] },
                if adjacent.len() == 1 {
                    1.
                } else {
                    f64::from(e.crease)
                },
            ));
            if hard {
                hard_neighbors.entry(v).or_default().push(if pair[0] == v {
                    pair[1]
                } else {
                    pair[0]
                });
            }
        }
        let mut weights = Weights::new();
        if hard {
            weights = average(&pair);
        } else if adjacent.len() == 2 {
            accumulate(&mut weights, &point(pair[0]), 0.25);
            accumulate(&mut weights, &point(pair[1]), 0.25);
            for f in adjacent {
                accumulate(&mut weights, &face_weights[f], 0.25);
            }
        } else {
            return Err(unsupported("subdivision requires manifold edges"));
        }
        if decay.is_some() && !hard {
            let mut blended = Weights::new();
            accumulate(&mut blended, &weights, 1. - f64::from(e.crease));
            accumulate(&mut blended, &average(&pair), f64::from(e.crease));
            weights = blended;
        }
        let id = add_vertex(out, [0.; 3])?;
        recipes.insert(id, recipe(source, tolerance, id, &weights)?);
        edge_points.insert(pair, id);
        for v in pair {
            attributes.insert(
                key([v, id]),
                (e.seam, decay.map_or(e.crease, |d| (e.crease - d).max(0.))),
            );
        }
    }
    for &v in &vertices {
        let hard = hard_neighbors.get(&v).map_or(&[][..], |v| v.as_slice());
        let weights = if decay.is_some() {
            let mut neighbors = sharp_neighbors[&v].clone();
            neighbors.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
            let second = neighbors.get(1).map_or(0., |p| p.1);
            let third = neighbors.get(2).map_or(0., |p| p.1);
            let mut weights = Weights::new();
            if second < 1. {
                accumulate(
                    &mut weights,
                    &smooth_weights(v, source, &selected, &vertex_edges, &face_weights)?,
                    1. - second,
                );
            }
            if second > third {
                let mut crease = Weights::from([(v, 0.75)]);
                for &(n, _) in neighbors.iter().take(2) {
                    accumulate(&mut crease, &point(n), 0.125);
                }
                accumulate(&mut weights, &crease, second - third);
            }
            if third > 0. {
                accumulate(&mut weights, &point(v), third);
            }
            weights
        } else if hard.len() >= 3 {
            point(v)
        } else if hard.len() == 2 {
            let mut w = point(v);
            for x in w.values_mut() {
                *x *= 0.75;
            }
            for &n in hard {
                accumulate(&mut w, &point(n), 0.125);
            }
            w
        } else {
            smooth_weights(v, source, &selected, &vertex_edges, &face_weights)?
        };
        recipes.insert(v, recipe(source, tolerance, v, &weights)?);
    }
    let mut generated = vec![];
    for &fid in &selected {
        let f = &source.faces[&fid];
        let n = f.vertices.len();
        let center = std::array::from_fn(|k| {
            (f.corner_uvs.iter().map(|uv| f64::from(uv[k])).sum::<f64>() / n as f64) as f32
        });
        for i in 0..n {
            let previous = (i + n - 1) % n;
            let next = (i + 1) % n;
            let midpoint = |a: usize, b: usize| {
                std::array::from_fn(|k| {
                    ((f64::from(f.corner_uvs[a][k]) + f64::from(f.corner_uvs[b][k])) * 0.5) as f32
                })
            };
            let id = add_face(
                out,
                vec![
                    f.vertices[i],
                    edge_points[&key([f.vertices[i], f.vertices[next]])],
                    face_points[&fid],
                    edge_points[&key([f.vertices[previous], f.vertices[i]])],
                ],
                vec![
                    f.corner_uvs[i],
                    midpoint(i, next),
                    center,
                    midpoint(previous, i),
                ],
                f.material,
            )?;
            let face = out.faces.get_mut(&id).unwrap();
            face.shading = f.shading;
            face.quad_diagonal = Some(child_diagonal(face, recipes)?);
            let weights = vec![
                vec![(i, 1.)],
                vec![(i, 0.5), (next, 0.5)],
                (0..n).map(|j| (j, 1. / n as f32)).collect(),
                vec![(previous, 0.5), (i, 0.5)],
            ];
            attribute_transfer::corners(source, out, fid, id, &weights);
            provenance.insert(id, vec![fid]);
            generated.push(id);
        }
        out.faces.remove(&fid);
        out.game_attributes.uv1.remove(&fid);
        out.game_attributes.colors.remove(&fid);
    }
    Ok(RepeatOutput {
        roles: BTreeMap::from([
            ("faces".into(), generated.clone()),
            ("quads".into(), generated),
        ]),
        edge_attributes: attributes,
    })
}

#[cfg(test)]
mod child_diagonal_tests {
    use super::*;

    fn fixture(points: [[f32; 3]; 4]) -> (PolyFace, BTreeMap<VertexId, PositionRecipe>) {
        let vertices = [VertexId(1), VertexId(2), VertexId(3), VertexId(4)];
        let recipes = vertices
            .into_iter()
            .zip(points)
            .map(|(vertex, offset)| {
                (
                    vertex,
                    PositionRecipe {
                        vertex,
                        terms: vec![],
                        matrix: IDENTITY,
                        offset,
                    },
                )
            })
            .collect();
        (
            PolyFace {
                vertices: vertices.to_vec(),
                corner_uvs: vec![[0.; 2]; 4],
                material: 0,
                shading: FaceShading::Flat,
                quad_diagonal: None,
                hole_starts: vec![],
                hole_names: vec![],
            },
            recipes,
        )
    }

    #[test]
    fn preferred_diagonal_is_stable_and_both_invalid_diagonals_reject() {
        let (face, recipes) = fixture([[0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [0., 1., 0.]]);
        assert_eq!(
            child_diagonal(&face, &recipes).unwrap(),
            QuadDiagonal::ZeroTwo
        );
        let (face, recipes) = fixture([[0., 0., 0.], [1., 0., 0.], [0.2, 0.2, 0.], [0., 1., 0.]]);
        // This ordering's 0-2 diagonal is valid; its rotated counterpart below
        // requires the alternative while leaving coordinates unchanged.
        assert_eq!(
            child_diagonal(&face, &recipes).unwrap(),
            QuadDiagonal::ZeroTwo
        );
        let (face, recipes) = fixture([[1., 0., 0.], [0.2, 0.2, 0.], [0., 1., 0.], [0., 0., 0.]]);
        assert_eq!(
            child_diagonal(&face, &recipes).unwrap(),
            QuadDiagonal::OneThree
        );
        let (face, recipes) = fixture([[0., 0., 0.], [1., 1., 0.], [0., 1., 0.], [1., 0., 0.]]);
        assert!(child_diagonal(&face, &recipes).is_err());
        let (face, recipes) = fixture([[0., 0., 0.], [1., 0., 0.], [2., 0., 0.], [3., 0., 0.]]);
        assert!(child_diagonal(&face, &recipes).is_err());
    }
}
