use eggui_store::{
    BeginRun, MEMORY_RETRIEVAL_VERSION, MemoryAwareness, MemoryAwarenessCursorOwner,
    MemoryAwarenessPolicy, MemoryAwarenessUpperBound, MemoryPatch, MemoryQuery, MemorySnapshot,
    MemorySubject, MemoryUnifiedFilter, MemoryUnifiedRecord, NewMemory, Store,
};
use rusqlite::{Connection, params};
use tempfile::TempDir;

async fn test_store() -> (TempDir, Store) {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open(directory.path().join("memory-lifecycle.sqlite3"))
        .await
        .unwrap();
    (directory, store)
}

fn input(
    title: &str,
    kind: &str,
    pinned: bool,
    sensitivity: &str,
    entities: Vec<String>,
) -> NewMemory {
    NewMemory {
        scope: "global".into(),
        folder_id: None,
        kind: kind.into(),
        title: title.into(),
        content: format!("A durable lifecycle test fact for {title}."),
        retrieval_keys: Some(String::new()),
        confidence: Some(0.8),
        importance: Some(3),
        sensitivity: Some(sensitivity.into()),
        pinned: Some(pinned),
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

fn snapshot(bound: MemoryAwarenessUpperBound) -> MemorySnapshot {
    MemorySnapshot {
        status: "ok".into(),
        awareness: Some(MemoryAwareness {
            scope_keys: vec![bound.scope_key.clone()],
            totals: Vec::new(),
            topics: Vec::new(),
            entities: Vec::new(),
            total_items: 0,
            cold_items: 0,
            in_context_items: 0,
            hidden_items: 0,
            quarantined_items: 0,
            changes_since_cursor: None,
            stale: false,
            stale_reason: None,
            upper_bounds: vec![bound],
        }),
        ..Default::default()
    }
}

#[tokio::test]
async fn memory_lifecycle_snapshot_and_cursor_are_atomic_and_monotonic() {
    let (_directory, store) = test_store().await;
    let conversation = store.create_conversation().await.unwrap();
    let started = store
        .begin_run(BeginRun {
            conversation_id: conversation.id.clone(),
            user_content: "snapshot lifecycle test".into(),
            tool: None,
            attachments: Vec::new(),
            evidence_ids: Vec::new(),
            model_connection_id: "connection".into(),
            model_id: "model".into(),
            scheduled_task_run_id: None,
        })
        .await
        .unwrap();
    let owner = MemoryAwarenessCursorOwner {
        owner_kind: "conversation".into(),
        owner_id: conversation.id.clone(),
    };
    let high = MemoryAwarenessUpperBound {
        scope_key: "global".into(),
        updated_at_ms: 100,
        id: "z".into(),
    };
    assert!(
        !store
            .set_run_memory_snapshot_and_advance_awareness(
                "missing-run".into(),
                Some(snapshot(high.clone())),
                owner.clone(),
            )
            .await
            .unwrap()
    );
    let connection = Connection::open(store.path()).unwrap();
    let cursor_count: i64 = connection
        .query_row("SELECT count(*) FROM memory_awareness_cursors", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(cursor_count, 0, "an absent run cannot advance awareness");
    drop(connection);

    let saved = snapshot(high);
    assert!(
        store
            .set_run_memory_snapshot_and_advance_awareness(
                started.run.id.clone(),
                Some(saved.clone()),
                owner.clone(),
            )
            .await
            .unwrap()
    );
    assert_eq!(
        store
            .memory_snapshot_for_run(started.run.id.clone())
            .await
            .unwrap()
            .unwrap(),
        saved
    );
    assert!(
        store
            .set_run_memory_snapshot_and_advance_awareness(
                started.run.id,
                Some(snapshot(MemoryAwarenessUpperBound {
                    scope_key: "global".into(),
                    updated_at_ms: 99,
                    id: "zz".into(),
                })),
                owner.clone(),
            )
            .await
            .unwrap()
    );
    let connection = Connection::open(store.path()).unwrap();
    let cursor = connection
        .query_row(
            "SELECT last_seen_at_ms,last_seen_id FROM memory_awareness_cursors WHERE owner_kind=?1 AND owner_id=?2 AND scope_key='global'",
            params![owner.owner_kind, owner.owner_id],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)),
        )
        .unwrap();
    assert_eq!(
        cursor,
        (100, "z".into()),
        "a lower bound cannot move the cursor backwards"
    );
}

#[tokio::test]
async fn memory_lifecycle_cold_pass_skips_protected_rows_and_audits() {
    let (_directory, store) = test_store().await;
    let eligible = store
        .create_memory(input("Eligible", "fact", false, "normal", Vec::new()))
        .await
        .unwrap();
    let pinned = store
        .create_memory(input("Pinned", "fact", true, "normal", Vec::new()))
        .await
        .unwrap();
    let profile = store
        .create_memory(input("Profile", "profile", false, "normal", Vec::new()))
        .await
        .unwrap();
    let sensitive = store
        .create_memory(input("Sensitive", "fact", false, "sensitive", Vec::new()))
        .await
        .unwrap();
    let edited = store
        .create_memory(input("Edited", "fact", false, "normal", Vec::new()))
        .await
        .unwrap();
    store
        .update_memory(
            edited.id.clone(),
            MemoryPatch {
                content: Some("Owner edited lifecycle test fact.".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let predecessor = store
        .create_memory(input("Predecessor", "fact", false, "normal", Vec::new()))
        .await
        .unwrap();
    let successor = store
        .create_memory(input("Successor", "fact", false, "normal", Vec::new()))
        .await
        .unwrap();
    let quarantined = store
        .create_memory(input("Quarantined", "fact", false, "normal", Vec::new()))
        .await
        .unwrap();
    let connection = Connection::open(store.path()).unwrap();
    for id in [
        &eligible.id,
        &pinned.id,
        &profile.id,
        &sensitive.id,
        &edited.id,
        &predecessor.id,
        &successor.id,
        &quarantined.id,
    ] {
        connection
            .execute("UPDATE memories SET updated_at_ms=1 WHERE id=?1", [id])
            .unwrap();
    }
    connection
        .execute(
            "UPDATE memories SET status='superseded',valid_to_ms=1,superseded_by=?2 WHERE id=?1",
            params![predecessor.id, successor.id],
        )
        .unwrap();
    connection
        .execute(
            "UPDATE memories SET status='quarantined' WHERE id=?1",
            [&quarantined.id],
        )
        .unwrap();
    drop(connection);

    let now = 40_000_000_000_i64;
    let first = store.mark_cold_candidates(now, 500).await.unwrap();
    assert_eq!(first.cold_marked, 1);
    let second = store.mark_cold_candidates(now + 1, 500).await.unwrap();
    assert_eq!(second.cold_marked, 0, "a repeated pass is idempotent");
    let cold = store
        .list_memories(MemoryQuery {
            status: Some("cold".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(cold.len(), 1);
    assert_eq!(cold[0].id, eligible.id);
    let health = store.memory_health("global".into(), None).await.unwrap();
    assert_eq!(health.cold_items, 1);
    let last = health
        .last_maintenance
        .expect("a cold pass is visible as global maintenance");
    assert_eq!(last.kind, "cold");
    assert_eq!(last.scope_key.as_deref(), Some("global"));
    assert_eq!(last.folder_id, None);
    let connection = Connection::open(store.path()).unwrap();
    let runs: i64 = connection
        .query_row(
            "SELECT count(*) FROM memory_maintenance_runs WHERE kind='cold'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(runs, 2);
    drop(connection);

    let owner_cold = store
        .update_memory(
            pinned.id.clone(),
            MemoryPatch {
                cold: Some(true),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .unwrap();
    assert!(owner_cold.cold);
    let owner_warm = store
        .update_memory(
            pinned.id,
            MemoryPatch {
                cold: Some(false),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .unwrap();
    assert!(!owner_warm.cold);
    assert!(!owner_warm.user_edited, "cold/warm is not a content edit");
}

#[tokio::test]
async fn memory_lifecycle_restore_rejects_invalid_and_protected_successors() {
    let (_directory, store) = test_store().await;
    let active = store
        .create_memory(input("Active", "fact", false, "normal", Vec::new()))
        .await
        .unwrap();
    let not_superseded = store
        .update_memory(
            active.id.clone(),
            MemoryPatch {
                restore: Some(true),
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
    assert_eq!(not_superseded.0, "memory_not_superseded");

    let predecessor = store
        .create_memory(input("Predecessor", "fact", false, "normal", Vec::new()))
        .await
        .unwrap();
    let successor = store
        .create_memory(input(
            "Protected successor",
            "fact",
            true,
            "normal",
            Vec::new(),
        ))
        .await
        .unwrap();
    let connection = Connection::open(store.path()).unwrap();
    connection
        .execute(
            "UPDATE memories SET status='superseded',valid_to_ms=1,superseded_by=?2 WHERE id=?1",
            params![predecessor.id, successor.id],
        )
        .unwrap();
    drop(connection);

    let protected = store
        .update_memory(
            predecessor.id.clone(),
            MemoryPatch {
                restore: Some(true),
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
    assert_eq!(protected.0, "successor_protected");
    assert_eq!(
        store
            .memory_item(predecessor.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        "superseded",
        "a refused restore leaves both sides unchanged"
    );
}

#[tokio::test]
async fn memory_lifecycle_restore_replaces_an_unprotected_successor() {
    let (_directory, store) = test_store().await;
    let predecessor = store
        .create_memory(input(
            "Restored predecessor",
            "fact",
            false,
            "normal",
            Vec::new(),
        ))
        .await
        .unwrap();
    let successor = store
        .create_memory(input(
            "Current successor",
            "fact",
            false,
            "normal",
            Vec::new(),
        ))
        .await
        .unwrap();
    let connection = Connection::open(store.path()).unwrap();
    connection
        .execute(
            "UPDATE memories SET status='superseded',valid_to_ms=1,superseded_by=?2 WHERE id=?1",
            params![predecessor.id, successor.id],
        )
        .unwrap();
    drop(connection);

    let restored = store
        .update_memory(
            predecessor.id.clone(),
            MemoryPatch {
                restore: Some(true),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(restored.status, "active");
    assert_eq!(restored.valid_to_ms, None);
    assert_eq!(restored.superseded_by, None);
    let replaced = store.memory_item(successor.id).await.unwrap().unwrap();
    assert_eq!(replaced.status, "superseded");
    assert_eq!(
        replaced.superseded_by.as_deref(),
        Some(predecessor.id.as_str())
    );
}

#[tokio::test]
async fn memory_lifecycle_cold_pass_marks_project_level_one_and_supports_warming() {
    let (_directory, store) = test_store().await;
    let bot = store
        .create_bot(Some("Lifecycle agent".into()))
        .await
        .unwrap();
    let folder_id = bot.folder_id.clone();
    let connection = Connection::open(store.path()).unwrap();
    let agent_id: String = connection
        .query_row("SELECT id FROM agents WHERE bot_id=?1", [&bot.id], |row| {
            row.get(0)
        })
        .unwrap();
    connection
        .execute(
            "INSERT INTO memory_episodes(id,agent_id,scope,folder_id,conversation_id,group_id,title,summary,source,started_at_ms,ended_at_ms,through_message_id,created_at_ms) VALUES('old-episode',?1,'project',?2,NULL,NULL,'Old episode','An old agent episode.','chat',1,1,NULL,1)",
            params![agent_id, folder_id],
        )
        .unwrap();
    for (id, scope, folder_id, level) in [
        ("global-level-one", "global", None, 1),
        ("global-level-two", "global", None, 2),
        ("project-level-one", "project", Some(folder_id.as_str()), 1),
        ("project-level-two", "project", Some(folder_id.as_str()), 2),
    ] {
        connection
            .execute(
                "INSERT INTO memory_summary_nodes(id,agent_id,scope,folder_id,parent_id,level,title,summary,through_message_id,version,updated_at_ms) VALUES(?1,?2,?3,?4,NULL,?5,'Old summary','An old agent summary.',NULL,1,1)",
                params![id, agent_id, scope, folder_id, level],
            )
            .unwrap();
    }
    drop(connection);

    let now = 40_000_000_000_i64;
    let outcome = store.mark_cold_candidates(now, 500).await.unwrap();
    assert_eq!(outcome.cold_marked, 3);
    assert_eq!(
        store
            .memory_health("global".into(), None)
            .await
            .unwrap()
            .cold_items,
        1
    );
    assert_eq!(
        store
            .memory_health("project".into(), Some(folder_id.clone()))
            .await
            .unwrap()
            .cold_items,
        2,
        "project health includes its cold episode and level-one summary only"
    );
    let connection = Connection::open(store.path()).unwrap();
    for (id, expected) in [
        ("old-episode", Some(now)),
        ("global-level-one", Some(now)),
        ("global-level-two", None),
        ("project-level-one", Some(now)),
        ("project-level-two", None),
    ] {
        let cold_at_ms: Option<i64> = connection
            .query_row(
                "SELECT cold_at_ms FROM memory_episodes WHERE id=?1 UNION ALL SELECT cold_at_ms FROM memory_summary_nodes WHERE id=?1",
                [id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(cold_at_ms, expected, "unexpected cold state for {id}");
    }

    store.rebuild_memory_unified_index().await.unwrap();
    let policy = MemoryAwarenessPolicy {
        subject: MemorySubject::Agent {
            agent_id: agent_id.clone(),
        },
        folder_id: Some(folder_id.clone()),
        inherit_global: false,
        memory_enabled: true,
        incognito: false,
        paused: false,
    };
    for (query, object_type, expected_id) in [
        ("Old episode", "episode", "episode:old-episode"),
        ("Old summary", "summary", "summary:project-level-one"),
    ] {
        let page = store
            .memory_unified_search(
                policy.clone(),
                MemoryUnifiedFilter {
                    query: Some(query.into()),
                    object_type: Some(object_type.into()),
                    kind: None,
                    status: Some("cold".into()),
                    topic: None,
                    since_ms: None,
                    limit: 10,
                    cursor: None,
                },
            )
            .await
            .unwrap();
        let item = page
            .items
            .iter()
            .find(|item| item.id == expected_id)
            .unwrap();
        assert!(item.cold);
        assert_eq!(item.cold_at_ms, Some(now));
    }

    for (id, expected_at) in [
        ("episode:old-episode", Some(now)),
        ("summary:project-level-one", Some(now)),
        ("summary:project-level-two", None),
    ] {
        let record = store
            .memory_unified_open(policy.clone(), id.into())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(record.cold_at_ms(), expected_at);
        assert_eq!(record.cold(), expected_at.is_some());
    }

    for id in ["episode:old-episode", "summary:project-level-one"] {
        let warmed = store
            .set_memory_cold_state(id.into(), false)
            .await
            .unwrap()
            .unwrap();
        assert!(!warmed.cold(), "owner warm path failed for {id}");
    }
}

#[tokio::test]
async fn memory_lifecycle_cold_exact_search_and_retrieval_are_separated() {
    let (_directory, store) = test_store().await;
    let memory = store
        .create_memory(input("Acme", "fact", false, "normal", vec!["Acme".into()]))
        .await
        .unwrap();
    store
        .update_memory(
            memory.id.clone(),
            MemoryPatch {
                cold: Some(true),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert!(
        store
            .retrieve_memories(None, "Acme".into(), 10)
            .await
            .unwrap()
            .is_empty()
    );
    let policy = MemoryAwarenessPolicy {
        subject: MemorySubject::Chat,
        folder_id: None,
        inherit_global: false,
        memory_enabled: true,
        incognito: false,
        paused: false,
    };
    let exact = store
        .memory_cold_exact_match(policy.clone(), "  ACME  ".into())
        .await
        .unwrap()
        .unwrap();
    match exact {
        MemoryUnifiedRecord::Fact(item) => {
            assert_eq!(item.id, memory.id);
            assert!(item.cold);
        }
        _ => panic!("expected exact cold fact"),
    }
    let opened = store
        .memory_unified_open(policy.clone(), format!("mem:{}", memory.id))
        .await
        .unwrap()
        .unwrap();
    assert!(opened.cold());
    assert!(opened.cold_at_ms().is_some());
    let page = store
        .memory_unified_search(
            policy,
            MemoryUnifiedFilter {
                query: Some("Acme".into()),
                object_type: Some("fact".into()),
                kind: None,
                status: Some("cold".into()),
                topic: None,
                since_ms: None,
                limit: 10,
                cursor: None,
            },
        )
        .await
        .unwrap();
    assert_eq!(page.items.len(), 1);
    assert!(page.items[0].cold);
    assert!(page.items[0].cold_at_ms.is_some());
    let warmed = store
        .set_memory_cold_state(format!("mem:{}", memory.id), false)
        .await
        .unwrap()
        .unwrap();
    assert!(!warmed.cold());
    assert_eq!(MEMORY_RETRIEVAL_VERSION, 4);
}

#[tokio::test]
async fn memory_lifecycle_cold_prompt_match_uses_normalized_title_and_entities() {
    let (_directory, store) = test_store().await;
    let memory = store
        .create_memory(input(
            "Acme Platform",
            "fact",
            false,
            "normal",
            vec!["Northstar Migration".into()],
        ))
        .await
        .unwrap();
    store
        .update_memory(
            memory.id.clone(),
            MemoryPatch {
                cold: Some(true),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let policy = MemoryAwarenessPolicy {
        subject: MemorySubject::Chat,
        folder_id: None,
        inherit_global: false,
        memory_enabled: true,
        incognito: false,
        paused: false,
    };

    let title_match = store
        .memory_cold_exact_prompt_match(
            policy.clone(),
            "Please review ACME   PLATFORM today".into(),
        )
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(title_match, MemoryUnifiedRecord::Fact(item) if item.id == memory.id));
    let entity_match = store
        .memory_cold_exact_prompt_match(
            policy.clone(),
            "We need the northstar migration notes".into(),
        )
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(entity_match, MemoryUnifiedRecord::Fact(item) if item.id == memory.id));
    assert!(
        store
            .memory_cold_exact_prompt_match(policy, "A topic about API only".into())
            .await
            .unwrap()
            .is_none()
    );
}
#[tokio::test]
async fn memory_lifecycle_health_matches_direct_sql_reconciliation() {
    let (_directory, store) = test_store().await;
    let active = store
        .create_memory(input("Active", "fact", false, "normal", Vec::new()))
        .await
        .unwrap();
    let pinned = store
        .create_memory(input("Pinned", "fact", true, "normal", Vec::new()))
        .await
        .unwrap();
    let profile = store
        .create_memory(input("Profile", "profile", false, "normal", Vec::new()))
        .await
        .unwrap();
    let edited = store
        .create_memory(input("Edited", "fact", false, "normal", Vec::new()))
        .await
        .unwrap();
    store
        .update_memory(
            edited.id.clone(),
            MemoryPatch {
                content: Some("Owner-edited health fixture.".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let cold = store
        .create_memory(input("Cold", "fact", false, "normal", Vec::new()))
        .await
        .unwrap();
    let predecessor = store
        .create_memory(input("Superseded", "fact", false, "normal", Vec::new()))
        .await
        .unwrap();
    let successor = store
        .create_memory(input("Successor", "fact", false, "normal", Vec::new()))
        .await
        .unwrap();
    let quarantined = store
        .create_memory(input("Quarantined", "fact", false, "normal", Vec::new()))
        .await
        .unwrap();
    let bot = store
        .create_bot(Some("Health fixture".into()))
        .await
        .unwrap();
    let folder_id = bot.folder_id.clone();
    let mut project_input = input("Project health fact", "fact", false, "normal", Vec::new());
    project_input.scope = "project".into();
    project_input.folder_id = Some(folder_id.clone());
    store.create_memory(project_input).await.unwrap();
    let connection = Connection::open(store.path()).unwrap();
    let agent_id: String = connection
        .query_row("SELECT id FROM agents WHERE bot_id=?1", [&bot.id], |row| {
            row.get(0)
        })
        .unwrap();
    for (item, updated_at_ms, last_cited_at_ms) in [
        (&active, 10_i64, None),
        (&pinned, 20, None),
        (&profile, 30, None),
        (&edited, 40, None),
        (&cold, 50, Some(45_i64)),
        (&predecessor, 5, None),
        (&successor, 60, None),
        (&quarantined, 1, None),
    ] {
        connection
            .execute(
                "UPDATE memories SET updated_at_ms=?2,last_cited_at_ms=?3 WHERE id=?1",
                params![item.id, updated_at_ms, last_cited_at_ms],
            )
            .unwrap();
    }
    connection
        .execute("UPDATE memories SET cold_at_ms=500 WHERE id=?1", [&cold.id])
        .unwrap();
    connection
        .execute(
            "UPDATE memories SET status='superseded',valid_to_ms=5,superseded_by=?2 WHERE id=?1",
            params![predecessor.id, successor.id],
        )
        .unwrap();
    connection
        .execute(
            "UPDATE memories SET status='quarantined' WHERE id=?1",
            [&quarantined.id],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO memory_episodes(id,agent_id,scope,folder_id,conversation_id,group_id,title,summary,source,started_at_ms,ended_at_ms,through_message_id,created_at_ms,cold_at_ms) VALUES('health-episode',?1,'global',NULL,NULL,NULL,'Health episode','Health episode summary.','chat',4,8,NULL,4,1)",
            [&agent_id],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO memory_summary_nodes(id,agent_id,scope,folder_id,parent_id,level,title,summary,through_message_id,version,updated_at_ms,cold_at_ms) VALUES('health-summary',?1,'global',NULL,NULL,1,'Health summary','Health summary text.',NULL,1,6,1)",
            [&agent_id],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO memory_episodes(id,agent_id,scope,folder_id,conversation_id,group_id,title,summary,source,started_at_ms,ended_at_ms,through_message_id,created_at_ms) VALUES('health-project-episode',?1,'project',?2,NULL,NULL,'Project health episode','Project health episode summary.','chat',4,8,NULL,4)",
            params![agent_id, folder_id],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO memory_summary_nodes(id,agent_id,scope,folder_id,parent_id,level,title,summary,through_message_id,version,updated_at_ms) VALUES('health-project-summary',?1,'project',?2,NULL,1,'Project health summary','Project health summary text.',NULL,1,6)",
            params![agent_id, folder_id],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO memory_maintenance_runs(id,kind,scope_key,folder_id,started_at_ms,finished_at_ms,scanned,changed,cold_marked,warmed,error,created_at_ms) VALUES('health-project-run','cold',?1,?2,300,301,2,2,1,0,NULL,301)",
            params![format!("project:{folder_id}"), folder_id],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO memory_maintenance_runs(id,kind,scope_key,folder_id,started_at_ms,finished_at_ms,scanned,changed,cold_marked,warmed,error,created_at_ms) VALUES('health-unfiltered-run','cold',NULL,NULL,400,401,99,99,99,0,NULL,401)",
            [],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO memory_maintenance_runs(id,kind,scope_key,folder_id,started_at_ms,finished_at_ms,scanned,changed,cold_marked,warmed,error,created_at_ms) VALUES('health-old-run','cold','global',NULL,100,101,1,1,1,0,NULL,101)",
            [],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO memory_maintenance_runs(id,kind,scope_key,folder_id,started_at_ms,finished_at_ms,scanned,changed,cold_marked,warmed,error,created_at_ms) VALUES('health-latest-run','cold','global',NULL,200,201,8,3,2,1,'fixture error',201)",
            [],
        )
        .unwrap();

    let facts = connection
        .query_row(
            "SELECT count(*),COALESCE(sum(status='active'),0),COALESCE(sum(status='active' AND cold_at_ms IS NOT NULL),0),COALESCE(sum(status='superseded'),0),COALESCE(sum(status='quarantined'),0),COALESCE(sum(pinned=1),0),COALESCE(sum(kind='profile'),0),COALESCE(sum(user_edited=1),0),min(CASE WHEN status='active' THEN COALESCE(last_cited_at_ms,updated_at_ms) END) FROM memories WHERE scope='global' AND folder_id IS NULL",
            [],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, i64>(4)?,
                    row.get::<_, i64>(5)?,
                    row.get::<_, i64>(6)?,
                    row.get::<_, i64>(7)?,
                    row.get::<_, Option<i64>>(8)?,
                ))
            },
        )
        .unwrap();
    let episode = connection
        .query_row(
            "SELECT count(*),COALESCE(sum(cold_at_ms IS NOT NULL),0),min(ended_at_ms) FROM memory_episodes WHERE scope='global' AND folder_id IS NULL",
            [],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?, row.get::<_, Option<i64>>(2)?)),
        )
        .unwrap();
    let summary = connection
        .query_row(
            "SELECT count(*),COALESCE(sum(cold_at_ms IS NOT NULL),0),min(updated_at_ms) FROM memory_summary_nodes WHERE scope='global' AND folder_id IS NULL",
            [],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?, row.get::<_, Option<i64>>(2)?)),
        )
        .unwrap();
    let dirty_scopes: i64 = connection
        .query_row(
            "SELECT count(*) FROM memory_awareness_state WHERE scope_key='global' AND facets_dirty=1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let direct_run = connection
        .query_row(
            "SELECT id,kind,finished_at_ms,scanned,changed,cold_marked,warmed,error FROM memory_maintenance_runs WHERE scope_key='global' AND folder_id IS NULL ORDER BY started_at_ms DESC,id LIMIT 1",
            [],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<i64>>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, i64>(4)?,
                    row.get::<_, i64>(5)?,
                    row.get::<_, i64>(6)?,
                    row.get::<_, Option<String>>(7)?,
                ))
            },
        )
        .unwrap();
    drop(connection);

    let health = store.memory_health("global".into(), None).await.unwrap();
    assert_eq!(health.artifact_counts.facts, facts.0);
    assert_eq!(health.artifact_counts.episodes, episode.0);
    assert_eq!(health.artifact_counts.summaries, summary.0);
    assert_eq!(health.status_counts.active, facts.1 + episode.0 + summary.0);
    assert_eq!(health.status_counts.cold, facts.2 + episode.1 + summary.1);
    assert_eq!(health.status_counts.superseded, facts.3);
    assert_eq!(health.status_counts.quarantined, facts.4);
    assert_eq!(health.protected_counts.pinned, facts.5);
    assert_eq!(health.protected_counts.profile, facts.6);
    assert_eq!(health.protected_counts.user_edited, facts.7);
    assert_eq!(
        health.oldest_active_at_ms,
        [facts.8, episode.2, summary.2].into_iter().flatten().min()
    );
    assert_eq!(health.dirty_awareness_scopes, dirty_scopes);
    let run = health.last_maintenance.unwrap();
    assert_eq!(run.id, direct_run.0);
    assert_eq!(run.kind, direct_run.1);
    assert_eq!(run.finished_at_ms, direct_run.2);
    assert_eq!(run.scanned, direct_run.3);
    assert_eq!(run.changed, direct_run.4);
    assert_eq!(run.cold_marked, direct_run.5);
    assert_eq!(run.warmed, direct_run.6);
    assert_eq!(run.error, direct_run.7);

    let project_health = store
        .memory_health("project".into(), Some(folder_id.clone()))
        .await
        .unwrap();
    assert_eq!(project_health.artifact_counts.facts, 1);
    assert_eq!(project_health.artifact_counts.episodes, 1);
    assert_eq!(project_health.artifact_counts.summaries, 1);
    assert_eq!(project_health.status_counts.active, 3);
    assert_eq!(project_health.status_counts.cold, 0);
    assert_eq!(
        project_health.last_maintenance.unwrap().id,
        "health-project-run",
        "the project response ignores newer unfiltered and global maintenance rows"
    );
}

#[tokio::test]
async fn memory_lifecycle_rebuilds_both_indexes_idempotently_and_rolls_back() {
    let (_directory, store) = test_store().await;
    let memory = store
        .create_memory(input(
            "Rollback candidate",
            "fact",
            false,
            "normal",
            Vec::new(),
        ))
        .await
        .unwrap();
    let connection = Connection::open(store.path()).unwrap();
    connection.execute("DELETE FROM memory_fts", []).unwrap();
    connection.execute("DELETE FROM memory_fts_v5", []).unwrap();
    drop(connection);

    store.rebuild_memory_index().await.unwrap();
    store.rebuild_memory_index().await.unwrap();
    let connection = Connection::open(store.path()).unwrap();
    for table in ["memory_fts", "memory_fts_v5"] {
        let count: i64 = connection
            .query_row(
                &format!("SELECT count(*) FROM {table} WHERE memory_id=?1"),
                [&memory.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 1, "repeated rebuild duplicated {table}");
    }
    drop(connection);

    // Mirror the previous v5 contents in a constrained stand-in table so the
    // v5 insert fails after v4 has already been rebuilt inside the transaction.
    let connection = Connection::open(store.path()).unwrap();
    connection
        .execute_batch("CREATE TEMP TABLE memory_fts_v5_before AS SELECT memory_id,scope_token,title,content,retrieval_keys,entities FROM memory_fts_v5; DROP TABLE memory_fts_v5; CREATE TABLE memory_fts_v5(memory_id TEXT,scope_token TEXT,title TEXT,content TEXT,retrieval_keys TEXT,entities TEXT,CHECK(title!='Rollback candidate')); PRAGMA ignore_check_constraints=ON; INSERT INTO memory_fts_v5 SELECT memory_id,scope_token,title,content,retrieval_keys,entities FROM memory_fts_v5_before; PRAGMA ignore_check_constraints=OFF; DROP TABLE memory_fts_v5_before;")
        .unwrap();
    drop(connection);

    assert!(store.rebuild_memory_index().await.is_err());
    let connection = Connection::open(store.path()).unwrap();
    let v4_count: i64 = connection
        .query_row(
            "SELECT count(*) FROM memory_fts WHERE memory_id=?1",
            [&memory.id],
            |row| row.get(0),
        )
        .unwrap();
    let (v5_count, v5_title): (i64, String) = connection
        .query_row(
            "SELECT count(*),min(title) FROM memory_fts_v5 WHERE memory_id=?1",
            [&memory.id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(
        v4_count, 1,
        "v4 rebuild was rolled back to its previous index"
    );
    assert_eq!((v5_count, v5_title.as_str()), (1, "Rollback candidate"));
}

#[tokio::test]
async fn memory_lifecycle_awareness_overflow_marks_cap_staleness_and_keeps_counts_and_cursors_exact()
 {
    let (_directory, store) = test_store().await;
    let chat_policy = || MemoryAwarenessPolicy {
        subject: MemorySubject::Chat,
        folder_id: None,
        inherit_global: false,
        memory_enabled: true,
        incognito: false,
        paused: false,
    };
    let connection = Connection::open(store.path()).unwrap();
    // Insert the >10,000-row fixture without per-row trigger cost, then
    // restore the triggers and populate the derived fact counts they keep.
    let triggers: Vec<(String, String)> = connection
        .prepare(
            "SELECT name,sql FROM sqlite_master WHERE type='trigger' AND sql IS NOT NULL AND (tbl_name='memories' OR name LIKE 'awareness_%')",
        )
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    for (name, _) in &triggers {
        connection
            .execute_batch(&format!(
                "DROP TRIGGER IF EXISTS \"{}\"",
                name.replace('"', "\"\"")
            ))
            .unwrap();
    }
    connection
        .execute_batch(
            "WITH RECURSIVE seq(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM seq WHERE x<10001)
             INSERT INTO memories(id,scope,folder_id,kind,title,content,valid_from_ms,created_at_ms,updated_at_ms)
             SELECT 'bulk-'||printf('%05d',x),'global',NULL,'fact','Bulk fact '||x,'Bulk payload '||x,x,x,x FROM seq;
             INSERT OR REPLACE INTO memory_awareness_scopes(scope_key,folder_id,artifact,status,item_count,latest_at_ms,updated_at_ms)
             SELECT 'global',NULL,'fact','active',count(*),max(updated_at_ms),max(updated_at_ms) FROM memories WHERE scope='global' AND status='active';
             INSERT INTO memory_awareness_state(scope_key,folder_id,facets_dirty,rebuilt_at_ms,updated_at_ms)
             VALUES('global',NULL,1,NULL,0)
             ON CONFLICT(scope_key) DO UPDATE SET facets_dirty=1,rebuilt_at_ms=NULL,updated_at_ms=excluded.updated_at_ms;",
        )
        .unwrap();
    for (_, sql) in &triggers {
        connection.execute_batch(sql).unwrap();
    }
    drop(connection);

    let pending = store
        .memory_awareness_snapshot(chat_policy(), Vec::new(), None)
        .await
        .unwrap()
        .unwrap();
    assert!(pending.stale);
    assert_eq!(pending.stale_reason.as_deref(), Some("reconcile_pending"));
    assert_eq!(pending.total_items, 10_001);
    assert_eq!(
        pending
            .totals
            .iter()
            .find(|row| row.artifact == "fact" && row.status == "active")
            .map(|row| row.item_count),
        Some(10_001)
    );

    assert!(
        !store
            .reconcile_effective_memory_awareness(chat_policy())
            .await
            .unwrap(),
        "the 10,000-row reconciliation cap stays in force"
    );
    let overflow = store
        .memory_awareness_snapshot(chat_policy(), Vec::new(), None)
        .await
        .unwrap()
        .unwrap();
    assert!(overflow.stale);
    assert_eq!(
        overflow.stale_reason.as_deref(),
        Some("reconcile_cap_exceeded")
    );
    assert_eq!(overflow.total_items, 10_001);
    assert_eq!(overflow.upper_bounds.len(), 1);
    assert_eq!(overflow.upper_bounds[0].updated_at_ms, 10_001);
    assert_eq!(overflow.upper_bounds[0].id, "bulk-10001");

    let owner = MemoryAwarenessCursorOwner {
        owner_kind: "conversation".into(),
        owner_id: "overflow-owner".into(),
    };
    let advanced = store
        .memory_awareness_snapshot_and_advance(chat_policy(), Vec::new(), owner.clone())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        advanced.stale_reason.as_deref(),
        Some("reconcile_cap_exceeded")
    );
    let cursor_read = store
        .memory_awareness_snapshot(chat_policy(), Vec::new(), Some(owner))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        cursor_read.stale_reason.as_deref(),
        Some("reconcile_cap_exceeded")
    );
    assert_eq!(cursor_read.changes_since_cursor, Some(0));

    // A separate project scope is isolated from the global overflow marker.
    let folder = store.create_folder("Bounded scope".into()).await.unwrap();
    let mut project_input = input("Project bounded fact", "fact", false, "normal", Vec::new());
    project_input.scope = "project".into();
    project_input.folder_id = Some(folder.id.clone());
    store.create_memory(project_input).await.unwrap();
    let project_policy = MemoryAwarenessPolicy {
        subject: MemorySubject::Chat,
        folder_id: Some(folder.id.clone()),
        inherit_global: false,
        memory_enabled: true,
        incognito: false,
        paused: false,
    };
    let project_pending = store
        .memory_awareness_snapshot(project_policy.clone(), Vec::new(), None)
        .await
        .unwrap()
        .unwrap();
    assert!(project_pending.stale);
    assert_eq!(
        project_pending.stale_reason.as_deref(),
        Some("reconcile_pending")
    );
    assert_eq!(project_pending.total_items, 1);
    assert!(
        store
            .reconcile_effective_memory_awareness(project_policy.clone())
            .await
            .unwrap()
    );
    let project_current = store
        .memory_awareness_snapshot(project_policy, Vec::new(), None)
        .await
        .unwrap()
        .unwrap();
    assert!(!project_current.stale);
    assert_eq!(project_current.stale_reason, None);
    assert_eq!(
        project_current.scope_keys,
        vec![format!("project:{}", folder.id)]
    );
    assert_eq!(project_current.total_items, 1);
    let global_still = store
        .memory_awareness_snapshot(chat_policy(), Vec::new(), None)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        global_still.stale_reason.as_deref(),
        Some("reconcile_cap_exceeded")
    );
    assert_eq!(global_still.total_items, 10_001);
}
