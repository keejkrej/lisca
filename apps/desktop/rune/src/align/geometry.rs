//! Grid edits use source-pixel coordinates. The shape named Square in the
//! instrument is the orthogonal (rect) lattice, with independent X/Y spacing.

use std::collections::BTreeSet;

use lisca_native::{AlignDriftV2, GridShapeV1, GridStateV2};
use rune::{col, row, text_input, Drag, El, Phase, TextEdit};

use super::{axis_track, overlay::drift_at, AlignState};
use crate::ui::{self, Paint};

pub(super) fn canonical_shape(shape: GridShapeV1) -> GridShapeV1 {
    match shape {
        GridShapeV1::Hex => GridShapeV1::Hex,
        GridShapeV1::Square | GridShapeV1::Rect => GridShapeV1::Rect,
    }
}

pub(super) fn default_grid() -> GridStateV2 {
    GridStateV2 {
        enabled: true,
        shape: GridShapeV1::Rect,
        tx: 0.0,
        ty: 0.0,
        rotation: 0.0,
        spacing_a: 160.0,
        spacing_b: 160.0,
        pattern_width: 128.0,
        pattern_height: 128.0,
        opacity: 0.35,
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Pan,
    Rotate,
    Spacing,
    Pattern,
    Magnifier,
}

const TOOLS: [(Tool, &str, &str, &str); 5] = [
    (Tool::Pan, "align-pan", "Pan", "1"),
    (Tool::Rotate, "align-rotate", "Rotate", "2"),
    (Tool::Spacing, "align-zoom-spacing", "Zoom spacing", "3"),
    (Tool::Pattern, "align-zoom-pattern", "Zoom pattern", "4"),
    (Tool::Magnifier, "align-magnifier", "Magnifier", "5"),
];

const FIELDS: [(&str, &str); 7] = [
    ("align-offset-x", "Offset X"),
    ("align-offset-y", "Offset Y"),
    ("align-rotation", "Rotation (°)"),
    ("align-spacing-x", "Spacing X"),
    ("align-spacing-y", "Spacing Y"),
    ("align-pattern-width", "Pattern width"),
    ("align-pattern-height", "Pattern height"),
];

struct Gesture {
    start: GridStateV2,
    drift: Option<AlignDriftV2>,
    previous: [f64; 2],
    touched: BTreeSet<(i32, i32)>,
    dirty: bool,
    rebuild: bool,
}

pub(super) struct Editor {
    fields: [TextEdit; 7],
    tool: Tool,
    lock_spacing: bool,
    lock_pattern: bool,
    edit: bool,
    gesture: Option<Gesture>,
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            fields: values(&default_grid()).map(|value| TextEdit::new(value.to_string())),
            tool: Tool::Pan,
            lock_spacing: true,
            lock_pattern: true,
            edit: false,
            gesture: None,
        }
    }
}

fn values(grid: &GridStateV2) -> [f64; 7] {
    [
        grid.tx,
        grid.ty,
        grid.rotation.to_degrees(),
        grid.spacing_a,
        grid.spacing_b,
        grid.pattern_width,
        grid.pattern_height,
    ]
}

impl Editor {
    pub(super) fn sync(&mut self, grid: &GridStateV2) {
        for (field, value) in self.fields.iter_mut().zip(values(grid)) {
            let text = ((value * 1000.0).round() / 1000.0).to_string();
            if field.text != text {
                field.replace_text(text);
            }
        }
    }
}

fn normalized_rotation(degrees: f64) -> f64 {
    ((degrees + 180.0).rem_euclid(360.0) - 180.0).to_radians()
}

impl AlignState {
    pub(super) fn sync_geometry(&mut self) {
        let [dx, dy] = drift_at(self.current_drift(), self.time);
        let mut shown = self.grid.clone();
        shown.tx += dx;
        shown.ty += dy;
        self.geometry.sync(&shown);
    }

    fn translation_editable(&self) -> bool {
        self.current_drift().is_none_or(|drift| {
            drift.keyframes.is_empty() || drift.keyframes.iter().any(|key| key.time == self.time)
        })
    }

    pub(super) fn boxes_changed(&mut self) {
        self.rebuild_boxes = true;
        self.mark_grid_dirty();
        self.save_error = None;
    }

    fn change_geometry(&mut self, grid: GridStateV2) {
        if self.grid != grid {
            self.grid = grid;
            self.detection = None;
            self.boxes_changed();
        }
    }

