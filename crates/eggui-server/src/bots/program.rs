//! Deterministic policy, file protocol and broker adapter for Bots M028
//! program calls.
//!
//! The harness owns every file here: the prelude, the driver, the round file
//! and the request file. A check script only ever calls the four prelude
//! helpers; it never writes the protocol files itself. Palette validation,
//! canonical argument digests and the two read-only adapters live here; the
//! round loop lives in `program_run`.

use std::{io::Read as _, path::Path, time::Duration};

use eggui_store::BotProgramCall;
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

/// Workspace-relative directory the harness owns inside a check workspace.
pub(crate) const PROGRAM_DIRECTORY: &str = ".eggui-program";
pub(crate) const PROGRAM_PRELUDE_FILE: &str = "eggui_program.py";
pub(crate) const PROGRAM_ROUND_FILE: &str = "round.json";
pub(crate) const PROGRAM_REQUEST_FILE: &str = "request.json";
/// The driver sits beside the owner's script so the one validated path shape,
/// `checks/<name>.py`, covers it unchanged.
pub(crate) const PROGRAM_DRIVER_SUFFIX: &str = ".driver.py";
pub(crate) const PROGRAM_SCRIPT_SUFFIX: &str = ".py";
/// Maximum bytes read from `request.json` before the request is refused.
pub(crate) const PROGRAM_REQUEST_CAP: usize = 64 * 1024;

/// The harness writes this source to `checks/<name>.driver.py`.
///
/// The prelude runs in its own globals and the owner's script runs in fresh
/// globals that expose exactly `tool`, `now`, `log` and `result`, so a script
/// variable can never corrupt the memo table. `python3 -I` keeps the script
/// directory off `sys.path`, which is why the prelude is executed rather
/// than imported.
pub(crate) const DRIVER: &str = r#"import builtins
from pathlib import Path

_here = Path(__file__).resolve()
if not _here.name.endswith(".driver.py"):
    raise SystemExit("eggui: the program driver name is invalid")
_stem = _here.name[: -len(".driver.py")]
_script_name = "checks/" + _stem + ".py"
_script = _here.with_name(_stem + ".py")
_directory = _here.parent.parent / ".eggui-program"
_prelude_file = _directory / "eggui_program.py"

with _prelude_file.open("r", encoding="utf-8") as _file:
    _prelude_source = _file.read()
with _script.open("r", encoding="utf-8") as _file:
    _script_source = _file.read()

_prelude_globals = {
    "__name__": "__eggui_program__",
    "__file__": str(_prelude_file),
    "__builtins__": builtins,
}
exec(compile(_prelude_source, str(_prelude_file), "exec"), _prelude_globals)

_script_globals = {
    "__name__": "__main__",
    "__file__": _script_name,
    "__builtins__": builtins,
    "tool": _prelude_globals["tool"],
    "now": _prelude_globals["now"],
    "log": _prelude_globals["log"],
    "result": _prelude_globals["result"],
}
exec(compile(_script_source, _script_name, "exec"), _script_globals)
"#;

/// `checks/<stem>.py` → `checks/<stem>.driver.py`. Any other shape is
/// refused before a file is written.
pub(crate) fn driver_path(script_relative: &str) -> Result<String, String> {
    let (directory, name) = script_relative
        .split_once('/')
        .ok_or_else(|| "program_script_invalid".to_owned())?;
    let stem = name
        .strip_suffix(PROGRAM_SCRIPT_SUFFIX)
        .ok_or_else(|| "program_script_invalid".to_owned())?;
    let safe = stem
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.'));
    if directory != "checks" || stem.is_empty() || !safe {
        return Err("program_script_invalid".to_owned());
    }
    Ok(format!("checks/{stem}{PROGRAM_DRIVER_SUFFIX}"))
}

/// Write the prelude and the driver for one run. The script's own
/// `state.json` survives: only harness-owned files are replaced.
pub(crate) fn prepare_program_files(root: &Path, script_relative: &str) -> Result<(), String> {
    let driver = driver_path(script_relative)?;
    let directory = root.join(PROGRAM_DIRECTORY);
    if directory.is_symlink() {
        let _ = std::fs::remove_file(&directory);
    }
    std::fs::create_dir_all(&directory).map_err(|_| "program_setup_failed".to_owned())?;
    // The driver sits beside the script; the directory itself is created by the
    // check that wrote the script, and created here so a first run never races it.
    std::fs::create_dir_all(root.join("checks")).map_err(|_| "program_setup_failed".to_owned())?;
    write_owned_file(&directory.join(PROGRAM_PRELUDE_FILE), PRELUDE.as_bytes())?;
    write_owned_file(&root.join(driver), DRIVER.as_bytes())?;
    Ok(())
}

