//! Curved hard-surface detailing and kitbash stamping along exact surface tangent frames.
//!
//! Places deterministic, closed, outward-wound procedural geometry (`Rivet`, `HexBolt`,
//! `RunePlate`, `BevelTrim`, `Buckle`, `Strap`, `PanelSeam`, `Molding`) aligned to local
//! orthonormal `(tangent, bitangent, normal)` frames sampled at explicit `(face_id, barycentric)`
//! locations, world-point surface projections, authored edge loops, or geodesic surface strips.

use crate::{
    FaceId, FaceShading, ModelError, PolyMesh, VertexId, add_face, add_vertex, face_triangles,
    invalid, rebuild_edges_with_boundary, validate,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const MAX_DETAIL_STAMPS: usize = 512;

/// Procedural hard-surface detail geometry archetype stamped onto a mesh surface.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum DetailStampKind {
    Rivet,
    HexBolt,
    RunePlate,
    BevelTrim,
    Buckle,
    Strap,
    PanelSeam,
    Molding,
}

impl DetailStampKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Rivet => "rivet",
            Self::HexBolt => "hex_bolt",
            Self::RunePlate => "rune_plate",
            Self::BevelTrim => "bevel_trim",
            Self::Buckle => "buckle",
            Self::Strap => "strap",
            Self::PanelSeam => "panel_seam",
            Self::Molding => "molding",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, ModelError> {
        match raw {
            "rivet" => Ok(Self::Rivet),
            "hex_bolt" => Ok(Self::HexBolt),
            "rune_plate" => Ok(Self::RunePlate),
            "bevel_trim" => Ok(Self::BevelTrim),
            "buckle" => Ok(Self::Buckle),
            "strap" => Ok(Self::Strap),
            "panel_seam" => Ok(Self::PanelSeam),
            "molding" => Ok(Self::Molding),
            other => Err(invalid(format!(
                "unknown DetailStampKind {other:?}; expected rivet, hex_bolt, rune_plate, bevel_trim, buckle, strap, panel_seam, or molding"
            ))),
        }
    }
}

/// Explicit `(face_id, barycentric)` surface anchor for [`DetailPlacementMode::FaceBarycentric`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FaceBarycentricAnchor {
    pub face_id: FaceId,
    /// Barycentric weights `[u, v, w]` on the face's first triangle (normalized if positive sum).
    pub barycentric: [f32; 3],
    /// Optional local in-plane rotation in degrees around the surface normal.
    #[serde(default)]
    pub tangent_angle_deg: f32,
}

/// Strategy for resolving surface placement stations and local tangent frames.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum DetailPlacementMode {
    /// Explicit `(face_id, barycentric)` surface anchors.
    FaceBarycentric { anchors: Vec<FaceBarycentricAnchor> },
    /// Project each world-space 3D point onto the closest surface triangle of the target mesh.
    WorldPoints {
        points: Vec<[f32; 3]>,
        #[serde(default)]
        tangent_hint: Option<[f32; 3]>,
    },
    /// Sample `count` evenly spaced stations along an ordered vertex/edge loop on the mesh.
    EdgeLoop {
        vertices: Vec<VertexId>,
        count: usize,
        #[serde(default = "default_true")]
        closed: bool,
        #[serde(default = "default_true")]
        align_tangent_to_path: bool,
    },
    /// Sample `count` evenly spaced stations projected along a surface strip between two 3D points.
    GeodesicStrip {
        start_point: [f32; 3],
        end_point: [f32; 3],
        count: usize,
        #[serde(default = "default_true")]
        align_tangent_to_path: bool,
    },
}

fn default_true() -> bool {
    true
}

/// Complete specification for stamping procedural details onto a curved surface via [`stamp_surface_details`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SurfaceDetailSpec {
    pub kind: DetailStampKind,
    pub placement: DetailPlacementMode,
    /// Characteristic width/diameter of each detail stamp in model units (default `0.08`).
    #[serde(default = "default_scale")]
    pub scale: f32,
    /// Outward protrusion height along the local surface normal (default `0.03`).
    #[serde(default = "default_height")]
    pub height: f32,
    /// Optional tangent-axis length for elongated stamps (`BevelTrim`, `Strap`, `PanelSeam`, `Molding`, `RunePlate`, `Buckle`).
    #[serde(default)]
    pub length: Option<f32>,
    /// Tiny outward clearance along `+normal` to avoid coplanar/self-intersecting contact (default `0.0005`).
    #[serde(default = "default_surface_offset")]
    pub surface_offset: f32,
    /// Optional material slot assigned to all stamped faces (defaults to `max_existing_slot + 1`).
    #[serde(default)]
    pub material_slot: Option<u32>,
    /// Semantic selection/role name reported for stamped faces (default `"stamped_details"`).
    #[serde(default = "default_selection_name")]
    pub selection_name: String,
    /// UV tile scaling multiplier applied within `[0, 1]` (default `1.0`).
    #[serde(default = "default_uv_scale")]
    pub uv_scale: f32,
}

fn default_scale() -> f32 {
    0.08
}
fn default_height() -> f32 {
    0.03
}
fn default_surface_offset() -> f32 {
    0.0005
}
fn default_selection_name() -> String {
    "stamped_details".to_owned()
}
fn default_uv_scale() -> f32 {
    1.0
}

impl SurfaceDetailSpec {
    pub fn new(kind: DetailStampKind, placement: DetailPlacementMode) -> Self {
        Self {
            kind,
            placement,
            scale: default_scale(),
            height: default_height(),
            length: None,
            surface_offset: default_surface_offset(),
            material_slot: None,
            selection_name: default_selection_name(),
            uv_scale: default_uv_scale(),
        }
    }
}

/// Resolved right-handed orthonormal local surface frame for a placed detail stamp.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct StampedTangentFrame {
    pub position: [f32; 3],
    pub tangent: [f32; 3],
    pub bitangent: [f32; 3],
    pub normal: [f32; 3],
    pub source_face: FaceId,
}

