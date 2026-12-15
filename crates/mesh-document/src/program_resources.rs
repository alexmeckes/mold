//! Named recipe-local authoring resources. Scalar arithmetic remains f64 until
//! checked lowering into the unchanged ordinary f32 profile/sweep boundary.
use crate::{
    Result, model,
    program::{Action, ProfileHole, ProfileShape, Program, Scalar, failure, values},
};
use mesh_model::{Operation, PolyMesh, Primitive};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CurveSpan {
    pub control_points: [[Scalar; 3]; 4],
    pub segments: u32,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SweepShape {
    pub scale: [[Scalar; 2]; 4],
    pub twist: [Scalar; 4],
}
/// Resource category for a definition in its own lexical program scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ResourceKind {
    Path,
    Curve,
    Profile,
    OpenSection,
}

/// Classify typed actions without serializing their potentially large payloads.
pub fn resource_kind(action: &Action) -> Option<ResourceKind> {
    match action {
        Action::ResampleProfile { .. } | Action::DefineProfile { .. } => {
            Some(ResourceKind::Profile)
        }
        Action::DefineOpenSection { .. } => Some(ResourceKind::OpenSection),
        Action::DefineClothoid { .. }
        | Action::DefineCatenary { .. }
        | Action::DefineArc { .. }
        | Action::DefineHelix { .. }
        | Action::DefinePath { .. }
        | Action::SampleCurvePath { .. }
        | Action::DerivePath { .. }
        | Action::JoinPaths { .. } => Some(ResourceKind::Path),
        Action::DefineCurve { .. }
        | Action::DefineClosedCurve { .. }
        | Action::DeriveCurve { .. } => Some(ResourceKind::Curve),
        _ => None,
    }
}
pub(crate) fn is_definition(action: &Action) -> bool {
    resource_kind(action).is_some()
}
pub(crate) fn resolve<'a>(p: &'a Program, consumer: &str, name: &str) -> Result<&'a Action> {
    let consumer_index = p
        .steps
        .iter()
        .position(|s| s.name == consumer)
        .ok_or_else(|| {
            failure(
                Some(consumer),
                "resource consumer is not a local program step",
            )
        })?;
    match p.steps.iter().position(|s| s.name == name) {
        Some(index) if index < consumer_index => Ok(&p.steps[index].action),
        Some(_) => Err(failure(
            Some(consumer),
            format!(
                "resource {name} is a forward reference; definitions must precede their consumer"
            ),
        )),
        None => Err(failure(
            Some(consumer),
            format!("missing local resource definition: {name}"),
        )),
    }
}
fn compile_profile(
    outer: &ProfileShape,
    holes: &[ProfileHole],
    p: &Program,
) -> Result<mesh_model::Profile> {
    if holes.len() > 16 {
        return Err(failure(None, "profile resource exceeds 16 holes"));
    }
    Ok(mesh_model::Profile {
        outer: outer.compile(p)?,
        holes: holes
            .iter()
            .map(|h| {
                Ok(mesh_model::ProfileHole {
                    name: h.name.clone(),
                    shape: h.shape.compile(p)?,
                })
            })
            .collect::<Result<_>>()?,
    })
}
fn profile_mesh(profile: &mesh_model::Profile) -> Result<PolyMesh> {
    let plan = model(mesh_model::plan(
        &PolyMesh::default(),
        &Operation::Primitive(Primitive::Profile {
            profile: profile.clone(),
        }),
    ))?;
    model(mesh_model::evaluate_reference(&plan))
}
pub(crate) fn validate_profile(
    outer: &ProfileShape,
    holes: &[ProfileHole],
    p: &Program,
) -> Result<()> {
    profile_mesh(&compile_profile(outer, holes, p)?)?;
    Ok(())
}
pub(crate) fn resolve_profile(
    p: &Program,
    consumer: &str,
    name: &str,
) -> Result<mesh_model::Profile> {
    match resolve(p, consumer, name)? {
        Action::DefineProfile { outer, holes } => compile_profile(outer, holes, p),
        Action::ResampleProfile { .. } => crate::program_surface_resources::lower_profile(p, name),
        _ => Err(failure(
            Some(consumer),
            format!("resource {name} has wrong kind; expected profile definition"),
        )),
    }
}
fn curve(p: &Program, consumer: &str, name: &str) -> Result<Vec<mesh_model::multi_sweep::Span>> {
    resolve(p, consumer, name)?;
    let (spans, closed) = authored(p, name, 0)?;
    if closed {
        return Err(failure(
            Some(consumer),
            "open sweep requires an open curve resource",
        ));
    }
    spans
        .into_iter()
        .map(|(cp, segments)| {
            let mut control_points = [[0.; 3]; 4];
            for i in 0..4 {
                for k in 0..3 {
                    control_points[i][k] = Scalar::Literal(cp[i][k]).evaluate(p)?;
                }
            }
            Ok(mesh_model::multi_sweep::Span {
                control_points,
                segments,
                scale: [[1.; 2]; 4],
                twist: [0.; 4],
            })
        })
        .collect()
}
fn validate_bounds(spans: &[CurveSpan]) -> Result<()> {
    if !(1..=16).contains(&spans.len())
        || spans.iter().any(|s| !(2..=128).contains(&s.segments))
        || spans.iter().map(|s| u64::from(s.segments)).sum::<u64>() > 512
    {
        return Err(failure(
            None,
            "curve requires 1..16 spans, 2..128 intervals/span, <=512 intervals",
        ));
    }
    Ok(())
}
pub(crate) fn validate_curve(spans: &[CurveSpan], p: &Program) -> Result<()> {
    validate_bounds(spans)?;
    let controls = spans
        .iter()
        .map(|s| {
            let mut cp = [[0.; 3]; 4];
            for (i, row) in cp.iter_mut().enumerate() {
                for (k, v) in row.iter_mut().enumerate() {
                    *v = s.control_points[i][k].evaluate_f64(p)?;
                    s.control_points[i][k].evaluate(p)?;
                }
            }
            Ok((cp, s.segments))
        })
        .collect::<Result<Vec<_>>>()?;
    model(mesh_model::authored_curve::sample(&controls))?;
    // The lowered curve must independently satisfy the same bounded contract.
    let lowered = controls
        .iter()
        .map(|(cp, n)| (cp.map(|r| r.map(|v| f64::from(v as f32))), *n))
        .collect::<Vec<_>>();
    model(mesh_model::authored_curve::sample(&lowered))?;
    Ok(())
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn sweep(
    p: &Program,
    consumer: &str,
    curve_name: &str,
    profile_name: &str,
    shapes: &[SweepShape],
    up: &[Scalar; 3],
    capped: bool,
    material: u32,
    side_v_policy: mesh_model::multi_sweep::SideVPolicy,
) -> Result<mesh_model::multi_sweep::Params> {
    let mut spans = curve(p, consumer, curve_name)?;
    if spans.len() != shapes.len() {
        return Err(failure(
            Some(consumer),
            "sweep shape count must match curve span count",
        ));
    }
    let mut previous: Option<([f64; 2], f64)> = None;
    for shape in shapes {
        let mut scale = [[0.; 2]; 4];
        let mut twist = [0.; 4];
        for (i, row) in scale.iter_mut().enumerate() {
            for (k, value) in row.iter_mut().enumerate() {
                *value = shape.scale[i][k].evaluate_f64(p)?;
                if *value <= 0. {
                    return Err(failure(Some(consumer), "sweep scales must be positive"));
                }
            }
            twist[i] = shape.twist[i].evaluate_f64(p)?;
            if twist[i].abs() > 32. * std::f64::consts::PI {
                return Err(failure(
                    Some(consumer),
                    "sweep twist exceeds +/-32*pi radians",
                ));
            }
        }
        if previous.is_some_and(|end| end != (scale[0], twist[0])) {
            return Err(failure(
                Some(consumer),
                "authored sweep shape joins must share exact scale and twist",
            ));
        }
        previous = Some((scale[3], twist[3]));
    }
    for (span, shape) in spans.iter_mut().zip(shapes) {
        span.scale = [
            values(&shape.scale[0], p)?,
            values(&shape.scale[1], p)?,
            values(&shape.scale[2], p)?,
            values(&shape.scale[3], p)?,
        ];
        span.twist = values(&shape.twist, p)?;
    }
    let profile = resolve_profile(p, consumer, profile_name)?;
    let mesh = profile_mesh(&profile)?;
    let face = mesh
        .faces
        .values()
        .next()
        .ok_or_else(|| failure(None, "profile resource is empty"))?;
    let range = face
        .ring_ranges()
        .map_err(|e| crate::DocumentError::Invalid(e.to_string()))?[0]
        .clone();
    let points = face.vertices[range]
        .iter()
        .map(|v| {
            let x = mesh.vertices[v];
            [x[0], x[1]]
        })
        .collect();
    Ok(mesh_model::multi_sweep::Params {
        side_v_policy,
        profile: points,
        holes: profile.holes,
        spans,
        up: values(up, p)?,
        capped,
        material,
    })
}
impl Program {
    /// CPU authoring diagnostic over f64 Scalars, not executed mesh geometry or
    /// continuous spline length. Names are local to this Program's step list.
    pub fn inspect_curve(&self, name: &str) -> Result<mesh_model::authored_curve::Report> {
        self.validate()?;
        let (spans, closed) = authored(self, name, 0)?;
        sample_authored(&spans, closed)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CurveAddress {
    pub span: u32,
    pub t: Scalar,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CurveSplitSide {
    Before,
    After,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CurveEdit {
    Trim {
        start: CurveAddress,
        end: CurveAddress,
    },
    Split {
        at: CurveAddress,
        side: CurveSplitSide,
    },
    Reverse {},
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ResourceLoftSection {
    pub profile: String,
    pub origin: [Scalar; 3],
    pub axis_u: [Scalar; 3],
    pub axis_v: [Scalar; 3],
    #[serde(default)]
    pub seam_offsets: Vec<u32>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CurveRepeatResource {
    pub distribution: crate::program_detail::CurveDistribution,
    pub start_margin: Scalar,
    pub end_margin: Scalar,
    pub anchor: [Scalar; 3],
    pub source_forward: [Scalar; 3],
    pub source_up: [Scalar; 3],
    pub orientation: crate::program_detail::CurveOrientation,
    pub keep_original: bool,
}
pub(crate) fn loft(
    p: &Program,
    consumer: &str,
    sections: &[ResourceLoftSection],
) -> Result<Vec<mesh_model::LoftSection>> {
    if !(2..=32).contains(&sections.len()) {
        return Err(failure(
            Some(consumer),
            "loft requires 2..32 explicit sections",
        ));
    }
    sections
        .iter()
        .map(|s| {
            Ok(mesh_model::LoftSection {
                profile: resolve_profile(p, consumer, &s.profile)?,
                origin: values(&s.origin, p)?,
                axis_u: values(&s.axis_u, p)?,
                axis_v: values(&s.axis_v, p)?,
                seam_offsets: s.seam_offsets.clone(),
            })
        })
        .collect()
}
pub(crate) fn authored(
    p: &Program,
    name: &str,
    depth: usize,
) -> Result<(Vec<mesh_model::authored_curve::AuthoredSpan>, bool)> {
    if depth > 128 {
        return Err(failure(Some(name), "curve derivation exceeds depth bound"));
    }
    let action = &p
        .steps
        .iter()
        .find(|s| s.name == name)
        .ok_or_else(|| failure(Some(name), "unknown curve resource"))?
        .action;
    match action {
        Action::DefineCurve { spans } | Action::DefineClosedCurve { spans } => {
            validate_bounds(spans)?;
            let closed = matches!(action, Action::DefineClosedCurve { .. });
            let controls = spans
                .iter()
                .map(|s| {
                    let mut cp = [[0.; 3]; 4];
                    for (i, row) in cp.iter_mut().enumerate() {
                        for (k, v) in row.iter_mut().enumerate() {
                            *v = s.control_points[i][k].evaluate_f64(p)?;
                        }
                    }
                    Ok((cp, s.segments))
                })
                .collect::<Result<Vec<_>>>()?;
            sample_authored(&controls, closed)?;
            Ok((controls, closed))
        }
        Action::DeriveCurve { curve, edit } => {
            resolve(p, name, curve)?;
            let (spans, closed) = authored(p, curve, depth + 1)?;
            if matches!(edit, CurveEdit::Reverse {}) {
                let out = mesh_model::authored_curve::reverse(&spans);
                sample_authored(&out, closed)?;
                return Ok((out, closed));
            }
            let addr = |a: &CurveAddress| -> Result<mesh_model::authored_curve::Address> {
                Ok(mesh_model::authored_curve::Address {
                    span: a.span,
                    t: a.t.evaluate_f64(p)?,
                })
            };
            let first = mesh_model::authored_curve::Address { span: 0, t: 0. };
            let last = mesh_model::authored_curve::Address {
                span: (spans.len() - 1) as u32,
                t: 1.,
            };
            let (start, end) = match edit {
                CurveEdit::Trim { start, end } => (addr(start)?, addr(end)?),
                CurveEdit::Split { at, side } => {
                    let a = addr(at)?;
                    if (a.span == first.span && a.t == first.t)
                        || (a.span == last.span && a.t == last.t)
                    {
                        return Err(failure(
                            Some(name),
                            "split requires an interior curve address",
                        ));
                    }
                    match side {
                        CurveSplitSide::Before => (first, addr(at)?),
                        CurveSplitSide::After => (addr(at)?, last),
                    }
                }
                _ => unreachable!(),
            };
            let intervals = spans
                .iter()
                .enumerate()
                .filter(|(i, _)| {
                    *i >= start.span as usize
                        && *i <= end.span as usize
                        && !(*i == start.span as usize && start.t == 1.)
                        && !(*i == end.span as usize && end.t == 0.)
                })
                .map(|(_, s)| s.1)
                .collect::<Vec<_>>();
            Ok((
                model(mesh_model::authored_curve::trim(
                    &spans, start, end, &intervals,
                ))?,
                false,
            ))
        }
        _ => Err(failure(Some(name), "expected curve definition")),
    }
}
pub(crate) fn sample_authored(
    spans: &[mesh_model::authored_curve::AuthoredSpan],
    closed: bool,
) -> Result<mesh_model::authored_curve::Report> {
    model(if closed {
        mesh_model::authored_curve::sample_closed(spans)
    } else {
        mesh_model::authored_curve::sample(spans)
    })
}
pub(crate) fn validate_definition(p: &Program, name: &str) -> Result<()> {
    let (spans, closed) = authored(p, name, 0)?;
    let lowered = spans
        .iter()
        .map(|(cp, n)| {
            let mut checked = [[0.; 3]; 4];
            for (i, row) in checked.iter_mut().enumerate() {
                for (k, value) in row.iter_mut().enumerate() {
                    *value = f64::from(Scalar::Literal(cp[i][k]).evaluate(p)?);
                }
            }
            Ok((checked, *n))
        })
        .collect::<Result<Vec<_>>>()?;
    sample_authored(&lowered, closed)?;
    Ok(())
}
pub(crate) fn compile_edit(
    edit: &crate::program::Edit,
    p: &Program,
    consumer: &str,
) -> Result<crate::SelectionOperation> {
    if let crate::program::Edit::PathRepeatResource { path, params } = edit {
        return crate::program_paths::compile_repeat(p, consumer, path, params);
    }
    if let crate::program::Edit::PathDeformResource { path, params } = edit {
        return crate::program_paths::compile_deform(p, consumer, path, params);
    }
    let crate::program::Edit::CurveRepeatResource { curve, params } = edit else {
        return edit.compile(p);
    };
    resolve(p, consumer, curve)?;
    let (spans, closed) = authored(p, curve, 0)?;
    if closed {
        return Err(failure(
            Some(consumer),
            "curve repeat resource requires an open curve",
        ));
    }
    let report = sample_authored(&spans, false)?;
    if !(2..=257).contains(&report.samples.len()) {
        return Err(failure(
            Some(consumer),
            "curve repeat requires 2..257 authored samples",
        ));
    }
    let path = report
        .samples
        .into_iter()
        .map(|s| s.position.map(Scalar::Literal))
        .collect();
    let legacy = crate::program_detail::CurveRepeat {
        path,
        distribution: params.distribution.clone(),
        start_margin: params.start_margin.clone(),
        end_margin: params.end_margin.clone(),
        anchor: params.anchor.clone(),
        source_forward: params.source_forward.clone(),
        source_up: params.source_up.clone(),
        orientation: params.orientation.clone(),
        keep_original: params.keep_original,
    };
    Ok(crate::SelectionOperation::CurveRepeat {
        params: legacy.compile(p)?,
    })
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn closed_sweep(
    p: &Program,
    consumer: &str,
    curve: &str,
    profile: &str,
    initial_up: &[Scalar; 3],
    twist_turns: i32,
    material: u32,
) -> Result<Operation> {
    resolve(p, consumer, curve)?;
    let (spans, closed) = authored(p, curve, 0)?;
    if !closed {
        return Err(failure(
            Some(consumer),
            "closed sweep requires a closed curve resource",
        ));
    }
    if !(-10..=10).contains(&twist_turns) {
        return Err(failure(
            Some(consumer),
            "closed sweep twist turns must be -10..10",
        ));
    }
    let report = sample_authored(&spans, true)?;
    if !(3..=64).contains(&report.samples.len()) {
        return Err(failure(
            Some(consumer),
            "closed sweep requires 3..64 authored samples",
        ));
    }
    let path = report
        .samples
        .into_iter()
        .map(|s| values(&s.position.map(Scalar::Literal), p))
        .collect::<Result<Vec<_>>>()?;
    Ok(Operation::ClosedCurveSweep {
        profile: resolve_profile(p, consumer, profile)?,
        path,
        initial_up: values(initial_up, p)?,
        twist_degrees: twist_turns as f32 * 360.,
        material,
    })
}
