//! Native, hand-written DTOs for the runtime interface.
//!
//! These are the only types the [`crate::NativeRuntime`] interface exposes for
//! task, crop, analysis, and inference state. They are deliberately not the
//! persisted kernel types in `lisca::domain`: mapping inside the runtime keeps
//! the native/Rune surface stable while the on-disk types evolve. Their
//! `serde` names match the persisted names where they overlap.
//!
//! Bump [`INTERFACE_VERSION`] and add a `V2` type rather than changing a field.

use serde::{Deserialize, Serialize};

/// Version of the runtime DTO surface below.
pub const INTERFACE_VERSION: u32 = 1;

// ---------------------------------------------------------------------------
// Task scheduler
// ---------------------------------------------------------------------------

/// Lifecycle of a whole task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TaskStatusV1 {
    Queued,
    Running,
    PartiallyComplete,
    Completed,
    Failed,
    Cancelled,
    CancellationRequested,
}

impl TaskStatusV1 {
    /// Whether the task can no longer change without a retry.
    pub const fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::PartiallyComplete | Self::Completed | Self::Failed | Self::Cancelled
        )
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::PartiallyComplete => "partially-complete",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::CancellationRequested => "cancellation-requested",
        }
    }
}

/// Lifecycle of one step attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StepStatusV1 {
    Queued,
    Blocked,
    Running,
    Completed,
    Failed,
    Cancelled,
    CancellationRequested,
}

impl StepStatusV1 {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Blocked => "blocked",
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::CancellationRequested => "cancellation-requested",
        }
    }
}

/// Whether a task needs the user's attention.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TaskAttentionV1 {
    None,
    Error,
}

/// One step failure code and message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepErrorV1 {
    pub code: String,
    pub message: String,
}

/// Fine-grained progress reported by a running step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepWorkProgressV1 {
    pub completed: u32,
    pub message: Option<String>,
    pub phase: Option<String>,
    pub total: u32,
    pub unit: String,
    pub updated_at_ms: u64,
}

/// One attempt at a step. Retries append; history is never rewritten.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepAttemptV1 {
    pub attempt_id: String,
    pub error: Option<StepErrorV1>,
    pub finished_at_ms: Option<u64>,
    pub started_at_ms: Option<u64>,
    pub status: StepStatusV1,
    pub step_id: String,
    pub task_id: String,
}

/// A failed or cancelled dependency that keeps a step blocked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepDependencyBlockV1 {
    pub error: Option<StepErrorV1>,
    pub status: StepStatusV1,
    pub step_id: String,
    pub step_kind: String,
}

/// Full state of one step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepDetailV1 {
    pub attempts: Vec<StepAttemptV1>,
    pub blocked_by: Vec<StepDependencyBlockV1>,
    pub dependencies: Vec<String>,
    pub enqueue_order: u64,
    pub status: StepStatusV1,
    pub step_id: String,
    pub step_kind: String,
    pub task_id: String,
    pub weight: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_progress: Option<StepWorkProgressV1>,
    pub workspace_id: String,
}

/// Step counts for a task.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskProgressV1 {
    pub blocked: u32,
    pub cancellation_requested: u32,
    pub cancelled: u32,
    pub completed: u32,
    pub failed: u32,
    pub queued: u32,
    pub running: u32,
    pub total: u32,
}

/// Task list / Task Center row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskSummaryV1 {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_step_kind: Option<String>,
    pub attention: TaskAttentionV1,
    pub created_at_ms: u64,
    pub kind: String,
    pub mutating: bool,
    pub progress: TaskProgressV1,
    pub status: TaskStatusV1,
    pub task_id: String,
    pub updated_at_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_progress: Option<StepWorkProgressV1>,
    pub workspace_id: String,
    pub workspace_path: String,
}

/// A task with every step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskDetailV1 {
    pub steps: Vec<StepDetailV1>,
    pub task: TaskSummaryV1,
}

/// `?taskId=` query for a task.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskDetailQueryV1 {
    pub task_id: String,
}

/// `?stepId=` query for a step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepDetailQueryV1 {
    pub step_id: String,
}

/// Body for `task/cancel` and `task/dismiss`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskCommandRequestV1 {
    pub task_id: String,
}

/// Body for `step/cancel` and `step/retry`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepCommandRequestV1 {
    pub step_id: String,
}

/// Error code for a rejected task command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TaskCommandErrorCodeV1 {
    NotFound,
    InvalidTransition,
}

/// Entity a rejected task command targeted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TaskCommandErrorEntityV1 {
    Task,
    Step,
}

/// Discriminator for the task-command error envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskCommandErrorTagV1 {
    TaskCommandError,
}

