//! Review results from the current workspace. Annotate starts the run and
//! the task center owns cancellation, steps and retry.

pub(crate) mod pdf;

use std::collections::BTreeMap;
use std::io::BufReader;
use std::path::Path;

use rune::tok::space;
use rune::{col, el, row, El, Pixels, ScrollSpec};

use lisca_native::runtime::{
    AnalysisFileV1, AnalysisProgressV1, AnalysisStageV1, AnalysisStatusV1, TaskDetailV1,
};
use lisca_native::NativeError;

use crate::ui::{self, Paint};

#[derive(Default)]
pub struct AnalysisState {
    pub progress: Option<AnalysisProgressV1>,
    pub task: Option<TaskDetailV1>,
    pub latest_loaded: bool,
    pub starting: bool,
    pub request_id: Option<String>,
    pub error: Option<String>,
    pub cancel_error: Option<String>,

    pub start_token: u64,
    pub cancel_token: u64,
    pub latest_token: u64,
    pub export_token: Option<u64>,
    pub export_error: Option<String>,
    pub export_path: Option<std::path::PathBuf>,
    pub(crate) displayed_publication: Option<Publication>,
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
    publication: Publication,
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

// An open gallery may outlive another window's rerun. Check both ends of a
// read, including the case where a whole run finishes between PDF pages.
// None inside a Publication identifies an unmarked legacy workspace.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Publication(Option<String>);

impl Publication {
    fn read(workspace: &Path) -> Result<Self, NativeError> {
        let generation =
            lisca::analysis::published_generation(workspace).map_err(NativeError::io)?;
        if lisca::analysis::analysis_incomplete(workspace).map_err(NativeError::io)? {
            return Err(NativeError::conflict(
                "Analysis is incomplete. Reload results after a successful run.",
            ));
        }
        Ok(Self(generation))
    }

    fn changed() -> NativeError {
        NativeError::conflict("Analysis results changed in another window. Reload results.")
    }

