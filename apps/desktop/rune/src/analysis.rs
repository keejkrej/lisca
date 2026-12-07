//! Analysis: start/progress, the live task's steps, cancellation, retry, result
//! discovery, and the honest state of label-free inference.
//!
//! All operations call the shared `NativeRuntime` directly. The page never
//! invents a result when the manifest is empty or when label-free inference has
//! no configured provider.

use std::collections::BTreeMap;
use std::io::BufReader;
use std::path::Path;

use rune::tok::{space, type_};
use rune::{col, el, row, text, El, Pixels, ScrollSpec};

use lisca_native::runtime::{
    AnalysisFileV1, AnalysisProgressV1, AnalysisStageV1, AnalysisStatusV1, InferenceHealthV1,
    TaskDetailV1,
};
use lisca_native::NativeError;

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
    plot: PlotState,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PlotSection {
    Traces,
    Summary,
    Viability,
    Area,
    Fit,
    Auc,
    Parameters,
    Comparison,
}

impl PlotSection {
    const ORDER: [Self; 8] = [
        Self::Traces,
        Self::Summary,
        Self::Viability,
        Self::Area,
        Self::Fit,
        Self::Auc,
        Self::Parameters,
        Self::Comparison,
    ];

    fn for_file(file: &AnalysisFileV1) -> Option<Self> {
        let name = file.file_name.to_ascii_lowercase();
        let name = name.strip_suffix(".png")?;
        Some(if name == "auc" {
            Self::Auc
        } else if matches!(
            name,
            "survival_curve" | "kill_curve" | "death_times" | "pi_threshold_curve" | "viability"
        ) {
            Self::Viability
        } else if name.contains("_vs_") {
            Self::Comparison
        } else if name.contains("summary") {
            Self::Summary
        } else if name.starts_with("area") {
            Self::Area
        } else if name.contains("fit") {
            Self::Fit
        } else if name.contains("traces") {
            Self::Traces
        } else {
            Self::Parameters
        })
    }

    fn label(self) -> &'static str {
        match self {
            Self::Traces => "Traces",
            Self::Summary => "Traces summary",
            Self::Viability => "Viability",
            Self::Area => "Mask area",
            Self::Fit => "Traces fit",
            Self::Auc => "AUC",
            Self::Parameters => "Parameters",
            Self::Comparison => "Parameters comparison",
        }
    }
}

#[derive(Default)]
struct PlotState {
    section: Option<PlotSection>,
    generation: u64,
    requested: Option<String>,
    images: BTreeMap<String, PlotImage>,
}

#[derive(Default)]
struct PlotImage {
    token: Option<u64>,
    error: Option<String>,
    size: Option<(u32, u32)>,
    pixels: Option<Pixels>,
}

pub struct PlotPreview {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

/// Read an existing PNG result on the background worker and ship only its
/// pixels to Rune. Plot paths may come from older workspace manifests.
pub fn decode_plot(workspace: &str, path: &str) -> Result<PlotPreview, NativeError> {
    let workspace = Path::new(workspace)
        .canonicalize()
        .map_err(|error| NativeError::io(format!("Open workspace: {error}")))?;
    let results = workspace
        .join("results")
        .canonicalize()
        .map_err(|error| NativeError::io(format!("Open results: {error}")))?;
    let candidate = Path::new(path);
    let path = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        workspace.join(candidate)
    };
    let path = path
        .canonicalize()
        .map_err(|error| NativeError::io(format!("Open plot: {error}")))?;
    if !results.starts_with(&workspace) || !path.starts_with(&results) {
        return Err(NativeError::invalid_input(
            "Plot must be inside the workspace results folder.",
        ));
    }
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
    {
        return Err(NativeError::invalid_input("Expected a PNG result."));
    }
    let file = std::fs::File::open(path)
        .map_err(|error| NativeError::io(format!("Open plot: {error}")))?;
    let mut reader = image::ImageReader::with_format(BufReader::new(file), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let rgba = reader
        .decode()
        .map_err(|error| NativeError::io(format!("Decode plot: {error}")))?
        .into_rgba8();
    let (width, height) = rgba.dimensions();
    Ok(PlotPreview {
        width,
        height,
        rgba: rgba.into_raw(),
    })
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

    fn sections(&self) -> impl Iterator<Item = PlotSection> + '_ {
        PlotSection::ORDER.into_iter().filter(|section| {
            self.manifest
                .iter()
                .any(|file| PlotSection::for_file(file) == Some(*section))
        })
    }

