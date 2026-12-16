//! H016: the scheduled per-account backup, against a real control plane.

use std::{fs, path::PathBuf, sync::Arc, time::Instant};

use eggui_control::{Account, ControlError, ControlStore, WorkItem, WorkItemFilter, WorkItemState};

use super::{
    BackupProjectionStage, KIND_BACKUP, backup_work_item_id, project_due_backups,
    project_due_backups_with_cursor, project_due_backups_with_cursor_hook, run_account_backup,
};
use crate::accounts::registry::AccountRegistry;
use crate::node_agent::{NoCapacity, NodeAgent, NodeIdentity};
use crate::worker_fleet::WorkDisposition;
use crate::{AppState, account_move, backup_freshness, backup_interval};

/// One account in the control plane.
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
        must_change_password: false,
        created_at_ms: now,
        updated_at_ms: now,
        last_login_at_ms: None,
    }
}

/// A control plane, a data directory, a backup directory and a worker state.
///
/// The directories are held so they stay on disk for the length of the
/// test, even where the test does not read them.
#[allow(dead_code)]
struct Fixture {
    control: Arc<ControlStore>,
    /// The control database's directory. It is held so the database stays
    /// on disk for the length of the test.
    control_dir: tempfile::TempDir,
    data_dir: tempfile::TempDir,
    backup_dir: tempfile::TempDir,
    state: AppState,
}

impl Fixture {
    /// Open an account, so its directory holds a real content database.
    async fn open_account(&self, account_id: &str) {
        let registry = self
            .state
            .auth
            .accounts
            .clone()
            .expect("the registry is attached to the state");
        registry
            .runtime(account_id)
            .await
            .expect("the account runtime opens");
    }

    /// The bundles written for one account, oldest first.
    fn bundles(&self, account_id: &str) -> Vec<PathBuf> {
        let directory = self.backup_dir.path().join(account_id);
        let Ok(entries) = fs::read_dir(&directory) else {
            return Vec::new();
        };
        let mut bundles: Vec<PathBuf> = entries
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.path())
            .filter(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.ends_with(".tar.gz"))
            })
            .collect();
        bundles.sort();
        bundles
    }
}

/// Build a fixture with one base account whose runtime is open.
async fn fixture() -> Fixture {
    let directory = tempfile::tempdir().expect("temporary control directory");
    let control = Arc::new(
        ControlStore::open(directory.path().join("control.sqlite3"))
            .await
            .expect("real SQLite control store"),
    );
    let data_dir = tempfile::tempdir().expect("temporary data directory");
    let backup_dir = tempfile::tempdir().expect("temporary backup directory");
    control
        .insert_account(&account("base"))
        .await
        .expect("insert the base account");
    let registry = Arc::new(AccountRegistry::new(
        control.clone(),
        data_dir.path().to_path_buf(),
    ));
    let runtime = registry
        .runtime("base")
        .await
        .expect("the base account runtime opens");
    let mut state = AppState::for_account("127.0.0.1".to_owned(), &runtime, control.clone());
    state.auth.accounts = Some(registry);
    Fixture {
        control,
        control_dir: directory,
        data_dir,
        backup_dir,
        state,
    }
}

/// Register a node, so an account may be placed on it.
async fn register_node(control: Arc<ControlStore>, node_id: &str) {
    let agent = NodeAgent::new(
        control,
        NodeIdentity::new(node_id, "http://127.0.0.1:8080", "scheduled-backup-test"),
        Arc::new(NoCapacity),
        32,
        16,
    );
    agent.register().await.expect("node registration");
}

/// Place one account on one node.
async fn place(control: &ControlStore, account_id: &str, node_id: &str) {
    control
        .insert_account(&account(account_id))
        .await
        .expect("insert account");
    control
        .place_account(account_id, node_id, None, eggui_control::now_ms())
        .await
        .expect("place account");
}

/// The kinds a worker that claims backups holds.
fn backup_kinds() -> Vec<String> {
    vec![KIND_BACKUP.to_owned()]
}

