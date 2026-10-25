//! Guided radial quad rows for a star-shaped authored border interior.
use super::*;

/// The incoming contour runs clockwise and alternates coarse corners/midpoints.
/// Guide station zero is ring[0]; following stations use the reversed, positive
/// coarse contour. Dimensional values stay in f64 until the shared placement API.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn quads(
    mesh: &mut PolyMesh,
    ring: &[VertexId],
    positions: &BTreeMap<VertexId, [f64; 3]>,
    fill: &InteriorFill,
    project: &impl Fn([f64; 3]) -> [f64; 2],
    add: &mut impl FnMut(&mut PolyMesh, &Point) -> Result<VertexId, ModelError>,
) -> Result<(Vec<[VertexId; 4]>, Vec<VertexId>, VertexId), ModelError> {
    if ring.len() < 6 || !ring.len().is_multiple_of(2) || !(1..=8).contains(&fill.rows) {
        return Err(unsupported(
            "structured interior requires an alternating even boundary and 1..8 rows",
        ));
    }
    let n = ring.len() / 2;
    if n > 64 {
        return Err(unsupported(
            "structured interior supports at most 64 coarse stations",
        ));
    }
    let coarse = (0..n)
        .map(|i| ring[(ring.len() - 2 * i) % ring.len()])
        .collect::<Vec<_>>();
    let outer = coarse
        .iter()
        .map(|id| [positions[id][0], positions[id][1]])
        .collect::<Vec<_>>();
    let pole = project(fill.pole);
    if !pole.iter().all(|x| x.is_finite()) {
        return Err(invalid(
            "structured interior pole projection must be finite",
        ));
    }
    let span2 = outer
        .iter()
        .flat_map(|a| {
            outer.iter().map(move |b| {
                let d = sub(*a, *b);
                d[0] * d[0] + d[1] * d[1]
            })
        })
        .fold(0., f64::max);
    let epsilon = span2 * 1e-12;
    // A hard pole must lie in the strict kernel of the entire coarse contour.
    // This bounds the supported concavity and makes the terminal fan explicit.
    if span2 <= 0. || !(0..n).all(|i| area(outer[i], outer[(i + 1) % n], pole) > epsilon) {
        return Err(unsupported(
            "structured interior pole must lie strictly inside the border kernel",
        ));
    }
    let mut controls = outer.iter().map(|q| mix(*q, pole, 0.5)).collect::<Vec<_>>();
    let mut seen = BTreeSet::new();
    for g in &fill.guides {
        let index = g.boundary_station as usize;
        if index >= n || !seen.insert(index) {
            return Err(invalid(
                "structured interior guides require distinct in-range positive boundary stations",
            ));
        }
        let q = project(g.control);
        if !q.iter().all(|x| x.is_finite()) {
            return Err(invalid(
                "structured interior guide projection must be finite",
            ));
        }
        controls[index] = q;
    }
    let mut chart = positions
        .iter()
        .map(|(id, q)| (*id, [q[0], q[1]]))
        .collect::<BTreeMap<_, _>>();
    let mut previous = Vec::with_capacity(ring.len());
    for i in 0..n {
        previous.push(coarse[i]);
        // Reverse each incoming corner-midpoint-corner span consistently.
        previous.push(ring[(ring.len() - (2 * i + 1)) % ring.len()]);
    }
    let mut cells = Vec::new();
    let mut samples = Vec::new();
    for row in 1..=fill.rows {
        let t = f64::from(row) / (2. * f64::from(fill.rows + 1));
        let points = outer
            .iter()
            .zip(&controls)
            .map(|(a, b)| {
                std::array::from_fn(|k| {
                    (1. - t) * (1. - t) * a[k] + 2. * t * (1. - t) * b[k] + t * t * pole[k]
                })
            })
            .collect::<Vec<[f64; 2]>>();
        let mut next = Vec::with_capacity(ring.len());
        for i in 0..n {
            for q in [points[i], mix(points[i], points[(i + 1) % n], 0.5)] {
                let id = add(mesh, &Point { q, z: 0. })?;
                chart.insert(id, q);
                samples.push(id);
                next.push(id);
            }
        }
        for i in 0..previous.len() {
            let j = (i + 1) % previous.len();
            cells.push([previous[i], previous[j], next[j], next[i]]);
        }
        previous = next;
    }
    let center = add(mesh, &Point { q: pole, z: 0. })?;
    chart.insert(center, pole);
    for i in 0..n {
        cells.push([
            previous[2 * i],
            previous[2 * i + 1],
            center,
            previous[(2 * i + previous.len() - 1) % previous.len()],
        ]);
    }
    // Positive triangles on this disk topology prohibit folded or crossing
    // sampled rows. Concave planar quads may use either represented diagonal.
    for cell in &cells {
        let q = cell.map(|v| chart[&v]);
        let valid = [[0, 1, 2, 3], [1, 2, 3, 0]].iter().any(|[a, b, c, d]| {
            area(q[*a], q[*b], q[*c]) > epsilon && area(q[*a], q[*c], q[*d]) > epsilon
        });
        if !valid {
            return Err(unsupported(
                "structured interior guides produce a collapsed or reversing quad row",
            ));
        }
    }
    Ok((cells, samples, center))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (PolyMesh, Vec<VertexId>, BTreeMap<VertexId, [f64; 3]>) {
        let corners = [[-3., -2.], [3., -2.], [3., 2.], [0., 1.], [-3., 2.]];
        let mut mesh = PolyMesh::default();
        let mut positions = BTreeMap::new();
        let mut positive = Vec::new();
        for i in 0..corners.len() {
            for q in [
                corners[i],
                mix(corners[i], corners[(i + 1) % corners.len()], 0.5),
            ] {
                let id = add_vertex(&mut mesh, [q[0] as f32, q[1] as f32, 0.]).unwrap();
                positions.insert(id, [q[0], q[1], 0.]);
                positive.push(id);
            }
        }
        let ring = (0..positive.len())
            .map(|i| positive[(positive.len() - i) % positive.len()])
            .collect();
        (mesh, ring, positions)
    }

    #[test]
    fn concave_guided_rows_share_boundary_edges_and_preserve_hard_pole() {
        let (mut mesh, ring, positions) = fixture();
        let fill = InteriorFill {
            rows: 2,
            pole: [0.125, 0.125, 13.],
            guides: vec![InteriorGuide {
                boundary_station: 0,
                control: [-1.6, -0.8, -17.],
            }],
        };
        let mut generated = BTreeMap::new();
        let mut add = |m: &mut PolyMesh, p: &Point| {
            let id = add_vertex(m, [p.q[0] as f32, p.q[1] as f32, p.z as f32])?;
            generated.insert(id, [p.q[0], p.q[1], p.z]);
            Ok(id)
        };
        let (cells, samples, pole) = quads(
            &mut mesh,
            &ring,
            &positions,
            &fill,
            &|p| [p[0], p[1]],
            &mut add,
        )
        .unwrap();
        assert_eq!(cells.len(), 25);
        assert_eq!(samples.len(), 20);
        assert_eq!(generated[&pole], [0.125, 0.125, 0.]);
        let t = 1. / 6.;
        let expected = (1. - t) * (1. - t) * -3. + 2. * t * (1. - t) * -1.6 + t * t * 0.125;
        assert_eq!(generated[&samples[0]][0], expected);
        let mut uses = BTreeMap::<[VertexId; 2], Vec<(VertexId, VertexId)>>::new();
        for q in &cells {
            for i in 0..4 {
                let (a, b) = (q[i], q[(i + 1) % 4]);
                uses.entry(key([a, b])).or_default().push((a, b));
            }
        }
        assert_eq!(uses.values().filter(|u| u.len() == 1).count(), ring.len());
        assert!(
            uses.values()
                .all(|u| u.len() == 1 || u.len() == 2 && u[0] == (u[1].1, u[1].0))
        );
        for i in 0..ring.len() {
            assert_eq!(uses[&key([ring[i], ring[(i + 1) % ring.len()]])].len(), 1);
        }
    }

    #[test]
    fn invalid_poles_guides_and_folded_rows_reject() {
        for case in 0..4 {
            let (mut mesh, ring, positions) = fixture();
            let mut fill = InteriorFill {
                rows: 2,
                pole: [0., 0., 0.],
                guides: vec![],
            };
            match case {
                0 => fill.pole = [0., 3., 0.],
                1 => fill.guides.push(InteriorGuide {
                    boundary_station: 5,
                    control: [0., 0., 0.],
                }),
                2 => {
                    fill.guides = vec![
                        InteriorGuide {
                            boundary_station: 0,
                            control: [0., 0., 0.]
                        };
                        2
                    ]
                }
                _ => fill.guides.push(InteriorGuide {
                    boundary_station: 0,
                    control: [20., 20., 0.],
                }),
            }
            let mut add = |m: &mut PolyMesh, p: &Point| {
                add_vertex(m, [p.q[0] as f32, p.q[1] as f32, p.z as f32])
            };
            assert!(
                quads(
                    &mut mesh,
                    &ring,
                    &positions,
                    &fill,
                    &|p| [p[0], p[1]],
                    &mut add
                )
                .is_err(),
                "case {case}"
            );
        }
    }
}
