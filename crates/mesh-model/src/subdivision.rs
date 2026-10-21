//! One Catmull–Clark pass over complete components, with binary hard creases.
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
    for (k, &base) in anchor.iter().enumerate() {
        let expected = f64::from(base)
            + weights
                .iter()
                .map(|(v, w)| w * (f64::from(source.vertices[v][k]) - f64::from(base)))
                .sum::<f64>();
        let mut actual = 0f32;
        for (v, w) in weights.iter().filter(|(_, w)| w.abs() > 1e-14) {
            actual += source.vertices[v][k] * (*w as f32);
        }
        if !actual.is_finite() || (f64::from(actual) - expected).abs() > tolerance {
            return Err(unsupported(
                "subdivision stencil exceeds source-edge-relative f32 error bound 1e-5",
            ));
        }
    }
    Ok(PositionRecipe {
        vertex: id,
        terms: weights
            .iter()
            .filter(|(_, w)| w.abs() > 1e-14)
            .map(|(&source, &weight)| PositionTerm {
                source,
                weight: weight as f32,
            })
            .collect(),
        matrix: IDENTITY,
        offset: [0.; 3],
    })
}
pub(crate) fn apply(
    source: &PolyMesh,
    out: &mut PolyMesh,
    faces: &[FaceId],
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
    let mut attributes = BTreeMap::new();
    for (&pair, adjacent) in &incidence {
        let e = edge_lookup[&pair];
        if e.crease != 0. && e.crease != 1. {
            return Err(unsupported(
                "subdivision supports binary crease values 0 or 1 only",
            ));
        }
        let hard = adjacent.len() == 1 || e.crease == 1.;
        for v in pair {
            vertex_edges.entry(v).or_default().push(pair);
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
        let id = add_vertex(out, [0.; 3])?;
        recipes.insert(id, recipe(source, tolerance, id, &weights)?);
        edge_points.insert(pair, id);
        for v in pair {
            attributes.insert(key([v, id]), (e.seam, e.crease));
        }
    }
    for &v in &vertices {
        let hard = hard_neighbors.get(&v).map_or(&[][..], |v| v.as_slice());
        let weights = if hard.len() >= 3 {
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
            // A single sharp edge is the standard Catmull–Clark dart: smooth vertex mask.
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
            w
        };
        recipes.insert(v, recipe(source, tolerance, v, &weights)?);
    }
    let mut generated = vec![];
    for &fid in &selected {
        let f = &source.faces[&fid];
        let n = f.vertices.len();
        let center = f.corner_uvs.iter().fold([0.; 2], |mut a, b| {
            for k in 0..2 {
                a[k] += b[k] / n as f32;
            }
            a
        });
        for i in 0..n {
            let previous = (i + n - 1) % n;
            let next = (i + 1) % n;
            let midpoint = |a: usize, b: usize| {
                std::array::from_fn(|k| (f.corner_uvs[a][k] + f.corner_uvs[b][k]) * 0.5)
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
            face.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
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
