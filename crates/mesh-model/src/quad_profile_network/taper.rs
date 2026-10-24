use super::*;

/// A rectangular taper cap with no additional contour stations has ten existing
/// fine boundary vertices. Its two half-rectangles each have six boundary
/// vertices, so three quads per half retain every run/contour edge unchanged.
/// Balanced three-valence interior points replace the single pentagon fan.
pub(super) fn quads(
    mesh: &mut PolyMesh,
    poly: &[usize],
    local: &[Point],
    vertices: &[VertexId],
    midpoints: &BTreeMap<(usize, usize), VertexId>,
    pole: f64,
    add: &mut impl FnMut(&mut PolyMesh, &Point) -> Result<VertexId, ModelError>,
) -> Result<Vec<[VertexId; 4]>, ModelError> {
    let [center, left, back_left, back_right, right]: [usize; 5] = poly
        .try_into()
        .map_err(|_| invalid("rectangular taper template requires five coarse vertices"))?;
    let midpoint = |a, b| midpoints[&if a < b { (a, b) } else { (b, a) }];
    let interior = |a: usize, b: usize| Point {
        q: mix(local[a].q, local[b].q, pole),
        z: if pole == 0.5 {
            (local[a].z + local[b].z) * 0.5
        } else {
            local[a].z + (local[b].z - local[a].z) * pole
        },
    };
    let left_interior = add(mesh, &interior(center, back_left))?;
    let right_interior = add(mesh, &interior(center, back_right))?;
    let c = vertices[center];
    let l = vertices[left];
    let bl = vertices[back_left];
    let br = vertices[back_right];
    let r = vertices[right];
    let back = midpoint(back_left, back_right);
    Ok(vec![
        [left_interior, c, midpoint(center, left), l],
        [left_interior, l, midpoint(left, back_left), bl],
        [left_interior, bl, back, c],
        [right_interior, c, back, br],
        [right_interior, br, midpoint(back_right, right), r],
        [right_interior, r, midpoint(right, center), c],
    ])
}
