//! Deterministic trim-sheet UV strip unwrapping for modular architectural kits.
//!
//! Maps arbitrary polygon faces onto horizontal UV bands (`[v_min + pad, v_max - pad]`) with
//! world-space texel-density-consistent tiling along U and strictly clamped V coordinates so
//! multiple modular pieces (walls, archways, pillars, stairs, beams) share **1 single material
//! slot + 1 shared trim sheet** with zero cross-band UV bleed.

use mesh_model::{FaceId, ModelError, PolyMesh};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[inline]
fn invalid(s: impl Into<String>) -> ModelError {
    ModelError::Invalid(s.into())
}

#[inline]
fn sub(a: [f32; 3], b: [f32; 3]) -> [f64; 3] {
    [
        f64::from(a[0]) - f64::from(b[0]),
        f64::from(a[1]) - f64::from(b[1]),
        f64::from(a[2]) - f64::from(b[2]),
    ]
}

#[inline]
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Single horizontal strip in a [`TrimSheetSpec`] texture atlas.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TrimBand {
    /// Unique band identifier (e.g. `"stone_foundation"`, `"ashlar_wall"`, `"cornice"`).
    pub name: String,
    /// Lower V coordinate of the band in `[0.0, 1.0)`.
    pub v_min: f32,
    /// Upper V coordinate of the band in `(v_min, 1.0]`.
    pub v_max: f32,
    /// World-space horizontal meters corresponding to `Δu = 1.0` (strictly positive).
    #[serde(default = "default_tile_u_meters")]
    pub tile_u_meters: f32,
    /// Inset margin applied at both `v_min` and `v_max` to prevent mipmap/bilinear band bleed.
    #[serde(default = "default_v_padding")]
    pub v_padding: f32,
    /// When `true` (default), maps each face's vertical span cleanly across `[v_min+pad, v_max-pad]`.
    /// When `false`, preserves world-scale V density centered and clamped within the padded band.
    #[serde(default = "default_fit_v")]
    pub fit_v_to_band: bool,
}

fn default_tile_u_meters() -> f32 {
    2.0
}

fn default_v_padding() -> f32 {
    0.004
}

fn default_fit_v() -> bool {
    true
}

impl TrimBand {
    /// Construct a horizontal trim band with default padding (`0.004`) and `fit_v_to_band = true`.
    pub fn new(name: impl Into<String>, v_min: f32, v_max: f32, tile_u_meters: f32) -> Self {
        Self {
            name: name.into(),
            v_min,
            v_max,
            tile_u_meters,
            v_padding: default_v_padding(),
            fit_v_to_band: true,
        }
    }

    /// Usable padded `[v_lo, v_hi]` range guaranteed inside `(v_min, v_max)`.
    pub fn padded_v_range(&self) -> (f32, f32) {
        let height = self.v_max - self.v_min;
        let pad = self.v_padding.clamp(0.0, height * 0.25);
        (self.v_min + pad, self.v_max - pad)
    }
}

/// Complete horizontal trim-sheet atlas specification shared across modular architectural assets.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TrimSheetSpec {
    pub name: String,
    #[serde(default = "default_texture_size")]
    pub texture_size: u32,
    #[serde(default = "default_texel_density")]
    pub target_texel_density: f32,
    #[serde(default)]
    pub material_slot: u32,
    pub bands: Vec<TrimBand>,
}

fn default_texture_size() -> u32 {
    1024
}

fn default_texel_density() -> f32 {
    256.0
}

impl Default for TrimSheetSpec {
    fn default() -> Self {
        Self::medieval_stone_kit()
    }
}

impl TrimSheetSpec {
    /// Canonical 7-band medieval/fantasy stone & timber architectural trim-sheet preset.
    pub fn medieval_stone_kit() -> Self {
        Self {
            name: "medieval_stone_kit".to_owned(),
            texture_size: 1024,
            target_texel_density: 256.0,
            material_slot: 0,
            bands: vec![
                TrimBand::new("stone_foundation", 0.00, 0.18, 2.0),
                TrimBand::new("ashlar_wall", 0.18, 0.46, 2.0),
                TrimBand::new("carved_frieze", 0.46, 0.58, 1.5),
                TrimBand::new("cornice", 0.58, 0.68, 1.5),
                TrimBand::new("timber_beam", 0.68, 0.80, 2.5),
                TrimBand::new("iron_rivet", 0.80, 0.88, 1.0),
                TrimBand::new("arch_voussoir", 0.88, 1.00, 1.5),
            ],
        }
    }

