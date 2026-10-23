//! Revision-scoped finite subdivision surface controls.
use crate::{
    Content, DocumentError, EntityKind, EntityRef, Result, SelectionOperation,
    program::{Edit, Program, Scalar, Target, failure, values},
};
use mesh_model::{
    FaceId, Operation, VertexId, subdivision_fit as fit, subdivision_surface as surface,
};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sample<T, S> {
    pub face: T,
    pub corner: u32,
    pub triangle: u32,
    pub barycentric: [S; 3],
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Handle<T, S> {
    pub sample: Sample<T, S>,
    pub target: [S; 3],
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Solver<S> {
    pub regularization: S,
    pub iterations: u32,
    pub tolerance: S,
    pub max_displacement: S,
    pub max_error: S,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Handles<T, S> {
    pub handles: Vec<Handle<T, S>>,
    pub solver: Solver<S>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ContourSample<T, S> {
    pub sample: Sample<T, S>,
    pub at: S,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Contour<T, S> {
    pub points: Vec<[S; 3]>,
    pub closed: bool,
    pub samples: Vec<ContourSample<T, S>>,
    pub solver: Solver<S>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Patch<T, S> {
    pub reference: mesh_model::character_topology::ReferenceSurface,
    pub samples: Vec<Sample<T, S>>,
    pub solver: Solver<S>,
}
impl Solver<f32> {
    pub fn resolve(&self) -> surface::Params {
        surface::Params {
            regularization: self.regularization,
            iterations: self.iterations,
            tolerance: self.tolerance,
            max_displacement: self.max_displacement,
            max_error: self.max_error,
        }
    }
}
impl Solver<Scalar> {
    pub(crate) fn compile(&self, p: &Program) -> Result<Solver<f32>> {
        Ok(Solver {
            regularization: self.regularization.evaluate(p)?,
            iterations: self.iterations,
            tolerance: self.tolerance.evaluate(p)?,
            max_displacement: self.max_displacement.evaluate(p)?,
            max_error: self.max_error.evaluate(p)?,
        })
    }
}
impl Sample<String, f32> {
    pub fn resolve_with(
        &self,
        mut face: impl FnMut(&str) -> Result<FaceId>,
    ) -> Result<surface::Sample> {
        Ok(surface::Sample {
            face: face(&self.face)?,
            corner: self.corner,
            triangle: self.triangle,
            barycentric: self.barycentric,
        })
    }
    pub(crate) fn resolve(&self, c: &Content) -> Result<surface::Sample> {
        self.resolve_with(|name| {
            let s = crate::resolve(c, name)?;
            if let [EntityRef::Face(id)] = s.entities.as_slice() {
                Ok(*id)
            } else {
                Err(DocumentError::Invalid(
                    "subdivision sample requires exactly one face".into(),
                ))
            }
        })
    }
}
impl Sample<Target, Scalar> {
    pub(crate) fn compile(&self, p: &Program) -> Result<Sample<String, f32>> {
        Ok(Sample {
            face: String::new(),
            corner: self.corner,
            triangle: self.triangle,
            barycentric: values(&self.barycentric, p)?,
        })
    }
    pub(crate) fn bind(
        &self,
        out: &mut Sample<String, f32>,
        c: &mut Content,
        step: &str,
        i: usize,
    ) -> Result<()> {
        let selection = self.face.resolve(c, step)?;
        let key = format!("subdivision_sample:{step}:{i}");
        c.selections.insert(key.clone(), selection);
        out.face = key;
        Ok(())
    }
}
impl Handles<String, f32> {
    pub fn resolve_operation(
        &self,
        c: &Content,
        faces: Vec<FaceId>,
        pins: Vec<VertexId>,
    ) -> Result<Operation> {
        Ok(Operation::SubdivisionSurfaceHandles {
            faces,
            pins,
            handles: self
                .handles
                .iter()
                .map(|h| {
                    Ok(surface::Handle {
                        sample: h.sample.resolve(c)?,
                        target: h.target,
                    })
                })
                .collect::<Result<_>>()?,
            params: self.solver.resolve(),
        })
    }
}
impl Contour<String, f32> {
    pub fn resolve_operation(
        &self,
        c: &Content,
        faces: Vec<FaceId>,
        pins: Vec<VertexId>,
    ) -> Result<Operation> {
        Ok(Operation::SubdivisionContourFit {
            faces,
            pins,
            params: Box::new(fit::ContourParams {
                points: self.points.clone(),
                closed: self.closed,
                samples: self
                    .samples
                    .iter()
                    .map(|s| {
                        Ok(fit::ContourSample {
                            sample: s.sample.resolve(c)?,
                            at: s.at,
                        })
                    })
                    .collect::<Result<_>>()?,
                solver: self.solver.resolve(),
            }),
        })
    }
}
impl Patch<String, f32> {
    pub fn resolve_operation(
        &self,
        c: &Content,
        faces: Vec<FaceId>,
        pins: Vec<VertexId>,
    ) -> Result<Operation> {
        Ok(Operation::SubdivisionPatchFit {
            faces,
            pins,
            params: Box::new(fit::PatchParams {
                reference: self.reference.clone(),
                samples: self
                    .samples
                    .iter()
                    .map(|s| s.resolve(c))
                    .collect::<Result<_>>()?,
                solver: self.solver.resolve(),
            }),
        })
    }
}
impl Handles<Target, Scalar> {
    pub(crate) fn compile(&self, p: &Program) -> Result<Handles<String, f32>> {
        Ok(Handles {
            handles: self
                .handles
                .iter()
                .map(|h| {
                    Ok(Handle {
                        sample: h.sample.compile(p)?,
                        target: values(&h.target, p)?,
                    })
                })
                .collect::<Result<_>>()?,
            solver: self.solver.compile(p)?,
        })
    }
}
impl Contour<Target, Scalar> {
    pub(crate) fn compile(&self, p: &Program) -> Result<Contour<String, f32>> {
        Ok(Contour {
            points: self
                .points
                .iter()
                .map(|v| values(v, p))
                .collect::<Result<_>>()?,
            closed: self.closed,
            samples: self
                .samples
                .iter()
                .map(|s| {
                    Ok(ContourSample {
                        sample: s.sample.compile(p)?,
                        at: s.at.evaluate(p)?,
                    })
                })
                .collect::<Result<_>>()?,
            solver: self.solver.compile(p)?,
        })
    }
}
impl Patch<Target, Scalar> {
    pub(crate) fn compile(&self, p: &Program) -> Result<Patch<String, f32>> {
        Ok(Patch {
            reference: self.reference.clone(),
            samples: self
                .samples
                .iter()
                .map(|s| s.compile(p))
                .collect::<Result<_>>()?,
            solver: self.solver.compile(p)?,
        })
    }
}
pub(crate) fn dependencies<'a>(edit: &'a Edit, primary: &Target) -> Result<Vec<&'a Target>> {
    let samples: Vec<_> = match edit {
        Edit::SubdivisionSurfaceHandles { params, .. } => {
            params.handles.iter().map(|h| &h.sample.face).collect()
        }
        Edit::SubdivisionContourFit { params, .. } => {
            params.samples.iter().map(|s| &s.sample.face).collect()
        }
        Edit::SubdivisionPatchFit { params, .. } => {
            params.samples.iter().map(|s| &s.face).collect()
        }
        _ => return Ok(vec![]),
    };
    if primary.entity_kind != EntityKind::Face || primary.min_count < 4 || primary.max_count > 64 {
        return Err(failure(
            None,
            "subdivision controls require count-checked 4..64 faces",
        ));
    }
    if samples.is_empty() || samples.len() > 256 {
        return Err(failure(None, "subdivision controls require 1..256 samples"));
    }
    for t in &samples {
        if t.entity_kind != EntityKind::Face || t.min_count != 1 || t.max_count != 1 {
            return Err(failure(
                None,
                "subdivision sample requires exactly-one-face target",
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
            Edit::SubdivisionSurfaceHandles { params, .. },
            SelectionOperation::SubdivisionSurfaceHandles { params: out, .. },
        ) => {
            for (i, (s, o)) in params.handles.iter().zip(&mut out.handles).enumerate() {
                s.sample.bind(&mut o.sample, c, step, i)?;
            }
        }
        (
            Edit::SubdivisionContourFit { params, .. },
            SelectionOperation::SubdivisionContourFit { params: out, .. },
        ) => {
            for (i, (s, o)) in params.samples.iter().zip(&mut out.samples).enumerate() {
                s.sample.bind(&mut o.sample, c, step, i)?;
            }
        }
        (
            Edit::SubdivisionPatchFit { params, .. },
            SelectionOperation::SubdivisionPatchFit { params: out, .. },
        ) => {
            for (i, (s, o)) in params.samples.iter().zip(&mut out.samples).enumerate() {
                s.bind(o, c, step, i)?;
            }
        }
        _ => {}
    }
    Ok(())
}
#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{Command, Document, Executor};
    struct Reference;
    impl Executor for Reference {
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
    fn program() -> Program {
        let line = include_str!("../../../docs/examples/subdivision-surface-control.jsonl")
            .lines()
            .nth(1)
            .unwrap();
        let request: serde_json::Value = serde_json::from_str(line).unwrap();
        serde_json::from_value(request["commands"][0]["program"].clone()).unwrap()
    }
    #[test]
    fn scalar_regeneration_replay_rollback_and_named_samples() {
        let mut d = Document::new(mesh_model::PolyMesh::default()).unwrap();
        let command = Command::DefineProgram { program: program() };
        d.apply_commands("surface", vec![command.clone()], &mut Reference)
            .unwrap();
        let first = d.content().mesh.clone();
        let moved = d.resolve_selection("control.vertices.moved").unwrap();
        assert!(!moved.is_empty());
        let stable = d.to_json().unwrap();
        d.apply_commands("surface", vec![command], &mut Reference)
            .unwrap();
        assert_eq!(d.to_json().unwrap(), stable);
        d.apply_commands(
            "height",
            vec![Command::SetParameters {
                values: std::collections::BTreeMap::from([("height".into(), 0.15)]),
            }],
            &mut Reference,
        )
        .unwrap();
        assert_ne!(d.content().mesh.vertices, first.vertices);
        let stable = d.to_json().unwrap();
        let mut bad = program();
        if let crate::program::Action::Edit {
            operation: Edit::SubdivisionSurfaceHandles { params, .. },
            ..
        } = &mut bad.steps.last_mut().unwrap().action
        {
            params.handles[0].sample.face.min_count = 2;
        }
        assert!(
            d.apply_commands(
                "bad",
                vec![Command::DefineProgram { program: bad }],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(d.to_json().unwrap(), stable);
    }
    pub(crate) fn variant_program(kind: &str) -> Program {
        let mut value = serde_json::to_value(program()).unwrap();
        let operation = &mut value["steps"][3]["action"]["operation"];
        let sample = operation["params"]["handles"][0]["sample"].clone();
        let solver = operation["params"]["solver"].clone();
        operation["kind"] = serde_json::json!(kind);
        if kind == "subdivision_contour_fit" {
            operation["params"] = serde_json::json!({"points":[[0,0,{"parameter":"height"}],[1,0,{"parameter":"height"}]],"closed":false,"samples":[{"sample":sample,"at":0}],"solver":solver});
        }
        if kind == "subdivision_patch_fit" {
            let mesh = mesh_model::obj::import_obj(
                "v -3 -3 0.1\nv 3 -3 0.1\nv 3 3 0.1\nv -3 3 0.1\nf 1 2 3 4\n",
                &mesh_model::obj::ImportOptions::default(),
                1,
            )
            .unwrap()
            .mesh;
            let reference = mesh_model::character_topology::ReferenceSurface {
                faces: mesh.faces.keys().copied().collect(),
                mesh,
                max_distance: 0.5,
            };
            operation["params"] =
                serde_json::json!({"reference":reference,"samples":[sample],"solver":solver});
            operation["params"]["solver"]["max_displacement"] =
                serde_json::json!({"parameter":"height","scale":2.0,"offset":0.3});
        }
        serde_json::from_value(value).unwrap()
    }
    #[test]
    fn all_three_program_and_selection_wrappers_resolve_samples_and_pins() {
        for kind in [
            "subdivision_surface_handles",
            "subdivision_contour_fit",
            "subdivision_patch_fit",
        ] {
            for allocation in [1, 10000] {
                let base = mesh_model::PolyMesh {
                    next_id: allocation,
                    ..Default::default()
                };
                let mut d = Document::new(base).unwrap();
                let p = variant_program(kind);
                d.apply_commands(
                    "define",
                    vec![Command::DefineProgram { program: p.clone() }],
                    &mut Reference,
                )
                .unwrap();
                let moved = d.resolve_selection("control.vertices.moved").unwrap();
                assert!(!moved.is_empty());
                let pins = d.resolve_selection("control.vertices.pinned").unwrap();
                assert_eq!(pins.len(), 1);
                let sample = d.resolve_selection("subdivision_sample:control:0").unwrap();
                assert_eq!(sample.len(), 1);
                let EntityRef::Face(id) = sample[0].entity else {
                    panic!()
                };
                assert!(id.0 >= allocation);
                d.apply_commands(
                    "parameter",
                    vec![Command::SetParameters {
                        values: std::collections::BTreeMap::from([("height".into(), 0.15)]),
                    }],
                    &mut Reference,
                )
                .unwrap();
                assert_eq!(
                    d.resolve_selection("control.vertices.pinned")
                        .unwrap()
                        .len(),
                    1
                );
                // Resolve selection wrappers against explicit names on a fresh cage.
                let mut cage = p.clone();
                cage.steps.pop();
                let mut selected = Document::new(mesh_model::PolyMesh::default()).unwrap();
                selected
                    .apply_commands(
                        "cage",
                        vec![
                            Command::DefineProgram { program: cage },
                            Command::BakeProgram {},
                        ],
                        &mut Reference,
                    )
                    .unwrap();
                selected
                    .apply_commands(
                        "sample",
                        vec![
                            Command::SelectQuery {
                                name: "sample".into(),
                                query: mesh_model::queries::Query::FaceBounds {
                                    min: [-1., -1., -1.],
                                    max: [0., 0., 1.],
                                    mode: mesh_model::queries::BoundsMode::Contained,
                                },
                            },
                            Command::SelectQuery {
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
                let value = serde_json::to_value(&p).unwrap();
                let mut op = value["steps"][3]["action"]["operation"].clone();
                op["pins"] = serde_json::json!("pins");
                let params = &mut op["params"];
                if kind == "subdivision_surface_handles" {
                    params["handles"][0]["sample"]["face"] = serde_json::json!("sample");
                    params["handles"][0]["target"] = serde_json::json!([0, 0, 0.1]);
                }
                if kind == "subdivision_contour_fit" {
                    params["samples"][0]["sample"]["face"] = serde_json::json!("sample");
                    params["points"] = serde_json::json!([[0, 0, 0.1], [1, 0, 0.1]]);
                }
                if kind == "subdivision_patch_fit" {
                    params["samples"][0]["face"] = serde_json::json!("sample");
                    params["solver"]["max_displacement"] = serde_json::json!(0.5);
                }
                let operation: SelectionOperation = serde_json::from_value(op).unwrap();
                selected
                    .apply_commands(
                        "control",
                        vec![Command::ApplyToSelection {
                            name: "grid.faces".into(),
                            operation,
                            output_prefix: Some("selected".into()),
                        }],
                        &mut Reference,
                    )
                    .unwrap();
                assert!(
                    !selected
                        .resolve_selection("selected.vertices.moved")
                        .unwrap()
                        .is_empty()
                );
                assert_eq!(
                    selected
                        .resolve_selection("selected.vertices.pinned")
                        .unwrap()
                        .len(),
                    1
                );
            }
        }
    }
}
