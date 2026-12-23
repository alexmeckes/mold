//! Closed-loop iterative lookdev & readability refinement engine (`mold refine`).
//!
//! Pure-Rust `#![forbid(unsafe_code)]`, deterministic (`BTreeMap`/`BTreeSet`), and
//! `wasm32-unknown-unknown` compatible.
//!
//! Each refinement iteration renders the current mesh/material candidate, evaluates both
//! [`score_against_reference_with_k`] (silhouette IoU, proportion, value histogram, palette
//! alignment) and [`audit_gameplay_readability`] (gameplay-distance silhouette & contrast),
//! applies deterministic bounded corrective steps:
//! 1. Silhouette aspect/scale normalization
//! 2. Palette & `MaterialGraph` `ColorRamp` swatch alignment
//! 3. Roughness / metallic contrast tuning
//!
//! Only candidates that strictly improve the composite score are accepted, guaranteeing
//! monotonic best-score progression and emitting a structured JSON audit trail.

use crate::{
    CameraOverride, CameraView, GameplayAuditAngle, GameplayAuditOptions,
    GameplayReadabilityReport, LookdevAlignmentReport, OverlayFlags, RenderError, RenderOptions,
    RenderOverlayData, Result, ShadingMode, audit_gameplay_readability, render_materials_from_pbr,
    render_png, score_against_reference_with_k,
};
use mesh_model::PolyMesh;
use mesh_model::game::export::Material;
use mesh_model::game::material_graph::{
    BlendMode, ColorStop, MatNode, MaterialGraph, OutputPbrPins,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const MIN_MAX_ITERS: usize = 1;
const MAX_MAX_ITERS: usize = 16;
const MIN_REFINE_SIZE: u32 = 64;
const MAX_REFINE_SIZE: u32 = 512;

/// Configuration controlling closed-loop lookdev refinement ([`run_lookdev_refine`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RefineConfig {
    /// Maximum bounded corrective iterations (`1..=16`, default `6`).
    pub max_iters: usize,
    /// Early-exit target composite score in `0.0..=100.0` (default `85.0`).
    pub target_score: f32,
    /// Square render resolution in pixels (`64..=512`, default `192`).
    pub render_size: u32,
    /// Camera preset name (`"three_quarter"`, `"front"`, etc.).
    pub view: String,
    /// Dominant palette swatch count `k` (`2..=12`, default `5`).
    pub palette_k: usize,
    /// Weight of gameplay readability in composite score (`0.0..=0.5`, default `0.20`).
    /// `composite = (1 - w) * lookdev_alignment + w * readability_score`.
    pub readability_weight: f32,
    /// Enable bounded silhouette aspect-ratio normalization on mesh geometry.
    pub enable_silhouette_scale: bool,
    /// Enable palette swatch & `MaterialGraph` `ColorRamp` alignment on material slots.
    pub enable_palette_alignment: bool,
    /// Enable bounded roughness / metallic contrast tuning.
    pub enable_pbr_contrast: bool,
    /// Gameplay-camera readability audit options evaluated alongside reference lookdev.
    pub audit_options: GameplayAuditOptions,
}

impl Default for RefineConfig {
    fn default() -> Self {
        Self {
            max_iters: 6,
            target_score: 85.0,
            render_size: 192,
            view: "three_quarter".to_owned(),
            palette_k: 5,
            readability_weight: 0.20,
            enable_silhouette_scale: true,
            enable_palette_alignment: true,
            enable_pbr_contrast: true,
            audit_options: GameplayAuditOptions {
                size: 96,
                angles: vec![GameplayAuditAngle::Front, GameplayAuditAngle::ThreeQuarter],
                ..GameplayAuditOptions::default()
            },
        }
    }
}

/// One deterministic bounded corrective action applied during a refinement iteration.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RefineAction {
    pub kind: String,
    pub detail: String,
    pub delta_magnitude: f32,
}

