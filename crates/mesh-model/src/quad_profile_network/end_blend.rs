use super::*;

/// Inset row fractions are measured from the retained cap boundary toward its
/// center. These are cap-floor rows, not new longitudinal contour stations.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EndBlend<S = f64> {
    pub row_spacing: Vec<S>,
    pub tip_slope: S,
    pub body_slope: S,
    pub pole: S,
}

pub(super) fn validate(p: &EndBlend) -> Result<(), ModelError> {
    if p.row_spacing.len() > 4 {
        return Err(invalid("end blend accepts at most four inset rows"));
    }
    let mut previous = 0.;
    for &fraction in &p.row_spacing {
        if !fraction.is_finite() || fraction > 0.8 || fraction - previous < 0.05 {
            return Err(invalid(
                "end blend row fractions require gaps >=0.05 and a final fraction <=0.8",
            ));
        }
        previous = fraction;
    }
    if !p.pole.is_finite() || !(0.25..=0.75).contains(&p.pole) {
        return Err(invalid("end blend pole must lie in [0.25,0.75]"));
    }
    if !p.tip_slope.is_finite()
        || !p.body_slope.is_finite()
        || !(-3. ..=0.).contains(&p.tip_slope)
        || !(-3. ..=0.).contains(&p.body_slope)
        || p.tip_slope + p.body_slope < -3.
    {
        return Err(invalid(
            "end blend slopes require finite values in [-3,0] with magnitude sum <=3",
        ));
    }
    Ok(())
}

pub(super) struct BlendQuads {
    pub(super) quads: Vec<[VertexId; 4]>,
    pub(super) poles: [VertexId; 2],
}