/// Summary report returned by [`stamp_surface_details`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct SurfaceDetailReport {
    pub kind: DetailStampKind,
    pub placed_count: usize,
    pub stamped_vertices: usize,
    pub stamped_faces: Vec<FaceId>,
    pub material_slot: u32,
    pub selection_name: String,
    pub frames: Vec<StampedTangentFrame>,
}

#[derive(Clone, Copy)]
struct SurfaceTri {
    face_id: FaceId,
    p0: [f64; 3],
    p1: [f64; 3],
    p2: [f64; 3],
    normal: [f64; 3],
}

fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn add3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn scale3(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn len3(a: [f64; 3]) -> f64 {
    dot3(a, a).sqrt()
}

fn normalize3(a: [f64; 3]) -> Option<[f64; 3]> {
    let l = len3(a);
    if !l.is_finite() || l <= 1e-12 {
        None
    } else {
        Some([a[0] / l, a[1] / l, a[2] / l])
    }
}

fn to_f64(p: [f32; 3]) -> [f64; 3] {
    [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])]
}

fn to_f32(p: [f64; 3]) -> [f32; 3] {
    [p[0] as f32, p[1] as f32, p[2] as f32]
}

type OrthonormalBasis = ([f64; 3], [f64; 3], [f64; 3]);

fn build_orthonormal_frame(
    normal_raw: [f64; 3],
    tangent_hint: Option<[f64; 3]>,
) -> Result<OrthonormalBasis, ModelError> {
    let n = normalize3(normal_raw).ok_or_else(|| invalid("degenerate surface normal"))?;
    let t_candidate = tangent_hint
        .and_then(|h| {
            let proj = sub3(h, scale3(n, dot3(h, n)));
            normalize3(proj)
        })
        .unwrap_or_else(|| {
            let fallback = if n[2].abs() < 0.9 {
                [0.0, 0.0, 1.0]
            } else {
                [1.0, 0.0, 0.0]
            };
            normalize3(cross3(fallback, n)).unwrap_or([1.0, 0.0, 0.0])
        });
    let b = normalize3(cross3(n, t_candidate))
        .ok_or_else(|| invalid("failed to construct orthogonal bitangent"))?;
    let t =
        normalize3(cross3(b, n)).ok_or_else(|| invalid("failed to re-orthogonalize tangent"))?;
    Ok((t, b, n))
}

fn rotate_tangent_around_normal(t: [f64; 3], b: [f64; 3], angle_deg: f64) -> ([f64; 3], [f64; 3]) {
    if angle_deg.abs() <= 1e-9 {
        return (t, b);
    }
    let rad = angle_deg.to_radians();
    let (s, c) = rad.sin_cos();
    let t2 = add3(scale3(t, c), scale3(b, s));
    let b2 = add3(scale3(t, -s), scale3(b, c));
    (t2, b2)
}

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
    add3(a, add3(scale3(ab, v), scale3(ac, w)))
}

fn extract_surface_triangles(mesh: &PolyMesh) -> Result<Vec<SurfaceTri>, ModelError> {
    let mut tris = Vec::new();
    for (&fid, face) in &mesh.faces {
        let local_tris = face_triangles(mesh, face)?;
        for tri in local_tris {
            let p0 = to_f64(mesh.vertices[&face.vertices[tri[0]]]);
            let p1 = to_f64(mesh.vertices[&face.vertices[tri[1]]]);
            let p2 = to_f64(mesh.vertices[&face.vertices[tri[2]]]);
            if let Some(normal) = normalize3(cross3(sub3(p1, p0), sub3(p2, p0))) {
                tris.push(SurfaceTri {
                    face_id: fid,
                    p0,
                    p1,
                    p2,
                    normal,
                });
            }
        }
    }
    if tris.is_empty() {
        return Err(invalid(
            "target mesh contains no non-degenerate surface triangles",
        ));
    }
    Ok(tris)
}

fn project_world_point(point: [f64; 3], tris: &[SurfaceTri]) -> (SurfaceTri, [f64; 3]) {
    let mut best_dist_sq = f64::INFINITY;
    let mut best_tri = tris[0];
    let mut best_pt = tris[0].p0;

    for &tri in tris {
        let q = closest_point_on_triangle(point, tri.p0, tri.p1, tri.p2);
        let d = sub3(point, q);
        let d2 = dot3(d, d);
        if d2 < best_dist_sq - 1e-12 {
            best_dist_sq = d2;
            best_tri = tri;
            best_pt = q;
        }
    }
    (best_tri, best_pt)
}

/// Computes averaged smooth vertex normals from incident faces for edge-loop sampling.
fn compute_vertex_normals(mesh: &PolyMesh) -> BTreeMap<VertexId, [f64; 3]> {
    let mut accum: BTreeMap<VertexId, [f64; 3]> = BTreeMap::new();
    for face in mesh.faces.values() {
        let Ok(tris) = face_triangles(mesh, face) else {
            continue;
        };
        for tri in tris {
            let v0 = face.vertices[tri[0]];
            let v1 = face.vertices[tri[1]];
            let v2 = face.vertices[tri[2]];
            let p0 = to_f64(mesh.vertices[&v0]);
            let p1 = to_f64(mesh.vertices[&v1]);
            let p2 = to_f64(mesh.vertices[&v2]);
            let n = cross3(sub3(p1, p0), sub3(p2, p0));
            for vid in [v0, v1, v2] {
                let entry = accum.entry(vid).or_insert([0.0; 3]);
                *entry = add3(*entry, n);
            }
        }
    }
    accum
        .into_iter()
        .map(|(vid, sum)| (vid, normalize3(sum).unwrap_or([0.0, 0.0, 1.0])))
        .collect()
}

