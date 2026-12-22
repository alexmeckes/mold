//! Seam-aware sparse Conjugate-Gradient LSCM UV unwrapper, multi-angle
//! raster-footprint chart packer, and `UV0`/`UV1` lightmap channel support.
//!
//! Design goals:
//! - Pure safe Rust (`#![forbid(unsafe_code)]`), zero external dependencies,
//!   deterministic `BTreeMap`/`BTreeSet` iteration, and `wasm32`-compatible.
//! - Sparse CSR normal-equations assembly + Jacobi-preconditioned Conjugate
//!   Gradient (PCG) solving Least-Squares Conformal Maps (Lévy et al. 2002)
//!   with $O(V \cdot \text{iters})$ time & memory — no dense 256-vertex cliff.
//! - Automatic seam-aware chart partitioning: respects authored `edge.seam`,
//!   optional dihedral feature cuts, and deterministic dual-tree / geodesic
//!   slit cutting for closed, cylindrical, or higher-genus components.
//! - Multi-angle conservative raster-footprint bitmask packing so concave and
//!   organic islands nest tightly into empty space with guaranteed zero UV
//!   triangle overlap.
//! - Full support for primary `UV0` (`corner_uvs`) and secondary lightmap
//!   `UV1` (`game_attributes.uv1`) while keeping the untouched channel exact.

use super::{
    count_uv_overlaps, face_triangles, for_each_boundary_corner_pair, key, sub, tri_tile_area,
    turn2d, unit,
};
use crate::{EdgeId, FaceId, ModelError, PolyMesh, VertexId, cross, dot, invalid, unsupported};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, BinaryHeap, VecDeque};

/// Configuration for [`unwrap_lscm_and_pack`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct LscmUnwrapOptions {
    /// Target UV channel: `0` = primary `corner_uvs`, `1` = lightmap `game_attributes.uv1`.
    pub channel: u8,
    /// Split charts along authored `edge.seam == true` edges (default `true`).
    pub respect_seams: bool,
    /// Optional sharp dihedral-angle threshold in degrees (`1.0..=179.0`) treated
    /// as additional automatic chart seams. Set to `None` to respect only authored
    /// seams and minimal topological disk-cutting.
    pub auto_seam_dihedral_deg: Option<f32>,
    /// Minimum normalized margin between packed charts in `[0.0, 0.25]` (default `0.01`).
    pub margin: f32,
    /// Reference texture resolution in pixels (`64..=16384`, default `1024`).
    pub texture_size: u32,
    /// Optional explicit texel density (pixels per world unit). When `None`, maximizes
    /// uniform scale across all charts to fill `[0, 1]^2`.
    pub texel_density: Option<f32>,
    /// Deterministic raster occupancy grid resolution (`32..=256`, default `128`).
    pub pack_grid_resolution: u32,
    /// Number of candidate rotations per chart (`1`, `4`, or `8`; default `8` = 45° steps).
    pub pack_rotations: u8,
    /// Maximum Jacobi-PCG iterations per LSCM chart solve (default `2000`).
    pub max_cg_iterations: usize,
    /// Relative residual convergence tolerance for PCG (default `1e-9`).
    pub cg_tolerance: f64,
    /// When `true` and `channel == 0`, writes resulting chart boundary edges to `edge.seam`.
    /// Ignored when `channel == 1` so lightmap generation never mutates primary topology seams.
    pub mark_resulting_seams: bool,
}

impl Default for LscmUnwrapOptions {
    fn default() -> Self {
        Self {
            channel: 0,
            respect_seams: true,
            auto_seam_dihedral_deg: Some(65.0),
            margin: 0.01,
            texture_size: 1024,
            texel_density: None,
            pack_grid_resolution: 128,
            pack_rotations: 8,
            max_cg_iterations: 2000,
            cg_tolerance: 1e-9,
            mark_resulting_seams: false,
        }
    }
}

/// Metrics returned by [`unwrap_lscm_and_pack`] and [`inspect_uv_channel_report`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct LscmUnwrapReport {
    pub channel: u8,
    pub chart_count: usize,
    pub seam_edge_count: usize,
    pub vertex_count: usize,
    pub triangle_count: usize,
    pub utilization: f32,
    pub min_texel_density: f32,
    pub max_texel_density: f32,
    pub density_ratio: f32,
    pub mean_conformal_distortion: f32,
    pub max_conformal_distortion: f32,
    pub flipped_triangle_count: usize,
    pub overlap_count: usize,
    pub out_of_tile_count: usize,
    pub packed_scale: f32,
    pub cg_iterations_total: usize,
}

fn validate_options(opts: &LscmUnwrapOptions) -> Result<(), ModelError> {
    if opts.channel > 1 {
        return Err(unsupported("LSCM UV channel must be 0 (UV0) or 1 (UV1)"));
    }
    if let Some(deg) = opts.auto_seam_dihedral_deg
        && (!deg.is_finite() || !(1.0..=179.0).contains(&deg))
    {
        return Err(invalid(
            "auto_seam_dihedral_deg must be finite in 1.0..=179.0",
        ));
    }
    if !opts.margin.is_finite() || !(0.0..=0.25).contains(&opts.margin) {
        return Err(invalid("LSCM margin must be finite in 0.0..=0.25"));
    }
    if !(64..=16384).contains(&opts.texture_size) {
        return Err(invalid("LSCM texture_size must be in 64..=16384"));
    }
    if let Some(td) = opts.texel_density
        && (!td.is_finite() || td <= 0.0)
    {
        return Err(invalid("LSCM texel_density must be finite and positive"));
    }
    if !(32..=256).contains(&opts.pack_grid_resolution) {
        return Err(invalid("pack_grid_resolution must be in 32..=256"));
    }
    if !matches!(opts.pack_rotations, 1 | 4 | 8) {
        return Err(invalid("pack_rotations must be 1, 4, or 8"));
    }
    if opts.max_cg_iterations == 0 || opts.max_cg_iterations > 200_000 {
        return Err(invalid("max_cg_iterations must be in 1..=200000"));
    }
    if !opts.cg_tolerance.is_finite() || opts.cg_tolerance <= 0.0 || opts.cg_tolerance >= 1.0 {
        return Err(invalid("cg_tolerance must be finite in (0, 1)"));
    }
    Ok(())
}

/// Deterministically marks `edge.seam = true` on every manifold interior edge whose
/// incident faces have dihedral angle strictly greater than `dihedral_deg` or differ
/// in material slot. Returns the number of edges marked as seam.
pub fn mark_auto_seams(mesh: &mut PolyMesh, dihedral_deg: f32) -> Result<usize, ModelError> {
    if !dihedral_deg.is_finite() || !(1.0..=179.0).contains(&dihedral_deg) {
        return Err(invalid(
            "mark_auto_seams dihedral_deg must be finite in 1.0..=179.0",
        ));
    }
    let cos_thresh = f64::from(dihedral_deg).to_radians().cos();
    let mut face_normals: BTreeMap<FaceId, ([f64; 3], u32)> = BTreeMap::new();
    let mut edge_faces: BTreeMap<[VertexId; 2], Vec<FaceId>> = BTreeMap::new();

    for (&fid, f) in &mesh.faces {
        let tris = face_triangles(mesh, f)?;
        let mut n_sum = [0.0_f64; 3];
        for t in tris {
            let p = t.map(|i| mesh.vertices[&f.vertices[i]]);
            let c = cross(sub(p[1], p[0]), sub(p[2], p[0]));
            n_sum[0] += c[0];
            n_sum[1] += c[1];
            n_sum[2] += c[2];
        }
        let n = unit(n_sum)?;
        face_normals.insert(fid, (n, f.material));
        for_each_boundary_corner_pair(f, |i, j| {
            edge_faces
                .entry(key([f.vertices[i], f.vertices[j]]))
                .or_default()
                .push(fid);
        })?;
    }

    let mut seam_keys: BTreeSet<[VertexId; 2]> = BTreeSet::new();
    for (ek, owners) in edge_faces {
        if owners.len() == 2 {
            let (na, ma) = face_normals[&owners[0]];
            let (nb, mb) = face_normals[&owners[1]];
            if ma != mb || dot(na, nb) < cos_thresh {
                seam_keys.insert(ek);
            }
        }
    }

    let mut marked = 0usize;
    for edge in mesh.edges.values_mut() {
        if seam_keys.contains(&key(edge.vertices)) {
            if !edge.seam {
                edge.seam = true;
            }
            marked += 1;
        }
    }
    Ok(marked)
}

/// Convenience wrapper running [`unwrap_lscm_and_pack`] across all faces in `mesh`.
pub fn unwrap_lscm_and_pack_all(
    mesh: &mut PolyMesh,
    options: &LscmUnwrapOptions,
) -> Result<LscmUnwrapReport, ModelError> {
    let faces: Vec<FaceId> = mesh.faces.keys().copied().collect();
    unwrap_lscm_and_pack(mesh, &faces, options)
}

#[derive(Clone)]
struct FaceInfo {
    fid: FaceId,
    material: u32,
    normal: [f64; 3],
    area: f64,
    centroid: [f64; 3],
    tris: Vec<[usize; 3]>,
    boundary_pairs: Vec<(usize, usize)>,
}

/// Extracted local UV chart ready for topological disk verification and LSCM solving.
#[derive(Clone)]
struct LocalChart {
    /// Indices into the sorted face slice.
    faces: Vec<usize>,
    /// Seam cuts local to this chart (undirected vertex pairs `[v_lo, v_hi]`).
    extra_seams: BTreeSet<[VertexId; 2]>,
}

/// Indexed corner-welded chart representation where each `node` is a continuous UV vertex.
struct IndexedChart {
    /// Ordered list of `(face_local_idx, corner_idx)`.
    corners: Vec<(usize, usize)>,
    /// Node ID (`0..positions.len()`) for each corner in `corners`.
    corner_nodes: Vec<usize>,
    /// 3D world position for each UV node.
    positions: Vec<[f64; 3]>,
    /// Original `VertexId` for each UV node.
    vertex_ids: Vec<VertexId>,
    /// Triangulated chart triangles indexing `0..positions.len()`.
    triangles: Vec<[usize; 3]>,
    /// Total 3D surface area of the chart.
    world_area: f64,
    /// Number of unique undirected chart edges (in node space).
    edge_count: usize,
    /// Directed boundary half-edges `(node_a, node_b)`.
    boundary_half_edges: Vec<(usize, usize)>,
    /// Number of disjoint boundary loops (and whether every boundary node has degree 2).
    boundary_loops: Vec<Vec<usize>>,
    /// True if any boundary vertex has out-degree != 1 or in-degree != 1 (pinch/bowtie).
    has_pinch_vertex: bool,
}

fn uf_find(parent: &mut [usize], mut x: usize) -> usize {
    while parent[x] != x {
        parent[x] = parent[parent[x]];
        x = parent[x];
    }
    x
}

fn uf_union(parent: &mut [usize], a: usize, b: usize) {
    let ra = uf_find(parent, a);
    let rb = uf_find(parent, b);
    if ra != rb {
        if ra < rb {
            parent[rb] = ra;
        } else {
            parent[ra] = rb;
        }
    }
}

type EdgeOwner = (usize, usize, usize, VertexId, VertexId);
type PackScore = (usize, usize, usize, usize);
type BestPackChoice = (usize, usize, usize, PackScore, BitGrid);
type EdgeUvOwner = (FaceId, [[f32; 2]; 2]);

