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
    // All shells must share one exact unit for nesting. Only signs and
    // barycentric comparisons enter the certificate, so a uniform positive
    // scale leaves ray decisions, volume signs and work accounting unchanged.
    let shift = spatial::common_dyadic_shift64(m.vertices.values().flatten());
    certify_faces(&m.faces, |f| {
        Ok(precise::face_indices(m, f)?
            .into_iter()
            .map(|t| {
                t.map(|i| m.vertices[&f.vertices[i]].map(|v| spatial::scaled_dyadic64(v, shift)))
            })
            .collect())
    })
}
/// Certify the authored positions of an ordinary polygon mesh. The ordinary
/// triangulation fixes each n-gon's physical triangles, including for the
/// preceding authored-domain contact audit. Retain precise face checks for
/// triangles and quads, where the precise interface supports them.
pub(crate) fn certify_polygon_targets(
    represented: &PolyMesh,
    authored: &precise::PreciseMeshV1,
) -> Result<(), ModelError> {
    let shift = spatial::common_dyadic_shift64(authored.vertices.values().flatten());
    certify_faces(&represented.faces, |face| {
        let triangles = if face.vertices.len() <= 4 {
            precise::face_indices(authored, face)?
        } else {
            face_triangles(represented, face)?
        };
        Ok(triangles
            .into_iter()
            .map(|t| {
                t.map(|i| {
                    authored.vertices[&face.vertices[i]].map(|v| spatial::scaled_dyadic64(v, shift))
                })
            })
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

#[cfg(test)]
mod scale_tests {
    use super::*;

    // Tetrahedra share a coordinate origin convention but distinct vertex IDs.
    fn tetra(mesh: &mut PolyMesh, origin: f32, size: f32, reverse: bool) {
        let vertices = [[0., 0., 0.], [size, 0., 0.], [0., size, 0.], [0., 0., size]]
            .map(|p| add_vertex(mesh, p.map(|v| origin + v)).unwrap());
        for mut t in [[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]] {
            if reverse {
                t.swap(1, 2);
            }
            add_face(mesh, t.map(|i| vertices[i]).to_vec(), vec![[0.; 2]; 3], 0).unwrap();
        }
    }

    #[test]
    fn common_unit_preserves_precise_nested_shells_and_wrong_winding() {
        for reverse in [true, false] {
            let mut input = PolyMesh::default();
            tetra(&mut input, 0., 8., false);
            tetra(&mut input, 1., 1., reverse);
            rebuild_edges(&mut input).unwrap();
            for (scale, translate) in [
                (1.0_f64, 0.),
                (2.0_f64.powi(-250), 0.),
                (0.125, 2.0_f64.powi(40)),
            ] {
                let mut mesh = precise::PreciseMeshV1::from(&input);
                for p in mesh.vertices.values_mut() {
                    *p = p.map(|v| v * scale + translate);
                }
                let fixed = certify_faces(&mesh.faces, |f| {
                    Ok(precise::face_indices(&mesh, f)?
                        .into_iter()
                        .map(|t| t.map(|i| mesh.vertices[&f.vertices[i]].map(spatial::dyadic64)))
                        .collect())
                });
                assert_eq!(fixed.is_ok(), reverse);
                let message = |r: Result<(), ModelError>| r.map_err(|e| e.to_string());
                assert_eq!(message(certify_precise(&mesh)), message(fixed));
                assert_eq!(
                    message(certify_polygon_targets(&input, &mesh)),
                    message(certify_precise(&mesh))
                );
            }
        }
    }
}