fn resolve_frames(
    mesh: &PolyMesh,
    tris: &[SurfaceTri],
    placement: &DetailPlacementMode,
) -> Result<(Vec<StampedTangentFrame>, Option<f32>), ModelError> {
    let mut frames = Vec::new();
    let mut spacing_hint: Option<f32> = None;

    match placement {
        DetailPlacementMode::FaceBarycentric { anchors } => {
            if anchors.is_empty() || anchors.len() > MAX_DETAIL_STAMPS {
                return Err(invalid(format!(
                    "FaceBarycentric requires 1..={MAX_DETAIL_STAMPS} anchors (got {})",
                    anchors.len()
                )));
            }
            for (idx, anchor) in anchors.iter().enumerate() {
                let face = mesh.faces.get(&anchor.face_id).ok_or_else(|| {
                    invalid(format!(
                        "anchors[{idx}] references unknown face {}",
                        anchor.face_id.0
                    ))
                })?;
                let ftris = face_triangles(mesh, face)?;
                let tri = ftris.first().ok_or_else(|| {
                    invalid(format!("face {} has no triangles", anchor.face_id.0))
                })?;
                let p0 = to_f64(mesh.vertices[&face.vertices[tri[0]]]);
                let p1 = to_f64(mesh.vertices[&face.vertices[tri[1]]]);
                let p2 = to_f64(mesh.vertices[&face.vertices[tri[2]]]);
                let b = anchor.barycentric;
                if b.iter().any(|x| !x.is_finite() || *x < 0.0) {
                    return Err(invalid(format!(
                        "anchors[{idx}] barycentric weights must be finite and >= 0"
                    )));
                }
                let bsum = f64::from(b[0]) + f64::from(b[1]) + f64::from(b[2]);
                if bsum <= 1e-9 {
                    return Err(invalid(format!(
                        "anchors[{idx}] barycentric weights must have positive sum"
                    )));
                }
                let (u, v, w) = (
                    f64::from(b[0]) / bsum,
                    f64::from(b[1]) / bsum,
                    f64::from(b[2]) / bsum,
                );
                let pos = add3(add3(scale3(p0, u), scale3(p1, v)), scale3(p2, w));
                let n = normalize3(cross3(sub3(p1, p0), sub3(p2, p0)))
                    .ok_or_else(|| invalid(format!("face {} is degenerate", anchor.face_id.0)))?;
                let edge_dir = sub3(p1, p0);
                let (t0, b0, n0) = build_orthonormal_frame(n, Some(edge_dir))?;
                if !anchor.tangent_angle_deg.is_finite() {
                    return Err(invalid(format!(
                        "anchors[{idx}] tangent_angle_deg must be finite"
                    )));
                }
                let (t, bit) =
                    rotate_tangent_around_normal(t0, b0, f64::from(anchor.tangent_angle_deg));
                frames.push(StampedTangentFrame {
                    position: to_f32(pos),
                    tangent: to_f32(t),
                    bitangent: to_f32(bit),
                    normal: to_f32(n0),
                    source_face: anchor.face_id,
                });
            }
        }
        DetailPlacementMode::WorldPoints {
            points,
            tangent_hint,
        } => {
            if points.is_empty() || points.len() > MAX_DETAIL_STAMPS {
                return Err(invalid(format!(
                    "WorldPoints requires 1..={MAX_DETAIL_STAMPS} points (got {})",
                    points.len()
                )));
            }
            let hint_f64 = match tangent_hint {
                Some(h) => {
                    if h.iter().any(|x| !x.is_finite()) {
                        return Err(invalid("tangent_hint must contain finite numbers"));
                    }
                    Some(to_f64(*h))
                }
                None => None,
            };
            for (idx, &pt) in points.iter().enumerate() {
                if pt.iter().any(|x| !x.is_finite()) {
                    return Err(invalid(format!(
                        "points[{idx}] must contain finite numbers"
                    )));
                }
                let (tri, proj) = project_world_point(to_f64(pt), tris);
                let default_t = hint_f64.or_else(|| Some(sub3(tri.p1, tri.p0)));
                let (t, b, n) = build_orthonormal_frame(tri.normal, default_t)?;
                frames.push(StampedTangentFrame {
                    position: to_f32(proj),
                    tangent: to_f32(t),
                    bitangent: to_f32(b),
                    normal: to_f32(n),
                    source_face: tri.face_id,
                });
            }
        }
        DetailPlacementMode::EdgeLoop {
            vertices,
            count,
            closed,
            align_tangent_to_path,
        } => {
            if vertices.len() < 2 {
                return Err(invalid("EdgeLoop requires at least 2 vertex IDs"));
            }
            if *count == 0 || *count > MAX_DETAIL_STAMPS {
                return Err(invalid(format!(
                    "EdgeLoop 'count' must be in 1..={MAX_DETAIL_STAMPS} (got {count})"
                )));
            }
            let vnormals = compute_vertex_normals(mesh);
            let mut poly: Vec<([f64; 3], [f64; 3])> = Vec::with_capacity(vertices.len() + 1);
            for (idx, vid) in vertices.iter().enumerate() {
                let &p = mesh.vertices.get(vid).ok_or_else(|| {
                    invalid(format!(
                        "EdgeLoop vertices[{idx}] references unknown vertex {}",
                        vid.0
                    ))
                })?;
                let vn = vnormals.get(vid).copied().unwrap_or([0.0, 0.0, 1.0]);
                poly.push((to_f64(p), vn));
            }
            if *closed && poly.len() >= 2 && len3(sub3(poly[0].0, poly[poly.len() - 1].0)) > 1e-9 {
                poly.push(poly[0]);
            }

            let mut cum = vec![0.0f64; poly.len()];
            for i in 1..poly.len() {
                cum[i] = cum[i - 1] + len3(sub3(poly[i].0, poly[i - 1].0));
            }
            let total_len = *cum.last().unwrap_or(&0.0);
            if total_len <= 1e-9 {
                return Err(invalid("EdgeLoop has zero total arc length"));
            }
            spacing_hint = Some((total_len / (*count as f64).max(1.0) * 0.85) as f32);

            for i in 0..*count {
                let target_s = if *closed {
                    total_len * (i as f64) / (*count as f64)
                } else if *count == 1 {
                    0.5 * total_len
                } else {
                    total_len * (i as f64) / ((*count - 1) as f64)
                };
                let mut seg = 0usize;
                while seg + 1 < cum.len() - 1 && cum[seg + 1] < target_s {
                    seg += 1;
                }
                let seg_len = (cum[seg + 1] - cum[seg]).max(1e-12);
                let alpha = ((target_s - cum[seg]) / seg_len).clamp(0.0, 1.0);
                let pos = add3(
                    scale3(poly[seg].0, 1.0 - alpha),
                    scale3(poly[seg + 1].0, alpha),
                );
                let interp_n = add3(
                    scale3(poly[seg].1, 1.0 - alpha),
                    scale3(poly[seg + 1].1, alpha),
                );
                let path_dir = sub3(poly[seg + 1].0, poly[seg].0);
                let (tri, proj) = project_world_point(pos, tris);
                let use_n = normalize3(interp_n).unwrap_or(tri.normal);
                let hint = if *align_tangent_to_path {
                    Some(path_dir)
                } else {
                    None
                };
                let (t, b, n) = build_orthonormal_frame(use_n, hint)?;
                frames.push(StampedTangentFrame {
                    position: to_f32(proj),
                    tangent: to_f32(t),
                    bitangent: to_f32(b),
                    normal: to_f32(n),
                    source_face: tri.face_id,
                });
            }
        }
        DetailPlacementMode::GeodesicStrip {
            start_point,
            end_point,
            count,
            align_tangent_to_path,
        } => {
            if start_point.iter().any(|x| !x.is_finite())
                || end_point.iter().any(|x| !x.is_finite())
            {
                return Err(invalid(
                    "GeodesicStrip start_point and end_point must contain finite numbers",
                ));
            }
            if *count == 0 || *count > MAX_DETAIL_STAMPS {
                return Err(invalid(format!(
                    "GeodesicStrip 'count' must be in 1..={MAX_DETAIL_STAMPS} (got {count})"
                )));
            }
            let p_start = to_f64(*start_point);
            let p_end = to_f64(*end_point);
            let chord = sub3(p_end, p_start);
            if len3(chord) <= 1e-9 {
                return Err(invalid(
                    "GeodesicStrip start_point and end_point must be distinct",
                ));
            }

            // Trace a finely subdivided surface-projected curve to approximate a geodesic strip,
            // then resample `count` stations by surface arc-length.
            let substeps = (*count * 4).clamp(12, 256);
            let mut curve_pts: Vec<(SurfaceTri, [f64; 3])> = Vec::with_capacity(substeps + 1);
            for s in 0..=substeps {
                let u = (s as f64) / (substeps as f64);
                let raw = add3(scale3(p_start, 1.0 - u), scale3(p_end, u));
                curve_pts.push(project_world_point(raw, tris));
            }

            let mut cum = vec![0.0f64; curve_pts.len()];
            for i in 1..curve_pts.len() {
                cum[i] = cum[i - 1] + len3(sub3(curve_pts[i].1, curve_pts[i - 1].1));
            }
            let total_len = *cum.last().unwrap_or(&0.0);
            spacing_hint = if total_len > 1e-9 {
                Some((total_len / (*count as f64).max(1.0) * 0.85) as f32)
            } else {
                None
            };

            for i in 0..*count {
                let target_s = if *count == 1 {
                    0.5 * total_len
                } else {
                    total_len * (i as f64) / ((*count - 1) as f64)
                };
                let mut seg = 0usize;
                while seg + 1 < cum.len() - 1 && cum[seg + 1] < target_s {
                    seg += 1;
                }
                let seg_len = (cum[seg + 1] - cum[seg]).max(1e-12);
                let alpha = ((target_s - cum[seg]) / seg_len).clamp(0.0, 1.0);
                let sample_pos = add3(
                    scale3(curve_pts[seg].1, 1.0 - alpha),
                    scale3(curve_pts[seg + 1].1, alpha),
                );
                let (tri, proj) = project_world_point(sample_pos, tris);
                let local_dir = sub3(curve_pts[seg + 1].1, curve_pts[seg].1);
                let hint = if *align_tangent_to_path {
                    normalize3(local_dir).or_else(|| normalize3(chord))
                } else {
                    None
                };
                let (t, b, n) = build_orthonormal_frame(tri.normal, hint)?;
                frames.push(StampedTangentFrame {
                    position: to_f32(proj),
                    tangent: to_f32(t),
                    bitangent: to_f32(b),
                    normal: to_f32(n),
                    source_face: tri.face_id,
                });
            }
        }
    }

    Ok((frames, spacing_hint))
}

