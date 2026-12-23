//! Subdivision Multiresolution Sculpting & Displacement-to-Normal Baking (`MultiresMesh`).
//!
//! Maintains a low-poly base cage (`level0`) plus per-level **local tangent-space**
//! displacement vectors `(dt, db, dn)` at Catmull-Clark subdivision levels `1..=max_level`
//! (`max_level` in `1..=3`). Because fine sculpt details live in local `(T, B, N)` frames
//! anchored to the smooth subdivided base surface at each level:
//!
//! - Sculpting at level 2 or 3 adds high-frequency organic detail without altering the base cage.
//! - Coarse base-cage edits (`apply_coarse_edit`) automatically carry and rotate all fine
//!   high-resolution details smoothly along the deformed surface!
//! - `bake_multires_maps` transfers level-`max_level` sculpted detail onto level-0's UV0 layout
//!   as crisp tangent-space normal, signed height/displacement, and AO PNG maps.
//!
//! `#![forbid(unsafe_code)]`, deterministic (`BTreeMap`/`BTreeSet`), zero new dependencies,
//! and `wasm32-unknown-unknown` compatible.

use super::bake::{ExtendedBakeOptions, HighPolySource, bake_extended_maps};
use super::uv::{SmartUvOptions, smart_unwrap_and_pack};
use crate::{
    FaceId, FaceShading, ModelError, PolyFace, PolyMesh, QuadDiagonal, VertexId, cross, dot,
    invalid, key, rebuild_edges_with_boundary, validate,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Maximum supported Catmull-Clark multiresolution subdivision depth (`3` = 64× faces).
pub const MAX_MULTIRES_LEVELS: usize = 3;

/// Supported multiresolution sculpt brush archetypes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MultiresBrushKind {
    /// Displace vertices outward (positive strength) or inward (negative) along surface normal.
    Inflate,
    /// Pinch vertices toward the stroke center while indenting along `-N` to form sharp creases.
    Crease,
    /// Project vertices smoothly toward the local average plane at `center`.
    Flatten,
    /// Laplacian tangent-preserving smoothing of sculpted surface detail.
    Smooth,
    /// Translate vertices inside `radius` by an explicit world-space `grab_delta`.
    Grab,
    /// Procedural 3D multi-octave noise displacement along vertex normals inside `radius`.
    Noise,
}

/// Sculpt stroke specification applied to a [`MultiresMesh`] level via [`MultiresMesh::apply_sculpt_brush`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct MultiresBrushOp {
    pub kind: MultiresBrushKind,
    /// World-space brush center `[x, y, z]`.
    pub center: [f32; 3],
    /// Falloff influence radius in world units (`> 0.0`).
    pub radius: f32,
    /// Signed displacement amplitude or blend strength (`-10.0..=10.0`).
    pub strength: f32,
    /// Optional world-space translation delta for [`MultiresBrushKind::Grab`].
    pub grab_delta: [f32; 3],
    /// Spatial frequency for [`MultiresBrushKind::Noise`] (default `6.0`).
    pub noise_frequency: f32,
    /// Deterministic seed for [`MultiresBrushKind::Noise`] (default `42`).
    pub noise_seed: u32,
    /// Mirror stroke symmetrically across `X = 0` when `true`.
    pub symmetry_x: bool,
}

impl Default for MultiresBrushOp {
    fn default() -> Self {
        Self {
            kind: MultiresBrushKind::Inflate,
            center: [0.0, 0.0, 0.0],
            radius: 0.35,
            strength: 0.05,
            grab_delta: [0.0, 0.0, 0.0],
            noise_frequency: 6.0,
            noise_seed: 42,
            symmetry_x: false,
        }
    }
}

/// Statistics returned by [`MultiresMesh::apply_sculpt_brush`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct MultiresSculptStats {
    pub level: usize,
    pub total_vertices: usize,
    pub affected_vertices: usize,
    pub max_displacement: f32,
    pub mean_displacement: f32,
}

/// Baked normal, signed height/displacement, and AO PNG maps transferred from `max_level`
/// sculpted geometry onto level-0's UV0 layout.
#[derive(Clone, Debug, PartialEq)]
pub struct MultiresBakedMaps {
    pub resolution: u32,
    pub normal_png: Vec<u8>,
    pub height_png: Vec<u8>,
    pub ao_png: Vec<u8>,
    pub normal_rgb: Vec<u8>,
    pub height_gray: Vec<u8>,
    pub ao_gray: Vec<u8>,
    pub coverage: f32,
    pub hit_rate: f32,
    pub mean_ao: f32,
}

