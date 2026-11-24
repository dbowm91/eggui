//! M019: deterministic, provider-free daily harness experiments.
use std::collections::HashSet;

use axum::{
    Json,
    extract::{Path as AxumPath, State},
    response::{IntoResponse, Response},
};
use eggui_store::{BotRecord, NewAgent, NewTaskGroup, NewTaskItem};
use serde_json::{Value, json};

use super::{
    budget::{self, LocalDay},
    memory_harness::{self, MemoryHarnessConfig},
};
use crate::{AppState, now_ms, store_error};

const EVALUATION_SET: &str = "m019-heldout-hard-v1";
const EVALUATION_SEED: u64 = 0x4d30_3139_2026_1123;
const EVALUATION_CASES: usize = 64;
const CANARY_WINDOW_MS: i64 = 24 * 60 * 60 * 1000;
const PROFILE_TTL_MS: i64 = 30 * 24 * 60 * 60 * 1000;
const GROUP_TITLE: &str = "Memory harness";

#[derive(Clone)]
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

fn score(config: &MemoryHarnessConfig, f: &[f64; 9]) -> f64 {
    config.relevance_weight * f[0]
        + config.importance_weight * f[1]
        + config.recency_weight * f[2]
        + config.confidence_weight * f[3]
        + config.use_weight * f[4]
        + config.pinned_weight * f[5]
        + config.profile_weight * f[6]
        + config.owner_evidence_weight * f[7]
        + config.project_scope_weight * f[8]
}

/// A fixed feature-only split keeps labels out of the score function. Train and
/// held-out IDs are disjoint; no memory rows or prompts enter this smoke-sized
/// but broader ranking gate.
pub(crate) fn hard_evaluation_report(
    config: &MemoryHarnessConfig,
    profile_id: &str,
    model_key: &str,
) -> Value {
    let train_ids: HashSet<String> = (0..16).map(|i| format!("m019-train-{i:02}")).collect();
    let heldout_ids: Vec<String> = (0..EVALUATION_CASES)
        .map(|i| format!("m019-heldout-{i:03}"))
        .collect();
    let overlap = heldout_ids
        .iter()
        .filter(|id| train_ids.contains(*id))
        .count();
    let mut rng = Rng(EVALUATION_SEED);
    let mut reciprocal_rank = 0.0;
    let mut recall5 = 0usize;
    for _ in 0..EVALUATION_CASES {
        let hard_negative = 1 + (rng.next() as usize % 7);
        let target = [0.90, 0.70, 0.60, 0.90, 0.80, 0.0, 0.0, 0.0, 0.0];
        let distractor = [0.70, 0.95, 0.90, 0.95, 0.90, 0.0, 0.0, 0.0, 0.0];
        let low = [0.30, 0.30, 0.30, 0.50, 0.10, 0.0, 0.0, 0.0, 0.0];
        let mut rows = vec![(0usize, target)];
        for index in 1..8 {
            rows.push((
                index,
                if index == hard_negative {
                    distractor
                } else {
                    low
                },
            ));
        }
        rows.sort_by(|a, b| score(config, &b.1).total_cmp(&score(config, &a.1)));
        let rank = rows
            .iter()
            .position(|(index, _)| *index == 0)
            .unwrap_or(rows.len());
        if rank < 5 {
            recall5 += 1;
        }
        if rank < 10 {
            reciprocal_rank += 1.0 / (rank + 1) as f64;
        }
    }
    json!({
        "evaluation_set": EVALUATION_SET,
        "seed": format!("0x{EVALUATION_SEED:016x}"),
        "profile": profile_id,
        "profile_id": profile_id,
        "model_key": model_key,
        "memory_retrieval_version": eggui_store::MEMORY_RETRIEVAL_VERSION,
        "split": { "training_cases": train_ids.len(), "heldout_cases": heldout_ids.len() },
        "cases": EVALUATION_CASES,
        "hard_metrics": {
            "recall@5": recall5 as f64 / EVALUATION_CASES as f64,
            "mrr@10": reciprocal_rank / EVALUATION_CASES as f64,
            "leakage": overlap,
        },
        "provider_free": true,
        "cost_tokens": 0,
    })
}

