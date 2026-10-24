use super::*;

/// The two-segment semicircle is a triangular half-diamond. Its front graph
/// midpoint and existing fine edge stations tile it with three convex quads;
/// no interior fan point or additional boundary station is needed.
pub(super) fn quads(
    poly: &[usize],
    vertices: &[VertexId],
    midpoints: &BTreeMap<(usize, usize), VertexId>,
) -> Result<[[VertexId; 4]; 3], ModelError> {
    let [center, left, back, right]: [usize; 4] = poly
        .try_into()
        .map_err(|_| invalid("two-segment rounded cap requires four coarse vertices"))?;
    let midpoint = |a, b| midpoints[&if a < b { (a, b) } else { (b, a) }];
    let c = vertices[center];
    let left_back = midpoint(left, back);
    let back_right = midpoint(back, right);
    Ok([
        [c, midpoint(center, left), vertices[left], left_back],
        [c, left_back, vertices[back], back_right],
        [c, back_right, vertices[right], midpoint(right, center)],
    ])
}
