//! Small shared controls built from Rune primitives.
//!
//! These are presentation helpers only: every handler calls a `Desktop` method
//! or a pure state transition. There is no second controller here.

use rune::tok::space;
use rune::{col, el, oklch, row, text, Align, Color, El, ScrollSpec, TextStyle, Transition, Tx};

use crate::{Desktop, Route};

mod icons;
mod navigation;
mod palette;

pub(crate) use navigation::{axis_track, AxisControl};

pub use palette::Paint;

pub const RAIL_WIDTH: f32 = 256.0;
pub const RAIL_CONTENT: f32 = 200.0;
pub const TOP_BAR_HEIGHT: f32 = 56.0;
pub const SHELL_GUTTER: f32 = 16.0;

pub const CONTROL: TextStyle = TextStyle::new(12.0, 500.0).lh(16.0);
pub const BODY: TextStyle = TextStyle::new(13.0, 400.0).lh(18.0);
pub const SECTION: TextStyle = TextStyle::new(14.0, 600.0).lh(20.0);
pub const CAPTION: TextStyle = TextStyle::new(11.0, 500.0).lh(16.0).tracking(1.32);

/// The main sheet and optional instrument/action rail for one stage.
pub struct Stage {
    pub main: El,
    pub right: Option<El>,
}

impl Stage {
    pub fn document(main: El) -> Self {
        Self { main, right: None }
    }

    pub fn instrument(main: El, right: El) -> Self {
        Self {
            main,
            right: Some(right),
        }
    }
}

/// Keep the instrument rail mounted while the center explains a missing prerequisite.
pub fn stage_message(
    p: Paint,
    page: &'static str,
    title: &str,
    detail: &str,
    destination: Option<Route>,
) -> El {
    let mut message = col()
        .w_full()
        .max_w(480.0)
        .center()
        .gap(12.0)
        .child(heading(p, title));
    if !detail.is_empty() {
        message = message.child(body(p, detail).align(Align::Center));
    }
    if let Some(route) = destination {
        let label = format!("Go to {}", route.title());
        message = message.child(
            button(
                p,
                format!("stage-go-{}", route.title().to_ascii_lowercase()),
                &label,
                true,
                true,
            )
            .label(label)
            .on_press(move |s: &mut Desktop| s.select_workflow_step(route)),
        );
    }
    col()
        .key(page)
        .w_full()
        .h_full()
        .padding(24.0)
        .center()
        .child(message)
}

/// A quiet or primary action. The caller attaches the handler so a disabled
/// control can be built without one.
pub fn button(
    p: Paint,
    key: impl Into<String>,
    label: impl Into<String>,
    enabled: bool,
    primary: bool,
) -> El {
    let key = key.into();
    let active = enabled && primary;
    let color = if active {
        p.primary_action_foreground
    } else if !enabled {
        p.t.text_secondary
    } else {
        p.t.text
    };
    let fill = if active { p.primary_action } else { p.t.card };
    text(label)
        .key(key.clone())
        .h(28.0)
        .font(CONTROL)
        .align(Align::Center)
        .align_y(Align::Center)
        .color(color)
        .px(10.0)
        .truncate()
        .fill(fill)
        .hover_fill(if active {
            p.primary_action_hover
        } else {
            p.t.control_track
        })
        .press_fill(if active {
            p.primary_action
        } else {
            p.t.selected_surface
        })
        .border(
            1.0,
            if active {
                p.primary_action
            } else {
                p.t.card_border
            },
        )
        .role("button")
        .label(key)
        .disabled(!enabled)
}

/// A compact segmented choice button.
pub fn chip(p: Paint, key: impl Into<String>, label: impl Into<String>, selected: bool) -> El {
    button(p, key, label, true, false)
        .font(TextStyle {
            weight: if selected { 600.0 } else { CONTROL.weight },
            ..CONTROL
        })
        .fill(if selected {
            p.t.selected_surface
        } else {
            p.t.card
        })
        .hover_fill(if selected {
            p.t.selected_surface
        } else {
            p.t.control_track
        })
        .role("toggle")
        .focusable(true)
        .press_on_return()
        .checked(selected)
}

