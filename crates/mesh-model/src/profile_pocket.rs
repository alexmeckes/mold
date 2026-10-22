//! Bounded face-local pockets which edit an existing closed solid directly.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Termination {
    Blind { depth: f32 },
    Through { exit_face: FaceId },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub anchor: [f32; 3],
    pub tangent: [f32; 3],
    pub profile: ProfileShape,
    pub termination: Termination,
    /// Unique name of the new hole on each retained rim face.
    pub name: String,
}

pub(crate) struct Frame {
    pub origin: [f64; 3],
    pub x: [f64; 3],
    pub y: [f64; 3],
    pub normal: [f64; 3],
}
impl Frame {
    pub(crate) fn map(&self, p: [f32; 2], depth: f64) -> [f64; 3] {
        std::array::from_fn(|k| {
            self.origin[k] + f64::from(p[0]) * self.x[k] + f64::from(p[1]) * self.y[k]
                - depth * self.normal[k]
        })
    }
    pub(crate) fn project(&self, p: [f32; 3]) -> [f64; 2] {
        let d = std::array::from_fn(|k| f64::from(p[k]) - self.origin[k]);
        [dot(d, self.x), dot(d, self.y)]
    }
}

pub(crate) fn frame(
    source: &PolyMesh,
    face: FaceId,
    anchor: [f32; 3],
    tangent: [f32; 3],
) -> Result<Frame, ModelError> {
    if anchor.iter().chain(&tangent).any(|v| !v.is_finite()) {
        return Err(invalid("pocket frame must be finite"));
    }
    let f = source
        .faces
        .get(&face)
        .ok_or_else(|| invalid("missing pocket face"))?;
    if f.quad_diagonal.is_some() {
        return Err(unsupported("pocket requires an ordinary planar face"));
    }
    let t = face_triangles(source, f)?[0];
    let p = t.map(|i| source.vertices[&f.vertices[i]]);
    let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
    let normal = n.map(|v| v / dot(n, n).sqrt());
    let tangent = tangent.map(f64::from);
    let x = std::array::from_fn(|k| tangent[k] - dot(tangent, normal) * normal[k]);
    let length = dot(x, x).sqrt();
    if !length.is_finite() || length <= dot(tangent, tangent).sqrt() * 1e-6 || length == 0. {
        return Err(invalid("pocket tangent must have an in-plane direction"));
    }
    let x = x.map(|v| v / length);
    let distance = dot(sub(anchor, p[0]), normal);
    Ok(Frame {
        origin: std::array::from_fn(|k| f64::from(anchor[k]) - distance * normal[k]),
        x,
        y: cross(normal, x),
        normal,
    })
}

pub(crate) fn outline(shape: &ProfileShape) -> Result<Vec<[f32; 2]>, ModelError> {
    let mut m = PolyMesh::default();
    profile::append(
        &mut m,
        &Profile {
            outer: shape.clone(),
            holes: vec![],
        },
    )?;
    let f = m.faces.values().next().unwrap();
    Ok(f.vertices
        .iter()
        .map(|v| {
            let p = m.vertices[v];
            [p[0], p[1]]
        })
        .collect())
}

fn barycentric(p: [f64; 2], t: [[f64; 2]; 3]) -> Result<[f64; 3], ModelError> {
    let cross = |a: [f64; 2], b: [f64; 2]| a[0] * b[1] - a[1] * b[0];
    let sub = |a: [f64; 2], b: [f64; 2]| [a[0] - b[0], a[1] - b[1]];
    let d = cross(sub(t[1], t[0]), sub(t[2], t[0]));
    if d == 0. || !d.is_finite() {
        return Err(unsupported(
            "pocket source chart has a degenerate frame triangle",
        ));
    }
    let b = cross(sub(p, t[0]), sub(t[2], t[0])) / d;
    let c = cross(sub(t[1], t[0]), sub(p, t[0])) / d;
    Ok([1. - b - c, b, c])
}

/// Require an affine face chart: changing its triangulation then preserves its field.
fn affine<const N: usize>(
    points: &[[f64; 2]],
    triangle: [usize; 3],
    values: &[[f32; N]],
) -> Result<(), ModelError> {
    let scale = values
        .iter()
        .flatten()
        .map(|v| f64::from(v.abs()))
        .fold(1., f64::max);
    for (p, value) in points.iter().zip(values) {
        let w = barycentric(*p, triangle.map(|i| points[i]))?;
        for (k, actual) in value.iter().enumerate() {
            let expected: f64 = (0..3)
                .map(|j| w[j] * f64::from(values[triangle[j]][k]))
                .sum();
            if (expected - f64::from(*actual)).abs() > scale * 2e-6 {
                return Err(unsupported("pocket requires affine source UV/color charts"));
            }
        }
    }
    Ok(())
}

