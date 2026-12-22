//! Pure-Rust deterministic Voxel Mesh-to-SDF Shrinkwrap Repair & Arbitrary 3D Solid Offset/Shelling.
//!
//! Accepts ANY raw triangle soup or `PolyMesh` (including dirty, non-manifold, open, or
//! self-intersecting meshes — without requiring upfront `validate()`), computes exact unsigned
//! BVH point-triangle distance paired with hierarchical Van Oosterom–Strackee Generalized Winding
//! Numbers (GWN) for inside/outside sign, and extracts a guaranteed watertight, outward-oriented,
//! 2-manifold `PolyMesh` via deterministic Kuhn 6-tetrahedron Marching Tetrahedra with guarded
//! Taubin smoothing and damped Newton isosurface projection.
//!
//! Supports:
//! - Dirty / non-manifold / open / self-intersecting mesh repair (`offset = 0.0`, `shell_thickness = None`)
//! - Arbitrary 3D solid outward expansion or inward shrinking (`offset: f32`)
//! - Arbitrary closed/concave 3D shelling & hollowing (`shell_thickness: Some(t)` via `|sdf(p) - offset| - t/2 = 0`)

use super::*;

/// Parameters controlling [`voxel_remesh_mesh`] and [`voxel_remesh_soup`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct VoxelRemeshOptions {
    /// Grid resolution along the longest padded bounding-box axis (clamped to `12..=128`).
    pub resolution: usize,
    /// Arbitrary 3D solid offset in world units: positive expands outward, negative shrinks inward.
    pub offset: f32,
    /// When `Some(t)` (`t > 0.0`), extracts a hollow 3D shell around the shifted surface at
    /// iso-surface `|sdf(p) - offset| - t / 2.0 = 0`.
    pub shell_thickness: Option<f32>,
    /// Number of volume-preserving Taubin smoothing passes (`0..=8`).
    pub smooth_iterations: usize,
    /// Whether to apply damped Newton projection back onto the target `f(p) = 0` isosurface.
    pub project_to_surface: bool,
    /// Generalized Winding Number threshold separating interior (`gwn > threshold`) from exterior
    /// (default `0.5`).
    pub winding_threshold: f32,
}

impl Default for VoxelRemeshOptions {
    fn default() -> Self {
        Self {
            resolution: 32,
            offset: 0.0,
            shell_thickness: None,
            smooth_iterations: 2,
            project_to_surface: true,
            winding_threshold: 0.5,
        }
    }
}

/// Output of [`voxel_remesh_mesh`], [`voxel_remesh_soup`], and [`shell_closed_solid`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct VoxelRemeshResult {
    pub mesh: PolyMesh,
    pub resolution: usize,
    pub grid_dims: [usize; 3],
    pub cell_size: f64,
    pub input_triangle_count: usize,
    pub vertex_count: usize,
    pub triangle_count: usize,
    pub projected_to_surface: bool,
}

// ============================================================================
// Public Entry Points
// ============================================================================

/// Repair, offset, or hollow any `PolyMesh` (including dirty, open, non-manifold, or
/// self-intersecting meshes) via Voxel Mesh-to-SDF Shrinkwrap & Kuhn Marching Tetrahedra.
pub fn voxel_remesh_mesh(
    mesh: &PolyMesh,
    options: &VoxelRemeshOptions,
) -> Result<VoxelRemeshResult, ModelError> {
    let (positions, triangles) = extract_dirty_soup(mesh)?;
    voxel_remesh_soup(&positions, &triangles, options)
}

