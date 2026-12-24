//! Stateful ROI-crop runtime.
//!
//! Owns the request/workspace attach book and builds one scheduler step per
//! position. Planning I/O (migration, position scan, source scan) lives in
//! [`crate::NativeRuntime`]; this module keeps the pure attach, retry, and
//! projection semantics plus the step graph so they can be tested without a
//! transport.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard},
};

use lisca::{
    aligner,
    domain::{AlignerSource, CropOutputFormat, CropRoiRequest, WorkspaceScan},
};

use crate::{
    dto::{
        CropDispositionV1, CropProgressV1, CropRequestV1, CropSourceV1, CropStatusV1, TaskDetailV1,
        TaskStatusV1,
    },
    scheduler::{SchedulerError, StepFailure, StepSpec, TaskScheduler, TaskSpec},
};

/// Scheduler metadata for one crop position step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CropStepMetadata {
    pub step_id: String,
    pub position: u32,
    pub roi_pages: u32,
    pub skipped: bool,
}

/// The request/workspace index entry for one crop task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CropTaskRecord {
    pub request_id: String,
    pub workspace_path: String,
    pub task_id: String,
    pub steps: Vec<CropStepMetadata>,
}

/// Why a crop state operation failed.
#[derive(Debug)]
pub enum CropTaskStateError {
    Poisoned,
    RequestIdConflict,
    Scheduler(SchedulerError),
    NotFound { request_id: String, position: u32 },
}

/// Result of starting or attaching a crop.
#[derive(Debug)]
pub struct CropSubmission {
    pub record: CropTaskRecord,
    pub disposition: CropDispositionV1,
}

/// Crop request/workspace attach book.
#[derive(Clone)]
pub struct CropTasks {
    inner: Arc<Mutex<CropTaskBook>>,
}

struct CropTaskBook {
    records: HashMap<String, CropTaskRecord>,
    latest_by_workspace: HashMap<String, String>,
}

