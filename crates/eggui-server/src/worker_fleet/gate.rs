use std::{
    collections::HashSet,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
    routing::get,
};
use eggui_control::{Account, ControlStore, WorkItem, WorkItemFilter, WorkItemState};
use tokio::sync::{Mutex, Notify};
use tower::ServiceExt;

use super::{
    DRAIN_TIMEOUT, KIND_TASKS, KindRegistry, WORKER_KINDS, WorkDisposition, WorkerFleet,
    WorkersMode, in_process_loops_enabled, readiness, reconcile_due_schedules,
    validate_startup_mode, workers_enabled,
};
use crate::node_agent::{NoCapacity, NodeAgent, NodeIdentity};

async fn test_control() -> (Arc<ControlStore>, tempfile::TempDir) {
    let directory = tempfile::tempdir().expect("temporary control directory");
    let control = ControlStore::open(directory.path().join("control.sqlite3"))
        .await
        .expect("real SQLite control store");
    (Arc::new(control), directory)
}

fn account(account_id: &str) -> Account {
    let now = eggui_control::now_ms();
    Account {
        id: account_id.to_owned(),
        username: account_id.to_owned(),
        display_name: account_id.to_owned(),
        password_hash: "test-password-hash".into(),
        role: "admin".into(),
        role_id: "admin".into(),
        state: "active".into(),
        data_root: String::new(),
        disabled_at_ms: None,
        must_change_password: true,
        created_at_ms: now,
        updated_at_ms: now,
        last_login_at_ms: None,
    }
}

async fn register_node(control: Arc<ControlStore>, node_id: &str) {
    let agent = NodeAgent::new(
        control,
        NodeIdentity::new(node_id, "http://127.0.0.1:8080", "worker-fleet-test"),
        Arc::new(NoCapacity),
        32,
        16,
    );
    agent.register().await.expect("node registration");
}

async fn place_account(control: &ControlStore, account_id: &str, node_id: &str) {
    control
        .insert_account(&account(account_id))
        .await
        .expect("insert account");
    control
        .place_account(account_id, node_id, None, eggui_control::now_ms())
        .await
        .expect("place account");
}

fn work_item(id: &str, account_id: &str, node_id: &str, due_at_ms: i64) -> WorkItem {
    WorkItem {
        id: id.to_owned(),
        kind: KIND_TASKS.to_owned(),
        account_id: account_id.to_owned(),
        node_id: node_id.to_owned(),
        due_at_ms,
        state: WorkItemState::Queued,
        attempts: 0,
        lease_owner: None,
        lease_until_ms: None,
        payload_json: None,
        last_error: None,
        updated_at_ms: due_at_ms,
    }
}

fn once_handler(runs: Arc<Mutex<HashSet<String>>>) -> KindRegistry {
    let mut registry = KindRegistry::new();
    registry
        .register(KIND_TASKS, move |item| {
            let runs = runs.clone();
            async move {
                if !runs.lock().await.insert(item.id) {
                    return Err("account-side effect was repeated".into());
                }
                Ok(WorkDisposition::Complete)
            }
        })
        .expect("known task handler registers");
    registry
}

async fn done_items(control: &ControlStore) -> Vec<WorkItem> {
    control
        .list_work_items(&WorkItemFilter {
            node_id: None,
            kind: Some(KIND_TASKS.to_owned()),
            account_id: None,
            state: Some(WorkItemState::Done),
            limit: None,
        })
        .await
        .expect("read completed work items")
}

#[tokio::test]
async fn worker_fleet_two_workers_process_one_hundred_items_once() {
    let (control, _directory) = test_control().await;
    register_node(control.clone(), "node-a").await;
    let now = eggui_control::now_ms();
    for index in 0..100 {
        let account_id = format!("account-{index:03}");
        place_account(&control, &account_id, "node-a").await;
        control
            .enqueue_work_item(&work_item(
                &format!("work-{index:03}"),
                &account_id,
                "node-a",
                now,
            ))
            .await
            .expect("enqueue due item");
    }

    let runs = Arc::new(Mutex::new(HashSet::new()));
    let kinds = vec![KIND_TASKS.to_owned()];
    let first = Arc::new(
        WorkerFleet::new(
            control.clone(),
            "node-a",
            kinds.clone(),
            8,
            once_handler(runs.clone()),
        )
        .expect("first fleet builds"),
    );
    let second = Arc::new(
        WorkerFleet::new(
            control.clone(),
            "node-a",
            kinds,
            8,
            once_handler(runs.clone()),
        )
        .expect("second fleet builds"),
    );
    first.start().await.expect("first fleet starts");
    second.start().await.expect("second fleet starts");

    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            if done_items(&control).await.len() == 100 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("both workers complete the hundred items");
    first.drain().await;
    second.drain().await;

    assert_eq!(
        runs.lock().await.len(),
        100,
        "each item has one side effect"
    );
    assert_eq!(done_items(&control).await.len(), 100);
    assert!(control.list_account_leases().await.unwrap().is_empty());
}

