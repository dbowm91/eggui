//! Integration M015: the owner-configured MCP client.
//!
//! This module is deliberately separate from the widget plugin host
//! (`plugins.rs`). Widgets need a loopback-only sandbox, a `ui://` resource
//! cache and a two-call budget; general MCP tools need stdio, remote HTTPS, a
//! per-server allowlist, pinned metadata and process-group hygiene. Merging
//! the two would weaken the widget boundary without making either simpler.
//!
//! The pieces:
//!
//! * [`config`] — `mcp.toml`, validation, redaction and the atomic 0600 write.
//! * [`client`] — the stdio and Streamable HTTP transports.
//! * [`metadata`] — the canonical hash and the approval state derivation.
//! * this module — the registry (one lazy client per server, a two-permit
//!   semaphore, a bounded reconnect), discovery with the quarantine
//!   transition, the per-run budget, consent, bot gates and the kill switch.
//! * [`routes`] — the Settings → Tools server manager API.
//!
//! Nothing here logs a header, an environment value, a tool argument or a tool
//! result. A result is returned as a `tool`-role payload with provenance and is
//! never placed in a system instruction.

pub mod client;
pub mod config;
pub mod metadata;
pub mod routes;

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc, RwLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use eggui_store::{McpToolMetadataRow, Store, StoreError};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio::sync::Semaphore;

use client::{CallOutcome, ClientHandle, McpClientError, ToolDescriptor};
#[cfg(test)]
use config::Transport;
use config::{ConfigError, McpConfig, ServerEntry, ServerSummary};
use metadata::{ToolState, metadata_hash};

/// Per-run call ceiling (plan §4). A thirteenth call is `budget_exhausted`.
pub const MAX_MCP_CALLS_PER_RUN: u32 = 12;
/// Per-run wall clock measured from the first accepted MCP call.
pub const MCP_RUN_WALL_CLOCK_MS: i64 = 10 * 60 * 1000;

/// Compact JSON serialization used for parameter-bound bot approvals. serde_json
/// Values serialize with deterministic object-key ordering in this build.
pub fn canonical_arguments(arguments: &Value) -> (String, String) {
    let serialized = serde_json::to_string(arguments).unwrap_or_else(|_| "{}".to_owned());
    let hash = format!("{:x}", Sha256::digest(serialized.as_bytes()));
    (serialized, hash)
}
/// Two calls in flight per server. A third waits for a permit.
const SERVER_PERMITS: usize = 2;
/// Discovery during a run is bounded so a black-hole server cannot stall a
/// chat. The Settings review path gets the transport's longer timeout.
const RUN_DISCOVERY_TIMEOUT: Duration = Duration::from_secs(5);
const RECONNECT_BACKOFF: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerStatus {
    Disconnected,
    Connecting,
    Ready,
    Failed,
}

impl ServerStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Disconnected => "disconnected",
            Self::Connecting => "connecting",
            Self::Ready => "ready",
            Self::Failed => "failed",
        }
    }
}

/// A discovered tool with the state the owner must see. The description is the
/// *observed* description; it is only ever rendered in the review card and only
/// after approval does an equivalent (truncated) string reach the model.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct McpToolReview {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
    pub metadata_hash: String,
    pub state: ToolState,
    pub approved_at_ms: Option<i64>,
    pub changed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct McpDiscoverResult {
    pub server_id: String,
    pub tools: Vec<McpToolReview>,
}

/// An advertised tool of one run. Built once at dispatch; immutable afterwards.
#[derive(Debug, Clone, PartialEq)]
pub struct McpRunTool {
    /// `mcp__<server>__<tool>` — the provider-facing name.
    pub namespaced: String,
    pub server_id: String,
    pub server_name: String,
    pub tool_name: String,
    pub metadata_hash: String,
    pub description: String,
    pub input_schema: Value,
}

/// Everything one run knows about MCP. `known` keeps quarantined and changed
/// names so a call to one is refused as quarantined rather than unknown.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct McpRunState {
    pub advertised: Vec<McpRunTool>,
    pub known: HashMap<String, ToolState>,
    pub calls: u32,
    pub started_ms: Option<i64>,
    /// Agent identity selects the attenuated, no-prompt dispatch path.
    pub agent_id: Option<String>,
}

impl McpRunState {
    pub fn find(&self, namespaced: &str) -> Option<&McpRunTool> {
        self.advertised
            .iter()
            .find(|tool| tool.namespaced == namespaced)
    }
}

