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
const MAX_DEEP_FETCH_CHARS: usize = 4_000;
const MAX_DEEP_FETCH_ITEMS: usize = 20;
const SUPPORTED_PROTOCOLS: &[&str] = &["2025-03-26", "2025-06-18"];
const REQUIRED_TOOLS: &[&str] = &["web_search", "web_fetch"];
const ALLOWED_DESIRED_SOURCE_TYPES: &[&str] = &[
    "official_docs",
    "reference_implementations",
    "benchmarks",
    "academic_or_formal_sources",
    "design_discussions",
    "counterpoints",
    "security_considerations",
    "issue_threads",
    "release_notes",
    "recent_news",
    "community_discussion",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Evidence {
    pub id: String,
    pub title: String,
    pub url: String,
    pub snippet: String,
    pub excerpts: Vec<String>,
    pub trust: String,
    pub fetched: bool,
    pub content_snapshot: Option<String>,
    pub snapshot_sha256: Option<String>,
    pub fetched_at_ms: Option<i64>,
    pub metadata: EvidenceMetadata,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct EvidenceMetadata {
    pub domain: String,
    pub evidence_role: String,
    pub source_kind: String,
    pub authority: String,
    pub confidence: String,
    pub evidence_strength: String,
    pub freshness: String,
    pub relevance: String,
    pub providers: Vec<String>,
    pub quality_reasons: Vec<String>,
    pub uncertainty_reasons: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GroupQualitySummary {
    pub source_count: u32,
    pub exact_evidence_count: u32,
    pub high_confidence_count: u32,
    pub low_confidence_count: u32,
    pub primary_source_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResearchGapAction {
    pub tool: String,
    pub query: String,
    pub priority: u8,
    pub rationale: String,
    pub reason_code: String,
    pub source_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResearchGroup {
    pub kind: String,
    pub label: String,
    pub quality_summary: GroupQualitySummary,
    pub sources: Vec<Evidence>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResearchClaim {
    pub text: String,
    pub confidence: String,
    pub supporting_source_ids: Vec<String>,
    pub conflicting_source_ids: Vec<String>,
    pub missing_evidence: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResearchReport {
    pub groups: Vec<ResearchGroup>,
    pub claims: Vec<ResearchClaim>,
    pub gaps: Vec<String>,
    pub gap_actions: Vec<ResearchGapAction>,
    pub conflicts: usize,
    pub warnings: Vec<String>,
    pub suggested_urls: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchedDocument {
    pub url: String,
    pub text: String,
    pub sha256: String,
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

    /// Creates an independent MCP session for one bounded concurrent worker.
    /// The endpoint policy is revalidated; the original session is not shared.
    pub fn new_session(&self) -> Result<Self, String> {
        Self::new(self.endpoint.as_str())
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
        excerpt_count: usize,
    ) -> Result<(Vec<Evidence>, Vec<String>), String> {
        let value = self
            .call_tool(
                "web_search",
                json!({"query":query,"max_results":max_results.min(10),"excerpt_count":excerpt_count.min(3),"response_detail":"compact"}),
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
        let evidence: Vec<Evidence> = cards
            .iter()
            .take(10)
            .filter_map(parse_source_card)
            .collect();
        if evidence.is_empty() && failed {
            return Err("Eggsearch search failed.".into());
        }
        Ok((evidence, warnings))
    }

    pub async fn research(&self, query: &str) -> Result<ResearchReport, String> {
        let value = self
            .call_tool(
                "research_search",
                json!({
                    "query": query,
                    "depth": "deep",
                    "max_results": 24,
                    "max_groups": 8,
                    "max_per_group": 4,
                    "include": ["counterpoints", "primary_sources", "recent_discussion", "security_considerations"],
                    "response_detail": "compact"
                }),
            )
            .await?;
        parse_research_report(&value)
    }

    pub async fn research_perspective(
        &self,
        query: &str,
        desired_source_types: &[&str],
    ) -> Result<ResearchReport, String> {
        let desired_source_types: Vec<&str> = desired_source_types
            .iter()
            .copied()
            .filter(|kind| ALLOWED_DESIRED_SOURCE_TYPES.contains(kind))
            .take(8)
            .collect();
        let value = self
            .call_tool(
                "research_search",
                json!({
                    "query": query,
                    "depth": "deep",
                    "max_results": 20,
                    "max_groups": 5,
                    "max_per_group": 4,
                    "include": ["counterpoints", "primary_sources", "recent_discussion", "security_considerations"],
                    "desired_source_types": desired_source_types,
                    "response_detail": "compact"
                }),
            )
            .await?;
        parse_research_report(&value)
    }

    pub async fn research_gap(
        &self,
        query: &str,
        desired_source_types: &[&str],
    ) -> Result<ResearchReport, String> {
        self.research_perspective(query, desired_source_types).await
    }

    pub async fn batch_fetch(
        &self,
        urls: &[String],
        focus: &str,
    ) -> Result<Vec<FetchedDocument>, String> {
        let items: Vec<Value> = urls
            .iter()
            .filter(|url| valid_source_url(url))
            .take(MAX_DEEP_FETCH_ITEMS)
            .map(|url| {
                json!({
                    "type": "web",
                    "url": url,
                    "extract_mode": "markdown",
                    "max_chars": MAX_DEEP_FETCH_CHARS,
                    "focus": focus.chars().take(500).collect::<String>(),
                    "focus_max_chunks": 4,
                    "focus_max_chars": MAX_DEEP_FETCH_CHARS
                })
            })
            .collect();
        if items.is_empty() {
            return Ok(Vec::new());
        }
        let item_count = items.len();
        let value = self
            .call_tool(
                "batch_fetch",
                json!({
                    "items": items,
                    "max_items": item_count,
                    "max_chars_per_item": MAX_DEEP_FETCH_CHARS,
                    "max_total_chars": MAX_DEEP_FETCH_CHARS * item_count,
                    "continue_on_error": true,
                    "response_detail": "compact"
                }),
            )
            .await?;
        Ok(parse_batch_fetch(&value))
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

fn parse_source_card(card: &Value) -> Option<Evidence> {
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
    let excerpts = card
        .get("excerpts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|excerpt| excerpt.get("text").and_then(Value::as_str))
        .map(|text| clean_framed(text, "text", framed_id, framed))
        .filter(|text| !text.trim().is_empty())
        .take(3)
        .map(|text| text.chars().take(500).collect())
        .collect();
    let url = card.get("url").and_then(Value::as_str).unwrap_or_default();
    if !valid_evidence_id(stable_id) || title.trim().is_empty() || !valid_source_url(url) {
        return None;
    }
    Some(Evidence {
        id: stable_id.chars().take(128).collect(),
        title: title.chars().take(500).collect(),
        url: url.chars().take(2048).collect(),
        snippet: snippet.chars().take(2000).collect(),
        excerpts,
        trust: "external_untrusted".into(),
        fetched: false,
        content_snapshot: None,
        snapshot_sha256: None,
        fetched_at_ms: None,
        metadata: parse_source_metadata(card),
    })
}

fn parse_source_metadata(card: &Value) -> EvidenceMetadata {
    let metadata = card.get("metadata");
    let quality = card.get("quality");
    let fallback_domain = Url::parse(card.get("url").and_then(Value::as_str).unwrap_or_default())
        .ok()
        .and_then(|url| url.host_str().map(str::to_ascii_lowercase))
        .unwrap_or_default();
    let bounded = |value: Option<&Value>, limit: usize| {
        value
            .and_then(Value::as_str)
            .unwrap_or_default()
            .chars()
            .take(limit)
            .collect::<String>()
    };
    let domain = bounded(metadata.and_then(|value| value.get("domain")), 255).to_ascii_lowercase();
    EvidenceMetadata {
        domain: if domain.is_empty() {
            fallback_domain
        } else {
            domain
        },
        evidence_role: bounded(metadata.and_then(|value| value.get("evidence_role")), 80),
        source_kind: bounded(metadata.and_then(|value| value.get("source_kind")), 80),
        authority: bounded(quality.and_then(|value| value.get("authority")), 40),
        confidence: bounded(quality.and_then(|value| value.get("confidence")), 40),
        evidence_strength: bounded(quality.and_then(|value| value.get("evidence_strength")), 60),
        freshness: bounded(quality.and_then(|value| value.get("freshness")), 40),
        relevance: bounded(quality.and_then(|value| value.get("relevance")), 40),
        providers: string_list(card.get("providers"), 8),
        quality_reasons: string_list(quality.and_then(|value| value.get("quality_reasons")), 8),
        uncertainty_reasons: string_list(
            quality.and_then(|value| value.get("uncertainty_reasons")),
            8,
        ),
    }
}

fn parse_research_report(value: &Value) -> Result<ResearchReport, String> {
    let failed = retrieval_failed(value);
    let warnings = search_warnings(value);
    let groups: Vec<ResearchGroup> = value
        .get("groups")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|group| {
            let kind = group
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or("unknown")
                .chars()
                .take(64)
                .collect::<String>();
            let label = group
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or(&kind)
                .chars()
                .take(120)
                .collect::<String>();
            let sources: Vec<Evidence> = group
                .get("results")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(parse_source_card)
                .take(20)
                .collect();
            (!sources.is_empty()).then_some(ResearchGroup {
                kind,
                label,
                quality_summary: parse_group_quality(group, sources.len()),
                sources,
            })
        })
        .take(8)
        .collect();
    if groups.is_empty() && failed {
        return Err("Eggsearch research failed.".into());
    }
    let claims: Vec<ResearchClaim> = value
        .get("claims")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|claim| {
            let text = claim
                .get("text")
                .and_then(Value::as_str)?
                .chars()
                .take(500)
                .collect::<String>();
            (!text.trim().is_empty()).then_some(ResearchClaim {
                text,
                confidence: claim
                    .get("confidence")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown")
                    .chars()
                    .take(32)
                    .collect(),
                supporting_source_ids: string_list(claim.get("supporting_source_ids"), 24),
                conflicting_source_ids: string_list(claim.get("conflicting_source_ids"), 24),
                missing_evidence: string_list(claim.get("missing_evidence"), 12),
            })
        })
        .take(12)
        .collect();
    let gaps: Vec<String> = value
        .get("evidence_gaps")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|gap| {
            gap.get("message")
                .and_then(Value::as_str)
                .map(|message| message.chars().take(300).collect())
        })
        .take(8)
        .collect();
    let gap_actions: Vec<ResearchGapAction> = value
        .get("evidence_gaps")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .flat_map(|gap| {
            gap.get("recommended_actions")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
        })
        .filter_map(|action| {
            let query = action
                .pointer("/input_template/query")
                .and_then(Value::as_str)?
                .chars()
                .take(300)
                .collect::<String>();
            if query.trim().is_empty() {
                return None;
            }
            Some(ResearchGapAction {
                tool: action
                    .get("tool")
                    .and_then(Value::as_str)
                    .unwrap_or("web_search")
                    .chars()
                    .take(40)
                    .collect(),
                query,
                priority: action
                    .get("priority")
                    .and_then(Value::as_u64)
                    .unwrap_or(0)
                    .min(9) as u8,
                rationale: action
                    .get("rationale")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .chars()
                    .take(300)
                    .collect(),
                reason_code: action
                    .get("reason_code")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .chars()
                    .take(80)
                    .collect(),
                source_ids: string_list(action.get("source_ids"), 12),
            })
        })
        .take(8)
        .collect();
    let conflict_count = value
        .pointer("/conflict_indicator/conflict_count")
        .and_then(Value::as_u64)
        .unwrap_or_else(|| {
            value
                .get("conflicts")
                .and_then(Value::as_array)
                .map_or(0, |items| items.len() as u64)
        }) as usize;
    let has_conflicts = value
        .pointer("/conflict_indicator/has_conflicts")
        .and_then(Value::as_bool)
        == Some(true);
    let mut suggested_urls = Vec::new();
    for fetch in value
        .get("suggested_fetches")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let url = fetch
            .get("url")
            .and_then(Value::as_str)
            .or_else(|| fetch.pointer("/batch_item/url").and_then(Value::as_str))
            .unwrap_or_default();
        if valid_source_url(url) && !suggested_urls.iter().any(|existing| existing == url) {
            suggested_urls.push(url.chars().take(2048).collect::<String>());
        }
        if suggested_urls.len() >= 12 {
            break;
        }
    }
    Ok(ResearchReport {
        groups,
        claims,
        gaps,
        gap_actions,
        conflicts: conflict_count.max(usize::from(has_conflicts)),
        warnings,
        suggested_urls,
    })
}

fn parse_group_quality(group: &Value, source_count: usize) -> GroupQualitySummary {
    let summary = group.get("quality_summary");
    let count = |name: &str| {
        summary
            .and_then(|value| value.get(name))
            .and_then(Value::as_u64)
            .unwrap_or_default()
            .min(1000) as u32
    };
    GroupQualitySummary {
        source_count: source_count.min(1000) as u32,
        exact_evidence_count: count("exact_evidence_count"),
        high_confidence_count: count("high_confidence_count"),
        low_confidence_count: count("low_confidence_count"),
        primary_source_count: count("primary_source_count"),
    }
}

fn parse_batch_fetch(value: &Value) -> Vec<FetchedDocument> {
    let mut documents = Vec::new();
    for item in value
        .get("results")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if item.get("ok").and_then(Value::as_bool) == Some(false) {
            continue;
        }
        let Some(response) = item.get("response") else {
            continue;
        };
        if response.get("fetched").and_then(Value::as_bool) == Some(false) {
            continue;
        }
        let url = item
            .get("label")
            .and_then(Value::as_str)
            .or_else(|| response.get("url").and_then(Value::as_str))
            .or_else(|| response.get("final_url").and_then(Value::as_str))
            .unwrap_or_default();
        if !valid_source_url(url) {
            continue;
        }
        let raw = focused_text(response).or_else(|| find_snapshot(response).map(str::to_owned));
        let Some(raw) = raw else {
            continue;
        };
        let framed = response
            .pointer("/trust_markers/text_framed")
            .and_then(Value::as_bool)
            == Some(true);
        let content = clean_framed(&raw, "text", url, framed)
            .chars()
            .take(MAX_DEEP_FETCH_CHARS)
            .collect::<String>();
        if content.trim().is_empty() {
            continue;
        }
        let sha256 = format!("{:x}", Sha256::digest(content.as_bytes()));
        documents.push(FetchedDocument {
            url: url.chars().take(2048).collect(),
            text: content,
            sha256,
        });
    }
    documents
}

fn focused_text(value: &Value) -> Option<String> {
    let chunks = value.pointer("/focus/chunks")?.as_array()?;
    let text = chunks
        .iter()
        .filter_map(|chunk| chunk.get("text").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("\n\n");
    (!text.trim().is_empty()).then_some(text)
}

fn string_list(value: Option<&Value>, limit: usize) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .take(limit)
        .map(|item| item.chars().take(256).collect())
        .collect()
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

    #[test]
    fn research_reports_keep_groups_claims_gaps_and_fetch_targets() {
        let value = json!({
            "groups": [{
                "kind": "official_docs",
                "label": "Official Documentation",
                "quality_summary": {
                    "exact_evidence_count": 1,
                    "high_confidence_count": 1,
                    "low_confidence_count": 0,
                    "primary_source_count": 2
                },
                "results": [{
                    "id": "src_one",
                    "stable_id": "src_one",
                    "title": "Primary source",
                    "url": "https://example.com/docs",
                    "snippet": "Bounded snippet",
                    "excerpts": [{"text": "Alternate passage"}],
                    "metadata": {
                        "domain": "example.com",
                        "evidence_role": "official_documentation",
                        "source_kind": "documentation"
                    },
                    "quality": {
                        "authority": "high",
                        "confidence": "medium",
                        "evidence_strength": "exact_text",
                        "freshness": "recent",
                        "relevance": "strong",
                        "quality_reasons": ["exact_path_match"],
                        "uncertainty_reasons": ["no_timestamp"]
                    },
                    "providers": ["fixture"],
                    "trust_markers": {"text_framed": false}
                }]
            }],
            "claims": [{
                "text": "Claim supported by two sources",
                "confidence": "medium",
                "supporting_source_ids": ["src_one", "src_two"],
                "conflicting_source_ids": [],
                "missing_evidence": ["benchmark data"]
            }],
            "evidence_gaps": [{
                "message": "No benchmark source",
                "recommended_actions": [{
                    "tool": "web_search",
                    "input_template": {"query": "official documentation"},
                    "priority": 3,
                    "rationale": "Find a primary source",
                    "reason_code": "fetch_primary_source",
                    "source_ids": ["src_one"]
                }]
            }],
            "conflict_indicator": {"conflict_count": 1, "has_conflicts": true},
            "suggested_fetches": [
                {"url": "https://example.com/docs"},
                {"batch_item": {"url": "https://example.com/benchmark"}}
            ],
            "structured_warnings": [{"code": "notice", "message": "fixture warning"}]
        });
        let report = parse_research_report(&value).unwrap();
        assert_eq!(report.groups.len(), 1);
        assert_eq!(report.groups[0].sources[0].id, "src_one");
        assert_eq!(
            report.groups[0].sources[0].excerpts,
            vec!["Alternate passage"]
        );
        assert_eq!(
            report.groups[0].sources[0].metadata.evidence_role,
            "official_documentation"
        );
        assert_eq!(report.groups[0].sources[0].metadata.domain, "example.com");
        assert_eq!(report.groups[0].sources[0].metadata.authority, "high");
        assert_eq!(report.groups[0].quality_summary.source_count, 1);
        assert_eq!(report.groups[0].quality_summary.primary_source_count, 2);
        assert_eq!(report.claims[0].supporting_source_ids.len(), 2);
        assert_eq!(report.gaps, vec!["No benchmark source"]);
        assert_eq!(report.gap_actions.len(), 1);
        assert_eq!(report.gap_actions[0].query, "official documentation");
        assert_eq!(report.gap_actions[0].priority, 3);
        assert_eq!(report.conflicts, 1);
        assert_eq!(
            report.suggested_urls,
            vec!["https://example.com/docs", "https://example.com/benchmark"]
        );
        assert_eq!(report.warnings, vec!["fixture warning"]);
    }

    #[test]
    fn research_failure_without_evidence_is_not_empty_success() {
        let value = json!({
            "groups": [],
            "retrieval_status": {"has_failures": true}
        });
        assert!(parse_research_report(&value).is_err());
    }

    #[test]
    fn batch_fetch_prefers_focused_chunks_and_drops_failures() {
        let value = json!({
            "results": [{
                "ok": true,
                "label": "https://example.com/docs",
                "response": {
                    "fetched": true,
                    "final_url": "https://example.com/docs",
                    "text": "full text",
                    "focus": {"chunks": [
                        {"text": "focused one"},
                        {"text": "focused two"}
                    ]},
                    "trust_markers": {"text_framed": false}
                }
            }, {
                "ok": false,
                "label": "https://example.com/failed"
            }]
        });
        let documents = parse_batch_fetch(&value);
        assert_eq!(documents.len(), 1);
        assert_eq!(documents[0].url, "https://example.com/docs");
        assert_eq!(documents[0].text, "focused one\n\nfocused two");
        assert_eq!(documents[0].sha256.len(), 64);
    }
}
