//! Cross-process proofs for shared session revocation and SSE lease expiry.

use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, Command, ExitStatus, Stdio},
    sync::mpsc::{self, Receiver},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
    middleware,
    routing::get,
};
use eggui_control::{Account, ControlStore, Role, Session};
use tower::ServiceExt;

use crate::{
    auth,
    pg_test_support::{self, IsolatedPlane},
    rate_limit::{Limits, RateLimiter, SSE_LEASE_MS, SharedLimits},
};

const SCHEMA_ENV: &str = "EGGUI_CROSS_PROCESS_SCHEMA";
const SESSION_CHILD_ENV: &str = "EGGUI_CROSS_PROCESS_SESSION_CHILD";
const SESSION_TOKEN_ENV: &str = "EGGUI_CROSS_PROCESS_SESSION_TOKEN";
const SESSION_ID_ENV: &str = "EGGUI_CROSS_PROCESS_SESSION_ID";
const LEASE_CHILD_ENV: &str = "EGGUI_CROSS_PROCESS_LEASE_CHILD";
const LEASE_ACCOUNT_ENV: &str = "EGGUI_CROSS_PROCESS_LEASE_ACCOUNT";
const ROLE_ID: &str = "cross-process-proof-role";
const LEASE_NODE_ID: &str = "node-lease-holder";
const OTHER_NODE_ID: &str = "node-b";
const RATE_CHILD_ENV: &str = "EGGUI_CROSS_PROCESS_RATE_CHILD";
const RATE_ACCOUNT_ENV: &str = "EGGUI_CROSS_PROCESS_RATE_ACCOUNT";
const RATE_NODE_ENV: &str = "EGGUI_CROSS_PROCESS_RATE_NODE";
/// The burst the whole installation shares between the two nodes.
const RATE_BURST: u32 = 3;
/// The requests each node attempts against the shared account budget.
const RATE_ATTEMPTS: u32 = 5;

/// Spawn this test binary with one exact libtest filter and collect its stdout.
struct ChildTest {
    child: Child,
    lines: Receiver<String>,
    reader: Option<JoinHandle<()>>,
    output: Vec<String>,
}

impl ChildTest {
    fn spawn(
        test_name: &str,
        role_env: &str,
        plane: &IsolatedPlane,
        extra_env: &[(&str, &str)],
    ) -> Self {
        let mut command = Command::new(std::env::current_exe().expect("test executable path"));
        command
            .args(["--exact", test_name, "--nocapture", "--test-threads=1"])
            .env("EGGUI_TEST_POSTGRES", &plane.dsn)
            .env(SCHEMA_ENV, &plane.schema)
            .env(role_env, "1")
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        for (name, value) in extra_env {
            command.env(name, value);
        }

        let mut child = command
            .spawn()
            .expect("spawn this test binary as a child process");
        let stdout = child.stdout.take().expect("piped child stdout");
        let (sender, lines) = mpsc::channel();
        let reader = thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                match line {
                    Ok(line) => {
                        if sender.send(line).is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            child,
            lines,
            reader: Some(reader),
            output: Vec::new(),
        }
    }

    fn pid(&self) -> u32 {
        self.child.id()
    }

    fn read_until(&mut self, marker: &str, timeout: Duration) -> Result<String, String> {
        let deadline = Instant::now() + timeout;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(format!(
                    "timed out waiting for {marker}; child output: {}",
                    self.output.join("\n")
                ));
            }
            let line = match self.lines.recv_timeout(remaining) {
                Ok(line) => line,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    return Err(format!(
                        "timed out waiting for {marker}; child output: {}",
                        self.output.join("\n")
                    ));
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(format!(
                        "child exited before {marker}; child output: {}",
                        self.output.join("\n")
                    ));
                }
            };
            self.output.push(line.clone());
            if line.contains(marker) {
                return Ok(line);
            }
        }
    }

    fn wait(&mut self) -> (ExitStatus, String) {
        let status = self.child.wait().expect("wait for child test process");
        if let Some(reader) = self.reader.take() {
            reader.join().expect("join child stdout reader");
        }
        self.output.extend(self.lines.try_iter());
        (status, self.output.join("\n"))
    }
}