/// Builds the corner-welded node graph for a connected chart, respecting `cut_seams`.
fn build_indexed_chart(
    mesh: &PolyMesh,
    face_infos: &[FaceInfo],
    chart: &LocalChart,
    global_seams: &BTreeSet<[VertexId; 2]>,
) -> IndexedChart {
    let mut corners = Vec::new();
    let mut face_corner_offset = Vec::with_capacity(chart.faces.len());
    // Map undirected 3D edge -> list of (local_face_pos, corner_a, corner_b, va, vb)
    let mut edge_owners: BTreeMap<[VertexId; 2], Vec<EdgeOwner>> = BTreeMap::new();

    for (lf_idx, &f_idx) in chart.faces.iter().enumerate() {
        let info = &face_infos[f_idx];
        let f = &mesh.faces[&info.fid];
        let base = corners.len();
        face_corner_offset.push(base);
        for c in 0..f.vertices.len() {
            corners.push((lf_idx, c));
        }
        for &(ci, cj) in &info.boundary_pairs {
            let va = f.vertices[ci];
            let vb = f.vertices[cj];
            edge_owners
                .entry(key([va, vb]))
                .or_default()
                .push((lf_idx, ci, cj, va, vb));
        }
    }

    let mut parent: Vec<usize> = (0..corners.len()).collect();
    for (ek, owners) in &edge_owners {
        if owners.len() != 2 || global_seams.contains(ek) || chart.extra_seams.contains(ek) {
            continue;
        }
        let (fa, ia, ja, va0, vb0) = owners[0];
        let (fb, ib, jb, va1, vb1) = owners[1];
        // Require opposite orientation across shared interior edge.
        if va0 == vb1 && vb0 == va1 {
            let ca0 = face_corner_offset[fa] + ia;
            let ca1 = face_corner_offset[fa] + ja;
            let cb0 = face_corner_offset[fb] + jb;
            let cb1 = face_corner_offset[fb] + ib;
            uf_union(&mut parent, ca0, cb0);
            uf_union(&mut parent, ca1, cb1);
        }
    }

    let mut root_to_node: BTreeMap<usize, usize> = BTreeMap::new();
    let mut corner_nodes = Vec::with_capacity(corners.len());
    let mut positions = Vec::new();
    let mut vertex_ids = Vec::new();
    for (c_idx, &(lf_idx, c)) in corners.iter().enumerate() {
        let root = uf_find(&mut parent, c_idx);
        let node = *root_to_node.entry(root).or_insert_with(|| {
            let id = positions.len();
            let f = &mesh.faces[&face_infos[chart.faces[lf_idx]].fid];
            let vid = f.vertices[c];
            positions.push(mesh.vertices[&vid].map(f64::from));
            vertex_ids.push(vid);
            id
        });
        corner_nodes.push(node);
    }

    let mut triangles = Vec::new();
    let mut world_area = 0.0_f64;
    let mut directed_edges: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    let mut undirected_edges: BTreeSet<(usize, usize)> = BTreeSet::new();

    for (lf_idx, &f_idx) in chart.faces.iter().enumerate() {
        let info = &face_infos[f_idx];
        let base = face_corner_offset[lf_idx];
        world_area += info.area;
        for &t in &info.tris {
            let tri = [
                corner_nodes[base + t[0]],
                corner_nodes[base + t[1]],
                corner_nodes[base + t[2]],
            ];
            triangles.push(tri);
            for k in 0..3 {
                let a = tri[k];
                let b = tri[(k + 1) % 3];
                *directed_edges.entry((a, b)).or_insert(0) += 1;
                undirected_edges.insert(if a < b { (a, b) } else { (b, a) });
            }
        }
    }

    let mut boundary_half_edges = Vec::new();
    let mut out_map: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    let mut in_deg: BTreeMap<usize, usize> = BTreeMap::new();
    for (&(a, b), &count) in &directed_edges {
        let opp = directed_edges.get(&(b, a)).copied().unwrap_or(0);
        if count == 1 && opp == 0 {
            boundary_half_edges.push((a, b));
            out_map.entry(a).or_default().push(b);
            *in_deg.entry(b).or_insert(0) += 1;
        }
    }

    let mut has_pinch_vertex = false;
    for (&node, outs) in &out_map {
        let ins = in_deg.get(&node).copied().unwrap_or(0);
        if outs.len() != 1 || ins != 1 {
            has_pinch_vertex = true;
            break;
        }
    }

    let mut boundary_loops = Vec::new();
    if !has_pinch_vertex && !boundary_half_edges.is_empty() {
        let mut visited: BTreeSet<usize> = BTreeSet::new();
        for &(start, _) in &boundary_half_edges {
            if !visited.insert(start) {
                continue;
            }
            let mut loop_nodes = vec![start];
            let mut cur = out_map[&start][0];
            while cur != start && visited.insert(cur) {
                loop_nodes.push(cur);
                if let Some(nexts) = out_map.get(&cur)
                    && let Some(&next) = nexts.first()
                {
                    cur = next;
                } else {
                    break;
                }
            }
            boundary_loops.push(loop_nodes);
        }
    }

    IndexedChart {
        corners,
        corner_nodes,
        positions,
        vertex_ids,
        triangles,
        world_area,
        edge_count: undirected_edges.len(),
        boundary_half_edges,
        boundary_loops,
        has_pinch_vertex,
    }
}

/// Checks if an indexed chart is a single clean topological disk ($\chi = 1$, $B = 1$, no pinches).
fn is_topological_disk(ic: &IndexedChart) -> bool {
    if ic.has_pinch_vertex || ic.boundary_loops.len() != 1 || ic.positions.len() < 3 {
        return false;
    }
    let chi = ic.positions.len() as isize - ic.edge_count as isize + ic.triangles.len() as isize;
    chi == 1
}

/// Splits a connected face list into connected sub-components under `seams`.
fn split_connected_face_components(
    mesh: &PolyMesh,
    face_infos: &[FaceInfo],
    faces: &[usize],
    global_seams: &BTreeSet<[VertexId; 2]>,
    extra_seams: &BTreeSet<[VertexId; 2]>,
) -> Vec<Vec<usize>> {
    if faces.len() <= 1 {
        return if faces.is_empty() {
            Vec::new()
        } else {
            vec![faces.to_vec()]
        };
    }
    let mut edge_owners: BTreeMap<[VertexId; 2], Vec<(usize, VertexId, VertexId)>> =
        BTreeMap::new();
    for (pos, &f_idx) in faces.iter().enumerate() {
        let info = &face_infos[f_idx];
        let f = &mesh.faces[&info.fid];
        for &(ci, cj) in &info.boundary_pairs {
            let va = f.vertices[ci];
            let vb = f.vertices[cj];
            edge_owners
                .entry(key([va, vb]))
                .or_default()
                .push((pos, va, vb));
        }
    }

    let mut adj = vec![Vec::<usize>::new(); faces.len()];
    for (ek, owners) in &edge_owners {
        if owners.len() == 2 && !global_seams.contains(ek) && !extra_seams.contains(ek) {
            let (a, va0, vb0) = owners[0];
            let (b, va1, vb1) = owners[1];
            if a != b && va0 == vb1 && vb0 == va1 {
                adj[a].push(b);
                adj[b].push(a);
            }
        }
    }
    for nbs in &mut adj {
        nbs.sort_unstable();
        nbs.dedup();
    }

    let mut visited = vec![false; faces.len()];
    let mut components = Vec::new();
    for start in 0..faces.len() {
        if visited[start] {
            continue;
        }
        visited[start] = true;
        let mut comp = Vec::new();
        let mut stack = vec![start];
        while let Some(cur) = stack.pop() {
            comp.push(faces[cur]);
            for &nb in &adj[cur] {
                if !visited[nb] {
                    visited[nb] = true;
                    stack.push(nb);
                }
            }
        }
        comp.sort_unstable();
        components.push(comp);
    }
    components
}

/// Deterministic balanced 2-way connected partition of `chart.faces` along the longest AABB axis.
fn bisect_chart_connected(
    mesh: &PolyMesh,
    face_infos: &[FaceInfo],
    chart: &LocalChart,
    global_seams: &BTreeSet<[VertexId; 2]>,
) -> Vec<LocalChart> {
    if chart.faces.len() <= 1 {
        return vec![chart.clone()];
    }

    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for &f_idx in &chart.faces {
        let c = face_infos[f_idx].centroid;
        for k in 0..3 {
            lo[k] = lo[k].min(c[k]);
            hi[k] = hi[k].max(c[k]);
        }
    }
    let span = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
    let max_span = span[0].max(span[1]).max(span[2]);
    // Among near-longest axes (within 5% of max_span), pick the axis whose midplane
    // minimizes max vertex degree near the cut (e.g. cuts UV spheres cleanly at the equator
    // rather than slicing through high-valence poles).
    let mut vert_deg: BTreeMap<VertexId, usize> = BTreeMap::new();
    for &f_idx in &chart.faces {
        for &vid in &mesh.faces[&face_infos[f_idx].fid].vertices {
            *vert_deg.entry(vid).or_insert(0) += 1;
        }
    }
    let mut best_axis = 0usize;
    let mut best_axis_key = (usize::MAX, 0.0_f64);
    for ax in 0..3 {
        if span[ax] < max_span * 0.95 {
            continue;
        }
        let mid_coord = 0.5 * (lo[ax] + hi[ax]);
        let band = (span[ax] * 0.1).max(1e-6);
        let mut max_cut_deg = 0usize;
        for (&vid, &deg) in &vert_deg {
            if (f64::from(mesh.vertices[&vid][ax]) - mid_coord).abs() <= band {
                max_cut_deg = max_cut_deg.max(deg);
            }
        }
        let key_val = (max_cut_deg, -span[ax]);
        if key_val.0 < best_axis_key.0
            || (key_val.0 == best_axis_key.0 && key_val.1 < best_axis_key.1)
        {
            best_axis = ax;
            best_axis_key = key_val;
        }
    }
    let axis = best_axis;

    let mut ordered = chart.faces.clone();
    ordered.sort_by(|&a, &b| {
        face_infos[a].centroid[axis]
            .total_cmp(&face_infos[b].centroid[axis])
            .then_with(|| a.cmp(&b))
    });
    let mid = ordered.len() / 2;
    let left_raw = &ordered[..mid];
    let right_raw = &ordered[mid..];

    let mut result = Vec::new();
    for half in [left_raw, right_raw] {
        let comps = split_connected_face_components(
            mesh,
            face_infos,
            half,
            global_seams,
            &chart.extra_seams,
        );
        for comp in comps {
            result.push(LocalChart {
                faces: comp,
                extra_seams: chart.extra_seams.clone(),
            });
        }
    }
    if result.len() <= 1 && chart.faces.len() >= 2 {
        // Guaranteed strict split fallback
        let (a, b) = chart.faces.split_at(chart.faces.len() / 2);
        return vec![
            LocalChart {
                faces: a.to_vec(),
                extra_seams: chart.extra_seams.clone(),
            },
            LocalChart {
                faces: b.to_vec(),
                extra_seams: chart.extra_seams.clone(),
            },
        ];
    }
    result
}

