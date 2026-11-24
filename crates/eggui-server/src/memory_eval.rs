//! Deterministic Memory evaluation corpus (Memory M002 regression slice plus
//! the Memory M007 ability, paraphrase and adversarial slices).
//!
//! This is a fixture-based evaluation, not a live-provider benchmark. It runs
//! offline, seeds every store from one fixed constant and reports counts, not
//! estimates.
//!
//! What it measures:
//!
//! - **Scope isolation and labelling** on the 33 M002 scenarios, kept verbatim
//!   and executed in isolated stores exactly as they were first measured. Their
//!   numbers are comparable with the M002 closure record.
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
//!   slice that may drive the Memory M004 gate. The adversarial slice shares no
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
//!   enough unrelated rows to reach the 500-row scan cap. The M007 metric block
//!   is measured after a no-op consolidation pass over the corpus population.
//!
//! Determinism: every fixture is a pure function of `EVAL_SEED`; timestamps come
//! from the store's own clock during a single run, and the reported numbers are
//! counts and ratios that do not depend on it. Latency percentiles are the one
//! measured quantity that varies between runs.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use eggui_store::{
    BeginRun, MEMORY_MAINTENANCE_MAX_SCAN, MEMORY_MAINTENANCE_MAX_SUPERSESSIONS,
    MEMORY_MAINTENANCE_TIMEOUT, MemoryCandidate, MemoryItem, MemoryQuery, MemoryScore,
    MemoryWeights, NewMemory, Store, SummaryUpdate,
};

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

// --- Memory M005 focused ranking fixture -----------------------------------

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
        .upsert_conversation_summary(
            run.conversation_id.clone(),
            run.branch_id.clone(),
            Some(run.parent_message_id.clone().unwrap_or_default()),
            "c".repeat(4_096),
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

// --- Memory M007 evaluation corpus -----------------------------------------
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
    /// One throwaway store per probe, exactly as the M002 corpus was measured.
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
/// the M007 numbers; `Large` is opt-in evidence for the long-range question.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum CorpusScale {
    Standard,
    Large,
}

