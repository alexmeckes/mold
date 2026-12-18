//! Ergonomic multi-part assembly, spatial stacking, clearance inspection, and multi-node export.

use crate::{
    builder::Model,
    error::{MoldError, Result},
};
use mesh_model::{
    PolyMesh,
    assembly::{Frame, Instance, Output, Placement, ResolvedPart, resolve_parts},
    assembly_clearance::{self, MAX_PAIRS, Pair, Params, Report},
    game::{
        assembly_export::{self, AssemblyAtlasOptions, AssemblyAtlasReport},
        export::{Material, Options as ExportOptions},
    },
    threemf::{ThreeMfUnit, to_3mf_assembly},
};
use std::{collections::BTreeMap, path::Path};

/// Ergonomic multi-part assembly builder for Kiln game-engine scenes and CAD/3D-printing workflows.
///
/// Register reusable [`Model`] parts with [`Assembly::add_part`], arrange named instances via
/// [`Assembly::place`], [`Assembly::place_above`], or [`Assembly::place_below`], inspect
/// pairwise clearances with [`Assembly::check_clearances`], and export multi-node `.glb` or
/// multi-object `.3mf` assemblies.
#[derive(Clone, Debug, Default)]
pub struct Assembly {
    parts: BTreeMap<String, ResolvedPart>,
    materials: BTreeMap<u32, Material>,
    instances: Vec<Instance>,
}

impl Assembly {
    /// Create an empty multi-part assembly.
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a named reusable part from `model` and merge its PBR materials into the assembly.
    pub fn add_part(&mut self, name: impl Into<String>, model: &Model) -> Result<&mut Self> {
        let name = name.into();
        validate_assembly_name(&name, "part")?;
        if self.parts.contains_key(&name) {
            return Err(MoldError::InvalidArgument(format!(
                "duplicate assembly part name '{name}'"
            )));
        }
        let mesh = model.mesh();
        if mesh.faces.is_empty() || mesh.vertices.is_empty() {
            return Err(MoldError::InvalidArgument(format!(
                "assembly part '{name}' requires a non-empty mesh"
            )));
        }
        self.parts.insert(
            name,
            ResolvedPart {
                mesh: mesh.clone(),
                pivot: [0.0; 3],
                sockets: BTreeMap::new(),
            },
        );
        for (&slot, material) in model.export_materials() {
            self.materials
                .entry(slot)
                .or_insert_with(|| material.clone());
        }
        Ok(self)
    }

    /// Place a named instance of `part_name` with rigid `translation` and XYZ Euler `rotation_deg`
    /// (composed as `Rz * Ry * Rx` in degrees).
    pub fn place(
        &mut self,
        instance_name: impl Into<String>,
        part_name: impl Into<String>,
        translation: [f32; 3],
        rotation_deg: [f32; 3],
    ) -> Result<&mut Self> {
        let instance_name = instance_name.into();
        let part_name = part_name.into();
        validate_assembly_name(&instance_name, "instance")?;
        if self.instances.iter().any(|inst| inst.name == instance_name) {
            return Err(MoldError::InvalidArgument(format!(
                "duplicate assembly instance name '{instance_name}'"
            )));
        }
        if !self.parts.contains_key(&part_name) {
            return Err(MoldError::InvalidArgument(format!(
                "unknown assembly part '{part_name}'"
            )));
        }
        if translation.iter().any(|v| !v.is_finite()) {
            return Err(MoldError::InvalidArgument(
                "assembly placement translation must be finite".into(),
            ));
        }
        if rotation_deg.iter().any(|v| !v.is_finite()) {
            return Err(MoldError::InvalidArgument(
                "assembly placement rotation_deg must be finite".into(),
            ));
        }

        let rot_f64 = euler_xyz_matrix_f64(rotation_deg.map(f64::from));
        let rotation = to_f32_mat3(rot_f64)?;
        let frame = Frame {
            translation,
            rotation,
        };
        frame.validate()?;

        self.instances.push(Instance {
            name: instance_name,
            part: part_name,
            placement: Placement::Frame { frame },
        });
        Ok(self)
    }

