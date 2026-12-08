//! Align: source frame navigation, contrast, lattice detection, saved-state
//! selection, native bbox publication, and ROI crop progress.
//!
//! Every write goes through `NativeInterface::save_bbox` / the shared runtime's
//! crop task. This module only builds the core's DTOs from the UI's current
//! selections and renders what came back.

use std::collections::BTreeSet;

use rune::{col, el, row, text, El, Pixels};

use lisca_native::runtime::{CropProgressV1, CropStatusV1};
use lisca_native::{
    ContrastRangeV1, DetectGridResultV2, FrameIndexV1, FrameV1, GridShapeV1, GridStateV2,
    PatternCoordV2, SaveBboxInputV2, SavedAlignStateV2, SourceDescriptorV1, SourceSummaryV1,
    INTERFACE_VERSION,
};

use crate::imaging;
use crate::ui::{self, Paint};

mod drift;
mod overlay;

pub(crate) use drift::translate_box;

#[derive(Default)]
pub struct CropState {
    pub request_id: Option<String>,
    pub progress: Option<CropProgressV1>,
    pub token: u64,
    pub cancel_token: u64,
    pub starting: bool,
    pub error: Option<String>,
}

impl CropState {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn active(&self) -> bool {
        self.request_id.is_some()
            && self
                .progress
                .as_ref()
                .map(|progress| {
                    !matches!(
                        progress.status,
                        CropStatusV1::Completed | CropStatusV1::Cancelled | CropStatusV1::Error
                    )
                })
                .unwrap_or(true)
            || self.starting
    }
}

pub struct AlignState {
    pub source: Option<SourceDescriptorV1>,
    pub axes: Option<SourceSummaryV1>,
    pub source_loading: bool,
    pub source_error: Option<String>,
    pub crop_scope_error: Option<String>,
    pub source_token: u64,
    source_fields_open: bool,

    pub pos: u32,
    pub channel: u32,
    pub time: u32,
    pub z: u32,

    pub frame: Option<FrameV1>,
    pub frame_loading: bool,
    pub frame_error: Option<String>,
    pub frame_token: u64,
    pub image: Pixels,
    pub contrast: ContrastRangeV1,
    pub contrast_locked: bool,
    viewport_zoom: f32,
    viewport_pan: [f32; 2],
    pan_origin: [f32; 2],
    pub display_min: u32,
    pub display_max: u32,

    pub shape: GridShapeV1,
    pub grid_visible: Option<bool>,
    pub grid_opacity: Option<f64>,
    pub detection: Option<DetectGridResultV2>,
    pub detection_error: Option<String>,
    pub detection_token: u64,
    pub detection_time: u32,
    pub saved_state: Option<SavedAlignStateV2>,
    drift: drift::Editor,
    pub excluded: BTreeSet<(i32, i32)>,
    pub save_token: u64,
    pub save_status: Option<String>,
    pub save_error: Option<String>,
    pub dirty: bool,
    pub saving: bool,
    pub revision: u64,
    pub submitted_revision: u64,

    pub crop: CropState,
}

impl Default for AlignState {
    fn default() -> Self {
        Self {
            source: None,
            axes: None,
            source_loading: false,
            source_error: None,
            crop_scope_error: None,
            source_token: 0,
            source_fields_open: false,
            pos: 0,
            channel: 0,
            time: 0,
            z: 0,
            frame: None,
            frame_loading: false,
            frame_error: None,
            frame_token: 0,
            image: Pixels::new(),
            contrast: ContrastRangeV1::default(),
            contrast_locked: false,
            viewport_zoom: 1.0,
            viewport_pan: [0.0; 2],
            pan_origin: [0.0; 2],
            display_min: 0,
            display_max: 0,
            shape: GridShapeV1::Rect,
            grid_visible: None,
            grid_opacity: None,
            detection: None,
            detection_error: None,
            detection_token: 0,
            detection_time: 0,
            saved_state: None,
            drift: drift::Editor::default(),
            excluded: BTreeSet::new(),
            save_token: 0,
            save_status: None,
            save_error: None,
            dirty: false,
            saving: false,
            revision: 0,
            submitted_revision: 0,
            crop: CropState::default(),
        }
    }
}

