//! Simultaneous uniform chamfers of connected convex orthogonal edge networks.
//! Original face corners are solved once; shared miters are never sequential edits.
use super::*;
pub(crate) struct BevelOutput {
    pub bevel_face: FaceId,
    pub modified_faces: Vec<FaceId>,
}
pub(crate) struct NetworkOutput {
    pub bevel_faces: Vec<FaceId>,
    pub corner_faces: Vec<FaceId>,
    pub modified_faces: Vec<FaceId>,
}
fn normal(source: &PolyMesh, f: &PolyFace) -> [f64; 3] {
    let outer_end = f
        .hole_starts
        .first()
        .map_or(f.vertices.len(), |n| *n as usize);
    let outer = &f.vertices[..outer_end];
    let origin = source.vertices[&outer[0]];
    let mut n = [0.; 3];
    for pair in outer[1..].windows(2) {
        let c = cross(
            sub(source.vertices[&pair[0]], origin),
            sub(source.vertices[&pair[1]], origin),
        );
        for k in 0..3 {
            n[k] += c[k];
        }
    }
    let length = dot(n, n).sqrt();
    n.map(|x| x / length)
}
// Only called after plan() validates the source, including boundary metadata.
fn corner_pairs(f: &PolyFace) -> Vec<(usize, usize)> {
    f.ring_ranges()
        .expect("validated source boundaries")
        .into_iter()
        .flat_map(|r| {
            let start = r.start;
            let len = r.len();
            r.map(move |i| (i, start + (i - start + 1) % len))
        })
        .collect()
}

pub(crate) fn seam_neighborhood(source: &PolyMesh, ids: &[EdgeId]) -> bool {
    let endpoints = ids
        .iter()
        .filter_map(|id| source.edges.get(id))
        .flat_map(|e| e.vertices)
        .collect::<BTreeSet<_>>();
    source
        .edges
        .values()
        .any(|e| e.seam && e.vertices.iter().any(|v| endpoints.contains(v)))
}

/// Restore authored seams on shortened source edges after edge reconstruction.
/// A descendant lies on a source edge only when both endpoint stencils are
/// confined to that edge; unrelated corner miters must never inherit its flag.
/// Generated patches own separate charts when a seam touches the edited
/// neighborhood, so every edge of those patches is explicitly a chart boundary.
pub(crate) fn transfer_seams(
    source: &PolyMesh,
    out: &mut PolyMesh,
    recipes: &BTreeMap<VertexId, PositionRecipe>,
    provenance: &BTreeMap<FaceId, Vec<FaceId>>,
) {
    let generated = provenance
        .iter()
        .filter(|(id, parents)| !source.faces.contains_key(id) && parents.len() > 1)
        .map(|(&id, _)| id)
        .collect::<BTreeSet<_>>();
    let affected = source
        .vertices
        .keys()
        .filter(|id| !out.vertices.contains_key(id))
        .copied()
        .collect::<BTreeSet<_>>();
    let seam_neighborhood = source
        .edges
        .values()
        .any(|e| e.seam && e.vertices.iter().any(|v| affected.contains(v)));
    let patch_edges = if seam_neighborhood {
        generated
            .iter()
            .flat_map(|id| {
                let face = &out.faces[id];
                corner_pairs(face)
                    .into_iter()
                    .map(|(i, j)| key([face.vertices[i], face.vertices[j]]))
                    .collect::<Vec<_>>()
            })
            .collect::<BTreeSet<_>>()
    } else {
        BTreeSet::new()
    };
    let on_edge = |v: VertexId, pair: [VertexId; 2]| {
        if pair.contains(&v) {
            return true;
        }
        recipes.get(&v).is_some_and(|r| {
            r.matrix == IDENTITY
                && r.offset == [0.; 3]
                && !r.terms.is_empty()
                && r.terms
                    .iter()
                    .all(|term| term.weight == 0. || pair.contains(&term.source))
        })
    };
    for edge in out.edges.values_mut() {
        if patch_edges.contains(&key(edge.vertices))
            || source
                .edges
                .values()
                .any(|old| old.seam && edge.vertices.iter().all(|&v| on_edge(v, old.vertices)))
        {
            edge.seam = true;
        }
    }
}
/// Preserve authored crease values only on exact source-edge descendants.
/// Selected source edges are consumed by rounding. The caller supplies trim
/// recipes even when a later rounded patch replaces position recipes with
/// constants, so metadata never depends on proximity or final coordinates.
pub(crate) fn transfer_creases(
    source: &PolyMesh,
    out: &mut PolyMesh,
    trim_recipes: &BTreeMap<VertexId, PositionRecipe>,
    selected: &[EdgeId],
) {
    for old in source
        .edges
        .iter()
        .filter(|(id, edge)| edge.crease != 0. && !selected.contains(id))
        .map(|(_, edge)| edge)
    {
        for edge in out.edges.values_mut() {
            if edge.vertices.iter().all(|v| {
                old.vertices.contains(v)
                    || trim_recipes.get(v).is_some_and(|recipe| {
                        recipe.matrix == IDENTITY
                            && recipe.offset == [0.; 3]
                            && !recipe.terms.is_empty()
                            && recipe.terms.iter().all(|term| {
                                term.weight == 0. || old.vertices.contains(&term.source)
                            })
                    })
            }) {
                edge.crease = old.crease;
            }
        }
    }
}