/// Replace one harness-owned file, never writing through a planted symlink.
fn write_owned_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if path.is_symlink() {
        let _ = std::fs::remove_file(path);
    }
    std::fs::write(path, bytes).map_err(|_| "program_setup_failed".to_owned())
}

/// Publish one round file. It is parsed back first so a malformed contract can
/// never reach a script as a confusing traceback.
pub(crate) fn write_program_round(root: &Path, round: &ProgramRound) -> Result<(), String> {
    let text = serde_json::to_string(round).map_err(|_| "program_round_invalid".to_owned())?;
    parse_program_round(&text)?;
    let directory = root.join(PROGRAM_DIRECTORY);
    std::fs::create_dir_all(&directory).map_err(|_| "program_setup_failed".to_owned())?;
    std::fs::write(directory.join(PROGRAM_ROUND_FILE), text)
        .map_err(|_| "program_setup_failed".to_owned())
}

/// Remove the previous round's request so a normal exit can never be read as a
/// call from an earlier round.
pub(crate) fn clear_program_request(root: &Path) -> Result<(), String> {
    match std::fs::remove_file(root.join(PROGRAM_DIRECTORY).join(PROGRAM_REQUEST_FILE)) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err("program_setup_failed".to_owned()),
    }
}

/// Read the script's request, bounded. `Ok(None)` means the script wrote none.
pub(crate) fn read_program_request(root: &Path) -> Result<Option<String>, String> {
    let path = root.join(PROGRAM_DIRECTORY).join(PROGRAM_REQUEST_FILE);
    let file = match std::fs::File::open(&path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("program_setup_failed".to_owned()),
    };
    let mut bytes = Vec::new();
    file.take((PROGRAM_REQUEST_CAP + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| "program_setup_failed".to_owned())?;
    if bytes.len() > PROGRAM_REQUEST_CAP {
        return Err("program_request_invalid".to_owned());
    }
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| "program_request_invalid".to_owned())
}

