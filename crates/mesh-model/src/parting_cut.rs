//! Finite-width parting of complete ordinary closed components. The two trims
//! share an allocator and one global publication proof; the middle is discarded.
use super::*;
use num_rational::BigRational as R;
use num_traits::{Signed, Zero};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params<T = f64> {
    pub plane: plane_trim::Plane<T>,
    pub kerf_width: T,
    pub negative_material: u32,
    pub positive_material: u32,
    /// Exact L-infinity error from rational intersections to published f32.
    pub max_rounding_error: T,
}
fn r(x: f64) -> R {
    R::from_float(x).expect("validated finite parting coordinate")
}
fn bounded(x: R) -> Result<R, ModelError> {
    if x.numer().bits() > 4096 || x.denom().bits() > 4096 {
        Err(unsupported(
            "ordinary parting cut exceeds 4096-bit exact arithmetic",
        ))
    } else {
        Ok(x)
    }
}
fn projection(n: &[R; 3], p: &[R; 3]) -> Result<R, ModelError> {
    bounded((0..3).map(|k| &n[k] * &p[k]).sum())
}
// Retain the authored normal exactly. Move the origin only on its largest
// component: independently rounded XYZ shifts need not define the same plane.
// A rational squared test certifies the physical width without a floating sqrt
// in the predicate. Normal reversal swaps the two constructed physical planes.
fn trim_params(params: &Params) -> Result<[plane_trim::Params; 2], ModelError> {
    let p = &params.plane;
    if p.origin.iter().chain(&p.normal).any(|x| !x.is_finite())
        || p.normal == [0.; 3]
        || !params.kerf_width.is_finite()
        || params.kerf_width <= 0.
        || !params.max_rounding_error.is_finite()
        || params.max_rounding_error < 0.
    {
        return Err(invalid(
            "ordinary parting cut requires finite plane, nonzero normal, positive finite kerf_width and nonnegative finite max_rounding_error",
        ));
    }
    let axis = (0..3)
        .max_by(|&a, &b| p.normal[a].abs().total_cmp(&p.normal[b].abs()))
        .unwrap();
    let m = p.normal[axis].abs();
    let u = p.normal.map(|x| x / m);
    let shift = (params.kerf_width * 0.5) * u[0].hypot(u[1]).hypot(u[2]);
    if !shift.is_finite() || shift <= 0. {
        return Err(unsupported(
            "ordinary parting cut kerf planes are unresolved",
        ));
    }
    let shift = shift.copysign(p.normal[axis]);
    let mut planes = [p.clone(), p.clone()];
    planes[0].origin[axis] -= shift;
    planes[1].origin[axis] += shift;
    if planes.iter().flat_map(|p| p.origin).any(|x| !x.is_finite()) {
        return Err(unsupported(
            "ordinary parting cut kerf planes exceed finite binary64",
        ));
    }
    let n = p.normal.map(r);
    let d = projection(
        &n,
        &std::array::from_fn(|k| r(planes[1].origin[k]) - r(planes[0].origin[k])),
    )?;
    let n2 = projection(&n, &n)?;
    let w = r(params.kerf_width);
    let epsilon = r(1e-12);
    let lower = R::from_integer(1.into()) - &epsilon;
    let upper = R::from_integer(1.into()) + epsilon;
    let offsets = [
        projection(
            &n,
            &std::array::from_fn(|k| r(p.origin[k]) - r(planes[0].origin[k])),
        )?,
        projection(
            &n,
            &std::array::from_fn(|k| r(planes[1].origin[k]) - r(p.origin[k])),
        )?,
    ];
    let half = &w / r(2.);
    // Width alone cannot prove centering when the two origin additions round
    // differently. Certify each signed offset independently as well.
    for (distance, expected) in [
        (d, w.clone()),
        (offsets[0].clone(), half.clone()),
        (offsets[1].clone(), half),
    ] {
        let square = bounded(&expected * &expected * &n2)?;
        let d2 = bounded(&distance * &distance)?;
        if !distance.is_positive()
            || d2 < bounded(&square * &lower * &lower)?
            || d2 > bounded(square * &upper * &upper)?
        {
            return Err(unsupported(
                "ordinary parting cut constructed physical offset or width exceeds relative 1e-12 bound",
            ));
        }
    }
    Ok([
        plane_trim::Params {
            plane: planes[0].clone(),
            keep: plane_trim::KeepSide::Negative,
            cap: true,
            material: params.negative_material,
            max_rounding_error: params.max_rounding_error,
        },
        plane_trim::Params {
            plane: planes[1].clone(),
            keep: plane_trim::KeepSide::Positive,
            cap: true,
            material: params.positive_material,
            max_rounding_error: params.max_rounding_error,
        },
    ])
}
fn same_edge(a: &PolyEdge, b: &PolyEdge) -> bool {
    a.vertices == b.vertices && a.seam == b.seam && a.crease.to_bits() == b.crease.to_bits()
}
fn append_half(mesh: &mut PolyMesh, half: &OperationPlan) -> Result<(), ModelError> {
    for id in &half.output_roles["faces"] {
        let face = &half.topology.faces[id];
        if mesh.faces.insert(*id, face.clone()).is_some() {
            return Err(invalid("ordinary parting cut face identity collision"));
        }
        for v in &face.vertices {
            let point = half.topology.vertices[v];
            if mesh
                .vertices
                .insert(*v, point)
                .is_some_and(|old| old.map(f32::to_bits) != point.map(f32::to_bits))
            {
                return Err(invalid("ordinary parting cut vertex identity collision"));
            }
        }
        if let Some(field) = half.topology.game_attributes.uv1.get(id) {
            mesh.game_attributes.uv1.insert(*id, field.clone());
        }
        if let Some(field) = half.topology.game_attributes.colors.get(id) {
            mesh.game_attributes.colors.insert(*id, field.clone());
        }
    }
    Ok(())
}
// Certify both conversions against the smaller feature of EITHER half, the
// protected mesh, original source and kerf. Independent trims are insufficient:
// a fine positive cap can invalidate a negative cap's otherwise accepted error.
fn joint_audit(
    source: &PolyMesh,
    mesh: &PolyMesh,
    halves: &[OperationPlan; 2],
    audits: &[plane_trim::ConversionAudit; 2],
    params: &Params,
    cuts: &[plane_trim::Params; 2],
) -> Result<(), ModelError> {
    let precise_scale = audits
        .iter()
        .fold(params.kerf_width, |s, a| s.min(a.precise_scale));
    let published_scale = audits
        .iter()
        .fold(params.kerf_width, |s, a| s.min(a.published_scale));
    let precise_bound = r(precise_scale * 1e-12);
    let published_bound = r(published_scale * 2e-6);
    let own = r(params.max_rounding_error);
    let mut error = R::zero();
    let mut rounded = BTreeMap::<[u32; 3], [R; 3]>::new();
    // Validate all target values first; none are inferred from rounded geometry.
    for audit in audits {
        for (&id, target) in &audit.targets {
            let ideal = audit.ideal.vertices[&id];
            let actual = mesh
                .vertices
                .get(&id)
                .ok_or_else(|| invalid("ordinary parting cut lost exact target"))?;
            for k in 0..3 {
                if bounded((r(ideal[k]) - &target[k]).abs())? > precise_bound
                    || ideal[k].abs() > precise_scale * 1e8
                {
                    return Err(unsupported(
                        "ordinary parting cut binary64 conversion exceeds joint source/result/kerf feature bound",
                    ));
                }
                let e = bounded((r(f64::from(actual[k])) - &target[k]).abs())?;
                if e > own
                    || e > published_bound
                    || f64::from(actual[k]).abs() > published_scale * 1e8
                {
                    return Err(unsupported(
                        "ordinary parting cut binary32 conversion exceeds authored or joint source/result/kerf feature bound",
                    ));
                }
                error = error.max(e);
            }
        }
    }
    for (&id, p) in &mesh.vertices {
        let target = audits
            .iter()
            .find_map(|a| a.targets.get(&id))
            .cloned()
            .or_else(|| source.vertices.get(&id).map(|p| p.map(|x| r(f64::from(x)))))
            .ok_or_else(|| invalid("ordinary parting cut missing target ancestry"))?;
        let bits = p.map(|x| if x == 0. { 0 } else { x.to_bits() });
        if rounded
            .insert(bits, target.clone())
            .is_some_and(|old| old != target)
        {
            return Err(unsupported(
                "ordinary parting cut distinct exact vertices collapse under binary32 conversion",
            ));
        }
    }
    let n = params.plane.normal.map(r);
    let offsets = cuts
        .each_ref()
        .map(|p| projection(&n, &p.plane.origin.map(r)))
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?;
    let mut extrema = Vec::new();
    for (side, half) in halves.iter().enumerate() {
        let vertices = half.output_roles["faces"]
            .iter()
            .flat_map(|id| mesh.faces[id].vertices.iter().copied())
            .collect::<BTreeSet<_>>();
        let mut extreme: Option<R> = None;
        for id in vertices {
            let exact = audits[side]
                .targets
                .get(&id)
                .cloned()
                .unwrap_or_else(|| source.vertices[&id].map(|x| r(f64::from(x))));
            let intended = projection(&n, &exact)?;
            if (side == 0 && intended > offsets[0]) || (side == 1 && intended < offsets[1]) {
                return Err(invalid(
                    "ordinary parting cut target is on the wrong kerf side",
                ));
            }
            let actual = projection(&n, &mesh.vertices[&id].map(|x| r(f64::from(x))))?;
            extreme = Some(extreme.map_or(actual.clone(), |old| {
                if side == 0 {
                    old.max(actual)
                } else {
                    old.min(actual)
                }
            }));
        }
        extrema.push(extreme.ok_or_else(|| invalid("ordinary parting cut empty retained half"))?);
    }
    let gap = bounded(&extrema[1] - &extrema[0])?;
    let intended = bounded(&offsets[1] - &offsets[0])?;
    let allowance = bounded(R::from_integer(2.into()) * n.iter().map(R::abs).sum::<R>() * error)?;
    if !gap.is_positive() || bounded((gap - intended).abs())? > allowance {
        return Err(unsupported(
            "ordinary parting cut published physical gap is unresolved or exceeds conversion error bound",
        ));
    }
    Ok(())
}
pub(crate) fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    let cuts = trim_params(params)?;
    let mut cap_work = 0;
    let (negative, negative_audit) =
        plane_trim::build_audited(source, faces, &cuts[0], &mut cap_work)?;
    // Both cuts read identical source geometry. Only their global allocation
    // highwater differs, so no generated ID can collide when joining the plans.
    let mut positive_source = source.clone();
    positive_source.next_id = negative.topology.next_id;
    let (positive, positive_audit) =
        plane_trim::build_audited(&positive_source, faces, &cuts[1], &mut cap_work)?;
    let halves = [negative, positive];
    let audits = [negative_audit, positive_audit];
    let selected = faces.iter().copied().collect::<BTreeSet<_>>();
    let mut mesh = source.clone();
    mesh.faces.retain(|id, _| !selected.contains(id));
    mesh.game_attributes
        .uv1
        .retain(|id, _| !selected.contains(id));
    mesh.game_attributes
        .colors
        .retain(|id, _| !selected.contains(id));
    for half in &halves {
        append_half(&mut mesh, half)?;
    }
    prune(&mut mesh);
    let pairs = mesh
        .faces
        .values()
        .map(|f| {
            f.boundary_corner_pairs().map(|pairs| {
                pairs
                    .into_iter()
                    .map(|(a, b)| key([f.vertices[a], f.vertices[b]]))
                    .collect::<Vec<_>>()
            })
        })
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .flatten()
        .collect::<BTreeSet<_>>();
    for half in &halves {
        for (&id, edge) in &half.topology.edges {
            if !pairs.contains(&key(edge.vertices)) {
                continue;
            }
            if mesh
                .edges
                .insert(id, edge.clone())
                .is_some_and(|old| !same_edge(&old, edge))
            {
                return Err(invalid("ordinary parting cut edge identity collision"));
            }
        }
    }
    mesh.edges.retain(|_, e| pairs.contains(&key(e.vertices)));
    mesh.next_id = halves[1].topology.next_id;
    if mesh.faces.len() > 16384 || mesh.vertices.len() > 32768 || mesh.edges.len() > 49152 {
        return Err(unsupported(
            "ordinary parting cut result exceeds 16384 faces, 32768 vertices or 49152 edges",
        ));
    }
    // Exact count for ordinary polygons with holes; full validation below proves
    // every retained face realizes its count and keeps the original boundaries.
    let triangles = mesh.faces.values().try_fold(0usize, |sum, f| {
        sum.checked_add(
            f.vertices
                .len()
                .checked_add(f.hole_starts.len().checked_mul(2)?)?
                .checked_sub(2)?,
        )
    });
    if triangles.is_none_or(|n| n > 32768) {
        return Err(unsupported(
            "ordinary parting cut result exceeds 32768 physical triangles",
        ));
    }
    joint_audit(source, &mesh, &halves, &audits, params, &cuts)?;
    merge_vertices::manifold(&mesh)?;
    validate(&mesh)?;
    let negative = halves[0].output_roles["faces"].clone();
    let positive = halves[1].output_roles["faces"].clone();
    let negative_caps = halves[0].output_roles["caps"].clone();
    let positive_caps = halves[1].output_roles["caps"].clone();
    let roles = BTreeMap::from([
        (
            "faces".into(),
            negative.iter().chain(&positive).copied().collect(),
        ),
        ("negative".into(), negative),
        ("positive".into(), positive),
        (
            "caps".into(),
            negative_caps
                .iter()
                .chain(&positive_caps)
                .copied()
                .collect(),
        ),
        ("negative_caps".into(), negative_caps),
        ("positive_caps".into(), positive_caps),
        (
            "untouched".into(),
            source
                .faces
                .keys()
                .filter(|id| !selected.contains(*id))
                .copied()
                .collect(),
        ),
    ]);
    let mut plan = game::explicit_plan(source, mesh, roles)?;
    for half in halves {
        plan.provenance.extend(half.provenance);
    }
    plan.provenance
        .retain(|id, _| plan.topology.faces.contains_key(id));
    plan.literal_positions = true;
    Ok(plan)
}
/// Proven identity-anchored lineage on both retained sides, never cap/ring edges.
/// Uses the same post-validation contract as `plane_trim::edge_descendants`.
pub fn edge_descendants(
    plan: &OperationPlan,
    output: &PolyMesh,
    faces: &[FaceId],
    params: &Params,
    requested: &BTreeSet<EdgeId>,
) -> Result<BTreeMap<EdgeId, Vec<EdgeId>>, ModelError> {
    if requested
        .len()
        .saturating_mul(output.edges.len())
        .saturating_mul(2)
        > 4_000_000
    {
        return Err(unsupported(
            "ordinary parting cut edge ancestry exceeds 4m pair budget",
        ));
    }
    let cuts = trim_params(params)?;
    let mut result = plane_trim::edge_descendants(plan, output, faces, &cuts[0], requested)?;
    for (id, children) in plane_trim::edge_descendants(plan, output, faces, &cuts[1], requested)? {
        let entry = result.entry(id).or_default();
        entry.extend(children);
        entry.sort();
        entry.dedup();
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn centered_offsets_are_certified_independently_from_total_width() {
        let mut p = Params {
            plane: plane_trim::Plane {
                origin: [0., 0., 1.],
                normal: [0., 0., 1.],
            },
            kerf_width: f64::from_bits(0x3f10000000003000),
            negative_material: 1,
            positive_material: 2,
            max_rounding_error: 0.,
        };
        let half = p.kerf_width * 0.5;
        let lower = p.plane.origin[2] - half;
        let upper = p.plane.origin[2] + half;
        let width = r(p.kerf_width);
        // This adversarial translation passes the total-width certificate but
        // its upper physical offset misses the center-relative policy.
        assert!((r(upper) - r(lower) - &width).abs() <= &width * r(1e-12));
        assert!((r(upper) - r(1.) - r(half)).abs() > r(half) * r(1e-12));
        assert!(
            trim_params(&p)
                .unwrap_err()
                .to_string()
                .contains("offset or width")
        );
        p.kerf_width = 1. / 16384.;
        trim_params(&p).unwrap();
        p.plane.origin[2] = 1e30;
        assert!(trim_params(&p).is_err());
    }
}
