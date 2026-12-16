//! Transport-free, stateful LiSCA runtime.
//!
//! [`NativeRuntime`] is the one long-lived host a native worker (NAPI) or a Rune
//! shell holds. It owns the task scheduler, crop and analysis indexes, and the
//! label-free inference configuration. It exposes only hand-written DTOs from
//! [`dto`]; the persisted kernel types in `lisca::domain` stay behind it and
//! never cross the native or Rune interface directly.
//!
//! Operations on one host:
//! - Tasks: `list_tasks`, `task`, `step`, `cancel_task`, `dismiss_task`,
//!   `cancel_step`, `retry_step`, `wait_for_task`.
//! - Crop: `start_crop` (start or attach), `crop_progress`, `crop_latest`,
//!   `cancel_crop`, `retry_crop_position`.
//! - Analysis: `start_analysis`, `analysis_progress`, `analysis_latest`,
//!   `analysis_results`, `analysis_manifest`, `cancel_analysis`.
//! - Inference: `inference_health`, `configure_inference`,
//!   `list_reference_sets`, `build_references`, `classify`.
//!
//! `start_crop`, `start_analysis`, `wait_for_task`, and the inference calls are
//! async. Matching `*_blocking` methods exist for a host built with
//! [`NativeRuntime::host`].
//!
//! ```
//! use lisca_runtime::{NativeRuntime, SchedulerConfig};
//!
//! let runtime = NativeRuntime::host(SchedulerConfig {
//!     capacity: 4,
//!     history_cap: 100,
//! })
//! .expect("runtime host");
//! let tasks = runtime.list_tasks().expect("task list");
//! assert!(tasks.is_empty());
//! ```

use std::path::{Component, Path, PathBuf};

mod analysis;
mod crop;
mod inference;
mod runtime;

pub mod dto;
pub mod error;
pub mod scheduler;

pub mod control;

pub use control::{
    ActiveOperation, Actor, ControlError, ControlMode, ControlPermit, ControlTransition,
    OperationKind, OperationPhase, RegistrationOutcome, TerminalState, WorkspaceControl,
    WorkspaceControlStatus, DEFAULT_AGENT_NAME, HOST_WORKSPACE,
};
pub use dto::*;
pub use error::{RetryError, RuntimeError};
pub use runtime::NativeRuntime;
pub use scheduler::{
    SchedulerConfig, SchedulerError, StepContext, StepFailure, StepSpec, TaskScheduler, TaskSpec,
};

// Re-exported for hosts that want to `spawn` work on the same runtime without
// depending on Tokio directly.
pub use tokio::runtime::Handle as RuntimeHandle;

/// Normalize a workspace path for request/workspace identity.
///
/// Existing paths are canonicalized. Missing paths are made absolute and
/// normalized lexically so `a/./b` and `a/c/../b` share one admission key.
pub fn normalize_workspace_path(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let path = Path::new(trimmed);
    path.canonicalize()
        .unwrap_or_else(|_| {
            let absolute = if path.is_absolute() {
                path.to_path_buf()
            } else {
                std::env::current_dir()
                    .map(|current| current.canonicalize().unwrap_or(current).join(path))
                    .unwrap_or_else(|_| path.to_path_buf())
            };
            normalize_lexically(&absolute)
        })
        .to_string_lossy()
        .into_owned()
}

fn normalize_lexically(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(_) | Component::RootDir | Component::Normal(_) => {
                normalized.push(component.as_os_str());
            }
            Component::CurDir => {}
            Component::ParentDir => {
                if !normalized.pop() && !path.has_root() {
                    normalized.push(Component::ParentDir.as_os_str());
                }
            }
        }
    }
    normalized
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_keys_are_trimmed_even_when_the_path_does_not_exist() {
        let missing = normalize_workspace_path("/does/not/exist");
        assert!(std::path::Path::new(&missing).ends_with("does/not/exist"));
        assert_eq!(normalize_workspace_path("  /does/not/exist  "), missing);
        assert_eq!(normalize_workspace_path("  "), "");
    }

    #[test]
    fn nonexistent_workspace_aliases_are_normalized_lexically() {
        let unique = format!("lisca-missing-workspace-{}", uuid::Uuid::new_v4());
        let direct = normalize_workspace_path(&format!("{unique}/positions"));
        let dotted = normalize_workspace_path(&format!("./{unique}/./positions"));
        let parent = normalize_workspace_path(&format!("{unique}/discarded/../positions"));

        assert_eq!(direct, dotted);
        assert_eq!(direct, parent);
        assert!(Path::new(&direct).is_absolute());
    }

    #[test]
    fn host_constructs_and_lists_an_empty_task_center() {
        let runtime = NativeRuntime::host(SchedulerConfig {
            capacity: 1,
            history_cap: 10,
        })
        .expect("host");
        assert!(runtime.list_tasks().unwrap().is_empty());
    }
}
