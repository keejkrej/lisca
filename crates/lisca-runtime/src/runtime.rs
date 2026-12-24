//! The long-lived LiSCA runtime host and its public interface.
//!
//! One [`NativeRuntime`] owns the task scheduler, crop index, analysis index,
//! and inference configuration for a process host. A native worker (NAPI) or a
//! Rune shell constructs one host, then calls the operations below. Pipeline
//! starts return as soon as the initial planning/submission completes; the DAG
//! runs on the host's single long-lived Tokio runtime, never on the caller's
//! libuv thread.

use std::{collections::HashSet, future::Future, path::PathBuf, sync::Arc};

use lisca::aligner;
use tokio::runtime::{Handle, Runtime};

use crate::{
    analysis::{self, AnalysisTasks},
    control::{
        Actor, ControlError, ControlPermit, OperationKind, RegistrationOutcome, TerminalState,
        WorkspaceControl,
    },
    crop::{self, CropSubmission, CropTaskStateError, CropTasks},
    dto::{
        AnalysisFileV1, AnalysisProgressV1, AnalysisStartRequestV1, BuildReferencesRequestV1,
        ClassificationV1, ClassifyRequestV1, CropProgressV1, CropRequestV1, CropStartResultV1,
        InferenceConfigV1, InferenceHealthV1, ReferenceSetV1, ReferenceSetsQueryV1, StepDetailV1,
        TaskDetailV1, TaskSummaryV1,
    },
    error::{RetryError, RuntimeError},
    inference::InferenceFacade,
    scheduler::{SchedulerConfig, TaskScheduler},
};

/// The operations a native worker or Rune shell can perform on one host.
///
/// `start_*` methods are `async`: await them from Rune or a native async task.
/// `*_blocking` variants exist for hosts constructed with
/// [`NativeRuntime::host`] and must be called outside an async context.
#[derive(Clone)]
pub struct NativeRuntime {
    inner: Arc<RuntimeInner>,
}

struct RuntimeInner {
    scheduler: TaskScheduler,
    crop: CropTasks,
    analysis: AnalysisTasks,
    inference: InferenceFacade,
    control: Arc<WorkspaceControl>,
    handle: Handle,
    /// The dedicated runtime this host owns, when it was not given one.
    owned: Option<Arc<Runtime>>,
}

