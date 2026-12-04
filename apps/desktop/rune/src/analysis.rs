//! Analysis: start/progress, the live task's steps, cancellation, retry, result
//! discovery, and the honest state of label-free inference.
//!
//! All operations call the shared `NativeRuntime` directly. The page never
//! invents a result when the manifest is empty or when label-free inference has
//! no configured provider.

use rune::tok::{space, type_};
use rune::{col, row, text, El, ScrollSpec};

use lisca_native::runtime::{
    AnalysisFileV1, AnalysisProgressV1, AnalysisStageV1, AnalysisStatusV1, InferenceHealthV1,
    TaskDetailV1,
};

use crate::ui::{self, Paint};

#[derive(Default)]
pub struct AnalysisState {
    pub progress: Option<AnalysisProgressV1>,
    pub results: Option<AnalysisProgressV1>,
    pub manifest: Vec<AnalysisFileV1>,
    pub task: Option<TaskDetailV1>,
    pub latest_loaded: bool,
    pub manifest_loaded: bool,
    pub starting: bool,
    pub request_id: Option<String>,
    pub error: Option<String>,
    pub cancel_error: Option<String>,
    pub manifest_error: Option<String>,

    pub start_token: u64,
    pub cancel_token: u64,
    pub latest_token: u64,
    pub results_token: u64,
    pub manifest_token: u64,
    pub health_token: u64,

    pub inference: Option<InferenceHealthV1>,
    pub inference_error: Option<String>,
}

impl AnalysisState {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn active(&self) -> bool {
        self.starting
            || self
                .progress
                .as_ref()
                .map(|progress| {
                    matches!(
                        progress.status,
                        AnalysisStatusV1::Queued | AnalysisStatusV1::Running
                    )
                })
                .unwrap_or(false)
    }

    pub fn accept_start(&mut self, token: u64, progress: AnalysisProgressV1) -> bool {
        if token != self.start_token {
            return false;
        }
        self.starting = false;
        self.error = None;
        self.request_id = Some(progress.request_id.clone());
        self.progress = Some(progress);
        true
    }

    pub fn accept_start_error(&mut self, token: u64, message: String) -> bool {
        if token != self.start_token {
            return false;
        }
        self.starting = false;
        self.error = Some(message);
        true
    }

    pub fn accept_progress(&mut self, progress: AnalysisProgressV1) -> bool {
        if self.request_id.as_deref() != Some(progress.request_id.as_str()) {
            return false;
        }
        let changed = self.progress.as_ref() != Some(&progress);
        self.progress = Some(progress);
        changed
    }

    pub fn accept_cancelled(&mut self, token: u64, progress: Option<AnalysisProgressV1>) -> bool {
        if token != self.cancel_token {
            return false;
        }
        self.cancel_error = None;
        if let Some(progress) = progress {
            self.progress = Some(progress);
        }
        true
    }

    pub fn accept_cancel_error(&mut self, token: u64, message: String) -> bool {
        if token != self.cancel_token {
            return false;
        }
        self.cancel_error = Some(message);
        true
    }

    pub fn accept_latest(&mut self, token: u64, progress: Option<AnalysisProgressV1>) -> bool {
        if token != self.latest_token {
            return false;
        }
        self.latest_loaded = true;
        if self.progress.is_none() {
            if let Some(progress) = &progress {
                self.request_id = Some(progress.request_id.clone());
            }
            self.progress = progress;
        }
        true
    }

    pub fn accept_results(&mut self, token: u64, results: Option<AnalysisProgressV1>) -> bool {
        if token != self.results_token {
            return false;
        }
        self.results = results;
        true
    }

    pub fn accept_manifest(&mut self, token: u64, manifest: Vec<AnalysisFileV1>) -> bool {
        if token != self.manifest_token {
            return false;
        }
        self.manifest_error = None;
        self.manifest_loaded = true;
        self.manifest = manifest;
        true
    }

    pub fn accept_manifest_error(&mut self, token: u64, message: String) -> bool {
        if token != self.manifest_token {
            return false;
        }
        self.manifest_loaded = true;
        self.manifest_error = Some(message);
        true
    }

    pub fn accept_health(&mut self, token: u64, health: Result<InferenceHealthV1, String>) -> bool {
        if token != self.health_token {
            return false;
        }
        match health {
            Ok(health) => {
                self.inference_error = None;
                self.inference = Some(health);
            }
            Err(message) => {
                self.inference = None;
                self.inference_error = Some(message);
            }
        }
        true
    }

