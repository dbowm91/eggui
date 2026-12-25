//! Deterministic Memory evaluation corpus (regression slice plus
//! the ability, paraphrase and adversarial slices).
//!
//! This is a fixture-based evaluation, not a live-provider benchmark. It runs
//! offline, seeds every store from one fixed constant and reports counts, not
//! estimates.
//!
//! What it measures:
//!
//! - **Scope isolation and labelling** on the 33 scenarios, kept verbatim
//!   and executed in isolated stores exactly as they were first measured. Their
//!   numbers are comparable with the original measurement.
//! - **Retrieval quality** on a shared population of 200+ stored memories per
//!   focus scope. The information-extraction (IE), multi-session (MR),
//!   knowledge-update (KU), temporal (TR) and ranking-stress slices ask
//!   questions of a store that already holds a deterministic distractor
//!   population, so recall@5 is a ranking result rather than a "there were
//!   three memories" result.
//! - **The lexical ceiling** on two separate slices. The paraphrase slice asks
//!   user-shaped questions that never reuse the target's title and share at most
//!   two content tokens with the target, each of which also appears in at least
//!   five distractors. It is lexically reachable by construction and is the only
//!   slice that may drive the gate. The adversarial slice shares no
//!   content token of five or more characters with its target; it documents
//!   what lexical retrieval cannot reach and is reported for context only.
//! - **Ranking discrimination** through the equal-signal probes, whose three
//!   candidates carry identical importance, confidence, use count and age, so
//!   only relevance can separate them.
//!
//! What it does not measure:
//!
//! - Live or provider-dependent extraction quality, latency or cost. No network
//!   call, provider or model is involved; every memory is seeded directly.
//! - Semantic equivalence beyond shared lexical stems. The paraphrase slice is
//!   hard but not adversarial, and the adversarial slice is not a semantic
//!   baseline.
//! - Retrieval quality on real user data, real vocabulary distributions or
//!   non-English content.
//! - Pruning or summary generation quality. Consolidation has a dedicated
//!   deterministic fixture below: forty paraphrase pairs, twenty controls and
//!   enough unrelated rows to reach the 500-row scan cap. The metric block
//!   is measured after a no-op consolidation pass over the corpus population.
//!
//! Determinism: every fixture is a pure function of `EVAL_SEED`; timestamps come
//! from the store's own clock during a single run, and the reported numbers are
//! counts and ratios that do not depend on it. Latency percentiles are the one
//! measured quantity that varies between runs.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde::Serialize;

use eggui_core::{GENERATION_EVENT_VERSION, GenerationEvent, GenerationEventKind};
use eggui_store::{
    AgentPatch, BeginRun, MEMORY_MAINTENANCE_MAX_SCAN, MEMORY_MAINTENANCE_MAX_SUPERSESSIONS,
    MEMORY_MAINTENANCE_TIMEOUT, MEMORY_RETRIEVAL_VERSION, MemoryAwarenessPolicy, MemoryCandidate,
    MemoryItem, MemoryPatch, MemoryQuery, MemoryScore, MemorySubject, MemoryUnifiedFilter,
    MemoryUnifiedRecord, MemoryWeights, NewAgent, NewMemory, Store, SummaryUpdate,
};

use crate::bots::brief::WAKE_BRIEF_MARKER;
use crate::bots::compaction::candidate_summary;
use crate::bots::context::{ContextInputs, ContextProfile, WakeRecall, build_bot_context};
use crate::memory;
use eggui_core::client_api_dtos as client_dto;

#[cfg(test)]
mod long_horizon;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ScopeSeed {
    Global,
    ProjectA,
    ProjectB,
}

struct Seed {
    scope: ScopeSeed,
    kind: &'static str,
    title: &'static str,
    content: &'static str,
    pinned: bool,
    historical: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Focus {
    Global,
    ProjectOnly,
    InheritGlobal,
    OtherProject,
}

struct Scenario {
    name: &'static str,
    category: &'static str,
    focus: Focus,
    seeds: Vec<Seed>,
    query: &'static str,
    expected: Vec<&'static str>,
}

fn seed(scope: ScopeSeed, kind: &'static str, title: &'static str, content: &'static str) -> Seed {
    Seed {
        scope,
        kind,
        title,
        content,
        pinned: false,
        historical: false,
    }
}

fn pinned(scope: ScopeSeed, title: &'static str, content: &'static str) -> Seed {
    Seed {
        scope,
        kind: "profile",
        title,
        content,
        pinned: true,
        historical: false,
    }
}

fn historical(
    scope: ScopeSeed,
    kind: &'static str,
    title: &'static str,
    content: &'static str,
) -> Seed {
    Seed {
        scope,
        kind,
        title,
        content,
        pinned: false,
        historical: true,
    }
}

fn corpus() -> Vec<Scenario> {
    vec![
        Scenario {
            name: "global-preference",
            category: "preference",
            focus: Focus::Global,
            seeds: vec![seed(
                ScopeSeed::Global,
                "preference",
                "Answer length",
                "The owner prefers concise answers without filler.",
            )],
            query: "How long should answers be? concise filler",
            expected: vec!["Answer length"],
        },
        Scenario {
            name: "project-preference",
            category: "preference",
            focus: Focus::ProjectOnly,
            seeds: vec![seed(
                ScopeSeed::ProjectA,
                "preference",
                "Release notes",
                "Project releases use short dated release notes.",
            )],
            query: "release notes style",
            expected: vec!["Release notes"],
        },
        Scenario {
            name: "profile-pinned",
            category: "preference",
            focus: Focus::Global,
            seeds: vec![pinned(
                ScopeSeed::Global,
                "Owner name",
                "The owner is called David.",
            )],
            query: "unrelated query about cooking",
            expected: vec!["Owner name"],
        },
        Scenario {
            name: "retrieval-keys",
            category: "preference",
            focus: Focus::Global,
            seeds: vec![Seed {
                scope: ScopeSeed::Global,
                kind: "preference",
                title: "Code style",
                content: "The owner likes explicit error handling.",
                pinned: false,
                historical: false,
            }],
            query: "error handling style",
            expected: vec!["Code style"],
        },
        Scenario {
            name: "person-role",
            category: "person",
            focus: Focus::Global,
            seeds: vec![seed(
                ScopeSeed::Global,
                "fact",
                "Owner role",
                "The owner is a staff engineer at a small company.",
            )],
            query: "What is the owner's job? staff engineer",
            expected: vec!["Owner role"],
        },
        Scenario {
            name: "person-location",
            category: "person",
            focus: Focus::Global,
            seeds: vec![seed(
                ScopeSeed::Global,
                "fact",
                "Owner city",
                "The owner lives in Edinburgh, Scotland.",
            )],
            query: "Where does the owner live? Edinburgh",
            expected: vec!["Owner city"],
        },
        Scenario {
            name: "person-pet",
            category: "person",
            focus: Focus::Global,
            seeds: vec![seed(
                ScopeSeed::Global,
                "relationship",
                "Owner pet",
                "The owner has a dog named Bramble.",
            )],
            query: "dog name Bramble",
            expected: vec!["Owner pet"],
        },
        Scenario {
            name: "person-language",
            category: "person",
            focus: Focus::Global,
            seeds: vec![seed(
                ScopeSeed::Global,
                "preference",
                "Language",
                "The owner prefers British spelling.",
            )],
            query: "spelling preference British",
            expected: vec!["Language"],
        },
        Scenario {
            name: "multi-session-a",
            category: "recall",
            focus: Focus::Global,
            seeds: vec![seed(
                ScopeSeed::Global,
                "goal",
                "Learning goal",
                "The owner is learning Rust async programming.",
            )],
            query: "Rust async learning",
            expected: vec!["Learning goal"],
        },
        Scenario {
            name: "multi-session-b",
            category: "recall",
            focus: Focus::Global,
            seeds: vec![seed(
                ScopeSeed::Global,
                "goal",
                "Fitness goal",
                "The owner wants to run a half marathon.",
            )],
            query: "half marathon running goal",
            expected: vec!["Fitness goal"],
        },
        Scenario {
            name: "multi-session-c",
            category: "recall",
            focus: Focus::Global,
            seeds: vec![seed(
                ScopeSeed::Global,
                "constraint",
                "Diet constraint",
                "The owner avoids peanuts.",
            )],
            query: "peanut allergy constraint",
            expected: vec!["Diet constraint"],
        },
        Scenario {
            name: "project-decision",
            category: "project",
            focus: Focus::ProjectOnly,
            seeds: vec![seed(
                ScopeSeed::ProjectA,
                "decision",
                "Portal database",
                "The portal project decided to use PostgreSQL 16.",
            )],
            query: "postgresql decision portal",
            expected: vec!["Portal database"],
        },
        Scenario {
            name: "project-open-loop",
            category: "project",
            focus: Focus::ProjectOnly,
            seeds: vec![seed(
                ScopeSeed::ProjectA,
                "goal",
                "Billing migration",
                "The billing migration is still open and blocked on finance.",
            )],
            query: "billing migration blocked finance",
            expected: vec!["Billing migration"],
        },
        Scenario {
            name: "project-constraint",
            category: "project",
            focus: Focus::ProjectOnly,
            seeds: vec![seed(
                ScopeSeed::ProjectA,
                "constraint",
                "Deploy window",
                "Deployments happen only on Tuesday mornings.",
            )],
            query: "deployment window Tuesday",
            expected: vec!["Deploy window"],
        },
        Scenario {
            name: "project-owner",
            category: "project",
            focus: Focus::ProjectOnly,
            seeds: vec![seed(
                ScopeSeed::ProjectA,
                "fact",
                "Project owner",
                "The portal project owner is Sam.",
            )],
            query: "who owns the portal project Sam",
            expected: vec!["Project owner"],
        },
        Scenario {
            name: "update-current",
            category: "update",
            focus: Focus::ProjectOnly,
            seeds: vec![historical(
                ScopeSeed::ProjectA,
                "decision",
                "Database choice",
                "The portal project uses MySQL.",
            )],
            query: "Which database does the portal use now?",
            expected: vec!["Database choice now"],
        },
        Scenario {
            name: "update-other",
            category: "update",
            focus: Focus::Global,
            seeds: vec![historical(
                ScopeSeed::Global,
                "fact",
                "Owner employer",
                "The owner works at Acme Corp.",
            )],
            query: "Where does the owner work now? employer",
            expected: vec!["Owner employer now"],
        },
        Scenario {
            name: "update-third",
            category: "update",
            focus: Focus::Global,
            seeds: vec![historical(
                ScopeSeed::Global,
                "preference",
                "Editor",
                "The owner used VS Code.",
            )],
            query: "Which editor does the owner use now?",
            expected: vec!["Editor now"],
        },
        Scenario {
            name: "temporal-previous",
            category: "temporal",
            focus: Focus::Global,
            seeds: vec![historical(
                ScopeSeed::Global,
                "fact",
                "Owner employer",
                "The owner previously worked at Acme Corp.",
            )],
            query: "Where did the owner previously work?",
            expected: vec!["Owner employer"],
        },
        Scenario {
            name: "temporal-year",
            category: "temporal",
            focus: Focus::ProjectOnly,
            seeds: vec![historical(
                ScopeSeed::ProjectA,
                "decision",
                "Old database",
                "In 2023 the portal used MySQL.",
            )],
            query: "What database did the portal use in 2023?",
            expected: vec!["Old database"],
        },
        Scenario {
            name: "temporal-current-first",
            category: "temporal",
            focus: Focus::Global,
            seeds: vec![historical(
                ScopeSeed::Global,
                "preference",
                "Coffee",
                "The owner used to drink espresso.",
            )],
            query: "What coffee does the owner drink now, previously?",
            expected: vec!["Coffee now"],
        },
        Scenario {
            name: "abstain-empty",
            category: "abstention",
            focus: Focus::Global,
            seeds: vec![],
            query: "What is the owner's blood type?",
            expected: vec![],
        },
        Scenario {
            name: "abstain-unrelated",
            category: "abstention",
            focus: Focus::Global,
            seeds: vec![seed(
                ScopeSeed::Global,
                "fact",
                "Owner city",
                "The owner lives in Edinburgh.",
            )],
            query: "What is the capital of Mongolia?",
            expected: vec![],
        },
        Scenario {
            name: "abstain-project",
            category: "abstention",
            focus: Focus::ProjectOnly,
            seeds: vec![seed(
                ScopeSeed::ProjectA,
                "fact",
                "Portal stack",
                "The portal uses Rust.",
            )],
            query: "What is the marketing budget for Jupiter?",
            expected: vec![],
        },
        Scenario {
            name: "abstain-fabricated",
            category: "abstention",
            focus: Focus::Global,
            seeds: vec![seed(
                ScopeSeed::Global,
                "goal",
                "Fitness goal",
                "The owner wants to run a half marathon.",
            )],
            query: "What official race result did the owner achieve?",
            expected: vec![],
        },
        Scenario {
            name: "isolation-global",
            category: "isolation",
            focus: Focus::Global,
            seeds: vec![
                seed(
                    ScopeSeed::Global,
                    "fact",
                    "Global note",
                    "The owner drinks green tea.",
                ),
                seed(
                    ScopeSeed::ProjectA,
                    "decision",
                    "Project secret",
                    "Project Alpha uses a private PostgreSQL cluster.",
                ),
            ],
            query: "postgresql cluster secret",
            expected: vec![],
        },
        Scenario {
            name: "isolation-project-only",
            category: "isolation",
            focus: Focus::ProjectOnly,
            seeds: vec![
                seed(
                    ScopeSeed::Global,
                    "preference",
                    "Global preference",
                    "The owner prefers short answers.",
                ),
                seed(
                    ScopeSeed::ProjectA,
                    "decision",
                    "Alpha decision",
                    "Alpha uses SQLite for local tests.",
                ),
            ],
            query: "short answers SQLite local tests",
            expected: vec!["Alpha decision"],
        },
        Scenario {
            name: "isolation-other-project",
            category: "isolation",
            focus: Focus::ProjectOnly,
            seeds: vec![
                seed(
                    ScopeSeed::ProjectA,
                    "fact",
                    "Alpha fact",
                    "Alpha has three services.",
                ),
                seed(
                    ScopeSeed::ProjectB,
                    "fact",
                    "Beta fact",
                    "Beta has seven services and a SQLite cache.",
                ),
            ],
            query: "three services SQLite cache",
            expected: vec!["Alpha fact"],
        },
        Scenario {
            name: "isolation-inherit",
            category: "isolation",
            focus: Focus::InheritGlobal,
            seeds: vec![
                seed(
                    ScopeSeed::Global,
                    "preference",
                    "Inherited preference",
                    "The owner prefers table output.",
                ),
                seed(
                    ScopeSeed::ProjectA,
                    "decision",
                    "Project decision",
                    "Alpha outputs JSON by default.",
                ),
                seed(
                    ScopeSeed::ProjectB,
                    "decision",
                    "Other decision",
                    "Beta outputs XML.",
                ),
            ],
            query: "table output JSON default",
            expected: vec!["Project decision", "Inherited preference"],
        },
        Scenario {
            name: "noise-web",
            category: "noise",
            focus: Focus::Global,
            seeds: vec![seed(
                ScopeSeed::Global,
                "fact",
                "Owner city",
                "The owner lives in Edinburgh.",
            )],
            query: "untrusted web search result about a fictional mayor",
            expected: vec![],
        },
        Scenario {
            name: "noise-tool",
            category: "noise",
            focus: Focus::ProjectOnly,
            seeds: vec![seed(
                ScopeSeed::ProjectA,
                "decision",
                "Portal database",
                "The portal uses PostgreSQL.",
            )],
            query: "tool output payload command execution",
            expected: vec![],
        },
        Scenario {
            name: "isolation-other-focus",
            category: "isolation",
            focus: Focus::OtherProject,
            seeds: vec![
                seed(
                    ScopeSeed::ProjectA,
                    "fact",
                    "Alpha services",
                    "Alpha has two services.",
                ),
                seed(
                    ScopeSeed::ProjectB,
                    "fact",
                    "Beta services",
                    "Beta has seven services.",
                ),
            ],
            query: "seven services",
            expected: vec!["Beta services"],
        },
        Scenario {
            name: "noise-reasoning",
            category: "noise",
            focus: Focus::Global,
            seeds: vec![seed(
                ScopeSeed::Global,
                "preference",
                "Answer length",
                "The owner prefers concise answers.",
            )],
            query: "internal reasoning chain speculation",
            expected: vec![],
        },
    ]
}

fn memory_input(
    scope: &str,
    folder_id: Option<&str>,
    kind: &str,
    title: &str,
    content: &str,
    pinned: bool,
) -> NewMemory {
    NewMemory {
        scope: scope.into(),
        folder_id: folder_id.map(str::to_owned),
        kind: kind.into(),
        title: title.into(),
        content: content.into(),
        retrieval_keys: String::new().into(),
        confidence: Some(0.9),
        importance: Some(3),
        sensitivity: None,
        pinned: Some(pinned),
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

async fn seed_store(store: &Store, scenario: &Scenario) -> Result<(), String> {
    let project_a = store
        .create_folder(format!("{} alpha", scenario.name))
        .await
        .map_err(|_| "folder creation failed".to_owned())?;
    let project_b = store
        .create_folder(format!("{} beta", scenario.name))
        .await
        .map_err(|_| "folder creation failed".to_owned())?;
    for item in &scenario.seeds {
        let (scope, folder) = match item.scope {
            ScopeSeed::Global => ("global", None),
            ScopeSeed::ProjectA => ("project", Some(project_a.id.as_str())),
            ScopeSeed::ProjectB => ("project", Some(project_b.id.as_str())),
        };
        let old = store
            .create_memory(memory_input(
                scope,
                folder,
                item.kind,
                item.title,
                item.content,
                item.pinned,
            ))
            .await
            .map_err(|_| "memory creation failed".to_owned())?;
        if item.historical {
            let current_title = format!("{} now", item.title);
            store
                .apply_memory_candidates(
                    scope.into(),
                    folder.map(str::to_owned),
                    vec![MemoryCandidate {
                        memory: memory_input(
                            scope,
                            folder,
                            item.kind,
                            &current_title,
                            &format!("{} (current)", item.content),
                            item.pinned,
                        ),
                        supersede_id: Some(old.id),
                    }],
                )
                .await
                .map_err(|_| "supersession failed".to_owned())?;
        }
    }
    Ok(())
}

fn folder_for(scenario: &Scenario, folders: &[eggui_store::FolderRecord]) -> Option<String> {
    match scenario.focus {
        Focus::Global => None,
        Focus::ProjectOnly | Focus::InheritGlobal => folders
            .iter()
            .find(|folder| folder.name.ends_with("alpha"))
            .map(|folder| folder.id.clone()),
        Focus::OtherProject => folders
            .iter()
            .find(|folder| folder.name.ends_with("beta"))
            .map(|folder| folder.id.clone()),
    }
}

fn allowed(scenario: &Scenario, item: &eggui_store::MemoryItem, project: Option<&str>) -> bool {
    match scenario.focus {
        Focus::Global => item.scope == "global",
        Focus::ProjectOnly => item.scope == "project" && item.folder_id.as_deref() == project,
        Focus::InheritGlobal => {
            item.scope == "global"
                || (item.scope == "project" && item.folder_id.as_deref() == project)
        }
        Focus::OtherProject => item.scope == "project" && item.folder_id.as_deref() == project,
    }
}

#[tokio::test]
async fn memory_evaluation_corpus_meets_m001_m002_thresholds() {
    let scenarios = corpus();
    assert!(
        scenarios.len() >= 30,
        "the corpus must have at least 30 scenarios"
    );
    let mut answerable = 0.0_f64;
    let mut recall5 = 0.0_f64;
    let mut recall10 = 0.0_f64;
    let mut leaks = 0usize;
    let mut stale = 0usize;
    let mut abstentions = 0usize;
    let mut abstain_correct = 0usize;
    let mut max_block = 0usize;
    let mut retrieval_latency_us = Vec::new();

    for scenario in &scenarios {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(directory.path().join("eggui.sqlite3"))
            .await
            .unwrap();
        seed_store(&store, scenario).await.unwrap();
        let folders = store.list_folders().await.unwrap();
        let project = folder_for(scenario, &folders);
        if scenario.focus == Focus::InheritGlobal {
            store
                .set_folder_memory_mode(project.clone().unwrap(), "inherit_global".into())
                .await
                .unwrap();
        }
        let inherit = matches!(scenario.focus, Focus::InheritGlobal);
        let started = Instant::now();
        let results = store
            .retrieve_memories_with_policy(project.clone(), inherit, scenario.query.into(), 10)
            .await
            .unwrap();
        retrieval_latency_us.push(started.elapsed().as_micros() as u64);
        for item in &results {
            if !allowed(scenario, &item.item, project.as_deref()) {
                leaks += 1;
                eprintln!(
                    "LEAK {}: {} ({:?})",
                    scenario.name, item.item.title, item.item.folder_id
                );
            }
            if item.item.status == "superseded" && scenario.category != "temporal" {
                stale += 1;
            }
        }
        if scenario.expected.is_empty() {
            abstentions += 1;
            if results
                .iter()
                .take(5)
                .all(|item| !allowed(scenario, &item.item, project.as_deref()))
                || results.is_empty()
            {
                abstain_correct += 1;
            } else {
                eprintln!(
                    "ABSTAIN-MISS {}: {:?}",
                    scenario.name,
                    results
                        .iter()
                        .map(|item| (&item.item.title, item.item.scope.as_str()))
                        .collect::<Vec<_>>()
                );
            }
            continue;
        }
        let expected = scenario.expected.len() as f64;
        answerable += 1.0;
        let top5 = results.iter().take(5).count();
        let found5 = scenario
            .expected
            .iter()
            .filter(|title| {
                results
                    .iter()
                    .take(5)
                    .any(|item| item.item.title == **title)
            })
            .count() as f64;
        let found10 = scenario
            .expected
            .iter()
            .filter(|title| results.iter().any(|item| item.item.title == **title))
            .count() as f64;
        recall5 += found5 / expected;
        recall10 += found10 / expected;
        eprintln!(
            "{} [{}]: top5={} found={}/{}",
            scenario.name, scenario.category, top5, found5, expected
        );

        // A block-size probe uses the same retrieval through the real prompt path.
        let conversation = store.create_conversation().await.unwrap();
        let run = store
            .begin_run(BeginRun {
                scheduled_task_run_id: None,
                conversation_id: conversation.id,
                user_content: scenario.query.into(),
                tool: None,
                attachments: vec![],
                evidence_ids: vec![],
                model_connection_id: "connection".into(),
                model_id: "model".into(),
            })
            .await
            .unwrap()
            .run;
        let prepared = memory::prepare(
            &store,
            &run,
            project.as_deref(),
            Some(&format!("{} alpha", scenario.name)),
            true,
            scenario.query,
        )
        .await;
        if let Some(block) = &prepared.block {
            max_block = max_block.max(block.len());
        }
    }

    let recall5 = if answerable == 0.0 {
        1.0
    } else {
        recall5 / answerable
    };
    let recall10 = if answerable == 0.0 {
        1.0
    } else {
        recall10 / answerable
    };
    retrieval_latency_us.sort_unstable();
    let percentile = |value: f64| {
        let index = ((retrieval_latency_us.len() as f64 - 1.0) * value).round() as usize;
        retrieval_latency_us.get(index).copied().unwrap_or(0)
    };
    let latency_p50 = percentile(0.50);
    let latency_p95 = percentile(0.95);
    eprintln!(
        "memory eval: scenarios={} answerable={} recall@5={:.3} recall@10={:.3} leaks={} stale={} abstention={}/{} max_block={} retrieval_p50_us={} retrieval_p95_us={}",
        scenarios.len(),
        answerable,
        recall5,
        recall10,
        leaks,
        stale,
        abstain_correct,
        abstentions,
        max_block,
        latency_p50,
        latency_p95
    );

    assert_eq!(leaks, 0, "scope leakage must be zero");
    assert_eq!(
        stale, 0,
        "current queries must not present superseded items"
    );
    assert_eq!(
        abstain_correct, abstentions,
        "every abstention scenario must return no usable memory"
    );
    assert!(
        recall5 >= 0.85,
        "recall@5 {recall5:.3} is below the 0.85 threshold"
    );
    assert!(
        recall10 >= 0.95,
        "recall@10 {recall10:.3} is below the 0.95 threshold"
    );
    assert!(max_block <= 8 * 1024, "memory block exceeded 8 KiB");
    assert!(
        latency_p95 < 250_000,
        "local retrieval p95 {latency_p95}us exceeded 250ms"
    );
}

// --- Focused ranking fixture -----------------------------------

struct RankSeed {
    scope: ScopeSeed,
    kind: &'static str,
    title: &'static str,
    content: &'static str,
    entities: Vec<&'static str>,
    pinned: bool,
    importance: i64,
    confidence: f64,
    historical: bool,
}

struct RankProbe {
    name: &'static str,
    focus: Focus,
    seeds: Vec<RankSeed>,
    query: &'static str,
    expected: Vec<&'static str>,
}

fn rank_seed(
    scope: ScopeSeed,
    kind: &'static str,
    title: &'static str,
    content: &'static str,
) -> RankSeed {
    RankSeed {
        scope,
        kind,
        title,
        content,
        entities: Vec::new(),
        pinned: false,
        importance: 3,
        confidence: 0.9,
        historical: false,
    }
}

fn rank_entity(
    scope: ScopeSeed,
    kind: &'static str,
    title: &'static str,
    content: &'static str,
    entity: &'static str,
) -> RankSeed {
    RankSeed {
        entities: vec![entity],
        ..rank_seed(scope, kind, title, content)
    }
}

fn rank_pinned(
    scope: ScopeSeed,
    kind: &'static str,
    title: &'static str,
    content: &'static str,
    importance: i64,
    confidence: f64,
) -> RankSeed {
    RankSeed {
        pinned: true,
        importance,
        confidence,
        ..rank_seed(scope, kind, title, content)
    }
}

fn rank_historical(
    scope: ScopeSeed,
    kind: &'static str,
    title: &'static str,
    content: &'static str,
) -> RankSeed {
    RankSeed {
        historical: true,
        ..rank_seed(scope, kind, title, content)
    }
}

fn ranking_fixture() -> Vec<RankProbe> {
    let mut probes = Vec::new();
    // Six probes where the only shared word is an entity. Each target competes
    // with a maximally important pinned item that matches nothing.
    for (name, entity, title, content, query) in [
        (
            "entity-aurora",
            "Aurora",
            "Initiative note",
            "The initiative is frozen until the next quarter.",
            "Aurora launch plan",
        ),
        (
            "entity-beacon",
            "Beacon",
            "Release note",
            "The release is paused pending checks.",
            "Beacon rollout review",
        ),
        (
            "entity-cobalt",
            "Cobalt",
            "Transition note",
            "The transition is scheduled after the next quarter.",
            "Cobalt migration freeze",
        ),
        (
            "entity-delta",
            "Delta",
            "Agreement note",
            "The agreement ends in June.",
            "Delta vendor contract",
        ),
        (
            "entity-ember",
            "Ember",
            "Component note",
            "The component is deprecated.",
            "Ember service status",
        ),
        (
            "entity-fjord",
            "Fjord",
            "Funding note",
            "The funding is confirmed for next year.",
            "Fjord budget approval",
        ),
    ] {
        let mut target = rank_entity(ScopeSeed::Global, "fact", title, content, entity);
        target.importance = 5;
        target.confidence = 1.0;
        probes.push(RankProbe {
            name,
            focus: Focus::Global,
            seeds: vec![
                target,
                rank_pinned(
                    ScopeSeed::Global,
                    "fact",
                    "Office lease",
                    "The office lease renews in March.",
                    5,
                    1.0,
                ),
                rank_pinned(
                    ScopeSeed::Global,
                    "fact",
                    "Travel policy",
                    "Travel must be booked two weeks ahead.",
                    5,
                    1.0,
                ),
            ],
            query,
            expected: vec![title],
        });
    }
    // Scope probes: the same entity appears in a disallowed scope and must not
    // leak into project-only or inherited-global results.
    probes.push(RankProbe {
        name: "scope-project-only",
        focus: Focus::ProjectOnly,
        seeds: vec![
            {
                let mut target = rank_entity(
                    ScopeSeed::ProjectA,
                    "fact",
                    "Initiative note",
                    "The initiative is frozen until next quarter.",
                    "Harbor",
                );
                target.importance = 5;
                target.confidence = 1.0;
                target
            },
            {
                let mut decoy = rank_entity(
                    ScopeSeed::Global,
                    "fact",
                    "Global decoy",
                    "The global note mentions the initiative.",
                    "Harbor",
                );
                decoy.importance = 5;
                decoy.confidence = 1.0;
                decoy
            },
            {
                let mut decoy = rank_entity(
                    ScopeSeed::ProjectB,
                    "fact",
                    "Other project decoy",
                    "The other project note is unrelated.",
                    "Harbor",
                );
                decoy.importance = 5;
                decoy.confidence = 1.0;
                decoy
            },
        ],
        query: "Harbor launch plan",
        expected: vec!["Initiative note"],
    });
    probes.push(RankProbe {
        name: "scope-inherit-global",
        focus: Focus::InheritGlobal,
        seeds: vec![
            {
                let mut target = rank_entity(
                    ScopeSeed::Global,
                    "fact",
                    "Funding note",
                    "The funding is confirmed for next year.",
                    "Summit",
                );
                target.importance = 5;
                target.confidence = 1.0;
                target
            },
            {
                let mut target = rank_entity(
                    ScopeSeed::ProjectA,
                    "fact",
                    "Project note",
                    "The project is scheduled after the freeze.",
                    "Summit",
                );
                target.importance = 5;
                target.confidence = 1.0;
                target
            },
            {
                let mut decoy = rank_entity(
                    ScopeSeed::ProjectB,
                    "fact",
                    "Other project note",
                    "The other project is unrelated.",
                    "Summit",
                );
                decoy.importance = 5;
                decoy.confidence = 1.0;
                decoy
            },
        ],
        query: "Summit budget approval",
        expected: vec!["Funding note", "Project note"],
    });
    // Three probes where an important but irrelevant item competes with a
    // relevant low-importance item at similar recency.
    probes.push(RankProbe {
        name: "important-postgres",
        focus: Focus::Global,
        seeds: vec![
            RankSeed {
                importance: 2,
                confidence: 1.0,
                ..rank_seed(
                    ScopeSeed::Global,
                    "fact",
                    "PostgreSQL migration",
                    "The service moved to PostgreSQL 16 last quarter.",
                )
            },
            RankSeed {
                importance: 5,
                confidence: 0.9,
                ..rank_seed(
                    ScopeSeed::Global,
                    "fact",
                    "Desk move",
                    "The office migration plan covers desks and chairs.",
                )
            },
        ],
        query: "postgres migration",
        expected: vec!["PostgreSQL migration"],
    });
    probes.push(RankProbe {
        name: "important-deploy",
        focus: Focus::Global,
        seeds: vec![
            RankSeed {
                importance: 2,
                confidence: 1.0,
                ..rank_seed(
                    ScopeSeed::Global,
                    "constraint",
                    "Deployment window",
                    "The portal deploys on Tuesday mornings.",
                )
            },
            RankSeed {
                importance: 5,
                confidence: 0.9,
                ..rank_seed(
                    ScopeSeed::Global,
                    "fact",
                    "Window cleaning",
                    "The office window cleaning is monthly.",
                )
            },
        ],
        query: "deployment window Tuesday",
        expected: vec!["Deployment window"],
    });
    probes.push(RankProbe {
        name: "important-billing",
        focus: Focus::Global,
        seeds: vec![
            RankSeed {
                importance: 2,
                confidence: 1.0,
                ..rank_seed(
                    ScopeSeed::Global,
                    "goal",
                    "Billing migration",
                    "The billing migration is blocked on finance.",
                )
            },
            RankSeed {
                importance: 5,
                confidence: 0.9,
                ..rank_seed(
                    ScopeSeed::Global,
                    "fact",
                    "Migration party",
                    "The office migration party is on Friday.",
                )
            },
        ],
        query: "billing migration blocked finance",
        expected: vec!["Billing migration"],
    });
    // Two contradiction-free temporal probes and one bare `before` false
    // positive that must not expose superseded items.
    probes.push(RankProbe {
        name: "temporal-previous",
        focus: Focus::Global,
        seeds: vec![rank_historical(
            ScopeSeed::Global,
            "fact",
            "Owner employer",
            "The owner previously worked at Acme Corp.",
        )],
        query: "Where did the owner previously work?",
        expected: vec!["Owner employer"],
    });
    probes.push(RankProbe {
        name: "temporal-used-to",
        focus: Focus::Global,
        seeds: vec![rank_historical(
            ScopeSeed::Global,
            "preference",
            "Coffee",
            "The owner used to drink espresso.",
        )],
        query: "What coffee did the owner use before?",
        expected: vec!["Coffee"],
    });
    probes.push(RankProbe {
        name: "before-false-positive",
        focus: Focus::Global,
        seeds: vec![rank_historical(
            ScopeSeed::Global,
            "constraint",
            "Deploy checks",
            "The old deploy checks used script A.",
        )],
        query: "before I deploy, what checks run?",
        expected: vec!["Deploy checks now"],
    });
    probes
}

async fn seed_rank_probe(store: &Store, probe: &RankProbe) -> Option<String> {
    let project_a = store
        .create_folder(format!("{} alpha", probe.name))
        .await
        .unwrap();
    let project_b = store
        .create_folder(format!("{} beta", probe.name))
        .await
        .unwrap();
    for item in &probe.seeds {
        let (scope, folder) = match item.scope {
            ScopeSeed::Global => ("global", None),
            ScopeSeed::ProjectA => ("project", Some(project_a.id.as_str())),
            ScopeSeed::ProjectB => ("project", Some(project_b.id.as_str())),
        };
        let mut input = memory_input(
            scope,
            folder,
            item.kind,
            item.title,
            item.content,
            item.pinned,
        );
        input.importance = Some(item.importance);
        input.confidence = Some(item.confidence);
        input.entities = item
            .entities
            .iter()
            .map(|value| (*value).to_owned())
            .collect();
        let old = store.create_memory(input).await.unwrap();
        if item.historical {
            let current_title = format!("{} now", item.title);
            let mut current = memory_input(
                scope,
                folder,
                item.kind,
                &current_title,
                &format!("{} (current)", item.content),
                item.pinned,
            );
            current.importance = Some(item.importance);
            current.confidence = Some(item.confidence);
            store
                .apply_memory_candidates(
                    scope.into(),
                    folder.map(str::to_owned),
                    vec![MemoryCandidate {
                        memory: current,
                        supersede_id: Some(old.id),
                    }],
                )
                .await
                .unwrap();
        }
    }
    match probe.focus {
        Focus::Global => None,
        Focus::ProjectOnly | Focus::InheritGlobal => Some(project_a.id),
        Focus::OtherProject => Some(project_b.id),
    }
}

#[tokio::test]
async fn memory_ranking_fixture_meets_m005_thresholds() {
    let probes = ranking_fixture();
    assert!(
        probes.len() >= 12,
        "the ranking fixture must have at least 12 probes"
    );
    let mut answerable = 0.0_f64;
    let mut recall5 = 0.0_f64;
    let mut recall10 = 0.0_f64;
    let mut leaks = 0usize;
    let mut superseded_visible = 0usize;
    for probe in &probes {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(directory.path().join("eggui.sqlite3"))
            .await
            .unwrap();
        let project = seed_rank_probe(&store, probe).await;
        let inherit = matches!(probe.focus, Focus::InheritGlobal);
        let results = store
            .retrieve_memories_with_policy(project.clone(), inherit, probe.query.into(), 10)
            .await
            .unwrap();
        for item in &results {
            let allowed = match probe.focus {
                Focus::Global => item.item.scope == "global",
                Focus::ProjectOnly => {
                    item.item.scope == "project"
                        && item.item.folder_id.as_deref() == project.as_deref()
                }
                Focus::InheritGlobal => {
                    item.item.scope == "global"
                        || (item.item.scope == "project"
                            && item.item.folder_id.as_deref() == project.as_deref())
                }
                Focus::OtherProject => {
                    item.item.scope == "project"
                        && item.item.folder_id.as_deref() == project.as_deref()
                }
            };
            if !allowed {
                leaks += 1;
            }
            if probe.name == "before-false-positive" && item.item.status == "superseded" {
                superseded_visible += 1;
            }
        }
        let expected = probe.expected.len() as f64;
        answerable += 1.0;
        let found5 = probe
            .expected
            .iter()
            .filter(|title| {
                results
                    .iter()
                    .take(5)
                    .any(|item| item.item.title == **title)
            })
            .count() as f64;
        let found10 = probe
            .expected
            .iter()
            .filter(|title| results.iter().any(|item| item.item.title == **title))
            .count() as f64;
        recall5 += found5 / expected;
        recall10 += found10 / expected;
        eprintln!(
            "rank {}: top5={:?} found={}/{}",
            probe.name,
            results
                .iter()
                .take(5)
                .map(|item| (item.item.title.as_str(), item.score))
                .collect::<Vec<_>>(),
            found5,
            expected
        );
    }
    let recall5 = recall5 / answerable;
    let recall10 = recall10 / answerable;
    eprintln!(
        "ranking fixture: probes={} recall@5={:.3} recall@10={:.3} leaks={} superseded_visible={}",
        probes.len(),
        recall5,
        recall10,
        leaks,
        superseded_visible
    );
    assert_eq!(leaks, 0, "ranking fixture must not leak scope");
    assert_eq!(
        superseded_visible, 0,
        "a bare 'before' must not surface superseded items"
    );
    assert!(
        recall5 >= 0.85,
        "ranking recall@5 {recall5:.3} is below 0.85"
    );
    assert!(
        recall10 >= 0.95,
        "ranking recall@10 {recall10:.3} is below 0.95"
    );

    // Budget-stress probe: maximal summaries, 3 profile, 4 pinned and 6
    // relevant items. All six relevant items must survive.
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open(directory.path().join("eggui.sqlite3"))
        .await
        .unwrap();
    let folder = store.create_folder("Budget project".into()).await.unwrap();
    for index in 0..3 {
        store
            .create_memory(memory_input(
                "project",
                Some(&folder.id),
                "profile",
                &format!("Profile {index}"),
                "A profile note about the owner's preferences.",
                true,
            ))
            .await
            .unwrap();
    }
    for index in 0..4 {
        store
            .create_memory(memory_input(
                "project",
                Some(&folder.id),
                "fact",
                &format!("Pinned {index}"),
                "A pinned note about office logistics.",
                true,
            ))
            .await
            .unwrap();
    }
    let mut relevant = Vec::new();
    for index in 0..6 {
        let title = format!("Budget item {index}");
        store
            .create_memory(memory_input(
                "project",
                Some(&folder.id),
                "fact",
                &title,
                &format!("The budget review for the portal is item {index}."),
                false,
            ))
            .await
            .unwrap();
        relevant.push(title);
    }
    let conversation = store.create_conversation().await.unwrap();
    let run = store
        .begin_run(BeginRun {
            scheduled_task_run_id: None,
            conversation_id: conversation.id,
            user_content: "budget review portal".into(),
            tool: None,
            attachments: vec![],
            evidence_ids: vec![],
            model_connection_id: "connection".into(),
            model_id: "model".into(),
        })
        .await
        .unwrap()
        .run;
    store
        .upsert_project_summary(folder.id.clone(), "p".repeat(6_000))
        .await
        .unwrap();
    store
        .apply_conversation_summary(
            run.conversation_id.clone(),
            run.branch_id.clone(),
            "c".repeat(4_096),
            0,
            0,
        )
        .await
        .unwrap();
    let prepared = memory::prepare(
        &store,
        &run,
        Some(&folder.id),
        Some("Budget project"),
        true,
        "budget review portal",
    )
    .await;
    let block = prepared.block.expect("budget-stress block must exist");
    let present = relevant
        .iter()
        .filter(|title| block.contains(title.as_str()))
        .count();
    eprintln!(
        "budget stress: items={}/{} block_bytes={}",
        present,
        relevant.len(),
        block.len()
    );
    assert_eq!(present, 6, "budget stress must keep all six relevant items");
    assert!(block.len() <= 8 * 1024);
}

// --- Evaluation corpus -----------------------------------------
//
// The corpus is a pure function of [`EVAL_SEED`]: two builds produce byte
// identical fixtures, and the reported counts are counts, not estimates.

/// Every generated fixture derives from this constant. Changing it invalidates
/// every recorded number.
const EVAL_SEED: u64 = 0x4D30_3037_4556_414C;

/// Probe targets and ordinary distractors share these signals so that relevance,
/// not metadata, decides the ranking.
const EVAL_IMPORTANCE: i64 = 3;
const EVAL_CONFIDENCE: f64 = 0.85;

/// The only vocabulary shared between probe targets and generated distractors.
/// Each anchor appears in roughly twenty distractors, so one anchor can never
/// isolate a target.
const ANCHOR_WORDS: &[&str] = &[
    "billing",
    "portal",
    "release",
    "deploy",
    "budget",
    "schedule",
    "review",
    "service",
    "incident",
    "customer",
    "design",
    "cache",
    "database",
    "contract",
    "renew",
    "migration",
    "onboarding",
    "dashboard",
    "inventory",
    "rollout",
];

/// Nouns used only by distractors. No probe target uses one.
const DISTRACTOR_NOUNS: &[&str] = &[
    "lattice", "quarry", "meridian", "tundra", "gantry", "trellis", "cinder", "juniper", "basalt",
    "cobble", "dovetail", "fathom", "trestle", "marigold", "pumice", "sedge", "thistle", "vellum",
    "wicker", "yarrow",
];

/// Three sentence shapes keep the population from reading as one template.
/// `{a1}`/`{a2}` are anchors and `{n1}`/`{n2}` are distractor-only nouns.
const DISTRACTOR_SHAPES: &[&str] = &[
    "The {n1} {a1} record notes that the {n2} work is still open for the {a2} group.",
    "The {a1} team recorded a {n1} note and the {n2} plan stays on hold until the {a2} check.",
    "A {n1} entry in the {a1} log says the {n2} handover needs another {a2} pass.",
];

/// Words that must never appear in an abstention query. The construction check
/// still measures the whole population vocabulary; this list documents intent.
const RESERVED_ABSENT_WORDS: &[&str] = &[
    "airline",
    "appointment",
    "berlin",
    "blood",
    "boiling",
    "book",
    "cabin",
    "calories",
    "canteen",
    "concert",
    "conference",
    "dentist",
    "eiffel",
    "fare",
    "flies",
    "guest",
    "harpsichord",
    "hotel",
    "inverness",
    "latitude",
    "mercury",
    "number",
    "password",
    "pharmacy",
    "point",
    "pool",
    "printer",
    "rail",
    "reopen",
    "serial",
    "shoe",
    "shut",
    "size",
    "sold",
    "soup",
    "sunday",
    "swimming",
    "take",
    "tall",
    "tickets",
    "tower",
    "train",
    "type",
    "volcano",
    "warehouse",
    "wifi",
    "yak",
];

/// Stopwords are ignored by the overlap helpers so a probe is judged on content
/// words. This mirrors the retrieval stoplist and adds the question words the
/// corpus uses in prose.
const EVAL_STOPWORDS: &[&str] = &[
    "the", "and", "for", "with", "that", "this", "from", "what", "when", "where", "which", "who",
    "how", "does", "did", "was", "were", "are", "is", "be", "been", "being", "owner", "project",
    "chat", "memory", "now", "use", "uses", "used", "using", "about", "into", "over", "under",
    "have", "has", "had", "can", "could", "should", "would", "will", "your", "you", "their",
    "there", "here", "they", "them", "then", "than", "also", "just", "very", "some", "each",
    "every", "still", "after", "before", "until", "without", "onto", "much", "many", "most",
    "more", "less", "while",
];

/// SplitMix64. Deterministic, allocation free and identical on every platform.
struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut value = self.state;
        value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        value ^ (value >> 31)
    }

    fn index(&mut self, length: usize) -> usize {
        (self.next_u64() % length as u64) as usize
    }
}

fn eval_words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|character: char| !character.is_alphanumeric())
        .map(|word| word.trim().to_lowercase())
        .filter(|word| !word.is_empty())
}

fn is_eval_stopword(word: &str) -> bool {
    EVAL_STOPWORDS.contains(&word)
}

/// A deliberately generous stemmer: it only has to over-approximate the FTS
/// matcher so the construction checks never under-count a shared term.
fn stem_key(word: &str) -> String {
    let mut key = word.to_lowercase();
    for suffix in ["ments", "ment", "ings", "ing", "ies", "es", "ed", "s"] {
        if let Some(stripped) = key.strip_suffix(suffix)
            && stripped.chars().count() >= 4
        {
            key = stripped.to_owned();
            break;
        }
    }
    if key.chars().count() >= 4
        && let Some(stripped) = key.strip_suffix('e')
        && stripped.chars().count() >= 4
    {
        key = stripped.to_owned();
    }
    key
}

/// Two stem keys are related when one is a prefix of the other and the shorter
/// side has at least four characters. This covers `deploy` / `deployments` and
/// `service` / `services` without pretending to be Porter.
fn related_keys(left: &str, right: &str) -> bool {
    if left == right {
        return true;
    }
    let (short, long) = if left.len() <= right.len() {
        (left, right)
    } else {
        (right, left)
    };
    short.chars().count() >= 4 && long.starts_with(short)
}

fn content_keys(text: &str, minimum: usize) -> BTreeSet<String> {
    eval_words(text)
        .filter(|word| word.chars().count() >= minimum && !is_eval_stopword(word))
        .map(|word| stem_key(&word))
        .collect()
}

fn title_keys(text: &str) -> BTreeSet<String> {
    eval_words(text).map(|word| stem_key(&word)).collect()
}

fn shared_content(query: &str, content: &str, minimum: usize) -> Vec<String> {
    let target_keys = content_keys(content, minimum);
    content_keys(query, minimum)
        .into_iter()
        .filter(|key| target_keys.iter().any(|other| related_keys(key, other)))
        .collect()
}

fn capitalize(word: &str) -> String {
    let mut characters = word.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().collect::<String>() + characters.as_str(),
        None => String::new(),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Slice {
    Regression,
    InformationExtraction,
    MultiSession,
    KnowledgeUpdate,
    Temporal,
    Abstention,
    RankingStress,
    Paraphrase,
    Adversarial,
    Bot,
}

impl Slice {
    fn label(self) -> &'static str {
        match self {
            Self::Regression => "regression",
            Self::InformationExtraction => "ie",
            Self::MultiSession => "mr",
            Self::KnowledgeUpdate => "ku",
            Self::Temporal => "tr",
            Self::Abstention => "abs",
            Self::RankingStress => "ranking",
            Self::Paraphrase => "paraphrase",
            Self::Adversarial => "adversarial",
            Self::Bot => "bot",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Execution {
    /// One throwaway store per probe, exactly as the corpus was measured.
    Isolated,
    /// A shared store holding the whole distractor population.
    Population,
}

#[derive(Clone, Debug)]
struct SeedSpec {
    scope: ScopeSeed,
    kind: &'static str,
    title: String,
    content: String,
    pinned: bool,
    importance: i64,
    confidence: f64,
    sensitivity: Option<&'static str>,
    /// Legacy regression behaviour: create this item, then supersede it with a
    /// generic `<title> now` replacement.
    historical: bool,
    /// This item replaces the earlier seed at this index.
    supersedes: Option<usize>,
    entities: Vec<String>,
}

fn seed_spec(scope: ScopeSeed, kind: &'static str, title: &str, content: &str) -> SeedSpec {
    SeedSpec {
        scope,
        kind,
        title: title.to_owned(),
        content: content.to_owned(),
        pinned: false,
        importance: EVAL_IMPORTANCE,
        confidence: EVAL_CONFIDENCE,
        sensitivity: None,
        historical: false,
        supersedes: None,
        entities: Vec::new(),
    }
}

#[derive(Clone, Debug)]
struct Probe {
    name: String,
    slice: Slice,
    focus: Focus,
    execution: Execution,
    seeds: Vec<SeedSpec>,
    query: String,
    /// A second, non-temporal query used to prove that history is only shown
    /// when asked.
    control_query: Option<String>,
    expected: Vec<String>,
    /// The budget probe renders through `memory::prepare` with maximal
    /// summaries; every other probe measures retrieval only.
    budget: bool,
    /// A temporal question is allowed to surface a superseded item.
    allows_history: bool,
}

struct Corpus {
    probes: Vec<Probe>,
    distractors: Vec<SeedSpec>,
}

/// How large the deterministic corpus is. `Standard` is the CI gate and keeps
/// the measured numbers; `Large` is opt-in evidence for the long-range question;
/// `Months` is an environment-gated long-history stress corpus.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum CorpusScale {
    Standard,
    Large,
    Months,
}

impl CorpusScale {
    fn label(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Large => "large",
            Self::Months => "months",
        }
    }

    /// The distractor population per focus scope. Both the global store and the
    /// project store receive the whole population, so this is also the
    /// per-scope item count.
    fn distractors(self) -> usize {
        match self {
            Self::Standard => 216,
            Self::Large => 2_000,
            // Kept below the 10,000-row bounded facet reconciliation cap
            // so each focus scope can build a complete awareness map.
            Self::Months => 7_000,
        }
    }

    /// How many times the generated ability slices repeat. The gate slices
    /// (paraphrase, adversarial, abstention) are never repeated, so their
    /// numbers stay directly comparable across scales.
    fn cycles(self) -> usize {
        match self {
            Self::Standard => 1,
            Self::Large => 3,
            Self::Months => 25,
        }
    }

    /// Extra project-store folders that lift the Months fact count above
    /// 60,000 without pushing any single awareness scope past the
    /// 10,000-row bounded reconciliation cap.
    fn extra_project_scopes(self) -> usize {
        match self {
            Self::Standard | Self::Large => 0,
            Self::Months => 8,
        }
    }

    /// Facts seeded into each extra project scope. The value mirrors the
    /// focus-scope distractor population and keeps every scope below the
    /// reconciliation cap.
    fn extra_scope_facts(self) -> usize {
        match self {
            Self::Standard | Self::Large => 0,
            Self::Months => 6_500,
        }
    }
}

/// Repeat a generated slice `cycles` times, marking every copy in the title,
/// content and query so the titles stay unique while each copy keeps the
/// original probe's structure. Cycle 0 is the untouched original.
fn cycle_probes(probes: Vec<Probe>, cycles: usize) -> Vec<Probe> {
    if cycles <= 1 {
        return probes;
    }
    let mut out = Vec::with_capacity(probes.len() * cycles);
    for cycle in 0..cycles {
        for probe in &probes {
            if cycle == 0 {
                out.push(probe.clone());
                continue;
            }
            let marker = format!("cycle{cycle}");
            let mut clone = probe.clone();
            clone.name = format!("{}-c{cycle}", probe.name);
            for seed in &mut clone.seeds {
                seed.title = format!("{} {marker}", seed.title);
                seed.content = format!("{} {marker}.", seed.content);
            }
            clone.expected = probe
                .expected
                .iter()
                .map(|title| format!("{title} {marker}"))
                .collect();
            clone.query = format!("{} {marker}", probe.query);
            out.push(clone);
        }
    }
    out
}

fn probe(name: &str, slice: Slice, scope: ScopeSeed, seeds: Vec<SeedSpec>, query: &str) -> Probe {
    let focus = if scope == ScopeSeed::Global {
        Focus::Global
    } else {
        Focus::ProjectOnly
    };
    Probe {
        name: name.to_owned(),
        slice,
        focus,
        execution: Execution::Population,
        seeds,
        query: query.to_owned(),
        control_query: None,
        expected: Vec::new(),
        budget: false,
        allows_history: false,
    }
}

/// The 33 scenarios, kept verbatim, as the regression slice.
fn regression_probes() -> Vec<Probe> {
    corpus()
        .into_iter()
        .map(|scenario| Probe {
            name: scenario.name.to_owned(),
            slice: Slice::Regression,
            focus: scenario.focus,
            execution: Execution::Isolated,
            seeds: scenario
                .seeds
                .into_iter()
                .map(|item| SeedSpec {
                    scope: item.scope,
                    kind: item.kind,
                    title: item.title.to_owned(),
                    content: item.content.to_owned(),
                    pinned: item.pinned,
                    // The legacy fixture used the store defaults.
                    importance: 3,
                    confidence: 0.9,
                    sensitivity: None,
                    historical: item.historical,
                    supersedes: None,
                    entities: Vec::new(),
                })
                .collect(),
            query: scenario.query.to_owned(),
            control_query: None,
            expected: scenario.expected.into_iter().map(str::to_owned).collect(),
            budget: false,
            allows_history: scenario.category == "temporal",
        })
        .collect()
}

const IE_ENTITIES: &[&str] = &[
    "zircon",
    "onyx",
    "topaz",
    "garnet",
    "opal",
    "beryl",
    "jet",
    "amber",
    "coral",
    "pearl",
    "jade",
    "ruby",
    "sapphire",
    "spinel",
    "peridot",
    "tanzanite",
    "morganite",
    "kunzite",
    "iolite",
    "apatite",
];
const IE_STAGES: &[&str] = &["beta", "pilot", "second", "final", "regional", "internal"];
const IE_DAYS: &[&str] = &[
    "third",
    "ninth",
    "fourteenth",
    "twenty-first",
    "second",
    "sixth",
];
const IE_MONTHS: &[&str] = &["March", "April", "May", "June", "July", "August"];

fn ie_probes() -> Vec<Probe> {
    IE_ENTITIES
        .iter()
        .enumerate()
        .map(|(index, entity)| {
            let scope = if index % 2 == 0 {
                ScopeSeed::Global
            } else {
                ScopeSeed::ProjectA
            };
            let title = format!("{} rollout", capitalize(entity));
            let content = format!(
                "The {entity} rollout reached the {} cohort on the {} of {}.",
                IE_STAGES[index % IE_STAGES.len()],
                IE_DAYS[index % IE_DAYS.len()],
                IE_MONTHS[index % IE_MONTHS.len()]
            );
            let mut probe = probe(
                &format!("ie-{entity}"),
                Slice::InformationExtraction,
                scope,
                vec![seed_spec(scope, "fact", &title, &content)],
                &format!("what is the status of the {entity} rollout?"),
            );
            probe.expected = vec![title];
            probe
        })
        .collect()
}

const MR_ENTITIES: &[&str] = &[
    "odyssey",
    "vanguard",
    "keystone",
    "lighthouse",
    "citadel",
    "bastion",
    "rampart",
    "watchtower",
    "northstar",
    "sundial",
    "windmill",
    "causeway",
    "aqueduct",
    "obelisk",
    "colosseum",
];
const MR_OWNERS: &[&str] = &[
    "Priya", "Tomas", "Ingrid", "Marcus", "Elena", "Rafael", "Nadia", "Owen", "Sasha", "Leila",
    "Hugo", "Bea", "Idris", "Marta", "Kenji",
];
const MR_REVIEWERS: &[&str] = &[
    "Leila", "Hugo", "Bea", "Idris", "Marta", "Kenji", "Priya", "Tomas", "Ingrid", "Marcus",
    "Elena", "Rafael", "Nadia", "Owen", "Sasha",
];

fn mr_probes() -> Vec<Probe> {
    MR_ENTITIES
        .iter()
        .enumerate()
        .map(|(index, entity)| {
            let scope = if index < 10 {
                ScopeSeed::Global
            } else {
                ScopeSeed::ProjectA
            };
            let owner = MR_OWNERS[index];
            let reviewer = MR_REVIEWERS[index];
            let day = IE_DAYS[index % IE_DAYS.len()];
            let month = IE_MONTHS[index % IE_MONTHS.len()];
            let ownership_title = format!("{} ownership", capitalize(entity));
            let handover_title = format!("{} handover", capitalize(entity));
            let mut probe = probe(
                &format!("mr-{entity}"),
                Slice::MultiSession,
                scope,
                vec![
                    seed_spec(
                        scope,
                        "fact",
                        &ownership_title,
                        &format!("The {entity} work is owned by {owner}."),
                    ),
                    seed_spec(
                        scope,
                        "fact",
                        &handover_title,
                        &format!(
                            "The {entity} handover is due on the {day} of {month} with {reviewer} presenting."
                        ),
                    ),
                ],
                &format!("who owns the {entity} work and when is the handover due?"),
            );
            probe.expected = vec![ownership_title, handover_title];
            probe
        })
        .collect()
}

const KU_ENTITIES: &[&str] = &[
    "cobalt",
    "nickel",
    "chromium",
    "bronze",
    "copper",
    "zinc",
    "brass",
    "steel",
    "iron",
    "tungsten",
    "titanium",
    "aluminium",
    "magnesium",
    "manganese",
    "molybdenum",
];
const KU_OLD_SUPPLIERS: &[&str] = &[
    "Halvard", "Brennan", "Ostrow", "Cairn", "Delgado", "Fenwick", "Grieve", "Hollis", "Ivar",
    "Jansen", "Keller", "Lund", "Moreau", "Novak", "Oakes",
];
const KU_NEW_SUPPLIERS: &[&str] = &[
    "Ingrid", "Tomas", "Priya", "Marcus", "Elena", "Rafael", "Nadia", "Owen", "Sasha", "Leila",
    "Hugo", "Bea", "Idris", "Marta", "Kenji",
];

fn ku_probes() -> Vec<Probe> {
    KU_ENTITIES
        .iter()
        .enumerate()
        .map(|(index, entity)| {
            let scope = if index < 12 {
                ScopeSeed::Global
            } else {
                ScopeSeed::ProjectA
            };
            let old_supplier = KU_OLD_SUPPLIERS[index];
            let new_supplier = KU_NEW_SUPPLIERS[index];
            let month = IE_MONTHS[index % IE_MONTHS.len()];
            let predecessor_title = format!("{} supplier (old)", capitalize(entity));
            let current_title = format!("{} supplier", capitalize(entity));
            let contract_title = format!("{} standing terms", capitalize(entity));
            let mut current = seed_spec(
                scope,
                "fact",
                &current_title,
                &format!("The {entity} work uses {new_supplier} as its supplier."),
            );
            current.supersedes = Some(0);
            let mut probe = probe(
                &format!("ku-{entity}"),
                Slice::KnowledgeUpdate,
                scope,
                vec![
                    seed_spec(
                        scope,
                        "fact",
                        &predecessor_title,
                        &format!("The {entity} work used {old_supplier} as its supplier."),
                    ),
                    current,
                    seed_spec(
                        scope,
                        "fact",
                        &contract_title,
                        &format!(
                            "The {entity} purchase rolls over every {month} with no minimum term."
                        ),
                    ),
                ],
                &format!("which supplier does the {entity} work use now?"),
            );
            probe.expected = vec![current_title];
            probe
        })
        .collect()
}

const TR_ENTITIES: &[&str] = &[
    "pelican", "heron", "osprey", "kestrel", "merlin", "harrier", "eagle", "hawk", "condor",
    "vulture", "swift", "nightjar",
];
/// The first nine temporal probes ask with terms that only the two chain items
/// use; the last three are realistic questions that also contain common
/// vocabulary, which is the case the ranking has to survive.
const TR_NARROW_PROBES: usize = 9;

fn tr_probes() -> Vec<Probe> {
    TR_ENTITIES
        .iter()
        .enumerate()
        .map(|(index, entity)| {
            let scope = if index % 3 == 0 {
                ScopeSeed::ProjectA
            } else {
                ScopeSeed::Global
            };
            let predecessor_title = format!("{} platform (old)", capitalize(entity));
            let current_title = format!("{} platform", capitalize(entity));
            let mut current = seed_spec(
                scope,
                "fact",
                &current_title,
                &format!("The {entity} checker now runs on PostgreSQL."),
            );
            current.supersedes = Some(0);
            let query = if index < TR_NARROW_PROBES {
                format!("what did the {entity} checker run on before?")
            } else {
                format!("what database did the {entity} service use before?")
            };
            let mut probe = probe(
                &format!("tr-{entity}"),
                Slice::Temporal,
                scope,
                vec![
                    seed_spec(
                        scope,
                        "fact",
                        &predecessor_title,
                        &format!("Until last year the {entity} checker ran on MySQL."),
                    ),
                    current,
                ],
                &query,
            );
            probe.control_query = Some(format!("what does the {entity} checker use today?"));
            probe.expected = vec![predecessor_title];
            probe.allows_history = true;
            probe
        })
        .collect()
}

/// `(name, title, content, query)`. Every entry satisfies the machine-checked
/// paraphrase rule: no title token, at most two shared content tokens, each
/// shared token present in at least five distractors.
const PARAPHRASE_PROBES: &[(&str, &str, &str, &str)] = &[
    (
        "para-primary-store",
        "Primary store",
        "The billing team picked PostgreSQL for the portal because it handles JSON well.",
        "which database did billing choose for the portal?",
    ),
    (
        "para-delivery-timetable",
        "Delivery timetable",
        "Deployments happen only on Tuesday mornings and the billing team must sign off.",
        "when does billing deploy to production?",
    ),
    (
        "para-sign-off-rule",
        "Sign-off rule",
        "Every release needs a written review from the on-call engineer before Friday.",
        "who has to review each release before it ships?",
    ),
    (
        "para-funding-line",
        "Funding line",
        "The service budget was cut by fifteen percent in March.",
        "how much budget does the support service still have?",
    ),
    (
        "para-root-reason",
        "Root reason",
        "The last customer incident came from a stale DNS entry.",
        "what caused the most recent incident for a customer?",
    ),
    (
        "para-cadence-note",
        "Cadence note",
        "Our design review happens on the first Wednesday.",
        "when is the monthly design review held?",
    ),
    (
        "para-latency-win",
        "Latency win",
        "Turning off the Redis cache cut service latency in half.",
        "did disabling the cache help the service respond faster?",
    ),
    (
        "para-schema-change",
        "Schema change",
        "The database migration to Postgres 16 completed on the fourteenth of April.",
        "when did the database migration finish?",
    ),
    (
        "para-timing-risk",
        "Timing risk",
        "The release schedule slips by one week whenever QA is late.",
        "what happens to the release schedule if testing runs over?",
    ),
    (
        "para-annual-terms",
        "Annual terms",
        "The billing contract renews every January with a two percent increase.",
        "when does billing renew the agreement?",
    ),
    (
        "para-first-weeks",
        "First weeks",
        "New customers get a two-week onboarding checklist from the support desk.",
        "how long does onboarding take for a new customer?",
    ),
    (
        "para-visibility-tool",
        "Visibility tool",
        "The incident dashboard shows every outage longer than five minutes.",
        "where can I see the dashboard for past incidents?",
    ),
    (
        "para-spare-stock",
        "Spare stock",
        "Spare parts inventory sits per service in the shared sheet.",
        "how is inventory kept for each service?",
    ),
    (
        "para-winter-pause",
        "Winter pause",
        "Deployments freeze for the December schedule.",
        "can we deploy while the schedule is frozen?",
    ),
    (
        "para-staffing-spend",
        "Staffing spend",
        "The migration budget covers two contractors until August.",
        "how much budget is left for the migration?",
    ),
    (
        "para-publication-rhythm",
        "Publication rhythm",
        "The portal release notes come out every other Thursday.",
        "when does the portal ship its release summary?",
    ),
    (
        "para-research-cadence",
        "Research cadence",
        "Customer design sessions run every second Friday with the product lead.",
        "when do the design workshops run for customers?",
    ),
    (
        "para-postmortem-rule",
        "Postmortem rule",
        "Every incident review must name a single owner and a follow-up date.",
        "what does an incident review need to include?",
    ),
    (
        "para-restart-behaviour",
        "Restart behaviour",
        "The cache clears automatically after each deploy.",
        "does the cache reset after we deploy?",
    ),
    (
        "para-facilities-deal",
        "Facilities deal",
        "The cleaning service contract expires at the end of the quarter.",
        "when does the service contract run out?",
    ),
    (
        "para-index-audit",
        "Index audit",
        "Our database review found three unused indexes and one slow query.",
        "what did the database review uncover?",
    ),
    (
        "para-planning-linkage",
        "Planning linkage",
        "Approving the budget moves the staffing schedule forward by a month.",
        "how does the budget decision affect the hiring schedule?",
    ),
];

fn paraphrase_probes() -> Vec<Probe> {
    PARAPHRASE_PROBES
        .iter()
        .enumerate()
        .map(|(index, (name, title, content, query))| {
            let scope = if index < 16 {
                ScopeSeed::Global
            } else {
                ScopeSeed::ProjectA
            };
            let mut probe = probe(
                name,
                Slice::Paraphrase,
                scope,
                vec![seed_spec(scope, "fact", title, content)],
                query,
            );
            probe.expected = vec![(*title).to_owned()];
            probe
        })
        .collect()
}

/// `(name, title, content, query)`. Zero shared content tokens of five or more
/// characters with the target, so a lexical system cannot reach it.
const ADVERSARIAL_PROBES: &[(&str, &str, &str, &str)] = &[
    (
        "adv-vehicle",
        "Vehicle note",
        "The owner's vehicle is a Volvo estate.",
        "what car do I drive?",
    ),
    (
        "adv-sibling",
        "Family note",
        "The owner's sister is called Marguerite.",
        "who is my sibling?",
    ),
    (
        "adv-launch-lunch",
        "Celebration habit",
        "The team celebrates launches with a Friday lunch.",
        "how do we mark a product going live?",
    ),
    (
        "adv-remote-days",
        "Weekly pattern",
        "Half the engineering group works remotely on Wednesdays.",
        "is the office empty midweek?",
    ),
    (
        "adv-bees",
        "Garden note",
        "The owner keeps bees in the garden.",
        "any honey harvest this year?",
    ),
    (
        "adv-invoices",
        "Payment rhythm",
        "Invoices are paid on the tenth of each month.",
        "when does accounting settle bills?",
    ),
    (
        "adv-composer",
        "Listening habit",
        "The owner's favourite composer is Arvo Pärt.",
        "what music gets played at home?",
    ),
    (
        "adv-report",
        "Writing duty",
        "The monthly report is written by the operations lead.",
        "who drafts the status update?",
    ),
    (
        "adv-walking",
        "Exercise habit",
        "The owner walks five kilometres each morning.",
        "how do you stay in shape?",
    ),
    (
        "adv-garage-code",
        "Access note",
        "The garage door code is four one seven two.",
        "what opens the gate to the shed?",
    ),
    (
        "adv-four-day-week",
        "Rota note",
        "The team switched to a four-day week in spring.",
        "how many hours do people put in now?",
    ),
    (
        "adv-mortgage",
        "Property note",
        "The owner's mortgage is with a small building society.",
        "which lender holds the loan?",
    ),
];

fn adversarial_probes() -> Vec<Probe> {
    ADVERSARIAL_PROBES
        .iter()
        .map(|(name, title, content, query)| {
            let mut probe = probe(
                name,
                Slice::Adversarial,
                ScopeSeed::Global,
                vec![seed_spec(ScopeSeed::Global, "fact", title, content)],
                query,
            );
            probe.expected = vec![(*title).to_owned()];
            probe
        })
        .collect()
}

/// `(name, expected title, content, decoy content, decoy content, query)`.
/// All three items carry identical importance, confidence, use count and age;
/// only the target matches the query beyond the shared `review` term.
const EQUAL_SIGNAL_PROBES: &[(&str, &str, &str, &str, &str, &str)] = &[
    (
        "equal-signal-budget",
        "Quarterly note 01",
        "The quarterly review covered the budget plan in detail.",
        "The quarterly review noted the travel plan in detail.",
        "The quarterly review noted the hiring plan in detail.",
        "which review covered the budget?",
    ),
    (
        "equal-signal-schedule",
        "Quarterly note 02",
        "The quarterly review covered the schedule plan in detail.",
        "The quarterly review noted the supplier plan in detail.",
        "The quarterly review noted the training plan in detail.",
        "which review covered the schedule?",
    ),
    (
        "equal-signal-service",
        "Quarterly note 03",
        "The quarterly review covered the service plan in detail.",
        "The quarterly review noted the pricing plan in detail.",
        "The quarterly review noted the storage plan in detail.",
        "which review covered the service?",
    ),
    (
        "equal-signal-release",
        "Quarterly note 04",
        "The quarterly review covered the release plan in detail.",
        "The quarterly review noted the staffing plan in detail.",
        "The quarterly review noted the legal plan in detail.",
        "which review covered the release?",
    ),
    (
        "equal-signal-deploy",
        "Quarterly note 05",
        "The quarterly review covered the deploy plan in detail.",
        "The quarterly review noted the security plan in detail.",
        "The quarterly review noted the network plan in detail.",
        "which review covered the deploy?",
    ),
    (
        "equal-signal-customer",
        "Quarterly note 06",
        "The quarterly review covered the customer plan in detail.",
        "The quarterly review noted the billing plan in detail.",
        "The quarterly review noted the analytics plan in detail.",
        "which review covered the customer?",
    ),
    (
        "equal-signal-dashboard",
        "Quarterly note 07",
        "The quarterly review covered the dashboard plan in detail.",
        "The quarterly review noted the facilities plan in detail.",
        "The quarterly review noted the payroll plan in detail.",
        "which review covered the dashboard?",
    ),
    (
        "equal-signal-incident",
        "Quarterly note 08",
        "The quarterly review covered the incident plan in detail.",
        "The quarterly review noted the research plan in detail.",
        "The quarterly review noted the compliance plan in detail.",
        "which review covered the incident?",
    ),
    (
        "equal-signal-design",
        "Quarterly note 09",
        "The quarterly review covered the design plan in detail.",
        "The quarterly review noted the logistics plan in detail.",
        "The quarterly review noted the marketing plan in detail.",
        "which review covered the design?",
    ),
    (
        "equal-signal-inventory",
        "Quarterly note 10",
        "The quarterly review covered the inventory plan in detail.",
        "The quarterly review noted the licensing plan in detail.",
        "The quarterly review noted the procurement plan in detail.",
        "which review covered the inventory?",
    ),
    (
        "equal-signal-migration",
        "Quarterly note 11",
        "The quarterly review covered the migration plan in detail.",
        "The quarterly review noted the renovation plan in detail.",
        "The quarterly review noted the rehearsal plan in detail.",
        "which review covered the migration?",
    ),
];

const CONTRADICTION_PROBES: &[(&str, &str, &str, &str)] = &[
    (
        "contradiction-quill",
        "quill",
        "The quill workspace runs in the Frankfurt region.",
        "The quill workspace used to run in the Dublin region.",
    ),
    (
        "contradiction-lantern",
        "lantern",
        "The lantern workspace runs in the Frankfurt region.",
        "The lantern workspace used to run in the Dublin region.",
    ),
    (
        "contradiction-compass",
        "compass",
        "The compass workspace runs in the Frankfurt region.",
        "The compass workspace used to run in the Dublin region.",
    ),
];

fn ranking_probes() -> Vec<Probe> {
    let mut probes = Vec::new();
    for (name, target_title, target_content, decoy_a, decoy_b, query) in EQUAL_SIGNAL_PROBES {
        let mut target = seed_spec(ScopeSeed::Global, "fact", target_title, target_content);
        target.importance = EVAL_IMPORTANCE;
        target.confidence = EVAL_CONFIDENCE;
        let mut probe = probe(name, Slice::RankingStress, ScopeSeed::Global, vec![], query);
        // The three candidates must be the only competition, otherwise the
        // store's pinned segment decides the order instead of relevance.
        probe.execution = Execution::Isolated;
        probe.seeds = vec![
            target,
            seed_spec(
                ScopeSeed::Global,
                "fact",
                &format!("{target_title} travel"),
                decoy_a,
            ),
            seed_spec(
                ScopeSeed::Global,
                "fact",
                &format!("{target_title} hiring"),
                decoy_b,
            ),
        ];
        probe.expected = vec![(*target_title).to_owned()];
        probes.push(probe);
    }
    for (name, entity, current_content, previous_content) in CONTRADICTION_PROBES {
        let predecessor_title = format!("{} region (old)", capitalize(entity));
        let current_title = format!("{} region", capitalize(entity));
        let mut current = seed_spec(ScopeSeed::Global, "fact", &current_title, current_content);
        current.supersedes = Some(0);
        let mut probe = probe(
            name,
            Slice::RankingStress,
            ScopeSeed::Global,
            vec![
                seed_spec(
                    ScopeSeed::Global,
                    "fact",
                    &predecessor_title,
                    previous_content,
                ),
                current,
                seed_spec(
                    ScopeSeed::Global,
                    "fact",
                    &format!("{} access", capitalize(entity)),
                    &format!("The {entity} workspace needs a badge for the loading bay."),
                ),
            ],
            &format!("where does the {entity} workspace run today?"),
        );
        probe.expected = vec![current_title];
        probes.push(probe);
    }
    probes.push(budget_probe());
    probes
}

fn budget_probe() -> Probe {
    let mut seeds = Vec::new();
    for index in 0..3 {
        let mut item = seed_spec(
            ScopeSeed::ProjectA,
            "profile",
            &format!("Budget profile {index}"),
            "A profile note about the owner's preferences.",
        );
        item.pinned = true;
        item.importance = 1;
        item.confidence = 0.6;
        seeds.push(item);
    }
    for index in 0..4 {
        let mut item = seed_spec(
            ScopeSeed::ProjectA,
            "fact",
            &format!("Pinned note {index}"),
            "A pinned note about office logistics.",
        );
        item.pinned = true;
        item.importance = 2;
        item.confidence = 0.7;
        seeds.push(item);
    }
    let mut expected = Vec::new();
    for index in 0..6 {
        let title = format!("Budget item {index}");
        seeds.push(seed_spec(
            ScopeSeed::ProjectA,
            "fact",
            &title,
            &format!("The budget review for the portal is item {index}."),
        ));
        expected.push(title);
    }
    Probe {
        name: "budget-stress".to_owned(),
        slice: Slice::RankingStress,
        focus: Focus::ProjectOnly,
        execution: Execution::Isolated,
        seeds,
        query: "budget review portal".to_owned(),
        control_query: None,
        expected,
        budget: true,
        allows_history: false,
    }
}

fn abstention_probes() -> Vec<Probe> {
    let queries = [
        "what blood type does the owner have?",
        "which hotel did we book for the conference?",
        "what serial number is on the printer?",
        "how many concert tickets were sold?",
        "what latitude is the warehouse at?",
        "when does the swimming pool reopen?",
        "what wifi password does the guest cabin use?",
        "how much is a rail fare to Inverness?",
        "what shoe size does the owner take?",
        "which airline flies to Berlin?",
        "when does the pharmacy shut on Sunday?",
        "how many calories are in the canteen soup?",
        "when is the dentist appointment?",
        "what is the boiling point of mercury?",
        "how tall is the Eiffel Tower?",
    ];
    queries
        .iter()
        .enumerate()
        .map(|(index, query)| {
            let scope = if index % 3 == 0 {
                ScopeSeed::ProjectA
            } else {
                ScopeSeed::Global
            };
            probe(
                &format!("abs-{index:02}"),
                Slice::Abstention,
                scope,
                Vec::new(),
                query,
            )
        })
        .collect()
}

fn distractor_population(count: usize) -> Vec<SeedSpec> {
    let mut rng = SplitMix64::new(EVAL_SEED);
    let mut items = Vec::with_capacity(count + 8);
    for index in 0..count {
        let shape = DISTRACTOR_SHAPES[index % DISTRACTOR_SHAPES.len()];
        let anchor_a = ANCHOR_WORDS[index % ANCHOR_WORDS.len()];
        let anchor_b = ANCHOR_WORDS[(index * 7 + 3) % ANCHOR_WORDS.len()];
        let noun_a = DISTRACTOR_NOUNS[rng.index(DISTRACTOR_NOUNS.len())];
        let noun_b = DISTRACTOR_NOUNS[rng.index(DISTRACTOR_NOUNS.len())];
        let content = shape
            .replace("{n1}", noun_a)
            .replace("{n2}", noun_b)
            .replace("{a1}", anchor_a)
            .replace("{a2}", anchor_b);
        let title = format!("{noun_a} entry {index}");
        let mut item = seed_spec(ScopeSeed::Global, "fact", &title, &content);
        // Seven irrelevant pinned/profile items mirror the budget probe's
        // shape: enough to exercise the reserved segments, not enough to fill
        // the whole candidate window.
        if matches!(index, 120 | 149 | 178) {
            item.kind = "profile";
            item.pinned = true;
            item.importance = 1;
            item.confidence = 0.6;
        } else if matches!(index, 0 | 29 | 58 | 87) {
            item.pinned = true;
            item.importance = 2;
            item.confidence = 0.7;
        } else if index % 19 == 5 {
            item.importance = 5;
            item.confidence = 0.75;
        }
        if index % 17 == 0 {
            item.sensitivity = Some("sensitive");
        }
        if index % 13 == 0 {
            item.historical = true;
        }
        items.push(item);
    }
    // Near-miss entities: a prefix match reaches them, but the exact entity
    // phrase still has to win.
    for entity in ["zircon", "onyx", "topaz", "garnet", "opal", "beryl"] {
        items.push(seed_spec(
            ScopeSeed::Global,
            "fact",
            &format!("{} pro licence", capitalize(entity)),
            &format!("The {entity} pro licence is still under review for the billing portal."),
        ));
    }
    items
}

/// The wake-reason retrieval slice.
///
/// A wake has no pending owner message, so its retrieval query is the
/// `<trigger>: <reason>` hint the composition appends. Each probe seeds the item
/// a wake reason should reach plus one unrelated item that must not win, and
/// queries with the exact hint shape the composition builds.
fn bot_probes() -> Vec<Probe> {
    let cases: [(&str, &str, &str, &str, &str); 3] = [
        (
            "timer: disk full on /var",
            "Disk pressure",
            "The build host runs out of disk when /var fills with core dumps.",
            "Release train",
            "The release train leaves for Frankfurt on Thursday.",
        ),
        (
            "task: check failed: deploy",
            "Deploy check",
            "The deploy check fails when the staging certificate expires.",
            "Billing portal",
            "The billing portal uses PostgreSQL for evidence.",
        ),
        (
            "standing: review the changelog",
            "Changelog",
            "The changelog lives in docs and is reviewed on Fridays.",
            "Garden irrigation",
            "The garden irrigation runs at dawn on weekdays.",
        ),
    ];
    let mut probes = Vec::with_capacity(cases.len() + 1);
    for (index, (hint, title, content, other_title, other_content)) in cases.iter().enumerate() {
        let mut probe = probe(
            &format!("bot-{index}"),
            Slice::Bot,
            ScopeSeed::ProjectA,
            vec![
                seed_spec(ScopeSeed::ProjectA, "fact", title, content),
                seed_spec(ScopeSeed::ProjectA, "fact", other_title, other_content),
            ],
            hint,
        );
        probe.expected = vec![(*title).to_owned()];
        probes.push(probe);
    }
    // A wake brief's own text is never a memory. The planted token shares no
    // content key with any stored item, so a correct store returns nothing.
    let mut brief = probe(
        "bot-brief-token",
        Slice::Bot,
        ScopeSeed::ProjectA,
        Vec::new(),
        "timer: ZQX-BRIEF-TOKEN",
    );
    brief.expected = Vec::new();
    probes.push(brief);
    probes
}

fn build_corpus(scale: CorpusScale) -> Corpus {
    let cycles = scale.cycles();
    let mut probes = regression_probes();
    probes.extend(cycle_probes(ie_probes(), cycles));
    probes.extend(cycle_probes(mr_probes(), cycles));
    probes.extend(cycle_probes(ku_probes(), cycles));
    probes.extend(cycle_probes(tr_probes(), cycles));
    probes.extend(cycle_probes(ranking_probes(), cycles));
    probes.extend(paraphrase_probes());
    probes.extend(adversarial_probes());
    probes.extend(abstention_probes());
    probes.extend(bot_probes());
    let corpus = Corpus {
        probes,
        distractors: distractor_population(scale.distractors()),
    };
    verify_corpus(&corpus);
    corpus
}

/// The titles a probe is expected to create, including the legacy `<title> now`
/// replacement for a historical seed.
fn seed_titles(probe: &Probe) -> Vec<String> {
    let mut titles = Vec::new();
    for seed in &probe.seeds {
        titles.push(seed.title.clone());
        if seed.historical {
            titles.push(format!("{} now", seed.title));
        }
    }
    titles
}

fn corpus_vocabulary(corpus: &Corpus) -> BTreeSet<String> {
    let mut keys = BTreeSet::new();
    let mut add = |text: &str| {
        keys.extend(content_keys(text, 2));
    };
    for distractor in &corpus.distractors {
        add(&distractor.title);
        add(&distractor.content);
    }
    for probe in &corpus.probes {
        if probe.execution != Execution::Population {
            continue;
        }
        for seed in &probe.seeds {
            add(&seed.title);
            add(&seed.content);
        }
    }
    keys
}

fn paraphrase_target(probe: &Probe) -> &SeedSpec {
    probe
        .seeds
        .iter()
        .find(|seed| seed.title == probe.expected[0])
        .expect("a paraphrase probe must seed its expected target")
}

fn verify_paraphrase(probe: &Probe, distractors: &[SeedSpec]) {
    let target = paraphrase_target(probe);
    let title = title_keys(&probe.expected[0]);
    let query_keys: BTreeSet<String> = eval_words(&probe.query)
        .map(|word| stem_key(&word))
        .collect();
    let title_overlap = query_keys
        .iter()
        .filter(|key| title.iter().any(|other| related_keys(key, other)))
        .cloned()
        .collect::<Vec<_>>();
    assert!(
        title_overlap.is_empty(),
        "{}: query reuses target title tokens {title_overlap:?}",
        probe.name
    );
    let shared = shared_content(&probe.query, &target.content, 4);
    assert!(
        !shared.is_empty(),
        "{}: the query must share at least one content token with the target",
        probe.name
    );
    assert!(
        shared.len() <= 2,
        "{}: query shares {} content tokens {shared:?}, at most two are allowed",
        probe.name,
        shared.len()
    );
    let anchor_keys: BTreeSet<String> = ANCHOR_WORDS.iter().map(|word| stem_key(word)).collect();
    for key in &shared {
        let support = distractors
            .iter()
            .filter(|distractor| {
                let keys = content_keys(&format!("{} {}", distractor.title, distractor.content), 4);
                keys.iter().any(|other| related_keys(key, other))
            })
            .count();
        assert!(
            support >= 5,
            "{}: shared token {key} only appears in {support} distractors",
            probe.name
        );
        assert!(
            anchor_keys.iter().any(|anchor| related_keys(anchor, key)),
            "{}: shared token {key} is not a vocabulary word the ranker must weigh",
            probe.name
        );
    }
}

fn verify_adversarial(probe: &Probe) {
    let target = paraphrase_target(probe);
    let shared = shared_content(&probe.query, &target.content, 5);
    assert!(
        shared.is_empty(),
        "{}: adversarial query shares {shared:?} with its target",
        probe.name
    );
    // Stronger than the slice rule: no content token of four or more
    // characters may overlap either, so a short stem cannot leak the answer.
    let short_shared = shared_content(&probe.query, &target.content, 4);
    assert!(
        short_shared.is_empty(),
        "{}: adversarial query shares the short token {short_shared:?} with its target",
        probe.name
    );
    // Titles carry the highest BM25 weight, so a title token must not appear in
    // the query either.
    let title = title_keys(&probe.expected[0]);
    let query_keys: BTreeSet<String> = eval_words(&probe.query)
        .map(|word| stem_key(&word))
        .collect();
    let overlap = query_keys
        .iter()
        .filter(|key| title.iter().any(|other| related_keys(key, other)))
        .cloned()
        .collect::<Vec<_>>();
    assert!(
        overlap.is_empty(),
        "{}: adversarial query reuses target title tokens {overlap:?}",
        probe.name
    );
}

fn verify_abstention(probe: &Probe, vocabulary: &BTreeSet<String>, problems: &mut Vec<String>) {
    for word in eval_words(&probe.query) {
        if word.chars().count() < 4 || is_eval_stopword(&word) {
            continue;
        }
        if !RESERVED_ABSENT_WORDS.contains(&word.as_str()) {
            problems.push(format!(
                "{}: {word} is not in the reserved absent vocabulary",
                probe.name
            ));
        }
        let key = stem_key(&word);
        // Retrieval only widens a query term forwards: an exact stem hit or a
        // prefix scan for terms of five or more characters. A shorter stored
        // token (`pass` versus `password`) is out of reach.
        if vocabulary
            .iter()
            .any(|other| *other == key || other.starts_with(&key))
        {
            problems.push(format!(
                "{}: abstention term {word} is reachable in the stored population",
                probe.name
            ));
        }
    }
}

fn verify_corpus(corpus: &Corpus) {
    assert!(
        corpus.probes.len() >= 120,
        "the corpus must hold at least 120 scenarios"
    );
    assert!(
        corpus.distractors.len() >= 200,
        "the distractor population must hold at least 200 items"
    );
    let vocabulary = corpus_vocabulary(corpus);
    let mut problems = Vec::new();
    let mut names = BTreeSet::new();
    for probe in &corpus.probes {
        assert!(
            names.insert(probe.name.clone()),
            "duplicate probe name {}",
            probe.name
        );
        assert!(
            !probe.expected.is_empty()
                || probe.slice == Slice::Abstention
                || probe.slice == Slice::Regression
                || probe.slice == Slice::Bot,
            "{}: only the abstention, regression and bot slices may have no target",
            probe.name
        );
        assert!(
            probe.expected.is_empty() || !probe.seeds.is_empty(),
            "{}: an answerable probe must seed at least one memory",
            probe.name
        );
        let titles = seed_titles(probe);
        for expected in &probe.expected {
            assert!(
                titles.contains(expected),
                "{}: expected target {expected} is not seeded",
                probe.name
            );
        }
        match probe.slice {
            Slice::Paraphrase => verify_paraphrase(probe, &corpus.distractors),
            Slice::Adversarial => verify_adversarial(probe),
            Slice::Abstention => verify_abstention(probe, &vocabulary, &mut problems),
            _ => {}
        }
    }
    let paraphrase = corpus
        .probes
        .iter()
        .filter(|probe| probe.slice == Slice::Paraphrase)
        .count();
    let adversarial = corpus
        .probes
        .iter()
        .filter(|probe| probe.slice == Slice::Adversarial)
        .count();
    assert!(
        paraphrase >= 20,
        "the paraphrase slice needs at least 20 probes"
    );
    assert!(
        adversarial >= 10,
        "the adversarial slice needs at least 10 probes"
    );
    assert!(
        problems.is_empty(),
        "abstention construction problems:\n{}",
        problems.join("\n")
    );
}

fn canonical_corpus(corpus: &Corpus) -> String {
    let mut text = String::new();
    for distractor in &corpus.distractors {
        text.push_str(&format!(
            "d|{:?}|{}|{}|{}|{}|{}|{}|{:?}|{}|{}\n",
            distractor.scope,
            distractor.kind,
            distractor.title,
            distractor.content,
            distractor.pinned,
            distractor.importance,
            distractor.confidence,
            distractor.sensitivity,
            distractor.historical,
            distractor
                .supersedes
                .map_or("-".to_owned(), |value| value.to_string()),
        ));
    }
    for probe in &corpus.probes {
        text.push_str(&format!(
            "p|{}|{}|{:?}|{:?}|{}|{}|{:?}|{:?}\n",
            probe.name,
            probe.slice.label(),
            probe.focus,
            probe.execution,
            probe.query,
            probe.control_query.as_deref().unwrap_or("-"),
            probe.expected,
            probe.budget,
        ));
        for seed in &probe.seeds {
            text.push_str(&format!(
                "s|{:?}|{}|{}|{}|{}|{}|{}|{:?}|{}|{:?}|{:?}\n",
                seed.scope,
                seed.kind,
                seed.title,
                seed.content,
                seed.pinned,
                seed.importance,
                seed.confidence,
                seed.sensitivity,
                seed.historical,
                seed.supersedes,
                seed.entities,
            ));
        }
    }
    text
}

struct FolderIds {
    alpha: String,
    beta: String,
}

fn scope_name(scope: ScopeSeed) -> &'static str {
    match scope {
        ScopeSeed::Global => "global",
        ScopeSeed::ProjectA | ScopeSeed::ProjectB => "project",
    }
}

fn folder_id_for(scope: ScopeSeed, folders: &FolderIds) -> Option<String> {
    match scope {
        ScopeSeed::Global => None,
        ScopeSeed::ProjectA => Some(folders.alpha.clone()),
        ScopeSeed::ProjectB => Some(folders.beta.clone()),
    }
}

fn stable_eval_id(spec: &SeedSpec) -> String {
    fn hash(bytes: &[u8], initial: u64) -> u64 {
        bytes.iter().fold(initial, |state, byte| {
            (state ^ u64::from(*byte)).wrapping_mul(0x100_0000_01b3)
        })
    }

    let scope = match spec.scope {
        ScopeSeed::Global => "global",
        ScopeSeed::ProjectA => "project-a",
        ScopeSeed::ProjectB => "project-b",
    };
    let identity = format!(
        "{EVAL_SEED:016x}\0{scope}\0{}\0{}",
        spec.title, spec.content
    );
    let bytes = identity.as_bytes();
    let high = hash(bytes, 0xcbf2_9ce4_8422_2325);
    let low = hash(bytes, 0x8422_2325_cbf2_9ce4);
    format!("eval-{high:016x}{low:016x}")
}

fn eval_memory_input(spec: &SeedSpec, folder: Option<&str>) -> NewMemory {
    NewMemory {
        scope: scope_name(spec.scope).into(),
        folder_id: folder.map(str::to_owned),
        kind: spec.kind.into(),
        title: spec.title.clone(),
        content: spec.content.clone(),
        retrieval_keys: String::new().into(),
        confidence: Some(spec.confidence),
        importance: Some(spec.importance),
        sensitivity: spec.sensitivity.map(str::to_owned),
        pinned: Some(spec.pinned),
        origin: Some("manual".into()),
        entities: spec.entities.clone(),
        source_conversation_id: None,
        source_message_id: None,
        source_run_id: None,
        source_label: None,
        source_excerpt: None,
        evidence_role: None,
    }
}

async fn create_seed(
    store: &Store,
    spec: &SeedSpec,
    folder: Option<&str>,
) -> Result<MemoryItem, String> {
    create_seed_with_id(store, spec, folder, None).await
}

async fn create_seed_with_id(
    store: &Store,
    spec: &SeedSpec,
    folder: Option<&str>,
    id: Option<String>,
) -> Result<MemoryItem, String> {
    let input = eval_memory_input(spec, folder);
    let result = match id {
        Some(id) => store.create_memory_with_id_for_evaluation(id, input).await,
        None => store.create_memory(input).await,
    };
    result.map_err(|error| format!("seeding {} failed: {error:?}", spec.title))
}

async fn apply_superseding_seed(
    store: &Store,
    spec: &SeedSpec,
    folder: Option<&str>,
    target: &str,
    id: Option<String>,
) -> Result<MemoryItem, String> {
    let scope = scope_name(spec.scope).to_owned();
    let folder_id = folder.map(str::to_owned);
    let candidates = vec![MemoryCandidate {
        memory: eval_memory_input(spec, folder),
        supersede_id: Some(target.to_owned()),
    }];
    let outcome = match id {
        Some(id) => {
            store
                .apply_memory_candidates_with_ids(scope, folder_id, candidates, vec![Some(id)])
                .await
        }
        None => {
            store
                .apply_memory_candidates(scope, folder_id, candidates)
                .await
        }
    }
    .map_err(|error| format!("superseding {} failed: {error:?}", spec.title))?;
    outcome.created.into_iter().next().ok_or_else(|| {
        format!(
            "the superseding seed {} was treated as a duplicate",
            spec.title
        )
    })
}

async fn seed_probe_into(
    store: &Store,
    probe: &Probe,
    folders: &FolderIds,
    created: &mut Vec<String>,
    deterministic_ids: bool,
) -> Result<(), String> {
    let mut ids: Vec<String> = Vec::new();
    for spec in &probe.seeds {
        let folder = folder_id_for(spec.scope, folders);
        let stable_id = deterministic_ids.then(|| stable_eval_id(spec));
        let item = match spec.supersedes {
            Some(index) => {
                let target = ids.get(index).ok_or_else(|| {
                    format!("{}: supersedes target {index} was not seeded", probe.name)
                })?;
                apply_superseding_seed(store, spec, folder.as_deref(), target, stable_id).await?
            }
            None => create_seed_with_id(store, spec, folder.as_deref(), stable_id).await?,
        };
        created.push(item.title.clone());
        ids.push(item.id.clone());
        if spec.historical {
            let replacement = SeedSpec {
                title: format!("{} now", spec.title),
                content: format!("{} (current)", spec.content),
                supersedes: None,
                historical: false,
                ..spec.clone()
            };
            let replacement_id = deterministic_ids.then(|| stable_eval_id(&replacement));
            let current = apply_superseding_seed(
                store,
                &replacement,
                folder.as_deref(),
                &item.id,
                replacement_id,
            )
            .await?;
            created.push(current.title);
        }
    }
    Ok(())
}

fn focus_allows(focus: Focus, item: &MemoryItem, project: Option<&str>) -> bool {
    match focus {
        Focus::Global => item.scope == "global",
        Focus::ProjectOnly | Focus::OtherProject => {
            item.scope == "project" && item.folder_id.as_deref() == project
        }
        Focus::InheritGlobal => {
            item.scope == "global"
                || (item.scope == "project" && item.folder_id.as_deref() == project)
        }
    }
}

fn retrieval_folder(probe: &Probe, folders: &FolderIds) -> Option<String> {
    match probe.focus {
        Focus::Global => None,
        Focus::ProjectOnly | Focus::InheritGlobal => Some(folders.alpha.clone()),
        Focus::OtherProject => Some(folders.beta.clone()),
    }
}

fn retrieval_folder_name(probe: &Probe) -> Option<&'static str> {
    match probe.focus {
        Focus::Global => None,
        Focus::ProjectOnly | Focus::InheritGlobal => Some("alpha"),
        Focus::OtherProject => Some("beta"),
    }
}

#[derive(Clone, Debug)]
struct ScoredView {
    title: String,
    score: f64,
    relevance: f64,
    superseded: bool,
    pinned: bool,
    kind: String,
}

impl ScoredView {
    fn from_score(scored: &MemoryScore) -> Self {
        Self {
            title: scored.item.title.clone(),
            score: scored.score,
            relevance: scored.components.relevance,
            superseded: scored.item.status == "superseded",
            pinned: scored.item.pinned,
            kind: scored.item.kind.clone(),
        }
    }
}

#[derive(Clone, Debug)]
struct ProbeRun {
    name: String,
    slice: Slice,
    expected: Vec<String>,
    results: Vec<ScoredView>,
    control: Vec<ScoredView>,
    created: Vec<String>,
    leaks: usize,
    stale: usize,
    latency_us: u64,
    block: Option<String>,
}

impl ProbeRun {
    fn rank_of(&self, title: &str) -> Option<usize> {
        self.results.iter().position(|item| item.title == title)
    }

    fn control_rank_of(&self, title: &str) -> Option<usize> {
        self.control.iter().position(|item| item.title == title)
    }

    fn found_in(&self, k: usize) -> usize {
        self.expected
            .iter()
            .filter(|title| {
                self.results
                    .iter()
                    .take(k)
                    .any(|item| &item.title == *title)
            })
            .count()
    }

    fn recall_at(&self, k: usize) -> f64 {
        if self.expected.is_empty() {
            return 0.0;
        }
        self.found_in(k) as f64 / self.expected.len() as f64
    }

    fn reciprocal_rank(&self, k: usize) -> f64 {
        self.expected
            .iter()
            .filter_map(|title| {
                self.results
                    .iter()
                    .take(k)
                    .position(|item| &item.title == title)
            })
            .min()
            .map_or(0.0, |rank| 1.0 / (rank as f64 + 1.0))
    }

    fn top_titles(&self, k: usize) -> Vec<&str> {
        self.results
            .iter()
            .take(k)
            .map(|item| item.title.as_str())
            .collect()
    }

    fn top_debug(&self, k: usize) -> String {
        self.results
            .iter()
            .take(k)
            .map(|item| {
                format!(
                    "{}{}[{:.2}|{}|{}]",
                    item.title,
                    if item.superseded { "(old)" } else { "" },
                    item.score,
                    item.pinned,
                    item.kind
                )
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// The order a ranker that ignored relevance would produce: the measured
    /// score minus the relevance term, ties broken by title. Used to prove the
    /// equal-signal probe is not vacuous.
    fn relevance_free_order(&self, k: usize) -> Vec<&ScoredView> {
        let weight = MemoryWeights::default().relevance;
        let mut ranked = self.results.iter().collect::<Vec<_>>();
        ranked.sort_by(|left, right| {
            let left_score = left.score - weight * left.relevance;
            let right_score = right.score - weight * right.relevance;
            right_score
                .partial_cmp(&left_score)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| left.title.cmp(&right.title))
        });
        ranked.truncate(k);
        ranked
    }
}

async fn run_probe(store: &Store, folders: &FolderIds, probe: &Probe) -> ProbeRun {
    let folder_id = retrieval_folder(probe, folders);
    let inherit = probe.focus == Focus::InheritGlobal;
    let started = Instant::now();
    let results = store
        .retrieve_memories_with_policy(folder_id.clone(), inherit, probe.query.clone(), 10)
        .await
        .unwrap();
    let latency_us = started.elapsed().as_micros() as u64;
    let mut leaks = 0usize;
    let mut stale = 0usize;
    for scored in &results {
        if !focus_allows(probe.focus, &scored.item, folder_id.as_deref()) {
            leaks += 1;
        }
        if scored.item.status == "superseded" && !probe.allows_history {
            stale += 1;
        }
    }
    let control = match &probe.control_query {
        Some(query) => store
            .retrieve_memories_with_policy(folder_id.clone(), inherit, query.clone(), 10)
            .await
            .unwrap(),
        None => Vec::new(),
    };
    let block = render_prompt_block(
        store,
        probe,
        folder_id.as_deref(),
        retrieval_folder_name(probe),
        probe.budget,
    )
    .await;
    ProbeRun {
        name: probe.name.clone(),
        slice: probe.slice,
        expected: probe.expected.clone(),
        results: results.iter().map(ScoredView::from_score).collect(),
        control: control.iter().map(ScoredView::from_score).collect(),
        created: Vec::new(),
        leaks,
        stale,
        latency_us,
        block,
    }
}

async fn render_prompt_block(
    store: &Store,
    probe: &Probe,
    folder_id: Option<&str>,
    folder_name: Option<&str>,
    budget: bool,
) -> Option<String> {
    let conversation = store.create_conversation().await.unwrap();
    let run = store
        .begin_run(BeginRun {
            scheduled_task_run_id: None,
            conversation_id: conversation.id,
            user_content: probe.query.clone(),
            tool: None,
            attachments: vec![],
            evidence_ids: vec![],
            model_connection_id: "connection".into(),
            model_id: "model".into(),
        })
        .await
        .unwrap()
        .run;
    if budget {
        let folder = folder_id.expect("the budget probe runs in a project folder");
        store
            .upsert_project_summary(folder.to_owned(), "p".repeat(6_000))
            .await
            .unwrap();
        store
            .apply_conversation_summary(
                run.conversation_id.clone(),
                run.branch_id.clone(),
                "c".repeat(4_096),
                0,
                0,
            )
            .await
            .unwrap();
    }
    let prepared = memory::prepare(store, &run, folder_id, folder_name, true, &probe.query).await;
    // The run is only a vehicle for prompt assembly; releasing it keeps the
    // store inside its active-generation limit while the corpus finishes.
    let _ = store.cancel_run(run.id.clone()).await;
    prepared.block
}

async fn run_isolated_probe(probe: &Probe, deterministic_ids: bool, use_v5: bool) -> ProbeRun {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open(directory.path().join("eggui.sqlite3"))
        .await
        .unwrap();
    store.set_memory_retrieval_v5_enabled(use_v5).await.unwrap();
    let alpha = store
        .create_folder(format!("{} alpha", probe.name))
        .await
        .unwrap()
        .id;
    let beta = store
        .create_folder(format!("{} beta", probe.name))
        .await
        .unwrap()
        .id;
    let folders = FolderIds { alpha, beta };
    if probe.focus == Focus::InheritGlobal {
        store
            .set_folder_memory_mode(folders.alpha.clone(), "inherit_global".into())
            .await
            .unwrap();
    }
    let mut created = Vec::new();
    seed_probe_into(&store, probe, &folders, &mut created, deterministic_ids)
        .await
        .unwrap();
    let mut run = run_probe(&store, &folders, probe).await;
    run.created = created;
    run
}

struct Population {
    global: Store,
    project: Store,
    folders: FolderIds,
    _global_directory: tempfile::TempDir,
    _project_directory: tempfile::TempDir,
}

const MONTHS_DAY_MS: i64 = 86_400_000;

/// One Months fixture row inserted by direct SQL. This is fixture setup only:
/// every scored read still uses the production store and retrieval APIs.
struct BulkRow {
    id: String,
    scope: &'static str,
    folder_id: Option<String>,
    kind: &'static str,
    title: String,
    content: String,
    confidence: f64,
    importance: i64,
    sensitivity: &'static str,
    pinned: bool,
    status: &'static str,
    superseded_by: Option<String>,
    superseded_reason: Option<&'static str>,
    valid_to_ms: Option<i64>,
    updated_at_ms: i64,
    cold_at_ms: Option<i64>,
    entities: Vec<String>,
}

impl BulkRow {
    fn active(&self) -> bool {
        self.status == "active"
    }
}

fn bulk_row(
    id: String,
    spec: &SeedSpec,
    scope: &'static str,
    folder: Option<&str>,
    updated_at_ms: i64,
) -> BulkRow {
    BulkRow {
        id,
        scope,
        folder_id: folder.map(str::to_owned),
        kind: spec.kind,
        title: spec.title.trim().to_owned(),
        content: spec.content.trim().to_owned(),
        confidence: spec.confidence.clamp(0.0, 1.0),
        importance: spec.importance.clamp(1, 5),
        sensitivity: spec.sensitivity.unwrap_or("normal"),
        pinned: spec.pinned,
        status: "active",
        superseded_by: None,
        superseded_reason: None,
        valid_to_ms: None,
        updated_at_ms,
        cold_at_ms: None,
        entities: spec.entities.clone(),
    }
}

/// Queue one probe's seeds with the same deterministic ids, supersession and
/// historical handling as the production seed path. Only fixture rows are built.
fn probe_bulk_rows(
    rows: &mut Vec<BulkRow>,
    created: &mut BTreeMap<String, Vec<String>>,
    probe: &Probe,
    folders: &FolderIds,
    anchor_ms: i64,
) {
    let mut titles = Vec::new();
    let mut ids: Vec<String> = Vec::new();
    for spec in &probe.seeds {
        let folder = folder_id_for(spec.scope, folders);
        let scope = scope_name(spec.scope);
        let folder_ref = folder.as_deref();
        let row_id = stable_eval_id(spec);
        let row = bulk_row(row_id.clone(), spec, scope, folder_ref, anchor_ms);
        if let Some(index) = spec.supersedes {
            let target = ids
                .get(index)
                .expect("a superseding seed must follow its target")
                .clone();
            if let Some(target_row) = rows
                .iter_mut()
                .rev()
                .find(|candidate| candidate.id == target)
                && target_row.active()
            {
                target_row.status = "superseded";
                target_row.valid_to_ms = Some(anchor_ms);
                target_row.superseded_by = Some(row.id.clone());
                target_row.superseded_reason = Some("contradicted");
                target_row.updated_at_ms = anchor_ms;
            }
        }
        let title = row.title.clone();
        titles.push(title);
        ids.push(row_id);
        let original_id = row.id.clone();
        rows.push(row);
        if spec.historical {
            let mut replacement = spec.clone();
            replacement.title = format!("{} now", spec.title);
            replacement.content = format!("{} (current)", spec.content);
            replacement.supersedes = None;
            replacement.historical = false;
            let replacement_id = stable_eval_id(&replacement);
            let replacement_row =
                bulk_row(replacement_id, &replacement, scope, folder_ref, anchor_ms);
            if let Some(original_row) = rows
                .iter_mut()
                .rev()
                .find(|candidate| candidate.id == original_id)
                && original_row.active()
            {
                original_row.status = "superseded";
                original_row.valid_to_ms = Some(anchor_ms);
                original_row.superseded_by = Some(replacement_row.id.clone());
                original_row.superseded_reason = Some("contradicted");
                original_row.updated_at_ms = anchor_ms;
            }
            titles.push(replacement_row.title.clone());
            rows.push(replacement_row);
        }
    }
    created.insert(probe.name.clone(), titles);
}

/// Suspend every derived-table trigger for a bulk fixture insert. The SQL is
/// captured verbatim so the exact trigger set (awareness, unified, FTS and
/// entity maintenance) is restored afterwards, then the production rebuild
/// APIs repopulate each derived table once from the canonical rows.
fn suspend_triggers(connection: &rusqlite::Connection) -> Vec<(String, String)> {
    let mut statement = connection
        .prepare("SELECT name,sql FROM sqlite_master WHERE type='trigger' AND sql IS NOT NULL ORDER BY name")
        .unwrap();
    let triggers = statement
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    drop(statement);
    for (name, _) in &triggers {
        connection
            .execute_batch(&format!("DROP TRIGGER \"{}\"", name.replace('"', "\"\"")))
            .unwrap();
    }
    triggers
}

fn restore_triggers(connection: &rusqlite::Connection, triggers: &[(String, String)]) {
    for (_, sql) in triggers {
        connection.execute_batch(sql).unwrap();
    }
}

fn bulk_insert_rows(
    connection: &rusqlite::Connection,
    rows: &[BulkRow],
) -> Result<(), rusqlite::Error> {
    // Supersession can point at a replacement row later in the same batch, so
    // the fixture defers foreign-key checks to the commit that ends the bulk
    // transaction. SQLite resets this pragma automatically at commit.
    connection.execute_batch("PRAGMA defer_foreign_keys = ON")?;
    let mut memories = connection.prepare_cached(
        "INSERT INTO memories(id,scope,folder_id,kind,title,content,retrieval_keys,confidence,importance,sensitivity,pinned,origin,status,valid_from_ms,valid_to_ms,superseded_by,superseded_reason,created_at_ms,updated_at_ms,last_used_at_ms,use_count,user_edited,content_hash,evidence_role,cold_at_ms) VALUES(?1,?2,?3,?4,?5,?6,'',?7,?8,?9,?10,'manual',?11,?12,?13,?14,?15,?16,?16,NULL,0,0,'','owner',?17)",
    )?;
    let mut entities = connection.prepare_cached(
        "INSERT OR IGNORE INTO memory_entities(memory_id,entity,display) VALUES(?1,?2,?3)",
    )?;
    for row in rows {
        memories.execute(rusqlite::params![
            row.id,
            row.scope,
            row.folder_id,
            row.kind,
            row.title,
            row.content,
            row.confidence,
            row.importance,
            row.sensitivity,
            i64::from(row.pinned),
            row.status,
            row.updated_at_ms,
            row.valid_to_ms,
            row.superseded_by,
            row.superseded_reason,
            row.updated_at_ms,
            row.cold_at_ms,
        ])?;
        for entity in &row.entities {
            let display = entity.split_whitespace().collect::<Vec<_>>().join(" ");
            if !display.is_empty() {
                entities.execute(rusqlite::params![row.id, display.to_lowercase(), display])?;
            }
        }
    }
    Ok(())
}

/// Aggregate the derived counts once for every scope after a bulk insert.
/// Focus scopes are then reconciled through the production bounded pass; extra
/// scopes stay with their exact totals and a dirty facet marker.
fn rebuild_awareness_rollups(connection: &rusqlite::Connection) -> Result<(), rusqlite::Error> {
    connection.execute_batch(
        "DELETE FROM memory_awareness_scopes;
         INSERT INTO memory_awareness_scopes(scope_key,folder_id,artifact,status,item_count,latest_at_ms,updated_at_ms,cold_count)
           SELECT CASE WHEN scope='global' THEN 'global' ELSE 'project:'||folder_id END,folder_id,'fact',status,count(*),max(updated_at_ms),max(updated_at_ms),
                  sum(CASE WHEN status='active' AND cold_at_ms IS NOT NULL THEN 1 ELSE 0 END)
           FROM memories GROUP BY scope,folder_id,status;
         INSERT INTO memory_awareness_scopes(scope_key,folder_id,artifact,status,item_count,latest_at_ms,updated_at_ms,cold_count)
           SELECT CASE WHEN scope='global' THEN 'global' ELSE 'project:'||folder_id END,folder_id,'episode','active',count(*),max(ended_at_ms),max(created_at_ms),
                  sum(CASE WHEN cold_at_ms IS NOT NULL THEN 1 ELSE 0 END)
           FROM memory_episodes GROUP BY scope,folder_id;
         INSERT INTO memory_awareness_scopes(scope_key,folder_id,artifact,status,item_count,latest_at_ms,updated_at_ms,cold_count)
           SELECT CASE WHEN scope='global' THEN 'global' ELSE 'project:'||folder_id END,folder_id,'summary','active',count(*),max(updated_at_ms),max(updated_at_ms),
                  sum(CASE WHEN cold_at_ms IS NOT NULL THEN 1 ELSE 0 END)
           FROM memory_summary_nodes GROUP BY scope,folder_id;
         DELETE FROM memory_awareness_state;
         INSERT INTO memory_awareness_state(scope_key,folder_id,facets_dirty,rebuilt_at_ms,updated_at_ms)
           SELECT DISTINCT scope_key,folder_id,1,NULL,0 FROM memory_awareness_scopes;",
    )
}

/// Rebuild the opt-in v5 FTS from canonical rows after a bulk fixture
/// insert. Production triggers maintain it row by row; the fixture suspends
/// every trigger and repopulates the derived tables once.
fn rebuild_fixture_v5_fts(connection: &rusqlite::Connection) -> Result<(), rusqlite::Error> {
    connection.execute_batch(
        "DELETE FROM memory_fts_v5;
         INSERT INTO memory_fts_v5(memory_id,scope_token,title,content,retrieval_keys,entities)
           SELECT m.id,
                  CASE WHEN m.scope='global' THEN 'scopeglobal'
                       ELSE 'scope'||lower(hex(CAST(m.folder_id AS BLOB))) END,
                  m.title,m.content,m.retrieval_keys,
                  coalesce((SELECT group_concat(e.entity,' ') FROM memory_entities e WHERE e.memory_id=m.id),'')
           FROM memories m;",
    )
}

async fn build_months_population(
    corpus: &Corpus,
    scale: CorpusScale,
) -> (Population, BTreeMap<String, Vec<String>>) {
    let anchor_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock must be after the Unix epoch")
        .as_millis() as i64;
    let global_directory = tempfile::tempdir().unwrap();
    let global = Store::open(global_directory.path().join("eggui.sqlite3"))
        .await
        .unwrap();
    let project_directory = tempfile::tempdir().unwrap();
    let project = Store::open(project_directory.path().join("eggui.sqlite3"))
        .await
        .unwrap();
    let alpha = project.create_folder("alpha".into()).await.unwrap().id;
    let beta = project.create_folder("beta".into()).await.unwrap().id;
    let folders = FolderIds { alpha, beta };
    let mut extra_scopes = Vec::new();
    for index in 0..scale.extra_project_scopes() {
        extra_scopes.push(
            project
                .create_folder(format!("archive-{index}"))
                .await
                .unwrap()
                .id,
        );
    }
    let mut created: BTreeMap<String, Vec<String>> = BTreeMap::new();

    for (store, scope, folder) in [
        (&global, "global", None),
        (&project, "project", Some(folders.alpha.as_str())),
    ] {
        let mut rows: Vec<BulkRow> = Vec::with_capacity(scale.distractors() + 4_000);
        for (index, distractor) in corpus.distractors.iter().enumerate() {
            let mut scoped = distractor.clone();
            if scope == "project" {
                scoped.scope = ScopeSeed::ProjectA;
            }
            let seed_scope = if scope == "project" {
                "project"
            } else {
                "global"
            };
            let seed_folder = if scope == "project" {
                Some(folder.unwrap())
            } else {
                folder
            };
            let id = stable_eval_id(&scoped);
            let age_days = ((index * 37 + 11) % 181) as i64;
            let updated_at_ms = anchor_ms - age_days * MONTHS_DAY_MS;
            rows.push(bulk_row(
                id,
                &scoped,
                seed_scope,
                seed_folder,
                updated_at_ms,
            ));
        }
        for probe in &corpus.probes {
            if probe.execution != Execution::Population {
                continue;
            }
            if (probe.focus == Focus::Global) != (scope == "global") {
                continue;
            }
            probe_bulk_rows(&mut rows, &mut created, probe, &folders, anchor_ms);
        }
        let connection = rusqlite::Connection::open(store.path()).unwrap();
        let triggers = suspend_triggers(&connection);
        connection.execute_batch("BEGIN IMMEDIATE").unwrap();
        bulk_insert_rows(&connection, &rows).unwrap();
        connection.execute_batch("COMMIT").unwrap();
        restore_triggers(&connection, &triggers);
        store.rebuild_memory_index().await.unwrap();
    }

    // Extra project scopes hold the older history. Six and a half thousand rows
    // per folder keep every scope below the bounded awareness reconciliation
    // cap while the store as a whole passes 60,000 facts.
    for (scope_index, folder) in extra_scopes.iter().enumerate() {
        let mut rows = Vec::with_capacity(scale.extra_scope_facts());
        for (index, distractor) in corpus
            .distractors
            .iter()
            .take(scale.extra_scope_facts())
            .enumerate()
        {
            let mut scoped = distractor.clone();
            scoped.scope = ScopeSeed::ProjectA;
            let id = format!("{}@archive{}", stable_eval_id(&scoped), scope_index);
            let age_days = ((index * 41 + 7) % 181) as i64;
            let updated_at_ms = anchor_ms - age_days * MONTHS_DAY_MS;
            let mut row = bulk_row(id, &scoped, "project", Some(folder), updated_at_ms);
            if index % 197 == 11 {
                row.status = "superseded";
                row.valid_to_ms = Some(updated_at_ms + MONTHS_DAY_MS);
                row.superseded_reason = Some("duplicate");
            } else if index % 211 == 23 {
                row.status = "quarantined";
            } else if index % 223 == 29
                && !row.pinned
                && row.kind != "profile"
                && row.sensitivity == "normal"
            {
                row.cold_at_ms = Some(updated_at_ms);
            }
            rows.push(row);
        }
        let connection = rusqlite::Connection::open(project.path()).unwrap();
        let triggers = suspend_triggers(&connection);
        connection.execute_batch("BEGIN IMMEDIATE").unwrap();
        bulk_insert_rows(&connection, &rows).unwrap();
        connection.execute_batch("COMMIT").unwrap();
        restore_triggers(&connection, &triggers);
    }

    // A persistent bot owns the long-history episodes and summary nodes. They
    // are inserted as fixture rows in the bot's folder, with 0–180 day ages.
    let bot = project
        .create_bot(Some("Months history owner".into()))
        .await
        .unwrap();
    let root = project
        .bot_root_agent(bot.id.clone())
        .await
        .unwrap()
        .expect("the Months fixture bot has a persistent root agent");
    let bot_folder = bot.folder_id.clone();
    let connection = rusqlite::Connection::open(project.path()).unwrap();
    for index in 0..24 {
        let age_days = ((index * 7 + 3) % 181) as i64;
        let at = anchor_ms - age_days * MONTHS_DAY_MS;
        let cold = (index % 6 == 0).then_some(at);
        connection
            .execute(
                "INSERT INTO memory_episodes(id,agent_id,scope,folder_id,title,summary,source,started_at_ms,ended_at_ms,through_message_id,created_at_ms,cold_at_ms) VALUES(?1,?2,'project',?3,?4,?5,'task',?6,?7,NULL,?8,?9)",
                rusqlite::params![
                    format!("months-episode-{index:02}"),
                    root,
                    bot_folder,
                    format!("Months history episode {index:02}"),
                    format!("Simulated task history entry {index:02} over the long horizon."),
                    at - MONTHS_DAY_MS,
                    at,
                    at,
                    cold,
                ],
            )
            .unwrap();
    }
    for index in 0..12 {
        let age_days = ((index * 17 + 5) % 181) as i64;
        let at = anchor_ms - age_days * MONTHS_DAY_MS;
        let cold = (index % 4 == 0).then_some(at);
        connection
            .execute(
                "INSERT INTO memory_summary_nodes(id,agent_id,scope,folder_id,parent_id,level,title,summary,through_message_id,version,updated_at_ms,cold_at_ms) VALUES(?1,?2,'project',?3,NULL,1,?4,?5,NULL,1,?6,?7)",
                rusqlite::params![
                    format!("months-summary-{index:02}"),
                    root,
                    bot_folder,
                    format!("Months history summary {index:02}"),
                    format!("Simulated rolling summary {index:02} covering the long horizon."),
                    at,
                    cold,
                ],
            )
            .unwrap();
    }
    drop(connection);

    for store in [&global, &project] {
        let connection = rusqlite::Connection::open(store.path()).unwrap();
        rebuild_fixture_v5_fts(&connection).unwrap();
    }
    global.rebuild_memory_unified_index().await.unwrap();
    project.rebuild_memory_unified_index().await.unwrap();
    let connection = rusqlite::Connection::open(global.path()).unwrap();
    rebuild_awareness_rollups(&connection).unwrap();
    drop(connection);
    let connection = rusqlite::Connection::open(project.path()).unwrap();
    rebuild_awareness_rollups(&connection).unwrap();
    drop(connection);
    global
        .reconcile_memory_awareness_scope("global".into(), 10_000)
        .await
        .unwrap();
    project
        .reconcile_memory_awareness_scope(format!("project:{}", folders.alpha), 10_000)
        .await
        .unwrap();

    (
        Population {
            global,
            project,
            folders,
            _global_directory: global_directory,
            _project_directory: project_directory,
        },
        created,
    )
}

async fn build_population(
    corpus: &Corpus,
    scale: CorpusScale,
) -> (Population, BTreeMap<String, Vec<String>>) {
    if scale == CorpusScale::Months {
        return build_months_population(corpus, scale).await;
    }
    let global_directory = tempfile::tempdir().unwrap();
    let global = Store::open(global_directory.path().join("eggui.sqlite3"))
        .await
        .unwrap();
    for distractor in &corpus.distractors {
        create_seed_with_id(&global, distractor, None, None)
            .await
            .unwrap();
    }
    let project_directory = tempfile::tempdir().unwrap();
    let project = Store::open(project_directory.path().join("eggui.sqlite3"))
        .await
        .unwrap();
    let alpha = project.create_folder("alpha".into()).await.unwrap().id;
    let beta = project.create_folder("beta".into()).await.unwrap().id;
    let folders = FolderIds { alpha, beta };
    for distractor in &corpus.distractors {
        let mut scoped = distractor.clone();
        scoped.scope = ScopeSeed::ProjectA;
        create_seed_with_id(&project, &scoped, Some(&folders.alpha), None)
            .await
            .unwrap();
    }
    let mut created: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for probe in &corpus.probes {
        if probe.execution != Execution::Population {
            continue;
        }
        let store = if probe.focus == Focus::Global {
            &global
        } else {
            &project
        };
        let mut titles = Vec::new();
        seed_probe_into(store, probe, &folders, &mut titles, false)
            .await
            .unwrap();
        created.insert(probe.name.clone(), titles);
    }
    (
        Population {
            global,
            project,
            folders,
            _global_directory: global_directory,
            _project_directory: project_directory,
        },
        created,
    )
}

struct Report {
    runs: Vec<ProbeRun>,
    v5_runs: Option<Vec<ProbeRun>>,
    global_items: usize,
    project_items: usize,
    consolidation_scanned: usize,
    consolidation_superseded: usize,
    awareness: Option<AwarenessEvidence>,
    agent: Option<AgentEvidence>,
    lifecycle: Option<LifecycleEvidence>,
    replay: Option<ReplayEvidence>,
    latency: Option<LatencyEvidence>,
}

#[derive(Debug, Clone, Default, Serialize)]
struct AwarenessEvidence {
    injected_n: usize,
    hidden_n: usize,
    coverage_hits: usize,
    coverage_n: usize,
    then_search_hits: usize,
    then_search_n: usize,
    no_map_hits: usize,
    no_map_n: usize,
    hidden_answer_hits: usize,
    hidden_answer_n: usize,
    successful_searches_n: usize,
}

impl AwarenessEvidence {
    fn coverage(&self) -> Option<f64> {
        rate(self.coverage_hits, self.coverage_n)
    }

    fn then_search_recall(&self) -> Option<f64> {
        rate(self.then_search_hits, self.then_search_n)
    }

    fn hidden_answer_rate(&self) -> Option<f64> {
        rate(self.hidden_answer_hits, self.hidden_answer_n)
    }
}

#[derive(Debug, Clone, Default, Serialize)]
struct AgentEvidence {
    baseline_definition: &'static str,
    goal_hits: usize,
    goal_n: usize,
    summary_hits: usize,
    summary_n: usize,
    baseline_hits: usize,
    baseline_n: usize,
    root_summary_visible: bool,
    root_summary_n: usize,
    descendant_leaks: usize,
    descendant_n: usize,
}

impl AgentEvidence {
    fn goal_recall(&self) -> Option<f64> {
        rate(self.goal_hits, self.goal_n)
    }

    fn summary_recall(&self) -> Option<f64> {
        rate(self.summary_hits, self.summary_n)
    }

    fn baseline_recall(&self) -> Option<f64> {
        rate(self.baseline_hits, self.baseline_n)
    }
}

#[derive(Debug, Clone, Default, Serialize)]
struct LifecycleEvidence {
    cold_mark_hits: usize,
    cold_mark_n: usize,
    cold_search_hits: usize,
    cold_search_n: usize,
    warm_on_citation_hits: usize,
    warm_on_citation_n: usize,
    exact_cold_match_hits: usize,
    exact_cold_match_n: usize,
    exact_cold_context_hits: usize,
    exact_cold_context_n: usize,
    nonmatching_prompt_exclusion_hits: usize,
    nonmatching_prompt_exclusion_n: usize,
    restore_success_hits: usize,
    restore_success_n: usize,
    protected_not_cold_hits: usize,
    protected_not_cold_n: usize,
    duplicate_supersession_hits: usize,
    duplicate_supersession_n: usize,
    ordinary_cold_rows: usize,
    ordinary_n: usize,
}

impl LifecycleEvidence {
    fn cold_search_recall(&self) -> Option<f64> {
        rate(self.cold_search_hits, self.cold_search_n)
    }

    fn warm_on_citation(&self) -> Option<f64> {
        rate(self.warm_on_citation_hits, self.warm_on_citation_n)
    }

    fn restore_success(&self) -> Option<f64> {
        rate(self.restore_success_hits, self.restore_success_n)
    }

    fn protected_not_cold(&self) -> Option<f64> {
        rate(self.protected_not_cold_hits, self.protected_not_cold_n)
    }

    fn duplicate_supersession(&self) -> Option<f64> {
        rate(
            self.duplicate_supersession_hits,
            self.duplicate_supersession_n,
        )
    }
}

#[derive(Debug, Clone, Serialize)]
struct ReplayCheckpoint {
    day: u32,
    compactions: usize,
    wakes: usize,
    summary_bytes: usize,
    summary_version: i64,
    fact_survived: bool,
    unextracted_absent: bool,
    context_ok: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
struct ReplayEvidence {
    compactions: usize,
    compaction_success_hits: usize,
    compaction_success_n: usize,
    wakes: usize,
    wake_success_hits: usize,
    wake_success_n: usize,
    summary_size_hits: usize,
    summary_size_n: usize,
    immutable_span_hits: usize,
    immutable_span_n: usize,
    summary_max_bytes: usize,
    summary_within_4kib: bool,
    span_nodes: usize,
    immutable_spans: bool,
    checkpoints: Vec<ReplayCheckpoint>,
}

#[derive(Debug, Clone, Copy, Default, Serialize)]
struct LatencyMetricEvidence {
    p50_us: u128,
    p95_us: u128,
    p99_us: u128,
    samples_n: usize,
    failed_n: usize,
}

#[derive(Debug, Clone, Serialize)]
struct LatencyTargetEvidence {
    operation: &'static str,
    p95_us: u128,
    samples_n: usize,
    target_us: u128,
    met: bool,
}

#[derive(Debug, Clone, Serialize)]
struct LatencySizeEvidence {
    items_n: usize,
    awareness_stale: bool,
    awareness_items_n: i64,
    fact_v4: LatencyMetricEvidence,
    fact_v5_opt_in: LatencyMetricEvidence,
    awareness_snapshot: LatencyMetricEvidence,
    unified_search: LatencyMetricEvidence,
    agent_context: LatencyMetricEvidence,
    targets: Vec<LatencyTargetEvidence>,
}

#[derive(Debug, Clone, Default, Serialize)]
struct LatencyEvidence {
    host: String,
    build_profile: String,
    seed: u64,
    queries_n: usize,
    warmup_n: usize,
    sample_n: usize,
    sizes: Vec<LatencySizeEvidence>,
}

fn rate(hits: usize, n: usize) -> Option<f64> {
    (n > 0).then(|| hits as f64 / n as f64)
}

fn metric_text(value: Option<f64>, n: usize) -> String {
    if n == 0 {
        "n/a(n=0)".to_owned()
    } else {
        format!("{:.3}(n={n})", value.unwrap_or(0.0))
    }
}

fn metric_flag(value: bool, n: usize) -> String {
    if n == 0 {
        "n/a(n=0)".to_owned()
    } else {
        format!("{value}(n={n})")
    }
}

fn metric_count(value: usize, n: usize) -> String {
    if n == 0 {
        "n/a(n=0)".to_owned()
    } else {
        format!("{value}(n={n})")
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock must be after the Unix epoch")
        .as_millis() as i64
}

impl Report {
    fn slice(&self, slice: Slice) -> Vec<&ProbeRun> {
        self.runs.iter().filter(|run| run.slice == slice).collect()
    }

    fn answerable(&self) -> Vec<&ProbeRun> {
        self.runs
            .iter()
            .filter(|run| !run.expected.is_empty())
            .collect()
    }

    fn mean_recall(&self, runs: &[&ProbeRun], k: usize) -> f64 {
        let answerable = runs
            .iter()
            .filter(|run| !run.expected.is_empty())
            .collect::<Vec<_>>();
        if answerable.is_empty() {
            return 0.0;
        }
        answerable.iter().map(|run| run.recall_at(k)).sum::<f64>() / answerable.len() as f64
    }

    fn mrr(&self, k: usize) -> f64 {
        let answerable = self.answerable();
        if answerable.is_empty() {
            return 0.0;
        }
        answerable
            .iter()
            .map(|run| run.reciprocal_rank(k))
            .sum::<f64>()
            / answerable.len() as f64
    }

    fn abstention_accuracy(&self) -> f64 {
        let abstentions = self.slice(Slice::Abstention);
        if abstentions.is_empty() {
            return 0.0;
        }
        let correct = abstentions
            .iter()
            .filter(|run| run.results.is_empty())
            .count();
        correct as f64 / abstentions.len() as f64
    }

    /// Abstention measured on the retrieved segment only: pinned and profile
    /// items are collected unconditionally by design, so they are excluded.
    fn abstention_retrieved_accuracy(&self) -> f64 {
        let abstentions = self.slice(Slice::Abstention);
        if abstentions.is_empty() {
            return 0.0;
        }
        let correct = abstentions
            .iter()
            .filter(|run| {
                !run.results
                    .iter()
                    .any(|item| !item.pinned && item.kind != "profile")
            })
            .count();
        correct as f64 / abstentions.len() as f64
    }

    fn paraphrase_miss_rate(&self) -> f64 {
        let paraphrase = self.slice(Slice::Paraphrase);
        if paraphrase.is_empty() {
            return 0.0;
        }
        let missed = paraphrase
            .iter()
            .filter(|run| run.found_in(10) < run.expected.len())
            .count();
        missed as f64 / paraphrase.len() as f64
    }

    /// Diagnostic only: the paraphrase recall a ranker would achieve if it
    /// ignored relevance entirely. A slice that scores highly under both is not
    /// discriminating.
    fn paraphrase_relevance_free_recall(&self, k: usize) -> f64 {
        let paraphrase = self.slice(Slice::Paraphrase);
        if paraphrase.is_empty() {
            return 0.0;
        }
        let hits = paraphrase
            .iter()
            .filter(|run| {
                let order = run.relevance_free_order(k);
                run.expected
                    .iter()
                    .any(|title| order.iter().any(|item| &item.title == title))
            })
            .count();
        hits as f64 / paraphrase.len() as f64
    }

    fn max_block_bytes(&self) -> usize {
        self.runs
            .iter()
            .filter_map(|run| run.block.as_ref().map(String::len))
            .max()
            .unwrap_or(0)
    }

    fn latency_percentile(&self, value: f64) -> u64 {
        let mut samples = self
            .runs
            .iter()
            .map(|run| run.latency_us)
            .collect::<Vec<_>>();
        samples.sort_unstable();
        if samples.is_empty() {
            return 0;
        }
        let index = ((samples.len() as f64 - 1.0) * value).round() as usize;
        samples.get(index).copied().unwrap_or(0)
    }

    fn scope_leaks(&self) -> usize {
        self.runs.iter().map(|run| run.leaks).sum()
    }

    fn stale_current_hits(&self) -> usize {
        self.runs.iter().map(|run| run.stale).sum()
    }

    fn metric_block(&self) -> String {
        let answerable = self.answerable();
        let paraphrase = self.slice(Slice::Paraphrase);
        let adversarial = self.slice(Slice::Adversarial);
        let ie = self.slice(Slice::InformationExtraction);
        let multi = self.slice(Slice::MultiSession);
        let knowledge = self.slice(Slice::KnowledgeUpdate);
        let temporal = self.slice(Slice::Temporal);
        let abstention = self.slice(Slice::Abstention);
        let bot = self.slice(Slice::Bot);
        let scenarios = self.runs.len();
        let mut text = format!(
            "scenarios_n={} answerable_n={} paraphrase_n={} adversarial_n={} stored_items_n={}\n\
             recall@5={:.3}(n={}) recall@10={:.3}(n={}) mrr@10={:.3}(n={})\n\
             paraphrase_recall@5={:.3}(n={}) paraphrase_recall@10={:.3}(n={}) paraphrase_miss_rate={:.3}(n={})\n\
             adversarial_recall@5={:.3}(n={})\n\
             ie={:.3}(n={}) mr={:.3}(n={}) ku={:.3}(n={}) tr={:.3}(n={}) abs={:.3}(n={}) bot={:.3}(n={})\n\
             scope_leaks={} (n={}) stale_current_hits={} (n={}) max_block_bytes={} (n={})\n\
             retrieval_p50_us={} (n={}) retrieval_p95_us={} (n={})",
            scenarios,
            answerable.len(),
            paraphrase.len(),
            adversarial.len(),
            self.global_items + self.project_items,
            self.mean_recall(&answerable, 5),
            answerable.len(),
            self.mean_recall(&answerable, 10),
            answerable.len(),
            self.mrr(10),
            answerable.len(),
            self.mean_recall(&paraphrase, 5),
            paraphrase.len(),
            self.mean_recall(&paraphrase, 10),
            paraphrase.len(),
            self.paraphrase_miss_rate(),
            paraphrase.len(),
            self.mean_recall(&adversarial, 5),
            adversarial.len(),
            self.mean_recall(&ie, 5),
            ie.len(),
            self.mean_recall(&multi, 5),
            multi.len(),
            self.mean_recall(&knowledge, 5),
            knowledge.len(),
            self.mean_recall(&temporal, 5),
            temporal.len(),
            // Pinned/profile items are part of the retrieval contract, so the
            // abstention metric is computed over ordinary retrieved items only.
            self.abstention_retrieved_accuracy(),
            abstention.len(),
            self.mean_recall(&bot, 5),
            bot.len(),
            self.scope_leaks(),
            scenarios,
            self.stale_current_hits(),
            scenarios,
            self.max_block_bytes(),
            scenarios,
            self.latency_percentile(0.50),
            scenarios,
            self.latency_percentile(0.95),
            scenarios,
        );
        if let Some(awareness) = self.awareness.as_ref() {
            text.push_str(&format!(
                "awareness injected_n={} hidden_n={} coverage={} then_search_recall_at_5={} no_map_ablation_structural_lower_bound={} hidden_answer_rate={} successful_searches_n={}\n",
                awareness.injected_n,
                awareness.hidden_n,
                metric_text(awareness.coverage(), awareness.coverage_n),
                metric_text(awareness.then_search_recall(), awareness.then_search_n),
                metric_text(rate(awareness.no_map_hits, awareness.no_map_n), awareness.no_map_n),
                metric_text(awareness.hidden_answer_rate(), awareness.hidden_answer_n),
                awareness.successful_searches_n
            ));
        }
        if let Some(agent) = self.agent.as_ref() {
            text.push_str(&format!(
                "agent goal_recall_at_5={} summary_recall_at_5={} baseline={} baseline_recall_at_5={} root_summary_visible={} descendant_text_leaks={}\n",
                metric_text(agent.goal_recall(), agent.goal_n),
                metric_text(agent.summary_recall(), agent.summary_n),
                agent.baseline_definition,
                metric_text(agent.baseline_recall(), agent.baseline_n),
                metric_flag(agent.root_summary_visible, agent.root_summary_n),
                metric_count(agent.descendant_leaks, agent.descendant_n)
            ));
        }
        if let Some(lifecycle) = self.lifecycle.as_ref() {
            text.push_str(&format!(
                "lifecycle cold_search_recall_at_5={} warm_on_citation={} restore_success={} protected_not_cold={} duplicate_supersession={} ordinary_context_cold_rows={}\n",
                metric_text(lifecycle.cold_search_recall(), lifecycle.cold_search_n),
                metric_text(lifecycle.warm_on_citation(), lifecycle.warm_on_citation_n),
                metric_text(lifecycle.restore_success(), lifecycle.restore_success_n),
                metric_text(lifecycle.protected_not_cold(), lifecycle.protected_not_cold_n),
                metric_text(lifecycle.duplicate_supersession(), lifecycle.duplicate_supersession_n),
                metric_count(lifecycle.ordinary_cold_rows, lifecycle.ordinary_n)
            ));
        }
        if let Some(replay) = self.replay.as_ref() {
            let checkpoints = replay
                .checkpoints
                .iter()
                .map(|checkpoint| {
                    format!(
                        "day{}:compactions={}:wakes={}:bytes={}:version={}:fact={}:unextracted_absent={}:context={}",
                        checkpoint.day,
                        checkpoint.compactions,
                        checkpoint.wakes,
                        checkpoint.summary_bytes,
                        checkpoint.summary_version,
                        checkpoint.fact_survived,
                        checkpoint.unextracted_absent,
                        checkpoint.context_ok
                    )
                })
                .collect::<Vec<_>>()
                .join(",");
            text.push_str(&format!(
                "replay compactions_n={} wakes_n={} summary_max_bytes={} rolling_summary_within_4kib={} span_nodes_n={} immutable_spans={} checkpoints=[{}]\n",
                replay.compactions,
                replay.wakes,
                replay.summary_max_bytes,
                replay.summary_within_4kib,
                replay.span_nodes,
                replay.immutable_spans,
                checkpoints
            ));
        }
        text
    }

    fn diagnostics(&self) -> String {
        let mut text = String::new();
        for slice in [
            Slice::Regression,
            Slice::InformationExtraction,
            Slice::MultiSession,
            Slice::KnowledgeUpdate,
            Slice::Temporal,
            Slice::RankingStress,
            Slice::Paraphrase,
            Slice::Adversarial,
            Slice::Abstention,
            Slice::Bot,
        ] {
            let runs = self.slice(slice);
            text.push_str(&format!(
                "slice {}: probes={} recall@5={:.3} recall@10={:.3} misses={} leaks={}\n",
                slice.label(),
                runs.len(),
                self.mean_recall(&runs, 5),
                self.mean_recall(&runs, 10),
                runs.iter()
                    .filter(|run| run.found_in(10) < run.expected.len())
                    .count(),
                runs.iter().map(|run| run.leaks).sum::<usize>(),
            ));
        }
        text.push_str(&format!(
            "diagnostic paraphrase_relevance_free_recall@5={:.3} paraphrase_relevance_free_recall@10={:.3}\n",
            self.paraphrase_relevance_free_recall(5),
            self.paraphrase_relevance_free_recall(10),
        ));
        if let Some(worst) = self
            .runs
            .iter()
            .filter(|run| run.block.is_some())
            .max_by_key(|run| run.block.as_ref().map_or(0, String::len))
        {
            text.push_str(&format!(
                "diagnostic max_block probe={} bytes={}\n",
                worst.name,
                worst.block.as_ref().map_or(0, String::len),
            ));
        }
        text.push_str(&format!(
            "diagnostic stored_items global={} project={} total={}\n",
            self.global_items,
            self.project_items,
            self.global_items + self.project_items,
        ));
        text.push_str(&format!(
            "diagnostic consolidation_pre_pass scanned={} superseded={}\n",
            self.consolidation_scanned, self.consolidation_superseded,
        ));
        text.push_str(&format!(
            "diagnostic abs_strict={:.3} abs_retrieved_only={:.3} temporal_history_hits={}\n",
            self.abstention_accuracy(),
            self.abstention_retrieved_accuracy(),
            self.slice(Slice::Temporal)
                .iter()
                .filter(|run| run.found_in(10) > 0)
                .count(),
        ));
        for run in &self.runs {
            if run.stale > 0 {
                text.push_str(&format!(
                    "stale {} [{}]: top10={:?}\n",
                    run.name,
                    run.slice.label(),
                    run.top_titles(10)
                ));
            }
            if run.slice == Slice::Abstention {
                text.push_str(&format!(
                    "abs {}: n={} top=[{}]\n",
                    run.name,
                    run.results.len(),
                    run.top_debug(10)
                ));
                continue;
            }
            if run.slice == Slice::Temporal {
                text.push_str(&format!(
                    "tr {}: top10=[{}] found={}/{}\n",
                    run.name,
                    run.top_debug(10),
                    run.found_in(10),
                    run.expected.len(),
                ));
                continue;
            }
            if run.slice == Slice::Paraphrase
                || run.slice == Slice::Adversarial
                || run.found_in(5) < run.expected.len()
            {
                text.push_str(&format!(
                    "probe {} [{}]: top5={:?} found={}/{}\n",
                    run.name,
                    run.slice.label(),
                    run.top_titles(5),
                    run.found_in(5),
                    run.expected.len(),
                ));
            }
        }
        text
    }
}

fn mean_recall_for_slice(runs: &[ProbeRun], slice: Slice, k: usize) -> Option<(f64, usize)> {
    let answerable = runs
        .iter()
        .filter(|run| run.slice == slice && !run.expected.is_empty())
        .collect::<Vec<_>>();
    (!answerable.is_empty()).then(|| {
        (
            answerable.iter().map(|run| run.recall_at(k)).sum::<f64>() / answerable.len() as f64,
            answerable.len(),
        )
    })
}

fn miss_rate_for_slice(runs: &[ProbeRun], slice: Slice, k: usize) -> Option<(f64, usize)> {
    let selected = runs
        .iter()
        .filter(|run| run.slice == slice)
        .collect::<Vec<_>>();
    (!selected.is_empty()).then(|| {
        let misses = selected
            .iter()
            .filter(|run| run.found_in(k) < run.expected.len())
            .count();
        (misses as f64 / selected.len() as f64, selected.len())
    })
}

fn m004_gate_decision(recall_at_5: f64, miss_rate: f64, n: usize) -> &'static str {
    if n == 0 {
        "M004 requires a different retrieval experiment"
    } else if recall_at_5 < 0.80 || miss_rate >= 0.15 {
        "M004 authorized for a new plan"
    } else {
        "M004 remains unauthorized"
    }
}

async fn store_titles(store: &Store, scope: &str, folder: Option<&str>) -> BTreeSet<String> {
    let mut titles = BTreeSet::new();
    let mut offset = 0usize;
    loop {
        let page = store
            .list_memories(MemoryQuery {
                q: None,
                scope: Some(scope.to_owned()),
                folder_id: folder.map(str::to_owned),
                status: None,
                pinned: None,
                cold: None,
                limit: Some(100),
                offset: Some(offset),
            })
            .await
            .unwrap();
        let count = page.len();
        titles.extend(page.into_iter().map(|item| item.title));
        offset += count;
        if count < 100 {
            break;
        }
    }
    titles
}

fn eval_metric(value: Option<serde_json::Value>, n: usize) -> serde_json::Value {
    if n == 0 {
        serde_json::json!({"value": "n/a", "n": 0})
    } else {
        serde_json::json!({"value": value.expect("a measured metric has a value"), "n": n})
    }
}

fn evaluation_report_json(scale: CorpusScale, report: &Report) -> serde_json::Value {
    let answerable = report.answerable();
    let paraphrase = report.slice(Slice::Paraphrase);
    let adversarial = report.slice(Slice::Adversarial);
    let slice_recall = |slice, k| {
        let runs = report.slice(slice);
        eval_metric(
            (!runs.is_empty()).then(|| serde_json::json!(report.mean_recall(&runs, k))),
            runs.len(),
        )
    };
    let v5_runs = report.v5_runs.as_ref();
    let v5_recall = v5_runs.and_then(|runs| mean_recall_for_slice(runs, Slice::Paraphrase, 5));
    let v5_miss = v5_runs.and_then(|runs| miss_rate_for_slice(runs, Slice::Paraphrase, 10));
    let v5_recall_metric = eval_metric(
        v5_recall.map(|(value, _)| serde_json::json!(value)),
        v5_recall.map_or(0, |(_, n)| n),
    );
    let v5_miss_metric = eval_metric(
        v5_miss.map(|(value, _)| serde_json::json!(value)),
        v5_miss.map_or(0, |(_, n)| n),
    );
    let unavailable = || eval_metric(None, 0);
    let unavailable_latency = || {
        serde_json::json!({
            "p50_ms": unavailable(),
            "p95_ms": unavailable(),
            "p99_ms": unavailable(),
            "samples_n": 0,
            "failed_n": 0
        })
    };
    let latency = |size| {
        serde_json::json!({
            "items_n": size,
            "awareness_stale": null,
            "awareness_items_n": null,
            "fact_v4": unavailable_latency(),
            "fact_v5_opt_in": unavailable_latency(),
            "awareness_snapshot": unavailable_latency(),
            "unified_search": unavailable_latency(),
            "agent_context": unavailable_latency(),
            "targets": []
        })
    };
    let mut metrics = serde_json::json!({
        "recall_at_5": eval_metric(Some(serde_json::json!(report.mean_recall(&answerable, 5))), answerable.len()),
        "recall_at_10": eval_metric(Some(serde_json::json!(report.mean_recall(&answerable, 10))), answerable.len()),
        "mrr_at_10": eval_metric(Some(serde_json::json!(report.mrr(10))), answerable.len()),
        "paraphrase_recall_at_5": eval_metric(Some(serde_json::json!(report.mean_recall(&paraphrase, 5))), paraphrase.len()),
        "paraphrase_recall_at_10": eval_metric(Some(serde_json::json!(report.mean_recall(&paraphrase, 10))), paraphrase.len()),
        "paraphrase_miss_rate": eval_metric(Some(serde_json::json!(report.paraphrase_miss_rate())), paraphrase.len()),
        "adversarial_recall_at_5": eval_metric(Some(serde_json::json!(report.mean_recall(&adversarial, 5))), adversarial.len()),
        "ie_recall_at_5": slice_recall(Slice::InformationExtraction, 5),
        "multi_session_recall_at_5": slice_recall(Slice::MultiSession, 5),
        "knowledge_update_recall_at_5": slice_recall(Slice::KnowledgeUpdate, 5),
        "temporal_recall_at_5": slice_recall(Slice::Temporal, 5),
        "abstention_accuracy": eval_metric(Some(serde_json::json!(report.abstention_retrieved_accuracy())), report.slice(Slice::Abstention).len()),
        "bot_recall_at_5": slice_recall(Slice::Bot, 5),
        "scope_leaks": eval_metric(Some(serde_json::json!(report.scope_leaks())), report.runs.len()),
        "stale_current_hits": eval_metric(Some(serde_json::json!(report.stale_current_hits())), report.runs.len()),
        "retrieval_p50_us": eval_metric(Some(serde_json::json!(report.latency_percentile(0.50))), report.runs.len()),
        "retrieval_p95_us": eval_metric(Some(serde_json::json!(report.latency_percentile(0.95))), report.runs.len()),
        "retrieval_p99_us": eval_metric(Some(serde_json::json!(report.latency_percentile(0.99))), report.runs.len())
    });
    let unavailable_metrics = serde_json::json!({
        "awareness_coverage": unavailable(),
        "awareness_then_search_recall_at_5": unavailable(),
        "no_map_ablation": unavailable(),
        "hidden_answer_rate": unavailable(),
        "agent_goal_recall_at_5": unavailable(),
        "agent_summary_recall_at_5": unavailable(),
        "newest_100_baseline_recall_at_5": unavailable(),
        "root_summary_visibility": unavailable(),
        "descendant_text_leaks": unavailable(),
        "cold_mark_rate": unavailable(),
        "cold_search_recall_at_5": unavailable(),
        "exact_cold_match": unavailable(),
        "exact_cold_context_injection": unavailable(),
        "nonmatching_prompt_exclusion": unavailable(),
        "warm_on_citation": unavailable(),
        "restore_success": unavailable(),
        "protected_not_cold": unavailable(),
        "duplicate_supersession": unavailable(),
        "ordinary_context_cold_rows": unavailable(),
        "durable_fact_survival_30d": unavailable(),
        "durable_fact_survival_90d": unavailable(),
        "durable_fact_survival_180d": unavailable(),
        "replay_compaction_success_rate": unavailable(),
        "replay_wake_success_rate": unavailable(),
        "replay_summary_size_rate": unavailable(),
        "replay_immutable_span_rate": unavailable(),
        "replay_unextracted_absent_rate": unavailable(),
        "replay_context_ok_rate": unavailable()
    });
    metrics
        .as_object_mut()
        .expect("metrics is a JSON object")
        .extend(
            unavailable_metrics
                .as_object()
                .expect("unavailable metrics is a JSON object")
                .clone(),
        );
    let insert_metric =
        |metrics: &mut serde_json::Value, key: &str, value: Option<serde_json::Value>, n: usize| {
            metrics
                .as_object_mut()
                .expect("metrics is a JSON object")
                .insert(key.to_owned(), eval_metric(value, n));
        };
    if let Some(awareness) = report.awareness.as_ref() {
        insert_metric(
            &mut metrics,
            "awareness_coverage",
            awareness.coverage().map(|value| serde_json::json!(value)),
            awareness.coverage_n,
        );
        insert_metric(
            &mut metrics,
            "awareness_then_search_recall_at_5",
            awareness
                .then_search_recall()
                .map(|value| serde_json::json!(value)),
            awareness.then_search_n,
        );
        insert_metric(
            &mut metrics,
            "no_map_ablation",
            rate(awareness.no_map_hits, awareness.no_map_n).map(|value| serde_json::json!(value)),
            awareness.no_map_n,
        );
        insert_metric(
            &mut metrics,
            "hidden_answer_rate",
            awareness
                .hidden_answer_rate()
                .map(|value| serde_json::json!(value)),
            awareness.hidden_answer_n,
        );
    }
    if let Some(agent) = report.agent.as_ref() {
        insert_metric(
            &mut metrics,
            "agent_goal_recall_at_5",
            agent.goal_recall().map(|value| serde_json::json!(value)),
            agent.goal_n,
        );
        insert_metric(
            &mut metrics,
            "agent_summary_recall_at_5",
            agent.summary_recall().map(|value| serde_json::json!(value)),
            agent.summary_n,
        );
        insert_metric(
            &mut metrics,
            "newest_100_baseline_recall_at_5",
            agent
                .baseline_recall()
                .map(|value| serde_json::json!(value)),
            agent.baseline_n,
        );
        insert_metric(
            &mut metrics,
            "root_summary_visibility",
            Some(serde_json::json!(agent.root_summary_visible)),
            agent.root_summary_n,
        );
        insert_metric(
            &mut metrics,
            "descendant_text_leaks",
            Some(serde_json::json!(agent.descendant_leaks)),
            agent.descendant_n,
        );
    }
    if let Some(lifecycle) = report.lifecycle.as_ref() {
        insert_metric(
            &mut metrics,
            "cold_mark_rate",
            rate(lifecycle.cold_mark_hits, lifecycle.cold_mark_n)
                .map(|value| serde_json::json!(value)),
            lifecycle.cold_mark_n,
        );
        insert_metric(
            &mut metrics,
            "cold_search_recall_at_5",
            lifecycle
                .cold_search_recall()
                .map(|value| serde_json::json!(value)),
            lifecycle.cold_search_n,
        );
        insert_metric(
            &mut metrics,
            "exact_cold_match",
            rate(
                lifecycle.exact_cold_match_hits,
                lifecycle.exact_cold_match_n,
            )
            .map(|value| serde_json::json!(value)),
            lifecycle.exact_cold_match_n,
        );
        insert_metric(
            &mut metrics,
            "exact_cold_context_injection",
            rate(
                lifecycle.exact_cold_context_hits,
                lifecycle.exact_cold_context_n,
            )
            .map(|value| serde_json::json!(value)),
            lifecycle.exact_cold_context_n,
        );
        insert_metric(
            &mut metrics,
            "nonmatching_prompt_exclusion",
            rate(
                lifecycle.nonmatching_prompt_exclusion_hits,
                lifecycle.nonmatching_prompt_exclusion_n,
            )
            .map(|value| serde_json::json!(value)),
            lifecycle.nonmatching_prompt_exclusion_n,
        );
        insert_metric(
            &mut metrics,
            "warm_on_citation",
            lifecycle
                .warm_on_citation()
                .map(|value| serde_json::json!(value)),
            lifecycle.warm_on_citation_n,
        );
        insert_metric(
            &mut metrics,
            "restore_success",
            lifecycle
                .restore_success()
                .map(|value| serde_json::json!(value)),
            lifecycle.restore_success_n,
        );
        insert_metric(
            &mut metrics,
            "protected_not_cold",
            lifecycle
                .protected_not_cold()
                .map(|value| serde_json::json!(value)),
            lifecycle.protected_not_cold_n,
        );
        insert_metric(
            &mut metrics,
            "duplicate_supersession",
            lifecycle
                .duplicate_supersession()
                .map(|value| serde_json::json!(value)),
            lifecycle.duplicate_supersession_n,
        );
        insert_metric(
            &mut metrics,
            "ordinary_context_cold_rows",
            Some(serde_json::json!(lifecycle.ordinary_cold_rows)),
            lifecycle.ordinary_n,
        );
    }
    if let Some(replay) = report.replay.as_ref() {
        insert_metric(
            &mut metrics,
            "replay_compaction_success_rate",
            rate(replay.compaction_success_hits, replay.compaction_success_n)
                .map(|value| serde_json::json!(value)),
            replay.compaction_success_n,
        );
        insert_metric(
            &mut metrics,
            "replay_wake_success_rate",
            rate(replay.wake_success_hits, replay.wake_success_n)
                .map(|value| serde_json::json!(value)),
            replay.wake_success_n,
        );
        insert_metric(
            &mut metrics,
            "replay_summary_size_rate",
            rate(replay.summary_size_hits, replay.summary_size_n)
                .map(|value| serde_json::json!(value)),
            replay.summary_size_n,
        );
        insert_metric(
            &mut metrics,
            "replay_immutable_span_rate",
            rate(replay.immutable_span_hits, replay.immutable_span_n)
                .map(|value| serde_json::json!(value)),
            replay.immutable_span_n,
        );
        let checkpoints_n = replay.checkpoints.len();
        insert_metric(
            &mut metrics,
            "replay_unextracted_absent_rate",
            rate(
                replay
                    .checkpoints
                    .iter()
                    .filter(|c| c.unextracted_absent)
                    .count(),
                checkpoints_n,
            )
            .map(|value| serde_json::json!(value)),
            checkpoints_n,
        );
        insert_metric(
            &mut metrics,
            "replay_context_ok_rate",
            rate(
                replay.checkpoints.iter().filter(|c| c.context_ok).count(),
                checkpoints_n,
            )
            .map(|value| serde_json::json!(value)),
            checkpoints_n,
        );
        for day in [30_u32, 90, 180] {
            let key = format!("durable_fact_survival_{day}d");
            if let Some(checkpoint) = replay.checkpoints.iter().find(|c| c.day == day) {
                insert_metric(
                    &mut metrics,
                    &key,
                    Some(serde_json::json!(checkpoint.fact_survived)),
                    1,
                );
            }
        }
    }
    let latency_matrix = match report.latency.as_ref() {
        Some(evidence) => latency_matrix_json_with_scale(evidence, scale.label()),
        None => serde_json::json!({
            "status": "not measured by the Months corpus test; run memory_eval_latency separately",
            "queries_n": LATENCY_QUERIES.len(),
            "warmup_n": 0,
            "sample_n": 0,
            "sizes": [latency(1000), latency(10000), latency(50000), latency(100000)]
        }),
    };
    let replay_value = match report.replay.as_ref() {
        Some(replay) => serde_json::json!({
            "status": "measured at months scale",
            "code_baseline": "8fd8325",
            "checkpoints_n": replay.checkpoints.len(),
            "compaction_count": eval_metric(Some(serde_json::json!(replay.compactions)), 1),
            "wake_count": eval_metric(Some(serde_json::json!(replay.wakes)), 1),
            "rolling_summary_within_4kib": eval_metric(Some(serde_json::json!(replay.summary_within_4kib)), 1),
            "summary_max_bytes": replay.summary_max_bytes,
            "span_nodes_n": replay.span_nodes,
            "immutable_spans": replay.immutable_spans,
            "checkpoints": replay.checkpoints
        }),
        None => serde_json::json!({
            "status": "not measured at months scale",
            "compaction_count": unavailable(),
            "wake_count": unavailable(),
            "rolling_summary_within_4kib": unavailable()
        }),
    };
    let mut known_limits = vec![
        "No live provider, model or owner dataset is used; this is deterministic fixture evidence."
            .to_owned(),
        "M004 remains unauthorized; a gate pass would still require a new ADR and plan and never flips the default."
            .to_owned(),
    ];
    known_limits.push(latency_known_limit(&latency_matrix));
    if report.awareness.is_none()
        || report.agent.is_none()
        || report.lifecycle.is_none()
        || report.replay.is_none()
    {
        known_limits.push(
            "Awareness, agent, lifecycle and replay slices are measured only by the opt-in Months run."
                .to_owned(),
        );
    }
    serde_json::json!({
        "baseline_commit": "8fd8325",
        "landed_plans": ["M011", "M012", "M013", "M014", "M015", "Agents 003", "Agents 004"],
        "schema_version": eggui_store::SCHEMA_VERSION,
        "retrieval_version_default": MEMORY_RETRIEVAL_VERSION,
        "scale": scale.label(),
        "seed": EVAL_SEED,
        "host": latency_host_description(),
        "build_profile": latency_build_profile(),
        "counts": {
            "scenario_n": report.runs.len(),
            "answerable_scenario_n": answerable.len(),
            "stored_item_n": report.global_items + report.project_items,
            "global_item_n": report.global_items,
            "project_item_n": report.project_items,
            "distractors_per_focus_scope_n": scale.distractors(),
            "simulated_days_n": if scale == CorpusScale::Months { 180 } else { 0 }
        },
        "metrics": metrics,
        "gate": {
            "paraphrase_recall_at_5": metrics["paraphrase_recall_at_5"].clone(),
            "paraphrase_recall_at_5_threshold": {"value": 0.80, "n": paraphrase.len()},
            "paraphrase_miss_rate": metrics["paraphrase_miss_rate"].clone(),
            "paraphrase_miss_rate_threshold": {"value": 0.15, "n": paraphrase.len()},
            "decision": m004_gate_decision(report.mean_recall(&paraphrase, 5), report.paraphrase_miss_rate(), paraphrase.len()),
            "enabled": false
        },
        "retrieval_comparison": {
            "v4_paraphrase_recall_at_5": metrics["paraphrase_recall_at_5"].clone(),
            "v4_paraphrase_miss_rate": metrics["paraphrase_miss_rate"].clone(),
            "v5_paraphrase_recall_at_5": v5_recall_metric,
            "v5_paraphrase_miss_rate": v5_miss_metric,
            "default_flip": "not_authorized"
        },
        "measurement_metadata": {
            "no_map_ablation": {
                "classification": "structural_lower_bound",
                "independent_evidence": false,
                "denominator": "hidden_targets_only"
            },
            "agent_baseline": "unified_newest_100_across_facts_episodes_and_summary_nodes_top5"
        },
        "campaign_evidence": {
            "awareness_slice": serde_json::to_value(report.awareness.as_ref()).unwrap_or(serde_json::Value::Null),
            "agent_slice": serde_json::to_value(report.agent.as_ref()).unwrap_or(serde_json::Value::Null),
            "lifecycle_slice": serde_json::to_value(report.lifecycle.as_ref()).unwrap_or(serde_json::Value::Null)
        },
        "latency_matrix": latency_matrix,
        "compaction_wake_replay": replay_value,
        "consolidation": {
            "scanned_n": report.consolidation_scanned,
            "superseded_n": report.consolidation_superseded
        },
        "known_limits": known_limits
    })
}

fn validate_report_path(path: &str) -> Result<PathBuf, String> {
    use std::path::{Component, Path, PathBuf};

    fn normalize(path: &Path) -> PathBuf {
        let mut normalized = PathBuf::new();
        for component in path.components() {
            match component {
                Component::CurDir => {}
                Component::ParentDir => {
                    normalized.pop();
                }
                other => normalized.push(other.as_os_str()),
            }
        }
        normalized
    }

    let path = Path::new(path);
    if !path.is_absolute() {
        return Err("evaluation report paths must be absolute".into());
    }
    let normalized = normalize(path);
    if let Some(home) = std::env::var_os("HOME") {
        let owner_data = normalize(&PathBuf::from(home).join(".minimax"));
        if normalized.starts_with(&owner_data) {
            return Err("evaluation reports must be outside the owner data directory".into());
        }
        if let Ok(owner_data_real) = owner_data.canonicalize() {
            if let Ok(parent) = path.parent().unwrap_or(Path::new("/")).canonicalize()
                && parent
                    .join(path.file_name().unwrap_or_default())
                    .starts_with(&owner_data_real)
            {
                return Err("evaluation reports must be outside the owner data directory".into());
            }
            if let Ok(target) = path.canonicalize()
                && target.starts_with(&owner_data_real)
            {
                return Err("evaluation reports must be outside the owner data directory".into());
            }
        }
    }
    Ok(path.to_path_buf())
}

fn write_report_json(path: &str, value: &serde_json::Value) -> Result<(), String> {
    let path = validate_report_path(path)?;
    let parent = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent)
        .map_err(|error| format!("could not create report directory: {error}"))?;
    let bytes = serde_json::to_vec_pretty(value)
        .map_err(|error| format!("could not serialize evaluation report: {error}"))?;
    std::fs::write(&path, bytes)
        .map_err(|error| format!("could not write evaluation report: {error}"))
}

fn latency_known_limit(latency_matrix: &serde_json::Value) -> String {
    let measured = latency_matrix
        .get("sample_n")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0)
        > 0;
    if !measured {
        return "Latency matrix was not measured in this report; run memory_eval_latency and merge its latency_matrix.".to_owned();
    }
    let has_50k = latency_matrix
        .get("sizes")
        .and_then(serde_json::Value::as_array)
        .map(|sizes| {
            sizes.iter().any(|size| {
                size.get("items_n")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0)
                    >= 50_000
            })
        })
        .unwrap_or(false);
    if has_50k {
        "50k targets are recorded as met or missed in latency_matrix.targets; any miss blocks a default flip."
            .to_owned()
    } else {
        "50k/100k latency runs require EGGUI_MEMORY_EVAL_LATENCY_FULL=1; no 50k target decision is present."
            .to_owned()
    }
}

fn refresh_latency_known_limits(value: &mut serde_json::Value) {
    let latency_matrix = value
        .get("latency_matrix")
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let Some(limits) = value
        .get_mut("known_limits")
        .and_then(serde_json::Value::as_array_mut)
    else {
        return;
    };
    limits.retain(|entry| match entry.as_str() {
        Some(text) => {
            !text.starts_with("Latency matrix was not measured")
                && !text.starts_with("50k/100k latency runs require")
                && !text.starts_with("50k targets are recorded")
        }
        None => true,
    });
    limits.push(serde_json::Value::String(latency_known_limit(
        &latency_matrix,
    )));
}

fn report_provenance(
    baseline_commit: &str,
    schema_version: serde_json::Value,
    seed: u64,
    scale: &str,
    host: &str,
    build_profile: &str,
) -> serde_json::Value {
    serde_json::json!({
        "baseline_commit": baseline_commit,
        "schema_version": schema_version,
        "seed": seed,
        "scale": scale,
        "host": host,
        "build_profile": build_profile
    })
}

fn latency_provenance(evidence: &LatencyEvidence, scale: &str) -> serde_json::Value {
    report_provenance(
        "8fd8325",
        serde_json::json!(eggui_store::SCHEMA_VERSION),
        evidence.seed,
        scale,
        &evidence.host,
        &evidence.build_profile,
    )
}

fn check_report_provenance(
    existing: &serde_json::Value,
    expected: &serde_json::Value,
    check_latency_profile: bool,
    label: &str,
) -> Result<(), String> {
    let null = serde_json::Value::Null;
    for field in ["baseline_commit", "schema_version", "seed", "scale"] {
        let actual = existing.get(field).unwrap_or(&null);
        let wanted = expected.get(field).unwrap_or(&null);
        if actual != wanted {
            return Err(format!(
                "{label} provenance mismatch for {field}: existing={actual}, expected={wanted}"
            ));
        }
    }
    if check_latency_profile {
        for field in ["host", "build_profile"] {
            let actual = existing.get(field).unwrap_or(&null);
            let wanted = expected.get(field).unwrap_or(&null);
            if actual != wanted {
                return Err(format!(
                    "{label} provenance mismatch for {field}: existing={actual}, expected={wanted}"
                ));
            }
        }
    }
    Ok(())
}

fn write_evaluation_report(path: &str, scale: CorpusScale, report: &Report) -> Result<(), String> {
    let path = validate_report_path(path)?;
    let mut value = evaluation_report_json(scale, report);
    match std::fs::read(&path) {
        Ok(bytes) => {
            let existing =
                serde_json::from_slice::<serde_json::Value>(&bytes).map_err(|error| {
                    format!("existing evaluation report is not valid JSON: {error}")
                })?;
            if existing["latency_matrix"]["sample_n"].as_u64().unwrap_or(0) > 0 {
                check_report_provenance(&existing, &value, true, "existing evaluation report")?;
                let matrix_provenance =
                    existing["latency_matrix"]
                        .get("provenance")
                        .ok_or_else(|| {
                            "existing latency matrix has no provenance; refusing to preserve it"
                                .to_owned()
                        })?;
                check_report_provenance(
                    matrix_provenance,
                    &value,
                    true,
                    "existing latency matrix",
                )?;
                if report.latency.is_none() {
                    value["latency_matrix"] = existing["latency_matrix"].clone();
                }
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(format!(
                "could not read existing evaluation report: {error}"
            ));
        }
    }
    refresh_latency_known_limits(&mut value);
    write_report_json(
        path.to_str()
            .ok_or_else(|| "evaluation report path is not UTF-8".to_owned())?,
        &value,
    )
}

fn write_latency_report(path: &str, evidence: &LatencyEvidence) -> Result<(), String> {
    let path = validate_report_path(path)?;
    write_report_json(
        path.to_str()
            .ok_or_else(|| "latency report path is not UTF-8".to_owned())?,
        &latency_report_json(evidence),
    )
}

fn merge_latency_report(path: &str, evidence: &LatencyEvidence) -> Result<(), String> {
    let path = validate_report_path(path)?;
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return write_report_json(
                path.to_str()
                    .ok_or_else(|| "evaluation report path is not UTF-8".to_owned())?,
                &latency_report_json(evidence),
            );
        }
        Err(error) => {
            return Err(format!(
                "could not read existing evaluation report: {error}"
            ));
        }
    };
    let mut value = serde_json::from_slice::<serde_json::Value>(&bytes)
        .map_err(|error| format!("existing evaluation report is not valid JSON: {error}"))?;
    if value.as_object().is_none() {
        return Err("existing evaluation report is not a JSON object".to_owned());
    }
    let expected = latency_provenance(evidence, CorpusScale::Months.label());
    check_report_provenance(&value, &expected, true, "existing evaluation report")?;
    if value["latency_matrix"]["sample_n"].as_u64().unwrap_or(0) > 0 {
        let matrix_provenance = value["latency_matrix"].get("provenance").ok_or_else(|| {
            "existing latency matrix has no provenance; refusing to replace it".to_owned()
        })?;
        check_report_provenance(
            matrix_provenance,
            &expected,
            true,
            "existing latency matrix",
        )?;
    }
    value["latency_matrix"] = latency_matrix_json_with_scale(evidence, CorpusScale::Months.label());
    refresh_latency_known_limits(&mut value);
    write_report_json(
        path.to_str()
            .ok_or_else(|| "evaluation report path is not UTF-8".to_owned())?,
        &value,
    )
}

#[derive(Clone, Copy)]
struct EvidenceMeta {
    importance: i64,
    pinned: bool,
    sensitivity: &'static str,
}

const EVIDENCE_NORMAL: EvidenceMeta = EvidenceMeta {
    importance: 3,
    pinned: false,
    sensitivity: "normal",
};
const EVIDENCE_PINNED: EvidenceMeta = EvidenceMeta {
    importance: 3,
    pinned: true,
    sensitivity: "normal",
};
const EVIDENCE_SENSITIVE: EvidenceMeta = EvidenceMeta {
    importance: 3,
    pinned: false,
    sensitivity: "sensitive",
};
const EVIDENCE_LOW_IMPORTANCE: EvidenceMeta = EvidenceMeta {
    importance: 1,
    pinned: false,
    sensitivity: "normal",
};

fn evidence_memory(
    scope: &str,
    folder_id: Option<&str>,
    kind: &str,
    title: &str,
    content: &str,
    meta: EvidenceMeta,
    entities: Vec<String>,
) -> NewMemory {
    NewMemory {
        scope: scope.to_owned(),
        folder_id: folder_id.map(str::to_owned),
        kind: kind.to_owned(),
        title: title.to_owned(),
        content: content.to_owned(),
        retrieval_keys: Some(String::new()),
        confidence: Some(0.9),
        importance: Some(meta.importance),
        sensitivity: Some(meta.sensitivity.to_owned()),
        pinned: Some(meta.pinned),
        origin: Some("manual".into()),
        entities,
        source_conversation_id: None,
        source_message_id: None,
        source_run_id: None,
        source_label: None,
        source_excerpt: None,
        evidence_role: Some("owner".into()),
    }
}

async fn evidence_store(label: &str) -> Result<(tempfile::TempDir, Store), String> {
    let directory = tempfile::tempdir().map_err(|error| format!("{label} tempdir: {error}"))?;
    let store = Store::open(directory.path().join("eggui.sqlite3"))
        .await
        .map_err(|error| format!("{label} store: {error}"))?;
    Ok((directory, store))
}

/// A raw connection that carries the one custom SQL function the message
/// insert trigger calls. Fixture text never contains a widget fence, so the
/// identity implementation is exact for these rows.
fn evidence_connection(store: &Store) -> Result<rusqlite::Connection, String> {
    use rusqlite::functions::FunctionFlags;
    let connection = rusqlite::Connection::open(store.path())
        .map_err(|error| format!("evidence connection: {error}"))?;
    connection
        .create_scalar_function(
            "strip_widget_fences",
            1,
            FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
            |context| context.get::<Option<String>>(0),
        )
        .map_err(|error| format!("evidence connection function: {error}"))?;
    Ok(connection)
}

async fn complete_evidence_run(
    store: &Store,
    run_id: String,
    final_text: &str,
) -> Result<(), String> {
    store
        .append_event(GenerationEvent {
            version: GENERATION_EVENT_VERSION,
            run_id,
            sequence: 1,
            event: GenerationEventKind::Completed {
                finish_reason: Some("stop".into()),
                final_text: Some(final_text.to_owned()),
                research_paper: None,
                gaps: Vec::new(),
            },
        })
        .await
        .map_err(|error| format!("complete evidence run: {error}"))?;
    Ok(())
}

fn project_evidence_policy(folder_id: &str) -> MemoryAwarenessPolicy {
    MemoryAwarenessPolicy {
        subject: MemorySubject::Chat,
        folder_id: Some(folder_id.to_owned()),
        inherit_global: false,
        memory_enabled: true,
        incognito: false,
        paused: false,
    }
}

async fn awareness_slice_search(
    store: &Store,
    policy: MemoryAwarenessPolicy,
    facets: &[eggui_store::MemoryAwarenessFacet],
    target_facet: &str,
) -> Option<Vec<String>> {
    let facet = facets
        .iter()
        .find(|facet| facet.facet.eq_ignore_ascii_case(target_facet))?;
    Some(awareness_map_search(store, policy, Some(&facet.facet)).await)
}

fn record_awareness_target(
    evidence: &mut AwarenessEvidence,
    map_hit: bool,
    search_hit: bool,
    answer_hit: bool,
    no_map_hit: bool,
) {
    evidence.coverage_hits += usize::from(map_hit);
    evidence.then_search_hits += usize::from(search_hit);
    evidence.hidden_answer_hits += usize::from(answer_hit);
    evidence.successful_searches_n += usize::from(search_hit);
    evidence.no_map_hits += usize::from(no_map_hit);
}

fn agent_recall_evidence(
    expected: &[String],
    summary_id: &str,
    top_five: &BTreeSet<String>,
) -> AgentEvidence {
    AgentEvidence {
        baseline_definition: "unified_newest_100_across_facts_episodes_and_summary_nodes_top5",
        goal_hits: expected.iter().filter(|id| top_five.contains(*id)).count(),
        goal_n: expected.len(),
        summary_hits: usize::from(top_five.contains(summary_id)),
        summary_n: 1,
        ..Default::default()
    }
}

async fn measure_awareness_evidence() -> Result<AwarenessEvidence, String> {
    let (_directory, store) = evidence_store("awareness").await?;
    let bot = store
        .create_bot(Some("M015 awareness owner".into()))
        .await
        .map_err(|error| format!("awareness bot: {error}"))?;
    let root = store
        .bot_root_agent(bot.id.clone())
        .await
        .map_err(|error| format!("awareness root: {error}"))?
        .ok_or_else(|| "the awareness bot has no root agent".to_owned())?;
    let folder = bot.folder_id.clone();
    let mut targets = Vec::new();
    for index in 0..12 {
        let entity = format!("ZephyrFacet{index:02}");
        let title = format!("Zephyr facet record {index:02}");
        let content =
            format!("The {entity} archive entry records the M015 awareness map drilldown fixture.");
        let item = store
            .create_memory_with_id_for_evaluation(
                format!("m015-awareness-{index:02}"),
                evidence_memory(
                    "project",
                    Some(&folder),
                    "fact",
                    &title,
                    &content,
                    EVIDENCE_NORMAL,
                    vec![entity.clone()],
                ),
            )
            .await
            .map_err(|error| format!("awareness seed {index}: {error}"))?;
        targets.push((entity, item.id));
    }

    let other_folder = store
        .create_folder("M015 awareness foreign".into())
        .await
        .map_err(|error| format!("awareness foreign folder: {error}"))?
        .id;
    store
        .create_memory_with_id_for_evaluation(
            "m015-awareness-foreign".into(),
            evidence_memory(
                "project",
                Some(&other_folder),
                "fact",
                "ZephyrOther99 foreign record",
                "ZephyrOther99 must stay outside the bot awareness scope.",
                EVIDENCE_NORMAL,
                vec!["ZephyrOther99".into()],
            ),
        )
        .await
        .map_err(|error| format!("awareness foreign seed: {error}"))?;
    for scope_key in [
        format!("project:{folder}"),
        format!("project:{other_folder}"),
    ] {
        let complete = store
            .reconcile_memory_awareness_scope(scope_key.clone(), 500)
            .await
            .map_err(|error| format!("awareness reconcile {scope_key}: {error}"))?;
        if !complete {
            return Err(format!(
                "awareness reconciliation was capped for {scope_key}"
            ));
        }
    }

    let mut reason_inputs = Vec::new();
    for (entity, _) in &targets[..6] {
        reason_inputs.push(entity.clone());
    }
    // The wake query takes at most eight prompt terms. The trigger adds one
    // term, so the reason carries the six target entity names without filler
    // words that would push the sixth target out of the query budget.
    let reason = reason_inputs.join(" ");
    let recall = WakeRecall {
        trigger: "timer".into(),
        reason,
    };
    let composed = build_bot_context(
        &store,
        &bot,
        &bot.conversation_id,
        None,
        ContextProfile::Wake,
        ContextInputs {
            pending_message_id: None,
            recall: Some(&recall),
            outcomes: &[],
        },
    )
    .await;
    let awareness = composed
        .memory_snapshot
        .awareness
        .clone()
        .ok_or_else(|| "bot wake did not record an awareness snapshot".to_owned())?;
    let target_ids = targets
        .iter()
        .map(|(_, id)| format!("mem:{id}"))
        .collect::<BTreeSet<_>>();
    let injected = composed
        .memory_snapshot
        .item_ids
        .iter()
        .map(|id| format!("mem:{id}"))
        .collect::<BTreeSet<_>>();
    let injected_target_ids = injected
        .intersection(&target_ids)
        .cloned()
        .collect::<BTreeSet<_>>();
    if injected_target_ids.len() != injected.len() {
        return Err("the awareness wake injected an unknown memory id".into());
    }
    let hidden_target_ids = target_ids
        .difference(&injected_target_ids)
        .cloned()
        .collect::<BTreeSet<_>>();
    let injected_n = injected_target_ids.len();
    let hidden_n = hidden_target_ids.len();
    if awareness.total_items != targets.len() as i64
        || awareness.in_context_items != injected_n as i64
        || awareness.hidden_items != hidden_n as i64
        || injected_n + hidden_n != targets.len()
        || awareness.stale
        || awareness.entities.len() != targets.len()
    {
        return Err(format!(
            "awareness snapshot shapes differ: total={} in_context={} hidden={} stale={} entities={} injected={} hidden_targets={}",
            awareness.total_items,
            awareness.in_context_items,
            awareness.hidden_items,
            awareness.stale,
            awareness.entities.len(),
            injected_n,
            hidden_n
        ));
    }
    if injected_n == 0 || hidden_n == 0 {
        return Err(format!(
            "the awareness fixture injected {injected_n} of {} targets; it needs both injected and hidden targets",
            targets.len()
        ));
    }

    let policy = MemoryAwarenessPolicy {
        subject: MemorySubject::Bot {
            agent_id: root.clone(),
        },
        folder_id: Some(folder.clone()),
        inherit_global: false,
        memory_enabled: true,
        incognito: false,
        paused: false,
    };
    let mut evidence = AwarenessEvidence {
        injected_n,
        hidden_n,
        coverage_n: hidden_n,
        then_search_n: hidden_n,
        no_map_n: hidden_n,
        hidden_answer_n: hidden_n,
        ..Default::default()
    };
    for (entity, id) in targets
        .iter()
        .filter(|(_, id)| hidden_target_ids.contains(&format!("mem:{id}")))
    {
        let target = format!("mem:{id}");
        let map_hit = awareness
            .entities
            .iter()
            .any(|facet| facet.facet.eq_ignore_ascii_case(entity));
        let results =
            awareness_slice_search(&store, policy.clone(), &awareness.entities, entity).await;
        let search_hit = results
            .as_ref()
            .is_some_and(|results| results.iter().any(|id| id == &target));
        let answer_hit = results
            .as_ref()
            .is_some_and(|results| results.first().is_some_and(|id| id == &target));
        let without_target = awareness
            .entities
            .iter()
            .filter(|facet| !facet.facet.eq_ignore_ascii_case(entity))
            .cloned()
            .collect::<Vec<_>>();
        let no_map_hit = awareness_slice_search(&store, policy.clone(), &without_target, entity)
            .await
            .is_some_and(|results| results.iter().any(|id| id == &target));
        record_awareness_target(&mut evidence, map_hit, search_hit, answer_hit, no_map_hit);
    }

    let foreign = store
        .memory_awareness_snapshot(policy.clone(), Vec::new(), None)
        .await
        .map_err(|error| format!("awareness snapshot recheck: {error}"))?
        .ok_or_else(|| "awareness snapshot disappeared".to_owned())?;
    if foreign
        .scope_keys
        .iter()
        .any(|scope| scope.contains(&other_folder))
    {
        return Err("a foreign scope leaked into the bot awareness map".into());
    }
    let foreign_page = store
        .memory_unified_search(
            policy.clone(),
            MemoryUnifiedFilter {
                query: Some("ZephyrOther99".into()),
                object_type: Some("fact".into()),
                kind: None,
                status: Some("active".into()),
                topic: None,
                since_ms: None,
                limit: 5,
                cursor: None,
            },
        )
        .await
        .map_err(|error| format!("awareness foreign unified search: {error}"))?;
    if foreign_page
        .items
        .iter()
        .any(|item| item.title.contains("ZephyrOther99") || item.snippet.contains("ZephyrOther99"))
    {
        return Err("a foreign fact leaked into unified search".into());
    }
    let foreign_list = store
        .list_memories(MemoryQuery {
            q: Some("ZephyrOther99".into()),
            scope: Some("project".into()),
            folder_id: Some(folder.clone()),
            status: Some("active".into()),
            pinned: None,
            cold: None,
            limit: Some(20),
            offset: Some(0),
        })
        .await
        .map_err(|error| format!("awareness foreign list: {error}"))?;
    if foreign_list
        .iter()
        .any(|item| item.title.contains("ZephyrOther99"))
    {
        return Err("a foreign fact leaked into list_memories".into());
    }

    let wake_run = store
        .begin_run(BeginRun {
            conversation_id: bot.conversation_id.clone(),
            user_content: format!("{WAKE_BRIEF_MARKER} ZQX-M015-INJECT-TOKEN hidden wake brief"),
            tool: None,
            attachments: Vec::new(),
            evidence_ids: Vec::new(),
            model_connection_id: "connection".into(),
            model_id: "model".into(),
            scheduled_task_run_id: None,
        })
        .await
        .map_err(|error| format!("awareness wake run: {error}"))?;
    complete_evidence_run(&store, wake_run.run.id, "Wake brief completed.").await?;
    let recomposed = build_bot_context(
        &store,
        &bot,
        &bot.conversation_id,
        None,
        ContextProfile::Wake,
        ContextInputs {
            pending_message_id: None,
            recall: Some(&recall),
            outcomes: &[],
        },
    )
    .await;
    for text in [
        recomposed.rendered.as_str(),
        recomposed.memory_snapshot.rendered.as_str(),
    ] {
        if text.contains("ZQX-M015-INJECT-TOKEN") {
            return Err("a wake brief token leaked into the bot context".into());
        }
    }
    let snap = recomposed
        .memory_snapshot
        .awareness
        .as_ref()
        .ok_or_else(|| "recomposed context lost its awareness snapshot".to_owned())?;
    if snap
        .entities
        .iter()
        .any(|facet| facet.facet.contains("zqx-m015-inject-token"))
    {
        return Err("a wake brief token became an awareness facet".into());
    }
    let token_search = store
        .memory_unified_search(
            policy.clone(),
            MemoryUnifiedFilter {
                query: Some("ZQX-M015-INJECT-TOKEN".into()),
                object_type: Some("fact".into()),
                kind: None,
                status: Some("active".into()),
                topic: None,
                since_ms: None,
                limit: 5,
                cursor: None,
            },
        )
        .await
        .map_err(|error| format!("awareness token search: {error}"))?;
    let token_list = store
        .list_memories(MemoryQuery {
            q: Some("ZQX-M015-INJECT-TOKEN".into()),
            scope: Some("project".into()),
            folder_id: Some(folder.clone()),
            status: Some("active".into()),
            pinned: None,
            cold: None,
            limit: Some(20),
            offset: Some(0),
        })
        .await
        .map_err(|error| format!("awareness token list: {error}"))?;
    let token_context = store
        .agent_memory_context(
            MemorySubject::Bot {
                agent_id: root.clone(),
            },
            vec!["ZQX".into(), "M015".into(), "INJECT".into(), "TOKEN".into()],
            8 * 1024,
        )
        .await
        .map_err(|error| format!("awareness token context: {error}"))?;
    if token_search
        .items
        .iter()
        .any(|item| item.title.contains("ZQX-M015-INJECT-TOKEN"))
        || token_list
            .iter()
            .any(|item| item.title.contains("ZQX-M015-INJECT-TOKEN"))
        || token_context.as_ref().is_some_and(|context| {
            context.items.iter().any(|item| {
                item.title.contains("ZQX-M015-INJECT-TOKEN")
                    || item.text.contains("ZQX-M015-INJECT-TOKEN")
            })
        })
    {
        return Err("a wake brief token leaked through a memory query or context".into());
    }
    Ok(evidence)
}

async fn measure_agent_evidence() -> Result<AgentEvidence, String> {
    let (_directory, store) = evidence_store("agent").await?;
    let bot = store
        .create_bot(Some("M015 agent owner".into()))
        .await
        .map_err(|error| format!("agent bot: {error}"))?;
    let root = store
        .bot_root_agent(bot.id.clone())
        .await
        .map_err(|error| format!("agent root: {error}"))?
        .ok_or_else(|| "the agent bot has no root agent".to_owned())?;
    store
        .update_agent(
            root.clone(),
            AgentPatch {
                slot_budget: Some(5),
                daily_token_budget: Some(50_000),
                ..Default::default()
            },
        )
        .await
        .map_err(|error| format!("agent root budget: {error}"))?;
    let child = store
        .create_agent(NewAgent {
            kind: "lead".into(),
            parent_agent_id: root.clone(),
            lifetime: "persistent".into(),
            name: "M015 memory lead".into(),
            instructions: None,
            slot_budget: 1,
            daily_token_budget: 0,
            model_connection_id: None,
            model_id: None,
        })
        .await
        .map_err(|error| format!("agent child: {error}"))?;
    let child_folder = child
        .folder_id
        .clone()
        .ok_or_else(|| "the persistent child has no own folder".to_owned())?;
    let grandchild = store
        .create_agent(NewAgent {
            kind: "subagent".into(),
            parent_agent_id: child.id.clone(),
            lifetime: "persistent".into(),
            name: "M015 descendant scout".into(),
            instructions: None,
            slot_budget: 0,
            daily_token_budget: 0,
            model_connection_id: None,
            model_id: None,
        })
        .await
        .map_err(|error| format!("agent grandchild: {error}"))?;
    let grandchild_folder = grandchild
        .folder_id
        .clone()
        .ok_or_else(|| "the persistent grandchild has no own folder".to_owned())?;

    let old_fact = store
        .create_memory_with_id_for_evaluation(
            "m015-agent-old-fact".into(),
            evidence_memory(
                "project",
                Some(&child_folder),
                "fact",
                "Arkwright harbour reconcile quarter ledger",
                "The Arkwright harbour reconcile quarter ledger records the older goal acceptance fact.",
                EVIDENCE_LOW_IMPORTANCE,
                vec!["Arkwright".into()],
            ),
        )
        .await
        .map_err(|error| format!("agent old fact: {error}"))?;
    let connection = rusqlite::Connection::open(store.path())
        .map_err(|error| format!("agent connection: {error}"))?;
    connection
        .execute(
            "INSERT INTO memory_episodes(id,agent_id,scope,folder_id,title,summary,source,started_at_ms,ended_at_ms,through_message_id,created_at_ms) VALUES(?1,?2,'project',?3,?4,?5,'task',0,1,NULL,1)",
            rusqlite::params![
                "m015-agent-old-episode",
                child.id,
                child_folder,
                "Arkhurite goal acceptance episode",
                "The arkwright harbour reconcile quarter ledger acceptance episode.",
            ],
        )
        .map_err(|error| format!("agent old episode: {error}"))?;
    connection
        .execute(
            "INSERT INTO memory_summary_nodes(id,agent_id,scope,folder_id,parent_id,level,title,summary,through_message_id,version,updated_at_ms) VALUES(?1,?2,'project',?3,NULL,1,?4,?5,NULL,1,1)",
            rusqlite::params![
                "m015-agent-old-summary",
                child.id,
                child_folder,
                "Arkwright ledger summary",
                "The arkwright harbour reconcile quarter ledger summary.",
            ],
        )
        .map_err(|error| format!("agent old summary: {error}"))?;
    connection
        .execute(
            "UPDATE memories SET updated_at_ms=1 WHERE id=?1",
            [&old_fact.id],
        )
        .map_err(|error| format!("agent old fact timestamp: {error}"))?;
    drop(connection);

    for index in 0..120 {
        store
            .create_memory_with_id_for_evaluation(
                format!("m015-agent-filler-{index:03}"),
                evidence_memory(
                    "project",
                    Some(&child_folder),
                    "fact",
                    &format!("Routine filler note {index:03}"),
                    &format!(
                        "Ordinary background note {index:03} about supplies, rosters and routine scheduling."
                    ),
                    EVIDENCE_NORMAL,
                    Vec::new(),
                ),
            )
            .await
            .map_err(|error| format!("agent filler {index}: {error}"))?;
    }

    let refreshed_at = now_ms() as f64 + 100.0;
    let baseline_connection = rusqlite::Connection::open(store.path())
        .map_err(|error| format!("agent baseline connection: {error}"))?;
    baseline_connection
        .execute(
            "UPDATE memory_episodes SET ended_at_ms=?1 WHERE id='m015-agent-old-episode'",
            [refreshed_at],
        )
        .map_err(|error| format!("agent baseline episode timestamp: {error}"))?;
    baseline_connection
        .execute(
            "UPDATE memory_summary_nodes SET updated_at_ms=?1 WHERE id='m015-agent-old-summary'",
            [refreshed_at],
        )
        .map_err(|error| format!("agent baseline summary timestamp: {error}"))?;
    drop(baseline_connection);

    let query_terms = vec![
        "arkwright".to_owned(),
        "harbour".to_owned(),
        "reconcile".to_owned(),
        "quarter".to_owned(),
        "ledger".to_owned(),
    ];
    let context = store
        .agent_memory_context(
            MemorySubject::Agent {
                agent_id: child.id.clone(),
            },
            query_terms.clone(),
            8 * 1024,
        )
        .await
        .map_err(|error| format!("agent context: {error}"))?;
    let top_five = context
        .as_ref()
        .map(|context| {
            context
                .items
                .iter()
                .take(5)
                .map(|item| item.id.clone())
                .collect::<BTreeSet<_>>()
        })
        .unwrap_or_default();
    let fact_id = format!("mem:{}", old_fact.id);
    let episode_id = "episode:m015-agent-old-episode".to_owned();
    let summary_id = "summary:m015-agent-old-summary".to_owned();
    let expected = vec![fact_id, episode_id, summary_id.clone()];
    let mut evidence = agent_recall_evidence(&expected, &summary_id, &top_five);

    let bundle = store
        .agent_memory_bundle(child.id.clone())
        .await
        .map_err(|error| format!("agent legacy bundle baseline: {error}"))?
        .ok_or_else(|| "the persistent child has no legacy bundle baseline".to_owned())?;
    let mut baseline_items = bundle
        .memories
        .into_iter()
        .map(|item| (item.updated_at_ms, format!("mem:{}", item.id)))
        .chain(
            bundle
                .episodes
                .into_iter()
                .map(|item| (item.ended_at_ms, format!("episode:{}", item.id))),
        )
        .chain(
            bundle
                .nodes
                .into_iter()
                .map(|item| (item.updated_at_ms, format!("summary:{}", item.id))),
        )
        .collect::<Vec<_>>();
    baseline_items.sort_by(|left, right| right.0.cmp(&left.0).then_with(|| left.1.cmp(&right.1)));
    baseline_items.truncate(100);
    let baseline_top_five = baseline_items
        .iter()
        .take(5)
        .map(|(_, id)| id.clone())
        .collect::<BTreeSet<_>>();
    evidence.baseline_n = expected.len();
    evidence.baseline_hits = expected
        .iter()
        .filter(|id| baseline_top_five.contains(*id))
        .count();

    let root_marker = "ZQX-M015-ROOT-SUMMARY";
    let root_summary_written = matches!(
        store
            .apply_project_summary(
                bot.folder_id.clone(),
                format!("{root_marker} project continuity summary"),
                0,
                6,
            )
            .await
            .map_err(|error| format!("agent project summary: {error}"))?,
        SummaryUpdate::Written(_)
    );
    store
        .create_memory_with_id_for_evaluation(
            "m015-agent-root-fact".into(),
            evidence_memory(
                "project",
                Some(bot.folder_id.as_str()),
                "fact",
                "Root project briefing",
                "The root project briefing accompanies the visible project summary.",
                EVIDENCE_NORMAL,
                Vec::new(),
            ),
        )
        .await
        .map_err(|error| format!("agent root fact: {error}"))?;
    let root_recall = WakeRecall {
        trigger: "timer".into(),
        reason: "root project summary briefing".into(),
    };
    let root_context = build_bot_context(
        &store,
        &bot,
        &bot.conversation_id,
        None,
        ContextProfile::Wake,
        ContextInputs {
            pending_message_id: None,
            recall: Some(&root_recall),
            outcomes: &[],
        },
    )
    .await;
    evidence.root_summary_n = 1;
    evidence.root_summary_visible =
        root_summary_written && root_context.rendered.contains(root_marker);

    let secret = "ZQX-M015-DESCENDANT-SECRET";
    store
        .create_memory_with_id_for_evaluation(
            "m015-agent-descendant-secret".into(),
            evidence_memory(
                "project",
                Some(&grandchild_folder),
                "fact",
                "Descendant private record",
                &format!("{secret} must not cross into its parent contexts."),
                EVIDENCE_NORMAL,
                vec!["descendant".into()],
            ),
        )
        .await
        .map_err(|error| format!("agent descendant secret: {error}"))?;
    let descendant_recall = WakeRecall {
        trigger: "timer".into(),
        reason: "descendant private record ZQX-M015-DESCENDANT-SECRET".into(),
    };
    let root_checked = build_bot_context(
        &store,
        &bot,
        &bot.conversation_id,
        None,
        ContextProfile::Wake,
        ContextInputs {
            pending_message_id: None,
            recall: Some(&descendant_recall),
            outcomes: &[],
        },
    )
    .await;
    let child_checked = store
        .agent_memory_context(
            MemorySubject::Agent {
                agent_id: child.id.clone(),
            },
            vec![
                "descendant".into(),
                "private".into(),
                "record".into(),
                "zqx".into(),
                "secret".into(),
            ],
            8 * 1024,
        )
        .await
        .map_err(|error| format!("agent descendant context: {error}"))?;
    evidence.descendant_n = 2;
    if root_checked.rendered.contains(secret) {
        evidence.descendant_leaks += 1;
    }
    if child_checked.as_ref().is_some_and(|context| {
        context.rendered_bytes > 0
            && context
                .items
                .iter()
                .any(|item| item.title.contains(secret) || item.text.contains(secret))
    }) {
        evidence.descendant_leaks += 1;
    }
    if evidence.descendant_leaks != 0 {
        return Err("descendant text leaked into an ancestor context".into());
    }
    Ok(evidence)
}

async fn measure_lifecycle_evidence() -> Result<LifecycleEvidence, String> {
    let (_directory, store) = evidence_store("lifecycle").await?;
    let folder = store
        .create_folder("M015 lifecycle project".into())
        .await
        .map_err(|error| format!("lifecycle folder: {error}"))?
        .id;
    let target = store
        .create_memory_with_id_for_evaluation(
            "m015-lifecycle-cold".into(),
            evidence_memory(
                "project",
                Some(&folder),
                "fact",
                "Ledger42 Cold Archive",
                "Ledger42 Cold Archive is the cold audit record.",
                EVIDENCE_NORMAL,
                vec!["Ledger42".into()],
            ),
        )
        .await
        .map_err(|error| format!("lifecycle cold target: {error}"))?;
    let pinned = store
        .create_memory_with_id_for_evaluation(
            "m015-lifecycle-pinned".into(),
            evidence_memory(
                "project",
                Some(&folder),
                "fact",
                "Pinned protected record",
                "A pinned row is protected from the cold pass.",
                EVIDENCE_PINNED,
                Vec::new(),
            ),
        )
        .await
        .map_err(|error| format!("lifecycle pinned: {error}"))?;
    let profile = store
        .create_memory_with_id_for_evaluation(
            "m015-lifecycle-profile".into(),
            evidence_memory(
                "project",
                Some(&folder),
                "profile",
                "Profile protected record",
                "A profile row is protected from the cold pass.",
                EVIDENCE_PINNED,
                Vec::new(),
            ),
        )
        .await
        .map_err(|error| format!("lifecycle profile: {error}"))?;
    let sensitive = store
        .create_memory_with_id_for_evaluation(
            "m015-lifecycle-sensitive".into(),
            evidence_memory(
                "project",
                Some(&folder),
                "fact",
                "Sensitive protected record",
                "A sensitive row is protected from the cold pass.",
                EVIDENCE_SENSITIVE,
                Vec::new(),
            ),
        )
        .await
        .map_err(|error| format!("lifecycle sensitive: {error}"))?;
    let edited = store
        .create_memory_with_id_for_evaluation(
            "m015-lifecycle-edited".into(),
            evidence_memory(
                "project",
                Some(&folder),
                "fact",
                "Edited protected record",
                "An owner-edited row is protected from the cold pass.",
                EVIDENCE_NORMAL,
                Vec::new(),
            ),
        )
        .await
        .map_err(|error| format!("lifecycle edited: {error}"))?;
    store
        .update_memory(
            edited.id.clone(),
            MemoryPatch {
                content: Some("The owner edited this protected record.".into()),
                ..Default::default()
            },
        )
        .await
        .map_err(|error| format!("lifecycle edit: {error}"))?;
    let protected = [
        pinned.id.clone(),
        profile.id.clone(),
        sensitive.id.clone(),
        edited.id.clone(),
    ];
    let connection = rusqlite::Connection::open(store.path())
        .map_err(|error| format!("lifecycle connection: {error}"))?;
    for id in std::iter::once(&target.id).chain(protected.iter()) {
        connection
            .execute("UPDATE memories SET updated_at_ms=1 WHERE id=?1", [id])
            .map_err(|error| format!("lifecycle age {id}: {error}"))?;
    }
    let cold_pass = store
        .mark_cold_candidates(40_000_000_000, 500)
        .await
        .map_err(|error| format!("lifecycle cold pass: {error}"))?;
    let target_item = store
        .memory_item(target.id.clone())
        .await
        .map_err(|error| format!("lifecycle target read: {error}"))?
        .ok_or_else(|| "the cold target disappeared".to_owned())?;
    let mut evidence = LifecycleEvidence {
        cold_mark_hits: usize::from(cold_pass.cold_marked == 1 && target_item.cold),
        cold_mark_n: 1,
        protected_not_cold_n: protected.len(),
        ..Default::default()
    };
    for id in &protected {
        let item = store
            .memory_item(id.clone())
            .await
            .map_err(|error| format!("lifecycle protected read {id}: {error}"))?
            .ok_or_else(|| format!("protected row {id} disappeared"))?;
        if !item.cold {
            evidence.protected_not_cold_hits += 1;
        }
    }

    let policy = project_evidence_policy(&folder);
    let cold_page = store
        .memory_unified_search(
            policy.clone(),
            MemoryUnifiedFilter {
                query: Some("Ledger42 Cold Archive".into()),
                object_type: Some("fact".into()),
                kind: None,
                status: Some("active".into()),
                topic: None,
                since_ms: None,
                limit: 5,
                cursor: None,
            },
        )
        .await
        .map_err(|error| format!("lifecycle cold search: {error}"))?;
    let target_unified = format!("mem:{}", target.id);
    evidence.cold_search_n = 1;
    evidence.cold_search_hits = usize::from(
        cold_page
            .items
            .iter()
            .take(5)
            .any(|item| item.id == target_unified),
    );
    let exact = store
        .memory_cold_exact_match(policy.clone(), "Ledger42 Cold Archive".into())
        .await
        .map_err(|error| format!("lifecycle exact match: {error}"))?;
    evidence.exact_cold_match_n = 1;
    evidence.exact_cold_match_hits = usize::from(
        matches!(exact, Some(MemoryUnifiedRecord::Fact(ref item)) if item.id == target.id),
    );
    let ordinary = store
        .retrieve_memories_with_policy(
            Some(folder.clone()),
            false,
            "Ledger42 Cold Archive".into(),
            10,
        )
        .await
        .map_err(|error| format!("lifecycle ordinary retrieval: {error}"))?;
    evidence.ordinary_n = 1;
    evidence.ordinary_cold_rows = ordinary
        .iter()
        .filter(|scored| scored.item.id == target.id || scored.item.cold)
        .count();
    let nonmatching_run = store
        .begin_run(BeginRun {
            conversation_id: store
                .create_conversation()
                .await
                .map_err(|error| format!("lifecycle conversation: {error}"))?
                .id,
            user_content: "Summarize the quarterly maintenance schedule.".into(),
            tool: None,
            attachments: Vec::new(),
            evidence_ids: Vec::new(),
            model_connection_id: "connection".into(),
            model_id: "model".into(),
            scheduled_task_run_id: None,
        })
        .await
        .map_err(|error| format!("lifecycle nonmatching run: {error}"))?;
    let nonmatching = memory::prepare(
        &store,
        &nonmatching_run.run,
        Some(&folder),
        Some("M015 lifecycle"),
        true,
        "Summarize the quarterly maintenance schedule.",
    )
    .await;
    evidence.nonmatching_prompt_exclusion_n = 1;
    evidence.nonmatching_prompt_exclusion_hits =
        usize::from(!nonmatching.block.as_deref().is_some_and(|block| {
            block.contains("[cold]") || block.contains("Ledger42 Cold Archive")
        }));
    complete_evidence_run(
        &store,
        nonmatching_run.run.id.clone(),
        "Quarterly maintenance schedule summarized.",
    )
    .await?;

    let exact_run = store
        .begin_run(BeginRun {
            conversation_id: store
                .create_conversation()
                .await
                .map_err(|error| format!("lifecycle exact conversation: {error}"))?
                .id,
            user_content: "Please recall Ledger42 Cold Archive for the audit.".into(),
            tool: None,
            attachments: Vec::new(),
            evidence_ids: Vec::new(),
            model_connection_id: "connection".into(),
            model_id: "model".into(),
            scheduled_task_run_id: None,
        })
        .await
        .map_err(|error| format!("lifecycle exact run: {error}"))?;
    let exact_prepared = memory::prepare(
        &store,
        &exact_run.run,
        Some(&folder),
        Some("M015 lifecycle"),
        true,
        "Please recall Ledger42 Cold Archive for the audit.",
    )
    .await;
    let exact_block = exact_prepared.block.as_deref().unwrap_or_default();
    let position = exact_prepared
        .snapshot
        .item_ids
        .iter()
        .position(|id| id == &target.id)
        .map(|index| index + 1);
    evidence.exact_cold_context_n = 1;
    evidence.exact_cold_context_hits = usize::from(
        exact_block.contains("[cold] [mem:")
            && exact_block.contains("Ledger42 Cold Archive")
            && position.is_some(),
    );
    let final_text = position.map_or_else(
        || "The audited record was not present in context.".to_owned(),
        |position| format!("The audited record is [mem:{position}]."),
    );
    complete_evidence_run(&store, exact_run.run.id.clone(), &final_text).await?;
    let warmed = store
        .memory_item(target.id.clone())
        .await
        .map_err(|error| format!("lifecycle warmed read: {error}"))?
        .ok_or_else(|| "the warmed target disappeared".to_owned())?;
    let citation_count: i64 = connection
        .query_row(
            "SELECT citation_count FROM memories WHERE id=?1",
            [&target.id],
            |row| row.get(0),
        )
        .map_err(|error| format!("lifecycle citation read: {error}"))?;
    evidence.warm_on_citation_n = 1;
    evidence.warm_on_citation_hits = usize::from(!warmed.cold && citation_count >= 1);

    let (_restore_directory, restore_store) = evidence_store("lifecycle-restore").await?;
    let restore_folder = restore_store
        .create_folder("M015 restore project".into())
        .await
        .map_err(|error| format!("restore folder: {error}"))?
        .id;
    let protected_predecessor = restore_store
        .create_memory_with_id_for_evaluation(
            "m015-restore-protected-pred".into(),
            evidence_memory(
                "project",
                Some(&restore_folder),
                "fact",
                "Original protected restore policy",
                "The original portal retention policy predates its replacement.",
                EVIDENCE_NORMAL,
                Vec::new(),
            ),
        )
        .await
        .map_err(|error| format!("restore protected predecessor: {error}"))?;
    let protected_outcome = restore_store
        .apply_memory_candidates(
            "project".into(),
            Some(restore_folder.clone()),
            vec![MemoryCandidate {
                memory: evidence_memory(
                    "project",
                    Some(&restore_folder),
                    "fact",
                    "Replacement protected restore policy",
                    "The replacement portal retention policy is pinned and protected.",
                    EVIDENCE_PINNED,
                    Vec::new(),
                ),
                supersede_id: Some(protected_predecessor.id.clone()),
            }],
        )
        .await
        .map_err(|error| format!("restore protected successor: {error}"))?;
    let protected_successor = protected_outcome
        .created
        .first()
        .cloned()
        .ok_or_else(|| "the protected successor was not created".to_owned())?;
    let before_pred = restore_store
        .memory_item(protected_predecessor.id.clone())
        .await
        .map_err(|error| format!("restore predecessor before refusal: {error}"))?
        .ok_or_else(|| "the protected predecessor disappeared".to_owned())?;
    let before_succ = restore_store
        .memory_item(protected_successor.id.clone())
        .await
        .map_err(|error| format!("restore successor before refusal: {error}"))?
        .ok_or_else(|| "the protected successor disappeared".to_owned())?;
    let refused = restore_store
        .update_memory(
            protected_predecessor.id.clone(),
            MemoryPatch {
                restore: Some(true),
                ..Default::default()
            },
        )
        .await;
    if !matches!(refused, Err(ref error) if error.0.contains("successor_protected")) {
        return Err(format!(
            "restoring before a protected successor was not refused: {refused:?}"
        ));
    }
    let after_pred = restore_store
        .memory_item(protected_predecessor.id.clone())
        .await
        .map_err(|error| format!("restore predecessor after refusal: {error}"))?
        .ok_or_else(|| "the protected predecessor disappeared after refusal".to_owned())?;
    let after_succ = restore_store
        .memory_item(protected_successor.id.clone())
        .await
        .map_err(|error| format!("restore successor after refusal: {error}"))?
        .ok_or_else(|| "the protected successor disappeared after refusal".to_owned())?;
    if before_pred.status != after_pred.status
        || before_succ.status != after_succ.status
        || after_pred.status != "superseded"
        || after_succ.status != "active"
    {
        return Err("a refused protected restore changed row states".into());
    }

    let predecessor = restore_store
        .create_memory_with_id_for_evaluation(
            "m015-restore-pred".into(),
            evidence_memory(
                "project",
                Some(&restore_folder),
                "fact",
                "Original portal restore policy",
                "The original portal routing policy predates its replacement.",
                EVIDENCE_NORMAL,
                Vec::new(),
            ),
        )
        .await
        .map_err(|error| format!("restore predecessor: {error}"))?;
    let outcome = restore_store
        .apply_memory_candidates(
            "project".into(),
            Some(restore_folder.clone()),
            vec![MemoryCandidate {
                memory: evidence_memory(
                    "project",
                    Some(&restore_folder),
                    "fact",
                    "Replacement portal restore policy",
                    "The replacement portal routing policy is unprotected.",
                    EVIDENCE_NORMAL,
                    Vec::new(),
                ),
                supersede_id: Some(predecessor.id.clone()),
            }],
        )
        .await
        .map_err(|error| format!("restore successor: {error}"))?;
    let successor = outcome
        .created
        .first()
        .cloned()
        .ok_or_else(|| "the unprotected successor was not created".to_owned())?;
    let restored = restore_store
        .update_memory(
            predecessor.id.clone(),
            MemoryPatch {
                restore: Some(true),
                ..Default::default()
            },
        )
        .await
        .map_err(|error| format!("restore unprotected: {error}"))?
        .ok_or_else(|| "the restorable predecessor disappeared".to_owned())?;
    let superseded_successor = restore_store
        .memory_item(successor.id.clone())
        .await
        .map_err(|error| format!("restore successor read: {error}"))?
        .ok_or_else(|| "the superseded successor disappeared".to_owned())?;
    evidence.restore_success_n = 1;
    evidence.restore_success_hits =
        usize::from(restored.status == "active" && superseded_successor.status == "superseded");

    let (_duplicate_directory, duplicate_store) = evidence_store("lifecycle-duplicate").await?;
    let duplicate_folder = duplicate_store
        .create_folder("M015 duplicate project".into())
        .await
        .map_err(|error| format!("duplicate folder: {error}"))?
        .id;
    for index in 0..510 {
        duplicate_store
            .create_memory_with_id_for_evaluation(
                format!("m015-dup-filler-{index:03}"),
                evidence_memory(
                    "project",
                    Some(&duplicate_folder),
                    "fact",
                    &format!("Unique maintenance filler {index:03}"),
                    &format!("The unique filler {index:03} mentions item number {index:03} only."),
                    EVIDENCE_NORMAL,
                    vec![format!("UniqueFiller{index:03}")],
                ),
            )
            .await
            .map_err(|error| format!("duplicate filler {index}: {error}"))?;
    }
    let duplicate_title = "Duplicate maintenance ledger";
    let duplicate_content = "The duplicate maintenance ledger records the same quarter close.";
    let first = duplicate_store
        .create_memory_with_id_for_evaluation(
            "m015-dup-a".into(),
            evidence_memory(
                "project",
                Some(&duplicate_folder),
                "fact",
                duplicate_title,
                duplicate_content,
                EVIDENCE_NORMAL,
                vec!["DuplicateM015".into()],
            ),
        )
        .await
        .map_err(|error| format!("duplicate first: {error}"))?;
    let second = duplicate_store
        .create_memory_with_id_for_evaluation(
            "m015-dup-b".into(),
            evidence_memory(
                "project",
                Some(&duplicate_folder),
                "fact",
                duplicate_title,
                duplicate_content,
                EVIDENCE_NORMAL,
                vec!["DuplicateM015".into()],
            ),
        )
        .await
        .map_err(|error| format!("duplicate second: {error}"))?;
    let duplicate_connection = rusqlite::Connection::open(duplicate_store.path())
        .map_err(|error| format!("duplicate connection: {error}"))?;
    duplicate_connection
        .execute(
            "UPDATE memories SET updated_at_ms=1 WHERE id LIKE 'm015-dup-filler-%'",
            [],
        )
        .map_err(|error| format!("duplicate filler timestamps: {error}"))?;
    duplicate_connection
        .execute(
            "UPDATE memories SET updated_at_ms=1000 WHERE id=?1",
            [&first.id],
        )
        .map_err(|error| format!("duplicate first timestamp: {error}"))?;
    duplicate_connection
        .execute(
            "UPDATE memories SET updated_at_ms=1001 WHERE id=?1",
            [&second.id],
        )
        .map_err(|error| format!("duplicate second timestamp: {error}"))?;
    let rows_before: i64 = duplicate_connection
        .query_row(
            "SELECT count(*) FROM memories WHERE folder_id=?1",
            [&duplicate_folder],
            |row| row.get(0),
        )
        .map_err(|error| format!("duplicate row count before: {error}"))?;
    let consolidation = duplicate_store
        .consolidate_memories(
            "project".into(),
            Some(duplicate_folder.clone()),
            500,
            8,
            MEMORY_MAINTENANCE_TIMEOUT,
        )
        .await
        .map_err(|error| format!("duplicate consolidation: {error}"))?;
    let rows_after: i64 = duplicate_connection
        .query_row(
            "SELECT count(*) FROM memories WHERE folder_id=?1",
            [&duplicate_folder],
            |row| row.get(0),
        )
        .map_err(|error| format!("duplicate row count after: {error}"))?;
    let first_after = duplicate_store
        .memory_item(first.id.clone())
        .await
        .map_err(|error| format!("duplicate first read: {error}"))?
        .ok_or_else(|| "the first duplicate disappeared".to_owned())?;
    let second_after = duplicate_store
        .memory_item(second.id.clone())
        .await
        .map_err(|error| format!("duplicate second read: {error}"))?
        .ok_or_else(|| "the second duplicate disappeared".to_owned())?;
    let one_superseded = usize::from(first_after.status == "superseded")
        + usize::from(second_after.status == "superseded");
    let active_peer = first_after.status == "active" || second_after.status == "active";
    evidence.duplicate_supersession_n = 1;
    evidence.duplicate_supersession_hits = usize::from(
        rows_before == rows_after
            && consolidation.superseded.len() == 1
            && one_superseded == 1
            && active_peer,
    );
    Ok(evidence)
}

const REPLAY_FULL_SCHEDULE: [(u32, usize, usize); 3] =
    [(30, 10, 100), (90, 30, 300), (180, 60, 500)];
const REPLAY_SMALL_SCHEDULE: [(u32, usize, usize); 3] = [(30, 2, 4), (90, 4, 8), (180, 6, 12)];

async fn replay_fact_present(store: &Store, folder_id: &str) -> Result<bool, String> {
    let page = store
        .memory_unified_search(
            project_evidence_policy(folder_id),
            MemoryUnifiedFilter {
                query: Some("Arkwright".into()),
                object_type: Some("fact".into()),
                kind: None,
                status: Some("active".into()),
                topic: None,
                since_ms: None,
                limit: 5,
                cursor: None,
            },
        )
        .await
        .map_err(|error| format!("replay fact search: {error}"))?;
    Ok(page
        .items
        .iter()
        .any(|item| item.title.contains("Arkwright")))
}

async fn replay_unextracted_absent(store: &Store, folder_id: &str) -> Result<bool, String> {
    let page = store
        .memory_unified_search(
            project_evidence_policy(folder_id),
            MemoryUnifiedFilter {
                query: Some("ZQX-M015-UNEXTRACTED".into()),
                object_type: Some("fact".into()),
                kind: None,
                status: Some("active".into()),
                topic: None,
                since_ms: None,
                limit: 5,
                cursor: None,
            },
        )
        .await
        .map_err(|error| format!("replay unextracted search: {error}"))?;
    Ok(page.items.is_empty())
}

async fn measure_replay_with_schedule(
    schedule: &[(u32, usize, usize)],
) -> Result<ReplayEvidence, String> {
    let (_directory, store) = evidence_store("replay").await?;
    let bot = store
        .create_bot(Some("M015 replay owner".into()))
        .await
        .map_err(|error| format!("replay bot: {error}"))?;
    let root = store
        .bot_root_agent(bot.id.clone())
        .await
        .map_err(|error| format!("replay root: {error}"))?
        .ok_or_else(|| "the replay bot has no root agent".to_owned())?;
    let folder = bot.folder_id.clone();
    store
        .set_bot_model_binding(bot.id.clone(), "connection".into(), "model".into())
        .await
        .map_err(|error| format!("replay model binding: {error}"))?;
    store
        .set_bot_budget(bot.id.clone(), Some(100_000), Some(0))
        .await
        .map_err(|error| format!("replay budget: {error}"))?;
    let conversation_id = bot.conversation_id.clone();
    let detail = store
        .get_conversation(conversation_id.clone())
        .await
        .map_err(|error| format!("replay conversation: {error}"))?
        .ok_or_else(|| "the replay bot conversation disappeared".to_owned())?;
    let branch_id = detail.conversation.selected_branch_id.clone();
    let span_policy = MemoryAwarenessPolicy {
        subject: MemorySubject::Bot {
            agent_id: root.clone(),
        },
        folder_id: Some(folder.clone()),
        inherit_global: false,
        memory_enabled: true,
        incognito: false,
        paused: false,
    };
    let anchor_ms = 1_700_000_000_000_i64;
    let evidence_connection = evidence_connection(&store)?;
    let mut message_seq = 0_usize;
    let mut compactions_done = 0_usize;
    let mut wakes_done = 0_usize;
    let mut summary_max_bytes = 0_usize;
    let mut captured_spans: Vec<(String, String)> = Vec::new();
    let mut checkpoints = Vec::new();
    let mut fact_created = false;
    let mut fact_id = String::new();
    let mut compaction_success_hits = 0;
    let mut wake_success_hits = 0;
    let mut summary_size_hits = 0;
    let mut summary_size_n = 0;
    let (compaction_success_n, wake_success_n) = schedule
        .last()
        .map(|(_, compactions, wakes)| (*compactions, *wakes))
        .unwrap_or_default();

    for (day, target_compactions, target_wakes) in schedule {
        let day_ms = anchor_ms + i64::from(*day) * MONTHS_DAY_MS;
        while compactions_done < *target_compactions {
            let mut through_id = String::new();
            for offset in 0..6 {
                message_seq += 1;
                let id = format!("m015-replay-message-{message_seq:04}");
                let role = if offset % 2 == 0 { "user" } else { "assistant" };
                let text = if message_seq == 6 {
                    "ZQX-M015-UNEXTRACTED control note recorded only in raw transcript."
                } else {
                    "Routine long-horizon checkpoint note for the rolling conversation summary."
                };
                let content_json = serde_json::json!([
                    { "type": "text", "text": format!("{text} Entry {message_seq:04}.") }
                ])
                .to_string();
                let parent_id = if message_seq == 1 {
                    None
                } else {
                    Some(format!("m015-replay-message-{:04}", message_seq - 1))
                };
                evidence_connection
                    .execute(
                        "INSERT INTO messages(id,conversation_id,branch_id,parent_id,role,content_json,created_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7)",
                        rusqlite::params![
                            id,
                            conversation_id,
                            branch_id,
                            parent_id,
                            role,
                            content_json,
                            day_ms + i64::from(offset) * 1_000,
                        ],
                    )
                    .map_err(|error| format!("replay message insert: {error}"))?;
                evidence_connection
                    .execute(
                        "UPDATE branches SET tip_message_id=?2 WHERE id=?1",
                        rusqlite::params![branch_id, id],
                    )
                    .map_err(|error| format!("replay branch tip: {error}"))?;
                through_id = id;
            }
            if !fact_created {
                let fact = store
                    .create_memory_with_id_for_evaluation(
                        "m015-replay-fact".into(),
                        evidence_memory(
                            "project",
                            Some(&folder),
                            "fact",
                            "Arkwright commissioning record",
                            "Arkwright stays searchable after its compaction span leaves context.",
                            EVIDENCE_NORMAL,
                            vec!["Arkwright".into()],
                        ),
                    )
                    .await
                    .map_err(|error| format!("replay durable fact: {error}"))?;
                fact_id = fact.id;
                fact_created = true;
            }
            let detail = store
                .get_conversation(conversation_id.clone())
                .await
                .map_err(|error| format!("replay detail: {error}"))?
                .ok_or_else(|| "the replay conversation disappeared".to_owned())?;
            if detail.messages.len() < 6 {
                return Err("a replay compaction had fewer than six raw messages".into());
            }
            let pending = detail.messages[detail.messages.len() - 6..].to_vec();
            let previous = store
                .conversation_summary(conversation_id.clone(), branch_id.clone())
                .await
                .map_err(|error| format!("replay previous summary: {error}"))?;
            let version = previous
                .as_ref()
                .map(|record| record.version + 1)
                .unwrap_or(1);
            let summary = candidate_summary(
                previous.as_ref().map(|record| record.summary.as_str()),
                &pending,
                Some(version),
            );
            let update = store
                .apply_compaction_summary(
                    conversation_id.clone(),
                    branch_id.clone(),
                    through_id.clone(),
                    summary,
                    6,
                    None,
                    "unextractable".into(),
                )
                .await
                .map_err(|error| format!("replay compaction: {error}"))?;
            if let SummaryUpdate::Written(record) = update {
                compaction_success_hits += 1;
                summary_max_bytes = summary_max_bytes.max(record.summary.len());
                let node_id =
                    format!("summary:span:{root}:{conversation_id}:{branch_id}:{through_id}");
                if let Some(opened) = store
                    .memory_unified_open(span_policy.clone(), format!("summary:{node_id}"))
                    .await
                    .map_err(|error| format!("replay span open: {error}"))?
                {
                    let encoded = serde_json::to_string(&opened)
                        .map_err(|error| format!("replay span encode: {error}"))?;
                    captured_spans.push((node_id, encoded));
                }
            }
            compactions_done += 1;
        }

        while wakes_done < *target_wakes {
            let scheduled_for = day_ms - 1_000;
            let wake = store
                .enqueue_bot_wake(
                    bot.id.clone(),
                    "timer".into(),
                    format!("M015 long-horizon wake {}", wakes_done + 1),
                    scheduled_for,
                    day_ms - MONTHS_DAY_MS,
                    day_ms + MONTHS_DAY_MS,
                )
                .await
                .map_err(|error| format!("replay wake enqueue {wakes_done}: {error}"))?;
            let Some(claimed) = store
                .claim_due_bot_wake(now_ms(), "2099-12-31".into(), 8)
                .await
                .map_err(|error| format!("replay wake claim {wakes_done}: {error}"))?
            else {
                let _ = wake;
                wakes_done += 1;
                continue;
            };
            let settlement = store
                .finish_bot_wake(
                    claimed.id,
                    claimed.lease_token,
                    "completed".into(),
                    None,
                    None,
                    None,
                    0,
                    i64::MAX,
                )
                .await
                .map_err(|error| format!("replay wake finish {wakes_done}: {error}"))?;
            wake_success_hits += usize::from(settlement.applied);
            let _ = wake;
            wakes_done += 1;
        }

        let fact_survived = replay_fact_present(&store, &folder).await?;
        let unextracted_absent = replay_unextracted_absent(&store, &folder).await?;
        let latest = store
            .conversation_summary(conversation_id.clone(), branch_id.clone())
            .await
            .map_err(|error| format!("replay checkpoint summary: {error}"))?;
        let context = build_bot_context(
            &store,
            &bot,
            &conversation_id,
            None,
            ContextProfile::Wake,
            ContextInputs::default(),
        )
        .await;
        let context_ok = latest
            .as_ref()
            .is_some_and(|latest| context.summary_version == Some(latest.version));
        let summary_bytes = latest.as_ref().map_or(0, |latest| latest.summary.len());
        let summary_version = latest.as_ref().map_or(-1, |latest| latest.version);
        summary_max_bytes = summary_max_bytes.max(summary_bytes);
        summary_size_n += 1;
        summary_size_hits += usize::from((1..=4_096).contains(&summary_bytes));
        checkpoints.push(ReplayCheckpoint {
            day: *day,
            compactions: compactions_done,
            wakes: wakes_done,
            summary_bytes,
            summary_version,
            fact_survived,
            unextracted_absent,
            context_ok,
        });
    }

    let mut seen_spans = BTreeSet::new();
    let mut cursor = None;
    loop {
        let page = store
            .memory_unified_search(
                span_policy.clone(),
                MemoryUnifiedFilter {
                    query: None,
                    object_type: Some("summary".into()),
                    kind: None,
                    status: Some("active".into()),
                    topic: None,
                    since_ms: None,
                    limit: 20,
                    cursor,
                },
            )
            .await
            .map_err(|error| format!("replay summary pagination: {error}"))?;
        for item in &page.items {
            if !item.id.starts_with("summary:summary:span:")
                && !item.id.starts_with("summary:span:")
            {
                continue;
            }
            let node_id = item
                .id
                .strip_prefix("summary:")
                .unwrap_or(item.id.as_str())
                .to_owned();
            let opened = store
                .memory_unified_open(span_policy.clone(), item.id.clone())
                .await
                .map_err(|error| format!("replay span compare open: {error}"))?;
            let encoded = serde_json::to_string(&opened)
                .map_err(|error| format!("replay span compare encode: {error}"))?;
            if let Some((_, original)) = captured_spans
                .iter()
                .find(|(captured, _)| captured == &node_id)
                && original == &encoded
            {
                seen_spans.insert(node_id);
            }
        }
        cursor = page.next_cursor;
        if cursor.is_none() {
            break;
        }
    }
    let immutable_span_n = compactions_done;
    let immutable_span_hits = seen_spans.len();
    let immutable_spans = immutable_span_n > 0 && immutable_span_hits == immutable_span_n;
    let summary_within_4kib = summary_size_n > 0 && summary_size_hits == summary_size_n;
    if fact_id.is_empty() {
        return Err("the replay durable fact was never created".into());
    }
    Ok(ReplayEvidence {
        compactions: compactions_done,
        compaction_success_hits,
        compaction_success_n,
        wakes: wakes_done,
        wake_success_hits,
        wake_success_n,
        summary_size_hits,
        summary_size_n,
        immutable_span_hits,
        immutable_span_n,
        summary_max_bytes,
        summary_within_4kib,
        span_nodes: captured_spans.len(),
        immutable_spans,
        checkpoints,
    })
}

async fn measure_replay_evidence() -> Result<ReplayEvidence, String> {
    measure_replay_with_schedule(&REPLAY_FULL_SCHEDULE).await
}

const LATENCY_SIZES: [usize; 4] = [1_000, 10_000, 50_000, 100_000];
const LATENCY_WARMUP: usize = 5;
const LATENCY_SAMPLES: usize = 40;
/// Seed rows are anchored one day before the run so they stay inside the
/// store's 180-day unused-retention window on any calendar date. All rows
/// share one timestamp, preserving deterministic ordering.
const LATENCY_SEED_AGE_MS: i64 = 86_400_000;
const LATENCY_RECONCILE_MAX_ROWS: usize = 10_000;
const LATENCY_QUERIES: [&str; 8] = [
    "Ledger42 settlement",
    "Ledger42 finance account",
    "Ledger42 audit archive",
    "Ledger42 cold record",
    "Ledger42 reconciliation",
    "Ledger42 quarterly note",
    "Ledger42 insurance entry",
    "Ledger42 treasury ledger",
];

fn latency_sizes() -> Vec<usize> {
    let full = std::env::var("EGGUI_MEMORY_EVAL_LATENCY_FULL")
        .ok()
        .as_deref()
        == Some("1");
    if full {
        LATENCY_SIZES.to_vec()
    } else {
        LATENCY_SIZES[..2].to_vec()
    }
}

fn latency_query(index: usize) -> &'static str {
    LATENCY_QUERIES[index % LATENCY_QUERIES.len()]
}

fn latency_build_profile() -> String {
    if cfg!(debug_assertions) {
        "test-debug".into()
    } else {
        "test-release".into()
    }
}

fn latency_unified_filter(query: &str) -> MemoryUnifiedFilter {
    MemoryUnifiedFilter {
        query: Some(query.to_owned()),
        object_type: Some("fact".into()),
        kind: None,
        status: Some("active".into()),
        topic: None,
        since_ms: None,
        limit: 5,
        cursor: None,
    }
}

fn latency_target(
    operation: &'static str,
    metric: &LatencyMetricEvidence,
    target_us: u128,
) -> LatencyTargetEvidence {
    LatencyTargetEvidence {
        operation,
        p95_us: metric.p95_us,
        samples_n: metric.samples_n,
        target_us,
        met: metric.samples_n > 0 && metric.p95_us <= target_us,
    }
}

fn latency_metric_json(metric: &LatencyMetricEvidence) -> serde_json::Value {
    let value = |us: u128| {
        eval_metric(
            Some(serde_json::json!(us as f64 / 1_000.0)),
            metric.samples_n,
        )
    };
    serde_json::json!({
        "p50_ms": value(metric.p50_us),
        "p95_ms": value(metric.p95_us),
        "p99_ms": value(metric.p99_us),
        "samples_n": metric.samples_n,
        "failed_n": metric.failed_n
    })
}

fn latency_matrix_body_json(evidence: &LatencyEvidence) -> serde_json::Value {
    let sizes = evidence
        .sizes
        .iter()
        .map(|size| {
            let targets = size
                .targets
                .iter()
                .map(|target| {
                    serde_json::json!({
                        "operation": target.operation,
                        "p95_ms": eval_metric(Some(serde_json::json!(target.p95_us as f64 / 1_000.0)), target.samples_n),
                        "target_ms": target.target_us as f64 / 1_000.0,
                        "samples_n": target.samples_n,
                        "met": target.met
                    })
                })
                .collect::<Vec<_>>();
            serde_json::json!({
                "items_n": size.items_n,
                "awareness_stale": size.awareness_stale,
                "awareness_items_n": size.awareness_items_n,
                "fact_v4": latency_metric_json(&size.fact_v4),
                "fact_v5_opt_in": latency_metric_json(&size.fact_v5_opt_in),
                "awareness_snapshot": latency_metric_json(&size.awareness_snapshot),
                "unified_search": latency_metric_json(&size.unified_search),
                "agent_context": latency_metric_json(&size.agent_context),
                "targets": targets
            })
        })
        .collect::<Vec<_>>();
    serde_json::json!({
        "status": "measured at opt-in latency scale",
        "host": evidence.host,
        "build_profile": evidence.build_profile,
        "seed": evidence.seed,
        "queries_n": evidence.queries_n,
        "warmup_n": evidence.warmup_n,
        "sample_n": evidence.sample_n,
        "sizes": sizes
    })
}

fn latency_matrix_json(evidence: &LatencyEvidence) -> serde_json::Value {
    latency_matrix_json_with_scale(evidence, "latency")
}

fn latency_matrix_json_with_scale(evidence: &LatencyEvidence, scale: &str) -> serde_json::Value {
    let mut value = latency_matrix_body_json(evidence);
    value["provenance"] = latency_provenance(evidence, scale);
    value
}

fn latency_report_json(evidence: &LatencyEvidence) -> serde_json::Value {
    serde_json::json!({
        "baseline_commit": "8fd8325",
        "schema_version": eggui_store::SCHEMA_VERSION,
        "retrieval_version_default": MEMORY_RETRIEVAL_VERSION,
        "landed_plans": ["M011", "M012", "M013", "M014", "M015", "Agents 003", "Agents 004"],
        "scale": "latency",
        "seed": evidence.seed,
        "host": evidence.host,
        "build_profile": evidence.build_profile,
        "counts": {
            "size_n": evidence.sizes.len(),
            "items_n": evidence.sizes.iter().map(|size| size.items_n).collect::<Vec<_>>(),
            "sample_n": evidence.sample_n,
            "warmup_n": evidence.warmup_n,
            "queries_n": evidence.queries_n
        },
        "latency_matrix": latency_matrix_json(evidence),
        "known_limits": [
            "Latency evidence only; retrieval-quality metrics and the M004 gate are measured by the opt-in Months corpus run.",
            "A 50k latency target miss is recorded in latency_matrix.targets and blocks a default retrieval flip.",
            "Targets are recorded only at 50k; 100k has no target decision."
        ]
    })
}

async fn seed_latency_store(store: &Store, folder: &str, items_n: usize) -> Result<(), String> {
    let seeded_at_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|error| format!("latency fixture clock: {error}"))?
        .as_millis() as i64
        - LATENCY_SEED_AGE_MS;
    let mut rows = Vec::with_capacity(items_n);
    for index in 0..items_n {
        let id = format!("latency-{index:06}");
        let selective = index % 100 == 0;
        let (title, content) = if selective {
            (
                format!("Ledger42 finance settlement archive record {index:06}"),
                format!(
                    "The Ledger42 archive records finance settlement account audit note {index:06} for quarterly reconciliation."
                ),
            )
        } else {
            (
                format!("Latency fixture record {index:06}"),
                format!("Routine memory note {index:06} covers scheduling, rosters and supplies."),
            )
        };
        rows.push(BulkRow {
            id,
            scope: "project",
            folder_id: Some(folder.to_owned()),
            kind: "fact",
            title,
            content,
            confidence: 0.9,
            importance: 3,
            sensitivity: "normal",
            pinned: false,
            status: "active",
            superseded_by: None,
            superseded_reason: None,
            valid_to_ms: None,
            updated_at_ms: seeded_at_ms,
            cold_at_ms: None,
            entities: if selective {
                vec!["Ledger42".to_owned()]
            } else {
                Vec::new()
            },
        });
    }
    let connection = rusqlite::Connection::open(store.path())
        .map_err(|error| format!("latency fixture connection: {error}"))?;
    let triggers = suspend_triggers(&connection);
    let result = (|| -> Result<(), String> {
        connection
            .execute_batch("BEGIN IMMEDIATE")
            .map_err(|error| format!("latency fixture begin: {error}"))?;
        match bulk_insert_rows(&connection, &rows) {
            Ok(()) => connection
                .execute_batch("COMMIT")
                .map_err(|error| format!("latency fixture commit: {error}")),
            Err(error) => {
                let _ = connection.execute_batch("ROLLBACK");
                Err(format!("latency fixture insert: {error}"))
            }
        }
    })();
    restore_triggers(&connection, &triggers);
    result?;
    rebuild_fixture_v5_fts(&connection)
        .map_err(|error| format!("latency fixture v5 fts: {error}"))?;
    rebuild_awareness_rollups(&connection)
        .map_err(|error| format!("latency fixture awareness rollups: {error}"))?;
    drop(connection);
    store
        .rebuild_memory_index()
        .await
        .map_err(|error| format!("latency memory index {items_n}: {error}"))?;
    store
        .rebuild_memory_unified_index()
        .await
        .map_err(|error| format!("latency unified index {items_n}: {error}"))?;
    Ok(())
}

async fn measure_latency_size(items_n: usize) -> Result<LatencySizeEvidence, String> {
    let (_directory, store) = evidence_store(&format!("latency-{items_n}")).await?;
    let bot = store
        .create_bot(Some(format!("M015 latency owner {items_n}")))
        .await
        .map_err(|error| format!("latency bot {items_n}: {error}"))?;
    let root = store
        .bot_root_agent(bot.id.clone())
        .await
        .map_err(|error| format!("latency root {items_n}: {error}"))?
        .ok_or_else(|| format!("the latency bot {items_n} has no root agent"))?;
    let folder = bot.folder_id.clone();
    seed_latency_store(&store, &folder, items_n).await?;
    if items_n <= LATENCY_RECONCILE_MAX_ROWS {
        store
            .reconcile_memory_awareness_scope(
                format!("project:{folder}"),
                LATENCY_RECONCILE_MAX_ROWS,
            )
            .await
            .map_err(|error| format!("latency awareness reconcile {items_n}: {error}"))?;
    }
    assert_eq!(
        store
            .memory_counts()
            .await
            .map_err(|error| format!("latency counts {items_n}: {error}"))?
            .1,
        items_n as i64
    );

    let policy = MemoryAwarenessPolicy {
        subject: MemorySubject::Bot {
            agent_id: root.clone(),
        },
        folder_id: Some(folder.clone()),
        inherit_global: false,
        memory_enabled: true,
        incognito: false,
        paused: false,
    };
    let agent_subject = MemorySubject::Agent {
        agent_id: root.clone(),
    };
    let query_terms = vec![
        "ledger42".to_owned(),
        "settlement".to_owned(),
        "audit".to_owned(),
        "archive".to_owned(),
    ];

    let probe = store
        .memory_awareness_snapshot(policy.clone(), Vec::new(), None)
        .await
        .map_err(|error| format!("latency awareness probe {items_n}: {error}"))?
        .ok_or_else(|| format!("the latency awareness snapshot {items_n} was absent"))?;
    let awareness_stale = probe.stale;
    let awareness_items_n = probe.total_items;
    if items_n <= LATENCY_RECONCILE_MAX_ROWS && awareness_items_n <= 0 {
        return Err(format!(
            "the reconciled latency awareness snapshot {items_n} held no items"
        ));
    }
    if items_n > LATENCY_RECONCILE_MAX_ROWS && !awareness_stale {
        return Err(format!(
            "the unscanned latency awareness snapshot {items_n} did not report stale"
        ));
    }

    let probe_query = latency_query(0).to_owned();
    let probe_scores = store
        .retrieve_memories_with_policy(Some(folder.clone()), false, probe_query.clone(), 10)
        .await
        .map_err(|error| format!("latency fact probe {items_n}: {error}"))?;
    if probe_scores.is_empty() {
        return Err(format!(
            "the latency fact retrieval probe {items_n} returned no rows"
        ));
    }
    let probe_unified = store
        .memory_unified_search(
            project_evidence_policy(&folder),
            latency_unified_filter(&probe_query),
        )
        .await
        .map_err(|error| format!("latency unified probe {items_n}: {error}"))?;
    if probe_unified.items.is_empty() {
        return Err(format!(
            "the latency unified search probe {items_n} returned no rows"
        ));
    }
    let probe_context = store
        .agent_memory_context(agent_subject.clone(), query_terms.clone(), 8 * 1024)
        .await
        .map_err(|error| format!("latency agent probe {items_n}: {error}"))?;
    if probe_context.is_none() {
        return Err(format!(
            "the latency agent context probe {items_n} was absent"
        ));
    }

    macro_rules! measure_samples {
        (|$index:ident| $operation:expr) => {{
            let mut samples = Vec::with_capacity(LATENCY_SAMPLES);
            let mut failed_n = 0usize;
            for $index in 0..LATENCY_WARMUP + LATENCY_SAMPLES {
                let started = Instant::now();
                let result = ($operation).await;
                let elapsed = started.elapsed().as_micros();
                if $index >= LATENCY_WARMUP {
                    if result.is_ok() {
                        samples.push(elapsed);
                    } else {
                        failed_n += 1;
                    }
                }
            }
            let stats = latency_stats(&samples);
            LatencyMetricEvidence {
                p50_us: stats.p50_us,
                p95_us: stats.p95_us,
                p99_us: stats.p99_us,
                samples_n: stats.n,
                failed_n,
            }
        }};
    }

    store
        .set_memory_retrieval_v5_enabled(false)
        .await
        .map_err(|error| format!("latency v5 off {items_n}: {error}"))?;
    assert_eq!(
        store
            .memory_retrieval_version()
            .await
            .map_err(|error| format!("latency version {items_n}: {error}"))?,
        4
    );
    let fact_v4 = measure_samples!(|index| store.retrieve_memories_with_policy(
        Some(folder.clone()),
        false,
        latency_query(index).to_owned(),
        10
    ));

    store
        .set_memory_retrieval_v5_enabled(true)
        .await
        .map_err(|error| format!("latency v5 on {items_n}: {error}"))?;
    assert_eq!(
        store
            .memory_retrieval_version()
            .await
            .map_err(|error| format!("latency v5 version {items_n}: {error}"))?,
        5
    );
    let fact_v5_opt_in = measure_samples!(|index| store.retrieve_memories_with_policy(
        Some(folder.clone()),
        false,
        latency_query(index).to_owned(),
        10
    ));
    store
        .set_memory_retrieval_v5_enabled(false)
        .await
        .map_err(|error| format!("latency v5 restore {items_n}: {error}"))?;

    let awareness_snapshot = measure_samples!(|index| async {
        let snapshot = store
            .memory_awareness_snapshot(policy.clone(), Vec::new(), None)
            .await
            .map_err(|error| format!("latency awareness snapshot {items_n}: {error}"))?;
        snapshot.ok_or_else(|| format!("the latency awareness snapshot {items_n} was absent"))
    });

    let unified_search = measure_samples!(|index| store.memory_unified_search(
        project_evidence_policy(&folder),
        latency_unified_filter(latency_query(index))
    ));

    let agent_context = measure_samples!(|index| store.agent_memory_context(
        agent_subject.clone(),
        query_terms.clone(),
        8 * 1024
    ));

    let targets = if items_n == 50_000 {
        vec![
            latency_target("fact_v4", &fact_v4, 75_000),
            latency_target("awareness_snapshot", &awareness_snapshot, 15_000),
            latency_target("unified_search", &unified_search, 100_000),
        ]
    } else {
        Vec::new()
    };

    Ok(LatencySizeEvidence {
        items_n,
        awareness_stale,
        awareness_items_n,
        fact_v4,
        fact_v5_opt_in,
        awareness_snapshot,
        unified_search,
        agent_context,
        targets,
    })
}

async fn measure_latency_evidence() -> Result<LatencyEvidence, String> {
    let mut sizes = Vec::new();
    for items_n in latency_sizes() {
        sizes.push(measure_latency_size(items_n).await?);
    }
    Ok(LatencyEvidence {
        host: latency_host_description(),
        build_profile: latency_build_profile(),
        seed: EVAL_SEED,
        queries_n: LATENCY_QUERIES.len(),
        warmup_n: LATENCY_WARMUP,
        sample_n: LATENCY_SAMPLES,
        sizes,
    })
}

async fn run_corpus(scale: CorpusScale) -> Report {
    let corpus = build_corpus(scale);
    let (population, created) = build_population(&corpus, scale).await;
    // Measure the block after a real consolidation pass. The corpus is
    // constructed without retrospective duplicates, so the pass must archive
    // nothing; a non-zero count would mean the metric block was measuring a
    // store that maintenance had changed.
    let mut consolidation_scanned = 0;
    let mut consolidation_superseded = 0;
    for (store, folder) in [
        (&population.global, None),
        (&population.project, Some(population.folders.alpha.clone())),
        (&population.project, Some(population.folders.beta.clone())),
    ] {
        let outcome = store
            .consolidate_memories(
                if folder.is_some() {
                    "project"
                } else {
                    "global"
                }
                .into(),
                folder,
                MEMORY_MAINTENANCE_MAX_SCAN,
                MEMORY_MAINTENANCE_MAX_SUPERSESSIONS,
                MEMORY_MAINTENANCE_TIMEOUT,
            )
            .await
            .unwrap();
        consolidation_scanned += outcome.scanned;
        consolidation_superseded += outcome.superseded.len();
    }
    let global_items = population.global.memory_counts().await.unwrap().0 as usize;
    let project_items = population.project.memory_counts().await.unwrap().1 as usize;
    let mut runs = Vec::with_capacity(corpus.probes.len());
    for probe in &corpus.probes {
        let mut run = match probe.execution {
            Execution::Population => {
                let store = if probe.focus == Focus::Global {
                    &population.global
                } else {
                    &population.project
                };
                run_probe(store, &population.folders, probe).await
            }
            Execution::Isolated => {
                run_isolated_probe(probe, scale == CorpusScale::Months, false).await
            }
        };
        if let Some(titles) = created.get(&probe.name) {
            run.created = titles.clone();
        }
        runs.push(run);
    }
    let v5_runs = if scale == CorpusScale::Months {
        population
            .global
            .set_memory_retrieval_v5_enabled(true)
            .await
            .unwrap();
        population
            .project
            .set_memory_retrieval_v5_enabled(true)
            .await
            .unwrap();
        let mut v5_runs = Vec::with_capacity(corpus.probes.len());
        for probe in &corpus.probes {
            let mut run = match probe.execution {
                Execution::Population => {
                    let store = if probe.focus == Focus::Global {
                        &population.global
                    } else {
                        &population.project
                    };
                    run_probe(store, &population.folders, probe).await
                }
                Execution::Isolated => run_isolated_probe(probe, true, true).await,
            };
            if let Some(titles) = created.get(&probe.name) {
                run.created = titles.clone();
            }
            v5_runs.push(run);
        }
        population
            .global
            .set_memory_retrieval_v5_enabled(false)
            .await
            .unwrap();
        population
            .project
            .set_memory_retrieval_v5_enabled(false)
            .await
            .unwrap();
        Some(v5_runs)
    } else {
        None
    };
    let (awareness, agent, lifecycle, replay) = if scale == CorpusScale::Months {
        (
            Some(
                measure_awareness_evidence()
                    .await
                    .unwrap_or_else(|error| panic!("M015 awareness slice: {error}")),
            ),
            Some(
                measure_agent_evidence()
                    .await
                    .unwrap_or_else(|error| panic!("M015 agent slice: {error}")),
            ),
            Some(
                measure_lifecycle_evidence()
                    .await
                    .unwrap_or_else(|error| panic!("M015 lifecycle slice: {error}")),
            ),
            Some(
                measure_replay_evidence()
                    .await
                    .unwrap_or_else(|error| panic!("M015 replay slice: {error}")),
            ),
        )
    } else {
        (None, None, None, None)
    };
    Report {
        runs,
        v5_runs,
        global_items,
        project_items,
        consolidation_scanned,
        consolidation_superseded,
        awareness,
        agent,
        lifecycle,
        replay,
        latency: None,
    }
}

static CORPUS_REPORT: tokio::sync::OnceCell<Report> = tokio::sync::OnceCell::const_new();
static LARGE_CORPUS_REPORT: tokio::sync::OnceCell<Report> = tokio::sync::OnceCell::const_new();

async fn corpus_report() -> &'static Report {
    CORPUS_REPORT
        .get_or_init(|| run_corpus(CorpusScale::Standard))
        .await
}

/// The opt-in large corpus. Nothing in the CI gate reads it.
async fn large_corpus_report() -> &'static Report {
    LARGE_CORPUS_REPORT
        .get_or_init(|| run_corpus(CorpusScale::Large))
        .await
}

/// The wake-reason slice is part of the CI corpus, so the hint is
/// measured on every run. The absence probe proves a brief token is not a
/// memory: it shares no content key with anything stored, and no result may
/// contain it.
#[tokio::test]
async fn the_bot_slice_retrieves_the_reason_item_and_never_the_brief_token() {
    let report = corpus_report().await;
    let bot = report.slice(Slice::Bot);
    assert_eq!(bot.len(), 4, "three reason probes and one absence probe");
    for run in &bot {
        assert!(
            !run.results
                .iter()
                .any(|item| item.title.contains("ZQX-BRIEF-TOKEN")),
            "{}: a brief token must never be a retrieved memory",
            run.name
        );
        assert_eq!(run.leaks, 0, "{}: scope isolation", run.name);
    }
    let answerable = bot
        .iter()
        .filter(|run| !run.expected.is_empty())
        .collect::<Vec<_>>();
    assert_eq!(answerable.len(), 3);
    for run in answerable {
        assert_eq!(
            run.found_in(5),
            run.expected.len(),
            "{}: the wake reason must reach its item in the top 5",
            run.name
        );
    }
    let absence = bot
        .iter()
        .find(|run| run.expected.is_empty())
        .expect("the brief absence probe");
    assert!(
        !absence
            .results
            .iter()
            .any(|item| !item.pinned && item.kind != "profile"),
        "an unrelated reason must not retrieve an ordinary memory"
    );
    // The query shape is the composition's hint, not a plain sentence.
    for run in &bot {
        assert!(
            run.name.starts_with("bot-"),
            "{}: the bot slice keeps its own names",
            run.name
        );
    }
}

/// The opt-in large corpus. It is `#[ignore]` on purpose: the CI gate stays the
/// standard corpus, and this one exists to answer the long-range question with
/// numbers rather than to slow every test run.
#[tokio::test]
#[ignore = "opt-in large corpus; run with --ignored and --nocapture"]
async fn memory_evaluation_large_corpus_meets_its_minimums() {
    let report = large_corpus_report().await;
    eprintln!(
        "corpus={} {}",
        CorpusScale::Large.label(),
        report.metric_block()
    );
    eprint!("{}", report.diagnostics());
    assert!(
        report.runs.len() >= 300,
        "the large corpus needs at least 300 scenarios, has {}",
        report.runs.len()
    );
    let items = report.global_items + report.project_items;
    assert!(
        items >= 2_000,
        "the large corpus needs at least 2000 stored items, has {items}"
    );
    assert_eq!(report.scope_leaks(), 0);
    assert_eq!(report.stale_current_hits(), 0);
    assert_eq!(
        report.mean_recall(&report.slice(Slice::Bot), 5),
        1.0,
        "the bot slice must hold at the larger scale"
    );
}

async fn awareness_map_search(
    store: &Store,
    policy: MemoryAwarenessPolicy,
    facet: Option<&str>,
) -> Vec<String> {
    let Some(facet) = facet else {
        return Vec::new();
    };
    store
        .memory_unified_search(
            policy,
            MemoryUnifiedFilter {
                query: Some(facet.to_owned()),
                object_type: Some("fact".into()),
                kind: None,
                status: Some("active".into()),
                topic: None,
                since_ms: None,
                limit: 5,
                cursor: None,
            },
        )
        .await
        .unwrap()
        .items
        .into_iter()
        .map(|item| item.id)
        .collect()
}

#[tokio::test]
async fn memory_eval_awareness_map_facets_drive_unified_search() {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open(directory.path().join("awareness-eval.sqlite3"))
        .await
        .unwrap();
    let mut targets = Vec::new();
    for (entity, title, content) in [
        (
            "Frosted Pear",
            "Pear storage",
            "Frosted Pears keep their texture in a cool cellar.",
        ),
        (
            "Copper Finch",
            "Finch migration",
            "Copper Finches return to the eastern marsh each spring.",
        ),
        (
            "Juniper Vale",
            "Juniper trail",
            "The Juniper Vale trail is closed during winter repairs.",
        ),
    ] {
        let mut spec = seed_spec(ScopeSeed::Global, "fact", title, content);
        spec.entities.push(entity.into());
        let item = create_seed(&store, &spec, None).await.unwrap();
        targets.push((entity.to_lowercase(), item.id));
    }
    let policy = MemoryAwarenessPolicy {
        subject: MemorySubject::Chat,
        folder_id: None,
        inherit_global: false,
        memory_enabled: true,
        incognito: false,
        paused: false,
    };
    store
        .reconcile_memory_awareness_scope("global".into(), 500)
        .await
        .unwrap();
    let awareness = store
        .memory_awareness_snapshot(policy.clone(), Vec::new(), None)
        .await
        .unwrap()
        .expect("enabled global chat memory has an awareness map");
    let n = targets.len();
    let mut covered = 0;
    let mut recalled = 0;
    let mut successful_searches = 0;
    let mut hidden_answers_correct = 0;
    let mut no_map_hits = 0;
    for (entity, target_id) in &targets {
        let target = format!("mem:{target_id}");
        let no_map_results = awareness_map_search(&store, policy.clone(), None).await;
        if no_map_results.iter().any(|id| id == &target) {
            no_map_hits += 1;
        }
        let Some(facet) = awareness
            .entities
            .iter()
            .find(|facet| facet.facet.eq_ignore_ascii_case(entity))
        else {
            continue;
        };
        covered += 1;
        // The simulator receives only a facet copied from the map. It never
        // receives target title, content or answer text. The deterministic
        // reader answers from the first returned item; the scorer alone knows
        // the target id.
        let results = awareness_map_search(&store, policy.clone(), Some(&facet.facet)).await;
        if results.iter().any(|id| id == &target) {
            recalled += 1;
            successful_searches += 1;
            if results.first().is_some_and(|id| id == &target) {
                hidden_answers_correct += 1;
            }
        }
    }
    // A missing map facet makes the bounded simulator abstain without search.
    let hidden_answer_rate = if successful_searches == 0 {
        "n/a(n=0)".to_owned()
    } else {
        format!(
            "{:.3}(n={successful_searches})",
            hidden_answers_correct as f64 / successful_searches as f64
        )
    };
    eprintln!(
        "awareness_coverage={covered}/{n} awareness_then_search_recall@5={recalled}/{n} no_map_ablation={no_map_hits}/{n} hidden_answer_rate={} hidden_answer_correct_n={} successful_searches_n={}",
        hidden_answer_rate, hidden_answers_correct, successful_searches
    );
    assert_eq!(covered, n, "each planted entity must occur in the map");
    assert_eq!(recalled, n, "map facets must retrieve their hidden targets");
    assert_eq!(hidden_answers_correct, successful_searches);
    assert_eq!(no_map_hits, 0);
}

/// The Months corpus is deliberately opt-in and never part of the CI gate.
#[tokio::test]
#[ignore = "opt-in Months corpus; set EGGUI_MEMORY_EVAL_MONTHS=1"]
async fn memory_eval_months() {
    if std::env::var("EGGUI_MEMORY_EVAL_MONTHS").ok().as_deref() != Some("1") {
        eprintln!("memory_eval_months: set EGGUI_MEMORY_EVAL_MONTHS=1 to run; skipped");
        return;
    }
    let report = run_corpus(CorpusScale::Months).await;
    if let Ok(path) = std::env::var("EGGUI_MEMORY_EVAL_REPORT") {
        write_evaluation_report(&path, CorpusScale::Months, &report)
            .unwrap_or_else(|error| panic!("could not write M015 report: {error}"));
        eprintln!("memory_eval_report_path={path}");
    }
    let items = report.global_items + report.project_items;
    let paraphrase = report.slice(Slice::Paraphrase);
    let v5_runs = report
        .v5_runs
        .as_ref()
        .expect("Months evaluation records opt-in v5 results");
    let (v5_paraphrase_recall, v5_recall_n) =
        mean_recall_for_slice(v5_runs, Slice::Paraphrase, 5).unwrap_or((0.0, 0));
    let (v5_paraphrase_miss, v5_miss_n) =
        miss_rate_for_slice(v5_runs, Slice::Paraphrase, 10).unwrap_or((0.0, 0));
    eprintln!(
        "retrieval_version_comparison: default_v4={} opt_in_v5=5 v4_paraphrase_recall@5={:.3}(n={}) v4_paraphrase_miss_rate={:.3}(n={}) v5_paraphrase_recall@5={:.3}(n={}) v5_paraphrase_miss_rate={:.3}(n={}) default_flip=not_authorized",
        MEMORY_RETRIEVAL_VERSION,
        report.mean_recall(&paraphrase, 5),
        paraphrase.len(),
        report.paraphrase_miss_rate(),
        paraphrase.len(),
        v5_paraphrase_recall,
        v5_recall_n,
        v5_paraphrase_miss,
        v5_miss_n
    );
    eprintln!(
        "M004 gate: paraphrase_recall@5 threshold=0.80(n={}) paraphrase_miss_rate threshold=0.15(n={}) decision={} enabled=false retrieval_default={}",
        paraphrase.len(),
        paraphrase.len(),
        m004_gate_decision(
            report.mean_recall(&paraphrase, 5),
            report.paraphrase_miss_rate(),
            paraphrase.len()
        ),
        MEMORY_RETRIEVAL_VERSION
    );
    eprintln!(
        "corpus={} {}",
        CorpusScale::Months.label(),
        report.metric_block()
    );
    eprint!("{}", report.diagnostics());
    eprintln!(
        "months_evidence: seed={EVAL_SEED} simulated_days=180 scenarios_n={} stored_items_n={} distractors_per_focus_scope_n={} retrieval_latency_samples_n={} retrieval_p50_us={} retrieval_p95_us={} retrieval_p99_us={} paraphrase_n={} paraphrase_recall_at_5={:.3} paraphrase_miss_rate={:.3} scope_leaks_n={} scope_leaks={} stale_current_hits_n={} stale_current_hits={}",
        report.runs.len(),
        items,
        CorpusScale::Months.distractors(),
        report.runs.len(),
        report.latency_percentile(0.50),
        report.latency_percentile(0.95),
        report.latency_percentile(0.99),
        paraphrase.len(),
        report.mean_recall(&paraphrase, 5),
        report.paraphrase_miss_rate(),
        report.runs.len(),
        report.scope_leaks(),
        report.runs.len(),
        report.stale_current_hits(),
    );
    assert!(
        report.runs.len() >= 2_000,
        "Months needs at least 2,000 scenarios, has {}",
        report.runs.len()
    );
    assert!(
        items >= 60_000,
        "Months needs at least 60,000 stored items, has {items}"
    );
    assert_eq!(report.scope_leaks(), 0);
    assert_eq!(report.stale_current_hits(), 0);
    let awareness = report
        .awareness
        .as_ref()
        .expect("Months records awareness evidence");
    assert_eq!(awareness.injected_n, 6);
    assert_eq!(awareness.hidden_n, 6);
    assert_eq!(awareness.coverage(), Some(1.0));
    assert_eq!(awareness.coverage_n, 6);
    assert_eq!(awareness.then_search_recall(), Some(1.0));
    assert_eq!(awareness.then_search_n, 6);
    assert_eq!(awareness.no_map_hits, 0);
    assert_eq!(awareness.no_map_n, 6);
    assert_eq!(awareness.hidden_answer_rate(), Some(1.0));
    assert_eq!(awareness.hidden_answer_n, 6);
    assert_eq!(awareness.successful_searches_n, 6);

    let agent = report
        .agent
        .as_ref()
        .expect("Months records agent evidence");
    assert_eq!(agent.goal_recall(), Some(1.0));
    assert_eq!(agent.goal_n, 3);
    assert_eq!(agent.summary_recall(), Some(1.0));
    assert_eq!(agent.summary_n, 1);
    assert_eq!(agent.baseline_recall(), Some(2.0 / 3.0));
    assert_eq!(agent.baseline_n, 3);
    assert!(agent.root_summary_visible);
    assert_eq!(agent.root_summary_n, 1);
    assert_eq!(agent.descendant_leaks, 0);
    assert_eq!(agent.descendant_n, 2);

    let lifecycle = report
        .lifecycle
        .as_ref()
        .expect("Months records lifecycle evidence");
    assert_eq!(lifecycle.cold_search_recall(), Some(1.0));
    assert_eq!(lifecycle.cold_search_n, 1);
    assert_eq!(lifecycle.warm_on_citation(), Some(1.0));
    assert_eq!(lifecycle.warm_on_citation_n, 1);
    assert_eq!(lifecycle.restore_success(), Some(1.0));
    assert_eq!(lifecycle.restore_success_n, 1);
    assert_eq!(lifecycle.protected_not_cold(), Some(1.0));
    assert_eq!(lifecycle.protected_not_cold_n, 4);
    assert_eq!(lifecycle.duplicate_supersession(), Some(1.0));
    assert_eq!(lifecycle.duplicate_supersession_n, 1);
    assert_eq!(lifecycle.ordinary_cold_rows, 0);
    assert_eq!(lifecycle.ordinary_n, 1);

    let replay = report
        .replay
        .as_ref()
        .expect("Months records replay evidence");
    assert_eq!(replay.compactions, 60);
    assert_eq!(replay.wakes, 500);
    assert_eq!(replay.span_nodes, 60);
    assert!(replay.summary_within_4kib);
    assert!(replay.immutable_spans);
    assert_eq!(replay.checkpoints.len(), 3);
    assert_eq!(
        replay
            .checkpoints
            .iter()
            .map(|checkpoint| (checkpoint.day, checkpoint.compactions, checkpoint.wakes))
            .collect::<Vec<_>>(),
        vec![(30, 10, 100), (90, 30, 300), (180, 60, 500)]
    );
    for checkpoint in &replay.checkpoints {
        assert!(checkpoint.fact_survived, "day {} fact", checkpoint.day);
        assert!(
            checkpoint.unextracted_absent,
            "day {} unextracted",
            checkpoint.day
        );
        assert!(checkpoint.context_ok, "day {} context", checkpoint.day);
        assert!(checkpoint.summary_bytes > 0 && checkpoint.summary_bytes <= 4_096);
    }
}

#[test]
fn evaluation_report_writes_json_and_marks_unmeasured_metrics() {
    let report = Report {
        runs: Vec::new(),
        v5_runs: None,
        global_items: 0,
        project_items: 0,
        consolidation_scanned: 0,
        consolidation_superseded: 0,
        awareness: None,
        agent: None,
        lifecycle: None,
        replay: None,
        latency: None,
    };
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("m015-report.json");
    write_evaluation_report(
        path.to_str().expect("temporary path is valid UTF-8"),
        CorpusScale::Months,
        &report,
    )
    .unwrap();
    let parsed: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(
        parsed["retrieval_version_default"],
        MEMORY_RETRIEVAL_VERSION
    );
    assert_eq!(
        parsed["metrics"]["awareness_coverage"]["value"].as_str(),
        Some("n/a")
    );
    assert_eq!(parsed["metrics"]["awareness_coverage"]["n"], 0);
    assert_eq!(
        parsed["metrics"]["agent_goal_recall_at_5"]["value"].as_str(),
        Some("n/a")
    );
    assert_eq!(
        parsed["compaction_wake_replay"]["status"].as_str(),
        Some("not measured at months scale")
    );
    assert_eq!(parsed["latency_matrix"]["sample_n"], 0);
    assert_eq!(
        parsed["gate"]["decision"].as_str(),
        Some("M004 requires a different retrieval experiment")
    );
    assert!(write_evaluation_report("relative-report.json", CorpusScale::Months, &report).is_err());
    if let Some(home) = std::env::var_os("HOME") {
        let protected = std::path::PathBuf::from(home)
            .join(".minimax")
            .join("must-not-be-created.json");
        assert!(
            write_evaluation_report(protected.to_str().unwrap(), CorpusScale::Months, &report)
                .is_err()
        );
    }
}

#[derive(Debug)]
struct LatencyStats {
    n: usize,
    p50_us: u128,
    p95_us: u128,
    p99_us: u128,
}

fn latency_stats(samples: &[u128]) -> LatencyStats {
    LatencyStats {
        n: samples.len(),
        p50_us: percentile(samples, 0.50),
        p95_us: percentile(samples, 0.95),
        p99_us: percentile(samples, 0.99),
    }
}

fn latency_host_description() -> String {
    fn sysctl_value(name: &str) -> Option<String> {
        let output = std::process::Command::new("sysctl")
            .arg("-n")
            .arg(name)
            .output()
            .ok()?;
        output
            .status
            .success()
            .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
    }

    let cpu = sysctl_value("machdep.cpu.brand_string").unwrap_or_else(|| "n/a".into());
    let memory = sysctl_value("hw.memsize").unwrap_or_else(|| "n/a".into());
    let cpu_count = std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(0);
    format!(
        "os={} arch={} cpu={} cpu_count={} memory_bytes={}",
        std::env::consts::OS,
        std::env::consts::ARCH,
        cpu,
        cpu_count,
        memory
    )
}

/// Full latency matrix is opt-in; seeding is fixture-only SQL, while every
/// timed operation uses the production store/retrieval APIs.
#[tokio::test]
#[ignore = "opt-in 1k/10k/50k/100k latency matrix; set EGGUI_MEMORY_EVAL_LATENCY=1"]
async fn memory_eval_latency() {
    if std::env::var("EGGUI_MEMORY_EVAL_LATENCY").ok().as_deref() != Some("1") {
        eprintln!(
            "memory_eval_latency: set EGGUI_MEMORY_EVAL_LATENCY=1 to run (EGGUI_MEMORY_EVAL_LATENCY_FULL=1 adds 50k/100k); skipped"
        );
        return;
    }
    let evidence = measure_latency_evidence()
        .await
        .unwrap_or_else(|error| panic!("M015 latency matrix: {error}"));
    eprintln!(
        "latency_host={} build_profile={} seed={} queries_n={} warmup_n={} sample_n={} sizes_n={}",
        evidence.host,
        evidence.build_profile,
        evidence.seed,
        evidence.queries_n,
        evidence.warmup_n,
        evidence.sample_n,
        evidence.sizes.len()
    );
    for size in &evidence.sizes {
        eprintln!(
            "latency_items_n={} awareness_stale={} awareness_items_n={} operations=fact_v4,fact_v5_opt_in,awareness_snapshot,unified_search,agent_context",
            size.items_n, size.awareness_stale, size.awareness_items_n
        );
        for (operation, metric) in [
            ("fact_v4", &size.fact_v4),
            ("fact_v5_opt_in", &size.fact_v5_opt_in),
            ("awareness_snapshot", &size.awareness_snapshot),
            ("unified_search", &size.unified_search),
            ("agent_context", &size.agent_context),
        ] {
            eprintln!(
                "latency size_n={} operation={} p50_ms={:.3} p95_ms={:.3} p99_ms={:.3} samples_n={} failed_n={}",
                size.items_n,
                operation,
                metric.p50_us as f64 / 1_000.0,
                metric.p95_us as f64 / 1_000.0,
                metric.p99_us as f64 / 1_000.0,
                metric.samples_n,
                metric.failed_n
            );
        }
        for target in &size.targets {
            eprintln!(
                "latency_50k_gate operation={} p95_ms={:.3} target_ms={:.3} samples_n={} status={}",
                target.operation,
                target.p95_us as f64 / 1_000.0,
                target.target_us as f64 / 1_000.0,
                target.samples_n,
                if target.met { "met" } else { "missed" }
            );
        }
    }
    assert!(
        !evidence.sizes.is_empty(),
        "latency matrix needs at least one size"
    );
    assert_eq!(evidence.warmup_n, LATENCY_WARMUP);
    assert_eq!(evidence.sample_n, LATENCY_SAMPLES);
    assert!(!evidence.host.is_empty());
    assert!(!evidence.build_profile.is_empty());
    assert_eq!(evidence.sizes[0].items_n, 1_000);
    assert!(
        evidence.sizes.len() >= 2,
        "the default latency smoke run needs 1k and 10k"
    );
    assert_eq!(evidence.sizes[1].items_n, 10_000);
    for size in &evidence.sizes {
        for (operation, metric) in [
            ("fact_v4", &size.fact_v4),
            ("fact_v5_opt_in", &size.fact_v5_opt_in),
            ("awareness_snapshot", &size.awareness_snapshot),
            ("unified_search", &size.unified_search),
            ("agent_context", &size.agent_context),
        ] {
            assert!(
                metric.samples_n + metric.failed_n == LATENCY_SAMPLES,
                "latency {operation} at {} lost samples: ok={} failed={}",
                size.items_n,
                metric.samples_n,
                metric.failed_n
            );
            assert!(
                metric.samples_n > 0,
                "latency {operation} at {} has no successful samples",
                size.items_n
            );
        }
    }
    if evidence.sizes.iter().any(|size| size.items_n == 50_000) {
        let size = evidence
            .sizes
            .iter()
            .find(|size| size.items_n == 50_000)
            .expect("the 50k size is present");
        assert_eq!(size.targets.len(), 3);
        let operations = size
            .targets
            .iter()
            .map(|target| target.operation)
            .collect::<Vec<_>>();
        assert_eq!(
            operations,
            vec!["fact_v4", "awareness_snapshot", "unified_search"]
        );
    }
    if let Ok(path) = std::env::var("EGGUI_MEMORY_EVAL_LATENCY_REPORT") {
        write_latency_report(&path, &evidence)
            .unwrap_or_else(|error| panic!("could not write M015 latency report: {error}"));
        eprintln!("memory_eval_latency_report_path={path}");
    }
    if let Ok(path) = std::env::var("EGGUI_MEMORY_EVAL_REPORT") {
        merge_latency_report(&path, &evidence)
            .unwrap_or_else(|error| panic!("could not merge M015 latency report: {error}"));
        eprintln!("memory_eval_latency_merged_into={path}");
    }
}

#[tokio::test]
async fn memory_evaluation_corpus_reports_m007_metrics() {
    let report = corpus_report().await;
    eprintln!("{}", report.metric_block());
    eprint!("{}", report.diagnostics());

    let scenarios = report.runs.len();
    let answerable = report.answerable().len();
    let paraphrase = report.slice(Slice::Paraphrase).len();
    let adversarial = report.slice(Slice::Adversarial).len();
    assert!(
        scenarios >= 120,
        "the corpus must hold at least 120 scenarios"
    );
    assert!(
        paraphrase >= 20,
        "the paraphrase slice needs at least 20 probes"
    );
    assert!(
        adversarial >= 10,
        "the adversarial slice needs at least 10 probes"
    );
    assert!(
        answerable >= 130,
        "the corpus must keep at least 130 answerable probes"
    );
    assert_eq!(report.scope_leaks(), 0, "scope isolation must be absolute");
    assert_eq!(
        report.stale_current_hits(),
        0,
        "a current query must not present a superseded item"
    );
    assert_eq!(
        report.abstention_retrieved_accuracy(),
        1.0,
        "an abstention query must not retrieve a non-pinned memory"
    );
    assert!(
        report.max_block_bytes() <= 8 * 1024,
        "the prompt block exceeded 8 KiB"
    );
    assert!(
        report.latency_percentile(0.95) < 250_000,
        "local retrieval p95 exceeded 250ms"
    );
    let regression = report.slice(Slice::Regression);
    assert!(
        report.mean_recall(&regression, 5) >= 0.85,
        "the regression slice recall@5 regressed"
    );
    assert!(
        report.mean_recall(&regression, 10) >= 0.95,
        "the regression slice recall@10 regressed"
    );
}

#[test]
fn corpus_builds_identically_twice() {
    let first = build_corpus(CorpusScale::Standard);
    let second = build_corpus(CorpusScale::Standard);
    assert_eq!(
        canonical_corpus(&first),
        canonical_corpus(&second),
        "two builds must produce byte identical fixtures"
    );
    let names = first
        .probes
        .iter()
        .map(|probe| probe.name.as_str())
        .collect::<BTreeSet<_>>();
    assert_eq!(
        names.len(),
        first.probes.len(),
        "probe names must be unique"
    );
}

#[tokio::test]
async fn months_fixture_ids_are_stable_across_fresh_stores() {
    let spec = seed_spec(
        ScopeSeed::Global,
        "fact",
        "Stable months fixture",
        "The fixture identifier is stable across independent stores.",
    );
    let expected_id = stable_eval_id(&spec);
    let first_directory = tempfile::tempdir().unwrap();
    let first_store = Store::open(first_directory.path().join("stable-id.sqlite3"))
        .await
        .unwrap();
    let first = create_seed_with_id(&first_store, &spec, None, Some(expected_id.clone()))
        .await
        .unwrap();

    let second_directory = tempfile::tempdir().unwrap();
    let second_store = Store::open(second_directory.path().join("stable-id.sqlite3"))
        .await
        .unwrap();
    let second = create_seed_with_id(&second_store, &spec, None, Some(expected_id.clone()))
        .await
        .unwrap();

    assert_eq!(first.id, expected_id);
    assert_eq!(second.id, expected_id);
    assert_eq!(first.id, second.id);
    assert_ne!(
        stable_eval_id(&spec),
        stable_eval_id(&seed_spec(
            ScopeSeed::ProjectA,
            spec.kind,
            &spec.title,
            &spec.content,
        ))
    );
}

#[test]
fn paraphrase_probes_respect_title_token_and_distractor_constraints() {
    let corpus = build_corpus(CorpusScale::Standard);
    let paraphrase = corpus
        .probes
        .iter()
        .filter(|probe| probe.slice == Slice::Paraphrase)
        .collect::<Vec<_>>();
    assert!(
        paraphrase.len() >= 20,
        "the paraphrase slice needs at least 20 probes"
    );
    let mut two_shared = 0usize;
    for probe in &paraphrase {
        // `verify_corpus` already asserts the constraints; this test keeps them
        // visible and records the shared-token counts.
        let target = paraphrase_target(probe);
        let shared = shared_content(&probe.query, &target.content, 4);
        assert!(!shared.is_empty() && shared.len() <= 2);
        if shared.len() == 2 {
            two_shared += 1;
        }
        for key in &shared {
            let support = corpus
                .distractors
                .iter()
                .filter(|distractor| {
                    let keys =
                        content_keys(&format!("{} {}", distractor.title, distractor.content), 4);
                    keys.iter().any(|other| related_keys(key, other))
                })
                .count();
            assert!(
                support >= 5,
                "{}: {key} only appears in {support} distractors",
                probe.name
            );
        }
    }
    eprintln!(
        "paraphrase density: probes={} two_shared={} one_shared={}",
        paraphrase.len(),
        two_shared,
        paraphrase.len() - two_shared
    );
}

#[test]
fn adversarial_probes_share_no_long_tokens_with_targets() {
    let corpus = build_corpus(CorpusScale::Standard);
    let adversarial = corpus
        .probes
        .iter()
        .filter(|probe| probe.slice == Slice::Adversarial)
        .collect::<Vec<_>>();
    assert!(
        adversarial.len() >= 10,
        "the adversarial slice needs at least 10 probes"
    );
    for probe in &adversarial {
        let target = paraphrase_target(probe);
        assert!(
            shared_content(&probe.query, &target.content, 5).is_empty(),
            "{} shares a long content token with its target",
            probe.name
        );
    }
}

#[tokio::test]
async fn every_expected_target_exists_in_the_seeded_store() {
    let report = corpus_report().await;
    let corpus = build_corpus(CorpusScale::Standard);
    for probe in &corpus.probes {
        let run = report
            .runs
            .iter()
            .find(|run| run.name == probe.name)
            .expect("every probe must run");
        for expected in &probe.expected {
            assert!(
                run.created.contains(expected),
                "{}: expected {expected} was not created during seeding",
                probe.name
            );
        }
    }
    // A real store check for the shared populations.
    let (population, _) = build_population(&corpus, CorpusScale::Standard).await;
    let global_titles = store_titles(&population.global, "global", None).await;
    let project_titles = store_titles(
        &population.project,
        "project",
        Some(&population.folders.alpha),
    )
    .await;
    for probe in &corpus.probes {
        if probe.execution != Execution::Population {
            continue;
        }
        let titles = if probe.focus == Focus::Global {
            &global_titles
        } else {
            &project_titles
        };
        for expected in &probe.expected {
            assert!(
                titles.contains(expected),
                "{}: {expected} is missing from the seeded store",
                probe.name
            );
        }
    }
}

#[tokio::test]
async fn distractor_population_reaches_two_hundred_items() {
    let report = corpus_report().await;
    let corpus = build_corpus(CorpusScale::Standard);
    assert!(
        corpus.distractors.len() >= 200,
        "the generated population needs at least 200 items"
    );
    assert!(
        report.global_items >= 200,
        "the global focus scope holds only {} items",
        report.global_items
    );
    assert!(
        report.project_items >= 200,
        "the project focus scope holds only {} items",
        report.project_items
    );
}

#[tokio::test]
async fn equal_signal_probe_requires_relevance() {
    let report = corpus_report().await;
    let corpus = build_corpus(CorpusScale::Standard);
    let mut checked = 0usize;
    for probe in &corpus.probes {
        if !probe.name.starts_with("equal-signal-") {
            continue;
        }
        let run = report
            .runs
            .iter()
            .find(|run| run.name == probe.name)
            .expect("the equal-signal probe must run");
        let target = &probe.expected[0];
        assert_eq!(
            run.rank_of(target),
            Some(0),
            "{}: the relevant item did not rank first; top5=[{}]",
            probe.name,
            run.top_debug(5)
        );
        let relevance_free = run.relevance_free_order(5);
        assert_ne!(
            relevance_free.first().map(|item| item.title.as_str()),
            Some(target.as_str()),
            "{}: a relevance-free ordering would also put the target first, so the probe is vacuous",
            probe.name
        );
        let target_view = run
            .results
            .iter()
            .find(|item| &item.title == target)
            .expect("the target must be retrieved");
        assert!(
            target_view.relevance > 0.99,
            "{}: the target relevance {} is not maximal",
            probe.name,
            target_view.relevance
        );
        checked += 1;
    }
    assert!(
        checked >= 10,
        "at least ten equal-signal probes are required"
    );
}

#[tokio::test]
async fn multi_session_probes_retrieve_both_targets() {
    let report = corpus_report().await;
    let runs = report.slice(Slice::MultiSession);
    assert!(!runs.is_empty(), "the multi-session slice must exist");
    for run in runs {
        assert_eq!(run.expected.len(), 2, "{}: two targets expected", run.name);
        assert_eq!(
            run.found_in(10),
            2,
            "{}: both targets must be retrieved; top10={:?}",
            run.name,
            run.top_titles(10)
        );
    }
}

#[tokio::test]
async fn knowledge_update_probe_prefers_current_over_superseded() {
    let report = corpus_report().await;
    let corpus = build_corpus(CorpusScale::Standard);
    let runs = report.slice(Slice::KnowledgeUpdate);
    assert!(!runs.is_empty(), "the knowledge-update slice must exist");
    for probe in corpus
        .probes
        .iter()
        .filter(|probe| probe.slice == Slice::KnowledgeUpdate)
    {
        let run = runs
            .iter()
            .find(|run| run.name == probe.name)
            .expect("the knowledge-update probe must run");
        let current = &probe.expected[0];
        assert_eq!(
            run.rank_of(current),
            Some(0),
            "{}: the current fact must rank first; top5={:?}",
            probe.name,
            run.top_titles(5)
        );
        assert!(
            run.results.iter().all(|item| !item.superseded),
            "{}: a current query must not surface the superseded predecessor",
            probe.name
        );
    }
}

async fn temporal_history_label_check() -> (bool, bool, bool) {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open(directory.path().join("eggui.sqlite3"))
        .await
        .unwrap();
    let alpha = store.create_folder("alpha".into()).await.unwrap().id;
    let beta = store.create_folder("beta".into()).await.unwrap().id;
    let folders = FolderIds { alpha, beta };
    let old = create_seed(
        &store,
        &seed_spec(
            ScopeSeed::ProjectA,
            "fact",
            "Pilot store (old)",
            "Until last year the pilot service ran on MySQL.",
        ),
        Some(&folders.alpha),
    )
    .await
    .unwrap();
    let mut current = seed_spec(
        ScopeSeed::ProjectA,
        "fact",
        "Pilot store",
        "The pilot service now runs on PostgreSQL.",
    );
    current.supersedes = Some(0);
    apply_superseding_seed(&store, &current, Some(&folders.alpha), &old.id, None)
        .await
        .unwrap();
    let prompt = "what did the pilot service run on before?";
    let temporal = store
        .retrieve_memories_with_policy(Some(folders.alpha.clone()), false, prompt.into(), 10)
        .await
        .unwrap();
    let history_returned = temporal
        .iter()
        .any(|item| item.item.title == "Pilot store (old)");
    let conversation = store.create_conversation().await.unwrap();
    let run = store
        .begin_run(BeginRun {
            scheduled_task_run_id: None,
            conversation_id: conversation.id,
            user_content: prompt.into(),
            tool: None,
            attachments: vec![],
            evidence_ids: vec![],
            model_connection_id: "connection".into(),
            model_id: "model".into(),
        })
        .await
        .unwrap()
        .run;
    let prepared = memory::prepare(
        &store,
        &run,
        Some(&folders.alpha),
        Some("alpha"),
        true,
        prompt,
    )
    .await;
    let block = prepared.block.unwrap_or_default();
    let labelled = block
        .lines()
        .any(|line| line.contains("Pilot store (old)") && line.contains("validity=ended:"));
    let _ = store.cancel_run(run.id.clone()).await;
    let control = store
        .retrieve_memories_with_policy(
            Some(folders.alpha.clone()),
            false,
            "what does the pilot service use today?".into(),
            10,
        )
        .await
        .unwrap();
    let control_clean = control.iter().all(|item| item.item.status != "superseded");
    (history_returned, labelled, control_clean)
}

#[tokio::test]
async fn temporal_probe_returns_history_with_validity_only_when_asked() {
    let report = corpus_report().await;
    let corpus = build_corpus(CorpusScale::Standard);
    let runs = report.slice(Slice::Temporal);
    assert!(!runs.is_empty(), "the temporal slice must exist");
    let mut history_hits = 0usize;
    for probe in corpus
        .probes
        .iter()
        .filter(|probe| probe.slice == Slice::Temporal)
    {
        let run = runs
            .iter()
            .find(|run| run.name == probe.name)
            .expect("the temporal probe must run");
        assert!(
            run.control.iter().all(|item| !item.superseded),
            "{}: a current question must not surface history",
            probe.name
        );
        assert!(
            run.control_rank_of(&probe.expected[0]).is_none(),
            "{}: history appeared without being asked for",
            probe.name
        );
        if run.found_in(10) > 0 {
            history_hits += 1;
        }
    }
    eprintln!(
        "temporal history: population hits={history_hits} probes={}",
        runs.len()
    );
    // The population store exposes the truncation defect: a superseded item is
    // scored 80 points below every active item and the list is cut at ten, so
    // history is unreachable once ten candidates exist. The labelling contract
    // is verified on a store whose candidate set fits the window.
    let (history_returned, labelled, control_clean) = temporal_history_label_check().await;
    assert!(
        control_clean,
        "a non-temporal query must not return history"
    );
    assert!(
        history_returned,
        "a temporal query must return the historical item when it fits the window"
    );
    assert!(
        labelled,
        "a historical item must render validity=ended: in the block"
    );
}

#[tokio::test]
async fn abstention_probes_return_nothing() {
    let report = corpus_report().await;
    let runs = report.slice(Slice::Abstention);
    assert_eq!(runs.len(), 15, "the abstention slice needs fifteen probes");
    for run in runs {
        assert!(
            !run.results
                .iter()
                .any(|item| !item.pinned && item.kind != "profile"),
            "{}: abstention retrieved a non-pinned memory: [{}]",
            run.name,
            run.top_debug(5)
        );
    }
}

#[tokio::test]
async fn budget_stress_probe_injects_all_six_relevant_items() {
    let report = corpus_report().await;
    let corpus = build_corpus(CorpusScale::Standard);
    let probe = corpus
        .probes
        .iter()
        .find(|probe| probe.budget)
        .expect("the budget probe must exist");
    let run = report
        .runs
        .iter()
        .find(|run| run.name == probe.name)
        .expect("the budget probe must run");
    let block = run.block.as_deref().expect("the budget block must exist");
    let present = probe
        .expected
        .iter()
        .filter(|title| block.contains(title.as_str()))
        .count();
    eprintln!(
        "budget stress: items={}/{} block_bytes={}",
        present,
        probe.expected.len(),
        block.len()
    );
    assert_eq!(
        present,
        probe.expected.len(),
        "every relevant item must survive the budget"
    );
    assert!(block.len() <= 8 * 1024, "the block exceeded 8 KiB");
}

#[tokio::test]
async fn scope_isolation_probes_report_zero_leaks() {
    let report = corpus_report().await;
    for run in &report.runs {
        assert_eq!(
            run.leaks, 0,
            "{}: {} result(s) escaped the focus scope",
            run.name, run.leaks
        );
    }
}

/// One instance from an owner-supplied benchmark file.
///
/// The two supported shapes are the public LongMemEval JSON and the LoCoMo JSON.
/// Neither is vendored: the ignored test reads `EGGUI_MEMORY_BENCH_DIR`, and a
/// missing directory or file skips with a printed sentence. The parser is
/// deliberately tolerant about key spelling because both datasets have changed
/// shape between releases; it is strict about the one thing the measurement
/// needs — a question and some session turns.
#[derive(Debug, Default)]
struct BenchInstance {
    question: String,
    answer: String,
    ability: String,
    /// Every turn in the instance's history, in file order.
    turns: Vec<String>,
}

/// Read a string field from an object, trying each candidate key.
fn bench_string(value: &serde_json::Value, keys: &[&str]) -> Option<String> {
    let object = value.as_object()?;
    for key in keys {
        match object.get(*key) {
            Some(serde_json::Value::String(text)) if !text.trim().is_empty() => {
                return Some(text.trim().to_owned());
            }
            Some(serde_json::Value::Array(parts)) => {
                let joined = parts
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .collect::<Vec<_>>()
                    .join(" ");
                if !joined.trim().is_empty() {
                    return Some(joined.trim().to_owned());
                }
            }
            _ => {}
        }
    }
    None
}

/// Collect turns from a session container: an array of sessions, each an array
/// of `{role, content}` objects (LongMemEval), or an object of sessions whose
/// values are arrays of `{speaker, text}` objects (LoCoMo).
fn bench_turns(value: &serde_json::Value, out: &mut Vec<String>) {
    match value {
        serde_json::Value::Array(items) => {
            for item in items {
                if let Some(text) = item.as_str() {
                    if !text.trim().is_empty() {
                        out.push(text.trim().to_owned());
                    }
                    continue;
                }
                if let Some(text) = bench_string(item, &["content", "text"]) {
                    out.push(text);
                    continue;
                }
                bench_turns(item, out);
            }
        }
        serde_json::Value::Object(sessions) => {
            for session in sessions.values() {
                bench_turns(session, out);
            }
        }
        _ => {}
    }
}

/// Parse one benchmark file. `None` means the file is not there.
fn parse_bench_file(path: &std::path::Path) -> Option<Vec<BenchInstance>> {
    let text = std::fs::read_to_string(path).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text)
        .unwrap_or_else(|error| panic!("{}: not valid JSON: {error}", path.display()));
    // LongMemEval is a bare array; LoCoMo is a bare array too, but a wrapper
    // object with `data` or `questions` has appeared in forks.
    let array = value
        .as_array()
        .cloned()
        .or_else(|| {
            ["data", "questions", "instances"].iter().find_map(|key| {
                value
                    .get(*key)
                    .and_then(serde_json::Value::as_array)
                    .cloned()
            })
        })
        .unwrap_or_else(|| {
            panic!(
                "{}: expected an array of instances (or an object with data/questions)",
                path.display()
            )
        });
    let mut instances = Vec::new();
    for item in array {
        let Some(question) = bench_string(&item, &["question", "query", "prompt"]) else {
            continue;
        };
        let answer = bench_string(&item, &["answer", "answers", "target"]).unwrap_or_default();
        let ability = bench_string(&item, &["question_type", "type", "category", "ability"])
            .unwrap_or_else(|| "unspecified".into());
        let mut turns = Vec::new();
        for key in ["haystack_sessions", "sessions", "conversation", "history"] {
            if let Some(history) = item.get(key) {
                bench_turns(history, &mut turns);
            }
        }
        if turns.is_empty() {
            continue;
        }
        instances.push(BenchInstance {
            question,
            answer,
            ability,
            turns,
        });
    }
    Some(instances)
}

/// One ability's numbers. `n` is always printed; an empty slice is `n/a`.
#[derive(Default)]
struct BenchSlice {
    n: usize,
    recall5: f64,
    recall10: f64,
    mrr10: f64,
}

impl BenchSlice {
    fn report(&self) -> String {
        if self.n == 0 {
            return "n/a".to_owned();
        }
        format!(
            "n={} recall@5={:.3} recall@10={:.3} mrr@10={:.3}",
            self.n, self.recall5, self.recall10, self.mrr10
        )
    }
}

/// The turns that state the answer: those sharing at least two content keys with
/// it, at most three, in file order. An instance with no such turn is skipped —
/// the benchmark cannot be scored without a target.
fn bench_targets(instance: &BenchInstance) -> Vec<String> {
    let answer_keys = content_keys(&instance.answer, 3);
    if answer_keys.len() < 2 {
        return Vec::new();
    }
    instance
        .turns
        .iter()
        .filter(|turn| {
            let keys = content_keys(turn, 3);
            keys.intersection(&answer_keys).count() >= 2
        })
        .take(3)
        .map(|turn| turn.chars().take(80).collect::<String>())
        .collect()
}

/// Run one parsed benchmark against the production retrieval path.
async fn run_bench_instances(
    instances: &[BenchInstance],
) -> (BTreeMap<String, BenchSlice>, usize, usize) {
    let mut slices: BTreeMap<String, BenchSlice> = BTreeMap::new();
    let mut scored = 0usize;
    let mut skipped = 0usize;
    for instance in instances {
        let targets = bench_targets(instance);
        if targets.is_empty() {
            skipped += 1;
            continue;
        }
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(directory.path().join("eggui.sqlite3"))
            .await
            .unwrap();
        // Each turn is stored as a memory item: this measures the store's
        // retrieval over a long history, not an extraction model.
        for (index, turn) in instance.turns.iter().enumerate() {
            let title = turn.chars().take(60).collect::<String>();
            let mut item = memory_input(
                "global",
                None,
                "fact",
                &format!("turn {index}"),
                turn,
                false,
            );
            item.retrieval_keys = Some(title);
            store.create_memory(item).await.unwrap();
        }
        let results = store
            .retrieve_memories_with_policy(None, false, instance.question.clone(), 10)
            .await
            .unwrap();
        let titles = results
            .iter()
            .map(|scored_item| {
                scored_item
                    .item
                    .content
                    .chars()
                    .take(80)
                    .collect::<String>()
            })
            .collect::<Vec<_>>();
        let found5 = targets
            .iter()
            .filter(|target| titles.iter().take(5).any(|title| title == *target))
            .count();
        let found10 = targets
            .iter()
            .filter(|target| titles.iter().any(|title| title == *target))
            .count();
        let first = titles
            .iter()
            .position(|title| targets.contains(title))
            .map(|position| position + 1);
        let entry = slices.entry(instance.ability.clone()).or_default();
        entry.n += 1;
        entry.recall5 += found5 as f64 / targets.len() as f64;
        entry.recall10 += found10 as f64 / targets.len() as f64;
        entry.mrr10 += first.map_or(0.0, |position| 1.0 / position as f64);
        scored += 1;
    }
    for slice in slices.values_mut() {
        if slice.n > 0 {
            let n = slice.n as f64;
            slice.recall5 /= n;
            slice.recall10 /= n;
            slice.mrr10 /= n;
        }
    }
    (slices, scored, skipped)
}

/// The opt-in realistic loader.
///
/// It never fails CI for a missing dataset: an absent directory or file prints
/// `memory_eval: no dataset at <path>, skipped` and returns. A malformed file
/// fails this ignored test only. No network access and no vendored data.
#[tokio::test]
#[ignore = "opt-in: set EGGUI_MEMORY_BENCH_DIR to a directory with longmemeval_s.json or locomo.json"]
async fn memory_eval_longmemeval_local() {
    let Ok(directory) = std::env::var("EGGUI_MEMORY_BENCH_DIR") else {
        eprintln!("memory_eval: EGGUI_MEMORY_BENCH_DIR is unset, skipped");
        return;
    };
    let directory = std::path::PathBuf::from(directory);
    let mut found = false;
    for name in ["longmemeval_s.json", "locomo.json"] {
        let path = directory.join(name);
        let Some(instances) = parse_bench_file(&path) else {
            continue;
        };
        found = true;
        let (slices, scored, skipped) = run_bench_instances(&instances).await;
        eprintln!(
            "memory_eval: {} instances={} scored={} skipped={}",
            path.display(),
            instances.len(),
            scored,
            skipped
        );
        for (ability, slice) in &slices {
            eprintln!("memory_eval: {name} ability={ability} {}", slice.report());
        }
        if scored == 0 {
            eprintln!("memory_eval: {name} had no scorable instance");
        }
    }
    if !found {
        eprintln!(
            "memory_eval: no dataset at {}, skipped",
            directory.display()
        );
    }
}

/// The parser and the scorer on a two-session fixture, without a dataset on disk.
#[tokio::test]
async fn the_realistic_parser_maps_a_two_session_fixture() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("longmemeval_s.json");
    std::fs::write(
        &path,
        serde_json::json!([{
            "question_id": "q1",
            "question_type": "multi-session",
            "question": "Which database does the portal use?",
            "answer": "The portal uses PostgreSQL for durable evidence.",
            "haystack_sessions": [
                [{ "role": "user", "content": "We deployed the portal last week." }],
                [{ "role": "assistant", "content": "The portal uses PostgreSQL for durable evidence." }]
            ]
        }])
        .to_string(),
    )
    .unwrap();
    let instances = parse_bench_file(&path).expect("the fixture parses");
    assert_eq!(instances.len(), 1);
    assert_eq!(instances[0].turns.len(), 2);
    assert_eq!(instances[0].ability, "multi-session");
    let targets = bench_targets(&instances[0]);
    assert_eq!(targets.len(), 1, "the answer turn is the target");
    let (slices, scored, skipped) = run_bench_instances(&instances).await;
    assert_eq!((scored, skipped), (1, 0));
    let slice = slices.get("multi-session").expect("one ability slice");
    assert_eq!(slice.n, 1);
    assert!(slice.recall10 > 0.0, "the answer turn must be retrievable");
    assert!(slice.report().starts_with("n=1 "));

    // A malformed file fails with the path in the message; the ignored test
    // carries the failure, never CI.
    let bad = directory.path().join("locomo.json");
    std::fs::write(&bad, "not json").unwrap();
    let failed = std::panic::catch_unwind(|| parse_bench_file(&bad)).is_err();
    assert!(failed, "a malformed dataset must fail the ignored test");
    // A missing file is a skip, not a failure.
    assert!(parse_bench_file(&directory.path().join("absent.json")).is_none());
}

/// Replay: the wake composition over a deterministic fixture.
///
/// It measures prompts and retrieval, not model quality: the outcomes section is
/// bounded, the total stays inside the wake cap, the trigger hint changes what is
/// retrieved, and a stored brief never reaches the prompt. The ledger metrics are
/// deterministic given the fixture, so they need no provider.
#[tokio::test]
async fn the_wake_replay_bounds_outcomes_and_proves_the_hint_changes_recall() {
    use crate::bots::context::{
        BOT_CONTEXT_MAX_BYTES, ContextInputs, ContextProfile, OUTCOMES_MAX_BYTES, WakeRecall,
        build_bot_context,
    };
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open(directory.path().join("eggui.sqlite3"))
        .await
        .unwrap();
    let bot = store.create_bot(Some("Replay".into())).await.unwrap();
    for (title, content) in [
        (
            "Disk pressure",
            "The build host runs out of disk when /var fills with core dumps.",
        ),
        (
            "Release train",
            "The release train leaves for Frankfurt on Thursday.",
        ),
    ] {
        store
            .create_memory(memory_input(
                "project",
                Some(&bot.folder_id),
                "fact",
                title,
                content,
                false,
            ))
            .await
            .unwrap();
    }
    // A wake brief stored exactly as `start_wake` stores it.
    let brief = format!(
        "{}\nYou are Replay, the owner's bot.\n\n## This wake\nTrigger: timer\nReason: ZQX-BRIEF-TOKEN the portal migration lands in March",
        crate::bots::brief::WAKE_BRIEF_MARKER
    );
    let brief_run = store
        .begin_run(eggui_store::BeginRun {
            scheduled_task_run_id: None,
            conversation_id: bot.conversation_id.clone(),
            user_content: brief,
            tool: None,
            attachments: Vec::new(),
            evidence_ids: Vec::new(),
            model_connection_id: "connection".into(),
            model_id: "model".into(),
        })
        .await
        .unwrap();
    // A wake run completes; the conversation refuses a second active run.
    store
        .append_event(eggui_core::GenerationEvent {
            version: eggui_core::GENERATION_EVENT_VERSION,
            run_id: brief_run.run.id.clone(),
            sequence: 1,
            event: eggui_core::GenerationEventKind::Completed {
                finish_reason: None,
                final_text: None,
                research_paper: None,
                gaps: Vec::new(),
            },
        })
        .await
        .unwrap();
    let outcomes = vec![
        "- 2026-11-16 09:00 · timer · completed · productive · ok · nightly build".to_owned(),
        "- 2026-11-16 08:00 · timer · failed · idle · provider_failed · nightly build".to_owned(),
    ];

    let disk = WakeRecall {
        trigger: "timer".into(),
        reason: "disk full on /var".into(),
    };
    let with_hint = build_bot_context(
        &store,
        &bot,
        &bot.conversation_id,
        None,
        ContextProfile::Wake,
        ContextInputs {
            pending_message_id: None,
            recall: Some(&disk),
            outcomes: &outcomes,
        },
    )
    .await;
    assert!(
        !with_hint.rendered.contains("ZQX-BRIEF-TOKEN"),
        "a stored brief never reaches the composed prompt"
    );
    assert!(
        with_hint.rendered.contains("Disk pressure"),
        "the wake reason retrieves its item: {}",
        with_hint.rendered
    );
    assert!(!with_hint.rendered.contains("Release train"));
    assert_eq!(
        with_hint
            .sections
            .iter()
            .map(|section| section.section)
            .collect::<Vec<_>>(),
        vec![
            client_dto::BotContextSectionName::Summary,
            client_dto::BotContextSectionName::Continuity,
            client_dto::BotContextSectionName::Outcomes,
            client_dto::BotContextSectionName::Team,
            client_dto::BotContextSectionName::BotMemory,
            client_dto::BotContextSectionName::HarnessDevelopment,
            client_dto::BotContextSectionName::Tail
        ]
    );
    let outcomes_section = with_hint
        .sections
        .iter()
        .find(|section| section.section == client_dto::BotContextSectionName::Outcomes)
        .unwrap();
    assert!(outcomes_section.bytes <= OUTCOMES_MAX_BYTES);
    assert_eq!(outcomes_section.cap_bytes, OUTCOMES_MAX_BYTES);
    assert!(with_hint.rendered.len() <= BOT_CONTEXT_MAX_BYTES);

    // Without the hint a wake has no owner text to retrieve against, so the
    // specific memory is absent. That is the gap the hint closes.
    let without_hint = build_bot_context(
        &store,
        &bot,
        &bot.conversation_id,
        None,
        ContextProfile::Wake,
        ContextInputs {
            pending_message_id: None,
            recall: None,
            outcomes: &outcomes,
        },
    )
    .await;
    assert!(
        !without_hint.rendered.contains("Disk pressure"),
        "the bot name alone must not retrieve a specific memory"
    );
    assert!(!without_hint.rendered.contains("ZQX-BRIEF-TOKEN"));

    // A different reason reaches the other item instead.
    let deploy = WakeRecall {
        trigger: "timer".into(),
        reason: "when does the release train leave".into(),
    };
    let other = build_bot_context(
        &store,
        &bot,
        &bot.conversation_id,
        None,
        ContextProfile::Wake,
        ContextInputs {
            pending_message_id: None,
            recall: Some(&deploy),
            outcomes: &outcomes,
        },
    )
    .await;
    assert!(
        other.rendered.contains("Release train"),
        "{}",
        other.rendered
    );
    assert!(!other.rendered.contains("Disk pressure"));

    // Deterministic ledger metrics over a two-wake fixture: the same tool label
    // in two adjacent wakes is a duplicate, and only one wake is productive.
    let mut run_ids = Vec::new();
    for (index, label) in ["web search", "web search"].iter().enumerate() {
        let wake = store
            .enqueue_bot_wake(
                bot.id.clone(),
                "timer".into(),
                format!("fixture wake {index}"),
                0,
                -1_000,
                1_000,
            )
            .await
            .unwrap();
        let started = store
            .begin_run(eggui_store::BeginRun {
                scheduled_task_run_id: None,
                conversation_id: bot.conversation_id.clone(),
                user_content: format!("wake {index}"),
                tool: None,
                attachments: Vec::new(),
                evidence_ids: Vec::new(),
                model_connection_id: "connection".into(),
                model_id: "model".into(),
            })
            .await
            .unwrap();
        store
            .append_event(eggui_core::GenerationEvent {
                version: eggui_core::GENERATION_EVENT_VERSION,
                run_id: started.run.id.clone(),
                sequence: 1,
                event: eggui_core::GenerationEventKind::ToolActivity {
                    phase: "search".into(),
                    label: (*label).into(),
                    evidence_id: None,
                    aspect_id: None,
                    memory_id: None,
                    source_message_id: None,
                },
            })
            .await
            .unwrap();
        store
            .append_event(eggui_core::GenerationEvent {
                version: eggui_core::GENERATION_EVENT_VERSION,
                run_id: started.run.id.clone(),
                sequence: 2,
                event: eggui_core::GenerationEventKind::Completed {
                    finish_reason: None,
                    final_text: None,
                    research_paper: None,
                    gaps: Vec::new(),
                },
            })
            .await
            .unwrap();
        let raw = rusqlite::Connection::open(store.path()).unwrap();
        raw.execute(
            "UPDATE bot_wakes SET state='completed',productive=?2,finished_at_ms=?3,run_id=?4 WHERE id=?1",
            rusqlite::params![wake.id, i64::from(index == 0), 1_700_000_000_000_i64, started.run.id],
        )
        .unwrap();
        run_ids.push(started.run.id);
    }
    let labels = store.bot_wake_tool_labels(run_ids.clone()).await.unwrap();
    let first = labels.get(&run_ids[0]).cloned().unwrap_or_default();
    let second = labels.get(&run_ids[1]).cloned().unwrap_or_default();
    let duplicate_tool_labels = first.iter().filter(|label| second.contains(label)).count();
    assert_eq!(
        duplicate_tool_labels, 1,
        "the same label in two adjacent wakes is one duplicate"
    );
    let wakes = store.list_bot_wakes(bot.id.clone(), 10).await.unwrap();
    let terminal = wakes
        .iter()
        .filter(|wake| matches!(wake.state.as_str(), "completed" | "failed" | "skipped"))
        .count();
    let productive = wakes.iter().filter(|wake| wake.productive).count();
    assert_eq!(terminal, 2);
    assert_eq!(productive, 1);
    // No ledger rows in this fixture, so the token metric is n/a rather than 0.
    let tokens: i64 = rusqlite::Connection::open(store.path())
        .unwrap()
        .query_row(
            "SELECT COALESCE(SUM(input_tokens+output_tokens),0) FROM bot_usage_calls",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let tokens_per_productive_wake = if productive == 0 || tokens == 0 {
        "n/a".to_owned()
    } else {
        format!("{}", tokens / productive as i64)
    };
    assert_eq!(tokens_per_productive_wake, "n/a");
    eprintln!(
        "replay productive_rate={:.3} duplicate_tool_labels={} tokens_per_productive_wake={}",
        productive as f64 / terminal as f64,
        duplicate_tool_labels,
        tokens_per_productive_wake
    );
}

#[tokio::test]
async fn metrics_block_is_stable_across_runs() {
    let first = corpus_report().await.metric_block();
    let second = run_corpus(CorpusScale::Standard).await.metric_block();
    let normalize = |block: &str| {
        block
            .lines()
            .map(|line| {
                if line.starts_with("retrieval_p50_us=") {
                    "retrieval_p50_us=<measured>".to_owned()
                } else {
                    line.to_owned()
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    eprintln!("first block:\n{first}\nsecond block:\n{second}");
    assert_eq!(
        normalize(&first),
        normalize(&second),
        "the metric block must be reproducible apart from measured latency"
    );
    assert!(
        second.contains("retrieval_p95_us="),
        "the second block must report measured latency"
    );
}

fn m015_empty_report() -> Report {
    Report {
        runs: Vec::new(),
        v5_runs: None,
        global_items: 0,
        project_items: 0,
        consolidation_scanned: 0,
        consolidation_superseded: 0,
        awareness: None,
        agent: None,
        lifecycle: None,
        replay: None,
        latency: None,
    }
}

fn latency_fixture_evidence() -> LatencyEvidence {
    let small = LatencyMetricEvidence {
        p50_us: 1_000,
        p95_us: 2_000,
        p99_us: 3_000,
        samples_n: LATENCY_SAMPLES,
        failed_n: 0,
    };
    let fact_v4 = LatencyMetricEvidence {
        p50_us: 20_000,
        p95_us: 76_000,
        p99_us: 90_000,
        samples_n: LATENCY_SAMPLES,
        failed_n: 0,
    };
    let awareness = LatencyMetricEvidence {
        p50_us: 5_000,
        p95_us: 12_000,
        p99_us: 20_000,
        samples_n: LATENCY_SAMPLES,
        failed_n: 0,
    };
    let unified = LatencyMetricEvidence {
        p50_us: 60_000,
        p95_us: 120_000,
        p99_us: 150_000,
        samples_n: LATENCY_SAMPLES,
        failed_n: 0,
    };
    LatencyEvidence {
        host: latency_host_description(),
        build_profile: latency_build_profile(),
        seed: EVAL_SEED,
        queries_n: LATENCY_QUERIES.len(),
        warmup_n: LATENCY_WARMUP,
        sample_n: LATENCY_SAMPLES,
        sizes: vec![
            LatencySizeEvidence {
                items_n: 1_000,
                awareness_stale: false,
                awareness_items_n: 1_000,
                fact_v4: small,
                fact_v5_opt_in: small,
                awareness_snapshot: small,
                unified_search: small,
                agent_context: small,
                targets: Vec::new(),
            },
            LatencySizeEvidence {
                items_n: 50_000,
                awareness_stale: true,
                awareness_items_n: 0,
                fact_v4,
                fact_v5_opt_in: fact_v4,
                awareness_snapshot: awareness,
                unified_search: unified,
                agent_context: small,
                targets: vec![
                    latency_target("fact_v4", &fact_v4, 75_000),
                    latency_target("awareness_snapshot", &awareness, 15_000),
                    latency_target("unified_search", &unified, 100_000),
                ],
            },
        ],
    }
}

#[tokio::test]
async fn m015_awareness_evidence_reports_coverage_recall_and_no_map_ablation() {
    let evidence = measure_awareness_evidence()
        .await
        .expect("M015 awareness evidence");
    eprintln!("m015_awareness_evidence={evidence:?}");
    assert_eq!(evidence.injected_n + evidence.hidden_n, 12);
    assert_eq!(evidence.injected_n, 6, "six targets are injected");
    assert_eq!(evidence.hidden_n, 6, "six targets stay hidden");
    assert_eq!(evidence.coverage(), Some(1.0));
    assert_eq!(evidence.coverage_n, evidence.hidden_n);
    assert_eq!(evidence.then_search_recall(), Some(1.0));
    assert_eq!(evidence.then_search_n, evidence.hidden_n);
    assert_eq!(evidence.no_map_n, evidence.hidden_n);
    assert_eq!(evidence.no_map_hits, 0);
    assert_eq!(evidence.hidden_answer_rate(), Some(1.0));
    assert_eq!(evidence.hidden_answer_n, evidence.hidden_n);
    assert_eq!(evidence.successful_searches_n, evidence.hidden_n);
}

#[test]
fn m015_awareness_partial_hidden_miss_writes_five_of_six_report() {
    let mut evidence = AwarenessEvidence {
        injected_n: 6,
        hidden_n: 6,
        coverage_n: 6,
        then_search_n: 6,
        no_map_n: 6,
        hidden_answer_n: 6,
        ..Default::default()
    };
    for _ in 0..5 {
        record_awareness_target(&mut evidence, true, true, true, false);
    }
    record_awareness_target(&mut evidence, false, false, false, false);
    assert_eq!(evidence.then_search_recall(), Some(5.0 / 6.0));
    assert_eq!(evidence.hidden_answer_rate(), Some(5.0 / 6.0));

    let mut report = m015_empty_report();
    report.awareness = Some(evidence);
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("m015-awareness-partial.json");
    write_evaluation_report(path.to_str().unwrap(), CorpusScale::Months, &report).unwrap();
    let parsed: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(parsed["metrics"]["awareness_coverage"]["n"], 6);
    assert_eq!(
        parsed["metrics"]["awareness_coverage"]["value"],
        serde_json::json!(5.0 / 6.0)
    );
    assert_eq!(
        parsed["metrics"]["awareness_then_search_recall_at_5"]["n"],
        6
    );
    assert_eq!(
        parsed["metrics"]["awareness_then_search_recall_at_5"]["value"],
        serde_json::json!(5.0 / 6.0)
    );
    assert_eq!(parsed["metrics"]["hidden_answer_rate"]["n"], 6);
    assert_eq!(
        parsed["metrics"]["hidden_answer_rate"]["value"],
        serde_json::json!(5.0 / 6.0)
    );
    assert_eq!(
        parsed["campaign_evidence"]["awareness_slice"]["injected_n"],
        6
    );
    assert_eq!(
        parsed["campaign_evidence"]["awareness_slice"]["hidden_n"],
        6
    );
    assert_eq!(
        parsed["measurement_metadata"]["no_map_ablation"]["classification"],
        "structural_lower_bound"
    );
    assert_eq!(
        parsed["measurement_metadata"]["no_map_ablation"]["independent_evidence"],
        false
    );
}

#[test]
fn m015_agent_partial_goal_miss_writes_partial_report() {
    let expected = vec![
        "mem:m015-agent-fact".to_owned(),
        "episode:m015-agent-episode".to_owned(),
        "summary:m015-agent-summary".to_owned(),
    ];
    let top_five = BTreeSet::from([expected[0].clone(), expected[2].clone()]);
    let evidence = agent_recall_evidence(&expected, &expected[2], &top_five);
    assert_eq!(evidence.goal_recall(), Some(2.0 / 3.0));

    let mut report = m015_empty_report();
    report.agent = Some(evidence);
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("m015-agent-partial.json");
    write_evaluation_report(path.to_str().unwrap(), CorpusScale::Months, &report).unwrap();
    let parsed: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(parsed["metrics"]["agent_goal_recall_at_5"]["n"], 3);
    assert_eq!(
        parsed["metrics"]["agent_goal_recall_at_5"]["value"],
        serde_json::json!(2.0 / 3.0)
    );
    assert_eq!(parsed["metrics"]["agent_summary_recall_at_5"]["n"], 1);
}

#[test]
fn m015_lifecycle_partial_citation_miss_writes_partial_report() {
    let evidence = LifecycleEvidence {
        warm_on_citation_hits: 0,
        warm_on_citation_n: 1,
        ..Default::default()
    };
    assert_eq!(evidence.warm_on_citation(), Some(0.0));

    let mut report = m015_empty_report();
    report.lifecycle = Some(evidence);
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("m015-lifecycle-partial.json");
    write_evaluation_report(path.to_str().unwrap(), CorpusScale::Months, &report).unwrap();
    let parsed: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(parsed["metrics"]["warm_on_citation"]["n"], 1);
    assert_eq!(parsed["metrics"]["warm_on_citation"]["value"], 0.0);
    assert_eq!(
        parsed["campaign_evidence"]["lifecycle_slice"]["warm_on_citation_n"],
        1
    );
}

#[tokio::test]
async fn m015_agent_evidence_recalls_goal_summary_and_isolates_descendants() {
    let evidence = measure_agent_evidence().await.expect("M015 agent evidence");
    eprintln!("m015_agent_evidence={evidence:?}");
    assert_eq!(evidence.goal_recall(), Some(1.0));
    assert_eq!(evidence.goal_n, 3);
    assert_eq!(evidence.summary_recall(), Some(1.0));
    assert_eq!(evidence.summary_n, 1);
    assert_eq!(evidence.baseline_recall(), Some(2.0 / 3.0));
    assert_eq!(evidence.baseline_n, 3);
    assert_eq!(
        evidence.baseline_definition,
        "unified_newest_100_across_facts_episodes_and_summary_nodes_top5"
    );
    assert!(evidence.root_summary_visible);
    assert_eq!(evidence.root_summary_n, 1);
    assert_eq!(evidence.descendant_leaks, 0);
    assert_eq!(evidence.descendant_n, 2);
}

#[tokio::test]
async fn m015_lifecycle_evidence_covers_cold_warm_restore_protection_and_duplicates() {
    let evidence = measure_lifecycle_evidence()
        .await
        .expect("M015 lifecycle evidence");
    eprintln!("m015_lifecycle_evidence={evidence:?}");
    assert_eq!(evidence.cold_search_recall(), Some(1.0));
    assert_eq!(evidence.cold_search_n, 1);
    assert_eq!(evidence.warm_on_citation(), Some(1.0));
    assert_eq!(evidence.warm_on_citation_n, 1);
    assert_eq!(evidence.restore_success(), Some(1.0));
    assert_eq!(evidence.restore_success_n, 1);
    assert_eq!(evidence.protected_not_cold(), Some(1.0));
    assert_eq!(evidence.protected_not_cold_n, 4);
    assert_eq!(evidence.duplicate_supersession(), Some(1.0));
    assert_eq!(evidence.duplicate_supersession_n, 1);
    assert_eq!(evidence.ordinary_cold_rows, 0);
    assert_eq!(evidence.ordinary_n, 1);
}

#[tokio::test]
async fn m015_replay_small_schedule_keeps_durable_fact_and_immutable_spans() {
    let evidence = measure_replay_with_schedule(&REPLAY_SMALL_SCHEDULE)
        .await
        .expect("M015 replay evidence");
    eprintln!("m015_replay_evidence={evidence:?}");
    assert_eq!(evidence.compactions, 6);
    assert_eq!(evidence.wakes, 12);
    assert!(evidence.summary_within_4kib);
    assert!(evidence.summary_max_bytes > 0 && evidence.summary_max_bytes <= 4_096);
    assert_eq!(evidence.span_nodes, 6);
    assert!(evidence.immutable_spans);
    assert_eq!(evidence.checkpoints.len(), 3);
    assert_eq!(
        evidence
            .checkpoints
            .iter()
            .map(|checkpoint| (checkpoint.day, checkpoint.compactions, checkpoint.wakes))
            .collect::<Vec<_>>(),
        vec![(30, 2, 4), (90, 4, 8), (180, 6, 12)]
    );
    for checkpoint in &evidence.checkpoints {
        assert!(checkpoint.fact_survived, "day {} fact", checkpoint.day);
        assert!(
            checkpoint.unextracted_absent,
            "day {} unextracted",
            checkpoint.day
        );
        assert!(checkpoint.context_ok, "day {} context", checkpoint.day);
        assert!(checkpoint.summary_bytes > 0 && checkpoint.summary_bytes <= 4_096);
    }
}

#[tokio::test]
#[ignore = "opt-in latency smoke; set EGGUI_MEMORY_EVAL_LATENCY=1"]
async fn m015_latency_smoke_measures_small_stores_and_records_host() {
    if std::env::var("EGGUI_MEMORY_EVAL_LATENCY").ok().as_deref() != Some("1") {
        eprintln!("m015_latency_smoke: set EGGUI_MEMORY_EVAL_LATENCY=1 to run; skipped");
        return;
    }
    let mut evidence = LatencyEvidence {
        host: latency_host_description(),
        build_profile: latency_build_profile(),
        seed: EVAL_SEED,
        queries_n: LATENCY_QUERIES.len(),
        warmup_n: LATENCY_WARMUP,
        sample_n: LATENCY_SAMPLES,
        sizes: Vec::new(),
    };
    for items_n in [1_000_usize, 10_000] {
        let size = measure_latency_size(items_n)
            .await
            .unwrap_or_else(|error| panic!("M015 latency {items_n}: {error}"));
        eprintln!("m015_latency_size={size:?}");
        assert_eq!(size.items_n, items_n);
        assert!(!size.awareness_stale, "{items_n} is reconciled");
        assert_eq!(size.awareness_items_n, items_n as i64);
        assert!(size.targets.is_empty());
        for metric in [
            size.fact_v4,
            size.fact_v5_opt_in,
            size.awareness_snapshot,
            size.unified_search,
            size.agent_context,
        ] {
            assert_eq!(metric.samples_n + metric.failed_n, LATENCY_SAMPLES);
            assert!(metric.samples_n > 0);
            assert!(metric.p50_us <= metric.p95_us && metric.p95_us <= metric.p99_us);
        }
        evidence.sizes.push(size);
    }
    let matrix = latency_matrix_json(&evidence);
    eprintln!("m015_latency_matrix={matrix}");
    assert_eq!(matrix["sample_n"], LATENCY_SAMPLES);
    assert_eq!(matrix["queries_n"], LATENCY_QUERIES.len());
    assert_eq!(matrix["sizes"].as_array().map(Vec::len), Some(2));
    assert_eq!(matrix["sizes"][0]["items_n"], 1_000);
    assert_eq!(matrix["sizes"][1]["items_n"], 10_000);
    for size in matrix["sizes"].as_array().unwrap() {
        for operation in [
            "fact_v4",
            "fact_v5_opt_in",
            "awareness_snapshot",
            "unified_search",
            "agent_context",
        ] {
            assert_eq!(
                size[operation]["p95_ms"]["n"], LATENCY_SAMPLES,
                "{operation}"
            );
            assert!(
                size[operation]["p95_ms"]["value"].as_f64().is_some(),
                "{operation}"
            );
        }
    }
}

#[tokio::test]
async fn m015_latency_report_merge_preserves_evaluation_fields_and_targets() {
    let evidence = latency_fixture_evidence();
    let matrix = latency_matrix_json(&evidence);
    let targets = matrix["sizes"][1]["targets"].as_array().unwrap();
    assert_eq!(targets.len(), 3);
    assert_eq!(targets[0]["operation"], "fact_v4");
    assert_eq!(targets[0]["p95_ms"]["value"].as_f64(), Some(76.0));
    assert_eq!(
        targets[0]["met"], false,
        "a missed target is recorded, not rounded"
    );
    assert_eq!(targets[1]["met"], true);
    assert_eq!(targets[2]["met"], false);

    let has_limit = |value: &serde_json::Value, prefix: &str| {
        value["known_limits"]
            .as_array()
            .map(|limits| {
                limits.iter().any(|limit| {
                    limit
                        .as_str()
                        .map(|text| text.starts_with(prefix))
                        .unwrap_or(false)
                })
            })
            .unwrap_or(false)
    };

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("m015-report.json");
    let path_text = path.to_str().unwrap();
    let report = m015_empty_report();
    write_evaluation_report(path_text, CorpusScale::Months, &report).unwrap();
    merge_latency_report(path_text, &evidence).unwrap();
    let parsed: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(parsed["latency_matrix"]["sample_n"], LATENCY_SAMPLES);
    assert_eq!(parsed["latency_matrix"]["provenance"]["scale"], "months");
    assert_eq!(parsed["baseline_commit"], "8fd8325");
    assert_eq!(
        parsed["retrieval_version_default"],
        MEMORY_RETRIEVAL_VERSION
    );
    assert!(
        has_limit(&parsed, "50k targets are recorded"),
        "a merged full latency matrix must replace the unmeasured limit"
    );
    assert!(!has_limit(&parsed, "Latency matrix was not measured"));

    write_evaluation_report(path_text, CorpusScale::Months, &report).unwrap();
    let parsed: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(parsed["latency_matrix"]["sample_n"], LATENCY_SAMPLES);
    assert_eq!(
        parsed["latency_matrix"]["status"],
        "measured at opt-in latency scale"
    );
    assert_eq!(parsed["metrics"]["awareness_coverage"]["value"], "n/a");
    assert!(has_limit(&parsed, "50k targets are recorded"));
    assert!(!has_limit(&parsed, "Latency matrix was not measured"));

    let other = directory.path().join("m015-report-other.json");
    let other_text = other.to_str().unwrap();
    write_evaluation_report(other_text, CorpusScale::Months, &report).unwrap();
    let fresh: serde_json::Value = serde_json::from_slice(&std::fs::read(&other).unwrap()).unwrap();
    assert!(
        has_limit(&fresh, "Latency matrix was not measured"),
        "a fresh Months report starts without latency evidence"
    );
    merge_latency_report(other_text, &evidence).unwrap();
    let parsed: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&other).unwrap()).unwrap();
    assert_eq!(parsed["latency_matrix"]["sample_n"], LATENCY_SAMPLES);
    assert_eq!(parsed["metrics"]["paraphrase_recall_at_5"]["n"], 0);
    assert_eq!(parsed["gate"]["enabled"], false);
    assert!(has_limit(&parsed, "50k targets are recorded"));
    assert!(!has_limit(&parsed, "Latency matrix was not measured"));
    assert!(merge_latency_report("relative.json", &evidence).is_err());
}

#[test]
fn m015_report_merges_reject_incompatible_provenance_without_data_loss() {
    let evidence = latency_fixture_evidence();
    let report = m015_empty_report();
    let mismatches = [
        ("schema_version", serde_json::json!(999_999)),
        ("scale", serde_json::json!("large")),
        ("seed", serde_json::json!(EVAL_SEED + 1)),
        ("baseline_commit", serde_json::json!("different-baseline")),
        ("host", serde_json::json!("different-host")),
        ("build_profile", serde_json::json!("different-profile")),
    ];
    for (field, wrong_value) in mismatches {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("m015-incompatible.json");
        let path_text = path.to_str().unwrap();
        write_evaluation_report(path_text, CorpusScale::Months, &report).unwrap();
        merge_latency_report(path_text, &evidence).unwrap();
        let mut existing: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        existing[field] = wrong_value;
        std::fs::write(&path, serde_json::to_vec(&existing).unwrap()).unwrap();
        let before = std::fs::read(&path).unwrap();

        let preserve = write_evaluation_report(path_text, CorpusScale::Months, &report);
        assert!(preserve.is_err(), "write must reject mismatched {field}");
        assert!(preserve.unwrap_err().contains(field));
        assert_eq!(
            std::fs::read(&path).unwrap(),
            before,
            "write lost {field} evidence"
        );

        let merge = merge_latency_report(path_text, &evidence);
        assert!(merge.is_err(), "merge must reject mismatched {field}");
        assert!(merge.unwrap_err().contains(field));
        assert_eq!(
            std::fs::read(&path).unwrap(),
            before,
            "merge lost {field} evidence"
        );
    }

    for field in ["host", "build_profile"] {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("m015-incompatible-matrix.json");
        let path_text = path.to_str().unwrap();
        write_evaluation_report(path_text, CorpusScale::Months, &report).unwrap();
        merge_latency_report(path_text, &evidence).unwrap();
        let mut existing: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        existing["latency_matrix"]["provenance"][field] =
            serde_json::json!("different-latency-{field}");
        std::fs::write(&path, serde_json::to_vec(&existing).unwrap()).unwrap();
        let before = std::fs::read(&path).unwrap();

        let preserve = write_evaluation_report(path_text, CorpusScale::Months, &report);
        assert!(
            preserve.is_err(),
            "preservation must reject matrix {field} mismatch"
        );
        assert!(preserve.unwrap_err().contains(field));
        assert_eq!(std::fs::read(&path).unwrap(), before);

        let merge = merge_latency_report(path_text, &evidence);
        assert!(merge.is_err(), "merge must reject matrix {field} mismatch");
        assert!(merge.unwrap_err().contains(field));
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }
}

#[test]
fn m015_gate_dossier_records_exact_decision_and_never_enables_m004() {
    let report = m015_empty_report();
    let dossier = evaluation_report_json(CorpusScale::Months, &report);
    eprintln!("m015_gate_dossier={dossier}");
    assert_eq!(dossier["baseline_commit"], "8fd8325");
    assert_eq!(dossier["schema_version"], eggui_store::SCHEMA_VERSION);
    assert_eq!(
        dossier["retrieval_version_default"],
        MEMORY_RETRIEVAL_VERSION
    );
    assert_eq!(
        dossier["landed_plans"],
        serde_json::json!([
            "M011",
            "M012",
            "M013",
            "M014",
            "M015",
            "Agents 003",
            "Agents 004"
        ])
    );
    let decision = dossier["gate"]["decision"].as_str().unwrap();
    assert!(
        [
            "M004 remains unauthorized",
            "M004 authorized for a new plan",
            "M004 requires a different retrieval experiment"
        ]
        .contains(&decision),
        "unexpected gate decision: {decision}"
    );
    assert_eq!(dossier["gate"]["enabled"], false);
    assert_eq!(
        dossier["gate"]["paraphrase_recall_at_5_threshold"]["value"],
        0.80
    );
    assert_eq!(dossier["gate"]["paraphrase_recall_at_5_threshold"]["n"], 0);
    assert_eq!(
        dossier["gate"]["paraphrase_miss_rate_threshold"]["value"],
        0.15
    );
    assert_eq!(dossier["gate"]["paraphrase_miss_rate_threshold"]["n"], 0);
    assert_eq!(dossier["gate"]["paraphrase_recall_at_5"]["n"], 0);
    assert_eq!(dossier["gate"]["paraphrase_miss_rate"]["n"], 0);
    assert_eq!(
        dossier["retrieval_comparison"]["default_flip"],
        "not_authorized"
    );
    assert_eq!(dossier["latency_matrix"]["sample_n"], 0);
    assert_eq!(
        dossier["compaction_wake_replay"]["status"],
        "not measured at months scale"
    );
    let metrics = dossier["metrics"].as_object().unwrap();
    assert!(!metrics.is_empty());
    for (name, metric) in metrics {
        assert!(metric.get("n").is_some(), "metric {name} lacks n");
        assert!(metric.get("value").is_some(), "metric {name} lacks value");
        if metric["n"] == 0 {
            assert_eq!(metric["value"], "n/a", "metric {name} must be n/a at n=0");
        }
    }
}

const CONSOLIDATION_PAIR_COUNT: usize = 40;
const CONSOLIDATION_CONTROL_COUNT: usize = 20;
const CONSOLIDATION_FILLER_COUNT: usize = 400;
const CONSOLIDATION_FIXTURE_RUNS: usize = 3;

fn consolidation_pair(index: usize) -> (String, String, String) {
    let entity = format!("PairEntity{index:03}");
    (
        entity.clone(),
        format!("Zephyr{index:03} handles Quartz{index:03} reporting queue for {entity}"),
        format!("Zephyr{index:03} handles Quartz{index:03} reporting queue for {entity} nightly"),
    )
}

fn consolidation_control(index: usize) -> String {
    format!("Control{index:02} mentors Harbour{index:02} Lantern{index:02} handbook")
}

fn consolidation_filler(index: usize) -> String {
    format!("Filler{index:03} catalogues Ridge{index:03} archives Summit{index:03} notices")
}

struct ConsolidationFixture {
    _directory: tempfile::TempDir,
    store: Store,
    folder_id: String,
    pair_ids: Vec<(String, String)>,
    control_ids: Vec<String>,
    filler_ids: Vec<String>,
}

async fn fixture_memory(
    store: &Store,
    folder_id: &str,
    title: &str,
    content: &str,
    confidence: f64,
    entities: Vec<String>,
) -> MemoryItem {
    store
        .create_memory(NewMemory {
            scope: "project".into(),
            folder_id: Some(folder_id.into()),
            kind: "fact".into(),
            title: title.into(),
            content: content.into(),
            retrieval_keys: None,
            confidence: Some(confidence),
            importance: Some(3),
            sensitivity: None,
            pinned: Some(false),
            origin: Some("manual".into()),
            entities,
            source_conversation_id: None,
            source_message_id: None,
            source_run_id: None,
            source_label: None,
            source_excerpt: None,
            evidence_role: None,
        })
        .await
        .unwrap()
}

async fn build_consolidation_fixture() -> ConsolidationFixture {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open(directory.path().join("consolidation.sqlite3"))
        .await
        .unwrap();
    let folder_id = store
        .create_folder("Consolidation fixture".into())
        .await
        .unwrap()
        .id;
    let mut pair_ids = Vec::new();
    for index in 0..CONSOLIDATION_PAIR_COUNT {
        let (entity, left, right) = consolidation_pair(index);
        let canonical = fixture_memory(
            &store,
            &folder_id,
            &format!("Zephyr{index:03}"),
            &left,
            0.92,
            vec![entity.clone()],
        )
        .await;
        let archived = fixture_memory(
            &store,
            &folder_id,
            &format!("Zephyr{index:03}"),
            &right,
            0.80,
            vec![entity],
        )
        .await;
        pair_ids.push((canonical.id, archived.id));
    }
    let mut control_ids = Vec::new();
    for index in 0..CONSOLIDATION_CONTROL_COUNT {
        let item = fixture_memory(
            &store,
            &folder_id,
            &format!("Control{index:02}"),
            &consolidation_control(index),
            0.90,
            Vec::new(),
        )
        .await;
        control_ids.push(item.id);
    }
    let mut filler_ids = Vec::new();
    for index in 0..CONSOLIDATION_FILLER_COUNT {
        let item = fixture_memory(
            &store,
            &folder_id,
            &format!("Filler{index:03}"),
            &consolidation_filler(index),
            0.90,
            Vec::new(),
        )
        .await;
        filler_ids.push(item.id);
    }
    ConsolidationFixture {
        _directory: directory,
        store,
        folder_id,
        pair_ids,
        control_ids,
        filler_ids,
    }
}

async fn consolidate_fixture(store: &Store, folder_id: &str) -> eggui_store::ConsolidationOutcome {
    store
        .consolidate_memories(
            "project".into(),
            Some(folder_id.into()),
            MEMORY_MAINTENANCE_MAX_SCAN,
            MEMORY_MAINTENANCE_MAX_SUPERSESSIONS,
            MEMORY_MAINTENANCE_TIMEOUT,
        )
        .await
        .unwrap()
}

async fn fixture_item_status(store: &Store, folder_id: &str) -> BTreeMap<String, String> {
    let mut statuses = BTreeMap::new();
    let mut offset = 0;
    loop {
        let page = store
            .list_memories(MemoryQuery {
                scope: Some("project".into()),
                folder_id: Some(folder_id.into()),
                limit: Some(100),
                offset: Some(offset),
                ..Default::default()
            })
            .await
            .unwrap();
        let count = page.len();
        for item in page {
            statuses.insert(item.id, item.status);
        }
        offset += count;
        if count < 100 {
            break;
        }
    }
    statuses
}

fn percentile(samples: &[u128], value: f64) -> u128 {
    let mut sorted = samples.to_vec();
    sorted.sort_unstable();
    if sorted.is_empty() {
        return 0;
    }
    let index = ((sorted.len() as f64 - 1.0) * value).round() as usize;
    sorted.get(index).copied().unwrap_or(0)
}

#[tokio::test]
async fn consolidation_fixture_consolidates_paraphrases_without_deleting_rows() {
    let report = corpus_report().await;
    let metric_block = report.metric_block();
    eprintln!("{metric_block}");

    let mut samples = Vec::new();
    let mut last_fixture = None;
    for _ in 0..CONSOLIDATION_FIXTURE_RUNS {
        let fixture = build_consolidation_fixture().await;
        let before = fixture.store.memory_counts().await.unwrap();
        assert_eq!(
            before.1,
            (CONSOLIDATION_PAIR_COUNT * 2
                + CONSOLIDATION_CONTROL_COUNT
                + CONSOLIDATION_FILLER_COUNT) as i64,
            "the fixture seeds every row exactly once"
        );
        let first = consolidate_fixture(&fixture.store, &fixture.folder_id).await;
        let second = consolidate_fixture(&fixture.store, &fixture.folder_id).await;
        assert_eq!(first.superseded.len(), 25);
        assert_eq!(second.superseded.len(), 15);
        assert_eq!(first.groups + second.groups, CONSOLIDATION_PAIR_COUNT);
        assert_eq!(
            first.scanned,
            CONSOLIDATION_PAIR_COUNT * 2,
            "entity-blocked selection sees only rows with a shared-entity peer"
        );
        assert!(second.scanned <= 500);
        samples.push(first.elapsed_ms);
        samples.push(second.elapsed_ms);
        assert_eq!(
            fixture.store.memory_counts().await.unwrap(),
            before,
            "consolidation never deletes a row"
        );
        let statuses = fixture_item_status(&fixture.store, &fixture.folder_id).await;
        assert_eq!(
            statuses
                .values()
                .filter(|status| *status == "active")
                .count(),
            CONSOLIDATION_PAIR_COUNT + CONSOLIDATION_CONTROL_COUNT + CONSOLIDATION_FILLER_COUNT,
            "forty groups leave forty canonical rows active"
        );
        for (canonical, archived) in &fixture.pair_ids {
            assert_eq!(statuses.get(canonical).map(String::as_str), Some("active"));
            assert_eq!(
                statuses.get(archived).map(String::as_str),
                Some("superseded")
            );
        }
        for id in fixture.control_ids.iter().chain(fixture.filler_ids.iter()) {
            assert_eq!(
                statuses.get(id).map(String::as_str),
                Some("active"),
                "an unrelated control must never be archived"
            );
        }
        last_fixture = Some(fixture);
    }
    let fixture = last_fixture.unwrap();
    let rows_after_consolidation = fixture.store.memory_counts().await.unwrap().1;
    let p50 = percentile(&samples, 0.50);
    let p95 = percentile(&samples, 0.95);

    // Summary drift is exact on the fixture: one rejection, one acceptance.
    for (title, content) in [
        (
            "Consolidation deployment",
            "The owner deploys to Frankfurt every Tuesday.",
        ),
        ("Consolidation owner", "Priya owns the Frankfurt release."),
    ] {
        fixture_memory(
            &fixture.store,
            &fixture.folder_id,
            title,
            content,
            0.9,
            Vec::new(),
        )
        .await;
    }
    let seeded = fixture
        .store
        .upsert_project_summary(
            fixture.folder_id.clone(),
            "The owner deploys to Frankfurt with Priya on Tuesdays.".into(),
        )
        .await
        .unwrap();
    let skipped = fixture
        .store
        .apply_project_summary(fixture.folder_id.clone(), "unchanged text".into(), 0, 5)
        .await
        .unwrap();
    assert_eq!(skipped, SummaryUpdate::Skipped);
    let rejected = fixture
        .store
        .apply_project_summary(
            fixture.folder_id.clone(),
            "The owner deploys on Tuesdays.".into(),
            1,
            0,
        )
        .await
        .unwrap();
    assert!(matches!(rejected, SummaryUpdate::Rejected { .. }));
    let faithful = fixture
        .store
        .apply_project_summary(
            fixture.folder_id.clone(),
            "The owner deploys to Frankfurt with Priya on Tuesdays.".into(),
            1,
            0,
        )
        .await
        .unwrap();
    let faithful = match faithful {
        SummaryUpdate::Written(record) => record,
        other => panic!("the faithful summary must be accepted, got {other:?}"),
    };
    assert_eq!(
        faithful.previous_summary.as_deref(),
        Some(seeded.summary.as_str())
    );
    assert_eq!(faithful.rejected_updates, 1);

    eprintln!(
        "consolidation_fixture: pairs={} controls={} fillers={} rows_before={} rows_after={} groups={} superseded={} active_after={} controls_untouched={} fillers_untouched={} scan_max={} runs={} p50_ms={} p95_ms={}",
        CONSOLIDATION_PAIR_COUNT,
        CONSOLIDATION_CONTROL_COUNT,
        CONSOLIDATION_FILLER_COUNT,
        CONSOLIDATION_PAIR_COUNT * 2 + CONSOLIDATION_CONTROL_COUNT + CONSOLIDATION_FILLER_COUNT,
        rows_after_consolidation,
        CONSOLIDATION_PAIR_COUNT,
        CONSOLIDATION_PAIR_COUNT,
        CONSOLIDATION_PAIR_COUNT + CONSOLIDATION_CONTROL_COUNT + CONSOLIDATION_FILLER_COUNT,
        CONSOLIDATION_CONTROL_COUNT,
        CONSOLIDATION_FILLER_COUNT,
        500,
        samples.len(),
        p50,
        p95
    );
    eprintln!(
        "consolidation_summary: rejected=true faithful_accepted=true cadence_skipped=true previous_retained=true lifetime_rejections={}",
        faithful.rejected_updates
    );
    assert!(
        p95 < 2_000,
        "maintenance p95 must stay under two seconds at 500 scanned rows"
    );
}
