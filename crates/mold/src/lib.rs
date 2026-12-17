#![forbid(unsafe_code)]
//! Ergonomic Rust library facade for **Mold** — a deterministic, watertight CAD & game-asset
//! polygon modeling engine.
//!
//! Embed `mold` directly in a Rust game engine (such as **Kiln**) or procedural asset tool with
//! zero JSON boilerplate and zero FFI to obtain:
//! 1. **Direct zero-parse GPU-ready buffers** ([`EngineAsset`], [`EngineMesh`], [`SubMesh`],
//!    [`ColliderMesh`]) containing indexed `positions`, `normals`, `uvs`, `tangents`, `indices`,
//!    submesh material slices, `LOD0..LODn`, and convex collision proxies ready to upload into
//!    `wgpu`.
//! 2. **Full export & checkpoint support** (`.to_glb_bytes()`, `.write_glb(path)`,
//!    `.to_obj_string()`, `.to_binary_checkpoint()`, [`Model::from_binary`]).
//!
//! # Quick Start (Kiln Game-Asset Pipeline)
//!
//! ```no_run
//! use mold::prelude::*;
//!
//! # fn main() -> mold::Result<()> {
//! let recess = Model::box_solid([1.2, 0.8, 0.4])?.translate([0.0, 0.0, 1.25])?;
//!
//! let asset = Model::sketch_extrude(
//!         ProfileShape::RoundedRectangle {
//!             center: [0.0, 0.0],
//!             size: [2.0, 1.6],
//!             radius: 0.2,
//!             segments: 4,
//!         },
//!         vec![],
//!         1.2,
//!     )?
//!     .chamfer_outer_caps(0.1)?
//!     .boolean_diff(&recess)?
//!     .assign_material_all(
//!         "hull_armor",
//!         PbrMaterial::new("hull_armor", [0.22, 0.26, 0.30, 1.0])
//!             .metallic(0.85)
//!             .roughness(0.35),
//!     )?
//!     .assign_material_by_normal(
//!         "emissive_trim",
//!         [1.0, 0.0, 0.0],
//!         0.99,
//!         PbrMaterial::new("emissive_trim", [0.1, 0.85, 1.0, 1.0])
//!             .roughness(0.2)
//!             .emissive([0.1, 0.7, 1.0]),
//!     )?
//!     .smart_uv_unwrap(SmartUvOptions::default())?
//!     .generate_lods(&[0.5, 0.25], LodMethod::Qem)?
//!     .fit_collision(AutoCollisionMode::ConvexHull, 1, 32, "kiln_crate")?
//!     .to_engine_asset("kiln_crate")?;
//!
//! // Upload `asset.lod0.positions`, `normals`, `uvs`, `tangents`, `indices` straight to `wgpu`,
//! // or export a complete multi-LOD + collider GLB bundle:
//! let _glb_bytes = asset.to_glb_bytes()?;
//! # Ok(())
//! # }
//! ```

pub mod builder;
pub mod engine;
pub mod error;

pub use builder::Model;
pub use engine::{ColliderMesh, EngineAsset, EngineMesh, PbrMaterial, SubMesh};
pub use error::{MoldError, Result};

// Key re-exported geometry kernel types so callers rarely need to import `mesh_model` directly.
pub use mesh_document::{Command, Document};
pub use mesh_model::{
    BooleanKind, EdgeId, FaceId, Operation, PolyMesh, ProfileHole as NamedHole, ProfileShape,
    VertexId,
    boolean::CutSide,
    collision::AutoCollisionMode,
    deform::Deformation,
    game::{
        SmartUvOptions, SmartUvReport,
        derived::LodMethod,
        export::{AlphaMode, Material},
    },
};

/// Convenient glob import for everyday Mold modeling and engine asset pipelines.
pub mod prelude {
    pub use crate::{
        AlphaMode, AutoCollisionMode, BooleanKind, ColliderMesh, CutSide, Deformation, EdgeId,
        EngineAsset, EngineMesh, FaceId, LodMethod, Material, Model, MoldError, NamedHole,
        PbrMaterial, PolyMesh, ProfileShape, Result, SmartUvOptions, SmartUvReport, SubMesh,
        VertexId,
    };
}
