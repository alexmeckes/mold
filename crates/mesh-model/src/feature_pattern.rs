//! Atomic repeated local edits on one retained planar support.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Feature {
    Pocket { params: profile_pocket::Params },
    RaisedProfile { params: raised_profile::Params },
    PathFeature { params: path_feature::Params },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Placement {
    Linear {
        step: [f32; 2],
        count: u32,
    },
    Radial {
        center: [f32; 2],
        step_degrees: f32,
        count: u32,
    },
    Explicit {
        offsets: Vec<[f32; 2]>,
    },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub feature: Feature,
    pub placement: Placement,
}
impl Feature {
    fn frame(&self) -> ([f32; 3], [f32; 3], &str) {
        match self {
            Self::Pocket { params } => (params.anchor, params.tangent, &params.name),
            Self::RaisedProfile { params } => (params.anchor, params.tangent, &params.name),
            Self::PathFeature { params } => (params.anchor, params.tangent, &params.name),
        }
    }
    fn moved(&self, anchor: [f32; 3], tangent: [f32; 3], name: String) -> Self {
        let mut result = self.clone();
        match &mut result {
            Self::Pocket { params } => {
                params.anchor = anchor;
                params.tangent = tangent;
                params.name = name;
            }
            Self::RaisedProfile { params } => {
                params.anchor = anchor;
                params.tangent = tangent;
                params.name = name;
            }
            Self::PathFeature { params } => {
                params.anchor = anchor;
                params.tangent = tangent;
                params.name = name;
            }
        }
        result
    }
    fn build(&self, mesh: &PolyMesh, face: FaceId) -> Result<OperationPlan, ModelError> {
        match self {
            Self::Pocket { params } => profile_pocket::build(mesh, face, params),
            Self::RaisedProfile { params } => raised_profile::build(mesh, face, params),
            Self::PathFeature { params } => path_feature::build(mesh, face, params),
        }
    }
}
// Reduce in degrees before converting to radians. Huge finite f32 angles have
// exact represented remainders, while multiplying their radian approximations
// first loses the requested rotation. Preserve exact cardinal frames as well.
fn rotation(degrees: f64) -> (f64, f64) {
    match degrees.rem_euclid(360.) {
        0. => (0., 1.),
        90. => (1., 0.),
        180. => (0., -1.),
        270. => (-1., 0.),
        other => other.to_radians().sin_cos(),
    }
}

// The underlying editor audits geometry relative to its represented frame. Also
// audit how far that frame moved from the requested f64 placement, otherwise a
// small exactly representable feature can silently shift by many feature-relative
// tolerances when anchor+offset is rounded. Basis error is multiplied by the actual
// generated footprint lever arm, including profiles far from their local origin.
fn audit_placement(
    source: &PolyMesh,
    plan: &OperationPlan,
    actual: &profile_pocket::Frame,
    origin: [f64; 3],
    basis: [[f64; 3]; 3],
) -> Result<(), ModelError> {
    let generated = plan
        .topology
        .vertices
        .keys()
        .filter(|id| !source.vertices.contains_key(id))
        .copied()
        .collect::<BTreeSet<_>>();
    let mut scale = f64::INFINITY;
    for e in plan.topology.edges.values() {
        if e.vertices.iter().all(|v| generated.contains(v)) {
            let [a, b] = e.vertices.map(|v| plan.topology.vertices[&v]);
            let d = sub(a, b);
            scale = scale.min(dot(d, d).sqrt());
        }
    }
    if !scale.is_finite() || scale <= 0. {
        return Err(unsupported(
            "pattern feature has no positive generated edge scale",
        ));
    }
    let translation: [f64; 3] = std::array::from_fn(|k| actual.origin[k] - origin[k]);
    let basis_error = [actual.x, actual.y, actual.normal]
        .into_iter()
        .zip(basis)
        .map(|(a, b)| {
            a.into_iter()
                .zip(b)
                .map(|(a, b)| (a - b).powi(2))
                .sum::<f64>()
        })
        .sum::<f64>()
        .sqrt();
    for id in generated {
        let d: [f64; 3] =
            std::array::from_fn(|k| f64::from(plan.topology.vertices[&id][k]) - actual.origin[k]);
        if dot(translation, translation).sqrt() + basis_error * dot(d, d).sqrt() > scale * 2e-6 {
            return Err(unsupported(
                "feature pattern placement frame exceeds feature-relative f32 precision bound",
            ));
        }
    }
    Ok(())
}