/// Audit record for one evaluation step (iteration `0` = baseline, `1..=max_iters` = candidates).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RefineIteration {
    pub iteration: usize,
    pub actions: Vec<RefineAction>,
    pub lookdev_score: f32,
    pub readability_score: f32,
    pub composite_score: f32,
    pub silhouette_iou: f32,
    pub proportion_similarity: f32,
    pub value_histogram_similarity: f32,
    pub palette_alignment: f32,
    pub accepted: bool,
    pub best_score_so_far: f32,
}

/// Complete JSON-serializable audit trail emitted by [`run_lookdev_refine`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RefineReport {
    pub initial_score: f32,
    pub final_score: f32,
    pub score_improvement: f32,
    pub target_score: f32,
    pub target_reached: bool,
    pub iterations_run: usize,
    pub accepted_iterations: usize,
    pub best_iteration: usize,
    /// Reference-aligned procedural `MaterialGraph` carrying tuned `ColorRamp` stops.
    pub material_graph: MaterialGraph,
    pub initial_lookdev: LookdevAlignmentReport,
    pub final_lookdev: LookdevAlignmentReport,
    pub final_readability: GameplayReadabilityReport,
    pub iterations: Vec<RefineIteration>,
}

/// Refined mesh, tuned PBR materials, best preview PNG, and full [`RefineReport`].
#[derive(Clone, Debug)]
pub struct RefineOutput {
    pub mesh: PolyMesh,
    pub materials: BTreeMap<u32, Material>,
    pub embedded_textures: BTreeMap<String, Vec<u8>>,
    pub best_render_png: Vec<u8>,
    pub report: RefineReport,
}

fn validate_config(config: &RefineConfig) -> Result<CameraView> {
    if !(MIN_MAX_ITERS..=MAX_MAX_ITERS).contains(&config.max_iters) {
        return Err(RenderError::InvalidArgument(format!(
            "refine max_iters must be in {MIN_MAX_ITERS}..={MAX_MAX_ITERS}, got {}",
            config.max_iters
        )));
    }
    if !config.target_score.is_finite() || !(0.0..=100.0).contains(&config.target_score) {
        return Err(RenderError::InvalidArgument(format!(
            "refine target_score must be in 0.0..=100.0, got {}",
            config.target_score
        )));
    }
    if !(MIN_REFINE_SIZE..=MAX_REFINE_SIZE).contains(&config.render_size) {
        return Err(RenderError::InvalidArgument(format!(
            "refine render_size must be in {MIN_REFINE_SIZE}..={MAX_REFINE_SIZE}, got {}",
            config.render_size
        )));
    }
    if !(2..=12).contains(&config.palette_k) {
        return Err(RenderError::InvalidArgument(format!(
            "refine palette_k must be in 2..=12, got {}",
            config.palette_k
        )));
    }
    if !config.readability_weight.is_finite() || !(0.0..=0.5).contains(&config.readability_weight) {
        return Err(RenderError::InvalidArgument(format!(
            "refine readability_weight must be in 0.0..=0.5, got {}",
            config.readability_weight
        )));
    }
    CameraView::parse(&config.view)
}

fn default_cpu_render(
    mesh: &PolyMesh,
    materials: &BTreeMap<u32, Material>,
    embedded_textures: &BTreeMap<String, Vec<u8>>,
    config: &RefineConfig,
) -> Result<Vec<u8>> {
    let view = CameraView::parse(&config.view)?;
    let render_mats = render_materials_from_pbr(materials);
    let shading = if !materials.is_empty() || !embedded_textures.is_empty() {
        ShadingMode::Material
    } else {
        ShadingMode::Clay
    };
    let opts = RenderOptions {
        view,
        size: config.render_size,
        wireframe: false,
        annotate: false,
        labels: false,
        shading,
        aa: true,
        ao: true,
        perspective: false,
        section_plane: None,
        materials: &render_mats,
        pbr_materials: materials,
        embedded_textures,
        role_labels: &[],
        camera: CameraOverride::default(),
        overlays: OverlayFlags::default(),
        overlay_data: RenderOverlayData::default(),
    };
    Ok(render_png(mesh, &opts)?.png_bytes)
}