/// The queue item one scheduled backup runs.
fn backup_item(account_id: &str, node_id: &str, due_at_ms: i64) -> WorkItem {
    WorkItem {
        id: backup_work_item_id(account_id),
        kind: KIND_BACKUP.to_owned(),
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

#[tokio::test]
async fn the_scheduled_backup_writes_a_bundle_and_records_the_time() {
    let fixture = fixture().await;
    fixture
        .control
        .insert_account(&account("acct-a"))
        .await
        .expect("insert the account");
    fixture.open_account("acct-a").await;

    let now = eggui_control::now_ms();
    let disposition = run_account_backup(
        &fixture.state,
        fixture.backup_dir.path().to_path_buf(),
        backup_item("acct-a", "node-a", now),
    )
    .await
    .expect("the backup runs");

    let bundles = fixture.bundles("acct-a");
    assert_eq!(bundles.len(), 1, "the backup wrote one bundle");
    let summary = account_move::verify_bundle(&bundles[0], "acct-a").expect("the bundle verifies");
    assert_eq!(summary.account_id, "acct-a");
    assert!(summary.files > 0, "the bundle carries the account's files");

    // The freshness time moved with the bundle.
    let times = backup_freshness::read_backup_times(&fixture.control)
        .await
        .expect("read the backup times");
    assert!(
        times.contains_key(&backup_freshness::freshness_key("acct-a")),
        "a written bundle moves the freshness record"
    );

    // The next attempt is one interval away.
    let interval = backup_interval::read_interval(&fixture.control, "acct-a")
        .await
        .expect("read the interval")
        .interval_ms;
    let WorkDisposition::RescheduleAt(next_due_at_ms) = disposition else {
        panic!("a successful backup is re-armed for the next interval");
    };
    let wait = next_due_at_ms - now;
    assert!(
        (interval - 2_000..=interval + 2_000).contains(&wait),
        "the next attempt is one interval away, not {wait} ms"
    );
}

#[tokio::test]
async fn a_failed_backup_writes_no_bundle_and_moves_no_time() {
    let fixture = fixture().await;
    fixture
        .control
        .insert_account(&account("acct-missing"))
        .await
        .expect("insert the account");
    // The account has no directory, so the export has nothing to bundle.
    let now = eggui_control::now_ms();
    let disposition = run_account_backup(
        &fixture.state,
        fixture.backup_dir.path().to_path_buf(),
        backup_item("acct-missing", "node-a", now),
    )
    .await
    .expect("the failed backup is reported, not panicked");

    assert!(
        fixture.bundles("acct-missing").is_empty(),
        "a failed backup writes no bundle"
    );
    let times = backup_freshness::read_backup_times(&fixture.control)
        .await
        .expect("read the backup times");
    assert!(
        !times.contains_key(&backup_freshness::freshness_key("acct-missing")),
        "a failed backup moves no freshness time"
    );
    let WorkDisposition::Fail { error, retry_at_ms } = disposition else {
        panic!("a failed backup reports the failure and waits an interval");
    };
    assert!(!error.is_empty(), "the failure says what went wrong");
    let interval = backup_interval::read_interval(&fixture.control, "acct-missing")
        .await
        .expect("read the interval")
        .interval_ms;
    let wait = retry_at_ms - now;
    assert!(
        (interval - 2_000..=interval + 2_000).contains(&wait),
        "the next attempt is one interval away, not {wait} ms"
    );
}

/// Open the fixture's control database through a second connection.
///
/// The store keeps its own connection, so a test that needs the database
/// to behave differently for one call cannot go through the store's
/// methods. The control database is in WAL mode, so a reader on a second
/// connection still reads while a write transaction on it is open.
fn second_connection(fixture: &Fixture) -> rusqlite::Connection {
    rusqlite::Connection::open(fixture.control_dir.path().join("control.sqlite3"))
        .expect("open the control database through a second connection")
}

/// Seed many active accounts and interleaved ready placements efficiently.
fn seed_multinode_projection_fixture(fixture: &Fixture, count: usize) {
    let mut connection = second_connection(fixture);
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

#[tokio::test]
async fn a_failed_interval_read_retries_at_the_default_interval() {
    let fixture = fixture().await;
    fixture
        .control
        .insert_account(&account("acct-a"))
        .await
        .expect("insert the account");
    fixture.open_account("acct-a").await;
    // A control plane that lost its settings table cannot report an
    // interval, which is the failure this test is about. The statement is
    // run on a second connection, because the store keeps its own.
    second_connection(&fixture)
        .execute("DROP TABLE server_settings", [])
        .expect("drop the settings table");

    let now = eggui_control::now_ms();
    let disposition = run_account_backup(
        &fixture.state,
        fixture.backup_dir.path().to_path_buf(),
        backup_item("acct-a", "node-a", now),
    )
    .await
    .expect("a control-plane failure is a disposition, not a handler error");

    let WorkDisposition::Fail { error, retry_at_ms } = disposition else {
        panic!("a control-plane failure waits an interval rather than taking the queue's backoff");
    };
    assert!(
        error.contains("interval"),
        "the failure names the interval: {error}"
    );
    let wait = retry_at_ms - now;
    let default = backup_interval::DEFAULT_BACKUP_INTERVAL_MS;
    assert!(
        (default - 2_000..=default + 2_000).contains(&wait),
        "the next attempt is the accepted default away, not {wait} ms"
    );
    assert!(
        fixture.bundles("acct-a").is_empty(),
        "no bundle is written when the interval cannot be read"
    );
}

#[tokio::test]
async fn a_failed_freshness_write_retries_at_the_accounts_interval() {
    let fixture = fixture().await;
    fixture
        .control
        .insert_account(&account("acct-a"))
        .await
        .expect("insert the account");
    fixture.open_account("acct-a").await;
    let hour = 60 * 60 * 1000;
    backup_interval::set_interval(&fixture.control, "acct-a", hour)
        .await
        .expect("set the account's interval");
    // The freshness write is blocked by a write transaction on a second
    // connection. The interval read still succeeds, because the database
    // is in WAL mode, so the export runs and writes its bundle before the
    // write it cannot make: that ordering is what makes the failure
    // expensive, and it is what this test pins.
    let blocker = second_connection(&fixture);
    blocker
        .busy_timeout(std::time::Duration::from_secs(10))
        .expect("set the blocker's busy timeout");
    blocker
        .execute_batch("BEGIN IMMEDIATE")
        .expect("take the control database's write lock");

    let now = eggui_control::now_ms();
    let disposition = run_account_backup(
        &fixture.state,
        fixture.backup_dir.path().to_path_buf(),
        backup_item("acct-a", "node-a", now),
    )
    .await
    .expect("a control-plane failure is a disposition, not a handler error");
    blocker
        .execute_batch("ROLLBACK")
        .expect("release the control database's write lock");
    drop(blocker);

    let WorkDisposition::Fail { error, retry_at_ms } = disposition else {
        panic!("a freshness failure waits an interval rather than taking the queue's backoff");
    };
    assert!(
        error.contains("recorded"),
        "the failure names the time that was not recorded: {error}"
    );
    let wait = retry_at_ms - now;
    assert!(
        (hour - 2_000..=hour + 2_000).contains(&wait),
        "the next attempt is the account's own interval away, not {wait} ms"
    );
    assert_eq!(
        fixture.bundles("acct-a").len(),
        1,
        "the bundle was written before the freshness write failed"
    );
    let times = backup_freshness::read_backup_times(&fixture.control)
        .await
        .expect("read the backup times");
    assert!(
        !times.contains_key(&backup_freshness::freshness_key("acct-a")),
        "a failed freshness write records no time"
    );
}

#[tokio::test]
async fn the_second_writer_for_one_account_is_refused() {
    let fixture = fixture().await;
    let now = eggui_control::now_ms();
    assert!(
        fixture
            .control
            .acquire_account_lease("acct-a", "worker-a", now, 60_000)
            .await
            .expect("acquire the account lease"),
        "the first writer takes the account lease"
    );
    assert!(
        !fixture
            .control
            .acquire_account_lease("acct-a", "worker-b", now, 60_000)
            .await
            .expect("acquire the account lease"),
        "a second writer is refused while the lease is held"
    );
    fixture
        .control
        .release_account_lease("acct-a", "worker-a")
        .await
        .expect("release the account lease");
    assert!(
        fixture
            .control
            .acquire_account_lease("acct-a", "worker-b", now, 60_000)
            .await
            .expect("acquire the account lease"),
        "the lease is available once it is released"
    );
}

#[tokio::test]
async fn the_projection_enqueues_only_the_accounts_whose_own_interval_elapsed() {
    let fixture = fixture().await;
    register_node(fixture.control.clone(), "node-a").await;
    register_node(fixture.control.clone(), "node-b").await;
    place(&fixture.control, "acct-due", "node-a").await;
    place(&fixture.control, "acct-fresh", "node-a").await;
    place(&fixture.control, "acct-elsewhere", "node-b").await;

    let now = eggui_control::now_ms();
    let hour = 60 * 60 * 1000;
    backup_interval::set_interval(&fixture.control, "acct-due", hour)
        .await
        .expect("set the interval");
    // The due account was backed up two hours ago, so its own hour has
    // elapsed. The fresh account was backed up a minute ago.
    backup_freshness::record_backup(&fixture.control, "acct-due", now - 2 * hour)
        .await
        .expect("record the backup time");
    backup_freshness::record_backup(&fixture.control, "acct-fresh", now - 60_000)
        .await
        .expect("record the backup time");

    let projected = project_due_backups(&fixture.control, &backup_kinds(), "node-a", now, 100)
        .await
        .expect("project the due backups");
    assert_eq!(projected, 1, "only the due account is projected");

    let items = fixture
        .control
        .list_work_items(&WorkItemFilter {
            node_id: None,
            kind: Some(KIND_BACKUP.to_owned()),
            account_id: None,
            state: None,
            limit: None,
        })
        .await
        .expect("read the queue");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].account_id, "acct-due");
    assert_eq!(items[0].node_id, "node-a");
    assert_eq!(items[0].state, WorkItemState::Queued);
    assert_eq!(items[0].due_at_ms, now - hour);

    // A second projection is idempotent: the account is already armed.
    let projected = project_due_backups(&fixture.control, &backup_kinds(), "node-a", now, 100)
        .await
        .expect("project the due backups");
    assert_eq!(projected, 0, "an armed account is not projected twice");
}

#[tokio::test]
async fn node_scoped_backup_rotation_is_independent_of_interleaved_nodes() {
    let fixture = fixture().await;
    register_node(fixture.control.clone(), "node-a").await;
    register_node(fixture.control.clone(), "node-b").await;
    for (account_id, node_id) in [
        ("acct-a", "node-a"),
        ("acct-b", "node-b"),
        ("acct-c", "node-a"),
        ("acct-d", "node-b"),
    ] {
        place(&fixture.control, account_id, node_id).await;
    }

    let now = eggui_control::now_ms();
    let kinds = backup_kinds();
    let mut a_cursor = None;
    let mut b_cursor = None;
    for expected in ["acct-a", "acct-c"] {
        assert_eq!(
            project_due_backups_with_cursor(
                &fixture.control,
                &kinds,
                "node-a",
                now,
                1,
                &mut a_cursor,
            )
            .await
            .unwrap(),
            1,
            "node-a pages only its own placement: {expected}"
        );
        assert_eq!(
            project_due_backups_with_cursor(
                &fixture.control,
                &kinds,
                "node-b",
                now,
                1,
                &mut b_cursor,
            )
            .await
            .unwrap(),
            1,
            "node-b rotates independently"
        );
    }
    assert!(a_cursor.is_none());
    assert!(b_cursor.is_none());
    let items = fixture
        .control
        .list_work_items(&WorkItemFilter {
            node_id: None,
            kind: Some(KIND_BACKUP.to_owned()),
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
            .collect::<std::collections::HashSet<_>>(),
        [
            ("acct-a", "node-a"),
            ("acct-b", "node-b"),
            ("acct-c", "node-a"),
            ("acct-d", "node-b"),
        ]
        .into_iter()
        .collect()
    );
}

#[tokio::test]
async fn backup_projection_retries_every_failed_page_stage_without_overwriting_work() {
    for failure in [
        BackupProjectionStage::PlacementPage,
        BackupProjectionStage::SettingsRead,
        BackupProjectionStage::WorkItemsRead,
        BackupProjectionStage::Enqueue,
    ] {
        let fixture = fixture().await;
        register_node(fixture.control.clone(), "node-a").await;
        place(&fixture.control, "acct-a", "node-a").await;
        place(&fixture.control, "acct-b", "node-a").await;
        let now = eggui_control::now_ms();
        let mut cursor = None;
        let mut injected = false;
        let error = project_due_backups_with_cursor_hook(
            &fixture.control,
            &backup_kinds(),
            "node-a",
            now,
            1,
            &mut cursor,
            |stage| {
                if stage == failure && !injected {
                    injected = true;
                    Err(ControlError("injected projection-stage failure".into()))
                } else {
                    Ok(())
                }
            },
        )
        .await
        .unwrap_err();
        assert!(injected, "the {failure:?} failure was injected");
        assert_eq!(error.to_string(), "injected projection-stage failure");
        assert!(cursor.is_none(), "{failure:?} must not advance the cursor");

        assert_eq!(
            project_due_backups_with_cursor(
                &fixture.control,
                &backup_kinds(),
                "node-a",
                now,
                1,
                &mut cursor,
            )
            .await
            .unwrap(),
            1,
            "the next tick retries the original page"
        );
        assert!(
            cursor.is_some(),
            "successful work commits its staged cursor"
        );
        let filter = WorkItemFilter {
            node_id: Some("node-a".into()),
            kind: Some(KIND_BACKUP.to_owned()),
            account_id: Some("acct-a".into()),
            state: None,
            limit: None,
        };
        let before = fixture.control.list_work_items(&filter).await.unwrap();
        assert_eq!(before.len(), 1, "retry created one stable work row");
        let original_updated_at = before[0].updated_at_ms;
        let mut restart_cursor = None;
        assert_eq!(
            project_due_backups_with_cursor(
                &fixture.control,
                &backup_kinds(),
                "node-a",
                now + 1,
                1,
                &mut restart_cursor,
            )
            .await
            .unwrap(),
            0,
            "replaying the page does not enqueue a duplicate"
        );
        let after = fixture.control.list_work_items(&filter).await.unwrap();
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].updated_at_ms, original_updated_at);
    }
}