/// Repair, offset, or hollow any raw triangle soup `(positions, triangles)` into a guaranteed
/// watertight, outward-oriented, 2-manifold `PolyMesh`.
pub fn voxel_remesh_soup(
    positions: &[[f32; 3]],
    triangles: &[[usize; 3]],
    options: &VoxelRemeshOptions,
) -> Result<VoxelRemeshResult, ModelError> {
    if positions.is_empty() || triangles.is_empty() {
        return Err(invalid("voxel_remesh requires at least one valid triangle"));
    }
    if !options.offset.is_finite() {
        return Err(invalid("voxel_remesh offset must be finite"));
    }
    if !options.winding_threshold.is_finite() {
        return Err(invalid("voxel_remesh winding_threshold must be finite"));
    }
    let shell_thickness = match options.shell_thickness {
        Some(t) => {
            if !t.is_finite() || t <= 0.0 {
                return Err(invalid(
                    "voxel_remesh shell_thickness must be finite and > 0",
                ));
            }
            Some(f64::from(t))
        }
        None => None,
    };

    let resolution = options.resolution.clamp(12, 128);
    let smooth_iterations = options.smooth_iterations.min(8);
    let offset = f64::from(options.offset);
    let winding_threshold = f64::from(options.winding_threshold);

    // 1. Collect finite, non-degenerate triangles cleanly (ignoring corrupt/degenerate soup tris).
    let mut soup_tris: Vec<SoupTri> = Vec::with_capacity(triangles.len());
    let mut aabb_min = [f64::INFINITY; 3];
    let mut aabb_max = [f64::NEG_INFINITY; 3];

    for &[i0, i1, i2] in triangles {
        if i0 >= positions.len() || i1 >= positions.len() || i2 >= positions.len() {
            continue;
        }
        if i0 == i1 || i1 == i2 || i2 == i0 {
            continue;
        }
        let p0 = positions[i0];
        let p1 = positions[i1];
        let p2 = positions[i2];
        if p0.iter().chain(&p1).chain(&p2).any(|c| !c.is_finite()) {
            continue;
        }
        let a = p0.map(f64::from);
        let b = p1.map(f64::from);
        let c = p2.map(f64::from);
        let cross_ab_ac = cross3(sub3(b, a), sub3(c, a));
        let area2 = norm3(cross_ab_ac);
        if !area2.is_finite() || area2 <= 1e-18 {
            continue;
        }
        let area_normal = scale3(cross_ab_ac, 0.5);
        let centroid = scale3(add3(add3(a, b), c), 1.0 / 3.0);
        let lo = [
            a[0].min(b[0]).min(c[0]),
            a[1].min(b[1]).min(c[1]),
            a[2].min(b[2]).min(c[2]),
        ];
        let hi = [
            a[0].max(b[0]).max(c[0]),
            a[1].max(b[1]).max(c[1]),
            a[2].max(b[2]).max(c[2]),
        ];
        for k in 0..3 {
            aabb_min[k] = aabb_min[k].min(lo[k]);
            aabb_max[k] = aabb_max[k].max(hi[k]);
        }
        soup_tris.push(SoupTri {
            a,
            b,
            c,
            lo,
            hi,
            centroid,
            area: 0.5 * area2,
            area_normal,
        });
    }

    if soup_tris.is_empty() {
        return Err(invalid(
            "voxel_remesh found no finite non-degenerate triangles in input",
        ));
    }

    let input_triangle_count = soup_tris.len();
    let bvh = SoupBvh::build(soup_tris);

    // 2. Build scalar grid padded generously around the shifted/shelled solid.
    let field = VoxelSdfField {
        bvh: &bvh,
        offset,
        shell_thickness,
        winding_threshold,
    };
    let grid = sample_voxel_grid(&field, aabb_min, aabb_max, resolution)?;

    // 3. Extract guaranteed closed, orientable 2-manifold mesh via Kuhn 6-tet Marching Tetrahedra.
    let (raw_positions, out_tris) = extract_marching_tetrahedra(&grid);
    if raw_positions.is_empty() || out_tris.is_empty() {
        return Err(invalid(
            "voxel_remesh produced an empty isosurface (check offset, shell_thickness, or resolution)",
        ));
    }

    // 4. Guarded Taubin smoothing + damped Newton surface projection + validation & 0-intersection gate.
    let (final_mesh, projected_ok) = refine_and_validate_mesh(
        &field,
        &raw_positions,
        &out_tris,
        grid.cell_size,
        smooth_iterations,
        options.project_to_surface,
    )?;

    let vertex_count = final_mesh.vertices.len();
    let triangle_count = final_mesh.faces.len();

    Ok(VoxelRemeshResult {
        mesh: final_mesh,
        resolution,
        grid_dims: grid.dims,
        cell_size: grid.cell_size,
        input_triangle_count,
        vertex_count,
        triangle_count,
        projected_to_surface: projected_ok,
    })
}

/// Hollow any closed (or concave) solid into a watertight 3D shell of wall thickness `thickness`,
/// keeping the outer boundary aligned with the original surface (`sdf = 0`) and carving an inner
/// cavity at `sdf = -thickness` (iso-surface `|sdf(p) + thickness/2| - thickness/2 = 0`).
pub fn shell_closed_solid(
    mesh: &PolyMesh,
    thickness: f32,
    resolution: usize,
) -> Result<VoxelRemeshResult, ModelError> {
    if !thickness.is_finite() || thickness <= 0.0 {
        return Err(invalid(
            "shell_closed_solid thickness must be finite and > 0",
        ));
    }
    let options = VoxelRemeshOptions {
        resolution,
        offset: -0.5 * thickness,
        shell_thickness: Some(thickness),
        smooth_iterations: 2,
        project_to_surface: true,
        winding_threshold: 0.5,
    };
    voxel_remesh_mesh(mesh, &options)
}

// ============================================================================
// Dirty PolyMesh -> Triangle Soup Extraction (Never Requires validate())
// ============================================================================

type TriangleSoup = (Vec<[f32; 3]>, Vec<[usize; 3]>);

fn extract_dirty_soup(mesh: &PolyMesh) -> Result<TriangleSoup, ModelError> {
    if mesh.vertices.is_empty() || mesh.faces.is_empty() {
        return Err(invalid("voxel_remesh requires a nonempty PolyMesh"));
    }

    let mut vid_to_idx: BTreeMap<VertexId, usize> = BTreeMap::new();
    let mut positions: Vec<[f32; 3]> = Vec::with_capacity(mesh.vertices.len());
    for (&vid, &pos) in &mesh.vertices {
        if pos.iter().all(|c| c.is_finite()) {
            let idx = positions.len();
            vid_to_idx.insert(vid, idx);
            positions.push(pos);
        }
    }

    let mut triangles: Vec<[usize; 3]> = Vec::with_capacity(mesh.faces.len() * 2);
    for face in mesh.faces.values() {
        if face.vertices.len() < 3 {
            continue;
        }
        if let Ok(tris) = face_triangles(mesh, face) {
            for [a, b, c] in tris {
                if let (Some(&ia), Some(&ib), Some(&ic)) = (
                    vid_to_idx.get(&face.vertices[a]),
                    vid_to_idx.get(&face.vertices[b]),
                    vid_to_idx.get(&face.vertices[c]),
                ) {
                    triangles.push([ia, ib, ic]);
                }
            }
        } else {
            // Dirty/non-planar/corrupt face fallback: deterministic triangle fan over valid corners.
            let ring_len = face.hole_starts.first().map_or(face.vertices.len(), |&s| {
                (s as usize).min(face.vertices.len())
            });
            let valid_ring: Vec<usize> = face.vertices[..ring_len]
                .iter()
                .filter_map(|vid| vid_to_idx.get(vid).copied())
                .collect();
            if valid_ring.len() >= 3 {
                let v0 = valid_ring[0];
                for i in 1..valid_ring.len() - 1 {
                    triangles.push([v0, valid_ring[i], valid_ring[i + 1]]);
                }
            }
        }
    }

    Ok((positions, triangles))
}

// ============================================================================
// Vector Math Helpers
// ============================================================================

