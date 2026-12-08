//! Coding M009 workspace tool tests: the path guard, every bound, atomic
//! write, edit semantics, search filters, the exec wrapper contract and the
//! one-shot exec lifecycle against the shell fake runtime.

use std::{path::PathBuf, time::Duration};

use eggui_store::Store;

use super::runtime_manager::RuntimeManager;
use super::supervisor::WorkspaceSupervisor;
use super::test_support::{FakeBehavior, install_fake_runtime};
use super::tools::{
    self, MAX_ACTIVITY_CHARS, MAX_ARGV, MAX_EXECS_PER_RUN, MAX_LIST_ENTRIES, MAX_OUTPUT_BYTES,
    MAX_READ_BYTES_PER_CALL, MAX_READ_BYTES_PER_RUN, MAX_SEARCH_RESULTS, MAX_WRITE_BYTES_PER_RUN,
    WorkspaceToolBudget, WorkspaceToolError, WriteMode,
};
use super::workspace::WorkspacePaths;

// ---- file-tool fixtures ---------------------------------------------------

struct Root {
    _directory: tempfile::TempDir,
    path: PathBuf,
    guard: WorkspacePaths,
}

fn root() -> Root {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("root");
    std::fs::create_dir_all(&path).unwrap();
    let guard = WorkspacePaths::new(path.clone()).unwrap();
    Root {
        _directory: directory,
        path,
        guard,
    }
}

#[test]
fn guard_refuses_escapes_and_accepts_a_nested_path() {
    let root = root();
    // A valid nested path is created inside the root.
    let write = tools::write_file(
        &root.guard,
        "notes/deep/todo.md",
        b"# todo\n",
        WriteMode::Create,
    )
    .unwrap();
    assert!(write.created);
    assert_eq!(write.bytes_written, 7);
    assert!(root.path.join("notes/deep/todo.md").is_file());
    let read = tools::read_file(&root.guard, "notes/deep/todo.md", 0, 64).unwrap();
    assert_eq!(read.text, "# todo\n");

    // `..`, an absolute path and a NUL byte are refused before any IO.
    assert_eq!(
        tools::read_file(&root.guard, "../etc/passwd", 0, 64).unwrap_err(),
        WorkspaceToolError::InvalidPath("That workspace path is not valid.".to_owned())
    );
    assert!(matches!(
        tools::read_file(&root.guard, "/etc/passwd", 0, 64),
        Err(WorkspaceToolError::InvalidPath(_))
    ));
    assert!(matches!(
        tools::read_file(&root.guard, "notes/\u{0}todo", 0, 64),
        Err(WorkspaceToolError::InvalidPath(_))
    ));

    // A symlinked final component is never followed, and a symlinked
    // intermediate directory is refused.
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink("/etc/passwd", root.path.join("escape")).unwrap();
        assert_eq!(
            tools::read_file(&root.guard, "escape", 0, 64).unwrap_err(),
            WorkspaceToolError::NotFound
        );
        std::fs::write(root.path.join("other.txt"), b"safe").unwrap();
        symlink(root.path.join("other.txt"), root.path.join("link.txt")).unwrap();
        assert_eq!(
            tools::read_file(&root.guard, "link.txt", 0, 64).unwrap_err(),
            WorkspaceToolError::NotFound
        );
        symlink("/etc", root.path.join("etc")).unwrap();
        assert!(matches!(
            tools::read_file(&root.guard, "etc/passwd", 0, 64),
            Err(WorkspaceToolError::InvalidPath(_))
        ));
        // Writing through a symlink is refused too.
        assert!(matches!(
            tools::write_file(&root.guard, "escape", b"x", WriteMode::Overwrite),
            Err(WorkspaceToolError::InvalidPath(_))
        ));
    }

    // A name the API cannot round-trip is not advertised, so it is unreachable.
    // APFS refuses to create such a name at all; where the filesystem allows it
    // (Linux CI) the listing must not expose it.
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt as _;
        let name = std::ffi::OsString::from_vec(vec![b'f', 0xff]);
        if std::fs::write(root.path.join(&name), b"secret").is_ok() {
            let (entries, _) = tools::list_tree(&root.guard, "", 1).unwrap();
            assert!(entries.iter().all(|entry| entry["name"] != "f\u{fffd}"));
        }
    }
}