/// Remove the driver after a run; the prelude stays for the next run and the
/// script's own state file is untouched.
pub(crate) fn remove_program_driver(root: &Path, script_relative: &str) {
    if let Ok(driver) = driver_path(script_relative) {
        let path = root.join(driver);
        if path.is_file() || path.is_symlink() {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Rebuild the round file's replay results from the durable ledger. A completed
/// call replays its stored value; a failed or interrupted call replays a bounded
/// error object so the script can continue deterministically.
pub(crate) fn replay_results(calls: &[BotProgramCall]) -> Vec<ProgramReplayResult> {
    calls
        .iter()
        .map(|call| {
            let value = match call.state.as_str() {
                "completed" => call
                    .result_json
                    .as_deref()
                    .and_then(|text| serde_json::from_str(text).ok())
                    .unwrap_or(Value::Null),
                _ => serde_json::json!({
                    "error": call
                        .error_code
                        .clone()
                        .unwrap_or_else(|| "program_call_failed".to_owned()),
                }),
            };
            ProgramReplayResult {
                seq: call.seq,
                name: call.tool.clone(),
                digest: call.arguments_digest.clone(),
                value,
            }
        })
        .collect()
}

pub(crate) fn text_digest(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

/// The one wake a program's terminal payload enqueues. It always names the
/// program and the completed call count and never exceeds the store's reason
/// bound.
pub(crate) fn wake_reason(check_name: &str, calls: u32, payload: &Value, run_id: &str) -> String {
    let name = one_line(check_name, 120);
    let summary = payload_summary(payload);
    let head = if summary.is_empty() {
        format!("Program \"{name}\" woke")
    } else {
        format!("Program \"{name}\" woke: {summary}")
    };
    let tail = format!(
        " · {calls} call{} · run {run_id}",
        if calls == 1 { "" } else { "s" }
    );
    let budget = PROGRAM_WAKE_REASON_MAX
        .min(eggui_store::MAX_BOT_WAKE_REASON_CHARS)
        .saturating_sub(tail.chars().count());
    let head: String = head.chars().take(budget).collect();
    format!("{head}{tail}")
}

fn payload_summary(payload: &Value) -> String {
    if let Some(object) = payload.as_object() {
        for key in ["reason", "summary", "message", "title", "text"] {
            if let Some(text) = object.get(key).and_then(Value::as_str) {
                let text = one_line(text, 600);
                if !text.is_empty() {
                    return text;
                }
            }
        }
    }
    let text = serde_json::to_string(payload).unwrap_or_else(|_| "null".to_owned());
    one_line(&text, 600)
}

fn one_line(text: &str, cap: usize) -> String {
    let mut out = String::new();
    let mut space = false;
    for character in text.chars() {
        if out.chars().count() >= cap {
            break;
        }
        if character.is_control() || character.is_whitespace() {
            if !space && !out.is_empty() {
                out.push(' ');
                space = true;
            }
        } else {
            out.push(character);
            space = false;
        }
    }
    out.trim_end().to_owned()
}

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
    use crate::bots::test_support::{fetch_document_body, recording_mcp};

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

    /// The `fetch` adapter end to end: the canonical tool name, the web item
    /// shape, and the text and SHA-256 the program replays.
    #[tokio::test]
    async fn a_fetch_call_reads_the_document_and_keeps_its_digest() {
        let (_directory, mut state) = test_state().await;
        let (endpoint, calls) = recording_mcp(
            vec!["web_search", "fetch"],
            vec![("fetch", fetch_document_body("canonical body"))],
        )
        .await;
        state.eggsearch =
            Some(eggui_integrations::eggsearch::EggsearchClient::new(&endpoint).unwrap());

        let outcome = execute_palette_call(
            &state,
            "bot-unused",
            &call(
                "fetch",
                serde_json::json!({"url": "https://example.com/docs"}),
            ),
        )
        .await
        .expect("the fetch adapter returns the document");
        let value: Value = serde_json::from_str(&outcome.result_json).unwrap();
        assert_eq!(value["url"], "https://example.com/docs");
        assert_eq!(value["text"], "canonical body");
        assert_eq!(value["sha256"].as_str().unwrap().len(), 64);

        let recorded = calls.lock().await.clone();
        let (name, arguments) = recorded.last().expect("the adapter called one tool");
        assert_eq!(name, "fetch");
        assert_eq!(arguments["items"]["type"], "web");
        assert_eq!(arguments["items"]["url"], "https://example.com/docs");
    }

    /// A read that yields no document is a coded failed call, and no Eggsearch
    /// at all is a different code, so the program can tell them apart.
    #[tokio::test]
    async fn a_fetch_without_a_document_or_a_server_is_a_coded_failure() {
        let (_directory, mut state) = test_state().await;
        let (endpoint, _calls) = recording_mcp(
            vec!["web_search", "fetch"],
            vec![(
                "fetch",
                serde_json::json!({"structuredContent": {"results": [{
                    "ok": false,
                    "label": "https://example.com/docs",
                    "error": "fixture fetch failed"
                }]}}),
            )],
        )
        .await;
        let request = call(
            "fetch",
            serde_json::json!({"url": "https://example.com/docs"}),
        );
        state.eggsearch =
            Some(eggui_integrations::eggsearch::EggsearchClient::new(&endpoint).unwrap());
        let error = execute_palette_call(&state, "bot-unused", &request)
            .await
            .unwrap_err();
        assert_eq!(error, "program_fetch_failed");

        state.eggsearch = None;
        let error = execute_palette_call(&state, "bot-unused", &request)
            .await
            .unwrap_err();
        assert_eq!(error, "program_fetch_unavailable");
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
        // The ledger cap: a seventeenth call is refused even in sequence.
        assert_eq!(
            parse_program_request(
                r#"{"kind":"call","seq":16,"name":"fetch","arguments":{"url":"https://example.com"}}"#,
                16,
            )
            .unwrap_err(),
            "program_call_limit"
        );
    }

    fn row(
        seq: i64,
        tool: &str,
        digest: &str,
        result_json: Option<&str>,
        error_code: Option<&str>,
    ) -> BotProgramCall {
        BotProgramCall {
            id: format!("call-{seq}"),
            check_id: "check-1".to_owned(),
            run_id: "run-1".to_owned(),
            seq,
            tool: tool.to_owned(),
            arguments_json: "{}".to_owned(),
            arguments_digest: digest.to_owned(),
            state: if result_json.is_some() {
                "completed".to_owned()
            } else if error_code.is_some() {
                "failed".to_owned()
            } else {
                "unknown".to_owned()
            },
            result_json: result_json.map(str::to_owned),
            result_digest: None,
            error_code: error_code.map(str::to_owned),
            started_at_ms: 1,
            finished_at_ms: Some(2),
        }
    }

    #[test]
    fn driver_path_maps_a_python_script_and_refuses_other_shapes() {
        assert_eq!(
            driver_path("checks/abc.py").unwrap(),
            "checks/abc.driver.py"
        );
        for bad in [
            "abc.py",
            "checks/abc.sh",
            "checks/abc",
            "checks//abc.py",
            "checks/../abc.py",
            "checks/.py",
            "other/abc.py",
        ] {
            assert!(driver_path(bad).is_err(), "{bad}");
        }
        // The runner's own validator accepts the driver shape unchanged.
        assert!(
            crate::coding::check_runner::validate_script_path(
                "checks/abc.driver.py",
                crate::coding::check_runner::CheckLanguage::Python,
            )
            .is_ok()
        );
    }

    #[test]
    fn prepare_rewrites_harness_files_and_keeps_the_script_state() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        std::fs::create_dir_all(root.join(PROGRAM_DIRECTORY)).unwrap();
        std::fs::write(
            root.join(PROGRAM_DIRECTORY).join("state.json"),
            "{\"seen\":1}",
        )
        .unwrap();
        prepare_program_files(root, "checks/one.py").unwrap();
        assert_eq!(
            std::fs::read_to_string(root.join(PROGRAM_DIRECTORY).join(PROGRAM_PRELUDE_FILE))
                .unwrap(),
            PRELUDE
        );
        assert_eq!(
            std::fs::read_to_string(root.join("checks/one.driver.py")).unwrap(),
            DRIVER
        );
        assert_eq!(
            std::fs::read_to_string(root.join(PROGRAM_DIRECTORY).join("state.json")).unwrap(),
            "{\"seen\":1}"
        );
        remove_program_driver(root, "checks/one.py");
        assert!(!root.join("checks/one.driver.py").exists());
    }

    #[test]
    fn a_request_larger_than_the_cap_is_refused_and_clear_is_idempotent() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        prepare_program_files(root, "checks/one.py").unwrap();
        assert!(read_program_request(root).unwrap().is_none());
        clear_program_request(root).unwrap();
        std::fs::write(
            root.join(PROGRAM_DIRECTORY).join(PROGRAM_REQUEST_FILE),
            "x".repeat(PROGRAM_REQUEST_CAP + 1),
        )
        .unwrap();
        assert_eq!(
            read_program_request(root).unwrap_err(),
            "program_request_invalid"
        );
    }

    #[test]
    fn replay_maps_a_completed_row_and_a_failed_row() {
        let calls = vec![
            row(0, "fetch", "digest-a", Some(r#"{"url":"https://a"}"#), None),
            row(1, "fetch", "digest-b", None, Some("program_fetch_failed")),
            row(2, "fetch", "digest-c", None, None),
        ];
        let replay = replay_results(&calls);
        assert_eq!(replay.len(), 3);
        assert_eq!(replay[0].seq, 0);
        assert_eq!(replay[0].digest, "digest-a");
        assert_eq!(replay[0].value["url"], "https://a");
        assert_eq!(replay[1].value["error"], "program_fetch_failed");
        assert_eq!(replay[2].value["error"], "program_call_failed");
    }

    #[test]
    fn the_wake_reason_names_the_program_and_the_call_count_and_is_bounded() {
        let reason = wake_reason(
            "Nightly",
            3,
            &serde_json::json!({"outcome": "wake", "reason": "the page changed"}),
            "run-1",
        );
        assert!(reason.contains("Nightly"), "{reason}");
        assert!(reason.contains("3 calls"), "{reason}");
        assert!(reason.contains("the page changed"), "{reason}");
        assert!(reason.chars().count() <= PROGRAM_WAKE_REASON_MAX);
        let single = wake_reason("Nightly", 1, &serde_json::json!({}), "run-1");
        assert!(single.contains("1 call"), "{single}");
        let long = wake_reason(
            &"n".repeat(5_000),
            2,
            &serde_json::json!({"reason": "r".repeat(5_000)}),
            "run-2",
        );
        assert!(long.chars().count() <= PROGRAM_WAKE_REASON_MAX);
    }

    fn python_available() -> bool {
        std::process::Command::new("python3")
            .arg("--version")
            .output()
            .map(|output| output.status.success())
            .unwrap_or(false)
    }

    fn run_driver(root: &Path, script: &str) -> std::process::Output {
        let driver = driver_path(script).unwrap();
        std::process::Command::new("python3")
            .args(["-I", &driver])
            .current_dir(root)
            .output()
            .unwrap()
    }

    fn round_file(round: u32, results: Vec<ProgramReplayResult>) -> ProgramRound {
        ProgramRound {
            program_id: "run-1".to_owned(),
            round,
            now_ms: 7,
            results,
        }
    }

    /// The prelude and driver contract, executed by a real interpreter. The
    /// stored result must satisfy the second run's call without a request.
    #[test]
    fn the_driver_replays_a_stored_call_instead_of_requesting_it_again() {
        if !python_available() {
            eprintln!("skipping: python3 is not on PATH");
            return;
        }
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let script = "checks/replay.py";
        prepare_program_files(root, script).unwrap();
        std::fs::write(
            root.join(script),
            "value = tool(\"memory_search\", query=\"m028 replay\")\n\
             print(value[\"results\"][0][\"title\"])\n\
             print(now())\n",
        )
        .unwrap();

        write_program_round(root, &round_file(0, Vec::new())).unwrap();
        clear_program_request(root).unwrap();
        let first = run_driver(root, script);
        assert_eq!(first.status.code(), Some(PROGRAM_CALL_EXIT_STATUS));
        let request: Value = serde_json::from_str(
            &std::fs::read_to_string(root.join(PROGRAM_DIRECTORY).join(PROGRAM_REQUEST_FILE))
                .unwrap(),
        )
        .unwrap();
        assert_eq!(request["kind"], "call");
        assert_eq!(request["seq"], 0);
        assert_eq!(request["name"], "memory_search");
        let digest = arguments_digest(&request["arguments"]);

        write_program_round(
            root,
            &round_file(
                1,
                vec![ProgramReplayResult {
                    seq: 0,
                    name: "memory_search".to_owned(),
                    digest,
                    value: serde_json::json!({"results": [{"title": "replayed"}]}),
                }],
            ),
        )
        .unwrap();
        clear_program_request(root).unwrap();
        let second = run_driver(root, script);
        assert!(second.status.success(), "{second:?}");
        let stdout = String::from_utf8_lossy(&second.stdout);
        assert!(stdout.contains("replayed"), "{stdout}");
        assert!(stdout.contains('7'), "now() is the run instant: {stdout}");
        assert!(
            !root
                .join(PROGRAM_DIRECTORY)
                .join(PROGRAM_REQUEST_FILE)
                .exists(),
            "a replayed call must not request again"
        );
    }

    #[test]
    fn an_uncaught_exception_stays_an_ordinary_run_and_a_result_is_terminal() {
        if !python_available() {
            eprintln!("skipping: python3 is not on PATH");
            return;
        }
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let failing = "checks/failing.py";
        prepare_program_files(root, failing).unwrap();
        std::fs::write(root.join(failing), "raise SystemExit(1)\n").unwrap();
        write_program_round(root, &round_file(0, Vec::new())).unwrap();
        clear_program_request(root).unwrap();
        let failed = run_driver(root, failing);
        assert_eq!(failed.status.code(), Some(1));
        assert!(
            !root
                .join(PROGRAM_DIRECTORY)
                .join(PROGRAM_REQUEST_FILE)
                .exists()
        );

        let terminating = "checks/terminating.py";
        prepare_program_files(root, terminating).unwrap();
        std::fs::write(
            root.join(terminating),
            "result({\"outcome\": \"wake\", \"reason\": \"changed\"})\n",
        )
        .unwrap();
        clear_program_request(root).unwrap();
        let done = run_driver(root, terminating);
        assert!(done.status.success(), "{done:?}");
        let request: Value = serde_json::from_str(
            &std::fs::read_to_string(root.join(PROGRAM_DIRECTORY).join(PROGRAM_REQUEST_FILE))
                .unwrap(),
        )
        .unwrap();
        assert_eq!(request["kind"], "result");
        assert_eq!(request["outcome"], "wake");
        assert_eq!(request["payload"]["reason"], "changed");
    }
}
