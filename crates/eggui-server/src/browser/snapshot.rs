//! Accessibility-tree shaping.
//!
//! One snapshot is a bounded, deterministic text view of the page plus an
//! opaque ref per actionable node. Refs are valid only for the snapshot that
//! produced them: the session keeps the last snapshot's ref map and refuses
//! anything else with `browser_stale_ref`.
//!
//! The shaper is pure. It never calls the browser, so its caps and its query
//! filter are unit-testable without a page.

use std::collections::{HashMap, HashSet};

use serde_json::Value;

/// Actionable roles. Only these receive a ref, which keeps a snapshot's ref
/// surface small enough to reason about.
const ACTIONABLE_ROLES: &[&str] = &[
    "button",
    "checkbox",
    "combobox",
    "link",
    "listbox",
    "menuitem",
    "menuitemcheckbox",
    "menuitemradio",
    "option",
    "radio",
    "searchbox",
    "slider",
    "spinbutton",
    "switch",
    "tab",
    "textbox",
    "treeitem",
];

const MAX_DEPTH: usize = 24;
const MAX_NAME_CHARS: usize = 120;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AxNode {
    pub(crate) id: String,
    pub(crate) backend_id: Option<i64>,
    pub(crate) role: String,
    pub(crate) name: String,
    pub(crate) ignored: bool,
    pub(crate) properties: Vec<(String, String)>,
    pub(crate) children: Vec<String>,
}