    /// Look up a band by exact name.
    pub fn band(&self, name: &str) -> Option<&TrimBand> {
        self.bands.iter().find(|b| b.name == name)
    }

    /// Validate uniqueness, bounds, positive tiling, and strict non-overlap of all V bands.
    pub fn validate(&self) -> Result<(), ModelError> {
        if self.name.is_empty() || self.name.chars().any(char::is_control) {
            return Err(invalid("TrimSheetSpec::name must be non-empty"));
        }
        if !(64..=16384).contains(&self.texture_size) {
            return Err(invalid(format!(
                "TrimSheetSpec::texture_size {} must be in 64..=16384",
                self.texture_size
            )));
        }
        if !self.target_texel_density.is_finite() || self.target_texel_density <= 0.0 {
            return Err(invalid(
                "TrimSheetSpec::target_texel_density must be finite and > 0",
            ));
        }
        if self.bands.is_empty() {
            return Err(invalid("TrimSheetSpec requires at least one TrimBand"));
        }
        let mut names = BTreeSet::new();
        let mut sorted: Vec<&TrimBand> = Vec::with_capacity(self.bands.len());
        for band in &self.bands {
            if band.name.is_empty() || band.name.chars().any(char::is_control) {
                return Err(invalid("TrimBand::name must be non-empty"));
            }
            if !names.insert(band.name.as_str()) {
                return Err(invalid(format!(
                    "duplicate TrimBand name '{}' in TrimSheetSpec '{}'",
                    band.name, self.name
                )));
            }
            if !band.v_min.is_finite()
                || !band.v_max.is_finite()
                || band.v_min < 0.0
                || band.v_max > 1.0
                || band.v_max <= band.v_min + 1e-5
            {
                return Err(invalid(format!(
                    "TrimBand '{}' has invalid V range [{}..{}]",
                    band.name, band.v_min, band.v_max
                )));
            }
            if !band.tile_u_meters.is_finite() || band.tile_u_meters <= 1e-4 {
                return Err(invalid(format!(
                    "TrimBand '{}' tile_u_meters {} must be finite and > 0",
                    band.name, band.tile_u_meters
                )));
            }
            let band_h = band.v_max - band.v_min;
            if !band.v_padding.is_finite()
                || band.v_padding < 0.0
                || band.v_padding >= band_h * 0.45
            {
                return Err(invalid(format!(
                    "TrimBand '{}' v_padding {} exceeds safe margin for band height {band_h}",
                    band.name, band.v_padding
                )));
            }
            sorted.push(band);
        }
        sorted.sort_by(|a, b| a.v_min.total_cmp(&b.v_min));
        for pair in sorted.windows(2) {
            if pair[0].v_max > pair[1].v_min + 1e-6 {
                return Err(invalid(format!(
                    "TrimBand '{}' [{}..{}] overlaps '{}' [{}..{}]",
                    pair[0].name,
                    pair[0].v_min,
                    pair[0].v_max,
                    pair[1].name,
                    pair[1].v_min,
                    pair[1].v_max
                )));
            }
        }
        Ok(())
    }
}

/// Summary report emitted by [`unwrap_to_trim_sheet`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct TrimSheetReport {
    pub spec_name: String,
    pub material_slot: u32,
    pub unwrapped_faces: usize,
    pub default_band_faces: usize,
    pub band_counts: BTreeMap<String, usize>,
    pub band_v_extents: BTreeMap<String, [f32; 2]>,
    pub max_v_bleed: f32,
    pub mean_texel_density: f32,
}

#[inline]
fn normalize3(v: [f64; 3]) -> Option<[f64; 3]> {
    let len = dot(v, v).sqrt();
    if len.is_finite() && len > 1e-12 {
        Some([v[0] / len, v[1] / len, v[2] / len])
    } else {
        None
    }
}

