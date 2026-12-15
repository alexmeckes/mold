//! Explicit, read-only UV acceptance policy over the bounded diagnostic metrics.
//! Overlap uses diagnostic f64 clipping and its relative 1e-10 area threshold;
//! it does not certify exact UV contacts. Anisotropy uses raw UV stretch, while
//! density uses both texture dimensions. Mirroring is only rejected if requested.
use super::*;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    pub maximum_anisotropy: Option<f64>,
    pub minimum_texels_per_unit: Option<f64>,
    pub maximum_texels_per_unit: Option<f64>,
    pub maximum_density_ratio: Option<f64>,
    pub maximum_overlap_pairs: Option<usize>,
    pub maximum_degenerate_triangles: Option<usize>,
    pub maximum_mirrored_triangles: Option<usize>,
    pub maximum_out_of_tile_charts: Option<usize>,
}
fn default_hotspot_limit() -> usize {
    16
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Options {
    pub channel: u32,
    pub texture_size: [u32; 2],
    pub limits: Limits,
    #[serde(default = "default_hotspot_limit")]
    pub hotspot_limit: usize,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Check {
    pub metric: String,
    pub actual: Option<f64>,
    pub limit: f64,
    pub passed: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Witness {
    pub metric: String,
    pub face: Option<FaceId>,
    pub triangle: Option<u32>,
    pub other_face: Option<FaceId>,
    pub other_triangle: Option<u32>,
    pub actual: Option<f64>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Assessment {
    pub options: Options,
    pub passed: bool,
    pub checks: Vec<Check>,
    pub triangle_count: usize,
    pub chart_count: usize,
    pub overlap_pair_count: usize,
    pub degenerate_triangles: usize,
    pub mirrored_triangles: usize,
    pub out_of_tile_charts: usize,
    pub anisotropy_max: Option<f64>,
    pub density_min: f64,
    pub density_max: f64,
    pub density_ratio: Option<f64>,
    pub witnesses: Vec<Witness>,
    pub witnesses_truncated: bool,
}
/// Assess only explicit limits. Missing anisotropy/density ratios fail their
/// requested checks; no policy defaults or thresholds are inferred.
pub fn assess(m: &PolyMesh, faces: &[FaceId], options: &Options) -> Result<Assessment, ModelError> {
    let l = &options.limits;
    let floats = [
        l.maximum_anisotropy,
        l.minimum_texels_per_unit,
        l.maximum_texels_per_unit,
        l.maximum_density_ratio,
    ];
    let counts = [
        l.maximum_overlap_pairs,
        l.maximum_degenerate_triangles,
        l.maximum_mirrored_triangles,
        l.maximum_out_of_tile_charts,
    ];
    if floats.iter().all(Option::is_none) && counts.iter().all(Option::is_none) {
        return Err(invalid("UV quality requires at least one explicit limit"));
    }
    if floats.iter().enumerate().any(|(i, v)| {
        v.is_some_and(|v| !v.is_finite() || v < if i == 0 || i == 3 { 1. } else { 0. })
    }) || l
        .minimum_texels_per_unit
        .zip(l.maximum_texels_per_unit)
        .is_some_and(|(a, b)| a > b)
        || counts
            .iter()
            .enumerate()
            .any(|(i, v)| v.is_some_and(|v| v > if i == 0 { 2048 * 2047 / 2 } else { 2048 }))
        || options.hotspot_limit > 64
        || options.channel > 1
        || options.texture_size.iter().any(|&v| v == 0 || v > 65536)
    {
        return Err(invalid("invalid UV quality options or limits"));
    }
    // Bound the entire source before diagnostics performs mesh validation.
    if m.vertices.len() > 2048
        || m.faces.len() > 4096
        || m.faces
            .values()
            .try_fold(0usize, |n, f| n.checked_add(f.vertices.len()))
            .is_none_or(|n| n > 250_000)
    {
        return Err(unsupported(
            "UV quality source budget: 2048 vertices, 4096 faces, 250000 corners",
        ));
    }
    if faces.is_empty()
        || faces.len() > 2048
        || faces.iter().copied().collect::<BTreeSet<_>>().len() != faces.len()
        || faces.iter().any(|id| !m.faces.contains_key(id))
    {
        return Err(invalid(
            "UV quality selection requires 1..2048 unique live faces",
        ));
    }
    let r = super::uv_diagnostics::inspect(m, faces, options.channel, options.texture_size)?;
    let anisotropy = r
        .triangles
        .iter()
        .map(|t| {
            t.stretch_min
                .zip(t.stretch_max)
                .and_then(|(lo, hi)| (lo > 0.).then_some(hi / lo))
        })
        .collect::<Vec<_>>();
    let finite = [Some(r.density_min), Some(r.density_max), r.density_ratio]
        .into_iter()
        .chain(anisotropy.iter().copied())
        .chain(r.charts.iter().flat_map(|c| {
            c.uv_min
                .into_iter()
                .chain(c.uv_max)
                .chain([
                    c.summed_uv_area,
                    c.summed_unit_tile_area,
                    c.density_min,
                    c.density_max,
                ])
                .map(Some)
                .chain([c.bounds_fill_ratio, c.density_ratio])
        }))
        .chain(r.overlaps.iter().map(|o| Some(o.uv_area)))
        .flatten()
        .all(f64::is_finite);
    if !finite {
        return Err(unsupported(
            "UV quality metric exceeds finite numeric range",
        ));
    }
    let out = |c: &super::uv_diagnostics::ChartReport| {
        c.uv_min.iter().any(|&v| v < 0.) || c.uv_max.iter().any(|&v| v > 1.)
    };
    let mut a = Assessment {
        options: options.clone(),
        passed: true,
        checks: vec![],
        triangle_count: r.triangles.len(),
        chart_count: r.charts.len(),
        overlap_pair_count: r.overlaps.len(),
        degenerate_triangles: r
            .triangles
            .iter()
            .filter(|t| t.signed_uv_area == 0.)
            .count(),
        mirrored_triangles: r.triangles.iter().filter(|t| t.signed_uv_area < 0.).count(),
        out_of_tile_charts: r.charts.iter().filter(|c| out(c)).count(),
        anisotropy_max: if anisotropy.iter().any(Option::is_none) {
            None
        } else {
            anisotropy.iter().flatten().copied().reduce(f64::max)
        },
        density_min: r.density_min,
        density_max: r.density_max,
        density_ratio: r.density_ratio,
        witnesses: vec![],
        witnesses_truncated: false,
    };
    for (metric, actual, limit, minimum) in [
        (
            "maximum_anisotropy",
            a.anisotropy_max,
            l.maximum_anisotropy,
            false,
        ),
        (
            "minimum_texels_per_unit",
            Some(a.density_min),
            l.minimum_texels_per_unit,
            true,
        ),
        (
            "maximum_texels_per_unit",
            Some(a.density_max),
            l.maximum_texels_per_unit,
            false,
        ),
        (
            "maximum_density_ratio",
            a.density_ratio,
            l.maximum_density_ratio,
            false,
        ),
        (
            "maximum_overlap_pairs",
            Some(a.overlap_pair_count as f64),
            l.maximum_overlap_pairs.map(|v| v as f64),
            false,
        ),
        (
            "maximum_degenerate_triangles",
            Some(a.degenerate_triangles as f64),
            l.maximum_degenerate_triangles.map(|v| v as f64),
            false,
        ),
        (
            "maximum_mirrored_triangles",
            Some(a.mirrored_triangles as f64),
            l.maximum_mirrored_triangles.map(|v| v as f64),
            false,
        ),
        (
            "maximum_out_of_tile_charts",
            Some(a.out_of_tile_charts as f64),
            l.maximum_out_of_tile_charts.map(|v| v as f64),
            false,
        ),
    ] {
        let Some(limit) = limit else { continue };
        let passed = actual.is_some_and(|v| if minimum { v >= limit } else { v <= limit });
        a.checks.push(Check {
            metric: metric.into(),
            actual,
            limit,
            passed,
        });
        a.passed &= passed;
        if passed {
            continue;
        }
        let mut push = |face, triangle, other_face, other_triangle, actual| {
            if a.witnesses.len() < options.hotspot_limit {
                a.witnesses.push(Witness {
                    metric: metric.into(),
                    face,
                    triangle,
                    other_face,
                    other_triangle,
                    actual,
                });
            } else {
                a.witnesses_truncated = true;
            }
        };
        match metric {
            "maximum_density_ratio" => push(None, None, None, None, actual),
            "maximum_overlap_pairs" => {
                for o in &r.overlaps {
                    let x = &r.triangles[o.first as usize];
                    let y = &r.triangles[o.second as usize];
                    push(
                        Some(x.face),
                        Some(x.triangle),
                        Some(y.face),
                        Some(y.triangle),
                        Some(o.uv_area),
                    );
                }
            }
            "maximum_out_of_tile_charts" => {
                for c in r.charts.iter().filter(|c| out(c)) {
                    push(c.faces.first().copied(), None, None, None, None);
                }
            }
            _ => {
                for (i, t) in r.triangles.iter().enumerate() {
                    let value = match metric {
                        "maximum_anisotropy" => anisotropy[i],
                        "minimum_texels_per_unit" | "maximum_texels_per_unit" => {
                            Some(t.texels_per_unit)
                        }
                        "maximum_degenerate_triangles" => {
                            Some(if t.signed_uv_area == 0. { 1. } else { 0. })
                        }
                        _ => Some(if t.signed_uv_area < 0. { 1. } else { 0. }),
                    };
                    let violation = if metric == "maximum_degenerate_triangles"
                        || metric == "maximum_mirrored_triangles"
                    {
                        value == Some(1.)
                    } else {
                        value.is_none_or(|v| if minimum { v < limit } else { v > limit })
                    };
                    if violation {
                        push(Some(t.face), Some(t.triangle), None, None, value);
                    }
                }
            }
        }
    }
    Ok(a)
}
