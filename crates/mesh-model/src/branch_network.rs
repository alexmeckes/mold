//! A capped, sampled planar Y network with an explicitly shared pair-of-pants core.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BranchNetworkStation {
    /// World X,Z center; Y is the junction plane.
    pub center: [f64; 2],
    pub radius: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BranchNetworkArm {
    pub stations: Vec<BranchNetworkStation>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BranchNetworkParams {
    pub junction: [f64; 3],
    pub junction_radius: f64,
    pub collar_segments: u32,
    pub radial_segments: u32,
    pub arms: [BranchNetworkArm; 3],
    pub material: u32,
}
fn unit2(v: [f64; 2]) -> Result<[f64; 2], ModelError> {
    let l = v[0].hypot(v[1]);
    if !l.is_finite() || l <= 0. {
        return Err(invalid("branch direction must be finite and nonzero"));
    }
    Ok(v.map(|x| x / l))
}
fn delta(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}
fn ring_positions(center: [f64; 3], d: [f64; 2], radius: f64, n: usize) -> Vec<[f64; 3]> {
    (0..n)
        .map(|i| {
            let angle = std::f64::consts::TAU * i as f64 / n as f64;
            let (s, c) = angle.sin_cos();
            [
                center[0] - d[1] * radius * s,
                center[1] + radius * c,
                center[2] + d[0] * radius * s,
            ]
        })
        .collect()
}
struct Builder {
    mesh: PolyMesh,
    ideal: BTreeMap<VertexId, [f64; 3]>,
    roles: BTreeMap<String, Vec<FaceId>>,
    all: Vec<FaceId>,
}
impl Builder {
    fn vertex(&mut self, p: [f64; 3]) -> Result<VertexId, ModelError> {
        if p.iter()
            .any(|x| !x.is_finite() || x.abs() > f64::from(f32::MAX))
        {
            return Err(invalid("branch position outside finite model domain"));
        }
        let id = add_vertex(&mut self.mesh, p.map(|x| x as f32))?;
        self.ideal.insert(id, p);
        Ok(id)
    }
    fn ring(&mut self, p: Vec<[f64; 3]>) -> Result<Vec<VertexId>, ModelError> {
        p.into_iter().map(|q| self.vertex(q)).collect()
    }
    fn face(&mut self, vs: Vec<VertexId>, uv: Vec<[f32; 2]>, role: &str) -> Result<(), ModelError> {
        let id = add_face(&mut self.mesh, vs, uv, 0)?;
        self.roles.entry(role.into()).or_default().push(id);
        self.all.push(id);
        Ok(())
    }
    fn bridge(
        &mut self,
        a: &[VertexId],
        b: &[VertexId],
        v0: f32,
        v1: f32,
        role: &str,
    ) -> Result<(), ModelError> {
        for i in 0..a.len() {
            let j = (i + 1) % a.len();
            let u = i as f32 / a.len() as f32;
            let w = (i + 1) as f32 / a.len() as f32;
            self.face(
                vec![a[i], a[j], b[j]],
                vec![[u, v0], [w, v0], [w, v1]],
                role,
            )?;
            self.face(
                vec![a[i], b[j], b[i]],
                vec![[u, v0], [w, v1], [u, v1]],
                role,
            )?;
        }
        Ok(())
    }
}
pub(crate) fn plan(
    source: &PolyMesh,
    p: &BranchNetworkParams,
) -> Result<OperationPlan, ModelError> {
    let n = p.radial_segments as usize;
    let steps = p.collar_segments as usize;
    let radius = p.junction_radius;
    if !(4..=16).contains(&n)
        || !n.is_multiple_of(2)
        || !(1..=8).contains(&steps)
        || !radius.is_finite()
        || radius <= 0.
        || p.junction.iter().any(|x| !x.is_finite())
    {
        return Err(invalid(
            "branch network needs even 4..16 radial segments, 1..8 collars and finite positive junction radius",
        ));
    }
    if source.vertices.len() > 8192 || source.faces.len() > 8192 {
        return Err(unsupported(
            "branch network source budget is 8192 vertices/faces",
        ));
    }
    let center = [p.junction[0], p.junction[2]];
    let mut directions = [[0.; 2]; 3];
    let mut ordered = Vec::new();
    for (i, arm) in p.arms.iter().enumerate() {
        if !(2..=32).contains(&arm.stations.len())
            || arm.stations.iter().any(|s| {
                s.center.iter().any(|x| !x.is_finite()) || !s.radius.is_finite() || s.radius <= 0.
            })
            || arm.stations[0].radius != radius
        {
            return Err(invalid(
                "each branch needs 2..32 finite positive-radius stations and exact common mouth radius",
            ));
        }
        let a = &arm.stations[0];
        let b = &arm.stations[1];
        let v = delta(a.center, center);
        let d = unit2(v)?;
        directions[i] = d;
        if v[0].hypot(v[1]) < 2. * radius
            || terrain_strip::orient(center, a.center, b.center) != 0
            || dot(
                [d[0], d[1], 0.],
                [b.center[0] - a.center[0], b.center[1] - a.center[1], 0.],
            ) <= 0.
        {
            return Err(unsupported(
                "branch mouths need at least twice the junction radius and an exactly radial forward first span",
            ));
        }
        for pair in arm.stations.windows(2) {
            unit2(delta(pair[1].center, pair[0].center))?;
        }
        for triple in arm.stations.windows(3) {
            let a = unit2(delta(triple[1].center, triple[0].center))?;
            let b = unit2(delta(triple[2].center, triple[1].center))?;
            if a[0] * b[0] + a[1] * b[1] <= 0. {
                return Err(unsupported(
                    "adjacent branch centerline directions must have positive dot",
                ));
            }
        }
        ordered.push((d[1].atan2(d[0]), i));
    }
    ordered.sort_by(|a, b| a.0.total_cmp(&b.0));
    for i in 0..3 {
        let a = directions[ordered[i].1];
        let b = directions[ordered[(i + 1) % 3].1];
        if a[0] * b[1] - a[1] * b[0] <= 0. {
            return Err(unsupported(
                "branch rays must form three distinct sectors each strictly below 180 degrees",
            ));
        }
    }
    let mut out = Builder {
        mesh: source.clone(),
        ideal: BTreeMap::new(),
        roles: BTreeMap::new(),
        all: Vec::new(),
    };
    let u = out.vertex([p.junction[0], p.junction[1] + radius, p.junction[2]])?;
    let v = out.vertex([p.junction[0], p.junction[1] - radius, p.junction[2]])?;
    let m = n / 2;
    let mut seams = Vec::new();
    for k in 0..3 {
        let a = directions[ordered[k].1];
        let b = directions[ordered[(k + 1) % 3].1];
        let d = unit2([a[0] + b[0], a[1] + b[1]])?;
        let mut seam = vec![u];
        for j in 1..m {
            let theta = std::f64::consts::PI * j as f64 / m as f64;
            let (s, c) = theta.sin_cos();
            seam.push(out.vertex([
                p.junction[0] + d[0] * radius * s,
                p.junction[1] + radius * c,
                p.junction[2] + d[1] * radius * s,
            ])?);
        }
        seam.push(v);
        seams.push(seam);
    }
    let mut station_roles = BTreeMap::new();
    let mut tip_vertices = Vec::new();
    let mut root_vertices = Vec::new();
    for k in 0..3 {
        let arm_index = ordered[k].1;
        let arm = &p.arms[arm_index];
        let role = if arm_index == 0 {
            "trunk".to_string()
        } else {
            format!("branch_{}", arm_index - 1)
        };
        let mut central = seams[k].clone();
        central.extend(seams[(k + 2) % 3][1..m].iter().rev().copied());
        let mouth = ring_positions(
            [
                arm.stations[0].center[0],
                p.junction[1],
                arm.stations[0].center[1],
            ],
            directions[arm_index],
            radius,
            n,
        );
        let mut previous = central.clone();
        for step in 1..=steps {
            let t = step as f64 / steps as f64;
            let positions = if step == steps {
                mouth.clone()
            } else {
                (0..n)
                    .map(|j| {
                        let a = out.ideal[&central[j]];
                        std::array::from_fn(|i| a[i] + t * (mouth[j][i] - a[i]))
                    })
                    .collect()
            };
            let ring = out.ring(positions)?;
            out.bridge(
                &previous,
                &ring,
                (step - 1) as f32 / steps as f32,
                step as f32 / steps as f32,
                "junction",
            )?;
            previous = ring;
        }
        station_roles.insert(format!("arm_{arm_index}.station_0"), previous.clone());
        let mut distance = 0.;
        for j in 1..arm.stations.len() {
            let s = &arm.stations[j];
            let tangent = if j + 1 == arm.stations.len() {
                unit2(delta(s.center, arm.stations[j - 1].center))?
            } else {
                unit2(delta(
                    arm.stations[j + 1].center,
                    arm.stations[j - 1].center,
                ))?
            };
            let ring = out.ring(ring_positions(
                [s.center[0], p.junction[1], s.center[1]],
                tangent,
                s.radius,
                n,
            ))?;
            let span = delta(s.center, arm.stations[j - 1].center);
            let next_distance = distance + span[0].hypot(span[1]);
            out.bridge(
                &previous,
                &ring,
                distance as f32,
                next_distance as f32,
                &role,
            )?;
            station_roles.insert(format!("arm_{arm_index}.station_{j}"), ring.clone());
            previous = ring;
            distance = next_distance;
        }
        let tip = arm.stations.last().unwrap();
        let cap_center = out.vertex([tip.center[0], p.junction[1], tip.center[1]])?;
        let cap_role = if arm_index == 0 { "root" } else { "tips" };
        for j in 0..n {
            out.face(
                vec![previous[j], previous[(j + 1) % n], cap_center],
                vec![[0., 0.], [1., 0.], [0.5, 1.]],
                cap_role,
            )?;
        }
        if arm_index == 0 {
            root_vertices.extend(previous);
        } else {
            tip_vertices.extend(previous);
        }
    }
    for id in &out.all {
        out.mesh.faces.get_mut(id).unwrap().material = p.material;
    }
    if out.mesh.vertices.len() > 16384 || out.mesh.faces.len() > 16384 {
        return Err(unsupported(
            "branch network output budget is 16384 vertices/faces",
        ));
    }
    // The authored surface and represented surface are both audited, without
    // snapping controls or accepting coincident but unwelded seams.
    let mut feature = f64::INFINITY;
    for id in &out.all {
        let vs = &out.mesh.faces[id].vertices;
        let q = vs.iter().map(|v| out.ideal[v]).collect::<Vec<_>>();
        let ab: [f64; 3] = std::array::from_fn(|i| q[1][i] - q[0][i]);
        let ac: [f64; 3] = std::array::from_fn(|i| q[2][i] - q[0][i]);
        let normal = cross(ab, ac);
        let area = normal[0].hypot(normal[1]).hypot(normal[2]);
        for i in 0..3 {
            let d: [f64; 3] = std::array::from_fn(|k| q[(i + 1) % 3][k] - q[i][k]);
            feature = feature.min(area / d[0].hypot(d[1]).hypot(d[2]));
        }
    }
    if !feature.is_finite() || feature <= 0. {
        return Err(unsupported(
            "branch authored triangle altitudes must be positive",
        ));
    }
    let mut represented = BTreeSet::new();
    for (&id, &q) in &out.ideal {
        let actual = q.map(|x| x as f32);
        let bits = actual.map(|x| if x == 0. { 0 } else { x.to_bits() });
        if actual.iter().any(|x| !x.is_finite()) || !represented.insert(bits) {
            return Err(unsupported(
                "branch generated vertices collapse at represented precision",
            ));
        }
        out.mesh.vertices.insert(id, actual);
    }
    rebuild_edges(&mut out.mesh)?;
    spatial::reject_intersections_with_positions(&out.mesh, &out.ideal)?;
    for id in &out.all {
        let f = &out.mesh.faces[id];
        let a = f.vertices.iter().map(|v| out.ideal[v]).collect::<Vec<_>>();
        let b = f
            .vertices
            .iter()
            .map(|v| out.mesh.vertices[v].map(f64::from))
            .collect::<Vec<_>>();
        let normal = |q: &[[f64; 3]]| {
            cross(
                std::array::from_fn(|i| q[1][i] - q[0][i]),
                std::array::from_fn(|i| q[2][i] - q[0][i]),
            )
        };
        let old = normal(&a);
        let new = normal(&b);
        if dot(old, new) <= 0. {
            return Err(unsupported(
                "branch triangle collapses or reverses at represented precision",
            ));
        }
    }
    let mut incidence = BTreeMap::<[VertexId; 2], (usize, i32)>::new();
    for id in &out.all {
        let vs = &out.mesh.faces[id].vertices;
        for i in 0..vs.len() {
            let a = vs[i];
            let b = vs[(i + 1) % vs.len()];
            let e = incidence.entry(key([a, b])).or_default();
            e.0 += 1;
            e.1 += if a < b { 1 } else { -1 };
        }
    }
    if incidence.values().any(|&x| x != (2, 0)) {
        return Err(invalid(
            "branch network must be a closed consistently oriented shared-topology solid",
        ));
    }
    out.roles.insert("faces".into(), out.all);
    let mut plan = detail_plan::finish(source, out.mesh, out.roles, BTreeMap::new())?;
    for recipe in &mut plan.positions {
        if source.vertices.contains_key(&recipe.vertex) {
            *recipe = copy_recipe(recipe.vertex);
        }
    }
    plan.vertex_roles = station_roles;
    plan.vertex_roles.insert("root".into(), root_vertices);
    plan.vertex_roles.insert("tips".into(), tip_vertices);
    plan.vertex_roles.insert("junction_ends".into(), vec![u, v]);
    for (i, seam) in seams.iter().enumerate() {
        let pairs = seam.windows(2).map(|w| key([w[0], w[1]])).collect();
        boundary_extrude::install_edge_role(&mut plan, &format!("junction_seam_{i}"), &pairs);
    }
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> BranchNetworkParams {
        let arm = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| BranchNetworkArm {
            stations: vec![
                BranchNetworkStation {
                    center: a,
                    radius: 0.25,
                },
                BranchNetworkStation {
                    center: b,
                    radius: 0.2,
                },
                BranchNetworkStation {
                    center: c,
                    radius: 0.1,
                },
            ],
        };
        BranchNetworkParams {
            junction: [0., 0., 3.],
            junction_radius: 0.25,
            collar_segments: 3,
            radial_segments: 8,
            arms: [
                arm([0., 2.], [0., 1.], [0.15, 0.25]),
                arm([1., 4.], [2., 5.], [2.7, 6.2]),
                arm([-1., 4.], [-2., 5.], [-2.7, 6.]),
            ],
            material: 9,
        }
    }
    fn volume(mesh: &PolyMesh, faces: &[FaceId]) -> f64 {
        faces
            .iter()
            .map(|id| {
                let f = &mesh.faces[id];
                let a = mesh.vertices[&f.vertices[0]].map(f64::from);
                (1..f.vertices.len() - 1)
                    .map(|i| {
                        let b = mesh.vertices[&f.vertices[i]].map(f64::from);
                        let c = mesh.vertices[&f.vertices[i + 1]].map(f64::from);
                        dot(a, cross(b, c)) / 6.
                    })
                    .sum::<f64>()
            })
            .sum()
    }
    #[test]
    fn capped_y_is_shared_connected_positive_and_regenerates() {
        for change in [false, true] {
            let mut p = fixture();
            if change {
                p.arms[1].stations[2].center = [3., 6.];
                p.arms[1].stations[2].radius = 0.08;
            }
            let out = plan(&PolyMesh::default(), &p).unwrap();
            assert!(volume(&out.topology, &out.output_roles["faces"]) > 0.);
            assert!(!out.output_roles["junction"].is_empty());
            assert_eq!(out.output_roles["root"].len(), 8);
            assert_eq!(out.output_roles["tips"].len(), 16);
            assert_eq!(out.edge_roles["junction_seam_0"].len(), 4);
            let mut seen = BTreeSet::new();
            let mut todo = vec![out.output_roles["faces"][0]];
            while let Some(f) = todo.pop() {
                if !seen.insert(f) {
                    continue;
                }
                let vs = &out.topology.faces[&f].vertices;
                for (&id, face) in &out.topology.faces {
                    if face.vertices.iter().any(|v| vs.contains(v)) {
                        todo.push(id);
                    }
                }
            }
            assert_eq!(seen.len(), out.topology.faces.len());
            assert_eq!(
                out.topology.vertices.len() as isize - out.topology.edges.len() as isize
                    + out.topology.faces.len() as isize,
                2
            );
        }
    }
    #[test]
    fn straight_arm_length_delta_matches_polygon_frustum_volume() {
        let mut a = fixture();
        for arm in &mut a.arms {
            let first = arm.stations[0].center;
            let d = unit2(delta(first, [0., 3.])).unwrap();
            arm.stations[2].center = [first[0] + 3. * d[0], first[1] + 3. * d[1]];
        }
        let before = plan(&PolyMesh::default(), &a).unwrap();
        let mut b = a.clone();
        let first = b.arms[0].stations[0].center;
        let d = unit2(delta(first, [0., 3.])).unwrap();
        b.arms[0].stations[2].center = [first[0] + 4. * d[0], first[1] + 4. * d[1]];
        let after = plan(&PolyMesh::default(), &b).unwrap();
        let n = f64::from(a.radial_segments);
        let expected = n / 2.
            * (std::f64::consts::TAU / n).sin()
            * (0.2f64.powi(2) + 0.2 * 0.1 + 0.1f64.powi(2))
            / 3.;
        let change = volume(&after.topology, &after.output_roles["faces"])
            - volume(&before.topology, &before.output_roles["faces"]);
        assert!((change - expected).abs() < 1e-6, "{change} vs {expected}");
    }
    #[test]
    fn invalid_controls_and_folded_paths_reject() {
        let mut p = fixture();
        p.arms[1].stations[1].radius = 0.;
        assert!(plan(&PolyMesh::default(), &p).is_err());
        p = fixture();
        p.arms[1].stations[1].center = [1., 3.];
        assert!(plan(&PolyMesh::default(), &p).is_err());
        p = fixture();
        p.arms[1].stations.extend([
            BranchNetworkStation {
                center: [2., 7.],
                radius: 0.1,
            },
            BranchNetworkStation {
                center: [0., 8.],
                radius: 0.1,
            },
            BranchNetworkStation {
                center: [-2.7, 6.],
                radius: 0.1,
            },
        ]);
        assert!(plan(&PolyMesh::default(), &p).is_err());
        p = fixture();
        p.junction[0] += 1e10;
        for arm in &mut p.arms {
            for s in &mut arm.stations {
                s.center[0] += 1e10;
            }
        }
        assert!(plan(&PolyMesh::default(), &p).is_err());
        p = fixture();
        p.junction_radius = 0.;
        assert!(plan(&PolyMesh::default(), &p).is_err());
        p = fixture();
        p.arms[1].stations[2].center = [-2., 1.];
        assert!(plan(&PolyMesh::default(), &p).is_err());
    }
    #[test]
    fn appending_preserves_source_geometry_and_fields() {
        let mut base = plan(&PolyMesh::default(), &fixture()).unwrap().topology;
        let face = *base.faces.keys().next().unwrap();
        let corners = base.faces[&face].vertices.len();
        base.faces.get_mut(&face).unwrap().material = 77;
        base.game_attributes
            .uv1
            .insert(face, vec![[0.25, 0.75]; corners]);
        base.game_attributes
            .colors
            .insert(face, vec![[0.1, 0.2, 0.3, 1.]; corners]);
        let edge = *base.edges.keys().next().unwrap();
        base.edges.get_mut(&edge).unwrap().crease = 1.;
        base.edges.get_mut(&edge).unwrap().seam = true;
        let mut p = fixture();
        p.junction[0] = 20.;
        for a in &mut p.arms {
            for s in &mut a.stations {
                s.center[0] += 20.;
            }
        }
        let out = plan(&base, &p).unwrap();
        for (v, q) in &base.vertices {
            assert_eq!(out.topology.vertices[v], *q);
        }
        for (f, q) in &base.faces {
            assert_eq!(out.topology.faces[f], *q);
        }
        assert_eq!(out.topology.game_attributes, base.game_attributes);
        for (id, edge) in &base.edges {
            assert_eq!(out.topology.edges[id], *edge);
        }
        assert!(
            out.positions
                .iter()
                .filter(|r| base.vertices.contains_key(&r.vertex))
                .all(|r| *r == copy_recipe(r.vertex))
        );
    }
}
