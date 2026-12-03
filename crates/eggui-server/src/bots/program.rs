//! Deterministic policy and broker adapter for Bots M028 program calls.
//!
//! The round driver is intentionally a later slice. This module defines its
//! bounded file protocol, palette validation, canonical argument digest and the
//! two read-only host adapters.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::AppState;

pub(crate) const PROGRAM_MAX_ROUNDS: u32 = 8;
pub(crate) const PROGRAM_MAX_CALLS: u32 = 16;
pub(crate) const PROGRAM_TOTAL_BUDGET: Duration = Duration::from_secs(300);
pub(crate) const PROGRAM_ROUND_BUDGET: Duration = Duration::from_secs(60);
pub(crate) const PROGRAM_RESULT_CAP: usize = 64 * 1024;
pub(crate) const PROGRAM_LEDGER_EXCERPT: usize = 8 * 1024;
pub(crate) const PROGRAM_WAKE_REASON_MAX: usize = 2000;
pub(crate) const PROGRAM_CALL_EXIT_STATUS: i32 = 78;

/*
 * File protocol:
 * .eggui-program/round.json = {program_id, round, now_ms, results:[{seq,name,digest,value}]}.
 * .eggui-program/request.json = {kind:"call",seq,name,arguments} or
 * {kind:"result",outcome:"quiet"|"wake",payload}.
 * Exit status 78 means a call was requested; request.json is the source of truth.
 */
/// The harness writes this source to .eggui-program/eggui_program.py.
///
/// A wake is requested with a payload object containing outcome="wake";
/// every other result payload is quiet. The payload itself is retained.
pub(crate) const PRELUDE: &str = r#"import hashlib
import json
import sys
from pathlib import Path

_DIRECTORY = Path(__file__).resolve().parent
with (_DIRECTORY / "round.json").open("r", encoding="utf-8") as _file:
    _round = json.load(_file)

_results = {}
for _item in _round.get("results", []):
    _key = (int(_item["seq"]), _item["name"], _item["digest"])
    _results[_key] = _item["value"]
_next_seq = 0
_MISSING = object()


def _write_request(request):
    with (_DIRECTORY / "request.json").open("w", encoding="utf-8") as _file:
        json.dump(request, _file, ensure_ascii=False, separators=(",", ":"), allow_nan=False)


def tool(name, **arguments):
    global _next_seq
    seq = _next_seq
    _next_seq += 1
    canonical = json.dumps(arguments, sort_keys=True, separators=(",", ":"), ensure_ascii=False, allow_nan=False)
    digest = hashlib.sha256(canonical.encode("utf-8")).hexdigest()
    cached = _results.get((seq, name, digest), _MISSING)
    if cached is not _MISSING:
        return cached
    _write_request({"kind": "call", "seq": seq, "name": name, "arguments": arguments})
    raise SystemExit(78)


def now():
    return _round["now_ms"]


def log(message):
    print(str(message)[:2000], file=sys.stderr)


def result(payload):
    outcome = "wake" if isinstance(payload, dict) and payload.get("outcome") == "wake" else "quiet"
    _write_request({"kind": "result", "outcome": outcome, "payload": payload})
    raise SystemExit(0)
"#;

/// Data the harness makes available to each deterministic script replay.
/// Results contain completed calls with the digest of their canonical arguments.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProgramRound {
    pub program_id: String,
    pub round: u32,
    pub now_ms: i64,
    #[serde(default)]
    pub results: Vec<ProgramReplayResult>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProgramReplayResult {
    pub seq: i64,
    pub name: String,
    pub digest: String,
    pub value: Value,
}

/// One broker request written to .eggui-program/request.json.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProgramCallRequest {
    pub kind: String,
    pub seq: i64,
    pub name: String,
    pub arguments: Value,
}

/// One terminal request written to .eggui-program/request.json.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProgramResultRequest {
    pub kind: String,
    pub outcome: String,
    pub payload: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub(crate) enum ProgramRequest {
    Call(ProgramCallRequest),
    Result(ProgramResultRequest),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProgramPolicyError {
    ToolNotAllowed,
    ArgumentsInvalid,
}

impl ProgramPolicyError {
    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::ToolNotAllowed => "program_tool_not_allowed",
            Self::ArgumentsInvalid => "program_tool_arguments_invalid",
        }
    }
}