/// Run closed-loop lookdev & readability refinement using `mesh_render`'s deterministic CPU PBR
/// rasterizer.
pub fn run_lookdev_refine(
    mesh: &PolyMesh,
    materials: &BTreeMap<u32, Material>,
    embedded_textures: &BTreeMap<String, Vec<u8>>,
    reference_png: &[u8],
    config: &RefineConfig,
) -> Result<RefineOutput> {
    run_lookdev_refine_with_renderer(
        mesh,
        materials,
        embedded_textures,
        reference_png,
        config,
        default_cpu_render,
    )
}

/// Run closed-loop lookdev & readability refinement with a caller-supplied renderer closure
/// (e.g., `mesh_gpu::pbr_renderer::GpuPbrRenderer` for `--gpu` hardware rendering).
pub fn run_lookdev_refine_with_renderer<F>(
    mesh: &PolyMesh,
    materials: &BTreeMap<u32, Material>,
    embedded_textures: &BTreeMap<String, Vec<u8>>,
    reference_png: &[u8],
    config: &RefineConfig,
    mut render_fn: F,
) -> Result<RefineOutput>
where
    F: FnMut(
        &PolyMesh,
        &BTreeMap<u32, Material>,
        &BTreeMap<String, Vec<u8>>,
        &RefineConfig,
    ) -> Result<Vec<u8>>,
{
    let _view = validate_config(config)?;
    if mesh.vertices.is_empty() || mesh.faces.is_empty() {
        return Err(RenderError::InvalidArgument(
            "cannot refine an empty PolyMesh".into(),
        ));
    }
    if reference_png.is_empty() {
        return Err(RenderError::InvalidArgument(
            "reference PNG bytes must be non-empty".into(),
        ));
    }

    let w_read = config.readability_weight;
    let w_look = 1.0 - w_read;

    let mut best_mesh = mesh.clone();
    let mut best_materials = ensure_slot_materials(&best_mesh, materials);
    let best_textures = embedded_textures.clone();

    // Iteration 0: baseline evaluation.
    let mut best_png = render_fn(&best_mesh, &best_materials, &best_textures, config)?;
    let initial_lookdev =
        score_against_reference_with_k(&best_png, reference_png, config.palette_k)?;
    let mut best_lookdev = initial_lookdev.clone();
    let mut best_readability = audit_gameplay_readability(
        &best_mesh,
        &best_materials,
        &best_textures,
        &BTreeMap::new(),
        &config.audit_options,
    )?;

    let initial_score = round2(
        w_look * best_lookdev.overall_alignment_score
            + w_read * best_readability.overall_readability_score,
    );
    let mut best_score = initial_score;
    let mut best_iteration = 0usize;
    let mut accepted_iterations = 0usize;
    let mut material_graph = build_aligned_material_graph(
        &best_lookdev.reference_palette.material_graph_stops,
        &best_materials,
    );

    let mut iterations = Vec::with_capacity(config.max_iters + 1);
    iterations.push(RefineIteration {
        iteration: 0,
        actions: Vec::new(),
        lookdev_score: round2(best_lookdev.overall_alignment_score),
        readability_score: round2(best_readability.overall_readability_score),
        composite_score: initial_score,
        silhouette_iou: best_lookdev.silhouette_iou,
        proportion_similarity: best_lookdev.proportion_similarity,
        value_histogram_similarity: best_lookdev.value_histogram_similarity,
        palette_alignment: best_lookdev.palette_alignment,
        accepted: true,
        best_score_so_far: best_score,
    });

    let mut step_damping = 1.0f32;
    let mut cumulative_aspect_scale = 1.0f32;
    let mut iterations_run = 0usize;

    for iter in 1..=config.max_iters {
        if best_score >= config.target_score || step_damping < 0.08 {
            break;
        }
        iterations_run = iter;

        let mut cand_mesh = best_mesh.clone();
        let mut cand_materials = best_materials.clone();
        let mut actions = Vec::new();
        let mut cand_aspect_scale = cumulative_aspect_scale;

        // 1. Silhouette aspect/scale normalization toward reference proportion.
        if config.enable_silhouette_scale
            && best_lookdev.candidate_aspect_ratio > 0.05
            && best_lookdev.reference_aspect_ratio > 0.05
        {
            let ratio = best_lookdev.reference_aspect_ratio / best_lookdev.candidate_aspect_ratio;
            if (ratio - 1.0).abs() > 0.025 {
                let raw_step = 1.0 + (ratio - 1.0) * 0.72 * step_damping;
                let bounded_step = raw_step.clamp(0.74, 1.36);
                let next_cum = (cand_aspect_scale * bounded_step).clamp(0.40, 2.50);
                let effective_step = next_cum / cand_aspect_scale;
                if (effective_step - 1.0).abs() > 0.005 {
                    let s_xy = effective_step.sqrt();
                    let s_z = 1.0 / s_xy;
                    scale_mesh_around_centroid(&mut cand_mesh, [s_xy, s_xy, s_z]);
                    cand_aspect_scale = next_cum;
                    actions.push(RefineAction {
                        kind: "silhouette_aspect_normalize".into(),
                        detail: format!(
                            "scaled XY by {s_xy:.3} and Z by {s_z:.3} (aspect {:.3} -> target {:.3})",
                            best_lookdev.candidate_aspect_ratio,
                            best_lookdev.reference_aspect_ratio
                        ),
                        delta_magnitude: round4((effective_step - 1.0).abs()),
                    });
                }
            }
        }

        // 2. Palette & MaterialGraph ColorRamp swatch alignment + value matching.
        if config.enable_palette_alignment && !best_lookdev.reference_palette.swatches.is_empty() {
            let swatches = &best_lookdev.reference_palette.swatches;
            let luma_gain = if best_lookdev.candidate_mean_luminance > 0.02
                && best_lookdev.reference_mean_luminance > 0.02
            {
                let raw_gain =
                    best_lookdev.reference_mean_luminance / best_lookdev.candidate_mean_luminance;
                (1.0 + (raw_gain - 1.0) * 0.45 * step_damping).clamp(0.75, 1.40)
            } else {
                1.0
            };
            let blend = (0.78 * step_damping).clamp(0.14, 0.94);
            let mut max_color_delta = 0.0f32;
            let slot_count = cand_materials.len();

            for (idx, mat) in cand_materials.values_mut().enumerate() {
                let sw_idx = if slot_count > 1 {
                    idx % swatches.len()
                } else {
                    0
                };
                let target_lin = swatches[sw_idx].linear_rgb;
                for (c, &t_lin) in target_lin.iter().enumerate() {
                    let target = (t_lin * luma_gain).clamp(0.01, 0.98);
                    let prev = mat.base_color[c];
                    let next = (prev + (target - prev) * blend).clamp(0.01, 0.98);
                    max_color_delta = max_color_delta.max((next - prev).abs());
                    mat.base_color[c] = next;
                }
            }

            if max_color_delta > 1e-3 {
                actions.push(RefineAction {
                    kind: "palette_swatch_align".into(),
                    detail: format!(
                        "aligned {slot_count} material slot(s) to {} reference swatches (blend={blend:.2}, luma_gain={luma_gain:.2})",
                        swatches.len()
                    ),
                    delta_magnitude: round4(max_color_delta),
                });
            }
        }

        // 3. Roughness & metallic contrast tuning from luminance spread + Sobel gradient energy.
        if config.enable_pbr_contrast {
            let cand_std = best_lookdev.candidate_luminance_std;
            let ref_std = best_lookdev.reference_luminance_std;
            let sobel = best_readability.mean_sobel_gradient_energy;
            let min_sobel = config.audit_options.min_shading_gradient_energy;

            let mut max_pbr_delta = 0.0f32;
            let need_more_contrast = cand_std + 0.015 < ref_std || sobel < min_sobel;
            let need_softer_contrast = cand_std > ref_std + 0.045;

            if need_more_contrast || need_softer_contrast {
                let rough_delta = if need_more_contrast {
                    -0.11 * step_damping
                } else {
                    0.10 * step_damping
                };
                let metal_delta = if need_more_contrast {
                    0.07 * step_damping
                } else {
                    -0.06 * step_damping
                };
                for (idx, mat) in cand_materials.values_mut().enumerate() {
                    let prev_r = mat.roughness;
                    let prev_m = mat.metallic;
                    let slot_sign = if idx % 2 == 0 { 1.0 } else { 0.6 };
                    mat.roughness = (prev_r + rough_delta * slot_sign).clamp(0.18, 0.92);
                    mat.metallic = (prev_m + metal_delta * slot_sign).clamp(0.0, 0.85);
                    max_pbr_delta = max_pbr_delta
                        .max((mat.roughness - prev_r).abs())
                        .max((mat.metallic - prev_m).abs());
                }
                if max_pbr_delta > 1e-3 {
                    actions.push(RefineAction {
                        kind: "pbr_contrast_tune".into(),
                        detail: format!(
                            "adjusted roughness/metallic contrast (cand_std={cand_std:.3}, ref_std={ref_std:.3}, sobel={sobel:.3})"
                        ),
                        delta_magnitude: round4(max_pbr_delta),
                    });
                }
            }
        }

        if actions.is_empty() {
            step_damping *= 0.5;
            continue;
        }

        let cand_png = render_fn(&cand_mesh, &cand_materials, &best_textures, config)?;
        let cand_lookdev =
            score_against_reference_with_k(&cand_png, reference_png, config.palette_k)?;
        let cand_readability = audit_gameplay_readability(
            &cand_mesh,
            &cand_materials,
            &best_textures,
            &BTreeMap::new(),
            &config.audit_options,
        )?;
        let cand_composite = round2(
            w_look * cand_lookdev.overall_alignment_score
                + w_read * cand_readability.overall_readability_score,
        );

        let accepted = cand_composite > best_score + 1e-4;
        if accepted {
            best_mesh = cand_mesh;
            best_materials = cand_materials;
            best_png = cand_png;
            best_lookdev = cand_lookdev.clone();
            best_readability = cand_readability.clone();
            best_score = cand_composite;
            best_iteration = iter;
            accepted_iterations += 1;
            cumulative_aspect_scale = cand_aspect_scale;
            material_graph = build_aligned_material_graph(
                &best_lookdev.reference_palette.material_graph_stops,
                &best_materials,
            );
            step_damping = (step_damping * 0.80).max(0.18);
        } else {
            step_damping *= 0.5;
        }

        iterations.push(RefineIteration {
            iteration: iter,
            actions,
            lookdev_score: round2(cand_lookdev.overall_alignment_score),
            readability_score: round2(cand_readability.overall_readability_score),
            composite_score: cand_composite,
            silhouette_iou: cand_lookdev.silhouette_iou,
            proportion_similarity: cand_lookdev.proportion_similarity,
            value_histogram_similarity: cand_lookdev.value_histogram_similarity,
            palette_alignment: cand_lookdev.palette_alignment,
            accepted,
            best_score_so_far: best_score,
        });
    }

    let report = RefineReport {
        initial_score,
        final_score: best_score,
        score_improvement: round2(best_score - initial_score),
        target_score: config.target_score,
        target_reached: best_score >= config.target_score,
        iterations_run,
        accepted_iterations,
        best_iteration,
        material_graph,
        initial_lookdev,
        final_lookdev: best_lookdev,
        final_readability: best_readability,
        iterations,
    };

    Ok(RefineOutput {
        mesh: best_mesh,
        materials: best_materials,
        embedded_textures: best_textures,
        best_render_png: best_png,
        report,
    })
}

