//! Settings: human/agent control, stdio MCP, and label-free provider
//! configuration over the one shared native host.

use rune::tok::space;
use rune::{col, row, Align, El, ScrollSpec};

use crate::control::ControlState;
use crate::inference_settings::InferenceSettingsState;
use crate::ui::{self, Paint};
use crate::updater::UpdateState;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Updates,
    Inference,
    Agents,
}

pub fn tabs(
    selected: Tab,
    control: &ControlState,
    inference: &InferenceSettingsState,
    updates: &UpdateState,
    p: Paint,
    workspace: Option<&str>,
) -> El {
    let mut rail = col()
        .w(160.0)
        .h_full()
        .padding(8.0)
        .fill(p.t.bg)
        .border_sides([0.0, 1.0, 0.0, 0.0], p.t.separator);
    for (tab, key, label) in [
        (Tab::Updates, "settings-updates-tab", "Updates"),
        (Tab::Inference, "settings-inference-tab", "Inference"),
        (Tab::Agents, "settings-agents-tab", "Agents"),
    ] {
        rail = rail.child(
            rune::text(label)
                .key(key)
                .w_full()
                .h(32.0)
                .px(8.0)
                .align_y(Align::Center)
                .font(ui::CONTROL)
                .color(p.t.text)
                .fill(if selected == tab {
                    p.t.control_track
                } else {
                    p.t.bg
                })
                .hover_fill(p.t.control_track)
                .role("tab")
                .label(label)
                .checked(selected == tab)
                .on_press(move |s: &mut crate::Desktop| s.select_settings_tab(tab)),
        );
    }
    let mut content = col()
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default());
    content = match selected {
        Tab::Updates => content.child(crate::updater::card(updates, p)),
        Tab::Inference => content.child(crate::inference_settings::card(inference, p, workspace)),
        Tab::Agents => content
            .child(crate::control::control_card(control, p, workspace))
            .child(crate::control::mcp_card(&control.mcp, p)),
    };
    row()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(rail)
        .child(content)
}

pub fn page(
    control: &ControlState,
    inference: &InferenceSettingsState,
    updates: &UpdateState,
    p: Paint,
    workspace: Option<&str>,
) -> El {
    col()
        .key("settings-page")
        .w_full()
        .h_full()
        .min_h(0.0)
        .gap(space::S3)
        .scroll(ScrollSpec::default())
        .child(crate::control::control_card(control, p, workspace))
        .child(crate::inference_settings::card(inference, p, workspace))
        .child(crate::updater::card(updates, p))
        .child(crate::control::mcp_card(&control.mcp, p))
}
