//! Publish audited topology and install deterministic semantic output roles.
use super::*;

pub(super) fn finish(
    source: &PolyMesh,
    params: &Params,
    route: &RouteTopology,
    faces: RouteFaces,
) -> Result<OperationPlan, ModelError> {
    let row = &route.row;
    let closed = route.closed;
    let controls = &route.controls;
    let station_count = row.len();
    let segment_count = route.sides.len();
    let profile_samples = params.profile.len();
    let RouteFaces {
        mesh,
        roles,
        provenance,
        incoming,
        outgoing,
        support_vertices,
        center_vertices,
        corner_vertices,
        support_pairs,
        support_vertex_roles,
        support_edge_roles,
    } = faces;
    let mut result = detail_plan::finish(source, mesh, roles, provenance)?;
    for j in 0..profile_samples {
        let vertices = (0..station_count)
            .filter(|&i| {
                controls.active_samples[i].contains(&j)
                    || !closed
                        && (j == 0 || j + 1 == profile_samples)
                        && (i == 0 || i + 1 == station_count)
            })
            .flat_map(|i| [incoming[i][j], outgoing[i][j]])
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let pairs = (0..segment_count)
            .filter(|&i| {
                (controls.active_samples[i].contains(&j)
                    || !closed && i == 0 && (j == 0 || j + 1 == profile_samples))
                    && (controls.active_samples[(i + 1) % station_count].contains(&j)
                        || !closed
                            && i + 1 == segment_count
                            && (j == 0 || j + 1 == profile_samples))
            })
            .map(|i| key([outgoing[i][j], incoming[(i + 1) % station_count][j]]))
            .collect();
        result.vertex_roles.insert(format!("profile_{j}"), vertices);
        boundary_extrude::install_edge_role(&mut result, &format!("profile_{j}"), &pairs);
        if j == 0 || j + 1 == profile_samples {
            let name = if j == 0 { "rail_left" } else { "rail_right" };
            result.vertex_roles.insert(
                name.into(),
                result.vertex_roles[&format!("profile_{j}")].clone(),
            );
            boundary_extrude::install_edge_role(&mut result, name, &pairs);
        }
    }
    let five = controls
        .start_poles
        .iter()
        .map(|&i| incoming[i][profile_samples / 2])
        .chain(
            controls
                .end_poles
                .iter()
                .map(|&i| incoming[station_count - 1 - i][profile_samples / 2]),
        )
        .collect::<Vec<_>>();
    let three = controls
        .start_poles
        .iter()
        .map(|&i| incoming[i + 1][profile_samples / 2])
        .chain(
            controls
                .end_poles
                .iter()
                .map(|&i| incoming[station_count - 2 - i][profile_samples / 2]),
        )
        .collect::<Vec<_>>();
    let transitions = result.output_roles["bevel"]
        .iter()
        .copied()
        .filter(|id| {
            result.topology.faces[id]
                .vertices
                .iter()
                .any(|v| five.contains(v) || three.contains(v))
                || result.output_roles["tips"].contains(id)
        })
        .collect();
    result
        .output_roles
        .insert("transitions".into(), transitions);
    result.vertex_roles.insert("poles_five".into(), five);
    result.vertex_roles.insert("poles_three".into(), three);
    let corner_set = corner_vertices
        .iter()
        .chain(&support_vertices)
        .chain(&center_vertices)
        .copied()
        .collect::<BTreeSet<_>>();
    for (name, degree) in [("corner_poles_three", 3), ("corner_poles_five", 5)] {
        let vertices = corner_set
            .iter()
            .copied()
            .filter(|v| {
                result
                    .topology
                    .edges
                    .values()
                    .filter(|e| e.vertices.contains(v))
                    .count()
                    == degree
            })
            .collect();
        result.vertex_roles.insert(name.into(), vertices);
    }
    result
        .vertex_roles
        .insert("corner_centers".into(), center_vertices);
    result
        .vertex_roles
        .insert("corner_support".into(), support_vertices);
    result
        .vertex_roles
        .insert("corners".into(), corner_vertices);
    let mut station_vertices = BTreeSet::new();
    for v in &controls.width_stations {
        let i = row.iter().position(|w| w == v).unwrap();
        for &j in &controls.active_samples[i] {
            station_vertices.insert(incoming[i][j]);
            station_vertices.insert(outgoing[i][j]);
        }
    }
    result.vertex_roles.insert(
        "width_stations".into(),
        station_vertices.into_iter().collect(),
    );
    boundary_extrude::install_edge_role(&mut result, "corner_support", &support_pairs);
    for (index, vertices) in support_vertex_roles {
        result
            .vertex_roles
            .insert(format!("support_{index}"), vertices);
        boundary_extrude::install_edge_role(
            &mut result,
            &format!("support_{index}"),
            &support_edge_roles[&index],
        );
    }
    for (name, v) in [("start", row[0]), ("end", row[station_count - 1])] {
        result
            .vertex_roles
            .insert(name.into(), if closed { vec![] } else { vec![v] });
    }
    Ok(result)
}