    pub fn accept_task(&mut self, task: Option<TaskDetailV1>) -> bool {
        let changed = self.task != task;
        self.task = task;
        changed
    }

    pub fn can_start(&self, workspace: bool) -> bool {
        workspace && !self.active() && !self.starting
    }
}

/// The runtime reports `progress` in `0..=100`. Keep the source value and only
/// clamp for presentation.
pub(crate) fn analysis_percent(value: f64) -> f64 {
    if !value.is_finite() {
        return 0.0;
    }
    value.clamp(0.0, 100.0)
}

/// Bar fraction (`0..=1`) for a runtime percentage.
pub(crate) fn analysis_fraction(value: f64) -> f32 {
    (analysis_percent(value) / 100.0) as f32
}

fn analysis_status(status: AnalysisStatusV1) -> &'static str {
    match status {
        AnalysisStatusV1::Queued => "queued",
        AnalysisStatusV1::Running => "running",
        AnalysisStatusV1::Completed => "completed",
        AnalysisStatusV1::Error => "error",
    }
}

fn analysis_stage(stage: AnalysisStageV1) -> &'static str {
    match stage {
        AnalysisStageV1::Queued => "queued",
        AnalysisStageV1::Preparing => "preparing",
        AnalysisStageV1::Segment => "segment",
        AnalysisStageV1::Traces => "traces",
        AnalysisStageV1::Auc => "AUC",
        AnalysisStageV1::Fit => "fit",
        AnalysisStageV1::Completed => "completed",
    }
}

pub fn view(s: &AnalysisState, p: Paint, workspace: Option<&str>, assay_type: Option<&str>) -> El {
    let Some(workspace) = workspace else {
        return ui::card(p, "analysis-empty")
            .child(ui::heading(p, "Analysis"))
            .child(ui::dim(p, "Open a workspace first."));
    };
    let mut content = col().w_full().gap(space::S3);

    content = content.child(
        ui::card(p, "analysis-run")
            .child(ui::heading(p, "Assay pipeline"))
            .child(ui::field_row(
                p,
                "Workspace",
                format!("{} · {}", workspace, assay_type.unwrap_or("no assay type")),
            ))
            .child(row().w_full().gap(space::S2)
                .child(ui::press_if(
                    s.can_start(true),
                    ui::button(p, "analysis-start", "Start analysis", true, true),
                    |s, _| s.start_analysis(),
                ))
                .child(ui::press_if(
                    s.active(),
                    ui::button(p, "analysis-cancel", "Cancel run", true, false),
                    |s, _| s.cancel_analysis(),
                ))
                .child(ui::press_if(
                    true,
                    ui::button(p, "analysis-refresh-results", "Refresh results", true, false),
                    |s, _| s.refresh_analysis_results(),
                )))
            .child(ui::dim(
                p,
                "The DAG is built and run by the shared runtime host. This page only projects its task and result files; it does not reimplement a stage.",
            )),
    );

    if let Some(progress) = &s.progress {
        content = content.child(
            ui::card(p, "analysis-progress")
                .child(ui::field_row(
                    p,
                    "Status",
                    format!(
                        "{} · {} · {:.0}%",
                        analysis_status(progress.status),
                        analysis_stage(progress.stage),
                        analysis_percent(progress.progress)
                    ),
                ))
                .child(ui::progress_bar(
                    p,
                    "analysis-progress-bar",
                    analysis_fraction(progress.progress),
                ))
                .child(
                    progress
                        .message
                        .clone()
                        .map(|message| ui::status(p, "analysis-message", message))
                        .unwrap_or_else(|| ui::dim(p, "No message from the runtime.")),
                )
                .child(
                    progress
                        .error
                        .clone()
                        .map(|error| ui::error(p, "analysis-progress-error", error))
                        .unwrap_or_else(|| ui::dim(p, "No runtime error.")),
                ),
        );
    }
    if let Some(error) = &s.error {
        content = content.child(ui::error(p, "analysis-error", error.clone()));
    }
    if let Some(error) = &s.cancel_error {
        content = content.child(ui::error(p, "analysis-cancel-error", error.clone()));
    }

    if let Some(task) = &s.task {
        let mut steps = col().w_full().gap(4.0);
        for step in &task.steps {
            let mut line = row()
                .w_full()
                .gap(space::S2)
                .child(
                    text(step.step_kind.clone())
                        .font(type_::LABEL)
                        .color(p.t.text)
                        .w(320.0)
                        .truncate(),
                )
                .child(
                    text(step.status.as_str())
                        .font(type_::LABEL)
                        .color(step_color(p, step.status.as_str())),
                );
            if let Some(attempt) = step.attempts.last() {
                if let Some(error) = &attempt.error {
                    line = line.child(
                        text(format!("{}: {}", error.code, error.message))
                            .font(type_::LABEL)
                            .color(ui_error_color())
                            .grow(1.0)
                            .truncate(),
                    );
                }
            }
            if step.status == lisca_native::runtime::StepStatusV1::Failed
                || step.status == lisca_native::runtime::StepStatusV1::Cancelled
            {
                let step_id = step.step_id.clone();
                line = line.child(ui::press_if(
                    true,
                    ui::button(
                        p,
                        format!("analysis-retry-{}", step.step_id),
                        "Retry",
                        true,
                        false,
                    ),
                    move |s, _| s.retry_analysis_step(step_id.clone()),
                ));
            }
            steps = steps.child(line);
        }
        content = content.child(
            ui::card(p, "analysis-task")
                .child(ui::heading(p, format!("Task · {}", task.task.kind)))
                .child(ui::field_row(p, "Task id", task.task.task_id.clone()))
                .child(ui::field_row(p, "Task status", task.task.status.as_str()))
                .child(steps),
        );
    }

    content = content.child(results_view(s, p));
    content = content.child(label_free_view(s, p));
    content
}

