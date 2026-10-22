//! Multiple circular corner trims on a convex extruded profile. Longitudinal
//! edges have disjoint endpoints but may share side faces and both end caps.
use super::*;
pub(super) fn apply(
    m: &mut PolyMesh,
    edges: &[EdgeId],
    width: f32,
    segments: u32,
    ancestry: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<BTreeMap<String, Vec<FaceId>>, ModelError> {
    if !(2..=32).contains(&edges.len())
        || edges.iter().collect::<BTreeSet<_>>().len() != edges.len()
    {
        return Err(invalid(
            "prismatic fillet requires 2..32 unique longitudinal edges",
        ));
    }
    if !width.is_finite() || width <= 0. || !(1..=16).contains(&segments) {
        return Err(invalid(
            "prismatic fillet requires positive width and 1..16 segments",
        ));
    }
    let mut endpoints = BTreeSet::new();
    let mut axis = None;
    for id in edges {
        let e = m
            .edges
            .get(id)
            .ok_or_else(|| invalid("unknown prismatic fillet edge"))?;
        if e.vertices.iter().any(|v| !endpoints.insert(*v)) {
            return Err(unsupported(
                "prismatic fillet edges must have disjoint endpoints; spatial 3D corner blending is unsupported",
            ));
        }
        let d = unit(sub(m.vertices[&e.vertices[1]], m.vertices[&e.vertices[0]]))?;
        if let Some(a) = axis {
            if dot(d, a).abs() < 1. - 1e-6 {
                return Err(unsupported("prismatic fillet edges must be parallel"));
            }
        } else {
            axis = Some(d);
        }
    }
    // A convex complete prism has exactly two cap planes normal to the selected
    // longitudinal axis. Every original face is audited as a support plane.
    let axis = axis.unwrap();
    let mut caps = 0;
    for f in m.faces.values() {
        if !f.hole_starts.is_empty() {
            return Err(unsupported(
                "prismatic fillet requires simple convex prism faces",
            ));
        }
        face_projection(m, f)?;
        let n = normal(m, f)?;
        let p = m.vertices[&f.vertices[0]];
        let scale = m
            .vertices
            .values()
            .map(|&v| {
                let d = sub(v, p);
                dot(d, d).sqrt()
            })
            .fold(0., f64::max);
        if m.vertices
            .values()
            .any(|&v| dot(sub(v, p), n) > scale * 1e-6)
        {
            return Err(unsupported(
                "prismatic fillet requires a convex complete prism",
            ));
        }
        if dot(n, axis).abs() > 1. - 1e-6 {
            caps += 1;
        } else if dot(n, axis).abs() > 1e-6 {
            return Err(unsupported(
                "prismatic side faces must be parallel to longitudinal edges",
            ));
        }
    }
    if caps != 2 || counts(m)?.values().any(|n| *n != 2) {
        return Err(unsupported(
            "prismatic fillet requires exactly two closed prism caps",
        ));
    }
    let mut bevel_faces = vec![];
    let mut modified = BTreeSet::new();
    let original = m.clone();
    // Each corner is solved against the current retained straight segments, so
    // neighboring trims cannot consume overlapping portions of a shared side.
    let mut ordered = edges.to_vec();
    ordered.sort();
    for edge in &ordered {
        let source = m.clone();
        let attrs = source.game_attributes.clone();
        let mut geometric = source.clone();
        geometric.game_attributes = Attributes::default();
        let plan = crate::plan(
            &geometric,
            &Operation::BevelProfile {
                edges: vec![*edge],
                width,
                segments,
                attribute_policy: Default::default(),
            },
        )?;
        let mut output = evaluate_reference(&plan)?;
        let recipes = plan
            .positions
            .iter()
            .map(|r| (r.vertex, r.clone()))
            .collect();
        let mut attributed_source = geometric;
        attributed_source.game_attributes = attrs;
        attribute_transfer::bevel(&attributed_source, &mut output, &recipes, &plan.provenance)?;
        validate(&output)?;
        bevel_faces.extend(&plan.output_roles["bevel_faces"]);
        modified.extend(&plan.output_roles["modified_faces"]);
        let before = ancestry.clone();
        for (&child, parents) in &plan.provenance {
            let mut inherited = BTreeSet::new();
            for parent in parents {
                if let Some(roots) = before.get(parent) {
                    inherited.extend(roots);
                } else if original.faces.contains_key(parent) {
                    inherited.insert(*parent);
                }
            }
            ancestry.insert(child, inherited.into_iter().collect());
        }
        *m = output;
    }
    spatial::reject_intersections(m)?;
    let faces = m.faces.keys().copied().collect();
    Ok(BTreeMap::from([
        ("faces".into(), faces),
        (
            "fillet".into(),
            bevel_faces
                .into_iter()
                .filter(|id| m.faces.contains_key(id))
                .collect(),
        ),
        (
            "modified".into(),
            modified
                .into_iter()
                .filter(|id| m.faces.contains_key(id))
                .collect(),
        ),
    ]))
}
