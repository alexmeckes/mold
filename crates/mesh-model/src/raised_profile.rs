//! Integrated outward pads, ribs and tabs with strictly contained planar footprints.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub anchor: [f32; 3],
    pub tangent: [f32; 3],
    pub profile: ProfileShape,
    pub height: f32,
    /// Unique footprint hole name on the retained support face.
    pub name: String,
}

pub(crate) fn build(
    source: &PolyMesh,
    face: FaceId,
    p: &Params,
) -> Result<OperationPlan, ModelError> {
    if !p.height.is_finite() || p.height <= 0. {
        return Err(invalid(
            "raised profile height must be finite and positive outward",
        ));
    }
    if p.name.is_empty()
        || p.name.len() > 64
        || !p
            .name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
    {
        return Err(invalid(
            "raised profile name must be ASCII alphanumeric/_.- with 1..64 bytes",
        ));
    }
    validate(source)?;
    if source.faces.len() > 4096 || triangulate(source)?.mesh.triangles.len() > 16384 {
        return Err(unsupported(
            "raised profile source exceeds 4096 faces or 16384 triangles",
        ));
    }
    solid_orientation::certify(source)?;
    let frame = profile_pocket::frame(source, face, p.anchor, p.tangent)?;
    let points = profile_pocket::outline(&p.profile)?;
    let sf = &source.faces[&face];
    let height = f64::from(p.height);
    let mut scale = height;
    for i in 0..points.len() {
        let a = points[i];
        let b = points[(i + 1) % points.len()];
        scale = scale.min(
            ((f64::from(a[0]) - f64::from(b[0])).powi(2)
                + (f64::from(a[1]) - f64::from(b[1])).powi(2))
            .sqrt(),
        );
    }
    if scale <= 0. {
        return Err(invalid("raised profile needs nonzero feature dimensions"));
    }
    let weights = profile_pocket::sample_weights(source, face, &frame, &points)?;
    let mut mesh = source.clone();
    let mut ring = |depth| -> Result<Vec<VertexId>, ModelError> {
        points
            .iter()
            .map(|&p| {
                let precise = frame.map(p, depth);
                let rounded = precise.map(|v| v as f32);
                if precise.iter().zip(rounded).any(|(a, b)| {
                    !b.is_finite()
                        || a.abs() > scale * 1e8
                        || (a - f64::from(b)).abs() > scale * 2e-6
                }) {
                    return Err(unsupported(
                        "raised profile dimension-relative f32 precision bound",
                    ));
                }
                add_vertex(&mut mesh, rounded)
            })
            .collect()
    };
    let base = ring(0.)?;
    let cap = ring(-height)?;
    profile_pocket::append_hole(source, &mut mesh, face, &base, &weights, &p.name, true)?;
    let id = add_face(
        &mut mesh,
        cap.clone(),
        weights
            .iter()
            .map(|w| attribute_transfer::weighted(&sf.corner_uvs, w))
            .collect(),
        sf.material,
    )?;
    mesh.faces.get_mut(&id).unwrap().shading = sf.shading;
    attribute_transfer::corners(source, &mut mesh, face, id, &weights);
    let mut roles = BTreeMap::from([("rim".into(), vec![face]), ("cap".into(), vec![id])]);
    let mut provenance = BTreeMap::from([(face, vec![face]), (id, vec![face])]);
    let mut walls = vec![];
    let mut u = 0f64;
    for i in 0..points.len() {
        let j = (i + 1) % points.len();
        let a = mesh.vertices[&base[i]];
        let b = mesh.vertices[&base[j]];
        let length = dot(sub(b, a), sub(b, a)).sqrt();
        let uv = vec![
            [u as f32, 0.],
            [(u + length) as f32, 0.],
            [(u + length) as f32, p.height],
            [u as f32, p.height],
        ];
        let id = add_face(
            &mut mesh,
            vec![base[i], base[j], cap[j], cap[i]],
            uv,
            sf.material,
        )?;
        attribute_transfer::corners(
            source,
            &mut mesh,
            face,
            id,
            &[
                weights[i].clone(),
                weights[j].clone(),
                weights[j].clone(),
                weights[i].clone(),
            ],
        );
        if source.game_attributes.uv1.contains_key(&face) {
            mesh.game_attributes
                .uv1
                .insert(id, mesh.faces[&id].corner_uvs.clone());
        }
        walls.push(id);
        provenance.insert(id, vec![face]);
        u += length;
    }
    roles.insert("walls".into(), walls);
    roles.insert("faces".into(), provenance.keys().copied().collect());
    rebuild_edges(&mut mesh)?;
    let generated = base.iter().chain(&cap).copied().collect::<BTreeSet<_>>();
    for e in mesh.edges.values_mut() {
        if e.vertices.iter().all(|v| generated.contains(v)) {
            e.seam = true;
            e.crease = 1.;
        }
    }
    validate(&mesh)?;
    solid_orientation::certify(&mesh)?;
    let mut plan = detail_plan::finish(source, mesh, roles, provenance)?;
    for (name, ring) in [("rim", base), ("cap", cap)] {
        let pairs = (0..ring.len())
            .map(|i| key([ring[i], ring[(i + 1) % ring.len()]]))
            .collect::<BTreeSet<_>>();
        plan.edge_roles.insert(
            name.into(),
            plan.topology
                .edges
                .iter()
                .filter(|(_, e)| pairs.contains(&key(e.vertices)))
                .map(|(&id, _)| id)
                .collect(),
        );
        plan.vertex_roles.insert(name.into(), ring);
    }
    Ok(plan)
}
