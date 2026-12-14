//! H012: the two-node gate.
//!
//! Two content nodes and one router on loopback ports, against one shared
//! control plane. The gate is the plan's acceptance test, written as one
//! story rather than as separate assertions:
//!
//! * an account is served by the node it is placed on and by no other;
//! * a request that reaches the wrong node is refused before the account
//!   database is opened;
//! * an account moves with every file hash verified and its content is
//!   intact on the other node;
//! * a node that stops reporting makes its accounts unavailable while the
//!   other node keeps serving;
//! * restoring the bundle and placing the account again brings it back;
//! * a drained node accepts no new account and keeps the ones it holds.
//!
//! The content nodes are real HTTP servers, so the router reaches them over
//! a socket exactly as it would in an installation. The router itself is
//! driven in process, because it holds no state that a socket would add.

use std::{
    path::PathBuf,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use axum::{
    Json, Router,
    body::Body,
    http::{HeaderMap, Method, Request, StatusCode, header},
    response::Response,
    routing::{get as axum_get, post as axum_post},
};
use eggui_control::{Account, ControlStore};
use eggui_core::{GenerationEvent, GenerationEventKind};
use eggui_integrations::catalog::ConnectionInput;
use futures_util::{StreamExt, TryStreamExt, stream};
use tower::ServiceExt;

use crate::{
    AppState, account_move, accounts, app, hosting, node_agent, rate_limit, router, session_cache,
};

/// The password every account in the gate has.
const PASSWORD: &str = "correct horse battery staple";

/// The origin both nodes and the router admit.
///
/// A deployment behind one public endpoint has one public origin, and the
/// nodes are configured with it, so a request the router forwards still
/// carries an origin the node already trusts.
const PUBLIC_ORIGIN: &str = "https://public.example";

/// The public URL both nodes and the router are configured with.
const PUBLIC_URL: &str = "https://public.example";

/// One content node in the gate.
struct NodeHandle {
    /// The node's id.
    node_id: String,
    /// The address the router reaches the node on.
    endpoint: String,
    /// The node's own data directory.
    data_dir: PathBuf,
    /// The node's account registry.
    registry: Arc<accounts::registry::AccountRegistry>,
}

/// The whole gate: a control plane, two nodes and a router.
struct Gate {
    /// The control plane's directory.
    _control_dir: tempfile::TempDir,
    /// The first node's data directory.
    _node1_dir: tempfile::TempDir,
    /// The second node's data directory.
    _node2_dir: tempfile::TempDir,
    /// Where the bundle is written.
    work_dir: tempfile::TempDir,
    /// The shared control plane.
    control: Arc<ControlStore>,
    /// The first content node.
    node1: NodeHandle,
    /// The second content node.
    node2: NodeHandle,
    /// The router.
    gateway: Router,
    /// The HTTP client the gate uses to reach the nodes.
    client: reqwest::Client,
}

impl Gate {
    /// Build the cluster: a shared control plane, two content nodes and a
    /// router, with three accounts placed across the two nodes.
    async fn start() -> Gate {
        let control_dir = tempfile::tempdir().expect("a control directory");
        let node1_dir = tempfile::tempdir().expect("a node directory");
        let node2_dir = tempfile::tempdir().expect("a node directory");
        let work_dir = tempfile::tempdir().expect("a work directory");

        let control = Arc::new(
            ControlStore::open(control_dir.path().join("control.sqlite3"))
                .await
                .expect("the shared control plane opens"),
        );

        for (id, username) in [
            ("acct-a", "alice"),
            ("acct-b", "bob"),
            ("acct-c", "carol"),
            ("acct-d", "dave"),
        ] {
            control
                .insert_account(&account(id, username))
                .await
                .expect("the account is inserted");
        }

        let node1 = start_node(control.clone(), node1_dir.path().to_path_buf(), "node-1").await;
        let node2 = start_node(control.clone(), node2_dir.path().to_path_buf(), "node-2").await;

        let now = eggui_control::now_ms();
        control
            .place_account("acct-a", "node-1", None, now)
            .await
            .expect("account A is placed on node one");
        control
            .place_account("acct-b", "node-1", None, now)
            .await
            .expect("account B is placed on node one");
        control
            .place_account("acct-c", "node-2", None, now)
            .await
            .expect("account C is placed on node two");

        let gateway = build_gateway(control.clone());

        Gate {
            _control_dir: control_dir,
            _node1_dir: node1_dir,
            _node2_dir: node2_dir,
            work_dir,
            control,
            node1,
            node2,
            gateway,
            client: reqwest::Client::new(),
        }
    }

    /// Send a request to the router and read the whole answer.
    async fn call_gateway(
        &self,
        method: Method,
        path: &str,
        cookie: &str,
        body: Option<Vec<u8>>,
    ) -> (StatusCode, HeaderMap, Vec<u8>) {
        // The node asks a state-changing request to say it is JSON, so the
        // header is on every request the gate makes.
        self.call_gateway_raw(method, path, cookie, "application/json", None, body)
            .await
    }

    /// Send a request to the router with an explicit content type and an
    /// optional attachment filename, then read the whole answer.
    async fn call_gateway_raw(
        &self,
        method: Method,
        path: &str,
        cookie: &str,
        content_type: &str,
        filename: Option<&str>,
        body: Option<Vec<u8>>,
    ) -> (StatusCode, HeaderMap, Vec<u8>) {
        let mut builder = Request::builder()
            .method(method)
            .uri(path)
            .header(header::COOKIE, cookie)
            .header(header::ORIGIN, PUBLIC_ORIGIN)
            .header(header::CONTENT_TYPE, content_type);
        if let Some(filename) = filename {
            builder = builder.header("x-eggui-filename", filename);
        }
        let request = builder
            .body(body.map(Body::from).unwrap_or_else(Body::empty))
            .expect("the request is well formed");
        let response = self
            .gateway
            .clone()
            .oneshot(request)
            .await
            .expect("the router answers");
        let status = response.status();
        let headers = response.headers().clone();
        let body = axum::body::to_bytes(response.into_body(), 4 << 20)
            .await
            .expect("the router's body is readable");
        (status, headers, body.to_vec())
    }

    /// Send a GET to the router and return the response with its body still
    /// streaming, so the caller can read frames as they arrive and drop the
    /// stream to disconnect.
    async fn open_gateway_stream(&self, path: &str, cookie: &str) -> Response {
        let request = Request::builder()
            .method(Method::GET)
            .uri(path)
            .header(header::COOKIE, cookie)
            .header(header::ORIGIN, PUBLIC_ORIGIN)
            .header(header::ACCEPT, "text/event-stream")
            .body(Body::empty())
            .expect("the streaming request is well formed");
        self.gateway
            .clone()
            .oneshot(request)
            .await
            .expect("the router answers the streaming request")
    }

    /// Create a conversation for the logged-in account through the router.
    async fn create_conversation(&self, cookie: &str) -> String {
        let (status, _, body) = self
            .call_gateway(Method::POST, "/api/v1/conversations", cookie, None)
            .await;
        assert_eq!(
            status,
            StatusCode::CREATED,
            "the conversation was not created: {}",
            String::from_utf8_lossy(&body)
        );
        let created =
            serde_json::from_slice::<serde_json::Value>(&body).expect("the answer is JSON");
        created
            .get("id")
            .and_then(|id| id.as_str())
            .expect("the conversation has an id")
            .to_owned()
    }

    /// Start a run through the router and return its id.
    async fn start_run(&self, cookie: &str, conversation_id: &str, connection_id: &str) -> String {
        let body = serde_json::json!({
            "user_content": "hello",
            "model_connection_id": connection_id,
            "model_id": "fixture-model",
        });
        let (status, _, body) = self
            .call_gateway(
                Method::POST,
                &format!("/api/v1/conversations/{conversation_id}/runs"),
                cookie,
                Some(serde_json::to_vec(&body).expect("the run body is JSON")),
            )
            .await;
        assert_eq!(
            status,
            StatusCode::ACCEPTED,
            "the run did not start: {}",
            String::from_utf8_lossy(&body)
        );
        let started =
            serde_json::from_slice::<serde_json::Value>(&body).expect("the run answer is JSON");
        started
            .get("id")
            .and_then(|id| id.as_str())
            .expect("the run has an id")
            .to_owned()
    }

    /// Read one run through the router.
    async fn run_snapshot(&self, cookie: &str, run_id: &str) -> serde_json::Value {
        let (status, _, body) = self
            .call_gateway(Method::GET, &format!("/api/v1/runs/{run_id}"), cookie, None)
            .await;
        assert_eq!(
            status,
            StatusCode::OK,
            "the run was not readable: {}",
            String::from_utf8_lossy(&body)
        );
        serde_json::from_slice(&body).expect("the run answer is JSON")
    }

    /// Poll a run through the router until it reaches a terminal state.
    async fn wait_for_run_terminal(
        &self,
        cookie: &str,
        run_id: &str,
        timeout: Duration,
    ) -> serde_json::Value {
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            let run = self.run_snapshot(cookie, run_id).await;
            let status = run
                .get("status")
                .and_then(|value| value.as_str())
                .unwrap_or_default();
            if matches!(status, "completed" | "cancelled" | "failed" | "interrupted") {
                return run;
            }
            if tokio::time::Instant::now() >= deadline {
                panic!("the run did not reach a terminal state within {timeout:?}: {run}");
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// Probe whether an account's shared SSE stream lease is free by taking
    /// the only slot and releasing the probe.
    async fn account_stream_lease_free(&self, account_id: &str) -> bool {
        let now = eggui_control::now_ms();
        let acquired = self
            .control
            .acquire_stream_lease(account_id, "gate-lease-probe", 1, now + 30_000, now)
            .await
            .expect("the control plane answers the lease probe");
        if acquired {
            self.control
                .release_stream_lease(account_id, "gate-lease-probe")
                .await
                .expect("the probe lease is released");
        }
        acquired
    }

    /// Wait until the account's shared SSE stream lease has been released.
    async fn wait_for_stream_lease_release(&self, account_id: &str, timeout: Duration) {
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            if self.account_stream_lease_free(account_id).await {
                return;
            }
            if tokio::time::Instant::now() >= deadline {
                panic!("the account's SSE stream lease was not released within {timeout:?}");
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }

    /// Add a mock provider connection to one account's runtime.
    async fn add_mock_provider(
        &self,
        node: &NodeHandle,
        account_id: &str,
        base_url: String,
    ) -> String {
        let runtime = node
            .registry
            .runtime(account_id)
            .await
            .expect("the account runtime opens");
        let connection = runtime
            .providers
            .create(ConnectionInput {
                name: "Gate streaming provider".into(),
                base_url,
                models_url: None,
                api_key_env: None,
                api_key: None,
                clear_credentials: false,
                clear_models_url: false,
                send_opencode_session: None,
            })
            .await
            .expect("the mock provider connection is created");
        connection.id
    }

    /// Send a request straight to one content node.
    async fn call_node(
        &self,
        node: &NodeHandle,
        method: Method,
        path: &str,
        cookie: &str,
        body: Option<Vec<u8>>,
    ) -> (StatusCode, HeaderMap, Vec<u8>) {
        let url = format!("{}{path}", node.endpoint);
        let request = self
            .client
            .request(method, &url)
            .header(header::COOKIE, cookie)
            .header(header::ORIGIN, PUBLIC_ORIGIN)
            .header(header::CONTENT_TYPE, "application/json")
            .body(body.unwrap_or_default());
        let response = request.send().await.expect("the node answers");
        let status = response.status();
        let headers = response.headers().clone();
        let body = response.bytes().await.expect("the node's body is readable");
        (status, headers, body.to_vec())
    }

    /// Log in through the router and return the session cookie.
    async fn login_through_router(&self, username: &str) -> String {
        let body = serde_json::json!({"username": username, "password": PASSWORD});
        let (status, headers, body) = self
            .call_gateway(
                Method::POST,
                "/api/v1/auth/login",
                "",
                Some(serde_json::to_vec(&body).expect("the login body is JSON")),
            )
            .await;
        assert_eq!(
            status,
            StatusCode::OK,
            "the login through the router failed: {}",
            String::from_utf8_lossy(&body)
        );
        session_cookie(&headers).expect("the login sets a session cookie")
    }

    /// Log in against one node and return the session cookie.
    async fn login_on_node(&self, node: &NodeHandle, username: &str) -> String {
        let body = serde_json::json!({"username": username, "password": PASSWORD});
        let (status, headers, body) = self
            .call_node(
                node,
                Method::POST,
                "/api/v1/auth/login",
                "",
                Some(serde_json::to_vec(&body).expect("the login body is JSON")),
            )
            .await;
        assert_eq!(
            status,
            StatusCode::OK,
            "the login against {} failed: {}",
            node.node_id,
            String::from_utf8_lossy(&body)
        );
        session_cookie(&headers).expect("the login sets a session cookie")
    }
}

/// Build one account for the gate.
fn account(id: &str, username: &str) -> Account {
    let now = eggui_control::now_ms();
    Account {
        id: id.to_owned(),
        username: username.to_owned(),
        display_name: username.to_owned(),
        password_hash: eggui_control::password::hash_password(PASSWORD)
            .expect("the password hashes"),
        role: "admin".into(),
        role_id: "admin".into(),
        state: "active".into(),
        data_root: String::new(),
        disabled_at_ms: None,
        must_change_password: false,
        created_at_ms: now,
        updated_at_ms: now,
        last_login_at_ms: None,
    }
}

/// Start one content node and register it in the shared control plane.
async fn start_node(control: Arc<ControlStore>, data_dir: PathBuf, node_id: &str) -> NodeHandle {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("the node binds a loopback port");
    let address = listener
        .local_addr()
        .expect("the node knows its own address");
    let endpoint = format!("http://{address}");

    // The node serves its own local account before a session arrives. The
    // accounts a session names are opened through the registry, under the
    // node's data directory.
    let local_id = format!("{node_id}-local");
    let local_paths = accounts::paths::AccountPaths::new(&data_dir, &local_id)
        .expect("the local account path is valid");
    let runtime = accounts::AccountRuntime::open(&local_id, local_paths, control.clone())
        .await
        .expect("the local account runtime opens");

    let registry = Arc::new(accounts::registry::AccountRegistry::new(
        control.clone(),
        data_dir.clone(),
    ));
    let mut state = AppState::for_account(address.to_string(), &runtime, control.clone())
        .attach_hosting(hosting::PublicConfig {
            bind: address,
            public_url: Some(PUBLIC_URL.to_owned()),
            trust_proxy: None,
        })
        .expect("the node's hosting configuration is valid");
    state.auth.accounts = Some(registry.clone());
    // The crate's own test build does not enforce the session by default,
    // because most unit tests drive the routes without one. The gate is
    // about the session and the ownership check, so it enforces them.
    state.auth.enforce = true;
    // A content node refuses a request for an account it does not own, and
    // it refuses it before the account database is opened.
    state.auth.placement = Some(Arc::new(node_agent::PlacementGuard::new(
        control.clone(),
        node_id,
    )));

    control
        .register_node(&eggui_control::Node {
            node_id: node_id.to_owned(),
            endpoint: endpoint.clone(),
            node_role: "content".into(),
            generation: 1,
            capacity_runtimes: accounts::registry::MAX_OPEN_ACCOUNTS as i64,
            capacity_streams: 64,
            open_runtimes: 0,
            active_streams: 0,
            state: "ready".into(),
            heartbeat_at_ms: eggui_control::now_ms(),
            release: "h012-gate".into(),
        })
        .await
        .expect("the node registers itself");

    let application = app(state);
    tokio::spawn(async move {
        let _ = axum::serve(listener, application).await;
    });

    // The gate never binds a public interface. Both content nodes listen
    // on loopback, so a test run cannot expose a port by accident.
    assert!(
        address.ip().is_loopback(),
        "the gate's content node must listen on loopback"
    );

    NodeHandle {
        node_id: node_id.to_owned(),
        endpoint,
        data_dir,
        registry,
    }
}

/// Build the router over the shared control plane.
///
/// The placement cache is off, so the gate sees a placement change the
/// moment the control plane records it, and the heartbeat window is short,
/// so a node that stops reporting is seen at once.
fn build_gateway(control: Arc<ControlStore>) -> Router {
    let hosting_config = hosting::PublicConfig {
        bind: "127.0.0.1:0".parse().expect("a loopback address"),
        public_url: Some(PUBLIC_URL.to_owned()),
        trust_proxy: None,
    };
    let host_allowlist = Arc::new(
        hosting::HostOriginAllowlist::from_config(&hosting_config)
            .expect("the router's hosting configuration is valid"),
    );
    let sessions = Arc::new(session_cache::SessionCache::new(control.clone()));
    let shared_limits = Arc::new(rate_limit::SharedLimits::new(
        (*control).clone(),
        "router",
        rate_limit::RateLimiter::new(),
    ));
    let mut state = router::RouterState::new(
        control,
        sessions,
        Arc::new(hosting_config),
        host_allowlist,
        shared_limits,
    );
    state.placement_ttl_ms = 0;
    // The plan's window is sixty seconds. The gate stops node two by making
    // its heartbeat two minutes old, which is outside the window, and leaves
    // node one's heartbeat inside it.
    state.heartbeat_grace_ms = 60_000;
    router::router(state)
}

/// Read the session cookie out of a login answer.
fn session_cookie(headers: &HeaderMap) -> Option<String> {
    for value in headers.get_all(header::SET_COOKIE) {
        let value = value.to_str().ok()?;
        let Some((name, rest)) = value.split_once('=') else {
            continue;
        };
        if name.trim() == crate::auth::SESSION_COOKIE {
            let token = rest.split(';').next().unwrap_or_default().trim();
            if !token.is_empty() {
                return Some(format!("{}={token}", crate::auth::SESSION_COOKIE));
            }
        }
    }
    None
}

/// The named error code in an error body.
///
/// A content node answers with the flat API error shape and the router
/// answers with a nested one, so both are read here.
fn error_code(body: &[u8]) -> String {
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(body) else {
        return String::new();
    };
    value
        .get("code")
        .and_then(|code| code.as_str())
        .or_else(|| {
            value
                .get("error")
                .and_then(|error| error.get("code"))
                .and_then(|code| code.as_str())
        })
        .unwrap_or_default()
        .to_owned()
}

/// The mock provider the SSE and drain gates drive. It emits one text delta
/// immediately and holds the final chunk until the test releases it.
#[derive(Clone)]
struct StreamingMockProvider {
    release: Arc<tokio::sync::Notify>,
    calls: Arc<AtomicUsize>,
}

async fn streaming_mock_models() -> Json<serde_json::Value> {
    Json(serde_json::json!({"data":[{"id":"fixture-model","owned_by":"eggui-test"}]}))
}

async fn streaming_mock_chat(
    axum::extract::State(provider): axum::extract::State<StreamingMockProvider>,
) -> Response {
    provider.calls.fetch_add(1, Ordering::SeqCst);
    let release = provider.release.clone();
    let chunks = stream::unfold((0_u8, release), |(step, release)| async move {
        match step {
            0 => Some((
                Ok::<_, std::convert::Infallible>(bytes::Bytes::from_static(
                    b"data: {\"choices\":[{\"delta\":{\"content\":\"streamed first chunk\"},\"finish_reason\":null}]}\n\n",
                )),
                (1, release),
            )),
            1 => {
                release.notified().await;
                Some((
                    Ok(bytes::Bytes::from_static(
                        b"data: {\"choices\":[{\"delta\":{\"content\":\" and final chunk\"},\"finish_reason\":\"stop\"}]}\n\n",
                    )),
                    (2, release),
                ))
            }
            2 => Some((
                Ok(bytes::Bytes::from_static(b"data: [DONE]\n\n")),
                (3, release),
            )),
            _ => None,
        }
    });
    Response::builder()
        .header(header::CONTENT_TYPE, "text/event-stream")
        .body(Body::from_stream(chunks))
        .expect("the streaming mock provider response is valid")
}

/// A running mock provider on loopback.
struct StreamingProvider {
    base_url: String,
    release: Arc<tokio::sync::Notify>,
    calls: Arc<AtomicUsize>,
    task: tokio::task::JoinHandle<()>,
}

impl StreamingProvider {
    async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("the mock provider binds a loopback port");
        let address = listener
            .local_addr()
            .expect("the mock provider knows its address");
        let release = Arc::new(tokio::sync::Notify::new());
        let calls = Arc::new(AtomicUsize::new(0));
        let provider = StreamingMockProvider {
            release: release.clone(),
            calls: calls.clone(),
        };
        let application = Router::new()
            .route("/v1/models", axum_get(streaming_mock_models))
            .route("/v1/chat/completions", axum_post(streaming_mock_chat))
            .with_state(provider);
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, application).await;
        });
        Self {
            base_url: format!("http://{address}/v1"),
            release,
            calls,
            task,
        }
    }

    fn release_second_chunk(&self) {
        self.release.notify_one();
    }
}

