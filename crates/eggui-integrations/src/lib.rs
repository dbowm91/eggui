//! Provider connection policy and OpenAI-compatible protocol handling.

pub mod catalog;
pub mod eggsearch;
pub mod images;
pub mod openai;
pub mod speech;
pub mod sse;

use std::{future::Future, path::Path, pin::Pin, sync::Arc};

use catalog::{ConnectionCatalog, ConnectionInput, ConnectionSummary, ProviderConnection};
use openai::{ModelDescriptor, OpenAiCompatible, ProviderError};

/// Provider protocol seam used by the run service. Implementations own their
/// bounded transport and emit only the shared, versioned event contract.
pub trait ModelBackend: Send + Sync {
    fn list_models<'a>(
        &'a self,
        connection: &'a ProviderConnection,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<ModelDescriptor>, ProviderError>> + Send + 'a>>;

    fn stream_chat(
        &self,
        connection: ProviderConnection,
        request: openai::ChatRequest,
        run_id: String,
        conversation_id: String,
    ) -> Result<tokio::sync::mpsc::Receiver<eggui_core::GenerationEvent>, ProviderError>;
}

#[derive(Clone)]
pub struct ProviderManager {
    pub catalog: ConnectionCatalog,
    pub backend: Arc<dyn ModelBackend>,
}

impl ProviderManager {
    pub async fn open(path: impl AsRef<Path>) -> Result<Self, String> {
        Ok(Self {
            catalog: ConnectionCatalog::open(path.as_ref().to_path_buf()).await?,
            backend: Arc::new(OpenAiCompatible::default()),
        })
    }

    pub async fn list(&self) -> Vec<ConnectionSummary> {
        self.catalog.list().await
    }

    pub async fn create(&self, input: ConnectionInput) -> Result<ConnectionSummary, String> {
        self.catalog.create(input).await
    }

    pub async fn update(
        &self,
        id: &str,
        input: ConnectionInput,
    ) -> Result<Option<ConnectionSummary>, String> {
        self.catalog.update(id, input).await
    }

    pub async fn delete(&self, id: &str) -> Result<bool, String> {
        self.catalog.delete(id).await
    }

    pub async fn connection(&self, id: &str) -> Option<ProviderConnection> {
        self.catalog.get(id).await
    }

    pub async fn models(&self, id: &str) -> Result<Vec<ModelDescriptor>, ProviderError> {
        let connection = self
            .catalog
            .get(id)
            .await
            .ok_or(ProviderError::InvalidProfile)?;
        self.backend.list_models(&connection).await
    }

    pub async fn test_connection(&self, id: &str) -> Result<usize, ProviderError> {
        self.models(id).await.map(|models| models.len())
    }
}