impl AlignState {
    pub(crate) fn can_change_source(&self) -> bool {
        !self.dirty && !self.saving && !self.crop.active()
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn set_source(&mut self, source: SourceDescriptorV1) -> bool {
        if self.source.as_ref() == Some(&source) {
            return false;
        }
        self.source = Some(source);
        self.invalidate_source_scope();
        true
    }

    pub fn invalidate_source_scope(&mut self) {
        let source = self.source.take();
        let crop = std::mem::take(&mut self.crop);
        *self = Self {
            source,
            crop,
            ..Self::default()
        };
    }

    pub fn frame_index(&self) -> FrameIndexV1 {
        FrameIndexV1 {
            pos: self.pos,
            channel: self.channel,
            time: self.time,
            z: self.z,
        }
    }

    pub fn accept_source(&mut self, token: u64, axes: SourceSummaryV1) -> bool {
        if token != self.source_token {
            return false;
        }
        self.source_loading = false;
        self.source_error = None;
        let previous = self.frame_index();
        if !axes.positions.contains(&self.pos) {
            self.pos = axes.positions.first().copied().unwrap_or(0);
            if self.pos != previous.pos {
                self.saved_state = None;
                self.discard_grid_draft();
            }
        }
        if !axes.channels.contains(&self.channel) {
            self.channel = axes.channels.first().copied().unwrap_or(0);
        }
        if !axes.times.contains(&self.time) {
            self.time = axes.times.first().copied().unwrap_or(0);
        }
        if !axes.z_slices.contains(&self.z) {
            self.z = axes.z_slices.first().copied().unwrap_or(0);
        }
        if self.frame_index() != previous {
            self.frame = None;
            self.frame_error = None;
            self.frame_loading = false;
            self.frame_token = 0;
        }
        self.axes = Some(axes);
        true
    }

    pub fn accept_source_error(&mut self, token: u64, message: String) -> bool {
        if token != self.source_token {
            return false;
        }
        self.source_loading = false;
        self.source_error = Some(message);
        true
    }

    pub fn accept_frame(&mut self, token: u64, frame: FrameV1) -> bool {
        if token != self.frame_token {
            return false;
        }
        self.frame_loading = false;
        self.frame_error = None;
        self.contrast = frame.contrast;
        if !self.contrast_locked {
            self.display_min = frame.contrast.min;
            self.display_max = frame.contrast.max;
        }
        self.frame = Some(frame);
        self.repaint();
        true
    }

    pub fn accept_frame_error(&mut self, token: u64, message: String) -> bool {
        if token != self.frame_token {
            return false;
        }
        self.frame_loading = false;
        self.frame_error = Some(message);
        true
    }

    pub fn accept_detection(&mut self, token: u64, detection: DetectGridResultV2) -> bool {
        if token == 0 || token != self.detection_token {
            return false;
        }
        self.detection_token = 0;
        self.detection_error = None;
        self.shape = detection.shape;
        self.excluded.clear();
        let [dx, dy] = overlay::drift_at(self.current_drift(), self.detection_time);
        self.drift.grid_offset = [-dx, -dy];
        self.detection = Some(detection);
        self.mark_grid_dirty();
        true
    }

    pub fn accept_detection_error(&mut self, token: u64, message: String) -> bool {
        if token == 0 || token != self.detection_token {
            return false;
        }
        self.detection_token = 0;
        self.detection_error = Some(message);
        true
    }

    pub fn accept_saved(&mut self, token: u64, captured: usize) -> bool {
        if token != self.save_token {
            return false;
        }
        self.save_error = None;
        self.saving = false;
        if self.revision == self.submitted_revision {
            self.dirty = false;
            self.drift.draft = None;
            if self.detection.is_none() {
                self.drift.grid_offset = [0.0; 2];
            }
        }
        self.save_status = Some(if self.detection.is_some() {
            format!("Alignment saved · {captured} ROI box(es). Crop can start now.")
        } else {
            "Alignment saved. Crop can start now.".to_string()
        });
        true
    }

    pub fn accept_save_error(&mut self, token: u64, message: String) -> bool {
        if token != self.save_token {
            return false;
        }
        self.save_error = Some(message);
        self.saving = false;
        true
    }

    pub fn accept_crop_started(&mut self, token: u64, request_id: String) -> bool {
        if token != self.crop.token {
            return false;
        }
        self.crop.starting = false;
        self.crop.error = None;
        self.crop.request_id = Some(request_id);
        true
    }

    pub fn accept_crop_cancelled(&mut self, token: u64, progress: Option<CropProgressV1>) -> bool {
        if token != self.crop.cancel_token {
            return false;
        }
        if let Some(progress) = progress {
            self.crop.progress = Some(progress);
        }
        true
    }

    pub fn accept_crop_error(&mut self, token: u64, message: String) -> bool {
        if token != self.crop.token {
            return false;
        }
        self.crop.starting = false;
        self.crop.error = Some(message);
        true
    }

    pub fn accept_crop_progress(&mut self, progress: CropProgressV1) -> bool {
        if self.crop.request_id.as_deref() != Some(progress.request_id.as_str()) {
            return false;
        }
        let changed = self.crop.progress.as_ref() != Some(&progress);
        if progress.status == CropStatusV1::Error {
            self.crop.error = progress
                .error
                .clone()
                .or_else(|| Some("crop failed".to_string()));
        }
        self.crop.progress = Some(progress);
        changed
    }

    pub fn repaint(&mut self) {
        let Some(frame) = &self.frame else {
            return;
        };
        let window = ContrastRangeV1 {
            min: self.display_min,
            max: self.display_max.max(self.display_min + 1),
        };
        let rgba = imaging::frame_rgba(frame, window);
        self.image.set(frame.width, frame.height, rgba);
    }

    pub fn adjust_contrast(&mut self, low: bool, delta: u32) {
        let (frame_min, frame_max) = match &self.frame {
            Some(frame) => (frame.contrast.min, frame.contrast.max),
            None => return,
        };
        let mut min = self.display_min;
        let mut max = self.display_max;
        if low {
            min = min.saturating_sub(delta);
        } else {
            max = max.saturating_add(delta).min(frame_max.max(frame_min + 1));
        }
        if min >= max {
            min = max.saturating_sub(1);
        }
        self.display_min = min;
        self.display_max = max;
        self.contrast_locked = true;
        self.repaint();
    }

    pub fn toggle_contrast_lock(&mut self) {
        // Lock pins the current display_min/max. Unlock restores this frame's raw domain.
        if self.contrast_locked {
            if let Some(frame) = &self.frame {
                self.display_min = frame.contrast.min;
                self.display_max = frame.contrast.max;
            }
        }
        self.contrast_locked = !self.contrast_locked;
        self.repaint();
    }

    pub fn reset_contrast(&mut self) {
        // Auto fits this frame's pixel distribution (falling back to raw domain if uniform)
        // and keeps Lock on so the window survives frame and position changes.
        let fitted = self
            .frame
            .as_ref()
            .map(suggested_auto_contrast)
            .unwrap_or(self.contrast);
        self.display_min = fitted.min;
        self.display_max = fitted.max;
        self.contrast_locked = true;
        self.repaint();
    }

    fn zoom_viewport(&mut self, scale: f32) {
        if scale.is_finite() {
            self.viewport_zoom = scale.clamp(1.0, 8.0);
            if self.viewport_zoom == 1.0 {
                self.viewport_pan = [0.0; 2];
            }
        }
    }

    pub(crate) fn viewport_zoom_key(&mut self, key: &rune::Key) -> bool {
        let rune::Key::Text(key) = key else {
            return false;
        };
        if self.frame.is_none() {
            return false;
        }
        let scale = match key.as_str() {
            "5" => self.viewport_zoom.max(2.0),
            "0" if self.viewport_zoom > 1.0 => 1.0,
            "=" | "+" if self.viewport_zoom > 1.0 => self.viewport_zoom * 2.0,
            "-" | "_" if self.viewport_zoom > 1.0 => self.viewport_zoom / 2.0,
            _ => return false,
        };
        if scale != self.viewport_zoom {
            self.zoom_viewport(scale);
        }
        true
    }

    fn busy(&self) -> bool {
        self.crop.active() || self.saving
    }

    pub(crate) fn can_save_grid(&self) -> bool {
        !self.busy()
            && self.detection_token == 0
            && (self.detection.is_some() || self.drift.draft.is_some())
    }

    pub(crate) fn can_detect_grid(&self) -> bool {
        !self.busy() && self.source.is_some() && self.frame.is_some() && !self.frame_loading
    }

    pub(crate) fn can_begin_crop(&self) -> bool {
        !self.busy()
            && self.frame.is_some()
            && !self.source_loading
            && self.crop_scope_error.is_none()
    }

    pub(crate) fn can_step_position(&self, forward: bool) -> bool {
        !self.busy()
            && self.axes.as_ref().is_some_and(|axes| {
                crate::app::shortcuts::adjacent_tag(&axes.positions, self.pos, forward).is_some()
            })
    }

    pub(crate) fn can_step_frame(&self, forward: bool) -> bool {
        self.axes.as_ref().is_some_and(|axes| {
            crate::app::shortcuts::adjacent_tag(&axes.times, self.time, forward).is_some()
        })
    }

    fn pan_viewport(&mut self, drag: &rune::Drag) {
        if self.viewport_zoom <= 1.0 {
            return;
        }
        if drag.phase == rune::Phase::Down {
            self.pan_origin = self.viewport_pan;
        } else if drag.cancelled() {
            self.viewport_pan = self.pan_origin;
        } else {
            let max_x = drag.w * (self.viewport_zoom - 1.0) / 2.0;
            let max_y = drag.h * (self.viewport_zoom - 1.0) / 2.0;
            self.viewport_pan = [
                (self.pan_origin[0] + drag.dx).clamp(-max_x, max_x),
                (self.pan_origin[1] + drag.dy).clamp(-max_y, max_y),
            ];
        }
    }

    pub fn seek_contrast(&mut self, low: bool, x: f32, width: f32) {
        if width <= 0.0 || self.frame.is_none() {
            return;
        }
        let value = ((x / width).clamp(0.0, 1.0) * self.contrast.max.max(1) as f32).round() as u32;
        if low {
            self.display_min = value.min(self.display_max.saturating_sub(1));
        } else {
            self.display_max = value.max(self.display_min + 1);
        }
        self.contrast_locked = true;
        self.repaint();
    }

    pub fn grid_state(detection: &DetectGridResultV2) -> GridStateV2 {
        GridStateV2 {
            enabled: detection.enabled,
            shape: detection.shape,
            tx: detection.tx,
            ty: detection.ty,
            rotation: detection.rotation,
            spacing_a: detection.spacing_a,
            spacing_b: detection.spacing_b,
            pattern_width: detection.pattern_width,
            pattern_height: detection.pattern_height,
            opacity: detection.opacity,
        }
    }

    pub fn mark_grid_dirty(&mut self) {
        self.dirty = true;
        self.revision = self.revision.wrapping_add(1);
        self.save_status = None;
    }

    pub fn discard_grid_draft(&mut self) {
        self.detection_token = 0;
        self.detection_error = None;
        self.detection = None;
        self.drift = drift::Editor::default();
        self.sync_drift_fields();
        self.excluded.clear();
        self.dirty = false;
        self.save_status = None;
        self.save_error = None;
    }

    fn base_grid(&self) -> Option<GridStateV2> {
        let mut grid = self
            .detection
            .as_ref()
            .map(Self::grid_state)
            .or_else(|| self.saved_state.as_ref().map(|saved| saved.grid.clone()))?;
        grid.tx += self.drift.grid_offset[0];
        grid.ty += self.drift.grid_offset[1];
        Some(grid)
    }

    fn preview_grid(&self) -> Option<GridStateV2> {
        let mut grid = self.base_grid()?;
        grid.enabled = self.grid_visible.unwrap_or(grid.enabled);
        grid.opacity = self.grid_opacity.unwrap_or(grid.opacity);
        Some(grid)
    }

    /// Drift-only edits reuse the existing boxes in the save worker.
    pub fn save_input(&self, workspace_path: &str) -> Option<SaveBboxInputV2> {
        let grid = self.base_grid()?;
        let excluded_patterns = if self.detection.is_some() {
            self.excluded
                .iter()
                .map(|(i, j)| PatternCoordV2 { i: *i, j: *j })
                .collect()
        } else {
            self.saved_state.as_ref()?.excluded_patterns.clone()
        };
        Some(SaveBboxInputV2 {
            workspace_path: workspace_path.to_string(),
            pos: self.pos,
            csv: self
                .detection
                .as_ref()
                .map_or_else(String::new, |detection| self.detected_csv(detection)),
            align_state: SavedAlignStateV2 {
                version: INTERFACE_VERSION,
                workspace_path: workspace_path.to_string(),
                pos: self.pos,
                grid,
                excluded_patterns,
                drift: self.current_drift().cloned(),
            },
            overwrite: true,
        })
    }

    /// Toggle the detected pattern under a ROI-local point. Returning false
    /// means the point missed every pattern.
    pub fn toggle_pattern_at(&mut self, x: f32, y: f32, w: f32, h: f32) -> bool {
        let Some(detection) = &self.detection else {
            return false;
        };
        let Some(frame) = &self.frame else {
            return false;
        };
        if w <= 0.0 || h <= 0.0 {
            return false;
        }
        let [dx, dy] = overlay::drift_at(self.current_drift(), self.time);
        let px = (f64::from(x / w * frame.width as f32) - self.drift.grid_offset[0] - dx).round();
        let py = (f64::from(y / h * frame.height as f32) - self.drift.grid_offset[1] - dy).round();
        let hit = detection
            .patterns
            .iter()
            .find(|pattern| {
                px >= f64::from(pattern.x)
                    && px < f64::from(pattern.x.saturating_add(pattern.w))
                    && py >= f64::from(pattern.y)
                    && py < f64::from(pattern.y.saturating_add(pattern.h))
            })
            .map(|pattern| (pattern.i, pattern.j));
        match hit {
            Some(key) => {
                if !self.excluded.insert(key) {
                    self.excluded.remove(&key);
                }
                self.mark_grid_dirty();
                true
            }
            None => false,
        }
    }

    pub fn crop_positions(&self) -> Vec<u32> {
        self.axes
            .as_ref()
            .map(|axes| axes.positions.clone())
            .unwrap_or_else(|| vec![self.pos])
    }
}

fn crop_status_label(status: CropStatusV1) -> &'static str {
    match status {
        CropStatusV1::Queued => "queued",
        CropStatusV1::Running => "running",
        CropStatusV1::Completed => "completed",
        CropStatusV1::Cancelled => "cancelled",
        CropStatusV1::Error => "error",
    }
}

