//! The Bots M028 round loop.
//!
//! One program run is a bounded sequence of script executions against the
//! durable call ledger. A call is recorded before it executes and settled once,
//! and its result is replayed into the next round, so a script never performs
//! the same call twice inside a run. The ledger, not the script, is the source
//! of truth: each round file is rebuilt from it.

use std::{
    path::Path,
    time::{Duration, Instant},
};

use eggui_store::{BotCheck, BotCheckRunFinish, BotRecord, CodingWorkspace, NewBotProgramCall};
use serde_json::Value;
use uuid::Uuid;

use super::checks::output_excerpt;
use super::program::{
    self, PROGRAM_MAX_CALLS, PROGRAM_MAX_ROUNDS, PROGRAM_TOTAL_BUDGET, ProgramCallRequest,
    ProgramRequest, ProgramResultRequest,
};
use crate::coding::check_runner::{self, CheckRunError, CheckRunOutput};
use crate::{AppState, now_ms};

/// The bounded terminal state of one program run.
///
/// A failed tool call is not a failure of the run: it is settled on the ledger
/// and replayed to the script as an error object. Only a protocol violation, a
/// cap, a runner error or an interrupt ends the run.
pub(crate) enum ProgramRun {
    Completed {
        output: CheckRunOutput,
        /// The terminal request, when the program called `result()`.
        terminal: Option<ProgramResultRequest>,
        calls: u32,
    },
    /// The workspace was busy; the pass retries later without a failure row.
    Busy,
    /// The coding runtime is not available.
    Unavailable,
    Failure {
        code: String,
        message: String,
        exit_code: Option<i32>,
        excerpt: Option<String>,
    },
}

/// What one round needs from the run, all of it fixed before the first round.
struct ProgramContext<'a> {
    bot_id: &'a str,
    check_id: &'a str,
    run_id: &'a str,
    driver: &'a str,
    now_ms: i64,
}

/// One script execution. The real implementation boots the check VM; the tests
/// script the same file protocol without a VM.
pub(crate) trait ProgramRoundRunner {
    async fn round(&self, root: &Path, driver: &str) -> Result<CheckRunOutput, CheckRunError>;
}

struct WorkspaceRound<'a> {
    state: &'a AppState,
    workspace: &'a CodingWorkspace,
    network: &'a str,
}

impl ProgramRoundRunner for WorkspaceRound<'_> {
    async fn round(&self, _root: &Path, driver: &str) -> Result<CheckRunOutput, CheckRunError> {
        check_runner::run(
            self.state,
            self.workspace,
            driver,
            "python",
            self.network,
            program::PROGRAM_ROUND_BUDGET,
        )
        .await
    }
}

/// Run one Python check as a program: prepare the harness files, drive the
/// rounds, then remove the driver.
pub(crate) async fn execute(
    state: &AppState,
    bot: &BotRecord,
    check: &BotCheck,
    workspace: &CodingWorkspace,
    run_id: &str,
    now: i64,
) -> ProgramRun {
    let root = Path::new(&workspace.root_path);
    let Ok(driver) = program::driver_path(&check.script_path) else {
        return failure(
            "program_script_invalid",
            "The check script path is not a Python program.",
            None,
            None,
        );
    };
    if program::prepare_program_files(root, &check.script_path).is_err() {
        return failure(
            "program_setup_failed",
            "The program workspace could not be prepared.",
            None,
            None,
        );
    }
    let runner = WorkspaceRound {
        state,
        workspace,
        network: &check.network,
    };
    let context = ProgramContext {
        bot_id: &bot.id,
        check_id: &check.id,
        run_id,
        driver: &driver,
        now_ms: now,
    };
    let outcome = drive(state, &runner, root, &context).await;
    program::remove_program_driver(root, &check.script_path);
    outcome
}

