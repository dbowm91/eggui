//! Deterministic Memory M002 evaluation corpus.
//!
//! This is a fixture-based evaluation, not a live-provider benchmark. It
//! measures lexical retrieval, scope isolation, temporal labeling, abstention
//! and prompt-block size across curated synthetic personas and projects. The
//! closure record must report these measured numbers and their limits honestly.

use std::time::Instant;

use eggui_store::{BeginRun, MemoryCandidate, NewMemory, Store};

use crate::memory;

#[derive(Clone, Copy)]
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

#[derive(Clone, Copy, PartialEq)]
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
