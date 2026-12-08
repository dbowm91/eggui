use std::{
    fmt,
    path::{Path, PathBuf},
    sync::Arc,
};

use serde::{Deserialize, Serialize};
use tokio::{fs, io::AsyncWriteExt, sync::RwLock};
use url::{Host, Url};
use uuid::Uuid;

const DEFAULT_TIMEOUT_SECONDS: u64 = 60;
const DEFAULT_MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProviderConnection {
    pub id: String,
    pub name: String,
    pub base_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub models_url: Option<String>,
    #[serde(default)]
    pub api_key_env: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    /// When true, chat requests send `x-opencode-session` set to the conversation id.
    /// Model discovery never sends that header. The flag is not inferred from the hostname.
    #[serde(default)]
    pub send_opencode_session: bool,
    #[serde(default = "default_timeout")]
    pub timeout_seconds: u64,
    #[serde(default = "default_response_limit")]
    pub max_response_bytes: usize,
}

impl fmt::Debug for ProviderConnection {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ProviderConnection")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("base_url", &self.base_url)
            .field("models_url", &self.models_url)
            .field("api_key_env", &self.api_key_env)
            .field("api_key", &self.api_key.as_ref().map(|_| "[REDACTED]"))
            .field("send_opencode_session", &self.send_opencode_session)
            .field("timeout_seconds", &self.timeout_seconds)
            .field("max_response_bytes", &self.max_response_bytes)
            .finish()
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ConnectionInput {
    pub name: String,
    pub base_url: String,
    #[serde(default)]
    pub models_url: Option<String>,
    #[serde(default)]
    pub api_key_env: Option<String>,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub clear_credentials: bool,
    #[serde(default)]
    pub clear_models_url: bool,
    /// `None` leaves the stored flag unchanged on update and defaults to false on create.
    #[serde(default)]
    pub send_opencode_session: Option<bool>,
}

impl fmt::Debug for ConnectionInput {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ConnectionInput")
            .field("name", &self.name)
            .field("base_url", &self.base_url)
            .field("models_url", &self.models_url)
            .field("api_key_env", &self.api_key_env)
            .field("api_key", &self.api_key.as_ref().map(|_| "[REDACTED]"))
            .field("clear_credentials", &self.clear_credentials)
            .field("clear_models_url", &self.clear_models_url)
            .field("send_opencode_session", &self.send_opencode_session)
            .finish()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ConnectionSummary {
    pub id: String,
    pub name: String,
    pub base_url: String,
    pub models_url: Option<String>,
    pub authentication_configured: bool,
    pub send_opencode_session: bool,
}

impl ProviderConnection {
    pub fn from_input(input: ConnectionInput) -> Result<Self, String> {
        let connection = Self {
            id: Uuid::new_v4().to_string(),
            name: input.name.trim().to_owned(),
            base_url: normalize_base_url(&input.base_url)?,
            models_url: input
                .models_url
                .map(|value| normalize_models_url(&value))
                .transpose()?,
            api_key_env: input
                .api_key_env
                .map(|name| name.trim().to_owned())
                .filter(|name| !name.is_empty()),
            api_key: normalize_api_key(input.api_key)?,
            send_opencode_session: input.send_opencode_session.unwrap_or(false),
            timeout_seconds: DEFAULT_TIMEOUT_SECONDS,
            max_response_bytes: DEFAULT_MAX_RESPONSE_BYTES,
        };
        connection.validate()?;
        Ok(connection)
    }

