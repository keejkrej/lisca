//! Stateful analysis runtime: per-assay DAG builders and progress projection.
//!
//! All four assay graphs are built here — transfection, killing death reporter,
//! killing engagement, and LNP binding — so the transport only forwards a
//! workspace path. The DAGs fan out per position and fan in on plots/exports,
//! and killing tasks stay measurement-only (no predict/clean steps).

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Weak},
};

use lisca::{
    analysis,
    domain::{AnalysisCsvFile, AssayJsonFile, AssayType},
};

use crate::{
    dto::{
        AnalysisFileV1, AnalysisProgressV1, AnalysisStageV1, AnalysisStartRequestV1,
        AnalysisStatusV1, StepStatusV1, TaskDetailV1, TaskStatusV1,
    },
    error::RuntimeError,
    scheduler::{SchedulerError, StepFailure, StepSpec, TaskScheduler, TaskSpec},
};

mod pending;
use pending::{incomplete, PendingRun};

/// Request/workspace index for analysis runs.
#[derive(Clone)]
pub struct AnalysisTasks {
    inner: Arc<Mutex<AnalysisBook>>,
}

#[derive(Default)]
struct AnalysisBook {
    by_request: HashMap<String, AnalysisRecord>,
    latest_by_workspace: HashMap<String, String>,
}

#[derive(Clone)]
struct AnalysisRecord {
    request_id: String,
    workspace_path: String,
    task_id: String,
    pending: Weak<PendingRun>,
    generation: String,
}

impl AnalysisTasks {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(AnalysisBook::default())),
        }
    }

    /// Run `create` once and register its task under `request_id`.
    pub fn submit<F>(
        &self,
        scheduler: &TaskScheduler,
        request_id: &str,
        workspace_path: &str,
        create: F,
    ) -> Result<AnalysisProgressV1, RuntimeError>
    where
        F: FnOnce(&str) -> Result<TaskDetailV1, SchedulerError>,
    {
        let workspace_path = crate::normalize_workspace_path(workspace_path);
        let mut book = self.inner.lock().map_err(|_| RuntimeError::Poisoned)?;
        if book.by_request.contains_key(request_id) {
            return Err(RuntimeError::Conflict(
                "analysis request id already exists".to_string(),
            ));
        }
        let generation = uuid::Uuid::new_v4().to_string();
        let run = PendingRun::acquire(&workspace_path, &generation, false)?;
        let detail = create(&generation).map_err(RuntimeError::from_scheduler)?;
        let record = AnalysisRecord {
            request_id: request_id.to_string(),
            workspace_path: workspace_path.clone(),
            task_id: detail.task.task_id.clone(),
            pending: Arc::downgrade(&run),
            generation,
        };
        run.track(scheduler, &record.task_id)?;
        book.latest_by_workspace
            .insert(workspace_path, request_id.to_string());
        book.by_request
            .insert(request_id.to_string(), record.clone());
        project_progress(&record, &detail)
    }

    /// Validate a start request and build its DAG from an already-loaded assay.
    pub fn start(
        &self,
        scheduler: &TaskScheduler,
        request: &AnalysisStartRequestV1,
        assay: AssayJsonFile,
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
        let workspace = PathBuf::from(&workspace_path);
        let request_id = request_id.to_string();
        self.submit(scheduler, &request_id, &workspace_path, |generation| {
            build_analysis_task(scheduler, workspace, assay, generation)
        })
    }

    /// Retrying an older task makes it the latest writer again. Publish its
    /// identity with acceptance, before a quick terminal task drops control.
    pub(crate) fn retry(
        &self,
        scheduler: &TaskScheduler,
        request_id: &str,
        step_id: &str,
    ) -> Result<TaskDetailV1, RuntimeError> {
        let mut book = self.inner.lock().map_err(|_| RuntimeError::Poisoned)?;
        let AnalysisBook {
            by_request,
            latest_by_workspace,
        } = &mut *book;
        let record = by_request
            .get_mut(request_id)
            .ok_or_else(|| RuntimeError::NotFound {
                entity: "analysis".to_string(),
                id: request_id.to_string(),
            })?;
        // A prepare step has no inputs written by the previous attempt. A
        // later step cannot safely reuse dependencies a new run may replace.
        let resume = !scheduler.step(step_id)?.dependencies.is_empty();
        // A live sibling step may still hold this attempt's workspace lock.
        let run = match record.pending.upgrade() {
            Some(run) => run,
            None => PendingRun::acquire(&record.workspace_path, &record.generation, resume)?,
        };
        let detail = scheduler.retry_step(step_id)?;
        record.pending = Arc::downgrade(&run);
        run.track(scheduler, &record.task_id)?;
        latest_by_workspace.insert(record.workspace_path.clone(), request_id.to_string());
        Ok(detail)
    }

    /// Scheduler task id for a request, while the analysis index holds it.
    pub(crate) fn task_id(&self, request_id: &str) -> Result<Option<String>, RuntimeError> {
        Ok(self
            .inner
            .lock()
            .map_err(|_| RuntimeError::Poisoned)?
            .by_request
            .get(request_id)
            .map(|record| record.task_id.clone()))
    }

    /// Whether the request's task reached a terminal state.
    ///
    /// Missing tasks are reported as `None`; callers must not treat that as
    /// terminal because an admitted start may still be loading its assay before
    /// its task exists.
    pub(crate) fn is_terminal(
        &self,
        scheduler: &TaskScheduler,
        request_id: &str,
    ) -> Result<Option<bool>, RuntimeError> {
        let Some(task_id) = self.task_id(request_id)? else {
            return Ok(None);
        };
        match scheduler.task(&task_id) {
            Ok(detail) => Ok(Some(detail.task.status.is_terminal())),
            Err(SchedulerError::NotFound { .. }) => Ok(None),
            Err(error) => Err(RuntimeError::from_scheduler(error)),
        }
    }

    /// The analysis request id that owns `task_id`, so a retry permit uses the
    /// same request identity the terminal probe resolves.
    pub(crate) fn request_id_for_task(
        &self,
        task_id: &str,
    ) -> Result<Option<String>, RuntimeError> {
        Ok(self
            .inner
            .lock()
            .map_err(|_| RuntimeError::Poisoned)?
            .by_request
            .values()
            .find(|record| record.task_id == task_id)
            .map(|record| record.request_id.clone()))
    }

    pub fn progress(
        &self,
        scheduler: &TaskScheduler,
        request_id: &str,
    ) -> Result<Option<AnalysisProgressV1>, RuntimeError> {
        let record = self
            .inner
            .lock()
            .map_err(|_| RuntimeError::Poisoned)?
            .by_request
            .get(request_id)
            .cloned();
        record
            .map(|record| {
                scheduler
                    .task(&record.task_id)
                    .map_err(RuntimeError::from_scheduler)
                    .and_then(|detail| project_progress(&record, &detail))
            })
            .transpose()
    }

    /// Latest known run for a workspace, or a synthetic completed projection
    /// when the workspace already has result files (the pre-analysis case).
    pub fn latest(
        &self,
        scheduler: &TaskScheduler,
        workspace_path: &str,
    ) -> Result<Option<AnalysisProgressV1>, RuntimeError> {
        let workspace_path = crate::normalize_workspace_path(workspace_path);
        let record = {
            let book = self.inner.lock().map_err(|_| RuntimeError::Poisoned)?;
            book.latest_by_workspace
                .get(&workspace_path)
                .and_then(|request_id| book.by_request.get(request_id))
                .cloned()
        };
        if let Some(record) = record {
            match scheduler.task(&record.task_id) {
                Ok(detail) => {
                    if !detail.task.status.is_terminal()
                        || incomplete(&workspace_path)?
                        || published_generation(&workspace_path)?
                            .is_none_or(|id| id == record.generation)
                    {
                        return project_progress(&record, &detail).map(Some);
                    }
                    // A different host has since published a newer attempt.
                }
                // Dismissed and history-evicted tasks use the same guarded
                // disk projection as a newly opened workspace.
                Err(SchedulerError::NotFound { .. }) => {}
                Err(error) => return Err(RuntimeError::from_scheduler(error)),
            }
        }
        if incomplete(&workspace_path)? {
            return Ok(Some(incomplete_progress(workspace_path)));
        }
        let id = published_generation(&workspace_path)?.unwrap_or_else(|| workspace_path.clone());
        manifest(&workspace_path).map(|files| {
            (!files.is_empty())
                .then(|| synthetic_progress(id, files, "Using existing workspace results"))
        })
    }

    /// Published result files already on disk for a workspace.
    pub fn results(
        &self,
        workspace_path: &str,
    ) -> Result<Option<AnalysisProgressV1>, RuntimeError> {
        let workspace_path = crate::normalize_workspace_path(workspace_path);
        if workspace_path.is_empty() {
            return Err(RuntimeError::invalid_input(
                "analysis workspace path is required",
            ));
        }
        if !Path::new(&workspace_path).is_dir() || incomplete(&workspace_path)? {
            return Ok(None);
        }
        // The pre-analysis results probe treats an unreadable manifest as "no
        // results", matching the legacy route instead of surfacing an error.
        let id = published_generation(&workspace_path)?.unwrap_or_else(|| workspace_path.clone());
        Ok(manifest(&workspace_path)
            .ok()
            .filter(|files| !files.is_empty())
            .map(|files| synthetic_progress(id, files, "Loaded workspace results")))
    }

    pub fn cancel(
        &self,
        scheduler: &TaskScheduler,
        request_id: &str,
    ) -> Result<Option<AnalysisProgressV1>, RuntimeError> {
        let record = self
            .inner
            .lock()
            .map_err(|_| RuntimeError::Poisoned)?
            .by_request
            .get(request_id)
            .cloned();
        record
            .map(|record| {
                scheduler
                    .cancel_task(&record.task_id)
                    .map_err(RuntimeError::from_scheduler)
                    .and_then(|detail| project_progress(&record, &detail))
            })
            .transpose()
    }

    /// Read the workspace result manifest without a live run.
    pub fn manifest(&self, workspace_path: &str) -> Result<Vec<AnalysisFileV1>, RuntimeError> {
        let workspace_path = crate::normalize_workspace_path(workspace_path);
        if incomplete(&workspace_path)? {
            return Ok(Vec::new());
        }
        manifest(&workspace_path)
    }
}

