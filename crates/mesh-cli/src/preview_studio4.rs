//! Studio 4.0 live inspection payload builders for `mold preview`.
//!
//! Computes deterministic, `#![forbid(unsafe_code)]`, `BTreeMap`-ordered inspection data for:
//! - **NavMesh & Links** (`navmesh_overlay`): walkable convex polygons, portal edges,
//!   parabolic off-mesh link arcs, and `TrimeshBvh` sightline ray checks.
//! - **Clipping Heatmap** (`clipping_heatmap`): per-vertex penetration depth heat values
//!   (`0.0..=1.0`), worst depth, offending bones, and pose/clip frame scrubber metadata.
//! - **Trim-Sheet UV Inspector** (`trim_sheet_inspector`): per-triangle UV0 band assignment
//!   against `TrimSheetSpec::medieval_stone_kit()`, V-bleed diagnostics, and texel density.
//! - **Gameplay Readability HUD** (`readability_hud`): 12m third-person perceptual readability
//!   score, silhouette/contrast/Sobel metrics, and actionable `ReadabilityWarning`s.

use mesh_model::{
    FaceId, FaceShading, PolyFace, PolyMesh, VertexId,
    game::export::Material,
    moldpack::{PackAsset, PackMesh, PackSkin, WorldPhysicsNav},
};
#[cfg(test)]
use mesh_model::{
    character_skin::Definition as CharacterSkin,
    game::{PoseClippingOptions, audit_pose_clipping},
};
use mesh_render::{GameplayAuditOptions, audit_gameplay_readability};
use mesh_world::TrimSheetSpec;
#[cfg(test)]
use mold_runtime::Clip;
use mold_runtime::{NO_NEIGHBOR, NavMesh, TrimeshBvh};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};

const NAVMESH_LIFT_Z: f32 = 0.03;
const OFF_MESH_ARC_SEGMENTS: usize = 12;
const DEFAULT_CLIP_PENETRATION_TOL: f64 = 0.001;
const DEFAULT_CLIP_MAX_SEARCH: f64 = 0.15;
const TRIM_BAND_COLORS: &[[f32; 3]] = &[
    [0.36, 0.56, 0.78], // stone_foundation — cool slate blue
    [0.72, 0.67, 0.56], // ashlar_wall — warm limestone
    [0.86, 0.58, 0.28], // carved_frieze — sandstone amber
    [0.34, 0.76, 0.64], // cornice — verdigris teal
    [0.64, 0.42, 0.24], // timber_beam — oak sienna
    [0.58, 0.62, 0.70], // iron_rivet — forged steel
    [0.74, 0.46, 0.84], // arch_voussoir — royal amethyst
];
const TRIM_BLEED_COLOR: [f32; 3] = [1.0, 0.12, 0.45];

/// Lightweight summary of Studio 4.0 / 4.1 inspection results attached to preview manifests/summaries.
#[derive(Clone, Debug, Default)]
pub(crate) struct Studio4Summary {
    pub has_navmesh: bool,
    pub navmesh_polys: usize,
    pub navmesh_off_mesh_links: usize,
    pub has_clipping_heatmap: bool,
    pub clipping_penetrating_vertices: usize,
    pub clipping_worst_depth: f32,
    pub has_trim_sheet: bool,
    pub trim_sheet_bleed_triangles: usize,
    pub readability_score: Option<f32>,
    pub readability_warnings: usize,
    pub has_splatmap: bool,
    pub splatmap_uri: Option<String>,
    pub has_wind_weights: bool,
}

#[inline]
fn vec_sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn vec_add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
fn vec_scale(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

#[inline]
fn vec_dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn vec_cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[inline]
fn f32_to_f64_3(v: [f32; 3]) -> [f64; 3] {
    [f64::from(v[0]), f64::from(v[1]), f64::from(v[2])]
}

fn select_named_record<'a, T>(
    map: &'a BTreeMap<String, T>,
    scene_name: Option<&str>,
    suffix: &str,
) -> Option<(&'a str, &'a T)> {
    if map.is_empty() {
        return None;
    }
    if let Some(name) = scene_name {
        if let Some((k, v)) = map.get_key_value(name) {
            return Some((k.as_str(), v));
        }
        let with_suffix = format!("{name}{suffix}");
        if let Some((k, v)) = map.get_key_value(&with_suffix) {
            return Some((k.as_str(), v));
        }
        if let Some((k, v)) = map.iter().find(|(k, _)| k.starts_with(name)) {
            return Some((k.as_str(), v));
        }
    }
    map.iter().next().map(|(k, v)| (k.as_str(), v))
}

fn sample_off_mesh_arc(start: [f32; 3], end: [f32; 3], lift_z: f32) -> Vec<[f32; 3]> {
    let dx = f64::from(end[0]) - f64::from(start[0]);
    let dy = f64::from(end[1]) - f64::from(start[1]);
    let dz = f64::from(end[2]) - f64::from(start[2]);
    let dist = (dx * dx + dy * dy + dz * dz).sqrt();
    let apex_lift = (dist * 0.22).clamp(0.45, 3.5);
    let mut pts = Vec::with_capacity(OFF_MESH_ARC_SEGMENTS + 1);
    for i in 0..=OFF_MESH_ARC_SEGMENTS {
        let t = (i as f64) / (OFF_MESH_ARC_SEGMENTS as f64);
        let parabola = 4.0 * t * (1.0 - t) * apex_lift;
        let x = f64::from(start[0]) + dx * t;
        let y = f64::from(start[1]) + dy * t;
        let z = f64::from(start[2]) + dz * t + parabola + f64::from(lift_z);
        pts.push([x as f32, y as f32, z as f32]);
    }
    pts
}

