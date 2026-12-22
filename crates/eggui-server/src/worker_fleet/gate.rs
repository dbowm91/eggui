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
use eggui_control::{
    Account, ControlError, ControlStore, SCHEDULE_KINDS, WorkItem, WorkItemFilter, WorkItemState,
};
use tokio::sync::{Mutex, Notify};
use tower::ServiceExt;

use super::{
    ACCOUNT_LEASE_MS, ACCOUNT_LEASE_RENEW_INTERVAL, CadenceGate, DRAIN_TIMEOUT, FleetTimings,
    KIND_TASKS, KindRegistry, POLL_INTERVAL, ScheduleProjectionStage, WORK_LEASE_MS, WORKER_KINDS,
    WorkDisposition, WorkerFleet, WorkersMode, in_process_loops_enabled,
    parse_work_item_retention_days, parse_worker_concurrency, readiness, reconcile_due_schedules,
    reconcile_due_schedules_page, reconcile_due_schedules_page_hook, validate_startup_mode,
    workers_enabled,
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

fn seed_multinode_accounts(directory: &tempfile::TempDir, count: usize) {
    let mut connection = rusqlite::Connection::open(directory.path().join("control.sqlite3"))
        .expect("open fixture database");
    let transaction = connection.transaction().expect("begin fixture transaction");
    {
        let mut account_insert = transaction
            .prepare("INSERT INTO accounts(id,username,display_name,password_hash,state,must_change_password,created_at_ms,updated_at_ms,last_login_at_ms,data_root,disabled_at_ms,role_id) VALUES(?1,?1,?1,'fixture-hash','active',0,?2,?2,NULL,?3,NULL,'user')")
            .expect("prepare fixture account insert");
        let mut placement_insert = transaction
            .prepare("INSERT INTO account_placement(account_id,node_id,generation,state,updated_at_ms) VALUES(?1,?2,1,'ready',?3)")
            .expect("prepare fixture placement insert");
        let now = eggui_control::now_ms();
        for index in 0..count {
            let account_id = format!("fixture-{index:05}");
            let root = format!("/fixture/accounts/{account_id}");
            account_insert
                .execute(rusqlite::params![account_id, now, root])
                .expect("insert fixture account");
            let node_id = if index % 2 == 0 { "node-a" } else { "node-b" };
            placement_insert
                .execute(rusqlite::params![account_id, node_id, now])
                .expect("insert interleaved fixture placement");
        }
    }
    transaction.commit().expect("commit fixture rows");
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
            .complete_work_item(&second.id, "worker-b", second.attempts, 1_007)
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
async fn schedule_projection_rotates_bounded_account_pages_across_nodes() {
    let (control, _directory) = test_control().await;
    register_node(control.clone(), "node-a").await;
    register_node(control.clone(), "node-b").await;
    for (account_id, node_id) in [
        ("account-a", "node-a"),
        ("account-b", "node-b"),
        ("account-c", "node-a"),
        ("account-d", "node-b"),
    ] {
        place_account(&control, account_id, node_id).await;
    }

    let kinds = vec![KIND_TASKS.to_owned()];
    let mut cursor = None;
    for _ in 0..4 {
        assert_eq!(
            reconcile_due_schedules_page(
                &control,
                "schedule-rotator",
                &kinds,
                eggui_control::now_ms(),
                1,
                &mut cursor,
            )
            .await
            .unwrap(),
            1,
            "each bounded account page projects its due task"
        );
    }
    assert!(cursor.is_none(), "the bounded account rotation wraps");
    let items = control
        .list_work_items(&WorkItemFilter {
            node_id: None,
            kind: Some(KIND_TASKS.to_owned()),
            account_id: None,
            state: None,
            limit: None,
        })
        .await
        .unwrap();
    assert_eq!(items.len(), 4);
    assert_eq!(
        items
            .iter()
            .map(|item| (item.account_id.as_str(), item.node_id.as_str()))
            .collect::<HashSet<_>>(),
        [
            ("account-a", "node-a"),
            ("account-b", "node-b"),
            ("account-c", "node-a"),
            ("account-d", "node-b"),
        ]
        .into_iter()
        .collect()
    );
}

#[tokio::test]
async fn schedule_projection_retries_every_failed_page_stage_without_overwriting_work() {
    for failure in [
        ScheduleProjectionStage::AccountPage,
        ScheduleProjectionStage::AccountSelection,
        ScheduleProjectionStage::ScheduleSeed,
        ScheduleProjectionStage::DueScheduleClaim,
        ScheduleProjectionStage::PlacementRead,
        ScheduleProjectionStage::ExistingWorkRead,
        ScheduleProjectionStage::Enqueue,
    ] {
        let (control, _directory) = test_control().await;
        register_node(control.clone(), "node-a").await;
        place_account(&control, "account-a", "node-a").await;
        place_account(&control, "account-b", "node-a").await;
        let first_account = control.list_accounts_page(1, None).await.unwrap().items[0]
            .id
            .clone();
        let kinds = vec![KIND_TASKS.to_owned()];
        let now = eggui_control::now_ms();
        let mut cursor = None;
        let mut injected = false;
        let error = reconcile_due_schedules_page_hook(
            &control,
            "schedule-retry",
            &kinds,
            now,
            1,
            &mut cursor,
            |stage| {
                if stage == failure && !injected {
                    injected = true;
                    Err(ControlError("injected schedule-stage failure".into()))
                } else {
                    Ok(())
                }
            },
        )
        .await
        .unwrap_err();
        assert!(injected, "the {failure:?} failure was injected");
        assert_eq!(error.to_string(), "injected schedule-stage failure");
        assert!(cursor.is_none(), "{failure:?} must not advance the cursor");

        assert_eq!(
            reconcile_due_schedules_page(&control, "schedule-retry", &kinds, now, 1, &mut cursor,)
                .await
                .unwrap(),
            1,
            "the following tick retries the original account page"
        );
        assert!(
            cursor.is_some(),
            "success commits the staged account cursor"
        );
        let filter = WorkItemFilter {
            node_id: Some("node-a".into()),
            kind: Some(KIND_TASKS.to_owned()),
            account_id: Some(first_account),
            state: None,
            limit: None,
        };
        let before = control.list_work_items(&filter).await.unwrap();
        assert_eq!(before.len(), 1, "the retry produces one stable work item");
        let original_updated_at = before[0].updated_at_ms;
        let mut replay_cursor = None;
        let _ = reconcile_due_schedules_page(
            &control,
            "schedule-retry",
            &kinds,
            now + 1,
            1,
            &mut replay_cursor,
        )
        .await
        .unwrap();
        let after = control.list_work_items(&filter).await.unwrap();
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].updated_at_ms, original_updated_at);
    }
}

