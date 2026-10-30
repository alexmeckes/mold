//! Exact shell orientation/nesting certification for already validated closed surfaces.
use super::*;
use num_bigint::BigInt as I;
type P = [I; 3];
type T = [P; 3];
fn sub(a: &P, b: &P) -> P {
    std::array::from_fn(|k| &a[k] - &b[k])
}
fn cross(a: &P, b: &P) -> P {
    [
        &a[1] * &b[2] - &a[2] * &b[1],
        &a[2] * &b[0] - &a[0] * &b[2],
        &a[0] * &b[1] - &a[1] * &b[0],
    ]
}
fn dot(a: &P, b: &P) -> I {
    (0..3).map(|k| &a[k] * &b[k]).sum()
}
fn inside(p: &P, triangles: &[T], work: &mut usize) -> Result<bool, ModelError> {
    let zero = I::from(0);
    for k in 1..=64i32 {
        let d = [I::from(1), I::from(k), I::from(k * k + 1)];
        let mut crossings = 0;
        let mut ambiguous = false;
        for [a, b, c] in triangles {
            *work += 1;
            if *work > 1_000_000 {
                return Err(unsupported("solid nesting work budget exceeded"));
            }
            let e1 = sub(b, a);
            let e2 = sub(c, a);
            let s = sub(p, a);
            let h = cross(&d, &e2);
            let det = dot(&e1, &h);
            if det == zero {
                if dot(&s, &cross(&e1, &e2)) == zero {
                    ambiguous = true;
                    break;
                }
                continue;
            }
            let q = cross(&s, &e1);
            let mut u = dot(&s, &h);
            let mut v = dot(&d, &q);
            let mut t = dot(&e2, &q);
            let mut det = det;
            if det < zero {
                det = -det;
                u = -u;
                v = -v;
                t = -t;
            }
            if t < zero || u < zero || v < zero || &u + &v > det {
                continue;
            }
            if t == zero || u == zero || v == zero || &u + &v == det {
                ambiguous = true;
                break;
            }
            crossings += 1;
        }
        if !ambiguous {
            return Ok(crossings % 2 == 1);
        }
    }
    Err(unsupported(
        "solid nesting could not find an unambiguous exact ray in 64 directions",
    ))
}
pub(crate) fn certify(m: &PolyMesh) -> Result<(), ModelError> {
    certify_faces(&m.faces, |f| {
        Ok(face_triangles(m, f)?
            .into_iter()
            .map(|t| t.map(|i| m.vertices[&f.vertices[i]].map(super::boolean::integer)))
            .collect())
    })
}
/// Same bounded exact shell certificate in the original binary64 coordinate domain.
pub(crate) fn certify_precise(m: &precise::PreciseMeshV1) -> Result<(), ModelError> {
    certify_faces(&m.faces, |f| {
        Ok(precise::face_indices(m, f)?
            .into_iter()
            .map(|t| t.map(|i| m.vertices[&f.vertices[i]].map(spatial::dyadic64)))
            .collect())
    })
}
fn certify_faces(
    faces: &BTreeMap<FaceId, PolyFace>,
    triangles_for: impl Fn(&PolyFace) -> Result<Vec<T>, ModelError>,
) -> Result<(), ModelError> {
    let mut incidence = BTreeMap::new();
    for f in faces.values() {
        for (a, b) in f.boundary_corner_pairs()? {
            *incidence
                .entry(key([f.vertices[a], f.vertices[b]]))
                .or_insert(0usize) += 1;
        }
    }
    if incidence.values().any(|n| *n != 2) {
        return Err(unsupported("solid requires closed two-face edge incidence"));
    }
    let mut by_vertex = BTreeMap::<VertexId, Vec<FaceId>>::new();
    for (&f, face) in faces {
        for v in &face.vertices {
            by_vertex.entry(*v).or_default().push(f);
        }
    }
    let mut unseen = faces.keys().copied().collect::<BTreeSet<_>>();
    let mut shells = vec![];
    while let Some(seed) = unseen.pop_first() {
        if shells.len() == 32 {
            return Err(unsupported("solid exceeds 32 shell budget"));
        }
        let mut pending = vec![seed];
        let mut triangles = vec![];
        while let Some(fid) = pending.pop() {
            let f = &faces[&fid];
            for v in &f.vertices {
                for id in &by_vertex[v] {
                    if unseen.remove(id) {
                        pending.push(*id);
                    }
                }
            }
            triangles.extend(triangles_for(f)?);
        }
        shells.push(triangles);
    }
    let mut work = 0;
    for (i, triangles) in shells.iter().enumerate() {
        let anchor = &triangles[0][0];
        let mut nesting = 0;
        for (j, other) in shells.iter().enumerate() {
            if i != j && inside(anchor, other, &mut work)? {
                nesting += 1;
            }
        }
        let volume = triangles
            .iter()
            .map(|[a, b, c]| dot(&sub(a, anchor), &cross(&sub(b, anchor), &sub(c, anchor))))
            .sum::<I>();
        if volume == I::from(0) || (volume > I::from(0)) != (nesting % 2 == 0) {
            return Err(unsupported(
                "solid shell orientation must alternate outward/inward with exact nesting depth",
            ));
        }
    }
    Ok(())
}
