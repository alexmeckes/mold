//! Bounded CPU diagnostics on represented part surfaces placed using f64 arithmetic.
//! Distances are approximate; exact predicates classify contacts and parity containment.
use super::*;
pub const MAX_PAIRS: usize = 128;
pub const MAX_TRIANGLE_PAIRS: usize = 2_000_000;
pub const MAX_TRIANGLES_PER_PART: usize = 2048;
pub const MAX_CONTAINMENT_WORK: usize = 2_000_000;
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Pair {
    pub first: String,
    pub second: String,
    pub minimum_clearance: f64,
}
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub pairs: Vec<Pair>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Classification {
    Separated,
    SurfaceContact,
    Containment,
    Indeterminate,
}
#[derive(Clone, Debug, PartialEq, Serialize, schemars::JsonSchema)]
pub struct Witness {
    pub instance: String,
    pub face: FaceId,
    /// Index in the deterministic whole-part triangulation, scoped to this assembly.
    pub triangle: usize,
}
#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct PairReport {
    pub first: String,
    pub second: String,
    pub minimum_clearance: f64,
    pub minimum_surface_distance: f64,
    pub distance_approximate: bool,
    /// Conservative numerical comparison guard, not a certified distance error bound.
    pub comparison_guard: f64,
    pub classification: Classification,
    /// None means numerical ambiguity or unsupported solid interpretation.
    pub clearance_pass: Option<bool>,
    pub witnesses: [Witness; 2],
    pub contact_kind: Option<spatial::IntersectionKind>,
    pub first_inside_second: Option<bool>,
    pub second_inside_first: Option<bool>,
    pub diagnostic: String,
}
#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct Report {
    pub executor: String,
    pub all_clear: bool,
    pub pairs: Vec<PairReport>,
    pub triangle_pairs_tested: usize,
    pub containment_triangle_tests: usize,
}
struct Surface {
    triangles: Vec<[[f64; 3]; 3]>,
    bounds: Vec<([f64; 3], [f64; 3])>,
    faces: Vec<FaceId>,
    solid: bool,
}
fn triangle_bounds(tri: &[[f64; 3]; 3]) -> ([f64; 3], [f64; 3]) {
    let mut lo = tri[0];
    let mut hi = tri[0];
    for p in &tri[1..] {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (lo, hi)
}
fn aabb_separated(a: &([f64; 3], [f64; 3]), b: &([f64; 3], [f64; 3])) -> bool {
    (0..3).any(|k| a.1[k] < b.0[k] || b.1[k] < a.0[k])
}
fn aabb_distance_lb(a: &([f64; 3], [f64; 3]), b: &([f64; 3], [f64; 3])) -> f64 {
    let dx = (a.0[0] - b.1[0]).max(b.0[0] - a.1[0]).max(0.0);
    let dy = (a.0[1] - b.1[1]).max(b.0[1] - a.1[1]).max(0.0);
    let dz = (a.0[2] - b.1[2]).max(b.0[2] - a.1[2]).max(0.0);
    dx.hypot(dy).hypot(dz)
}
fn bounds_disjoint(a: &Surface, b: &Surface) -> bool {
    (0..3).any(|k| {
        let bounds = |s: &Surface| {
            s.bounds
                .iter()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), (lo, hi)| {
                    (l.min(lo[k]), h.max(hi[k]))
                })
        };
        let (al, ah) = bounds(a);
        let (bl, bh) = bounds(b);
        ah < bl || bh < al
    })
}
fn distance(a: [[f64; 3]; 3], b: [[f64; 3]; 3]) -> (f64, bool) {
    let mut best = f64::INFINITY;
    let mut fallback = false;
    for (first, second) in [(a, b), (b, a)] {
        for p in first {
            match spatial::point_triangle_distance64(second, p) {
                Some(distance) => best = best.min(distance),
                None => fallback = true,
            }
        }
    }
    for i in 0..3 {
        for j in 0..3 {
            let (distance, ambiguous) =
                spatial::segment_distance64(a[i], a[(i + 1) % 3], b[j], b[(j + 1) % 3]);
            best = best.min(distance);
            fallback |= ambiguous;
        }
    }
    if !best.is_finite() {
        // Preserve a finite diagnostic upper estimate if scalar metric
        // conversion fails for every candidate; fallback forbids a pass.
        best = (0..3).fold(0_f64, |distance, k| distance.hypot(a[0][k] - b[0][k]));
        fallback = true;
    }
    (best, fallback)
}
fn any_inside(a: &Surface, b: &Surface, work: &mut usize) -> Option<bool> {
    if !b.solid {
        return None;
    }
    // Every represented vertex is tested: disconnected shells cannot hide behind
    // a single representative from a different component.
    let points = a
        .triangles
        .iter()
        .flatten()
        .map(|p| p.map(f64::to_bits))
        .collect::<BTreeSet<_>>();
    for p in points {
        match spatial::inside64(
            p.map(f64::from_bits),
            &b.triangles,
            work,
            MAX_CONTAINMENT_WORK,
        ) {
            Some(true) => return Some(true),
            Some(false) => {}
            None => return None,
        }
    }
    Some(false)
}
/// Read-only inspection. All pair and preparation bounds are preflighted before
/// triangulation/exact pairwork; no mesh or frame is mutated.
pub fn inspect(output: &assembly::Output, params: &Params) -> Result<Report, ModelError> {
    if params.pairs.is_empty() || params.pairs.len() > MAX_PAIRS {
        return Err(invalid("assembly clearance requires 1..128 explicit pairs"));
    }
    let input_entities = output
        .parts
        .values()
        .try_fold(0usize, |n, p| {
            n.checked_add(p.mesh.vertices.len())?
                .checked_add(p.mesh.faces.len())?
                .checked_add(p.mesh.edges.len())
        })
        .ok_or_else(|| unsupported("assembly clearance input entity budget"))?;
    if input_entities > 131_072 {
        return Err(unsupported("assembly clearance input entity budget 131072"));
    }
    let instances = output
        .instances
        .iter()
        .map(|i| (i.name.as_str(), i))
        .collect::<BTreeMap<_, _>>();
    let mut unique = BTreeSet::new();
    let mut used = BTreeSet::new();
    let mut counts = BTreeMap::new();
    for p in &params.pairs {
        if !p.minimum_clearance.is_finite() || p.minimum_clearance < 0. || p.first == p.second {
            return Err(invalid(
                "clearance requires distinct named instances and finite nonnegative minimum",
            ));
        }
        let mut names = [p.first.as_str(), p.second.as_str()];
        names.sort();
        if !unique.insert(names) {
            return Err(invalid("duplicate unordered assembly clearance pair"));
        }
        for name in names {
            let i = instances
                .get(name)
                .ok_or_else(|| invalid("unknown clearance instance"))?;
            let part = output
                .parts
                .get(&i.part)
                .ok_or_else(|| invalid("missing clearance part"))?;
            used.insert(name);
            // Polygon with holes: each hole contributes two bridge corners.
            let mut count = 0usize;
            for f in part.mesh.faces.values() {
                let n = f
                    .vertices
                    .len()
                    .checked_add(2 * f.hole_starts.len())
                    .ok_or_else(|| unsupported("clearance topology budget"))?;
                count = count
                    .checked_add(n.saturating_sub(2))
                    .ok_or_else(|| unsupported("clearance triangle budget"))?;
            }
            if count == 0 || count > MAX_TRIANGLES_PER_PART {
                return Err(unsupported("clearance part triangle budget 2048"));
            }
            counts.insert(name, count);
        }
    }
    let pairwork = params
        .pairs
        .iter()
        .try_fold(0usize, |n, p| {
            n.checked_add(counts[p.first.as_str()] * counts[p.second.as_str()])
        })
        .ok_or_else(|| unsupported("clearance pair budget"))?;
    let prepwork = used.iter().map(|n| counts[n] * counts[n]).sum::<usize>();
    if pairwork > MAX_TRIANGLE_PAIRS || prepwork > MAX_TRIANGLE_PAIRS {
        return Err(unsupported(
            "clearance total triangle pair/preparation budget 2000000",
        ));
    }
    assembly::validate_output(output)?;
    let mut surfaces = BTreeMap::new();
    for name in used {
        let i = instances[name];
        let part = &output.parts[&i.part];
        let t = triangulate(&part.mesh)?;
        let triangles = t
            .mesh
            .triangles
            .iter()
            .map(|tri| {
                tri.map(|v| {
                    let p = t.mesh.positions[v as usize];
                    std::array::from_fn(|k| {
                        i.frame.translation[k] as f64
                            + (0..3)
                                .map(|j| i.frame.rotation[k][j] as f64 * p[j] as f64)
                                .sum::<f64>()
                    })
                })
            })
            .collect::<Vec<_>>();
        if triangles.iter().any(|t| !spatial::nondegenerate64(*t)) {
            return Err(unsupported(
                "assembly clearance placement collapses a triangle in represented f64 coordinates",
            ));
        }
        let bounds: Vec<([f64; 3], [f64; 3])> = triangles.iter().map(triangle_bounds).collect();
        // Local certification alone is insufficient: at a large world origin,
        // f64 rounding can bring disjoint shell faces into contact without
        // degenerating any individual triangle. Audit the represented world
        // surface while allowing only its original shared vertex/edge simplex.
        for first in 0..triangles.len() {
            for second in (first + 1)..triangles.len() {
                if aabb_separated(&bounds[first], &bounds[second]) {
                    continue;
                }
                let ids = |index: usize| t.mesh.triangles[index].map(|v| t.vertex_ids[v as usize]);
                if spatial::contact64_with_vertices(
                    triangles[first],
                    triangles[second],
                    &ids(first),
                    &ids(second),
                )
                .is_some()
                {
                    return Err(unsupported(
                        "assembly clearance placed surface self-contact exceeds shared topology",
                    ));
                }
            }
        }
        let solid = solid_orientation::certify(&part.mesh).is_ok()
            && spatial::check_intersections(&part.mesh)?.is_empty();
        surfaces.insert(
            name,
            Surface {
                triangles,
                bounds,
                faces: t.triangle_faces,
                solid,
            },
        );
    }
    let mut report = Report {
        executor: "cpu_diagnostic".into(),
        all_clear: true,
        pairs: vec![],
        triangle_pairs_tested: 0,
        containment_triangle_tests: 0,
    };
    for p in &params.pairs {
        let a = &surfaces[p.first.as_str()];
        let b = &surfaces[p.second.as_str()];
        let mut best = f64::INFINITY;
        let mut witness = [0, 0];
        let mut contact = None;
        let mut fallback = false;
        // Seed a valid upper bound on the minimum distance from the closest-AABB
        // triangle pair so distant triangle pairs can skip exact rational distance
        // evaluation while preserving exact lexicographical witness selection.
        let mut prune_bound = f64::INFINITY;
        if !a.bounds.is_empty() && !b.bounds.is_empty() {
            let mut seed_pair = (0usize, 0usize);
            let mut min_lb = f64::INFINITY;
            for (i, ba) in a.bounds.iter().enumerate() {
                for (j, bb) in b.bounds.iter().enumerate() {
                    let lb = aabb_distance_lb(ba, bb);
                    if lb < min_lb {
                        min_lb = lb;
                        seed_pair = (i, j);
                        if min_lb == 0.0 {
                            break;
                        }
                    }
                }
                if min_lb == 0.0 {
                    break;
                }
            }
            let (seed_dist, _) = distance(a.triangles[seed_pair.0], b.triangles[seed_pair.1]);
            if seed_dist.is_finite() {
                prune_bound = seed_dist;
            }
        }
        for (i, (ta, ba)) in a.triangles.iter().zip(&a.bounds).enumerate() {
            for (j, (tb, bb)) in b.triangles.iter().zip(&b.bounds).enumerate() {
                report.triangle_pairs_tested += 1;
                let hit = if aabb_separated(ba, bb) {
                    None
                } else {
                    spatial::contact64(*ta, *tb)
                };
                if hit.is_some() {
                    if contact.is_none() {
                        contact = hit;
                        witness = [i, j];
                    }
                    best = 0.0;
                    prune_bound = 0.0;
                    continue;
                }
                if prune_bound.is_finite()
                    && aabb_distance_lb(ba, bb) > prune_bound * (1.0 + 1e-9) + 1e-12
                {
                    continue;
                }
                let (d, f) = distance(*ta, *tb);
                fallback |= f;
                if d < best {
                    best = d;
                    prune_bound = prune_bound.min(d);
                    witness = [i, j];
                }
            }
        }
        let scale = a
            .triangles
            .iter()
            .chain(&b.triangles)
            .flatten()
            .flatten()
            .map(|x| x.abs())
            .fold(best.max(p.minimum_clearance), f64::max);
        let guard = scale.max(f64::MIN_POSITIVE) * (128. * f64::EPSILON);
        let disjoint = bounds_disjoint(a, b);
        let (inside_ab, inside_ba) = if contact.is_some() {
            (None, None)
        } else if disjoint {
            (Some(false), Some(false))
        } else {
            (
                any_inside(a, b, &mut report.containment_triangle_tests),
                any_inside(b, a, &mut report.containment_triangle_tests),
            )
        };
        let classification = if contact.is_some() {
            Classification::SurfaceContact
        } else if inside_ab == Some(true) || inside_ba == Some(true) {
            Classification::Containment
        } else if inside_ab.is_none() || inside_ba.is_none() || fallback {
            Classification::Indeterminate
        } else {
            Classification::Separated
        };
        let pass = match classification {
            Classification::SurfaceContact | Classification::Containment => Some(false),
            Classification::Indeterminate => None,
            Classification::Separated => {
                if best - p.minimum_clearance > guard {
                    Some(true)
                } else if p.minimum_clearance - best > guard {
                    Some(false)
                } else {
                    None
                }
            }
        };
        let diagnostic = match classification {
            Classification::SurfaceContact => "exact represented-triangle surface contact",
            Classification::Containment => "exact parity containment in a certified closed part",
            Classification::Indeterminate => "open/unsupported solid interpretation, ray ambiguity, or distance conversion fallback",
            Classification::Separated => "approximate finite surface distance; threshold within comparison guard remains indeterminate",
        }.into();
        report.all_clear &= pass == Some(true);
        report.pairs.push(PairReport {
            first: p.first.clone(),
            second: p.second.clone(),
            minimum_clearance: p.minimum_clearance,
            minimum_surface_distance: best,
            distance_approximate: true,
            comparison_guard: guard,
            classification,
            clearance_pass: pass,
            witnesses: [
                Witness {
                    instance: p.first.clone(),
                    face: a.faces[witness[0]],
                    triangle: witness[0],
                },
                Witness {
                    instance: p.second.clone(),
                    face: b.faces[witness[1]],
                    triangle: witness[1],
                },
            ],
            contact_kind: contact,
            first_inside_second: inside_ab,
            second_inside_first: inside_ba,
            diagnostic,
        });
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nearly_parallel_skew_edges_keep_interior_distance() {
        let a = [-1e8, 0., 0.];
        let b = [1e8, 0., 0.];
        let c = [-1e8, -1., 1.];
        let d = [1e8, 1., 1.];
        // aa*cc-bb*bb rounds to zero here despite a nonzero cross product.
        assert_eq!(spatial::segment_distance64(a, b, c, d), (1., false));
        let (distance, fallback) = distance([a, b, [-1e8, -0.1, 0.]], [c, d, [-1e8, -0.9, 1.]]);
        assert!(!fallback);
        assert_eq!(distance, 1.);
    }
    #[test]
    fn containment_budget_counter_never_exceeds_limit() {
        let triangles = [[[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]]];
        let mut work = 0;
        assert_eq!(
            spatial::inside64([0.25, 0.25, 1.], &triangles, &mut work, 1),
            Some(false)
        );
        assert_eq!(work, 1);
        assert_eq!(
            spatial::inside64([0.1, 0.2, 1.], &triangles, &mut work, 1),
            None
        );
        assert_eq!(work, 1);
    }
    #[test]
    fn nonzero_squared_metric_underflow_is_explicit() {
        assert_eq!(
            spatial::point_triangle_distance64(
                [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
                [0.25, 0.25, 1e-200]
            ),
            None
        );
    }
}