impl NativeRuntime {
    /// Build a host that owns one dedicated multi-thread Tokio runtime.
    ///
    /// Use this from a native shell that has no Tokio runtime of its own. The
    /// host must be dropped outside async context (the same rule Tokio puts on
    /// any `Runtime`).
    pub fn host(config: SchedulerConfig) -> Result<Self, RuntimeError> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .thread_name("lisca-runtime")
            .build()
            .map_err(|error| RuntimeError::Unavailable(format!("runtime build failed: {error}")))?;
        let handle = runtime.handle().clone();
        Self::build(config, handle, Some(Arc::new(runtime)))
    }

    /// Build a host that dispatches on an existing Tokio runtime.
    ///
    /// The handle must belong to a runtime that outlives this host. The native
    /// host uses this with the process runtime.
    pub fn with_handle(config: SchedulerConfig, handle: Handle) -> Result<Self, RuntimeError> {
        Self::build(config, handle, None)
    }

    /// Build a host on the caller's current Tokio runtime.
    pub fn current_handle(config: SchedulerConfig) -> Result<Self, RuntimeError> {
        let handle = Handle::try_current()
            .map_err(|_| RuntimeError::Unavailable("a Tokio runtime is required".to_string()))?;
        Self::with_handle(config, handle)
    }

    fn build(
        config: SchedulerConfig,
        handle: Handle,
        owned: Option<Arc<Runtime>>,
    ) -> Result<Self, RuntimeError> {
        let scheduler = TaskScheduler::with_handle(config, handle.clone())
            .map_err(RuntimeError::from_scheduler)?;
        let crop = CropTasks::new();
        let analysis = AnalysisTasks::new();
        let control = Arc::new(WorkspaceControl::new());
        {
            // Admission and status reconciliation: a permit for a crop or
            // analysis whose task is already terminal is released before the
            // caller is told the workspace is busy. The scheduler publishes
            // terminal after the final step handler returns, so this cannot
            // release before real writes finish.
            let probe_scheduler = scheduler.clone();
            let probe_crop = crop.clone();
            let probe_analysis = analysis.clone();
            control.set_terminal_probe(Arc::new(move |active| {
                // A registered task id is authoritative. Request-id probing is
                // only a fallback for a start that registered before task ids
                // were recorded.
                if let Some(task_id) = &active.task_id {
                    return match probe_scheduler.task(task_id) {
                        Ok(detail) if detail.task.status.is_terminal() => TerminalState::Terminal,
                        Ok(_) => TerminalState::Pending,
                        Err(_) => TerminalState::Unknown,
                    };
                }
                match active.kind {
                    OperationKind::Crop => {
                        match probe_crop.is_terminal(&probe_scheduler, &active.request_id) {
                            Ok(Some(true)) => TerminalState::Terminal,
                            Ok(Some(false)) => TerminalState::Pending,
                            _ => TerminalState::Unknown,
                        }
                    }
                    OperationKind::Analysis => {
                        match probe_analysis.is_terminal(&probe_scheduler, &active.request_id) {
                            Ok(Some(true)) => TerminalState::Terminal,
                            Ok(Some(false)) => TerminalState::Pending,
                            _ => TerminalState::Unknown,
                        }
                    }
                    OperationKind::Mutation => TerminalState::Unknown,
                }
            }));
        }
        Ok(Self {
            inner: Arc::new(RuntimeInner {
                scheduler,
                crop,
                analysis,
                inference: InferenceFacade::new(),
                control,
                handle,
                owned,
            }),
        })
    }

    /// Low-level scheduler access for tests and native wiring.
    pub fn scheduler(&self) -> &TaskScheduler {
        &self.inner.scheduler
    }

    /// The one workspace-control register this host shares with Rune and MCP.
    pub fn control(&self) -> &Arc<WorkspaceControl> {
        &self.inner.control
    }

    /// Acquire the one mutation permit for a workspace.
    pub fn begin_control(
        &self,
        actor: Actor,
        agent_name: Option<&str>,
        workspace: &str,
        label: impl Into<String>,
        kind: OperationKind,
        request_id: Option<String>,
    ) -> Result<ControlPermit, ControlError> {
        self.inner.control.begin(
            workspace,
            actor,
            agent_name.map(str::to_string),
            label,
            kind,
            request_id,
        )
    }

    /// Acquire the permit for a long-running start that is about to plan.
    pub fn begin_start_control(
        &self,
        actor: Actor,
        agent_name: Option<&str>,
        workspace: &str,
        label: impl Into<String>,
        kind: OperationKind,
        request_id: Option<String>,
    ) -> Result<ControlPermit, ControlError> {
        self.inner.control.begin_start(
            workspace,
            actor,
            agent_name.map(str::to_string),
            label,
            kind,
            request_id,
        )
    }

    /// Release a permit when its mutation finishes.
    pub fn finish_control(&self, permit: ControlPermit) {
        self.inner.control.finish(&permit);
    }

    /// Low-level crop index access, for crate tests.
    #[cfg(test)]
    pub(crate) fn crop(&self) -> &CropTasks {
        &self.inner.crop
    }

    // -- Tasks --------------------------------------------------------------

    pub fn list_tasks(&self) -> Result<Vec<TaskSummaryV1>, RuntimeError> {
        self.inner
            .scheduler
            .list_tasks()
            .map_err(RuntimeError::from_scheduler)
    }

    pub fn task(&self, task_id: &str) -> Result<TaskDetailV1, RuntimeError> {
        self.inner
            .scheduler
            .task(task_id)
            .map_err(RuntimeError::from_scheduler)
    }

    pub fn step(&self, step_id: &str) -> Result<StepDetailV1, RuntimeError> {
        self.inner
            .scheduler
            .step(step_id)
            .map_err(RuntimeError::from_scheduler)
    }

    pub fn cancel_task(&self, task_id: &str) -> Result<TaskDetailV1, RuntimeError> {
        self.inner
            .scheduler
            .cancel_task(task_id)
            .map_err(RuntimeError::from_scheduler)
    }

    pub fn dismiss_task(&self, task_id: &str) -> Result<TaskDetailV1, RuntimeError> {
        self.inner
            .scheduler
            .dismiss_task(task_id)
            .map_err(RuntimeError::from_scheduler)
    }

    pub fn cancel_step(&self, step_id: &str) -> Result<TaskDetailV1, RuntimeError> {
        self.inner
            .scheduler
            .cancel_step(step_id)
            .map_err(RuntimeError::from_scheduler)
    }

    /// Retry one failed step as the human owner.
    ///
    /// A terminal task releases its workspace, so the retry reacquires the
    /// permit before reactivating the DAG and holds it until terminal. A task
    /// that is still running already owns the workspace; its existing permit
    /// covers the retry and no second permit is taken.
    pub fn retry_step(&self, step_id: &str) -> Result<TaskDetailV1, RuntimeError> {
        self.retry_step_as(Actor::Human, None, step_id)
            .map_err(retry_runtime_error)
    }

    /// Actor-aware retry used by the control host and Rune.
    pub fn retry_step_as(
        &self,
        actor: Actor,
        agent_name: Option<&str>,
        step_id: &str,
    ) -> Result<TaskDetailV1, RetryError> {
        let Some(target) = self.step_retry_target(step_id)? else {
            return Err(RetryError::Runtime(RuntimeError::from_scheduler(
                crate::scheduler::SchedulerError::NotFound {
                    entity: "step",
                    id: step_id.to_string(),
                },
            )));
        };
        if !target.retryable {
            // Reject an invalid retry before acquiring a generation: a
            // non-terminal task must keep whatever permit already owns it.
            return Err(RetryError::Runtime(self.retry_transition_error(step_id)));
        }
        // Always take a fresh generation, whether the task is terminal now or
        // crosses terminal before the scheduler reactivates it. A stale watcher
        // from the previous attempt cannot release this generation.
        let permit = self
            .inner
            .control
            .begin_retry(
                &target.workspace_path,
                actor,
                agent_name.map(str::to_string),
                target.label,
                target.kind,
                target.permit_request_id.clone(),
                &target.task_id,
            )
            .map_err(RetryError::Control)?;
        let retried = match (target.kind, target.permit_request_id) {
            (OperationKind::Analysis, Some(request_id)) => {
                self.inner
                    .analysis
                    .retry(&self.inner.scheduler, &request_id, step_id)
            }
            _ => self
                .inner
                .scheduler
                .retry_step(step_id)
                .map_err(RuntimeError::from_scheduler),
        };
        match retried {
            Ok(detail) => {
                self.hold_retry_control(permit, &target.task_id);
                Ok(detail)
            }
            Err(error) => {
                // A rejected retry of a still-live task must keep the new
                // generation until the live work settles; a terminal task can
                // release immediately.
                if self.task_is_live(&target.task_id) {
                    self.hold_retry_control(permit, &target.task_id);
                } else {
                    self.finish_control(permit);
                }
                Err(RetryError::Runtime(error))
            }
        }
    }

    /// Await a task's terminal state without occupying a libuv thread.
    pub async fn wait_for_task(&self, task_id: &str) -> Result<TaskDetailV1, RuntimeError> {
        self.inner
            .scheduler
            .wait_for_task_terminal(task_id)
            .await
            .map_err(RuntimeError::from_scheduler)
    }

    // -- Crop ---------------------------------------------------------------

    /// Start a crop as the human owner. See [`Self::start_crop_as`].
    pub async fn start_crop(
        &self,
        request: CropRequestV1,
    ) -> Result<CropStartResultV1, RuntimeError> {
        self.start_crop_as(Actor::Human, None, request).await
    }

    /// Start a crop under the workspace control register.
    ///
    /// The permit is held until the crop reaches a terminal state so a second
    /// mutation on the same workspace is rejected while the first runs.
    pub async fn start_crop_as(
        &self,
        actor: Actor,
        agent_name: Option<&str>,
        request: CropRequestV1,
    ) -> Result<CropStartResultV1, RuntimeError> {
        if request.request_id.trim().is_empty() {
            return Err(RuntimeError::invalid_input("crop request id is required"));
        }
        if request.workspace_path.trim().is_empty() {
            return Err(RuntimeError::invalid_input(
                "crop workspace path is required",
            ));
        }
        let workspace_path = request.workspace_path.clone();
        let request_id = request.request_id.clone();
        let label = crop_label(&request);
        let permit = self.begin_start_control(
            actor,
            agent_name,
            &workspace_path,
            label,
            OperationKind::Crop,
            Some(request_id.clone()),
        )?;
        match self.start_crop_inner(request).await {
            Ok(result) => {
                self.watch_crop(permit, &result.request_id);
                Ok(result)
            }
            Err(error) => {
                self.finish_control(permit);
                Err(error)
            }
        }
    }

    async fn start_crop_inner(
        &self,
        request: CropRequestV1,
    ) -> Result<CropStartResultV1, RuntimeError> {
        if request.request_id.trim().is_empty() {
            return Err(RuntimeError::invalid_input("crop request id is required"));
        }
        if request.workspace_path.trim().is_empty() {
            return Err(RuntimeError::invalid_input(
                "crop workspace path is required",
            ));
        }
        let request_id = request.request_id.clone();
        let workspace_path = request.workspace_path.clone();
        self.ensure_planning_allowed(&workspace_path, &request_id)?;

        let migrate_path = workspace_path.clone();
        let migration = self
            .run_blocking("workspace migration", move || {
                lisca::migrations::migrate_workspace(std::path::Path::new(&migrate_path))
                    .map(|_| ())
            })
            .await;
        // A takeover/stop/handback during the await must abort before any
        // further planning or submission.
        self.ensure_planning_allowed(&workspace_path, &request_id)?;
        if let Err(error) = migration {
            return self.attach_or_propagate(&workspace_path, &request_id, error);
        }

        let positions = if request.positions.is_empty() {
            let scan_path = workspace_path.clone();
            let scanned = self
                .run_blocking("crop position scan", move || {
                    aligner::list_saved_bbox_positions(&scan_path)
                })
                .await;
            self.ensure_planning_allowed(&workspace_path, &request_id)?;
            match scanned {
                Ok(positions) => positions,
                Err(error) => {
                    return self.attach_or_propagate(&workspace_path, &request_id, error);
                }
            }
        } else {
            request.positions.clone()
        };
        if positions.is_empty() {
            return Err(RuntimeError::invalid_input(
                "no positions selected for crop",
            ));
        }
        let mut unique_positions = HashSet::with_capacity(positions.len());
        if let Some(duplicate) = positions
            .iter()
            .find(|position| !unique_positions.insert(**position))
        {
            return Err(RuntimeError::invalid_input(format!(
                "duplicate crop position Pos{duplicate}"
            )));
        }

        self.ensure_planning_allowed(&workspace_path, &request_id)?;
        let source = request.source.clone();
        let crop_workspace = workspace_path.clone();
        let crop_positions = positions.clone();
        let scanned = self
            .run_blocking("crop planning", move || {
                let scan = aligner::scan_source(crop_source_to_protocol(source))?;
                aligner::preflight_crop_replacements(&crop_workspace, &scan, &crop_positions)?;
                Ok(scan)
            })
            .await;
        self.ensure_planning_allowed(&workspace_path, &request_id)?;
        let scan = match scanned {
            Ok(scan) => Arc::new(scan),
            Err(error) => {
                return self.attach_or_propagate(&workspace_path, &request_id, error);
            }
        };

        self.ensure_planning_allowed(&workspace_path, &request_id)?;
        let submission = self
            .inner
            .crop
            .submit_or_attach(&self.inner.scheduler, &workspace_path, &request_id, || {
                crop::build_crop_task(&self.inner.scheduler, request, scan, positions)
            })
            .map_err(crop_error)?;
        self.finalize_crop(submission)
    }

    /// Blocking variant for a host created with [`Self::host`].
    pub fn start_crop_blocking(
        &self,
        request: CropRequestV1,
    ) -> Result<CropStartResultV1, RuntimeError> {
        self.block_on_owned(Self::start_crop(self, request))
    }

    /// Blocking actor-aware variant for a host created with [`Self::host`].
    pub fn start_crop_blocking_as(
        &self,
        actor: Actor,
        agent_name: Option<&str>,
        request: CropRequestV1,
    ) -> Result<CropStartResultV1, RuntimeError> {
        self.block_on_owned(Self::start_crop_as(self, actor, agent_name, request))
    }

    /// Start a crop whose workspace permit the caller already holds.
    ///
    /// Only the native control host uses this. It acquires the one authoritative
    /// permit itself, then calls
    /// [`Self::hold_control_until_crop_terminal`] with the returned request id.
    /// The runtime does not take a second permit.
    pub async fn start_crop_ungated(
        &self,
        request: CropRequestV1,
    ) -> Result<CropStartResultV1, RuntimeError> {
        self.start_crop_inner(request).await
    }

    /// Blocking variant for a host created with [`Self::host`].
    pub fn start_crop_ungated_blocking(
        &self,
        request: CropRequestV1,
    ) -> Result<CropStartResultV1, RuntimeError> {
        self.block_on_owned(Self::start_crop_ungated(self, request))
    }

    /// Keep `permit` until the named crop task is terminal.
    ///
    /// Waits on the scheduler's completion watch, which pulses after the final
    /// step handler returns. There is no polling interval: a UI that just
    /// observed a terminal task can mutate immediately.
    pub fn hold_control_until_crop_terminal(&self, permit: ControlPermit, request_id: &str) {
        self.watch_crop(permit, request_id);
    }

    fn watch_crop(&self, permit: ControlPermit, request_id: &str) {
        let task_id = match self.inner.crop.task_id(request_id) {
            Ok(Some(task_id)) => task_id,
            _ => {
                self.finish_control(permit);
                return;
            }
        };
        match self.inner.control.mark_running(&permit, &task_id) {
            RegistrationOutcome::Registered => {
                self.hold_control_until_task_terminal(permit, &task_id);
            }
            RegistrationOutcome::Cancelled => {
                // A takeover/stop arrived during planning. Register the task so
                // cancellation can reach it, then keep the permit until the
                // scheduler publishes terminal.
                let _ = self.inner.scheduler.cancel_task(&task_id);
                self.hold_control_until_task_terminal(permit, &task_id);
            }
            RegistrationOutcome::Lost => {}
        }
    }

    /// Keep `permit` until the named scheduler task is terminal.
    ///
    /// Waits on the scheduler's completion watch, which pulses after the final
    /// step handler returns, so the permit is never released while a
    /// cooperative crop/analysis write is still in flight.
    pub fn hold_control_until_task_terminal(&self, permit: ControlPermit, task_id: &str) {
        let runtime = self.clone();
        let task_id = task_id.to_string();
        self.inner.handle.spawn(async move {
            let _ = runtime
                .inner
                .scheduler
                .wait_for_task_terminal(&task_id)
                .await;
            runtime.finish_control(permit);
        });
    }

    fn step_retry_target(&self, step_id: &str) -> Result<Option<RetryTarget>, RuntimeError> {
        let step = match self.inner.scheduler.step(step_id) {
            Ok(step) => step,
            Err(crate::scheduler::SchedulerError::NotFound { .. }) => return Ok(None),
            Err(error) => return Err(RuntimeError::from_scheduler(error)),
        };
        let task = self
            .inner
            .scheduler
            .task(&step.task_id)
            .map_err(RuntimeError::from_scheduler)?;
        let retryable = matches!(
            step.status,
            crate::dto::StepStatusV1::Failed | crate::dto::StepStatusV1::Cancelled
        ) && step.dependencies.iter().all(|dependency| {
            task.steps.iter().any(|candidate| {
                candidate.step_id == *dependency
                    && candidate.status == crate::dto::StepStatusV1::Completed
            })
        });
        let kind = operation_kind_for_task(&task.task.kind);
        let task_id = task.task.task_id.clone();
        let permit_request_id = match kind {
            OperationKind::Crop => self
                .inner
                .crop
                .request_id_for_task(&task_id)
                .map_err(crop_error)?,
            OperationKind::Analysis => self.inner.analysis.request_id_for_task(&task_id)?,
            OperationKind::Mutation => None,
        };
        Ok(Some(RetryTarget {
            workspace_path: task.task.workspace_path,
            task_id,
            kind,
            label: format!("Retrying {}", step.step_kind),
            retryable,
            permit_request_id,
        }))
    }

    pub fn crop_progress(&self, request_id: &str) -> Result<Option<CropProgressV1>, RuntimeError> {
        self.inner
            .crop
            .progress(&self.inner.scheduler, request_id)
            .map_err(crop_error)
    }

    pub fn crop_latest(
        &self,
        workspace_path: &str,
    ) -> Result<Option<CropProgressV1>, RuntimeError> {
        if workspace_path.trim().is_empty() {
            return Err(RuntimeError::invalid_input(
                "crop workspace path is required",
            ));
        }
        self.inner
            .crop
            .latest_progress(&self.inner.scheduler, workspace_path)
            .map_err(crop_error)
    }

    pub fn cancel_crop(&self, request_id: &str) -> Result<Option<CropProgressV1>, RuntimeError> {
        // A cancel can arrive while the start is still planning and has no task
        // record yet. Mark the admitted operation cancellation-pending so the
        // planning loop aborts before submission.
        self.inner.control.request_cancellation_anywhere(request_id);
        self.inner
            .crop
            .cancel(&self.inner.scheduler, request_id)
            .map_err(crop_error)
    }

    /// Retry the failed step for one crop position, preserving siblings.
    ///
    /// A terminal crop reacquires a Human permit before reactivating the task
    /// and holds it until terminal. A still-running crop already owns the
    /// workspace; its existing permit covers the retry.
    pub fn retry_crop_position(
        &self,
        request_id: &str,
        position: u32,
    ) -> Result<Option<CropProgressV1>, RuntimeError> {
        self.retry_crop_position_as(Actor::Human, None, request_id, position)
            .map_err(retry_runtime_error)
    }

    /// Actor-aware crop-position retry used by the control host and Rune.
    pub fn retry_crop_position_as(
        &self,
        actor: Actor,
        agent_name: Option<&str>,
        request_id: &str,
        position: u32,
    ) -> Result<Option<CropProgressV1>, RetryError> {
        let Some(target) = self
            .inner
            .crop
            .retry_target(request_id)
            .map_err(crop_error)
            .map_err(RetryError::Runtime)?
        else {
            return Ok(None);
        };
        let Some(step) = target.steps.iter().find(|step| step.position == position) else {
            return Err(RetryError::Runtime(RuntimeError::NotFound {
                entity: "crop position".to_string(),
                id: format!("Pos{position} in {request_id}"),
            }));
        };
        if !self.step_retryable(&step.step_id)? {
            return Err(RetryError::Runtime(
                self.retry_transition_error(&step.step_id),
            ));
        }
        let permit = self
            .inner
            .control
            .begin_retry(
                &target.workspace_path,
                actor,
                agent_name.map(str::to_string),
                format!("Retrying crop Pos{position}"),
                OperationKind::Crop,
                Some(request_id.to_string()),
                &target.task_id,
            )
            .map_err(RetryError::Control)?;
        match self
            .inner
            .crop
            .retry_position(&self.inner.scheduler, request_id, position)
        {
            Ok(Some(result)) => {
                self.hold_retry_control(permit, &target.task_id);
                Ok(Some(result))
            }
            Ok(None) => {
                self.finish_control(permit);
                Ok(None)
            }
            Err(error) => {
                if self.task_is_live(&target.task_id) {
                    self.hold_retry_control(permit, &target.task_id);
                } else {
                    self.finish_control(permit);
                }
                Err(RetryError::Runtime(crop_error(error)))
            }
        }
    }

    fn attach_or_propagate(
        &self,
        workspace_path: &str,
        request_id: &str,
        planning_error: RuntimeError,
    ) -> Result<CropStartResultV1, RuntimeError> {
        match self
            .inner
            .crop
            .peek_attach(&self.inner.scheduler, workspace_path, request_id)
            .map_err(crop_error)?
        {
            Some(submission) => self.finalize_crop(submission),
            None => Err(planning_error),
        }
    }

    fn finalize_crop(&self, submission: CropSubmission) -> Result<CropStartResultV1, RuntimeError> {
        let progress = self
            .inner
            .crop
            .progress(&self.inner.scheduler, &submission.record.request_id)
            .map_err(crop_error)?
            .ok_or_else(|| RuntimeError::worker("submitted crop is missing from the task index"))?;
        Ok(CropStartResultV1 {
            disposition: submission.disposition,
            request_id: submission.record.request_id,
            status: progress.status,
        })
    }

    // -- Analysis -----------------------------------------------------------

    /// Load and migrate `assay.json`, then build and submit the assay's DAG.
    /// Start analysis as the human owner. See [`Self::start_analysis_as`].
    pub async fn start_analysis(
        &self,
        request: AnalysisStartRequestV1,
    ) -> Result<AnalysisProgressV1, RuntimeError> {
        self.start_analysis_as(Actor::Human, None, request).await
    }

    /// Start analysis under the workspace control register.
    pub async fn start_analysis_as(
        &self,
        actor: Actor,
        agent_name: Option<&str>,
        request: AnalysisStartRequestV1,
    ) -> Result<AnalysisProgressV1, RuntimeError> {
        let request_id = request.request_id.trim();
        if request_id.is_empty() {
            return Err(RuntimeError::invalid_input(
                "analysis request id is required",
            ));
        }
        let workspace_path = crate::normalize_workspace_path(&request.workspace_path);
        if workspace_path.is_empty() {
            return Err(RuntimeError::invalid_input(
                "analysis workspace path is required",
            ));
        }
        let request_id = request_id.to_string();
        let permit = self.begin_start_control(
            actor,
            agent_name,
            &workspace_path,
            "Running analysis",
            OperationKind::Analysis,
            Some(request_id.clone()),
        )?;
        match self.start_analysis_inner(request).await {
            Ok(progress) => {
                self.watch_analysis(permit, &request_id);
                Ok(progress)
            }
            Err(error) => {
                self.finish_control(permit);
                Err(error)
            }
        }
    }

    async fn start_analysis_inner(
        &self,
        request: AnalysisStartRequestV1,
    ) -> Result<AnalysisProgressV1, RuntimeError> {
        let request_id = request.request_id.trim();
        if request_id.is_empty() {
            return Err(RuntimeError::invalid_input(
                "analysis request id is required",
            ));
        }
        let workspace_path = crate::normalize_workspace_path(&request.workspace_path);
        if workspace_path.is_empty() {
            return Err(RuntimeError::invalid_input(
                "analysis workspace path is required",
            ));
        }
        self.ensure_planning_allowed(&workspace_path, request_id)?;
        let load_path = PathBuf::from(&workspace_path);
        let assay = self
            .inner
            .handle
            .spawn_blocking(move || analysis::load_assay_json(&load_path))
            .await
            .map_err(|error| {
                RuntimeError::worker(format!("assay load worker failed: {error}"))
            })??;
        self.ensure_planning_allowed(&workspace_path, request_id)?;
        self.inner
            .analysis
            .start(&self.inner.scheduler, &request, assay)
    }

    /// Blocking variant for a host created with [`Self::host`].
    pub fn start_analysis_blocking(
        &self,
        request: AnalysisStartRequestV1,
    ) -> Result<AnalysisProgressV1, RuntimeError> {
        self.block_on_owned(Self::start_analysis(self, request))
    }

    /// Blocking actor-aware variant for a host created with [`Self::host`].
    pub fn start_analysis_blocking_as(
        &self,
        actor: Actor,
        agent_name: Option<&str>,
        request: AnalysisStartRequestV1,
    ) -> Result<AnalysisProgressV1, RuntimeError> {
        self.block_on_owned(Self::start_analysis_as(self, actor, agent_name, request))
    }

    /// Start an analysis whose workspace permit the caller already holds.
    ///
    /// Only the native control host uses this. See
    /// [`Self::hold_control_until_analysis_terminal`].
    pub async fn start_analysis_ungated(
        &self,
        request: AnalysisStartRequestV1,
    ) -> Result<AnalysisProgressV1, RuntimeError> {
        self.start_analysis_inner(request).await
    }

    /// Blocking variant for a host created with [`Self::host`].
    pub fn start_analysis_ungated_blocking(
        &self,
        request: AnalysisStartRequestV1,
    ) -> Result<AnalysisProgressV1, RuntimeError> {
        self.block_on_owned(Self::start_analysis_ungated(self, request))
    }

    /// Keep `permit` until the named analysis task is terminal.
    ///
    /// Waits on the scheduler's completion watch; terminal is published after
    /// the last analysis step handler returns.
    pub fn hold_control_until_analysis_terminal(&self, permit: ControlPermit, request_id: &str) {
        self.watch_analysis(permit, request_id);
    }

    fn watch_analysis(&self, permit: ControlPermit, request_id: &str) {
        let task_id = match self.inner.analysis.task_id(request_id) {
            Ok(Some(task_id)) => task_id,
            _ => {
                self.finish_control(permit);
                return;
            }
        };
        match self.inner.control.mark_running(&permit, &task_id) {
            RegistrationOutcome::Registered => {
                self.hold_control_until_task_terminal(permit, &task_id);
            }
            RegistrationOutcome::Cancelled => {
                let _ = self.inner.scheduler.cancel_task(&task_id);
                self.hold_control_until_task_terminal(permit, &task_id);
            }
            RegistrationOutcome::Lost => {}
        }
    }

    pub fn analysis_progress(
        &self,
        request_id: &str,
    ) -> Result<Option<AnalysisProgressV1>, RuntimeError> {
        self.inner
            .analysis
            .progress(&self.inner.scheduler, request_id)
    }

    pub fn analysis_latest(
        &self,
        workspace_path: &str,
    ) -> Result<Option<AnalysisProgressV1>, RuntimeError> {
        if workspace_path.trim().is_empty() {
            return Err(RuntimeError::invalid_input(
                "analysis workspace path is required",
            ));
        }
        self.inner
            .analysis
            .latest(&self.inner.scheduler, workspace_path)
    }

    pub fn analysis_results(
        &self,
        workspace_path: &str,
    ) -> Result<Option<AnalysisProgressV1>, RuntimeError> {
        self.inner.analysis.results(workspace_path)
    }

    pub fn analysis_manifest(
        &self,
        workspace_path: &str,
    ) -> Result<Vec<AnalysisFileV1>, RuntimeError> {
        self.inner.analysis.manifest(workspace_path)
    }

    pub fn cancel_analysis(
        &self,
        request_id: &str,
    ) -> Result<Option<AnalysisProgressV1>, RuntimeError> {
        self.inner.control.request_cancellation_anywhere(request_id);
        self.inner
            .analysis
            .cancel(&self.inner.scheduler, request_id)
    }

    // -- Inference ----------------------------------------------------------

    pub async fn inference_health(&self) -> Result<InferenceHealthV1, RuntimeError> {
        self.inner.inference.health().await
    }

    pub fn inference_health_blocking(&self) -> Result<InferenceHealthV1, RuntimeError> {
        self.block_on_owned(Self::inference_health(self))
    }

    pub async fn configure_inference(
        &self,
        config: InferenceConfigV1,
    ) -> Result<InferenceHealthV1, RuntimeError> {
        self.inner.inference.configure(config).await
    }

    pub fn configure_inference_blocking(
        &self,
        config: InferenceConfigV1,
    ) -> Result<InferenceHealthV1, RuntimeError> {
        self.block_on_owned(Self::configure_inference(self, config))
    }

    pub async fn list_reference_sets(
        &self,
        query: ReferenceSetsQueryV1,
    ) -> Result<Vec<ReferenceSetV1>, RuntimeError> {
        self.inner.inference.list_reference_sets(query).await
    }

    pub fn list_reference_sets_blocking(
        &self,
        query: ReferenceSetsQueryV1,
    ) -> Result<Vec<ReferenceSetV1>, RuntimeError> {
        self.block_on_owned(Self::list_reference_sets(self, query))
    }

    pub async fn build_references(
        &self,
        request: BuildReferencesRequestV1,
    ) -> Result<ReferenceSetV1, RuntimeError> {
        self.inner.inference.build_references(request).await
    }

    pub fn build_references_blocking(
        &self,
        request: BuildReferencesRequestV1,
    ) -> Result<ReferenceSetV1, RuntimeError> {
        self.block_on_owned(Self::build_references(self, request))
    }

    pub async fn classify(
        &self,
        request: ClassifyRequestV1,
    ) -> Result<Vec<ClassificationV1>, RuntimeError> {
        self.inner.inference.classify(request).await
    }

    pub fn classify_blocking(
        &self,
        request: ClassifyRequestV1,
    ) -> Result<Vec<ClassificationV1>, RuntimeError> {
        self.block_on_owned(Self::classify(self, request))
    }

    // -- Helpers ------------------------------------------------------------

    /// Move a retry permit from `RetryPending` to `Running` and watch it.
    ///
    /// A takeover/stop that arrived while the retry was reactivating is handled
    /// exactly like a start registration race: cancel the task and keep the
    /// permit until terminal.
    fn hold_retry_control(&self, permit: ControlPermit, task_id: &str) {
        match self.inner.control.mark_running(&permit, task_id) {
            RegistrationOutcome::Registered => {
                self.hold_control_until_task_terminal(permit, task_id);
            }
            RegistrationOutcome::Cancelled => {
                let _ = self.inner.scheduler.cancel_task(task_id);
                self.hold_control_until_task_terminal(permit, task_id);
            }
            RegistrationOutcome::Lost => {}
        }
    }

    fn step_retryable(&self, step_id: &str) -> Result<bool, RetryError> {
        let step = self
            .inner
            .scheduler
            .step(step_id)
            .map_err(RuntimeError::from_scheduler)?;
        if !matches!(
            step.status,
            crate::dto::StepStatusV1::Failed | crate::dto::StepStatusV1::Cancelled
        ) {
            return Ok(false);
        }
        let task = self
            .inner
            .scheduler
            .task(&step.task_id)
            .map_err(RuntimeError::from_scheduler)?;
        Ok(step.dependencies.iter().all(|dependency| {
            task.steps.iter().any(|candidate| {
                candidate.step_id == *dependency
                    && candidate.status == crate::dto::StepStatusV1::Completed
            })
        }))
    }

    fn retry_transition_error(&self, step_id: &str) -> RuntimeError {
        match self.inner.scheduler.step(step_id) {
            Ok(step) => {
                RuntimeError::from_scheduler(crate::scheduler::SchedulerError::InvalidTransition {
                    entity: "step",
                    id: step_id.to_string(),
                    status: step.status.as_str().to_string(),
                    command: "retry",
                    reason: None,
                })
            }
            Err(error) => RuntimeError::from_scheduler(error),
        }
    }

    fn task_is_live(&self, task_id: &str) -> bool {
        self.inner
            .scheduler
            .task(task_id)
            .map(|detail| !detail.task.status.is_terminal())
            .unwrap_or(false)
    }

    /// Fail planning if a takeover/stop/handback revoked this admitted start.
    fn ensure_planning_allowed(
        &self,
        workspace_path: &str,
        request_id: &str,
    ) -> Result<(), RuntimeError> {
        if self
            .inner
            .control
            .planning_allowed(workspace_path, request_id)
        {
            Ok(())
        } else {
            Err(RuntimeError::conflict(
                "workspace control changed while the start was planning",
            ))
        }
    }

    async fn run_blocking<T, F>(&self, label: &'static str, work: F) -> Result<T, RuntimeError>
    where
        T: Send + 'static,
        F: FnOnce() -> Result<T, String> + Send + 'static,
    {
        self.inner
            .handle
            .spawn_blocking(work)
            .await
            .map_err(|error| RuntimeError::worker(format!("{label} worker failed: {error}")))?
            .map_err(RuntimeError::io)
    }

    fn block_on_owned<F>(&self, future: F) -> F::Output
    where
        F: Future,
    {
        match &self.inner.owned {
            Some(runtime) => runtime.block_on(future),
            None => panic!(
                "blocking runtime methods need a host created with NativeRuntime::host; \
                 await the async method instead"
            ),
        }
    }
}