    pub fn summary(&self) -> ConnectionSummary {
        ConnectionSummary {
            id: self.id.clone(),
            name: self.name.clone(),
            base_url: self.base_url.clone(),
            models_url: self.models_url.clone(),
            authentication_configured: self.api_key_env.is_some() || self.api_key.is_some(),
            send_opencode_session: self.send_opencode_session,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.name.is_empty() || self.name.len() > 80 {
            return Err("Connection name must be between 1 and 80 bytes.".into());
        }
        if self.timeout_seconds == 0 || self.timeout_seconds > 300 {
            return Err("Timeout must be between 1 and 300 seconds.".into());
        }
        if !(1024..=16 * 1024 * 1024).contains(&self.max_response_bytes) {
            return Err("Response limit must be between 1 KiB and 16 MiB.".into());
        }
        normalize_base_url(&self.base_url)?;
        if let Some(models_url) = &self.models_url {
            normalize_models_url(models_url)?;
        }
        if let Some(name) = &self.api_key_env
            && (name.len() > 128
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_'))
        {
            return Err("Secret reference must be an environment variable name using A-Z, 0-9, and underscore.".into());
        }
        if let Some(api_key) = &self.api_key {
            validate_api_key(api_key)?;
        }
        if self.api_key.is_some() && self.api_key_env.is_some() {
            return Err("Use either a saved API key or an environment variable, not both.".into());
        }
        Ok(())
    }

    pub fn endpoint(&self, suffix: &str) -> Result<Url, String> {
        let base =
            Url::parse(&self.base_url).map_err(|_| "Invalid provider base URL.".to_owned())?;
        base.join(suffix)
            .map_err(|_| "Invalid provider endpoint URL.".to_owned())
    }

    pub fn models_endpoint(&self) -> Result<Url, String> {
        match &self.models_url {
            Some(url) => Url::parse(url).map_err(|_| "Invalid model discovery URL.".to_owned()),
            None => self.endpoint("models"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ConnectionCatalog {
    path: PathBuf,
    connections: Arc<RwLock<Vec<ProviderConnection>>>,
}

#[derive(Debug, Serialize, Deserialize)]
struct CatalogFile {
    #[serde(default = "catalog_version")]
    version: u32,
    #[serde(default)]
    connections: Vec<ProviderConnection>,
}

impl Default for CatalogFile {
    fn default() -> Self {
        Self {
            version: catalog_version(),
            connections: Vec::new(),
        }
    }
}

impl ConnectionCatalog {
    pub async fn open(path: impl Into<PathBuf>) -> Result<Self, String> {
        let path = path.into();
        if let Some(parent) = path.parent() {
            ensure_private_directory(parent)
                .await
                .map_err(|_| "Cannot prepare private provider settings directory.".to_owned())?;
        }
        let contents = match fs::read_to_string(&path).await {
            Ok(contents) => {
                set_private_file_permissions(&path)
                    .await
                    .map_err(|_| "Cannot secure provider settings file.".to_owned())?;
                contents
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(_) => return Err("Cannot read provider settings file.".into()),
        };
        let parsed = if contents.is_empty() {
            CatalogFile::default()
        } else {
            toml::from_str::<CatalogFile>(&contents)
                .map_err(|_| "Provider settings file is invalid.".to_owned())?
        };
        if parsed.version != 1 {
            return Err("Unsupported provider settings version.".into());
        }
        for connection in &parsed.connections {
            connection.validate()?;
        }
        Ok(Self {
            path,
            connections: Arc::new(RwLock::new(parsed.connections)),
        })
    }

    pub async fn list(&self) -> Vec<ConnectionSummary> {
        self.connections
            .read()
            .await
            .iter()
            .map(ProviderConnection::summary)
            .collect()
    }

    pub async fn get(&self, id: &str) -> Option<ProviderConnection> {
        self.connections
            .read()
            .await
            .iter()
            .find(|entry| entry.id == id)
            .cloned()
    }

    pub fn prepare_create(input: ConnectionInput) -> Result<ProviderConnection, String> {
        if input.clear_models_url {
            return Err("Cannot clear a model discovery URL when creating a connection.".into());
        }
        ProviderConnection::from_input(input)
    }

    /// Prepares an update without persisting it, for callers that must durably
    /// journal the complete target before changing the catalog.
    pub async fn prepare_update(
        &self,
        id: &str,
        input: ConnectionInput,
    ) -> Result<Option<ProviderConnection>, String> {
        let connections = self.connections.read().await;
        let Some(existing) = connections.iter().find(|entry| entry.id == id) else {
            return Ok(None);
        };
        prepare_updated_connection(existing, id, input).map(Some)
    }

    /// Idempotently inserts or replaces the fully prepared connection with this
    /// stable id. Validation and persistence complete before memory is changed.
    pub async fn upsert_by_id(&self, connection: ProviderConnection) -> Result<(), String> {
        connection.validate()?;
        if connection.id.trim().is_empty()
            || connection.id.len() > 128
            || connection.id.chars().any(char::is_control)
        {
            return Err("Connection id is invalid.".into());
        }
        let mut connections = self.connections.write().await;
        let matches = connections
            .iter()
            .filter(|entry| entry.id == connection.id)
            .count();
        if matches > 1 {
            return Err("Provider catalog contains duplicate connection ids.".into());
        }
        let mut next = connections.clone();
        if let Some(existing) = next.iter_mut().find(|entry| entry.id == connection.id) {
            *existing = connection;
        } else {
            next.push(connection);
        }
        self.persist(&next).await?;
        *connections = next;
        Ok(())
    }

    pub async fn create(&self, input: ConnectionInput) -> Result<ConnectionSummary, String> {
        let connection = Self::prepare_create(input)?;
        let mut connections = self.connections.write().await;
        let mut next = connections.clone();
        next.push(connection.clone());
        self.persist(&next).await?;
        *connections = next;
        Ok(connection.summary())
    }

    pub async fn update(
        &self,
        id: &str,
        input: ConnectionInput,
    ) -> Result<Option<ConnectionSummary>, String> {
        let mut connections = self.connections.write().await;
        let Some(existing) = connections.iter().find(|entry| entry.id == id).cloned() else {
            return Ok(None);
        };
        let connection = prepare_updated_connection(&existing, id, input)?;
        let mut next = connections.clone();
        let target = next
            .iter_mut()
            .find(|entry| entry.id == id)
            .ok_or_else(|| "Provider catalog changed while updating a connection.".to_owned())?;
        *target = connection.clone();
        self.persist(&next).await?;
        *connections = next;
        Ok(Some(connection.summary()))
    }

    pub async fn delete(&self, id: &str) -> Result<bool, String> {
        let mut connections = self.connections.write().await;
        let mut next = connections.clone();
        let old_len = next.len();
        next.retain(|entry| entry.id != id);
        if next.len() == old_len {
            return Ok(false);
        }
        self.persist(&next).await?;
        *connections = next;
        Ok(true)
    }

    async fn persist(&self, connections: &[ProviderConnection]) -> Result<(), String> {
        let Some(parent) = self.path.parent() else {
            return Err("Invalid provider settings path.".into());
        };
        ensure_private_directory(parent)
            .await
            .map_err(|_| "Cannot prepare private provider settings directory.".to_owned())?;
        let contents = toml::to_string(&CatalogFile {
            version: 1,
            connections: connections.to_vec(),
        })
        .map_err(|_| "Cannot serialize provider settings.".to_owned())?;
        let temporary = self.path.with_extension(format!("{}.tmp", Uuid::new_v4()));
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            options.mode(0o600);
        }
        let mut file = options
            .open(&temporary)
            .await
            .map_err(|_| "Cannot create private provider settings file.".to_owned())?;
        if file.write_all(contents.as_bytes()).await.is_err() {
            let _ = fs::remove_file(&temporary).await;
            return Err("Cannot write provider settings.".into());
        }
        file.sync_all()
            .await
            .map_err(|_| "Cannot flush provider settings.".to_owned())?;
        drop(file);
        fs::rename(&temporary, &self.path)
            .await
            .map_err(|_| "Cannot atomically replace provider settings.".to_owned())?;
        Ok(())
    }
}

fn prepare_updated_connection(
    existing: &ProviderConnection,
    id: &str,
    input: ConnectionInput,
) -> Result<ProviderConnection, String> {
    let mut connection = ProviderConnection::from_input(input.clone())?;
    connection.id = id.to_owned();
    if input.clear_models_url {
        if input.models_url.is_some() {
            return Err("Clear the model discovery URL or provide a replacement, not both.".into());
        }
        connection.models_url = None;
    } else if connection.models_url.is_none() {
        connection.models_url = existing.models_url.clone();
    }
    if input.send_opencode_session.is_none() {
        connection.send_opencode_session = existing.send_opencode_session;
    }
    if input.clear_credentials {
        if input.api_key.is_some() || input.api_key_env.is_some() {
            return Err("Clear credentials or provide a replacement, not both.".into());
        }
    } else if connection.api_key.is_none() && connection.api_key_env.is_none() {
        connection.api_key = existing.api_key.clone();
        connection.api_key_env = existing.api_key_env.clone();
    }
    connection.validate()?;
    Ok(connection)
}

fn normalize_api_key(value: Option<String>) -> Result<Option<String>, String> {
    let value = value
        .map(|key| key.trim().to_owned())
        .filter(|key| !key.is_empty());
    if let Some(key) = &value {
        validate_api_key(key)?;
    }
    Ok(value)
}

fn validate_api_key(value: &str) -> Result<(), String> {
    if value.len() > 4096 || value.chars().any(char::is_control) {
        return Err("API key must be at most 4096 bytes and contain no control characters.".into());
    }
    Ok(())
}

pub fn normalize_base_url(raw: &str) -> Result<String, String> {
    if raw.len() > 2048 {
        return Err("Provider URL is too long.".into());
    }
    let mut url = Url::parse(raw.trim()).map_err(|_| "Enter a valid provider URL.".to_owned())?;
    if !matches!(url.scheme(), "http" | "https")
        || url.username() != ""
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(
            "Provider URL must use HTTP(S) without embedded credentials, query, or fragment."
                .into(),
        );
    }
    if url.scheme() == "http" && !is_loopback_host(&url) {
        return Err("Cleartext HTTP is allowed only for loopback model servers.".into());
    }
    let path = url.path().trim_end_matches('/').to_owned();
    url.set_path(&format!("{path}/"));
    Ok(url.to_string())
}

fn normalize_models_url(raw: &str) -> Result<String, String> {
    if raw.len() > 2048 {
        return Err("Model discovery URL is too long.".into());
    }
    let url =
        Url::parse(raw.trim()).map_err(|_| "Enter a valid model discovery URL.".to_owned())?;
    if !matches!(url.scheme(), "http" | "https")
        || url.username() != ""
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("Model discovery URL must use HTTP(S) without embedded credentials, query, or fragment.".into());
    }
    if url.scheme() == "http" && !is_loopback_host(&url) {
        return Err("Cleartext HTTP is allowed only for loopback model servers.".into());
    }
    Ok(url.to_string())
}

fn is_loopback_host(url: &Url) -> bool {
    match url.host() {
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        Some(Host::Domain(host)) => host.eq_ignore_ascii_case("localhost"),
        None => false,
    }
}

async fn ensure_private_directory(path: &Path) -> std::io::Result<()> {
    fs::create_dir_all(path).await?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).await?;
    }
    Ok(())
}

async fn set_private_file_permissions(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).await?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

fn default_timeout() -> u64 {
    DEFAULT_TIMEOUT_SECONDS
}
fn default_response_limit() -> usize {
    DEFAULT_MAX_RESPONSE_BYTES
}
fn catalog_version() -> u32 {
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_or_loopback_http_profiles_are_accepted() {
        assert!(normalize_base_url("http://127.0.0.1:1234/v1").is_ok());
        assert!(normalize_base_url("http://[::1]:1234/v1").is_ok());
        assert!(normalize_base_url("http://localhost:1234/v1").is_ok());
        assert!(normalize_base_url("https://api.example/v1").is_ok());
        assert!(normalize_base_url("http://api.example/v1").is_err());
        assert!(normalize_base_url("https://user:secret@api.example/v1").is_err());
        assert!(normalize_base_url("https://api.example/v1?key=secret").is_err());
    }

    #[test]
    fn public_projection_never_contains_secret_reference() {
        let connection = ProviderConnection::from_input(ConnectionInput {
            name: "private test".into(),
            base_url: "http://127.0.0.1:1234/v1".into(),
            models_url: None,
            api_key_env: Some("LOCAL_MODEL_KEY".into()),
            api_key: None,
            clear_credentials: false,
            clear_models_url: false,
            send_opencode_session: None,
        })
        .unwrap();
        let public = serde_json::to_value(connection.summary()).unwrap();
        assert_eq!(public["authentication_configured"], true);
        assert!(public.get("api_key_env").is_none());
        assert!(!public.to_string().contains("LOCAL_MODEL_KEY"));
    }

    #[tokio::test]
    async fn prepared_connection_upsert_preserves_stable_id_and_validates_before_mutation() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("providers.toml");
        let catalog = ConnectionCatalog::open(&path).await.unwrap();
        let prepared = ConnectionCatalog::prepare_create(ConnectionInput {
            name: "Prepared provider".into(),
            base_url: "http://127.0.0.1:9988/v1".into(),
            models_url: None,
            api_key_env: None,
            api_key: Some("sk-prepared-test-key".into()),
            clear_credentials: false,
            clear_models_url: false,
            send_opencode_session: Some(true),
        })
        .unwrap();
        let stable_id = prepared.id.clone();
        catalog.upsert_by_id(prepared.clone()).await.unwrap();

        let mut replacement = prepared;
        replacement.name = "Prepared provider updated".into();
        catalog.upsert_by_id(replacement.clone()).await.unwrap();

        assert_eq!(replacement.id, stable_id);
        assert_eq!(catalog.list().await.len(), 1);
        assert_eq!(catalog.get(&stable_id).await, Some(replacement.clone()));
        assert_eq!(
            ConnectionCatalog::open(&path)
                .await
                .unwrap()
                .get(&stable_id)
                .await,
            Some(replacement.clone())
        );

        let mut invalid = replacement.clone();
        invalid.name.clear();
        assert!(catalog.upsert_by_id(invalid).await.is_err());
        assert_eq!(catalog.get(&stable_id).await, Some(replacement));
    }

    #[tokio::test]
    async fn catalog_round_trips_private_connection_settings() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("providers.toml");
        let catalog = ConnectionCatalog::open(&path).await.unwrap();
        let connection = catalog
            .create(ConnectionInput {
                name: "Local model".into(),
                base_url: "http://127.0.0.1:9988/v1".into(),
                models_url: None,
                api_key_env: Some("LOCAL_API_KEY".into()),
                api_key: None,
                clear_credentials: false,
                clear_models_url: false,
                send_opencode_session: None,
            })
            .await
            .unwrap();
        assert!(connection.authentication_configured);
        assert_eq!(catalog.list().await.len(), 1);
        let reopened = ConnectionCatalog::open(&path).await.unwrap();
        assert_eq!(reopened.list().await, vec![connection]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
    }

    #[test]
    fn model_discovery_url_uses_the_provider_url_policy() {
        for url in [
            "http://api.example/v1/models",
            "https://user:secret@api.example/models",
            "https://api.example/models?key=secret",
            "https://api.example/models#fragment",
        ] {
            assert!(normalize_models_url(url).is_err(), "{url}");
            assert!(
                ProviderConnection::from_input(ConnectionInput {
                    name: "Bad".into(),
                    base_url: "https://api.example/v1".into(),
                    models_url: Some(url.into()),
                    api_key_env: None,
                    api_key: None,
                    clear_credentials: false,
                    clear_models_url: false,
                    send_opencode_session: None,
                })
                .is_err(),
                "{url}"
            );
        }
        assert!(normalize_models_url("https://opencode.ai/inference/go/v1/models").is_ok());
        assert!(normalize_models_url("http://127.0.0.1:9/models").is_ok());
        let connection = ProviderConnection::from_input(ConnectionInput {
            name: "Split".into(),
            base_url: "http://127.0.0.1:8/v1".into(),
            models_url: Some("http://127.0.0.1:9/catalog/models".into()),
            api_key_env: None,
            api_key: None,
            clear_credentials: false,
            clear_models_url: false,
            send_opencode_session: None,
        })
        .unwrap();
        assert_eq!(
            connection.models_endpoint().unwrap().as_str(),
            "http://127.0.0.1:9/catalog/models"
        );
        assert_eq!(
            connection.endpoint("chat/completions").unwrap().path(),
            "/v1/chat/completions"
        );
    }

    #[tokio::test]
    async fn legacy_catalog_defaults_session_header_off() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("providers.toml");
        fs::write(
            &path,
            r#"
version = 1

[[connections]]
id = "old-connection"
name = "Old"
base_url = "http://127.0.0.1:9/v1/"
api_key = "sk-legacy-secret-value"
timeout_seconds = 60
max_response_bytes = 2097152
"#,
        )
        .await
        .unwrap();
        let catalog = ConnectionCatalog::open(&path).await.unwrap();
        let connection = catalog.get("old-connection").await.unwrap();
        assert!(!connection.send_opencode_session);
        assert!(connection.models_url.is_none());
        let public = serde_json::to_string(&connection.summary()).unwrap();
        assert!(!public.contains("sk-legacy-secret-value"));
        assert!(public.contains("\"send_opencode_session\":false"));
        let debug = format!("{connection:?}");
        assert!(!debug.contains("sk-legacy-secret-value"));
        assert!(debug.contains("[REDACTED]"));
    }