/// Validates the frozen v1 palette and its exact argument shapes.
pub(crate) fn validate_palette_call(call: &ProgramCallRequest) -> Result<(), ProgramPolicyError> {
    let Some(arguments) = call.arguments.as_object() else {
        return Err(ProgramPolicyError::ArgumentsInvalid);
    };
    match call.name.as_str() {
        "fetch" if arguments.len() == 1 => {
            let valid = arguments
                .get("url")
                .and_then(Value::as_str)
                .is_some_and(|url| !url.trim().is_empty() && url.chars().count() <= 2048);
            if valid {
                Ok(())
            } else {
                Err(ProgramPolicyError::ArgumentsInvalid)
            }
        }
        "memory_search" if arguments.len() == 1 => {
            let valid = arguments
                .get("query")
                .and_then(Value::as_str)
                .is_some_and(|query| !query.trim().is_empty());
            if valid {
                Ok(())
            } else {
                Err(ProgramPolicyError::ArgumentsInvalid)
            }
        }
        "fetch" | "memory_search" => Err(ProgramPolicyError::ArgumentsInvalid),
        _ => Err(ProgramPolicyError::ToolNotAllowed),
    }
}

/// Parse one request, enforcing the next expected sequence and the call cap.
pub(crate) fn parse_program_request(
    input: &str,
    expected_seq: i64,
) -> Result<ProgramRequest, String> {
    let value: Value =
        serde_json::from_str(input).map_err(|_| "program_request_invalid".to_owned())?;
    match value.get("kind").and_then(Value::as_str) {
        Some("call") => {
            let call: ProgramCallRequest =
                serde_json::from_value(value).map_err(|_| "program_request_invalid".to_owned())?;
            if call.seq < 0 || expected_seq < 0 {
                return Err("program_call_sequence_invalid".to_owned());
            }
            if call.seq != expected_seq {
                return Err("program_call_out_of_order".to_owned());
            }
            if call.seq >= i64::from(PROGRAM_MAX_CALLS) {
                return Err("program_call_limit".to_owned());
            }
            validate_palette_call(&call).map_err(|error| error.code().to_owned())?;
            Ok(ProgramRequest::Call(call))
        }
        Some("result") => {
            let result: ProgramResultRequest =
                serde_json::from_value(value).map_err(|_| "program_request_invalid".to_owned())?;
            if !matches!(result.outcome.as_str(), "quiet" | "wake") {
                return Err("program_result_outcome_invalid".to_owned());
            }
            Ok(ProgramRequest::Result(result))
        }
        _ => Err("program_request_kind_invalid".to_owned()),
    }
}

/// Parse round.json and reject invalid or non-contiguous replay results.
pub(crate) fn parse_program_round(input: &str) -> Result<ProgramRound, String> {
    let round: ProgramRound =
        serde_json::from_str(input).map_err(|_| "program_round_invalid".to_owned())?;
    if round.round > PROGRAM_MAX_ROUNDS || round.now_ms < 0 {
        return Err("program_round_invalid".to_owned());
    }
    for (expected, result) in round.results.iter().enumerate() {
        if result.seq != expected as i64 {
            return Err("program_call_out_of_order".to_owned());
        }
        if !matches!(result.name.as_str(), "fetch" | "memory_search") {
            return Err("program_tool_not_allowed".to_owned());
        }
    }
    Ok(round)
}

/// Canonical JSON for arguments. Object keys are sorted recursively before
/// serialization, and the digest is SHA-256 of this exact stored string; the
/// Python prelude uses the same sorted-key, compact JSON rule.
pub(crate) fn canonical_arguments_json(arguments: &Value) -> String {
    fn append(value: &Value, output: &mut String) {
        match value {
            Value::Object(object) => {
                let mut entries = object.iter().collect::<Vec<_>>();
                entries.sort_unstable_by(|left, right| left.0.cmp(right.0));
                output.push('{');
                for (index, (key, item)) in entries.into_iter().enumerate() {
                    if index > 0 {
                        output.push(',');
                    }
                    output.push_str(&serde_json::to_string(key).expect("a string serializes"));
                    output.push(':');
                    append(item, output);
                }
                output.push('}');
            }
            Value::Array(items) => {
                output.push('[');
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        output.push(',');
                    }
                    append(item, output);
                }
                output.push(']');
            }
            _ => output.push_str(&serde_json::to_string(value).expect("a JSON value serializes")),
        }
    }

    let mut output = String::new();
    append(arguments, &mut output);
    output
}