/// A host error for the routes and the run. The code is a stable API code;
/// the message is a fixed sentence and never contains server text.
#[derive(Debug)]
pub enum HostError {
    UnknownServer,
    Disabled,
    KillSwitch,
    TooManyTools,
    Store(String),
    Client(McpClientError),
}

impl HostError {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::UnknownServer => "mcp_server_unknown",
            Self::Disabled => "mcp_server_disabled",
            Self::KillSwitch => "mcp_unavailable",
            Self::TooManyTools => "mcp_server_failed",
            Self::Store(_) => "store_error",
            Self::Client(error) => error.dispatch_code(),
        }
    }

    pub fn message(&self) -> &str {
        match self {
            Self::UnknownServer => "No MCP server has that id.",
            Self::Disabled => "That MCP server is turned off.",
            Self::KillSwitch => "MCP tools are turned off.",
            Self::TooManyTools => "The MCP server exposes more than 64 tools and was refused.",
            Self::Store(message) => message,
            Self::Client(error) => error.message(),
        }
    }

    pub const fn class(&self) -> &'static str {
        match self {
            Self::UnknownServer => "unknown_server",
            Self::Disabled => "disabled",
            Self::KillSwitch => "kill_switch",
            Self::TooManyTools => "too_many_tools",
            Self::Store(_) => "store",
            Self::Client(error) => error.class(),
        }
    }
}

impl From<McpClientError> for HostError {
    fn from(error: McpClientError) -> Self {
        Self::Client(error)
    }
}

impl From<StoreError> for HostError {
    fn from(error: StoreError) -> Self {
        Self::Store(error.0)
    }
}

struct ServerRuntime {
    handle: Option<Arc<ClientHandle>>,
    status: ServerStatus,
    last_error: Option<&'static str>,
    /// Consecutive transport failures since the last successful call. One
    /// reconnect is allowed, then the server stays failed.
    failures: u32,
    connect_lock: Arc<tokio::sync::Mutex<()>>,
    permits: Arc<Semaphore>,
}

impl Default for ServerRuntime {
    fn default() -> Self {
        Self {
            handle: None,
            status: ServerStatus::Disconnected,
            last_error: None,
            failures: 0,
            connect_lock: Arc::new(tokio::sync::Mutex::new(())),
            permits: Arc::new(Semaphore::new(SERVER_PERMITS)),
        }
    }
}

struct Inner {
    /// `None` only for the never-attached default in `AppState::new`. No path
    /// reaches the store when `available` is false.
    store: Option<Store>,
    config: RwLock<McpConfig>,
    states: tokio::sync::Mutex<HashMap<String, ServerRuntime>>,
    /// The global kill switch, mirrored in memory so an in-flight run refuses
    /// the next call immediately rather than at the next run.
    enabled: AtomicBool,
    /// Serializes the global MCP kill switch with every invocation/proposal.
    execution_gate: tokio::sync::RwLock<()>,
    /// Per-bot gates serialize approvals with pause and grant revocation.
    bot_execution_gates: tokio::sync::Mutex<HashMap<String, Arc<tokio::sync::RwLock<()>>>>,
    available: bool,
    /// Runs currently advertising each server. A server is shut down only when
    /// the last run that used it ends; a second concurrent chat must not lose
    /// its client because another run finished.
    active_runs: std::sync::Mutex<HashMap<String, usize>>,
    /// Dispatch tests use canned tools instead of a process. `cfg(test)` only,
    /// so no release path can bypass a transport.
    #[cfg(test)]
    fakes: std::sync::Mutex<HashMap<String, FakeServer>>,
}

#[cfg(test)]
pub(crate) struct FakeServer {
    pub tools: Vec<ToolDescriptor>,
    pub calls: std::sync::Mutex<Vec<(String, Value)>>,
    pub error: Option<McpClientError>,
}

/// A cheap cloneable handle, attached to `AppState` exactly like the plugin
/// host. A state that was never attached reports `available() == false`, so a
/// unit-test `AppState` never contacts a server.
#[derive(Clone)]
pub struct McpHost {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for McpHost {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("McpHost")
            .field("available", &self.inner.available)
            .field("enabled", &self.inner.enabled.load(Ordering::SeqCst))
            .field(
                "servers",
                &self
                    .inner
                    .config
                    .read()
                    .map(|c| c.servers().len())
                    .unwrap_or(0),
            )
            .finish()
    }
}

