//! Intersections of two offset boundary lines in one planar face chart.
//! These support straight bevel strips and explicit planar junction patches;
//! they do not define a rolling-ball corner surface.
use super::*;

#[derive(Clone, Copy, Debug)]
pub(crate) struct CornerOffset {
    pub(crate) position: [f64; 3],
    /// Affine weights for the face's [previous, corner, next] vertices.
    /// Reflex corners can require negative weights.
    pub(crate) weights: [f64; 3],
}

pub(crate) fn corner(
    source: &PolyMesh,
    face: &PolyFace,
    index: usize,
    width: f64,
    selected_prev: bool,
    selected_next: bool,
) -> Result<CornerOffset, ModelError> {
    if !width.is_finite() || width <= 0. || index >= face.vertices.len() {
        return Err(invalid(
            "connected bevel corner requires positive width and a valid corner",
        ));
    }
    if !face.hole_starts.is_empty() || face.vertices.len() < 3 {
        return Err(unsupported(
            "connected bevel corner requires a simple planar face",
        ));
    }
    face_projection(source, face)?;
    let n = face.vertices.len();
    let points = [
        face.vertices[(index + n - 1) % n],
        face.vertices[index],
        face.vertices[(index + 1) % n],
    ]
    .map(|v| source.vertices[&v]);
    let origin = points[1].map(f64::from);
    if !selected_prev && !selected_next {
        return Ok(CornerOffset {
            position: origin,
            weights: [0., 1., 0.],
        });
    }
    let mut normal = [0.; 3];
    let face_origin = source.vertices[&face.vertices[0]];
    for pair in face.vertices[1..].windows(2) {
        let c = cross(
            sub(source.vertices[&pair[0]], face_origin),
            sub(source.vertices[&pair[1]], face_origin),
        );
        for k in 0..3 {
            normal[k] += c[k];
        }
    }
    let area = dot(normal, normal).sqrt();
    if !area.is_finite() || area == 0. {
        return Err(unsupported(
            "connected bevel corner has no oriented face normal",
        ));
    }
    normal = normal.map(|x| x / area);
    let a = sub(points[0], points[1]);
    let b = sub(points[2], points[1]);
    let la = dot(a, a).sqrt();
    let lb = dot(b, b).sqrt();
    if !la.is_finite() || !lb.is_finite() || la == 0. || lb == 0. {
        return Err(unsupported(
            "connected bevel corner has a collapsed boundary edge",
        ));
    }
    let inward_prev = cross(normal, a.map(|x| -x / la));
    let inward_next = cross(normal, b.map(|x| x / lb));
    let height_a = dot(a, inward_next);
    let height_b = dot(b, inward_prev);
    if height_a.abs() <= la * 1e-7 || height_b.abs() <= lb * 1e-7 {
        return Err(unsupported(
            "connected bevel corner offset lines are nearly parallel",
        ));
    }
    let alpha = if selected_next { width / height_a } else { 0. };
    let beta = if selected_prev { width / height_b } else { 0. };
    if !alpha.is_finite() || !beta.is_finite() || alpha.abs() >= 0.4 || beta.abs() >= 0.4 {
        return Err(unsupported(
            "connected bevel corner width exceeds 0.4 of an adjacent boundary segment",
        ));
    }
    let position = std::array::from_fn(|k| origin[k] + alpha * a[k] + beta * b[k]);
    let rounded = position.map(|x| x as f32);
    if (0..3).any(|k| {
        !rounded[k].is_finite() || (f64::from(rounded[k]) - position[k]).abs() > width * 1e-5
    }) {
        return Err(unsupported(
            "connected bevel corner exceeds width-relative f32 rounding audit 1e-5",
        ));
    }
    // Check the actual signed distances independently of the affine solve.
    let displacement = std::array::from_fn(|k| position[k] - origin[k]);
    for (inward, selected) in [(inward_prev, selected_prev), (inward_next, selected_next)] {
        let expected = if selected { width } else { 0. };
        if (dot(displacement, inward) - expected).abs() > width * 1e-7 {
            return Err(unsupported(
                "connected bevel corner failed its offset-distance audit",
            ));
        }
    }
    Ok(CornerOffset {
        position,
        weights: [alpha, 1. - alpha - beta, beta],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chart(points: &[[f32; 3]]) -> (PolyMesh, PolyFace) {
        let mut mesh = PolyMesh::default();
        let vertices = points
            .iter()
            .enumerate()
            .map(|(i, &p)| {
                let v = VertexId(i as u64 + 1);
                mesh.vertices.insert(v, p);
                v
            })
            .collect::<Vec<_>>();
        let face = PolyFace {
            corner_uvs: vec![[0.; 2]; vertices.len()],
            vertices,
            material: 0,
            shading: FaceShading::Flat,
            quad_diagonal: None,
            hole_starts: vec![],
            hole_names: vec![],
        };
        (mesh, face)
    }
    fn close(a: [f64; 3], b: [f64; 3]) {
        assert!((0..3).all(|k| (a[k] - b[k]).abs() < 1e-6), "{a:?} != {b:?}");
    }
    #[test]
    fn axis_corner_single_and_double_offsets_have_requested_dimensions() {
        let (mesh, face) = chart(&[[0., 0., 0.], [2., 0., 0.], [2., 2., 0.], [0., 2., 0.]]);
        for (prev, next, expected) in [
            (true, false, [0.25, 0., 0.]),
            (false, true, [0., 0.25, 0.]),
            (true, true, [0.25, 0.25, 0.]),
            (false, false, [0.; 3]),
        ] {
            let result = corner(&mesh, &face, 0, 0.25, prev, next).unwrap();
            close(result.position, expected);
            assert!((result.weights.iter().sum::<f64>() - 1.).abs() < 1e-12);
            let ids = [face.vertices[3], face.vertices[0], face.vertices[1]];
            close(
                std::array::from_fn(|k| {
                    ids.iter()
                        .zip(result.weights)
                        .map(|(v, w)| f64::from(mesh.vertices[v][k]) * w)
                        .sum()
                }),
                expected,
            );
        }
    }
    #[test]
    fn oblique_spatial_corner_measures_perpendicular_width() {
        let (mesh, face) = chart(&[[0., 0., 0.], [2., 0., 2.], [3., 2., 5.], [1., 2., 3.]]);
        let result = corner(&mesh, &face, 0, 0.125, true, true).unwrap();
        let p = result.position;
        for end in [[2., 0., 2.], [1., 2., 3.]] {
            let d = cross(p, end);
            let distance = (dot(d, d) / dot(end, end)).sqrt();
            assert!((distance - 0.125).abs() < 1e-12);
        }
        assert!((p[2] - p[0] - p[1]).abs() < 1e-12);
    }
    #[test]
    fn winding_reversal_keeps_the_same_inward_offset() {
        let points = [[0., 0., 0.], [3., 0., 0.], [2., 2., 0.], [0., 2., 0.]];
        let (mesh, face) = chart(&points);
        let a = corner(&mesh, &face, 1, 0.125, true, true).unwrap();
        let mut reversed = points;
        reversed.reverse();
        let (mesh, face) = chart(&reversed);
        let b = corner(&mesh, &face, 2, 0.125, true, true).unwrap();
        close(a.position, b.position);
    }
    #[test]
    fn reflex_face_corner_uses_signed_offsets_and_extrapolation() {
        let (mesh, face) = chart(&[
            [0., 0., 0.],
            [3., 0., 0.],
            [3., 1., 0.],
            [1., 1., 0.],
            [1., 3., 0.],
            [0., 3., 0.],
        ]);
        let result = corner(&mesh, &face, 3, 0.125, true, true).unwrap();
        close(result.position, [0.875, 0.875, 0.]);
        assert!(result.weights[0] < 0. && result.weights[2] < 0.);
    }
    #[test]
    fn unstable_width_and_rounding_reject_instead_of_publishing_bad_corners() {
        let (mesh, face) = chart(&[[0., 0., 0.], [2., 0., 0.], [2., 2., 0.], [0., 2., 0.]]);
        for width in [0., f64::NAN, 2., 3.] {
            assert!(corner(&mesh, &face, 0, width, true, true).is_err());
        }
        let points = [
            [1_000_000., 0., 0.],
            [1_000_002., 0., 0.],
            [1_000_002., 2., 0.],
            [1_000_000., 2., 0.],
        ];
        let (mesh, face) = chart(&points);
        assert!(corner(&mesh, &face, 0, 0.01, true, true).is_err());
    }
    #[test]
    fn nearly_straight_boundary_corner_rejects_ill_conditioned_join() {
        let (mesh, face) = chart(&[
            [0., 0., 0.],
            [1., 0., 0.],
            [2., 1e-8, 0.],
            [2., 2., 0.],
            [0., 2., 0.],
        ]);
        assert!(corner(&mesh, &face, 1, 0.01, true, true).is_err());
    }
}