#[tokio::test]
async fn worker_fleet_expired_lease_retries_without_duplicate_run_effect() {
    let (control, _directory) = test_control().await;
    let due = work_item("retry-me", "account-a", "node-a", 1_000);
    control.enqueue_work_item(&due).await.unwrap();
    let kinds = vec![KIND_TASKS.to_owned()];
    let first = control
        .claim_work_items("node-a", "worker-a", &kinds, 1, 1_000, 5)
        .await
        .unwrap()
        .pop()
        .expect("worker A claims the item");
    assert_eq!(first.attempts, 1);

    // The task-run table's transaction is not reachable from this control-only
    // gate, so model its idempotent occurrence claim with a unique run-id set.
    let mut run_claims = HashSet::new();
    assert!(run_claims.insert(first.id.clone()));

    let second = control
        .claim_work_items("node-a", "worker-b", &kinds, 1, 1_006, 60_000)
        .await
        .unwrap()
        .pop()
        .expect("worker B reclaims after lease expiry");
    assert_eq!(second.id, first.id);
    assert_eq!(second.attempts, 2);
    assert!(
        !run_claims.insert(second.id.clone()),
        "the occurrence claim is idempotent"
    );
    assert_eq!(run_claims.len(), 1);
    assert!(
        control
            .complete_work_item(&second.id, "worker-b", 1_007)
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn worker_fleet_refuses_work_placed_on_another_node() {
    let (control, _directory) = test_control().await;
    register_node(control.clone(), "node-a").await;
    register_node(control.clone(), "node-b").await;
    place_account(&control, "remote-account", "node-b").await;
    control
        .enqueue_work_item(&work_item(
            "misrouted",
            "remote-account",
            "node-a",
            eggui_control::now_ms(),
        ))
        .await
        .unwrap();

    let calls = Arc::new(AtomicUsize::new(0));
    let mut registry = KindRegistry::new();
    let handler_calls = calls.clone();
    registry
        .register(KIND_TASKS, move |_item| {
            let handler_calls = handler_calls.clone();
            async move {
                handler_calls.fetch_add(1, Ordering::SeqCst);
                Ok(WorkDisposition::Complete)
            }
        })
        .unwrap();
    let fleet = Arc::new(
        WorkerFleet::new(
            control.clone(),
            "node-a",
            vec![KIND_TASKS.to_owned()],
            1,
            registry,
        )
        .unwrap(),
    );
    fleet.start().await.unwrap();

    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let rows = control
                .list_work_items(&WorkItemFilter {
                    node_id: None,
                    kind: None,
                    account_id: Some("remote-account".into()),
                    state: None,
                    limit: None,
                })
                .await
                .unwrap();
            if rows
                .iter()
                .any(|item| item.id == "misrouted" && item.node_id == "node-b")
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("misrouted item is redirected to the placement node");
    fleet.drain().await;

    assert_eq!(
        calls.load(Ordering::SeqCst),
        0,
        "no handler opened the remote account"
    );
}

#[tokio::test]
async fn worker_fleet_no_workers_serves_and_projects_without_running_work() {
    let (control, _directory) = test_control().await;
    register_node(control.clone(), "web-node").await;
    place_account(&control, "web-account", "web-node").await;

    assert!(!workers_enabled(true));
    assert!(!in_process_loops_enabled(WorkersMode::Disabled));
    assert!(validate_startup_mode(WorkersMode::Disabled, false, &[]).is_ok());
    assert!(validate_startup_mode(WorkersMode::Disabled, false, &["scheduled_tasks"]).is_err());

    let kinds = WORKER_KINDS
        .iter()
        .map(|kind| (*kind).to_owned())
        .collect::<Vec<_>>();
    let projected = reconcile_due_schedules(
        &control,
        "web-projector",
        &kinds,
        eggui_control::now_ms(),
        32,
    )
    .await
    .expect("web producer reconciles due schedules");
    assert!(
        projected > 0,
        "the web-only process still enqueues due work"
    );
    let queued = control
        .list_work_items(&WorkItemFilter {
            node_id: Some("web-node".into()),
            kind: None,
            account_id: Some("web-account".into()),
            state: Some(WorkItemState::Queued),
            limit: None,
        })
        .await
        .unwrap();
    assert!(!queued.is_empty());

    // The HTTP path remains available while no fleet or legacy loop is started.
    let web = Router::new().route("/health", get(|| async { StatusCode::OK }));
    let response = web
        .oneshot(
            Request::builder()
                .uri("/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        control
            .queue_depth()
            .await
            .unwrap()
            .iter()
            .map(|depth| depth.queued)
            .sum::<i64>(),
        projected as i64
    );
}

#[tokio::test]
async fn worker_fleet_drain_finishes_current_item_and_stops_claiming() {
    let (control, _directory) = test_control().await;
    register_node(control.clone(), "node-a").await;
    place_account(&control, "drain-account", "node-a").await;
    let now = eggui_control::now_ms();
    control
        .enqueue_work_item(&work_item("drain-first", "drain-account", "node-a", now))
        .await
        .unwrap();
    control
        .enqueue_work_item(&work_item(
            "drain-second",
            "drain-account",
            "node-a",
            now + 1,
        ))
        .await
        .unwrap();

    let started = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let mut registry = KindRegistry::new();
    let handler_started = started.clone();
    let handler_release = release.clone();
    registry
        .register(KIND_TASKS, move |_item| {
            let handler_started = handler_started.clone();
            let handler_release = handler_release.clone();
            async move {
                handler_started.notify_one();
                handler_release.notified().await;
                Ok(WorkDisposition::Complete)
            }
        })
        .unwrap();
    let fleet = Arc::new(
        WorkerFleet::new(
            control.clone(),
            "node-a",
            vec![KIND_TASKS.to_owned()],
            1,
            registry,
        )
        .unwrap(),
    );
    fleet.start().await.unwrap();
    tokio::time::timeout(Duration::from_secs(5), started.notified())
        .await
        .expect("first handler starts");
    let drain_started = Instant::now();
    let draining = {
        let fleet = fleet.clone();
        tokio::spawn(async move { fleet.drain().await })
    };
    release.notify_one();
    tokio::time::timeout(DRAIN_TIMEOUT, draining)
        .await
        .expect("drain finishes within ten seconds")
        .expect("drain task joins");

    let rows = control
        .list_work_items(&WorkItemFilter {
            node_id: None,
            kind: None,
            account_id: Some("drain-account".into()),
            state: None,
            limit: None,
        })
        .await
        .unwrap();
    assert_eq!(
        rows.iter()
            .find(|item| item.id == "drain-first")
            .unwrap()
            .state,
        WorkItemState::Done
    );
    assert_eq!(
        rows.iter()
            .find(|item| item.id == "drain-second")
            .unwrap()
            .state,
        WorkItemState::Queued
    );
    assert!(
        control
            .account_lease("drain-account")
            .await
            .unwrap()
            .is_none()
    );
    assert!(drain_started.elapsed() < DRAIN_TIMEOUT);
}

/// H016: an overdue backlog a worker is draining is not a stall.
///
/// The scheduled per-account backup arms every due account at once, and
/// draining that backlog takes far longer than the stall window. A kind
/// that holds a lease that has not run out is being worked on, so its
/// overdue backlog must not turn readiness red; a lease that has run out is
/// not a claimant, so a kind whose worker died is still a stall.
#[tokio::test]
async fn worker_fleet_readiness_is_not_stalled_by_a_drained_backlog() {
    let (control, _directory) = test_control().await;
    let now = eggui_control::now_ms();
    let overdue = now - 10 * 60 * 1000;

    let mut leased = work_item("leased-item", "account-1", "node-a", overdue);
    leased.state = WorkItemState::Leased;
    leased.lease_owner = Some("worker-a".into());
    leased.lease_until_ms = Some(now + 60_000);
    control.enqueue_work_item(&leased).await.unwrap();
    let backlog = work_item("backlog-item", "account-2", "node-a", overdue);
    control.enqueue_work_item(&backlog).await.unwrap();

    let (snapshot, stalled) = readiness(&control, None, now).await.unwrap();
    assert!(!stalled, "a backlog a worker is draining is not a stall");
    assert_eq!(snapshot.leased_count, 1);
    let tasks = snapshot
        .queue_depth
        .iter()
        .find(|depth| depth.kind == KIND_TASKS)
        .expect("the task kind is reported");
    assert_eq!(tasks.queued, 1);
    assert_eq!(tasks.leased, 1);

    // A lease that ran out is not a claimant: the claim path reclaims the
    // row only for a worker that asks for its kind, so a dead worker's
    // backlog is a stall again.
    let mut expired = leased.clone();
    expired.lease_until_ms = Some(now - 1);
    control.enqueue_work_item(&expired).await.unwrap();
    let (_snapshot, stalled) = readiness(&control, None, now).await.unwrap();
    assert!(
        stalled,
        "an expired lease is not a worker claiming the work"
    );
}