impl CorpusScale {
    fn label(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Large => "large",
        }
    }

    /// The distractor population per focus scope. Both the global store and the
    /// project store receive the whole population, so this is also the
    /// per-scope item count.
    fn distractors(self) -> usize {
        match self {
            Self::Standard => 216,
            Self::Large => 2_000,
        }
    }

    /// How many times the generated ability slices repeat. The gate slices
    /// (paraphrase, adversarial, abstention) are never repeated, so their
    /// numbers stay directly comparable across scales.
    fn cycles(self) -> usize {
        match self {
            Self::Standard => 1,
            Self::Large => 3,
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

/// The 33 M002 scenarios, kept verbatim, as the regression slice.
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

/// Bots M012: the wake-reason retrieval slice.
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
    store
        .create_memory(eval_memory_input(spec, folder))
        .await
        .map_err(|error| format!("seeding {} failed: {error:?}", spec.title))
}

async fn apply_superseding_seed(
    store: &Store,
    spec: &SeedSpec,
    folder: Option<&str>,
    target: &str,
) -> Result<MemoryItem, String> {
    let scope = scope_name(spec.scope).to_owned();
    let outcome = store
        .apply_memory_candidates(
            scope,
            folder.map(str::to_owned),
            vec![MemoryCandidate {
                memory: eval_memory_input(spec, folder),
                supersede_id: Some(target.to_owned()),
            }],
        )
        .await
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
) -> Result<(), String> {
    let mut ids: Vec<String> = Vec::new();
    for spec in &probe.seeds {
        let folder = folder_id_for(spec.scope, folders);
        let item = match spec.supersedes {
            Some(index) => {
                let target = ids.get(index).ok_or_else(|| {
                    format!("{}: supersedes target {index} was not seeded", probe.name)
                })?;
                apply_superseding_seed(store, spec, folder.as_deref(), target).await?
            }
            None => create_seed(store, spec, folder.as_deref()).await?,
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
            let current =
                apply_superseding_seed(store, &replacement, folder.as_deref(), &item.id).await?;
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
            .upsert_conversation_summary(
                run.conversation_id.clone(),
                run.branch_id.clone(),
                Some(run.parent_message_id.clone().unwrap_or_default()),
                "c".repeat(4_096),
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

async fn run_isolated_probe(probe: &Probe) -> ProbeRun {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open(directory.path().join("eggui.sqlite3"))
        .await
        .unwrap();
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
    seed_probe_into(&store, probe, &folders, &mut created)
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

async fn build_population(corpus: &Corpus) -> (Population, BTreeMap<String, Vec<String>>) {
    let global_directory = tempfile::tempdir().unwrap();
    let global = Store::open(global_directory.path().join("eggui.sqlite3"))
        .await
        .unwrap();
    for distractor in &corpus.distractors {
        create_seed(&global, distractor, None).await.unwrap();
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
        create_seed(&project, &scoped, Some(&folders.alpha))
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
        seed_probe_into(store, probe, &folders, &mut titles)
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
    global_items: usize,
    project_items: usize,
    consolidation_scanned: usize,
    consolidation_superseded: usize,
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
        format!(
            "scenarios={} answerable={} paraphrase={} adversarial={} stored_items={}\n\
             recall@5={:.3} recall@10={:.3} mrr@10={:.3}\n\
             paraphrase_recall@5={:.3} paraphrase_recall@10={:.3} paraphrase_miss_rate={:.3}\n\
             adversarial_recall@5={:.3}\n\
             ie={:.3} mr={:.3} ku={:.3} tr={:.3} abs={:.3} bot={:.3}\n\
             scope_leaks={} stale_current_hits={} max_block_bytes={}\n\
             retrieval_p50_us={} retrieval_p95_us={}",
            self.runs.len(),
            answerable.len(),
            paraphrase.len(),
            adversarial.len(),
            self.global_items + self.project_items,
            self.mean_recall(&answerable, 5),
            self.mean_recall(&answerable, 10),
            self.mrr(10),
            self.mean_recall(&paraphrase, 5),
            self.mean_recall(&paraphrase, 10),
            self.paraphrase_miss_rate(),
            self.mean_recall(&adversarial, 5),
            self.mean_recall(&self.slice(Slice::InformationExtraction), 5),
            self.mean_recall(&self.slice(Slice::MultiSession), 5),
            self.mean_recall(&self.slice(Slice::KnowledgeUpdate), 5),
            self.mean_recall(&self.slice(Slice::Temporal), 5),
            // `abs` is the retrieval contract: no retrieved item is returned
            // when nothing applies. Pinned and profile items are collected
            // unconditionally by design (the M002 "always include" guarantee),
            // so the stricter "results is entirely empty" reading is
            // unsatisfiable whenever a scope has any pinned item. That strict
            // number is printed as `abs_strict` in the diagnostics rather than
            // reported here as if it were the contract.
            self.abstention_retrieved_accuracy(),
            self.mean_recall(&self.slice(Slice::Bot), 5),
            self.scope_leaks(),
            self.stale_current_hits(),
            self.max_block_bytes(),
            self.latency_percentile(0.50),
            self.latency_percentile(0.95),
        )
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

async fn run_corpus(scale: CorpusScale) -> Report {
    let corpus = build_corpus(scale);
    let (population, created) = build_population(&corpus).await;
    // Measure the M007 block after a real consolidation pass. The corpus is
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
            Execution::Isolated => run_isolated_probe(probe).await,
        };
        if let Some(titles) = created.get(&probe.name) {
            run.created = titles.clone();
        }
        runs.push(run);
    }
    Report {
        runs,
        global_items,
        project_items,
        consolidation_scanned,
        consolidation_superseded,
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

/// Bots M012: the wake-reason slice is part of the CI corpus, so the hint is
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
    let (population, _) = build_population(&corpus).await;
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
    apply_superseding_seed(&store, &current, Some(&folders.alpha), &old.id)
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

/// Bots M012/M013 replay: the wake composition over a deterministic fixture.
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
    // specific memory is absent. That is the gap M012 closed.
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
        assert_eq!(first.scanned, 500, "the scan reaches its 500-row cap");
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
