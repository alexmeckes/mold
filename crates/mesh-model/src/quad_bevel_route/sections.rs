//! Replace source stations with sampled incoming/outgoing profile sections.
use super::*;

pub(super) fn sample_sections(
    source: &PolyMesh,
    params: &Params,
    route: &RouteTopology,
) -> Result<RouteSections, ModelError> {
    let row = &route.row;
    let closed = route.closed;
    let controls = &route.controls;
    let station_count = row.len();
    let segment_count = route.sides.len();
    let profile_samples = params.profile.len();
    let corners = &route.corners;
    let collar = &route.collar;
    let sides = &route.sides;
    let rails = &route.rails;
    let has_color = route.has_color;
    let shared_colors = &route.shared_colors;
    let mut mesh = source.clone();
    for o in collar {
        mesh.faces.remove(o);
        mesh.game_attributes.uv1.remove(o);
        mesh.game_attributes.colors.remove(o);
    }
    let mut target_positions = BTreeMap::new();
    let mut colors = BTreeMap::new();
    // Two sections at a corner; one shared section at every ordinary station.
    let mut incoming = vec![vec![row[0]; profile_samples]; station_count];
    let mut outgoing = incoming.clone();
    let mut fractions = vec![[0.; 2]; station_count];
    for i in 0..station_count {
        let v = row[i];
        if !closed && (i == 0 || i + 1 == station_count) {
            incoming[i] = vec![v; profile_samples];
            outgoing[i] = vec![v; profile_samples];
            continue;
        }
        let c = source.vertices[&v].map(f64::from);
        if let Some(corner) = corners.get(&i) {
            for j in 0..profile_samples {
                let p = params.profile[j];
                let (a, b) = if corner.inner_profile_index == 0 {
                    (p[0], p[1])
                } else {
                    (p[1], p[0])
                };
                let q = 1. - a - b;
                for arm in 0..2 {
                    if arm == 1 && (j == 0 || j + 1 == profile_samples) {
                        outgoing[i][j] = incoming[i][j];
                        continue;
                    }
                    let prev_is_first =
                        corner.radial[0] == row[(i + station_count - 1) % station_count];
                    let quadrant = if (arm == 0) == prev_is_first { 3 } else { 1 };
                    let p = std::array::from_fn(|k| {
                        c[k] + a * (corner.samples[0].position[k] - c[k])
                            + b * (corner.samples[2].position[k] - c[k])
                            + 0.5 * q * (corner.samples[quadrant].position[k] - c[k])
                    });
                    let id = add_sampled_vertex(
                        &mut mesh,
                        &mut target_positions,
                        p,
                        controls.widths[i],
                    )?;
                    if has_color {
                        colors.insert(
                            id,
                            blend(
                                &[
                                    corner.samples[0].color.unwrap(),
                                    corner.samples[2].color.unwrap(),
                                    shared_colors[&v],
                                    corner.samples[quadrant].color.unwrap(),
                                ],
                                &[a, b, 0.5 * q, 0.5 * q],
                            )?,
                        );
                    }
                    if arm == 0 {
                        incoming[i][j] = id;
                    } else {
                        outgoing[i][j] = id;
                    }
                }
            }
        } else {
            let segment = if i < segment_count { i } else { i - 1 };
            let endpoint = usize::from(segment != i);
            let mut dirs = [[0.; 3]; 2];
            for side in 0..2 {
                let rail = rails[segment][side][endpoint];
                dirs[side] = std::array::from_fn(|k| f64::from(source.vertices[&rail][k]) - c[k]);
                let length = vector_length(dirs[side]);
                if !length.is_finite() || controls.widths[i] >= 0.5 * length {
                    return Err(unsupported(
                        "quad route width exceeds half a transverse rail",
                    ));
                }
                fractions[i][side] = controls.widths[i] / length;
            }
            for &j in &controls.active_samples[i] {
                let p = params.profile[j];
                let position = std::array::from_fn(|k| {
                    c[k] + p[0] * fractions[i][0] * dirs[0][k] + p[1] * fractions[i][1] * dirs[1][k]
                });
                let id = add_sampled_vertex(
                    &mut mesh,
                    &mut target_positions,
                    position,
                    controls.widths[i],
                )?;
                incoming[i][j] = id;
                outgoing[i][j] = id;
                if has_color {
                    let a = sampled(
                        source,
                        sides[segment][0],
                        &source.game_attributes.colors[&sides[segment][0]],
                        v,
                        rails[segment][0][endpoint],
                        fractions[i][0],
                    )?;
                    let b = sampled(
                        source,
                        sides[segment][1],
                        &source.game_attributes.colors[&sides[segment][1]],
                        v,
                        rails[segment][1][endpoint],
                        fractions[i][1],
                    )?;
                    colors.insert(
                        id,
                        blend(&[shared_colors[&v], a, b], &[1. - p[0] - p[1], p[0], p[1]])?,
                    );
                }
            }
        }
        mesh.vertices.remove(&v);
    }
    Ok(RouteSections {
        mesh,
        target_positions,
        colors,
        incoming,
        outgoing,
        fractions,
    })
}
