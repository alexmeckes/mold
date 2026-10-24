//! Bounded annuli assembled from authored 1:1 and 2:4 quad sectors.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub first_anchor: [f32; 3],
    pub second_anchor: [f32; 3],
    pub anchor_tolerance: f32,
    /// Start indices in the anchored, aligned coarse loop. Each consumes two
    /// consecutive coarse edges; sectors cannot overlap or cross the anchor.
    /// Empty selects a deterministic evenly distributed arrangement.
    #[serde(default)]
    pub transition_starts: Vec<usize>,
}

fn starts(n: usize, m: usize, authored: &[usize]) -> Result<BTreeSet<usize>, ModelError> {
    if !(4..=64).contains(&n)
        || !(4..=64).contains(&m)
        || n > m
        || m > 2 * n
        || !(m - n).is_multiple_of(2)
    {
        return Err(unsupported(
            "adaptive quad bridge requires same-parity counts in 4..64 with larger <= twice smaller",
        ));
    }
    let count = (m - n) / 2;
    if !authored.is_empty() && authored.len() != count {
        return Err(invalid(
            "adaptive quad bridge needs exactly (larger-smaller)/2 authored transition starts",
        ));
    }
    let values = if authored.is_empty() {
        (0..count).map(|i| i * n / count).collect::<Vec<_>>()
    } else {
        authored.to_vec()
    };
    let set = values.iter().copied().collect::<BTreeSet<_>>();
    if values.len() != count
        || set.len() != count
        || set.iter().any(|&i| i >= n - 1 || set.contains(&(i + 1)))
    {
        return Err(invalid(
            "adaptive quad bridge needs exactly (larger-smaller)/2 distinct nonoverlapping transition starts in 0..coarse_count-1; sectors cannot cross the anchor",
        ));
    }
    Ok(set)
}