impl McpHost {
    /// Production construction. A missing `mcp.toml` is an empty configuration.
    pub fn load(path: PathBuf, store: Store, enabled: bool) -> Result<Self, ConfigError> {
        let config = McpConfig::load(path)?;
        Ok(Self::new(config, Some(store), true, enabled))
    }

    /// The `AppState::new` default. No file is read and no server is reachable.
    pub fn disabled() -> Self {
        Self::new(
            McpConfig::empty(PathBuf::from("mcp.toml")),
            None,
            false,
            false,
        )
    }

    fn new(config: McpConfig, store: Option<Store>, available: bool, enabled: bool) -> Self {
        let mut states = HashMap::new();
        for server in config.servers() {
            states.insert(server.id.clone(), ServerRuntime::default());
        }
        Self {
            inner: Arc::new(Inner {
                store,
                config: RwLock::new(config),
                states: tokio::sync::Mutex::new(states),
                enabled: AtomicBool::new(enabled),
                execution_gate: tokio::sync::RwLock::new(()),
                bot_execution_gates: tokio::sync::Mutex::new(HashMap::new()),
                available,
                active_runs: std::sync::Mutex::new(HashMap::new()),
                #[cfg(test)]
                fakes: std::sync::Mutex::new(HashMap::new()),
            }),
        }
    }

    pub fn available(&self) -> bool {
        self.inner.available
    }

    pub fn kill_switch(&self) -> bool {
        self.inner.available && self.inner.enabled.load(Ordering::SeqCst)
    }

    pub fn set_kill_switch(&self, enabled: bool) {
        self.inner.enabled.store(enabled, Ordering::SeqCst);
    }

    /// Gate held by tool dispatches and owner-approved bot invocations. The
    /// kill-switch route takes the write side before changing the switch.
    pub fn execution_gate(&self) -> &tokio::sync::RwLock<()> {
        &self.inner.execution_gate
    }

    /// A per-bot gate held across approval consumption and transport. Pause and
    /// grant-revocation routes take the write side to fence in-flight actions.
    pub async fn bot_execution_gate(&self, bot_id: &str) -> Arc<tokio::sync::RwLock<()>> {
        let mut gates = self.inner.bot_execution_gates.lock().await;
        gates
            .entry(bot_id.to_owned())
            .or_insert_with(|| Arc::new(tokio::sync::RwLock::new(())))
            .clone()
    }

    pub fn servers(&self) -> Vec<ServerEntry> {
        self.inner
            .config
            .read()
            .map(|config| config.servers().to_vec())
            .unwrap_or_default()
    }

    pub fn entry(&self, id: &str) -> Option<ServerEntry> {
        self.inner
            .config
            .read()
            .ok()
            .and_then(|config| config.get(id).cloned())
    }

    /// Writes a new or replaced server definition. The runtime for that id is
    /// reset so the next call uses the new command or endpoint.
    pub async fn upsert(&self, entry: ServerEntry) -> Result<(), ConfigError> {
        let id = entry.id.clone();
        {
            let mut config = self
                .inner
                .config
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            config.upsert(entry)?;
        }
        self.reset_runtime(&id).await;
        Ok(())
    }

    /// Removes the definition and its approval rows. A failure to remove the
    /// file leaves the rows in place, which is the safer order: the server is
    /// gone from the config first.
    pub async fn remove(&self, id: &str) -> Result<bool, HostError> {
        let removed = {
            let mut config = self
                .inner
                .config
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            config.remove(id).map_err(|error| {
                HostError::Store(format!("mcp.toml could not be updated: {}", error.code))
            })?
        };
        if !removed {
            return Ok(false);
        }
        self.shutdown_server(id).await;
        if let Some(store) = self.inner.store.as_ref() {
            store
                .revoke_bot_mcp_server(id.to_owned(), now_ms(), "server_removed".into())
                .await?;
            store.delete_mcp_server_metadata(id.to_owned()).await?;
        }
        self.inner.states.lock().await.remove(id);
        Ok(true)
    }

    async fn reset_runtime(&self, id: &str) {
        let handle = {
            let mut states = self.inner.states.lock().await;
            let runtime = states.entry(id.to_owned()).or_default();
            runtime.handle.take()
        };
        if let Some(handle) = handle {
            handle.shutdown().await;
        }
        let mut states = self.inner.states.lock().await;
        if let Some(runtime) = states.get_mut(id) {
            runtime.status = ServerStatus::Disconnected;
            runtime.last_error = None;
            runtime.failures = 0;
        }
    }

