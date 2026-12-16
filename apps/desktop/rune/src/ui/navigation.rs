//! Shared acquisition and ROI navigation. A slider moves through indices,
//! while each editor resolves the selected index against its current scan.
use crate::ui::{self, Paint};
use crate::Desktop;
use rune::{col, el, row, text, El};

pub(crate) struct AxisControl<'a> {
    pub keys: [&'static str; 4],
    pub title: &'static str,
    pub tags: &'a [u32],
    pub labels: &'a [String],
    pub value: u32,
    pub enabled: bool,
    pub expanded: bool,
}

impl AxisControl<'_> {
    fn label(&self, index: usize) -> String {
        let Some(tag) = self.tags.get(index) else {
            return "—".into();
        };
        let name = self
            .labels
            .get(index)
            .filter(|s| !s.trim().is_empty())
            .cloned()
            .unwrap_or_else(|| tag.to_string());
        if self.title == "ROI" {
            name
        } else {
            format!("{name} ({}/{})", index + 1, self.tags.len())
        }
    }

    pub(crate) fn view(
        self,
        p: Paint,
        toggle: impl Fn(&mut Desktop) + Copy + 'static,
        select: impl Fn(&mut Desktop, usize) + Copy + 'static,
    ) -> El {
        let [key, prev_key, next_key, track_key] = self.keys;
        let index = self
            .tags
            .iter()
            .position(|&tag| tag == self.value)
            .unwrap_or(0);
        let enabled = self.enabled && !self.tags.is_empty();
        let slider = !track_key.is_empty();
        let title = self.title;
        let mut description = row().w_full().justify_between().child(ui::body(p, title));
        let middle = if slider {
            description = description.child(
                text(self.label(index))
                    .key(key)
                    .font(ui::BODY)
                    .color(p.t.text_secondary),
            );
            axis_track(
                p,
                track_key,
                index,
                self.tags.len(),
                title,
                enabled && self.tags.len() > 1,
                move |state, value, _| select(state, value.round() as usize),
            )
            .grow(1.0)
        } else {
            ui::press_if(
                enabled,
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
                    .expanded(self.expanded)
                    .focusable(true)
                    .child(
                        text(self.label(index))
                            .font(ui::CONTROL)
                            .color(p.t.text)
                            .truncate(),
                    )
                    .child(text("⌄").font(ui::BODY).color(p.t.text).inert()),
                move |state, _| toggle(state),
            )
        };
        let step = |forward: bool| {
            let (key, icon, label, target) = if forward {
                (
                    next_key,
                    "›",
                    "Next",
                    (index + 1 < self.tags.len()).then_some(index + 1),
                )
            } else {
                (prev_key, "‹", "Previous", index.checked_sub(1))
            };
            ui::press_if(
                enabled && target.is_some(),
                ui::top_icon(p, key, icon, title)
                    .size(32.0, 32.0)
                    .label(format!("{label} {title}")),
                move |state, _| {
                    if let Some(target) = target {
                        select(state, target);
                    }
                },
            )
        };
        let controls = row()
            .w_full()
            .gap(8.0)
            .items_center()
            .child(step(false))
            .child(middle)
            .child(step(true));
        let mut field = col().w_full().gap(8.0).child(description).child(controls);
        if !slider && enabled && self.expanded {
            let mut options = col()
                .key(format!("{key}-options"))
                .w_full()
                .max_h(180.0)
                .padding(2.0)
                .border(1.0, p.t.card_border)
                .fill(p.t.card)
                .scroll(rune::ScrollSpec::default());
            for (i, &tag) in self.tags.iter().enumerate() {
                let name = self
                    .labels
                    .get(i)
                    .filter(|s| !s.trim().is_empty())
                    .cloned()
                    .unwrap_or_else(|| tag.to_string());
                options = options.child(
                    ui::chip(p, format!("{key}-option-{tag}"), name, tag == self.value)
                        .w_full()
                        .on_press(move |state: &mut Desktop| select(state, i)),
                );
            }
            field = field.child(options);
        }
        field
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