pub(crate) fn build(
    source: &PolyMesh,
    first: &[EdgeId],
    second: &[EdgeId],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    let n = first.len().min(second.len());
    let m = first.len().max(second.len());
    let starts = starts(n, m, &params.transition_starts)?;
    if !params.anchor_tolerance.is_finite()
        || params.anchor_tolerance <= 0.
        || params
            .first_anchor
            .iter()
            .chain(&params.second_anchor)
            .any(|v| !v.is_finite())
    {
        return Err(invalid(
            "adaptive quad bridge requires finite anchors and positive finite tolerance",
        ));
    }
    let generated_faces = if n == m { n } else { n + starts.len() + m };
    let generated_vertices = if n == m { 0 } else { m };
    if source.edges.len() > 32768
        || source.faces.len().saturating_add(generated_faces) > 16384
        || source.vertices.len().saturating_add(generated_vertices) > 65536
    {
        return Err(unsupported("adaptive quad bridge exceeds topology budgets"));
    }
    boundary_extrude::source_budget(source)?;
    let a = quad_transition_bridge::boundary(
        source,
        first,
        quad_transition_bridge::anchor(
            source,
            first,
            params.first_anchor,
            params.anchor_tolerance,
        )?,
    )?;
    let mut b = quad_transition_bridge::boundary(
        source,
        second,
        quad_transition_bridge::anchor(
            source,
            second,
            params.second_anchor,
            params.anchor_tolerance,
        )?,
    )?;
    b.vertices[1..].reverse();
    if a.vertices.iter().any(|v| b.vertices.contains(v)) {
        return Err(invalid(
            "adaptive quad bridge requires disjoint endpoint loops",
        ));
    }
    let parents = a
        .owners
        .values()
        .chain(b.owners.values())
        .copied()
        .collect::<BTreeSet<_>>();
    let mut fields = quad_transition_bridge::fields(source, &parents)?;
    let mut mesh = source.clone();
    let mut precise = BTreeMap::new();
    let mut inserted = vec![];
    let mut coarse_poles = vec![];
    let mut fine_poles = vec![];
    let quads = if n == m {
        quad_transition_bridge::template(&a.vertices, &b.vertices)?
    } else {
        let (coarse, fine, reverse) = if first.len() < second.len() {
            (&a.vertices, &b.vertices, true)
        } else {
            (&b.vertices, &a.vertices, false)
        };
        // Each entry maps a fine-ring vertex to a coarse edge interpolation
        // and a rail fraction. Sector endpoints share exactly one sample.
        let mut mapping = vec![];
        let mut sectors = vec![];
        let mut i = 0;
        while i < n {
            let j = mapping.len();
            if starts.contains(&i) {
                sectors.push((i, j, true));
                mapping.extend([
                    (i, 0., 0.5),
                    (i, 0.5, 0.5),
                    (i + 1, 0., 0.625),
                    (i + 1, 0.5, 0.5),
                ]);
                i += 2;
            } else {
                sectors.push((i, j, false));
                mapping.push((i, 0., 0.5));
                i += 1;
            }
        }
        debug_assert_eq!(mapping.len(), m);
        for (j, &(i, u, t)) in mapping.iter().enumerate() {
            let p = source.vertices[&coarse[i]].map(f64::from);
            let q = source.vertices[&coarse[(i + 1) % n]].map(f64::from);
            let f = source.vertices[&fine[j]].map(f64::from);
            let target = std::array::from_fn(|axis| {
                let base = p[axis] + (q[axis] - p[axis]) * u;
                base + (f[axis] - base) * t
            });
            let id = add_vertex(&mut mesh, boundary_extrude::represented(target, 1e30)?)?;
            precise.insert(id, target);
            inserted.push(id);
            if !fields.colors.is_empty() {
                let values = [
                    fields.colors[&coarse[i]],
                    fields.colors[&coarse[(i + 1) % n]],
                    fields.colors[&fine[j]],
                ];
                let color = boundary_resample::interpolate(
                    &values,
                    &[(0, (1. - u) * (1. - t)), (1, u * (1. - t)), (2, t)],
                )?;
                fields.colors.insert(id, color);
            }
        }
        let mut quads = vec![];
        for (i, j, transition) in sectors {
            let c0 = coarse[i];
            let c1 = coarse[(i + 1) % n];
            let f0 = inserted[j];
            let f1 = inserted[(j + 1) % m];
            let faces = if transition {
                let c2 = coarse[(i + 2) % n];
                let f2 = inserted[(j + 2) % m];
                let f3 = inserted[(j + 3) % m];
                let f4 = inserted[(j + 4) % m];
                coarse_poles.push(c1);
                fine_poles.push(f2);
                vec![[c0, c1, f1, f0], [c1, f3, f2, f1], [c1, c2, f4, f3]]
            } else {
                vec![[c0, c1, f1, f0]]
            };
            for mut face in faces {
                if reverse {
                    face.reverse();
                }
                quads.push(face);
            }
        }
        quads.extend(if reverse {
            quad_transition_bridge::template(&inserted, fine)?
        } else {
            quad_transition_bridge::template(fine, &inserted)?
        });
        quads
    };
    let faces = quad_transition_bridge::append(&mut mesh, quads, &fields)?;
    quad_transition_bridge::audit(&mesh, &precise, &faces)?;
    quad_transition_bridge::generated_seams(source, &mut mesh)?;
    let provenance = faces
        .iter()
        .map(|&id| (id, parents.iter().copied().collect()))
        .collect();
    let mut plan = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([("faces".into(), faces.clone()), ("bridge".into(), faces)]),
        provenance,
    )?;
    plan.vertex_roles.insert("first".into(), a.vertices);
    plan.vertex_roles.insert("second".into(), b.vertices);
    plan.vertex_roles
        .insert("inserted".into(), inserted.clone());
    plan.vertex_roles.insert("transition".into(), inserted);
    plan.vertex_roles
        .insert("coarse_poles".into(), coarse_poles);
    plan.vertex_roles.insert("fine_poles".into(), fine_poles);
    boundary_extrude::install_edge_role(&mut plan, "first", &a.policies.keys().copied().collect());
    boundary_extrude::install_edge_role(&mut plan, "second", &b.policies.keys().copied().collect());
    Ok(plan)
}
