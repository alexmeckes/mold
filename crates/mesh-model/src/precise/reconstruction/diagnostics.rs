//! Read-only necessary conditions, never a nonlinear feasibility certificate.
use super::super::influence;
use super::*;

fn finite_distance(a: Point, b: Point) -> Result<f64, ModelError> {
    let delta = sub(a, b);
    let distance = delta.into_iter().fold(0f64, f64::hypot);
    if delta.iter().any(|x| !x.is_finite()) || !distance.is_finite() {
        return Err(invalid(
            "reconstruction diagnostic distance exceeds finite binary64 range",
        ));
    }
    Ok(distance)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct IndexedSample {
    pub kind: String,
    pub index: usize,
    pub corner: Option<usize>,
    pub influence: influence::SampleReport,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Conflict {
    pub first_frame: usize,
    pub first_corner: usize,
    pub second_frame: usize,
    pub second_corner: usize,
    pub target_distance: f64,
    pub strict_span_threshold: f64,
    pub shared_controls: Vec<influence::Control>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct FixedError {
    pub kind: String,
    pub index: usize,
    pub measured: f64,
    pub bound: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct PairwiseError {
    pub kind: String,
    pub first_index: usize,
    pub second_index: usize,
    pub measured: f64,
    pub bound: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ConflictDiagnostics {
    pub frame_mode: FrameMode,
    pub samples: Vec<IndexedSample>,
    pub shared_corner_conflicts: Vec<Conflict>,
    pub independently_fixed_errors: Vec<FixedError>,
    /// Pairwise necessary-condition violations, distinct from rigid contracts.
    pub pairwise_target_errors: Vec<PairwiseError>,
    /// Always unresolved: passing these necessary checks does not prove a solve.
    pub nonlinear_feasibility: String,
}

pub fn inspect(
    source: &PreciseMeshV1,
    faces: &[FaceId],
    pins: &[VertexId],
    params: &Params,
) -> Result<ConflictDiagnostics, ModelError> {
    let joint = &params.constraints;
    if joint.positions.len() > 256
        || joint.frames.len() > 64
        || (joint.positions.is_empty() && joint.frames.is_empty())
        || !joint.views.is_empty()
        || !joint.max_angle_radians.is_finite()
        || joint.max_angle_radians <= 0.
        || joint.max_angle_radians > std::f64::consts::PI
        || !joint.solver.max_error.is_finite()
        || joint.solver.max_error <= 0.
    {
        return Err(invalid(
            "invalid bounded reconstruction diagnostics constraints",
        ));
    }
    let mut report = ConflictDiagnostics {
        frame_mode: params.frame_mode,
        samples: vec![],
        shared_corner_conflicts: vec![],
        independently_fixed_errors: vec![],
        pairwise_target_errors: vec![],
        nonlinear_feasibility: "unresolved".into(),
    };
    let sample_report =
        |sample: surface::Sample, target: Point| -> Result<influence::SampleReport, ModelError> {
            Ok(influence::inspect(
                source,
                faces,
                pins,
                &[crate::subdivision_constraint::Position { sample, target }],
            )?
            .samples
            .remove(0))
        };
    let bound = f64::from(joint.solver.max_error);
    for (index, position) in joint.positions.iter().enumerate() {
        let r = sample_report(position.sample.clone(), position.target)?;
        if r.fully_fixed && r.error > bound {
            report.independently_fixed_errors.push(FixedError {
                kind: "position".into(),
                index,
                measured: r.error,
                bound,
            });
        }
        report.samples.push(IndexedSample {
            kind: "position".into(),
            index,
            corner: None,
            influence: r,
        });
    }
    let mut seen = BTreeMap::<Vec<(VertexId, u64)>, (usize, usize, Point)>::new();
    for (index, frame) in joint.frames.iter().enumerate() {
        if !faces.contains(&frame.sample.face) {
            return Err(invalid("reconstruction frame must address selected face"));
        }
        // Validate the authored address before corner support replaces its
        // barycentrics, including orientation frames with no center target.
        sample_masks(source, &frame.sample)?;
        let triangle = evaluate_samples(source, &corners(&frame.sample))?;
        let (normal, tangent, center, targets) = if params.frame_mode == FrameMode::RigidSourceSpan
        {
            frame_target(source, frame)?
        } else {
            let normal = unit(frame.normal)?;
            let tangent = match frame.tangent {
                Some(t) => {
                    let t = unit(t)?;
                    if dot(t, normal).abs() > 1e-10 {
                        return Err(invalid(
                            "orientation tangent must be orthogonal within 1e-10",
                        ));
                    }
                    t
                }
                None => [0.; 3],
            };
            let center = frame.center.unwrap_or([0.; 3]);
            if center.iter().any(|x| !x.is_finite()) {
                return Err(invalid("orientation center must be finite"));
            }
            (
                normal,
                tangent,
                center,
                [triangle[0], triangle[1], triangle[2]],
            )
        };
        let scale = finite_distance(triangle[1], triangle[0])?
            .max(finite_distance(triangle[2], triangle[0])?);
        let mut all_fixed = true;
        for (corner, (sample, target)) in
            corners(&frame.sample).into_iter().zip(targets).enumerate()
        {
            let r = sample_report(sample, target)?;
            all_fixed &= r.fully_fixed;
            if params.frame_mode == FrameMode::RigidSourceSpan {
                let identity = r
                    .controls
                    .iter()
                    .map(|c| (c.vertex, c.weight.to_bits()))
                    .collect::<Vec<_>>();
                if let Some(&(first_frame, first_corner, previous)) = seen.get(&identity) {
                    let distance = finite_distance(previous, target)?;
                    if distance > scale * 1e-10 {
                        report.shared_corner_conflicts.push(Conflict {
                            first_frame,
                            first_corner,
                            second_frame: index,
                            second_corner: corner,
                            target_distance: distance,
                            strict_span_threshold: scale * 1e-10,
                            shared_controls: r.controls.clone(),
                        });
                    }
                } else {
                    seen.insert(identity, (index, corner, target));
                }
                if r.fully_fixed && r.error > bound {
                    report.independently_fixed_errors.push(FixedError {
                        kind: format!("frame_corner_{corner}"),
                        index,
                        measured: r.error,
                        bound,
                    });
                }
            }
            report.samples.push(IndexedSample {
                kind: if params.frame_mode == FrameMode::Orientation {
                    "orientation_support".into()
                } else {
                    "frame_corner".into()
                },
                index,
                corner: Some(corner),
                influence: r,
            });
        }
        if all_fixed {
            let (actual_n, actual_t) =
                crate::subdivision_form::tri_frame([triangle[0], triangle[1], triangle[2]])?;
            for (kind, measured, limit) in [
                (
                    "normal",
                    crate::subdivision_form::angle(actual_n, normal),
                    joint.max_angle_radians,
                ),
                (
                    "tangent",
                    if frame.tangent.is_some() {
                        crate::subdivision_form::angle(actual_t, tangent)
                    } else {
                        0.
                    },
                    joint.max_angle_radians,
                ),
            ] {
                if measured > limit {
                    report.independently_fixed_errors.push(FixedError {
                        kind: kind.into(),
                        index,
                        measured,
                        bound: limit,
                    });
                }
            }
        }
        if params.frame_mode == FrameMode::RigidSourceSpan || frame.center.is_some() {
            let r = sample_report(frame.sample.clone(), center)?;
            if r.fully_fixed && r.error > bound {
                report.independently_fixed_errors.push(FixedError {
                    kind: "frame_center".into(),
                    index,
                    measured: r.error,
                    bound,
                });
            }
            report.samples.push(IndexedSample {
                kind: "frame_center".into(),
                index,
                corner: None,
                influence: r,
            });
        }
    }
    // Compare only identical finite sample rows. Overlapping supports alone do
    // not prove incompatibility, particularly for nonlinear orientation targets.
    for (i, a) in joint.positions.iter().enumerate() {
        let identity = |index: usize| {
            report.samples[index]
                .influence
                .controls
                .iter()
                .map(|c| (c.vertex, c.weight.to_bits()))
                .collect::<Vec<_>>()
        };
        for (j, b) in joint.positions.iter().enumerate().skip(i + 1) {
            if identity(i) == identity(j) {
                let measured = finite_distance(a.target, b.target)?;
                if measured > 2. * bound {
                    report.pairwise_target_errors.push(PairwiseError {
                        kind: "position_pair".into(),
                        first_index: i,
                        second_index: j,
                        measured,
                        bound: 2. * bound,
                    });
                }
            }
        }
    }
    if params.frame_mode == FrameMode::Orientation {
        for (i, a) in joint.frames.iter().enumerate() {
            for (j, b) in joint.frames.iter().enumerate().skip(i + 1) {
                if a.sample.face == b.sample.face
                    && a.sample.corner == b.sample.corner
                    && a.sample.triangle == b.sample.triangle
                {
                    let measured = crate::subdivision_form::angle(unit(a.normal)?, unit(b.normal)?);
                    let bound = 2. * joint.max_angle_radians;
                    if measured > bound {
                        report.pairwise_target_errors.push(PairwiseError {
                            kind: "normal_pair".into(),
                            first_index: i,
                            second_index: j,
                            measured,
                            bound,
                        });
                    }
                    if let (Some(at), Some(bt)) = (a.tangent, b.tangent) {
                        let measured = crate::subdivision_form::angle(unit(at)?, unit(bt)?);
                        if measured > bound {
                            report.pairwise_target_errors.push(PairwiseError {
                                kind: "tangent_pair".into(),
                                first_index: i,
                                second_index: j,
                                measured,
                                bound,
                            });
                        }
                    }
                }
                if a.sample == b.sample
                    && let (Some(ac), Some(bc)) = (a.center, b.center)
                {
                    let measured = finite_distance(ac, bc)?;
                    if measured > 2. * bound {
                        report.pairwise_target_errors.push(PairwiseError {
                            kind: "center_pair".into(),
                            first_index: i,
                            second_index: j,
                            measured,
                            bound: 2. * bound,
                        });
                    }
                }
            }
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{params, regular_grid};
    use super::*;

    #[test]
    fn diagnostic_distance_uses_hypot_and_rejects_unrepresentable_finite_target_difference() {
        assert_eq!(finite_distance([1e200, 0., 0.], [0.; 3]).unwrap(), 1e200);
        assert!(finite_distance([f64::MAX, 0., 0.], [-f64::MAX, 0., 0.]).is_err());
        let (source, faces, mut p) = fixture();
        let sample = p.constraints.frames[0].sample.clone();
        p.constraints.frames.clear();
        p.constraints.positions = vec![
            crate::subdivision_constraint::Position {
                sample: sample.clone(),
                target: [f64::MAX, 0., 0.],
            },
            crate::subdivision_constraint::Position {
                sample,
                target: [-f64::MAX, 0., 0.],
            },
        ];
        assert!(inspect(&source, &faces, &[], &p).is_err());
    }

    fn fixture() -> (PreciseMeshV1, Vec<FaceId>, Params) {
        let source = regular_grid(4, 4, 1.);
        let faces = source.faces.keys().copied().collect::<Vec<_>>();
        let mut p = params(&source);
        p.constraints.positions.clear();
        p.constraints.frames = vec![crate::subdivision_form::Frame {
            sample: surface::Sample {
                face: faces[5],
                corner: 0,
                triangle: 0,
                barycentric: [0., 0., 1.],
            },
            normal: [0., 0., 1.],
            tangent: Some([1., 0., 0.]),
            center: None,
        }];
        (source, faces, p)
    }
    #[test]
    fn rigid_contract_conflict_does_not_claim_infeasibility_of_overlapping_error_balls() {
        let (source, faces, mut p) = fixture();
        let mut second = p.constraints.frames[0].clone();
        let mut center =
            evaluate_samples(&source, std::slice::from_ref(&second.sample)).unwrap()[0];
        center[2] += 1e-4;
        second.center = Some(center);
        p.constraints.frames.push(second);
        p.constraints.solver.max_error = 1.;
        let r = inspect(&source, &faces, &[], &p).unwrap();
        assert!(!r.shared_corner_conflicts.is_empty());
        assert!(r.pairwise_target_errors.is_empty());
        assert!(r.independently_fixed_errors.is_empty());
        assert_eq!(r.nonlinear_feasibility, "unresolved");
        p.frame_mode = FrameMode::Orientation;
        let r = inspect(&source, &faces, &[], &p).unwrap();
        assert!(r.shared_corner_conflicts.is_empty());
        assert!(r.samples.iter().any(|s| s.kind == "orientation_support"));
        assert!(r.pairwise_target_errors.is_empty());
    }
    #[test]
    fn fixed_orientation_diagnostic_uses_normalized_authored_tangent_without_projection() {
        let (source, faces, mut p) = fixture();
        p.frame_mode = FrameMode::Orientation;
        let theta = 0.4f64;
        let normal = [theta.sin(), 0., theta.cos()];
        let orthogonal = [theta.cos(), 0., -theta.sin()];
        let authored = std::array::from_fn(|k| orthogonal[k] + 5e-11 * normal[k]);
        p.constraints.frames[0].normal = normal;
        p.constraints.frames[0].tangent = Some(authored);
        p.constraints.max_angle_radians = 0.01;
        let normalized = unit(authored).unwrap();
        let normalized_normal = unit(normal).unwrap();
        let residual = dot(normalized, normalized_normal);
        assert!(residual.abs() > 0. && residual.abs() <= 1e-10);
        let triangle =
            evaluate_samples(&source, &corners(&p.constraints.frames[0].sample)).unwrap();
        let (_, actual) =
            crate::subdivision_form::tri_frame([triangle[0], triangle[1], triangle[2]]).unwrap();
        let expected = crate::subdivision_form::angle(actual, normalized);
        let projected = unit(sub(normalized, normalized_normal.map(|x| x * residual))).unwrap();
        assert_ne!(
            expected.to_bits(),
            crate::subdivision_form::angle(actual, projected).to_bits()
        );
        let pins = source.vertices.keys().copied().collect::<Vec<_>>();
        let report = inspect(&source, &faces, &pins, &p).unwrap();
        let measured = report
            .independently_fixed_errors
            .iter()
            .find(|error| error.kind == "tangent")
            .unwrap()
            .measured;
        assert_eq!(measured.to_bits(), expected.to_bits());
    }
    #[test]
    fn orientation_opposite_normal_without_tangent_is_a_valid_unresolved_request() {
        let (source, faces, mut p) = fixture();
        p.frame_mode = FrameMode::Orientation;
        p.constraints.frames[0].normal = [0., 0., -1.];
        p.constraints.frames[0].tangent = None;
        let r = inspect(&source, &faces, &[], &p).unwrap();
        assert!(r.independently_fixed_errors.is_empty());
        assert!(!r.samples.iter().any(|s| s.kind == "frame_center"));
        let pins = source.vertices.keys().copied().collect::<Vec<_>>();
        let r = inspect(&source, &faces, &pins, &p).unwrap();
        assert!(
            r.independently_fixed_errors
                .iter()
                .any(|e| e.kind == "normal" && e.measured > e.bound)
        );
        assert!(r.samples.iter().all(|s| {
            s.influence
                .controls
                .iter()
                .all(|c| !c.fixed_reasons.is_empty())
        }));
    }

    #[test]
    fn normal_only_orientation_keeps_original_sample_validation() {
        let (source, faces, mut p) = fixture();
        p.frame_mode = FrameMode::Orientation;
        p.constraints.frames[0].center = None;
        p.constraints.frames[0].tangent = None;
        p.constraints.frames[0].sample.barycentric = [f32::NAN, 0., 1.];
        assert!(inspect(&source, &faces, &[], &p).is_err());
        p.constraints.frames[0].sample.barycentric = [-0.1, 0.1, 1.];
        assert!(inspect(&source, &faces, &[], &p).is_err());
        p.constraints.frames[0].sample.barycentric = [0., 0., 1.];
        let excluded = p.constraints.frames[0].sample.face;
        let selected = faces
            .into_iter()
            .filter(|f| *f != excluded)
            .collect::<Vec<_>>();
        assert!(inspect(&source, &selected, &[], &p).is_err());
    }
    #[test]
    fn identical_triangle_disjoint_orientation_targets_report_both_indices() {
        let (source, faces, mut p) = fixture();
        p.frame_mode = FrameMode::Orientation;
        p.constraints.max_angle_radians = 0.01;
        let mut other = p.constraints.frames[0].clone();
        other.normal = [0., 0., -1.];
        p.constraints.frames.push(other);
        let r = inspect(&source, &faces, &[], &p).unwrap();
        assert_eq!(r.pairwise_target_errors[0].kind, "normal_pair");
        assert_eq!(
            (
                r.pairwise_target_errors[0].first_index,
                r.pairwise_target_errors[0].second_index
            ),
            (0, 1)
        );
        assert!(r.shared_corner_conflicts.is_empty());
    }
}
