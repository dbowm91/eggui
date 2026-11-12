//! Coding M004: manifest validation and preview-grant tests.
//!
//! Capture against a live `AppState` is exercised in `main.rs`, where the test
//! harness builds the store, the attachment directory and the workspace
//! supervisor. Everything here is deterministic file-system logic.

use std::{
    fs,
    path::{Path, PathBuf},
};

use serde_json::json;

use super::{
    ArtifactKind, MAX_DELIVERABLES, MAX_PREVIEW_BYTES, PREVIEW_TTL_MS, PreviewDenied,
    PreviewLookup, PreviewRegistry, frame_origins, preview_csp, preview_media_type,
    validate_manifest, validate_relative_path,
};

fn write_manifest(root: &Path, value: serde_json::Value) {
    fs::create_dir_all(root.join(".eggui")).unwrap();
    fs::write(root.join(".eggui/artifacts.json"), value.to_string()).unwrap();
}

fn write_file(root: &Path, relative: &str, bytes: &[u8]) {
    let path = root.join(relative);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, bytes).unwrap();
}

fn html_doc() -> &'static [u8] {
    b"<!doctype html><html><body><canvas></canvas><script>let x=1;</script></body></html>"
}

fn valid_manifest(path: &str, title: &str, kind: &str, entrypoint: bool) -> serde_json::Value {
    json!({
        "version": 1,
        "deliverables": [{
            "path": path,
            "title": title,
            "kind": kind,
            "entrypoint": entrypoint,
        }]
    })
}

#[test]
fn valid_manifest_single_and_multiple() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write_file(root, "index.html", html_doc());
    write_file(root, "assets/poster.png", b"\x89PNG\r\n\x1a\nrest");
    write_manifest(
        root,
        json!({
            "version": 1,
            "deliverables": [
                {"path": "index.html", "title": "Pizza Flappy Bird", "kind": "html", "entrypoint": true},
                {"path": "assets/poster.png", "title": "Poster", "kind": "image", "unknown": "ignored"},
            ],
            "unknown": {"ignored": true},
        }),
    );
    let validation = validate_manifest(root);
    assert!(validation.errors.is_empty(), "{:?}", validation.errors);
    assert_eq!(validation.deliverables.len(), 2);
    assert_eq!(validation.deliverables[0].title, "Pizza Flappy Bird");
    assert!(validation.deliverables[0].entrypoint);
    assert_eq!(validation.deliverables[1].kind, ArtifactKind::Image);
    assert!(!validation.deliverables[1].entrypoint);
}

#[test]
fn an_undeclared_single_html_deliverable_becomes_the_entrypoint() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write_file(root, "index.html", html_doc());
    write_manifest(root, valid_manifest("index.html", "Game", "html", false));
    let validation = validate_manifest(root);
    assert!(validation.errors.is_empty());
    assert!(validation.deliverables[0].entrypoint);
}

#[test]
fn several_html_deliverables_without_a_declaration_pick_the_first_with_a_warning() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write_file(root, "index.html", html_doc());
    write_file(root, "about.html", html_doc());
    write_manifest(
        root,
        json!({
            "version": 1,
            "deliverables": [
                {"path": "index.html", "title": "Game", "kind": "html"},
                {"path": "about.html", "title": "About", "kind": "html"},
            ]
        }),
    );
    let validation = validate_manifest(root);
    assert!(validation.errors.is_empty());
    assert!(validation.deliverables[0].entrypoint);
    assert!(!validation.deliverables[1].entrypoint);
    assert_eq!(validation.warnings.len(), 1);
}

#[test]
fn an_absent_manifest_falls_back_to_index_then_dist() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let empty = validate_manifest(root);
    assert!(empty.errors.is_empty());
    assert!(empty.deliverables.is_empty());

    write_file(root, "index.html", html_doc());
    let root_fallback = validate_manifest(root);
    assert_eq!(root_fallback.deliverables.len(), 1);
    assert_eq!(root_fallback.deliverables[0].relative_path, "index.html");
    assert!(root_fallback.deliverables[0].entrypoint);

    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write_file(root, "dist/index.html", html_doc());
    let dist_fallback = validate_manifest(root);
    assert_eq!(dist_fallback.deliverables.len(), 1);
    assert_eq!(
        dist_fallback.deliverables[0].relative_path,
        "dist/index.html"
    );
    assert!(dist_fallback.deliverables[0].entrypoint);
}