pub(crate) fn build(
    source: &PolyMesh,
    face: FaceId,
    p: &Params,
) -> Result<OperationPlan, ModelError> {
    let count = match &p.placement {
        Placement::Linear { count, .. } | Placement::Radial { count, .. } => *count as usize,
        Placement::Explicit { offsets } => offsets.len(),
    };
    if !(1..=32).contains(&count) {
        return Err(invalid("feature pattern requires 1..32 placements"));
    }
    let (anchor, tangent, name) = p.feature.frame();
    // Leave room for the generated, collision-resistant per-instance suffix.
    if name.is_empty() || name.len() > 48 {
        return Err(invalid("feature pattern name requires 1..48 bytes"));
    }
    let frame = profile_pocket::frame(source, face, anchor, tangent)?;
    let mut mesh = source.clone();
    let mut roles = BTreeMap::<String, Vec<FaceId>>::new();
    let mut vertex_roles = BTreeMap::<String, Vec<VertexId>>::new();
    let mut edge_roles = BTreeMap::<String, Vec<EdgeId>>::new();
    let mut provenance = source
        .faces
        .keys()
        .map(|&f| (f, vec![f]))
        .collect::<BTreeMap<_, _>>();
    for i in 0..count {
        let (offset, degrees) = match &p.placement {
            Placement::Linear { step, .. } => (
                [f64::from(step[0]) * i as f64, f64::from(step[1]) * i as f64],
                0.,
            ),
            Placement::Explicit { offsets } => (offsets[i].map(f64::from), 0.),
            Placement::Radial {
                center,
                step_degrees,
                ..
            } => {
                let angle = f64::from(*step_degrees).rem_euclid(360.) * i as f64;
                let (sin, cos) = rotation(angle);
                let [x, y] = center.map(f64::from);
                ([x - (cos * x - sin * y), y - (sin * x + cos * y)], angle)
            }
        };
        if offset.iter().chain([&degrees]).any(|v| !v.is_finite()) {
            return Err(invalid("feature pattern placement must be finite"));
        }
        let precise = std::array::from_fn::<_, 3, _>(|k| {
            frame.origin[k] + offset[0] * frame.x[k] + offset[1] * frame.y[k]
        });
        let placed = precise.map(|v| v as f32);
        if placed.iter().any(|v| !v.is_finite()) {
            return Err(unsupported(
                "feature pattern placement must be representable in f32",
            ));
        }
        let (sin, cos) = rotation(degrees);
        let desired_x: [f64; 3] = std::array::from_fn(|k| cos * frame.x[k] + sin * frame.y[k]);
        let desired_y: [f64; 3] = std::array::from_fn(|k| -sin * frame.x[k] + cos * frame.y[k]);
        let rotated = desired_x.map(|v| v as f32);
        let represented_frame = profile_pocket::frame(&mesh, face, placed, rotated)?;
        let instance = p
            .feature
            .moved(placed, rotated, format!("{name}_instance_{i}"));
        let plan = instance.build(&mesh, face)?;
        audit_placement(
            &mesh,
            &plan,
            &represented_frame,
            precise,
            [desired_x, desired_y, frame.normal],
        )?;
        let next_mesh = evaluate_reference(&plan)?;
        // Compose each intermediate face's ancestry back to the original operation input.
        let mut next = BTreeMap::new();
        for (&id, parents) in &plan.provenance {
            let ancestors = parents
                .iter()
                .flat_map(|parent| provenance.get(parent).cloned().unwrap_or_default())
                .collect::<BTreeSet<_>>();
            next.insert(id, ancestors.into_iter().collect());
        }
        provenance = next;
        for (role, ids) in plan.output_roles {
            roles.insert(format!("instance_{i}.{role}"), ids.clone());
            roles.entry(role).or_default().extend(ids);
        }
        for (role, ids) in plan.vertex_roles {
            vertex_roles.insert(format!("instance_{i}.{role}"), ids.clone());
            vertex_roles.entry(role).or_default().extend(ids);
        }
        for (role, ids) in plan.edge_roles {
            edge_roles.insert(format!("instance_{i}.{role}"), ids.clone());
            edge_roles.entry(role).or_default().extend(ids);
        }
        mesh = next_mesh;
    }
    // Subsequent instances retain earlier topology. Fail if this ever ceases to hold.
    for ids in roles.values_mut() {
        ids.sort();
        ids.dedup();
        if ids.iter().any(|f| !mesh.faces.contains_key(f)) {
            return Err(invalid("pattern lost an earlier face role"));
        }
    }
    for ids in vertex_roles.values_mut() {
        ids.sort();
        ids.dedup();
        if ids.iter().any(|v| !mesh.vertices.contains_key(v)) {
            return Err(invalid("pattern lost an earlier vertex role"));
        }
    }
    for ids in edge_roles.values_mut() {
        ids.sort();
        ids.dedup();
        if ids.iter().any(|e| !mesh.edges.contains_key(e)) {
            return Err(invalid("pattern lost an earlier edge role"));
        }
    }
    validate(&mesh)?;
    solid_orientation::certify(&mesh)?;
    let mut result = detail_plan::finish(source, mesh, roles, provenance)?;
    result.vertex_roles = vertex_roles;
    result.edge_roles = edge_roles;
    Ok(result)
}