struct StampBuilder<'a> {
    mesh: &'a mut PolyMesh,
    frame: &'a StampedTangentFrame,
    surface_offset: f64,
    material: u32,
    uv_scale: f32,
    added_vertices: usize,
    added_faces: Vec<FaceId>,
}

impl<'a> StampBuilder<'a> {
    fn to_world(&self, local: [f64; 3]) -> [f32; 3] {
        let p = to_f64(self.frame.position);
        let t = to_f64(self.frame.tangent);
        let b = to_f64(self.frame.bitangent);
        let n = to_f64(self.frame.normal);
        let z = local[2] + self.surface_offset;
        let w = add3(
            p,
            add3(add3(scale3(t, local[0]), scale3(b, local[1])), scale3(n, z)),
        );
        to_f32(w)
    }

    fn uv_clamp(&self, u: f64, v: f64) -> [f32; 2] {
        let s = f64::from(self.uv_scale).clamp(0.05, 1.0);
        let margin = 0.02;
        let uu = margin + (u.clamp(0.0, 1.0) * (1.0 - 2.0 * margin)) * s;
        let vv = margin + (v.clamp(0.0, 1.0) * (1.0 - 2.0 * margin)) * s;
        [uu as f32, vv as f32]
    }

    fn push_vertex(&mut self, local: [f64; 3]) -> Result<VertexId, ModelError> {
        let vid = add_vertex(self.mesh, self.to_world(local))?;
        self.added_vertices += 1;
        Ok(vid)
    }

