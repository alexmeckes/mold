//! Explicit inverse-normal coordinates and topology-qualified band correspondence.
//! Unclaimed or conflicting core vertices retain their exact source position.
#[cfg(test)]
use super::normal_chart::ChartSample;
use super::normal_chart::NormalChart;
use super::*;

type C = [f64; 2];
fn sub2(a: C, b: C) -> C {
    [a[0] - b[0], a[1] - b[1]]
}
fn dot2(a: C, b: C) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
struct Frame {
    midpoint: C,
    transverse: C,
    outward: C,
    source: Vec<(f64, f64, usize)>,
    targets: Vec<[f64; 2]>,
    #[cfg(test)]
    samples: Vec<ChartSample>,
}
fn chart(params: &Params, normal: [f64; 3]) -> Result<NormalChart, ModelError> {
    if params.background_mapping != BackgroundMapping::NormalOffset
        || params.background_normal != BackgroundNormalPolicy::AreaWeightedGeometric
    {
        return Err(invalid(
            "inverse normal band coordinates require normal_offset and area_weighted_geometric",
        ));
    }
    NormalChart::new(
        params
            .background
            .as_ref()
            .ok_or_else(|| invalid("normal_offset requires an immutable background"))?,
        normal,
    )
}
fn frames(
    source: &PolyMesh,
    sections: &[Vec<VertexId>],
    params: &Params,
    chart: &NormalChart,
    center: VertexId,
) -> Result<Vec<Frame>, ModelError> {
    let center = chart
        .inverse(source.vertices[&center].map(f64::from))?
        .coordinates;
    sections
        .iter()
        .zip(&params.incoming)
        .map(|(ids, p)| {
            let samples = ids
                .iter()
                .map(|v| chart.inverse(source.vertices[v].map(f64::from)))
                .collect::<Result<Vec<_>, _>>()?;
            let first = samples
                .first()
                .ok_or_else(|| invalid("empty physical section"))?
                .coordinates;
            let last = samples.last().unwrap().coordinates;
            let midpoint = [(first[0] + last[0]) * 0.5, (first[1] + last[1]) * 0.5];
            let chord = sub2(last, first);
            let length = dot2(chord, chord).sqrt();
            if !length.is_finite() || length <= params.anchor_tolerance {
                return Err(unsupported(
                    "inverse-normal section baseline chord is unresolved",
                ));
            }
            let transverse = chord.map(|x| x / length);
            let mut outward = [transverse[1], -transverse[0]];
            let orientation = dot2(outward, sub2(midpoint, center));
            if orientation.abs() <= params.anchor_tolerance {
                return Err(unsupported(
                    "inverse-normal section inward orientation is unresolved",
                ));
            }
            if orientation < 0. {
                outward = outward.map(|x| -x);
            }
            let row = samples
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    (
                        dot2(sub2(s.coordinates, midpoint), transverse),
                        s.signed_depth,
                        i,
                    )
                })
                .collect::<Vec<_>>();
            if row
                .windows(2)
                .any(|p| p[1].0 + params.anchor_tolerance < p[0].0)
            {
                return Err(unsupported(
                    "inverse-normal section reverses baseline transverse order",
                ));
            }
            if samples
                .iter()
                .any(|s| dot2(sub2(s.coordinates, midpoint), outward).abs() > length * 0.1)
            {
                return Err(unsupported(
                    "inverse-normal section exceeds baseline transverse-plane deviation bound",
                ));
            }
            let bands = p
                .bands
                .as_ref()
                .ok_or_else(|| invalid("normal_offset requires explicit physical bands"))?;
            let targets = sections::band_targets(&row, bands, p, params.anchor_tolerance)?;
            Ok(Frame {
                midpoint,
                transverse,
                outward,
                source: row,
                targets,
                #[cfg(test)]
                samples,
            })
        })
        .collect()
}

