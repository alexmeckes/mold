//! Selective shape-preserving subdivision of ordinary polygons and explicit quad surfaces.
use super::*;

type Weights = Vec<(usize, f64)>;

/// `segments` is the number of equal intervals on every selected face edge.
/// Ordinary convex planar quads receive bilinear grids; triangles receive
/// barycentric grids. Incident unselected ordinary rings receive shared edge
/// samples. This historical entry rejects affected explicit-diagonal quads.
pub(crate) fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    segments: u32,
) -> Result<OperationPlan, ModelError> {
    build_with_edge_samples(source, faces, segments).map(|(plan, _)| plan)
}

/// Opt-in physical-triangle refinement for declared quad surfaces. Selected
/// explicit quads refine both physical triangles; affected explicit neighbors
/// receive centroid fans within those triangles. All fields are barycentric.
/// Keeping this entry separate preserves the original replay semantics.
pub(crate) fn build_surface(
    source: &PolyMesh,
    faces: &[FaceId],
    segments: u32,
) -> Result<OperationPlan, ModelError> {
    build_impl(source, faces, segments, true).map(|(plan, _)| plan)
}

pub(crate) type EdgeSamples = BTreeMap<[VertexId; 2], Vec<VertexId>>;
type SampledPlan = (OperationPlan, EdgeSamples);

/// Private ancestry for consumers that need exact original-edge descendants.
/// Chains are in sorted endpoint order; public subdivision roles stay unchanged.
pub(crate) fn build_with_edge_samples(
    source: &PolyMesh,
    faces: &[FaceId],
    segments: u32,
) -> Result<SampledPlan, ModelError> {
    build_impl(source, faces, segments, false)
}

