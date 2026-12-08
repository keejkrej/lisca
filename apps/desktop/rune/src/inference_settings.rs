//! Label-free Settings: the host-scoped InferenceService configuration.
//!
//! The API key is write-only. It is read from a secure text field, passed once
//! to `NativeInterface::configure_inference` (which redacts it), and cleared.
//! Health and reference lists are DTOs with no key field.

use rune::tok::{space, type_};
use rune::{col, row, text_input, El, TextEdit};

use lisca_native::runtime::{
    BuildReferencesRequestV1, InferenceConfigV1, InferenceHealthV1, InferenceProviderV1,
    ReferenceSetV1, ReferenceSetsQueryV1,
};

use crate::ui::{self, Paint};

pub struct InferenceSettingsState {
    pub health: Option<InferenceHealthV1>,
    pub health_error: Option<String>,
    pub health_token: u64,
    pub loaded: bool,

    pub provider: InferenceProviderV1,
    pub api_key: TextEdit,
    pub configure_token: u64,
    pub saving: bool,
    pub status: Option<String>,
    pub error: Option<String>,

    pub references: Vec<ReferenceSetV1>,
    pub references_token: u64,
    pub references_error: Option<String>,
    pub build_token: u64,
    pub build_name: TextEdit,
    pub built: Option<ReferenceSetV1>,
}

impl Default for InferenceSettingsState {
    fn default() -> Self {
        Self {
            health: None,
            health_error: None,
            health_token: 0,
            loaded: false,
            provider: InferenceProviderV1::OpenRouter,
            api_key: TextEdit::new(""),
            configure_token: 0,
            saving: false,
            status: None,
            error: None,
            references: Vec::new(),
            references_token: 0,
            references_error: None,
            build_token: 0,
            build_name: TextEdit::new(""),
            built: None,
        }
    }
}

impl InferenceSettingsState {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn accept_health(&mut self, token: u64, health: InferenceHealthV1) -> bool {
        if token != self.health_token {
            return false;
        }
        self.loaded = true;
        self.health_error = None;
        self.provider = health.provider;
        self.health = Some(health);
        true
    }

    pub fn accept_health_error(&mut self, token: u64, message: String) -> bool {
        if token != self.health_token {
            return false;
        }
        self.loaded = true;
        self.health_error = Some(message);
        true
    }

    pub fn accept_configured(&mut self, token: u64, health: InferenceHealthV1) -> bool {
        if token != self.configure_token {
            return false;
        }
        self.saving = false;
        self.error = None;
        self.provider = health.provider;
        self.status = Some(if health.configured {
            format!(
                "Configured · {} · {}",
                health.provider_name(),
                health.model_id
            )
        } else {
            format!(
                "{} selected, but no usable credential is configured. Label-free classification stays unavailable.",
                health.provider_name()
            )
        });
        self.health = Some(health);
        // Never keep the secret in the hydrated UI after the native host has it.
        self.api_key.replace_text("");
        true
    }

    pub fn accept_configure_error(&mut self, token: u64, message: String) -> bool {
        if token != self.configure_token {
            return false;
        }
        self.saving = false;
        self.error = Some(message);
        true
    }

    pub fn accept_references(&mut self, token: u64, references: Vec<ReferenceSetV1>) -> bool {
        if token != self.references_token {
            return false;
        }
        self.references_error = None;
        self.references = references;
        true
    }

    pub fn accept_references_error(&mut self, token: u64, message: String) -> bool {
        if token != self.references_token {
            return false;
        }
        self.references_error = Some(message);
        true
    }

    pub fn accept_built(&mut self, token: u64, reference: ReferenceSetV1) -> bool {
        if token != self.build_token {
            return false;
        }
        self.error = None;
        self.status = Some(format!(
            "Built reference set {} · {} item(s)",
            reference.name, reference.count
        ));
        self.built = Some(reference.clone());
        if !self.references.iter().any(|set| set.name == reference.name) {
            self.references.push(reference);
        }
        true
    }

    pub fn accept_build_error(&mut self, token: u64, message: String) -> bool {
        if token != self.build_token {
            return false;
        }
        self.error = Some(message);
        true
    }