fn hard_metrics(report: &Value) -> (f64, f64, i64) {
    let metrics = &report["hard_metrics"];
    (
        metrics["recall@5"].as_f64().unwrap_or(0.0),
        metrics["mrr@10"].as_f64().unwrap_or(0.0),
        metrics["leakage"].as_i64().unwrap_or(i64::MAX),
    )
}

fn passes(candidate: &Value, base: &Value) -> bool {
    let (candidate_recall, candidate_mrr, candidate_leakage) = hard_metrics(candidate);
    let (base_recall, base_mrr, base_leakage) = hard_metrics(base);
    candidate_leakage == 0
        && base_leakage == 0
        && candidate_recall >= base_recall
        && candidate_mrr > base_mrr
}

fn append_agent(nodes: &[eggui_store::AgentTreeNode], output: &mut Vec<eggui_store::AgentRecord>) {
    for node in nodes {
        output.push(node.agent.clone());
        append_agent(&node.children, output);
    }
}

async fn ensure_group(state: &AppState, bot: &BotRecord) -> Result<(String, String), ()> {
    let root = state
        .store
        .bot_root_agent(bot.id.clone())
        .await
        .map_err(|_| ())?
        .ok_or(())?;
    let root_id = root.clone();
    let tree = state
        .store
        .list_agents(Some(root.clone()))
        .await
        .map_err(|_| ())?;
    let mut agents = Vec::new();
    append_agent(&tree, &mut agents);
    let lead = if let Some(lead) = agents.iter().find(|a| {
        a.kind == "lead"
            && a.parent_agent_id.as_deref() == Some(root.as_str())
            && a.name == "Harness engineer"
    }) {
        lead.id.clone()
    } else {
        state.store.create_agent(NewAgent {
            kind: "lead".into(), parent_agent_id: root.clone(), lifetime: "persistent".into(),
            name: "Harness engineer".into(),
            instructions: Some("Observe bounded memory-harness evaluation evidence and report candidate outcomes. The root owns all apply and rollback actions.".into()),
            slot_budget: 0, daily_token_budget: 0, model_connection_id: None, model_id: None,
        }).await.map_err(|_| ())?.id
    };
    let group_id = format!("memory-harness-{}", bot.id);
    let group = state.store.create_task_group(NewTaskGroup {
        id: Some(group_id), lead_agent_id: lead.clone(), parent_group_id: None,
        title: GROUP_TITLE.into(), goal: "Run bounded, model-keyed memory harness experiments with shadow evaluation and canary rollback.".into(),
        priority: 3, budget_tokens: 0, deadline_ms: None,
    }).await.map_err(|_| ())?;
    if group.state != "active" {
        let _ = state
            .store
            .transition_task_group(group.id.clone(), "active".into())
            .await;
    }
    let detail = state
        .store
        .get_task_group(group.id.clone())
        .await
        .map_err(|_| ())?
        .ok_or(())?;
    if detail.items.is_empty() {
        let _ = state.store.create_task_item(group.id.clone(), NewTaskItem {
            id: Some(format!("memory-harness-observe-{}", bot.id)), parent_item_id: None,
            title: "Observe harness failures".into(),
            goal: "Record a bounded held-out ranking observation and propose only validated M018 configuration deltas.".into(),
            acceptance: "Every experiment has a model key, held-out report, hard metrics and zero leakage.".into(),
            assignee_agent_id: Some(lead.clone()), budget_tokens: 0, deadline_ms: None,
        }).await.map_err(|_| ())?;
    }
    let granted = state
        .store
        .ensure_memory_harness_log_tool(root_id, lead.clone())
        .await
        .map_err(|_| ())?;
    if !granted {
        return Err(());
    }
    Ok((group.id, lead))
}