/// Audit the actual f32 transfer against the independently evaluated f64 field.
/// Bounding coefficients alone does not bound cancellation in a thin source ear.
fn transfer_residual<const N: usize>(
    values: &[[f32; N]],
    triangle: [usize; 3],
    precise_weights: [f64; 3],
    stencil: &[(usize, f32)],
    channel: &str,
) -> Result<(), ModelError> {
    let scale = values
        .iter()
        .flatten()
        .map(|v| f64::from(v.abs()))
        .fold(1., f64::max);
    let represented = attribute_transfer::weighted(values, stencil);
    for (k, actual) in represented.into_iter().enumerate() {
        let expected: f64 = (0..3)
            .map(|j| precise_weights[j] * f64::from(values[triangle[j]][k]))
            .sum();
        if !actual.is_finite()
            || !expected.is_finite()
            || (f64::from(actual) - expected).abs() > scale * 2e-6
        {
            return Err(unsupported(format!(
                "pocket generated {channel} transfer residual exceeds 2e-6 times source channel scale"
            )));
        }
    }
    Ok(())
}

pub(crate) fn sample_weights(
    source: &PolyMesh,
    face: FaceId,
    frame: &Frame,
    points: &[[f32; 2]],
) -> Result<Vec<Vec<(usize, f32)>>, ModelError> {
    let f = &source.faces[&face];
    let projected = f
        .vertices
        .iter()
        .map(|v| frame.project(source.vertices[v]))
        .collect::<Vec<_>>();
    let t = face_triangles(source, f)?[0];
    affine(&projected, t, &f.corner_uvs)?;
    if let Some(values) = source.game_attributes.uv1.get(&face) {
        affine(&projected, t, values)?;
    }
    if let Some(values) = source.game_attributes.colors.get(&face) {
        affine(&projected, t, values)?;
    }
    points
        .iter()
        .map(|p| {
            let w = barycentric(p.map(f64::from), t.map(|i| projected[i]))?;
            if w.iter().any(|v| !v.is_finite() || v.abs() > 1e6) {
                return Err(unsupported(
                    "pocket attribute interpolation condition bound",
                ));
            }
            let stencil = t.into_iter().zip(w.map(|v| v as f32)).collect::<Vec<_>>();
            transfer_residual(&f.corner_uvs, t, w, &stencil, "UV0")?;
            if let Some(values) = source.game_attributes.uv1.get(&face) {
                transfer_residual(values, t, w, &stencil, "UV1")?;
            }
            if let Some(values) = source.game_attributes.colors.get(&face) {
                transfer_residual(values, t, w, &stencil, "color")?;
            }
            Ok(stencil)
        })
        .collect()
}

pub(crate) fn append_hole(
    source: &PolyMesh,
    mesh: &mut PolyMesh,
    face: FaceId,
    ring: &[VertexId],
    weights: &[Vec<(usize, f32)>],
    name: &str,
    reverse: bool,
) -> Result<(), ModelError> {
    let sf = &source.faces[&face];
    if sf.hole_names.len() >= 16 {
        return Err(unsupported("pocket rim supports at most 16 holes"));
    }
    if sf.hole_names.iter().any(|n| n == name) {
        return Err(invalid("pocket hole name already exists on rim face"));
    }
    let indices = if reverse {
        (0..ring.len()).rev().collect::<Vec<_>>()
    } else {
        (0..ring.len()).collect()
    };
    let f = mesh.faces.get_mut(&face).unwrap();
    f.hole_starts.push(f.vertices.len() as u32);
    f.hole_names.push(name.into());
    for &i in &indices {
        f.vertices.push(ring[i]);
        f.corner_uvs
            .push(attribute_transfer::weighted(&sf.corner_uvs, &weights[i]));
    }
    if let Some(values) = source.game_attributes.uv1.get(&face) {
        let chart = mesh.game_attributes.uv1.get_mut(&face).unwrap();
        chart.extend(
            indices
                .iter()
                .map(|&i| attribute_transfer::weighted(values, &weights[i])),
        );
    }
    if let Some(values) = source.game_attributes.colors.get(&face) {
        mesh.game_attributes.colors.get_mut(&face).unwrap().extend(
            indices
                .iter()
                .map(|&i| attribute_transfer::weighted(values, &weights[i])),
        );
    }
    // This exact represented-f32 audit includes the old holes and rejects touching,
    // crossing, nested holes and footprints outside a concave outer boundary.
    face_triangles(mesh, &mesh.faces[&face])?;
    Ok(())
}

