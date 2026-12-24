//! LiSCA analysis: shared workspace I/O plus thin per-assay sidecar callers under `assays/`.

#[cfg(feature = "app")]
pub mod array;

#[cfg(feature = "app")]
pub mod assays;
pub mod excluded_rois;
#[cfg(feature = "app")]
mod output;
#[cfg(feature = "app")]
pub mod position_index;
#[cfg(feature = "app")]
pub mod sample;

#[cfg(feature = "app")]
pub use output::{
    published_file, published_generation, workspace_analysis_manifest, OutputSnapshot,
};

/// A pending workspace can contain files left over from an older analysis or
/// only some of the outputs of the current attempt. Neither is publishable.
pub const ANALYSIS_INCOMPLETE: &str = ".lisca-analysis-incomplete";
pub const ANALYSIS_INCOMPLETE_CONTENT: &[u8] = b"LiSCA analysis incomplete v1\n";

pub fn analysis_incomplete(workspace: &std::path::Path) -> Result<bool, String> {
    match workspace.join(ANALYSIS_INCOMPLETE).symlink_metadata() {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(format!("Could not verify {ANALYSIS_INCOMPLETE}: {error}")),
    }
}

/// Called while the crop publisher holds its workspace lock. A crop in a
/// fresh workspace has no previous analysis to invalidate. Revoke a stopped
/// run's retry permission whenever the underlying inputs changed.
pub fn invalidate_analysis(workspace: &std::path::Path) -> Result<(), String> {
    if !analysis_incomplete(workspace)? {
        #[cfg(feature = "app")]
        if workspace_analysis_manifest(workspace)?.is_empty() {
            return Ok(());
        }
        #[cfg(not(feature = "app"))]
        if !["analysis", "traces", "results"]
            .iter()
            .any(|name| workspace.join(name).is_dir())
        {
            return Ok(());
        }
    }
    begin_analysis_update(workspace)
}

pub fn analysis_update_owner(workspace: &std::path::Path) -> Result<Option<String>, String> {
    if analysis_incomplete(workspace)? {
        marker_owner(&workspace.join(ANALYSIS_INCOMPLETE))
    } else {
        Ok(None)
    }
}

fn marker_owner(path: &std::path::Path) -> Result<Option<String>, String> {
    let error = |e| format!("Could not verify {ANALYSIS_INCOMPLETE}: {e}");
    let invalid =
        || format!("Unrecognized {ANALYSIS_INCOMPLETE}. Check the workspace before analyzing.");
    let meta = path.symlink_metadata().map_err(error)?;
    if !meta.is_file() || meta.len() > (ANALYSIS_INCOMPLETE_CONTENT.len() + 36) as u64 {
        return Err(invalid());
    }
    let bytes = std::fs::read(path).map_err(error)?;
    let owner = bytes
        .strip_prefix(ANALYSIS_INCOMPLETE_CONTENT)
        .ok_or_else(invalid)?;
    if owner.is_empty() {
        return Ok(None);
    }
    let owner = std::str::from_utf8(owner).map_err(|_| invalid())?;
    uuid::Uuid::parse_str(owner).map_err(|_| invalid())?;
    Ok(Some(owner.to_string()))
}

/// The caller holds the crop/analysis lock for the entire mutation. A new
/// run supersedes any interrupted attempt. Only the original generation may
/// resume a later stage against existing intermediates.
pub fn claim_analysis_update(
    workspace: &std::path::Path,
    generation: Option<&str>,
    resume: bool,
) -> Result<(), String> {
    let path = workspace.join(ANALYSIS_INCOMPLETE);
    let exists = analysis_incomplete(workspace)?;
    let previous = if exists { marker_owner(&path)? } else { None };
    if resume {
        if generation.is_some() && previous.as_deref() == generation {
            return Ok(());
        }
        return Err(
            "Analysis inputs changed in another window. Start a fresh analysis.".to_string(),
        );
    }
    if exists && previous.as_deref() == generation {
        return Ok(());
    }
    let mut bytes = ANALYSIS_INCOMPLETE_CONTENT.to_vec();
    if let Some(id) = generation {
        uuid::Uuid::parse_str(id).map_err(|error| error.to_string())?;
        bytes.extend_from_slice(id.as_bytes());
    }
    replace_file(&path, &bytes)
}

/// Keep the prior file intact until a complete replacement is on disk. A
/// per-write scratch file also avoids truncating any linked original.
fn replace_file(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let temp = path.with_file_name(format!(".lisca-{}.tmp", uuid::Uuid::new_v4()));
    let mut file = std::fs::File::create_new(&temp)
        .map_err(|error| format!("Cannot stage {}: {error}", path.display()))?;
    let write = file.write_all(bytes).and_then(|_| file.sync_all());
    drop(file);
    write
        .and_then(|_| std::fs::rename(&temp, path))
        .map_err(|error| {
            let _ = std::fs::remove_file(temp);
            format!("Cannot publish {}: {error}", path.display())
        })
}

pub fn begin_analysis_update(workspace: &std::path::Path) -> Result<(), String> {
    claim_analysis_update(workspace, None, false)
}

pub fn finish_analysis_update(workspace: &std::path::Path) -> Result<(), String> {
    let path = workspace.join(ANALYSIS_INCOMPLETE);
    marker_owner(&path)?;
    std::fs::remove_file(&path)
        .map_err(|error| format!("Failed to publish {}: {error}", path.display()))
}
