//! Optional, loopback-only Eggsearch Streamable HTTP client.

use reqwest::{Client, Url, redirect::Policy};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::time::Duration;

const MAX_RPC_BYTES: usize = 2 * 1024 * 1024;
const MAX_SNAPSHOT_CHARS: usize = 12_000;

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
pub struct EggsearchClient {
    endpoint: Url,
    client: Client,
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
        Ok(Self { endpoint, client })
    }

    pub async fn search(
        &self,
        query: &str,
        max_results: usize,
    ) -> Result<(Vec<Evidence>, Vec<String>), String> {
        let value = self.call_tool("web_search", json!({"query":query,"max_results":max_results.min(10),"response_detail":"compact"})).await?;
        let cards = value
            .get("results")
            .and_then(Value::as_array)
            .ok_or("Eggsearch returned no result list.")?;
        let mut evidence = Vec::new();
        for card in cards.iter().take(10) {
            let id = card.get("id").and_then(Value::as_str).unwrap_or_default();
            let title = card
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let url = card.get("url").and_then(Value::as_str).unwrap_or_default();
            if !valid_evidence_id(id) || title.is_empty() || !valid_source_url(url) {
                continue;
            }
            evidence.push(Evidence {
                id: id.chars().take(128).collect(),
                title: title.chars().take(500).collect(),
                url: url.chars().take(2048).collect(),
                snippet: card
                    .get("snippet")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .chars()
                    .take(2000)
                    .collect(),
                trust: "external_untrusted".into(),
                fetched: false,
                content_snapshot: None,
                snapshot_sha256: None,
                fetched_at_ms: None,
            });
        }
        let warnings = value
            .get("warnings")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|s| s.chars().take(500).collect())
            .collect();
        Ok((evidence, warnings))
    }

    pub async fn fetch(&self, url: &str, focus: &str) -> Result<(String, String), String> {
        if !valid_source_url(url) {
            return Err("Selected evidence URL is invalid.".into());
        }
        let value = self.call_tool("web_fetch", json!({"url":url,"max_chars":MAX_SNAPSHOT_CHARS,"extract_mode":"markdown","include_links":false,"focus":focus.chars().take(300).collect::<String>(),"focus_max_chars":MAX_SNAPSHOT_CHARS,"response_detail":"compact"})).await?;
        let content =
            find_snapshot(&value).ok_or("Eggsearch returned no extracted source text.")?;
        let content: String = content.chars().take(MAX_SNAPSHOT_CHARS).collect();
        let hash = format!("{:x}", Sha256::digest(content.as_bytes()));
        Ok((content, hash))
    }

    async fn call_tool(&self, name: &str, arguments: Value) -> Result<Value, String> {
        let initialized = self.post_rpc(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"eggui","version":"0.1.0"}}}), None).await?;
        if initialized
            .0
            .pointer("/result/protocolVersion")
            .and_then(Value::as_str)
            != Some("2025-03-26")
            || initialized
                .0
                .pointer("/result/capabilities/tools")
                .is_none()
        {
            return Err("Eggsearch MCP does not support the required tools protocol.".into());
        }
        let session = initialized
            .1
            .ok_or("Eggsearch did not create an MCP session.")?;
        let _ = self
            .post_rpc(
                json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
                Some(&session),
            )
            .await;
        let (result, _) = self.post_rpc(json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":name,"arguments":arguments}}), Some(&session)).await?;
        if result.get("error").is_some()
            || result.pointer("/result/isError").and_then(Value::as_bool) == Some(true)
        {
            return Err("Eggsearch could not complete the requested operation.".into());
        }
        if let Some(structured) = result.pointer("/result/structuredContent") {
            return Ok(structured.clone());
        }
        let text = result
            .pointer("/result/content/0/text")
            .and_then(Value::as_str)
            .ok_or("Eggsearch returned an unsupported response.")?;
        serde_json::from_str(text)
            .map_err(|_| "Eggsearch returned malformed structured content.".into())
    }

    async fn post_rpc(
        &self,
        payload: Value,
        session: Option<&str>,
    ) -> Result<(Value, Option<String>), String> {
        let mut request = self
            .client
            .post(self.endpoint.clone())
            .header("Accept", "application/json, text/event-stream")
            .json(&payload);
        if let Some(session) = session {
            request = request
                .header("Mcp-Session-Id", session)
                .header("Mcp-Protocol-Version", "2025-03-26");
        }
        let response = request
            .send()
            .await
            .map_err(|_| "Eggsearch MCP is unavailable.")?;
        if !response.status().is_success() {
            return Err("Eggsearch MCP returned an error status.".into());
        }
        let session = response
            .headers()
            .get("Mcp-Session-Id")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let bytes = response
            .bytes()
            .await
            .map_err(|_| "Eggsearch MCP response could not be read.")?;
        if bytes.len() > MAX_RPC_BYTES {
            return Err("Eggsearch MCP response exceeded the size limit.".into());
        }
        let body = String::from_utf8(bytes.to_vec())
            .map_err(|_| "Eggsearch MCP response was not UTF-8.")?;
        let mut parsed = None;
        for line in body.lines().filter_map(|line| line.strip_prefix("data: ")) {
            if let Ok(value) = serde_json::from_str::<Value>(line)
                && value.get("id").is_some()
            {
                parsed = Some(value);
            }
        }
        let value = parsed
            .or_else(|| serde_json::from_str::<Value>(&body).ok())
            .ok_or("Eggsearch MCP returned no JSON-RPC response.")?;
        Ok((value, session))
    }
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_and_source_urls_are_restricted() {
        assert!(EggsearchClient::new("http://127.0.0.1:11320/mcp").is_ok());
        assert!(EggsearchClient::new("http://192.168.1.3:11320/mcp").is_err());
        assert!(!valid_source_url("file:///etc/passwd"));
        assert!(!valid_source_url("http://user:pass@example.com/"));
        assert!(valid_source_url("https://example.com/page"));
        assert!(valid_evidence_id("src_fixture-1"));
        assert!(!valid_evidence_id("src:fixture"));
        assert!(!valid_evidence_id("src fixture"));
    }
}