fn sample_bvh_sightlines(nav: Option<&NavMesh>, bvh: Option<&TrimeshBvh>) -> Vec<Value> {
    let Some(bvh) = bvh else {
        return Vec::new();
    };
    if bvh.indices.is_empty() {
        return Vec::new();
    }

    let mut candidate_pairs: Vec<([f32; 3], [f32; 3], String)> = Vec::new();
    if let Some(nav) = nav {
        // Sightlines along off-mesh links at eye height (+1.5m Z).
        for (idx, link) in nav.off_mesh_links.iter().take(6).enumerate() {
            candidate_pairs.push((
                [link.start[0], link.start[1], link.start[2] + 1.5],
                [link.end[0], link.end[1], link.end[2] + 1.5],
                format!("link_{idx}_sightline"),
            ));
        }
        // Sightline between extreme walkable polygon centroids (diagonal zone sightline).
        if nav.polys.len() >= 2 {
            let mut min_poly = 0usize;
            let mut max_poly = 0usize;
            for (i, poly) in nav.polys.iter().enumerate() {
                let score = poly.center[0] + poly.center[1];
                let min_score = nav.polys[min_poly].center[0] + nav.polys[min_poly].center[1];
                let max_score = nav.polys[max_poly].center[0] + nav.polys[max_poly].center[1];
                if score < min_score {
                    min_poly = i;
                }
                if score > max_score {
                    max_poly = i;
                }
            }
            if min_poly != max_poly {
                let a = nav.polys[min_poly].center;
                let b = nav.polys[max_poly].center;
                candidate_pairs.push((
                    [a[0], a[1], a[2] + 1.5],
                    [b[0], b[1], b[2] + 1.5],
                    "zone_diagonal_sightline".to_owned(),
                ));
            }
        }
    }

    let mut rays = Vec::with_capacity(candidate_pairs.len());
    for (start, end, label) in candidate_pairs {
        let diff = [end[0] - start[0], end[1] - start[1], end[2] - start[2]];
        let dist = (diff[0] * diff[0] + diff[1] * diff[1] + diff[2] * diff[2]).sqrt();
        if !dist.is_finite() || dist <= 1e-4 {
            continue;
        }
        let dir = [diff[0] / dist, diff[1] / dist, diff[2] / dist];
        let hit = bvh.raycast(start, dir, dist);
        let clear = hit.is_none();
        let hit_point = hit.map(|h| h.position);
        rays.push(json!({
            "label": label,
            "start": start,
            "end": end,
            "distance": dist,
            "clear": clear,
            "hit_point": hit_point,
        }));
    }
    rays
}

/// Build the Studio 4.0 `navmesh_overlay` JSON payload from decoded [`WorldPhysicsNav`].
pub(crate) fn build_navmesh_overlay(
    world: &WorldPhysicsNav,
    scene_name: Option<&str>,
) -> Option<Value> {
    if world.is_empty() {
        return None;
    }
    let nav_entry = select_named_record(&world.navmeshes, scene_name, "_navmesh");
    let bvh_entry = select_named_record(&world.trimesh_bvhs, scene_name, "_bvh");
    if nav_entry.is_none() && bvh_entry.is_none() {
        return None;
    }

    let mut walkable_triangles: Vec<[[f32; 3]; 3]> = Vec::new();
    let mut boundary_edges: Vec<[[f32; 3]; 2]> = Vec::new();
    let mut internal_portal_edges: Vec<[[f32; 3]; 2]> = Vec::new();
    let mut portals_json: Vec<Value> = Vec::new();
    let mut off_mesh_links_json: Vec<Value> = Vec::new();

    let (
        navmesh_name,
        poly_count,
        vertex_count,
        portal_count,
        off_mesh_link_count,
        cell_size,
        agent_height,
        agent_radius,
    ) = if let Some((name, nav)) = nav_entry {
        let mut seen_internal: BTreeSet<(u32, u32)> = BTreeSet::new();
        for (poly_idx, poly) in nav.polys.iter().enumerate() {
            let n = poly.vertices.len();
            if n < 3 {
                continue;
            }
            let lift = |vi: u32| -> Option<[f32; 3]> {
                nav.vertices
                    .get(vi as usize)
                    .map(|&p| [p[0], p[1], p[2] + NAVMESH_LIFT_Z])
            };
            if let Some(v0) = lift(poly.vertices[0]) {
                for k in 1..(n - 1) {
                    if let (Some(v1), Some(v2)) =
                        (lift(poly.vertices[k]), lift(poly.vertices[k + 1]))
                    {
                        walkable_triangles.push([v0, v1, v2]);
                    }
                }
            }
            for e in 0..n {
                let va = poly.vertices[e];
                let vb = poly.vertices[(e + 1) % n];
                let (Some(pa), Some(pb)) = (lift(va), lift(vb)) else {
                    continue;
                };
                let neighbor = poly.neighbors.get(e).copied().unwrap_or(NO_NEIGHBOR);
                if neighbor == NO_NEIGHBOR {
                    boundary_edges.push([pa, pb]);
                } else {
                    let key = if va <= vb { (va, vb) } else { (vb, va) };
                    if seen_internal.insert(key) {
                        internal_portal_edges.push([pa, pb]);
                    }
                }
            }
            let _ = poly_idx;
        }

        for portal in &nav.portals {
            let left = [
                portal.left[0],
                portal.left[1],
                portal.left[2] + NAVMESH_LIFT_Z * 1.5,
            ];
            let right = [
                portal.right[0],
                portal.right[1],
                portal.right[2] + NAVMESH_LIFT_Z * 1.5,
            ];
            portals_json.push(json!({
                "left": left,
                "right": right,
                "poly_index": portal.poly_index,
                "chunk_id": portal.chunk_id,
                "target_chunk_id": portal.target_chunk_id,
                "target_poly_index": portal.target_poly_index,
            }));
        }

        for link in &nav.off_mesh_links {
            let arc = sample_off_mesh_arc(link.start, link.end, NAVMESH_LIFT_Z * 2.0);
            off_mesh_links_json.push(json!({
                "start": [link.start[0], link.start[1], link.start[2] + NAVMESH_LIFT_Z * 2.0],
                "end": [link.end[0], link.end[1], link.end[2] + NAVMESH_LIFT_Z * 2.0],
                "arc": arc,
                "start_poly": link.start_poly,
                "end_poly": link.end_poly,
                "radius": link.radius,
                "bidirectional": link.bidirectional,
                "cost_multiplier": link.cost_multiplier,
                "flags": link.flags,
            }));
        }

        (
            name.to_owned(),
            nav.polys.len(),
            nav.vertices.len(),
            nav.portals.len(),
            nav.off_mesh_links.len(),
            nav.cell_size,
            nav.agent_height,
            nav.agent_radius,
        )
    } else {
        (String::new(), 0, 0, 0, 0, 0.0, 0.0, 0.0)
    };

    let (bvh_name, bvh_triangles, bvh_nodes) = if let Some((name, bvh)) = bvh_entry {
        (name.to_owned(), bvh.indices.len(), bvh.nodes.len())
    } else {
        (String::new(), 0, 0)
    };

    let sightlines = sample_bvh_sightlines(nav_entry.map(|(_, n)| n), bvh_entry.map(|(_, b)| b));

    Some(json!({
        "navmesh_name": navmesh_name,
        "bvh_name": bvh_name,
        "poly_count": poly_count,
        "vertex_count": vertex_count,
        "portal_count": portal_count,
        "internal_portal_count": internal_portal_edges.len(),
        "off_mesh_link_count": off_mesh_link_count,
        "bvh_triangles": bvh_triangles,
        "bvh_nodes": bvh_nodes,
        "cell_size": cell_size,
        "agent_height": agent_height,
        "agent_radius": agent_radius,
        "walkable_triangles": walkable_triangles,
        "boundary_edges": boundary_edges,
        "internal_portal_edges": internal_portal_edges,
        "portals": portals_json,
        "off_mesh_links": off_mesh_links_json,
        "sightlines": sightlines,
    }))
}