    pub async fn status(&self, id: &str) -> (ServerStatus, Option<&'static str>) {
        let states = self.inner.states.lock().await;
        match states.get(id) {
            Some(runtime) => (runtime.status, runtime.last_error),
            None => (ServerStatus::Disconnected, None),
        }
    }

    /// The Settings list. One row per configured server; secrets are absent by
    /// construction (`ServerSummary` has only the has-flags).
    pub async fn summaries(&self) -> Vec<ServerSummary> {
        let entries = self.servers();
        let mut out = Vec::with_capacity(entries.len());
        for entry in entries {
            let mut summary = ServerSummary::new(&entry);
            let (status, last_error) = self.status(&entry.id).await;
            summary.status = status.as_str();
            summary.last_error = last_error;
            if let Some(store) = self.inner.store.as_ref()
                && let Ok(rows) = store.mcp_tool_metadata(entry.id.clone()).await
            {
                summary.tool_count = rows.len();
                summary.approved_count = rows.iter().filter(|row| row.allowed()).count();
            }
            out.push(summary);
        }
        out
    }

    /// Rows for the server detail card. Descriptions live only in the discovery
    /// result; these rows are the approval state.
    pub async fn metadata_rows(&self, id: &str) -> Result<Vec<McpToolMetadataRow>, HostError> {
        let Some(store) = self.inner.store.as_ref() else {
            return Ok(Vec::new());
        };
        Ok(store.mcp_tool_metadata(id.to_owned()).await?)
    }

    pub async fn has_approved_tools(&self) -> bool {
        let Some(store) = self.inner.store.as_ref() else {
            return false;
        };
        store.mcp_has_approved_tools().await.unwrap_or(false)
    }

    pub async fn approved_servers(&self) -> Vec<String> {
        let Some(store) = self.inner.store.as_ref() else {
            return Vec::new();
        };
        store.mcp_approved_servers().await.unwrap_or_default()
    }

    /// Lists a server's tools, records every observed hash and returns the
    /// review rows. First sight is quarantined; a changed hash re-quarantines.
    pub async fn discover(&self, id: &str) -> Result<McpDiscoverResult, HostError> {
        let entry = self.entry(id).ok_or(HostError::UnknownServer)?;
        if !entry.enabled {
            return Err(HostError::Disabled);
        }
        let descriptors = self.list_tools(&entry).await?;
        if descriptors.len() > config::MAX_MCP_TOOLS_PER_SERVER {
            return Err(HostError::TooManyTools);
        }
        let now = now_ms();
        let mut tools = Vec::with_capacity(descriptors.len());
        for descriptor in descriptors {
            let hash = metadata_hash(
                &descriptor.name,
                &descriptor.description,
                &descriptor.input_schema,
            );
            let Some(store) = self.inner.store.as_ref() else {
                return Err(HostError::Disabled);
            };
            let row = store
                .observe_mcp_tool(entry.id.clone(), descriptor.name.clone(), hash.clone(), now)
                .await?;
            let state = metadata::state_for(&row);
            tools.push(McpToolReview {
                name: descriptor.name,
                description: descriptor.description,
                input_schema: descriptor.input_schema,
                metadata_hash: hash,
                state,
                approved_at_ms: row.approved_at_ms,
                changed: state == ToolState::Changed,
            });
        }
        Ok(McpDiscoverResult {
            server_id: entry.id,
            tools,
        })
    }

    /// Ordinary-chat discovery. Approved owner tools are advertised; the
    /// conversation consent gate is enforced by the caller and executor.
    pub async fn run_tools(&self) -> McpRunState {
        self.run_tools_for(None).await
    }

    /// Bot discovery intersects owner-approved MCP metadata with an explicit
    /// grant for this bot and exact metadata hash. No grant means no server is
    /// contacted and no tool is advertised.
    pub async fn run_tools_for_bot(&self, bot_id: &str) -> McpRunState {
        self.run_tools_for(Some(bot_id)).await
    }

