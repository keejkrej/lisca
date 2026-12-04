//! Small shared controls built from Rune primitives.
//!
//! These are presentation helpers only: every handler calls a `Desktop` method
//! or a pure state transition. There is no second controller here.

use rune::tok::{self, radius, space, type_};
use rune::{col, el, oklch, row, text, Color, Cx, El, Tx};

use crate::{Desktop, Route};

/// The resolved paint tokens for one frame.
#[derive(Clone, Copy)]
pub struct Paint {
    pub t: tok::Theme,
    pub accent: Color,
    pub dark: bool,
}

impl Paint {
    pub fn for_cx(cx: &Cx<Desktop>) -> Self {
        let dark = cx.system_dark();
        Self {
            t: tok::theme(dark),
            accent: tok::accent(0, dark),
            dark,
        }
    }
}

/// A quiet or accented button. The caller attaches the handler so a disabled
/// control can be built without one.
pub fn button(
    p: Paint,
    key: impl Into<String>,
    label: impl Into<String>,
    enabled: bool,
    accent: bool,
) -> El {
    let key = key.into();
    let color = if !enabled {
        p.t.text_secondary.alpha(0.55)
    } else if accent {
        p.accent
    } else {
        p.t.text
    };
    let fill = if accent && enabled {
        p.accent.alpha(if p.dark { 0.16 } else { 0.1 })
    } else {
        p.t.control_track
    };
    text(label)
        .key(key.clone())
        .font(type_::LABEL)
        .color(color)
        .px(space::S2)
        .py(space::S1)
        .radius(radius::SM)
        .fill(fill)
        .border(1.0, p.t.card_border)
        .role("button")
        .label(key)
        .disabled(!enabled)
}

/// A compact segmented choice button.
pub fn chip(p: Paint, key: impl Into<String>, label: impl Into<String>, selected: bool) -> El {
    let key = key.into();
    text(label)
        .key(key.clone())
        .font(type_::LABEL)
        .color(if selected {
            p.t.text
        } else {
            p.t.text_secondary
        })
        .px(space::S2)
        .py(space::S1)
        .radius(radius::SM)
        .fill(if selected {
            p.accent.alpha(0.22)
        } else {
            p.t.control_track
        })
        .border(
            1.0,
            if selected {
                p.accent.alpha(0.5)
            } else {
                p.t.card_border
            },
        )
        .role("button")
        .label(key)
}

pub fn card(p: Paint, key: &'static str) -> El {
    col()
        .key(key)
        .w_full()
        .gap(space::S2)
        .padding(space::S3)
        .radius(radius::LG)
        .fill(p.t.card)
        .border(1.0, p.t.card_border)
}

pub fn section_title(p: Paint, label: impl Into<String>) -> El {
    text(label).font(type_::SECTION).color(p.t.text_secondary)
}

pub fn heading(p: Paint, label: impl Into<String>) -> El {
    text(label).font(type_::TITLE).color(p.t.text)
}

pub fn body(p: Paint, label: impl Into<String>) -> El {
    text(label).font(type_::BODY).color(p.t.text).wrap()
}

pub fn dim(p: Paint, label: impl Into<String>) -> El {
    text(label)
        .font(type_::LABEL)
        .color(p.t.text_secondary)
        .wrap()
}

pub fn error(_p: Paint, key: &'static str, message: impl Into<String>) -> El {
    text(message)
        .key(key)
        .font(type_::BODY)
        .color(oklch(0.62, 0.19, 24.0))
        .wrap()
}

pub fn status(p: Paint, key: &'static str, message: impl Into<String>) -> El {
    text(message)
        .key(key)
        .font(type_::BODY)
        .color(p.t.text_secondary)
        .wrap()
}

pub fn field_row(p: Paint, label: impl Into<String>, value: impl Into<String>) -> El {
    row()
        .w_full()
        .gap(space::S2)
        .child(
            text(label)
                .font(type_::LABEL)
                .color(p.t.text_secondary)
                .w(130.0),
        )
        .child(
            text(value)
                .font(type_::BODY)
                .color(p.t.text)
                .grow(1.0)
                .wrap(),
        )
}

pub fn progress_bar(p: Paint, key: &'static str, fraction: f32) -> El {
    let fraction = fraction.clamp(0.0, 1.0);
    row()
        .key(key)
        .w_full()
        .h(7.0)
        .radius(4.0)
        .fill(p.t.control_track)
        .child(el().w_frac(fraction).h_full().radius(4.0).fill(p.accent))
}

/// The persistent left navigation rail, with per-stage readiness derived from
/// the workspace summary rather than duplicated route state.
pub fn navigation(p: Paint, current: Route, stage: Option<&str>, workspace: bool) -> El {
    let mut items = col().w(205.0).gap(2.0).padding(space::S2);
    for route in Route::ALL {
        let selected = route == current;
        let hint = route.readiness(workspace, stage);
        let item = row()
            .key(route.key())
            .w_full()
            .gap(space::S2)
            .px(space::S2)
            .py(space::S1)
            .radius(radius::SM)
            .fill(if selected {
                p.accent.alpha(0.16)
            } else {
                Color::TRANSPARENT
            })
            .on_press(move |s: &mut Desktop| s.select_route(route))
            .role("button")
            .label(route.title())
            .child(
                text(route.title())
                    .font(type_::LABEL)
                    .color(if selected {
                        p.t.text
                    } else {
                        p.t.text_secondary
                    })
                    .grow(1.0),
            )
            .child(text(hint).font(type_::LABEL).color(if selected {
                p.t.text_secondary
            } else {
                p.t.text_secondary.alpha(0.6)
            }));
        items = items.child(item);
    }
    items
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