    /// Place a new instance of `part_name` above `target_instance` along `+Z`, positioning the
    /// part's bottom (`min.z`) at `target_max.z + gap` and centering its XY bounds on `target`'s
    /// XY midpoint.
    pub fn place_above(
        &mut self,
        instance_name: impl Into<String>,
        part_name: impl Into<String>,
        target_instance: &str,
        gap: f32,
    ) -> Result<&mut Self> {
        self.place_vertical(
            instance_name.into(),
            part_name.into(),
            target_instance,
            gap,
            true,
        )
    }

    /// Place a new instance of `part_name` below `target_instance` along `-Z`, positioning the
    /// part's top (`max.z`) at `target_min.z - gap` and centering its XY bounds on `target`'s
    /// XY midpoint.
    pub fn place_below(
        &mut self,
        instance_name: impl Into<String>,
        part_name: impl Into<String>,
        target_instance: &str,
        gap: f32,
    ) -> Result<&mut Self> {
        self.place_vertical(
            instance_name.into(),
            part_name.into(),
            target_instance,
            gap,
            false,
        )
    }

    /// Validate and resolve all registered parts and instance placements into a kernel [`Output`].
    pub fn resolve(&self) -> Result<Output> {
        Ok(resolve_parts(self.parts.clone(), &self.instances)?)
    }

    /// Inspect pairwise clearances across all unique instance pairs `(i, j)` (`i < j`) against
    /// `minimum_clearance`.
    pub fn check_clearances(&self, minimum_clearance: f64) -> Result<Report> {
        if !minimum_clearance.is_finite() || minimum_clearance < 0.0 {
            return Err(MoldError::InvalidArgument(
                "minimum_clearance must be finite and non-negative".into(),
            ));
        }
        let output = self.resolve()?;
        let count = output.instances.len();
        if count < 2 {
            return Err(MoldError::InvalidArgument(
                "check_clearances requires at least 2 placed instances".into(),
            ));
        }
        let pair_count = count * (count - 1) / 2;
        if pair_count > MAX_PAIRS {
            return Err(MoldError::InvalidArgument(format!(
                "assembly has {pair_count} instance pairs, exceeding maximum supported pair budget {MAX_PAIRS}"
            )));
        }

        let mut pairs = Vec::with_capacity(pair_count);
        for (i, first) in output.instances.iter().enumerate() {
            for second in &output.instances[(i + 1)..] {
                pairs.push(Pair {
                    first: first.name.clone(),
                    second: second.name.clone(),
                    minimum_clearance,
                });
            }
        }
        Ok(assembly_clearance::inspect(&output, &Params { pairs })?)
    }

    /// Resolve and export the assembly as a multi-node binary glTF 2.0 (`.glb`) buffer.
    pub fn to_glb_bytes(&self) -> Result<Vec<u8>> {
        let output = self.resolve()?;
        let options = ExportOptions {
            materials: self.materials.clone(),
            pivot: [0.0; 3],
        };
        Ok(assembly_export::glb(&output, &options)?)
    }

    /// Resolve and export the assembly as a multi-object 3MF (`.3mf`) package in `unit`.
    pub fn to_3mf_bytes(&self, unit: ThreeMfUnit) -> Result<Vec<u8>> {
        let output = self.resolve()?;
        Ok(to_3mf_assembly(&output, unit)?)
    }

    /// Export and write the multi-node `.glb` assembly to `path`, returning the byte count written.
    pub fn write_glb(&self, path: impl AsRef<Path>) -> Result<usize> {
        let bytes = self.to_glb_bytes()?;
        std::fs::write(path.as_ref(), &bytes)?;
        Ok(bytes.len())
    }

    /// Export and write the multi-object `.3mf` assembly to `path`, returning the byte count written.
    pub fn write_3mf(&self, path: impl AsRef<Path>, unit: ThreeMfUnit) -> Result<usize> {
        let bytes = self.to_3mf_bytes(unit)?;
        std::fs::write(path.as_ref(), &bytes)?;
        Ok(bytes.len())
    }