impl Drop for StreamingProvider {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// One incremental reader over an SSE response body.
struct SseReader {
    stream: Pin<Box<dyn futures_util::Stream<Item = Result<bytes::Bytes, ()>> + Send>>,
    buffer: String,
    ended: bool,
}

enum SseNext {
    Event(Box<GenerationEvent>),
    Closed,
    Timeout,
}

impl SseReader {
    fn new(body: Body) -> Self {
        let stream = body.into_data_stream().map_err(|_| ());
        Self {
            stream: Box::pin(stream),
            buffer: String::new(),
            ended: false,
        }
    }

    async fn next(&mut self, timeout: Duration) -> SseNext {
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            if let Some(event) = self.take_complete_event() {
                return SseNext::Event(Box::new(event));
            }
            if self.ended {
                return SseNext::Closed;
            }
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining.is_zero() {
                return SseNext::Timeout;
            }
            match tokio::time::timeout(remaining, self.stream.next()).await {
                Ok(Some(Ok(chunk))) => {
                    self.buffer.push_str(&String::from_utf8_lossy(&chunk));
                }
                Ok(Some(Err(()))) | Ok(None) => {
                    self.ended = true;
                }
                Err(_) => return SseNext::Timeout,
            }
        }
    }

    fn take_complete_event(&mut self) -> Option<GenerationEvent> {
        loop {
            let index = self.buffer.find("\n\n")?;
            let frame: String = self.buffer.drain(..index + 2).collect();
            let data = frame
                .lines()
                .filter_map(|line| line.strip_prefix("data: "))
                .collect::<Vec<_>>()
                .join("\n");
            if data.trim().is_empty() {
                continue;
            }
            if let Ok(event) = serde_json::from_str::<GenerationEvent>(&data) {
                return Some(event);
            }
        }
    }
}