/// The instrument's square check indicator. The enclosing control owns input
/// and accessibility state; the indicator only draws its border and tick.
pub fn checkbox_indicator(p: Paint, key: impl Into<String>, checked: bool) -> El {
    let key = key.into();
    let mut mark = el()
        .key(key.clone())
        .size(14.0, 14.0)
        .center()
        .border(1.0, if checked { p.primary_action } else { p.t.text })
        .inert();
    if checked {
        mark = mark.fill(p.primary_action).child(
            rune::icon(&icons::CHECK, 10.0)
                .key(format!("{key}-check"))
                .color(p.primary_action_foreground),
        );
    }
    mark
}

pub fn checkbox(p: Paint, key: impl Into<String>, label: impl Into<String>, checked: bool) -> El {
    let key = key.into();
    let label = label.into();
    let indicator = checkbox_indicator(p, format!("{key}-indicator"), checked);
    row()
        .key(key)
        .h(28.0)
        .px(10.0)
        .gap(8.0)
        .items_center()
        .justify_center()
        .fill(if checked {
            p.t.selected_surface
        } else {
            p.t.bg
        })
        .border(1.0, p.t.card_border)
        .hover_fill(if checked {
            p.t.selected_surface
        } else {
            p.t.control_track
        })
        .press_fill(p.t.selected_surface)
        .role("checkbox")
        .label(label.clone())
        .focusable(true)
        .checked(checked)
        .child(indicator)
        .child(text(label).font(CONTROL).color(p.t.text))
}

pub fn card(p: Paint, key: &'static str) -> El {
    col()
        .key(key)
        .w_full()
        .gap(space::S2)
        .padding(SHELL_GUTTER)
        .fill(p.t.layer)
}

pub fn section_title(p: Paint, label: impl Into<String>) -> El {
    text(label).font(SECTION).color(p.t.text)
}

pub fn heading(p: Paint, label: impl Into<String>) -> El {
    text(label)
        .font(TextStyle::new(18.0, 600.0).lh(24.0))
        .color(p.t.text)
}

pub fn body(p: Paint, label: impl Into<String>) -> El {
    text(label).font(BODY).color(p.t.text).wrap()
}

pub fn dim(p: Paint, label: impl Into<String>) -> El {
    text(label).font(CONTROL).color(p.t.text_secondary).wrap()
}

pub fn error(_p: Paint, key: &'static str, message: impl Into<String>) -> El {
    text(message)
        .key(key)
        .font(BODY)
        .color(oklch(0.62, 0.19, 24.0))
        .wrap()
}

pub fn status(p: Paint, key: &'static str, message: impl Into<String>) -> El {
    text(message)
        .key(key)
        .font(BODY)
        .color(p.t.text_secondary)
        .wrap()
}

pub fn field_row(p: Paint, label: impl Into<String>, value: impl Into<String>) -> El {
    row()
        .w_full()
        .gap(space::S2)
        .child(text(label).font(CONTROL).color(p.t.text_secondary).w(130.0))
        .child(text(value).font(BODY).color(p.t.text).grow(1.0).wrap())
}

pub fn progress_bar(p: Paint, key: &'static str, fraction: f32) -> El {
    let fraction = fraction.clamp(0.0, 1.0);
    row()
        .key(key)
        .w_full()
        .h(7.0)
        .fill(p.t.control_track)
        .child(el().w_frac(fraction).h_full().fill(p.accent))
}

pub(crate) fn command_hint(key: impl std::fmt::Display) -> String {
    let modifier = if cfg!(target_os = "macos") {
        "⌘"
    } else {
        "Ctrl+"
    };
    format!("{modifier}{key}")
}

