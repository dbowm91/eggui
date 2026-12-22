//! Tests check-path validation, bounded output, network-aware launch settings and
//! workspace lifecycle using the real store and a fake runtime. VM boot and
//! timeout behavior are qualified separately on Apple silicon.

use std::time::Duration;

use eggui_store::{NewCodingWorkspace, Store};
use sha2::{Digest as _, Sha256};

use super::check_runner::{
    CHECK_EXIT_FILE, CHECK_MARKER_DIR, CHECK_STDERR_FILE, CHECK_STDOUT_FILE, CheckLanguage,
    CheckRunError, MAX_STDOUT_BYTES, check_wrapper, fixture_output, fixture_script_text,
    fixture_selected_with, owner_script_of_driver, read_check_output, validate_script_path,
};
use super::runtime_manager::{NetworkMode, RuntimeManager};
use super::supervisor::{
    WorkspaceError, WorkspaceSupervisor, check_run_spec, check_workspace_title,
};
use super::test_support::{
    FakeBehavior, install_fake_runtime, live_host_server, live_runtime_root,
};
use super::workspace::{CHECK_WORKSPACE_IMAGE, WORKSPACE_IMAGE, WorkspaceLayout};

type Fixture = (tempfile::TempDir, Store, WorkspaceSupervisor);

async fn fixture() -> Fixture {
    let directory = tempfile::tempdir().unwrap();
    let data_dir = directory.path().to_path_buf();
    let store = Store::open(data_dir.join("eggui.sqlite3")).await.unwrap();
    let runtime_root = data_dir.join("coding").join("runtime");
    install_fake_runtime(&runtime_root, FakeBehavior::Hold);
    let runtime = RuntimeManager::for_tests(runtime_root);
    let supervisor = WorkspaceSupervisor::new(&data_dir, store.clone(), runtime)
        .with_boot_timeout(Duration::from_secs(2));
    (directory, store, supervisor)
}

#[test]
fn check_script_paths_are_confined_to_the_derived_directory() {
    assert!(
        validate_script_path(
            "checks/0190a4c2-7d55-7c0a-9a3f-1b2c3d4e5f60.sh",
            CheckLanguage::Sh
        )
        .is_ok()
    );
    assert!(
        validate_script_path(
            "checks/0190a4c2-7d55-7c0a-9a3f-1b2c3d4e5f60.py",
            CheckLanguage::Python
        )
        .is_ok()
    );
    assert!(validate_script_path("checks/abc.py", CheckLanguage::Sh).is_err());
    assert!(validate_script_path("checks/abc.sh", CheckLanguage::Python).is_err());
    for bad in [
        "",
        "/checks/abc.sh",
        "../checks/abc.sh",
        "checks/../abc.sh",
        "checks/./abc.sh",
        "scripts/abc.sh",
        "checks/abc",
        "checks/abc.sh/nested",
        "checks/sub/abc.sh",
        "checks/",
        "checks/.sh",
        "checks/abc.sh\0",
        "checks/a b.sh",
        "checks/a;b.sh",
        "checks/a$(id).sh",
    ] {
        assert!(
            matches!(
                validate_script_path(bad, CheckLanguage::Sh),
                Err(CheckRunError::Failed(_))
            ),
            "{bad:?} must be refused"
        );
    }
}

#[test]
fn the_wrapper_runs_the_relative_script_and_keeps_its_output() {
    let wrapper = check_wrapper("checks/abc.sh", CheckLanguage::Sh);
    for expected in [
        "mkdir -p /workspace/.eggui-check",
        "cd /workspace",
        "/bin/sh -lc checks/abc.sh",
        "> .eggui-check/stdout",
        "2> .eggui-check/stderr",
        "> .eggui-check/exit",
        "exit \"$code\"",
    ] {
        assert!(
            wrapper.contains(expected),
            "the wrapper must contain {expected:?}: {wrapper}"
        );
    }
    assert!(!wrapper.contains(".."), "no traversal in the wrapper");
    let python = check_wrapper("checks/abc.py", CheckLanguage::Python);
    assert!(python.contains("python3 -I checks/abc.py"));
}

