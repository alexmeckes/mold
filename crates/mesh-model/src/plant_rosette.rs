//! One open disk: a polygonal base with blades welded along shared root edges.
use super::*;
use crate::leaf_blade::{Sheet, minus, plus, times, unit};
use std::f64::consts::{FRAC_PI_2, FRAC_PI_3, TAU};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RosetteBlade {
    pub angle: f64,
    /// Angular half-width of the blade root, in radians.
    pub spread: f64,
    pub lean: f64,
    pub height: f64,
    pub curl: f64,
    /// Full width at the middle station; the final station is pointed.
    pub width: f64,
    pub camber: f64,
    pub twist: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlantRosetteParams {
    pub origin: [f64; 3],
    pub base_radius: f64,
    pub segments: u32,
    pub blades: Vec<RosetteBlade>,
    pub material: u32,
}
struct Builder {
    sheet: Sheet,
    ideal: BTreeMap<VertexId, [f64; 3]>,
}
impl Builder {
    fn vertex(&mut self, p: [f64; 3]) -> Result<VertexId, ModelError> {
        let id = self.sheet.vertex(p)?;
        self.ideal.insert(id, p);
        Ok(id)
    }
    fn triangle(
        &mut self,
        ids: [VertexId; 3],
        uv: [[f32; 2]; 3],
        role: &str,
        normal: [f64; 3],
    ) -> Result<FaceId, ModelError> {
        let p = ids.map(|id| self.ideal[&id]);
        let actual = cross(minus(p[1], p[0]), minus(p[2], p[0]));
        if !dot(actual, normal).is_finite() || dot(actual, normal) <= 0. {
            return Err(unsupported(
                "rosette triangle folds against its authored local sheet orientation",
            ));
        }
        self.sheet.triangle(ids, uv, role)
    }
}
fn frame(b: &RosetteBlade, t: f64) -> Result<([f64; 3], [f64; 3]), ModelError> {
    let a = b.angle.rem_euclid(TAU);
    let radial = [a.cos(), a.sin(), 0.];
    let transverse = [-a.sin(), a.cos(), 0.];
    let tangent = unit(plus(
        times(radial, b.lean + 2. * b.curl * t),
        [0., 0., b.height],
    ))?;
    let normal = cross(tangent, transverse);
    let width = plus(
        times(transverse, (b.twist * t).cos()),
        times(normal, (b.twist * t).sin()),
    );
    Ok((width, cross(tangent, width)))
}
pub(crate) fn plan(source: &PolyMesh, p: &PlantRosetteParams) -> Result<OperationPlan, ModelError> {
    if p.origin.iter().any(|v| !v.is_finite())
        || !p.base_radius.is_finite()
        || p.base_radius <= 0.
        || !(2..=32).contains(&p.segments)
        || !p.segments.is_multiple_of(2)
        || !(2..=16).contains(&p.blades.len())
    {
        return Err(invalid(
            "rosette requires finite origin, positive base radius, even 2..32 segments and 2..16 blades",
        ));
    }
    for b in &p.blades {
        if ![
            b.angle, b.spread, b.lean, b.height, b.curl, b.width, b.camber, b.twist,
        ]
        .iter()
        .all(|v| v.is_finite())
            || b.spread <= 0.
            || b.spread >= FRAC_PI_2
            || b.lean <= 0.
            || b.lean + 2. * b.curl <= 0.
            || b.height <= 0.
            || b.width <= 0.
            || b.camber.abs() > b.width / 2.
            || b.twist.abs() > FRAC_PI_3
        {
            return Err(invalid(
                "rosette blades need positive spread<pi/2, lean/height/width, positive radial tangent throughout, |camber|<=width/2 and |twist|<=pi/3",
            ));
        }
    }
    let mut ordered = p.blades.iter().enumerate().collect::<Vec<_>>();
    ordered.sort_by(|a, b| {
        a.1.angle
            .rem_euclid(TAU)
            .total_cmp(&b.1.angle.rem_euclid(TAU))
    });
    for i in 0..ordered.len() {
        let a = ordered[i].1;
        let b = ordered[(i + 1) % ordered.len()].1;
        let gap = (b.angle.rem_euclid(TAU) - a.angle.rem_euclid(TAU)).rem_euclid(TAU);
        if gap <= a.spread + b.spread {
            return Err(unsupported(
                "rosette blade root sectors must be strictly separated",
            ));
        }
    }
    let mut out = Builder {
        sheet: Sheet::new(source, p.material),
        ideal: BTreeMap::new(),
    };
    let center = out.vertex(p.origin)?;
    let mut boundary = Vec::new();
    let mut roots = BTreeMap::new();
    for &(i, b) in &ordered {
        let a = b.angle.rem_euclid(TAU);
        let radial = [a.cos(), a.sin(), 0.];
        let transverse = [-a.sin(), a.cos(), 0.];
        let middle = plus(p.origin, times(radial, p.base_radius * b.spread.cos()));
        let half = p.base_radius * b.spread.sin();
        let root = [
            out.vertex(minus(middle, times(transverse, half)))?,
            out.vertex(middle)?,
            out.vertex(plus(middle, times(transverse, half)))?,
        ];
        boundary.extend(root);
        roots.insert(i, root);
    }
    for i in 0..boundary.len() {
        let ids = [center, boundary[i], boundary[(i + 1) % boundary.len()]];
        let uv = ids.map(|id| {
            let q = out.ideal[&id];
            [(q[0] - p.origin[0]) as f32, (q[1] - p.origin[1]) as f32]
        });
        out.triangle(ids, uv, "base", [0., 0., 1.])?;
    }
    let mut attachments = BTreeSet::new();
    let mut tips = Vec::new();
    for (index, b) in p.blades.iter().enumerate() {
        let role = format!("blade_{index}");
        let mut blade_faces = Vec::new();
        let mut tip_faces = Vec::new();
        let a = b.angle.rem_euclid(TAU);
        let radial = [a.cos(), a.sin(), 0.];
        let root_distance = p.base_radius * b.spread.cos();
        let root_width = 2. * p.base_radius * b.spread.sin();
        let mut previous = roots[&index].to_vec();
        attachments.insert(key([previous[0], previous[1]]));
        attachments.insert(key([previous[1], previous[2]]));
        for j in 1..=p.segments {
            let t = j as f64 / p.segments as f64;
            let position = plus(
                p.origin,
                plus(
                    times(radial, root_distance + b.lean * t + b.curl * t * t),
                    [0., 0., b.height * t],
                ),
            );
            let (width_axis, normal) = frame(b, t)?;
            let mut current = Vec::new();
            if j == p.segments {
                current.push(out.vertex(position)?);
                tips.push(current[0]);
            } else {
                let width = if t <= 0.5 {
                    root_width + (b.width - root_width) * 2. * t
                } else {
                    b.width * 2. * (1. - t)
                };
                for s in [-0.5, 0., 0.5] {
                    let ridge = if s == 0. {
                        b.camber * (std::f64::consts::PI * t).sin()
                    } else {
                        0.
                    };
                    current.push(out.vertex(plus(
                        position,
                        plus(times(width_axis, width * s), times(normal, ridge)),
                    ))?);
                }
            }
            let (_, reference) = frame(b, (j as f64 - 0.5) / p.segments as f64)?;
            for k in 0..2 {
                let u = k as f32 / 2.;
                let u1 = (k + 1) as f32 / 2.;
                let v = (j - 1) as f32 / p.segments as f32;
                let v1 = j as f32 / p.segments as f32;
                if current.len() == 1 {
                    let id = out.triangle(
                        [previous[k + 1], previous[k], current[0]],
                        [[u1, v], [u, v], [0.5, v1]],
                        &role,
                        reference,
                    )?;
                    blade_faces.push(id);
                    tip_faces.push(id);
                } else {
                    blade_faces.push(out.triangle(
                        [previous[k + 1], previous[k], current[k]],
                        [[u1, v], [u, v], [u, v1]],
                        &role,
                        reference,
                    )?);
                    blade_faces.push(out.triangle(
                        [previous[k + 1], current[k], current[k + 1]],
                        [[u1, v], [u, v1], [u1, v1]],
                        &role,
                        reference,
                    )?);
                }
            }
            previous = current;
        }
        out.sheet
            .roles
            .entry("blades".into())
            .or_default()
            .extend(blade_faces);
        out.sheet
            .roles
            .entry("tips".into())
            .or_default()
            .extend(tip_faces);
    }
    rebuild_edges(&mut out.sheet.mesh)?;
    spatial::reject_intersections_with_positions(&out.sheet.mesh, &out.ideal)?;
    for edge in out.sheet.mesh.edges.values_mut() {
        if attachments.contains(&key(edge.vertices)) {
            edge.seam = true;
        }
    }
    let mut plan = detail_plan::finish(source, out.sheet.mesh, out.sheet.roles, BTreeMap::new())?;
    boundary_extrude::install_edge_role(&mut plan, "attachments", &attachments);
    plan.vertex_roles.insert("tips".into(), tips);
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn params() -> PlantRosetteParams {
        PlantRosetteParams {
            origin: [0.; 3],
            base_radius: 0.08,
            segments: 6,
            blades: (0..3)
                .map(|i| RosetteBlade {
                    angle: TAU * i as f64 / 3.,
                    spread: 0.15,
                    lean: 0.35,
                    height: 0.7,
                    curl: 0.05,
                    width: 0.12,
                    camber: 0.015,
                    twist: 0.1,
                })
                .collect(),
            material: 4,
        }
    }
    fn audit(p: &PlantRosetteParams) -> OperationPlan {
        let out = plan(&PolyMesh::default(), p).unwrap();
        let m = &out.topology;
        let b = p.blades.len();
        let s = p.segments as usize;
        assert_eq!(m.vertices.len(), 1 + b * (3 * s + 1));
        assert_eq!(m.faces.len(), b * (4 * s + 1));
        let mut edges = BTreeMap::<[VertexId; 2], Vec<[VertexId; 2]>>::new();
        for f in m.faces.values() {
            assert_eq!(f.material, p.material);
            assert_eq!(f.vertices.len(), 3);
            for i in 0..3 {
                let e = [f.vertices[i], f.vertices[(i + 1) % 3]];
                edges.entry(key(e)).or_default().push(e);
            }
        }
        assert_eq!(m.vertices.len() + m.faces.len(), edges.len() + 1);
        assert_eq!(
            edges.values().filter(|e| e.len() == 1).count(),
            b * (2 * s + 1)
        );
        assert!(
            edges
                .values()
                .all(|e| e.len() == 1 || e.len() == 2 && e[0] == [e[1][1], e[1][0]])
        );
        for id in &out.edge_roles["attachments"] {
            let e = &m.edges[id];
            assert_eq!(edges[&key(e.vertices)].len(), 2);
            assert!(e.seam);
        }
        assert_eq!(out.edge_roles["attachments"].len(), 2 * b);
        assert_eq!(out.vertex_roles["tips"].len(), b);
        out
    }
    #[test]
    fn connected_rosette_disk_authored_tips_and_widths() {
        let p = params();
        let out = audit(&p);
        for (i, id) in out.vertex_roles["tips"].iter().enumerate() {
            let b = &p.blades[i];
            let q = out.topology.vertices[id];
            let radius = p.base_radius * b.spread.cos() + b.lean + b.curl;
            assert!((q[0] as f64 - radius * b.angle.cos()).abs() < 1e-6);
            assert!((q[1] as f64 - radius * b.angle.sin()).abs() < 1e-6);
            assert_eq!(q[2], b.height as f32);
        }
        assert_eq!(out.output_roles["base"].len(), 9);
    }
    #[test]
    fn grass_and_broad_rosettes_regenerate_and_preserve_source() {
        let p = params();
        let source = audit(&p).topology;
        let mut q = p.clone();
        q.origin = [3., 0., 0.];
        q.segments = 8;
        for b in &mut q.blades {
            b.width = 0.04;
            b.height = 1.;
            b.lean = 0.2;
            b.curl = -0.03;
            b.twist = -0.15;
        }
        let out = plan(&source, &q).unwrap();
        for (id, v) in &source.vertices {
            assert_eq!(out.topology.vertices[id], *v);
        }
        for (id, f) in &source.faces {
            assert_eq!(out.topology.faces[id], *f);
        }
        for b in &mut q.blades {
            b.width = 0.2;
            b.lean = 0.7;
            b.height = 0.4;
        }
        audit(&PlantRosetteParams {
            origin: [0.; 3],
            ..q
        });
    }
    #[test]
    fn maximum_sampling_remains_a_single_disk() {
        let mut p = params();
        p.segments = 32;
        p.blades = (0..16)
            .map(|i| RosetteBlade {
                angle: TAU * i as f64 / 16.,
                spread: 0.08,
                width: 0.02,
                camber: 0.001,
                twist: 0.,
                ..p.blades[0].clone()
            })
            .collect();
        audit(&p);
    }
    #[test]
    fn rotation_covariance() {
        let p = params();
        let a = audit(&p).topology;
        let mut q = p.clone();
        for b in &mut q.blades {
            b.angle += FRAC_PI_2;
        }
        let b = audit(&q).topology;
        for v in a.vertices.values() {
            assert!(
                b.vertices.values().any(|w| (w[0] + v[1]).abs() < 1e-6
                    && (w[1] - v[0]).abs() < 1e-6
                    && w[2] == v[2])
            );
        }
    }
    #[test]
    fn rejects_invalid_sectors_folds_and_collapses() {
        for k in 0..8 {
            let mut p = params();
            match k {
                0 => p.segments = 3,
                1 => p.blades[1].angle = p.blades[0].angle,
                2 => p.blades[0].curl = -1.,
                3 => p.blades[0].twist = 2.,
                4 => p.blades[0].height = 0.,
                5 => p.blades[0].camber = 1.,
                6 => p.origin = [1e15; 3],
                _ => p.blades[0].width = 0.,
            };
            assert!(plan(&PolyMesh::default(), &p).is_err());
        }
    }
}
