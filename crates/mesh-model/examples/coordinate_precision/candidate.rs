//! Private f64 candidate and independent bounded audits. Not a native mesh format.
use super::{Local, P, dot, error, feature, length, normal, sub};
use mesh_model::{PolyFace, PolyMesh, VertexId, face_triangles};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Clone, Serialize, Deserialize, PartialEq)]
struct Face {
    corners: Vec<usize>,
    source_face: u64,
    role: String,
    // Original fields remain exact and provenance-qualified. Rim UVs are local.
    source_fields: PolyFace,
    uvs: Vec<[f32; 2]>,
}
#[derive(Clone, Serialize, Deserialize, PartialEq)]
struct Candidate {
    vertices: Vec<P>,
    faces: Vec<Face>,
    triangles: Vec<[usize; 3]>,
    source_attribute_payload: Value,
}
fn skin_mesh(
    source: &PolyMesh,
    positions: &BTreeMap<VertexId, [P; 2]>,
) -> Result<Candidate, Box<dyn std::error::Error>> {
    let mut vertices = Vec::new();
    let mut index = BTreeMap::new();
    for (&id, p) in positions {
        index.insert(id, vertices.len());
        vertices.extend(p);
    }
    let mut faces = Vec::new();
    let mut triangles = Vec::new();
    let mut boundary = BTreeMap::<[VertexId; 2], Vec<(u64, [VertexId; 2])>>::new();
    for (&id, f) in &source.faces {
        for (i, j) in f.boundary_corner_pairs()? {
            let pair = [f.vertices[i], f.vertices[j]];
            let mut key = pair;
            key.sort();
            boundary.entry(key).or_default().push((id.0, pair));
        }
        let tris = face_triangles(source, f)?;
        for side in [0, 1] {
            let mut corners: Vec<_> = f.vertices.iter().map(|v| index[v] + side).collect();
            let mut uvs = f.corner_uvs.clone();
            if side == 1 {
                corners.reverse();
                uvs.reverse();
            }
            faces.push(Face {
                corners,
                source_face: id.0,
                role: if side == 0 { "front" } else { "back" }.into(),
                source_fields: f.clone(),
                uvs,
            });
            for &t in &tris {
                let mut ids = t.map(|i| index[&f.vertices[i]] + side);
                if side == 1 {
                    ids.swap(1, 2);
                }
                triangles.push(ids);
            }
        }
    }
    for entries in boundary.values().filter(|e| e.len() == 1) {
        let (owner, [a, b]) = entries[0];
        let corners = vec![index[&b], index[&a], index[&a] + 1, index[&b] + 1];
        triangles.extend([
            [corners[0], corners[1], corners[2]],
            [corners[0], corners[2], corners[3]],
        ]);
        faces.push(Face {
            corners,
            source_face: owner,
            role: "rim".into(),
            source_fields: source.faces[&mesh_model::FaceId(owner)].clone(),
            uvs: vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
        });
    }
    Ok(Candidate {
        vertices,
        faces,
        triangles,
        source_attribute_payload: serde_json::to_value(&source.game_attributes)?,
    })
}
fn topology(mesh: &Candidate) -> Value {
    let mut edges = BTreeMap::<[usize; 2], (usize, i32)>::new();
    for f in &mesh.faces {
        for i in 0..f.corners.len() {
            let a = f.corners[i];
            let b = f.corners[(i + 1) % f.corners.len()];
            let mut key = [a, b];
            key.sort();
            let e = edges.entry(key).or_default();
            e.0 += 1;
            e.1 += if a < b { 1 } else { -1 };
        }
    }
    let invalid = edges.values().filter(|&&(n, w)| n != 2 || w != 0).count();
    json!({"vertices":mesh.vertices.len(),"faces":mesh.faces.len(),"triangles":mesh.triangles.len(),"edges":edges.len(),"invalid_closed_oriented_edges":invalid,"euler_characteristic":mesh.vertices.len() as i64-edges.len() as i64+mesh.faces.len() as i64})
}
fn triangle_audit(ideal: &Candidate, actual: &Candidate) -> Value {
    let mut bad = 0;
    let mut worst = 0f64;
    let mut min_alt = f64::INFINITY;
    for &t in &ideal.triangles {
        let p = t.map(|i| ideal.vertices[i]);
        let q = t.map(|i| actual.vertices[i]);
        let expected = feature(p);
        let represented = feature(q);
        let ratio = (represented - expected).abs() / expected;
        worst = worst.max(ratio);
        min_alt = min_alt.min(represented);
        let a = normal(p);
        let b = normal(q);
        if !represented.is_finite()
            || represented <= 0.
            || dot(a, b) <= length(a) * length(b) * 1e-8
            || ratio > 1e-4
        {
            bad += 1;
        }
    }
    json!({"failures":bad,"max_relative_altitude_error":worst,"minimum_altitude":min_alt})
}
fn weighted(points: impl IntoIterator<Item = (P, f64)>) -> P {
    let mut p = [0.; 3];
    for (q, w) in points {
        for k in 0..3 {
            p[k] += q[k] * w;
        }
    }
    p
}
fn subdivide(mesh: &Candidate) -> Candidate {
    let fp: Vec<_> = mesh
        .faces
        .iter()
        .map(|f| {
            weighted(
                f.corners
                    .iter()
                    .map(|&v| (mesh.vertices[v], 1. / f.corners.len() as f64)),
            )
        })
        .collect();
    let mut edges = BTreeMap::<[usize; 2], Vec<usize>>::new();
    let mut vf = vec![Vec::new(); mesh.vertices.len()];
    for (fi, f) in mesh.faces.iter().enumerate() {
        for (i, &a) in f.corners.iter().enumerate() {
            vf[a].push(fi);
            let b = f.corners[(i + 1) % f.corners.len()];
            let mut key = [a, b];
            key.sort();
            edges.entry(key).or_default().push(fi);
        }
    }
    let mut vertices = vec![[0.; 3]; mesh.vertices.len()];
    let mut em = BTreeMap::new();
    let mut ve = vec![Vec::new(); mesh.vertices.len()];
    for (&[a, b], adj) in &edges {
        assert_eq!(adj.len(), 2);
        let ei = vertices.len();
        em.insert([a, b], ei);
        vertices.push(weighted([
            (mesh.vertices[a], 0.25),
            (mesh.vertices[b], 0.25),
            (fp[adj[0]], 0.25),
            (fp[adj[1]], 0.25),
        ]));
        let mid = weighted([(mesh.vertices[a], 0.5), (mesh.vertices[b], 0.5)]);
        ve[a].push(mid);
        ve[b].push(mid);
    }
    for i in 0..mesh.vertices.len() {
        let n = vf[i].len() as f64;
        let f = weighted(vf[i].iter().map(|&j| (fp[j], 1. / n)));
        let r = weighted(ve[i].iter().map(|&p| (p, 1. / n)));
        vertices[i] = weighted([(f, 1. / n), (r, 2. / n), (mesh.vertices[i], (n - 3.) / n)]);
    }
    let face_start = vertices.len();
    vertices.extend(fp);
    let mut faces = Vec::new();
    let mut triangles = Vec::new();
    for (fi, f) in mesh.faces.iter().enumerate() {
        for i in 0..f.corners.len() {
            let v = f.corners[i];
            let prev = f.corners[(i + f.corners.len() - 1) % f.corners.len()];
            let next = f.corners[(i + 1) % f.corners.len()];
            let mut a = [v, next];
            a.sort();
            let mut b = [prev, v];
            b.sort();
            let corners = vec![v, em[&a], face_start + fi, em[&b]];
            triangles.extend([
                [corners[0], corners[1], corners[2]],
                [corners[0], corners[2], corners[3]],
            ]);
            faces.push(Face {
                corners,
                source_face: f.source_face,
                role: format!("subdivision.{}", f.role),
                source_fields: f.source_fields.clone(),
                uvs: vec![],
            });
        }
    }
    Candidate {
        vertices,
        faces,
        triangles,
        source_attribute_payload: mesh.source_attribute_payload.clone(),
    }
}
// Geometric contacts are separated from topology. Tolerance is fixed below in model units.
fn allowed(p: P, a: [usize; 3], b: [usize; 3], v: &[P], eps: f64) -> bool {
    let shared: Vec<_> = a.into_iter().filter(|i| b.contains(i)).collect();
    if shared.iter().any(|&i| length(sub(p, v[i])) <= eps) {
        return true;
    }
    if shared.len() >= 2 {
        let x = v[shared[0]];
        let d = sub(v[shared[1]], x);
        let den = dot(d, d);
        if den > 0. {
            let t = dot(sub(p, x), d) / den;
            let q = weighted([(x, 1.), (d, t)]);
            if (-eps..=1. + eps).contains(&t) && length(sub(p, q)) <= eps {
                return true;
            }
        }
    }
    false
}
fn segment_triangle(p: P, q: P, t: [P; 3], eps: f64) -> Option<P> {
    let n = normal(t);
    let nn = length(n);
    let a = dot(n, sub(p, t[0]));
    let b = dot(n, sub(q, t[0]));
    let den = a - b;
    if den.abs() <= nn * eps {
        return None;
    }
    let u = a / den;
    if !(-eps..=1. + eps).contains(&u) {
        return None;
    }
    let x = weighted([(p, 1. - u), (q, u)]);
    for i in 0..3 {
        let e = sub(t[(i + 1) % 3], t[i]);
        let w = sub(x, t[i]);
        let cross = [
            e[1] * w[2] - e[2] * w[1],
            e[2] * w[0] - e[0] * w[2],
            e[0] * w[1] - e[1] * w[0],
        ];
        if dot(n, cross) < -eps * nn * length(e) {
            return None;
        }
    }
    Some(x)
}
fn project(p: P, axis: usize) -> [f64; 2] {
    match axis {
        0 => [p[1], p[2]],
        1 => [p[0], p[2]],
        _ => [p[0], p[1]],
    }
}
fn cross2(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn sub2(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}
fn coplanar_points(a: [P; 3], b: [P; 3], eps: f64) -> Vec<P> {
    let n = normal(a);
    let axis = (0..3)
        .max_by(|&i, &j| n[i].abs().total_cmp(&n[j].abs()))
        .unwrap();
    let aa = a.map(|p| project(p, axis));
    let bb = b.map(|p| project(p, axis));
    let mut hits = Vec::new();
    for (p, t, original) in [(aa, bb, a), (bb, aa, b)] {
        for i in 0..3 {
            let signs: [f64; 3] =
                std::array::from_fn(|j| cross2(sub2(t[(j + 1) % 3], t[j]), sub2(p[i], t[j])));
            if signs.iter().all(|x| *x >= -eps) || signs.iter().all(|x| *x <= eps) {
                hits.push(original[i]);
            }
        }
    }
    for i in 0..3 {
        for j in 0..3 {
            let d = sub2(aa[(i + 1) % 3], aa[i]);
            let e = sub2(bb[(j + 1) % 3], bb[j]);
            let den = cross2(d, e);
            if den.abs() <= eps {
                continue;
            }
            let delta = sub2(bb[j], aa[i]);
            let u = cross2(delta, e) / den;
            let v = cross2(delta, d) / den;
            if (-eps..=1. + eps).contains(&u) && (-eps..=1. + eps).contains(&v) {
                hits.push(weighted([(a[i], 1. - u), (a[(i + 1) % 3], u)]));
            }
        }
    }
    hits
}
fn contacts(mesh: &Candidate) -> Value {
    let eps = 1e-12;
    let mut crossings = 0usize;
    let mut coplanar = 0usize;
    let mut examples = Vec::new();
    for (i, &a) in mesh.triangles.iter().enumerate() {
        let p = a.map(|v| mesh.vertices[v]);
        for (j, &b) in mesh.triangles.iter().enumerate().skip(i + 1) {
            let q = b.map(|v| mesh.vertices[v]);
            if (0..3).any(|k| {
                p.iter().map(|x| x[k]).fold(f64::INFINITY, f64::min)
                    > q.iter().map(|x| x[k]).fold(f64::NEG_INFINITY, f64::max) + eps
                    || q.iter().map(|x| x[k]).fold(f64::INFINITY, f64::min)
                        > p.iter().map(|x| x[k]).fold(f64::NEG_INFINITY, f64::max) + eps
            }) {
                continue;
            }
            let n = normal(p);
            let nn = length(n);
            let plane = q.iter().all(|&x| dot(n, sub(x, p[0])).abs() <= nn * eps);
            let mut hits = Vec::new();
            if plane {
                coplanar += 1;
                hits.extend(coplanar_points(p, q, eps));
            } else {
                for k in 0..3 {
                    if let Some(x) = segment_triangle(p[k], p[(k + 1) % 3], q, eps) {
                        hits.push(x);
                    }
                    if let Some(x) = segment_triangle(q[k], q[(k + 1) % 3], p, eps) {
                        hits.push(x);
                    }
                }
            }
            if hits
                .into_iter()
                .any(|x| !allowed(x, a, b, &mesh.vertices, eps * 8.))
            {
                crossings += 1;
                if examples.len() < 16 {
                    examples.push([i, j]);
                }
            }
        }
    }
    json!({"nonincident_contact_pairs":crossings,"first_pairs":examples,"coplanar_aabb_pairs_examined":coplanar,"tolerance_model_units":eps,"method":"f64 plane/segment and projected coplanar tests; near-tolerance contacts are numerical evidence, not exact predicates"})
}
fn roundtrip(mesh: &Candidate) -> Result<bool, Box<dyn std::error::Error>> {
    let decoded: Candidate = serde_json::from_slice(&serde_json::to_vec(mesh)?)?;
    Ok(decoded == *mesh)
}
pub(super) fn audit(
    source: &PolyMesh,
    positions: &BTreeMap<VertexId, [P; 2]>,
    local: &BTreeMap<VertexId, f64>,
) -> Result<Value, Box<dyn std::error::Error>> {
    let ideal = skin_mesh(source, positions)?;
    let mut represented = ideal.clone();
    for (i, (&v, p)) in positions.iter().enumerate() {
        let anchor = source.vertices[&v].map(f64::from);
        for (side, &point) in p.iter().enumerate() {
            represented.vertices[i * 2 + side] = Local::encode(point, anchor).decode();
        }
    }
    let mut thickness_failures = 0;
    let mut max_thickness_error = 0f64;
    let mut max_position_error = 0f64;
    for (i, (&v, p)) in positions.iter().enumerate() {
        let q = [represented.vertices[i * 2], represented.vertices[i * 2 + 1]];
        let e = (length(sub(q[0], q[1])) - 0.0625).abs();
        max_thickness_error = max_thickness_error.max(e);
        if e > local[&v] * 8e-6 {
            thickness_failures += 1;
        }
        for side in [0, 1] {
            max_position_error = max_position_error.max(error(p[side], q[side]));
        }
    }
    let cc_ideal = subdivide(&ideal);
    let cc_represented = subdivide(&represented);
    let cc_error = cc_ideal
        .vertices
        .iter()
        .zip(&cc_represented.vertices)
        .map(|(&a, &b)| error(a, b))
        .fold(0., f64::max);
    Ok(
        json!({"scope":"private prototype; no production publication/native format/GPU dispatch; CC ignores source crease/shading/attribute interpolation","ideal":{"topology":topology(&ideal),"triangles":triangle_audit(&ideal,&ideal),"contacts":contacts(&ideal),"decimal_serialization_exact":roundtrip(&ideal)?},"anchored":{"topology":topology(&represented),"triangles":triangle_audit(&ideal,&represented),"contacts":contacts(&represented),"decimal_serialization_exact":roundtrip(&represented)?,"thickness_failures":thickness_failures,"max_thickness_error":max_thickness_error,"max_position_error":max_position_error},"one_pass_uncreased_catmull_clark":{"ideal_topology":topology(&cc_ideal),"anchored_topology":topology(&cc_represented),"triangles":triangle_audit(&cc_ideal,&cc_represented),"max_position_difference":cc_error,"ideal_decimal_serialization_exact":roundtrip(&cc_ideal)?,"anchored_decimal_serialization_exact":roundtrip(&cc_represented)?}}),
    )
}

pub(super) fn representable_control() -> Result<Value, Box<dyn std::error::Error>> {
    use mesh_model::{Operation, Primitive, evaluate_reference, plan};
    let source = evaluate_reference(&plan(
        &PolyMesh::default(),
        &Operation::Primitive(Primitive::Plane { size: [2., 2.] }),
    )?)?;
    let positions: BTreeMap<_, _> = source
        .vertices
        .iter()
        .map(|(&v, &p)| {
            let p = p.map(f64::from);
            (v, [0.03125, -0.03125].map(|z| [p[0], p[1], p[2] + z]))
        })
        .collect();
    let candidate = skin_mesh(&source, &positions)?;
    let shell = evaluate_reference(&plan(
        &source,
        &Operation::QuadShell {
            faces: source.faces.keys().copied().collect(),
            params: mesh_model::quad_shell::QuadShellParams {
                thickness: 0.0625,
                placement: mesh_model::variable_shell::ShellPlacement::Centered,
                weights: vec![],
            },
        },
    )?)?;
    let mut actual: Vec<_> = shell.vertices.values().map(|p| p.map(f64::from)).collect();
    let mut expected = candidate.vertices.clone();
    let compare = |a: &P, b: &P| {
        a[0].total_cmp(&b[0])
            .then(a[1].total_cmp(&b[1]))
            .then(a[2].total_cmp(&b[2]))
    };
    actual.sort_by(compare);
    expected.sort_by(compare);
    assert_eq!(actual, expected);
    let audit = json!({"executor":"existing mesh-model reference recipe executor","source":"exact 2x2 plane","all_vertex_positions_exactly_equal":true,"prototype_faces":candidate.faces.len(),"legacy_faces":shell.faces.len(),"topology":topology(&candidate),"contacts":contacts(&candidate),"legacy_validate":mesh_model::validate(&shell).is_ok(),"independent_contact_sanity":contact_sanity()});
    Ok(audit)
}

fn contact_sanity() -> Value {
    let cases = [
        (
            "transverse",
            vec![
                [-1., 0., 0.],
                [1., 0., 0.],
                [0., 1., 0.],
                [0., 0.25, -1.],
                [0., 0.25, 1.],
                [0., -1., 0.],
            ],
            vec![[0, 1, 2], [3, 4, 5]],
            1,
        ),
        (
            "coplanar_overlap",
            vec![
                [0., 0., 0.],
                [2., 0., 0.],
                [0., 2., 0.],
                [0.25, 0.25, 0.],
                [1.25, 0.25, 0.],
                [0.25, 1.25, 0.],
            ],
            vec![[0, 1, 2], [3, 4, 5]],
            1,
        ),
        (
            "disjoint",
            vec![
                [0., 0., 0.],
                [1., 0., 0.],
                [0., 1., 0.],
                [2., 0., 0.],
                [3., 0., 0.],
                [2., 1., 0.],
            ],
            vec![[0, 1, 2], [3, 4, 5]],
            0,
        ),
        (
            "shared_edge",
            vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [1., 1., 0.]],
            vec![[0, 1, 2], [1, 3, 2]],
            0,
        ),
    ];
    let mut reports = Vec::new();
    for (name, vertices, triangles, expected) in cases {
        let mesh = Candidate {
            vertices,
            faces: vec![],
            triangles,
            source_attribute_payload: Value::Null,
        };
        let report = contacts(&mesh);
        assert_eq!(report["nonincident_contact_pairs"], expected);
        reports.push(json!({"case":name,"passed":true}));
    }
    json!(reports)
}