fn is_terminal_generation_event(event: &GenerationEventKind) -> bool {
    matches!(
        event,
        GenerationEventKind::Completed { .. }
            | GenerationEventKind::Cancelled
            | GenerationEventKind::Failed { .. }
            | GenerationEventKind::Interrupted
    )
}

async fn next_text_delta(sse: &mut SseReader, needle: &str, timeout: Duration) -> GenerationEvent {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            panic!("timed out waiting for the SSE text delta containing {needle:?}");
        }
        match sse.next(remaining).await {
            SseNext::Event(event) => {
                let event = *event;
                if let GenerationEventKind::TextDelta { text } = &event.event
                    && text.contains(needle)
                {
                    return event;
                }
            }
            SseNext::Closed => {
                panic!("the SSE stream closed before the text delta containing {needle:?}")
            }
            SseNext::Timeout => {
                panic!("timed out waiting for the SSE text delta containing {needle:?}")
            }
        }
    }
}

async fn next_terminal_event(sse: &mut SseReader, timeout: Duration) -> GenerationEvent {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            panic!("timed out waiting for the SSE terminal event");
        }
        match sse.next(remaining).await {
            SseNext::Event(event) if is_terminal_generation_event(&event.event) => return *event,
            SseNext::Event(_) => {}
            SseNext::Closed => panic!("the SSE stream closed without a terminal event"),
            SseNext::Timeout => panic!("timed out waiting for the SSE terminal event"),
        }
    }
}