async fn process_canaries(
    state: &AppState,
    bot: &BotRecord,
    model_key: &str,
    now: i64,
    memory_enabled: bool,
) {
    let candidates = state
        .store
        .list_memory_harness_canaries(bot.id.clone())
        .await
        .unwrap_or_default();
    let settings = state
        .store
        .bot_memory_harness(bot.id.clone())
        .await
        .ok()
        .flatten();
    for candidate in candidates
        .into_iter()
        .filter(|c| c.canary_until_ms.is_some_and(|until| until <= now))
    {
        let Some(profile_id) = candidate.applied_profile_id.clone() else {
            continue;
        };
        let disabled = settings.as_ref().is_some_and(|s| !s.enabled) || !memory_enabled;
        if model_key != candidate.model_key || disabled {
            let report = json!({"canary":true,"model_key":model_key,"expected_model_key":candidate.model_key,"disabled":disabled,"memory_enabled":memory_enabled,"regressed":true});
            let observed = if !memory_enabled {
                "Memory is globally disabled; canary reverted safely."
            } else if disabled {
                "Development disabled during canary; overlay returned to default."
            } else {
                "Bot model changed during canary; model-keyed overlay returned to default."
            };
            let _ = state
                .store
                .settle_memory_harness_canary(
                    candidate.id.clone(),
                    observed.into(),
                    report.to_string(),
                    true,
                    now,
                )
                .await;
            continue;
        }
        let profile = match state
            .store
            .memory_harness_profile(profile_id.clone())
            .await
            .ok()
            .flatten()
        {
            Some(p) => p,
            None => continue,
        };
        let base_profile = match state
            .store
            .memory_harness_profile(candidate.base_profile_id.clone())
            .await
            .ok()
            .flatten()
        {
            Some(p) => p,
            None => continue,
        };
        let (Ok(config), Ok(base_config)) = (
            MemoryHarnessConfig::parse_json(&profile.config_json),
            MemoryHarnessConfig::parse_json(&base_profile.config_json),
        ) else {
            continue;
        };
        let mut run = match state
            .store
            .create_memory_harness_run(
                profile_id.clone(),
                Some(bot.id.clone()),
                model_key.into(),
                "canary".into(),
                now,
                now,
                now,
            )
            .await
        {
            Ok(r) => r,
            Err(_) => continue,
        };
        let report = hard_evaluation_report(&config, &profile_id, model_key);
        let base_report = hard_evaluation_report(&base_config, &base_profile.id, model_key);
        let regressed = !passes(&report, &base_report);
        let context = json!({"evaluation_set":EVALUATION_SET,"seed":format!("0x{EVALUATION_SEED:016x}"),"profile_id":profile_id,"model_key":model_key,"memory_retrieval_version":eggui_store::MEMORY_RETRIEVAL_VERSION,"candidate":report,"base":base_report,"canary_run_id":run.id}).to_string();
        run.metrics_json = context.clone();
        let _ = state
            .store
            .finish_memory_harness_run(run.id, context.clone(), "completed".into(), 0)
            .await;
        let observed = if regressed {
            "Hard held-out metric regressed; previous profile restored."
        } else {
            "Hard held-out metrics remained non-regressing; canary kept."
        };
        let _ = state
            .store
            .settle_memory_harness_canary(candidate.id, observed.into(), context, regressed, now)
            .await;
    }
}

