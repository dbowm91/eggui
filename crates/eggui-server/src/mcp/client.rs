//! Integration M015: the two MCP transports.
//!
//! * **stdio** — one child process per server, spawned directly (never through
//!   a shell) into its own process group with a scrubbed environment. `Drop`
//!   and [`StdioClient::shutdown`] kill the whole group, so a server that
//!   forks a worker does not outlive the client.
//! * **Streamable HTTP** — the same hardened `reqwest` pattern as the widget
//!   host: redirects refused, every decompression codec off, a proxy bypass
//!   (an auth header must never travel through `HTTP_PROXY`), a bounded body
//!   and a per-call timeout.
//!
//! This implements the JSON-RPC subset a tool client needs — `initialize`,
//! `notifications/initialized`, `tools/list` and `tools/call` — rather than the
//! whole `rmcp` surface. That is deliberate: the security gate is redirect
//! refusal, decompression refusal, response caps, a scrubbed environment and
//! process-group reaping, and an SDK's builders do not promise all five. The
//! shape of every request and response is the stable `2026-07-28` revision.
//!
//! Nothing here logs a header, an environment value, a tool argument or a tool
//! result. Errors carry a class and a fixed sentence; a server-supplied error
//! string is never propagated to the model or to a log.

use std::{
    process::Stdio,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use reqwest::header::{self, HeaderName, HeaderValue};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, ChildStdout, Command},
    sync::Mutex,
};
use url::{Host, Url};

use super::config::{ServerEntry, Transport};

pub const MCP_PROTOCOL_VERSION: &str = "2026-07-28";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
pub const CALL_TIMEOUT: Duration = Duration::from_secs(30);
const HTTP_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// One JSON-RPC frame or HTTP body. A larger frame is a protocol failure; the
/// dispatch path turns it into a truncated tool result rather than a run
/// failure.
pub const MAX_FRAME_BYTES: usize = 1024 * 1024;
/// The model-visible result cap, matching the plan's 64 KiB.
pub const MAX_CONTENT_BYTES: usize = 64 * 1024;
/// A tool schema larger than this disables the tool: a provider request cannot
/// carry it.
pub const MAX_SCHEMA_BYTES: usize = 64 * 1024;
const MAX_DESCRIPTION_BYTES: usize = 64 * 1024;

const TRUNCATED_MARKER: &str = "\n…[truncated at 64 KiB]";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum McpClientError {
    /// The server is not configured or not enabled.
    Unavailable,
    /// Spawn, DNS, TLS or socket failure.
    Transport,
    /// The handshake or the call exceeded its budget.
    Timeout,
    /// A non-2xx HTTP response. The status is kept for the class only.
    Http(u16),
    /// A 3xx response. Redirects are never followed.
    Redirected,
    /// The server answered with something that is not this protocol.
    Malformed(&'static str),
    /// The server omitted `protocolVersion` or refused the handshake.
    Protocol,
    /// The server returned a JSON-RPC error.
    Rpc,
    /// The frame or the body exceeded the cap.
    ResultTooLarge,
    /// The process exited (or was reaped) while a call was in flight.
    ServerFailed,
}

impl McpClientError {
    /// A stable class for the server log and the status row. Never contains
    /// server text.
    pub const fn class(&self) -> &'static str {
        match self {
            Self::Unavailable => "unavailable",
            Self::Transport => "transport",
            Self::Timeout => "timeout",
            Self::Http(_) => "http",
            Self::Redirected => "redirected",
            Self::Malformed(_) => "malformed",
            Self::Protocol => "protocol",
            Self::Rpc => "rpc",
            Self::ResultTooLarge => "result_too_large",
            Self::ServerFailed => "server_failed",
        }
    }

    /// The typed tool error the dispatch path returns.
    pub const fn dispatch_code(&self) -> &'static str {
        match self {
            Self::Timeout => "mcp_timeout",
            Self::ResultTooLarge => "mcp_result_too_large",
            Self::Unavailable => "mcp_unavailable",
            _ => "mcp_server_failed",
        }
    }

    pub const fn message(&self) -> &'static str {
        match self {
            Self::Unavailable => "That MCP server is not available for this run.",
            Self::Timeout => "The MCP server did not answer before the call timeout.",
            Self::Http(500..=599) => "The MCP server failed.",
            Self::Http(401 | 403) => "The MCP server refused the request.",
            Self::Http(_) => "The MCP server returned an error response.",
            Self::Redirected => "The MCP server redirected the request; redirects are refused.",
            Self::Malformed(_) => "The MCP server returned a malformed response.",
            Self::Protocol => "The MCP server does not speak a compatible protocol.",
            Self::Rpc => "The MCP server returned an error.",
            Self::ResultTooLarge => "The MCP result exceeded the 64 KiB limit and was truncated.",
            Self::Transport => "The MCP server could not be reached.",
            Self::ServerFailed => "The MCP server exited or failed.",
        }
    }

    /// A dead transport is worth one reconnect; a protocol or argument failure
    /// is not.
    pub const fn reconnectable(&self) -> bool {
        matches!(self, Self::Transport | Self::ServerFailed)
    }
}