impl Default for AnalysisTasks {
    fn default() -> Self {
        Self::new()
    }
}

fn project_progress(
    record: &AnalysisRecord,
    detail: &TaskDetailV1,
) -> Result<AnalysisProgressV1, RuntimeError> {
    let total = detail.task.progress.total.max(1);
    let settled = detail
        .task
        .progress
        .completed
        .saturating_add(detail.task.progress.failed)
        .saturating_add(detail.task.progress.cancelled);
    let active_kind = detail
        .steps
        .iter()
        .find(|step| {
            matches!(
                step.status,
                StepStatusV1::Running | StepStatusV1::CancellationRequested
            )
        })
        .map(|step| step.step_kind.as_str());
    let error = detail.steps.iter().find_map(|step| {
        step.attempts
            .last()
            .and_then(|attempt| attempt.error.as_ref())
            .map(|error| format!("{}: {}", step.step_kind, error.message))
    });
    let status = match detail.task.status {
        TaskStatusV1::Queued => AnalysisStatusV1::Queued,
        TaskStatusV1::Running | TaskStatusV1::CancellationRequested => AnalysisStatusV1::Running,
        TaskStatusV1::Completed => AnalysisStatusV1::Completed,
        TaskStatusV1::Failed | TaskStatusV1::PartiallyComplete => AnalysisStatusV1::Error,
        TaskStatusV1::Cancelled => AnalysisStatusV1::Error,
    };
    let stage = stage_for_kind(active_kind, status);
    let result_files = if status == AnalysisStatusV1::Completed {
        if incomplete(&record.workspace_path)? {
            return Ok(incomplete_progress(record.request_id.clone()));
        }
        let files = manifest(&record.workspace_path)?;
        if published_generation(&record.workspace_path)?.is_some_and(|id| id != record.generation) {
            return Ok(synthetic_progress(
                record.request_id.clone(),
                vec![],
                "Superseded by another analysis",
            ));
        }
        files
    } else {
        Vec::new()
    };
    Ok(AnalysisProgressV1 {
        request_id: record.request_id.clone(),
        status,
        stage,
        progress: if status == AnalysisStatusV1::Completed {
            100.0
        } else {
            (settled as f64 / total as f64) * 100.0
        },
        message: Some(
            active_kind
                .map(|kind| kind.replace('-', " "))
                .unwrap_or_else(|| format!("{status:?}")),
        ),
        result_files,
        error,
    })
}