fn results_view(s: &AnalysisState, p: Paint) -> El {
    let mut files = col().w_full().gap(3.0);
    if s.manifest.is_empty() {
        files = files.child(ui::dim(
            p,
            "No result files on disk yet. A run that fails shows its step error above rather than a fake success.",
        ));
    }
    for file in &s.manifest {
        files = files.child(
            row()
                .w_full()
                .gap(space::S2)
                .child(
                    text(file.kind.clone())
                        .font(type_::LABEL)
                        .color(p.t.text_secondary)
                        .w(90.0),
                )
                .child(
                    text(file.file_name.clone())
                        .font(type_::BODY)
                        .color(p.t.text)
                        .grow(1.0)
                        .truncate(),
                )
                .child(
                    text(file.path.clone())
                        .font(type_::LABEL)
                        .color(p.t.text_secondary)
                        .truncate(),
                ),
        );
    }
    let mut section = ui::card(p, "analysis-results")
        .child(ui::heading(p, "Results"))
        .child(ui::field_row(
            p,
            "On disk",
            format!("{} file(s)", s.manifest.len()),
        ))
        .child(files);
    if let Some(results) = &s.results {
        section = section.child(ui::field_row(
            p,
            "Latest probe",
            format!(
                "{} · {} file(s) · {}",
                analysis_status(results.status),
                results.result_files.len(),
                results.message.clone().unwrap_or_default()
            ),
        ));
    }
    if let Some(error) = &s.manifest_error {
        section = section.child(ui::error(p, "analysis-manifest-error", error.clone()));
    }
    section
}

fn label_free_view(s: &AnalysisState, p: Paint) -> El {
    let mut section = ui::card(p, "analysis-label-free")
        .child(ui::heading(p, "Label-free inference"))
        .child(ui::dim(
            p,
            "Label-free classification is a separate provider-backed path. This page reports the host's actual configuration instead of fabricating labels when it is absent.",
        ))
        .child(ui::press_if(
            true,
            ui::button(p, "analysis-health", "Check configuration", true, false),
            |s, _| s.check_inference_health(),
        ));
    if let Some(health) = &s.inference {
        section = section
            .child(ui::field_row(
                p,
                "Configured",
                health.configured.to_string(),
            ))
            .child(ui::field_row(
                p,
                "Provider",
                format!("{:?}", health.provider),
            ))
            .child(ui::field_row(p, "Model", health.model_id.clone()))
            .child(ui::field_row(
                p,
                "Dimensions",
                health.dimensions.to_string(),
            ));
        if !health.configured {
            section = section.child(ui::status(
                p,
                "analysis-inference-unconfigured",
                "No provider credential is configured. Label-free classification is unavailable; the analysis stages above still run on the assay's own channels.",
            ));
        }
    }
    if let Some(error) = &s.inference_error {
        section = section.child(ui::error(p, "analysis-inference-error", error.clone()));
    }
    section
}

fn step_color(p: Paint, status: &str) -> rune::Color {
    match status {
        "failed" | "cancelled" => ui_error_color(),
        "completed" => p.accent,
        _ => p.t.text_secondary,
    }
}

fn ui_error_color() -> rune::Color {
    rune::oklch(0.62, 0.19, 24.0)
}