/// Deterministic Dijkstra shortest edge path between two sets of vertices on a chart's 3D edge graph.
fn shortest_edge_path_between_sets(
    mesh: &PolyMesh,
    face_infos: &[FaceInfo],
    faces: &[usize],
    sources: &BTreeSet<VertexId>,
    targets: &BTreeSet<VertexId>,
    blocked_edges: &BTreeSet<[VertexId; 2]>,
) -> Option<Vec<[VertexId; 2]>> {
    // Build vertex adjacency restricted to chart interior edges not in blocked_edges.
    let mut adj: BTreeMap<VertexId, Vec<(VertexId, f64)>> = BTreeMap::new();
    for &f_idx in faces {
        let info = &face_infos[f_idx];
        let f = &mesh.faces[&info.fid];
        for &(ci, cj) in &info.boundary_pairs {
            let va = f.vertices[ci];
            let vb = f.vertices[cj];
            let ek = key([va, vb]);
            if blocked_edges.contains(&ek) {
                continue;
            }
            let d = sub(mesh.vertices[&vb], mesh.vertices[&va]);
            let w = dot(d, d).sqrt().max(1e-9);
            adj.entry(va).or_default().push((vb, w));
            adj.entry(vb).or_default().push((va, w));
        }
    }
    for nbs in adj.values_mut() {
        nbs.sort_by_key(|&(v, _)| v);
        nbs.dedup_by_key(|x| x.0);
    }

    #[derive(Clone, Copy, PartialEq)]
    struct State {
        dist: f64,
        v: VertexId,
    }
    impl Eq for State {}
    impl Ord for State {
        fn cmp(&self, other: &Self) -> std::cmp::Ordering {
            other
                .dist
                .total_cmp(&self.dist)
                .then_with(|| other.v.cmp(&self.v))
        }
    }
    impl PartialOrd for State {
        fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
            Some(self.cmp(other))
        }
    }

    let mut dist: BTreeMap<VertexId, f64> = BTreeMap::new();
    let mut prev: BTreeMap<VertexId, VertexId> = BTreeMap::new();
    let mut heap = BinaryHeap::new();
    for &s in sources {
        dist.insert(s, 0.0);
        heap.push(State { dist: 0.0, v: s });
    }

    let mut reached = None;
    while let Some(State { dist: d, v }) = heap.pop() {
        if d > dist.get(&v).copied().unwrap_or(f64::INFINITY) {
            continue;
        }
        if targets.contains(&v) {
            reached = Some(v);
            break;
        }
        if let Some(nbs) = adj.get(&v) {
            for &(nb, w) in nbs {
                let nd = d + w;
                if nd < dist.get(&nb).copied().unwrap_or(f64::INFINITY) {
                    dist.insert(nb, nd);
                    prev.insert(nb, v);
                    heap.push(State { dist: nd, v: nb });
                }
            }
        }
    }

    let mut cur = reached?;
    let mut path_edges = Vec::new();
    while let Some(&p) = prev.get(&cur) {
        path_edges.push(key([p, cur]));
        cur = p;
    }
    if path_edges.is_empty() {
        None
    } else {
        Some(path_edges)
    }
}

/// Computes a dual-spanning-tree cut graph on `chart.faces` to cut handles (genus > 0)
/// into a single topological disk.
fn cut_handles_via_dual_tree(
    mesh: &PolyMesh,
    face_infos: &[FaceInfo],
    chart: &LocalChart,
    global_seams: &BTreeSet<[VertexId; 2]>,
) -> BTreeSet<[VertexId; 2]> {
    let n_faces = chart.faces.len();
    let mut edge_owners: BTreeMap<[VertexId; 2], Vec<(usize, VertexId, VertexId)>> =
        BTreeMap::new();
    for (pos, &f_idx) in chart.faces.iter().enumerate() {
        let info = &face_infos[f_idx];
        let f = &mesh.faces[&info.fid];
        for &(ci, cj) in &info.boundary_pairs {
            let va = f.vertices[ci];
            let vb = f.vertices[cj];
            edge_owners
                .entry(key([va, vb]))
                .or_default()
                .push((pos, va, vb));
        }
    }

    let mut face_adj: Vec<Vec<(usize, [VertexId; 2])>> = vec![Vec::new(); n_faces];
    let mut interior_edges: BTreeSet<[VertexId; 2]> = BTreeSet::new();
    let mut boundary_verts: BTreeSet<VertexId> = BTreeSet::new();
    for (ek, owners) in &edge_owners {
        if owners.len() == 2 && !global_seams.contains(ek) && !chart.extra_seams.contains(ek) {
            let (a, va0, vb0) = owners[0];
            let (b, va1, vb1) = owners[1];
            if a != b && va0 == vb1 && vb0 == va1 {
                face_adj[a].push((b, *ek));
                face_adj[b].push((a, *ek));
                interior_edges.insert(*ek);
                continue;
            }
        }
        boundary_verts.insert(ek[0]);
        boundary_verts.insert(ek[1]);
    }
    for nbs in &mut face_adj {
        nbs.sort_by_key(|&(nb, _)| nb);
    }

    // Dual BFS spanning tree over faces.
    let mut visited = vec![false; n_faces];
    let mut tree_edges: BTreeSet<[VertexId; 2]> = BTreeSet::new();
    let mut queue = VecDeque::new();
    visited[0] = true;
    queue.push_back(0usize);
    while let Some(cur) = queue.pop_front() {
        for &(nb, ek) in &face_adj[cur] {
            if !visited[nb] {
                visited[nb] = true;
                tree_edges.insert(ek);
                queue.push_back(nb);
            }
        }
    }

    // Complementary cut graph = interior edges not in dual spanning tree.
    let mut cut_edges: BTreeSet<[VertexId; 2]> =
        interior_edges.difference(&tree_edges).copied().collect();

    // Iteratively prune degree-1 leaves of the cut graph that are not anchored on the boundary.
    loop {
        let mut deg: BTreeMap<VertexId, usize> = BTreeMap::new();
        for &ek in &cut_edges {
            *deg.entry(ek[0]).or_insert(0) += 1;
            *deg.entry(ek[1]).or_insert(0) += 1;
        }
        let before = cut_edges.len();
        cut_edges.retain(|ek| {
            let leaf0 =
                deg.get(&ek[0]).copied().unwrap_or(0) <= 1 && !boundary_verts.contains(&ek[0]);
            let leaf1 =
                deg.get(&ek[1]).copied().unwrap_or(0) <= 1 && !boundary_verts.contains(&ek[1]);
            !leaf0 && !leaf1
        });
        if cut_edges.len() == before {
            break;
        }
    }
    cut_edges
}

/// Converts an arbitrary connected chart into one or more clean topological disk charts.
fn make_topological_disks(
    mesh: &PolyMesh,
    face_infos: &[FaceInfo],
    initial: LocalChart,
    global_seams: &BTreeSet<[VertexId; 2]>,
) -> Vec<LocalChart> {
    let mut work = VecDeque::new();
    work.push_back((initial, 0usize));
    let mut disks = Vec::new();

    while let Some((mut chart, depth)) = work.pop_front() {
        if chart.faces.is_empty() {
            continue;
        }
        if chart.faces.len() == 1 {
            disks.push(chart);
            continue;
        }
        let ic = build_indexed_chart(mesh, face_infos, &chart, global_seams);
        if is_topological_disk(&ic) {
            disks.push(chart);
            continue;
        }
        if depth >= 16 {
            for part in bisect_chart_connected(mesh, face_infos, &chart, global_seams) {
                disks.push(part);
            }
            continue;
        }

        let chi =
            ic.positions.len() as isize - ic.edge_count as isize + ic.triangles.len() as isize;

        // Case 1: Closed genus-0 surface (sphere, closed blob, box without seams):
        // bisect cleanly into 2 low-distortion hemispherical disks.
        if ic.boundary_half_edges.is_empty() && chi == 2 {
            for part in bisect_chart_connected(mesh, face_infos, &chart, global_seams) {
                work.push_back((part, depth + 1));
            }
            continue;
        }

        // Case 2: Multiple disjoint boundary loops (e.g. open cylinder or holed sheet):
        // connect boundary loop 0 to the nearest other boundary loop by shortest interior seam path.
        if !ic.has_pinch_vertex && ic.boundary_loops.len() >= 2 {
            let sources: BTreeSet<VertexId> = ic.boundary_loops[0]
                .iter()
                .map(|&n| ic.vertex_ids[n])
                .collect();
            let mut targets = BTreeSet::new();
            for loop_nodes in &ic.boundary_loops[1..] {
                for &n in loop_nodes {
                    targets.insert(ic.vertex_ids[n]);
                }
            }
            let mut blocked = global_seams.clone();
            blocked.extend(chart.extra_seams.iter().copied());
            if let Some(path) = shortest_edge_path_between_sets(
                mesh,
                face_infos,
                &chart.faces,
                &sources,
                &targets,
                &blocked,
            ) {
                for ek in path {
                    chart.extra_seams.insert(ek);
                }
                let comps = split_connected_face_components(
                    mesh,
                    face_infos,
                    &chart.faces,
                    global_seams,
                    &chart.extra_seams,
                );
                for comp in comps {
                    work.push_back((
                        LocalChart {
                            faces: comp,
                            extra_seams: chart.extra_seams.clone(),
                        },
                        depth + 1,
                    ));
                }
                continue;
            }
        }

        // Case 3: Higher-genus surface (torus chi == 0, multi-handle chi < 0):
        // cut handles via dual spanning-tree homology cut graph.
        if chi <= 0 {
            let cuts = cut_handles_via_dual_tree(mesh, face_infos, &chart, global_seams);
            if !cuts.is_empty() {
                chart.extra_seams.extend(cuts);
                let comps = split_connected_face_components(
                    mesh,
                    face_infos,
                    &chart.faces,
                    global_seams,
                    &chart.extra_seams,
                );
                for comp in comps {
                    work.push_back((
                        LocalChart {
                            faces: comp,
                            extra_seams: chart.extra_seams.clone(),
                        },
                        depth + 1,
                    ));
                }
                continue;
            }
        }

        // Fallback (e.g. pinch vertex or unusual non-disk configuration): bisect cleanly.
        for part in bisect_chart_connected(mesh, face_infos, &chart, global_seams) {
            work.push_back((part, depth + 1));
        }
    }
    disks
}

/// Deterministic farthest-pair selection on the boundary loop of a topological disk.
fn select_lscm_pins(ic: &IndexedChart) -> Option<(usize, usize, f64)> {
    let boundary: Vec<usize> = if let Some(loop_nodes) = ic.boundary_loops.first()
        && loop_nodes.len() >= 2
    {
        loop_nodes.clone()
    } else {
        let mut set = BTreeSet::new();
        for &(a, b) in &ic.boundary_half_edges {
            set.insert(a);
            set.insert(b);
        }
        set.into_iter().collect()
    };

    if boundary.len() < 2 {
        return None;
    }

    let dist_sq = |a: usize, b: usize| -> f64 {
        let pa = ic.positions[a];
        let pb = ic.positions[b];
        let dx = pb[0] - pa[0];
        let dy = pb[1] - pa[1];
        let dz = pb[2] - pa[2];
        dx * dx + dy * dy + dz * dz
    };

    // Exact diameter search for small boundaries; deterministic 2-sweep + midpoint for large ones.
    let (pin_a, pin_b, best_d2) = if boundary.len() <= 256 {
        let mut best = (boundary[0], boundary[1], -1.0_f64);
        for (i, &a) in boundary.iter().enumerate() {
            for &b in &boundary[i + 1..] {
                let d2 = dist_sq(a, b);
                if d2 > best.2 {
                    best = (a, b, d2);
                }
            }
        }
        best
    } else {
        let seed = boundary[0];
        let far_a = boundary
            .iter()
            .copied()
            .max_by(|&x, &y| {
                dist_sq(seed, x)
                    .total_cmp(&dist_sq(seed, y))
                    .then(y.cmp(&x))
            })
            .unwrap_or(seed);
        let far_b = boundary
            .iter()
            .copied()
            .max_by(|&x, &y| {
                dist_sq(far_a, x)
                    .total_cmp(&dist_sq(far_a, y))
                    .then(y.cmp(&x))
            })
            .unwrap_or(boundary[boundary.len() / 2]);
        (far_a, far_b, dist_sq(far_a, far_b))
    };

    if pin_a == pin_b || !best_d2.is_finite() || best_d2 <= 1e-24 {
        return None;
    }
    Some((pin_a, pin_b, best_d2.sqrt()))
}

/// Deterministic Compressed Sparse Row (CSR) symmetric matrix for normal equations `A^T A`.
struct CsrMatrix {
    n: usize,
    row_ptr: Vec<usize>,
    col_idx: Vec<usize>,
    values: Vec<f64>,
    diag: Vec<f64>,
}