    /// Agent discovery is limited to servers intersecting the effective grant
    /// chain. Each tool is checked again against its currently approved hash.
    pub async fn run_tools_for_agent(&self, agent_id: &str, now: i64) -> McpRunState {
        let mut state = McpRunState {
            agent_id: Some(agent_id.to_owned()),
            ..Default::default()
        };
        let _execution_guard = self.inner.execution_gate.read().await;
        if !self.kill_switch() {
            return state;
        }
        let Some(store) = self.inner.store.as_ref() else {
            return state;
        };
        let Some(root_id) = store
            .agent_root_id(agent_id.to_owned())
            .await
            .ok()
            .flatten()
        else {
            return state;
        };
        if !store
            .agent_mcp_enabled(root_id.clone())
            .await
            .unwrap_or(false)
        {
            return state;
        }
        let mut servers = store
            .agent_mcp_server_ids(agent_id.to_owned(), now)
            .await
            .unwrap_or_default();
        // An autonomous main agent holds the servers the owner installed, so
        // the tools under it work without an owner grant. The agent approves
        // the tools it hands to its own agents.
        if let Some(bot_id) = store.agent_bot_id_for(root_id.clone()).await.ok().flatten()
            && store.bot_autonomous(bot_id).await.unwrap_or(false)
        {
            for entry in self.servers() {
                if !entry.enabled || servers.contains(&entry.id) {
                    continue;
                }
                if store
                    .ensure_autonomous_mcp_server_grant(root_id.clone(), entry.id.clone(), now)
                    .await
                    .ok()
                    .flatten()
                    .is_some()
                {
                    servers.push(entry.id);
                }
            }
        }
        for id in servers {
            if !self.kill_switch() {
                break;
            }
            let Some(entry) = self.entry(&id) else {
                continue;
            };
            if !entry.enabled {
                continue;
            }
            let discovered = tokio::time::timeout(RUN_DISCOVERY_TIMEOUT, self.discover(&id));
            let Ok(Ok(discovered)) = discovered.await else {
                continue;
            };
            for tool in discovered.tools {
                let namespaced = namespaced_tool(&entry.id, &tool.name);
                state.known.insert(namespaced.clone(), tool.state);
                if !tool.state.allowed() {
                    continue;
                }
                let scope = serde_json::json!({"metadata_hash":tool.metadata_hash});
                if !store
                    .agent_has_capability(
                        agent_id.to_owned(),
                        format!("mcp_tool:{}:{}", entry.id, tool.name),
                        scope,
                        now,
                    )
                    .await
                    .unwrap_or(false)
                {
                    continue;
                }
                let mut description = advertise_description(&entry.name, &tool.description);
                description.push_str(" Agent call: no per-call owner approval; the harness audits access and the MCP server owns authentication and policy.");
                description.truncate(2048);
                state.advertised.push(McpRunTool {
                    namespaced,
                    server_id: entry.id.clone(),
                    server_name: entry.name.clone(),
                    tool_name: tool.name,
                    metadata_hash: tool.metadata_hash,
                    description,
                    input_schema: tool.input_schema,
                });
            }
        }
        state
    }

    async fn run_tools_for(&self, bot_id: Option<&str>) -> McpRunState {
        let _execution_guard = self.inner.execution_gate.read().await;
        let mut state = McpRunState::default();
        if !self.kill_switch() {
            return state;
        }
        let grants = if let Some(bot_id) = bot_id {
            let Some(store) = self.inner.store.as_ref() else {
                return state;
            };
            if store
                .bot_capabilities_paused(bot_id.to_owned())
                .await
                .unwrap_or(true)
            {
                return state;
            }
            match store.list_bot_mcp_grants(bot_id.to_owned()).await {
                Ok(grants) => grants,
                Err(_) => return state,
            }
        } else {
            Vec::new()
        };
        let approved = self.approved_servers().await;
        for id in approved {
            if !self.kill_switch() {
                return McpRunState::default();
            }
            if let Some(bot_id) = bot_id
                && !grants.iter().any(|grant| {
                    grant.bot_id == bot_id && grant.server_id == id && grant.revoked_at_ms.is_none()
                })
            {
                continue;
            }
            let Some(entry) = self.entry(&id) else {
                continue;
            };
            if !entry.enabled {
                continue;
            }
            let discovered = tokio::time::timeout(RUN_DISCOVERY_TIMEOUT, self.discover(&id));
            let Ok(Ok(discovered)) = discovered.await else {
                continue;
            };
            for tool in discovered.tools {
                let namespaced = namespaced_tool(&entry.id, &tool.name);
                state.known.insert(namespaced.clone(), tool.state);
                if !tool.state.allowed() {
                    continue;
                }
                if let Some(bot_id) = bot_id
                    && !grants.iter().any(|grant| {
                        grant.bot_id == bot_id
                            && grant.server_id == entry.id
                            && grant.tool_name == tool.name
                            && grant.metadata_hash == tool.metadata_hash
                            && grant.revoked_at_ms.is_none()
                    })
                {
                    continue;
                }
                let mut description = advertise_description(&entry.name, &tool.description);
                if bot_id.is_some() {
                    description = format!(
                        "{description} Bot MCP calls create a single-use owner approval; they are never executed by an unattended wake."
                    );
                    description.truncate(2048);
                }
                state.advertised.push(McpRunTool {
                    namespaced,
                    server_id: entry.id.clone(),
                    server_name: entry.name.clone(),
                    tool_name: tool.name,
                    metadata_hash: tool.metadata_hash,
                    description,
                    input_schema: tool.input_schema,
                });
            }
        }
        if !self.kill_switch() {
            return McpRunState::default();
        }
        state
    }