pub fn page(s: &AnalysisState, p: Paint, workspace: Option<&str>, assay_type: Option<&str>) -> El {
    col()
        .key("analysis-page")
        .w_full()
        .min_h(0.0)
        .gap(space::S3)
        .scroll(ScrollSpec::default())
        .child(view(s, p, workspace, assay_type))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::field_reassign_with_default)]

    use super::*;
    use lisca_native::runtime::{
        AnalysisFileV1, StepDetailV1, StepStatusV1, TaskProgressV1, TaskStatusV1, TaskSummaryV1,
    };

    fn progress(id: &str, status: AnalysisStatusV1, percent: f64) -> AnalysisProgressV1 {
        AnalysisProgressV1 {
            error: None,
            message: None,
            progress: percent,
            request_id: id.to_string(),
            result_files: Vec::new(),
            stage: AnalysisStageV1::Traces,
            status,
        }
    }

    #[test]
    fn a_stale_start_or_progress_is_ignored() {
        let mut state = AnalysisState::default();
        state.start_token = 4;
        assert!(!state.accept_start(3, progress("a", AnalysisStatusV1::Running, 0.2)));
        assert!(state.progress.is_none());
        state.request_id = Some("live".to_string());
        assert!(!state.accept_progress(progress("other", AnalysisStatusV1::Completed, 1.0)));
        assert!(state.accept_progress(progress("live", AnalysisStatusV1::Completed, 1.0)));
        assert!(!state.active());
    }

    #[test]
    fn a_failed_run_is_not_a_fake_result() {
        let mut state = AnalysisState::default();
        state.request_id = Some("run".to_string());
        let mut failed = progress("run", AnalysisStatusV1::Error, 0.0);
        failed.error = Some("missing ROI".to_string());
        assert!(state.accept_progress(failed));
        assert_eq!(
            state.progress.as_ref().and_then(|p| p.error.as_deref()),
            Some("missing ROI")
        );
        assert!(state.manifest.is_empty());
    }

    #[test]
    fn retry_and_task_state_are_typed() {
        let mut state = AnalysisState::default();
        let task = TaskDetailV1 {
            steps: Vec::new(),
            task: TaskSummaryV1 {
                active_step_kind: None,
                attention: lisca_native::runtime::TaskAttentionV1::None,
                created_at_ms: 0,
                kind: "analysis/transfection".to_string(),
                mutating: true,
                progress: TaskProgressV1::default(),
                status: TaskStatusV1::Failed,
                task_id: "t".to_string(),
                updated_at_ms: 1,
                work_progress: None,
                workspace_id: "w".to_string(),
                workspace_path: "/w".to_string(),
            },
        };
        assert!(state.accept_task(Some(task.clone())));
        assert!(!state.accept_task(Some(task)));
    }

    #[test]
    fn analysis_progress_is_percent_not_a_scaled_fraction() {
        assert_eq!(analysis_percent(50.0), 50.0);
        assert_eq!(analysis_fraction(50.0), 0.5);
        assert_eq!(analysis_percent(100.0), 100.0);
        assert_eq!(analysis_fraction(100.0), 1.0);
        assert_eq!(analysis_percent(-5.0), 0.0);
        assert_eq!(analysis_percent(10_000.0), 100.0);
        assert_eq!(analysis_fraction(10_000.0), 1.0);
        assert_eq!(analysis_percent(f64::NAN), 0.0);
    }

    #[test]
    fn a_missing_manifest_is_shown_as_missing() {
        let mut state = AnalysisState::default();
        state.manifest_token = 2;
        assert!(state.accept_manifest(2, Vec::new()));
        assert!(state.manifest.is_empty());
        let file = AnalysisFileV1 {
            csv: "a,b\n1,2\n".to_string(),
            file_name: "traces.csv".to_string(),
            kind: "csv".to_string(),
            path: "analysis/traces.csv".to_string(),
        };
        assert!(state.accept_manifest(2, vec![file]));
        assert_eq!(state.manifest.len(), 1);
    }

    fn _step() -> StepDetailV1 {
        StepDetailV1 {
            attempts: Vec::new(),
            blocked_by: Vec::new(),
            dependencies: Vec::new(),
            enqueue_order: 0,
            status: StepStatusV1::Failed,
            step_id: "step".to_string(),
            step_kind: "analysis/test".to_string(),
            task_id: "t".to_string(),
            weight: 1,
            work_progress: None,
            workspace_id: "w".to_string(),
        }
    }
}