impl CsrMatrix {
    fn from_row_entries(n: usize, rows: Vec<Vec<(usize, f64)>>) -> Self {
        let mut row_ptr = Vec::with_capacity(n + 1);
        let mut col_idx = Vec::new();
        let mut values = Vec::new();
        let mut diag = vec![0.0_f64; n];
        row_ptr.push(0);

        for (r, mut entries) in rows.into_iter().enumerate() {
            entries.sort_unstable_by_key(|&(c, _)| c);
            let mut i = 0;
            while i < entries.len() {
                let c = entries[i].0;
                let mut sum = entries[i].1;
                i += 1;
                while i < entries.len() && entries[i].0 == c {
                    sum += entries[i].1;
                    i += 1;
                }
                if sum != 0.0 {
                    if c == r {
                        diag[r] = sum;
                    }
                    col_idx.push(c);
                    values.push(sum);
                }
            }
            row_ptr.push(col_idx.len());
        }

        Self {
            n,
            row_ptr,
            col_idx,
            values,
            diag,
        }
    }

    fn mul_vec(&self, x: &[f64], out: &mut [f64]) {
        for (r, dst) in out.iter_mut().enumerate().take(self.n) {
            let start = self.row_ptr[r];
            let end = self.row_ptr[r + 1];
            let mut acc = 0.0_f64;
            for k in start..end {
                acc += self.values[k] * x[self.col_idx[k]];
            }
            *dst = acc;
        }
    }
}

/// Solves `M x = b` via deterministic Jacobi-preconditioned Conjugate Gradient (PCG).
/// Returns `(converged, iterations_used)`.
fn solve_pcg(m: &CsrMatrix, b: &[f64], x: &mut [f64], max_iters: usize, tol: f64) -> (bool, usize) {
    let n = m.n;
    if n == 0 {
        return (true, 0);
    }

    let inv_diag: Vec<f64> = m
        .diag
        .iter()
        .map(|&d| {
            if d.is_finite() && d > 1e-18 {
                1.0 / d
            } else {
                1.0
            }
        })
        .collect();

    let mut r = vec![0.0_f64; n];
    let mut ax = vec![0.0_f64; n];
    m.mul_vec(x, &mut ax);
    for i in 0..n {
        r[i] = b[i] - ax[i];
    }

    let b_norm = b.iter().map(|v| v * v).sum::<f64>().sqrt().max(1.0);
    let r_norm0 = r.iter().map(|v| v * v).sum::<f64>().sqrt();
    if r_norm0 <= tol * b_norm {
        return (true, 0);
    }

    let mut z = vec![0.0_f64; n];
    for i in 0..n {
        z[i] = inv_diag[i] * r[i];
    }
    let mut p = z.clone();
    let mut rz: f64 = r.iter().zip(&z).map(|(a, b)| a * b).sum();
    let mut ap = vec![0.0_f64; n];

    let mut iters = 0usize;
    let limit = max_iters.max(1);
    while iters < limit {
        iters += 1;
        m.mul_vec(&p, &mut ap);
        let pap: f64 = p.iter().zip(&ap).map(|(a, b)| a * b).sum();
        if !pap.is_finite() || pap <= 1e-30 {
            break;
        }
        let alpha = rz / pap;
        if !alpha.is_finite() {
            break;
        }
        let mut r_sq = 0.0_f64;
        for i in 0..n {
            x[i] += alpha * p[i];
            r[i] -= alpha * ap[i];
            r_sq += r[i] * r[i];
        }
        if r_sq.sqrt() <= tol * b_norm {
            return (true, iters);
        }
        let mut rz_new = 0.0_f64;
        for i in 0..n {
            z[i] = inv_diag[i] * r[i];
            rz_new += r[i] * z[i];
        }
        if !rz_new.is_finite() || rz.abs() <= 1e-30 {
            break;
        }
        let beta = rz_new / rz;
        for i in 0..n {
            p[i] = z[i] + beta * p[i];
        }
        rz = rz_new;
    }

    let final_r = r.iter().map(|v| v * v).sum::<f64>().sqrt();
    (final_r <= 1e-2 * b_norm, iters)
}

/// Computes an orthogonal-plane warm-start initial guess aligned to pins `pin_a -> (0,0)`, `pin_b -> (d,0)`.
fn warm_start_uv(ic: &IndexedChart, pin_a: usize, pin_b: usize) -> Vec<[f64; 2]> {
    let pa = ic.positions[pin_a];
    let pb = ic.positions[pin_b];
    let u_vec = [pb[0] - pa[0], pb[1] - pa[1], pb[2] - pa[2]];
    let u_len = dot(u_vec, u_vec).sqrt();
    let u_axis = if u_len > 1e-12 {
        [u_vec[0] / u_len, u_vec[1] / u_len, u_vec[2] / u_len]
    } else {
        [1.0, 0.0, 0.0]
    };

    // Area-weighted average normal of the chart.
    let mut n_sum = [0.0_f64; 3];
    for &t in &ic.triangles {
        let p0 = ic.positions[t[0]];
        let p1 = ic.positions[t[1]];
        let p2 = ic.positions[t[2]];
        let e1 = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
        let e2 = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
        let c = cross(e1, e2);
        n_sum[0] += c[0];
        n_sum[1] += c[1];
        n_sum[2] += c[2];
    }
    let n_axis = unit(n_sum).unwrap_or_else(|_| {
        if u_axis[2].abs() < 0.9 {
            [0.0, 0.0, 1.0]
        } else {
            [0.0, 1.0, 0.0]
        }
    });
    let v_raw = cross(n_axis, u_axis);
    let v_axis = unit(v_raw).unwrap_or_else(|_| {
        let fallback = if u_axis[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        unit(cross(fallback, u_axis)).unwrap_or([0.0, 1.0, 0.0])
    });

    ic.positions
        .iter()
        .map(|p| {
            let d = [p[0] - pa[0], p[1] - pa[1], p[2] - pa[2]];
            [dot(d, u_axis), dot(d, v_axis)]
        })
        .collect()
}

/// Solves LSCM on a topological disk chart using sparse CSR normal equations + Jacobi-PCG.
/// Returns `Ok((uv_per_node, cg_iterations))`.
fn solve_chart_lscm_sparse(
    ic: &IndexedChart,
    max_cg_iterations: usize,
    cg_tolerance: f64,
) -> Option<(Vec<[f64; 2]>, usize)> {
    let n_nodes = ic.positions.len();
    if n_nodes < 3 || ic.triangles.is_empty() {
        return None;
    }

    let (pin_a, pin_b, chord_len) = select_lscm_pins(ic)?;
    let pin_a_uv = [0.0_f64, 0.0_f64];
    let pin_b_uv = [chord_len, 0.0_f64];

    // Map each node to free index `0..n_free` or `usize::MAX` if pinned.
    let mut node_to_free = vec![usize::MAX; n_nodes];
    let mut free_nodes = Vec::with_capacity(n_nodes.saturating_sub(2));
    for (node, slot) in node_to_free.iter_mut().enumerate() {
        if node != pin_a && node != pin_b {
            *slot = free_nodes.len();
            free_nodes.push(node);
        }
    }

    let n_free_vars = free_nodes.len() * 2;
    let mut uv = warm_start_uv(ic, pin_a, pin_b);
    uv[pin_a] = pin_a_uv;
    uv[pin_b] = pin_b_uv;

    if n_free_vars == 0 {
        return Some((uv, 0));
    }

    // Assemble sparse M = A_f^T A_f and rhs = -A_f^T A_p x_p directly per triangle.
    let mut row_entries: Vec<Vec<(usize, f64)>> = vec![Vec::new(); n_free_vars];
    let mut rhs = vec![0.0_f64; n_free_vars];

    let pin_val = |node: usize, comp: usize| -> f64 {
        if node == pin_a {
            pin_a_uv[comp]
        } else {
            pin_b_uv[comp]
        }
    };

    for &tri in &ic.triangles {
        let p0 = ic.positions[tri[0]];
        let p1 = ic.positions[tri[1]];
        let p2 = ic.positions[tri[2]];
        let e1 = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
        let e2 = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
        let l1 = dot(e1, e1).sqrt();
        let cn = cross(e1, e2);
        let double_area = dot(cn, cn).sqrt();
        if !l1.is_finite() || !double_area.is_finite() || l1 <= 1e-12 || double_area <= 1e-18 {
            return None;
        }

        let x2 = dot(e1, e2) / l1;
        let y2 = double_area / l1;
        let w = double_area.sqrt().recip();

        // Orientation-preserving Cauchy-Riemann rows:
        // Row A: du/dx - dv/dy = sum_k (dy[k]*u_k - dx[k]*v_k)
        // Row B: du/dy + dv/dx = sum_k (dx[k]*u_k + dy[k]*v_k)
        let dy = [-y2 * w, y2 * w, 0.0];
        let dx = [(x2 - l1) * w, -x2 * w, l1 * w];

        let two_rows: [[(usize, usize, f64); 6]; 2] = [
            [
                (tri[0], 0, dy[0]),
                (tri[0], 1, -dx[0]),
                (tri[1], 0, dy[1]),
                (tri[1], 1, -dx[1]),
                (tri[2], 0, dy[2]),
                (tri[2], 1, -dx[2]),
            ],
            [
                (tri[0], 0, dx[0]),
                (tri[0], 1, dy[0]),
                (tri[1], 0, dx[1]),
                (tri[1], 1, dy[1]),
                (tri[2], 0, dx[2]),
                (tri[2], 1, dy[2]),
            ],
        ];

        for row in &two_rows {
            let mut fixed_sum = 0.0_f64;
            let mut free_terms = [(0usize, 0.0_f64); 6];
            let mut free_len = 0usize;
            for &(node, comp, coeff) in row {
                if coeff == 0.0 {
                    continue;
                }
                let fidx = node_to_free[node];
                if fidx == usize::MAX {
                    fixed_sum += coeff * pin_val(node, comp);
                } else {
                    free_terms[free_len] = (fidx * 2 + comp, coeff);
                    free_len += 1;
                }
            }
            for &(ri, wi) in free_terms.iter().take(free_len) {
                rhs[ri] -= wi * fixed_sum;
                for &(cj, wj) in free_terms.iter().take(free_len) {
                    row_entries[ri].push((cj, wi * wj));
                }
            }
        }
    }

    let csr = CsrMatrix::from_row_entries(n_free_vars, row_entries);
    let mut x = vec![0.0_f64; n_free_vars];
    for (fi, &node) in free_nodes.iter().enumerate() {
        x[fi * 2] = uv[node][0];
        x[fi * 2 + 1] = uv[node][1];
    }

    let iter_cap = max_cg_iterations.max((n_free_vars * 2).min(max_cg_iterations));
    let (converged, iters) = solve_pcg(&csr, &rhs, &mut x, iter_cap, cg_tolerance);
    if !converged || x.iter().any(|v| !v.is_finite()) {
        return None;
    }

    for (fi, &node) in free_nodes.iter().enumerate() {
        uv[node] = [x[fi * 2], x[fi * 2 + 1]];
    }
    Some((uv, iters))
}

/// Tutte-style convex circle-boundary sparse PCG harmonic embedding fallback.
/// Guaranteed non-folding and non-overlapping on any topological disk (Tutte 1963),
/// parameterized by cumulative 3D boundary arc length so hemispheres map smoothly
/// with low conformal distortion.
fn solve_chart_harmonic_circle_sparse(
    ic: &IndexedChart,
    max_cg_iterations: usize,
    cg_tolerance: f64,
) -> Option<(Vec<[f64; 2]>, usize)> {
    if !is_topological_disk(ic) || ic.boundary_loops.len() != 1 {
        return None;
    }
    let loop_nodes = &ic.boundary_loops[0];
    let b_len = loop_nodes.len();
    if b_len < 3 {
        return None;
    }

    // Parameterize boundary loop onto a circle by 3D arc length.
    let mut cum_len = Vec::with_capacity(b_len);
    let mut total_len = 0.0_f64;
    for i in 0..b_len {
        cum_len.push(total_len);
        let a = ic.positions[loop_nodes[i]];
        let b = ic.positions[loop_nodes[(i + 1) % b_len]];
        let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        total_len += dot(d, d).sqrt().max(1e-9);
    }
    if !total_len.is_finite() || total_len <= 1e-12 {
        return None;
    }
    let radius = total_len / std::f64::consts::TAU;

    let n_nodes = ic.positions.len();
    let mut uv = vec![[0.0_f64; 2]; n_nodes];
    let mut is_boundary = vec![false; n_nodes];
    for (i, &node) in loop_nodes.iter().enumerate() {
        let theta = (cum_len[i] / total_len) * std::f64::consts::TAU;
        uv[node] = [radius * theta.cos(), radius * theta.sin()];
        is_boundary[node] = true;
    }

    let mut node_to_free = vec![usize::MAX; n_nodes];
    let mut free_nodes = Vec::new();
    for (node, slot) in node_to_free.iter_mut().enumerate() {
        if !is_boundary[node] {
            *slot = free_nodes.len();
            free_nodes.push(node);
        }
    }
    let n_free = free_nodes.len();
    if n_free == 0 {
        return Some((uv, 0));
    }

    // Build symmetric positive-definite uniform graph Laplacian for interior vertices.
    let mut neighbors: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); n_nodes];
    for &t in &ic.triangles {
        for k in 0..3 {
            let a = t[k];
            let b = t[(k + 1) % 3];
            neighbors[a].insert(b);
            neighbors[b].insert(a);
        }
    }

    let mut row_entries: Vec<Vec<(usize, f64)>> = vec![Vec::new(); n_free];
    let mut rhs_u = vec![0.0_f64; n_free];
    let mut rhs_v = vec![0.0_f64; n_free];
    for (fi, &node) in free_nodes.iter().enumerate() {
        let deg = neighbors[node].len() as f64;
        if deg <= 0.0 {
            return None;
        }
        row_entries[fi].push((fi, deg));
        for &nb in &neighbors[node] {
            let nb_f = node_to_free[nb];
            if nb_f == usize::MAX {
                rhs_u[fi] += uv[nb][0];
                rhs_v[fi] += uv[nb][1];
            } else {
                row_entries[fi].push((nb_f, -1.0));
            }
        }
    }

    let csr = CsrMatrix::from_row_entries(n_free, row_entries);
    let mut xu = vec![0.0_f64; n_free];
    let mut xv = vec![0.0_f64; n_free];
    let (conv_u, iters_u) = solve_pcg(&csr, &rhs_u, &mut xu, max_cg_iterations, cg_tolerance);
    let (conv_v, iters_v) = solve_pcg(&csr, &rhs_v, &mut xv, max_cg_iterations, cg_tolerance);
    if !conv_u || !conv_v {
        return None;
    }
    for (fi, &node) in free_nodes.iter().enumerate() {
        uv[node] = [xu[fi], xv[fi]];
    }
    Some((uv, iters_u + iters_v))
}

