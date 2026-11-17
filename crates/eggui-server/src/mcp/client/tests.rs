//! Transport tests: a real child process for stdio and a real TCP listener for
//! Streamable HTTP. No network beyond loopback.

use std::{collections::BTreeMap, sync::Arc};

use serde_json::json;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::Mutex,
};

use super::*;
use crate::mcp::config::{ServerEntry, Transport};

const FIXTURE_SCRIPT: &str = r#"
while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
  case "$line" in
    *'"method":"initialize"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":"2026-07-28","capabilities":{"tools":{}},"serverInfo":{"name":"eggui-mcp-fixture","version":"0.0.1"}}}\n' "$id"
      ;;
    *'"method":"tools/list"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"tools":[{"name":"echo","description":"Echo text back.","inputSchema":{"type":"object","properties":{"text":{"type":"string"}},"required":["text"]}},{"name":"env","description":"Print the environment.","inputSchema":{"type":"object","properties":{}}},{"name":"crash","description":"Exit immediately.","inputSchema":{"type":"object","properties":{}}},{"name":"slow","description":"Wait thirty seconds.","inputSchema":{"type":"object","properties":{}}},{"name":"big","description":"Return more than the cap.","inputSchema":{"type":"object","properties":{}}},{"name":"fork","description":"Start a background child.","inputSchema":{"type":"object","properties":{}}},{"name":"crash_child","description":"Start a child then exit.","inputSchema":{"type":"object","properties":{}}}]}}\n' "$id"
      ;;
    *'"method":"tools/call"'*)
      case "$line" in
        *'"name":"crash"'*) exit 3 ;;
        *'"name":"slow"'*) sleep 30; text=slow ;;
        *'"name":"env"'*)
          text=$(env | LC_ALL=C sort | tr '\n' ';' | tr -d '\\"')
          ;;
        *'"name":"big"'*)
          text=$(awk 'BEGIN { s=""; for (i=0;i<70000;i++) s=s "a"; print s }')
          ;;
        *'"name":"fork"'*)
          sleep 60 >/dev/null 2>&1 &
          printf '%s' "$!" > "$CHILD_PID_FILE"
          text=forked
          ;;
        *'"name":"crash_child"'*)
          sleep 60 >/dev/null 2>&1 &
          printf '%s' "$!" > "$CHILD_PID_FILE"
          exit 5
          ;;
        *)
          text=$(printf '%s' "$line" | sed -n 's/.*"text":"\([^"]*\)".*/\1/p')
          ;;
      esac
      printf '{"jsonrpc":"2.0","id":%s,"result":{"content":[{"type":"text","text":"%s"}],"isError":false}}\n' "$id" "$text"
      ;;
    *) : ;;
  esac
done
"#;

fn stdio_entry(env: BTreeMap<String, String>) -> ServerEntry {
    ServerEntry {
        id: "fixture".into(),
        name: "Stdio fixture".into(),
        transport: Transport::Stdio,
        command: Some("/bin/sh".into()),
        args: vec!["-c".into(), FIXTURE_SCRIPT.into()],
        env,
        url: None,
        headers: BTreeMap::new(),
        enabled: true,
    }
}