#[inline]
fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn add3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
fn scale3(v: [f64; 3], s: f64) -> [f64; 3] {
    [v[0] * s, v[1] * s, v[2] * s]
}

#[inline]
fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn cross3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[inline]
fn norm_sq3(v: [f64; 3]) -> f64 {
    dot3(v, v)
}

#[inline]
fn norm3(v: [f64; 3]) -> f64 {
    norm_sq3(v).sqrt()
}

#[inline]
fn box_point_dist_sq(lo: [f64; 3], hi: [f64; 3], p: [f64; 3]) -> f64 {
    let dx = (lo[0] - p[0]).max(p[0] - hi[0]).max(0.0);
    let dy = (lo[1] - p[1]).max(p[1] - hi[1]).max(0.0);
    let dz = (lo[2] - p[2]).max(p[2] - hi[2]).max(0.0);
    dx * dx + dy * dy + dz * dz
}

/// Exact Ericson (Real-Time Collision Detection, 5.1.5) closest point on triangle `(a, b, c)` to `p`.
#[inline]
fn closest_point_on_triangle(p: [f64; 3], a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> [f64; 3] {
    let ab = sub3(b, a);
    let ac = sub3(c, a);
    let ap = sub3(p, a);
    let d1 = dot3(ab, ap);
    let d2 = dot3(ac, ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }

    let bp = sub3(p, b);
    let d3 = dot3(ab, bp);
    let d4 = dot3(ac, bp);
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }

    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return add3(a, scale3(ab, v));
    }

    let cp = sub3(p, c);
    let d5 = dot3(ab, cp);
    let d6 = dot3(ac, cp);
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }

    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return add3(a, scale3(ac, w));
    }

    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return add3(b, scale3(sub3(c, b), w));
    }

    let denom = 1.0 / (va + vb + vc);
    let v = vb * denom;
    let w = vc * denom;
    add3(add3(a, scale3(ab, v)), scale3(ac, w))
}