/// Intrinsic orthonormal planar projection for a single face (fallback guaranteed 0 flips).
fn project_single_face_uv(ic: &IndexedChart) -> Option<Vec<[f64; 2]>> {
    if ic.positions.len() < 3 || ic.triangles.is_empty() {
        return None;
    }
    let p0 = ic.positions[ic.triangles[0][0]];
    let p1 = ic.positions[ic.triangles[0][1]];
    let p2 = ic.positions[ic.triangles[0][2]];
    let e1 = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
    let e2 = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
    let u = unit(e1).ok()?;
    let n = unit(cross(e1, e2)).ok()?;
    let v = unit(cross(n, u)).ok()?;
    Some(
        ic.positions
            .iter()
            .map(|p| {
                let d = [p[0] - p0[0], p[1] - p0[1], p[2] - p0[2]];
                [dot(d, u), dot(d, v)]
            })
            .collect(),
    )
}

/// Checks if a solved chart has 0 flipped triangles and 0 self-overlapping triangles.
fn validate_chart_uv(ic: &IndexedChart, uv: &[[f64; 2]]) -> Option<f64> {
    if uv.iter().any(|p| !p[0].is_finite() || !p[1].is_finite()) {
        return None;
    }
    let mut total_uv_area = 0.0_f64;
    let mut uv_tris = Vec::with_capacity(ic.triangles.len());
    for &t in &ic.triangles {
        let a = uv[t[0]];
        let b = uv[t[1]];
        let c = uv[t[2]];
        let signed = turn2d(a, b, c) * 0.5;
        if !signed.is_finite() || signed <= 1e-14 {
            return None;
        }
        total_uv_area += signed;
        uv_tris.push([a, b, c]);
    }
    if total_uv_area <= 1e-14 || !total_uv_area.is_finite() {
        return None;
    }
    if uv_tris.len() > 1 && count_uv_overlaps(&uv_tris) > 0 {
        return None;
    }
    Some(total_uv_area)
}

/// Solved UV chart normalized to 1:1 world-space area before atlas packing.
struct SolvedChart {
    faces: Vec<usize>,
    corners: Vec<(usize, usize)>,
    corner_nodes: Vec<usize>,
    uv: Vec<[f64; 2]>,
    triangles: Vec<[usize; 3]>,
    world_area: f64,
    first_face: FaceId,
}