impl CropTasks {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(CropTaskBook {
                records: HashMap::new(),
                latest_by_workspace: HashMap::new(),
            })),
        }
    }

    fn lock(&self) -> Result<MutexGuard<'_, CropTaskBook>, CropTaskStateError> {
        self.inner.lock().map_err(|_| CropTaskStateError::Poisoned)
    }

    /// Scheduler task id for a request, while the crop index still holds it.
    pub(crate) fn task_id(&self, request_id: &str) -> Result<Option<String>, CropTaskStateError> {
        Ok(self
            .lock()?
            .records
            .get(request_id)
            .map(|record| record.task_id.clone()))
    }

    /// The record for a request, used by the actor-aware retry gate to resolve
    /// the owning workspace and task without taking a permit first.
    pub(crate) fn retry_target(
        &self,
        request_id: &str,
    ) -> Result<Option<CropTaskRecord>, CropTaskStateError> {
        Ok(self.lock()?.records.get(request_id).cloned())
    }

    /// The crop request id that owns `task_id`, so a retry permit uses the same
    /// request identity the terminal probe resolves.
    pub(crate) fn request_id_for_task(
        &self,
        task_id: &str,
    ) -> Result<Option<String>, CropTaskStateError> {
        Ok(self
            .lock()?
            .records
            .values()
            .find(|record| record.task_id == task_id)
            .map(|record| record.request_id.clone()))
    }

    /// Whether the request's task reached a terminal state.
    ///
    /// Missing tasks are reported as `None`; callers must not treat that as
    /// terminal because an admitted start may still be planning before its task
    /// exists.
    pub(crate) fn is_terminal(
        &self,
        scheduler: &TaskScheduler,
        request_id: &str,
    ) -> Result<Option<bool>, CropTaskStateError> {
        let Some(task_id) = self.task_id(request_id)? else {
            return Ok(None);
        };
        match scheduler.task(&task_id) {
            Ok(detail) => Ok(Some(detail.task.status.is_terminal())),
            Err(SchedulerError::NotFound { .. }) => Ok(None),
            Err(error) => Err(CropTaskStateError::Scheduler(error)),
        }
    }

    /// Start a crop, or attach to the request/workspace already in flight.
    ///
    /// Attach rules, in order:
    /// 1. A known request id for the same workspace attaches (even when its
    ///    task has finished).
    /// 2. A non-terminal task for the workspace attaches.
    /// 3. Otherwise `create` runs and a new task is registered.
    pub fn submit_or_attach<F>(
        &self,
        scheduler: &TaskScheduler,
        workspace_path: &str,
        request_id: &str,
        create: F,
    ) -> Result<CropSubmission, CropTaskStateError>
    where
        F: FnOnce() -> Result<(TaskDetailV1, Vec<CropStepMetadata>), SchedulerError>,
    {
        let workspace_path = crate::normalize_workspace_path(workspace_path);
        let mut book = self.lock()?;
        prune_evicted_tasks(&mut book, scheduler);

        if let Some(existing) = book.records.get(request_id) {
            if existing.workspace_path != workspace_path {
                return Err(CropTaskStateError::RequestIdConflict);
            }
            scheduler
                .task(&existing.task_id)
                .map_err(CropTaskStateError::Scheduler)?;
            return Ok(CropSubmission {
                record: existing.clone(),
                disposition: CropDispositionV1::Attached,
            });
        }

        if let Some(active) = book
            .latest_by_workspace
            .get(&workspace_path)
            .and_then(|latest| book.records.get(latest))
            .and_then(|record| {
                scheduler
                    .task(&record.task_id)
                    .ok()
                    .filter(|detail| !crop_task_terminal(detail.task.status))
                    .map(|_| record.clone())
            })
        {
            return Ok(CropSubmission {
                record: active,
                disposition: CropDispositionV1::Attached,
            });
        }

        let (detail, steps) = create().map_err(CropTaskStateError::Scheduler)?;
        let record = CropTaskRecord {
            request_id: request_id.to_string(),
            workspace_path: workspace_path.clone(),
            task_id: detail.task.task_id,
            steps,
        };
        book.latest_by_workspace
            .insert(workspace_path, request_id.to_string());
        book.records.insert(request_id.to_string(), record.clone());
        Ok(CropSubmission {
            record,
            disposition: CropDispositionV1::Started,
        })
    }

    /// Resolve the attach decision for `request_id` against `workspace_path`
    /// without running `create` or any planning I/O.
    ///
    /// Returns `Some` with [`CropDispositionV1::Attached`] when
    /// [`Self::submit_or_attach`] would attach, `None` when it would create.
    /// Used to recover an attachable request from a planning-I/O failure.
    pub fn peek_attach(
        &self,
        scheduler: &TaskScheduler,
        workspace_path: &str,
        request_id: &str,
    ) -> Result<Option<CropSubmission>, CropTaskStateError> {
        let workspace_path = crate::normalize_workspace_path(workspace_path);
        let mut book = self.lock()?;
        prune_evicted_tasks(&mut book, scheduler);

        if let Some(existing) = book.records.get(request_id) {
            if existing.workspace_path != workspace_path {
                return Err(CropTaskStateError::RequestIdConflict);
            }
            scheduler
                .task(&existing.task_id)
                .map_err(CropTaskStateError::Scheduler)?;
            return Ok(Some(CropSubmission {
                record: existing.clone(),
                disposition: CropDispositionV1::Attached,
            }));
        }

        if let Some(active) = book
            .latest_by_workspace
            .get(&workspace_path)
            .and_then(|latest| book.records.get(latest))
            .and_then(|record| {
                scheduler
                    .task(&record.task_id)
                    .ok()
                    .filter(|detail| !crop_task_terminal(detail.task.status))
                    .map(|_| record.clone())
            })
        {
            return Ok(Some(CropSubmission {
                record: active,
                disposition: CropDispositionV1::Attached,
            }));
        }

        Ok(None)
    }

    pub fn progress(
        &self,
        scheduler: &TaskScheduler,
        request_id: &str,
    ) -> Result<Option<CropProgressV1>, CropTaskStateError> {
        let record = {
            let mut book = self.lock()?;
            prune_evicted_tasks(&mut book, scheduler);
            book.records.get(request_id).cloned()
        };
        record
            .map(|record| {
                scheduler
                    .task(&record.task_id)
                    .map(|detail| project_crop_progress(&record, &detail))
                    .map_err(CropTaskStateError::Scheduler)
            })
            .transpose()
    }

    pub fn latest_progress(
        &self,
        scheduler: &TaskScheduler,
        workspace_path: &str,
    ) -> Result<Option<CropProgressV1>, CropTaskStateError> {
        let workspace_path = crate::normalize_workspace_path(workspace_path);
        let record = {
            let mut book = self.lock()?;
            prune_evicted_tasks(&mut book, scheduler);
            book.latest_by_workspace
                .get(&workspace_path)
                .and_then(|request_id| book.records.get(request_id))
                .cloned()
        };
        record
            .map(|record| {
                scheduler
                    .task(&record.task_id)
                    .map(|detail| project_crop_progress(&record, &detail))
                    .map_err(CropTaskStateError::Scheduler)
            })
            .transpose()
    }

    pub fn cancel(
        &self,
        scheduler: &TaskScheduler,
        request_id: &str,
    ) -> Result<Option<CropProgressV1>, CropTaskStateError> {
        let record = {
            let mut book = self.lock()?;
            prune_evicted_tasks(&mut book, scheduler);
            book.records.get(request_id).cloned()
        };
        record
            .map(|record| {
                scheduler
                    .cancel_task(&record.task_id)
                    .map(|detail| project_crop_progress(&record, &detail))
                    .map_err(CropTaskStateError::Scheduler)
            })
            .transpose()
    }

    /// Retry the failed step for one position. A successful sibling keeps its
    /// output and attempt history; only the failed position's step is reset.
    pub fn retry_position(
        &self,
        scheduler: &TaskScheduler,
        request_id: &str,
        position: u32,
    ) -> Result<Option<CropProgressV1>, CropTaskStateError> {
        let record = {
            let mut book = self.lock()?;
            prune_evicted_tasks(&mut book, scheduler);
            book.records.get(request_id).cloned()
        };
        let Some(record) = record else {
            return Ok(None);
        };
        let Some(step) = record.steps.iter().find(|step| step.position == position) else {
            return Err(CropTaskStateError::NotFound {
                request_id: request_id.to_string(),
                position,
            });
        };
        let detail = scheduler
            .retry_step(&step.step_id)
            .map_err(CropTaskStateError::Scheduler)?;
        Ok(Some(project_crop_progress(&record, &detail)))
    }
}

impl Default for CropTasks {
    fn default() -> Self {
        Self::new()
    }
}

fn crop_task_terminal(status: TaskStatusV1) -> bool {
    matches!(
        status,
        TaskStatusV1::Completed
            | TaskStatusV1::Failed
            | TaskStatusV1::PartiallyComplete
            | TaskStatusV1::Cancelled
            | TaskStatusV1::CancellationRequested
    )
}