#[test]
fn marker_output_is_parsed_sanitized_and_digested() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let marker = root.join(CHECK_MARKER_DIR);
    std::fs::create_dir(&marker).unwrap();
    let raw_stdout = b"ok\n\x1b[31mred\x1b[0m\n";
    let raw_stderr = b"warn\tdata\r\n";
    std::fs::write(marker.join(CHECK_STDOUT_FILE), raw_stdout).unwrap();
    std::fs::write(marker.join(CHECK_STDERR_FILE), raw_stderr).unwrap();
    std::fs::write(marker.join(CHECK_EXIT_FILE), b"3\n").unwrap();

    let output = read_check_output(root, Some(0), false);
    assert_eq!(
        output.exit_code, 3,
        "the wrapper file wins over the helper status"
    );
    assert_eq!(
        output.stdout, "ok\n[31mred[0m\n",
        "escape codes are dropped"
    );
    assert_eq!(output.stderr, "warn\tdata\n", "tabs stay, CR goes");
    assert!(!output.timed_out);

    let mut expected = raw_stdout.to_vec();
    expected.push(0);
    expected.extend_from_slice(raw_stderr);
    assert_eq!(
        output.digest,
        format!("{:x}", Sha256::digest(&expected)),
        "the digest covers stdout, a NUL and stderr"
    );
}

#[cfg(unix)]
#[test]
fn marker_output_does_not_follow_symlinks() {
    use std::os::unix::fs::symlink;

    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join(CHECK_STDOUT_FILE), b"host secret").unwrap();
    std::fs::create_dir_all(root.path().join(CHECK_MARKER_DIR)).unwrap();
    symlink(
        outside.path().join(CHECK_STDOUT_FILE),
        root.path().join(CHECK_MARKER_DIR).join(CHECK_STDOUT_FILE),
    )
    .unwrap();
    let output = read_check_output(root.path(), Some(0), false);
    assert!(output.stdout.is_empty());
    assert_eq!(output.exit_code, 0);

    let linked_root = tempfile::tempdir().unwrap();
    symlink(outside.path(), linked_root.path().join(CHECK_MARKER_DIR)).unwrap();
    let output = read_check_output(linked_root.path(), Some(0), false);
    assert!(output.stdout.is_empty());
    assert_eq!(output.exit_code, 0);
}

#[test]
fn marker_output_is_bounded() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let marker = root.join(CHECK_MARKER_DIR);
    std::fs::create_dir(&marker).unwrap();
    std::fs::write(
        marker.join(CHECK_STDOUT_FILE),
        vec![b'a'; MAX_STDOUT_BYTES + 4096],
    )
    .unwrap();
    let output = read_check_output(root, None, false);
    assert_eq!(output.stdout.len(), MAX_STDOUT_BYTES);
    assert_eq!(output.exit_code, -1, "no file and no helper status");
    assert_eq!(output.digest.len(), 64);
}

#[test]
fn a_timed_out_run_falls_back_to_the_helper_status() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    std::fs::create_dir_all(root.join(CHECK_MARKER_DIR)).unwrap();
    let output = read_check_output(root, Some(137), true);
    assert!(output.timed_out);
    assert_eq!(output.exit_code, 137);
    assert!(output.stdout.is_empty());
    assert!(output.stderr.is_empty());
    assert_eq!(read_check_output(root, None, true).exit_code, -1);
}

#[test]
fn the_fixture_runner_is_only_selected_by_its_feature_and_value() {
    assert!(fixture_selected_with(true, Some("fixture")));
    assert!(fixture_selected_with(true, Some(" fixture\n")));
    assert!(!fixture_selected_with(false, Some("fixture")));
    assert!(!fixture_selected_with(true, Some("other")));
    assert!(!fixture_selected_with(true, None));
}

#[test]
fn the_fixture_output_is_deterministic_and_reads_the_script() {
    let quiet = fixture_output("echo hello\n");
    assert_eq!(quiet.exit_code, 0);
    assert_eq!(quiet.stdout, "fixture: echo hello");
    assert_eq!(quiet.stdout, fixture_output("echo hello\n").stdout);
    assert_eq!(quiet.digest, fixture_output("echo hello\n").digest);
    assert!(!quiet.timed_out);

    let failing = fixture_output("exit 1\n");
    assert_eq!(failing.exit_code, 1);
    assert_eq!(failing.stdout, "fixture: exit 1");
    assert_ne!(failing.digest, quiet.digest);
}

