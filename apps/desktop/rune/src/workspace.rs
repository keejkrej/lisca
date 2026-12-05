//! The Assay stage's workflow chooser and shared workspace state.

use std::path::PathBuf;

use rune::tok::space;
use rune::{col, el, row, text, text_input, El, ScrollSpec, TextStyle};

use lisca_native::{SourceDescriptorV1, WorkspaceSummaryV1};

use crate::ui::{self, Paint};

/// Which native dialog is open, and the fence that owns its answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogTarget {
    Workspace,
    NewWorkspace,
    SourceFile,
    SourceFolder,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum AssayChoice {
    #[default]
    Transfection,
    Binding,
    DeathReporter,
    Engagement,
}

impl AssayChoice {
    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Transfection => "transfection",
            Self::Binding => "lnp-binding",
            Self::DeathReporter => "killing-death-reporter",
            Self::Engagement => "killing-engagement",
        }
    }

    fn choices(self) -> [Self; 2] {
        match self {
            Self::Transfection | Self::Binding => [Self::Transfection, Self::Binding],
            Self::DeathReporter | Self::Engagement => [Self::DeathReporter, Self::Engagement],
        }
    }

    fn from_id(id: &str) -> Option<Self> {
        [
            Self::Transfection,
            Self::Binding,
            Self::DeathReporter,
            Self::Engagement,
        ]
        .into_iter()
        .find(|assay| assay.id() == id)
    }

    fn title(self) -> &'static str {
        match self {
            Self::Transfection => "LNP transfection",
            Self::Binding => "LNP binding",
            Self::DeathReporter => "Killing (death reporter)",
            Self::Engagement => "Killing (engagement)",
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::Transfection => "Gene expression timeseries",
            Self::Binding => "Nanoparticle binding over time",
            Self::DeathReporter => "Cytotoxicity timeseries",
            Self::Engagement => "Engager counts",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DialogRequest {
    pub token: u64,
    pub target: DialogTarget,
}

#[derive(Default)]
pub struct WorkspaceState {
    pub path: Option<PathBuf>,
    pub summary: Option<WorkspaceSummaryV1>,
    pub loading: bool,
    pub error: Option<String>,
    pub summary_token: u64,
    /// A source chosen in this session when the assay has none (or to preview
    /// another acquisition without rewriting the assay).
    pub source_override: Option<SourceDescriptorV1>,
    pub dialog: Option<DialogRequest>,
    pub(crate) assay_choice: AssayChoice,
}

impl WorkspaceState {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn accept_summary(&mut self, token: u64, summary: WorkspaceSummaryV1) -> bool {
        if token != self.summary_token {
            return false;
        }
        self.loading = false;
        self.error = None;
        self.path = Some(PathBuf::from(&summary.path));
        if self.summary.is_none() {
            if let Some(choice) = summary
                .assay
                .as_ref()
                .and_then(|assay| AssayChoice::from_id(&assay.assay_type))
            {
                self.assay_choice = choice;
            }
        }
        self.summary = Some(summary);
        true
    }

    pub fn accept_error(&mut self, token: u64, message: String) -> bool {
        if token != self.summary_token {
            return false;
        }
        self.loading = false;
        self.error = Some(message);
        true
    }

    pub fn stage(&self) -> Option<&str> {
        self.summary.as_ref().map(|summary| summary.stage.as_str())
    }

    /// The assay's own source, unless this session chose another.
    pub fn source(&self) -> Option<&SourceDescriptorV1> {
        self.source_override
            .as_ref()
            .or_else(|| self.summary.as_ref()?.assay.as_ref()?.source.as_ref())
    }

    pub fn source_label(&self) -> String {
        match self.source() {
            Some(source) => format!("{} · {}", source.kind(), source.path()),
            None => "not recorded".to_string(),
        }
    }

    /// A source picked from the native dialog. File dialogs fence their answer
    /// with the request token; a stale answer is ignored.
    pub fn accept_dialog(&mut self, token: u64, target: DialogTarget) -> bool {
        match self.dialog {
            Some(request) if request.token == token && request.target == target => {
                self.dialog = None;
                true
            }
            _ => false,
        }
    }

    pub fn choose_source(&mut self, source: SourceDescriptorV1) {
        self.error = None;
        self.source_override = Some(source);
    }
}

pub(crate) fn source_preview_fields(state: &crate::Desktop, p: Paint, enabled: bool) -> El {
    col()
        .w_full()
        .gap(space::S2)
        .child(source_field(
            p,
            "workspace-source-path",
            "Source path",
            &state.workspace_source_path,
            |s| &mut s.workspace_source_path,
        ))
        .child(source_field(
            p,
            "workspace-source-subfolder",
            "Position folder template",
            &state.workspace_source_subfolder,
            |s| &mut s.workspace_source_subfolder,
        ))
        .child(source_field(
            p,
            "workspace-source-filename",
            "Frame filename template",
            &state.workspace_source_filename,
            |s| &mut s.workspace_source_filename,
        ))
        .child(ui::press_if(
            enabled,
            ui::button(
                p,
                "workspace-source-apply",
                "Use preview source",
                enabled,
                false,
            )
            .w_full(),
            |s, _| s.apply_source_text(),
        ))
        .child(ui::press_if(
            enabled,
            ui::button(p, "workspace-refresh", "Refresh workspace", enabled, false).w_full(),
            |s, _| s.refresh_workspace(),
        ))
}

fn source_field(
    p: Paint,
    key: &'static str,
    label: &'static str,
    draft: &rune::TextEdit,
    access: impl for<'a> Fn(&'a mut crate::Desktop) -> &'a mut rune::TextEdit + 'static,
) -> El {
    col()
        .w_full()
        .gap(space::S1)
        .child(ui::dim(p, label))
        .child(
            text_input(draft, ui::BODY.mono())
                .key(key)
                .label(label)
                .single_line()
                .w_full()
                .h(32.0)
                .px(8.0)
                .fill(p.t.card)
                .color(p.t.text)
                .border(1.0, p.t.card_border)
                .on_edit(access),
        )
}