#[test]
fn list_is_bounded_and_reports_depth() {
    let root = root();
    tools::write_file(&root.guard, "a/b/c/deep.txt", b"x", WriteMode::Create).unwrap();
    tools::write_file(&root.guard, "a/shallow.txt", b"x", WriteMode::Create).unwrap();

    let (depth_one, _) = tools::list_tree(&root.guard, "", 1).unwrap();
    assert_eq!(depth_one.len(), 1);
    assert_eq!(depth_one[0]["path"], "a");
    assert_eq!(depth_one[0]["kind"], "dir");

    // `depth` counts returned levels: three levels of entries, never four.
    let (depth_three, _) = tools::list_tree(&root.guard, "", 3).unwrap();
    let paths = depth_three
        .iter()
        .map(|entry| entry["path"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    assert!(paths.contains(&"a/b/c".to_owned()));
    assert!(!paths.contains(&"a/b/c/deep.txt".to_owned()));
    let (inside, _) = tools::list_tree(&root.guard, "a/b/c", 1).unwrap();
    assert_eq!(inside[0]["path"], "a/b/c/deep.txt");

    // Depth is clamped, never unbounded.
    let (clamped, _) = tools::list_tree(&root.guard, "", 9).unwrap();
    assert_eq!(clamped.len(), depth_three.len());

    for index in 0..(MAX_LIST_ENTRIES + 20) {
        std::fs::write(root.path.join(format!("f{index:04}")), b"x").unwrap();
    }
    let (capped, truncated) = tools::list_tree(&root.guard, "", 1).unwrap();
    assert_eq!(capped.len(), MAX_LIST_ENTRIES);
    assert!(truncated);

    assert_eq!(
        tools::list_tree(&root.guard, "missing", 1).unwrap_err(),
        WorkspaceToolError::NotFound
    );
}

#[test]
fn read_returns_digest_and_continuation_offsets() {
    let root = root();
    tools::write_file(&root.guard, "hello.txt", b"hello world", WriteMode::Create).unwrap();

    let whole = tools::read_file(&root.guard, "hello.txt", 0, 1024).unwrap();
    assert_eq!(whole.text, "hello world");
    assert_eq!(whole.bytes, 11);
    assert_eq!(whole.received, 11);
    assert!(!whole.truncated);
    assert_eq!(whole.next_offset, None);
    assert_eq!(whole.sha256, tools::sha256_hex(b"hello world"));

    let tail = tools::read_file(&root.guard, "hello.txt", 6, 5).unwrap();
    assert_eq!(tail.text, "world");
    assert!(!tail.truncated);

    let head = tools::read_file(&root.guard, "hello.txt", 0, 4).unwrap();
    assert_eq!(head.text, "hell");
    assert!(head.truncated);
    assert_eq!(head.next_offset, Some(4));
    assert_eq!(head.sha256, tools::sha256_hex(b"hell"));

    // A byte offset past the end reads as empty, honestly.
    let past = tools::read_file(&root.guard, "hello.txt", 99, 4).unwrap();
    assert_eq!(past.text, "");
    assert!(!past.truncated);

    // A binary file is refused, not decoded.
    tools::write_file(&root.guard, "bin.dat", b"\x00\x01\x02", WriteMode::Create).unwrap();
    assert_eq!(
        tools::read_file(&root.guard, "bin.dat", 0, 64).unwrap_err(),
        WorkspaceToolError::Binary
    );
    assert_eq!(
        tools::read_file(&root.guard, "missing.txt", 0, 64).unwrap_err(),
        WorkspaceToolError::NotFound
    );
    assert_eq!(
        tools::read_file(&root.guard, "", 0, 64).unwrap_err(),
        WorkspaceToolError::Argument("`path` is required.".to_owned())
    );
}

#[test]
fn read_caps_one_call_at_128_kib() {
    let root = root();
    let content = vec![b'a'; MAX_READ_BYTES_PER_CALL + 4096];
    tools::write_file(&root.guard, "big.txt", &content, WriteMode::Create).unwrap();
    let read = tools::read_file(&root.guard, "big.txt", 0, 10 * 1024 * 1024).unwrap();
    assert_eq!(read.received, MAX_READ_BYTES_PER_CALL);
    assert!(read.truncated);
    assert_eq!(read.bytes, content.len() as u64);
}

#[test]
fn write_modes_refuse_and_replace_atomically() {
    let root = root();
    let first = tools::write_file(&root.guard, "notes.md", b"one", WriteMode::Create).unwrap();
    assert!(first.created);
    assert_eq!(first.bytes_written, 3);

    // `create` refuses an existing file and leaves it untouched.
    assert_eq!(
        tools::write_file(&root.guard, "notes.md", b"two", WriteMode::Create).unwrap_err(),
        WorkspaceToolError::Exists
    );
    assert_eq!(
        std::fs::read_to_string(root.path.join("notes.md")).unwrap(),
        "one"
    );

    let replaced =
        tools::write_file(&root.guard, "notes.md", b"two", WriteMode::Overwrite).unwrap();
    assert!(!replaced.created);
    assert_eq!(
        std::fs::read_to_string(root.path.join("notes.md")).unwrap(),
        "two"
    );

    let appended =
        tools::write_file(&root.guard, "notes.md", b"+three", WriteMode::Append).unwrap();
    assert!(!appended.created);
    assert_eq!(
        std::fs::read_to_string(root.path.join("notes.md")).unwrap(),
        "two+three"
    );

    // A directory target is refused for every mode.
    std::fs::create_dir(root.path.join("dir")).unwrap();
    assert!(matches!(
        tools::write_file(&root.guard, "dir", b"x", WriteMode::Overwrite),
        Err(WorkspaceToolError::InvalidPath(_))
    ));
    // Parent directories are created only inside the root.
    assert!(matches!(
        tools::write_file(&root.guard, "../escape.txt", b"x", WriteMode::Create),
        Err(WorkspaceToolError::InvalidPath(_))
    ));
    assert!(!root.path.parent().unwrap().join("escape.txt").exists());
}

#[cfg(unix)]
#[test]
fn a_failed_write_leaves_the_old_file_intact() {
    use std::os::unix::fs::PermissionsExt as _;
    let root = root();
    tools::write_file(&root.guard, "guarded.txt", b"old", WriteMode::Create).unwrap();
    let directory = root.path.clone();
    std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o500)).unwrap();
    let failed = tools::write_file(&root.guard, "guarded.txt", b"new", WriteMode::Overwrite);
    std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(
        failed.unwrap_err(),
        WorkspaceToolError::Failed("That file could not be written.".to_owned())
    );
    assert_eq!(
        std::fs::read_to_string(root.path.join("guarded.txt")).unwrap(),
        "old"
    );
}