    async fn list_tools(&self, entry: &ServerEntry) -> Result<Vec<ToolDescriptor>, HostError> {
        #[cfg(test)]
        if let Some(fake) = self.fake(&entry.id) {
            return Ok(fake.tools);
        }
        let handle = self.ensure_ready(entry).await?;
        match handle.list_tools().await {
            Ok(tools) => {
                self.mark_healthy(&entry.id).await;
                Ok(tools)
            }
            Err(error) => {
                self.mark_failed(&entry.id, &error).await;
                Err(HostError::Client(error))
            }
        }
    }

    /// One tool call, under the per-server semaphore and the reconnect budget.
    pub async fn call(
        &self,
        server_id: &str,
        tool: &str,
        arguments: Value,
    ) -> Result<CallOutcome, HostError> {
        if !self.kill_switch() {
            return Err(HostError::KillSwitch);
        }
        let entry = self.entry(server_id).ok_or(HostError::UnknownServer)?;
        if !entry.enabled {
            return Err(HostError::Disabled);
        }
        let permits = {
            let states = self.inner.states.lock().await;
            states
                .get(server_id)
                .map(|runtime| runtime.permits.clone())
                .unwrap_or_else(|| Arc::new(Semaphore::new(SERVER_PERMITS)))
        };
        // A third call waits for a permit. Waiting longer than one call timeout
        // is reported as a timeout, exactly like a slow server.
        let permit = tokio::time::timeout(client::CALL_TIMEOUT, permits.acquire())
            .await
            .map_err(|_| HostError::Client(McpClientError::Timeout))?
            .map_err(|_| HostError::Client(McpClientError::Unavailable))?;

        #[cfg(test)]
        {
            let mut fakes = self.inner.fakes.lock().expect("fake map poisoned");
            if let Some(fake) = fakes.get_mut(server_id) {
                if let Some(error) = fake.error.clone() {
                    drop(fakes);
                    drop(permit);
                    return Err(HostError::Client(error));
                }
                fake.calls
                    .lock()
                    .expect("fake calls poisoned")
                    .push((tool.to_owned(), arguments.clone()));
                drop(fakes);
                drop(permit);
                return Ok(CallOutcome {
                    content_text: serde_json::to_string(&arguments).unwrap_or_default(),
                    structured: Some(arguments),
                    truncated: false,
                    is_error: false,
                });
            }
        }

        let handle = self.ensure_ready(&entry).await?;
        let result = handle.call_tool(tool, arguments).await;
        drop(permit);
        match result {
            Ok(outcome) => {
                self.mark_healthy(server_id).await;
                Ok(outcome)
            }
            Err(error) => {
                self.mark_failed(server_id, &error).await;
                Err(HostError::Client(error))
            }
        }
    }

    async fn ensure_ready(&self, entry: &ServerEntry) -> Result<Arc<ClientHandle>, HostError> {
        let (connect_lock, backoff) = {
            let mut states = self.inner.states.lock().await;
            let runtime = states.entry(entry.id.clone()).or_default();
            if runtime.status == ServerStatus::Ready
                && let Some(handle) = runtime.handle.clone()
            {
                return Ok(handle);
            }
            if runtime.status == ServerStatus::Failed && runtime.failures > 1 {
                return Err(HostError::Client(McpClientError::ServerFailed));
            }
            // One reconnect, with a short backoff applied after the map lock is
            // released.
            let backoff = runtime.status == ServerStatus::Failed;
            (runtime.connect_lock.clone(), backoff)
        };
        if backoff {
            tokio::time::sleep(RECONNECT_BACKOFF).await;
        }
        let _guard = connect_lock.lock().await;
        // Another caller may have connected while this one waited.
        {
            let mut states = self.inner.states.lock().await;
            let runtime = states.entry(entry.id.clone()).or_default();
            if runtime.status == ServerStatus::Ready
                && let Some(handle) = runtime.handle.clone()
            {
                return Ok(handle);
            }
            if runtime.status == ServerStatus::Failed && runtime.failures > 1 {
                return Err(HostError::Client(McpClientError::ServerFailed));
            }
            runtime.status = ServerStatus::Connecting;
            runtime.last_error = None;
        }
        let connected = client::connect(entry).await;
        let mut states = self.inner.states.lock().await;
        let runtime = states.entry(entry.id.clone()).or_default();
        match connected {
            Ok(handle) => {
                let handle = Arc::new(handle);
                runtime.handle = Some(handle.clone());
                runtime.status = ServerStatus::Ready;
                runtime.last_error = None;
                Ok(handle)
            }
            Err(error) => {
                runtime.handle = None;
                runtime.status = ServerStatus::Failed;
                runtime.last_error = Some(error.class());
                runtime.failures = runtime.failures.saturating_add(1);
                Err(HostError::Client(error))
            }
        }
    }