fn assay_selector(s: &WorkspaceState, p: Paint) -> El {
    let mut fields = row().w_full().gap(6.0);
    for (key, label, assay) in [
        (
            "workspace-research-lnp",
            "LNP delivery",
            AssayChoice::Transfection,
        ),
        (
            "workspace-research-killing",
            "Cell killing",
            AssayChoice::DeathReporter,
        ),
    ] {
        fields = fields.child(ui::press_if(
            true,
            ui::chip(p, key, label, assay.choices().contains(&s.assay_choice)).label(label),
            move |state, _| {
                if !assay.choices().contains(&state.workspace.assay_choice) {
                    state.workspace.assay_choice = assay;
                }
            },
        ));
    }
    let mut assays = col().w_full().gap(10.0).child(
        text("ASSAY WORKFLOW")
            .font(ui::CAPTION)
            .color(p.t.text_secondary),
    );
    for assay in s.assay_choice.choices() {
        let selected = s.assay_choice == assay;
        let mut tile = row()
            .key(format!("workspace-assay-{}", assay.id()))
            .w_full()
            .min_h(80.0)
            .padding(20.0)
            .gap(12.0)
            .center_y()
            .fill(if selected {
                p.t.selected_tile_surface
            } else {
                p.t.layer
            })
            .hover_fill(if selected {
                p.t.selected_tile_surface
            } else {
                p.t.selected_surface
            })
            .press_fill(p.t.selected_tile_surface)
            .border(1.0, p.t.card_border)
            .role("toggle")
            .focusable(true)
            .press_on_return()
            .checked(selected)
            .label(assay.title())
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(4.0)
                    .child(
                        text(assay.title())
                            .font(
                                TextStyle::new(16.0, if selected { 600.0 } else { 500.0 }).lh(20.0),
                            )
                            .color(p.t.text)
                            .wrap(),
                    )
                    .child(
                        text(assay.description())
                            .font(ui::BODY)
                            .color(p.t.text_secondary)
                            .wrap(),
                    ),
            )
            .child(
                text("FLUORESCENCE")
                    .font(ui::CAPTION)
                    .color(p.t.text_secondary),
            );
        if selected {
            tile = tile.child(
                el().w(14.0)
                    .center()
                    .pin(None, Some(0.0), Some(4.0), Some(0.0))
                    .inert()
                    .child(
                        ui::selection_check(p)
                            .key(format!("workspace-assay-{}-indicator", assay.id())),
                    ),
            );
        }
        assays = assays.child(
            tile.on_press(move |state: &mut crate::Desktop| state.workspace.assay_choice = assay),
        );
    }
    col()
        .w_full()
        .max_w(640.0)
        .gap(32.0)
        .child(
            col()
                .w_full()
                .gap(12.0)
                .child(
                    text("RESEARCH FIELD")
                        .font(ui::CAPTION)
                        .color(p.t.text_secondary),
                )
                .child(fields),
        )
        .child(assays)
        .child(
            col()
                .w_full()
                .gap(12.0)
                .child(el().w_full().h(1.0).fill(p.t.separator))
                .child(
                    row()
                        .w_full()
                        .gap(12.0)
                        .min_w(0.0)
                        .center_y()
                        .child(
                            text("Need another single-cell readout or experimental workflow?")
                                .font(ui::BODY)
                                .color(p.t.text_secondary)
                                .wrap()
                                .grow(1.0)
                                .min_w(0.0),
                        )
                        .child(ui::press_if(
                            true,
                            ui::button(
                                p,
                                "workspace-research-guide",
                                "Research guide",
                                true,
                                false,
                            )
                            .border(0.0, p.t.card_border),
                            |_, tx| {
                                let _ = tx.open_url("https://keejkrej.github.io/lisca/");
                            },
                        ))
                        .child(ui::press_if(
                            true,
                            ui::button(
                                p,
                                "workspace-feedback",
                                "Help us improve LiSCA",
                                true,
                                false,
                            )
                            .border(0.0, p.t.card_border),
                            |_, tx| {
                                let _ = tx.open_url("https://github.com/keejkrej/lisca/issues/new");
                            },
                        )),
                ),
        )
}

