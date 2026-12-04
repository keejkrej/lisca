//! Small filesystem helpers shared by the product writes.
//!
//! Writes go through a sibling temporary file and a rename so a reader sees
//! either the old file or the complete new one. Staging directories inside the
//! workspace let the core reuse the `lisca` domain writers and still publish
//! the result atomically.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use crate::error::NativeError;

static NEXT_STAGING: AtomicU64 = AtomicU64::new(0);

/// Replace `path` with `contents` via a sibling temp file and rename.
pub(crate) fn atomic_write(path: &Path, contents: &[u8]) -> Result<(), NativeError> {
    let parent = path
        .parent()
        .ok_or_else(|| NativeError::io(format!("{} has no parent directory", path.display())))?;
    fs::create_dir_all(parent).map_err(|error| {
        NativeError::io(format!("failed to create {}: {error}", parent.display()))
    })?;
    let tmp = parent.join(format!(
        ".{}.{}.tmp",
        path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("lisca"),
        unique_suffix()
    ));
    if let Err(error) = fs::write(&tmp, contents) {
        let _ = fs::remove_file(&tmp);
        return Err(NativeError::io(format!(
            "failed to write {}: {error}",
            path.display()
        )));
    }
    if let Err(error) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(NativeError::io(format!(
            "failed to publish {}: {error}",
            path.display()
        )));
    }
    Ok(())
}

/// Move `source` onto `target`, replacing an existing file atomically.
pub(crate) fn atomic_move(source: &Path, target: &Path) -> Result<(), NativeError> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|error| {
            NativeError::io(format!("failed to create {}: {error}", parent.display()))
        })?;
    }
    fs::rename(source, target).map_err(|error| {
        NativeError::io(format!(
            "failed to move {} to {}: {error}",
            source.display(),
            target.display()
        ))
    })
}

/// Remove `path` if it exists.
pub(crate) fn remove_if_exists(path: &Path) -> Result<(), NativeError> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(NativeError::io(format!(
            "failed to remove {}: {error}",
            path.display()
        ))),
    }
}

/// Create a private staging directory under `workspace` and return its path.
pub(crate) fn staging_dir(workspace: &Path, label: &str) -> Result<PathBuf, NativeError> {
    let root = workspace.join(".lisca-native");
    fs::create_dir_all(&root).map_err(|error| {
        NativeError::io(format!("failed to create {}: {error}", root.display()))
    })?;
    let path = root.join(format!("{label}-{}", unique_suffix()));
    fs::create_dir_all(&path).map_err(|error| {
        NativeError::io(format!("failed to create {}: {error}", path.display()))
    })?;
    Ok(path)
}

/// Best-effort removal of a staging directory.
pub(crate) fn remove_staging(path: &Path) {
    let _ = fs::remove_dir_all(path);
}

/// A unique-enough suffix for temp and staging names.
fn unique_suffix() -> String {
    let counter = NEXT_STAGING.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    format!("{}-{nanos}-{counter}", std::process::id())
}

/// Resolve a caller path without requiring it to exist.
pub(crate) fn normalized_path(path: &Path) -> PathBuf {
    path.canonicalize()
        .unwrap_or_else(|_| std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()))
}

/// Reject a path that is not the workspace root or inside it.
pub(crate) fn ensure_within(root: &Path, path: &Path) -> Result<(), NativeError> {
    let root = normalized_path(root);
    let path = normalized_path(path);
    if path == root || path.starts_with(&root) {
        Ok(())
    } else {
        Err(NativeError::invalid_input(format!(
            "{} escapes the workspace {}",
            path.display(),
            root.display()
        )))
    }
}