    /// Resolve and bake all placed instances into a single-draw-call merged `.glb` with a shared
    /// non-overlapping UV0 texture atlas and one 4-PNG PBR material (`albedo`, `mr`, `normal`, `ao`).
    pub fn bake_atlas(&self, options: &AssemblyAtlasOptions) -> Result<AssemblyAtlasReport> {
        let output = self.resolve()?;
        Ok(assembly_export::bake_assembly_atlas(&output, options)?)
    }

    /// Bake a single-draw-call texture-atlased `.glb` assembly, write it to `path`, and return the
    /// [`AssemblyAtlasReport`].
    pub fn write_atlas_glb(
        &self,
        path: impl AsRef<Path>,
        options: &AssemblyAtlasOptions,
    ) -> Result<AssemblyAtlasReport> {
        let report = self.bake_atlas(options)?;
        std::fs::write(path.as_ref(), &report.glb_bytes)?;
        Ok(report)
    }

    // --- Internal helpers ---

    fn place_vertical(
        &mut self,
        instance_name: String,
        part_name: String,
        target_instance: &str,
        gap: f32,
        above: bool,
    ) -> Result<&mut Self> {
        if !gap.is_finite() {
            return Err(MoldError::InvalidArgument(
                "vertical placement gap must be finite".into(),
            ));
        }
        validate_assembly_name(&instance_name, "instance")?;
        if self.instances.iter().any(|inst| inst.name == instance_name) {
            return Err(MoldError::InvalidArgument(format!(
                "duplicate assembly instance name '{instance_name}'"
            )));
        }
        if !self.parts.contains_key(&part_name) {
            return Err(MoldError::InvalidArgument(format!(
                "unknown assembly part '{part_name}'"
            )));
        }
        if !self
            .instances
            .iter()
            .any(|inst| inst.name == target_instance)
        {
            return Err(MoldError::InvalidArgument(format!(
                "unknown target assembly instance '{target_instance}'"
            )));
        }

        let resolved = self.resolve()?;
        let target = resolved
            .instances
            .iter()
            .find(|inst| inst.name == target_instance)
            .ok_or_else(|| {
                MoldError::InvalidArgument(format!(
                    "unknown target assembly instance '{target_instance}'"
                ))
            })?;
        let target_part = resolved.parts.get(&target.part).ok_or_else(|| {
            MoldError::InvalidArgument(format!(
                "missing part '{}' for target instance",
                target.part
            ))
        })?;
        let (t_min, t_max) = world_aabb_f64(&target_part.mesh, &target.frame).ok_or_else(|| {
            MoldError::InvalidArgument(format!(
                "target assembly instance '{target_instance}' has an empty mesh"
            ))
        })?;

        let source_part = resolved.parts.get(&part_name).ok_or_else(|| {
            MoldError::InvalidArgument(format!("unknown assembly part '{part_name}'"))
        })?;
        let (p_min, p_max) = local_aabb_f64(&source_part.mesh).ok_or_else(|| {
            MoldError::InvalidArgument(format!("assembly part '{part_name}' has an empty mesh"))
        })?;

        let t_mid_x = 0.5 * (t_min[0] + t_max[0]);
        let t_mid_y = 0.5 * (t_min[1] + t_max[1]);
        let p_mid_x = 0.5 * (p_min[0] + p_max[0]);
        let p_mid_y = 0.5 * (p_min[1] + p_max[1]);

        let tx = t_mid_x - p_mid_x;
        let ty = t_mid_y - p_mid_y;
        let tz = if above {
            t_max[2] + f64::from(gap) - p_min[2]
        } else {
            t_min[2] - f64::from(gap) - p_max[2]
        };

        let translation = [tx as f32, ty as f32, tz as f32];
        if translation.iter().any(|v| !v.is_finite()) {
            return Err(MoldError::InvalidArgument(
                "computed vertical placement translation exceeds finite f32 range".into(),
            ));
        }

        self.place(instance_name, part_name, translation, [0.0, 0.0, 0.0])
    }
}