fn incomplete_progress(request_id: String) -> AnalysisProgressV1 {
    AnalysisProgressV1 {
        request_id,
        status: AnalysisStatusV1::Error,
        stage: AnalysisStageV1::Preparing,
        progress: 0.0,
        message: None,
        result_files: vec![],
        error: Some("Analysis is incomplete or running in another window. Reload after it finishes, or start a fresh analysis if interrupted.".to_string()),
    }
}

fn synthetic_progress(
    request_id: String,
    result_files: Vec<AnalysisFileV1>,
    message: &str,
) -> AnalysisProgressV1 {
    AnalysisProgressV1 {
        request_id,
        status: AnalysisStatusV1::Completed,
        stage: AnalysisStageV1::Completed,
        progress: 100.0,
        message: Some(message.to_string()),
        result_files,
        error: None,
    }
}

fn stage_for_kind(kind: Option<&str>, status: AnalysisStatusV1) -> AnalysisStageV1 {
    if status == AnalysisStatusV1::Completed {
        return AnalysisStageV1::Completed;
    }
    let kind = kind.unwrap_or_default();
    if kind.contains("segment") || kind.contains("predict") {
        AnalysisStageV1::Segment
    } else if kind.contains("traces") || kind.contains("clean") {
        AnalysisStageV1::Traces
    } else if kind.contains("auc") || kind.contains("death") || kind.contains("kill") {
        AnalysisStageV1::Auc
    } else if kind.contains("fit") || kind.contains("plot") {
        AnalysisStageV1::Fit
    } else {
        AnalysisStageV1::Preparing
    }
}

fn published_generation(workspace_path: &str) -> Result<Option<String>, RuntimeError> {
    analysis::published_generation(Path::new(workspace_path)).map_err(RuntimeError::Io)
}

fn manifest(workspace_path: &str) -> Result<Vec<AnalysisFileV1>, RuntimeError> {
    analysis::workspace_analysis_manifest(Path::new(workspace_path))
        .map(|files| files.into_iter().map(analysis_file).collect())
        .map_err(RuntimeError::Io)
}

fn analysis_file(file: AnalysisCsvFile) -> AnalysisFileV1 {
    AnalysisFileV1 {
        csv: file.csv,
        file_name: file.file_name,
        kind: file.kind,
        path: file.path,
    }
}

/// Load and migrate a workspace's `assay.json` for a start request.
pub fn load_assay_json(workspace: &Path) -> Result<AssayJsonFile, RuntimeError> {
    if !workspace.is_dir() {
        return Err(RuntimeError::invalid_input("workspace path does not exist"));
    }
    // Rewrite old on-disk names before the strict parse.
    lisca::migrations::migrate_workspace(workspace)
        .map_err(|error| RuntimeError::io(format!("workspace migration failed: {error}")))?;
    let path = workspace.join("assay.json");
    let contents = fs::read_to_string(&path)
        .map_err(|error| RuntimeError::io(format!("failed to read {}: {error}", path.display())))?;
    serde_json::from_str(&contents)
        .map_err(|error| RuntimeError::io(format!("invalid assay.json: {error}")))
}

type AnalysisStepRun = Arc<dyn Fn() -> Result<(), String> + Send + Sync>;

fn analysis_step(
    kind: impl Into<String>,
    dependencies: Vec<String>,
    run: AnalysisStepRun,
) -> StepSpec {
    StepSpec::new(kind, 1, move |context| {
        let run = run.clone();
        async move {
            context.checkpoint()?;
            let result = tokio::task::spawn_blocking(move || run())
                .await
                .map_err(|error| StepFailure::new("analysis_worker_failed", error.to_string()))?;
            context.checkpoint()?;
            result.map_err(|error| StepFailure::new("analysis_stage_failed", error))
        }
    })
    .with_dependencies(dependencies)
}

fn prepare_analysis(
    kind: &str,
    assay: AssayType,
    workspace: &Path,
    mapping: &Arc<lisca::analysis::sample::SampleMapping>,
    generation: &str,
) -> (StepSpec, AnalysisStepRun) {
    let before = Arc::new(Mutex::new(None));
    let prepare = {
        let before = before.clone();
        let workspace = workspace.to_path_buf();
        let mapping = Arc::clone(mapping);
        analysis_step(
            kind,
            Vec::new(),
            Arc::new(move || {
                analysis::excluded_rois::load_for_mapping(&workspace, &mapping)?;
                let snapshot = analysis::OutputSnapshot::capture(&workspace)?;
                snapshot.validate_inputs(&workspace, &mapping, assay)?;
                *before.lock().map_err(|_| "Analysis snapshot unavailable")? = Some(snapshot);
                Ok(())
            }),
        )
    };
    let workspace = workspace.to_path_buf();
    let mapping = Arc::clone(mapping);
    let generation = generation.to_owned();
    let publish = Arc::new(move || {
        let mut snapshot = before.lock().map_err(|_| "Analysis snapshot unavailable")?;
        snapshot
            .as_ref()
            .ok_or("Missing analysis snapshot")?
            .publish(&workspace, &mapping, &generation)?;
        *snapshot = None;
        Ok(())
    });
    (prepare, publish)
}

/// The one exclusion gate in every assay DAG: after the per-Position
/// measurement steps, before every summary/plot step. It drops excluded-ROI
/// rows from the `analysis/Pos{n}/` CSVs all downstream stages read, so a
/// rerun omits those ROIs from summaries, XLSX packs, and replots. Without
/// an `analysis/excluded-rois.json` it is a no-op.
fn apply_exclusions_step(
    prefix: &str,
    assay: AssayType,
    workspace: PathBuf,
    mapping: Arc<lisca::analysis::sample::SampleMapping>,
    dependencies: Vec<String>,
) -> StepSpec {
    analysis_step(
        format!("{prefix}/apply-exclusions"),
        dependencies,
        Arc::new(move || {
            lisca::analysis::excluded_rois::apply_tables(&workspace, &mapping, Some(assay))
                .map(|_dropped| ())
        }),
    )
}

