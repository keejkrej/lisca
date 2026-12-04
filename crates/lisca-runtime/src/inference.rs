//! Host-scoped label-free inference facade.
//!
//! The public `lisca::inference::InferenceService` owns provider and key per
//! instance. This facade holds one service per [`crate::NativeRuntime`] host, so
//! concurrent hosts never interleave provider switches and the legacy
//! process-global statics stay an implementation detail. The API key lives only
//! in the service's state. It is never included
//! in a health DTO, never serialized, and [`crate::dto::InferenceConfigV1`]
//! redacts it in `Debug`.

use std::sync::{Arc, Mutex};

use lisca::inference::{
    InferenceFailure, InferenceHealth as ServiceHealth, InferenceService, Provider,
};

use crate::{
    dto::{
        BuildReferencesRequestV1, ClassificationV1, ClassifyRequestV1, InferenceConfigV1,
        InferenceHealthV1, InferenceProviderV1, LabelCountV1, ReferenceSetV1, ReferenceSetsQueryV1,
    },
    error::RuntimeError,
};

/// Provider/key state for one host.
#[derive(Clone)]
pub struct InferenceFacade {
    state: Arc<Mutex<InferenceService>>,
}

impl InferenceFacade {
    pub fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(InferenceService::from_environment())),
        }
    }

    fn service(&self) -> Result<InferenceService, RuntimeError> {
        self.state
            .lock()
            .map_err(|_| RuntimeError::Poisoned)
            .map(|service| service.clone())
    }

    async fn run_blocking<T, F>(&self, work: F) -> Result<T, RuntimeError>
    where
        T: Send + 'static,
        F: FnOnce(InferenceService) -> Result<T, InferenceFailure> + Send + 'static,
    {
        let service = self.service()?;
        tokio::task::spawn_blocking(move || work(service))
            .await
            .map_err(|error| RuntimeError::worker(format!("inference worker failed: {error}")))?
            .map_err(|error| RuntimeError::Inference(error.message().to_string()))
    }

    pub async fn health(&self) -> Result<InferenceHealthV1, RuntimeError> {
        let service = self.service()?;
        Ok(health_dto(service.health()))
    }

    /// Update provider and/or key for this host.
    pub async fn configure(
        &self,
        config: InferenceConfigV1,
    ) -> Result<InferenceHealthV1, RuntimeError> {
        let provider = config.provider.map(protocol_provider);
        let api_key = config.api_key;
        let service = self.service()?;
        let updated = tokio::task::spawn_blocking(move || {
            let mut service = service;
            service.configure(provider, api_key.as_deref());
            service
        })
        .await
        .map_err(|error| RuntimeError::worker(format!("inference worker failed: {error}")))?;
        let health = updated.health();
        *self.state.lock().map_err(|_| RuntimeError::Poisoned)? = updated;
        Ok(health_dto(health))
    }

    pub async fn list_reference_sets(
        &self,
        query: ReferenceSetsQueryV1,
    ) -> Result<Vec<ReferenceSetV1>, RuntimeError> {
        self.run_blocking(move |service| service.list_reference_sets(&query.workspace_path))
            .await
            .map(|sets| sets.into_iter().map(reference_set_dto).collect())
    }

    pub async fn build_references(
        &self,
        request: BuildReferencesRequestV1,
    ) -> Result<ReferenceSetV1, RuntimeError> {
        self.run_blocking(move |service| {
            service.build_from_annotations(&request.workspace_path, &request.name)
        })
        .await
        .map(reference_set_dto)
    }

    pub async fn classify(
        &self,
        request: ClassifyRequestV1,
    ) -> Result<Vec<ClassificationV1>, RuntimeError> {
        let positions = request.positions.clone();
        self.run_blocking(move |service| {
            service.classify(
                &request.workspace_path,
                &request.name,
                request.limit as usize,
                &positions,
            )
        })
        .await
        .map(|rows| {
            rows.into_iter()
                .map(|row| ClassificationV1 {
                    channel: row.channel,
                    label_id: row.label_id,
                    pos: row.pos,
                    roi: row.roi,
                    support: f64::from(row.support),
                    time: row.time,
                    z: row.z,
                })
                .collect()
        })
    }
}