fn trim_band_color(idx: usize) -> [f32; 3] {
    TRIM_BAND_COLORS[idx % TRIM_BAND_COLORS.len()]
}

/// Build the Studio 4.0 `trim_sheet_inspector` payload for UV0 band occupancy and V-bleed checks.
pub(crate) fn build_trim_sheet_inspector(
    positions: &[[f32; 3]],
    triangles: &[[u32; 3]],
    corner_uvs: &[[[f32; 2]; 3]],
    spec: &TrimSheetSpec,
) -> Option<Value> {
    if triangles.is_empty() || corner_uvs.len() != triangles.len() || spec.bands.is_empty() {
        return None;
    }

    let band_count = spec.bands.len();
    let padded_ranges: Vec<(f32, f32)> = spec.bands.iter().map(|b| b.padded_v_range()).collect();
    let mut band_tri_counts = vec![0usize; band_count];
    let mut band_bleed_counts = vec![0usize; band_count];
    let mut triangle_bands = Vec::with_capacity(triangles.len());
    let mut bleed_triangles = 0usize;

    let mut texel_density_sum = 0.0f64;
    let mut texel_density_samples = 0usize;
    let tex_size = f64::from(spec.texture_size.max(1));

    for (tri_idx, &tri) in triangles.iter().enumerate() {
        let uvs = corner_uvs[tri_idx];
        let v0 = uvs[0][1];
        let v1 = uvs[1][1];
        let v2 = uvs[2][1];
        let all_finite = uvs.iter().all(|uv| uv[0].is_finite() && uv[1].is_finite());

        if !all_finite {
            triangle_bands.push(-1i32);
            bleed_triangles += 1;
            continue;
        }

        let v_min_tri = v0.min(v1).min(v2);
        let v_max_tri = v0.max(v1).max(v2);
        let v_center = (v0 + v1 + v2) / 3.0;

        let matched_band = spec.bands.iter().enumerate().find_map(|(idx, band)| {
            let hi_ok = if idx + 1 == band_count {
                v_center <= band.v_max + 1e-5
            } else {
                v_center < band.v_max
            };
            (v_center >= band.v_min - 1e-5 && hi_ok).then_some(idx)
        });

        match matched_band {
            Some(bi) => {
                let (pad_lo, pad_hi) = padded_ranges[bi];
                let bleeds = v_min_tri < pad_lo - 1e-4 || v_max_tri > pad_hi + 1e-4;
                if bleeds {
                    bleed_triangles += 1;
                    band_bleed_counts[bi] += 1;
                    triangle_bands.push(-1i32);
                } else {
                    band_tri_counts[bi] += 1;
                    triangle_bands.push(bi as i32);
                }
            }
            None => {
                bleed_triangles += 1;
                triangle_bands.push(-1i32);
            }
        }

        if let (Some(&p0), Some(&p1), Some(&p2)) = (
            positions.get(tri[0] as usize),
            positions.get(tri[1] as usize),
            positions.get(tri[2] as usize),
        ) {
            let e1 = vec_sub(f32_to_f64_3(p1), f32_to_f64_3(p0));
            let e2 = vec_sub(f32_to_f64_3(p2), f32_to_f64_3(p0));
            let cr = vec_cross(e1, e2);
            let world_area = 0.5 * vec_dot(cr, cr).sqrt();
            let du1 = f64::from(uvs[1][0]) - f64::from(uvs[0][0]);
            let dv1 = f64::from(uvs[1][1]) - f64::from(uvs[0][1]);
            let du2 = f64::from(uvs[2][0]) - f64::from(uvs[0][0]);
            let dv2 = f64::from(uvs[2][1]) - f64::from(uvs[0][1]);
            let uv_area = 0.5 * (du1 * dv2 - du2 * dv1).abs();
            if world_area > 1e-9 && uv_area > 1e-12 {
                let density = (uv_area / world_area).sqrt() * tex_size;
                if density.is_finite() {
                    texel_density_sum += density;
                    texel_density_samples += 1;
                }
            }
        }
    }

    let mean_texels_per_meter = if texel_density_samples > 0 {
        (texel_density_sum / (texel_density_samples as f64)) as f32
    } else {
        0.0
    };
    let bleed_ratio = (bleed_triangles as f32) / (triangles.len() as f32);

    let bands_json: Vec<Value> = spec
        .bands
        .iter()
        .enumerate()
        .map(|(idx, band)| {
            let (pad_lo, pad_hi) = padded_ranges[idx];
            json!({
                "index": idx,
                "name": band.name,
                "v_min": band.v_min,
                "v_max": band.v_max,
                "padded_v_min": pad_lo,
                "padded_v_max": pad_hi,
                "color": trim_band_color(idx),
                "triangle_count": band_tri_counts[idx],
                "bleed_count": band_bleed_counts[idx],
            })
        })
        .collect();

    Some(json!({
        "spec_name": spec.name,
        "texture_size": spec.texture_size,
        "target_texel_density": spec.target_texel_density,
        "triangle_count": triangles.len(),
        "bleed_triangles": bleed_triangles,
        "bleed_ratio": bleed_ratio,
        "passed": bleed_triangles == 0,
        "mean_texels_per_meter": mean_texels_per_meter,
        "bleed_color": TRIM_BLEED_COLOR,
        "bands": bands_json,
        "triangle_bands": triangle_bands,
    }))
}

fn polymesh_from_indexed_triangles(
    positions: &[[f32; 3]],
    triangles: &[[u32; 3]],
    corner_uvs: &[[[f32; 2]; 3]],
    triangle_materials: &[u32],
) -> PolyMesh {
    let mut mesh = PolyMesh::default();
    let v_base = 1u64;
    for (idx, &pos) in positions.iter().enumerate() {
        mesh.vertices.insert(VertexId(v_base + idx as u64), pos);
    }
    let f_base = v_base + positions.len() as u64;
    let has_uvs = corner_uvs.len() == triangles.len();
    let mut next_f = f_base;
    for (ti, &tri) in triangles.iter().enumerate() {
        if tri[0] == tri[1]
            || tri[1] == tri[2]
            || tri[2] == tri[0]
            || (tri[0] as usize) >= positions.len()
            || (tri[1] as usize) >= positions.len()
            || (tri[2] as usize) >= positions.len()
        {
            continue;
        }
        let uvs = if has_uvs {
            corner_uvs[ti].to_vec()
        } else {
            Vec::new()
        };
        let mat = triangle_materials.get(ti).copied().unwrap_or(0);
        mesh.faces.insert(
            FaceId(next_f),
            PolyFace {
                quad_diagonal: None,
                shading: FaceShading::Smooth,
                vertices: vec![
                    VertexId(v_base + u64::from(tri[0])),
                    VertexId(v_base + u64::from(tri[1])),
                    VertexId(v_base + u64::from(tri[2])),
                ],
                corner_uvs: uvs,
                material: mat,
                hole_starts: Vec::new(),
                hole_names: Vec::new(),
            },
        );
        next_f += 1;
    }
    mesh.next_id = next_f;
    mesh
}

