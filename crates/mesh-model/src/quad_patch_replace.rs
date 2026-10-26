//! Mixed-face disk replacement with authored all-quad connectivity and a bounded
//! bidirectional surface-distance audit. Topology is never inferred.
use super::*;
use num_rational::BigRational as R;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct QuadPatchReplaceParams {
    pub boundary_anchor: [f32; 3],
    pub anchor_tolerance: f32,
    pub interior_points: Vec<[f32; 3]>,
    pub topology: quad_junction::QuadJunctionTopology,
    /// Conservative bidirectional distance bound between the represented source
    /// and replacement triangle surfaces. Difficult bounds reject at a fixed
    /// subdivision/work budget instead of silently degrading to sample checks.
    pub max_distance: f32,
    #[serde(default)]
    pub reference: Option<character_topology::ReferenceSurface>,
}

/// Replace a manifold disk of triangles, quads and simple polygons. Every boundary
/// sample and outside face stays exact. Source interiors retire; authored guides
/// supply all new vertices. A single authored quad can have no interior guides.
pub fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    params: &QuadPatchReplaceParams,
) -> Result<OperationPlan, ModelError> {
    if !params.max_distance.is_finite() || params.max_distance <= 0. || params.max_distance > 1e6 {
        return Err(invalid(
            "quad patch replacement max_distance must be in (0,1e6]",
        ));
    }
    let plan = quad_junction::build_disk(
        source,
        faces,
        &quad_junction::QuadJunctionPatch {
            boundary_anchor: params.boundary_anchor,
            anchor_tolerance: params.anchor_tolerance,
            interior_points: params.interior_points.clone(),
            topology: params.topology.clone(),
            reference: params.reference.clone(),
        },
        true,
    )?;
    audit_distance(
        source,
        faces,
        &plan.topology,
        &plan.output_roles["patch"],
        params.max_distance,
    )?;
    Ok(plan)
}

/// Conservative represented triangle-surface bound, shared by local topology edits.
pub(crate) fn audit_distance(
    source: &PolyMesh,
    faces: &[FaceId],
    candidate: &PolyMesh,
    output: &[FaceId],
    max_distance: f32,
) -> Result<(), ModelError> {
    let before = triangles(source, faces)?;
    let after = triangles(candidate, output)?;
    let limit = R::from_float(f64::from(max_distance)).unwrap();
    let limit_squared = &limit * &limit;
    let mut work = 0;
    bound_direction(&before, &after, &limit_squared, &mut work)?;
    bound_direction(&after, &before, &limit_squared, &mut work)?;
    Ok(())
}

type Point = [R; 3];
type Triangle = [Point; 3];

/// The same exact surface-distance certificate for explicitly triangulated f64
/// surfaces. Callers supply triangles from validated precise faces, never an f32
/// proxy. The legacy triangle, work and subdivision budgets apply unchanged.
pub(crate) fn audit_precise_triangles(
    before: &[[[f64; 3]; 3]],
    after: &[[[f64; 3]; 3]],
    max_distance: f64,
) -> Result<(), ModelError> {
    if !max_distance.is_finite() || max_distance <= 0. || max_distance > 1e6 {
        return Err(invalid("precise surface max_distance must be in (0,1e6]"));
    }
    let convert = |triangles: &[[[f64; 3]; 3]]| -> Result<Vec<Triangle>, ModelError> {
        if triangles.is_empty() || triangles.len() > 2048 {
            return Err(unsupported(
                "precise surface distance requires 1..2048 source/output triangles",
            ));
        }
        triangles.iter().map(|triangle| {
            if triangle.iter().flatten().any(|x| !x.is_finite()) {
                return Err(invalid("precise surface distance requires finite coordinates"));
            }
            let triangle = triangle.map(|p| p.map(|x| R::from_float(x).unwrap()));
            let normal = cross_exact(
                &difference(&triangle[1], &triangle[0]),
                &difference(&triangle[2], &triangle[0]),
            );
            if dot_exact(&normal, &normal) == zero() {
                return Err(unsupported(
                    "quad patch replacement distance surface contains an exactly degenerate triangle",
                ));
            }
            Ok(triangle)
        }).collect()
    };
    let before = convert(before)?;
    let after = convert(after)?;
    let limit = R::from_float(max_distance).unwrap();
    let limit_squared = &limit * &limit;
    let mut work = 0;
    bound_direction(&before, &after, &limit_squared, &mut work)?;
    bound_direction(&after, &before, &limit_squared, &mut work)
}

fn triangles(mesh: &PolyMesh, ids: &[FaceId]) -> Result<Vec<Triangle>, ModelError> {
    let mut result = vec![];
    for id in ids {
        let f = &mesh.faces[id];
        for t in face_triangles(mesh, f)? {
            let triangle = t.map(|i| {
                mesh.vertices[&f.vertices[i]].map(|x| R::from_float(f64::from(x)).unwrap())
            });
            let normal = cross_exact(
                &difference(&triangle[1], &triangle[0]),
                &difference(&triangle[2], &triangle[0]),
            );
            if dot_exact(&normal, &normal) == zero() {
                return Err(unsupported(
                    "quad patch replacement distance surface contains an exactly degenerate triangle",
                ));
            }
            result.push(triangle);
            if result.len() > 2048 {
                return Err(unsupported(
                    "quad patch replacement supports at most 2048 source/output triangles",
                ));
            }
        }
    }
    Ok(result)
}

