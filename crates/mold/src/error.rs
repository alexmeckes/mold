//! Error and result types for the `mold` facade crate.

use thiserror::Error;

/// Unified error type returned by `mold` modeling, asset pipeline, and export operations.
#[derive(Debug, Error)]
pub enum MoldError {
    /// Underlying geometry kernel validation or modeling error.
    #[error(transparent)]
    Model(#[from] mesh_model::ModelError),

    /// Document transaction, history, or binary checkpoint error.
    #[error(transparent)]
    Document(#[from] mesh_document::DocumentError),

    /// Standalone runtime (`MOLDPAK1`, streaming, animation, IK) error.
    #[error(transparent)]
    Runtime(#[from] mold_runtime::RuntimeError),

    /// Filesystem or I/O error.
    #[error(transparent)]
    Io(#[from] std::io::Error),

    /// Caller supplied an invalid argument or violated a modeling precondition.
    #[error("invalid argument: {0}")]
    InvalidArgument(String),
}

/// Convenience result alias for `mold` operations.
pub type Result<T> = std::result::Result<T, MoldError>;