    fn push_face(
        &mut self,
        verts: Vec<VertexId>,
        uvs: Vec<[f32; 2]>,
        shading: FaceShading,
    ) -> Result<FaceId, ModelError> {
        let fid = add_face(self.mesh, verts, uvs, self.material)?;
        if let Some(f) = self.mesh.faces.get_mut(&fid) {
            f.shading = shading;
        }
        self.added_faces.push(fid);
        Ok(fid)
    }

    /// Builds a closed outward-wound watertight solid from 2+ stacked CCW loops (`z` increasing).
    fn append_stacked_rings(
        &mut self,
        rings: &[Vec<[f64; 3]>],
        side_shading: FaceShading,
    ) -> Result<(), ModelError> {
        debug_assert!(rings.len() >= 2);
        let n = rings[0].len();
        debug_assert!(n >= 3);

        let mut ring_ids: Vec<Vec<VertexId>> = Vec::with_capacity(rings.len());
        for ring in rings {
            let mut ids = Vec::with_capacity(n);
            for &pt in ring {
                ids.push(self.push_vertex(pt)?);
            }
            ring_ids.push(ids);
        }

        // Bottom cap (reversed to point outward along -N).
        let bot_verts: Vec<VertexId> = ring_ids[0].iter().rev().copied().collect();
        let bot_uvs: Vec<[f32; 2]> = (0..n)
            .map(|i| {
                let ang = std::f64::consts::TAU * (i as f64) / (n as f64);
                self.uv_clamp(0.5 + 0.45 * ang.cos(), 0.5 + 0.45 * ang.sin())
            })
            .collect();
        self.push_face(bot_verts, bot_uvs, FaceShading::Flat)?;

        // Side quad strips connecting ring r to ring r+1.
        let r_max = (rings.len() - 1) as f64;
        for r in 0..(rings.len() - 1) {
            let v0 = (r as f64) / r_max;
            let v1 = ((r + 1) as f64) / r_max;
            for i in 0..n {
                let j = (i + 1) % n;
                let u0 = (i as f64) / (n as f64);
                let u1 = ((i + 1) as f64) / (n as f64);
                self.push_face(
                    vec![
                        ring_ids[r][i],
                        ring_ids[r][j],
                        ring_ids[r + 1][j],
                        ring_ids[r + 1][i],
                    ],
                    vec![
                        self.uv_clamp(u0, v0),
                        self.uv_clamp(u1, v0),
                        self.uv_clamp(u1, v1),
                        self.uv_clamp(u0, v1),
                    ],
                    side_shading,
                )?;
            }
        }

        // Top cap (CCW pointing outward along +N).
        let top_verts = ring_ids[rings.len() - 1].clone();
        let top_uvs: Vec<[f32; 2]> = (0..n)
            .map(|i| {
                let ang = std::f64::consts::TAU * (i as f64) / (n as f64);
                self.uv_clamp(0.5 + 0.45 * ang.cos(), 0.5 + 0.45 * ang.sin())
            })
            .collect();
        self.push_face(top_verts, top_uvs, FaceShading::Flat)?;
        Ok(())
    }

    fn rect_ring(x0: f64, x1: f64, y0: f64, y1: f64, z: f64) -> Vec<[f64; 3]> {
        vec![[x0, y0, z], [x1, y0, z], [x1, y1, z], [x0, y1, z]]
    }

    fn poly_ring(sides: usize, radius: f64, z: f64, phase_rad: f64) -> Vec<[f64; 3]> {
        (0..sides)
            .map(|i| {
                let ang = phase_rad + std::f64::consts::TAU * (i as f64) / (sides as f64);
                [radius * ang.cos(), radius * ang.sin(), z]
            })
            .collect()
    }

    /// Builds a closed outward-wound beveled prism swept along X in `[-hl, +hl]` from a CCW 2D (y, z) profile.
    fn append_profile_extrusion_x(
        &mut self,
        half_len: f64,
        profile_yz: &[[f64; 2]],
        end_bevel: f64,
    ) -> Result<(), ModelError> {
        let m = profile_yz.len();
        debug_assert!(m >= 3);
        let mut cy = 0.0;
        let mut cz = 0.0;
        for &[y, z] in profile_yz {
            cy += y;
            cz += z;
        }
        cy /= m as f64;
        cz /= m as f64;

        let inset =
            |pt: [f64; 2], s: f64| -> [f64; 2] { [cy + (pt[0] - cy) * s, cz + (pt[1] - cz) * s] };

        let bevel = end_bevel.min(half_len * 0.25);
        let x_stations: Vec<(f64, f64)> = if bevel > 1e-6 {
            vec![
                (-half_len, 0.88),
                (-half_len + bevel, 1.0),
                (half_len - bevel, 1.0),
                (half_len, 0.88),
            ]
        } else {
            vec![(-half_len, 1.0), (half_len, 1.0)]
        };

        let mut rings: Vec<Vec<VertexId>> = Vec::with_capacity(x_stations.len());
        for &(x, sc) in &x_stations {
            let mut ids = Vec::with_capacity(m);
            for &pt in profile_yz {
                let p = inset(pt, sc);
                ids.push(self.push_vertex([x, p[0], p[1]])?);
            }
            rings.push(ids);
        }

        // Start cap at -half_len (normal points toward -X: reversed profile order when profile_yz is CCW in YZ).
        let start_verts: Vec<VertexId> = rings[0].iter().rev().copied().collect();
        let cap_uvs: Vec<[f32; 2]> = (0..m)
            .map(|i| self.uv_clamp((i as f64) / (m as f64), 0.5))
            .collect();
        self.push_face(start_verts, cap_uvs.clone(), FaceShading::Flat)?;

        // Side strips along X.
        let s_max = (rings.len() - 1) as f64;
        for s in 0..(rings.len() - 1) {
            let u0 = (s as f64) / s_max;
            let u1 = ((s + 1) as f64) / s_max;
            for i in 0..m {
                let j = (i + 1) % m;
                let v0 = (i as f64) / (m as f64);
                let v1 = ((i + 1) as f64) / (m as f64);
                // Check outward winding: along +X, edge (i->j) is CCW in YZ, so (r[s][i], r[s][j], r[s+1][j], r[s+1][i]) points outward!
                self.push_face(
                    vec![rings[s][i], rings[s][j], rings[s + 1][j], rings[s + 1][i]],
                    vec![
                        self.uv_clamp(u0, v0),
                        self.uv_clamp(u0, v1),
                        self.uv_clamp(u1, v1),
                        self.uv_clamp(u1, v0),
                    ],
                    FaceShading::Flat,
                )?;
            }
        }

        // End cap at +half_len (normal points toward +X: CCW in YZ).
        let end_verts = rings[rings.len() - 1].clone();
        self.push_face(end_verts, cap_uvs, FaceShading::Flat)?;
        Ok(())
    }

