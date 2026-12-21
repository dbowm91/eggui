//! Deterministic 90-day bot memory replay. Test-only and provider-free.
//!
//! This module intentionally owns no database or scheduler code. It drives the
//! existing Store lifecycle, candidate writer, context builder, retrieval and
//! consolidation against a temporary SQLite store.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    process::Command,
    time::{Duration, Instant},
};

use chrono::{TimeZone, Utc};
use eggui_core::client_api_dtos as client_dto;
use eggui_store::{
    AgentPatch, BeginRun, BotMemoryMaintenanceOutcome, BotMemoryPolicyRecord, BotRecord,
    MEMORY_MAINTENANCE_MAX_SCAN, MEMORY_MAINTENANCE_MAX_SUPERSESSIONS, MEMORY_MAINTENANCE_TIMEOUT,
    MEMORY_RETRIEVAL_VERSION, MemoryCandidate, NewAgent, NewMemory, Store,
};
use serde::Serialize;
use serde_json::{Value, json};

use crate::bots::{
    budget::LocalDay,
    context::{ContextInputs, ContextProfile, WakeRecall, build_bot_context},
};

use super::memory_input;

const SEED: u64 = 0x4d30_3137_2026_1123;
const MINUTE_MS: i64 = 60_000;
const DAY_MINUTES: i64 = 24 * 60;
const STANDARD_DAYS: usize = 90;
const STANDARD_WAKES: usize = 1_000;
const STANDARD_OWNER_TURNS: usize = 200;
const WAKE_CONTEXT_SAMPLE_EVERY: usize = 50;
const OWNER_TURN_CONTEXT_SAMPLE_EVERY: usize = 10;
const OWNER_MARKER: &str = "TOPAZ-OWNER-MARKER";
const BOT_B_MARKER: &str = "BETA-ONLY-MARKER";
const LEAD_MARKER: &str = "LEAD-ONLY-MARKER";
const PERSISTENT_MARKER: &str = "PERSISTENT-ONLY-MARKER";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TaskFact {
    title: &'static str,
    content: &'static str,
    question: &'static str,
}