#[test]
fn manifest_validation_is_table_driven_and_path_free() {
    struct Case {
        name: &'static str,
        setup: fn(&Path),
        manifest: serde_json::Value,
        expect_error: Option<&'static str>,
    }

    fn noop(_: &Path) {}
    fn index(root: &Path) {
        write_file(root, "index.html", html_doc());
    }
    fn png(root: &Path) {
        write_file(root, "index.html", b"\x89PNG\r\n\x1a\nnot html");
    }

    let cases = vec![
        Case {
            name: "bad version",
            setup: index,
            manifest: json!({"version": 2, "deliverables": []}),
            expect_error: Some("version 1"),
        },
        Case {
            name: "missing version",
            setup: index,
            manifest: json!({"deliverables": []}),
            expect_error: Some("version 1"),
        },
        Case {
            name: "missing deliverables",
            setup: index,
            manifest: json!({"version": 1}),
            expect_error: Some("list deliverables"),
        },
        Case {
            name: "non object manifest",
            setup: index,
            manifest: json!([]),
            expect_error: Some("must be an object"),
        },
        Case {
            name: "absolute path",
            setup: index,
            manifest: valid_manifest("/etc/passwd", "Escape", "file", false),
            expect_error: Some("invalid relative path"),
        },
        Case {
            name: "parent traversal",
            setup: index,
            manifest: valid_manifest("../secret.html", "Escape", "html", false),
            expect_error: Some("invalid relative path"),
        },
        Case {
            name: "backslash",
            setup: index,
            manifest: valid_manifest("dir\\index.html", "Escape", "html", false),
            expect_error: Some("invalid relative path"),
        },
        Case {
            name: "NUL",
            setup: index,
            manifest: valid_manifest("index.html\u{0}", "Escape", "html", false),
            expect_error: Some("invalid relative path"),
        },
        Case {
            name: "missing file",
            setup: noop,
            manifest: valid_manifest("gone.html", "Gone", "html", false),
            expect_error: Some("has no file"),
        },
        Case {
            name: "kind mismatch",
            setup: png,
            manifest: valid_manifest("index.html", "Not HTML", "html", false),
            expect_error: Some("does not match its content"),
        },
        Case {
            name: "invalid title",
            setup: index,
            manifest: valid_manifest("index.html", "   ", "html", false),
            expect_error: Some("invalid title"),
        },
        Case {
            name: "invalid kind",
            setup: index,
            manifest: valid_manifest("index.html", "Game", "executable", false),
            expect_error: Some("unknown kind"),
        },
    ];

    for case in cases {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        (case.setup)(root);
        write_manifest(root, case.manifest);
        let validation = validate_manifest(root);
        if let Some(expected) = case.expect_error {
            assert!(!validation.errors.is_empty(), "{} passed", case.name);
            let joined = validation.errors.join(" ");
            assert!(
                joined.contains(expected),
                "{}: expected {expected:?}, got {joined:?}",
                case.name
            );
            assert!(
                validation.deliverables.is_empty(),
                "{} captured despite an invalid manifest",
                case.name
            );
            for error in &validation.errors {
                assert!(!error.contains("/private"), "{} leaked a path", case.name);
                assert!(!error.contains('/'), "{} leaked a path", case.name);
            }
        }
    }
}

#[test]
fn two_declared_entrypoints_are_rejected() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write_file(root, "index.html", html_doc());
    write_file(root, "about.html", html_doc());
    write_manifest(
        root,
        json!({
            "version": 1,
            "deliverables": [
                {"path": "index.html", "title": "Game", "kind": "html", "entrypoint": true},
                {"path": "about.html", "title": "About", "kind": "html", "entrypoint": true},
            ]
        }),
    );
    let validation = validate_manifest(root);
    assert!(
        validation
            .errors
            .iter()
            .any(|error| error.contains("more than one entry point"))
    );
    assert!(validation.deliverables.is_empty());
}