    /// Builds a closed genus-1 rectangular buckle frame (zero self-intersections, real center opening).
    fn append_buckle_frame(
        &mut self,
        half_l: f64,
        half_w: f64,
        height: f64,
        bar_w: f64,
    ) -> Result<(), ModelError> {
        let il = (half_l - bar_w).max(half_l * 0.25);
        let iw = (half_w - bar_w).max(half_w * 0.25);

        let outer_bot = Self::rect_ring(-half_l, half_l, -half_w, half_w, 0.0);
        let outer_top = Self::rect_ring(
            -half_l + bar_w * 0.12,
            half_l - bar_w * 0.12,
            -half_w + bar_w * 0.12,
            half_w - bar_w * 0.12,
            height,
        );
        let inner_bot = Self::rect_ring(-il, il, -iw, iw, 0.0);
        let inner_top = Self::rect_ring(
            -il - bar_w * 0.08,
            il + bar_w * 0.08,
            -iw - bar_w * 0.08,
            iw + bar_w * 0.08,
            height,
        );

        let mut ob = Vec::with_capacity(4);
        let mut ot = Vec::with_capacity(4);
        let mut ib = Vec::with_capacity(4);
        let mut it = Vec::with_capacity(4);
        for k in 0..4 {
            ob.push(self.push_vertex(outer_bot[k])?);
            ot.push(self.push_vertex(outer_top[k])?);
            ib.push(self.push_vertex(inner_bot[k])?);
            it.push(self.push_vertex(inner_top[k])?);
        }

        let uvs = vec![
            self.uv_clamp(0.0, 0.0),
            self.uv_clamp(1.0, 0.0),
            self.uv_clamp(1.0, 1.0),
            self.uv_clamp(0.0, 1.0),
        ];

        for i in 0..4 {
            let j = (i + 1) % 4;
            // Outer wall (outward)
            self.push_face(
                vec![ob[i], ob[j], ot[j], ot[i]],
                uvs.clone(),
                FaceShading::Flat,
            )?;
            // Top rim (+N)
            self.push_face(
                vec![ot[i], ot[j], it[j], it[i]],
                uvs.clone(),
                FaceShading::Flat,
            )?;
            // Inner wall (pointing inward toward opening center)
            self.push_face(
                vec![it[i], it[j], ib[j], ib[i]],
                uvs.clone(),
                FaceShading::Flat,
            )?;
            // Bottom rim (-N)
            self.push_face(
                vec![ib[i], ib[j], ob[j], ob[i]],
                uvs.clone(),
                FaceShading::Flat,
            )?;
        }
        Ok(())
    }

