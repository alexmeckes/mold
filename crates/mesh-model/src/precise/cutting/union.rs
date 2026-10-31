//! Union retains the exterior pieces of the original represented triangles.
//! All classification, intersection and welding decisions use exact rationals.
use super::*;

pub const MAX_UNION_OPERAND_FACES: usize = 256;
pub const MAX_UNION_OPERAND_TRIANGLES: usize = 512;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UnionPlacementCheck {
    pub source: Box<PreciseMeshV1>,
    pub faces: Vec<FaceId>,
    pub tool_faces: Vec<FaceId>,
    pub tool_placement: placement::Params,
}

fn validate_source(
    mesh: &PreciseMeshV1,
    faces: &[FaceId],
    tool_faces: &[FaceId],
) -> Result<(), ModelError> {
    validate(mesh)?;
    let a = faces.iter().copied().collect::<BTreeSet<_>>();
    let b = tool_faces.iter().copied().collect::<BTreeSet<_>>();
    if faces.is_empty()
        || tool_faces.is_empty()
        || faces.len() > MAX_UNION_OPERAND_FACES
        || tool_faces.len() > MAX_UNION_OPERAND_FACES
        || a.len() != faces.len()
        || b.len() != tool_faces.len()
        || !a.is_disjoint(&b)
        || a.iter().chain(&b).any(|id| !mesh.faces.contains_key(id))
    {
        return Err(invalid(
            "precise solid union requires two disjoint sets of 1..256 unique live faces",
        ));
    }
    Ok(())
}

fn connected(mesh: &PreciseMeshV1, faces: &[FaceId]) -> bool {
    let mut by_vertex = BTreeMap::<VertexId, Vec<FaceId>>::new();
    for &f in faces {
        for &v in &mesh.faces[&f].vertices {
            by_vertex.entry(v).or_default().push(f);
        }
    }
    let mut visited = BTreeSet::new();
    let mut pending = vec![faces[0]];
    while let Some(f) = pending.pop() {
        if visited.insert(f) {
            for v in &mesh.faces[&f].vertices {
                pending.extend(
                    by_vertex[v]
                        .iter()
                        .copied()
                        .filter(|f| !visited.contains(f)),
                );
            }
        }
    }
    visited.len() == faces.len()
}

fn operand(
    mesh: &PreciseMeshV1,
    faces: &[FaceId],
    budget: &mut Budget,
) -> Result<(Vec<Polygon>, Vec<ExactPlane>), ModelError> {
    if !connected(mesh, faces) {
        return Err(unsupported(
            "precise solid union requires one connected solid per operand",
        ));
    }
    let polygons = selected_validated(mesh, faces)?;
    if polygons.len() > MAX_UNION_OPERAND_TRIANGLES {
        return Err(unsupported(
            "precise solid union operand exceeds 512 represented triangles",
        ));
    }
    let points = polygons
        .iter()
        .flat_map(|p| p.corners.iter().map(|c| c.p.clone()))
        .collect::<BTreeSet<_>>();
    let mut planes: Vec<ExactPlane> = vec![];
    for p in &polygons {
        let n = ecross(
            &esub(&p.corners[1].p, &p.corners[0].p),
            &esub(&p.corners[2].p, &p.corners[0].p),
        );
        let plane = ExactPlane {
            w: edot(&n, &p.corners[0].p),
            n,
        };
        if plane.n.iter().all(Zero::is_zero) {
            return Err(unsupported(
                "precise solid union rejects degenerate source facets",
            ));
        }
        for q in &points {
            budget.tick()?;
            if plane.at(q).is_positive() {
                return Err(unsupported(
                    "precise solid union requires outward convex operands in the represented coordinate domain",
                ));
            }
        }
        if !planes.iter().any(|old| {
            old.at(&p.corners[0].p).is_zero() && ecross(&old.n, &plane.n).iter().all(Zero::is_zero)
        }) {
            planes.push(plane);
        }
    }
    Ok((polygons, planes))
}