fn http_entry(url: String) -> ServerEntry {
    ServerEntry {
        id: "fixture-http".into(),
        name: "HTTP fixture".into(),
        transport: Transport::Http,
        command: None,
        args: Vec::new(),
        env: BTreeMap::new(),
        url: Some(url),
        headers: BTreeMap::from([("Authorization".into(), "Bearer test-token".into())]),
        enabled: true,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn stdio_lists_and_calls_a_tool() {
    let handle = connect(&stdio_entry(BTreeMap::new())).await.unwrap();
    let tools = handle.list_tools().await.unwrap();
    let names: Vec<&str> = tools.iter().map(|tool| tool.name.as_str()).collect();
    assert_eq!(
        names,
        ["echo", "env", "crash", "slow", "big", "fork", "crash_child"]
    );
    assert_eq!(tools[0].description, "Echo text back.");
    assert!(tools[0].input_schema.is_object());

    let outcome = handle
        .call_tool("echo", json!({"text": "hello mcp"}))
        .await
        .unwrap();
    assert_eq!(outcome.content_text, "hello mcp");
    assert!(!outcome.truncated);
    assert!(!outcome.is_error);
    handle.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn stdio_sees_only_the_allowed_environment() {
    let entry = stdio_entry(BTreeMap::from([("NOTES_DIR".into(), "/tmp/notes".into())]));
    let handle = connect(&entry).await.unwrap();
    let outcome = handle.call_tool("env", json!({})).await.unwrap();
    let text = outcome.content_text;
    assert!(
        text.contains("NOTES_DIR=/tmp/notes"),
        "the configured value is present: {text}"
    );
    assert!(text.contains("PATH="), "PATH is inherited: {text}");
    // `EDITOR` is set in this harness's environment and is not one of the three
    // allowed keys. A shell sets `PWD`/`SHLVL` for itself, so those prove
    // nothing; `EDITOR` is the host-leak sentinel.
    assert!(
        !text.contains("EDITOR="),
        "a host variable leaked into the child: {text}"
    );
    handle.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn stdio_a_crash_is_an_error_and_a_fresh_client_recovers() {
    let handle = connect(&stdio_entry(BTreeMap::new())).await.unwrap();
    let error = handle.call_tool("crash", json!({})).await.unwrap_err();
    assert!(error.reconnectable(), "{error:?}");
    assert_eq!(error.dispatch_code(), "mcp_server_failed");
    handle.shutdown().await;

    let handle = connect(&stdio_entry(BTreeMap::new())).await.unwrap();
    let outcome = handle
        .call_tool("echo", json!({"text": "after crash"}))
        .await
        .unwrap();
    assert_eq!(outcome.content_text, "after crash");
    handle.shutdown().await;
}

#[test]
fn a_tool_with_an_unusable_schema_is_disabled() {
    let result = serde_json::json!({
        "tools": [
            { "name": "ok", "description": "Fine.", "inputSchema": { "type": "object" } },
            { "name": "bad-schema", "inputSchema": "not an object" },
            { "name": "", "inputSchema": { "type": "object" } },
            { "name": "has\u{7}bell", "inputSchema": { "type": "object" } },
            { "name": "huge", "inputSchema": { "type": "object", "description": "x".repeat(70_000) } },
            { "inputSchema": { "type": "object" } }
        ]
    });
    let tools = parse_tools(&result).unwrap();
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].name, "ok");
    // A schema the client cannot parse is a disable, not an error that fails
    // the server.
    assert!(parse_tools(&serde_json::json!({})).is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn stdio_result_is_capped_with_a_marker() {
    let handle = connect(&stdio_entry(BTreeMap::new())).await.unwrap();
    let outcome = handle.call_tool("big", json!({})).await.unwrap();
    assert!(outcome.truncated);
    assert!(outcome.content_text.len() <= MAX_CONTENT_BYTES + 64);
    assert!(outcome.content_text.contains("truncated at 64 KiB"));
    handle.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn stdio_shutdown_reaps_the_child_and_its_group() {
    let directory = tempfile::tempdir().unwrap();
    let pid_file = directory.path().join("child.pid");
    let entry = stdio_entry(BTreeMap::from([(
        "CHILD_PID_FILE".into(),
        pid_file.to_string_lossy().into_owned(),
    )]));
    let handle = connect(&entry).await.unwrap();
    let leader = match &handle {
        ClientHandle::Stdio(client) => client.lock().await.pid(),
        ClientHandle::Http(_) => unreachable!(),
    };
    handle.call_tool("fork", json!({})).await.unwrap();
    // The background `sleep` is a member of the child's process group.
    let child_pid: i32 = std::fs::read_to_string(&pid_file)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    handle.shutdown().await;
    for pid in [leader as i32, child_pid] {
        // A process-group kill is asynchronous for the members other than the
        // leader; poll briefly for the reaped state.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            // SAFETY: signal 0 probes existence and delivers nothing.
            let alive = unsafe { libc::kill(pid, 0) } == 0;
            if !alive {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "process {pid} survived the process-group kill"
            );
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    }
}

/// A server that exits after spawning a child must not orphan it. This is the
/// real crash path: the leader is already reaped when the client notices, so the
/// group probe (not the leader) is what kills the background child.
#[tokio::test(flavor = "multi_thread")]
async fn a_crashed_server_is_dropped_without_orphaning_its_child() {
    let directory = tempfile::tempdir().unwrap();
    let pid_file = directory.path().join("child.pid");
    let entry = stdio_entry(BTreeMap::from([(
        "CHILD_PID_FILE".into(),
        pid_file.to_string_lossy().into_owned(),
    )]));
    let handle = connect(&entry).await.unwrap();
    let error = handle
        .call_tool("crash_child", json!({}))
        .await
        .unwrap_err();
    assert!(error.reconnectable(), "{error:?}");
    // The registry drops the handle on a transport failure; dropping it here is
    // the same path.
    drop(handle);
    let child_pid: i32 = std::fs::read_to_string(&pid_file)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        // SAFETY: signal 0 probes existence and delivers nothing.
        let alive = unsafe { libc::kill(child_pid, 0) } == 0;
        if !alive {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the crashed server's child {child_pid} survived the drop"
        );
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}

// ---------------------------------------------------------------------------
// HTTP fixture
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
enum HttpMode {
    Ok,
    ServerError,
    Redirect,
}

struct HttpFixture {
    url: String,
    headers: Arc<Mutex<Vec<String>>>,
}

async fn spawn_http(mode: HttpMode) -> HttpFixture {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let headers = Arc::new(Mutex::new(Vec::new()));
    let captured = headers.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let captured = captured.clone();
            tokio::spawn(async move {
                let mut buffer = Vec::new();
                let mut chunk = [0u8; 4096];
                let (header_end, content_length) = loop {
                    let read = match socket.read(&mut chunk).await {
                        Ok(0) | Err(_) => return,
                        Ok(read) => read,
                    };
                    buffer.extend_from_slice(&chunk[..read]);
                    if let Some(position) =
                        buffer.windows(4).position(|window| window == b"\r\n\r\n")
                    {
                        let head = String::from_utf8_lossy(&buffer[..position]).to_lowercase();
                        let length = head
                            .lines()
                            .find_map(|line| line.strip_prefix("content-length:"))
                            .and_then(|value| value.trim().parse::<usize>().ok())
                            .unwrap_or(0);
                        break (position + 4, length);
                    }
                    if buffer.len() > 64 * 1024 {
                        return;
                    }
                };
                while buffer.len() < header_end + content_length {
                    let read = match socket.read(&mut chunk).await {
                        Ok(0) | Err(_) => return,
                        Ok(read) => read,
                    };
                    buffer.extend_from_slice(&chunk[..read]);
                }
                let head = String::from_utf8_lossy(&buffer[..header_end - 4]).to_lowercase();
                captured.lock().await.push(head);
                let body = String::from_utf8_lossy(&buffer[header_end..]).to_string();
                let value: serde_json::Value =
                    serde_json::from_str(&body).unwrap_or(serde_json::Value::Null);
                let method = value
                    .get("method")
                    .and_then(|value| value.as_str())
                    .unwrap_or("");
                let id = value.get("id").and_then(|value| value.as_u64());
                match mode {
                    HttpMode::ServerError => {
                        let _ = socket
                            .write_all(
                                b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\n\r\n",
                            )
                            .await;
                    }
                    HttpMode::Redirect => {
                        let _ = socket
                            .write_all(
                                b"HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/elsewhere\r\nContent-Length: 0\r\n\r\n",
                            )
                            .await;
                    }
                    HttpMode::Ok => {
                        let (status, session, body) = match method {
                            "initialize" => (
                                "200 OK",
                                "Mcp-Session-Id: fixture-session\r\n",
                                json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "result": {
                                        "protocolVersion": "2026-07-28",
                                        "capabilities": { "tools": {} },
                                        "serverInfo": { "name": "http-fixture", "version": "0.0.1" }
                                    }
                                }),
                            ),
                            "notifications/initialized" => ("202 Accepted", "", json!(null)),
                            "tools/list" => (
                                "200 OK",
                                "",
                                json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "result": { "tools": [{
                                        "name": "lookup",
                                        "description": "Look something up.",
                                        "inputSchema": { "type": "object", "properties": { "q": { "type": "string" } } }
                                    }] }
                                }),
                            ),
                            "tools/call" => (
                                "200 OK",
                                "",
                                json!({
                                    "jsonrpc": "2.0",
                                    "id": id,
                                    "result": {
                                        "content": [{ "type": "text", "text": "http result" }],
                                        "isError": false
                                    }
                                }),
                            ),
                            _ => ("200 OK", "", json!(null)),
                        };
                        let body = body.to_string();
                        let response = format!(
                            "HTTP/1.1 {status}\r\n{session}Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                            body.len()
                        );
                        let _ = socket.write_all(response.as_bytes()).await;
                    }
                }
            });
        }
    });
    HttpFixture {
        url: format!("http://{address}/mcp"),
        headers,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn http_lists_and_calls_and_sends_the_auth_header() {
    let fixture = spawn_http(HttpMode::Ok).await;
    let handle = connect(&http_entry(fixture.url.clone())).await.unwrap();
    let tools = handle.list_tools().await.unwrap();
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].name, "lookup");
    let outcome = handle
        .call_tool("lookup", json!({"q": "notes"}))
        .await
        .unwrap();
    assert_eq!(outcome.content_text, "http result");
    let headers = fixture.headers.lock().await.clone();
    assert!(headers.len() >= 3, "initialize, initialized and tools/list");
    assert!(
        headers
            .iter()
            .all(|head| head.contains("authorization: bearer test-token")),
        "every request carries the configured header: {headers:?}"
    );
    assert!(
        headers
            .iter()
            .all(|head| head.contains("accept: application/json, text/event-stream")),
        "the streamable transport advertises both content types"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn http_500_is_a_server_failure() {
    let fixture = spawn_http(HttpMode::ServerError).await;
    let error = connect(&http_entry(fixture.url)).await.unwrap_err();
    assert_eq!(error, McpClientError::Http(500));
    assert_eq!(error.dispatch_code(), "mcp_server_failed");
    assert!(!error.message().contains("500"));
}

#[tokio::test(flavor = "multi_thread")]
async fn http_redirect_is_refused() {
    let fixture = spawn_http(HttpMode::Redirect).await;
    let error = connect(&http_entry(fixture.url)).await.unwrap_err();
    assert_eq!(error, McpClientError::Redirected);
    assert_eq!(error.dispatch_code(), "mcp_server_failed");
}
