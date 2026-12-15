//! Preserve the finite expression and bounded native Scalar leaves in programs.
use crate::{
    Result, model,
    program::{Program, Scalar},
};
use mesh_model::sampled_surface::{Domain, Params};

pub(crate) fn program_work(program: &Program) -> Result<usize> {
    let mut total = 0usize;
    for step in program.steps.iter().flat_map(|s| {
        std::iter::once(s).chain(match &s.action {
            crate::program::Action::Body { steps, .. } => steps.as_slice(),
            _ => &[],
        })
    }) {
        if let crate::program::Action::SampledSurface { params } = &step.action {
            total = total.saturating_add(model(params.work())?);
        }
    }
    Ok(total)
}
pub(crate) fn command_work(command: &crate::Command, candidate: &crate::Content) -> Result<usize> {
    match command {
        crate::Command::Operation {
            operation: mesh_model::Operation::SampledSurface { params },
            ..
        } => model(params.work()),
        crate::Command::DefineProgram { program } | crate::Command::ReplaceProgram { program } => {
            program_work(program)
        }
        crate::Command::SetParameters { .. } => candidate
            .program
            .as_ref()
            .map(|p| program_work(&p.definition))
            .unwrap_or(Ok(0)),
        _ => Ok(0),
    }
}

pub(crate) fn compile(p: &Params<Scalar>, program: &Program) -> Result<Params> {
    model(p.work())?;
    let mut scalar = |s: &Scalar| s.evaluate_f64(program);
    let domain = |d: &Domain<Scalar>| -> Result<Domain> {
        Ok(Domain {
            range: [
                d.range[0].evaluate_f64(program)?,
                d.range[1].evaluate_f64(program)?,
            ],
            segments: d.segments,
            periodic: d.periodic,
        })
    };
    Ok(Params {
        u: domain(&p.u)?,
        v: domain(&p.v)?,
        position: [
            p.position[0].map(&mut scalar)?,
            p.position[1].map(&mut scalar)?,
            p.position[2].map(&mut scalar)?,
        ],
        orientation: p.orientation,
        coordinate_bound: p.coordinate_bound.evaluate_f64(program)?,
        max_rounding_error: p.max_rounding_error.evaluate_f64(program)?,
        material: p.material,
    })
}
