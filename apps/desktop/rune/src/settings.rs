//! Settings: human/agent control, loopback MCP, and label-free provider
//! configuration over the one shared native host.

use rune::tok::space;
use rune::{col, El, ScrollSpec};

use crate::control::ControlState;
use crate::inference_settings::InferenceSettingsState;
use crate::ui::Paint;
use crate::updater::UpdateState;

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
        .min_h(0.0)
        .gap(space::S3)
        .scroll(ScrollSpec::default())
        .child(crate::control::control_card(control, p, workspace))
        .child(crate::inference_settings::card(inference, p, workspace))
        .child(crate::updater::card(updates, p))
        .child(crate::control::mcp_card(&control.mcp, p))
}