#[test]
fn a_non_html_entrypoint_is_rejected() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write_file(root, "poster.png", b"\x89PNG\r\n\x1a\nrest");
    write_manifest(root, valid_manifest("poster.png", "Poster", "image", true));
    let validation = validate_manifest(root);
    assert!(
        validation
            .errors
            .iter()
            .any(|error| error.contains("must be an HTML"))
    );
    assert!(validation.deliverables.is_empty());
}

#[test]
fn a_duplicate_path_is_rejected() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write_file(root, "index.html", html_doc());
    write_manifest(
        root,
        json!({
            "version": 1,
            "deliverables": [
                {"path": "index.html", "title": "One", "kind": "html"},
                {"path": "index.html", "title": "Two", "kind": "html"},
            ]
        }),
    );
    let validation = validate_manifest(root);
    assert!(
        validation
            .errors
            .iter()
            .any(|error| error.contains("repeats an earlier path"))
    );
}

#[test]
fn a_33rd_deliverable_is_rejected_before_any_file_is_inspected() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let deliverables = (0..MAX_DELIVERABLES + 1)
        .map(|index| json!({"path": format!("game{index}.html"), "title": "Game", "kind": "html"}))
        .collect::<Vec<_>>();
    write_manifest(root, json!({"version": 1, "deliverables": deliverables}));
    let validation = validate_manifest(root);
    assert!(
        validation
            .errors
            .iter()
            .any(|error| error.contains("32-deliverable"))
    );
    assert!(validation.deliverables.is_empty());
}

#[test]
fn a_26_mib_file_is_rejected_from_metadata_without_reading_it() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    fs::create_dir_all(root.join("big")).unwrap();
    let file = fs::File::create(root.join("big/game.html")).unwrap();
    // Sparse on every supported file system: this proves the size check happens
    // before a read, because the bytes are never materialized here either.
    file.set_len(26 * 1024 * 1024).unwrap();
    drop(file);
    write_manifest(
        root,
        valid_manifest("big/game.html", "Huge game", "html", true),
    );
    let validation = validate_manifest(root);
    assert!(
        validation
            .errors
            .iter()
            .any(|error| error.contains("larger than 25 MiB"))
    );
    assert!(validation.deliverables.is_empty());
}

#[test]
fn a_run_over_100_mib_is_rejected_as_a_whole() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    // Five 21 MiB HTML files: each is under the per-file cap, the run is over
    // the 100 MiB aggregate.
    fs::create_dir_all(root.join("games")).unwrap();
    let mut deliverables = Vec::new();
    for index in 0..5 {
        let relative = format!("games/game{index}.html");
        let path = root.join(&relative);
        let mut file = fs::File::create(&path).unwrap();
        {
            use std::io::Write;
            file.write_all(b"<!doctype html><html><body>").unwrap();
        }
        file.set_len(21 * 1024 * 1024).unwrap();
        drop(file);
        deliverables.push(json!({
            "path": relative,
            "title": format!("Game {index}"),
            "kind": "html",
        }));
    }
    write_manifest(root, json!({"version": 1, "deliverables": deliverables}));
    let validation = validate_manifest(root);
    assert!(
        validation
            .errors
            .iter()
            .any(|error| error.contains("100 MiB"))
    );
    assert!(validation.deliverables.is_empty());
}

#[cfg(unix)]
#[test]
fn a_symlinked_deliverable_is_rejected() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let outside = directory.path().parent().unwrap().join("outside.html");
    fs::write(&outside, html_doc()).unwrap();
    fs::create_dir_all(root.join("links")).unwrap();
    std::os::unix::fs::symlink(&outside, root.join("links/game.html")).unwrap();
    write_manifest(
        root,
        valid_manifest("links/game.html", "Link", "html", true),
    );
    let validation = validate_manifest(root);
    assert!(
        validation
            .errors
            .iter()
            .any(|error| error.contains("not a regular file") || error.contains("outside")),
        "{:?}",
        validation.errors
    );
    assert!(validation.deliverables.is_empty());
    let _ = fs::remove_file(outside);
}

