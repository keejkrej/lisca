//! Transport-free native core for LiSCA.
//!
//! The crate owns LiSCA's coarse product operations behind plain Rust handles
//! and hand-written versioned DTOs: workspace/assay reads and writes, source
//! scanning and frame loading, alignment reads/writes, ROI annotation, Smart
//! segment, and the analysis manifest. It owns no HTTP server or transport
//! surface and no napi-rs types, and it does not depend on any generated wire
//! protocol. It reuses the existing `lisca` kernels and their persisted types.
//!
//! Consumers:
//! - `crates/lisca-napi` adapts [`NativeInterface`] to Node-API for Bun and Node.
//! - The pure-Rust Rune desktop shell links this crate directly.
//!
//! Scientific work stays in the existing `lisca` kernels (`image_source`,
//! `aligner`, `roi`, `smart`, `analysis`); this crate only translates inputs,
//! adds product identity/conflict rules, and publishes writes atomically.

#![forbid(unsafe_code)]

mod acquisition;
mod align;
mod annotate;
mod dto;
mod error;
mod fs_util;
mod interface;
mod workspace;

pub use acquisition::Acquisition;
pub use dto::{
    AlignDriftV2, AlignOutputPathsV2, AnalysisFileV2, AnalysisManifestV2, AnnotationLabelV2,
    AnnotationMaskV2, AssayDocumentV2, AssaySampleV1, AssaySummaryV1, ContrastRangeV1,
    CropPositionInputV2, CropPositionV2, DetectGridInputV1, DetectGridOptionsV1,
    DetectGridResultV2, DriftKeyframeV2, FrameIndexV1, FrameV1, GridPreviewV1, GridShapeV1,
    GridStateV2, LoadedRoiAnnotationV2, PatternBoxV2, PatternCoordV2, RoiBoxV2,
    RoiFrameAnnotationV2, RoiFrameIndexV2, RoiPositionV2, RoiWorkspaceScanV2, SaveAssayInputV2,
    SaveAssayResultV2, SaveBboxInputV2, SaveBboxResultV2, SaveRoiAnnotationInputV2,
    SavedAlignStateV2, SmartSegmentInputV2, SmartSegmentPointV2, SmartSegmentResultV2,
    SourceDescriptorV1, SourceSummaryV1, WorkspaceStageV1, WorkspaceSummaryV1, INTERFACE_VERSION,
};
pub use error::{NativeError, NativeErrorCode};
pub use interface::{runtime_error, InProcessBackend, NativeCore, NativeInterface, NativeRuntime};
pub use workspace::Workspace;

/// The hand-written, versioned runtime DTOs re-exported for the same native
/// Interface. These are not generated wire types and contain no Axum shapes.
pub mod runtime {
    pub use lisca_runtime::dto::*;
    pub use lisca_runtime::{RuntimeError, RuntimeHandle, SchedulerConfig};
}