#[test]
fn the_fixture_answers_for_the_owner_script_behind_a_generated_driver() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    std::fs::create_dir_all(root.join("checks")).unwrap();
    std::fs::write(root.join("checks/check-1.py"), "exit 1\n").unwrap();
    std::fs::write(root.join("checks/check-1.driver.py"), "import builtins\n").unwrap();

    // The harness runs the driver; the fixture reports what the owner wrote.
    assert_eq!(
        fixture_script_text(root, "checks/check-1.driver.py"),
        "exit 1\n"
    );
    assert_eq!(
        fixture_output(&fixture_script_text(root, "checks/check-1.driver.py")).exit_code,
        1
    );
    // The owner's own path is unchanged.
    assert_eq!(fixture_script_text(root, "checks/check-1.py"), "exit 1\n");
    // A driver with no owner script beside it answers with the driver text, and
    // a missing file answers with its path, exactly as before.
    std::fs::write(root.join("checks/orphan.driver.py"), "import builtins\n").unwrap();
    assert_eq!(
        fixture_script_text(root, "checks/orphan.driver.py"),
        "import builtins\n"
    );
    assert_eq!(
        fixture_script_text(root, "checks/missing.driver.py"),
        "checks/missing.driver.py"
    );
}

#[test]
fn the_owner_script_of_a_driver_is_the_program_harness_pair() {
    let stem = "0190a4c2-7d55-7c0a-9a3f-1b2c3d4e5f60";
    let owner = format!("checks/{stem}.py");
    // Pins the fixture's suffixes to the harness that writes the driver.
    let driver = crate::bots::program::driver_path(&owner).unwrap();
    assert_eq!(owner_script_of_driver(&driver), Some(owner.clone()));
    assert_eq!(owner_script_of_driver(&owner), None);
    assert_eq!(
        owner_script_of_driver(&format!("checks/{stem}.driver.sh")),
        None
    );
    assert_eq!(owner_script_of_driver("check-1.driver.py"), None);
    assert_eq!(owner_script_of_driver("checks/.driver.py"), None);
}

#[test]
fn the_check_launch_keeps_isolation_and_selects_network_language() {
    let layout = WorkspaceLayout::new(std::path::Path::new("/nowhere"), "ws-check");
    let offline = check_run_spec(
        &layout,
        2,
        2_048,
        4_096,
        "checks/abc.sh",
        CheckLanguage::Sh,
        NetworkMode::None,
    );
    assert!(matches!(offline.network, NetworkMode::None));
    assert!(offline.seed_dir.is_none(), "a check gets no seed directory");
    assert_eq!(offline.user, "root");
    assert_eq!(offline.image, CHECK_WORKSPACE_IMAGE);
    assert_ne!(
        offline.image, WORKSPACE_IMAGE,
        "a check runs in its own image: the coding image has no python3"
    );
    assert_eq!(
        offline.env,
        vec![
            ("HOME".to_owned(), "/workspace".to_owned()),
            (
                "PATH".to_owned(),
                "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin".to_owned()
            ),
            ("LANG".to_owned(), "C.UTF-8".to_owned()),
        ],
        "exactly HOME, PATH and LANG: no provider or credential variable"
    );
    assert_eq!(offline.command[0], "/bin/sh");
    assert_eq!(offline.command[1], "-lc");
    assert_eq!(
        offline.command[2],
        check_wrapper("checks/abc.sh", CheckLanguage::Sh)
    );
    assert_eq!(offline.command.len(), 3);
    assert_eq!(offline.workspace_root, layout.root());
    assert_eq!(offline.home, layout.home());

    let networked = check_run_spec(
        &layout,
        2,
        2_048,
        4_096,
        "checks/abc.py",
        CheckLanguage::Python,
        NetworkMode::Nat,
    );
    assert!(matches!(networked.network, NetworkMode::Nat));
    assert!(networked.command[2].contains("python3 -I checks/abc.py"));
    assert_eq!(networked.env, offline.env);
}

#[test]
fn a_check_workspace_title_names_the_bot() {
    assert_eq!(check_workspace_title("Alpha"), "Checks · Alpha");
    assert_eq!(check_workspace_title("  Alpha  "), "Checks · Alpha");
    assert_eq!(check_workspace_title(""), "Checks");
    assert_eq!(check_workspace_title("\u{0}\u{1}"), "Checks");
}