#[tokio::test]
async fn backup_projection_2000_and_10000_multinode_fixture_observations() {
    for count in [2_000usize, 10_000] {
        let setup_started = Instant::now();
        let fixture = fixture().await;
        register_node(fixture.control.clone(), "node-a").await;
        register_node(fixture.control.clone(), "node-b").await;
        seed_multinode_projection_fixture(&fixture, count);
        let setup_ms = setup_started.elapsed().as_millis();

        let projection_started = Instant::now();
        let mut page_stages = 0usize;
        let mut settings_reads = 0usize;
        let mut work_item_reads = 0usize;
        let mut enqueue_calls = 0usize;
        let mut total_projected = 0usize;
        for node_id in ["node-a", "node-b"] {
            let mut cursor = None;
            loop {
                total_projected += project_due_backups_with_cursor_hook(
                    &fixture.control,
                    &backup_kinds(),
                    node_id,
                    eggui_control::now_ms(),
                    256,
                    &mut cursor,
                    |stage| {
                        match stage {
                            BackupProjectionStage::PlacementPage => page_stages += 1,
                            BackupProjectionStage::SettingsRead => settings_reads += 1,
                            BackupProjectionStage::WorkItemsRead => work_item_reads += 1,
                            BackupProjectionStage::Enqueue => enqueue_calls += 1,
                        }
                        Ok(())
                    },
                )
                .await
                .expect("project one bounded node page");
                if cursor.is_none() {
                    break;
                }
            }
        }
        let projection_ms = projection_started.elapsed().as_millis();
        let expected_page_stages = 2 * (count / 2).div_ceil(256);
        assert_eq!(page_stages, expected_page_stages);
        assert_eq!(settings_reads, page_stages, "one settings read per page");
        assert_eq!(work_item_reads, page_stages, "one work-item read per page");
        assert_eq!(enqueue_calls, page_stages, "one enqueue per populated page");
        assert_eq!(total_projected, count);

        let items = fixture
            .control
            .list_work_items(&WorkItemFilter {
                node_id: None,
                kind: Some(KIND_BACKUP.to_owned()),
                account_id: None,
                state: None,
                limit: None,
            })
            .await
            .expect("read fixture work coverage");
        let coverage: std::collections::HashSet<_> =
            items.iter().map(|item| item.account_id.as_str()).collect();
        assert_eq!(items.len(), count);
        assert_eq!(coverage.len(), count, "all accounts are covered once");
        assert!(items.iter().all(|item| {
            let index = item
                .account_id
                .strip_prefix("fixture-")
                .and_then(|value| value.parse::<usize>().ok());
            index.is_some_and(|index| {
                item.node_id == if index % 2 == 0 { "node-a" } else { "node-b" }
            })
        }));
        let observed_work_queue_calls = work_item_reads + enqueue_calls;
        let total_control_calls = page_stages + settings_reads + observed_work_queue_calls;
        eprintln!(
            "fixture_observation backup placements={count} nodes=2 page_limit=256 coverage={}/{} page_calls={} settings_reads={} work_item_reads={} enqueues={} observed_work_queue_calls={} projection_control_calls={} setup_ms={} projection_ms={} (fixture observation, not an SLO)",
            coverage.len(),
            count,
            page_stages,
            settings_reads,
            work_item_reads,
            enqueue_calls,
            observed_work_queue_calls,
            total_control_calls,
            setup_ms,
            projection_ms,
        );
    }
}

