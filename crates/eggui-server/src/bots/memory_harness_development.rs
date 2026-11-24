//! M019: deterministic, provider-free daily harness experiments.
use std::collections::HashSet;

use axum::{
    Json,
    extract::{Path as AxumPath, State},
    response::{IntoResponse, Response},
};
use eggui_store::{BotMemoryCanarySample, BotRecord, NewAgent, NewTaskGroup, NewTaskItem};
use serde::Serialize;

use eggui_core::client_api_dtos as client_dto;
use serde_json::{Value, json};

use super::{
    budget::{self, LocalDay},
    memory_harness::{self, MemoryHarnessConfig},
};
use crate::{AppState, now_ms, store_error};

const EVALUATION_SET: &str = "m019-heldout-hard-v1";
const EVALUATION_SEED: u64 = 0x4d30_3139_2026_1123;
const CANARY_EVALUATION_SET: &str = "m019-canary-hard-v1";
const CANARY_EVALUATION_SEED: u64 = 0x4d30_3139_2026_1124;
const EVALUATION_CASES: usize = 64;
const CANARY_WINDOW_MS: i64 = 24 * 60 * 60 * 1000;
const CANARY_SAMPLE_LIMIT: usize = 200;
const CANARY_EVIDENCE_SAMPLE_LIMIT: usize = 20;
const MIN_CANARY_SNAPSHOTS: usize = 20;
const SETTLEMENT_RETRY_LIMIT: u32 = 3;
const SETTLEMENT_ESCALATION_MS: i64 = 48 * 60 * 60 * 1000;
// Fixed, bot-independent bounds tolerate ordinary window noise: 10-point rate shifts
// are used for broad presence/omission signals, 5 points for narrower owner/truncation
// checks, and a 25% byte drop avoids reacting to normal rendered-length variation.
const SNAPSHOT_PRESENT_RATE_DROP_THRESHOLD: f64 = 0.10;
const MEMORY_OMITTED_RATE_RISE_THRESHOLD: f64 = 0.10;
const ZERO_ITEM_RATE_RISE_THRESHOLD: f64 = 0.10;
const OWNER_CONTEXT_FAILURE_RATE_RISE_THRESHOLD: f64 = 0.05;
const TRUNCATED_RATE_RISE_THRESHOLD: f64 = 0.05;
const MEAN_RENDERED_BYTES_DROP_THRESHOLD: f64 = 0.25;
const PROFILE_TTL_MS: i64 = 30 * 24 * 60 * 60 * 1000;
const GROUP_TITLE: &str = "Memory harness";
const OWNER_LOG_LIMIT: usize = 20;
const OWNER_LOG_MAX_BYTES: usize = 8192;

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

#[derive(Clone, Copy)]
enum HardNegativeDistribution {
    Shadow,
    Canary,
}