fn build_impl(
    source: &PolyMesh,
    faces: &[FaceId],
    segments: u32,
    physical_quads: bool,
) -> Result<SampledPlan, ModelError> {
    if faces.is_empty() || faces.len() > 256 || !(2..=32).contains(&segments) {
        return Err(unsupported(
            "subdivide_faces needs 1..256 faces and 2..32 edge intervals",
        ));
    }
    if source.faces.len() > 4096 || source.vertices.len() > 16384 || source.edges.len() > 32768 {
        return Err(unsupported(
            "subdivide_faces source exceeds 4096 faces, 16384 vertices or 32768 edges",
        ));
    }
    let selected = select_faces(source, faces)?;
    let n = segments as usize;
    let mut split = BTreeSet::new();
    let mut interiors = 0usize;
    let mut output_faces = source.faces.len() - selected.len();
    let mut output_triangles = 0usize;
    let mut source_triangles = 0usize;
    // Bound every derived allocation and triangulation before geometric validation.
    for (&id, face) in &source.faces {
        let rings = face.ring_ranges()?;
        source_triangles += face.vertices.len() + 2 * face.hole_starts.len() - 2;
        if selected.contains(&id) {
            if !physical_quads
                && (!face.hole_starts.is_empty()
                    || !matches!(face.vertices.len(), 3 | 4)
                    || face.quad_diagonal.is_some())
            {
                return Err(unsupported(
                    "subdivide_faces selected faces must be ordinary planar triangles or convex quads without holes or explicit diagonals",
                ));
            }
            if !face.hole_starts.is_empty() || !matches!(face.vertices.len(), 3 | 4) {
                return Err(unsupported(
                    "subdivide_faces selected faces must be triangles or quads without holes; warped quads need explicit diagonals",
                ));
            }
            for (i, j) in face.boundary_corner_pairs()? {
                split.insert(key([face.vertices[i], face.vertices[j]]));
            }
            interiors += if face.vertices.len() == 4 {
                (n - 1) * (n - 1)
            } else {
                (n - 1) * (n - 2) / 2
            };
            output_faces += n * n * if face.quad_diagonal.is_some() { 2 } else { 1 };
            output_triangles += n * n * (face.vertices.len() - 2);
        } else {
            output_triangles +=
                rings.iter().map(|r| r.len()).sum::<usize>() + 2 * face.hole_starts.len() - 2;
        }
    }
    for (&id, face) in &source.faces {
        if selected.contains(&id) {
            continue;
        }
        let mut affected = false;
        for ring in face.ring_ranges()? {
            let cuts = ring
                .clone()
                .filter(|&i| {
                    let j = if i + 1 == ring.end { ring.start } else { i + 1 };
                    split.contains(&key([face.vertices[i], face.vertices[j]]))
                })
                .count();
            if (!physical_quads || face.quad_diagonal.is_none()) && ring.len() + cuts * (n - 1) > 64
            {
                return Err(unsupported(
                    "subdivide_faces conformed neighbor exceeds 64 corners per ring",
                ));
            }
            output_triangles += cuts * (n - 1);
            affected |= cuts != 0;
        }
        if affected && face.quad_diagonal.is_some() {
            if !physical_quads {
                return Err(unsupported(
                    "subdivide_faces cannot conform a neighbor with an explicit quad diagonal",
                ));
            }
            // Each original physical triangle becomes a centroid fan. Its
            // boundary gains only the selected neighbors' existing samples.
            let cuts = face
                .boundary_corner_pairs()?
                .iter()
                .filter(|&&(i, j)| split.contains(&key([face.vertices[i], face.vertices[j]])))
                .count();
            output_faces += 5 + cuts * (n - 1);
            output_triangles += 4;
            interiors += 2;
        }
    }
    if source_triangles > 16384
        || output_faces > 8192
        || output_triangles > 32768
        || source.vertices.len() + split.len() * (n - 1) + interiors > 32768
    {
        return Err(unsupported(
            "subdivide_faces exceeds source 16384 triangles or result 8192 faces, 32768 triangles/vertices",
        ));
    }
    validate(source)?;
    let mut scales = BTreeMap::new();
    for &id in &selected {
        scales.insert(id, selected_scale(source, &source.faces[&id], n)?);
    }
    let mut mesh = source.clone();
    let mut samples = BTreeMap::new();
    let mut policies = BTreeMap::new();
    let mut inserted = vec![];
    for edge in source.edges.values() {
        let endpoints = key(edge.vertices);
        if !split.contains(&endpoints) {
            continue;
        }
        let a = source.vertices[&endpoints[0]];
        let b = source.vertices[&endpoints[1]];
        let delta = sub(b, a);
        let scale = dot(delta, delta).sqrt() / n as f64;
        let mut chain = vec![endpoints[0]];
        for k in 1..n {
            let t = k as f64 / n as f64;
            let precise = std::array::from_fn(|axis| f64::from(a[axis]) + delta[axis] * t);
            let vertex = add_vertex(&mut mesh, represented(precise, scale)?)?;
            chain.push(vertex);
            inserted.push(vertex);
        }
        chain.push(endpoints[1]);
        for pair in chain.windows(2) {
            policies.insert(key([pair[0], pair[1]]), (edge.seam, edge.crease));
        }
        samples.insert(endpoints, chain);
    }
    let mut generated = vec![];
    let mut conformed = vec![];
    let mut physical_triangles = vec![];
    let mut provenance = BTreeMap::new();
    for (&id, face) in &source.faces {
        let affected_explicit = face.quad_diagonal.is_some()
            && (selected.contains(&id)
                || face.boundary_corner_pairs()?.iter().any(|&(i, j)| {
                    samples.contains_key(&key([face.vertices[i], face.vertices[j]]))
                }));
        if affected_explicit {
            let children = QuadRefinement {
                source,
                mesh: &mut mesh,
                samples: &samples,
                inserted: &mut inserted,
                n,
            }
            .build(id, face, selected.contains(&id))?;
            physical_triangles.extend(children.iter().copied());
            for &child in &children {
                provenance.insert(child, vec![id]);
            }
            if selected.contains(&id) {
                generated.extend(children);
            } else {
                conformed.extend(children);
            }
            continue;
        }
        if !selected.contains(&id) {
            let mut vertices = vec![];
            let mut weights = vec![];
            let mut starts = vec![];
            for (ri, ring) in face.ring_ranges()?.into_iter().enumerate() {
                if ri != 0 {
                    starts.push(vertices.len() as u32);
                }
                for i in ring.clone() {
                    let j = if i + 1 == ring.end { ring.start } else { i + 1 };
                    vertices.push(face.vertices[i]);
                    weights.push(vec![(i, 1.)]);
                    if let Some(chain) = samples.get(&key([face.vertices[i], face.vertices[j]])) {
                        for k in 1..n {
                            vertices.push(edge_sample(chain, face.vertices[i], k, n));
                            let t = k as f64 / n as f64;
                            weights.push(vec![(i, 1. - t), (j, t)]);
                        }
                    }
                }
            }
            if vertices.len() != face.vertices.len() {
                let out = mesh.faces.get_mut(&id).unwrap();
                out.vertices = vertices;
                out.hole_starts = starts;
                out.corner_uvs = weights
                    .iter()
                    .map(|w| weighted(&face.corner_uvs, w))
                    .collect();
                transfer(source, &mut mesh, id, id, &weights);
                conformed.push(id);
                provenance.insert(id, vec![id]);
            }
            continue;
        }
        mesh.faces.remove(&id);
        mesh.game_attributes.uv1.remove(&id);
        mesh.game_attributes.colors.remove(&id);
        let quad = face.vertices.len() == 4;
        let mut grid = BTreeMap::new();
        for j in 0..=n {
            for i in 0..=if quad { n } else { n - j } {
                let u = i as f64 / n as f64;
                let v = j as f64 / n as f64;
                let weights = if quad {
                    vec![
                        (0, (1. - u) * (1. - v)),
                        (1, u * (1. - v)),
                        (2, u * v),
                        (3, (1. - u) * v),
                    ]
                } else {
                    // Integer numerators avoid negative roundoff on i+j=n.
                    vec![(0, (n - i - j) as f64 / n as f64), (1, u), (2, v)]
                };
                let boundary = if j == 0 {
                    Some((0, 1, i))
                } else if quad && i == n {
                    Some((1, 2, j))
                } else if quad && j == n {
                    Some((2, 3, n - i))
                } else if quad && i == 0 {
                    Some((3, 0, n - j))
                } else if !quad && i + j == n {
                    Some((1, 2, j))
                } else if !quad && i == 0 {
                    Some((2, 0, n - j))
                } else {
                    None
                };
                let vertex = if let Some((a, b, k)) = boundary {
                    let chain = &samples[&key([face.vertices[a], face.vertices[b]])];
                    edge_sample(chain, face.vertices[a], k, n)
                } else {
                    let precise = std::array::from_fn(|axis| {
                        weights
                            .iter()
                            .map(|&(c, w)| f64::from(source.vertices[&face.vertices[c]][axis]) * w)
                            .sum()
                    });
                    let vertex = add_vertex(&mut mesh, represented(precise, scales[&id])?)?;
                    inserted.push(vertex);
                    vertex
                };
                grid.insert((i, j), (vertex, weights));
            }
        }
        for j in 0..n {
            for i in 0..if quad { n } else { n - j } {
                let cells = if quad {
                    vec![vec![(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)]]
                } else {
                    let mut cells = vec![vec![(i, j), (i + 1, j), (i, j + 1)]];
                    if i + j + 2 <= n {
                        cells.push(vec![(i + 1, j), (i + 1, j + 1), (i, j + 1)]);
                    }
                    cells
                };
                for cell in cells {
                    let vertices = cell.iter().map(|p| grid[p].0).collect();
                    let weights = cell.iter().map(|p| grid[p].1.clone()).collect::<Vec<_>>();
                    let uvs = weights
                        .iter()
                        .map(|w| weighted(&face.corner_uvs, w))
                        .collect();
                    let child = add_face(&mut mesh, vertices, uvs, face.material)?;
                    mesh.faces.get_mut(&child).unwrap().shading = face.shading;
                    transfer(source, &mut mesh, id, child, &weights);
                    generated.push(child);
                    provenance.insert(child, vec![id]);
                }
            }
        }
    }
    rebuild_edges(&mut mesh)?;
    let mut descendants = vec![];
    let mut interior = vec![];
    for (&id, edge) in &mut mesh.edges {
        if let Some(&(seam, crease)) = policies.get(&key(edge.vertices)) {
            edge.seam = seam;
            edge.crease = crease;
            descendants.push(id);
        } else if !source.edges.contains_key(&id) {
            interior.push(id);
        }
    }
    let mut roles = BTreeMap::from([("faces".into(), generated), ("conformed".into(), conformed)]);
    if !physical_triangles.is_empty() {
        roles.insert("physical_triangles".into(), physical_triangles);
    }
    let mut plan = detail_plan::finish(source, mesh, roles, provenance)?;
    plan.vertex_roles.insert("inserted".into(), inserted);
    plan.edge_roles.insert("descendants".into(), descendants);
    plan.edge_roles.insert("interior".into(), interior);
    Ok((plan, samples))
}