/// Build the DAG for whichever assay the workspace declares.
pub fn build_analysis_task(
    scheduler: &TaskScheduler,
    workspace: PathBuf,
    assay: AssayJsonFile,
    generation: &str,
) -> Result<TaskDetailV1, SchedulerError> {
    match assay.type_ {
        AssayType::Transfection => build_transfection_task(scheduler, workspace, assay, generation),
        AssayType::KillingDeathReporter => {
            build_killing_task(scheduler, workspace, assay, generation)
        }
        AssayType::KillingEngagement => {
            build_engagement_task(scheduler, workspace, assay, generation)
        }
        AssayType::LnpBinding => build_binding_task(scheduler, workspace, assay, generation),
    }
}

fn build_transfection_task(
    scheduler: &TaskScheduler,
    workspace: PathBuf,
    assay: AssayJsonFile,
    generation: &str,
) -> Result<TaskDetailV1, SchedulerError> {
    use lisca::analysis::{assays::transfection, sample::build_sample_mapping};

    let mapping = match build_sample_mapping(&assay) {
        Ok(mapping) => Arc::new(mapping),
        Err(message) => {
            let step = analysis_step(
                "analysis/transfection/prepare",
                Vec::new(),
                Arc::new(move || Err(message.clone())),
            );
            return scheduler.submit(TaskSpec::new(
                "analysis/transfection",
                workspace.to_string_lossy(),
                true,
                vec![step],
            ));
        }
    };
    let interval = lisca::analysis::assays::transfection::interval_minutes(&assay)
        .unwrap_or(lisca::analysis::assays::transfection::DEFAULT_INTERVAL_MINUTES);
    // `analysis.skipSegment` measures every pixel of the ROI. That area is the
    // crop size, so it stays constant across time. The masked path segments first.
    let full_frame = transfection::skip_segment(&assay);
    let mut steps = Vec::new();

    let (prepare, publish) = prepare_analysis(
        "analysis/transfection/prepare",
        assay.type_,
        &workspace,
        &mapping,
        generation,
    );
    let prepare_id = prepare.step_id().to_string();
    steps.push(prepare);

    let mut trace_ids = Vec::new();
    for position in mapping.positions() {
        let shard = Arc::new(mapping.for_position(position));
        let dependencies = if full_frame {
            vec![prepare_id.clone()]
        } else {
            let segment_workspace = workspace.clone();
            let segment_shard = shard.clone();
            let segment = analysis_step(
                format!("analysis/transfection/segment/Pos{position}"),
                vec![prepare_id.clone()],
                Arc::new(move || {
                    transfection::run_segment(
                        &segment_workspace,
                        &segment_shard,
                        &transfection::SegmentOptions {
                            jobs: 1,
                            ..transfection::SegmentOptions::default()
                        },
                    )
                }),
            );
            let segment_id = segment.step_id().to_string();
            steps.push(segment);
            vec![segment_id]
        };
        let traces_workspace = workspace.clone();
        let traces = analysis_step(
            format!("analysis/transfection/traces/Pos{position}"),
            dependencies,
            Arc::new(move || {
                transfection::run_position_traces(&traces_workspace, &shard, position, full_frame)
            }),
        );
        trace_ids.push(traces.step_id().to_string());
        steps.push(traces);
    }

    let apply_exclusions = apply_exclusions_step(
        "analysis/transfection",
        assay.type_,
        workspace.clone(),
        mapping.clone(),
        trace_ids.clone(),
    );
    let apply_exclusions_id = apply_exclusions.step_id().to_string();
    steps.push(apply_exclusions);

    let plot_traces_workspace = workspace.clone();
    let plot_traces_mapping = mapping.clone();
    let plot_traces = analysis_step(
        "analysis/transfection/plot-traces",
        vec![apply_exclusions_id.clone()],
        Arc::new(move || {
            transfection::publish_sample_traces_xlsx(&plot_traces_workspace, &plot_traces_mapping)?;
            transfection::run_plot_traces(
                &plot_traces_workspace,
                &plot_traces_mapping,
                interval,
                Some(transfection::DEFAULT_PLOT_COLUMNS),
            )
        }),
    );
    let plot_traces_id = plot_traces.step_id().to_string();
    steps.push(plot_traces);

    let auc_workspace = workspace.clone();
    let auc = analysis_step(
        "analysis/transfection/auc",
        vec![apply_exclusions_id],
        Arc::new(move || transfection::run_auc(&auc_workspace, interval).map(|_| ())),
    );
    let auc_id = auc.step_id().to_string();
    steps.push(auc);

    let plot_auc_workspace = workspace.clone();
    let plot_auc_mapping = mapping.clone();
    let plot_auc = analysis_step(
        "analysis/transfection/plot-auc",
        vec![auc_id.clone()],
        Arc::new(move || {
            transfection::publish_sample_tables_xlsx(
                &plot_auc_workspace,
                &plot_auc_mapping,
                "auc",
            )?;
            transfection::run_plot_auc(&plot_auc_workspace, &plot_auc_mapping)
        }),
    );
    let plot_auc_id = plot_auc.step_id().to_string();
    steps.push(plot_auc);

    let fit_workspace = workspace.clone();
    let fit = analysis_step(
        "analysis/transfection/fit",
        vec![auc_id],
        Arc::new(move || {
            transfection::run_fit(&fit_workspace, interval, transfection::default_fit_jobs())
                .map(|_| ())
        }),
    );
    let fit_id = fit.step_id().to_string();
    steps.push(fit);

    let plot_fit_workspace = workspace.clone();
    let plot_fit_mapping = mapping;
    let plot_fit = analysis_step(
        "analysis/transfection/plot-fit",
        vec![fit_id],
        Arc::new(move || {
            transfection::publish_sample_tables_xlsx(
                &plot_fit_workspace,
                &plot_fit_mapping,
                "fit",
            )?;
            transfection::run_plot_fit(
                &plot_fit_workspace,
                &plot_fit_mapping,
                interval,
                Some(transfection::DEFAULT_PLOT_COLUMNS),
            )
        }),
    );
    let plot_fit_id = plot_fit.step_id().to_string();
    steps.push(plot_fit);

    steps.push(analysis_step(
        "analysis/transfection/finalize",
        vec![plot_traces_id, plot_auc_id, plot_fit_id],
        publish,
    ));

    scheduler.submit(TaskSpec::new(
        "analysis/transfection",
        workspace.to_string_lossy(),
        true,
        steps,
    ))
}