async fn drive<R: ProgramRoundRunner>(
    state: &AppState,
    runner: &R,
    root: &Path,
    context: &ProgramContext<'_>,
) -> ProgramRun {
    let started = Instant::now();
    let mut rounds = 0u32;
    loop {
        if rounds >= PROGRAM_MAX_ROUNDS {
            return failure(
                "program_round_limit",
                "The program used all eight rounds without finishing.",
                None,
                None,
            );
        }
        if budget_spent(started.elapsed()) {
            return failure(
                "program_budget_exhausted",
                "The program used its 300-second budget.",
                None,
                None,
            );
        }
        let Ok(calls) = state
            .store
            .list_bot_program_calls(context.run_id.to_owned())
            .await
        else {
            return failure(
                "program_ledger_unavailable",
                "The program call ledger could not be read.",
                None,
                None,
            );
        };
        let round = program::ProgramRound {
            program_id: context.run_id.to_owned(),
            round: rounds,
            now_ms: context.now_ms,
            results: program::replay_results(&calls),
        };
        if program::write_program_round(root, &round).is_err()
            || program::clear_program_request(root).is_err()
        {
            return failure(
                "program_setup_failed",
                "The program workspace could not be prepared.",
                None,
                None,
            );
        }
        let output = match runner.round(root, context.driver).await {
            Ok(output) => output,
            Err(CheckRunError::Busy) => return ProgramRun::Busy,
            Err(CheckRunError::RuntimeUnavailable) => return ProgramRun::Unavailable,
            Err(CheckRunError::Failed(message)) => {
                return failure("check_failed", &message, None, None);
            }
        };
        rounds += 1;
        if output.timed_out {
            return failure(
                "program_round_timeout",
                "The program round timed out.",
                Some(output.exit_code),
                Some(output_excerpt(&output)),
            );
        }
        let request = match program::read_program_request(root) {
            Ok(request) => request,
            Err(_) => {
                return failure(
                    "program_request_invalid",
                    "The program's request file could not be read.",
                    Some(output.exit_code),
                    Some(output_excerpt(&output)),
                );
            }
        };
        if output.exit_code == program::PROGRAM_CALL_EXIT_STATUS {
            let Some(text) = request else {
                return failure(
                    "program_request_missing",
                    "The program stopped for a tool call and wrote no request.",
                    Some(output.exit_code),
                    Some(output_excerpt(&output)),
                );
            };
            match program::parse_program_request(&text, calls.len() as i64) {
                Ok(ProgramRequest::Call(call)) => {
                    if let Some(code) = broker(state, context, &call).await {
                        return failure(
                            code,
                            "The program call could not be recorded.",
                            Some(output.exit_code),
                            None,
                        );
                    }
                    continue;
                }
                Ok(ProgramRequest::Result(result)) => {
                    return ProgramRun::Completed {
                        output,
                        terminal: Some(result),
                        calls: calls.len() as u32,
                    };
                }
                Err(code) => {
                    // A refused name or argument shape is recorded, so the
                    // owner can see what the script tried to call.
                    record_refusal(state, context, &text, &code).await;
                    let message = refusal_message(&code).to_owned();
                    return failure(
                        code,
                        &message,
                        Some(output.exit_code),
                        Some(output_excerpt(&output)),
                    );
                }
            }
        }
        if let Some(text) = request {
            return match program::parse_program_request(&text, calls.len() as i64) {
                Ok(ProgramRequest::Result(result)) => ProgramRun::Completed {
                    output,
                    terminal: Some(result),
                    calls: calls.len() as u32,
                },
                Ok(ProgramRequest::Call(_)) => failure(
                    "program_request_kind_invalid",
                    "The program wrote a call request but exited normally.",
                    Some(output.exit_code),
                    Some(output_excerpt(&output)),
                ),
                Err(code) => {
                    let message = refusal_message(&code).to_owned();
                    failure(
                        code,
                        &message,
                        Some(output.exit_code),
                        Some(output_excerpt(&output)),
                    )
                }
            };
        }
        return ProgramRun::Completed {
            output,
            terminal: None,
            calls: calls.len() as u32,
        };
    }
}

