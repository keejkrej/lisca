//! The module's coarse native interface.
//!
//! Four operations cover the vertical slice. A NAPI adapter and a pure-Rust
//! Rune consumer both call this trait; neither type in this module depends on
//! napi-rs or on the app's generated wire protocol.

use crate::{
    acquisition::Acquisition,
    dto::{
        DetectGridInputV1, FrameIndexV1, FrameV1, GridPreviewV1, SourceDescriptorV1,
        SourceSummaryV1, WorkspaceSummaryV1,
    },
    error::NativeError,
    workspace::Workspace,
};

/// The native operations LiSCA exposes, independent of transport.
pub trait NativeInterface: Send + Sync {
    /// Open a workspace folder and summarize its assay and pipeline stage.
    fn open_workspace(&self, workspace_path: &str) -> Result<WorkspaceSummaryV1, NativeError>;

    /// Scan an acquisition's positions and axes.
    fn inspect_source(&self, source: SourceDescriptorV1) -> Result<SourceSummaryV1, NativeError>;

    /// Load one frame from an acquisition.
    fn load_frame(
        &self,
        source: SourceDescriptorV1,
        frame: FrameIndexV1,
    ) -> Result<FrameV1, NativeError>;

    /// Preview the micropattern lattice on one frame without writing files.
    fn detect_grid(&self, input: DetectGridInputV1) -> Result<GridPreviewV1, NativeError>;
}

/// Default, stateless implementation of [`NativeInterface`].
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct NativeCore;

impl NativeCore {
    pub const fn new() -> Self {
        Self
    }
}

impl NativeInterface for NativeCore {
    fn open_workspace(&self, workspace_path: &str) -> Result<WorkspaceSummaryV1, NativeError> {
        Workspace::open(workspace_path)?.summary()
    }

    fn inspect_source(&self, source: SourceDescriptorV1) -> Result<SourceSummaryV1, NativeError> {
        Acquisition::open(source).scan()
    }

    fn load_frame(
        &self,
        source: SourceDescriptorV1,
        frame: FrameIndexV1,
    ) -> Result<FrameV1, NativeError> {
        Acquisition::open(source).load_frame(frame)
    }

    fn detect_grid(&self, input: DetectGridInputV1) -> Result<GridPreviewV1, NativeError> {
        Acquisition::open(input.source).detect_grid(input.options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dto::WorkspaceStageV1;

    #[test]
    fn native_core_opens_a_workspace_through_the_interface() {
        let temp = tempfile::tempdir().expect("temp");
        std::fs::write(temp.path().join("assay.json"), r#"{"type":"lnp-binding"}"#).expect("assay");
        let summary = NativeCore::new()
            .open_workspace(&temp.path().to_string_lossy())
            .expect("summary");
        assert_eq!(summary.stage, WorkspaceStageV1::Assay);
        assert_eq!(summary.assay.expect("assay").assay_type, "lnp-binding");
    }

    #[test]
    fn native_core_reports_missing_workspaces() {
        let temp = tempfile::tempdir().expect("temp");
        let error = NativeCore::new()
            .open_workspace(&temp.path().join("missing").to_string_lossy())
            .expect_err("missing");
        assert_eq!(error.code(), crate::error::NativeErrorCode::NotFound);
    }
}
