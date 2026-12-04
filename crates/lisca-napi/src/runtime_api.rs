//! Node-API surface for the shared `lisca-runtime` host.
#![allow(clippy::type_complexity)]
//!
//! Every operation delegates to [`lisca_native::NativeRuntime`]. Starts use
//! `AsyncTask` only to get off the JS thread while the runtime validates
//! planning; the pipeline itself runs on the runtime's one long-lived executor.
//! Progress and task reads are in-memory typed reads. The API-key field is an
//! input only and never appears in an output DTO.

use lisca_native::runtime::{
    AnalysisFileV1, AnalysisProgressV1, AnalysisStageV1, AnalysisStartRequestV1, AnalysisStatusV1,
    BuildReferencesRequestV1, ClassificationV1, ClassifyRequestV1, CropDispositionV1,
    CropOutputFormatV1, CropProgressV1, CropRequestV1, CropSourceV1, CropStartResultV1,
    CropStatusV1, InferenceConfigV1, InferenceHealthV1, InferenceProviderV1, ReferenceSetV1,
    ReferenceSetsQueryV1, StepDetailV1, StepStatusV1, TaskAttentionV1, TaskDetailV1, TaskSummaryV1,
};
use lisca_native::{NativeError, NativeInterface, NativeRuntime};
use napi::bindgen_prelude::AsyncTask;
use napi::Result;
use napi_derive::napi;

use crate::{task as async_task, CallTask};

fn into_js<O, J: From<O>>(value: O) -> J {
    J::from(value)
}

// ---------------------------------------------------------------------------
// Task DTOs
// ---------------------------------------------------------------------------

#[napi(object)]
pub struct StepError {
    pub code: String,
    pub message: String,
}

#[napi(object)]
pub struct StepWorkProgress {
    pub completed: u32,
    pub message: Option<String>,
    pub phase: Option<String>,
    pub total: u32,
    pub unit: String,
    pub updated_at_ms: f64,
}

#[napi(object)]
pub struct StepAttempt {
    pub attempt_id: String,
    pub error: Option<StepError>,
    pub finished_at_ms: Option<f64>,
    pub started_at_ms: Option<f64>,
    pub status: String,
    pub step_id: String,
    pub task_id: String,
}

#[napi(object)]
pub struct StepDependencyBlock {
    pub error: Option<StepError>,
    pub status: String,
    pub step_id: String,
    pub step_kind: String,
}

#[napi(object)]
pub struct StepDetail {
    pub attempts: Vec<StepAttempt>,
    pub blocked_by: Vec<StepDependencyBlock>,
    pub dependencies: Vec<String>,
    pub enqueue_order: f64,
    pub status: String,
    pub step_id: String,
    pub step_kind: String,
    pub task_id: String,
    pub weight: u32,
    pub work_progress: Option<StepWorkProgress>,
    pub workspace_id: String,
}

#[napi(object)]
pub struct TaskProgress {
    pub blocked: u32,
    pub cancellation_requested: u32,
    pub cancelled: u32,
    pub completed: u32,
    pub failed: u32,
    pub queued: u32,
    pub running: u32,
    pub total: u32,
}

#[napi(object)]
pub struct TaskSummary {
    pub active_step_kind: Option<String>,
    pub attention: String,
    pub created_at_ms: f64,
    pub kind: String,
    pub mutating: bool,
    pub progress: TaskProgress,
    pub status: String,
    pub task_id: String,
    pub updated_at_ms: f64,
    pub work_progress: Option<StepWorkProgress>,
    pub workspace_id: String,
    pub workspace_path: String,
}

#[napi(object)]
pub struct TaskDetail {
    pub steps: Vec<StepDetail>,
    pub task: TaskSummary,
}

fn step_error(error: lisca_native::runtime::StepErrorV1) -> StepError {
    StepError {
        code: error.code,
        message: error.message,
    }
}

fn step_status(status: StepStatusV1) -> String {
    status.as_str().to_string()
}

fn task_attention(attention: TaskAttentionV1) -> String {
    match attention {
        TaskAttentionV1::None => "none",
        TaskAttentionV1::Error => "error",
    }
    .to_string()
}