    pub(super) fn reset_grid(&mut self) {
        self.change_geometry(default_grid());
        self.sync_geometry();
        self.detection_error = None;
    }

    pub(super) fn set_shape(&mut self, shape: GridShapeV1) {
        self.change_geometry(GridStateV2 {
            shape: canonical_shape(shape),
            ..self.grid.clone()
        });
    }

    fn set_field(&mut self, index: usize, value: f64) {
        if !self.can_edit_grid() || !value.is_finite() {
            return;
        }
        if index < 2
            && self
                .current_drift()
                .is_some_and(|drift| !drift.keyframes.is_empty())
        {
            if self.translation_editable() {
                let mut delta = drift_at(self.current_drift(), self.time);
                delta[index] = value - [self.grid.tx, self.grid.ty][index];
                self.set_drift_keyframe(delta);
                self.sync_drift_delta();
            }
            return;
        }
        let mut grid = self.grid.clone();
        match index {
            0 => grid.tx = value,
            1 => grid.ty = value,
            2 => grid.rotation = normalized_rotation(value),
            3 => grid.spacing_a = value.max(1.0),
            4 => grid.spacing_b = value.max(1.0),
            5 => grid.pattern_width = value.max(1.0),
            6 => grid.pattern_height = value.max(1.0),
            _ => return,
        }
        self.change_geometry(grid);
    }

    fn select_tool(&mut self, tool: Tool) {
        self.geometry.edit = false;
        self.geometry.tool = tool;
        if tool == Tool::Magnifier {
            self.zoom_viewport(if self.viewport_zoom > 1.0 { 1.0 } else { 2.0 });
        }
    }

    pub(super) fn select_tool_key(&mut self, key: &str) -> bool {
        if let Some(&(tool, ..)) = TOOLS.iter().find(|(_, _, _, k)| key == *k) {
            self.select_tool(tool);
            return true;
        }
        false
    }

    fn clear_exclusions(&mut self) {
        if !self.excluded.is_empty() {
            self.excluded.clear();
            self.boxes_changed();
        }
    }

    pub(super) fn exclude(&mut self, edges_only: bool) {
        let Some(frame) = &self.frame else { return };
        let Some(layout) = self.layout(self.time) else {
            return;
        };
        let before = self.excluded.len();
        let area =
            self.grid.pattern_width.round().max(1.0) * self.grid.pattern_height.round().max(1.0);
        for b in layout.patterns {
            let edge =
                b.x == 0 || b.y == 0 || b.x + b.w == frame.width || b.y + b.h == frame.height;
            if !edges_only || (edge && f64::from(b.w) * f64::from(b.h) < area * 0.8) {
                self.excluded.insert((b.i, b.j));
            }
        }
        if before != self.excluded.len() {
            self.boxes_changed();
        }
    }

    fn toggle(&mut self, coord: (i32, i32)) {
        if !self.excluded.remove(&coord) {
            self.excluded.insert(coord);
        }
    }

    fn stroke(&mut self, start: [f64; 2], end: [f64; 2], touched: &mut BTreeSet<(i32, i32)>) {
        let Some(layout) = self.layout(self.time) else {
            return;
        };
        let step = (self.grid.pattern_width.min(self.grid.pattern_height) / 4.0).max(4.0);
        let dx = end[0] - start[0];
        let dy = end[1] - start[1];
        let count = (dx.hypot(dy) / step).ceil().clamp(1.0, 16384.0) as usize;
        let before = touched.len();
        for n in 0..=count {
            let t = n as f64 / count as f64;
            let (x, y) = (start[0] + dx * t, start[1] + dy * t);
            if let Some(b) = layout.patterns.iter().rev().find(|b| {
                x >= f64::from(b.x)
                    && x <= f64::from(b.x + b.w)
                    && y >= f64::from(b.y)
                    && y <= f64::from(b.y + b.h)
            }) {
                let coord = (b.i, b.j);
                if touched.insert(coord) {
                    self.toggle(coord);
                }
            }
        }
        if before != touched.len() {
            self.boxes_changed();
        }
    }

