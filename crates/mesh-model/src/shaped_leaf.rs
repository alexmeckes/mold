//! Explicit asymmetric sampled margins, including authored lobes and serrations.
use super::*;
use crate::leaf_blade::{LeafTip, Sheet, minus, plus, times, unit};
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShapedLeafStation {
    pub position: [f64; 3],
    /// Physical centerline-to-left-margin distance.
    pub left_width: f64,
    /// Physical centerline-to-right-margin distance.
    pub right_width: f64,
    pub camber: f64,
    /// Right-handed radians about the sampled tangent.
    pub twist: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LeafOutlineSample {
    /// Authored centerline span index, independent of generated IDs.
    pub span: u32,
    /// Strictly between zero and one along that span.
    pub fraction: f64,
    pub left_width: f64,
    pub right_width: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShapedLeafParams {
    pub stations: Vec<ShapedLeafStation>,
    #[serde(default)]
    pub outline: Vec<LeafOutlineSample>,
    pub up: [f64; 3],
    pub tip: LeafTip,
    pub material: u32,
}
struct Row {
    station: ShapedLeafStation,
    span: usize,
    outline: Option<usize>,
}
pub(crate) fn plan(source: &PolyMesh, p: &ShapedLeafParams) -> Result<OperationPlan, ModelError> {
    if !(2..=64).contains(&p.stations.len()) || p.outline.len() > 128 {
        return Err(invalid(
            "shaped leaf requires 2..64 centerline stations and at most 128 outline samples",
        ));
    }
    let n = p.stations.len();
    for (i, s) in p.stations.iter().enumerate() {
        if s.position
            .iter()
            .chain([&s.left_width, &s.right_width, &s.camber, &s.twist])
            .any(|v| !v.is_finite())
            || s.twist.abs() > 32. * std::f64::consts::PI
        {
            return Err(invalid(
                "shaped leaf stations must be finite with twist within +/-32pi",
            ));
        }
        if i == n - 1 && p.tip == LeafTip::Pointed {
            if s.left_width != 0. || s.right_width != 0. || s.camber != 0. {
                return Err(invalid(
                    "pointed shaped leaf final left/right widths and camber must be zero",
                ));
            }
        } else if s.left_width <= 0. || s.right_width <= 0. {
            return Err(invalid(
                "shaped leaf nonpoint sections require positive left and right widths",
            ));
        }
    }
    let mut samples = p.outline.iter().enumerate().collect::<Vec<_>>();
    for (_, s) in &samples {
        if s.span as usize >= n - 1
            || ![s.fraction, s.left_width, s.right_width]
                .iter()
                .all(|v| v.is_finite())
            || s.fraction <= 0.
            || s.fraction >= 1.
            || s.left_width <= 0.
            || s.right_width <= 0.
        {
            return Err(invalid(
                "outline samples require a valid span, interior finite fraction and positive physical margin widths",
            ));
        }
    }
    samples.sort_by(|(_, a), (_, b)| a.span.cmp(&b.span).then(a.fraction.total_cmp(&b.fraction)));
    if samples
        .windows(2)
        .any(|s| s[0].1.span == s[1].1.span && s[0].1.fraction == s[1].1.fraction)
    {
        return Err(invalid(
            "outline fractions must be unique within each authored span",
        ));
    }
    // Guard authored control spans before outline refinement can hide an abrupt turn/twist.
    let authored_tangents = p
        .stations
        .windows(2)
        .map(|s| unit(minus(s[1].position, s[0].position)))
        .collect::<Result<Vec<_>, _>>()?;
    if authored_tangents.windows(2).any(|s| dot(s[0], s[1]) <= 0.)
        || p.stations
            .windows(2)
            .any(|s| (s[1].twist - s[0].twist).abs() > std::f64::consts::FRAC_PI_2)
    {
        return Err(unsupported(
            "shaped leaf authored adjacent tangents require positive dot and twist changes at most pi/2",
        ));
    }
    let mut rows = vec![Row {
        station: p.stations[0].clone(),
        span: 0,
        outline: None,
    }];
    for span in 0..n - 1 {
        let a = &p.stations[span];
        let b = &p.stations[span + 1];
        for &(index, s) in samples.iter().filter(|(_, s)| s.span as usize == span) {
            let t = s.fraction;
            rows.push(Row {
                station: ShapedLeafStation {
                    position: std::array::from_fn(|k| {
                        a.position[k] + (b.position[k] - a.position[k]) * t
                    }),
                    left_width: s.left_width,
                    right_width: s.right_width,
                    camber: a.camber + (b.camber - a.camber) * t,
                    twist: a.twist + (b.twist - a.twist) * t,
                },
                span,
                outline: Some(index),
            });
        }
        rows.push(Row {
            station: b.clone(),
            span,
            outline: None,
        });
    }
    if p.tip == LeafTip::Rounded {
        let last = &p.stations[n - 1];
        let tangent = *authored_tangents.last().unwrap();
        let radius = (last.left_width + last.right_width) / 2.;
        for i in 1..=4 {
            let a = i as f64 * std::f64::consts::PI / 8.;
            let c = if i == 4 { 0. } else { a.cos() };
            rows.push(Row {
                station: ShapedLeafStation {
                    position: plus(last.position, times(tangent, radius * a.sin())),
                    left_width: last.left_width * c,
                    right_width: last.right_width * c,
                    camber: last.camber * c,
                    twist: last.twist,
                },
                span: n - 2,
                outline: None,
            });
        }
    }
    let mut distances = vec![0.];
    let mut tangents = Vec::new();
    for pair in rows.windows(2) {
        let delta = minus(pair[1].station.position, pair[0].station.position);
        tangents.push(unit(delta)?);
        distances.push(distances.last().unwrap() + delta[0].hypot(delta[1]).hypot(delta[2]));
    }
    if tangents.windows(2).any(|s| dot(s[0], s[1]) <= 0.) {
        return Err(unsupported(
            "shaped leaf sampled centerline folds or collapses",
        ));
    }
    let up = unit(p.up)?;
    if dot(tangents[0], up).abs() > 1. - 1e-8 {
        return Err(unsupported(
            "shaped leaf up must not be parallel to initial tangent",
        ));
    }
    let mut width = unit(cross(tangents[0], up))?;
    let mut sheet = Sheet::new(source, p.material);
    let mut ids = Vec::new();
    let mut center_u = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        let s = &row.station;
        let tangent = if i == 0 {
            tangents[0]
        } else if i == rows.len() - 1 {
            *tangents.last().unwrap()
        } else {
            unit(plus(tangents[i - 1], tangents[i]))?
        };
        width = unit(minus(width, times(tangent, dot(width, tangent))))?;
        let normal = unit(cross(width, tangent))?;
        let w = plus(times(width, s.twist.cos()), times(normal, -s.twist.sin()));
        let normal = unit(cross(w, tangent))?;
        if s.left_width == 0. && s.right_width == 0. {
            ids.push(vec![sheet.vertex(s.position)?]);
            center_u.push(0.5);
        } else {
            ids.push(vec![
                sheet.vertex(plus(s.position, times(w, -s.left_width)))?,
                sheet.vertex(plus(s.position, times(normal, s.camber)))?,
                sheet.vertex(plus(s.position, times(w, s.right_width)))?,
            ]);
            let u = (s.left_width / (s.left_width + s.right_width)) as f32;
            if !u.is_finite() || u <= 0. || u >= 1. {
                return Err(unsupported(
                    "shaped leaf asymmetric ridge UV collapses at represented f32 boundary",
                ));
            }
            center_u.push(u);
        }
    }
    for role in ["blade", "left", "right", "tip"] {
        sheet.roles.entry(role.into()).or_default();
    }
    let total = *distances.last().unwrap();
    for i in 0..ids.len() - 1 {
        let a = &ids[i];
        let b = &ids[i + 1];
        let v = (distances[i] / total) as f32;
        let v1 = (distances[i + 1] / total) as f32;
        if !v.is_finite() || !v1.is_finite() || v1 <= v {
            return Err(unsupported(
                "shaped leaf longitudinal UV interval collapses at represented f32 boundary",
            ));
        }
        let u = [0., center_u[i], 1.];
        let u1 = [0., center_u[i + 1], 1.];
        for j in 0..2 {
            let mut faces = Vec::new();
            if b.len() == 1 {
                faces.push(sheet.triangle(
                    [a[j], a[j + 1], b[0]],
                    [[u[j], v], [u[j + 1], v], [0.5, v1]],
                    "blade",
                )?);
            } else {
                faces.push(sheet.triangle(
                    [a[j], a[j + 1], b[j + 1]],
                    [[u[j], v], [u[j + 1], v], [u1[j + 1], v1]],
                    "blade",
                )?);
                faces.push(sheet.triangle(
                    [a[j], b[j + 1], b[j]],
                    [[u[j], v], [u1[j + 1], v1], [u1[j], v1]],
                    "blade",
                )?);
            }
            sheet
                .roles
                .get_mut(if j == 0 { "left" } else { "right" })
                .unwrap()
                .extend(&faces);
            sheet
                .roles
                .entry(format!("span.{}", rows[i + 1].span))
                .or_default()
                .extend(&faces);
            if let Some(index) = rows[i + 1].outline {
                sheet
                    .roles
                    .entry(format!("outline.{index}"))
                    .or_default()
                    .extend(&faces);
            }
            if i == ids.len() - 2 {
                sheet.roles.get_mut("tip").unwrap().extend(&faces);
            }
        }
    }
    sheet.finish(source)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn params() -> ShapedLeafParams {
        let station = |y, left_width, right_width| ShapedLeafStation {
            position: [0., y, 0.],
            left_width,
            right_width,
            camber: 0.,
            twist: 0.,
        };
        ShapedLeafParams {
            stations: vec![
                station(0., 0.2, 0.1),
                station(1., 0.5, 0.3),
                station(2., 0., 0.),
            ],
            outline: vec![
                LeafOutlineSample {
                    span: 0,
                    fraction: 0.25,
                    left_width: 0.4,
                    right_width: 0.15,
                },
                LeafOutlineSample {
                    span: 0,
                    fraction: 0.5,
                    left_width: 0.25,
                    right_width: 0.1,
                },
                LeafOutlineSample {
                    span: 0,
                    fraction: 0.75,
                    left_width: 0.6,
                    right_width: 0.35,
                },
                LeafOutlineSample {
                    span: 1,
                    fraction: 0.25,
                    left_width: 0.45,
                    right_width: 0.3,
                },
                LeafOutlineSample {
                    span: 1,
                    fraction: 0.5,
                    left_width: 0.2,
                    right_width: 0.15,
                },
                LeafOutlineSample {
                    span: 1,
                    fraction: 0.75,
                    left_width: 0.25,
                    right_width: 0.1,
                },
            ],
            up: [0., 0., 1.],
            tip: LeafTip::Pointed,
            material: 5,
        }
    }
    #[test]
    fn asymmetric_lobes_and_teeth_match_authored_boundary_area_and_uv() {
        let p = params();
        let out = plan(&PolyMesh::default(), &p).unwrap();
        let m = &out.topology;
        crate::leaf_blade::tests::disk(m);
        assert_eq!(m.vertices.len(), 25);
        assert_eq!(m.faces.len(), 30);
        assert_eq!(out.output_roles["left"].len(), 15);
        assert_eq!(out.output_roles["right"].len(), 15);
        assert_eq!(out.output_roles["tip"].len(), 2);
        for (i, s) in p.outline.iter().enumerate() {
            let y = s.span as f64 + s.fraction;
            let mut row = m
                .vertices
                .values()
                .filter(|q| q[1] == y as f32)
                .map(|q| q[0])
                .collect::<Vec<_>>();
            row.sort_by(f32::total_cmp);
            assert_eq!(row, vec![-s.left_width as f32, 0., s.right_width as f32]);
            assert_eq!(out.output_roles[&format!("outline.{i}")].len(), 4);
        }
        let widths = [0.3, 0.55, 0.35, 0.95, 0.8, 0.75, 0.35, 0.35, 0.];
        let expected = widths
            .windows(2)
            .map(|w| (w[0] + w[1]) * 0.25 / 2.)
            .sum::<f64>();
        let area = m
            .faces
            .values()
            .map(|f| {
                let q = f
                    .vertices
                    .iter()
                    .map(|v| m.vertices[v].map(f64::from))
                    .collect::<Vec<_>>();
                cross(minus(q[1], q[0]), minus(q[2], q[0]))[2] / 2.
            })
            .sum::<f64>();
        assert!((area - expected).abs() < 1e-7);
        let center_id = *m
            .vertices
            .iter()
            .find(|(_, q)| q[0] == 0. && q[1] == 0.25)
            .unwrap()
            .0;
        for f in m.faces.values() {
            for (id, uv) in f.vertices.iter().zip(&f.corner_uvs) {
                if *id == center_id {
                    assert!((uv[0] - 0.4 / 0.55).abs() < 1e-7);
                    assert_eq!(uv[1], 0.125);
                }
            }
        }
    }
    #[test]
    fn rounded_asymmetric_tip_and_curled_twisted_sheet_are_deterministic() {
        let mut p = params();
        p.tip = LeafTip::Rounded;
        p.stations[2].left_width = 0.4;
        p.stations[2].right_width = 0.2;
        let out = plan(&PolyMesh::default(), &p).unwrap();
        crate::leaf_blade::tests::disk(&out.topology);
        assert!(out.topology.vertices.values().any(|q| q == &[0., 2.3, 0.]));
        assert_eq!(
            out.topology,
            plan(&PolyMesh::default(), &p).unwrap().topology
        );
        p = params();
        p.stations[1].position[2] = 0.2;
        p.stations[2].position[2] = 0.4;
        p.stations[1].camber = 0.1;
        p.stations[1].twist = 0.3;
        p.stations[2].twist = 0.5;
        let out = plan(&PolyMesh::default(), &p).unwrap();
        crate::leaf_blade::tests::disk(&out.topology);
        assert!(out.topology.vertices.values().any(|q| q[2] > 0.25));
    }
    #[test]
    fn source_preservation_and_sample_order_do_not_change_geometry() {
        let p = params();
        let mut source = plan(&PolyMesh::default(), &p).unwrap().topology;
        let plain = source.clone();
        for id in source.faces.keys() {
            source.game_attributes.uv1.insert(*id, vec![[0.1, 0.2]; 3]);
            source
                .game_attributes
                .colors
                .insert(*id, vec![[0.2, 0.3, 0.4, 1.]; 3]);
        }
        let edge = source.edges.values_mut().next().unwrap();
        edge.seam = true;
        edge.crease = 0.5;
        let mut shifted = p.clone();
        for s in &mut shifted.stations {
            s.position[0] += 4.;
        }
        let appended = plan(&source, &shifted).unwrap();
        for (id, q) in &source.vertices {
            assert_eq!(&appended.topology.vertices[id], q);
        }
        for (id, f) in &source.faces {
            assert_eq!(&appended.topology.faces[id], f);
        }
        for (id, e) in &source.edges {
            assert_eq!(&appended.topology.edges[id], e);
        }
        assert_eq!(appended.topology.game_attributes, source.game_attributes);
        let mut reordered = p.clone();
        reordered.outline.reverse();
        assert_eq!(
            plain,
            plan(&PolyMesh::default(), &reordered).unwrap().topology
        );
    }
    #[test]
    fn noncollapsed_geometry_cannot_publish_collapsed_uv_bands() {
        let mut p = params();
        p.outline.clear();
        p.stations[0].left_width = 1e10;
        p.stations[0].right_width = 1.;
        let err = plan(&PolyMesh::default(), &p).unwrap_err();
        assert!(err.to_string().contains("ridge UV"));
        p = params();
        p.outline.clear();
        p.stations[1].position = [0., 1e10, 0.];
        p.stations[2].position = [1., 1e10 + 0.1, 0.];
        let err = plan(&PolyMesh::default(), &p).unwrap_err();
        assert!(err.to_string().contains("longitudinal UV"));
    }
    #[test]
    fn invalid_controls_collapse_and_intersections_reject_atomically() {
        let p = params();
        let source = plan(&PolyMesh::default(), &p).unwrap().topology;
        let frozen = source.clone();
        assert!(plan(&source, &p).is_err());
        assert_eq!(source, frozen);
        let mut bad = p.clone();
        bad.outline.push(bad.outline[0].clone());
        assert!(plan(&PolyMesh::default(), &bad).is_err());
        bad = p.clone();
        bad.outline[0].fraction = 0.;
        assert!(plan(&PolyMesh::default(), &bad).is_err());
        bad = p.clone();
        bad.outline[0].left_width = 0.;
        assert!(plan(&PolyMesh::default(), &bad).is_err());
        bad = p.clone();
        bad.outline[0].span = 2;
        assert!(plan(&PolyMesh::default(), &bad).is_err());
        bad = p.clone();
        bad.stations[1].twist = std::f64::consts::PI;
        assert!(plan(&PolyMesh::default(), &bad).is_err());
        bad = p.clone();
        for s in &mut bad.stations {
            s.position[0] += 1e12;
        }
        assert!(plan(&PolyMesh::default(), &bad).is_err());
        bad = p.clone();
        bad.up = [0., 1., 0.];
        assert!(plan(&PolyMesh::default(), &bad).is_err());
        bad = p.clone();
        bad.stations[2].left_width = 0.1;
        assert!(plan(&PolyMesh::default(), &bad).is_err());
    }
}