fn validate_assembly_name(name: &str, kind: &str) -> Result<()> {
    if name.is_empty() || name.len() > 128 || name.chars().any(char::is_control) {
        return Err(MoldError::InvalidArgument(format!(
            "assembly {kind} name must be 1..=128 non-control characters"
        )));
    }
    Ok(())
}

fn local_aabb_f64(mesh: &PolyMesh) -> Option<([f64; 3], [f64; 3])> {
    let mut iter = mesh.vertices.values();
    let first = iter.next()?.map(f64::from);
    let mut lo = first;
    let mut hi = first;
    for p in iter {
        let q = p.map(f64::from);
        lo = std::array::from_fn(|k| lo[k].min(q[k]));
        hi = std::array::from_fn(|k| hi[k].max(q[k]));
    }
    Some((lo, hi))
}

fn world_aabb_f64(mesh: &PolyMesh, frame: &Frame) -> Option<([f64; 3], [f64; 3])> {
    let mut iter = mesh
        .vertices
        .values()
        .map(|p| transform_point_f64(frame, *p));
    let first = iter.next()?;
    let mut lo = first;
    let mut hi = first;
    for q in iter {
        lo = std::array::from_fn(|k| lo[k].min(q[k]));
        hi = std::array::from_fn(|k| hi[k].max(q[k]));
    }
    Some((lo, hi))
}

fn transform_point_f64(frame: &Frame, p: [f32; 3]) -> [f64; 3] {
    let pf = p.map(f64::from);
    std::array::from_fn(|i| {
        f64::from(frame.translation[i])
            + f64::from(frame.rotation[i][0]) * pf[0]
            + f64::from(frame.rotation[i][1]) * pf[1]
            + f64::from(frame.rotation[i][2]) * pf[2]
    })
}

fn sin_cos_degrees(degrees: f64) -> (f64, f64) {
    match degrees.rem_euclid(360.0) {
        0.0 => (0.0, 1.0),
        90.0 => (1.0, 0.0),
        180.0 => (0.0, -1.0),
        270.0 => (-1.0, 0.0),
        _ => degrees.to_radians().sin_cos(),
    }
}

fn mat_mul(a: [[f64; 3]; 3], b: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    std::array::from_fn(|r| {
        std::array::from_fn(|c| a[r][0] * b[0][c] + a[r][1] * b[1][c] + a[r][2] * b[2][c])
    })
}

fn euler_xyz_matrix_f64(rot_deg: [f64; 3]) -> [[f64; 3]; 3] {
    let (sx, cx) = sin_cos_degrees(rot_deg[0]);
    let (sy, cy) = sin_cos_degrees(rot_deg[1]);
    let (sz, cz) = sin_cos_degrees(rot_deg[2]);
    let rx = [[1.0, 0.0, 0.0], [0.0, cx, -sx], [0.0, sx, cx]];
    let ry = [[cy, 0.0, sy], [0.0, 1.0, 0.0], [-sy, 0.0, cy]];
    let rz = [[cz, -sz, 0.0], [sz, cz, 0.0], [0.0, 0.0, 1.0]];
    mat_mul(rz, mat_mul(ry, rx))
}

fn to_f32_mat3(m: [[f64; 3]; 3]) -> Result<[[f32; 3]; 3]> {
    let out = [
        [m[0][0] as f32, m[0][1] as f32, m[0][2] as f32],
        [m[1][0] as f32, m[1][1] as f32, m[1][2] as f32],
        [m[2][0] as f32, m[2][1] as f32, m[2][2] as f32],
    ];
    if out.iter().flatten().any(|x| !x.is_finite()) {
        return Err(MoldError::InvalidArgument(
            "assembly rotation matrix exceeds finite f32 range".into(),
        ));
    }
    Ok(out)
}