fn edge_sample(chain: &[VertexId], start: VertexId, k: usize, n: usize) -> VertexId {
    chain[if start == chain[0] { k } else { n - k }]
}

fn represented(precise: [f64; 3], scale: f64) -> Result<[f32; 3], ModelError> {
    let out = precise.map(|v| v as f32);
    if !scale.is_finite()
        || scale <= 0.
        || precise
            .iter()
            .zip(out)
            .any(|(p, q)| !q.is_finite() || (p - f64::from(q)).abs() > scale * 2e-6)
    {
        return Err(unsupported(
            "subdivide_faces dimension-relative f32 placement audit failed",
        ));
    }
    Ok(out)
}

fn selected_scale(source: &PolyMesh, face: &PolyFace, n: usize) -> Result<f64, ModelError> {
    if face.quad_diagonal.is_some() {
        return Ok(face_triangles(source, face)?
            .into_iter()
            .map(|triangle| triangle_scale(source, face, triangle, n))
            .fold(f64::INFINITY, f64::min));
    }
    let points = face
        .vertices
        .iter()
        .map(|v| source.vertices[v])
        .collect::<Vec<_>>();
    let normal = cross(sub(points[1], points[0]), sub(points[2], points[0]));
    let normal_length = dot(normal, normal).sqrt();
    let longest = (0..points.len())
        .map(|i| {
            let d = sub(points[(i + 1) % points.len()], points[i]);
            dot(d, d).sqrt()
        })
        .fold(0., f64::max);
    if normal_length == 0. || !longest.is_finite() || longest <= 0. {
        return Err(unsupported(
            "subdivide_faces requires nondegenerate selected faces",
        ));
    }
    if points
        .iter()
        .any(|&p| dot(sub(p, points[0]), normal).abs() > normal_length * longest * 2e-7)
    {
        return Err(unsupported(
            "subdivide_faces selected face exceeds relative planar tolerance 2e-7",
        ));
    }
    let mut altitude = f64::INFINITY;
    for i in 0..points.len() {
        let a = sub(points[(i + 1) % points.len()], points[i]);
        let b = sub(
            points[(i + 2) % points.len()],
            points[(i + 1) % points.len()],
        );
        let turn = cross(a, b);
        if dot(turn, normal) <= 0. {
            return Err(unsupported(
                "subdivide_faces requires strictly convex selected quads",
            ));
        }
        altitude = altitude.min(dot(turn, turn).sqrt() / longest);
    }
    Ok(altitude / n as f64)
}