fn work_progress(progress: lisca_native::runtime::StepWorkProgressV1) -> StepWorkProgress {
    StepWorkProgress {
        completed: progress.completed,
        message: progress.message,
        phase: progress.phase,
        total: progress.total,
        unit: progress.unit,
        updated_at_ms: progress.updated_at_ms as f64,
    }
}

impl From<lisca_native::runtime::StepAttemptV1> for StepAttempt {
    fn from(attempt: lisca_native::runtime::StepAttemptV1) -> Self {
        Self {
            attempt_id: attempt.attempt_id,
            error: attempt.error.map(step_error),
            finished_at_ms: attempt.finished_at_ms.map(|value| value as f64),
            started_at_ms: attempt.started_at_ms.map(|value| value as f64),
            status: step_status(attempt.status),
            step_id: attempt.step_id,
            task_id: attempt.task_id,
        }
    }
}

impl From<lisca_native::runtime::StepDependencyBlockV1> for StepDependencyBlock {
    fn from(block: lisca_native::runtime::StepDependencyBlockV1) -> Self {
        Self {
            error: block.error.map(step_error),
            status: step_status(block.status),
            step_id: block.step_id,
            step_kind: block.step_kind,
        }
    }
}

impl From<StepDetailV1> for StepDetail {
    fn from(step: StepDetailV1) -> Self {
        Self {
            attempts: step.attempts.into_iter().map(Into::into).collect(),
            blocked_by: step.blocked_by.into_iter().map(Into::into).collect(),
            dependencies: step.dependencies,
            enqueue_order: step.enqueue_order as f64,
            status: step_status(step.status),
            step_id: step.step_id,
            step_kind: step.step_kind,
            task_id: step.task_id,
            weight: step.weight,
            work_progress: step.work_progress.map(work_progress),
            workspace_id: step.workspace_id,
        }
    }
}

impl From<lisca_native::runtime::TaskProgressV1> for TaskProgress {
    fn from(progress: lisca_native::runtime::TaskProgressV1) -> Self {
        Self {
            blocked: progress.blocked,
            cancellation_requested: progress.cancellation_requested,
            cancelled: progress.cancelled,
            completed: progress.completed,
            failed: progress.failed,
            queued: progress.queued,
            running: progress.running,
            total: progress.total,
        }
    }
}

impl From<TaskSummaryV1> for TaskSummary {
    fn from(task: TaskSummaryV1) -> Self {
        Self {
            active_step_kind: task.active_step_kind,
            attention: task_attention(task.attention),
            created_at_ms: task.created_at_ms as f64,
            kind: task.kind,
            mutating: task.mutating,
            progress: task.progress.into(),
            status: task.status.as_str().to_string(),
            task_id: task.task_id,
            updated_at_ms: task.updated_at_ms as f64,
            work_progress: task.work_progress.map(work_progress),
            workspace_id: task.workspace_id,
            workspace_path: task.workspace_path,
        }
    }
}

impl From<TaskDetailV1> for TaskDetail {
    fn from(detail: TaskDetailV1) -> Self {
        Self {
            steps: detail.steps.into_iter().map(Into::into).collect(),
            task: detail.task.into(),
        }
    }
}

// ---------------------------------------------------------------------------
// Crop DTOs
// ---------------------------------------------------------------------------

#[napi(object)]
pub struct CropSource {
    pub kind: String,
    pub path: String,
    pub subfolder_template: Option<String>,
    pub filename_template: Option<String>,
}

impl TryFrom<CropSource> for CropSourceV1 {
    type Error = NativeError;

    fn try_from(source: CropSource) -> std::result::Result<Self, Self::Error> {
        if source.path.trim().is_empty() {
            return Err(NativeError::invalid_input(
                "crop source path must be non-empty",
            ));
        }
        match source.kind.trim() {
            "folder" => {
                let filename = source.filename_template.unwrap_or_default();
                if filename.trim().is_empty() {
                    return Err(NativeError::invalid_input(
                        "folder crop sources need filenameTemplate",
                    ));
                }
                Ok(CropSourceV1::Folder {
                    path: source.path,
                    subfolder_template: source.subfolder_template.unwrap_or_default(),
                    filename_template: filename,
                })
            }
            "nd2" => Ok(CropSourceV1::Nd2 { path: source.path }),
            "czi" => Ok(CropSourceV1::Czi { path: source.path }),
            other => Err(NativeError::invalid_input(format!(
                "unknown crop source kind {other:?}; use folder, nd2, or czi"
            ))),
        }
    }
}