#[test]
fn edit_requires_exactly_one_match_and_writes_nothing_on_failure() {
    let root = root();
    tools::write_file(
        &root.guard,
        "src/app.rs",
        b"alpha beta alpha\n",
        WriteMode::Create,
    )
    .unwrap();
    let before = std::fs::read(root.path.join("src/app.rs")).unwrap();

    let edit = tools::edit_file(
        &root.guard,
        "src/app.rs",
        "beta",
        "BETA",
        false,
        MAX_WRITE_BYTES_PER_RUN,
    )
    .unwrap();
    assert_eq!(edit.replacements, 1);
    assert_ne!(edit.before_sha256, edit.after_sha256);
    assert_eq!(edit.after_sha256, tools::sha256_hex(b"alpha BETA alpha\n"));
    assert_eq!(edit.before_sha256, tools::sha256_hex(&before));
    assert_eq!(
        std::fs::read_to_string(root.path.join("src/app.rs")).unwrap(),
        "alpha BETA alpha\n"
    );

    // Zero matches write nothing.
    assert_eq!(
        tools::edit_file(
            &root.guard,
            "src/app.rs",
            "gamma",
            "x",
            false,
            MAX_WRITE_BYTES_PER_RUN
        )
        .unwrap_err(),
        WorkspaceToolError::NoMatch
    );
    // Several matches are ambiguous unless `replace_all` is set.
    assert_eq!(
        tools::edit_file(
            &root.guard,
            "src/app.rs",
            "alpha",
            "x",
            false,
            MAX_WRITE_BYTES_PER_RUN
        )
        .unwrap_err(),
        WorkspaceToolError::Ambiguous
    );
    assert_eq!(
        std::fs::read_to_string(root.path.join("src/app.rs")).unwrap(),
        "alpha BETA alpha\n"
    );
    let all = tools::edit_file(
        &root.guard,
        "src/app.rs",
        "alpha",
        "x",
        true,
        MAX_WRITE_BYTES_PER_RUN,
    )
    .unwrap();
    assert_eq!(all.replacements, 2);
    assert_eq!(
        std::fs::read_to_string(root.path.join("src/app.rs")).unwrap(),
        "x BETA x\n"
    );

    assert!(matches!(
        tools::edit_file(
            &root.guard,
            "src/app.rs",
            "",
            "x",
            false,
            MAX_WRITE_BYTES_PER_RUN
        ),
        Err(WorkspaceToolError::Argument(_))
    ));
}

#[test]
fn storage_preflight_sizes_replacements_without_mutating_files() {
    let root = root();
    tools::write_file(&root.guard, "target.txt", b"old", WriteMode::Create).unwrap();
    assert_eq!(
        tools::existing_write_file_size(&root.guard, "target.txt", WriteMode::Overwrite).unwrap(),
        Some(3)
    );
    assert_eq!(
        tools::existing_write_file_size(&root.guard, "target.txt", WriteMode::Append).unwrap(),
        Some(3)
    );
    assert_eq!(
        tools::existing_write_file_size(&root.guard, "new/deep.txt", WriteMode::Create).unwrap(),
        None
    );
    assert_eq!(
        tools::existing_write_file_size(&root.guard, "target.txt", WriteMode::Create).unwrap_err(),
        WorkspaceToolError::Exists
    );

    assert_eq!(
        tools::preview_edit_sizes(
            &root.guard,
            "target.txt",
            "old",
            "replacement",
            false,
            MAX_WRITE_BYTES_PER_RUN,
        )
        .unwrap(),
        (3, 11)
    );
    assert_eq!(
        std::fs::read(root.path.join("target.txt")).unwrap(),
        b"old",
        "quota preflight must not mutate the file"
    );
}

#[test]
fn edit_refuses_before_writing_when_the_run_budget_is_short() {
    let root = root();
    tools::write_file(&root.guard, "budget.txt", b"one", WriteMode::Create).unwrap();
    // A 4-byte result cannot fit a 3-byte allowance, so nothing is written.
    let refused = tools::edit_file(&root.guard, "budget.txt", "one", "four", false, 3);
    assert_eq!(
        refused.unwrap_err(),
        WorkspaceToolError::Budget("This run has used its 4 MiB workspace write budget.")
    );
    assert_eq!(
        std::fs::read_to_string(root.path.join("budget.txt")).unwrap(),
        "one"
    );
}

#[test]
fn search_handles_literal_regex_glob_and_bounds() {
    let root = root();
    tools::write_file(
        &root.guard,
        "src/a.rs",
        b"fn main() {}\nlet value = 42;\n",
        WriteMode::Create,
    )
    .unwrap();
    tools::write_file(
        &root.guard,
        "src/b.ts",
        b"const value = 7;\n",
        WriteMode::Create,
    )
    .unwrap();
    tools::write_file(&root.guard, "bin.dat", b"value\x00", WriteMode::Create).unwrap();

    let literal = tools::search_files(&root.guard, "value", true, None, 100).unwrap();
    let paths = literal
        .matches
        .iter()
        .map(|hit| (hit.path.clone(), hit.line))
        .collect::<Vec<_>>();
    assert_eq!(
        paths,
        vec![("src/a.rs".to_owned(), 2), ("src/b.ts".to_owned(), 1)]
    );
    assert!(literal.matches[0].excerpt.contains("value = 42"));
    assert_eq!(literal.files_skipped, 1, "the binary file is skipped");

    let regex = tools::search_files(&root.guard, r"value\s*=\s*\d+", false, None, 100).unwrap();
    assert_eq!(regex.matches.len(), 2);

    let rs = tools::search_files(&root.guard, "value", true, Some("**/*.rs"), 100).unwrap();
    assert_eq!(rs.matches.len(), 1);
    assert_eq!(rs.matches[0].path, "src/a.rs");
    // `*` never crosses a separator: the whole relative path is matched.
    let flat = tools::search_files(&root.guard, "value", true, Some("*.rs"), 100).unwrap();
    assert!(flat.matches.is_empty());

    let capped = tools::search_files(&root.guard, "value", true, None, 1).unwrap();
    assert_eq!(capped.matches.len(), 1);
    assert!(capped.truncated);

    assert!(matches!(
        tools::search_files(&root.guard, "value(", false, None, 10),
        Err(WorkspaceToolError::Argument(_))
    ));
    assert!(matches!(
        tools::search_files(&root.guard, "", true, None, 10),
        Err(WorkspaceToolError::Argument(_))
    ));
}