fn exterior(
    polygons: Vec<Polygon>,
    planes: &[ExactPlane],
    budget: &mut Budget,
) -> Result<Vec<Polygon>, ModelError> {
    let mut exterior = vec![];
    let mut removed = false;
    for original in polygons {
        let mut inside = Some(original.clone());
        let mut pieces = vec![];
        for plane in planes {
            let Some(p) = inside.take() else { break };
            let (outside, remainder) = split(p, plane, budget)?;
            if let Some(p) = outside {
                pieces.push(p);
            }
            inside = remainder;
        }
        if inside.is_some() {
            removed = true;
            exterior.extend(pieces);
        } else {
            // A later halfspace proves the entire immutable triangle misses the
            // finite solid. Keep its authored corners/diagonal/fields verbatim.
            exterior.push(original);
        }
        if exterior.len() > MAX_POLYGONS {
            return Err(unsupported(
                "precise solid union exterior fragment budget exceeded",
            ));
        }
    }
    if !removed || exterior.is_empty() {
        return Err(unsupported(
            "precise solid union requires strict transverse volume overlap; disjoint, touch-only and containment cases are unsupported",
        ));
    }
    Ok(exterior)
}

// Conformity intentionally retains exact collinear boundary stations. Projecting
// these to binary64 before selecting ears can create a tiny reversed turn and
// strand the rounded triangulator. Keep the canonical rational ring, preserving
// every station and certifying its oriented area and boundary incidence exactly.
pub(super) fn triangulate_polygon(
    p: &Polygon,
    budget: &mut Budget,
) -> Result<Vec<[usize; 3]>, ModelError> {
    let first = &p.corners[0].p;
    let normal = (1..p.corners.len() - 1)
        .map(|i| {
            ecross(
                &esub(&p.corners[i].p, first),
                &esub(&p.corners[i + 1].p, first),
            )
        })
        .find(|n| n.iter().any(|v| !v.is_zero()))
        .ok_or_else(|| unsupported("precise solid union collapsed polygon"))?;
    triangulation::triangulate(
        &p.corners,
        std::slice::from_ref(&(0..p.corners.len())),
        &normal,
        budget,
    )
}

