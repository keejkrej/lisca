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
use crate::ui::{self, axis_track, Paint};

mod drift;
mod geometry;
mod overlay;
mod variation;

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

    pub pos: u32,
    pub channel: u32,
    pub time: u32,
    pub z: u32,
    navigation_picker: Option<Axis>,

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

    grid: GridStateV2,
    template_grid: GridStateV2,
    pub detect_shape: Option<GridShapeV1>,
    geometry: geometry::Editor,
    pub(crate) variation: variation::Variation,
    rebuild_boxes: bool,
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
            pos: 0,
            channel: 0,
            time: 0,
            z: 0,
            navigation_picker: None,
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
            grid: geometry::default_grid(),
            template_grid: geometry::default_grid(),
            detect_shape: None,
            geometry: geometry::Editor::default(),
            variation: variation::Variation::default(),
            rebuild_boxes: false,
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
        if self.frame_index() != previous || axes.positions.is_empty() {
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
        self.frame = None;
        self.frame_error = Some(message);
        true
    }

    pub fn accept_detection(&mut self, token: u64, detection: DetectGridResultV2) -> bool {
        if token == 0 || token != self.detection_token {
            return false;
        }
        self.detection_token = 0;
        self.detection_error = None;
        self.excluded.clear();
        let [dx, dy] = overlay::drift_at(self.current_drift(), self.detection_time);
        let opacity = self.grid.opacity;
        self.grid = Self::grid_state(&detection);
        self.grid.enabled = true;
        self.grid.opacity = opacity;
        self.grid.tx -= dx;
        self.grid.ty -= dy;
        self.sync_geometry();
        self.rebuild_boxes = true;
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

    pub fn accept_saved(&mut self, token: u64) -> bool {
        if token != self.save_token {
            return false;
        }
        self.save_error = None;
        self.saving = false;
        if self.revision == self.submitted_revision {
            self.dirty = false;
            self.drift.draft = None;
            self.rebuild_boxes = false;
        }
        self.save_status = Some("Alignment saved".to_string());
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
        if self.select_tool_key(key) {
            return true;
        }
        let scale = match key.as_str() {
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
        self.can_edit_grid()
    }

    fn can_edit_grid(&self) -> bool {
        !self.busy()
            && self.detection_token == 0
            && self.frame.is_some()
            && !self.frame_loading
            && self.frame_error.is_none()
            && !self.source_loading
            && self.source_error.is_none()
    }

    pub(crate) fn can_detect_grid(&self) -> bool {
        self.can_edit_grid() && self.source.is_some()
    }

    pub(crate) fn can_begin_crop(&self) -> bool {
        self.can_edit_grid() && self.crop_scope_error.is_none()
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
            shape: geometry::canonical_shape(detection.shape),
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
        self.variation.dismiss();
        self.dirty = true;
        self.revision = self.revision.wrapping_add(1);
        self.save_status = None;
    }

    pub(crate) fn begin_position(&mut self, pos: u32) {
        // An unaligned position starts with the previous grid. Its selections
        // and drift always belong to this position alone.
        self.template_grid = self.grid.clone();
        self.pos = pos;
        self.saved_state = None;
        self.discard_grid_draft();
        self.frame = None;
        self.frame_error = None;
    }

    pub fn discard_grid_draft(&mut self) {
        self.detection_token = 0;
        self.detection_error = None;
        self.detection = None;
        self.variation.dismiss();
        self.drift = drift::Editor::default();
        self.grid = self
            .saved_state
            .as_ref()
            .map(|saved| saved.grid.clone())
            .unwrap_or_else(|| self.template_grid.clone());
        self.grid.shape = geometry::canonical_shape(self.grid.shape);
        self.excluded = self
            .saved_state
            .iter()
            .flat_map(|saved| &saved.excluded_patterns)
            .map(|point| (point.i, point.j))
            .collect();
        self.rebuild_boxes = false;
        self.sync_drift_fields();
        self.dirty = false;
        self.save_status = None;
        self.save_error = None;
    }

    pub(crate) fn load_snapshot(&mut self, saved: Option<SavedAlignStateV2>) {
        self.saved_state = saved;
        if !self.dirty {
            let status = self.save_status.take();
            self.discard_grid_draft();
            self.save_status = status;
        }
    }

    pub(crate) fn reuse_bbox(&self) -> bool {
        self.saved_state.is_some() && !self.rebuild_boxes
    }

    fn layout(&self, time: u32) -> Option<overlay::Layout> {
        let frame = self.frame.as_ref()?;
        overlay::layout(
            &self.grid,
            self.current_drift(),
            time,
            (frame.width, frame.height),
        )
    }

    /// Keep existing ROI numbers for drift-only edits. After geometry or selection
    /// edits, export the same visible boxes as the overlay at the reference time.
    pub fn save_input(&self, workspace_path: &str) -> Option<SaveBboxInputV2> {
        let csv = if self.reuse_bbox() {
            String::new()
        } else {
            let reference = self
                .current_drift()
                .map_or(self.time, |drift| drift.reference_time);
            let mut boxes = self.layout(reference)?.patterns;
            boxes.retain(|b| !self.excluded.contains(&(b.i, b.j)));
            if boxes.is_empty() {
                return None;
            }
            lisca::aligner::pattern_csv(&boxes)
        };
        Some(SaveBboxInputV2 {
            workspace_path: workspace_path.to_string(),
            pos: self.pos,
            csv,
            align_state: SavedAlignStateV2 {
                version: INTERFACE_VERSION,
                workspace_path: workspace_path.to_string(),
                pos: self.pos,
                grid: self.grid.clone(),
                excluded_patterns: self
                    .excluded
                    .iter()
                    .map(|&(i, j)| PatternCoordV2 { i, j })
                    .collect(),
                drift: self.current_drift().cloned(),
            },
            overwrite: true,
        })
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

pub fn stage(s: &AlignState, p: Paint, expert: bool) -> ui::Stage {
    let center = if let Some(error) = s.source_error.as_ref().or(s.frame_error.as_ref()) {
        if s.source.is_none() || crate::workspace::missing_data(error) {
            crate::workspace::missing_data_view(p, "align-page")
        } else {
            ui::stage_message(
                p,
                "align-page",
                "Could not load acquisition",
                error,
                Some(crate::Route::Metadata),
            )
        }
    } else if s
        .axes
        .as_ref()
        .is_some_and(|axes| axes.positions.is_empty())
    {
        ui::stage_message(
            p,
            "align-page",
            "Data not found",
            s.crop_scope_error.as_deref().unwrap_or(
                "None of the positions in Metadata are in this source. Check the sample positions.",
            ),
            Some(crate::Route::Metadata),
        )
    } else if s.frame_loading || s.source_loading || s.frame.is_none() {
        ui::stage_message(p, "align-page", "Loading frame…", "", None)
    } else {
        frame_view(s, p)
    };

    let mut rail = ui::right_rail_content()
        .child(frame_navigation(s, p, expert))
        .child(contrast_view(s, p));
    if expert {
        rail = rail.child(geometry::fields(s, p)).child(drift::view(s, p));
    }
    rail = rail
        .child(grid_view(s, p))
        .child(geometry::tools(s, p))
        .child(geometry::selection(s, p))
        .child(action_view(s, p));
    ui::Stage::instrument(center, rail)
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
            .clip_soft(0.0)
            .on_drag(|s: &mut crate::Desktop, drag, tx| {
                s.align.drag_grid(drag);
                tx.instant();
            })
            .role("img")
            .label("Alignment frame");
        if s.grid.enabled {
            if let Some(scene) = overlay::scene(
                &s.grid,
                s.current_drift(),
                s.time,
                (image.width, image.height),
                |i, j| s.excluded.contains(&(i, j)),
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
    let page = col()
        .key("align-page")
        .w_full()
        .h_full()
        .min_h(0.0)
        .padding(24.0)
        .gap(32.0);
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

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Axis {
    Position,
    Channel,
    Frame,
    Plane,
}

impl AlignState {
    pub(crate) fn axis_tags(&self, axis: Axis) -> &[u32] {
        let Some(scan) = &self.axes else { return &[] };
        match axis {
            Axis::Position => &scan.positions,
            Axis::Channel => &scan.channels,
            Axis::Frame => &scan.times,
            Axis::Plane => &scan.z_slices,
        }
    }

    pub(crate) fn close_picker(&mut self) {
        self.navigation_picker = None;
    }
}

fn frame_navigation(s: &AlignState, p: Paint, expert: bool) -> El {
    let mut section = ui::rail_section(p, "align-navigation", "Navigation");
    for (axis, title, value, keys) in [
        (
            Axis::Position,
            "Position",
            s.pos,
            [
                "align-position-picker",
                "align-pos-prev",
                "align-pos-next",
                "",
            ],
        ),
        (
            Axis::Channel,
            "Channel",
            s.channel,
            [
                "align-channel",
                "align-channel-prev",
                "align-channel-next",
                "",
            ],
        ),
        (
            Axis::Frame,
            "Frame",
            s.time,
            [
                "align-time",
                "align-time-prev",
                "align-time-next",
                "align-time-track",
            ],
        ),
        (
            Axis::Plane,
            "Z plane",
            s.z,
            ["align-z", "align-z-prev", "align-z-next", "align-z-track"],
        ),
    ] {
        if !expert && matches!(axis, Axis::Position | Axis::Plane) {
            continue;
        }
        let labels = s
            .axes
            .as_ref()
            .filter(|_| axis == Axis::Position)
            .map(|axes| axes.position_labels.as_slice())
            .unwrap_or_default();
        section = section.child(
            ui::AxisControl {
                keys,
                title,
                tags: s.axis_tags(axis),
                labels,
                value,
                enabled: !s.busy() && !s.source_loading,
                expanded: s.navigation_picker == Some(axis),
            }
            .view(
                p,
                move |state| {
                    let picker = &mut state.align.navigation_picker;
                    *picker = (*picker != Some(axis)).then_some(axis);
                },
                move |state, index| {
                    if let Some(&tag) = state.align.axis_tags(axis).get(index) {
                        state.choose_align_axis(axis, tag);
                    }
                },
            ),
        );
    }
    section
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
        .child(ui::press_if(
            s.frame.is_some(),
            ui::checkbox(p, "align-contrast-lock", "Lock", s.contrast_locked)
                .grow(1.0)
                .label("Lock contrast"),
            |s, _| s.align.toggle_contrast_lock(),
        ))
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
    let ready = s.can_edit_grid();
    let visible = s.grid.enabled;
    let opacity = (s.grid.opacity * 100.0).round() as usize;
    section = section
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(ui::press_if(
                    ready,
                    ui::checkbox(p, "align-grid-show", "Show", visible)
                        .grow(1.0)
                        .label("Show grid"),
                    move |s, _| {
                        s.align.grid.enabled = !visible;
                        s.align.mark_grid_dirty();
                    },
                ))
                .child(ui::press_if(
                    ready,
                    ui::button(p, "align-grid-reset", "Reset", true, false).grow(1.0),
                    |s, _| s.align.reset_grid(),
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
                ready,
                |s, value, max| {
                    s.align.grid.opacity = f64::from(value / max);
                    s.align.mark_grid_dirty();
                },
            )
            .w_full(),
        );
    let mut shapes = row().w_full().gap(4.0);
    for (key, shape, label) in [
        ("align-shape-square", GridShapeV1::Rect, "Square"),
        ("align-shape-hex", GridShapeV1::Hex, "Hex"),
    ] {
        shapes = shapes.child(ui::press_if(
            ready,
            ui::chip(p, key, label, s.grid.shape == shape).grow(1.0),
            move |s, _| s.align.set_shape(shape),
        ));
    }
    let mut detect = row().w_full().gap(4.0);
    for (key, shape, label) in [
        ("align-detect-auto", None, "Auto"),
        ("align-detect-square", Some(GridShapeV1::Rect), "Square"),
        ("align-detect-hex", Some(GridShapeV1::Hex), "Hex"),
    ] {
        detect = detect.child(ui::press_if(
            ready,
            ui::chip(p, key, label, s.detect_shape == shape).grow(1.0),
            move |s, _| s.align.detect_shape = shape,
        ));
    }
    section = section
        .child(ui::dim(p, "Grid shape"))
        .child(shapes)
        .child(ui::press_if(
            s.can_detect_grid(),
            ui::button(
                p,
                "align-detect",
                if s.detection_token == 0 {
                    "Auto-detect"
                } else {
                    "Detecting…"
                },
                true,
                false,
            )
            .w_full(),
            |s, _| s.detect_align_grid(),
        ))
        .child(ui::dim(p, "Detect shape"))
        .child(detect);
    if let Some(detection) = &s.detection {
        let warning = if detection.confidence < 0.7 {
            "Low confidence. Check the grid before saving. "
        } else {
            ""
        };
        section = section.child(ui::dim(
            p,
            format!(
                "{warning}{} patterns · {:.0}% confidence",
                detection.count,
                detection.confidence * 100.0
            ),
        ));
    }
    if let Some(error) = &s.detection_error {
        section = section.child(ui::error(p, "align-detect-error", error.clone()));
    }
    section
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
    if let Some(progress) = s.crop.progress.as_ref().filter(|_| s.crop.active()) {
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
    if let Some(error) = s.crop_scope_error.as_ref().or(s.crop.error.as_ref()) {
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
    fn unsaved_positions_reuse_the_last_grid_without_its_exclusions_or_pins() {
        let mut align = AlignState::default();
        align.grid.spacing_b = 79.0;
        align.grid.enabled = false;
        align.excluded.insert((0, 1));
        align.set_drift_keyframe([3.0, 2.0]);
        align.dirty = false;
        align.begin_position(2);
        align.load_snapshot(None);
        assert_eq!(align.grid.spacing_b, 79.0);
        assert!(align.current_drift().is_none());
        assert!(align.excluded.is_empty());
        align.grid.spacing_b = 37.0;
        align.discard_grid_draft();
        assert_eq!(align.grid.spacing_b, 79.0);
        align.accept_frame(0, frame());
        assert!(
            align.can_save_grid(),
            "hiding the overlay does not remove a grid"
        );
        align.frame_loading = true;
        assert!(!align.can_begin_crop());
        assert!(align.accept_frame_error(0, "could not load".into()));
        assert!(align.frame.is_none());
        assert!(!align.can_save_grid());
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
    fn detected_and_saved_grids_share_one_editable_geometry() {
        let mut align = AlignState::default();
        align.frame = Some(frame());
        align.detection_token = 7;
        let mut grid = detection();
        grid.tx = -2.0;
        grid.spacing_b = 8.0;
        grid.shape = GridShapeV1::Square;
        assert!(align.accept_detection(7, grid));
        align.excluded.insert((0, 0));
        let input = align.save_input("/w").unwrap();
        assert_eq!(input.align_state.grid.shape, GridShapeV1::Rect);
        assert_eq!(input.align_state.grid.opacity, 0.35);
        assert_eq!(
            input.align_state.excluded_patterns,
            vec![PatternCoordV2 { i: 0, j: 0 }]
        );
        assert_eq!(input.csv, "roi,x,y,w,h\n0,5,3,2,2\n");

        let mut reopened = AlignState::default();
        reopened.frame = Some(frame());
        reopened.load_snapshot(Some(input.align_state.clone()));
        assert!(reopened.reuse_bbox());
        assert!(reopened.excluded.contains(&(0, 0)));
        reopened.set_shape(GridShapeV1::Hex);
        assert!(reopened.dirty && !reopened.reuse_bbox());
        reopened.discard_grid_draft();
        assert_eq!(reopened.grid, input.align_state.grid);
        assert!(!reopened.dirty);
    }

    #[test]
    fn edge_exclude_keeps_exactly_eighty_percent_and_clips_negative_ties_like_the_web() {
        let mut align = AlignState::default();
        align.frame = Some(FrameV1::new(20, 20, vec![0; 400], Default::default()));
        align.grid.pattern_width = 10.0;
        align.grid.pattern_height = 10.0;
        align.grid.tx = -7.5;
        let boxes = align.layout(0).unwrap().patterns;
        assert_eq!((boxes[0].x, boxes[0].w), (0, 8));
        align.exclude(true);
        assert!(align.excluded.is_empty());
        align.grid.tx = -8.0;
        align.exclude(true);
        assert!(align.excluded.contains(&(0, 0)));
        assert!(align.dirty);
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
