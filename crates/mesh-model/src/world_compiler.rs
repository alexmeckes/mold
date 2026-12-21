//! Authoring-time MMO World Compiler:
//! - [`bake_trimesh_bvh`]: builds deterministic SAH-BVH2 static physics colliders (`mold_runtime::TrimeshBvh`).
//! - [`bake_navmesh`]: Recast-style Z-up voxel heightfield rasterizer, slope/headroom/clearance
//!   filter, convex polygonizer, and chunk-border portal generator producing `mold_runtime::NavMesh`.
//! - [`bake_chunk_hlod`]: transforms and merges chunk instances, then simplifies via Garland–Heckbert
//!   Quadric Error Metrics (QEM) into a single-draw-call HLOD `PolyMesh`.
//! - [`bake_octahedral_impostor`]: deterministic multi-view octahedral atlas software rasterizer
//!   (RGBA albedo + world-space normal atlas) + ready-to-render billboard quad `PolyMesh`.

use crate::{
    FaceShading, ModelError, PolyMesh, VertexId, add_face, add_vertex, face_triangles, invalid,
    rebuild_edges_with_boundary,
};
use mold_runtime::{Frame, NO_NEIGHBOR, NavMesh, NavPoly, NavPortal, TrimeshBvh};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap, VecDeque};

// ============================================================================
// 1. Static Trimesh BVH Physics Baking
// ============================================================================

/// Bake a `PolyMesh` into a flat SAH-built static [`TrimeshBvh`] physics collider.
pub fn bake_trimesh_bvh(mesh: &PolyMesh) -> Result<TrimeshBvh, ModelError> {
    let (positions, indices) = extract_mesh_triangles(mesh)?;
    TrimeshBvh::build(positions, indices).map_err(|e| invalid(e.to_string()))
}

// ============================================================================
// 2. Recast-Style Voxel Heightfield -> Convex Polygon NavMesh Baker
// ============================================================================

/// Configuration for Recast-style Z-up navigation mesh baking via [`bake_navmesh`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct NavMeshBakeOptions {
    /// Horizontal voxel cell width in world units (default `0.25`).
    pub cell_size: f32,
    /// Vertical span merge tolerance in world units (default `0.1`).
    pub cell_height: f32,
    /// Minimum clear vertical headroom above a walkable surface (default `1.8`).
    pub agent_height: f32,
    /// Horizontal clearance radius eroded away from interior walls and cliffs (default `0.35`).
    pub agent_radius: f32,
    /// Maximum vertical step height an agent can climb between adjacent cells (default `0.45`).
    pub max_climb: f32,
    /// Maximum walkable surface slope angle from `+Z` in degrees (default `45.0`).
    pub max_slope_deg: f32,
    /// Minimum connected cell count to retain a walkable island (default `2`).
    pub min_region_area: usize,
    /// Maximum vertices per convex output polygon (default `6`, clamped `4..=16`).
    pub max_verts_per_poly: usize,
    /// Chunk identifier tagged onto generated chunk-border [`NavPortal`] entries.
    pub chunk_id: u32,
}

