//! Circular isolated-edge bevels of convex prismatic neighborhoods.
//! Width is tangent travel on each face, not the circle radius.
use super::*;

pub(crate) struct ProfileOutput {
    pub bevel_faces: Vec<FaceId>,
    pub modified_faces: Vec<FaceId>,
}
fn unit(d: [f64; 3]) -> [f64; 3] {
    let n = dot(d, d).sqrt();
    d.map(|x| x / n)
}
fn neighbor(f: &PolyFace, v: VertexId, other: VertexId) -> Result<VertexId, ModelError> {
    let mut found = None;
    f.for_each_boundary_edge(|[a, b]| {
        if found.is_none() {
            if a == v && b != other {
                found = Some(b);
            } else if b == v && a != other {
                found = Some(a);
            }
        }
    })
    .expect("validated source face");
    found.ok_or_else(|| unsupported("missing bevel cross-section neighbor"))
}
fn normal(mesh: &PolyMesh, f: &PolyFace) -> [f64; 3] {
    let o = mesh.vertices[&f.vertices[0]];
    let mut n = [0.; 3];
    f.for_each_boundary_edge(|[a, b]| {
        let c = cross(sub(mesh.vertices[&a], o), sub(mesh.vertices[&b], o));
        for k in 0..3 {
            n[k] += c[k];
        }
    })
    .expect("validated source face");
    unit(n)
}
/// No connected corner blending is implied: only one straight prismatic edge.
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_edges(
    source: &PolyMesh,
    out: &mut PolyMesh,
    ids: &[EdgeId],
    width: f32,
    segments: u32,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
    attribute_policy: BevelAttributePolicy,
) -> Result<ProfileOutput, ModelError> {
    apply_impl(
        source,
        out,
        ids,
        width,
        segments,
        recipes,
        provenance,
        false,
        attribute_policy,
    )
}

/// Local convex or reentrant prismatic corner, including holed end caps.
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_bounded(
    source: &PolyMesh,
    out: &mut PolyMesh,
    ids: &[EdgeId],
    width: f32,
    segments: u32,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
    attribute_policy: BevelAttributePolicy,
) -> Result<ProfileOutput, ModelError> {
    apply_impl(
        source,
        out,
        ids,
        width,
        segments,
        recipes,
        provenance,
        true,
        attribute_policy,
    )
}