/// Build the Studio 4.0 `readability_hud` payload via `mesh_render::audit_gameplay_readability`.
pub(crate) fn build_readability_hud(
    positions: &[[f32; 3]],
    triangles: &[[u32; 3]],
    corner_uvs: &[[[f32; 2]; 3]],
    triangle_materials: &[u32],
    materials: &BTreeMap<u32, Material>,
    textures: &BTreeMap<String, Vec<u8>>,
) -> Option<Value> {
    if positions.is_empty() || triangles.is_empty() {
        return None;
    }
    let poly =
        polymesh_from_indexed_triangles(positions, triangles, corner_uvs, triangle_materials);
    if poly.faces.is_empty() {
        return None;
    }
    let mut opts = GameplayAuditOptions::third_person_12m();
    // Keep preview startup responsive on large meshes while preserving exact 12m framing math.
    if triangles.len() > 2_000 {
        opts.size = 128;
    }
    let report =
        audit_gameplay_readability(&poly, materials, textures, &BTreeMap::new(), &opts).ok()?;

    let warnings: Vec<Value> = report
        .warnings
        .iter()
        .map(|w| {
            json!({
                "code": w.code,
                "severity": w.severity,
                "message": w.message,
                "metric_value": w.metric_value,
                "threshold": w.threshold,
            })
        })
        .collect();

    Some(json!({
        "preset": "third_person_12m",
        "camera_distance": report.camera_distance,
        "fov_deg": report.fov_deg,
        "elevation_deg": report.elevation_deg,
        "overall_readability_score": report.overall_readability_score,
        "passed": report.passed,
        "mean_silhouette_coverage": report.mean_silhouette_coverage,
        "mean_aspect_ratio": report.mean_aspect_ratio,
        "mean_isoperimetric_complexity": report.mean_isoperimetric_complexity,
        "mean_distinctiveness": report.mean_distinctiveness,
        "total_negative_space_pockets": report.total_negative_space_pockets,
        "focal_vs_body_luminance_contrast": report.focal_vs_body_luminance_contrast,
        "mean_sobel_gradient_energy": report.mean_sobel_gradient_energy,
        "warnings": warnings,
    }))
}

// ============================================================================
// Clipping Heatmap — Deterministic Signed-Distance & Pose-Swept Evaluator
// ============================================================================

#[derive(Clone, Copy)]
struct TriRecord {
    a: [f64; 3],
    b: [f64; 3],
    c: [f64; 3],
    normal: [f64; 3],
    bmin: [f64; 3],
    bmax: [f64; 3],
}

fn closest_point_on_triangle(p: [f64; 3], a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> [f64; 3] {
    let ab = vec_sub(b, a);
    let ac = vec_sub(c, a);
    let ap = vec_sub(p, a);
    let d1 = vec_dot(ab, ap);
    let d2 = vec_dot(ac, ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = vec_sub(p, b);
    let d3 = vec_dot(ab, bp);
    let d4 = vec_dot(ac, bp);
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return vec_add(a, vec_scale(ab, v));
    }
    let cp = vec_sub(p, c);
    let d5 = vec_dot(ab, cp);
    let d6 = vec_dot(ac, cp);
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return vec_add(a, vec_scale(ac, w));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return vec_add(b, vec_scale(vec_sub(c, b), w));
    }
    let denom = 1.0 / (va + vb + vc);
    let v = vb * denom;
    let w = vc * denom;
    vec_add(a, vec_add(vec_scale(ab, v), vec_scale(ac, w)))
}

struct SurfaceField {
    tris: Vec<TriRecord>,
    cell_size: f64,
    grid: BTreeMap<(i32, i32, i32), Vec<usize>>,
}

impl SurfaceField {
    fn from_indexed(positions: &[[f64; 3]], triangles: &[[usize; 3]], cell_size: f64) -> Self {
        let cell = cell_size.max(0.02);
        let inv_cell = 1.0 / cell;
        let mut tris = Vec::with_capacity(triangles.len());
        let mut grid: BTreeMap<(i32, i32, i32), Vec<usize>> = BTreeMap::new();

        for &[i0, i1, i2] in triangles {
            let (Some(&a), Some(&b), Some(&c)) =
                (positions.get(i0), positions.get(i1), positions.get(i2))
            else {
                continue;
            };
            let cr = vec_cross(vec_sub(b, a), vec_sub(c, a));
            let len = vec_dot(cr, cr).sqrt();
            if !len.is_finite() || len <= 1e-12 {
                continue;
            }
            let normal = vec_scale(cr, 1.0 / len);
            let bmin = [
                a[0].min(b[0]).min(c[0]),
                a[1].min(b[1]).min(c[1]),
                a[2].min(b[2]).min(c[2]),
            ];
            let bmax = [
                a[0].max(b[0]).max(c[0]),
                a[1].max(b[1]).max(c[1]),
                a[2].max(b[2]).max(c[2]),
            ];
            let rec_idx = tris.len();
            tris.push(TriRecord {
                a,
                b,
                c,
                normal,
                bmin,
                bmax,
            });

            let cx0 = (bmin[0] * inv_cell).floor() as i32;
            let cy0 = (bmin[1] * inv_cell).floor() as i32;
            let cz0 = (bmin[2] * inv_cell).floor() as i32;
            let cx1 = (bmax[0] * inv_cell).floor() as i32;
            let cy1 = (bmax[1] * inv_cell).floor() as i32;
            let cz1 = (bmax[2] * inv_cell).floor() as i32;
            for cx in cx0..=cx1 {
                for cy in cy0..=cy1 {
                    for cz in cz0..=cz1 {
                        grid.entry((cx, cy, cz)).or_default().push(rec_idx);
                    }
                }
            }
        }
        Self {
            tris,
            cell_size: cell,
            grid,
        }
    }