impl Default for NavMeshBakeOptions {
    fn default() -> Self {
        Self {
            cell_size: 0.25,
            cell_height: 0.1,
            agent_height: 1.8,
            agent_radius: 0.35,
            max_climb: 0.45,
            max_slope_deg: 45.0,
            min_region_area: 2,
            max_verts_per_poly: 6,
            chunk_id: 0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct SolidSpan {
    z_min: f32,
    z_max: f32,
    walkable: bool,
}

#[derive(Clone, Copy, Debug)]
struct OpenSpan {
    ix: usize,
    iy: usize,
    z: f32,
    ceiling: f32,
    /// Connected 4-neighbors `[+X, -X, +Y, -Y]` as indices into `open_spans` (`u32::MAX` if blocked).
    neighbors: [u32; 4],
    region: u32,
    poly_id: u32,
}

/// Bake a Z-up [`PolyMesh`] (terrain, rooms, doorways, bridges, multi-story floors) into a
/// runtime convex-polygon [`NavMesh`] with conforming neighbor adjacency and chunk-border portals.
pub fn bake_navmesh(mesh: &PolyMesh, options: &NavMeshBakeOptions) -> Result<NavMesh, ModelError> {
    if !options.cell_size.is_finite() || options.cell_size <= 1e-4 {
        return Err(invalid(
            "NavMeshBakeOptions::cell_size must be finite and > 0",
        ));
    }
    if !options.cell_height.is_finite() || options.cell_height <= 1e-4 {
        return Err(invalid(
            "NavMeshBakeOptions::cell_height must be finite and > 0",
        ));
    }
    if !options.agent_height.is_finite() || options.agent_height <= 0.0 {
        return Err(invalid(
            "NavMeshBakeOptions::agent_height must be finite and > 0",
        ));
    }
    if !options.agent_radius.is_finite() || options.agent_radius < 0.0 {
        return Err(invalid(
            "NavMeshBakeOptions::agent_radius must be finite and >= 0",
        ));
    }
    if !options.max_climb.is_finite() || options.max_climb < 0.0 {
        return Err(invalid(
            "NavMeshBakeOptions::max_climb must be finite and >= 0",
        ));
    }
    if !options.max_slope_deg.is_finite() || !(0.0..=89.9).contains(&options.max_slope_deg) {
        return Err(invalid(
            "NavMeshBakeOptions::max_slope_deg must be in [0, 89.9]",
        ));
    }

    let (positions, indices) = extract_mesh_triangles(mesh)?;
    if indices.is_empty() {
        return Err(invalid("bake_navmesh requires at least one triangle"));
    }

    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for &p in &positions {
        min_x = min_x.min(p[0]);
        min_y = min_y.min(p[1]);
        max_x = max_x.max(p[0]);
        max_y = max_y.max(p[1]);
    }

    let cs = options.cell_size;
    let ch = options.cell_height;
    let nx = (((max_x - min_x) / cs).ceil() as usize).max(1);
    let ny = (((max_y - min_y) / cs).ceil() as usize).max(1);
    if nx.saturating_mul(ny) > 512 * 512 {
        return Err(invalid(format!(
            "bake_navmesh grid {nx}x{ny} exceeds 512x512 voxel column budget; increase cell_size"
        )));
    }

    // 1. Rasterize triangles into solid column spans.
    let cos_max_slope = options.max_slope_deg.to_radians().cos();
    let mut columns: Vec<Vec<SolidSpan>> = vec![Vec::new(); nx * ny];
    let half_cs = 0.5 * cs;

    for tri in &indices {
        let a = positions[tri[0] as usize];
        let b = positions[tri[1] as usize];
        let c = positions[tri[2] as usize];
        let raw_n = cross3(sub3(b, a), sub3(c, a));
        let Some(n) = normalize3(raw_n) else {
            continue;
        };
        let walkable = n[2] >= cos_max_slope;

        let t_min_x = a[0].min(b[0]).min(c[0]);
        let t_max_x = a[0].max(b[0]).max(c[0]);
        let t_min_y = a[1].min(b[1]).min(c[1]);
        let t_max_y = a[1].max(b[1]).max(c[1]);
        let t_min_z = a[2].min(b[2]).min(c[2]);
        let t_max_z = a[2].max(b[2]).max(c[2]);

        let ix0 = (((t_min_x - min_x) / cs).floor() as isize).clamp(0, nx as isize - 1) as usize;
        let ix1 = (((t_max_x - min_x) / cs).floor() as isize).clamp(0, nx as isize - 1) as usize;
        let iy0 = (((t_min_y - min_y) / cs).floor() as isize).clamp(0, ny as isize - 1) as usize;
        let iy1 = (((t_max_y - min_y) / cs).floor() as isize).clamp(0, ny as isize - 1) as usize;

        for iy in iy0..=iy1 {
            let cy = min_y + (iy as f32 + 0.5) * cs;
            for ix in ix0..=ix1 {
                let cx = min_x + (ix as f32 + 0.5) * cs;
                if !tri_overlaps_cell_2d(a, b, c, cx, cy, half_cs) {
                    continue;
                }
                let (span_z_min, span_z_max) = if n[2].abs() > 1e-4 {
                    // Exact plane height evaluated at cell center, clamped to triangle Z range.
                    let z_center = a[2] - (n[0] * (cx - a[0]) + n[1] * (cy - a[1])) / n[2];
                    let zc = z_center.clamp(t_min_z, t_max_z);
                    let dz_cell =
                        ((n[0].abs() + n[1].abs()) * half_cs / n[2].abs()).min(t_max_z - t_min_z);
                    (
                        (zc - dz_cell).max(t_min_z) - ch * 0.25,
                        (zc + dz_cell).min(t_max_z).max(zc),
                    )
                } else {
                    (t_min_z, t_max_z)
                };
                insert_solid_span(
                    &mut columns[iy * nx + ix],
                    SolidSpan {
                        z_min: span_z_min,
                        z_max: span_z_max,
                        walkable,
                    },
                    ch,
                );
            }
        }
    }

    // 2. Extract open walkable spans with vertical headroom >= `agent_height`.
    let mut col_open_ranges: Vec<(usize, usize)> = vec![(0, 0); nx * ny];
    let mut open_spans: Vec<OpenSpan> = Vec::new();
    for iy in 0..ny {
        for ix in 0..nx {
            let col = &columns[iy * nx + ix];
            let start = open_spans.len();
            for (si, s) in col.iter().enumerate() {
                if !s.walkable {
                    continue;
                }
                let ceiling = col.get(si + 1).map_or(f32::INFINITY, |above| above.z_min);
                if ceiling - s.z_max >= options.agent_height {
                    open_spans.push(OpenSpan {
                        ix,
                        iy,
                        z: s.z_max,
                        ceiling,
                        neighbors: [NO_NEIGHBOR; 4],
                        region: 0,
                        poly_id: NO_NEIGHBOR,
                    });
                }
            }
            col_open_ranges[iy * nx + ix] = (start, open_spans.len());
        }
    }

    if open_spans.is_empty() {
        return Ok(NavMesh {
            cell_size: cs,
            agent_height: options.agent_height,
            agent_radius: options.agent_radius,
            ..NavMesh::default()
        });
    }

    // 3. Connect 4-neighbor open spans respecting `max_climb` and doorway `agent_height`.
    let dirs: [(isize, isize); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];
    for idx in 0..open_spans.len() {
        let cur = open_spans[idx];
        for (d, &(dx, dy)) in dirs.iter().enumerate() {
            let nix = cur.ix as isize + dx;
            let niy = cur.iy as isize + dy;
            if nix < 0 || nix >= nx as isize || niy < 0 || niy >= ny as isize {
                continue;
            }
            let (ns, ne) = col_open_ranges[niy as usize * nx + nix as usize];
            let mut best_nb = NO_NEIGHBOR;
            let mut best_dz = f32::INFINITY;
            for (n_idx, &nb) in open_spans.iter().enumerate().take(ne).skip(ns) {
                let dz = (nb.z - cur.z).abs();
                if dz > options.max_climb {
                    continue;
                }
                let portal_floor = cur.z.max(nb.z);
                let portal_ceil = cur.ceiling.min(nb.ceiling);
                if portal_ceil - portal_floor >= options.agent_height && dz < best_dz {
                    best_dz = dz;
                    best_nb = n_idx as u32;
                }
            }
            open_spans[idx].neighbors[d] = best_nb;
        }
    }

    // Enforce symmetric neighbor links (a -> b iff b -> a).
    let opp = [1usize, 0, 3, 2];
    for idx in 0..open_spans.len() {
        for (d, &opp_d) in opp.iter().enumerate() {
            let nb = open_spans[idx].neighbors[d];
            if nb != NO_NEIGHBOR && open_spans[nb as usize].neighbors[opp_d] != idx as u32 {
                open_spans[idx].neighbors[d] = NO_NEIGHBOR;
            }
        }
    }

    // 4. Erode interior obstacle/cliff boundaries by `agent_radius` (preserving outer chunk edges
    //    so adjacent chunks stitch seamlessly across borders!).
    let erode_cells = (options.agent_radius / cs).floor() as u32;
    let mut alive = vec![true; open_spans.len()];
    if erode_cells > 0 {
        let mut dist = vec![u32::MAX; open_spans.len()];
        let mut queue = VecDeque::new();
        for (idx, sp) in open_spans.iter().enumerate() {
            let mut touches_interior_obstacle = false;
            for (d, &(dx, dy)) in dirs.iter().enumerate() {
                let nix = sp.ix as isize + dx;
                let niy = sp.iy as isize + dy;
                // Only missing neighbors strictly INSIDE the chunk grid count as obstacle walls.
                if nix >= 0
                    && nix < nx as isize
                    && niy >= 0
                    && niy < ny as isize
                    && sp.neighbors[d] == NO_NEIGHBOR
                {
                    touches_interior_obstacle = true;
                    break;
                }
            }
            if touches_interior_obstacle {
                dist[idx] = 0;
                queue.push_back(idx);
            }
        }
        while let Some(u) = queue.pop_front() {
            let next_d = dist[u] + 1;
            if next_d >= erode_cells {
                continue;
            }
            for &nb in &open_spans[u].neighbors {
                if nb != NO_NEIGHBOR {
                    let ni = nb as usize;
                    if dist[ni] > next_d {
                        dist[ni] = next_d;
                        queue.push_back(ni);
                    }
                }
            }
        }
        for idx in 0..open_spans.len() {
            if dist[idx] < erode_cells {
                alive[idx] = false;
            }
        }
        // Clear neighbor links pointing to eroded cells.
        for idx in 0..open_spans.len() {
            if !alive[idx] {
                open_spans[idx].neighbors = [NO_NEIGHBOR; 4];
                continue;
            }
            for d in 0..4 {
                let nb = open_spans[idx].neighbors[d];
                if nb != NO_NEIGHBOR && !alive[nb as usize] {
                    open_spans[idx].neighbors[d] = NO_NEIGHBOR;
                }
            }
        }
    }

    // 5. Connected walkable region partitioning & small-island filtering.
    let mut region_id = 0u32;
    let mut region_cells: Vec<Vec<usize>> = Vec::new();
    for seed in 0..open_spans.len() {
        if !alive[seed] || open_spans[seed].region != 0 {
            continue;
        }
        region_id += 1;
        let mut cells = Vec::new();
        let mut q = VecDeque::new();
        open_spans[seed].region = region_id;
        q.push_back(seed);
        while let Some(u) = q.pop_front() {
            cells.push(u);
            let nbs = open_spans[u].neighbors;
            for nb in nbs {
                if nb != NO_NEIGHBOR {
                    let ni = nb as usize;
                    if alive[ni] && open_spans[ni].region == 0 {
                        open_spans[ni].region = region_id;
                        q.push_back(ni);
                    }
                }
            }
        }
        if cells.len() < options.min_region_area {
            for &c in &cells {
                alive[c] = false;
                open_spans[c].region = 0;
            }
        } else {
            region_cells.push(cells);
        }
    }

    // 6. Greedy maximal-rectangle convex polygonization per walkable layer/region.
    //    Every rectangle is strictly convex in XY, stays height-consistent on slopes, and splits
    //    deterministically if needed so every polygon stays `<= max_verts_per_poly` with exact
    //    1-to-1 conforming shared neighbor edges!
    let max_verts = options.max_verts_per_poly.clamp(4, 16);
    let max_rect_dim = 8usize;
    let max_z_diff = (ch * 3.0).max(options.max_climb * 0.6);

    let mut rects: Vec<RectPoly> = Vec::new();

    for mut cells in region_cells {
        cells.sort_by_key(|&si| (open_spans[si].iy, open_spans[si].ix, si));
        for &seed in &cells {
            if open_spans[seed].poly_id != NO_NEIGHBOR {
                continue;
            }
            let x0 = open_spans[seed].ix;
            let y0 = open_spans[seed].iy;
            let z_seed = open_spans[seed].z;

            // Grow along +X first while connected via east (+X) link and height-compatible.
            let mut row0 = vec![seed];
            while row0.len() < max_rect_dim {
                let last = *row0.last().unwrap();
                let east = open_spans[last].neighbors[0];
                if east == NO_NEIGHBOR {
                    break;
                }
                let ei = east as usize;
                if open_spans[ei].poly_id != NO_NEIGHBOR
                    || (open_spans[ei].z - z_seed).abs() > max_z_diff
                {
                    break;
                }
                row0.push(ei);
            }
            let w = row0.len();

            // Grow along +Y row by row while EVERY cell in the new row is connected north (+Y)
            // from the previous row, connected east (+X) within the row, unclaimed, and height-compatible.
            let mut rows = vec![row0];
            while rows.len() < max_rect_dim {
                let prev = rows.last().unwrap();
                let mut next_row: Vec<usize> = Vec::with_capacity(w);
                let mut ok = true;
                for (c, &p_idx) in prev.iter().enumerate() {
                    let north = open_spans[p_idx].neighbors[2];
                    if north == NO_NEIGHBOR {
                        ok = false;
                        break;
                    }
                    let ni = north as usize;
                    if open_spans[ni].poly_id != NO_NEIGHBOR
                        || (open_spans[ni].z - z_seed).abs() > max_z_diff
                    {
                        ok = false;
                        break;
                    }
                    if c > 0 && open_spans[next_row[c - 1]].neighbors[0] != ni as u32 {
                        ok = false;
                        break;
                    }
                    next_row.push(ni);
                }
                if ok {
                    rows.push(next_row);
                } else {
                    break;
                }
            }

            let h = rows.len();
            let pid = rects.len() as u32;
            let mut spans = Vec::with_capacity(w * h);
            for r in rows {
                for si in r {
                    open_spans[si].poly_id = pid;
                    spans.push(si);
                }
            }
            rects.push(RectPoly {
                x0,
                y0,
                x1: x0 + w,
                y1: y0 + h,
                spans,
            });
        }
    }

    // Subdivide any rectangle whose perimeter would require `> max_verts` boundary segments
    // (guaranteed to terminate because a 1x1 cell has exactly 4 vertices <= max_verts!).
    loop {
        let mut split_idx = None;
        for (ri, r) in rects.iter().enumerate() {
            let seg_count = count_rect_perimeter_segments(r, &open_spans);
            if seg_count > max_verts && (r.x1 - r.x0 > 1 || r.y1 - r.y0 > 1) {
                split_idx = Some(ri);
                break;
            }
        }
        let Some(ri) = split_idx else {
            break;
        };
        let r = rects[ri].clone();
        let w = r.x1 - r.x0;
        let h = r.y1 - r.y0;
        let (ra, rb) = if w >= h {
            let mid_w = w / 2;
            let mut sa = Vec::with_capacity(mid_w * h);
            let mut sb = Vec::with_capacity((w - mid_w) * h);
            for ry in 0..h {
                for rx in 0..w {
                    let si = r.spans[ry * w + rx];
                    if rx < mid_w {
                        sa.push(si);
                    } else {
                        sb.push(si);
                    }
                }
            }
            (
                RectPoly {
                    x0: r.x0,
                    y0: r.y0,
                    x1: r.x0 + mid_w,
                    y1: r.y1,
                    spans: sa,
                },
                RectPoly {
                    x0: r.x0 + mid_w,
                    y0: r.y0,
                    x1: r.x1,
                    y1: r.y1,
                    spans: sb,
                },
            )
        } else {
            let mid_h = h / 2;
            let mut sa = Vec::with_capacity(w * mid_h);
            let mut sb = Vec::with_capacity(w * (h - mid_h));
            for ry in 0..h {
                for rx in 0..w {
                    let si = r.spans[ry * w + rx];
                    if ry < mid_h {
                        sa.push(si);
                    } else {
                        sb.push(si);
                    }
                }
            }
            (
                RectPoly {
                    x0: r.x0,
                    y0: r.y0,
                    x1: r.x1,
                    y1: r.y0 + mid_h,
                    spans: sa,
                },
                RectPoly {
                    x0: r.x0,
                    y0: r.y0 + mid_h,
                    x1: r.x1,
                    y1: r.y1,
                    spans: sb,
                },
            )
        };
        let new_pid = rects.len() as u32;
        for &si in &ra.spans {
            open_spans[si].poly_id = ri as u32;
        }
        for &si in &rb.spans {
            open_spans[si].poly_id = new_pid;
        }
        rects[ri] = ra;
        rects.push(rb);
    }

    // 7. Build deduplicated 3D vertices, conforming CCW NavPolys with 1-to-1 neighbor edges,
    //    and chunk-border NavPortals!
    let mut vert_map: BTreeMap<(usize, usize, i32), u32> = BTreeMap::new();
    let mut vertices: Vec<[f32; 3]> = Vec::new();

    let mut polys: Vec<NavPoly> = Vec::with_capacity(rects.len());
    let mut portals: Vec<NavPortal> = Vec::new();

    for (ri, r) in rects.iter().enumerate() {
        let w = r.x1 - r.x0;
        let h = r.y1 - r.y0;
        let mut p_verts: Vec<u32> = Vec::new();
        let mut p_nbs: Vec<u32> = Vec::new();
        let mut border_flags: Vec<bool> = Vec::new();

        let mut emit_side = |steps: &[(usize, usize, f32, u32, bool)],
                             vert_map: &mut BTreeMap<(usize, usize, i32), u32>,
                             vertices: &mut Vec<[f32; 3]>| {
            let mut i = 0usize;
            while i < steps.len() {
                let (gx, gy, z, nb, is_chunk_border) = steps[i];
                let vid = get_or_insert_corner_vertex(
                    gx,
                    gy,
                    z,
                    nx,
                    ny,
                    min_x,
                    min_y,
                    cs,
                    ch,
                    options.max_climb,
                    &col_open_ranges,
                    &open_spans,
                    vert_map,
                    vertices,
                );
                p_verts.push(vid);
                p_nbs.push(nb);
                border_flags.push(is_chunk_border);
                i += 1;
                while i < steps.len() && steps[i].3 == nb && steps[i].4 == is_chunk_border {
                    i += 1;
                }
            }
        };

        // Bottom: x = x0..x1, y = y0 (dir -Y = 3)
        let mut side = Vec::with_capacity(w);
        for rx in 0..w {
            let si = r.spans[rx];
            let nb = neighbor_poly(&open_spans, si, 3);
            side.push((
                r.x0 + rx,
                r.y0,
                open_spans[si].z,
                nb,
                r.y0 == 0 && nb == NO_NEIGHBOR,
            ));
        }
        emit_side(&side, &mut vert_map, &mut vertices);

        // Right: x = x1, y = y0..y1 (dir +X = 0)
        side.clear();
        for ry in 0..h {
            let si = r.spans[ry * w + (w - 1)];
            let nb = neighbor_poly(&open_spans, si, 0);
            side.push((
                r.x1,
                r.y0 + ry,
                open_spans[si].z,
                nb,
                r.x1 == nx && nb == NO_NEIGHBOR,
            ));
        }
        emit_side(&side, &mut vert_map, &mut vertices);

        // Top: x = x1..x0 (descending), y = y1 (dir +Y = 2)
        side.clear();
        for rx in (0..w).rev() {
            let si = r.spans[(h - 1) * w + rx];
            let nb = neighbor_poly(&open_spans, si, 2);
            side.push((
                r.x0 + rx + 1,
                r.y1,
                open_spans[si].z,
                nb,
                r.y1 == ny && nb == NO_NEIGHBOR,
            ));
        }
        emit_side(&side, &mut vert_map, &mut vertices);

        // Left: x = x0, y = y1..y0 (descending) (dir -X = 1)
        side.clear();
        for ry in (0..h).rev() {
            let si = r.spans[ry * w];
            let nb = neighbor_poly(&open_spans, si, 1);
            side.push((
                r.x0,
                r.y0 + ry + 1,
                open_spans[si].z,
                nb,
                r.x0 == 0 && nb == NO_NEIGHBOR,
            ));
        }
        emit_side(&side, &mut vert_map, &mut vertices);

        // Compute bounds & centroid.
        let mut b_min = [f32::INFINITY; 3];
        let mut b_max = [f32::NEG_INFINITY; 3];
        let mut c_sum = [0.0f32; 3];
        for &vi in &p_verts {
            let p = vertices[vi as usize];
            for k in 0..3 {
                b_min[k] = b_min[k].min(p[k]);
                b_max[k] = b_max[k].max(p[k]);
                c_sum[k] += p[k];
            }
        }
        let inv_n = 1.0 / p_verts.len().max(1) as f32;
        let center = [c_sum[0] * inv_n, c_sum[1] * inv_n, c_sum[2] * inv_n];

        // Record chunk-border portals for open edges flush with the chunk XY boundary.
        let nv = p_verts.len();
        for ei in 0..nv {
            if border_flags[ei] {
                let a = vertices[p_verts[ei] as usize];
                let b = vertices[p_verts[(ei + 1) % nv] as usize];
                portals.push(NavPortal {
                    poly_index: ri as u32,
                    edge_index: ei as u16,
                    left: b,
                    right: a,
                    chunk_id: options.chunk_id,
                    target_chunk_id: NO_NEIGHBOR,
                    target_poly_index: NO_NEIGHBOR,
                });
            }
        }

        polys.push(NavPoly {
            vertices: p_verts,
            neighbors: p_nbs,
            center,
            bounds_min: b_min,
            bounds_max: b_max,
            area: 0,
            flags: 1,
        });
    }

    Ok(NavMesh {
        vertices,
        polys,
        portals,
        off_mesh_links: Vec::new(),
        cell_size: cs,
        agent_height: options.agent_height,
        agent_radius: options.agent_radius,
    })
}

#[allow(clippy::too_many_arguments)]
fn get_or_insert_corner_vertex(
    gx: usize,
    gy: usize,
    ref_z: f32,
    nx: usize,
    ny: usize,
    min_x: f32,
    min_y: f32,
    cs: f32,
    ch: f32,
    max_climb: f32,
    col_open_ranges: &[(usize, usize)],
    open_spans: &[OpenSpan],
    vert_map: &mut BTreeMap<(usize, usize, i32), u32>,
    vertices: &mut Vec<[f32; 3]>,
) -> u32 {
    let mut z_sum = 0.0f32;
    let mut z_cnt = 0u32;
    for dy in [0isize, -1] {
        for dx in [0isize, -1] {
            let cx = gx as isize + dx;
            let cy = gy as isize + dy;
            if cx < 0 || cx >= nx as isize || cy < 0 || cy >= ny as isize {
                continue;
            }
            let (s, e) = col_open_ranges[cy as usize * nx + cx as usize];
            for sp in &open_spans[s..e] {
                if sp.poly_id != NO_NEIGHBOR && (sp.z - ref_z).abs() <= max_climb {
                    z_sum += sp.z;
                    z_cnt += 1;
                }
            }
        }
    }
    let z = if z_cnt > 0 {
        z_sum / z_cnt as f32
    } else {
        ref_z
    };
    let z_bucket = (z / (ch * 0.5)).round() as i32;
    if let Some(&vid) = vert_map.get(&(gx, gy, z_bucket)) {
        return vid;
    }
    let vid = vertices.len() as u32;
    vertices.push([min_x + gx as f32 * cs, min_y + gy as f32 * cs, z]);
    vert_map.insert((gx, gy, z_bucket), vid);
    vid
}

#[derive(Clone)]
struct RectPoly {
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
    spans: Vec<usize>,
}

fn neighbor_poly(open_spans: &[OpenSpan], si: usize, dir: usize) -> u32 {
    let nb = open_spans[si].neighbors[dir];
    if nb == NO_NEIGHBOR {
        NO_NEIGHBOR
    } else {
        open_spans[nb as usize].poly_id
    }
}

fn count_rect_perimeter_segments(r: &RectPoly, open_spans: &[OpenSpan]) -> usize {
    let w = r.x1 - r.x0;
    let h = r.y1 - r.y0;
    let mut segs = 0usize;
    // Bottom (-Y = 3)
    let mut prev = None;
    for rx in 0..w {
        let nb = neighbor_poly(open_spans, r.spans[rx], 3);
        if prev != Some(nb) {
            segs += 1;
            prev = Some(nb);
        }
    }
    // Right (+X = 0)
    prev = None;
    for ry in 0..h {
        let nb = neighbor_poly(open_spans, r.spans[ry * w + (w - 1)], 0);
        if prev != Some(nb) {
            segs += 1;
            prev = Some(nb);
        }
    }
    // Top (+Y = 2)
    prev = None;
    for rx in (0..w).rev() {
        let nb = neighbor_poly(open_spans, r.spans[(h - 1) * w + rx], 2);
        if prev != Some(nb) {
            segs += 1;
            prev = Some(nb);
        }
    }
    // Left (-X = 1)
    prev = None;
    for ry in (0..h).rev() {
        let nb = neighbor_poly(open_spans, r.spans[ry * w], 1);
        if prev != Some(nb) {
            segs += 1;
            prev = Some(nb);
        }
    }
    segs
}

// ============================================================================
// 3. Chunk HLOD Merging & Garland–Heckbert QEM Simplification
// ============================================================================

/// Configuration for [`bake_chunk_hlod`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct HlodOptions {
    /// Target maximum triangle count for the merged single-draw-call HLOD mesh.
    pub target_triangles: usize,
    /// Optional weld distance for snapping nearly-coincident instance vertices before QEM.
    pub weld_epsilon: f32,
}

impl Default for HlodOptions {
    fn default() -> Self {
        Self {
            target_triangles: 512,
            weld_epsilon: 1e-4,
        }
    }
}

/// Transform and merge multiple distant chunk `(mesh, Frame)` instances into a unified mesh,
/// then decimate via pure-Rust Garland–Heckbert Quadric Error Metrics (QEM) into a compact
/// single-draw-call HLOD [`PolyMesh`].
pub fn bake_chunk_hlod(
    instances: &[(&PolyMesh, Frame)],
    options: &HlodOptions,
) -> Result<PolyMesh, ModelError> {
    if instances.is_empty() {
        return Err(invalid("bake_chunk_hlod requires at least one instance"));
    }
    if options.target_triangles < 4 {
        return Err(invalid("HlodOptions::target_triangles must be >= 4"));
    }

    // 1. Merge transformed triangles across all instances with spatial vertex welding.
    let inv_eps = if options.weld_epsilon > 1e-7 {
        1.0 / f64::from(options.weld_epsilon)
    } else {
        1e5
    };
    let mut welded: BTreeMap<(i64, i64, i64), usize> = BTreeMap::new();
    let mut positions: Vec<[f64; 3]> = Vec::new();
    let mut uvs: Vec<[f32; 2]> = Vec::new();
    let mut tris: Vec<[usize; 3]> = Vec::new();

    for (mesh, frame) in instances {
        frame
            .validate_runtime()
            .map_err(|e| invalid(e.to_string()))?;
        let (local_pos, local_uvs, local_tris) = extract_mesh_triangles_with_uvs(mesh)?;
        let mut local_to_global = Vec::with_capacity(local_pos.len());
        for (pi, &p) in local_pos.iter().enumerate() {
            let wp = transform_by_frame(frame, p);
            let qk = (
                (wp[0] * inv_eps).round() as i64,
                (wp[1] * inv_eps).round() as i64,
                (wp[2] * inv_eps).round() as i64,
            );
            let gid = if let Some(&existing) = welded.get(&qk) {
                existing
            } else {
                let id = positions.len();
                positions.push(wp);
                uvs.push(local_uvs[pi]);
                welded.insert(qk, id);
                id
            };
            local_to_global.push(gid);
        }
        for [a, b, c] in local_tris {
            let ga = local_to_global[a as usize];
            let gb = local_to_global[b as usize];
            let gc = local_to_global[c as usize];
            if ga != gb && gb != gc && gc != ga {
                tris.push([ga, gb, gc]);
            }
        }
    }

    if tris.is_empty() {
        return Err(invalid("bake_chunk_hlod merged zero valid triangles"));
    }

    // 2. Garland–Heckbert QEM edge-collapse decimation when above `target_triangles`.
    let (dec_pos, dec_uvs, dec_tris) = if tris.len() > options.target_triangles {
        qem_simplify_triangles(positions, uvs, tris, options.target_triangles)
    } else {
        (positions, uvs, tris)
    };

    // 3. Materialize single-material HLOD `PolyMesh`.
    let mut out = PolyMesh::default();
    let mut used = vec![false; dec_pos.len()];
    for &[a, b, c] in &dec_tris {
        used[a] = true;
        used[b] = true;
        used[c] = true;
    }
    let mut remap: Vec<Option<VertexId>> = vec![None; dec_pos.len()];
    for (i, &p) in dec_pos.iter().enumerate() {
        if used[i] {
            let vid = add_vertex(&mut out, [p[0] as f32, p[1] as f32, p[2] as f32])?;
            remap[i] = Some(vid);
        }
    }
    for &[a, b, c] in &dec_tris {
        if let (Some(va), Some(vb), Some(vc)) = (remap[a], remap[b], remap[c]) {
            let p0 = out.vertices[&va];
            let p1 = out.vertices[&vb];
            let p2 = out.vertices[&vc];
            if mesh_core::triangle_degenerate([p0, p1, p2]) {
                continue;
            }
            let fid = add_face(
                &mut out,
                vec![va, vb, vc],
                vec![dec_uvs[a], dec_uvs[b], dec_uvs[c]],
                0,
            )?;
            out.faces.get_mut(&fid).unwrap().shading = FaceShading::Flat;
        }
    }
    rebuild_edges_with_boundary(&mut out)?;
    Ok(out)
}

/// Symmetric 4x4 Garland–Heckbert quadric matrix stored in 10 upper-triangular floats.
#[derive(Clone, Copy, Default)]
struct Quadric([f64; 10]);

impl Quadric {
    fn from_plane(a: f64, b: f64, c: f64, d: f64) -> Self {
        Self([
            a * a,
            a * b,
            a * c,
            a * d,
            b * b,
            b * c,
            b * d,
            c * c,
            c * d,
            d * d,
        ])
    }

    fn add(self, o: Self) -> Self {
        Self(std::array::from_fn(|i| self.0[i] + o.0[i]))
    }

    fn eval(self, p: [f64; 3]) -> f64 {
        let [x, y, z] = p;
        let q = self.0;
        (q[0] * x * x
            + 2.0 * q[1] * x * y
            + 2.0 * q[2] * x * z
            + 2.0 * q[3] * x
            + q[4] * y * y
            + 2.0 * q[5] * y * z
            + 2.0 * q[6] * y
            + q[7] * z * z
            + 2.0 * q[8] * z
            + q[9])
            .max(0.0)
    }

    /// Optimal collapse target minimizing `v^T Q v`, falling back to best of endpoints & midpoint.
    fn optimal_point(self, pa: [f64; 3], pb: [f64; 3]) -> ([f64; 3], f64) {
        let q = self.0;
        // Solve 3x3 symmetric system `A * x = -b`.
        let det = q[0] * (q[4] * q[7] - q[5] * q[5]) - q[1] * (q[1] * q[7] - q[5] * q[2])
            + q[2] * (q[1] * q[5] - q[4] * q[2]);
        let mid = [
            0.5 * (pa[0] + pb[0]),
            0.5 * (pa[1] + pb[1]),
            0.5 * (pa[2] + pb[2]),
        ];
        let mut best_p = mid;
        let mut best_e = self.eval(mid);
        for cand in [pa, pb] {
            let e = self.eval(cand);
            if e < best_e {
                best_e = e;
                best_p = cand;
            }
        }
        if det.abs() > 1e-10 {
            let inv = 1.0 / det;
            let c00 = q[4] * q[7] - q[5] * q[5];
            let c01 = -(q[1] * q[7] - q[5] * q[2]);
            let c02 = q[1] * q[5] - q[4] * q[2];
            let c11 = q[0] * q[7] - q[2] * q[2];
            let c12 = -(q[0] * q[5] - q[1] * q[2]);
            let c22 = q[0] * q[4] - q[1] * q[1];
            let bx = -q[3];
            let by = -q[6];
            let bz = -q[8];
            let opt = [
                (c00 * bx + c01 * by + c02 * bz) * inv,
                (c01 * bx + c11 * by + c12 * bz) * inv,
                (c02 * bx + c12 * by + c22 * bz) * inv,
            ];
            let edge_len2 = dist_sq64(pa, pb);
            if opt.iter().all(|c| c.is_finite()) && dist_sq64(opt, mid) <= edge_len2 * 4.0 + 1e-6 {
                let e = self.eval(opt);
                if e < best_e {
                    best_e = e;
                    best_p = opt;
                }
            }
        }
        (best_p, best_e)
    }
}

#[derive(Clone, Copy)]
struct CollapseCandidate {
    cost: f64,
    u: usize,
    v: usize,
    gen_u: u32,
    gen_v: u32,
    target: [f64; 3],
}

impl PartialEq for CollapseCandidate {
    fn eq(&self, other: &Self) -> bool {
        self.u == other.u && self.v == other.v && self.cost.to_bits() == other.cost.to_bits()
    }
}
impl Eq for CollapseCandidate {}
impl Ord for CollapseCandidate {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .cost
            .total_cmp(&self.cost)
            .then_with(|| other.u.cmp(&self.u))
            .then_with(|| other.v.cmp(&self.v))
    }
}
impl PartialOrd for CollapseCandidate {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

type QemMeshBuffers = (Vec<[f64; 3]>, Vec<[f32; 2]>, Vec<[usize; 3]>);

fn qem_simplify_triangles(
    mut pos: Vec<[f64; 3]>,
    mut uvs: Vec<[f32; 2]>,
    mut tris: Vec<[usize; 3]>,
    target_tris: usize,
) -> QemMeshBuffers {
    let n_verts = pos.len();
    let mut quadrics = vec![Quadric::default(); n_verts];
    let mut vert_tris: Vec<Vec<usize>> = vec![Vec::new(); n_verts];
    let mut tri_alive = vec![true; tris.len()];
    let mut vert_alive = vec![true; n_verts];
    let mut vert_gen = vec![0u32; n_verts];
    let mut edges: BTreeSet<(usize, usize)> = BTreeSet::new();

    for (ti, &[a, b, c]) in tris.iter().enumerate() {
        vert_tris[a].push(ti);
        vert_tris[b].push(ti);
        vert_tris[c].push(ti);
        edges.insert((a.min(b), a.max(b)));
        edges.insert((b.min(c), b.max(c)));
        edges.insert((c.min(a), c.max(a)));
        let n = cross64(sub64(pos[b], pos[a]), sub64(pos[c], pos[a]));
        let len = dot64(n, n).sqrt();
        if len > 1e-14 {
            let un = [n[0] / len, n[1] / len, n[2] / len];
            let d = -dot64(un, pos[a]);
            let q = Quadric::from_plane(un[0], un[1], un[2], d);
            quadrics[a] = quadrics[a].add(q);
            quadrics[b] = quadrics[b].add(q);
            quadrics[c] = quadrics[c].add(q);
        }
    }

    let mut heap: BinaryHeap<CollapseCandidate> = BinaryHeap::with_capacity(edges.len());
    for (u, v) in edges {
        let q = quadrics[u].add(quadrics[v]);
        let (target, cost) = q.optimal_point(pos[u], pos[v]);
        heap.push(CollapseCandidate {
            cost,
            u,
            v,
            gen_u: 0,
            gen_v: 0,
            target,
        });
    }

    let mut live_tris = tris.len();
    while live_tris > target_tris {
        let Some(cand) = heap.pop() else {
            break;
        };
        if !vert_alive[cand.u]
            || !vert_alive[cand.v]
            || vert_gen[cand.u] != cand.gen_u
            || vert_gen[cand.v] != cand.gen_v
        {
            continue;
        }
        let keep = cand.u.min(cand.v);
        let drop = cand.u.max(cand.v);

        // Verify collapse does not flip surviving triangle normals severely.
        let mut flips = false;
        for &ti in vert_tris[keep].iter().chain(&vert_tris[drop]) {
            if !tri_alive[ti] {
                continue;
            }
            let t = tris[ti];
            if (t[0] == keep || t[1] == keep || t[2] == keep)
                && (t[0] == drop || t[1] == drop || t[2] == drop)
            {
                continue; // Deleted by collapse.
            }
            let old_n = cross64(sub64(pos[t[1]], pos[t[0]]), sub64(pos[t[2]], pos[t[0]]));
            let p0 = if t[0] == keep || t[0] == drop {
                cand.target
            } else {
                pos[t[0]]
            };
            let p1 = if t[1] == keep || t[1] == drop {
                cand.target
            } else {
                pos[t[1]]
            };
            let p2 = if t[2] == keep || t[2] == drop {
                cand.target
            } else {
                pos[t[2]]
            };
            let new_n = cross64(sub64(p1, p0), sub64(p2, p0));
            if dot64(old_n, new_n) < 0.0 {
                flips = true;
                break;
            }
        }
        if flips {
            continue;
        }

        // Commit collapse `drop -> keep`.
        pos[keep] = cand.target;
        uvs[keep] = [
            0.5 * (uvs[keep][0] + uvs[drop][0]),
            0.5 * (uvs[keep][1] + uvs[drop][1]),
        ];
        quadrics[keep] = quadrics[keep].add(quadrics[drop]);
        vert_alive[drop] = false;
        vert_gen[keep] = vert_gen[keep].wrapping_add(1);

        let dropped_tris = std::mem::take(&mut vert_tris[drop]);
        for ti in dropped_tris {
            if !tri_alive[ti] {
                continue;
            }
            for slot in &mut tris[ti] {
                if *slot == drop {
                    *slot = keep;
                }
            }
            let [a, b, c] = tris[ti];
            if a == b || b == c || c == a {
                tri_alive[ti] = false;
                live_tris = live_tris.saturating_sub(1);
            } else {
                vert_tris[keep].push(ti);
            }
        }
        // Prune dead triangles on `keep` and collect updated 1-ring neighbors.
        let mut ring_neighbors = BTreeSet::new();
        vert_tris[keep].retain(|&ti| {
            if !tri_alive[ti] {
                return false;
            }
            let [a, b, c] = tris[ti];
            if a == b || b == c || c == a {
                tri_alive[ti] = false;
                live_tris = live_tris.saturating_sub(1);
                return false;
            }
            for v in [a, b, c] {
                if v != keep && vert_alive[v] {
                    ring_neighbors.insert(v);
                }
            }
            true
        });

        for nb in ring_neighbors {
            let q = quadrics[keep].add(quadrics[nb]);
            let (target, cost) = q.optimal_point(pos[keep], pos[nb]);
            heap.push(CollapseCandidate {
                cost,
                u: keep.min(nb),
                v: keep.max(nb),
                gen_u: vert_gen[keep.min(nb)],
                gen_v: vert_gen[keep.max(nb)],
                target,
            });
        }
    }

    let kept_tris = tris
        .into_iter()
        .enumerate()
        .filter_map(|(ti, t)| tri_alive[ti].then_some(t))
        .collect();
    (pos, uvs, kept_tris)
}

// ============================================================================
// 4. Multi-View Octahedral Impostor Atlas Baker
// ============================================================================

/// Configuration for [`bake_octahedral_impostor`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct ImpostorOptions {
    /// Number of octahedral grid views per axis (`grid_size × grid_size` tiles, clamped `2..=16`).
    pub grid_size: usize,
    /// Pixel resolution of each square octahedral tile (`tile_size × tile_size`, clamped `8..=128`).
    pub tile_size: usize,
    /// When `true`, encodes upper-hemisphere (`z >= 0`) octahedral views; when `false`, full sphere.
    pub hemisphere: bool,
    /// Default linear albedo tint when the mesh has no vertex colors.
    pub base_color: [f32; 3],
}

impl Default for ImpostorOptions {
    fn default() -> Self {
        Self {
            grid_size: 4,
            tile_size: 32,
            hemisphere: true,
            base_color: [0.75, 0.72, 0.68],
        }
    }
}

/// Baked octahedral impostor atlas buffers (RGBA8 albedo + world-normal) and billboard quad mesh.
#[derive(Clone, Debug)]
pub struct OctahedralImpostor {
    pub grid_size: usize,
    pub tile_size: usize,
    pub atlas_width: u32,
    pub atlas_height: u32,
    pub hemisphere: bool,
    pub bounding_center: [f32; 3],
    pub bounding_radius: f32,
    /// `atlas_width * atlas_height * 4` RGBA8 shaded albedo + coverage alpha.
    pub albedo_rgba: Vec<u8>,
    /// `atlas_width * atlas_height * 4` RGBA8 world-space normal (`0.5*n + 0.5`) + coverage alpha.
    pub normal_rgba: Vec<u8>,
    /// Double-sided billboard quad `PolyMesh` sized to the object's bounding sphere.
    pub billboard_mesh: PolyMesh,
}

/// Bake a deterministic multi-view octahedral impostor atlas (RGBA albedo + normal) and
/// camera-facing billboard quad mesh for a distant prop or foliage asset.
pub fn bake_octahedral_impostor(
    mesh: &PolyMesh,
    options: &ImpostorOptions,
) -> Result<OctahedralImpostor, ModelError> {
    let grid_size = options.grid_size.clamp(2, 16);
    let tile_size = options.tile_size.clamp(8, 128);
    let atlas_w = grid_size * tile_size;
    let atlas_h = grid_size * tile_size;

    let (positions, indices) = extract_mesh_triangles(mesh)?;
    if indices.is_empty() {
        return Err(invalid(
            "bake_octahedral_impostor requires at least one triangle",
        ));
    }

    let mut lo = [f32::INFINITY; 3];
    let mut hi = [f32::NEG_INFINITY; 3];
    for &p in &positions {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let center = [
        0.5 * (lo[0] + hi[0]),
        0.5 * (lo[1] + hi[1]),
        0.5 * (lo[2] + hi[2]),
    ];
    let mut radius_sq = 0.0f32;
    for &p in &positions {
        let d = sub3(p, center);
        radius_sq = radius_sq.max(dot3(d, d));
    }
    let radius = radius_sq.sqrt().max(1e-4);

    // Precompute triangle face normals.
    let tri_normals: Vec<[f32; 3]> = indices
        .iter()
        .map(|tri| {
            let a = positions[tri[0] as usize];
            let b = positions[tri[1] as usize];
            let c = positions[tri[2] as usize];
            normalize3(cross3(sub3(b, a), sub3(c, a))).unwrap_or([0.0, 0.0, 1.0])
        })
        .collect();

    let mut albedo_rgba = vec![0u8; atlas_w * atlas_h * 4];
    let mut normal_rgba = vec![0u8; atlas_w * atlas_h * 4];
    let mut depth_buf = vec![f32::NEG_INFINITY; tile_size * tile_size];

    let light_dir = normalize3([0.45, 0.35, 0.82]).unwrap();
    let base_c = options.base_color.map(|c| c.clamp(0.0, 1.0));

    for ty in 0..grid_size {
        for tx in 0..grid_size {
            depth_buf.fill(f32::NEG_INFINITY);
            let u = if grid_size > 1 {
                (tx as f32 / (grid_size - 1) as f32) * 2.0 - 1.0
            } else {
                0.0
            };
            let v = if grid_size > 1 {
                (ty as f32 / (grid_size - 1) as f32) * 2.0 - 1.0
            } else {
                0.0
            };
            let view_dir = if options.hemisphere {
                oct_hemi_decode(u, v)
            } else {
                oct_sphere_decode(u, v)
            };
            let (cam_right, cam_up) = camera_basis_from_view(view_dir);
            let inv_r = 1.0 / radius;

            for (ti, tri) in indices.iter().enumerate() {
                let p0 = sub3(positions[tri[0] as usize], center);
                let p1 = sub3(positions[tri[1] as usize], center);
                let p2 = sub3(positions[tri[2] as usize], center);
                let n = tri_normals[ti];

                let proj = |p: [f32; 3]| -> [f32; 3] {
                    let sx = (dot3(p, cam_right) * inv_r * 0.48 + 0.5) * tile_size as f32;
                    let sy = (dot3(p, cam_up) * inv_r * 0.48 + 0.5) * tile_size as f32;
                    let sz = dot3(p, view_dir); // Larger = closer to camera along +view_dir.
                    [sx, sy, sz]
                };
                let s0 = proj(p0);
                let s1 = proj(p1);
                let s2 = proj(p2);

                let area2 = (s1[0] - s0[0]) * (s2[1] - s0[1]) - (s1[1] - s0[1]) * (s2[0] - s0[0]);
                if area2.abs() <= 1e-6 {
                    continue;
                }
                let inv_area = 1.0 / area2;

                let min_px = (s0[0].min(s1[0]).min(s2[0]).floor() as isize)
                    .clamp(0, tile_size as isize - 1) as usize;
                let max_px = (s0[0].max(s1[0]).max(s2[0]).ceil() as isize)
                    .clamp(0, tile_size as isize - 1) as usize;
                let min_py = (s0[1].min(s1[1]).min(s2[1]).floor() as isize)
                    .clamp(0, tile_size as isize - 1) as usize;
                let max_py = (s0[1].max(s1[1]).max(s2[1]).ceil() as isize)
                    .clamp(0, tile_size as isize - 1) as usize;

                let ndotl = dot3(n, light_dir).max(0.0);
                let shade = 0.25 + 0.75 * ndotl;
                let r_u8 = ((base_c[0] * shade).clamp(0.0, 1.0) * 255.0).round() as u8;
                let g_u8 = ((base_c[1] * shade).clamp(0.0, 1.0) * 255.0).round() as u8;
                let b_u8 = ((base_c[2] * shade).clamp(0.0, 1.0) * 255.0).round() as u8;
                let nx_u8 = ((n[0] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
                let ny_u8 = ((n[1] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
                let nz_u8 = ((n[2] * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;

                for py in min_py..=max_py {
                    let y = py as f32 + 0.5;
                    for px in min_px..=max_px {
                        let x = px as f32 + 0.5;
                        let w0 = ((s1[0] - x) * (s2[1] - y) - (s1[1] - y) * (s2[0] - x)) * inv_area;
                        let w1 = ((s2[0] - x) * (s0[1] - y) - (s2[1] - y) * (s0[0] - x)) * inv_area;
                        let w2 = 1.0 - w0 - w1;
                        if w0 >= -1e-4 && w1 >= -1e-4 && w2 >= -1e-4 {
                            let z = w0 * s0[2] + w1 * s1[2] + w2 * s2[2];
                            let d_idx = py * tile_size + px;
                            if z > depth_buf[d_idx] {
                                depth_buf[d_idx] = z;
                                let ax = tx * tile_size + px;
                                let ay = ty * tile_size + py;
                                let off = (ay * atlas_w + ax) * 4;
                                albedo_rgba[off] = r_u8;
                                albedo_rgba[off + 1] = g_u8;
                                albedo_rgba[off + 2] = b_u8;
                                albedo_rgba[off + 3] = 255;
                                normal_rgba[off] = nx_u8;
                                normal_rgba[off + 1] = ny_u8;
                                normal_rgba[off + 2] = nz_u8;
                                normal_rgba[off + 3] = 255;
                            }
                        }
                    }
                }
            }
        }
    }

    // Construct a clean billboard quad `PolyMesh` centered at `center` with half-size `radius`.
    let mut billboard = PolyMesh::default();
    let v0 = add_vertex(
        &mut billboard,
        [center[0] - radius, center[1], center[2] - radius],
    )?;
    let v1 = add_vertex(
        &mut billboard,
        [center[0] + radius, center[1], center[2] - radius],
    )?;
    let v2 = add_vertex(
        &mut billboard,
        [center[0] + radius, center[1], center[2] + radius],
    )?;
    let v3 = add_vertex(
        &mut billboard,
        [center[0] - radius, center[1], center[2] + radius],
    )?;
    add_face(
        &mut billboard,
        vec![v0, v1, v2, v3],
        vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
        0,
    )?;
    rebuild_edges_with_boundary(&mut billboard)?;

    Ok(OctahedralImpostor {
        grid_size,
        tile_size,
        atlas_width: atlas_w as u32,
        atlas_height: atlas_h as u32,
        hemisphere: options.hemisphere,
        bounding_center: center,
        bounding_radius: radius,
        albedo_rgba,
        normal_rgba,
        billboard_mesh: billboard,
    })
}

fn oct_hemi_decode(u: f32, v: f32) -> [f32; 3] {
    // Upper hemisphere octahedral mapping (`z >= 0` in Z-up).
    let x = 0.5 * (u + v);
    let y = 0.5 * (u - v);
    let z = (1.0 - x.abs() - y.abs()).max(0.0);
    normalize3([x, y, z]).unwrap_or([0.0, 0.0, 1.0])
}

fn oct_sphere_decode(u: f32, v: f32) -> [f32; 3] {
    let mut x = u;
    let mut y = v;
    let z = 1.0 - x.abs() - y.abs();
    if z < 0.0 {
        let ox = x;
        let oy = y;
        x = (1.0 - oy.abs()) * if ox >= 0.0 { 1.0 } else { -1.0 };
        y = (1.0 - ox.abs()) * if oy >= 0.0 { 1.0 } else { -1.0 };
    }
    normalize3([x, y, z]).unwrap_or([0.0, 0.0, 1.0])
}

fn camera_basis_from_view(view_dir: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let ref_up = if view_dir[2].abs() < 0.95 {
        [0.0, 0.0, 1.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let right = normalize3(cross3(ref_up, view_dir)).unwrap_or([1.0, 0.0, 0.0]);
    let up = normalize3(cross3(view_dir, right)).unwrap_or([0.0, 1.0, 0.0]);
    (right, up)
}

// ============================================================================
// Internal Geometry Helpers
// ============================================================================

type ExtractedTris = (Vec<[f32; 3]>, Vec<[u32; 3]>);
type ExtractedTrisWithUvs = (Vec<[f32; 3]>, Vec<[f32; 2]>, Vec<[u32; 3]>);

fn extract_mesh_triangles(mesh: &PolyMesh) -> Result<ExtractedTris, ModelError> {
    if mesh.vertices.is_empty() || mesh.faces.is_empty() {
        return Err(invalid("world compiler requires a nonempty PolyMesh"));
    }
    let mut vid_to_idx: BTreeMap<VertexId, u32> = BTreeMap::new();
    let mut positions = Vec::with_capacity(mesh.vertices.len());
    for (&vid, &pos) in &mesh.vertices {
        if pos.iter().any(|c| !c.is_finite()) {
            return Err(invalid("PolyMesh contains non-finite vertex position"));
        }
        let idx = positions.len() as u32;
        vid_to_idx.insert(vid, idx);
        positions.push(pos);
    }
    let mut indices = Vec::with_capacity(mesh.faces.len() * 2);
    for face in mesh.faces.values() {
        if let Ok(tris) = face_triangles(mesh, face) {
            for [a, b, c] in tris {
                indices.push([
                    vid_to_idx[&face.vertices[a]],
                    vid_to_idx[&face.vertices[b]],
                    vid_to_idx[&face.vertices[c]],
                ]);
            }
        } else if face.vertices.len() >= 3 {
            let v0 = vid_to_idx[&face.vertices[0]];
            for i in 1..face.vertices.len() - 1 {
                indices.push([
                    v0,
                    vid_to_idx[&face.vertices[i]],
                    vid_to_idx[&face.vertices[i + 1]],
                ]);
            }
        }
    }
    Ok((positions, indices))
}

fn extract_mesh_triangles_with_uvs(mesh: &PolyMesh) -> Result<ExtractedTrisWithUvs, ModelError> {
    let (positions, indices) = extract_mesh_triangles(mesh)?;
    let mut vid_to_idx: BTreeMap<VertexId, usize> = BTreeMap::new();
    for (i, &vid) in mesh.vertices.keys().enumerate() {
        vid_to_idx.insert(vid, i);
    }
    let mut uvs = vec![[0.0f32; 2]; positions.len()];
    for face in mesh.faces.values() {
        for (ci, &vid) in face.vertices.iter().enumerate() {
            if let (Some(&idx), Some(&uv)) = (vid_to_idx.get(&vid), face.corner_uvs.get(ci)) {
                uvs[idx] = uv;
            }
        }
    }
    Ok((positions, uvs, indices))
}

fn transform_by_frame(frame: &Frame, p: [f32; 3]) -> [f64; 3] {
    let x = f64::from(p[0]);
    let y = f64::from(p[1]);
    let z = f64::from(p[2]);
    let r = frame.rotation;
    let t = frame.translation;
    [
        f64::from(t[0]) + f64::from(r[0][0]) * x + f64::from(r[0][1]) * y + f64::from(r[0][2]) * z,
        f64::from(t[1]) + f64::from(r[1][0]) * x + f64::from(r[1][1]) * y + f64::from(r[1][2]) * z,
        f64::from(t[2]) + f64::from(r[2][0]) * x + f64::from(r[2][1]) * y + f64::from(r[2][2]) * z,
    ]
}

fn insert_solid_span(col: &mut Vec<SolidSpan>, mut span: SolidSpan, merge_eps: f32) {
    let mut i = 0usize;
    while i < col.len() {
        let cur = col[i];
        if span.z_max + merge_eps < cur.z_min {
            col.insert(i, span);
            return;
        }
        if span.z_min <= cur.z_max + merge_eps {
            let new_min = span.z_min.min(cur.z_min);
            let new_max = span.z_max.max(cur.z_max);
            let new_walkable = if (span.z_max - cur.z_max).abs() <= merge_eps * 0.5 {
                // Match Recast `rcAddSpan`: when a supporting vertical wall below shares the exact
                // top elevation `z_max` of a horizontal walkable deck, preserve walkability; a wall
                // rising *above* the deck has strictly greater `z_max` and overrides to non-walkable.
                span.walkable || cur.walkable
            } else if span.z_max > cur.z_max {
                span.walkable
            } else {
                cur.walkable
            };
            span = SolidSpan {
                z_min: new_min,
                z_max: new_max,
                walkable: new_walkable,
            };
            col.remove(i);
        } else {
            i += 1;
        }
    }
    col.push(span);
}

/// Exact 2D triangle-vs-square overlap test in XY (handles horizontal, sloped, AND vertical triangles!).
fn tri_overlaps_cell_2d(
    a: [f32; 3],
    b: [f32; 3],
    c: [f32; 3],
    cx: f32,
    cy: f32,
    half: f32,
) -> bool {
    let min_x = a[0].min(b[0]).min(c[0]);
    let max_x = a[0].max(b[0]).max(c[0]);
    let min_y = a[1].min(b[1]).min(c[1]);
    let max_y = a[1].max(b[1]).max(c[1]);
    if max_x < cx - half || min_x > cx + half || max_y < cy - half || min_y > cy + half {
        return false;
    }
    // Check separating axes along the 3 2D triangle edge normals.
    let pts = [
        [a[0] - cx, a[1] - cy],
        [b[0] - cx, b[1] - cy],
        [c[0] - cx, c[1] - cy],
    ];
    for i in 0..3 {
        let p0 = pts[i];
        let p1 = pts[(i + 1) % 3];
        let ex = p1[0] - p0[0];
        let ey = p1[1] - p0[1];
        let nx = -ey;
        let ny = ex;
        let r = half * (nx.abs() + ny.abs());
        let d0 = nx * pts[0][0] + ny * pts[0][1];
        let d1 = nx * pts[1][0] + ny * pts[1][1];
        let d2 = nx * pts[2][0] + ny * pts[2][1];
        let t_lo = d0.min(d1).min(d2);
        let t_hi = d0.max(d1).max(d2);
        if t_lo > r || t_hi < -r {
            return false;
        }
    }
    true
}

#[inline]
fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[inline]
fn normalize3(v: [f32; 3]) -> Option<[f32; 3]> {
    let len = dot3(v, v).sqrt();
    if len.is_finite() && len > 1e-12 {
        Some([v[0] / len, v[1] / len, v[2] / len])
    } else {
        None
    }
}

#[inline]
fn sub64(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn dot64(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn cross64(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[inline]
fn dist_sq64(a: [f64; 3], b: [f64; 3]) -> f64 {
    let d = sub64(a, b);
    dot64(d, d)
}
