//! Coding 008 unit and fixture tests.
//!
//! The descriptor, framing, routing, config, brief, result and redaction tests
//! are pure. The transport tests drive [`HostSession`] over
//! [`tokio::io::duplex`] with a scripted fake host, so the reading, dispatch,
//! cancellation and crash paths run without a VM, a child process or CodeGG.

use std::{
    sync::{Arc, Mutex as StdMutex},
    time::Duration,
};

use eggui_integrations::catalog::ProviderConnection;
use serde_json::json;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream, WriteHalf},
    sync::{mpsc, watch},
};

use super::*;
#[allow(unused_imports)]
use crate::coding::{
    StagedInput, coding_watchdog_at, stage_inputs,
    workspace::{changed_paths, read_artifact_manifest},
};

const SECRET: &str = "sk-test-secret-value-1234567890";
/// More pre-ACK notifications than the bounded queue can hold, so the stdout
/// reader would block on `send` unless the turn pump drains the queue while
/// waiting for the `turn/submit` acknowledgement.
const PRE_ACK_FLOOD_EVENTS: usize = EVENT_CHANNEL_CAPACITY + 36;

// ---------------------------------------------------------------------------
// A scripted host over an in-memory duplex
// ---------------------------------------------------------------------------

type TestSession = Arc<HostSession<WriteHalf<DuplexStream>>>;