#[napi(object)]
pub struct CropRequest {
    pub output_format: Option<String>,
    pub overwrite: bool,
    /// JS numbers carried as `f64` and validated as integers.
    pub positions: Vec<f64>,
    pub request_id: String,
    pub source: CropSource,
    pub workspace_path: String,
}

impl TryFrom<CropRequest> for CropRequestV1 {
    type Error = NativeError;

    fn try_from(request: CropRequest) -> std::result::Result<Self, Self::Error> {
        let output_format = match request.output_format.as_deref().map(str::trim) {
            None | Some("") => None,
            Some("tiff") => Some(CropOutputFormatV1::Tiff),
            Some(other) => {
                return Err(NativeError::invalid_input(format!(
                    "unknown crop output format {other:?}; use tiff"
                )))
            }
        };
        Ok(Self {
            output_format,
            overwrite: request.overwrite,
            positions: crate::integral_u32_list("positions", request.positions)?,
            request_id: request.request_id,
            source: request.source.try_into()?,
            workspace_path: request.workspace_path,
        })
    }
}

#[napi(object)]
pub struct CropStartResult {
    pub disposition: String,
    pub request_id: String,
    pub status: String,
}

impl From<CropStartResultV1> for CropStartResult {
    fn from(result: CropStartResultV1) -> Self {
        Self {
            disposition: crop_disposition(result.disposition),
            request_id: result.request_id,
            status: crop_status(result.status),
        }
    }
}

#[napi(object)]
pub struct CropProgress {
    pub completed_positions: u32,
    pub completed_rois: u32,
    pub error: Option<String>,
    pub message: Option<String>,
    pub position: Option<u32>,
    pub request_id: String,
    pub skipped_positions: Vec<u32>,
    pub status: String,
    pub total_positions: u32,
    pub total_rois: u32,
}

impl From<CropProgressV1> for CropProgress {
    fn from(progress: CropProgressV1) -> Self {
        Self {
            completed_positions: progress.completed_positions,
            completed_rois: progress.completed_rois,
            error: progress.error,
            message: progress.message,
            position: progress.position,
            request_id: progress.request_id,
            skipped_positions: progress.skipped_positions,
            status: crop_status(progress.status),
            total_positions: progress.total_positions,
            total_rois: progress.total_rois,
        }
    }
}

fn crop_disposition(disposition: CropDispositionV1) -> String {
    match disposition {
        CropDispositionV1::Started => "started",
        CropDispositionV1::Attached => "attached",
    }
    .to_string()
}

fn crop_status(status: CropStatusV1) -> String {
    match status {
        CropStatusV1::Queued => "queued",
        CropStatusV1::Running => "running",
        CropStatusV1::Completed => "completed",
        CropStatusV1::Cancelled => "cancelled",
        CropStatusV1::Error => "error",
    }
    .to_string()
}

// ---------------------------------------------------------------------------
// Analysis DTOs
// ---------------------------------------------------------------------------

#[napi(object)]
pub struct AnalysisStartRequest {
    pub request_id: String,
    pub workspace_path: String,
}

impl From<AnalysisStartRequest> for AnalysisStartRequestV1 {
    fn from(request: AnalysisStartRequest) -> Self {
        Self {
            request_id: request.request_id,
            workspace_path: request.workspace_path,
        }
    }
}

#[napi(object)]
pub struct AnalysisFile {
    pub csv: String,
    pub file_name: String,
    pub kind: String,
    pub path: String,
}

impl From<AnalysisFileV1> for AnalysisFile {
    fn from(file: AnalysisFileV1) -> Self {
        Self {
            csv: file.csv,
            file_name: file.file_name,
            kind: file.kind,
            path: file.path,
        }
    }
}

#[napi(object)]
pub struct AnalysisProgress {
    pub error: Option<String>,
    pub message: Option<String>,
    pub progress: f64,
    pub request_id: String,
    pub result_files: Vec<AnalysisFile>,
    pub stage: String,
    pub status: String,
}

impl From<AnalysisProgressV1> for AnalysisProgress {
    fn from(progress: AnalysisProgressV1) -> Self {
        Self {
            error: progress.error,
            message: progress.message,
            progress: progress.progress,
            request_id: progress.request_id,
            result_files: progress.result_files.into_iter().map(Into::into).collect(),
            stage: analysis_stage(progress.stage),
            status: analysis_status(progress.status),
        }
    }
}