fn weighted<const N: usize>(values: &[[f32; N]], weights: &Weights) -> [f32; N] {
    if weights
        .iter()
        .all(|&(i, _)| values[i] == values[weights[0].0])
    {
        return values[weights[0].0];
    }
    std::array::from_fn(|axis| {
        weights
            .iter()
            .map(|&(i, w)| f64::from(values[i][axis]) * w)
            .sum::<f64>() as f32
    })
}

fn transfer(
    source: &PolyMesh,
    mesh: &mut PolyMesh,
    parent: FaceId,
    child: FaceId,
    weights: &[Weights],
) {
    if let Some(values) = source.game_attributes.uv1.get(&parent) {
        mesh.game_attributes
            .uv1
            .insert(child, weights.iter().map(|w| weighted(values, w)).collect());
    }
    if let Some(values) = source.game_attributes.colors.get(&parent) {
        mesh.game_attributes
            .colors
            .insert(child, weights.iter().map(|w| weighted(values, w)).collect());
    }
}

/// Minimum altitude bounds represented placement relative to each physical
/// source triangle, including thin triangles on either side of a quad ridge.
fn triangle_scale(source: &PolyMesh, face: &PolyFace, triangle: [usize; 3], n: usize) -> f64 {
    let [a, b, c] = triangle.map(|i| source.vertices[&face.vertices[i]]);
    let normal = cross(sub(b, a), sub(c, a));
    let longest = [(a, b), (b, c), (c, a)]
        .into_iter()
        .map(|(a, b)| dot(sub(b, a), sub(b, a)).sqrt())
        .fold(0., f64::max);
    dot(normal, normal).sqrt() / longest / n as f64
}

