//! CPU diagnostics comparing a transaction base with its private candidate.
//! Entity details in differences are scoped to `before` or `candidate`, never publication refs.
use crate::*;
use mesh_model::subdivision_surface::{self, Sample};
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Goal {
    PinnedVertices {
        target: program::Target,
        max_displacement: f64,
    },
    Topology {
        vertices: usize,
        edges: usize,
        faces: usize,
        components: usize,
        closed_components: usize,
    },
    PreserveAttributes {
        target: program::Target,
    },
    SampledGap {
        pairs: Vec<[program_surface_control::Sample<program::Target, f32>; 2]>,
        min: f64,
        max: f64,
    },
    /// Existing constrained-fairing finite-subdivision bending measure.
    FiniteBendingImprovement {
        target: program::Target,
        min_reduction: f64,
    },
}
pub type GuardSpec = Goal;
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GoalResult {
    pub index: usize,
    pub passed: bool,
    pub measured: Vec<f64>,
    pub message: String,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GuardReport {
    pub passed: bool,
    pub results: Vec<GoalResult>,
}
fn bound(v: f64) -> Result<()> {
    if v.is_finite() && v >= 0. {
        Ok(())
    } else {
        Err(DocumentError::Invalid(
            "goal bounds must be finite and nonnegative".into(),
        ))
    }
}
fn distance(a: [f32; 3], b: [f32; 3]) -> f64 {
    (0..3)
        .map(|k| (f64::from(a[k]) - f64::from(b[k])).powi(2))
        .sum::<f64>()
        .sqrt()
}
fn attributes_equal(a: &PolyMesh, b: &PolyMesh, e: EntityRef) -> bool {
    match e {
        EntityRef::Vertex(v) => {
            a.vertices.contains_key(&v)
                && b.vertices.contains_key(&v)
                && a.faces
                    .iter()
                    .filter(|(_, f)| f.vertices.contains(&v))
                    .all(|(&f, _)| attributes_equal(a, b, EntityRef::Face(f)))
        }
        EntityRef::Edge(e) => a.edges.get(&e) == b.edges.get(&e),
        EntityRef::Face(f) => {
            if a.game_attributes.colors.get(&f) != b.game_attributes.colors.get(&f)
                || a.game_attributes.uv1.get(&f) != b.game_attributes.uv1.get(&f)
            {
                false
            } else {
                match (a.faces.get(&f), b.faces.get(&f)) {
                    (Some(a), Some(b)) => {
                        a.corner_uvs == b.corner_uvs
                            && a.material == b.material
                            && a.shading == b.shading
                            && a.quad_diagonal == b.quad_diagonal
                            && a.hole_names == b.hole_names
                            && a.vertices == b.vertices
                            && a.hole_starts == b.hole_starts
                    }
                    _ => false,
                }
            }
        }
    }
}
/// Validate authored scalar/resource bounds before running transaction geometry.
pub fn validate(goals: &[Goal]) -> Result<()> {
    if goals.len() > 128 {
        return Err(DocumentError::Invalid("at most 128 goals".into()));
    }
    for goal in goals {
        match goal {
            Goal::PinnedVertices {
                max_displacement, ..
            } => bound(*max_displacement)?,
            Goal::FiniteBendingImprovement { min_reduction, .. } => bound(*min_reduction)?,
            Goal::SampledGap { pairs, min, max } => {
                bound(*min)?;
                bound(*max)?;
                if min > max || pairs.is_empty() || pairs.len() > 128 {
                    return Err(DocumentError::Invalid(
                        "gap requires ordered bounds and 1..128 pairs".into(),
                    ));
                }
                for sample in pairs.iter().flatten() {
                    if sample.triangle > 1
                        || sample.barycentric.iter().any(|x| !x.is_finite() || *x < 0.)
                        || (sample
                            .barycentric
                            .iter()
                            .map(|x| f64::from(*x))
                            .sum::<f64>()
                            - 1.)
                            .abs()
                            > 1e-6
                    {
                        return Err(DocumentError::Invalid("gap sample requires triangle 0..1 and finite nonnegative barycentric weights summing to one".into()));
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}
/// Targets resolve against the transaction base. Missing candidate entities fail assertions.
pub fn evaluate(before: &Content, after: &Content, goals: &[Goal]) -> Result<GuardReport> {
    validate(goals)?;
    let mut results = vec![];
    for (index, g) in goals.iter().enumerate() {
        let (passed, measured, message) = match g {
            Goal::PinnedVertices {
                target,
                max_displacement,
            } => {
                bound(*max_displacement)?;
                let s = target.resolve(before, "goal")?;
                if s.entities.is_empty()
                    || s.entities
                        .iter()
                        .any(|e| !matches!(e, EntityRef::Vertex(_)))
                {
                    return Err(DocumentError::Invalid(
                        "pin target requires vertices".into(),
                    ));
                }
                let mut max = 0f64;
                let mut exists = true;
                for e in s.entities {
                    if let EntityRef::Vertex(v) = e {
                        match (before.mesh.vertices.get(&v), after.mesh.vertices.get(&v)) {
                            (Some(a), Some(b)) => max = max.max(distance(*a, *b)),
                            _ => exists = false,
                        }
                    }
                }
                (
                    exists && max <= *max_displacement,
                    vec![max],
                    "base vertex displacement".into(),
                )
            }
            Goal::Topology {
                vertices,
                edges,
                faces,
                components,
                closed_components,
            } => {
                let t = topology(&after.mesh);
                (
                    t == [*vertices, *edges, *faces, *components, *closed_components],
                    t.map(|x| x as f64).to_vec(),
                    "candidate whole-mesh topology".into(),
                )
            }
            Goal::PreserveAttributes { target } => {
                let s = target.resolve(before, "goal")?;
                let passed = s
                    .entities
                    .iter()
                    .all(|&e| attributes_equal(&before.mesh, &after.mesh, e));
                (
                    passed,
                    vec![],
                    "base target attributes; vertex targets include incident base faces".into(),
                )
            }
            Goal::SampledGap { pairs, min, max } => {
                bound(*min)?;
                bound(*max)?;
                if min > max || pairs.is_empty() || pairs.len() > 128 {
                    return Err(DocumentError::Invalid(
                        "gap requires ordered bounds and 1..128 pairs".into(),
                    ));
                }
                let samples = pairs
                    .iter()
                    .flatten()
                    .map(|s| {
                        let selection = s.face.resolve(before, "goal sample")?;
                        let face = match selection.entities.as_slice() {
                            [EntityRef::Face(f)] => *f,
                            _ => {
                                return Err(DocumentError::Invalid(
                                    "gap sample target requires exactly one face".into(),
                                ));
                            }
                        };
                        if before
                            .mesh
                            .faces
                            .get(&face)
                            .map(|f| (&f.vertices, &f.hole_starts))
                            != after
                                .mesh
                                .faces
                                .get(&face)
                                .map(|f| (&f.vertices, &f.hole_starts))
                        {
                            return Err(DocumentError::Invalid(
                                "gap source face removed or changed topology".into(),
                            ));
                        }
                        Ok(Sample {
                            face,
                            corner: s.corner,
                            triangle: s.triangle,
                            barycentric: s.barycentric,
                        })
                    })
                    .collect::<Result<Vec<_>>>()?;
                let p = subdivision_surface::evaluate_samples(&after.mesh, &samples)
                    .map_err(DocumentError::Model)?;
                let gaps = p
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|p| {
                        (0..3)
                            .map(|k| (p[0][k] - p[1][k]).powi(2))
                            .sum::<f64>()
                            .sqrt()
                    })
                    .collect::<Vec<_>>();
                (
                    gaps.iter().all(|v| v.is_finite() && v >= min && v <= max),
                    gaps,
                    "candidate paired finite-subdivision sample gaps; not continuous clearance"
                        .into(),
                )
            }
            Goal::FiniteBendingImprovement {
                target,
                min_reduction,
            } => {
                bound(*min_reduction)?;
                let selected = target.resolve(before, "goal")?;
                let faces = selected
                    .entities
                    .iter()
                    .map(|e| match e {
                        EntityRef::Face(f) => Ok(*f),
                        _ => Err(DocumentError::Invalid(
                            "bending target requires faces".into(),
                        )),
                    })
                    .collect::<Result<Vec<_>>>()?;
                if faces.iter().any(|f| {
                    before
                        .mesh
                        .faces
                        .get(f)
                        .map(|f| (&f.vertices, &f.hole_starts))
                        != after
                            .mesh
                            .faces
                            .get(f)
                            .map(|f| (&f.vertices, &f.hole_starts))
                }) {
                    return Err(DocumentError::Invalid(
                        "bending source topology changed".into(),
                    ));
                }
                let mut scale = f64::INFINITY;
                for id in &faces {
                    if let Some(face) = before.mesh.faces.get(id) {
                        for (a, b) in face.boundary_corner_pairs().map_err(DocumentError::Model)? {
                            scale = scale.min(distance(
                                before.mesh.vertices[&face.vertices[a]],
                                before.mesh.vertices[&face.vertices[b]],
                            ));
                        }
                    }
                }
                let a = subdivision_surface::measure_finite_bending(&before.mesh, &faces, scale)
                    .map_err(DocumentError::Model)?;
                let b = subdivision_surface::measure_finite_bending(&after.mesh, &faces, scale)
                    .map_err(DocumentError::Model)?;
                (
                    a.is_finite() && b.is_finite() && b < a && a - b >= *min_reduction,
                    vec![a, b],
                    "finite-subdivision bending using fixed base edge normalization".into(),
                )
            }
        };
        results.push(GoalResult {
            index,
            passed,
            measured,
            message,
        });
    }
    Ok(GuardReport {
        passed: results.iter().all(|r| r.passed),
        results,
    })
}
fn topology(m: &PolyMesh) -> [usize; 5] {
    let mut incidence: BTreeMap<[VertexId; 2], Vec<FaceId>> = BTreeMap::new();
    let mut face_edges: BTreeMap<FaceId, Vec<[VertexId; 2]>> = BTreeMap::new();
    for (&id, face) in &m.faces {
        for (a, b) in face.boundary_corner_pairs().unwrap_or_default() {
            let mut edge = [face.vertices[a], face.vertices[b]];
            edge.sort();
            incidence.entry(edge).or_default().push(id);
            face_edges.entry(id).or_default().push(edge);
        }
    }
    let mut remaining = m.faces.keys().copied().collect::<BTreeSet<_>>();
    let mut components = 0;
    let mut closed = 0;
    while let Some(&first) = remaining.iter().next() {
        components += 1;
        remaining.remove(&first);
        let mut pending = vec![first];
        let mut is_closed = true;
        while let Some(f) = pending.pop() {
            let edges = face_edges.get(&f).map(Vec::as_slice).unwrap_or(&[]);
            if edges.is_empty() {
                is_closed = false;
            }
            for e in edges {
                let adjacent = &incidence[e];
                is_closed &= adjacent.len() == 2;
                for id in adjacent {
                    if remaining.remove(id) {
                        pending.push(*id);
                    }
                }
            }
        }
        if is_closed {
            closed += 1;
        }
    }
    [
        m.vertices.len(),
        m.edges.len(),
        m.faces.len(),
        components,
        closed,
    ]
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DifferenceReport {
    pub created_count: usize,
    pub removed_count: usize,
    pub moved_count: usize,
    /// Candidate-scoped entity IDs. These do not authorize later edits.
    pub candidate_created: Vec<EntityRef>,
    pub before_removed: Vec<EntityRef>,
    pub candidate_moved: Vec<EntityRef>,
    pub max_displacement: f64,
    /// Faces (UVs/material/shading/etc.) and edges (seam/crease/connectivity).
    pub changed_attribute_entities: usize,
    pub game_attributes_changed: bool,
    pub before_topology: [usize; 5],
    pub candidate_topology: [usize; 5],
    pub changed_output_roles: Vec<String>,
    pub changed_output_role_count: usize,
    pub detail_limit: usize,
}
fn entities(m: &PolyMesh) -> BTreeSet<EntityRef> {
    m.vertices
        .keys()
        .copied()
        .map(EntityRef::Vertex)
        .chain(m.edges.keys().copied().map(EntityRef::Edge))
        .chain(m.faces.keys().copied().map(EntityRef::Face))
        .collect()
}
pub fn difference(before: &Content, after: &Content, detail_limit: usize) -> DifferenceReport {
    let limit = detail_limit.min(256);
    let a = entities(&before.mesh);
    let b = entities(&after.mesh);
    let created = b.difference(&a).copied().collect::<Vec<_>>();
    let removed = a.difference(&b).copied().collect::<Vec<_>>();
    let mut moved = vec![];
    let mut max = 0f64;
    for (&v, &p) in &before.mesh.vertices {
        if let Some(&q) = after.mesh.vertices.get(&v) {
            let d = distance(p, q);
            if d > 0. {
                moved.push(EntityRef::Vertex(v));
                max = max.max(d);
            }
        }
    }
    let roles = before
        .outputs
        .keys()
        .chain(after.outputs.keys())
        .cloned()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter(|n| before.outputs.get(n) != after.outputs.get(n))
        .collect::<Vec<_>>();
    DifferenceReport {
        created_count: created.len(),
        removed_count: removed.len(),
        moved_count: moved.len(),
        candidate_created: created.into_iter().take(limit).collect(),
        before_removed: removed.into_iter().take(limit).collect(),
        candidate_moved: moved.into_iter().take(limit).collect(),
        max_displacement: max,
        changed_attribute_entities: a
            .intersection(&b)
            .filter(|&&e| {
                !matches!(e, EntityRef::Vertex(_))
                    && !attributes_equal(&before.mesh, &after.mesh, e)
            })
            .count(),
        game_attributes_changed: before.mesh.game_attributes != after.mesh.game_attributes,
        before_topology: topology(&before.mesh),
        candidate_topology: topology(&after.mesh),
        changed_output_role_count: roles.len(),
        changed_output_roles: roles.into_iter().take(limit).collect(),
        detail_limit: limit,
    }
}
/// Region membership resolves separately against base and private candidate. Counts
/// compare those two explicit regions; refs retain their corresponding scope.
/// Face targets include their boundary edges and vertices; edge targets include endpoints.
pub fn region_difference(
    before: &Content,
    after: &Content,
    target: &program::Target,
    detail_limit: usize,
) -> Result<DifferenceReport> {
    fn region(content: &Content, target: &program::Target) -> Result<Content> {
        let selection = target.resolve(content, "difference")?;
        let mut entities = selection.entities.into_iter().collect::<BTreeSet<_>>();
        let faces = entities
            .iter()
            .filter_map(|e| {
                if let EntityRef::Face(f) = e {
                    Some(*f)
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        let edge_lookup = content
            .mesh
            .edges
            .iter()
            .map(|(&id, e)| {
                let mut pair = e.vertices;
                pair.sort();
                (pair, id)
            })
            .collect::<BTreeMap<_, _>>();
        for f in faces {
            if let Some(face) = content.mesh.faces.get(&f) {
                for &v in &face.vertices {
                    entities.insert(EntityRef::Vertex(v));
                }
                for (a, b) in face.boundary_corner_pairs().map_err(DocumentError::Model)? {
                    let mut pair = [face.vertices[a], face.vertices[b]];
                    pair.sort();
                    if let Some(&id) = edge_lookup.get(&pair) {
                        entities.insert(EntityRef::Edge(id));
                    }
                }
            }
        }
        let edges = entities
            .iter()
            .filter_map(|e| {
                if let EntityRef::Edge(id) = e {
                    Some(*id)
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        for e in edges {
            if let Some(e) = content.mesh.edges.get(&e) {
                for &v in &e.vertices {
                    entities.insert(EntityRef::Vertex(v));
                }
            }
        }
        let mut c = content.clone();
        c.mesh
            .vertices
            .retain(|v, _| entities.contains(&EntityRef::Vertex(*v)));
        c.mesh
            .edges
            .retain(|e, _| entities.contains(&EntityRef::Edge(*e)));
        c.mesh
            .faces
            .retain(|f, _| entities.contains(&EntityRef::Face(*f)));
        c.mesh
            .game_attributes
            .colors
            .retain(|f, _| entities.contains(&EntityRef::Face(*f)));
        c.mesh
            .game_attributes
            .uv1
            .retain(|f, _| entities.contains(&EntityRef::Face(*f)));
        c.outputs.retain(|_, selection| {
            selection.entities.retain(|e| entities.contains(e));
            !selection.entities.is_empty()
        });
        Ok(c)
    }
    Ok(difference(
        &region(before, target)?,
        &region(after, target)?,
        detail_limit,
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn content() -> Content {
        let mut mesh = PolyMesh::default();
        mesh.vertices.insert(VertexId(1), [0.; 3]);
        Content {
            components: BTreeMap::new(),
            program: None,
            mesh,
            selections: BTreeMap::from([(
                "pin".into(),
                Selection {
                    entities: vec![EntityRef::Vertex(VertexId(1))],
                },
            )]),
            outputs: BTreeMap::new(),
        }
    }
    fn target() -> program::Target {
        program::Target {
            source: program::Source::Named { name: "pin".into() },
            entity_kind: EntityKind::Vertex,
            min_count: 1,
            max_count: 1,
        }
    }
    #[test]
    fn pins_use_base_identity_and_exact_authored_bound() {
        let a = content();
        let mut b = a.clone();
        b.mesh.vertices.get_mut(&VertexId(1)).unwrap()[0] = 1.;
        let g = Goal::PinnedVertices {
            target: target(),
            max_displacement: 0.5,
        };
        assert!(!evaluate(&a, &b, &[g]).unwrap().passed);
        let g = Goal::PinnedVertices {
            target: target(),
            max_displacement: 1.,
        };
        assert!(evaluate(&a, &b, &[g]).unwrap().passed);
        b.mesh.vertices.clear();
        assert!(
            !evaluate(
                &a,
                &b,
                &[Goal::PinnedVertices {
                    target: target(),
                    max_displacement: 1.
                }]
            )
            .unwrap()
            .passed
        );
    }
    #[test]
    fn invalid_bounds_rejected() {
        let c = content();
        assert!(
            evaluate(
                &c,
                &c,
                &[Goal::PinnedVertices {
                    target: target(),
                    max_displacement: f64::NAN
                }]
            )
            .is_err()
        );
    }
    #[test]
    fn differences_are_bounded_and_scoped() {
        let a = content();
        let mut b = a.clone();
        b.mesh.vertices.get_mut(&VertexId(1)).unwrap()[0] = 2.;
        b.mesh.vertices.insert(VertexId(2), [0.; 3]);
        let d = difference(&a, &b, 0);
        assert_eq!(
            (d.created_count, d.moved_count, d.max_displacement),
            (1, 1, 2.)
        );
        assert!(d.candidate_created.is_empty());
        let r = region_difference(&a, &b, &target(), 5).unwrap();
        assert_eq!(r.created_count, 0);
        assert_eq!(r.moved_count, 1);
    }
    fn face(vertices: Vec<VertexId>) -> mesh_model::PolyFace {
        mesh_model::PolyFace {
            quad_diagonal: None,
            shading: mesh_model::FaceShading::Flat,
            corner_uvs: vec![[0.; 2]; vertices.len()],
            vertices,
            material: 0,
            hole_starts: vec![],
            hole_names: vec![],
        }
    }
    #[test]
    fn point_touching_faces_are_separate_components() {
        let mut c = content();
        c.mesh
            .faces
            .insert(FaceId(2), face(vec![VertexId(1), VertexId(3), VertexId(4)]));
        c.mesh
            .faces
            .insert(FaceId(5), face(vec![VertexId(1), VertexId(6), VertexId(7)]));
        assert_eq!(topology(&c.mesh)[3], 2);
    }
    #[test]
    fn uv_changes_are_detected_without_topology_change_and_scope_is_local() {
        let mut a = content();
        a.mesh
            .faces
            .insert(FaceId(2), face(vec![VertexId(1), VertexId(3), VertexId(4)]));
        a.mesh
            .faces
            .insert(FaceId(5), face(vec![VertexId(6), VertexId(7), VertexId(8)]));
        let mut b = a.clone();
        b.mesh.faces.get_mut(&FaceId(2)).unwrap().corner_uvs[0][0] = 1.;
        assert_eq!(topology(&a.mesh), topology(&b.mesh));
        assert!(!attributes_equal(
            &a.mesh,
            &b.mesh,
            EntityRef::Face(FaceId(2))
        ));
        assert!(attributes_equal(
            &a.mesh,
            &b.mesh,
            EntityRef::Face(FaceId(5))
        ));
        b.mesh
            .game_attributes
            .uv1
            .insert(FaceId(5), vec![[1.; 2]; 3]);
        assert!(!attributes_equal(
            &a.mesh,
            &b.mesh,
            EntityRef::Face(FaceId(5))
        ));
    }
    #[test]
    fn gap_resolves_base_face_and_rejects_deleted_source() {
        let mut a = content();
        a.mesh
            .faces
            .insert(FaceId(2), face(vec![VertexId(1), VertexId(3), VertexId(4)]));
        a.selections
            .insert("face".into(), Selection::faces([FaceId(2)]));
        let mut b = a.clone();
        b.mesh.faces.clear();
        let t = program::Target {
            source: program::Source::Named {
                name: "face".into(),
            },
            entity_kind: EntityKind::Face,
            min_count: 1,
            max_count: 1,
        };
        let sample = program_surface_control::Sample {
            face: t,
            corner: 0,
            triangle: 0,
            barycentric: [1., 0., 0.],
        };
        let goal = Goal::SampledGap {
            pairs: vec![[sample.clone(), sample]],
            min: 0.,
            max: 1.,
        };
        assert!(
            evaluate(&a, &b, &[goal])
                .unwrap_err()
                .to_string()
                .contains("gap source face")
        );
    }
    fn grid() -> Content {
        let mut text = String::new();
        for y in 0..5 {
            for x in 0..5 {
                text.push_str(&format!("v {x} {y} 0\n"));
            }
        }
        for y in 0..4 {
            for x in 0..4 {
                let a = y * 5 + x + 1;
                text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 6, a + 5));
            }
        }
        let mut c = content();
        c.mesh = mesh_model::obj::import_obj(&text, &mesh_model::obj::ImportOptions::default(), 1)
            .unwrap()
            .mesh;
        for f in c.mesh.faces.values_mut() {
            f.quad_diagonal = Some(mesh_model::QuadDiagonal::ZeroTwo);
        }
        c.selections.insert(
            "patch".into(),
            Selection::faces(c.mesh.faces.keys().copied()),
        );
        c.selections.insert(
            "sample".into(),
            Selection::faces(c.mesh.faces.keys().copied().take(1)),
        );
        c
    }
    fn faces_target(name: &str, count: usize) -> program::Target {
        program::Target {
            source: program::Source::Named { name: name.into() },
            entity_kind: EntityKind::Face,
            min_count: count,
            max_count: count,
        }
    }
    #[test]
    fn finite_bending_flattening_has_independent_zero_expectation() {
        let flat = grid();
        let mut bump = flat.clone();
        for p in bump.mesh.vertices.values_mut() {
            if p[0] == 2. && p[1] == 2. {
                p[2] = 0.4;
            }
        }
        let goal = Goal::FiniteBendingImprovement {
            target: faces_target("patch", 16),
            min_reduction: 0.,
        };
        let report = evaluate(&bump, &flat, std::slice::from_ref(&goal)).unwrap();
        assert!(report.passed);
        assert!(report.results[0].measured[0] > 0.);
        assert!(report.results[0].measured[1] < 1e-25);
        assert!(!evaluate(&flat, &bump, &[goal]).unwrap().passed);
    }
    #[test]
    fn identical_finite_samples_have_zero_gap() {
        let c = grid();
        let sample = program_surface_control::Sample {
            face: faces_target("sample", 1),
            corner: 0,
            triangle: 0,
            barycentric: [1., 0., 0.],
        };
        let pairs = vec![[sample.clone(), sample]];
        assert!(
            evaluate(
                &c,
                &c,
                &[Goal::SampledGap {
                    pairs: pairs.clone(),
                    min: 0.,
                    max: 0.
                }]
            )
            .unwrap()
            .passed
        );
        assert!(
            !evaluate(
                &c,
                &c,
                &[Goal::SampledGap {
                    pairs,
                    min: 0.01,
                    max: 1.
                }]
            )
            .unwrap()
            .passed
        );
    }
}