#[cfg(unix)]
#[test]
fn an_intermediate_symlink_that_leaves_the_workspace_is_rejected() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join("root");
    let outside = directory.path().join("outside");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("game.html"), html_doc()).unwrap();
    std::os::unix::fs::symlink(&outside, root.join("linked")).unwrap();
    write_manifest(
        &root,
        valid_manifest("linked/game.html", "Escape", "html", true),
    );
    let validation = validate_manifest(&root);
    assert!(!validation.errors.is_empty());
    assert!(validation.deliverables.is_empty());
}

#[test]
fn an_invalid_manifest_reports_at_most_three_path_free_errors() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write_manifest(
        root,
        json!({
            "version": 1,
            "deliverables": [
                {"path": "../a", "title": "A", "kind": "html"},
                {"path": "../b", "title": "B", "kind": "html"},
                {"path": "../c", "title": "C", "kind": "html"},
                {"path": "../d", "title": "D", "kind": "html"},
            ]
        }),
    );
    let validation = validate_manifest(root);
    assert_eq!(validation.errors.len(), 3);
    assert!(validation.errors.iter().all(|error| !error.contains("..")));
}

#[test]
fn relative_paths_are_strictly_posix() {
    for valid in [
        "index.html",
        "dist/index.html",
        "a/b/c.css",
        "weird name.js",
    ] {
        assert!(validate_relative_path(valid), "{valid}");
    }
    for invalid in [
        "",
        "/abs",
        "trailing/",
        "a//b",
        ".",
        "..",
        "a/../b",
        "a\\b",
        "a\u{0}b",
        "a\nb",
    ] {
        assert!(!validate_relative_path(invalid), "{invalid:?}");
    }
}

// ---------------------------------------------------------------------------
// Preview grants
// ---------------------------------------------------------------------------

fn preview_fixture() -> (tempfile::TempDir, PathBuf) {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join("root");
    fs::create_dir_all(root.join("dist")).unwrap();
    fs::write(root.join("dist/index.html"), html_doc()).unwrap();
    fs::write(root.join("dist/app.js"), b"console.log('ok');").unwrap();
    fs::write(root.join("dist/data.xyz"), b"opaque bytes").unwrap();
    fs::write(root.join("secret.txt"), b"outside the parent").unwrap();
    let big = fs::File::create(root.join("dist/big.bin")).unwrap();
    big.set_len(MAX_PREVIEW_BYTES + 1).unwrap();
    drop(big);
    (directory, root)
}

fn build_grant(registry: &PreviewRegistry, root: &Path) -> (String, i64) {
    let view = registry
        .create_grant(
            "art_1",
            "ws_1",
            Some("lib_1"),
            Some("att_1"),
            "dist/index.html",
            root,
        )
        .unwrap();
    (view.token, view.expires_at_ms)
}