    fn plotted_files(&self, section: PlotSection) -> impl Iterator<Item = &AnalysisFileV1> {
        self.manifest
            .iter()
            .filter(move |file| PlotSection::for_file(file) == Some(section))
    }

    fn select_section(&mut self, section: PlotSection) {
        self.plot.section = Some(section);
        self.plot.restart_gallery();
    }

    pub(crate) fn preview_request(&mut self, token: u64, force: bool) -> Option<String> {
        let section = self
            .plot
            .section
            .filter(|section| self.sections().any(|item| item == *section))
            .or_else(|| self.sections().next());
        if force || self.plot.section != section {
            self.plot.restart_gallery();
        }
        self.plot.section = section;
        let section = section?;
        let requested = self.plot.requested.take();
        let path = match requested {
            Some(path) => self
                .plotted_files(section)
                .find(|file| file.path == path)?
                .path
                .clone(),
            None => self.plotted_files(section).next()?.path.clone(),
        };
        let preview = self.plot.images.entry(path.clone()).or_default();
        if preview.token.is_some() || preview.pixels.is_some() || preview.error.is_some() {
            return None;
        }
        preview.token = Some(token);
        Some(path)
    }

    pub(crate) fn accept_preview(
        &mut self,
        token: u64,
        result: Result<PlotPreview, NativeError>,
    ) -> bool {
        let Some(preview) = self
            .plot
            .images
            .values_mut()
            .find(|image| image.token == Some(token))
        else {
            return false;
        };
        preview.token = None;
        match result {
            Ok(plot) => {
                let image = Pixels::new();
                image.set(plot.width, plot.height, plot.rgba);
                preview.pixels = Some(image);
                preview.size = Some((plot.width, plot.height));
            }
            Err(error) => preview.error = Some(error.to_string()),
        }
        true
    }
}

impl PlotState {
    fn restart_gallery(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.requested = None;
        self.images.clear();
    }

