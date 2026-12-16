//! Loopback MCP Apps plugin host (In-chat UI M004).
//!
//! This module owns four things:
//!
//! 1. `plugins.toml` — a private (0600) list of explicitly enabled loopback MCP
//!    servers, separate from `providers.toml`.
//! 2. A thin MCP Streamable HTTP client. **Transport decision:** the milestone
//!    permits `rmcp` only if its transport accepts the hardened `reqwest`
//!    builder. It does not guarantee redirect refusal, decompression refusal,
//!    response caps, or the MCP Apps extension capability, so this module
//!    implements the bounded request/response subset directly on the same
//!    hardened `reqwest` pattern used by the provider client (redirects
//!    disabled, every decompression codec disabled, 10 s request timeout, 5 s
//!    connect timeout, explicit body caps, loopback-only pinning). It is not a
//!    general MCP transport: it opens no SSE worker, keeps no long-lived
//!    connection, and only performs the four calls this host needs.
//! 3. An in-memory registry keyed by plugin id with typed error classes. The
//!    browser never receives a plugin URL credential and never talks to a
//!    plugin; every call goes through the server.
//! 4. The same-origin `/api/v1/plugins` routes, the opaque UI-resource cache,
//!    and the short-lived sandbox session creation.
//!
//! Nothing in this module logs tool arguments, tool results, plugin HTML, or
//! credentials. Logs carry plugin id, tool name, duration, and outcome class.