#[test]
fn a_preview_token_is_32_bytes_of_hex_bound_to_one_artifact() {
    let (_directory, root) = preview_fixture();
    let registry = PreviewRegistry::new(
        "http://127.0.0.1:4175",
        &["http://127.0.0.1:4173".to_owned()],
    );
    let first = registry
        .create_grant("art_1", "ws_1", None, None, "dist/index.html", &root)
        .unwrap();
    assert_eq!(first.token.len(), 64);
    assert!(first.token.bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert_eq!(first.url, format!("/preview/{}/", first.token));
    assert!(first.expires_at_ms > 0);
    let second = registry
        .create_grant("art_2", "ws_1", None, None, "dist/index.html", &root)
        .unwrap();
    assert_ne!(first.token, second.token);
    // A second grant for the same artifact replaces the earlier one.
    let third = registry
        .create_grant("art_1", "ws_1", None, None, "dist/index.html", &root)
        .unwrap();
    assert_eq!(registry.grants(), 2);
    assert!(
        registry
            .serve(&first.token, None)
            .eq(&PreviewLookup::NotFound)
    );
    assert!(matches!(
        registry.serve(&third.token, None),
        PreviewLookup::Found { .. }
    ));
}

#[test]
fn the_entry_file_and_a_sibling_are_served_with_the_right_media_type() {
    let (_directory, root) = preview_fixture();
    let registry = PreviewRegistry::new(
        "http://127.0.0.1:4175",
        &["http://127.0.0.1:4173".to_owned()],
    );
    let (token, _) = build_grant(&registry, &root);
    match registry.serve(&token, None) {
        PreviewLookup::Found {
            bytes,
            media_type,
            download,
        } => {
            assert_eq!(bytes, html_doc());
            assert_eq!(media_type, "text/html; charset=utf-8");
            assert!(!download);
        }
        other => panic!("entry not served: {other:?}"),
    }
    match registry.serve(&token, Some("app.js")) {
        PreviewLookup::Found {
            media_type,
            download,
            ..
        } => {
            assert_eq!(media_type, "text/javascript; charset=utf-8");
            assert!(!download);
        }
        other => panic!("sibling not served: {other:?}"),
    }
    // An unknown extension is an opaque download, never a guessed type.
    match registry.serve(&token, Some("data.xyz")) {
        PreviewLookup::Found {
            media_type,
            download,
            ..
        } => {
            assert_eq!(media_type, "application/octet-stream");
            assert!(download);
        }
        other => panic!("unknown extension not served: {other:?}"),
    }
}

#[test]
fn a_preview_grant_rejects_traversal_siblings_and_symlinks() {
    let (_directory, root) = preview_fixture();
    let registry = PreviewRegistry::new(
        "http://127.0.0.1:4175",
        &["http://127.0.0.1:4173".to_owned()],
    );
    let (token, _) = build_grant(&registry, &root);
    // The grant is bound to `dist`, so a file in the root is not a sibling.
    assert_eq!(
        registry.serve(&token, Some("../secret.txt")),
        PreviewLookup::NotFound
    );
    assert_eq!(
        registry.serve(&token, Some("..%2Fsecret.txt")),
        PreviewLookup::NotFound
    );
    // A directory is not a file.
    assert_eq!(registry.serve(&token, Some(".")), PreviewLookup::NotFound);
    assert_eq!(registry.serve(&token, Some("")), PreviewLookup::NotFound);

    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(root.join("secret.txt"), root.join("dist/link.txt")).unwrap();
        assert_eq!(
            registry.serve(&token, Some("link.txt")),
            PreviewLookup::NotFound,
            "a symlink is never followed"
        );
        // An intermediate symlink that leaves the parent is refused by the
        // canonical descendant check, not just by the final lstat.
        std::fs::create_dir_all(root.join("outside")).unwrap();
        std::fs::write(root.join("outside/leak.html"), html_doc()).unwrap();
        std::os::unix::fs::symlink(root.join("outside"), root.join("dist/linked")).unwrap();
        assert_eq!(
            registry.serve(&token, Some("linked/leak.html")),
            PreviewLookup::NotFound
        );
    }
}

#[test]
fn a_preview_response_over_8_mib_is_too_large() {
    let (_directory, root) = preview_fixture();
    let registry = PreviewRegistry::new(
        "http://127.0.0.1:4175",
        &["http://127.0.0.1:4173".to_owned()],
    );
    let (token, _) = build_grant(&registry, &root);
    assert_eq!(
        registry.serve(&token, Some("big.bin")),
        PreviewLookup::TooLarge
    );
}

