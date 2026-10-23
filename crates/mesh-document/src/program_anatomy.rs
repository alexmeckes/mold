//! Scalar anatomy controls and count-checked route/handle dependencies.
use crate::{
    Content, DocumentError, EntityKind, EntityRef, Result, SelectionOperation,
    program::{Edit, Program, Scalar, Target, failure, values},
    program_character,
};
use mesh_model::{
    arap_deform as arap, character_shape as shape, curve_sculpt as curve, quad_junction as quad,
    surface_trace as trace,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Span<T, S> {
    pub route: Vec<T>,
    pub start: [S; 3],
    pub end: [S; 3],
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Trace<T, S> {
    pub spans: Vec<Span<T, S>>,
    pub closed: bool,
    pub mark_seam: bool,
}
pub type SelectionTrace = Trace<String, f32>;
pub type ProgramTrace = Trace<Target, Scalar>;
impl SelectionTrace {
    /// Resolve each corridor entry independently; ordering is authored, never set order.
    pub fn resolve_with(
        &self,
        mut face: impl FnMut(&str) -> Result<mesh_model::FaceId>,
    ) -> Result<trace::Params> {
        trace_budget(self)?;
        Ok(trace::Params {
            spans: self
                .spans
                .iter()
                .map(|s| {
                    Ok(trace::Span {
                        route: s
                            .route
                            .iter()
                            .map(|name| face(name))
                            .collect::<Result<_>>()?,
                        start: s.start,
                        end: s.end,
                    })
                })
                .collect::<Result<_>>()?,
            closed: self.closed,
            mark_seam: self.mark_seam,
        })
    }
    pub(crate) fn resolve(&self, c: &Content) -> Result<trace::Params> {
        self.resolve_with(|name| {
            let s = crate::resolve(c, name)?;
            if let [EntityRef::Face(face)] = s.entities.as_slice() {
                Ok(*face)
            } else {
                Err(DocumentError::Invalid(
                    "surface corridor entry requires exactly one face".into(),
                ))
            }
        })
    }
}
fn trace_budget<T, S>(p: &Trace<T, S>) -> Result<()> {
    if p.spans.is_empty()
        || p.spans.len() > 32
        || p.spans.iter().any(|s| s.route.is_empty())
        || p.spans.iter().map(|s| s.route.len()).sum::<usize>() > 128
    {
        return Err(failure(
            None,
            "surface path requires 1..32 nonempty spans and at most 128 route entries",
        ));
    }
    Ok(())
}
impl ProgramTrace {
    pub(crate) fn compile(&self, p: &Program) -> Result<SelectionTrace> {
        trace_budget(self)?;
        Ok(SelectionTrace {
            spans: self
                .spans
                .iter()
                .map(|s| {
                    Ok(Span {
                        route: vec![String::new(); s.route.len()],
                        start: values(&s.start, p)?,
                        end: values(&s.end, p)?,
                    })
                })
                .collect::<Result<_>>()?,
            closed: self.closed,
            mark_seam: self.mark_seam,
        })
    }
    pub(crate) fn bind(&self, out: &mut SelectionTrace, c: &mut Content, step: &str) -> Result<()> {
        for (i, (span, result)) in self.spans.iter().zip(&mut out.spans).enumerate() {
            for (j, (target, name)) in span.route.iter().zip(&mut result.route).enumerate() {
                *name = bind_target(c, step, &format!("route:{i}:{j}"), target)?;
            }
        }
        Ok(())
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sample<S> {
    pub width: S,
    pub depth: S,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SelectionCurve {
    pub path: SelectionTrace,
    pub samples: Vec<curve::Sample>,
    pub brush: curve::Brush,
    pub falloff: shape::Falloff,
    pub symmetry: Option<shape::SymmetryConstraint>,
}
impl SelectionCurve {
    pub(crate) fn resolve(&self, c: &Content) -> Result<curve::Params> {
        Ok(curve::Params {
            path: self.path.resolve(c)?,
            samples: self.samples.clone(),
            brush: self.brush,
            falloff: self.falloff,
            symmetry: self.symmetry,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProgramCurve {
    pub path: ProgramTrace,
    pub samples: Vec<Sample<Scalar>>,
    pub brush: curve::Brush,
    pub falloff: shape::Falloff,
    pub symmetry: Option<program_character::Symmetry>,
}
impl ProgramCurve {
    pub(crate) fn compile(&self, p: &Program) -> Result<SelectionCurve> {
        if self.samples.len() != self.path.spans.len() + 1 {
            return Err(failure(
                None,
                "curve samples must cover every span endpoint",
            ));
        }
        Ok(SelectionCurve {
            path: self.path.compile(p)?,
            samples: self
                .samples
                .iter()
                .map(|s| {
                    Ok(curve::Sample {
                        width: s.width.evaluate(p)?,
                        depth: s.depth.evaluate(p)?,
                    })
                })
                .collect::<Result<_>>()?,
            brush: self.brush,
            falloff: self.falloff,
            symmetry: self.symmetry.as_ref().map(|s| s.compile(p)).transpose()?,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SelectionHandle {
    pub selection: String,
    pub center: [f32; 3],
    pub matrix: [[f32; 3]; 3],
    pub offset: [f32; 3],
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProgramHandle {
    pub target: Target,
    pub center: [Scalar; 3],
    pub matrix: [[Scalar; 3]; 3],
    pub offset: [Scalar; 3],
}
impl ProgramHandle {
    pub(crate) fn compile(&self, p: &Program) -> Result<SelectionHandle> {
        Ok(SelectionHandle {
            selection: String::new(),
            center: values(&self.center, p)?,
            matrix: [
                values(&self.matrix[0], p)?,
                values(&self.matrix[1], p)?,
                values(&self.matrix[2], p)?,
            ],
            offset: values(&self.offset, p)?,
        })
    }
}
pub(crate) fn resolve_handles(
    c: &Content,
    handles: &[SelectionHandle],
) -> Result<Vec<arap::Handle>> {
    if handles.is_empty() || handles.len() > 256 {
        return Err(failure(None, "ARAP requires 1..256 handle groups"));
    }
    handles
        .iter()
        .map(|h| {
            Ok(arap::Handle {
                vertices: program_character::resolve_vertices(c, Some(&h.selection))?,
                center: h.center,
                matrix: h.matrix,
                offset: h.offset,
            })
        })
        .collect()
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Arap {
    pub iterations: u32,
    pub tolerance: Scalar,
}
impl Arap {
    pub(crate) fn compile(&self, p: &Program) -> Result<arap::Params> {
        Ok(arap::Params {
            iterations: self.iterations,
            tolerance: self.tolerance.evaluate(p)?,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Junction {
    pub boundary_anchor: [Scalar; 3],
    pub anchor_tolerance: Scalar,
    pub interior_points: Vec<[Scalar; 3]>,
    pub topology: quad::QuadJunctionTopology,
    #[serde(default)]
    pub reference: Option<mesh_model::character_topology::ReferenceSurface>,
}
impl Junction {
    pub(crate) fn compile(&self, p: &Program) -> Result<quad::QuadJunctionPatch> {
        if self.interior_points.is_empty() || self.interior_points.len() > 64 {
            return Err(failure(
                None,
                "quad junction requires 1..64 interior guides",
            ));
        }
        Ok(quad::QuadJunctionPatch {
            boundary_anchor: values(&self.boundary_anchor, p)?,
            anchor_tolerance: self.anchor_tolerance.evaluate(p)?,
            interior_points: self
                .interior_points
                .iter()
                .map(|v| values(v, p))
                .collect::<Result<_>>()?,
            topology: self.topology.clone(),
            reference: self.reference.clone(),
        })
    }
}
/// Return secondary targets for the ordinary forward-dependency audit.
pub(crate) fn dependencies<'a>(edit: &'a Edit, primary: &Target) -> Result<Vec<&'a Target>> {
    let mut dependencies = vec![];
    let mut path = None;
    match edit {
        Edit::SurfaceTrace { params } => {
            check_target(primary, EntityKind::Face, 128)?;
            path = Some(params);
        }
        Edit::CurveSculpt {
            pins,
            masks,
            params,
        } => {
            check_target(primary, EntityKind::Face, 128)?;
            path = Some(&params.path);
            if masks.len() > 256 {
                return Err(failure(None, "curve sculpt accepts at most 256 masks"));
            }
            for t in pins.iter().chain(masks.iter().map(|m| &m.target)) {
                check_target(t, EntityKind::Vertex, 4096)?;
                dependencies.push(t);
            }
        }
        Edit::ArapDeform { pins, handles, .. } => {
            check_target(primary, EntityKind::Vertex, 4096)?;
            if handles.is_empty() || handles.len() > 256 {
                return Err(failure(None, "ARAP requires 1..256 handles"));
            }
            for t in pins.iter().chain(handles.iter().map(|h| &h.target)) {
                check_target(t, EntityKind::Vertex, 4096)?;
                dependencies.push(t);
            }
        }
        Edit::SolvedQuadJunction { .. } | Edit::QuadJunction { .. } => {
            check_target(primary, EntityKind::Face, 64)?
        }
        _ => {}
    }
    if let Some(path) = path {
        trace_budget(path)?;
        for t in path.spans.iter().flat_map(|s| &s.route) {
            check_target(t, EntityKind::Face, 1)?;
            dependencies.push(t);
        }
    }
    Ok(dependencies)
}
fn check_target(t: &Target, kind: EntityKind, max: usize) -> Result<()> {
    if t.entity_kind != kind || t.min_count < 1 || t.max_count > max {
        return Err(failure(
            None,
            format!("anatomy target requires count-checked {kind:?} entities within 1..{max}"),
        ));
    }
    Ok(())
}
fn bind_target(c: &mut Content, step: &str, label: &str, target: &Target) -> Result<String> {
    let selection = target.resolve(c, step)?;
    let key = format!("anatomy:{step}:{label}");
    c.selections.insert(key.clone(), selection);
    Ok(key)
}
pub(crate) fn bind(
    edit: &Edit,
    compiled: &mut SelectionOperation,
    c: &mut Content,
    step: &str,
) -> Result<()> {
    match (edit, compiled) {
        (Edit::SurfaceTrace { params }, SelectionOperation::SurfaceTrace { params: out }) => {
            params.bind(out, c, step)?
        }
        (
            Edit::CurveSculpt {
                params,
                pins,
                masks,
            },
            SelectionOperation::CurveSculpt {
                params: out,
                pins: rp,
                masks: rm,
            },
        ) => {
            params.path.bind(&mut out.path, c, step)?;
            if let Some(t) = pins {
                *rp = Some(bind_target(c, step, "pins", t)?);
            }
            for (i, (m, r)) in masks.iter().zip(rm).enumerate() {
                r.selection = bind_target(c, step, &format!("mask:{i}"), &m.target)?;
            }
        }
        (
            Edit::ArapDeform { pins, handles, .. },
            SelectionOperation::ArapDeform {
                pins: rp,
                handles: rh,
                ..
            },
        ) => {
            if let Some(t) = pins {
                *rp = Some(bind_target(c, step, "pins", t)?);
            }
            for (i, (h, r)) in handles.iter().zip(rh).enumerate() {
                r.selection = bind_target(c, step, &format!("handle:{i}"), &h.target)?;
            }
        }
        _ => {}
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SolvedJunction {
    pub boundary_anchor: [Scalar; 3],
    pub anchor_tolerance: Scalar,
    pub topology: mesh_model::solved_quad_junction::Topology,
    pub iterations: u32,
    pub tolerance: Scalar,
    #[serde(default)]
    pub reference: Option<mesh_model::character_topology::ReferenceSurface>,
}
impl SolvedJunction {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::solved_quad_junction::Params> {
        Ok(mesh_model::solved_quad_junction::Params {
            boundary_anchor: values(&self.boundary_anchor, p)?,
            anchor_tolerance: self.anchor_tolerance.evaluate(p)?,
            topology: self.topology.clone(),
            iterations: self.iterations,
            tolerance: self.tolerance.evaluate(p)?,
            reference: self.reference.clone(),
        })
    }
}
