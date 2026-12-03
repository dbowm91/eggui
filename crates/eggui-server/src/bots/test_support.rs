//! Shared fixtures for the bots test modules.
//!
//! A program's palette calls are brokered on the host, so a fake Eggsearch MCP
//! server on loopback is the whole boundary: no VM and no guest egress is
//! involved, and a test can assert the exact wire payload the adapter sent.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use axum::{Json, Router, extract::State, response::IntoResponse as _, routing::post};
use serde_json::Value;

/// The tool calls one fixture recorded, in order.
pub(crate) type CallLog = Arc<tokio::sync::Mutex<Vec<(String, Value)>>>;

/// A recording MCP server: `initialize`, `tools/list` and `tools/call`, with the
/// `structuredContent` envelope the Eggsearch client reads.
///
/// `responses` maps a tool name to the `result` it returns; `tools` is what the
/// server advertises, which is what the client resolves its capability set from.
pub(crate) async fn recording_mcp(
    tools: Vec<&'static str>,
    responses: Vec<(&'static str, Value)>,
) -> (String, CallLog) {
    #[derive(Clone)]
    struct Fixture {
        tools: Vec<&'static str>,
        responses: Vec<(&'static str, Value)>,
        calls: CallLog,
    }

    async fn handle(
        State(fixture): State<Fixture>,
        Json(rpc): Json<Value>,
    ) -> axum::response::Response {
        let method = rpc
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let id = rpc.get("id").cloned().unwrap_or(Value::Null);
        let body = match method {
            "initialize" => serde_json::json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": "2025-03-26",
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": "eggsearch-fixture", "version": "0.4.5"}
                }
            }),
            "tools/list" => serde_json::json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "tools": fixture
                        .tools
                        .iter()
                        .map(|name| serde_json::json!({"name": name}))
                        .collect::<Vec<_>>()
                }
            }),
            "tools/call" => {
                let name = rpc
                    .pointer("/params/name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                let arguments = rpc
                    .pointer("/params/arguments")
                    .cloned()
                    .unwrap_or_else(|| serde_json::json!({}));
                fixture.calls.lock().await.push((name.clone(), arguments));
                let result = fixture
                    .responses
                    .iter()
                    .find(|(tool, _)| *tool == name)
                    .map(|(_, value)| value.clone())
                    .unwrap_or_else(|| serde_json::json!({"isError": true}));
                serde_json::json!({"jsonrpc": "2.0", "id": id, "result": result})
            }
            _ => serde_json::json!({"jsonrpc": "2.0", "id": id, "result": {}}),
        };
        Json(body).into_response()
    }

    let calls: CallLog = Arc::new(tokio::sync::Mutex::new(Vec::new()));
    let app = Router::new()
        .route("/mcp", post(handle))
        .with_state(Fixture {
            tools,
            responses,
            calls: calls.clone(),
        });
    let endpoint = serve(app).await;
    (endpoint, calls)
}

/// A canonical `fetch` result carrying one document body.
pub(crate) fn fetch_document_body(body: &str) -> Value {
    serde_json::json!({"structuredContent": {"results": [{
        "ok": true,
        "label": "https://example.com/docs",
        "response": {
            "fetched": true,
            "final_url": "https://example.com/docs",
            "text": body,
            "trust_markers": {"text_framed": false}
        }
    }]}})
}

/// A fake Eggsearch that serves one body per URL, so a test can change a page
/// between program runs and watch the script react to it.
pub(crate) struct FetchSite {
    endpoint: String,
    site: Arc<Site>,
}

struct Site {
    pages: Mutex<HashMap<String, String>>,
    calls: tokio::sync::Mutex<Vec<(String, Value)>>,
}

impl FetchSite {
    pub(crate) fn endpoint(&self) -> &str {
        &self.endpoint
    }

    /// Replace the body `url` returns.
    pub(crate) fn serve(&self, url: &str, text: &str) {
        self.site
            .pages
            .lock()
            .unwrap()
            .insert(url.to_owned(), text.to_owned());
    }

    /// The URLs the fixture was asked for, in order.
    pub(crate) async fn urls(&self) -> Vec<String> {
        self.site
            .calls
            .lock()
            .await
            .iter()
            .filter_map(|(_, arguments)| arguments["items"]["url"].as_str().map(str::to_owned))
            .collect()
    }
}

async fn fetch_page(
    State(site): State<Arc<Site>>,
    Json(rpc): Json<Value>,
) -> axum::response::Response {
    let method = rpc
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let id = rpc.get("id").cloned().unwrap_or(Value::Null);
    let body = match method {
        "initialize" => serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "protocolVersion": "2025-03-26",
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "eggsearch-site", "version": "0.4.5"}
            }
        }),
        "tools/list" => serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {"tools": [{"name": "web_search"}, {"name": "fetch"}]}
        }),
        "tools/call" => {
            let name = rpc
                .pointer("/params/name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let arguments = rpc
                .pointer("/params/arguments")
                .cloned()
                .unwrap_or_else(|| serde_json::json!({}));
            site.calls.lock().await.push((name, arguments.clone()));
            let url = arguments["items"]["url"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
            let text = site.pages.lock().unwrap().get(&url).cloned();
            let result = match text {
                Some(text) => serde_json::json!({"structuredContent": {"results": [{
                    "ok": true,
                    "label": url,
                    "response": {
                        "fetched": true,
                        "final_url": url,
                        "text": text,
                        "trust_markers": {"text_framed": false}
                    }
                }]}}),
                None => serde_json::json!({"structuredContent": {"results": [{
                    "ok": false,
                    "label": url,
                    "error": "the fixture serves no such page"
                }]}}),
            };
            serde_json::json!({"jsonrpc": "2.0", "id": id, "result": result})
        }
        _ => serde_json::json!({"jsonrpc": "2.0", "id": id, "result": {}}),
    };
    Json(body).into_response()
}

/// Serve `pages` (URL to body) from a loopback MCP endpoint.
pub(crate) async fn fetch_site(pages: &[(&str, &str)]) -> FetchSite {
    let site = Arc::new(Site {
        pages: Mutex::new(
            pages
                .iter()
                .map(|(url, text)| ((*url).to_owned(), (*text).to_owned()))
                .collect(),
        ),
        calls: tokio::sync::Mutex::new(Vec::new()),
    });
    let app = Router::new()
        .route("/mcp", post(fetch_page))
        .with_state(site.clone());
    let endpoint = serve(app).await;
    FetchSite { endpoint, site }
}
async fn serve(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://{address}/mcp")
}
