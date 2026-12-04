//! Metadata: read, edit, validate, and save the workspace's complete
//! `assay.json`.
//!
//! The editor is a raw canonical-text field, not a reduced form. `read_assay`
//! returns the exact text the core validated; `save_assay` parses the same
//! canonical schema and atomically publishes the caller's text. Assay variants
//! and fields this UI does not render therefore survive a round trip.

use rune::tok::{space, type_};
use rune::{col, row, text_input, El, ScrollSpec, TextEdit};

use lisca_native::{AssayDocumentV2, SaveAssayResultV2};

use crate::ui::{self, Paint};

#[derive(Default)]
pub struct MetadataState {
    pub document: Option<AssayDocumentV2>,
    pub draft: TextEdit,
    pub dirty: bool,
    pub loading: bool,
    pub saving: bool,
    pub error: Option<String>,
    pub saved: Option<SaveAssayResultV2>,
    pub load_token: u64,
    pub save_token: u64,
    /// Monotonic edit counter and the revision/text captured when the current
    /// save was submitted. A late reply for the older snapshot must not mark a
    /// newer draft clean or overwrite it as the saved document.
    pub revision: u64,
    pub submitted_revision: u64,
    pub submitted_text: String,
}

impl MetadataState {
    pub fn reset(&mut self) {
        *self = Self::default();
        self.draft = TextEdit::new("");
    }

    pub fn accept_document(&mut self, token: u64, document: AssayDocumentV2) -> bool {
        if token != self.load_token {
            return false;
        }
        self.loading = false;
        self.error = None;
        self.draft = TextEdit::new(document.json.clone());
        self.dirty = false;
        self.revision = 0;
        self.submitted_revision = 0;
        self.submitted_text = document.json.clone();
        self.document = Some(document);
        true
    }

    pub fn accept_load_error(&mut self, token: u64, message: String) -> bool {
        if token != self.load_token {
            return false;
        }
        self.loading = false;
        self.error = Some(message);
        true
    }

    pub fn accept_saved(&mut self, token: u64, saved: SaveAssayResultV2) -> bool {
        if token != self.save_token {
            return false;
        }
        self.saving = false;
        self.error = None;
        if let Some(document) = &mut self.document {
            document.path = saved.path.clone();
            document.valid = true;
            document.errors.clear();
            document.summary = Some(saved.summary.clone());
            // The disk now holds the submitted snapshot, not whatever the user
            // typed while the save was in flight.
            if !self.submitted_text.is_empty() {
                document.json = self.submitted_text.clone();
            }
        }
        // Only clean the editor when nothing changed after the submission.
        if self.revision == self.submitted_revision {
            self.dirty = false;
        }
        self.saved = Some(saved);
        true
    }

    pub fn accept_save_error(&mut self, token: u64, message: String) -> bool {
        if token != self.save_token {
            return false;
        }
        self.saving = false;
        self.error = Some(message);
        true
    }

    pub fn can_save(&self, workspace: bool) -> bool {
        workspace && !self.saving && !self.loading && !self.draft.text.trim().is_empty()
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
        self.saved = None;
        self.revision = self.revision.wrapping_add(1);
    }
}

pub fn view(s: &MetadataState, p: Paint, workspace: bool) -> El {
    let mut content = col().w_full().gap(space::S3);

    if !workspace {
        return ui::card(p, "metadata-empty")
            .child(ui::heading(p, "Metadata"))
            .child(ui::dim(
                p,
                "Open a workspace in the Assay stage first. Metadata reads and saves that workspace's assay.json through the native core.",
            ));
    }

    let summary = s.document.as_ref().and_then(|d| d.summary.as_ref());
    if let Some(summary) = summary {
        let mut facts = col().w_full().gap(4.0);
        facts = facts
            .child(ui::field_row(p, "Assay", summary.assay_type.clone()))
            .child(ui::field_row(
                p,
                "Name",
                summary
                    .name
                    .clone()
                    .unwrap_or_else(|| "(unnamed)".to_string()),
            ))
            .child(ui::field_row(
                p,
                "Source",
                summary
                    .source
                    .as_ref()
                    .map(|source| format!("{} · {}", source.kind(), source.path()))
                    .unwrap_or_else(|| "not recorded".to_string()),
            ))
            .child(ui::field_row(
                p,
                "Samples",
                format!("{} row(s)", summary.samples.len()),
            ));
        if let Some(interval) = summary.interval_seconds {
            facts = facts.child(ui::field_row(p, "Interval", format!("{interval} s")));
        }
        content = content.child(ui::card(p, "metadata-facts").child(facts));
    }

    let editor = text_input(&s.draft, type_::BODY.mono())
        .key("metadata-json")
        .label("assay.json editor")
        .w_full()
        .h(360.0)
        .padding(space::S2)
        .radius(8.0)
        .fill(p.t.bg)
        .border(1.0, p.t.card_border)
        .on_edit(|s: &mut crate::Desktop| &mut s.metadata.draft)
        .on_input_change(|s: &mut crate::Desktop, _| s.metadata.mark_dirty());

    let controls = row()
        .w_full()
        .gap(space::S2)
        .child(ui::body(
            p,
            if s.dirty {
                "Edited — not saved"
            } else {
                "On disk"
            },
        ))
        .grow(1.0)
        .child(ui::press_if(
            workspace,
            ui::button(p, "metadata-reload", "Reload", !s.loading, false),
            |s, _| {
                s.load_metadata();
            },
        ))
        .child(ui::press_if(
            s.can_save(workspace),
            ui::button(p, "metadata-save", "Save assay", !s.saving, true),
            |s, _| {
                s.save_metadata();
            },
        ));

    content = content
        .child(ui::section_title(p, "Complete assay.json"))
        .child(editor)
        .child(controls);

    if let Some(document) = &s.document {
        if !document.valid && !document.errors.is_empty() {
            content = content.child(ui::error(
                p,
                "metadata-errors",
                format!("Core validation: {}", document.errors.join("; ")),
            ));
        }
    }
    if let Some(saved) = &s.saved {
        content = content.child(ui::status(
            p,
            "metadata-saved",
            format!("Saved {} · {}", saved.path, saved.summary.assay_type),
        ));
    }
    if let Some(error) = &s.error {
        content = content.child(ui::error(p, "metadata-error", error.clone()));
    }

    content
}

