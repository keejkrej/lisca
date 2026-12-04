//! Annotate: cropped ROI navigation, per-frame labels and masks, a tested brush,
//! Smart segment, and atomic annotation saves.
//!
//! A mask is real pixel state (`MaskBuf`), not a decorative overlay. The Save
//! control is only attached when the frame is dirty, so it cannot claim to save
//! an unchanged image. Smart segment runs the core's SlimSAM kernel; when that
//! service is unavailable the exact error is shown and the mask is untouched.

use rune::tok::{space, type_};
use rune::{col, el, row, text, text_input, El, Pixels, ScrollSpec, TextEdit};

use lisca_native::{
    AnnotationLabelV2, ContrastRangeV1, FrameV1, RoiFrameIndexV2, RoiWorkspaceScanV2,
    SaveRoiAnnotationInputV2, SmartSegmentPointV2, SmartSegmentResultV2,
};

use crate::imaging::{self, MaskBuf};
use crate::ui::{self, Paint};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    #[default]
    Brush,
    Erase,
    Point,
}

impl Tool {
    pub const fn title(self) -> &'static str {
        match self {
            Tool::Brush => "Brush",
            Tool::Erase => "Erase",
            Tool::Point => "Smart point",
        }
    }
}

pub struct AnnotateState {
    pub scan: Option<RoiWorkspaceScanV2>,
    pub scan_loading: bool,
    pub scan_error: Option<String>,
    pub scan_token: u64,

    pub pos: u32,
    pub roi: u32,
    pub channel: u32,
    pub time: u32,
    pub z: u32,

    pub frame: Option<FrameV1>,
    pub frame_loading: bool,
    pub frame_error: Option<String>,
    pub frame_token: u64,
    pub image: Pixels,

    pub mask: Option<MaskBuf>,
    /// The ROI frame the current mask was loaded or painted for. Navigation can
    /// move to a same-size frame, so dimensions alone cannot tell masks apart.
    pub mask_frame: Option<RoiFrameIndexV2>,
    pub load_token: u64,
    pub save_token: u64,
    pub smart_token: u64,
    /// Monotonic edit counter. A save reply only clears `dirty` when this still
    /// matches the revision captured when the save was submitted.
    pub revision: u64,
    pub submitted_revision: u64,
    pub dirty: bool,
    pub error: Option<String>,
    pub save_status: Option<String>,
    pub smart_error: Option<String>,

    pub labels: Vec<AnnotationLabelV2>,
    pub labels_token: u64,
    pub labels_save_token: u64,
    pub selected_label: Option<String>,
    pub new_label_name: TextEdit,
    pub new_label_color: TextEdit,

    pub tool: Tool,
    pub brush_size: f32,
    pub points: Vec<SmartSegmentPointV2>,
}

impl Default for AnnotateState {
    fn default() -> Self {
        Self {
            scan: None,
            scan_loading: false,
            scan_error: None,
            scan_token: 0,
            pos: 0,
            roi: 0,
            channel: 0,
            time: 0,
            z: 0,
            frame: None,
            frame_loading: false,
            frame_error: None,
            frame_token: 0,
            image: Pixels::new(),
            mask: None,
            mask_frame: None,
            load_token: 0,
            save_token: 0,
            smart_token: 0,
            revision: 0,
            submitted_revision: 0,
            dirty: false,
            error: None,
            save_status: None,
            smart_error: None,
            labels: Vec::new(),
            labels_token: 0,
            labels_save_token: 0,
            selected_label: None,
            new_label_name: TextEdit::new(""),
            new_label_color: TextEdit::new("#22c55e"),
            tool: Tool::Brush,
            brush_size: 8.0,
            points: Vec::new(),
        }
    }
}

impl AnnotateState {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn frame_index(&self) -> RoiFrameIndexV2 {
        RoiFrameIndexV2 {
            pos: self.pos,
            roi: self.roi,
            channel: self.channel,
            time: self.time,
            z: self.z,
        }
    }

    pub fn roi_size(&self) -> Option<(u32, u32)> {
        let position = self
            .scan
            .as_ref()?
            .positions
            .iter()
            .find(|position| position.pos == self.pos)?;
        let roi = position.rois.iter().find(|roi| roi.roi == self.roi)?;
        Some((roi.w, roi.h))
    }