struct QuadRefinement<'a> {
    source: &'a PolyMesh,
    mesh: &'a mut PolyMesh,
    samples: &'a EdgeSamples,
    inserted: &'a mut Vec<VertexId>,
    n: usize,
}

impl QuadRefinement<'_> {
    fn vertex(
        &mut self,
        face: &PolyFace,
        weights: &Weights,
        scale: f64,
    ) -> Result<VertexId, ModelError> {
        let precise = std::array::from_fn(|axis| {
            weights
                .iter()
                .map(|&(i, weight)| {
                    f64::from(self.source.vertices[&face.vertices[i]][axis]) * weight
                })
                .sum()
        });
        let vertex = add_vertex(self.mesh, represented(precise, scale)?)?;
        self.inserted.push(vertex);
        Ok(vertex)
    }

    fn child(
        &mut self,
        parent: FaceId,
        face: &PolyFace,
        corners: &[(VertexId, Weights)],
    ) -> Result<FaceId, ModelError> {
        let weights = corners.iter().map(|(_, w)| w.clone()).collect::<Vec<_>>();
        let child = add_face(
            self.mesh,
            corners.iter().map(|(v, _)| *v).collect(),
            weights
                .iter()
                .map(|w| weighted(&face.corner_uvs, w))
                .collect(),
            face.material,
        )?;
        self.mesh.faces.get_mut(&child).unwrap().shading = face.shading;
        transfer(self.source, self.mesh, parent, child, &weights);
        Ok(child)
    }

    fn build(
        &mut self,
        parent: FaceId,
        face: &PolyFace,
        selected: bool,
    ) -> Result<Vec<FaceId>, ModelError> {
        let triangles = face_triangles(self.source, face)?;
        let ridge_scale = triangles
            .iter()
            .map(|&triangle| triangle_scale(self.source, face, triangle, self.n))
            .fold(f64::INFINITY, f64::min);
        self.mesh.faces.remove(&parent);
        self.mesh.game_attributes.uv1.remove(&parent);
        self.mesh.game_attributes.colors.remove(&parent);
        let mut children = vec![];
        // The internal diagonal is a shared physical ridge, never a bilinear
        // cross-face interpolation. It needs one chain for both source triangles.
        let mut diagonal = EdgeSamples::new();
        for triangle in triangles {
            let scale = triangle_scale(self.source, face, triangle, self.n);
            if selected {
                for k in 0..3 {
                    let endpoints = key([
                        face.vertices[triangle[k]],
                        face.vertices[triangle[(k + 1) % 3]],
                    ]);
                    if self.samples.contains_key(&endpoints) || diagonal.contains_key(&endpoints) {
                        continue;
                    }
                    let corners =
                        endpoints.map(|v| face.vertices.iter().position(|p| *p == v).unwrap());
                    let mut chain = vec![endpoints[0]];
                    for i in 1..self.n {
                        let t = i as f64 / self.n as f64;
                        chain.push(self.vertex(
                            face,
                            &vec![(corners[0], 1. - t), (corners[1], t)],
                            ridge_scale,
                        )?);
                    }
                    chain.push(endpoints[1]);
                    diagonal.insert(endpoints, chain);
                }
                let mut grid = BTreeMap::new();
                for j in 0..=self.n {
                    for i in 0..=self.n - j {
                        let weights = vec![
                            (triangle[0], (self.n - i - j) as f64 / self.n as f64),
                            (triangle[1], i as f64 / self.n as f64),
                            (triangle[2], j as f64 / self.n as f64),
                        ];
                        let boundary = if j == 0 {
                            Some((triangle[0], triangle[1], i))
                        } else if i + j == self.n {
                            Some((triangle[1], triangle[2], j))
                        } else if i == 0 {
                            Some((triangle[2], triangle[0], self.n - j))
                        } else {
                            None
                        };
                        let vertex = if let Some((a, b, k)) = boundary {
                            let endpoints = key([face.vertices[a], face.vertices[b]]);
                            let chain = self
                                .samples
                                .get(&endpoints)
                                .or_else(|| diagonal.get(&endpoints))
                                .unwrap();
                            edge_sample(chain, face.vertices[a], k, self.n)
                        } else {
                            self.vertex(face, &weights, scale)?
                        };
                        grid.insert((i, j), (vertex, weights));
                    }
                }
                for j in 0..self.n {
                    for i in 0..self.n - j {
                        let corners = [
                            grid[&(i, j)].clone(),
                            grid[&(i + 1, j)].clone(),
                            grid[&(i, j + 1)].clone(),
                        ];
                        children.push(self.child(parent, face, &corners)?);
                        if i + j + 2 <= self.n {
                            let corners = [
                                grid[&(i + 1, j)].clone(),
                                grid[&(i + 1, j + 1)].clone(),
                                grid[&(i, j + 1)].clone(),
                            ];
                            children.push(self.child(parent, face, &corners)?);
                        }
                    }
                }
            } else {
                let center_weights = triangle.into_iter().map(|i| (i, 1. / 3.)).collect();
                let center = (self.vertex(face, &center_weights, scale)?, center_weights);
                let mut boundary = vec![];
                for k in 0..3 {
                    let (a, b) = (triangle[k], triangle[(k + 1) % 3]);
                    boundary.push((face.vertices[a], vec![(a, 1.)]));
                    if let Some(chain) =
                        self.samples.get(&key([face.vertices[a], face.vertices[b]]))
                    {
                        for i in 1..self.n {
                            let t = i as f64 / self.n as f64;
                            boundary.push((
                                edge_sample(chain, face.vertices[a], i, self.n),
                                vec![(a, 1. - t), (b, t)],
                            ));
                        }
                    }
                }
                for k in 0..boundary.len() {
                    let corners = [
                        center.clone(),
                        boundary[k].clone(),
                        boundary[(k + 1) % boundary.len()].clone(),
                    ];
                    children.push(self.child(parent, face, &corners)?);
                }
            }
        }
        Ok(children)
    }
}
