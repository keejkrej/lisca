//! Transport-free native core for LiSCA.
//!
//! The crate owns LiSCA's coarse native operations (workspace summary,
//! acquisition inspection, frame loading, and grid preview) behind plain Rust
//! handles and hand-written versioned DTOs. It owns no HTTP server or transport
//! surface and no napi-rs types, and it does not depend on the app's generated
//! wire protocol. It reuses the existing `lisca` kernels, whose shared crate
//! still backs the legacy app server.
//!
//! Consumers:
//! - `crates/lisca-napi` adapts [`NativeInterface`] to Node-API for Bun and Node.
//! - The pure-Rust Rune desktop shell links this crate directly.
//!
//! Scientific work stays in the existing `lisca` kernels (`image_source`,
//! `aligner`); this crate only translates inputs and outputs.

#![forbid(unsafe_code)]

mod acquisition;
mod dto;
mod error;
mod interface;
mod workspace;

pub use acquisition::Acquisition;
pub use dto::{
    AssaySampleV1, AssaySummaryV1, ContrastRangeV1, DetectGridInputV1, DetectGridOptionsV1,
    FrameIndexV1, FrameV1, GridPreviewV1, GridShapeV1, SourceDescriptorV1, SourceSummaryV1,
    WorkspaceStageV1, WorkspaceSummaryV1, INTERFACE_VERSION,
};
pub use error::{NativeError, NativeErrorCode};
pub use interface::{NativeCore, NativeInterface};
pub use workspace::Workspace;