fn prune_evicted_tasks(book: &mut CropTaskBook, scheduler: &TaskScheduler) {
    book.records.retain(|_, record| {
        !matches!(
            scheduler.task(&record.task_id),
            Err(SchedulerError::NotFound { .. })
        )
    });
    book.latest_by_workspace
        .retain(|_, request_id| book.records.contains_key(request_id));
}

fn project_crop_progress(record: &CropTaskRecord, detail: &TaskDetailV1) -> CropProgressV1 {
    let metadata = record
        .steps
        .iter()
        .map(|step| (step.step_id.as_str(), step))
        .collect::<HashMap<_, _>>();
    let completed_rois = detail
        .steps
        .iter()
        .filter(|step| step.status == crate::dto::StepStatusV1::Completed)
        .filter_map(|step| metadata.get(step.step_id.as_str()))
        .fold(0_u32, |total, step| total.saturating_add(step.roi_pages))
        .saturating_add(
            detail
                .steps
                .iter()
                .filter(|step| {
                    matches!(
                        step.status,
                        crate::dto::StepStatusV1::Running
                            | crate::dto::StepStatusV1::CancellationRequested
                    )
                })
                .filter_map(|step| step.work_progress.as_ref())
                .fold(0_u32, |total, progress| {
                    total.saturating_add(progress.completed)
                }),
        );
    let total_rois = record
        .steps
        .iter()
        .fold(0_u32, |total, step| total.saturating_add(step.roi_pages));
    let position = detail
        .steps
        .iter()
        .find(|step| {
            matches!(
                step.status,
                crate::dto::StepStatusV1::Running | crate::dto::StepStatusV1::CancellationRequested
            )
        })
        .and_then(|step| metadata.get(step.step_id.as_str()))
        .map(|step| step.position);
    let error = detail.steps.iter().find_map(|step| {
        (step.status == crate::dto::StepStatusV1::Failed)
            .then(|| {
                step.attempts
                    .last()
                    .and_then(|attempt| attempt.error.as_ref())
            })
            .flatten()
            .map(|error| format!("{}: {}", step.step_kind, error.message))
    });
    let status = match detail.task.status {
        TaskStatusV1::Queued => CropStatusV1::Queued,
        TaskStatusV1::Running | TaskStatusV1::CancellationRequested => CropStatusV1::Running,
        TaskStatusV1::Completed => CropStatusV1::Completed,
        TaskStatusV1::Cancelled => CropStatusV1::Cancelled,
        TaskStatusV1::Failed => CropStatusV1::Error,
        TaskStatusV1::PartiallyComplete if detail.task.progress.failed > 0 => CropStatusV1::Error,
        TaskStatusV1::PartiallyComplete => CropStatusV1::Cancelled,
    };
    let message = match status {
        CropStatusV1::Queued => "Queued crop".to_string(),
        CropStatusV1::Running if detail.task.status == TaskStatusV1::CancellationRequested => {
            "Crop cancellation requested".to_string()
        }
        CropStatusV1::Running => position
            .map(|pos| format!("Cropping Pos{pos}"))
            .unwrap_or_else(|| "Cropping positions".to_string()),
        CropStatusV1::Completed => "Crop completed".to_string(),
        CropStatusV1::Cancelled => "Crop cancelled".to_string(),
        CropStatusV1::Error if detail.task.progress.completed > 0 => format!(
            "{} of {} positions cropped. Retry failed positions from Tasks; successful ROI stacks are kept.",
            detail.task.progress.completed, detail.task.progress.total
        ),
        CropStatusV1::Error => "Crop finished with position errors".to_string(),
    };

    CropProgressV1 {
        request_id: record.request_id.clone(),
        status,
        position,
        completed_positions: detail.task.progress.completed,
        total_positions: detail.task.progress.total,
        completed_rois,
        total_rois,
        message: Some(message),
        error,
        skipped_positions: record
            .steps
            .iter()
            .filter(|step| step.skipped)
            .map(|step| step.position)
            .collect(),
    }
}

/// Build one scheduler step per selected position.
///
/// Each step inspects and crops exactly one position; `inspect_crop_position`
/// reports the ROI page count and whether the position is skipped so the
/// progress projection can count canonical ROIs without re-reading output.
pub fn build_crop_task(
    scheduler: &TaskScheduler,
    request: CropRequestV1,
    scan: Arc<WorkspaceScan>,
    positions: Vec<u32>,
) -> Result<(TaskDetailV1, Vec<CropStepMetadata>), SchedulerError> {
    let workspace_path = request.workspace_path.clone();
    let protocol_request = protocol_crop_request(&request);
    let request = Arc::new(protocol_request);
    let mut metadata = Vec::with_capacity(positions.len());
    let mut steps = Vec::with_capacity(positions.len());
    for pos in positions {
        let summary = aligner::inspect_crop_position(&workspace_path, &scan, pos).unwrap_or(
            aligner::CropPositionOutput {
                roi_pages: 0,
                skipped: false,
            },
        );
        let step_request = request.clone();
        let step_scan = scan.clone();
        let total_pages = summary.roi_pages;
        let step = StepSpec::new(format!("crop-roi/Pos{pos}"), 1, move |context| {
            let request = step_request.clone();
            let scan = step_scan.clone();
            async move {
                context.checkpoint()?;
                tokio::task::spawn_blocking(move || {
                    aligner::crop_roi_position_with_progress(
                        &request,
                        &scan,
                        pos,
                        || context.is_cancellation_requested(),
                        |completed| {
                            let _ = context.report_work_progress(
                                "roiframe",
                                completed,
                                total_pages,
                                Some("writing".to_string()),
                                Some(format!("Writing Pos{pos}")),
                            );
                        },
                    )
                    .map(|_| ())
                    .map_err(|error| match error {
                        aligner::CropPositionError::Cancelled => StepFailure::cancelled(),
                        aligner::CropPositionError::Failed(message) => {
                            StepFailure::new("crop_position_failed", message)
                        }
                    })
                })
                .await
                .map_err(|error| StepFailure::new("crop_worker_failed", error.to_string()))?
            }
        });
        metadata.push(CropStepMetadata {
            step_id: step.step_id().to_string(),
            position: pos,
            roi_pages: summary.roi_pages,
            skipped: summary.skipped,
        });
        steps.push(step);
    }
    scheduler
        .submit(TaskSpec::new("crop-roi", workspace_path, true, steps))
        .map(|detail| (detail, metadata))
}