pub fn stage(
    desktop: &crate::Desktop,
    p: Paint,
    workspace: Option<&str>,
    stage: Option<&str>,
    expert: bool,
) -> ui::Stage {
    let s = &desktop.align;
    let owned = workspace.is_some();
    let center = if owned {
        frame_view(s, p)
    } else {
        col().key("align-page").w_full().h_full().center().child(
            col()
                .max_w(420.0)
                .gap(12.0)
                .center()
                .child(ui::heading(p, "Align"))
                .child(ui::dim(p, "Open a workspace to align its acquisition."))
                .child(
                    ui::button(p, "align-open-assay", "Go to Assay", true, true).on_press(
                        |s: &mut crate::Desktop| s.select_workflow_step(crate::Route::Assay),
                    ),
                ),
        )
    };

    let mut rail = ui::right_rail_content()
        .child(frame_navigation(s, p, expert))
        .child(contrast_view(s, p))
        .child(grid_view(s, p))
        .child(drift::view(s, p))
        .child(viewport_tools(s, p))
        .child(selection_view(s, p))
        .child(action_view(s, p));
    if s.crop.progress.is_some() || s.crop.active() || s.crop.error.is_some() {
        rail = rail.child(crop_view(s, p));
    }
    if expert || s.frame.is_none() {
        rail = rail.child(source_view(desktop, p, stage, expert));
    }
    ui::Stage::instrument(center, rail)
}