impl Drop for ChildTest {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

fn emit(message: &str) {
    let stdout = std::io::stdout();
    let mut stdout = stdout.lock();
    writeln!(stdout, "{message}").expect("write child proof marker");
    stdout.flush().expect("flush child proof marker");
}

fn field<'a>(line: &'a str, name: &str) -> &'a str {
    line.split_whitespace()
        .find_map(|part| part.strip_prefix(name))
        .unwrap_or_else(|| panic!("missing {name} field in child marker: {line}"))
}

fn number_field(line: &str, name: &str) -> i64 {
    field(line, name)
        .parse()
        .unwrap_or_else(|error| panic!("invalid {name} field in {line}: {error}"))
}

fn assert_one_child_test(output: &str) {
    assert!(
        output.lines().any(|line| line.trim() == "running 1 test"),
        "child did not report exactly one running test: {output}"
    );
    assert!(
        output.lines().any(|line| {
            line.contains("test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured;")
        }),
        "child did not complete exactly one test successfully: {output}"
    );
}

fn account(id: &str) -> Account {
    let now = eggui_control::now_ms();
    Account {
        id: id.to_owned(),
        username: format!("{id}-user"),
        display_name: "Cross-process proof".into(),
        password_hash: "unused-cross-process-test-hash".into(),
        role: ROLE_ID.into(),
        role_id: ROLE_ID.into(),
        state: "active".into(),
        data_root: String::new(),
        disabled_at_ms: None,
        must_change_password: false,
        created_at_ms: now,
        updated_at_ms: now,
        last_login_at_ms: None,
    }
}

async fn seed_account_role(control: &ControlStore) {
    let now = eggui_control::now_ms();
    control
        .create_role(
            Role {
                id: ROLE_ID.into(),
                name: ROLE_ID.into(),
                builtin: false,
                permissions: Vec::new(),
                created_at_ms: now,
                updated_at_ms: now,
                member_count: 0,
            },
            None,
            None,
        )
        .await
        .expect("seed role referenced by the Postgres account");
}

fn auth_probe_router(control: ControlStore) -> Router {
    let mut state = auth::AuthState::new(std::sync::Arc::new(control));
    // AuthState defaults to enforcement off in the test build; this router is
    // specifically intended to exercise the production middleware gate.
    state.enforce = true;
    Router::new()
        .route("/api/v1/auth/me", get(|| async { StatusCode::OK }))
        .layer(middleware::from_fn_with_state(state, auth::require_session))
}

fn session_request(raw_token: &str) -> Request<Body> {
    Request::builder()
        .method("GET")
        .uri("/api/v1/auth/me")
        .header(
            header::COOKIE,
            format!("{}={raw_token}", auth::SESSION_COOKIE),
        )
        .body(Body::empty())
        .expect("build auth probe request")
}