    fn emit_stamp(
        &mut self,
        kind: DetailStampKind,
        scale: f64,
        height: f64,
        length: f64,
    ) -> Result<(), ModelError> {
        let hs = 0.5 * scale;
        let hl = 0.5 * length;
        match kind {
            DetailStampKind::Rivet => {
                let rings = vec![
                    Self::poly_ring(10, hs, 0.0, 0.0),
                    Self::poly_ring(10, hs * 0.96, height * 0.25, 0.0),
                    Self::poly_ring(10, hs * 0.78, height * 0.32, 0.0),
                    Self::poly_ring(10, hs * 0.68, height * 0.72, 0.0),
                    Self::poly_ring(10, hs * 0.34, height, 0.0),
                ];
                self.append_stacked_rings(&rings, FaceShading::Smooth)?;
            }
            DetailStampKind::HexBolt => {
                let rings = vec![
                    Self::poly_ring(6, hs, 0.0, 0.0),
                    Self::poly_ring(6, hs, height * 0.22, 0.0),
                    Self::poly_ring(6, hs * 0.84, height * 0.26, 0.0),
                    Self::poly_ring(6, hs * 0.84, height * 0.84, 0.0),
                    Self::poly_ring(6, hs * 0.66, height, 0.0),
                ];
                self.append_stacked_rings(&rings, FaceShading::Flat)?;
            }
            DetailStampKind::RunePlate => {
                let rings = vec![
                    Self::rect_ring(-hl, hl, -hs, hs, 0.0),
                    Self::rect_ring(-hl * 0.92, hl * 0.92, -hs * 0.92, hs * 0.92, height * 0.62),
                    Self::rect_ring(-hl * 0.64, hl * 0.64, -hs * 0.45, hs * 0.45, height * 0.70),
                    Self::rect_ring(-hl * 0.52, hl * 0.52, -hs * 0.32, hs * 0.32, height),
                ];
                self.append_stacked_rings(&rings, FaceShading::Flat)?;
            }
            DetailStampKind::BevelTrim => {
                let profile_yz = [
                    [-hs, 0.0],
                    [hs, 0.0],
                    [hs * 0.68, height],
                    [-hs * 0.68, height],
                ];
                self.append_profile_extrusion_x(hl, &profile_yz, scale * 0.14)?;
            }
            DetailStampKind::Buckle => {
                let bar_w = (scale * 0.22).min(length * 0.22);
                self.append_buckle_frame(hl, hs, height, bar_w)?;
            }
            DetailStampKind::Strap => {
                let profile_yz = [
                    [-hs, 0.0],
                    [hs, 0.0],
                    [hs * 0.92, height * 0.65],
                    [hs * 0.55, height],
                    [-hs * 0.55, height],
                    [-hs * 0.92, height * 0.65],
                ];
                self.append_profile_extrusion_x(hl, &profile_yz, scale * 0.10)?;
            }
            DetailStampKind::PanelSeam => {
                // Two disjoint parallel beveled seam flanges straddling a crisp central channel.
                let gap = hs * 0.22;
                let left_prof = [
                    [-hs, 0.0],
                    [-gap, 0.0],
                    [-gap - hs * 0.14, height],
                    [-hs * 0.84, height],
                ];
                let right_prof = [
                    [gap, 0.0],
                    [hs, 0.0],
                    [hs * 0.84, height],
                    [gap + hs * 0.14, height],
                ];
                self.append_profile_extrusion_x(hl, &left_prof, scale * 0.08)?;
                self.append_profile_extrusion_x(hl, &right_prof, scale * 0.08)?;
            }
            DetailStampKind::Molding => {
                // Stepped architectural cornice profile (base fillet + cove + projecting crown).
                let profile_yz = [
                    [-hs, 0.0],
                    [hs, 0.0],
                    [hs, height * 0.28],
                    [hs * 0.72, height * 0.45],
                    [hs * 0.94, height * 0.78],
                    [hs * 0.70, height],
                    [-hs * 0.70, height],
                    [-hs * 0.94, height * 0.78],
                    [-hs * 0.72, height * 0.45],
                    [-hs, height * 0.28],
                ];
                self.append_profile_extrusion_x(hl, &profile_yz, scale * 0.10)?;
            }
        }
        Ok(())
    }
}

/// Exact supremum of underlying surface height `z` over the stamp's local rectangular footprint
/// `[-hl, +hl] x [-hw, +hw]`, preventing coplanar or angled contact on curved/concave/ridged faces.
fn compute_footprint_clearance(
    frame: &StampedTangentFrame,
    tris: &[SurfaceTri],
    half_len: f64,
    half_width: f64,
    max_search_z: f64,
) -> f64 {
    let pos = to_f64(frame.position);
    let t = to_f64(frame.tangent);
    let b = to_f64(frame.bitangent);
    let n = to_f64(frame.normal);
    let hl = half_len * 1.05;
    let hw = half_width * 1.05;
    let mut max_z = 0.0f64;

    let to_local = |p: [f64; 3]| -> [f64; 3] {
        let d = sub3(p, pos);
        [dot3(d, t), dot3(d, b), dot3(d, n)]
    };

    for tri in tris {
        let q0 = to_local(tri.p0);
        let q1 = to_local(tri.p1);
        let q2 = to_local(tri.p2);

        let tz_max = q0[2].max(q1[2]).max(q2[2]);
        let tz_min = q0[2].min(q1[2]).min(q2[2]);
        if tz_max <= max_z || tz_min > max_search_z {
            continue;
        }
        let tx_min = q0[0].min(q1[0]).min(q2[0]);
        let tx_max = q0[0].max(q1[0]).max(q2[0]);
        let ty_min = q0[1].min(q1[1]).min(q2[1]);
        let ty_max = q0[1].max(q1[1]).max(q2[1]);
        if tx_max < -hl || tx_min > hl || ty_max < -hw || ty_min > hw {
            continue;
        }

        // 1. Triangle vertices inside footprint rectangle.
        for q in [q0, q1, q2] {
            if q[0].abs() <= hl && q[1].abs() <= hw && q[2] <= max_search_z {
                max_z = max_z.max(q[2]);
            }
        }

        // 2. Footprint corners inside 2D triangle projection.
        let det = (q1[0] - q0[0]) * (q2[1] - q0[1]) - (q2[0] - q0[0]) * (q1[1] - q0[1]);
        if det.abs() > 1e-12 {
            let inv = 1.0 / det;
            for (cx, cy) in [(-hl, -hw), (hl, -hw), (hl, hw), (-hl, hw)] {
                let w0 = ((q1[0] - cx) * (q2[1] - cy) - (q2[0] - cx) * (q1[1] - cy)) * inv;
                let w1 = ((q2[0] - cx) * (q0[1] - cy) - (q0[0] - cx) * (q2[1] - cy)) * inv;
                let w2 = 1.0 - w0 - w1;
                if w0 >= -1e-6 && w1 >= -1e-6 && w2 >= -1e-6 {
                    let z = w0 * q0[2] + w1 * q1[2] + w2 * q2[2];
                    if z <= max_search_z {
                        max_z = max_z.max(z);
                    }
                }
            }
        }

        // 3. Liang-Barsky clip of each triangle edge against [-hl, hl] x [-hw, hw].
        for (a, b_pt) in [(q0, q1), (q1, q2), (q2, q0)] {
            let dx = b_pt[0] - a[0];
            let dy = b_pt[1] - a[1];
            let mut u0 = 0.0f64;
            let mut u1 = 1.0f64;
            let mut inside = true;
            for (p_val, q_val) in [
                (-dx, a[0] + hl),
                (dx, hl - a[0]),
                (-dy, a[1] + hw),
                (dy, hw - a[1]),
            ] {
                if p_val.abs() <= 1e-12 {
                    if q_val < 0.0 {
                        inside = false;
                        break;
                    }
                } else {
                    let r = q_val / p_val;
                    if p_val < 0.0 {
                        u0 = u0.max(r);
                    } else {
                        u1 = u1.min(r);
                    }
                    if u0 > u1 {
                        inside = false;
                        break;
                    }
                }
            }
            if inside {
                for u in [u0, u1] {
                    let z = a[2] + (b_pt[2] - a[2]) * u;
                    if z <= max_search_z {
                        max_z = max_z.max(z);
                    }
                }
            }
        }
    }
    max_z
}