pub(crate) fn arguments_digest(arguments: &Value) -> String {
    format!(
        "{:x}",
        Sha256::digest(canonical_arguments_json(arguments).as_bytes())
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProgramToolOutcome {
    pub result_json: String,
    pub excerpt: String,
}

/// Execute only a validated read-only palette call, without model dispatch.
pub(crate) async fn execute_palette_call(
    state: &AppState,
    bot_id: &str,
    call: &ProgramCallRequest,
) -> Result<ProgramToolOutcome, String> {
    validate_palette_call(call).map_err(|error| error.code().to_owned())?;
    let result = match call.name.as_str() {
        "fetch" => {
            let url = call.arguments["url"]
                .as_str()
                .ok_or_else(|| ProgramPolicyError::ArgumentsInvalid.code().to_owned())?;
            let Some(client) = state.eggsearch.as_ref() else {
                return Err("program_fetch_unavailable".to_owned());
            };
            let (text, sha256) = client
                .fetch(url, "")
                .await
                .map_err(|_| "program_fetch_failed".to_owned())?;
            serde_json::json!({"url": url, "text": text, "sha256": sha256})
        }
        "memory_search" => {
            let query = call.arguments["query"]
                .as_str()
                .ok_or_else(|| ProgramPolicyError::ArgumentsInvalid.code().to_owned())?;
            let bot = state
                .store
                .get_bot(bot_id.to_owned())
                .await
                .map_err(|_| "program_memory_search_failed".to_owned())?
                .ok_or_else(|| "program_bot_not_found".to_owned())?;
            let mode = state
                .store
                .folder_memory_mode(bot.folder_id.clone())
                .await
                .map_err(|_| "program_memory_search_failed".to_owned())?;
            let inherit_global = mode.as_deref() == Some("inherit_global");
            let matches = state
                .store
                .retrieve_memories_with_policy(
                    Some(bot.folder_id),
                    inherit_global,
                    query.to_owned(),
                    8,
                )
                .await
                .map_err(|_| "program_memory_search_failed".to_owned())?;
            let results = matches
                .into_iter()
                .map(|score| {
                    serde_json::json!({
                        "id": score.item.id,
                        "title": score.item.title,
                        "content": score.item.content,
                        "score": score.score,
                    })
                })
                .collect::<Vec<_>>();
            serde_json::json!({"results": results})
        }
        _ => return Err(ProgramPolicyError::ToolNotAllowed.code().to_owned()),
    };
    Ok(tool_outcome(result))
}

fn tool_outcome(mut value: Value) -> ProgramToolOutcome {
    let result_json = bounded_json(&mut value, PROGRAM_RESULT_CAP);
    let excerpt = bounded_excerpt(&result_json, PROGRAM_LEDGER_EXCERPT);
    ProgramToolOutcome {
        result_json,
        excerpt,
    }
}

fn bounded_json(value: &mut Value, cap: usize) -> String {
    let mut marked_truncated = false;
    loop {
        let serialized = serde_json::to_string(value).unwrap_or_else(|_| "null".to_owned());
        if serialized.len() <= cap {
            return serialized;
        }
        if !marked_truncated {
            if let Some(object) = value.as_object_mut() {
                object.insert("truncated".to_owned(), Value::Bool(true));
            }
            marked_truncated = true;
        }
        if !halve_first_string(value) {
            return "{\"truncated\":true}".to_owned();
        }
    }
}

fn halve_first_string(value: &mut Value) -> bool {
    match value {
        Value::String(text) if !text.is_empty() => {
            let keep = text.chars().count() / 2;
            let byte_end = text
                .char_indices()
                .nth(keep)
                .map_or(text.len(), |(index, _)| index);
            text.truncate(byte_end);
            true
        }
        Value::Array(items) => items.iter_mut().any(halve_first_string),
        Value::Object(object) => object.values_mut().any(halve_first_string),
        _ => false,
    }
}

fn bounded_excerpt(text: &str, cap: usize) -> String {
    let end = text
        .char_indices()
        .take_while(|(index, character)| index + character.len_utf8() <= cap)
        .last()
        .map_or(0, |(index, character)| index + character.len_utf8());
    text[..end].to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn test_state() -> (tempfile::TempDir, AppState) {
        let directory = tempfile::tempdir().unwrap();
        let providers =
            eggui_integrations::ProviderManager::open(directory.path().join("providers.toml"))
                .await
                .unwrap();
        let store = eggui_store::Store::open(directory.path().join("eggui.sqlite3"))
            .await
            .unwrap();
        let state = AppState::new("127.0.0.1:1", providers, store);
        (directory, state)
    }

    fn memory(
        scope: &str,
        folder_id: Option<&str>,
        title: &str,
        content: &str,
    ) -> eggui_store::NewMemory {
        eggui_store::NewMemory {
            scope: scope.into(),
            folder_id: folder_id.map(str::to_owned),
            kind: "fact".into(),
            title: title.into(),
            content: content.into(),
            retrieval_keys: None,
            confidence: Some(0.9),
            importance: Some(4),
            sensitivity: None,
            pinned: Some(false),
            origin: None,
            entities: Vec::new(),
            source_conversation_id: None,
            source_message_id: None,
            source_run_id: None,
            source_label: None,
            source_excerpt: None,
            evidence_role: None,
        }
    }

    fn call(name: &str, arguments: Value) -> ProgramCallRequest {
        ProgramCallRequest {
            kind: "call".to_owned(),
            seq: 0,
            name: name.to_owned(),
            arguments,
        }
    }

    #[test]
    fn palette_accepts_fetch_and_memory_search_and_refuses_unknown_names() {
        assert!(
            validate_palette_call(&call(
                "fetch",
                serde_json::json!({"url": "https://example.com"}),
            ))
            .is_ok()
        );
        assert!(
            validate_palette_call(&call(
                "memory_search",
                serde_json::json!({"query": "release status"}),
            ))
            .is_ok()
        );
        assert_eq!(
            validate_palette_call(&call("notify_owner", serde_json::json!({})))
                .unwrap_err()
                .code(),
            "program_tool_not_allowed"
        );
    }

    #[test]
    fn arguments_digest_is_stable_across_key_order_and_changes_with_values() {
        let left = serde_json::json!({"z": 1, "nested": {"b": false, "a": "x"}});
        let right = serde_json::json!({"nested": {"a": "x", "b": false}, "z": 1});
        let changed = serde_json::json!({"nested": {"a": "y", "b": false}, "z": 1});
        assert_eq!(arguments_digest(&left), arguments_digest(&right));
        assert_ne!(arguments_digest(&left), arguments_digest(&changed));
        assert_eq!(
            canonical_arguments_json(&left),
            r#"{"nested":{"a":"x","b":false},"z":1}"#
        );
    }

    #[test]
    fn program_caps_match_the_plan() {
        assert_eq!(PROGRAM_MAX_ROUNDS, 8);
        assert_eq!(PROGRAM_MAX_CALLS, 16);
        assert_eq!(PROGRAM_TOTAL_BUDGET, Duration::from_secs(300));
        assert_eq!(PROGRAM_ROUND_BUDGET, Duration::from_secs(60));
        assert_eq!(PROGRAM_RESULT_CAP, 64 * 1024);
        assert_eq!(PROGRAM_LEDGER_EXCERPT, 8 * 1024);
        assert_eq!(PROGRAM_WAKE_REASON_MAX, 2000);
        assert_eq!(PROGRAM_CALL_EXIT_STATUS, 78);
    }

    #[test]
    fn prelude_exposes_the_four_helpers_and_reserved_exit() {
        for helper in ["def tool(", "def now(", "def log(", "def result("] {
            assert!(PRELUDE.contains(helper), "missing {helper}");
        }
        assert!(PRELUDE.contains("raise SystemExit(78)"));
        assert!(PRELUDE.contains("request.json"));
        assert!(PRELUDE.contains("round.json"));
        assert!(PRELUDE.contains(r#"return _round["now_ms"]"#));
        assert!(PRELUDE.contains(r#"{"kind": "call""#));
    }

    #[test]
    fn fetch_result_is_bounded_to_program_result_cap() {
        let outcome = tool_outcome(serde_json::json!({
            "url": "https://example.com",
            "text": "é".repeat(PROGRAM_RESULT_CAP),
            "sha256": "digest",
        }));
        assert!(outcome.result_json.len() <= PROGRAM_RESULT_CAP);
        assert!(outcome.excerpt.len() <= PROGRAM_LEDGER_EXCERPT);
        let value: Value = serde_json::from_str(&outcome.result_json).unwrap();
        assert_eq!(value["truncated"], true);
    }

    #[tokio::test]
    async fn memory_search_respects_folder_inherit_scope_and_result_limit() {
        let (_directory, state) = test_state().await;
        let bot = state
            .store
            .create_bot(Some("Program memory".into()))
            .await
            .unwrap();
        let other = state
            .store
            .create_bot(Some("Other memory".into()))
            .await
            .unwrap();
        state
            .store
            .set_folder_memory_mode(bot.folder_id.clone(), "inherit_global".into())
            .await
            .unwrap();
        state
            .store
            .create_memory(memory(
                "global",
                None,
                "Global scope",
                "programscope marker in global memory",
            ))
            .await
            .unwrap();
        state
            .store
            .create_memory(memory(
                "project",
                Some(&bot.folder_id),
                "Own scope",
                "programscope marker in this bot folder",
            ))
            .await
            .unwrap();
        state
            .store
            .create_memory(memory(
                "project",
                Some(&other.folder_id),
                "Other scope",
                "programscope marker in another bot folder",
            ))
            .await
            .unwrap();

        let inherited = execute_palette_call(
            &state,
            &bot.id,
            &call(
                "memory_search",
                serde_json::json!({"query": "programscope"}),
            ),
        )
        .await
        .unwrap();
        assert!(inherited.result_json.len() <= PROGRAM_RESULT_CAP);
        let inherited: Value = serde_json::from_str(&inherited.result_json).unwrap();
        let titles = inherited["results"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|item| item["title"].as_str())
            .collect::<Vec<_>>();
        assert!(titles.contains(&"Own scope"));
        assert!(titles.contains(&"Global scope"));
        assert!(!titles.contains(&"Other scope"));

        state
            .store
            .set_folder_memory_mode(bot.folder_id.clone(), "project_only".into())
            .await
            .unwrap();
        let project_only = execute_palette_call(
            &state,
            &bot.id,
            &call(
                "memory_search",
                serde_json::json!({"query": "programscope"}),
            ),
        )
        .await
        .unwrap();
        let project_only: Value = serde_json::from_str(&project_only.result_json).unwrap();
        let titles = project_only["results"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|item| item["title"].as_str())
            .collect::<Vec<_>>();
        assert!(titles.contains(&"Own scope"));
        assert!(!titles.contains(&"Global scope"));
        assert!(!titles.contains(&"Other scope"));

        for index in 0..12 {
            state
                .store
                .create_memory(memory(
                    "project",
                    Some(&bot.folder_id),
                    &format!("Limit marker {index}"),
                    "limitmarker result cap fixture",
                ))
                .await
                .unwrap();
        }
        let limited = execute_palette_call(
            &state,
            &bot.id,
            &call("memory_search", serde_json::json!({"query": "limitmarker"})),
        )
        .await
        .unwrap();
        let limited: Value = serde_json::from_str(&limited.result_json).unwrap();
        let results = limited["results"].as_array().unwrap();
        assert!(!results.is_empty());
        assert!(
            results.len() <= 8,
            "memory_search returns at most eight results"
        );
    }

    #[test]
    fn round_parser_uses_the_documented_now_ms_field() {
        let round = parse_program_round(
            r#"{"program_id":"program-1","round":1,"now_ms":1234,"results":[]}"#,
        )
        .unwrap();
        assert_eq!(round.program_id, "program-1");
        assert_eq!(round.round, 1);
        assert_eq!(round.now_ms, 1234);
        assert!(
            parse_program_round(
                r#"{"program_id":"program-1","round":1,"started_at_ms":1234,"results":[]}"#,
            )
            .is_err()
        );
    }

    #[test]
    fn request_parser_rejects_malformed_unknown_negative_out_of_order_and_refused_calls() {
        assert!(parse_program_request("{", 0).is_err());
        assert!(parse_program_request(r#"{"kind":"other"}"#, 0).is_err());
        assert!(parse_program_request(
            r#"{"kind":"call","seq":-1,"name":"fetch","arguments":{"url":"https://example.com"}}"#,
            0,
        )
        .is_err());
        assert!(parse_program_request(
            r#"{"kind":"call","seq":1,"name":"fetch","arguments":{"url":"https://example.com"}}"#,
            0,
        )
        .is_err());
        assert_eq!(
            parse_program_request(
                r#"{"kind":"call","seq":0,"name":"notify_owner","arguments":{}}"#,
                0,
            )
            .unwrap_err(),
            "program_tool_not_allowed"
        );
    }
}