/// Stage navigator: fixed list, vertically centered in the rail as one block.
pub fn navigation(p: Paint, current: Route, modifier_held: bool) -> El {
    const ROW_HEIGHT: f32 = 36.0;
    const GAP: f32 = 4.0;
    let mut items = col()
        .key("workflow-track")
        .w_full()
        .gap(GAP)
        .instant_changes()
        .transition(Transition::none());
    for (index, (route, number)) in Route::WORKFLOW
        .into_iter()
        .zip(["I", "II", "III", "IV", "V"])
        .enumerate()
    {
        let selected = route == current;
        let hint = command_hint(index + 1);
        let mut item = row()
            .key(route.key())
            .w_full()
            .h(ROW_HEIGHT)
            .items_center()
            .gap(0.0)
            .px(32.0)
            .hover_fill(if selected {
                Color::TRANSPARENT
            } else {
                p.t.control_track
            })
            .on_press(move |s: &mut Desktop| s.select_workflow_step(route))
            .role("button")
            .focusable(true)
            .press_on_return()
            .label(route.title())
            .shortcut_hint(hint.clone());
        if selected {
            item = item.current(rune::Current::Step).child(
                el().key("workflow-selection-window")
                    .absolute(0.0, 0.0)
                    .w_full()
                    .h_full()
                    .fill(p.t.selected_surface)
                    .inert(),
            );
        }
        item = item
            .child(text(number).font(CONTROL).color(p.t.text).w(40.0))
            .child(
                text(route.title())
                    .font(TextStyle::new(14.0, if selected { 600.0 } else { 500.0 }).lh(18.0))
                    .color(p.t.text),
            );
        if modifier_held {
            item = item.child(el().grow(1.0)).child(
                text(hint)
                    .key(format!("{}-shortcut", route.key()))
                    .font(TextStyle::new(10.0, 500.0))
                    .color(p.t.text)
                    .inert(),
            );
        }
        items = items.child(item);
    }
    col()
        .key("workflow-rail")
        .w(RAIL_WIDTH)
        .h_full()
        .min_h(0.0)
        .items_center()
        .justify_center()
        .role("navigation")
        .label("Primary")
        .child(el().w(RAIL_CONTENT).child(items))
}

pub fn rail_section(p: Paint, key: &'static str, title: &'static str) -> El {
    col()
        .key(key)
        .w_full()
        .gap(6.0)
        .child(section_title(p, title))
}

pub fn right_rail_content() -> El {
    col().w_full().gap(SHELL_GUTTER)
}

pub fn instrument_rail(content: El, top: f32) -> El {
    col()
        .key("instrument-rail")
        .w(RAIL_WIDTH)
        .h_full()
        .min_h(0.0)
        .items_center()
        .scroll(ScrollSpec::default())
        .child(
            col().w(RAIL_CONTENT).pt(top).pb(10.0).child(
                col()
                    .key("rail-content")
                    .w_full()
                    .child(content)
                    .on_layout_tx(|s: &mut Desktop, [_, _, _, height], tx| {
                        s.set_instrument_rail_height(height, tx)
                    }),
            ),
        )
}

pub fn top_icon(p: Paint, key: &'static str, glyph: &'static str, label: &'static str) -> El {
    let icon = if let Some(icon) = icons::select(glyph) {
        rune::icon(icon, 14.0).color(p.t.text)
    } else {
        text(glyph)
            .font(TextStyle::new(16.0, 500.0))
            .color(p.t.text)
    };
    el().key(key)
        .size(28.0, 28.0)
        .center()
        .fill(p.t.card)
        .border(1.0, p.t.card_border)
        .hover_fill(p.t.control_track)
        .role("button")
        .label(label)
        .child(icon.inert())
}

/// Wraps a handler only when the control is enabled.
pub fn press_if(enabled: bool, element: El, f: impl Fn(&mut Desktop, &mut Tx) + 'static) -> El {
    if enabled {
        element.on_press_tx(f)
    } else {
        // A control that cannot run must not look like it can: disable its
        // pointer/keyboard path and its paint.
        element.disabled(true).opacity(0.45)
    }
}
