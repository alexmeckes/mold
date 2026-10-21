//! Bounded sampled constructors sharing the checked profile/revolve pipeline.
//! Trigonometry here produces host primitive constants, as for Cylinder. GPU
//! execution constructs the final output from literal position/corner recipes.
use super::*;

fn positive(values: &[f32]) -> Result<(), ModelError> {
    if values.iter().any(|v| !v.is_finite() || *v <= 0.) {
        return Err(invalid(
            "constructor dimensions must be finite and positive",
        ));
    }
    Ok(())
}
fn count(value: u32, min: u32, max: u32) -> Result<usize, ModelError> {
    if !(min..=max).contains(&value) {
        return Err(unsupported(format!(
            "constructor sample count must be {min}..{max}"
        )));
    }
    Ok(value as usize)
}
/// Appends a centered Z-axis primitive, reserving scratch profile IDs as well.
/// Existing mesh IDs are never renumbered; publication validation remains the
/// caller's responsibility after combining disconnected components.
pub(crate) fn build(out: &mut PolyMesh, primitive: &Primitive) -> Result<(), ModelError> {
    let mut meridian: Vec<[f32; 2]> = vec![]; // radius, centered Z
    let segments = match *primitive {
        Primitive::Sphere {
            radius,
            segments,
            rings,
        } => {
            positive(&[radius])?;
            let n = count(rings, 2, 63)?;
            meridian.push([0., -radius]);
            for j in 1..n {
                let a = -std::f64::consts::FRAC_PI_2 + std::f64::consts::PI * j as f64 / n as f64;
                meridian.push([
                    (f64::from(radius) * a.cos()) as f32,
                    (f64::from(radius) * a.sin()) as f32,
                ]);
            }
            meridian.push([0., radius]);
            segments
        }
        Primitive::Cone {
            radius,
            height,
            segments,
        } => {
            positive(&[radius, height])?;
            meridian = vec![
                [0., -height / 2.],
                [radius, -height / 2.],
                [0., height / 2.],
            ];
            segments
        }
        Primitive::Frustum {
            bottom_radius,
            top_radius,
            height,
            segments,
        } => {
            positive(&[bottom_radius, top_radius, height])?;
            meridian = vec![
                [0., -height / 2.],
                [bottom_radius, -height / 2.],
                [top_radius, height / 2.],
                [0., height / 2.],
            ];
            segments
        }
        Primitive::Torus {
            major_radius,
            minor_radius,
            segments,
            minor_segments,
        } => {
            positive(&[major_radius, minor_radius])?;
            if major_radius <= minor_radius {
                return Err(invalid("torus major radius must exceed minor radius"));
            }
            let n = count(minor_segments, 3, 64)?;
            for j in 0..n {
                let a = std::f64::consts::TAU * j as f64 / n as f64;
                meridian.push([
                    (f64::from(major_radius) + f64::from(minor_radius) * a.cos()) as f32,
                    (f64::from(minor_radius) * a.sin()) as f32,
                ]);
            }
            segments
        }
        Primitive::Capsule {
            radius,
            cylinder_height,
            segments,
            hemisphere_rings,
        } => {
            positive(&[radius])?;
            if !cylinder_height.is_finite() || cylinder_height < 0. {
                return Err(invalid(
                    "capsule cylinder height must be finite and nonnegative",
                ));
            }
            let n = count(hemisphere_rings, 1, 31)?;
            meridian.push([0., -cylinder_height / 2. - radius]);
            for j in 1..=n {
                let a = -std::f64::consts::FRAC_PI_2
                    + std::f64::consts::FRAC_PI_2 * j as f64 / n as f64;
                meridian.push([
                    (f64::from(radius) * a.cos()) as f32,
                    (-f64::from(cylinder_height) / 2. + f64::from(radius) * a.sin()) as f32,
                ]);
            }
            if cylinder_height > 0. {
                meridian.push([radius, cylinder_height / 2.]);
            }
            for j in 1..n {
                let a = std::f64::consts::FRAC_PI_2 * j as f64 / n as f64;
                meridian.push([
                    (f64::from(radius) * a.cos()) as f32,
                    (f64::from(cylinder_height) / 2. + f64::from(radius) * a.sin()) as f32,
                ]);
            }
            meridian.push([0., cylinder_height / 2. + radius]);
            segments
        }
        _ => return Err(unsupported("not a sampled constructor")),
    };
    count(segments, 3, 64)?;
    if meridian.len() > 64 || meridian.iter().flatten().any(|v| !v.is_finite()) {
        return Err(unsupported(
            "constructor meridian exceeds finite 64-corner budget",
        ));
    }
    let mut scratch = PolyMesh {
        next_id: out.next_id,
        ..PolyMesh::default()
    };
    let mut vertices = vec![];
    for &[r, z] in &meridian {
        vertices.push(add_vertex(&mut scratch, [r, 0., z])?);
    }
    let face = add_face(&mut scratch, vertices, meridian, 0)?;
    rebuild_edges(&mut scratch)?;
    let plan = plan(
        &scratch,
        &Operation::Revolve {
            face,
            axis_origin: [0.; 3],
            axis_direction: [0., 0., 1.],
            angle_degrees: 360.,
            segments,
        },
    )?;
    let built = evaluate_reference(&plan)?;
    out.next_id = built.next_id;
    out.vertices.extend(built.vertices);
    out.faces.extend(built.faces);
    out.edges.extend(built.edges);
    Ok(())
}
