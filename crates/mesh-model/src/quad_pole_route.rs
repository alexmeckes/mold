//! Explicit, atomic propagation of one pole pair through a bounded quad corridor.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub endpoints: [[f32; 3]; 2],
    pub rotation: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub steps: Vec<Step>,
    pub anchor_tolerance: f32,
    pub max_distance: f32,
}

pub fn build(
    source: &PolyMesh,
    seed: EdgeId,
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    if !(2..=16).contains(&params.steps.len())
        || !params.anchor_tolerance.is_finite()
        || params.anchor_tolerance <= 0.
        || params.anchor_tolerance > 1.
        || !params.max_distance.is_finite()
        || params.max_distance <= 0.
        || params.max_distance > 1e6
        || params
            .steps
            .iter()
            .flat_map(|s| s.endpoints.iter().flatten())
            .any(|x| !x.is_finite())
    {
        return Err(invalid(
            "quad pole route requires 2..16 steps, finite anchors, tolerance (0,1] and max_distance (0,1e6]",
        ));
    }
    boundary_extrude::source_budget(source)?;
    let mut mesh = source.clone();
    let mut expected = None;
    let mut states = BTreeSet::new();
    let mut affected = BTreeSet::new();
    let mut ancestry: BTreeMap<FaceId, BTreeSet<FaceId>> = BTreeMap::new();
    let mut vertices = BTreeSet::new();
    let mut path = BTreeSet::new();
    let mut initial = vec![];
    for (index, step) in params.steps.iter().enumerate() {
        let near = |v: VertexId, p: [f32; 3]| {
            let d = sub(mesh.vertices[&v], p);
            dot(d, d) <= f64::from(params.anchor_tolerance).powi(2)
        };
        let matches: Vec<_> = mesh
            .edges
            .iter()
            .filter(|(_, e)| {
                let [a, b] = e.vertices;
                (near(a, step.endpoints[0]) && near(b, step.endpoints[1]))
                    || (near(b, step.endpoints[0]) && near(a, step.endpoints[1]))
            })
            .map(|(&id, _)| id)
            .collect();
        if matches.len() != 1 || (index == 0 && matches[0] != seed) {
            return Err(unsupported(format!(
                "quad pole route step {index} anchors must uniquely identify the evolving edge (and first seed)"
            )));
        }
        let plan = character_topology::relocate_quad_poles(
            &mesh,
            matches[0],
            step.rotation,
            params.max_distance,
        )?;
        let previous = &plan.vertex_roles["previous_poles"];
        let old = (previous[0], previous[1]); // five, three
        if let Some(pair) = expected {
            if old != pair {
                return Err(unsupported(format!(
                    "quad pole route step {index} does not propagate the same pole pair"
                )));
            }
        } else {
            states.insert(old);
            initial = previous.clone();
        }
        let next = (
            plan.vertex_roles["pole_5"][0],
            plan.vertex_roles["pole_3"][0],
        );
        if !states.insert(next) {
            return Err(unsupported("quad pole route cannot revisit a pole state"));
        }
        expected = Some(next);
        vertices.extend([old.0, old.1, next.0, next.1]);
        path.extend(plan.edge_roles["relocated"].iter().copied());
        let faces = &plan.output_roles["patch"];
        let origins: BTreeSet<_> = faces
            .iter()
            .flat_map(|id| {
                ancestry
                    .get(id)
                    .cloned()
                    .unwrap_or_else(|| BTreeSet::from([*id]))
            })
            .collect();
        for &id in faces {
            affected.insert(id);
            ancestry.insert(id, origins.clone());
        }
        mesh = plan.topology;
    }
    let faces: Vec<_> = affected.iter().copied().collect();
    // One certificate from the original represented surface to the final surface.
    // Auditing only the individual hops would not bound accumulated deviation.
    quad_patch_replace::audit_distance(source, &faces, &mesh, &faces, params.max_distance)?;
    let mut provenance: BTreeMap<FaceId, Vec<FaceId>> = BTreeMap::new();
    for (&output, origins) in &ancestry {
        for &origin in origins {
            provenance.entry(origin).or_default().push(output);
        }
    }
    let mut plan = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([("patch".into(), faces.clone()), ("path".into(), faces)]),
        provenance,
    )?;
    let (five, three) = expected.unwrap();
    plan.vertex_roles.insert("pole_3".into(), vec![three]);
    plan.vertex_roles.insert("pole_5".into(), vec![five]);
    plan.vertex_roles.insert("initial_poles".into(), initial);
    plan.vertex_roles
        .insert("path".into(), vertices.into_iter().collect());
    plan.edge_roles.insert(
        "path".into(),
        path.into_iter()
            .filter(|id| plan.topology.edges.contains_key(id))
            .collect(),
    );
    Ok(plan)
}
