//! Mold Phase 34 — Blender-Grade Catmull-Clark Quad-Cage Subdivision,
//! Mirror-X Weld, Pixar Semi-Sharp Edge Creases & Beveled Solidify Shell.
//!
//! Enables true artist-grade Blender sub-D character armor & organic modeling
//! directly inside Mold (pure Rust, `#![forbid(unsafe_code)]`, zero external deps):
//!   - Mirror Modifier with automatic X=0 centerline vertex welding & winding flip
//!   - Exact Catmull-Clark Quad Subdivision (0..=3 levels) with semi-sharp creases
//!   - Solidify Modifier with optional chamfered metallic bevel rim walls
//!   - Clean distortion-free UV0 generation (`planar_front`, `cylindrical`, `box_triplanar`)

use super::*;
use std::collections::{BTreeMap, BTreeSet};
use std::f32::consts::TAU;

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum SubdUvMode {
    #[default]
    PlanarFront,
    Cylindrical,
    BoxTriplanar,
    TopDown,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SubdCageOptions {
    /// 3D control-cage vertex positions (character Z-up, -Y = front).
    pub vertices: Vec<[f32; 3]>,
    /// Counter-clockwise quad faces `[v0, v1, v2, v3]` (for a triangle, repeat `v2 == v3`).
    pub quads: Vec<[usize; 4]>,
    /// Optional Pixar semi-sharp edge creases `[v0, v1, weight]` (`weight` in `0.0..=1.0`; `1.0` = razor sharp).
    #[serde(default)]
    pub creased_edges: Vec<(usize, usize, f32)>,
    /// Blender Mirror Modifier across X = 0 with automatic centerline vertex weld (`|x| <= 0.0025`).
    #[serde(default)]
    pub mirror_x_weld: bool,
    /// Exact Catmull-Clark subdivision levels (`0..=3`, default `2`).
    #[serde(default = "default_subd_levels")]
    pub subdiv_levels: u32,
    /// Blender Solidify thickness in meters (negative = extrude inward, positive = extrude outward, `0.0` = thin/closed).
    #[serde(default)]
    pub solidify_thickness: f32,
    /// Optional rim chamfer bevel fraction (`0.0..=0.45`) on solidified boundary walls.
    #[serde(default = "default_rim_bevel")]
    pub rim_bevel: f32,
    /// Dihedral crease angle threshold for crisp normal splits.
    #[serde(default = "default_subd_crease")]
    pub crease_deg: f32,
    #[serde(default)]
    pub uv_mode: SubdUvMode,
    #[serde(default = "default_one")]
    pub uv_scale: f32,
    #[serde(default)]
    pub material: u32,
}

fn default_subd_levels() -> u32 {
    2
}
fn default_rim_bevel() -> f32 {
    0.22
}
fn default_subd_crease() -> f32 {
    34.0
}
fn default_one() -> f32 {
    1.0
}

#[inline]
fn add3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
#[inline]
fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
#[inline]
fn mul3(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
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
fn norm3(v: [f32; 3]) -> [f32; 3] {
    let l = dot3(v, v).sqrt();
    if l > 1e-8 {
        [v[0] / l, v[1] / l, v[2] / l]
    } else {
        [0.0, -1.0, 0.0]
    }
}
#[inline]
fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}
#[inline]
fn ekey(a: usize, b: usize) -> (usize, usize) {
    if a < b { (a, b) } else { (b, a) }
}

/// Builds a Blender-grade Catmull-Clark subdivided (and optionally mirrored + solidified)
/// `PolyMesh` from an artist control cage.
pub fn build_subd_cage(opts: &SubdCageOptions) -> Result<PolyMesh, ModelError> {
    if opts.vertices.len() < 3 || opts.quads.is_empty() {
        return Err(invalid("subd_cage requires at least 3 vertices and 1 quad"));
    }
    let n_in = opts.vertices.len();
    for q in &opts.quads {
        if q.iter().any(|&idx| idx >= n_in) {
            return Err(invalid("subd_cage quad vertex index out of bounds"));
        }
    }

    let mut verts: Vec<[f32; 3]> = opts.vertices.clone();
    // Store polygons as Vec<usize> (3 or 4 verts); after 1st Catmull-Clark pass every face is a pure quad!
    let mut faces: Vec<Vec<usize>> = opts
        .quads
        .iter()
        .map(|q| {
            if q[2] == q[3] {
                vec![q[0], q[1], q[2]]
            } else {
                vec![q[0], q[1], q[2], q[3]]
            }
        })
        .collect();

    let mut creases: BTreeMap<(usize, usize), f32> = BTreeMap::new();
    for &(a, b, w) in &opts.creased_edges {
        if a < n_in && b < n_in && a != b && w > 0.0 {
            let k = ekey(a, b);
            let cur = creases.entry(k).or_insert(0.0);
            *cur = cur.max(w.clamp(0.0, 1.0));
        }
    }

    // 1. Optional Blender Mirror-X Modifier with automatic X=0 centerline weld!
    if opts.mirror_x_weld {
        let weld_eps = 0.0025f32;
        let orig_n = verts.len();
        let mut mmap = vec![0usize; orig_n];
        for i in 0..orig_n {
            if verts[i][0].abs() <= weld_eps {
                verts[i][0] = 0.0;
                mmap[i] = i;
            } else {
                let p = verts[i];
                let mi = verts.len();
                verts.push([-p[0], p[1], p[2]]);
                mmap[i] = mi;
            }
        }
        // Remove any internal centerline faces (all verts on X=0) and append mirrored faces with flipped winding
        faces.retain(|f| !f.iter().all(|&v| mmap[v] == v));
        let orig_f = faces.len();
        for fi in 0..orig_f {
            let mut mf: Vec<usize> = faces[fi].iter().rev().map(|&v| mmap[v]).collect();
            // Rotate so winding stays clean
            if mf.len() == 4 {
                mf.rotate_right(1);
            }
            faces.push(mf);
        }
        let orig_creases: Vec<((usize, usize), f32)> =
            creases.iter().map(|(&k, &w)| (k, w)).collect();
        for ((a, b), w) in orig_creases {
            let ma = mmap[a];
            let mb = mmap[b];
            if ma != mb {
                let k = ekey(ma, mb);
                let cur = creases.entry(k).or_insert(0.0);
                *cur = cur.max(w);
            }
        }
    }

    // 2. Exact Catmull-Clark Subdivision with Pixar Semi-Sharp Edge Creases!
    let levels = opts.subdiv_levels.min(3);
    for _lvl in 0..levels {
        if faces.len() > 16_000 {
            break;
        }
        let nv = verts.len();
        let nf = faces.len();

        // 2a. Face points
        let mut f_pts: Vec<[f32; 3]> = Vec::with_capacity(nf);
        let mut edge_faces: BTreeMap<(usize, usize), Vec<usize>> = BTreeMap::new();
        let mut v_faces: Vec<Vec<usize>> = vec![Vec::new(); nv];
        let mut v_edges: Vec<Vec<usize>> = vec![Vec::new(); nv];

        for (fi, f) in faces.iter().enumerate() {
            let mut sum = [0.0f32; 3];
            for &v in f {
                sum = add3(sum, verts[v]);
                v_faces[v].push(fi);
            }
            f_pts.push(mul3(sum, 1.0 / f.len() as f32));

            for k in 0..f.len() {
                let a = f[k];
                let b = f[(k + 1) % f.len()];
                let ek = ekey(a, b);
                edge_faces.entry(ek).or_default().push(fi);
                if !v_edges[a].contains(&b) {
                    v_edges[a].push(b);
                }
                if !v_edges[b].contains(&a) {
                    v_edges[b].push(a);
                }
            }
        }

        // 2b. Edge points (semi-sharp Pixar crease blend!)
        let mut new_verts: Vec<[f32; 3]> = Vec::with_capacity(nv + nf + edge_faces.len());
        // Reserve 0..nv for updated original vertices
        new_verts.resize(nv, [0.0; 3]);
        // Face point indices: nv .. nv+nf
        let face_pt_base = nv;
        new_verts.extend_from_slice(&f_pts);

        let mut edge_pt_idx: BTreeMap<(usize, usize), usize> = BTreeMap::new();
        for (&(u, v), adj) in &edge_faces {
            let mid = mul3(add3(verts[u], verts[v]), 0.5);
            let w = creases.get(&(u, v)).copied().unwrap_or(0.0).clamp(0.0, 1.0);
            let ep = if adj.len() != 2 || w >= 0.999 {
                mid
            } else {
                let smooth = mul3(
                    add3(add3(verts[u], verts[v]), add3(f_pts[adj[0]], f_pts[adj[1]])),
                    0.25,
                );
                lerp3(smooth, mid, w)
            };
            let idx = new_verts.len();
            new_verts.push(ep);
            edge_pt_idx.insert((u, v), idx);
        }

        // 2c. Update original vertices (Catmull-Clark smooth / crease curve / corner pin)
        for v in 0..nv {
            let p = verts[v];
            if v_faces[v].is_empty() {
                new_verts[v] = p;
                continue;
            }
            let mut sharp_nbrs: Vec<(usize, f32)> = Vec::new();
            for &u in &v_edges[v] {
                let ek = ekey(v, u);
                let is_bnd = edge_faces.get(&ek).is_none_or(|a| a.len() != 2);
                let w = if is_bnd {
                    1.0
                } else {
                    creases.get(&ek).copied().unwrap_or(0.0)
                };
                if w > 0.01 {
                    sharp_nbrs.push((u, w));
                }
            }

            // Smooth Catmull-Clark target
            let n = v_faces[v].len() as f32;
            let mut f_avg = [0.0f32; 3];
            for &fi in &v_faces[v] {
                f_avg = add3(f_avg, f_pts[fi]);
            }
            f_avg = mul3(f_avg, 1.0 / n);

            let ne = v_edges[v].len().max(1) as f32;
            let mut r_avg = [0.0f32; 3];
            for &u in &v_edges[v] {
                r_avg = add3(r_avg, mul3(add3(p, verts[u]), 0.5));
            }
            r_avg = mul3(r_avg, 1.0 / ne);

            let smooth_pos = if n >= 3.0 {
                mul3(
                    add3(add3(f_avg, mul3(r_avg, 2.0)), mul3(p, n - 3.0)),
                    1.0 / n,
                )
            } else {
                p
            };

            if sharp_nbrs.len() >= 3 {
                let avg_w = sharp_nbrs.iter().map(|x| x.1).sum::<f32>() / sharp_nbrs.len() as f32;
                new_verts[v] = lerp3(smooth_pos, p, avg_w.clamp(0.0, 1.0));
            } else if sharp_nbrs.len() == 2 {
                let (u0, w0) = sharp_nbrs[0];
                let (u1, w1) = sharp_nbrs[1];
                let crease_pos = add3(mul3(p, 0.75), mul3(add3(verts[u0], verts[u1]), 0.125));
                let avg_w = (0.5 * (w0 + w1)).clamp(0.0, 1.0);
                new_verts[v] = lerp3(smooth_pos, crease_pos, avg_w);
            } else if sharp_nbrs.len() == 1 {
                new_verts[v] = lerp3(smooth_pos, p, sharp_nbrs[0].1.clamp(0.0, 1.0));
            } else {
                new_verts[v] = smooth_pos;
            }
        }

        // 2d. Emit child quads & propagate semi-sharp creases!
        let mut next_faces: Vec<Vec<usize>> = Vec::with_capacity(nf * 4);
        let mut next_creases: BTreeMap<(usize, usize), f32> = BTreeMap::new();
        for (fi, f) in faces.iter().enumerate() {
            let f_idx = face_pt_base + fi;
            let m = f.len();
            for k in 0..m {
                let v_cur = f[k];
                let v_next = f[(k + 1) % m];
                let v_prev = f[(k + m - 1) % m];
                let e_next = edge_pt_idx[&ekey(v_cur, v_next)];
                let e_prev = edge_pt_idx[&ekey(v_prev, v_cur)];
                next_faces.push(vec![v_cur, e_next, f_idx, e_prev]);

                if let Some(&cw) = creases.get(&ekey(v_cur, v_next)) {
                    let nw = if cw >= 0.99 {
                        1.0
                    } else {
                        (cw - 0.35).max(0.0)
                    };
                    if nw > 0.01 {
                        next_creases.insert(ekey(v_cur, e_next), nw);
                        next_creases.insert(ekey(e_next, v_next), nw);
                    }
                }
            }
        }

        verts = new_verts;
        faces = next_faces;
        creases = next_creases;
    }

    // 3. Optional Blender Solidify Modifier (with 2-step chamfered bevel rim!)
    let mut final_quads: Vec<([usize; 4], FaceShading)> = Vec::new();
    if opts.solidify_thickness.abs() > 1e-4 {
        let nv = verts.len();
        let mut vnrm = vec![[0.0f32; 3]; nv];
        let mut dir_edges: BTreeSet<(usize, usize)> = BTreeSet::new();
        let mut boundary_dir_edges: Vec<(usize, usize)> = Vec::new();

        for f in &faces {
            let p0 = verts[f[0]];
            let p1 = verts[f[1]];
            let p2 = verts[f[2]];
            let n = cross3(sub3(p1, p0), sub3(p2, p0));
            for &v in f {
                vnrm[v] = add3(vnrm[v], n);
            }
            for k in 0..f.len() {
                dir_edges.insert((f[k], f[(k + 1) % f.len()]));
            }
        }
        for n in &mut vnrm {
            *n = norm3(*n);
        }
        for &(a, b) in &dir_edges {
            if !dir_edges.contains(&(b, a)) {
                boundary_dir_edges.push((a, b));
            }
        }

        let t = opts.solidify_thickness;
        let extrude_outward = t > 0.0;
        let back_base = verts.len();
        for v in 0..nv {
            verts.push(add3(verts[v], mul3(vnrm[v], t)));
        }

        // Front & back shells (keep outward CCW orientation!)
        for f in &faces {
            let q = [f[0], f[1], f[2], f[f.len() - 1]];
            let qb = [
                q[0] + back_base,
                q[3] + back_base,
                q[2] + back_base,
                q[1] + back_base,
            ];
            if extrude_outward {
                // Extruded copy is outer (CCW), original becomes inner (flipped)!
                final_quads.push((
                    [
                        q[0] + back_base,
                        q[1] + back_base,
                        q[2] + back_base,
                        q[3] + back_base,
                    ],
                    FaceShading::Smooth,
                ));
                final_quads.push(([q[0], q[3], q[2], q[1]], FaceShading::Smooth));
            } else {
                // Original is outer (CCW), extruded inward copy is inner (flipped)!
                final_quads.push((q, FaceShading::Smooth));
                final_quads.push((qb, FaceShading::Smooth));
            }
        }

        // Stitch boundary rim walls with optional crisp chamfer bevel!
        let bevel_frac = opts.rim_bevel.clamp(0.0, 0.42);
        if bevel_frac > 0.02 && !boundary_dir_edges.is_empty() {
            // Compute inward tangent per boundary vertex for chamfered metallic lip
            let mut b_inward: BTreeMap<usize, [f32; 3]> = BTreeMap::new();
            for &(a, b) in &boundary_dir_edges {
                let edge_v = norm3(sub3(verts[b], verts[a]));
                let na = vnrm[a];
                let nb = vnrm[b];
                // Outward edge normal in surface plane: cross(edge_v, n)
                let out_a = norm3(cross3(edge_v, na));
                let out_b = norm3(cross3(edge_v, nb));
                let ea = b_inward.entry(a).or_insert([0.0; 3]);
                *ea = add3(*ea, out_a);
                let eb = b_inward.entry(b).or_insert([0.0; 3]);
                *eb = add3(*eb, out_b);
            }
            let mut rim_mid: BTreeMap<usize, usize> = BTreeMap::new();
            let bevel_out = t.abs() * bevel_frac * 0.55;
            for (&bv, &dir) in &b_inward {
                let d = norm3(dir);
                let p_front = if extrude_outward {
                    verts[bv + back_base]
                } else {
                    verts[bv]
                };
                let p_back = if extrude_outward {
                    verts[bv]
                } else {
                    verts[bv + back_base]
                };
                let mid = add3(lerp3(p_front, p_back, bevel_frac), mul3(d, bevel_out));
                let idx = verts.len();
                verts.push(mid);
                rim_mid.insert(bv, idx);
            }
            for &(a, b) in &boundary_dir_edges {
                let (fa, fb, ba, bb) = if extrude_outward {
                    (a + back_base, b + back_base, a, b)
                } else {
                    (a, b, a + back_base, b + back_base)
                };
                let ma = rim_mid[&a];
                let mb = rim_mid[&b];
                // Outward CCW rim quads along boundary edge (a -> b):
                // Front face had (a -> b), so rim shares (b -> a) on front side!
                final_quads.push(([fb, fa, ma, mb], FaceShading::Smooth));
                final_quads.push(([mb, ma, ba, bb], FaceShading::Flat));
            }
        } else {
            for &(a, b) in &boundary_dir_edges {
                let (fa, fb, ba, bb) = if extrude_outward {
                    (a + back_base, b + back_base, a, b)
                } else {
                    (a, b, a + back_base, b + back_base)
                };
                final_quads.push(([fb, fa, ba, bb], FaceShading::Flat));
            }
        }
    } else {
        for f in &faces {
            final_quads.push(([f[0], f[1], f[2], f[f.len() - 1]], FaceShading::Smooth));
        }
    }

    // 4. Compute Bounds for Clean Parametric UV0 Projection
    let mut bmin = [f32::INFINITY; 3];
    let mut bmax = [f32::NEG_INFINITY; 3];
    for p in &verts {
        for i in 0..3 {
            bmin[i] = bmin[i].min(p[i]);
            bmax[i] = bmax[i].max(p[i]);
        }
    }
    let span = [
        (bmax[0] - bmin[0]).max(1e-4),
        (bmax[1] - bmin[1]).max(1e-4),
        (bmax[2] - bmin[2]).max(1e-4),
    ];
    let center = [
        0.5 * (bmin[0] + bmax[0]),
        0.5 * (bmin[1] + bmax[1]),
        0.5 * (bmin[2] + bmax[2]),
    ];
    let uv_scale = opts.uv_scale.max(0.05);

    let project_uv = |p: [f32; 3], n: [f32; 3]| -> [f32; 2] {
        let (u, v) = match opts.uv_mode {
            SubdUvMode::PlanarFront => {
                ((p[0] - bmin[0]) / span[0], 1.0 - (p[2] - bmin[2]) / span[2])
            }
            SubdUvMode::TopDown => ((p[0] - bmin[0]) / span[0], (p[1] - bmin[1]) / span[1]),
            SubdUvMode::Cylindrical => {
                // Seam placed cleanly at BACK (+Y)!
                let ang = (p[0] - center[0]).atan2(-(p[1] - center[1]));
                let u = ((ang / TAU) + 0.5).clamp(0.0, 1.0);
                let v = 1.0 - (p[2] - bmin[2]) / span[2];
                (u, v)
            }
            SubdUvMode::BoxTriplanar => {
                let ax = n[0].abs();
                let ay = n[1].abs();
                let az = n[2].abs();
                if ay >= ax && ay >= az {
                    ((p[0] - bmin[0]) / span[0], 1.0 - (p[2] - bmin[2]) / span[2])
                } else if ax >= az {
                    ((p[1] - bmin[1]) / span[1], 1.0 - (p[2] - bmin[2]) / span[2])
                } else {
                    ((p[0] - bmin[0]) / span[0], (p[1] - bmin[1]) / span[1])
                }
            }
        };
        [
            (u * uv_scale).clamp(0.0, 1.0),
            (v * uv_scale).clamp(0.0, 1.0),
        ]
    };

    // 5. Emit Strict Oriented-Manifold Triangulated PolyMesh + Dihedral Creases!
    let mut mesh = PolyMesh::default();
    let mut vids = Vec::with_capacity(verts.len());
    for p in &verts {
        let id = VertexId(mesh.next_id);
        mesh.next_id += 1;
        mesh.vertices.insert(id, *p);
        vids.push(id);
    }

    let mut dir_seen = BTreeSet::<(usize, usize)>::new();
    let mut face_normals: Vec<[f32; 3]> = Vec::new();
    let mut edge_to_faces: BTreeMap<(u64, u64), Vec<usize>> = BTreeMap::new();

    let mut emit_tri = |i0: usize, i1: usize, i2: usize, sh: FaceShading| {
        if i0 == i1 || i1 == i2 || i2 == i0 {
            return;
        }
        let p0 = verts[i0];
        let p1 = verts[i1];
        let p2 = verts[i2];
        let raw_n = cross3(sub3(p1, p0), sub3(p2, p0));
        if dot3(raw_n, raw_n) < 1e-13 {
            return;
        }
        let e0 = (i0, i1);
        let e1 = (i1, i2);
        let e2 = (i2, i0);
        if dir_seen.contains(&e0) || dir_seen.contains(&e1) || dir_seen.contains(&e2) {
            return;
        }
        dir_seen.insert(e0);
        dir_seen.insert(e1);
        dir_seen.insert(e2);

        let n = norm3(raw_n);
        let f_idx = face_normals.len();
        face_normals.push(n);

        let fv = vec![vids[i0], vids[i1], vids[i2]];
        for k in 0..3 {
            let a = fv[k].0;
            let b = fv[(k + 1) % 3].0;
            let key = if a < b { (a, b) } else { (b, a) };
            edge_to_faces.entry(key).or_default().push(f_idx);
        }
        let uvs = vec![project_uv(p0, n), project_uv(p1, n), project_uv(p2, n)];
        let fid = FaceId(mesh.next_id);
        mesh.next_id += 1;
        mesh.faces.insert(
            fid,
            PolyFace {
                vertices: fv,
                corner_uvs: uvs,
                material: opts.material,
                shading: sh,
                quad_diagonal: None,
                hole_starts: Vec::new(),
                hole_names: Vec::new(),
            },
        );
    };

    for (q, sh) in final_quads {
        if q[2] == q[3] {
            emit_tri(q[0], q[1], q[2], sh);
        } else {
            emit_tri(q[0], q[1], q[2], sh);
            emit_tri(q[0], q[2], q[3], sh);
        }
    }

    let mut used_v = BTreeSet::<VertexId>::new();
    for f in mesh.faces.values() {
        for &v in &f.vertices {
            used_v.insert(v);
        }
    }
    mesh.vertices.retain(|vid, _| used_v.contains(vid));
    if mesh.faces.is_empty() {
        return Err(invalid("subd_cage produced empty geometry"));
    }
    rebuild_edges(&mut mesh)?;

    let cos_thresh = opts.crease_deg.clamp(5.0, 89.0).to_radians().cos();
    for edge in mesh.edges.values_mut() {
        let a = edge.vertices[0].0;
        let b = edge.vertices[1].0;
        let key = if a < b { (a, b) } else { (b, a) };
        if let Some(adj) = edge_to_faces.get(&key)
            && adj.len() == 2
            && dot3(face_normals[adj[0]], face_normals[adj[1]]) < cos_thresh
        {
            edge.crease = 1.0;
        }
    }
    Ok(mesh)
}