pub(crate) fn build(
    source: &PolyMesh,
    face: FaceId,
    p: &Params,
) -> Result<OperationPlan, ModelError> {
    if p.name.is_empty()
        || p.name.len() > 64
        || !p
            .name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
    {
        return Err(invalid(
            "pocket name must be ASCII alphanumeric/_.- with 1..64 bytes",
        ));
    }
    validate(source)?;
    if source.faces.len() > 4096 || triangulate(source)?.mesh.triangles.len() > 16384 {
        return Err(unsupported(
            "pocket source exceeds 4096 faces or 16384 triangles",
        ));
    }
    solid_orientation::certify(source)?;
    let frame = frame(source, face, p.anchor, p.tangent)?;
    let points = outline(&p.profile)?;
    let sf = &source.faces[&face];
    let exit = match p.termination {
        Termination::Blind { .. } => None,
        Termination::Through { exit_face } => {
            if exit_face == face {
                return Err(invalid("pocket exit must differ from entrance"));
            }
            let exit_frame = self::frame(source, exit_face, p.anchor, p.tangent)?;
            if source.faces[&exit_face].hole_names.len() >= 16 {
                return Err(unsupported("pocket exit supports at most 16 holes"));
            }
            if dot(frame.normal, exit_frame.normal) > -1. + 1e-10 {
                return Err(unsupported(
                    "through pocket exit must be parallel and oppositely oriented",
                ));
            }
            Some(exit_face)
        }
    };
    let depth = match p.termination {
        Termination::Blind { depth } => f64::from(depth),
        Termination::Through { exit_face } => {
            let f = &source.faces[&exit_face];
            -dot(
                std::array::from_fn(|k| {
                    f64::from(source.vertices[&f.vertices[0]][k]) - frame.origin[k]
                }),
                frame.normal,
            )
        }
    };
    if !depth.is_finite() || depth <= 0. {
        return Err(invalid("pocket depth must be finite and positive inward"));
    }
    let mut scale = depth;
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
        return Err(invalid("pocket needs nonzero feature dimensions"));
    }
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
                    return Err(unsupported("pocket dimension-relative f32 precision bound"));
                }
                add_vertex(&mut mesh, rounded)
            })
            .collect()
    };
    let top = ring(0.)?;
    let bottom = ring(depth)?;
    let weights = sample_weights(source, face, &frame, &points)?;
    append_hole(source, &mut mesh, face, &top, &weights, &p.name, true)?;
    let mut roles = BTreeMap::from([
        ("rim".into(), vec![face]),
        ("floor".into(), vec![]),
        ("exit_rim".into(), vec![]),
    ]);
    let mut provenance = BTreeMap::from([(face, vec![face])]);
    if let Some(exit) = exit {
        let exit_weights = sample_weights(source, exit, &frame, &points)?;
        append_hole(
            source,
            &mut mesh,
            exit,
            &bottom,
            &exit_weights,
            &p.name,
            false,
        )?;
        roles.insert("exit_rim".into(), vec![exit]);
        provenance.insert(exit, vec![exit]);
    } else {
        let id = add_face(
            &mut mesh,
            bottom.clone(),
            weights
                .iter()
                .map(|w| attribute_transfer::weighted(&sf.corner_uvs, w))
                .collect(),
            sf.material,
        )?;
        mesh.faces.get_mut(&id).unwrap().shading = sf.shading;
        attribute_transfer::corners(source, &mut mesh, face, id, &weights);
        roles.insert("floor".into(), vec![id]);
        provenance.insert(id, vec![face]);
    }
    let mut walls = vec![];
    let mut u = 0f64;
    for i in 0..points.len() {
        let j = (i + 1) % points.len();
        let a = mesh.vertices[&top[i]];
        let b = mesh.vertices[&top[j]];
        let length = dot(sub(b, a), sub(b, a)).sqrt();
        let uv = vec![
            [u as f32, 0.],
            [(u + length) as f32, 0.],
            [(u + length) as f32, depth as f32],
            [u as f32, depth as f32],
        ];
        let id = add_face(
            &mut mesh,
            vec![top[i], top[j], bottom[j], bottom[i]],
            uv.clone(),
            sf.material,
        )?;
        if source.game_attributes.uv1.contains_key(&face) {
            mesh.game_attributes.uv1.insert(id, uv);
        }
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
        // Wall UV1 is a generated strip, independently of the projected cap chart.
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
    let generated = top.iter().chain(&bottom).copied().collect::<BTreeSet<_>>();
    for e in mesh.edges.values_mut() {
        if e.vertices.iter().all(|v| generated.contains(v)) {
            e.seam = true;
            e.crease = 1.;
        }
    }
    validate(&mesh)?;
    solid_orientation::certify(&mesh)?;
    let mut plan = detail_plan::finish(source, mesh, roles, provenance)?;
    for (name, ring) in [
        ("rim", top),
        (if exit.is_some() { "exit_rim" } else { "floor" }, bottom),
    ] {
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