fn compute_union(
    source: &PreciseMeshV1,
    faces: &[FaceId],
    tool_faces: &[FaceId],
    tool_placement: &placement::Params,
) -> Result<Output, ModelError> {
    validate_source(source, faces, tool_faces)?;
    let tool_ids = tool_faces.iter().copied().collect::<BTreeSet<_>>();
    let tool_vertices = tool_faces
        .iter()
        .flat_map(|f| source.faces[f].vertices.iter().copied())
        .collect::<BTreeSet<_>>();
    // Use the existing rigid-placement planner on an isolated complete operand.
    // Its arithmetic and precision guards remain authoritative; the overlapping
    // intermediate is private and never becomes a document or publication plan.
    let mut isolated = source.clone();
    isolated.faces.retain(|f, _| tool_ids.contains(f));
    isolated.vertices.retain(|v, _| tool_vertices.contains(v));
    isolated
        .edges
        .retain(|_, e| e.vertices.iter().all(|v| tool_vertices.contains(v)));
    isolated
        .game_attributes
        .colors
        .retain(|f, _| tool_ids.contains(f));
    isolated
        .game_attributes
        .uv1
        .retain(|f, _| tool_ids.contains(f));
    let placed = placement::build(&isolated, tool_faces, tool_placement)?;
    let mut working = source.clone();
    for v in &tool_vertices {
        working.vertices.insert(*v, placed.topology.vertices[v]);
    }
    let source = &working;
    let mut budget = Budget::default();
    let (a, planes_a) = operand(source, faces, &mut budget)?;
    let (b, planes_b) = operand(source, tool_faces, &mut budget)?;
    // The first version excludes all original vertex/facet-plane incidence.
    // In particular this rejects coplanar facets and vertex/edge tangencies
    // without snapping a coordinate or changing an exact classification.
    for (polygons, planes) in [(&a, &planes_b), (&b, &planes_a)] {
        for p in polygons {
            for c in &p.corners {
                for plane in planes {
                    budget.tick()?;
                    if plane.at(&c.p).is_zero() {
                        return Err(unsupported(
                            "precise solid union requires transverse intersections; coplanar facet and operand vertex/facet-plane contact are unsupported",
                        ));
                    }
                }
            }
        }
    }
    let mut polygons = exterior(a, &planes_b, &mut budget)?;
    polygons.extend(exterior(b, &planes_a, &mut budget)?);
    if polygons.len() > MAX_POLYGONS {
        return Err(unsupported("precise solid union fragment budget exceeded"));
    }
    conform(&mut polygons, &mut budget)?;
    if !boundary(&polygons)?.is_empty() {
        return Err(unsupported(
            "precise solid union exterior must form one welded closed surface",
        ));
    }
    let selected = faces.iter().chain(tool_faces).copied().collect::<Vec<_>>();
    let mut out = Output::new(source, &selected);
    out.exact_polygon_triangulation = true;
    // Append once so both operand surfaces share one exact coordinate weld map.
    out.append(
        source,
        &selected,
        polygons,
        [0.; 3],
        "positive",
        &mut budget,
    )?;
    let mut out = out.finish()?;
    // Placed tool corners use fresh immutable anchors, retaining the exact
    // authored binary64 placement targets through either executor. An existing
    // source vertex cannot serve as an anchor at a different coordinate.
    let scale = dimensional::feature(
        &out.mesh,
        &out.mesh.faces.keys().copied().collect::<Vec<_>>(),
    )?
    .min(out.source_scale);
    let mut remap = BTreeMap::new();
    for old in &tool_vertices {
        if let Some(target) = out.mesh.vertices.remove(old) {
            let new = VertexId(alloc(&mut out.mesh)?);
            out.mesh.vertices.insert(new, target);
            out.anchors.insert(new, target);
            out.positions.push(PrecisePositionRecipeV1 {
                vertex: new,
                anchor_vertex: new,
                anchor: target,
                residual: [0.; 3],
                offset: [0.; 3],
                target,
                max_error: scale * 1e-12,
            });
            remap.insert(*old, new);
        }
    }
    for face in out.mesh.faces.values_mut() {
        for v in &mut face.vertices {
            if let Some(new) = remap.get(v) {
                *v = *new;
            }
        }
    }
    for edge in out.mesh.edges.values_mut() {
        if edge.vertices.iter().any(|v| remap.contains_key(v)) {
            edge.vertices = key(edge.vertices.map(|v| remap.get(&v).copied().unwrap_or(v)));
        }
    }
    if out.positions.len() > 8192 || out.mesh.vertices.len() > 100000 {
        return Err(unsupported(
            "precise solid union final vertex budget exceeded",
        ));
    }
    let a_ids = faces.iter().copied().collect::<BTreeSet<_>>();
    let mut source_role = vec![];
    let mut tool_role = vec![];
    for &id in &out.roles["faces"] {
        let parent = out.provenance.get(&id).map_or(id, |p| p[0]);
        if a_ids.contains(&parent) {
            source_role.push(id);
        } else {
            tool_role.push(id);
        }
    }
    let all = out.roles["faces"].clone();
    if !connected(&out.mesh, &all) {
        return Err(unsupported(
            "precise solid union must produce one connected closed solid",
        ));
    }
    // The operand charts remain separate across the welded intersection. Their
    // corner fields/materials may be discontinuous, so this shared geometric
    // edge is an explicit chart seam while inherited crease values survive.
    let source_set = source_role.iter().copied().collect::<BTreeSet<_>>();
    let mut sides = BTreeMap::<[VertexId; 2], (bool, bool)>::new();
    for &id in &all {
        let face = &out.mesh.faces[&id];
        for (i, j) in face.boundary_corner_pairs()? {
            let side = sides
                .entry(key([face.vertices[i], face.vertices[j]]))
                .or_default();
            if source_set.contains(&id) {
                side.0 = true;
            } else {
                side.1 = true;
            }
        }
    }
    for edge in out.mesh.edges.values_mut() {
        if sides.get(&key(edge.vertices)) == Some(&(true, true)) {
            edge.seam = true;
        }
    }
    let untouched = out.roles["untouched"].clone();
    out.roles = [
        ("faces".into(), all),
        ("source".into(), source_role),
        ("tool".into(), tool_role),
        ("untouched".into(), untouched),
    ]
    .into();
    Ok(out)
}

