//! Joined orthogonal wall graphs with authored rectangular through openings.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WallPathParams {
    pub nodes: Vec<[f64; 2]>,
    pub segments: Vec<[u32; 2]>,
    pub thickness: f64,
    pub base_elevation: f64,
    pub top_elevation: f64,
    #[serde(default)]
    pub openings: Vec<WallOpening>,
    pub material: u32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WallOpening {
    pub segment: u32,
    pub position: WallOpeningPosition,
    pub width: f64,
    /// Height above the level wall base; zero makes a door.
    pub sill: f64,
    pub height: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum WallOpeningPosition {
    Fraction { value: f64 },
    Distance { value: f64 },
}
#[derive(Clone, Copy)]
struct Box3 {
    lo: [f64; 3],
    hi: [f64; 3],
}
impl Box3 {
    fn contains(self, q: [f64; 3]) -> bool {
        (0..3).all(|a| q[a] > self.lo[a] && q[a] < self.hi[a])
    }
}

pub(crate) fn plan(source: &PolyMesh, p: &WallPathParams) -> Result<OperationPlan, ModelError> {
    if !(2..=16).contains(&p.nodes.len())
        || p.segments.is_empty()
        || p.segments.len() > 24
        || p.openings.len() > 16
        || p.nodes.iter().flatten().any(|v| !v.is_finite())
        || ![p.thickness, p.base_elevation, p.top_elevation]
            .iter()
            .all(|v| v.is_finite())
        || p.thickness <= 0.
        || p.top_elevation <= p.base_elevation
    {
        return Err(invalid(
            "wall path requires 2..16 finite nodes, 1..24 segments, at most 16 openings and positive thickness/height",
        ));
    }
    let h = p.thickness / 2.;
    let mut degree = vec![0usize; p.nodes.len()];
    let mut boxes = Vec::new();
    let mut axes = Vec::new();
    let mut seen = BTreeSet::new();
    for &[a, b] in &p.segments {
        let (a, b) = (a as usize, b as usize);
        if a >= p.nodes.len() || b >= p.nodes.len() || a == b || !seen.insert((a.min(b), a.max(b)))
        {
            return Err(invalid("wall segment indices must be distinct and unique"));
        }
        let (q, r) = (p.nodes[a], p.nodes[b]);
        let axis = if q[1] == r[1] && q[0] != r[0] {
            0
        } else if q[0] == r[0] && q[1] != r[1] {
            1
        } else {
            return Err(unsupported(
                "wall segments must be nonzero orthogonal XY lines",
            ));
        };
        if (r[axis] - q[axis]).abs() <= p.thickness {
            return Err(unsupported("wall segments must exceed thickness"));
        }
        degree[a] += 1;
        degree[b] += 1;
        let mut lo = [q[0].min(r[0]), q[1].min(r[1]), p.base_elevation];
        let mut hi = [q[0].max(r[0]), q[1].max(r[1]), p.top_elevation];
        lo[1 - axis] -= h;
        hi[1 - axis] += h;
        boxes.push(Box3 { lo, hi });
        axes.push(axis);
    }
    if degree.iter().any(|d| *d == 0 || *d > 3) {
        return Err(unsupported(
            "wall graph requires used nodes of degree one through three",
        ));
    }
    let mut reached = BTreeSet::from([0u32]);
    loop {
        let before = reached.len();
        for &[a, b] in &p.segments {
            if reached.contains(&a) || reached.contains(&b) {
                reached.insert(a);
                reached.insert(b);
            }
        }
        if reached.len() == before {
            break;
        }
    }
    if reached.len() != p.nodes.len() {
        return Err(unsupported("wall graph must be connected"));
    }
    // Every junction must be explicitly split at a shared authored node.
    for i in 0..p.segments.len() {
        for j in i + 1..p.segments.len() {
            let a = boxes[i];
            let b = boxes[j];
            let overlap = (0..2).all(|k| a.lo[k] <= b.hi[k] && b.lo[k] <= a.hi[k]);
            let shared = p.segments[i].iter().any(|n| p.segments[j].contains(n));
            if overlap && !shared {
                return Err(unsupported(
                    "wall segments intersect or approach within thickness without an explicit shared junction",
                ));
            }
            if shared && axes[i] == axes[j] {
                let k = axes[i];
                if a.lo[k] < b.hi[k] && b.lo[k] < a.hi[k] {
                    return Err(unsupported("collinear wall branches overlap"));
                }
            }
        }
    }
    for (i, q) in p.nodes.iter().enumerate() {
        if degree[i] > 1 {
            boxes.push(Box3 {
                lo: [q[0] - h, q[1] - h, p.base_elevation],
                hi: [q[0] + h, q[1] + h, p.top_elevation],
            });
        }
    }
    let closed = degree.iter().all(|d| *d == 2);
    let mut winding = 1.;
    if closed {
        if (0..p.nodes.len()).any(|n| {
            p.segments.iter().filter(|s| s[0] as usize == n).count() != 1
                || p.segments.iter().filter(|s| s[1] as usize == n).count() != 1
        }) {
            return Err(unsupported(
                "closed wall loops require consistently directed segments",
            ));
        }
        let area: f64 = p
            .segments
            .iter()
            .map(|s| {
                let [a, b] = s.map(|n| p.nodes[n as usize]);
                a[0] * b[1] - a[1] * b[0]
            })
            .sum();
        if area == 0. {
            return Err(unsupported("closed wall loop has zero signed area"));
        }
        winding = area.signum();
    }
    let mut holes = Vec::new();
    for o in &p.openings {
        let i = o.segment as usize;
        if i >= p.segments.len()
            || ![o.width, o.sill, o.height].iter().all(|v| v.is_finite())
            || o.width <= 0.
            || o.sill < 0.
            || o.height <= 0.
            || o.sill + o.height >= p.top_elevation - p.base_elevation
        {
            return Err(invalid(
                "wall opening requires a valid segment, positive width/height, nonnegative sill and lintel clearance",
            ));
        }
        let [a, b] = p.segments[i].map(|n| p.nodes[n as usize]);
        let k = axes[i];
        let len = (b[k] - a[k]).abs();
        let center = match o.position {
            WallOpeningPosition::Fraction { value } => {
                if !(0. ..=1.).contains(&value) {
                    return Err(invalid("wall opening fraction must be in [0,1]"));
                }
                value * len
            }
            WallOpeningPosition::Distance { value } => value,
        };
        if !center.is_finite() || center - o.width / 2. <= h || center + o.width / 2. >= len - h {
            return Err(unsupported(
                "wall opening must clear segment endpoints and junctions by half thickness",
            ));
        }
        let c = a[k] + (b[k] - a[k]).signum() * center;
        let mut hole = boxes[i];
        hole.lo[k] = c - o.width / 2.;
        hole.hi[k] = c + o.width / 2.;
        hole.lo[2] = p.base_elevation + o.sill;
        hole.hi[2] = hole.lo[2] + o.height;
        if holes
            .iter()
            .any(|b: &Box3| (0..3).all(|a| hole.lo[a] <= b.hi[a] && b.lo[a] <= hole.hi[a]))
        {
            return Err(unsupported("wall openings must be separated"));
        }
        holes.push(hole);
    }
    let mut grid: [Vec<f64>; 3] = std::array::from_fn(|_| Vec::new());
    for b in boxes.iter().chain(&holes) {
        for (a, g) in grid.iter_mut().enumerate() {
            g.extend([b.lo[a], b.hi[a]]);
        }
    }
    for g in &mut grid {
        g.sort_by(f64::total_cmp);
        g.dedup();
        if g.iter().any(|v| !(*v as f32).is_finite())
            || g.windows(2).any(|w| w[0] as f32 >= w[1] as f32)
        {
            return Err(unsupported(
                "wall coordinates collapse at represented f32 boundary",
            ));
        }
    }
    let dims = grid.each_ref().map(|g| g.len() - 1);
    if dims.iter().product::<usize>() > 200_000 {
        return Err(unsupported("wall grid exceeds 200000 cells"));
    }
    let point = |c: [usize; 3]| std::array::from_fn(|a| (grid[a][c[a]] + grid[a][c[a] + 1]) / 2.);
    let mut solid = BTreeSet::new();
    for x in 0..dims[0] {
        for y in 0..dims[1] {
            for z in 0..dims[2] {
                let c = [x, y, z];
                let q = point(c);
                if boxes.iter().any(|b| b.contains(q)) && !holes.iter().any(|b| b.contains(q)) {
                    solid.insert(c);
                }
            }
        }
    }
    let mut mesh = source.clone();
    let mut verts = BTreeMap::new();
    let mut roles: BTreeMap<String, Vec<FaceId>> = [
        "faces", "inside", "outside", "top", "bottom", "ends", "reveals", "sills", "headers",
        "jambs", "left", "right",
    ]
    .into_iter()
    .map(|r| (r.into(), Vec::new()))
    .collect();
    for i in 0..holes.len() {
        roles.insert(format!("opening_{i}"), Vec::new());
    }
    for c in &solid {
        for axis in 0..3 {
            for positive in [false, true] {
                let mut next = *c;
                let neighbor = if positive {
                    next[axis] += 1;
                    next[axis] < dims[axis]
                } else if next[axis] > 0 {
                    next[axis] -= 1;
                    true
                } else {
                    false
                };
                if neighbor && solid.contains(&next) {
                    continue;
                }
                let u = (axis + 1) % 3;
                let v = (axis + 2) % 3;
                let mut corners = Vec::new();
                for (du, dv) in [(0, 0), (1, 0), (1, 1), (0, 1)] {
                    let mut corner = *c;
                    corner[axis] += usize::from(positive);
                    corner[u] += du;
                    corner[v] += dv;
                    corners.push(corner);
                }
                if !positive {
                    corners.reverse();
                }
                let mut ids = Vec::new();
                let mut uv = Vec::new();
                for corner in corners {
                    let id = if let Some(id) = verts.get(&corner) {
                        *id
                    } else {
                        let q = std::array::from_fn(|a| grid[a][corner[a]] as f32);
                        let id = add_vertex(&mut mesh, q)?;
                        verts.insert(corner, id);
                        id
                    };
                    ids.push(id);
                    uv.push([grid[u][corner[u]] as f32, grid[v][corner[v]] as f32]);
                }
                let face = add_face(&mut mesh, ids, uv, p.material)?;
                roles.get_mut("faces").unwrap().push(face);
                let opening = if neighbor {
                    holes.iter().position(|b| b.contains(point(next)))
                } else {
                    None
                };
                let reveal = opening.is_some();
                if let Some(i) = opening {
                    roles.get_mut(&format!("opening_{i}")).unwrap().push(face);
                    roles
                        .get_mut(if axis == 2 {
                            if positive { "sills" } else { "headers" }
                        } else {
                            "jambs"
                        })
                        .unwrap()
                        .push(face);
                }
                let role = if reveal {
                    "reveals"
                } else if axis == 2 {
                    if positive { "top" } else { "bottom" }
                } else {
                    let q = point(*c);
                    let mut side = None;
                    for (i, b) in boxes.iter().take(p.segments.len()).enumerate() {
                        if axes[i] != axis
                            && q[axis] > b.lo[axis]
                            && q[axis] < b.hi[axis]
                            && q[axes[i]] > b.lo[axes[i]] - h
                            && q[axes[i]] < b.hi[axes[i]] + h
                        {
                            let [a, e] = p.segments[i].map(|n| p.nodes[n as usize]);
                            let n = if axis == 0 {
                                -(e[1] - a[1])
                            } else {
                                e[0] - a[0]
                            };
                            roles
                                .get_mut(if (n > 0.) == positive {
                                    "left"
                                } else {
                                    "right"
                                })
                                .unwrap()
                                .push(face);
                            side = Some(if (n * winding > 0.) == positive {
                                "inside"
                            } else {
                                "outside"
                            });
                            break;
                        }
                    }
                    side.unwrap_or("ends")
                };
                roles.get_mut(role).unwrap().push(face);
                if mesh.faces.len() - source.faces.len() > 50_000 {
                    return Err(unsupported("wall boundary exceeds 50000 faces"));
                }
            }
        }
    }
    rebuild_edges(&mut mesh)?;
    // A cell union can have nonmanifold edge contacts; never publish them.
    let mut directed = BTreeMap::<[VertexId; 2], Vec<[VertexId; 2]>>::new();
    for f in roles["faces"].iter().map(|id| &mesh.faces[id]) {
        for i in 0..f.vertices.len() {
            let e = [f.vertices[i], f.vertices[(i + 1) % f.vertices.len()]];
            directed.entry(key(e)).or_default().push(e);
        }
    }
    if directed
        .values()
        .any(|e| e.len() != 2 || e[0] != [e[1][1], e[1][0]])
    {
        return Err(unsupported("wall graph creates a nonmanifold boundary"));
    }
    detail_plan::finish(source, mesh, roles, BTreeMap::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn p(nodes: Vec<[f64; 2]>, segments: Vec<[u32; 2]>) -> WallPathParams {
        WallPathParams {
            nodes,
            segments,
            thickness: 0.5,
            base_elevation: 1.,
            top_elevation: 4.,
            openings: vec![],
            material: 7,
        }
    }
    fn volume(m: &PolyMesh) -> f64 {
        m.faces
            .values()
            .map(|f| {
                let a = m.vertices[&f.vertices[0]].map(f64::from);
                (1..f.vertices.len() - 1)
                    .map(|i| {
                        dot(
                            a,
                            cross(
                                m.vertices[&f.vertices[i]].map(f64::from),
                                m.vertices[&f.vertices[i + 1]].map(f64::from),
                            ),
                        ) / 6.
                    })
                    .sum::<f64>()
            })
            .sum()
    }
    #[test]
    fn joined_l_closed_l_and_t_are_closed_analytic_solids() {
        let l = p(vec![[0., 0.], [4., 0.], [4., 3.]], vec![[0, 1], [1, 2]]);
        let out = plan(&PolyMesh::default(), &l).unwrap();
        assert!((volume(&out.topology) - 10.5).abs() < 1e-9);
        let t = p(
            vec![[-3., 0.], [0., 0.], [3., 0.], [0., 3.]],
            vec![[0, 1], [1, 2], [1, 3]],
        );
        let out = plan(&PolyMesh::default(), &t).unwrap();
        assert!((volume(&out.topology) - (4.5 - 0.125) * 3.).abs() < 1e-9);
        for id in &out.output_roles["ends"] {
            let vertices = out.topology.faces[id]
                .vertices
                .iter()
                .map(|id| out.topology.vertices[id])
                .collect::<Vec<_>>();
            assert!(
                (0..3).any(|end| vertices.iter().all(|q| match end {
                    0 => q[0] == -3.,
                    1 => q[0] == 3.,
                    _ => q[1] == 3.,
                })),
                "junction surface mislabeled as end"
            );
        }

        let closed = p(
            vec![[0., 0.], [4., 0.], [4., 2.], [2., 2.], [2., 4.], [0., 4.]],
            vec![[0, 1], [1, 2], [2, 3], [3, 4], [4, 5], [5, 0]],
        );
        let out = plan(&PolyMesh::default(), &closed).unwrap();
        assert!((volume(&out.topology) - 24.).abs() < 1e-9);
        assert!(out.output_roles["ends"].is_empty());
        assert!(!out.output_roles["inside"].is_empty());
    }
    #[test]
    fn door_and_window_reveals_regenerate_with_authored_dimensions() {
        let mut p = p(vec![[0., 0.], [8., 0.]], vec![[0, 1]]);
        p.openings = vec![
            WallOpening {
                segment: 0,
                position: WallOpeningPosition::Distance { value: 2. },
                width: 1.,
                sill: 0.,
                height: 2.,
            },
            WallOpening {
                segment: 0,
                position: WallOpeningPosition::Fraction { value: 0.75 },
                width: 2.,
                sill: 1.,
                height: 1.,
            },
        ];
        let out = plan(&PolyMesh::default(), &p).unwrap();
        assert!((volume(&out.topology) - 10.).abs() < 1e-9);
        assert!(!out.output_roles["opening_0"].is_empty());
        assert!(!out.output_roles["sills"].is_empty());
        assert!(!out.output_roles["headers"].is_empty());
        p.nodes[1][0] = 10.;
        let out = plan(&PolyMesh::default(), &p).unwrap();
        assert!((volume(&out.topology) - 13.).abs() < 1e-9);
    }
    #[test]
    fn appending_preserves_material_uv_and_rejects_t_opening() {
        let first = p(vec![[0., 0.], [4., 0.]], vec![[0, 1]]);
        let source = plan(&PolyMesh::default(), &first).unwrap().topology;
        let second = p(vec![[0., 4.], [4., 4.]], vec![[0, 1]]);
        let appended = plan(&source, &second).unwrap();
        for (id, face) in &source.faces {
            assert_eq!(&appended.topology.faces[id], face);
        }
        for (id, q) in &source.vertices {
            assert_eq!(&appended.topology.vertices[id], q);
        }
        assert!(
            appended.output_roles["faces"]
                .iter()
                .all(|id| appended.topology.faces[id].material == 7)
        );
        let mut t = p(
            vec![[-3., 0.], [0., 0.], [3., 0.], [0., 3.]],
            vec![[0, 1], [1, 2], [1, 3]],
        );
        t.openings.push(WallOpening {
            segment: 1,
            position: WallOpeningPosition::Distance { value: 0.5 },
            width: 1.,
            sill: 0.,
            height: 2.,
        });
        assert!(plan(&source, &t).is_err());
    }
    #[test]
    fn rejection_preserves_source_and_f32_guards() {
        let source = PolyMesh::default();
        let frozen = source.clone();
        let mut p = p(vec![[0., 0.], [4., 0.]], vec![[0, 1]]);
        p.openings = vec![WallOpening {
            segment: 0,
            position: WallOpeningPosition::Distance { value: 0.25 },
            width: 1.,
            sill: 0.,
            height: 2.,
        }];
        assert!(plan(&source, &p).is_err());
        assert_eq!(source, frozen);
        let mut touching = p.clone();
        touching.openings.clear();
        touching.nodes = vec![[0., 0.], [4., 0.], [4., 3.], [0., 3.], [0., 0.5], [3., 0.5]];
        touching.segments = vec![[0, 1], [1, 2], [2, 3], [3, 4], [4, 5]];
        assert!(plan(&source, &touching).is_err());
        p.openings.clear();
        p.nodes = vec![[1e12, 0.], [1e12 + 4., 0.]];
        assert!(plan(&source, &p).is_err());
    }
}