fn build_killing_task(
    scheduler: &TaskScheduler,
    workspace: PathBuf,
    assay: AssayJsonFile,
    generation: &str,
) -> Result<TaskDetailV1, SchedulerError> {
    use lisca::analysis::{
        assays::killing::death_reporter as killing,
        sample::{build_sample_mapping, parse_interval_minutes},
    };

    let mapping = match build_sample_mapping(&assay) {
        Ok(mapping) => Arc::new(mapping),
        Err(message) => {
            let step = analysis_step(
                "analysis/killing/prepare",
                Vec::new(),
                Arc::new(move || Err(message.clone())),
            );
            return scheduler.submit(TaskSpec::new(
                "analysis/killing",
                workspace.to_string_lossy(),
                true,
                vec![step],
            ));
        }
    };
    let interval = parse_interval_minutes(assay.interval.value, Some(assay.interval.unit.as_str()))
        .unwrap_or(1.0);
    let threshold = killing::pi_intensity_threshold(&assay);
    let mut steps = Vec::new();

    let (prepare, publish) = prepare_analysis(
        "analysis/killing/prepare",
        assay.type_,
        &workspace,
        &mapping,
        generation,
    );
    let prepare_id = prepare.step_id().to_string();
    steps.push(prepare);

    // One step per Position measures the signal channel of each existing crop.
    // There is no classifier session, so these steps stay at weight 1.
    let mut trace_ids = Vec::new();
    for position in mapping.positions() {
        let shard = Arc::new(mapping.for_position(position));
        let traces_workspace = workspace.clone();
        let traces = analysis_step(
            format!("analysis/killing/traces/Pos{position}"),
            vec![prepare_id.clone()],
            Arc::new(move || killing::run_position_traces(&traces_workspace, &shard, position)),
        );
        trace_ids.push(traces.step_id().to_string());
        steps.push(traces);
    }

    let apply_exclusions = apply_exclusions_step(
        "analysis/killing",
        assay.type_,
        workspace.clone(),
        Arc::clone(&mapping),
        trace_ids.clone(),
    );
    let apply_exclusions_id = apply_exclusions.step_id().to_string();
    steps.push(apply_exclusions);

    let plot_traces_workspace = workspace.clone();
    let plot_traces_mapping = Arc::clone(&mapping);
    let plot_traces = analysis_step(
        "analysis/killing/plot-traces",
        vec![apply_exclusions_id.clone()],
        Arc::new(move || {
            killing::run_plot_traces_stage(
                &plot_traces_workspace,
                &plot_traces_mapping,
                interval,
                threshold,
            )
        }),
    );
    let plot_traces_id = plot_traces.step_id().to_string();
    steps.push(plot_traces);

    let viability_workspace = workspace.clone();
    let viability_mapping = mapping;
    let viability = analysis_step(
        "analysis/killing/viability",
        vec![apply_exclusions_id],
        Arc::new(move || {
            killing::run_viability_stage(&viability_workspace, &viability_mapping, interval)?;
            killing::run_plot_survival_stage(&viability_workspace, &viability_mapping, interval)?;
            killing::run_plot_kill_stage(&viability_workspace, &viability_mapping, interval)?;
            killing::run_plot_death_times_stage(
                &viability_workspace,
                &viability_mapping,
                interval,
            )?;
            killing::run_threshold_curve_stage(
                &viability_workspace,
                &viability_mapping,
                interval,
                threshold,
            )
        }),
    );
    let viability_id = viability.step_id().to_string();
    steps.push(viability);

    steps.push(analysis_step(
        "analysis/killing/finalize",
        vec![plot_traces_id, viability_id],
        publish,
    ));

    scheduler.submit(TaskSpec::new(
        "analysis/killing",
        workspace.to_string_lossy(),
        true,
        steps,
    ))
}

