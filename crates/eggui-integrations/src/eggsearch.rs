//! Optional, loopback-only Eggsearch Streamable HTTP client.

use reqwest::{Client, Url, redirect::Policy};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex;

pub const DEFAULT_ENDPOINT: &str = "http://127.0.0.1:11320/mcp";
const MAX_RPC_BYTES: usize = 2 * 1024 * 1024;
const MAX_SNAPSHOT_CHARS: usize = 12_000;
const SUPPORTED_PROTOCOLS: &[&str] = &["2025-03-26", "2025-06-18"];
const REQUIRED_TOOLS: &[&str] = &["web_search", "web_fetch"];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Evidence {
    pub id: String,
    pub title: String,
    pub url: String,
    pub snippet: String,
    pub trust: String,
    pub fetched: bool,
    pub content_snapshot: Option<String>,
    pub snapshot_sha256: Option<String>,
    pub fetched_at_ms: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct EggsearchInfo {
    pub server_name: String,
    pub server_version: String,
    pub protocol: String,
    pub tools: Vec<String>,
}

#[derive(Debug, Clone)]
struct Session {
    id: Option<String>,
    protocol: String,
    server_name: String,
    server_version: String,
    tools: Vec<String>,
}

#[derive(Debug, Clone)]
enum RpcError {
    Transport,
    Status(u16),
    Tool,
    Malformed,
}

impl std::fmt::Display for RpcError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Transport => formatter.write_str("Eggsearch MCP is unavailable."),
            Self::Status(_) => formatter.write_str("Eggsearch MCP returned an error status."),
            Self::Tool => {
                formatter.write_str("Eggsearch could not complete the requested operation.")
            }
            Self::Malformed => formatter.write_str("Eggsearch returned malformed content."),
        }
    }
}

#[derive(Clone, Debug)]
pub struct EggsearchClient {
    endpoint: Url,
    client: Client,
    session: Arc<Mutex<Option<Session>>>,
}

impl EggsearchClient {
    pub fn new(endpoint: &str) -> Result<Self, String> {
        let endpoint = Url::parse(endpoint).map_err(|_| "Invalid Eggsearch MCP endpoint URL.")?;
        let host = endpoint.host_str().unwrap_or_default();
        let loopback = host.eq_ignore_ascii_case("localhost")
            || endpoint.host().is_some_and(|host| {
                matches!(host, url::Host::Ipv4(ip) if ip.is_loopback())
                    || matches!(host, url::Host::Ipv6(ip) if ip.is_loopback())
            });
        if endpoint.scheme() != "http"
            || !loopback
            || endpoint.username() != ""
            || endpoint.password().is_some()
            || endpoint.query().is_some()
            || endpoint.fragment().is_some()
        {
            return Err("Eggsearch MCP must use a loopback HTTP endpoint without credentials or query parameters.".into());
        }
        let client = Client::builder()
            .timeout(Duration::from_secs(90))
            .redirect(Policy::none())
            .build()
            .map_err(|_| "Could not initialize Eggsearch HTTP client.")?;
        Ok(Self {
            endpoint,
            client,
            session: Arc::new(Mutex::new(None)),
        })
    }

    pub fn endpoint(&self) -> &str {
        self.endpoint.as_str()
    }

    pub async fn probe(&self) -> Result<EggsearchInfo, String> {
        for attempt in 0..2 {
            let session = self.ensure_session().await?;
            match self.list_tools(&session).await {
                Ok(tools) => {
                    require_tools(&tools)?;
                    if let Some(cached) = self.session.lock().await.as_mut() {
                        cached.tools = tools.clone();
                    }
                    return Ok(EggsearchInfo {
                        server_name: session.server_name,
                        server_version: session.server_version,
                        protocol: session.protocol,
                        tools,
                    });
                }
                Err(_error) if attempt == 0 => {
                    *self.session.lock().await = None;
                }
                Err(error) => return Err(error),
            }
        }
        Err("Eggsearch MCP session could not be re-established.".into())
    }