pub fn plan_union(
    source: &PreciseMeshV1,
    faces: &[FaceId],
    tool_faces: &[FaceId],
    tool_placement: &placement::Params,
) -> Result<PreciseOperationPlanV1, ModelError> {
    let out = compute_union(source, faces, tool_faces, tool_placement)?;
    let plan = PreciseOperationPlanV1 {
        source: source.clone(),
        topology: out.mesh,
        positions: out.positions,
        authored_anchors: out.anchors,
        geometry_checks: vec![
            PreciseGeometryCheckV1::UnionPlacement {
                check: Box::new(UnionPlacementCheck {
                    source: Box::new(source.clone()),
                    faces: faces.to_vec(),
                    tool_faces: tool_faces.to_vec(),
                    tool_placement: tool_placement.clone(),
                }),
            },
            PreciseGeometryCheckV1::ConstructedSolid {
                faces: out.roles["faces"].clone(),
            },
        ],
        audit: None,
        output_roles: out.roles,
        vertex_roles: BTreeMap::new(),
        edge_roles: BTreeMap::new(),
        provenance: out.provenance,
    };
    validate_plan(&plan)?;
    execute_reference(&plan)?;
    Ok(plan)
}

pub(in crate::precise) fn check_binding(
    plan: &PreciseOperationPlanV1,
    check: &UnionPlacementCheck,
) -> Result<(), ModelError> {
    if !reconstruction::source_equal(&plan.source, &check.source) {
        return Err(invalid(
            "precise solid union retained source differs from immutable plan source",
        ));
    }
    let expected = compute_union(
        &check.source,
        &check.faces,
        &check.tool_faces,
        &check.tool_placement,
    )?;
    if plan.output_roles != expected.roles
        || plan.provenance != expected.provenance
        || plan.authored_anchors != expected.anchors
        || plan.positions != expected.positions
        || !plan.vertex_roles.is_empty()
        || !plan.edge_roles.is_empty()
        || plan.audit.is_some()
    {
        return Err(invalid(
            "precise solid union recipes, ancestry or named roles differ from source-bound construction",
        ));
    }
    Ok(())
}
pub(in crate::precise) fn check_placement(
    mesh: &PreciseMeshV1,
    check: &UnionPlacementCheck,
) -> Result<(), ModelError> {
    let expected = compute_union(
        &check.source,
        &check.faces,
        &check.tool_faces,
        &check.tool_placement,
    )?
    .mesh;
    if !reconstruction::source_equal(&expected, mesh) {
        return Err(unsupported(
            "precise solid union output differs from exact source-bound construction",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn append_box(mesh: &PreciseMeshV1, bounds: [f64; 4], material: u32) -> PreciseMeshV1 {
        let [x0, x1, y0, y1] = bounds;
        let source = profile_solid::ProfileSource {
            outer: vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]],
            holes: vec![],
            detail_roles: false,
            material,
            shading: FaceShading::Flat,
            colors: Some(vec![
                if material == 11 {
                    [0.75, 0.25, 0.5, 1.]
                } else {
                    [0.25, 0.5, 0.75, 1.]
                };
                4
            ]),
            uv1: true,
        };
        execute_reference(
            &profile_solid::build(
                mesh,
                &source,
                &profile_solid::Params::Draft {
                    height: 1.,
                    top_offset: 0.,
                },
            )
            .unwrap(),
        )
        .unwrap()
    }
    fn fixture() -> (PreciseMeshV1, Vec<FaceId>, Vec<FaceId>, placement::Params) {
        let mut mesh = append_box(&PreciseMeshV1::default(), [0., 2., 0., 1.], 7);
        for p in mesh.vertices.values_mut() {
            p[2] -= 0.5;
        }
        let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
        mesh = append_box(&mesh, [10., 12., -0.5, 0.5], 11);
        let tool = mesh
            .faces
            .keys()
            .copied()
            .filter(|f| !faces.contains(f))
            .collect();
        let placement = placement::Params {
            matrix: [[0.6, -0.8, 0.], [0.8, 0.6, 0.], [0., 0., 1.]],
            offset: [-5.125, -7.5, -0.25],
        };
        (mesh, faces, tool, placement)
    }
    fn volume(mesh: &PreciseMeshV1, faces: &[FaceId]) -> f64 {
        triangles(mesh)
            .unwrap()
            .iter()
            .filter(|(f, _, _)| faces.contains(f))
            .map(|(_, _, p)| dot(p[0], cross(p[1], p[2])) / 6.)
            .sum()
    }
    fn assert_interpolated_fields(
        source: &PreciseMeshV1,
        plan: &PreciseOperationPlanV1,
        tool: &[FaceId],
        place: &placement::Params,
    ) {
        let mut placed = source.clone();
        for f in tool {
            for v in &source.faces[f].vertices {
                let p = source.vertices[v];
                placed.vertices.insert(
                    *v,
                    std::array::from_fn(|k| dot(place.matrix[k], p) + place.offset[k]),
                );
            }
        }
        for (&id, parents) in &plan.provenance {
            let parent = parents[0];
            let f = &placed.faces[&parent];
            let child = &plan.topology.faces[&id];
            assert_eq!(child.material, f.material);
            assert_eq!(child.shading, f.shading);
            for (i, v) in child.vertices.iter().enumerate() {
                let q = placed
                    .vertices
                    .get(v)
                    .copied()
                    .unwrap_or(plan.topology.vertices[v]);
                let mut found = false;
                for t in face_indices(&placed, f).unwrap() {
                    let p = t.map(|i| placed.vertices[&f.vertices[i]]);
                    let e = sub(p[1], p[0]);
                    let g = sub(p[2], p[0]);
                    let h = sub(q, p[0]);
                    let ee = dot(e, e);
                    let gg = dot(g, g);
                    let eg = dot(e, g);
                    let det = ee * gg - eg * eg;
                    let b = (dot(h, e) * gg - dot(h, g) * eg) / det;
                    let c = (dot(h, g) * ee - dot(h, e) * eg) / det;
                    let weights = [1. - b - c, b, c];
                    if weights.iter().any(|w| *w < -1e-10) {
                        continue;
                    }
                    for k in 0..2 {
                        let uv = (0..3)
                            .map(|j| weights[j] * f64::from(f.corner_uvs[t[j]][k]))
                            .sum::<f64>();
                        let uv1 = (0..3)
                            .map(|j| {
                                weights[j] * f64::from(placed.game_attributes.uv1[&parent][t[j]][k])
                            })
                            .sum::<f64>();
                        assert!((f64::from(child.corner_uvs[i][k]) - uv).abs() < 2e-6);
                        assert!(
                            (f64::from(plan.topology.game_attributes.uv1[&id][i][k]) - uv1).abs()
                                < 2e-6
                        );
                    }
                    assert_eq!(
                        plan.topology.game_attributes.colors[&id][i],
                        placed.game_attributes.colors[&parent][0]
                    );
                    found = true;
                    break;
                }
                assert!(
                    found,
                    "descendant point outside original represented triangle"
                );
            }
        }
    }
    #[test]
    fn precise_solid_union_volume_fields_welding_and_unrelated_component() {
        let (mesh, faces, tool, place) = fixture();
        let mut mesh = append_box(&mesh, [20., 21., 0., 1.], 23);
        for e in mesh.edges.values_mut() {
            e.seam = true;
            e.crease = 0.375;
            e.vertices.reverse();
        }
        let original = mesh.clone();
        let plan = plan_union(&mesh, &faces, &tool, &place).unwrap();
        let result = execute_reference(&plan).unwrap();
        // Independent prism intersection: footprint area 5/8, Z overlap 3/4.
        assert!((volume(&result, &plan.output_roles["faces"]) - 113. / 32.).abs() < 1e-11);
        assert_eq!(mesh, original);
        assert_eq!(
            plan.output_roles
                .keys()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            vec!["faces", "source", "tool", "untouched"]
        );
        assert!(!plan.output_roles["source"].is_empty());
        assert!(!plan.output_roles["tool"].is_empty());
        assert!(connected(&result, &plan.output_roles["faces"]));
        constructors::check_solid(&result, &plan.output_roles["faces"]).unwrap();
        assert_interpolated_fields(&mesh, &plan, &tool, &place);
        for f in &faces {
            for v in &mesh.faces[f].vertices {
                if let Some(actual) = result.vertices.get(v) {
                    assert_eq!(actual.map(f64::to_bits), mesh.vertices[v].map(f64::to_bits));
                }
            }
        }
        let source_faces = plan.output_roles["source"]
            .iter()
            .copied()
            .collect::<BTreeSet<_>>();
        let tool_faces = plan.output_roles["tool"]
            .iter()
            .copied()
            .collect::<BTreeSet<_>>();
        let mut seams = 0;
        for e in result.edges.values() {
            let owners = result
                .faces
                .iter()
                .filter(|(_, f)| e.vertices.iter().all(|v| f.vertices.contains(v)))
                .map(|(id, _)| id)
                .collect::<Vec<_>>();
            if owners.iter().any(|id| source_faces.contains(id))
                && owners.iter().any(|id| tool_faces.contains(id))
            {
                assert!(e.seam);
                seams += 1;
            }
        }
        assert!(seams >= 3);
        for f in &plan.output_roles["untouched"] {
            assert_eq!(result.faces[f], mesh.faces[f]);
            assert_eq!(
                result.game_attributes.colors[f],
                mesh.game_attributes.colors[f]
            );
            assert_eq!(result.game_attributes.uv1[f], mesh.game_attributes.uv1[f]);
            for v in &mesh.faces[f].vertices {
                assert_eq!(
                    result.vertices[v].map(f64::to_bits),
                    mesh.vertices[v].map(f64::to_bits)
                );
            }
        }
        let mut inherited = 0;
        for (id, edge) in &mesh.edges {
            if let Some(actual) = result.edges.get(id) {
                assert_eq!(actual.seam, edge.seam);
                assert_eq!(actual.crease, edge.crease);
                inherited += 1;
            }
        }
        assert!(inherited >= 12);
        let json = serde_json::to_string(&plan).unwrap();
        let recovered: PreciseOperationPlanV1 = serde_json::from_str(&json).unwrap();
        assert_eq!(execute_reference(&recovered).unwrap(), result);
    }
    #[test]
    fn precise_solid_union_unsupported_inputs_reject_without_changing_source() {
        let (mesh, faces, tool, place) = fixture();
        let original = mesh.clone();
        assert!(plan_union(&mesh, &faces[..faces.len() - 1], &tool, &place).is_err());
        assert!(plan_union(&mesh, &faces, &faces, &place).is_err());
        let identity = placement::Params {
            matrix: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            offset: [0.; 3],
        };
        assert!(plan_union(&mesh, &faces, &tool, &identity).is_err());
        let touching = placement::Params {
            offset: [-8., 0., 0.],
            ..identity.clone()
        };
        assert!(plan_union(&mesh, &faces, &tool, &touching).is_err());
        let coplanar = placement::Params {
            offset: [-9., 0.25, -0.5],
            ..identity.clone()
        };
        assert!(plan_union(&mesh, &faces, &tool, &coplanar).is_err());
        let mut invalid_rotation = place.clone();
        invalid_rotation.matrix[0][0] = 0.5;
        assert!(plan_union(&mesh, &faces, &tool, &invalid_rotation).is_err());
        let mut disconnected = faces.clone();
        disconnected.extend(&tool);
        assert!(plan_union(&mesh, &disconnected, &tool, &place).is_err());
        assert_eq!(mesh, original);
    }
    #[test]
    fn precise_solid_union_certificate_rejects_forged_source_roles_and_self_consistent_targets() {
        let (mesh, faces, tool, place) = fixture();
        let plan = plan_union(&mesh, &faces, &tool, &place).unwrap();
        let mut forged = plan.clone();
        forged.output_roles.get_mut("source").unwrap().clear();
        assert!(execute_reference(&forged).is_err());
        let mut forged = plan.clone();
        let r = &mut forged.positions[0];
        r.target[0] += 0.0001;
        r.anchor = r.target;
        forged.authored_anchors.insert(r.vertex, r.target);
        forged.topology.vertices.insert(r.vertex, r.target);
        assert!(execute_reference(&forged).is_err());
        let mut forged = plan;
        if let PreciseGeometryCheckV1::UnionPlacement { check } = &mut forged.geometry_checks[0] {
            check.tool_placement.offset[1] += 0.125;
        }
        assert!(execute_reference(&forged).is_err());
    }
}
