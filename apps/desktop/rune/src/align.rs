//! Align: source frame navigation, contrast, lattice detection, saved-state
//! selection, native bbox publication, and ROI crop progress.
//!
//! Every write goes through `NativeInterface::save_bbox` / the shared runtime's
//! crop task. This module only builds the core's DTOs from the UI's current
//! selections and renders what came back.

use std::collections::BTreeSet;

use rune::tok::{space, type_};
use rune::{col, el, row, text, El, Pixels, ScrollSpec};

use lisca_native::runtime::{CropProgressV1, CropStatusV1};
use lisca_native::{
    AlignDriftV2, ContrastRangeV1, DetectGridResultV2, FrameIndexV1, FrameV1, GridShapeV1,
    GridStateV2, PatternCoordV2, SaveBboxInputV2, SavedAlignStateV2, SourceDescriptorV1,
    SourceSummaryV1, INTERFACE_VERSION,
};

use crate::imaging;
use crate::ui::{self, Paint};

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
    pub source_token: u64,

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
    pub display_min: u32,
    pub display_max: u32,

    pub shape: GridShapeV1,
    pub detection: Option<DetectGridResultV2>,
    pub detection_error: Option<String>,
    pub detection_token: u64,
    pub saved_state: Option<SavedAlignStateV2>,
    pub excluded: BTreeSet<(i32, i32)>,
    pub save_token: u64,
    pub save_status: Option<String>,
    pub save_error: Option<String>,

    pub crop: CropState,
}

impl Default for AlignState {
    fn default() -> Self {
        Self {
            source: None,
            axes: None,
            source_loading: false,
            source_error: None,
            source_token: 0,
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
            display_min: 0,
            display_max: 0,
            shape: GridShapeV1::Rect,
            detection: None,
            detection_error: None,
            detection_token: 0,
            saved_state: None,
            excluded: BTreeSet::new(),
            save_token: 0,
            save_status: None,
            save_error: None,
            crop: CropState::default(),
        }
    }
}

impl AlignState {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn set_source(&mut self, source: SourceDescriptorV1) -> bool {
        if self.source.as_ref() == Some(&source) {
            return false;
        }
        let crop = std::mem::take(&mut self.crop);
        *self = Self {
            source: Some(source),
            shape: GridShapeV1::Rect,
            crop,
            ..Self::default()
        };
        true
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
        if !axes.positions.contains(&self.pos) {
            self.pos = axes.positions.first().copied().unwrap_or(0);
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
        self.display_min = frame.contrast.min;
        self.display_max = frame.contrast.max;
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
        if token != self.detection_token {
            return false;
        }
        self.detection_error = None;
        self.shape = detection.shape;
        self.excluded.clear();
        self.detection = Some(detection);
        true
    }

    pub fn accept_detection_error(&mut self, token: u64, message: String) -> bool {
        if token != self.detection_token {
            return false;
        }
        self.detection_error = Some(message);
        true
    }

    pub fn accept_saved(&mut self, token: u64, captured: usize) -> bool {
        if token != self.save_token {
            return false;
        }
        self.save_error = None;
        self.save_status = Some(format!(
            "Alignment saved · {captured} ROI box(es). Crop can start now."
        ));
        true
    }