fn analysis_stage(stage: AnalysisStageV1) -> String {
    match stage {
        AnalysisStageV1::Queued => "queued",
        AnalysisStageV1::Preparing => "preparing",
        AnalysisStageV1::Segment => "segment",
        AnalysisStageV1::Traces => "traces",
        AnalysisStageV1::Auc => "auc",
        AnalysisStageV1::Fit => "fit",
        AnalysisStageV1::Completed => "completed",
    }
    .to_string()
}

fn analysis_status(status: AnalysisStatusV1) -> String {
    match status {
        AnalysisStatusV1::Queued => "queued",
        AnalysisStatusV1::Running => "running",
        AnalysisStatusV1::Completed => "completed",
        AnalysisStatusV1::Error => "error",
    }
    .to_string()
}

// ---------------------------------------------------------------------------
// Inference DTOs
// ---------------------------------------------------------------------------

#[napi(object)]
pub struct InferenceConfig {
    /// Input only. `None` keeps the current key; `""` clears it.
    pub api_key: Option<String>,
    pub provider: Option<String>,
}

impl TryFrom<InferenceConfig> for InferenceConfigV1 {
    type Error = NativeError;

    fn try_from(config: InferenceConfig) -> std::result::Result<Self, Self::Error> {
        let provider = match config.provider.as_deref().map(str::trim) {
            None | Some("") => None,
            Some(value) => Some(InferenceProviderV1::parse(value).ok_or_else(|| {
                NativeError::invalid_input(format!(
                    "unknown inference provider {value:?}; use openrouter or ollama"
                ))
            })?),
        };
        Ok(Self {
            api_key: config.api_key,
            provider,
        })
    }
}

#[napi(object)]
pub struct InferenceHealth {
    pub api_version: u32,
    pub batch_size: u32,
    pub cache_cap: u32,
    pub configured: bool,
    pub dimensions: u32,
    pub model_id: String,
    pub provider: String,
    pub revision: String,
}

impl From<InferenceHealthV1> for InferenceHealth {
    fn from(health: InferenceHealthV1) -> Self {
        Self {
            api_version: health.api_version,
            batch_size: health.batch_size,
            cache_cap: health.cache_cap,
            configured: health.configured,
            dimensions: health.dimensions,
            model_id: health.model_id,
            provider: provider_name(health.provider),
            revision: health.revision,
        }
    }
}

fn provider_name(provider: InferenceProviderV1) -> String {
    match provider {
        InferenceProviderV1::OpenRouter => "openrouter",
        InferenceProviderV1::Ollama => "ollama",
    }
    .to_string()
}

#[napi(object)]
pub struct ReferenceSetsQuery {
    pub workspace_path: String,
}

impl From<ReferenceSetsQuery> for ReferenceSetsQueryV1 {
    fn from(query: ReferenceSetsQuery) -> Self {
        Self {
            workspace_path: query.workspace_path,
        }
    }
}

#[napi(object)]
pub struct BuildReferencesRequest {
    pub name: String,
    pub workspace_path: String,
}

impl From<BuildReferencesRequest> for BuildReferencesRequestV1 {
    fn from(request: BuildReferencesRequest) -> Self {
        Self {
            name: request.name,
            workspace_path: request.workspace_path,
        }
    }
}

#[napi(object)]
pub struct ClassifyRequest {
    /// JS number carried as `f64` and validated as an integer.
    pub limit: f64,
    pub name: String,
    /// JS numbers carried as `f64` and validated as integers.
    pub positions: Vec<f64>,
    pub workspace_path: String,
}

impl TryFrom<ClassifyRequest> for ClassifyRequestV1 {
    type Error = NativeError;

    fn try_from(request: ClassifyRequest) -> std::result::Result<Self, Self::Error> {
        Ok(Self {
            limit: crate::integral_u32("limit", request.limit)?,
            name: request.name,
            positions: crate::integral_u32_list("positions", request.positions)?,
            workspace_path: request.workspace_path,
        })
    }
}

#[napi(object)]
pub struct LabelCount {
    pub count: u32,
    pub label: String,
}