/// Hierarchical Catmull-Clark multiresolution sculpting mesh storing per-level tangent-space
/// displacement vectors over a coarse base cage (`level0`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct MultiresMesh {
    pub level0: PolyMesh,
    pub max_level: usize,
    /// Per-level tangent-space displacements `(dt, db, dn)` indexed by `level - 1` (`0..max_level`).
    pub level_deltas: Vec<BTreeMap<VertexId, [f32; 3]>>,
}

#[inline]
fn add3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn scale3(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

#[inline]
fn normalize3(v: [f64; 3]) -> Option<[f64; 3]> {
    let l = dot(v, v).sqrt();
    if l > 1e-12 && l.is_finite() {
        Some([v[0] / l, v[1] / l, v[2] / l])
    } else {
        None
    }
}

/// Deterministic smoothstep falloff in `[0, 1]` (`1` at `r = 0`, `0` at `r >= radius`).
#[inline]
fn smooth_falloff(dist: f64, radius: f64) -> f64 {
    if dist >= radius || radius <= 1e-12 {
        return 0.0;
    }
    let t = 1.0 - (dist / radius);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn hash3_f64(ix: i32, iy: i32, iz: i32, seed: u32) -> f64 {
    let mut h = (ix as u32).wrapping_mul(374_761_393)
        ^ (iy as u32).wrapping_mul(668_265_263)
        ^ (iz as u32).wrapping_mul(2_147_483_647)
        ^ seed.wrapping_mul(1_597_334_677);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^= h >> 16;
    f64::from(h & 0x00FF_FFFF) / 16_777_216.0
}

fn value_noise_3d(p: [f64; 3], seed: u32) -> f64 {
    let ix = p[0].floor() as i32;
    let iy = p[1].floor() as i32;
    let iz = p[2].floor() as i32;
    let fx = p[0] - f64::from(ix);
    let fy = p[1] - f64::from(iy);
    let fz = p[2] - f64::from(iz);
    let fade = |t: f64| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let u = fade(fx);
    let v = fade(fy);
    let w = fade(fz);
    let lerp = |a: f64, b: f64, t: f64| a + (b - a) * t;

    let c000 = hash3_f64(ix, iy, iz, seed);
    let c100 = hash3_f64(ix + 1, iy, iz, seed);
    let c010 = hash3_f64(ix, iy + 1, iz, seed);
    let c110 = hash3_f64(ix + 1, iy + 1, iz, seed);
    let c001 = hash3_f64(ix, iy, iz + 1, seed);
    let c101 = hash3_f64(ix + 1, iy, iz + 1, seed);
    let c011 = hash3_f64(ix, iy + 1, iz + 1, seed);
    let c111 = hash3_f64(ix + 1, iy + 1, iz + 1, seed);

    let x00 = lerp(c000, c100, u);
    let x10 = lerp(c010, c110, u);
    let x01 = lerp(c001, c101, u);
    let x11 = lerp(c011, c111, u);
    lerp(lerp(x00, x10, v), lerp(x01, x11, v), w)
}

fn fbm_signed_3d(p: [f64; 3], seed: u32) -> f64 {
    let n0 = value_noise_3d(p, seed) * 2.0 - 1.0;
    let n1 = value_noise_3d(scale3(p, 2.03), seed.wrapping_add(1013)) * 2.0 - 1.0;
    let n2 = value_noise_3d(scale3(p, 4.11), seed.wrapping_add(2027)) * 2.0 - 1.0;
    (n0 * 0.57 + n1 * 0.29 + n2 * 0.14).clamp(-1.0, 1.0)
}

/// Deterministic single-level Catmull-Clark subdivision step producing a pure-quad `PolyMesh`
/// with stable topology-driven `VertexId` numbering and smooth UV0 interpolation.
pub fn catmull_clark_step(mesh: &PolyMesh) -> Result<PolyMesh, ModelError> {
    if mesh.faces.is_empty() || mesh.vertices.is_empty() {
        return Err(invalid("catmull_clark_step requires a non-empty mesh"));
    }

    // 1. Face centroids and incident-face / edge topology tables.
    let mut face_points: BTreeMap<FaceId, [f64; 3]> = BTreeMap::new();
    let mut face_uv_centers: BTreeMap<FaceId, [f32; 2]> = BTreeMap::new();
    let mut edge_faces: BTreeMap<[VertexId; 2], Vec<FaceId>> = BTreeMap::new();
    let mut vert_faces: BTreeMap<VertexId, Vec<FaceId>> = BTreeMap::new();
    let mut vert_edges: BTreeMap<VertexId, Vec<[VertexId; 2]>> = BTreeMap::new();

    for (&fid, face) in &mesh.faces {
        if !face.hole_starts.is_empty() {
            return Err(invalid(
                "multires Catmull-Clark subdivision does not support holed polygon faces; triangulate first",
            ));
        }
        let n = face.vertices.len();
        if n < 3 {
            return Err(invalid("face has fewer than 3 vertices"));
        }
        let mut c = [0.0_f64; 3];
        let mut uv_c = [0.0_f64; 2];
        for i in 0..n {
            let v = face.vertices[i];
            let p = mesh
                .vertices
                .get(&v)
                .ok_or_else(|| invalid("face references missing vertex"))?;
            c[0] += f64::from(p[0]);
            c[1] += f64::from(p[1]);
            c[2] += f64::from(p[2]);
            let uv = face.corner_uvs.get(i).copied().unwrap_or([0.0, 0.0]);
            uv_c[0] += f64::from(uv[0]);
            uv_c[1] += f64::from(uv[1]);

            vert_faces.entry(v).or_default().push(fid);
            let next = face.vertices[(i + 1) % n];
            let ek = key([v, next]);
            edge_faces.entry(ek).or_default().push(fid);
        }
        let inv_n = 1.0 / (n as f64);
        face_points.insert(fid, [c[0] * inv_n, c[1] * inv_n, c[2] * inv_n]);
        face_uv_centers.insert(fid, [(uv_c[0] * inv_n) as f32, (uv_c[1] * inv_n) as f32]);
    }

    for &ek in edge_faces.keys() {
        vert_edges.entry(ek[0]).or_default().push(ek);
        vert_edges.entry(ek[1]).or_default().push(ek);
    }

    let mut edge_crease: BTreeMap<[VertexId; 2], f32> = BTreeMap::new();
    let mut edge_seam: BTreeMap<[VertexId; 2], bool> = BTreeMap::new();
    for edge in mesh.edges.values() {
        let ek = key(edge.vertices);
        edge_crease.insert(ek, edge.crease);
        edge_seam.insert(ek, edge.seam);
    }

    // 2. Deterministic VertexId allocation:
    //    - Updated original vertices first (ordered by original VertexId)
    //    - Edge points second (ordered by undirected [v_lo, v_hi])
    //    - Face points third (ordered by original FaceId)
    let mut out = PolyMesh::default();
    let mut next_id = 1u64;
    let mut alloc_vid = || -> VertexId {
        let id = VertexId(next_id);
        next_id += 1;
        id
    };

    // Compute updated original vertex positions.
    let mut orig_vid_map: BTreeMap<VertexId, VertexId> = BTreeMap::new();
    for (&vid, &orig_p) in &mesh.vertices {
        let p = orig_p.map(f64::from);
        let inc_edges = vert_edges.get(&vid).map(Vec::as_slice).unwrap_or(&[]);
        let inc_faces = vert_faces.get(&vid).map(Vec::as_slice).unwrap_or(&[]);

        let boundary_nbrs: Vec<[f64; 3]> = inc_edges
            .iter()
            .filter(|ek| edge_faces.get(*ek).is_some_and(|fs| fs.len() == 1))
            .filter_map(|ek| {
                let other = if ek[0] == vid { ek[1] } else { ek[0] };
                mesh.vertices.get(&other).map(|q| q.map(f64::from))
            })
            .collect();

        let crease_nbrs: Vec<[f64; 3]> = inc_edges
            .iter()
            .filter(|ek| edge_crease.get(*ek).copied().unwrap_or(0.0) >= 0.99)
            .filter_map(|ek| {
                let other = if ek[0] == vid { ek[1] } else { ek[0] };
                mesh.vertices.get(&other).map(|q| q.map(f64::from))
            })
            .collect();

        let new_p = if boundary_nbrs.len() == 2 {
            // Smooth boundary rule: (v_prev + 6*v + v_next) / 8
            scale3(
                add3(add3(boundary_nbrs[0], boundary_nbrs[1]), scale3(p, 6.0)),
                0.125,
            )
        } else if !boundary_nbrs.is_empty() || crease_nbrs.len() >= 3 {
            // Sharp corner vertex stays pinned.
            p
        } else if crease_nbrs.len() == 2 {
            // Crease curve rule: (v_prev + 6*v + v_next) / 8
            scale3(
                add3(add3(crease_nbrs[0], crease_nbrs[1]), scale3(p, 6.0)),
                0.125,
            )
        } else if inc_faces.len() >= 3 && inc_edges.len() == inc_faces.len() {
            // Standard interior Catmull-Clark rule: (Q + 2R + (n - 3)P) / n
            let n = inc_faces.len() as f64;
            let mut q_sum = [0.0_f64; 3];
            for fid in inc_faces {
                q_sum = add3(q_sum, face_points[fid]);
            }
            let q = scale3(q_sum, 1.0 / n);

            let mut r_sum = [0.0_f64; 3];
            for ek in inc_edges {
                let pa = mesh.vertices[&ek[0]].map(f64::from);
                let pb = mesh.vertices[&ek[1]].map(f64::from);
                r_sum = add3(r_sum, scale3(add3(pa, pb), 0.5));
            }
            let r = scale3(r_sum, 1.0 / n);

            scale3(add3(add3(q, scale3(r, 2.0)), scale3(p, n - 3.0)), 1.0 / n)
        } else {
            p
        };

        let nvid = alloc_vid();
        out.vertices
            .insert(nvid, [new_p[0] as f32, new_p[1] as f32, new_p[2] as f32]);
        orig_vid_map.insert(vid, nvid);
    }

    // Compute edge points.
    let mut edge_vid_map: BTreeMap<[VertexId; 2], VertexId> = BTreeMap::new();
    for (&ek, owners) in &edge_faces {
        let pa = mesh.vertices[&ek[0]].map(f64::from);
        let pb = mesh.vertices[&ek[1]].map(f64::from);
        let is_sharp = edge_crease.get(&ek).copied().unwrap_or(0.0) >= 0.99;
        let ep = if owners.len() == 2 && !is_sharp {
            let f0 = face_points[&owners[0]];
            let f1 = face_points[&owners[1]];
            scale3(add3(add3(pa, pb), add3(f0, f1)), 0.25)
        } else {
            scale3(add3(pa, pb), 0.5)
        };
        let evid = alloc_vid();
        out.vertices
            .insert(evid, [ep[0] as f32, ep[1] as f32, ep[2] as f32]);
        edge_vid_map.insert(ek, evid);
    }

    // Insert face points.
    let mut face_vid_map: BTreeMap<FaceId, VertexId> = BTreeMap::new();
    for (&fid, &fp) in &face_points {
        let fvid = alloc_vid();
        out.vertices
            .insert(fvid, [fp[0] as f32, fp[1] as f32, fp[2] as f32]);
        face_vid_map.insert(fid, fvid);
    }

    // 3. Emit child quads with smooth bilinear UV0 interpolation and declared quad diagonals.
    //    Vertices, faces, and edges share one global persistent ID namespace (`out.next_id`).
    for (&fid, face) in &mesh.faces {
        let n = face.vertices.len();
        let f_vid = face_vid_map[&fid];
        let uv_center = face_uv_centers[&fid];
        for i in 0..n {
            let v_curr = face.vertices[i];
            let v_next = face.vertices[(i + 1) % n];
            let v_prev = face.vertices[(i + n - 1) % n];

            let uv_curr = face.corner_uvs.get(i).copied().unwrap_or([0.0, 0.0]);
            let uv_next = face
                .corner_uvs
                .get((i + 1) % n)
                .copied()
                .unwrap_or([0.0, 0.0]);
            let uv_prev = face
                .corner_uvs
                .get((i + n - 1) % n)
                .copied()
                .unwrap_or([0.0, 0.0]);
            let uv_e_next = [
                0.5 * (uv_curr[0] + uv_next[0]),
                0.5 * (uv_curr[1] + uv_next[1]),
            ];
            let uv_e_prev = [
                0.5 * (uv_curr[0] + uv_prev[0]),
                0.5 * (uv_curr[1] + uv_prev[1]),
            ];

            let q_verts = vec![
                orig_vid_map[&v_curr],
                edge_vid_map[&key([v_curr, v_next])],
                f_vid,
                edge_vid_map[&key([v_prev, v_curr])],
            ];
            let diag = choose_quad_diagonal(&out.vertices, &q_verts);
            let child_fid = FaceId(next_id);
            next_id += 1;
            out.faces.insert(
                child_fid,
                PolyFace {
                    vertices: q_verts,
                    hole_starts: Vec::new(),
                    hole_names: Vec::new(),
                    material: face.material,
                    shading: FaceShading::Smooth,
                    corner_uvs: vec![uv_curr, uv_e_next, uv_center, uv_e_prev],
                    quad_diagonal: Some(diag),
                },
            );
        }
    }

    out.next_id = next_id;
    rebuild_edges_with_boundary(&mut out)?;

    // Propagate seam/crease attributes onto split child edges.
    for (&ek, &evid) in &edge_vid_map {
        let seam = edge_seam.get(&ek).copied().unwrap_or(false);
        let crease = edge_crease.get(&ek).copied().unwrap_or(0.0);
        if !seam && crease == 0.0 {
            continue;
        }
        let sub_a = key([orig_vid_map[&ek[0]], evid]);
        let sub_b = key([orig_vid_map[&ek[1]], evid]);
        for out_edge in out.edges.values_mut() {
            let ok = key(out_edge.vertices);
            if ok == sub_a || ok == sub_b {
                out_edge.seam |= seam;
                out_edge.crease = out_edge.crease.max(crease);
            }
        }
    }

    Ok(out)
}

/// Choose the better diagonal (`ZeroTwo` vs `OneThree`) for a subdivided quad so neither child
/// triangle degenerates or folds sharply.
fn choose_quad_diagonal(
    vertices: &BTreeMap<VertexId, [f32; 3]>,
    quad: &[VertexId],
) -> QuadDiagonal {
    let p0 = vertices[&quad[0]].map(f64::from);
    let p1 = vertices[&quad[1]].map(f64::from);
    let p2 = vertices[&quad[2]].map(f64::from);
    let p3 = vertices[&quad[3]].map(f64::from);
    let d02 = dot(sub3(p2, p0), sub3(p2, p0));
    let d13 = dot(sub3(p3, p1), sub3(p3, p1));
    if d02 <= d13 {
        QuadDiagonal::ZeroTwo
    } else {
        QuadDiagonal::OneThree
    }
}

/// Compute a deterministic right-handed orthonormal local tangent frame `(T, B, N)` for every
/// vertex of `mesh`. Because `T` is anchored to the vertex's canonical minimum-ID incident edge,
/// local frames automatically rotate coherently when the base cage is deformed.
fn compute_vertex_tangent_frames(mesh: &PolyMesh) -> BTreeMap<VertexId, [[f64; 3]; 3]> {
    let mut normals: BTreeMap<VertexId, [f64; 3]> = BTreeMap::new();
    let mut first_nbr: BTreeMap<VertexId, VertexId> = BTreeMap::new();

    for face in mesh.faces.values() {
        let n = face.vertices.len();
        if n < 3 {
            continue;
        }
        for i in 0..n {
            let va = face.vertices[i];
            let vb = face.vertices[(i + 1) % n];
            first_nbr
                .entry(va)
                .and_modify(|cur| {
                    if vb < *cur {
                        *cur = vb;
                    }
                })
                .or_insert(vb);
            first_nbr
                .entry(vb)
                .and_modify(|cur| {
                    if va < *cur {
                        *cur = va;
                    }
                })
                .or_insert(va);
        }
        let Some(&p0_raw) = mesh.vertices.get(&face.vertices[0]) else {
            continue;
        };
        let p0 = p0_raw.map(f64::from);
        for i in 1..(n - 1) {
            let (Some(&p1_raw), Some(&p2_raw)) = (
                mesh.vertices.get(&face.vertices[i]),
                mesh.vertices.get(&face.vertices[i + 1]),
            ) else {
                continue;
            };
            let c = cross(
                sub3(p1_raw.map(f64::from), p0),
                sub3(p2_raw.map(f64::from), p0),
            );
            for vid in [face.vertices[0], face.vertices[i], face.vertices[i + 1]] {
                let slot = normals.entry(vid).or_insert([0.0; 3]);
                slot[0] += c[0];
                slot[1] += c[1];
                slot[2] += c[2];
            }
        }
    }

    let mut frames = BTreeMap::new();
    for (&vid, &p_raw) in &mesh.vertices {
        let p = p_raw.map(f64::from);
        let n = normals
            .get(&vid)
            .copied()
            .and_then(normalize3)
            .unwrap_or([0.0, 0.0, 1.0]);

        let t = first_nbr
            .get(&vid)
            .and_then(|nb| mesh.vertices.get(nb))
            .and_then(|np| {
                let edge = sub3(np.map(f64::from), p);
                let proj = sub3(edge, scale3(n, dot(edge, n)));
                normalize3(proj)
            })
            .unwrap_or_else(|| {
                let axis = if n[0].abs() < 0.9 {
                    [1.0, 0.0, 0.0]
                } else {
                    [0.0, 1.0, 0.0]
                };
                normalize3(cross(axis, n)).unwrap_or([1.0, 0.0, 0.0])
            });
        let b = cross(n, t);
        frames.insert(vid, [t, b, n]);
    }
    frames
}

fn apply_deltas_in_frames(
    mesh: &mut PolyMesh,
    frames: &BTreeMap<VertexId, [[f64; 3]; 3]>,
    deltas: &BTreeMap<VertexId, [f32; 3]>,
) {
    for (&vid, &delta) in deltas {
        if delta[0] == 0.0 && delta[1] == 0.0 && delta[2] == 0.0 {
            continue;
        }
        let (Some(pos), Some(&[t, b, n])) = (mesh.vertices.get_mut(&vid), frames.get(&vid)) else {
            continue;
        };
        let dt = f64::from(delta[0]);
        let db = f64::from(delta[1]);
        let dn = f64::from(delta[2]);
        let p = pos.map(f64::from);
        let moved = add3(p, add3(scale3(t, dt), add3(scale3(b, db), scale3(n, dn))));
        *pos = [moved[0] as f32, moved[1] as f32, moved[2] as f32];
    }
}

fn build_vertex_adjacency(mesh: &PolyMesh) -> BTreeMap<VertexId, Vec<VertexId>> {
    let mut adj: BTreeMap<VertexId, Vec<VertexId>> = BTreeMap::new();
    for edge in mesh.edges.values() {
        adj.entry(edge.vertices[0])
            .or_default()
            .push(edge.vertices[1]);
        adj.entry(edge.vertices[1])
            .or_default()
            .push(edge.vertices[0]);
    }
    for nbrs in adj.values_mut() {
        nbrs.sort();
        nbrs.dedup();
    }
    adj
}

impl MultiresMesh {
    /// Construct a new multiresolution sculpting hierarchy from a validated base cage `base`
    /// with `levels` Catmull-Clark levels (`1..=3`).
    pub fn from_base(base: PolyMesh, levels: usize) -> Result<Self, ModelError> {
        if !(1..=MAX_MULTIRES_LEVELS).contains(&levels) {
            return Err(invalid(format!(
                "MultiresMesh levels must be in 1..={MAX_MULTIRES_LEVELS} (got {levels})"
            )));
        }
        if base.faces.is_empty() || base.vertices.is_empty() {
            return Err(invalid("MultiresMesh requires a non-empty base mesh"));
        }
        validate(&base)?;
        if base.faces.values().any(|f| !f.hole_starts.is_empty()) {
            return Err(invalid(
                "MultiresMesh base cage must not contain holed faces; triangulate first",
            ));
        }
        let multires = Self {
            level0: base,
            max_level: levels,
            level_deltas: vec![BTreeMap::new(); levels],
        };
        // Verify level 1 subdivides cleanly up front.
        let _ = multires.evaluate_level(1)?;
        Ok(multires)
    }

    /// Reconstruct the smooth subdivided + sculpted manifold `PolyMesh` at `level` (`0..=max_level`).
    pub fn evaluate_level(&self, level: usize) -> Result<PolyMesh, ModelError> {
        if level > self.max_level {
            return Err(invalid(format!(
                "requested multires level {level} exceeds max_level {}",
                self.max_level
            )));
        }
        let mut cur = self.level0.clone();
        for l in 1..=level {
            cur = catmull_clark_step(&cur)?;
            let frames = compute_vertex_tangent_frames(&cur);
            if let Some(deltas) = self.level_deltas.get(l - 1) {
                apply_deltas_in_frames(&mut cur, &frames, deltas);
            }
            let vertices = &cur.vertices;
            for face in cur.faces.values_mut() {
                if face.vertices.len() == 4 {
                    face.quad_diagonal = Some(choose_quad_diagonal(vertices, &face.vertices));
                }
            }
        }
        validate(&cur)?;
        Ok(cur)
    }

    /// Apply a sculpted brush stroke directly at subdivision `level` (`1..=max_level`), storing
    /// the resulting displacements in per-vertex local tangent frames `(T, B, N)`.
    pub fn apply_sculpt_brush(
        &mut self,
        level: usize,
        brush: MultiresBrushOp,
    ) -> Result<MultiresSculptStats, ModelError> {
        if level == 0 || level > self.max_level {
            return Err(invalid(format!(
                "apply_sculpt_brush level must be in 1..={} (got {level})",
                self.max_level
            )));
        }
        if !brush.radius.is_finite() || brush.radius <= 0.0 {
            return Err(invalid("multires brush radius must be finite and > 0"));
        }
        if !brush.strength.is_finite() || brush.strength.abs() > 10.0 {
            return Err(invalid(
                "multires brush strength must be finite in -10.0..=10.0",
            ));
        }

        // Evaluate base surface at `level` (subdivided from `level - 1`, BEFORE level's own deltas)
        // to obtain the canonical reference tangent frames `(T, B, N)` for `level`.
        let prev = self.evaluate_level(level - 1)?;
        let base_at_level = catmull_clark_step(&prev)?;
        let base_frames = compute_vertex_tangent_frames(&base_at_level);

        // Current sculpted surface at `level` (including existing deltas at `level`).
        let mut current = base_at_level.clone();
        apply_deltas_in_frames(&mut current, &base_frames, &self.level_deltas[level - 1]);
        let current_frames = compute_vertex_tangent_frames(&current);
        let adj = if brush.kind == MultiresBrushKind::Smooth {
            Some(build_vertex_adjacency(&current))
        } else {
            None
        };

        let centers: Vec<[f64; 3]> = if brush.symmetry_x && brush.center[0].abs() > 1e-6 {
            vec![
                brush.center.map(f64::from),
                [
                    -f64::from(brush.center[0]),
                    f64::from(brush.center[1]),
                    f64::from(brush.center[2]),
                ],
            ]
        } else {
            vec![brush.center.map(f64::from)]
        };
        let radius = f64::from(brush.radius);
        let strength = f64::from(brush.strength);

        // Precompute flatten plane per stroke center when kind == Flatten.
        let mut flatten_planes: Vec<([f64; 3], [f64; 3])> = Vec::with_capacity(centers.len());
        if brush.kind == MultiresBrushKind::Flatten {
            for &ctr in &centers {
                let mut w_sum = 0.0_f64;
                let mut p_avg = [0.0_f64; 3];
                let mut n_avg = [0.0_f64; 3];
                for (&vid, &pos_raw) in &current.vertices {
                    let p = pos_raw.map(f64::from);
                    let d = dot(sub3(p, ctr), sub3(p, ctr)).sqrt();
                    let w = smooth_falloff(d, radius);
                    if w > 0.0 {
                        let n = current_frames[&vid][2];
                        p_avg = add3(p_avg, scale3(p, w));
                        n_avg = add3(n_avg, scale3(n, w));
                        w_sum += w;
                    }
                }
                if w_sum > 1e-9 {
                    let plane_p = scale3(p_avg, 1.0 / w_sum);
                    let plane_n = normalize3(n_avg).unwrap_or([0.0, 0.0, 1.0]);
                    flatten_planes.push((plane_p, plane_n));
                } else {
                    flatten_planes.push((ctr, [0.0, 0.0, 1.0]));
                }
            }
        }

        let mut affected_vertices = 0usize;
        let mut max_disp = 0.0_f64;
        let mut sum_disp = 0.0_f64;
        let total_vertices = current.vertices.len();

        for (&vid, &pos_raw) in &current.vertices {
            let p = pos_raw.map(f64::from);
            let cur_n = current_frames[&vid][2];
            let mut total_world_dp = [0.0_f64; 3];

            for (ci, &ctr) in centers.iter().enumerate() {
                let to_p = sub3(p, ctr);
                let dist = dot(to_p, to_p).sqrt();
                let w = smooth_falloff(dist, radius);
                if w <= 0.0 {
                    continue;
                }

                let dp = match brush.kind {
                    MultiresBrushKind::Inflate => scale3(cur_n, strength * w),
                    MultiresBrushKind::Crease => {
                        let inward = scale3(cur_n, -strength.abs() * w);
                        let pinch_dir = sub3(ctr, p);
                        let pinch_tan = sub3(pinch_dir, scale3(cur_n, dot(pinch_dir, cur_n)));
                        let pinch = scale3(pinch_tan, 0.25 * w * strength.abs().min(1.0));
                        add3(inward, pinch)
                    }
                    MultiresBrushKind::Flatten => {
                        let (plane_p, plane_n) = flatten_planes[ci];
                        let signed_dist = dot(sub3(p, plane_p), plane_n);
                        scale3(plane_n, -signed_dist * w * strength.abs().clamp(0.0, 1.0))
                    }
                    MultiresBrushKind::Smooth => {
                        let mut avg = [0.0_f64; 3];
                        let mut cnt = 0.0_f64;
                        if let Some(nbrs) = adj.as_ref().and_then(|m| m.get(&vid)) {
                            for &nb in nbrs {
                                if let Some(&np) = current.vertices.get(&nb) {
                                    avg = add3(avg, np.map(f64::from));
                                    cnt += 1.0;
                                }
                            }
                        }
                        if cnt > 0.0 {
                            let target = scale3(avg, 1.0 / cnt);
                            scale3(sub3(target, p), w * strength.abs().clamp(0.0, 1.0))
                        } else {
                            [0.0; 3]
                        }
                    }
                    MultiresBrushKind::Grab => {
                        let mut gd = brush.grab_delta.map(f64::from);
                        if ci == 1 {
                            gd[0] = -gd[0];
                        }
                        scale3(gd, w * strength.abs().max(1.0))
                    }
                    MultiresBrushKind::Noise => {
                        let freq = f64::from(brush.noise_frequency.max(0.01));
                        let sample = fbm_signed_3d(scale3(p, freq), brush.noise_seed);
                        scale3(cur_n, sample * strength * w)
                    }
                };
                total_world_dp = add3(total_world_dp, dp);
            }

            let dp_len = dot(total_world_dp, total_world_dp).sqrt();
            if dp_len <= 1e-12 {
                continue;
            }
            affected_vertices += 1;
            max_disp = max_disp.max(dp_len);
            sum_disp += dp_len;

            // Project world-space displacement into the vertex's canonical level tangent frame.
            let [t, b, n] = base_frames[&vid];
            let dt = dot(total_world_dp, t) as f32;
            let db = dot(total_world_dp, b) as f32;
            let dn = dot(total_world_dp, n) as f32;
            let entry = self.level_deltas[level - 1]
                .entry(vid)
                .or_insert([0.0, 0.0, 0.0]);
            entry[0] += dt;
            entry[1] += db;
            entry[2] += dn;
        }

        // Validate that the sculpted surface at `level` remains a valid manifold.
        let _ = self.evaluate_level(level)?;

        Ok(MultiresSculptStats {
            level,
            total_vertices,
            affected_vertices,
            max_displacement: max_disp as f32,
            mean_displacement: if affected_vertices > 0 {
                (sum_disp / affected_vertices as f64) as f32
            } else {
                0.0
            },
        })
    }

    /// Replace the coarse base cage (`level0`) with a topologically identical edited mesh while
    /// preserving and propagating all fine tangent-space sculpt details at levels `1..=max_level`.
    pub fn apply_coarse_edit(&mut self, edited_level0: PolyMesh) -> Result<(), ModelError> {
        validate(&edited_level0)?;
        if edited_level0.vertices.len() != self.level0.vertices.len()
            || edited_level0.faces.len() != self.level0.faces.len()
        {
            return Err(invalid(
                "apply_coarse_edit requires matching base-cage vertex and face counts",
            ));
        }
        for (&fid, old_f) in &self.level0.faces {
            let Some(new_f) = edited_level0.faces.get(&fid) else {
                return Err(invalid(format!(
                    "apply_coarse_edit missing base face {fid:?}"
                )));
            };
            if new_f.vertices != old_f.vertices {
                return Err(invalid(format!(
                    "apply_coarse_edit changed base face {fid:?} topology"
                )));
            }
        }
        let prev = std::mem::replace(&mut self.level0, edited_level0);
        if let Err(err) = self.evaluate_level(self.max_level) {
            self.level0 = prev;
            return Err(err);
        }
        Ok(())
    }

    /// Bake level-`max_level` sculpted detail down onto level-0's UV0 layout as crisp
    /// tangent-space normal, signed height/displacement, and AO maps.
    pub fn bake_multires_maps(&self, resolution: u32) -> Result<MultiresBakedMaps, ModelError> {
        if !(64..=super::MAX_BAKE_SIZE).contains(&resolution) {
            return Err(invalid(format!(
                "bake_multires_maps resolution must be in 64..={}",
                super::MAX_BAKE_SIZE
            )));
        }
        let high_poly = self.evaluate_level(self.max_level)?;
        let mut low_poly = self.level0.clone();
        for face in low_poly.faces.values_mut() {
            face.shading = FaceShading::Smooth;
        }
        let has_uvs = low_poly.faces.values().any(|f| {
            f.corner_uvs
                .iter()
                .any(|uv| uv[0].abs() > 1e-6 || uv[1].abs() > 1e-6)
        });
        if !has_uvs {
            let faces: Vec<FaceId> = low_poly.faces.keys().copied().collect();
            smart_unwrap_and_pack(
                &mut low_poly,
                &faces,
                &SmartUvOptions {
                    texture_size: resolution.max(256),
                    ..SmartUvOptions::default()
                },
            )?;
        }

        let ext = bake_extended_maps(
            &low_poly,
            HighPolySource::Mesh(&high_poly),
            None,
            &ExtendedBakeOptions {
                resolution,
                ssaa_2x2: false,
                ao_samples: 12,
                bake_normal: true,
                bake_ao: true,
                bake_curvature: false,
                bake_height: true,
                bake_thickness: false,
                bake_bent_normal: false,
                bake_color_id: false,
                transfer_albedo: false,
                transfer_metallic_roughness: false,
                transfer_emissive: false,
                ..ExtendedBakeOptions::default()
            },
        )?;

        Ok(MultiresBakedMaps {
            resolution: ext.resolution,
            normal_png: ext
                .normal_png
                .ok_or_else(|| invalid("multires bake missing normal PNG"))?,
            height_png: ext
                .height_png
                .ok_or_else(|| invalid("multires bake missing height PNG"))?,
            ao_png: ext
                .ao_png
                .ok_or_else(|| invalid("multires bake missing AO PNG"))?,
            normal_rgb: ext.normal_rgb.unwrap_or_default(),
            height_gray: ext.height_gray.unwrap_or_default(),
            ao_gray: ext.ao_gray.unwrap_or_default(),
            coverage: ext.coverage,
            hit_rate: ext.hit_rate,
            mean_ao: ext.mean_ao,
        })
    }
}