impl Default for InferenceFacade {
    fn default() -> Self {
        Self::new()
    }
}

fn protocol_provider(provider: InferenceProviderV1) -> Provider {
    match provider {
        InferenceProviderV1::OpenRouter => Provider::OpenRouter,
        InferenceProviderV1::Ollama => Provider::Ollama,
    }
}

fn dto_provider(provider: Provider) -> InferenceProviderV1 {
    match provider {
        Provider::OpenRouter => InferenceProviderV1::OpenRouter,
        Provider::Ollama => InferenceProviderV1::Ollama,
    }
}

fn health_dto(health: ServiceHealth) -> InferenceHealthV1 {
    InferenceHealthV1 {
        api_version: health.api_version,
        batch_size: health.batch_size,
        cache_cap: health.cache_cap,
        configured: health.configured,
        dimensions: health.dimensions,
        model_id: health.model_id,
        provider: dto_provider(health.provider),
        revision: health.revision,
    }
}

fn reference_set_dto(set: lisca::inference::ReferenceSetSummary) -> ReferenceSetV1 {
    ReferenceSetV1 {
        count: u32::try_from(set.count).unwrap_or(u32::MAX),
        encoder_id: set.encoder_id,
        labels: set
            .labels
            .into_iter()
            .map(|(label, count)| LabelCountV1 {
                count: u32::try_from(count).unwrap_or(u32::MAX),
                label,
            })
            .collect(),
        model_id: set.model_id,
        name: set.name,
        revision: set.revision,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("test runtime")
            .block_on(future)
    }

    #[test]
    fn health_reports_openrouter_configuration() {
        let facade = InferenceFacade::new();
        let health = block_on(facade.configure(InferenceConfigV1::new(
            Some(InferenceProviderV1::OpenRouter),
            Some("sk-or-v1-test".to_string()),
        )))
        .expect("health");
        assert_eq!(health.provider, InferenceProviderV1::OpenRouter);
        assert_eq!(health.model_id, "google/gemini-embedding-2");
        assert_eq!(health.revision, "v1");
        assert_eq!(health.dimensions, 768);
        assert!(health.configured);
    }

    #[test]
    fn health_reports_the_local_ollama_provider_without_a_key() {
        let facade = InferenceFacade::new();
        let health = block_on(facade.configure(InferenceConfigV1::with_provider(
            InferenceProviderV1::Ollama,
        )))
        .expect("health");
        assert_eq!(health.provider, InferenceProviderV1::Ollama);
        assert_eq!(health.model_id, "embeddinggemma-2:latest");
        assert!(health.configured);
    }

    #[test]
    fn health_never_exposes_the_api_key() {
        let facade = InferenceFacade::new();
        let health = block_on(facade.configure(InferenceConfigV1::new(
            Some(InferenceProviderV1::OpenRouter),
            Some("sk-or-v1-super-secret".to_string()),
        )))
        .expect("health");
        let value = serde_json::to_value(health).expect("health json");
        let serialized = value.to_string();
        assert!(!serialized.contains("secret"), "{serialized}");
        assert!(value.get("apiKey").is_none(), "{serialized}");
    }

    #[test]
    fn a_configured_host_does_not_touch_the_legacy_global_key() {
        // Two hosts can hold different providers without a process-global
        // switch; the second host's health is independent of the first.
        let first = InferenceFacade::new();
        let second = InferenceFacade::new();
        let first_health = block_on(first.configure(InferenceConfigV1::new(
            Some(InferenceProviderV1::OpenRouter),
            Some("first-key".to_string()),
        )))
        .expect("first health");
        let second_health = block_on(second.configure(InferenceConfigV1::with_provider(
            InferenceProviderV1::Ollama,
        )))
        .expect("second health");
        assert_eq!(first_health.provider, InferenceProviderV1::OpenRouter);
        assert_eq!(second_health.provider, InferenceProviderV1::Ollama);
    }
}
