//! Body-Conforming Armor Shell Extraction & Draped Stylized Garment Fitting (Mold Phase 28).
//!
//! Eliminates floating/disconnected armor cylinders by:
//!   1. `extract_shell`: selects faces on a target character body mesh matching an anatomical
//!      region (e.g. `"cuirass"`, `"greaves"`, `"bracers"`, `"belt"`, `"helm_dome"`, `"pauldrons"`,
//!      `"boots"`, or custom `z_range` / `x_range` / `y_range`), offsets along smooth body normals,
//!      applies optional front ridge & flare styling, and solidifies into a watertight beveled plate!
//!   2. `drape_garment`: generates sculpted pleated robes, open-front coats, hanging tabards,
//!      pointed hoods, and flowing capes anchored directly to the body silhouette.

use super::*;
use std::collections::BTreeMap;

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum GarmentKind {
    /// Extract & solidify a form-fitting beveled armor/clothing shell directly from the body mesh.
    #[default]
    ExtractShell,
    /// Generate a draped hanging panel/tabard/cape/open-front robe contoured around the body.
    DrapePanel,
    /// Generate a full-circumference pleated skirt/robe draped smoothly from waist/shoulders to hem.
    PleatedRobe,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BodyRegionPreset {
    Cuirass,
    Belt,
    HipsSkirt,
    Greaves,
    Boots,
    Bracers,
    Pauldrons,
    HelmDome,
    Custom,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GarmentShellOptions {
    #[serde(default)]
    pub kind: GarmentKind,
    #[serde(default = "default_region")]
    pub region: BodyRegionPreset,
    /// Optional explicit Z-height fraction `[z_min_frac, z_max_frac]` in `0..=1` of body height.
    #[serde(default)]
    pub z_frac: Option<[f32; 2]>,
    /// Optional explicit X-abs range `[min_abs_x, max_abs_x]` (for sleeves/pauldrons/legs).
    #[serde(default)]
    pub abs_x_range: Option<[f32; 2]>,
    /// Optional Y-filter (`"front"` -> `y <= 0.04`, `"back"` -> `y >= -0.04`, `"all"`).
    #[serde(default)]
    pub side: Option<String>,
    /// Outward surface offset from body mesh in meters (default 0.018).
    #[serde(default = "default_offset")]
    pub offset: f32,
    /// Solidified armor plate thickness in meters (default 0.022).
    #[serde(default = "default_thickness")]
    pub thickness: f32,
    /// Extra crisp central armor ridge push along `-Y` front (default 0.0).
    #[serde(default)]
    pub front_ridge: f32,
    /// Radial bottom flare expansion (for flared greaves, cuffs, robes, capes).
    #[serde(default)]
    pub bottom_flare: f32,
    /// Radial top flare expansion (for collars, upturned gorgets, flared cuffs).
    #[serde(default)]
    pub top_flare: f32,
    /// Number of vertical sculpted pleats for `DrapePanel` / `PleatedRobe`.
    #[serde(default = "default_pleats")]
    pub pleats: u32,
    /// Pleat radial depth amplitude.
    #[serde(default = "default_pleat_amp")]
    pub pleat_amp: f32,
    /// For `DrapePanel`: angular span around `-Y` (front) or `+Y` (back) in degrees (default 80).
    #[serde(default = "default_arc_deg")]
    pub arc_deg: f32,
    #[serde(default)]
    pub material: u32,
    #[serde(default = "default_uv_front")]
    pub planar_front_uv: bool,
}

fn default_region() -> BodyRegionPreset {
    BodyRegionPreset::Cuirass
}
fn default_offset() -> f32 {
    0.018
}
fn default_thickness() -> f32 {
    0.022
}
fn default_pleats() -> u32 {
    6
}
fn default_pleat_amp() -> f32 {
    0.018
}
fn default_arc_deg() -> f32 {
    85.0
}
fn default_uv_front() -> bool {
    false
}

impl Default for GarmentShellOptions {
    fn default() -> Self {
        Self {
            kind: GarmentKind::ExtractShell,
            region: default_region(),
            z_frac: None,
            abs_x_range: None,
            side: None,
            offset: default_offset(),
            thickness: default_thickness(),
            front_ridge: 0.0,
            bottom_flare: 0.0,
            top_flare: 0.0,
            pleats: default_pleats(),
            pleat_amp: default_pleat_amp(),
            arc_deg: default_arc_deg(),
            material: 0,
            planar_front_uv: default_uv_front(),
        }
    }
}

#[inline]
fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
#[inline]
fn add3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
#[inline]
fn mul3(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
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
fn norm3(a: [f32; 3]) -> [f32; 3] {
    let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    if l > 1e-8 {
        [a[0] / l, a[1] / l, a[2] / l]
    } else {
        [0.0, -1.0, 0.0]
    }
}

fn body_bounds(mesh: &PolyMesh) -> Result<([f32; 3], [f32; 3]), ModelError> {
    if mesh.vertices.is_empty() || mesh.faces.is_empty() {
        return Err(invalid("fit_garment_shell requires a non-empty body mesh"));
    }
    let mut bmin = [f32::INFINITY; 3];
    let mut bmax = [f32::NEG_INFINITY; 3];
    for p in mesh.vertices.values() {
        for i in 0..3 {
            bmin[i] = bmin[i].min(p[i]);
            bmax[i] = bmax[i].max(p[i]);
        }
    }
    Ok((bmin, bmax))
}

fn resolve_region_bounds(
    opts: &GarmentShellOptions,
    bmin: [f32; 3],
    bmax: [f32; 3],
) -> ([f32; 2], [f32; 2]) {
    let h = (bmax[2] - bmin[2]).max(0.1);
    let w = (bmax[0] - bmin[0]).max(0.1) * 0.5;
    let (def_zf, def_xf) = match opts.region {
        BodyRegionPreset::Cuirass => ([0.51, 0.80], [0.0, w * 0.72]),
        BodyRegionPreset::Belt => ([0.455, 0.525], [0.0, w * 0.65]),
        BodyRegionPreset::HipsSkirt => ([0.32, 0.50], [0.0, w * 0.72]),
        BodyRegionPreset::Greaves => ([0.05, 0.285], [0.0, w * 0.85]),
        BodyRegionPreset::Boots => ([0.0, 0.14], [0.0, w * 0.90]),
        BodyRegionPreset::Bracers => ([0.47, 0.62], [w * 0.58, w * 1.15]),
        BodyRegionPreset::Pauldrons => ([0.69, 0.82], [w * 0.42, w * 1.15]),
        BodyRegionPreset::HelmDome => ([0.90, 1.01], [0.0, w * 0.55]),
        BodyRegionPreset::Custom => ([0.40, 0.80], [0.0, w * 1.2]),
    };
    let zf = opts.z_frac.unwrap_or(def_zf);
    let z_range = [bmin[2] + zf[0] * h, bmin[2] + zf[1] * h];
    let x_range = opts.abs_x_range.unwrap_or(def_xf);
    (z_range, x_range)
}

fn extract_conformal_shell(
    body: &PolyMesh,
    opts: &GarmentShellOptions,
) -> Result<PolyMesh, ModelError> {
    let (bmin, bmax) = body_bounds(body)?;
    let (z_range, x_range) = resolve_region_bounds(opts, bmin, bmax);
    let side = opts.side.as_deref().unwrap_or("all");

    // 1. Compute smooth outward vertex normals on the body mesh.
    let mut v_nrm: BTreeMap<VertexId, [f32; 3]> = BTreeMap::new();
    for f in body.faces.values() {
        if f.vertices.len() < 3 {
            continue;
        }
        let p0 = body.vertices[&f.vertices[0]];
        let p1 = body.vertices[&f.vertices[1]];
        let p2 = body.vertices[&f.vertices[2]];
        let fnrm = cross3(sub3(p1, p0), sub3(p2, p0));
        for &vid in &f.vertices {
            let e = v_nrm.entry(vid).or_insert([0.0; 3]);
            *e = add3(*e, fnrm);
        }
    }
    for n in v_nrm.values_mut() {
        *n = norm3(*n);
    }

    // 2. Select body faces whose centroid falls within the target anatomical zone,
    // and snap boundary vertices cleanly onto [z_range[0], z_range[1]] for crisp straight armor hems!
    let mut selected_tris: Vec<[VertexId; 3]> = Vec::new();
    let mut sel_directed: BTreeMap<(VertexId, VertexId), u32> = BTreeMap::new();
    for f in body.faces.values() {
        if f.vertices.len() < 3 {
            continue;
        }
        let mut c = [0.0f32; 3];
        for &vid in &f.vertices {
            c = add3(c, body.vertices[&vid]);
        }
        c = mul3(c, 1.0 / f.vertices.len() as f32);
        if c[2] < z_range[0] || c[2] > z_range[1] {
            continue;
        }
        if c[0].abs() < x_range[0] || c[0].abs() > x_range[1] {
            continue;
        }
        if side == "front" && c[1] > 0.03 {
            continue;
        }
        if side == "back" && c[1] < -0.03 {
            continue;
        }
        for i in 1..(f.vertices.len() - 1) {
            let tri = [f.vertices[0], f.vertices[i], f.vertices[i + 1]];
            for k in 0..3 {
                *sel_directed.entry((tri[k], tri[(k + 1) % 3])).or_insert(0) += 1;
            }
            selected_tris.push(tri);
        }
    }

    if selected_tris.is_empty() {
        return Err(invalid(
            "fit_garment_shell matched 0 faces on target body for the requested region",
        ));
    }

    // Prune any bowtie/non-manifold boundary vertices on the 2D patch (vertices belonging to >2 boundary edges)
    // by iteratively dropping triangles that create non-manifold boundary fans!
    let mut boundary_deg: BTreeMap<VertexId, u32> = BTreeMap::new();
    for (&(u, v), &cnt) in &sel_directed {
        if cnt == 1 && !sel_directed.contains_key(&(v, u)) {
            *boundary_deg.entry(u).or_insert(0) += 1;
            *boundary_deg.entry(v).or_insert(0) += 1;
        }
    }
    let bad_verts: std::collections::BTreeSet<VertexId> = boundary_deg
        .iter()
        .filter(|&(_, &deg)| deg > 2)
        .map(|(&v, _)| v)
        .collect();
    if !bad_verts.is_empty() {
        selected_tris.retain(|t| !t.iter().any(|v| bad_verts.contains(v)));
    }
    if selected_tris.is_empty() {
        return Err(invalid(
            "fit_garment_shell region collapsed after manifold pruning",
        ));
    }

    // Identify remaining boundary vertices so we can clamp their Z cleanly to a crisp straight hem!
    let mut final_directed: BTreeMap<(VertexId, VertexId), u32> = BTreeMap::new();
    for t in &selected_tris {
        for k in 0..3 {
            *final_directed.entry((t[k], t[(k + 1) % 3])).or_insert(0) += 1;
        }
    }
    let mut boundary_verts: std::collections::BTreeSet<VertexId> =
        std::collections::BTreeSet::new();
    for (&(u, v), &cnt) in &final_directed {
        if cnt == 1 && !final_directed.contains_key(&(v, u)) {
            boundary_verts.insert(u);
            boundary_verts.insert(v);
        }
    }

    // 3. Build solidified outer + inner + stitched-rim shell mesh!
    let mut out = PolyMesh {
        game_attributes: Attributes::default(),
        vertices: BTreeMap::new(),
        faces: BTreeMap::new(),
        edges: BTreeMap::new(),
        next_id: 1,
    };

    let z_span = (z_range[1] - z_range[0]).max(1e-4);
    let mut outer_map: BTreeMap<VertexId, VertexId> = BTreeMap::new();
    let mut inner_map: BTreeMap<VertexId, VertexId> = BTreeMap::new();
    let mut out_min = [f32::INFINITY; 3];
    let mut out_max = [f32::NEG_INFINITY; 3];

    let offset_pos = |vid: VertexId, extra_t: f32| -> [f32; 3] {
        let mut p = body.vertices[&vid];
        if boundary_verts.contains(&vid) {
            if (p[2] - z_range[0]).abs() < 0.045 {
                p[2] = z_range[0];
            } else if (p[2] - z_range[1]).abs() < 0.045 {
                p[2] = z_range[1];
            }
        }
        let n = v_nrm.get(&vid).copied().unwrap_or([0.0, -1.0, 0.0]);
        let t_z = ((p[2] - z_range[0]) / z_span).clamp(0.0, 1.0);
        let flare = opts.bottom_flare * (1.0 - t_z).powi(2) + opts.top_flare * t_z.powi(2);
        let mut q = add3(p, mul3(n, opts.offset + extra_t + flare));
        if opts.front_ridge.abs() > 1e-5 && n[1] < -0.25 {
            let center_w = (-n[1]).powf(3.0);
            q[1] -= opts.front_ridge * center_w;
        }
        q
    };

    for t in &selected_tris {
        for &vid in t {
            if let std::collections::btree_map::Entry::Vacant(e) = outer_map.entry(vid) {
                let po = offset_pos(vid, opts.thickness);
                let pi = offset_pos(vid, 0.0);
                let ido = VertexId(alloc(&mut out)?);
                let idi = VertexId(alloc(&mut out)?);
                out.vertices.insert(ido, po);
                out.vertices.insert(idi, pi);
                e.insert(ido);
                inner_map.insert(vid, idi);
                for k in 0..3 {
                    out_min[k] = out_min[k].min(po[k]).min(pi[k]);
                    out_max[k] = out_max[k].max(po[k]).max(pi[k]);
                }
            }
        }
    }

    let span = [
        (out_max[0] - out_min[0]).max(1e-4),
        (out_max[1] - out_min[1]).max(1e-4),
        (out_max[2] - out_min[2]).max(1e-4),
    ];
    let uv_of = |p: [f32; 3], n: [f32; 3]| -> [f32; 2] {
        if opts.planar_front_uv {
            [
                ((p[0] - out_min[0]) / span[0]).clamp(0.0, 1.0),
                (1.0 - (p[2] - out_min[2]) / span[2]).clamp(0.0, 1.0),
            ]
        } else {
            let an = [n[0].abs(), n[1].abs(), n[2].abs()];
            if an[0] >= an[1] && an[0] >= an[2] {
                [
                    (p[1] - out_min[1]) / span[1],
                    1.0 - (p[2] - out_min[2]) / span[2],
                ]
            } else if an[1] >= an[0] && an[1] >= an[2] {
                [
                    (p[0] - out_min[0]) / span[0],
                    1.0 - (p[2] - out_min[2]) / span[2],
                ]
            } else {
                [(p[0] - out_min[0]) / span[0], (p[1] - out_min[1]) / span[1]]
            }
        }
    };

    let mut add_tri = |a: VertexId, b: VertexId, c: VertexId| -> Result<(), ModelError> {
        let pa = out.vertices[&a];
        let pb = out.vertices[&b];
        let pc = out.vertices[&c];
        let fnrm = norm3(cross3(sub3(pb, pa), sub3(pc, pa)));
        let fid = FaceId(alloc(&mut out)?);
        out.faces.insert(
            fid,
            PolyFace {
                vertices: vec![a, b, c],
                corner_uvs: vec![uv_of(pa, fnrm), uv_of(pb, fnrm), uv_of(pc, fnrm)],
                material: opts.material,
                shading: FaceShading::Smooth,
                quad_diagonal: None,
                hole_starts: Vec::new(),
                hole_names: Vec::new(),
            },
        );
        Ok(())
    };

    // Track directed boundary edges to stitch outer & inner skins into a clean watertight armor solid!
    let mut directed_edges: BTreeMap<(VertexId, VertexId), u32> = BTreeMap::new();
    for t in &selected_tris {
        add_tri(outer_map[&t[0]], outer_map[&t[1]], outer_map[&t[2]])?;
        // Inner face has reversed winding
        add_tri(inner_map[&t[0]], inner_map[&t[2]], inner_map[&t[1]])?;
        for i in 0..3 {
            *directed_edges.entry((t[i], t[(i + 1) % 3])).or_insert(0) += 1;
        }
    }

    for (&(u, v), &cnt) in &directed_edges {
        if cnt == 1 && !directed_edges.contains_key(&(v, u)) {
            let ou = outer_map[&u];
            let ov = outer_map[&v];
            let iu = inner_map[&u];
            let iv = inner_map[&v];
            add_tri(ou, iu, iv)?;
            add_tri(ou, iv, ov)?;
        }
    }

    rebuild_edges(&mut out)?;
    Ok(out)
}

fn build_draped_garment(
    body: &PolyMesh,
    opts: &GarmentShellOptions,
) -> Result<PolyMesh, ModelError> {
    let (bmin, bmax) = body_bounds(body)?;
    let (z_range, _) = resolve_region_bounds(opts, bmin, bmax);
    let side = opts.side.as_deref().unwrap_or("front");
    let full_ring = opts.kind == GarmentKind::PleatedRobe;

    let rows = 10usize;
    let cols = if full_ring { 24usize } else { 10usize };
    let z0 = z_range[0];
    let z1 = z_range[1].max(z0 + 0.08);
    let h = z1 - z0;

    // Sample maximum TORSO/LEG body radius per (row, angle), explicitly ignoring outer arms/hands
    // so robes, tabards, kilts, and capes hug the body core instead of ballooning around hands!
    let center_x = 0.5 * (bmin[0] + bmax[0]);
    let center_y = 0.5 * (bmin[1] + bmax[1]);
    let torso_x_limit = ((bmax[0] - bmin[0]) * 0.30).max(0.20);
    let arc_rad = opts.arc_deg.clamp(25.0, 355.0).to_radians();
    let base_ang = if side == "back" {
        std::f32::consts::FRAC_PI_2
    } else {
        -std::f32::consts::FRAC_PI_2
    };

    let mut ring_radii = vec![vec![0.10f32; cols + 1]; rows + 1];
    for (r, row_radii) in ring_radii.iter_mut().enumerate() {
        let t = r as f32 / rows as f32;
        let wz = z0 + t * h;
        let band = (h / rows as f32) * 1.25;
        for (c, cell) in row_radii.iter_mut().enumerate() {
            let u = c as f32 / cols as f32;
            let ang = if full_ring {
                u * std::f32::consts::TAU
            } else {
                base_ang + (u - 0.5) * arc_rad
            };
            let dir_x = ang.cos();
            let dir_y = ang.sin();
            let mut max_r = 0.11f32;
            for p in body.vertices.values() {
                if (p[2] - wz).abs() <= band && (p[0] - center_x).abs() <= torso_x_limit {
                    let dx = p[0] - center_x;
                    let dy = p[1] - center_y;
                    let proj = dx * dir_x + dy * dir_y;
                    let perp = (-dx * dir_y + dy * dir_x).abs();
                    if proj > 0.0 && perp < 0.12 {
                        max_r = max_r.max(proj);
                    }
                }
            }
            let flare = opts.bottom_flare * (1.0 - t).powf(1.5) + opts.top_flare * t.powf(1.5);
            let pleat = if opts.pleats > 0 {
                opts.pleat_amp
                    * (1.0 - 0.55 * t)
                    * (u * std::f32::consts::TAU * opts.pleats as f32).cos()
            } else {
                0.0
            };
            *cell = max_r + opts.offset + flare + pleat;
        }
    }

    let mut out = PolyMesh {
        game_attributes: Attributes::default(),
        vertices: BTreeMap::new(),
        faces: BTreeMap::new(),
        edges: BTreeMap::new(),
        next_id: 1,
    };

    let mut outer_grid = vec![vec![VertexId(0); cols + 1]; rows + 1];
    let mut inner_grid = vec![vec![VertexId(0); cols + 1]; rows + 1];
    let thick = opts.thickness.max(0.008);

    for r in 0..=rows {
        let t = r as f32 / rows as f32;
        let wz = z0 + t * h;
        for c in 0..=cols {
            if full_ring && c == cols {
                outer_grid[r][c] = outer_grid[r][0];
                inner_grid[r][c] = inner_grid[r][0];
                continue;
            }
            let u = c as f32 / cols as f32;
            let ang = if full_ring {
                u * std::f32::consts::TAU
            } else {
                base_ang + (u - 0.5) * arc_rad
            };
            let ro = ring_radii[r][c] + thick;
            let ri = ring_radii[r][c];
            let ido = VertexId(alloc(&mut out)?);
            let idi = VertexId(alloc(&mut out)?);
            out.vertices.insert(
                ido,
                [center_x + ang.cos() * ro, center_y + ang.sin() * ro, wz],
            );
            out.vertices.insert(
                idi,
                [center_x + ang.cos() * ri, center_y + ang.sin() * ri, wz],
            );
            outer_grid[r][c] = ido;
            inner_grid[r][c] = idi;
        }
    }

    let mut add_quad_tris = |a: VertexId,
                             b: VertexId,
                             c: VertexId,
                             d: VertexId,
                             u0: f32,
                             u1: f32,
                             v0: f32,
                             v1: f32|
     -> Result<(), ModelError> {
        let f1 = FaceId(alloc(&mut out)?);
        out.faces.insert(
            f1,
            PolyFace {
                vertices: vec![a, b, c],
                corner_uvs: vec![[u0, v0], [u1, v0], [u1, v1]],
                material: opts.material,
                shading: FaceShading::Smooth,
                quad_diagonal: None,
                hole_starts: Vec::new(),
                hole_names: Vec::new(),
            },
        );
        let f2 = FaceId(alloc(&mut out)?);
        out.faces.insert(
            f2,
            PolyFace {
                vertices: vec![a, c, d],
                corner_uvs: vec![[u0, v0], [u1, v1], [u0, v1]],
                material: opts.material,
                shading: FaceShading::Smooth,
                quad_diagonal: None,
                hole_starts: Vec::new(),
                hole_names: Vec::new(),
            },
        );
        Ok(())
    };

    for r in 0..rows {
        let v0 = 1.0 - r as f32 / rows as f32;
        let v1 = 1.0 - (r + 1) as f32 / rows as f32;
        for c in 0..cols {
            let u0 = c as f32 / cols as f32;
            let u1 = (c + 1) as f32 / cols as f32;
            // Outer skin (outward CCW)
            add_quad_tris(
                outer_grid[r][c],
                outer_grid[r][c + 1],
                outer_grid[r + 1][c + 1],
                outer_grid[r + 1][c],
                u0,
                u1,
                v0,
                v1,
            )?;
            // Inner skin (inward CCW)
            add_quad_tris(
                inner_grid[r][c],
                inner_grid[r + 1][c],
                inner_grid[r + 1][c + 1],
                inner_grid[r][c + 1],
                u0,
                u1,
                v0,
                v1,
            )?;
        }
    }
    // Stitch top & bottom hems
    for c in 0..cols {
        let u0 = c as f32 / cols as f32;
        let u1 = (c + 1) as f32 / cols as f32;
        add_quad_tris(
            outer_grid[0][c],
            inner_grid[0][c],
            inner_grid[0][c + 1],
            outer_grid[0][c + 1],
            u0,
            u1,
            1.0,
            1.0,
        )?;
        add_quad_tris(
            outer_grid[rows][c],
            outer_grid[rows][c + 1],
            inner_grid[rows][c + 1],
            inner_grid[rows][c],
            u0,
            u1,
            0.0,
            0.0,
        )?;
    }
    if !full_ring {
        for r in 0..rows {
            let v0 = 1.0 - r as f32 / rows as f32;
            let v1 = 1.0 - (r + 1) as f32 / rows as f32;
            add_quad_tris(
                inner_grid[r][0],
                outer_grid[r][0],
                outer_grid[r + 1][0],
                inner_grid[r + 1][0],
                0.0,
                0.0,
                v0,
                v1,
            )?;
            add_quad_tris(
                outer_grid[r][cols],
                inner_grid[r][cols],
                inner_grid[r + 1][cols],
                outer_grid[r + 1][cols],
                1.0,
                1.0,
                v0,
                v1,
            )?;
        }
    }

    rebuild_edges(&mut out)?;
    Ok(out)
}

pub fn fit_garment_shell(
    body: &PolyMesh,
    opts: &GarmentShellOptions,
) -> Result<PolyMesh, ModelError> {
    match opts.kind {
        GarmentKind::ExtractShell => extract_conformal_shell(body, opts),
        GarmentKind::DrapePanel | GarmentKind::PleatedRobe => build_draped_garment(body, opts),
    }
}