    fn verify(&self, workspace: &Path) -> Result<(), NativeError> {
        if Self::read(workspace)? != *self {
            return Err(Self::changed());
        }
        Ok(())
    }
}

/// Read an existing PNG result on the background worker and ship only its
/// pixels to Rune. Plot paths may come from older workspace manifests.
pub fn decode_plot(workspace: &str, path: &str) -> Result<PlotPreview, NativeError> {
    let workspace = Path::new(workspace)
        .canonicalize()
        .map_err(|error| NativeError::io(format!("Open workspace: {error}")))?;
    let publication = Publication::read(&workspace)?;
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
    if !lisca::analysis::published_file(&workspace, &path).map_err(NativeError::io)? {
        return Err(Publication::changed());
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
    publication.verify(&workspace)?;
    let (width, height) = rgba.dimensions();
    Ok(PlotPreview {
        publication,
        width,
        height,
        rgba: rgba.into_raw(),
    })
}

impl AnalysisState {
    pub fn reset(&mut self) {
        // A rerun may replace a plot at exactly the same path. Fence the old
        // viewport callbacks as well as file, preview and save-dialog replies.
        let next_generation = self.plot.generation.wrapping_add(1);
        *self = Self::default();
        self.plot.generation = next_generation;
    }

    pub(crate) fn invalidate_results(&mut self, error: NativeError) {
        self.reset();
        self.latest_loaded = true;
        self.error = Some(error.message().to_owned());
    }

    pub fn active(&self) -> bool {
        self.starting
            || self
                .progress
                .as_ref()
                .map_or(self.request_id.is_some(), |p| !p.status.is_terminal())
    }

    // Both live completion and a workspace reopened without a live task
    // carry their own manifest. A separate disk scan can revive older files
    // after a failed or cancelled run.
    pub fn manifest(&self) -> &[AnalysisFileV1] {
        if self.starting || self.error.is_some() {
            return &[];
        }
        self.progress
            .as_ref()
            .filter(|p| p.status == AnalysisStatusV1::Completed && p.error.is_none())
            .map_or(&[], |p| p.result_files.as_slice())
    }

    pub fn accept_start(&mut self, token: u64, progress: AnalysisProgressV1) -> bool {
        if token != self.start_token {
            return false;
        }
        self.starting = false;
        self.latest_loaded = true;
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
        let changed = self.error.take().is_some() || self.progress.as_ref() != Some(&progress);
        self.progress = Some(progress);
        changed
    }

    pub(crate) fn accept_poll_error(&mut self, error: NativeError) -> bool {
        if error.code() == lisca_native::NativeErrorCode::NotFound {
            self.reset();
        } else if error.code() == lisca_native::NativeErrorCode::Io
            && self
                .task
                .as_ref()
                .is_some_and(|detail| detail.task.status.is_terminal())
        {
            self.progress = None;
            self.request_id = None;
            self.latest_loaded = true;
        }
        let message = error.to_string();
        let changed = !self.active() || self.error.as_ref() != Some(&message);
        self.error = Some(message);
        changed
    }

    fn result_load_failed(&self) -> bool {
        !self.active() && self.latest_loaded && self.progress.is_none() && self.error.is_some()
    }

    pub fn accept_cancelled(&mut self, token: u64, progress: Option<AnalysisProgressV1>) -> bool {
        if token != self.cancel_token || !self.active() {
            return false;
        }
        self.cancel_error = None;
        if let Some(progress) = progress {
            return self.accept_progress(progress);
        }
        true
    }

    pub fn accept_cancel_error(&mut self, token: u64, message: String) -> bool {
        if token != self.cancel_token || !self.active() {
            return false;
        }
        self.cancel_error = Some(message);
        true
    }

    pub fn accept_latest(
        &mut self,
        token: u64,
        result: Result<Option<AnalysisProgressV1>, NativeError>,
    ) -> bool {
        if token != self.latest_token {
            return false;
        }
        self.latest_loaded = true;
        match result {
            Ok(progress) => {
                self.request_id = progress.as_ref().map(|p| p.request_id.clone());
                self.progress = progress;
            }
            Err(error) => self.error = Some(error.to_string()),
        }
        true
    }

    pub fn accept_task(&mut self, task: Option<TaskDetailV1>) -> bool {
        let changed = self.task != task;
        self.task = task;
        changed
    }

    pub fn can_start(&self, workspace: bool) -> bool {
        workspace && !self.active()
    }

    fn sections(&self) -> impl Iterator<Item = PlotSection> + '_ {
        PlotSection::ORDER.into_iter().filter(|section| {
            self.manifest()
                .iter()
                .any(|file| PlotSection::for_file(file) == Some(*section))
        })
    }

    fn plotted_files(&self, section: PlotSection) -> impl Iterator<Item = &AnalysisFileV1> {
        self.manifest()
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
                if self
                    .displayed_publication
                    .as_ref()
                    .is_some_and(|p| p != &plot.publication)
                {
                    self.invalidate_results(Publication::changed());
                    return true;
                }
                self.displayed_publication = Some(plot.publication);
                let image = Pixels::new();
                image.set(plot.width, plot.height, plot.rgba);
                preview.pixels = Some(image);
                preview.size = Some((plot.width, plot.height));
            }
            Err(error) if error.code() == lisca_native::NativeErrorCode::Conflict => {
                self.invalidate_results(error);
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

fn results_document(s: &AnalysisState, p: Paint) -> El {
    let message = |title: &str, detail: &str, action| {
        ui::stage_message(p, "analysis-page", title, detail, action)
    };
    if s.active() {
        if let Some(error) = &s.error {
            return message("Retrying progress check…", error, None);
        }
        let detail = s.progress.as_ref().filter(|_| !s.starting).map_or_else(
            || "Starting analysis…".to_string(),
            |progress| {
                format!(
                    "{} · {:.0}%",
                    analysis_stage(progress.stage),
                    analysis_percent(progress.progress)
                )
            },
        );
        return message("Analysis in progress", &detail, None);
    }
    if let Some(error) = s
        .error
        .as_ref()
        .or_else(|| s.progress.as_ref()?.error.as_ref())
    {
        if s.result_load_failed() {
            return message("Could not load results", error, None);
        }
        return message("Analysis failed", error, Some(crate::Route::Annotate));
    }
    if s.progress
        .as_ref()
        .is_some_and(|p| p.status == AnalysisStatusV1::Error)
    {
        return message(
            "Analysis did not finish",
            "Check Tasks for failed or cancelled steps.",
            Some(crate::Route::Annotate),
        );
    }
    if !s.latest_loaded {
        return message("Loading results…", "", None);
    }
    if let Some(section) = s.plot.section {
        return col()
            .key("analysis-page")
            .w_full()
            .h_full()
            .min_h(0.0)
            .px(24.0)
            .py(32.0)
            .scroll(ScrollSpec::default())
            .child(plot_view(s, p, section));
    }
    message(
        "No plots yet",
        "On Annotate, press Analyze to generate plots for this assay.",
        Some(crate::Route::Annotate),
    )
}

fn plot_groups(
    s: &AnalysisState,
    section: PlotSection,
) -> Vec<(Option<&str>, Vec<&AnalysisFileV1>)> {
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
    for (_, files) in &mut groups {
        files.sort_by_key(|file| (sample_folder(&file.path).unwrap_or_default(), &file.path));
    }
    groups
}

fn plot_view(s: &AnalysisState, p: Paint, section: PlotSection) -> El {
    let mut gallery = col().w_full().gap(24.0).child(
        ui::heading(p, section.label())
            .font(rune::TextStyle::new(24.0, 600.0).lh(32.0).tracking(-0.48)),
    );
    for (name, files) in plot_groups(s, section) {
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
        "mrna_lifetime" => "Functional mRNA half-life (h)".into(),
        "onset_time" => "Reporter onset (h)".into(),
        "expression_rate" => "Initial rate (a.u./min)".into(),
        "protein_lifetime" => "Protein half-life (not estimated by default)".into(),
        "expression_rate_vs_onset_time" => "Initial rate vs reporter onset (h)".into(),
        "expression_rate_vs_mrna_lifetime" => {
            "Initial rate vs functional mRNA half-life (h)".into()
        }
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

fn actions(s: &AnalysisState, p: Paint, assay_type: Option<&str>, expert: bool) -> El {
    let mut rail = ui::right_rail_content();
    if expert {
        rail = rail.child(
            ui::rail_section(p, "analysis-summary", "Analysis")
                .child(ui::field_row(p, "Assay", assay_type.unwrap_or("—")))
                .child(ui::field_row(p, "Files", s.manifest().len().to_string())),
        );
    }
    let mut views = ui::rail_section(p, "analysis-view", "View");
    let mut has_views = false;
    for (index, section) in s.sections().enumerate() {
        has_views = true;
        views = views.child(ui::press_if(
            true,
            ui::chip(
                p,
                format!("analysis-view-{index}"),
                section.label(),
                s.plot.section == Some(section),
            )
            .w_full()
            .shortcut_hint((index + 1).to_string()),
            move |state, _| select_view(state, section),
        ));
    }
    if has_views {
        rail = rail.child(views);
        // The native runtime marks historical files as existing workspace
        // results. Surface that distinction before saving a report.
        if let Some(message) = s.progress.as_ref().and_then(|p| p.message.as_deref()) {
            rail = rail.child(ui::status(p, "analysis-result-status", message));
        }
    }
    let exporting = s.export_token.is_some();
    // A peer can finish after a successful load or a terminal error. Leave
    // refresh available in either case without polling an idle workspace.
    let can_reload = s.latest_loaded && !s.active() && !exporting;
    let mut action = ui::rail_section(p, "analysis-actions", "Action");
    if has_views || !can_reload {
        action = action.child(ui::press_if(
            has_views && s.displayed_publication.is_some() && !exporting && !s.active(),
            ui::button(
                p,
                "analysis-save-pdf",
                if exporting { "Saving…" } else { "Save PDF" },
                true,
                true,
            )
            .w_full(),
            |s, tx| s.save_result_pdf(tx),
        ));
    }
    if can_reload {
        action = action.child(
            ui::button(p, "analysis-reload", "Reload results", true, !has_views)
                .w_full()
                .on_press(|s: &mut crate::Desktop| s.refresh_analysis_results()),
        );
    }
    if let Some(error) = s.export_error.as_ref() {
        action = action.child(ui::error(p, "analysis-export-error", error.clone()));
    } else if let Some(path) = s.export_path.as_ref() {
        action = action.child(ui::status(
            p,
            "analysis-export-saved",
            format!("Saved {}", path.display()),
        ));
    }
    rail.child(action)
}

pub fn stage(s: &AnalysisState, p: Paint, assay_type: Option<&str>, expert: bool) -> ui::Stage {
    ui::Stage::instrument(results_document(s, p), actions(s, p, assay_type, expert))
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
    fn fit_plot_titles_describe_the_reported_quantity_without_changing_file_names() {
        for (name, title) in [
            ("mrna_lifetime.png", "Functional mRNA half-life (h)"),
            (
                "expression_rate_vs_mrna_lifetime.png",
                "Initial rate vs functional mRNA half-life (h)",
            ),
            ("onset_time.png", "Reporter onset (h)"),
            ("expression_rate.png", "Initial rate (a.u./min)"),
        ] {
            assert_eq!(plot_title(name), title);
        }
        assert_eq!(plot_title("other_plot.png"), "other plot");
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
        assert!(state.manifest().is_empty());
    }

    #[test]
    fn cancellation_without_an_error_message_does_not_restore_stale_files() {
        let mut state = AnalysisState::default();
        let mut run = progress("live", AnalysisStatusV1::Running, 50.0);
        run.result_files.push(AnalysisFileV1 {
            csv: String::new(),
            file_name: "traces.png".into(),
            kind: "plot".into(),
            path: "results/traces.png".into(),
        });
        state.start_token = 1;
        assert!(state.accept_start(1, run.clone()));
        assert!(pdf::pages(&state).is_empty());
        state.cancel_token = 2;
        run.status = AnalysisStatusV1::Error;
        assert!(state.accept_cancelled(2, Some(run.clone())));
        assert!(!state.active());
        assert!(pdf::pages(&state).is_empty());
        assert!(state.preview_request(3, false).is_none());
        run.status = AnalysisStatusV1::Completed;
        assert!(!state.accept_cancelled(2, Some(run)));
        assert!(pdf::pages(&state).is_empty());
    }

    #[test]
    fn a_temporary_read_error_does_not_detach_a_running_task() {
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
                status: TaskStatusV1::Running,
                task_id: "t".to_string(),
                updated_at_ms: 1,
                work_progress: None,
                workspace_id: "w".to_string(),
                workspace_path: "/w".to_string(),
            },
        };
        assert!(state.accept_task(Some(task.clone())));
        assert!(!state.accept_task(Some(task)));
        let run = progress("live", AnalysisStatusV1::Running, 50.0);
        assert!(state.accept_start(0, run.clone()));
        assert!(state.accept_poll_error(NativeError::io("temporary polling error")));
        assert!(state.active());
        assert!(!state.result_load_failed());
        assert!(state.accept_progress(run));
        assert!(state.error.is_none());
    }

    #[test]
    fn analysis_progress_is_percent_not_a_scaled_fraction() {
        assert_eq!(analysis_percent(50.0), 50.0);
        assert_eq!(analysis_percent(100.0), 100.0);
        assert_eq!(analysis_percent(-5.0), 0.0);
        assert_eq!(analysis_percent(10_000.0), 100.0);
        assert_eq!(analysis_percent(f64::NAN), 0.0);
    }

    #[test]
    fn a_missing_manifest_is_shown_as_missing() {
        let mut state = AnalysisState::default();
        state.latest_token = 2;
        assert!(state.accept_latest(2, Ok(None)));
        assert!(state.manifest().is_empty());
        let file = AnalysisFileV1 {
            csv: "a,b\n1,2\n".to_string(),
            file_name: "traces.csv".to_string(),
            kind: "csv".to_string(),
            path: "analysis/traces.csv".to_string(),
        };
        let mut completed = progress("existing", AnalysisStatusV1::Completed, 100.0);
        completed.result_files.push(file);
        state.latest_token = 3;
        assert!(state.accept_latest(3, Ok(Some(completed))));
        assert_eq!(state.manifest().len(), 1);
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
        let mut completed = progress("existing", AnalysisStatusV1::Completed, 100.0);
        completed.result_files = ["results/traces.png", "results/auc.png"]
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
        s.progress = Some(completed.clone());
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
                publication: Publication(None),
                width: 1,
                height: 1,
                rgba: vec![1, 2, 3, 255],
            })
        };
        assert!(!s.accept_preview(1, preview()));
        assert!(s.plot.images["results/auc.png"].size.is_none());
        assert!(s.accept_preview(2, preview()));
        assert_eq!(s.plot.images["results/auc.png"].size, Some((1, 1)));

        // A later successful run can reuse the same paths. Neither loaded
        // pixels nor a late preview from the first run belongs to it.
        let last_generation = s.plot.generation;
        s.reset();
        assert_ne!(s.plot.generation, last_generation);
        assert!(s.plot.images.is_empty());
        s.start_token = 3;
        completed.request_id = "rerun".into();
        assert!(s.accept_start(3, completed));
        assert_eq!(
            s.preview_request(4, false).as_deref(),
            Some("results/traces.png")
        );
        assert!(!s.accept_preview(1, preview()));
        assert!(s.accept_preview(4, preview()));
        assert_eq!(pdf::pages(&s).len(), 2);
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