fn edge_pair_key(a: VertexId, b: VertexId) -> (VertexId, VertexId) {
    if a < b { (a, b) } else { (b, a) }
}

/// Stamp procedural hard-surface details aligned to curved surface tangent frames on `mesh`.
///
/// Preserves all existing vertices, UVs, UV1, vertex colors, seams, creases, and materials on `mesh`,
/// appends closed outward-wound detail geometry tagged with a dedicated `material_slot`, and
/// validates the resulting [`PolyMesh`] via [`crate::validate`].
pub fn stamp_surface_details(
    mesh: &PolyMesh,
    spec: &SurfaceDetailSpec,
) -> Result<(PolyMesh, SurfaceDetailReport), ModelError> {
    if mesh.faces.is_empty() || mesh.vertices.is_empty() {
        return Err(invalid("stamp_surface_details requires a non-empty mesh"));
    }
    if !spec.scale.is_finite() || spec.scale <= 0.0 {
        return Err(invalid(
            "SurfaceDetailSpec::scale must be finite and positive",
        ));
    }
    if !spec.height.is_finite() || spec.height <= 0.0 {
        return Err(invalid(
            "SurfaceDetailSpec::height must be finite and positive",
        ));
    }
    if !spec.surface_offset.is_finite() || spec.surface_offset < 0.0 {
        return Err(invalid(
            "SurfaceDetailSpec::surface_offset must be finite and >= 0",
        ));
    }
    if let Some(len) = spec.length
        && (!len.is_finite() || len <= 0.0)
    {
        return Err(invalid(
            "SurfaceDetailSpec::length must be finite and positive",
        ));
    }
    if !spec.uv_scale.is_finite() || spec.uv_scale <= 0.0 {
        return Err(invalid(
            "SurfaceDetailSpec::uv_scale must be finite and positive",
        ));
    }
    let selection_name = spec.selection_name.trim();
    if selection_name.is_empty() || selection_name.len() > 64 {
        return Err(invalid(
            "SurfaceDetailSpec::selection_name must be non-empty and <= 64 characters",
        ));
    }

    let tris = extract_surface_triangles(mesh)?;
    let (frames, spacing_hint) = resolve_frames(mesh, &tris, &spec.placement)?;
    if frames.is_empty() {
        return Err(invalid(
            "stamp_surface_details resolved zero placement stations",
        ));
    }

    let material_slot = spec.material_slot.unwrap_or_else(|| {
        mesh.faces
            .values()
            .map(|f| f.material)
            .max()
            .map_or(1, |m| m.saturating_add(1))
    });

    // Snapshot existing seam/crease edge attributes so edge rebuild preserves them bit-for-bit.
    let saved_edge_attrs: BTreeMap<(VertexId, VertexId), (bool, f32)> = mesh
        .edges
        .values()
        .filter(|e| e.seam || e.crease != 0.0)
        .map(|e| {
            (
                edge_pair_key(e.vertices[0], e.vertices[1]),
                (e.seam, e.crease),
            )
        })
        .collect();

    let mut out = mesh.clone();
    let default_length = match spec.kind {
        DetailStampKind::Rivet | DetailStampKind::HexBolt => spec.scale,
        DetailStampKind::RunePlate | DetailStampKind::Buckle => spec.scale * 1.6,
        DetailStampKind::BevelTrim
        | DetailStampKind::Strap
        | DetailStampKind::PanelSeam
        | DetailStampKind::Molding => spacing_hint
            .map(|s| s.max(spec.scale * 0.8))
            .unwrap_or(spec.scale * 2.4),
    };
    let stamp_len = f64::from(spec.length.unwrap_or(default_length));
    let stamp_scale = f64::from(spec.scale);
    let stamp_height = f64::from(spec.height);

    let mut total_added_verts = 0usize;
    let mut all_stamped_faces = Vec::new();
    let mut seen_faces = BTreeSet::new();

    for frame in &frames {
        let clearance = compute_footprint_clearance(
            frame,
            &tris,
            0.5 * stamp_len,
            0.5 * stamp_scale,
            stamp_height + stamp_len.max(stamp_scale),
        );
        let effective_offset = f64::from(spec.surface_offset).max(clearance + 1e-3);
        let mut builder = StampBuilder {
            mesh: &mut out,
            frame,
            surface_offset: effective_offset,
            material: material_slot,
            uv_scale: spec.uv_scale,
            added_vertices: 0,
            added_faces: Vec::new(),
        };
        builder.emit_stamp(spec.kind, stamp_scale, stamp_height, stamp_len)?;
        total_added_verts += builder.added_vertices;
        for fid in builder.added_faces {
            if seen_faces.insert(fid) {
                all_stamped_faces.push(fid);
            }
        }
    }

    rebuild_edges_with_boundary(&mut out)?;
    if !saved_edge_attrs.is_empty() {
        for edge in out.edges.values_mut() {
            if let Some(&(seam, crease)) =
                saved_edge_attrs.get(&edge_pair_key(edge.vertices[0], edge.vertices[1]))
            {
                edge.seam = seam;
                edge.crease = crease;
            }
        }
    }

    validate(&out)?;

    let report = SurfaceDetailReport {
        kind: spec.kind,
        placed_count: frames.len(),
        stamped_vertices: total_added_verts,
        stamped_faces: all_stamped_faces,
        material_slot,
        selection_name: selection_name.to_owned(),
        frames,
    };
    Ok((out, report))
}