/// One tool as the server reports it. The description is bounded before it is
/// hashed and truncated again before it is advertised.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolDescriptor {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

/// A completed call, already bounded.
#[derive(Debug, Clone, PartialEq)]
pub struct CallOutcome {
    pub content_text: String,
    pub structured: Option<Value>,
    pub truncated: bool,
    pub is_error: bool,
}

impl CallOutcome {
    fn truncated_result() -> Self {
        Self {
            content_text:
                "The MCP result exceeded the 1 MiB transport cap; only a marker is shown."
                    .to_owned(),
            structured: None,
            truncated: true,
            is_error: false,
        }
    }
}

/// One live transport. The registry owns it behind an `Arc` and serializes
/// stdio requests on the connection itself.
pub enum ClientHandle {
    Stdio(Mutex<StdioClient>),
    Http(HttpClient),
}

impl std::fmt::Debug for ClientHandle {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Stdio(_) => formatter.write_str("ClientHandle::Stdio(..)"),
            Self::Http(_) => formatter.write_str("ClientHandle::Http(..)"),
        }
    }
}

impl ClientHandle {
    pub async fn list_tools(&self) -> Result<Vec<ToolDescriptor>, McpClientError> {
        match self {
            Self::Stdio(client) => {
                let mut client = client.lock().await;
                tokio::time::timeout(CALL_TIMEOUT, client.list_tools())
                    .await
                    .map_err(|_| McpClientError::Timeout)?
            }
            Self::Http(client) => tokio::time::timeout(CALL_TIMEOUT, client.list_tools())
                .await
                .map_err(|_| McpClientError::Timeout)?,
        }
    }

    pub async fn call_tool(
        &self,
        name: &str,
        arguments: Value,
    ) -> Result<CallOutcome, McpClientError> {
        match self {
            Self::Stdio(client) => {
                let mut client = client.lock().await;
                match tokio::time::timeout(CALL_TIMEOUT, client.call_tool(name, arguments)).await {
                    Ok(Ok(outcome)) => Ok(outcome),
                    Ok(Err(McpClientError::ResultTooLarge)) => Ok(CallOutcome::truncated_result()),
                    Ok(Err(error)) => Err(error),
                    Err(_) => Err(McpClientError::Timeout),
                }
            }
            Self::Http(client) => {
                match tokio::time::timeout(CALL_TIMEOUT, client.call_tool(name, arguments)).await {
                    Ok(Ok(outcome)) => Ok(outcome),
                    Ok(Err(McpClientError::ResultTooLarge)) => Ok(CallOutcome::truncated_result()),
                    Ok(Err(error)) => Err(error),
                    Err(_) => Err(McpClientError::Timeout),
                }
            }
        }
    }

