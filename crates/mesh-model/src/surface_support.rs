//! Read-only rigid placement over an explicit finite set of local support points.
//! A passing report certifies only these samples, never a continuous footprint.
use super::*;
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SupportOrientation {
    Upright,
    AlignSurface,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SurfaceSupportParams {
    pub points: Vec<[f64; 3]>,
    pub xy: [f64; 2],
    /// Radians about world Z.
    pub yaw: f64,
    pub orientation: SupportOrientation,
    pub embedding: f64,
    pub max_gap: f64,
    pub max_distance: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct SupportContact {
    pub index: usize,
    pub point: [f64; 3],
    pub terrain_point: [f64; 3],
    pub gap: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct SurfaceSupportReport {
    /// Rigid local axes rounded at the ordinary f32 boundary, stored as columns.
    pub axes: [[f64; 3]; 3],
    pub translation: [f64; 3],
    pub contacts: Vec<SupportContact>,
    pub passed: bool,
    pub diagnostics: Vec<String>,
    pub sampled_scope: bool,
}
fn unit64(v: [f64; 3]) -> Result<[f64; 3], ModelError> {
    let l = v.iter().map(|x| x * x).sum::<f64>().sqrt();
    if l <= 1e-12 || !l.is_finite() {
        return Err(unsupported("support frame is degenerate"));
    }
    Ok(v.map(|x| x / l))
}
fn cross64(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
pub fn inspect(
    source: &PolyMesh,
    faces: &[FaceId],
    p: &SurfaceSupportParams,
) -> Result<SurfaceSupportReport, ModelError> {
    if p.points.len() < 3
        || p.points.len() > 256
        || p.points
            .iter()
            .flatten()
            .chain(p.xy.iter())
            .any(|x| !x.is_finite())
        || ![p.yaw, p.embedding, p.max_gap, p.max_distance]
            .iter()
            .all(|x| x.is_finite())
        || p.embedding < 0.
        || p.max_gap < 0.
        || p.max_distance <= 0.
        || p.max_distance > 1e6
    {
        return Err(invalid(
            "surface support requires 3..256 finite local points and finite nonnegative embedding/gap, distance in (0,1e6]",
        ));
    }
    let ts = terrain_strip::terrain(source, faces)?;
    let (s, c) = p.yaw.sin_cos();
    let upright = [[c, s, 0.], [-s, c, 0.], [0., 0., 1.]];
    let transform = |axes: [[f64; 3]; 3], v: [f64; 3]| {
        std::array::from_fn::<_, 3, _>(|i| {
            axes[0][i] * v[0] + axes[1][i] * v[1] + axes[2][i] * v[2]
        })
    };
    let axes = match p.orientation {
        SupportOrientation::Upright => upright,
        SupportOrientation::AlignSurface => {
            let mut normal = [0.; 3];
            for &v in &p.points {
                let v = transform(upright, v);
                let (_, n) = terrain_strip::sample([p.xy[0] + v[0], p.xy[1] + v[1]], &ts)?;
                let n = unit64(n)?;
                for i in 0..3 {
                    normal[i] += n[i];
                }
            }
            let z = unit64(normal)?;
            let y = unit64(cross64(z, upright[0]))?;
            let x = unit64(cross64(y, z))?;
            [x, y, z]
        }
    };
    // The authored target domain must succeed before representation changes it.
    // In particular an XY station just outside a boundary may not round onto it.
    for &v in &p.points {
        let v = transform(axes, v);
        terrain_strip::sample([p.xy[0] + v[0], p.xy[1] + v[1]], &ts)?;
    }
    let axes = axes.map(|a| a.map(|x| f64::from(x as f32)));
    let xy = p.xy.map(|x| f64::from(x as f32));
    // Query again at the FINAL represented oriented XY supports. Only translation along Z remains.
    let mut samples = Vec::new();
    let mut lift = f64::NEG_INFINITY;
    for &v in &p.points {
        let v = transform(axes, v);
        let xy = [xy[0] + v[0], xy[1] + v[1]];
        let (z, _) = terrain_strip::sample(xy, &ts)?;
        lift = lift.max(z - v[2]);
        samples.push((v, xy, z));
    }
    lift -= p.embedding;
    let represented_lift = lift as f32;
    let lift = f64::from(if f64::from(represented_lift) < lift {
        represented_lift.next_up()
    } else {
        represented_lift
    });
    let translation = [xy[0], xy[1], lift];
    if translation
        .iter()
        .chain(axes.iter().flatten())
        .any(|v| !v.is_finite())
    {
        return Err(unsupported(
            "support frame exceeds ordinary represented coordinates",
        ));
    }
    let contacts = samples
        .into_iter()
        .enumerate()
        .map(|(index, (v, xy, z))| {
            let point = [xy[0], xy[1], v[2] + lift];
            SupportContact {
                index,
                point,
                terrain_point: [xy[0], xy[1], z],
                gap: point[2] - z,
            }
        })
        .collect::<Vec<_>>();
    let mut diagnostics = Vec::new();
    if contacts.iter().any(|c| c.gap + p.embedding > p.max_gap) {
        diagnostics.push("sample support gap exceeds max_gap".into());
    }
    if contacts.iter().any(|c| c.gap.abs() > p.max_distance) {
        diagnostics.push("sample vertical support distance exceeds max_distance".into());
    }
    Ok(SurfaceSupportReport {
        axes,
        translation,
        contacts,
        passed: diagnostics.is_empty(),
        diagnostics,
        sampled_scope: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn plane() -> PolyMesh {
        let mut m = PolyMesh::default();
        let v = [
            [-3., -3., -1.5],
            [3., -3., 1.5],
            [3., 3., 1.5],
            [-3., 3., -1.5],
        ]
        .map(|p| add_vertex(&mut m, p).unwrap());
        for vertices in [vec![v[0], v[1], v[2]], vec![v[0], v[2], v[3]]] {
            add_face(&mut m, vertices, vec![[0., 0.]; 3], 0).unwrap();
        }
        rebuild_edges(&mut m).unwrap();
        m
    }
    #[test]
    fn inspector_rejects_tiny_terrain_outside_support() {
        let mut m = PolyMesh::default();
        let vertices =
            [[0., 0., 0.], [2e-6, 0., 0.], [0., 2e-6, 0.]].map(|p| add_vertex(&mut m, p).unwrap());
        add_face(&mut m, vertices.to_vec(), vec![[0., 0.]; 3], 0).unwrap();
        rebuild_edges(&mut m).unwrap();
        let faces = m.faces.keys().copied().collect::<Vec<_>>();
        let p = SurfaceSupportParams {
            points: vec![[-1e-6, 1e-6, 0.], [0., 0., 0.], [1e-6, 0., 0.]],
            xy: [0., 0.],
            yaw: 0.,
            orientation: SupportOrientation::Upright,
            embedding: 0.,
            max_gap: 1.,
            max_distance: 10.,
        };
        assert!(inspect(&m, &faces, &p).is_err());
    }
    #[test]
    fn inspector_preserves_authored_xy_outside_boundary_and_rejects_overflow() {
        let mut m = PolyMesh::default();
        let vertices = [[0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [0., 1., 0.]]
            .map(|p| add_vertex(&mut m, p).unwrap());
        for vs in [
            vec![vertices[0], vertices[1], vertices[2]],
            vec![vertices[0], vertices[2], vertices[3]],
        ] {
            add_face(&mut m, vs, vec![[0., 0.]; 3], 0).unwrap();
        }
        rebuild_edges(&mut m).unwrap();
        let faces = m.faces.keys().copied().collect::<Vec<_>>();
        let mut p = SurfaceSupportParams {
            points: vec![[0., 0.25, 0.], [0., 0.5, 0.], [-0.25, 0.75, 0.]],
            xy: [1. + f64::EPSILON, 0.],
            yaw: 0.,
            orientation: SupportOrientation::Upright,
            embedding: 0.,
            max_gap: 1.,
            max_distance: 10.,
        };
        assert!(inspect(&m, &faces, &p).is_err());
        p.xy = [0., 0.];
        p.points = vec![[f64::MAX, f64::MAX, 0.]; 3];
        p.yaw = -std::f64::consts::FRAC_PI_4;
        assert!(inspect(&m, &faces, &p).is_err());
    }
    #[test]
    fn aligned_support_is_rigid_and_final_samples_touch() {
        let m = plane();
        let f = m.faces.keys().copied().collect::<Vec<_>>();
        let p = SurfaceSupportParams {
            points: vec![[-1., -1., 0.], [1., -1., 0.], [1., 1., 0.], [-1., 1., 0.]],
            xy: [0., 0.],
            yaw: 0.,
            orientation: SupportOrientation::AlignSurface,
            embedding: 0.,
            max_gap: 1e-6,
            max_distance: 10.,
        };
        let r = inspect(&m, &f, &p).unwrap();
        assert!(r.passed);
        for a in r.axes {
            assert!((a.iter().map(|x| x * x).sum::<f64>() - 1.).abs() < 1e-6);
        }
        assert!(r.contacts.iter().all(|c| c.gap.abs() < 1e-6));
        let mut upright = p.clone();
        upright.orientation = SupportOrientation::Upright;
        assert!(!inspect(&m, &f, &upright).unwrap().passed);
        upright.xy = [20., 0.];
        assert!(inspect(&m, &f, &upright).is_err());
    }
}