#[tokio::test]
async fn a_missing_runtime_is_reported_as_unavailable() {
    let directory = tempfile::tempdir().unwrap();
    let data_dir = directory.path().to_path_buf();
    let store = Store::open(data_dir.join("eggui.sqlite3")).await.unwrap();
    // No fake runtime is installed, so `run` fails before any VM work.
    let supervisor = WorkspaceSupervisor::new(
        &data_dir,
        store.clone(),
        RuntimeManager::for_tests(data_dir.join("coding").join("runtime")),
    );
    let bot = store.create_bot(Some("Alpha".into())).await.unwrap();
    let workspace = supervisor
        .ensure_check_workspace(&bot.id, "Alpha")
        .await
        .unwrap();
    let layout = WorkspaceLayout::new(supervisor.workspaces_dir(), &workspace.id);
    std::fs::create_dir_all(layout.root().join("checks")).unwrap();
    std::fs::write(layout.root().join("checks/abc.sh"), b"exit 0\n").unwrap();
    let error = supervisor
        .run_check_once(
            &workspace,
            "checks/abc.sh",
            CheckLanguage::Sh,
            NetworkMode::None,
            Duration::from_secs(5),
        )
        .await
        .unwrap_err();
    assert_eq!(error, CheckRunError::RuntimeUnavailable);
    assert_eq!(supervisor.running_count().await, 0);
}

#[tokio::test]
async fn ensure_check_workspace_is_one_stopped_check_row() {
    let (_directory, store, supervisor) = fixture().await;
    let bot = store.create_bot(Some("Alpha".into())).await.unwrap();
    let first = supervisor
        .ensure_check_workspace(&bot.id, "Alpha")
        .await
        .unwrap();
    assert_eq!(first.kind, "check");
    assert_eq!(first.title, "Checks · Alpha");
    assert_eq!(first.state, "stopped");
    assert!(first.conversation_id.is_none());
    let layout_root = supervisor.workspaces_dir().join(&first.id).join("root");
    assert!(layout_root.is_dir());
    assert!(
        !supervisor
            .workspaces_dir()
            .join(&first.id)
            .join("home.ext4")
            .exists()
    );
    assert_eq!(supervisor.running_count().await, 0, "no VM is started");

    let mapped = store
        .bot_check_workspace(bot.id.clone())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(mapped.workspace.id, first.id);

    let again = supervisor
        .ensure_check_workspace(&bot.id, "Renamed")
        .await
        .unwrap();
    assert_eq!(again.id, first.id, "the mapping is idempotent");
    assert_eq!(again.title, "Checks · Alpha", "the first title is kept");
    assert_eq!(store.list_coding_workspaces(false).await.unwrap().len(), 1);
}

