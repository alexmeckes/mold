//! Bounded geometry checks for exports, supplied field evidence and measurement policies.
//!
//! These checks preserve the exported binary64 coordinates and indexing.
//! Use [read_obj] to read an export or [ObjMesh::validate] before checking
//! arrays from another source.

mod assembly;
mod boxes;
mod contacts;
mod core;
mod field;
mod glb;
pub mod json_input;
mod material_intervals;
mod measure;
mod panels;
mod plane_profile;
mod profiles;

pub use assembly::check_assembly;
pub use boxes::{check_box_difference, check_box_union};
pub use contacts::check_self_intersections;
pub use core::{
    ObjMesh, check_landmarks, check_landmarks_path, check_obj, read_obj, require_positive_volume,
};
pub use glb::{
    GlbFidelityMismatches, GlbFidelityReport, GlbFidelityWitness, check_glb, check_glb_bytes,
    check_owned_glb_fidelity, check_owned_glb_fidelity_with_textures,
};

pub use field::check_field;
pub use material_intervals::{check_material_intervals, check_material_intervals_path};
pub use measure::{MeasurementError, measure};
pub use panels::check_panels;
pub use plane_profile::{check_plane_capped_profile, check_plane_capped_profile_with_error};
pub use profiles::check_extruded_profile;

use num_rational::BigRational;

pub(crate) type Rat = BigRational;

pub(crate) fn rat(value: f64) -> Rat {
    Rat::from_float(value).expect("validated finite coordinate")
}

use core::{bounded_number, fsum, hypot};