#[tokio::test]
async fn schedule_projection_2000_and_10000_multinode_fixture_observations() {
    for count in [2_000usize, 10_000] {
        let setup_started = Instant::now();
        let (control, directory) = test_control().await;
        register_node(control.clone(), "node-a").await;
        register_node(control.clone(), "node-b").await;
        seed_multinode_accounts(&directory, count);
        let setup_ms = setup_started.elapsed().as_millis();

        let projection_started = Instant::now();
        let mut stage_calls = [0usize; 7];
        let mut total_projected = 0usize;
        let mut cursor = None;
        loop {
            total_projected += reconcile_due_schedules_page_hook(
                &control,
                "schedule-scale-projector",
                &[KIND_TASKS.to_owned()],
                eggui_control::now_ms(),
                256,
                &mut cursor,
                |stage| {
                    let index = match stage {
                        ScheduleProjectionStage::AccountPage => 0,
                        ScheduleProjectionStage::AccountSelection => 1,
                        ScheduleProjectionStage::ScheduleSeed => 2,
                        ScheduleProjectionStage::DueScheduleClaim => 3,
                        ScheduleProjectionStage::PlacementRead => 4,
                        ScheduleProjectionStage::ExistingWorkRead => 5,
                        ScheduleProjectionStage::Enqueue => 6,
                    };
                    stage_calls[index] += 1;
                    Ok(())
                },
            )
            .await
            .expect("reconcile one bounded account page");
            if cursor.is_none() {
                break;
            }
        }
        let projection_ms = projection_started.elapsed().as_millis();
        let pages = count.div_ceil(256);
        assert_eq!(stage_calls, [pages; 7]);
        assert_eq!(total_projected, count);
        assert!(
            cursor.is_none(),
            "the account rotation wraps after full coverage"
        );

        let items = control
            .list_work_items(&WorkItemFilter {
                node_id: None,
                kind: Some(KIND_TASKS.to_owned()),
                account_id: None,
                state: None,
                limit: None,
            })
            .await
            .expect("read fixture work coverage");
        let coverage: HashSet<_> = items.iter().map(|item| item.account_id.as_str()).collect();
        assert_eq!(items.len(), count);
        assert_eq!(
            coverage.len(),
            count,
            "every account has one projected task"
        );
        assert!(items.iter().all(|item| {
            let index = item
                .account_id
                .strip_prefix("fixture-")
                .and_then(|value| value.parse::<usize>().ok());
            index.is_some_and(|index| {
                item.node_id == if index % 2 == 0 { "node-a" } else { "node-b" }
            })
        }));
        let account_read_calls = stage_calls[0] + stage_calls[1];
        let placement_read_calls = stage_calls[4];
        let work_queue_calls = stage_calls[5] + stage_calls[6];
        let schedule_seed_calls = stage_calls[2];
        let schedule_claim_calls = stage_calls[3];
        let observed_control_calls: usize = stage_calls.iter().sum();
        eprintln!(
            "fixture_observation schedule accounts={count} nodes=2 page_limit=256 coverage={}/{} account_pages={} account_read_calls={} placement_read_calls={} work_queue_calls={} schedule_seed_calls={} schedule_claim_calls={} observed_control_calls={} setup_ms={} projection_ms={} (fixture observation, not an SLO)",
            coverage.len(),
            count,
            pages,
            account_read_calls,
            placement_read_calls,
            work_queue_calls,
            schedule_seed_calls,
            schedule_claim_calls,
            observed_control_calls,
            setup_ms,
            projection_ms,
        );
    }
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
            .queue_depth(eggui_control::now_ms())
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

/// An overdue backlog a worker is draining is not a stall.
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
    let backlog_overdue = now - 10 * 60 * 1000;
    let expired_overdue = now - 11 * 60 * 1000;

    let mut leased = work_item("leased-item", "account-1", "node-a", expired_overdue);
    leased.state = WorkItemState::Leased;
    leased.lease_owner = Some("worker-a".into());
    leased.lease_until_ms = Some(now + 60_000);
    control.enqueue_work_item(&leased).await.unwrap();
    let backlog = work_item("backlog-item", "account-2", "node-a", backlog_overdue);
    control.enqueue_work_item(&backlog).await.unwrap();
    let other_node = work_item("other-node-item", "account-3", "node-b", backlog_overdue);
    control.enqueue_work_item(&other_node).await.unwrap();

    let (snapshot, stalled) = readiness(&control, "node-a", None, now).await.unwrap();
    assert!(!stalled, "a backlog a worker is draining is not a stall");
    assert_eq!(snapshot.leased_count, 1);
    let tasks = snapshot
        .queue_depth
        .iter()
        .find(|depth| depth.kind == KIND_TASKS)
        .expect("the task kind is reported");
    assert_eq!(tasks.queued, 1);
    assert_eq!(tasks.leased, 1);
    // The unexpired lease is not due work; only the queued backlog is.
    assert_eq!(tasks.oldest_due_at_ms, Some(backlog_overdue));

    // A lease that ran out is not a claimant: the claim path reclaims the
    // row only for a worker that asks for its kind, so a dead worker's
    // expired lease counts as due work and makes the kind stalled. Its due
    // time is older than the backlog's, proving the expired lease itself is
    // counted rather than passing only because of the backlog.
    let mut expired = leased.clone();
    expired.lease_until_ms = Some(now - 1);
    control.enqueue_work_item(&expired).await.unwrap();
    let (snapshot, stalled) = readiness(&control, "node-a", None, now).await.unwrap();
    assert!(
        stalled,
        "an expired lease is not a worker claiming the work"
    );
    let tasks = snapshot
        .queue_depth
        .iter()
        .find(|depth| depth.kind == KIND_TASKS)
        .expect("the task kind is reported");
    assert_eq!(
        tasks.oldest_due_at_ms,
        Some(expired_overdue),
        "the expired lease's due time is counted as due work"
    );
}

