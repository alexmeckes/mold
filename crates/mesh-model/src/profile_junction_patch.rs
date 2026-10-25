//! Bounded full-profile junction disks with a budget-neutral central pole split.
//! The complete selected boundary, including incoming sections, stays exact.
//! Only the center star and its first quad collar are rebuilt; the full-profile
//! outer floor, walls, collars and shoulders remain available for later bounded
//! shaping. This is not a general full-profile remesher or a continuity solver.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Guide<S = f64> {
    pub anchor: [S; 3],
    pub position: [S; 3],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Incoming {
    pub boundary_start: u32,
    pub boundary_count: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params<S = f64> {
    pub boundary_anchor: [S; 3],
    pub center_anchor: [S; 3],
    /// Exactly one radial neighbor within anchor_tolerance; starts oriented pairing.
    pub radial_anchor: [S; 3],
    /// Maximum ideal and represented motion of every generated core vertex.
    pub max_motion: S,
    pub iterations: u32,
    /// Maximum remaining positive corner-area deficit divided by the squared
    /// shortest core-boundary edge. The target area is 0.01 times that square.
    /// Actual represented convexity, contact and distance checks remain mandatory.
    pub tolerance: S,
    pub anchor_tolerance: S,
    /// Alternating pairing of the ten central quads, in radial-anchored fan order.
    pub phase: u32,
    pub max_distance: S,
    pub incoming: Vec<Incoming>,
    #[serde(default)]
    pub position_guides: Vec<Guide<S>>,
}

pub fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    if faces.is_empty()
        || faces.len() > 256
        || params.phase > 1
        || !(1..=4096).contains(&params.iterations)
        || !params.tolerance.is_finite()
        || params.tolerance <= 0.
        || params.tolerance > 1.
        || !params.max_motion.is_finite()
        || params.max_motion <= 0.
        || params.max_motion > 1e6
        || params.incoming.len() != 3
        || params.position_guides.len() > 64
        || params
            .position_guides
            .iter()
            .any(|g| g.anchor.iter().chain(&g.position).any(|x| !x.is_finite()))
        || !params.anchor_tolerance.is_finite()
        || params.anchor_tolerance <= 0.
        || !params.max_distance.is_finite()
        || params.max_distance <= 0.
        || params.max_distance > 1e6
        || params
            .boundary_anchor
            .iter()
            .chain(&params.center_anchor)
            .chain(&params.radial_anchor)
            .any(|x| !x.is_finite())
    {
        return Err(invalid(
            "profile junction requires 1..256 distinct quads, three incoming sections, phase 0 or 1, finite anchors and positive bounded tolerances",
        ));
    }
    boundary_extrude::source_budget(source)?;
    let selected = select_faces(source, faces)?;
    if selected.len() != faces.len() {
        return Err(invalid("profile junction source faces must be distinct"));
    }
    let original = selected
        .iter()
        .map(|id| {
            let f = &source.faces[id];
            if f.vertices.len() != 4 || !f.hole_starts.is_empty() {
                return Err(unsupported(
                    "profile junction requires source quads without holes",
                ));
            }
            Ok(f.vertices.clone())
        })
        .collect::<Result<Vec<_>, ModelError>>()?;
    let (mut boundary, _) = quad_junction::disk(&original, None)?;
    let unique_anchor = |ids: &[VertexId], anchor: [f64; 3]| -> Result<VertexId, ModelError> {
        let mut ranked = ids
            .iter()
            .map(|&v| {
                let d = std::array::from_fn(|k| f64::from(source.vertices[&v][k]) - anchor[k]);
                (dot(d, d), v)
            })
            .collect::<Vec<_>>();
        ranked.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        if ranked
            .iter()
            .filter(|(d, _)| *d <= params.anchor_tolerance.powi(2))
            .count()
            != 1
        {
            return Err(invalid(
                "profile junction anchors must match exactly one source vertex within tolerance",
            ));
        }
        Ok(ranked[0].1)
    };
    let anchor = unique_anchor(&boundary, params.boundary_anchor)?;
    let start = boundary.iter().position(|v| *v == anchor).unwrap();
    boundary.rotate_left(start);
    let bset = boundary.iter().copied().collect::<BTreeSet<_>>();
    let all = original.iter().flatten().copied().collect::<BTreeSet<_>>();
    let interior = all.difference(&bset).copied().collect::<Vec<_>>();
    let center = unique_anchor(&interior, params.center_anchor)?;
    let mut star = original
        .iter()
        .filter(|q| q.contains(&center))
        .map(|q| {
            let mut q = q.clone();
            let i = q.iter().position(|v| *v == center).unwrap();
            q.rotate_left(i);
            q
        })
        .collect::<Vec<_>>();
    if star.len() != 10 {
        return Err(unsupported(
            "profile junction requires a complete ten-quad interior star",
        ));
    }
    // Anchor ordering in topology, independent of face input ordering.
    let radial = unique_anchor(
        &star.iter().map(|q| q[1]).collect::<Vec<_>>(),
        params.radial_anchor,
    )?;
    let initial = star.iter().position(|q| q[1] == radial).unwrap();
    let mut ordered = vec![star.remove(initial)];
    while !star.is_empty() {
        let next = star
            .iter()
            .position(|q| q[1] == ordered.last().unwrap()[3])
            .ok_or_else(|| unsupported("profile junction star must form one oriented fan"))?;
        ordered.push(star.remove(next));
    }
    if ordered.last().unwrap()[3] != ordered[0][1] {
        return Err(unsupported("profile junction star must close"));
    }
    // One complete edge-adjacent collar around the central star. This small
    // core alone is replaced; the selected full-profile disk has its own cap.
    let star_pairs = ordered
        .iter()
        .flat_map(|q| (0..4).map(move |i| key([q[i], q[(i + 1) % 4]])))
        .collect::<BTreeSet<_>>();
    let core_faces = selected
        .iter()
        .filter(|id| {
            let q = &source.faces[id].vertices;
            (0..4).any(|i| star_pairs.contains(&key([q[i], q[(i + 1) % 4]])))
        })
        .copied()
        .collect::<Vec<_>>();
    if core_faces.len() > 64 {
        return Err(unsupported(
            "profile junction generated core exceeds 64 faces",
        ));
    }
    let core_original = core_faces
        .iter()
        .map(|id| source.faces[id].vertices.clone())
        .collect::<Vec<_>>();
    let (core_boundary, _) = quad_junction::disk(&core_original, None)?;
    let core_boundary_set = core_boundary.iter().copied().collect::<BTreeSet<_>>();
    let core_all = core_original
        .iter()
        .flatten()
        .copied()
        .collect::<BTreeSet<_>>();
    let core_interior = core_all
        .difference(&core_boundary_set)
        .copied()
        .collect::<Vec<_>>();
    if !core_interior.contains(&center) || !core_boundary_set.is_disjoint(&bset) {
        return Err(unsupported(
            "profile junction requires a complete interior core and surrounding full-profile collar",
        ));
    }
    let mut quads = core_original
        .iter()
        .filter(|q| !q.contains(&center))
        .cloned()
        .collect::<Vec<_>>();
    for i in (params.phase as usize..10 + params.phase as usize).step_by(2) {
        let a = &ordered[i % 10];
        let b = &ordered[(i + 1) % 10];
        // Remove center--a[3], replacing it by a[1]--b[2].
        quads.push(vec![a[1], a[2], a[3], b[2]]);
        quads.push(vec![a[1], b[2], b[3], center]);
    }
    let ids = core_boundary
        .iter()
        .chain(&core_interior)
        .copied()
        .collect::<Vec<_>>();
    let indices = ids
        .iter()
        .enumerate()
        .map(|(i, &v)| (v, i as u32))
        .collect::<BTreeMap<_, _>>();
    let topology = quad_junction::QuadJunctionTopology::Authored {
        quads: quads
            .iter()
            .map(|q| std::array::from_fn(|k| indices[&q[k]]))
            .collect(),
    };
    let mut claimed = BTreeSet::new();
    let mut sections = vec![];
    for incoming in &params.incoming {
        let start = incoming.boundary_start as usize;
        let count = incoming.boundary_count as usize;
        if start >= boundary.len() || count < 5 || count > boundary.len() {
            return Err(invalid(
                "profile junction incoming sections require at least five consecutive boundary vertices",
            ));
        }
        let section = (0..count)
            .map(|i| boundary[(start + i) % boundary.len()])
            .collect::<Vec<_>>();
        if section.iter().any(|v| !claimed.insert(*v)) {
            return Err(invalid(
                "profile junction incoming sections must be disjoint",
            ));
        }
        sections.push(section);
    }
    let floor = |x: f64| -> Result<f32, ModelError> {
        let y = x as f32;
        let y = if f64::from(y) > x { y.next_down() } else { y };
        if !y.is_finite() || y <= 0. {
            Err(unsupported(
                "profile junction bound is unresolved in represented precision",
            ))
        } else {
            Ok(y)
        }
    };
    let mut points = ids
        .iter()
        .map(|v| source.vertices[v].map(f64::from))
        .collect::<Vec<_>>();
    let n = core_boundary.len();
    let scale = (0..n)
        .map(|i| {
            let d = std::array::from_fn(|k| points[i][k] - points[(i + 1) % n][k]);
            dot(d, d).sqrt()
        })
        .fold(f64::INFINITY, f64::min);
    if !scale.is_finite() || scale <= 0. {
        return Err(invalid("profile junction core has invalid scale"));
    }
    let mut pins = BTreeSet::new();
    for guide in &params.position_guides {
        let v = unique_anchor(&core_interior, guide.anchor)?;
        let i = indices[&v] as usize;
        if !pins.insert(i) {
            return Err(invalid(
                "profile junction position guides must address distinct core interior vertices",
            ));
        }
        points[i] = guide.position;
    }
    // Source area frame: rigid transforms and source winding determine the
    // chart, never a fixed world axis. Corrections remain tangent to this frame.
    let mut normal = [0.; 3];
    for q in &core_original {
        for i in 0..4 {
            let origin = source.vertices[&center].map(f64::from);
            let a = std::array::from_fn(|k| f64::from(source.vertices[&q[i]][k]) - origin[k]);
            let b =
                std::array::from_fn(|k| f64::from(source.vertices[&q[(i + 1) % 4]][k]) - origin[k]);
            let cross = cross(a, b);
            for k in 0..3 {
                normal[k] += cross[k];
            }
        }
    }
    let length = dot(normal, normal).sqrt();
    if !length.is_finite() || length <= 0. {
        return Err(unsupported(
            "profile junction core requires a resolvable area frame",
        ));
    }
    let normal = normal.map(|v| v / length);
    let local_quads = quads
        .iter()
        .map(|q| std::array::from_fn::<_, 4, _>(|k| indices[&q[k]] as usize))
        .collect::<Vec<_>>();
    let margin = 0.01 * scale * scale;
    let deficit = |p: &[[f64; 3]]| {
        local_quads
            .iter()
            .flat_map(|q| (0..4).map(move |i| [q[(i + 3) % 4], q[i], q[(i + 1) % 4]]))
            .map(|[a, b, c]| {
                let ab = std::array::from_fn(|k| p[b][k] - p[a][k]);
                let bc = std::array::from_fn(|k| p[c][k] - p[b][k]);
                (margin - dot(cross(ab, bc), normal)).max(0.) / (scale * scale)
            })
            .fold(0., f64::max)
    };
    let mut converged = false;
    for _ in 0..params.iterations {
        for q in &local_quads {
            for i in 0..4 {
                let abc = [q[(i + 3) % 4], q[i], q[(i + 1) % 4]];
                let [a, b, c] = abc.map(|j| points[j]);
                let ab = std::array::from_fn(|k| b[k] - a[k]);
                let bc = std::array::from_fn(|k| c[k] - b[k]);
                let area = dot(cross(ab, bc), normal);
                if area >= margin {
                    continue;
                }
                let gradients = [
                    cross(std::array::from_fn(|k| b[k] - c[k]), normal),
                    cross(std::array::from_fn(|k| c[k] - a[k]), normal),
                    cross(std::array::from_fn(|k| a[k] - b[k]), normal),
                ];
                let denom = abc
                    .iter()
                    .zip(&gradients)
                    .filter(|(j, _)| **j >= n && !pins.contains(*j))
                    .map(|(_, g)| dot(*g, *g))
                    .sum::<f64>();
                if !denom.is_finite() || denom <= 0. {
                    continue;
                }
                for (&j, g) in abc.iter().zip(gradients) {
                    if j >= n && !pins.contains(&j) {
                        for (k, value) in g.iter().enumerate() {
                            points[j][k] += 0.8 * (margin - area) / denom * value;
                        }
                    }
                }
            }
        }
        if deficit(&points) <= params.tolerance * 0.25 {
            converged = true;
            break;
        }
    }
    if !converged {
        return Err(unsupported(
            "profile junction convex corner solve did not converge",
        ));
    }
    for (i, point) in points[n..].iter().enumerate() {
        let old = source.vertices[&core_interior[i]].map(f64::from);
        let d = std::array::from_fn(|k| point[k] - old[k]);
        if !dot(d, d).is_finite() || dot(d, d).sqrt() > params.max_motion {
            return Err(unsupported(
                "profile junction ideal core exceeds max_motion",
            ));
        }
    }
    let precise = points[n..].to_vec();
    let guides = precise
        .iter()
        .map(|&p| boundary_extrude::represented(p, scale))
        .collect::<Result<Vec<_>, _>>()?;
    for (i, p) in guides.iter().enumerate() {
        points[n + i] = p.map(f64::from);
        let old = source.vertices[&core_interior[i]].map(f64::from);
        let d = std::array::from_fn(|k| points[n + i][k] - old[k]);
        if dot(d, d).sqrt() > params.max_motion {
            return Err(unsupported("profile junction core exceeds max_motion"));
        }
    }
    if deficit(&points) > params.tolerance {
        return Err(unsupported(
            "profile junction represented core fails residual tolerance",
        ));
    }
    let mut plan = quad_patch_replace::build(
        source,
        &core_faces,
        &quad_patch_replace::QuadPatchReplaceParams {
            boundary_anchor: source.vertices[&core_boundary[0]],
            anchor_tolerance: floor(params.anchor_tolerance.min(scale))?,
            interior_points: guides,
            topology,
            max_distance: floor(params.max_distance)?,
            reference: None,
        },
    )?;
    let targets = plan.vertex_roles["interior"]
        .iter()
        .copied()
        .zip(precise)
        .collect::<BTreeMap<_, _>>();
    boundary_resample::audit(&plan.topology, &targets, &plan.output_roles["patch"])?;
    let core = plan.output_roles["patch"].clone();
    let core_set = core_faces.iter().copied().collect::<BTreeSet<_>>();
    let mut full = selected
        .iter()
        .filter(|id| !core_set.contains(id))
        .copied()
        .collect::<Vec<_>>();
    full.extend(&core);
    plan.output_roles.insert("core".into(), core);
    plan.output_roles.insert("faces".into(), full.clone());
    plan.output_roles.insert("patch".into(), full);
    if let Some(edges) = plan.edge_roles.remove("boundary") {
        plan.edge_roles.insert("core_boundary".into(), edges);
    }
    let pairs = (0..boundary.len())
        .map(|i| key([boundary[i], boundary[(i + 1) % boundary.len()]]))
        .collect::<BTreeSet<_>>();
    boundary_extrude::install_edge_role(&mut plan, "boundary", &pairs);
    plan.vertex_roles.insert(
        "core_boundary".into(),
        plan.vertex_roles["boundary"].clone(),
    );
    plan.vertex_roles.insert("boundary".into(), boundary);
    for (i, section) in sections.into_iter().enumerate() {
        plan.vertex_roles
            .insert(format!("incoming_section_{i}"), section);
    }
    let new_center =
        plan.vertex_roles["interior"][core_interior.iter().position(|v| *v == center).unwrap()];
    plan.vertex_roles
        .insert("junction_center".into(), vec![new_center]);
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Deserialize)]
    struct Fixture {
        source: PolyMesh,
        faces: Vec<FaceId>,
        params: Params,
    }
    fn fixture() -> Fixture {
        serde_json::from_str(include_str!("../tests/fixtures/profile-junction.json")).unwrap()
    }
    #[test]
    fn retained_full_profile_guides_preserve_fields_and_sections() {
        let Fixture {
            source,
            faces,
            params,
        } = fixture();
        assert_eq!(source.faces.len(), 217);
        assert_eq!(faces.len(), 170);
        let plan = build(&source, &faces, &params).unwrap();
        assert_eq!(plan.output_roles["patch"].len(), 170);
        assert_eq!(plan.output_roles["faces"], plan.output_roles["patch"]);
        assert_eq!(plan.output_roles["core"].len(), 30);
        assert_eq!(plan.vertex_roles["boundary"].len(), 80);
        assert_eq!(plan.edge_roles["boundary"].len(), 80);
        assert_eq!(plan.edge_roles["core_boundary"].len(), 32);
        for role in [
            "boundary",
            "incoming_section_0",
            "incoming_section_1",
            "incoming_section_2",
        ] {
            for v in &plan.vertex_roles[role] {
                assert_eq!(source.vertices[v], plan.topology.vertices[v]);
            }
        }
        for edge in &plan.edge_roles["boundary"] {
            assert_eq!(source.edges[edge], plan.topology.edges[edge]);
        }
        for (&id, f) in &source.faces {
            if let Some(kept) = plan.topology.faces.get(&id) {
                assert_eq!(f, kept);
                assert_eq!(
                    source.game_attributes.uv1.get(&id),
                    plan.topology.game_attributes.uv1.get(&id)
                );
                assert_eq!(
                    source.game_attributes.colors.get(&id),
                    plan.topology.game_attributes.colors.get(&id)
                );
            }
        }
        for id in &plan.output_roles["core"] {
            assert_eq!(
                plan.topology.game_attributes.uv1.contains_key(id),
                !source.game_attributes.uv1.is_empty()
            );
            assert!(plan.topology.game_attributes.colors.contains_key(id));
            assert_eq!(plan.topology.faces[id].material, 3);
        }
        for guide in &params.position_guides {
            assert!(
                plan.vertex_roles["interior"]
                    .iter()
                    .any(|v| plan.topology.vertices[v].map(f64::from) == guide.position)
            );
        }
        let center = plan.vertex_roles["junction_center"][0];
        assert_eq!(
            plan.topology
                .edges
                .values()
                .filter(|e| e.vertices.contains(&center))
                .count(),
            5
        );
        let divided = evaluate_reference(
            &super::super::plan(
                &plan.topology,
                &Operation::Subdivide {
                    faces: plan.topology.faces.keys().copied().collect(),
                },
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(divided.faces.len(), 217 * 4);
    }
    #[test]
    fn retained_automatic_placement_rejects_unresolved_precision() {
        let Fixture {
            source,
            faces,
            mut params,
        } = fixture();
        params.position_guides.clear();
        assert!(build(&source, &faces, &params).is_err());
    }
    #[test]
    fn position_guides_reject_duplicates_missing_anchors_and_motion() {
        let Fixture {
            source,
            faces,
            params,
        } = fixture();
        let mut bad = params.clone();
        bad.position_guides.push(bad.position_guides[0].clone());
        assert!(
            build(&source, &faces, &bad)
                .unwrap_err()
                .to_string()
                .contains("distinct")
        );
        let mut bad = params.clone();
        bad.position_guides[0].anchor = [1e4; 3];
        assert!(
            build(&source, &faces, &bad)
                .unwrap_err()
                .to_string()
                .contains("exactly one")
        );
        let mut bad = params;
        bad.max_motion = 1e-8;
        assert!(
            build(&source, &faces, &bad)
                .unwrap_err()
                .to_string()
                .contains("max_motion")
        );
    }
}

#[cfg(test)]
mod portable_tests {
    use super::*;
    fn fixture() -> (PolyMesh, Vec<FaceId>, Params) {
        let mut text = String::from("v 0 0 0\n");
        for layer in 0..4 {
            for i in 0..20 {
                let angle = i as f64 * std::f64::consts::PI / 10.;
                let r = 1. + 0.2 * (i % 2) as f64 + 0.75 * layer as f64;
                text.push_str(&format!("v {} {} 0\n", r * angle.cos(), r * angle.sin()));
            }
        }
        for i in 0..10 {
            text.push_str(&format!(
                "f 1 {} {} {}\n",
                2 + 2 * i,
                3 + 2 * i,
                2 + (2 * i + 2) % 20
            ));
        }
        for layer in 0..3 {
            for i in 0..20 {
                let a = 2 + 20 * layer + i;
                let b = 2 + 20 * layer + (i + 1) % 20;
                text.push_str(&format!("f {a} {} {} {b}\n", a + 20, b + 20));
            }
        }
        let mut mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
            .unwrap()
            .mesh;
        for (&id, face) in &mesh.faces {
            mesh.game_attributes.uv1.insert(
                id,
                face.vertices
                    .iter()
                    .map(|v| {
                        let p = mesh.vertices[v];
                        [p[0] / 4., p[1] / 4.]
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
                    f64::from(p[0]).hypot(f64::from(p[1])) < 3.
                })
            })
            .map(|(&id, _)| id)
            .collect::<Vec<_>>();
        let original = faces
            .iter()
            .map(|id| mesh.faces[id].vertices.clone())
            .collect::<Vec<_>>();
        let (boundary, _) = quad_junction::disk(&original, None).unwrap();
        let params = Params {
            boundary_anchor: mesh.vertices[&boundary[0]].map(f64::from),
            center_anchor: [0.; 3],
            radial_anchor: [1., 0., 0.],
            anchor_tolerance: 1e-5,
            max_motion: 1.,
            iterations: 4096,
            tolerance: 1e-6,
            phase: 0,
            max_distance: 0.5,
            position_guides: vec![],
            incoming: vec![
                Incoming {
                    boundary_start: 0,
                    boundary_count: 5,
                },
                Incoming {
                    boundary_start: 7,
                    boundary_count: 5,
                },
                Incoming {
                    boundary_start: 14,
                    boundary_count: 5,
                },
            ],
        };
        (mesh, faces, params)
    }
    #[test]
    fn generated_core_preserves_full_boundary_exterior_and_incoming_sections() {
        let (source, faces, params) = fixture();
        let plan = build(&source, &faces, &params).unwrap();
        assert_eq!(plan.output_roles["patch"].len(), faces.len());
        assert_eq!(plan.output_roles["core"].len(), 30);
        for role in [
            "boundary",
            "incoming_section_0",
            "incoming_section_1",
            "incoming_section_2",
        ] {
            for v in &plan.vertex_roles[role] {
                assert_eq!(source.vertices[v], plan.topology.vertices[v]);
            }
        }
        for (&id, f) in &source.faces {
            if !faces.contains(&id) {
                assert_eq!(*f, plan.topology.faces[&id]);
            }
        }
        let mut shuffled = faces.clone();
        shuffled.reverse();
        assert_eq!(
            plan.topology,
            build(&source, &shuffled, &params).unwrap().topology
        );
    }
    #[test]
    fn strict_controls_and_motion_bounds_reject() {
        let (source, faces, mut params) = fixture();
        params.max_motion = 1e-9;
        assert!(build(&source, &faces, &params).is_err());
        params.max_motion = 1.;
        params.incoming[1].boundary_start = 0;
        assert!(build(&source, &faces, &params).is_err());
        let value = serde_json::to_value(&params).unwrap();
        let mut value = value.as_object().unwrap().clone();
        value.insert("unknown".into(), true.into());
        assert!(serde_json::from_value::<Params>(value.into()).is_err());
    }
    #[test]
    fn rotated_translated_and_reversed_frames_remain_supported() {
        let (mut source, faces, mut params) = fixture();
        let transform = |p: [f64; 3]| [p[2] + 3., p[0] - 2., p[1] + 1.];
        for p in source.vertices.values_mut() {
            *p = transform(p.map(f64::from)).map(|v| v as f32);
        }
        params.boundary_anchor = transform(params.boundary_anchor);
        params.center_anchor = transform(params.center_anchor);
        params.radial_anchor = transform(params.radial_anchor);
        build(&source, &faces, &params).unwrap();
        for (&id, f) in &mut source.faces {
            f.vertices.reverse();
            f.corner_uvs.reverse();
            source.game_attributes.uv1.get_mut(&id).unwrap().reverse();
        }
        rebuild_edges(&mut source).unwrap();
        build(&source, &faces, &params).unwrap();
    }
}
