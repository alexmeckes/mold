//! Explicit inverse-normal coordinates and topology-qualified band correspondence.
//! Unclaimed or conflicting core vertices retain their exact source position.
#[cfg(test)]
use super::normal_chart::ChartSample;
use super::normal_chart::NormalChart;
use super::*;

type ChartCoordinates = [f64; 2];
fn sub2(a: ChartCoordinates, b: ChartCoordinates) -> ChartCoordinates {
    [a[0] - b[0], a[1] - b[1]]
}
fn dot2(a: ChartCoordinates, b: ChartCoordinates) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
struct SectionFrame {
    midpoint: ChartCoordinates,
    transverse: ChartCoordinates,
    outward: ChartCoordinates,
    source: Vec<(f64, f64, usize)>,
    targets: Vec<[f64; 2]>,
    #[cfg(test)]
    samples: Vec<ChartSample>,
}
fn build_chart(params: &Params, normal: [f64; 3]) -> Result<NormalChart, ModelError> {
    if params.background_mapping != BackgroundMapping::NormalOffset
        || params.background_normal != BackgroundNormalPolicy::AreaWeightedGeometric
    {
        return Err(invalid(
            "inverse normal band coordinates require normal_offset and area_weighted_geometric",
        ));
    }
    NormalChart::new(
        params
            .background
            .as_ref()
            .ok_or_else(|| invalid("normal_offset requires an immutable background"))?,
        normal,
    )
}
fn build_section_frames(
    source: &PolyMesh,
    sections: &[Vec<VertexId>],
    params: &Params,
    chart: &NormalChart,
    center: VertexId,
) -> Result<Vec<SectionFrame>, ModelError> {
    let center = chart
        .inverse(source.vertices[&center].map(f64::from))?
        .coordinates;
    sections
        .iter()
        .zip(&params.incoming)
        .map(|(ids, p)| {
            let samples = ids
                .iter()
                .map(|v| chart.inverse(source.vertices[v].map(f64::from)))
                .collect::<Result<Vec<_>, _>>()?;
            let first = samples
                .first()
                .ok_or_else(|| invalid("empty physical section"))?
                .coordinates;
            let last = samples.last().unwrap().coordinates;
            let midpoint = [(first[0] + last[0]) * 0.5, (first[1] + last[1]) * 0.5];
            let chord = sub2(last, first);
            let length = dot2(chord, chord).sqrt();
            if !length.is_finite() || length <= params.anchor_tolerance {
                return Err(unsupported(
                    "inverse-normal section baseline chord is unresolved",
                ));
            }
            let transverse = chord.map(|x| x / length);
            let mut outward = [transverse[1], -transverse[0]];
            let orientation = dot2(outward, sub2(midpoint, center));
            if orientation.abs() <= params.anchor_tolerance {
                return Err(unsupported(
                    "inverse-normal section inward orientation is unresolved",
                ));
            }
            if orientation < 0. {
                outward = outward.map(|x| -x);
            }
            let row = samples
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    (
                        dot2(sub2(s.coordinates, midpoint), transverse),
                        s.signed_depth,
                        i,
                    )
                })
                .collect::<Vec<_>>();
            if row
                .windows(2)
                .any(|p| p[1].0 + params.anchor_tolerance < p[0].0)
            {
                return Err(unsupported(
                    "inverse-normal section reverses baseline transverse order",
                ));
            }
            if samples
                .iter()
                .any(|s| dot2(sub2(s.coordinates, midpoint), outward).abs() > length * 0.1)
            {
                return Err(unsupported(
                    "inverse-normal section exceeds baseline transverse-plane deviation bound",
                ));
            }
            let bands = p
                .bands
                .as_ref()
                .ok_or_else(|| invalid("normal_offset requires explicit physical bands"))?;
            let targets = sections::band_targets(&row, bands, p, params.anchor_tolerance)?;
            Ok(SectionFrame {
                midpoint,
                transverse,
                outward,
                source: row,
                targets,
                #[cfg(test)]
                samples,
            })
        })
        .collect()
}

mod station_routing;
use station_routing::route_mouth_stations;

