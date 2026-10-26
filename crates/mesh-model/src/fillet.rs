//! Complete orthogonal convex edge networks with shared cylindrical/spherical samples.
use super::*;
fn normal(m: &PolyMesh, f: &PolyFace) -> Result<[f64; 3], ModelError> {
    let t = face_triangles(m, f)?[0];
    let p = t.map(|i| m.vertices[&f.vertices[i]]);
    let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
    Ok(n.map(|v| v / dot(n, n).sqrt()))
}
#[derive(Clone)]
struct Corner {
    faces: Vec<FaceId>,
    normals: Vec<[f64; 3]>,
    center: [f64; 3],
}
fn position(c: &Corner, w: [u32; 3], radius: f32) -> [f64; 3] {
    let n = std::array::from_fn(|k| {
        (0..3)
            .map(|i| f64::from(w[i]) * c.normals[i][k])
            .sum::<f64>()
    });
    let len = dot(n, n).sqrt();
    std::array::from_fn(|k| c.center[k] + f64::from(radius) * n[k] / len)
}
#[allow(clippy::too_many_arguments)]
fn point(
    v: VertexId,
    w: [u32; 3],
    c: &Corner,
    radius: f32,
    out: &mut PolyMesh,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    cache: &mut BTreeMap<(VertexId, [u32; 3]), VertexId>,
) -> Result<VertexId, ModelError> {
    if let Some(&id) = cache.get(&(v, w)) {
        return Ok(id);
    }
    let p = position(c, w, radius);
    let q = p.map(|x| x as f32);
    if p.iter().zip(q).any(|(a, b)| {
        !b.is_finite()
            || a.abs() > f64::from(radius) * 1e8
            || (a - f64::from(b)).abs() > f64::from(radius) * 2e-6
    }) {
        return Err(unsupported(
            "fillet exceeds radius-relative f32 precision bound",
        ));
    }
    let id = add_vertex(out, q)?;
    recipes.insert(
        id,
        PositionRecipe {
            vertex: id,
            terms: vec![],
            matrix: IDENTITY,
            offset: q,
        },
    );
    cache.insert((v, w), id);
    Ok(id)
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply(
    source: &PolyMesh,
    out: &mut PolyMesh,
    edges: &[EdgeId],
    radius: f32,
    segments: u32,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
    trim_recipes: &mut BTreeMap<VertexId, PositionRecipe>,
) -> Result<BTreeMap<String, Vec<FaceId>>, ModelError> {
    if !(1..=8).contains(&segments) {
        return Err(unsupported(
            "connected fillet requires 1..8 samples per quarter arc",
        ));
    }
    let selected = edges.iter().copied().collect::<BTreeSet<_>>();
    if !radius.is_finite()
        || radius <= 0.
        || selected.is_empty()
        || selected.len() != edges.len()
        || selected.len() > 256
    {
        return Err(unsupported(
            "fillet requires positive finite radius and 1..256 unique connected edges",
        ));
    }
    let vertices = edges
        .iter()
        .map(|id| {
            source
                .edges
                .get(id)
                .ok_or_else(|| invalid("missing fillet edge"))
        })
        .collect::<Result<Vec<_>, _>>()?
        .iter()
        .flat_map(|e| e.vertices)
        .collect::<BTreeSet<_>>();
    let mut corners = BTreeMap::new();
    for &v in &vertices {
        let incident = source
            .edges
            .iter()
            .filter(|(_, e)| e.vertices.contains(&v))
            .map(|(&id, _)| id)
            .collect::<BTreeSet<_>>();
        if incident.len() != 3 || !incident.is_subset(&selected) {
            return Err(unsupported(
                "fillet requires a complete trivalent edge network; partial junctions are unsupported",
            ));
        }
        let faces = source
            .faces
            .iter()
            .filter(|(_, f)| f.vertices.contains(&v))
            .map(|(&id, _)| id)
            .collect::<Vec<_>>();
        if faces.len() != 3
            || faces.iter().any(|id| {
                let f = &source.faces[id];
                !f.hole_starts.is_empty() || f.quad_diagonal.is_some()
            })
        {
            return Err(unsupported(
                "fillet requires three ordinary unholed incident faces",
            ));
        }
        let normals = faces
            .iter()
            .map(|id| normal(source, &source.faces[id]))
            .collect::<Result<Vec<_>, _>>()?;
        if (0..3).any(|i| (i + 1..3).any(|j| dot(normals[i], normals[j]).abs() > 1e-7)) {
            return Err(unsupported(
                "connected fillet requires orthogonal supporting planes",
            ));
        }
        let center = std::array::from_fn(|k| {
            f64::from(source.vertices[&v][k])
                - f64::from(radius) * normals.iter().map(|n| n[k]).sum::<f64>()
        });
        corners.insert(
            v,
            Corner {
                faces,
                normals,
                center,
            },
        );
    }
    // Reuse the checked simultaneous trim topology and its UV interpolation.
    let trim = bevel::apply_network(source, out, edges, radius, false, recipes, provenance)?;
    trim_recipes.clone_from(recipes);
    retained_attributes(source, out, recipes, &trim.modified_faces)?;
    for id in trim.bevel_faces.iter().chain(&trim.corner_faces) {
        out.faces.remove(id);
        provenance.remove(id);
    }
    let mut cache = BTreeMap::new();
    for &fid in &trim.modified_faces {
        let sf = &source.faces[&fid];
        let ids = out.faces[&fid].vertices.clone();
        if ids.len() != sf.vertices.len() {
            return Err(unsupported("fillet trim changed face correspondence"));
        }
        for (&v, &id) in sf.vertices.iter().zip(&ids) {
            let c = &corners[&v];
            let mut w = [0; 3];
            w[c.faces.iter().position(|f| *f == fid).unwrap()] = segments;
            let p = position(c, w, radius);
            let q = p.map(|x| x as f32);
            if p.iter().zip(q).any(|(a, b)| {
                !b.is_finite()
                    || a.abs() > f64::from(radius) * 1e8
                    || (a - f64::from(b)).abs() > f64::from(radius) * 2e-6
            }) {
                return Err(unsupported(
                    "fillet tangent conversion exceeds radius-relative f32 precision bound",
                ));
            }
            recipes.insert(
                id,
                PositionRecipe {
                    vertex: id,
                    terms: vec![],
                    matrix: IDENTITY,
                    offset: q,
                },
            );
            cache.insert((v, w), id);
        }
    }
    let mut strips = vec![];
    for id in edges {
        let e = &source.edges[id];
        let faces = source
            .faces
            .iter()
            .filter(|(_, f)| {
                f.boundary_corner_pairs()
                    .unwrap()
                    .iter()
                    .any(|&(i, j)| key([f.vertices[i], f.vertices[j]]) == key(e.vertices))
            })
            .map(|(&id, _)| id)
            .collect::<Vec<_>>();
        let first = &source.faces[&faces[0]];
        let (i, j) = first
            .boundary_corner_pairs()?
            .into_iter()
            .find(|&(i, j)| key([first.vertices[i], first.vertices[j]]) == key(e.vertices))
            .unwrap();
        let (a, b) = (first.vertices[i], first.vertices[j]);
        let mut arcs = vec![];
        for v in [a, b] {
            let c = &corners[&v];
            let mut arc = vec![];
            for k in 0..=segments {
                let mut w = [0; 3];
                w[c.faces.iter().position(|f| *f == faces[0]).unwrap()] = segments - k;
                w[c.faces.iter().position(|f| *f == faces[1]).unwrap()] = k;
                arc.push(point(v, w, c, radius, out, recipes, &mut cache)?);
            }
            arcs.push(arc);
        }
        for k in 0..segments as usize {
            let id = add_face(
                out,
                vec![arcs[0][k], arcs[0][k + 1], arcs[1][k + 1], arcs[1][k]],
                vec![
                    [k as f32 / segments as f32, 0.],
                    [(k + 1) as f32 / segments as f32, 0.],
                    [(k + 1) as f32 / segments as f32, 1.],
                    [k as f32 / segments as f32, 1.],
                ],
                first.material,
            )?;
            out.faces.get_mut(&id).unwrap().shading = first.shading;
            generated_attributes(source, out, id, &faces, &[a, a, b, b])?;
            provenance.insert(id, faces.clone());
            strips.push(id);
        }
    }
    let mut patches = vec![];
    for (&v, c) in &corners {
        for i in 0..=segments {
            for j in 0..=segments - i {
                let w = [i, j, segments - i - j];
                point(v, w, c, radius, out, recipes, &mut cache)?;
            }
        }
        for i in 0..segments {
            for j in 0..segments - i {
                let mut triangles = vec![[
                    [i, j, segments - i - j],
                    [i + 1, j, segments - i - j - 1],
                    [i, j + 1, segments - i - j - 1],
                ]];
                if i + j + 1 < segments {
                    triangles.push([
                        [i + 1, j, segments - i - j - 1],
                        [i + 1, j + 1, segments - i - j - 2],
                        [i, j + 1, segments - i - j - 1],
                    ]);
                }
                for weights in triangles {
                    let mut ids = weights.map(|w| cache[&(v, w)]);
                    let p = weights.map(|w| position(c, w, radius));
                    let n = cross(
                        std::array::from_fn(|k| p[1][k] - p[0][k]),
                        std::array::from_fn(|k| p[2][k] - p[0][k]),
                    );
                    if dot(n, std::array::from_fn(|k| p[0][k] - c.center[k])) < 0. {
                        ids.swap(1, 2);
                    }
                    let fresh_chart = bevel::seam_neighborhood(source, edges)
                        || c.faces.iter().any(|f| {
                            source.game_attributes.uv1.contains_key(f)
                                || source.game_attributes.colors.contains_key(f)
                        });
                    let uv = ids
                        .iter()
                        .map(|id| {
                            if !fresh_chart {
                                let p = recipes[id].offset;
                                return [p[0], p[1]];
                            }
                            let w = weights.iter().find(|&&w| cache[&(v, w)] == *id).unwrap();
                            [w[0] as f32 / segments as f32, w[1] as f32 / segments as f32]
                        })
                        .collect();
                    let id = add_face(out, ids.to_vec(), uv, source.faces[&c.faces[0]].material)?;
                    generated_attributes(source, out, id, &c.faces, &[v; 3])?;
                    provenance.insert(id, c.faces.clone());
                    patches.push(id);
                }
            }
        }
    }
    prune(out);
    Ok(BTreeMap::from([
        ("fillet_faces".into(), strips),
        ("corner_faces".into(), patches),
        ("modified_faces".into(), trim.modified_faces),
    ]))
}

/// Partial orthogonal convex chains. Degree-one ends terminate in the existing
/// end plane; degree-two turns share a cylindrical miter, with no spherical patch.
#[allow(clippy::too_many_arguments)]
pub(crate) fn partial(
    source: &PolyMesh,
    out: &mut PolyMesh,
    edges: &[EdgeId],
    radius: f32,
    segments: u32,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
    trim_recipes: &mut BTreeMap<VertexId, PositionRecipe>,
) -> Result<BTreeMap<String, Vec<FaceId>>, ModelError> {
    if !(1..=16).contains(&segments) {
        return Err(invalid("partial fillet requires 1..16 segments"));
    }
    let mut sorted = edges.to_vec();
    sorted.sort();
    // The simultaneous chamfer planner checks connectedness, convexity, degree,
    // length bounds and orthogonal endpoint neighborhoods before mutation.
    let trim = bevel::apply_network(source, out, &sorted, radius, false, recipes, provenance)?;
    trim_recipes.clone_from(recipes);
    retained_attributes(source, out, recipes, &trim.modified_faces)?;
    let mut incident = BTreeMap::<VertexId, Vec<EdgeId>>::new();
    for &e in &sorted {
        for v in source.edges[&e].vertices {
            incident.entry(v).or_default().push(e);
        }
    }
    if incident.values().any(|es| es.len() > 2) {
        return Err(unsupported(
            "partial fillet requires an unbranched chain or cycle; use fillet_network for complete junctions",
        ));
    }
    if trim
        .modified_faces
        .iter()
        .any(|f| !source.faces[f].hole_starts.is_empty() || source.faces[f].quad_diagonal.is_some())
    {
        return Err(unsupported(
            "partial fillet neighborhoods require ordinary unholed faces",
        ));
    }
    // Evaluate trim recipes once; construction output will use audited constants.
    for (&v, r) in recipes.iter() {
        if let Some(p) = out.vertices.get_mut(&v) {
            *p = std::array::from_fn(|k| {
                r.offset[k]
                    + r.terms
                        .iter()
                        .map(|t| source.vertices[&t.source][k] * t.weight)
                        .sum::<f32>()
            });
        }
    }
    let mut arc_cache = BTreeMap::<VertexId, Vec<VertexId>>::new();
    let mut strips = vec![];
    let mut end_faces = BTreeSet::new();
    for (&edge, &trim_face) in sorted.iter().zip(&trim.bevel_faces) {
        let pair = source.edges[&edge].vertices;
        let parents = provenance[&trim_face].clone();
        let f = &source.faces[&parents[0]];
        let (i, j) = f
            .boundary_corner_pairs()?
            .into_iter()
            .find(|&(i, j)| key([f.vertices[i], f.vertices[j]]) == key(pair))
            .unwrap();
        let [a, b] = [f.vertices[i], f.vertices[j]];
        let q = out.faces[&trim_face].vertices.clone();
        let mut arcs = vec![];
        for (v, start, end) in [(a, q[0], q[1]), (b, q[3], q[2])] {
            if let Some(cached) = arc_cache.get(&v) {
                let mut arc = cached.clone();
                if arc[0] != start {
                    arc.reverse();
                }
                if arc[0] != start || *arc.last().unwrap() != end {
                    return Err(unsupported("partial fillet miter correspondence mismatch"));
                }
                arcs.push(arc);
                continue;
            }
            let n0 = normal(source, &source.faces[&parents[0]])?;
            let n1 = normal(source, &source.faces[&parents[1]])?;
            let all = source
                .faces
                .iter()
                .filter(|(_, f)| f.vertices.contains(&v))
                .map(|(&id, _)| id)
                .collect::<Vec<_>>();
            let (c, cosine, sine) = if incident[&v].len() == 1 {
                let c: [f64; 3] = std::array::from_fn(|k| {
                    f64::from(source.vertices[&v][k]) - f64::from(radius) * (n0[k] + n1[k])
                });
                (c, n0, n1)
            } else {
                let common = all
                    .iter()
                    .copied()
                    .find(|fid| {
                        incident[&v].iter().all(|e| {
                            let f = &source.faces[fid];
                            f.boundary_corner_pairs().unwrap().iter().any(|&(i, j)| {
                                key([f.vertices[i], f.vertices[j]]) == key(source.edges[e].vertices)
                            })
                        })
                    })
                    .ok_or_else(|| {
                        unsupported("partial fillet turn has no common supporting face")
                    })?;
                let normals = all
                    .iter()
                    .map(|f| normal(source, &source.faces[f]))
                    .collect::<Result<Vec<_>, _>>()?;
                let sum =
                    std::array::from_fn::<_, 3, _>(|k| normals.iter().map(|n| n[k]).sum::<f64>());
                let shared = normal(source, &source.faces[&common])?;
                let other = std::array::from_fn(|k| sum[k] - shared[k]);
                let c: [f64; 3] = std::array::from_fn(|k| {
                    f64::from(source.vertices[&v][k]) - f64::from(radius) * sum[k]
                });
                if parents[0] == common {
                    (c, shared, other)
                } else {
                    (c, other, shared)
                }
            };
            let mut arc = vec![];
            for k in 0..=segments {
                let angle = f64::from(k) / f64::from(segments) * std::f64::consts::FRAC_PI_2;
                let p = std::array::from_fn::<_, 3, _>(|i| {
                    c[i] + f64::from(radius) * (angle.cos() * cosine[i] + angle.sin() * sine[i])
                });
                let p32 = p.map(|x| x as f32);
                if p.iter().zip(p32).any(|(a, b)| {
                    !b.is_finite()
                        || a.abs() > f64::from(radius) * 1e8
                        || (a - f64::from(b)).abs() > f64::from(radius) * 2e-6
                }) {
                    return Err(unsupported(
                        "partial fillet exceeds radius-relative precision bound",
                    ));
                }
                let id = if k == 0 {
                    start
                } else if k == segments {
                    end
                } else {
                    add_vertex(out, p32)?
                };
                out.vertices.insert(id, p32);
                recipes.insert(
                    id,
                    PositionRecipe {
                        vertex: id,
                        terms: vec![],
                        matrix: IDENTITY,
                        offset: p32,
                    },
                );
                arc.push(id);
            }
            if incident[&v].len() == 1 {
                let end_face = *all.iter().find(|f| !parents.contains(f)).unwrap();
                let ef = out.faces.get_mut(&end_face).unwrap();
                let mut vertices = vec![];
                let mut uvs = vec![];
                let old_uv1 = out.game_attributes.uv1.get(&end_face).cloned();
                let old_colors = out.game_attributes.colors.get(&end_face).cloned();
                let mut uv1 = vec![];
                let mut colors = vec![];
                for i in 0..ef.vertices.len() {
                    let j = (i + 1) % ef.vertices.len();
                    vertices.push(ef.vertices[i]);
                    uvs.push(ef.corner_uvs[i]);
                    if let Some(values) = &old_uv1 {
                        uv1.push(values[i]);
                    }
                    if let Some(values) = &old_colors {
                        colors.push(values[i]);
                    }
                    if key([ef.vertices[i], ef.vertices[j]]) == key([start, end]) {
                        let mut order = arc.clone();
                        if order[0] != ef.vertices[i] {
                            order.reverse();
                        }
                        for &id in order.iter().take(order.len() - 1).skip(1) {
                            vertices.push(id);
                            // Barycentric UV interpolation in the original end face.
                            let sf = &source.faces[&end_face];
                            let corner = sf.vertices.iter().position(|&w| w == v).unwrap();
                            let prev = (corner + sf.vertices.len() - 1) % sf.vertices.len();
                            let next = (corner + 1) % sf.vertices.len();
                            let d0 = sub(source.vertices[&sf.vertices[prev]], source.vertices[&v]);
                            let d1 = sub(source.vertices[&sf.vertices[next]], source.vertices[&v]);
                            let d = sub(out.vertices[&id], source.vertices[&v]);
                            let t0 = dot(d, d0) / dot(d0, d0);
                            let t1 = dot(d, d1) / dot(d1, d1);
                            let uv = std::array::from_fn(|a| {
                                (f64::from(sf.corner_uvs[corner][a]) * (1. - t0 - t1)
                                    + f64::from(sf.corner_uvs[prev][a]) * t0
                                    + f64::from(sf.corner_uvs[next][a]) * t1)
                                    as f32
                            });
                            uvs.push(uv);
                            let weights = [
                                (corner, (1. - t0 - t1) as f32),
                                (prev, t0 as f32),
                                (next, t1 as f32),
                            ];
                            if let Some(values) = source.game_attributes.uv1.get(&end_face) {
                                uv1.push(attribute_transfer::weighted(values, &weights));
                            }
                            if let Some(values) = source.game_attributes.colors.get(&end_face) {
                                colors.push(attribute_transfer::weighted(values, &weights));
                            }
                        }
                    }
                }
                ef.vertices = vertices;
                ef.corner_uvs = uvs;
                if old_uv1.is_some() {
                    out.game_attributes.uv1.insert(end_face, uv1);
                }
                if old_colors.is_some() {
                    out.game_attributes.colors.insert(end_face, colors);
                }
                end_faces.insert(end_face);
            }
            arc_cache.insert(v, arc.clone());
            arcs.push(arc);
        }
        out.faces.remove(&trim_face);
        provenance.remove(&trim_face);
        for k in 0..segments as usize {
            let id = add_face(
                out,
                vec![arcs[0][k], arcs[0][k + 1], arcs[1][k + 1], arcs[1][k]],
                vec![
                    [k as f32 / segments as f32, 0.],
                    [(k + 1) as f32 / segments as f32, 0.],
                    [(k + 1) as f32 / segments as f32, 1.],
                    [k as f32 / segments as f32, 1.],
                ],
                f.material,
            )?;
            out.faces.get_mut(&id).unwrap().shading = f.shading;
            generated_attributes(source, out, id, &parents, &[a, a, b, b])?;
            provenance.insert(id, parents.clone());
            strips.push(id);
        }
    }
    prune(out);
    Ok(BTreeMap::from([
        ("fillet_faces".into(), strips),
        ("modified_faces".into(), trim.modified_faces),
        ("end_faces".into(), end_faces.into_iter().collect()),
    ]))
}

// Keep face-varying stencils separate from the rounded position recipes, which
// deliberately become audited constants during circular construction.
fn retained_attributes(
    source: &PolyMesh,
    out: &mut PolyMesh,
    recipes: &BTreeMap<VertexId, PositionRecipe>,
    faces: &[FaceId],
) -> Result<(), ModelError> {
    for &id in faces {
        let sf = &source.faces[&id];
        let weights = out.faces[&id]
            .vertices
            .iter()
            .map(|v| {
                if let Some(i) = sf.vertices.iter().position(|x| x == v) {
                    return Ok(vec![(i, 1.)]);
                }
                let r = recipes
                    .get(v)
                    .ok_or_else(|| unsupported("missing fillet attribute stencil"))?;
                let w = r
                    .terms
                    .iter()
                    .filter(|t| t.weight != 0.)
                    .map(|t| {
                        sf.vertices
                            .iter()
                            .position(|v| *v == t.source)
                            .map(|i| (i, t.weight))
                            .ok_or_else(|| {
                                unsupported("fillet retained stencil crosses source chart")
                            })
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                if w.is_empty()
                    || w.iter().any(|(_, w)| !w.is_finite() || *w < 0.)
                    || (w.iter().map(|(_, w)| w).sum::<f32>() - 1.).abs() > 1e-5
                {
                    return Err(unsupported(
                        "fillet requires convex retained attribute stencils",
                    ));
                }
                Ok(w)
            })
            .collect::<Result<Vec<_>, ModelError>>()?;
        attribute_transfer::corners(source, out, id, id, &weights);
    }
    Ok(())
}

// Each rounded patch owns its chart. Color ownership is the lowest-ID parent;
// original edge endpoint colors extend across the circular profile. This does
// not extrapolate colors with constant or nonlinear geometry recipes.
fn generated_attributes(
    source: &PolyMesh,
    out: &mut PolyMesh,
    id: FaceId,
    parents: &[FaceId],
    anchors: &[VertexId],
) -> Result<(), ModelError> {
    let uv1 = parents
        .iter()
        .filter(|p| source.game_attributes.uv1.contains_key(p))
        .count();
    let colors = parents
        .iter()
        .filter(|p| source.game_attributes.colors.contains_key(p))
        .count();
    if (uv1 != 0 && uv1 != parents.len()) || (colors != 0 && colors != parents.len()) {
        return Err(unsupported(
            "fillet generated patches require all-or-none UV1/colors on incident parents",
        ));
    }
    if uv1 != 0 {
        out.game_attributes
            .uv1
            .insert(id, out.faces[&id].corner_uvs.clone());
    }
    if colors != 0 {
        let parent = parents.iter().min().unwrap();
        let face = &source.faces[parent];
        let values = anchors
            .iter()
            .map(|v| {
                face.vertices
                    .iter()
                    .position(|x| x == v)
                    .map(|i| source.game_attributes.colors[parent][i])
                    .ok_or_else(|| unsupported("fillet color anchor leaves owning chart"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        out.game_attributes.colors.insert(id, values);
    }
    Ok(())
}

/// Fresh charts meet at explicit seams, including cylinder/sphere interfaces.
/// Retained authored seams use the preserved trim stencils, independently of
/// circular constant position recipes.
pub(crate) fn transfer_seams(
    source: &PolyMesh,
    out: &mut PolyMesh,
    provenance: &BTreeMap<FaceId, Vec<FaceId>>,
    trim_recipes: &BTreeMap<VertexId, PositionRecipe>,
    selected: &[EdgeId],
) {
    let mut charts = BTreeMap::<[VertexId; 2], Vec<Vec<FaceId>>>::new();
    for (&id, face) in &out.faces {
        let chart = provenance.get(&id).cloned().unwrap_or_else(|| vec![id]);
        for (i, j) in face.boundary_corner_pairs().expect("validated fillet face") {
            charts
                .entry(key([face.vertices[i], face.vertices[j]]))
                .or_default()
                .push(chart.clone());
        }
    }
    let seam_domain = bevel::seam_neighborhood(source, selected);
    for edge in out.edges.values_mut() {
        let incident = &charts[&key(edge.vertices)];
        let fresh_chart = incident.iter().filter(|p| p.len() > 1).any(|parents| {
            seam_domain
                || parents.iter().any(|p| {
                    source.game_attributes.uv1.contains_key(p)
                        || source.game_attributes.colors.contains_key(p)
                })
        });
        if fresh_chart && incident.windows(2).any(|p| p[0] != p[1]) {
            edge.seam = true;
        }
        for old in source.edges.values().filter(|e| e.seam) {
            let on = edge.vertices.iter().all(|v| {
                if old.vertices.contains(v) {
                    return true;
                }
                trim_recipes.get(v).is_some_and(|r| {
                    r.matrix == IDENTITY
                        && r.offset == [0.; 3]
                        && !r.terms.is_empty()
                        && r.terms
                            .iter()
                            .filter(|t| t.weight != 0.)
                            .all(|t| old.vertices.contains(&t.source))
                })
            });
            if on {
                edge.seam = true;
            }
        }
    }
}