    fn leave_viewport(&mut self, path: &str) {
        if let Some(preview) = self.images.get_mut(path) {
            // Keep the measured aspect ratio for stable scrolling while
            // dropping the pixel buffer and fencing any outstanding reply.
            preview.token = None;
            preview.pixels = None;
        }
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

fn results_document(
    s: &AnalysisState,
    p: Paint,
    workspace: Option<&str>,
    assay_type: Option<&str>,
) -> El {
    let Some(workspace) = workspace else {
        return ui::card(p, "analysis-empty")
            .child(ui::heading(p, "Analysis"))
            .child(ui::dim(p, "Open a workspace first."));
    };
    let mut content = col().w_full().gap(space::S3);

    if let Some(section) = s.plot.section {
        content = content.child(plot_view(s, p, section));
    } else {
        content = content.child(ui::heading(p, "Analysis")).child(ui::dim(
            p,
            format!("{} · {}", workspace, assay_type.unwrap_or("No assay")),
        ));
    }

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

fn plot_view(s: &AnalysisState, p: Paint, section: PlotSection) -> El {
    let mut gallery = col().w_full().min_w(0.0).gap(24.0).child(
        ui::heading(p, section.label())
            .font(rune::TextStyle::new(24.0, 600.0).lh(32.0).tracking(-0.48)),
    );
    let mut groups: Vec<(Option<&str>, Vec<&AnalysisFileV1>)> = Vec::new();
    for file in s.plotted_files(section) {
        let kind = sample_folder(&file.path).map(|_| file.file_name.as_str());
        if let Some((_, group)) = groups.iter_mut().find(|(key, _)| *key == kind) {
            group.push(file);
        } else {
            groups.push((kind, vec![file]));
        }
    }
    groups.sort_by_key(|(name, _)| *name);
    for (name, mut files) in groups {
        files.sort_by_key(|file| (sample_folder(&file.path).unwrap_or_default(), &file.path));
        let title = name.map_or_else(|| "All samples".into(), plot_title);
        let mut group = col().w_full().gap(16.0).child(ui::body(p, title));
        let two_columns = name.is_some() && files.len() > 1;
        if two_columns {
            for pair in files.chunks(2) {
                let mut line = row().w_full().gap(16.0);
                for file in pair {
                    line = line.child(plot_panel(s, p, file).grow(1.0));
                }
                if pair.len() == 1 {
                    line = line.child(el().grow(1.0));
                }
                group = group.child(line);
            }
        } else {
            for file in files {
                group = group.child(plot_panel(s, p, file).w_full());
            }
        }
        gallery = gallery.child(group);
    }
    gallery
}

fn plot_title(name: &str) -> String {
    let stem = name.strip_suffix(".png").unwrap_or(name);
    match stem {
        "traces" => "Intensity traces".into(),
        "traces_shared_y" => "Intensity traces (shared y)".into(),
        "traces_summary" => "Intensity summary".into(),
        "traces_summary_shared_y" => "Intensity summary (shared y)".into(),
        "area" => "Mask area".into(),
        "area_shared_y" => "Mask area (shared y)".into(),
        "auc" => "Area under the curve".into(),
        _ => stem.replace('_', " "),
    }
}

fn plot_panel(s: &AnalysisState, p: Paint, file: &AnalysisFileV1) -> El {
    let state = s.plot.images.get(&file.path);
    let sample = sample_folder(&file.path);
    let title = sample.map_or_else(|| plot_title(&file.file_name), str::to_string);
    let generation = s.plot.generation;
    let path = file.path.clone();
    let mut panel = col()
        .min_w(0.0)
        .gap(space::S2)
        .key(format!("analysis-plot-panel-{generation}-{path}"))
        .child(ui::dim(p, title))
        .on_visible(move |state: &mut crate::Desktop, visible, _| {
            if state.analysis.plot.generation != generation {
                return;
            }
            if visible {
                state.analysis.plot.requested = Some(path.clone());
                state.load_analysis_preview(false);
            } else {
                state.analysis.plot.leave_viewport(&path);
            }
        });
    if let Some(error) = state.and_then(|image| image.error.as_ref()) {
        return panel.child(ui::error(p, "analysis-plot-error", error.clone()));
    }
    let size = state.and_then(|image| image.size).unwrap_or((700, 600));
    let aspect = size.0 as f32 / size.1.max(1) as f32;
    let mut image = el().w_full().aspect_ratio(aspect);
    if let Some(pixels) = state.and_then(|image| image.pixels.as_ref()) {
        image = image
            .pixels(pixels)
            .role("img")
            .label(plot_title(&file.file_name));
    } else {
        image = image.fill(p.t.control_track);
    }
    panel = panel.child(image);
    panel
}

fn sample_folder(path: &str) -> Option<&str> {
    let mut parts = path.rsplit(['/', '\\']);
    let _filename = parts.next()?;
    let sample = parts.next()?;
    (parts.next() == Some("results")).then_some(sample)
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
        "completed" => p.t.success,
        _ => p.t.text_secondary,
    }
}

fn ui_error_color() -> rune::Color {
    rune::oklch(0.62, 0.19, 24.0)
}

pub(crate) fn select_view_shortcut(state: &mut crate::Desktop, index: usize) -> bool {
    let Some(section) = state.analysis.sections().nth(index) else {
        return false;
    };
    select_view(state, section);
    true
}

fn select_view(state: &mut crate::Desktop, section: PlotSection) {
    if state.analysis.plot.section != Some(section) {
        state.analysis.select_section(section);
        state.load_analysis_preview(false);
    }
}

fn actions(s: &AnalysisState, p: Paint, workspace: bool) -> El {
    let mut rail = col().w_full().gap(16.0);
    let mut views = ui::rail_section(p, "analysis-view", "View");
    let mut has_views = false;
    for (index, section) in s.sections().enumerate() {
        has_views = true;
        views = views.child(ui::press_if(
            true,
            ui::chip(
                p,
                format!("analysis-view-{index}"),
                format!("{} ({})", section.label(), index + 1),
                s.plot.section == Some(section),
            )
            .w_full()
            .shortcut_hint((index + 1).to_string()),
            move |state, _| select_view(state, section),
        ));
    }
    if has_views {
        rail = rail.child(views);
    }
    rail.child(
        ui::rail_section(p, "analysis-actions", "Action")
            .child(ui::press_if(
                s.can_start(workspace),
                ui::button(p, "analysis-start", "Start analysis", true, !has_views).w_full(),
                |s, _| s.start_analysis(),
            ))
            .child(ui::press_if(
                s.active(),
                ui::button(p, "analysis-cancel", "Cancel run", true, false).w_full(),
                |s, _| s.cancel_analysis(),
            ))
            .child(ui::press_if(
                workspace,
                ui::button(
                    p,
                    "analysis-refresh-results",
                    "Refresh results",
                    true,
                    false,
                )
                .w_full(),
                |s, _| s.refresh_analysis_results(),
            )),
    )
}

pub fn stage(
    s: &AnalysisState,
    p: Paint,
    workspace: Option<&str>,
    assay_type: Option<&str>,
) -> ui::Stage {
    let document = col()
        .key("analysis-page")
        .w_full()
        .h_full()
        .min_h(0.0)
        .px(24.0)
        .py(32.0)
        .scroll(ScrollSpec::default())
        .child(results_document(s, p, workspace, assay_type));
    ui::Stage::instrument(document, actions(s, p, workspace.is_some()))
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

    #[test]
    fn preview_reads_real_plot_pixels_only_inside_results() {
        let workspace = tempfile::tempdir().unwrap();
        let base = workspace.path();
        let results = base.join("results");
        std::fs::create_dir(&results).unwrap();
        let image = image::RgbaImage::from_pixel(2, 1, image::Rgba([1, 2, 3, 255]));
        image.save(results.join("traces.png")).unwrap();
        image.save(base.join("outside.png")).unwrap();

        let preview = decode_plot(base.to_str().unwrap(), "results/traces.png").unwrap();
        assert_eq!((preview.width, preview.height), (2, 1));
        assert_eq!(preview.rgba, [1, 2, 3, 255, 1, 2, 3, 255]);
        assert!(decode_plot(base.to_str().unwrap(), "results/../outside.png").is_err());
    }

    #[test]
    fn changing_the_plot_section_rejects_an_earlier_preview_reply() {
        let mut s = AnalysisState::default();
        s.manifest = ["results/traces.png", "results/auc.png"]
            .into_iter()
            .map(|path| AnalysisFileV1 {
                csv: String::new(),
                file_name: Path::new(path)
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .to_string(),
                kind: "plot".to_string(),
                path: path.into(),
            })
            .collect();
        assert_eq!(
            s.preview_request(1, false).as_deref(),
            Some("results/traces.png")
        );
        s.select_section(PlotSection::Auc);
        assert_eq!(
            s.preview_request(2, false).as_deref(),
            Some("results/auc.png")
        );
        let preview = || {
            Ok(PlotPreview {
                width: 1,
                height: 1,
                rgba: vec![1, 2, 3, 255],
            })
        };
        assert!(!s.accept_preview(1, preview()));
        assert!(s.plot.images["results/auc.png"].size.is_none());
        assert!(s.accept_preview(2, preview()));
        assert_eq!(s.plot.images["results/auc.png"].size, Some((1, 1)));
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