    #[tokio::test]
    async fn models_url_and_session_flag_round_trip_without_leaking_the_key() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("providers.toml");
        let catalog = ConnectionCatalog::open(&path).await.unwrap();
        let created = catalog
            .create(ConnectionInput {
                name: "Go".into(),
                base_url: "https://opencode.ai/inference/go/openai/v1".into(),
                models_url: Some("https://opencode.ai/inference/go/v1/models".into()),
                api_key_env: None,
                api_key: Some("sk-go-test-key".into()),
                clear_credentials: false,
                clear_models_url: false,
                send_opencode_session: Some(true),
            })
            .await
            .unwrap();
        assert!(created.send_opencode_session);
        assert_eq!(
            created.models_url.as_deref(),
            Some("https://opencode.ai/inference/go/v1/models")
        );
        let reopened = ConnectionCatalog::open(&path).await.unwrap();
        let stored = reopened.get(&created.id).await.unwrap();
        assert_eq!(stored.api_key.as_deref(), Some("sk-go-test-key"));
        assert!(stored.send_opencode_session);
        let preserved = reopened
            .update(
                &created.id,
                ConnectionInput {
                    name: "Go".into(),
                    base_url: "https://opencode.ai/inference/go/openai/v1".into(),
                    models_url: None,
                    api_key_env: None,
                    api_key: None,
                    clear_credentials: false,
                    clear_models_url: false,
                    send_opencode_session: None,
                },
            )
            .await
            .unwrap()
            .unwrap();
        assert!(preserved.send_opencode_session);
        assert!(preserved.authentication_configured);
        assert_eq!(
            preserved.models_url.as_deref(),
            Some("https://opencode.ai/inference/go/v1/models")
        );
        let cleared = reopened
            .update(
                &created.id,
                ConnectionInput {
                    name: "Go".into(),
                    base_url: "https://opencode.ai/inference/go/openai/v1".into(),
                    models_url: None,
                    api_key_env: None,
                    api_key: None,
                    clear_credentials: false,
                    clear_models_url: true,
                    send_opencode_session: Some(false),
                },
            )
            .await
            .unwrap()
            .unwrap();
        assert!(!cleared.send_opencode_session);
        assert!(cleared.models_url.is_none());
        let public = serde_json::to_string(&cleared).unwrap();
        assert!(!public.contains("sk-go-test-key"));
        let debug = format!("{:?}", reopened.get(&created.id).await.unwrap());
        assert!(!debug.contains("sk-go-test-key"));
        assert!(debug.contains("[REDACTED]"));
    }
}