struct FakeHost {
    session: TestSession,
    frames: Arc<StdMutex<Vec<Value>>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for FakeHost {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn capabilities() -> Value {
    json!(["descriptor", "streaming", "cancellation", "usage"])
}

fn fake_host(scenario: &'static str) -> FakeHost {
    let (client, server) = tokio::io::duplex(64 * 1024);
    let (read_half, write_half) = tokio::io::split(client);
    let session = HostSession::new(read_half, write_half, vec![SECRET.to_owned()]);
    let frames = Arc::new(StdMutex::new(Vec::new()));
    let recorded = Arc::clone(&frames);
    let task = tokio::spawn(async move {
        let (read_half, mut write_half) = tokio::io::split(server);
        let mut lines = BufReader::new(read_half).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let Ok(request) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            recorded.lock().unwrap().push(request.clone());
            if !respond(scenario, &request, &mut write_half).await {
                break;
            }
        }
    });
    FakeHost {
        session,
        frames,
        task,
    }
}

async fn write_frame(out: &mut WriteHalf<DuplexStream>, value: Value) -> bool {
    let mut line = value.to_string();
    line.push('\n');
    out.write_all(line.as_bytes()).await.is_ok() && out.flush().await.is_ok()
}

async fn write_raw(out: &mut WriteHalf<DuplexStream>, bytes: &[u8]) -> bool {
    out.write_all(bytes).await.is_ok() && out.flush().await.is_ok()
}

fn turn_id_of(request: &Value) -> String {
    request
        .get("params")
        .and_then(|params| params.get("turnId"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn notification(method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "method": method, "params": params })
}

async fn respond(scenario: &str, request: &Value, out: &mut WriteHalf<DuplexStream>) -> bool {
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    let method = request
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or_default();
    match method {
        "initialize" => {
            if scenario == "silent" {
                return true;
            }
            let result = match scenario {
                "mismatch" => json!({ "apiVersion": 2, "capabilities": capabilities() }),
                "nocap" => json!({ "apiVersion": 1, "capabilities": [] }),
                _ => json!({
                    "apiVersion": 1,
                    "codeggVersion": "0.1.0",
                    "capabilities": capabilities(),
                }),
            };
            write_frame(out, json!({ "jsonrpc": "2.0", "id": id, "result": result })).await
        }
        "session/open" => {
            write_frame(
                out,
                json!({ "jsonrpc": "2.0", "id": id, "result": {
                    "sessionId": "sess-1",
                    "model": "fixture-model",
                    "agent": "build",
                    "workspace": "/workspace",
                }}),
            )
            .await
        }
        "turn/submit" => {
            let turn_id = turn_id_of(request);
            if scenario == "busy" {
                return write_frame(
                    out,
                    json!({ "jsonrpc": "2.0", "id": id, "error": {
                        "code": -32001,
                        "message": "a turn is already active",
                        "data": { "class": "busy", "retryable": true },
                    }}),
                )
                .await;
            }
            if scenario == "silent" {
                return true;
            }
            if scenario == "pre-ack-flood" {
                for index in 0..PRE_ACK_FLOOD_EVENTS {
                    let sent = write_frame(
                        out,
                        notification(
                            "turn/text",
                            json!({
                                "sessionId": "sess-1",
                                "turnId": turn_id,
                                "delta": format!("event-{index:03}|"),
                            }),
                        ),
                    )
                    .await;
                    if !sent {
                        return false;
                    }
                }
                // Let the host drain the bounded queue into its pre-ACK buffer
                // before the acknowledgement reaches the pipe.
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            let acknowledged = write_frame(
                out,
                json!({ "jsonrpc": "2.0", "id": id, "result": { "turnId": turn_id } }),
            )
            .await;
            if !acknowledged {
                return false;
            }
            match scenario {
                "crash" => false,
                "cancel" => true,
                "junk" => {
                    write_raw(out, b"not json at all\n").await;
                    true
                }
                "oversize" => {
                    let line = vec![b'x'; MAX_FRAME_BYTES + 8];
                    let _ =
                        tokio::time::timeout(Duration::from_secs(2), write_raw(out, &line)).await;
                    false
                }
                "error-auth" => {
                    write_frame(
                        out,
                        notification(
                            "turn/error",
                            json!({
                                "sessionId": "sess-1",
                                "turnId": turn_id,
                                "class": "auth",
                                "message": "upstream rejected the credential",
                                "retryable": false,
                                "providerStatus": 401,
                                "usage": { "reported": false },
                            }),
                        ),
                    )
                    .await
                }
                "error-upstream" => {
                    write_frame(
                        out,
                        notification(
                            "turn/error",
                            json!({
                                "sessionId": "sess-1",
                                "turnId": turn_id,
                                "class": "upstream",
                                "message": "provider said no",
                                "retryable": false,
                            }),
                        ),
                    )
                    .await
                }
                "usage-absent" => {
                    write_frame(
                        out,
                        notification(
                            "turn/text",
                            json!({
                                "sessionId": "sess-1",
                                "turnId": turn_id,
                                "delta": "Done.",
                            }),
                        ),
                    )
                    .await;
                    write_frame(
                        out,
                        notification(
                            "turn/done",
                            json!({
                                "sessionId": "sess-1",
                                "turnId": turn_id,
                                "stopReason": "end_turn",
                                "usage": { "reported": false },
                            }),
                        ),
                    )
                    .await
                }
                "fragmented" => {
                    let mut frame = notification(
                        "turn/text",
                        json!({
                            "sessionId": "sess-1",
                            "turnId": turn_id,
                            "delta": "Built in two reads.",
                        }),
                    )
                    .to_string();
                    frame.push('\n');
                    let (first, second) = frame.split_at(frame.len() / 2);
                    write_raw(out, first.as_bytes()).await;
                    tokio::time::sleep(Duration::from_millis(20)).await;
                    write_raw(out, second.as_bytes()).await;
                    write_frame(
                        out,
                        notification(
                            "turn/done",
                            json!({
                                "sessionId": "sess-1",
                                "turnId": turn_id,
                                "stopReason": "end_turn",
                                "usage": { "reported": false },
                            }),
                        ),
                    )
                    .await
                }
                "unknown" => {
                    write_frame(
                        out,
                        notification(
                            "turn/text",
                            json!({
                                "sessionId": "sess-1",
                                "turnId": turn_id,
                                "delta": "Known text.",
                            }),
                        ),
                    )
                    .await;
                    write_frame(
                        out,
                        notification(
                            "turn/reasoning",
                            json!({
                                "sessionId": "sess-1",
                                "turnId": turn_id,
                                "delta": "hidden",
                            }),
                        ),
                    )
                    .await;
                    write_frame(
                        out,
                        notification(
                            "turn/done",
                            json!({
                                "sessionId": "sess-1",
                                "turnId": turn_id,
                                "stopReason": "end_turn",
                                "usage": { "reported": false },
                            }),
                        ),
                    )
                    .await
                }
                "pre-ack-flood" => {
                    write_frame(
                        out,
                        notification(
                            "turn/done",
                            json!({
                                "sessionId": "sess-1",
                                "turnId": turn_id,
                                "stopReason": "end_turn",
                                "usage": {
                                    "reported": true,
                                    "inputTokens": 812,
                                    "outputTokens": 96,
                                },
                            }),
                        ),
                    )
                    .await
                }
                _ => {
                    // The ordered success script.
                    let mut ok = true;
                    ok &= write_frame(
                        out,
                        notification(
                            "turn/text",
                            json!({
                                "sessionId": "sess-1",
                                "turnId": turn_id,
                                "delta": "Building ",
                            }),
                        ),
                    )
                    .await;
                    ok &= write_frame(
                        out,
                        notification(
                            "turn/tool",
                            json!({
                                "sessionId": "sess-1",
                                "turnId": turn_id,
                                "phase": "started",
                                "toolId": "call_1",
                                "toolName": "write",
                                "arguments": "{}",
                            }),
                        ),
                    )
                    .await;
                    ok &= write_frame(
                        out,
                        notification(
                            "turn/text",
                            json!({
                                "sessionId": "sess-1",
                                "turnId": turn_id,
                                "delta": "index.html.",
                            }),
                        ),
                    )
                    .await;
                    ok &= write_frame(
                        out,
                        notification(
                            "turn/tool",
                            json!({
                                "sessionId": "sess-1",
                                "turnId": turn_id,
                                "phase": "finished",
                                "toolId": "call_1",
                                "toolName": "write",
                                "success": true,
                                "output": "wrote 3 bytes",
                                "truncated": false,
                            }),
                        ),
                    )
                    .await;
                    ok &= write_frame(
                        out,
                        notification(
                            "turn/usage",
                            json!({
                                "sessionId": "sess-1",
                                "turnId": turn_id,
                                "reported": true,
                                "inputTokens": 812,
                                "outputTokens": 96,
                                "cachedTokens": 640,
                            }),
                        ),
                    )
                    .await;
                    ok &= write_frame(
                        out,
                        notification("turn/done", json!({
                            "sessionId": "sess-1",
                            "turnId": turn_id,
                            "stopReason": "end_turn",
                            "usage": { "reported": true, "inputTokens": 812, "outputTokens": 96 },
                        })),
                    )
                    .await;
                    ok
                }
            }
        }
        "turn/cancel" => {
            let turn_id = turn_id_of(request);
            write_frame(
                out,
                json!({ "jsonrpc": "2.0", "id": id, "result": { "cancelled": true } }),
            )
            .await;
            write_frame(
                out,
                notification(
                    "turn/done",
                    json!({
                        "sessionId": "sess-1",
                        "turnId": turn_id,
                        "stopReason": "cancelled",
                        "usage": { "reported": false },
                    }),
                ),
            )
            .await
        }
        "session/close" => {
            write_frame(
                out,
                json!({ "jsonrpc": "2.0", "id": id, "result": { "closed": true } }),
            )
            .await
        }
        _ => true,
    }
}

fn descriptor() -> ProviderDescriptor {
    ProviderDescriptor::new(
        "https://api.example.test/v1/",
        "fixture-model",
        vec![(
            OPENCODE_SESSION_HEADER.to_owned(),
            "0d0f4d2f-session".to_owned(),
        )],
        None,
        &Secret::new(SECRET),
    )
    .unwrap()
}

fn spec() -> SessionSpec {
    SessionSpec {
        model: "fixture-model".to_owned(),
        agent: "build".to_owned(),
        session_id: None,
    }
}

async fn opened(host: &FakeHost) -> OpenedSession {
    host.session.initialize().await.unwrap();
    host.session.open(&spec(), &descriptor()).await.unwrap()
}

fn cancel_channel() -> (watch::Sender<bool>, watch::Receiver<bool>) {
    watch::channel(false)
}

// ---------------------------------------------------------------------------
// Framing and routing
// ---------------------------------------------------------------------------

#[test]
fn frames_split_across_reads_and_pack_several_per_read() {
    let mut buffer = FrameBuffer::default();
    assert_eq!(
        buffer.feed(br#"{"jsonrpc":"2.0","method":"a"}"#),
        vec![],
        "an incomplete line waits"
    );
    // The newline and the next two frames arrive in one read.
    let events = buffer.feed(b"\n{\"id\":1}\n\n{\"id\":2}\r\n");
    assert_eq!(
        events,
        vec![
            FrameEvent::Frame(r#"{"jsonrpc":"2.0","method":"a"}"#.into()),
            FrameEvent::Frame(r#"{"id":1}"#.into()),
            FrameEvent::Frame(r#"{"id":2}"#.into()),
        ]
    );
}

#[test]
fn an_oversized_line_is_reported_once_and_recovered() {
    let mut buffer = FrameBuffer::default();
    let mut events = buffer.feed(&vec![b'x'; MAX_FRAME_BYTES + 8]);
    assert_eq!(events, vec![FrameEvent::Oversized]);
    // The rest of that line is discarded without a second event.
    events = buffer.feed(&vec![b'y'; MAX_FRAME_BYTES + 8]);
    assert_eq!(events, vec![]);
    events = buffer.feed(b"\n{\"id\":7}\n");
    assert_eq!(events, vec![FrameEvent::Frame(r#"{"id":7}"#.into())]);

    // A line that crosses the bound and carries its newline in the same read is
    // still refused: the completed line is checked as well.
    let mut huge = vec![b'x'; MAX_FRAME_BYTES + 1];
    huge.push(b'\n');
    assert_eq!(buffer.feed(&huge), vec![FrameEvent::Oversized]);
    assert_eq!(
        buffer.feed(b"{\"id\":8}\n"),
        vec![FrameEvent::Frame(r#"{"id":8}"#.into())]
    );
}

#[test]
fn invalid_utf8_is_reported() {
    let mut buffer = FrameBuffer::default();
    assert_eq!(buffer.feed(b"\xff\xfe\n"), vec![FrameEvent::Invalid]);
}

#[test]
fn parse_recognizes_responses_notifications_and_rejects_requests() {
    assert_eq!(
        parse_incoming(r#"{"jsonrpc":"2.0","id":3,"result":{"ok":true}}"#),
        Some(Incoming::Response {
            id: 3,
            result: Ok(json!({"ok": true}))
        })
    );
    assert_eq!(
        parse_incoming(
            r#"{"jsonrpc":"2.0","id":4,"error":{"code":-32001,"message":"busy","data":{"class":"busy","retryable":true}}}"#
        ),
        Some(Incoming::Response {
            id: 4,
            result: Err(RpcError {
                code: -32001,
                message: "busy".into(),
                class: Some("busy".into()),
                retryable: Some(true),
            })
        })
    );
    assert_eq!(
        parse_incoming(r#"{"jsonrpc":"2.0","method":"turn/text","params":{"a":1}}"#),
        Some(Incoming::Notification {
            method: "turn/text".into(),
            params: json!({"a": 1})
        })
    );
    // A request from CodeGG is not part of the host protocol.
    assert_eq!(
        parse_incoming(r#"{"jsonrpc":"2.0","id":9,"method":"session/ask"}"#),
        Some(Incoming::Request {
            method: "session/ask".into()
        })
    );
    assert_eq!(parse_incoming("not json"), None);
    assert_eq!(parse_incoming(r#"{"id":"string"}"#), None);
    assert_eq!(parse_incoming(r#"[]"#), None);
}

#[test]
fn a_duplicate_id_never_resolves_a_second_request() {
    let mut router = RequestRouter::default();
    let (first, mut receiver) = router.register();
    let (second, _second_receiver) = router.register();
    assert_eq!(first, 1);
    assert_eq!(second, 2);
    assert!(router.resolve(first, Ok(json!({"one": true}))));
    assert!(!router.resolve(first, Ok(json!({"again": true}))));
    assert_eq!(router.pending_count(), 1);
    let reply = receiver.try_recv().unwrap().unwrap();
    assert_eq!(reply, HostReply::Result(json!({"one": true})));
}

#[test]
fn fail_all_releases_every_waiter() {
    let mut router = RequestRouter::default();
    let (_id, mut receiver) = router.register();
    router.fail_all();
    assert_eq!(
        receiver.try_recv().unwrap().unwrap_err(),
        HostTransportError::Closed
    );
    assert_eq!(router.pending_count(), 0);
}

#[test]
fn labels_are_one_bounded_line() {
    assert_eq!(sanitize_label("  Editing\nmain.rs  "), "Editing main.rs");
    assert_eq!(sanitize_label(&"x".repeat(500)).chars().count(), 240);
}

// ---------------------------------------------------------------------------
// The descriptor
// ---------------------------------------------------------------------------

fn connection(base_url: &str, affinity: bool) -> ProviderConnection {
    ProviderConnection {
        id: "connection-1".into(),
        name: "Connection".into(),
        base_url: base_url.into(),
        models_url: None,
        api_key_env: None,
        api_key: None,
        send_opencode_session: affinity,
        timeout_seconds: 60,
        max_response_bytes: 1024,
    }
}

#[test]
fn the_descriptor_with_a_session_header_is_exactly_the_wire_shape() {
    let connection = connection("https://opencode.ai/inference/go/openai/v1/", true);
    let key = Secret::new(SECRET);
    let descriptor = provider_descriptor(
        &connection,
        "deepseek-v4.1-flash",
        &key,
        Some(ModelMetadata {
            context_window: Some(128_000),
            max_output_tokens: Some(8_192),
            supports_tools: Some(true),
        }),
    )
    .unwrap();
    let value = descriptor.to_json();

    assert_eq!(value["id"], "eggui");
    assert_eq!(value["displayName"], "EggUI");
    assert_eq!(
        value["baseUrl"],
        "https://opencode.ai/inference/go/openai/v1/"
    );
    assert_eq!(value["protocol"], "chat_completions");
    assert_eq!(value["credential"]["kind"], "api_key");
    assert_eq!(value["credential"]["value"], SECRET);
    let headers = value["headers"].as_array().unwrap();
    assert_eq!(headers.len(), 1);
    assert_eq!(headers[0]["name"], "x-opencode-session");
    let session = headers[0]["value"].as_str().unwrap();
    assert!(uuid::Uuid::parse_str(session).is_ok(), "{session}");
    assert_eq!(
        value["models"],
        json!([{
            "id": "deepseek-v4.1-flash",
            "contextWindow": 128_000,
            "maxOutputTokens": 8_192,
            "supportsTools": true,
        }])
    );
    // Exactly the documented keys, camelCase, and no credential-shaped extras.
    let object = value.as_object().unwrap();
    let mut keys = object.keys().cloned().collect::<Vec<_>>();
    keys.sort();
    assert_eq!(
        keys,
        vec![
            "baseUrl",
            "credential",
            "displayName",
            "headers",
            "id",
            "models",
            "protocol"
        ]
    );

    // The serialized frame is pinned byte for byte (the session value is the
    // only variable part), so a rename or a snake_case slip fails loudly.
    let literal = serde_json::to_string(&value)
        .unwrap()
        .replace(session, "<uuid>");
    assert_eq!(
        literal,
        format!(
            r#"{{"baseUrl":"https://opencode.ai/inference/go/openai/v1/","credential":{{"kind":"api_key","value":"{SECRET}"}},"displayName":"EggUI","headers":[{{"name":"x-opencode-session","value":"<uuid>"}}],"id":"eggui","models":[{{"contextWindow":128000,"id":"deepseek-v4.1-flash","maxOutputTokens":8192,"supportsTools":true}}],"protocol":"chat_completions"}}"#
        )
    );

    // Debug and the header-name accessor never expose a secret.
    let debug = format!("{descriptor:?}");
    assert!(!debug.contains(SECRET), "{debug}");
    assert!(!debug.contains(session), "{debug}");
    assert_eq!(descriptor.header_names(), vec!["x-opencode-session"]);
}

#[test]
fn the_descriptor_without_discovery_metadata_has_no_models_entry() {
    let connection = connection("https://api.example.test/v1/", false);
    let descriptor =
        provider_descriptor(&connection, "org/model-1", &Secret::new(SECRET), None).unwrap();
    let value = descriptor.to_json();
    assert!(value.get("headers").is_none(), "no affinity, no header");
    assert!(value.get("models").is_none(), "no metadata, no model entry");
    assert_eq!(
        serde_json::to_string(&value).unwrap(),
        format!(
            r#"{{"baseUrl":"https://api.example.test/v1/","credential":{{"kind":"api_key","value":"{SECRET}"}},"displayName":"EggUI","id":"eggui","protocol":"chat_completions"}}"#
        )
    );
    // The exact conversation model id is unchanged: no provider prefix.
    let only = ProviderDescriptor::new(
        "https://api.example.test/v1/",
        "org/model-1",
        Vec::new(),
        Some(ModelMetadata {
            supports_tools: Some(true),
            ..ModelMetadata::default()
        }),
        &Secret::new(SECRET),
    )
    .unwrap()
    .to_json();
    assert_eq!(
        only["models"],
        json!([{"id": "org/model-1", "supportsTools": true}])
    );
}

#[test]
fn a_descriptor_with_a_malformed_shape_is_refused() {
    let key = Secret::new(SECRET);
    let model = Some(ModelMetadata::default());
    // Base URL must be absolute HTTP(S) with a host and no embedded credential.
    for base in [
        "not a url",
        "ftp://x.test/v1",
        "https://user:pass@api.example.test/v1",
        "",
    ] {
        assert!(
            ProviderDescriptor::new(base, "m", Vec::new(), model, &key).is_err(),
            "{base}"
        );
    }
    // A model id is bounded, non-empty and control-free.
    for id in ["", "  ", &"m".repeat(201), "model\nwith-newline"] {
        assert!(
            ProviderDescriptor::new("https://x.test/v1", id, Vec::new(), model, &key).is_err(),
            "{id:?}"
        );
    }
    // An empty credential is not a descriptor.
    assert_eq!(
        ProviderDescriptor::new(
            "https://x.test/v1",
            "m",
            Vec::new(),
            model,
            &Secret::new("   ")
        ),
        Err(CodingError::ProviderKeyMissing)
    );
    // Bounds, duplicates, reserved families and CR/LF are refused.
    let seventeen = (0..MAX_DESCRIPTOR_HEADERS + 1)
        .map(|index| (format!("x-header-{index}"), "v".to_owned()))
        .collect::<Vec<_>>();
    assert!(ProviderDescriptor::new("https://x.test/v1", "m", seventeen, model, &key).is_err());
    for headers in [
        vec![
            ("x-a".to_owned(), "v".to_owned()),
            ("X-A".to_owned(), "v".to_owned()),
        ],
        vec![("authorization".to_owned(), "v".to_owned())],
        vec![("user-agent".to_owned(), "v".to_owned())],
        vec![("content-type".to_owned(), "v".to_owned())],
        vec![("bad header".to_owned(), "v".to_owned())],
        vec![("x-a".to_owned(), "line\r\nbreak".to_owned())],
        vec![(
            "x-big".to_owned(),
            "v".repeat(MAX_DESCRIPTOR_HEADER_BYTES + 1),
        )],
    ] {
        assert!(
            ProviderDescriptor::new("https://x.test/v1", "m", headers.clone(), model, &key)
                .is_err(),
            "{headers:?}"
        );
    }
    // Metadata bounds: zero and output-above-context are nonsense, not guesses.
    for metadata in [
        ModelMetadata {
            context_window: Some(0),
            ..ModelMetadata::default()
        },
        ModelMetadata {
            context_window: Some(1_000),
            max_output_tokens: Some(2_000),
            ..ModelMetadata::default()
        },
    ] {
        assert!(
            ProviderDescriptor::new("https://x.test/v1", "m", Vec::new(), Some(metadata), &key)
                .is_err()
        );
    }
}

#[test]
fn discovery_metadata_uses_only_published_facts() {
    use eggui_integrations::openai::ModelDescriptor;
    let model = |capabilities: Option<Vec<&str>>| ModelDescriptor {
        id: "model-1".into(),
        owned_by: None,
        input_modalities: None,
        capabilities: capabilities.map(|list| list.into_iter().map(str::to_owned).collect()),
        thinking: None,
    };
    // Not discovered: no entry.
    assert_eq!(discovery_metadata(&[model(None)], "model-2"), None);
    // Discovered without a tool fact: still no useful entry.
    assert_eq!(
        discovery_metadata(&[model(Some(vec!["vision"]))], "model-1"),
        None
    );
    // A published tool capability is the only fact EggUI can supply.
    assert_eq!(
        discovery_metadata(&[model(Some(vec!["tools"]))], "model-1"),
        Some(ModelMetadata {
            context_window: None,
            max_output_tokens: None,
            supports_tools: Some(true),
        })
    );
    assert_eq!(
        discovery_metadata(&[model(Some(vec!["function_calling"]))], "model-1"),
        Some(ModelMetadata {
            context_window: None,
            max_output_tokens: None,
            supports_tools: Some(true),
        })
    );
}

#[test]
fn a_gateway_connection_header_is_fresh_per_descriptor() {
    let connection = connection("https://opencode.ai/inference/go/openai/v1", true);
    let key = Secret::new(SECRET);
    let first = provider_descriptor(&connection, "m", &key, None).unwrap();
    let second = provider_descriptor(&connection, "m", &key, None).unwrap();
    assert_ne!(
        first.to_json()["headers"][0]["value"],
        second.to_json()["headers"][0]["value"],
        "each session gets its own affinity identity"
    );
}

#[test]
fn a_missing_provider_key_is_actionable_and_never_logged() {
    let saved = ProviderConnection {
        api_key: Some(SECRET.into()),
        ..connection("https://api.example.test/v1", false)
    };
    assert_eq!(resolve_provider_key(&saved).unwrap().expose(), SECRET);
    let missing = ProviderConnection {
        api_key: None,
        ..saved.clone()
    };
    assert_eq!(
        resolve_provider_key(&missing).unwrap_err(),
        CodingError::ProviderKeyMissing
    );
    let absent_env = ProviderConnection {
        api_key: None,
        api_key_env: Some("EGGUI_TEST_KEY_THAT_DOES_NOT_EXIST_5F21".into()),
        ..saved
    };
    let error = resolve_provider_key(&absent_env).unwrap_err();
    assert_eq!(error.code(), "coding_provider_unconfigured");
    assert!(
        !error
            .message()
            .contains("EGGUI_TEST_KEY_THAT_DOES_NOT_EXIST_5F21")
    );
    assert!(!format!("{error:?}").contains(SECRET));
}

// ---------------------------------------------------------------------------
// Error classes
// ---------------------------------------------------------------------------

#[test]
fn every_failure_class_maps_to_its_documented_code() {
    let cases = [
        (Some("auth"), "coding_provider_unconfigured"),
        (Some("model_not_found"), "coding_model_unavailable"),
        (Some("model_not_supported"), "coding_model_unavailable"),
        (Some("context_length"), "coding_context_too_large"),
        (Some("rate_limit"), "coding_rate_limited"),
        (Some("transport"), "coding_runtime_crashed"),
        (Some("protocol"), "coding_runtime_crashed"),
        (Some("internal"), "coding_runtime_crashed"),
        (Some("busy"), "coding_busy"),
        (Some("cancelled"), "coding_cancelled"),
        (Some("workspace"), "coding_runtime_error"),
        (Some("invalid_request"), "coding_provider_unsupported"),
        (Some("upstream"), "coding_provider_unsupported"),
        (Some("not_initialized"), "coding_protocol_mismatch"),
        (Some("unsupported_capability"), "coding_protocol_mismatch"),
        // An additive class from a newer CodeGG is not actionable here.
        (Some("brand_new_class"), "coding_provider_unsupported"),
        (None, ""),
    ];
    for (class, code) in cases {
        let error = map_failure_class(class, "detail");
        if class.is_none() {
            assert_eq!(
                error,
                CodingError::ProviderUnsupported,
                "an unclassed frame becomes the generic provider code"
            );
            continue;
        }
        assert_eq!(error.code(), code, "{class:?}");
        if class == Some("auth") {
            assert!(error.message().contains("Settings → Coding"));
        }
        if class == Some("workspace") {
            assert!(error.message().contains("detail"));
        }
    }
    // A JSON-RPC error with no class keeps CodeGG's code and message.
    let rpc = coding_error_from_rpc(&RpcError {
        code: -32011,
        message: "permission request cancelled the turn".into(),
        class: None,
        retryable: None,
    });
    match rpc {
        CodingError::Rpc { code, message } => {
            assert_eq!(code, -32011);
            assert!(message.contains("permission"));
        }
        other => panic!("expected a raw JSON-RPC error, got {other:?}"),
    }
}

// ---------------------------------------------------------------------------
// The host session
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_handshake_records_capabilities_and_rejects_a_version_mismatch() {
    let host = fake_host("ok");
    let capabilities = host.session.initialize().await.unwrap();
    assert_eq!(
        capabilities,
        vec!["descriptor", "streaming", "cancellation", "usage"]
    );
    assert_eq!(host.session.capabilities(), capabilities);
    assert!(host.session.is_live());

    let mismatch = fake_host("mismatch");
    assert_eq!(
        mismatch.session.initialize().await,
        Err(CodingError::ProtocolMismatch)
    );

    let missing = fake_host("nocap");
    assert_eq!(
        missing.session.initialize().await,
        Err(CodingError::ProtocolMismatch)
    );
}

#[tokio::test]
async fn a_turn_streams_ordered_events_and_reports_usage() {
    let host = fake_host("ok");
    let opened = opened(&host).await;
    assert_eq!(opened.session_id, "sess-1");
    assert_eq!(opened.model, "fixture-model");
    assert_eq!(opened.agent, "build");
    assert!(host.session.matches_open("fixture-model", "build"));
    assert!(!host.session.matches_open("another-model", "build"));

    let (sender, mut receiver) = mpsc::channel(PROGRESS_CHANNEL_CAPACITY);
    let (_cancel_sender, cancel) = cancel_channel();
    let report = host
        .session
        .turn(
            &opened.session_id,
            "build a page",
            60,
            &cancel,
            &ProgressSink::unthrottled(sender),
        )
        .await
        .unwrap();
    assert_eq!(report.stop_reason, "end_turn");
    assert_eq!(report.summary, "Building index.html.");
    assert!(!report.truncated);
    assert_eq!(
        report.usage,
        Some(TurnUsage {
            input_tokens: Some(812),
            output_tokens: Some(96),
            cached_tokens: Some(640),
        })
    );
    let mut labels = Vec::new();
    while let Ok(progress) = receiver.try_recv() {
        labels.push(progress.label);
    }
    assert_eq!(
        labels,
        vec![
            "CodeGG · Building".to_owned(),
            "CodeGG · write".to_owned(),
            "CodeGG · Building index.html.".to_owned(),
            "CodeGG · finished".to_owned(),
        ],
        "text and tool notifications keep their order"
    );
    assert!(host.session.is_live());
}

#[tokio::test]
async fn a_turn_without_reported_usage_has_none() {
    let host = fake_host("usage-absent");
    let opened = opened(&host).await;
    let (_cancel_sender, cancel) = cancel_channel();
    let report = host
        .session
        .turn(
            &opened.session_id,
            "build a page",
            60,
            &cancel,
            &ProgressSink::silent(),
        )
        .await
        .unwrap();
    assert_eq!(report.stop_reason, "end_turn");
    assert_eq!(report.usage, None, "absence is never coerced to zero");
}

#[tokio::test]
async fn an_unknown_notification_is_ignored() {
    let host = fake_host("unknown");
    let opened = opened(&host).await;
    let (_cancel_sender, cancel) = cancel_channel();
    let report = host
        .session
        .turn(
            &opened.session_id,
            "build a page",
            60,
            &cancel,
            &ProgressSink::silent(),
        )
        .await
        .unwrap();
    assert_eq!(report.summary, "Known text.");
    assert_eq!(report.stop_reason, "end_turn");
    assert!(host.session.is_live());
}

#[tokio::test]
async fn a_busy_turn_is_refused_and_keeps_the_session() {
    let host = fake_host("busy");
    let opened = opened(&host).await;
    let (_cancel_sender, cancel) = cancel_channel();
    let error = host
        .session
        .turn(
            &opened.session_id,
            "build a page",
            60,
            &cancel,
            &ProgressSink::silent(),
        )
        .await
        .unwrap_err();
    assert_eq!(error, CodingError::Busy);
    assert_eq!(error.code(), "coding_busy");
    assert!(host.session.is_live(), "a busy refusal is not a crash");
}

#[tokio::test]
async fn a_turn_error_keeps_its_actionable_class_and_the_session() {
    let host = fake_host("error-auth");
    let auth_opened = opened(&host).await;
    let (_cancel_sender, cancel) = cancel_channel();
    let error = host
        .session
        .turn(
            &auth_opened.session_id,
            "build a page",
            60,
            &cancel,
            &ProgressSink::silent(),
        )
        .await
        .unwrap_err();
    assert_eq!(error, CodingError::ProviderUnconfigured);

    let upstream = fake_host("error-upstream");
    let upstream_opened = opened(&upstream).await;
    let error = upstream
        .session
        .turn(
            &upstream_opened.session_id,
            "build a page",
            60,
            &cancel,
            &ProgressSink::silent(),
        )
        .await
        .unwrap_err();
    assert_eq!(error, CodingError::ProviderUnsupported);
}

#[tokio::test]
async fn cancel_sends_turn_cancel_and_stops_the_helper() {
    let host = fake_host("cancel");
    let opened = opened(&host).await;
    let (cancel_sender, cancel) = cancel_channel();
    let session = Arc::clone(&host.session);
    let session_id = opened.session_id.clone();
    let task = tokio::spawn(async move {
        session
            .turn(
                &session_id,
                "build a page",
                60,
                &cancel,
                &ProgressSink::silent(),
            )
            .await
    });
    tokio::time::sleep(Duration::from_millis(100)).await;
    cancel_sender.send(true).unwrap();
    let result = tokio::time::timeout(Duration::from_secs(15), task)
        .await
        .expect("cancel is bounded by the grace")
        .unwrap();
    assert_eq!(result, Err(CodingError::Cancelled));
    assert!(
        !host.session.is_live(),
        "the helper was stopped after the grace"
    );
    let frames = host.frames.lock().unwrap().clone();
    assert!(
        frames.iter().any(|frame| frame["method"] == "turn/cancel"),
        "the cancel frame is sent"
    );
}

#[tokio::test]
async fn a_crash_mid_turn_fails_the_pending_turn() {
    let host = fake_host("crash");
    let opened = opened(&host).await;
    let (_cancel_sender, cancel) = cancel_channel();
    let error = host
        .session
        .turn(
            &opened.session_id,
            "build a page",
            60,
            &cancel,
            &ProgressSink::silent(),
        )
        .await
        .unwrap_err();
    assert_eq!(error, CodingError::RuntimeCrashed);
    assert!(!host.session.is_live());
}

#[tokio::test]
async fn a_bounded_frame_drops_the_connection_instead_of_buffering() {
    let host = fake_host("oversize");
    let opened = opened(&host).await;
    let (_cancel_sender, cancel) = cancel_channel();
    let error = host
        .session
        .turn(
            &opened.session_id,
            "build a page",
            60,
            &cancel,
            &ProgressSink::silent(),
        )
        .await
        .unwrap_err();
    assert_eq!(error, CodingError::ProtocolMismatch);
    assert!(!host.session.is_live());
    assert!(host.session.protocol_violation());
}

#[tokio::test]
async fn an_unparseable_frame_is_a_protocol_violation() {
    let host = fake_host("junk");
    let opened = opened(&host).await;
    let (_cancel_sender, cancel) = cancel_channel();
    let error = host
        .session
        .turn(
            &opened.session_id,
            "build a page",
            60,
            &cancel,
            &ProgressSink::silent(),
        )
        .await
        .unwrap_err();
    assert_eq!(error, CodingError::ProtocolMismatch);
    assert!(host.session.protocol_violation());
}

#[tokio::test]
async fn frames_split_across_pipe_reads_are_reassembled() {
    let host = fake_host("fragmented");
    let opened = opened(&host).await;
    let (_cancel_sender, cancel) = cancel_channel();
    let report = host
        .session
        .turn(
            &opened.session_id,
            "build a page",
            60,
            &cancel,
            &ProgressSink::silent(),
        )
        .await
        .unwrap();
    assert_eq!(report.summary, "Built in two reads.");
}

#[tokio::test]
async fn a_helper_that_never_answers_times_out_without_hanging() {
    let host = fake_host("silent");
    let result = host
        .session
        .request("initialize", json!({}), Duration::from_millis(200))
        .await;
    assert_eq!(result, Err(CodingError::Timeout));
}

#[tokio::test]
async fn the_credential_appears_only_in_the_session_open_frame() {
    let host = fake_host("ok");
    let opened = opened(&host).await;
    let (_cancel_sender, cancel) = cancel_channel();
    let _ = host
        .session
        .turn(
            &opened.session_id,
            "build a page",
            60,
            &cancel,
            &ProgressSink::silent(),
        )
        .await
        .unwrap();
    host.session.shutdown().await;

    let frames = host.frames.lock().unwrap().clone();
    let carrying = frames
        .iter()
        .filter(|frame| frame.to_string().contains(SECRET))
        .collect::<Vec<_>>();
    assert_eq!(
        carrying.len(),
        1,
        "only the descriptor frame carries the credential: {frames:?}"
    );
    let descriptor_frame = carrying[0];
    assert_eq!(descriptor_frame["method"], "session/open");
    assert_eq!(
        descriptor_frame["params"]["provider"]["credential"]["value"],
        SECRET
    );
    // The descriptor is inline: never a file path or an argv value.
    let params = descriptor_frame["params"].as_object().unwrap();
    assert!(!params.contains_key("config"));
    assert!(!params.contains_key("providerFile"));
    let mut keys = params.keys().cloned().collect::<Vec<_>>();
    keys.sort();
    assert_eq!(
        keys,
        vec![
            "agent",
            "approval",
            "model",
            "provider",
            "sandbox",
            "sessionId",
            "workspace"
        ]
    );
    assert_eq!(descriptor_frame["params"]["approval"], "yolo");
    assert_eq!(descriptor_frame["params"]["sandbox"], "workspace-write");
    assert_eq!(descriptor_frame["params"]["workspace"], "/workspace");
    assert_eq!(descriptor_frame["params"]["model"], "fixture-model");
}

#[tokio::test]
async fn helper_stderr_is_redacted_before_it_can_reach_a_log() {
    let host = fake_host("ok");
    host.session
        .note_stderr(&format!("provider auth value {SECRET} was used"));
    let tail = host.session.stderr_text();
    assert!(!tail.contains(SECRET));
    assert!(tail.contains("[redacted]"));
}

#[tokio::test]
async fn shutdown_closes_the_session_and_drops_the_pipe() {
    let host = fake_host("ok");
    let _opened = opened(&host).await;
    host.session.shutdown().await;
    assert!(!host.session.is_live());
    let frames = host.frames.lock().unwrap().clone();
    assert_eq!(
        frames
            .iter()
            .filter(|frame| frame["method"] == "session/close")
            .count(),
        1
    );
}

// ---------------------------------------------------------------------------
// Bounded guest notifications
// ---------------------------------------------------------------------------

/// An unopened session over a raw duplex, so the test can flood turn
/// notifications without the scripted host answering any request.
fn raw_session() -> (TestSession, DuplexStream) {
    let (client, server) = tokio::io::duplex(64 * 1024);
    let (read_half, write_half) = tokio::io::split(client);
    let session = HostSession::new(read_half, write_half, vec![SECRET.to_owned()]);
    (session, server)
}

async fn write_turn_notifications(out: &mut DuplexStream, count: usize) {
    for index in 0..count {
        let frame = notification(
            "turn/text",
            json!({
                "sessionId": "sess-1",
                "turnId": "turn-1",
                "delta": format!("event-{index:03}"),
            }),
        );
        let mut line = frame.to_string();
        line.push('\n');
        out.write_all(line.as_bytes()).await.unwrap();
    }
    out.flush().await.unwrap();
}

fn queued_events(session: &TestSession) -> usize {
    session
        .receiver
        .try_lock()
        .map(|events| events.len())
        .unwrap_or(0)
}

async fn wait_for_queue_len(session: &TestSession, expected: usize) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while queued_events(session) != expected {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the notification queue reaches its bound");
}

async fn wait_until_closed(session: &TestSession) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while !session.is_closed() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the session closes after EOF");
}

/// Drains the notification queue until the close marker, proving the marker is
/// delivered after every queued notification.
async fn drain_until_closed(session: &TestSession) -> Vec<String> {
    let mut events = session.receiver.lock().await;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    let mut deltas = Vec::new();
    loop {
        let event = tokio::time::timeout_at(deadline, events.recv())
            .await
            .expect("draining stays bounded")
            .expect("the session keeps its queue open");
        if event.get("__host_closed").is_some() {
            return deltas;
        }
        deltas.push(
            event["params"]["delta"]
                .as_str()
                .expect("a text notification carries its delta")
                .to_owned(),
        );
    }
}

fn expected_deltas(count: usize) -> Vec<String> {
    (0..count)
        .map(|index| format!("event-{index:03}"))
        .collect()
}

#[tokio::test]
async fn a_guest_notification_flood_blocks_at_the_bounded_queue_and_drains_in_order() {
    let (session, mut guest) = raw_session();
    let total = EVENT_CHANNEL_CAPACITY + 64;
    write_turn_notifications(&mut guest, total).await;
    drop(guest);

    // Without a consumer the reader stops at the channel bound; the remaining
    // frames wait in the pipe instead of growing host memory.
    wait_for_queue_len(&session, EVENT_CHANNEL_CAPACITY).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(
        queued_events(&session),
        EVENT_CHANNEL_CAPACITY,
        "a guest can enqueue only the bounded number of notifications without a consumer"
    );
    assert!(
        !session.is_closed(),
        "the reader is blocked on backpressure, not on EOF"
    );

    let deltas = drain_until_closed(&session).await;
    assert_eq!(
        deltas,
        expected_deltas(total),
        "backpressure preserves per-session notification order"
    );
    assert!(session.is_closed());
}

#[tokio::test]
async fn a_close_marker_queues_behind_a_full_notification_queue() {
    let (session, mut guest) = raw_session();
    write_turn_notifications(&mut guest, EVENT_CHANNEL_CAPACITY).await;
    drop(guest);

    wait_for_queue_len(&session, EVENT_CHANNEL_CAPACITY).await;
    wait_until_closed(&session).await;
    assert_eq!(
        queued_events(&session),
        EVENT_CHANNEL_CAPACITY,
        "the close marker waits for a free slot instead of exceeding the bound or being dropped"
    );

    let deltas = drain_until_closed(&session).await;
    assert_eq!(
        deltas,
        expected_deltas(EVENT_CHANNEL_CAPACITY),
        "the awaited close marker is enqueued after the backlog"
    );
}

#[tokio::test]
async fn shutdown_releases_queued_notifications() {
    let (session, mut guest) = raw_session();
    write_turn_notifications(&mut guest, EVENT_CHANNEL_CAPACITY + 64).await;
    wait_for_queue_len(&session, EVENT_CHANNEL_CAPACITY).await;
    assert!(!session.is_closed());

    // No session was opened, so shutdown goes straight to dropping the pipe.
    session.shutdown().await;

    let deltas = drain_until_closed(&session).await;
    assert!(
        deltas.is_empty(),
        "a closed session releases queued notifications: {deltas:?}"
    );
}

#[tokio::test]
async fn a_pre_ack_notification_flood_is_drained_during_the_submit_ack_wait() {
    let host = fake_host("pre-ack-flood");
    let opened = opened(&host).await;
    let (sender, mut receiver) = mpsc::channel(MAX_ACTIVITY_ROWS as usize + 8);
    let (_cancel_sender, cancel) = cancel_channel();
    let started = tokio::time::Instant::now();
    let report = tokio::time::timeout(
        Duration::from_secs(5),
        host.session.turn(
            &opened.session_id,
            "build a page",
            60,
            &cancel,
            &ProgressSink::unthrottled(sender),
        ),
    )
    .await
    .expect("pre-ACK notifications are drained while waiting for the acknowledgement")
    .unwrap();
    assert!(
        started.elapsed() < TURN_SUBMIT_TIMEOUT,
        "the flood completes without waiting for the submit timeout"
    );
    assert_eq!(report.stop_reason, "end_turn");
    assert!(!report.truncated);
    assert_eq!(
        report.usage,
        Some(TurnUsage {
            input_tokens: Some(812),
            output_tokens: Some(96),
            cached_tokens: None,
        })
    );

    let full: String = (0..PRE_ACK_FLOOD_EVENTS)
        .map(|index| format!("event-{index:03}|"))
        .collect();
    assert!(
        !report.summary.is_empty() && full.ends_with(&report.summary),
        "buffered pre-ACK notifications replay in arrival order: {:?}",
        report.summary
    );
    assert!(
        report
            .summary
            .ends_with(&format!("event-{:03}|", PRE_ACK_FLOOD_EVENTS - 1)),
        "the last pre-ACK event is preserved"
    );

    let mut labels = Vec::new();
    while let Ok(progress) = receiver.try_recv() {
        labels.push(progress.label);
    }
    assert_eq!(
        labels.last().map(String::as_str),
        Some("CodeGG · finished"),
        "the turn finishes in order: {labels:?}"
    );
    assert!(
        labels
            .iter()
            .any(|label| label.ends_with(&format!("event-{:03}|", PRE_ACK_FLOOD_EVENTS - 1))),
        "progress reflects the final pre-ACK text event: {labels:?}"
    );
    assert!(host.session.is_live());
}

// ---------------------------------------------------------------------------
// Settings, brief and result
// ---------------------------------------------------------------------------

#[test]
fn model_and_agent_settings_map_explicitly() {
    assert_eq!(
        resolve_coding_model("", "conn", "model").unwrap(),
        ("conn".to_owned(), "model".to_owned())
    );
    assert_eq!(
        resolve_coding_model("conn::org/model", "other", "other").unwrap(),
        ("conn".to_owned(), "org/model".to_owned())
    );
    for bad in ["conn", "::model", "conn::", "a::b::c"] {
        assert!(resolve_coding_model(bad, "c", "m").is_err(), "{bad}");
    }
    assert_eq!(resolve_coding_agent("").unwrap(), "build");
    assert_eq!(resolve_coding_agent("review").unwrap(), "review");
    assert!(resolve_coding_agent("two words").is_err());
    assert!(resolve_coding_agent("semi;colon").is_err());
}

#[test]
fn network_modes_are_explicit_and_proxy_urls_are_validated() {
    assert_eq!(
        network_env(CodingNetwork::Allow, "").unwrap(),
        (NetworkMode::Nat, Vec::new())
    );
    assert_eq!(
        network_env(CodingNetwork::Offline, "").unwrap(),
        (NetworkMode::None, Vec::new())
    );
    let (mode, env) = network_env(CodingNetwork::Proxy, "http://127.0.0.1:3128").unwrap();
    assert_eq!(mode, NetworkMode::Nat);
    assert!(env.contains(&("HTTP_PROXY".to_owned(), "http://127.0.0.1:3128/".to_owned())));
    assert!(env.contains(&("NO_PROXY".to_owned(), "localhost,127.0.0.1,::1".to_owned())));

    assert!(network_env(CodingNetwork::Proxy, "").is_err());
    assert!(validate_proxy_url("http://proxy.example.test:3128").is_err());
    assert!(validate_proxy_url("https://proxy.example.test:3128").is_ok());
    assert!(validate_proxy_url("http://user:pass@127.0.0.1:3128").is_err());
    assert!(validate_proxy_url("socks5://127.0.0.1:1080").is_err());
    assert!(validate_proxy_url("http://[::1]:3128").is_ok());
}

#[test]
fn the_brief_is_bounded_and_carries_the_manifest_instruction() {
    let brief = build_brief(
        "build a pizza flappy bird page",
        Some("no external assets"),
        Some("make it purple"),
        &["/workspace/inputs/design.png".to_owned()],
    );
    assert!(brief.len() <= MAX_BRIEF_BYTES);
    assert!(brief.contains("no external assets"));
    assert!(brief.contains("make it purple"));
    assert!(brief.contains("/workspace/inputs/design.png"));
    assert!(brief.contains(".eggui/artifacts.json"));
    assert!(!brief.contains("api_key"));

    // A request that alone exceeds the budget is truncated, not expanded past
    // the bound, and the manifest instruction is the part that may be dropped.
    let huge = build_brief(&"x".repeat(20_000), Some("c"), None, &[]);
    assert!(huge.len() <= MAX_BRIEF_BYTES);
    assert!(huge.starts_with("You are building software"));

    let small = build_brief("build a page", None, None, &[]);
    assert!(small.contains("Request:\nbuild a page\n"));
    assert!(!small.contains("Constraints:"));
}

fn completed_outcome(usage: Option<TurnUsage>) -> CodingTurnOutcome {
    CodingTurnOutcome {
        status: CodingTurnStatus::Completed,
        summary: "Built it.".to_owned(),
        changed_files: vec!["index.html".into(), "game.js".into()],
        changed_truncated: true,
        artifacts: vec!["index.html".into()],
        warnings: vec!["output truncated".into()],
        elapsed_ms: 12_400,
        model: "fixture-model".into(),
        agent: "build".into(),
        error_code: None,
        error_message: None,
        session_id: Some("sess-1".into()),
        session_reusable: true,
        stop_reason: Some("end_turn".into()),
        usage,
    }
}

#[test]
fn the_result_shape_is_exact_and_bounded() {
    let text = format_result(
        "Pizza game",
        &completed_outcome(Some(TurnUsage {
            input_tokens: Some(812),
            output_tokens: Some(96),
            cached_tokens: None,
        })),
    );
    let lines = text.lines().collect::<Vec<_>>();
    assert_eq!(lines[0], "Built in workspace \"Pizza game\".");
    assert!(lines[1].starts_with("Summary: "));
    assert!(lines[1].chars().count() <= "Summary: ".len() + MAX_SUMMARY_CHARS);
    assert_eq!(lines[2], "Changed files: index.html, game.js (truncated)");
    assert_eq!(lines[3], "Artifacts: index.html");
    assert_eq!(lines[4], "Elapsed: 12s");
    assert_eq!(lines[5], "Warnings: output truncated");
    assert_eq!(lines[6], "Usage: 812 input, 96 output tokens");

    // A turn without reported usage keeps the six-line shape.
    let text = format_result("W", &completed_outcome(None));
    assert!(!text.contains("Usage:"));
    assert!(!text.lines().any(|line| line.starts_with("Usage:")));

    let empty = CodingTurnOutcome::failure(&CodingError::Timeout, 5_000, None, false);
    let text = format_result("W", &empty);
    assert!(text.contains("Summary: (no summary returned)"));
    assert!(text.contains("Changed files: none"));
    assert!(text.contains("Artifacts: none"));
    assert!(text.contains("Error: coding_timeout"));
}

#[test]
fn the_result_part_is_unchanged_by_usage_and_stop_reason() {
    let outcome = completed_outcome(Some(TurnUsage {
        input_tokens: Some(1),
        output_tokens: Some(2),
        cached_tokens: None,
    }));
    let part = coding_result_part("workspace-1", "Pizza game", &outcome);
    let object = part.as_object().unwrap();
    assert!(!object.contains_key("usage"));
    assert!(!object.contains_key("stop_reason"));
    let mut keys = object.keys().cloned().collect::<Vec<_>>();
    keys.sort();
    assert_eq!(
        keys,
        vec![
            "artifacts",
            "changed_files",
            "changed_files_total",
            "changed_truncated",
            "elapsed_seconds",
            "summary",
            "type",
            "warnings",
            "workspace_id",
            "workspace_title"
        ]
    );
    assert_eq!(part["type"], "coding_result");
    assert_eq!(part["elapsed_seconds"], 12);
    assert_eq!(part["artifacts"], json!(["index.html"]));
    assert_eq!(part["changed_truncated"], true);
}

#[test]
fn a_coding_note_is_one_bounded_line() {
    let note = coding_note("Pizza game", &"x".repeat(500));
    assert!(note.starts_with("Coding: Pizza game — "));
    assert_eq!(
        note.chars().count(),
        "Coding: Pizza game — ".chars().count() + 200
    );
    assert_eq!(coding_note("Title", "  "), "Coding: Title");
}

#[test]
fn the_watchdog_extends_only_to_the_coding_deadline() {
    let base = 1_000_000;
    assert_eq!(
        coding_watchdog_at(base, None),
        base + eggui_store::SCHEDULED_TASK_RUN_WATCHDOG_MS
    );
    let deadline = base + CODING_DEADLINE_MS;
    assert_eq!(coding_watchdog_at(base, Some(deadline)), deadline);
    assert_eq!(
        coding_watchdog_at(base, Some(base + 1_000)),
        base + eggui_store::SCHEDULED_TASK_RUN_WATCHDOG_MS,
        "a shorter deadline never shortens the base window"
    );
}

#[test]
fn the_per_call_budget_is_clamped_by_the_deadline_and_the_wall_clock() {
    assert_eq!(
        coding_call_budget_seconds(1_800, 45 * 60 * 1_000, None),
        Some(1_800)
    );
    assert_eq!(
        coding_call_budget_seconds(3_600, 45 * 60 * 1_000, None),
        Some(2_700),
        "the wall budget is the smaller bound"
    );
    assert_eq!(
        coding_call_budget_seconds(1_800, 45 * 60 * 1_000, Some(600_000)),
        Some(600)
    );
    assert_eq!(
        coding_call_budget_seconds(1_800, 45 * 60 * 1_000, Some(30_000)),
        None,
        "a call that cannot finish is refused"
    );
    assert_eq!(
        coding_call_budget_seconds(10, 45 * 60 * 1_000, None),
        Some(60)
    );
    assert_eq!(coding_call_budget_seconds(1_800, 0, None), None);
}

#[tokio::test]
async fn activity_rows_are_throttled_and_bounded() {
    let (sender, mut receiver) = mpsc::channel(PROGRESS_CHANNEL_CAPACITY);
    let sink = ProgressSink::with_interval(sender, Duration::from_millis(50));
    sink.emit("one");
    sink.emit("two");
    assert_eq!(receiver.try_recv().unwrap().label, "one");
    assert!(
        receiver.try_recv().is_err(),
        "a second row in the window drops"
    );
    tokio::time::sleep(Duration::from_millis(60)).await;
    sink.emit("three");
    assert_eq!(receiver.try_recv().unwrap().label, "three");

    let (sender, mut receiver) = mpsc::channel(PROGRESS_CHANNEL_CAPACITY);
    let sink = ProgressSink::with_interval(sender, Duration::ZERO);
    for index in 0..(MAX_ACTIVITY_ROWS + 40) {
        sink.emit(&format!("row {index}"));
    }
    let mut rows = 0;
    while receiver.try_recv().is_ok() {
        rows += 1;
    }
    assert_eq!(
        rows, PROGRESS_CHANNEL_CAPACITY,
        "the bounded queue holds its capacity; the final label uses the sender's reserved slot"
    );
    assert!(sink.dropped_count() > 0, "a full queue counts drops");

    // The reserved slot still carries the final label after the burst.
    sink.emit_final("CodeGG · finished").await;
    assert_eq!(receiver.try_recv().unwrap().label, "CodeGG · finished");
    assert!(receiver.try_recv().is_err());
}

#[tokio::test]
async fn activity_rows_coalesce_repeated_labels() {
    let (sender, mut receiver) = mpsc::channel(PROGRESS_CHANNEL_CAPACITY);
    let sink = ProgressSink::with_interval(sender, Duration::ZERO);
    sink.emit("same");
    sink.emit("same");
    sink.emit("different");
    assert_eq!(receiver.try_recv().unwrap().label, "same");
    assert_eq!(receiver.try_recv().unwrap().label, "different");
    assert!(receiver.try_recv().is_err());
    assert_eq!(sink.coalesced_count(), 1);
}

#[tokio::test]
async fn ten_thousand_progress_updates_stay_bounded_and_keep_the_final_label() {
    let (sender, mut receiver) = mpsc::channel::<CodingProgress>(PROGRESS_CHANNEL_CAPACITY);
    let consumer = tokio::spawn(async move {
        let mut labels = Vec::new();
        while let Some(progress) = receiver.recv().await {
            labels.push(progress.label);
        }
        labels
    });
    let sink = ProgressSink::with_interval(sender, Duration::ZERO);
    for index in 0..10_000 {
        sink.emit(&format!("row {index}"));
    }
    assert!(
        sink.dropped_count() > 0,
        "the burst exceeds the bounded queue"
    );
    sink.emit_final("CodeGG · finished").await;
    drop(sink);
    let labels = consumer.await.unwrap();
    assert!(
        labels.len() <= MAX_ACTIVITY_ROWS as usize + 1,
        "activity rows stay bounded: {}",
        labels.len()
    );
    assert_eq!(
        labels.last().map(String::as_str),
        Some("CodeGG · finished"),
        "the final label is always delivered"
    );
}

// ---------------------------------------------------------------------------
// Workspace helpers
// ---------------------------------------------------------------------------

#[test]
fn staged_inputs_are_sanitized_deduplicated_and_private() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let guest = stage_inputs(
        root,
        &[
            StagedInput {
                name: "../../etc/passwd".into(),
                bytes: b"a".to_vec(),
            },
            StagedInput {
                name: "passwd".into(),
                bytes: b"b".to_vec(),
            },
            StagedInput {
                name: "screen shot.png".into(),
                bytes: b"c".to_vec(),
            },
        ],
    )
    .unwrap();
    // Only the final component survives, so a traversal name is inert.
    assert_eq!(guest[0], "/workspace/inputs/passwd");
    assert_eq!(guest[1], "/workspace/inputs/passwd-2");
    assert_eq!(guest[2], "/workspace/inputs/screen_shot.png");
    let contents = std::fs::read(root.join("inputs/passwd")).unwrap();
    assert_eq!(contents, b"a");
    assert_eq!(std::fs::read(root.join("inputs/passwd-2")).unwrap(), b"b");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(
            std::fs::metadata(root.join("inputs/passwd"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }
    // A later call with no attachments clears the directory.
    assert!(stage_inputs(root, &[]).unwrap().is_empty());
    assert!(!root.join("inputs").exists());
}

#[test]
fn artifact_manifest_reads_names_only() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    assert_eq!(read_artifact_manifest(root, 20), None);
    std::fs::create_dir_all(root.join(".eggui")).unwrap();
    std::fs::write(
        root.join(".eggui/artifacts.json"),
        br#"{"artifacts":[{"name":"index.html","path":"index.html"},{"path":"dist/game.js"}]}"#,
    )
    .unwrap();
    assert_eq!(
        read_artifact_manifest(root, 20).unwrap(),
        vec!["index.html".to_owned(), "game.js".to_owned()]
    );
    std::fs::write(root.join(".eggui/artifacts.json"), b"{not json").unwrap();
    assert_eq!(read_artifact_manifest(root, 20), None);
}

/// Serializes the tests that run git while one of them sets an inherited
/// `GIT_*` variable for the current process.
static GIT_TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[tokio::test]
async fn changed_paths_reads_git_status_without_touching_the_tree() {
    let _git = GIT_TEST_LOCK.lock().await;
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    if std::process::Command::new("git")
        .arg("--version")
        .output()
        .map(|output| !output.status.success())
        .unwrap_or(true)
    {
        // No git on this host: the fallback is the documented "unavailable".
        assert!(!changed_paths(root, 50).await.available);
        return;
    }
    std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["init", "-q"])
        .status()
        .unwrap();
    std::fs::write(root.join("a.txt"), b"a").unwrap();
    let changed = changed_paths(root, 50).await;
    assert!(changed.available);
    assert_eq!(changed.paths, vec!["a.txt".to_owned()]);
    assert!(!changed.truncated);

    let unrelated = tempfile::tempdir().unwrap();
    assert!(!changed_paths(unrelated.path(), 50).await.available);
}

#[tokio::test]
async fn changed_paths_ignores_guest_git_config_and_inherited_git_env() {
    let _git = GIT_TEST_LOCK.lock().await;
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    if std::process::Command::new("git")
        .arg("--version")
        .output()
        .map(|output| !output.status.success())
        .unwrap_or(true)
    {
        assert!(!changed_paths(root, 50).await.available);
        return;
    }
    std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["init", "-q"])
        .status()
        .unwrap();
    std::fs::write(root.join("a.txt"), b"a").unwrap();

    // A guest-controlled `.git/config` points `core.fsmonitor` at a script
    // that leaves a sentinel when git executes it.
    let script = root.join(".git/fsmonitor.sh");
    let sentinel = root.join(".git/fsmonitor.sentinel");
    std::fs::write(
        &script,
        format!("#!/bin/sh\ntouch '{}'\nexit 0\n", sentinel.display()),
    )
    .unwrap();
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let config = root.join(".git/config");
    let mut settings = std::fs::read_to_string(&config).unwrap();
    settings.push_str(&format!("\n[core]\n\tfsmonitor = {}\n", script.display()));
    std::fs::write(&config, settings).unwrap();

    // The script is live for an ordinary git invocation, so this fails if git
    // is ever run without the hardening.
    let probe = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["status", "--porcelain"])
        .output()
        .unwrap();
    assert!(probe.status.success());
    assert!(
        sentinel.exists(),
        "the guest fsmonitor script runs without the hardened flags"
    );
    std::fs::remove_file(&sentinel).unwrap();

    // An inherited `GIT_*` variable from the server must not reach git; this
    // one would make git look at a missing repository and fail.
    let inherited = root.join(".git/elsewhere");
    let previous = std::env::var_os("GIT_DIR");
    // Edition 2024: mutating the process environment is unsafe.
    unsafe {
        std::env::set_var("GIT_DIR", &inherited);
    }
    let changed = changed_paths(root, 50).await;
    match previous {
        Some(value) => unsafe { std::env::set_var("GIT_DIR", value) },
        None => unsafe { std::env::remove_var("GIT_DIR") },
    }

    assert!(
        !sentinel.exists(),
        "changed_paths must not execute the guest core.fsmonitor script"
    );
    assert!(changed.available);
    assert_eq!(changed.paths, vec!["a.txt".to_owned()]);
    assert!(!changed.truncated);
}

#[test]
fn redaction_replaces_only_real_secrets() {
    let secrets = vec!["sk-live-abcdef".to_owned(), "short".to_owned()];
    let text = redact("key=sk-live-abcdef and short", &secrets);
    assert_eq!(text, "key=[redacted] and short");
}