    /// Kills a stdio process group. HTTP has nothing to reap.
    pub async fn shutdown(&self) {
        if let Self::Stdio(client) = self {
            client.lock().await.shutdown().await;
        }
    }
}

/// Connect one configured server. The caller applies a backoff and the
/// reconnect budget; this only performs one attempt.
pub async fn connect(entry: &ServerEntry) -> Result<ClientHandle, McpClientError> {
    match entry.transport {
        Transport::Stdio => {
            let client = tokio::time::timeout(CONNECT_TIMEOUT, StdioClient::connect(entry))
                .await
                .map_err(|_| McpClientError::Timeout)??;
            Ok(ClientHandle::Stdio(Mutex::new(client)))
        }
        Transport::Http => {
            let client = HttpClient::connect(entry).await?;
            tokio::time::timeout(CONNECT_TIMEOUT, client.initialize())
                .await
                .map_err(|_| McpClientError::Timeout)??;
            Ok(ClientHandle::Http(client))
        }
    }
}

// ---------------------------------------------------------------------------
// stdio
// ---------------------------------------------------------------------------

pub struct StdioClient {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: u64,
    pid: u32,
}

impl StdioClient {
    pub async fn connect(entry: &ServerEntry) -> Result<Self, McpClientError> {
        let command = entry
            .command
            .as_deref()
            .ok_or(McpClientError::Unavailable)?;
        let mut command_builder = Command::new(command);
        command_builder
            .args(&entry.args)
            // The scrubbed environment: the owner's configured values plus
            // exactly PATH, HOME and LANG. Without this a server would inherit
            // every provider key the harness holds.
            .env_clear();
        for key in ["PATH", "HOME", "LANG"] {
            if let Ok(value) = std::env::var(key) {
                command_builder.env(key, value);
            }
        }
        for (key, value) in &entry.env {
            command_builder.env(key, value);
        }
        command_builder
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            // stderr is discarded: a server that logs a token to stderr must
            // not put it in an EggUI log pipe. The cost is that a crash gives
            // no diagnostic beyond the exit status, which is the accepted
            // trade for "never log a secret".
            .stderr(Stdio::null())
            .kill_on_drop(true);
        #[cfg(unix)]
        {
            // A new process group, so the kill below reaches a server's own
            // worker processes too. Tokio's `Command` exposes this inherently.
            command_builder.process_group(0);
        }
        let mut child = command_builder
            .spawn()
            .map_err(|_| McpClientError::Transport)?;
        let pid = child.id().ok_or(McpClientError::Transport)?;
        let stdin = child.stdin.take().ok_or(McpClientError::Transport)?;
        let stdout = child.stdout.take().ok_or(McpClientError::Transport)?;
        let mut client = Self {
            child,
            stdin,
            stdout: BufReader::new(stdout),
            next_id: 1,
            pid,
        };
        client.handshake().await?;
        Ok(client)
    }

