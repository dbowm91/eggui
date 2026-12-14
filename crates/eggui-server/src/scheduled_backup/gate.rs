//! H016: the scheduled per-account backup, against a real control plane.

use std::{fs, path::PathBuf, sync::Arc};

use eggui_control::{Account, ControlStore, WorkItem, WorkItemFilter, WorkItemState};

use super::{KIND_BACKUP, backup_work_item_id, project_due_backups, run_account_backup};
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