#[test]
fn search_caps_excerpts_and_skips_large_files() {
    let root = root();
    let line = format!("value {}\n", "x".repeat(200));
    let content = line.repeat(200);
    tools::write_file(
        &root.guard,
        "many.txt",
        content.as_bytes(),
        WriteMode::Create,
    )
    .unwrap();
    let search = tools::search_files(&root.guard, "value", true, None, MAX_SEARCH_RESULTS).unwrap();
    assert!(search.truncated);
    let bytes: usize = search.matches.iter().map(|hit| hit.excerpt.len()).sum();
    assert!(
        bytes < 20 * 1024,
        "the excerpt budget stops the scan: {bytes}"
    );

    let large = vec![b'z'; 1024 * 1024 + 1];
    std::fs::write(root.path.join("large.txt"), &large).unwrap();
    let after = tools::search_files(&root.guard, "zzz", true, None, 10).unwrap();
    assert!(after.matches.is_empty());
    assert_eq!(after.files_skipped, 1);
}

#[test]
fn exec_wrapper_keeps_arguments_out_of_the_script_body() {
    let wrapper = tools::exec_wrapper("/workspace/.eggui-exec/3f2a", "/workspace");
    assert_eq!(
        wrapper,
        "cd '/workspace' && \"$@\" > '/workspace/.eggui-exec/3f2a/stdout' 2> '/workspace/.eggui-exec/3f2a/stderr'; code=$?; printf '%s' \"$code\" > '/workspace/.eggui-exec/3f2a/exit'; exit \"$code\""
    );
    assert!(!wrapper.contains("printf hello"), "argv stays positional");
    // A cwd containing a quote cannot end the quoted string.
    let quoted = tools::exec_wrapper("/workspace/.eggui-exec/x", "/workspace/it's here");
    assert!(quoted.contains("cd '/workspace/it'\\''s here' &&"));

    assert_eq!(tools::guest_directory("").unwrap(), "/workspace");
    assert_eq!(
        tools::guest_directory("src/deep").unwrap(),
        "/workspace/src/deep"
    );
    assert!(matches!(
        tools::guest_directory("../etc"),
        Err(WorkspaceToolError::InvalidPath(_))
    ));

    let capture = tools::exec_capture_relative();
    assert!(capture.starts_with(".eggui-exec/"));
    assert_eq!(capture.rsplit('/').next().unwrap().len(), 36);
}

#[test]
fn exec_output_is_bounded_and_refuses_symlinks() {
    let root = root();
    let directory = root.path.join(".eggui-exec").join("run");
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join("stdout"), b"hello\n").unwrap();
    std::fs::write(directory.join("stderr"), b"warn\n").unwrap();
    std::fs::write(directory.join("exit"), b"0").unwrap();
    let output = tools::read_exec_output(&root.path, ".eggui-exec/run", None, false, 1234);
    assert_eq!(output.exit_code, 0);
    assert_eq!(output.stdout, "hello\n");
    assert_eq!(output.stderr, "warn\n");
    assert!(!output.truncated);
    assert!(!output.timed_out);
    assert_eq!(output.elapsed_ms, 1234);
    assert_eq!(
        output.digest,
        super::check_runner::output_digest(b"hello\n", b"warn\n")
    );

    // A timeout reports -1 regardless of the capture and keeps partial text.
    let timed_out = tools::read_exec_output(&root.path, ".eggui-exec/run", Some(1), true, 5);
    assert_eq!(timed_out.exit_code, -1);
    assert!(timed_out.timed_out);
    assert_eq!(timed_out.stdout, "hello\n");

    // A missing exit file falls back to the helper status.
    std::fs::remove_file(directory.join("exit")).unwrap();
    let fallback = tools::read_exec_output(&root.path, ".eggui-exec/run", Some(7), false, 1);
    assert_eq!(fallback.exit_code, 7);

    // An oversized stream is capped and flagged.
    std::fs::write(directory.join("stdout"), vec![b'a'; MAX_OUTPUT_BYTES + 10]).unwrap();
    let capped = tools::read_exec_output(&root.path, ".eggui-exec/run", None, false, 1);
    assert_eq!(capped.stdout.len(), MAX_OUTPUT_BYTES);
    assert!(capped.truncated);

    // A capture file that is a symlink is refused, not followed.
    #[cfg(unix)]
    {
        std::fs::remove_file(directory.join("stdout")).unwrap();
        std::os::unix::fs::symlink("/etc/passwd", directory.join("stdout")).unwrap();
        let escaped = tools::read_exec_output(&root.path, ".eggui-exec/run", None, false, 1);
        assert_eq!(escaped.stdout, "");
    }
}

#[test]
fn argument_contract_is_closed() {
    let arguments = serde_json::json!({
        "argv": ["printf", "two words"],
        "cwd": "src",
        "timeout_ms": 5
    });
    let request = tools::parse_exec(arguments.as_object().unwrap()).unwrap();
    assert_eq!(request.argv, vec!["printf", "two words"]);
    assert_eq!(request.cwd, "src");
    assert_eq!(request.timeout, Duration::from_millis(1000));

    let clamp = serde_json::json!({"argv": ["x"], "timeout_ms": 10_000_000});
    assert_eq!(
        tools::parse_exec(clamp.as_object().unwrap())
            .unwrap()
            .timeout,
        Duration::from_millis(300_000)
    );

    for bad in [
        serde_json::json!({}),
        serde_json::json!({"argv": []}),
        serde_json::json!({"argv": [1]}),
        serde_json::json!({"argv": ["a", "b\u{0}"]}),
        serde_json::json!({"argv": ["x"], "timeout_ms": "soon"}),
    ] {
        assert!(
            tools::parse_exec(bad.as_object().unwrap()).is_err(),
            "{bad}"
        );
    }
    let too_many = serde_json::json!({
        "argv": (0..=MAX_ARGV).map(|index| index.to_string()).collect::<Vec<_>>()
    });
    assert!(tools::parse_exec(too_many.as_object().unwrap()).is_err());
}