    pub async fn search(
        &self,
        query: &str,
        max_results: usize,
    ) -> Result<(Vec<Evidence>, Vec<String>), String> {
        let value = self
            .call_tool(
                "web_search",
                json!({"query":query,"max_results":max_results.min(10),"response_detail":"compact"}),
            )
            .await?;
        let cards = value
            .get("results")
            .and_then(Value::as_array)
            .ok_or("Eggsearch returned no result list.")?;
        let mut warnings = search_warnings(&value);
        let failed = retrieval_failed(&value);
        if failed && !warnings.iter().any(|warning| warning.contains("provider")) {
            warnings.push("One or more search providers failed.".into());
        }
        if cards.is_empty() {
            if failed {
                return Err("Eggsearch search failed.".into());
            }
            return Ok((Vec::new(), warnings));
        }
        let mut evidence = Vec::new();
        for card in cards.iter().take(10) {
            let framed_id = card.get("id").and_then(Value::as_str).unwrap_or_default();
            let stable_id = card
                .get("stable_id")
                .and_then(Value::as_str)
                .filter(|id| valid_evidence_id(id))
                .unwrap_or(framed_id);
            let raw_title = card
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let raw_snippet = card
                .get("snippet")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let framed = card
                .pointer("/trust_markers/text_framed")
                .and_then(Value::as_bool)
                == Some(true);
            let title = clean_framed(raw_title, "title", framed_id, framed);
            let snippet = clean_framed(raw_snippet, "snippet", framed_id, framed);
            let url = card.get("url").and_then(Value::as_str).unwrap_or_default();
            if !valid_evidence_id(stable_id) || title.trim().is_empty() || !valid_source_url(url) {
                continue;
            }
            evidence.push(Evidence {
                id: stable_id.chars().take(128).collect(),
                title: title.chars().take(500).collect(),
                url: url.chars().take(2048).collect(),
                snippet: snippet.chars().take(2000).collect(),
                trust: "external_untrusted".into(),
                fetched: false,
                content_snapshot: None,
                snapshot_sha256: None,
                fetched_at_ms: None,
            });
        }
        if evidence.is_empty() && failed {
            return Err("Eggsearch search failed.".into());
        }
        Ok((evidence, warnings))
    }

    pub async fn fetch(&self, url: &str, _focus: &str) -> Result<(String, String), String> {
        if !valid_source_url(url) {
            return Err("Selected evidence URL is invalid.".into());
        }
        let value = self
            .call_tool(
                "web_fetch",
                json!({"url":url,"max_chars":MAX_SNAPSHOT_CHARS,"extract_mode":"markdown","include_links":false,"response_detail":"compact"}),
            )
            .await?;
        if value.get("fetched").and_then(Value::as_bool) == Some(false) {
            return Err("Eggsearch returned no extracted source text.".into());
        }
        let raw = find_snapshot(&value).ok_or("Eggsearch returned no extracted source text.")?;
        let framed_id = value
            .get("final_url")
            .or_else(|| value.get("url"))
            .and_then(Value::as_str)
            .unwrap_or(url);
        let framed = value
            .pointer("/trust_markers/text_framed")
            .and_then(Value::as_bool)
            == Some(true);
        let content: String = clean_framed(raw, "text", framed_id, framed)
            .chars()
            .take(MAX_SNAPSHOT_CHARS)
            .collect();
        if content.trim().is_empty() {
            return Err("Eggsearch returned no extracted source text.".into());
        }
        let hash = format!("{:x}", Sha256::digest(content.as_bytes()));
        Ok((content, hash))
    }