fn source_view(desktop: &crate::Desktop, p: Paint, stage: Option<&str>, expert: bool) -> El {
    let s = &desktop.align;
    let enabled = s.can_change_source() && !desktop.workspace.loading;
    let source = s.source.as_ref().map_or_else(
        || desktop.workspace.source_label(),
        |source| format!("{} · {}", source.kind(), source.path()),
    );
    let mut section = ui::rail_section(p, "align-source", "Source")
        .child(ui::dim(p, source))
        .child(ui::press_if(
            enabled && s.source.is_some() && !s.source_loading,
            ui::button(p, "align-scan", "Scan source", enabled, false).w_full(),
            |s, _| s.scan_align_source(),
        ))
        .child(ui::press_if(
            enabled,
            ui::button(p, "align-source-file", "Choose file…", enabled, false).w_full(),
            |s, tx| s.open_source_file_dialog(tx),
        ))
        .child(ui::press_if(
            enabled,
            ui::button(p, "align-source-folder", "Choose folder…", enabled, false).w_full(),
            |s, tx| s.open_source_folder_dialog(tx),
        ))
        .child(ui::dim(
            p,
            format!("Workspace stage: {}", stage.unwrap_or("unknown")),
        ));
    if expert {
        section = section.child(ui::press_if(
            true,
            ui::button(
                p,
                "align-source-preview-fields",
                "Preview source path…",
                true,
                false,
            )
            .w_full()
            .expanded(s.source_fields_open),
            |s, _| s.align.source_fields_open = !s.align.source_fields_open,
        ));
        if s.source_fields_open {
            section = section.child(crate::workspace::source_preview_fields(desktop, p, enabled));
        }
    }
    if let Some(error) = &desktop.workspace.error {
        section = section.child(ui::error(p, "align-workspace-error", error.clone()));
    }
    section
}