/// Walk opposite edges through selected quads, carrying exact mouth station labels.
/// Conflicting station or branch labels are never averaged or force assigned.
fn correspondence(
    source: &PolyMesh,
    faces: &[FaceId],
    sections: &[Vec<VertexId>],
    center: VertexId,
) -> Result<BTreeMap<VertexId, Option<(usize, usize)>>, ModelError> {
    let mut adjacency = BTreeMap::<[VertexId; 2], Vec<FaceId>>::new();
    for &id in faces {
        let f = &source.faces[&id];
        if f.vertices.len() != 4 || !f.hole_starts.is_empty() {
            return Err(unsupported(
                "normal-offset band propagation requires quads without holes",
            ));
        }
        for i in 0..4 {
            let mut e = [f.vertices[i], f.vertices[(i + 1) % 4]];
            e.sort();
            adjacency.entry(e).or_default().push(id);
        }
    }
    let mut labels = BTreeMap::new();
    let mut claim = |v, branch, station| {
        let label = (branch, station);
        labels
            .entry(v)
            .and_modify(|old| {
                if *old != Some(label) {
                    *old = None;
                }
            })
            .or_insert(Some(label));
    };
    for (branch, section) in sections.iter().enumerate() {
        for (station, edge) in section.windows(2).enumerate() {
            let mut edge = [edge[0], edge[1]];
            let mut previous = None;
            let mut visited = BTreeSet::new();
            loop {
                claim(edge[0], branch, station);
                claim(edge[1], branch, station + 1);
                let mut key = edge;
                key.sort();
                let next = adjacency
                    .get(&key)
                    .into_iter()
                    .flatten()
                    .copied()
                    .filter(|f| Some(*f) != previous)
                    .collect::<Vec<_>>();
                if next.is_empty() {
                    break;
                }
                if next.len() != 1 {
                    return Err(unsupported(
                        "normal-offset band propagation meets ambiguous edge incidence",
                    ));
                }
                let face = next[0];
                if source.faces[&face].vertices.contains(&center) || !visited.insert(face) {
                    break;
                }
                let q = &source.faces[&face].vertices;
                let i = q.iter().position(|&v| v == edge[0]).unwrap();
                let opposite = if q[(i + 1) % 4] == edge[1] {
                    [q[(i + 3) % 4], q[(i + 2) % 4]]
                } else if q[(i + 3) % 4] == edge[1] {
                    [q[(i + 1) % 4], q[(i + 2) % 4]]
                } else {
                    return Err(invalid("band propagation lost its selected edge"));
                };
                previous = Some(face);
                edge = opposite;
            }
        }
    }
    Ok(labels)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn dimension_guides(
    source: &PolyMesh,
    faces: &[FaceId],
    ids: &[VertexId],
    sections: &[Vec<VertexId>],
    params: &Params,
    normal: [f64; 3],
    points: &mut [[f64; 3]],
    center: VertexId,
) -> Result<(), ModelError> {
    let chart = chart(params, normal)?;
    let frames = frames(source, sections, params, &chart, center)?;
    let labels = correspondence(source, faces, sections, center)?;
    if ids.len() != points.len() {
        return Err(invalid("normal-offset guide correspondence count differs"));
    }
    // Inspect every control before changing any output, including preserved core points.
    let samples = points
        .iter()
        .map(|&p| chart.inverse(p))
        .collect::<Result<Vec<_>, _>>()?;
    for ((&id, point), sample) in ids.iter().zip(points).zip(samples) {
        let Some(Some((branch, station))) = labels.get(&id) else {
            continue;
        };
        let frame = &frames[*branch];
        let dimensions = &params.incoming[*branch];
        let inward = -dot2(sub2(sample.coordinates, frame.midpoint), frame.outward);
        if inward <= 0. {
            continue;
        }
        let blend = (inward / dimensions.blend_length).clamp(0., 1.);
        let blend = blend * blend * (3. - 2. * blend);
        let (coordinates, depth) = transport_delta(
            sample.coordinates,
            sample.signed_depth,
            frame,
            *station,
            blend,
        );
        *point = chart.lookup(coordinates, depth)?.point;
    }
    Ok(())
}

/// Transport only the dimensional edit of the same physical mouth station.
/// Existing longitudinal drift and signed-relief residual remain source-authored.
fn transport_delta(
    coordinates: C,
    depth: f64,
    frame: &Frame,
    station: usize,
    blend: f64,
) -> (C, f64) {
    let source = frame.source[station];
    let target = frame.targets[station];
    (
        std::array::from_fn(|k| {
            coordinates[k] + blend * (target[0] - source.0) * frame.transverse[k]
        }),
        depth + blend * (target[1] - source.1),
    )
}

#[cfg(test)]
pub(super) fn inspect_mouths(
    source: &PolyMesh,
    sections: &[Vec<VertexId>],
    params: &Params,
    normal: [f64; 3],
    center: VertexId,
) -> Result<serde_json::Value, ModelError> {
    let chart = chart(params, normal)?;
    // Inspect every physical station even when one section's later band audit fails.
    let mut inverse_failures = 0usize;
    let inverse_sections=sections.iter().enumerate().map(|(i,ids)|serde_json::json!({"incoming":i,"bands":params.incoming[i].bands,"samples":ids.iter().map(|&v|match chart.inverse(source.vertices[&v].map(f64::from)) {
        Ok(s)=>serde_json::json!({"vertex":v,"baseline":s.baseline,"normal":s.normal,"signed_depth":s.signed_depth,"coordinates":s.coordinates,"reconstruction_residual":s.reconstruction_residual}),
        Err(e)=>{inverse_failures+=1;serde_json::json!({"vertex":v,"error":e.to_string()})}
    }).collect::<Vec<_>>()})).collect::<Vec<_>>();
    let band_result = frames(source, sections, params, &chart, center);
    match band_result {
        Ok(frames) => Ok(
            serde_json::json!({"mapping":"normal_offset","inverse_failures":inverse_failures,"all_inverse_samples":inverse_sections,"band_validation":{"status":"passed"},"sections":frames.iter().enumerate().map(|(i,f)|serde_json::json!({"incoming":i,"bands":params.incoming[i].bands,"samples":sections[i].iter().zip(&f.samples).zip(&f.source).zip(&f.targets).map(|(((&v,s),p),t)|serde_json::json!({"vertex":v,"baseline":s.baseline,"normal":s.normal,"signed_depth":s.signed_depth,"coordinates":s.coordinates,"section_x":p.0,"section_depth":p.1,"target":t,"reconstruction_residual":s.reconstruction_residual})).collect::<Vec<_>>()})).collect::<Vec<_>>()}),
        ),
        Err(e) => Ok(
            serde_json::json!({"mapping":"normal_offset","inverse_failures":inverse_failures,"all_inverse_samples":inverse_sections,"band_validation":{"status":"failed","error":e.to_string()},"sections":[]}),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn station_delta_preserves_longitudinal_drift_and_floor_residual() {
        let mut frame = Frame {
            midpoint: [0., 0.],
            transverse: [1., 0.],
            outward: [0., 1.],
            source: vec![(0.3, -0.5, 0)],
            targets: vec![[0.3, -0.5]],
            samples: vec![],
        };
        let coordinates = [0.42, -2.7];
        let depth = -0.53;
        assert_eq!(
            transport_delta(coordinates, depth, &frame, 0, 1.),
            (coordinates, depth)
        );
        frame.targets[0] = [0.5, -0.6];
        let (moved, h) = transport_delta(coordinates, depth, &frame, 0, 0.5);
        assert!((moved[0] - 0.52).abs() < 1e-14);
        assert_eq!(moved[1], coordinates[1]);
        assert!((h + 0.58).abs() < 1e-14);
        assert!((moved[0] - (frame.source[0].0 + 0.1) - 0.12).abs() < 1e-14);
        assert!((h - (-0.55) - (-0.03)).abs() < 1e-14);
    }

    fn strip_grid() -> (PolyMesh, Vec<FaceId>, [[VertexId; 3]; 3]) {
        let mut mesh = PolyMesh::default();
        let mut rows = [[VertexId(0); 3]; 3];
        for (y, row) in rows.iter_mut().enumerate() {
            for (x, v) in row.iter_mut().enumerate() {
                *v = add_vertex(&mut mesh, [x as f32, y as f32, 0.]).unwrap();
            }
        }
        let mut faces = Vec::new();
        for y in 0..2 {
            for x in 0..2 {
                faces.push(
                    add_face(
                        &mut mesh,
                        vec![
                            rows[y][x],
                            rows[y][x + 1],
                            rows[y + 1][x + 1],
                            rows[y + 1][x],
                        ],
                        vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
                        0,
                    )
                    .unwrap(),
                );
            }
        }
        (mesh, faces, rows)
    }

    #[test]
    fn opposite_quad_strips_preserve_station_orientation() {
        let (mesh, faces, rows) = strip_grid();
        let sentinel = VertexId(u64::MAX);
        let labels = correspondence(&mesh, &faces, &[rows[0].to_vec()], sentinel).unwrap();
        for row in rows {
            for (station, v) in row.into_iter().enumerate() {
                assert_eq!(labels[&v], Some((0, station)));
            }
        }
        let reversed = correspondence(
            &mesh,
            &faces,
            &[rows[0].into_iter().rev().collect()],
            sentinel,
        )
        .unwrap();
        for row in rows {
            for (physical_station, v) in row.into_iter().enumerate() {
                assert_eq!(reversed[&v], Some((0, 2 - physical_station)));
            }
        }
    }

    #[test]
    fn station_propagation_stops_before_center_adjacent_faces() {
        let (mesh, faces, rows) = strip_grid();
        let labels = correspondence(&mesh, &faces, &[rows[0].to_vec()], rows[2][1]).unwrap();
        for row in &rows[..2] {
            for (station, &v) in row.iter().enumerate() {
                assert_eq!(labels[&v], Some((0, station)));
            }
        }
        for v in rows[2] {
            assert!(
                !labels.contains_key(&v),
                "center-adjacent opposite edge must not receive a station"
            );
        }
    }

    #[test]
    fn conflicting_branch_labels_are_unclaimed_instead_of_averaged() {
        let (mesh, faces, rows) = strip_grid();
        let labels = correspondence(
            &mesh,
            &faces,
            &[rows[0].to_vec(), rows[2].to_vec()],
            VertexId(u64::MAX),
        )
        .unwrap();
        for row in rows {
            for v in row {
                assert_eq!(labels[&v], None);
            }
        }
    }

    #[test]
    fn band_routes_reject_nonquads_and_holes_before_propagation() {
        let (mut mesh, faces, rows) = strip_grid();
        let original = mesh.faces[&faces[0]].clone();
        mesh.faces.get_mut(&faces[0]).unwrap().vertices.pop();
        assert!(correspondence(&mesh, &faces, &[rows[0].to_vec()], VertexId(u64::MAX)).is_err());
        mesh.faces.insert(faces[0], original);
        mesh.faces.get_mut(&faces[0]).unwrap().hole_starts.push(2);
        assert!(correspondence(&mesh, &faces, &[rows[0].to_vec()], VertexId(u64::MAX)).is_err());
    }

    #[test]
    fn explicit_band_validation_rejects_mixed_signed_normal_relief() {
        let bands = PhysicalBands {
            spans: [
                [0, 1],
                [1, 2],
                [2, 3],
                [3, 3],
                [3, 5],
                [5, 5],
                [5, 6],
                [6, 7],
                [7, 8],
            ],
        };
        let row = [
            (-1.5, 0.),
            (-1.25, 0.),
            (-1., 0.),
            (-0.6, -0.45),
            (0., -0.45),
            (0.6, -0.45),
            (1., 0.),
            (1.25, 0.),
            (1.5, 0.),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, (x, h))| (x, h, i))
        .collect::<Vec<_>>();
        for sign in [1., -1.] {
            let mut row = row
                .iter()
                .map(|&(x, h, i)| (x, h * sign, i))
                .collect::<Vec<_>>();
            let p = Incoming {
                bands: Some(bands.clone()),
                boundary_start: 0,
                boundary_count: 9,
                width: 2.,
                depth: 0.45 * sign,
                shoulder_radius: 0.1,
                blend_length: 1.,
            };
            assert!(sections::band_targets(&row, &bands, &p, 1e-5).is_ok());
            row[0].1 = sign * 1e-3;
            assert!(
                sections::band_targets(&row, &bands, &p, 1e-5)
                    .unwrap_err()
                    .to_string()
                    .contains("opposes")
            );
        }
    }
}