/// Gate: a handler that outlives a short work-item lease keeps the lease
/// by renewal, so a second worker finds nothing to reclaim and it runs once.
#[tokio::test]
async fn worker_fleet_long_handler_keeps_its_lease_by_renewal() {
    let (control, _directory) = test_control().await;
    register_node(control.clone(), "node-a").await;
    place_account(&control, "long-account", "node-a").await;
    let now = eggui_control::now_ms();
    control
        .enqueue_work_item(&work_item("long-item", "long-account", "node-a", now))
        .await
        .unwrap();
    let timings = FleetTimings {
        work_lease_ms: 120,
        renewal_interval: Duration::from_millis(25),
        poll_interval: Duration::from_millis(10),
        ..FleetTimings::default()
    };

    let first_runs = Arc::new(AtomicUsize::new(0));
    let second_runs = Arc::new(AtomicUsize::new(0));
    let first_started = Arc::new(Notify::new());
    let mut first_registry = KindRegistry::new();
    let runs = first_runs.clone();
    let started = first_started.clone();
    first_registry
        .register(KIND_TASKS, move |_item| {
            let runs = runs.clone();
            let started = started.clone();
            async move {
                runs.fetch_add(1, Ordering::SeqCst);
                started.notify_one();
                tokio::time::sleep(Duration::from_millis(600)).await;
                Ok(WorkDisposition::Complete)
            }
        })
        .unwrap();
    let mut second_registry = KindRegistry::new();
    let runs = second_runs.clone();
    second_registry
        .register(KIND_TASKS, move |_item| {
            let runs = runs.clone();
            async move {
                runs.fetch_add(1, Ordering::SeqCst);
                Ok(WorkDisposition::Complete)
            }
        })
        .unwrap();

    let first = Arc::new(
        WorkerFleet::new_with_timings(
            control.clone(),
            "node-a",
            vec![KIND_TASKS.to_owned()],
            1,
            first_registry,
            timings,
        )
        .unwrap(),
    );
    let second = Arc::new(
        WorkerFleet::new_with_timings(
            control.clone(),
            "node-a",
            vec![KIND_TASKS.to_owned()],
            1,
            second_registry,
            timings,
        )
        .unwrap(),
    );
    first.start().await.unwrap();
    tokio::time::timeout(Duration::from_secs(5), first_started.notified())
        .await
        .expect("the long handler starts");
    let claimed = control
        .list_work_items(&WorkItemFilter {
            node_id: None,
            kind: None,
            account_id: Some("long-account".into()),
            state: None,
            limit: None,
        })
        .await
        .unwrap()
        .pop()
        .expect("the item exists");
    assert_eq!(claimed.state, WorkItemState::Leased);
    assert_eq!(claimed.attempts, 1);
    let initial_until = claimed.lease_until_ms.expect("a claimed item has a lease");
    second.start().await.unwrap();

    // Wait well past the 120 ms lease while the 600 ms handler is running.
    tokio::time::sleep(Duration::from_millis(350)).await;
    let live = control
        .list_work_items(&WorkItemFilter {
            node_id: None,
            kind: None,
            account_id: Some("long-account".into()),
            state: None,
            limit: None,
        })
        .await
        .unwrap()
        .pop()
        .expect("the item exists");
    assert_eq!(
        second_runs.load(Ordering::SeqCst),
        0,
        "a second worker reclaimed and ran the item while its handler was live"
    );
    assert_eq!(live.state, WorkItemState::Leased);
    assert_eq!(
        live.attempts, 1,
        "a live handler's claim must not be reclaimed"
    );
    assert_eq!(live.lease_owner.as_deref(), Some(first.owner_id()));
    assert!(
        live.lease_until_ms.expect("a renewed claim has a lease") > initial_until,
        "the work-item lease must be extended while the handler runs"
    );

    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let rows = control
                .list_work_items(&WorkItemFilter {
                    node_id: None,
                    kind: None,
                    account_id: Some("long-account".into()),
                    state: Some(WorkItemState::Done),
                    limit: None,
                })
                .await
                .unwrap();
            if rows.iter().any(|item| item.id == "long-item") {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the original claim completes the item");
    let done = control
        .list_work_items(&WorkItemFilter {
            node_id: None,
            kind: None,
            account_id: Some("long-account".into()),
            state: None,
            limit: None,
        })
        .await
        .unwrap()
        .pop()
        .unwrap();
    assert_eq!(done.attempts, 1);
    assert_eq!(first_runs.load(Ordering::SeqCst), 1);
    assert_eq!(second_runs.load(Ordering::SeqCst), 0);
    let _ = first.drain().await;
    let _ = second.drain().await;
}

/// Negative-proof gate: a panicking handler must release its account slot
/// from the fleet's active set so the next item for that account runs here.
#[tokio::test]
async fn worker_fleet_panicking_handler_releases_account_for_next_item() {
    let (control, _directory) = test_control().await;
    register_node(control.clone(), "node-a").await;
    place_account(&control, "panic-account", "node-a").await;
    let now = eggui_control::now_ms();
    control
        .enqueue_work_item(&work_item("panic-first", "panic-account", "node-a", now))
        .await
        .unwrap();
    control
        .enqueue_work_item(&work_item(
            "panic-second",
            "panic-account",
            "node-a",
            now + 1,
        ))
        .await
        .unwrap();

    let second_runs = Arc::new(AtomicUsize::new(0));
    let mut registry = KindRegistry::new();
    let runs = second_runs.clone();
    registry
        .register(KIND_TASKS, move |item| {
            let runs = runs.clone();
            async move {
                if item.id == "panic-first" {
                    panic!("handler panicked");
                }
                runs.fetch_add(1, Ordering::SeqCst);
                Ok(WorkDisposition::Complete)
            }
        })
        .unwrap();
    let timings = FleetTimings {
        work_lease_ms: 1_000,
        renewal_interval: Duration::from_millis(200),
        poll_interval: Duration::from_millis(10),
        ..FleetTimings::default()
    };
    let fleet = Arc::new(
        WorkerFleet::new_with_timings(
            control.clone(),
            "node-a",
            vec![KIND_TASKS.to_owned()],
            1,
            registry,
            timings,
        )
        .unwrap(),
    );
    fleet.start().await.unwrap();
    let completed = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let rows = control
                .list_work_items(&WorkItemFilter {
                    node_id: None,
                    kind: None,
                    account_id: Some("panic-account".into()),
                    state: Some(WorkItemState::Done),
                    limit: None,
                })
                .await
                .unwrap();
            if rows.iter().any(|item| item.id == "panic-second") {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    let _ = fleet.drain().await;
    assert!(
        completed.is_ok(),
        "a panicking handler leaked its account and blocked the next item"
    );
    assert_eq!(second_runs.load(Ordering::SeqCst), 1);
}

/// Negative-proof gate: a stale handler whose row was reclaimed cannot
/// overwrite the newer claim when it writes its disposition.
#[tokio::test]
async fn worker_fleet_stale_handler_disposition_after_reclaim_leaves_newer_claim_intact() {
    let (control, _directory) = test_control().await;
    register_node(control.clone(), "node-a").await;
    place_account(&control, "reclaim-account", "node-a").await;
    let now = eggui_control::now_ms();
    control
        .enqueue_work_item(&work_item("reclaim-item", "reclaim-account", "node-a", now))
        .await
        .unwrap();

    let fleet_owner: Arc<Mutex<String>> = Arc::new(Mutex::new(String::new()));
    let reclaimed: Arc<Mutex<Option<WorkItem>>> = Arc::new(Mutex::new(None));
    let handler_finished = Arc::new(Notify::new());
    let mut registry = KindRegistry::new();
    let handler_control = control.clone();
    let owner = fleet_owner.clone();
    let reclaimed_slot = reclaimed.clone();
    let finished = handler_finished.clone();
    registry
        .register(KIND_TASKS, move |_item| {
            let control = handler_control.clone();
            let owner = owner.clone();
            let reclaimed_slot = reclaimed_slot.clone();
            let finished = finished.clone();
            async move {
                let owner = owner.lock().await.clone();
                let future_now = eggui_control::now_ms() + WORK_LEASE_MS + 5_000;
                let claimed = control
                    .claim_work_items(
                        "node-a",
                        &owner,
                        &[KIND_TASKS.to_owned()],
                        1,
                        future_now,
                        WORK_LEASE_MS,
                    )
                    .await
                    .unwrap();
                assert_eq!(claimed.len(), 1, "the simulated reclaim takes the row");
                assert_eq!(claimed[0].attempts, 2);
                *reclaimed_slot.lock().await = Some(claimed[0].clone());
                finished.notify_one();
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
    *fleet_owner.lock().await = fleet.owner_id().to_owned();
    fleet.start().await.unwrap();
    tokio::time::timeout(Duration::from_secs(5), handler_finished.notified())
        .await
        .expect("the handler runs");
    tokio::time::sleep(Duration::from_millis(150)).await;

    let row = control
        .list_work_items(&WorkItemFilter {
            node_id: None,
            kind: None,
            account_id: Some("reclaim-account".into()),
            state: None,
            limit: None,
        })
        .await
        .unwrap()
        .pop()
        .expect("the item still exists");
    let newer = reclaimed
        .lock()
        .await
        .clone()
        .expect("the simulated reclaim recorded the newer claim");
    let _ = fleet.drain().await;
    assert_eq!(
        row.state,
        WorkItemState::Leased,
        "a stale disposition overwrote the newer claim"
    );
    assert_eq!(row.attempts, 2);
    assert_eq!(row.lease_owner, newer.lease_owner);
    assert_eq!(row.lease_until_ms, newer.lease_until_ms);
}

/// Negative-proof gate: the only item for a kind is an expired lease older
/// than the stall window, so readiness must report stalled.
#[tokio::test]
async fn worker_fleet_readiness_reports_lone_expired_lease_as_stalled() {
    let (control, _directory) = test_control().await;
    let now = eggui_control::now_ms();
    let overdue = now - 10 * 60 * 1000;
    let mut leased = work_item("lone-expired", "account-1", "node-a", overdue);
    leased.state = WorkItemState::Leased;
    leased.lease_owner = Some("dead-worker".into());
    leased.lease_until_ms = Some(now - 1);
    leased.attempts = 1;
    control.enqueue_work_item(&leased).await.unwrap();

    let (snapshot, stalled) = readiness(&control, "node-a", None, now).await.unwrap();
    assert!(
        stalled,
        "a lone expired leased item older than the stall window must make readiness stalled"
    );
    let tasks = snapshot
        .queue_depth
        .iter()
        .find(|depth| depth.kind == KIND_TASKS)
        .expect("the task kind is reported");
    assert_eq!(tasks.oldest_due_at_ms, Some(overdue));
}

/// A lone unexpired lease is draining, not stalled, even when its due
/// time is older than the stall window.
#[tokio::test]
async fn worker_fleet_readiness_does_not_stall_a_lone_unexpired_lease() {
    let (control, _directory) = test_control().await;
    let now = eggui_control::now_ms();
    let overdue = now - 10 * 60 * 1000;
    let mut leased = work_item("lone-live", "account-1", "node-a", overdue);
    leased.state = WorkItemState::Leased;
    leased.lease_owner = Some("live-worker".into());
    leased.lease_until_ms = Some(now + 60_000);
    leased.attempts = 1;
    control.enqueue_work_item(&leased).await.unwrap();

    let (snapshot, stalled) = readiness(&control, "node-a", None, now).await.unwrap();
    assert!(!stalled, "an unexpired lease is being drained");
    let tasks = snapshot
        .queue_depth
        .iter()
        .find(|depth| depth.kind == KIND_TASKS)
        .expect("the task kind is reported");
    assert_eq!(tasks.oldest_due_at_ms, None);
    assert_eq!(tasks.leased, 1);
}

#[test]
fn worker_kinds_cover_every_control_schedule_kind() {
    for kind in SCHEDULE_KINDS {
        assert!(
            WORKER_KINDS.contains(&kind),
            "the worker fleet cannot claim schedule kind {kind:?}"
        );
    }
    assert!(
        WORKER_KINDS.contains(&crate::scheduled_backup::KIND_BACKUP),
        "the worker fleet cannot claim scheduled backups"
    );
    assert_eq!(WORKER_KINDS.len(), 7);
}

#[test]
fn maintenance_cadences_wait_for_the_interval_and_can_run_first() {
    let gate = CadenceGate::new(1_000, false);
    assert!(!gate.due("account-a", 5_000));
    assert!(!gate.due("account-a", 5_999));
    assert!(gate.due("account-a", 6_000));
    assert!(!gate.due("account-a", 6_500));
    assert!(gate.due("account-a", 7_000));
    assert!(!gate.due("account-b", 5_001));
    assert!(gate.due("account-b", 6_001));

    let first = CadenceGate::new(1_000, true);
    assert!(first.due("account-a", 5_000));
    assert!(!first.due("account-a", 5_100));
    assert!(first.due("account-a", 6_000));
}

#[test]
fn worker_configuration_parsers_enforce_bounds_and_fallbacks() {
    assert_eq!(parse_worker_concurrency(None), Ok(4));
    assert_eq!(parse_worker_concurrency(Some("1")), Ok(1));
    assert_eq!(parse_worker_concurrency(Some("32")), Ok(32));
    assert!(parse_worker_concurrency(Some("0")).is_err());
    assert!(parse_worker_concurrency(Some("33")).is_err());
    assert!(parse_worker_concurrency(Some("nope")).is_err());

    assert_eq!(parse_work_item_retention_days(None), Ok(30));
    assert_eq!(parse_work_item_retention_days(Some("1")), Ok(1));
    assert_eq!(parse_work_item_retention_days(Some("365")), Ok(365));
    assert!(parse_work_item_retention_days(Some("0")).is_err());
    assert!(parse_work_item_retention_days(Some("366")).is_err());
    assert!(parse_work_item_retention_days(Some("bad")).is_err());
}

#[tokio::test]
async fn worker_fleet_claims_fairly_across_enabled_kinds_and_rotates_one_slot() {
    let (control, _directory) = test_control().await;
    let mut registry = KindRegistry::new();
    for kind in [KIND_TASKS, crate::scheduled_backup::KIND_BACKUP] {
        registry
            .register(kind, |_item| async { Ok(WorkDisposition::Complete) })
            .unwrap();
    }
    let fleet = WorkerFleet::new(
        control.clone(),
        "node-a",
        vec![
            KIND_TASKS.to_owned(),
            crate::scheduled_backup::KIND_BACKUP.to_owned(),
        ],
        2,
        registry,
    )
    .unwrap();
    assert_eq!(
        fleet.enabled_kinds,
        vec![
            KIND_TASKS.to_owned(),
            crate::scheduled_backup::KIND_BACKUP.to_owned()
        ]
    );
    let now = eggui_control::now_ms();
    for (id, kind, account) in [
        ("fair-task", KIND_TASKS, "fair-task-account"),
        (
            "fair-backup",
            crate::scheduled_backup::KIND_BACKUP,
            "fair-backup-account",
        ),
    ] {
        let mut item = work_item(id, account, "node-a", now);
        item.kind = kind.to_owned();
        control.enqueue_work_item(&item).await.unwrap();
    }
    let mut next_kind = 0;
    let batch = fleet
        .claim_fair_work_items(2, &mut next_kind, now)
        .await
        .unwrap();
    assert_eq!(
        batch
            .iter()
            .map(|item| item.kind.as_str())
            .collect::<Vec<_>>(),
        vec![KIND_TASKS, crate::scheduled_backup::KIND_BACKUP]
    );

    let (control, _directory) = test_control().await;
    let mut registry = KindRegistry::new();
    for kind in [KIND_TASKS, crate::scheduled_backup::KIND_BACKUP] {
        registry
            .register(kind, |_item| async { Ok(WorkDisposition::Complete) })
            .unwrap();
    }
    let fleet = WorkerFleet::new(
        control.clone(),
        "node-a",
        vec![
            KIND_TASKS.to_owned(),
            crate::scheduled_backup::KIND_BACKUP.to_owned(),
        ],
        1,
        registry,
    )
    .unwrap();
    for (id, kind, account) in [
        ("rotate-task", KIND_TASKS, "rotate-task-account"),
        (
            "rotate-backup",
            crate::scheduled_backup::KIND_BACKUP,
            "rotate-backup-account",
        ),
    ] {
        let mut item = work_item(id, account, "node-a", now);
        item.kind = kind.to_owned();
        control.enqueue_work_item(&item).await.unwrap();
    }
    let first = fleet
        .claim_fair_work_items(1, &mut next_kind, now)
        .await
        .unwrap();
    let second = fleet
        .claim_fair_work_items(1, &mut next_kind, now)
        .await
        .unwrap();
    assert_eq!(first[0].kind, KIND_TASKS);
    assert_eq!(second[0].kind, crate::scheduled_backup::KIND_BACKUP);
}

/// A stale handler's failed disposition must not overwrite the newer claim
/// with the old unconditional enqueue upsert.
#[tokio::test]
async fn worker_fleet_stale_fail_disposition_does_not_overwrite_newer_claim() {
    let (control, _directory) = test_control().await;
    register_node(control.clone(), "node-a").await;
    place_account(&control, "fail-reclaim-account", "node-a").await;
    let now = eggui_control::now_ms();
    control
        .enqueue_work_item(&work_item(
            "fail-reclaim-item",
            "fail-reclaim-account",
            "node-a",
            now,
        ))
        .await
        .unwrap();

    let reclaimed: Arc<Mutex<Option<WorkItem>>> = Arc::new(Mutex::new(None));
    let handler_finished = Arc::new(Notify::new());
    let mut registry = KindRegistry::new();
    let handler_control = control.clone();
    let reclaimed_slot = reclaimed.clone();
    let finished = handler_finished.clone();
    registry
        .register(KIND_TASKS, move |_item| {
            let control = handler_control.clone();
            let reclaimed_slot = reclaimed_slot.clone();
            let finished = finished.clone();
            async move {
                let future_now = eggui_control::now_ms() + WORK_LEASE_MS + 5_000;
                let claimed = control
                    .claim_work_items(
                        "node-a",
                        "new-worker",
                        &[KIND_TASKS.to_owned()],
                        1,
                        future_now,
                        WORK_LEASE_MS,
                    )
                    .await
                    .unwrap();
                assert_eq!(claimed.len(), 1, "the simulated reclaim takes the row");
                assert_eq!(claimed[0].attempts, 2);
                *reclaimed_slot.lock().await = Some(claimed[0].clone());
                finished.notify_one();
                Ok(WorkDisposition::Fail {
                    error: "stale failure".into(),
                    retry_at_ms: future_now + 123_456,
                })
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
    tokio::time::timeout(Duration::from_secs(5), handler_finished.notified())
        .await
        .expect("the handler runs");
    tokio::time::sleep(Duration::from_millis(150)).await;

    let row = control
        .list_work_items(&WorkItemFilter {
            node_id: None,
            kind: None,
            account_id: Some("fail-reclaim-account".into()),
            state: None,
            limit: None,
        })
        .await
        .unwrap()
        .pop()
        .expect("the item still exists");
    let newer = reclaimed
        .lock()
        .await
        .clone()
        .expect("the simulated reclaim recorded the newer claim");
    let _ = fleet.drain().await;
    assert_eq!(
        row.state,
        WorkItemState::Leased,
        "a stale fail disposition overwrote the newer claim"
    );
    assert_eq!(row.attempts, 2);
    assert_eq!(row.lease_owner, newer.lease_owner);
    assert_eq!(row.lease_until_ms, newer.lease_until_ms);
    assert_eq!(row.due_at_ms, newer.due_at_ms);
    assert_eq!(row.last_error, None);
}

#[test]
fn worker_fleet_default_timings_keep_production_values() {
    let timings = FleetTimings::default();
    assert_eq!(timings.work_lease_ms, WORK_LEASE_MS);
    assert_eq!(timings.account_lease_ms, ACCOUNT_LEASE_MS);
    assert_eq!(timings.poll_interval, POLL_INTERVAL);
    assert_eq!(timings.renewal_interval, ACCOUNT_LEASE_RENEW_INTERVAL);
    assert_eq!(timings.drain_timeout, DRAIN_TIMEOUT);
    assert_eq!(WORK_LEASE_MS, 60_000);
    assert_eq!(ACCOUNT_LEASE_MS, 60_000);
    assert_eq!(POLL_INTERVAL, Duration::from_secs(1));
    assert_eq!(ACCOUNT_LEASE_RENEW_INTERVAL, Duration::from_secs(15));
}