pub(crate) fn apply(
    source: &PolyMesh,
    out: &mut PolyMesh,
    id: EdgeId,
    width: f32,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<BevelOutput, ModelError> {
    let network = apply_network(source, out, &[id], width, false, recipes, provenance)?;
    Ok(BevelOutput {
        bevel_face: network.bevel_faces[0],
        modified_faces: network.modified_faces,
    })
}
struct EdgePatch {
    first: FaceId,
    second: FaceId,
    a: VertexId,
    b: VertexId,
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_network(
    source: &PolyMesh,
    out: &mut PolyMesh,
    ids: &[EdgeId],
    width: f32,
    general: bool,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<NetworkOutput, ModelError> {
    if !width.is_finite() || width <= 0. {
        return Err(invalid("bevel width must be finite and positive"));
    }
    if general
        && source
            .vertices
            .values()
            .flatten()
            .any(|v| f64::from(v.abs()) > f64::from(width) * 1e8)
    {
        return Err(unsupported(
            "chamfer network exceeds width-relative coordinate audit range 1e8",
        ));
    }
    let selected = ids.iter().copied().collect::<BTreeSet<_>>();
    if selected.is_empty() || selected.len() != ids.len() || selected.len() > 256 {
        return Err(unsupported("bevel requires 1..256 unique connected edges"));
    }
    let mut edge_faces: std::collections::HashMap<[VertexId; 2], Vec<(FaceId, &PolyFace)>> =
        std::collections::HashMap::with_capacity(source.edges.len());
    let mut vertex_faces: std::collections::HashMap<VertexId, Vec<(FaceId, &PolyFace)>> =
        std::collections::HashMap::with_capacity(source.vertices.len());
    for (&fid, f) in &source.faces {
        for &v in &f.vertices {
            vertex_faces.entry(v).or_default().push((fid, f));
        }
        for (a, b) in corner_pairs(f) {
            edge_faces
                .entry(key([f.vertices[a], f.vertices[b]]))
                .or_default()
                .push((fid, f));
        }
    }
    let mut vertex_edges: std::collections::HashMap<VertexId, Vec<&PolyEdge>> =
        std::collections::HashMap::with_capacity(source.vertices.len());
    for e in source.edges.values() {
        for v in e.vertices {
            vertex_edges.entry(v).or_default().push(e);
        }
    }
    let mut selected_pairs = BTreeSet::new();
    let mut affected = BTreeSet::new();
    let mut patches = vec![];
    for &id in &selected {
        let e = source
            .edges
            .get(&id)
            .ok_or_else(|| invalid("missing bevel edge"))?;
        let pair_key = key(e.vertices);
        selected_pairs.insert(pair_key);
        affected.extend(e.vertices);
        let adjacent = edge_faces.get(&pair_key).map_or(&[][..], Vec::as_slice);
        if adjacent.len() != 2 {
            return Err(unsupported("bevel requires interior edges"));
        }
        let (first_id, first) = adjacent[0];
        let (second_id, second) = adjacent[1];
        let (k, next) = corner_pairs(first)
            .into_iter()
            .find(|&(a, b)| key([first.vertices[a], first.vertices[b]]) == pair_key)
            .unwrap();
        let a = first.vertices[k];
        let b = first.vertices[next];
        let n1 = normal(source, first);
        let n2 = normal(source, second);
        if !general && dot(n1, n2).abs() > 1e-5 {
            return Err(unsupported(
                "bevel requires orthogonal adjacent face planes",
            ));
        }
        let origin = source.vertices[&a];
        let scale = dot(
            sub(source.vertices[&b], origin),
            sub(source.vertices[&b], origin),
        )
        .sqrt()
        .max(1e-20);
        for (f, n) in [(first, n2), (second, n1)] {
            let distances = f
                .vertices
                .iter()
                .filter(|v| **v != a && **v != b)
                .map(|v| dot(sub(source.vertices[v], origin), n))
                .collect::<Vec<_>>();
            if distances.iter().any(|&d| d > scale * 1e-7)
                || !distances.iter().any(|&d| d < -scale * 1e-7)
            {
                return Err(unsupported("bevel requires convex surface edges"));
            }
        }
        patches.push(EdgePatch {
            first: first_id,
            second: second_id,
            a,
            b,
        });
    }
    let mut reached = BTreeSet::from([*affected.first().unwrap()]);
    loop {
        let old = reached.len();
        for e in &selected_pairs {
            if e.iter().any(|v| reached.contains(v)) {
                reached.extend(e);
            }
        }
        if old == reached.len() {
            break;
        }
    }
    if reached != affected {
        return Err(unsupported("bevel edge selection must be connected"));
    }
    let mut fractions = BTreeMap::new();
    let mut degree = BTreeMap::new();
    for &v in &affected {
        let edges = vertex_edges.get(&v).map_or(&[][..], Vec::as_slice);
        let face_count = vertex_faces.get(&v).map_or(0, Vec::len);
        if edges.len() != 3 || face_count != 3 {
            return Err(unsupported(
                "bevel endpoints must have exactly three incident edges and faces",
            ));
        }
        let selected_degree = edges
            .iter()
            .filter(|e| selected_pairs.contains(&key(e.vertices)))
            .count();
        // A two-edge corner has no unambiguous crease continuation through
        // its miter. Isolated ends retain shortened adjacent source edges;
        // fully selected corners consume every authored incident crease.
        if selected_degree == 2 && edges.iter().any(|e| e.crease != 0.) {
            return Err(unsupported(
                "bevel two-edge junction contains protected crease edges",
            ));
        }
        let mut directions = vec![];
        let mut count = 0;
        for e in edges {
            let other = *e.vertices.iter().find(|&&w| w != v).unwrap();
            let d = sub(source.vertices[&other], source.vertices[&v]);
            let length = dot(d, d).sqrt();
            directions.push(d.map(|x| x / length));
            let selected_direction = selected_pairs.contains(&key(e.vertices));
            if selected_direction {
                count += 1;
            }
            // Preserve the isolated-edge contract: its own length is not an
            // inward offset direction. Connected networks retain the stronger
            // all-incident-length bound to keep opposing miters separated.
            if selected.len() == 1 && selected_direction {
                continue;
            }
            if f64::from(width) >= length * 0.5 {
                return Err(unsupported(
                    "bevel width must be less than half every incident edge length",
                ));
            }
            let t = (f64::from(width) / length) as f32;
            if !t.is_finite() || t <= 0. || t >= 0.5 {
                return Err(unsupported("bevel width cannot be represented safely"));
            }
            fractions.insert((v, other), t);
        }
        for i in 0..3 {
            for j in i + 1..3 {
                if general && dot(directions[i], directions[j]).abs() > 0.98 {
                    return Err(unsupported(
                        "chamfer network corner angle is too shallow or sharp",
                    ));
                }
                if !general && dot(directions[i], directions[j]).abs() > 1e-5 {
                    return Err(unsupported(
                        "bevel requires pairwise orthogonal incident edge directions at both endpoints",
                    ));
                }
            }
        }
        degree.insert(v, count);
    }
    // A key is an original corner plus the inward incident directions used by
    // its offset. Cache once across all faces so degree-two/three miters share IDs.
    let mut cache: BTreeMap<(VertexId, Vec<VertexId>), VertexId> = BTreeMap::new();
    let mut face_points: BTreeMap<(FaceId, VertexId), Vec<VertexId>> = BTreeMap::new();
    let mut modified = vec![];
    for (&fid, f) in &source.faces {
        if !f.vertices.iter().any(|v| affected.contains(v)) {
            continue;
        }
        if general && (f.quad_diagonal.is_some() || !f.hole_starts.is_empty()) {
            return Err(unsupported(
                "chamfer network requires ordinary faces without holes",
            ));
        }
        let mut vertices = vec![];
        let mut uvs = vec![];
        let mut hole_starts = vec![];
        for (ring_index, range) in f.ring_ranges()?.into_iter().enumerate() {
            if ring_index > 0 {
                hole_starts.push(vertices.len() as u32);
            }
            for i in range.clone() {
                let v = f.vertices[i];
                if !affected.contains(&v) {
                    vertices.push(v);
                    uvs.push(f.corner_uvs[i]);
                    continue;
                }
                let prev = range.start + (i - range.start + range.len() - 1) % range.len();
                let next = range.start + (i - range.start + 1) % range.len();
                let p = f.vertices[prev];
                let n = f.vertices[next];
                let sp = selected_pairs.contains(&key([v, p]));
                let sn = selected_pairs.contains(&key([v, n]));
                let offsets = match (sp, sn) {
                    (true, true) => vec![vec![p, n]],
                    (true, false) => vec![vec![n]],
                    (false, true) => vec![vec![p]],
                    (false, false) => vec![vec![p], vec![n]],
                };
                let mut points = vec![];
                for mut neighbors in offsets {
                    neighbors.sort();
                    let cache_key = (v, neighbors.clone());
                    let terms = neighbors
                        .iter()
                        .map(|&w| (w, fractions[&(v, w)]))
                        .collect::<Vec<_>>();
                    let total = terms.iter().fold(0f32, |sum, (_, t)| sum + *t);
                    let new = if let Some(&id) = cache.get(&cache_key) {
                        id
                    } else {
                        let id = add_vertex(out, [0.; 3])?;
                        let mut inputs = vec![PositionTerm {
                            source: v,
                            weight: 1. - total,
                        }];
                        inputs.extend(
                            terms
                                .iter()
                                .map(|&(source, weight)| PositionTerm { source, weight }),
                        );
                        if general {
                            for k in 0..3 {
                                let actual = inputs.iter().fold(0f32, |v, t| {
                                    v + source.vertices[&t.source][k] * t.weight
                                });
                                let expected = f64::from(source.vertices[&v][k])
                                    + neighbors
                                        .iter()
                                        .map(|w| {
                                            let delta =
                                                sub(source.vertices[w], source.vertices[&v]);
                                            f64::from(width) * delta[k] / dot(delta, delta).sqrt()
                                        })
                                        .sum::<f64>();
                                if !actual.is_finite()
                                    || (f64::from(actual) - expected).abs()
                                        > f64::from(width) * 2e-6
                                {
                                    return Err(unsupported(
                                        "chamfer network exceeds width-relative f32 position error bound",
                                    ));
                                }
                            }
                        }
                        recipes.insert(
                            id,
                            PositionRecipe {
                                vertex: id,
                                terms: inputs,
                                matrix: IDENTITY,
                                offset: [0.; 3],
                            },
                        );
                        cache.insert(cache_key, id);
                        id
                    };
                    let mut uv = f.corner_uvs[i].map(|x| x * (1. - total));
                    for (w, t) in terms {
                        let corner = f
                            .vertices
                            .iter()
                            .position(|&id| id == w)
                            .ok_or_else(|| unsupported("nonincident bevel corner direction"))?;
                        for (k, value) in uv.iter_mut().enumerate() {
                            *value += f.corner_uvs[corner][k] * t;
                        }
                    }
                    vertices.push(new);
                    uvs.push(uv);
                    points.push(new);
                }
                face_points.insert((fid, v), points);
            }
        }
        out.faces.insert(
            fid,
            PolyFace {
                quad_diagonal: None,
                shading: f.shading,
                vertices,
                corner_uvs: uvs,
                hole_starts,
                hole_names: f.hole_names.clone(),
                material: f.material,
            },
        );
        provenance.insert(fid, vec![fid]);
        modified.push(fid);
    }
    let mut bevel_faces = vec![];
    for patch in patches {
        let at = |face, vertex| -> Result<VertexId, ModelError> {
            let points = &face_points[&(face, vertex)];
            if points.len() != 1 {
                return Err(unsupported("ambiguous bevel endpoint miter"));
            }
            Ok(points[0])
        };
        let a1 = at(patch.first, patch.a)?;
        let a2 = at(patch.second, patch.a)?;
        let b1 = at(patch.first, patch.b)?;
        let b2 = at(patch.second, patch.b)?;
        let id = add_face(
            out,
            vec![a1, a2, b2, b1],
            vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
            source.faces[&patch.first].material,
        )?;
        if general {
            out.faces.get_mut(&id).unwrap().quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        }
        out.faces.get_mut(&id).unwrap().shading = source.faces[&patch.first].shading;
        provenance.insert(id, vec![patch.first, patch.second]);
        bevel_faces.push(id);
    }
    let mut corner_faces = vec![];
    for (&v, &count) in &degree {
        if count == 3 {
            let incident = vertex_faces.get(&v).map_or(&[][..], Vec::as_slice);
            let mut points = incident
                .iter()
                .map(|&(face, _)| face_points[&(face, v)][0])
                .collect::<Vec<_>>();
            let position = |id: VertexId| {
                let r = &recipes[&id];
                let mut p = [0f32; 3];
                for term in &r.terms {
                    for (k, value) in p.iter_mut().enumerate() {
                        *value += source.vertices[&term.source][k] * term.weight;
                    }
                }
                p
            };
            let p = points.iter().map(|&id| position(id)).collect::<Vec<_>>();
            let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
            let mut outward = [0.; 3];
            for &(_, face) in incident {
                let n = normal(source, face);
                for k in 0..3 {
                    outward[k] += n[k];
                }
            }
            if dot(n, outward) < 0. {
                points.swap(1, 2);
            }
            let id = add_face(
                out,
                points,
                vec![[0., 0.], [1., 0.], [0., 1.]],
                incident[0].1.material,
            )?;
            provenance.insert(id, incident.iter().map(|&(face, _)| face).collect());
            corner_faces.push(id);
        }
    }
    for v in affected {
        out.vertices.remove(&v);
    }
    Ok(NetworkOutput {
        bevel_faces,
        corner_faces,
        modified_faces: modified,
    })
}