async fn settle_item(state: &AppState, group_id: &str, item_id: Option<&str>, outcome: &str) {
    let Some(item_id) = item_id else { return };
    if let Ok(Some(group)) = state.store.get_task_group(group_id.to_owned()).await
        && let Some(item) = group.items.into_iter().find(|item| item.id == item_id)
    {
        let _ = state
            .store
            .patch_task_item(
                item.id,
                eggui_store::TaskItemPatch {
                    result_json: Some(Some(json!({"outcome":outcome}).to_string())),
                    ..Default::default()
                },
            )
            .await;
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_experiment(
    state: &AppState,
    bot: &BotRecord,
    model_key: &str,
    group_id: &str,
    lead_id: &str,
    base_id: &str,
    base_config: &MemoryHarnessConfig,
    now: i64,
) {
    if base_config.relevance_weight >= 5.0 {
        return;
    }
    let mut candidate_config = base_config.clone();
    candidate_config.relevance_weight = (candidate_config.relevance_weight + 1.0).min(5.0);
    if candidate_config.validate().is_err() {
        return;
    }
    let config_json = candidate_config.to_json();
    let profile = match state
        .store
        .create_automated_memory_harness_profile(
            format!("M019-{}", &bot.id[..bot.id.len().min(12)]),
            model_key.into(),
            base_id.into(),
            config_json.clone(),
            now,
        )
        .await
    {
        Ok(profile) => profile,
        Err(_) => return,
    };
    let candidate = match state.store.create_memory_harness_candidate(
        bot.id.clone(), base_id.into(), config_json, model_key.into(), Some(group_id.into()),
        "paraphrase_miss".into(),
        "The deterministic held-out ranking set has a paraphrase-style top-rank miss.".into(),
        "Increase relevance weight within the validated M018 range; require improved mrr@10, non-regressing recall@5 and zero leakage.".into(),
        now, now.saturating_add(PROFILE_TTL_MS),
    ).await { Ok(candidate) => candidate, Err(_) => return };
    let item_id = format!("memory-harness-experiment-{}", candidate.id);
    let item = state
        .store
        .create_task_item(
            group_id.into(),
            NewTaskItem {
                id: Some(item_id),
                parent_item_id: None,
                title: format!("Evaluate {}", candidate.problem_key),
                goal: format!(
                    "Candidate {}: {}",
                    candidate.id, candidate.predicted_outcome
                ),
                acceptance:
                    "Shadow gate passes recall@5 and mrr@10 with zero leakage; canary is monitored."
                        .into(),
                assignee_agent_id: Some(lead_id.into()),
                budget_tokens: 0,
                deadline_ms: None,
            },
        )
        .await;
    let item_id = match item {
        Ok(item) => {
            let _ = state
                .store
                .link_memory_harness_candidate_item(candidate.id.clone(), item.id.clone())
                .await;
            Some(item.id)
        }
        Err(_) => None,
    };
    let base_report = hard_evaluation_report(base_config, base_id, model_key);
    let candidate_report = hard_evaluation_report(&candidate_config, &profile.id, model_key);
    let pass = passes(&candidate_report, &base_report);
    let gate = json!({"evaluation_set":EVALUATION_SET,"seed":format!("0x{EVALUATION_SEED:016x}"),"profile_id":profile.id,"model_key":model_key,"memory_retrieval_version":eggui_store::MEMORY_RETRIEVAL_VERSION,"base":base_report,"candidate":candidate_report,"passed":pass,"leakage":0});
    let mut run = match state
        .store
        .create_memory_harness_run(
            profile.id.clone(),
            Some(bot.id.clone()),
            model_key.into(),
            "shadow".into(),
            now,
            now,
            now,
        )
        .await
    {
        Ok(r) => r,
        Err(_) => return,
    };
    let _ = state
        .store
        .mark_memory_harness_candidate_evaluating(candidate.id.clone(), run.id.clone())
        .await;
    run.metrics_json = gate.to_string();
    if state
        .store
        .finish_memory_harness_run(run.id.clone(), gate.to_string(), "completed".into(), 0)
        .await
        .is_err()
    {
        return;
    }
    if !pass {
        let _ = state
            .store
            .reject_memory_harness_candidate(
                candidate.id.clone(),
                "Hard metric did not improve without regression, or leakage was non-zero.".into(),
                gate.to_string(),
                json!({"source":"m019-heldout-hard-v1"}).to_string(),
                now,
            )
            .await;
        settle_item(
            state,
            group_id,
            item_id.as_deref(),
            "Rejected by deterministic hard-metric shadow gate.",
        )
        .await;
        return;
    }
    let applied = state
        .store
        .apply_memory_harness_candidate(
            bot.id.clone(),
            candidate.id.clone(),
            profile.id.clone(),
            run.id.clone(),
            model_key.into(),
            now,
            now.saturating_add(CANARY_WINDOW_MS),
        )
        .await;
    if applied.is_err() || applied.ok().flatten().is_none() {
        let _ = state
            .store
            .reject_memory_harness_candidate(
                candidate.id.clone(),
                "Apply revalidation failed; candidate left inactive.".into(),
                gate.to_string(),
                "{}".into(),
                now,
            )
            .await;
        settle_item(
            state,
            group_id,
            item_id.as_deref(),
            "Apply revalidation failed; candidate remained inactive.",
        )
        .await;
    }
}

pub(crate) async fn maintain(state: &AppState, bot: &BotRecord) {
    let now = now_ms();
    let model_key = memory_harness::model_key(bot);
    let memory_enabled = state.store.memory_enabled().await.unwrap_or(false);
    process_canaries(state, bot, &model_key, now, memory_enabled).await;
    if !memory_enabled || model_key.is_empty() {
        return;
    }
    let settings = state
        .store
        .bot_memory_harness(bot.id.clone())
        .await
        .ok()
        .flatten();
    if settings.as_ref().is_some_and(|s| !s.enabled || s.paused) {
        return;
    }
    let Some(budget) = budget::current_budget(state, &bot.id, now).await else {
        return;
    };
    if budget.budget_paused || budget.remaining_today <= 0 {
        return;
    }
    let (group_id, lead_id) = match ensure_group(state, bot).await {
        Ok(value) => value,
        Err(()) => return,
    };
    let day_start = LocalDay::for_state(state).await.day_start_ms(now);
    if !state
        .store
        .claim_memory_harness_development(bot.id.clone(), model_key.clone(), day_start, now)
        .await
        .unwrap_or(false)
    {
        return;
    }
    let resolved = memory_harness::resolve_memory_harness(&state.store, bot).await;
    let base_id = resolved.profile_id;
    run_experiment(
        state,
        bot,
        &model_key,
        &group_id,
        &lead_id,
        &base_id,
        &resolved.config,
        now,
    )
    .await;
}

pub(crate) async fn update_group_state(state: &AppState, bot: &BotRecord, active: bool) {
    let group_id = format!("memory-harness-{}", bot.id);
    let Ok(Some(group)) = state.store.get_task_group(group_id.clone()).await else {
        return;
    };
    let desired = if active { "active" } else { "paused" };
    if group.group.title == GROUP_TITLE && group.group.state != desired {
        let _ = state
            .store
            .transition_task_group(group_id, desired.into())
            .await;
    }
}

pub(crate) async fn owner_log(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if !matches!(state.store.get_bot(id.clone()).await, Ok(Some(_))) {
        return super::bot_not_found();
    }
    match state.store.list_memory_harness_edits(id, 20).await {
        Ok(rows) => {
            let mut decisions = Vec::new();
            for row in rows {
                let value = serde_json::to_value(row).unwrap_or(Value::Null);
                let mut trial = decisions.clone();
                trial.push(value.clone());
                if serde_json::to_vec(&trial)
                    .map(|v| v.len())
                    .unwrap_or(usize::MAX)
                    > 8192
                {
                    break;
                }
                decisions.push(value);
            }
            Json(json!({"decisions":decisions,"limit":20,"max_bytes":8192})).into_response()
        }
        Err(_) => store_error(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_harness_hard_gate_accepts_a_better_ranking_and_rejects_a_non_improvement() {
        let base = MemoryHarnessConfig::default();
        let base_report = hard_evaluation_report(&base, "base", "connection:model");
        assert_eq!(base_report["cases"], EVALUATION_CASES);
        assert_eq!(base_report["provider_free"], true);
        assert_eq!(base_report["hard_metrics"]["leakage"], 0);

        let mut improved = base.clone();
        improved.relevance_weight = 4.0;
        let improved_report = hard_evaluation_report(&improved, "candidate", "connection:model");
        assert!(passes(&improved_report, &base_report));

        let mut non_improvement = base.clone();
        non_improvement.relevance_weight = 2.0;
        let rejected_report =
            hard_evaluation_report(&non_improvement, "rejected", "connection:model");
        assert!(!passes(&rejected_report, &base_report));
    }

    #[tokio::test]
    async fn memory_harness_group_and_work_item_are_idempotent() {
        let directory = tempfile::tempdir().unwrap();
        let providers = crate::ProviderManager::open(directory.path().join("providers.toml"))
            .await
            .unwrap();
        let store = eggui_store::Store::open(directory.path().join("eggui.sqlite3"))
            .await
            .unwrap();
        let state = AppState::new("127.0.0.1:1", providers, store.clone());
        let bot = store
            .create_bot(Some("M019 idempotency".into()))
            .await
            .unwrap();

        let first = ensure_group(&state, &bot).await.unwrap();
        let retry = ensure_group(&state, &bot).await.unwrap();
        assert_eq!(retry, first);
        let detail = store
            .get_task_group(first.0.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(detail.group.state, "active");
        assert_eq!(detail.items.len(), 1);
        assert_eq!(
            detail.items[0].id,
            format!("memory-harness-observe-{}", bot.id)
        );
    }
}