fn frame_view(s: &AlignState, p: Paint) -> El {
    let mut frame = el()
        .key("align-preview")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .center()
        .clip_soft(0.0)
        .on_magnify(|s: &mut crate::Desktop, event, tx| {
            if s.align.frame.is_some() {
                s.align
                    .zoom_viewport(s.align.viewport_zoom * (1.0 + event.delta));
                tx.instant();
                true
            } else {
                false
            }
        });
    if let Some(image) = &s.frame {
        let ratio = image.width as f32 / image.height.max(1) as f32;
        let mut canvas = el()
            .key("align-canvas")
            .aspect_fit(ratio)
            .scale(s.viewport_zoom)
            .offset(s.viewport_pan[0], s.viewport_pan[1])
            .image_filter(rune::ImageFilter::Linear)
            .pixels(&s.image)
            .on_drag(|s: &mut crate::Desktop, drag, tx| {
                s.align.pan_viewport(drag);
                tx.instant();
            })
            .on_press_tx(|s: &mut crate::Desktop, tx| {
                if let Some(point) = tx.press_point() {
                    s.align_toggle_pattern(point.x, point.y, point.w, point.h);
                }
            })
            .role("img")
            .label("Alignment frame");
        if let Some(grid) = s.preview_grid().filter(|grid| grid.enabled) {
            let saved = s.saved_state.as_ref().filter(|_| s.detection.is_none());
            if let Some(scene) = overlay::scene(
                &grid,
                s.current_drift(),
                s.time,
                (image.width, image.height),
                |i, j| {
                    if let Some(saved) = saved {
                        saved
                            .excluded_patterns
                            .iter()
                            .any(|point| point.i == i && point.j == j)
                    } else {
                        s.excluded.contains(&(i, j))
                    }
                },
            ) {
                canvas = canvas.child(
                    rune::canvas(scene)
                        .key("align-grid-overlay")
                        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                        .inert(),
                );
            }
        }
        frame = frame.child(canvas);
    } else {
        frame = frame.child(ui::dim(
            p,
            if s.frame_loading || s.source_loading {
                "Loading frame…"
            } else {
                "No frame loaded. Choose a source or scan it in the instrument rail."
            },
        ));
    }
    let position = s
        .axes
        .as_ref()
        .and_then(|axes| {
            axes.positions
                .iter()
                .position(|pos| *pos == s.pos)
                .map(|index| format!("{} ({}/{})", s.pos, index + 1, axes.positions.len()))
        })
        .unwrap_or_else(|| s.pos.to_string());
    let saved = if s.dirty {
        "UNSAVED CHANGES"
    } else if s.saved_state.is_some() {
        "SAVED"
    } else {
        "NOT SAVED"
    };
    let dimensions = s
        .frame
        .as_ref()
        .map(|frame| format!("{} × {} PX", frame.width, frame.height))
        .unwrap_or_else(|| "NO FRAME".to_string());
    let mut page = col()
        .key("align-page")
        .w_full()
        .h_full()
        .min_h(0.0)
        .padding(24.0)
        .gap(32.0);
    if let Some(error) = &s.source_error {
        page = page.child(ui::error(p, "align-source-error", error.clone()));
    }
    if let Some(error) = &s.frame_error {
        page = page.child(ui::error(p, "align-frame-error", error.clone()));
    }
    page.child(frame).child(
        row()
            .w_full()
            .justify_between()
            .child(
                text(format!("POSITION {position} · {saved}"))
                    .font(ui::CAPTION)
                    .color(p.t.text_secondary),
            )
            .child(text(dimensions).font(ui::CAPTION).color(p.t.text_secondary)),
    )
}

fn viewport_tools(s: &AlignState, p: Paint) -> El {
    let zoomed = s.viewport_zoom > 1.0;
    ui::rail_section(p, "align-tools", "Tool")
        .child(ui::press_if(
            s.frame.is_some(),
            ui::chip(p, "align-magnifier", "Magnifier", zoomed)
                .w_full()
                .shortcut_hint("5")
                .checked(zoomed),
            move |s, _| s.align.zoom_viewport(if zoomed { 1.0 } else { 2.0 }),
        ))
        .child(ui::press_if(
            zoomed,
            ui::button(p, "align-fit-viewport", "Fit image", true, false)
                .w_full()
                .shortcut_hint("0"),
            |s, _| s.align.zoom_viewport(1.0),
        ))
}

fn frame_navigation(s: &AlignState, p: Paint, expert: bool) -> El {
    let positions = s
        .axes
        .as_ref()
        .map(|a| a.positions.as_slice())
        .unwrap_or_default();
    let channels = s
        .axes
        .as_ref()
        .map(|a| a.channels.as_slice())
        .unwrap_or_default();
    let times = s
        .axes
        .as_ref()
        .map(|a| a.times.as_slice())
        .unwrap_or_default();
    let zs = s
        .axes
        .as_ref()
        .map(|a| a.z_slices.as_slice())
        .unwrap_or_default();
    let channel = channels
        .iter()
        .position(|value| *value == s.channel)
        .unwrap_or(0);
    let time = times.iter().position(|value| *value == s.time).unwrap_or(0);
    let mut section = ui::rail_section(p, "align-navigation", "Navigation");
    if expert {
        let pos = positions
            .iter()
            .position(|value| *value == s.pos)
            .unwrap_or(0);
        section = section.child(ui::dim(p, "Position")).child(
            row()
                .w_full()
                .gap(8.0)
                .child(ui::press_if(
                    pos > 0,
                    ui::top_icon(p, "align-pos-prev", "‹", "Previous position"),
                    |s, _| s.align_step_position(false),
                ))
                .child(ui::dim(p, format!("{} ({}/{})", s.pos, pos + 1, positions.len())).grow(1.0))
                .child(ui::press_if(
                    pos + 1 < positions.len(),
                    ui::top_icon(p, "align-pos-next", "›", "Next position"),
                    |s, _| s.align_step_position(true),
                )),
        );
    }

    section = section.child(ui::dim(p, "Channel")).child(
        row()
            .w_full()
            .gap(8.0)
            .items_center()
            .child(ui::press_if(
                channel > 0,
                ui::top_icon(p, "align-channel-prev", "‹", "Previous channel"),
                |s, _| s.align_step_channel(false),
            ))
            .child(
                ui::dim(p, axis_label(s.channel, channel, channels.len()))
                    .key("align-channel")
                    .grow(1.0)
                    .h(28.0)
                    .align_y(rune::Align::Center)
                    .px(10.0)
                    .border(1.0, p.t.card_border),
            )
            .child(ui::press_if(
                channel + 1 < channels.len(),
                ui::top_icon(p, "align-channel-next", "›", "Next channel"),
                |s, _| s.align_step_channel(true),
            )),
    );
    section = section
        .child(
            row()
                .w_full()
                .justify_between()
                .child(ui::dim(p, "Frame"))
                .child(ui::dim(p, axis_label(s.time, time, times.len())).key("align-time")),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(ui::press_if(
                    time > 0,
                    ui::top_icon(p, "align-time-prev", "‹", "Previous frame"),
                    |s, _| s.align_step_time(false),
                ))
                .child(
                    axis_track(
                        p,
                        "align-time-track",
                        time,
                        times.len(),
                        "Frame",
                        times.len() > 1,
                        |s, value, max| s.align_seek_time(value, max),
                    )
                    .grow(1.0),
                )
                .child(ui::press_if(
                    time + 1 < times.len(),
                    ui::top_icon(p, "align-time-next", "›", "Next frame"),
                    |s, _| s.align_step_time(true),
                )),
        );
    if expert && !zs.is_empty() {
        let index = zs.iter().position(|value| *value == s.z).unwrap_or(0);
        section = section.child(ui::dim(p, "Z")).child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(ui::press_if(
                    index > 0,
                    ui::top_icon(p, "align-z-prev", "‹", "Previous Z slice"),
                    |s, _| s.align_step_z(false),
                ))
                .child(ui::dim(p, axis_label(s.z, index, zs.len())).grow(1.0))
                .child(ui::press_if(
                    index + 1 < zs.len(),
                    ui::top_icon(p, "align-z-next", "›", "Next Z slice"),
                    |s, _| s.align_step_z(true),
                )),
        );
    }
    section
}

