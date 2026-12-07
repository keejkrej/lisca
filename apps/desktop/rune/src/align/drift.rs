use lisca::domain::AlignGridPatternBox;
use lisca_native::{AlignDriftV2, DetectGridResultV2, DriftKeyframeV2};
use rune::{col, row, text_input, El, TextEdit};

use super::{overlay::drift_at, AlignState};
use crate::ui::{self, Paint};

pub(super) struct Editor {
    pub(super) draft: Option<AlignDriftV2>,
    // Translation from the detection (or saved grid) to the current base grid.
    pub(super) grid_offset: [f64; 2],
    fields: [TextEdit; 2],
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            draft: None,
            grid_offset: [0.0; 2],
            fields: [TextEdit::new("0"), TextEdit::new("0")],
        }
    }
}

fn linear_drift(reference_time: u32) -> AlignDriftV2 {
    AlignDriftV2 {
        reference_time,
        interpolation: "linear".into(),
        keyframes: Vec::new(),
    }
}

impl AlignState {
    pub(super) fn current_drift(&self) -> Option<&AlignDriftV2> {
        self.drift
            .draft
            .as_ref()
            .or_else(|| self.saved_state.as_ref()?.drift.as_ref())
    }

    pub(crate) fn sync_drift_fields(&mut self) {
        let delta = drift_at(self.current_drift(), self.time);
        for (field, value) in self.drift.fields.iter_mut().zip(delta) {
            let text = value.to_string();
            if field.text != text {
                field.replace_text(text);
            }
        }
    }

    fn can_edit_drift(&self) -> bool {
        !self.busy()
            && self.detection_token == 0
            && self.frame.is_some()
            && !self.frame_loading
            && (self.detection.is_some() || self.saved_state.is_some())
    }

    fn update_drift(&mut self, drift: AlignDriftV2) {
        self.drift.draft = Some(drift);
        self.mark_grid_dirty();
    }

    fn set_drift_reference(&mut self) {
        let time = self.time;
        if self
            .current_drift()
            .is_some_and(|drift| drift.reference_time == time)
        {
            return;
        }
        let [dx, dy] = drift_at(self.current_drift(), time);
        let mut drift = self
            .current_drift()
            .cloned()
            .unwrap_or_else(|| linear_drift(time));
        if drift.reference_time != time
            && !drift
                .keyframes
                .iter()
                .any(|key| key.time == drift.reference_time)
        {
            // Preserve the old implicit anchor so the trajectory stays the same.
            drift.keyframes.push(DriftKeyframeV2 {
                time: drift.reference_time,
                dx: 0.0,
                dy: 0.0,
            });
        }
        for key in &mut drift.keyframes {
            key.dx -= dx;
            key.dy -= dy;
        }
        drift.keyframes.retain(|key| key.time != time);
        drift.reference_time = time;
        self.drift.grid_offset[0] += dx;
        self.drift.grid_offset[1] += dy;
        self.update_drift(drift);
        self.sync_drift_fields();
    }

    fn set_drift_keyframe(&mut self, [dx, dy]: [f64; 2]) {
        let mut drift = self
            .current_drift()
            .cloned()
            .unwrap_or_else(|| linear_drift(self.time));
        let keyframe = DriftKeyframeV2 {
            time: self.time,
            dx,
            dy,
        };
        if drift.keyframes.contains(&keyframe) {
            return;
        }
        drift.keyframes.retain(|key| key.time != self.time);
        drift.keyframes.push(keyframe);
        self.update_drift(drift);
    }

    fn clear_drift_keyframes(&mut self, all: bool) {
        if let Some(mut drift) = self.current_drift().cloned() {
            drift.keyframes.retain(|key| !all && key.time != self.time);
            self.update_drift(drift);
            self.sync_drift_fields();
        }
    }

    fn update_drift_axis(&mut self, axis: usize) {
        let Some(value) = self.drift.fields[axis]
            .text
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
        else {
            return;
        };
        let mut delta = drift_at(self.current_drift(), self.time);
        if delta[axis] != value {
            delta[axis] = value;
            self.set_drift_keyframe(delta);
        }
    }

    pub(crate) fn bbox_shift(&self) -> [f64; 2] {
        let reference_offset = |drift: Option<&AlignDriftV2>| {
            drift.map_or([0.0; 2], |drift| {
                drift_at(Some(drift), drift.reference_time)
            })
        };
        let [dx, dy] = reference_offset(self.current_drift());
        let [old_dx, old_dy] = if self.detection.is_some() {
            [0.0; 2]
        } else {
            reference_offset(
                self.saved_state
                    .as_ref()
                    .and_then(|saved| saved.drift.as_ref()),
            )
        };
        [
            self.drift.grid_offset[0] + dx - old_dx,
            self.drift.grid_offset[1] + dy - old_dy,
        ]
    }

