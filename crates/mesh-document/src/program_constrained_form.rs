//! Authored finite-subdivision constraints, with revision-scoped sample bindings.
use crate::{
    Content, EntityKind, Result, SelectionOperation,
    program::{Edit, Program, Scalar, Target, failure},
    program_form_control::{Frame, View, ViewSample},
    program_surface_control::{Sample, Solver},
};
use mesh_model::{
    FaceId, Operation, VertexId, subdivision_constraint as constraint, subdivision_form as form,
};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Position<T, S, A = S> {
    pub sample: Sample<T, A>,
    pub target: [S; 3],
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ViewConstraint<T, S, A = S> {
    pub view: View<S>,
    pub points: Vec<[S; 2]>,
    pub closed: bool,
    pub samples: Vec<ViewSample<T, S, A>>,
    pub max_depth_displacement: S,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JointFit<T, S, A = S> {
    pub positions: Vec<Position<T, S, A>>,
    pub frames: Vec<Frame<T, S, A>>,
    pub views: Vec<ViewConstraint<T, S, A>>,
    pub max_angle_radians: S,
    pub solver: Solver<A>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ConstrainedFair<T, S, A = S> {
    pub constraints: JointFit<T, S, A>,
    pub bending_weight: S,
    pub min_bending_reduction: S,
}
/// Precise-only fitting uses named sample faces and retains authored f64 targets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SurfaceFit {
    #[serde(
        default,
        skip_serializing_if = "mesh_model::precise::reconstruction::FrameMode::is_default"
    )]
    pub frame_mode: mesh_model::precise::reconstruction::FrameMode,
    pub constraints: JointFit<String, f64, f32>,
    pub bending_weight: f64,
}
fn values64<const N: usize>(v: &[Scalar; N], p: &Program) -> Result<[f64; N]> {
    Ok(v.iter()
        .map(|x| x.evaluate_f64(p))
        .collect::<Result<Vec<_>>>()?
        .try_into()
        .unwrap())
}
impl JointFit<Target, Scalar> {
    pub(crate) fn compile(&self, p: &Program) -> Result<JointFit<String, f64, f32>> {
        Ok(JointFit {
            positions: self
                .positions
                .iter()
                .map(|v| {
                    Ok(Position {
                        sample: v.sample.compile(p)?,
                        target: values64(&v.target, p)?,
                    })
                })
                .collect::<Result<_>>()?,
            frames: self
                .frames
                .iter()
                .map(|v| {
                    Ok(Frame {
                        sample: v.sample.compile(p)?,
                        normal: values64(&v.normal, p)?,
                        tangent: v.tangent.as_ref().map(|x| values64(x, p)).transpose()?,
                        center: v.center.as_ref().map(|x| values64(x, p)).transpose()?,
                    })
                })
                .collect::<Result<_>>()?,
            views: self
                .views
                .iter()
                .map(|v| {
                    Ok(ViewConstraint {
                        view: View {
                            origin: values64(&v.view.origin, p)?,
                            right: values64(&v.view.right, p)?,
                            up: values64(&v.view.up, p)?,
                        },
                        points: v
                            .points
                            .iter()
                            .map(|x| values64(x, p))
                            .collect::<Result<_>>()?,
                        closed: v.closed,
                        samples: v
                            .samples
                            .iter()
                            .map(|s| {
                                Ok(ViewSample {
                                    sample: s.sample.compile(p)?,
                                    at: s.at.evaluate_f64(p)?,
                                })
                            })
                            .collect::<Result<_>>()?,
                        max_depth_displacement: v.max_depth_displacement.evaluate_f64(p)?,
                    })
                })
                .collect::<Result<_>>()?,
            max_angle_radians: self.max_angle_radians.evaluate_f64(p)?,
            solver: self.solver.compile(p)?,
        })
    }
}
impl ConstrainedFair<Target, Scalar> {
    pub(crate) fn compile(&self, p: &Program) -> Result<ConstrainedFair<String, f64, f32>> {
        Ok(ConstrainedFair {
            constraints: self.constraints.compile(p)?,
            bending_weight: self.bending_weight.evaluate_f64(p)?,
            min_bending_reduction: self.min_bending_reduction.evaluate_f64(p)?,
        })
    }
}
impl JointFit<String, f64, f32> {
    pub fn resolve_params(&self, c: &Content) -> Result<constraint::JointFitParams> {
        Ok(constraint::JointFitParams {
            positions: self
                .positions
                .iter()
                .map(|v| {
                    Ok(constraint::Position {
                        sample: v.sample.resolve(c)?,
                        target: v.target,
                    })
                })
                .collect::<Result<_>>()?,
            frames: self
                .frames
                .iter()
                .map(|v| {
                    Ok(form::Frame {
                        sample: v.sample.resolve(c)?,
                        normal: v.normal,
                        tangent: v.tangent,
                        center: v.center,
                    })
                })
                .collect::<Result<_>>()?,
            views: self
                .views
                .iter()
                .map(|v| {
                    Ok(constraint::ViewConstraint {
                        view: form::OrthographicView {
                            origin: v.view.origin,
                            right: v.view.right,
                            up: v.view.up,
                        },
                        points: v.points.clone(),
                        closed: v.closed,
                        samples: v
                            .samples
                            .iter()
                            .map(|s| {
                                Ok(form::ViewCorrespondence {
                                    sample: s.sample.resolve(c)?,
                                    at: s.at,
                                })
                            })
                            .collect::<Result<_>>()?,
                        max_depth_displacement: v.max_depth_displacement,
                    })
                })
                .collect::<Result<_>>()?,
            max_angle_radians: self.max_angle_radians,
            solver: self.solver.resolve(),
        })
    }
    pub fn resolve_operation(
        &self,
        c: &Content,
        faces: Vec<FaceId>,
        pins: Vec<VertexId>,
    ) -> Result<Operation> {
        Ok(Operation::SubdivisionJointFit {
            faces,
            pins,
            params: Box::new(self.resolve_params(c)?),
        })
    }
}
impl ConstrainedFair<String, f64, f32> {
    pub fn resolve_operation(
        &self,
        c: &Content,
        faces: Vec<FaceId>,
        pins: Vec<VertexId>,
    ) -> Result<Operation> {
        Ok(Operation::SubdivisionConstrainedFair {
            faces,
            pins,
            params: Box::new(constraint::FairParams {
                constraints: self.constraints.resolve_params(c)?,
                bending_weight: self.bending_weight,
                min_bending_reduction: self.min_bending_reduction,
            }),
        })
    }
}
fn joint_samples<T, S, A>(p: &JointFit<T, S, A>) -> Vec<&Sample<T, A>> {
    p.positions
        .iter()
        .map(|v| &v.sample)
        .chain(p.frames.iter().map(|v| &v.sample))
        .chain(
            p.views
                .iter()
                .flat_map(|v| v.samples.iter().map(|s| &s.sample)),
        )
        .collect()
}
fn joint_samples_mut<T, S, A>(p: &mut JointFit<T, S, A>) -> Vec<&mut Sample<T, A>> {
    p.positions
        .iter_mut()
        .map(|v| &mut v.sample)
        .chain(p.frames.iter_mut().map(|v| &mut v.sample))
        .chain(
            p.views
                .iter_mut()
                .flat_map(|v| v.samples.iter_mut().map(|s| &mut s.sample)),
        )
        .collect()
}
pub(crate) fn dependencies<'a>(edit: &'a Edit, primary: &Target) -> Result<Vec<&'a Target>> {
    let samples = match edit {
        Edit::SubdivisionJointFit { params, .. } => joint_samples(params),
        Edit::SubdivisionConstrainedFair { params, .. } => joint_samples(&params.constraints),
        Edit::SubdivisionCurveBrush { params, .. } => params
            .curve
            .iter()
            .map(|v| &v.sample)
            .chain(params.samples.iter())
            .collect(),
        Edit::SubdivisionContourSpacing { params, .. } => params
            .pairs
            .iter()
            .flat_map(|v| [&v.first, &v.second])
            .collect(),
        _ => return Ok(vec![]),
    };
    if primary.entity_kind != EntityKind::Face || primary.min_count < 4 || primary.max_count > 64 {
        return Err(failure(
            None,
            "constrained form controls require count-checked 4..64 faces",
        ));
    }
    let max_samples = if matches!(edit, Edit::SubdivisionCurveBrush { .. }) {
        384
    } else {
        256
    };
    if samples.is_empty() || samples.len() > max_samples {
        return Err(failure(
            None,
            "constrained form controls exceed their sample budget",
        ));
    }
    let mut out = Vec::new();
    for s in samples {
        let t = &s.face;
        if t.entity_kind != EntityKind::Face || t.min_count != 1 || t.max_count != 1 {
            return Err(failure(
                None,
                "constrained sample requires exactly-one-face target",
            ));
        }
        out.push(t);
    }
    Ok(out)
}
pub(crate) fn bind(
    edit: &Edit,
    out: &mut SelectionOperation,
    c: &mut Content,
    step: &str,
) -> Result<()> {
    let (samples, outputs) = match (edit, out) {
        (
            Edit::SubdivisionJointFit { params, .. },
            SelectionOperation::SubdivisionJointFit { params: out, .. },
        ) => (joint_samples(params), joint_samples_mut(out)),
        (
            Edit::SubdivisionConstrainedFair { params, .. },
            SelectionOperation::SubdivisionConstrainedFair { params: out, .. },
        ) => (
            joint_samples(&params.constraints),
            joint_samples_mut(&mut out.constraints),
        ),
        (
            Edit::SubdivisionCurveBrush { params, .. },
            SelectionOperation::SubdivisionCurveBrush { params: out, .. },
        ) => (
            params
                .curve
                .iter()
                .map(|v| &v.sample)
                .chain(params.samples.iter())
                .collect(),
            out.curve
                .iter_mut()
                .map(|v| &mut v.sample)
                .chain(out.samples.iter_mut())
                .collect(),
        ),
        (
            Edit::SubdivisionContourSpacing { params, .. },
            SelectionOperation::SubdivisionContourSpacing { params: out, .. },
        ) => (
            params
                .pairs
                .iter()
                .flat_map(|v| [&v.first, &v.second])
                .collect(),
            out.pairs
                .iter_mut()
                .flat_map(|v| [&mut v.first, &mut v.second])
                .collect(),
        ),
        _ => return Ok(()),
    };
    for (i, (s, o)) in samples.into_iter().zip(outputs).enumerate() {
        s.bind(o, c, step, i)?;
    }
    Ok(())
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CurvePoint<T, S, A = S> {
    pub sample: Sample<T, A>,
    pub width: S,
    pub depth: S,
    pub mask: S,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CurveBrush<T, S, A = S> {
    pub curve: Vec<CurvePoint<T, S, A>>,
    pub samples: Vec<Sample<T, A>>,
    pub mode: mesh_model::subdivision_curve_brush::Mode,
    pub solver: Solver<A>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ContourPair<T, S, A = S> {
    pub first: Sample<T, A>,
    pub second: Sample<T, A>,
    pub gap: S,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ContourSpacing<T, S, A = S> {
    pub pairs: Vec<ContourPair<T, S, A>>,
    pub solver: Solver<A>,
}
impl CurveBrush<Target, Scalar> {
    pub(crate) fn compile(&self, p: &Program) -> Result<CurveBrush<String, f64, f32>> {
        Ok(CurveBrush {
            curve: self
                .curve
                .iter()
                .map(|v| {
                    Ok(CurvePoint {
                        sample: v.sample.compile(p)?,
                        width: v.width.evaluate_f64(p)?,
                        depth: v.depth.evaluate_f64(p)?,
                        mask: v.mask.evaluate_f64(p)?,
                    })
                })
                .collect::<Result<_>>()?,
            samples: self
                .samples
                .iter()
                .map(|s| s.compile(p))
                .collect::<Result<_>>()?,
            mode: self.mode.clone(),
            solver: self.solver.compile(p)?,
        })
    }
}
impl ContourSpacing<Target, Scalar> {
    pub(crate) fn compile(&self, p: &Program) -> Result<ContourSpacing<String, f64, f32>> {
        Ok(ContourSpacing {
            pairs: self
                .pairs
                .iter()
                .map(|v| {
                    Ok(ContourPair {
                        first: v.first.compile(p)?,
                        second: v.second.compile(p)?,
                        gap: v.gap.evaluate_f64(p)?,
                    })
                })
                .collect::<Result<_>>()?,
            solver: self.solver.compile(p)?,
        })
    }
}
impl CurveBrush<String, f64, f32> {
    pub fn resolve_params(
        &self,
        c: &Content,
    ) -> Result<mesh_model::subdivision_curve_brush::Params> {
        Ok(mesh_model::subdivision_curve_brush::Params {
            curve: self
                .curve
                .iter()
                .map(|v| {
                    Ok(mesh_model::subdivision_curve_brush::CurvePoint {
                        sample: v.sample.resolve(c)?,
                        width: v.width,
                        depth: v.depth,
                        mask: v.mask,
                    })
                })
                .collect::<Result<_>>()?,
            samples: self
                .samples
                .iter()
                .map(|s| s.resolve(c))
                .collect::<Result<_>>()?,
            mode: self.mode.clone(),
            solver: self.solver.resolve(),
        })
    }
    pub fn resolve_operation(
        &self,
        c: &Content,
        faces: Vec<FaceId>,
        pins: Vec<VertexId>,
    ) -> Result<Operation> {
        Ok(Operation::SubdivisionCurveBrush {
            faces,
            pins,
            params: Box::new(self.resolve_params(c)?),
        })
    }
}
impl ContourSpacing<String, f64, f32> {
    pub fn resolve_params(
        &self,
        c: &Content,
    ) -> Result<mesh_model::subdivision_contour_spacing::Params> {
        Ok(mesh_model::subdivision_contour_spacing::Params {
            pairs: self
                .pairs
                .iter()
                .map(|v| {
                    Ok(mesh_model::subdivision_contour_spacing::ContourPair {
                        first: v.first.resolve(c)?,
                        second: v.second.resolve(c)?,
                        gap: v.gap,
                    })
                })
                .collect::<Result<_>>()?,
            solver: self.solver.resolve(),
        })
    }
    pub fn resolve_operation(
        &self,
        c: &Content,
        faces: Vec<FaceId>,
        pins: Vec<VertexId>,
    ) -> Result<Operation> {
        Ok(Operation::SubdivisionContourSpacing {
            faces,
            pins,
            params: Box::new(self.resolve_params(c)?),
        })
    }
}
#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    struct Reference;
    impl crate::Executor for Reference {
        fn backend_name(&self) -> &str {
            "test-only-reference"
        }
        fn execute(
            &mut self,
            p: &mesh_model::OperationPlan,
        ) -> std::result::Result<mesh_model::PolyMesh, String> {
            mesh_model::evaluate_reference(p).map_err(|e| e.to_string())
        }
    }
    pub(crate) fn variant_program(kind: &str) -> Program {
        let source = match kind {
            "subdivision_joint_fit" => {
                include_str!("../../../docs/examples/subdivision-joint-fit.jsonl")
            }
            "subdivision_constrained_fair" => {
                include_str!("../../../docs/examples/subdivision-constrained-fair.jsonl")
            }
            "subdivision_curve_brush" => {
                include_str!("../../../docs/examples/subdivision-curve-brush.jsonl")
            }
            "subdivision_contour_spacing" => {
                include_str!("../../../docs/examples/subdivision-contour-spacing.jsonl")
            }
            _ => panic!(),
        };
        let request: serde_json::Value =
            serde_json::from_str(source.lines().nth(1).unwrap()).unwrap();
        let mut value = request["commands"][0]["program"].clone();
        value["steps"].as_array_mut().unwrap().last_mut().unwrap()["action"]["operation"]["pins"] = serde_json::json!({"source":{"kind":"query","query":{"kind":"vertex_bounds","min":[-1,-1,-1],"max":[-1,-1,1]}},"entity_kind":"vertex","min_count":1,"max_count":1});
        serde_json::from_value(value).unwrap()
    }
    #[test]
    fn all_four_regenerate_replay_and_reject_bad_sample_atomically() {
        for kind in [
            "subdivision_joint_fit",
            "subdivision_constrained_fair",
            "subdivision_curve_brush",
            "subdivision_contour_spacing",
        ] {
            for next_id in [1, 10000] {
                let mut d = crate::Document::new(mesh_model::PolyMesh {
                    next_id,
                    ..Default::default()
                })
                .unwrap();
                let p = variant_program(kind);
                let cmd = crate::Command::DefineProgram { program: p.clone() };
                d.apply_commands("define", vec![cmd.clone()], &mut Reference)
                    .unwrap_or_else(|e| panic!("{kind}: {e:?}"));
                let stable = d.to_json().unwrap();
                d.apply_commands("define", vec![cmd], &mut Reference)
                    .unwrap();
                assert_eq!(stable, d.to_json().unwrap());
                assert_eq!(
                    d.resolve_selection("control.vertices.pinned")
                        .unwrap()
                        .len(),
                    1
                );
                assert_eq!(
                    d.resolve_selection("subdivision_sample:control:0")
                        .unwrap()
                        .len(),
                    1
                );
                let before = d.content().mesh.vertices.clone();
                d.apply_commands(
                    "height",
                    vec![crate::Command::SetParameters {
                        values: std::collections::BTreeMap::from([("height".into(), 0.1)]),
                    }],
                    &mut Reference,
                )
                .unwrap_or_else(|e| panic!("{kind}: {e:?}"));
                assert_ne!(before, d.content().mesh.vertices);
                let stable = d.to_json().unwrap();
                assert_eq!(
                    crate::Document::from_json(&stable)
                        .unwrap()
                        .to_json()
                        .unwrap(),
                    stable
                );
                let mut bad = serde_json::to_value(&p).unwrap();
                let params = &mut bad["steps"].as_array_mut().unwrap().last_mut().unwrap()["action"]
                    ["operation"]["params"];
                let sample = match kind {
                    "subdivision_joint_fit" => &mut params["positions"][0]["sample"],
                    "subdivision_constrained_fair" => {
                        &mut params["constraints"]["positions"][0]["sample"]
                    }
                    "subdivision_curve_brush" => &mut params["samples"][1],
                    _ => &mut params["pairs"][0]["second"],
                };
                sample["face"]["min_count"] = serde_json::json!(2);
                assert!(
                    d.apply_commands(
                        "bad",
                        vec![crate::Command::DefineProgram {
                            program: serde_json::from_value(bad).unwrap()
                        }],
                        &mut Reference
                    )
                    .is_err()
                );
                assert_eq!(stable, d.to_json().unwrap());
                let mut bad = serde_json::to_value(&p).unwrap();
                bad["steps"].as_array_mut().unwrap().last_mut().unwrap()["action"]["operation"]["pins"]
                    ["min_count"] = serde_json::json!(2);
                assert!(
                    d.apply_commands(
                        "bad-pin",
                        vec![crate::Command::DefineProgram {
                            program: serde_json::from_value(bad).unwrap()
                        }],
                        &mut Reference
                    )
                    .is_err()
                );
                assert_eq!(stable, d.to_json().unwrap());
                assert!(
                    d.apply_commands(
                        "bad-parameter",
                        vec![crate::Command::SetParameters {
                            values: std::collections::BTreeMap::from([("height".into(), 100.0)])
                        }],
                        &mut Reference
                    )
                    .is_err()
                );
                assert_eq!(stable, d.to_json().unwrap());
            }
        }
    }
    #[test]
    fn named_wrappers_preserve_authored_f64_and_resolve_all_samples() {
        for kind in [
            "subdivision_joint_fit",
            "subdivision_constrained_fair",
            "subdivision_curve_brush",
            "subdivision_contour_spacing",
        ] {
            let mut p = variant_program(kind);
            let last = p.steps.pop().unwrap();
            let crate::program::Action::Edit { operation, .. } = last.action else {
                panic!()
            };
            let mut operation = match operation {
                Edit::SubdivisionJointFit { params, .. } => {
                    SelectionOperation::SubdivisionJointFit {
                        pins: Some("pins".into()),
                        params: Box::new(params.compile(&p).unwrap()),
                    }
                }
                Edit::SubdivisionConstrainedFair { params, .. } => {
                    SelectionOperation::SubdivisionConstrainedFair {
                        pins: Some("pins".into()),
                        params: Box::new(params.compile(&p).unwrap()),
                    }
                }
                Edit::SubdivisionCurveBrush { params, .. } => {
                    SelectionOperation::SubdivisionCurveBrush {
                        pins: Some("pins".into()),
                        params: Box::new(params.compile(&p).unwrap()),
                    }
                }
                Edit::SubdivisionContourSpacing { params, .. } => {
                    SelectionOperation::SubdivisionContourSpacing {
                        pins: Some("pins".into()),
                        params: Box::new(params.compile(&p).unwrap()),
                    }
                }
                _ => panic!(),
            };
            let samples = match &mut operation {
                SelectionOperation::SubdivisionJointFit { params, .. } => {
                    params.max_angle_radians = 0.1234567890123456;
                    joint_samples_mut(params)
                }
                SelectionOperation::SubdivisionConstrainedFair { params, .. } => {
                    params.bending_weight = 0.1000000000000001;
                    joint_samples_mut(&mut params.constraints)
                }
                SelectionOperation::SubdivisionCurveBrush { params, .. } => {
                    params.curve[0].width = 1.1234567890123456;
                    params
                        .curve
                        .iter_mut()
                        .map(|v| &mut v.sample)
                        .chain(params.samples.iter_mut())
                        .collect()
                }
                SelectionOperation::SubdivisionContourSpacing { params, .. } => {
                    params.pairs[0].gap = 0.12000000000000001;
                    params
                        .pairs
                        .iter_mut()
                        .flat_map(|v| [&mut v.first, &mut v.second])
                        .collect()
                }
                _ => panic!(),
            };
            for sample in samples {
                sample.face = "sample".into();
            }
            let encoded = serde_json::to_string(&operation).unwrap();
            assert_eq!(
                encoded,
                serde_json::to_string(
                    &serde_json::from_str::<SelectionOperation>(&encoded).unwrap()
                )
                .unwrap()
            );
            let mut d = crate::Document::new(Default::default()).unwrap();
            d.apply_commands(
                "cage",
                vec![
                    crate::Command::DefineProgram { program: p },
                    crate::Command::BakeProgram {},
                ],
                &mut Reference,
            )
            .unwrap();
            d.apply_commands(
                "names",
                vec![
                    crate::Command::SelectQuery {
                        name: "sample".into(),
                        query: mesh_model::queries::Query::FaceBounds {
                            min: [-1., -1., -1.],
                            max: [0., 0., 1.],
                            mode: mesh_model::queries::BoundsMode::Contained,
                        },
                    },
                    crate::Command::SelectQuery {
                        name: "pins".into(),
                        query: mesh_model::queries::Query::VertexBounds {
                            min: [-1., -1., -1.],
                            max: [-1., -1., 1.],
                        },
                    },
                ],
                &mut Reference,
            )
            .unwrap();
            d.apply_commands(
                "control",
                vec![crate::Command::ApplyToSelection {
                    name: "grid.faces".into(),
                    operation,
                    output_prefix: Some("selected".into()),
                }],
                &mut Reference,
            )
            .unwrap_or_else(|e| panic!("{kind}: {e:?}"));
            assert_eq!(
                d.resolve_selection("selected.vertices.pinned")
                    .unwrap()
                    .len(),
                1
            );
        }
    }
    #[test]
    fn scalar_compilation_keeps_authored_controls_in_f64() {
        let exact = 0.1234567890123456_f64;
        let mut program = variant_program("subdivision_joint_fit");
        let crate::program::Action::Edit {
            operation: Edit::SubdivisionJointFit { params, .. },
            ..
        } = &mut program.steps.last_mut().unwrap().action
        else {
            panic!()
        };
        params.positions[0].target[2] = Scalar::Literal(exact);
        let params = params.clone();
        assert_eq!(
            params.compile(&program).unwrap().positions[0].target[2],
            exact
        );
        let mut program = variant_program("subdivision_curve_brush");
        let crate::program::Action::Edit {
            operation: Edit::SubdivisionCurveBrush { params, .. },
            ..
        } = &mut program.steps.last_mut().unwrap().action
        else {
            panic!()
        };
        params.curve[0].depth = Scalar::Literal(exact);
        let params = params.clone();
        assert_eq!(params.compile(&program).unwrap().curve[0].depth, exact);
        let mut program = variant_program("subdivision_contour_spacing");
        let crate::program::Action::Edit {
            operation: Edit::SubdivisionContourSpacing { params, .. },
            ..
        } = &mut program.steps.last_mut().unwrap().action
        else {
            panic!()
        };
        params.pairs[0].gap = Scalar::Literal(exact);
        let params = params.clone();
        assert_eq!(params.compile(&program).unwrap().pairs[0].gap, exact);
    }
}

#[cfg(test)]
mod surface_fit_wire_tests {
    use super::*;
    #[test]
    fn default_frame_mode_preserves_historical_json() {
        // Historical solver controls are f32; compare their canonical wire values.
        let old = serde_json::json!({"constraints":{"positions":[],"frames":[],"views":[],"max_angle_radians":0.1,"solver":{"regularization":0.01f32,"iterations":8,"tolerance":0.0001f32,"max_displacement":0.1f32,"max_error":0.01f32}},"bending_weight":0.0});
        let mut params: SurfaceFit = serde_json::from_value(old.clone()).unwrap();
        assert_eq!(serde_json::to_value(&params).unwrap(), old);
        params.frame_mode = mesh_model::precise::reconstruction::FrameMode::Orientation;
        let encoded = serde_json::to_value(&params).unwrap();
        assert_eq!(encoded["frame_mode"], "orientation");
        assert_eq!(
            serde_json::from_value::<SurfaceFit>(encoded).unwrap(),
            params
        );
    }
}