// Distance to a convex triangle is convex. Bounding the three vertices by one
// target triangle bounds their complete convex hull. Subdivision tightens this
// conservative certificate when a triangle crosses the target tessellation.
fn bound_direction(
    source: &[Triangle],
    target: &[Triangle],
    limit_squared: &R,
    work: &mut usize,
) -> Result<(), ModelError> {
    let mut pending = source.iter().cloned().map(|t| (t, 0)).collect::<Vec<_>>();
    while let Some((triangle, depth)) = pending.pop() {
        let mut certified = false;
        let mut vertex_within = [false; 3];
        for other in target {
            *work += 1;
            if *work > 2_000_000 {
                return Err(unsupported(
                    "quad patch replacement distance audit exceeds fixed work budget",
                ));
            }
            let distances = triangle.each_ref().map(|p| distance_squared(p, other));
            let mut all = true;
            for k in 0..3 {
                let within = distances[k] <= *limit_squared;
                vertex_within[k] |= within;
                all &= within;
            }
            if all {
                certified = true;
                break;
            }
        }
        if certified {
            continue;
        }
        if vertex_within.into_iter().any(|within| !within) {
            return Err(unsupported(
                "quad patch replacement exceeds max_distance at an audited triangle vertex",
            ));
        }
        if depth == 8 {
            return Err(unsupported(
                "quad patch replacement cannot certify max_distance within eight audit subdivisions",
            ));
        }
        // This exact midpoint partition covers the complete represented triangle.
        // Rational arithmetic preserves all points, including subdivision points.
        let [a, b, c] = triangle;
        let midpoint = |p: &Point, q: &Point| {
            std::array::from_fn(|k| (&p[k] + &q[k]) / R::from_integer(2.into()))
        };
        let ab = midpoint(&a, &b);
        let bc = midpoint(&b, &c);
        let ca = midpoint(&c, &a);
        pending.extend([
            ([a, ab.clone(), ca.clone()], depth + 1),
            ([ab.clone(), b, bc.clone()], depth + 1),
            ([ca.clone(), bc.clone(), c], depth + 1),
            ([ab, bc, ca], depth + 1),
        ]);
    }
    Ok(())
}

// The projection of p onto a triangle's plane has the same oriented edge
// half-space signs as p itself. Only the squared plane distance requires division.
// Otherwise the closest point lies on a boundary segment. Every decision and
// squared distance uses exact rationals from the supplied binary coordinates.
fn distance_squared(p: &Point, triangle: &Triangle) -> R {
    let [a, b, c] = triangle;
    let n = cross_exact(&difference(b, a), &difference(c, a));
    if (0..3).all(|k| {
        dot_exact(
            &cross_exact(
                &difference(&triangle[(k + 1) % 3], &triangle[k]),
                &difference(p, &triangle[k]),
            ),
            &n,
        ) >= zero()
    }) {
        let height = dot_exact(&difference(p, a), &n);
        return &height * &height / dot_exact(&n, &n);
    }
    (0..3)
        .map(|i| {
            let a = &triangle[i];
            let b = &triangle[(i + 1) % 3];
            let e = difference(b, a);
            let w = difference(p, a);
            let projection = dot_exact(&w, &e);
            let length_squared = dot_exact(&e, &e);
            if projection <= zero() {
                dot_exact(&w, &w)
            } else if projection >= length_squared {
                let v = difference(p, b);
                dot_exact(&v, &v)
            } else {
                dot_exact(&w, &w) - &projection * &projection / length_squared
            }
        })
        .min()
        .unwrap()
}

fn zero() -> R {
    R::from_integer(0.into())
}
fn difference(a: &Point, b: &Point) -> Point {
    std::array::from_fn(|k| &a[k] - &b[k])
}
fn dot_exact(a: &Point, b: &Point) -> R {
    (0..3).map(|k| &a[k] * &b[k]).sum()
}
fn cross_exact(a: &Point, b: &Point) -> Point {
    std::array::from_fn(|k| &a[(k + 1) % 3] * &b[(k + 2) % 3] - &a[(k + 2) % 3] * &b[(k + 1) % 3])
}

#[cfg(test)]
mod precise_distance_tests {
    use super::*;

    fn triangle(z: f64) -> [[f64; 3]; 3] {
        [[0., 0., z], [1., 0., z], [0., 1., z]]
    }

    #[test]
    fn precise_distance_resolves_offsets_below_world_f32_spacing() {
        let offset = 2_f64.powi(-30);
        assert_eq!(1.0_f32, (1. + offset) as f32);
        let before = [triangle(1.)];
        let after = [triangle(1. + offset)];
        audit_precise_triangles(&before, &after, offset).unwrap();
        assert!(audit_precise_triangles(&before, &after, offset / 2.).is_err());
    }

    #[test]
    fn precise_distance_audits_both_directions() {
        let before = [triangle(0.)];
        let after = [triangle(0.), triangle(2.)];
        assert!(audit_precise_triangles(&before, &after, 1.).is_err());
        assert!(audit_precise_triangles(&after, &before, 1.).is_err());
    }

    #[test]
    fn precise_distance_rejects_invalid_inputs_and_triangle_budget() {
        let valid = [triangle(0.)];
        for invalid in [
            vec![],
            vec![triangle(f64::NAN)],
            vec![[[0.; 3]; 3]],
            vec![triangle(0.); 2049],
        ] {
            assert!(audit_precise_triangles(&invalid, &valid, 1.).is_err());
            assert!(audit_precise_triangles(&valid, &invalid, 1.).is_err());
        }
        for limit in [0., -1., f64::NAN, f64::INFINITY, 1e6 + 1.] {
            assert!(audit_precise_triangles(&valid, &valid, limit).is_err());
        }
    }
}