    pub fn config_input(&self) -> InferenceConfigV1 {
        let key = self.api_key.text.trim();
        let api_key = match self.provider {
            InferenceProviderV1::OpenRouter if !key.is_empty() => Some(key.to_string()),
            InferenceProviderV1::OpenRouter => None,
            // Ollama needs no key; clear any prior remote credential.
            InferenceProviderV1::Ollama => Some(String::new()),
        };
        InferenceConfigV1::new(Some(self.provider), api_key)
    }

    pub fn references_query(workspace: &str) -> ReferenceSetsQueryV1 {
        ReferenceSetsQueryV1 {
            workspace_path: workspace.to_string(),
        }
    }

    pub fn build_request(&self, workspace: &str) -> Option<BuildReferencesRequestV1> {
        let name = self.build_name.text.trim();
        if name.is_empty() || workspace.is_empty() {
            return None;
        }
        Some(BuildReferencesRequestV1 {
            name: name.to_string(),
            workspace_path: workspace.to_string(),
        })
    }
}

trait ProviderName {
    fn provider_name(&self) -> &'static str;
}

impl ProviderName for InferenceHealthV1 {
    fn provider_name(&self) -> &'static str {
        match self.provider {
            InferenceProviderV1::OpenRouter => "OpenRouter",
            InferenceProviderV1::Ollama => "Ollama",
        }
    }
}

/// Kept for when label-free settings return to the product surface.
#[allow(dead_code)]
pub fn card(s: &InferenceSettingsState, p: Paint, workspace: Option<&str>) -> El {
    let mut card = ui::card(p, "inference-card")
        .child(ui::heading(p, "Label-free inference"))
        .child(ui::dim(
            p,
            "Provider and key live in the host's InferenceService, not in process environment state. The API key is write-only and never appears in health, logs, or this screen after saving.",
        ));
    let mut providers = row().w_full().gap(space::S2);
    for (key, provider, label) in [
        (
            "inference-openrouter",
            InferenceProviderV1::OpenRouter,
            "OpenRouter",
        ),
        ("inference-ollama", InferenceProviderV1::Ollama, "Ollama"),
    ] {
        let selected = s.provider == provider;
        providers = providers.child(ui::press_if(
            true,
            ui::chip(p, key, label, selected),
            move |s, _| s.set_inference_provider(provider),
        ));
    }
    card = card
        .child(providers)
        .child(
            text_input(&s.api_key, type_::BODY.mono())
                .key("inference-api-key")
                .label("API key (write-only)")
                .secure()
                .single_line()
                .w_full()
                .padding(space::S2)
                .radius(6.0)
                .fill(p.t.bg)
                .border(1.0, p.t.card_border)
                .on_edit(|s: &mut crate::Desktop| &mut s.inference_settings.api_key),
        )
        .child(ui::dim(
            p,
            match s.provider {
                InferenceProviderV1::OpenRouter => {
                    "OpenRouter uses google/gemini-embedding-2. Leave the key blank only when a key is already configured for this host."
                }
                InferenceProviderV1::Ollama => {
                    "Ollama uses embeddinggemma-2:latest locally and needs no key. Native InferenceConfigV1 has no custom endpoint field; the endpoint is whatever the host's InferenceService already uses."
                }
            },
        ))
        .child(
            row().w_full().gap(space::S2)
                .child(ui::press_if(
                    !s.saving,
                    ui::button(p, "inference-save", "Save provider", true, true),
                    |s, _| s.save_inference(),
                ))
                .child(ui::press_if(
                    true,
                    ui::button(p, "inference-health", "Check health", true, false),
                    |s, _| s.check_inference_health(),
                )),
        );
    if let Some(health) = &s.health {
        card = card
            .child(ui::field_row(
                p,
                "Configured",
                health.configured.to_string(),
            ))
            .child(ui::field_row(p, "Provider", health.provider_name()))
            .child(ui::field_row(p, "Model", health.model_id.clone()))
            .child(ui::field_row(p, "Revision", health.revision.clone()))
            .child(ui::field_row(
                p,
                "Dimensions",
                health.dimensions.to_string(),
            ));
        if !health.configured {
            card = card.child(ui::status(
                p,
                "inference-unconfigured",
                "No usable provider credential is configured. No label-free classification or references will be produced until this is fixed.",
            ));
        }
    }
    if let Some(error) = &s.health_error {
        card = card.child(ui::error(p, "inference-health-error", error.clone()));
    }
    if let Some(status) = &s.status {
        card = card.child(ui::status(p, "inference-status", status.clone()));
    }
    if let Some(error) = &s.error {
        card = card.child(ui::error(p, "inference-error", error.clone()));
    }
    card = card.child(reference_view(s, p, workspace));
    card
}

