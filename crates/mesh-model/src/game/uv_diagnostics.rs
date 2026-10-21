//! Read-only UV metrics. Overlap means positive clipped triangle area, excluding
//! boundary-only contact. Bounds fill ratios sum triangle areas (multiplicity),
//! so overlapping charts can have ratios above one; they are not union coverage.
use super::*;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct TriangleReport {
    pub face: FaceId,
    /// Zero-based triangulation index within the source face.
    pub triangle: u32,
    pub chart: u32,
    pub world_area: f64,
    pub signed_uv_area: f64,
    pub stretch_min: Option<f64>,
    pub stretch_max: Option<f64>,
    pub texels_per_unit: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ChartReport {
    pub faces: Vec<FaceId>,
    pub uv_min: [f64; 2],
    pub uv_max: [f64; 2],
    pub summed_uv_area: f64,
    pub bounds_fill_ratio: Option<f64>,
    pub summed_unit_tile_area: f64,
    pub density_min: f64,
    pub density_max: f64,
    pub density_ratio: Option<f64>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Overlap {
    pub first: u32,
    pub second: u32,
    pub uv_area: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Report {
    pub channel: u32,
    pub texture_size: [u32; 2],
    pub triangles: Vec<TriangleReport>,
    pub charts: Vec<ChartReport>,
    pub overlaps: Vec<Overlap>,
    pub density_min: f64,
    pub density_max: f64,
    pub density_ratio: Option<f64>,
}
fn turn(a: [f64; 2], b: [f64; 2], p: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
}
fn polygon_area(p: &[[f64; 2]]) -> f64 {
    if p.len() < 3 {
        return 0.;
    }
    let o = p[0];
    p[1..]
        .windows(2)
        .map(|w| turn(o, w[0], w[1]))
        .sum::<f64>()
        .abs()
        * 0.5
}
fn clip(mut subject: Vec<[f64; 2]>, clip: &[[f64; 2]]) -> Vec<[f64; 2]> {
    for i in 0..clip.len() {
        let a = clip[i];
        let b = clip[(i + 1) % clip.len()];
        let old = std::mem::take(&mut subject);
        if old.is_empty() {
            break;
        }
        let mut p = *old.last().unwrap();
        let mut dp = turn(a, b, p);
        for q in old {
            let dq = turn(a, b, q);
            if (dp >= 0.) != (dq >= 0.) {
                let t = dp / (dp - dq);
                subject.push(std::array::from_fn(|k| p[k] + (q[k] - p[k]) * t));
            }
            if dq >= 0. {
                subject.push(q);
            }
            p = q;
            dp = dq;
        }
    }
    subject
}
fn ccw(mut t: [[f64; 2]; 3]) -> [[f64; 2]; 3] {
    if turn(t[0], t[1], t[2]) < 0. {
        t.swap(1, 2);
    }
    t
}
/// At most 2048 triangles; pairwise f64 clipping reports overlap areas above
/// 1e-10 of the smaller triangle area. Boundary-only contacts are excluded.
/// Stretch is the singular-value range of the world-tangent -> UV Jacobian.
/// Density is sqrt(pixel triangle area/world triangle area), with no wrap/clamp.
/// Degenerate UV triangles report zero density and no stretch; mirrored UVs keep
/// their signed area. Density ratios are absent when their minimum is zero.
pub fn inspect(
    m: &PolyMesh,
    faces: &[FaceId],
    channel: u32,
    texture_size: [u32; 2],
) -> Result<Report, ModelError> {
    if texture_size.contains(&0) || texture_size.iter().any(|&n| n > 65536) {
        return Err(invalid("UV diagnostics need texture dimensions 1..65536"));
    }
    let charts = super::curved_uv::charts(m, faces, Some(channel))?;
    let mut report = Report {
        channel,
        texture_size,
        triangles: vec![],
        charts: vec![],
        overlaps: vec![],
        density_min: f64::INFINITY,
        density_max: 0.,
        density_ratio: None,
    };
    let mut uv_triangles = vec![];
    for (chart_index, c) in charts.iter().enumerate() {
        let mut uvs = vec![[0f64; 2]; c.positions.len()];
        for (&(id, i), &node) in c.corners.iter().zip(&c.nodes) {
            uvs[node] = if channel == 0 {
                m.faces[&id].corner_uvs[i]
            } else {
                m.game_attributes.uv1[&id][i]
            }
            .map(f64::from);
        }
        let mut chart = ChartReport {
            faces: c.faces.clone(),
            uv_min: std::array::from_fn(|k| uvs.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min)),
            uv_max: std::array::from_fn(|k| {
                uvs.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max)
            }),
            summed_uv_area: 0.,
            bounds_fill_ratio: None,
            summed_unit_tile_area: 0.,
            density_min: f64::INFINITY,
            density_max: 0.,
            density_ratio: None,
        };
        let mut face_triangles = BTreeMap::<FaceId, u32>::new();
        for (index, &t) in c.triangles.iter().enumerate() {
            let p = t.map(|i| c.positions[i]);
            let uv = t.map(|i| uvs[i]);
            let e1 = sub(p[1], p[0]);
            let e2 = sub(p[2], p[0]);
            let len = dot(e1, e1).sqrt();
            let n = cross(e1, e2);
            let area = dot(n, n).sqrt() * 0.5;
            if area <= 0. || !area.is_finite() {
                return Err(invalid("diagnostics require nondegenerate world triangles"));
            }
            let signed = turn(uv[0], uv[1], uv[2]) * 0.5;
            let uv_area = signed.abs();
            let density = (uv_area * texture_size[0] as f64 * texture_size[1] as f64 / area).sqrt();
            let (mut low, mut high) = (None, None);
            if uv_area > 0. {
                let x = dot(e1, e2) / len;
                let y = 2. * area / len;
                let a = [(uv[1][0] - uv[0][0]) / len, (uv[1][1] - uv[0][1]) / len];
                let b = [
                    ((uv[2][0] - uv[0][0]) - a[0] * x) / y,
                    ((uv[2][1] - uv[0][1]) - a[1] * x) / y,
                ];
                let aa = a[0] * a[0] + a[1] * a[1];
                let bb = b[0] * b[0] + b[1] * b[1];
                let ab = a[0] * b[0] + a[1] * b[1];
                let trace = aa + bb;
                let discriminant = (aa - bb).hypot(2. * ab);
                let max = ((trace + discriminant) * 0.5).sqrt();
                let min = if max > 0. {
                    (a[0] * b[1] - a[1] * b[0]).abs() / max
                } else {
                    0.
                };
                low = Some(min);
                high = Some(max);
            }
            if [area, signed, density]
                .into_iter()
                .chain(low)
                .chain(high)
                .any(|v| !v.is_finite())
            {
                return Err(unsupported(
                    "UV diagnostic metric exceeds finite numeric range",
                ));
            }
            report.triangles.push(TriangleReport {
                face: c.triangle_faces[index],
                triangle: {
                    let next = face_triangles.entry(c.triangle_faces[index]).or_default();
                    let value = *next;
                    *next += 1;
                    value
                },
                chart: chart_index as u32,
                world_area: area,
                signed_uv_area: signed,
                stretch_min: low,
                stretch_max: high,
                texels_per_unit: density,
            });
            uv_triangles.push(ccw(uv));
            chart.summed_uv_area += uv_area;
            chart.summed_unit_tile_area += polygon_area(&clip(
                uv.to_vec(),
                &[[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
            ));
            chart.density_min = chart.density_min.min(density);
            chart.density_max = chart.density_max.max(density);
        }
        let bounds_area = (chart.uv_max[0] - chart.uv_min[0]) * (chart.uv_max[1] - chart.uv_min[1]);
        if bounds_area > 0. {
            chart.bounds_fill_ratio = Some(chart.summed_uv_area / bounds_area);
        }
        if chart.density_min > 0. {
            chart.density_ratio = Some(chart.density_max / chart.density_min);
        }
        report.density_min = report.density_min.min(chart.density_min);
        report.density_max = report.density_max.max(chart.density_max);
        report.charts.push(chart);
    }
    for i in 0..uv_triangles.len() {
        for j in i + 1..uv_triangles.len() {
            let a = uv_triangles[i];
            let b = uv_triangles[j];
            let aa = polygon_area(&a);
            let ba = polygon_area(&b);
            if aa == 0. || ba == 0. {
                continue;
            }
            if (0..2).any(|k| {
                a.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max)
                    <= b.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min)
                    || b.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max)
                        <= a.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min)
            }) {
                continue;
            }
            let area = polygon_area(&clip(a.to_vec(), &b));
            if area > aa.min(ba) * 1e-10 {
                report.overlaps.push(Overlap {
                    first: i as u32,
                    second: j as u32,
                    uv_area: area,
                });
            }
        }
    }
    if report.density_min > 0. {
        report.density_ratio = Some(report.density_max / report.density_min);
    }
    Ok(report)
}