#[napi(object)]
pub struct ReferenceSet {
    pub count: u32,
    pub encoder_id: String,
    pub labels: Vec<LabelCount>,
    pub model_id: String,
    pub name: String,
    pub revision: String,
}

impl From<ReferenceSetV1> for ReferenceSet {
    fn from(set: ReferenceSetV1) -> Self {
        Self {
            count: set.count,
            encoder_id: set.encoder_id,
            labels: set
                .labels
                .into_iter()
                .map(|label| LabelCount {
                    count: label.count,
                    label: label.label,
                })
                .collect(),
            model_id: set.model_id,
            name: set.name,
            revision: set.revision,
        }
    }
}

#[napi(object)]
pub struct Classification {
    pub channel: u32,
    pub label_id: String,
    pub pos: u32,
    pub roi: u32,
    pub support: f64,
    pub time: u32,
    pub z: u32,
}

impl From<ClassificationV1> for Classification {
    fn from(classification: ClassificationV1) -> Self {
        Self {
            channel: classification.channel,
            label_id: classification.label_id,
            pos: classification.pos,
            roi: classification.roi,
            support: classification.support,
            time: classification.time,
            z: classification.z,
        }
    }
}

// ---------------------------------------------------------------------------
// Task runners
// ---------------------------------------------------------------------------

fn run_list_tasks() -> std::result::Result<Vec<TaskSummaryV1>, NativeError> {
    NativeRuntime::shared().list_tasks()
}

fn run_task(task_id: String) -> std::result::Result<TaskDetailV1, NativeError> {
    NativeRuntime::shared().task(&task_id)
}

fn run_step(step_id: String) -> std::result::Result<StepDetailV1, NativeError> {
    NativeRuntime::shared().step(&step_id)
}

fn run_cancel_task(task_id: String) -> std::result::Result<TaskDetailV1, NativeError> {
    NativeRuntime::shared().cancel_task(&task_id)
}

fn run_dismiss_task(task_id: String) -> std::result::Result<TaskDetailV1, NativeError> {
    NativeRuntime::shared().dismiss_task(&task_id)
}

fn run_cancel_step(step_id: String) -> std::result::Result<TaskDetailV1, NativeError> {
    NativeRuntime::shared().cancel_step(&step_id)
}

fn run_retry_step(step_id: String) -> std::result::Result<TaskDetailV1, NativeError> {
    NativeRuntime::shared().retry_step(&step_id)
}

fn run_start_crop(request: CropRequest) -> std::result::Result<CropStartResultV1, NativeError> {
    NativeRuntime::shared().start_crop(request.try_into()?)
}

fn run_crop_progress(
    request_id: String,
) -> std::result::Result<Option<CropProgressV1>, NativeError> {
    NativeRuntime::shared().crop_progress(&request_id)
}

fn run_crop_latest(
    workspace_path: String,
) -> std::result::Result<Option<CropProgressV1>, NativeError> {
    NativeRuntime::shared().crop_latest(&workspace_path)
}

fn run_cancel_crop(request_id: String) -> std::result::Result<Option<CropProgressV1>, NativeError> {
    NativeRuntime::shared().cancel_crop(&request_id)
}

#[derive(Debug)]
pub struct RetryCropPosition {
    request_id: String,
    position: u32,
}

fn run_retry_crop_position(
    input: RetryCropPosition,
) -> std::result::Result<Option<CropProgressV1>, NativeError> {
    NativeRuntime::shared().retry_crop_position(&input.request_id, input.position)
}

fn run_start_analysis(
    request: AnalysisStartRequest,
) -> std::result::Result<AnalysisProgressV1, NativeError> {
    NativeRuntime::shared().start_analysis(request.into())
}

fn run_analysis_progress(
    request_id: String,
) -> std::result::Result<Option<AnalysisProgressV1>, NativeError> {
    NativeRuntime::shared().analysis_progress(&request_id)
}

fn run_analysis_latest(
    workspace_path: String,
) -> std::result::Result<Option<AnalysisProgressV1>, NativeError> {
    NativeRuntime::shared().analysis_latest(&workspace_path)
}

fn run_analysis_results(
    workspace_path: String,
) -> std::result::Result<Option<AnalysisProgressV1>, NativeError> {
    NativeRuntime::shared().analysis_results(&workspace_path)
}