use std::{
    collections::{HashMap, HashSet},
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use axum::{
    Json,
    extract::Path as AxumPath,
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use eggui_core::WidgetCspDomains;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use url::{Host, Url};

use crate::{AppState, store_error};

pub const MAX_PLUGIN_CALLS_PER_RUN: u32 = 2;
const MAX_PLUGINS: usize = 8;
const MAX_TOOLS_PER_PLUGIN: usize = 64;
const MAX_RESOURCES_PER_PLUGIN: usize = 32;
const MAX_TOOL_SCHEMA_BYTES: usize = 128 * 1024;
const MAX_UI_RESOURCE_BYTES: usize = 512 * 1024;
const MAX_TOOL_CONTENT_BYTES: usize = 64 * 1024;
const MAX_STRUCTURED_BYTES: usize = 256 * 1024;
pub(crate) const MAX_ARGUMENT_BYTES: usize = 64 * 1024;
const MAX_DESCRIPTION_CHARS: usize = 2_048;
const MAX_DOMAIN_CHARS: usize = 255;
const MAX_CSP_DOMAINS: usize = 8;
const MAX_PERMISSIONS: usize = 8;
const MAX_CACHED_RESOURCES: usize = 16;
/// A cached UI resource is trusted for ten minutes. After that it is a miss and
/// is refetched, so a plugin update is visible without a server restart. The
/// cache stays in memory only and is never persisted or exported.
pub const RESOURCE_CACHE_TTL_MS: i64 = 10 * 60 * 1000;
const MAX_NAMESPACED_TOOL_NAME: usize = 128;
const MCP_TIMEOUT: Duration = Duration::from_secs(10);
const MCP_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const DISCOVERY_TIMEOUT: Duration = Duration::from_secs(20);
const RUN_DISCOVERY_TIMEOUT: Duration = Duration::from_secs(5);
const DISCOVERY_BODY_CAP: usize = 2 * 1024 * 1024;
const CALL_BODY_CAP: usize = 1024 * 1024;
const MCP_PROTOCOL_VERSION: &str = "2026-01-26";
const UI_EXTENSION: &str = "io.modelcontextprotocol/ui";
pub const UI_MIME: &str = "text/html;profile=mcp-app";
pub(crate) const MODEL_TOOL_PREFIX: &str = "plugin__";
/// v1 allows clipboard access only. Camera, microphone, and geolocation are
/// explicitly out of scope; any other declared permission is dropped.
const ALLOWED_PERMISSIONS: [&str; 2] = ["clipboardWrite", "clipboardRead"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginError {
    NotFound,
    DuplicateId,
    TooManyPlugins,
    Disabled,
    NotConnected,
    InvalidConfig(&'static str),
    Timeout,
    Transport,
    Redirected,
    Http(u16),
    ResponseTooLarge,
    Malformed(&'static str),
    Protocol(&'static str),
    Rpc,
    ToolNotFound,
    Visibility,
    ArgumentsTooLarge,
    ResultTooLarge,
    SandboxUnavailable,
    /// The session budget is full and no abandoned `Awaiting` load may be
    /// evicted. Retryable; the UI waits `retry_after_ms` and tries once more.
    SandboxBusy {
        retry_after_ms: u64,
    },
}

impl PluginError {
    /// Stable, non-sensitive class used by the API and by logs.
    pub fn class(&self) -> &'static str {
        match self {
            Self::NotFound => "not_found",
            Self::DuplicateId => "duplicate_id",
            Self::TooManyPlugins => "too_many_plugins",
            Self::Disabled => "disabled",
            Self::NotConnected => "not_connected",
            Self::InvalidConfig(_) => "invalid_config",
            Self::Timeout => "timeout",
            Self::Transport => "transport",
            Self::Redirected => "redirected",
            Self::Http(_) => "http_status",
            Self::ResponseTooLarge => "response_too_large",
            Self::Malformed(_) => "malformed_response",
            Self::Protocol(_) => "protocol_unsupported",
            Self::Rpc => "rpc_error",
            Self::ToolNotFound => "tool_not_found",
            Self::Visibility => "visibility_denied",
            Self::ArgumentsTooLarge => "arguments_too_large",
            Self::ResultTooLarge => "result_too_large",
            Self::SandboxUnavailable => "sandbox_unavailable",
            Self::SandboxBusy { .. } => "sandbox_busy",
        }
    }

    /// Short owner-facing message. Never includes plugin HTML or arguments.
    pub fn message(&self) -> String {
        match self {
            Self::NotFound => "That plugin is not configured.".into(),
            Self::DuplicateId => "A plugin with that id already exists.".into(),
            Self::TooManyPlugins => "At most eight plugins can be configured.".into(),
            Self::Disabled => "That plugin is disabled.".into(),
            Self::NotConnected => "That plugin is not connected.".into(),
            Self::InvalidConfig(reason) => format!("Invalid plugin configuration: {reason}."),
            Self::Timeout => "The plugin did not respond in time.".into(),
            Self::Transport => "EggUI could not connect to the plugin.".into(),
            Self::Redirected => {
                "The plugin redirected a request; redirects are not followed.".into()
            }
            Self::Http(status) => format!("The plugin returned HTTP {status}."),
            Self::ResponseTooLarge => "The plugin response exceeded its size limit.".into(),
            Self::Malformed(_) => "The plugin returned a malformed MCP response.".into(),
            Self::Protocol(_) => "The plugin does not support a compatible MCP surface.".into(),
            Self::Rpc => "The plugin returned an MCP error.".into(),
            Self::ToolNotFound => "That plugin tool does not exist.".into(),
            Self::Visibility => "That tool is not available from this source.".into(),
            Self::ArgumentsTooLarge => "The tool arguments exceeded the 64 KiB limit.".into(),
            Self::ResultTooLarge => "The tool result exceeded the plugin size limit.".into(),
            Self::SandboxUnavailable => "The widget sandbox is not available.".into(),
            Self::SandboxBusy { .. } => "The widget sandbox is busy. Retry in a moment.".into(),
        }
    }

    pub fn status(&self) -> StatusCode {
        match self {
            Self::NotFound | Self::ToolNotFound => StatusCode::NOT_FOUND,
            Self::DuplicateId | Self::TooManyPlugins | Self::InvalidConfig(_) => {
                StatusCode::BAD_REQUEST
            }
            Self::Disabled | Self::Visibility => StatusCode::FORBIDDEN,
            Self::NotConnected | Self::SandboxUnavailable => StatusCode::SERVICE_UNAVAILABLE,
            Self::SandboxBusy { .. } => StatusCode::TOO_MANY_REQUESTS,
            Self::Timeout => StatusCode::GATEWAY_TIMEOUT,
            Self::ArgumentsTooLarge | Self::ResultTooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            _ => StatusCode::BAD_GATEWAY,
        }
    }

    /// Extra JSON members for typed errors that carry a retry hint.
    pub fn retry_after_ms(&self) -> Option<u64> {
        match self {
            Self::SandboxBusy { retry_after_ms } => Some(*retry_after_ms),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------
// Configuration
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
struct PluginsFile {
    #[serde(default)]
    plugin: Vec<PluginEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct PluginEntry {
    id: String,
    name: String,
    url: String,
    #[serde(default)]
    enabled: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PluginSummary {
    pub id: String,
    pub name: String,
    pub url: String,
    pub enabled: bool,
    pub connected: bool,
    pub tool_count: usize,
    pub last_error_class: Option<String>,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

fn validate_plugin_id(id: &str) -> Result<(), PluginError> {
    let valid = !id.is_empty()
        && id.len() <= 64
        && id.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_'
        });
    if valid {
        Ok(())
    } else {
        Err(PluginError::InvalidConfig(
            "id must be 1-64 lowercase letters, digits, '-' or '_'",
        ))
    }
}

fn validate_plugin_name(name: &str) -> Result<(), PluginError> {
    let trimmed = name.trim();
    if trimmed.is_empty() || name.chars().count() > 80 || name.chars().any(char::is_control) {
        return Err(PluginError::InvalidConfig(
            "name must be 1-80 printable characters",
        ));
    }
    Ok(())
}

fn validate_plugin_url(raw: &str) -> Result<Url, PluginError> {
    if raw.len() > 2_048 {
        return Err(PluginError::InvalidConfig("url is too long"));
    }
    let url = Url::parse(raw).map_err(|_| PluginError::InvalidConfig("url is not valid"))?;
    if url.scheme() != "http" {
        return Err(PluginError::InvalidConfig(
            "url must use plain http on loopback",
        ));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(PluginError::InvalidConfig(
            "url must not contain credentials",
        ));
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err(PluginError::InvalidConfig(
            "url must not contain a query or fragment",
        ));
    }
    if url.port().is_none() {
        return Err(PluginError::InvalidConfig("url must name an explicit port"));
    }
    match url.host() {
        Some(Host::Ipv4(address)) if address.is_loopback() => {}
        Some(Host::Ipv6(address)) if address.is_loopback() => {}
        Some(Host::Domain(domain)) if domain.eq_ignore_ascii_case("localhost") => {}
        _ => {
            return Err(PluginError::InvalidConfig(
                "url host must be 127.0.0.1, ::1, or localhost",
            ));
        }
    }
    Ok(url)
}

fn write_private_config(path: &Path, entries: &[PluginEntry]) -> Result<(), PluginError> {
    let file = PluginsFile {
        plugin: entries.to_vec(),
    };
    let encoded = toml::to_string_pretty(&file)
        .map_err(|_| PluginError::InvalidConfig("cannot encode plugins.toml"))?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|_| PluginError::InvalidConfig("cannot prepare the config directory"))?;
    }
    let temporary = path.with_extension("toml.tmp");
    std::fs::write(&temporary, encoded.as_bytes())
        .map_err(|_| PluginError::InvalidConfig("cannot write plugins.toml"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&temporary, std::fs::Permissions::from_mode(0o600))
            .map_err(|_| PluginError::InvalidConfig("cannot secure plugins.toml"))?;
    }
    std::fs::rename(&temporary, path)
        .map_err(|_| PluginError::InvalidConfig("cannot replace plugins.toml"))?;
    Ok(())
}

fn read_config(path: &Path) -> Result<Vec<PluginEntry>, String> {
    let raw = match std::fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
    };
    // Match `providers.toml`: a hand-created file is tightened on load so a
    // plugin list is never world-readable.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
            .map_err(|_| format!("cannot secure {}", path.display()))?;
    }
    let file: PluginsFile =
        toml::from_str(&raw).map_err(|error| format!("invalid {}: {error}", path.display()))?;
    if file.plugin.len() > MAX_PLUGINS {
        return Err(format!(
            "invalid {}: at most {MAX_PLUGINS} plugins can be configured",
            path.display()
        ));
    }
    let mut seen = HashSet::new();
    for entry in &file.plugin {
        validate_plugin_id(&entry.id)
            .and_then(|_| validate_plugin_name(&entry.name))
            .and_then(|_| validate_plugin_url(&entry.url).map(|_| ()))
            .map_err(|error| format!("invalid {}: {}", path.display(), error.message()))?;
        if !seen.insert(entry.id.clone()) {
            return Err(format!(
                "invalid {}: duplicate plugin id {}",
                path.display(),
                entry.id
            ));
        }
    }
    Ok(file.plugin)
}

// ---------------------------------------------------------------------------
// UI metadata and discovery shapes
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolVisibility {
    pub model: bool,
    pub app: bool,
}

impl ToolVisibility {
    fn both() -> Self {
        Self {
            model: true,
            app: true,
        }
    }

    fn labels(self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.model {
            out.push("model");
        }
        if self.app {
            out.push("app");
        }
        out
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct UiMeta {
    /// Opaque, server-issued id for `GET /api/v1/plugins/{id}/ui/{resource}`.
    pub resource_id: String,
    pub resource_uri: String,
    /// True when the tool named this URI in `_meta.ui.resourceUri` but
    /// `resources/list` did not include it. The id is then synthetic and the
    /// document is read through `resources/read` on first use.
    pub declared_only: bool,
    pub visibility: ToolVisibility,
    pub csp: WidgetCspDomains,
    pub permissions: Vec<String>,
    pub prefers_border: Option<bool>,
    pub domain: Option<String>,
}

/// One advertised model tool together with its owning plugin label.
#[derive(Debug, Clone)]
pub struct ModelTool {
    pub plugin_id: String,
    pub plugin_name: String,
    pub tool: DiscoveredTool,
}

/// MCP tool safety hints. Advisory only: a missing or malformed annotation is
/// `None` and never a discovery error.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolAnnotations {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read_only_hint: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub destructive_hint: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub idempotent_hint: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open_world_hint: Option<bool>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DiscoveredTool {
    pub name: String,
    pub namespaced: String,
    pub description: String,
    pub parameters: Value,
    pub visibility: ToolVisibility,
    pub ui: Option<UiMeta>,
    pub annotations: ToolAnnotations,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredResource {
    /// Opaque, server-issued id derived from the URI; never the raw URI.
    pub id: String,
    pub uri: String,
    pub name: String,
    pub mime_type: String,
}

#[derive(Debug, Clone)]
struct Discovered {
    client: McpClient,
    session: McpSession,
    tools: Vec<DiscoveredTool>,
    resources: Vec<DiscoveredResource>,
}

#[derive(Debug, Clone)]
struct PluginState {
    entry: PluginEntry,
    discovered: Option<Discovered>,
    last_error_class: Option<String>,
}

#[derive(Debug, Clone)]
struct CachedResource {
    uri: String,
    html: String,
    cached_at_ms: i64,
    last_used_ms: i64,
}

/// Why one cache lookup did (or did not) serve HTML.
#[derive(Debug, PartialEq, Eq)]
enum CacheLookup {
    Hit(String),
    Miss,
    Expired { age_ms: i64 },
    UriMismatch,
}

/// The in-memory UI-resource cache: TTL plus a 16-entry LRU. Kept as a plain
/// struct so its ordering rules are unit-testable without a browser or MCP
/// fixture.
#[derive(Debug, Default)]
struct ResourceCache {
    entries: HashMap<(String, String), CachedResource>,
}

impl ResourceCache {
    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.len()
    }

    fn get(
        &mut self,
        plugin_id: &str,
        resource_id: &str,
        resource_uri: &str,
        now: i64,
    ) -> CacheLookup {
        let key = (plugin_id.to_owned(), resource_id.to_owned());
        let Some(entry) = self.entries.get_mut(&key) else {
            return CacheLookup::Miss;
        };
        // The URI check guards a re-discovered resource that reuses an id.
        if entry.uri != resource_uri {
            return CacheLookup::UriMismatch;
        }
        let age_ms = now.saturating_sub(entry.cached_at_ms);
        if age_ms > RESOURCE_CACHE_TTL_MS {
            self.entries.remove(&key);
            return CacheLookup::Expired { age_ms };
        }
        entry.last_used_ms = now;
        CacheLookup::Hit(entry.html.clone())
    }

    fn insert(&mut self, plugin_id: &str, resource_id: &str, uri: &str, html: &str, now: i64) {
        let key = (plugin_id.to_owned(), resource_id.to_owned());
        if !self.entries.contains_key(&key)
            && self.entries.len() >= MAX_CACHED_RESOURCES
            && let Some(oldest) = self
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.last_used_ms)
                .map(|(key, _)| key.clone())
        {
            self.entries.remove(&oldest);
        }
        self.entries.insert(
            key,
            CachedResource {
                uri: uri.to_owned(),
                html: html.to_owned(),
                cached_at_ms: now,
                last_used_ms: now,
            },
        );
    }

    /// Drop every entry for one plugin. Returns the number removed so the caller
    /// can trace a single `invalidated` event.
    fn invalidate_plugin(&mut self, plugin_id: &str) -> usize {
        let before = self.entries.len();
        self.entries
            .retain(|(cached_plugin, _), _| cached_plugin != plugin_id);
        before - self.entries.len()
    }

    #[cfg(test)]
    fn backdate(&mut self, plugin_id: &str, resource_id: &str, age_ms: i64) {
        if let Some(entry) = self
            .entries
            .get_mut(&(plugin_id.to_owned(), resource_id.to_owned()))
        {
            entry.cached_at_ms = entry.cached_at_ms.saturating_sub(age_ms);
            entry.last_used_ms = entry.last_used_ms.saturating_sub(age_ms);
        }
    }
}

#[derive(Debug, Clone)]
pub struct PluginToolResult {
    pub plugin_id: String,
    pub tool: String,
    pub content_text: String,
    pub structured_content: Value,
    pub meta: Value,
    pub is_error: bool,
    pub ui: Option<UiMeta>,
    pub ui_meta: eggui_core::WidgetUiMeta,
}

/// The descriptor the host sends to the proxy in `sandbox-resource-ready`.
/// It is not a policy string: the proxy builds the inner document's policy from
/// it, while the sandbox page's own header policy is built server-side.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct UiCspDescriptor {
    #[serde(
        rename = "connectDomains",
        default,
        skip_serializing_if = "Vec::is_empty"
    )]
    pub connect_domains: Vec<String>,
    #[serde(
        rename = "resourceDomains",
        default,
        skip_serializing_if = "Vec::is_empty"
    )]
    pub resource_domains: Vec<String>,
    #[serde(
        rename = "frameDomains",
        default,
        skip_serializing_if = "Vec::is_empty"
    )]
    pub frame_domains: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PluginUiSession {
    pub token: String,
    pub proxy_url: String,
    pub csp: UiCspDescriptor,
    pub permissions: Vec<String>,
    pub resource_uri: String,
    /// Opaque id for `GET /api/v1/plugins/{id}/ui/{resource}`.
    pub resource_id: String,
    pub expires_at_ms: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolSource {
    Model,
    Widget,
}

// ---------------------------------------------------------------------------
// MCP client
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct McpSession {
    id: Option<String>,
    protocol: String,
}

#[derive(Debug, Clone)]
struct McpClient {
    http: reqwest::Client,
    endpoint: Url,
}

impl McpClient {
    async fn new(url: &Url) -> Result<Self, PluginError> {
        let host = url
            .host_str()
            .ok_or(PluginError::InvalidConfig("url has no host"))?;
        let port = url
            .port()
            .ok_or(PluginError::InvalidConfig("url has no port"))?;
        let mut builder = reqwest::Client::builder()
            .timeout(MCP_TIMEOUT)
            .connect_timeout(MCP_CONNECT_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            // Plugin traffic is loopback-only. Do not let HTTP_PROXY/ALL_PROXY
            // reroute tool arguments, results, or the session id off-box.
            .no_proxy()
            // Explicit even though the workspace does not enable the
            // decompression features: never inherit a decoder.
            .no_gzip()
            .no_brotli()
            .no_deflate()
            .no_zstd()
            .pool_max_idle_per_host(1)
            .user_agent(concat!("EggUI/", env!("CARGO_PKG_VERSION")));
        match url.host() {
            Some(Host::Ipv4(address)) if address.is_loopback() => {}
            Some(Host::Ipv6(address)) if address.is_loopback() => {}
            Some(Host::Domain(domain)) if domain.eq_ignore_ascii_case("localhost") => {
                // `localhost` is resolved once and pinned. Every resolved
                // address must be loopback; mixed or public answers are
                // refused so a hostile resolver cannot redirect the client.
                let resolved = tokio::net::lookup_host((host, port))
                    .await
                    .map_err(|_| PluginError::InvalidConfig("localhost did not resolve"))?;
                let addresses: Vec<SocketAddr> = resolved.collect();
                if addresses.is_empty()
                    || addresses.iter().any(|address| !address.ip().is_loopback())
                {
                    return Err(PluginError::InvalidConfig(
                        "localhost must resolve only to loopback",
                    ));
                }
                builder = builder.resolve(host, addresses[0]);
            }
            _ => {
                return Err(PluginError::InvalidConfig("url host must be loopback"));
            }
        }
        let http = builder.build().map_err(|_| PluginError::Transport)?;
        Ok(Self {
            http,
            endpoint: url.clone(),
        })
    }

    async fn initialize(&self) -> Result<(McpSession, Value), PluginError> {
        let params = json!({
            "protocolVersion": MCP_PROTOCOL_VERSION,
            "capabilities": {
                "extensions": {
                    UI_EXTENSION: { "mimeTypes": [UI_MIME] }
                }
            },
            "clientInfo": {
                "name": "EggUI",
                "version": env!("CARGO_PKG_VERSION")
            }
        });
        let (result, session_id) = self
            .rpc(None, Some(1), "initialize", params, DISCOVERY_BODY_CAP)
            .await?;
        let protocol = result
            .get("protocolVersion")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .chars()
            .take(64)
            .collect::<String>();
        if protocol.is_empty() {
            return Err(PluginError::Protocol("protocolVersion"));
        }
        if result.pointer("/capabilities/tools").is_none() {
            return Err(PluginError::Protocol("tools"));
        }
        let session = McpSession {
            id: session_id,
            protocol,
        };
        self.notify(&session, "notifications/initialized", json!({}))
            .await?;
        Ok((session, result))
    }

    async fn notify(
        &self,
        session: &McpSession,
        method: &str,
        params: Value,
    ) -> Result<(), PluginError> {
        self.rpc(Some(session), None, method, params, DISCOVERY_BODY_CAP)
            .await
            .map(|_| ())
    }

    async fn list_tools(&self, session: &McpSession) -> Result<Value, PluginError> {
        self.rpc(
            Some(session),
            Some(2),
            "tools/list",
            json!({}),
            DISCOVERY_BODY_CAP,
        )
        .await
        .map(|(result, _)| result)
    }

    async fn list_resources(&self, session: &McpSession) -> Result<Value, PluginError> {
        self.rpc(
            Some(session),
            Some(3),
            "resources/list",
            json!({}),
            DISCOVERY_BODY_CAP,
        )
        .await
        .map(|(result, _)| result)
    }

    async fn read_resource(&self, session: &McpSession, uri: &str) -> Result<String, PluginError> {
        let (result, _) = self
            .rpc(
                Some(session),
                Some(4),
                "resources/read",
                json!({ "uri": uri }),
                CALL_BODY_CAP,
            )
            .await?;
        let contents = result
            .get("contents")
            .and_then(Value::as_array)
            .ok_or(PluginError::Malformed("resource contents"))?;
        for entry in contents {
            let mime = entry
                .get("mimeType")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim();
            if !mime.eq_ignore_ascii_case(UI_MIME) {
                continue;
            }
            let Some(text) = entry.get("text").and_then(Value::as_str) else {
                continue;
            };
            if text.len() > MAX_UI_RESOURCE_BYTES {
                return Err(PluginError::ResultTooLarge);
            }
            return Ok(text.to_owned());
        }
        Err(PluginError::Malformed("ui resource mime"))
    }

    async fn call_tool(
        &self,
        session: &McpSession,
        name: &str,
        arguments: Value,
    ) -> Result<Value, PluginError> {
        let (result, _) = self
            .rpc(
                Some(session),
                Some(5),
                "tools/call",
                json!({ "name": name, "arguments": arguments }),
                CALL_BODY_CAP,
            )
            .await?;
        Ok(result)
    }

    async fn rpc(
        &self,
        session: Option<&McpSession>,
        id: Option<u64>,
        method: &str,
        params: Value,
        body_cap: usize,
    ) -> Result<(Value, Option<String>), PluginError> {
        let mut payload = serde_json::Map::new();
        payload.insert("jsonrpc".into(), Value::String("2.0".into()));
        if let Some(id) = id {
            payload.insert("id".into(), Value::Number(id.into()));
        }
        payload.insert("method".into(), Value::String(method.into()));
        payload.insert("params".into(), params);
        let mut request = self
            .http
            .post(self.endpoint.clone())
            .header(header::ACCEPT, "application/json, text/event-stream")
            .header(header::CONTENT_TYPE, "application/json")
            .json(&Value::Object(payload));
        if let Some(session) = session {
            if let Some(session_id) = session.id.as_deref() {
                request = request.header("Mcp-Session-Id", session_id);
            }
            request = request.header("MCP-Protocol-Version", &session.protocol);
        }
        let response = request.send().await.map_err(classify_transport)?;
        let status = response.status();
        if (300..400).contains(&status.as_u16()) {
            return Err(PluginError::Redirected);
        }
        if !status.is_success() {
            return Err(PluginError::Http(status.as_u16()));
        }
        let session_id = response
            .headers()
            .get("Mcp-Session-Id")
            .and_then(|value| value.to_str().ok())
            .filter(|value| value.len() <= 256)
            .map(str::to_owned);
        let body = read_bounded(response, body_cap).await?;
        if body.is_empty() {
            return Ok((Value::Null, session_id));
        }
        match serde_json::from_slice::<Value>(&body) {
            Ok(value) => Ok((extract_result(value, id)?, session_id)),
            Err(_) => {
                let value = parse_sse_body(&body, id)?;
                Ok((extract_result(value, id)?, session_id))
            }
        }
    }
}

fn classify_transport(error: reqwest::Error) -> PluginError {
    if error.is_timeout() {
        PluginError::Timeout
    } else {
        PluginError::Transport
    }
}

async fn read_bounded(response: reqwest::Response, limit: usize) -> Result<Vec<u8>, PluginError> {
    use futures_util::StreamExt;
    if response
        .content_length()
        .is_some_and(|length| length > limit as u64)
    {
        return Err(PluginError::ResponseTooLarge);
    }
    let mut stream = response.bytes_stream();
    let mut body = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(classify_transport)?;
        if body.len().saturating_add(chunk.len()) > limit {
            return Err(PluginError::ResponseTooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// Streamable HTTP may answer with a JSON object or with SSE `data:` lines.
/// Only the object carrying this request's id is accepted; notifications and
/// server-initiated messages are ignored.
fn parse_sse_body(body: &[u8], id: Option<u64>) -> Result<Value, PluginError> {
    let text = std::str::from_utf8(body).map_err(|_| PluginError::Malformed("utf8"))?;
    let mut found = None;
    for line in text.lines() {
        let Some(data) = line.strip_prefix("data:") else {
            continue;
        };
        let data = data.trim();
        if data.is_empty() || data == "[DONE]" {
            continue;
        }
        let Ok(value) = serde_json::from_str::<Value>(data) else {
            continue;
        };
        let matches_id = match (id, value.get("id")) {
            (None, None) => value.get("method").is_some(),
            (Some(id), Some(Value::Number(number))) => number.as_u64() == Some(id),
            _ => false,
        };
        if matches_id {
            found = Some(value);
        }
    }
    found.ok_or(PluginError::Malformed("sse response"))
}

fn extract_result(value: Value, id: Option<u64>) -> Result<Value, PluginError> {
    if let Some(error) = value.get("error") {
        let _ = error;
        return Err(PluginError::Rpc);
    }
    if id.is_some() && value.get("result").is_none() {
        return Err(PluginError::Malformed("missing result"));
    }
    Ok(value.get("result").cloned().unwrap_or(Value::Null))
}

// ---------------------------------------------------------------------------
// `_meta.ui` parsing and CSP validation
// ---------------------------------------------------------------------------

fn sanitize_text(value: &str, max_chars: usize) -> String {
    value
        .chars()
        .filter(|character| !character.is_control())
        .take(max_chars)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn sanitize_tool_name(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 128 {
        return None;
    }
    if trimmed
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
    {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

fn namespaced_name(plugin_id: &str, tool: &str) -> String {
    format!("{MODEL_TOOL_PREFIX}{plugin_id}__{tool}")
}

fn parse_visibility(value: Option<&Value>) -> Result<ToolVisibility, PluginError> {
    let Some(value) = value else {
        return Ok(ToolVisibility::both());
    };
    let Some(items) = value.as_array() else {
        return Err(PluginError::Malformed("visibility"));
    };
    let mut visibility = ToolVisibility {
        model: false,
        app: false,
    };
    for item in items {
        match item.as_str() {
            Some("model") => visibility.model = true,
            Some("app") => visibility.app = true,
            _ => {}
        }
    }
    if !visibility.model && !visibility.app {
        return Err(PluginError::Malformed("visibility"));
    }
    Ok(visibility)
}

fn validate_csp_origin(raw: &str, allow_wss: bool) -> Result<String, PluginError> {
    let value = raw.trim().to_ascii_lowercase();
    if value.is_empty() || value.len() > MAX_DOMAIN_CHARS {
        return Err(PluginError::Malformed("csp domain"));
    }
    let (scheme, rest) = value
        .split_once("://")
        .ok_or(PluginError::Malformed("csp domain scheme"))?;
    let scheme_allowed = scheme == "https" || scheme == "http" || (allow_wss && scheme == "wss");
    if !scheme_allowed {
        return Err(PluginError::Malformed("csp domain scheme"));
    }
    if rest.is_empty()
        || rest.contains('/')
        || rest.contains('?')
        || rest.contains('#')
        || rest.contains('@')
        || rest.contains('\\')
        || rest.contains(char::is_whitespace)
    {
        return Err(PluginError::Malformed("csp domain shape"));
    }
    // Reject bare `*` and any wildcard other than one leading `*.` label.
    let (host, port) = if let Some(open) = rest.strip_prefix('[') {
        let (inside, after) = open
            .split_once(']')
            .ok_or(PluginError::Malformed("csp ipv6 host"))?;
        if inside.parse::<std::net::Ipv6Addr>().is_err() {
            return Err(PluginError::Malformed("csp ipv6 host"));
        }
        let port = match after {
            "" => None,
            _ => Some(
                after
                    .strip_prefix(':')
                    .ok_or(PluginError::Malformed("csp port"))?,
            ),
        };
        (format!("[{inside}]"), port)
    } else if let Some((host, port)) = rest.rsplit_once(':') {
        (host.to_owned(), Some(port))
    } else {
        (rest.to_owned(), None)
    };
    if host.is_empty() {
        return Err(PluginError::Malformed("csp host"));
    }
    let (wildcard, bare_host) = match host.strip_prefix("*.") {
        Some(bare) => (true, bare),
        None => (false, host.as_str()),
    };
    if bare_host.is_empty() || bare_host.contains('*') {
        return Err(PluginError::Malformed("csp wildcard"));
    }
    let ipv6_literal = bare_host.starts_with('[');
    if !ipv6_literal
        && (bare_host.len() > 253
            || !bare_host.bytes().all(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'.' || byte == b'-'
            })
            || bare_host.starts_with('.')
            || bare_host.ends_with('.')
            || bare_host.starts_with('-')
            || bare_host.ends_with('-')
            || bare_host.split('.').any(|label| {
                label.is_empty()
                    || label.len() > 63
                    || label.starts_with('-')
                    || label.ends_with('-')
            }))
    {
        return Err(PluginError::Malformed("csp host"));
    }
    let mut origin = format!("{scheme}://");
    if wildcard {
        origin.push_str("*.");
    }
    origin.push_str(bare_host);
    if let Some(port) = port {
        if port.is_empty()
            || port.len() > 5
            || !port.bytes().all(|byte| byte.is_ascii_digit())
            || port.parse::<u16>().ok().is_none_or(|value| value == 0)
        {
            return Err(PluginError::Malformed("csp port"));
        }
        origin.push(':');
        origin.push_str(port);
    }
    Ok(origin)
}

fn parse_domain_list(value: Option<&Value>, allow_wss: bool) -> Result<Vec<String>, PluginError> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let Some(items) = value.as_array() else {
        return Err(PluginError::Malformed("csp domain list"));
    };
    let mut domains = Vec::new();
    for item in items.iter().take(MAX_CSP_DOMAINS) {
        let Some(text) = item.as_str() else {
            return Err(PluginError::Malformed("csp domain entry"));
        };
        let origin = validate_csp_origin(text, allow_wss)?;
        if !domains.contains(&origin) {
            domains.push(origin);
        }
    }
    Ok(domains)
}

fn parse_csp(value: Option<&Value>) -> Result<WidgetCspDomains, PluginError> {
    let Some(value) = value else {
        return Ok(WidgetCspDomains::default());
    };
    let Some(object) = value.as_object() else {
        return Err(PluginError::Malformed("csp"));
    };
    Ok(WidgetCspDomains {
        connect_domains: parse_domain_list(object.get("connectDomains"), true)?,
        resource_domains: parse_domain_list(object.get("resourceDomains"), false)?,
        frame_domains: parse_domain_list(object.get("frameDomains"), false)?,
    })
}

fn parse_permissions(value: Option<&Value>) -> Result<Vec<String>, PluginError> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let Some(items) = value.as_array() else {
        return Err(PluginError::Malformed("permissions"));
    };
    let mut permissions = Vec::new();
    for item in items.iter().take(MAX_PERMISSIONS) {
        let Some(name) = item.as_str() else {
            return Err(PluginError::Malformed("permissions"));
        };
        if ALLOWED_PERMISSIONS.contains(&name) && !permissions.iter().any(|known| known == name) {
            permissions.push(name.to_owned());
        }
    }
    Ok(permissions)
}

fn parse_domain_hint(value: Option<&Value>) -> Option<String> {
    let text = value?.as_str()?.trim().to_ascii_lowercase();
    if text.is_empty()
        || text.len() > MAX_DOMAIN_CHARS
        || text.starts_with('.')
        || text.ends_with('.')
        || !text.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'.' || byte == b'-'
        })
        || text.split('.').any(|label| label.is_empty())
    {
        return None;
    }
    Some(text)
}

/// Parse `_meta.ui` from an untyped tool map. A malformed `resourceUri` drops
/// the tool from discovery; malformed optional hints are ignored. A valid URI
/// that `resources/list` omits is kept as a declared-only resource with a
/// synthetic id, so the widget still renders; a resource the plugin listed with
/// a non-widget MIME stays text-only.
fn parse_tool_ui(
    meta: Option<&Value>,
    resources: &[DiscoveredResource],
    listed_uris: &HashSet<String>,
) -> Result<Option<UiMeta>, PluginError> {
    let Some(meta) = meta.and_then(Value::as_object) else {
        return Ok(None);
    };
    let Some(ui) = meta.get("ui").and_then(Value::as_object) else {
        return Ok(None);
    };
    let Some(resource_uri) = ui.get("resourceUri").and_then(Value::as_str) else {
        return Ok(None);
    };
    if !is_valid_ui_uri(resource_uri) {
        return Err(PluginError::Malformed("ui resource uri"));
    }
    let (resource_id, declared_only) = match resources
        .iter()
        .find(|resource| resource.uri == resource_uri)
    {
        // Listed with the MCP Apps MIME: the id is the derived resource id.
        Some(resource) => (resource.id.clone(), false),
        // Listed with another MIME: the plugin described something that is not
        // an MCP App, so the tool keeps its text-only behavior.
        None if listed_uris.contains(resource_uri) => return Ok(None),
        // Declared by the tool but absent from `resources/list`: keep the UI
        // metadata under a synthetic id and read it on first use.
        None => (synthetic_resource_id(resource_uri), true),
    };
    Ok(Some(UiMeta {
        resource_id,
        resource_uri: resource_uri.to_owned(),
        declared_only,
        visibility: parse_visibility(ui.get("visibility"))?,
        csp: parse_csp(ui.get("csp"))?,
        permissions: parse_permissions(ui.get("permissions"))?,
        prefers_border: ui.get("prefersBorder").and_then(Value::as_bool),
        domain: parse_domain_hint(ui.get("domain")),
    }))
}

fn is_valid_ui_uri(uri: &str) -> bool {
    uri.len() <= 1024
        && uri.starts_with("ui://")
        && uri.len() > "ui://".len()
        && !uri
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
}

/// Read the optional MCP tool annotations. Any shape other than an object, and
/// any field other than a boolean, is ignored; parsing never fails discovery.
fn parse_tool_annotations(value: Option<&Value>) -> ToolAnnotations {
    let Some(annotations) = value.and_then(Value::as_object) else {
        return ToolAnnotations::default();
    };
    let flag = |key: &str| annotations.get(key).and_then(Value::as_bool);
    ToolAnnotations {
        read_only_hint: flag("readOnlyHint"),
        destructive_hint: flag("destructiveHint"),
        idempotent_hint: flag("idempotentHint"),
        open_world_hint: flag("openWorldHint"),
    }
}

/// Visibility is independent of whether the referenced `ui://` resource is
/// listed. An app-only tool must never become model-visible merely because its
/// resource is missing or unlisted.
fn parse_tool_visibility(meta: Option<&Value>) -> Result<ToolVisibility, PluginError> {
    let Some(ui) = meta
        .and_then(Value::as_object)
        .and_then(|meta| meta.get("ui"))
        .and_then(Value::as_object)
    else {
        return Ok(ToolVisibility::both());
    };
    parse_visibility(ui.get("visibility"))
}

fn resource_id(uri: &str) -> String {
    let digest = Sha256::digest(uri.as_bytes());
    digest
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// A tool-declared URI that `resources/list` omits still gets a stable, opaque
/// id: `uri:` plus the first 16 hex of sha256(uri). The `uri:` prefix cannot
/// collide with a listed resource's 16-hex id, keeps the route segment
/// URL-safe, and does not expose the raw URI to the client.
fn synthetic_resource_id(uri: &str) -> String {
    format!("uri:{}", resource_id(uri))
}

fn parse_discovered_tools(
    plugin_id: &str,
    result: &Value,
    resources: &[DiscoveredResource],
    listed_uris: &HashSet<String>,
) -> Result<Vec<DiscoveredTool>, PluginError> {
    let Some(raw_tools) = result.get("tools").and_then(Value::as_array) else {
        return Err(PluginError::Malformed("tool list"));
    };
    let mut tools = Vec::new();
    let mut seen = HashSet::new();
    for raw in raw_tools.iter().take(MAX_TOOLS_PER_PLUGIN) {
        let Some(name) = raw.get("name").and_then(Value::as_str) else {
            continue;
        };
        let Some(name) = sanitize_tool_name(name) else {
            continue;
        };
        if !seen.insert(name.clone()) {
            continue;
        }
        let parameters = raw
            .get("inputSchema")
            .cloned()
            .unwrap_or_else(|| json!({ "type": "object" }));
        if !parameters.is_object()
            || serde_json::to_vec(&parameters)
                .map_or(true, |encoded| encoded.len() > MAX_TOOL_SCHEMA_BYTES)
        {
            // "Tool schemas are passed through only if they are a JSON object
            // under 128 KiB; otherwise the tool is not advertised."
            continue;
        }
        let namespaced = namespaced_name(plugin_id, &name);
        if namespaced.len() > MAX_NAMESPACED_TOOL_NAME {
            continue;
        }
        let Ok(ui) = parse_tool_ui(raw.get("_meta"), resources, listed_uris) else {
            continue;
        };
        let Ok(visibility) = parse_tool_visibility(raw.get("_meta")) else {
            continue;
        };
        tools.push(DiscoveredTool {
            name,
            namespaced,
            description: sanitize_text(
                raw.get("description")
                    .and_then(Value::as_str)
                    .unwrap_or_default(),
                MAX_DESCRIPTION_CHARS,
            ),
            parameters,
            visibility,
            ui,
            annotations: parse_tool_annotations(raw.get("annotations")),
        });
    }
    Ok(tools)
}

fn parse_discovered_resources(result: &Value) -> Vec<DiscoveredResource> {
    let Some(raw_resources) = result.get("resources").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut resources = Vec::new();
    let mut seen = HashSet::new();
    for raw in raw_resources.iter().take(MAX_RESOURCES_PER_PLUGIN) {
        let Some(uri) = raw.get("uri").and_then(Value::as_str) else {
            continue;
        };
        if !is_valid_ui_uri(uri) {
            continue;
        }
        let mime_type = raw
            .get("mimeType")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_owned();
        if !mime_type.eq_ignore_ascii_case(UI_MIME) {
            continue;
        }
        let id = resource_id(uri);
        if !seen.insert(id.clone()) {
            continue;
        }
        resources.push(DiscoveredResource {
            id,
            uri: uri.to_owned(),
            name: sanitize_text(
                raw.get("name").and_then(Value::as_str).unwrap_or_default(),
                200,
            ),
            mime_type,
        });
    }
    resources
}

/// Every valid `ui://` URI the plugin listed, including resources whose MIME is
/// not an MCP Apps document. A tool pointing at one of those stays text-only:
/// the plugin explicitly described it as something other than a widget.
fn parse_listed_uris(result: &Value) -> HashSet<String> {
    result
        .get("resources")
        .and_then(Value::as_array)
        .map(|raw_resources| {
            raw_resources
                .iter()
                .take(MAX_RESOURCES_PER_PLUGIN)
                .filter_map(|raw| raw.get("uri").and_then(Value::as_str))
                .filter(|uri| is_valid_ui_uri(uri))
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// Resolve one opaque resource id. A listed resource resolves by its derived
/// id; a synthetic `uri:<16 hex>` id resolves only through a tool that declared
/// that exact URI in `_meta.ui.resourceUri`. A client cannot ask for an
/// arbitrary `ui://` document.
fn resolve_resource_uri(discovered: &Discovered, resource_id: &str) -> Option<String> {
    if let Some(resource) = discovered
        .resources
        .iter()
        .find(|resource| resource.id == resource_id)
    {
        return Some(resource.uri.clone());
    }
    discovered
        .tools
        .iter()
        .filter_map(|tool| tool.ui.as_ref())
        .find(|ui| ui.declared_only && ui.resource_id == resource_id)
        .map(|ui| ui.resource_uri.clone())
}

// ---------------------------------------------------------------------------
// Host registry
// ---------------------------------------------------------------------------

struct HostState {
    plugins: Vec<PluginState>,
}

struct SandboxRuntime {
    listener: crate::sandbox::SandboxListener,
}

pub struct PluginHostInner {
    config_path: Option<PathBuf>,
    app_origin: String,
    widget_bind: Option<SocketAddr>,
    state: RwLock<HostState>,
    resources: RwLock<ResourceCache>,
    sandbox: RwLock<Option<SandboxRuntime>>,
    sessions: crate::sandbox::SandboxSessions,
    /// Coding M004: the shared preview grant table. The sandbox listener gets a
    /// clone; the API mints and revokes grants on the same table.
    previews: RwLock<crate::coding::PreviewRegistry>,
}

/// Cloned handles share one registry, one resource cache, and one sandbox.
#[derive(Clone)]
pub struct PluginHost {
    inner: Arc<PluginHostInner>,
}

impl PluginHost {
    /// A host with no config path and no sandbox: the default in unit tests.
    pub fn disabled() -> Self {
        Self {
            inner: Arc::new(PluginHostInner {
                config_path: None,
                app_origin: "http://127.0.0.1".into(),
                widget_bind: None,
                state: RwLock::new(HostState {
                    plugins: Vec::new(),
                }),
                resources: RwLock::new(ResourceCache::default()),
                sandbox: RwLock::new(None),
                sessions: crate::sandbox::SandboxSessions::new(),
                previews: RwLock::new(crate::coding::PreviewRegistry::default()),
            }),
        }
    }

    /// Load and validate `plugins.toml`. A missing file is an empty config; a
    /// malformed file fails startup with a clear, non-secret message.
    pub fn load(
        path: PathBuf,
        app_origin: String,
        widget_bind: Option<SocketAddr>,
    ) -> Result<Self, String> {
        let entries = read_config(&path)?;
        let plugins = entries
            .into_iter()
            .map(|entry| PluginState {
                entry,
                discovered: None,
                last_error_class: None,
            })
            .collect();
        Ok(Self {
            inner: Arc::new(PluginHostInner {
                config_path: Some(path),
                app_origin,
                widget_bind,
                state: RwLock::new(HostState { plugins }),
                resources: RwLock::new(ResourceCache::default()),
                sandbox: RwLock::new(None),
                sessions: crate::sandbox::SandboxSessions::new(),
                previews: RwLock::new(crate::coding::PreviewRegistry::default()),
            }),
        })
    }

    pub fn has_enabled(&self) -> bool {
        self.inner
            .state
            .read()
            .expect("plugin registry poisoned")
            .plugins
            .iter()
            .any(|plugin| plugin.entry.enabled)
    }

    pub fn widget_origin(&self) -> Option<String> {
        self.inner.widget_bind.map(|bind| format!("http://{bind}"))
    }

    /// Replace the preview registry before the sandbox listener starts. The
    /// app returns a new host handle; cloned hosts share the inner state.
    pub fn attach_previews(self, previews: crate::coding::PreviewRegistry) -> Self {
        *self.inner.previews.write().expect("preview lock poisoned") = previews;
        self
    }

    pub fn has_sandbox(&self) -> bool {
        self.inner
            .sandbox
            .read()
            .expect("sandbox lock poisoned")
            .is_some()
    }

    /// Bind the sandbox listener if it is not running yet. Called at startup
    /// and again when a plugin is enabled later.
    pub async fn start_sandbox(&self) -> Result<(), String> {
        if self.has_sandbox() {
            return Ok(());
        }
        let Some(bind) = self.inner.widget_bind else {
            return Err("no widget sandbox port is configured".into());
        };
        let previews = self
            .inner
            .previews
            .read()
            .expect("preview lock poisoned")
            .clone();
        let listener = crate::sandbox::start(
            bind,
            self.inner.sessions.clone(),
            previews,
            self.inner.app_origin.clone(),
        )
        .await?;
        *self.inner.sandbox.write().expect("sandbox lock poisoned") =
            Some(SandboxRuntime { listener });
        Ok(())
    }

    fn entry(&self, id: &str) -> Option<PluginEntry> {
        self.inner
            .state
            .read()
            .expect("plugin registry poisoned")
            .plugins
            .iter()
            .find(|plugin| plugin.entry.id == id)
            .map(|plugin| plugin.entry.clone())
    }

    fn entries(&self) -> Vec<PluginEntry> {
        self.inner
            .state
            .read()
            .expect("plugin registry poisoned")
            .plugins
            .iter()
            .map(|plugin| plugin.entry.clone())
            .collect()
    }

    fn persist(&self, entries: &[PluginEntry]) -> Result<(), PluginError> {
        match self.inner.config_path.as_deref() {
            Some(path) => write_private_config(path, entries),
            None => Ok(()),
        }
    }

    pub fn summaries(&self) -> Vec<PluginSummary> {
        self.inner
            .state
            .read()
            .expect("plugin registry poisoned")
            .plugins
            .iter()
            .map(|plugin| PluginSummary {
                id: plugin.entry.id.clone(),
                name: plugin.entry.name.clone(),
                url: plugin.entry.url.clone(),
                enabled: plugin.entry.enabled,
                connected: plugin.discovered.is_some(),
                tool_count: plugin
                    .discovered
                    .as_ref()
                    .map(|discovered| discovered.tools.len())
                    .unwrap_or(0),
                last_error_class: plugin.last_error_class.clone(),
            })
            .collect()
    }

    pub fn summary(&self, id: &str) -> Option<PluginSummary> {
        self.summaries().into_iter().find(|plugin| plugin.id == id)
    }

    /// Insert a plugin and persist the config. A connection failure is not an
    /// add failure: the plugin stays configured and reports its error class.
    pub async fn add(
        &self,
        id: String,
        name: String,
        url: String,
        enabled: bool,
    ) -> Result<PluginSummary, PluginError> {
        validate_plugin_id(&id)?;
        validate_plugin_name(&name)?;
        validate_plugin_url(&url)?;
        let mut entries = self.entries();
        if entries.iter().any(|entry| entry.id == id) {
            return Err(PluginError::DuplicateId);
        }
        if entries.len() >= MAX_PLUGINS {
            return Err(PluginError::TooManyPlugins);
        }
        let entry = PluginEntry {
            id: id.clone(),
            name,
            url,
            enabled,
        };
        entries.push(entry.clone());
        self.persist(&entries)?;
        self.inner
            .state
            .write()
            .expect("plugin registry poisoned")
            .plugins
            .push(PluginState {
                entry,
                discovered: None,
                last_error_class: None,
            });
        if enabled {
            let _ = self.discover(&id).await;
            let _ = self.start_sandbox().await;
        }
        self.summary(&id).ok_or(PluginError::NotFound)
    }

    pub async fn patch(
        &self,
        id: &str,
        name: Option<String>,
        enabled: Option<bool>,
    ) -> Result<PluginSummary, PluginError> {
        let Some(current) = self.entry(id) else {
            return Err(PluginError::NotFound);
        };
        if let Some(name) = name.as_deref() {
            validate_plugin_name(name)?;
        }
        let next = PluginEntry {
            id: current.id.clone(),
            name: name.unwrap_or(current.name),
            url: current.url.clone(),
            enabled: enabled.unwrap_or(current.enabled),
        };
        let mut entries = self.entries();
        let Some(slot) = entries.iter_mut().find(|entry| entry.id == id) else {
            return Err(PluginError::NotFound);
        };
        *slot = next.clone();
        self.persist(&entries)?;
        // Any patch (rename, enable, disable) invalidates the plugin's cached
        // HTML; the next widget load reads the current resource.
        self.invalidate_resources(id, "patch");
        {
            let mut state = self.inner.state.write().expect("plugin registry poisoned");
            let Some(slot) = state
                .plugins
                .iter_mut()
                .find(|plugin| plugin.entry.id == id)
            else {
                return Err(PluginError::NotFound);
            };
            slot.entry = next.clone();
            if !next.enabled {
                // Disabling drops the connection and discovered surface.
                slot.discovered = None;
                slot.last_error_class = None;
            }
        }
        if !next.enabled {
            self.inner.sessions.forget_plugin(id);
        } else {
            let _ = self.discover(id).await;
            let _ = self.start_sandbox().await;
        }
        self.summary(id).ok_or(PluginError::NotFound)
    }

    pub async fn delete(&self, id: &str) -> Result<bool, PluginError> {
        let mut entries = self.entries();
        let before = entries.len();
        entries.retain(|entry| entry.id != id);
        if entries.len() == before {
            return Ok(false);
        }
        self.persist(&entries)?;
        self.inner
            .state
            .write()
            .expect("plugin registry poisoned")
            .plugins
            .retain(|plugin| plugin.entry.id != id);
        self.invalidate_resources(id, "delete");
        self.inner.sessions.forget_plugin(id);
        Ok(true)
    }

    fn invalidate_resources(&self, id: &str, reason: &'static str) {
        let removed = self
            .inner
            .resources
            .write()
            .expect("resource cache poisoned")
            .invalidate_plugin(id);
        if removed > 0 {
            tracing::info!(
                action = "invalidated",
                plugin_id = id,
                count = removed,
                reason,
                "ui resource"
            );
        }
    }

    pub async fn test(&self, id: &str) -> Result<PluginSummary, PluginError> {
        let Some(entry) = self.entry(id) else {
            return Err(PluginError::NotFound);
        };
        if !entry.enabled {
            return Err(PluginError::Disabled);
        }
        // A reconnect may have changed a resource; never serve the old HTML.
        self.invalidate_resources(id, "test");
        self.discover(id).await?;
        self.summary(id).ok_or(PluginError::NotFound)
    }

    /// Connect and discover one enabled plugin. Network I/O happens outside
    /// the registry lock; only the result is written back.
    async fn discover(&self, id: &str) -> Result<(), PluginError> {
        self.discover_with_timeout(id, DISCOVERY_TIMEOUT).await
    }

    async fn discover_with_timeout(&self, id: &str, budget: Duration) -> Result<(), PluginError> {
        let Some(entry) = self.entry(id) else {
            return Err(PluginError::NotFound);
        };
        if !entry.enabled {
            return Err(PluginError::Disabled);
        }
        let started = Instant::now();
        let attempt = tokio::time::timeout(budget, discover_plugin(&entry)).await;
        let outcome = match attempt {
            Ok(result) => result,
            Err(_) => Err(PluginError::Timeout),
        };
        let outcome = {
            let mut state = self.inner.state.write().expect("plugin registry poisoned");
            let Some(slot) = state
                .plugins
                .iter_mut()
                .find(|plugin| plugin.entry.id == id)
            else {
                return Err(PluginError::NotFound);
            };
            match outcome {
                Ok(discovered) => {
                    tracing::info!(
                        plugin_id = id,
                        tools = discovered.tools.len(),
                        resources = discovered.resources.len(),
                        duration_ms = started.elapsed().as_millis() as u64,
                        outcome = "connected",
                        "plugin discovery"
                    );
                    slot.discovered = Some(discovered);
                    slot.last_error_class = None;
                    Ok(())
                }
                Err(error) => {
                    tracing::warn!(
                        plugin_id = id,
                        duration_ms = started.elapsed().as_millis() as u64,
                        outcome = error.class(),
                        "plugin discovery failed"
                    );
                    slot.discovered = None;
                    slot.last_error_class = Some(error.class().to_owned());
                    Err(error)
                }
            }
        };
        // A reconnect can re-discover a resource with the same opaque id. Drop
        // the old HTML whether the reconnect succeeded (new surface) or failed
        // (the old connection is unusable).
        self.invalidate_resources(id, "reconnect");
        outcome
    }

    /// Connect every enabled plugin that is not connected yet, in parallel and
    /// with a short run-start budget. Failures are recorded on the plugin and
    /// never fail the run.
    pub async fn ensure_enabled_connected(&self) {
        let pending = {
            let state = self.inner.state.read().expect("plugin registry poisoned");
            state
                .plugins
                .iter()
                .filter(|plugin| plugin.entry.enabled && plugin.discovered.is_none())
                .map(|plugin| plugin.entry.id.clone())
                .collect::<Vec<_>>()
        };
        let futures = pending
            .iter()
            .map(|id| self.discover_with_timeout(id, RUN_DISCOVERY_TIMEOUT));
        let _ = futures_util::future::join_all(futures).await;
    }

    /// Model-visible tools from enabled, connected plugins.
    pub fn model_tools(&self) -> Vec<ModelTool> {
        let state = self.inner.state.read().expect("plugin registry poisoned");
        let mut out = Vec::new();
        let mut names = HashSet::new();
        for plugin in &state.plugins {
            if !plugin.entry.enabled {
                continue;
            }
            let Some(discovered) = plugin.discovered.as_ref() else {
                continue;
            };
            for tool in &discovered.tools {
                if !tool.visibility.model {
                    continue;
                }
                // Namespaced names are unique per plugin id, but reject a
                // collision defensively instead of advertising twice.
                if !names.insert(tool.namespaced.clone()) {
                    continue;
                }
                out.push(ModelTool {
                    plugin_id: plugin.entry.id.clone(),
                    plugin_name: plugin.entry.name.clone(),
                    tool: tool.clone(),
                });
            }
        }
        out
    }

    pub fn public_tools(&self, id: &str) -> Result<Vec<DiscoveredTool>, PluginError> {
        let state = self.inner.state.read().expect("plugin registry poisoned");
        let Some(plugin) = state.plugins.iter().find(|plugin| plugin.entry.id == id) else {
            return Err(PluginError::NotFound);
        };
        if !plugin.entry.enabled {
            return Err(PluginError::Disabled);
        }
        Ok(plugin
            .discovered
            .as_ref()
            .map(|discovered| discovered.tools.clone())
            .unwrap_or_default())
    }

    /// Resolve a namespaced model tool name without parsing the delimiter, so
    /// a plugin id containing `__` cannot shadow another plugin's tool.
    pub fn resolve_model_tool(&self, namespaced: &str) -> Option<ModelTool> {
        self.model_tools()
            .into_iter()
            .find(|tool| tool.tool.namespaced == namespaced)
    }

    pub async fn call_tool(
        &self,
        plugin_id: &str,
        tool_name: &str,
        arguments: Value,
        source: ToolSource,
    ) -> Result<PluginToolResult, PluginError> {
        let started = Instant::now();
        let arguments_size = serde_json::to_vec(&arguments)
            .map(|encoded| encoded.len())
            .map_err(|_| PluginError::Malformed("arguments"))?;
        if arguments_size > MAX_ARGUMENT_BYTES {
            return Err(PluginError::ArgumentsTooLarge);
        }
        let (tool, missing_connection) = {
            let state = self.inner.state.read().expect("plugin registry poisoned");
            let Some(plugin) = state
                .plugins
                .iter()
                .find(|plugin| plugin.entry.id == plugin_id)
            else {
                return Err(PluginError::NotFound);
            };
            if !plugin.entry.enabled {
                return Err(PluginError::Disabled);
            }
            let Some(discovered) = plugin.discovered.as_ref() else {
                return Err(PluginError::NotConnected);
            };
            let Some(tool) = discovered
                .tools
                .iter()
                .find(|tool| tool.name == tool_name)
                .cloned()
            else {
                return Err(PluginError::ToolNotFound);
            };
            let permitted = match source {
                ToolSource::Model => tool.visibility.model,
                ToolSource::Widget => tool.visibility.app,
            };
            if !permitted {
                return Err(PluginError::Visibility);
            }
            let missing = plugin.discovered.is_none();
            (tool, missing)
        };
        if missing_connection {
            return Err(PluginError::NotConnected);
        }
        let outcome = self
            .invoke(plugin_id, tool_name, arguments.clone())
            .await
            .and_then(|value| parse_call_result(plugin_id, &tool, value));
        let outcome = match outcome {
            Err(PluginError::Http(404)) => {
                // The server restarted its session. Reconnect once.
                self.discover(plugin_id).await?;
                self.invoke(plugin_id, tool_name, arguments)
                    .await
                    .and_then(|value| parse_call_result(plugin_id, &tool, value))
            }
            other => other,
        };
        match &outcome {
            Ok(result) => tracing::info!(
                plugin_id,
                tool = tool_name,
                duration_ms = started.elapsed().as_millis() as u64,
                outcome = if result.is_error { "tool_error" } else { "ok" },
                "plugin tool call"
            ),
            Err(error) => tracing::warn!(
                plugin_id,
                tool = tool_name,
                duration_ms = started.elapsed().as_millis() as u64,
                outcome = error.class(),
                "plugin tool call failed"
            ),
        }
        outcome
    }

    async fn invoke(
        &self,
        plugin_id: &str,
        tool_name: &str,
        arguments: Value,
    ) -> Result<Value, PluginError> {
        let (client, session) = {
            let state = self.inner.state.read().expect("plugin registry poisoned");
            let Some(plugin) = state
                .plugins
                .iter()
                .find(|plugin| plugin.entry.id == plugin_id)
            else {
                return Err(PluginError::NotFound);
            };
            let Some(discovered) = plugin.discovered.as_ref() else {
                return Err(PluginError::NotConnected);
            };
            (discovered.client.clone(), discovered.session.clone())
        };
        client.call_tool(&session, tool_name, arguments).await
    }

    /// Read one UI resource through the opaque id. A listed resource resolves by
    /// its derived id; a synthetic `uri:<hex>` id resolves only through a
    /// tool-declared URI. Responses are validated, capped, and cached in memory
    /// only.
    pub async fn read_ui_resource(
        &self,
        plugin_id: &str,
        resource_id: &str,
    ) -> Result<String, PluginError> {
        if resource_id.is_empty() || resource_id.len() > 64 {
            return Err(PluginError::NotFound);
        }
        let resource_uri = {
            let state = self.inner.state.read().expect("plugin registry poisoned");
            let Some(plugin) = state
                .plugins
                .iter()
                .find(|plugin| plugin.entry.id == plugin_id)
            else {
                return Err(PluginError::NotFound);
            };
            if !plugin.entry.enabled {
                return Err(PluginError::Disabled);
            }
            let Some(discovered) = plugin.discovered.as_ref() else {
                return Err(PluginError::NotConnected);
            };
            resolve_resource_uri(discovered, resource_id).ok_or(PluginError::NotFound)?
        };
        let lookup = self
            .inner
            .resources
            .write()
            .expect("resource cache poisoned")
            .get(plugin_id, resource_id, &resource_uri, now_ms());
        match lookup {
            CacheLookup::Hit(html) => {
                tracing::debug!(action = "hit", plugin_id, "ui resource");
                return Ok(html);
            }
            CacheLookup::Expired { age_ms } => {
                tracing::info!(action = "expired", plugin_id, age_ms, "ui resource");
            }
            CacheLookup::UriMismatch => {
                tracing::debug!(
                    action = "miss",
                    plugin_id,
                    reason = "uri_changed",
                    "ui resource"
                );
            }
            CacheLookup::Miss => {
                tracing::debug!(action = "miss", plugin_id, "ui resource");
            }
        }
        let (client, session) = {
            let state = self.inner.state.read().expect("plugin registry poisoned");
            let Some(plugin) = state
                .plugins
                .iter()
                .find(|plugin| plugin.entry.id == plugin_id)
            else {
                return Err(PluginError::NotFound);
            };
            let Some(discovered) = plugin.discovered.as_ref() else {
                return Err(PluginError::NotConnected);
            };
            (discovered.client.clone(), discovered.session.clone())
        };
        // A failed read returns here and is never cached.
        let html = client.read_resource(&session, &resource_uri).await?;
        self.inner
            .resources
            .write()
            .expect("resource cache poisoned")
            .insert(plugin_id, resource_id, &resource_uri, &html, now_ms());
        Ok(html)
    }

    /// Create a five-minute, one-iframe sandbox session for a widget resource.
    pub fn create_ui_session(
        &self,
        plugin_id: &str,
        resource_uri: &str,
    ) -> Result<PluginUiSession, PluginError> {
        if !is_valid_ui_uri(resource_uri) {
            return Err(PluginError::InvalidConfig(
                "resource_uri must be a ui:// URI",
            ));
        }
        let runtime = self
            .inner
            .sandbox
            .read()
            .expect("sandbox lock poisoned")
            .as_ref()
            .map(|runtime| runtime.listener.addr)
            .ok_or(PluginError::SandboxUnavailable)?;
        let (mut permissions, csp, resource_id) = {
            let state = self.inner.state.read().expect("plugin registry poisoned");
            let Some(plugin) = state
                .plugins
                .iter()
                .find(|plugin| plugin.entry.id == plugin_id)
            else {
                return Err(PluginError::NotFound);
            };
            if !plugin.entry.enabled {
                return Err(PluginError::Disabled);
            }
            let Some(discovered) = plugin.discovered.as_ref() else {
                return Err(PluginError::NotConnected);
            };
            // A listed resource resolves by URI; a tool-declared URI that
            // `resources/list` omitted resolves through that tool's synthetic
            // id. An undeclared URI stays the existing not-found class.
            let Some(resource_id) = discovered
                .resources
                .iter()
                .find(|resource| resource.uri == resource_uri)
                .map(|resource| resource.id.clone())
                .or_else(|| {
                    discovered
                        .tools
                        .iter()
                        .filter_map(|tool| tool.ui.as_ref())
                        .find(|ui| ui.declared_only && ui.resource_uri == resource_uri)
                        .map(|ui| ui.resource_id.clone())
                })
            else {
                return Err(PluginError::NotFound);
            };
            let mut permissions: Vec<String> = Vec::new();
            let mut csp = WidgetCspDomains::default();
            for tool in &discovered.tools {
                let Some(ui) = tool.ui.as_ref() else {
                    continue;
                };
                if ui.resource_uri != resource_uri {
                    continue;
                }
                for permission in &ui.permissions {
                    if permissions.len() < MAX_PERMISSIONS && !permissions.contains(permission) {
                        permissions.push(permission.clone());
                    }
                }
                for domain in &ui.csp.connect_domains {
                    if !csp.connect_domains.contains(domain) {
                        csp.connect_domains.push(domain.clone());
                    }
                }
                for domain in &ui.csp.resource_domains {
                    if !csp.resource_domains.contains(domain) {
                        csp.resource_domains.push(domain.clone());
                    }
                }
                for domain in &ui.csp.frame_domains {
                    if !csp.frame_domains.contains(domain) {
                        csp.frame_domains.push(domain.clone());
                    }
                }
            }
            (permissions.clone(), csp, resource_id)
        };
        permissions.retain(|permission| ALLOWED_PERMISSIONS.contains(&permission.as_str()));
        let header_csp = crate::sandbox::proxy_csp(
            &csp.connect_domains,
            &csp.resource_domains,
            &csp.frame_domains,
            &self.inner.app_origin,
        );
        let descriptor_csp = UiCspDescriptor {
            connect_domains: csp.connect_domains,
            resource_domains: csp.resource_domains,
            frame_domains: csp.frame_domains,
        };
        let expires_at_ms = now_ms() + crate::sandbox::SESSION_TTL_MS;
        let descriptor = crate::sandbox::SandboxDescriptor {
            plugin_id: plugin_id.to_owned(),
            resource_uri: resource_uri.to_owned(),
            host_origin: self.inner.app_origin.clone(),
            csp: header_csp,
            permissions: permissions.clone(),
            expires_at_ms,
        };
        let token = match self.inner.sessions.create(descriptor) {
            Ok(token) => token,
            Err(crate::sandbox::SessionCreateError::Busy) => {
                return Err(PluginError::SandboxBusy {
                    retry_after_ms: crate::sandbox::SANDBOX_BUSY_RETRY_AFTER_MS,
                });
            }
            Err(crate::sandbox::SessionCreateError::Unavailable) => {
                return Err(PluginError::SandboxUnavailable);
            }
        };
        Ok(PluginUiSession {
            token: token.clone(),
            proxy_url: format!("http://{runtime}/sandbox.html?session={token}"),
            csp: descriptor_csp,
            permissions,
            resource_uri: resource_uri.to_owned(),
            resource_id,
            expires_at_ms,
        })
    }

    /// Release a widget session when its iframe is removed. The token is bound
    /// to the plugin id so one plugin cannot revoke another's session.
    pub fn release_ui_session(&self, plugin_id: &str, token: &str) -> Result<(), PluginError> {
        if !self.inner.sessions.release(plugin_id, token) {
            return Err(PluginError::NotFound);
        }
        Ok(())
    }
}

async fn discover_plugin(entry: &PluginEntry) -> Result<Discovered, PluginError> {
    let url = validate_plugin_url(&entry.url)?;
    let client = McpClient::new(&url).await?;
    let (session, _) = client.initialize().await?;
    let tools_result = client.list_tools(&session).await?;
    let resources_result = client.list_resources(&session).await?;
    let listed_uris = parse_listed_uris(&resources_result);
    let resources = parse_discovered_resources(&resources_result);
    let tools = parse_discovered_tools(&entry.id, &tools_result, &resources, &listed_uris)?;
    Ok(Discovered {
        client,
        session,
        tools,
        resources,
    })
}

fn parse_call_result(
    plugin_id: &str,
    tool: &DiscoveredTool,
    value: Value,
) -> Result<PluginToolResult, PluginError> {
    let is_error = value
        .get("isError")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let mut text = String::new();
    if let Some(contents) = value.get("content").and_then(Value::as_array) {
        for block in contents {
            if block.get("type").and_then(Value::as_str) != Some("text") {
                continue;
            }
            let Some(part) = block.get("text").and_then(Value::as_str) else {
                continue;
            };
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(part);
        }
    }
    let structured_content = value
        .get("structuredContent")
        .filter(|content| content.is_object())
        .cloned()
        .unwrap_or(Value::Null);
    let meta = value
        .get("_meta")
        .filter(|meta| meta.is_object())
        .cloned()
        .unwrap_or(Value::Null);
    let structured_size = serde_json::to_vec(&json!({
        "structured": &structured_content,
        "meta": &meta,
    }))
    .map(|encoded| encoded.len())
    .map_err(|_| PluginError::Malformed("result"))?;
    if structured_size > MAX_STRUCTURED_BYTES {
        return Err(PluginError::ResultTooLarge);
    }
    let content_text = truncate_bytes(&text, MAX_TOOL_CONTENT_BYTES);
    let ui_meta = tool
        .ui
        .as_ref()
        .map(|ui| eggui_core::WidgetUiMeta {
            prefers_border: ui.prefers_border,
            domain: ui.domain.clone(),
            csp: (!ui.csp.is_empty()).then(|| ui.csp.clone()),
        })
        .unwrap_or_default();
    Ok(PluginToolResult {
        plugin_id: plugin_id.to_owned(),
        tool: tool.name.clone(),
        content_text,
        structured_content,
        meta,
        is_error,
        ui: tool.ui.clone(),
        ui_meta,
    })
}

fn truncate_bytes(value: &str, limit: usize) -> String {
    if value.len() <= limit {
        return value.to_owned();
    }
    let mut end = limit;
    while end > 0 && !value.is_char_boundary(end) {
        end -= 1;
    }
    value[..end].to_owned()
}

// ---------------------------------------------------------------------------
// App CSP
// ---------------------------------------------------------------------------

pub(crate) const BASE_APP_CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'";

/// The tighter no-network policy for the bounded tabular worker. Both server
/// roles apply this to the same worker asset through the shared static helper.
pub(crate) const WORKER_ASSET_CSP: &str =
    "default-src 'none'; script-src 'self'; connect-src 'none'";

/// The app shell is unchanged except for `frame-src` naming the exact loopback
/// sandbox origins. Both the widget sandbox and the coding preview use the same
/// listener by default, so the list is deduplicated; no wildcard, no
/// `'unsafe-inline'`, no nonce.
pub fn app_csp(widget_origin: Option<&str>, preview_origin: Option<&str>) -> String {
    let mut frames: Vec<&str> = Vec::new();
    for origin in [widget_origin, preview_origin].into_iter().flatten() {
        let origin = origin.trim();
        if !origin.is_empty() && !frames.contains(&origin) {
            frames.push(origin);
        }
    }
    if frames.is_empty() {
        return BASE_APP_CSP.to_owned();
    }
    format!(
        "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self'; frame-src 'self' {}; object-src 'none'; base-uri 'none'; frame-ancestors 'none'",
        frames.join(" ")
    )
}

// ---------------------------------------------------------------------------
// HTTP routes
// ---------------------------------------------------------------------------

fn plugin_error_response(error: PluginError) -> Response {
    // A busy sandbox is retryable and carries a concrete delay so the client can
    // wait before its one automatic attempt. Every other typed error keeps the
    // existing `ApiError` shape.
    if let Some(retry_after_ms) = error.retry_after_ms() {
        return (
            error.status(),
            Json(json!({
                "version": eggui_core::API_VERSION,
                "code": error.class(),
                "message": error.message(),
                "retry_after_ms": retry_after_ms,
            })),
        )
            .into_response();
    }
    crate::api_error(error.status(), error.class(), &error.message())
}

#[derive(Deserialize)]
pub struct AddPluginRequest {
    id: String,
    name: String,
    url: String,
    #[serde(default = "default_plugin_enabled")]
    enabled: bool,
}

fn default_plugin_enabled() -> bool {
    true
}

pub async fn list_plugins(state: AppState) -> Response {
    Json(state.plugins.summaries()).into_response()
}

pub async fn add_plugin(state: AppState, Json(input): Json<AddPluginRequest>) -> Response {
    match state
        .plugins
        .add(input.id, input.name, input.url, input.enabled)
        .await
    {
        Ok(summary) => (StatusCode::CREATED, Json(summary)).into_response(),
        Err(error) => plugin_error_response(error),
    }
}

#[derive(Deserialize, Default)]
pub struct PatchPluginRequest {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    enabled: Option<bool>,
}

pub async fn patch_plugin(
    state: AppState,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<PatchPluginRequest>,
) -> Response {
    if input.name.is_none() && input.enabled.is_none() {
        return crate::api_error(
            StatusCode::BAD_REQUEST,
            "empty_patch",
            "Provide a plugin name and/or enabled flag.",
        );
    }
    match state.plugins.patch(&id, input.name, input.enabled).await {
        Ok(summary) => Json(summary).into_response(),
        Err(error) => plugin_error_response(error),
    }
}

pub async fn delete_plugin(state: AppState, AxumPath(id): AxumPath<String>) -> Response {
    match state.plugins.delete(&id).await {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => crate::api_error(
            StatusCode::NOT_FOUND,
            "plugin_not_found",
            "That plugin is not configured.",
        ),
        Err(error) => plugin_error_response(error),
    }
}

pub async fn test_plugin(state: AppState, AxumPath(id): AxumPath<String>) -> Response {
    match state.plugins.test(&id).await {
        Ok(summary) => Json(summary).into_response(),
        Err(error) => plugin_error_response(error),
    }
}

#[derive(Serialize)]
struct PublicUi {
    resource_id: String,
    resource_uri: String,
    csp: WidgetCspDomains,
    permissions: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    prefers_border: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    domain: Option<String>,
}

#[derive(Serialize)]
struct PublicTool {
    name: String,
    namespaced_name: String,
    description: String,
    input_schema: Value,
    visibility: Vec<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ui: Option<PublicUi>,
    /// Additive MCP safety hints; an empty object means none were declared.
    annotations: ToolAnnotations,
}

pub async fn plugin_tools(state: AppState, AxumPath(id): AxumPath<String>) -> Response {
    let Some(summary) = state.plugins.summary(&id) else {
        return plugin_error_response(PluginError::NotFound);
    };
    let tools = match state.plugins.public_tools(&id) {
        Ok(tools) => tools,
        Err(error) => return plugin_error_response(error),
    };
    let tools = tools
        .into_iter()
        .map(|tool| PublicTool {
            name: tool.name.clone(),
            namespaced_name: tool.namespaced.clone(),
            description: tool.description,
            input_schema: tool.parameters,
            visibility: tool.visibility.labels(),
            ui: tool.ui.map(|ui| PublicUi {
                resource_id: ui.resource_id,
                resource_uri: ui.resource_uri,
                csp: ui.csp,
                permissions: ui.permissions,
                prefers_border: ui.prefers_border,
                domain: ui.domain,
            }),
            annotations: tool.annotations,
        })
        .collect::<Vec<_>>();
    Json(json!({ "plugin": summary, "tools": tools })).into_response()
}

pub async fn plugin_ui_resource(
    state: AppState,
    AxumPath((id, resource)): AxumPath<(String, String)>,
) -> Response {
    match state.plugins.read_ui_resource(&id, &resource).await {
        Ok(html) => {
            let mut response = (StatusCode::OK, html).into_response();
            let headers = response.headers_mut();
            headers.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/plain; charset=utf-8"),
            );
            headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            headers.insert(
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            );
            response
        }
        Err(error) => plugin_error_response(error),
    }
}

#[derive(Deserialize)]
pub struct CallToolRequest {
    tool: String,
    #[serde(default)]
    arguments: Value,
    source: String,
    #[serde(default)]
    run_id: Option<String>,
}

pub async fn plugin_call(
    state: AppState,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<CallToolRequest>,
) -> Response {
    let source = match input.source.as_str() {
        "model" => ToolSource::Model,
        "widget" => ToolSource::Widget,
        _ => {
            return crate::api_error(
                StatusCode::BAD_REQUEST,
                "invalid_source",
                "source must be \"model\" or \"widget\".",
            );
        }
    };
    // A tool with no parameters may omit `arguments`; anything else must be an
    // object so a widget cannot smuggle a command, URL, or path shape.
    let arguments = if input.arguments.is_null() {
        json!({})
    } else {
        input.arguments.clone()
    };
    if !arguments.is_object() {
        return crate::api_error(
            StatusCode::BAD_REQUEST,
            "invalid_arguments",
            "arguments must be a JSON object.",
        );
    }
    if source == ToolSource::Model {
        // The model path runs inside `dispatch_run`; a same-origin route call
        // claiming `model` is only accepted for a real opted-in run. Widgets
        // cannot reach this origin, but defense in depth costs one lookup.
        let Some(run_id) = input.run_id.clone().filter(|run_id| !run_id.is_empty()) else {
            return crate::api_error(
                StatusCode::BAD_REQUEST,
                "missing_run_id",
                "A model call requires run_id.",
            );
        };
        let run = match state.store.get_run(run_id).await {
            Ok(Some(run)) => run,
            Ok(None) => {
                return crate::api_error(
                    StatusCode::NOT_FOUND,
                    "run_not_found",
                    "That run was not found.",
                );
            }
            Err(_) => return store_error(),
        };
        match state.store.get_conversation(run.conversation_id).await {
            Ok(Some(detail)) if detail.conversation.model_plugins => {}
            Ok(Some(_)) => return plugin_error_response(PluginError::Visibility),
            Ok(None) => {
                return crate::api_error(
                    StatusCode::NOT_FOUND,
                    "conversation_not_found",
                    "That conversation was not found.",
                );
            }
            Err(_) => return store_error(),
        }
    }
    match state
        .plugins
        .call_tool(&id, &input.tool, arguments, source)
        .await
    {
        Ok(result) => Json(call_result_json(&result)).into_response(),
        Err(error) => plugin_error_response(error),
    }
}

fn call_result_json(result: &PluginToolResult) -> Value {
    let text = if result.content_text.is_empty() {
        String::new()
    } else {
        result.content_text.clone()
    };
    json!({
        "content": if text.is_empty() {
            Value::Array(Vec::new())
        } else {
            json!([{ "type": "text", "text": text }])
        },
        "structuredContent": result.structured_content,
        "_meta": result.meta,
        "isError": result.is_error,
    })
}

#[derive(Deserialize)]
pub struct UiSessionRequest {
    resource_uri: String,
}

pub async fn create_ui_session(
    state: AppState,
    AxumPath(id): AxumPath<String>,
    Json(input): Json<UiSessionRequest>,
) -> Response {
    match state.plugins.create_ui_session(&id, &input.resource_uri) {
        Ok(session) => Json(session).into_response(),
        Err(error) => plugin_error_response(error),
    }
}

pub async fn release_ui_session(
    state: AppState,
    AxumPath((id, token)): AxumPath<(String, String)>,
) -> Response {
    match state.plugins.release_ui_session(&id, &token) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => plugin_error_response(error),
    }
}

#[cfg(test)]
pub(crate) fn test_host(config_path: PathBuf, app_origin: &str) -> PluginHost {
    PluginHost::load(config_path, app_origin.to_owned(), None)
        .expect("test plugin host config should be valid")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    #[test]
    fn plugin_ids_and_urls_are_restricted_to_loopback_http() {
        assert!(validate_plugin_id("local-weather_2").is_ok());
        assert!(validate_plugin_id("Local").is_err());
        assert!(validate_plugin_id("").is_err());
        assert!(validate_plugin_id(&"a".repeat(65)).is_err());

        for valid in [
            "http://127.0.0.1:8765/mcp",
            "http://[::1]:8765/mcp",
            "http://localhost:8765",
        ] {
            assert!(validate_plugin_url(valid).is_ok(), "{valid}");
        }
        for invalid in [
            "https://127.0.0.1:8765/mcp",
            "http://192.168.1.5:8765/mcp",
            "http://example.com:8765/mcp",
            "http://user:secret@127.0.0.1:8765/mcp",
            "http://127.0.0.1:8765/mcp?x=1",
            "http://127.0.0.1:8765/mcp#frag",
            "http://127.0.0.1/mcp",
            "ws://127.0.0.1:8765/mcp",
        ] {
            assert!(validate_plugin_url(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn csp_domains_accept_origins_and_reject_paths_wildcards_and_credentials() {
        assert_eq!(
            validate_csp_origin("https://api.example.com", true).unwrap(),
            "https://api.example.com"
        );
        assert_eq!(
            validate_csp_origin("https://*.example.com", false).unwrap(),
            "https://*.example.com"
        );
        assert_eq!(
            validate_csp_origin("wss://socket.example.com:8443", true).unwrap(),
            "wss://socket.example.com:8443"
        );
        assert!(validate_csp_origin("wss://socket.example.com", true).is_ok());
        assert!(validate_csp_origin("wss://socket.example.com", false).is_err());
        assert_eq!(
            validate_csp_origin("http://[::1]:9000", false).unwrap(),
            "http://[::1]:9000"
        );
        for invalid in [
            "*",
            "https://*",
            "https://**.example.com",
            "https://user:pass@example.com",
            "https://example.com/path",
            "https://example.com?x=1",
            "ws://socket.example.com",
            "ftp://example.com",
            "https://example.com:0",
            "https://example.com:99999",
            "https://exa mple.com",
        ] {
            assert!(
                validate_csp_origin(invalid, true).is_err(),
                "{invalid} should be rejected"
            );
        }
    }

    #[test]
    fn visibility_absent_means_model_and_app_and_empty_is_rejected() {
        assert_eq!(parse_visibility(None).unwrap(), ToolVisibility::both());
        assert_eq!(
            parse_visibility(Some(&json!(["model"]))).unwrap(),
            ToolVisibility {
                model: true,
                app: false
            }
        );
        assert_eq!(
            parse_visibility(Some(&json!(["app"]))).unwrap(),
            ToolVisibility {
                model: false,
                app: true
            }
        );
        assert_eq!(
            parse_visibility(Some(&json!(["model", "app"]))).unwrap(),
            ToolVisibility::both()
        );
        assert!(parse_visibility(Some(&json!([]))).is_err());
        assert!(parse_visibility(Some(&json!("model"))).is_err());
    }

    #[test]
    fn permissions_are_limited_to_clipboard_in_v1() {
        let parsed = parse_permissions(Some(&json!([
            "clipboardWrite",
            "camera",
            "microphone",
            "geolocation",
            "clipboardRead"
        ])))
        .unwrap();
        assert_eq!(parsed, vec!["clipboardWrite", "clipboardRead"]);
    }

    #[test]
    fn discovery_caps_tools_names_and_skips_duplicates_and_bad_schemas() {
        let resources = vec![DiscoveredResource {
            id: resource_id("ui://weather/current"),
            uri: "ui://weather/current".into(),
            name: "Current".into(),
            mime_type: UI_MIME.into(),
        }];
        let mut tools = (0..65)
            .map(|index| {
                json!({
                    "name": format!("tool_{index}"),
                    "description": "ok",
                    "inputSchema": {"type": "object"}
                })
            })
            .collect::<Vec<_>>();
        tools[0]["name"] = json!("weather");
        tools[0]["_meta"] = json!({"ui": {"resourceUri": "ui://weather/current"}});
        tools[1]["name"] = json!("weather");
        tools[2]["name"] = json!("bad name!");
        tools[3]["inputSchema"] = json!("not an object");
        tools[4]["inputSchema"] =
            json!({"type": "object", "pad": "x".repeat(MAX_TOOL_SCHEMA_BYTES)});
        let result = json!({ "tools": tools });
        let parsed =
            parse_discovered_tools("local-weather", &result, &resources, &HashSet::new()).unwrap();
        // The 65th entry is dropped by the per-plugin cap, then the duplicate
        // name, invalid name, and two bad schemas are skipped.
        assert_eq!(parsed.len(), MAX_TOOLS_PER_PLUGIN - 4);
        assert_eq!(parsed[0].namespaced, "plugin__local-weather__weather");
        assert!(parsed[0].ui.is_some());
        assert_eq!(
            parsed[0].ui.as_ref().unwrap().resource_uri,
            "ui://weather/current"
        );
    }

    #[test]
    fn tool_annotations_are_parsed_and_malformed_values_are_none() {
        let tools = parse_discovered_tools(
            "p",
            &json!({"tools": [
                {
                    "name": "read_only",
                    "inputSchema": {"type": "object"},
                    "annotations": {
                        "readOnlyHint": true,
                        "destructiveHint": false,
                        "idempotentHint": true,
                        "openWorldHint": false
                    }
                },
                {"name": "absent", "inputSchema": {"type": "object"}},
                {"name": "not_an_object", "inputSchema": {"type": "object"}, "annotations": "yes"},
                {
                    "name": "wrong_types",
                    "inputSchema": {"type": "object"},
                    "annotations": {"readOnlyHint": "true", "destructiveHint": 1}
                }
            ]}),
            &[],
            &HashSet::new(),
        )
        .unwrap();
        assert_eq!(tools.len(), 4);

        let annotated = &tools[0].annotations;
        assert_eq!(annotated.read_only_hint, Some(true));
        assert_eq!(annotated.destructive_hint, Some(false));
        assert_eq!(annotated.idempotent_hint, Some(true));
        assert_eq!(annotated.open_world_hint, Some(false));

        // Missing and malformed annotations degrade to `None`, never an error.
        for tool in &tools[1..] {
            assert_eq!(tool.annotations, ToolAnnotations::default());
        }
    }

    #[test]
    fn public_tool_annotations_serialize_as_mcp_camel_case() {
        let tool = PublicTool {
            name: "delete_booking".into(),
            namespaced_name: "plugin__p__delete_booking".into(),
            description: "Deletes a booking.".into(),
            input_schema: json!({"type": "object"}),
            visibility: vec!["model", "app"],
            ui: None,
            annotations: ToolAnnotations {
                read_only_hint: None,
                destructive_hint: Some(true),
                idempotent_hint: Some(false),
                open_world_hint: None,
            },
        };
        let value = serde_json::to_value(&tool).unwrap();
        assert_eq!(value["annotations"]["destructiveHint"], true);
        assert_eq!(value["annotations"]["idempotentHint"], false);
        assert!(value["annotations"].get("readOnlyHint").is_none());
        assert!(value["annotations"].get("openWorldHint").is_none());

        let empty = serde_json::to_value(ToolAnnotations::default()).unwrap();
        assert_eq!(empty, json!({}));
    }

    #[test]
    fn annotation_precedence_inputs_survive_discovery() {
        // The client applies destructiveHint > readOnlyHint > name heuristic;
        // the server preserves the distinct hints it received.
        let tools = parse_discovered_tools(
            "p",
            &json!({"tools": [
                {
                    "name": "both",
                    "inputSchema": {"type": "object"},
                    "annotations": {"readOnlyHint": true, "destructiveHint": true}
                },
                {
                    "name": "read_only",
                    "inputSchema": {"type": "object"},
                    "annotations": {"readOnlyHint": true}
                },
                {
                    "name": "destructive",
                    "inputSchema": {"type": "object"},
                    "annotations": {"destructiveHint": true}
                }
            ]}),
            &[],
            &HashSet::new(),
        )
        .unwrap();
        assert_eq!(tools[0].annotations.read_only_hint, Some(true));
        assert_eq!(tools[0].annotations.destructive_hint, Some(true));
        assert_eq!(tools[1].annotations.read_only_hint, Some(true));
        assert_eq!(tools[1].annotations.destructive_hint, None);
        assert_eq!(tools[2].annotations.read_only_hint, None);
        assert_eq!(tools[2].annotations.destructive_hint, Some(true));
    }

    #[test]
    fn discovery_ignores_unknown_mime_and_app_only_visibility_is_preserved() {
        let resources = parse_discovered_resources(&json!({
            "resources": [
                {"uri": "ui://x/a", "mimeType": "text/html;profile=mcp-app"},
                {"uri": "ui://x/b", "mimeType": "text/plain"},
                {"uri": "https://example.com/x", "mimeType": "text/html;profile=mcp-app"}
            ]
        }));
        assert_eq!(resources.len(), 1);
        assert_eq!(resources[0].uri, "ui://x/a");
        let tools = parse_discovered_tools(
            "p",
            &json!({"tools": [{
                "name": "app_only",
                "inputSchema": {"type": "object"},
                "_meta": {"ui": {"resourceUri": "ui://x/a", "visibility": ["app"]}}
            }]}),
            &resources,
            &parse_listed_uris(&json!({
                "resources": [
                    {"uri": "ui://x/a", "mimeType": "text/html;profile=mcp-app"},
                    {"uri": "ui://x/b", "mimeType": "text/plain"}
                ]
            })),
        )
        .unwrap();
        assert_eq!(
            tools[0].visibility,
            ToolVisibility {
                model: false,
                app: true
            }
        );
    }

    #[test]
    fn a_tool_pointing_at_an_unlisted_resource_keeps_a_synthetic_id() {
        let tools = parse_discovered_tools(
            "p",
            &json!({"tools": [{
                "name": "t",
                "inputSchema": {"type": "object"},
                "_meta": {"ui": {"resourceUri": "ui://missing/x"}}
            }]}),
            &[],
            &HashSet::new(),
        )
        .unwrap();
        let ui = tools[0].ui.as_ref().expect("declared-only UI metadata");
        assert!(ui.declared_only);
        assert_eq!(ui.resource_uri, "ui://missing/x");
        // The id is derived, stable, and URL-safe; the raw URI stays out of it.
        let digest = Sha256::digest(b"ui://missing/x");
        let hex = digest
            .iter()
            .take(8)
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        assert_eq!(ui.resource_id, format!("uri:{hex}"));
        assert_eq!(ui.resource_id, synthetic_resource_id("ui://missing/x"));
        assert_eq!(ui.resource_id.len(), "uri:".len() + 16);
        assert!(
            ui.resource_id.strip_prefix("uri:").is_some_and(
                |hex| hex.len() == 16 && hex.bytes().all(|byte| byte.is_ascii_hexdigit())
            )
        );
        assert!(!ui.resource_id.contains("missing"));
        assert!(tools[0].visibility.app);
    }

    #[test]
    fn app_only_visibility_survives_a_missing_or_unlisted_ui_resource() {
        let absent = parse_discovered_tools(
            "p",
            &json!({"tools": [{
                "name": "app_only",
                "inputSchema": {"type": "object"},
                "_meta": {"ui": {"visibility": ["app"]}}
            }]}),
            &[],
            &HashSet::new(),
        )
        .unwrap();
        assert_eq!(absent.len(), 1);
        assert!(absent[0].ui.is_none());
        assert_eq!(
            absent[0].visibility,
            ToolVisibility {
                model: false,
                app: true
            }
        );

        let unlisted = parse_discovered_tools(
            "p",
            &json!({"tools": [{
                "name": "unlisted",
                "inputSchema": {"type": "object"},
                "_meta": {"ui": {"resourceUri": "ui://missing/x", "visibility": ["app"]}}
            }]}),
            &[],
            &HashSet::new(),
        )
        .unwrap();
        assert_eq!(unlisted.len(), 1);
        // The unlisted URI keeps its widget metadata instead of degrading to a
        // text-only tool.
        assert!(unlisted[0].ui.as_ref().is_some_and(|ui| ui.declared_only));
        assert_eq!(
            unlisted[0].visibility,
            ToolVisibility {
                model: false,
                app: true
            }
        );
    }

    #[test]
    fn initialize_params_carry_the_ui_extension_capability() {
        let params = json!({
            "protocolVersion": MCP_PROTOCOL_VERSION,
            "capabilities": {
                "extensions": {
                    UI_EXTENSION: { "mimeTypes": [UI_MIME] }
                }
            },
            "clientInfo": {
                "name": "EggUI",
                "version": env!("CARGO_PKG_VERSION")
            }
        });
        assert_eq!(params["protocolVersion"], "2026-01-26");
        assert_eq!(
            params["capabilities"]["extensions"][UI_EXTENSION]["mimeTypes"][0],
            UI_MIME
        );
    }

    #[test]
    fn sse_responses_are_parsed_and_filtered_by_request_id() {
        let body =
            b"event: message\ndata: {\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"tools\":[]}}\n\n";
        let parsed = parse_sse_body(body, Some(2)).unwrap();
        assert_eq!(parsed["result"]["tools"], json!([]));
        assert!(parse_sse_body(body, Some(9)).is_err());
        assert!(parse_sse_body(b"data: not json\n\n", Some(2)).is_err());
    }

    #[test]
    fn app_csp_adds_only_the_exact_frame_origins() {
        // No widget, no preview: the base policy and no `frame-src` at all.
        let base = app_csp(None, None);
        assert!(!base.contains("frame-src"));
        assert!(base.contains("frame-ancestors 'none'"));
        assert_eq!(base, BASE_APP_CSP);

        // Plugins only.
        let plugins_only = app_csp(Some("http://127.0.0.1:4174"), None);
        assert!(plugins_only.contains("frame-src 'self' http://127.0.0.1:4174;"));
        assert!(!plugins_only.contains("frame-src *"));
        assert!(plugins_only.contains("frame-ancestors 'none'"));
        assert!(!plugins_only.contains("unsafe-inline"));

        // Preview only. This is the case the M004 plan calls out: the app
        // shell must allow the preview origin even with no plugin configured.
        let preview_only = app_csp(None, Some("http://127.0.0.1:4175"));
        assert!(preview_only.contains("frame-src 'self' http://127.0.0.1:4175;"));
        assert!(preview_only.contains("frame-ancestors 'none'"));
        assert_ne!(preview_only, BASE_APP_CSP);

        // Both, including the production default where the widget sandbox and
        // the preview share one listener: the origin appears exactly once.
        let both = app_csp(Some("http://127.0.0.1:4174"), Some("http://127.0.0.1:4175"));
        assert!(both.contains("frame-src 'self' http://127.0.0.1:4174 http://127.0.0.1:4175;"));
        let shared = app_csp(Some("http://127.0.0.1:4174"), Some("http://127.0.0.1:4174"));
        assert!(shared.contains("frame-src 'self' http://127.0.0.1:4174;"));
        assert_eq!(shared.matches("http://127.0.0.1:4174").count(), 1);
    }

    #[test]
    fn call_results_keep_structured_content_out_of_content_text() {
        let tool = DiscoveredTool {
            name: "get_weather".into(),
            namespaced: "plugin__p__get_weather".into(),
            description: String::new(),
            parameters: json!({"type": "object"}),
            visibility: ToolVisibility::both(),
            ui: Some(UiMeta {
                resource_id: resource_id("ui://weather/current"),
                resource_uri: "ui://weather/current".into(),
                declared_only: false,
                visibility: ToolVisibility::both(),
                csp: WidgetCspDomains::default(),
                permissions: vec![],
                prefers_border: Some(true),
                domain: None,
            }),
            annotations: ToolAnnotations::default(),
        };
        let result = parse_call_result(
            "p",
            &tool,
            json!({
                "content": [{"type": "text", "text": "18 C"}],
                "structuredContent": {"temperature": 18},
                "_meta": {"source": "weather-api"}
            }),
        )
        .unwrap();
        assert_eq!(result.content_text, "18 C");
        assert_eq!(result.structured_content["temperature"], 18);
        assert_eq!(result.ui_meta.prefers_border, Some(true));
        assert!(result.ui_meta.csp.is_none());
    }

    async fn fixture_host(
        mode: super::fixture::FixtureMode,
    ) -> (tempfile::TempDir, super::fixture::FixturePlugin, PluginHost) {
        let directory = tempfile::tempdir().unwrap();
        let fixture = super::fixture::start(mode).await;
        let host = test_host(
            directory.path().join("plugins.toml"),
            "http://127.0.0.1:4173",
        );
        host.add(
            "fixture".into(),
            "Fixture plugin".into(),
            fixture.url.clone(),
            true,
        )
        .await
        .unwrap();
        (directory, fixture, host)
    }

    fn resource_id_of(host: &PluginHost) -> String {
        let state = host.inner.state.read().unwrap();
        state.plugins[0].discovered.as_ref().unwrap().resources[0]
            .id
            .clone()
    }

    #[tokio::test]
    async fn discovery_reads_tools_resources_and_ui_meta() {
        let (_directory, fixture, host) = fixture_host(super::fixture::FixtureMode::Full).await;
        let summary = host.summary("fixture").unwrap();
        assert!(summary.connected);
        assert_eq!(summary.tool_count, 2);
        assert!(summary.last_error_class.is_none());

        // The initialize request advertises the MCP Apps UI extension.
        let initialization = fixture.initialization.lock().unwrap().clone().unwrap();
        assert_eq!(initialization["protocolVersion"], "2026-01-26");
        assert_eq!(
            initialization["capabilities"]["extensions"][UI_EXTENSION]["mimeTypes"][0],
            UI_MIME
        );

        let tools = host.public_tools("fixture").unwrap();
        let weather = tools
            .iter()
            .find(|tool| tool.name == "get_weather")
            .unwrap();
        let ui = weather.ui.as_ref().unwrap();
        assert_eq!(ui.resource_uri, "ui://weather/current");
        assert_eq!(ui.permissions, vec!["clipboardWrite"]);
        assert_eq!(ui.prefers_border, Some(true));
        assert_eq!(ui.csp.connect_domains, vec!["https://api.example.com"]);
        assert_eq!(ui.csp.resource_domains, vec!["https://cdn.example.com"]);
        assert_eq!(weather.namespaced, "plugin__fixture__get_weather");
        assert_eq!(weather.annotations.read_only_hint, Some(true));
        assert_eq!(weather.annotations.idempotent_hint, Some(true));
        assert_eq!(weather.annotations.destructive_hint, None);

        let id = resource_id_of(&host);
        assert_eq!(ui.resource_id, id);
        let html = host.read_ui_resource("fixture", &id).await.unwrap();
        assert!(html.contains("18 C"));
        // Second read hits the in-memory cache.
        assert_eq!(host.read_ui_resource("fixture", &id).await.unwrap(), html);
        assert!(host.inner.resources.read().unwrap().len() == 1);
    }

    #[tokio::test]
    async fn discovery_without_ui_keeps_text_tools() {
        let (_directory, _fixture, host) = fixture_host(super::fixture::FixtureMode::NoUi).await;
        let tools = host.public_tools("fixture").unwrap();
        assert_eq!(tools.len(), 2);
        assert!(tools.iter().all(|tool| tool.ui.is_none()));
        let model = host.model_tools();
        assert_eq!(model.len(), 2);
        assert!(model.iter().all(|tool| tool.tool.ui.is_none()));
    }

    #[tokio::test]
    async fn unknown_resource_mime_is_not_discovered() {
        let (_directory, _fixture, host) =
            fixture_host(super::fixture::FixtureMode::UnknownMime).await;
        let tools = host.public_tools("fixture").unwrap();
        let weather = tools
            .iter()
            .find(|tool| tool.name == "get_weather")
            .unwrap();
        assert!(weather.ui.is_none());
        let state = host.inner.state.read().unwrap();
        assert!(
            state.plugins[0]
                .discovered
                .as_ref()
                .unwrap()
                .resources
                .is_empty()
        );
    }

    #[tokio::test]
    async fn oversized_tool_schema_is_not_advertised() {
        let (_directory, _fixture, host) =
            fixture_host(super::fixture::FixtureMode::OversizedSchema).await;
        assert_eq!(host.summary("fixture").unwrap().tool_count, 0);
        assert!(host.model_tools().is_empty());
    }

    #[tokio::test]
    async fn tools_are_capped_at_sixty_four_and_duplicates_collapse() {
        let (_directory, _fixture, host) =
            fixture_host(super::fixture::FixtureMode::SixtyFiveTools).await;
        assert_eq!(host.summary("fixture").unwrap().tool_count, 64);
        let (_directory, _fixture, host) =
            fixture_host(super::fixture::FixtureMode::DuplicateNames).await;
        assert_eq!(host.summary("fixture").unwrap().tool_count, 1);
    }

    #[tokio::test]
    async fn oversized_and_hostile_resources_are_refused_before_caching() {
        for mode in [
            super::fixture::FixtureMode::OversizedResource,
            super::fixture::FixtureMode::HostileResource,
        ] {
            let (_directory, _fixture, host) = fixture_host(mode).await;
            let id = resource_id_of(&host);
            let error = host.read_ui_resource("fixture", &id).await.unwrap_err();
            // 600 KiB exceeds the 512 KiB resource cap; 2 MiB also exceeds the
            // bounded transport body, which is refused earlier.
            assert!(
                matches!(
                    error,
                    PluginError::ResultTooLarge | PluginError::ResponseTooLarge
                ),
                "unexpected {error:?}"
            );
            assert_eq!(host.inner.resources.read().unwrap().len(), 0);
        }
    }

    #[tokio::test]
    async fn a_declared_unlisted_resource_keeps_app_visibility_and_a_synthetic_id() {
        let (_directory, _fixture, host) =
            fixture_host(super::fixture::FixtureMode::UnlistedResource).await;
        let expected = format!("uri:{}", resource_id("ui://weather/unlisted"));

        let tools = host.public_tools("fixture").unwrap();
        let weather = tools
            .iter()
            .find(|tool| tool.name == "get_weather")
            .unwrap();
        // The unlisted URI keeps the widget, and the tool stays app-visible.
        assert!(weather.visibility.app);
        let ui = weather.ui.as_ref().expect("declared-only UI metadata");
        assert_eq!(ui.resource_uri, "ui://weather/unlisted");
        assert_eq!(ui.resource_id, expected);
        assert!(!ui.resource_id.contains("weather"));
        {
            let state = host.inner.state.read().unwrap();
            let discovered = state.plugins[0].discovered.as_ref().unwrap();
            let declared = discovered
                .tools
                .iter()
                .find(|tool| tool.name == "get_weather")
                .and_then(|tool| tool.ui.as_ref())
                .unwrap();
            assert!(declared.declared_only);
        }

        // Re-discovery derives the same id: it is a function of the URI only.
        host.test("fixture").await.unwrap();
        let again = host.public_tools("fixture").unwrap();
        let again = again
            .iter()
            .find(|tool| tool.name == "get_weather")
            .and_then(|tool| tool.ui.as_ref())
            .unwrap();
        assert_eq!(again.resource_id, expected);
    }

    #[tokio::test]
    async fn read_ui_resource_resolves_a_declared_unlisted_uri() {
        let (_directory, fixture, host) =
            fixture_host(super::fixture::FixtureMode::UnlistedResource).await;
        let id = format!("uri:{}", resource_id("ui://weather/unlisted"));
        let html = host.read_ui_resource("fixture", &id).await.unwrap();
        assert!(html.contains("18 C"));
        assert_eq!(fixture.resource_reads.load(Ordering::SeqCst), 1);
        // The document is cached under the synthetic id, not under the URI.
        assert_eq!(host.read_ui_resource("fixture", &id).await.unwrap(), html);
        assert_eq!(fixture.resource_reads.load(Ordering::SeqCst), 1);
        assert_eq!(host.inner.resources.read().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn declared_unlisted_resources_enforce_mime_and_size_before_caching() {
        let (_directory, _fixture, host) =
            fixture_host(super::fixture::FixtureMode::UnlistedResource).await;
        let wrong_mime = format!("uri:{}", resource_id("ui://weather/unlisted-wrong-mime"));
        assert_eq!(
            host.read_ui_resource("fixture", &wrong_mime)
                .await
                .unwrap_err(),
            PluginError::Malformed("ui resource mime")
        );
        let oversized = format!("uri:{}", resource_id("ui://weather/unlisted-oversized"));
        assert_eq!(
            host.read_ui_resource("fixture", &oversized)
                .await
                .unwrap_err(),
            PluginError::ResultTooLarge
        );
        // A failed read is never cached.
        assert_eq!(host.inner.resources.read().unwrap().len(), 0);
    }

    #[tokio::test]
    async fn an_undeclared_ui_uri_is_rejected_with_not_found() {
        let directory = tempfile::tempdir().unwrap();
        let fixture = super::fixture::start(super::fixture::FixtureMode::UnlistedResource).await;
        let host = PluginHost::load(
            directory.path().join("plugins.toml"),
            "http://127.0.0.1:4173".into(),
            Some(free_loopback_addr()),
        )
        .unwrap();
        host.add(
            "fixture".into(),
            "Fixture plugin".into(),
            fixture.url.clone(),
            true,
        )
        .await
        .unwrap();

        // A tool-declared URI gets a session that names the synthetic id.
        let session = host
            .create_ui_session("fixture", "ui://weather/unlisted")
            .unwrap();
        assert_eq!(
            session.resource_id,
            format!("uri:{}", resource_id("ui://weather/unlisted"))
        );
        host.release_ui_session("fixture", &session.token).unwrap();

        // A URI no tool declared stays the existing not-found class, even when
        // it looks like a plausible `ui://` document.
        for uri in ["ui://weather/current", "ui://weather/unknown"] {
            assert_eq!(
                host.create_ui_session("fixture", uri).unwrap_err(),
                PluginError::NotFound
            );
        }
        assert_eq!(
            host.read_ui_resource("fixture", "uri:0000000000000000")
                .await
                .unwrap_err(),
            PluginError::NotFound
        );
    }

    #[tokio::test]
    async fn redirects_are_not_followed_and_report_a_typed_class() {
        let (_directory, _fixture, host) =
            fixture_host(super::fixture::FixtureMode::Redirect).await;
        let summary = host.summary("fixture").unwrap();
        assert!(!summary.connected);
        assert_eq!(summary.last_error_class.as_deref(), Some("redirected"));
        assert_eq!(
            host.test("fixture").await.unwrap_err(),
            PluginError::Redirected
        );
    }

    #[tokio::test]
    async fn a_down_plugin_returns_a_transport_class() {
        let (_directory, mut fixture, host) = fixture_host(super::fixture::FixtureMode::Full).await;
        fixture.stop();
        tokio::time::sleep(Duration::from_millis(100)).await;
        let error = host.test("fixture").await.unwrap_err();
        assert_eq!(error.class(), "transport");
        assert_eq!(
            host.summary("fixture").unwrap().last_error_class.as_deref(),
            Some("transport")
        );
    }

    #[tokio::test]
    async fn proxy_environment_cannot_reroute_loopback_plugin_rpc() {
        // A proxy in the environment must not receive loopback plugin traffic.
        // SAFETY: the Rust test suite runs this binary single-threaded, and
        // the variables are restored before the test returns.
        unsafe {
            std::env::set_var("HTTP_PROXY", "http://127.0.0.1:1");
            std::env::set_var("HTTPS_PROXY", "http://127.0.0.1:1");
            std::env::set_var("ALL_PROXY", "http://127.0.0.1:1");
        }
        let (_directory, _fixture, host) = fixture_host(super::fixture::FixtureMode::Full).await;
        let summary = host.summary("fixture").unwrap();
        unsafe {
            std::env::remove_var("HTTP_PROXY");
            std::env::remove_var("HTTPS_PROXY");
            std::env::remove_var("ALL_PROXY");
        }
        assert!(
            summary.connected,
            "proxy env rerouted loopback traffic: {:?}",
            summary.last_error_class
        );
    }

    #[tokio::test]
    async fn discovery_times_out_with_a_typed_class() {
        let directory = tempfile::tempdir().unwrap();
        let fixture = super::fixture::start(super::fixture::FixtureMode::Slow).await;
        let config = directory.path().join("plugins.toml");
        std::fs::write(
            &config,
            format!(
                "[[plugin]]\nid = \"fixture\"\nname = \"Fixture\"\nurl = \"{}\"\nenabled = true\n",
                fixture.url
            ),
        )
        .unwrap();
        let host = PluginHost::load(config, "http://127.0.0.1:4173".into(), None).unwrap();
        let error = host
            .discover_with_timeout("fixture", Duration::from_millis(200))
            .await
            .unwrap_err();
        assert_eq!(error, PluginError::Timeout);
        assert_eq!(
            host.summary("fixture").unwrap().last_error_class.as_deref(),
            Some("timeout")
        );
    }

    #[tokio::test]
    async fn a_call_returns_content_structured_metadata_and_ui_meta() {
        let (_directory, fixture, host) = fixture_host(super::fixture::FixtureMode::Full).await;
        let result = host
            .call_tool(
                "fixture",
                "get_weather",
                json!({"location": "Berlin"}),
                ToolSource::Model,
            )
            .await
            .unwrap();
        assert_eq!(result.content_text, "18 C and cloudy in Berlin.");
        assert_eq!(result.structured_content["temperature"], 18);
        assert_eq!(result.meta["source"], "weather-api");
        assert_eq!(result.ui_meta.prefers_border, Some(true));
        assert!(!result.is_error);
        assert_eq!(fixture.calls.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(*fixture.session_seen.lock().unwrap());
    }

    #[tokio::test]
    async fn widget_source_reaches_app_only_tools_and_model_source_does_not() {
        let (_directory, _fixture, host) = fixture_host(super::fixture::FixtureMode::AppOnly).await;
        assert!(host.model_tools().is_empty());
        assert_eq!(
            host.call_tool(
                "fixture",
                "get_weather",
                json!({"location": "Berlin"}),
                ToolSource::Model,
            )
            .await
            .unwrap_err(),
            PluginError::Visibility
        );
        assert!(
            host.call_tool(
                "fixture",
                "get_weather",
                json!({"location": "Berlin"}),
                ToolSource::Widget,
            )
            .await
            .is_ok()
        );
    }

    #[tokio::test]
    async fn tool_errors_are_results_not_transport_failures() {
        let (_directory, _fixture, host) =
            fixture_host(super::fixture::FixtureMode::FailTool).await;
        let result = host
            .call_tool("fixture", "fail", json!({}), ToolSource::Model)
            .await
            .unwrap();
        assert!(result.is_error);
        assert_eq!(result.content_text, "The fixture tool failed.");
    }

    #[tokio::test]
    async fn oversized_call_arguments_are_rejected_before_the_plugin() {
        let (_directory, fixture, host) = fixture_host(super::fixture::FixtureMode::Full).await;
        let arguments = json!({"pad": "x".repeat(70 * 1024)});
        assert_eq!(
            host.call_tool("fixture", "echo", arguments, ToolSource::Model)
                .await
                .unwrap_err(),
            PluginError::ArgumentsTooLarge
        );
        assert_eq!(fixture.calls.load(std::sync::atomic::Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn config_is_private_validated_and_round_trips() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("plugins.toml");
        let host = test_host(path.clone(), "http://127.0.0.1:4173");
        let fixture = super::fixture::start(super::fixture::FixtureMode::Full).await;
        host.add(
            "fixture".into(),
            "Fixture plugin".into(),
            fixture.url.clone(),
            true,
        )
        .await
        .unwrap();
        let raw = std::fs::read_to_string(&path).unwrap();
        let parsed: PluginsFile = toml::from_str(&raw).unwrap();
        assert_eq!(parsed.plugin.len(), 1);
        assert_eq!(parsed.plugin[0].id, "fixture");
        assert!(parsed.plugin[0].enabled);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        assert_eq!(
            host.add("fixture".into(), "Again".into(), fixture.url.clone(), true)
                .await
                .unwrap_err(),
            PluginError::DuplicateId
        );
        for (id, name, url) in [
            ("Bad Id", "Bad", fixture.url.clone()),
            ("ok", "", fixture.url.clone()),
            ("ok2", "Name", "http://192.168.0.2:9000/mcp".into()),
        ] {
            assert!(host.add(id.into(), name.into(), url, true).await.is_err());
        }

        // A reload sees the persisted entry.
        let reloaded =
            PluginHost::load(path.clone(), "http://127.0.0.1:4173".into(), None).unwrap();
        assert_eq!(reloaded.summaries().len(), 1);
        assert!(!reloaded.has_sandbox());

        // Disabling drops the connection; removing deletes the file entry.
        let summary = host.patch("fixture", None, Some(false)).await.unwrap();
        assert!(!summary.enabled);
        assert!(!summary.connected);
        assert_eq!(summary.tool_count, 0);
        assert!(host.delete("fixture").await.unwrap());
        assert!(!host.delete("fixture").await.unwrap());
        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(!raw.contains("fixture"));
    }

    fn free_loopback_addr() -> SocketAddr {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap()
    }

    #[tokio::test]
    async fn ui_session_is_a_bound_proxy_url_with_the_widget_csp() {
        let directory = tempfile::tempdir().unwrap();
        let fixture = super::fixture::start(super::fixture::FixtureMode::Full).await;
        let addr = free_loopback_addr();
        let host = PluginHost::load(
            directory.path().join("plugins.toml"),
            "http://127.0.0.1:4173".into(),
            Some(addr),
        )
        .unwrap();
        host.add(
            "fixture".into(),
            "Fixture plugin".into(),
            fixture.url.clone(),
            true,
        )
        .await
        .unwrap();
        assert!(host.has_sandbox());
        assert_eq!(
            host.widget_origin().as_deref(),
            Some(format!("http://{addr}").as_str())
        );
        assert!(
            app_csp(host.widget_origin().as_deref(), None)
                .contains(&format!("frame-src 'self' http://{addr}"))
        );

        let session = host
            .create_ui_session("fixture", "ui://weather/current")
            .unwrap();
        assert!(session.token.len() >= 32);
        assert!(
            session
                .proxy_url
                .starts_with(&format!("http://{addr}/sandbox.html?session="))
        );
        assert_eq!(session.resource_uri, "ui://weather/current");
        assert!(!session.resource_id.is_empty());
        assert_eq!(session.permissions, vec!["clipboardWrite"]);
        assert_eq!(session.csp.connect_domains, vec!["https://api.example.com"]);
        assert_eq!(
            session.csp.resource_domains,
            vec!["https://cdn.example.com"]
        );
        assert!(session.csp.frame_domains.is_empty());
        assert!(session.expires_at_ms > now_ms());

        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let page = client.get(&session.proxy_url).send().await.unwrap();
        assert_eq!(page.status(), StatusCode::OK);
        let header_csp = page
            .headers()
            .get(header::CONTENT_SECURITY_POLICY)
            .and_then(|value| value.to_str().ok())
            .unwrap()
            .to_owned();
        assert!(header_csp.contains("connect-src 'none' https://api.example.com;"));
        assert!(header_csp.contains("frame-ancestors http://127.0.0.1:4173"));
        assert!(header_csp.contains("frame-src 'none';"));
        let second = client.get(&session.proxy_url).send().await.unwrap();
        assert_eq!(second.status(), StatusCode::CONFLICT);

        assert_eq!(
            host.create_ui_session("fixture", "ui://weather/missing")
                .unwrap_err(),
            PluginError::NotFound
        );
        assert_eq!(
            host.create_ui_session("fixture", "https://example.com")
                .unwrap_err(),
            PluginError::InvalidConfig("resource_uri must be a ui:// URI")
        );
        assert_eq!(
            host.create_ui_session("missing", "ui://weather/current")
                .unwrap_err(),
            PluginError::NotFound
        );
    }

    #[tokio::test]
    async fn released_sessions_free_their_slot_and_are_bound_to_the_plugin() {
        let directory = tempfile::tempdir().unwrap();
        let fixture = super::fixture::start(super::fixture::FixtureMode::Full).await;
        let addr = free_loopback_addr();
        let host = PluginHost::load(
            directory.path().join("plugins.toml"),
            "http://127.0.0.1:4173".into(),
            Some(addr),
        )
        .unwrap();
        host.add(
            "fixture".into(),
            "Fixture plugin".into(),
            fixture.url.clone(),
            true,
        )
        .await
        .unwrap();
        let session = host
            .create_ui_session("fixture", "ui://weather/current")
            .unwrap();
        assert_eq!(
            host.release_ui_session("other", &session.token)
                .unwrap_err(),
            PluginError::NotFound
        );
        host.release_ui_session("fixture", &session.token).unwrap();
        assert_eq!(
            host.release_ui_session("fixture", &session.token)
                .unwrap_err(),
            PluginError::NotFound
        );
        // The slot is free again immediately rather than after the five-minute TTL.
        let fresh = host
            .create_ui_session("fixture", "ui://weather/current")
            .unwrap();
        assert_ne!(fresh.token, session.token);
    }

    #[tokio::test]
    async fn ui_session_requires_a_running_sandbox() {
        let (_directory, _fixture, host) = fixture_host(super::fixture::FixtureMode::Full).await;
        assert_eq!(
            host.create_ui_session("fixture", "ui://weather/current")
                .unwrap_err(),
            PluginError::SandboxUnavailable
        );
    }

    async fn response_json(response: Response) -> Value {
        let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
            .await
            .unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[test]
    fn resource_cache_serves_hits_expires_and_guards_the_uri() {
        let now = 1_000_000;
        let mut cache = ResourceCache::default();
        assert_eq!(cache.get("p", "r", "ui://p/r", now), CacheLookup::Miss);
        cache.insert("p", "r", "ui://p/r", "<html></html>", now);
        assert_eq!(
            cache.get("p", "r", "ui://p/r", now + RESOURCE_CACHE_TTL_MS),
            CacheLookup::Hit("<html></html>".into())
        );
        // A reused id that now points at a different URI is a miss, not stale HTML.
        assert_eq!(
            cache.get("p", "r", "ui://p/other", now),
            CacheLookup::UriMismatch
        );
        // Older than the TTL: the entry is dropped and must be refetched.
        assert!(matches!(
            cache.get("p", "r", "ui://p/r", now + RESOURCE_CACHE_TTL_MS + 1),
            CacheLookup::Expired { age_ms } if age_ms == RESOURCE_CACHE_TTL_MS + 1
        ));
        assert_eq!(cache.len(), 0);
    }

    #[test]
    fn resource_cache_lru_keeps_the_most_recently_used_entry() {
        let mut cache = ResourceCache::default();
        let now = 10_000;
        for index in 0..MAX_CACHED_RESOURCES {
            cache.insert(
                "p",
                &format!("r{index}"),
                &format!("ui://p/r{index}"),
                "<html></html>",
                now + index as i64,
            );
        }
        assert_eq!(cache.len(), MAX_CACHED_RESOURCES);
        // Refresh the oldest entry, then insert one more.
        assert!(matches!(
            cache.get("p", "r0", "ui://p/r0", now + 500),
            CacheLookup::Hit(_)
        ));
        cache.insert("p", "extra", "ui://p/extra", "<html></html>", now + 600);
        assert_eq!(cache.len(), MAX_CACHED_RESOURCES);
        // r1 was the least recently used; r0 survives because of the hit.
        assert_eq!(
            cache.get("p", "r1", "ui://p/r1", now + 700),
            CacheLookup::Miss
        );
        assert!(matches!(
            cache.get("p", "r0", "ui://p/r0", now + 700),
            CacheLookup::Hit(_)
        ));
        assert_eq!(cache.invalidate_plugin("p"), MAX_CACHED_RESOURCES);
        assert_eq!(cache.len(), 0);
    }

    #[tokio::test]
    async fn ui_resource_ttl_refetches_after_expiry() {
        let (_directory, fixture, host) = fixture_host(super::fixture::FixtureMode::Full).await;
        let id = resource_id_of(&host);
        let reads = || fixture.resource_reads.load(Ordering::SeqCst);

        let first = host.read_ui_resource("fixture", &id).await.unwrap();
        assert_eq!(reads(), 1);
        assert_eq!(host.read_ui_resource("fixture", &id).await.unwrap(), first);
        assert_eq!(reads(), 1, "a hit must not read the plugin again");

        host.inner
            .resources
            .write()
            .unwrap()
            .backdate("fixture", &id, RESOURCE_CACHE_TTL_MS + 1);
        assert_eq!(host.read_ui_resource("fixture", &id).await.unwrap(), first);
        assert_eq!(reads(), 2, "an expired entry must be refetched");
        assert_eq!(host.inner.resources.read().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn patch_test_and_delete_invalidate_cached_resources() {
        let (_directory, fixture, host) = fixture_host(super::fixture::FixtureMode::Full).await;
        let id = resource_id_of(&host);
        let reads = || fixture.resource_reads.load(Ordering::SeqCst);

        host.read_ui_resource("fixture", &id).await.unwrap();
        let after_first = reads();
        host.read_ui_resource("fixture", &id).await.unwrap();
        assert_eq!(reads(), after_first);
        assert_eq!(host.inner.resources.read().unwrap().len(), 1);

        // A rename still invalidates: the plugin may have been upgraded.
        host.patch("fixture", Some("Renamed".into()), None)
            .await
            .unwrap();
        assert_eq!(host.inner.resources.read().unwrap().len(), 0);
        host.read_ui_resource("fixture", &id).await.unwrap();
        assert_eq!(reads(), after_first + 1);

        // A reconnect/test invalidates.
        host.test("fixture").await.unwrap();
        assert_eq!(host.inner.resources.read().unwrap().len(), 0);
        host.read_ui_resource("fixture", &id).await.unwrap();
        assert_eq!(reads(), after_first + 2);

        // Disabling drops the cache and refuses a read before it can hit.
        host.patch("fixture", None, Some(false)).await.unwrap();
        assert_eq!(host.inner.resources.read().unwrap().len(), 0);
        assert_eq!(
            host.read_ui_resource("fixture", &id).await.unwrap_err(),
            PluginError::Disabled
        );
        host.read_ui_resource("fixture", &id).await.unwrap_err();

        // Re-enabling and deleting also invalidate.
        host.patch("fixture", None, Some(true)).await.unwrap();
        host.read_ui_resource("fixture", &id).await.unwrap();
        assert_eq!(host.inner.resources.read().unwrap().len(), 1);
        assert!(host.delete("fixture").await.unwrap());
        assert_eq!(host.inner.resources.read().unwrap().len(), 0);
        assert_eq!(
            host.read_ui_resource("fixture", &id).await.unwrap_err(),
            PluginError::NotFound
        );
    }

    #[tokio::test]
    async fn a_failed_resource_read_is_not_cached() {
        let (_directory, fixture, host) =
            fixture_host(super::fixture::FixtureMode::HostileResource).await;
        let id = resource_id_of(&host);
        let error = host.read_ui_resource("fixture", &id).await.unwrap_err();
        assert!(
            matches!(
                error,
                PluginError::ResultTooLarge | PluginError::ResponseTooLarge
            ),
            "unexpected {error:?}"
        );
        assert_eq!(fixture.resource_reads.load(Ordering::SeqCst), 1);
        assert_eq!(host.inner.resources.read().unwrap().len(), 0);
    }

    #[tokio::test]
    async fn a_full_session_budget_returns_a_typed_429_with_retry_after() {
        let directory = tempfile::tempdir().unwrap();
        let fixture = super::fixture::start(super::fixture::FixtureMode::Full).await;
        let addr = free_loopback_addr();
        let host = PluginHost::load(
            directory.path().join("plugins.toml"),
            "http://127.0.0.1:4173".into(),
            Some(addr),
        )
        .unwrap();
        host.add(
            "fixture".into(),
            "Fixture plugin".into(),
            fixture.url.clone(),
            true,
        )
        .await
        .unwrap();
        let mut tokens = Vec::new();
        for _ in 0..crate::sandbox::MAX_SESSIONS {
            tokens.push(
                host.create_ui_session("fixture", "ui://weather/current")
                    .unwrap()
                    .token,
            );
        }
        let error = host
            .create_ui_session("fixture", "ui://weather/current")
            .unwrap_err();
        assert_eq!(
            error,
            PluginError::SandboxBusy {
                retry_after_ms: crate::sandbox::SANDBOX_BUSY_RETRY_AFTER_MS
            }
        );
        assert_eq!(error.class(), "sandbox_busy");
        assert_eq!(
            error.message(),
            "The widget sandbox is busy. Retry in a moment."
        );

        let response = plugin_error_response(error);
        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        let body = response_json(response).await;
        assert_eq!(body["code"], "sandbox_busy");
        assert_eq!(body["retry_after_ms"], 2000);
        assert_eq!(
            body["message"],
            "The widget sandbox is busy. Retry in a moment."
        );
        assert_eq!(body["version"], eggui_core::API_VERSION);

        // Releasing one session frees the slot immediately.
        host.release_ui_session("fixture", &tokens[0]).unwrap();
        host.create_ui_session("fixture", "ui://weather/current")
            .unwrap();
    }

    #[test]
    fn config_rejects_duplicates_non_loopback_and_missing_ports() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("plugins.toml");
        let cases: [(&str, &str); 4] = [
            (
                "[[plugin]]\nid = \"a\"\nname = \"A\"\nurl = \"http://127.0.0.1:1/mcp\"\nenabled = true\n[[plugin]]\nid = \"a\"\nname = \"B\"\nurl = \"http://127.0.0.1:2/mcp\"\nenabled = true\n",
                "duplicate",
            ),
            (
                "[[plugin]]\nid = \"a\"\nname = \"A\"\nurl = \"http://10.0.0.2:1/mcp\"\nenabled = true\n",
                "127.0.0.1",
            ),
            (
                "[[plugin]]\nid = \"Bad Id\"\nname = \"A\"\nurl = \"http://127.0.0.1:1/mcp\"\nenabled = true\n",
                "id must",
            ),
            (
                "[[plugin]]\nid = \"a\"\nname = \"A\"\nurl = \"http://127.0.0.1/mcp\"\nenabled = true\n",
                "explicit port",
            ),
        ];
        for (contents, expected) in cases {
            std::fs::write(&path, contents).unwrap();
            let error = PluginHost::load(path.clone(), "http://127.0.0.1:4173".into(), None)
                .err()
                .unwrap();
            assert!(error.contains(expected), "{error} must contain {expected}");
        }
        std::fs::write(
            &path,
            "[[plugin]]\nid = \"a\"\nname = \"A\"\nurl = \"http://127.0.0.1:1/mcp\"\nenabled = true\n",
        )
        .unwrap();
        assert!(PluginHost::load(path, "http://127.0.0.1:4173".into(), None).is_ok());
    }

    #[tokio::test]
    async fn a_busy_widget_port_is_reported_to_startup() {
        let occupied = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = occupied.local_addr().unwrap();
        let directory = tempfile::tempdir().unwrap();
        let host = PluginHost::load(
            directory.path().join("plugins.toml"),
            "http://127.0.0.1:4173".into(),
            Some(addr),
        )
        .unwrap();
        let error = host.start_sandbox().await.unwrap_err();
        assert!(error.contains("cannot bind"), "{error}");
        assert!(!host.has_sandbox());
        assert!(!host.has_enabled());
        drop(occupied);
    }

    #[tokio::test]
    async fn at_most_eight_plugins_are_accepted() {
        let directory = tempfile::tempdir().unwrap();
        let host = test_host(
            directory.path().join("plugins.toml"),
            "http://127.0.0.1:4173",
        );
        let fixture = super::fixture::start(super::fixture::FixtureMode::Full).await;
        for index in 0..MAX_PLUGINS {
            host.add(
                format!("plugin-{index}"),
                format!("Plugin {index}"),
                fixture.url.clone(),
                false,
            )
            .await
            .unwrap();
        }
        assert_eq!(
            host.add(
                "plugin-8".into(),
                "Ninth".into(),
                fixture.url.clone(),
                false
            )
            .await
            .unwrap_err(),
            PluginError::TooManyPlugins
        );
    }

    #[test]
    fn oversized_structured_results_are_rejected() {
        let tool = DiscoveredTool {
            name: "t".into(),
            namespaced: "plugin__p__t".into(),
            description: String::new(),
            parameters: json!({"type": "object"}),
            visibility: ToolVisibility::both(),
            ui: None,
            annotations: ToolAnnotations::default(),
        };
        let result = parse_call_result(
            "p",
            &tool,
            json!({"structuredContent": {"pad": "x".repeat(MAX_STRUCTURED_BYTES)}}),
        );
        assert_eq!(result.unwrap_err(), PluginError::ResultTooLarge);
    }
}

/// Local fixture MCP Apps server used by the Rust and HTTP tests. It is a real
/// loopback HTTP server (not a mock of the client) so discovery, redirect,
/// timeout, size caps, and SSE-free JSON-RPC paths are exercised end to end.
#[cfg(test)]
pub(crate) mod fixture {
    use std::{
        sync::{
            Arc, Mutex,
            atomic::{AtomicUsize, Ordering},
        },
        time::Duration,
    };

    use axum::{
        Router,
        body::Bytes,
        extract::State,
        http::{HeaderMap, StatusCode, header},
        response::{IntoResponse, Response},
        routing::post,
    };
    use serde_json::{Value, json};

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum FixtureMode {
        Full,
        NoUi,
        AppOnly,
        UnknownMime,
        OversizedResource,
        HostileResource,
        OversizedSchema,
        DuplicateNames,
        SixtyFiveTools,
        UnlistedResource,
        Redirect,
        Slow,
        ModelOnly,
        DownOnCall,
        FailTool,
    }

    #[derive(Clone)]
    struct FixtureState {
        mode: FixtureMode,
        initialization: Arc<Mutex<Option<Value>>>,
        calls: Arc<AtomicUsize>,
        resource_reads: Arc<AtomicUsize>,
        session_seen: Arc<Mutex<bool>>,
    }

    pub struct FixturePlugin {
        pub url: String,
        pub initialization: Arc<Mutex<Option<Value>>>,
        pub calls: Arc<AtomicUsize>,
        pub resource_reads: Arc<AtomicUsize>,
        pub session_seen: Arc<Mutex<bool>>,
        shutdown: Option<tokio::sync::oneshot::Sender<()>>,
    }

    impl FixturePlugin {
        /// Stop serving so a "plugin down" test can observe a typed transport
        /// error instead of a live fixture.
        pub fn stop(&mut self) {
            if let Some(sender) = self.shutdown.take() {
                let _ = sender.send(());
            }
        }
    }

    pub async fn start(mode: FixtureMode) -> FixturePlugin {
        let initialization = Arc::new(Mutex::new(None));
        let calls = Arc::new(AtomicUsize::new(0));
        let resource_reads = Arc::new(AtomicUsize::new(0));
        let session_seen = Arc::new(Mutex::new(false));
        let state = FixtureState {
            mode,
            initialization: initialization.clone(),
            calls: calls.clone(),
            resource_reads: resource_reads.clone(),
            session_seen: session_seen.clone(),
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router = Router::new().route("/mcp", post(mcp)).with_state(state);
        let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
        tokio::spawn(async move {
            let _ = axum::serve(listener, router)
                .with_graceful_shutdown(async {
                    let _ = shutdown_rx.await;
                })
                .await;
        });
        FixturePlugin {
            url: format!("http://{addr}/mcp"),
            initialization,
            calls,
            resource_reads,
            session_seen,
            shutdown: Some(shutdown_tx),
        }
    }

    fn ui_resource(uri: &str) -> Value {
        json!({
            "uri": uri,
            "name": "Current weather",
            "mimeType": "text/html;profile=mcp-app"
        })
    }

    fn tools(mode: FixtureMode) -> Vec<Value> {
        let weather_meta = json!({
            "ui": {
                "resourceUri": "ui://weather/current",
                "csp": {
                    "connectDomains": ["https://api.example.com"],
                    "resourceDomains": ["https://cdn.example.com"]
                },
                "permissions": ["clipboardWrite", "camera"],
                "prefersBorder": true,
                "domain": "weather.example.com"
            }
        });
        let weather = |meta: Option<Value>| {
            let mut tool = json!({
                "name": "get_weather",
                "description": "Current weather for a place.",
                "inputSchema": {
                    "type": "object",
                    "properties": {"location": {"type": "string"}},
                    "required": ["location"]
                },
                "annotations": {"readOnlyHint": true, "idempotentHint": true}
            });
            if let Some(meta) = meta {
                tool["_meta"] = meta;
            }
            tool
        };
        let echo = json!({
            "name": "echo",
            "description": "Echo a value.",
            "inputSchema": {
                "type": "object",
                "properties": {"value": {"type": "string"}}
            }
        });
        let fail = json!({
            "name": "fail",
            "description": "Always fails.",
            "inputSchema": {"type": "object"}
        });
        // Declared-only tools: each names a `ui://` URI that `resources/list`
        // omits. One reads cleanly, one is served with a non-widget MIME, and
        // one exceeds the 512 KiB cap.
        let unlisted = |name: &str, uri: &str| {
            json!({
                "name": name,
                "description": "Declared but unlisted fixture widget.",
                "inputSchema": {"type": "object"},
                "_meta": {"ui": {"resourceUri": uri}}
            })
        };
        match mode {
            FixtureMode::NoUi => vec![weather(None), echo],
            FixtureMode::ModelOnly => vec![weather(Some(json!({
                "ui": {
                    "resourceUri": "ui://weather/current",
                    "visibility": ["model"]
                }
            })))],
            FixtureMode::AppOnly => vec![weather(Some(json!({
                "ui": {
                    "resourceUri": "ui://weather/current",
                    "visibility": ["app"]
                }
            })))],
            FixtureMode::OversizedSchema => vec![json!({
                "name": "huge_schema",
                "description": "Schema exceeds the cap.",
                "inputSchema": {"type": "object", "pad": "x".repeat(140 * 1024)}
            })],
            FixtureMode::DuplicateNames => vec![
                weather(Some(weather_meta.clone())),
                weather(Some(weather_meta)),
            ],
            FixtureMode::SixtyFiveTools => (0..65)
                .map(|index| {
                    json!({
                        "name": format!("tool_{index}"),
                        "description": "fixture",
                        "inputSchema": {"type": "object"}
                    })
                })
                .collect(),
            FixtureMode::FailTool => vec![fail],
            FixtureMode::UnlistedResource => vec![
                weather(Some(json!({
                    "ui": {"resourceUri": "ui://weather/unlisted"}
                }))),
                unlisted("wrong_mime", "ui://weather/unlisted-wrong-mime"),
                unlisted("oversized", "ui://weather/unlisted-oversized"),
            ],
            _ => vec![weather(Some(weather_meta)), echo],
        }
    }

    fn resources(mode: FixtureMode) -> Vec<Value> {
        match mode {
            FixtureMode::NoUi => vec![],
            // The declared URIs are served by `resources/read` but never listed.
            FixtureMode::UnlistedResource => vec![],
            FixtureMode::UnknownMime => vec![json!({
                "uri": "ui://weather/current",
                "name": "Current weather",
                "mimeType": "text/plain"
            })],
            _ => vec![ui_resource("ui://weather/current")],
        }
    }

    /// The `resources/read` payload for one URI. The `UnlistedResource` mode
    /// also serves a wrong-MIME and an oversized variant so the synthetic-id
    /// path proves both validations before caching.
    fn read_payload(mode: FixtureMode, uri: &str) -> (&'static str, String) {
        match (mode, uri) {
            (FixtureMode::UnlistedResource, "ui://weather/unlisted-wrong-mime") => {
                ("text/plain", html(mode))
            }
            (FixtureMode::UnlistedResource, "ui://weather/unlisted-oversized") => {
                ("text/html;profile=mcp-app", "x".repeat(600 * 1024))
            }
            (FixtureMode::UnknownMime, _) => ("text/plain", html(mode)),
            _ => ("text/html;profile=mcp-app", html(mode)),
        }
    }

    fn html(mode: FixtureMode) -> String {
        match mode {
            FixtureMode::OversizedResource => {
                format!("<!doctype html><html><body>{}</body></html>", "x".repeat(600 * 1024))
            }
            FixtureMode::HostileResource => {
                format!(
                    "<!doctype html><html><body><script>window.top.document.body.textContent='pwned'</script><img src=\"http://169.254.169.254/latest\">{}</body></html>",
                    "y".repeat(2 * 1024 * 1024)
                )
            }
            _ => "<!doctype html><html><head><title>Weather</title></head><body><p>18 C</p><script>window.__widget = true;</script></body></html>".into(),
        }
    }

    async fn mcp(State(state): State<FixtureState>, headers: HeaderMap, body: Bytes) -> Response {
        if state.mode == FixtureMode::Redirect {
            return (StatusCode::FOUND, [(header::LOCATION, "/mcp")], "").into_response();
        }
        if state.mode == FixtureMode::Slow {
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
        if headers
            .get("Mcp-Session-Id")
            .and_then(|value| value.to_str().ok())
            == Some("fixture-session")
        {
            *state.session_seen.lock().unwrap() = true;
        }
        let Ok(payload) = serde_json::from_slice::<Value>(&body) else {
            return (StatusCode::BAD_REQUEST, "bad request").into_response();
        };
        let method = payload
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let id = payload.get("id").cloned().unwrap_or(Value::Null);
        let result = match method {
            "initialize" => {
                *state.initialization.lock().unwrap() = payload.get("params").cloned();
                json!({
                    "protocolVersion": "2026-01-26",
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": "eggui-fixture", "version": "0.0.1"}
                })
            }
            "notifications/initialized" => {
                return StatusCode::ACCEPTED.into_response();
            }
            "tools/list" => json!({"tools": tools(state.mode)}),
            "resources/list" => json!({"resources": resources(state.mode)}),
            "resources/read" => {
                state.resource_reads.fetch_add(1, Ordering::SeqCst);
                let uri = payload
                    .pointer("/params/uri")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let (mime_type, text) = read_payload(state.mode, uri);
                json!({"contents": [{
                    "uri": uri,
                    "mimeType": mime_type,
                    "text": text
                }]})
            }
            "tools/call" => {
                state.calls.fetch_add(1, Ordering::SeqCst);
                if state.mode == FixtureMode::DownOnCall {
                    return (StatusCode::INTERNAL_SERVER_ERROR, "down").into_response();
                }
                let name = payload
                    .pointer("/params/name")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if name == "fail" || state.mode == FixtureMode::FailTool {
                    json!({
                        "isError": true,
                        "content": [{"type": "text", "text": "The fixture tool failed."}]
                    })
                } else if name == "echo" {
                    let value = payload
                        .pointer("/params/arguments/value")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned();
                    json!({"content": [{"type": "text", "text": value}]})
                } else if name == "empty" {
                    json!({"content": []})
                } else {
                    json!({
                        "content": [{"type": "text", "text": "18 C and cloudy in Berlin."}],
                        "structuredContent": {"temperature": 18, "conditions": "cloudy"},
                        "_meta": {"source": "weather-api"}
                    })
                }
            }
            _ => {
                return (
                    StatusCode::OK,
                    [(header::CONTENT_TYPE, "application/json")],
                    json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "unsupported"}}).to_string(),
                )
                    .into_response();
            }
        };
        let mut response = (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "application/json")],
            json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string(),
        )
            .into_response();
        response
            .headers_mut()
            .insert("Mcp-Session-Id", "fixture-session".parse().unwrap());
        response
    }
}
