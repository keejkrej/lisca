//! Log-std previews belong to the frame and geometry they were requested for.
//! Only Apply merges the selected boxes and clipped edges into the draft.

use lisca::aligner::PatternScore;
use rune::{el, row, Align, El};

use super::{axis_track, AlignState};
use crate::ui::{self, Paint};

#[derive(Default)]
pub(crate) struct Variation {
    pub token: Option<u64>,
    pub preview: Option<Preview>,
    threshold: f64,
}

pub(crate) struct Preview {
    scores: Vec<PatternScore>,
    bins: Vec<(f64, usize)>,
    max: f64,
}

impl Preview {
    fn new(scores: Vec<PatternScore>) -> Self {
        let min = scores.iter().map(|s| s.score).fold(f64::INFINITY, f64::min);
        let max = scores.iter().map(|s| s.score).fold(0.0, f64::max);
        let max = if max <= min { min + 1.0 } else { max };

        // Same rounded tick intervals as the web histogram with a target of 40 bins.
        let step = (max - min) / 40.0;
        let scale = 10_f64.powf(step.log10().floor());
        let error = step / scale;
        let width = scale
            * if error >= 50_f64.sqrt() {
                10.0
            } else if error >= 10_f64.sqrt() {
                5.0
            } else if error >= 2_f64.sqrt() {
                2.0
            } else {
                1.0
            };
        let mut bins = Vec::new();
        let mut tick = (min / width).floor() + 1.0;
        while tick * width < max && bins.len() < 80 {
            bins.push((tick * width, 0));
            tick += 1.0;
        }
        bins.push((max, 0));
        for score in &scores {
            let index = bins
                .partition_point(|(end, _)| *end <= score.score)
                .min(bins.len() - 1);
            bins[index].1 += 1;
        }
        Self { scores, bins, max }
    }
}

impl Variation {
    pub fn dismiss(&mut self) {
        self.token = None;
        self.preview = None;
    }

    pub fn accept(&mut self, token: u64, scores: Vec<PatternScore>) -> bool {
        if self.token != Some(token) {
            return false;
        }
        self.token = None;
        if !scores.is_empty() {
            let preview = Preview::new(scores);
            self.threshold = self.threshold.clamp(0.0, preview.max);
            self.preview = Some(preview);
        }
        true
    }

    pub(crate) fn dialog(&self, p: Paint) -> Option<El> {
        let preview = self.preview.as_ref()?;
        let maximum = preview
            .bins
            .iter()
            .map(|(_, n)| *n)
            .max()
            .unwrap_or(1)
            .max(1) as f32;
        let mut histogram = row()
            .w_full()
            .h(112.0)
            .gap(2.0)
            .align(Align::End)
            .label("Log-std mask histogram");
        for &(end, count) in &preview.bins {
            let height = (count as f32 / maximum).max(0.04) * 112.0;
            histogram = histogram.child(el().grow(1.0).min_w(0.0).h(height).fill(
                if end <= self.threshold {
                    p.accent
                } else {
                    p.t.text_secondary.alpha(0.28)
                },
            ));
        }
        let step = (preview.max / 500.0).max(0.001);
        let max = preview.max;
        let count = preview
            .scores
            .iter()
            .filter(|s| s.score <= self.threshold)
            .count();
        let dialog = ui::card(p, "align-variation-dialog")
            .w_frac(0.94)
            .max_w(520.0)
            .padding(20.0)
            .gap(12.0)
            .border(1.0, p.t.card_border)
            .role("dialog")
            .label("Log-std exclude")
            .modal(false, |s: &mut crate::Desktop| s.align.variation.dismiss())
            .child(ui::heading(p, "Log-std exclude"))
            .child(histogram)
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .child(ui::body(p, "Threshold"))
                    .child(ui::dim(p, format!("{:.3}", self.threshold))),
            )
            .child(
                axis_track(
                    p,
                    "align-variation-threshold",
                    (self.threshold / step).round() as usize,
                    (max / step).ceil() as usize + 1,
                    "Log-std threshold",
                    true,
                    move |s, value, _| {
                        s.align.variation.threshold = (f64::from(value.round()) * step).min(max)
                    },
                )
                .w_full(),
            )
            .child(ui::dim(
                p,
                format!("Exclude {count} of {} patterns", preview.scores.len()),
            ))
            .child(
                row()
                    .w_full()
                    .justify_end()
                    .gap(8.0)
                    .child(
                        ui::button(p, "align-variation-cancel", "Cancel", true, false)
                            .on_press(|s: &mut crate::Desktop| s.align.variation.dismiss()),
                    )
                    .child(
                        ui::button(p, "align-variation-apply", "Apply", true, true)
                            .on_press(|s: &mut crate::Desktop| s.align.apply_variation()),
                    ),
            );
        Some(dialog)
    }
}

impl AlignState {
    pub(crate) fn variation_input(
        &self,
    ) -> Option<(
        lisca_native::FrameV1,
        Vec<lisca::domain::AlignGridPatternBox>,
    )> {
        if !self.can_edit_grid() || !self.grid.enabled || self.variation.token.is_some() {
            return None;
        }
        let patterns = self.layout(self.time)?.patterns;
        if patterns.is_empty() {
            return None;
        }
        Some((self.frame.clone()?, patterns))
    }

    fn apply_variation(&mut self) {
        let Some(preview) = self.variation.preview.take() else {
            return;
        };
        let previous = self.excluded.len();
        self.excluded.extend(
            preview
                .scores
                .into_iter()
                .filter(|s| s.score <= self.variation.threshold)
                .map(|s| (s.i, s.j)),
        );
        if self.excluded.len() != previous {
            self.boxes_changed();
        }
        self.exclude(true);
    }
}
