//! The Assay stage: open a workspace, inspect what the core found, and choose a
//! source when `assay.json` does not carry one.

use std::path::PathBuf;

use rune::tok::{space, type_};
use rune::{col, row, text_input, El, ScrollSpec};

use lisca_native::{SourceDescriptorV1, WorkspaceSummaryV1};

use crate::route::Route;
use crate::ui::{self, Paint};

/// Which native dialog is open, and the fence that owns its answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogTarget {
    Workspace,
    SourceFile,
    SourceFolder,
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
    pub source_note: Option<String>,
    pub dialog: Option<DialogRequest>,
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
        self.source_note = Some(format!("Using {} · {}", source.kind(), source.path()));
        self.source_override = Some(source);
    }
}

pub fn view(
    s: &WorkspaceState,
    p: Paint,
    source_draft: &rune::TextEdit,
    subfolder_draft: &rune::TextEdit,
    filename_draft: &rune::TextEdit,
) -> El {
    let mut content = col().w_full().gap(space::S3);
    if let Some(error) = &s.error {
        content = content.child(ui::error(p, "workspace-error", error.clone()));
    }
    let summary = match &s.summary {
        Some(summary) => summary,
        None => {
            return content
                .child(ui::card(p, "workspace-empty")
                    .child(ui::heading(p, "Open a LiSCA workspace"))
                    .child(ui::dim(
                        p,
                        "Choose the folder that contains assay.json, bbox/, and the other LiSCA workspace files, or start this window with LISCA_WORKSPACE.",
                    ))
                    .child(ui::body(
                        p,
                        s.path
                            .as_ref()
                            .map(|path| path.display().to_string())
                            .unwrap_or_else(|| "No folder selected".to_string()),
                    ))
                    .child(ui::press_if(
                        true,
                        ui::button(p, "workspace-open", "Open workspace…", !s.loading, true),
                        |s, tx| s.open_workspace_dialog(tx),
                    )));
        }
    };

    let mut facts = col().w_full().gap(4.0);
    facts = facts
        .child(ui::field_row(p, "Folder", summary.path.clone()))
        .child(ui::field_row(p, "Stage", summary.stage.as_str()))
        .child(ui::field_row(
            p,
            "Assay",
            summary
                .assay
                .as_ref()
                .map(|assay| format!("{} · {} sample(s)", assay.assay_type, assay.samples.len()))
                .unwrap_or_else(|| "no assay.json".to_string()),
        ))
        .child(ui::field_row(
            p,
            "Saved positions",
            format!(
                "{} bbox · {} crop",
                summary.bbox_positions.len(),
                summary.roi_positions.len()
            ),
        ))
        .child(ui::field_row(p, "ROIs", summary.roi_count.to_string()))
        .child(ui::field_row(p, "Source", s.source_label()));
    if let Some(error) = &summary.assay_error {
        facts = facts.child(ui::error(p, "workspace-assay-error", error.clone()));
    }
    content = content.child(
        ui::card(p, "workspace-facts")
            .child(
                row()
                    .w_full()
                    .gap(space::S2)
                    .child(ui::heading(p, "Workspace")),
            )
            .child(facts),
    );

    // The native dialog is nonblocking: Rune owns the sheet/portal lifetime and
    // the callback lands on a later frame. Tests resolve it with
    // `Runtime::resolve_file_dialog`.
    let mut source_controls = row().w_full().gap(space::S2);
    source_controls = source_controls
        .child(ui::press_if(
            true,
            ui::button(
                p,
                "workspace-source-file",
                "Choose source file…",
                true,
                false,
            ),
            |s, tx| s.open_source_file_dialog(tx),
        ))
        .child(ui::press_if(
            true,
            ui::button(
                p,
                "workspace-source-folder",
                "Choose source folder…",
                true,
                false,
            ),
            |s, tx| s.open_source_folder_dialog(tx),
        ));
    content = content.child(
        ui::card(p, "workspace-source")
            .child(ui::section_title(p, "Acquisition source"))
            .child(ui::body(
                p,
                "Use this when the assay does not name a source, or preview another acquisition. Align and crop use the selected source; saving the assay still goes through Metadata's canonical document.",
            ))
            .child(source_controls)
            .child(
                row().w_full().gap(space::S2)
                    .child(
                        text_input(source_draft, type_::BODY)
                            .key("workspace-source-path")
                            .label("Source path")
                            .single_line()
                            .grow(1.0)
                            .padding(space::S2)
                            .radius(6.0)
                            .fill(p.t.bg)
                            .border(1.0, p.t.card_border)
                            .on_edit(|s: &mut crate::Desktop| &mut s.workspace_source_path),
                    )
                    .child(ui::press_if(
                        true,
                        ui::button(p, "workspace-source-apply", "Use path", true, false),
                        |s, _| s.apply_source_text(),
                    )),
            )
            .child(
                row().w_full().gap(space::S2)
                    .child(
                        text_input(subfolder_draft, type_::BODY.mono())
                            .key("workspace-source-subfolder")
                            .label("Positions subfolder template")
                            .single_line()
                            .grow(1.0)
                            .padding(space::S2)
                            .radius(6.0)
                            .fill(p.t.bg)
                            .border(1.0, p.t.card_border)
                            .on_edit(|s: &mut crate::Desktop| &mut s.workspace_source_subfolder),
                    )
                    .child(
                        text_input(filename_draft, type_::BODY.mono())
                            .key("workspace-source-filename")
                            .label("Frame filename template")
                            .single_line()
                            .grow(1.0)
                            .padding(space::S2)
                            .radius(6.0)
                            .fill(p.t.bg)
                            .border(1.0, p.t.card_border)
                            .on_edit(|s: &mut crate::Desktop| &mut s.workspace_source_filename),
                    )),
    );
    if let Some(note) = &s.source_note {
        content = content.child(ui::status(p, "workspace-source-note", note.clone()));
    }

    content = content.child(
        row()
            .w_full()
            .gap(space::S2)
            .child(ui::press_if(
                true,
                ui::button(p, "workspace-refresh", "Refresh", !s.loading, false),
                |s, _| s.refresh_workspace(),
            ))
            .child(ui::press_if(
                summary.assay.is_some(),
                ui::button(p, "workspace-to-metadata", "Edit metadata", true, true),
                |s, _| s.select_route(Route::Metadata),
            ))
            .child(ui::press_if(
                true,
                ui::button(p, "workspace-to-align", "Open Align", true, false),
                |s, _| s.select_route(Route::Align),
            )),
    );

    content
}

pub fn page(
    s: &WorkspaceState,
    p: Paint,
    source_draft: &rune::TextEdit,
    subfolder_draft: &rune::TextEdit,
    filename_draft: &rune::TextEdit,
) -> El {
    col()
        .key("workspace-page")
        .w_full()
        .min_h(0.0)
        .gap(space::S3)
        .scroll(ScrollSpec::default())
        .child(view(s, p, source_draft, subfolder_draft, filename_draft))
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
