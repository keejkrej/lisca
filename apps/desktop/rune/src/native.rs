//! The window's one door to LiSCA's native core.
//!
//! The shell calls `lisca-native` in process: no FFI, no HTTP server, no Tauri IPC, and no
//! duplicated reading of workspace files here.

use std::path::Path;

use lisca_native::{NativeCore, NativeInterface};

use crate::WorkspaceReport;

/// Opens `workspace` and asks the native core what it already contains.
pub fn workspace_report(workspace: &Path) -> Result<WorkspaceReport, String> {
    let summary = NativeCore::new()
        .open_workspace(&workspace.display().to_string())
        .map_err(|error| error.to_string())?;

    let (assay, samples, detail, assay_error) = match (&summary.assay, &summary.assay_error) {
        (Some(assay), error) => {
            let source = assay
                .source
                .as_ref()
                .map(|source| format!("{} ({})", source.path(), source.kind()))
                .unwrap_or_else(|| "not recorded in assay.json".to_string());
            let detail = match error {
                Some(error) => format!("{source} · {error}"),
                None => source,
            };
            (
                assay.assay_type.clone(),
                assay.samples.len(),
                detail,
                error.clone(),
            )
        }
        (None, Some(error)) => (
            "unreadable assay.json".to_string(),
            0,
            error.clone(),
            Some(error.clone()),
        ),
        (None, None) => (
            "no assay.json yet".to_string(),
            0,
            "Open the acquisition first, then save an assay.".to_string(),
            None,
        ),
    };

    Ok(WorkspaceReport {
        assay,
        assay_error,
        stage: summary.stage.as_str().to_string(),
        samples,
        rois: summary.roi_count,
        positions: summary.roi_positions.len(),
        detail,
    })
}