#[allow(clippy::too_many_arguments)]
pub(super) fn dimension_guides(
    source: &PolyMesh,
    faces: &[FaceId],
    ids: &[VertexId],
    sections: &[Vec<VertexId>],
    params: &Params,
    normal: [f64; 3],
    points: &mut [[f64; 3]],
    center: VertexId,
) -> Result<(), ModelError> {
    let chart = build_chart(params, normal)?;
    let frames = build_section_frames(source, sections, params, &chart, center)?;
    let labels = route_mouth_stations(source, faces, sections, center)?;
    if ids.len() != points.len() {
        return Err(invalid("normal-offset guide correspondence count differs"));
    }
    // Inspect every control before changing any output, including preserved core points.
    let samples = points
        .iter()
        .map(|&p| chart.inverse(p))
        .collect::<Result<Vec<_>, _>>()?;
    for ((&id, point), sample) in ids.iter().zip(points).zip(samples) {
        let Some(Some((branch, station))) = labels.get(&id) else {
            continue;
        };
        let frame = &frames[*branch];
        let dimensions = &params.incoming[*branch];
        let inward = -dot2(sub2(sample.coordinates, frame.midpoint), frame.outward);
        if inward <= 0. {
            continue;
        }
        let blend = (inward / dimensions.blend_length).clamp(0., 1.);
        let blend = blend * blend * (3. - 2. * blend);
        let (coordinates, depth) = transport_delta(
            sample.coordinates,
            sample.signed_depth,
            frame,
            *station,
            blend,
        );
        *point = chart.lookup(coordinates, depth)?.point;
    }
    Ok(())
}

/// Transport only the dimensional edit of the same physical mouth station.
/// Existing longitudinal drift and signed-relief residual remain source-authored.
fn transport_delta(
    coordinates: ChartCoordinates,
    depth: f64,
    frame: &SectionFrame,
    station: usize,
    blend: f64,
) -> (ChartCoordinates, f64) {
    let source = frame.source[station];
    let target = frame.targets[station];
    (
        std::array::from_fn(|k| {
            coordinates[k] + blend * (target[0] - source.0) * frame.transverse[k]
        }),
        depth + blend * (target[1] - source.1),
    )
}

#[cfg(test)]
pub(super) fn inspect_mouths(
    source: &PolyMesh,
    sections: &[Vec<VertexId>],
    params: &Params,
    normal: [f64; 3],
    center: VertexId,
) -> Result<serde_json::Value, ModelError> {
    let chart = build_chart(params, normal)?;
    // Inspect every physical station even when one section's later band audit fails.
    let mut inverse_failures = 0usize;
    let mut inverse_sections = Vec::new();
    for (incoming_index, station_ids) in sections.iter().enumerate() {
        let mut samples = Vec::new();
        for &vertex in station_ids {
            let sample = match chart.inverse(source.vertices[&vertex].map(f64::from)) {
                Ok(sample) => serde_json::json!({
                    "vertex":vertex, "baseline":sample.baseline, "normal":sample.normal,
                    "signed_depth":sample.signed_depth, "coordinates":sample.coordinates,
                    "reconstruction_residual":sample.reconstruction_residual
                }),
                Err(error) => {
                    inverse_failures += 1;
                    serde_json::json!({"vertex":vertex,"error":error.to_string()})
                }
            };
            samples.push(sample);
        }
        inverse_sections.push(serde_json::json!({
            "incoming":incoming_index,"bands":params.incoming[incoming_index].bands,"samples":samples
        }));
    }
    let band_result = build_section_frames(source, sections, params, &chart, center);
    match band_result {
        Ok(frames) => {
            let mut validated_sections = Vec::new();
            for (incoming_index, frame) in frames.iter().enumerate() {
                let mut samples = Vec::new();
                for (((&vertex, sample), source_station), target) in sections[incoming_index]
                    .iter()
                    .zip(&frame.samples)
                    .zip(&frame.source)
                    .zip(&frame.targets)
                {
                    samples.push(serde_json::json!({
                        "vertex":vertex,"baseline":sample.baseline,"normal":sample.normal,
                        "signed_depth":sample.signed_depth,"coordinates":sample.coordinates,
                        "section_x":source_station.0,"section_depth":source_station.1,
                        "target":target,"reconstruction_residual":sample.reconstruction_residual
                    }));
                }
                validated_sections.push(serde_json::json!({
                    "incoming":incoming_index,"bands":params.incoming[incoming_index].bands,"samples":samples
                }));
            }
            Ok(serde_json::json!({
                "mapping":"normal_offset","inverse_failures":inverse_failures,
                "all_inverse_samples":inverse_sections,"band_validation":{"status":"passed"},
                "sections":validated_sections
            }))
        }
        Err(error) => Ok(serde_json::json!({
            "mapping":"normal_offset","inverse_failures":inverse_failures,
            "all_inverse_samples":inverse_sections,
            "band_validation":{"status":"failed","error":error.to_string()},"sections":[]
        })),
    }
}

#[cfg(test)]
mod tests;