/// Typed task-command rejection, wire-compatible with `TaskCommandError`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskCommandErrorV1 {
    pub code: TaskCommandErrorCodeV1,
    pub current_status: Option<String>,
    pub entity: TaskCommandErrorEntityV1,
    pub id: String,
    pub message: String,
    #[serde(rename = "_tag")]
    pub tag: TaskCommandErrorTagV1,
}

impl TaskCommandErrorV1 {
    pub fn new(
        code: TaskCommandErrorCodeV1,
        entity: TaskCommandErrorEntityV1,
        id: impl Into<String>,
        current_status: Option<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            code,
            current_status,
            entity,
            id: id.into(),
            message: message.into(),
            tag: TaskCommandErrorTagV1::TaskCommandError,
        }
    }
}

// ---------------------------------------------------------------------------
// Crop
// ---------------------------------------------------------------------------

/// Where a crop's frame data comes from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum CropSourceV1 {
    Folder {
        path: String,
        subfolder_template: String,
        filename_template: String,
    },
    Nd2 {
        path: String,
    },
    Czi {
        path: String,
    },
}

/// Crop output container.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CropOutputFormatV1 {
    Tiff,
}

/// A request to start (or attach to) an ROI crop.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CropRequestV1 {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_format: Option<CropOutputFormatV1>,
    pub overwrite: bool,
    pub positions: Vec<u32>,
    pub request_id: String,
    pub source: CropSourceV1,
    pub workspace_path: String,
}

/// Crop lifecycle status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CropStatusV1 {
    Queued,
    Running,
    Completed,
    Cancelled,
    Error,
}

impl CropStatusV1 {
    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Cancelled | Self::Error)
    }
}

/// Whether a start created a task or attached to one already running.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CropDispositionV1 {
    Started,
    Attached,
}

/// Immediate result of starting or attaching a crop.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CropStartResultV1 {
    pub disposition: CropDispositionV1,
    pub request_id: String,
    pub status: CropStatusV1,
}

/// Projected crop progress.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CropProgressV1 {
    pub completed_positions: u32,
    pub completed_rois: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub message: Option<String>,
    pub position: Option<u32>,
    pub request_id: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skipped_positions: Vec<u32>,
    pub status: CropStatusV1,
    pub total_positions: u32,
    pub total_rois: u32,
}

/// `?requestId=` query for crop progress.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CropProgressQueryV1 {
    pub request_id: String,
}

/// `?workspacePath=` query for the latest crop.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CropLatestQueryV1 {
    pub workspace_path: String,
}

/// Body for cancelling a crop.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CancelCropRequestV1 {
    pub request_id: String,
}

/// Body for retrying one failed crop position.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RetryCropPositionRequestV1 {
    pub position: u32,
    pub request_id: String,
}

// ---------------------------------------------------------------------------
// Analysis
// ---------------------------------------------------------------------------

/// Analysis lifecycle status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AnalysisStatusV1 {
    Queued,
    Running,
    Completed,
    Error,
}

impl AnalysisStatusV1 {
    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Error)
    }
}

/// Coarse analysis stage used by the progress bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AnalysisStageV1 {
    Queued,
    Preparing,
    Segment,
    Traces,
    Auc,
    Fit,
    Completed,
}

/// One result file produced by an analysis run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalysisFileV1 {
    pub csv: String,
    pub file_name: String,
    pub kind: String,
    pub path: String,
}

/// A request to start analysis on a workspace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalysisStartRequestV1 {
    pub request_id: String,
    pub workspace_path: String,
}

/// Projected analysis progress.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalysisProgressV1 {
    pub error: Option<String>,
    pub message: Option<String>,
    pub progress: f64,
    pub request_id: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub result_files: Vec<AnalysisFileV1>,
    pub stage: AnalysisStageV1,
    pub status: AnalysisStatusV1,
}

/// `?requestId=` query for analysis progress.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalysisProgressQueryV1 {
    pub request_id: String,
}

/// `?workspacePath=` query for latest/results/manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalysisWorkspaceQueryV1 {
    pub workspace_path: String,
}

/// Body for cancelling an analysis run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CancelAnalysisRequestV1 {
    pub request_id: String,
}

// ---------------------------------------------------------------------------
// Label-free inference
// ---------------------------------------------------------------------------

/// Embedding provider for label-free frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InferenceProviderV1 {
    OpenRouter,
    Ollama,
}

impl InferenceProviderV1 {
    /// Parse the same spellings the legacy settings surface accepted.
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "openrouter" | "cloud" => Some(Self::OpenRouter),
            "ollama" | "local" => Some(Self::Ollama),
            _ => None,
        }
    }

    pub const fn model_id(self) -> &'static str {
        match self {
            Self::OpenRouter => "google/gemini-embedding-2",
            Self::Ollama => "embeddinggemma-2:latest",
        }
    }
}