#[allow(dead_code)]
fn reference_view(s: &InferenceSettingsState, p: Paint, workspace: Option<&str>) -> El {
    let mut section = col().w_full().gap(space::S2)
        .child(ui::section_title(p, "Reference sets"))
        .child(ui::dim(
            p,
            "Reference sets are built from current annotation labels through the same host InferenceService. They are not fabricated when annotations are missing.",
        ));
    if s.references.is_empty() {
        section = section.child(ui::dim(p, "No reference sets loaded."));
    }
    for reference in &s.references {
        section = section.child(ui::field_row(
            p,
            &reference.name,
            format!(
                "{} item(s) · {} · {} labels",
                reference.count,
                reference.model_id,
                reference.labels.len()
            ),
        ));
    }
    section = section.child(
        row()
            .w_full()
            .gap(space::S2)
            .child(ui::press_if(
                workspace.is_some(),
                ui::button(p, "references-refresh", "Refresh", true, false),
                |s, _| s.load_reference_sets(),
            ))
            .child(
                text_input(&s.build_name, type_::BODY)
                    .key("references-name")
                    .label("Reference set name")
                    .single_line()
                    .w(220.0)
                    .padding(space::S2)
                    .radius(6.0)
                    .fill(p.t.bg)
                    .border(1.0, p.t.card_border)
                    .on_edit(|s: &mut crate::Desktop| &mut s.inference_settings.build_name),
            )
            .child(ui::press_if(
                workspace.is_some() && !s.build_name.text.trim().is_empty(),
                ui::button(p, "references-build", "Build from annotations", true, true),
                |s, _| s.build_references(),
            )),
    );
    if let Some(error) = &s.references_error {
        section = section.child(ui::error(p, "references-error", error.clone()));
    }
    if let Some(reference) = &s.built {
        section = section.child(ui::status(
            p,
            "references-built",
            format!("Built {} · {} item(s)", reference.name, reference.count),
        ));
    }
    section
}

#[cfg(test)]
mod tests {
    #![allow(clippy::field_reassign_with_default)]

    use super::*;

    #[test]
    fn the_key_is_not_retained_after_a_successful_configure() {
        let mut state = InferenceSettingsState::default();
        state.configure_token = 2;
        state.api_key = TextEdit::new("sk-or-v1-secret");
        let health = InferenceHealthV1 {
            api_version: 1,
            batch_size: 8,
            cache_cap: 64,
            configured: true,
            dimensions: 768,
            model_id: "google/gemini-embedding-2".to_string(),
            provider: InferenceProviderV1::OpenRouter,
            revision: "v1".to_string(),
        };
        assert!(state.accept_configured(2, health));
        assert!(state.api_key.text.is_empty());
        assert!(!format!("{:?}", state.health).contains("sk-or-v1-secret"));
    }

    #[test]
    fn ollama_clears_a_remote_key_and_needs_none() {
        let mut state = InferenceSettingsState::default();
        state.provider = InferenceProviderV1::Ollama;
        state.api_key = TextEdit::new("sk-or-v1-secret");
        assert_eq!(state.config_input().api_key.as_deref(), Some(""));
    }

    #[test]
    fn build_requires_a_name_and_workspace() {
        let mut state = InferenceSettingsState::default();
        assert!(state.build_request("/w").is_none());
        state.build_name = TextEdit::new("cells");
        assert!(state.build_request("").is_none());
        assert!(state.build_request("/w").is_some());
    }
}