fn axis_label(value: u32, index: usize, count: usize) -> String {
    if count == 0 {
        "—".to_string()
    } else {
        format!("{} ({}/{count})", value, index + 1)
    }
}

pub(crate) fn axis_track(
    p: Paint,
    key: &'static str,
    index: usize,
    count: usize,
    label: &'static str,
    enabled: bool,
    set: impl Fn(&mut crate::Desktop, f32, f32) + Copy + 'static,
) -> El {
    let max = count.saturating_sub(1) as f32;
    let index = (index as f32).clamp(0.0, max);
    let fraction = index / max.max(1.0);
    let track = col()
        .key(key)
        .min_w(0.0)
        .h(28.0)
        .justify_center()
        .px(8.0)
        .role("slider")
        .label(label)
        .range_value(f64::from(index), 0.0, f64::from(max))
        .child(
            row()
                .w_full()
                .h(4.0)
                .fill(p.t.control_track)
                .items_center()
                .child(el().w_frac(fraction).h_full().fill(p.accent))
                .child(
                    el().size(16.0, 16.0)
                        .ml(-8.0)
                        .fill(p.t.card)
                        .border(1.0, p.t.card_border),
                ),
        );
    if !enabled {
        return track.disabled(true);
    }
    track
        .range_step(1.0)
        .on_press_tx(move |s, tx| {
            if let Some(point) = tx.press_point().filter(|point| point.w > 16.0) {
                set(
                    s,
                    ((point.x - 8.0) / (point.w - 16.0)).clamp(0.0, 1.0) * max,
                    max,
                );
            }
        })
        .on_drag(move |s, drag, _| {
            if drag.w > 16.0 && !drag.cancelled() {
                set(
                    s,
                    ((drag.x - 8.0) / (drag.w - 16.0)).clamp(0.0, 1.0) * max,
                    max,
                );
            }
        })
        .on_step(move |s, steps, _| set(s, (index + steps as f32).clamp(0.0, max), max))
        .on_set_value(move |s, value, _| set(s, (value as f32).clamp(0.0, max), max))
        .on_key(move |s, event, _| {
            if event.mods.cmd
                || event.mods.ctrl
                || event.mods.logo
                || event.mods.shift
                || event.mods.alt
            {
                return false;
            }
            let value = match event.key {
                rune::Key::Left | rune::Key::Down => index - 1.0,
                rune::Key::Right | rune::Key::Up => index + 1.0,
                rune::Key::Home => 0.0,
                rune::Key::End => max,
                _ => return false,
            };
            set(s, value.clamp(0.0, max), max);
            true
        })
}

fn suggested_auto_contrast(frame: &FrameV1) -> ContrastRangeV1 {
    let domain = frame.contrast;
    if frame.pixels.is_empty() {
        return domain;
    }
    const SAMPLE_SIZE: usize = 2048;
    let mut sample: Vec<u16> = if frame.pixels.len() <= SAMPLE_SIZE {
        frame.pixels.clone()
    } else {
        let step = frame.pixels.len() as f64 / SAMPLE_SIZE as f64;
        (0..SAMPLE_SIZE)
            .map(|index| {
                let pos = ((index as f64) * step).floor() as usize;
                frame.pixels[pos.min(frame.pixels.len() - 1)]
            })
            .collect()
    };
    sample.sort_unstable();
    let last = sample.len().saturating_sub(1) as f64;
    let raw_min = u32::from(sample[(0.001 * last).floor() as usize]);
    let raw_max = u32::from(sample[(0.999 * last).floor() as usize]);
    if raw_max <= raw_min {
        return domain;
    }
    let min = raw_min.clamp(domain.min, domain.max.saturating_sub(1));
    let max = raw_max.clamp(min.saturating_add(1), domain.max.max(min.saturating_add(1)));
    ContrastRangeV1 { min, max }
}

fn contrast_view(s: &AlignState, p: Paint) -> El {
    let controls = row()
        .w_full()
        .gap(8.0)
        .child(
            ui::checkbox(p, "align-contrast-lock", "Lock", s.contrast_locked)
                .grow(1.0)
                .label("Lock contrast")
                .on_press(|s: &mut crate::Desktop| s.align.toggle_contrast_lock()),
        )
        .child(ui::press_if(
            s.frame.is_some(),
            ui::button(p, "align-contrast-auto", "Auto", true, false).grow(1.0),
            |s, _| s.align.reset_contrast(),
        ));
    let mut section = ui::rail_section(p, "align-contrast", "Contrast")
        .child(ui::dim(
            p,
            "Display only. Analysis uses the original intensities.",
        ))
        .child(controls);
    for (low, name, key, value) in [
        (true, "Min", "align-contrast-low", s.display_min),
        (false, "Max", "align-contrast-high", s.display_max),
    ] {
        let max = s.contrast.max.max(1);
        section = section
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .child(ui::dim(p, name))
                    .child(ui::dim(p, value.to_string())),
            )
            .child(
                axis_track(
                    p,
                    key,
                    value as usize,
                    max as usize + 1,
                    name,
                    s.frame.is_some(),
                    move |s, value, max| s.align.seek_contrast(low, value, max),
                )
                .w_full(),
            );
    }
    section
}