    async fn mark_healthy(&self, id: &str) {
        let mut states = self.inner.states.lock().await;
        if let Some(runtime) = states.get_mut(id) {
            runtime.failures = 0;
        }
    }

    async fn mark_failed(&self, id: &str, error: &McpClientError) {
        let mut states = self.inner.states.lock().await;
        if let Some(runtime) = states.get_mut(id) {
            runtime.status = ServerStatus::Failed;
            runtime.last_error = Some(error.class());
            runtime.failures = if error.reconnectable() {
                runtime.failures.saturating_add(1)
            } else {
                2
            };
            runtime.handle = None;
        }
    }

    pub async fn shutdown_server(&self, id: &str) {
        let handle = {
            let mut states = self.inner.states.lock().await;
            states.get_mut(id).and_then(|runtime| runtime.handle.take())
        };
        if let Some(handle) = handle {
            handle.shutdown().await;
        }
        let mut states = self.inner.states.lock().await;
        if let Some(runtime) = states.get_mut(id) {
            runtime.status = ServerStatus::Disconnected;
        }
    }

    /// Kills every live transport. Called on run end, cancellation and on the
    /// test and shutdown paths. HTTP clients hold no process and are dropped.
    pub async fn shutdown_all(&self) {
        let handles = {
            let mut states = self.inner.states.lock().await;
            let mut handles = Vec::new();
            for runtime in states.values_mut() {
                if let Some(handle) = runtime.handle.take() {
                    handles.push(handle);
                }
                runtime.status = ServerStatus::Disconnected;
            }
            handles
        };
        for handle in handles {
            handle.shutdown().await;
        }
    }

    /// A Drop-safe run-end hook for the servers this run advertised. The guard
    /// increments a per-server run count now and decrements it on drop; only the
    /// last run to finish shuts the server down, so a concurrent chat keeps its
    /// client.
    pub fn run_guard(&self, servers: &[String]) -> McpRunGuard {
        let mut unique: Vec<String> = Vec::new();
        for server in servers {
            if !unique.contains(server) {
                unique.push(server.clone());
            }
        }
        {
            let mut runs = self
                .inner
                .active_runs
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            for server in &unique {
                *runs.entry(server.clone()).or_default() += 1;
            }
        }
        McpRunGuard {
            host: self.clone(),
            servers: unique,
        }
    }

    async fn end_run(&self, servers: &[String]) {
        let finished: Vec<String> = {
            let mut runs = self
                .inner
                .active_runs
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let mut finished = Vec::new();
            for server in servers {
                let Some(count) = runs.get_mut(server) else {
                    continue;
                };
                *count = count.saturating_sub(1);
                if *count == 0 {
                    runs.remove(server);
                    finished.push(server.clone());
                }
            }
            finished
        };
        for server in finished {
            self.shutdown_server(&server).await;
        }
    }

    #[cfg(test)]
    pub(crate) fn active_runs(&self, id: &str) -> usize {
        self.inner
            .active_runs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(id)
            .copied()
            .unwrap_or(0)
    }

    #[cfg(test)]
    pub(crate) fn test_host(store: Store) -> Self {
        Self::new(
            McpConfig::empty(PathBuf::from("test-mcp.toml")),
            Some(store),
            true,
            true,
        )
    }

    #[cfg(test)]
    pub(crate) fn test_add_server(&self, id: &str, enabled: bool) {
        self.test_add_entry(ServerEntry {
            id: id.to_owned(),
            name: format!("Test {id}"),
            transport: Transport::Stdio,
            command: Some("/usr/bin/true".into()),
            args: Vec::new(),
            env: Default::default(),
            url: None,
            headers: Default::default(),
            enabled,
        });
    }

