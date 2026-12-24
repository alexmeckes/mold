//! Exact shell orientation/nesting certification for already validated closed surfaces.
use super::*;
use crate::fast_hash::{self, FastHashMap};
use num_bigint::BigInt as I;
#[cfg(test)]
use num_traits::ToPrimitive;
use num_traits::{Signed, Zero};
type P = [I; 3];
type T = [P; 3];
type BoundsF64 = Option<([f64; 3], [f64; 3])>;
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
#[cfg(test)]
fn point_f64(p: &P) -> Option<[f64; 3]> {
    let x = p[0].to_f64()?;
    let y = p[1].to_f64()?;
    let z = p[2].to_f64()?;
    (x.is_finite() && y.is_finite() && z.is_finite()).then_some([x, y, z])
}
#[cfg(test)]
fn triangle_aabb_f64(tri: &T) -> BoundsF64 {
    let a = point_f64(&tri[0])?;
    let b = point_f64(&tri[1])?;
    let c = point_f64(&tri[2])?;
    let mut lo = [0.0; 3];
    let mut hi = [0.0; 3];
    for m in 0..3 {
        let min_v = a[m].min(b[m]).min(c[m]);
        let max_v = a[m].max(b[m]).max(c[m]);
        let l = min_v - 4.0 * f64::EPSILON * min_v.abs();
        let h = max_v + 4.0 * f64::EPSILON * max_v.abs();
        if !l.is_finite() || !h.is_finite() {
            return None;
        }
        lo[m] = l;
        hi[m] = h;
    }
    Some((lo, hi))
}
/// Conservative f64 AABB ray miss check for strictly positive ray directions d.
fn ray_misses_aabb(p: [f64; 3], d: [f64; 3], lo: [f64; 3], hi: [f64; 3]) -> bool {
    let mut t_enter = 0.0f64;
    let mut t_exit = f64::INFINITY;
    for m in 0..3 {
        let scale = lo[m].abs().max(hi[m].abs()).max(p[m].abs());
        let pad = 16.0 * f64::EPSILON * scale;
        let hi_diff = hi[m] - p[m] + pad;
        if !hi_diff.is_finite() {
            return false;
        }
        if hi_diff < 0.0 {
            return true;
        }
        let lo_diff = lo[m] - p[m] - pad;
        if !lo_diff.is_finite() {
            return false;
        }
        let t_lo = if lo_diff <= 0.0 {
            0.0
        } else {
            (lo_diff / d[m]) * (1.0 - 4.0 * f64::EPSILON)
        };
        let t_hi = (hi_diff / d[m]) * (1.0 + 4.0 * f64::EPSILON);
        if !t_lo.is_finite() || !t_hi.is_finite() {
            return false;
        }
        t_enter = t_enter.max(t_lo);
        t_exit = t_exit.min(t_hi);
        if t_enter > t_exit {
            return true;
        }
    }
    false
}
fn inside(
    p: &P,
    p_f64: Option<[f64; 3]>,
    triangles: &[T],
    bounds: &[BoundsF64],
    work: &mut usize,
) -> Result<bool, ModelError> {
    for k in 1..=64i32 {
        let d = [I::from(1), I::from(k), I::from(k * k + 1)];
        let df = [1.0, f64::from(k), f64::from(k * k + 1)];
        let mut crossings = 0;
        let mut ambiguous = false;
        for (tri, aabb) in triangles.iter().zip(bounds) {
            *work += 1;
            if *work > 1_000_000 {
                return Err(unsupported("solid nesting work budget exceeded"));
            }
            if let (Some(pf), Some((lo, hi))) = (p_f64, *aabb)
                && ray_misses_aabb(pf, df, lo, hi)
            {
                continue;
            }
            let [a, b, c] = tri;
            let e1 = sub(b, a);
            let e2 = sub(c, a);
            let s = sub(p, a);
            let h = cross(&d, &e2);
            let det = dot(&e1, &h);
            if det.is_zero() {
                if dot(&s, &cross(&e1, &e2)).is_zero() {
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
            if det.is_negative() {
                det = -det;
                u = -u;
                v = -v;
                t = -t;
            }
            if t.is_negative() || u.is_negative() || v.is_negative() || &u + &v > det {
                continue;
            }
            if t.is_zero() || u.is_zero() || v.is_zero() || &u + &v == det {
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
fn common_dyadic_shift32<'a>(values: impl Iterator<Item = &'a f32>) -> u32 {
    values
        .filter(|&&value| value != 0.)
        .map(|value| ((value.to_bits() >> 23) & 255).saturating_sub(1))
        .min()
        .unwrap_or(0)
}
fn scaled_dyadic32(value: f32, unit_shift: u32) -> I {
    if value == 0. {
        return I::zero();
    }
    let bits = value.to_bits();
    let exponent = (bits >> 23) & 255;
    let fraction = bits & 0x7fffff;
    let mantissa = if exponent == 0 {
        fraction
    } else {
        fraction | 0x800000
    };
    let shift = exponent.saturating_sub(1) - unit_shift;
    let integer = I::from(mantissa) << shift as usize;
    if bits >> 31 != 0 { -integer } else { integer }
}
fn point_outside_aabb(p: [f64; 3], lo: [f64; 3], hi: [f64; 3]) -> bool {
    for m in 0..3 {
        let scale = lo[m].abs().max(hi[m].abs()).max(p[m].abs());
        let pad = 16.0 * f64::EPSILON * scale;
        if !pad.is_finite() {
            return false;
        }
        if p[m] < lo[m] - pad || p[m] > hi[m] + pad {
            return true;
        }
    }
    false
}
fn merge_bounds(bounds: &[BoundsF64]) -> BoundsF64 {
    let mut iter = bounds.iter();
    let (mut lo, mut hi) = (*iter.next()?)?;
    for b in iter {
        let (blo, bhi) = (*b)?;
        for m in 0..3 {
            lo[m] = lo[m].min(blo[m]);
            hi[m] = hi[m].max(bhi[m]);
        }
    }
    Some((lo, hi))
}
fn triangle_aabb_from_f64(tri: &[[f64; 3]; 3]) -> BoundsF64 {
    let [a, b, c] = *tri;
    let mut lo = [0.0; 3];
    let mut hi = [0.0; 3];
    for m in 0..3 {
        let min_v = a[m].min(b[m]).min(c[m]);
        let max_v = a[m].max(b[m]).max(c[m]);
        let l = min_v - 4.0 * f64::EPSILON * min_v.abs();
        let h = max_v + 4.0 * f64::EPSILON * max_v.abs();
        if !l.is_finite() || !h.is_finite() {
            return None;
        }
        lo[m] = l;
        hi[m] = h;
    }
    Some((lo, hi))
}
/// Certified f64 signed-volume sign for a closed shell:
/// returns `Some(true)` if strictly positive, `Some(false)` if strictly negative,
/// `None` if indeterminate or near-zero (caller must evaluate exact BigInt volume).
fn certified_volume_sign_f64(triangles: &[[[f64; 3]; 3]]) -> Option<bool> {
    let anchor = triangles.first()?[0];
    let mut vol = 0.0f64;
    let mut sum_mag = 0.0f64;
    for &[a, b, c] in triangles {
        let da = [a[0] - anchor[0], a[1] - anchor[1], a[2] - anchor[2]];
        let db = [b[0] - anchor[0], b[1] - anchor[1], b[2] - anchor[2]];
        let dc = [c[0] - anchor[0], c[1] - anchor[1], c[2] - anchor[2]];
        let p0 = db[1] * dc[2];
        let n0 = db[2] * dc[1];
        let p1 = db[2] * dc[0];
        let n1 = db[0] * dc[2];
        let p2 = db[0] * dc[1];
        let n2 = db[1] * dc[0];
        let det = da[0] * (p0 - n0) + da[1] * (p1 - n1) + da[2] * (p2 - n2);
        let mag = da[0].abs() * (p0.abs() + n0.abs())
            + da[1].abs() * (p1.abs() + n1.abs())
            + da[2].abs() * (p2.abs() + n2.abs());
        vol += det;
        sum_mag += mag;
    }
    if !vol.is_finite() || !sum_mag.is_finite() {
        return None;
    }
    let err =
        (64.0 + 2.0 * triangles.len() as f64) * f64::EPSILON * sum_mag + 64.0 * f64::MIN_POSITIVE;
    if vol.abs() > err {
        Some(vol > 0.0)
    } else {
        None
    }
}
pub(crate) fn certify(m: &PolyMesh) -> Result<(), ModelError> {
    let mut shift: Option<u32> = None;
    certify_faces_f64(
        &m.faces,
        |_, f| {
            Ok(face_triangles(m, f)?
                .into_iter()
                .map(|t| t.map(|i| m.vertices[&f.vertices[i]].map(f64::from)))
                .collect())
        },
        |p| {
            let s =
                *shift.get_or_insert_with(|| common_dyadic_shift32(m.vertices.values().flatten()));
            p.map(|v| scaled_dyadic32(v as f32, s))
        },
    )
}
pub(crate) fn certify_and_triangles(
    m: &PolyMesh,
) -> Result<FastHashMap<FaceId, Vec<[usize; 3]>>, ModelError> {
    let mut shift: Option<u32> = None;
    let mut cached = fast_hash::map_with_capacity(m.faces.len());
    certify_faces_f64(
        &m.faces,
        |fid, f| {
            let tris = face_triangles(m, f)?;
            let f64_tris = tris
                .iter()
                .map(|t| t.map(|i| m.vertices[&f.vertices[i]].map(f64::from)))
                .collect();
            cached.insert(fid, tris);
            Ok(f64_tris)
        },
        |p| {
            let s =
                *shift.get_or_insert_with(|| common_dyadic_shift32(m.vertices.values().flatten()));
            p.map(|v| scaled_dyadic32(v as f32, s))
        },
    )?;
    Ok(cached)
}
/// Same bounded exact shell certificate in the original binary64 coordinate domain.
pub(crate) fn certify_precise(m: &precise::PreciseMeshV1) -> Result<(), ModelError> {
    // All shells must share one exact unit for nesting. Only signs and
    // barycentric comparisons enter the certificate, so a uniform positive
    // scale leaves ray decisions, volume signs and work accounting unchanged.
    let mut shift: Option<u64> = None;
    certify_faces_f64(
        &m.faces,
        |_, f| {
            Ok(precise::face_indices(m, f)?
                .into_iter()
                .map(|t| t.map(|i| m.vertices[&f.vertices[i]]))
                .collect())
        },
        |p| {
            let s = *shift.get_or_insert_with(|| {
                spatial::common_dyadic_shift64(m.vertices.values().flatten())
            });
            p.map(|v| spatial::scaled_dyadic64(v, s))
        },
    )
}
/// Certify the authored positions of an ordinary polygon mesh. The ordinary
/// triangulation fixes each n-gon's physical triangles, including for the
/// preceding authored-domain contact audit. Retain precise face checks for
/// triangles and quads, where the precise interface supports them.
pub(crate) fn certify_polygon_targets(
    represented: &PolyMesh,
    authored: &precise::PreciseMeshV1,
) -> Result<(), ModelError> {
    let mut shift: Option<u64> = None;
    certify_faces_f64(
        &represented.faces,
        |_, face| {
            let triangles = if face.vertices.len() <= 4 {
                precise::face_indices(authored, face)?
            } else {
                face_triangles(represented, face)?
            };
            Ok(triangles
                .into_iter()
                .map(|t| t.map(|i| authored.vertices[&face.vertices[i]]))
                .collect())
        },
        |p| {
            let s = *shift.get_or_insert_with(|| {
                spatial::common_dyadic_shift64(authored.vertices.values().flatten())
            });
            p.map(|v| spatial::scaled_dyadic64(v, s))
        },
    )
}
fn partition_shells(faces: &BTreeMap<FaceId, PolyFace>) -> Result<Vec<Vec<FaceId>>, ModelError> {
    let mut incidence: FastHashMap<[VertexId; 2], usize> =
        fast_hash::map_with_capacity(faces.len() * 2);
    for f in faces.values() {
        f.for_each_boundary_edge(|e| {
            *incidence.entry(key(e)).or_insert(0usize) += 1;
        })?;
    }
    if incidence.values().any(|n| *n != 2) {
        return Err(unsupported("solid requires closed two-face edge incidence"));
    }
    let mut by_vertex: FastHashMap<VertexId, Vec<usize>> =
        fast_hash::map_with_capacity(faces.len());
    let mut face_ids = Vec::with_capacity(faces.len());
    let mut face_refs = Vec::with_capacity(faces.len());
    for (idx, (&fid, face)) in faces.iter().enumerate() {
        face_ids.push(fid);
        face_refs.push(face);
        for &v in &face.vertices {
            by_vertex.entry(v).or_default().push(idx);
        }
    }
    let mut seen = vec![false; face_refs.len()];
    let mut shells = vec![];
    for seed in 0..face_refs.len() {
        if seen[seed] {
            continue;
        }
        if shells.len() == 32 {
            return Err(unsupported("solid exceeds 32 shell budget"));
        }
        seen[seed] = true;
        let mut pending = vec![seed];
        let mut shell_faces = vec![];
        while let Some(idx) = pending.pop() {
            for &v in &face_refs[idx].vertices {
                for &nbr in &by_vertex[&v] {
                    if !seen[nbr] {
                        seen[nbr] = true;
                        pending.push(nbr);
                    }
                }
            }
            shell_faces.push(face_ids[idx]);
        }
        shells.push(shell_faces);
    }
    Ok(shells)
}
fn certify_faces_f64(
    faces: &BTreeMap<FaceId, PolyFace>,
    mut triangles_f64_for: impl FnMut(FaceId, &PolyFace) -> Result<Vec<[[f64; 3]; 3]>, ModelError>,
    mut to_exact: impl FnMut([f64; 3]) -> P,
) -> Result<(), ModelError> {
    let shell_faces = partition_shells(faces)?;
    let mut shells_f64: Vec<Vec<[[f64; 3]; 3]>> = Vec::with_capacity(shell_faces.len());
    for fids in &shell_faces {
        let mut tris = Vec::new();
        for &fid in fids {
            tris.extend(triangles_f64_for(fid, &faces[&fid])?);
        }
        shells_f64.push(tris);
    }
    if shells_f64.len() == 1 {
        let tris = &shells_f64[0];
        let positive = if let Some(sign) = certified_volume_sign_f64(tris) {
            sign
        } else {
            let exact_tris: Vec<T> = tris.iter().map(|t| t.map(&mut to_exact)).collect();
            let anchor = &exact_tris[0][0];
            let volume = exact_tris
                .iter()
                .map(|[a, b, c]| dot(&sub(a, anchor), &cross(&sub(b, anchor), &sub(c, anchor))))
                .sum::<I>();
            if volume.is_zero() {
                return Err(unsupported(
                    "solid shell orientation must alternate outward/inward with exact nesting depth",
                ));
            }
            volume.is_positive()
        };
        if !positive {
            return Err(unsupported(
                "solid shell orientation must alternate outward/inward with exact nesting depth",
            ));
        }
        return Ok(());
    }
    let shell_bounds: Vec<Vec<BoundsF64>> = shells_f64
        .iter()
        .map(|tris| tris.iter().map(triangle_aabb_from_f64).collect())
        .collect();
    let shell_aabbs: Vec<BoundsF64> = shell_bounds.iter().map(|b| merge_bounds(b)).collect();
    let mut exact_shells: Vec<Option<Vec<T>>> = (0..shells_f64.len()).map(|_| None).collect();
    let mut work = 0;
    for i in 0..shells_f64.len() {
        let anchor_f64 = shells_f64[i][0][0];
        let mut anchor_exact: Option<P> = None;
        let mut nesting = 0;
        for j in 0..shells_f64.len() {
            if i == j {
                continue;
            }
            if let Some((slo, shi)) = shell_aabbs[j]
                && point_outside_aabb(anchor_f64, slo, shi)
            {
                continue;
            }
            let anchor = anchor_exact.get_or_insert_with(|| to_exact(anchor_f64));
            let other = exact_shells[j].get_or_insert_with(|| {
                shells_f64[j].iter().map(|t| t.map(&mut to_exact)).collect()
            });
            if inside(anchor, Some(anchor_f64), other, &shell_bounds[j], &mut work)? {
                nesting += 1;
            }
        }
        let positive = if let Some(sign) = certified_volume_sign_f64(&shells_f64[i]) {
            sign
        } else {
            let exact_tris = exact_shells[i].get_or_insert_with(|| {
                shells_f64[i].iter().map(|t| t.map(&mut to_exact)).collect()
            });
            let anchor = &exact_tris[0][0];
            let volume = exact_tris
                .iter()
                .map(|[a, b, c]| dot(&sub(a, anchor), &cross(&sub(b, anchor), &sub(c, anchor))))
                .sum::<I>();
            if volume.is_zero() {
                return Err(unsupported(
                    "solid shell orientation must alternate outward/inward with exact nesting depth",
                ));
            }
            volume.is_positive()
        };
        if positive != (nesting % 2 == 0) {
            return Err(unsupported(
                "solid shell orientation must alternate outward/inward with exact nesting depth",
            ));
        }
    }
    Ok(())
}
#[cfg(test)]
fn certify_faces(
    faces: &BTreeMap<FaceId, PolyFace>,
    triangles_for: impl Fn(&PolyFace) -> Result<Vec<T>, ModelError>,
) -> Result<(), ModelError> {
    let shell_faces = partition_shells(faces)?;
    let mut shells = Vec::with_capacity(shell_faces.len());
    for fids in &shell_faces {
        let mut triangles = Vec::new();
        for fid in fids {
            triangles.extend(triangles_for(&faces[fid])?);
        }
        shells.push(triangles);
    }
    let shell_bounds: Vec<Vec<BoundsF64>> = shells
        .iter()
        .map(|tris| tris.iter().map(triangle_aabb_f64).collect())
        .collect();
    let shell_aabbs: Vec<BoundsF64> = shell_bounds.iter().map(|b| merge_bounds(b)).collect();
    let mut work = 0;
    for (i, triangles) in shells.iter().enumerate() {
        let anchor = &triangles[0][0];
        let anchor_f64 = point_f64(anchor);
        let mut nesting = 0;
        for (j, other) in shells.iter().enumerate() {
            if i == j {
                continue;
            }
            if let (Some(pf), Some((slo, shi))) = (anchor_f64, shell_aabbs[j])
                && point_outside_aabb(pf, slo, shi)
            {
                continue;
            }
            if inside(anchor, anchor_f64, other, &shell_bounds[j], &mut work)? {
                nesting += 1;
            }
        }
        let volume = triangles
            .iter()
            .map(|[a, b, c]| dot(&sub(a, anchor), &cross(&sub(b, anchor), &sub(c, anchor))))
            .sum::<I>();
        if volume.is_zero() || volume.is_positive() != (nesting % 2 == 0) {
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