    pub(super) fn drag_grid(&mut self, drag: &Drag) {
        if self.geometry.tool == Tool::Magnifier && !self.geometry.edit {
            self.pan_viewport(drag);
            return;
        }
        if !self.can_edit_grid() || !self.grid.enabled || drag.w <= 0.0 || drag.h <= 0.0 {
            self.geometry.gesture = None;
            return;
        }
        let Some(frame) = &self.frame else { return };
        let (width, height) = (f64::from(frame.width), f64::from(frame.height));
        let point = [
            f64::from(drag.x / drag.w) * width,
            f64::from(drag.y / drag.h) * height,
        ];
        if drag.phase == Phase::Down {
            self.geometry.gesture = Some(Gesture {
                start: self.grid.clone(),
                drift: self.drift.draft.clone(),
                previous: point,
                touched: BTreeSet::new(),
                dirty: self.dirty,
                rebuild: self.rebuild_boxes,
            });
        }
        let Some(mut gesture) = self.geometry.gesture.take() else {
            return;
        };
        if drag.cancelled() {
            self.grid = gesture.start;
            self.drift.draft = gesture.drift;
            self.sync_drift_fields();
            for coord in gesture.touched {
                self.toggle(coord);
            }
            self.dirty = gesture.dirty;
            self.rebuild_boxes = gesture.rebuild;
            return;
        }
        if self.geometry.edit {
            self.stroke(gesture.previous, point, &mut gesture.touched);
            gesture.previous = point;
        } else if drag.phase != Phase::Down {
            let dx = f64::from(drag.dx / drag.w / self.viewport_zoom);
            let dy = f64::from(drag.dy / drag.h / self.viewport_zoom);
            let mut grid = gesture.start.clone();
            let factor = (1.0 + 2.5 * dx).max(0.01);
            match self.geometry.tool {
                Tool::Pan => {
                    let drift = gesture
                        .drift
                        .as_ref()
                        .or_else(|| self.saved_state.as_ref()?.drift.as_ref());
                    if let Some(pins) = drift.filter(|d| !d.keyframes.is_empty()) {
                        if pins.keyframes.iter().any(|key| key.time == self.time) {
                            let [x, y] = drift_at(Some(pins), self.time);
                            self.set_drift_keyframe([x + dx * width, y + dy * height]);
                            self.sync_drift_fields();
                        }
                    } else {
                        grid.tx += dx * width;
                        grid.ty += dy * height;
                    }
                }
                Tool::Rotate => {
                    grid.rotation = normalized_rotation(grid.rotation.to_degrees() + dx * 220.0)
                }
                Tool::Spacing if !self.geometry.lock_spacing => {
                    grid.spacing_a = (grid.spacing_a * factor).max(1.0);
                    grid.spacing_b = (grid.spacing_b * factor).max(1.0);
                }
                Tool::Pattern if !self.geometry.lock_pattern => {
                    grid.pattern_width = (grid.pattern_width * factor).max(1.0);
                    grid.pattern_height = (grid.pattern_height * factor).max(1.0);
                }
                _ => {}
            }
            self.change_geometry(grid);
            self.sync_geometry();
        }
        if drag.phase != Phase::Up {
            self.geometry.gesture = Some(gesture);
        }
    }
}

pub(super) fn fields(s: &AlignState, p: Paint) -> El {
    let field = |index: usize| {
        let (key, label) = FIELDS[index];
        col()
            .grow(1.0)
            .min_w(0.0)
            .gap(4.0)
            .child(ui::dim(p, label))
            .child(
                text_input(&s.geometry.fields[index], ui::BODY)
                    .key(key)
                    .label(label)
                    .single_line()
                    .w_full()
                    .min_w(0.0)
                    .h(32.0)
                    .px(8.0)
                    .fill(p.t.card)
                    .color(p.t.text)
                    .border(1.0, p.t.card_border)
                    .disabled(!s.can_edit_grid() || (index < 2 && !s.translation_editable()))
                    .on_edit(move |s: &mut crate::Desktop| &mut s.align.geometry.fields[index])
                    .on_input_change(move |s: &mut crate::Desktop, _| {
                        if let Ok(value) = s.align.geometry.fields[index].text.trim().parse() {
                            s.align.set_field(index, value);
                        }
                    })
                    .on_submit(|s: &mut crate::Desktop, _| s.align.sync_geometry())
                    .on_focus_change(|s: &mut crate::Desktop, focused, _| {
                        if !focused {
                            s.align.sync_geometry();
                        }
                    }),
            )
    };
    let pair = |i| row().w_full().gap(8.0).child(field(i)).child(field(i + 1));
    ui::rail_section(p, "align-geometry", "Geometry")
        .child(pair(0))
        .child(field(2))
        .child(
            axis_track(
                p,
                "align-rotation-track",
                ((s.grid.rotation.to_degrees() + 180.0) * 10.0).round() as usize,
                3601,
                "Rotation",
                s.can_edit_grid(),
                |s, value, _| {
                    s.align.set_field(2, f64::from(value) / 10.0 - 180.0);
                    s.align.sync_geometry();
                },
            )
            .w_full(),
        )
        .child(pair(3))
        .child(pair(5))
}

