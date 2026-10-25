//! Branch-aware, boundary-fixed pole patches with authored incoming section frames.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Incoming<S = f64> {
    pub boundary_station: usize,
    /// Direction from the incoming cross section into the replacement disk.
    pub direction: [S; 3],
    /// Transverse cross-section vector; together these vectors describe its plane.
    pub cross_section: [S; 3],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params<S = f64> {
    pub base: generated_pole_patch::Params<S>,
    pub incoming: Vec<Incoming<S>>,
    /// Physical distance from the section station to its constrained interior guide.
    pub blend_extent: S,
    /// Acceptance is evaluated on actual represented boundary triangles.
    pub max_boundary_angle_radians: S,
    /// Explicitly retain an actual sheet rim and compare its new slope with the
    /// original selected boundary triangle instead of an exterior neighbor.
    #[serde(default)]
    pub allow_sheet_boundary: bool,
}

fn unit(v: [f64; 3]) -> Result<[f64; 3], ModelError> {
    let length = dot(v, v).sqrt();
    if !length.is_finite() || length <= 1e-12 {
        return Err(invalid(
            "tangent junction requires resolvable nonzero incoming frame vectors",
        ));
    }
    Ok(v.map(|x| x / length))
}

pub fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    if !(3..=4).contains(&params.incoming.len())
        || !params.blend_extent.is_finite()
        || params.blend_extent <= 0.
        || !params.max_boundary_angle_radians.is_finite()
        || params.max_boundary_angle_radians <= 0.
        || params.max_boundary_angle_radians > std::f64::consts::FRAC_PI_2
        || params.incoming.iter().any(|c| {
            c.direction
                .iter()
                .chain(&c.cross_section)
                .any(|v| !v.is_finite())
        })
    {
        return Err(invalid(
            "tangent junction requires three or four finite incoming frames, positive blend extent and boundary angle in (0,pi/2]",
        ));
    }
    let base = generated_pole_patch::build(source, faces, &params.base)?;
    let boundary = &base.vertex_roles["boundary"];
    let interior = &base.vertex_roles["interior"];
    let n = boundary.len();
    let ids = boundary.iter().chain(interior).copied().collect::<Vec<_>>();
    let indices = ids
        .iter()
        .enumerate()
        .map(|(i, &v)| (v, i))
        .collect::<BTreeMap<_, _>>();
    let quads = base.output_roles["patch"]
        .iter()
        .map(|id| {
            base.topology.faces[id]
                .vertices
                .iter()
                .map(|v| indices[v] as u32)
                .collect::<Vec<_>>()
                .try_into()
                .unwrap()
        })
        .collect::<Vec<[u32; 4]>>();
    let mut neighbors = vec![BTreeSet::new(); ids.len()];
    for q in &quads {
        for k in 0..4 {
            let (a, b) = (q[k] as usize, q[(k + 1) % 4] as usize);
            neighbors[a].insert(b);
            neighbors[b].insert(a);
        }
    }
    let selected = faces.iter().copied().collect::<BTreeSet<_>>();
    let mut owners = BTreeMap::new();
    let mut matched_boundary = BTreeSet::new();
    let mut sheet_boundary = BTreeSet::new();
    for i in 0..n {
        let pair = key([boundary[i], boundary[(i + 1) % n]]);
        let adjacent = source
            .faces
            .iter()
            .filter(|(id, f)| {
                !selected.contains(id)
                    && f.boundary_corner_pairs().is_ok_and(|pairs| {
                        pairs
                            .into_iter()
                            .any(|(i, j)| key([f.vertices[i], f.vertices[j]]) == pair)
                    })
            })
            .map(|(&id, _)| id)
            .collect::<Vec<_>>();
        match *adjacent.as_slice() {
            [owner] => {
                owners.insert(pair, owner);
                matched_boundary.insert(pair);
            }
            [] if params.allow_sheet_boundary => {
                let original = source
                    .faces
                    .iter()
                    .filter(|(id, f)| {
                        selected.contains(id)
                            && f.boundary_corner_pairs().is_ok_and(|pairs| {
                                pairs
                                    .into_iter()
                                    .any(|(i, j)| key([f.vertices[i], f.vertices[j]]) == pair)
                            })
                    })
                    .map(|(&id, _)| id)
                    .collect::<Vec<_>>();
                if original.len() != 1 {
                    return Err(unsupported(
                        "tangent junction sheet boundary requires exactly one original selected owner",
                    ));
                }
                owners.insert(pair, original[0]);
                sheet_boundary.insert(pair);
            }
            _ => {
                return Err(unsupported(
                    "tangent junction requires one unselected exterior owner per boundary edge unless allow_sheet_boundary explicitly enables original-sheet slope matching",
                ));
            }
        }
    }
    let mut points = ids
        .iter()
        .map(|id| base.topology.vertices[id].map(f64::from))
        .collect::<Vec<_>>();
    let mut pins = BTreeMap::new();
    let mut stations = BTreeSet::new();
    let mut control_indices = vec![];
    for incoming in &params.incoming {
        let station = incoming.boundary_station;
        if station >= n || !stations.insert(station) {
            return Err(invalid(
                "tangent junction incoming stations must be distinct and in range",
            ));
        }
        let normal = surface_matched_bridge::vertex_normal(source, boundary[station], &owners)?;
        let section_normal = unit(cross(incoming.cross_section, incoming.direction))?;
        if dot(section_normal, normal).abs() + 1e-12 < params.max_boundary_angle_radians.cos() {
            return Err(unsupported(
                "tangent junction incoming section frame exceeds source boundary normal angle",
            ));
        }
        let direction = unit(incoming.direction)?;
        let tangent = unit(std::array::from_fn(|k| {
            direction[k] - normal[k] * dot(direction, normal)
        }))?;
        if dot(tangent, direction) + 1e-12 < params.max_boundary_angle_radians.cos() {
            return Err(unsupported(
                "tangent junction incoming direction exceeds source tangent-plane angle",
            ));
        }
        let candidate = neighbors[station]
            .iter()
            .copied()
            .filter(|&i| i >= n)
            .collect::<Vec<_>>();
        if candidate.len() != 1 {
            return Err(unsupported(
                "tangent junction incoming station must have exactly one interior topological continuation",
            ));
        }
        let i = candidate[0];
        if pins.contains_key(&i) {
            return Err(invalid(
                "tangent junction incoming frames require distinct interior continuations",
            ));
        }
        let inward = std::array::from_fn(|k| points[i][k] - points[station][k]);
        if dot(inward, tangent) <= 0. {
            return Err(unsupported(
                "tangent junction incoming direction must point into its generated disk",
            ));
        }
        let target = std::array::from_fn(|k| points[station][k] + params.blend_extent * tangent[k]);
        pins.insert(i, target);
        points[i] = target;
        control_indices.push(i);
    }
    let scale = (0..n)
        .map(|i| {
            let d = std::array::from_fn(|k| points[i][k] - points[(i + 1) % n][k]);
            dot(d, d).sqrt()
        })
        .fold(f64::INFINITY, f64::min);
    let update = |points: &[[f64; 3]]| -> Result<Vec<[f64; 3]>, ModelError> {
        let mut next = (n..points.len())
            .map(|i| {
                pins.get(&i).copied().unwrap_or_else(|| {
                    std::array::from_fn(|k| {
                        neighbors[i].iter().map(|&j| points[j][k]).sum::<f64>()
                            / neighbors[i].len() as f64
                    })
                })
            })
            .collect::<Vec<_>>();
        if let Some(reference) = &params.base.reference {
            let free = (n..points.len())
                .filter(|i| !pins.contains_key(i))
                .collect::<Vec<_>>();
            let projected = character_topology::project(
                reference,
                &free
                    .iter()
                    .map(|&i| boundary_extrude::represented(next[i - n], scale))
                    .collect::<Result<Vec<_>, _>>()?,
            )?;
            for (&i, p) in free.iter().zip(projected) {
                next[i - n] = p.map(f64::from);
            }
        }
        Ok(next)
    };
    let residual = |a: &[[f64; 3]], b: &[[f64; 3]]| {
        a.iter()
            .zip(b)
            .map(|(a, b)| {
                let d = std::array::from_fn(|k| a[k] - b[k]);
                dot(d, d).sqrt() / scale
            })
            .fold(0., f64::max)
    };
    let mut converged = false;
    for _ in 0..params.base.iterations {
        let next = update(&points)?;
        let error = residual(&next, &points[n..]);
        points[n..].copy_from_slice(&next);
        if error <= params.base.tolerance {
            converged = true;
            break;
        }
    }
    if !converged {
        return Err(unsupported(
            "tangent junction constrained solve did not converge",
        ));
    }
    let precise = points[n..].to_vec();
    let guides = precise
        .iter()
        .map(|&p| boundary_extrude::represented(p, scale))
        .collect::<Result<Vec<_>, _>>()?;
    for (p, g) in points[n..].iter_mut().zip(&guides) {
        *p = g.map(f64::from);
    }
    if residual(&update(&points)?, &points[n..]) > params.base.tolerance {
        return Err(unsupported(
            "tangent junction represented output fails constrained residual tolerance",
        ));
    }
    let floor = |value: f64| {
        let x = value as f32;
        if f64::from(x) > value {
            x.next_down()
        } else {
            x
        }
    };
    let mut plan = quad_patch_replace::build(
        source,
        faces,
        &quad_patch_replace::QuadPatchReplaceParams {
            boundary_anchor: source.vertices[&boundary[0]],
            anchor_tolerance: floor(params.base.anchor_tolerance.min(scale)),
            interior_points: guides,
            topology: quad_junction::QuadJunctionTopology::Authored { quads },
            max_distance: floor(params.base.max_distance),
            reference: None,
        },
    )?;
    let targets = plan.vertex_roles["interior"]
        .iter()
        .copied()
        .zip(precise)
        .collect::<BTreeMap<_, _>>();
    boundary_resample::audit(&plan.topology, &targets, &plan.output_roles["patch"])?;
    surface_matched_bridge::audit_boundary(
        source,
        &plan.topology,
        &plan.output_roles["patch"],
        &owners,
        floor(params.max_boundary_angle_radians),
    )?;
    let controls = control_indices
        .iter()
        .map(|&i| plan.vertex_roles["interior"][i - n])
        .collect::<Vec<_>>();
    for (i, &v) in controls.iter().enumerate() {
        plan.vertex_roles.insert(format!("guide_{i}"), vec![v]);
    }
    plan.vertex_roles.insert("tangent_guides".into(), controls);
    boundary_extrude::install_edge_role(&mut plan, "matched_boundary", &matched_boundary);
    boundary_extrude::install_edge_role(&mut plan, "sheet_boundary", &sheet_boundary);
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(curved: bool) -> (PolyMesh, Vec<FaceId>) {
        let mut text = String::new();
        for y in 0..7 {
            for x in 0..7 {
                let z = if curved {
                    0.01 * ((x as f64 - 3.).powi(2) + (y as f64 - 3.).powi(2))
                } else {
                    0.
                };
                text.push_str(&format!("v {x} {y} {z}\n"));
            }
        }
        for y in 0..6 {
            for x in 0..6 {
                let a = y * 7 + x + 1;
                text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 8, a + 7));
            }
        }
        let mut mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
            .unwrap()
            .mesh;
        for (&id, f) in &mut mesh.faces {
            f.material = 7;
            f.shading = FaceShading::Smooth;
            f.corner_uvs = f
                .vertices
                .iter()
                .map(|v| {
                    let p = mesh.vertices[v];
                    [p[0] / 6., p[1] / 6.]
                })
                .collect();
            mesh.game_attributes.uv1.insert(id, f.corner_uvs.clone());
            mesh.game_attributes.colors.insert(
                id,
                f.vertices
                    .iter()
                    .map(|v| {
                        let p = mesh.vertices[v];
                        [p[0] / 6., p[1] / 6., 0.25, 1.]
                    })
                    .collect(),
            );
        }
        let faces = mesh
            .faces
            .iter()
            .filter(|(_, f)| {
                f.vertices.iter().all(|v| {
                    let p = mesh.vertices[v];
                    p[0] >= 1. && p[0] <= 5. && p[1] >= 1. && p[1] <= 5.
                })
            })
            .map(|(&id, _)| id)
            .collect();
        (mesh, faces)
    }
    fn params(curved: bool) -> Params {
        Params {
            base: generated_pole_patch::Params {
                boundary_anchor: [1., 1., if curved { 0.08 } else { 0. }],
                anchor_tolerance: 0.001,
                short_side: 4,
                pole_cell: [1, 1],
                max_distance: 1.,
                iterations: 4096,
                tolerance: 1e-5,
                reference: None,
            },
            incoming: vec![
                Incoming {
                    boundary_station: 2,
                    direction: [0., 1., 0.],
                    cross_section: [1., 0., 0.],
                },
                Incoming {
                    boundary_station: 6,
                    direction: [-1., 0., 0.],
                    cross_section: [0., 1., 0.],
                },
                Incoming {
                    boundary_station: 10,
                    direction: [0., -1., 0.],
                    cross_section: [-1., 0., 0.],
                },
            ],
            blend_extent: 1.,
            max_boundary_angle_radians: 0.5,
            allow_sheet_boundary: false,
        }
    }
    #[test]
    fn generated_tangent_guides_preserve_boundary_and_fields() {
        let (source, faces) = fixture(false);
        let plan = build(&source, &faces, &params(false)).unwrap();
        assert_eq!(plan.output_roles["patch"].len(), 16);
        assert_eq!(plan.vertex_roles["tangent_guides"].len(), 3);
        for v in &plan.vertex_roles["boundary"] {
            assert_eq!(source.vertices[v], plan.topology.vertices[v]);
        }
        for (&id, f) in &source.faces {
            if !faces.contains(&id) {
                assert_eq!(plan.topology.faces[&id], *f);
            }
        }
        for id in &plan.output_roles["patch"] {
            assert_eq!(plan.topology.faces[id].material, 7);
            assert!(plan.topology.game_attributes.uv1.contains_key(id));
            assert!(plan.topology.game_attributes.colors.contains_key(id));
        }
    }
    #[test]
    fn nonplanar_patch_and_tangent_angle_failure_are_bounded() {
        let (source, faces) = fixture(true);
        let p = params(true);
        assert!(build(&source, &faces, &p).is_ok());
        let mut invalid = p.clone();
        invalid.max_boundary_angle_radians = 1e-6;
        assert!(build(&source, &faces, &invalid).is_err());
        let mut invalid = p;
        invalid.incoming[0].direction = [0., 0., 1.];
        assert!(build(&source, &faces, &invalid).is_err());
    }
    #[test]
    fn explicit_sheet_boundary_preserves_fields_and_audits_original_curved_slope() {
        let (mut source, faces) = fixture(true);
        let remove = source
            .faces
            .iter()
            .filter(|(_, f)| f.vertices.iter().all(|v| source.vertices[v][1] <= 1.))
            .map(|(&id, _)| id)
            .collect::<Vec<_>>();
        for id in remove {
            source.faces.remove(&id);
            source.game_attributes.uv1.remove(&id);
            source.game_attributes.colors.remove(&id);
        }
        let used = source
            .faces
            .values()
            .flat_map(|f| f.vertices.iter().copied())
            .collect::<BTreeSet<_>>();
        source.vertices.retain(|v, _| used.contains(v));
        rebuild_edges(&mut source).unwrap();
        let mut p = params(true);
        assert!(build(&source, &faces, &p).is_err());
        p.allow_sheet_boundary = true;
        let plan = build(&source, &faces, &p).unwrap();
        assert_eq!(plan.edge_roles["sheet_boundary"].len(), 4);
        assert_eq!(plan.edge_roles["matched_boundary"].len(), 12);
        let selected = faces.iter().copied().collect::<BTreeSet<_>>();
        let mut owners = BTreeMap::new();
        for role in ["sheet_boundary", "matched_boundary"] {
            for edge in &plan.edge_roles[role] {
                assert_eq!(plan.topology.edges[edge], source.edges[edge]);
                let pair = key(source.edges[edge].vertices);
                let original = source
                    .faces
                    .iter()
                    .find(|(id, f)| {
                        (selected.contains(id) == (role == "sheet_boundary"))
                            && f.boundary_corner_pairs()
                                .unwrap()
                                .iter()
                                .any(|&(i, j)| key([f.vertices[i], f.vertices[j]]) == pair)
                    })
                    .map(|(&id, _)| id)
                    .unwrap();
                owners.insert(pair, original);
                let boundary_normal = |mesh: &PolyMesh, id: FaceId| {
                    let f = &mesh.faces[&id];
                    let triangle = face_triangles(mesh, f)
                        .unwrap()
                        .into_iter()
                        .find(|t| pair.iter().all(|v| t.iter().any(|&i| f.vertices[i] == *v)))
                        .unwrap();
                    let points = triangle.map(|i| mesh.vertices[&f.vertices[i]]);
                    unit(cross(sub(points[1], points[0]), sub(points[2], points[0]))).unwrap()
                };
                let generated = *plan.output_roles["patch"]
                    .iter()
                    .find(|id| {
                        let f = &plan.topology.faces[id];
                        f.boundary_corner_pairs()
                            .unwrap()
                            .iter()
                            .any(|&(i, j)| key([f.vertices[i], f.vertices[j]]) == pair)
                    })
                    .unwrap();
                assert!(
                    dot(
                        boundary_normal(&source, original),
                        boundary_normal(&plan.topology, generated)
                    )
                    .clamp(-1., 1.)
                    .acos()
                        <= p.max_boundary_angle_radians
                );
            }
        }
        let boundary = plan.vertex_roles["boundary"]
            .iter()
            .copied()
            .collect::<BTreeSet<_>>();
        for &v in &boundary {
            assert_eq!(source.vertices[&v], plan.topology.vertices[&v]);
        }
        for id in &plan.output_roles["patch"] {
            let f = &plan.topology.faces[id];
            for (i, v) in f.vertices.iter().enumerate() {
                if boundary.contains(v) {
                    let (&owner, old) = source
                        .faces
                        .iter()
                        .find(|(id, f)| selected.contains(id) && f.vertices.contains(v))
                        .unwrap();
                    let j = old.vertices.iter().position(|u| u == v).unwrap();
                    assert_eq!(f.corner_uvs[i], old.corner_uvs[j]);
                    assert_eq!(
                        plan.topology.game_attributes.uv1[id][i],
                        source.game_attributes.uv1[&owner][j]
                    );
                    assert_eq!(
                        plan.topology.game_attributes.colors[id][i],
                        source.game_attributes.colors[&owner][j]
                    );
                }
            }
        }
        // Align input section frames exactly, so a tighter rejection measures
        // actual represented boundary triangles rather than frame authoring error.
        for incoming in &mut p.incoming {
            let normal = surface_matched_bridge::vertex_normal(
                &source,
                plan.vertex_roles["boundary"][incoming.boundary_station],
                &owners,
            )
            .unwrap();
            let direction = unit(std::array::from_fn(|k| {
                incoming.direction[k] - normal[k] * dot(incoming.direction, normal)
            }))
            .unwrap();
            incoming.direction = direction;
            incoming.cross_section = cross(normal, direction);
        }
        p.max_boundary_angle_radians = 1e-5;
        let error = build(&source, &faces, &p).unwrap_err().to_string();
        assert!(error.contains("sampled boundary angle"), "{error}");
    }
}