    async fn handshake(&mut self) -> Result<(), McpClientError> {
        let result = self
            .request(
                "initialize",
                json!({
                    "protocolVersion": MCP_PROTOCOL_VERSION,
                    "capabilities": {},
                    "clientInfo": {
                        "name": "EggUI",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }),
            )
            .await?;
        let protocol = result
            .get("protocolVersion")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if protocol.is_empty() || protocol.len() > 64 {
            return Err(McpClientError::Protocol);
        }
        // Best effort: a server that does not accept the notification still
        // answers `tools/list` on the stable revision.
        self.notify("notifications/initialized", json!({})).await?;
        Ok(())
    }

    pub async fn list_tools(&mut self) -> Result<Vec<ToolDescriptor>, McpClientError> {
        let result = self.request("tools/list", json!({})).await?;
        parse_tools(&result)
    }

    pub async fn call_tool(
        &mut self,
        name: &str,
        arguments: Value,
    ) -> Result<CallOutcome, McpClientError> {
        let result = self
            .request(
                "tools/call",
                json!({ "name": name, "arguments": arguments }),
            )
            .await?;
        parse_call_result(&result)
    }

    async fn notify(&mut self, method: &str, params: Value) -> Result<(), McpClientError> {
        let frame = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        });
        self.write_frame(&frame).await
    }

    async fn request(&mut self, method: &str, params: Value) -> Result<Value, McpClientError> {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let frame = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        self.write_frame(&frame).await?;
        loop {
            let Some(line) = self.read_frame().await? else {
                return Err(McpClientError::ServerFailed);
            };
            let Ok(value) = serde_json::from_str::<Value>(&line) else {
                // A server that writes a log line to stdout is tolerated; it is
                // never interpreted and never logged.
                continue;
            };
            if value.get("id").and_then(Value::as_u64) == Some(id) {
                if value.get("error").is_some() {
                    return Err(McpClientError::Rpc);
                }
                return value
                    .get("result")
                    .cloned()
                    .ok_or(McpClientError::Malformed("a response without result"));
            }
            // A server-to-client request we do not support. Answer so the
            // server is not left waiting; the answer carries no data.
            if let (Some(request_id), Some(_)) =
                (value.get("id"), value.get("method").and_then(Value::as_str))
            {
                let _ = self
                    .write_frame(&json!({
                        "jsonrpc": "2.0",
                        "id": request_id,
                        "error": { "code": -32601, "message": "Method not supported" }
                    }))
                    .await;
            }
        }
    }

    async fn write_frame(&mut self, frame: &Value) -> Result<(), McpClientError> {
        let mut encoded =
            serde_json::to_vec(frame).map_err(|_| McpClientError::Malformed("encode"))?;
        if encoded.len() > MAX_FRAME_BYTES {
            return Err(McpClientError::ResultTooLarge);
        }
        encoded.push(b'\n');
        self.stdin
            .write_all(&encoded)
            .await
            .map_err(|_| McpClientError::ServerFailed)?;
        self.stdin
            .flush()
            .await
            .map_err(|_| McpClientError::ServerFailed)
    }

    async fn read_frame(&mut self) -> Result<Option<String>, McpClientError> {
        let mut buffer = Vec::new();
        loop {
            let chunk = self
                .stdout
                .fill_buf()
                .await
                .map_err(|_| McpClientError::ServerFailed)?;
            if chunk.is_empty() {
                return if buffer.is_empty() {
                    Ok(None)
                } else {
                    Err(McpClientError::Malformed("unterminated frame"))
                };
            }
            let (take, complete) = match chunk.iter().position(|byte| *byte == b'\n') {
                Some(position) => (position + 1, true),
                None => (chunk.len(), false),
            };
            if buffer.len().saturating_add(take) > MAX_FRAME_BYTES {
                return Err(McpClientError::ResultTooLarge);
            }
            buffer.extend_from_slice(&chunk[..take]);
            self.stdout.consume(take);
            if complete {
                break;
            }
        }
        String::from_utf8(buffer)
            .map(Some)
            .map_err(|_| McpClientError::Malformed("utf8"))
    }

    #[cfg(test)]
    pub fn pid(&self) -> u32 {
        self.pid
    }

    fn kill_group(&mut self) {
        #[cfg(unix)]
        {
            // The child is the group leader (`process_group(0)`), so a negative
            // pid signals the whole group. Probe the *group*, not the leader: a
            // server that exits can leave background children in its group, and
            // skipping the kill because the leader was already reaped would
            // orphan exactly those children. An empty group answers ESRCH, so a
            // dead leader with no children signals nothing.
            //
            // SAFETY: kill(2) with a negative pid is the documented
            // process-group form. The pid came from `Child::id`; signal 0
            // delivers nothing.
            unsafe {
                if libc::kill(-(self.pid as i32), 0) == 0 {
                    libc::kill(-(self.pid as i32), libc::SIGKILL);
                }
            }
        }
    }

    /// Kill the process group and reap the leader. Used on cancel and run end.
    pub async fn shutdown(&mut self) {
        self.kill_group();
        let _ = self.child.start_kill();
        let _ = tokio::time::timeout(Duration::from_secs(2), self.child.wait()).await;
    }
}

