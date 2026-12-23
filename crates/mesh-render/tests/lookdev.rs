use mesh_render::{extract_style_palette, score_against_reference};

fn encode_rgba_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("png header");
        writer.write_image_data(rgba).expect("png pixels");
    }
    out
}

struct HeroConceptSpec {
    size: (u32, u32),
    shift_x: i32,
    scale: f32,
    palette: [[u8; 3]; 3],
    opaque_bg: Option<[u8; 3]>,
}

/// Draw a synthetic character/shield-like silhouette (tapered tall torso + shoulder flares + helmet crest)
/// on a transparent or studio canvas with 3 distinct color zones.
fn draw_synthetic_hero_concept(spec: HeroConceptSpec) -> Vec<u8> {
    let (w, h) = spec.size;
    let [primary, secondary, accent] = spec.palette;
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let idx = ((y * w + x) * 4) as usize;
            if let Some(bg) = spec.opaque_bg {
                // Subtle vertical studio gradient matching typical render backdrops.
                let grad = ((y as f32 / h as f32) * 14.0) as i32;
                rgba[idx] = (i32::from(bg[0]) - grad).clamp(0, 255) as u8;
                rgba[idx + 1] = (i32::from(bg[1]) - grad).clamp(0, 255) as u8;
                rgba[idx + 2] = (i32::from(bg[2]) - grad).clamp(0, 255) as u8;
                rgba[idx + 3] = 255;
            }
            // Normalized coordinates centered around (0, 0) in [-1, 1]
            let nx = ((x as f32 - (w as f32 * 0.5) - spec.shift_x as f32) / (w as f32 * 0.5))
                / spec.scale;
            let ny = ((y as f32 - (h as f32 * 0.5)) / (h as f32 * 0.5)) / spec.scale;

            // Head circle (accent)
            let in_head = nx * nx + (ny + 0.58) * (ny + 0.58) <= 0.16 * 0.16;
            // Shoulder pauldrons (accent)
            let in_shoulders = (-0.44..=-0.22).contains(&ny) && nx.abs() <= 0.44;
            // Tapered armored chest/torso (primary)
            let torso_half_w = 0.28 - 0.06 * ((ny + 0.25) / 0.55).clamp(0.0, 1.0);
            let in_torso = (-0.35..=0.22).contains(&ny) && nx.abs() <= torso_half_w;
            // Two separated legs with clear center negative-space gap (secondary)
            let in_legs = ny > 0.22 && ny <= 0.78 && (0.06..=0.21).contains(&nx.abs());

            let color = if in_head || in_shoulders {
                Some(accent)
            } else if in_torso {
                Some(primary)
            } else if in_legs {
                Some(secondary)
            } else {
                None
            };
            if let Some(rgb) = color {
                rgba[idx] = rgb[0];
                rgba[idx + 1] = rgb[1];
                rgba[idx + 2] = rgb[2];
                rgba[idx + 3] = 255;
            }
        }
    }
    encode_rgba_png(w, h, &rgba)
}

/// Draw a wide flat mismatched boxy decoy with wrong colors.
fn draw_mismatched_box_decoy(w: u32, h: u32) -> Vec<u8> {
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let idx = ((y * w + x) * 4) as usize;
            let nx = (x as f32 - (w as f32 * 0.5)) / (w as f32 * 0.5);
            let ny = (y as f32 - (h as f32 * 0.5)) / (h as f32 * 0.5);
            if nx.abs() <= 0.80 && ny.abs() <= 0.22 {
                // Flat neon lime green box — totally wrong silhouette, aspect ratio, value, and palette.
                rgba[idx] = 190;
                rgba[idx + 1] = 245;
                rgba[idx + 2] = 70;
                rgba[idx + 3] = 255;
            }
        }
    }
    encode_rgba_png(w, h, &rgba)
}