fn grid_view(s: &AlignState, p: Paint) -> El {
    let mut section = ui::rail_section(p, "align-grid", "Grid");
    let grid = s.preview_grid();
    let visible = grid.as_ref().is_some_and(|grid| grid.enabled);
    let opacity = (grid.as_ref().map(|grid| grid.opacity).unwrap_or(0.35) * 100.0).round() as usize;
    section = section
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(ui::press_if(
                    grid.is_some(),
                    ui::checkbox(p, "align-grid-show", "Show", visible)
                        .grow(1.0)
                        .label("Show grid"),
                    move |s, _| s.align.grid_visible = Some(!visible),
                ))
                .child(ui::press_if(
                    grid.is_some(),
                    ui::button(p, "align-grid-reset", "Reset", true, false).grow(1.0),
                    |s, _| {
                        s.align.grid_visible = None;
                        s.align.grid_opacity = None;
                    },
                )),
        )
        .child(
            row()
                .w_full()
                .justify_between()
                .child(ui::dim(p, "Opacity"))
                .child(ui::dim(p, format!("{opacity}%"))),
        )
        .child(
            axis_track(
                p,
                "align-grid-opacity",
                opacity,
                101,
                "Grid opacity",
                grid.is_some(),
                |s, value, max| s.align.grid_opacity = Some(f64::from(value / max)),
            )
            .w_full(),
        );
    let mut shapes = row().w_full();
    for (key, shape, label) in [
        ("align-shape-square", GridShapeV1::Square, "Square"),
        ("align-shape-hex", GridShapeV1::Hex, "Hex"),
        ("align-shape-rect", GridShapeV1::Rect, "Rect"),
    ] {
        shapes = shapes.child(
            ui::chip(p, key, label, s.shape == shape)
                .grow(1.0)
                .on_press(move |s: &mut crate::Desktop| s.set_align_shape(shape)),
        );
    }
    section = section
        .child(ui::dim(p, "Grid shape"))
        .child(shapes)
        .child(ui::press_if(
            s.can_detect_grid(),
            ui::button(p, "align-detect", "Auto-detect", true, false).w_full(),
            |s, _| s.detect_align_grid(),
        ))
        .child(ui::press_if(
            s.axes.is_some(),
            ui::button(p, "align-load-saved", "Load saved state", true, false).w_full(),
            |s, _| s.load_saved_align(),
        ));
    if let Some(detection) = &s.detection {
        section = section.child(ui::dim(
            p,
            format!(
                "{} patterns · {} islands · confidence {:.2} · residual {:.1}px",
                detection.count, detection.islands, detection.confidence, detection.residual_px
            ),
        ));
    }
    if let Some(error) = &s.detection_error {
        section = section.child(ui::error(p, "align-detect-error", error.clone()));
    }
    section
}

fn selection_view(s: &AlignState, p: Paint) -> El {
    let mut section = ui::rail_section(p, "align-selection", "Selection");
    if let Some(detection) = &s.detection {
        section = section
            .child(ui::dim(
                p,
                "Click a pattern in the image to include or exclude it.",
            ))
            .child(ui::dim(
                p,
                format!("{} of {} excluded", s.excluded.len(), detection.count),
            ));
    }
    section.child(ui::press_if(
        !s.excluded.is_empty(),
        ui::button(p, "align-clear-excluded", "Reset exclusions", true, false).w_full(),
        |s, _| s.align_clear_exclusions(),
    ))
}

fn action_view(s: &AlignState, p: Paint) -> El {
    let mut section = ui::rail_section(p, "align-action", "Action")
        .child(ui::press_if(
            s.can_save_grid(),
            ui::button(p, "align-save", "Save", true, false)
                .w_full()
                .shortcut_hint(ui::command_hint("S")),
            |s, _| s.save_alignment(),
        ))
        .child(ui::press_if(
            s.can_step_position(false),
            ui::button(p, "align-back", "Back", true, false)
                .w_full()
                .shortcut_hint(ui::command_hint("←")),
            |s, _| s.align_step_position(false),
        ))
        .child(ui::press_if(
            s.can_step_position(true),
            ui::button(p, "align-next", "Next", true, false)
                .w_full()
                .shortcut_hint(ui::command_hint("→")),
            |s, _| s.align_step_position(true),
        ))
        .child(ui::press_if(
            s.can_begin_crop(),
            ui::button(p, "align-crop-start", "Crop", true, true)
                .w_full()
                .shortcut_hint(ui::command_hint("C")),
            |s, _| s.start_crop(),
        ));
    if let Some(status) = &s.save_status {
        section = section.child(ui::status(p, "align-save-status", status.clone()));
    }
    if let Some(error) = &s.save_error {
        section = section.child(ui::error(p, "align-save-error", error.clone()));
    }
    if let Some(error) = &s.crop_scope_error {
        section = section.child(ui::error(
            p,
            "align-crop-scope-error",
            format!("Check the assay Samples before cropping. {error}"),
        ));
    }
    section
}

