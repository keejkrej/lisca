//! A task can overwrite several outputs before failing. Keep the workspace
//! unpublished until an entire analysis finishes, even across a process exit.
//! Unmarked workspaces include the existing pre-marker projects.

use std::{
    fs::File,
    path::{Path, PathBuf},
    sync::Arc,
};

use crate::{RuntimeError, TaskScheduler, TaskStatusV1};

pub(super) struct PendingRun {
    workspace: PathBuf,
    _workspace_lock: File,
}

pub(super) fn incomplete(workspace: &str) -> Result<bool, RuntimeError> {
    lisca::analysis::analysis_incomplete(Path::new(workspace)).map_err(RuntimeError::io)
}

impl PendingRun {
    pub(super) fn acquire(
        workspace: &str,
        generation: &str,
        resume: bool,
    ) -> Result<Arc<Self>, RuntimeError> {
        let workspace = Path::new(workspace);
        let lock =
            lisca::aligner::lock_analysis_workspace(workspace).map_err(RuntimeError::conflict)?;
        lisca::analysis::claim_analysis_update(workspace, Some(generation), resume)
            .map_err(RuntimeError::conflict)?;
        Ok(Arc::new(Self {
            workspace: workspace.to_path_buf(),
            _workspace_lock: lock,
        }))
    }

    pub(super) fn track(
        self: Arc<Self>,
        scheduler: &TaskScheduler,
        task_id: &str,
    ) -> Result<(), RuntimeError> {
        scheduler.on_terminal(task_id, move |status| {
            if status == TaskStatusV1::Completed {
                if let Err(error) = lisca::analysis::finish_analysis_update(&self.workspace) {
                    tracing::warn!(%error, "Could not publish analysis results");
                }
            }
        })?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SchedulerConfig, StepSpec, TaskSpec};
    use lisca::analysis::ANALYSIS_INCOMPLETE as MARKER;
    use std::fs;

    #[tokio::test]
    async fn interrupted_attempt_can_be_replaced_by_a_successful_empty_run() {
        let root = tempfile::tempdir().unwrap();
        let workspace = root.path().to_str().unwrap();
        lisca::analysis::begin_analysis_update(root.path()).unwrap();
        assert!(incomplete(workspace).unwrap());

        let scheduler = TaskScheduler::new(SchedulerConfig {
            capacity: 1,
            history_cap: 10,
        })
        .unwrap();
        let tasks = super::super::AnalysisTasks::new();
        assert_eq!(
            tasks.latest(&scheduler, workspace).unwrap().unwrap().status,
            crate::AnalysisStatusV1::Error
        );
        tasks
            .submit(&scheduler, "empty", workspace, |_| {
                scheduler.submit(TaskSpec::new(
                    "analysis/test",
                    workspace,
                    true,
                    vec![StepSpec::new("finalize", 1, |_| async { Ok(()) })],
                ))
            })
            .unwrap();
        let id = tasks.task_id("empty").unwrap().unwrap();
        scheduler.wait_for_task_terminal(&id).await.unwrap();
        assert!(!incomplete(workspace).unwrap());
        let completed = tasks.latest(&scheduler, workspace).unwrap().unwrap();
        assert_eq!(completed.status, crate::AnalysisStatusV1::Completed);
        assert!(completed.result_files.is_empty());
        scheduler.dismiss_task(&id).unwrap();
        assert!(tasks.latest(&scheduler, workspace).unwrap().is_none());
    }

    #[test]
    fn unrelated_marker_path_is_never_overwritten() {
        let root = tempfile::tempdir().unwrap();
        let workspace = root.path().to_str().unwrap();
        let path = root.path().join(MARKER);
        fs::write(&path, "other file").unwrap();
        assert!(PendingRun::acquire(workspace, &uuid::Uuid::new_v4().to_string(), false).is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), "other file");
    }
}