/// Record and execute one validated palette call. `None` means the script may
/// continue; the error value reaches it through the next round's replay.
async fn broker(
    state: &AppState,
    context: &ProgramContext<'_>,
    call: &ProgramCallRequest,
) -> Option<String> {
    let inserted = state
        .store
        .insert_bot_program_call(NewBotProgramCall {
            id: Uuid::new_v4().to_string(),
            check_id: context.check_id.to_owned(),
            run_id: context.run_id.to_owned(),
            seq: call.seq,
            tool: call.name.clone(),
            arguments_json: program::canonical_arguments_json(&call.arguments),
            arguments_digest: program::arguments_digest(&call.arguments),
            started_at_ms: context.now_ms,
        })
        .await;
    if inserted.is_err() {
        return Some("program_ledger_unavailable".to_owned());
    }
    let outcome = tokio::time::timeout(
        program::PROGRAM_ROUND_BUDGET,
        program::execute_palette_call(state, context.bot_id, call),
    )
    .await;
    let settled = match outcome {
        Ok(Ok(result)) => {
            state
                .store
                .settle_bot_program_call(
                    context.run_id.to_owned(),
                    call.seq,
                    "completed".to_owned(),
                    Some(result.result_json.clone()),
                    Some(program::text_digest(&result.result_json)),
                    None,
                    now_ms(),
                )
                .await
        }
        Ok(Err(code)) => {
            state
                .store
                .settle_bot_program_call(
                    context.run_id.to_owned(),
                    call.seq,
                    "failed".to_owned(),
                    None,
                    None,
                    Some(code),
                    now_ms(),
                )
                .await
        }
        Err(_) => {
            state
                .store
                .settle_bot_program_call(
                    context.run_id.to_owned(),
                    call.seq,
                    "failed".to_owned(),
                    None,
                    None,
                    Some("program_call_timeout".to_owned()),
                    now_ms(),
                )
                .await
        }
    };
    if settled.is_err() {
        return Some("program_ledger_unavailable".to_owned());
    }
    None
}

/// Append one failed ledger row for a refused call. Best effort: the refusal is
/// already the error the run returns, so a recording failure changes nothing.
async fn record_refusal(state: &AppState, context: &ProgramContext<'_>, text: &str, code: &str) {
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return;
    };
    let Some(seq) = value.get("seq").and_then(Value::as_i64) else {
        return;
    };
    if !(0..i64::from(PROGRAM_MAX_CALLS)).contains(&seq) {
        return;
    }
    let name = value
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    if name.is_empty() || name.chars().count() > 64 {
        return;
    }
    let arguments = value.get("arguments").cloned().unwrap_or(Value::Null);
    let inserted = state
        .store
        .insert_bot_program_call(NewBotProgramCall {
            id: Uuid::new_v4().to_string(),
            check_id: context.check_id.to_owned(),
            run_id: context.run_id.to_owned(),
            seq,
            tool: name.to_owned(),
            arguments_json: program::canonical_arguments_json(&arguments),
            arguments_digest: program::arguments_digest(&arguments),
            started_at_ms: context.now_ms,
        })
        .await;
    if inserted.is_ok() {
        let _ = state
            .store
            .settle_bot_program_call(
                context.run_id.to_owned(),
                seq,
                "failed".to_owned(),
                None,
                None,
                Some(code.to_owned()),
                now_ms(),
            )
            .await;
    }
}

/// Startup recovery. A pending row means the process died between the record
/// and the settle; the sweep marks it unknown and the run fails with
/// `program_interrupted`. Nothing is retried and no wake is enqueued.
pub(crate) async fn recover(state: &AppState) {
    let Ok(swept) = state.store.sweep_pending_program_calls().await else {
        return;
    };
    if swept.is_empty() {
        return;
    }
    let mut run_ids = swept
        .into_iter()
        .map(|(run_id, _)| run_id)
        .collect::<Vec<_>>();
    run_ids.sort_unstable();
    run_ids.dedup();
    for run_id in run_ids {
        // A settled run keeps its row; only the wake id would be filled.
        let _ = state
            .store
            .finish_bot_check_run(
                run_id,
                BotCheckRunFinish {
                    exit_code: None,
                    output_digest: None,
                    output_excerpt: None,
                    outcome: "failed".to_owned(),
                    wake_id: None,
                    error_code: Some("program_interrupted".to_owned()),
                    error_message: Some(
                        "EggUI restarted while this program was waiting on a tool call. The call was not retried."
                            .to_owned(),
                    ),
                    finished_at_ms: now_ms(),
                },
            )
            .await;
    }
}

