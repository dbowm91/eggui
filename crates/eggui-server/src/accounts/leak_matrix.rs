//! Shared-process component leak matrix for Hosting H002.
//!
//! These tests create two real account runtimes and then exercise the exact
//! process-wide handles cloned by AppState::for_runtime. An assertion failure
//! in one of the raw-id maps is a concrete leak finding; do not convert it to
//! an expected panic or otherwise hide it.

use std::{
    path::PathBuf,
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

use axum::http::StatusCode;
use eggui_core::{GenerationEvent, GenerationEventKind, PendingQuestion};
use eggui_store::{BeginRun, Store};
use tempfile::TempDir;
use tokio::sync::watch;

use crate::{AppState, accounts::paths::AccountPaths, append_run_event, reset_browser_profile};

struct AccountPair {
    _directory: TempDir,
    a: crate::accounts::AccountRuntime,
    b: crate::accounts::AccountRuntime,
}

impl AccountPair {
    async fn open() -> Self {
        let directory = tempfile::tempdir().expect("temporary account data root");
        let a_paths = AccountPaths::new(directory.path(), "tenant-a").unwrap();
        let b_paths = AccountPaths::new(directory.path(), "tenant-b").unwrap();
        let control = std::sync::Arc::new(
            eggui_control::ControlStore::open_sync(directory.path().join("control.sqlite3"))
                .expect("open the control store"),
        );
        let a = crate::accounts::AccountRuntime::open("tenant-a", a_paths, control.clone())
            .await
            .expect("open account A runtime");
        let b = crate::accounts::AccountRuntime::open("tenant-b", b_paths, control)
            .await
            .expect("open account B runtime");
        assert_ne!(a.store.path(), b.store.path());
        Self {
            _directory: directory,
            a,
            b,
        }
    }

    fn states(&self) -> (AppState, AppState) {
        let process = AppState::new(
            "127.0.0.1:1",
            self.a.providers.clone(),
            self.a.store.clone(),
        );
        (
            process.for_runtime("tenant-a", "owner", &self.a),
            process.for_runtime("tenant-b", "owner", &self.b),
        )
    }
}

async fn start_run(store: &Store, content: &str) -> String {
    let conversation = store.create_conversation().await.unwrap();
    store
        .begin_run(BeginRun {
            conversation_id: conversation.id,
            user_content: content.to_owned(),
            tool: None,
            attachments: Vec::new(),
            evidence_ids: Vec::new(),
            model_connection_id: "fixture-connection".into(),
            model_id: "fixture-model".into(),
            scheduled_task_run_id: None,
        })
        .await
        .unwrap()
        .run
        .id
}

fn account_browser_profile(store: &Store) -> PathBuf {
    store
        .path()
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."))
        .join("browser")
        .join("profile")
}

#[tokio::test]
async fn cancel_channel_is_account_scoped_in_shared_map_leak_matrix() {
    let pair = AccountPair::open().await;
    let (state_a, state_b) = pair.states();
    let run_id = start_run(&pair.a.store, "A cancellation marker").await;
    let (sender, receiver) = watch::channel(false);
    state_a
        .cancellations
        .lock()
        .unwrap()
        .insert(run_id.clone(), sender.clone());

    let b_sender = state_b.cancellations.lock().unwrap().get(&run_id).cloned();
    if let Some(sender) = &b_sender {
        let _ = sender.send(true);
    }
    let channel_open_for_a = sender.receiver_count() > 0;
    let a_run_cancelled = *receiver.borrow();

    assert!(
        b_sender.is_none() && !a_run_cancelled && channel_open_for_a,
        "B must not resolve or send on A's cancellation channel"
    );
}

#[tokio::test]
async fn question_registry_is_account_scoped_in_leak_matrix() {
    let pair = AccountPair::open().await;
    let (state_a, state_b) = pair.states();
    let run_id = start_run(&pair.a.store, "A question marker").await;
    let question_id = format!("question-{run_id}");
    let mut receiver = state_a.questions.register(crate::questions::QuestionSet {
        id: question_id.clone(),
        run_id,
        conversation_id: "tenant-a-conversation".into(),
        questions: vec![PendingQuestion {
            id: "q1".into(),
            prompt: "A-only question?".into(),
            options: Vec::new(),
            allow_freeform: true,
            allow_skip: true,
        }],
        created_at_ms: 1,
    });

    let visible_to_b = state_b.questions.get(&question_id).is_some();
    let answer_accepted_from_b = state_b.questions.answer(&question_id, Vec::new());
    let answer_reached_a = receiver.try_recv().is_ok();
    assert!(
        !visible_to_b && !answer_accepted_from_b && !answer_reached_a,
        "B must neither fetch nor answer A's pending question"
    );
}

#[tokio::test]
async fn agent_question_map_is_account_scoped_in_leak_matrix() {
    let pair = AccountPair::open().await;
    let (state_a, state_b) = pair.states();
    let run_id = start_run(&pair.a.store, "A child-answer marker").await;
    let message_id = format!("agent-message-{run_id}");
    let (sender, receiver) = watch::channel(None::<String>);
    state_a
        .agent_questions
        .lock()
        .unwrap()
        .insert(message_id.clone(), sender);

    let b_sender = state_b
        .agent_questions
        .lock()
        .unwrap()
        .get(&message_id)
        .cloned();
    let b_sent_answer = b_sender
        .as_ref()
        .is_some_and(|sender| sender.send(Some("B's answer".into())).is_ok());
    let a_observed_answer = receiver.has_changed().unwrap_or(false);
    assert!(
        b_sender.is_none() && !b_sent_answer && !a_observed_answer,
        "B must not resolve or answer A's parked child question"
    );
}

#[tokio::test]
async fn coding_result_parts_are_account_scoped_in_leak_matrix() {
    let pair = AccountPair::open().await;
    let (state_a, state_b) = pair.states();
    let run_id = start_run(&pair.a.store, "A coding result marker").await;
    let part = serde_json::json!({"type": "coding_result", "summary": "A-only result"});
    state_a.coding_results.record(&run_id, part.clone());

    let taken_by_b = state_b.coding_results.take(&run_id);
    let still_pending_for_a = state_a.coding_results.snapshot(&run_id);
    assert!(
        taken_by_b.is_empty() && still_pending_for_a == vec![part],
        "B must not take A's pending coding result"
    );
}

#[tokio::test]
async fn document_parts_are_account_scoped_in_leak_matrix() {
    let pair = AccountPair::open().await;
    let (state_a, state_b) = pair.states();
    let run_id = start_run(&pair.a.store, "A document marker").await;
    let part = serde_json::json!({"type": "document", "title": "A-only document"});
    state_a.document_parts.record(&run_id, part.clone());

    let taken_by_b = state_b.document_parts.take(&run_id);
    let still_pending_for_a = state_a.document_parts.snapshot(&run_id);
    assert!(
        taken_by_b.is_empty() && still_pending_for_a == vec![part],
        "B must not take A's pending document part"
    );
}

#[tokio::test]
async fn coding_notes_are_account_scoped_in_leak_matrix() {
    let pair = AccountPair::open().await;
    let (state_a, state_b) = pair.states();
    let run_id = start_run(&pair.a.store, "A coding note marker").await;
    state_a
        .coding_notes
        .record(&run_id, "A-only coding summary".into());

    assert!(
        state_b.coding_notes.get(&run_id).is_none(),
        "B must not read A's last completed coding summary"
    );
}

#[tokio::test]
async fn shared_notifies_never_cross_account_event_rows_leak_matrix() {
    let pair = AccountPair::open().await;
    let (state_a, state_b) = pair.states();
    let a_run_id = start_run(&pair.a.store, "A stream marker").await;
    let b_run_id = start_run(&pair.b.store, "B stream marker").await;

    let event_wake = state_b.event_notify.notified();
    tokio::pin!(event_wake);
    event_wake.as_mut().enable();
    let workspace_wake = state_b.workspace_notify.notified();
    tokio::pin!(workspace_wake);
    workspace_wake.as_mut().enable();

    append_run_event(
        &state_a,
        GenerationEvent {
            version: eggui_core::GENERATION_EVENT_VERSION,
            run_id: a_run_id.clone(),
            sequence: 1,
            event: GenerationEventKind::TextDelta {
                text: "A stream marker".into(),
            },
        },
    )
    .await
    .expect("append A's durable event");
    state_a.workspace_notify.notify_waiters();
    event_wake.await;
    workspace_wake.await;

    let a_rows = state_a
        .store
        .events_after(a_run_id.clone(), 0, 100)
        .await
        .unwrap();
    let b_rows_for_a_id = state_b.store.events_after(a_run_id, 0, 100).await.unwrap();
    let b_rows_for_b_id = state_b.store.events_after(b_run_id, 0, 100).await.unwrap();
    assert_eq!(a_rows.len(), 1, "A's own store holds the event");
    assert!(
        b_rows_for_a_id.is_empty() && b_rows_for_b_id.is_empty(),
        "a shared wake carries no rows into B's account store"
    );
}

#[tokio::test]
async fn worker_registry_slots_are_account_scoped_in_leak_matrix() {
    let pair = AccountPair::open().await;
    let (state_a, state_b) = pair.states();
    let run_id = start_run(&pair.a.store, "A worker marker").await;
    let a_gate = state_a.workers.per_run(&run_id);
    let (_cancel_sender, mut cancel_receiver) = watch::channel(false);
    let permit = a_gate
        .acquire(
            &mut cancel_receiver,
            tokio::time::Instant::now() + Duration::from_secs(1),
        )
        .await
        .expect("A acquires its in-flight worker slot");

    let b_gate = state_b.workers.per_run(&run_id);
    let b_observed_a_gate = Arc::ptr_eq(&a_gate, &b_gate);
    state_b.workers.remove_run(&run_id);
    let a_slot_still_active = a_gate.active() == 1;
    let a_cancelled = *cancel_receiver.borrow();
    drop(permit);

    assert!(
        !b_observed_a_gate && a_slot_still_active && !a_cancelled,
        "B must not obtain A's gate or cancel A's in-flight work"
    );
}

#[tokio::test]
async fn browser_profile_reset_and_history_are_account_scoped_in_leak_matrix() {
    let pair = AccountPair::open().await;
    let (state_a, state_b) = pair.states();
    let profile_a = account_browser_profile(&state_a.store);
    let profile_b = account_browser_profile(&state_b.store);
    assert_ne!(
        profile_a, profile_b,
        "each account derives its own profile path"
    );
    assert!(Arc::ptr_eq(&state_a.browser, &state_b.browser));

    let lease_a = state_a
        .browser
        .acquire()
        .expect("A acquires the shared gate");
    assert!(state_b.browser.acquire().is_none());
    let reset_while_a_uses_profile = reset_browser_profile(state_b.clone()).await;
    assert_eq!(reset_while_a_uses_profile.status(), StatusCode::CONFLICT);
    drop(lease_a);

    std::fs::create_dir_all(&profile_a).unwrap();
    std::fs::create_dir_all(&profile_b).unwrap();
    std::fs::write(profile_a.join("history-marker"), "A-only history").unwrap();
    std::fs::write(profile_b.join("history-marker"), "B-only history").unwrap();
    let reset_b = reset_browser_profile(state_b).await;
    assert_eq!(reset_b.status(), StatusCode::OK);
    assert_eq!(
        std::fs::read_to_string(profile_a.join("history-marker")).unwrap(),
        "A-only history"
    );
    assert!(!profile_b.exists(), "B reset only removes B's profile");
}

#[tokio::test]
async fn preview_grants_are_account_scoped_in_leak_matrix() {
    let pair = AccountPair::open().await;
    let (state_a, state_b) = pair.states();
    let run_id = start_run(&pair.a.store, "A preview marker").await;
    let workspace = pair.a.paths.coding_dir().join("preview-workspace");
    std::fs::create_dir_all(&workspace).unwrap();
    std::fs::write(workspace.join("index.html"), "A-only preview content").unwrap();
    let grant = state_a
        .previews
        .create_grant(
            &format!("artifact-{run_id}"),
            &format!("workspace-{run_id}"),
            None,
            None,
            "index.html",
            &workspace,
        )
        .expect("mint A's preview grant");

    let visible_to_b = matches!(
        state_b.previews.serve(&grant.token, None),
        crate::coding::PreviewLookup::Found { bytes, .. }
            if bytes == b"A-only preview content"
    );
    state_b
        .previews
        .revoke_artifact(&format!("artifact-{run_id}"));
    let revoked_by_b = matches!(
        state_a.previews.serve(&grant.token, None),
        crate::coding::PreviewLookup::NotFound
    );
    assert!(
        !visible_to_b && !revoked_by_b,
        "B must neither fetch nor revoke A's preview grant"
    );
}

#[tokio::test]
async fn plugin_calls_cannot_reach_account_content_in_leak_matrix() {
    let pair = AccountPair::open().await;
    let (mut state_a, mut state_b) = pair.states();
    let a_run_id = start_run(&pair.a.store, "A-only plugin-boundary marker").await;
    append_run_event(
        &state_a,
        GenerationEvent {
            version: eggui_core::GENERATION_EVENT_VERSION,
            run_id: a_run_id.clone(),
            sequence: 1,
            event: GenerationEventKind::TextDelta {
                text: "A-only plugin-boundary marker".into(),
            },
        },
    )
    .await
    .unwrap();
    let a_events = state_a
        .store
        .events_after(a_run_id.clone(), 0, 100)
        .await
        .unwrap();
    assert!(
        serde_json::to_string(&a_events)
            .unwrap()
            .contains("A-only plugin-boundary marker")
    );
    assert!(
        state_b
            .store
            .events_after(a_run_id, 0, 100)
            .await
            .unwrap()
            .is_empty()
    );

    let fixture = crate::plugins::fixture::start(crate::plugins::fixture::FixtureMode::Full).await;
    let host = crate::plugins::PluginHost::load(
        pair._directory.path().join("host-plugins.toml"),
        "http://127.0.0.1:4173".into(),
        None,
    )
    .unwrap();
    host.add(
        "fixture".into(),
        "Fixture plugin".into(),
        fixture.url.clone(),
        true,
    )
    .await
    .unwrap();
    state_a.plugins = host.clone();
    state_b.plugins = host;

    // The real call API accepts only the selected plugin/tool and JSON
    // arguments; it has no Store or AccountRuntime parameter. A successful
    // external call must not implicitly read account A's durable event rows.
    let result = state_b
        .plugins
        .call_tool(
            "fixture",
            "get_weather",
            serde_json::json!({"location": "Berlin"}),
            crate::plugins::ToolSource::Model,
        )
        .await
        .expect("fixture plugin call succeeds");
    assert!(!result.is_error);
    assert!(
        !result
            .content_text
            .contains("A-only plugin-boundary marker")
    );
    assert_eq!(fixture.calls.load(Ordering::SeqCst), 1);
}