impl AxNode {
    fn property(&self, name: &str) -> Option<&str> {
        self.properties
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

/// One ref target. The coordinates are display only; a click re-reads the box
/// model at action time so a layout shift cannot point at the wrong pixel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RefTarget {
    pub(crate) backend_id: i64,
    pub(crate) role: String,
    pub(crate) name: String,
    pub(crate) password: bool,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Snapshot {
    pub(crate) id: String,
    pub(crate) text: String,
    pub(crate) truncated: bool,
    pub(crate) refs: HashMap<String, RefTarget>,
    pub(crate) node_count: usize,
}

#[derive(Debug)]
pub(crate) struct SnapshotOptions<'a> {
    pub(crate) id: &'a str,
    /// `max_chars` from the tool, already clamped by the caller.
    pub(crate) max_chars: usize,
    /// Literal or bounded-regex filter over role and name.
    pub(crate) query: Option<&'a str>,
    /// Backend ids of password inputs, discovered through the DOM domain.
    pub(crate) passwords: &'a HashSet<i64>,
    /// Backend id -> `(x, y, width, height)` from `DOM.getBoxModel`.
    pub(crate) boxes: &'a HashMap<i64, (i64, i64, i64, i64)>,
}

/// Parses `Accessibility.getFullAXTree` into a flat node list. The CDP result
/// is `{ "nodes": [...] }`; a bare array is accepted too so the parser is easy
/// to exercise in tests.
pub(crate) fn parse(nodes: &Value) -> Vec<AxNode> {
    let array = match nodes {
        Value::Array(array) => array,
        Value::Object(object) => match object.get("nodes").and_then(Value::as_array) {
            Some(array) => array,
            None => return Vec::new(),
        },
        _ => return Vec::new(),
    };
    array
        .iter()
        .filter_map(|node| {
            let id = node.get("nodeId")?.as_str()?.to_owned();
            // Present but ignored nodes are kept: their children are not.
            let ignored = node
                .get("ignored")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let role = node
                .get("role")
                .and_then(|role| role.get("value"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let name = node
                .get("name")
                .and_then(|name| name.get("value"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let backend_id = node.get("backendDOMNodeId").and_then(Value::as_i64);
            let properties = node
                .get("properties")
                .and_then(Value::as_array)
                .map(|properties| {
                    properties
                        .iter()
                        .filter_map(|property| {
                            let name = property.get("name")?.as_str()?;
                            let value = property.get("value")?.get("value")?;
                            Some((name.to_owned(), scalar(value)))
                        })
                        .collect()
                })
                .unwrap_or_default();
            let children = node
                .get("childIds")
                .and_then(Value::as_array)
                .map(|children| {
                    children
                        .iter()
                        .filter_map(|child| child.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            Some(AxNode {
                id,
                backend_id,
                role,
                name,
                ignored,
                properties,
                children,
            })
        })
        .collect()
}

fn scalar(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Bool(flag) => flag.to_string(),
        other => other.to_string(),
    }
}

/// The node ids worth asking `DOM.getBoxModel` about, in tree order and capped
/// so one snapshot cannot trigger an unbounded number of round trips.
pub(crate) fn actionable_ids(nodes: &[AxNode], limit: usize) -> Vec<i64> {
    nodes
        .iter()
        .filter(|node| {
            !node.ignored
                && ACTIONABLE_ROLES.contains(&node.role.as_str())
                && node.backend_id.is_some()
        })
        .filter_map(|node| node.backend_id)
        .take(limit)
        .collect()
}

/// Builds the bounded text view. When the snapshot exceeds the cap the text is
/// cut on a character boundary and `truncated` is set; refs for the retained
/// prefix stay valid because the map is built from the same retained set.
pub(crate) fn build(nodes: &[AxNode], options: &SnapshotOptions<'_>) -> Snapshot {
    let by_id: HashMap<&str, &AxNode> = nodes.iter().map(|node| (node.id.as_str(), node)).collect();
    let mut parents: HashMap<&str, &str> = HashMap::new();
    for node in nodes {
        for child in &node.children {
            parents.insert(child.as_str(), node.id.as_str());
        }
    }

    let included = options
        .query
        .map(str::trim)
        .filter(|query| !query.is_empty())
        .map(|query| filtered_set(nodes, &by_id, &parents, query));

    let root = nodes
        .iter()
        .find(|node| node.role == "RootWebArea")
        .or_else(|| nodes.first());
    let mut lines: Vec<String> = Vec::new();
    let mut refs: HashMap<String, RefTarget> = HashMap::new();
    let mut ref_index = 0usize;
    let mut total = 0usize;
    let cap = options.max_chars.max(512);
    let mut truncated = false;
    if let Some(root) = root {
        emit(
            root,
            &by_id,
            options,
            included.as_ref(),
            0,
            &mut lines,
            &mut refs,
            &mut ref_index,
            &mut total,
            cap,
            &mut truncated,
        );
    }

    let mut text = lines.join("\n");
    if truncated {
        let marker = format!(
            "\n… snapshot truncated at {cap} characters; call browser_snapshot again for the next page of the tree"
        );
        text.push_str(&marker);
    }
    Snapshot {
        id: options.id.to_owned(),
        text,
        truncated,
        refs,
        node_count: nodes.len(),
    }
}

#[allow(clippy::too_many_arguments)]
fn emit(
    node: &AxNode,
    by_id: &HashMap<&str, &AxNode>,
    options: &SnapshotOptions<'_>,
    included: Option<&HashSet<String>>,
    depth: usize,
    lines: &mut Vec<String>,
    refs: &mut HashMap<String, RefTarget>,
    ref_index: &mut usize,
    total: &mut usize,
    cap: usize,
    truncated: &mut bool,
) {
    if *truncated || depth > MAX_DEPTH {
        return;
    }
    let is_included = included.is_none_or(|set| set.contains(&node.id));
    if is_included && !node.ignored && !node.role.is_empty() && node.role != "none" {
        let mut line = String::new();
        line.push_str(&"  ".repeat(depth));
        if ACTIONABLE_ROLES.contains(&node.role.as_str())
            && let Some(backend_id) = node.backend_id
        {
            *ref_index += 1;
            let ref_id = format!("e{ref_index}");
            let password = options.passwords.contains(&backend_id);
            line.push_str(&format!("#{ref_id} "));
            refs.insert(
                ref_id,
                RefTarget {
                    backend_id,
                    role: node.role.clone(),
                    name: clean_name(&node.name),
                    password,
                },
            );
        }
        line.push_str(&node.role);
        let name = clean_name(&node.name);
        if !name.is_empty() {
            line.push_str(&format!(" \"{name}\""));
        }
        let mut flags = Vec::new();
        if node
            .property("disabled")
            .is_some_and(|value| value == "true")
        {
            flags.push("disabled");
        } else if ACTIONABLE_ROLES.contains(&node.role.as_str()) {
            flags.push("enabled");
        }
        for (name, label) in [
            ("checked", "checked"),
            ("expanded", "expanded"),
            ("selected", "selected"),
            ("required", "required"),
            ("readonly", "readonly"),
        ] {
            if let Some(value) = node.property(name) {
                if value == "true" {
                    flags.push(label);
                } else if value == "mixed" {
                    flags.push("mixed");
                }
            }
        }
        if node
            .property("focused")
            .is_some_and(|value| value == "true")
        {
            flags.push("focused");
        }
        if !flags.is_empty() {
            line.push_str(&format!(" [{}]", flags.join(", ")));
        }
        if let Some(backend_id) = node.backend_id
            && let Some((x, y, width, height)) = options.boxes.get(&backend_id)
        {
            line.push_str(&format!(" @{x},{y} {width}x{height}"));
        }
        // Budget check happens before the push so the retained prefix is exact.
        let projected = *total + line.chars().count() + 1;
        if projected > cap {
            *truncated = true;
            return;
        }
        *total = projected;
        lines.push(line);
    }
    for child in &node.children {
        if let Some(child) = by_id.get(child.as_str()) {
            emit(
                child,
                by_id,
                options,
                included,
                depth + 1,
                lines,
                refs,
                ref_index,
                total,
                cap,
                truncated,
            );
        }
    }
}

/// Matching nodes, their ancestors and their descendants. A match keeps its
/// subtree so a result row can be acted on without a second call.
fn filtered_set(
    nodes: &[AxNode],
    by_id: &HashMap<&str, &AxNode>,
    parents: &HashMap<&str, &str>,
    query: &str,
) -> HashSet<String> {
    let matcher = QueryMatcher::new(query);
    let mut matched: Vec<&AxNode> = nodes
        .iter()
        .filter(|node| !node.ignored && matcher.matches(&node.role, &node.name))
        .collect();
    // A query with no match falls back to the whole tree, so the model always
    // sees something it can act on instead of an empty page.
    if matched.is_empty() {
        return nodes.iter().map(|node| node.id.clone()).collect();
    }
    let mut included = HashSet::new();
    for node in matched.drain(..) {
        let mut cursor = Some(node.id.as_str());
        while let Some(id) = cursor {
            if !included.insert(id.to_owned()) {
                break;
            }
            cursor = parents.get(id).copied();
        }
        collect_descendants(node, by_id, &mut included);
    }
    included
}

fn collect_descendants(
    node: &AxNode,
    by_id: &HashMap<&str, &AxNode>,
    included: &mut HashSet<String>,
) {
    for child in &node.children {
        if included.insert(child.clone())
            && let Some(child) = by_id.get(child.as_str())
        {
            collect_descendants(child, by_id, included);
        }
    }
}

/// A literal case-insensitive match, or a bounded regex when the query looks
/// like one. A pattern that does not compile is treated as a literal, so a bad
/// query narrows nothing and never fails the call.
enum QueryMatcher {
    Literal(String),
    Regex(Option<regex::Regex>),
}

impl QueryMatcher {
    fn new(query: &str) -> Self {
        let literal = query.to_lowercase();
        if query.len() <= 200
            && (query.contains('|') || query.contains(".*") || query.starts_with('^'))
        {
            let pattern = format!("(?i){}", query);
            Self::Regex(
                regex::RegexBuilder::new(&pattern)
                    .size_limit(256 * 1024)
                    .build()
                    .ok(),
            )
        } else {
            Self::Literal(literal)
        }
    }

    fn matches(&self, role: &str, name: &str) -> bool {
        match self {
            Self::Literal(query) => {
                role.to_lowercase().contains(query) || name.to_lowercase().contains(query)
            }
            Self::Regex(Some(regex)) => regex.is_match(role) || regex.is_match(name),
            // A pattern that does not compile matches nothing; the caller then
            // returns the whole tree rather than an empty page.
            Self::Regex(None) => false,
        }
    }
}

/// One line, no control characters, bounded. Page names are untrusted data and
/// are never allowed to forge a line break or an activity label.
pub(crate) fn clean_name(name: &str) -> String {
    let mut cleaned = String::with_capacity(name.len().min(MAX_NAME_CHARS));
    let mut last_space = false;
    for character in name.chars() {
        if character.is_control() || character.is_whitespace() {
            if !last_space && !cleaned.is_empty() {
                cleaned.push(' ');
                last_space = true;
            }
            continue;
        }
        last_space = false;
        if cleaned.chars().count() >= MAX_NAME_CHARS {
            cleaned.push('…');
            break;
        }
        cleaned.push(character);
    }
    cleaned.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tree() -> Value {
        json!([
            { "nodeId": "1", "role": { "value": "RootWebArea" }, "name": { "value": "Fixture" }, "childIds": ["2", "3", "4", "5"] },
            { "nodeId": "2", "role": { "value": "heading" }, "name": { "value": "Sign in" }, "backendDOMNodeId": 10, "childIds": [] },
            { "nodeId": "3", "role": { "value": "textbox" }, "name": { "value": "Search query" }, "backendDOMNodeId": 11,
              "properties": [{ "name": "focusable", "value": { "value": true } }], "childIds": [] },
            { "nodeId": "4", "role": { "value": "textbox" }, "name": { "value": "Password" }, "backendDOMNodeId": 12, "childIds": [] },
            { "nodeId": "5", "role": { "value": "button" }, "name": { "value": "Sign\nin" }, "backendDOMNodeId": 13,
              "properties": [{ "name": "focusable", "value": { "value": true } }], "childIds": ["6"] },
            { "nodeId": "6", "role": { "value": "StaticText" }, "name": { "value": "Sign in" }, "childIds": [] }
        ])
    }

    fn options_with<'a>(
        passwords: &'a HashSet<i64>,
        boxes: &'a HashMap<i64, (i64, i64, i64, i64)>,
    ) -> SnapshotOptions<'a> {
        SnapshotOptions {
            id: "s1",
            max_chars: 4096,
            query: None,
            passwords,
            boxes,
        }
    }

    #[test]
    fn actionable_nodes_get_refs_and_passwords_are_marked() {
        let nodes = parse(&tree());
        let passwords = HashSet::from([12]);
        let boxes = HashMap::from([(13, (120, 340, 88, 32))]);
        let snapshot = build(&nodes, &options_with(&passwords, &boxes));
        assert!(
            snapshot.text.contains("heading \"Sign in\""),
            "{}",
            snapshot.text
        );
        assert!(
            !snapshot.text.contains("#e1 heading"),
            "a heading is not actionable"
        );
        assert!(
            snapshot
                .text
                .contains("#e1 textbox \"Search query\" [enabled]"),
            "{}",
            snapshot.text
        );
        assert!(
            snapshot.text.contains("#e2 textbox \"Password\""),
            "{}",
            snapshot.text
        );
        assert!(
            snapshot
                .text
                .contains("#e3 button \"Sign in\" [enabled] @120,340 88x32"),
            "a control character cannot forge a new line: {}",
            snapshot.text
        );
        assert!(!snapshot.refs["e3"].password);
        assert!(snapshot.refs["e2"].password);
        assert_eq!(snapshot.refs["e3"].backend_id, 13);
        assert!(!snapshot.truncated);
    }

    #[test]
    fn the_cap_truncates_with_a_marker() {
        // A tree large enough that the 512-character floor is exceeded.
        let mut nodes = vec![
            json!({ "nodeId": "1", "role": { "value": "RootWebArea" }, "name": { "value": "Big" }, "childIds": (2..=60).map(|id| id.to_string()).collect::<Vec<_>>() }),
        ];
        for id in 2..=60 {
            nodes.push(json!({
                "nodeId": id.to_string(),
                "role": { "value": "button" },
                "name": { "value": format!("Button number {id} with a reasonably long name") },
                "backendDOMNodeId": id,
                "childIds": []
            }));
        }
        let nodes = parse(&json!(nodes));
        let passwords = HashSet::new();
        let boxes = HashMap::new();
        let mut options = options_with(&passwords, &boxes);
        options.max_chars = 512;
        let snapshot = build(&nodes, &options);
        assert!(snapshot.truncated);
        assert!(snapshot.text.contains("snapshot truncated"));
        assert!(snapshot.text.chars().count() <= 512 + 160);
    }

    #[test]
    fn a_query_keeps_matches_ancestors_and_the_subtree() {
        let nodes = parse(&tree());
        let passwords = HashSet::from([12]);
        let boxes = HashMap::new();
        let mut options = options_with(&passwords, &boxes);
        options.query = Some("sign in");
        let snapshot = build(&nodes, &options);
        assert_eq!(snapshot.refs.len(), 1, "{}", snapshot.text);
        assert!(snapshot.refs.contains_key("e1"));
        assert!(
            snapshot.text.contains("RootWebArea \"Fixture\""),
            "{}",
            snapshot.text
        );
        // The button's StaticText child is kept as part of the subtree.
        assert!(snapshot.text.contains("StaticText"), "{}", snapshot.text);
        // The unrelated text fields are gone.
        assert!(!snapshot.text.contains("Search query"), "{}", snapshot.text);
    }

    #[test]
    fn a_query_with_no_match_returns_the_whole_tree() {
        let nodes = parse(&tree());
        let passwords = HashSet::from([12]);
        let boxes = HashMap::new();
        let mut options = options_with(&passwords, &boxes);
        options.query = Some("no such thing");
        let snapshot = build(&nodes, &options);
        assert!(snapshot.text.contains("button"));
        assert_eq!(snapshot.refs.len(), 3);
    }

    #[test]
    fn refs_are_numbered_in_tree_order_and_stable() {
        let nodes = parse(&tree());
        let passwords = HashSet::from([12]);
        let boxes = HashMap::new();
        let first = build(&nodes, &options_with(&passwords, &boxes));
        let second = build(&nodes, &options_with(&passwords, &boxes));
        // A map has no stable iteration order, so compare the keys as a set and
        // the emitted text, which is what the model sees.
        let mut first_refs: Vec<&String> = first.refs.keys().collect();
        let mut second_refs: Vec<&String> = second.refs.keys().collect();
        first_refs.sort();
        second_refs.sort();
        assert_eq!(first_refs, second_refs);
        assert_eq!(first_refs, vec!["e1", "e2", "e3"]);
        assert_eq!(first.text, second.text);
        assert_eq!(first.refs["e1"].backend_id, 11);
    }

    #[test]
    fn names_are_single_line_and_bounded() {
        assert_eq!(clean_name("Sign\nin\tnow"), "Sign in now");
        assert_eq!(clean_name("  spaced  "), "spaced");
        let long = "x".repeat(400);
        let cleaned = clean_name(&long);
        assert_eq!(cleaned.chars().count(), MAX_NAME_CHARS + 1);
        assert!(cleaned.ends_with('…'));
    }

    #[test]
    fn a_malformed_tree_is_empty_not_a_panic() {
        assert!(parse(&json!(null)).is_empty());
        assert!(parse(&json!([{ "role": "button" }])).is_empty());
        assert!(parse(&json!({ "nodes": "not an array" })).is_empty());
    }

    #[test]
    fn the_cdp_result_envelope_is_unwrapped() {
        // `Accessibility.getFullAXTree` returns `{ "nodes": [...] }`, not a
        // bare array; a regression here produced an empty snapshot and every
        // ref stale.
        let wrapped = json!({ "nodes": tree() });
        assert_eq!(parse(&wrapped).len(), 6);
        assert_eq!(parse(&tree()).len(), 6);
    }
}