fn crop_view(s: &AlignState, p: Paint) -> El {
    let mut section = ui::rail_section(p, "align-crop", "ROI crop");
    if let Some(progress) = &s.crop.progress {
        let fraction = if progress.total_positions == 0 {
            0.0
        } else {
            progress.completed_positions as f32 / progress.total_positions as f32
        };
        section = section
            .child(ui::dim(
                p,
                format!(
                    "{} · {}/{} positions · {}/{} ROIs",
                    crop_status_label(progress.status),
                    progress.completed_positions,
                    progress.total_positions,
                    progress.completed_rois,
                    progress.total_rois,
                ),
            ))
            .child(ui::progress_bar(p, "align-crop-progress", fraction));
        if let Some(message) = &progress.message {
            section = section.child(ui::status(p, "align-crop-message", message.clone()));
        }
    }
    if s.crop.active() {
        section = section.child(
            ui::button(p, "align-crop-cancel", "Cancel crop", true, false)
                .w_full()
                .on_press(|s: &mut crate::Desktop| s.cancel_crop()),
        );
    }
    if let Some(error) = &s.crop.error {
        section = section.child(ui::error(p, "align-crop-error", error.clone()));
    }
    section
}

#[cfg(test)]
mod tests {
    #![allow(clippy::field_reassign_with_default)]

    use super::*;
    use lisca_native::PatternBoxV2;

    fn frame() -> FrameV1 {
        FrameV1::new(8, 8, vec![100; 64], ContrastRangeV1 { min: 0, max: 200 })
    }

    fn detection() -> DetectGridResultV2 {
        DetectGridResultV2 {
            version: INTERFACE_VERSION,
            enabled: true,
            shape: GridShapeV1::Rect,
            tx: 0.0,
            ty: 0.0,
            rotation: 0.0,
            spacing_a: 4.0,
            spacing_b: 4.0,
            pattern_width: 2.0,
            pattern_height: 2.0,
            opacity: 0.4,
            count: 2,
            islands: 2,
            confidence: 0.9,
            residual_px: 0.2,
            csv: "roi,x,y,w,h\n0,1,1,2,2\n1,5,5,2,2\n".to_string(),
            patterns: vec![
                PatternBoxV2 {
                    roi: 0,
                    i: 0,
                    j: 0,
                    x: 1,
                    y: 1,
                    w: 2,
                    h: 2,
                },
                PatternBoxV2 {
                    roi: 1,
                    i: 1,
                    j: 0,
                    x: 5,
                    y: 5,
                    w: 2,
                    h: 2,
                },
            ],
        }
    }

    #[test]
    fn a_new_source_clears_stale_frames_and_detection() {
        let mut align = AlignState::default();
        align.frame = Some(frame());
        align.detection = Some(detection());
        let changed = align.set_source(SourceDescriptorV1::Folder {
            path: "/data".to_string(),
            subfolder_template: "Pos{p}".to_string(),
            filename_template: "img_{t}_{c}_{z}.png".to_string(),
        });
        assert!(changed);
        assert!(align.frame.is_none());
        assert!(align.detection.is_none());
        assert!(!align.set_source(SourceDescriptorV1::Folder {
            path: "/data".to_string(),
            subfolder_template: "Pos{p}".to_string(),
            filename_template: "img_{t}_{c}_{z}.png".to_string(),
        }));
    }

    #[test]
    fn locking_auto_contrast_keeps_the_display_range_on_subsequent_frames() {
        let mut align = AlignState::default();
        assert!(align.accept_frame(0, frame()));
        assert_eq!(align.display_max, 200);
        align.display_min = 20;
        align.display_max = 150;
        align.toggle_contrast_lock();
        assert!(align.contrast_locked);
        let next = FrameV1::new(8, 8, vec![150; 64], ContrastRangeV1 { min: 10, max: 400 });
        align.frame_token = 1;
        assert!(align.accept_frame(1, next));
        assert_eq!(align.display_min, 20);
        assert_eq!(align.display_max, 150);
        align.reset_contrast();
        assert_eq!(align.display_min, 10);
        assert_eq!(align.display_max, 400);
        assert!(align.contrast_locked);
        align.toggle_contrast_lock();
        assert!(!align.contrast_locked);
        assert_eq!(align.display_min, 10);
        assert_eq!(align.display_max, 400);
    }

    #[test]
    fn excluded_patterns_and_save_input_round_trip() {
        let mut align = AlignState::default();
        align.frame = Some(frame());
        align.detection = Some(detection());
        assert!(align.toggle_pattern_at(1.5 / 8.0 * 8.0, 1.5 / 8.0 * 8.0, 8.0, 8.0));
        assert!(align.excluded.contains(&(0, 0)));
        let input = align.save_input("/w").expect("save input");
        assert_eq!(input.workspace_path, "/w");
        assert_eq!(
            input.align_state.excluded_patterns,
            vec![PatternCoordV2 { i: 0, j: 0 }]
        );
        assert_eq!(input.csv, "roi,x,y,w,h\n0,5,5,2,2\n");
        assert!(align.toggle_pattern_at(1.0, 1.0, 8.0, 8.0));
        assert!(align.excluded.is_empty());
    }

    #[test]
    fn a_discarded_detection_cannot_restore_an_old_draft() {
        let mut align = AlignState::default();
        align.detection_token = 53;
        align.discard_grid_draft();
        assert!(!align.accept_detection(53, detection()));
        assert!(align.detection.is_none());
        assert!(!align.dirty);
    }

    #[test]
    fn contrast_clamps_to_a_nonzero_window() {
        let mut align = AlignState::default();
        align.frame = Some(frame());
        align.accept_frame(0, frame());
        align.adjust_contrast(true, 1000);
        assert!(align.display_min < align.display_max);
    }

    #[test]
    fn manual_contrast_edit_locks_across_subsequent_frames() {
        let mut align = AlignState::default();
        assert!(align.accept_frame(0, frame()));
        assert!(!align.contrast_locked);
        align.seek_contrast(false, 50.0, 100.0);
        assert!(align.contrast_locked);
        let edited_max = align.display_max;
        let next = FrameV1::new(8, 8, vec![150; 64], ContrastRangeV1 { min: 10, max: 400 });
        align.frame_token = 1;
        assert!(align.accept_frame(1, next));
        assert_eq!(align.display_max, edited_max);
    }
}