    fn signed_distance(&self, p: [f64; 3], max_dist: f64) -> Option<f64> {
        let inv_cell = 1.0 / self.cell_size;
        let reach = (max_dist * inv_cell).ceil() as i32;
        let cx = (p[0] * inv_cell).floor() as i32;
        let cy = (p[1] * inv_cell).floor() as i32;
        let cz = (p[2] * inv_cell).floor() as i32;

        let mut best_d2 = max_dist * max_dist;
        let mut best_signed = None;

        for ix in (cx - reach)..=(cx + reach) {
            for iy in (cy - reach)..=(cy + reach) {
                for iz in (cz - reach)..=(cz + reach) {
                    let Some(bucket) = self.grid.get(&(ix, iy, iz)) else {
                        continue;
                    };
                    for &ti in bucket {
                        let tri = &self.tris[ti];
                        // Fast AABB lower-bound reject.
                        let dx = if p[0] < tri.bmin[0] {
                            tri.bmin[0] - p[0]
                        } else if p[0] > tri.bmax[0] {
                            p[0] - tri.bmax[0]
                        } else {
                            0.0
                        };
                        let dy = if p[1] < tri.bmin[1] {
                            tri.bmin[1] - p[1]
                        } else if p[1] > tri.bmax[1] {
                            p[1] - tri.bmax[1]
                        } else {
                            0.0
                        };
                        let dz = if p[2] < tri.bmin[2] {
                            tri.bmin[2] - p[2]
                        } else if p[2] > tri.bmax[2] {
                            p[2] - tri.bmax[2]
                        } else {
                            0.0
                        };
                        if dx * dx + dy * dy + dz * dz > best_d2 {
                            continue;
                        }
                        let q = closest_point_on_triangle(p, tri.a, tri.b, tri.c);
                        let diff = vec_sub(p, q);
                        let d2 = vec_dot(diff, diff);
                        if d2 < best_d2 {
                            best_d2 = d2;
                            let dist = d2.sqrt();
                            let side = vec_dot(diff, tri.normal);
                            let signed = if side < 0.0 { -dist } else { dist };
                            best_signed = Some(signed);
                        }
                    }
                }
            }
        }
        best_signed
    }
}

#[cfg(test)]
fn polymesh_positions_and_tris(mesh: &PolyMesh) -> (Vec<[f64; 3]>, Vec<[usize; 3]>) {
    let mut vid_to_idx: BTreeMap<VertexId, usize> = BTreeMap::new();
    let mut positions = Vec::with_capacity(mesh.vertices.len());
    for (&vid, &p) in &mesh.vertices {
        let idx = positions.len();
        vid_to_idx.insert(vid, idx);
        positions.push(f32_to_f64_3(p));
    }
    let mut tris = Vec::with_capacity(mesh.faces.len() * 2);
    for face in mesh.faces.values() {
        let ring = face
            .ring_ranges()
            .ok()
            .and_then(|r| r.into_iter().next())
            .map(|r| &face.vertices[r])
            .unwrap_or(&face.vertices);
        if ring.len() < 3 {
            continue;
        }
        let Some(&v0) = vid_to_idx.get(&ring[0]) else {
            continue;
        };
        for k in 1..(ring.len() - 1) {
            if let (Some(&v1), Some(&v2)) = (vid_to_idx.get(&ring[k]), vid_to_idx.get(&ring[k + 1]))
            {
                tris.push([v0, v1, v2]);
            }
        }
    }
    (positions, tris)
}

/// Build a Studio 4.0 `clipping_heatmap` payload directly from an explicit rigged body & garment
/// pair using `mesh_model::game::audit_pose_clipping` plus per-vertex penetration heat values.
#[cfg(test)]
pub fn build_clipping_heatmap_from_meshes(
    body: &PolyMesh,
    body_skin: &CharacterSkin,
    garment: &PolyMesh,
    garment_skin: &CharacterSkin,
    clips: &[Clip],
    options: &PoseClippingOptions,
) -> std::result::Result<Value, String> {
    let report = audit_pose_clipping(body, body_skin, garment, garment_skin, clips, options)
        .map_err(|e| format!("audit_pose_clipping failed: {e}"))?;

    let (body_pos, body_tris) = polymesh_positions_and_tris(body);
    let (garm_pos, _) = polymesh_positions_and_tris(garment);
    let tol = f64::from(options.penetration_tolerance);
    let max_search = f64::from(options.max_search_distance);

    let field = SurfaceField::from_indexed(&body_pos, &body_tris, max_search.min(0.15));
    let mut depths = vec![0.0f64; garm_pos.len()];
    let mut rest_worst = 0.0f64;
    for (vi, &gp) in garm_pos.iter().enumerate() {
        if let Some(sd) = field.signed_distance(gp, max_search)
            && sd < -tol
        {
            let d = -sd;
            depths[vi] = d;
            rest_worst = rest_worst.max(d);
        }
    }

    let norm_scale = f64::from(report.worst_penetration_depth)
        .max(rest_worst)
        .max(0.005);
    let vertex_heat: Vec<f32> = depths
        .iter()
        .map(|&d| {
            if d > tol {
                (d / norm_scale).clamp(0.05, 1.0) as f32
            } else {
                0.0
            }
        })
        .collect();

    let frame_samples: Vec<Value> = report
        .frame_samples
        .iter()
        .map(|f| {
            json!({
                "clip_name": f.clip_name,
                "time_sec": f.time_sec,
                "penetrating_vertices": f.penetrating_vertices,
                "worst_penetration_depth": f.worst_penetration_depth,
                "top_offending_bones": f.top_offending_bones,
            })
        })
        .collect();

    Ok(json!({
        "source": "audit_pose_clipping",
        "passed": report.passed,
        "frames_audited": report.frames_audited,
        "penetrating_vertices": report.unique_penetrating_vertices,
        "max_penetrating_vertices_in_frame": report.max_penetrating_vertices_in_frame,
        "total_vertices": garm_pos.len(),
        "worst_penetration_depth": report.worst_penetration_depth,
        "penetration_tolerance": options.penetration_tolerance,
        "top_offending_bones": report.top_offending_bones,
        "frame_samples": frame_samples,
        "vertex_heat": vertex_heat,
    }))
}

fn dominant_pack_bone_name(skin: Option<&PackSkin>, vertex_idx: usize) -> String {
    let Some(skin) = skin else {
        return "unskinned".to_owned();
    };
    let (Some(joints), Some(weights)) = (skin.joints.get(vertex_idx), skin.weights.get(vertex_idx))
    else {
        return "unskinned".to_owned();
    };
    let mut best_slot = 0usize;
    for k in 1..4 {
        if weights[k] > weights[best_slot] {
            best_slot = k;
        }
    }
    let bone_idx = usize::from(joints[best_slot]);
    skin.bones
        .get(bone_idx)
        .map(|b| b.name.clone())
        .unwrap_or_else(|| format!("bone_{bone_idx}"))
}