fn build_engagement_task(
    scheduler: &TaskScheduler,
    workspace: PathBuf,
    assay: AssayJsonFile,
    generation: &str,
) -> Result<TaskDetailV1, SchedulerError> {
    use lisca::analysis::{
        assays::killing::engagement as killing_engagement,
        sample::{build_sample_mapping, parse_interval_minutes},
    };

    let mapping = match build_sample_mapping(&assay) {
        Ok(mapping) => Arc::new(mapping),
        Err(message) => {
            let step = analysis_step(
                "analysis/killing-engagement/prepare",
                Vec::new(),
                Arc::new(move || Err(message.clone())),
            );
            return scheduler.submit(TaskSpec::new(
                "analysis/killing-engagement",
                workspace.to_string_lossy(),
                true,
                vec![step],
            ));
        }
    };
    let interval = parse_interval_minutes(assay.interval.value, Some(assay.interval.unit.as_str()))
        .unwrap_or(1.0);
    let mut steps = Vec::new();
    let (prepare, publish) = prepare_analysis(
        "analysis/killing-engagement/prepare",
        assay.type_,
        &workspace,
        &mapping,
        generation,
    );
    let prepare_id = prepare.step_id().to_string();
    steps.push(prepare);

    let mut count_ids = Vec::new();
    let count_weight = scheduler.capacity();
    for position in mapping.positions() {
        let step_mapping = Arc::new(mapping.for_position(position));
        let step_workspace = workspace.clone();
        let step = StepSpec::new(
            format!("analysis/killing-engagement/count/Pos{position}"),
            count_weight,
            move |context| {
                let step_workspace = step_workspace.clone();
                let step_mapping = step_mapping.clone();
                async move {
                    context.checkpoint()?;
                    let outcome = tokio::task::spawn_blocking(move || {
                        killing_engagement::run_position(
                            &step_workspace,
                            &step_mapping,
                            position,
                            interval,
                        )
                    })
                    .await
                    .map_err(|error| {
                        StepFailure::new("analysis_worker_failed", error.to_string())
                    })?;
                    outcome
                        .map_err(|message| StepFailure::new("analysis_stage_failed", message))?;
                    context.checkpoint()
                }
            },
        )
        .with_dependencies([prepare_id.clone()]);
        count_ids.push(step.step_id().to_string());
        steps.push(step);
    }

    let apply_exclusions = apply_exclusions_step(
        "analysis/killing-engagement",
        assay.type_,
        workspace.clone(),
        Arc::clone(&mapping),
        count_ids,
    );
    let apply_exclusions_id = apply_exclusions.step_id().to_string();
    steps.push(apply_exclusions);

    let plot_workspace = workspace.clone();
    let summary_mapping = std::sync::Arc::clone(&mapping);
    let plot_mapping = mapping;
    let plot = analysis_step(
        "analysis/killing-engagement/plot-traces",
        vec![apply_exclusions_id],
        Arc::new(move || {
            killing_engagement::run_plot_traces(&plot_workspace, &plot_mapping, interval)
        }),
    );
    let plot_id = plot.step_id().to_string();
    steps.push(plot);

    let summary_workspace = workspace.clone();
    steps.push(analysis_step(
        "analysis/killing-engagement/finalize",
        vec![plot_id],
        Arc::new(move || {
            killing_engagement::write_summary(&summary_workspace, &summary_mapping)?;
            publish()
        }),
    ));
    scheduler.submit(TaskSpec::new(
        "analysis/killing-engagement",
        workspace.to_string_lossy(),
        true,
        steps,
    ))
}

