//! Bounded generated 5-by-4 support-row removal with solved endpoint placement.
use super::*;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub boundary_anchor: [f32; 3],
    pub anchor_tolerance: f32,
    pub row: Vec<[f32; 3]>,
    pub iterations: u32,
    pub tolerance: f32,
    pub max_distance: f32,
}
pub const QUADS: [[u32; 4]; 18] = [
    [17, 18, 22, 16],
    [25, 26, 10, 11],
    [26, 23, 27, 10],
    [27, 8, 9, 10],
    [4, 5, 6, 21],
    [24, 22, 12, 13],
    [15, 24, 13, 14],
    [16, 22, 24, 15],
    [3, 4, 21, 20],
    [22, 25, 11, 12],
    [18, 19, 25, 22],
    [23, 7, 8, 27],
    [0, 1, 18, 17],
    [1, 2, 19, 18],
    [20, 21, 23, 26],
    [21, 6, 7, 23],
    [2, 3, 20, 19],
    [19, 20, 26, 25],
];
pub fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    if faces.len() != 20
        || params.row.len() != 4
        || faces.iter().collect::<BTreeSet<_>>().len() != faces.len()
        || !params.max_distance.is_finite()
        || params.max_distance <= 0.
        || params.max_distance > 1e6
        || !(1..=4096).contains(&params.iterations)
        || !params.tolerance.is_finite()
        || params.tolerance <= 0.
        || params.tolerance > 1.
        || !params.anchor_tolerance.is_finite()
        || params.anchor_tolerance <= 0.
        || params
            .boundary_anchor
            .iter()
            .chain(params.row.iter().flatten())
            .any(|x| !x.is_finite())
    {
        return Err(invalid(
            "solved partial strip requires twenty faces, four row anchors, iterations 1..4096 and tolerance (0,1]",
        ));
    }
    if source.edges.len() > 32768 {
        return Err(unsupported(
            "solved partial strip source exceeds 32768 edges",
        ));
    }
    boundary_extrude::source_budget(source)?;
    let original = faces
        .iter()
        .map(|id| {
            source
                .faces
                .get(id)
                .map(|f| f.vertices.clone())
                .ok_or_else(|| invalid("missing solved partial strip face"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let (mut boundary, _) = quad_junction::disk(&original, None)?;
    if boundary.len() != 18 || original.iter().any(|q| q.len() != 4) {
        return Err(unsupported(
            "solved partial strip requires a five by four quad grid",
        ));
    }
    let anchors = boundary
        .iter()
        .enumerate()
        .filter(|(_, v)| {
            let d = sub(source.vertices[v], params.boundary_anchor);
            dot(d, d) <= f64::from(params.anchor_tolerance).powi(2)
        })
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    if anchors.len() != 1 {
        return Err(invalid(
            "solved partial strip anchor must uniquely match boundary",
        ));
    }
    boundary.rotate_left(anchors[0]);
    // Reconstruct the 6-by-5 vertex lattice by propagating oriented source quads
    // from its anchored bottom and left boundary. This rejects unrelated disks.
    let index = |x: usize, y: usize| -> usize {
        if y == 0 {
            x
        } else if x == 5 {
            5 + y
        } else if y == 4 {
            14 - x
        } else if x == 0 {
            18 - y
        } else {
            18 + (y - 1) * 4 + x - 1
        }
    };
    let mut lattice = vec![None; 30];
    for y in 0..5 {
        for x in 0..6 {
            if x == 0 || x == 5 || y == 0 || y == 4 {
                lattice[y * 6 + x] = Some(boundary[index(x, y)]);
            }
        }
    }
    let mut used = BTreeSet::new();
    for y in 0..4 {
        for x in 0..5 {
            let a = lattice[y * 6 + x].unwrap();
            let b = lattice[y * 6 + x + 1].unwrap();
            let found = original
                .iter()
                .enumerate()
                .filter_map(|(n, q)| {
                    (0..4)
                        .find(|&i| q[i] == a && q[(i + 1) % 4] == b)
                        .map(|i| (n, q[(i + 3) % 4], q[(i + 2) % 4]))
                })
                .collect::<Vec<_>>();
            if found.len() != 1 || !used.insert(found[0].0) {
                return Err(unsupported(
                    "solved partial strip source does not match five by four lattice",
                ));
            }
            for (slot, v) in [(y * 6 + x + 6, found[0].1), (y * 6 + x + 7, found[0].2)] {
                if lattice[slot].is_some_and(|old| old != v) {
                    return Err(unsupported("solved partial strip source lattice mismatch"));
                }
                lattice[slot] = Some(v);
            }
        }
    }
    for (i, p) in params.row.iter().enumerate() {
        let d = sub(source.vertices[&lattice[13 + i].unwrap()], *p);
        if dot(d, d) > f64::from(params.anchor_tolerance).powi(2) {
            return Err(invalid(
                "solved partial strip row must match oriented middle grid row",
            ));
        }
    }
    let mut points = boundary
        .iter()
        .map(|v| source.vertices[v].map(f64::from))
        .collect::<Vec<_>>();
    let scale = (0..18)
        .map(|i| {
            (0..3)
                .map(|k| (points[i][k] - points[(i + 1) % 18][k]).powi(2))
                .sum::<f64>()
                .sqrt()
        })
        .fold(f64::INFINITY, f64::min);
    if !scale.is_finite() || scale <= 0. {
        return Err(invalid("invalid solved partial strip scale"));
    }
    for point in &points {
        boundary_extrude::represented(*point, scale)?;
    }
    let center = std::array::from_fn(|k| points.iter().map(|p| p[k]).sum::<f64>() / 18.);
    points.extend(std::iter::repeat_n(center, 10));
    let fixed = [(19, 8), (20, 9), (25, 20), (26, 21)];
    for (i, v) in fixed {
        points[i] = source.vertices[&lattice[v].unwrap()].map(f64::from);
        boundary_extrude::represented(points[i], scale)?;
    }
    let mut neighbors = vec![BTreeSet::new(); 28];
    for q in QUADS {
        for k in 0..4 {
            let a = q[k] as usize;
            let b = q[(k + 1) % 4] as usize;
            neighbors[a].insert(b);
            neighbors[b].insert(a);
        }
    }
    let free = [18, 21, 22, 23, 24, 27];
    let update = |points: &[[f64; 3]]| {
        free.map(|i| {
            std::array::from_fn(|k| {
                neighbors[i].iter().map(|&j| points[j][k]).sum::<f64>() / neighbors[i].len() as f64
            })
        })
    };
    for _ in 0..params.iterations {
        let next = update(&points);
        for (i, p) in free.iter().zip(next) {
            points[*i] = p;
        }
    }
    let interior = points[18..]
        .iter()
        .map(|p| boundary_extrude::represented(*p, scale))
        .collect::<Result<Vec<_>, _>>()?;
    for (i, p) in interior.iter().enumerate() {
        points[18 + i] = p.map(f64::from);
    }
    let next = update(&points);
    let residual = free
        .iter()
        .zip(next)
        .map(|(i, p)| {
            (0..3)
                .map(|k| (p[k] - points[*i][k]).powi(2))
                .sum::<f64>()
                .sqrt()
                / scale
        })
        .fold(0., f64::max);
    if !residual.is_finite() || residual > f64::from(params.tolerance) {
        return Err(unsupported(
            "solved partial strip represented fixed-point residual exceeds tolerance",
        ));
    }
    partial_quad_strip_remove::build(
        source,
        faces,
        &partial_quad_strip_remove::Params {
            row: params.row.clone(),
            patch: quad_patch_replace::QuadPatchReplaceParams {
                boundary_anchor: params.boundary_anchor,
                anchor_tolerance: params.anchor_tolerance,
                interior_points: interior,
                topology: quad_junction::QuadJunctionTopology::Authored {
                    quads: QUADS.to_vec(),
                },
                max_distance: params.max_distance,
                reference: None,
            },
            end_transitions: [
                vec![0, 1, 5, 6, 7, 9, 10, 12, 13, 16],
                vec![2, 3, 4, 8, 11, 14, 15],
            ],
        },
    )
}