#[tokio::test]
async fn a_worker_without_the_backup_kind_queues_no_backup() {
    // H016: a worker that does not claim the backup kind enqueues nothing.
    // A queued backup nobody claims is a stalled queue to readiness, so it
    // would turn the node's readiness red with nothing wrong with the
    // account.
    let fixture = fixture().await;
    register_node(fixture.control.clone(), "node-a").await;
    place(&fixture.control, "acct-due", "node-a").await;

    let now = eggui_control::now_ms();
    let projected = project_due_backups(
        &fixture.control,
        &[crate::worker_fleet::KIND_TASKS.to_owned()],
        "node-a",
        now,
        100,
    )
    .await
    .expect("project the due backups");
    assert_eq!(projected, 0, "a worker without the kind projects nothing");
    let items = fixture
        .control
        .list_work_items(&WorkItemFilter {
            node_id: None,
            kind: Some(KIND_BACKUP.to_owned()),
            account_id: None,
            state: None,
            limit: None,
        })
        .await
        .expect("read the queue");
    assert!(items.is_empty(), "no backup item was queued");

    // The same node with the kind projects the account.
    let projected = project_due_backups(&fixture.control, &backup_kinds(), "node-a", now, 100)
        .await
        .expect("project the due backups");
    assert_eq!(projected, 1, "the claiming worker projects the account");
}

#[tokio::test]
async fn a_scheduler_written_bundle_restores_through_the_import_path() {
    let fixture = fixture().await;
    fixture
        .control
        .insert_account(&account("acct-a"))
        .await
        .expect("insert the account");
    fixture.open_account("acct-a").await;

    run_account_backup(
        &fixture.state,
        fixture.backup_dir.path().to_path_buf(),
        backup_item("acct-a", "node-a", eggui_control::now_ms()),
    )
    .await
    .expect("the backup runs");
    let bundles = fixture.bundles("acct-a");
    assert_eq!(bundles.len(), 1);

    // The bundle restores into a second directory through the existing
    // import path, with no scheduler-specific code.
    let restore_dir = tempfile::tempdir().expect("a second data directory");
    let report = account_move::import_account(
        &bundles[0],
        restore_dir.path(),
        "acct-a",
        account_move::ImportAttachmentVerification::Unavailable,
    )
    .await
    .expect("the scheduler's bundle restores");
    assert_eq!(report.account_id, "acct-a");
    assert!(report.files > 0);
    let restored = restore_dir.path().join("accounts").join("acct-a");
    assert!(
        restored.join("eggui.sqlite3").is_file(),
        "the restored account holds its database"
    );
}