fn face_normal(mesh: &PolyMesh, verts: &[mesh_model::VertexId]) -> [f64; 3] {
    let mut n = [0.0f64; 3];
    let count = verts.len();
    for i in 0..count {
        let a = mesh.vertices[&verts[i]].map(f64::from);
        let b = mesh.vertices[&verts[(i + 1) % count]].map(f64::from);
        n[0] += (a[1] - b[1]) * (a[2] + b[2]);
        n[1] += (a[2] - b[2]) * (a[0] + b[0]);
        n[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    normalize3(n).unwrap_or([0.0, 0.0, 1.0])
}

fn face_tangent_frame(normal: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    if normal[2].abs() < 0.9 {
        let up = [0.0, 0.0, 1.0];
        let t_u = normalize3(cross(up, normal)).unwrap_or([1.0, 0.0, 0.0]);
        let t_v = normalize3(cross(normal, t_u)).unwrap_or([0.0, 0.0, 1.0]);
        (t_u, t_v)
    } else if normal[2] >= 0.0 {
        ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0])
    } else {
        ([1.0, 0.0, 0.0], [0.0, -1.0, 0.0])
    }
}

/// Deterministically assign architectural trim bands to every face of a modular piece based on
/// normalized Z height and surface orientation (foundation base, ashlar walls, carved frieze,
/// cornice caps, arch soffits, and timber beams).
pub fn auto_assign_architectural_bands(
    mesh: &PolyMesh,
    spec: &TrimSheetSpec,
) -> BTreeMap<FaceId, String> {
    let mut z_min = f64::INFINITY;
    let mut z_max = f64::NEG_INFINITY;
    for p in mesh.vertices.values() {
        z_min = z_min.min(f64::from(p[2]));
        z_max = z_max.max(f64::from(p[2]));
    }
    let z_span = (z_max - z_min).max(1e-4);

    let pick = |preferred: &[&str]| -> String {
        for &name in preferred {
            if spec.band(name).is_some() {
                return name.to_owned();
            }
        }
        spec.bands[0].name.clone()
    };

    let band_foundation = pick(&["stone_foundation", "ashlar_wall"]);
    let band_wall = pick(&["ashlar_wall", "stone_foundation"]);
    let band_frieze = pick(&["carved_frieze", "cornice", "ashlar_wall"]);
    let band_cornice = pick(&["cornice", "carved_frieze", "ashlar_wall"]);
    let band_arch = pick(&["arch_voussoir", "carved_frieze", "ashlar_wall"]);
    let band_timber = pick(&["timber_beam", "ashlar_wall"]);

    let mut out = BTreeMap::new();
    for (&fid, face) in &mesh.faces {
        let mut z_sum = 0.0;
        for &vid in &face.vertices {
            z_sum += f64::from(mesh.vertices[&vid][2]);
        }
        let z_rel = ((z_sum / face.vertices.len().max(1) as f64) - z_min) / z_span;
        let n = face_normal(mesh, &face.vertices);

        let band = if n[2] < -0.35 && z_rel > 0.25 {
            band_arch.clone()
        } else if n[2] > 0.85 && z_rel > 0.88 {
            band_cornice.clone()
        } else if z_rel <= 0.18 {
            band_foundation.clone()
        } else if z_rel >= 0.86 {
            band_cornice.clone()
        } else if z_rel >= 0.72 {
            band_frieze.clone()
        } else if n[2] > 0.65 && z_rel > 0.18 && z_rel < 0.72 {
            band_timber.clone()
        } else {
            band_wall.clone()
        };
        out.insert(fid, band);
    }
    out
}