fn run_analysis_manifest(
    workspace_path: String,
) -> std::result::Result<Vec<AnalysisFileV1>, NativeError> {
    NativeRuntime::shared().analysis_run_manifest(&workspace_path)
}

fn run_cancel_analysis(
    request_id: String,
) -> std::result::Result<Option<AnalysisProgressV1>, NativeError> {
    NativeRuntime::shared().cancel_analysis(&request_id)
}

fn run_inference_health() -> std::result::Result<InferenceHealthV1, NativeError> {
    NativeRuntime::shared().inference_health()
}

fn run_configure_inference(
    config: InferenceConfig,
) -> std::result::Result<InferenceHealthV1, NativeError> {
    NativeRuntime::shared().configure_inference(config.try_into()?)
}

fn run_list_reference_sets(
    query: ReferenceSetsQuery,
) -> std::result::Result<Vec<ReferenceSetV1>, NativeError> {
    NativeRuntime::shared().list_reference_sets(query.into())
}

fn run_build_references(
    request: BuildReferencesRequest,
) -> std::result::Result<ReferenceSetV1, NativeError> {
    NativeRuntime::shared().build_references(request.into())
}

fn run_classify(
    request: ClassifyRequest,
) -> std::result::Result<Vec<ClassificationV1>, NativeError> {
    NativeRuntime::shared().classify(request.try_into()?)
}

// ---------------------------------------------------------------------------
// NAPI functions
// ---------------------------------------------------------------------------

#[napi(ts_return_type = "Promise<Array<TaskSummary>>")]
pub fn list_tasks() -> Result<AsyncTask<CallTask<(), Vec<TaskSummaryV1>, Vec<TaskSummary>>>> {
    Ok(async_task(
        (),
        |()| run_list_tasks(),
        |tasks| tasks.into_iter().map(Into::into).collect(),
    ))
}

#[napi(ts_return_type = "Promise<TaskDetail>")]
pub fn task(task_id: String) -> Result<AsyncTask<CallTask<String, TaskDetailV1, TaskDetail>>> {
    Ok(async_task(task_id, run_task, into_js))
}

#[napi(ts_return_type = "Promise<StepDetail>")]
pub fn step(step_id: String) -> Result<AsyncTask<CallTask<String, StepDetailV1, StepDetail>>> {
    Ok(async_task(step_id, run_step, into_js))
}

#[napi(ts_return_type = "Promise<TaskDetail>")]
pub fn cancel_task(
    task_id: String,
) -> Result<AsyncTask<CallTask<String, TaskDetailV1, TaskDetail>>> {
    Ok(async_task(task_id, run_cancel_task, into_js))
}

#[napi(ts_return_type = "Promise<TaskDetail>")]
pub fn dismiss_task(
    task_id: String,
) -> Result<AsyncTask<CallTask<String, TaskDetailV1, TaskDetail>>> {
    Ok(async_task(task_id, run_dismiss_task, into_js))
}

#[napi(ts_return_type = "Promise<TaskDetail>")]
pub fn cancel_step(
    step_id: String,
) -> Result<AsyncTask<CallTask<String, TaskDetailV1, TaskDetail>>> {
    Ok(async_task(step_id, run_cancel_step, into_js))
}

#[napi(ts_return_type = "Promise<TaskDetail>")]
pub fn retry_step(
    step_id: String,
) -> Result<AsyncTask<CallTask<String, TaskDetailV1, TaskDetail>>> {
    Ok(async_task(step_id, run_retry_step, into_js))
}

#[napi(ts_return_type = "Promise<CropStartResult>")]
pub fn start_crop(
    input: CropRequest,
) -> Result<AsyncTask<CallTask<CropRequest, CropStartResultV1, CropStartResult>>> {
    Ok(async_task(input, run_start_crop, into_js))
}

#[napi(ts_return_type = "Promise<CropProgress | null>")]
pub fn crop_progress(
    request_id: String,
) -> Result<AsyncTask<CallTask<String, Option<CropProgressV1>, Option<CropProgress>>>> {
    Ok(async_task(request_id, run_crop_progress, |value| {
        value.map(Into::into)
    }))
}

