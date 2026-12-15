//! The cap is authored in an exact rational plane. Publication may move it away
//! from an unrelated source sheet, so the published-mesh audit alone is not a
//! proof that the intended cap is clear. Selected components and unselected
//! geometry have disjoint vertices (checked by `transverse`); all contact here is
//! forbidden, including point/edge tangencies. This supplements ordinary validate.
use super::*;
type Point = [R; 2];
struct Section {
    points: Vec<Point>,
    low: Point,
    high: Point,
}
impl Section {
    fn new(points: Vec<Point>) -> Self {
        Self {
            low: std::array::from_fn(|k| points.iter().map(|p| &p[k]).min().unwrap().clone()),
            high: std::array::from_fn(|k| points.iter().map(|p| &p[k]).max().unwrap().clone()),
            points,
        }
    }
    fn overlaps(&self, other: &Self) -> bool {
        (0..2).all(|k| self.low[k] <= other.high[k] && other.low[k] <= self.high[k])
    }
}
fn orient(a: &Point, b: &Point, p: &Point) -> Result<R, ModelError> {
    bounded((&b[0] - &a[0]) * (&p[1] - &a[1]) - (&b[1] - &a[1]) * (&p[0] - &a[0]))
}
fn on_segment(a: &Point, b: &Point, p: &Point) -> bool {
    (0..2).all(|k| (a[k] <= p[k] && p[k] <= b[k]) || (b[k] <= p[k] && p[k] <= a[k]))
}
fn opposite(a: &R, b: &R) -> bool {
    (a.is_positive() && b.is_negative()) || (a.is_negative() && b.is_positive())
}
fn segments(a: &Point, b: &Point, c: &Point, d: &Point) -> Result<bool, ModelError> {
    let ab_c = orient(a, b, c)?;
    let ab_d = orient(a, b, d)?;
    let cd_a = orient(c, d, a)?;
    let cd_b = orient(c, d, b)?;
    Ok((opposite(&ab_c, &ab_d) && opposite(&cd_a, &cd_b))
        || (ab_c.is_zero() && on_segment(a, b, c))
        || (ab_d.is_zero() && on_segment(a, b, d))
        || (cd_a.is_zero() && on_segment(c, d, a))
        || (cd_b.is_zero() && on_segment(c, d, b)))
}
fn in_triangle(p: &Point, triangle: &[Point]) -> Result<bool, ModelError> {
    let signs = [
        orient(&triangle[0], &triangle[1], p)?,
        orient(&triangle[1], &triangle[2], p)?,
        orient(&triangle[2], &triangle[0], p)?,
    ];
    Ok(!signs.iter().any(R::is_positive) || !signs.iter().any(R::is_negative))
}
fn contact(section: &Section, cap: &Section) -> Result<bool, ModelError> {
    if !section.overlaps(cap) {
        return Ok(false);
    }
    for p in &section.points {
        if in_triangle(p, &cap.points)? {
            return Ok(true);
        }
    }
    if section.points.len() == 3 {
        for p in &cap.points {
            if in_triangle(p, &section.points)? {
                return Ok(true);
            }
        }
    }
    // One point was handled above. For a segment one directed edge suffices;
    // for a coplanar triangle all three edges are necessary.
    let edges = match section.points.len() {
        1 => 0,
        2 => 1,
        _ => 3,
    };
    for i in 0..edges {
        for j in 0..3 {
            if segments(
                &section.points[i],
                &section.points[(i + 1) % section.points.len()],
                &cap.points[j],
                &cap.points[(j + 1) % 3],
            )? {
                return Ok(true);
            }
        }
    }
    Ok(false)
}
pub(super) fn audit(
    source: &PolyMesh,
    selected: &[FaceId],
    ideal: &precise::PreciseMeshV1,
    caps: &BTreeSet<FaceId>,
    targets: &BTreeMap<VertexId, [R; 3]>,
    plane: &Plane,
) -> Result<(), ModelError> {
    audit_with_work(source, selected, ideal, caps, targets, plane, &mut 0)
}
pub(super) fn audit_with_work(
    source: &PolyMesh,
    selected: &[FaceId],
    ideal: &precise::PreciseMeshV1,
    caps: &BTreeSet<FaceId>,
    targets: &BTreeMap<VertexId, [R; 3]>,
    plane: &Plane,
    work: &mut usize,
) -> Result<(), ModelError> {
    if caps.is_empty() || selected.len() == source.faces.len() {
        return Ok(());
    }
    let selected = selected.iter().copied().collect::<BTreeSet<_>>();
    let normal = plane.normal.map(r);
    let offset = bounded((0..3).map(|k| &normal[k] * r(plane.origin[k])).sum())?;
    // Dropping a nonzero normal component is injective on this plane. Use the
    // largest component, with stable axis ties; no normalized f64 frame is used.
    let drop = (0..3)
        .max_by(|&a, &b| plane.normal[a].abs().total_cmp(&plane.normal[b].abs()))
        .unwrap();
    let axes = (0..3).filter(|&k| k != drop).collect::<Vec<_>>();
    let project = |p: &[R; 3]| [p[axes[0]].clone(), p[axes[1]].clone()];
    let mut sections = Vec::new();
    for (&id, face) in &source.faces {
        if selected.contains(&id) {
            continue;
        }
        for triangle in face_triangles(source, face)? {
            let points =
                triangle.map(|i| source.vertices[&face.vertices[i]].map(|x| r(f64::from(x))));
            let distances = points
                .iter()
                .map(|p| bounded((0..3).map(|k| &normal[k] * &p[k]).sum::<R>() - &offset))
                .collect::<Result<Vec<_>, _>>()?;
            if distances.iter().all(R::is_positive) || distances.iter().all(R::is_negative) {
                continue;
            }
            let mut section = Vec::new();
            for i in 0..3 {
                if distances[i].is_zero() {
                    section.push(project(&points[i]));
                }
                let j = (i + 1) % 3;
                if opposite(&distances[i], &distances[j]) {
                    let t = bounded(&distances[i] / (&distances[i] - &distances[j]))?;
                    let point = axes
                        .iter()
                        .map(|&k| bounded(&points[i][k] + &t * (&points[j][k] - &points[i][k])))
                        .collect::<Result<Vec<_>, _>>()?;
                    section.push([point[0].clone(), point[1].clone()]);
                }
            }
            // At most three points: a transverse segment, a tangent point/edge,
            // or the complete coplanar source triangle. A triangle's cyclic
            // order is retained when coplanar; segment order is immaterial.
            if !section.is_empty() {
                sections.push(Section::new(section));
            }
        }
    }
    if sections.is_empty() {
        return Ok(());
    }
    for id in caps {
        let face = &ideal.faces[id];
        for triangle in precise::face_indices(ideal, face)? {
            let points = triangle
                .map(|i| {
                    targets.get(&face.vertices[i]).cloned().ok_or_else(|| {
                        unsupported("ordinary plane trim exact cap is missing a rational target")
                    })
                })
                .into_iter()
                .collect::<Result<Vec<_>, _>>()?;
            let cap = Section::new(points.iter().map(project).collect());
            if orient(&cap.points[0], &cap.points[1], &cap.points[2])?.is_zero() {
                return Err(unsupported(
                    "ordinary plane trim exact cap triangle is degenerate",
                ));
            }
            for section in &sections {
                *work += 1;
                if *work > 4_000_000 {
                    return Err(unsupported(
                        "ordinary plane trim exact cap contact exceeds 4000000 pair bound",
                    ));
                }
                if contact(section, &cap)? {
                    return Err(unsupported(
                        "ordinary plane trim exact cap contacts unselected source geometry",
                    ));
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_pair_budget_includes_the_next_cap_without_resetting() {
        let mut source = PolyMesh::default();
        let mut make = |points: [[f32; 3]; 3]| {
            let vertices = points.map(|p| add_vertex(&mut source, p).unwrap());
            add_face(&mut source, vertices.to_vec(), vec![[0., 0.]; 3], 0).unwrap()
        };
        let selected = make([[0., 0., 1.], [1., 0., 1.], [0., 1., 1.]]);
        make([[10., 10., 0.], [11., 10., 0.], [10., 11., 0.]]);
        let mut cap = PolyMesh::default();
        let vertices =
            [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]].map(|p| add_vertex(&mut cap, p).unwrap());
        let face = add_face(&mut cap, vertices.to_vec(), vec![[0., 0.]; 3], 0).unwrap();
        let targets = cap
            .vertices
            .iter()
            .map(|(&id, p)| (id, p.map(|v| r(f64::from(v)))))
            .collect();
        let ideal = precise::PreciseMeshV1::from(&cap);
        let caps = BTreeSet::from([face]);
        let plane = Plane {
            origin: [0.; 3],
            normal: [0., 0., 1.],
        };
        let mut work = 3_999_999;
        audit_with_work(
            &source,
            &[selected],
            &ideal,
            &caps,
            &targets,
            &plane,
            &mut work,
        )
        .unwrap();
        assert_eq!(work, 4_000_000);
        let error = audit_with_work(
            &source,
            &[selected],
            &ideal,
            &caps,
            &targets,
            &plane,
            &mut work,
        )
        .unwrap_err();
        assert!(error.to_string().contains("4000000 pair bound"));
        assert_eq!(work, 4_000_001);
        // A standalone trim starts with its original fresh budget.
        audit(&source, &[selected], &ideal, &caps, &targets, &plane).unwrap();
    }
}
