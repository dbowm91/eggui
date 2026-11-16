//! Supervisor lifecycle tests. The helper is the shell-script fake from
//! `test_support`, so these run on Linux CI without a VM.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use eggui_store::Store;

use super::runtime_manager::RuntimeManager;
use super::supervisor::{WorkspaceError, WorkspaceSupervisor};
use super::test_support::{FakeBehavior, install_fake_runtime};
use super::workspace::WorkspaceLayout;

type Fixture = (
    tempfile::TempDir,
    PathBuf,
    Store,
    WorkspaceSupervisor,
    PathBuf,
);

async fn fixture(behavior: FakeBehavior) -> Fixture {
    let directory = tempfile::tempdir().unwrap();
    let data_dir = directory.path().to_path_buf();
    let store = Store::open(data_dir.join("eggui.sqlite3")).await.unwrap();
    let runtime_root = data_dir.join("coding").join("runtime");
    let args_log = install_fake_runtime(&runtime_root, behavior);
    let runtime = RuntimeManager::for_tests(runtime_root);
    let supervisor = WorkspaceSupervisor::new(&data_dir, store.clone(), runtime)
        .with_boot_timeout(Duration::from_secs(10));
    (directory, data_dir, store, supervisor, args_log)
}

#[tokio::test(flavor = "multi_thread")]
async fn full_lifecycle_create_start_probe_measure_stop_delete() {
    let (_directory, _data_dir, store, supervisor, args_log) = fixture(FakeBehavior::Hold).await;
    let workspace = supervisor.create(Some("Demo"), None).await.unwrap();
    assert_eq!(workspace.title, "Demo");
    assert_eq!(workspace.state, "stopped");
    assert_eq!(workspace.bytes, 0);
    assert!(!workspace.active);

    let row = store
        .get_coding_workspace(workspace.id.clone())
        .await
        .unwrap()
        .unwrap();
    let root = PathBuf::from(&row.root_path);
    assert!(root.is_dir());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(
            std::fs::metadata(&root).unwrap().permissions().mode() & 0o777,
            0o700
        );
    }
    assert!(!root.parent().unwrap().join("home.ext4").exists());

    let started = supervisor.start(&workspace.id).await.unwrap();
    assert_eq!(started.state, "running");
    assert_eq!(supervisor.running_count().await, 1);
    let args = std::fs::read_to_string(&args_log).unwrap();
    let lines = args.lines().collect::<Vec<_>>();
    assert_eq!(lines.first().copied(), Some("run"));
    assert!(lines.contains(&"--workspace"));
    assert!(lines.contains(&"--home"));
    assert!(lines.contains(&"nat"));
    assert!(lines.contains(&"sleep infinity"));

    let probe = supervisor.probe(&workspace.id).await.unwrap();
    assert!(probe.ok, "the probe writes and reads the marker");
    assert!(probe.verified);
    assert!(probe.bytes > 0);
    assert!(root.join(".eggui-probe").is_file());

    let measured = supervisor.measure(&workspace.id).await.unwrap();
    assert!(measured.bytes > 0);
    assert!(measured.bytes_measured_at_ms.is_some());

    let stopped = supervisor.stop(&workspace.id).await.unwrap();
    assert_eq!(stopped.state, "stopped");
    assert_eq!(supervisor.running_count().await, 0);

    // The same root and home come back on the next start.
    let restarted = supervisor.start(&workspace.id).await.unwrap();
    assert_eq!(restarted.state, "running");
    assert!(root.join(".eggui-probe").is_file());
    supervisor.stop(&workspace.id).await.unwrap();

    assert!(supervisor.delete(&workspace.id).await.unwrap());
    let tombstone = supervisor.view(&workspace.id).await.unwrap();
    assert_eq!(tombstone.state, "deleted");
    assert!(tombstone.deleted_at_ms.is_some());
    assert!(!root.exists());
    assert!(!Path::new(&row.home_path).exists());
    // Idempotent.
    assert!(supervisor.delete(&workspace.id).await.unwrap());
}