impl Drop for StdioClient {
    fn drop(&mut self) {
        self.kill_group();
        let _ = self.child.start_kill();
    }
}

fn parse_tools(result: &Value) -> Result<Vec<ToolDescriptor>, McpClientError> {
    let tools = result
        .get("tools")
        .and_then(Value::as_array)
        .ok_or(McpClientError::Malformed("tools"))?;
    let mut descriptors = Vec::new();
    for tool in tools {
        let Some(name) = tool.get("name").and_then(Value::as_str) else {
            continue;
        };
        if name.is_empty() || name.len() > 128 || name.chars().any(char::is_control) {
            continue;
        }
        let description = tool
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if description.len() > MAX_DESCRIPTION_BYTES {
            continue;
        }
        let input_schema = tool
            .get("inputSchema")
            .cloned()
            .unwrap_or_else(|| json!({"type": "object"}));
        if !input_schema.is_object() {
            // "A schema the client cannot parse disables the tool." Skipping is
            // the disable: it never reaches approval or advertisement.
            continue;
        }
        if serde_json::to_vec(&input_schema)
            .map(|encoded| encoded.len() > MAX_SCHEMA_BYTES)
            .unwrap_or(true)
        {
            continue;
        }
        descriptors.push(ToolDescriptor {
            name: name.to_owned(),
            description: description.to_owned(),
            input_schema,
        });
    }
    Ok(descriptors)
}