fn split_pack_mesh_layers(lod0: &PackMesh) -> Option<(Vec<[usize; 3]>, BTreeSet<usize>)> {
    let v_count = lod0.positions.len();
    let raw_tris = lod0.indices.as_chunks::<3>().0;
    if v_count == 0 || raw_tris.is_empty() {
        return None;
    }

    // Strategy 1: Distinct material slots in submeshes (e.g. slot 0 = body, slot 1+ = garment).
    if lod0.submeshes.len() >= 2 {
        let mut by_slot: BTreeMap<u32, Vec<[usize; 3]>> = BTreeMap::new();
        for sub in &lod0.submeshes {
            let start_tri = (sub.index_offset as usize) / 3;
            let count_tri = (sub.index_count as usize) / 3;
            let end_tri = start_tri.saturating_add(count_tri).min(raw_tris.len());
            for tri in &raw_tris[start_tri..end_tri] {
                let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
                if a < v_count && b < v_count && c < v_count {
                    by_slot
                        .entry(sub.material_slot)
                        .or_default()
                        .push([a, b, c]);
                }
            }
        }
        if by_slot.len() >= 2 {
            let (&primary_slot, _) = by_slot.iter().next()?;
            let primary_tris = by_slot.remove(&primary_slot).unwrap_or_default();
            let mut primary_verts = BTreeSet::new();
            for &[a, b, c] in &primary_tris {
                primary_verts.insert(a);
                primary_verts.insert(b);
                primary_verts.insert(c);
            }
            let mut secondary_verts = BTreeSet::new();
            for tris in by_slot.values() {
                for &[a, b, c] in tris {
                    if !primary_verts.contains(&a) {
                        secondary_verts.insert(a);
                    }
                    if !primary_verts.contains(&b) {
                        secondary_verts.insert(b);
                    }
                    if !primary_verts.contains(&c) {
                        secondary_verts.insert(c);
                    }
                }
            }
            if !primary_tris.is_empty() && !secondary_verts.is_empty() {
                return Some((primary_tris, secondary_verts));
            }
        }
    }

    // Strategy 2: Disconnected topological shells (Union-Find over shared vertex indices).
    let mut parent: Vec<usize> = (0..v_count).collect();
    fn find(parent: &mut [usize], mut x: usize) -> usize {
        while parent[x] != x {
            parent[x] = parent[parent[x]];
            x = parent[x];
        }
        x
    }
    let union = |parent: &mut [usize], a: usize, b: usize| {
        let ra = find(parent, a);
        let rb = find(parent, b);
        if ra != rb {
            if ra < rb {
                parent[rb] = ra;
            } else {
                parent[ra] = rb;
            }
        }
    };

    for tri in raw_tris {
        let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        if a < v_count && b < v_count && c < v_count {
            union(&mut parent, a, b);
            union(&mut parent, b, c);
        }
    }

    let mut comp_tris: BTreeMap<usize, Vec<[usize; 3]>> = BTreeMap::new();
    for tri in raw_tris {
        let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        if a < v_count && b < v_count && c < v_count {
            let root = find(&mut parent, a);
            comp_tris.entry(root).or_default().push([a, b, c]);
        }
    }
    if comp_tris.len() < 2 {
        return None;
    }

    // Pick the largest connected shell (deterministic tie-break by lowest root index) as base body.
    let (&primary_root, _) = comp_tris
        .iter()
        .max_by(|(ra, ta), (rb, tb)| ta.len().cmp(&tb.len()).then_with(|| rb.cmp(ra)))?;
    let primary_tris = comp_tris.remove(&primary_root).unwrap_or_default();
    let mut secondary_verts = BTreeSet::new();
    for tris in comp_tris.values() {
        for &[a, b, c] in tris {
            secondary_verts.insert(a);
            secondary_verts.insert(b);
            secondary_verts.insert(c);
        }
    }
    if primary_tris.is_empty() || secondary_verts.is_empty() {
        return None;
    }
    Some((primary_tris, secondary_verts))
}

fn eval_skinned_positions(
    rest_positions: &[[f32; 3]],
    skin: &PackSkin,
    skin_matrices: &[[f32; 16]],
) -> Vec<[f64; 3]> {
    let mut out = Vec::with_capacity(rest_positions.len());
    let has_weights =
        skin.joints.len() == rest_positions.len() && skin.weights.len() == rest_positions.len();
    for (vi, &p) in rest_positions.iter().enumerate() {
        if !has_weights || skin_matrices.is_empty() {
            out.push(f32_to_f64_3(p));
            continue;
        }
        let j = skin.joints[vi];
        let w = skin.weights[vi];
        let mut acc = [0.0f64; 3];
        let mut w_sum = 0.0f64;
        for slot in 0..4 {
            let weight = f64::from(w[slot]);
            if weight <= 1e-6 {
                continue;
            }
            let b_idx = usize::from(j[slot]);
            let Some(m) = skin_matrices.get(b_idx) else {
                continue;
            };
            let px = f64::from(p[0]);
            let py = f64::from(p[1]);
            let pz = f64::from(p[2]);
            let tx = f64::from(m[0]) * px
                + f64::from(m[4]) * py
                + f64::from(m[8]) * pz
                + f64::from(m[12]);
            let ty = f64::from(m[1]) * px
                + f64::from(m[5]) * py
                + f64::from(m[9]) * pz
                + f64::from(m[13]);
            let tz = f64::from(m[2]) * px
                + f64::from(m[6]) * py
                + f64::from(m[10]) * pz
                + f64::from(m[14]);
            acc[0] += tx * weight;
            acc[1] += ty * weight;
            acc[2] += tz * weight;
            w_sum += weight;
        }
        if w_sum > 1e-6 {
            out.push([acc[0] / w_sum, acc[1] / w_sum, acc[2] / w_sum]);
        } else {
            out.push(f32_to_f64_3(p));
        }
    }
    out
}