fn protocol_crop_request(request: &CropRequestV1) -> CropRoiRequest {
    CropRoiRequest {
        output_format: request.output_format.map(|_| CropOutputFormat::Tiff),
        overwrite: request.overwrite,
        positions: request.positions.clone(),
        request_id: request.request_id.clone(),
        source: match &request.source {
            CropSourceV1::Folder {
                path,
                subfolder_template,
                filename_template,
            } => AlignerSource::Folder {
                path: path.clone(),
                subfolder_template: subfolder_template.clone(),
                filename_template: filename_template.clone(),
            },
            CropSourceV1::Nd2 { path } => AlignerSource::Nd2 { path: path.clone() },
            CropSourceV1::Czi { path } => AlignerSource::Czi { path: path.clone() },
        },
        workspace_path: request.workspace_path.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{dto::CropSourceV1, runtime::NativeRuntime, scheduler::SchedulerConfig};
    use image::{GrayImage, Luma};
    use lisca::domain::{AlignerSource, WorkspaceScan};
    use std::{
        fs,
        path::Path,
        sync::atomic::{AtomicBool, Ordering},
    };

    fn scheduler(capacity: u32) -> TaskScheduler {
        TaskScheduler::new(SchedulerConfig {
            capacity,
            history_cap: 10,
        })
        .expect("scheduler")
    }

    fn workspace_request(workspace: &Path, request_id: &str, positions: Vec<u32>) -> CropRequestV1 {
        CropRequestV1 {
            output_format: None,
            overwrite: true,
            positions,
            request_id: request_id.to_string(),
            source: CropSourceV1::Folder {
                path: workspace.join("source").to_string_lossy().into_owned(),
                subfolder_template: "Pos{p}".to_string(),
                filename_template: "img_{t}_{c}_{z}".to_string(),
            },
            workspace_path: workspace.to_string_lossy().into_owned(),
        }
    }

    fn task_status_terminal(status: TaskStatusV1) -> bool {
        matches!(
            status,
            TaskStatusV1::Completed
                | TaskStatusV1::Failed
                | TaskStatusV1::PartiallyComplete
                | TaskStatusV1::Cancelled
        )
    }

    #[tokio::test]
    async fn projection_uses_canonical_step_counts_and_position_errors() {
        let scheduler = scheduler(1);
        let success = StepSpec::new("crop-roi/Pos1", 1, |_| async { Ok(()) });
        let success_id = success.step_id().to_string();
        let failure = StepSpec::new("crop-roi/Pos2", 1, |_| async {
            Err(StepFailure::new("crop_failed", "bad box"))
        });
        let failure_id = failure.step_id().to_string();
        let detail = scheduler
            .submit(TaskSpec::new(
                "crop-roi",
                "/workspace",
                true,
                vec![success, failure],
            ))
            .expect("submit");
        let record = CropTaskRecord {
            request_id: "crop-1".to_string(),
            workspace_path: "/workspace".to_string(),
            task_id: detail.task.task_id.clone(),
            steps: vec![
                CropStepMetadata {
                    step_id: success_id,
                    position: 1,
                    roi_pages: 3,
                    skipped: false,
                },
                CropStepMetadata {
                    step_id: failure_id,
                    position: 2,
                    roi_pages: 4,
                    skipped: false,
                },
            ],
        };
        for _ in 0..100 {
            if task_status_terminal(scheduler.task(&record.task_id).unwrap().task.status) {
                break;
            }
            tokio::task::yield_now().await;
        }
        let progress = project_crop_progress(&record, &scheduler.task(&record.task_id).unwrap());
        assert_eq!(progress.status, CropStatusV1::Error);
        assert_eq!(progress.completed_positions, 1);
        assert_eq!(progress.total_positions, 2);
        assert_eq!(progress.completed_rois, 3);
        assert_eq!(progress.total_rois, 7);
        assert!(progress.error.unwrap().contains("Pos2"));
        assert!(progress
            .message
            .unwrap()
            .contains("1 of 2 positions cropped"));
    }

    #[tokio::test]
    async fn active_workspace_and_request_ids_attach_without_creating_another_task() {
        let scheduler = scheduler(1);
        let state = CropTasks::new();
        let first = state
            .submit_or_attach(&scheduler, "/workspace", "first", || {
                let step = StepSpec::new("crop-roi/Pos1", 1, |_| async {
                    std::future::pending::<Result<(), StepFailure>>().await
                });
                let step_id = step.step_id().to_string();
                scheduler
                    .submit(TaskSpec::new("crop-roi", "/workspace", true, vec![step]))
                    .map(|detail| {
                        (
                            detail,
                            vec![CropStepMetadata {
                                step_id,
                                position: 1,
                                roi_pages: 1,
                                skipped: false,
                            }],
                        )
                    })
            })
            .expect("first submission");
        let created_second = AtomicBool::new(false);
        let attached = state
            .submit_or_attach(&scheduler, "/workspace", "second", || {
                created_second.store(true, Ordering::SeqCst);
                unreachable!("active workspace must attach")
            })
            .expect("attach active workspace");

        assert_eq!(attached.disposition, CropDispositionV1::Attached);
        assert_eq!(attached.record.request_id, "first");
        assert_eq!(attached.record.task_id, first.record.task_id);
        assert!(!created_second.load(Ordering::SeqCst));
        assert!(matches!(
            state.submit_or_attach(&scheduler, "/other", "first", || unreachable!()),
            Err(CropTaskStateError::RequestIdConflict)
        ));
    }

    #[tokio::test]
    async fn cancellation_requested_task_is_not_attachable_starts_fresh_task() {
        let scheduler = scheduler(1);
        let state = CropTasks::new();
        let first = state
            .submit_or_attach(&scheduler, "/workspace", "first", || {
                let step = StepSpec::new("crop-roi/Pos1", 1, |ctx| async move {
                    loop {
                        if ctx.is_cancellation_requested() {
                            return Err(StepFailure::cancelled());
                        }
                        ctx.report_work_progress("frame", 0, 1, None, None).ok();
                        tokio::task::yield_now().await;
                    }
                });
                let step_id = step.step_id().to_string();
                scheduler
                    .submit(TaskSpec::new("crop-roi", "/workspace", true, vec![step]))
                    .map(|detail| {
                        (
                            detail,
                            vec![CropStepMetadata {
                                step_id,
                                position: 1,
                                roi_pages: 1,
                                skipped: false,
                            }],
                        )
                    })
            })
            .expect("first submission");

        for _ in 0..200 {
            if scheduler.task(&first.record.task_id).unwrap().task.status == TaskStatusV1::Running {
                break;
            }
            tokio::task::yield_now().await;
        }
        assert_eq!(
            scheduler.task(&first.record.task_id).unwrap().task.status,
            TaskStatusV1::Running,
        );

        scheduler
            .cancel_task(&first.record.task_id)
            .expect("cancel first");
        assert_eq!(
            scheduler.task(&first.record.task_id).unwrap().task.status,
            TaskStatusV1::CancellationRequested,
        );

        let created_second = AtomicBool::new(false);
        let second = state
            .submit_or_attach(&scheduler, "/workspace", "second", || {
                created_second.store(true, Ordering::SeqCst);
                let step = StepSpec::new("crop-roi/Pos2", 1, |_| async { Ok(()) });
                let step_id = step.step_id().to_string();
                scheduler
                    .submit(TaskSpec::new("crop-roi", "/workspace", true, vec![step]))
                    .map(|detail| {
                        (
                            detail,
                            vec![CropStepMetadata {
                                step_id,
                                position: 2,
                                roi_pages: 1,
                                skipped: false,
                            }],
                        )
                    })
            })
            .expect("second submission");

        assert_eq!(second.disposition, CropDispositionV1::Started);
        assert_eq!(second.record.request_id, "second");
        assert!(created_second.load(Ordering::SeqCst));

        let second_op_id = second.record.task_id.clone();
        for _ in 0..800 {
            if task_status_terminal(scheduler.task(&second_op_id).unwrap().task.status) {
                break;
            }
            tokio::task::yield_now().await;
        }

        let first_final = scheduler.task(&first.record.task_id).unwrap().task.status;
        let second_final = scheduler.task(&second_op_id).unwrap().task.status;
        let visible = state
            .progress(&scheduler, &second.record.request_id)
            .unwrap()
            .unwrap();

        assert_eq!(first_final, TaskStatusV1::Cancelled);
        assert_eq!(second_final, TaskStatusV1::Completed);
        assert_eq!(visible.status, CropStatusV1::Completed);
        assert_eq!(visible.request_id, "second");
        assert_eq!(visible.completed_positions, 1);
    }

    #[tokio::test]
    async fn attaching_to_running_task_still_attaches() {
        let scheduler = scheduler(1);
        let state = CropTasks::new();
        let first = state
            .submit_or_attach(&scheduler, "/workspace", "first", || {
                let step = StepSpec::new("crop-roi/Pos1", 1, |_| async {
                    std::future::pending::<Result<(), StepFailure>>().await
                });
                let step_id = step.step_id().to_string();
                scheduler
                    .submit(TaskSpec::new("crop-roi", "/workspace", true, vec![step]))
                    .map(|detail| {
                        (
                            detail,
                            vec![CropStepMetadata {
                                step_id,
                                position: 1,
                                roi_pages: 1,
                                skipped: false,
                            }],
                        )
                    })
            })
            .expect("first submission");

        for _ in 0..200 {
            if scheduler.task(&first.record.task_id).unwrap().task.status == TaskStatusV1::Running {
                break;
            }
            tokio::task::yield_now().await;
        }
        assert_eq!(
            scheduler.task(&first.record.task_id).unwrap().task.status,
            TaskStatusV1::Running,
        );

        let created_second = AtomicBool::new(false);
        let attached = state
            .submit_or_attach(&scheduler, "/workspace", "second", || {
                created_second.store(true, Ordering::SeqCst);
                unreachable!("running workspace must attach")
            })
            .expect("attach running workspace");

        assert_eq!(attached.disposition, CropDispositionV1::Attached);
        assert_eq!(attached.record.request_id, "first");
        assert_eq!(attached.record.task_id, first.record.task_id);
        assert!(!created_second.load(Ordering::SeqCst));
    }

    fn seed_non_terminal_crop(
        state: &CropTasks,
        scheduler: &TaskScheduler,
        workspace_path: &str,
        request_id: &str,
    ) -> CropTaskRecord {
        state
            .submit_or_attach(scheduler, workspace_path, request_id, || {
                let step = StepSpec::new("crop-roi/Pos1", 1, |_| async {
                    std::future::pending::<Result<(), StepFailure>>().await
                });
                let step_id = step.step_id().to_string();
                scheduler
                    .submit(TaskSpec::new("crop-roi", workspace_path, true, vec![step]))
                    .map(|detail| {
                        (
                            detail,
                            vec![CropStepMetadata {
                                step_id,
                                position: 1,
                                roi_pages: 1,
                                skipped: false,
                            }],
                        )
                    })
            })
            .expect("seed non-terminal crop")
            .record
    }

    #[tokio::test]
    async fn peek_attach_attaches_when_request_id_matches_an_existing_record() {
        let scheduler = scheduler(1);
        let state = CropTasks::new();
        let seeded = seed_non_terminal_crop(&state, &scheduler, "/workspace", "first");

        let attach = state
            .peek_attach(&scheduler, "/workspace", "first")
            .expect("peek resolves")
            .expect("known request id attaches");
        assert_eq!(attach.disposition, CropDispositionV1::Attached);
        assert_eq!(attach.record.request_id, "first");
        assert_eq!(attach.record.task_id, seeded.task_id);
    }

    #[tokio::test]
    async fn peek_attach_attaches_when_active_non_terminal_task_exists_for_workspace() {
        let scheduler = scheduler(1);
        let state = CropTasks::new();
        let seeded = seed_non_terminal_crop(&state, &scheduler, "/workspace", "first");

        let attach = state
            .peek_attach(&scheduler, "/workspace", "second")
            .expect("peek resolves")
            .expect("active non-terminal task attaches");
        assert_eq!(attach.disposition, CropDispositionV1::Attached);
        assert_eq!(attach.record.request_id, "first");
        assert_eq!(attach.record.task_id, seeded.task_id);
    }

    #[tokio::test]
    async fn peek_attach_returns_none_when_no_task_exists_for_workspace() {
        let scheduler = scheduler(1);
        let state = CropTasks::new();
        let attach = state
            .peek_attach(&scheduler, "/workspace", "first")
            .expect("peek resolves");
        assert!(
            attach.is_none(),
            "no prior record must fall through to create"
        );
    }

    #[tokio::test]
    async fn peek_attach_returns_none_when_latest_task_is_terminal() {
        let scheduler = scheduler(1);
        let state = CropTasks::new();
        let seeded = state
            .submit_or_attach(&scheduler, "/workspace", "first", || {
                let step = StepSpec::new("crop-roi/Pos1", 1, |_| async {
                    Err(StepFailure::new("crop_failed", "boom"))
                });
                let step_id = step.step_id().to_string();
                scheduler
                    .submit(TaskSpec::new("crop-roi", "/workspace", true, vec![step]))
                    .map(|detail| {
                        (
                            detail,
                            vec![CropStepMetadata {
                                step_id,
                                position: 1,
                                roi_pages: 1,
                                skipped: false,
                            }],
                        )
                    })
            })
            .expect("seed terminal-bound crop");
        for _ in 0..1_000 {
            if crop_task_terminal(scheduler.task(&seeded.record.task_id).unwrap().task.status) {
                break;
            }
            tokio::task::yield_now().await;
        }
        assert!(
            crop_task_terminal(scheduler.task(&seeded.record.task_id).unwrap().task.status),
            "seeded crop must be terminal"
        );

        let attach = state
            .peek_attach(&scheduler, "/workspace", "second")
            .expect("peek resolves");
        assert!(
            attach.is_none(),
            "terminal latest op must not attach a fresh request"
        );

        let known = state
            .peek_attach(&scheduler, "/workspace", "first")
            .expect("peek resolves")
            .expect("known request id attaches regardless of status");
        assert_eq!(known.disposition, CropDispositionV1::Attached);
        assert_eq!(known.record.request_id, "first");
    }

    #[tokio::test]
    async fn peek_attach_reports_request_id_conflict_for_mismatched_workspace() {
        let scheduler = scheduler(1);
        let state = CropTasks::new();
        let _ = seed_non_terminal_crop(&state, &scheduler, "/workspace-a", "dup");

        let error = state
            .peek_attach(&scheduler, "/workspace-b", "dup")
            .expect_err("request id conflict");
        assert!(matches!(error, CropTaskStateError::RequestIdConflict));
    }

    #[tokio::test]
    async fn one_hundred_positions_create_exactly_one_hundred_bounded_steps() {
        let workspace = tempfile::tempdir().expect("workspace");
        let scheduler = scheduler(1);
        let positions = (1..=100).collect::<Vec<_>>();
        let request = workspace_request(workspace.path(), "crop-100", positions.clone());
        let scan = Arc::new(WorkspaceScan {
            positions: positions.clone(),
            channels: vec![0],
            times: vec![0],
            z_slices: vec![0],
            position_labels: Vec::new(),
            channel_labels: Vec::new(),
            time_labels: Vec::new(),
            z_slice_labels: Vec::new(),
        });

        let (detail, metadata) =
            build_crop_task(&scheduler, request, scan, positions).expect("crop task");

        assert_eq!(detail.task.progress.total, 100);
        assert_eq!(detail.steps.len(), 100);
        assert_eq!(metadata.len(), 100);
        for (index, step) in detail.steps.iter().enumerate() {
            assert_eq!(step.step_kind, format!("crop-roi/Pos{}", index + 1));
        }
    }

    #[tokio::test]
    async fn failed_position_retry_preserves_completed_sibling_and_attempt_history() {
        let root = tempfile::tempdir().expect("root");
        let workspace = root.path().join("workspace");
        let source = root.path().join("source");
        fs::create_dir_all(workspace.join("bbox")).expect("bbox dir");
        for pos in [1_u32, 2] {
            let source_pos = source.join(format!("Pos{pos}"));
            fs::create_dir_all(&source_pos).expect("source position");
            GrayImage::from_pixel(4, 4, Luma([pos as u8]))
                .save(source_pos.join("img_0_0_0.png"))
                .expect("frame");
        }
        fs::write(workspace.join("bbox/Pos1.csv"), "roi,x,y,w,h\n1,0,0,2,2\n").expect("valid bbox");
        fs::write(workspace.join("bbox/Pos2.csv"), "roi,x,y,w,h\n1,3,3,4,4\n")
            .expect("invalid bbox");
        let request = CropRequestV1 {
            output_format: None,
            overwrite: true,
            positions: vec![1, 2],
            request_id: "crop-retry".to_string(),
            source: CropSourceV1::Folder {
                path: source.to_string_lossy().into_owned(),
                subfolder_template: "Pos{p}".to_string(),
                filename_template: "img_{t}_{c}_{z}".to_string(),
            },
            workspace_path: workspace.to_string_lossy().into_owned(),
        };
        let scan = Arc::new(
            aligner::scan_source(AlignerSource::Folder {
                path: source.to_string_lossy().into_owned(),
                subfolder_template: "Pos{p}".to_string(),
                filename_template: "img_{t}_{c}_{z}".to_string(),
            })
            .expect("scan"),
        );
        let scheduler = scheduler(2);
        let crop_state = CropTasks::new();
        let workspace_path = workspace.to_string_lossy().into_owned();
        let submitted = crop_state
            .submit_or_attach(&scheduler, &workspace_path, "crop-retry", || {
                build_crop_task(&scheduler, request, scan, vec![1, 2])
            })
            .expect("submit");
        let metadata = submitted.record.steps.clone();
        wait_terminal(&scheduler, &submitted.record.task_id).await;
        let first = scheduler
            .task(&submitted.record.task_id)
            .expect("first outcome");
        assert_eq!(first.task.status, TaskStatusV1::PartiallyComplete);
        assert_eq!(first.task.progress.completed, 1);
        assert_eq!(first.task.progress.failed, 1);
        let first_progress = crop_state
            .progress(&scheduler, "crop-retry")
            .expect("progress projection")
            .expect("crop progress");
        assert_eq!(first_progress.status, CropStatusV1::Error);
        assert_eq!(first_progress.completed_positions, 1);
        assert_eq!(first_progress.total_positions, 2);
        let sibling_index = fs::read(workspace.join("roi/Pos1/index.json")).expect("sibling index");
        assert!(!workspace.join("roi/Pos2").exists());

        fs::write(workspace.join("bbox/Pos2.csv"), "roi,x,y,w,h\n1,0,0,2,2\n").expect("fixed bbox");
        crop_state
            .retry_position(&scheduler, "crop-retry", 2)
            .expect("retry failed position");
        wait_terminal(&scheduler, &submitted.record.task_id).await;

        let retried = scheduler
            .task(&submitted.record.task_id)
            .expect("retry outcome");
        assert_eq!(retried.task.status, TaskStatusV1::Completed);
        let completed_progress = crop_state
            .progress(&scheduler, "crop-retry")
            .expect("completed projection")
            .expect("crop progress");
        assert_eq!(completed_progress.status, CropStatusV1::Completed);
        assert_eq!(completed_progress.completed_positions, 2);
        let pos1 = metadata.iter().find(|step| step.position == 1).unwrap();
        assert_eq!(scheduler.step(&pos1.step_id).unwrap().attempts.len(), 1);
        assert_eq!(
            scheduler
                .step(
                    &metadata
                        .iter()
                        .find(|step| step.position == 2)
                        .unwrap()
                        .step_id
                )
                .unwrap()
                .attempts
                .len(),
            2
        );
        assert_eq!(
            fs::read(workspace.join("roi/Pos1/index.json")).expect("sibling remains"),
            sibling_index
        );
        assert!(Path::new(&workspace).join("roi/Pos2/index.json").is_file());
    }

    async fn wait_terminal(scheduler: &TaskScheduler, task_id: &str) {
        tokio::time::timeout(
            std::time::Duration::from_secs(5),
            scheduler.wait_for_task_terminal(task_id),
        )
        .await
        .expect("crop task did not become terminal")
        .expect("task");
    }

    fn runtime() -> NativeRuntime {
        NativeRuntime::with_handle(
            SchedulerConfig {
                capacity: 1,
                history_cap: 10,
            },
            tokio::runtime::Handle::current(),
        )
        .expect("runtime")
    }

    fn seed_runtime_crop(runtime: &NativeRuntime, workspace_path: &str, request_id: &str) {
        runtime
            .crop()
            .submit_or_attach(runtime.scheduler(), workspace_path, request_id, || {
                let step = StepSpec::new("crop-roi/Pos1", 1, |_| async {
                    std::future::pending::<Result<(), StepFailure>>().await
                });
                let step_id = step.step_id().to_string();
                runtime
                    .scheduler()
                    .submit(TaskSpec::new("crop-roi", workspace_path, true, vec![step]))
                    .map(|detail| {
                        (
                            detail,
                            vec![CropStepMetadata {
                                step_id,
                                position: 1,
                                roi_pages: 1,
                                skipped: false,
                            }],
                        )
                    })
            })
            .expect("seed runtime crop");
    }

    #[tokio::test]
    async fn start_crop_preflights_saved_masks_before_scheduling_any_position() {
        let root = tempfile::tempdir().unwrap();
        let workspace = root.path();
        let runtime = runtime();
        let request = workspace_request(workspace, "protected", vec![1, 2]);
        fs::create_dir(workspace.join("bbox")).unwrap();
        for pos in [1, 2] {
            let source = workspace.join(format!("source/Pos{pos}"));
            fs::create_dir_all(&source).unwrap();
            GrayImage::from_pixel(4, 4, Luma([1]))
                .save(source.join("img_0_0_0.png"))
                .unwrap();
            fs::write(
                workspace.join(format!("bbox/Pos{pos}.csv")),
                "roi,x,y,w,h\n1,0,0,2,2\n",
            )
            .unwrap();
        }
        fs::create_dir_all(workspace.join("mask/Pos2")).unwrap();
        fs::write(workspace.join("mask/Pos2/Roi1.tif"), "saved mask").unwrap();
        let error = runtime
            .start_crop(request.clone())
            .await
            .expect_err("orphaned mask");
        assert!(error.message().contains("mask/Pos2"));
        assert!(runtime
            .crop()
            .peek_attach(runtime.scheduler(), &request.workspace_path, "protected")
            .unwrap()
            .is_none());
        assert!(!workspace.join("roi/Pos1").exists());
    }

    #[tokio::test]
    async fn start_crop_attaches_when_source_scan_fails_under_non_terminal_crop() {
        let workspace = tempfile::tempdir().expect("workspace tempdir");
        let workspace_path = workspace.path().to_string_lossy().into_owned();
        let runtime = runtime();
        seed_runtime_crop(&runtime, &workspace_path, "crop-1");

        let request = CropRequestV1 {
            output_format: None,
            overwrite: true,
            positions: vec![1],
            request_id: "crop-2".to_string(),
            source: CropSourceV1::Folder {
                path: "/definitely/does/not/exist/source".to_string(),
                subfolder_template: "Pos{p}".to_string(),
                filename_template: "img_{t}_{c}_{z}".to_string(),
            },
            workspace_path: workspace_path.clone(),
        };
        let response = runtime
            .start_crop(request)
            .await
            .expect("attach-path request must succeed when an active crop exists");
        assert_eq!(response.disposition, CropDispositionV1::Attached);
        assert_eq!(response.request_id, "crop-1");
    }

    #[tokio::test]
    async fn start_crop_propagates_scan_error_when_no_active_crop() {
        let workspace = tempfile::tempdir().expect("workspace tempdir");
        let workspace_path = workspace.path().to_string_lossy().into_owned();
        let runtime = runtime();

        let request = CropRequestV1 {
            output_format: None,
            overwrite: true,
            positions: vec![1],
            request_id: "crop-solo".to_string(),
            source: CropSourceV1::Folder {
                path: "/definitely/does/not/exist/source".to_string(),
                subfolder_template: "Pos{p}".to_string(),
                filename_template: "img_{t}_{c}_{z}".to_string(),
            },
            workspace_path: workspace_path.clone(),
        };
        let error = runtime
            .start_crop(request)
            .await
            .expect_err("scan_source error must propagate when no crop to attach to");
        assert!(
            !error.message().is_empty(),
            "scan_source error message must be preserved"
        );
        let attach = runtime
            .crop()
            .peek_attach(runtime.scheduler(), &workspace_path, "crop-solo")
            .expect("peek resolves");
        assert!(attach.is_none(), "no record must have been created");
    }

    #[tokio::test]
    async fn start_crop_attaches_when_workspace_migration_fails_under_non_terminal_crop() {
        let workspace = tempfile::tempdir().expect("workspace tempdir");
        let workspace_path = workspace.path().to_string_lossy().into_owned();
        fs::create_dir_all(workspace.path().join("bbox")).expect("bbox dir");
        fs::write(
            workspace.path().join("bbox").join("Pos1.csv"),
            "crop,roi,x,y,w,h\n0,0,1,2,3,4\n",
        )
        .expect("malformed bbox");

        let runtime = runtime();
        seed_runtime_crop(&runtime, &workspace_path, "crop-1");

        let request = CropRequestV1 {
            output_format: None,
            overwrite: true,
            positions: vec![1],
            request_id: "crop-2".to_string(),
            source: CropSourceV1::Folder {
                path: workspace
                    .path()
                    .join("source")
                    .to_string_lossy()
                    .into_owned(),
                subfolder_template: "Pos{p}".to_string(),
                filename_template: "img_{t}_{c}_{z}".to_string(),
            },
            workspace_path: workspace_path.clone(),
        };
        assert!(lisca::migrations::migrate_workspace(workspace.path()).is_err());
        let response = runtime
            .start_crop(request)
            .await
            .expect("attach-path request must succeed when migration errors under an active crop");
        assert_eq!(response.disposition, CropDispositionV1::Attached);
        assert_eq!(response.request_id, "crop-1");
    }
}
