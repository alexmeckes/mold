//! Deterministic sampled leaf sheets. Authored dimensions remain f64 until placement.
use super::*;
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LeafTip {
    Pointed,
    Rounded,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LeafStation {
    pub position: [f64; 3],
    /// Full blade width; only a pointed final station may be zero.
    pub width: f64,
    /// Signed center ridge height relative to the two margins.
    pub camber: f64,
    /// Right-handed rotation in radians about the sampled centerline tangent.
    pub twist: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LeafBladeParams {
    pub stations: Vec<LeafStation>,
    pub up: [f64; 3],
    pub tip: LeafTip,
    pub material: u32,
}
pub(crate) fn plus(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i] + b[i])
}
pub(crate) fn minus(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}
pub(crate) fn times(a: [f64; 3], s: f64) -> [f64; 3] {
    a.map(|v| v * s)
}
pub(crate) fn unit(a: [f64; 3]) -> Result<[f64; 3], ModelError> {
    let l = a[0].hypot(a[1]).hypot(a[2]);
    if !l.is_finite() || l <= 0. {
        return Err(invalid("vegetation direction must be finite and nonzero"));
    }
    Ok(times(a, 1. / l))
}
pub(crate) struct Sheet {
    pub mesh: PolyMesh,
    pub roles: BTreeMap<String, Vec<FaceId>>,
    positions: BTreeSet<[u32; 3]>,
    ideal: BTreeMap<VertexId, [f64; 3]>,
    material: u32,
}
impl Sheet {
    pub fn new(source: &PolyMesh, material: u32) -> Self {
        Self {
            mesh: source.clone(),
            roles: BTreeMap::from([("faces".into(), vec![])]),
            positions: BTreeSet::new(),
            ideal: BTreeMap::new(),
            material,
        }
    }
    pub fn vertex(&mut self, p: [f64; 3]) -> Result<VertexId, ModelError> {
        let q = p.map(|v| v as f32);
        if q.iter().any(|v| !v.is_finite())
            || !self
                .positions
                .insert(q.map(|v| if v == 0. { 0 } else { v.to_bits() }))
        {
            return Err(unsupported(
                "vegetation vertices collapse at represented f32 boundary",
            ));
        }
        let id = add_vertex(&mut self.mesh, q)?;
        self.ideal.insert(id, p);
        Ok(id)
    }
    pub fn triangle(
        &mut self,
        v: [VertexId; 3],
        uv: [[f32; 2]; 3],
        role: &str,
    ) -> Result<FaceId, ModelError> {
        let ideal = v.map(|id| self.ideal[&id]);
        let represented = v.map(|id| self.mesh.vertices[&id].map(f64::from));
        let normal = |p: [[f64; 3]; 3]| cross(minus(p[1], p[0]), minus(p[2], p[0]));
        let orientation = dot(normal(ideal), normal(represented));
        if !orientation.is_finite() || orientation <= 0. {
            return Err(unsupported(
                "vegetation triangle degenerates or reverses its authored normal at represented boundary",
            ));
        }
        let id = add_face(&mut self.mesh, v.to_vec(), uv.to_vec(), self.material)?;
        self.roles.entry("faces".into()).or_default().push(id);
        self.roles.entry(role.into()).or_default().push(id);
        Ok(id)
    }
    pub fn finish(mut self, source: &PolyMesh) -> Result<OperationPlan, ModelError> {
        rebuild_edges(&mut self.mesh)?;
        detail_plan::finish(source, self.mesh, self.roles, BTreeMap::new())
    }
}
pub(crate) fn plan(source: &PolyMesh, p: &LeafBladeParams) -> Result<OperationPlan, ModelError> {
    if !(2..=64).contains(&p.stations.len())
        || p.stations.iter().any(|s| {
            s.position
                .iter()
                .chain([&s.width, &s.camber, &s.twist])
                .any(|v| !v.is_finite())
                || s.width < 0.
                || s.twist.abs() > 32. * std::f64::consts::PI
        })
    {
        return Err(invalid(
            "leaf requires 2..64 finite stations, nonnegative widths and twist within +/-32pi",
        ));
    }
    let n = p.stations.len();
    if p.stations[..n - 1].iter().any(|s| s.width <= 0.)
        || match p.tip {
            LeafTip::Pointed => p.stations[n - 1].width != 0. || p.stations[n - 1].camber != 0.,
            LeafTip::Rounded => p.stations[n - 1].width <= 0.,
        }
    {
        return Err(invalid(
            "leaf requires positive section widths; pointed final station must have zero width/camber, rounded final station positive width",
        ));
    }
    let mut stations = p.stations.clone();
    if p.tip == LeafTip::Rounded {
        let last = &p.stations[n - 1];
        let t = unit(minus(last.position, p.stations[n - 2].position))?;
        let r = last.width / 2.;
        for i in 1..=4 {
            let a = i as f64 * std::f64::consts::FRAC_PI_2 / 4.;
            let c = if i == 4 { 0. } else { a.cos() };
            stations.push(LeafStation {
                position: plus(last.position, times(t, r * a.sin())),
                width: last.width * c,
                camber: last.camber * c,
                twist: last.twist,
            });
        }
    }
    let mut tangents = Vec::new();
    let mut distance = vec![0.];
    for pair in stations.windows(2) {
        let delta = minus(pair[1].position, pair[0].position);
        let t = unit(delta)?;
        let len = delta[0].hypot(delta[1]).hypot(delta[2]);
        distance.push(distance.last().unwrap() + len);
        tangents.push(t);
        if (pair[1].twist - pair[0].twist).abs() > std::f64::consts::FRAC_PI_2 {
            return Err(unsupported(
                "adjacent leaf twists must differ by at most pi/2",
            ));
        }
    }
    if tangents.windows(2).any(|t| dot(t[0], t[1]) <= 0.) {
        return Err(unsupported(
            "leaf adjacent centerline tangents must have positive dot product",
        ));
    }
    let up = unit(p.up)?;
    let mut width = unit(cross(tangents[0], up))?;
    if dot(tangents[0], up).abs() > 1. - 1e-8 {
        return Err(unsupported(
            "leaf up direction is parallel to initial tangent",
        ));
    }
    let mut out = Sheet::new(source, p.material);
    let mut rows: Vec<Vec<VertexId>> = Vec::new();
    for (i, s) in stations.iter().enumerate() {
        let t = if i == 0 {
            tangents[0]
        } else if i == stations.len() - 1 {
            *tangents.last().unwrap()
        } else {
            unit(plus(tangents[i - 1], tangents[i]))?
        };
        width = unit(minus(width, times(t, dot(width, t))))?;
        let normal = unit(cross(width, t))?;
        let w = plus(times(width, s.twist.cos()), times(normal, -s.twist.sin()));
        let normal = unit(cross(w, t))?;
        let mut row = Vec::new();
        if s.width == 0. {
            row.push(out.vertex(s.position)?);
        } else {
            for j in 0..3 {
                let point = if j == 1 {
                    plus(s.position, times(normal, s.camber))
                } else {
                    plus(
                        s.position,
                        times(w, if j == 0 { -s.width / 2. } else { s.width / 2. }),
                    )
                };
                row.push(out.vertex(point)?);
            }
        }
        rows.push(row);
    }
    let total = *distance.last().unwrap();
    for i in 0..rows.len() - 1 {
        let a = &rows[i];
        let b = &rows[i + 1];
        let va = (distance[i] / total) as f32;
        let vb = (distance[i + 1] / total) as f32;
        for j in 0..2 {
            let u = j as f32 / 2.;
            let u1 = (j + 1) as f32 / 2.;
            if b.len() == 1 {
                out.triangle(
                    [a[j], a[j + 1], b[0]],
                    [[u, va], [u1, va], [0.5, vb]],
                    "blade",
                )?;
            } else {
                out.triangle(
                    [a[j], a[j + 1], b[j + 1]],
                    [[u, va], [u1, va], [u1, vb]],
                    "blade",
                )?;
                out.triangle(
                    [a[j], b[j + 1], b[j]],
                    [[u, va], [u1, vb], [u, vb]],
                    "blade",
                )?;
            }
        }
    }
    let tip_faces = out.roles["blade"]
        .iter()
        .rev()
        .take(2)
        .copied()
        .collect::<Vec<_>>();
    out.roles.insert("tip".into(), tip_faces);
    out.finish(source)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    pub fn disk(mesh: &PolyMesh) {
        let mut edges = BTreeMap::<[VertexId; 2], Vec<[VertexId; 2]>>::new();
        let mut graph = BTreeMap::<VertexId, Vec<VertexId>>::new();
        for f in mesh.faces.values() {
            for i in 0..f.vertices.len() {
                let e = [f.vertices[i], f.vertices[(i + 1) % f.vertices.len()]];
                edges.entry(key(e)).or_default().push(e);
                graph.entry(e[0]).or_default().push(e[1]);
                graph.entry(e[1]).or_default().push(e[0]);
            }
        }
        assert_eq!(
            mesh.vertices.len() as isize - edges.len() as isize + mesh.faces.len() as isize,
            1
        );
        assert!(
            edges
                .values()
                .all(|e| e.len() == 1 || e.len() == 2 && e[0] == [e[1][1], e[1][0]])
        );
        let mut boundary = BTreeMap::<VertexId, usize>::new();
        for e in edges.values().filter(|e| e.len() == 1) {
            for v in e[0] {
                *boundary.entry(v).or_default() += 1;
            }
        }
        assert!(boundary.values().all(|n| *n == 2));
        let mut reached = BTreeSet::new();
        let mut todo = vec![*mesh.vertices.keys().next().unwrap()];
        while let Some(v) = todo.pop() {
            if reached.insert(v) {
                todo.extend(&graph[&v]);
            }
        }
        assert_eq!(reached.len(), mesh.vertices.len());
        for f in mesh.faces.values() {
            assert!(
                f.corner_uvs
                    .iter()
                    .flatten()
                    .all(|v| (0. ..=1.).contains(v))
            );
            assert_eq!(f.material, 5);
        }
    }
    pub fn params() -> LeafBladeParams {
        LeafBladeParams {
            stations: vec![
                LeafStation {
                    position: [0., 0., 0.],
                    width: 0.5,
                    camber: 0.,
                    twist: 0.,
                },
                LeafStation {
                    position: [0., 1., 0.],
                    width: 1.,
                    camber: 0.,
                    twist: 0.,
                },
                LeafStation {
                    position: [0., 2., 0.],
                    width: 0.,
                    camber: 0.,
                    twist: 0.,
                },
            ],
            up: [0., 0., 1.],
            tip: LeafTip::Pointed,
            material: 5,
        }
    }
    #[test]
    fn pointed_widths_uv_and_single_disk() {
        let p = params();
        let out = plan(&PolyMesh::default(), &p).unwrap();
        disk(&out.topology);
        assert_eq!(out.topology.vertices.len(), 7);
        assert_eq!(out.topology.faces.len(), 6);
        let mut row = out
            .topology
            .vertices
            .values()
            .filter(|v| v[1] == 1.)
            .map(|q| q[0])
            .collect::<Vec<_>>();
        row.sort_by(f32::total_cmp);
        assert_eq!(row, vec![-0.5, 0., 0.5]);
        assert_eq!(
            out.topology
                .vertices
                .values()
                .filter(|q| q[1] == 2.)
                .count(),
            1
        );
    }
    #[test]
    fn rounded_bounds_and_authored_camber_twist_are_deterministic() {
        let mut p = params();
        p.tip = LeafTip::Rounded;
        p.stations[2].width = 0.5;
        p.stations[1].camber = 0.1;
        p.stations[1].twist = 0.2;
        let out = plan(&PolyMesh::default(), &p).unwrap();
        disk(&out.topology);
        assert!(out.topology.vertices.values().any(|q| q[2] > 0.05));
        let max = out
            .topology
            .vertices
            .values()
            .map(|q| q[1])
            .fold(f32::NEG_INFINITY, f32::max);
        assert_eq!(max, 2.25);
        assert_eq!(
            out.topology,
            plan(&PolyMesh::default(), &p).unwrap().topology
        );
    }
    #[test]
    fn source_preserved_and_invalid_controls_reject() {
        let source = plan(&PolyMesh::default(), &params()).unwrap().topology;
        let mut p = params();
        for s in &mut p.stations {
            s.position[0] += 3.;
        }
        let appended = plan(&source, &p).unwrap();
        for (id, q) in &source.vertices {
            assert_eq!(&appended.topology.vertices[id], q);
        }
        for (id, f) in &source.faces {
            assert_eq!(&appended.topology.faces[id], f);
        }
        p.stations[1].position = p.stations[0].position;
        assert!(plan(&source, &p).is_err());
        let mut p = params();
        p.stations[1].width = 0.;
        assert!(plan(&source, &p).is_err());
        p = params();
        for s in &mut p.stations {
            s.position[0] += 1e12;
        }
        assert!(plan(&source, &p).is_err());
        p = params();
        p.up = [0., 1., 0.];
        assert!(plan(&source, &p).is_err());
        p = params();
        p.stations[1].twist = std::f64::consts::PI;
        assert!(plan(&source, &p).is_err());
    }
    #[test]
    fn represented_normal_reversal_rejects_without_a_tolerance() {
        let source = PolyMesh::default();
        let mut sheet = Sheet::new(&source, 5);
        let points = [[1e8, 0., 0.], [1e8 + 4.1, 1., 0.], [1e8 + 3.9, 0.9, 0.]];
        let ideal = cross(minus(points[1], points[0]), minus(points[2], points[0]));
        let represented = points.map(|q| q.map(|v| v as f32 as f64));
        let actual = cross(
            minus(represented[1], represented[0]),
            minus(represented[2], represented[0]),
        );
        assert!(dot(ideal, actual) < 0.);
        let ids = points.map(|q| sheet.vertex(q).unwrap());
        assert!(
            sheet
                .triangle(ids, [[0., 0.], [1., 0.], [0., 1.]], "blade")
                .is_err()
        );
        assert!(sheet.mesh.faces.is_empty());
    }
    #[test]
    fn nonadjacent_repeated_centerline_position_can_form_a_valid_sheet() {
        // The cambered root ridge is above the repeated centerline point;
        // the final pointed tip ends below it without contacting the root sheet.
        let mut p = params();
        p.stations = (0..=8)
            .map(|i| {
                let angle = i as f64 * std::f64::consts::FRAC_PI_4;
                LeafStation {
                    position: if i == 8 {
                        [0.; 3]
                    } else {
                        [angle.cos() - 1., angle.sin(), 0.]
                    },
                    width: if i == 8 { 0. } else { 0.1 },
                    camber: if i == 8 { 0. } else { 0.05 },
                    twist: 0.,
                }
            })
            .collect();
        assert_eq!(
            p.stations.first().unwrap().position,
            p.stations.last().unwrap().position
        );
        let out = plan(&PolyMesh::default(), &p).unwrap();
        disk(&out.topology);
    }
    #[test]
    fn looping_blade_rejects_its_own_intersections() {
        let mut p = params();
        p.stations = (0..=8)
            .map(|i| {
                let angle = i as f64 * 50_f64.to_radians();
                LeafStation {
                    position: [angle.cos(), angle.sin(), 0.],
                    width: if i == 8 { 0. } else { 0.4 },
                    camber: 0.,
                    twist: 0.,
                }
            })
            .collect();
        assert!(plan(&PolyMesh::default(), &p).is_err());
    }
    #[test]
    fn overlapping_source_sheet_rejects() {
        let p = params();
        let source = plan(&PolyMesh::default(), &p).unwrap().topology;
        assert!(plan(&source, &p).is_err());
    }
}