#[napi(ts_return_type = "Promise<CropProgress | null>")]
pub fn crop_latest(
    workspace_path: String,
) -> Result<AsyncTask<CallTask<String, Option<CropProgressV1>, Option<CropProgress>>>> {
    Ok(async_task(workspace_path, run_crop_latest, |value| {
        value.map(Into::into)
    }))
}

#[napi(ts_return_type = "Promise<CropProgress | null>")]
pub fn cancel_crop(
    request_id: String,
) -> Result<AsyncTask<CallTask<String, Option<CropProgressV1>, Option<CropProgress>>>> {
    Ok(async_task(request_id, run_cancel_crop, |value| {
        value.map(Into::into)
    }))
}

#[napi(object)]
pub struct RetryCropPositionInput {
    pub request_id: String,
    /// JS number carried as `f64` and validated as an integer.
    pub position: f64,
}

impl TryFrom<RetryCropPositionInput> for RetryCropPosition {
    type Error = NativeError;

    fn try_from(input: RetryCropPositionInput) -> std::result::Result<Self, Self::Error> {
        Ok(Self {
            request_id: input.request_id,
            position: crate::integral_u32("position", input.position)?,
        })
    }
}

#[napi(ts_return_type = "Promise<CropProgress | null>")]
pub fn retry_crop_position(
    input: RetryCropPositionInput,
) -> Result<AsyncTask<CallTask<RetryCropPosition, Option<CropProgressV1>, Option<CropProgress>>>> {
    Ok(async_task(
        input.try_into().map_err(crate::to_napi_error)?,
        run_retry_crop_position,
        |value| value.map(Into::into),
    ))
}

#[napi(ts_return_type = "Promise<AnalysisProgress>")]
pub fn start_analysis(
    input: AnalysisStartRequest,
) -> Result<AsyncTask<CallTask<AnalysisStartRequest, AnalysisProgressV1, AnalysisProgress>>> {
    Ok(async_task(input, run_start_analysis, into_js))
}

#[napi(ts_return_type = "Promise<AnalysisProgress | null>")]
pub fn analysis_progress(
    request_id: String,
) -> Result<AsyncTask<CallTask<String, Option<AnalysisProgressV1>, Option<AnalysisProgress>>>> {
    Ok(async_task(request_id, run_analysis_progress, |value| {
        value.map(Into::into)
    }))
}

#[napi(ts_return_type = "Promise<AnalysisProgress | null>")]
pub fn analysis_latest(
    workspace_path: String,
) -> Result<AsyncTask<CallTask<String, Option<AnalysisProgressV1>, Option<AnalysisProgress>>>> {
    Ok(async_task(workspace_path, run_analysis_latest, |value| {
        value.map(Into::into)
    }))
}

#[napi(ts_return_type = "Promise<AnalysisProgress | null>")]
pub fn analysis_results(
    workspace_path: String,
) -> Result<AsyncTask<CallTask<String, Option<AnalysisProgressV1>, Option<AnalysisProgress>>>> {
    Ok(async_task(workspace_path, run_analysis_results, |value| {
        value.map(Into::into)
    }))
}

#[napi(ts_return_type = "Promise<Array<AnalysisFile>>")]
pub fn analysis_manifest(
    workspace_path: String,
) -> Result<AsyncTask<CallTask<String, Vec<AnalysisFileV1>, Vec<AnalysisFile>>>> {
    Ok(async_task(workspace_path, run_analysis_manifest, |files| {
        files.into_iter().map(Into::into).collect()
    }))
}

#[napi(ts_return_type = "Promise<AnalysisProgress | null>")]
pub fn cancel_analysis(
    request_id: String,
) -> Result<AsyncTask<CallTask<String, Option<AnalysisProgressV1>, Option<AnalysisProgress>>>> {
    Ok(async_task(request_id, run_cancel_analysis, |value| {
        value.map(Into::into)
    }))
}

#[napi(ts_return_type = "Promise<InferenceHealth>")]
pub fn inference_health() -> Result<AsyncTask<CallTask<(), InferenceHealthV1, InferenceHealth>>> {
    Ok(async_task((), |()| run_inference_health(), into_js))
}

#[napi(ts_return_type = "Promise<InferenceHealth>")]
pub fn configure_inference(
    input: InferenceConfig,
) -> Result<AsyncTask<CallTask<InferenceConfig, InferenceHealthV1, InferenceHealth>>> {
    Ok(async_task(input, run_configure_inference, into_js))
}