/// The JSON editor and the editor's scrollable page share one keyed body.
pub fn page(s: &MetadataState, p: Paint, workspace: bool) -> El {
    col()
        .key("metadata-page")
        .w_full()
        .min_h(0.0)
        .gap(space::S3)
        .scroll(ScrollSpec::default())
        .child(view(s, p, workspace))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::field_reassign_with_default)]

    use super::*;
    use lisca_native::{AssayDocumentV2, AssaySummaryV1, SaveAssayResultV2, INTERFACE_VERSION};

    fn document(json: &str) -> AssayDocumentV2 {
        AssayDocumentV2 {
            version: INTERFACE_VERSION,
            path: "/tmp/assay.json".to_string(),
            valid: true,
            summary: None,
            errors: Vec::new(),
            json: json.to_string(),
        }
    }

    fn saved(path: &str) -> SaveAssayResultV2 {
        SaveAssayResultV2 {
            version: INTERFACE_VERSION,
            path: path.to_string(),
            summary: AssaySummaryV1 {
                name: None,
                assay_type: "transfection".to_string(),
                interval_seconds: None,
                samples: Vec::new(),
                default_segmentation_channel: None,
                default_signal_channels: Vec::new(),
                source: None,
            },
        }
    }

    #[test]
    fn a_document_loads_into_the_draft_and_clears_dirty() {
        let mut state = MetadataState::default();
        state.load_token = 7;
        state.dirty = true;
        assert!(state.accept_document(7, document("{\"type\":\"transfection\"}")));
        assert_eq!(state.draft.text, "{\"type\":\"transfection\"}");
        assert!(!state.dirty);
        assert!(state.document.is_some());
    }

    #[test]
    fn a_stale_document_reply_changes_nothing() {
        let mut state = MetadataState::default();
        state.load_token = 8;
        assert!(!state.accept_document(7, document("{\"type\":\"transfection\"}")));
        assert!(state.draft.text.is_empty());
    }

    #[test]
    fn save_requires_a_workspace_and_nonempty_text() {
        let state = MetadataState::default();
        assert!(!state.can_save(false));
        assert!(!state.can_save(true));
        let mut state = MetadataState::default();
        state.draft = TextEdit::new("{}");
        assert!(state.can_save(true));
    }

    #[test]
    fn a_late_save_reply_keeps_a_later_edit_dirty_and_adopts_only_the_snapshot() {
        let mut state = MetadataState::default();
        state.load_token = 1;
        assert!(state.accept_document(1, document("{\"a\":1}")));
        state.draft.replace_text("{\"a\":2}".to_string());
        state.mark_dirty();
        state.save_token = 2;
        state.submitted_revision = state.revision;
        state.submitted_text = state.draft.text.clone();
        // The user keeps editing while the save is in flight.
        state.draft.replace_text("{\"a\":3}".to_string());
        state.mark_dirty();

        assert!(state.accept_saved(2, saved("/tmp/assay.json")));

        assert!(state.dirty, "the newer text is still unsaved");
        assert_eq!(state.draft.text, "{\"a\":3}");
        assert_eq!(
            state.document.as_ref().expect("document").json,
            "{\"a\":2}",
            "the document mirrors the snapshot written to disk"
        );
        assert_eq!(state.saved.as_ref().expect("saved").path, "/tmp/assay.json");
    }

    #[test]
    fn an_unchanged_save_reply_clears_dirty_and_adopts_the_snapshot() {
        let mut state = MetadataState::default();
        state.load_token = 1;
        assert!(state.accept_document(1, document("{\"a\":1}")));
        state.draft.replace_text("{\"a\":2}".to_string());
        state.mark_dirty();
        state.save_token = 2;
        state.submitted_revision = state.revision;
        state.submitted_text = state.draft.text.clone();

        assert!(state.accept_saved(2, saved("/tmp/assay.json")));

        assert!(!state.dirty);
        assert_eq!(state.draft.text, "{\"a\":2}");
        assert_eq!(state.document.as_ref().expect("document").json, "{\"a\":2}");
    }
}
