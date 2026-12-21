//! Auto-clamping and general-topology edge beveling (`general_bevel_edges`).
//!
//! Combines Mold's fast specialized exact bevel planners (with automatic geometric width
//! clamping and binary-search backoff) with a general half-edge / corner-fan topological bevel
//! that handles valence-4+ vertices, holed faces, Boolean intersection seam loops, concave or
//! non-orthogonal corners, 1-segment chamfers, and multi-segment rounded arc profiles while
//! guaranteeing a watertight, manifold, intersection-free [`PolyMesh`].

use crate::{
    EdgeId, FaceId, FaceShading, ModelError, PolyFace, PolyMesh, VertexId,
    bevel_planner::{compute_safe_bevel_width, try_plan_bevel_component},
    cross, dot, invalid, key, rebuild_edges_with_boundary, unsupported, validate,
};
use std::collections::{BTreeMap, BTreeSet};

/// Output of [`general_bevel_edges`], reporting the validated mesh, effective width, and strategy.
#[derive(Clone, Debug)]
pub struct GeneralBevelResult {
    pub mesh: PolyMesh,
    pub requested_width: f32,
    pub applied_width: f32,
    pub clamped: bool,
    pub segments: u32,
    pub strategy: &'static str,
    pub bevel_faces: Vec<FaceId>,
    pub corner_faces: Vec<FaceId>,
}