    async fn ensure_session(&self) -> Result<Session, String> {
        let mut guard = self.session.lock().await;
        if let Some(session) = guard.as_ref() {
            return Ok(session.clone());
        }
        let (initialized, session_id) = self
            .post_rpc(
                json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"eggui","version":env!("CARGO_PKG_VERSION")}}}),
                None,
                None,
            )
            .await
            .map_err(|error| error.to_string())?;
        let protocol = initialized
            .pointer("/result/protocolVersion")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        if !SUPPORTED_PROTOCOLS.contains(&protocol.as_str()) {
            return Err("Eggsearch MCP does not support a compatible tools protocol.".into());
        }
        if initialized.pointer("/result/capabilities/tools").is_none() {
            return Err("Eggsearch MCP does not support the required tools protocol.".into());
        }
        let server_name = initialized
            .pointer("/result/serverInfo/name")
            .and_then(Value::as_str)
            .unwrap_or("eggsearch")
            .chars()
            .take(128)
            .collect();
        let server_version = initialized
            .pointer("/result/serverInfo/version")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .chars()
            .take(64)
            .collect();
        let mut session = Session {
            id: session_id,
            protocol,
            server_name,
            server_version,
            tools: Vec::new(),
        };
        let _ = self
            .post_rpc(
                json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
                session.id.as_deref(),
                Some(&session.protocol),
            )
            .await;
        session.tools = self.list_tools(&session).await?;
        require_tools(&session.tools)?;
        *guard = Some(session.clone());
        Ok(session)
    }

    async fn list_tools(&self, session: &Session) -> Result<Vec<String>, String> {
        let (value, _) = self
            .post_rpc(
                json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}),
                session.id.as_deref(),
                Some(&session.protocol),
            )
            .await
            .map_err(|error| error.to_string())?;
        let tools = value
            .pointer("/result/tools")
            .and_then(Value::as_array)
            .ok_or("Eggsearch MCP returned no tool list.")?;
        Ok(tools
            .iter()
            .filter_map(|tool| tool.get("name").and_then(Value::as_str))
            .map(|name| name.chars().take(128).collect())
            .collect())
    }

    async fn call_tool(&self, name: &str, arguments: Value) -> Result<Value, String> {
        for attempt in 0..2 {
            let session = self.ensure_session().await?;
            match self
                .call_tool_with_session(&session, name, arguments.clone())
                .await
            {
                Ok(value) => return Ok(value),
                Err(RpcError::Status(404)) if attempt == 0 => {
                    *self.session.lock().await = None;
                }
                Err(error) => return Err(error.to_string()),
            }
        }
        Err("Eggsearch MCP session could not be re-established.".into())
    }

    async fn call_tool_with_session(
        &self,
        session: &Session,
        name: &str,
        arguments: Value,
    ) -> Result<Value, RpcError> {
        let (result, _) = self
            .post_rpc(
                json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":name,"arguments":arguments}}),
                session.id.as_deref(),
                Some(&session.protocol),
            )
            .await?;
        if result.get("error").is_some()
            || result.pointer("/result/isError").and_then(Value::as_bool) == Some(true)
        {
            return Err(RpcError::Tool);
        }
        if let Some(structured) = result.pointer("/result/structuredContent") {
            return Ok(structured.clone());
        }
        let text = result
            .pointer("/result/content/0/text")
            .and_then(Value::as_str)
            .ok_or(RpcError::Malformed)?;
        serde_json::from_str(text).map_err(|_| RpcError::Malformed)
    }

    async fn post_rpc(
        &self,
        payload: Value,
        session: Option<&str>,
        protocol: Option<&str>,
    ) -> Result<(Value, Option<String>), RpcError> {
        let mut request = self
            .client
            .post(self.endpoint.clone())
            .header("Accept", "application/json, text/event-stream")
            .json(&payload);
        if let Some(session) = session {
            request = request.header("Mcp-Session-Id", session);
        }
        if let Some(protocol) = protocol {
            request = request.header("Mcp-Protocol-Version", protocol);
        }
        let response = request.send().await.map_err(|_| RpcError::Transport)?;
        if !response.status().is_success() {
            return Err(RpcError::Status(response.status().as_u16()));
        }
        let session = response
            .headers()
            .get("Mcp-Session-Id")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let bytes = response.bytes().await.map_err(|_| RpcError::Transport)?;
        if bytes.len() > MAX_RPC_BYTES {
            return Err(RpcError::Malformed);
        }
        let body = String::from_utf8(bytes.to_vec()).map_err(|_| RpcError::Malformed)?;
        let mut parsed = None;
        for line in body.lines().filter_map(|line| line.strip_prefix("data: ")) {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            if let Ok(value) = serde_json::from_str::<Value>(line)
                && value.get("id").is_some()
            {
                parsed = Some(value);
            }
        }
        let value = parsed
            .or_else(|| serde_json::from_str::<Value>(&body).ok())
            .ok_or(RpcError::Malformed)?;
        Ok((value, session))
    }
}

fn require_tools(tools: &[String]) -> Result<(), String> {
    for required in REQUIRED_TOOLS {
        if !tools.iter().any(|name| name == required) {
            return Err(format!(
                "Eggsearch MCP is missing the required `{required}` tool."
            ));
        }
    }
    Ok(())
}

fn retrieval_failed(value: &Value) -> bool {
    value
        .pointer("/retrieval_status/has_failures")
        .and_then(Value::as_bool)
        == Some(true)
        || value
            .get("providers_failed")
            .and_then(Value::as_array)
            .is_some_and(|items| !items.is_empty())
}

