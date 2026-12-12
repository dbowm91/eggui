//! Tests and validates the frozen production HTTP route contract.

use std::{collections::BTreeSet, fs, path::Path};

use eggui_core::KNOWN_CONTENT_PART_TYPES;
use regex::Regex;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RouteContract {
    method: String,
    path: String,
    class: String,
    response_body: String,
}

const ROUTE_TABLE: &str = include_str!("../../../schema/client-api-routes.json");
const APP_SOURCE: &str = include_str!("main.rs");

pub(crate) fn production_routes() -> Vec<(String, String)> {
    let app_start = APP_SOURCE
        .find("fn app(state: AppState) -> Router {")
        .expect("app route builder exists");
    let app_tail = &APP_SOURCE[app_start..];
    let app_end = app_tail
        .find("\n}\n\n#[derive(Clone)]\nstruct AttachmentStore")
        .expect("app route builder ends before AttachmentStore");
    let app = &app_tail[..app_end];
    let methods =
        Regex::new(r"\b(get|post|put|patch|delete)\s*\(").expect("route method regex compiles");
    let mut routes = Vec::new();
    let mut cursor = 0;

    while let Some(relative_start) = app[cursor..].find(".route(") {
        let start = cursor + relative_start;
        let open = start + ".route".len();
        let close = matching_close_paren(app, open).expect("route call is balanced");
        let call = &app[start..=close];
        let path = call
            .strip_prefix(".route(")
            .expect("route call starts with .route(")
            .trim_start()
            .strip_prefix('"')
            .and_then(|value| value.split_once('"'))
            .map(|(path, _)| path)
            .expect("route path is a string literal");
        if path.starts_with("/api/v1/") {
            for method in methods.captures_iter(call) {
                routes.push((method[1].to_ascii_uppercase(), path.to_owned()));
            }
        }
        cursor = close + 1;
    }
    routes
}

fn matching_close_paren(source: &str, open: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (offset, ch) in source[open..].char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '(' => depth += 1,
            ')' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(open + offset);
                }
            }
            _ => {}
        }
    }
    None
}

#[test]
fn every_production_method_and_path_matches_the_classified_route_table() {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Table {
        routes: Vec<RouteContract>,
    }

    let table: Table = serde_json::from_str(ROUTE_TABLE).expect("route table is valid JSON");
    let mut expected = BTreeSet::new();
    for route in &table.routes {
        assert!(
            matches!(route.class.as_str(), "domain" | "host"),
            "{}",
            route.path
        );
        assert!(
            matches!(route.response_body.as_str(), "json" | "sse" | "bytes"),
            "{}",
            route.path
        );
        assert!(
            expected.insert((route.method.clone(), route.path.clone())),
            "duplicate route: {} {}",
            route.method,
            route.path
        );
    }

    let actual: BTreeSet<_> = production_routes().into_iter().collect();
    assert_eq!(
        actual.len(),
        307,
        "production route-method pairs must stay explicitly inventoried"
    );
    assert_eq!(expected.len(), table.routes.len());
    let unlisted: Vec<_> = actual.difference(&expected).cloned().collect();
    let stale: Vec<_> = expected.difference(&actual).cloned().collect();
    assert!(
        unlisted.is_empty() && stale.is_empty(),
        "app() routes changed without updating the contract table; unlisted: {unlisted:?}; stale: {stale:?}"
    );
    assert_eq!(
        table
            .routes
            .iter()
            .map(|route| route.path.as_str())
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        246
    );

    assert!(
        table
            .routes
            .iter()
            .any(|route| route.path == "/api/v1/healthz" && route.class == "host")
    );
    assert!(
        table
            .routes
            .iter()
            .any(|route| route.path == "/api/v1/pets/{id}" && route.class == "domain")
    );
    assert!(
        table
            .routes
            .iter()
            .any(|route| route.path == "/api/v1/pets/{id}/spritesheet" && route.class == "host")
    );
}

fn source_files(directory: &Path, extensions: &[&str], files: &mut Vec<(String, String)>) {
    for entry in fs::read_dir(directory).expect("source directory is readable") {
        let entry = entry.expect("source directory entry is readable");
        let path = entry.path();
        if path.is_dir() {
            source_files(&path, extensions, files);
        } else if path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extensions.contains(&extension))
        {
            let text = fs::read_to_string(&path).expect("source file is UTF-8");
            files.push((path.display().to_string(), text));
        }
    }
}

#[test]
fn content_part_registry_covers_current_writers_and_web_branches() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut rust_files = Vec::new();
    source_files(
        &root.join("crates/eggui-core/src"),
        &["rs"],
        &mut rust_files,
    );
    source_files(
        &root.join("crates/eggui-server/src"),
        &["rs"],
        &mut rust_files,
    );
    let mut web_files = Vec::new();
    source_files(&root.join("web/src"), &["ts", "svelte"], &mut web_files);

    let known: BTreeSet<&str> = KNOWN_CONTENT_PART_TYPES.iter().copied().collect();
    assert_eq!(
        known.len(),
        14,
        "known part registry must not contain duplicates"
    );
    let schema_type = [
        "array", "boolean", "integer", "number", "null", "object", "string",
    ];
    let rust_part_types = Regex::new(r#""type"\s*:\s*"([a-z_]+)""#).unwrap();
    let mut observed_writers = BTreeSet::new();
    for (path, source) in &rust_files {
        // Unit-test fixtures intentionally include unknown/future part types.
        let production = source.split("#[cfg(test)]").next().unwrap_or_default();
        for capture in rust_part_types.captures_iter(production) {
            let kind = &capture[1];
            if schema_type.contains(&kind) {
                continue;
            }
            assert!(
                known.contains(kind),
                "Rust writer type {kind:?} in {path} is missing from the content-part model"
            );
            observed_writers.insert(kind.to_owned());
        }
    }

    let web_part_branch =
        Regex::new(r#"(?:part|item|candidate|record)\.type\s*(?:===|!==)\s*['"]([a-z_]+)['"]"#)
            .unwrap();
    let mut observed_web_parts = BTreeSet::new();
    for (path, source) in &web_files {
        for capture in web_part_branch.captures_iter(source) {
            let kind = &capture[1];
            assert!(
                known.contains(kind),
                "web content-part branch {kind:?} in {path} is missing from the content-part model"
            );
            observed_web_parts.insert(kind.to_owned());
        }
    }

    for kind in KNOWN_CONTENT_PART_TYPES {
        assert!(
            observed_writers.contains(kind) || observed_web_parts.contains(kind),
            "known part {kind:?} has no current server-writer or web-branch evidence"
        );
    }
    assert!(
        known.contains("memory_sources"),
        "the web memory-source part is part of the contract"
    );
}