#[allow(clippy::too_many_arguments)]
fn apply_impl(
    source: &PolyMesh,
    out: &mut PolyMesh,
    ids: &[EdgeId],
    width: f32,
    segments: u32,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
    bounded: bool,
    attribute_policy: BevelAttributePolicy,
) -> Result<ProfileOutput, ModelError> {
    if ids.len() != 1 {
        return Err(unsupported(
            "profile bevel supports exactly one isolated edge; connected joins are unsupported",
        ));
    }
    if !width.is_finite() || width <= 0. || !(1..=16).contains(&segments) {
        return Err(invalid(
            "profile bevel requires positive finite width and 1..16 segments",
        ));
    }
    let edge = source
        .edges
        .get(&ids[0])
        .ok_or_else(|| invalid("missing bevel edge"))?;
    let ek = key(edge.vertices);
    let [e0, e1] = edge.vertices;
    let mut adjacent = Vec::with_capacity(2);
    let mut incident_e0 = Vec::with_capacity(3);
    let mut incident_e1 = Vec::with_capacity(3);
    let mut first_dir = None;
    for (fid, f) in &source.faces {
        let has_e0 = f.vertices.contains(&e0);
        let has_e1 = f.vertices.contains(&e1);
        if has_e0 {
            incident_e0.push((fid, f));
        }
        if has_e1 {
            incident_e1.push((fid, f));
        }
        if has_e0 && has_e1 {
            let mut found_dir = None;
            f.for_each_boundary_edge(|pair| {
                if found_dir.is_none() && key(pair) == ek {
                    found_dir = Some((pair[0], pair[1]));
                }
            })
            .expect("validated source face");
            if let Some(dir) = found_dir {
                if adjacent.is_empty() {
                    first_dir = Some(dir);
                }
                adjacent.push((fid, f));
            }
        }
    }
    if adjacent.len() != 2 {
        return Err(unsupported("profile bevel requires an interior edge"));
    }
    let (&f1, first) = adjacent[0];
    let (&f2, second) = adjacent[1];
    if !first.hole_starts.is_empty()
        || !second.hole_starts.is_empty()
        || incident_e0.len() != 3
        || incident_e1.len() != 3
    {
        return Err(unsupported(
            "profile bevel requires trivalent endpoints with simple planar faces",
        ));
    }
    let (a, b) = first_dir.unwrap();
    let (incident_a, incident_b) = if a == e0 {
        (incident_e0, incident_e1)
    } else {
        (incident_e1, incident_e0)
    };
    let mut edges_a = Vec::with_capacity(3);
    let mut edges_b = Vec::with_capacity(3);
    for e in source.edges.values() {
        if e.vertices[0] == a || e.vertices[1] == a {
            edges_a.push(e);
        }
        if e.vertices[0] == b || e.vertices[1] == b {
            edges_b.push(e);
        }
    }
    let axis = unit(sub(source.vertices[&b], source.vertices[&a]));
    let mut endpoints = Vec::with_capacity(2);
    let mut caps = Vec::with_capacity(2);
    let mut directions = Vec::with_capacity(2);
    let mut n1_cached = None;
    let mut n2_cached = None;
    for (pass, ((v, other), incident, edges)) in
        [((a, b), incident_a, edges_a), ((b, a), incident_b, edges_b)]
            .into_iter()
            .enumerate()
    {
        if edges.len() != 3 || (!bounded && incident.iter().any(|(_, f)| !f.hole_starts.is_empty()))
        {
            return Err(unsupported(
                "profile bevel requires trivalent endpoints with simple planar faces",
            ));
        }
        let mut cap_normal = None;
        for &(&fid, face) in &incident {
            if pass == 1 && (fid == f1 || fid == f2) {
                continue;
            }
            let n = normal(source, face);
            if fid == f1 {
                n1_cached = Some(n);
            } else if fid == f2 {
                n2_cached = Some(n);
            } else {
                cap_normal = Some(n);
            }
            let origin = source.vertices[&face.vertices[0]];
            let extent = face
                .vertices
                .iter()
                .map(|v| {
                    let d = sub(source.vertices[v], origin);
                    dot(d, d).sqrt()
                })
                .fold(0f64, f64::max);
            if face
                .vertices
                .iter()
                .any(|v| dot(sub(source.vertices[v], origin), n).abs() > extent.max(1e-20) * 1e-6)
            {
                return Err(unsupported(
                    "profile bevel does not support nonplanar incident faces",
                ));
            }
        }
        if edges
            .iter()
            .any(|e| e.crease != 0. || (e.seam && attribute_policy.is_legacy()))
        {
            return Err(unsupported(
                "profile bevel neighborhood has protected seam or crease",
            ));
        }
        let (&cap, cf) = incident
            .into_iter()
            .find(|(id, _)| **id != f1 && **id != f2)
            .unwrap();
        let cf_normal = cap_normal.unwrap_or_else(|| normal(source, cf));
        if dot(cf_normal, axis).abs() < 1. - 1e-5 {
            return Err(unsupported(
                "profile bevel end caps must be perpendicular to the edge",
            ));
        }
        let u = neighbor(first, v, other)?;
        let w = neighbor(second, v, other)?;
        let du = sub(source.vertices[&u], source.vertices[&v]);
        let dw = sub(source.vertices[&w], source.vertices[&v]);
        let lu = dot(du, du).sqrt();
        let lw = dot(dw, dw).sqrt();
        let un = unit(du);
        let wn = unit(dw);
        if dot(un, axis).abs() > 1e-5 || dot(wn, axis).abs() > 1e-5 {
            return Err(unsupported(
                "profile bevel cross section must be perpendicular to its edge",
            ));
        }
        if f64::from(width) >= 0.5 * lu.min(lw) {
            return Err(unsupported(
                "profile bevel width must be less than half incident cross-section edges",
            ));
        }
        endpoints.push((v, u, w, lu, lw));
        caps.push(cap);
        directions.push((un, wn));
    }
    for k in 0..3 {
        if (directions[0].0[k] - directions[1].0[k]).abs() > 1e-5
            || (directions[0].1[k] - directions[1].1[k]).abs() > 1e-5
        {
            return Err(unsupported(
                "profile bevel requires matching prismatic end sections",
            ));
        }
    }
    let cos = dot(directions[0].0, directions[0].1).clamp(-1., 1.);
    if !(-0.98..0.98).contains(&cos) {
        return Err(unsupported(
            "profile bevel interior angle must be between approximately 11 and 169 degrees",
        ));
    }
    // Both side charts must agree on the dihedral sign. Only the legacy
    // operation requires a convex support wedge; bounded edits also fill a
    // reentrant corner. Remote vertices need not lie in either halfspace.
    let n1 = n1_cached.unwrap_or_else(|| normal(source, first));
    let n2 = n2_cached.unwrap_or_else(|| normal(source, second));
    let d1 = dot(directions[0].0, n2);
    let d2 = dot(directions[0].1, n1);
    if d1.abs() < 1e-6 || d2.abs() < 1e-6 || d1.signum() != d2.signum() {
        return Err(unsupported(
            "profile bevel requires an oriented noncoplanar wedge",
        ));
    }
    if !bounded {
        for (face, opposite) in [(first, second), (second, first)] {
            let n = normal(source, opposite);
            let distances = face
                .vertices
                .iter()
                .filter(|&&v| v != a && v != b)
                .map(|v| dot(sub(source.vertices[v], source.vertices[&a]), n))
                .collect::<Vec<_>>();
            if distances.iter().any(|&x| x > 1e-6) || !distances.iter().any(|&x| x < -1e-6) {
                return Err(unsupported("profile bevel requires a convex edge"));
            }
        }
    }
    let phi = std::f64::consts::PI - cos.acos();
    let mut arcs = vec![];
    for &(v, u, w, lu, lw) in &endpoints {
        let mut arc = vec![];
        for j in 0..=segments {
            let t = f64::from(j) / f64::from(segments);
            let s = ((1. - t) * phi).sin() / phi.sin();
            let r = (t * phi).sin() / phi.sin();
            let center = f64::from(width) / (1. + cos);
            let alpha = (center * (1. - s - r) + f64::from(width) * s) / lu;
            let beta = (center * (1. - s - r) + f64::from(width) * r) / lw;
            let precise_alpha = alpha;
            let precise_beta = beta;
            let alpha = alpha as f32;
            let beta = beta as f32;
            // A finite absolute-coordinate weighted sum can still erase a
            // small bevel. Audit the actual ordered GPU recipe arithmetic
            // against the local f64 displacement, relative to requested width.
            let weights = [1. - alpha - beta, alpha, beta];
            for coordinate in 0..3 {
                let values = [v, u, w].map(|id| source.vertices[&id][coordinate]);
                if values
                    .iter()
                    .any(|value| f64::from(*value).abs() > f64::from(width) * 1e8)
                {
                    return Err(unsupported(
                        "profile bevel coordinates exceed width-relative numerical audit range 1e8",
                    ));
                }
                let mut actual = 0f32;
                for (value, weight) in values.into_iter().zip(weights) {
                    actual += value * weight;
                }
                let origin = f64::from(values[0]);
                let expected = origin
                    + precise_alpha * (f64::from(values[1]) - origin)
                    + precise_beta * (f64::from(values[2]) - origin);
                if bounded {
                    // The explicit bounded operation publishes an audited
                    // literal from a local f64 displacement, avoiding loss in
                    // a world-coordinate f32 weighted sum. Keep the affine
                    // terms separately for face-varying attribute transfer.
                    actual = (origin
                        + f64::from(alpha) * (f64::from(values[1]) - origin)
                        + f64::from(beta) * (f64::from(values[2]) - origin))
                        as f32;
                }
                let tolerance = if bounded { 1e-5 } else { 2e-6 };
                if !actual.is_finite()
                    || (f64::from(actual) - expected).abs() > f64::from(width) * tolerance
                {
                    return Err(unsupported(
                        "profile bevel interpolation exceeds width-relative error audit",
                    ));
                }
            }
            let id = add_vertex(out, [0.; 3])?;
            recipes.insert(
                id,
                PositionRecipe {
                    vertex: id,
                    terms: vec![
                        PositionTerm {
                            source: v,
                            weight: 1. - alpha - beta,
                        },
                        PositionTerm {
                            source: u,
                            weight: alpha,
                        },
                        PositionTerm {
                            source: w,
                            weight: beta,
                        },
                    ],
                    matrix: IDENTITY,
                    offset: [0.; 3],
                },
            );
            arc.push(id);
        }
        arcs.push(arc);
    }
    let affected = BTreeSet::from([f1, f2, caps[0], caps[1]]);
    for &fid in &affected {
        let f = &source.faces[&fid];
        let mut vertices = vec![];
        let mut uvs = vec![];
        let mut hole_starts = vec![];
        for (i, &v) in f.vertices.iter().enumerate() {
            if f.hole_starts.contains(&(i as u32)) {
                hole_starts.push(vertices.len() as u32);
            }
            let Some(e) = endpoints.iter().position(|x| x.0 == v) else {
                vertices.push(v);
                uvs.push(f.corner_uvs[i]);
                continue;
            };
            let (_, _, w, _, _) = endpoints[e];
            let mut points = if fid == f1 {
                vec![arcs[e][0]]
            } else if fid == f2 {
                vec![*arcs[e].last().unwrap()]
            } else {
                arcs[e].clone()
            };
            // Cap boundary order follows its incoming original edge.
            if fid != f1 && fid != f2 {
                let mut incoming = false;
                f.for_each_boundary_edge(|[from, to]| {
                    if from == w && to == v {
                        incoming = true;
                    }
                })
                .expect("validated source face");
                if incoming {
                    points.reverse();
                }
            }
            for id in points {
                let recipe = &recipes[&id];
                let mut uv = [0.; 2];
                for term in &recipe.terms {
                    let corner = f.vertices.iter().position(|&x| x == term.source);
                    if let Some(k) = corner {
                        for (axis, value) in uv.iter_mut().enumerate() {
                            *value += f.corner_uvs[k][axis] * term.weight;
                        }
                    } else if term.weight.abs() > 1e-6 {
                        return Err(unsupported("profile bevel UV support leaves face"));
                    }
                }
                vertices.push(id);
                uvs.push(uv);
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
    }
    let mut bevel_faces = vec![];
    for j in 0..segments as usize {
        let id = add_face(
            out,
            vec![arcs[0][j], arcs[0][j + 1], arcs[1][j + 1], arcs[1][j]],
            vec![
                [j as f32 / segments as f32, 0.],
                [(j + 1) as f32 / segments as f32, 0.],
                [(j + 1) as f32 / segments as f32, 1.],
                [j as f32 / segments as f32, 1.],
            ],
            first.material,
        )?;
        out.faces.get_mut(&id).unwrap().shading = first.shading;
        provenance.insert(id, vec![f1, f2]);
        bevel_faces.push(id);
    }
    out.vertices.remove(&a);
    out.vertices.remove(&b);
    Ok(ProfileOutput {
        bevel_faces,
        modified_faces: affected.into_iter().collect(),
    })
}