async fn open_child_store() -> ControlStore {
    let dsn = pg_test_support::configured_dsn().expect("child inherited EGGUI_TEST_POSTGRES");
    let schema = std::env::var(SCHEMA_ENV).expect("parent supplied control schema");
    IsolatedPlane::reopen(&dsn, &schema)
        .await
        .expect("reopen the parent's Postgres control plane")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn revoked_session_is_refused_by_another_process() {
    let Some(_dsn) = pg_test_support::configured_dsn() else {
        pg_test_support::skip("cross-process session revocation needs Postgres");
        return;
    };
    let plane = IsolatedPlane::create()
        .await
        .unwrap_or_else(|error| panic!("create isolated Postgres plane: {error}"));
    seed_account_role(plane.store()).await;
    let account = account("cross-process-session-account");
    plane.store().insert_account(&account).await.unwrap();

    let token = "cross-process-session-proof-token";
    let token_hash = eggui_control::token::hash_session_token(token);
    let now = eggui_control::now_ms();
    let session = Session {
        id: "cross-process-session-proof".into(),
        account_id: account.id.clone(),
        token_hash,
        created_at_ms: now,
        last_seen_at_ms: now,
        expires_at_ms: now + 60 * 60 * 1000,
        revoked_at_ms: None,
        user_agent: Some("cross-process-proof".into()),
        source_addr: Some("127.0.0.1".into()),
    };
    plane.store().insert_session(&session).await.unwrap();

    let mut child = ChildTest::spawn(
        "cross_process::session_revocation_child",
        SESSION_CHILD_ENV,
        &plane,
        &[
            (SESSION_TOKEN_ENV, token),
            (SESSION_ID_ENV, session.id.as_str()),
        ],
    );
    let parent_pid = std::process::id();
    let accepted = child
        .read_until("PROOF_SESSION_ACCEPTED", Duration::from_secs(10))
        .unwrap_or_else(|error| panic!("child did not accept live session: {error}"));
    let child_pid = number_field(&accepted, "PID=") as u32;
    assert_eq!(child_pid, child.pid(), "reported child PID matches process");
    assert_ne!(parent_pid, child_pid, "child is a separate OS process");
    assert!(
        accepted.contains("STATUS=200"),
        "child must accept the session before revocation: {accepted}"
    );

    // The child has already demonstrated acceptance. Revoke only now, from
    // the parent's independent ControlStore connection pool.
    let revoked_at_ms = eggui_control::now_ms();
    let revocation_started = Instant::now();
    plane
        .store()
        .revoke_session(&session.id, revoked_at_ms)
        .await
        .unwrap();

    let refused = child
        .read_until("PROOF_SESSION_REFUSED", Duration::from_secs(30))
        .unwrap_or_else(|error| panic!("child did not refuse revoked session: {error}"));
    let (status, output) = child.wait();
    assert!(status.success(), "child test process failed: {output}");
    assert_one_child_test(&output);

    let refusal_pid = number_field(&refused, "PID=") as u32;
    let child_refusal_at_ms = number_field(&refused, "REFUSED_AT_MS=");
    let row_revoked_at_ms = number_field(&refused, "REVOKED_AT_MS=");
    let elapsed_ms = number_field(&refused, "ELAPSED_MS=");
    assert_eq!(refusal_pid, child_pid);
    assert_eq!(row_revoked_at_ms, revoked_at_ms);
    assert!(refused.contains("STATUS=401"));
    assert!(refused.contains("REASON=revoked"));
    assert!(refused.contains("ROW_PRESENT=true"));
    assert!(refused.contains("UNEXPIRED=true"));
    assert_eq!(elapsed_ms, child_refusal_at_ms - revoked_at_ms);
    assert!(
        (0..=30_000).contains(&elapsed_ms),
        "revoked-session refusal took {elapsed_ms}ms"
    );
    assert!(
        revocation_started.elapsed() <= Duration::from_secs(30),
        "child gate refusal was observed more than 30 seconds after parent revocation"
    );

    eprintln!(
        "cross-process session proof: parent_pid={parent_pid} child_pid={child_pid} accepted_before_revocation=true revoked_at_ms={revoked_at_ms} child_refusal_at_ms={child_refusal_at_ms} elapsed_ms={elapsed_ms} gate=require_session"
    );
    plane.close().await.expect("drop session proof schema");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn killed_process_sse_lease_expires_and_is_reusable() {
    let Some(_dsn) = pg_test_support::configured_dsn() else {
        pg_test_support::skip("cross-process SSE lease expiry needs Postgres");
        return;
    };
    let plane = IsolatedPlane::create()
        .await
        .unwrap_or_else(|error| panic!("create isolated Postgres plane: {error}"));
    seed_account_role(plane.store()).await;
    let account = account("cross-process-lease-account");
    plane.store().insert_account(&account).await.unwrap();

    let mut child = ChildTest::spawn(
        "cross_process::sse_lease_holder_child",
        LEASE_CHILD_ENV,
        &plane,
        &[(LEASE_ACCOUNT_ENV, account.id.as_str())],
    );
    let parent_pid = std::process::id();
    let held_report_instant = Instant::now();
    let held = child
        .read_until("PROOF_SSE_HELD", Duration::from_secs(10))
        .unwrap_or_else(|error| panic!("child did not hold SSE lease: {error}"));
    let holder_pid = number_field(&held, "PID=") as u32;
    let expires_at_ms = number_field(&held, "EXPIRES_AT_MS=");
    assert_eq!(
        holder_pid,
        child.pid(),
        "reported holder PID matches process"
    );
    assert_ne!(
        parent_pid, holder_pid,
        "lease holder is a separate OS process"
    );
    assert!(held.contains("ACQUIRED=true"));

    let observed_at_ms = eggui_control::now_ms();
    let held_by_other_node = plane
        .store()
        .acquire_stream_lease(
            &account.id,
            OTHER_NODE_ID,
            1,
            observed_at_ms + SSE_LEASE_MS,
            observed_at_ms,
        )
        .await
        .unwrap();
    assert!(
        !held_by_other_node,
        "the second node must be refused while the child process holds its lease"
    );
    let kill_delay = held_report_instant.elapsed();
    assert!(
        kill_delay < Duration::from_secs(2),
        "parent must kill the holder within two seconds of its held report; took {kill_delay:?}"
    );

    let kill_started = Instant::now();
    let kill_at_ms = eggui_control::now_ms();
    // SAFETY: child.pid() is the live child process this test just spawned.
    let kill_result = unsafe { libc::kill(child.pid() as libc::pid_t, libc::SIGKILL) };
    assert_eq!(kill_result, 0, "SIGKILL the child lease holder");
    let (status, output) = child.wait();
    use std::os::unix::process::ExitStatusExt;
    assert_eq!(
        status.signal(),
        Some(libc::SIGKILL),
        "holder died by SIGKILL"
    );
    assert!(
        output.lines().any(|line| line.trim() == "running 1 test"),
        "child was not run through one exact libtest filter: {output}"
    );

    let reusable_at_ms;
    loop {
        let now = eggui_control::now_ms();
        if plane
            .store()
            .acquire_stream_lease(&account.id, OTHER_NODE_ID, 1, now + SSE_LEASE_MS, now)
            .await
            .unwrap()
        {
            reusable_at_ms = eggui_control::now_ms();
            break;
        }
        let elapsed = kill_started.elapsed();
        assert!(
            elapsed < Duration::from_secs(30),
            "expired SSE lease did not become reusable within 30 seconds of SIGKILL"
        );
        if elapsed < Duration::from_secs(29) {
            tokio::time::sleep(Duration::from_millis(100)).await;
        } else {
            // Poll continuously near the deadline so the observation itself
            // stays inside the strict 30-second acceptance window.
            tokio::task::yield_now().await;
        }
    }
    let elapsed_ms = kill_started.elapsed().as_millis() as i64;
    assert!(
        (0..=30_000).contains(&elapsed_ms),
        "SSE lease slot became reusable after {elapsed_ms}ms"
    );
    assert!(reusable_at_ms >= expires_at_ms);
    plane
        .store()
        .release_stream_lease(&account.id, OTHER_NODE_ID)
        .await
        .unwrap();

    eprintln!(
        "cross-process SSE proof: parent_pid={parent_pid} holder_pid={holder_pid} refused_while_alive=true kill_at_ms={kill_at_ms} slot_reusable_at_ms={reusable_at_ms} elapsed_ms={elapsed_ms}"
    );
    plane.close().await.expect("drop SSE lease proof schema");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn session_revocation_child() {
    if std::env::var_os(SESSION_CHILD_ENV).is_none() {
        return;
    }
    let token = std::env::var(SESSION_TOKEN_ENV).expect("parent supplied session token");
    let session_id = std::env::var(SESSION_ID_ENV).expect("parent supplied session ID");
    let control = open_child_store().await;
    let token_hash = eggui_control::token::hash_session_token(&token);
    let probe_request = session_request(&token);
    assert_eq!(
        auth::read_session_token(probe_request.headers()).as_deref(),
        Some(token.as_str()),
        "probe request carries the same cookie value"
    );
    let initial_row = control
        .session_by_token_hash(&token_hash)
        .await
        .expect("read parent-inserted session row")
        .expect("child sees parent-inserted session row");
    assert!(
        control
            .account_by_id(&initial_row.account_id)
            .await
            .expect("read session account")
            .is_some(),
        "child sees the session account"
    );
    let router = auth_probe_router(control.clone());

    let response = router
        .clone()
        .oneshot(probe_request)
        .await
        .expect("route live session through auth middleware");
    if response.status() != StatusCode::OK {
        let status = response.status();
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("read initial auth response body");
        let session_row = control.session_by_token_hash(&token_hash).await.unwrap();
        panic!(
            "live session is not accepted: status={status} body={} session_row={session_row:?}",
            String::from_utf8_lossy(&body)
        );
    }
    emit(&format!(
        "PROOF_SESSION_ACCEPTED PID={} STATUS=200 SESSION_ID={session_id}",
        std::process::id()
    ));

    loop {
        let response = router
            .clone()
            .oneshot(session_request(&token))
            .await
            .expect("route session through auth middleware");
        if response.status() == StatusCode::OK {
            tokio::time::sleep(Duration::from_millis(200)).await;
            continue;
        }

        let status = response.status();
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("read auth refusal body");
        let body = String::from_utf8_lossy(&body);
        assert_eq!(
            status,
            StatusCode::UNAUTHORIZED,
            "session refusal is 401: {body}"
        );
        assert!(
            body.contains("This session has been signed out."),
            "refusal must be caused by revocation, not expiry or a missing session: {body}"
        );
        let row = control
            .session_by_token_hash(&token_hash)
            .await
            .expect("read revoked session row")
            .expect("revoked session row remains present");
        let refused_at_ms = eggui_control::now_ms();
        let revoked_at_ms = row
            .revoked_at_ms
            .expect("session has a revocation timestamp");
        let unexpired = row.expires_at_ms > refused_at_ms;
        assert!(
            unexpired,
            "revocation refusal must not be due to expiration"
        );
        assert!(
            refused_at_ms.saturating_sub(row.last_seen_at_ms)
                <= eggui_control::DEFAULT_SESSION_IDLE_MS,
            "revocation refusal must not be due to idle expiry"
        );
        emit(&format!(
            "PROOF_SESSION_REFUSED PID={} STATUS=401 REASON=revoked ROW_PRESENT=true UNEXPIRED=true REVOKED_AT_MS={revoked_at_ms} REFUSED_AT_MS={refused_at_ms} ELAPSED_MS={}",
            std::process::id(),
            refused_at_ms.saturating_sub(revoked_at_ms)
        ));
        break;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sse_lease_holder_child() {
    if std::env::var_os(LEASE_CHILD_ENV).is_none() {
        return;
    }
    let account_id = std::env::var(LEASE_ACCOUNT_ENV).expect("parent supplied account ID");
    let control = open_child_store().await;
    let acquired_at_ms = eggui_control::now_ms();
    let expires_at_ms = acquired_at_ms + SSE_LEASE_MS;
    let acquired = control
        .acquire_stream_lease(&account_id, LEASE_NODE_ID, 1, expires_at_ms, acquired_at_ms)
        .await
        .expect("acquire holder SSE lease");
    assert!(
        acquired,
        "child must acquire the SSE lease before reporting held"
    );
    emit(&format!(
        "PROOF_SSE_HELD PID={} ACQUIRED=true ACQUIRED_AT_MS={acquired_at_ms} EXPIRES_AT_MS={expires_at_ms}",
        std::process::id()
    ));

    // The parent proves the cap refuses a competing node, then SIGKILLs us.
    std::future::pending::<()>().await;
}

/// Acceptance item 3: a low rate limit is shared by two processes, and neither
/// process exceeds it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_low_rate_limit_is_shared_by_two_processes() {
    let Some(_dsn) = pg_test_support::configured_dsn() else {
        pg_test_support::skip("cross-process shared rate limit needs Postgres");
        return;
    };
    let plane = IsolatedPlane::create()
        .await
        .unwrap_or_else(|error| panic!("create isolated Postgres plane: {error}"));
    let account = account("cross-process-rate-account");
    plane.store().insert_account(&account).await.unwrap();

    let mut first = ChildTest::spawn(
        "cross_process::rate_limit_child",
        RATE_CHILD_ENV,
        &plane,
        &[
            (RATE_ACCOUNT_ENV, account.id.as_str()),
            (RATE_NODE_ENV, "node-rate-a"),
        ],
    );
    let mut second = ChildTest::spawn(
        "cross_process::rate_limit_child",
        RATE_CHILD_ENV,
        &plane,
        &[
            (RATE_ACCOUNT_ENV, account.id.as_str()),
            (RATE_NODE_ENV, "node-rate-b"),
        ],
    );
    let parent_pid = std::process::id();
    let first_line = first
        .read_until("PROOF_RATE_LIMIT", Duration::from_secs(30))
        .unwrap_or_else(|error| panic!("the first node did not report: {error}"));
    let second_line = second
        .read_until("PROOF_RATE_LIMIT", Duration::from_secs(30))
        .unwrap_or_else(|error| panic!("the second node did not report: {error}"));
    let first_pid = number_field(&first_line, "PID=") as u32;
    let second_pid = number_field(&second_line, "PID=") as u32;
    assert_ne!(
        parent_pid, first_pid,
        "the first node is a separate process"
    );
    assert_ne!(
        parent_pid, second_pid,
        "the second node is a separate process"
    );
    assert_ne!(
        first_pid, second_pid,
        "the two nodes are different processes"
    );
    let first_allowed = number_field(&first_line, "ALLOWED=");
    let second_allowed = number_field(&second_line, "ALLOWED=");
    let first_attempted = number_field(&first_line, "ATTEMPTED=");
    let second_attempted = number_field(&second_line, "ATTEMPTED=");
    let (first_status, first_output) = first.wait();
    let (second_status, second_output) = second.wait();
    assert!(
        first_status.success(),
        "the first node failed: {first_output}"
    );
    assert!(
        second_status.success(),
        "the second node failed: {second_output}"
    );
    assert_one_child_test(&first_output);
    assert_one_child_test(&second_output);

    let allowed = first_allowed + second_allowed;
    let attempted = first_attempted + second_attempted;
    assert_eq!(attempted, i64::from(RATE_ATTEMPTS) * 2);
    assert!(
        first_allowed <= i64::from(RATE_BURST),
        "the first node took {first_allowed} requests from a budget of {RATE_BURST}"
    );
    assert!(
        second_allowed <= i64::from(RATE_BURST),
        "the second node took {second_allowed} requests from a budget of {RATE_BURST}"
    );
    assert!(
        allowed <= i64::from(RATE_BURST),
        "the installation spent {allowed} requests against a budget of {RATE_BURST}: the budget was not shared"
    );
    assert_eq!(
        allowed,
        i64::from(RATE_BURST),
        "the shared budget is spent once, not once per node"
    );

    eprintln!(
        "cross-process rate proof: parent_pid={parent_pid} first_pid={first_pid} second_pid={second_pid} burst={RATE_BURST} first_allowed={first_allowed} second_allowed={second_allowed} total_allowed={allowed} attempted={attempted}"
    );
    plane.close().await.expect("drop rate limit proof schema");
}

/// One node of the shared rate-limit proof: it spends the installation budget
/// from its own process and reports how many requests it was allowed.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rate_limit_child() {
    if std::env::var_os(RATE_CHILD_ENV).is_none() {
        return;
    }
    let account_id = std::env::var(RATE_ACCOUNT_ENV).expect("parent supplied account ID");
    let node_id = std::env::var(RATE_NODE_ENV).expect("parent supplied node ID");
    let control = open_child_store().await;
    let limiter = RateLimiter::new();
    limiter.set_limits(Limits {
        account_requests_per_minute: 1,
        account_burst: RATE_BURST,
        address_requests_per_minute: 1,
        address_burst: RATE_BURST,
        max_sse_streams_per_account: 8,
    });
    let shared = SharedLimits::new(control, node_id.clone(), limiter);
    let mut allowed = 0i64;
    for _ in 0..RATE_ATTEMPTS {
        if shared.check_account_request(&account_id).await.is_ok() {
            allowed += 1;
        }
    }
    emit(&format!(
        "PROOF_RATE_LIMIT PID={} NODE={node_id} ALLOWED={allowed} ATTEMPTED={RATE_ATTEMPTS} BURST={RATE_BURST}",
        std::process::id()
    ));
}
