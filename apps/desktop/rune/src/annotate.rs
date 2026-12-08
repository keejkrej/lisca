//! Annotate: cropped ROI navigation, per-frame labels and masks, a tested brush,
//! Smart segment, and atomic annotation saves.
//!
//! A mask is real pixel state (`MaskBuf`), not a decorative overlay. The Save
//! control is only attached when the frame is dirty, so it cannot claim to save
//! an unchanged image. Smart segment runs the core's SlimSAM kernel; when that
//! service is unavailable the exact error is shown and the mask is untouched.

use rune::tok::space;
use rune::{col, el, row, text, text_input, El, Pixels, TextEdit};

use lisca_native::{
    AnnotationLabelV2, ContrastRangeV1, FrameV1, RoiFrameIndexV2, RoiWorkspaceScanV2,
    SaveRoiAnnotationInputV2, SmartSegmentPointV2, SmartSegmentResultV2,
};

use crate::imaging::{self, MaskBuf};
use crate::route::Route;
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

    const fn shortcut(self) -> usize {
        match self {
            Tool::Brush => 1,
            Tool::Point => 3,
            Tool::Erase => 4,
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum AnnotationMode {
    #[default]
    Classification,
    Segmentation,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NavigationAxis {
    Position,
    Roi,
    Channel,
    Frame,
    Plane,
}

impl NavigationAxis {
    const fn label(self) -> &'static str {
        match self {
            Self::Position => "Position",
            Self::Roi => "ROI",
            Self::Channel => "Channel",
            Self::Frame => "Frame",
            Self::Plane => "Z plane",
        }
    }

    const fn keys(self) -> [&'static str; 4] {
        match self {
            Self::Position => [
                "annotate-position-picker",
                "annotate-pos-prev",
                "annotate-pos-next",
                "",
            ],
            Self::Roi => [
                "annotate-roi-picker",
                "annotate-roi-axis-prev",
                "annotate-roi-axis-next",
                "",
            ],
            Self::Channel => [
                "annotate-channel-picker",
                "annotate-channel-prev",
                "annotate-channel",
                "",
            ],
            Self::Frame => [
                "annotate-time",
                "annotate-time-prev",
                "annotate-time-next",
                "annotate-frame-track",
            ],
            Self::Plane => [
                "annotate-plane",
                "annotate-plane-prev",
                "annotate-plane-next",
                "annotate-plane-track",
            ],
        }
    }

    const fn uses_slider(self) -> bool {
        matches!(self, Self::Frame | Self::Plane)
    }
}

struct AnnotationEdit {
    mask: Option<MaskBuf>,
    label: Option<String>,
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
    segmentation_label: Option<String>,
    pub new_label_name: TextEdit,
    pub new_label_color: TextEdit,

    pub tool: Tool,
    pub brush_size: f32,
    pub points: Vec<SmartSegmentPointV2>,
    mode: AnnotationMode,
    navigation_picker: Option<NavigationAxis>,
    edit_labels: bool,
    contrast_locked: bool,
    contrast: Option<ContrastRangeV1>,
    undo: Vec<AnnotationEdit>,
    redo: Vec<AnnotationEdit>,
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
            segmentation_label: None,
            new_label_name: TextEdit::new(""),
            new_label_color: TextEdit::new("#22c55e"),
            tool: Tool::Brush,
            brush_size: 8.0,
            points: Vec::new(),
            mode: AnnotationMode::default(),
            navigation_picker: None,
            edit_labels: false,
            contrast_locked: false,
            contrast: None,
            undo: Vec::new(),
            redo: Vec::new(),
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

    fn axis_value(&self, axis: NavigationAxis) -> u32 {
        match axis {
            NavigationAxis::Position => self.pos,
            NavigationAxis::Roi => self.roi,
            NavigationAxis::Channel => self.channel,
            NavigationAxis::Frame => self.time,
            NavigationAxis::Plane => self.z,
        }
    }

    fn axis_tags(&self, axis: NavigationAxis) -> Vec<u32> {
        let Some(scan) = &self.scan else {
            return Vec::new();
        };
        if axis == NavigationAxis::Position {
            return scan.positions.iter().map(|position| position.pos).collect();
        }
        let Some(position) = scan
            .positions
            .iter()
            .find(|position| position.pos == self.pos)
        else {
            return Vec::new();
        };
        match axis {
            NavigationAxis::Position => unreachable!("positions belong to the scan"),
            NavigationAxis::Roi => position.rois.iter().map(|roi| roi.roi).collect(),
            NavigationAxis::Channel => position.channels.clone(),
            NavigationAxis::Frame => position.times.clone(),
            NavigationAxis::Plane => position.z_slices.clone(),
        }
    }

    fn choose_axis_tag(&mut self, axis: NavigationAxis, tag: u32) -> bool {
        if self.dirty || !self.axis_tags(axis).contains(&tag) {
            return false;
        }
        self.navigation_picker = None;
        if self.axis_value(axis) == tag {
            return false;
        }
        match axis {
            NavigationAxis::Position => self.set_position(tag),
            NavigationAxis::Roi => self.roi = tag,
            NavigationAxis::Channel => self.channel = tag,
            NavigationAxis::Frame => self.time = tag,
            NavigationAxis::Plane => self.z = tag,
        }
        true
    }

    fn choose_axis_index(&mut self, axis: NavigationAxis, index: usize) -> bool {
        self.axis_tags(axis)
            .get(index)
            .copied()
            .is_some_and(|tag| self.choose_axis_tag(axis, tag))
    }

    pub(crate) fn can_step_roi(&self, forward: bool) -> bool {
        !self.dirty
            && crate::app::shortcuts::adjacent_tag(
                &self.axis_tags(NavigationAxis::Roi),
                self.roi,
                forward,
            )
            .is_some()
    }

    pub(crate) fn select_tool_shortcut(&mut self, index: usize) -> bool {
        if self.mode != AnnotationMode::Segmentation || self.frame_loading || self.frame.is_none() {
            return false;
        }
        let Some(tool) = [Tool::Brush, Tool::Point, Tool::Erase]
            .into_iter()
            .find(|tool| self.tool_shortcut(*tool) == Some(index + 1))
        else {
            return false;
        };
        self.tool = tool;
        true
    }

    fn tool_shortcut(&self, tool: Tool) -> Option<usize> {
        // Studio uses 4 for the current tool family's eraser. Rune has the
        // brush eraser, but has no Smart-point erase operation.
        (tool != Tool::Erase || self.tool != Tool::Point).then(|| tool.shortcut())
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
            self.undo.clear();
            self.redo.clear();
        }
        if !self.contrast_locked {
            self.contrast = None;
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
        self.frame = None;
        self.mask = None;
        self.mask_frame = None;
        self.clear_history();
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
        if !painted_this_frame || self.selected_label.is_none() {
            self.selected_label = label;
        }
        true
    }

    pub fn accept_labels(&mut self, token: u64, labels: Vec<AnnotationLabelV2>) -> bool {
        if token != self.labels_token {
            return false;
        }
        self.labels = labels;
        if !self
            .labels
            .iter()
            .any(|label| self.segmentation_label.as_deref() == Some(label.id.as_str()))
        {
            self.segmentation_label = self.labels.first().map(|label| label.id.clone());
        }
        true
    }

    pub fn accept_saved_labels(&mut self, token: u64, labels: Vec<AnnotationLabelV2>) -> bool {
        if token != self.labels_save_token {
            return false;
        }
        self.labels = labels;
        true
    }

    pub(crate) fn select_new_label(&mut self, id: String) {
        self.segmentation_label = Some(id);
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
        self.segmentation_label
            .as_ref()
            .or(self.selected_label.as_ref())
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
        let window = self
            .display_contrast()
            .expect("loaded frame has a display range");
        let rgba = imaging::frame_rgba_with_mask(frame, window, self.mask.as_ref());
        self.image.set(frame.width, frame.height, rgba);
    }

    fn auto_contrast(&self) -> Option<ContrastRangeV1> {
        let frame = self.frame.as_ref()?;
        Some(ContrastRangeV1 {
            min: frame.contrast.min,
            max: frame.contrast.max.max(frame.contrast.min.saturating_add(1)),
        })
    }

    fn display_contrast(&self) -> Option<ContrastRangeV1> {
        self.contrast.or_else(|| self.auto_contrast())
    }

    fn toggle_lock(&mut self) {
        if !self.contrast_locked {
            self.contrast = self.display_contrast();
        }
        self.contrast_locked = !self.contrast_locked;
    }

    fn reset_contrast(&mut self) {
        self.contrast = if self.contrast_locked {
            self.auto_contrast()
        } else {
            None
        };
        self.repaint();
    }

    fn set_contrast(&mut self, low: bool, at: f32, width: f32) {
        if self.frame.is_none() || width <= 0.0 {
            return;
        }
        let value = ((at / width).clamp(0.0, 1.0) * f32::from(u16::MAX)).round() as u32;
        let mut contrast = self.display_contrast().unwrap_or(ContrastRangeV1 {
            min: 0,
            max: u32::from(u16::MAX),
        });
        if low {
            contrast.min = value.min(contrast.max.saturating_sub(1));
        } else {
            contrast.max = value.max(contrast.min + 1);
        }
        self.contrast = Some(contrast);
        self.contrast_locked = true;
        self.repaint();
    }

    fn snapshot(&self) -> AnnotationEdit {
        AnnotationEdit {
            mask: self.mask.clone(),
            label: self.selected_label.clone(),
        }
    }

    fn remember_edit(&mut self) {
        // A gesture records one entry, irrespective of how many move events it emits.
        if self.undo.len() == 32 {
            self.undo.remove(0);
        }
        self.undo.push(self.snapshot());
        self.redo.clear();
    }

    fn restore_edit(&mut self, redo: bool) {
        if self.frame_loading || self.frame.is_none() {
            return;
        }
        let current = self.snapshot();
        let previous = if redo {
            self.redo.pop().inspect(|_| self.undo.push(current))
        } else {
            self.undo.pop().inspect(|_| self.redo.push(current))
        };
        if let Some(previous) = previous {
            self.mask = previous.mask;
            self.selected_label = previous.label;
            self.mark_dirty();
            self.repaint();
        }
    }

    fn clear_history(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }

    fn can_clear_segmentation(&self) -> bool {
        self.mode == AnnotationMode::Segmentation
            && !self.frame_loading
            && self.mask.as_ref().is_some_and(|mask| !mask.is_blank())
    }

    fn clear_segmentation(&mut self) {
        if self.can_clear_segmentation() {
            self.remember_edit();
            self.clear_mask();
        }
    }

    /// One pointer location in the canvas: paint, erase, or add a Smart point.
    /// Returns true when the mask, points, or dirty state changed.
    pub fn interact(&mut self, x: f32, y: f32, w: f32, h: f32) -> bool {
        if self.frame_loading || self.frame.is_none() || w <= 0.0 || h <= 0.0 {
            return false;
        }
        match self.tool {
            Tool::Brush | Tool::Erase => {
                let class = if self.tool == Tool::Brush {
                    self.active_label_value()
                } else {
                    0
                };
                let Some(mask) = &mut self.mask else {
                    return false;
                };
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
        if self.frame_loading {
            return;
        }
        let Some(frame) = &self.frame else {
            return;
        };
        self.mask = Some(MaskBuf::empty(frame.width, frame.height));
        self.mask_frame = Some(self.frame_index());
        self.mark_dirty();
        self.repaint();
    }

    pub fn remove_mask(&mut self) {
        if self.frame_loading || self.frame.is_none() {
            return;
        }
        self.mask = None;
        self.mask_frame = Some(self.frame_index());
        self.mark_dirty();
        self.repaint();
    }

    pub fn can_save(&self, workspace: bool) -> bool {
        let mask_needs_label = self
            .mask
            .as_ref()
            .map(|mask| {
                !mask.is_blank()
                    && self.segmentation_label.is_none()
                    && self.selected_label.is_none()
                    && self.labels.is_empty()
            })
            .unwrap_or(false);
        workspace
            && !self.frame_loading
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
        if self.frame_loading || self.points.is_empty() {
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

pub fn stage(s: &AnnotateState, p: Paint, workspace: Option<&str>, expert: bool) -> ui::Stage {
    let owned = workspace.is_some();
    let mut center = col()
        .key("annotate-page")
        .w_full()
        .h_full()
        .min_h(0.0)
        .px(28.0)
        .pt(24.0)
        .pb(32.0)
        .gap(24.0);
    if let Some(frame) = s.frame.as_ref().filter(|_| !s.frame_loading) {
        let ratio = frame.width as f32 / frame.height.max(1) as f32;
        let mut canvas = el()
            .key("annotate-canvas")
            .aspect_fit(ratio)
            .fill(p.t.control_track)
            .pixels(&s.image)
            .image_filter(rune::ImageFilter::Nearest)
            .role("img")
            .label("ROI annotation canvas");
        if s.mode == AnnotationMode::Segmentation && !s.frame_loading {
            canvas = canvas.on_drag(|state: &mut crate::Desktop, drag: &mut rune::Drag, _| {
                if drag.phase == rune::Phase::Up {
                    return;
                }
                if drag.phase == rune::Phase::Down && state.annotate.tool != Tool::Point {
                    state.annotate.remember_edit();
                }
                if state.annotate.tool != Tool::Point || drag.phase == rune::Phase::Down {
                    state.annotate_interact(drag.x, drag.y, drag.w, drag.h);
                }
            });
        }
        center = center
            .child(el().w_full().grow(1.0).min_h(0.0).center().child(canvas))
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .child(
                        text(format!("ROI {} · CHANNEL {}", s.roi, s.channel))
                            .font(ui::CAPTION)
                            .color(p.t.text_secondary),
                    )
                    .child(
                        text(format!("{} × {} PX", frame.width, frame.height))
                            .font(ui::CAPTION)
                            .color(p.t.text_secondary),
                    ),
            );
    } else {
        center = center.justify_center().center_y().child(ui::dim(
            p,
            if !owned {
                "Open a workspace in the Assay stage first."
            } else if s.frame_loading || s.scan_loading {
                "Loading ROI frame…"
            } else {
                "Crop an aligned position to open its ROIs here."
            },
        ));
    }
    for (key, error) in [
        ("annotate-scan-error", &s.scan_error),
        ("annotate-frame-error", &s.frame_error),
        ("annotate-smart-error", &s.smart_error),
        ("annotate-error", &s.error),
    ] {
        if let Some(error) = error {
            center = center.child(ui::error(p, key, error.clone()));
        }
    }
    if let Some(status) = &s.save_status {
        center = center.child(ui::status(p, "annotate-saved", status.clone()));
    }

    let mut rail = col().w_full().gap(16.0);
    if s.scan
        .as_ref()
        .is_some_and(|scan| scan.positions.iter().any(|position| position.pos == s.pos))
    {
        rail = rail.child(navigation(s, p, expert));
    } else if owned {
        rail = rail.child(
            ui::rail_section(p, "annotate-navigation", "Navigation").child(ui::press_if(
                !s.scan_loading,
                ui::button(
                    p,
                    "annotate-load-scan",
                    "Refresh ROIs",
                    !s.scan_loading,
                    false,
                )
                .w_full(),
                |s, _| s.load_roi_workspace(),
            )),
        );
    }
    if s.frame.is_some() {
        rail = rail
            .child(contrast_view(s, p))
            .child(mode_view(s, p))
            .child(labels_view(s, p))
            .child(edit_view(s, p));
        if s.mode == AnnotationMode::Segmentation {
            rail = rail.child(tools_view(s, p));
        }
    }
    rail = rail.child(action_view(s, p, owned));
    ui::Stage::instrument(center, rail)
}

fn navigation(s: &AnnotateState, p: Paint, expert: bool) -> El {
    let mut section = ui::rail_section(p, "annotate-navigation", "Navigation");
    for axis in [
        NavigationAxis::Position,
        NavigationAxis::Roi,
        NavigationAxis::Channel,
        NavigationAxis::Frame,
        NavigationAxis::Plane,
    ] {
        if expert || matches!(axis, NavigationAxis::Channel | NavigationAxis::Frame) {
            section = section.child(navigation_row(s, p, axis));
        }
    }
    section
}

fn navigation_row(s: &AnnotateState, p: Paint, axis: NavigationAxis) -> El {
    let tags = s.axis_tags(axis);
    let value = s.axis_value(axis);
    let index = tags.iter().position(|&tag| tag == value).unwrap_or(0);
    let previous = index.checked_sub(1).and_then(|i| tags.get(i)).copied();
    let next = tags.get(index + 1).copied();
    let [key, prev_key, next_key, track_key] = axis.keys();
    let can_choose = !s.dirty && !tags.is_empty();
    let title = axis.label();
    let label = if axis == NavigationAxis::Roi {
        value.to_string()
    } else if tags.is_empty() {
        "—".to_string()
    } else {
        format!("{value} ({}/{})", index + 1, tags.len())
    };
    let mut description = row().w_full().justify_between().child(ui::body(p, title));
    let middle = if axis.uses_slider() {
        description = description.child(
            text(label)
                .key(key)
                .font(ui::BODY)
                .color(p.t.text_secondary),
        );
        crate::align::axis_track(
            p,
            track_key,
            index,
            tags.len(),
            title,
            can_choose && tags.len() > 1,
            move |state, value, _| {
                if state
                    .annotate
                    .choose_axis_index(axis, value.round() as usize)
                {
                    state.reload_annotate_frame();
                }
            },
        )
        .grow(1.0)
    } else {
        ui::press_if(
            can_choose,
            row()
                .key(key)
                .grow(1.0)
                .min_w(0.0)
                .h(28.0)
                .px(10.0)
                .items_center()
                .justify_between()
                .fill(p.t.bg)
                .border(1.0, p.t.card_border)
                .hover_fill(p.t.control_track)
                .role("combobox")
                .label(title)
                .expanded(s.navigation_picker == Some(axis))
                .focusable(true)
                .child(text(label).font(ui::CONTROL).color(p.t.text).truncate())
                .child(text("⌄").font(ui::BODY).color(p.t.text).inert()),
            move |state, _| {
                let active = &mut state.annotate.navigation_picker;
                *active = (*active != Some(axis)).then_some(axis);
            },
        )
    };
    let controls = row()
        .w_full()
        .gap(8.0)
        .items_center()
        .child(navigation_step(
            p, axis, prev_key, previous, false, can_choose,
        ))
        .child(middle)
        .child(navigation_step(p, axis, next_key, next, true, can_choose));
    let mut field = col().w_full().gap(8.0).child(description).child(controls);
    if !axis.uses_slider() && can_choose && s.navigation_picker == Some(axis) {
        let mut options = col()
            .key(format!("{key}-options"))
            .w_full()
            .max_h(180.0)
            .padding(2.0)
            .border(1.0, p.t.card_border)
            .fill(p.t.card)
            .scroll(rune::ScrollSpec::default());
        for tag in tags {
            options = options.child(
                ui::chip(
                    p,
                    format!("{key}-option-{tag}"),
                    tag.to_string(),
                    tag == value,
                )
                .w_full()
                .on_press(move |state: &mut crate::Desktop| select_axis(state, axis, tag)),
            );
        }
        field = field.child(options);
    }
    field
}

fn navigation_step(
    p: Paint,
    axis: NavigationAxis,
    key: &'static str,
    tag: Option<u32>,
    forward: bool,
    enabled: bool,
) -> El {
    let label = if forward { "Next" } else { "Previous" };
    ui::press_if(
        enabled && tag.is_some(),
        ui::top_icon(p, key, if forward { "›" } else { "‹" }, axis.label())
            .size(32.0, 32.0)
            .label(format!("{label} {}", axis.label())),
        move |state, _| {
            if let Some(tag) = tag {
                select_axis(state, axis, tag);
            }
        },
    )
}

fn select_axis(state: &mut crate::Desktop, axis: NavigationAxis, tag: u32) {
    if state.annotate.choose_axis_tag(axis, tag) {
        state.reload_annotate_frame();
    }
}

pub(crate) fn step_frame_shortcut(state: &mut crate::Desktop, forward: bool) -> bool {
    let Some(tag) = crate::app::shortcuts::adjacent_tag(
        &state.annotate.axis_tags(NavigationAxis::Frame),
        state.annotate.time,
        forward,
    ) else {
        return false;
    };
    if !state.annotate.choose_axis_tag(NavigationAxis::Frame, tag) {
        return false;
    }
    state.reload_annotate_frame();
    true
}

fn contrast_view(s: &AnnotateState, p: Paint) -> El {
    let domain = u32::from(u16::MAX);
    let contrast = s.display_contrast().unwrap_or(ContrastRangeV1 {
        min: 0,
        max: domain,
    });
    let mut section = ui::rail_section(p, "annotate-contrast", "Contrast")
        .child(
            text("Display only. Analysis uses the original intensities.")
                .font(ui::BODY)
                .color(p.t.text_secondary)
                .wrap(),
        )
        .child(
            row()
                .w_full()
                .gap(space::S2)
                .child(
                    ui::checkbox(p, "annotate-contrast-lock", "Lock", s.contrast_locked)
                        .grow(1.0)
                        .h(32.0)
                        .label("Lock contrast")
                        .on_press(|state: &mut crate::Desktop| state.annotate.toggle_lock()),
                )
                .child(ui::press_if(
                    true,
                    ui::button(p, "annotate-contrast-auto", "Auto", true, false)
                        .grow(1.0)
                        .h(32.0),
                    |state, _| state.annotate.reset_contrast(),
                )),
        );
    for (low, label, key, value) in [
        (true, "Min", "annotate-contrast-min", contrast.min),
        (false, "Max", "annotate-contrast-max", contrast.max),
    ] {
        section = section
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .child(ui::body(p, label))
                    .child(ui::dim(p, value.to_string())),
            )
            .child(
                crate::align::axis_track(
                    p,
                    key,
                    value as usize,
                    domain as usize + 1,
                    label,
                    true,
                    move |state, value, max| state.annotate.set_contrast(low, value, max),
                )
                .w_full()
                .h(16.0),
            );
    }
    section
}

fn mode_view(s: &AnnotateState, p: Paint) -> El {
    let mut choices = row().w_full();
    for (key, label, mode) in [
        (
            "annotate-classification",
            "Classification",
            AnnotationMode::Classification,
        ),
        (
            "annotate-segmentation",
            "Segmentation",
            AnnotationMode::Segmentation,
        ),
    ] {
        choices = choices.child(
            ui::chip(p, key, label, s.mode == mode)
                .grow(1.0)
                .on_press(move |state: &mut crate::Desktop| state.annotate.mode = mode),
        );
    }
    ui::rail_section(p, "annotate-mode", "Mode").child(choices)
}

fn labels_view(s: &AnnotateState, p: Paint) -> El {
    let mut section = ui::rail_section(p, "annotate-labels", "Labels");
    for (index, label) in s.labels.iter().enumerate() {
        let selected = match s.mode {
            AnnotationMode::Classification => s.selected_label.as_deref(),
            AnnotationMode::Segmentation => s.segmentation_label.as_deref(),
        } == Some(label.id.as_str());
        let id = label.id.clone();
        let key = format!("annotate-label-{}", label.id);
        let button = ui::chip(p, key, label.name.clone(), selected).w_full();
        let button = if index < 9 {
            button.shortcut_hint(format!("Shift+{}", index + 1))
        } else {
            button
        };
        section = section.child(ui::press_if(!s.frame_loading, button, move |state, _| {
            activate_label(state, id.clone())
        }));
    }
    section = section.child(ui::press_if(
        true,
        ui::button(p, "annotate-edit-labels", "Edit labels", true, false).w_full(),
        |state, _| state.annotate.edit_labels = !state.annotate.edit_labels,
    ));
    if s.edit_labels {
        section = section
            .child(
                text_input(&s.new_label_name, ui::BODY)
                    .key("annotate-label-name")
                    .label("New label name")
                    .single_line()
                    .w_full()
                    .h(32.0)
                    .padding(space::S2)
                    .fill(p.t.card)
                    .color(p.t.text)
                    .border(1.0, p.t.card_border)
                    .on_edit(|state: &mut crate::Desktop| &mut state.annotate.new_label_name),
            )
            .child(
                text_input(&s.new_label_color, ui::BODY)
                    .key("annotate-label-color")
                    .label("Label color")
                    .single_line()
                    .w_full()
                    .h(32.0)
                    .padding(space::S2)
                    .fill(p.t.card)
                    .color(p.t.text)
                    .border(1.0, p.t.card_border)
                    .on_edit(|state: &mut crate::Desktop| &mut state.annotate.new_label_color),
            )
            .child(ui::press_if(
                s.add_label_input().is_some(),
                ui::button(p, "annotate-label-add", "Add label", true, false).w_full(),
                |state, _| state.add_annotation_label(),
            ));
    }
    section
}

fn activate_label(state: &mut crate::Desktop, id: String) {
    if state.annotate.mode == AnnotationMode::Segmentation {
        state.annotate.segmentation_label = Some(id);
    } else {
        state.annotate.remember_edit();
        state.select_annotate_label(id);
    }
}

pub(crate) fn select_label_shortcut(state: &mut crate::Desktop, index: usize) -> bool {
    if state.annotate.frame_loading || state.annotate.frame.is_none() {
        return false;
    }
    let Some(label) = state.annotate.labels.get(index) else {
        return false;
    };
    activate_label(state, label.id.clone());
    true
}

fn edit_view(s: &AnnotateState, p: Paint) -> El {
    ui::rail_section(p, "annotate-edit", "Edit")
        .child(
            row()
                .w_full()
                .gap(space::S2)
                .child(ui::press_if(
                    !s.frame_loading && !s.undo.is_empty(),
                    ui::button(p, "annotate-undo", "Undo", true, false).grow(1.0),
                    |state, _| state.annotate.restore_edit(false),
                ))
                .child(ui::press_if(
                    !s.frame_loading && !s.redo.is_empty(),
                    ui::button(p, "annotate-redo", "Redo", true, false).grow(1.0),
                    |state, _| state.annotate.restore_edit(true),
                )),
        )
        .child(
            row()
                .w_full()
                .gap(space::S2)
                .child(ui::press_if(
                    s.can_clear_segmentation(),
                    ui::button(p, "annotate-clear-mask", "Clear", true, false).grow(1.0),
                    |state, _| state.annotate.clear_segmentation(),
                ))
                .child(ui::press_if(
                    s.dirty,
                    ui::button(p, "annotate-discard", "Discard", true, false).grow(1.0),
                    |state, _| {
                        state.annotate.clear_history();
                        state.reload_annotate_frame();
                    },
                )),
        )
}

fn tools_view(s: &AnnotateState, p: Paint) -> El {
    let mut tools = ui::rail_section(p, "annotate-tools", "Tool");
    for (key, tool) in [
        ("annotate-tool-brush", Tool::Brush),
        ("annotate-tool-erase", Tool::Erase),
        ("annotate-tool-point", Tool::Point),
    ] {
        let button = ui::chip(p, key, tool.title(), s.tool == tool).w_full();
        let button = if let Some(shortcut) = s.tool_shortcut(tool) {
            button.shortcut_hint(shortcut.to_string())
        } else {
            button
        };
        tools = tools.child(
            button.on_press(move |state: &mut crate::Desktop| state.set_annotate_tool(tool)),
        );
    }
    if s.tool == Tool::Point {
        let points = !s.points.is_empty();
        tools = tools
            .child(ui::press_if(
                points,
                ui::button(p, "annotate-smart-run", "Segment mask", true, false).w_full(),
                |state, _| {
                    state.annotate.remember_edit();
                    state.run_smart_segment();
                },
            ))
            .child(ui::press_if(
                points,
                ui::button(p, "annotate-smart-clear", "Clear points", true, false).w_full(),
                |state, _| state.clear_smart_points(),
            ));
    } else {
        tools = tools.child(
            row()
                .w_full()
                .gap(space::S2)
                .center_y()
                .child(
                    ui::button(p, "annotate-brush-smaller", "−", true, false)
                        .on_press(|state: &mut crate::Desktop| state.adjust_brush(-1.0)),
                )
                .child(ui::dim(p, format!("Brush {:.0}", s.brush_size)).grow(1.0))
                .child(
                    ui::button(p, "annotate-brush-larger", "+", true, false)
                        .on_press(|state: &mut crate::Desktop| state.adjust_brush(1.0)),
                ),
        );
    }
    tools.child(ui::press_if(
        !s.frame_loading && s.mask.is_some(),
        ui::button(p, "annotate-remove-mask", "Remove mask", true, false).w_full(),
        |state, _| {
            state.annotate.remember_edit();
            state.remove_annotation_mask();
        },
    ))
}

fn action_view(s: &AnnotateState, p: Paint, workspace: bool) -> El {
    let mut actions = ui::rail_section(p, "annotate-actions", "Action")
        .child(ui::press_if(
            s.can_save(workspace),
            ui::button(p, "annotate-save", "Save", true, false)
                .w_full()
                .shortcut_hint(ui::command_hint("S")),
            |state, _| state.save_annotation(),
        ))
        .child(ui::press_if(
            s.can_step_roi(false),
            ui::button(p, "annotate-roi-prev", "Back", true, false)
                .w_full()
                .shortcut_hint(ui::command_hint("←")),
            |state, _| state.step_annotate_roi(false),
        ))
        .child(ui::press_if(
            s.can_step_roi(true),
            ui::button(p, "annotate-roi-next", "Next", true, false)
                .w_full()
                .shortcut_hint(ui::command_hint("→")),
            |state, _| state.step_annotate_roi(true),
        ))
        .child(ui::press_if(
            workspace && s.scan.is_some() && !s.dirty,
            ui::button(p, "annotate-analysis", "Analyze", true, true)
                .w_full()
                .shortcut_hint(ui::command_hint("A")),
            |state, _| state.select_route(Route::Analysis),
        ));
    if s.dirty {
        actions = actions.child(ui::dim(
            p,
            "Save or discard changes before moving to another ROI.",
        ));
    }
    actions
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
    fn expert_navigation_uses_real_roi_time_and_plane_tags() {
        let mut state = AnnotateState::default();
        let mut scan = scan();
        let position = &mut scan.positions[0];
        position.times = vec![6, 12, 24];
        position.z_slices = vec![1, 4];
        position.rois.push(RoiBoxV2 {
            roi: 7,
            file_name: "Roi7.tif".to_string(),
            ..position.rois[0].clone()
        });
        assert!(state.accept_scan(0, scan));
        assert!(state.choose_axis_tag(NavigationAxis::Roi, 7));
        assert!(state.choose_axis_index(NavigationAxis::Frame, 2));
        assert!(state.choose_axis_index(NavigationAxis::Plane, 1));
        assert_eq!((state.roi, state.time, state.z), (7, 24, 4));
        assert!(!state.choose_axis_tag(NavigationAxis::Plane, 2));
        assert!(!state.choose_axis_index(NavigationAxis::Frame, 3));

        state.mark_dirty();
        assert!(!state.choose_axis_tag(NavigationAxis::Roi, 0));
        assert_eq!(state.frame_index().roi, 7);
    }

    #[test]
    fn a_failed_frame_load_cannot_save_or_edit_the_previous_roi_mask() {
        let mut state = AnnotateState::default();
        assert!(state.accept_frame(0, frame()));
        state.roi = 7;
        state.frame_token = 1;
        state.frame_loading = true;
        assert!(!state.interact(4.0, 4.0, 8.0, 8.0));

        assert!(state.accept_frame_error(1, "Missing frame".into()));
        assert!(state.frame.is_none());
        assert!(state.mask.is_none());
        assert!(!state.interact(4.0, 4.0, 8.0, 8.0));
        assert!(!state.can_save(true));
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

    #[test]
    fn annotation_undo_and_redo_preserve_mask_and_label_together() {
        let mut annotate = AnnotateState::default();
        annotate.frame_token = 1;
        assert!(annotate.accept_frame(1, frame()));
        annotate.remember_edit();
        annotate.selected_label = Some("cell".into());
        assert!(annotate.interact(4.0, 4.0, 8.0, 8.0));

        annotate.restore_edit(false);
        assert!(annotate.mask.as_ref().unwrap().is_blank());
        assert!(annotate.selected_label.is_none());
        annotate.restore_edit(true);
        assert!(!annotate.mask.as_ref().unwrap().is_blank());
        assert_eq!(annotate.selected_label.as_deref(), Some("cell"));
    }

    #[test]
    fn clear_is_segmentation_only_and_keeps_the_classification_label() {
        let mut state = AnnotateState::default();
        assert!(state.accept_frame(0, frame()));
        state.selected_label = Some("selected".into());
        assert!(state.interact(4.0, 4.0, 8.0, 8.0));

        assert!(!state.can_clear_segmentation());
        state.clear_segmentation();
        assert!(!state.mask.as_ref().unwrap().is_blank());
        state.mode = AnnotationMode::Segmentation;
        state.clear_segmentation();
        assert!(state.mask.as_ref().unwrap().is_blank());
        assert_eq!(state.selected_label.as_deref(), Some("selected"));
    }

    #[test]
    fn discard_reloads_the_saved_label_but_a_new_edit_wins_over_the_reply() {
        let mut state = AnnotateState::default();
        assert!(state.accept_frame(0, frame()));
        state.selected_label = Some("discarded".into());
        state.load_token = 1;
        assert!(state.accept_annotation(1, Some("saved".into()), None));
        assert_eq!(state.selected_label.as_deref(), Some("saved"));

        state.load_token = 2;
        state.selected_label = Some("new edit".into());
        state.mark_dirty();
        assert!(state.accept_annotation(2, Some("saved".into()), None));
        assert_eq!(state.selected_label.as_deref(), Some("new edit"));
        assert!(state.dirty);
    }

    #[test]
    fn locking_auto_contrast_keeps_the_display_range_on_subsequent_frames() {
        let mut state = AnnotateState::default();
        assert!(state.accept_frame(0, frame()));
        assert_eq!(state.display_contrast().unwrap().max, 200);
        state.toggle_lock();
        let next = FrameV1::new(8, 8, vec![150; 64], ContrastRangeV1 { min: 10, max: 400 });
        state.frame_token = 1;
        assert!(state.accept_frame(1, next));
        assert_eq!(state.display_contrast().unwrap().max, 200);
        state.reset_contrast();
        assert_eq!(state.display_contrast().unwrap().max, 400);
        assert!(state.contrast_locked);
    }

    #[test]
    fn manual_contrast_slider_locks_across_frames() {
        let mut state = AnnotateState::default();
        assert!(state.accept_frame(0, frame()));
        assert!(!state.contrast_locked);
        state.set_contrast(false, 25.0, 100.0);
        assert!(state.contrast_locked);
        let pinned = state.display_contrast().unwrap();
        let next = FrameV1::new(8, 8, vec![150; 64], ContrastRangeV1 { min: 10, max: 400 });
        state.frame_token = 1;
        assert!(state.accept_frame(1, next));
        assert_eq!(state.display_contrast(), Some(pinned));
    }

    #[test]
    fn selecting_a_segmentation_label_cannot_relabel_the_roi() {
        let mut state = AnnotateState::default();
        assert!(state.accept_frame(0, frame()));
        for id in ["classification", "brush"] {
            state.labels.push(AnnotationLabelV2 {
                id: id.into(),
                name: id.into(),
                color: "#22c55e".into(),
            });
        }
        state.selected_label = Some("classification".into());
        // Creating a global label also prepares it as a brush class without
        // implicitly assigning the current ROI's classification.
        state.select_new_label("brush".into());
        assert!(!state.dirty, "choosing a brush class does not edit the ROI");
        state.mode = AnnotationMode::Segmentation;
        assert!(state.interact(4.0, 4.0, 8.0, 8.0));
        assert!(state.mask.as_ref().unwrap().pixels.contains(&2));
        let request = state.save_input("/workspace").unwrap();
        assert_eq!(
            request.classification_label_id.as_deref(),
            Some("classification")
        );
    }
}