    pub(super) fn detected_csv(&self, detection: &DetectGridResultV2) -> String {
        let shift = self.bbox_shift();
        let Some(frame) = self.frame.as_ref().filter(|_| shift != [0.0; 2]) else {
            return detection.csv_excluding(&self.excluded);
        };
        let patterns: Vec<_> = detection
            .patterns
            .iter()
            .filter_map(|pattern| {
                if self.excluded.contains(&(pattern.i, pattern.j)) {
                    return None;
                }
                let [x, y, w, h] = translate_box(
                    [pattern.x, pattern.y, pattern.w, pattern.h],
                    shift,
                    (frame.width, frame.height),
                )?;
                Some(AlignGridPatternBox {
                    i: pattern.i,
                    j: pattern.j,
                    x,
                    y,
                    w,
                    h,
                })
            })
            .collect();
        lisca::aligner::pattern_csv(&patterns)
    }
}

pub(crate) fn translate_box(
    [x, y, w, h]: [u32; 4],
    [dx, dy]: [f64; 2],
    (width, height): (u32, u32),
) -> Option<[u32; 4]> {
    let axis = |start, size, limit, offset: f64| {
        let start = f64::from(start) + (offset + 0.5).floor();
        let end = (start + f64::from(size)).clamp(0.0, f64::from(limit)) as u32;
        let start = start.clamp(0.0, f64::from(limit)) as u32;
        (end > start).then(|| (start, end - start))
    };
    let (x, w) = axis(x, w, width, dx)?;
    let (y, h) = axis(y, h, height, dy)?;
    Some([x, y, w, h])
}

pub(super) fn view(s: &AlignState, p: Paint) -> El {
    let drift = s.current_drift();
    let enabled = s.can_edit_drift();
    let keyframes = drift.map_or([].as_slice(), |drift| drift.keyframes.as_slice());
    let delta = drift_at(drift, s.time);
    let mut section = ui::rail_section(p, "align-drift", "Drift")
        .child(ui::dim(
            p,
            "Set a reference, then set keyframes on shifted frames. Pixel offsets interpolate between keyframes.",
        ))
        .child(ui::dim(
            p,
            drift.map_or_else(
                || "Reference unset".to_string(),
                |drift| {
                    format!(
                        "Reference time {} · {} keyframe(s)",
                        drift.reference_time,
                        keyframes.len()
                    )
                },
            ),
        ))
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(offset_field(s, p, 0, "drift-dx", "dx"))
                .child(offset_field(s, p, 1, "drift-dy", "dy")),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(ui::press_if(
                    enabled && drift.is_none_or(|drift| drift.reference_time != s.time),
                    ui::button(p, "align-drift-reference", "Set reference", true, false).px(4.0).grow(1.0),
                    |s, _| s.align.set_drift_reference(),
                ))
                .child(ui::press_if(
                    enabled && !keyframes.is_empty(),
                    ui::button(p, "align-drift-clear", "Clear drift", true, false).px(4.0).grow(1.0),
                    |s, _| s.align.clear_drift_keyframes(true),
                )),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(ui::press_if(
                    enabled,
                    ui::button(p, "align-drift-keyframe", "Set keyframe", true, false).px(4.0).grow(1.0),
                    move |s, _| s.align.set_drift_keyframe(delta),
                ))
                .child(ui::press_if(
                    enabled && keyframes.iter().any(|key| key.time == s.time),
                    ui::button(
                        p,
                        "align-drift-clear-keyframe",
                        "Clear keyframe",
                        true,
                        false,
                    )
                    .px(4.0).grow(1.0),
                    |s, _| s.align.clear_drift_keyframes(false),
                )),
        );
    if s.axes
        .as_ref()
        .is_some_and(|axes| keyframes.iter().any(|key| !axes.times.contains(&key.time)))
    {
        section = section.child(ui::dim(p, "A keyframe time is missing from this scan."));
    }
    if s.frame.as_ref().is_some_and(|frame| {
        keyframes.iter().any(|key| {
            key.dx.abs() > f64::from(frame.width) || key.dy.abs() > f64::from(frame.height)
        })
    }) {
        section = section.child(ui::dim(p, "A correction is larger than the frame."));
    }
    section
}

fn offset_field(
    s: &AlignState,
    p: Paint,
    axis: usize,
    key: &'static str,
    label: &'static str,
) -> El {
    col()
        .grow(1.0)
        .min_w(0.0)
        .gap(4.0)
        .child(ui::dim(p, label))
        .child(
            text_input(&s.drift.fields[axis], ui::BODY)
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
                .disabled(!s.can_edit_drift())
                .on_edit(move |s: &mut crate::Desktop| &mut s.align.drift.fields[axis])
                .on_input_change(move |s: &mut crate::Desktop, _| s.align.update_drift_axis(axis))
                .on_submit(|s: &mut crate::Desktop, _| s.align.sync_drift_fields())
                .on_focus_change(|s: &mut crate::Desktop, focused, _| {
                    if !focused {
                        s.align.sync_drift_fields();
                    }
                }),
        )
}