fn parse_call_result(result: &Value) -> Result<CallOutcome, McpClientError> {
    let mut text = String::new();
    let mut truncated = false;
    if let Some(parts) = result.get("content").and_then(Value::as_array) {
        for part in parts {
            if part.get("type").and_then(Value::as_str) != Some("text") {
                continue;
            }
            let Some(piece) = part.get("text").and_then(Value::as_str) else {
                continue;
            };
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(piece);
            if text.len() > MAX_CONTENT_BYTES {
                truncated = true;
                break;
            }
        }
    }
    if text.len() > MAX_CONTENT_BYTES {
        let mut end = MAX_CONTENT_BYTES;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        text.push_str(TRUNCATED_MARKER);
    }
    let mut structured = result.get("structuredContent").cloned();
    if structured
        .as_ref()
        .and_then(|value| serde_json::to_vec(value).ok())
        .is_some_and(|encoded| encoded.len() > MAX_CONTENT_BYTES)
    {
        structured = None;
        truncated = true;
    }
    Ok(CallOutcome {
        content_text: text,
        structured,
        truncated,
        is_error: result
            .get("isError")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
}

// ---------------------------------------------------------------------------
// Streamable HTTP
// ---------------------------------------------------------------------------

struct HttpSession {
    id: Option<String>,
    protocol: String,
    initialized: bool,
}

pub struct HttpClient {
    http: reqwest::Client,
    endpoint: Url,
    headers: Vec<(HeaderName, HeaderValue)>,
    session: Mutex<HttpSession>,
    /// The `Mcp-Session-Id` of the last response. Written by `rpc`, read once
    /// by `initialize`; kept separate from `session` so a request never holds
    /// the session lock while waiting on the network.
    last_session_id: Mutex<Option<String>>,
    next_id: AtomicU64,
}

impl HttpClient {
    pub async fn connect(entry: &ServerEntry) -> Result<Self, McpClientError> {
        let raw = entry.url.as_deref().ok_or(McpClientError::Unavailable)?;
        let url = Url::parse(raw).map_err(|_| McpClientError::Unavailable)?;
        if !matches!(url.scheme(), "https" | "http") {
            return Err(McpClientError::Unavailable);
        }
        if url.scheme() == "http" {
            let loopback = match url.host() {
                Some(Host::Ipv4(address)) => address.is_loopback(),
                Some(Host::Ipv6(address)) => address.is_loopback(),
                Some(Host::Domain(domain)) => domain.eq_ignore_ascii_case("localhost"),
                None => false,
            };
            if !loopback {
                return Err(McpClientError::Unavailable);
            }
        }
        let mut builder = reqwest::Client::builder()
            .timeout(CALL_TIMEOUT)
            .connect_timeout(HTTP_CONNECT_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            // An auth header must never be forwarded to an environment proxy.
            .no_proxy()
            .no_gzip()
            .no_brotli()
            .no_deflate()
            .no_zstd()
            .pool_max_idle_per_host(1)
            .user_agent(concat!("EggUI/", env!("CARGO_PKG_VERSION")));
        if url.scheme() == "http"
            && let Some(Host::Domain(domain)) = url.host()
            && domain.eq_ignore_ascii_case("localhost")
        {
            // Resolve `localhost` once and pin it; every answer must be loopback.
            let port = url.port().ok_or(McpClientError::Unavailable)?;
            let resolved = tokio::net::lookup_host((domain, port))
                .await
                .map_err(|_| McpClientError::Transport)?;
            let addresses: Vec<std::net::SocketAddr> = resolved.collect();
            if addresses.is_empty() || addresses.iter().any(|address| !address.ip().is_loopback()) {
                return Err(McpClientError::Unavailable);
            }
            builder = builder.resolve(domain, addresses[0]);
        }
        let http = builder.build().map_err(|_| McpClientError::Transport)?;
        let mut headers = Vec::new();
        for (name, value) in &entry.headers {
            let header_name =
                HeaderName::from_bytes(name.as_bytes()).map_err(|_| McpClientError::Unavailable)?;
            let header_value =
                HeaderValue::from_str(value).map_err(|_| McpClientError::Unavailable)?;
            headers.push((header_name, header_value));
        }
        Ok(Self {
            http,
            endpoint: url,
            headers,
            session: Mutex::new(HttpSession {
                id: None,
                protocol: MCP_PROTOCOL_VERSION.to_owned(),
                initialized: false,
            }),
            last_session_id: Mutex::new(None),
            next_id: AtomicU64::new(1),
        })
    }

    async fn initialize(&self) -> Result<(), McpClientError> {
        let mut session = self.session.lock().await;
        if session.initialized {
            return Ok(());
        }
        let id = 1;
        let result = self
            .rpc(
                Some(id),
                "initialize",
                json!({
                    "protocolVersion": MCP_PROTOCOL_VERSION,
                    "capabilities": {},
                    "clientInfo": { "name": "EggUI", "version": env!("CARGO_PKG_VERSION") }
                }),
                None,
                None,
            )
            .await?;
        let protocol = result
            .get("protocolVersion")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if protocol.is_empty() || protocol.len() > 64 {
            return Err(McpClientError::Protocol);
        }
        session.protocol = protocol.to_owned();
        session.id = self.last_session_id.lock().await.clone();
        let session_id = session.id.clone();
        let protocol_for_header = session.protocol.clone();
        self.rpc(
            None,
            "notifications/initialized",
            json!({}),
            session_id.as_deref(),
            Some(&protocol_for_header),
        )
        .await?;
        session.initialized = true;
        Ok(())
    }

    async fn list_tools(&self) -> Result<Vec<ToolDescriptor>, McpClientError> {
        self.initialize().await?;
        let (id, protocol, session_id) = self.request_context().await;
        let result = self
            .rpc(
                Some(id),
                "tools/list",
                json!({}),
                session_id.as_deref(),
                Some(&protocol),
            )
            .await?;
        parse_tools(&result)
    }

    async fn call_tool(&self, name: &str, arguments: Value) -> Result<CallOutcome, McpClientError> {
        self.initialize().await?;
        let (id, protocol, session_id) = self.request_context().await;
        let result = self
            .rpc(
                Some(id),
                "tools/call",
                json!({ "name": name, "arguments": arguments }),
                session_id.as_deref(),
                Some(&protocol),
            )
            .await?;
        parse_call_result(&result)
    }

    async fn request_context(&self) -> (u64, String, Option<String>) {
        let session = self.session.lock().await;
        (
            self.next_id.fetch_add(1, Ordering::SeqCst),
            session.protocol.clone(),
            session.id.clone(),
        )
    }

    /// One JSON-RPC request or notification. `session_id` and `protocol` are
    /// passed explicitly so the initializer can call this while holding the
    /// session lock.
    async fn rpc(
        &self,
        id: Option<u64>,
        method: &str,
        params: Value,
        session_id: Option<&str>,
        protocol: Option<&str>,
    ) -> Result<Value, McpClientError> {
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
        for (name, value) in &self.headers {
            request = request.header(name, value);
        }
        if let Some(session_id) = session_id.filter(|value| !value.is_empty()) {
            request = request.header("Mcp-Session-Id", session_id);
        }
        if let Some(protocol) = protocol {
            request = request.header("MCP-Protocol-Version", protocol);
        }
        let response = request.send().await.map_err(|error| {
            if error.is_timeout() {
                McpClientError::Timeout
            } else {
                McpClientError::Transport
            }
        })?;
        let status = response.status();
        if (300..400).contains(&status.as_u16()) {
            return Err(McpClientError::Redirected);
        }
        if !status.is_success() {
            return Err(McpClientError::Http(status.as_u16()));
        }
        if let Some(session_id) = response
            .headers()
            .get("Mcp-Session-Id")
            .and_then(|value| value.to_str().ok())
            .filter(|value| value.len() <= 256)
            .map(str::to_owned)
        {
            *self.last_session_id.lock().await = Some(session_id);
        }
        let body = read_bounded(response).await?;
        if body.is_empty() {
            return Ok(Value::Null);
        }
        match serde_json::from_slice::<Value>(&body) {
            Ok(value) => extract_response(value, id),
            Err(_) => {
                let value = parse_sse_body(&body, id)?;
                extract_response(value, id)
            }
        }
    }
}

fn extract_response(value: Value, id: Option<u64>) -> Result<Value, McpClientError> {
    if let Some(id) = id
        && value.get("id").and_then(Value::as_u64) != Some(id)
    {
        return Err(McpClientError::Malformed("mismatched id"));
    }
    if value.get("error").is_some() {
        return Err(McpClientError::Rpc);
    }
    Ok(value.get("result").cloned().unwrap_or(Value::Null))
}

async fn read_bounded(response: reqwest::Response) -> Result<Vec<u8>, McpClientError> {
    use futures_util::StreamExt;
    if response
        .content_length()
        .is_some_and(|length| length > MAX_FRAME_BYTES as u64)
    {
        return Err(McpClientError::ResultTooLarge);
    }
    let mut stream = response.bytes_stream();
    let mut body = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|error| {
            if error.is_timeout() {
                McpClientError::Timeout
            } else {
                McpClientError::Transport
            }
        })?;
        if body.len().saturating_add(chunk.len()) > MAX_FRAME_BYTES {
            return Err(McpClientError::ResultTooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

fn parse_sse_body(body: &[u8], id: Option<u64>) -> Result<Value, McpClientError> {
    let text = std::str::from_utf8(body).map_err(|_| McpClientError::Malformed("utf8"))?;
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
        if id.is_none() || value.get("id").and_then(Value::as_u64) == id {
            found = Some(value);
            break;
        }
    }
    found.ok_or(McpClientError::Malformed("sse data"))
}

#[cfg(test)]
mod tests;