fn ensure_slot_materials(
    mesh: &PolyMesh,
    input: &BTreeMap<u32, Material>,
) -> BTreeMap<u32, Material> {
    let mut out = input.clone();
    let slots: BTreeSet<u32> = mesh.faces.values().map(|f| f.material).collect();
    for slot in slots {
        out.entry(slot).or_insert_with(|| Material {
            name: Some(format!("slot_{slot}")),
            base_color: [0.68, 0.68, 0.70, 1.0],
            metallic: 0.05,
            roughness: 0.55,
            ..Material::default()
        });
    }
    if out.is_empty() {
        out.insert(
            0,
            Material {
                name: Some("slot_0".into()),
                base_color: [0.68, 0.68, 0.70, 1.0],
                metallic: 0.05,
                roughness: 0.55,
                ..Material::default()
            },
        );
    }
    out
}

fn scale_mesh_around_centroid(mesh: &mut PolyMesh, scale: [f32; 3]) {
    if mesh.vertices.is_empty() {
        return;
    }
    let mut sum = [0.0f64; 3];
    for p in mesh.vertices.values() {
        sum[0] += f64::from(p[0]);
        sum[1] += f64::from(p[1]);
        sum[2] += f64::from(p[2]);
    }
    let inv = 1.0 / (mesh.vertices.len() as f64);
    let center = [sum[0] * inv, sum[1] * inv, sum[2] * inv];

    for p in mesh.vertices.values_mut() {
        p[0] = (center[0] + (f64::from(p[0]) - center[0]) * f64::from(scale[0])) as f32;
        p[1] = (center[1] + (f64::from(p[1]) - center[1]) * f64::from(scale[1])) as f32;
        p[2] = (center[2] + (f64::from(p[2]) - center[2]) * f64::from(scale[2])) as f32;
    }
}