    pub fn accept_save_error(&mut self, token: u64, message: String) -> bool {
        if token != self.save_token {
            return false;
        }
        self.save_error = Some(message);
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

    /// Build the complete save request from the current detection and excluded
    /// patterns. `None` means there is nothing to save yet.
    pub fn save_input(&self, workspace_path: &str) -> Option<SaveBboxInputV2> {
        let detection = self.detection.as_ref()?;
        Some(SaveBboxInputV2 {
            workspace_path: workspace_path.to_string(),
            pos: self.pos,
            csv: detection.csv.clone(),
            align_state: SavedAlignStateV2 {
                version: INTERFACE_VERSION,
                workspace_path: workspace_path.to_string(),
                pos: self.pos,
                grid: Self::grid_state(detection),
                excluded_patterns: self
                    .excluded
                    .iter()
                    .map(|(i, j)| PatternCoordV2 { i: *i, j: *j })
                    .collect(),
                drift: None::<AlignDriftV2>,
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
        let px = (x / w * frame.width as f32).round() as u32;
        let py = (y / h * frame.height as f32).round() as u32;
        let hit = detection
            .patterns
            .iter()
            .find(|pattern| {
                px >= pattern.x
                    && px < pattern.x.saturating_add(pattern.w)
                    && py >= pattern.y
                    && py < pattern.y.saturating_add(pattern.h)
            })
            .map(|pattern| (pattern.i, pattern.j));
        match hit {
            Some(key) => {
                if !self.excluded.insert(key) {
                    self.excluded.remove(&key);
                }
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

pub fn view(s: &AlignState, p: Paint, workspace: Option<&str>, stage: Option<&str>) -> El {
    let mut content = col().w_full().gap(space::S3);
    let Some(workspace) = workspace else {
        return ui::card(p, "align-empty")
            .child(ui::heading(p, "Align"))
            .child(ui::dim(p, "Open a workspace first. Align reads the source named by that workspace or by the Assay stage's source picker."));
    };

    if let Some(error) = &s.source_error {
        content = content.child(ui::error(p, "align-source-error", error.clone()));
    }
    if let Some(error) = &s.frame_error {
        content = content.child(ui::error(p, "align-frame-error", error.clone()));
    }

    let source = s
        .source
        .as_ref()
        .map(|source| format!("{} · {}", source.kind(), source.path()))
        .unwrap_or_else(|| "no source selected".to_string());
    content = content.child(
        ui::card(p, "align-source")
            .child(
                row()
                    .w_full()
                    .gap(space::S2)
                    .child(ui::heading(p, "Source"))
                    .child(ui::dim(p, source).grow(1.0)),
            )
            .child(
                row()
                    .w_full()
                    .gap(space::S2)
                    .child(ui::press_if(
                        s.source.is_some(),
                        ui::button(p, "align-scan", "Scan source", !s.source_loading, false),
                        |s, _| s.scan_align_source(),
                    ))
                    .child(ui::press_if(
                        true,
                        ui::button(p, "align-source-file", "Choose file…", true, false),
                        |s, tx| s.open_source_file_dialog(tx),
                    ))
                    .child(ui::press_if(
                        true,
                        ui::button(p, "align-source-folder", "Choose folder…", true, false),
                        |s, tx| s.open_source_folder_dialog(tx),
                    )),
            )
            .child(ui::dim(
                p,
                format!("Workspace stage: {}", stage.unwrap_or("unknown")),
            )),
    );

    content = content.child(frame_navigation(s, p));

    if let Some(frame) = &s.frame {
        let ratio = frame.width as f32 / frame.height.max(1) as f32;
        let mut view = el()
            .key("align-canvas")
            .aspect_fit(ratio)
            .radius(6.0)
            .fill(p.t.bg)
            .image_filter(rune::ImageFilter::Linear)
            .pixels(&s.image)
            .on_press_tx(|s: &mut crate::Desktop, tx| {
                if let Some(point) = tx.press_point() {
                    s.align_toggle_pattern(point.x, point.y, point.w, point.h);
                }
            });
        // Clicking a pattern is part of pattern selection; the pointer handler
        // is on the image itself so it keeps working at any window size.
        view = view.role("img").label("Alignment frame");
        content = content.child(
            ui::card(p, "align-preview")
                .child(el().w_full().h(360.0).center().child(view))
                .child(
                    row()
                        .w_full()
                        .gap(space::S2)
                        .child(ui::dim(p, format!("{}×{}", frame.width, frame.height)))
                        .child(ui::dim(
                            p,
                            format!("Display {}-{}", s.display_min, s.display_max),
                        ))
                        .child(ui::press_if(
                            true,
                            ui::button(p, "align-contrast-low", "- contrast", true, false),
                            |s, _| s.adjust_contrast(true, 50),
                        ))
                        .child(ui::press_if(
                            true,
                            ui::button(p, "align-contrast-high", "+ contrast", true, false),
                            |s, _| s.adjust_contrast(false, 50),
                        )),
                ),
        );
    } else {
        content = content.child(ui::card(p, "align-no-frame").child(ui::dim(
            p,
            if s.frame_loading {
                "Loading frame…".to_string()
            } else {
                "No frame loaded. Scan the source to list positions, then step to a frame."
                    .to_string()
            },
        )));
    }

    content = content.child(grid_view(s, p, workspace));
    content = content.child(crop_view(s, p, workspace));
    content
}

fn frame_navigation(s: &AlignState, p: Paint) -> El {
    let axes = s.axes.as_ref();
    let positions = axes.map(|a| a.positions.clone()).unwrap_or_default();
    let channels = axes.map(|a| a.channels.clone()).unwrap_or_default();
    let times = axes.map(|a| a.times.clone()).unwrap_or_default();
    let zs = axes.map(|a| a.z_slices.clone()).unwrap_or_default();
    let mut controls = row().w_full().gap(space::S2);
    controls = controls
        .child(ui::press_if(
            true,
            ui::button(p, "align-pos-prev", "◀ Pos", !positions.is_empty(), false),
            |s, _| s.align_step_position(false),
        ))
        .child(
            text(format!("Pos {}", s.pos))
                .key("align-pos")
                .font(type_::LABEL)
                .color(p.t.text),
        )
        .child(ui::press_if(
            true,
            ui::button(p, "align-pos-next", "Pos ▶", !positions.is_empty(), false),
            |s, _| s.align_step_position(true),
        ))
        .child(ui::press_if(
            true,
            ui::button(p, "align-time-prev", "◀ Time", !times.is_empty(), false),
            |s, _| s.align_step_time(false),
        ))
        .child(
            text(format!("T {}", s.time))
                .key("align-time")
                .font(type_::LABEL)
                .color(p.t.text),
        )
        .child(ui::press_if(
            true,
            ui::button(p, "align-time-next", "Time ▶", !times.is_empty(), false),
            |s, _| s.align_step_time(true),
        ))
        .child(ui::press_if(
            true,
            ui::button(
                p,
                "align-channel-next",
                "Next channel",
                !channels.is_empty(),
                false,
            ),
            |s, _| s.align_step_channel(),
        ))
        .child(
            text(format!("C {}", s.channel))
                .key("align-channel")
                .font(type_::LABEL)
                .color(p.t.text),
        );
    if !zs.is_empty() {
        controls = controls.child(
            text(format!("Z {}", s.z))
                .font(type_::LABEL)
                .color(p.t.text_secondary),
        );
    }
    controls
}

fn grid_view(s: &AlignState, p: Paint, workspace: &str) -> El {
    let mut section = ui::card(p, "align-grid")
        .child(ui::heading(p, "Lattice and pattern selection"))
        .child(ui::dim(
            p,
            "Detect the micropattern lattice, then click a pattern on the frame to include or exclude it from the saved alignment state. Saving publishes bbox/{pos}.csv and align/{pos}.json through the core.",
        ));
    let mut shapes = row().w_full().gap(space::S2);
    for (key, shape, label) in [
        ("align-shape-rect", GridShapeV1::Rect, "Rect"),
        ("align-shape-square", GridShapeV1::Square, "Square"),
        ("align-shape-hex", GridShapeV1::Hex, "Hex"),
    ] {
        let selected = s.shape == shape;
        shapes = shapes.child(ui::press_if(
            true,
            ui::chip(p, key, label, selected),
            move |s, _| s.set_align_shape(shape),
        ));
    }
    section = section.child(shapes).child(
        row()
            .w_full()
            .gap(space::S2)
            .child(ui::press_if(
                s.source.is_some() && s.frame.is_some(),
                ui::button(p, "align-detect", "Detect lattice", true, true),
                |s, _| s.detect_align_grid(),
            ))
            .child(ui::press_if(
                s.axes.is_some(),
                ui::button(p, "align-load-saved", "Load saved state", true, false),
                |s, _| s.load_saved_align(),
            ))
            .child(ui::press_if(
                !s.excluded.is_empty(),
                ui::button(p, "align-clear-excluded", "Clear exclusions", true, false),
                |s, _| s.align_clear_exclusions(),
            )),
    );
    if let Some(detection) = &s.detection {
        section = section
            .child(ui::field_row(
                p,
                "Detected",
                format!(
                    "{} patterns · {} islands · confidence {:.2} · residual {:.1}px",
                    detection.count, detection.islands, detection.confidence, detection.residual_px
                ),
            ))
            .child(ui::field_row(
                p,
                "Spacing",
                format!("{:.1} × {:.1} px", detection.spacing_a, detection.spacing_b),
            ))
            .child(ui::field_row(p, "Excluded", s.excluded.len().to_string()));
        if let Some(saved) = &s.saved_state {
            section = section.child(ui::field_row(
                p,
                "Saved state",
                format!(
                    "Pos{} · {} excluded pattern(s)",
                    saved.pos,
                    saved.excluded_patterns.len()
                ),
            ));
        }
        section = section.child(
            row()
                .w_full()
                .gap(space::S2)
                .child(ui::press_if(
                    !workspace.is_empty(),
                    ui::button(p, "align-save", "Save alignment", true, true),
                    |s, _| s.save_alignment(),
                ))
                .child(ui::body(
                    p,
                    format!("Ready to write Pos{}.csv and Pos{}.json", s.pos, s.pos),
                )),
        );
    }
    if let Some(error) = &s.detection_error {
        section = section.child(ui::error(p, "align-detect-error", error.clone()));
    }
    if let Some(status) = &s.save_status {
        section = section.child(ui::status(p, "align-save-status", status.clone()));
    }
    if let Some(error) = &s.save_error {
        section = section.child(ui::error(p, "align-save-error", error.clone()));
    }
    section
}

fn crop_view(s: &AlignState, p: Paint, workspace: &str) -> El {
    let mut section = ui::card(p, "align-crop")
        .child(ui::heading(p, "ROI crop"))
        .child(ui::dim(
            p,
            "Crop runs on the shared runtime's task executor. Start is planning only on the UI thread; progress and cancellation are polled from the same host.",
        ));
    let progress = &s.crop.progress;
    let label = progress
        .as_ref()
        .map(|progress| {
            format!(
                "{} · {}/{} positions · {}/{} ROIs{}",
                crop_status_label(progress.status),
                progress.completed_positions,
                progress.total_positions,
                progress.completed_rois,
                progress.total_rois,
                progress
                    .position
                    .map(|pos| format!(" · Pos{pos}"))
                    .unwrap_or_default()
            )
        })
        .unwrap_or_else(|| {
            if s.crop.starting {
                "starting…".to_string()
            } else {
                "not started".to_string()
            }
        });
    section = section
        .child(ui::field_row(p, "Task", label))
        .child(ui::field_row(
            p,
            "Positions",
            format!(
                "{} bbox position(s) in this workspace",
                s.crop_positions().len()
            ),
        ));
    if let Some(progress) = progress {
        let fraction = if progress.total_positions == 0 {
            0.0
        } else {
            progress.completed_positions as f32 / progress.total_positions as f32
        };
        section = section.child(ui::progress_bar(p, "align-crop-progress", fraction));
        if let Some(message) = &progress.message {
            section = section.child(ui::status(p, "align-crop-message", message.clone()));
        }
    }
    let active = s.crop.active();
    section = section.child(
        row()
            .w_full()
            .gap(space::S2)
            .child(ui::press_if(
                !workspace.is_empty() && !active && !s.crop.starting,
                ui::button(p, "align-crop-start", "Start crop", true, true),
                |s, _| s.start_crop(),
            ))
            .child(ui::press_if(
                active,
                ui::button(p, "align-crop-cancel", "Cancel crop", true, false),
                |s, _| s.cancel_crop(),
            )),
    );
    if let Some(error) = &s.crop.error {
        section = section.child(ui::error(p, "align-crop-error", error.clone()));
    }
    section
}

pub fn page(s: &AlignState, p: Paint, workspace: Option<&str>, stage: Option<&str>) -> El {
    col()
        .key("align-page")
        .w_full()
        .min_h(0.0)
        .gap(space::S3)
        .scroll(ScrollSpec::default())
        .child(view(s, p, workspace, stage))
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
        assert!(input.csv.starts_with("roi,x,y,w,h"));
        assert!(align.toggle_pattern_at(1.0, 1.0, 8.0, 8.0));
        assert!(align.excluded.is_empty());
    }

    #[test]
    fn contrast_clamps_to_a_nonzero_window() {
        let mut align = AlignState::default();
        align.frame = Some(frame());
        align.accept_frame(0, frame());
        align.adjust_contrast(true, 1000);
        assert!(align.display_min < align.display_max);
    }
}