pub(super) fn tools(s: &AlignState, p: Paint) -> El {
    let mut section = ui::rail_section(p, "align-tools", "Tool");
    for (tool, key, label, hint) in TOOLS {
        let selected = !s.geometry.edit && s.geometry.tool == tool;
        let mut line = row().w_full().items_center().gap(8.0).child(ui::press_if(
            s.can_edit_grid(),
            ui::chip(p, key, label, selected)
                .grow(1.0)
                .shortcut_hint(hint),
            move |s, _| s.align.select_tool(tool),
        ));
        let lock = match tool {
            Tool::Spacing => Some(("align-lock-spacing", s.geometry.lock_spacing)),
            Tool::Pattern => Some(("align-lock-pattern", s.geometry.lock_pattern)),
            _ => None,
        };
        if let Some((id, locked)) = lock {
            line = line.child(ui::press_if(
                s.can_edit_grid(),
                ui::checkbox(p, id, "Lock", locked).label(format!("Lock {label}")),
                move |s, _| {
                    if tool == Tool::Spacing {
                        s.align.geometry.lock_spacing = !locked;
                    } else {
                        s.align.geometry.lock_pattern = !locked;
                    }
                },
            ));
        }
        section = section.child(line);
    }
    section
}

pub(super) fn selection(s: &AlignState, p: Paint) -> El {
    let enabled = s.can_edit_grid() && s.grid.enabled;
    let edit = s.geometry.edit;
    let visible = enabled
        && s.layout(s.time)
            .is_some_and(|layout| !layout.patterns.is_empty());
    let loading = s.variation.token.is_some();
    ui::rail_section(p, "align-selection", "Selection")
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(ui::press_if(
                    enabled,
                    ui::checkbox(p, "align-edit", "Edit", edit).grow(1.0),
                    move |s, _| s.align.geometry.edit = !edit,
                ))
                .child(ui::press_if(
                    enabled && !s.excluded.is_empty(),
                    ui::button(p, "align-clear-excluded", "Reset", true, false).grow(1.0),
                    |s, _| s.align.clear_exclusions(),
                )),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(ui::press_if(
                    visible,
                    ui::button(p, "align-exclude-all", "Exclude all", true, false)
                        .px(3.0)
                        .grow(1.0),
                    |s, _| s.align.exclude(false),
                ))
                .child(ui::press_if(
                    visible,
                    ui::button(p, "align-edge-exclude", "Edge exclude", true, false)
                        .px(3.0)
                        .grow(1.0),
                    |s, _| s.align.exclude(true),
                )),
        )
        .child(ui::press_if(
            visible && !loading,
            ui::button(
                p,
                "align-variation-exclude",
                if loading {
                    "Computing…"
                } else {
                    "Log-std exclude"
                },
                true,
                false,
            )
            .w_full(),
            |s, _| s.preview_variation(),
        ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use lisca_native::{DriftKeyframeV2, FrameV1};

    #[test]
    fn offset_fields_follow_drift_and_only_change_pinned_frames() {
        let mut state = AlignState::default();
        state.accept_frame(0, FrameV1::new(8, 8, vec![0; 64], Default::default()));
        state.grid.tx = 20.0;
        state.drift.draft = Some(AlignDriftV2 {
            reference_time: 0,
            interpolation: "linear".into(),
            keyframes: vec![DriftKeyframeV2 {
                time: 4,
                dx: 8.0,
                dy: 2.0,
            }],
        });
        state.time = 2;
        state.sync_drift_fields();
        assert_eq!(state.geometry.fields[0].text, "24");
        assert!(!state.translation_editable());
        state.set_field(0, 14.0);
        assert!(!state.dirty);
        state.time = 4;
        state.sync_drift_fields();
        assert_eq!(state.geometry.fields[0].text, "28");
        state.set_field(0, 30.0);
        assert_eq!(state.grid.tx, 20.0);
        assert_eq!(drift_at(state.current_drift(), 4), [10.0, 2.0]);
        assert!(state.dirty);
    }
}