/// Unwrap all faces of `mesh` onto horizontal UV strips defined by `spec`, assigning every face
/// to `spec.material_slot` so modular pieces share 1 material slot with zero cross-band V bleed.
pub fn unwrap_to_trim_sheet(
    mesh: &PolyMesh,
    spec: &TrimSheetSpec,
    face_bands: &BTreeMap<FaceId, String>,
    default_band: &str,
) -> Result<(PolyMesh, TrimSheetReport), ModelError> {
    spec.validate()?;
    if mesh.faces.is_empty() {
        return Err(invalid("unwrap_to_trim_sheet requires at least one face"));
    }
    let default_ref = spec.band(default_band).ok_or_else(|| {
        invalid(format!(
            "default_band '{default_band}' not found in TrimSheetSpec '{}'",
            spec.name
        ))
    })?;
    for (fid, band_name) in face_bands {
        if spec.band(band_name).is_none() {
            return Err(invalid(format!(
                "face {} references unknown TrimBand '{}' in TrimSheetSpec '{}'",
                fid.0, band_name, spec.name
            )));
        }
    }

    let mut out = mesh.clone();
    let mut band_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut band_v_extents: BTreeMap<String, [f32; 2]> = BTreeMap::new();
    let mut default_band_faces = 0usize;
    let mut max_v_bleed = 0.0f32;
    let mut total_world_area = 0.0f64;
    let mut total_texel_density_weighted = 0.0f64;

    let face_ids: Vec<FaceId> = out.faces.keys().copied().collect();
    for fid in face_ids {
        let (band, used_default) = match face_bands.get(&fid) {
            Some(name) => (spec.band(name).expect("validated band"), false),
            None => (default_ref, true),
        };
        if used_default {
            default_band_faces += 1;
        }
        *band_counts.entry(band.name.clone()).or_insert(0) += 1;

        let verts = out.faces[&fid].vertices.clone();
        let n = face_normal(&out, &verts);
        let (t_u, t_v) = face_tangent_frame(n);
        let (v_lo_pad, v_hi_pad) = band.padded_v_range();
        let v_band_span = f64::from(v_hi_pad - v_lo_pad);

        let mut su_vals = Vec::with_capacity(verts.len());
        let mut sv_vals = Vec::with_capacity(verts.len());
        let mut sv_min = f64::INFINITY;
        let mut sv_max = f64::NEG_INFINITY;

        for &vid in &verts {
            let p = out.vertices[&vid].map(f64::from);
            let su = dot(p, t_u);
            let sv = dot(p, t_v);
            sv_min = sv_min.min(sv);
            sv_max = sv_max.max(sv);
            su_vals.push(su);
            sv_vals.push(sv);
        }

        let sv_span = sv_max - sv_min;
        let tile_u = f64::from(band.tile_u_meters);
        let tex_size = f64::from(spec.texture_size);
        let mut corner_uvs = Vec::with_capacity(verts.len());

        let ext_entry = band_v_extents
            .entry(band.name.clone())
            .or_insert([f32::INFINITY, f32::NEG_INFINITY]);

        for (&su, &sv) in su_vals.iter().zip(&sv_vals) {
            let u = (su / tile_u) as f32;
            let v_raw = if band.fit_v_to_band && sv_span > 1e-6 {
                f64::from(v_lo_pad) + ((sv - sv_min) / sv_span) * v_band_span
            } else {
                let sv_mid = 0.5 * (sv_min + sv_max);
                let v_mid = 0.5 * f64::from(v_lo_pad + v_hi_pad);
                v_mid + (sv - sv_mid) / tile_u
            };
            let v = (v_raw as f32).clamp(v_lo_pad, v_hi_pad);

            if v < band.v_min {
                max_v_bleed = max_v_bleed.max(band.v_min - v);
            }
            if v > band.v_max {
                max_v_bleed = max_v_bleed.max(v - band.v_max);
            }
            ext_entry[0] = ext_entry[0].min(v);
            ext_entry[1] = ext_entry[1].max(v);
            corner_uvs.push([u, v]);
        }

        // Estimate world face area & horizontal texel density for reporting.
        let p0 = out.vertices[&verts[0]];
        let mut face_area = 0.0;
        for i in 1..verts.len().saturating_sub(1) {
            let p1 = out.vertices[&verts[i]];
            let p2 = out.vertices[&verts[i + 1]];
            let c = cross(sub(p1, p0), sub(p2, p0));
            face_area += 0.5 * dot(c, c).sqrt();
        }
        let u_density = tex_size / tile_u;
        total_world_area += face_area;
        total_texel_density_weighted += face_area * u_density;

        let face = out.faces.get_mut(&fid).expect("face exists");
        face.corner_uvs = corner_uvs;
        face.material = spec.material_slot;
    }

    let mean_texel_density = if total_world_area > 1e-12 {
        (total_texel_density_weighted / total_world_area) as f32
    } else {
        spec.target_texel_density
    };

    let report = TrimSheetReport {
        spec_name: spec.name.clone(),
        material_slot: spec.material_slot,
        unwrapped_faces: out.faces.len(),
        default_band_faces,
        band_counts,
        band_v_extents,
        max_v_bleed,
        mean_texel_density,
    };
    Ok((out, report))
}