/// Build the Studio 4.0 `clipping_heatmap` payload for a [`PackAsset`] when it contains layered
/// submeshes/shells (and is skinned or `force_audit` is enabled).
pub(crate) fn build_clipping_heatmap(asset: &PackAsset, force_audit: bool) -> Option<Value> {
    let has_skin = asset.skin.as_ref().is_some_and(|s| !s.bones.is_empty());
    if !has_skin && !force_audit {
        return None;
    }
    let lod0 = asset
        .lods
        .iter()
        .find(|l| l.lod_level == 0)
        .or_else(|| asset.lods.first())?;
    let (primary_tris, secondary_verts) = split_pack_mesh_layers(lod0)?;

    let v_count = lod0.positions.len();
    let rest_pos_f64: Vec<[f64; 3]> = lod0.positions.iter().copied().map(f32_to_f64_3).collect();

    // Build deterministic pose list: clip frames if skin has clips, else rest bind pose.
    let mut posed_frames: Vec<(String, f32, Vec<[f64; 3]>)> = Vec::new();
    if let Some(skin) = asset.skin.as_ref()
        && !skin.clips.is_empty()
        && !skin.bones.is_empty()
        && let Ok(mut animator) = mold_runtime::CharacterAnimator::from_pack_skin(skin.clone())
    {
        let sample_fracs = [0.0f32, 0.25, 0.5, 0.75];
        for clip in &skin.clips {
            if clip.keys.is_empty() {
                continue;
            }
            let t0 = clip.keys.first().map(|k| k.time).unwrap_or(0.0);
            let t1 = clip.keys.last().map(|k| k.time).unwrap_or(t0);
            for &frac in &sample_fracs {
                let t = t0 + (t1 - t0) * frac;
                if animator.play_clip(&clip.name, false).is_ok() {
                    if t > 0.0 {
                        animator.tick(t);
                    }
                    let posed =
                        eval_skinned_positions(&lod0.positions, skin, animator.skin_matrices());
                    posed_frames.push((clip.name.clone(), t, posed));
                }
            }
        }
    }
    if posed_frames.is_empty() {
        posed_frames.push(("rest_bind".to_owned(), 0.0, rest_pos_f64));
    }

    let mut worst_per_vert = vec![0.0f64; v_count];
    let mut unique_penetrating: BTreeSet<usize> = BTreeSet::new();
    let mut global_bones: BTreeMap<String, usize> = BTreeMap::new();
    let mut worst_depth_global = 0.0f64;
    let mut max_penetrating_in_frame = 0usize;
    let mut frame_samples = Vec::with_capacity(posed_frames.len());

    for (clip_name, time_sec, frame_pos) in &posed_frames {
        let field = SurfaceField::from_indexed(frame_pos, &primary_tris, DEFAULT_CLIP_MAX_SEARCH);
        let mut frame_penetrating = 0usize;
        let mut frame_worst = 0.0f64;
        let mut frame_bones: BTreeMap<String, usize> = BTreeMap::new();

        for &vi in &secondary_verts {
            let Some(&gp) = frame_pos.get(vi) else {
                continue;
            };
            if let Some(sd) = field.signed_distance(gp, DEFAULT_CLIP_MAX_SEARCH)
                && sd < -DEFAULT_CLIP_PENETRATION_TOL
            {
                let depth = -sd;
                frame_penetrating += 1;
                frame_worst = frame_worst.max(depth);
                worst_depth_global = worst_depth_global.max(depth);
                if depth > worst_per_vert[vi] {
                    worst_per_vert[vi] = depth;
                }
                unique_penetrating.insert(vi);
                let bone = dominant_pack_bone_name(asset.skin.as_ref(), vi);
                *frame_bones.entry(bone.clone()).or_insert(0) += 1;
                *global_bones.entry(bone).or_insert(0) += 1;
            }
        }

        max_penetrating_in_frame = max_penetrating_in_frame.max(frame_penetrating);
        let mut top_frame_bones: Vec<(String, usize)> = frame_bones.into_iter().collect();
        top_frame_bones.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        top_frame_bones.truncate(5);

        frame_samples.push(json!({
            "clip_name": clip_name,
            "time_sec": time_sec,
            "penetrating_vertices": frame_penetrating,
            "worst_penetration_depth": frame_worst as f32,
            "top_offending_bones": top_frame_bones,
        }));
    }

    let norm_scale = worst_depth_global.max(0.005);
    let vertex_heat: Vec<f32> = worst_per_vert
        .iter()
        .map(|&d| {
            if d > DEFAULT_CLIP_PENETRATION_TOL {
                (d / norm_scale).clamp(0.05, 1.0) as f32
            } else {
                0.0
            }
        })
        .collect();

    let mut top_bones: Vec<(String, usize)> = global_bones.into_iter().collect();
    top_bones.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    top_bones.truncate(5);

    Some(json!({
        "source": "layered_shell_audit",
        "passed": unique_penetrating.is_empty(),
        "frames_audited": posed_frames.len(),
        "penetrating_vertices": unique_penetrating.len(),
        "max_penetrating_vertices_in_frame": max_penetrating_in_frame,
        "total_vertices": v_count,
        "worst_penetration_depth": worst_depth_global as f32,
        "penetration_tolerance": DEFAULT_CLIP_PENETRATION_TOL as f32,
        "top_offending_bones": top_bones,
        "frame_samples": frame_samples,
        "vertex_heat": vertex_heat,
    }))
}

/// Assemble the combined `"studio4"` JSON block and [`Studio4Summary`] for a single asset snapshot.
/// Detect and summarize a compiled terrain 4-channel RGBA splatmap (`*_terrain_splatmap*`).
pub(crate) fn build_splatmap_inspector(textures: &BTreeMap<String, Vec<u8>>) -> Option<Value> {
    let (uri, png_bytes) = textures
        .iter()
        .find(|(uri, _)| uri.to_ascii_lowercase().contains("_terrain_splatmap"))
        .or_else(|| {
            textures
                .iter()
                .find(|(uri, _)| uri.to_ascii_lowercase().contains("splatmap"))
        })?;

    let mut width = 0u32;
    let mut height = 0u32;
    let mut mean = [0.0f64; 4];
    let mut dominant = [0usize; 4];
    let mut pixel_count = 0usize;

    let mut decoder = png::Decoder::new(std::io::Cursor::new(png_bytes.as_slice()));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    if let Ok(mut reader) = decoder.read_info()
        && let Some(buf_size) = reader.output_buffer_size()
    {
        let mut buf = vec![0u8; buf_size];
        if let Ok(info) = reader.next_frame(&mut buf) {
            width = info.width;
            height = info.height;
            let bytes = &buf[..info.buffer_size()];
            match info.color_type {
                png::ColorType::Rgba => {
                    for px in bytes.as_chunks::<4>().0 {
                        pixel_count += 1;
                        let mut best_ch = 0usize;
                        for ch in 0..4 {
                            mean[ch] += f64::from(px[ch]) / 255.0;
                            if px[ch] > px[best_ch] {
                                best_ch = ch;
                            }
                        }
                        dominant[best_ch] += 1;
                    }
                }
                png::ColorType::Rgb => {
                    for px in bytes.as_chunks::<3>().0 {
                        pixel_count += 1;
                        let mut best_ch = 0usize;
                        for ch in 0..3 {
                            mean[ch] += f64::from(px[ch]) / 255.0;
                            if px[ch] > px[best_ch] {
                                best_ch = ch;
                            }
                        }
                        dominant[best_ch] += 1;
                    }
                }
                _ => {}
            }
        }
    }

    let denom = (pixel_count.max(1)) as f64;
    let channel_defs = [
        ("grass", "R", "Grass (R)", [0.29, 0.87, 0.50]),
        ("dirt", "G", "Dirt (G)", [0.85, 0.57, 0.26]),
        ("cliff", "B", "Cliff (B)", [0.38, 0.65, 0.98]),
        ("road", "A", "Road (A)", [0.97, 0.83, 0.49]),
    ];
    let channels: Vec<Value> = channel_defs
        .iter()
        .enumerate()
        .map(|(i, &(id, swizzle, label, color))| {
            json!({
                "id": id,
                "channel": swizzle,
                "label": label,
                "color": color,
                "mean_weight": (mean[i] / denom) as f32,
                "dominant_pct": ((dominant[i] as f64 / denom) * 100.0) as f32,
            })
        })
        .collect();

    Some(json!({
        "uri": uri,
        "width": width,
        "height": height,
        "byte_length": png_bytes.len(),
        "pixel_count": pixel_count,
        "channels": channels,
    }))
}

