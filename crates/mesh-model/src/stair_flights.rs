//! Joined, bounded two-flight stairs. Planning uses an exact rectangular heightfield.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StairTurn {
    LeftQuarter,
    RightQuarter,
    LeftHalf,
    RightHalf,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StairFlightsParams {
    pub origin: [f64; 2],
    pub direction: [f64; 2],
    pub start_elevation: f64,
    pub end_elevation: f64,
    pub width: f64,
    pub flight_riser_counts: [u32; 2],
    pub tread_depth: f64,
    pub bottom_elevation: f64,
    pub start_landing: f64,
    pub end_landing: f64,
    pub turn: StairTurn,
    pub material: u32,
}

pub(crate) fn plan(source: &PolyMesh, p: &StairFlightsParams) -> Result<OperationPlan, ModelError> {
    let values = [
        p.origin[0],
        p.origin[1],
        p.direction[0],
        p.direction[1],
        p.start_elevation,
        p.end_elevation,
        p.width,
        p.tread_depth,
        p.bottom_elevation,
        p.start_landing,
        p.end_landing,
    ];
    if values.iter().any(|v| !v.is_finite())
        || p.flight_riser_counts.iter().any(|n| !(1..=32).contains(n))
        || p.width <= 0.
        || p.tread_depth <= 0.
        || p.start_landing <= 0.
        || p.end_landing <= 0.
        || p.end_elevation <= p.start_elevation
        || p.bottom_elevation >= p.start_elevation
    {
        return Err(invalid(
            "stair flights require finite ascending elevations, 1..32 risers per flight, positive dimensions and bottom below start",
        ));
    }
    let length = p.direction[0].hypot(p.direction[1]);
    if length <= 0. || !length.is_finite() {
        return Err(invalid("stair flights direction must be nonzero"));
    }
    let d = p.direction.map(|v| v / length);
    let reflected = matches!(p.turn, StairTurn::RightQuarter | StairTurn::RightHalf);
    let half = matches!(p.turn, StairTurn::LeftHalf | StairTurn::RightHalf);
    let sign = if reflected { -1. } else { 1. };
    let normal = [-d[1] * sign, d[0] * sign];
    let [n1, n2] = p.flight_riser_counts.map(|n| n as usize);
    let total = n1 + n2;
    let mut heights = vec![p.bottom_elevation, p.start_elevation];
    for i in 1..=total {
        heights.push(if i == total {
            p.end_elevation
        } else {
            p.start_elevation + (p.end_elevation - p.start_elevation) * i as f64 / total as f64
        });
    }
    // Rectangles store bounds, height-index, semantic top role.
    let mut rectangles = vec![(0., p.start_landing, 0., p.width, 1usize, "landings")];
    for i in 0..n1 {
        rectangles.push((
            p.start_landing + i as f64 * p.tread_depth,
            p.start_landing + (i + 1) as f64 * p.tread_depth,
            0.,
            p.width,
            i + 2,
            "treads",
        ));
    }
    let run = p.start_landing + n1 as f64 * p.tread_depth;
    rectangles.push((
        run,
        run + p.width,
        0.,
        if half { 2. * p.width } else { p.width },
        n1 + 1,
        "landings",
    ));
    for i in 0..n2 {
        let a = i as f64 * p.tread_depth;
        let b = (i + 1) as f64 * p.tread_depth;
        rectangles.push(if half {
            (
                p.start_landing + (n1 as i64 - i as i64 - 1) as f64 * p.tread_depth,
                p.start_landing + (n1 as i64 - i as i64) as f64 * p.tread_depth,
                p.width,
                2. * p.width,
                n1 + i + 2,
                "treads",
            )
        } else {
            (
                run,
                run + p.width,
                p.width + a,
                p.width + b,
                n1 + i + 2,
                "treads",
            )
        });
    }
    let run2 = n2 as f64 * p.tread_depth;
    rectangles.push(if half {
        (
            p.start_landing + (n1 as i64 - n2 as i64) as f64 * p.tread_depth - p.end_landing,
            p.start_landing + (n1 as i64 - n2 as i64) as f64 * p.tread_depth,
            p.width,
            2. * p.width,
            total + 1,
            "landings",
        )
    } else {
        (
            run,
            run + p.width,
            p.width + run2,
            p.width + run2 + p.end_landing,
            total + 1,
            "landings",
        )
    });
    if heights
        .windows(2)
        .any(|h| !h[1].is_finite() || h[1] <= h[0])
        || rectangles.iter().any(|&(a, b, c, e, _, _)| {
            ![a, b, c, e].iter().all(|v| v.is_finite()) || a >= b || c >= e
        })
    {
        return Err(unsupported(
            "stair flights derived controls collapse or overflow",
        ));
    }
    let mut xs = Vec::new();
    let mut ys = Vec::new();
    for &(a, b, c, e, _, _) in &rectangles {
        xs.extend([a, b]);
        ys.extend([c, e]);
    }
    xs.sort_by(f64::total_cmp);
    xs.dedup();
    ys.sort_by(f64::total_cmp);
    ys.dedup();
    let nx = xs.len() - 1;
    let ny = ys.len() - 1;
    let mut cells = vec![None; nx * ny];
    for y in 0..ny {
        for x in 0..nx {
            for &(a, b, c, e, h, r) in &rectangles {
                if xs[x] >= a && xs[x + 1] <= b && ys[y] >= c && ys[y + 1] <= e {
                    if cells[y * nx + x].is_some() {
                        return Err(invalid("stair flight footprints overlap"));
                    }
                    cells[y * nx + x] = Some((h, r));
                }
            }
        }
    }
    let mut mesh = source.clone();
    let mut roles: BTreeMap<String, Vec<FaceId>> =
        ["faces", "treads", "risers", "landings", "sides", "bottom"]
            .into_iter()
            .map(|r| (r.into(), Vec::new()))
            .collect();
    let mut vertices = BTreeMap::<(usize, usize, usize), VertexId>::new();
    let mut represented = BTreeMap::<[u32; 3], (usize, usize, usize)>::new();
    let mut face = |corners: Vec<(usize, usize, usize)>, role: &str| -> Result<(), ModelError> {
        let mut ids = Vec::new();
        let mut uv = Vec::new();
        let horizontal = corners.iter().all(|k| k.2 == corners[0].2);
        let constant_x = corners.iter().all(|k| k.0 == corners[0].0);
        for k in corners {
            let id = if let Some(id) = vertices.get(&k) {
                *id
            } else {
                let q = [
                    p.origin[0] + d[0] * xs[k.0] + normal[0] * ys[k.1],
                    p.origin[1] + d[1] * xs[k.0] + normal[1] * ys[k.1],
                    heights[k.2],
                ]
                .map(|v| v as f32);
                if q.iter().any(|v| !v.is_finite())
                    || represented.insert(q.map(f32::to_bits), k).is_some()
                {
                    return Err(unsupported(
                        "stair flights controls collapse at represented boundary",
                    ));
                }
                let id = add_vertex(&mut mesh, q)?;
                vertices.insert(k, id);
                id
            };
            ids.push(id);
            uv.push(if horizontal {
                [xs[k.0] as f32, ys[k.1] as f32]
            } else if constant_x {
                [ys[k.1] as f32, (heights[k.2] - p.bottom_elevation) as f32]
            } else {
                [xs[k.0] as f32, (heights[k.2] - p.bottom_elevation) as f32]
            });
        }
        if reflected {
            ids.reverse();
            uv.reverse();
        }
        let id = add_face(&mut mesh, ids, uv, p.material)?;
        roles.get_mut(role).unwrap().push(id);
        roles.get_mut("faces").unwrap().push(id);
        Ok(())
    };
    for y in 0..ny {
        for x in 0..nx {
            let Some((h, r)) = cells[y * nx + x] else {
                continue;
            };
            face(
                vec![(x, y, h), (x + 1, y, h), (x + 1, y + 1, h), (x, y + 1, h)],
                r,
            )?;
            face(
                vec![(x, y + 1, 0), (x + 1, y + 1, 0), (x + 1, y, 0), (x, y, 0)],
                "bottom",
            )?;
            // Every vertical boundary uses the same global elevation bands. This
            // avoids T-junctions along neighboring side panels and at step corners.
            let edges = [
                (
                    (x, y),
                    (x + 1, y),
                    if y > 0 { cells[(y - 1) * nx + x] } else { None },
                ),
                (
                    (x + 1, y),
                    (x + 1, y + 1),
                    if x + 1 < nx {
                        cells[y * nx + x + 1]
                    } else {
                        None
                    },
                ),
                (
                    (x + 1, y + 1),
                    (x, y + 1),
                    if y + 1 < ny {
                        cells[(y + 1) * nx + x]
                    } else {
                        None
                    },
                ),
                (
                    (x, y + 1),
                    (x, y),
                    if x > 0 { cells[y * nx + x - 1] } else { None },
                ),
            ];
            for (a, b, neighbor) in edges {
                let low = neighbor.map_or(0, |v| v.0);
                if low >= h {
                    continue;
                }
                for z in low..h {
                    face(
                        vec![
                            (a.0, a.1, z),
                            (b.0, b.1, z),
                            (b.0, b.1, z + 1),
                            (a.0, a.1, z + 1),
                        ],
                        if neighbor.is_some() && !(half && a.1 == b.1 && ys[a.1] == p.width) {
                            "risers"
                        } else {
                            "sides"
                        },
                    )?;
                }
            }
        }
    }
    rebuild_edges(&mut mesh)?;
    detail_plan::finish(source, mesh, roles, BTreeMap::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn params(turn: StairTurn) -> StairFlightsParams {
        StairFlightsParams {
            origin: [0., 0.],
            direction: [1., 0.],
            start_elevation: 1.,
            end_elevation: 4.,
            width: 2.,
            flight_riser_counts: [3, 3],
            tread_depth: 0.5,
            bottom_elevation: 0.,
            start_landing: 1.,
            end_landing: 1.,
            turn,
            material: 7,
        }
    }
    fn audit(p: &StairFlightsParams) {
        let out = plan(&PolyMesh::default(), p).unwrap();
        let m = &out.topology;
        let mut volume = 0.;
        let mut edges = BTreeMap::<[VertexId; 2], Vec<[VertexId; 2]>>::new();
        for f in m.faces.values() {
            assert!(f.vertices.len() <= 4);
            assert_eq!(f.material, p.material);
            let a = m.vertices[&f.vertices[0]].map(f64::from);
            for i in 1..f.vertices.len() - 1 {
                volume += dot(
                    a,
                    cross(
                        m.vertices[&f.vertices[i]].map(f64::from),
                        m.vertices[&f.vertices[i + 1]].map(f64::from),
                    ),
                ) / 6.;
            }
            for i in 0..f.vertices.len() {
                let e = [f.vertices[i], f.vertices[(i + 1) % f.vertices.len()]];
                edges.entry(key(e)).or_default().push(e);
            }
        }
        assert!(
            edges
                .values()
                .all(|e| e.len() == 2 && e[0] == [e[1][1], e[1][0]])
        );
        let count = p.flight_riser_counts.iter().sum::<u32>();
        let rise = (p.end_elevation - p.start_elevation) / count as f64;
        let mut expected = p.width
            * (p.start_landing * (p.start_elevation - p.bottom_elevation)
                + p.end_landing * (p.end_elevation - p.bottom_elevation));
        for i in 1..=count {
            expected += p.width
                * p.tread_depth
                * (p.start_elevation + rise * i as f64 - p.bottom_elevation);
        }
        let landing_width = if matches!(p.turn, StairTurn::LeftHalf | StairTurn::RightHalf) {
            2.
        } else {
            1.
        };
        expected += landing_width
            * p.width
            * p.width
            * (p.start_elevation + rise * p.flight_riser_counts[0] as f64 - p.bottom_elevation);
        assert!(
            (volume - expected).abs() < 1e-7,
            "volume {volume}, expected {expected}"
        );
        assert_eq!(
            m.vertices
                .values()
                .map(|q| q[2])
                .fold(f32::NEG_INFINITY, f32::max),
            p.end_elevation as f32
        );
        for r in ["faces", "treads", "risers", "landings", "sides", "bottom"] {
            assert!(!out.output_roles[r].is_empty());
        }
    }
    #[test]
    fn joined_l_and_u_stairs_have_analytic_volume_and_closed_winding() {
        for turn in [
            StairTurn::LeftQuarter,
            StairTurn::RightQuarter,
            StairTurn::LeftHalf,
            StairTurn::RightHalf,
        ] {
            audit(&params(turn));
        }
    }
    #[test]
    fn footprint_bounds_and_source_preservation() {
        for (turn, ymax) in [(StairTurn::LeftQuarter, 4.5), (StairTurn::LeftHalf, 4.)] {
            let p = params(turn);
            let first = plan(&PolyMesh::default(), &p).unwrap();
            let m = &first.topology;
            for (axis, lo, hi) in [(0, 0., 4.5), (1, 0., ymax), (2, 0., 4.)] {
                assert_eq!(
                    m.vertices
                        .values()
                        .map(|v| v[axis])
                        .fold(f32::INFINITY, f32::min),
                    lo
                );
                assert_eq!(
                    m.vertices
                        .values()
                        .map(|v| v[axis])
                        .fold(f32::NEG_INFINITY, f32::max),
                    hi
                );
            }
            let mut second_params = p.clone();
            second_params.origin = [20., 20.];
            let second = plan(m, &second_params).unwrap();
            for (id, v) in &m.vertices {
                assert_eq!(second.topology.vertices[id], *v);
            }
            for (id, f) in &m.faces {
                assert_eq!(second.topology.faces[id], *f);
            }
        }
    }
    #[test]
    fn changed_floor_dimensions_counts_and_maximum() {
        let mut p = params(StairTurn::LeftHalf);
        p.flight_riser_counts = [2, 4];
        p.end_elevation = 7.;
        p.width = 1.5;
        p.tread_depth = 0.25;
        p.start_landing = 0.5;
        p.end_landing = 0.75;
        audit(&p);
        p.flight_riser_counts = [32, 32];
        p.end_elevation = 33.;
        audit(&p);
    }
    #[test]
    fn decimal_return_stations_and_rotated_direction() {
        let mut p = params(StairTurn::LeftHalf);
        p.flight_riser_counts = [6, 6];
        p.tread_depth = 0.3;
        assert!(plan(&PolyMesh::default(), &p).is_ok());
        p.direction = [3., 4.];
        assert!(plan(&PolyMesh::default(), &p).is_ok());
    }
    #[test]
    fn rejects_invalid_and_represented_collapsed_controls() {
        for i in 0..7 {
            let mut p = params(StairTurn::LeftQuarter);
            match i {
                0 => p.flight_riser_counts[0] = 0,
                1 => p.flight_riser_counts[1] = 33,
                2 => p.width = 0.,
                3 => p.direction = [0., 0.],
                4 => p.bottom_elevation = p.start_elevation,
                5 => p.end_elevation = p.start_elevation + 1e-12,
                _ => p.origin = [1e15, 1e15],
            };
            assert!(plan(&PolyMesh::default(), &p).is_err());
        }
    }
}