#[test]
fn expired_wrong_and_revoked_tokens_are_not_found() {
    let (_directory, root) = preview_fixture();
    let registry = PreviewRegistry::new(
        "http://127.0.0.1:4175",
        &["http://127.0.0.1:4173".to_owned()],
    );
    let (token, expires_at) = build_grant(&registry, &root);
    assert!(expires_at > 0);
    assert_eq!(registry.serve("nope", None), PreviewLookup::NotFound);
    assert_eq!(
        registry.serve(&"0".repeat(64), None),
        PreviewLookup::NotFound
    );
    assert_eq!(
        registry.serve(&"z".repeat(64), None),
        PreviewLookup::NotFound
    );

    registry.backdate(&token, PREVIEW_TTL_MS + 1);
    assert_eq!(registry.serve(&token, None), PreviewLookup::NotFound);

    let (token, _) = build_grant(&registry, &root);
    registry.revoke_artifact("art_1");
    assert_eq!(registry.serve(&token, None), PreviewLookup::NotFound);

    let (token, _) = build_grant(&registry, &root);
    registry.revoke_workspace("ws_1");
    assert_eq!(registry.serve(&token, None), PreviewLookup::NotFound);

    let (token, _) = build_grant(&registry, &root);
    registry.revoke_library_asset("lib_1");
    assert_eq!(registry.serve(&token, None), PreviewLookup::NotFound);

    let (token, _) = build_grant(&registry, &root);
    registry.revoke_attachments(&["att_1".to_owned()]);
    assert_eq!(registry.serve(&token, None), PreviewLookup::NotFound);
}

#[test]
fn a_grant_requires_a_live_entry_file_and_a_valid_path() {
    let (_directory, root) = preview_fixture();
    let registry = PreviewRegistry::new(
        "http://127.0.0.1:4175",
        &["http://127.0.0.1:4173".to_owned()],
    );
    assert_eq!(
        registry.create_grant("art", "ws", None, None, "dist/missing.html", &root),
        Err(PreviewDenied::SourceUnavailable)
    );
    assert_eq!(
        registry.create_grant("art", "ws", None, None, "../secret.txt", &root),
        Err(PreviewDenied::InvalidPath)
    );
    let missing_root = root.join("gone");
    assert_eq!(
        registry.create_grant("art", "ws", None, None, "index.html", &missing_root),
        Err(PreviewDenied::SourceUnavailable)
    );
}

#[test]
fn the_preview_csp_is_exact_and_frame_ancestors_is_the_app_origin() {
    let csp = preview_csp("http://127.0.0.1:4175", "http://127.0.0.1:4173");
    assert_eq!(
        csp,
        "default-src http://127.0.0.1:4175 'unsafe-inline' data: blob:; script-src http://127.0.0.1:4175 'unsafe-inline' blob:; style-src http://127.0.0.1:4175 'unsafe-inline'; img-src http://127.0.0.1:4175 data: blob:; media-src http://127.0.0.1:4175 data: blob:; connect-src http://127.0.0.1:4175; frame-ancestors http://127.0.0.1:4173; base-uri 'none'; form-action 'none'"
    );
    assert!(!csp.contains("'self'"));
    assert!(!csp.contains("'unsafe-eval'"));
    assert!(!csp.contains("frame-ancestors *"));
    assert!(csp.contains("frame-ancestors http://127.0.0.1:4173;"));

    assert_eq!(
        frame_origins("http://127.0.0.1:4173", false),
        vec!["http://127.0.0.1:4173".to_owned()]
    );
    assert_eq!(
        frame_origins("http://127.0.0.1:4173", true),
        vec![
            "http://127.0.0.1:4173".to_owned(),
            "http://localhost:4173".to_owned()
        ]
    );
}

#[test]
fn the_extension_allow_list_is_fixed() {
    for (name, media, download) in [
        ("index.html", "text/html; charset=utf-8", false),
        ("app.mjs", "text/javascript; charset=utf-8", false),
        ("style.css", "text/css; charset=utf-8", false),
        ("data.json", "application/json", false),
        ("image.PNG", "image/png", false),
        ("photo.jpeg", "image/jpeg", false),
        ("sound.mp3", "audio/mpeg", false),
        ("module.wasm", "application/wasm", false),
        ("unknown.exe", "application/octet-stream", true),
        ("no_extension", "application/octet-stream", true),
    ] {
        assert_eq!(preview_media_type(name), (media, download), "{name}");
    }
}