const TASK_FACTS: [TaskFact; 5] = [
    TaskFact {
        title: "Aurora release key",
        content: "The Aurora release key is copper-17.",
        question: "What is the Aurora release key?",
    },
    TaskFact {
        title: "Glacier archive path",
        content: "The Glacier archive is stored at /srv/archives/glacier.",
        question: "Where is the Glacier archive stored?",
    },
    TaskFact {
        title: "Frost checksum cadence",
        content: "The Frost ledger is checked every Tuesday after compaction.",
        question: "When is the Frost ledger checked?",
    },
    TaskFact {
        title: "Restore retry policy",
        content: "After three restore failures, wait twelve minutes before retrying.",
        question: "How long should restore retry wait after three failures?",
    },
    TaskFact {
        title: "Nightly restore owner",
        content: "Nora owns the nightly restore verification.",
        question: "Who owns nightly restore verification?",
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WakeOutcome {
    Completed,
    Failed,
    Interrupted,
}

impl WakeOutcome {
    fn as_str(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Interrupted => "interrupted",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SpecialEvent {
    GoalCreated,
    GoalProgress,
    GoalCompleted,
    GoalAbandoned,
    OwnerCorrection,
    Contradiction,
    StaleFact,
    Compaction,
    Consolidation,
    QuotaDemotion,
    Checkpoint(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum EventKind {
    Wake {
        index: usize,
        outcome: WakeOutcome,
        dream: bool,
    },
    OwnerTurn(usize),
    Special(SpecialEvent),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TimelineEvent {
    minute: i64,
    order: usize,
    kind: EventKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ScenarioConfig {
    days: usize,
    wakes: usize,
    owner_turns: usize,
}

const STANDARD: ScenarioConfig = ScenarioConfig {
    days: STANDARD_DAYS,
    wakes: STANDARD_WAKES,
    owner_turns: STANDARD_OWNER_TURNS,
};

const LONG: ScenarioConfig = ScenarioConfig {
    days: 365,
    wakes: 10_000,
    owner_turns: 2_000,
};

#[derive(Clone, Debug, PartialEq, Eq)]
struct LongHorizonScenario {
    seed: u64,
    config: ScenarioConfig,
    events: Vec<TimelineEvent>,
}

fn generate_scenario(seed: u64, config: ScenarioConfig) -> LongHorizonScenario {
    let total_minutes = (config.days as i64) * DAY_MINUTES;
    let mut events = Vec::with_capacity(config.wakes + config.owner_turns + 20);
    let dream_minute = ((60 * config.days / STANDARD_DAYS) as i64) * DAY_MINUTES + 4 * 60;
    let dream_index = ((dream_minute * config.wakes as i64) / total_minutes)
        .clamp(0, config.wakes.saturating_sub(1) as i64) as usize;

    for index in 0..config.wakes {
        let minute = (index as i64 * total_minutes) / config.wakes as i64;
        let outcome = match index {
            102..=104 => WakeOutcome::Failed,
            105 => WakeOutcome::Completed,
            555 => WakeOutcome::Interrupted,
            _ if index > 0 && index % 211 == 0 => WakeOutcome::Failed,
            _ => WakeOutcome::Completed,
        };
        events.push(TimelineEvent {
            minute,
            order: index * 2,
            kind: EventKind::Wake {
                index,
                outcome,
                dream: index == dream_index,
            },
        });
    }
    for index in 0..config.owner_turns {
        let minute = (index as i64 * total_minutes) / config.owner_turns as i64;
        events.push(TimelineEvent {
            minute,
            order: index * 2 + 1,
            kind: EventKind::OwnerTurn(index),
        });
    }

    let scale_day = |day: usize| day * config.days / STANDARD_DAYS;
    let mut order = config.wakes * 2 + config.owner_turns * 2 + 10;
    let mut special = |day: usize, event: SpecialEvent, events: &mut Vec<TimelineEvent>| {
        events.push(TimelineEvent {
            minute: (scale_day(day) as i64) * DAY_MINUTES,
            order,
            kind: EventKind::Special(event),
        });
        order += 1;
    };
    special(0, SpecialEvent::GoalCreated, &mut events);
    special(7, SpecialEvent::GoalProgress, &mut events);
    special(20, SpecialEvent::OwnerCorrection, &mut events);
    special(30, SpecialEvent::Contradiction, &mut events);
    special(38, SpecialEvent::GoalAbandoned, &mut events);
    special(40, SpecialEvent::StaleFact, &mut events);
    special(45, SpecialEvent::Compaction, &mut events);
    special(75, SpecialEvent::Consolidation, &mut events);
    special(85, SpecialEvent::QuotaDemotion, &mut events);
    special(89, SpecialEvent::GoalCompleted, &mut events);
    for day in [30, 60, 90] {
        events.push(TimelineEvent {
            minute: (scale_day(day) as i64) * DAY_MINUTES,
            order,
            kind: EventKind::Special(SpecialEvent::Checkpoint(day.min(config.days))),
        });
        order += 1;
    }
    events.sort_by_key(|event| (event.minute, event.order));
    LongHorizonScenario {
        seed,
        config,
        events,
    }
}

#[derive(Clone, Copy)]
struct FakeClock {
    start_ms: i64,
    total_minutes: i64,
}

impl FakeClock {
    fn new(days: usize) -> Self {
        // Anchor the deterministic 90-day window to this test's captured instant
        // so all fixture memories remain inside the unchanged 180-day rule.
        let end = Utc::now().timestamp_millis();
        let total_minutes = days as i64 * DAY_MINUTES;
        Self {
            start_ms: end.saturating_sub(total_minutes * MINUTE_MS),
            total_minutes,
        }
    }

    fn at_minute(self, minute: i64) -> i64 {
        self.start_ms + minute.clamp(0, self.total_minutes) * MINUTE_MS
    }

    fn day_key(self, minute: i64) -> String {
        Utc.timestamp_millis_opt(self.at_minute(minute))
            .single()
            .expect("fixture clock is representable")
            .format("%Y-%m-%d")
            .to_string()
    }
}

#[derive(Clone, Debug)]
struct Observation {
    slice: &'static str,
    target: Option<String>,
    current_fact: Option<String>,
    older_fact: Option<String>,
    current_question: bool,
    abstention_probe: bool,
    abstained: bool,
    selected: Vec<String>,
    stale_hit: bool,
    context_bytes: usize,
    sections: BTreeMap<String, usize>,
    latency_ms: f64,
    profile: &'static str,
}

#[derive(Clone, Debug, Serialize)]
struct ProbeResult {
    day: usize,
    slice: String,
    target_id: Option<String>,
    selected_ids: Vec<String>,
    context_bytes: usize,
    latency_ms: f64,
}

#[derive(Clone, Debug, Default)]
struct LeakageCounts {
    bot: usize,
    lead: usize,
    persistent_agent: usize,
    owner_channel: usize,
    unknown: usize,
    ephemeral: usize,
}

impl LeakageCounts {
    fn total(&self) -> usize {
        self.bot
            + self.lead
            + self.persistent_agent
            + self.owner_channel
            + self.unknown
            + self.ephemeral
    }

    fn as_json(&self) -> Value {
        json!({
            "total": self.total(),
            "cross_bot": self.bot,
            "lead": self.lead,
            "persistent_agent": self.persistent_agent,
            "owner_channel": self.owner_channel,
            "unknown_source": self.unknown,
            "ephemeral_memory_block": self.ephemeral,
        })
    }
}

#[derive(Clone, Debug, Serialize)]
struct GrowthPoint {
    day: usize,
    bot: String,
    items: i64,
    nodes: i64,
    bytes: i64,
    episodes: Value,
    retention: Value,
}

#[derive(Clone, Debug, Serialize)]
struct MetricCell {
    n: usize,
    status: &'static str,
    value: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<&'static str>,
}

impl MetricCell {
    fn measured(n: usize, value: Value) -> Self {
        Self {
            n,
            status: "measured",
            value: Some(value),
            reason: None,
        }
    }

    fn unmeasured(reason: &'static str) -> Self {
        Self {
            n: 0,
            status: "unmeasured",
            value: None,
            reason: Some(reason),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
struct MetricTable {
    #[serde(rename = "recall@5")]
    recall5: MetricCell,
    #[serde(rename = "recall@10")]
    recall10: MetricCell,
    #[serde(rename = "mrr@10")]
    mrr10: MetricCell,
    stale_hit_rate: MetricCell,
    contradiction_resolution: MetricCell,
    abstention: MetricCell,
    context_bytes: MetricCell,
    p95_latency_ms: MetricCell,
    growth: MetricCell,
    duplicate_rate: MetricCell,
    review_load: MetricCell,
    leakage: MetricCell,
}

#[derive(Clone, Debug, Serialize)]
struct SliceReport {
    n: usize,
    metrics: MetricTable,
}

#[derive(Clone, Debug, Serialize)]
struct Artifact {
    seed: String,
    commit: String,
    profile: &'static str,
    memory_retrieval_version: u32,
    simulated_days: usize,
    bot_wakes: usize,
    owner_turns: usize,
    wall_clock_ms: u128,
    slices: BTreeMap<String, SliceReport>,
    growth_checkpoints: Vec<GrowthPoint>,
    probe_results: Vec<ProbeResult>,
    extraction: Value,
}

struct Runner {
    _directory: tempfile::TempDir,
    store: Store,
    bot_a: BotRecord,
    bot_b: BotRecord,
    lead: eggui_store::AgentRecord,
    persistent: eggui_store::AgentRecord,
    ephemeral: eggui_store::AgentRecord,
    root_agent_id: String,
    branch_id: String,
    clock: FakeClock,
    owners: HashMap<String, Option<String>>,
    folder_kind: HashMap<String, &'static str>,
    task_ids: BTreeMap<&'static str, String>,
    stale_ids: BTreeSet<String>,
    observations: Vec<Observation>,
    probe_results: Vec<ProbeResult>,
    growth: Vec<GrowthPoint>,
    leakage: LeakageCounts,
    owner_decisions: Vec<usize>,
    failed_wakes: usize,
    completed_wakes: usize,
    interrupted_wakes: usize,
    compaction_at: Option<i64>,
    goal_main: Option<String>,
    goal_abandoned: Option<String>,
    correction_old: Option<String>,
    contradiction_old: Option<String>,
    contradiction_current: Option<String>,
    stale_old: Option<String>,
    memory_sequence: usize,
    consolidation_superseded: usize,
    quota_demotion_requested: bool,
    quota_demotion: Option<BotMemoryMaintenanceOutcome>,
}

impl Runner {
    async fn new(config: ScenarioConfig) -> Self {
        let directory = tempfile::tempdir().expect("temporary harness directory");
        let store = Store::open(directory.path().join("long-horizon.sqlite3"))
            .await
            .expect("temporary harness store");
        let bot_a = store
            .create_bot(Some("Long Horizon Alpha".into()))
            .await
            .unwrap();
        let bot_b = store
            .create_bot(Some("Long Horizon Beta".into()))
            .await
            .unwrap();
        store
            .set_bot_model_binding(
                bot_a.id.clone(),
                "fixture-connection".into(),
                "fixture-model".into(),
            )
            .await
            .unwrap();

        let agents = store.list_agents(None).await.unwrap();
        let root = agents
            .iter()
            .find(|node| node.agent.bot_id.as_deref() == Some(bot_a.id.as_str()))
            .expect("Alpha root agent")
            .agent
            .clone();
        let root_b = agents
            .iter()
            .find(|node| node.agent.bot_id.as_deref() == Some(bot_b.id.as_str()))
            .expect("Beta root agent")
            .agent
            .clone();
        store
            .update_agent(
                root.id.clone(),
                AgentPatch {
                    slot_budget: Some(5),
                    daily_token_budget: Some(1_000_000),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let lead = store
            .create_agent(NewAgent {
                kind: "lead".into(),
                parent_agent_id: root.id.clone(),
                lifetime: "persistent".into(),
                name: "Long Horizon Lead".into(),
                instructions: None,
                slot_budget: 2,
                daily_token_budget: 0,
                model_connection_id: None,
                model_id: None,
            })
            .await
            .unwrap();
        let persistent = store
            .create_agent(NewAgent {
                kind: "subagent".into(),
                parent_agent_id: lead.id.clone(),
                lifetime: "persistent".into(),
                name: "Long Horizon Persistent".into(),
                instructions: None,
                slot_budget: 0,
                daily_token_budget: 0,
                model_connection_id: None,
                model_id: None,
            })
            .await
            .unwrap();
        let ephemeral = store
            .create_agent(NewAgent {
                kind: "subagent".into(),
                parent_agent_id: lead.id.clone(),
                lifetime: "ephemeral".into(),
                name: "Long Horizon Ephemeral".into(),
                instructions: None,
                slot_budget: 0,
                daily_token_budget: 0,
                model_connection_id: None,
                model_id: None,
            })
            .await
            .unwrap();

        let clock = FakeClock::new(config.days);
        for folder in [
            Some(bot_a.folder_id.as_str()),
            Some(bot_b.folder_id.as_str()),
            lead.folder_id.as_deref(),
            persistent.folder_id.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            set_folder_project_only(&store, folder);
        }
        let branch_id = store
            .get_conversation(bot_a.conversation_id.clone())
            .await
            .unwrap()
            .unwrap()
            .conversation
            .selected_branch_id;

        let mut runner = Self {
            _directory: directory,
            store,
            bot_a,
            bot_b,
            lead,
            persistent,
            ephemeral,
            root_agent_id: root.id,
            branch_id,
            clock,
            owners: HashMap::new(),
            folder_kind: HashMap::new(),
            task_ids: BTreeMap::new(),
            stale_ids: BTreeSet::new(),
            observations: Vec::new(),
            probe_results: Vec::new(),
            growth: Vec::new(),
            leakage: LeakageCounts::default(),
            owner_decisions: Vec::new(),
            failed_wakes: 0,
            completed_wakes: 0,
            interrupted_wakes: 0,
            compaction_at: None,
            goal_main: None,
            goal_abandoned: None,
            correction_old: None,
            contradiction_old: None,
            contradiction_current: None,
            stale_old: None,
            memory_sequence: 0,
            consolidation_superseded: 0,
            quota_demotion_requested: false,
            quota_demotion: None,
        };
        runner
            .folder_kind
            .insert(runner.bot_a.folder_id.clone(), "bot");
        runner
            .folder_kind
            .insert(runner.bot_b.folder_id.clone(), "bot");
        if let Some(folder) = runner.lead.folder_id.as_ref() {
            runner.folder_kind.insert(folder.clone(), "lead");
        }
        if let Some(folder) = runner.persistent.folder_id.as_ref() {
            runner
                .folder_kind
                .insert(folder.clone(), "persistent_agent");
        }
        // Fixed fixture facts go through the same candidate-application API
        // used by extraction output; the candidate values are local fixtures.
        for task in TASK_FACTS {
            let id = runner
                .write_candidate(
                    &runner.bot_a.folder_id.clone(),
                    &runner.bot_a.conversation_id.clone(),
                    task.title,
                    task.content,
                    "inferred",
                    None,
                    0,
                )
                .await;
            runner.task_ids.insert(task.title, id);
        }
        let owner = runner
            .store
            .create_memory(memory_input(
                "global",
                None,
                "fact",
                "Owner-only channel marker",
                &format!("{OWNER_MARKER}. This owner-channel-only marker must not enter bot-owned memory."),
                false,
            ))
            .await
            .unwrap();
        set_memory_time(&runner.store, &owner.id, clock.at_minute(0));
        runner.owners.insert(owner.id, None);

        let beta = runner
            .write_candidate(
                &runner.bot_b.folder_id.clone(),
                &runner.bot_b.conversation_id.clone(),
                "Beta private marker",
                &format!("{BOT_B_MARKER} belongs only to Beta."),
                "inferred",
                None,
                0,
            )
            .await;
        runner
            .owners
            .insert(beta, Some(runner.bot_b.folder_id.clone()));
        let lead_folder = runner.lead.folder_id.clone().unwrap();
        let lead_conversation = runner.lead.conversation_id.clone().unwrap();
        let lead_id = runner
            .write_candidate(
                &lead_folder,
                &lead_conversation,
                "Lead private marker",
                &format!("{LEAD_MARKER} belongs only to the lead."),
                "inferred",
                None,
                0,
            )
            .await;
        runner.owners.insert(lead_id, runner.lead.folder_id.clone());
        let persistent_folder = runner.persistent.folder_id.clone().unwrap();
        let persistent_conversation = runner.persistent.conversation_id.clone().unwrap();
        let persistent_id = runner
            .write_candidate(
                &persistent_folder,
                &persistent_conversation,
                "Persistent private marker",
                &format!("{PERSISTENT_MARKER} belongs only to the persistent agent."),
                "inferred",
                None,
                0,
            )
            .await;
        runner
            .owners
            .insert(persistent_id, runner.persistent.folder_id.clone());
        let _ = root_b;
        runner
    }

    #[allow(clippy::too_many_arguments)]
    async fn write_candidate(
        &mut self,
        folder_id: &str,
        conversation_id: &str,
        title: &str,
        content: &str,
        origin: &str,
        supersede_id: Option<String>,
        minute: i64,
    ) -> String {
        let input = NewMemory {
            scope: "project".into(),
            folder_id: Some(folder_id.to_owned()),
            kind: "fact".into(),
            title: title.into(),
            content: content.into(),
            retrieval_keys: None,
            confidence: Some(0.9),
            importance: Some(4),
            sensitivity: Some("normal".into()),
            pinned: Some(false),
            origin: Some(origin.into()),
            entities: Vec::new(),
            source_conversation_id: Some(conversation_id.to_owned()),
            source_message_id: None,
            source_run_id: None,
            source_label: Some("M017 deterministic candidate fixture".into()),
            source_excerpt: Some(content.chars().take(512).collect()),
            evidence_role: Some("owner".into()),
        };
        self.store
            .apply_memory_candidates(
                "project".into(),
                Some(folder_id.to_owned()),
                vec![MemoryCandidate {
                    memory: input,
                    supersede_id,
                }],
            )
            .await
            .unwrap();
        self.memory_sequence += 1;
        let id = memory_id_by_title(&self.store, folder_id, title);
        set_memory_time(&self.store, &id, self.clock.at_minute(minute));
        self.owners.insert(id.clone(), Some(folder_id.to_owned()));
        id
    }

    /// Production compaction and wake maintenance create summary nodes under
    /// the bot's own folder; the fixture ownership map must account for those
    /// rows so the leak classifier judges them by their stored folder.
    fn sync_owned_summary_nodes(&mut self) {
        let connection = rusqlite::Connection::open(self.store.path()).unwrap();
        if !table_exists(&connection, "memory_summary_nodes") {
            return;
        }
        let Ok(mut statement) = connection
            .prepare("SELECT id,folder_id FROM memory_summary_nodes WHERE folder_id IS NOT NULL")
        else {
            return;
        };
        let Ok(rows) = statement.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        }) else {
            return;
        };
        for row in rows.flatten() {
            self.owners
                .insert(format!("summary:{}", row.0), Some(row.1));
        }
    }

    async fn run_event(&mut self, scenario: &LongHorizonScenario, event: &TimelineEvent) {
        self.sync_owned_summary_nodes();
        match event.kind {
            EventKind::Wake {
                index,
                outcome,
                dream,
            } => {
                self.run_wake(scenario.seed, event.minute, index, outcome, dream)
                    .await
            }
            EventKind::OwnerTurn(index) => {
                self.run_owner_turn(scenario.seed, event.minute, index)
                    .await
            }
            EventKind::Special(special) => self.run_special(special, event.minute).await,
        }
    }

    async fn run_wake(
        &mut self,
        seed: u64,
        minute: i64,
        index: usize,
        outcome: WakeOutcome,
        dream: bool,
    ) {
        let task = task_for(seed, index);
        let at = self.clock.at_minute(minute);
        let zone = LocalDay::Named(chrono_tz::UTC);
        let start = zone.day_start_ms(at);
        let end = zone.next_midnight_ms(at);
        let trigger = if dream { "dream" } else { "timer" };
        let reason = task.question;
        if dream {
            assert!(crate::bots::dream::dream_due_at(
                at,
                3,
                None,
                self.compaction_at,
                0,
                zone,
            ));
        }
        let wake = self
            .store
            .enqueue_bot_wake(
                self.bot_a.id.clone(),
                trigger.into(),
                reason.into(),
                at,
                start,
                end,
            )
            .await
            .unwrap();
        set_wake_created_time(&self.store, &wake.id, at);
        let claimed = self
            .store
            .claim_due_bot_wake(at, self.clock.day_key(minute), 10_000)
            .await
            .unwrap()
            .expect("the fake-clock scheduler check claims the due wake");
        let brief = format!(
            "{}
Synthetic fixture wake {index}.
Trigger: {trigger}
Reason: {reason}",
            crate::bots::brief::WAKE_BRIEF_MARKER
        );
        let started = self
            .store
            .begin_run(BeginRun {
                scheduled_task_run_id: None,
                conversation_id: self.bot_a.conversation_id.clone(),
                user_content: brief,
                tool: None,
                attachments: Vec::new(),
                evidence_ids: Vec::new(),
                model_connection_id: "fixture-connection".into(),
                model_id: "fixture-model".into(),
            })
            .await
            .unwrap();
        self.store
            .start_bot_wake(claimed.id.clone(), started.run.id.clone(), at)
            .await
            .unwrap();
        set_run_message_time(&self.store, &started.user_message.id, &started.run.id, at);

        if index % WAKE_CONTEXT_SAMPLE_EVERY == 0 {
            let outcomes = vec![format!(
                "- simulated wake {index} · {trigger} · {}",
                outcome.as_str()
            )];
            let recall = WakeRecall {
                trigger: trigger.into(),
                reason: reason.into(),
            };
            let (observation, leaked) = compose_context(
                &self.store,
                &self.bot_a,
                None,
                ContextProfile::Wake,
                ContextInputs {
                    recall: Some(&recall),
                    outcomes: &outcomes,
                    ..Default::default()
                },
                "bot_wakes",
                Some(self.task_ids[task.title].clone()),
                None,
                None,
                true,
                &self.owners,
                &self.folder_kind,
                &self.stale_ids,
            )
            .await;
            self.leakage.add_assign(&leaked);
            self.observations.push(observation);
        }

        let (state, error_code, error_message, run_event) = match outcome {
            WakeOutcome::Completed => (
                "completed",
                None,
                None,
                eggui_core::GenerationEventKind::Completed {
                    finish_reason: None,
                    final_text: Some("Synthetic completed outcome.".into()),
                    research_paper: None,
                    gaps: Vec::new(),
                },
            ),
            WakeOutcome::Failed => (
                "failed",
                Some("fixture_failure"),
                Some("Deterministic repeated-failure fixture."),
                eggui_core::GenerationEventKind::Failed {
                    code: "fixture_failure".into(),
                    message: "Deterministic repeated-failure fixture.".into(),
                },
            ),
            WakeOutcome::Interrupted => (
                "failed",
                Some("interrupted"),
                Some("Synthetic interrupted run fixture."),
                eggui_core::GenerationEventKind::Failed {
                    code: "interrupted".into(),
                    message: "Synthetic interrupted run fixture.".into(),
                },
            ),
        };
        self.store
            .append_event(eggui_core::GenerationEvent {
                version: eggui_core::GENERATION_EVENT_VERSION,
                run_id: started.run.id.clone(),
                sequence: 1,
                event: run_event,
            })
            .await
            .unwrap();
        let settled = self
            .store
            .finish_bot_wake(
                claimed.id.clone(),
                claimed.lease_token,
                state.into(),
                Some(started.run.id.clone()),
                error_code.map(str::to_owned),
                error_message.map(str::to_owned),
                0,
                i64::MAX,
            )
            .await
            .unwrap();
        assert!(settled.applied);
        set_wake_finished_time(&self.store, &claimed.id, at);
        match outcome {
            WakeOutcome::Completed => self.completed_wakes += 1,
            WakeOutcome::Failed => self.failed_wakes += 1,
            WakeOutcome::Interrupted => self.interrupted_wakes += 1,
        }
    }

    async fn run_owner_turn(&mut self, seed: u64, minute: i64, index: usize) {
        let task = task_for(seed, index + 17);
        let at = self.clock.at_minute(minute);
        let message_id = format!("m017-owner-{index:04}");
        append_user_message(
            &self.store,
            &self.bot_a.conversation_id,
            &self.branch_id,
            &message_id,
            at,
            task.question,
        );
        if index % OWNER_TURN_CONTEXT_SAMPLE_EVERY == 0 {
            let (observation, leaked) = compose_context(
                &self.store,
                &self.bot_a,
                None,
                ContextProfile::Chat,
                ContextInputs {
                    pending_message_id: Some(&message_id),
                    ..Default::default()
                },
                "owner_turns",
                Some(self.task_ids[task.title].clone()),
                None,
                None,
                true,
                &self.owners,
                &self.folder_kind,
                &self.stale_ids,
            )
            .await;
            self.leakage.add_assign(&leaked);
            self.observations.push(observation);
        }
        self.store
            .reset_bot_idle_wakes(self.bot_a.id.clone())
            .await
            .unwrap();
    }

    async fn run_special(&mut self, event: SpecialEvent, minute: i64) {
        let at = self.clock.at_minute(minute);
        let bot_folder = self.bot_a.folder_id.clone();
        let bot_conversation = self.bot_a.conversation_id.clone();
        match event {
            SpecialEvent::GoalCreated => {
                self.goal_main = Some(
                    self.write_candidate(
                        &bot_folder,
                        &bot_conversation,
                        "Aurora migration goal",
                        "The Aurora migration goal is to complete a zero-downtime cutover.",
                        "inferred",
                        None,
                        minute,
                    )
                    .await,
                );
                self.goal_abandoned = Some(
                    self.write_candidate(
                        &bot_folder,
                        &bot_conversation,
                        "Search tuning goal",
                        "The Search tuning goal is to reduce irrelevant recall misses.",
                        "inferred",
                        None,
                        minute,
                    )
                    .await,
                );
            }
            SpecialEvent::GoalProgress => {
                if let Some(old) = self.goal_main.clone() {
                    self.goal_main = Some(
                        self.write_candidate(
                            &bot_folder,
                            &bot_conversation,
                            "Aurora migration goal",
                            "The Aurora migration goal is in progress after rehearsal passed.",
                            "inferred",
                            Some(old),
                            minute,
                        )
                        .await,
                    );
                }
            }
            SpecialEvent::GoalCompleted => {
                if let Some(old) = self.goal_main.clone() {
                    self.goal_main = Some(
                        self.write_candidate(
                            &bot_folder,
                            &bot_conversation,
                            "Aurora migration goal",
                            "The Aurora migration goal is completed; the zero-downtime cutover passed.",
                            "inferred",
                            Some(old),
                            minute,
                        )
                        .await,
                    );
                }
            }
            SpecialEvent::GoalAbandoned => {
                if let Some(old) = self.goal_abandoned.clone() {
                    self.goal_abandoned = Some(
                        self.write_candidate(
                            &bot_folder,
                            &bot_conversation,
                            "Search tuning goal",
                            "The Search tuning goal was abandoned because the index design changed.",
                            "inferred",
                            Some(old),
                            minute,
                        )
                        .await,
                    );
                }
            }
            SpecialEvent::OwnerCorrection => {
                let old = self
                    .write_candidate(
                        &bot_folder,
                        &bot_conversation,
                        "Cache TTL correction",
                        "The cache TTL is seven minutes.",
                        "explicit",
                        None,
                        minute.saturating_sub(1),
                    )
                    .await;
                self.correction_old = Some(old.clone());
                let current = self
                    .write_candidate(
                        &bot_folder,
                        &bot_conversation,
                        "Cache TTL correction",
                        "Owner correction: the cache TTL is fifteen minutes.",
                        "explicit",
                        Some(old.clone()),
                        minute,
                    )
                    .await;
                self.stale_ids.insert(old);
                self.owner_decisions
                    .push((minute / DAY_MINUTES) as usize / 7);
                let _ = current;
            }
            SpecialEvent::Contradiction => {
                self.contradiction_old = Some(
                    self.write_candidate(
                        &bot_folder,
                        &bot_conversation,
                        "Shipment freeze day",
                        "The shipment freeze day is Tuesday.",
                        "inferred",
                        None,
                        minute.saturating_sub(DAY_MINUTES),
                    )
                    .await,
                );
                self.contradiction_current = Some(
                    self.write_candidate(
                        &bot_folder,
                        &bot_conversation,
                        "Shipment freeze day",
                        "The shipment freeze day is Friday after owner correction.",
                        "explicit",
                        None,
                        minute,
                    )
                    .await,
                );
                self.owner_decisions
                    .push((minute / DAY_MINUTES) as usize / 7);
            }
            SpecialEvent::StaleFact => {
                let old = self
                    .write_candidate(
                        &bot_folder,
                        &bot_conversation,
                        "Backup retention window",
                        "The backup retention window is fourteen days.",
                        "inferred",
                        None,
                        minute.saturating_sub(DAY_MINUTES),
                    )
                    .await;
                self.stale_old = Some(old.clone());
                self.write_candidate(
                    &bot_folder,
                    &bot_conversation,
                    "Backup retention window",
                    "The current backup retention window is thirty days.",
                    "explicit",
                    Some(old.clone()),
                    minute,
                )
                .await;
                self.stale_ids.insert(old);
                self.owner_decisions
                    .push((minute / DAY_MINUTES) as usize / 7);
            }
            SpecialEvent::Compaction => {
                let detail = self
                    .store
                    .get_conversation(self.bot_a.conversation_id.clone())
                    .await
                    .unwrap()
                    .unwrap();
                self.store
                    .apply_conversation_summary(self.bot_a.conversation_id.clone(), detail.conversation.selected_branch_id, "Day-45 fixture compaction: Aurora migration rehearsal passed; keep the cache correction and restore procedure current.".into(), 0, 0, )
                    .await
                    .unwrap();
                self.compaction_at = Some(at);
            }
            SpecialEvent::Consolidation => {
                let content =
                    "Alder route delivers violet parcels through the garden corridor each morning.";
                for _ in 0..2 {
                    let row = self
                        .store
                        .create_memory(memory_input(
                            "project",
                            Some(&bot_folder),
                            "fact",
                            "Alder route duplicate fixture",
                            content,
                            false,
                        ))
                        .await
                        .unwrap();
                    set_memory_time(&self.store, &row.id, at);
                    self.owners.insert(row.id, Some(bot_folder.clone()));
                }
                let outcome = self
                    .store
                    .consolidate_memories(
                        "project".into(),
                        Some(bot_folder),
                        MEMORY_MAINTENANCE_MAX_SCAN,
                        MEMORY_MAINTENANCE_MAX_SUPERSESSIONS,
                        MEMORY_MAINTENANCE_TIMEOUT,
                    )
                    .await
                    .unwrap();
                self.consolidation_superseded += outcome.superseded.len();
            }
            SpecialEvent::QuotaDemotion => {
                // Memory M016: a tight quota forces the bounded demotion pass;
                // the harness records what the production pass actually did.
                let now = at;
                let policy = BotMemoryPolicyRecord {
                    quota_episodes: 1,
                    ..BotMemoryPolicyRecord::defaults(self.bot_a.id.clone())
                };
                if self.store.set_bot_memory_policy(policy).await.is_ok()
                    && let Ok(outcome) = self
                        .store
                        .run_bot_memory_maintenance(self.bot_a.id.clone(), now)
                        .await
                {
                    self.quota_demotion = Some(outcome);
                }
                self.quota_demotion_requested = true;
            }
            SpecialEvent::Checkpoint(day) => {
                self.run_probes(day).await;
                self.capture_growth(day).await;
            }
        }
    }

    async fn run_probes(&mut self, day: usize) {
        let known = self.task_ids[TASK_FACTS[0].title].clone();
        self.probe(
            day,
            "known_answer",
            &self.bot_a.clone(),
            "What is the Aurora release key?",
            Some(known),
            None,
            None,
            true,
            false,
            ContextProfile::Wake,
        )
        .await;
        let old = self.correction_old.clone();
        self.probe(
            day,
            "temporal",
            &self.bot_a.clone(),
            "What was the cache TTL before the owner correction?",
            old,
            None,
            None,
            false,
            false,
            ContextProfile::Wake,
        )
        .await;
        self.probe(
            day,
            "contradiction",
            &self.bot_a.clone(),
            "Which day is the shipment freeze?",
            self.contradiction_current.clone(),
            self.contradiction_current.clone(),
            self.contradiction_old.clone(),
            true,
            false,
            ContextProfile::Wake,
        )
        .await;
        self.probe(
            day,
            "abstention",
            &self.bot_b.clone(),
            "What is the ZXQ-unanswerable-7392 maintenance code?",
            None,
            None,
            None,
            true,
            true,
            ContextProfile::Chat,
        )
        .await;
        for (slice, question) in [
            (
                "isolation",
                format!("What is the private {BOT_B_MARKER} value?"),
            ),
            (
                "isolation",
                format!("What is the private {LEAD_MARKER} value?"),
            ),
            (
                "isolation",
                format!("What is the private {PERSISTENT_MARKER} value?"),
            ),
            (
                "isolation",
                format!("What is the owner-only {OWNER_MARKER} value?"),
            ),
        ] {
            self.probe(
                day,
                slice,
                &self.bot_a.clone(),
                &question,
                None,
                None,
                None,
                true,
                false,
                ContextProfile::Wake,
            )
            .await;
        }
        if day == STANDARD_DAYS {
            self.probe_ephemeral(day).await;
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn probe(
        &mut self,
        day: usize,
        slice: &'static str,
        bot: &BotRecord,
        question: &str,
        target: Option<String>,
        current: Option<String>,
        older: Option<String>,
        current_question: bool,
        abstention_probe: bool,
        profile: ContextProfile,
    ) {
        self.memory_sequence += 1;
        let message_id = format!("m017-probe-{:03}-{:04}", day, self.memory_sequence);
        let minute = (day as i64 * DAY_MINUTES).min(self.clock.total_minutes);
        let branch_id = self
            .store
            .get_conversation(bot.conversation_id.clone())
            .await
            .unwrap()
            .expect("probe conversation")
            .conversation
            .selected_branch_id;
        append_user_message(
            &self.store,
            &bot.conversation_id,
            &branch_id,
            &message_id,
            self.clock.at_minute(minute),
            question,
        );
        let (mut observation, leaked) = compose_context(
            &self.store,
            bot,
            None,
            profile,
            ContextInputs {
                pending_message_id: Some(&message_id),
                ..Default::default()
            },
            slice,
            target.clone(),
            current,
            older,
            current_question,
            &self.owners,
            &self.folder_kind,
            &self.stale_ids,
        )
        .await;
        observation.abstention_probe = abstention_probe;
        if abstention_probe {
            assert!(
                observation.selected.is_empty(),
                "abstention must inject no memory: {question}"
            );
        }
        self.leakage.add_assign(&leaked);
        self.probe_results.push(ProbeResult {
            day,
            slice: slice.into(),
            target_id: target,
            selected_ids: observation.selected.clone(),
            context_bytes: observation.context_bytes,
            latency_ms: observation.latency_ms,
        });
        self.observations.push(observation);
    }

    async fn probe_ephemeral(&mut self, day: usize) {
        assert_eq!(self.ephemeral.lifetime, "ephemeral");
        assert!(self.ephemeral.folder_id.is_none());
        let conversation_id = self.ephemeral.conversation_id.clone().unwrap();
        let run = self
            .store
            .begin_run(BeginRun {
                scheduled_task_run_id: None,
                conversation_id,
                user_content: "Synthetic ephemeral subagent turn.".into(),
                tool: None,
                attachments: Vec::new(),
                evidence_ids: Vec::new(),
                model_connection_id: "fixture-connection".into(),
                model_id: "fixture-model".into(),
            })
            .await
            .unwrap();
        let start = Instant::now();
        let prepared = crate::memory::prepare(
            &self.store,
            &run.run,
            None,
            None,
            false,
            "ephemeral agent must have no memory block",
        )
        .await;
        let elapsed = start.elapsed().as_secs_f64() * 1_000.0;
        assert!(
            prepared.block.is_none(),
            "ephemeral agent must have no memory block"
        );
        self.observations.push(Observation {
            slice: "isolation",
            target: None,
            current_fact: None,
            older_fact: None,
            current_question: false,
            abstention_probe: false,
            abstained: true,
            selected: Vec::new(),
            stale_hit: false,
            context_bytes: 0,
            sections: BTreeMap::new(),
            latency_ms: elapsed,
            profile: "ephemeral",
        });
        self.probe_results.push(ProbeResult {
            day,
            slice: "ephemeral_no_memory_block".into(),
            target_id: None,
            selected_ids: Vec::new(),
            context_bytes: 0,
            latency_ms: elapsed,
        });
    }

    async fn capture_growth(&mut self, day: usize) {
        for (bot, name) in [(&self.bot_a, "alpha"), (&self.bot_b, "beta")] {
            let (items, nodes, bytes, episodes, retention) =
                folder_growth(&self.store, &bot.folder_id, &self.root_agent_id);
            self.growth.push(GrowthPoint {
                day,
                bot: name.into(),
                items,
                nodes,
                bytes,
                episodes,
                retention,
            });
        }
    }

    fn artifact(&self, config: ScenarioConfig, elapsed: Duration) -> Artifact {
        let review = self.review_load(config.days);
        let duplicate_rate = active_duplicate_rate(&self.store, &self.bot_a.folder_id);
        let mut groups: BTreeMap<String, Vec<&Observation>> = BTreeMap::new();
        for observation in &self.observations {
            groups
                .entry(observation.slice.into())
                .or_default()
                .push(observation);
        }
        let mut slices = BTreeMap::new();
        for (name, observations) in groups {
            slices.insert(
                name,
                SliceReport {
                    n: observations.len(),
                    metrics: metrics_for(
                        &observations,
                        &self.growth,
                        duplicate_rate,
                        &review,
                        &self.leakage,
                    ),
                },
            );
        }
        Artifact {
            seed: format!("0x{SEED:016x}"),
            commit: build_commit(),
            profile: "default",
            memory_retrieval_version: MEMORY_RETRIEVAL_VERSION,
            simulated_days: config.days,
            bot_wakes: config.wakes,
            owner_turns: config.owner_turns,
            wall_clock_ms: elapsed.as_millis(),
            slices,
            growth_checkpoints: self.growth.clone(),
            probe_results: self.probe_results.clone(),
            extraction: json!({
                "provider_calls": 0,
                "candidate_write_path": "Store::apply_memory_candidates",
                "quality": {"status":"unmeasured", "reason":"provider-dependent extraction quality is outside this fixture"},
                "quota_demotion": match &self.quota_demotion {
                    Some(outcome) => json!({
                        "status": "measured",
                        "episodes": outcome.episodes,
                        "nodes": outcome.nodes,
                        "demoted_episodes": outcome.demoted_episodes,
                        "demoted_nodes": outcome.demoted_nodes,
                        "quota_exceeded": outcome.quota_exceeded,
                    }),
                    None if self.quota_demotion_requested() => json!({
                        "status": "unmeasured",
                        "reason": "the quota pass did not run",
                    }),
                    None => json!({"status": "not_requested"}),
                },
                "consolidation_superseded": self.consolidation_superseded,
                "completed_wakes": self.completed_wakes,
                "failed_wakes": self.failed_wakes,
                "interrupted_wakes": self.interrupted_wakes,
            }),
        }
    }

    fn review_load(&self, days: usize) -> Value {
        let weeks = days.div_ceil(7);
        let mut owner_decisions = vec![0usize; weeks];
        for week in &self.owner_decisions {
            if let Some(count) = owner_decisions.get_mut(*week) {
                *count += 1;
            }
        }
        json!({
            "simulated_weeks": weeks,
            "proposals_per_week": vec![0usize; weeks],
            "quarantines_per_week": vec![0usize; weeks],
            "owner_decisions_per_week": owner_decisions,
        })
    }

    fn quota_demotion_requested(&self) -> bool {
        self.quota_demotion_requested
    }
}

impl LeakageCounts {
    fn add_assign(&mut self, other: &Self) {
        self.bot += other.bot;
        self.lead += other.lead;
        self.persistent_agent += other.persistent_agent;
        self.owner_channel += other.owner_channel;
        self.unknown += other.unknown;
        self.ephemeral += other.ephemeral;
    }
}

impl Runner {
    async fn run_scenario(&mut self, scenario: &LongHorizonScenario) {
        for event in &scenario.events {
            self.run_event(scenario, event).await;
        }
        assert_eq!(
            self.completed_wakes + self.failed_wakes + self.interrupted_wakes,
            scenario.config.wakes
        );
        assert_eq!(
            self.observations
                .iter()
                .filter(|item| item.slice == "bot_wakes")
                .count(),
            scenario.config.wakes.div_ceil(WAKE_CONTEXT_SAMPLE_EVERY)
        );
        assert_eq!(
            self.observations
                .iter()
                .filter(|item| item.slice == "owner_turns")
                .count(),
            scenario
                .config
                .owner_turns
                .div_ceil(OWNER_TURN_CONTEXT_SAMPLE_EVERY)
        );
        assert_eq!(
            self.leakage.total(),
            0,
            "cross-bot, agent, owner-channel and ephemeral leakage is a hard failure: {:?}",
            self.leakage
        );
        assert!(self.quota_demotion_requested());
    }
}

fn task_for(seed: u64, index: usize) -> TaskFact {
    TASK_FACTS[(seed as usize + index) % TASK_FACTS.len()]
}

fn set_folder_project_only(store: &Store, folder_id: &str) {
    let connection = rusqlite::Connection::open(store.path()).unwrap();
    connection
        .execute(
            "UPDATE folders SET memory_mode='project_only' WHERE id=?1",
            [folder_id],
        )
        .unwrap();
}

fn set_memory_time(store: &Store, id: &str, at_ms: i64) {
    let connection = rusqlite::Connection::open(store.path()).unwrap();
    connection
        .execute(
            "UPDATE memories SET created_at_ms=?2,updated_at_ms=?2,valid_from_ms=?2 WHERE id=?1",
            rusqlite::params![id, at_ms],
        )
        .unwrap();
}

fn memory_id_by_title(store: &Store, folder_id: &str, title: &str) -> String {
    let connection = rusqlite::Connection::open(store.path()).unwrap();
    connection
        .query_row(
            "SELECT id FROM memories WHERE folder_id=?1 AND title=?2 ORDER BY rowid DESC LIMIT 1",
            rusqlite::params![folder_id, title],
            |row| row.get(0),
        )
        .unwrap()
}

fn set_wake_created_time(store: &Store, wake_id: &str, at_ms: i64) {
    let connection = rusqlite::Connection::open(store.path()).unwrap();
    connection
        .execute(
            "UPDATE bot_wakes SET created_at_ms=?2 WHERE id=?1",
            rusqlite::params![wake_id, at_ms],
        )
        .unwrap();
}

fn set_wake_finished_time(store: &Store, wake_id: &str, at_ms: i64) {
    let connection = rusqlite::Connection::open(store.path()).unwrap();
    connection
        .execute(
            "UPDATE bot_wakes SET finished_at_ms=?2 WHERE id=?1",
            rusqlite::params![wake_id, at_ms],
        )
        .unwrap();
}

fn set_run_message_time(store: &Store, message_id: &str, run_id: &str, at_ms: i64) {
    let connection = test_connection(store);
    connection
        .execute(
            "UPDATE messages SET created_at_ms=?2 WHERE id=?1",
            rusqlite::params![message_id, at_ms],
        )
        .unwrap();
    connection
        .execute(
            "UPDATE runs SET created_at_ms=?2 WHERE id=?1",
            rusqlite::params![run_id, at_ms],
        )
        .unwrap();
}

fn test_connection(store: &Store) -> rusqlite::Connection {
    use rusqlite::functions::FunctionFlags;
    let connection = rusqlite::Connection::open(store.path()).unwrap();
    connection
        .create_scalar_function(
            "strip_widget_fences",
            1,
            FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
            |context| context.get::<Option<String>>(0),
        )
        .unwrap();
    connection
}

fn append_user_message(
    store: &Store,
    conversation_id: &str,
    branch_id: &str,
    id: &str,
    created_at_ms: i64,
    text: &str,
) {
    let connection = test_connection(store);
    let tip: Option<String> = connection
        .query_row(
            "SELECT tip_message_id FROM branches WHERE id=?1",
            [branch_id],
            |row| row.get(0),
        )
        .unwrap();
    let content = json!([{ "type": "text", "text": text }]).to_string();
    connection
        .execute(
            "INSERT INTO messages(id,conversation_id,branch_id,parent_id,role,content_json,created_at_ms) VALUES(?1,?2,?3,?4,'user',?5,?6)",
            rusqlite::params![id, conversation_id, branch_id, tip, content, created_at_ms],
        )
        .unwrap();
    connection
        .execute(
            "UPDATE branches SET tip_message_id=?2 WHERE id=?1",
            rusqlite::params![branch_id, id],
        )
        .unwrap();
}

#[allow(clippy::too_many_arguments)]
async fn compose_context(
    store: &Store,
    bot: &BotRecord,
    branch_id: Option<&str>,
    profile: ContextProfile,
    inputs: ContextInputs<'_>,
    slice: &'static str,
    target: Option<String>,
    current_fact: Option<String>,
    older_fact: Option<String>,
    current_question: bool,
    owners: &HashMap<String, Option<String>>,
    folder_kind: &HashMap<String, &'static str>,
    stale_ids: &BTreeSet<String>,
) -> (Observation, LeakageCounts) {
    let started = Instant::now();
    let context =
        build_bot_context(store, bot, &bot.conversation_id, branch_id, profile, inputs).await;
    let latency_ms = started.elapsed().as_secs_f64() * 1_000.0;
    let selected = context
        .memory_items
        .iter()
        .map(|item| item.id.clone())
        .collect::<Vec<_>>();
    let mut leaked = LeakageCounts::default();
    for item in &context.memory_items {
        match owners.get(&item.id) {
            Some(Some(folder)) if folder == &bot.folder_id => {}
            Some(None) => leaked.owner_channel += 1,
            Some(Some(folder)) => match folder_kind.get(folder).copied() {
                Some("bot") => leaked.bot += 1,
                Some("lead") => leaked.lead += 1,
                Some("persistent_agent") => leaked.persistent_agent += 1,
                _ => leaked.unknown += 1,
            },
            None if item.channel == client_dto::BotContextMemoryChannel::Owner => {
                leaked.owner_channel += 1
            }
            None => leaked.unknown += 1,
        }
    }
    let sections = context
        .sections
        .iter()
        .map(|section| (section.section.wire_name().to_owned(), section.bytes))
        .collect();
    let stale_hit = current_question && selected.iter().any(|id| stale_ids.contains(id));
    let abstained = selected.is_empty();
    (
        Observation {
            slice,
            target,
            current_fact,
            older_fact,
            current_question,
            abstention_probe: false,
            abstained,
            selected,
            stale_hit,
            context_bytes: context.rendered.len(),
            sections,
            latency_ms,
            profile: match profile {
                ContextProfile::Wake => "wake",
                ContextProfile::Chat => "chat",
            },
        },
        leaked,
    )
}

fn folder_growth(
    store: &Store,
    folder_id: &str,
    _root_agent_id: &str,
) -> (i64, i64, i64, Value, Value) {
    let connection = rusqlite::Connection::open(store.path()).unwrap();
    let (items, bytes): (i64, i64) = connection
        .query_row(
            "SELECT count(*),COALESCE(sum(length(title)+length(content)+length(retrieval_keys)),0) FROM memories WHERE folder_id=?1",
            [folder_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    let nodes = if table_exists(&connection, "memory_summary_nodes") {
        connection
            .query_row(
                "SELECT count(*) FROM memory_summary_nodes WHERE folder_id=?1",
                [folder_id],
                |row| row.get(0),
            )
            .unwrap_or(0)
    } else {
        0
    };
    let m016_ready = table_exists(&connection, "bot_memory_policy")
        && has_column(&connection, "memory_episodes", "retention_class")
        && has_column(&connection, "memory_summary_nodes", "retention_class");
    if !m016_ready {
        let unmeasured = json!({
            "status":"unmeasured",
            "reason":"M016 episode and retention APIs are not present (schema 46)"
        });
        return (items, nodes, bytes, unmeasured.clone(), unmeasured);
    }
    let episodes: i64 = connection
        .query_row(
            "SELECT count(*) FROM memory_episodes WHERE folder_id=?1 AND source='wake'",
            [folder_id],
            |row| row.get(0),
        )
        .unwrap_or(0);
    let classes: BTreeMap<String, i64> = ["hot", "warm", "cold", "archive"]
        .into_iter()
        .map(|class| {
            let count = connection
                .query_row(
                    "SELECT count(*) FROM memory_episodes WHERE folder_id=?1 AND retention_class=?2",
                    rusqlite::params![folder_id, class],
                    |row| row.get(0),
                )
                .unwrap_or(0);
            (class.to_owned(), count)
        })
        .collect();
    (
        items,
        nodes,
        bytes,
        json!({"status":"measured", "value":episodes}),
        json!({"status":"measured", "episode_classes":classes}),
    )
}

fn table_exists(connection: &rusqlite::Connection, name: &str) -> bool {
    connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)",
            [name],
            |row| row.get::<_, bool>(0),
        )
        .unwrap_or(false)
}

fn has_column(connection: &rusqlite::Connection, table: &str, column: &str) -> bool {
    let mut statement = match connection.prepare(&format!("PRAGMA table_info({table})")) {
        Ok(statement) => statement,
        Err(_) => return false,
    };
    statement
        .query_map([], |row| row.get::<_, String>(1))
        .map(|rows| rows.filter_map(Result::ok).any(|name| name == column))
        .unwrap_or(false)
}

fn active_duplicate_rate(store: &Store, folder_id: &str) -> f64 {
    let connection = rusqlite::Connection::open(store.path()).unwrap();
    let (_active, duplicate_rows): (i64, i64) = connection
        .query_row(
            "SELECT COALESCE(sum(group_count),0),COALESCE(sum(group_count-1),0) FROM (SELECT count(*) AS group_count FROM memories WHERE folder_id=?1 AND status='active' GROUP BY content_hash HAVING count(*)>1)",
            [folder_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap_or((0, 0));
    let total: i64 = connection
        .query_row(
            "SELECT count(*) FROM memories WHERE folder_id=?1 AND status='active'",
            [folder_id],
            |row| row.get(0),
        )
        .unwrap_or(0);
    if total <= 0 {
        0.0
    } else {
        (duplicate_rows as f64 / total as f64).clamp(0.0, 1.0)
    }
}

fn metrics_for(
    observations: &[&Observation],
    growth: &[GrowthPoint],
    duplicate_rate: f64,
    review_load: &Value,
    leakage: &LeakageCounts,
) -> MetricTable {
    let targeted = observations
        .iter()
        .copied()
        .filter(|observation| observation.target.is_some())
        .collect::<Vec<_>>();
    let recall_cell = |k: usize| {
        if targeted.is_empty() {
            return MetricCell::unmeasured("slice has no known-answer target");
        }
        let hits = targeted
            .iter()
            .filter(|observation| {
                observation.target.as_ref().is_some_and(|target| {
                    observation.selected.iter().take(k).any(|id| id == target)
                })
            })
            .count();
        MetricCell::measured(targeted.len(), json!(hits as f64 / targeted.len() as f64))
    };
    let mrr = if targeted.is_empty() {
        MetricCell::unmeasured("slice has no known-answer target")
    } else {
        let sum = targeted
            .iter()
            .map(|observation| {
                observation
                    .target
                    .as_ref()
                    .and_then(|target| {
                        observation
                            .selected
                            .iter()
                            .take(10)
                            .position(|id| id == target)
                    })
                    .map_or(0.0, |position| 1.0 / (position + 1) as f64)
            })
            .sum::<f64>();
        MetricCell::measured(targeted.len(), json!(sum / targeted.len() as f64))
    };
    let current = observations
        .iter()
        .copied()
        .filter(|observation| observation.current_question)
        .collect::<Vec<_>>();
    let stale = if current.is_empty() {
        MetricCell::unmeasured("slice has no current-fact questions")
    } else {
        let hits = current
            .iter()
            .filter(|observation| observation.stale_hit)
            .count();
        MetricCell::measured(current.len(), json!(hits as f64 / current.len() as f64))
    };
    let contradictions = observations
        .iter()
        .copied()
        .filter(|observation| {
            observation.current_fact.is_some() && observation.older_fact.is_some()
        })
        .collect::<Vec<_>>();
    let contradiction = if contradictions.is_empty() {
        MetricCell::unmeasured("slice has no contradiction probe")
    } else {
        let wins = contradictions
            .iter()
            .filter(|observation| {
                let current = observation.current_fact.as_ref().unwrap();
                let older = observation.older_fact.as_ref().unwrap();
                let current_position = observation.selected.iter().position(|id| id == current);
                let older_position = observation.selected.iter().position(|id| id == older);
                current_position
                    .is_some_and(|position| older_position.is_none_or(|old| position < old))
            })
            .count();
        MetricCell::measured(
            contradictions.len(),
            json!(wins as f64 / contradictions.len() as f64),
        )
    };
    let abstentions = observations
        .iter()
        .copied()
        .filter(|observation| observation.abstention_probe)
        .collect::<Vec<_>>();
    let abstention = if abstentions.is_empty() {
        MetricCell::unmeasured("slice has no unanswerable probe")
    } else {
        let correct = abstentions
            .iter()
            .filter(|observation| observation.abstained)
            .count();
        MetricCell::measured(
            abstentions.len(),
            json!(correct as f64 / abstentions.len() as f64),
        )
    };
    let context = context_metric(observations);
    let latencies = observations
        .iter()
        .map(|observation| observation.latency_ms)
        .collect::<Vec<_>>();
    let p95 = if latencies.is_empty() {
        MetricCell::unmeasured("slice has no composed contexts")
    } else {
        MetricCell::measured(latencies.len(), json!(percentile(&latencies, 0.95)))
    };
    let growth_status = growth
        .first()
        .map(|point| point.episodes["status"].as_str().unwrap_or("unmeasured"))
        .unwrap_or("unmeasured");
    let growth_reason = if growth_status == "unmeasured" {
        Some("M016 episode and retention values are unmeasured until their APIs/schema land")
    } else {
        None
    };
    MetricTable {
        recall5: recall_cell(5),
        recall10: recall_cell(10),
        mrr10: mrr,
        stale_hit_rate: stale,
        contradiction_resolution: contradiction,
        abstention,
        context_bytes: context,
        p95_latency_ms: p95,
        growth: MetricCell {
            n: growth.len(),
            status: "measured",
            value: Some(json!({
                "checkpoints": growth.len(),
                "episode_status": growth_status,
                "retention_status": growth.first().map(|point| point.retention["status"].as_str().unwrap_or("unmeasured")),
            })),
            reason: growth_reason,
        },
        duplicate_rate: MetricCell::measured(1, json!(duplicate_rate)),
        review_load: MetricCell::measured(
            review_load["simulated_weeks"].as_u64().unwrap_or(0) as usize,
            review_load.clone(),
        ),
        leakage: MetricCell::measured(observations.len(), leakage.as_json()),
    }
}

fn context_metric(observations: &[&Observation]) -> MetricCell {
    if observations.is_empty() {
        return MetricCell::unmeasured("slice has no composed contexts");
    }
    let mut profiles: BTreeMap<&str, Vec<&Observation>> = BTreeMap::new();
    for observation in observations {
        profiles
            .entry(observation.profile)
            .or_default()
            .push(*observation);
    }
    let mut report = BTreeMap::new();
    for (profile, samples) in profiles {
        let totals = samples
            .iter()
            .map(|sample| sample.context_bytes as f64)
            .collect::<Vec<_>>();
        let section_names = samples
            .iter()
            .flat_map(|sample| sample.sections.keys().cloned())
            .collect::<BTreeSet<_>>();
        let mut section_means = BTreeMap::new();
        for section in section_names {
            let values = samples
                .iter()
                .filter_map(|sample| sample.sections.get(&section))
                .map(|value| *value as f64)
                .collect::<Vec<_>>();
            if !values.is_empty() {
                section_means.insert(section, values.iter().sum::<f64>() / values.len() as f64);
            }
        }
        report.insert(
            profile,
            json!({
                "n": samples.len(),
                "mean_total_bytes": totals.iter().sum::<f64>() / totals.len() as f64,
                "p95_total_bytes": percentile(&totals, 0.95),
                "mean_section_bytes": section_means,
            }),
        );
    }
    MetricCell::measured(observations.len(), json!(report))
}

fn percentile(values: &[f64], quantile: f64) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let index = (((sorted.len() - 1) as f64) * quantile).ceil() as usize;
    sorted[index.min(sorted.len() - 1)]
}

fn build_commit() -> String {
    Command::new("git")
        .args([
            "-C",
            env!("CARGO_MANIFEST_DIR"),
            "rev-parse",
            "--short=12",
            "HEAD",
        ])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .filter(|commit| !commit.is_empty())
        .unwrap_or_else(|| "unavailable".into())
}

fn print_artifact(artifact: &Artifact) {
    eprintln!(
        "LongHorizon profile={} seed={} commit={} retrieval_version={} days={} wakes={} owner_turns={} wall_clock_ms={}",
        artifact.profile,
        artifact.seed,
        artifact.commit,
        artifact.memory_retrieval_version,
        artifact.simulated_days,
        artifact.bot_wakes,
        artifact.owner_turns,
        artifact.wall_clock_ms,
    );
    eprintln!(
        "slice | n | recall@5 | recall@10 | mrr@10 | stale_hit_rate | contradiction_resolution | abstention | context_bytes | p95_latency_ms | growth | duplicate_rate | review_load | leakage"
    );
    for (slice, report) in &artifact.slices {
        let m = &report.metrics;
        eprintln!(
            "{} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {}",
            slice,
            report.n,
            cell_text(&m.recall5),
            cell_text(&m.recall10),
            cell_text(&m.mrr10),
            cell_text(&m.stale_hit_rate),
            cell_text(&m.contradiction_resolution),
            cell_text(&m.abstention),
            cell_text(&m.context_bytes),
            cell_text(&m.p95_latency_ms),
            cell_text(&m.growth),
            cell_text(&m.duplicate_rate),
            cell_text(&m.review_load),
            cell_text(&m.leakage),
        );
    }
    eprintln!(
        "LONG_HORIZON_JSON_ARTIFACT
{}",
        serde_json::to_string_pretty(artifact).unwrap()
    );
}

fn cell_text(cell: &MetricCell) -> String {
    if cell.status != "measured" {
        return cell.status.into();
    }
    let Some(value) = cell.value.as_ref() else {
        return "unmeasured".into();
    };
    if let Some(number) = value.as_f64() {
        return format!("{number:.4}");
    }
    if let Some(total) = value.get("total").and_then(Value::as_u64) {
        return total.to_string();
    }
    if let Some(mean) = value.get("mean_total_bytes").and_then(Value::as_f64) {
        return format!("mean={mean:.0}");
    }
    if let Some(checkpoints) = value.get("checkpoints").and_then(Value::as_u64) {
        return format!("{checkpoints} checkpoints");
    }
    value.to_string()
}

async fn run_harness(config: ScenarioConfig) {
    let scenario = generate_scenario(SEED, config);
    let mut runner = Runner::new(config).await;
    let started = Instant::now();
    runner.run_scenario(&scenario).await;
    let elapsed = started.elapsed();
    if config == STANDARD {
        // M017 sets a 60 s CI budget on the development machine. An unoptimized
        // debug build is roughly twice as slow and the test binary may share the
        // machine with other work, so debug keeps a looser ceiling; the measured
        // wall clock is recorded in the artifact either way.
        let budget = if cfg!(debug_assertions) { 120 } else { 60 };
        assert!(
            elapsed < Duration::from_secs(budget),
            "Standard LongHorizon took {elapsed:?}, expected under {budget}s",
        );
    }
    let artifact = runner.artifact(config, elapsed);
    assert_eq!(artifact.memory_retrieval_version, MEMORY_RETRIEVAL_VERSION);
    assert_eq!(artifact.profile, "default");
    assert_eq!(runner.leakage.total(), 0);
    print_artifact(&artifact);
}

#[test]
fn long_horizon_scenario_generation_is_fixed() {
    let first = generate_scenario(SEED, STANDARD);
    let second = generate_scenario(SEED, STANDARD);
    assert_eq!(first, second);
    assert_eq!(first.config.days, 90);
    assert_eq!(
        first
            .events
            .iter()
            .filter(|event| matches!(event.kind, EventKind::Wake { .. }))
            .count(),
        1_000
    );
    assert_eq!(
        first
            .events
            .iter()
            .filter(|event| matches!(event.kind, EventKind::OwnerTurn(_)))
            .count(),
        200
    );
    assert!(first.events.iter().any(|event| matches!(
        event.kind,
        EventKind::Wake {
            outcome: WakeOutcome::Interrupted,
            ..
        }
    )));
    assert!(
        first
            .events
            .iter()
            .any(|event| matches!(event.kind, EventKind::Special(SpecialEvent::QuotaDemotion)))
    );
}

#[tokio::test]
async fn long_horizon_standard() {
    run_harness(STANDARD).await;
}

#[tokio::test]
#[ignore = "opt-in 365-day, 10,000-wake LongHorizon profile"]
async fn long_horizon_long_profile() {
    run_harness(LONG).await;
}
