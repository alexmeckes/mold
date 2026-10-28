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
pub(crate) fn is_definition(action: &Action) -> bool {
    matches!(
        action,
        Action::DefineCurve { .. } | Action::DefineProfile { .. }
    )
}
fn resolve<'a>(p: &'a Program, consumer: &str, name: &str) -> Result<&'a Action> {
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
        _ => Err(failure(
            Some(consumer),
            format!("resource {name} has wrong kind; expected profile definition"),
        )),
    }
}
fn curve(p: &Program, consumer: &str, name: &str) -> Result<Vec<mesh_model::multi_sweep::Span>> {
    let Action::DefineCurve { spans } = resolve(p, consumer, name)? else {
        return Err(failure(
            Some(consumer),
            format!("resource {name} has wrong kind; expected curve definition"),
        ));
    };
    validate_curve(spans, p)?;
    spans
        .iter()
        .map(|s| {
            Ok(mesh_model::multi_sweep::Span {
                control_points: [
                    values(&s.control_points[0], p)?,
                    values(&s.control_points[1], p)?,
                    values(&s.control_points[2], p)?,
                    values(&s.control_points[3], p)?,
                ],
                segments: s.segments,
                scale: [[1.; 2]; 4],
                twist: [0.; 4],
            })
        })
        .collect()
}
pub(crate) fn validate_curve(spans: &[CurveSpan], p: &Program) -> Result<()> {
    if !(1..=16).contains(&spans.len())
        || spans.iter().any(|s| !(2..=128).contains(&s.segments))
        || spans.iter().map(|s| u64::from(s.segments)).sum::<u64>() > 512
    {
        return Err(failure(
            None,
            "curve requires 1..16 spans, 2..128 intervals/span, <=512 intervals",
        ));
    }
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
        let step = self
            .steps
            .iter()
            .find(|s| s.name == name)
            .ok_or_else(|| failure(None, "unknown curve definition"))?;
        let Action::DefineCurve { spans } = &step.action else {
            return Err(failure(None, "expected curve definition"));
        };
        let mut controls = Vec::new();
        for s in spans {
            let mut cp = [[0.; 3]; 4];
            for (i, row) in cp.iter_mut().enumerate() {
                for (k, v) in row.iter_mut().enumerate() {
                    *v = s.control_points[i][k].evaluate_f64(self)?;
                }
            }
            controls.push((cp, s.segments));
        }
        model(mesh_model::authored_curve::sample(&controls))
    }
}