/// Summarize per-vertex `COLOR_0` foliage wind weights (`R=trunk_sway, G=branch_flutter, B=leaf_phase, A=canopy_ao`).
pub(crate) fn build_wind_sway_info(colors: &[[f32; 4]]) -> Option<Value> {
    if colors.is_empty() {
        return None;
    }
    let mut animated_vertex_count = 0usize;
    let mut max_trunk_sway = 0.0f32;
    let mut max_branch_flutter = 0.0f32;
    let mut min_canopy_ao = 1.0f32;
    let mut ao_sum = 0.0f64;
    let mut valid_count = 0usize;

    for c in colors {
        if !c.iter().all(|v| v.is_finite()) {
            continue;
        }
        valid_count += 1;
        let r = c[0].clamp(0.0, 1.0);
        let g = c[1].clamp(0.0, 1.0);
        let a = c[3].clamp(0.0, 1.0);
        if r > 1e-4 || g > 1e-4 {
            animated_vertex_count += 1;
        }
        max_trunk_sway = max_trunk_sway.max(r);
        max_branch_flutter = max_branch_flutter.max(g);
        min_canopy_ao = min_canopy_ao.min(a);
        ao_sum += f64::from(a);
    }
    if valid_count == 0 {
        return None;
    }
    let mean_canopy_ao = (ao_sum / (valid_count as f64)) as f32;
    Some(json!({
        "vertex_count": valid_count,
        "animated_vertex_count": animated_vertex_count,
        "max_trunk_sway": max_trunk_sway,
        "max_branch_flutter": max_branch_flutter,
        "min_canopy_ao": min_canopy_ao,
        "mean_canopy_ao": mean_canopy_ao,
        "channels": {
            "r": "trunk_sway",
            "g": "branch_flutter",
            "b": "leaf_phase",
            "a": "canopy_ao",
        }
    }))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_asset_studio4_payload(
    asset: &PackAsset,
    positions: &[[f32; 3]],
    triangles: &[[u32; 3]],
    corner_uvs: &[[[f32; 2]; 3]],
    triangle_materials: &[u32],
    colors: &[[f32; 4]],
    materials: &BTreeMap<u32, Material>,
    textures: &BTreeMap<String, Vec<u8>>,
    world: Option<&WorldPhysicsNav>,
    force_clip_audit: bool,
) -> (Option<Value>, Studio4Summary) {
    let mut studio4 = Map::new();
    let mut summary = Studio4Summary::default();

    if let Some(world) = world
        && let Some(nav) = build_navmesh_overlay(world, Some(&asset.name))
    {
        summary.has_navmesh = true;
        summary.navmesh_polys = nav["poly_count"].as_u64().unwrap_or(0) as usize;
        summary.navmesh_off_mesh_links = nav["off_mesh_link_count"].as_u64().unwrap_or(0) as usize;
        studio4.insert("navmesh_overlay".to_owned(), nav);
    }

    if let Some(clip) = build_clipping_heatmap(asset, force_clip_audit) {
        summary.has_clipping_heatmap = true;
        summary.clipping_penetrating_vertices =
            clip["penetrating_vertices"].as_u64().unwrap_or(0) as usize;
        summary.clipping_worst_depth =
            clip["worst_penetration_depth"].as_f64().unwrap_or(0.0) as f32;
        studio4.insert("clipping_heatmap".to_owned(), clip);
    }

    let trim_spec = TrimSheetSpec::medieval_stone_kit();
    if let Some(trim) = build_trim_sheet_inspector(positions, triangles, corner_uvs, &trim_spec) {
        summary.has_trim_sheet = true;
        summary.trim_sheet_bleed_triangles = trim["bleed_triangles"].as_u64().unwrap_or(0) as usize;
        studio4.insert("trim_sheet_inspector".to_owned(), trim);
    }

    if let Some(readability) = build_readability_hud(
        positions,
        triangles,
        corner_uvs,
        triangle_materials,
        materials,
        textures,
    ) {
        summary.readability_score = readability["overall_readability_score"]
            .as_f64()
            .map(|v| v as f32);
        summary.readability_warnings = readability["warnings"].as_array().map_or(0, Vec::len);
        studio4.insert("readability_hud".to_owned(), readability);
    }

    if let Some(splat) = build_splatmap_inspector(textures) {
        summary.has_splatmap = true;
        summary.splatmap_uri = splat["uri"].as_str().map(str::to_owned);
        studio4.insert("splatmap".to_owned(), splat);
    }

    if let Some(wind) = build_wind_sway_info(colors) {
        summary.has_wind_weights = wind["animated_vertex_count"].as_u64().unwrap_or(0) > 0;
        studio4.insert("wind_sway".to_owned(), wind);
    }

    if studio4.is_empty() {
        (None, summary)
    } else {
        (Some(Value::Object(studio4)), summary)
    }
}

/// Assemble the `"studio4"` JSON block and [`Studio4Summary`] for a synthesized scene view.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_scene_studio4_payload(
    scene_name: &str,
    positions: &[[f32; 3]],
    triangles: &[[u32; 3]],
    corner_uvs: &[[[f32; 2]; 3]],
    colors: &[[f32; 4]],
    textures: &BTreeMap<String, Vec<u8>>,
    world: Option<&WorldPhysicsNav>,
) -> (Option<Value>, Studio4Summary) {
    let mut studio4 = Map::new();
    let mut summary = Studio4Summary::default();

    if let Some(world) = world
        && let Some(nav) = build_navmesh_overlay(world, Some(scene_name))
    {
        summary.has_navmesh = true;
        summary.navmesh_polys = nav["poly_count"].as_u64().unwrap_or(0) as usize;
        summary.navmesh_off_mesh_links = nav["off_mesh_link_count"].as_u64().unwrap_or(0) as usize;
        studio4.insert("navmesh_overlay".to_owned(), nav);
    }

    let trim_spec = TrimSheetSpec::medieval_stone_kit();
    if let Some(trim) = build_trim_sheet_inspector(positions, triangles, corner_uvs, &trim_spec) {
        summary.has_trim_sheet = true;
        summary.trim_sheet_bleed_triangles = trim["bleed_triangles"].as_u64().unwrap_or(0) as usize;
        studio4.insert("trim_sheet_inspector".to_owned(), trim);
    }

    if let Some(splat) = build_splatmap_inspector(textures) {
        summary.has_splatmap = true;
        summary.splatmap_uri = splat["uri"].as_str().map(str::to_owned);
        studio4.insert("splatmap".to_owned(), splat);
    }

    if let Some(wind) = build_wind_sway_info(colors) {
        summary.has_wind_weights = wind["animated_vertex_count"].as_u64().unwrap_or(0) > 0;
        studio4.insert("wind_sway".to_owned(), wind);
    }

    if studio4.is_empty() {
        (None, summary)
    } else {
        (Some(Value::Object(studio4)), summary)
    }
}