#[inline]
fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn add3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
fn scale3(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

#[inline]
fn norm3(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

fn normalize3(a: [f64; 3]) -> Option<[f64; 3]> {
    let l = norm3(a);
    if l.is_finite() && l > 1e-12 {
        Some(scale3(a, 1.0 / l))
    } else {
        None
    }
}

fn to_f32_pos(p: [f64; 3]) -> Result<[f32; 3], ModelError> {
    let out = [p[0] as f32, p[1] as f32, p[2] as f32];
    if out.iter().any(|c| !c.is_finite()) {
        return Err(invalid("bevel vertex position exceeds finite f32 range"));
    }
    Ok(out)
}

fn face_outer_normal(mesh: &PolyMesh, face: &PolyFace) -> Option<[f64; 3]> {
    let outer_end = face
        .hole_starts
        .first()
        .map_or(face.vertices.len(), |&n| n as usize);
    let ring = &face.vertices[..outer_end];
    if ring.len() < 3 {
        return None;
    }
    let mut n = [0.0f64; 3];
    for i in 0..ring.len() {
        let a = mesh.vertices.get(&ring[i])?.map(f64::from);
        let b = mesh
            .vertices
            .get(&ring[(i + 1) % ring.len()])?
            .map(f64::from);
        n[0] += (a[1] - b[1]) * (a[2] + b[2]);
        n[1] += (a[2] - b[2]) * (a[0] + b[0]);
        n[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    normalize3(n)
}

fn quad_is_coplanar_convex(p: [[f64; 3]; 4]) -> bool {
    // Evaluate on the actual quantized f32 coordinates stored in `PolyMesh` so coplanarity and
    // strict convexity match `validate()`'s exact 2D profile check.
    let pf: [[f64; 3]; 4] = p.map(|v| [v[0] as f32 as f64, v[1] as f32 as f64, v[2] as f32 as f64]);
    let e0 = sub3(pf[1], pf[0]);
    let e1 = sub3(pf[2], pf[0]);
    let Some(n) = normalize3(cross(e0, e1)) else {
        return false;
    };
    let d3 = dot(sub3(pf[3], pf[0]), n).abs();
    let scale = norm3(e0)
        .max(norm3(e1))
        .max(norm3(sub3(pf[3], pf[0])))
        .max(1e-6);
    if d3 > scale * 1e-6 {
        return false;
    }
    for i in 0..4 {
        let a = sub3(pf[(i + 1) % 4], pf[i]);
        let b = sub3(pf[(i + 2) % 4], pf[(i + 1) % 4]);
        let la = norm3(a);
        let lb = norm3(b);
        if la <= 1e-6 * scale || lb <= 1e-6 * scale {
            return false;
        }
        if dot(cross(a, b), n) <= 0.05 * la * lb {
            return false;
        }
    }
    true
}

#[derive(Clone, Copy, Debug)]
struct HalfEdgeRef {
    face: FaceId,
    ring: usize,
    pos_u: usize,
}

#[derive(Clone, Copy, Debug)]
struct Sector {
    face: FaceId,
    ring: usize,
    corner_idx: usize,
    /// Neighbor vertex along incoming half-edge (`in_nb -> v`).
    in_nb: VertexId,
    /// Neighbor vertex along outgoing half-edge (`v -> out_nb`).
    out_nb: VertexId,
}

/// Core general-topology half-edge / corner-fan bevel builder at a fixed `width` and `segments`.
fn build_general_topological_bevel(
    source: &PolyMesh,
    edges: &[EdgeId],
    width: f32,
    segments: u32,
) -> Result<(PolyMesh, Vec<FaceId>, Vec<FaceId>), ModelError> {
    if !(1..=16).contains(&segments) {
        return Err(invalid("general bevel segments must be in 1..=16"));
    }
    if !width.is_finite() || width <= 0.0 {
        return Err(invalid("general bevel requires positive finite width"));
    }
    let w = f64::from(width);

    // 1. Collect selected canonical edge keys & affected vertices.
    let mut selected_edges = BTreeSet::<[VertexId; 2]>::new();
    let mut affected_verts = BTreeSet::<VertexId>::new();
    for &eid in edges {
        let edge = source
            .edges
            .get(&eid)
            .ok_or_else(|| invalid(format!("unknown bevel edge {eid:?}")))?;
        let ek = key(edge.vertices);
        selected_edges.insert(ek);
        affected_verts.insert(edge.vertices[0]);
        affected_verts.insert(edge.vertices[1]);
    }
    if selected_edges.is_empty() {
        return Err(invalid("general bevel requires at least one edge"));
    }

    // 2. Build directed half-edge table across ALL rings (outer + holes) of every face.
    let mut half_edges = BTreeMap::<(VertexId, VertexId), HalfEdgeRef>::new();
    let mut face_normals = BTreeMap::<FaceId, [f64; 3]>::new();
    let mut face_rings = BTreeMap::<FaceId, Vec<Vec<VertexId>>>::new();

    for (&fid, face) in &source.faces {
        let normal = face_outer_normal(source, face)
            .ok_or_else(|| invalid(format!("degenerate face {fid:?} in bevel input")))?;
        face_normals.insert(fid, normal);
        let ranges = face.ring_ranges()?;
        let mut rings = Vec::with_capacity(ranges.len());
        for (ring_idx, range) in ranges.into_iter().enumerate() {
            let rverts = face.vertices[range].to_vec();
            let n = rverts.len();
            for i in 0..n {
                let u = rverts[i];
                let v = rverts[(i + 1) % n];
                if half_edges
                    .insert(
                        (u, v),
                        HalfEdgeRef {
                            face: fid,
                            ring: ring_idx,
                            pos_u: i,
                        },
                    )
                    .is_some()
                {
                    return Err(unsupported(
                        "general bevel requires manifold oriented edge incidence",
                    ));
                }
            }
            rings.push(rverts);
        }
        face_rings.insert(fid, rings);
    }

    // Verify every selected edge is an interior manifold edge (two opposite half-edges).
    for &[u, v] in &selected_edges {
        if !half_edges.contains_key(&(u, v)) || !half_edges.contains_key(&(v, u)) {
            return Err(unsupported(
                "general bevel requires interior manifold selected edges",
            ));
        }
    }

    // 3. For each affected vertex, extract its cyclic umbrella of sectors in OUTWARD-CCW order.
    //    Walking across incoming edges `(in_nb -> v)` -> opposite `(v -> in_nb)` moves outward-CCW!
    let mut vertex_sectors = BTreeMap::<VertexId, Vec<Sector>>::new();
    for &v in &affected_verts {
        let mut incident_corners = Vec::<Sector>::new();
        for (&fid, rings) in &face_rings {
            for (ridx, ring) in rings.iter().enumerate() {
                let n = ring.len();
                for i in 0..n {
                    if ring[i] == v {
                        incident_corners.push(Sector {
                            face: fid,
                            ring: ridx,
                            corner_idx: i,
                            in_nb: ring[(i + n - 1) % n],
                            out_nb: ring[(i + 1) % n],
                        });
                    }
                }
            }
        }
        if incident_corners.len() < 3 {
            return Err(unsupported(
                "general bevel requires closed manifold vertex fans (valence >= 3)",
            ));
        }
        // Order sectors cyclically: after sector S with incoming edge (S.in_nb -> v),
        // the next CCW sector has outgoing edge (v -> S.in_nb), i.e. next.out_nb == S.in_nb.
        let mut ordered = Vec::with_capacity(incident_corners.len());
        let mut cur = incident_corners[0];
        let mut used = BTreeSet::new();
        for _ in 0..incident_corners.len() {
            if !used.insert((cur.face, cur.ring, cur.corner_idx)) {
                return Err(unsupported("non-manifold fan around beveled vertex"));
            }
            ordered.push(cur);
            let Some(&next_he) = half_edges.get(&(v, cur.in_nb)) else {
                return Err(unsupported(
                    "general bevel does not support open boundary vertices",
                ));
            };
            let next_ring = &face_rings[&next_he.face][next_he.ring];
            let n = next_ring.len();
            let ci = next_he.pos_u;
            cur = Sector {
                face: next_he.face,
                ring: next_he.ring,
                corner_idx: ci,
                in_nb: next_ring[(ci + n - 1) % n],
                out_nb: next_ring[(ci + 1) % n],
            };
        }
        if ordered.len() != incident_corners.len() || cur.face != ordered[0].face {
            return Err(unsupported(
                "general bevel requires single closed fan around every beveled vertex",
            ));
        }
        vertex_sectors.insert(v, ordered);
    }

    // 4. Allocate output mesh, preserving untouched vertices and creating split corner/slide vertices.
    let mut out = PolyMesh::default();
    let mut next_id = 1u64;
    let mut alloc_vid = |mesh: &mut PolyMesh, pos: [f64; 3]| -> Result<VertexId, ModelError> {
        let vid = VertexId(next_id);
        next_id += 1;
        mesh.vertices.insert(vid, to_f32_pos(pos)?);
        Ok(vid)
    };

    // Copy original vertices that are kept (untouched vertices, plus any affected vertex kept by
    // an unselected-pair sector). Map original VertexId -> new VertexId.
    let mut orig_vid_map = BTreeMap::<VertexId, VertexId>::new();
    let mut orig_pos_f64 = BTreeMap::<VertexId, [f64; 3]>::new();
    for (&vid, &p) in &source.vertices {
        let pf = p.map(f64::from);
        orig_pos_f64.insert(vid, pf);
        if !affected_verts.contains(&vid) {
            let nvid = alloc_vid(&mut out, pf)?;
            orig_vid_map.insert(vid, nvid);
        }
    }

    // Slide vertices along unselected edges `(v, nb)` adjacent to at least one selected edge at `v`.
    // Keyed by directed `(v, nb)` because `v` slides toward `nb` along edge `{v, nb}`.
    let mut slide_verts = BTreeMap::<(VertexId, VertexId), (VertexId, [f64; 3])>::new();
    // Miter vertices inside sectors `(face, ring, corner_idx)` where both incident edges are selected.
    // Maps `(face, ring, corner_idx)` -> replacement vertex list `[VertexId]` in ring order!
    let mut corner_replacements = BTreeMap::<(FaceId, usize, usize), Vec<VertexId>>::new();
    // Rail endpoint lookup: for each directed half-edge `(u -> v)` belonging to a selected edge,
    // record the VertexId at `u` and at `v` inside that half-edge's face!
    let mut half_edge_rail_start = BTreeMap::<(VertexId, VertexId), VertexId>::new();
    let mut half_edge_rail_end = BTreeMap::<(VertexId, VertexId), VertexId>::new();
    let mut vid_pos_f64 = BTreeMap::<VertexId, [f64; 3]>::new();
    for (&old_v, &new_v) in &orig_vid_map {
        vid_pos_f64.insert(new_v, orig_pos_f64[&old_v]);
    }

    // Track corner boundary ring descriptors per affected vertex for Step 6.
    // Each entry around `v` in outward-CCW order is either:
    // - A vertex directly on the opening (miter vertex `M`, slide vertex `S`, or kept original `v`)
    // - Across a selected edge `E = {v, nb}`, the transition from `rail_end(nb -> v)` to
    //   `rail_start(v -> nb)` (which expands into intermediate Bezier arc points when `segments >= 2`).
    let mut vertex_corner_transitions =
        BTreeMap::<VertexId, Vec<(VertexId, Option<[VertexId; 2]>)>>::new();

    for (&v, sectors) in &vertex_sectors {
        let pv = orig_pos_f64[&v];
        let k = sectors.len();

        // In our outward-CCW sector order:
        //   sector[i].in_nb == sector[(i + 1) % k].out_nb
        // So the shared edge between sector[i] and sector[i+1] is `{v, sectors[i].in_nb}`.
        // First, create slide vertices on every UNSELECTED edge `{v, nb}` incident to `v`.
        // Sliding all incident unselected edges cleanly trims multi-triangle Boolean/valence-4+
        // fans without leaving protruding corner spikes.
        for i in 0..k {
            let s_prev = sectors[i];
            let s_next = sectors[(i + 1) % k];
            let nb = s_prev.in_nb;
            debug_assert_eq!(nb, s_next.out_nb);
            let ek = key([v, nb]);
            if selected_edges.contains(&ek) {
                continue;
            }
            let prev_other_sel = selected_edges.contains(&key([v, s_prev.out_nb]));
            let next_other_sel = selected_edges.contains(&key([v, s_next.in_nb]));
            let p_nb = orig_pos_f64[&nb];
            let edge_vec = sub3(p_nb, pv);
            let edge_len = norm3(edge_vec);
            let Some(u_edge) = normalize3(edge_vec) else {
                return Err(invalid("zero-length edge incident to beveled vertex"));
            };
            // Compute slide distance along `{v, nb}` so perpendicular offset from selected neighbor
            // edge(s) matches `w`, clamped safely within `0.45 * edge_len`.
            let mut t_req = w;
            if prev_other_sel
                && let Some(u_sel) = normalize3(sub3(orig_pos_f64[&s_prev.out_nb], pv))
            {
                let sin_a = norm3(cross(u_edge, u_sel)).max(0.35);
                t_req = t_req.max(w / sin_a);
            }
            if next_other_sel && let Some(u_sel) = normalize3(sub3(orig_pos_f64[&s_next.in_nb], pv))
            {
                let sin_a = norm3(cross(u_edge, u_sel)).max(0.35);
                t_req = t_req.max(w / sin_a);
            }
            let t = t_req.min(0.45 * edge_len).min(2.5 * w);
            let p_slide = add3(pv, scale3(u_edge, t));
            let svid = alloc_vid(&mut out, p_slide)?;
            vid_pos_f64.insert(svid, p_slide);
            slide_verts.insert((v, nb), (svid, p_slide));
        }

        let sector_is_convex = |sec: &Sector| -> bool {
            let nf = face_normals[&sec.face];
            let Some(u_in) = normalize3(sub3(orig_pos_f64[&sec.in_nb], pv)) else {
                return false;
            };
            let Some(u_out) = normalize3(sub3(orig_pos_f64[&sec.out_nb], pv)) else {
                return false;
            };
            dot(nf, cross(u_out, u_in)) > 1e-6
        };

        // Only non-convex (reflex/concave) `(unselected, unselected)` sectors keep original `v`
        // so concave fillet wedges sit strictly outside the face without coplanar overlap.
        // Strictly convex `(unselected, unselected)` sectors cut cleanly across `[s_in, s_out]`.
        let needs_orig_v = sectors.iter().any(|sec| {
            !selected_edges.contains(&key([v, sec.in_nb]))
                && !selected_edges.contains(&key([v, sec.out_nb]))
                && !sector_is_convex(sec)
        });
        let kept_v = if needs_orig_v {
            let nvid = alloc_vid(&mut out, pv)?;
            vid_pos_f64.insert(nvid, pv);
            Some(nvid)
        } else {
            None
        };

        // Now assign each sector its corner replacement(s) and record rail endpoints & corner cycle.
        let mut transitions: Vec<(VertexId, Option<[VertexId; 2]>)> = Vec::with_capacity(k * 2);
        for sec in sectors {
            let sel_in = selected_edges.contains(&key([v, sec.in_nb]));
            let sel_out = selected_edges.contains(&key([v, sec.out_nb]));
            let repl: Vec<VertexId> = match (sel_in, sel_out) {
                (true, true) => {
                    // Exact planar miter inside sector face (works for both convex & concave/hole corners!).
                    let nf = face_normals[&sec.face];
                    let v_in = sub3(orig_pos_f64[&sec.in_nb], pv);
                    let v_out = sub3(orig_pos_f64[&sec.out_nb], pv);
                    let len_in = norm3(v_in);
                    let len_out = norm3(v_out);
                    let Some(u_in) = normalize3(v_in) else {
                        return Err(invalid("degenerate incoming bevel edge"));
                    };
                    let Some(u_out) = normalize3(v_out) else {
                        return Err(invalid("degenerate outgoing bevel edge"));
                    };
                    let sin_theta = dot(nf, cross(u_out, u_in));
                    let raw_disp = if sin_theta.abs() > 0.08 {
                        scale3(add3(u_out, u_in), w / sin_theta)
                    } else {
                        // Nearly 180° collinear seam vertex: offset perpendicularly inward.
                        let avg_dir = normalize3(sub3(u_out, u_in)).unwrap_or(u_out);
                        let inward = normalize3(cross(nf, avg_dir)).unwrap_or([0.0; 3]);
                        scale3(inward, w)
                    };
                    let max_disp = (2.5 * w).min(0.45 * len_in.min(len_out));
                    let disp_len = norm3(raw_disp);
                    let disp = if disp_len > max_disp && disp_len > 1e-12 {
                        scale3(raw_disp, max_disp / disp_len)
                    } else {
                        raw_disp
                    };
                    let p_miter = add3(pv, disp);
                    let mvid = alloc_vid(&mut out, p_miter)?;
                    vid_pos_f64.insert(mvid, p_miter);
                    vec![mvid]
                }
                (true, false) => {
                    let (svid, _) = slide_verts[&(v, sec.out_nb)];
                    vec![svid]
                }
                (false, true) => {
                    let (svid, _) = slide_verts[&(v, sec.in_nb)];
                    vec![svid]
                }
                (false, false) => {
                    let (s_in, _) = slide_verts[&(v, sec.in_nb)];
                    let (s_out, _) = slide_verts[&(v, sec.out_nb)];
                    if sector_is_convex(sec) {
                        vec![s_in, s_out]
                    } else {
                        let kv = kept_v.expect("kept_v allocated for non-convex unselected sector");
                        vec![s_in, kv, s_out]
                    }
                }
            };

            // Record bevel rail endpoints for any selected edge bordering this sector.
            if sel_in {
                half_edge_rail_end.insert((sec.in_nb, v), *repl.first().unwrap());
            }
            if sel_out {
                half_edge_rail_start.insert((v, sec.out_nb), *repl.last().unwrap());
            }

            // Record CCW corner cycle contribution around `v`:
            // Going from `sec` to `next_sec` crosses `sec.in_nb` (the incoming edge of `sec`).
            // Within `sec`, in outward-CCW order around `v`, we traverse from `sec.out_nb` side
            // toward `sec.in_nb` side, which is the REVERSE of `repl` (`repl.last()` -> `repl.first()`).
            match (sel_in, sel_out) {
                (true, true) => {
                    transitions.push((repl[0], Some(key([v, sec.in_nb]))));
                }
                (true, false) => {
                    transitions.push((repl[0], Some(key([v, sec.in_nb]))));
                }
                (false, true) => {
                    transitions.push((repl[0], None));
                }
                (false, false) => {
                    for &rv in repl.iter().rev() {
                        transitions.push((rv, None));
                    }
                }
            }

            corner_replacements.insert((sec.face, sec.ring, sec.corner_idx), repl);
        }
        vertex_corner_transitions.insert(v, transitions);
    }

    // 5. Rebuild every original face (preserving outer ring, hole rings, materials, shading).
    //    Vertices, faces, and edges share one global persistent ID namespace (`out.next_id`).
    let push_face = |mesh: &mut PolyMesh,
                     next_id: &mut u64,
                     verts: Vec<VertexId>,
                     hole_starts: Vec<u32>,
                     hole_names: Vec<String>,
                     material: u32,
                     shading: FaceShading|
     -> FaceId {
        let fid = FaceId(*next_id);
        *next_id += 1;
        let uv_len = verts.len();
        mesh.faces.insert(
            fid,
            PolyFace {
                vertices: verts,
                corner_uvs: vec![[0.0, 0.0]; uv_len],
                material,
                shading,
                quad_diagonal: None,
                hole_starts,
                hole_names,
            },
        );
        fid
    };

    for (&orig_fid, orig_face) in &source.faces {
        let rings = &face_rings[&orig_fid];
        let mut new_verts = Vec::new();
        let mut new_hole_starts = Vec::new();
        for (ridx, ring) in rings.iter().enumerate() {
            if ridx > 0 {
                new_hole_starts.push(new_verts.len() as u32);
            }
            for (cidx, &old_v) in ring.iter().enumerate() {
                if let Some(repl) = corner_replacements.get(&(orig_fid, ridx, cidx)) {
                    new_verts.extend_from_slice(repl);
                } else {
                    new_verts.push(orig_vid_map[&old_v]);
                }
            }
        }
        push_face(
            &mut out,
            &mut next_id,
            new_verts,
            new_hole_starts,
            orig_face.hole_names.clone(),
            orig_face.material,
            orig_face.shading,
        );
    }

    // 6. Emit bevel strips along every selected edge (1-segment chamfer or multi-segment Bezier arc).
    //    Canonicalize intermediate arc vertices at endpoint `v` by `(v, min_a, max_b, s_canonical)`
    //    so consecutive selected edges around a loop share identical profile vertices!
    let mut arc_cache = BTreeMap::<(VertexId, VertexId, VertexId, u32), VertexId>::new();
    #[allow(clippy::too_many_arguments)]
    fn get_arc_vertex(
        mesh: &mut PolyMesh,
        next_id: &mut u64,
        vid_pos_f64: &mut BTreeMap<VertexId, [f64; 3]>,
        orig_pos_f64: &BTreeMap<VertexId, [f64; 3]>,
        arc_cache: &mut BTreeMap<(VertexId, VertexId, VertexId, u32), VertexId>,
        segments: u32,
        orig_v: VertexId,
        rail_a: VertexId,
        rail_b: VertexId,
        step: u32,
    ) -> Result<VertexId, ModelError> {
        if step == 0 {
            return Ok(rail_a);
        }
        if step == segments {
            return Ok(rail_b);
        }
        let (ca, cb, cs) = if rail_a <= rail_b {
            (rail_a, rail_b, step)
        } else {
            (rail_b, rail_a, segments - step)
        };
        if let Some(&existing) = arc_cache.get(&(orig_v, ca, cb, cs)) {
            return Ok(existing);
        }
        let t = f64::from(cs) / f64::from(segments);
        let omt = 1.0 - t;
        let pa = vid_pos_f64[&ca];
        let pb = vid_pos_f64[&cb];
        let po = orig_pos_f64[&orig_v];
        let pos = add3(
            add3(scale3(pa, omt * omt), scale3(po, 2.0 * omt * t)),
            scale3(pb, t * t),
        );
        let avid = VertexId(*next_id);
        *next_id += 1;
        mesh.vertices.insert(avid, to_f32_pos(pos)?);
        vid_pos_f64.insert(avid, pos);
        arc_cache.insert((orig_v, ca, cb, cs), avid);
        Ok(avid)
    }

    let mut bevel_faces = Vec::new();
    for &[u, v] in &selected_edges {
        let u_a = half_edge_rail_start[&(u, v)];
        let v_a = half_edge_rail_end[&(u, v)];
        let v_b = half_edge_rail_start[&(v, u)];
        let u_b = half_edge_rail_end[&(v, u)];

        let mat_a = source.faces[&half_edges[&(u, v)].face].material;
        let shade = if segments >= 2 {
            FaceShading::Smooth
        } else {
            FaceShading::Flat
        };

        let mut u_rail = Vec::with_capacity(segments as usize + 1);
        let mut v_rail = Vec::with_capacity(segments as usize + 1);
        for s in 0..=segments {
            u_rail.push(get_arc_vertex(
                &mut out,
                &mut next_id,
                &mut vid_pos_f64,
                &orig_pos_f64,
                &mut arc_cache,
                segments,
                u,
                u_a,
                u_b,
                s,
            )?);
            v_rail.push(get_arc_vertex(
                &mut out,
                &mut next_id,
                &mut vid_pos_f64,
                &orig_pos_f64,
                &mut arc_cache,
                segments,
                v,
                v_a,
                v_b,
                s,
            )?);
        }

        for s in 0..(segments as usize) {
            let quad = [v_rail[s], u_rail[s], u_rail[s + 1], v_rail[s + 1]];
            let p4 = quad.map(|vid| vid_pos_f64[&vid]);
            if quad_is_coplanar_convex(p4) {
                bevel_faces.push(push_face(
                    &mut out,
                    &mut next_id,
                    quad.to_vec(),
                    Vec::new(),
                    Vec::new(),
                    mat_a,
                    shade,
                ));
            } else {
                // Choose the diagonal `(0,2)` vs `(1,3)` with larger minimum triangle area.
                let area02 = norm3(cross(sub3(p4[1], p4[0]), sub3(p4[2], p4[0])))
                    .min(norm3(cross(sub3(p4[2], p4[0]), sub3(p4[3], p4[0]))));
                let area13 = norm3(cross(sub3(p4[2], p4[1]), sub3(p4[3], p4[1])))
                    .min(norm3(cross(sub3(p4[3], p4[1]), sub3(p4[0], p4[1]))));
                let (t0, t1) = if area02 >= area13 {
                    (
                        vec![quad[0], quad[1], quad[2]],
                        vec![quad[0], quad[2], quad[3]],
                    )
                } else {
                    (
                        vec![quad[0], quad[1], quad[3]],
                        vec![quad[1], quad[2], quad[3]],
                    )
                };
                bevel_faces.push(push_face(
                    &mut out,
                    &mut next_id,
                    t0,
                    Vec::new(),
                    Vec::new(),
                    mat_a,
                    shade,
                ));
                bevel_faces.push(push_face(
                    &mut out,
                    &mut next_id,
                    t1,
                    Vec::new(),
                    Vec::new(),
                    mat_a,
                    shade,
                ));
            }
        }
    }

    // 7. Emit corner patches at every affected vertex where the bevel leaves a polygon opening.
    let mut corner_faces = Vec::new();
    for (&v, transitions) in &vertex_corner_transitions {
        // Expand transitions into the exact ordered corner boundary loop (including intermediate
        // Bezier arc vertices across each selected edge when `segments >= 2`).
        let mut loop_verts: Vec<VertexId> = Vec::new();
        let n_tr = transitions.len();
        for idx in 0..n_tr {
            let (curr_v, sel_edge_opt) = transitions[idx];
            if loop_verts.last().copied() != Some(curr_v) {
                loop_verts.push(curr_v);
            }
            if sel_edge_opt.is_some() && segments >= 2 {
                let next_v = transitions[(idx + 1) % n_tr].0;
                if curr_v != next_v {
                    for s in 1..segments {
                        let mid = get_arc_vertex(
                            &mut out,
                            &mut next_id,
                            &mut vid_pos_f64,
                            &orig_pos_f64,
                            &mut arc_cache,
                            segments,
                            v,
                            curr_v,
                            next_v,
                            s,
                        )?;
                        if loop_verts.last().copied() != Some(mid) {
                            loop_verts.push(mid);
                        }
                    }
                }
            }
        }
        while loop_verts.len() > 1 && loop_verts.first() == loop_verts.last() {
            loop_verts.pop();
        }
        // Collapse any back-and-forth hairpin `[..., A, B, A, ...]` that arises when two bevel
        // strips meet directly along a shared multi-segment ridge (e.g., 2-edge loop around a hole).
        loop {
            let mut collapsed = false;
            let len = loop_verts.len();
            if len >= 2 {
                for i in 0..len {
                    let prev = (i + len - 1) % len;
                    let next = (i + 1) % len;
                    if loop_verts[prev] == loop_verts[next] {
                        // Remove `i` and `next` (leaving one copy of `prev`).
                        let (hi, lo) = if i > next { (i, next) } else { (next, i) };
                        loop_verts.remove(hi);
                        loop_verts.remove(lo);
                        collapsed = true;
                        break;
                    }
                }
            }
            if !collapsed {
                break;
            }
        }

        if loop_verts.len() < 3 {
            continue;
        }
        let mat = source.faces[&vertex_sectors[&v][0].face].material;
        let shade = if segments >= 2 {
            FaceShading::Smooth
        } else {
            FaceShading::Flat
        };

        if loop_verts.len() == 3
            || (loop_verts.len() == 4
                && quad_is_coplanar_convex([
                    vid_pos_f64[&loop_verts[0]],
                    vid_pos_f64[&loop_verts[1]],
                    vid_pos_f64[&loop_verts[2]],
                    vid_pos_f64[&loop_verts[3]],
                ]))
        {
            corner_faces.push(push_face(
                &mut out,
                &mut next_id,
                loop_verts,
                Vec::new(),
                Vec::new(),
                mat,
                shade,
            ));
        } else {
            // General valence-4+ or multi-segment curved corner patch: star-triangulate around
            // a smooth corner apex so every emitted face is strictly planar and watertight.
            let mut avg = [0.0f64; 3];
            for &lv in &loop_verts {
                avg = add3(avg, vid_pos_f64[&lv]);
            }
            let inv = 1.0 / loop_verts.len() as f64;
            avg = scale3(avg, inv);
            let center_pos = if segments >= 2 {
                // Pull smooth corner cap slightly toward the original corner along the Bezier dome.
                add3(scale3(avg, 0.72), scale3(orig_pos_f64[&v], 0.28))
            } else {
                avg
            };
            let center_vid = VertexId(next_id);
            next_id += 1;
            out.vertices.insert(center_vid, to_f32_pos(center_pos)?);
            vid_pos_f64.insert(center_vid, center_pos);
            let m = loop_verts.len();
            for i in 0..m {
                corner_faces.push(push_face(
                    &mut out,
                    &mut next_id,
                    vec![center_vid, loop_verts[i], loop_verts[(i + 1) % m]],
                    Vec::new(),
                    Vec::new(),
                    mat,
                    shade,
                ));
            }
        }
    }

    // 8. Rebuild topological edges cleanly and certify strict manifoldness + 0 self-intersections.
    out.next_id = next_id;
    rebuild_edges_with_boundary(&mut out)?;
    // Preserve crease/seam tags on surviving original edges if any.
    for edge in source.edges.values() {
        if !edge.seam && edge.crease == 0.0 {
            continue;
        }
        if let (Some(&na), Some(&nb)) = (
            orig_vid_map.get(&edge.vertices[0]),
            orig_vid_map.get(&edge.vertices[1]),
        ) {
            let nk = key([na, nb]);
            for out_edge in out.edges.values_mut() {
                if key(out_edge.vertices) == nk {
                    out_edge.seam |= edge.seam;
                    out_edge.crease = out_edge.crease.max(edge.crease);
                    break;
                }
            }
        }
    }
    validate(&out)?;
    Ok((out, bevel_faces, corner_faces))
}

/// Bevel arbitrary `edges` on `mesh` with automatic geometric width clamping (`auto_clamp`)
/// and general-topology fallback supporting valence-4+ vertices, holed faces, and Boolean seam loops.
pub fn general_bevel_edges(
    mesh: &PolyMesh,
    edges: &[EdgeId],
    width: f32,
    segments: u32,
    auto_clamp: bool,
) -> Result<GeneralBevelResult, ModelError> {
    validate(mesh)?;
    if edges.is_empty() {
        return Err(invalid("general_bevel_edges requires at least one edge"));
    }
    if !width.is_finite() || width <= 0.0 {
        return Err(invalid(
            "general_bevel_edges requires positive finite width",
        ));
    }
    if !(1..=16).contains(&segments) {
        return Err(invalid("general_bevel_edges segments must be in 1..=16"));
    }

    // Deduplicate requested edge IDs deterministically.
    let dedup_edges: Vec<EdgeId> = edges
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    for eid in &dedup_edges {
        if !mesh.edges.contains_key(eid) {
            return Err(invalid(format!("unknown bevel edge {eid:?}")));
        }
    }

    let safe_upper = if auto_clamp {
        compute_safe_bevel_width(mesh, &dedup_edges, width)
    } else {
        width
    };
    if !safe_upper.is_finite() || safe_upper <= 0.0 {
        return Err(invalid("bevel edges have zero safe clearance width"));
    }

    // 1. Try specialized exact bevel planners first (fast path for trivalent planar CAD corners).
    if let Some(planned) = try_plan_bevel_component(mesh, &dedup_edges, safe_upper, segments, true)
        && let Some(eval_mesh) = planned.evaluated_mesh
        && validate(&eval_mesh).is_ok()
    {
        return Ok(GeneralBevelResult {
            mesh: eval_mesh,
            requested_width: width,
            applied_width: safe_upper,
            clamped: safe_upper < width * (1.0 - 1e-6),
            segments,
            strategy: planned.kernel_op,
            bevel_faces: Vec::new(),
            corner_faces: Vec::new(),
        });
    }

    // If auto_clamp is enabled and the specialized planner works at a smaller width (binary-search
    // backoff for tight trivalent flanges where specialized exact bevels succeed cleanly), use it!
    if auto_clamp
        && try_plan_bevel_component(mesh, &dedup_edges, safe_upper * 0.05, segments, false)
            .is_some()
    {
        let mut lo = safe_upper * 0.05;
        let mut hi = safe_upper;
        let mut best: Option<(f32, &'static str, PolyMesh)> = None;
        for _ in 0..7 {
            let mid = 0.5 * (lo + hi);
            if let Some(planned) = try_plan_bevel_component(mesh, &dedup_edges, mid, segments, true)
                && let Some(eval_mesh) = planned.evaluated_mesh
                && validate(&eval_mesh).is_ok()
            {
                best = Some((mid, planned.kernel_op, eval_mesh));
                lo = mid;
            } else {
                hi = mid;
            }
        }
        if let Some((applied, strategy, eval_mesh)) = best {
            return Ok(GeneralBevelResult {
                mesh: eval_mesh,
                requested_width: width,
                applied_width: applied,
                clamped: applied < width * (1.0 - 1e-6),
                segments,
                strategy,
                bevel_faces: Vec::new(),
                corner_faces: Vec::new(),
            });
        }
    }

    // 2. General half-edge / corner-fan topological bevel (handles valence-4+, holed faces,
    //    Boolean intersection seam loops, concave corners, and multi-segment fillets).
    let mut attempt_w = safe_upper;
    let max_attempts = if auto_clamp { 8 } else { 1 };
    let mut last_err: Option<ModelError> = None;

    for _ in 0..max_attempts {
        match build_general_topological_bevel(mesh, &dedup_edges, attempt_w, segments) {
            Ok((out_mesh, bevel_faces, corner_faces)) => {
                return Ok(GeneralBevelResult {
                    mesh: out_mesh,
                    requested_width: width,
                    applied_width: attempt_w,
                    clamped: attempt_w < width * (1.0 - 1e-6),
                    segments,
                    strategy: "general_topological_bevel",
                    bevel_faces,
                    corner_faces,
                });
            }
            Err(err) => {
                last_err = Some(err);
                attempt_w *= 0.6;
                if !attempt_w.is_finite() || attempt_w <= 1e-6 {
                    break;
                }
            }
        }
    }

    Err(last_err.unwrap_or_else(|| invalid("general_bevel_edges failed")))
}
