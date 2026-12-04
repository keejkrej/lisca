//! Label-free inference service for LiSCA workspaces.
//!
//! Image embeddings come either from OpenRouter (`google/gemini-embedding-2`,
//! ADR-0013) or from a local Ollama server, chosen in Settings → Inference or
//! with `LISCA_EMBEDDING_PROVIDER`. The transport-free [`InferenceService`] owns
//! provider and key per host; the native runtime drives it directly.

mod embed;
mod service;

pub use embed::Provider;
pub use service::{
    ClassificationRow, InferenceFailure, InferenceHealth, InferenceService, ReferenceSetSummary,
};