#[tokio::test(flavor = "multi_thread")]
async fn idle_stop_releases_the_helper_but_keeps_files() {
    let (_directory, _data_dir, store, supervisor, _log) = fixture(FakeBehavior::Hold).await;
    let workspace = supervisor.create(None, None).await.unwrap();
    assert_eq!(workspace.title, "Coding workspace");
    supervisor.start(&workspace.id).await.unwrap();
    store
        .touch_coding_workspace(workspace.id.clone(), 1_000)
        .await
        .unwrap();
    assert_eq!(supervisor.idle_stop(5_000).await, 1);
    let view = supervisor.view(&workspace.id).await.unwrap();
    assert_eq!(view.state, "stopped");
    assert_eq!(supervisor.running_count().await, 0);
    let row = store
        .get_coding_workspace(workspace.id.clone())
        .await
        .unwrap()
        .unwrap();
    assert!(Path::new(&row.root_path).is_dir(), "idle stop keeps files");
    // A recent helper is left alone.
    supervisor.start(&workspace.id).await.unwrap();
    assert_eq!(supervisor.idle_stop(0).await, 0);
    supervisor.stop(&workspace.id).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn running_limit_stops_the_lru_idle_workspace_and_refuses_when_all_are_active() {
    let (_directory, _data_dir, store, supervisor, _log) = fixture(FakeBehavior::Hold).await;
    store.set_coding_max_running_workspaces(1).await.unwrap();
    let first = supervisor.create(Some("First"), None).await.unwrap();
    let second = supervisor.create(Some("Second"), None).await.unwrap();
    supervisor.start(&first.id).await.unwrap();
    supervisor.start(&second.id).await.unwrap();
    assert_eq!(supervisor.running_count().await, 1);
    assert_eq!(
        supervisor.view(&first.id).await.unwrap().state,
        "stopped",
        "the least recently used idle workspace is stopped first"
    );
    assert_eq!(supervisor.view(&second.id).await.unwrap().state, "running");

    let third = supervisor.create(Some("Third"), None).await.unwrap();
    let held = supervisor.hold_lock_for_test(&second.id).await;
    assert!(
        matches!(
            supervisor.start(&third.id).await,
            Err(WorkspaceError::Limit)
        ),
        "an active workspace is never stopped to make room"
    );
    drop(held);
    supervisor.stop(&second.id).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn active_operation_blocks_start_stop_and_delete() {
    let (_directory, _data_dir, store, supervisor, _log) = fixture(FakeBehavior::Hold).await;
    let workspace = supervisor.create(None, None).await.unwrap();
    let held = supervisor.hold_lock_for_test(&workspace.id).await;
    assert!(matches!(
        supervisor.stop(&workspace.id).await,
        Err(WorkspaceError::Busy)
    ));
    assert!(matches!(
        supervisor.start(&workspace.id).await,
        Err(WorkspaceError::Busy)
    ));
    assert!(matches!(
        supervisor.delete(&workspace.id).await,
        Err(WorkspaceError::Busy)
    ));
    assert!(matches!(
        supervisor.measure(&workspace.id).await,
        Err(WorkspaceError::Busy)
    ));
    drop(held);
    assert!(
        store
            .get_coding_workspace(workspace.id.clone())
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn restart_reconciles_running_rows_and_missing_roots() {
    let (_directory, data_dir, store, supervisor, _log) = fixture(FakeBehavior::Hold).await;
    let workspace = supervisor.create(Some("Survivor"), None).await.unwrap();
    supervisor.start(&workspace.id).await.unwrap();
    // A server restart leaves no helper and no in-memory registry.
    drop(supervisor);
    let runtime = RuntimeManager::for_tests(data_dir.join("coding").join("runtime"));
    let restarted = WorkspaceSupervisor::new(&data_dir, store.clone(), runtime);
    restarted.reconcile().await.unwrap();
    let view = restarted.view(&workspace.id).await.unwrap();
    assert_eq!(view.state, "stopped");

    let row = store
        .get_coding_workspace(workspace.id.clone())
        .await
        .unwrap()
        .unwrap();
    std::fs::remove_dir_all(&row.root_path).unwrap();
    restarted.reconcile().await.unwrap();
    let view = restarted.view(&workspace.id).await.unwrap();
    assert_eq!(view.state, "error");
    assert_eq!(view.last_error.as_deref(), Some("workspace_files_missing"));
    assert!(matches!(
        restarted.start(&workspace.id).await,
        Err(WorkspaceError::Runtime(_))
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_deleting_row_is_retried_on_reconcile() {
    let (_directory, _data_dir, store, supervisor, _log) = fixture(FakeBehavior::Hold).await;
    let workspace = supervisor.create(None, None).await.unwrap();
    store
        .set_coding_workspace_state(workspace.id.clone(), "stopped", None)
        .await
        .unwrap();
    store
        .set_coding_workspace_state(workspace.id.clone(), "deleting", None)
        .await
        .unwrap();
    supervisor.reconcile().await.unwrap();
    let view = supervisor.view(&workspace.id).await.unwrap();
    assert_eq!(view.state, "deleted");
    assert!(view.deleted_at_ms.is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_crashed_helper_becomes_error_without_a_path() {
    let (_directory, data_dir, _store, supervisor, _log) = fixture(FakeBehavior::Crash).await;
    let workspace = supervisor.create(None, None).await.unwrap();
    let _ = supervisor.start(&workspace.id).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    if supervisor.running_count().await > 0 {
        assert_eq!(supervisor.reap_exited_helpers().await, 1);
    }
    let view = supervisor.view(&workspace.id).await.unwrap();
    assert_eq!(view.state, "error");
    let message = view.last_error.unwrap_or_default();
    assert!(!message.is_empty());
    let data_dir = data_dir.display().to_string();
    assert!(
        !message.contains(&data_dir),
        "a last_error never carries a host path"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_boot_timeout_kills_the_helper_and_marks_error() {
    let (_directory, data_dir, _store, supervisor, _log) = fixture(FakeBehavior::NoReady).await;
    let supervisor = supervisor.with_boot_timeout(Duration::from_millis(300));
    let workspace = supervisor.create(None, None).await.unwrap();
    let error = supervisor.start(&workspace.id).await.unwrap_err();
    assert!(matches!(error, WorkspaceError::Runtime(_)));
    assert_eq!(supervisor.running_count().await, 0);
    let view = supervisor.view(&workspace.id).await.unwrap();
    assert_eq!(view.state, "error");
    let message = view.last_error.unwrap_or_default();
    let data_dir = data_dir.display().to_string();
    assert!(!message.contains(&data_dir));
}

#[tokio::test(flavor = "multi_thread")]
async fn file_listing_and_deletion_use_the_path_guard() {
    let (_directory, _data_dir, store, supervisor, _log) = fixture(FakeBehavior::Hold).await;
    let workspace = supervisor.create(None, None).await.unwrap();
    let row = store
        .get_coding_workspace(workspace.id.clone())
        .await
        .unwrap()
        .unwrap();
    let root = PathBuf::from(&row.root_path);
    std::fs::write(root.join("a.txt"), b"hello").unwrap();
    std::fs::create_dir(root.join("src")).unwrap();
    std::fs::write(root.join("src/main.rs"), b"fn main() {}").unwrap();
    std::fs::create_dir(root.join("node_modules")).unwrap();
    std::fs::write(root.join("node_modules/x.js"), b"x").unwrap();
    std::os::unix::fs::symlink("/etc", root.join("escape")).unwrap();

    let listing = supervisor.files(&workspace.id, "").await.unwrap();
    assert_eq!(listing.path, "");
    let names = listing
        .entries
        .iter()
        .map(|entry| (entry.name.as_str(), entry.kind))
        .collect::<Vec<_>>();
    assert!(names.contains(&("a.txt", "file")));
    assert!(names.contains(&("src", "dir")));
    assert!(names.contains(&("escape", "symlink")));
    assert!(
        listing
            .entries
            .iter()
            .any(|entry| entry.name == "a.txt" && entry.bytes == 5)
    );
    let nested = supervisor.files(&workspace.id, "src").await.unwrap();
    assert_eq!(nested.path, "src");
    assert_eq!(nested.entries[0].name, "main.rs");

    for bad in ["..", "../etc", "/etc", "escape/root", "a.txt/nested"] {
        assert!(
            matches!(
                supervisor.files(&workspace.id, bad).await,
                Err(WorkspaceError::InvalidPath(_))
            ),
            "{bad} must be refused"
        );
    }

    let report = supervisor
        .delete_files(
            &workspace.id,
            &["a.txt".to_owned(), "../x".to_owned(), "missing".to_owned()],
        )
        .await
        .unwrap();
    assert_eq!(report.deleted, vec!["a.txt".to_owned()]);
    assert_eq!(report.failed.len(), 2);
    assert!(!root.join("a.txt").exists());

    let removed = supervisor.clean_artifacts(&workspace.id).await.unwrap();
    assert_eq!(removed, vec!["node_modules".to_owned()]);
    assert!(!root.join("node_modules").exists());

    let report = supervisor
        .delete_files(&workspace.id, &["escape".to_owned()])
        .await
        .unwrap();
    assert_eq!(report.deleted, vec!["escape".to_owned()]);
    assert!(!root.join("escape").exists());
    assert!(Path::new("/etc/hosts").exists(), "the link target survives");
}

#[tokio::test(flavor = "multi_thread")]
async fn create_enforces_titles_conversations_and_the_live_limit() {
    let (_directory, _data_dir, store, supervisor, _log) = fixture(FakeBehavior::Hold).await;
    assert!(matches!(
        supervisor.create(Some("   "), None).await,
        Err(WorkspaceError::InvalidTitle(_))
    ));
    let long_title = "x".repeat(121);
    assert!(matches!(
        supervisor.create(Some(long_title.as_str()), None).await,
        Err(WorkspaceError::InvalidTitle(_))
    ));
    let conversation = store.create_conversation().await.unwrap();
    let workspace = supervisor
        .create(Some("Chat workspace"), Some(&conversation.id))
        .await
        .unwrap();
    assert_eq!(
        workspace.conversation_id.as_deref(),
        Some(conversation.id.as_str())
    );
    assert!(matches!(
        supervisor
            .create(Some("Again"), Some(&conversation.id))
            .await,
        Err(WorkspaceError::Exists)
    ));
    assert!(matches!(
        supervisor.create(None, Some("no-such-conversation")).await,
        Err(WorkspaceError::InvalidConversation)
    ));

    store.set_coding_max_workspaces(1).await.unwrap();
    assert!(matches!(
        supervisor.create(None, None).await,
        Err(WorkspaceError::Limit)
    ));
    let storage = supervisor.storage().await.unwrap();
    assert_eq!(storage.live, 1);
    assert_eq!(storage.running, 0);
    assert_eq!(storage.deleted, 0);

    let layout = WorkspaceLayout::new(supervisor.workspaces_dir(), &workspace.id);
    assert!(layout.root().is_dir());
    assert!(supervisor.delete(&workspace.id).await.unwrap());
    assert!(!layout.base().exists());
    let storage = supervisor.storage().await.unwrap();
    assert_eq!(storage.deleted, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_probe_that_cannot_boot_keeps_its_reason() {
    let (_directory, _data_dir, store, supervisor, _args_log) =
        fixture(FakeBehavior::BootFail).await;
    let workspace = supervisor.create(Some("Boot"), None).await.unwrap();
    let probe = supervisor.probe(&workspace.id).await.unwrap();
    assert!(!probe.ok, "a create failure is not a passing probe");
    assert!(!probe.verified);
    assert_eq!(probe.bytes, 0);
    let row = store
        .get_coding_workspace(workspace.id.clone())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.state, "stopped");
    let reason = row.last_error.unwrap_or_default();
    assert!(
        reason.contains("storage device attachment"),
        "the failure reason survives the final state write: {reason}"
    );
}

#[test]
fn transient_boot_failures_are_recognised_narrowly() {
    use super::supervisor::is_transient_boot_failure;

    assert!(is_transient_boot_failure(
        "runtime_boot_failed: cannot create VM: VZErrorDomain Code=2 \"The storage device attachment is invalid.\""
    ));
    assert!(is_transient_boot_failure(
        "runtime_boot_failed: cannot create VM: internalError: \"configureDns\""
    ));
    assert!(!is_transient_boot_failure(
        "runtime_path_rejected: the workspace is outside the coding root"
    ));
    assert!(!is_transient_boot_failure(
        "an image with this digest is not present"
    ));
    assert!(!is_transient_boot_failure(""));
}