fn build_aligned_material_graph(
    stops: &[ColorStop],
    materials: &BTreeMap<u32, Material>,
) -> MaterialGraph {
    let ramp_stops = if stops.len() >= 2 {
        stops.to_vec()
    } else {
        let base = materials
            .values()
            .next()
            .map(|m| [m.base_color[0], m.base_color[1], m.base_color[2]])
            .unwrap_or([0.65, 0.65, 0.65]);
        vec![
            ColorStop {
                position: 0.0,
                color: [base[0] * 0.5, base[1] * 0.5, base[2] * 0.5],
            },
            ColorStop {
                position: 1.0,
                color: base,
            },
        ]
    };

    let (mean_metallic, mean_roughness) = if materials.is_empty() {
        (0.08, 0.52)
    } else {
        let n = materials.len() as f32;
        let m = materials.values().map(|mat| mat.metallic).sum::<f32>() / n;
        let r = materials.values().map(|mat| mat.roughness).sum::<f32>() / n;
        (m.clamp(0.0, 1.0), r.clamp(0.08, 0.95))
    };

    let mut nodes = BTreeMap::new();
    nodes.insert("ao".into(), MatNode::AoMask { power: 1.0 });
    nodes.insert(
        "curvature".into(),
        MatNode::CurvatureMask {
            gain: 1.6,
            bias: 0.5,
        },
    );
    nodes.insert(
        "palette_ramp".into(),
        MatNode::ColorRamp {
            input: "curvature".into(),
            stops: ramp_stops,
        },
    );
    nodes.insert(
        "shadow_tint".into(),
        MatNode::ConstantColor {
            rgb: [0.22, 0.22, 0.24],
        },
    );
    nodes.insert(
        "albedo_blend".into(),
        MatNode::BlendColor {
            mode: BlendMode::Multiply,
            a: "palette_ramp".into(),
            b: "shadow_tint".into(),
            factor: "ao".into(),
        },
    );
    nodes.insert(
        "metallic_val".into(),
        MatNode::ConstantScalar {
            value: round4(mean_metallic),
        },
    );
    nodes.insert(
        "roughness_val".into(),
        MatNode::ConstantScalar {
            value: round4(mean_roughness),
        },
    );

    MaterialGraph {
        nodes,
        output: OutputPbrPins {
            base_color: "albedo_blend".into(),
            metallic: "metallic_val".into(),
            roughness: "roughness_val".into(),
            height: None,
            normal: None,
            ao: Some("ao".into()),
            emissive: None,
        },
    }
}

#[inline]
fn round2(v: f32) -> f32 {
    (v * 100.0).round() / 100.0
}

#[inline]
fn round4(v: f32) -> f32 {
    (v * 10_000.0).round() / 10_000.0
}