#[test]
fn extract_style_palette_recovers_three_synthetic_swatches_and_color_ramp_deterministically() {
    let crimson = [188u8, 42, 46];
    let slate = [58u8, 66, 84];
    let gold = [228u8, 186, 68];

    let png = draw_synthetic_hero_concept(HeroConceptSpec {
        size: (160, 160),
        shift_x: 0,
        scale: 0.9,
        palette: [crimson, slate, gold],
        opaque_bg: None,
    });
    let rep_a = extract_style_palette(&png, 3).expect("extract palette A");
    let rep_b = extract_style_palette(&png, 3).expect("extract palette B");
    assert_eq!(
        rep_a, rep_b,
        "palette extraction must be bit-exact deterministic"
    );

    assert_eq!(rep_a.swatches.len(), 3);
    assert_eq!(rep_a.color_ramp_stops.len(), 3);
    assert_eq!(rep_a.material_graph_stops.len(), 3);

    // Every synthetic target color must be recovered closely (within <= 0.04 per sRGB channel).
    for target in [crimson, slate, gold] {
        let tf = [
            f32::from(target[0]) / 255.0,
            f32::from(target[1]) / 255.0,
            f32::from(target[2]) / 255.0,
        ];
        let matched = rep_a.swatches.iter().any(|s| {
            (s.srgb[0] - tf[0]).abs() <= 0.04
                && (s.srgb[1] - tf[1]).abs() <= 0.04
                && (s.srgb[2] - tf[2]).abs() <= 0.04
        });
        assert!(
            matched,
            "expected synthetic color {target:?} in extracted swatches: {:?}",
            rep_a.swatches
        );
    }

    // Coverage weights sum to 1.0 and swatches are sorted descending by coverage.
    let cov_sum: f32 = rep_a.swatches.iter().map(|s| s.coverage).sum();
    assert!((cov_sum - 1.0).abs() < 1e-4, "coverage sum={cov_sum}");
    for win in rep_a.swatches.windows(2) {
        assert!(win[0].coverage >= win[1].coverage);
    }

    // ColorRamp stops are ordered monotonically from 0.0 (darkest) to 1.0 (brightest).
    assert!((rep_a.color_ramp_stops[0].position - 0.0).abs() < 1e-6);
    assert!((rep_a.color_ramp_stops[1].position - 0.5).abs() < 1e-6);
    assert!((rep_a.color_ramp_stops[2].position - 1.0).abs() < 1e-6);
    for (stop, mg) in rep_a
        .color_ramp_stops
        .iter()
        .zip(rep_a.material_graph_stops.iter())
    {
        assert_eq!(stop.position, mg.position);
        assert_eq!([stop.color[0], stop.color[1], stop.color[2]], mg.color);
    }

    // Invalid k values are rejected cleanly.
    assert!(extract_style_palette(&png, 1).is_err());
    assert!(extract_style_palette(&png, 13).is_err());
}

#[test]
fn score_against_reference_ranks_self_match_variant_and_mismatched_decoy() {
    let crimson = [184u8, 44, 48];
    let slate = [54u8, 62, 80];
    let gold = [224u8, 182, 66];

    // Reference concept art (transparent background)
    let reference = draw_synthetic_hero_concept(HeroConceptSpec {
        size: (192, 192),
        shift_x: 0,
        scale: 0.88,
        palette: [crimson, slate, gold],
        opaque_bg: None,
    });

    // 1. Self-match must score ~100.0 with zero feedback warnings.
    let self_report = score_against_reference(&reference, &reference).expect("self score");
    assert!(
        self_report.overall_alignment_score >= 99.5,
        "self-match expected >= 99.5, got {}",
        self_report.overall_alignment_score
    );
    assert!(self_report.silhouette_iou >= 0.99);
    assert!(self_report.proportion_similarity >= 0.99);
    assert!(self_report.value_histogram_similarity >= 0.99);
    assert!(self_report.palette_alignment >= 0.99);
    assert!(
        self_report.feedback.is_empty(),
        "self-match should emit zero feedback warnings: {:?}",
        self_report.feedback
    );

    // 2. Matching silhouette/palette variant on an opaque studio gradient backdrop with framing shift & slight lighting tweak.
    let variant = draw_synthetic_hero_concept(HeroConceptSpec {
        size: (160, 160),
        shift_x: 10,
        scale: 0.74,
        palette: [[176, 48, 52], [60, 68, 86], [218, 178, 72]],
        opaque_bg: Some([36, 40, 48]),
    });
    let variant_report = score_against_reference(&variant, &reference).expect("variant score");
    assert!(
        variant_report.overall_alignment_score > 80.0,
        "matching variant expected > 80.0, got {} (iou={}, prop={}, val={}, pal={})",
        variant_report.overall_alignment_score,
        variant_report.silhouette_iou,
        variant_report.proportion_similarity,
        variant_report.value_histogram_similarity,
        variant_report.palette_alignment
    );

    // 3. Mismatched wide boxy wrong-palette decoy must score < 55.0 and emit actionable feedback.
    let decoy = draw_mismatched_box_decoy(160, 160);
    let decoy_report = score_against_reference(&decoy, &reference).expect("decoy score");
    assert!(
        decoy_report.overall_alignment_score < 55.0,
        "mismatched decoy expected < 55.0, got {} (iou={}, prop={}, val={}, pal={})",
        decoy_report.overall_alignment_score,
        decoy_report.silhouette_iou,
        decoy_report.proportion_similarity,
        decoy_report.value_histogram_similarity,
        decoy_report.palette_alignment
    );
    let codes: Vec<&str> = decoy_report
        .feedback
        .iter()
        .map(|f| f.code.as_str())
        .collect();
    assert!(
        codes.contains(&"silhouette_too_wide"),
        "expected silhouette_too_wide in feedback: {codes:?}"
    );
    assert!(
        codes.contains(&"palette_hue_drift"),
        "expected palette_hue_drift in feedback: {codes:?}"
    );
    assert!(
        codes.contains(&"value_too_bright"),
        "expected value_too_bright in feedback: {codes:?}"
    );

    // Determinism check.
    let decoy_report_2 = score_against_reference(&decoy, &reference).expect("decoy score 2");
    assert_eq!(decoy_report, decoy_report_2);
}