fn actions(s: &WorkspaceState, p: Paint) -> El {
    let ready = !s.loading && s.dialog.is_none();
    ui::rail_section(p, "workspace-actions", "Action")
        .gap(space::S2)
        .child(ui::press_if(
            ready,
            ui::button(p, "workspace-open", "Open", ready, false)
                .w_full()
                .label("Open existing assay")
                .shortcut_hint(ui::command_hint("O"))
                .center(),
            |state, tx| state.open_workspace_dialog(tx),
        ))
        .child(ui::press_if(
            ready,
            ui::button(p, "workspace-new", "New", ready, true)
                .w_full()
                .label("New")
                .shortcut_hint(ui::command_hint("N"))
                .center(),
            |state, tx| state.open_new_assay_dialog(tx),
        ))
}

pub fn stage(s: &WorkspaceState, p: Paint) -> ui::Stage {
    let mut content = col()
        .w_full()
        .h_full()
        .min_h(354.0)
        .padding(16.0)
        .center_y()
        .justify_center()
        .gap(16.0)
        .child(assay_selector(s, p));
    if s.loading {
        content = content.child(ui::status(p, "workspace-loading", "Opening workspace…"));
    }
    if let Some(error) = &s.error {
        content = content.child(ui::error(p, "workspace-error", error.clone()).max_w(640.0));
    }
    if let Some(error) = s
        .summary
        .as_ref()
        .and_then(|summary| summary.assay_error.as_ref())
    {
        content = content.child(ui::error(p, "workspace-assay-error", error.clone()).max_w(640.0));
    }
    let page = col()
        .key("workspace-page")
        .w_full()
        .h_full()
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(content);
    ui::Stage::instrument(page, actions(s, p))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::field_reassign_with_default)]

    use super::*;

    fn dialog_state() -> WorkspaceState {
        let mut state = WorkspaceState::default();
        state.dialog = Some(DialogRequest {
            token: 3,
            target: DialogTarget::Workspace,
        });
        state
    }

    #[test]
    fn a_stale_or_wrong_dialog_answer_is_ignored() {
        let mut state = dialog_state();
        assert!(!state.accept_dialog(2, DialogTarget::Workspace));
        assert!(!state.accept_dialog(3, DialogTarget::SourceFile));
        assert!(state.dialog.is_some());
        assert!(state.accept_dialog(3, DialogTarget::Workspace));
        assert!(state.dialog.is_none());
    }

    #[test]
    fn an_override_source_wins_over_the_assay_source() {
        let assay = SourceDescriptorV1::Nd2 {
            path: "assay.nd2".to_string(),
        };
        let override_source = SourceDescriptorV1::Czi {
            path: "chosen.czi".to_string(),
        };
        let mut state = WorkspaceState {
            summary: Some(WorkspaceSummaryV1 {
                version: lisca_native::INTERFACE_VERSION,
                path: "/w".to_string(),
                stage: lisca_native::WorkspaceStageV1::Assay,
                assay: Some(lisca_native::AssaySummaryV1 {
                    name: None,
                    assay_type: "transfection".to_string(),
                    interval_seconds: None,
                    samples: Vec::new(),
                    default_segmentation_channel: None,
                    default_signal_channels: Vec::new(),
                    source: Some(assay),
                }),
                assay_error: None,
                bbox_positions: Vec::new(),
                roi_positions: Vec::new(),
                roi_count: 0,
                has_annotations: false,
                has_analysis: false,
            }),
            ..WorkspaceState::default()
        };
        assert!(state.source_label().contains("assay.nd2"));
        state.choose_source(override_source);
        assert!(state.source_label().contains("chosen.czi"));
    }
}