fn build_binding_task(
    scheduler: &TaskScheduler,
    workspace: PathBuf,
    assay: AssayJsonFile,
    generation: &str,
) -> Result<TaskDetailV1, SchedulerError> {
    use lisca::analysis::{
        assays::binding,
        sample::{build_sample_mapping, parse_interval_minutes},
    };

    let mapping = match build_sample_mapping(&assay) {
        Ok(mapping) => Arc::new(mapping),
        Err(message) => {
            let step = analysis_step(
                "analysis/lnp-binding/prepare",
                Vec::new(),
                Arc::new(move || Err(message.clone())),
            );
            return scheduler.submit(TaskSpec::new(
                "analysis/lnp-binding",
                workspace.to_string_lossy(),
                true,
                vec![step],
            ));
        }
    };
    let params = match binding::detect_params(assay.analysis.as_ref()) {
        Ok(params) => params,
        Err(message) => {
            let step = analysis_step(
                "analysis/lnp-binding/prepare",
                Vec::new(),
                Arc::new(move || Err(message.clone())),
            );
            return scheduler.submit(TaskSpec::new(
                "analysis/lnp-binding",
                workspace.to_string_lossy(),
                true,
                vec![step],
            ));
        }
    };
    let interval =
        match parse_interval_minutes(assay.interval.value, Some(assay.interval.unit.as_str())) {
            Some(interval) => interval,
            None => {
                let step = analysis_step(
                    "analysis/lnp-binding/prepare",
                    Vec::new(),
                    Arc::new(|| Err("invalid interval.value/unit in assay.json".to_string())),
                );
                return scheduler.submit(TaskSpec::new(
                    "analysis/lnp-binding",
                    workspace.to_string_lossy(),
                    true,
                    vec![step],
                ));
            }
        };
    let mut steps = Vec::new();
    let (prepare, publish) = prepare_analysis(
        "analysis/lnp-binding/prepare",
        assay.type_,
        &workspace,
        &mapping,
        generation,
    );
    let prepare_id = prepare.step_id().to_string();
    steps.push(prepare);

    let mut detect_ids = Vec::new();
    let detect_weight = scheduler.capacity();
    for position in mapping.positions() {
        let step_mapping = Arc::new(mapping.for_position(position));
        let step_workspace = workspace.clone();
        let step = StepSpec::new(
            format!("analysis/lnp-binding/detect/Pos{position}"),
            detect_weight,
            move |context| {
                let step_workspace = step_workspace.clone();
                let step_mapping = step_mapping.clone();
                async move {
                    context.checkpoint()?;
                    let outcome = tokio::task::spawn_blocking(move || {
                        binding::run_position(
                            &step_workspace,
                            &step_mapping,
                            position,
                            interval,
                            params,
                        )
                    })
                    .await
                    .map_err(|error| {
                        StepFailure::new("analysis_worker_failed", error.to_string())
                    })?;
                    outcome
                        .map_err(|message| StepFailure::new("analysis_stage_failed", message))?;
                    context.checkpoint()
                }
            },
        )
        .with_dependencies([prepare_id.clone()]);
        detect_ids.push(step.step_id().to_string());
        steps.push(step);
    }

    let apply_exclusions = apply_exclusions_step(
        "analysis/lnp-binding",
        assay.type_,
        workspace.clone(),
        Arc::clone(&mapping),
        detect_ids,
    );
    let apply_exclusions_id = apply_exclusions.step_id().to_string();
    steps.push(apply_exclusions);

    let plot_workspace = workspace.clone();
    let summary_mapping = std::sync::Arc::clone(&mapping);
    let plot_mapping = mapping;
    let plot = analysis_step(
        "analysis/lnp-binding/plot-traces",
        vec![apply_exclusions_id],
        Arc::new(move || binding::run_plot_traces(&plot_workspace, &plot_mapping, interval)),
    );
    let plot_id = plot.step_id().to_string();
    steps.push(plot);

    let summary_workspace = workspace.clone();
    steps.push(analysis_step(
        "analysis/lnp-binding/finalize",
        vec![plot_id],
        Arc::new(move || {
            binding::write_summary(&summary_workspace, &summary_mapping)?;
            publish()
        }),
    ));
    scheduler.submit(TaskSpec::new(
        "analysis/lnp-binding",
        workspace.to_string_lossy(),
        true,
        steps,
    ))
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        path::PathBuf,
        time::{Duration, SystemTime, UNIX_EPOCH},
    };

    use lisca::domain::AssayType;

    use super::*;
    use crate::scheduler::{SchedulerConfig, TaskScheduler};

    fn scheduler() -> TaskScheduler {
        TaskScheduler::new(SchedulerConfig {
            capacity: 2,
            history_cap: 20,
        })
        .expect("scheduler")
    }

    fn test_workspace(assay_id: AssayType) -> PathBuf {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let counter = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock should be after the Unix epoch")
            .as_nanos();
        let workspace = std::env::temp_dir().join(format!(
            "lisca-runtime-test-assay-{}-{nonce}-{counter}",
            std::process::id()
        ));
        fs::create_dir_all(&workspace).expect("test workspace should be created");

        let assay = format!(
            r#"{{
                "type": "{assay_id}",
                "name": "Unsupported assay",
                "workspace": {{ "path": "" }},
                "data": {{ "type": "folder", "path": "", "template": {{ "subfolder": "", "filename": "" }} }},
                "interval": {{ "value": 1.0, "unit": "minute" }},
                "samples": []
            }}"#
        );
        fs::write(workspace.join("assay.json"), assay).expect("assay fixture should be written");
        workspace
    }

    fn graph_workspace(assay_id: AssayType) -> PathBuf {
        let workspace = test_workspace(assay_id);
        let assay = format!(
            r#"{{
                "type": "{assay_id}",
                "name": "Graph fixture",
                "workspace": {{ "path": "" }},
                "data": {{ "type": "folder", "path": "", "template": {{ "subfolder": "", "filename": "" }} }},
                "interval": {{ "value": 1.0, "unit": "minute" }},
                "samples": [{{
                    "name": "sample",
                    "positions": "0,1"
                }}],
                "analysis": {{
                    "channels": {{ "segmentation": 0, "signal": [1] }}
                }}
            }}"#
        );
        fs::write(workspace.join("assay.json"), assay).unwrap();
        workspace
    }

    async fn wait_for_terminal_progress(
        analysis: &AnalysisTasks,
        scheduler: &TaskScheduler,
        request_id: &str,
    ) -> AnalysisProgressV1 {
        for _ in 0..100 {
            let progress = analysis
                .progress(scheduler, request_id)
                .expect("analysis task state should not be poisoned")
                .expect("analysis task should exist");
            if progress.status == AnalysisStatusV1::Error {
                return progress;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("analysis did not reach an error state");
    }

    #[tokio::test]
    async fn binding_prepare_fails_when_the_sample_list_is_empty() {
        let scheduler = scheduler();
        let analysis = AnalysisTasks::new();
        let workspace = test_workspace(AssayType::LnpBinding);
        let request_id = "binding-empty-samples";
        let assay = load_assay_json(&workspace).expect("assay");
        analysis
            .start(
                &scheduler,
                &AnalysisStartRequestV1 {
                    request_id: request_id.to_string(),
                    workspace_path: workspace.to_string_lossy().into_owned(),
                },
                assay,
            )
            .expect("analysis request should be accepted");

        let progress = wait_for_terminal_progress(&analysis, &scheduler, request_id).await;
        let error = progress.error.expect("analysis error should be visible");
        assert!(
            error.contains("no samples") || error.contains("sample"),
            "{error}"
        );

        fs::remove_dir_all(workspace).expect("test workspace should be removed");
    }

    #[tokio::test]
    async fn binding_prepare_fails_when_the_interval_is_invalid() {
        let scheduler = scheduler();
        let analysis = AnalysisTasks::new();
        let workspace = graph_workspace(AssayType::LnpBinding);
        let assay = r#"{
                "type": "lnp-binding",
                "name": "Graph fixture",
                "workspace": { "path": "" },
                "data": { "type": "folder", "path": "", "template": { "subfolder": "", "filename": "" } },
                "interval": { "value": 0, "unit": "minute" },
                "samples": [{
                    "name": "sample",
                    "positions": "0,1"
                }],
                "analysis": {
                    "channels": { "segmentation": 0, "signal": [1] }
                }
            }"#;
        fs::write(workspace.join("assay.json"), assay).unwrap();
        let request_id = "binding-invalid-interval";
        let assay = load_assay_json(&workspace).expect("assay");
        analysis
            .start(
                &scheduler,
                &AnalysisStartRequestV1 {
                    request_id: request_id.to_string(),
                    workspace_path: workspace.to_string_lossy().into_owned(),
                },
                assay,
            )
            .expect("analysis request should be accepted");

        let progress = wait_for_terminal_progress(&analysis, &scheduler, request_id).await;
        let error = progress.error.expect("analysis error should be visible");
        assert!(error.contains("interval"), "{error}");

        fs::remove_dir_all(workspace).expect("test workspace should be removed");
    }

    #[tokio::test]
    async fn assay_tasks_expose_real_fan_out_and_fan_in_graphs() {
        for assay_id in [
            AssayType::Transfection,
            AssayType::KillingDeathReporter,
            AssayType::KillingEngagement,
            AssayType::LnpBinding,
        ] {
            let scheduler = scheduler();
            let workspace = graph_workspace(assay_id);
            let assay = load_assay_json(&workspace).unwrap();
            let detail =
                build_analysis_task(&scheduler, workspace.clone(), assay, "graph-fixture").unwrap();
            let prefix = match assay_id {
                AssayType::Transfection => "analysis/transfection",
                AssayType::KillingDeathReporter => "analysis/killing",
                AssayType::KillingEngagement => "analysis/killing-engagement",
                AssayType::LnpBinding => "analysis/lnp-binding",
            };
            let position_step_count = detail
                .steps
                .iter()
                .filter(|step| {
                    step.step_kind.starts_with(&format!("{prefix}/segment/Pos"))
                        || (assay_id == AssayType::KillingDeathReporter
                            && step.step_kind.starts_with(&format!("{prefix}/traces/Pos")))
                        || step.step_kind.starts_with(&format!("{prefix}/count/Pos"))
                        || step.step_kind.starts_with(&format!("{prefix}/detect/Pos"))
                })
                .count();
            assert_eq!(position_step_count, 2);
            let fan_in = detail
                .steps
                .iter()
                .find(|step| {
                    step.step_kind == "analysis/transfection/auc"
                        || step.step_kind == "analysis/killing/plot-traces"
                        || step.step_kind == "analysis/killing-engagement/plot-traces"
                        || step.step_kind == "analysis/lnp-binding/plot-traces"
                })
                .unwrap();
            // Every summary/plot fan-in sits behind the one exclusion gate,
            // which itself fans in on the two per-Position measurement steps.
            let apply = detail
                .steps
                .iter()
                .find(|step| step.step_kind.ends_with("/apply-exclusions"))
                .unwrap();
            assert_eq!(fan_in.dependencies, vec![apply.step_id.clone()]);
            assert_eq!(apply.dependencies.len(), 2);
            if assay_id == AssayType::KillingDeathReporter {
                assert!(detail.steps.iter().all(|step| {
                    !step.step_kind.contains("predict") && !step.step_kind.contains("clean")
                }));
            }
            if assay_id == AssayType::Transfection {
                for position in [0, 1] {
                    let segment = detail
                        .steps
                        .iter()
                        .find(|step| step.step_kind == format!("{prefix}/segment/Pos{position}"))
                        .unwrap();
                    let traces = detail
                        .steps
                        .iter()
                        .find(|step| step.step_kind == format!("{prefix}/traces/Pos{position}"))
                        .unwrap();
                    assert_eq!(traces.dependencies, vec![segment.step_id.clone()]);
                }
            }
            assert!(detail
                .steps
                .iter()
                .any(|step| step.step_kind.ends_with("/finalize")));
            let _ = scheduler.cancel_task(&detail.task.task_id);
            fs::remove_dir_all(workspace).unwrap();
        }
    }

    #[test]
    fn load_assay_json_migrates_samples_keyed_by_slide_channel() {
        let workspace = test_workspace(AssayType::Transfection);
        fs::write(
            workspace.join("assay.json"),
            r#"{
                "type": "transfection",
                "name": "Old fixture",
                "workspace": { "path": "" },
                "data": { "type": "nd2", "path": "" },
                "interval": { "value": 1.0, "unit": "minute" },
                "samples": [{ "slideChannel": 2, "name": "", "positions": "0" }],
                "analysis": {
                    "channels": { "mask": 0, "signal": [1] },
                    "sampleChannels": [{ "slideChannel": 2, "mask": 1, "signal": [1] }]
                }
            }"#,
        )
        .unwrap();

        let assay = load_assay_json(&workspace).unwrap();
        assert_eq!(assay.samples[0].name, "Sample 2");
        let analysis = assay.analysis.unwrap();
        assert_eq!(analysis.channels.unwrap().segmentation, 0);
        assert_eq!(analysis.sample_channels[0].sample, "Sample 2");
        assert_eq!(analysis.sample_channels[0].segmentation, 1);
        fs::remove_dir_all(workspace).unwrap();
    }

    #[tokio::test]
    async fn transfection_skip_segment_measures_the_full_roi_without_masks() {
        let scheduler = scheduler();
        let workspace = graph_workspace(AssayType::Transfection);
        let assay_path = workspace.join("assay.json");
        let mut assay: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&assay_path).unwrap()).unwrap();
        assay["analysis"]["skipSegment"] = serde_json::json!(true);
        fs::write(&assay_path, serde_json::to_string(&assay).unwrap()).unwrap();

        let assay = load_assay_json(&workspace).unwrap();
        let detail =
            build_analysis_task(&scheduler, workspace.clone(), assay, "skip-segment").unwrap();

        assert!(detail
            .steps
            .iter()
            .all(|step| !step.step_kind.contains("/segment/")));
        let prepare = detail
            .steps
            .iter()
            .find(|step| step.step_kind.ends_with("/prepare"))
            .unwrap();
        let traces: Vec<_> = detail
            .steps
            .iter()
            .filter(|step| step.step_kind.contains("/traces/Pos"))
            .collect();
        assert_eq!(traces.len(), 2);
        for step in traces {
            assert_eq!(step.dependencies, vec![prepare.step_id.clone()]);
        }

        let _ = scheduler.cancel_task(&detail.task.task_id);
        fs::remove_dir_all(workspace).unwrap();
    }

    #[tokio::test]
    async fn apply_exclusions_step_drops_the_excluded_roi_on_rerun() {
        let scheduler = scheduler();
        let workspace = graph_workspace(AssayType::Transfection);
        // Simulate a completed measurement pass: the trace CSV a rerun's
        // summary/plot stages will read, plus the persisted exclusion.
        fs::create_dir_all(workspace.join("analysis/Pos0")).unwrap();
        let csv_path = workspace.join("analysis/Pos0/ch1.csv");
        fs::write(&csv_path, "roi,t,corrected\n0,0,1.0\n1,0,9.0\n1,1,9.5\n").unwrap();
        fs::write(
            workspace.join("analysis/excluded-rois.json"),
            r#"{"version":1,"excluded":[{"sample":"sample","pos":0,"roi":1}]}"#,
        )
        .unwrap();
        let assay = load_assay_json(&workspace).unwrap();
        let mapping = Arc::new(
            lisca::analysis::sample::build_sample_mapping(&assay).expect("sample mapping"),
        );
        let step = apply_exclusions_step(
            "analysis/transfection",
            assay.type_,
            workspace.clone(),
            mapping,
            Vec::new(),
        );
        let detail = scheduler
            .submit(TaskSpec::new(
                "analysis/transfection",
                workspace.to_string_lossy(),
                true,
                vec![step],
            ))
            .expect("exclusion task should submit");
        for _ in 0..100 {
            let current = scheduler.task(&detail.task.task_id).expect("task detail");
            if current.task.status.is_terminal() {
                assert_eq!(current.task.status, TaskStatusV1::Completed);
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(
            fs::read_to_string(&csv_path).unwrap(),
            "roi,t,corrected\n0,0,1.0\n",
            "excluded ROI 1 must be gone from the CSV summaries/replots read"
        );
        fs::remove_dir_all(workspace).unwrap();
    }
}