    pub fn accept_scan(&mut self, token: u64, scan: RoiWorkspaceScanV2) -> bool {
        if token != self.scan_token {
            return false;
        }
        self.scan_loading = false;
        self.scan_error = None;
        if let Some(position) = scan.positions.first() {
            self.pos = position.pos;
            if let Some(roi) = position.rois.first() {
                self.roi = roi.roi;
            }
            self.channel = position.channels.first().copied().unwrap_or(0);
            self.time = position.times.first().copied().unwrap_or(0);
            self.z = position.z_slices.first().copied().unwrap_or(0);
        }
        self.scan = Some(scan);
        true
    }

    pub fn accept_scan_error(&mut self, token: u64, message: String) -> bool {
        if token != self.scan_token {
            return false;
        }
        self.scan_loading = false;
        self.scan_error = Some(message);
        true
    }

    pub fn accept_frame(&mut self, token: u64, frame: FrameV1) -> bool {
        if token != self.frame_token {
            return false;
        }
        self.frame_loading = false;
        self.frame_error = None;
        // A confirmed frame may be a different ROI or time with identical
        // dimensions. The previous mask belongs to that other frame and must
        // never bleed into this one, so compare the frame identity, not the
        // dimensions alone.
        let index = self.frame_index();
        let same_frame = self.mask_frame == Some(index)
            && self.mask.as_ref().map(|mask| (mask.width, mask.height))
                == Some((frame.width, frame.height));
        if !same_frame {
            self.mask = Some(MaskBuf::empty(frame.width, frame.height));
            self.mask_frame = Some(index);
            self.dirty = false;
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

    /// Apply the saved annotation. If the user already painted on *this* frame
    /// while it loaded, the painted mask wins; a painting left over from the
    /// previous frame is discarded and a maskless record clears to empty.
    pub fn accept_annotation(
        &mut self,
        token: u64,
        label: Option<String>,
        mask: Option<MaskBuf>,
    ) -> bool {
        if token != self.load_token {
            return false;
        }
        let index = self.frame_index();
        let painted_this_frame = self.dirty && self.mask_frame == Some(index);
        if !painted_this_frame {
            match mask {
                Some(mask) => self.mask = Some(mask),
                None => {
                    let size = self
                        .frame
                        .as_ref()
                        .map(|frame| (frame.width, frame.height))
                        .or_else(|| self.mask.as_ref().map(|mask| (mask.width, mask.height)));
                    self.mask = size.map(|(width, height)| MaskBuf::empty(width, height));
                }
            }
            self.mask_frame = Some(index);
            self.dirty = false;
            self.repaint();
        }
        if self.selected_label.is_none() {
            self.selected_label = label;
        }
        true
    }

    pub fn accept_labels(&mut self, token: u64, labels: Vec<AnnotationLabelV2>) -> bool {
        if token != self.labels_token {
            return false;
        }
        if self.selected_label.is_none() {
            self.selected_label = labels.first().map(|label| label.id.clone());
        }
        self.labels = labels;
        true
    }

    pub fn accept_saved_labels(&mut self, token: u64, labels: Vec<AnnotationLabelV2>) -> bool {
        if token != self.labels_save_token {
            return false;
        }
        self.labels = labels;
        true
    }

    pub fn accept_save(&mut self, token: u64) -> bool {
        if token != self.save_token {
            return false;
        }
        self.error = None;
        // Only a reply that still matches the submitted edit revision may
        // clear dirty. A later paint or label change stays unsaved in the UI.
        if self.revision == self.submitted_revision {
            self.dirty = false;
        }
        self.save_status = Some(format!(
            "Saved {} · Pos{} Roi{} C{} T{} Z{}",
            self.selected_label.as_deref().unwrap_or("no label"),
            self.pos,
            self.roi,
            self.channel,
            self.time,
            self.z
        ));
        true
    }

    /// Record an edit so a late save reply cannot clear it.
    pub(crate) fn mark_dirty(&mut self) {
        self.dirty = true;
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn accept_save_error(&mut self, token: u64, message: String) -> bool {
        if token != self.save_token {
            return false;
        }
        self.error = Some(message);
        true
    }

    pub fn accept_smart(&mut self, token: u64, result: SmartSegmentResultV2) -> bool {
        if token != self.smart_token {
            return false;
        }
        // A result from before navigation belongs to another frame; dimensions
        // can match exactly, so the frame identity is the fence.
        if self.mask_frame != Some(self.frame_index()) {
            return false;
        }
        let expected = (result.width as usize).saturating_mul(result.height as usize);
        if result.mask.len() != expected || expected == 0 {
            self.smart_error = Some("Smart segment returned invalid mask dimensions.".to_string());
            return true;
        }
        // The kernel returns a 0/1 plane. Clear only the active class and
        // repaint its predicted pixels; other classes and untouched pixels stay.
        let class = self.active_label_value();
        let mut pixels = match self.mask.as_ref() {
            Some(mask) if mask.width == result.width && mask.height == result.height => {
                mask.pixels.clone()
            }
            _ => vec![0u8; expected],
        };
        for (pixel, predicted) in pixels.iter_mut().zip(&result.mask) {
            if *predicted != 0 {
                *pixel = class;
            } else if *pixel == class {
                *pixel = 0;
            }
        }
        self.smart_error = None;
        self.mask = Some(MaskBuf {
            width: result.width,
            height: result.height,
            pixels,
        });
        self.mask_frame = Some(self.frame_index());
        self.mark_dirty();
        self.points.clear();
        self.repaint();
        true
    }

    fn active_label_value(&self) -> u8 {
        self.selected_label
            .as_ref()
            .and_then(|id| self.labels.iter().position(|label| &label.id == id))
            .map(|index| (index + 1).min(u8::MAX as usize) as u8)
            .unwrap_or(1)
    }

    pub fn accept_smart_error(&mut self, token: u64, message: String) -> bool {
        if token != self.smart_token {
            return false;
        }
        self.smart_error = Some(message);
        true
    }

    pub fn repaint(&mut self) {
        let Some(frame) = &self.frame else {
            return;
        };
        let window = ContrastRangeV1 {
            min: frame.contrast.min,
            max: frame.contrast.max.max(frame.contrast.min + 1),
        };
        let rgba = imaging::frame_rgba_with_mask(frame, window, self.mask.as_ref());
        self.image.set(frame.width, frame.height, rgba);
    }

    /// One pointer location in the canvas: paint, erase, or add a Smart point.
    /// Returns true when the mask, points, or dirty state changed.
    pub fn interact(&mut self, x: f32, y: f32, w: f32, h: f32) -> bool {
        if w <= 0.0 || h <= 0.0 {
            return false;
        }
        match self.tool {
            Tool::Brush | Tool::Erase => {
                let Some(mask) = &mut self.mask else {
                    return false;
                };
                let class = if self.tool == Tool::Brush { 1 } else { 0 };
                mask.paint_local(x, y, w, h, self.brush_size, class);
                self.mark_dirty();
                self.repaint();
                true
            }
            Tool::Point => {
                let Some(frame) = &self.frame else {
                    return false;
                };
                let px =
                    (x / w * frame.width as f32).clamp(0.0, frame.width.saturating_sub(1) as f32);
                let py =
                    (y / h * frame.height as f32).clamp(0.0, frame.height.saturating_sub(1) as f32);
                self.points.push(SmartSegmentPointV2 {
                    x: f64::from(px),
                    y: f64::from(py),
                    label: 1,
                });
                true
            }
        }
    }

    pub fn clear_mask(&mut self) {
        let Some(frame) = &self.frame else {
            return;
        };
        self.mask = Some(MaskBuf::empty(frame.width, frame.height));
        self.mask_frame = Some(self.frame_index());
        self.mark_dirty();
        self.repaint();
    }

    pub fn remove_mask(&mut self) {
        self.mask = None;
        self.mask_frame = Some(self.frame_index());
        self.mark_dirty();
        self.repaint();
    }

    pub fn can_save(&self, workspace: bool) -> bool {
        let mask_needs_label = self
            .mask
            .as_ref()
            .map(|mask| !mask.is_blank() && self.selected_label.is_none())
            .unwrap_or(false);
        workspace
            && self.frame.is_some()
            && self.dirty
            && !self.mask_dirty_without_frame()
            && !mask_needs_label
    }

    fn mask_dirty_without_frame(&self) -> bool {
        self.mask.is_some() && self.frame.is_none()
    }

    /// The complete core request, including PNG mask bytes.
    pub fn save_input(&self, workspace: &str) -> Result<SaveRoiAnnotationInputV2, String> {
        let mask = match &self.mask {
            Some(mask) => Some(crate::worker::mask_input(
                mask.width,
                mask.height,
                mask.png()?,
            )),
            None => None,
        };
        Ok(SaveRoiAnnotationInputV2 {
            workspace_path: workspace.to_string(),
            frame: self.frame_index(),
            classification_label_id: self.selected_label.clone(),
            mask,
        })
    }

    pub fn smart_input(&self, workspace: &str) -> Option<lisca_native::SmartSegmentInputV2> {
        let frame = self.frame.as_ref()?;
        if self.points.is_empty() {
            return None;
        }
        Some(lisca_native::SmartSegmentInputV2 {
            workspace_path: workspace.to_string(),
            frame: self.frame_index(),
            points: self.points.clone(),
            contrast: Some(frame.contrast),
        })
    }

    pub fn add_label_input(&self) -> Option<Vec<AnnotationLabelV2>> {
        let name = self.new_label_name.text.trim();
        if name.is_empty() {
            return None;
        }
        let id = name
            .to_ascii_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect::<String>()
            .trim_matches('-')
            .to_string();
        if id.is_empty() {
            return None;
        }
        let mut labels = self.labels.clone();
        if labels.iter().any(|label| label.id == id) {
            return None;
        }
        let color = {
            let color = self.new_label_color.text.trim();
            if color.is_empty() {
                "#22c55e".to_string()
            } else {
                color.to_string()
            }
        };
        labels.push(AnnotationLabelV2 {
            id,
            name: name.to_string(),
            color,
        });
        Some(labels)
    }

    pub fn set_position(&mut self, pos: u32) {
        if let Some(position) = self
            .scan
            .as_ref()
            .and_then(|scan| scan.positions.iter().find(|position| position.pos == pos))
        {
            self.pos = pos;
            if !position.rois.iter().any(|roi| roi.roi == self.roi) {
                self.roi = position.rois.first().map(|roi| roi.roi).unwrap_or(0);
            }
            self.channel = position.channels.first().copied().unwrap_or(0);
            self.time = position.times.first().copied().unwrap_or(0);
            self.z = position.z_slices.first().copied().unwrap_or(0);
        }
    }
}

pub fn view(s: &AnnotateState, p: Paint, workspace: Option<&str>) -> El {
    let Some(workspace) = workspace else {
        return ui::card(p, "annotate-empty")
            .child(ui::heading(p, "Annotate"))
            .child(ui::dim(p, "Open a workspace first."));
    };
    let mut content = col().w_full().gap(space::S3);
    if let Some(error) = &s.scan_error {
        content = content.child(ui::error(p, "annotate-scan-error", error.clone()));
    }
    let Some(scan) = &s.scan else {
        return content.child(
            ui::card(p, "annotate-scan")
                .child(ui::heading(p, "Cropped ROI workspace"))
                .child(ui::dim(
                    p,
                    "Annotate reads roi/Pos{n}/index.json and the ROI frames the Align crop published.",
                ))
                .child(ui::press_if(
                    true,
                    ui::button(p, "annotate-load-scan", "Scan ROI workspace", !s.scan_loading, true),
                    |s, _| s.load_roi_workspace(),
                )),
        );
    };

    let mut controls = row().w_full().gap(space::S2);
    for position in &scan.positions {
        let pos = position.pos;
        let selected = pos == s.pos;
        controls = controls.child(ui::press_if(
            true,
            ui::chip(
                p,
                format!("annotate-pos-{pos}"),
                format!("Pos{pos}"),
                selected,
            ),
            move |s, _| s.select_annotate_position(pos),
        ));
    }
    controls = controls
        .child(ui::press_if(
            true,
            ui::button(p, "annotate-time-prev", "◀ Time", true, false),
            |s, _| s.step_annotate_time(false),
        ))
        .child(
            text(format!("T {}", s.time))
                .key("annotate-time")
                .font(type_::LABEL)
                .color(p.t.text),
        )
        .child(ui::press_if(
            true,
            ui::button(p, "annotate-time-next", "Time ▶", true, false),
            |s, _| s.step_annotate_time(true),
        ))
        .child(ui::press_if(
            true,
            ui::button(p, "annotate-roi-prev", "◀ ROI", true, false),
            |s, _| s.step_annotate_roi(false),
        ))
        .child(
            text(format!("Roi {}", s.roi))
                .key("annotate-roi")
                .font(type_::LABEL)
                .color(p.t.text),
        )
        .child(ui::press_if(
            true,
            ui::button(p, "annotate-roi-next", "ROI ▶", true, false),
            |s, _| s.step_annotate_roi(true),
        ))
        .child(ui::press_if(
            true,
            ui::button(
                p,
                "annotate-channel",
                format!("C {}", s.channel),
                true,
                false,
            ),
            |s, _| s.step_annotate_channel(),
        ));
    content = content.child(ui::card(p, "annotate-select").child(controls));

    if let Some(frame) = &s.frame {
        let ratio = frame.width as f32 / frame.height.max(1) as f32;
        let mut tools = row().w_full().gap(space::S2);
        for (key, tool) in [
            ("annotate-tool-brush", Tool::Brush),
            ("annotate-tool-erase", Tool::Erase),
            ("annotate-tool-point", Tool::Point),
        ] {
            let selected = s.tool == tool;
            tools = tools.child(ui::press_if(
                true,
                ui::chip(p, key, tool.title(), selected),
                move |s, _| s.set_annotate_tool(tool),
            ));
        }
        tools = tools
            .child(ui::press_if(
                true,
                ui::button(p, "annotate-brush-smaller", "−", true, false),
                |s, _| s.adjust_brush(-1.0),
            ))
            .child(
                text(format!("brush {:.0}", s.brush_size))
                    .font(type_::LABEL)
                    .color(p.t.text_secondary),
            )
            .child(ui::press_if(
                true,
                ui::button(p, "annotate-brush-larger", "+", true, false),
                |s, _| s.adjust_brush(1.0),
            ))
            .child(ui::press_if(
                true,
                ui::button(p, "annotate-clear-mask", "Clear mask", true, false),
                |s, _| s.clear_annotation_mask(),
            ))
            .child(ui::press_if(
                true,
                ui::button(p, "annotate-remove-mask", "Remove mask", true, false),
                |s, _| s.remove_annotation_mask(),
            ));

        content = content.child(
            ui::card(p, "annotate-canvas-card")
                .child(
                    el()
                        .w_full()
                        .h(380.0)
                        .center()
                        .child(
                            el()
                                .key("annotate-canvas")
                                .aspect_fit(ratio)
                                .radius(6.0)
                                .fill(p.t.bg)
                                .pixels(&s.image)
                                .role("img")
                                .label("ROI annotation canvas")
                                .on_drag(|s: &mut crate::Desktop, drag: &mut rune::Drag, _| {
                                    if drag.phase == rune::Phase::Up {
                                        return;
                                    }
                                    s.annotate_interact(drag.x, drag.y, drag.w, drag.h);
                                }),
                        ),
                )
                .child(tools)
                .child(ui::dim(
                    p,
                    "Brush and erase write mask pixel classes. Smart point mode collects foreground prompts; Segment sends them to the real SlimSAM kernel.",
                )),
        );

        let points = s.points.len();
        content = content.child(
            ui::card(p, "annotate-smart")
                .child(ui::heading(p, "Smart segment"))
                .child(ui::field_row(
                    p,
                    "Prompts",
                    format!("{points} foreground point(s)"),
                ))
                .child(
                    row()
                        .w_full()
                        .gap(space::S2)
                        .child(ui::press_if(
                            points > 0,
                            ui::button(p, "annotate-smart-run", "Segment mask", true, true),
                            |s, _| s.run_smart_segment(),
                        ))
                        .child(ui::press_if(
                            points > 0,
                            ui::button(p, "annotate-smart-clear", "Clear points", true, false),
                            |s, _| s.clear_smart_points(),
                        )),
                ),
        );
        if let Some(error) = &s.smart_error {
            content = content.child(ui::error(p, "annotate-smart-error", error.clone()));
        }
    } else if s.frame_loading {
        content =
            content.child(ui::card(p, "annotate-loading").child(ui::dim(p, "Loading ROI frame…")));
    }
    if let Some(error) = &s.frame_error {
        content = content.child(ui::error(p, "annotate-frame-error", error.clone()));
    }

    content = content.child(labels_view(s, p));
    if let Some(error) = &s.error {
        content = content.child(ui::error(p, "annotate-error", error.clone()));
    }
    if let Some(status) = &s.save_status {
        content = content.child(ui::status(p, "annotate-saved", status.clone()));
    }
    content = content.child(
        row()
            .w_full()
            .gap(space::S2)
            .child(ui::press_if(
                s.can_save(!workspace.is_empty()),
                ui::button(p, "annotate-save", "Save annotation", true, true),
                |s, _| s.save_annotation(),
            ))
            .child(ui::dim(
                p,
                if s.dirty {
                    "Unsaved mask or label changes"
                } else {
                    "No unsaved changes"
                },
            )),
    );
    content
}

fn labels_view(s: &AnnotateState, p: Paint) -> El {
    let mut section = ui::card(p, "annotate-labels")
        .child(ui::heading(p, "Labels"))
        .child(ui::dim(
            p,
            "Labels are workspace-wide (annotations/labels.json) and saved through the core.",
        ));
    let mut row_labels = row().w_full().gap(space::S2);
    for label in &s.labels {
        let selected = s.selected_label.as_deref() == Some(label.id.as_str());
        let id = label.id.clone();
        let key = format!("annotate-label-{}", label.id);
        row_labels = row_labels.child(ui::press_if(
            true,
            ui::chip(
                p,
                key,
                format!("{} · {}", label.name, label.color),
                selected,
            ),
            move |s, _| s.select_annotate_label(id.clone()),
        ));
    }
    if s.labels.is_empty() {
        row_labels = row_labels.child(ui::dim(p, "No labels yet."));
    }
    section = section.child(row_labels);
    section = section.child(
        row()
            .w_full()
            .gap(space::S2)
            .child(
                text_input(&s.new_label_name, type_::BODY)
                    .key("annotate-label-name")
                    .label("New label name")
                    .single_line()
                    .w(180.0)
                    .padding(space::S2)
                    .radius(6.0)
                    .fill(p.t.bg)
                    .border(1.0, p.t.card_border)
                    .on_edit(|s: &mut crate::Desktop| &mut s.annotate.new_label_name),
            )
            .child(
                text_input(&s.new_label_color, type_::BODY)
                    .key("annotate-label-color")
                    .label("Label color")
                    .single_line()
                    .w(110.0)
                    .padding(space::S2)
                    .radius(6.0)
                    .fill(p.t.bg)
                    .border(1.0, p.t.card_border)
                    .on_edit(|s: &mut crate::Desktop| &mut s.annotate.new_label_color),
            )
            .child(ui::press_if(
                s.add_label_input().is_some(),
                ui::button(p, "annotate-label-add", "Add label", true, false),
                |s, _| s.add_annotation_label(),
            )),
    );
    section
}

pub fn page(s: &AnnotateState, p: Paint, workspace: Option<&str>) -> El {
    col()
        .key("annotate-page")
        .w_full()
        .min_h(0.0)
        .gap(space::S3)
        .scroll(ScrollSpec::default())
        .child(view(s, p, workspace))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::field_reassign_with_default)]

    use super::*;
    use lisca_native::{RoiBoxV2, RoiPositionV2, INTERFACE_VERSION};

    fn scan() -> RoiWorkspaceScanV2 {
        RoiWorkspaceScanV2 {
            version: INTERFACE_VERSION,
            positions: vec![RoiPositionV2 {
                pos: 0,
                channels: vec![0, 1],
                times: vec![0, 1],
                z_slices: vec![0],
                rois: vec![RoiBoxV2 {
                    roi: 0,
                    file_name: "Roi0.tif".to_string(),
                    x: 0,
                    y: 0,
                    w: 8,
                    h: 8,
                }],
            }],
        }
    }

    fn frame() -> FrameV1 {
        FrameV1::new(8, 8, vec![100; 64], ContrastRangeV1 { min: 0, max: 200 })
    }

    #[test]
    fn a_scan_selects_the_first_roi_and_axes() {
        let mut annotate = AnnotateState::default();
        annotate.scan_token = 1;
        assert!(annotate.accept_scan(1, scan()));
        assert_eq!(annotate.pos, 0);
        assert_eq!(annotate.roi, 0);
        assert_eq!(annotate.roi_size(), Some((8, 8)));
    }

    #[test]
    fn painting_marks_dirty_and_encodes_a_png() {
        let mut annotate = AnnotateState::default();
        annotate.accept_frame(0, frame());
        annotate.mask = Some(MaskBuf::empty(8, 8));
        assert!(annotate.interact(4.0, 4.0, 8.0, 8.0));
        assert!(annotate.dirty);
        let input = annotate.save_input("/w").expect("input");
        assert_eq!(input.frame.pos, 0);
        assert!(input.mask.is_some());
        assert!(input.mask.expect("mask").bytes.len() > 8);
    }

    #[test]
    fn a_painted_mask_needs_a_label_before_save_is_offered() {
        let mut annotate = AnnotateState::default();
        annotate.accept_frame(0, frame());
        annotate.mask = Some(MaskBuf::empty(8, 8));
        annotate.interact(4.0, 4.0, 8.0, 8.0);
        assert!(annotate.dirty);
        assert!(!annotate.can_save(true));
        annotate.selected_label = Some("cell".to_string());
        assert!(annotate.can_save(true));
    }

    #[test]
    fn a_stale_frame_or_smart_reply_is_ignored() {
        let mut annotate = AnnotateState::default();
        annotate.frame_token = 2;
        assert!(!annotate.accept_frame(1, frame()));
        annotate.smart_token = 9;
        assert!(!annotate.accept_smart_error(8, "late".to_string()));
        assert!(annotate.smart_error.is_none());
        assert!(annotate.accept_smart_error(9, "service unavailable".to_string()));
        assert_eq!(annotate.smart_error.as_deref(), Some("service unavailable"));
    }

    #[test]
    fn smart_segment_preserves_other_classes_and_clears_only_the_active_class() {
        let mut annotate = AnnotateState::default();
        annotate.accept_frame(0, frame());
        annotate.labels = vec![
            AnnotationLabelV2 {
                id: "a".to_string(),
                name: "A".to_string(),
                color: "#22c55e".to_string(),
            },
            AnnotationLabelV2 {
                id: "b".to_string(),
                name: "B".to_string(),
                color: "#38bdf8".to_string(),
            },
            AnnotationLabelV2 {
                id: "c".to_string(),
                name: "C".to_string(),
                color: "#f97316".to_string(),
            },
        ];
        annotate.selected_label = Some("a".to_string());
        let mut pixels = vec![0u8; 8 * 8];
        pixels[0] = 1;
        pixels[1] = 1;
        pixels[2] = 2;
        pixels[3] = 3;
        annotate.mask = Some(MaskBuf {
            width: 8,
            height: 8,
            pixels,
        });
        let mut binary = vec![0u8; 8 * 8];
        binary[1] = 1;
        binary[2] = 1;
        annotate.smart_token = 1;
        assert!(annotate.accept_smart(
            1,
            SmartSegmentResultV2 {
                version: INTERFACE_VERSION,
                width: 8,
                height: 8,
                mask: binary,
            }
        ));
        let mask = annotate.mask.expect("mask");
        assert_eq!(
            mask.pixels[0], 0,
            "active class pixel not in prediction clears"
        );
        assert_eq!(mask.pixels[1], 1);
        assert_eq!(
            mask.pixels[2], 1,
            "predicted pixel becomes the active class"
        );
        assert_eq!(mask.pixels[3], 3, "another class is preserved");
        assert!(mask.pixels[4..].iter().all(|&value| value == 0));
    }

    #[test]
    fn adding_a_label_builds_a_stable_id_and_keeps_existing_labels() {
        let mut annotate = AnnotateState::default();
        annotate.labels = vec![AnnotationLabelV2 {
            id: "cell".to_string(),
            name: "Cell".to_string(),
            color: "#22c55e".to_string(),
        }];
        annotate.new_label_name = TextEdit::new("Dead Cell");
        assert_eq!(annotate.add_label_input().expect("labels").len(), 2);
        annotate.new_label_name = TextEdit::new("Cell");
        assert!(annotate.add_label_input().is_none());
    }

    #[test]
    fn a_same_size_roi_change_replaces_the_previous_mask_and_clears_dirty() {
        let mut annotate = AnnotateState::default();
        annotate.frame_token = 1;
        assert!(annotate.accept_frame(1, frame()));
        let mut stale = MaskBuf::empty(8, 8);
        stale.pixels[0] = 1;
        annotate.mask = Some(stale);
        annotate.mask_frame = Some(RoiFrameIndexV2 {
            pos: 0,
            roi: 0,
            channel: 0,
            time: 0,
            z: 0,
        });
        annotate.dirty = true;

        annotate.roi = 1;
        annotate.frame_token = 2;
        assert!(annotate.accept_frame(2, frame()));

        let mask = annotate.mask.as_ref().expect("fresh mask");
        assert!(mask.is_blank(), "the previous ROI mask cannot bleed in");
        assert_eq!(annotate.mask_frame, Some(annotate.frame_index()));
        assert!(!annotate.dirty);
    }

    #[test]
    fn a_maskless_annotation_clears_a_stale_same_size_mask_to_empty() {
        let mut annotate = AnnotateState::default();
        annotate.frame_token = 1;
        assert!(annotate.accept_frame(1, frame()));
        let mut stale = MaskBuf::empty(8, 8);
        stale.pixels[3] = 1;
        annotate.mask = Some(stale);
        annotate.mask_frame = Some(RoiFrameIndexV2 {
            pos: 0,
            roi: 9,
            channel: 0,
            time: 0,
            z: 0,
        });
        annotate.dirty = false;
        annotate.load_token = 4;

        assert!(annotate.accept_annotation(4, None, None));

        let mask = annotate.mask.as_ref().expect("empty mask");
        assert!(mask.is_blank());
        assert_eq!((mask.width, mask.height), (8, 8));
        assert_eq!(annotate.mask_frame, Some(annotate.frame_index()));
    }

    #[test]
    fn painting_on_the_loaded_frame_survives_a_late_annotation_reply() {
        let mut annotate = AnnotateState::default();
        annotate.frame_token = 1;
        assert!(annotate.accept_frame(1, frame()));
        annotate.load_token = 4;
        assert!(annotate.interact(4.0, 4.0, 8.0, 8.0));
        let painted = annotate.mask.clone().expect("painted mask");

        assert!(annotate.accept_annotation(
            4,
            Some("cell".to_string()),
            Some(MaskBuf::empty(8, 8))
        ));

        assert_eq!(annotate.mask, Some(painted));
        assert!(annotate.dirty);
        assert_eq!(annotate.selected_label.as_deref(), Some("cell"));
    }

    #[test]
    fn a_smart_result_for_a_previous_frame_is_ignored() {
        let mut annotate = AnnotateState::default();
        annotate.frame_token = 1;
        assert!(annotate.accept_frame(1, frame()));
        annotate.mask_frame = Some(RoiFrameIndexV2 {
            pos: 0,
            roi: 0,
            channel: 0,
            time: 0,
            z: 0,
        });
        annotate.roi = 1;
        annotate.smart_token = 8;
        let result = SmartSegmentResultV2 {
            version: INTERFACE_VERSION,
            width: 8,
            height: 8,
            mask: vec![1; 64],
        };
        assert!(!annotate.accept_smart(8, result));
    }

    #[test]
    fn a_save_reply_does_not_clear_an_edit_that_arrived_while_it_was_pending() {
        let mut annotate = AnnotateState::default();
        annotate.frame_token = 1;
        assert!(annotate.accept_frame(1, frame()));
        annotate.selected_label = Some("cell".to_string());
        annotate.save_token = 1;
        annotate.submitted_revision = annotate.revision;
        assert!(annotate.interact(4.0, 4.0, 8.0, 8.0));

        assert!(annotate.accept_save(1));

        assert!(annotate.dirty, "the newer paint is still unsaved");
        assert_eq!(
            annotate.save_status.as_deref().map(str::is_empty),
            Some(false)
        );

        annotate.submitted_revision = annotate.revision;
        assert!(annotate.accept_save(1));
        assert!(!annotate.dirty, "an unchanged revision may clear dirty");
    }
}
