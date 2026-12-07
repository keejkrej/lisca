//! LiSCA analysis: shared workspace I/O plus thin per-assay sidecar callers under `assays/`.

#[cfg(feature = "app")]
pub mod array;

#[cfg(feature = "app")]
pub mod assays;
#[cfg(feature = "app")]
pub mod excluded_rois;
#[cfg(feature = "app")]
mod output;
#[cfg(feature = "app")]
pub mod position_index;
#[cfg(feature = "app")]
pub mod sample;

#[cfg(feature = "app")]
pub use output::workspace_analysis_manifest;