/// A fixed feature-only split keeps labels out of the score function. Train and
/// held-out IDs are disjoint; no memory rows or prompts enter this ranking gate.
fn hard_evaluation_report(
    config: &MemoryHarnessConfig,
    profile_id: &str,
    model_key: &str,
    evaluation_set: &str,
    seed: u64,
    distribution: HardNegativeDistribution,
) -> Value {
    let train_ids: HashSet<String> = (0..16).map(|i| format!("m019-train-{i:02}")).collect();
    let heldout_ids: Vec<String> = (0..EVALUATION_CASES)
        .map(|i| format!("{evaluation_set}-{i:03}"))
        .collect();
    let overlap = heldout_ids
        .iter()
        .filter(|id| train_ids.contains(*id))
        .count();
    let mut rng = Rng(seed);
    let mut reciprocal_rank = 0.0;
    let mut recall5 = 0usize;
    for _ in 0..EVALUATION_CASES {
        let hard_negative = 1 + (rng.next() as usize % 7);
        let target = [0.90, 0.70, 0.60, 0.90, 0.80, 0.0, 0.0, 0.0, 0.0];
        let (distractor, second_hard_negative) = match distribution {
            HardNegativeDistribution::Shadow => {
                ([0.70, 0.95, 0.90, 0.95, 0.90, 0.0, 0.0, 0.0, 0.0], None)
            }
            // Canary negatives are relevance-heavy; two per query make a
            // relevance-only shadow improvement fail independently here.
            HardNegativeDistribution::Canary => (
                [0.95, 0.75, 0.60, 0.80, 0.46, 0.0, 0.0, 0.0, 0.0],
                Some(hard_negative % 7 + 1),
            ),
        };
        let low = [0.30, 0.30, 0.30, 0.50, 0.10, 0.0, 0.0, 0.0, 0.0];
        let mut rows = vec![(0usize, target)];
        for index in 1..8 {
            let is_hard = index == hard_negative || second_hard_negative == Some(index);
            rows.push((index, if is_hard { distractor } else { low }));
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
        "evaluation_set": evaluation_set,
        "seed": format!("0x{seed:016x}"),
        "distribution": match distribution {
            HardNegativeDistribution::Shadow => "single_lexical_distractor",
            HardNegativeDistribution::Canary => "two_relevance_heavy_distractors",
        },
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

type CanarySampleTuple = (
    i64,
    bool,
    Option<String>,
    i64,
    Option<i64>,
    Option<i64>,
    Option<String>,
    Option<bool>,
);

#[derive(Serialize)]
struct CanaryHealthWindow {
    start_ms: i64,
    end_ms: i64,
    completed_runs: usize,
    snapshot_count: usize,
    snapshot_present_rate: Option<f64>,
    memory_omitted_rate: Option<f64>,
    zero_item_rate: Option<f64>,
    owner_context_failure_rate: Option<f64>,
    truncated_rate: Option<f64>,
    mean_rendered_bytes: Option<f64>,
    sample: Vec<CanarySampleTuple>,
}

struct CanaryHealthDecision {
    regressed: bool,
    unmeasured_reason: Option<&'static str>,
    regression_signals: Vec<&'static str>,
}

fn canary_health_window(
    start_ms: i64,
    end_ms: i64,
    rows: &[BotMemoryCanarySample],
) -> CanaryHealthWindow {
    let snapshots: Vec<_> = rows.iter().filter(|row| row.snapshot_present).collect();
    let ok: Vec<_> = snapshots
        .iter()
        .copied()
        .filter(|row| row.snapshot_status.as_deref() == Some("ok"))
        .collect();
    let owner_enabled: Vec<_> = snapshots
        .iter()
        .copied()
        .filter(|row| {
            row.owner_context_status
                .as_deref()
                .is_some_and(|status| status != "disabled")
        })
        .collect();
    let rendered: Vec<_> = snapshots
        .iter()
        .filter_map(|row| row.rendered_bytes)
        .collect();
    let known_truncation =
        !snapshots.is_empty() && snapshots.iter().all(|row| row.truncated.is_some());
    let rate = |n: usize, d: usize| (d > 0).then_some(n as f64 / d as f64);
    CanaryHealthWindow {
        start_ms,
        end_ms,
        completed_runs: rows.len(),
        snapshot_count: snapshots.len(),
        snapshot_present_rate: rate(snapshots.len(), rows.len()),
        memory_omitted_rate: rate(
            snapshots
                .iter()
                .filter(|row| row.snapshot_status.as_deref() != Some("ok"))
                .count(),
            snapshots.len(),
        ),
        zero_item_rate: rate(
            ok.iter().filter(|row| row.item_count == 0).count(),
            ok.len(),
        ),
        owner_context_failure_rate: rate(
            owner_enabled
                .iter()
                .filter(|row| row.owner_context_status.as_deref() == Some("unavailable"))
                .count(),
            owner_enabled.len(),
        ),
        truncated_rate: if known_truncation {
            rate(
                snapshots
                    .iter()
                    .filter(|row| row.truncated == Some(true))
                    .count(),
                snapshots.len(),
            )
        } else {
            None
        },
        mean_rendered_bytes: (!rendered.is_empty()).then(|| {
            rendered.iter().map(|bytes| *bytes as f64).sum::<f64>() / rendered.len() as f64
        }),
        sample: rows
            .iter()
            .take(CANARY_EVIDENCE_SAMPLE_LIMIT)
            .map(|row| {
                (
                    row.created_at_ms,
                    row.snapshot_present,
                    row.snapshot_status.clone(),
                    row.item_count,
                    row.rendered_bytes,
                    row.own_memory_bytes,
                    row.owner_context_status.clone(),
                    row.truncated,
                )
            })
            .collect(),
    }
}

fn rate_dropped(base: Option<f64>, value: Option<f64>, threshold: f64) -> bool {
    matches!((base, value), (Some(base), Some(value)) if base - value > threshold)
}

fn rate_rose(base: Option<f64>, value: Option<f64>, threshold: f64) -> bool {
    matches!((base, value), (Some(base), Some(value)) if value - base > threshold)
}

fn compare_canary_health(
    base: &CanaryHealthWindow,
    observed: &CanaryHealthWindow,
) -> CanaryHealthDecision {
    if base.snapshot_count < MIN_CANARY_SNAPSHOTS || observed.snapshot_count < MIN_CANARY_SNAPSHOTS
    {
        return CanaryHealthDecision {
            regressed: false,
            unmeasured_reason: Some("fewer_than_20_snapshots"),
            regression_signals: Vec::new(),
        };
    }
    if base.truncated_rate.is_none() || observed.truncated_rate.is_none() {
        return CanaryHealthDecision {
            regressed: false,
            unmeasured_reason: Some("truncation_metadata_unavailable"),
            regression_signals: Vec::new(),
        };
    }
    let mut signals = Vec::new();
    if rate_dropped(
        base.snapshot_present_rate,
        observed.snapshot_present_rate,
        SNAPSHOT_PRESENT_RATE_DROP_THRESHOLD,
    ) {
        signals.push("snapshot_present_rate");
    }
    if rate_rose(
        base.memory_omitted_rate,
        observed.memory_omitted_rate,
        MEMORY_OMITTED_RATE_RISE_THRESHOLD,
    ) {
        signals.push("memory_omitted_rate");
    }
    if rate_rose(
        base.zero_item_rate,
        observed.zero_item_rate,
        ZERO_ITEM_RATE_RISE_THRESHOLD,
    ) {
        signals.push("zero_item_rate");
    }
    if rate_rose(
        base.owner_context_failure_rate,
        observed.owner_context_failure_rate,
        OWNER_CONTEXT_FAILURE_RATE_RISE_THRESHOLD,
    ) {
        signals.push("owner_context_failure_rate");
    }
    if rate_rose(
        base.truncated_rate,
        observed.truncated_rate,
        TRUNCATED_RATE_RISE_THRESHOLD,
    ) {
        signals.push("truncated_rate");
    }
    if matches!((base.mean_rendered_bytes, observed.mean_rendered_bytes), (Some(base), Some(value)) if base > 0.0 && value < base * (1.0 - MEAN_RENDERED_BYTES_DROP_THRESHOLD))
    {
        signals.push("mean_rendered_bytes");
    }
    CanaryHealthDecision {
        regressed: !signals.is_empty(),
        unmeasured_reason: None,
        regression_signals: signals,
    }
}

async fn settle_canary_or_mark_pending(
    state: &AppState,
    id: String,
    observed: String,
    context: String,
    regressed: bool,
    now: i64,
) -> bool {
    match state
        .store
        .settle_memory_harness_canary(
            id.clone(),
            observed.clone(),
            context.clone(),
            regressed,
            now,
        )
        .await
    {
        Ok(_) => true,
        Err(_) => {
            let _ = state
                .store
                .mark_memory_harness_canary_settlement_pending(
                    id, observed, context, regressed, now,
                )
                .await;
            false
        }
    }
}

async fn evaluate_canary_candidate(
    state: &AppState,
    bot: &BotRecord,
    model_key: &str,
    candidate: &eggui_store::MemoryHarnessCandidate,
    now: i64,
) -> bool {
    let Some(profile_id) = candidate.applied_profile_id.clone() else {
        return true;
    };
    let profile = match state.store.memory_harness_profile(profile_id.clone()).await {
        Ok(Some(profile)) => profile,
        _ => return true,
    };
    let base_profile = match state
        .store
        .memory_harness_profile(candidate.base_profile_id.clone())
        .await
    {
        Ok(Some(profile)) => profile,
        _ => return true,
    };
    let (Ok(config), Ok(base_config)) = (
        MemoryHarnessConfig::parse_json(&profile.config_json),
        MemoryHarnessConfig::parse_json(&base_profile.config_json),
    ) else {
        return true;
    };
    let run = match state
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
        Ok(run) => run,
        Err(_) => return true,
    };
    let report = hard_evaluation_report(
        &config,
        &profile_id,
        model_key,
        CANARY_EVALUATION_SET,
        CANARY_EVALUATION_SEED,
        HardNegativeDistribution::Canary,
    );
    let base_report = hard_evaluation_report(
        &base_config,
        &base_profile.id,
        model_key,
        CANARY_EVALUATION_SET,
        CANARY_EVALUATION_SEED,
        HardNegativeDistribution::Canary,
    );
    let fixture_regressed = !passes(&report, &base_report);
    let deadline = candidate.canary_until_ms.unwrap_or(now);
    let applied_at = profile.applied_at_ms.unwrap_or(candidate.created_at_ms);
    let duration = deadline
        .saturating_sub(applied_at)
        .clamp(CANARY_WINDOW_MS, 2 * CANARY_WINDOW_MS);
    let baseline_start = applied_at.saturating_sub(duration);
    let baseline_end = applied_at.saturating_sub(1);
    let observed_start = applied_at;
    let observed_end = deadline.saturating_sub(1);
    let baseline_result = state
        .store
        .bot_memory_canary_samples(
            bot.id.clone(),
            baseline_start,
            baseline_end,
            CANARY_SAMPLE_LIMIT,
        )
        .await;
    let observed_result = state
        .store
        .bot_memory_canary_samples(
            bot.id.clone(),
            observed_start,
            observed_end,
            CANARY_SAMPLE_LIMIT,
        )
        .await;
    let sample_failed = baseline_result.is_err() || observed_result.is_err();
    let baseline_rows = baseline_result.unwrap_or_default();
    let observed_rows = observed_result.unwrap_or_default();
    let baseline = canary_health_window(baseline_start, baseline_end, &baseline_rows);
    let observed_window = canary_health_window(observed_start, observed_end, &observed_rows);
    let health = compare_canary_health(&baseline, &observed_window);
    let unmeasured_reason = if sample_failed {
        Some("production_sample_unavailable")
    } else {
        health.unmeasured_reason
    };
    let regressed = fixture_regressed || (!sample_failed && health.regressed);
    let decision = if regressed {
        "regressed"
    } else if unmeasured_reason.is_some() {
        "unmeasured"
    } else {
        "passed"
    };
    let decision_reason = if fixture_regressed {
        "independent_canary_fixture_regressed".to_owned()
    } else if health.regressed {
        health.regression_signals.join(",")
    } else if let Some(reason) = unmeasured_reason {
        reason.to_owned()
    } else {
        "no_health_or_fixture_regression".to_owned()
    };
    let sample_size = observed_window.snapshot_count;
    let context = json!({
        "canary": true,
        "shadow_evaluation_set": EVALUATION_SET,
        "canary_evaluation_set": CANARY_EVALUATION_SET,
        "seed": format!("0x{CANARY_EVALUATION_SEED:016x}"),
        "case_count": EVALUATION_CASES,
        "fixture": {"candidate": report, "base": base_report},
        "baseline_window": baseline,
        "observed_window": observed_window,
        "sample_size": sample_size,
        "decision": decision,
        "decision_reason": decision_reason,
        "unmeasured_reason": unmeasured_reason,
        "regression_signals": health.regression_signals,
        "canary_run_id": run.id,
        "memory_retrieval_version": eggui_store::MEMORY_RETRIEVAL_VERSION,
    })
    .to_string();
    let _ = state
        .store
        .finish_memory_harness_run(run.id.clone(), context.clone(), "completed".into(), 0)
        .await;
    if !fixture_regressed
        && unmeasured_reason.is_some()
        && state
            .store
            .extend_memory_harness_canary_once(candidate.id.clone(), context.clone(), now)
            .await
            .unwrap_or(false)
    {
        return true;
    }
    let observed = match decision {
        "regressed" => {
            "Independent fixture or production health regressed; previous profile restored."
        }
        "unmeasured" => {
            "Production health sample remained unmeasured after its one extension; profile kept."
        }
        _ => "Independent fixture and production health remained non-regressing; profile kept.",
    };
    settle_canary_or_mark_pending(
        state,
        candidate.id.clone(),
        observed.into(),
        context,
        regressed,
        now,
    )
    .await
}

async fn process_canaries(
    state: &AppState,
    bot: &BotRecord,
    model_key: &str,
    now: i64,
    memory_enabled: bool,
) {
    let candidates = match state
        .store
        .list_memory_harness_canaries(bot.id.clone())
        .await
    {
        Ok(rows) => rows,
        Err(_) => return,
    };
    let settings = state
        .store
        .bot_memory_harness(bot.id.clone())
        .await
        .ok()
        .flatten();
    for candidate in candidates {
        let pending = match state
            .store
            .memory_harness_canary_settlement_pending(candidate.id.clone())
            .await
        {
            Ok(marker) => marker,
            Err(_) => return,
        };
        if let Some((mut observed, mut context, regressed, failed_passes, _first_failed_at)) =
            pending
        {
            let deadline = candidate.canary_until_ms.unwrap_or(now);
            let force_revert = failed_passes >= SETTLEMENT_RETRY_LIMIT
                || now >= deadline.saturating_add(SETTLEMENT_ESCALATION_MS);
            let regressed = regressed || force_revert;
            if force_revert {
                observed =
                    "Canary settlement retry limit or deadline exceeded; reverted fail-closed."
                        .into();
                let mut value = serde_json::from_str::<Value>(&context)
                    .unwrap_or_else(|_| json!({"previous_decision_context": context}));
                value["decision"] = json!("regressed");
                value["decision_reason"] = json!("settlement_retry_escalation");
                value["settlement_escalated"] = json!(true);
                context = value.to_string();
            }
            if !settle_canary_or_mark_pending(
                state,
                candidate.id.clone(),
                observed,
                context,
                regressed,
                now,
            )
            .await
            {
                return;
            }
            continue;
        }
        let disabled =
            settings.as_ref().is_some_and(|settings| !settings.enabled) || !memory_enabled;
        if model_key != candidate.model_key || disabled {
            let observed = if !memory_enabled {
                "Memory is globally disabled; canary reverted safely."
            } else if disabled {
                "Development disabled during canary; overlay returned to default."
            } else {
                "Bot model changed during canary; model-keyed overlay returned to default."
            };
            let context = json!({"canary":true,"model_key":model_key,"expected_model_key":candidate.model_key,"disabled":disabled,"memory_enabled":memory_enabled,"decision":"regressed","decision_reason":"model_or_enablement_changed"}).to_string();
            if !settle_canary_or_mark_pending(
                state,
                candidate.id.clone(),
                observed.into(),
                context,
                true,
                now,
            )
            .await
            {
                return;
            }
            continue;
        }
        if candidate.canary_until_ms.is_none_or(|until| until > now) {
            continue;
        }
        if !evaluate_canary_candidate(state, bot, model_key, &candidate, now).await {
            return;
        }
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
    let base_report = hard_evaluation_report(
        base_config,
        base_id,
        model_key,
        EVALUATION_SET,
        EVALUATION_SEED,
        HardNegativeDistribution::Shadow,
    );
    let candidate_report = hard_evaluation_report(
        &candidate_config,
        &profile.id,
        model_key,
        EVALUATION_SET,
        EVALUATION_SEED,
        HardNegativeDistribution::Shadow,
    );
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

/// The owner decision log is byte-bounded. The bound protects the
/// response, not the decision: a row that does not fit is rendered in a
/// compacted form rather than dropped, so a canary outcome is never
/// invisible to the owner.
pub(crate) async fn owner_log(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if !matches!(state.store.get_bot(id.clone()).await, Ok(Some(_))) {
        return super::bot_not_found();
    }
    match state
        .store
        .list_memory_harness_edits(id, OWNER_LOG_LIMIT)
        .await
    {
        Ok(rows) => {
            let mut decisions: Vec<client_dto::MemoryHarnessEdit> = Vec::new();
            for row in rows {
                let edit = memory_harness::memory_harness_edit_dto(row);
                let mut candidate = edit.clone();
                if !owner_log_fits(&decisions, &candidate) {
                    // A stored canary decision carries the per-sample windows
                    // in both payloads, which exceeds the bound on its own.
                    // The compacted copy keeps the decision, the window
                    // summaries, the sample size and the reason.
                    candidate.evidence_json = compact_canary_evidence(&edit.evidence_json);
                    candidate.evaluation_context_json =
                        compact_canary_evidence(&edit.evaluation_context_json);
                }
                if !owner_log_fits(&decisions, &candidate) {
                    // The decision itself is what the owner needs, so the
                    // bulky payloads go before the row does.
                    candidate.evidence_json = "{}".into();
                    candidate.evaluation_context_json = "{}".into();
                }
                if !owner_log_fits(&decisions, &candidate) {
                    continue;
                }
                decisions.push(candidate);
            }
            Json(client_dto::MemoryHarnessLog {
                decisions,
                limit: OWNER_LOG_LIMIT as f64,
                max_bytes: OWNER_LOG_MAX_BYTES as f64,
            })
            .into_response()
        }
        Err(_) => store_error(),
    }
}

/// Whether the response still fits the bounded owner log.
fn owner_log_fits(
    decisions: &[client_dto::MemoryHarnessEdit],
    candidate: &client_dto::MemoryHarnessEdit,
) -> bool {
    let mut trial: Vec<client_dto::MemoryHarnessEdit> = decisions.to_vec();
    trial.push(candidate.clone());
    serde_json::to_vec(&client_dto::MemoryHarnessLog {
        decisions: trial,
        limit: OWNER_LOG_LIMIT as f64,
        max_bytes: OWNER_LOG_MAX_BYTES as f64,
    })
    .map(|value| value.len() <= OWNER_LOG_MAX_BYTES)
    .unwrap_or(false)
}

/// Drop the per-sample arrays from a stored canary payload.
///
/// The stored row keeps every sample: the run's metrics and the row's
/// evidence are the durable record. The bounded log only renders the window
/// summaries, the sample size and the reason, which is what the Harness
/// panel shows.
fn compact_canary_evidence(raw: &str) -> String {
    let Ok(mut value) = serde_json::from_str::<Value>(raw) else {
        return raw.to_owned();
    };
    if let Some(object) = value.as_object_mut() {
        for window in ["observed_window", "baseline_window"] {
            if let Some(window) = object.get_mut(window).and_then(Value::as_object_mut) {
                window.remove("sample");
            }
        }
    }
    serde_json::to_string(&value).unwrap_or_else(|_| raw.to_owned())
}

/// A test-only fixture that drives the real canary path for a bot.
///
/// Memory M022: the browser gate has to show a passed, a reverted and an
/// `unmeasured` canary row. The production window is 24 hours, so a test
/// cannot wait for it and no public route can shorten it. This fixture
/// applies a candidate over a short window, seeds the bounded production
/// health sample the outcome depends on, and then runs the real canary
/// processing with a controlled clock.
///
/// It changes no product behaviour: it is compiled only under the
/// `test-fixtures` feature, it uses the same evaluation and settlement code
/// the maintenance pass uses, and it writes no memory row and no prompt.
#[cfg(feature = "test-fixtures")]
pub(crate) async fn seed_canary_scenario(
    state: &AppState,
    bot_id: String,
    outcome: String,
) -> Result<Value, String> {
    let outcome = outcome.trim().to_ascii_lowercase();
    if !matches!(outcome.as_str(), "passed" | "regressed" | "unmeasured") {
        return Err("The scenario must be passed, regressed or unmeasured.".into());
    }
    let bot = state
        .store
        .get_bot(bot_id.clone())
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "That bot was not found.".to_owned())?;
    let model_key = memory_harness::model_key(&bot);
    if model_key.is_empty() {
        return Err("Bind a model to the bot before seeding a canary.".into());
    }
    if !state.store.memory_enabled().await.unwrap_or(false) {
        return Err("Memory is disabled for this owner.".into());
    }
    let now = now_ms();
    // The canary gate requires a strict improvement over the profile the
    // candidate was developed against. The scenario therefore starts from a
    // base profile that ranks worse on the canary set, and the candidate
    // either improves on it or regresses against it.
    let seeded_default = state
        .store
        .memory_harness_profile("default".into())
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "The default harness profile is missing.".to_owned())?;
    let mut base_config = MemoryHarnessConfig::parse_json(&seeded_default.config_json)
        .map_err(|error| format!("{error:?}"))?;
    base_config.relevance_weight = 4.0;
    let mut candidate_config = MemoryHarnessConfig::parse_json(&seeded_default.config_json)
        .map_err(|error| format!("{error:?}"))?;
    if outcome == "regressed" {
        candidate_config.relevance_weight = 5.0;
    }
    let base_profile = state
        .store
        .create_memory_harness_profile(
            format!("M022 canary base {outcome}"),
            model_key.clone(),
            Some("default".into()),
            base_config.to_json(),
            now,
        )
        .await
        .map_err(|error| error.to_string())?;
    // The settings row has to carry the bot's model key and the base profile
    // the candidate is developed against, or the apply revalidation refuses
    // the candidate.
    state
        .store
        .put_bot_memory_harness(eggui_store::BotMemoryHarness {
            bot_id: bot.id.clone(),
            enabled: true,
            paused: false,
            active_profile_id: Some(base_profile.id.clone()),
            previous_profile_id: None,
            model_key: model_key.clone(),
            updated_at_ms: now,
        })
        .await
        .map_err(|error| error.to_string())?;
    let config_json = candidate_config.to_json();
    let profile = state
        .store
        .create_memory_harness_profile(
            format!("M022 canary {outcome}"),
            model_key.clone(),
            Some(base_profile.id.clone()),
            config_json.clone(),
            now,
        )
        .await
        .map_err(|error| error.to_string())?;
    let candidate = state
        .store
        .create_memory_harness_candidate(
            bot.id.clone(),
            base_profile.id.clone(),
            config_json,
            model_key.clone(),
            None,
            format!("M022-canary-{outcome}"),
            "A browser gate canary scenario.".into(),
            "The candidate changes the retrieval weights.".into(),
            now,
            now.saturating_add(60 * 60 * 1000),
        )
        .await
        .map_err(|error| error.to_string())?;
    let run = state
        .store
        .create_memory_harness_run(
            profile.id.clone(),
            Some(bot.id.clone()),
            model_key.clone(),
            "shadow".into(),
            now,
            now,
            now,
        )
        .await
        .map_err(|error| error.to_string())?;
    state
        .store
        .finish_memory_harness_run(run.id.clone(), "{}".into(), "completed".into(), 0)
        .await
        .map_err(|error| error.to_string())?;
    state
        .store
        .mark_memory_harness_candidate_evaluating(candidate.id.clone(), run.id.clone())
        .await
        .map_err(|error| error.to_string())?;
    // The candidate is applied over the canonical canary window. The fixture
    // cannot wait a day for it to close, so the canary processing runs with a
    // controlled clock instead.
    let applied_at = now.saturating_sub(60 * 1000);
    state
        .store
        .apply_memory_harness_candidate(
            bot.id.clone(),
            candidate.id.clone(),
            profile.id.clone(),
            run.id.clone(),
            model_key.clone(),
            applied_at,
            applied_at.saturating_add(CANARY_WINDOW_MS),
        )
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "The candidate was not applied.".to_owned())?;
    if outcome == "passed" {
        // The measured outcome needs a full sample in both windows: the
        // observed window and the equal-length pre-apply baseline.
        seed_canary_sample(
            state,
            &bot,
            &outcome,
            "observed",
            applied_at.saturating_add(1_000),
            applied_at.saturating_add(2_000),
        )
        .await?;
        seed_canary_sample(
            state,
            &bot,
            &outcome,
            "baseline",
            applied_at
                .saturating_sub(CANARY_WINDOW_MS)
                .saturating_add(1_000),
            applied_at.saturating_sub(1_000),
        )
        .await?;
    }
    // The real canary processing runs with a controlled clock.
    let settled_at = applied_at
        .saturating_add(CANARY_WINDOW_MS)
        .saturating_add(1_000);
    process_canaries(state, &bot, &model_key, settled_at, true).await;
    // The seeded runs are removed once the decision is recorded, so a later
    // scenario on the same bot is not measured against this sample.
    clear_canary_sample(state, &outcome).await?;
    if outcome == "unmeasured" {
        // An unmeasured window is extended once before it is settled, so the
        // second pass runs after the extension window has closed.
        process_canaries(
            state,
            &bot,
            &model_key,
            settled_at.saturating_add(CANARY_WINDOW_MS),
            true,
        )
        .await;
    }
    let edits = state
        .store
        .list_memory_harness_edits(bot.id.clone(), 20)
        .await
        .map_err(|error| error.to_string())?;
    let edit = edits
        .iter()
        .find(|row| row.candidate_id.as_deref() == Some(candidate.id.as_str()))
        .ok_or_else(|| "The canary decision was not recorded.".to_owned())?;
    Ok(json!({
        "candidate_id": candidate.id,
        "profile_id": profile.id,
        "decision": edit.decision,
        "canary_result": edit.canary_result,
        "observed_outcome": edit.observed_outcome,
        "evidence_json": edit.evidence_json,
    }))
}

/// Remove the runs a scenario seeded.
#[cfg(feature = "test-fixtures")]
async fn clear_canary_sample(state: &AppState, scenario: &str) -> Result<(), String> {
    let connection =
        rusqlite::Connection::open(state.store.path()).map_err(|error| error.to_string())?;
    connection
        .execute(
            "DELETE FROM runs WHERE id LIKE ?1",
            rusqlite::params![format!("m022-canary-{scenario}-%")],
        )
        .map_err(|error| error.to_string())?;
    Ok(())
}

/// Seed the bounded production health sample the canary reads.
///
/// The rows are completed root-bot runs that carry only snapshot metadata,
/// which is exactly what the canary sample query reads.
#[cfg(feature = "test-fixtures")]
async fn seed_canary_sample(
    state: &AppState,
    bot: &BotRecord,
    scenario: &str,
    window: &str,
    from_ms: i64,
    to_ms: i64,
) -> Result<(), String> {
    let agent_id = state
        .store
        .bot_root_agent(bot.id.clone())
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "The bot has no root agent.".to_owned())?;
    let snapshot = json!({
        "status": "ok",
        "item_ids": ["canary-item"],
        "rendered_bytes": 512,
        "own_memory_bytes": 384,
        "owner_context": { "status": "ok" },
        "sections": [{ "section": "bot_memory", "truncated": false }],
    })
    .to_string();
    let connection =
        rusqlite::Connection::open(state.store.path()).map_err(|error| error.to_string())?;
    let span = (to_ms - from_ms).max(1);
    for index in 0..MIN_CANARY_SNAPSHOTS {
        let id = format!("m022-canary-{scenario}-{window}-run-{index}");
        let created_at_ms = from_ms + (span * index as i64) / MIN_CANARY_SNAPSHOTS as i64;
        connection
            .execute(
                "INSERT OR REPLACE INTO runs(id,conversation_id,branch_id,agent_id,model_connection_id,model_id,status,partial_text,created_at_ms,updated_at_ms,memory_snapshot_json)
                 SELECT ?1,b.conversation_id,c.selected_branch_id,?2,?3,?4,'completed','',?5,?5,?6
                 FROM bots b JOIN conversations c ON c.id=b.conversation_id WHERE b.id=?7",
                rusqlite::params![
                    id,
                    agent_id,
                    bot.model_connection_id.clone().unwrap_or_default(),
                    bot.model_id.clone().unwrap_or_default(),
                    created_at_ms,
                    snapshot,
                    bot.id,
                ],
            )
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn owner_log_returns_the_named_dto_shape() {
        let directory = tempfile::tempdir().unwrap();
        let providers = crate::ProviderManager::open(directory.path().join("providers.toml"))
            .await
            .unwrap();
        let store = eggui_store::Store::open(directory.path().join("eggui.sqlite3"))
            .await
            .unwrap();
        let bot = store.create_bot(Some("Harness log".into())).await.unwrap();
        let state = AppState::new("127.0.0.1:1", providers, store);
        let response = owner_log(State(state), AxumPath(bot.id)).await;
        assert_eq!(response.status(), axum::http::StatusCode::OK);
        let bytes = axum::body::to_bytes(response.into_body(), 16_384)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let expected = serde_json::json!({
            "decisions": [],
            "limit": 20.0,
            "max_bytes": 8192.0,
        });
        assert_eq!(body, expected);
        assert_eq!(
            serde_json::to_value(client_dto::MemoryHarnessLog {
                decisions: Vec::new(),
                limit: 20.0,
                max_bytes: 8192.0,
            })
            .unwrap(),
            expected
        );
    }

    #[tokio::test]
    async fn a_canary_decision_too_large_for_the_log_is_rendered_compacted() {
        let directory = tempfile::tempdir().unwrap();
        let providers = crate::ProviderManager::open(directory.path().join("providers.toml"))
            .await
            .unwrap();
        let store = eggui_store::Store::open(directory.path().join("eggui.sqlite3"))
            .await
            .unwrap();
        let bot = store.create_bot(Some("Harness log".into())).await.unwrap();
        // A settled canary decision carries the per-sample windows twice, so
        // the row is larger than the bounded log on its own.
        let window = |start_ms: i64| {
            let sample: Vec<Value> = (0..20)
                .map(|index| {
                    json!([
                        start_ms + index * 1000,
                        true,
                        "ok",
                        1,
                        512,
                        384,
                        "ok",
                        false
                    ])
                })
                .collect();
            json!({
                "start_ms": start_ms,
                "end_ms": start_ms + 86_400_000,
                "completed_runs": 20,
                "snapshot_count": 20,
                "snapshot_present_rate": 1.0,
                "memory_omitted_rate": 0.0,
                "zero_item_rate": 0.0,
                "owner_context_failure_rate": 0.0,
                "truncated_rate": 0.0,
                "mean_rendered_bytes": 512.0,
                "sample": sample,
            })
        };
        let fixture = |role: &str, mrr: f64| {
            json!({
                "cases": 64,
                "cost_tokens": 0,
                "distribution": "two_relevance_heavy_distractors",
                "evaluation_set": CANARY_EVALUATION_SET,
                "hard_metrics": { "leakage": 0, "mrr@10": mrr, "recall@5": 1.0 },
                "memory_retrieval_version": 4,
                "model_key": "connection:model",
                "profile": role,
                "profile_id": role,
                "provider_free": true,
                "seed": "0x4d30313920261124",
                "split": { "heldout_cases": 64, "training_cases": 16 },
            })
        };
        let evidence = json!({
            "canary": true,
            "canary_evaluation_set": CANARY_EVALUATION_SET,
            "shadow_evaluation_set": EVALUATION_SET,
            "case_count": 64,
            "seed": "0x4d30313920261124",
            "decision": "passed",
            "decision_reason": "no_health_or_fixture_regression",
            "unmeasured_reason": Value::Null,
            "sample_size": 20,
            "regression_signals": [],
            "observed_window": window(1_700_000_000_000),
            "baseline_window": window(1_699_913_600_000),
            "fixture": {
                "base": fixture("base", 0.3333333333333332),
                "candidate": fixture("candidate", 1.0),
            },
        })
        .to_string();
        let connection = rusqlite::Connection::open(store.path()).unwrap();
        connection
            .execute(
                "INSERT INTO memory_harness_edits(id,bot_id,model_key,problem_key,rationale,predicted_outcome,observed_outcome,evaluation_context_json,evidence_json,decision,canary_result,created_at_ms,applied_at_ms,settled_at_ms)
                 VALUES('edit-canary',?1,'connection:model','canary_health','Raised relevance weight.','MRR improves.','Held-out metrics passed.',?2,?2,'kept','passed',1700000000000,1700000000000,1700000000000)",
                rusqlite::params![bot.id, evidence],
            )
            .unwrap();
        drop(connection);

        let state = AppState::new("127.0.0.1:1", providers, store.clone());
        let response = owner_log(State(state), AxumPath(bot.id.clone())).await;
        assert_eq!(response.status(), axum::http::StatusCode::OK);
        let bytes = axum::body::to_bytes(response.into_body(), 16_384)
            .await
            .unwrap();
        assert!(
            bytes.len() <= OWNER_LOG_MAX_BYTES,
            "the log stays byte-bounded, got {} bytes",
            bytes.len()
        );
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let decisions = body["decisions"].as_array().unwrap();
        assert_eq!(decisions.len(), 1, "the decision is visible: {body}");
        assert_eq!(decisions[0]["decision"], "kept");
        assert_eq!(decisions[0]["canary_result"], "passed");
        let rendered: Value =
            serde_json::from_str(decisions[0]["evidence_json"].as_str().unwrap()).unwrap();
        assert_eq!(rendered["observed_window"]["snapshot_count"], 20);
        assert_eq!(
            rendered["decision_reason"],
            "no_health_or_fixture_regression"
        );
        assert!(
            rendered["observed_window"].get("sample").is_none(),
            "the per-sample arrays are dropped from the bounded log"
        );
        // The stored row keeps every sample, and the row itself is larger
        // than the bounded log, so the log renders a compacted copy of it.
        let stored = store
            .list_memory_harness_edits(bot.id.clone(), 20)
            .await
            .unwrap();
        assert_eq!(stored.len(), 1);
        assert!(stored[0].evidence_json.contains("sample"));
        assert!(
            !owner_log_fits(
                &[],
                &memory_harness::memory_harness_edit_dto(stored[0].clone())
            ),
            "the stored row must exceed the bounded log"
        );
    }

    #[test]
    fn memory_harness_hard_gate_accepts_a_better_ranking_and_rejects_a_non_improvement() {
        let base = MemoryHarnessConfig::default();
        let base_report = hard_evaluation_report(
            &base,
            "base",
            "connection:model",
            EVALUATION_SET,
            EVALUATION_SEED,
            HardNegativeDistribution::Shadow,
        );
        assert_eq!(base_report["cases"], EVALUATION_CASES);
        assert_eq!(base_report["provider_free"], true);
        assert_eq!(base_report["hard_metrics"]["leakage"], 0);

        let mut improved = base.clone();
        improved.relevance_weight = 4.0;
        let improved_report = hard_evaluation_report(
            &improved,
            "candidate",
            "connection:model",
            EVALUATION_SET,
            EVALUATION_SEED,
            HardNegativeDistribution::Shadow,
        );
        assert!(passes(&improved_report, &base_report));

        let mut non_improvement = base.clone();
        non_improvement.relevance_weight = 2.0;
        let rejected_report = hard_evaluation_report(
            &non_improvement,
            "rejected",
            "connection:model",
            EVALUATION_SET,
            EVALUATION_SEED,
            HardNegativeDistribution::Shadow,
        );
        assert!(!passes(&rejected_report, &base_report));
    }

    #[test]
    fn independent_canary_fixture_can_fail_a_shadow_passing_candidate() {
        let base = MemoryHarnessConfig::default();
        let candidate = MemoryHarnessConfig {
            relevance_weight: 4.0,
            ..base.clone()
        };
        let shadow_base = hard_evaluation_report(
            &base,
            "base",
            "connection:model",
            EVALUATION_SET,
            EVALUATION_SEED,
            HardNegativeDistribution::Shadow,
        );
        let shadow_candidate = hard_evaluation_report(
            &candidate,
            "candidate",
            "connection:model",
            EVALUATION_SET,
            EVALUATION_SEED,
            HardNegativeDistribution::Shadow,
        );
        assert!(passes(&shadow_candidate, &shadow_base));
        let canary_base = hard_evaluation_report(
            &base,
            "base",
            "connection:model",
            CANARY_EVALUATION_SET,
            CANARY_EVALUATION_SEED,
            HardNegativeDistribution::Canary,
        );
        let canary_candidate = hard_evaluation_report(
            &candidate,
            "candidate",
            "connection:model",
            CANARY_EVALUATION_SET,
            CANARY_EVALUATION_SEED,
            HardNegativeDistribution::Canary,
        );
        assert_eq!(canary_candidate["evaluation_set"], CANARY_EVALUATION_SET);
        assert_eq!(
            canary_candidate["seed"],
            format!("0x{CANARY_EVALUATION_SEED:016x}")
        );
        assert_eq!(canary_candidate["cases"], EVALUATION_CASES);
        assert!(!passes(&canary_candidate, &canary_base));
    }

    fn health_rows(count: usize, omitted: usize) -> Vec<BotMemoryCanarySample> {
        (0..count)
            .map(|index| BotMemoryCanarySample {
                run_id: format!("run-{index}"),
                created_at_ms: index as i64,
                snapshot_present: true,
                snapshot_status: Some(if index < omitted { "omitted" } else { "ok" }.into()),
                item_count: 1,
                rendered_bytes: Some(100),
                own_memory_bytes: Some(80),
                owner_context_status: Some("ok".into()),
                truncated: Some(false),
            })
            .collect()
    }

    #[test]
    fn canary_health_detects_omitted_rate_increase_but_not_equal_windows() {
        let baseline = canary_health_window(0, 100, &health_rows(20, 0));
        let increased = canary_health_window(101, 200, &health_rows(20, 3));
        let equal = canary_health_window(101, 200, &health_rows(20, 0));
        let regression = compare_canary_health(&baseline, &increased);
        assert!(regression.regressed);
        assert!(
            regression
                .regression_signals
                .contains(&"memory_omitted_rate")
        );
        assert!(!compare_canary_health(&baseline, &equal).regressed);
    }

    #[test]
    fn small_canary_health_window_is_unmeasured_not_regressed() {
        let baseline = canary_health_window(0, 100, &health_rows(19, 0));
        let observed = canary_health_window(101, 200, &health_rows(20, 0));
        let decision = compare_canary_health(&baseline, &observed);
        assert!(!decision.regressed);
        assert_eq!(decision.unmeasured_reason, Some("fewer_than_20_snapshots"));
    }

    async fn applied_canary_fixture() -> (
        tempfile::TempDir,
        AppState,
        eggui_store::Store,
        BotRecord,
        String,
        String,
    ) {
        let directory = tempfile::tempdir().unwrap();
        let providers = crate::ProviderManager::open(directory.path().join("providers.toml"))
            .await
            .unwrap();
        let store = eggui_store::Store::open(directory.path().join("eggui.sqlite3"))
            .await
            .unwrap();
        let state = AppState::new("127.0.0.1:1", providers, store.clone());
        let created_bot = store
            .create_bot(Some("Canary transition".into()))
            .await
            .unwrap();
        store
            .set_bot_model_binding(created_bot.id.clone(), "connection".into(), "model".into())
            .await
            .unwrap();
        let bot = store
            .get_bot(created_bot.id.clone())
            .await
            .unwrap()
            .unwrap();
        let model_key = "connection:model";
        let default = store
            .memory_harness_profile("default".into())
            .await
            .unwrap()
            .unwrap();
        let baseline = store
            .create_memory_harness_profile(
                "canary-transition-baseline".into(),
                model_key.into(),
                Some(default.id.clone()),
                default.config_json.clone(),
                100,
            )
            .await
            .unwrap();
        store
            .assign_bot_memory_harness_profile(
                bot.id.clone(),
                Some(baseline.id.clone()),
                model_key.into(),
                101,
            )
            .await
            .unwrap()
            .unwrap();
        let profile = store
            .create_automated_memory_harness_profile(
                "canary-transition-candidate".into(),
                model_key.into(),
                baseline.id.clone(),
                default.config_json.clone(),
                102,
            )
            .await
            .unwrap();
        let candidate = store
            .create_memory_harness_candidate(
                bot.id.clone(),
                baseline.id,
                profile.config_json.clone(),
                model_key.into(),
                None,
                "server_canary_fixture".into(),
                "Exercise immediate canary settlement.".into(),
                "Revert on model, disable, or retry escalation.".into(),
                103,
                10_000,
            )
            .await
            .unwrap();
        let run = store
            .create_memory_harness_run(
                profile.id.clone(),
                Some(bot.id.clone()),
                model_key.into(),
                "shadow".into(),
                104,
                104,
                104,
            )
            .await
            .unwrap();
        assert!(
            store
                .mark_memory_harness_candidate_evaluating(candidate.id.clone(), run.id.clone())
                .await
                .unwrap()
        );
        assert!(
            store
                .finish_memory_harness_run(run.id.clone(), "{}".into(), "completed".into(), 0)
                .await
                .unwrap()
        );
        assert!(
            store
                .apply_memory_harness_candidate(
                    bot.id.clone(),
                    candidate.id.clone(),
                    profile.id.clone(),
                    run.id,
                    model_key.into(),
                    105,
                    108,
                )
                .await
                .unwrap()
                .is_some()
        );
        (directory, state, store, bot, candidate.id, profile.id)
    }

    #[tokio::test]
    async fn a_superseded_canary_settles_without_moving_the_newer_active_profile() {
        let (_directory, _state, store, bot, stale_candidate, stale_profile) =
            applied_canary_fixture().await;
        let model_key = "connection:model";
        let stale_config = store
            .memory_harness_profile(stale_profile.clone())
            .await
            .unwrap()
            .unwrap()
            .config_json;
        let newer_profile = store
            .create_automated_memory_harness_profile(
                "canary-superseding-candidate".into(),
                model_key.into(),
                stale_profile.clone(),
                stale_config.clone(),
                110,
            )
            .await
            .unwrap();
        let newer_candidate = store
            .create_memory_harness_candidate(
                bot.id.clone(),
                stale_profile.clone(),
                stale_config,
                model_key.into(),
                None,
                "canary_supersede".into(),
                "A newer candidate applies while the first is still in its window.".into(),
                "The newer overlay is the active one.".into(),
                111,
                20_000,
            )
            .await
            .unwrap();
        let newer_run = store
            .create_memory_harness_run(
                newer_profile.id.clone(),
                Some(bot.id.clone()),
                model_key.into(),
                "shadow".into(),
                112,
                112,
                112,
            )
            .await
            .unwrap();
        assert!(
            store
                .mark_memory_harness_candidate_evaluating(
                    newer_candidate.id.clone(),
                    newer_run.id.clone()
                )
                .await
                .unwrap()
        );
        assert!(
            store
                .finish_memory_harness_run(newer_run.id.clone(), "{}".into(), "completed".into(), 0)
                .await
                .unwrap()
        );
        assert!(
            store
                .apply_memory_harness_candidate(
                    bot.id.clone(),
                    newer_candidate.id.clone(),
                    newer_profile.id.clone(),
                    newer_run.id,
                    model_key.into(),
                    113,
                    116,
                )
                .await
                .unwrap()
                .is_some()
        );

        // The older canary closes after being superseded. It did not regress, so
        // it settles as kept and must leave the newer overlay in place.
        assert!(
            store
                .settle_memory_harness_canary(
                    stale_candidate.clone(),
                    "The superseded window did not regress.".into(),
                    r#"{"decision":"passed"}"#.into(),
                    false,
                    108,
                )
                .await
                .unwrap()
        );
        let settings = store
            .bot_memory_harness(bot.id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            settings.active_profile_id.as_deref(),
            Some(newer_profile.id.as_str()),
            "a superseded canary must not move the active pointer"
        );
        let stale_edit = store
            .list_memory_harness_edits(bot.id, 20)
            .await
            .unwrap()
            .into_iter()
            .find(|edit| edit.candidate_id.as_deref() == Some(stale_candidate.as_str()))
            .expect("the superseded edit stays visible");
        assert_eq!(stale_edit.decision, "kept");
        assert_eq!(stale_edit.canary_result.as_deref(), Some("passed"));
    }

    #[tokio::test]
    async fn canary_reverts_immediately_after_model_change_or_global_disable() {
        let (_directory, state, store, bot, _candidate_id, profile_id) =
            applied_canary_fixture().await;
        store
            .set_bot_model_binding(bot.id.clone(), "connection".into(), "other-model".into())
            .await
            .unwrap();
        let changed_bot = store.get_bot(bot.id.clone()).await.unwrap().unwrap();
        process_canaries(
            &state,
            &changed_bot,
            &memory_harness::model_key(&changed_bot),
            109,
            true,
        )
        .await;
        let edits = store
            .list_memory_harness_edits(bot.id.clone(), 1)
            .await
            .unwrap();
        assert_eq!(edits[0].decision, "reverted");
        assert_eq!(
            serde_json::from_str::<Value>(&edits[0].evaluation_context_json).unwrap()["decision_reason"],
            "model_or_enablement_changed"
        );
        assert_eq!(
            store
                .memory_harness_profile(profile_id)
                .await
                .unwrap()
                .unwrap()
                .status,
            "reverted"
        );
        assert!(
            store
                .bot_memory_harness(bot.id)
                .await
                .unwrap()
                .unwrap()
                .active_profile_id
                .is_none()
        );

        let (_directory, state, store, bot, _candidate_id, profile_id) =
            applied_canary_fixture().await;
        process_canaries(&state, &bot, "connection:model", 109, false).await;
        let edits = store
            .list_memory_harness_edits(bot.id.clone(), 1)
            .await
            .unwrap();
        assert_eq!(edits[0].decision, "reverted");
        assert_eq!(edits[0].canary_result.as_deref(), Some("regressed"));
        assert_eq!(
            store
                .memory_harness_profile(profile_id)
                .await
                .unwrap()
                .unwrap()
                .status,
            "reverted"
        );
    }

    #[tokio::test]
    async fn canary_retry_limit_escalates_to_a_fail_closed_revert() {
        let (_directory, state, store, bot, candidate_id, profile_id) =
            applied_canary_fixture().await;
        for (index, failed_at) in [110_i64, 120, 130].into_iter().enumerate() {
            assert_eq!(
                store
                    .mark_memory_harness_canary_settlement_pending(
                        candidate_id.clone(),
                        "Canary settlement is pending.".into(),
                        r#"{"decision":"passed"}"#.into(),
                        false,
                        failed_at,
                    )
                    .await
                    .unwrap(),
                (index + 1) as u32
            );
        }
        process_canaries(&state, &bot, "connection:model", 140, true).await;
        let edit = store
            .list_memory_harness_edits(bot.id.clone(), 1)
            .await
            .unwrap()
            .remove(0);
        assert_eq!(edit.decision, "reverted");
        assert_eq!(edit.canary_result.as_deref(), Some("regressed"));
        let context = serde_json::from_str::<Value>(&edit.evaluation_context_json).unwrap();
        assert_eq!(context["decision_reason"], "settlement_retry_escalation");
        assert_eq!(context["settlement_escalated"], true);
        assert_eq!(
            store
                .memory_harness_profile(profile_id)
                .await
                .unwrap()
                .unwrap()
                .status,
            "reverted"
        );
    }

    #[tokio::test]
    async fn a_settlement_pending_past_the_deadline_escalates_to_a_fail_closed_revert() {
        let (_directory, state, store, bot, candidate_id, profile_id) =
            applied_canary_fixture().await;
        // One failed pass is below the retry limit, so only the deadline can
        // escalate this settlement.
        assert_eq!(
            store
                .mark_memory_harness_canary_settlement_pending(
                    candidate_id.clone(),
                    "Canary settlement is pending.".into(),
                    r#"{"decision":"passed"}"#.into(),
                    false,
                    110,
                )
                .await
                .unwrap(),
            1
        );
        let deadline = store
            .list_memory_harness_canaries(bot.id.clone())
            .await
            .unwrap()
            .first()
            .and_then(|candidate| candidate.canary_until_ms)
            .expect("the applied candidate carries a canary deadline");
        let past_deadline = deadline + 48 * 60 * 60 * 1000 + 1;
        process_canaries(&state, &bot, "connection:model", past_deadline, true).await;
        let edit = store
            .list_memory_harness_edits(bot.id.clone(), 1)
            .await
            .unwrap()
            .remove(0);
        assert_eq!(edit.decision, "reverted");
        assert_eq!(edit.canary_result.as_deref(), Some("regressed"));
        let context = serde_json::from_str::<Value>(&edit.evaluation_context_json).unwrap();
        assert_eq!(context["decision_reason"], "settlement_retry_escalation");
        assert_eq!(context["settlement_escalated"], true);
        assert_eq!(
            store
                .memory_harness_profile(profile_id)
                .await
                .unwrap()
                .unwrap()
                .status,
            "reverted"
        );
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