/// Where a retry will write, resolved before a permit is taken.
struct RetryTarget {
    workspace_path: String,
    task_id: String,
    kind: OperationKind,
    label: String,
    retryable: bool,
    /// The crop/analysis request id the terminal probe resolves. A retry permit
    /// must reuse it (with a fresh generation) so a takeover can still see the
    /// live task.
    permit_request_id: Option<String>,
}

fn operation_kind_for_task(task_kind: &str) -> OperationKind {
    if task_kind == "crop-roi" {
        OperationKind::Crop
    } else if task_kind.starts_with("analysis") {
        OperationKind::Analysis
    } else {
        OperationKind::Mutation
    }
}

fn retry_runtime_error(error: RetryError) -> RuntimeError {
    match error {
        RetryError::Control(error) => error.into(),
        RetryError::Runtime(error) => error,
    }
}

fn crop_label(request: &CropRequestV1) -> String {
    if request.positions.is_empty() {
        "Cropping selected positions".to_string()
    } else {
        let positions = request
            .positions
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(",");
        format!("Cropping Pos{positions}")
    }
}

fn crop_source_to_protocol(source: crate::dto::CropSourceV1) -> lisca::domain::AlignerSource {
    use crate::dto::CropSourceV1;
    match source {
        CropSourceV1::Folder {
            path,
            subfolder_template,
            filename_template,
        } => lisca::domain::AlignerSource::Folder {
            path,
            subfolder_template,
            filename_template,
        },
        CropSourceV1::Nd2 { path } => lisca::domain::AlignerSource::Nd2 { path },
        CropSourceV1::Czi { path } => lisca::domain::AlignerSource::Czi { path },
    }
}

fn crop_error(error: CropTaskStateError) -> RuntimeError {
    match error {
        CropTaskStateError::Poisoned => RuntimeError::Poisoned,
        CropTaskStateError::RequestIdConflict => {
            RuntimeError::conflict("crop request id belongs to another workspace")
        }
        CropTaskStateError::Scheduler(error) => RuntimeError::from_scheduler(error),
        CropTaskStateError::NotFound {
            request_id,
            position,
        } => RuntimeError::NotFound {
            entity: "crop position".to_string(),
            id: format!("Pos{position} in {request_id}"),
        },
    }
}
