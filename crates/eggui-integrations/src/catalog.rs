use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use serde::{Deserialize, Serialize};
use tokio::{fs, io::AsyncWriteExt, sync::RwLock};
use url::{Host, Url};
use uuid::Uuid;

const DEFAULT_TIMEOUT_SECONDS: u64 = 60;
const DEFAULT_MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProviderConnection {
    pub id: String,
    pub name: String,
    pub base_url: String,
    #[serde(default)]
    pub api_key_env: Option<String>,
    #[serde(default = "default_timeout")]
    pub timeout_seconds: u64,
    #[serde(default = "default_response_limit")]
    pub max_response_bytes: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ConnectionInput {
    pub name: String,
    pub base_url: String,
    #[serde(default)]
    pub api_key_env: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ConnectionSummary {
    pub id: String,
    pub name: String,
    pub base_url: String,
    pub authentication_configured: bool,
}

impl ProviderConnection {
    pub fn from_input(input: ConnectionInput) -> Result<Self, String> {
        let connection = Self {
            id: Uuid::new_v4().to_string(),
            name: input.name.trim().to_owned(),
            base_url: normalize_base_url(&input.base_url)?,
            api_key_env: input
                .api_key_env
                .map(|name| name.trim().to_owned())
                .filter(|name| !name.is_empty()),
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
            authentication_configured: self.api_key_env.is_some(),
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
        if let Some(name) = &self.api_key_env
            && (name.len() > 128
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_'))
        {
            return Err("Secret reference must be an environment variable name using A-Z, 0-9, and underscore.".into());
        }
        Ok(())
    }

    pub fn endpoint(&self, suffix: &str) -> Result<Url, String> {
        let base =
            Url::parse(&self.base_url).map_err(|_| "Invalid provider base URL.".to_owned())?;
        base.join(suffix)
            .map_err(|_| "Invalid provider endpoint URL.".to_owned())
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

    pub async fn create(&self, input: ConnectionInput) -> Result<ConnectionSummary, String> {
        let connection = ProviderConnection::from_input(input)?;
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
        let mut connection = ProviderConnection::from_input(input)?;
        let mut connections = self.connections.write().await;
        let mut next = connections.clone();
        let Some(existing) = next.iter_mut().find(|entry| entry.id == id) else {
            return Ok(None);
        };
        connection.id = id.to_owned();
        *existing = connection.clone();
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
            api_key_env: Some("LOCAL_MODEL_KEY".into()),
        })
        .unwrap();
        let public = serde_json::to_value(connection.summary()).unwrap();
        assert_eq!(public["authentication_configured"], true);
        assert!(public.get("api_key_env").is_none());
        assert!(!public.to_string().contains("LOCAL_MODEL_KEY"));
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
                api_key_env: Some("LOCAL_API_KEY".into()),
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
}