fn budget_spent(elapsed: Duration) -> bool {
    elapsed >= PROGRAM_TOTAL_BUDGET
}

fn failure(
    code: impl Into<String>,
    message: &str,
    exit_code: Option<i32>,
    excerpt: Option<String>,
) -> ProgramRun {
    ProgramRun::Failure {
        code: code.into(),
        message: message.to_owned(),
        exit_code,
        excerpt,
    }
}

fn refusal_message(code: &str) -> &'static str {
    match code {
        "program_tool_not_allowed" => {
            "The program called a tool outside its read-only palette (fetch, memory_search)."
        }
        "program_tool_arguments_invalid" => "The program called a tool with invalid arguments.",
        "program_call_out_of_order" => "The program requested calls out of sequence.",
        "program_call_limit" => "The program exceeded sixteen calls.",
        "program_call_sequence_invalid" => "The program requested a negative call sequence.",
        "program_result_outcome_invalid" => "The program's result outcome is invalid.",
        _ => "The program wrote an invalid request.",
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use eggui_store::{BotCheckRunFinish, NewBotCheck, NewBotCheckRun, NewBotProgramCall};

    use super::*;
    use crate::bots::program::{prepare_program_files, replay_results};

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

    struct Fixture {
        bot_id: String,
        check_id: String,
        run_id: String,
        script: String,
        root: tempfile::TempDir,
    }

    async fn run_row(state: &AppState, bot_name: &str) -> Fixture {
        let bot = state.store.create_bot(Some(bot_name.into())).await.unwrap();
        let check_id = Uuid::new_v4().to_string();
        let check = state
            .store
            .create_bot_check(NewBotCheck {
                id: check_id.clone(),
                bot_id: bot.id.clone(),
                name: "Program test".to_owned(),
                script_path: format!("checks/{check_id}.py"),
                interval_seconds: 600,
                condition: "nonzero".to_owned(),
                next_run_at_ms: None,
                language: Some("python".to_owned()),
                network: Some("none".to_owned()),
            })
            .await
            .unwrap();
        let run = state
            .store
            .insert_bot_check_run(NewBotCheckRun {
                check_id: check.id.clone(),
                started_at_ms: now_ms(),
            })
            .await
            .unwrap();
        Fixture {
            bot_id: bot.id,
            check_id: check.id,
            run_id: run.id,
            script: check.script_path,
            root: tempfile::tempdir().unwrap(),
        }
    }

    fn output(exit_code: i32, timed_out: bool) -> CheckRunOutput {
        CheckRunOutput {
            exit_code,
            stdout: String::new(),
            stderr: String::new(),
            timed_out,
            digest: "round".to_owned(),
        }
    }

    enum Step {
        Call {
            name: &'static str,
            arguments: Value,
        },
        Result {
            outcome: &'static str,
            payload: Value,
        },
        Exit(i32),
        Timeout,
    }

    struct ScriptedRounds {
        steps: Mutex<std::vec::IntoIter<Step>>,
        seen: Mutex<Vec<usize>>,
        next_seq: Mutex<i64>,
    }

    impl ScriptedRounds {
        fn new(steps: Vec<Step>) -> Self {
            Self {
                steps: Mutex::new(steps.into_iter()),
                seen: Mutex::new(Vec::new()),
                next_seq: Mutex::new(0),
            }
        }
    }

    impl ProgramRoundRunner for ScriptedRounds {
        async fn round(&self, root: &Path, _driver: &str) -> Result<CheckRunOutput, CheckRunError> {
            let round = std::fs::read_to_string(root.join(".eggui-program/round.json")).unwrap();
            let round: Value = serde_json::from_str(&round).unwrap();
            self.seen
                .lock()
                .unwrap()
                .push(round["results"].as_array().unwrap().len());
            let step = self.steps.lock().unwrap().next().expect("a scripted step");
            let (exit_code, timed_out) = match step {
                Step::Call { name, arguments } => {
                    let mut seq = self.next_seq.lock().unwrap();
                    let request = serde_json::json!({
                        "kind": "call",
                        "seq": *seq,
                        "name": name,
                        "arguments": arguments,
                    });
                    *seq += 1;
                    std::fs::write(
                        root.join(".eggui-program/request.json"),
                        serde_json::to_vec(&request).unwrap(),
                    )
                    .unwrap();
                    (78, false)
                }
                Step::Result { outcome, payload } => {
                    let request = serde_json::json!({
                        "kind": "result",
                        "outcome": outcome,
                        "payload": payload,
                    });
                    std::fs::write(
                        root.join(".eggui-program/request.json"),
                        serde_json::to_vec(&request).unwrap(),
                    )
                    .unwrap();
                    (0, false)
                }
                Step::Exit(code) => (code, false),
                Step::Timeout => (0, true),
            };
            Ok(output(exit_code, timed_out))
        }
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

    #[tokio::test]
    async fn three_calls_complete_in_four_rounds_and_the_wake_names_the_count() {
        let (_directory, state) = test_state().await;
        let Fixture {
            bot_id,
            check_id,
            run_id,
            script,
            root,
        } = run_row(&state, "Program rounds").await;
        prepare_program_files(root.path(), &script).unwrap();
        let bot = state.store.get_bot(bot_id.clone()).await.unwrap().unwrap();
        state
            .store
            .create_memory(memory(
                "project",
                Some(&bot.folder_id),
                "Program scope",
                "roundmarker in this bot folder",
            ))
            .await
            .unwrap();
        let runner = ScriptedRounds::new(vec![
            Step::Call {
                name: "memory_search",
                arguments: serde_json::json!({"query": "roundmarker"}),
            },
            Step::Call {
                name: "memory_search",
                arguments: serde_json::json!({"query": "roundmarker"}),
            },
            Step::Call {
                name: "memory_search",
                arguments: serde_json::json!({"query": "roundmarker"}),
            },
            Step::Result {
                outcome: "wake",
                payload: serde_json::json!({"reason": "the third call changed"}),
            },
        ]);
        let context = ProgramContext {
            bot_id: &bot_id,
            check_id: &check_id,
            run_id: &run_id,
            driver: "checks/program.driver.py",
            now_ms: 1_000,
        };
        let outcome = drive(&state, &runner, root.path(), &context).await;
        let ProgramRun::Completed {
            terminal, calls, ..
        } = outcome
        else {
            panic!("the program should complete");
        };
        assert_eq!(calls, 3);
        let terminal = terminal.unwrap();
        assert_eq!(terminal.outcome, "wake");
        let reason = program::wake_reason("Program test", calls, &terminal.payload, &run_id);
        assert!(reason.contains("3 calls"), "{reason}");
        assert!(reason.chars().count() <= crate::bots::program::PROGRAM_WAKE_REASON_MAX);
        assert_eq!(*runner.seen.lock().unwrap(), vec![0, 1, 2, 3]);
        let ledger = state
            .store
            .list_bot_program_calls(run_id.clone())
            .await
            .unwrap();
        assert_eq!(ledger.len(), 3);
        assert!(ledger.iter().all(|call| call.state == "completed"));
        assert!(ledger.iter().all(|call| call.result_json.is_some()));
        let replay = replay_results(&ledger);
        assert_eq!(replay.len(), 3);
        assert_eq!(replay[0].name, "memory_search");
        assert!(replay[0].value["results"].as_array().is_some());
    }

    #[tokio::test]
    async fn a_refused_tool_is_recorded_and_ends_the_run() {
        let (_directory, state) = test_state().await;
        let Fixture {
            bot_id,
            check_id,
            run_id,
            script,
            root,
        } = run_row(&state, "Program refusal").await;
        prepare_program_files(root.path(), &script).unwrap();
        let runner = ScriptedRounds::new(vec![Step::Call {
            name: "notify_owner",
            arguments: serde_json::json!({}),
        }]);
        let context = ProgramContext {
            bot_id: &bot_id,
            check_id: &check_id,
            run_id: &run_id,
            driver: "checks/program.driver.py",
            now_ms: 1_000,
        };
        let outcome = drive(&state, &runner, root.path(), &context).await;
        let ProgramRun::Failure { code, .. } = outcome else {
            panic!("the refused call should fail the run");
        };
        assert_eq!(code, "program_tool_not_allowed");
        let ledger = state.store.list_bot_program_calls(run_id).await.unwrap();
        assert_eq!(ledger.len(), 1);
        assert_eq!(ledger[0].tool, "notify_owner");
        assert_eq!(ledger[0].state, "failed");
        assert_eq!(
            ledger[0].error_code.as_deref(),
            Some("program_tool_not_allowed")
        );
    }

    #[tokio::test]
    async fn a_failed_tool_call_is_settled_and_the_program_can_finish() {
        let (_directory, mut state) = test_state().await;
        // No Eggsearch client: the call fails deterministically without a
        // network round trip.
        state.eggsearch = None;
        let Fixture {
            bot_id,
            check_id,
            run_id,
            script,
            root,
        } = run_row(&state, "Program failure").await;
        prepare_program_files(root.path(), &script).unwrap();
        // `fetch` has no Eggsearch client in this state, so the call is settled
        // failed and the script is allowed to continue.
        let runner = ScriptedRounds::new(vec![
            Step::Call {
                name: "fetch",
                arguments: serde_json::json!({"url": "https://example.com"}),
            },
            Step::Result {
                outcome: "wake",
                payload: serde_json::json!({"reason": "the page changed"}),
            },
        ]);
        let context = ProgramContext {
            bot_id: &bot_id,
            check_id: &check_id,
            run_id: &run_id,
            driver: "checks/program.driver.py",
            now_ms: 1_000,
        };
        let outcome = drive(&state, &runner, root.path(), &context).await;
        let ProgramRun::Completed {
            terminal, calls, ..
        } = outcome
        else {
            panic!("a failed tool call should not end the run");
        };
        assert_eq!(calls, 1);
        assert_eq!(terminal.unwrap().outcome, "wake");
        let ledger = state.store.list_bot_program_calls(run_id).await.unwrap();
        assert_eq!(ledger[0].state, "failed");
        assert_eq!(
            ledger[0].error_code.as_deref(),
            Some("program_fetch_unavailable")
        );
        assert_eq!(
            replay_results(&ledger)[0].value["error"],
            "program_fetch_unavailable"
        );
    }

    #[tokio::test]
    async fn the_round_limit_stops_a_program_that_never_finishes() {
        let (_directory, state) = test_state().await;
        let Fixture {
            bot_id,
            check_id,
            run_id,
            script,
            root,
        } = run_row(&state, "Program rounds cap").await;
        prepare_program_files(root.path(), &script).unwrap();
        let steps = (0..8)
            .map(|_| Step::Call {
                name: "fetch",
                arguments: serde_json::json!({"url": "https://example.com"}),
            })
            .collect::<Vec<_>>();
        let runner = ScriptedRounds::new(steps);
        let context = ProgramContext {
            bot_id: &bot_id,
            check_id: &check_id,
            run_id: &run_id,
            driver: "checks/program.driver.py",
            now_ms: 1_000,
        };
        let outcome = drive(&state, &runner, root.path(), &context).await;
        let ProgramRun::Failure { code, .. } = outcome else {
            panic!("the round cap should end the run");
        };
        assert_eq!(code, "program_round_limit");
        assert_eq!(
            state
                .store
                .list_bot_program_calls(run_id)
                .await
                .unwrap()
                .len(),
            8
        );
    }

    #[tokio::test]
    async fn a_timed_out_round_ends_the_run_with_a_coded_failure() {
        let (_directory, state) = test_state().await;
        let Fixture {
            bot_id,
            check_id,
            run_id,
            script,
            root,
        } = run_row(&state, "Program timeout").await;
        prepare_program_files(root.path(), &script).unwrap();
        let runner = ScriptedRounds::new(vec![Step::Timeout]);
        let context = ProgramContext {
            bot_id: &bot_id,
            check_id: &check_id,
            run_id: &run_id,
            driver: "checks/program.driver.py",
            now_ms: 1_000,
        };
        let outcome = drive(&state, &runner, root.path(), &context).await;
        let ProgramRun::Failure { code, .. } = outcome else {
            panic!("the timeout should end the run");
        };
        assert_eq!(code, "program_round_timeout");
    }

    #[tokio::test]
    async fn a_normal_exit_without_a_request_completes_for_the_condition_path() {
        let (_directory, state) = test_state().await;
        let Fixture {
            bot_id,
            check_id,
            run_id,
            script,
            root,
        } = run_row(&state, "Program plain").await;
        prepare_program_files(root.path(), &script).unwrap();
        // A Python check that never calls a helper is the M027 script shape:
        // it completes with no terminal request and the condition decides.
        let runner = ScriptedRounds::new(vec![Step::Exit(0)]);
        let context = ProgramContext {
            bot_id: &bot_id,
            check_id: &check_id,
            run_id: &run_id,
            driver: "checks/program.driver.py",
            now_ms: 1_000,
        };
        let outcome = drive(&state, &runner, root.path(), &context).await;
        let ProgramRun::Completed {
            terminal, calls, ..
        } = outcome
        else {
            panic!("a plain script completes");
        };
        assert!(terminal.is_none());
        assert_eq!(calls, 0);
        assert!(
            state
                .store
                .list_bot_program_calls(run_id)
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn recovery_fails_the_run_and_marks_the_call_unknown_without_a_wake() {
        let (_directory, state) = test_state().await;
        let Fixture {
            check_id, run_id, ..
        } = run_row(&state, "Program recovery").await;
        state
            .store
            .insert_bot_program_call(NewBotProgramCall {
                id: Uuid::new_v4().to_string(),
                check_id: check_id.clone(),
                run_id: run_id.clone(),
                seq: 0,
                tool: "fetch".to_owned(),
                arguments_json: "{\"url\":\"https://example.com\"}".to_owned(),
                arguments_digest: "digest".to_owned(),
                started_at_ms: 1_000,
            })
            .await
            .unwrap();
        recover(&state).await;
        let ledger = state
            .store
            .list_bot_program_calls(run_id.clone())
            .await
            .unwrap();
        assert_eq!(ledger[0].state, "unknown");
        assert_eq!(ledger[0].error_code.as_deref(), Some("program_interrupted"));
        let run = state
            .store
            .list_bot_check_runs(check_id, 1)
            .await
            .unwrap()
            .pop()
            .unwrap();
        assert_eq!(run.outcome, "failed");
        assert_eq!(run.error_code.as_deref(), Some("program_interrupted"));
        assert!(run.wake_id.is_none());
        // Idempotent: a second recovery changes nothing.
        recover(&state).await;
        let ledger = state.store.list_bot_program_calls(run_id).await.unwrap();
        assert_eq!(ledger[0].state, "unknown");
    }

    #[tokio::test]
    async fn a_settled_run_is_not_rewritten_by_a_later_recovery() {
        let (_directory, state) = test_state().await;
        let Fixture {
            check_id, run_id, ..
        } = run_row(&state, "Program settled").await;
        state
            .store
            .finish_bot_check_run(
                run_id.clone(),
                BotCheckRunFinish {
                    exit_code: Some(0),
                    output_digest: None,
                    output_excerpt: None,
                    outcome: "quiet".to_owned(),
                    wake_id: None,
                    error_code: None,
                    error_message: None,
                    finished_at_ms: now_ms(),
                },
            )
            .await
            .unwrap();
        state
            .store
            .insert_bot_program_call(NewBotProgramCall {
                id: Uuid::new_v4().to_string(),
                check_id: check_id.clone(),
                run_id,
                seq: 0,
                tool: "fetch".to_owned(),
                arguments_json: "{}".to_owned(),
                arguments_digest: "digest".to_owned(),
                started_at_ms: 1_000,
            })
            .await
            .unwrap();
        recover(&state).await;
        let run = state
            .store
            .list_bot_check_runs(check_id, 1)
            .await
            .unwrap()
            .pop()
            .unwrap();
        assert_eq!(run.outcome, "quiet");
        assert_eq!(run.exit_code, Some(0));
    }
}