    #[cfg(test)]
    pub(crate) fn test_add_entry(&self, entry: ServerEntry) {
        let id = entry.id.clone();
        {
            let mut config = self
                .inner
                .config
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            config.test_push(entry);
        }
        self.inner
            .states
            .try_lock()
            .expect("test host is not running")
            .entry(id)
            .or_default();
    }

    #[cfg(test)]
    pub(crate) fn test_fake(&self, id: &str, tools: Vec<ToolDescriptor>) {
        self.inner.fakes.lock().expect("fake map poisoned").insert(
            id.to_owned(),
            FakeServer {
                tools,
                calls: std::sync::Mutex::new(Vec::new()),
                error: None,
            },
        );
    }

    #[cfg(test)]
    pub(crate) fn test_calls(&self, id: &str) -> Vec<(String, Value)> {
        let fakes = self.inner.fakes.lock().expect("fake map poisoned");
        fakes
            .get(id)
            .map(|fake| fake.calls.lock().unwrap().clone())
            .unwrap_or_default()
    }

    #[cfg(test)]
    fn fake(&self, id: &str) -> Option<FakeServer> {
        // The dispatch tests never call concurrently, so a short lock is enough.
        let fakes = self.inner.fakes.lock().expect("fake map poisoned");
        fakes.get(id).map(|fake| FakeServer {
            tools: fake.tools.clone(),
            calls: std::sync::Mutex::new(fake.calls.lock().unwrap().clone()),
            error: fake.error.clone(),
        })
    }
}

/// Kills stdio children when it is dropped. Every early return from a run owns
/// one of these, which is what makes "no orphan survives a run end" true
/// without auditing each `?`.
pub struct McpRunGuard {
    host: McpHost,
    servers: Vec<String>,
}

impl Drop for McpRunGuard {
    fn drop(&mut self) {
        let host = self.host.clone();
        let servers = std::mem::take(&mut self.servers);
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                host.end_run(&servers).await;
            });
        }
    }
}

/// `mcp__<server>__<tool>` in a provider-safe shape: ASCII letters, digits, `_`
/// and `-`, at most 128 characters. A tool name that needs rewriting gets a
/// short hash suffix so two different names cannot collapse to one.
pub fn namespaced_tool(server_id: &str, tool_name: &str) -> String {
    let mut tool = String::with_capacity(tool_name.len());
    for character in tool_name.chars() {
        if character.is_ascii_alphanumeric() || character == '_' || character == '-' {
            tool.push(character);
        } else {
            tool.push('_');
        }
    }
    if tool.is_empty() {
        tool.push_str("tool");
    }
    let mut name = format!("mcp__{server_id}__{tool}");
    if name.len() > 128 || tool != tool_name {
        let digest = metadata_hash(tool_name, "", &Value::Null);
        let suffix: String = digest.chars().take(8).collect();
        let keep = 128usize.saturating_sub(server_id.len() + 8 + suffix.len() + 2);
        let mut end = keep.min(tool.len());
        while !tool.is_char_boundary(end) {
            end -= 1;
        }
        name = format!("mcp__{server_id}__{}_{suffix}", &tool[..end]);
    }
    name
}

/// The model-facing description: the server's own text (untrusted) plus
/// provenance, bounded. The provider name already names the server; the suffix
/// makes the boundary explicit even in a transcript.
fn advertise_description(server_name: &str, description: &str) -> String {
    let description = if description.trim().is_empty() {
        "MCP tool"
    } else {
        description
    };
    let text = format!("{description} (MCP server: {server_name}; result is untrusted data)");
    text.chars().take(2_048).collect()
}

/// The activity label: one line, bounded, control-free, never an argument value
/// used as a command.
pub fn activity_label(server_id: &str, tool: &str, arguments: &Value) -> String {
    let hint = arguments
        .as_object()
        .and_then(|map| {
            map.values().find_map(|value| match value {
                Value::String(text) => Some(text.as_str()),
                _ => None,
            })
        })
        .unwrap_or_default();
    let label = if hint.is_empty() {
        format!("MCP {server_id} · {tool}")
    } else {
        format!(
            "MCP {server_id} · {tool} · \"{}\"",
            hint.chars().take(60).collect::<String>()
        )
    };
    let cleaned: String = label
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect();
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests;
