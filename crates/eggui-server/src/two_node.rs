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
    sync::Arc,
};

use axum::{
    Router,
    body::Body,
    http::{HeaderMap, Method, Request, StatusCode, header},
};
use eggui_control::{Account, ControlStore};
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

        let node1 = start_node(
            control.clone(),
            node1_dir.path().to_path_buf(),
            "node-1",
        )
        .await;
        let node2 = start_node(
            control.clone(),
            node2_dir.path().to_path_buf(),
            "node-2",
        )
        .await;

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
        let builder = Request::builder()
            .method(method)
            .uri(path)
            .header(header::COOKIE, cookie)
            .header(header::ORIGIN, PUBLIC_ORIGIN)
            .header(header::CONTENT_TYPE, "application/json");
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
        let body = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .expect("the router's body is readable");
        (status, headers, body.to_vec())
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
        let response = request
            .send()
            .await
            .expect("the node answers");
        let status = response.status();
        let headers = response.headers().clone();
        let body = response
            .bytes()
            .await
            .expect("the node's body is readable");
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
async fn start_node(
    control: Arc<ControlStore>,
    data_dir: PathBuf,
    node_id: &str,
) -> NodeHandle {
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
    let runtime = accounts::AccountRuntime::open(&local_id, local_paths)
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
    let exported = account_move::export_account(
        &gate.control,
        &gate.node1.data_dir,
        "acct-a",
        &bundle,
    )
    .await
    .expect("the export succeeds");
    assert!(exported.files > 0, "the bundle carries files");
    assert!(exported.bytes > 0, "the bundle carries bytes");
    assert_eq!(exported.bundle_sha256.len(), 64);

    // The target verifies every hash before it writes anything.
    let imported = account_move::import_account(&bundle, &gate.node2.data_dir, "acct-a")
        .await
        .expect("the import verifies every hash");
    assert_eq!(imported.files, exported.files);
    assert_eq!(imported.account_id, "acct-a");

    // The placement moves, and the generation moves with it.
    let placement = account_move::place_account(
        &gate.control,
        "acct-a",
        "node-2",
        Some(current.generation),
    )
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
        !gate
            .node1
            .data_dir
            .join("accounts")
            .join("acct-c")
            .exists(),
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
    std::fs::remove_dir_all(
        gate.node2
            .data_dir
            .join("accounts")
            .join("acct-a"),
    )
    .expect("the lost account directory is removed");
    let restored = account_move::import_account(&bundle, &gate.node2.data_dir, "acct-a")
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
    let placement = account_move::place_account(
        &gate.control,
        "acct-a",
        "node-2",
        Some(placed.generation),
    )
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
    assert!(
        refused.is_err(),
        "a drained node accepted a new account"
    );
    assert!(refused.unwrap_err().0.contains("placement_node_not_ready"));
}