#[test]
fn activity_labels_are_one_line_and_bounded() {
    assert_eq!(
        tools::activity_label("workspace_read", r#"{"path":"docs/readme.md"}"#),
        "read docs/readme.md"
    );
    assert_eq!(
        tools::activity_label("workspace_exec", r#"{"argv":["npm","test"]}"#),
        "exec npm test"
    );
    assert_eq!(tools::activity_label("workspace_list", "{}"), "list");
    let long = tools::activity_label(
        "workspace_read",
        &format!(r#"{{"path":"{}"}}"#, "a".repeat(400)),
    );
    assert_eq!(long.chars().count(), MAX_ACTIVITY_CHARS);
    let control = tools::activity_label("workspace_read", r#"{"path":"a\nb\tc"}"#);
    assert!(!control.chars().any(char::is_control), "{control}");
}

#[test]
fn budgets_stop_at_the_documented_limits() {
    let mut budget = WorkspaceToolBudget::default();
    assert_eq!(budget.read_allowance().unwrap(), MAX_READ_BYTES_PER_RUN);
    budget.read_bytes = MAX_READ_BYTES_PER_RUN;
    assert_eq!(
        budget.read_allowance().unwrap_err().code(),
        "budget_exhausted"
    );

    let mut budget = WorkspaceToolBudget::default();
    assert_eq!(budget.write_allowance().unwrap(), MAX_WRITE_BYTES_PER_RUN);
    budget.written_bytes = MAX_WRITE_BYTES_PER_RUN;
    assert_eq!(
        budget.write_allowance().unwrap_err().code(),
        "budget_exhausted"
    );

    let mut budget = WorkspaceToolBudget::default();
    assert_eq!(budget.exec_allowance().unwrap(), Duration::from_secs(600));
    budget.execs = MAX_EXECS_PER_RUN;
    assert_eq!(
        budget.exec_allowance().unwrap_err().code(),
        "budget_exhausted"
    );
    budget.execs = 0;
    budget.exec_ms = 600_000;
    assert_eq!(
        budget.exec_allowance().unwrap_err().code(),
        "budget_exhausted"
    );
}

// ---- supervisor + one-shot exec ------------------------------------------

type Fixture = (tempfile::TempDir, Store, WorkspaceSupervisor, PathBuf);

async fn fixture(behavior: Option<FakeBehavior>) -> Fixture {
    let directory = tempfile::tempdir().unwrap();
    let data_dir = directory.path().to_path_buf();
    let store = Store::open(data_dir.join("eggui.sqlite3")).await.unwrap();
    let runtime_root = data_dir.join("coding").join("runtime");
    let args_log = match behavior {
        Some(behavior) => install_fake_runtime(&runtime_root, behavior),
        None => runtime_root.join("missing-args.log"),
    };
    let runtime = RuntimeManager::for_tests(runtime_root);
    let supervisor = WorkspaceSupervisor::new(&data_dir, store.clone(), runtime)
        .with_boot_timeout(Duration::from_secs(10));
    (directory, store, supervisor, args_log)
}

fn row_root(directory: &tempfile::TempDir, id: &str) -> PathBuf {
    directory
        .path()
        .join("coding")
        .join("workspaces")
        .join(id)
        .join("root")
}

#[tokio::test(flavor = "multi_thread")]
async fn file_tools_work_on_a_stopped_workspace() {
    let (_directory, store, supervisor, _args) = fixture(None).await;
    let workspace = supervisor.create(Some("Files"), None).await.unwrap();
    let id = workspace.id.clone();
    let before = store
        .get_coding_workspace(id.clone())
        .await
        .unwrap()
        .unwrap()
        .last_used_at_ms;

    supervisor
        .write_workspace_file(&id, "notes/todo.md", b"- write\n", WriteMode::Create)
        .await
        .unwrap();
    let read = supervisor
        .read_workspace_file(&id, "notes/todo.md", 0, 64)
        .await
        .unwrap();
    assert_eq!(read.text, "- write\n");
    let (entries, truncated) = supervisor.list_workspace_tree(&id, "", 2).await.unwrap();
    assert!(!truncated);
    assert_eq!(entries[0]["path"], "notes");
    let search = supervisor
        .search_workspace_files(&id, "write", true, None, 10)
        .await
        .unwrap();
    assert_eq!(search.matches.len(), 1);
    let edit = supervisor
        .edit_workspace_file(
            &id,
            "notes/todo.md",
            "- write",
            "- done",
            false,
            MAX_WRITE_BYTES_PER_RUN,
        )
        .await
        .unwrap();
    assert_eq!(edit.replacements, 1);

    let row = store
        .get_coding_workspace(id.clone())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.state, "stopped", "a file tool never starts the VM");
    assert!(row.last_used_at_ms >= before);
    assert_eq!(supervisor.running_count().await, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_written_before_a_restart_is_readable_after_it() {
    let directory = tempfile::tempdir().unwrap();
    let data_dir = directory.path().to_path_buf();
    let store = Store::open(data_dir.join("eggui.sqlite3")).await.unwrap();
    let runtime_root = data_dir.join("coding").join("runtime");
    let id = {
        let supervisor = WorkspaceSupervisor::new(
            &data_dir,
            store.clone(),
            RuntimeManager::for_tests(runtime_root.clone()),
        );
        let workspace = supervisor.create(Some("Restart"), None).await.unwrap();
        supervisor
            .write_workspace_file(
                &workspace.id,
                "notes/kept.md",
                b"survives",
                WriteMode::Create,
            )
            .await
            .unwrap();
        workspace.id
    };
    // A new supervisor sees the same host files and the same row: nothing about
    // a file tool lives in memory, and the workspace was never started.
    let restarted = WorkspaceSupervisor::new(
        &data_dir,
        store.clone(),
        RuntimeManager::for_tests(runtime_root),
    );
    let read = restarted
        .read_workspace_file(&id, "notes/kept.md", 0, 64)
        .await
        .unwrap();
    assert_eq!(read.text, "survives");
    assert_eq!(
        store.get_coding_workspace(id).await.unwrap().unwrap().state,
        "stopped"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_held_lock_a_coding_turn_and_a_deleting_row_are_busy() {
    let (_directory, store, supervisor, _args) = fixture(None).await;
    let workspace = supervisor.create(Some("Busy"), None).await.unwrap();
    let id = workspace.id.clone();

    let held = supervisor.hold_lock_for_test(&id).await;
    assert_eq!(
        supervisor
            .read_workspace_file(&id, "x", 0, 10)
            .await
            .unwrap_err(),
        WorkspaceToolError::Busy
    );
    drop(held);

    // A long CodeGG turn holds the active marker without the lock.
    let turn = supervisor.hold_active(&id).await;
    assert_eq!(
        supervisor
            .write_workspace_file(&id, "x", b"y", WriteMode::Create)
            .await
            .unwrap_err(),
        WorkspaceToolError::Busy
    );
    drop(turn);

    store
        .set_coding_workspace_state(id.clone(), "deleting", None)
        .await
        .unwrap();
    assert_eq!(
        supervisor
            .list_workspace_tree(&id, "", 1)
            .await
            .unwrap_err(),
        WorkspaceToolError::NotFound
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn exec_runs_one_guest_command_and_stops_the_vm() {
    let (directory, store, supervisor, args_log) = fixture(Some(FakeBehavior::Hold)).await;
    let workspace = supervisor.create(Some("Exec"), None).await.unwrap();
    let id = workspace.id.clone();
    let root = row_root(&directory, &id);
    let (_cancel_tx, cancel) = tokio::sync::watch::channel(false);

    let output = supervisor
        .run_command_once(
            &id,
            &["/bin/echo".into(), "two words".into(), "it's".into()],
            "",
            Duration::from_secs(20),
            &cancel,
        )
        .await
        .unwrap();
    assert_eq!(output.exit_code, 0);
    assert_eq!(output.stdout.trim_end(), "two words it's");
    assert!(!output.timed_out);
    assert!(!output.truncated);
    assert!(!root.join(".eggui-exec").exists(), "the capture is removed");
    assert_eq!(supervisor.running_count().await, 0);
    assert_eq!(
        store
            .get_coding_workspace(id.clone())
            .await
            .unwrap()
            .unwrap()
            .state,
        "stopped"
    );
    let args = std::fs::read_to_string(&args_log).unwrap();
    assert!(args.lines().any(|line| line == "nat"));
    assert!(args.lines().any(|line| line == "--network"));

    // A non-zero exit is carried through, not turned into a host error.
    let non_zero = supervisor
        .run_command_once(
            &id,
            &["/bin/sh".into(), "-c".into(), "exit 3".into()],
            "",
            Duration::from_secs(20),
            &cancel,
        )
        .await
        .unwrap();
    assert_eq!(non_zero.exit_code, 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn exec_caps_cwd_and_honours_the_network_mode() {
    let (directory, store, supervisor, args_log) = fixture(Some(FakeBehavior::Hold)).await;
    let workspace = supervisor.create(Some("Exec"), None).await.unwrap();
    let id = workspace.id.clone();
    let root = row_root(&directory, &id);
    std::fs::create_dir_all(root.join("src")).unwrap();
    store
        .set_coding_network_mode_setting("offline")
        .await
        .unwrap();
    let (_cancel_tx, cancel) = tokio::sync::watch::channel(false);

    // A cwd outside the workspace is refused before any VM work.
    let escapes = supervisor
        .run_command_once(
            &id,
            &["/bin/echo".into(), "x".into()],
            "../etc",
            Duration::from_secs(5),
            &cancel,
        )
        .await;
    assert!(matches!(
        escapes,
        Err(super::tools::ExecError::Tool(
            WorkspaceToolError::InvalidPath(_)
        ))
    ));
    assert!(!args_log.exists(), "no VM was started for a refused cwd");

    let output = supervisor
        .run_command_once(
            &id,
            &["/bin/pwd".into()],
            "src",
            Duration::from_secs(20),
            &cancel,
        )
        .await
        .unwrap();
    assert_eq!(output.exit_code, 0);
    assert!(output.stdout.trim_end().ends_with("/src"));
    // The workspace row had no network mode, so the Settings default applies.
    let args = std::fs::read_to_string(&args_log).unwrap();
    assert!(args.lines().any(|line| line == "none"));
    store
        .set_coding_network_mode_setting("allow")
        .await
        .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn exec_timeout_stops_the_vm_and_keeps_partial_output() {
    let (directory, store, supervisor, _args) = fixture(Some(FakeBehavior::Hold)).await;
    let workspace = supervisor.create(Some("Timeout"), None).await.unwrap();
    let id = workspace.id.clone();
    let root = row_root(&directory, &id);
    let (_cancel_tx, cancel) = tokio::sync::watch::channel(false);

    let output = supervisor
        .run_command_once(
            &id,
            &["/bin/sleep".into(), "10".into()],
            "",
            Duration::from_millis(600),
            &cancel,
        )
        .await
        .unwrap();
    assert!(output.timed_out);
    assert_eq!(output.exit_code, -1);
    assert!(!root.join(".eggui-exec").exists());
    assert_eq!(supervisor.running_count().await, 0);
    assert_eq!(
        store
            .get_coding_workspace(id.clone())
            .await
            .unwrap()
            .unwrap()
            .state,
        "stopped"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn exec_cancellation_stops_the_vm_and_returns_no_result() {
    let (directory, _store, supervisor, _args) = fixture(Some(FakeBehavior::Hold)).await;
    let workspace = supervisor.create(Some("Cancel"), None).await.unwrap();
    let id = workspace.id.clone();
    let root = row_root(&directory, &id);
    let (cancel_tx, cancel) = tokio::sync::watch::channel(false);
    let runner = tokio::spawn({
        let supervisor = supervisor.clone();
        let id = id.clone();
        async move {
            supervisor
                .run_command_once(
                    &id,
                    &["/bin/sleep".into(), "10".into()],
                    "",
                    Duration::from_secs(30),
                    &cancel,
                )
                .await
        }
    });
    tokio::time::sleep(Duration::from_millis(400)).await;
    cancel_tx.send(true).unwrap();
    let outcome = tokio::time::timeout(Duration::from_secs(15), runner)
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(outcome, Err(super::tools::ExecError::Cancelled)));
    assert!(!root.join(".eggui-exec").exists());
    assert_eq!(supervisor.running_count().await, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn exec_is_busy_behind_a_running_coding_helper() {
    let (_directory, _store, supervisor, _args) = fixture(Some(FakeBehavior::Hold)).await;
    let workspace = supervisor.create(Some("Busy"), None).await.unwrap();
    let id = workspace.id.clone();
    supervisor.start(&id).await.unwrap();
    let (_cancel_tx, cancel) = tokio::sync::watch::channel(false);
    let outcome = supervisor
        .run_command_once(
            &id,
            &["/bin/echo".into(), "x".into()],
            "",
            Duration::from_secs(5),
            &cancel,
        )
        .await;
    assert!(matches!(
        outcome,
        Err(super::tools::ExecError::Tool(WorkspaceToolError::Busy))
    ));
    supervisor.stop(&id).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn exec_reports_unavailable_without_a_runtime() {
    let (_directory, _store, supervisor, _args) = fixture(None).await;
    let workspace = supervisor.create(Some("No runtime"), None).await.unwrap();
    let (_cancel_tx, cancel) = tokio::sync::watch::channel(false);
    let outcome = supervisor
        .run_command_once(
            &workspace.id,
            &["/bin/echo".into(), "x".into()],
            "",
            Duration::from_secs(5),
            &cancel,
        )
        .await;
    assert!(matches!(
        outcome,
        Err(super::tools::ExecError::Tool(
            WorkspaceToolError::Unavailable(_)
        ))
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn exec_rejects_a_bad_argument_vector_before_any_lock() {
    let (_directory, _store, supervisor, _args) = fixture(None).await;
    let workspace = supervisor.create(Some("Args"), None).await.unwrap();
    let (_cancel_tx, cancel) = tokio::sync::watch::channel(false);
    for argv in [Vec::new(), vec![String::new()], vec!["a\u{0}b".to_owned()]] {
        let outcome = supervisor
            .run_command_once(&workspace.id, &argv, "", Duration::from_secs(5), &cancel)
            .await;
        assert!(matches!(
            outcome,
            Err(super::tools::ExecError::Tool(WorkspaceToolError::Argument(
                _
            )))
        ));
    }
}

// ---- live qualification (ignored by default) -----------------------------

/// Coding M009 acceptance: exec p95 at most 5 s on the qualification host.
///
/// This is the only test that boots a real VM. It needs the installed
/// `eggui-vm` runtime and the pinned coding qualifications image, so it is
/// `#[ignore]`d. Run it with:
///
/// ```text
/// EGGUI_LIVE_RUNTIME_DIR=$HOME/.local/share/eggui/coding/runtime \
///   cargo test -p eggui-server --bin eggui coding::tools_tests::live_exec_latency \
///   -- --ignored --nocapture --test-threads=1
/// ```
#[tokio::test(flavor = "multi_thread")]
#[ignore = "boots a real VM; needs the installed runtime and image store"]
async fn live_exec_latency_measurement() {
    let runtime_root = std::env::var_os("EGGUI_LIVE_RUNTIME_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default())
                .join(".local/share/eggui/coding/runtime")
        });
    assert!(
        runtime_root.join("current").is_file(),
        "no runtime at {}",
        runtime_root.display()
    );
    let directory = tempfile::tempdir().unwrap();
    let data_dir = directory.path().to_path_buf();
    let store = Store::open(data_dir.join("eggui.sqlite3")).await.unwrap();
    let supervisor = WorkspaceSupervisor::new(
        &data_dir,
        store.clone(),
        RuntimeManager::for_tests(runtime_root),
    )
    .with_boot_timeout(Duration::from_secs(120));
    let workspace = supervisor.create(Some("Latency"), None).await.unwrap();
    let id = workspace.id.clone();
    let (_cancel_tx, cancel) = tokio::sync::watch::channel(false);

    // The first exec on a fresh workspace creates home.ext4, so it is reported
    // separately and excluded from the steady-state percentile.
    let cold_ms = live_measure(&supervisor, &id, &cancel, "cold").await;
    let mut warm = Vec::new();
    for index in 0..5 {
        warm.push(live_measure(&supervisor, &id, &cancel, &format!("warm {}", index + 1)).await);
    }
    warm.sort_unstable();
    let p50 = warm[warm.len() / 2];
    let p95 = warm[warm.len() - 1];
    println!("cold {cold_ms} ms; warm samples {warm:?}; p50 {p50} ms; p95 {p95} ms");
    assert!(
        p95 <= 5_000,
        "exec p95 is {p95} ms, above the 5 s qualification gate"
    );
}

async fn live_measure(
    supervisor: &WorkspaceSupervisor,
    id: &str,
    cancel: &tokio::sync::watch::Receiver<bool>,
    label: &str,
) -> u64 {
    let started = std::time::Instant::now();
    let output = supervisor
        .run_command_once(
            id,
            &["/bin/echo".into(), "hello from the guest".into()],
            "",
            Duration::from_secs(300),
            cancel,
        )
        .await
        .expect("the guest command runs");
    let elapsed = started.elapsed().as_millis() as u64;
    assert_eq!(output.exit_code, 0, "{label}: {:?}", output.stderr);
    assert_eq!(output.stdout.trim_end(), "hello from the guest");
    println!("{label}: {elapsed} ms");
    elapsed
}

// ---- A011 live qualification (ignored by default) ------------------------

/// A011 acceptance: a delegated child allocated `own` gets its own workspace,
/// boots nothing at delegation time, and the first exec boots exactly one
/// helper whose guest write lands in the child's own host tree.
///
/// This is the only test that boots a real VM on the delegation path. It needs
/// the installed `eggui-vm` runtime and the pinned coding image:
///
/// ```text
/// EGGUI_LIVE_RUNTIME_DIR=$HOME/.local/share/eggui/coding/runtime \
///   cargo test -p eggui-server --bin eggui \
///   coding::tools_tests::live_delegated_child_execs_in_its_own_tree \
///   -- --ignored --nocapture --test-threads=1
/// ```
#[tokio::test(flavor = "multi_thread")]
#[ignore = "boots a real VM; needs the installed runtime and image store"]
async fn live_delegated_child_execs_in_its_own_tree() {
    let runtime_root = std::env::var_os("EGGUI_LIVE_RUNTIME_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default())
                .join(".local/share/eggui/coding/runtime")
        });
    assert!(
        runtime_root.join("current").is_file(),
        "no runtime at {}",
        runtime_root.display()
    );
    let directory = tempfile::tempdir().unwrap();
    let data_dir = directory.path().to_path_buf();
    let store = Store::open(data_dir.join("eggui.sqlite3")).await.unwrap();
    let supervisor = WorkspaceSupervisor::new(
        &data_dir,
        store.clone(),
        RuntimeManager::for_tests(runtime_root),
    )
    .with_boot_timeout(Duration::from_secs(120));

    let bot = store
        .create_bot(Some("A011 live boot".into()))
        .await
        .unwrap();
    let root = store
        .get_agent_for_conversation(bot.conversation_id.clone())
        .await
        .unwrap()
        .unwrap();

    // Allocate the descriptor exactly as handle_delegate_agent does.
    let descriptor = supervisor
        .prepare_agent_workspace("Live child tree")
        .await
        .expect("the child workspace is allocated");
    let allocated_id = descriptor.id.clone();

    let delegated = store
        .delegate_agent(
            root.id.clone(),
            eggui_store::DelegateAgent {
                kind: "subagent".into(),
                lifetime: "ephemeral".into(),
                title: "Live child".into(),
                goal: "Prove the child owns its tree".into(),
                acceptance: "a guest write lands in the child host tree".into(),
                tools: None,
                tools_mode: None,
                workspace_mode: Some("own".into()),
                workspace: Some(descriptor),
                slot_budget: 1,
                budget_tokens: Some(250_000),
                budget_percent: None,
                deadline_ms: None,
                group_id: None,
                item_id: None,
                idempotency_key: "a011-live-boot".into(),
            },
            Vec::new(),
        )
        .await
        .expect("the delegation commits with its own workspace");

    let child = store
        .get_agent(delegated.agent_id.clone())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(child.workspace_mode, "own");
    assert_eq!(child.workspace_id.as_deref(), Some(allocated_id.as_str()));
    let allocated = store
        .get_coding_workspace(allocated_id.clone())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        allocated.state, "stopped",
        "allocation leaves the row stopped"
    );
    assert_eq!(
        allocated.conversation_id, child.conversation_id,
        "the workspace is bound to the child conversation"
    );
    assert_eq!(
        supervisor.running_count().await,
        0,
        "a delegation with own boots no VM"
    );

    // WP5: the first workspace_exec is what boots the VM. `start` is not used
    // because a persistent helper and a one-shot exec are mutually exclusive on
    // one workspace by design (run_command_once refuses while a helper is live).
    // Each one-shot exec spawns its own helper and stops it before returning, so
    // both calls below pay a full boot; the figures are a boot cost, not a
    // warm-path cost.
    let (_cancel_tx, cancel) = tokio::sync::watch::channel(false);
    let first_started = std::time::Instant::now();
    let output = supervisor
        .run_command_once(
            &allocated_id,
            &[
                "/bin/sh".into(),
                "-lc".into(),
                "printf a011-live > /workspace/a011-live.txt && cat /workspace/a011-live.txt"
                    .into(),
            ],
            "",
            Duration::from_secs(300),
            &cancel,
        )
        .await
        .expect("the guest command runs");
    let first_ms = first_started.elapsed().as_millis() as u64;
    assert_eq!(output.exit_code, 0, "{:?}", output.stderr);
    assert_eq!(output.stdout.trim(), "a011-live");
    assert_eq!(
        supervisor.running_count().await,
        0,
        "the one-shot exec releases its helper"
    );

    let second_started = std::time::Instant::now();
    let second = supervisor
        .run_command_once(
            &allocated_id,
            &[
                "/bin/sh".into(),
                "-lc".into(),
                "uname -a; cat /workspace/a011-live.txt".into(),
            ],
            "",
            Duration::from_secs(300),
            &cancel,
        )
        .await
        .expect("the second guest command runs");
    let second_ms = second_started.elapsed().as_millis() as u64;
    assert_eq!(second.exit_code, 0, "{:?}", second.stderr);
    let uname = second.stdout.lines().next().unwrap_or_default().to_owned();
    assert!(
        uname.contains("Linux"),
        "the command must run in the guest kernel, not the host: {uname}"
    );
    assert!(second.stdout.contains("a011-live"));
    println!("guest {uname}");

    let layout = super::workspace::WorkspaceLayout::new(supervisor.workspaces_dir(), &allocated_id);
    let written = layout.root().join("a011-live.txt");
    assert_eq!(
        std::fs::read_to_string(&written)
            .unwrap_or_else(|error| panic!("no host file at {}: {error}", written.display()))
            .trim(),
        "a011-live",
        "the guest write landed in the child's own host tree"
    );
    println!(
        "first exec incl. boot {first_ms} ms; second exec incl. boot {second_ms} ms; child {id} tree {}",
        layout.root().display(),
        id = allocated_id
    );
}
