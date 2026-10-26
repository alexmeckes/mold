//! Read-only influence of finite one-pass Catmull–Clark samples.
//!
//! Nonzero free influence is a local linear fact, not a feasibility result for
//! simultaneous targets, cage validity, or a bounded deformation solve.
use super::*;
use crate::subdivision_constraint::Position;
use crate::subdivision_surface::Sample;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FixedReason {
    Boundary,
    Pin,
    Exterior,
    Unselected,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Control {
    pub vertex: VertexId,
    pub weight: f64,
    /// Empty exactly when this control is free in the frozen selected domain.
    pub fixed_reasons: Vec<FixedReason>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SampleReport {
    pub sample: Sample,
    pub target: [f64; 3],
    pub actual_position: [f64; 3],
    /// Actual position minus the authored target.
    pub error_vector: [f64; 3],
    pub error: f64,
    /// Combined weights; exact binary64 zeros are omitted without a threshold.
    pub controls: Vec<Control>,
    pub fully_fixed: bool,
    /// Unavoidable error under this fixed domain, only when fully fixed.
    pub fixed_error: Option<f64>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub subdivision_levels: u32,
    pub selected_faces: Vec<FaceId>,
    pub selected_vertices: Vec<VertexId>,
    pub free_vertices: Vec<VertexId>,
    pub pins: Vec<VertexId>,
    pub samples: Vec<SampleReport>,
}

pub fn inspect(
    source: &PreciseMeshV1,
    faces: &[FaceId],
    pins: &[VertexId],
    samples: &[Position],
) -> Result<Report, ModelError> {
    let triangles = source.faces.values().fold(0usize, |n, f| {
        n.saturating_add(
            f.vertices
                .len()
                .saturating_add(f.hole_starts.len().saturating_mul(2))
                .saturating_sub(2),
        )
    });
    if source.faces.len() > 4096 || source.vertices.len() > 16384 || triangles > 16384 {
        return Err(unsupported(
            "precise influence source exceeds 4096 faces, 16384 vertices or 16384 triangles",
        ));
    }
    validate(source)?;
    let selected_faces = faces.iter().copied().collect::<BTreeSet<_>>();
    if !(1..=256).contains(&faces.len()) || selected_faces.len() != faces.len() {
        return Err(invalid(
            "precise influence requires 1..256 unique selected faces",
        ));
    }
    let polygons = faces
        .iter()
        .map(|id| {
            let f = source
                .faces
                .get(id)
                .ok_or_else(|| invalid("missing influence selected face"))?;
            if f.vertices.len() != 4 || !f.hole_starts.is_empty() || f.quad_diagonal.is_none() {
                return Err(unsupported(
                    "precise influence selected faces require represented quads",
                ));
            }
            Ok(f.vertices.clone())
        })
        .collect::<Result<Vec<_>, ModelError>>()?;
    let (boundary, _) = quad_junction::disk(&polygons, None)?;
    let selected = polygons.iter().flatten().copied().collect::<BTreeSet<_>>();
    let pinned = pins.iter().copied().collect::<BTreeSet<_>>();
    if selected.len() > 324 || pinned.len() != pins.len() || !pinned.is_subset(&selected) {
        return Err(invalid(
            "precise influence requires at most 324 selected vertices and unique selected pins",
        ));
    }
    if !(1..=256).contains(&samples.len()) {
        return Err(invalid("precise influence requires 1..256 samples"));
    }
    let exterior = source
        .faces
        .iter()
        .filter(|(f, _)| !selected_faces.contains(f))
        .flat_map(|(_, f)| f.vertices.iter().copied())
        .collect::<BTreeSet<_>>();
    let reasons = |v: &VertexId| {
        let mut out = vec![];
        if !selected.contains(v) {
            out.push(FixedReason::Unselected);
        }
        if boundary.contains(v) {
            out.push(FixedReason::Boundary);
        }
        if pinned.contains(v) {
            out.push(FixedReason::Pin);
        }
        if selected.contains(v) && exterior.contains(v) {
            out.push(FixedReason::Exterior);
        }
        out
    };
    let mut reports = Vec::with_capacity(samples.len());
    for position in samples {
        if position.target.iter().any(|x| !x.is_finite()) {
            return Err(invalid("precise influence target must be finite"));
        }
        let mut weights = BTreeMap::<VertexId, f64>::new();
        for (mask, coefficient) in fairing::sample_masks(source, &position.sample)? {
            for (vertex, weight) in mask {
                *weights.entry(vertex).or_default() += coefficient * weight;
            }
        }
        let controls = weights
            .into_iter()
            .filter(|(_, w)| *w != 0.)
            .map(|(vertex, weight)| Control {
                vertex,
                weight,
                fixed_reasons: reasons(&vertex),
            })
            .collect::<Vec<_>>();
        let actual_position =
            reconstruction::evaluate_samples(source, std::slice::from_ref(&position.sample))?[0];
        let error_vector = sub(actual_position, position.target);
        let error = error_vector.into_iter().fold(0f64, f64::hypot);
        if !error.is_finite() || controls.iter().any(|c| !c.weight.is_finite()) {
            return Err(invalid(
                "precise influence arithmetic exceeds finite binary64 range",
            ));
        }
        let fully_fixed = controls.iter().all(|c| !c.fixed_reasons.is_empty());
        reports.push(SampleReport {
            sample: position.sample.clone(),
            target: position.target,
            actual_position,
            error_vector,
            error,
            controls,
            fully_fixed,
            fixed_error: fully_fixed.then_some(error),
        });
    }
    Ok(Report {
        subdivision_levels: 1,
        selected_faces: faces.to_vec(),
        selected_vertices: selected.iter().copied().collect(),
        free_vertices: selected
            .iter()
            .filter(|v| reasons(v).is_empty())
            .copied()
            .collect(),
        pins: pins.to_vec(),
        samples: reports,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn plane() -> PreciseMeshV1 {
        let mut mesh = crate::evaluate_reference(
            &crate::plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Plane { size: [4.; 2] }),
            )
            .unwrap(),
        )
        .unwrap();
        for face in mesh.faces.values_mut() {
            face.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        }
        PreciseMeshV1::from(&mesh)
    }
    fn center(_mesh: &PreciseMeshV1, face: FaceId) -> Position {
        Position {
            sample: Sample {
                face,
                corner: 0,
                triangle: 0,
                barycentric: [0., 0., 1.],
            },
            target: [0.; 3],
        }
    }
    #[test]
    fn independent_face_center_weights_and_fixed_target_error() {
        let mesh = plane();
        let original = mesh.clone();
        let face = *mesh.faces.keys().next().unwrap();
        let mut sample = center(&mesh, face);
        sample.target = [0., 0., 1e-10];
        let r = inspect(&mesh, &[face], &[], &[sample.clone()]).unwrap();
        let s = &r.samples[0];
        assert_eq!(s.actual_position, [0.; 3]);
        assert_eq!(s.controls.len(), 4);
        assert!(
            s.controls
                .iter()
                .all(|c| c.weight == 0.25 && c.fixed_reasons == [FixedReason::Boundary])
        );
        assert_eq!(s.fixed_error, Some(1e-10));
        assert_eq!(s.target, sample.target);
        assert_eq!(mesh, original);
    }
    #[test]
    fn boundary_vertex_and_edge_masks_are_analytical() {
        let mesh = plane();
        let face = *mesh.faces.keys().next().unwrap();
        let q = &mesh.faces[&face];
        let mut s = center(&mesh, face);
        s.sample.barycentric = [1., 0., 0.];
        let r = inspect(&mesh, &[face], &[], &[s.clone()]).unwrap();
        let weights = r.samples[0]
            .controls
            .iter()
            .map(|c| (c.vertex, c.weight))
            .collect::<BTreeMap<_, _>>();
        assert_eq!(
            weights,
            BTreeMap::from([
                (q.vertices[0], 0.75),
                (q.vertices[1], 0.125),
                (q.vertices[3], 0.125)
            ])
        );
        s.sample.barycentric = [0., 1., 0.];
        let r = inspect(&mesh, &[face], &[], &[s]).unwrap();
        assert_eq!(r.samples[0].controls.len(), 2);
        assert!(r.samples[0].controls.iter().all(|c| c.weight == 0.5));
    }
    #[test]
    fn free_pinned_and_outside_patch_influence_are_distinguished() {
        let mesh = plane();
        let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
        let mesh =
            execute_reference(&super::super::subdivision::build(&mesh, &faces).unwrap()).unwrap();
        let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
        let sample = center(&mesh, faces[0]);
        let r = inspect(&mesh, &faces, &[], std::slice::from_ref(&sample)).unwrap();
        assert_eq!(r.free_vertices.len(), 1);
        assert!(!r.samples[0].fully_fixed);
        let pins = r.free_vertices.clone();
        let fixed = inspect(&mesh, &faces, &pins, std::slice::from_ref(&sample)).unwrap();
        assert!(fixed.samples[0].fully_fixed);
        assert!(
            fixed.samples[0]
                .controls
                .iter()
                .any(|c| c.fixed_reasons == [FixedReason::Pin])
        );
        let r = inspect(&mesh, &[faces[1]], &[], &[sample]).unwrap();
        assert!(r.samples[0].fully_fixed);
        assert!(
            r.samples[0]
                .controls
                .iter()
                .any(|c| c.fixed_reasons.contains(&FixedReason::Unselected))
        );
        assert!(
            inspect(
                &mesh,
                &faces,
                &[pins[0], pins[0]],
                &[center(&mesh, faces[0])]
            )
            .is_err()
        );
    }
    #[test]
    fn translated_mixed_sample_matches_reconstruction_evaluation_bit_exactly() {
        let mut mesh = plane();
        for point in mesh.vertices.values_mut() {
            point[0] += 1000000.0000000001;
            point[1] -= 1000000.0000000003;
            point[2] = 0.00000000000003;
        }
        let face = *mesh.faces.keys().next().unwrap();
        let mut position = center(&mesh, face);
        position.sample.barycentric = [0.2, 0.3, 0.5];
        let actual =
            reconstruction::evaluate_samples(&mesh, std::slice::from_ref(&position.sample))
                .unwrap()[0];
        position.target = actual;
        let report = inspect(&mesh, &[face], &[], &[position]).unwrap();
        assert_eq!(
            report.samples[0].actual_position.map(f64::to_bits),
            actual.map(f64::to_bits)
        );
        assert_eq!(report.samples[0].error, 0.);
    }
    #[test]
    fn malformed_samples_and_domains_reject_without_mutation() {
        let mesh = plane();
        let original = mesh.clone();
        let face = *mesh.faces.keys().next().unwrap();
        let mut s = center(&mesh, face);
        s.sample.barycentric = [f32::NAN, 0., 1.];
        assert!(inspect(&mesh, &[face], &[], &[s]).is_err());
        let mut s = center(&mesh, face);
        s.target[1] = f64::INFINITY;
        assert!(inspect(&mesh, &[face], &[], &[s]).is_err());
        assert!(inspect(&mesh, &[face, face], &[], &[center(&mesh, face)]).is_err());
        assert_eq!(mesh, original);
    }
    #[test]
    fn high_ids_and_sub_f32_target_differences_survive_report_json() {
        let mut mesh = plane();
        let ids = mesh.vertices.keys().copied().collect::<Vec<_>>();
        let remap = ids
            .iter()
            .enumerate()
            .map(|(i, &v)| (v, VertexId(9007199254740993 + i as u64)))
            .collect::<BTreeMap<_, _>>();
        mesh.vertices = mesh
            .vertices
            .into_iter()
            .map(|(v, p)| (remap[&v], p))
            .collect();
        for f in mesh.faces.values_mut() {
            for v in &mut f.vertices {
                *v = remap[v];
            }
        }
        for e in mesh.edges.values_mut() {
            e.vertices = e.vertices.map(|v| remap[&v]);
        }
        mesh.next_id = 9007199254741000;
        let face = *mesh.faces.keys().next().unwrap();
        let mut a = center(&mesh, face);
        a.target[0] = 1. + 1e-10;
        let mut b = a.clone();
        b.target[0] += 1e-10;
        assert_eq!(a.target[0] as f32, b.target[0] as f32);
        let report = inspect(&mesh, &[face], &[], &[a, b]).unwrap();
        assert_ne!(report.samples[0].error, report.samples[1].error);
        let json = serde_json::to_string(&report).unwrap();
        let decoded: Report = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, report);
        assert!(
            decoded.samples[0]
                .controls
                .iter()
                .all(|c| c.vertex.0 > 9007199254740992)
        );
    }
}