async fn expect_sse_closed(sse: &mut SseReader, timeout: Duration) {
    match sse.next(timeout).await {
        SseNext::Closed => {}
        SseNext::Event(event) => {
            panic!("unexpected SSE event after the terminal event: {event:?}")
        }
        SseNext::Timeout => panic!("the SSE stream stayed open after the terminal event"),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_content_nodes_serve_disjoint_accounts_behind_one_router() {
    let gate = Gate::start().await;

    // The login goes through the router, which resolves the account and
    // forwards to the node that owns it.
    let alice = gate.login_through_router("alice").await;
    assert!(!alice.is_empty());

    // The conversation is created on account A, which lives on node one.
    let (status, _, body) = gate
        .call_gateway(Method::POST, "/api/v1/conversations", &alice, None)
        .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "the conversation was not created: {}",
        String::from_utf8_lossy(&body)
    );
    let created = serde_json::from_slice::<serde_json::Value>(&body).expect("the answer is JSON");
    let conversation_id = created
        .get("id")
        .and_then(|id| id.as_str())
        .expect("the conversation has an id")
        .to_owned();

    // The router reads it back from node one.
    let (status, _, body) = gate
        .call_gateway(Method::GET, "/api/v1/conversations", &alice, None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        String::from_utf8_lossy(&body).contains(&conversation_id),
        "the conversation is not in the list the router served"
    );

    // Seed the rest of account A's content on node one: a local attachment,
    // a memory row and a bot. The move has to carry all of it.
    let attachment_bytes = b"attachment bytes survive the move\n".to_vec();
    let (status, _, body) = gate
        .call_gateway_raw(
            Method::POST,
            "/api/v1/attachments",
            &alice,
            "text/plain",
            Some("move-me.txt"),
            Some(attachment_bytes.clone()),
        )
        .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "the attachment was not stored: {}",
        String::from_utf8_lossy(&body)
    );
    let attachment =
        serde_json::from_slice::<serde_json::Value>(&body).expect("the attachment answer is JSON");
    let attachment_id = attachment["id"]
        .as_str()
        .expect("the attachment has an id")
        .to_owned();
    assert_eq!(attachment["name"], "move-me.txt");

    let memory_input = serde_json::json!({
        "scope": "global",
        "kind": "preference",
        "title": "Move memory",
        "content": "Memory content survives the move",
        "retrieval_keys": "move memory",
        "importance": 4,
    });
    let (status, _, body) = gate
        .call_gateway(
            Method::POST,
            "/api/v1/memories",
            &alice,
            Some(serde_json::to_vec(&memory_input).expect("the memory body is JSON")),
        )
        .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "the memory was not stored: {}",
        String::from_utf8_lossy(&body)
    );
    let memory =
        serde_json::from_slice::<serde_json::Value>(&body).expect("the memory answer is JSON");
    let memory_id = memory["id"]
        .as_str()
        .expect("the memory has an id")
        .to_owned();

    let bot_input = serde_json::json!({"name": "Move Bot"});
    let (status, _, body) = gate
        .call_gateway(
            Method::POST,
            "/api/v1/bots",
            &alice,
            Some(serde_json::to_vec(&bot_input).expect("the bot body is JSON")),
        )
        .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "the bot was not stored: {}",
        String::from_utf8_lossy(&body)
    );
    let bot = serde_json::from_slice::<serde_json::Value>(&body).expect("the bot answer is JSON");
    let bot_id = bot["id"].as_str().expect("the bot has an id").to_owned();
    assert_eq!(bot["name"], "Move Bot");

    // The move. The export quiesces the account first, so the router
    // refuses it while its bytes are in flight.
    let now = eggui_control::now_ms();
    let current = gate
        .control
        .placement_for("acct-a")
        .await
        .expect("the control plane answers")
        .expect("account A is placed");
    assert_eq!(current.node_id, "node-1");
    assert!(
        gate.control
            .begin_move("acct-a", "node-1", "node-2", now)
            .await
            .expect("the move begins")
    );
    let (status, headers, body) = gate
        .call_gateway(Method::GET, "/api/v1/conversations", &alice, None)
        .await;
    assert_eq!(
        status,
        StatusCode::SERVICE_UNAVAILABLE,
        "a moving account must not be served: {}",
        String::from_utf8_lossy(&body)
    );
    assert_eq!(error_code(&body), "account_moving");
    assert!(
        headers.get(header::RETRY_AFTER).is_some(),
        "a moving account answers with a retry hint"
    );

    // The bundle carries every file with its hash.
    let bundle = gate.work_dir.path().join("acct-a.bundle");
    let exported =
        account_move::export_account(&gate.control, &gate.node1.data_dir, "acct-a", &bundle)
            .await
            .expect("the export succeeds");
    assert!(exported.files > 0, "the bundle carries files");
    assert!(exported.bytes > 0, "the bundle carries bytes");
    assert_eq!(exported.bundle_sha256.len(), 64);

    // The target verifies every hash before it writes anything.
    let imported = account_move::import_account(
        &bundle,
        &gate.node2.data_dir,
        "acct-a",
        account_move::ImportAttachmentVerification::Unavailable,
    )
    .await
    .expect("the import verifies every hash");
    assert_eq!(imported.files, exported.files);
    assert_eq!(imported.account_id, "acct-a");

    // The placement moves, and the generation moves with it.
    let placement =
        account_move::place_account(&gate.control, "acct-a", "node-2", Some(current.generation))
            .await
            .expect("the account is placed on node two");
    assert_eq!(placement.node_id, "node-2");
    assert_eq!(placement.generation, current.generation + 1);
    assert!(
        gate.control
            .complete_move("acct-a", now)
            .await
            .expect("the move is verified")
    );

    // The conversation is on node two now, and the router follows the
    // placement without being told.
    let (status, _, body) = gate
        .call_gateway(Method::GET, "/api/v1/conversations", &alice, None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        String::from_utf8_lossy(&body).contains(&conversation_id),
        "the conversation did not survive the move"
    );
    let runtime = gate
        .node2
        .registry
        .runtime("acct-a")
        .await
        .expect("node two holds account A");
    let conversations = runtime
        .store
        .list_conversations_filtered(50, 0, false)
        .await
        .expect("the conversations are readable");
    assert!(
        conversations
            .iter()
            .any(|conversation| conversation.id == conversation_id),
        "the conversation is not in node two's store"
    );

    // The attachment bytes, memory and bot moved with the account and are
    // readable through the router after the placement changed.
    let (status, _, body) = gate
        .call_gateway(
            Method::GET,
            &format!("/api/v1/attachments/{attachment_id}"),
            &alice,
            None,
        )
        .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "the attachment did not survive the move: {}",
        String::from_utf8_lossy(&body)
    );
    assert_eq!(
        body, attachment_bytes,
        "the attachment bytes changed across the move"
    );

    let (status, _, body) = gate
        .call_gateway(Method::GET, "/api/v1/memories", &alice, None)
        .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "the memories are not readable: {}",
        String::from_utf8_lossy(&body)
    );
    let memories =
        serde_json::from_slice::<serde_json::Value>(&body).expect("the memories answer is JSON");
    let memory_list = memories.as_array().expect("the memory list is an array");
    assert!(
        memory_list.iter().any(|item| {
            item["id"].as_str() == Some(memory_id.as_str())
                && item["title"].as_str() == Some("Move memory")
                && item["content"].as_str() == Some("Memory content survives the move")
        }),
        "the memory did not survive the move: {memories}"
    );

    let (status, _, body) = gate
        .call_gateway(Method::GET, "/api/v1/bots", &alice, None)
        .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "the bots are not readable: {}",
        String::from_utf8_lossy(&body)
    );
    let bots = serde_json::from_slice::<serde_json::Value>(&body).expect("the bots answer is JSON");
    let bot_list = bots.as_array().expect("the bot list is an array");
    assert!(
        bot_list
            .iter()
            .any(|item| item["id"].as_str() == Some(bot_id.as_str())
                && item["name"].as_str() == Some("Move Bot")),
        "the bot did not survive the move: {bots}"
    );

    // Node two's own store and attachment directory hold all four.
    let (_, stored_bytes) = runtime
        .attachments
        .get(&attachment_id)
        .await
        .expect("node two holds the attachment bytes");
    assert_eq!(
        stored_bytes, attachment_bytes,
        "node two's attachment bytes differ"
    );
    let memories_in_store = runtime
        .store
        .list_memories(eggui_store::MemoryQuery {
            scope: Some("global".into()),
            ..Default::default()
        })
        .await
        .expect("node two lists memories");
    assert!(
        memories_in_store.iter().any(|item| item.id == memory_id),
        "the memory is not in node two's store"
    );
    let bots_in_store = runtime
        .store
        .list_bots()
        .await
        .expect("node two lists bots");
    assert!(
        bots_in_store
            .iter()
            .any(|item| item.id == bot_id && item.name == "Move Bot"),
        "the bot is not in node two's store"
    );

    // A request for an account that lives on node two, sent to node one,
    // is refused before node one opens the account database.
    let carol = gate.login_on_node(&gate.node1, "carol").await;
    let (status, _, body) = gate
        .call_node(
            &gate.node1,
            Method::GET,
            "/api/v1/conversations",
            &carol,
            None,
        )
        .await;
    assert_eq!(
        status,
        StatusCode::CONFLICT,
        "the wrong node must refuse the account: {}",
        String::from_utf8_lossy(&body)
    );
    assert_eq!(error_code(&body), "wrong_node");
    assert!(
        !gate.node1.data_dir.join("accounts").join("acct-c").exists(),
        "the refused request opened the account database on the wrong node"
    );

    // Node two stops reporting. Its accounts are unavailable and the other
    // node keeps serving.
    let stale = eggui_control::now_ms() - 120_000;
    assert!(
        gate.control
            .heartbeat_node("node-2", stale, 0, 0)
            .await
            .expect("the heartbeat is written")
    );
    let (status, _, body) = gate
        .call_gateway(Method::GET, "/api/v1/conversations", &alice, None)
        .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(error_code(&body), "account_unavailable");

    // Node one reports in, so the difference is the stopped node and
    // not the clock.
    assert!(
        gate.control
            .heartbeat_node("node-1", eggui_control::now_ms(), 0, 0)
            .await
            .expect("the heartbeat is written")
    );
    let bob = gate.login_through_router("bob").await;
    let (status, _, body) = gate
        .call_gateway(Method::GET, "/api/v1/conversations", &bob, None)
        .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "the other node must be unaffected: {}",
        String::from_utf8_lossy(&body)
    );

    // The node comes back, and the account is restored from the bundle.
    std::fs::remove_dir_all(gate.node2.data_dir.join("accounts").join("acct-a"))
        .expect("the lost account directory is removed");
    let restored = account_move::import_account(
        &bundle,
        &gate.node2.data_dir,
        "acct-a",
        account_move::ImportAttachmentVerification::Unavailable,
    )
    .await
    .expect("the restore verifies every hash");
    assert_eq!(restored.files, exported.files);
    assert!(
        gate.control
            .heartbeat_node("node-2", eggui_control::now_ms(), 0, 0)
            .await
            .expect("the node reports in again")
    );
    let placed = gate
        .control
        .placement_for("acct-a")
        .await
        .expect("the control plane answers")
        .expect("account A is still placed");
    let placement =
        account_move::place_account(&gate.control, "acct-a", "node-2", Some(placed.generation))
            .await
            .expect("the restored account is placed again");
    assert_eq!(placement.node_id, "node-2");
    let (status, _, body) = gate
        .call_gateway(Method::GET, "/api/v1/conversations", &alice, None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        String::from_utf8_lossy(&body).contains(&conversation_id),
        "the restored account did not come back"
    );

    // A drained node accepts no new account and keeps the ones it holds.
    let (status, _, body) = gate
        .call_node(
            &gate.node1,
            Method::POST,
            "/api/v1/admin/nodes/node-1/drain",
            &bob,
            None,
        )
        .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "the drain failed: {}",
        String::from_utf8_lossy(&body)
    );
    let drained = serde_json::from_slice::<serde_json::Value>(&body).expect("the answer is JSON");
    let needing_move = drained
        .get("accounts_needing_move")
        .and_then(|value| value.as_array())
        .expect("the drain reports the accounts that need moving");
    assert!(
        needing_move.iter().any(|value| value == "acct-b"),
        "the drain did not report the account the node holds"
    );
    let kept = gate
        .control
        .placement_for("acct-b")
        .await
        .expect("the control plane answers")
        .expect("account B is placed");
    assert_eq!(kept.node_id, "node-1");
    let refused = gate
        .control
        .place_account("acct-d", "node-1", None, eggui_control::now_ms())
        .await;
    assert!(refused.is_err(), "a drained node accepted a new account");
    assert!(refused.unwrap_err().0.contains("placement_node_not_ready"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_streamed_run_cancels_through_the_router_and_releases_its_stream_lease() {
    let gate = Gate::start().await;
    let alice = gate.login_through_router("alice").await;

    let provider = StreamingProvider::start().await;
    let connection_id = gate
        .add_mock_provider(&gate.node1, "acct-a", provider.base_url.clone())
        .await;

    let conversation_id = gate.create_conversation(&alice).await;
    let run_id = gate
        .start_run(&alice, &conversation_id, &connection_id)
        .await;

    // Open a real SSE stream through the router and read the first text delta
    // while the provider is still withholding its final chunk. A buffered
    // proxy would never deliver this frame before the run finishes.
    let response = gate
        .open_gateway_stream(&format!("/api/v1/runs/{run_id}/events?after=0"), &alice)
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some("text/event-stream"),
        "the router must pass the SSE content type through"
    );
    let mut first_stream = SseReader::new(response.into_body());
    let first_delta = next_text_delta(
        &mut first_stream,
        "streamed first chunk",
        Duration::from_secs(5),
    )
    .await;
    assert_eq!(first_delta.run_id, run_id);
    assert!(
        provider.calls.load(Ordering::SeqCst) >= 1,
        "the node must have reached the provider"
    );

    // Streaming happened before completion: the run is still in flight while
    // the provider holds its second chunk.
    let snapshot = gate.run_snapshot(&alice, &run_id).await;
    let status = snapshot["status"].as_str().unwrap_or_default();
    assert!(
        matches!(status, "queued" | "streaming"),
        "the run must still be in flight while the first chunk streams: {snapshot}"
    );
    assert!(
        !gate.account_stream_lease_free("acct-a").await,
        "the open SSE stream must hold the account's shared stream lease"
    );

    // Disconnect the client mid-stream. The node must observe the disconnect
    // and release the stream lease while the run itself keeps going.
    drop(first_stream);
    gate.wait_for_stream_lease_release("acct-a", Duration::from_secs(3))
        .await;
    let snapshot = gate.run_snapshot(&alice, &run_id).await;
    assert!(
        matches!(snapshot["status"].as_str(), Some("queued" | "streaming")),
        "disconnecting the SSE stream must not cancel the run: {snapshot}"
    );

    // Reconnect (a client resumes via replay) and cancel through the router
    // while the stream is open. Cancellation must reach the node's run, append
    // the cancelled terminal event, close the stream and release the lease.
    let response = gate
        .open_gateway_stream(&format!("/api/v1/runs/{run_id}/events?after=0"), &alice)
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let mut second_stream = SseReader::new(response.into_body());
    let _ = next_text_delta(
        &mut second_stream,
        "streamed first chunk",
        Duration::from_secs(5),
    )
    .await;
    assert!(
        !gate.account_stream_lease_free("acct-a").await,
        "the reconnected SSE stream must hold the account's stream lease"
    );

    let (status, _, body) = gate
        .call_gateway(
            Method::POST,
            &format!("/api/v1/runs/{run_id}/cancel"),
            &alice,
            None,
        )
        .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "the cancel through the router failed: {}",
        String::from_utf8_lossy(&body)
    );
    let cancelled =
        serde_json::from_slice::<serde_json::Value>(&body).expect("the cancel answer is JSON");
    assert_eq!(
        cancelled["status"], "cancelled",
        "the cancel answer must report the cancelled run: {cancelled}"
    );

    let terminal = next_terminal_event(&mut second_stream, Duration::from_secs(5)).await;
    assert!(
        matches!(terminal.event, GenerationEventKind::Cancelled),
        "the SSE stream must end with the cancelled event: {terminal:?}"
    );
    expect_sse_closed(&mut second_stream, Duration::from_secs(3)).await;

    let run = gate
        .wait_for_run_terminal(&alice, &run_id, Duration::from_secs(5))
        .await;
    assert_eq!(
        run["status"], "cancelled",
        "the run must reach the cancelled state: {run}"
    );
    assert!(
        run["partial_text"]
            .as_str()
            .unwrap_or_default()
            .contains("streamed first chunk"),
        "the cancelled run must keep the streamed partial text: {run}"
    );
    gate.wait_for_stream_lease_release("acct-a", Duration::from_secs(3))
        .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn draining_a_node_finishes_in_flight_work_and_refuses_new_placements() {
    let gate = Gate::start().await;
    let alice = gate.login_through_router("alice").await;

    let provider = StreamingProvider::start().await;
    let connection_id = gate
        .add_mock_provider(&gate.node1, "acct-a", provider.base_url.clone())
        .await;
    let conversation_id = gate.create_conversation(&alice).await;
    let run_id = gate
        .start_run(&alice, &conversation_id, &connection_id)
        .await;

    let response = gate
        .open_gateway_stream(&format!("/api/v1/runs/{run_id}/events?after=0"), &alice)
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let mut stream = SseReader::new(response.into_body());
    let _ = next_text_delta(&mut stream, "streamed first chunk", Duration::from_secs(5)).await;
    let snapshot = gate.run_snapshot(&alice, &run_id).await;
    assert!(
        matches!(snapshot["status"].as_str(), Some("queued" | "streaming")),
        "the run must be in flight before the drain: {snapshot}"
    );
    assert!(
        !gate.account_stream_lease_free("acct-a").await,
        "the in-flight run's SSE stream must hold the account's stream lease"
    );

    // Drain node one through the admin route. The answer is report-only: it
    // names the accounts to move and leaves moving their bytes to the runbook.
    let (status, _, body) = gate
        .call_gateway(
            Method::POST,
            "/api/v1/admin/nodes/node-1/drain",
            &alice,
            None,
        )
        .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "the drain failed: {}",
        String::from_utf8_lossy(&body)
    );
    let report =
        serde_json::from_slice::<serde_json::Value>(&body).expect("the drain answer is JSON");
    assert_eq!(report["node_id"], "node-1");
    let needing_move = report["accounts_needing_move"]
        .as_array()
        .expect("the drain reports the accounts that need moving");
    assert!(
        needing_move.iter().any(|value| value == "acct-a"),
        "the in-flight account must be reported for moving: {report}"
    );
    assert!(
        needing_move.iter().any(|value| value == "acct-b"),
        "the other account on the node must be reported for moving: {report}"
    );
    assert!(
        report["next_step"]
            .as_str()
            .unwrap_or_default()
            .contains("never moves bytes"),
        "the drain answer must stay report-only: {report}"
    );

    // No bytes moved: the placement is unchanged and node two has no copy.
    let held = gate
        .control
        .placement_for("acct-a")
        .await
        .expect("the control plane answers")
        .expect("account A is placed");
    assert_eq!(held.node_id, "node-1");
    assert!(
        !gate.node2.data_dir.join("accounts").join("acct-a").exists(),
        "a drain must not move account bytes to another node"
    );
    assert!(
        gate.node1.data_dir.join("accounts").join("acct-a").exists(),
        "the in-flight account must stay on its node during a drain"
    );

    // The in-flight run is not cancelled and its stream stays open.
    let snapshot = gate.run_snapshot(&alice, &run_id).await;
    assert!(
        matches!(snapshot["status"].as_str(), Some("queued" | "streaming")),
        "a drain must not cancel in-flight work: {snapshot}"
    );
    assert!(
        !gate.account_stream_lease_free("acct-a").await,
        "the in-flight stream must still hold its lease after the drain"
    );

    // A new placement on the drained node is refused.
    let refused = gate
        .control
        .place_account("acct-d", "node-1", None, eggui_control::now_ms())
        .await;
    assert!(refused.is_err(), "a drained node accepted a new account");
    assert!(
        refused.unwrap_err().0.contains("placement_node_not_ready"),
        "the refusal must name placement_node_not_ready"
    );

    // Release the provider's final chunk: the in-flight run completes, its
    // SSE terminal event closes the stream, and the stream lease is released.
    provider.release_second_chunk();
    let terminal = next_terminal_event(&mut stream, Duration::from_secs(5)).await;
    assert!(
        matches!(terminal.event, GenerationEventKind::Completed { .. }),
        "the in-flight run must complete: {terminal:?}"
    );
    expect_sse_closed(&mut stream, Duration::from_secs(3)).await;
    let run = gate
        .wait_for_run_terminal(&alice, &run_id, Duration::from_secs(5))
        .await;
    assert_eq!(
        run["status"], "completed",
        "the in-flight run must complete after the drain: {run}"
    );
    let partial = run["partial_text"].as_str().unwrap_or_default();
    assert!(
        partial.contains("streamed first chunk") && partial.contains("and final chunk"),
        "the whole streamed answer must be committed: {run}"
    );
    gate.wait_for_stream_lease_release("acct-a", Duration::from_secs(3))
        .await;

    // The node stays drained and keeps serving the accounts it already holds.
    let (status, _, body) = gate
        .call_gateway(Method::GET, "/api/v1/conversations", &alice, None)
        .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "a drained node must keep serving the accounts it holds: {}",
        String::from_utf8_lossy(&body)
    );
}