/// Solves a disk chart with LSCM; if folded or self-overlapping, recursively bisects until clean.
fn solve_disk_or_split(
    mesh: &PolyMesh,
    face_infos: &[FaceInfo],
    disk: LocalChart,
    global_seams: &BTreeSet<[VertexId; 2]>,
    options: &LscmUnwrapOptions,
    out: &mut Vec<SolvedChart>,
    total_cg_iters: &mut usize,
) -> Result<(), ModelError> {
    let mut queue = VecDeque::new();
    queue.push_back((disk, 0usize));

    while let Some((chart, depth)) = queue.pop_front() {
        if chart.faces.is_empty() {
            continue;
        }
        let ic = build_indexed_chart(mesh, face_infos, &chart, global_seams);
        let solved_opt = if chart.faces.len() == 1 {
            project_single_face_uv(&ic).map(|uv| (uv, 0usize))
        } else if is_topological_disk(&ic) {
            let lscm_try =
                solve_chart_lscm_sparse(&ic, options.max_cg_iterations, options.cg_tolerance)
                    .filter(|(uv, _)| validate_chart_uv(&ic, uv).is_some());
            if lscm_try.is_some() {
                lscm_try
            } else {
                // Fall back to Tutte circle-boundary sparse harmonic map if free-boundary LSCM folds,
                // accepting it when mean conformal distortion remains low (< 2.2).
                solve_chart_harmonic_circle_sparse(
                    &ic,
                    options.max_cg_iterations,
                    options.cg_tolerance,
                )
                .filter(|(uv, _)| {
                    if validate_chart_uv(&ic, uv).is_none() {
                        return false;
                    }
                    let mut w_dist = 0.0_f64;
                    let mut w_area = 0.0_f64;
                    for &t in &ic.triangles {
                        let p = [ic.positions[t[0]], ic.positions[t[1]], ic.positions[t[2]]];
                        let e1 = [p[1][0] - p[0][0], p[1][1] - p[0][1], p[1][2] - p[0][2]];
                        let e2 = [p[2][0] - p[0][0], p[2][1] - p[0][1], p[2][2] - p[0][2]];
                        let cn = cross(e1, e2);
                        let area = dot(cn, cn).sqrt() * 0.5;
                        let u = [uv[t[0]], uv[t[1]], uv[t[2]]];
                        let d = triangle_conformal_distortion(p, u);
                        if !d.is_finite() {
                            return false;
                        }
                        w_dist += d * area;
                        w_area += area;
                    }
                    w_area > 0.0 && (w_dist / w_area) < 2.2
                })
            }
        } else {
            None
        };

        if let Some((mut uv, iters)) = solved_opt
            && let Some(uv_area) = validate_chart_uv(&ic, &uv)
        {
            *total_cg_iters += iters;
            // Normalize UV scale to match exact 3D world area (1:1 texel density across charts).
            let scale = (ic.world_area / uv_area).sqrt();
            let mut min_u = f64::INFINITY;
            let mut min_v = f64::INFINITY;
            for p in &mut uv {
                p[0] *= scale;
                p[1] *= scale;
                min_u = min_u.min(p[0]);
                min_v = min_v.min(p[1]);
            }
            for p in &mut uv {
                p[0] -= min_u;
                p[1] -= min_v;
            }
            let first_face = face_infos[chart.faces[0]].fid;
            out.push(SolvedChart {
                faces: chart.faces,
                corners: ic.corners,
                corner_nodes: ic.corner_nodes,
                uv,
                triangles: ic.triangles,
                world_area: ic.world_area,
                first_face,
            });
            continue;
        }

        // Split folded/overlapping chart deterministically.
        if chart.faces.len() == 1 {
            return Err(invalid("LSCM failed on degenerate single face"));
        }
        if depth >= 20 {
            for f_idx in chart.faces {
                queue.push_back((
                    LocalChart {
                        faces: vec![f_idx],
                        extra_seams: BTreeSet::new(),
                    },
                    depth + 1,
                ));
            }
            continue;
        }
        for half in bisect_chart_connected(mesh, face_infos, &chart, global_seams) {
            for sub_disk in make_topological_disks(mesh, face_infos, half, global_seams) {
                queue.push_back((sub_disk, depth + 1));
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Multi-angle conservative raster-footprint bitmask packing
// ---------------------------------------------------------------------------

/// Pre-rotated chart UV coordinates translated so `min == (0, 0)`.
struct RotatedChart {
    cos: f64,
    sin: f64,
    min_u: f64,
    min_v: f64,
    width: f64,
    height: f64,
}

fn candidate_angles(pack_rotations: u8) -> Vec<f64> {
    match pack_rotations {
        1 => vec![0.0],
        4 => vec![
            0.0,
            std::f64::consts::FRAC_PI_2,
            std::f64::consts::PI,
            3.0 * std::f64::consts::FRAC_PI_2,
        ],
        _ => (0..8)
            .map(|k| f64::from(k) * std::f64::consts::FRAC_PI_4)
            .collect(),
    }
}

fn rotate_pt(p: [f64; 2], cos: f64, sin: f64) -> [f64; 2] {
    [p[0] * cos - p[1] * sin, p[0] * sin + p[1] * cos]
}

fn compute_rotated_bounds(uv: &[[f64; 2]], angle: f64) -> RotatedChart {
    let (sin, cos) = angle.sin_cos();
    let mut min_u = f64::INFINITY;
    let mut min_v = f64::INFINITY;
    let mut max_u = f64::NEG_INFINITY;
    let mut max_v = f64::NEG_INFINITY;
    for &p in uv {
        let r = rotate_pt(p, cos, sin);
        min_u = min_u.min(r[0]);
        min_v = min_v.min(r[1]);
        max_u = max_u.max(r[0]);
        max_v = max_v.max(r[1]);
    }
    RotatedChart {
        cos,
        sin,
        min_u,
        min_v,
        width: (max_u - min_u).max(0.0),
        height: (max_v - min_v).max(0.0),
    }
}

/// Bitmask grid up to 256×256 stored as 4 `u64` words per row.
struct BitGrid {
    width: usize,
    height: usize,
    words_per_row: usize,
    rows: Vec<[u64; 4]>,
}

impl BitGrid {
    fn new(width: usize, height: usize) -> Self {
        let words_per_row = width.div_ceil(64).min(4);
        Self {
            width,
            height,
            words_per_row,
            rows: vec![[0u64; 4]; height],
        }
    }

    #[inline]
    fn set(&mut self, x: usize, y: usize) {
        self.rows[y][x >> 6] |= 1u64 << (x & 63);
    }

    #[inline]
    fn get(&self, x: usize, y: usize) -> bool {
        (self.rows[y][x >> 6] & (1u64 << (x & 63))) != 0
    }

    /// Dilates occupied bits by `radius` cells (Chebyshev square neighborhood) into a new grid
    /// padded by `radius` on all 4 sides? Instead, keeps same origin and expands within bounds
    /// of a `(width + 2*radius) x (height + 2*radius)` probe mask.
    fn dilate(&self, radius: usize) -> Self {
        if radius == 0 {
            return Self {
                width: self.width,
                height: self.height,
                words_per_row: self.words_per_row,
                rows: self.rows.clone(),
            };
        }
        let nw = self.width + 2 * radius;
        let nh = self.height + 2 * radius;
        let mut out = Self::new(nw, nh);
        // Horizontal dilation first into a temporary row grid of size nw x self.height.
        let mut horiz = Self::new(nw, self.height);
        for y in 0..self.height {
            for x in 0..self.width {
                if self.get(x, y) {
                    let x0 = x;
                    let x1 = x + 2 * radius;
                    for hx in x0..=x1 {
                        horiz.set(hx, y);
                    }
                }
            }
        }
        // Vertical OR sweep across rows.
        for y in 0..self.height {
            let row = horiz.rows[y];
            if row == [0u64; 4] {
                continue;
            }
            for dy in 0..=2 * radius {
                let dst = &mut out.rows[y + dy];
                for w in 0..out.words_per_row {
                    dst[w] |= row[w];
                }
            }
        }
        out
    }
}

/// Exact 2D point-in-triangle or edge-box intersection test for conservative cell rasterization.
fn tri_intersects_cell(tri: [[f64; 2]; 3], cx0: f64, cy0: f64, cx1: f64, cy1: f64) -> bool {
    let corners = [[cx0, cy0], [cx1, cy0], [cx1, cy1], [cx0, cy1]];
    // 1. Any triangle vertex inside cell?
    for p in tri {
        if p[0] >= cx0 && p[0] <= cx1 && p[1] >= cy0 && p[1] <= cy1 {
            return true;
        }
    }
    // 2. Any cell corner inside triangle?
    let area = turn2d(tri[0], tri[1], tri[2]);
    let sgn = if area >= 0.0 { 1.0 } else { -1.0 };
    for c in corners {
        if turn2d(tri[0], tri[1], c) * sgn >= -1e-12
            && turn2d(tri[1], tri[2], c) * sgn >= -1e-12
            && turn2d(tri[2], tri[0], c) * sgn >= -1e-12
        {
            return true;
        }
    }
    // 3. Any triangle edge crosses any cell edge?
    let seg_cross = |a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]| -> bool {
        let t1 = turn2d(a, b, c);
        let t2 = turn2d(a, b, d);
        let t3 = turn2d(c, d, a);
        let t4 = turn2d(c, d, b);
        ((t1 > 0.0 && t2 < 0.0) || (t1 < 0.0 && t2 > 0.0))
            && ((t3 > 0.0 && t4 < 0.0) || (t3 < 0.0 && t4 > 0.0))
    };
    let cell_edges = [
        (corners[0], corners[1]),
        (corners[1], corners[2]),
        (corners[2], corners[3]),
        (corners[3], corners[0]),
    ];
    let tri_edges = [(tri[0], tri[1]), (tri[1], tri[2]), (tri[2], tri[0])];
    for &(a, b) in &tri_edges {
        for &(c, d) in &cell_edges {
            if seg_cross(a, b, c, d) {
                return true;
            }
        }
    }
    false
}

/// Conservatively rasterizes a rotated, scaled chart into a tight occupancy `BitGrid`.
fn rasterize_chart_conservative(
    chart: &SolvedChart,
    rot: &RotatedChart,
    scale: f64,
    grid_res: usize,
) -> Option<BitGrid> {
    let g = grid_res as f64;
    let cw = (rot.width * scale * g).ceil().max(1.0) as usize;
    let ch = (rot.height * scale * g).ceil().max(1.0) as usize;
    if cw > grid_res || ch > grid_res {
        return None;
    }

    let mut mask = BitGrid::new(cw, ch);
    for &t in &chart.triangles {
        let tri: [[f64; 2]; 3] = t.map(|idx| {
            let r = rotate_pt(chart.uv[idx], rot.cos, rot.sin);
            [
                (r[0] - rot.min_u) * scale * g,
                (r[1] - rot.min_v) * scale * g,
            ]
        });
        let x0 = tri[0][0].min(tri[1][0]).min(tri[2][0]).floor().max(0.0) as usize;
        let y0 = tri[0][1].min(tri[1][1]).min(tri[2][1]).floor().max(0.0) as usize;
        let x1 = (tri[0][0].max(tri[1][0]).max(tri[2][0]).ceil() as usize).min(cw - 1);
        let y1 = (tri[0][1].max(tri[1][1]).max(tri[2][1]).ceil() as usize).min(ch - 1);

        for gy in y0..=y1 {
            let cy0 = gy as f64;
            let cy1 = cy0 + 1.0;
            for gx in x0..=x1 {
                if mask.get(gx, gy) {
                    continue;
                }
                let cx0 = gx as f64;
                let cx1 = cx0 + 1.0;
                if tri_intersects_cell(tri, cx0, cy0, cx1, cy1) {
                    mask.set(gx, gy);
                }
            }
        }
    }
    Some(mask)
}

/// Shifts a row bitmask (`[u64; 4]`) left by `shift_x` bits (up to 255) and checks bitwise overlap
/// against `atlas_row`.
#[inline]
fn row_collides_shifted(
    atlas_row: &[u64; 4],
    mask_row: &[u64; 4],
    mask_words: usize,
    shift_x: usize,
    atlas_words: usize,
) -> bool {
    let word_shift = shift_x >> 6;
    let bit_shift = shift_x & 63;
    if bit_shift == 0 {
        for (w, &mask_word) in mask_row.iter().enumerate().take(mask_words) {
            let dst = w + word_shift;
            if dst < atlas_words && (atlas_row[dst] & mask_word) != 0 {
                return true;
            }
        }
    } else {
        let rshift = 64 - bit_shift;
        for (w, &v) in mask_row.iter().enumerate().take(mask_words) {
            if v == 0 {
                continue;
            }
            let dst = w + word_shift;
            if dst < atlas_words && (atlas_row[dst] & (v << bit_shift)) != 0 {
                return true;
            }
            if dst + 1 < atlas_words && (atlas_row[dst + 1] & (v >> rshift)) != 0 {
                return true;
            }
        }
    }
    false
}

/// OR-stamps a row bitmask shifted left by `shift_x` into `atlas_row`.
#[inline]
fn row_stamp_shifted(
    atlas_row: &mut [u64; 4],
    mask_row: &[u64; 4],
    mask_words: usize,
    shift_x: usize,
    atlas_words: usize,
) {
    let word_shift = shift_x >> 6;
    let bit_shift = shift_x & 63;
    if bit_shift == 0 {
        for (w, &mask_word) in mask_row.iter().enumerate().take(mask_words) {
            let dst = w + word_shift;
            if dst < atlas_words {
                atlas_row[dst] |= mask_word;
            }
        }
    } else {
        let rshift = 64 - bit_shift;
        for (w, &v) in mask_row.iter().enumerate().take(mask_words) {
            if v == 0 {
                continue;
            }
            let dst = w + word_shift;
            if dst < atlas_words {
                atlas_row[dst] |= v << bit_shift;
            }
            if dst + 1 < atlas_words {
                atlas_row[dst + 1] |= v >> rshift;
            }
        }
    }
}

#[derive(Clone, Copy)]
struct RasterPlacement {
    rot_idx: usize,
    offset_u: f64,
    offset_v: f64,
}

/// Attempts to pack all charts onto a `grid_res × grid_res` bitmask atlas at `scale`.
/// Uses undilated stamping + dilated probing so separation is `>= margin_cells` without
/// double-counting margin between adjacent charts.
fn try_pack_raster(
    charts: &[SolvedChart],
    rotations_per_chart: &[Vec<RotatedChart>],
    scale: f64,
    grid_res: usize,
    margin_cells: usize,
    border_cells: usize,
) -> Option<Vec<RasterPlacement>> {
    if 2 * border_cells >= grid_res {
        return None;
    }
    let usable_max = grid_res - border_cells;
    let mut atlas = BitGrid::new(grid_res, grid_res);
    let mut placements = Vec::with_capacity(charts.len());
    let mut used_w = border_cells;
    let mut used_h = border_cells;
    let inv_g = 1.0 / grid_res as f64;

    for (c_idx, chart) in charts.iter().enumerate() {
        let rots = &rotations_per_chart[c_idx];
        let mut best_choice: Option<BestPackChoice> = None;

        for (r_idx, rot) in rots.iter().enumerate() {
            let Some(raw_mask) = rasterize_chart_conservative(chart, rot, scale, grid_res) else {
                continue;
            };
            if border_cells + raw_mask.width > usable_max
                || border_cells + raw_mask.height > usable_max
            {
                continue;
            }
            let probe = raw_mask.dilate(margin_cells);
            let max_ox = usable_max - raw_mask.width;
            let max_oy = usable_max - raw_mask.height;

            // Scan bottom-up, left-to-right for tightest envelope placement.
            let mut found_for_rot: Option<(usize, usize, PackScore)> = None;
            for oy in border_cells..=max_oy {
                let new_h = used_h.max(oy + raw_mask.height);
                // Prune if even minimal x cannot improve best score.
                if let Some((_, _, _, best_score, _)) = &best_choice
                    && new_h * used_w > best_score.0
                {
                    break;
                }
                for ox in border_cells..=max_ox {
                    let new_w = used_w.max(ox + raw_mask.width);
                    let score = (new_w * new_h, new_h.max(new_w), oy, ox);
                    if let Some((_, _, cur_best)) = found_for_rot
                        && score >= cur_best
                    {
                        continue;
                    }
                    if let Some((_, _, _, best_score, _)) = &best_choice
                        && score >= *best_score
                    {
                        continue;
                    }

                    // Test dilated probe against atlas.
                    // Probe origin relative to atlas is (ox - margin_cells, oy - margin_cells)
                    // clamped at 0 so probe rows/cols outside atlas are skipped safely.
                    let mut collides = false;
                    let py_start = margin_cells.saturating_sub(oy);
                    let py_end = probe.height.min(grid_res + margin_cells - oy);
                    for py in py_start..py_end {
                        let ay = oy + py - margin_cells;
                        let p_row = &probe.rows[py];
                        if *p_row == [0u64; 4] {
                            continue;
                        }
                        if ox >= margin_cells {
                            let shift_x = ox - margin_cells;
                            if row_collides_shifted(
                                &atlas.rows[ay],
                                p_row,
                                probe.words_per_row,
                                shift_x,
                                atlas.words_per_row,
                            ) {
                                collides = true;
                                break;
                            }
                        } else {
                            // Shift probe right by (margin_cells - ox) before testing against atlas[0..].
                            let rshift_bits = margin_cells - ox;
                            let mut shifted = [0u64; 4];
                            let ws = rshift_bits >> 6;
                            let bs = rshift_bits & 63;
                            for w in ws..probe.words_per_row {
                                let dst = w - ws;
                                if bs == 0 {
                                    shifted[dst] = p_row[w];
                                } else {
                                    shifted[dst] |= p_row[w] >> bs;
                                    if w + 1 < probe.words_per_row {
                                        shifted[dst] |= p_row[w + 1] << (64 - bs);
                                    }
                                }
                            }
                            if row_collides_shifted(
                                &atlas.rows[ay],
                                &shifted,
                                probe.words_per_row,
                                0,
                                atlas.words_per_row,
                            ) {
                                collides = true;
                                break;
                            }
                        }
                    }

                    if !collides {
                        found_for_rot = Some((ox, oy, score));
                        // First valid x on this row is strictly best for this oy.
                        break;
                    }
                }
            }

            if let Some((ox, oy, score)) = found_for_rot {
                let is_better = best_choice
                    .as_ref()
                    .is_none_or(|(_, _, _, best_score, _)| score < *best_score);
                if is_better {
                    best_choice = Some((r_idx, ox, oy, score, raw_mask));
                }
            }
        }

        let (rot_idx, ox, oy, _, raw_mask) = best_choice?;
        for py in 0..raw_mask.height {
            row_stamp_shifted(
                &mut atlas.rows[oy + py],
                &raw_mask.rows[py],
                raw_mask.words_per_row,
                ox,
                atlas.words_per_row,
            );
        }
        used_w = used_w.max(ox + raw_mask.width);
        used_h = used_h.max(oy + raw_mask.height);
        placements.push(RasterPlacement {
            rot_idx,
            offset_u: ox as f64 * inv_g,
            offset_v: oy as f64 * inv_g,
        });
    }

    Some(placements)
}

/// Evaluates packed chart UV triangles for exact overlap verification.
fn build_packed_uv_tris(
    charts: &[SolvedChart],
    rotations_per_chart: &[Vec<RotatedChart>],
    placements: &[RasterPlacement],
    scale: f64,
) -> Vec<[[f64; 2]; 3]> {
    let mut tris = Vec::new();
    for (c_idx, chart) in charts.iter().enumerate() {
        let pl = placements[c_idx];
        let rot = &rotations_per_chart[c_idx][pl.rot_idx];
        let mapped: Vec<[f64; 2]> = chart
            .uv
            .iter()
            .map(|&p| {
                let r = rotate_pt(p, rot.cos, rot.sin);
                [
                    (r[0] - rot.min_u) * scale + pl.offset_u,
                    (r[1] - rot.min_v) * scale + pl.offset_v,
                ]
            })
            .collect();
        for &t in &chart.triangles {
            tris.push([mapped[t[0]], mapped[t[1]], mapped[t[2]]]);
        }
    }
    tris
}

/// Packs normalized charts into `[0, 1]^2` via multi-angle conservative raster-footprint packing.
/// Returns `(packed_scale, placements)`.
fn pack_charts_multi_angle_raster(
    charts: &[SolvedChart],
    rotations_per_chart: &[Vec<RotatedChart>],
    options: &LscmUnwrapOptions,
) -> Result<(f64, Vec<RasterPlacement>), ModelError> {
    if charts.is_empty() {
        return Ok((1.0, Vec::new()));
    }
    let grid_res = options.pack_grid_resolution as usize;
    let margin_cells = ((f64::from(options.margin) * grid_res as f64).ceil() as usize).max(1);
    let border_cells = ((f64::from(options.margin) * 0.5 * grid_res as f64).ceil() as usize).max(1);

    if let Some(td) = options.texel_density {
        let scale = f64::from(td) / f64::from(options.texture_size);
        let placements = try_pack_raster(
            charts,
            rotations_per_chart,
            scale,
            grid_res,
            margin_cells,
            border_cells,
        )
        .ok_or_else(|| unsupported("requested texel_density does not fit in unit UV tile"))?;
        return Ok((scale, placements));
    }

    let total_area: f64 = charts.iter().map(|c| c.world_area).sum();
    let max_min_dim = rotations_per_chart
        .iter()
        .map(|rots| {
            rots.iter()
                .map(|r| r.width.max(r.height))
                .fold(f64::INFINITY, f64::min)
        })
        .fold(0.0_f64, f64::max);

    let usable_frac = (grid_res.saturating_sub(2 * border_cells)) as f64 / grid_res as f64;
    let mut hi = usable_frac / total_area.sqrt().max(1e-9);
    if max_min_dim > 1e-9 {
        hi = hi.min((usable_frac - 1.0 / grid_res as f64) / max_min_dim);
    }
    if !hi.is_finite() || hi <= 0.0 {
        return Err(invalid("unable to determine positive UV packing scale"));
    }

    let mut lo = hi;
    let mut best_placements = None;
    for _ in 0..24 {
        if let Some(pl) = try_pack_raster(
            charts,
            rotations_per_chart,
            lo,
            grid_res,
            margin_cells,
            border_cells,
        ) {
            best_placements = Some(pl);
            break;
        }
        hi = lo;
        lo *= 0.5;
    }

    // If extremely dense chart count needs tighter margin cells at coarse grid, relax margin_cells down to 1.
    let mut active_margin_cells = margin_cells;
    let mut active_border_cells = border_cells;
    if best_placements.is_none() {
        active_margin_cells = 1;
        active_border_cells = 0;
        lo = hi;
        for _ in 0..24 {
            if let Some(pl) = try_pack_raster(
                charts,
                rotations_per_chart,
                lo,
                grid_res,
                active_margin_cells,
                active_border_cells,
            ) {
                best_placements = Some(pl);
                break;
            }
            hi = lo;
            lo *= 0.5;
        }
    }

    let mut best_scale = lo;
    let mut best = best_placements
        .ok_or_else(|| unsupported("LSCM raster packer could not fit charts into unit tile"))?;

    // Binary search for maximal scale.
    for _ in 0..14 {
        let mid = 0.5 * (lo + hi);
        if let Some(pl) = try_pack_raster(
            charts,
            rotations_per_chart,
            mid,
            grid_res,
            active_margin_cells,
            active_border_cells,
        ) {
            lo = mid;
            best_scale = mid;
            best = pl;
        } else {
            hi = mid;
        }
    }

    // Exact 2D overlap guard: conservative rasterization guarantees 0 overlaps,
    // but if extreme floating-point grazing ever occurs, bump margin by +1 cell.
    let tris = build_packed_uv_tris(charts, rotations_per_chart, &best, best_scale);
    if count_uv_overlaps(&tris) > 0 {
        let safe_margin = active_margin_cells + 1;
        let mut s = best_scale * 0.95;
        for _ in 0..16 {
            if let Some(pl) = try_pack_raster(
                charts,
                rotations_per_chart,
                s,
                grid_res,
                safe_margin,
                active_border_cells,
            ) {
                let check = build_packed_uv_tris(charts, rotations_per_chart, &pl, s);
                if count_uv_overlaps(&check) == 0 {
                    return Ok((s, pl));
                }
            }
            s *= 0.85;
        }
        return Err(unsupported(
            "LSCM raster packing could not eliminate exact triangle overlap",
        ));
    }

    Ok((best_scale, best))
}

/// Computes the singular-value conformal distortion $\sigma_{\max} / \sigma_{\min} \ge 1.0$
/// of the affine map from a 3D triangle `(p0, p1, p2)` to 2D UV triangle `(u0, u1, u2)`.
fn triangle_conformal_distortion(p: [[f64; 3]; 3], u: [[f64; 2]; 3]) -> f64 {
    let e1 = [p[1][0] - p[0][0], p[1][1] - p[0][1], p[1][2] - p[0][2]];
    let e2 = [p[2][0] - p[0][0], p[2][1] - p[0][1], p[2][2] - p[0][2]];
    let l1 = dot(e1, e1).sqrt();
    let cn = cross(e1, e2);
    let a2 = dot(cn, cn).sqrt();
    if l1 <= 1e-14 || a2 <= 1e-20 {
        return 1.0;
    }
    let x2 = dot(e1, e2) / l1;
    let y2 = a2 / l1;

    // Jacobian J of u(x, y) on local orthonormal triangle frame:
    // du/dx = (u1 - u0) / l1
    // du/dy = ((u2 - u0) - (x2/l1)*(u1 - u0)) / y2
    let du1 = [u[1][0] - u[0][0], u[1][1] - u[0][1]];
    let du2 = [u[2][0] - u[0][0], u[2][1] - u[0][1]];
    let j00 = du1[0] / l1;
    let j10 = du1[1] / l1;
    let j01 = (du2[0] - (x2 / l1) * du1[0]) / y2;
    let j11 = (du2[1] - (x2 / l1) * du1[1]) / y2;

    // Singular values of 2x2 J via eigenvalues of J^T J.
    let a = j00 * j00 + j10 * j10;
    let b = j00 * j01 + j10 * j11;
    let c = j01 * j01 + j11 * j11;
    let trace = a + c;
    let disc = ((a - c) * (a - c) + 4.0 * b * b).sqrt();
    let l_max = 0.5 * (trace + disc);
    let l_min = (0.5 * (trace - disc)).max(0.0);
    if l_min <= 1e-20 || !l_max.is_finite() {
        return f64::INFINITY;
    }
    (l_max / l_min).sqrt().max(1.0)
}

/// Unwraps `faces` using seam-aware sparse Conjugate-Gradient LSCM and packs all charts
/// using multi-angle conservative raster-footprint bitmask packing into `UV0` or `UV1`.
pub fn unwrap_lscm_and_pack(
    mesh: &mut PolyMesh,
    faces: &[FaceId],
    options: &LscmUnwrapOptions,
) -> Result<LscmUnwrapReport, ModelError> {
    validate_options(options)?;
    if faces.is_empty() {
        return Err(invalid("LSCM UV unwrap requires nonempty unique faces"));
    }

    let mut sorted_faces = faces.to_vec();
    sorted_faces.sort_unstable();
    if sorted_faces.windows(2).any(|w| w[0] == w[1]) {
        return Err(invalid("LSCM UV unwrap requires nonempty unique faces"));
    }

    let mut face_infos = Vec::with_capacity(sorted_faces.len());
    let mut edge_owners: BTreeMap<[VertexId; 2], Vec<EdgeOwner>> = BTreeMap::new();

    for (f_idx, &fid) in sorted_faces.iter().enumerate() {
        let f = mesh
            .faces
            .get(&fid)
            .ok_or_else(|| invalid("unknown selected face"))?;
        let tris = face_triangles(mesh, f)?;
        let mut n_sum = [0.0_f64; 3];
        let mut area = 0.0_f64;
        for &t in &tris {
            let p = t.map(|i| mesh.vertices[&f.vertices[i]]);
            let c = cross(sub(p[1], p[0]), sub(p[2], p[0]));
            let a = dot(c, c).sqrt() * 0.5;
            if !a.is_finite() || a <= 0.0 {
                return Err(invalid("LSCM UV unwrap requires nondegenerate faces"));
            }
            n_sum[0] += c[0];
            n_sum[1] += c[1];
            n_sum[2] += c[2];
            area += a;
        }
        let normal = unit(n_sum)?;
        let mut centroid = [0.0_f64; 3];
        for &vid in &f.vertices {
            let p = mesh.vertices[&vid];
            centroid[0] += f64::from(p[0]);
            centroid[1] += f64::from(p[1]);
            centroid[2] += f64::from(p[2]);
        }
        let inv = 1.0 / f.vertices.len() as f64;
        centroid[0] *= inv;
        centroid[1] *= inv;
        centroid[2] *= inv;

        let mut boundary_pairs = Vec::new();
        for_each_boundary_corner_pair(f, |i, j| {
            boundary_pairs.push((i, j));
            let va = f.vertices[i];
            let vb = f.vertices[j];
            edge_owners
                .entry(key([va, vb]))
                .or_default()
                .push((f_idx, i, j, va, vb));
        })?;

        face_infos.push(FaceInfo {
            fid,
            material: f.material,
            normal,
            area,
            centroid,
            tris,
            boundary_pairs,
        });
    }

    // Collect global seam edges: authored seams + material boundaries + optional sharp dihedral edges.
    let mut global_seams: BTreeSet<[VertexId; 2]> = BTreeSet::new();
    if options.respect_seams {
        for edge in mesh.edges.values() {
            if edge.seam {
                global_seams.insert(key(edge.vertices));
            }
        }
    }
    let cos_dihedral = options
        .auto_seam_dihedral_deg
        .map(|deg| f64::from(deg).to_radians().cos());
    for (ek, owners) in &edge_owners {
        if owners.len() == 2 {
            let (fa, _, _, va0, vb0) = owners[0];
            let (fb, _, _, va1, vb1) = owners[1];
            let consistent = va0 == vb1 && vb0 == va1;
            let same_mat = face_infos[fa].material == face_infos[fb].material;
            let sharp =
                cos_dihedral.is_some_and(|c| dot(face_infos[fa].normal, face_infos[fb].normal) < c);
            if !consistent || !same_mat || sharp {
                global_seams.insert(*ek);
            }
        }
    }

    // Initial connected face components.
    let all_indices: Vec<usize> = (0..face_infos.len()).collect();
    let initial_components = split_connected_face_components(
        mesh,
        &face_infos,
        &all_indices,
        &global_seams,
        &BTreeSet::new(),
    );

    // Ensure every component is cut into clean topological disks, then solve sparse PCG LSCM.
    let mut solved_charts: Vec<SolvedChart> = Vec::new();
    let mut cg_iterations_total = 0usize;
    for comp in initial_components {
        let local = LocalChart {
            faces: comp,
            extra_seams: BTreeSet::new(),
        };
        let disks = make_topological_disks(mesh, &face_infos, local, &global_seams);
        for disk in disks {
            solve_disk_or_split(
                mesh,
                &face_infos,
                disk,
                &global_seams,
                options,
                &mut solved_charts,
                &mut cg_iterations_total,
            )?;
        }
    }

    // Deterministic chart ordering: largest world area first, tie-break by first FaceId.
    solved_charts.sort_by(|a, b| {
        b.world_area
            .total_cmp(&a.world_area)
            .then_with(|| a.first_face.cmp(&b.first_face))
    });

    // Precompute candidate rotations per chart and pack with multi-angle raster footprint bitmasks.
    let angles = candidate_angles(options.pack_rotations);
    let rotations_per_chart: Vec<Vec<RotatedChart>> = solved_charts
        .iter()
        .map(|c| {
            angles
                .iter()
                .map(|&a| compute_rotated_bounds(&c.uv, a))
                .collect()
        })
        .collect();

    let (packed_scale, placements) =
        pack_charts_multi_angle_raster(&solved_charts, &rotations_per_chart, options)?;

    // Build final f32 UVs per face without mutating the untouched channel.
    let mut face_uvs: BTreeMap<FaceId, Vec<[f32; 2]>> = BTreeMap::new();
    let mut chart_of_face: BTreeMap<FaceId, usize> = BTreeMap::new();
    for (c_idx, chart) in solved_charts.iter().enumerate() {
        let pl = placements[c_idx];
        let rot = &rotations_per_chart[c_idx][pl.rot_idx];
        let packed_nodes: Vec<[f32; 2]> = chart
            .uv
            .iter()
            .map(|&p| {
                let r = rotate_pt(p, rot.cos, rot.sin);
                let u = ((r[0] - rot.min_u) * packed_scale + pl.offset_u) as f32;
                let v = ((r[1] - rot.min_v) * packed_scale + pl.offset_v) as f32;
                [u, v]
            })
            .collect();

        for &f_idx in &chart.faces {
            let fid = face_infos[f_idx].fid;
            chart_of_face.insert(fid, c_idx);
            let n_corners = mesh.faces[&fid].vertices.len();
            face_uvs.insert(fid, vec![[0.0_f32; 2]; n_corners]);
        }
        for (&(lf_idx, corner_idx), &node) in chart.corners.iter().zip(&chart.corner_nodes) {
            let fid = face_infos[chart.faces[lf_idx]].fid;
            face_uvs.get_mut(&fid).unwrap()[corner_idx] = packed_nodes[node];
        }
    }

    // Write UVs strictly to the requested channel (UV0 or UV1).
    for (fid, uvs) in face_uvs {
        if options.channel == 0 {
            mesh.faces.get_mut(&fid).unwrap().corner_uvs = uvs;
        } else {
            mesh.game_attributes.uv1.insert(fid, uvs);
        }
    }

    // Optionally persist final chart boundary seams back to mesh.edges (UV0 only).
    if options.mark_resulting_seams && options.channel == 0 {
        let mut final_seams: BTreeSet<[VertexId; 2]> = BTreeSet::new();
        for (ek, owners) in &edge_owners {
            if owners.len() == 2 {
                let fa = face_infos[owners[0].0].fid;
                let fb = face_infos[owners[1].0].fid;
                if chart_of_face.get(&fa) != chart_of_face.get(&fb) {
                    final_seams.insert(*ek);
                } else {
                    // Also mark internal slit seams where UV coordinates split across the edge.
                    let (_, ia, ja, va0, vb0) = owners[0];
                    let (_, ib, jb, va1, vb1) = owners[1];
                    let uva = &mesh.faces[&fa].corner_uvs;
                    let uvb = &mesh.faces[&fb].corner_uvs;
                    let continuous =
                        va0 == vb1 && vb0 == va1 && uva[ia] == uvb[jb] && uva[ja] == uvb[ib];
                    if !continuous {
                        final_seams.insert(*ek);
                    }
                }
            }
        }
        let touched_edges: BTreeSet<[VertexId; 2]> = edge_owners.keys().copied().collect();
        for edge in mesh.edges.values_mut() {
            let ek = key(edge.vertices);
            if touched_edges.contains(&ek) {
                edge.seam = final_seams.contains(&ek);
            }
        }
    }

    let mut report =
        inspect_uv_channel_report(mesh, &sorted_faces, options.channel, options.texture_size)?;
    report.chart_count = solved_charts.len();
    report.packed_scale = packed_scale as f32;
    report.cg_iterations_total = cg_iterations_total;
    Ok(report)
}

/// Read-only inspection of UV metrics on either `UV0` (`channel = 0`) or `UV1` (`channel = 1`).
pub fn inspect_uv_channel_report(
    mesh: &PolyMesh,
    faces: &[FaceId],
    channel: u8,
    texture_size: u32,
) -> Result<LscmUnwrapReport, ModelError> {
    if channel > 1 {
        return Err(unsupported("UV channel must be 0 or 1"));
    }
    if texture_size == 0 {
        return Err(invalid("texture_size must be positive"));
    }

    let tile = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    let mut uv_tris = Vec::<[[f64; 2]; 3]>::new();
    let mut edge_uv_faces: BTreeMap<[VertexId; 2], Vec<EdgeUvOwner>> = BTreeMap::new();
    let mut unique_verts: BTreeSet<VertexId> = BTreeSet::new();
    let mut total_world_area = 0.0_f64;
    let mut total_uv_area = 0.0_f64;
    let mut total_tile_area = 0.0_f64;
    let mut min_td = f64::INFINITY;
    let mut max_td = 0.0_f64;
    let mut weighted_distortion = 0.0_f64;
    let mut max_distortion = 1.0_f64;
    let mut flipped_triangle_count = 0usize;
    let mut out_of_tile_count = 0usize;
    let tex_f = f64::from(texture_size);

    for &fid in faces {
        let f = mesh
            .faces
            .get(&fid)
            .ok_or_else(|| invalid("unknown face in inspect_uv_channel_report"))?;
        let corner_uvs: &[[f32; 2]] = if channel == 0 {
            &f.corner_uvs
        } else {
            mesh.game_attributes
                .uv1
                .get(&fid)
                .map(Vec::as_slice)
                .ok_or_else(|| invalid("selected face missing UV1"))?
        };
        if corner_uvs.len() != f.vertices.len() {
            return Err(invalid("face UV count mismatch"));
        }
        for &vid in &f.vertices {
            unique_verts.insert(vid);
        }
        for &uv in corner_uvs {
            if !uv[0].is_finite()
                || !uv[1].is_finite()
                || uv[0] < -1e-5
                || uv[0] > 1.0 + 1e-5
                || uv[1] < -1e-5
                || uv[1] > 1.0 + 1e-5
            {
                out_of_tile_count += 1;
            }
        }
        for_each_boundary_corner_pair(f, |i, j| {
            let va = f.vertices[i];
            let vb = f.vertices[j];
            let ek = key([va, vb]);
            let ends = if ek[0] == va {
                [corner_uvs[i], corner_uvs[j]]
            } else {
                [corner_uvs[j], corner_uvs[i]]
            };
            edge_uv_faces.entry(ek).or_default().push((fid, ends));
        })?;

        let tris = face_triangles(mesh, f)?;
        for t in tris {
            let p32 = t.map(|i| mesh.vertices[&f.vertices[i]]);
            let p64 = p32.map(|v| v.map(f64::from));
            let c = cross(sub(p32[1], p32[0]), sub(p32[2], p32[0]));
            let w_area = dot(c, c).sqrt() * 0.5;
            let u = t.map(|i| corner_uvs[i].map(f64::from));
            let signed_u = turn2d(u[0], u[1], u[2]) * 0.5;
            if !signed_u.is_finite() || signed_u <= 0.0 {
                flipped_triangle_count += 1;
            }
            let u_area = signed_u.abs();
            total_world_area += w_area;
            total_uv_area += u_area;
            total_tile_area += tri_tile_area(u, u_area, &tile);
            if w_area > 0.0 && w_area.is_finite() && u_area.is_finite() {
                let td = (u_area / w_area).sqrt() * tex_f;
                min_td = min_td.min(td);
                max_td = max_td.max(td);
                let dist = triangle_conformal_distortion(p64, u);
                if dist.is_finite() {
                    weighted_distortion += dist * w_area;
                    max_distortion = max_distortion.max(dist);
                }
            }
            uv_tris.push(u);
        }
    }

    // Count UV seam edges (interior edges where UV coordinates diverge across the shared edge)
    // and connected UV charts.
    let mut seam_edge_count = 0usize;
    let mut adj: BTreeMap<FaceId, Vec<FaceId>> = BTreeMap::new();
    for owners in edge_uv_faces.values() {
        if owners.len() == 2 {
            let (fa, uva) = owners[0];
            let (fb, uvb) = owners[1];
            let close = (0..2).all(|k| {
                (uva[k][0] - uvb[k][0]).abs() <= 1e-5 && (uva[k][1] - uvb[k][1]).abs() <= 1e-5
            });
            if close {
                adj.entry(fa).or_default().push(fb);
                adj.entry(fb).or_default().push(fa);
            } else {
                seam_edge_count += 1;
            }
        }
    }

    let mut pending: BTreeSet<FaceId> = faces.iter().copied().collect();
    let mut chart_count = 0usize;
    while let Some(start) = pending.pop_first() {
        chart_count += 1;
        let mut stack = vec![start];
        while let Some(cur) = stack.pop() {
            if let Some(nbs) = adj.get(&cur) {
                for &nb in nbs {
                    if pending.remove(&nb) {
                        stack.push(nb);
                    }
                }
            }
        }
    }

    let overlap_count = count_uv_overlaps(&uv_tris);
    let mean_conformal_distortion = if total_world_area > 0.0 {
        (weighted_distortion / total_world_area) as f32
    } else {
        1.0
    };
    let min_texel_density = if min_td.is_finite() {
        min_td as f32
    } else {
        0.0
    };
    let max_texel_density = max_td as f32;
    let density_ratio = if min_td > 0.0 && min_td.is_finite() {
        (max_td / min_td) as f32
    } else {
        0.0
    };
    let packed_scale = if total_world_area > 0.0 {
        (total_uv_area / total_world_area).sqrt() as f32
    } else {
        0.0
    };

    Ok(LscmUnwrapReport {
        channel,
        chart_count,
        seam_edge_count,
        vertex_count: unique_verts.len(),
        triangle_count: uv_tris.len(),
        utilization: total_tile_area as f32,
        min_texel_density,
        max_texel_density,
        density_ratio,
        mean_conformal_distortion,
        max_conformal_distortion: max_distortion as f32,
        flipped_triangle_count,
        overlap_count,
        out_of_tile_count,
        packed_scale,
        cg_iterations_total: 0,
    })
}

/// Marks a specific set of edges as UV seams (`edge.seam = true`). Returns the count marked.
pub fn mark_seam_edges(mesh: &mut PolyMesh, edges: &[EdgeId]) -> Result<usize, ModelError> {
    let mut marked = 0usize;
    for &eid in edges {
        let edge = mesh
            .edges
            .get_mut(&eid)
            .ok_or_else(|| invalid("unknown edge in mark_seam_edges"))?;
        if !edge.seam {
            edge.seam = true;
            marked += 1;
        }
    }
    Ok(marked)
}