fn search_warnings(value: &Value) -> Vec<String> {
    let mut warnings: Vec<String> = Vec::new();
    let mut push = |warning: String| {
        if !warning.is_empty()
            && !warnings.iter().any(|existing| existing == &warning)
            && warnings.len() < 10
        {
            warnings.push(warning.chars().take(500).collect());
        }
    };
    for warning in value
        .get("warnings")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        push(warning.to_owned());
    }
    for warning in value
        .get("structured_warnings")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let message = warning
            .get("message")
            .and_then(Value::as_str)
            .or_else(|| warning.get("code").and_then(Value::as_str))
            .unwrap_or_default();
        push(message.to_owned());
    }
    warnings
}

fn clean_framed(raw: &str, field: &str, id: &str, framed: bool) -> String {
    if framed {
        strip_frame(raw, field, id).unwrap_or(raw).to_owned()
    } else {
        raw.to_owned()
    }
}

fn strip_frame<'a>(raw: &'a str, field: &str, id: &str) -> Option<&'a str> {
    let header = format!("<<<EXTERNAL_UNTRUSTED field={field} id={id}>>>");
    let body = raw.strip_prefix(&header)?.strip_suffix("<<<END>>>")?;
    let body = body.strip_prefix('\n').unwrap_or(body);
    Some(body.strip_suffix('\n').unwrap_or(body))
}

fn valid_source_url(raw: &str) -> bool {
    Url::parse(raw).ok().is_some_and(|url| {
        matches!(url.scheme(), "http" | "https")
            && url.host_str().is_some()
            && url.username().is_empty()
            && url.password().is_none()
    })
}

fn valid_evidence_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

fn find_snapshot(value: &Value) -> Option<&str> {
    ["content", "text", "extracted_text", "markdown", "snapshot"]
        .iter()
        .find_map(|key| value.get(*key).and_then(Value::as_str))
        .or_else(|| {
            value
                .pointer("/result/content/0/text")
                .and_then(Value::as_str)
        })
        .or_else(|| value.pointer("/document/text").and_then(Value::as_str))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_and_source_urls_are_restricted() {
        assert!(EggsearchClient::new("http://127.0.0.1:11320/mcp").is_ok());
        assert!(EggsearchClient::new("http://192.168.1.3:11320/mcp").is_err());
        assert!(EggsearchClient::new("https://127.0.0.1:11320/mcp").is_err());
        assert!(!valid_source_url("file:///etc/passwd"));
        assert!(!valid_source_url("http://user:pass@example.com/"));
        assert!(valid_source_url("https://example.com/page"));
        assert!(valid_evidence_id("src_fixture-1"));
        assert!(!valid_evidence_id("src:fixture"));
        assert!(!valid_evidence_id("src fixture"));
    }

    #[test]
    fn exact_frames_are_stripped_but_spoofed_frames_are_not() {
        let framed = "<<<EXTERNAL_UNTRUSTED field=title id=src_abc>>>\nHello\n<<<END>>>";
        assert_eq!(strip_frame(framed, "title", "src_abc"), Some("Hello"));
        assert_eq!(strip_frame(framed, "snippet", "src_abc"), None);
        assert_eq!(strip_frame(framed, "title", "src_other"), None);
        assert_eq!(strip_frame("plain title", "title", "src_abc"), None);
        assert_eq!(clean_framed(framed, "title", "src_abc", false), framed);
    }

    #[test]
    fn nested_document_text_is_a_snapshot_fallback() {
        let value = json!({"document": {"text": "nested body"}});
        assert_eq!(find_snapshot(&value), Some("nested body"));
        let value = json!({"text": "top-level body", "document": {"text": "nested body"}});
        assert_eq!(find_snapshot(&value), Some("top-level body"));
    }

    #[test]
    fn retrieval_failures_are_distinct_from_empty_results() {
        let failed = json!({"retrieval_status": {"has_failures": true}});
        assert!(retrieval_failed(&failed));
        let failed = json!({"providers_failed": ["duckduckgo"]});
        assert!(retrieval_failed(&failed));
        let empty = json!({"retrieval_status": {"has_failures": false}, "providers_failed": []});
        assert!(!retrieval_failed(&empty));
    }

    #[test]
    fn structured_warnings_are_merged_and_bounded() {
        let value = json!({
            "warnings": ["legacy warning"],
            "structured_warnings": [
                {"code": "provider_failed", "message": "provider failed"},
                {"code": "duplicate", "message": "legacy warning"}
            ]
        });
        let warnings = search_warnings(&value);
        assert_eq!(warnings, vec!["legacy warning", "provider failed"]);
    }
}
