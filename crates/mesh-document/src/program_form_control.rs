//! Revision-scoped directional, frame and projected contour controls.
use crate::{
    Content, EntityKind, Result, SelectionOperation,
    program::{Edit, Program, Scalar, Target, failure, values},
    program_surface_control::{Sample, Solver},
};
use mesh_model::{
    FaceId, Operation, VertexId, subdivision_directional as directional, subdivision_form as form,
};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Directional<T, S> {
    pub handles: Vec<DirectionalHandle<T, S>>,
    pub solver: Solver<S>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DirectionalHandle<T, S> {
    pub sample: Sample<T, S>,
    pub motion: Motion<S>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Frame<T, S, A = S> {
    pub sample: Sample<T, A>,
    pub normal: [S; 3],
    pub tangent: Option<[S; 3]>,
    pub center: Option<[S; 3]>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FrameFit<T, S, A = S> {
    pub frames: Vec<Frame<T, S, A>>,
    pub max_angle_radians: S,
    pub solver: Solver<A>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct View<S> {
    pub origin: [S; 3],
    pub right: [S; 3],
    pub up: [S; 3],
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ViewSample<T, S, A = S> {
    pub sample: Sample<T, A>,
    pub at: S,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ViewContourFit<T, S, A = S> {
    pub view: View<S>,
    pub points: Vec<[S; 2]>,
    pub closed: bool,
    pub samples: Vec<ViewSample<T, S, A>>,
    pub max_depth_displacement: S,
    pub solver: Solver<A>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Motion<S> {
    Axis { direction: [S; 3], distance: S },
    Plane { normal: [S; 3], offset: [S; 3] },
    Normal { distance: S },
}
impl Motion<Scalar> {
    fn compile(&self, p: &Program) -> Result<Motion<f32>> {
        Ok(match self {
            Self::Axis {
                direction,
                distance,
            } => Motion::Axis {
                direction: values(direction, p)?,
                distance: distance.evaluate(p)?,
            },
            Self::Plane { normal, offset } => Motion::Plane {
                normal: values(normal, p)?,
                offset: values(offset, p)?,
            },
            Self::Normal { distance } => Motion::Normal {
                distance: distance.evaluate(p)?,
            },
        })
    }
}
impl Motion<f32> {
    fn resolve(&self) -> directional::Motion {
        match self {
            Self::Axis {
                direction,
                distance,
            } => directional::Motion::Axis {
                direction: *direction,
                distance: *distance,
            },
            Self::Plane { normal, offset } => directional::Motion::Plane {
                normal: *normal,
                offset: *offset,
            },
            Self::Normal { distance } => directional::Motion::Normal {
                distance: *distance,
            },
        }
    }
}
impl Directional<Target, Scalar> {
    pub(crate) fn compile(&self, p: &Program) -> Result<Directional<String, f32>> {
        Ok(Directional {
            handles: self
                .handles
                .iter()
                .map(|h| {
                    Ok(DirectionalHandle {
                        sample: h.sample.compile(p)?,
                        motion: h.motion.compile(p)?,
                    })
                })
                .collect::<Result<_>>()?,
            solver: self.solver.compile(p)?,
        })
    }
}
impl FrameFit<Target, Scalar> {
    pub(crate) fn compile(&self, p: &Program) -> Result<FrameFit<String, f64, f32>> {
        Ok(FrameFit {
            frames: self
                .frames
                .iter()
                .map(|f| {
                    Ok(Frame {
                        sample: f.sample.compile(p)?,
                        normal: values64(&f.normal, p)?,
                        tangent: f.tangent.as_ref().map(|v| values64(v, p)).transpose()?,
                        center: f.center.as_ref().map(|v| values64(v, p)).transpose()?,
                    })
                })
                .collect::<Result<_>>()?,
            max_angle_radians: self.max_angle_radians.evaluate_f64(p)?,
            solver: self.solver.compile(p)?,
        })
    }
}
impl ViewContourFit<Target, Scalar> {
    pub(crate) fn compile(&self, p: &Program) -> Result<ViewContourFit<String, f64, f32>> {
        Ok(ViewContourFit {
            view: View {
                origin: values64(&self.view.origin, p)?,
                right: values64(&self.view.right, p)?,
                up: values64(&self.view.up, p)?,
            },
            points: self
                .points
                .iter()
                .map(|v| values64(v, p))
                .collect::<Result<_>>()?,
            closed: self.closed,
            samples: self
                .samples
                .iter()
                .map(|s| {
                    Ok(ViewSample {
                        sample: s.sample.compile(p)?,
                        at: s.at.evaluate_f64(p)?,
                    })
                })
                .collect::<Result<_>>()?,
            max_depth_displacement: self.max_depth_displacement.evaluate_f64(p)?,
            solver: self.solver.compile(p)?,
        })
    }
}
impl Directional<String, f32> {
    pub fn resolve_operation(
        &self,
        c: &Content,
        faces: Vec<FaceId>,
        pins: Vec<VertexId>,
    ) -> Result<Operation> {
        Ok(Operation::SubdivisionDirectionalHandles {
            faces,
            pins,
            params: Box::new(directional::Params {
                handles: self
                    .handles
                    .iter()
                    .map(|h| {
                        Ok(directional::DirectionalHandle {
                            sample: h.sample.resolve(c)?,
                            motion: h.motion.resolve(),
                        })
                    })
                    .collect::<Result<_>>()?,
                solver: self.solver.resolve(),
            }),
        })
    }
}
impl FrameFit<String, f64, f32> {
    pub fn resolve_operation(
        &self,
        c: &Content,
        faces: Vec<FaceId>,
        pins: Vec<VertexId>,
    ) -> Result<Operation> {
        Ok(Operation::SubdivisionFrameFit {
            faces,
            pins,
            params: Box::new(form::FrameFitParams {
                frames: self
                    .frames
                    .iter()
                    .map(|f| {
                        Ok(form::Frame {
                            sample: f.sample.resolve(c)?,
                            normal: f.normal,
                            tangent: f.tangent,
                            center: f.center,
                        })
                    })
                    .collect::<Result<_>>()?,
                max_angle_radians: self.max_angle_radians,
                solver: self.solver.resolve(),
            }),
        })
    }
}
impl ViewContourFit<String, f64, f32> {
    pub fn resolve_operation(
        &self,
        c: &Content,
        faces: Vec<FaceId>,
        pins: Vec<VertexId>,
    ) -> Result<Operation> {
        Ok(Operation::SubdivisionViewContourFit {
            faces,
            pins,
            params: Box::new(form::ViewContourFitParams {
                view: form::OrthographicView {
                    origin: self.view.origin,
                    right: self.view.right,
                    up: self.view.up,
                },
                points: self.points.clone(),
                closed: self.closed,
                samples: self
                    .samples
                    .iter()
                    .map(|s| {
                        Ok(form::ViewCorrespondence {
                            sample: s.sample.resolve(c)?,
                            at: s.at,
                        })
                    })
                    .collect::<Result<_>>()?,
                max_depth_displacement: self.max_depth_displacement,
                solver: self.solver.resolve(),
            }),
        })
    }
}
pub(crate) fn dependencies<'a>(edit: &'a Edit, primary: &Target) -> Result<Vec<&'a Target>> {
    let samples: Vec<_> = match edit {
        Edit::SubdivisionDirectionalHandles { params, .. } => {
            params.handles.iter().map(|v| &v.sample.face).collect()
        }
        Edit::SubdivisionFrameFit { params, .. } => {
            params.frames.iter().map(|v| &v.sample.face).collect()
        }
        Edit::SubdivisionViewContourFit { params, .. } => {
            params.samples.iter().map(|v| &v.sample.face).collect()
        }
        _ => return Ok(vec![]),
    };
    if primary.entity_kind != EntityKind::Face || primary.min_count < 4 || primary.max_count > 64 {
        return Err(failure(
            None,
            "form controls require count-checked 4..64 faces",
        ));
    }
    if samples.is_empty() || samples.len() > 256 {
        return Err(failure(None, "form controls require 1..256 samples"));
    }
    for t in &samples {
        if t.entity_kind != EntityKind::Face || t.min_count != 1 || t.max_count != 1 {
            return Err(failure(
                None,
                "form sample requires exactly-one-face target",
            ));
        }
    }
    Ok(samples)
}
pub(crate) fn bind(
    edit: &Edit,
    out: &mut SelectionOperation,
    c: &mut Content,
    step: &str,
) -> Result<()> {
    match (edit, out) {
        (
            Edit::SubdivisionDirectionalHandles { params, .. },
            SelectionOperation::SubdivisionDirectionalHandles { params: out, .. },
        ) => {
            for (i, (s, o)) in params.handles.iter().zip(&mut out.handles).enumerate() {
                s.sample.bind(&mut o.sample, c, step, i)?;
            }
        }
        (
            Edit::SubdivisionFrameFit { params, .. },
            SelectionOperation::SubdivisionFrameFit { params: out, .. },
        ) => {
            for (i, (s, o)) in params.frames.iter().zip(&mut out.frames).enumerate() {
                s.sample.bind(&mut o.sample, c, step, i)?;
            }
        }
        (
            Edit::SubdivisionViewContourFit { params, .. },
            SelectionOperation::SubdivisionViewContourFit { params: out, .. },
        ) => {
            for (i, (s, o)) in params.samples.iter().zip(&mut out.samples).enumerate() {
                s.sample.bind(&mut o.sample, c, step, i)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn values64<const N: usize>(v: &[Scalar; N], p: &Program) -> Result<[f64; N]> {
    let v = v
        .iter()
        .map(|x| x.evaluate_f64(p))
        .collect::<Result<Vec<_>>>()?;
    Ok(v.try_into().unwrap())
}
#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    pub(crate) fn variant_program(kind: &str) -> Program {
        let mut value = serde_json::to_value(
            crate::program_surface_control::tests::variant_program("subdivision_surface_handles"),
        )
        .unwrap();
        let op = &mut value["steps"][3]["action"]["operation"];
        let sample = op["params"]["handles"][0]["sample"].clone();
        let solver = op["params"]["solver"].clone();
        op["kind"] = serde_json::json!(kind);
        op["params"] = match kind {
            "subdivision_directional_handles" => {
                serde_json::json!({"handles":[{"sample":sample,"motion":{"kind":"normal","distance":{"parameter":"height"}}}],"solver":solver})
            }
            "subdivision_frame_fit" => {
                serde_json::json!({"frames":[{"sample":sample,"normal":[0,0,1],"center":[0,0,{"parameter":"height"}]}],"max_angle_radians":1.0,"solver":solver})
            }
            "subdivision_view_contour_fit" => {
                serde_json::json!({"view":{"origin":[0,0,0],"right":[1,0,0],"up":[0,0,1]},"points":[[0,{"parameter":"height"}],[1,{"parameter":"height"}]],"closed":false,"samples":[{"sample":sample,"at":0}],"max_depth_displacement":0.5,"solver":solver})
            }
            _ => panic!(),
        };
        serde_json::from_value(value).unwrap()
    }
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
    #[test]
    fn named_selection_wrappers_and_f64_controls() {
        for kind in [
            "subdivision_directional_handles",
            "subdivision_frame_fit",
            "subdivision_view_contour_fit",
        ] {
            let mut p = variant_program(kind);
            let last = p.steps.pop().unwrap();
            let crate::program::Action::Edit { operation, .. } = last.action else {
                panic!()
            };
            let mut selection = match operation {
                Edit::SubdivisionDirectionalHandles { params, .. } => {
                    let mut params = params.compile(&p).unwrap();
                    params.handles[0].sample.face = "sample".into();
                    SelectionOperation::SubdivisionDirectionalHandles {
                        pins: Some("pins".into()),
                        params: Box::new(params),
                    }
                }
                Edit::SubdivisionFrameFit { params, .. } => {
                    let mut params = params.compile(&p).unwrap();
                    params.frames[0].sample.face = "sample".into();
                    params.max_angle_radians = 0.9123456789012345;
                    SelectionOperation::SubdivisionFrameFit {
                        pins: Some("pins".into()),
                        params: Box::new(params),
                    }
                }
                Edit::SubdivisionViewContourFit { params, .. } => {
                    let mut params = params.compile(&p).unwrap();
                    params.samples[0].sample.face = "sample".into();
                    params.max_depth_displacement = 0.5123456789012345;
                    SelectionOperation::SubdivisionViewContourFit {
                        pins: Some("pins".into()),
                        params: Box::new(params),
                    }
                }
                _ => panic!(),
            };
            let exact = serde_json::to_string(&selection).unwrap();
            selection = serde_json::from_str(&exact).unwrap();
            assert_eq!(serde_json::to_string(&selection).unwrap(), exact);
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
                            min: [-1., -1., 0.],
                            max: [-1., -1., 0.],
                        },
                    },
                ],
                &mut Reference,
            )
            .unwrap();
            d.apply_commands(
                "shape",
                vec![crate::Command::ApplyToSelection {
                    name: "grid.faces".into(),
                    operation: selection,
                    output_prefix: Some("shape".into()),
                }],
                &mut Reference,
            )
            .unwrap();
            assert!(
                !d.resolve_selection("shape.vertices.moved")
                    .unwrap()
                    .is_empty()
            );
            assert_eq!(
                d.resolve_selection("shape.vertices.pinned").unwrap().len(),
                1
            );
            let encoded = d.to_json().unwrap();
            assert_eq!(
                crate::Document::from_json(&encoded)
                    .unwrap()
                    .to_json()
                    .unwrap(),
                encoded
            );
        }
    }
    #[test]
    fn independently_bound_form_samples_regenerate_replay_and_rollback() {
        for kind in [
            "subdivision_directional_handles",
            "subdivision_frame_fit",
            "subdivision_view_contour_fit",
        ] {
            for next_id in [1, 10000] {
                let mut d = crate::Document::new(mesh_model::PolyMesh {
                    next_id,
                    ..Default::default()
                })
                .unwrap();
                let p = variant_program(kind);
                let command = crate::Command::DefineProgram { program: p.clone() };
                d.apply_commands("define", vec![command.clone()], &mut Reference)
                    .unwrap();
                let stable = d.to_json().unwrap();
                d.apply_commands("define", vec![command], &mut Reference)
                    .unwrap();
                assert_eq!(stable, d.to_json().unwrap());
                assert_eq!(
                    d.resolve_selection("control.vertices.pinned")
                        .unwrap()
                        .len(),
                    1
                );
                let refs = d.resolve_selection("subdivision_sample:control:0").unwrap();
                assert_eq!(refs.len(), 1);
                assert!(
                    !d.resolve_selection("control.vertices.moved")
                        .unwrap()
                        .is_empty()
                );
                let before = d.content().mesh.vertices.clone();
                d.apply_commands(
                    "parameter",
                    vec![crate::Command::SetParameters {
                        values: std::collections::BTreeMap::from([("height".into(), 0.15)]),
                    }],
                    &mut Reference,
                )
                .unwrap();
                assert_ne!(before, d.content().mesh.vertices);
                let stable = d.to_json().unwrap();
                for bad_target in ["sample", "pins"] {
                    let mut bad = serde_json::to_value(&p).unwrap();
                    let op = &mut bad["steps"][3]["action"]["operation"];
                    if bad_target == "pins" {
                        op["pins"]["min_count"] = serde_json::json!(2);
                    } else {
                        let sample = match kind {
                            "subdivision_directional_handles" => {
                                &mut op["params"]["handles"][0]["sample"]
                            }
                            "subdivision_frame_fit" => &mut op["params"]["frames"][0]["sample"],
                            _ => &mut op["params"]["samples"][0]["sample"],
                        };
                        sample["face"]["min_count"] = serde_json::json!(2);
                    }
                    assert!(
                        d.apply_commands(
                            bad_target,
                            vec![crate::Command::DefineProgram {
                                program: serde_json::from_value(bad).unwrap()
                            }],
                            &mut Reference
                        )
                        .is_err()
                    );
                    assert_eq!(stable, d.to_json().unwrap());
                }
            }
        }
    }
}