/// Host-scoped inference configuration.
///
/// `api_key: None` keeps the current key; `Some("")` clears it. The type only
/// implements `Deserialize` and a redacting `Debug`, so a key can never be
/// serialized back out or printed by a log line.
#[derive(Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InferenceConfigV1 {
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub provider: Option<InferenceProviderV1>,
}

impl std::fmt::Debug for InferenceConfigV1 {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("InferenceConfigV1")
            .field("api_key", &self.api_key.as_ref().map(|_| "<redacted>"))
            .field("provider", &self.provider)
            .finish()
    }
}

impl InferenceConfigV1 {
    pub fn new(provider: Option<InferenceProviderV1>, api_key: Option<String>) -> Self {
        Self { api_key, provider }
    }

    pub fn with_provider(provider: InferenceProviderV1) -> Self {
        Self {
            api_key: None,
            provider: Some(provider),
        }
    }
}

/// Report of the host's inference configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InferenceHealthV1 {
    pub api_version: u32,
    pub batch_size: u32,
    pub cache_cap: u32,
    pub configured: bool,
    pub dimensions: u32,
    pub model_id: String,
    pub provider: InferenceProviderV1,
    pub revision: String,
}

/// One label count in a reference set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LabelCountV1 {
    pub count: u32,
    pub label: String,
}

/// An immutable reference set built from annotations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReferenceSetV1 {
    pub count: u32,
    pub encoder_id: String,
    pub labels: Vec<LabelCountV1>,
    pub model_id: String,
    pub name: String,
    pub revision: String,
}

/// `?workspacePath=` query for reference sets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReferenceSetsQueryV1 {
    pub workspace_path: String,
}

/// Build a reference set from current annotations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildReferencesRequestV1 {
    pub name: String,
    pub workspace_path: String,
}

/// Classify ROI frames against a reference set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassifyRequestV1 {
    pub limit: u32,
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub positions: Vec<u32>,
    pub workspace_path: String,
}

/// One classified ROI frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassificationV1 {
    pub channel: u32,
    pub label_id: String,
    pub pos: u32,
    pub roi: u32,
    pub support: f64,
    pub time: u32,
    pub z: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_enums_serialize_with_wire_kebab_case() {
        assert_eq!(
            serde_json::to_value(TaskStatusV1::PartiallyComplete).unwrap(),
            serde_json::json!("partially-complete")
        );
        assert_eq!(
            serde_json::to_value(StepStatusV1::CancellationRequested).unwrap(),
            serde_json::json!("cancellation-requested")
        );
        assert_eq!(
            serde_json::to_value(CropStatusV1::Error).unwrap(),
            serde_json::json!("error")
        );
        assert_eq!(
            serde_json::to_value(AnalysisStageV1::Auc).unwrap(),
            serde_json::json!("auc")
        );
    }

    #[test]
    fn task_command_error_matches_the_wire_envelope() {
        let error = TaskCommandErrorV1::new(
            TaskCommandErrorCodeV1::InvalidTransition,
            TaskCommandErrorEntityV1::Step,
            "step-1",
            Some("running".to_string()),
            "cannot retry",
        );
        let value = serde_json::to_value(error).unwrap();
        assert_eq!(value["_tag"], "TaskCommandError");
        assert_eq!(value["code"], "invalid-transition");
        assert_eq!(value["entity"], "step");
        assert_eq!(value["currentStatus"], "running");
    }

    #[test]
    fn inference_config_debug_redacts_the_key() {
        let config = InferenceConfigV1::new(
            Some(InferenceProviderV1::OpenRouter),
            Some("sk-or-v1-secret".to_string()),
        );
        let debug = format!("{config:?}");
        assert!(!debug.contains("sk-or-v1-secret"), "{debug}");
        assert!(debug.contains("<redacted>"), "{debug}");
    }

    #[test]
    fn crop_source_deserializes_from_the_wire_shape() {
        let value = serde_json::json!({
            "kind": "folder",
            "path": "/data",
            "subfolderTemplate": "Pos{p}",
            "filenameTemplate": "img_{t}_{c}_{z}.png"
        });
        let source: CropSourceV1 = serde_json::from_value(value).unwrap();
        assert_eq!(
            source,
            CropSourceV1::Folder {
                path: "/data".to_string(),
                subfolder_template: "Pos{p}".to_string(),
                filename_template: "img_{t}_{c}_{z}.png".to_string(),
            }
        );
    }
}