/// Exact Van Oosterom–Strackee solid angle of triangle `(a, b, c)` seen from query point `p`.
#[inline]
fn solid_angle_triangle(p: [f64; 3], a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> f64 {
    let va = sub3(a, p);
    let vb = sub3(b, p);
    let vc = sub3(c, p);
    let la = norm3(va);
    let lb = norm3(vb);
    let lc = norm3(vc);
    if la <= 1e-18 || lb <= 1e-18 || lc <= 1e-18 {
        return 0.0;
    }
    let det = dot3(va, cross3(vb, vc));
    let denom = la * lb * lc + dot3(va, vb) * lc + dot3(vb, vc) * la + dot3(vc, va) * lb;
    2.0 * det.atan2(denom)
}

// ============================================================================
// Deterministic BVH with Exact Point-Triangle Distance & Hierarchical Dipole GWN
// ============================================================================

#[derive(Clone, Copy)]
struct SoupTri {
    a: [f64; 3],
    b: [f64; 3],
    c: [f64; 3],
    lo: [f64; 3],
    hi: [f64; 3],
    centroid: [f64; 3],
    area: f64,
    area_normal: [f64; 3],
}

struct BvhNode {
    lo: [f64; 3],
    hi: [f64; 3],
    /// Area-weighted centroid of all triangles in this subtree.
    dipole_center: [f64; 3],
    /// Integrated vector area `sum(0.5 * (b - a) × (c - a))` of all triangles in this subtree.
    dipole_area_normal: [f64; 3],
    /// Bounding sphere radius around `dipole_center` enclosing every vertex in this subtree.
    dipole_radius_sq_scaled: f64,
    /// When `count > 0`, leaf covering `tris[left_or_start .. left_or_start + count]`.
    /// When `count == 0`, internal node with children `left_or_start` and `right`.
    left_or_start: usize,
    right: usize,
    count: usize,
}

struct SoupBvh {
    tris: Vec<SoupTri>,
    nodes: Vec<BvhNode>,
}

impl SoupBvh {
    /// Accuracy opening ratio `beta = 2.3` for Barnes-Hut dipole GWN approximation:
    /// whenever `||p - c|| > 2.3 * R_node`, the 0th-order vector-area dipole is accurate to <0.5%
    /// while all near-surface nodes automatically descend to exact Van Oosterom–Strackee leaves.
    const DIPOLE_BETA_SQ: f64 = 2.3 * 2.3;

    fn build(mut tris: Vec<SoupTri>) -> Self {
        let mut nodes = Vec::with_capacity(tris.len().saturating_mul(2).max(1));
        if !tris.is_empty() {
            let len = tris.len();
            build_bvh_node(&mut tris, &mut nodes, 0, len);
        }
        Self { tris, nodes }
    }

    /// Exact unsigned Euclidean distance from `p` to the nearest triangle in the soup.
    #[inline]
    fn unsigned_distance(&self, p: [f64; 3]) -> f64 {
        if self.nodes.is_empty() {
            return f64::INFINITY;
        }
        let mut best_d2 = f64::INFINITY;
        let mut stack = [(0usize, 0.0_f64); 64];
        let mut sp = 0usize;
        let root_d2 = box_point_dist_sq(self.nodes[0].lo, self.nodes[0].hi, p);
        stack[sp] = (0, root_d2);
        sp += 1;

        while sp > 0 {
            sp -= 1;
            let (ni, node_d2) = stack[sp];
            if node_d2 >= best_d2 {
                continue;
            }
            let node = &self.nodes[ni];
            if node.count > 0 {
                for t in &self.tris[node.left_or_start..node.left_or_start + node.count] {
                    if box_point_dist_sq(t.lo, t.hi, p) >= best_d2 {
                        continue;
                    }
                    let q = closest_point_on_triangle(p, t.a, t.b, t.c);
                    let d2 = norm_sq3(sub3(p, q));
                    if d2 < best_d2 {
                        best_d2 = d2;
                    }
                }
            } else {
                let l = node.left_or_start;
                let r = node.right;
                let dl = box_point_dist_sq(self.nodes[l].lo, self.nodes[l].hi, p);
                let dr = box_point_dist_sq(self.nodes[r].lo, self.nodes[r].hi, p);
                // Push farther child first so nearer child is popped first (tightens `best_d2` fastest).
                if dl <= dr {
                    if dr < best_d2 && sp < stack.len() {
                        stack[sp] = (r, dr);
                        sp += 1;
                    }
                    if dl < best_d2 && sp < stack.len() {
                        stack[sp] = (l, dl);
                        sp += 1;
                    }
                } else {
                    if dl < best_d2 && sp < stack.len() {
                        stack[sp] = (l, dl);
                        sp += 1;
                    }
                    if dr < best_d2 && sp < stack.len() {
                        stack[sp] = (r, dr);
                        sp += 1;
                    }
                }
            }
        }
        best_d2.sqrt()
    }

    /// Hierarchical Barnes-Hut dipole + exact Van Oosterom–Strackee Generalized Winding Number.
    #[inline]
    fn generalized_winding_number(&self, p: [f64; 3]) -> f64 {
        if self.nodes.is_empty() {
            return 0.0;
        }
        let mut omega = 0.0_f64;
        let mut stack = [0usize; 64];
        let mut sp = 1usize;
        stack[0] = 0;

        while sp > 0 {
            sp -= 1;
            let node = &self.nodes[stack[sp]];
            let d = sub3(node.dipole_center, p);
            let r2 = norm_sq3(d);
            if node.count == 0 && r2 > node.dipole_radius_sq_scaled && r2 > 1e-24 {
                // Far-field 0th-order solid-angle dipole: `dot(c - p, N_sum) / ||c - p||^3`.
                omega += dot3(d, node.dipole_area_normal) / (r2 * r2.sqrt());
                continue;
            }
            if node.count > 0 {
                for t in &self.tris[node.left_or_start..node.left_or_start + node.count] {
                    omega += solid_angle_triangle(p, t.a, t.b, t.c);
                }
            } else {
                if sp + 2 <= stack.len() {
                    stack[sp] = node.right;
                    stack[sp + 1] = node.left_or_start;
                    sp += 2;
                } else {
                    // Fallback exact leaf traversal if tree depth exceeds stack (impossible for <=2^63 tris).
                    omega += self.gwn_recursive(node.left_or_start, p);
                    omega += self.gwn_recursive(node.right, p);
                }
            }
        }
        omega / (4.0 * std::f64::consts::PI)
    }

    fn gwn_recursive(&self, ni: usize, p: [f64; 3]) -> f64 {
        let node = &self.nodes[ni];
        let d = sub3(node.dipole_center, p);
        let r2 = norm_sq3(d);
        if node.count == 0 && r2 > node.dipole_radius_sq_scaled && r2 > 1e-24 {
            return dot3(d, node.dipole_area_normal) / (r2 * r2.sqrt());
        }
        if node.count > 0 {
            let mut sum = 0.0;
            for t in &self.tris[node.left_or_start..node.left_or_start + node.count] {
                sum += solid_angle_triangle(p, t.a, t.b, t.c);
            }
            sum
        } else {
            self.gwn_recursive(node.left_or_start, p) + self.gwn_recursive(node.right, p)
        }
    }
}

fn build_bvh_node(
    tris: &mut [SoupTri],
    nodes: &mut Vec<BvhNode>,
    start: usize,
    end: usize,
) -> usize {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    let mut area_sum = 0.0_f64;
    let mut weighted_c = [0.0_f64; 3];
    let mut area_normal = [0.0_f64; 3];

    for t in &tris[start..end] {
        for k in 0..3 {
            lo[k] = lo[k].min(t.lo[k]);
            hi[k] = hi[k].max(t.hi[k]);
            weighted_c[k] += t.centroid[k] * t.area;
            area_normal[k] += t.area_normal[k];
        }
        area_sum += t.area;
    }

    let dipole_center = if area_sum > 1e-18 {
        scale3(weighted_c, 1.0 / area_sum)
    } else {
        scale3(add3(lo, hi), 0.5)
    };
    let mut max_r2 = 0.0_f64;
    for t in &tris[start..end] {
        for v in [t.a, t.b, t.c] {
            max_r2 = max_r2.max(norm_sq3(sub3(v, dipole_center)));
        }
    }
    let dipole_radius_sq_scaled = max_r2 * SoupBvh::DIPOLE_BETA_SQ;

    let count = end - start;
    let node_idx = nodes.len();
    if count <= 8 {
        nodes.push(BvhNode {
            lo,
            hi,
            dipole_center,
            dipole_area_normal: area_normal,
            dipole_radius_sq_scaled,
            left_or_start: start,
            right: 0,
            count,
        });
        return node_idx;
    }

    let mut axis = 0usize;
    let mut max_ext = hi[0] - lo[0];
    for k in 1..3 {
        let ext = hi[k] - lo[k];
        if ext > max_ext {
            max_ext = ext;
            axis = k;
        }
    }

    let mid = start + count / 2;
    tris[start..end].sort_by(|a, b| {
        a.centroid[axis]
            .total_cmp(&b.centroid[axis])
            .then_with(|| a.centroid[0].total_cmp(&b.centroid[0]))
            .then_with(|| a.centroid[1].total_cmp(&b.centroid[1]))
            .then_with(|| a.centroid[2].total_cmp(&b.centroid[2]))
    });

    nodes.push(BvhNode {
        lo,
        hi,
        dipole_center,
        dipole_area_normal: area_normal,
        dipole_radius_sq_scaled,
        left_or_start: 0,
        right: 0,
        count: 0,
    });
    let left = build_bvh_node(tris, nodes, start, mid);
    let right = build_bvh_node(tris, nodes, mid, end);
    nodes[node_idx].left_or_start = left;
    nodes[node_idx].right = right;
    node_idx
}

// ============================================================================
// Signed Distance Field Evaluation (Shrinkwrap / Offset / Hollow Shell)
// ============================================================================

struct VoxelSdfField<'a> {
    bvh: &'a SoupBvh,
    offset: f64,
    shell_thickness: Option<f64>,
    winding_threshold: f64,
}