/// Retains every edge of the ten-vertex boundary. Homothetic inset rings avoid
/// hanging nodes in neighboring collars. The core retains two controlled
/// valence-three poles. Its interface also has one valence-six vertex and four
/// valence-three vertices; only the intermediate annular rows are regular.
#[allow(clippy::too_many_arguments)]
pub(super) fn quads(
    mesh: &mut PolyMesh,
    poly: &[usize],
    local: &[Point],
    vertices: &[VertexId],
    midpoints: &BTreeMap<(usize, usize), VertexId>,
    controls: &EndBlend,
    add: &mut impl FnMut(&mut PolyMesh, &Point) -> Result<VertexId, ModelError>,
) -> Result<BlendQuads, ModelError> {
    validate(controls)?;
    let indices: [usize; 5] = poly
        .try_into()
        .map_err(|_| invalid("end blend requires an unsplit five-corner taper cell"))?;
    let mut points = Vec::with_capacity(10);
    let mut ring = Vec::with_capacity(10);
    for j in 0..5 {
        let a = indices[j];
        let b = indices[(j + 1) % 5];
        points.push(local[a].clone());
        points.push(Point {
            q: mix(local[a].q, local[b].q, 0.5),
            z: (local[a].z + local[b].z) * 0.5,
        });
        ring.push(vertices[a]);
        ring.push(midpoints[&if a < b { (a, b) } else { (b, a) }]);
    }
    let center = Point {
        q: mix(points[0].q, points[5].q, 0.5),
        z: (points[0].z + points[5].z) * 0.5,
    };
    let mut result = Vec::with_capacity(controls.row_spacing.len() * 10 + 6);
    let mut inner_points = points.clone();
    for &fraction in &controls.row_spacing {
        inner_points = points
            .iter()
            .map(|p| Point {
                q: mix(p.q, center.q, fraction),
                z: p.z + (center.z - p.z) * fraction,
            })
            .collect();
        let next = inner_points
            .iter()
            .map(|p| add(mesh, p))
            .collect::<Result<Vec<_>, _>>()?;
        for j in 0..10 {
            result.push([ring[j], ring[(j + 1) % 10], next[(j + 1) % 10], next[j]]);
        }
        ring = next;
    }
    let left = Point {
        q: mix(inner_points[0].q, inner_points[4].q, controls.pole),
        z: inner_points[0].z + (inner_points[4].z - inner_points[0].z) * controls.pole,
    };
    let right = Point {
        q: mix(inner_points[0].q, inner_points[6].q, controls.pole),
        z: inner_points[0].z + (inner_points[6].z - inner_points[0].z) * controls.pole,
    };
    let l = add(mesh, &left)?;
    let r = add(mesh, &right)?;
    result.extend([
        [l, ring[0], ring[1], ring[2]],
        [l, ring[2], ring[3], ring[4]],
        [l, ring[4], ring[5], ring[0]],
        [r, ring[0], ring[5], ring[6]],
        [r, ring[6], ring[7], ring[8]],
        [r, ring[8], ring[9], ring[0]],
    ]);
    Ok(BlendQuads {
        quads: result,
        poles: [l, r],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn controls() -> EndBlend {
        EndBlend {
            row_spacing: vec![0.25, 0.5],
            tip_slope: 0.,
            body_slope: 0.,
            pole: 0.375,
        }
    }

    #[test]
    fn rejects_unbounded_rows_slopes_and_poles() {
        let p = controls();
        validate(&p).unwrap();
        for spacing in [
            vec![0.],
            vec![0.25, 0.2],
            vec![0.25, 0.26],
            vec![0.81],
            vec![f64::NAN],
            vec![0.1, 0.2, 0.3, 0.4, 0.5],
        ] {
            assert!(
                validate(&EndBlend {
                    row_spacing: spacing,
                    ..p.clone()
                })
                .is_err()
            );
        }
        for slope in [0.1, -3.1, f64::NAN, f64::INFINITY] {
            assert!(
                validate(&EndBlend {
                    tip_slope: slope,
                    ..p.clone()
                })
                .is_err()
            );
        }
        assert!(
            validate(&EndBlend {
                tip_slope: -2.,
                body_slope: -2.,
                ..p.clone()
            })
            .is_err()
        );
        for pole in [0.2, 0.8, f64::NAN] {
            assert!(validate(&EndBlend { pole, ..p.clone() }).is_err());
        }
        validate(&EndBlend {
            tip_slope: -1.,
            body_slope: -1.,
            ..p
        })
        .unwrap();
    }

    #[test]
    fn inset_rows_retain_boundary_and_audit_inner_core_valences() {
        for depth in [-0.25, 0.25] {
            let local = vec![
                Point {
                    q: [0., 0.],
                    z: depth,
                },
                Point {
                    q: [0., 0.25],
                    z: depth,
                },
                Point {
                    q: [-0.25, 0.25],
                    z: 0.,
                },
                Point {
                    q: [-0.25, -0.25],
                    z: 0.,
                },
                Point {
                    q: [0., -0.25],
                    z: depth,
                },
            ];
            let mut mesh = PolyMesh::default();
            let mut add = |m: &mut PolyMesh, p: &Point| {
                add_vertex(m, [p.q[0] as f32, p.q[1] as f32, p.z as f32])
            };
            let vertices = local
                .iter()
                .map(|p| add(&mut mesh, p).unwrap())
                .collect::<Vec<_>>();
            let mut mids = BTreeMap::new();
            let mut boundary = Vec::new();
            for j in 0..5 {
                let k = (j + 1) % 5;
                let id = add(
                    &mut mesh,
                    &Point {
                        q: mix(local[j].q, local[k].q, 0.5),
                        z: (local[j].z + local[k].z) * 0.5,
                    },
                )
                .unwrap();
                mids.insert(if j < k { (j, k) } else { (k, j) }, id);
                boundary.extend([vertices[j], id]);
            }
            let p = controls();
            let result = quads(
                &mut mesh,
                &[0, 1, 2, 3, 4],
                &local,
                &vertices,
                &mids,
                &p,
                &mut add,
            )
            .unwrap();
            assert_eq!(result.quads.len(), 26);
            let mut uses = BTreeMap::<(VertexId, VertexId), usize>::new();
            let mut neighbors = BTreeMap::<VertexId, BTreeSet<VertexId>>::new();
            for quad in &result.quads {
                for j in 0..4 {
                    let a = quad[j];
                    let b = quad[(j + 1) % 4];
                    *uses.entry(if a < b { (a, b) } else { (b, a) }).or_default() += 1;
                    neighbors.entry(a).or_default().insert(b);
                    neighbors.entry(b).or_default().insert(a);
                }
            }
            for j in 0..10 {
                let a = boundary[j];
                let b = boundary[(j + 1) % 10];
                assert_eq!(uses[&if a < b { (a, b) } else { (b, a) }], 1);
            }
            assert_eq!(uses.values().filter(|n| **n == 1).count(), 10);
            let inner_ring = (0..10).map(|j| result.quads[10 + j][3]).collect::<Vec<_>>();
            for (vertex, adjacent) in neighbors {
                if !boundary.contains(&vertex) {
                    let expected = if result.poles.contains(&vertex) {
                        3
                    } else if vertex == inner_ring[0] {
                        6
                    } else if [1, 3, 7, 9].iter().any(|j| vertex == inner_ring[*j]) {
                        3
                    } else {
                        4
                    };
                    assert_eq!(adjacent.len(), expected);
                }
            }
            // Every ring uses the exact authored homothetic fraction rather
            // than recursively shrinking the preceding ring.
            let center = [-0.125, 0.];
            for (row, fraction) in p.row_spacing.iter().enumerate() {
                for (j, vertex) in boundary.iter().enumerate() {
                    let outer = mesh.vertices[vertex];
                    let inner = mesh.vertices[&result.quads[row * 10 + j][3]];
                    for k in 0..2 {
                        let expected =
                            f64::from(outer[k]) + (center[k] - f64::from(outer[k])) * fraction;
                        assert!((f64::from(inner[k]) - expected).abs() < 1e-7);
                    }
                    assert!(f64::from(inner[2]) * depth >= 0.);
                }
            }
            // Original full-depth side and zero-depth tips are untouched.
            assert_eq!(mesh.vertices[&vertices[0]][2], depth as f32);
            assert_eq!(mesh.vertices[&vertices[2]][2], 0.);
            assert_eq!(mesh.vertices[&vertices[3]][2], 0.);
        }
    }
}