#[napi(ts_return_type = "Promise<Array<ReferenceSet>>")]
pub fn list_reference_sets(
    input: ReferenceSetsQuery,
) -> Result<AsyncTask<CallTask<ReferenceSetsQuery, Vec<ReferenceSetV1>, Vec<ReferenceSet>>>> {
    Ok(async_task(input, run_list_reference_sets, |sets| {
        sets.into_iter().map(Into::into).collect()
    }))
}

#[napi(ts_return_type = "Promise<ReferenceSet>")]
pub fn build_references(
    input: BuildReferencesRequest,
) -> Result<AsyncTask<CallTask<BuildReferencesRequest, ReferenceSetV1, ReferenceSet>>> {
    Ok(async_task(input, run_build_references, into_js))
}

#[napi(ts_return_type = "Promise<Array<Classification>>")]
pub fn classify(
    input: ClassifyRequest,
) -> Result<AsyncTask<CallTask<ClassifyRequest, Vec<ClassificationV1>, Vec<Classification>>>> {
    Ok(async_task(input, run_classify, |items| {
        items.into_iter().map(Into::into).collect()
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use lisca_native::NativeErrorCode;

    fn invalid_integers() -> [f64; 6] {
        [
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            0.75,
            -1.0,
            f64::from(u32::MAX) + 1.0,
        ]
    }

    fn crop_source() -> CropSource {
        CropSource {
            kind: "folder".to_string(),
            path: "/source".to_string(),
            subfolder_template: Some("Pos{p}".to_string()),
            filename_template: Some("img_{c}.png".to_string()),
        }
    }

    #[test]
    fn crop_request_rejects_non_integer_positions() {
        for &value in &invalid_integers() {
            let error = CropRequestV1::try_from(CropRequest {
                output_format: None,
                overwrite: true,
                positions: vec![0.0, value],
                request_id: "request".to_string(),
                source: crop_source(),
                workspace_path: "/w".to_string(),
            })
            .expect_err("invalid positions");
            assert_eq!(error.code(), NativeErrorCode::InvalidInput, "pos {value}");
        }
        let dto = CropRequestV1::try_from(CropRequest {
            output_format: Some("tiff".to_string()),
            overwrite: false,
            positions: vec![0.0, 3.0],
            request_id: "request".to_string(),
            source: crop_source(),
            workspace_path: "/w".to_string(),
        })
        .expect("valid request");
        assert_eq!(dto.positions, vec![0, 3]);
    }

    #[test]
    fn retry_crop_position_rejects_non_integer_positions() {
        for &value in &invalid_integers() {
            let error = RetryCropPosition::try_from(RetryCropPositionInput {
                request_id: "request".to_string(),
                position: value,
            })
            .expect_err("invalid position");
            assert_eq!(error.code(), NativeErrorCode::InvalidInput, "pos {value}");
        }
        let dto = RetryCropPosition::try_from(RetryCropPositionInput {
            request_id: "request".to_string(),
            position: 2.0,
        })
        .expect("valid position");
        assert_eq!(dto.position, 2);
    }

    #[test]
    fn classify_rejects_non_integer_limit_and_positions() {
        for &value in &invalid_integers() {
            let error = ClassifyRequestV1::try_from(ClassifyRequest {
                limit: value,
                name: "reference".to_string(),
                positions: Vec::new(),
                workspace_path: "/w".to_string(),
            })
            .expect_err("invalid limit");
            assert_eq!(error.code(), NativeErrorCode::InvalidInput, "limit {value}");

            let error = ClassifyRequestV1::try_from(ClassifyRequest {
                limit: 1.0,
                name: "reference".to_string(),
                positions: vec![value],
                workspace_path: "/w".to_string(),
            })
            .expect_err("invalid positions");
            assert_eq!(
                error.code(),
                NativeErrorCode::InvalidInput,
                "position {value}"
            );
        }
        let dto = ClassifyRequestV1::try_from(ClassifyRequest {
            limit: 5.0,
            name: "reference".to_string(),
            positions: vec![1.0, 2.0],
            workspace_path: "/w".to_string(),
        })
        .expect("valid request");
        assert_eq!(dto.limit, 5);
        assert_eq!(dto.positions, vec![1, 2]);
    }
}