impl VoxelSdfField<'_> {
    #[inline]
    fn eval(&self, p: [f64; 3]) -> f64 {
        let dist = self.bvh.unsigned_distance(p);
        let sdf = if dist <= 1e-12 {
            0.0
        } else {
            let gwn = self.bvh.generalized_winding_number(p);
            if gwn > self.winding_threshold {
                -dist
            } else {
                dist
            }
        };
        let shifted = sdf - self.offset;
        match self.shell_thickness {
            Some(t) => shifted.abs() - 0.5 * t,
            None => shifted,
        }
    }

    #[inline]
    fn gradient(&self, p: [f64; 3], eps: f64) -> [f64; 3] {
        let inv = 0.5 / eps;
        [
            (self.eval([p[0] + eps, p[1], p[2]]) - self.eval([p[0] - eps, p[1], p[2]])) * inv,
            (self.eval([p[0], p[1] + eps, p[2]]) - self.eval([p[0], p[1] - eps, p[2]])) * inv,
            (self.eval([p[0], p[1], p[2] + eps]) - self.eval([p[0], p[1], p[2] - eps])) * inv,
        ]
    }
}

// ============================================================================
// 3D Scalar Grid Sampling & Watertight Kuhn 6-Tet Marching Tetrahedra
// ============================================================================

struct ScalarGrid {
    origin: [f64; 3],
    cell_size: f64,
    dims: [usize; 3],
    values: Vec<f64>,
}

impl ScalarGrid {
    #[inline]
    fn pos(&self, ix: usize, iy: usize, iz: usize) -> [f64; 3] {
        [
            self.origin[0] + ix as f64 * self.cell_size,
            self.origin[1] + iy as f64 * self.cell_size,
            self.origin[2] + iz as f64 * self.cell_size,
        ]
    }
}