#[tokio::test]
async fn ensure_check_workspace_respects_the_live_limit() {
    let (directory, store, supervisor) = fixture().await;
    let bot = store.create_bot(Some("Alpha".into())).await.unwrap();
    store.set_coding_max_workspaces(1).await.unwrap();
    let owner = directory.path().join("owner");
    store
        .create_coding_workspace(NewCodingWorkspace {
            id: "ws-owner".into(),
            title: "Owner".into(),
            conversation_id: None,
            root_path: owner.join("root").display().to_string(),
            home_path: owner.join("home.ext4").display().to_string(),
            runtime_version: None,
        })
        .await
        .unwrap();
    let error = supervisor
        .ensure_check_workspace(&bot.id, "Alpha")
        .await
        .unwrap_err();
    assert_eq!(error, WorkspaceError::Limit);
    assert!(
        store
            .bot_check_workspace(bot.id.clone())
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(store.list_coding_workspaces(false).await.unwrap().len(), 1);
}

#[tokio::test]
async fn a_held_workspace_lock_defers_the_check_as_busy() {
    let (_directory, store, supervisor) = fixture().await;
    let bot = store.create_bot(Some("Alpha".into())).await.unwrap();
    let workspace = supervisor
        .ensure_check_workspace(&bot.id, "Alpha")
        .await
        .unwrap();
    let held = supervisor.hold_lock_for_test(&workspace.id).await;
    let error = supervisor
        .run_check_once(
            &workspace,
            "checks/abc.sh",
            CheckLanguage::Sh,
            NetworkMode::None,
            Duration::from_secs(5),
        )
        .await
        .unwrap_err();
    assert_eq!(error, CheckRunError::Busy);
    drop(held);
    assert_eq!(supervisor.running_count().await, 0);
}

#[tokio::test]
async fn a_coding_workspace_is_never_run_as_a_check() {
    let (_directory, store, supervisor) = fixture().await;
    let view = supervisor.create(Some("Coding"), None).await.unwrap();
    let row = store
        .get_coding_workspace(view.id.clone())
        .await
        .unwrap()
        .unwrap();
    let error = supervisor
        .run_check_once(
            &row,
            "checks/abc.sh",
            CheckLanguage::Sh,
            NetworkMode::None,
            Duration::from_secs(5),
        )
        .await
        .unwrap_err();
    assert!(
        matches!(error, CheckRunError::Failed(message) if message.contains("check workspace")),
        "a coding workspace is refused"
    );
    assert_eq!(supervisor.running_count().await, 0);
}

#[tokio::test]
async fn a_missing_script_fails_before_any_vm_starts() {
    let (directory, store, supervisor) = fixture().await;
    let bot = store.create_bot(Some("Alpha".into())).await.unwrap();
    let workspace = supervisor
        .ensure_check_workspace(&bot.id, "Alpha")
        .await
        .unwrap();
    let error = supervisor
        .run_check_once(
            &workspace,
            "checks/does-not-exist.sh",
            CheckLanguage::Sh,
            NetworkMode::None,
            Duration::from_secs(5),
        )
        .await
        .unwrap_err();
    assert_eq!(error.code(), "check_failed");
    let message = error.message();
    assert!(!message.contains(&directory.path().display().to_string()));
    assert_eq!(supervisor.running_count().await, 0);
}

// ---- Live qualification (ignored by default) ------------------------

/// Acceptance on a real VM: the check workspace has Python 3, reaches a
/// host-served URL under nat, and cannot reach it under none.
///
/// Ignored by default: it needs the installed eggui-vm runtime and the check
/// image, which is pulled on first use.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "boots a real VM; needs the installed runtime and image store"]
async fn live_python_check_network_is_bounded_by_the_selected_mode() {
    let runtime_root = live_runtime_root();
    let server = live_host_server("live-marker");
    let port = server.port();
    let directory = tempfile::tempdir().unwrap();
    let data_dir = directory.path().to_path_buf();
    let store = Store::open(data_dir.join("eggui.sqlite3")).await.unwrap();
    let supervisor = WorkspaceSupervisor::new(
        &data_dir,
        store.clone(),
        RuntimeManager::for_tests(runtime_root),
    )
    .with_boot_timeout(Duration::from_secs(180));
    let bot = store.create_bot(Some("Live network".into())).await.unwrap();
    let workspace = supervisor
        .ensure_check_workspace(&bot.id, "Live network")
        .await
        .unwrap();
    let layout = WorkspaceLayout::new(supervisor.workspaces_dir(), &workspace.id);
    std::fs::create_dir_all(layout.root().join("checks")).unwrap();
    let script = format!(
        r#"import sys
import urllib.request
print("PYTHON_OK " + sys.version.split()[0])
try:
    with urllib.request.urlopen("http://192.168.64.1:{port}/marker", timeout=15) as response:
        body = response.read(200).decode("utf-8", "replace")
    print("NAT_OK" if "live-marker" in body else "NAT_NO_MARKER " + body[:80])
except Exception as error:
    print("NAT_FAILED " + type(error).__name__ + " " + str(error)[:120])
"#
    );
    std::fs::write(layout.root().join("checks/abc.py"), script).unwrap();

    let networked = supervisor
        .run_check_once(
            &workspace,
            "checks/abc.py",
            CheckLanguage::Python,
            NetworkMode::Nat,
            Duration::from_secs(180),
        )
        .await
        .expect("the networked check runs");
    println!(
        "nat: exit={} stdout={:?} stderr={:?}",
        networked.exit_code, networked.stdout, networked.stderr
    );
    assert_eq!(networked.exit_code, 0, "{}", networked.stderr);
    assert!(
        networked.stdout.contains("PYTHON_OK"),
        "{}",
        networked.stdout
    );
    assert!(networked.stdout.contains("NAT_OK"), "{}", networked.stdout);

    let offline = supervisor
        .run_check_once(
            &workspace,
            "checks/abc.py",
            CheckLanguage::Python,
            NetworkMode::None,
            Duration::from_secs(180),
        )
        .await
        .expect("the offline check runs");
    println!(
        "none: exit={} stdout={:?} stderr={:?}",
        offline.exit_code, offline.stdout, offline.stderr
    );
    assert_eq!(offline.exit_code, 0, "{}", offline.stderr);
    assert!(offline.stdout.contains("PYTHON_OK"), "{}", offline.stdout);
    assert!(offline.stdout.contains("NAT_FAILED"), "{}", offline.stdout);
    assert!(!offline.stdout.contains("NAT_OK"), "{}", offline.stdout);
}