fn sample_voxel_grid(
    field: &VoxelSdfField<'_>,
    aabb_min: [f64; 3],
    aabb_max: [f64; 3],
    resolution: usize,
) -> Result<ScalarGrid, ModelError> {
    let base_extent = sub3(aabb_max, aabb_min);
    let base_max = base_extent[0].max(base_extent[1]).max(base_extent[2]);
    if !base_max.is_finite() || base_max <= 1e-9 {
        return Err(invalid("voxel_remesh input bounding extent is degenerate"));
    }

    // Pad generously around positive outward expansion + half shell thickness + small breathing room.
    let outward_grow = field.offset.max(0.0) + field.shell_thickness.map_or(0.0, |t| 0.5 * t);
    let margin = outward_grow + base_max * 0.04;
    let lo = [
        aabb_min[0] - margin,
        aabb_min[1] - margin,
        aabb_min[2] - margin,
    ];
    let hi = [
        aabb_max[0] + margin,
        aabb_max[1] + margin,
        aabb_max[2] + margin,
    ];
    let extent = sub3(hi, lo);
    let max_extent = extent[0].max(extent[1]).max(extent[2]);

    let cell_size = max_extent / resolution as f64;
    const BOUNDARY_CELLS: usize = 2;

    let cells_x = ((extent[0] / cell_size).ceil() as usize).max(1) + 2 * BOUNDARY_CELLS;
    let cells_y = ((extent[1] / cell_size).ceil() as usize).max(1) + 2 * BOUNDARY_CELLS;
    let cells_z = ((extent[2] / cell_size).ceil() as usize).max(1) + 2 * BOUNDARY_CELLS;
    let nx = cells_x + 1;
    let ny = cells_y + 1;
    let nz = cells_z + 1;

    let origin = [
        0.5 * (lo[0] + hi[0]) - 0.5 * (cells_x as f64 * cell_size),
        0.5 * (lo[1] + hi[1]) - 0.5 * (cells_y as f64 * cell_size),
        0.5 * (lo[2] + hi[2]) - 0.5 * (cells_z as f64 * cell_size),
    ];

    let total = nx
        .checked_mul(ny)
        .and_then(|v| v.checked_mul(nz))
        .ok_or_else(|| unsupported("voxel_remesh grid size overflow"))?;
    if total > 4_000_000 {
        return Err(unsupported("voxel_remesh grid exceeds 4M voxel budget"));
    }

    let mut values = vec![0.0_f64; total];
    let slice_len = nx * ny;
    let boundary_min = cell_size;

    let eval_z_band = |z_start: usize, band: &mut [f64]| {
        let z_count = band.len() / slice_len;
        for lz in 0..z_count {
            let iz = z_start + lz;
            let z_boundary = iz == 0 || iz + 1 == nz;
            let z = origin[2] + iz as f64 * cell_size;
            for iy in 0..ny {
                let yz_boundary = z_boundary || iy == 0 || iy + 1 == ny;
                let y = origin[1] + iy as f64 * cell_size;
                let row_offset = (lz * ny + iy) * nx;
                for ix in 0..nx {
                    if yz_boundary || ix == 0 || ix + 1 == nx {
                        band[row_offset + ix] = boundary_min;
                        continue;
                    }
                    let x = origin[0] + ix as f64 * cell_size;
                    let mut v = field.eval([x, y, z]);
                    if v == 0.0 {
                        v = 1e-12;
                    }
                    band[row_offset + ix] = v;
                }
            }
        }
    };

    #[cfg(not(target_arch = "wasm32"))]
    {
        let workers = if nz >= 8 && total >= 2048 {
            std::thread::available_parallelism()
                .map_or(1, usize::from)
                .min(nz)
                .min(8)
        } else {
            1
        };
        if workers <= 1 {
            eval_z_band(0, &mut values);
        } else {
            let slices_per_worker = nz.div_ceil(workers);
            let chunk_len = slices_per_worker * slice_len;
            let mut chunks = values.chunks_mut(chunk_len).enumerate();
            if let Some((_, first_band)) = chunks.next() {
                std::thread::scope(|scope| {
                    let handles: Vec<_> = chunks
                        .map(|(band_idx, band)| {
                            let z_start = band_idx * slices_per_worker;
                            scope.spawn(move || eval_z_band(z_start, band))
                        })
                        .collect();
                    eval_z_band(0, first_band);
                    for handle in handles {
                        handle.join().expect("voxel_remesh grid worker panicked");
                    }
                });
            }
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        eval_z_band(0, &mut values);
    }

    Ok(ScalarGrid {
        origin,
        cell_size,
        dims: [nx, ny, nz],
        values,
    })
}

/// Positively-oriented (`det = +1`) Kuhn 6-tetrahedron cube decomposition.
/// Corner index: `dx | (dy << 1) | (dz << 2)`.
const KUHN_TETS: [[usize; 4]; 6] = [
    [0, 1, 3, 7],
    [0, 1, 7, 5],
    [0, 2, 6, 7],
    [0, 2, 7, 3],
    [0, 4, 5, 7],
    [0, 4, 7, 6],
];

/// Emit 0, 1, or 2 outward-oriented triangles for a positively-oriented tetrahedron `[0, 1, 2, 3]`,
/// given the 4-bit inside mask (`bit k == 1` iff `val[k] < 0.0`).
#[inline]
fn tet_case_triangles(mask: u8) -> (&'static [[(usize, usize); 3]], usize) {
    const EMPTY: &[[(usize, usize); 3]] = &[];
    const C01: &[[(usize, usize); 3]] = &[[(0, 1), (0, 2), (0, 3)]];
    const C02: &[[(usize, usize); 3]] = &[[(1, 0), (1, 3), (1, 2)]];
    const C03: &[[(usize, usize); 3]] = &[[(0, 2), (0, 3), (1, 3)], [(0, 2), (1, 3), (1, 2)]];
    const C04: &[[(usize, usize); 3]] = &[[(2, 0), (2, 1), (2, 3)]];
    const C05: &[[(usize, usize); 3]] = &[[(0, 3), (0, 1), (2, 1)], [(0, 3), (2, 1), (2, 3)]];
    const C06: &[[(usize, usize); 3]] = &[[(1, 0), (1, 3), (2, 3)], [(1, 0), (2, 3), (2, 0)]];
    const C07: &[[(usize, usize); 3]] = &[[(3, 0), (3, 1), (3, 2)]];
    const C08: &[[(usize, usize); 3]] = &[[(3, 0), (3, 2), (3, 1)]];
    const C09: &[[(usize, usize); 3]] = &[[(0, 1), (0, 2), (3, 2)], [(0, 1), (3, 2), (3, 1)]];
    const C10: &[[(usize, usize); 3]] = &[[(1, 2), (1, 0), (3, 0)], [(1, 2), (3, 0), (3, 2)]];
    const C11: &[[(usize, usize); 3]] = &[[(2, 0), (2, 3), (2, 1)]];
    const C12: &[[(usize, usize); 3]] = &[[(2, 0), (2, 1), (3, 1)], [(2, 0), (3, 1), (3, 0)]];
    const C13: &[[(usize, usize); 3]] = &[[(1, 0), (1, 2), (1, 3)]];
    const C14: &[[(usize, usize); 3]] = &[[(0, 1), (0, 3), (0, 2)]];

    match mask {
        1 => (C01, 1),
        2 => (C02, 1),
        3 => (C03, 2),
        4 => (C04, 1),
        5 => (C05, 2),
        6 => (C06, 2),
        7 => (C07, 1),
        8 => (C08, 1),
        9 => (C09, 2),
        10 => (C10, 2),
        11 => (C11, 1),
        12 => (C12, 2),
        13 => (C13, 1),
        14 => (C14, 1),
        _ => (EMPTY, 0),
    }
}

fn extract_marching_tetrahedra(grid: &ScalarGrid) -> (Vec<[f64; 3]>, Vec<[usize; 3]>) {
    let [nx, ny, nz] = grid.dims;
    // 2-slice rolling flat edge table for O(1) deterministic edge welding across cells.
    // Every forward edge in `KUHN_TETS` has `(dx, dy, dz)` in `{0, 1}^3 \ {(0,0,0)}` (7 slots).
    const EDGE_SLOTS: usize = 7;
    let slice_edges = nx * ny * EDGE_SLOTS;
    let mut cur_slice = vec![u32::MAX; slice_edges];
    let mut next_slice = vec![u32::MAX; slice_edges];

    let mut positions: Vec<[f64; 3]> = Vec::new();
    let mut triangles: Vec<[usize; 3]> = Vec::new();

    // Clamp crossing parameter away from 0 and 1 to eliminate microscopic slivers while keeping
    // 100% exact Kuhn 2-manifold topology.
    const T_MIN: f64 = 0.22;
    const T_MAX: f64 = 0.78;

    for iz in 0..nz - 1 {
        if iz > 0 {
            std::mem::swap(&mut cur_slice, &mut next_slice);
            next_slice.fill(u32::MAX);
        }
        let z0_base = iz * ny * nx;
        let z1_base = (iz + 1) * ny * nx;

        for iy in 0..ny - 1 {
            let y0 = iy * nx;
            let y1 = (iy + 1) * nx;
            for ix in 0..nx - 1 {
                let c0 = z0_base + y0 + ix;
                let c1 = c0 + 1;
                let c2 = z0_base + y1 + ix;
                let c3 = c2 + 1;
                let c4 = z1_base + y0 + ix;
                let c5 = c4 + 1;
                let c6 = z1_base + y1 + ix;
                let c7 = c6 + 1;

                let corner_val = [
                    grid.values[c0],
                    grid.values[c1],
                    grid.values[c2],
                    grid.values[c3],
                    grid.values[c4],
                    grid.values[c5],
                    grid.values[c6],
                    grid.values[c7],
                ];

                let mut inside_bits = 0u8;
                for (c, &v) in corner_val.iter().enumerate() {
                    if v < 0.0 {
                        inside_bits |= 1u8 << c;
                    }
                }
                if inside_bits == 0 || inside_bits == 0xFF {
                    continue;
                }

                let corner_pos = [
                    grid.pos(ix, iy, iz),
                    grid.pos(ix + 1, iy, iz),
                    grid.pos(ix, iy + 1, iz),
                    grid.pos(ix + 1, iy + 1, iz),
                    grid.pos(ix, iy, iz + 1),
                    grid.pos(ix + 1, iy, iz + 1),
                    grid.pos(ix, iy + 1, iz + 1),
                    grid.pos(ix + 1, iy + 1, iz + 1),
                ];

                for tet in &KUHN_TETS {
                    let mut mask = 0u8;
                    for (local_i, &c) in tet.iter().enumerate() {
                        if (inside_bits & (1u8 << c)) != 0 {
                            mask |= 1u8 << local_i;
                        }
                    }
                    let (tris, count) = tet_case_triangles(mask);
                    for tri_edges in &tris[..count] {
                        let mut verts = [0usize; 3];
                        for (k, &(ea, eb)) in tri_edges.iter().enumerate() {
                            let ca_raw = tet[ea];
                            let cb_raw = tet[eb];
                            let (ca, cb) = if ca_raw < cb_raw {
                                (ca_raw, cb_raw)
                            } else {
                                (cb_raw, ca_raw)
                            };
                            let ax = ix + (ca & 1);
                            let ay = iy + ((ca >> 1) & 1);
                            let az = (ca >> 2) & 1;
                            let ddx = (cb & 1) - (ca & 1);
                            let ddy = ((cb >> 1) & 1) - ((ca >> 1) & 1);
                            let ddz = ((cb >> 2) & 1) - az;
                            let slot = (ddx | (ddy << 1) | (ddz << 2)) - 1;
                            let table_idx = (ay * nx + ax) * EDGE_SLOTS + slot;
                            let entry = if az == 0 {
                                &mut cur_slice[table_idx]
                            } else {
                                &mut next_slice[table_idx]
                            };
                            verts[k] = if *entry != u32::MAX {
                                *entry as usize
                            } else {
                                let pa = corner_pos[ca];
                                let va = corner_val[ca];
                                let pb = corner_pos[cb];
                                let vb = corner_val[cb];
                                let denom = va - vb;
                                let raw_t = if denom.abs() > 1e-18 { va / denom } else { 0.5 };
                                let t = raw_t.clamp(T_MIN, T_MAX);
                                let pos = [
                                    pa[0] + (pb[0] - pa[0]) * t,
                                    pa[1] + (pb[1] - pa[1]) * t,
                                    pa[2] + (pb[2] - pa[2]) * t,
                                ];
                                let idx = positions.len();
                                positions.push(pos);
                                *entry = idx as u32;
                                idx
                            };
                        }
                        triangles.push(verts);
                    }
                }
            }
        }
    }

    (positions, triangles)
}

// ============================================================================
// Guarded Taubin Smoothing, Damped Newton Projection & PolyMesh Validation
// ============================================================================

fn build_adjacency(v_count: usize, triangles: &[[usize; 3]]) -> Vec<Vec<usize>> {
    let mut adj: Vec<Vec<usize>> = (0..v_count).map(|_| Vec::with_capacity(8)).collect();
    for &[a, b, c] in triangles {
        adj[a].push(b);
        adj[a].push(c);
        adj[b].push(a);
        adj[b].push(c);
        adj[c].push(a);
        adj[c].push(b);
    }
    for nb in &mut adj {
        nb.sort_unstable();
        nb.dedup();
    }
    adj
}

fn taubin_smooth(positions: &mut [[f64; 3]], neighbors: &[Vec<usize>], iterations: usize) {
    if iterations == 0 || positions.is_empty() {
        return;
    }
    const LAMBDA: f64 = 0.42;
    const MU: f64 = -0.43;
    let mut scratch = vec![[0.0_f64; 3]; positions.len()];
    for _ in 0..iterations {
        for &factor in &[LAMBDA, MU] {
            for (i, dst) in scratch.iter_mut().enumerate() {
                let nb = &neighbors[i];
                if nb.is_empty() {
                    *dst = positions[i];
                    continue;
                }
                let mut avg = [0.0_f64; 3];
                for &j in nb {
                    avg[0] += positions[j][0];
                    avg[1] += positions[j][1];
                    avg[2] += positions[j][2];
                }
                let inv = 1.0 / nb.len() as f64;
                let p = positions[i];
                *dst = [
                    p[0] + factor * (avg[0] * inv - p[0]),
                    p[1] + factor * (avg[1] * inv - p[1]),
                    p[2] + factor * (avg[2] * inv - p[2]),
                ];
            }
            positions.copy_from_slice(&scratch);
        }
    }
}

fn project_vertices_to_surface(
    positions: &mut [[f64; 3]],
    field: &VoxelSdfField<'_>,
    cell_size: f64,
    steps: usize,
) {
    let eps = (cell_size * 0.15).max(1e-5);
    let max_step = cell_size * 0.30;

    let project_slice = |slice: &mut [[f64; 3]]| {
        for p in slice.iter_mut() {
            for _ in 0..steps {
                let f = field.eval(*p);
                if !f.is_finite() || f.abs() <= cell_size * 1e-4 {
                    break;
                }
                let g = field.gradient(*p, eps);
                let g2 = norm_sq3(g);
                if !g2.is_finite() || g2 <= 1e-18 {
                    break;
                }
                let mut dp = scale3(g, -f / g2);
                let step_len = norm3(dp);
                if step_len > max_step {
                    dp = scale3(dp, max_step / step_len);
                }
                *p = add3(*p, dp);
            }
        }
    };

    #[cfg(not(target_arch = "wasm32"))]
    {
        let workers = if positions.len() >= 1024 {
            std::thread::available_parallelism()
                .map_or(1, usize::from)
                .min(8)
        } else {
            1
        };
        if workers <= 1 {
            project_slice(positions);
        } else {
            let chunk_size = positions.len().div_ceil(workers);
            std::thread::scope(|scope| {
                let mut chunks = positions.chunks_mut(chunk_size);
                if let Some(first) = chunks.next() {
                    let handles: Vec<_> = chunks
                        .map(|chunk| scope.spawn(move || project_slice(chunk)))
                        .collect();
                    project_slice(first);
                    for h in handles {
                        h.join().expect("voxel_remesh projection worker panicked");
                    }
                }
            });
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        project_slice(positions);
    }
}

fn triangles_well_conditioned(
    raw_positions: &[[f64; 3]],
    candidate_positions: &[[f64; 3]],
    triangles: &[[usize; 3]],
    min_area: f64,
) -> bool {
    for &[a, b, c] in triangles {
        let rn = cross3(
            sub3(raw_positions[b], raw_positions[a]),
            sub3(raw_positions[c], raw_positions[a]),
        );
        let cn = cross3(
            sub3(candidate_positions[b], candidate_positions[a]),
            sub3(candidate_positions[c], candidate_positions[a]),
        );
        let cn_len = norm3(cn);
        if !cn_len.is_finite() || cn_len < 2.0 * min_area {
            return false;
        }
        if dot3(rn, cn) <= 0.0 {
            return false;
        }
    }
    true
}

fn refine_and_validate_mesh(
    field: &VoxelSdfField<'_>,
    raw_positions: &[[f64; 3]],
    triangles: &[[usize; 3]],
    cell_size: f64,
    smooth_iterations: usize,
    project_to_surface: bool,
) -> Result<(PolyMesh, bool), ModelError> {
    let min_area = (cell_size * cell_size) * 1e-6;
    let neighbors = if smooth_iterations > 0 {
        Some(build_adjacency(raw_positions.len(), triangles))
    } else {
        None
    };

    // Candidate 1: Taubin smoothed + damped Newton projected onto exact target isosurface.
    if project_to_surface {
        let mut cand = raw_positions.to_vec();
        if let Some(ref adj) = neighbors {
            taubin_smooth(&mut cand, adj, smooth_iterations);
        }
        project_vertices_to_surface(&mut cand, field, cell_size, 3);
        if triangles_well_conditioned(raw_positions, &cand, triangles, min_area)
            && let Ok(mesh) = build_and_verify_polymesh(&cand, triangles)
        {
            return Ok((mesh, true));
        }
    }

    // Candidate 2: Taubin smoothed without projection (when sharp corners prevented projection).
    if let Some(ref adj) = neighbors {
        let mut cand = raw_positions.to_vec();
        taubin_smooth(&mut cand, adj, smooth_iterations);
        if triangles_well_conditioned(raw_positions, &cand, triangles, min_area)
            && let Ok(mesh) = build_and_verify_polymesh(&cand, triangles)
        {
            return Ok((mesh, false));
        }
    }

    // Candidate 3: Guaranteed watertight raw Kuhn 6-tet Marching Tetrahedra surface.
    let mesh = build_and_verify_polymesh(raw_positions, triangles)?;
    Ok((mesh, false))
}

fn build_and_verify_polymesh(
    positions: &[[f64; 3]],
    triangles: &[[usize; 3]],
) -> Result<PolyMesh, ModelError> {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in positions {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let span = [
        (hi[0] - lo[0]).max(1e-6),
        (hi[1] - lo[1]).max(1e-6),
        (hi[2] - lo[2]).max(1e-6),
    ];

    let mut mesh = PolyMesh::default();
    let mut vids = Vec::with_capacity(positions.len());
    for &p in positions {
        vids.push(add_vertex(
            &mut mesh,
            [p[0] as f32, p[1] as f32, p[2] as f32],
        )?);
    }

    for &[a, b, c] in triangles {
        let pa = positions[a];
        let pb = positions[b];
        let pc = positions[c];
        let n = cross3(sub3(pb, pa), sub3(pc, pa));
        let ax = n[0].abs();
        let ay = n[1].abs();
        let az = n[2].abs();

        let project_uv = |p: [f64; 3]| -> [f32; 2] {
            let (u, v) = if az >= ax && az >= ay {
                ((p[0] - lo[0]) / span[0], (p[1] - lo[1]) / span[1])
            } else if ay >= ax {
                ((p[0] - lo[0]) / span[0], (p[2] - lo[2]) / span[2])
            } else {
                ((p[1] - lo[1]) / span[1], (p[2] - lo[2]) / span[2])
            };
            [u as f32, v as f32]
        };

        add_face(
            &mut mesh,
            vec![vids[a], vids[b], vids[c]],
            vec![project_uv(pa), project_uv(pb), project_uv(pc)],
            0,
        )?;
    }

    rebuild_edges(&mut mesh)?;
    validate(&mesh)?;
    let hits = spatial::check_intersections(&mesh)?;
    if !hits.is_empty() {
        return Err(invalid("voxel_remesh candidate has self-intersections"));
    }
    solid_orientation::certify(&mesh)?;
    Ok(mesh)
}
