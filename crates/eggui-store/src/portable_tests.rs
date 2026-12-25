use super::*;
use tempfile::tempdir;

struct Fixture {
    store: Store,
    bundle: ExportBundle,
    bot_id: String,
    root_id: String,
    lead_id: String,
    child_id: String,
    item_id: String,
}

async fn fixture() -> Fixture {
    let directory = tempdir().unwrap();
    let store = Store::open(directory.path().join("portable.sqlite"))
        .await
        .unwrap();
    let bot = store
        .create_bot(Some("Portable root".into()))
        .await
        .unwrap();
    let bot_id = bot.id.clone();
    let root_id: String = store
        .call({
            let bot_id = bot_id.clone();
            move |c| {
                c.query_row(
                    "SELECT a.id FROM agents a WHERE a.bot_id=?1",
                    [bot_id],
                    |r| r.get(0),
                )
                .map_err(Into::into)
            }
        })
        .await
        .unwrap();
    let lead_id = Uuid::new_v4().to_string();
    let child_id = Uuid::new_v4().to_string();
    let lead_folder_id = Uuid::new_v4().to_string();
    let group_id = Uuid::new_v4().to_string();
    let item_id = Uuid::new_v4().to_string();
    let episode_id = Uuid::new_v4().to_string();
    let node_id = Uuid::new_v4().to_string();
    let now = 1_800_000_000_000_i64;
    store.call({
        let root_id=root_id.clone(); let lead_id=lead_id.clone(); let child_id=child_id.clone();
        let lead_folder_id=lead_folder_id.clone(); let group_id=group_id.clone(); let item_id=item_id.clone();
        let episode_id=episode_id.clone(); let node_id=node_id.clone();
        move |c| {
            c.execute("UPDATE agents SET slot_budget=2 WHERE id=?1",[&root_id])?;
            c.execute("INSERT INTO folders(id,name,created_at_ms,memory_mode) VALUES(?1,'Portable lead memory',?2,'project_only')",params![lead_folder_id,now])?;
            c.execute("INSERT INTO agents(id,bot_id,kind,parent_agent_id,depth,lifetime,state,name,instructions,conversation_id,folder_id,workspace_id,model_connection_id,model_id,slot_budget,daily_token_budget,created_at_ms,updated_at_ms) VALUES(?1,NULL,'lead',?2,1,'persistent','active','Portable lead',NULL,NULL,?3,NULL,NULL,NULL,1,1000,?4,?4)",params![lead_id,root_id,lead_folder_id,now])?;
            c.execute("INSERT INTO agents(id,bot_id,kind,parent_agent_id,depth,lifetime,state,name,instructions,conversation_id,folder_id,workspace_id,model_connection_id,model_id,slot_budget,daily_token_budget,created_at_ms,updated_at_ms) VALUES(?1,NULL,'subagent',?2,2,'ephemeral','active','Portable child',NULL,NULL,NULL,NULL,NULL,NULL,0,500,?3,?3)",params![child_id,lead_id,now])?;
            c.execute("UPDATE agents SET workspace_mode='own' WHERE id=?1",[&child_id])?;
            c.execute("UPDATE agents SET tools_mode='inherit' WHERE id=?1",[&lead_id])?;
            c.execute("INSERT INTO task_groups(id,lead_agent_id,parent_group_id,title,goal,state,priority,budget_tokens,spent_tokens,deadline_ms,created_at_ms,updated_at_ms) VALUES(?1,?2,NULL,'Portable group','Preserve durable work','active',3,500,25,NULL,?3,?3)",params![group_id,lead_id,now])?;
            c.execute("INSERT INTO task_items(id,group_id,parent_item_id,title,goal,acceptance,state,assignee_agent_id,budget_tokens,spent_tokens,result_json,verification,verified_by_agent_id,attempts,created_at_ms,updated_at_ms,verified_at_ms,waived_by_owner) VALUES(?1,?2,NULL,'Portable item','Keep result','Verified result survives','done',?3,200,20,'{\"result\":\"kept\"}','verified',?3,1,?4,?4,?4,0)",params![item_id,group_id,lead_id,now])?;
            c.execute("INSERT INTO task_events(id,group_id,item_id,agent_id,kind,body,run_id,created_at_ms) VALUES(?1,?2,?3,?4,'completed','Result was verified',NULL,?5)",params![Uuid::new_v4().to_string(),group_id,item_id,lead_id,now])?;
            c.execute("INSERT INTO agent_messages(id,from_agent_id,to_agent_id,group_id,item_id,kind,body,status,created_at_ms) VALUES(?1,?2,?3,?4,?5,'question','Question awaiting an answer','open',?6)",params![Uuid::new_v4().to_string(),lead_id,child_id,group_id,item_id,now])?;
            c.execute("INSERT INTO agent_notes(id,author_agent_id,subject_agent_id,body,tags,created_at_ms,updated_at_ms) VALUES(?1,?2,?3,'Persistent note','portable',?4,?4)",params![Uuid::new_v4().to_string(),lead_id,child_id,now])?;
            c.execute("INSERT INTO blackboard_entries(id,group_id,author_agent_id,kind,title,body,tags,status,created_at_ms,updated_at_ms) VALUES(?1,?2,?3,'finding','Evidence','Portable evidence','archive','open',?4,?4)",params![Uuid::new_v4().to_string(),group_id,lead_id,now])?;
            c.execute("INSERT INTO memory_episodes(id,agent_id,scope,folder_id,group_id,title,summary,source,started_at_ms,ended_at_ms,created_at_ms) VALUES(?1,?2,'project',?3,?4,'Episode','A durable episode','task',?5,?5,?5)",params![episode_id,lead_id,lead_folder_id,group_id,now])?;
            c.execute("INSERT INTO memory_summary_nodes(id,agent_id,scope,folder_id,level,title,summary,version,updated_at_ms) VALUES(?1,?2,'project',?3,1,'Summary','Durable summary',1,?4)",params![node_id,lead_id,lead_folder_id,now])?;
            Ok(())
        }
    }).await.unwrap();
    let memory = store
        .create_memory(NewMemory {
            scope: "project".into(),
            folder_id: Some(lead_folder_id),
            kind: "fact".into(),
            title: "Quarantined".into(),
            content: "Untrusted evidence".into(),
            retrieval_keys: None,
            confidence: None,
            importance: None,
            sensitivity: None,
            pinned: None,
            origin: None,
            entities: Vec::new(),
            source_conversation_id: None,
            source_message_id: None,
            source_run_id: None,
            source_label: None,
            source_excerpt: None,
            evidence_role: None,
        })
        .await
        .unwrap();
    store
        .call(move |c| {
            c.execute(
                "UPDATE memories SET origin='autonomous',status='quarantined' WHERE id=?1",
                [memory.id],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    let bundle = store.export_bundle().await.unwrap();
    Fixture {
        store,
        bundle,
        bot_id,
        root_id,
        lead_id,
        child_id,
        item_id,
    }
}

#[tokio::test]
async fn portable_round_trip_keeps_durable_sections_but_restores_agents_inert() {
    let f = fixture().await;
    assert_eq!(f.bundle.format_version, 10);
    let value = serde_json::to_value(&f.bundle).unwrap();
    let data = value["data"].as_object().unwrap();
    for local_only in [
        "agent_grants",
        "agent_usage_calls",
        "agent_wakes",
        "agent_access_audit",
        "bot_mcp_approvals",
        "memory_embeddings",
        "pending_questions",
        "live_run_state",
    ] {
        assert!(
            data.get(local_only).is_none(),
            "unexpected portable security/runtime section: {local_only}"
        );
    }
    assert!(f.bundle.data.bots.iter().any(|b| b.id == f.bot_id));
    assert!(f.bundle.data.agents.iter().any(|a| a.id == f.root_id));
    assert_eq!(
        f.bundle
            .data
            .agents
            .iter()
            .find(|agent| agent.id == f.lead_id)
            .unwrap()
            .tools_mode,
        "inherit"
    );
    assert_eq!(
        f.bundle
            .data
            .agents
            .iter()
            .find(|agent| agent.id == f.child_id)
            .unwrap()
            .tools_mode,
        "restricted"
    );
    assert_eq!(
        f.bundle
            .data
            .agents
            .iter()
            .find(|agent| agent.id == f.child_id)
            .unwrap()
            .workspace_mode,
        "own"
    );
    assert_eq!(f.bundle.data.task_groups.len(), 1);
    assert_eq!(
        f.bundle.data.task_items[0].result_json.as_deref(),
        Some("{\"result\":\"kept\"}")
    );
    assert_eq!(f.bundle.data.episodes.len(), 1);
    assert_eq!(f.bundle.data.summary_nodes.len(), 1);

    let destination_dir = tempdir().unwrap();
    let destination = Store::open(destination_dir.path().join("restored.sqlite"))
        .await
        .unwrap();
    let preview = destination
        .import_bundle(f.bundle.clone(), ImportMode::Merge, false)
        .await
        .unwrap();
    assert_eq!(
        (
            preview.bots,
            preview.agents,
            preview.leads,
            preview.subagents
        ),
        (1, 3, 1, 1)
    );
    assert_eq!(
        (
            preview.task_groups,
            preview.task_items,
            preview.agent_messages,
            preview.agent_notes,
            preview.blackboard_entries
        ),
        (1, 1, 1, 1, 1)
    );
    assert_eq!(preview.archived_ephemeral, 1);
    assert_eq!(preview.archived_overflow, 0);
    let imported_workspace: (String, Option<String>) = destination
        .call({
            let child = f.child_id.clone();
            move |c| {
                c.query_row(
                    "SELECT workspace_mode,workspace_id FROM agents WHERE id=?1",
                    [child],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .map_err(Into::into)
            }
        })
        .await
        .unwrap();
    assert_eq!(imported_workspace, ("own".into(), None));
    let states: (String, String, String) = destination
        .call({
            let bot = f.bot_id.clone();
            let lead = f.lead_id.clone();
            let child = f.child_id.clone();
            move |c| {
                Ok((
                    c.query_row("SELECT state FROM agents WHERE bot_id=?1", [bot], |r| {
                        r.get(0)
                    })?,
                    c.query_row("SELECT state FROM agents WHERE id=?1", [lead], |r| r.get(0))?,
                    c.query_row("SELECT state FROM agents WHERE id=?1", [child], |r| {
                        r.get(0)
                    })?,
                ))
            }
        })
        .await
        .unwrap();
    assert_eq!(
        states,
        ("paused".into(), "paused".into(), "archived".into())
    );
    let question: (String, String) = destination
        .call(move |c| {
            c.query_row(
                "SELECT status,body FROM agent_messages WHERE kind='question'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(Into::into)
        })
        .await
        .unwrap();
    assert_eq!(question.0, "closed");
    assert!(question.1.contains("closed during restore"));
    let restored_item: (String, String) = destination
        .call({
            let item = f.item_id.clone();
            move |c| {
                c.query_row(
                    "SELECT state,result_json FROM task_items WHERE id=?1",
                    [item],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .map_err(Into::into)
            }
        })
        .await
        .unwrap();
    assert_eq!(restored_item.0, "done");
    assert_eq!(restored_item.1, "{\"result\":\"kept\"}");
    let restored_modes: (String, String, String) = destination
        .call({
            let root = f.root_id.clone();
            let lead = f.lead_id.clone();
            let child = f.child_id.clone();
            move |c| {
                Ok((
                    c.query_row("SELECT tools_mode FROM agents WHERE id=?1", [root], |r| {
                        r.get(0)
                    })?,
                    c.query_row("SELECT tools_mode FROM agents WHERE id=?1", [lead], |r| {
                        r.get(0)
                    })?,
                    c.query_row("SELECT tools_mode FROM agents WHERE id=?1", [child], |r| {
                        r.get(0)
                    })?,
                ))
            }
        })
        .await
        .unwrap();
    assert_eq!(
        restored_modes,
        ("restricted".into(), "inherit".into(), "restricted".into())
    );
    let memory: (String, String) = destination
        .call(move |c| {
            c.query_row(
                "SELECT origin,status FROM memories WHERE title='Quarantined'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(Into::into)
        })
        .await
        .unwrap();
    assert_eq!(memory, ("autonomous".into(), "quarantined".into()));
    let restored_export = destination.export_bundle().await.unwrap();
    assert_eq!(restored_export.format_version, 10);
    assert_eq!(restored_export.data.episodes.len(), 1);
    assert_eq!(restored_export.data.summary_nodes.len(), 1);
    assert_eq!(restored_export.data.agent_notes.len(), 1);
}

#[tokio::test]
async fn replace_keeps_unmentioned_local_bot_and_archives_slot_overflow() {
    let f = fixture().await;
    let directory = tempdir().unwrap();
    let destination = Store::open(directory.path().join("replace.sqlite"))
        .await
        .unwrap();
    let local = destination
        .create_bot(Some("Local root stays".into()))
        .await
        .unwrap();
    let preview = destination
        .import_bundle(f.bundle.clone(), ImportMode::Replace, false)
        .await
        .unwrap();
    let local_exists: bool = destination
        .call({
            let id = local.id.clone();
            move |c| {
                c.query_row("SELECT EXISTS(SELECT 1 FROM bots WHERE id=?1)", [id], |r| {
                    r.get(0)
                })
                .map_err(Into::into)
            }
        })
        .await
        .unwrap();
    assert!(local_exists, "replace must keep local root bots");
    assert_eq!(preview.archived_ephemeral, 1);

    let mut overflow = f.bundle.clone();
    let root = overflow
        .data
        .agents
        .iter_mut()
        .find(|a| a.kind == "main")
        .unwrap();
    root.slot_budget = 0;
    overflow.sha256 = checksum(&overflow.data).unwrap();
    let another = tempdir().unwrap();
    let target = Store::open(another.path().join("overflow.sqlite"))
        .await
        .unwrap();
    let overflow_preview = target
        .import_bundle(overflow, ImportMode::Merge, false)
        .await
        .unwrap();
    assert_eq!(overflow_preview.archived_overflow, 1);
    let lead_state: String = target
        .call({
            let lead = f.lead_id.clone();
            move |c| {
                c.query_row("SELECT state FROM agents WHERE id=?1", [lead], |r| r.get(0))
                    .map_err(Into::into)
            }
        })
        .await
        .unwrap();
    assert_eq!(lead_state, "archived");
}

#[tokio::test]
async fn checksum_and_invalid_parent_cycle_fail_before_any_write() {
    let f = fixture().await;
    let directory = tempdir().unwrap();
    let target = Store::open(directory.path().join("invalid.sqlite"))
        .await
        .unwrap();
    let mut tampered = f.bundle.clone();
    tampered.data.task_items[0].title.push('!');
    let error = target
        .import_bundle(tampered, ImportMode::Merge, false)
        .await
        .unwrap_err();
    assert!(error.0.contains("checksum"));
    let mut cyclic = f.bundle.clone();
    let lead = cyclic
        .data
        .agents
        .iter()
        .position(|a| a.id == f.lead_id)
        .unwrap();
    let child = cyclic
        .data
        .agents
        .iter()
        .position(|a| a.id == f.child_id)
        .unwrap();
    let lead_folder = cyclic.data.agents[lead].folder_id.clone();
    cyclic.data.agents[lead].parent_agent_id = Some(f.child_id.clone());
    cyclic.data.agents[child].parent_agent_id = Some(f.lead_id.clone());
    cyclic.data.agents[child].lifetime = "persistent".into();
    cyclic.data.agents[child].folder_id = lead_folder;
    cyclic.sha256 = checksum(&cyclic.data).unwrap();
    let error = target
        .import_bundle(cyclic, ImportMode::Merge, false)
        .await
        .unwrap_err();
    assert!(error.0.contains("cycle"));
    let mut orphan = f.bundle.clone();
    let lead = orphan
        .data
        .agents
        .iter_mut()
        .find(|a| a.id == f.lead_id)
        .unwrap();
    lead.parent_agent_id = Some("missing-parent".into());
    orphan.sha256 = checksum(&orphan.data).unwrap();
    let error = target
        .import_bundle(orphan, ImportMode::Merge, false)
        .await
        .unwrap_err();
    assert!(error.0.contains("unowned subtree"));
    let bots: i64 = target
        .call(move |c| {
            c.query_row("SELECT count(*) FROM bots", [], |r| r.get(0))
                .map_err(Into::into)
        })
        .await
        .unwrap();
    assert_eq!(bots, 0, "invalid trees must be rejected before writing");
}

#[tokio::test]
async fn pages_round_trip_through_portable_format_12() {
    let source_directory = tempdir().unwrap();
    let source = Store::open(source_directory.path().join("pages-source.sqlite"))
        .await
        .unwrap();
    let conversation = source.create_conversation().await.unwrap();
    let root = source
        .create_page(
            "page-root-z".into(),
            None,
            "Portable root".into(),
            "Root body".into(),
        )
        .await
        .unwrap();
    let root = source
        .update_page(
            root.id.clone(),
            1,
            Some("Portable root v2".into()),
            Some("Updated root body".into()),
            Some("portable test".into()),
            None,
        )
        .await
        .unwrap();
    let child = source
        .create_page(
            "page-child-a".into(),
            Some(root.id.clone()),
            "Portable child".into(),
            "Child body".into(),
        )
        .await
        .unwrap();
    source
        .call({
            let page_id = root.id.clone();
            let conversation_id = conversation.id.clone();
            move |connection| {
                connection.execute(
                    "UPDATE pages SET source_conversation_id=?2 WHERE id=?1",
                    params![page_id, conversation_id],
                )?;
                Ok(())
            }
        })
        .await
        .unwrap();
    let attachment_id = "portable-page-attachment".to_owned();
    source
        .register_attachment(
            attachment_id.clone(),
            "portable.txt".into(),
            "text/plain".into(),
            4,
            "a".repeat(64),
            "text".into(),
        )
        .await
        .unwrap();
    source
        .attach_page_asset(
            child.id.clone(),
            attachment_id.clone(),
            0,
            Some("portable caption".into()),
        )
        .await
        .unwrap();

    let bundle = source.export_bundle().await.unwrap();
    assert_eq!(bundle.format_version, 12);
    assert!(
        bundle
            .data
            .conversations
            .iter()
            .all(|conversation| conversation.page_id.is_none())
    );
    assert_eq!(bundle.data.pages.len(), 2);
    assert_eq!(bundle.data.page_revisions.len(), 3);
    assert_eq!(bundle.data.page_assets.len(), 1);
    // Export orders by identifier, so this deliberately places the child first.
    assert_eq!(bundle.data.pages[0].id, child.id);

    let target_directory = tempdir().unwrap();
    let target = Store::open(target_directory.path().join("pages-target.sqlite"))
        .await
        .unwrap();
    target
        .register_attachment(
            attachment_id.clone(),
            "portable.txt".into(),
            "text/plain".into(),
            4,
            "a".repeat(64),
            "text".into(),
        )
        .await
        .unwrap();
    let preview = target
        .import_bundle(bundle, ImportMode::Merge, false)
        .await
        .unwrap();
    assert_eq!(
        (preview.pages, preview.page_revisions, preview.page_assets),
        (2, 3, 1)
    );
    assert_eq!(preview.dropped_page_assets, 0);
    assert!(preview.warnings.is_empty());
    let restored_root = target.get_page(root.id.clone()).await.unwrap().unwrap();
    let restored_child = target.get_page(child.id.clone()).await.unwrap().unwrap();
    assert_eq!(restored_root.revision, 2);
    assert_eq!(restored_root.title, "Portable root v2");
    assert_eq!(restored_root.source_conversation_id, Some(conversation.id));
    assert_eq!(restored_child.parent_id, Some(restored_root.id));
    assert_eq!(
        target
            .list_page_revisions(root.id.clone(), 50)
            .await
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        target.list_page_assets(child.id).await.unwrap()[0]
            .caption
            .as_deref(),
        Some("portable caption")
    );
    assert_eq!(target.export_bundle().await.unwrap().format_version, 12);
}

#[tokio::test]
async fn format_eleven_imports_without_pages() {
    let source_directory = tempdir().unwrap();
    let source = Store::open(source_directory.path().join("format-eleven-source.sqlite"))
        .await
        .unwrap();
    source.create_conversation().await.unwrap();
    let mut bundle = source.export_bundle().await.unwrap();
    bundle.format_version = 11;
    bundle.data.format_version = 11;
    bundle.sha256 = checksum(&bundle.data).unwrap();
    let target_directory = tempdir().unwrap();
    let target = Store::open(target_directory.path().join("format-eleven-target.sqlite"))
        .await
        .unwrap();
    let preview = target
        .import_bundle(bundle, ImportMode::Merge, false)
        .await
        .unwrap();
    assert_eq!(
        (preview.pages, preview.page_revisions, preview.page_assets),
        (0, 0, 0)
    );
    assert_eq!(target.table_counts().await.unwrap()["pages"], 0);
}

#[tokio::test]
async fn a_missing_page_asset_is_dropped_on_import_with_a_warning() {
    let source_directory = tempdir().unwrap();
    let source = Store::open(
        source_directory
            .path()
            .join("missing-page-asset-source.sqlite"),
    )
    .await
    .unwrap();
    let page = source
        .create_page(
            "missing-asset-page".into(),
            None,
            "Missing asset".into(),
            "Reference only".into(),
        )
        .await
        .unwrap();
    let attachment_id = "missing-local-page-asset".to_owned();
    source
        .register_attachment(
            attachment_id.clone(),
            "missing.txt".into(),
            "text/plain".into(),
            4,
            "b".repeat(64),
            "text".into(),
        )
        .await
        .unwrap();
    source
        .attach_page_asset(page.id.clone(), attachment_id, 0, None)
        .await
        .unwrap();
    let bundle = source.export_bundle().await.unwrap();
    let target_directory = tempdir().unwrap();
    let target = Store::open(
        target_directory
            .path()
            .join("missing-page-asset-target.sqlite"),
    )
    .await
    .unwrap();
    let preview = target
        .import_bundle(bundle, ImportMode::Merge, false)
        .await
        .unwrap();
    assert_eq!(preview.dropped_page_assets, 1);
    assert!(
        preview
            .warnings
            .iter()
            .any(|warning| warning.contains("1 page asset"))
    );
    assert!(target.list_page_assets(page.id).await.unwrap().is_empty());
}

#[tokio::test]
async fn portable_page_duplicate_ids_and_cycles_are_rejected() {
    let source_directory = tempdir().unwrap();
    let source = Store::open(source_directory.path().join("invalid-pages-source.sqlite"))
        .await
        .unwrap();
    let root = source
        .create_page(
            "invalid-page-root".into(),
            None,
            "Root".into(),
            "Root body".into(),
        )
        .await
        .unwrap();
    let child = source
        .create_page(
            "invalid-page-child".into(),
            Some(root.id.clone()),
            "Child".into(),
            "Child body".into(),
        )
        .await
        .unwrap();
    let original = source.export_bundle().await.unwrap();
    assert_eq!(original.format_version, 12);
    let target_directory = tempdir().unwrap();
    let target = Store::open(target_directory.path().join("invalid-pages-target.sqlite"))
        .await
        .unwrap();

    let mut duplicate = original.clone();
    duplicate.data.pages[1].id = duplicate.data.pages[0].id.clone();
    duplicate.sha256 = checksum(&duplicate.data).unwrap();
    let error = target
        .import_bundle(duplicate, ImportMode::Merge, false)
        .await
        .unwrap_err();
    assert!(error.0.contains("duplicate page identifiers"));

    let mut cycle = original;
    let root_page = cycle
        .data
        .pages
        .iter_mut()
        .find(|page| page.id == root.id)
        .unwrap();
    root_page.parent_id = Some(child.id.clone());
    let child_page = cycle
        .data
        .pages
        .iter_mut()
        .find(|page| page.id == child.id)
        .unwrap();
    child_page.parent_id = Some(root.id.clone());
    cycle.sha256 = checksum(&cycle.data).unwrap();
    let error = target
        .import_bundle(cycle, ImportMode::Merge, false)
        .await
        .unwrap_err();
    assert!(error.0.contains("cycle"));
    assert_eq!(target.table_counts().await.unwrap()["pages"], 0);
}

#[tokio::test]
async fn a_page_write_with_a_stale_revision_is_refused() {
    let directory = tempdir().unwrap();
    let store = Store::open(directory.path().join("stale-page-write.sqlite"))
        .await
        .unwrap();
    let page = store
        .create_page("stale-page".into(), None, "Original".into(), "Body".into())
        .await
        .unwrap();
    assert_eq!(
        store.get_page(page.id.clone()).await.unwrap(),
        Some(page.clone())
    );
    let updated = store
        .update_page(
            page.id.clone(),
            1,
            Some("Updated".into()),
            Some("New body".into()),
            None,
            None,
        )
        .await
        .unwrap();
    assert_eq!(updated.revision, 2);
    let error = store
        .update_page(page.id.clone(), 1, Some("Stale".into()), None, None, None)
        .await
        .unwrap_err();
    assert!(error.0.contains("page_revision_conflict"));
    assert_eq!(
        store.get_page(page.id).await.unwrap().unwrap().title,
        "Updated"
    );
}

#[tokio::test]
async fn revision_restore_appends_a_new_page_head() {
    let directory = tempdir().unwrap();
    let store = Store::open(directory.path().join("restore-page-revision.sqlite"))
        .await
        .unwrap();
    let page = store
        .create_page(
            "restore-page".into(),
            None,
            "Initial".into(),
            "Initial body".into(),
        )
        .await
        .unwrap();
    let edited = store
        .update_page(
            page.id.clone(),
            1,
            Some("Edited".into()),
            Some("Edited body".into()),
            None,
            None,
        )
        .await
        .unwrap();
    let restored = store
        .restore_page_revision(page.id.clone(), 1, edited.revision)
        .await
        .unwrap();
    assert_eq!(
        (
            restored.revision,
            restored.title.as_str(),
            restored.body_md.as_str()
        ),
        (3, "Initial", "Initial body")
    );
}

#[tokio::test]
async fn retention_keeps_revision_one_and_the_newest_fifty() {
    let directory = tempdir().unwrap();
    let store = Store::open(directory.path().join("page-revision-retention.sqlite"))
        .await
        .unwrap();
    let mut page = store
        .create_page(
            "retention-page".into(),
            None,
            "Revision 1".into(),
            "Body 1".into(),
        )
        .await
        .unwrap();
    for revision in 1..=60 {
        page = store
            .update_page(
                page.id.clone(),
                page.revision,
                Some(format!("Revision {}", revision + 1)),
                Some(format!("Body {}", revision + 1)),
                None,
                None,
            )
            .await
            .unwrap();
    }
    let page_id = page.id.clone();
    let (count, has_one, has_two, has_twelve, maximum): (i64, bool, bool, bool, i64) = store
        .call(move |connection| {
            Ok((
                connection.query_row(
                    "SELECT count(*) FROM page_revisions WHERE page_id=?1",
                    [&page_id],
                    |row| row.get(0),
                )?,
                connection.query_row(
                    "SELECT EXISTS(SELECT 1 FROM page_revisions WHERE page_id=?1 AND revision=1)",
                    [&page_id],
                    |row| row.get(0),
                )?,
                connection.query_row(
                    "SELECT EXISTS(SELECT 1 FROM page_revisions WHERE page_id=?1 AND revision=2)",
                    [&page_id],
                    |row| row.get(0),
                )?,
                connection.query_row(
                    "SELECT EXISTS(SELECT 1 FROM page_revisions WHERE page_id=?1 AND revision=12)",
                    [&page_id],
                    |row| row.get(0),
                )?,
                connection.query_row(
                    "SELECT max(revision) FROM page_revisions WHERE page_id=?1",
                    [&page_id],
                    |row| row.get(0),
                )?,
            ))
        })
        .await
        .unwrap();
    assert_eq!(count, 51);
    assert!(has_one);
    assert!(!has_two);
    assert!(has_twelve);
    assert_eq!(maximum, 61);
}

#[tokio::test]
async fn archiving_a_page_archives_its_subtree() {
    let directory = tempdir().unwrap();
    let store = Store::open(directory.path().join("page-archive-tree.sqlite"))
        .await
        .unwrap();
    let root = store
        .create_page("archive-root".into(), None, "Root".into(), "".into())
        .await
        .unwrap();
    let child = store
        .create_page(
            "archive-child".into(),
            Some(root.id.clone()),
            "Child".into(),
            "".into(),
        )
        .await
        .unwrap();
    let grandchild = store
        .create_page(
            "archive-grandchild".into(),
            Some(child.id.clone()),
            "Grandchild".into(),
            "".into(),
        )
        .await
        .unwrap();
    assert!(store.archive_page(root.id.clone()).await.unwrap());
    for id in [&root.id, &child.id, &grandchild.id] {
        assert!(
            store
                .get_page(id.clone())
                .await
                .unwrap()
                .unwrap()
                .archived_at_ms
                .is_some()
        );
    }
    assert!(store.restore_page(root.id.clone()).await.unwrap());
    for id in [&root.id, &child.id, &grandchild.id] {
        assert!(
            store
                .get_page(id.clone())
                .await
                .unwrap()
                .unwrap()
                .archived_at_ms
                .is_none()
        );
    }
}

#[tokio::test]
async fn a_move_to_a_descendant_is_refused() {
    let directory = tempdir().unwrap();
    let store = Store::open(directory.path().join("page-move-cycle.sqlite"))
        .await
        .unwrap();
    let root = store
        .create_page("move-root".into(), None, "Root".into(), "".into())
        .await
        .unwrap();
    let child = store
        .create_page(
            "move-child".into(),
            Some(root.id.clone()),
            "Child".into(),
            "".into(),
        )
        .await
        .unwrap();
    assert!(store.move_page(root.id, Some(child.id), 1).await.is_err());
}

#[tokio::test]
async fn page_title_body_and_depth_caps_are_enforced() {
    let directory = tempdir().unwrap();
    let store = Store::open(directory.path().join("page-caps.sqlite"))
        .await
        .unwrap();
    let root = store
        .create_page(
            "path-looking-title".into(),
            None,
            "../secrets/report.md".into(),
            "The title remains display text.".into(),
        )
        .await
        .unwrap();
    assert_eq!(root.title, "../secrets/report.md");
    assert!(
        store
            .create_page("long-title".into(), None, "x".repeat(161), String::new())
            .await
            .is_err()
    );
    assert!(
        store
            .create_page(
                "long-body".into(),
                None,
                "Long body".into(),
                "x".repeat(131_073),
            )
            .await
            .is_err()
    );
    let mut parent_id = root.id;
    for depth in 2..=5 {
        let page = store
            .create_page(
                format!("depth-{depth}"),
                Some(parent_id),
                format!("Depth {depth}"),
                String::new(),
            )
            .await
            .unwrap();
        parent_id = page.id;
    }
    assert!(
        store
            .create_page(
                "depth-six".into(),
                Some(parent_id),
                "Depth six".into(),
                String::new(),
            )
            .await
            .is_err()
    );
}

#[tokio::test]
async fn a_page_title_cannot_become_a_path() {
    let directory = tempdir().unwrap();
    let store = Store::open(directory.path().join("page-title-path.sqlite"))
        .await
        .unwrap();

    // A title that reads like a filesystem path stays display text.
    let page = store
        .create_page(
            "pg_2f1c".into(),
            None,
            "../../etc/passwd".into(),
            "Body.".into(),
        )
        .await
        .unwrap();
    assert_eq!(page.title, "../../etc/passwd");

    // The page path is the tree ancestry of server-generated ids, never a string
    // built from titles, so a path-like title contributes no path segment.
    let path = store.page_path(page.id.clone()).await.unwrap().unwrap();
    assert_eq!(path.len(), 1);
    assert_eq!(path[0].id, page.id);
    assert_eq!(path[0].title, "../../etc/passwd");
    for segment in &path {
        assert!(
            !segment.id.contains('/') && !segment.id.contains(".."),
            "A title must not become a path segment."
        );
    }

    // Renaming to another path-looking title changes neither the id nor the path.
    let renamed = store
        .update_page(
            page.id.clone(),
            page.revision,
            Some("../secrets/report.md".into()),
            None,
            None,
            None,
        )
        .await
        .unwrap();
    assert_eq!(renamed.id, page.id);
    assert_eq!(renamed.title, "../secrets/report.md");
    let renamed_path = store.page_path(renamed.id.clone()).await.unwrap().unwrap();
    assert_eq!(renamed_path.len(), 1);
    assert_eq!(renamed_path[0].id, page.id);
    assert_eq!(renamed_path[0].title, "../secrets/report.md");

    // A child inherits a structural path whose segments are ids, not titles.
    let child = store
        .create_page(
            "pg_2f1d".into(),
            Some(page.id.clone()),
            "Child".into(),
            String::new(),
        )
        .await
        .unwrap();
    let child_path = store.page_path(child.id.clone()).await.unwrap().unwrap();
    assert_eq!(child_path.len(), 2);
    assert_eq!(child_path[0].id, page.id);
    assert_eq!(child_path[1].id, child.id);
    assert_eq!(child_path[0].title, "../secrets/report.md");
}

#[tokio::test]
async fn a_page_asset_is_an_attachment_reference() {
    let directory = tempdir().unwrap();
    let store = Store::open(directory.path().join("page-asset-reference.sqlite"))
        .await
        .unwrap();
    let page = store
        .create_page("asset-page".into(), None, "Asset page".into(), "".into())
        .await
        .unwrap();
    let attachment_id = "page-reference-attachment".to_owned();
    store
        .register_attachment(
            attachment_id.clone(),
            "asset.txt".into(),
            "text/plain".into(),
            4,
            "c".repeat(64),
            "text".into(),
        )
        .await
        .unwrap();
    store
        .attach_page_asset(page.id.clone(), attachment_id.clone(), 0, None)
        .await
        .unwrap();
    assert!(
        store
            .attachment_is_referenced(attachment_id.clone())
            .await
            .unwrap()
    );
    assert!(
        store
            .unregister_attachment(attachment_id.clone())
            .await
            .is_err()
    );
    assert!(
        store
            .detach_page_asset(page.id, attachment_id.clone())
            .await
            .unwrap()
    );
    assert!(
        !store
            .attachment_is_referenced(attachment_id.clone())
            .await
            .unwrap()
    );
    assert!(store.unregister_attachment(attachment_id).await.unwrap());
}

#[tokio::test]
async fn a_library_purge_is_refused_while_a_page_uses_the_file() {
    let directory = tempdir().unwrap();
    let store = Store::open(directory.path().join("page-library-purge.sqlite"))
        .await
        .unwrap();
    let attachment_id = "page-library-attachment".to_owned();
    store
        .register_attachment(
            attachment_id.clone(),
            "library.txt".into(),
            "text/plain".into(),
            8,
            "d".repeat(64),
            "text".into(),
        )
        .await
        .unwrap();
    let (asset, created) = store
        .register_library_asset(NewLibraryAsset {
            attachment_id: attachment_id.clone(),
            origin: "uploaded".into(),
            kind: None,
            title: Some("Library file".into()),
            source_conversation_id: None,
            source_message_id: None,
            source_run_id: None,
        })
        .await
        .unwrap();
    assert!(created);
    store.trash_library_asset(asset.id.clone()).await.unwrap();
    let page = store
        .create_page("purge-page".into(), None, "Using file".into(), "".into())
        .await
        .unwrap();
    store
        .attach_page_asset(page.id.clone(), attachment_id.clone(), 0, None)
        .await
        .unwrap();
    let error = store
        .purge_library_asset(asset.id.clone())
        .await
        .unwrap_err();
    assert!(error.0.contains("attached to a page"));
    assert!(
        store
            .detach_page_asset(page.id, attachment_id.clone())
            .await
            .unwrap()
    );
    let purged = store.purge_library_asset(asset.id).await.unwrap().unwrap();
    assert!(matches!(purged, PurgeLibraryOutcome::Purged(_)));
    assert!(
        store
            .attachment_meta(attachment_id)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn schema_63_migration_creates_pages_with_no_foreign_key_violations() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("schema-63-pages.sqlite");
    {
        let store = Store::open(path.clone()).await.unwrap();
        store
            .call(|connection| {
                crate::remove_merged_migration_objects(connection)?;
                connection.execute_batch(
                    "DROP TABLE page_assets; DROP TABLE page_revisions; DROP TABLE pages; ALTER TABLE runs DROP COLUMN provider_id; ALTER TABLE runs DROP COLUMN provider_origin; PRAGMA user_version=63;",
                )?;
                Ok(())
            })
            .await
            .unwrap();
    }
    let store = Store::open(path).await.unwrap();
    let (version, page_tables, violations): (i64, i64, i64) = store
        .call(|connection| {
            Ok((
                connection.pragma_query_value(None, "user_version", |row| row.get(0))?,
                connection.query_row(
                    "SELECT count(*) FROM sqlite_master WHERE type='table' AND name IN ('pages','page_revisions','page_assets')",
                    [],
                    |row| row.get(0),
                )?,
                connection.query_row(
                    "SELECT count(*) FROM pragma_foreign_key_check",
                    [],
                    |row| row.get(0),
                )?,
            ))
        })
        .await
        .unwrap();
    assert_eq!(version, SCHEMA_VERSION);
    assert_eq!(page_tables, 3);
    assert_eq!(violations, 0);
}

async fn insert_completed_test_run(
    store: &Store,
    run_id: String,
    conversation_id: String,
    branch_id: String,
) {
    store
        .call(move |connection| {
            let now = now_ms();
            connection.execute(
                "INSERT INTO runs(id,conversation_id,branch_id,parent_message_id,model_connection_id,model_id,status,last_sequence,partial_text,partial_reasoning,checkpoint_sequence,created_at_ms,updated_at_ms) VALUES(?1,?2,?3,NULL,'test-connection','test-model','completed',0,'','',0,?4,?4)",
                params![run_id, conversation_id, branch_id, now],
            )?;
            Ok(())
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn page_chats_are_conversations_excluded_from_recents_and_survive_page_deletion() {
    let directory = tempdir().unwrap();
    let store = Store::open(directory.path().join("page-chat-store.sqlite"))
        .await
        .unwrap();
    let page = store
        .create_page(
            "page-chat-owner".into(),
            None,
            "Page chat".into(),
            String::new(),
        )
        .await
        .unwrap();
    let page_chat = store.create_page_chat(page.id.clone()).await.unwrap();
    let regular = store.create_conversation().await.unwrap();

    let page_chats = store.list_page_chats(page.id.clone(), 10, 0).await.unwrap();
    assert_eq!(page_chats.len(), 1);
    assert_eq!(page_chats[0].id, page_chat.id);
    let recents = store.list_conversations(10, 0).await.unwrap();
    assert_eq!(recents.len(), 1);
    assert_eq!(recents[0].id, regular.id);

    store
        .call({
            let page_id = page.id.clone();
            move |connection| {
                connection.execute("DELETE FROM pages WHERE id=?1", [page_id])?;
                Ok(())
            }
        })
        .await
        .unwrap();
    let (link, branch_count): (Option<String>, i64) = store
        .call({
            let conversation_id = page_chat.id.clone();
            move |connection| {
                connection
                    .query_row(
                        "SELECT page_id,(SELECT count(*) FROM branches WHERE conversation_id=?1) FROM conversations WHERE id=?1",
                        [conversation_id],
                        |row| Ok((row.get(0)?, row.get(1)?)),
                    )
                    .map_err(Into::into)
            }
        })
        .await
        .unwrap();
    assert_eq!(link, None);
    assert_eq!(branch_count, 1);
    let recents_after_delete = store.list_conversations(10, 0).await.unwrap();
    assert!(
        recents_after_delete
            .iter()
            .any(|conversation| conversation.id == page_chat.id)
    );
}

#[tokio::test]
async fn agent_revision_run_link_survives_revision_restore() {
    let directory = tempdir().unwrap();
    let store = Store::open(directory.path().join("page-revision-run-link.sqlite"))
        .await
        .unwrap();
    let conversation = store.create_conversation().await.unwrap();
    let run_id = "page-revision-run".to_owned();
    insert_completed_test_run(
        &store,
        run_id.clone(),
        conversation.id,
        conversation.selected_branch_id,
    )
    .await;
    let page = store
        .create_page(
            "page-run-link".into(),
            None,
            "Before agent".into(),
            "Draft".into(),
        )
        .await
        .unwrap();
    let agent_edit = store
        .update_page_with_attribution(
            page.id.clone(),
            1,
            Some("Agent edit".into()),
            Some("Revised draft".into()),
            "agent".into(),
            Some("agent-test".into()),
            Some(run_id.clone()),
            None,
        )
        .await
        .unwrap();
    store
        .restore_page_revision(page.id.clone(), 1, agent_edit.revision)
        .await
        .unwrap();
    let revisions = store.list_page_revisions(page.id, 50).await.unwrap();
    let agent_revision = revisions
        .iter()
        .find(|revision| revision.revision == 2)
        .unwrap();
    assert_eq!(agent_revision.author_kind, "agent");
    assert_eq!(
        agent_revision.source_run_id.as_deref(),
        Some(run_id.as_str())
    );
    let restored_revision = revisions
        .iter()
        .find(|revision| revision.revision == 3)
        .unwrap();
    assert_eq!(restored_revision.author_kind, "owner");
    assert_eq!(restored_revision.source_run_id, None);
}

#[tokio::test]
async fn page_chat_round_trips_through_portable_format_13_and_remaps_page_and_run_ids() {
    let source_directory = tempdir().unwrap();
    let source = Store::open(
        source_directory
            .path()
            .join("page-chat-format-13-source.sqlite"),
    )
    .await
    .unwrap();
    let page = source
        .create_page(
            "portable-page-chat".into(),
            None,
            "Portable page".into(),
            "Body".into(),
        )
        .await
        .unwrap();
    let page_chat = source.create_page_chat(page.id.clone()).await.unwrap();
    let run_id = "portable-page-chat-run".to_owned();
    insert_completed_test_run(
        &source,
        run_id.clone(),
        page_chat.id.clone(),
        page_chat.selected_branch_id.clone(),
    )
    .await;
    let edited_page = source
        .update_page_with_attribution(
            page.id.clone(),
            1,
            Some("Portable page v2".into()),
            Some("Agent body".into()),
            "agent".into(),
            Some("portable-agent".into()),
            Some(run_id.clone()),
            None,
        )
        .await
        .unwrap();
    let bundle = source.export_bundle().await.unwrap();
    assert_eq!(bundle.format_version, 13);
    let portable_chat = bundle
        .data
        .conversations
        .iter()
        .find(|conversation| conversation.conversation.id == page_chat.id)
        .unwrap();
    assert_eq!(portable_chat.page_id.as_deref(), Some(page.id.as_str()));
    assert_eq!(
        bundle
            .data
            .page_revisions
            .iter()
            .find(|revision| revision.revision == edited_page.revision)
            .unwrap()
            .source_run_id
            .as_deref(),
        Some(run_id.as_str())
    );

    let target_directory = tempdir().unwrap();
    let target = Store::open(
        target_directory
            .path()
            .join("page-chat-format-13-target.sqlite"),
    )
    .await
    .unwrap();
    target
        .create_page(
            page.id.clone(),
            None,
            "Conflicting page".into(),
            String::new(),
        )
        .await
        .unwrap();
    let target_conversation = target.create_conversation().await.unwrap();
    insert_completed_test_run(
        &target,
        run_id.clone(),
        target_conversation.id,
        target_conversation.selected_branch_id,
    )
    .await;
    let preview = target
        .import_bundle(bundle.clone(), ImportMode::Merge, false)
        .await
        .unwrap();
    assert_eq!(preview.page_chats_without_page, 0);
    assert!(preview.warnings.is_empty());
    let imported_page_id: String = target
        .call(|connection| {
            connection
                .query_row(
                    "SELECT id FROM pages WHERE title='Portable page v2'",
                    [],
                    |row| row.get(0),
                )
                .map_err(Into::into)
        })
        .await
        .unwrap();
    assert_ne!(imported_page_id, page.id);
    let imported_page_link: Option<String> = target
        .call({
            let chat_id = page_chat.id.clone();
            move |connection| {
                connection
                    .query_row(
                        "SELECT page_id FROM conversations WHERE id=?1",
                        [chat_id],
                        |row| row.get(0),
                    )
                    .map_err(Into::into)
            }
        })
        .await
        .unwrap();
    assert_eq!(
        imported_page_link.as_deref(),
        Some(imported_page_id.as_str())
    );
    let imported_revisions = target
        .list_page_revisions(imported_page_id.clone(), 50)
        .await
        .unwrap();
    let imported_agent_revision = imported_revisions
        .iter()
        .find(|revision| revision.revision == edited_page.revision)
        .unwrap();
    let imported_run_ids: Vec<String> = target
        .call(|connection| {
            let mut statement =
                connection.prepare("SELECT id FROM runs WHERE model_id='test-model'")?;
            statement
                .query_map([], |row| row.get(0))?
                .collect::<Result<Vec<_>, _>>()
                .map_err(Into::into)
        })
        .await
        .unwrap();
    let remapped_run_id = imported_run_ids
        .into_iter()
        .find(|id| id != &run_id)
        .unwrap();
    assert_eq!(
        imported_agent_revision.source_run_id.as_deref(),
        Some(remapped_run_id.as_str())
    );

    let mut missing_run_bundle = bundle;
    missing_run_bundle.data.runs.clear();
    missing_run_bundle.data.events.clear();
    missing_run_bundle.sha256 = checksum(&missing_run_bundle.data).unwrap();
    let missing_run_target_directory = tempdir().unwrap();
    let missing_run_target = Store::open(
        missing_run_target_directory
            .path()
            .join("page-chat-format-13-missing-run.sqlite"),
    )
    .await
    .unwrap();
    missing_run_target
        .import_bundle(missing_run_bundle, ImportMode::Merge, false)
        .await
        .unwrap();
    let missing_run_page = missing_run_target.get_page(page.id).await.unwrap().unwrap();
    let missing_run_revision = missing_run_target
        .list_page_revisions(missing_run_page.id, 50)
        .await
        .unwrap()
        .into_iter()
        .find(|revision| revision.revision == edited_page.revision)
        .unwrap();
    assert_eq!(missing_run_revision.source_run_id, None);
}

#[tokio::test]
async fn a_page_chat_without_a_bundled_page_is_kept_with_a_counted_warning() {
    let source_directory = tempdir().unwrap();
    let source = Store::open(
        source_directory
            .path()
            .join("missing-page-chat-source.sqlite"),
    )
    .await
    .unwrap();
    let page = source
        .create_page(
            "missing-page-chat-page".into(),
            None,
            "Unbundled page".into(),
            String::new(),
        )
        .await
        .unwrap();
    let page_chat = source.create_page_chat(page.id).await.unwrap();
    let mut bundle = source.export_bundle().await.unwrap();
    assert_eq!(bundle.format_version, 13);
    bundle.data.pages.clear();
    bundle.data.page_revisions.clear();
    bundle.data.page_assets.clear();
    bundle.sha256 = checksum(&bundle.data).unwrap();

    let target_directory = tempdir().unwrap();
    let target = Store::open(
        target_directory
            .path()
            .join("missing-page-chat-target.sqlite"),
    )
    .await
    .unwrap();
    let preview = target
        .import_bundle(bundle, ImportMode::Merge, false)
        .await
        .unwrap();
    assert_eq!(preview.page_chats_without_page, 1);
    assert!(
        preview
            .warnings
            .iter()
            .any(|warning| warning.contains("1 page chat"))
    );
    let imported_conversation: (Option<String>, i64) = target
        .call({
            let chat_id = page_chat.id.clone();
            move |connection| {
                connection
                    .query_row(
                        "SELECT page_id,(SELECT count(*) FROM branches WHERE conversation_id=?1) FROM conversations WHERE id=?1",
                        [chat_id],
                        |row| Ok((row.get(0)?, row.get(1)?)),
                    )
                    .map_err(Into::into)
            }
        })
        .await
        .unwrap();
    assert_eq!(imported_conversation, (None, 1));
    assert_eq!(target.list_conversations(10, 0).await.unwrap().len(), 1);
}

#[tokio::test]
async fn a_stale_proposal_is_superseded_and_never_applied() {
    let directory = tempdir().unwrap();
    let store = Store::open(directory.path().join("stale-page-proposal.sqlite"))
        .await
        .unwrap();
    let page = store
        .create_page(
            "stale-proposal-page".into(),
            None,
            "Original".into(),
            "Original body".into(),
        )
        .await
        .unwrap();
    let proposal = store
        .create_page_proposal(
            page.id.clone(),
            page.revision,
            "Proposed".into(),
            "Proposed body".into(),
            Some("Refresh".into()),
            None,
        )
        .await
        .unwrap();
    let edited = store
        .update_page(
            page.id.clone(),
            page.revision,
            Some("Owner edit".into()),
            Some("Owner body".into()),
            None,
            None,
        )
        .await
        .unwrap();

    let error = store
        .apply_page_proposal(proposal.id.clone(), edited.revision)
        .await
        .unwrap_err();
    assert!(error.0.starts_with("page_proposal_stale:"));
    let stale = store
        .get_page_proposal(proposal.id.clone())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stale.status, "superseded");
    assert_eq!(
        store
            .get_page(page.id.clone())
            .await
            .unwrap()
            .unwrap()
            .revision,
        edited.revision
    );
    let error = store
        .apply_page_proposal(proposal.id, edited.revision)
        .await
        .unwrap_err();
    assert!(error.0.starts_with("page_proposal_not_applicable:"));
}

#[tokio::test]
async fn auto_apply_refuses_a_heading_removal() {
    let directory = tempdir().unwrap();
    let store = Store::open(directory.path().join("heading-removal.sqlite"))
        .await
        .unwrap();
    let page = store
        .create_page(
            "heading-removal-page".into(),
            None,
            "Headings".into(),
            "# Keep
Paragraph
## Remove me"
                .into(),
        )
        .await
        .unwrap();
    store
        .set_page_auto_apply(page.id.clone(), true)
        .await
        .unwrap();
    let proposal = store
        .create_page_proposal(
            page.id.clone(),
            page.revision,
            page.title,
            "# Keep
Paragraph"
                .into(),
            None,
            None,
        )
        .await
        .unwrap();
    assert_eq!(proposal.status, "pending");
    let current = store.get_page(page.id).await.unwrap().unwrap();
    assert_eq!(current.revision, 1);
    assert!(current.auto_apply);
}

#[tokio::test]
async fn auto_apply_refuses_a_rewrite_over_twenty_percent() {
    let directory = tempdir().unwrap();
    let store = Store::open(directory.path().join("large-rewrite.sqlite"))
        .await
        .unwrap();
    let base_lines: Vec<String> = (0..30).map(|index| format!("line {index}")).collect();
    let base_body = base_lines.join(
        "
",
    );
    let page = store
        .create_page("large-rewrite-page".into(), None, "Page".into(), base_body)
        .await
        .unwrap();
    store
        .set_page_auto_apply(page.id.clone(), true)
        .await
        .unwrap();
    let mut candidate_lines = base_lines;
    for (index, line) in candidate_lines.iter_mut().enumerate().take(7) {
        *line = format!("rewritten {index}");
    }
    let proposal = store
        .create_page_proposal(
            page.id.clone(),
            page.revision,
            page.title,
            candidate_lines.join(
                "
",
            ),
            None,
            None,
        )
        .await
        .unwrap();
    assert_eq!(proposal.status, "pending");
    assert_eq!(store.get_page(page.id).await.unwrap().unwrap().revision, 1);
}

#[tokio::test]
async fn one_pending_proposal_per_page() {
    let directory = tempdir().unwrap();
    let store = Store::open(directory.path().join("single-pending-page-proposal.sqlite"))
        .await
        .unwrap();
    let page = store
        .create_page(
            "single-pending-page".into(),
            None,
            "Page".into(),
            "Body".into(),
        )
        .await
        .unwrap();
    let older = store
        .create_page_proposal(
            page.id.clone(),
            1,
            "Older".into(),
            "Older body".into(),
            None,
            None,
        )
        .await
        .unwrap();
    let newer = store
        .create_page_proposal(
            page.id.clone(),
            1,
            "Newer".into(),
            "Newer body".into(),
            None,
            None,
        )
        .await
        .unwrap();
    assert_eq!(
        store
            .get_page_proposal(older.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        "superseded"
    );
    assert_eq!(newer.status, "pending");
    let pending = store
        .list_page_proposals(page.id, Some("pending".into()), 50, 0)
        .await
        .unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].id, newer.id);
}

#[tokio::test]
async fn applying_a_current_proposal_writes_exactly_one_attributed_revision() {
    let directory = tempdir().unwrap();
    let store = Store::open(directory.path().join("apply-page-proposal.sqlite"))
        .await
        .unwrap();
    let conversation = store.create_conversation().await.unwrap();
    let run_id = "page-proposal-source-run".to_owned();
    insert_completed_test_run(
        &store,
        run_id.clone(),
        conversation.id,
        conversation.selected_branch_id,
    )
    .await;
    let page = store
        .create_page(
            "apply-proposal-page".into(),
            None,
            "Before".into(),
            "Old body".into(),
        )
        .await
        .unwrap();
    let proposal = store
        .create_page_proposal(
            page.id.clone(),
            page.revision,
            "After".into(),
            "New body".into(),
            Some("Updated from source".into()),
            Some(run_id.clone()),
        )
        .await
        .unwrap();
    let applied = store
        .apply_page_proposal(proposal.id.clone(), page.revision)
        .await
        .unwrap();
    assert_eq!(applied.revision, 2);
    assert_eq!(
        (applied.title.as_str(), applied.body_md.as_str()),
        ("After", "New body")
    );
    assert_eq!(
        store
            .get_page_proposal(proposal.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        "applied"
    );
    let revisions = store.list_page_revisions(page.id, 50).await.unwrap();
    assert_eq!(revisions.len(), 2);
    let revision = revisions
        .iter()
        .find(|revision| revision.revision == 2)
        .unwrap();
    assert_eq!(revision.author_kind, "agent");
    assert_eq!(revision.source_run_id.as_deref(), Some(run_id.as_str()));
    assert_eq!(revision.title, "After");
    assert_eq!(revision.body_md, "New body");
}

#[tokio::test]
async fn a_rejected_proposal_is_terminal() {
    let directory = tempdir().unwrap();
    let store = Store::open(directory.path().join("rejected-page-proposal.sqlite"))
        .await
        .unwrap();
    let page = store
        .create_page(
            "rejected-proposal-page".into(),
            None,
            "Page".into(),
            "Body".into(),
        )
        .await
        .unwrap();
    let proposal = store
        .create_page_proposal(
            page.id,
            1,
            "Candidate".into(),
            "Candidate body".into(),
            None,
            None,
        )
        .await
        .unwrap();
    let rejected = store
        .reject_page_proposal(proposal.id.clone())
        .await
        .unwrap();
    assert_eq!(rejected.status, "rejected");
    assert!(
        store
            .reject_page_proposal(proposal.id.clone())
            .await
            .unwrap_err()
            .0
            .starts_with("page_proposal_not_applicable:")
    );
    assert!(
        store
            .apply_page_proposal(proposal.id, 1)
            .await
            .unwrap_err()
            .0
            .starts_with("page_proposal_not_applicable:")
    );
}

#[tokio::test]
async fn page_source_references_are_validated_per_kind() {
    let directory = tempdir().unwrap();
    let store = Store::open(directory.path().join("page-source-validation.sqlite"))
        .await
        .unwrap();
    let page = store
        .create_page(
            "page-source-validation".into(),
            None,
            "Page".into(),
            "Body".into(),
        )
        .await
        .unwrap();
    let attachment_id = "page-source-attachment".to_owned();
    store
        .register_attachment(
            attachment_id.clone(),
            "source.txt".into(),
            "text/plain".into(),
            10,
            "a".repeat(64),
            "text".into(),
        )
        .await
        .unwrap();
    let metadata_hash = "b".repeat(64);
    store
        .observe_mcp_tool("living".into(), "lookup".into(), metadata_hash.clone(), 1)
        .await
        .unwrap();
    assert!(
        store
            .approve_mcp_tool("living".into(), "lookup".into(), metadata_hash, 2)
            .await
            .unwrap()
    );

    store
        .add_page_source(
            page.id.clone(),
            "library_asset".into(),
            attachment_id.clone(),
            Some("Library file".into()),
        )
        .await
        .unwrap();
    store
        .add_page_source(
            page.id.clone(),
            "mcp_tool".into(),
            "living/lookup".into(),
            None,
        )
        .await
        .unwrap();
    store
        .add_page_source(
            page.id.clone(),
            "url".into(),
            "https://example.org/source".into(),
            None,
        )
        .await
        .unwrap();
    assert_eq!(
        store
            .list_page_sources(page.id.clone())
            .await
            .unwrap()
            .len(),
        3
    );

    assert!(
        store
            .add_page_source(
                page.id.clone(),
                "library_asset".into(),
                "missing-attachment".into(),
                None,
            )
            .await
            .unwrap_err()
            .0
            .starts_with("page_source_not_found:")
    );
    assert!(
        store
            .add_page_source(
                page.id.clone(),
                "mcp_tool".into(),
                "living/unapproved".into(),
                None,
            )
            .await
            .unwrap_err()
            .0
            .starts_with("page_source_not_approved:")
    );
    for invalid_url in ["ftp://example.org", "https:///missing-host"] {
        assert!(
            store
                .add_page_source(page.id.clone(), "url".into(), invalid_url.into(), None,)
                .await
                .unwrap_err()
                .0
                .starts_with("page_source_invalid:")
        );
    }
    assert!(
        store
            .add_page_source(
                page.id.clone(),
                "mcp_tool".into(),
                "unqualified".into(),
                None,
            )
            .await
            .unwrap_err()
            .0
            .starts_with("page_source_invalid:")
    );
    assert!(
        store
            .add_page_source(
                page.id,
                "url".into(),
                format!("https://example.org/{}", "x".repeat(2_050)),
                Some("x".repeat(161)),
            )
            .await
            .unwrap_err()
            .0
            .starts_with("page_source_invalid:")
    );
}

#[tokio::test]
async fn archiving_a_page_pauses_its_refresh_task() {
    let directory = tempdir().unwrap();
    let store = Store::open(directory.path().join("archived-refresh-task.sqlite"))
        .await
        .unwrap();
    let page = store
        .create_page(
            "archived-refresh-page".into(),
            None,
            "Page".into(),
            "Body".into(),
        )
        .await
        .unwrap();
    let task = store
        .create_scheduled_task(NewScheduledTask {
            title: "Refresh page".into(),
            instructions: "Propose an update.".into(),
            conversation_id: None,
            page_id: Some(page.id.clone()),
            schedule: TaskSchedule {
                kind: "daily".into(),
                timezone: "UTC".into(),
                minute_of_hour: None,
                time_of_day_minutes: Some(540),
                weekday_mask: None,
                day_of_month: None,
                once_at_ms: None,
                end_at_ms: None,
                next_run_at_ms: Some(now_ms() + 60_000),
            },
            model_connection_id: "test-connection".into(),
            model_id: "test-model".into(),
            web_search: false,
            notification_mode: "model_decides".into(),
        })
        .await
        .unwrap();
    assert_eq!(task.page_id.as_deref(), Some(page.id.as_str()));

    assert!(store.archive_page(page.id.clone()).await.unwrap());
    let paused = store
        .get_scheduled_task(task.id.clone())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(paused.page_id.as_deref(), Some(page.id.as_str()));
    assert_eq!(paused.state, "paused");
    assert_eq!(paused.pause_reason.as_deref(), Some("page_archived"));
    assert!(
        store
            .create_page_proposal(
                page.id.clone(),
                1,
                "Blocked".into(),
                "Blocked body".into(),
                None,
                None,
            )
            .await
            .unwrap_err()
            .0
            .starts_with("page_archived:")
    );

    assert!(store.restore_page(page.id).await.unwrap());
    let resumed = store.get_scheduled_task(task.id).await.unwrap().unwrap();
    assert_eq!(resumed.state, "active");
    assert_eq!(resumed.pause_reason, None);
}

#[tokio::test]
async fn proposals_are_not_exported() {
    let source_directory = tempdir().unwrap();
    let source = Store::open(
        source_directory
            .path()
            .join("local-automation-source.sqlite"),
    )
    .await
    .unwrap();
    let page = source
        .create_page(
            "local-automation-page".into(),
            None,
            "Local settings".into(),
            "Body".into(),
        )
        .await
        .unwrap();
    source
        .add_page_source(
            page.id.clone(),
            "url".into(),
            "https://private.example/source".into(),
            Some("Private source".into()),
        )
        .await
        .unwrap();
    let proposal = source
        .create_page_proposal(
            page.id.clone(),
            1,
            "Candidate".into(),
            "Candidate body".into(),
            Some("Local rationale".into()),
            None,
        )
        .await
        .unwrap();
    assert_eq!(proposal.status, "pending");
    source
        .set_page_auto_apply(page.id.clone(), true)
        .await
        .unwrap();
    source
        .set_page_last_refresh_at(page.id.clone(), 123_456)
        .await
        .unwrap();

    let bundle = source.export_bundle().await.unwrap();
    let encoded = serde_json::to_value(&bundle).unwrap();
    let serialized = encoded.to_string();
    assert!(!serialized.contains("page_sources"));
    assert!(!serialized.contains("page_proposals"));
    assert!(!serialized.contains("https://private.example/source"));
    let portable_page = encoded["data"]["pages"][0].as_object().unwrap();
    assert!(!portable_page.contains_key("auto_apply"));
    assert!(!portable_page.contains_key("last_refresh_at_ms"));

    let target_directory = tempdir().unwrap();
    let target = Store::open(
        target_directory
            .path()
            .join("local-automation-target.sqlite"),
    )
    .await
    .unwrap();
    target
        .import_bundle(bundle, ImportMode::Merge, false)
        .await
        .unwrap();
    let imported = target.get_page(page.id.clone()).await.unwrap().unwrap();
    assert!(!imported.auto_apply);
    assert_eq!(imported.last_refresh_at_ms, None);
    assert!(
        target
            .list_page_sources(page.id.clone())
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        target
            .list_page_proposals(page.id, None, 50, 0)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn schema_65_fixture_migrates_to_the_current_schema_with_clean_foreign_key_check() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("schema-65-living-pages.sqlite");
    {
        let store = Store::open(path.clone()).await.unwrap();
        store
            .call(|connection| {
                crate::remove_merged_migration_objects(connection)?;
                connection.execute_batch(
                    "PRAGMA foreign_keys=OFF;
                     DROP TABLE page_proposals;
                     DROP TABLE page_sources;
                     ALTER TABLE pages DROP COLUMN last_refresh_at_ms;
                     ALTER TABLE pages DROP COLUMN auto_apply;
                     ALTER TABLE scheduled_tasks DROP COLUMN page_id;
                     ALTER TABLE runs DROP COLUMN provider_id;
                     ALTER TABLE runs DROP COLUMN provider_origin;
                     PRAGMA user_version=65;
                     PRAGMA foreign_keys=ON;",
                )?;
                Ok(())
            })
            .await
            .unwrap();
    }
    let migrated = Store::open(path.clone()).await.unwrap();
    let (version, auto_apply, last_refresh, task_page, violations): (i64, bool, bool, bool, i64) =
        migrated
            .call(|connection| {
                Ok((
                    connection.pragma_query_value(None, "user_version", |row| row.get(0))?,
                    connection.query_row(
                        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('pages') WHERE name='auto_apply')",
                        [],
                        |row| row.get(0),
                    )?,
                    connection.query_row(
                        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('pages') WHERE name='last_refresh_at_ms')",
                        [],
                        |row| row.get(0),
                    )?,
                    connection.query_row(
                        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('scheduled_tasks') WHERE name='page_id')",
                        [],
                        |row| row.get(0),
                    )?,
                    connection.query_row(
                        "SELECT count(*) FROM pragma_foreign_key_check",
                        [],
                        |row| row.get(0),
                    )?,
                ))
            })
            .await
            .unwrap();
    // The migration runs to the current schema, whatever it is now.
    assert_eq!(version, crate::SCHEMA_VERSION);
    assert!(auto_apply && last_refresh && task_page);
    assert_eq!(violations, 0);
    drop(migrated);

    let reopened = Store::open(path).await.unwrap();
    let (version, violations): (i64, i64) = reopened
        .call(|connection| {
            crate::remove_merged_migration_objects(connection)?;
            connection.execute_batch("ALTER TABLE runs DROP COLUMN provider_id; ALTER TABLE runs DROP COLUMN provider_origin;")?;
            connection.pragma_update(None, "user_version", 65)?;
            Ok((
                connection.pragma_query_value(None, "user_version", |row| row.get(0))?,
                connection.query_row(
                    "SELECT count(*) FROM pragma_foreign_key_check",
                    [],
                    |row| row.get(0),
                )?,
            ))
        })
        .await
        .unwrap();
    assert_eq!(version, 65);
    assert_eq!(violations, 0);
    drop(reopened);
    let recovered = Store::open(directory.path().join("schema-65-living-pages.sqlite"))
        .await
        .unwrap();
    assert_eq!(
        recovered
            .call(|connection| {
                Ok(connection
                    .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))?)
            })
            .await
            .unwrap(),
        crate::SCHEMA_VERSION
    );
}

#[tokio::test]
async fn format_13_bundle_round_trips_unchanged() {
    let source_directory = tempdir().unwrap();
    let source = Store::open(
        source_directory
            .path()
            .join("format-13-living-source.sqlite"),
    )
    .await
    .unwrap();
    let page = source
        .create_page(
            "format-13-living-page".into(),
            None,
            "Portable page".into(),
            "Original body".into(),
        )
        .await
        .unwrap();
    let chat = source.create_page_chat(page.id.clone()).await.unwrap();
    let run_id = "format-13-living-run".to_owned();
    insert_completed_test_run(
        &source,
        run_id.clone(),
        chat.id.clone(),
        chat.selected_branch_id.clone(),
    )
    .await;
    let edited = source
        .update_page_with_attribution(
            page.id.clone(),
            page.revision,
            Some("Portable page v2".into()),
            Some("Updated body".into()),
            "agent".into(),
            Some("living-agent".into()),
            Some(run_id.clone()),
            None,
        )
        .await
        .unwrap();
    source
        .add_page_source(
            page.id.clone(),
            "url".into(),
            "https://local-only.example/source".into(),
            None,
        )
        .await
        .unwrap();
    let pending = source
        .create_page_proposal(
            page.id.clone(),
            edited.revision,
            "Candidate".into(),
            "Candidate body".into(),
            None,
            Some(run_id),
        )
        .await
        .unwrap();
    assert_eq!(pending.status, "pending");
    source
        .set_page_auto_apply(page.id.clone(), true)
        .await
        .unwrap();
    source
        .set_page_last_refresh_at(page.id, 456_789)
        .await
        .unwrap();

    let bundle = source.export_bundle().await.unwrap();
    assert_eq!(bundle.format_version, 13);
    let target_directory = tempdir().unwrap();
    let target = Store::open(
        target_directory
            .path()
            .join("format-13-living-target.sqlite"),
    )
    .await
    .unwrap();
    target
        .import_bundle(bundle.clone(), ImportMode::Merge, false)
        .await
        .unwrap();
    let round_tripped = target.export_bundle().await.unwrap();
    assert_eq!(round_tripped.format_version, 13);
    assert_eq!(
        serde_json::to_value(&round_tripped.data).unwrap(),
        serde_json::to_value(&bundle.data).unwrap()
    );
    let restored_page = target
        .get_page("format-13-living-page".into())
        .await
        .unwrap()
        .unwrap();
    assert!(!restored_page.auto_apply);
    assert_eq!(restored_page.last_refresh_at_ms, None);
    assert!(
        target
            .list_page_sources(restored_page.id.clone())
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        target
            .list_page_proposals(restored_page.id, None, 50, 0)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn schema_64_fixture_migrates_to_the_current_schema_without_foreign_key_violations() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("schema-64-page-chat.sqlite");
    {
        let store = Store::open(path.clone()).await.unwrap();
        store
            .call(|connection| {
                crate::remove_merged_migration_objects(connection)?;
                connection.execute_batch(
                    "DROP INDEX conversations_page; ALTER TABLE conversations DROP COLUMN page_id; ALTER TABLE page_revisions DROP COLUMN source_run_id; ALTER TABLE runs DROP COLUMN page_context_snapshot; ALTER TABLE runs DROP COLUMN provider_id; ALTER TABLE runs DROP COLUMN provider_origin; PRAGMA user_version=64;",
                )?;
                Ok(())
            })
            .await
            .unwrap();
    }
    let migrated = Store::open(path).await.unwrap();
    let (version, page_id, source_run_id, violations): (i64, bool, bool, i64) = migrated
        .call(|connection| {
            Ok((
                connection.pragma_query_value(None, "user_version", |row| row.get(0))?,
                connection.query_row(
                    "SELECT EXISTS(SELECT 1 FROM pragma_table_info('conversations') WHERE name='page_id')",
                    [],
                    |row| row.get(0),
                )?,
                connection.query_row(
                    "SELECT EXISTS(SELECT 1 FROM pragma_table_info('page_revisions') WHERE name='source_run_id')",
                    [],
                    |row| row.get(0),
                )?,
                connection.query_row(
                    "SELECT count(*) FROM pragma_foreign_key_check",
                    [],
                    |row| row.get(0),
                )?,
            ))
        })
        .await
        .unwrap();
    // The migration runs to the current schema, whatever it is now.
    assert_eq!(version, crate::SCHEMA_VERSION);
    assert!(page_id);
    assert!(source_run_id);
    assert_eq!(violations, 0);
}

#[tokio::test]
async fn portable_round_trip_preserves_episode_retention_classes_and_archive_stays_unsearchable() {
    let fixture = fixture().await;
    fixture.store.clone().call({
        move |c| {
            c.execute(
                "UPDATE memory_episodes SET title='Hot episode', summary='A durable episode hot', retention_class='hot'",
                [],
            )?;
            let (agent_id, folder_id): (String, String) = c.query_row(
                "SELECT agent_id, folder_id FROM memory_episodes WHERE title='Hot episode'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            for (class, title) in [
                ("warm", "Warm episode"),
                ("cold", "Cold episode"),
                ("archive", "Archive episode"),
            ] {
                c.execute(
                    "INSERT INTO memory_episodes(id,agent_id,scope,folder_id,title,summary,source,started_at_ms,ended_at_ms,created_at_ms,retention_class) VALUES(?1,?2,'project',?3,?4,'A durable episode','task',1800000000000,1800000000000,1800000000000,?5)",
                    params![Uuid::new_v4().to_string(), agent_id, folder_id, title, class],
                )?;
            }
            Ok(())
        }
    })
    .await
    .unwrap();
    let bundle = fixture.store.export_bundle().await.unwrap();
    let mut exported = bundle
        .data
        .episodes
        .iter()
        .map(|episode| {
            episode
                .retention_class
                .clone()
                .expect("export carries the class")
        })
        .collect::<Vec<_>>();
    exported.sort();
    assert_eq!(exported, vec!["archive", "cold", "hot", "warm"]);

    let directory = tempdir().unwrap();
    let target = Store::open(directory.path().join("retention-target.sqlite"))
        .await
        .unwrap();
    target
        .import_bundle(bundle, ImportMode::Merge, false)
        .await
        .unwrap();
    let imported: Vec<String> = target
        .call(|c| {
            let mut statement =
                c.prepare("SELECT retention_class FROM memory_episodes ORDER BY retention_class")?;
            let rows = statement
                .query_map([], |row| row.get(0))?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        })
        .await
        .unwrap();
    assert_eq!(imported, vec!["archive", "cold", "hot", "warm"]);

    let scope = target
        .call(|c| {
            let (agent_id, folder_id): (String, String) = c.query_row(
                "SELECT agent_id, folder_id FROM memory_episodes WHERE title='Hot episode'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            Ok(EpisodeScope {
                folder_id,
                agent_id,
            })
        })
        .await
        .unwrap();
    let hits = target
        .search_episodes(scope, "episode".into(), 20)
        .await
        .unwrap();
    let titles = hits
        .iter()
        .map(|hit| hit.episode.title.as_str())
        .collect::<Vec<_>>();
    assert!(titles.contains(&"Hot episode"));
    assert!(titles.contains(&"Warm episode"));
    assert!(titles.contains(&"Cold episode"));
    assert!(
        !titles.contains(&"Archive episode"),
        "archive episodes stay out of model retrieval"
    );
}

#[tokio::test]
async fn legacy_bundle_without_memory_retention_fields_imports_fail_closed_as_archive() {
    let fixture = fixture().await;
    let mut legacy = fixture.bundle.clone();
    assert_eq!(legacy.data.episodes.len(), 1);
    assert_eq!(legacy.data.summary_nodes.len(), 1);
    for episode in &mut legacy.data.episodes {
        episode.retention_class = None;
        episode.cold_at_ms = None;
    }
    for node in &mut legacy.data.summary_nodes {
        node.retention_class = None;
        node.cold_at_ms = None;
    }
    legacy.sha256 = checksum(&legacy.data).unwrap();
    let json = serde_json::to_vec(&legacy).unwrap();
    let wire: serde_json::Value = serde_json::from_slice(&json).unwrap();
    for section in ["episodes", "summary_nodes"] {
        let row = wire["data"][section][0].as_object().unwrap();
        assert!(
            !row.contains_key("retention_class") && !row.contains_key("cold_at_ms"),
            "a legacy bundle has no optional memory retention fields in {section}"
        );
    }
    let decoded: ExportBundle = serde_json::from_slice(&json).unwrap();
    assert!(
        decoded
            .data
            .episodes
            .iter()
            .all(|episode| episode.retention_class.is_none() && episode.cold_at_ms.is_none())
    );
    assert!(
        decoded
            .data
            .summary_nodes
            .iter()
            .all(|node| node.retention_class.is_none() && node.cold_at_ms.is_none())
    );
    let directory = tempdir().unwrap();
    let target = Store::open(directory.path().join("legacy-target.sqlite"))
        .await
        .unwrap();
    target
        .import_bundle(decoded, ImportMode::Merge, false)
        .await
        .unwrap();
    let rows: Vec<(String, Option<i64>)> = target
        .call(|c| {
            let mut statement = c.prepare(
                "SELECT retention_class,cold_at_ms FROM memory_episodes
                 UNION ALL
                 SELECT retention_class,cold_at_ms FROM memory_summary_nodes",
            )?;
            let rows = statement
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        })
        .await
        .unwrap();
    assert_eq!(rows.len(), 2);
    assert!(
        rows.iter()
            .all(|(class, cold)| class == "archive" && cold.is_none()),
        "legacy rows import fail-closed as archive with no cold timestamp: {rows:?}"
    );
}

#[tokio::test]
async fn a_new_shape_bundle_is_refused_by_an_old_reader_checksum() {
    let fixture = fixture().await;
    let mut bundle = fixture.bundle.clone();
    bundle.data.episodes[0].retention_class = Some("cold".into());
    bundle.sha256 = checksum(&bundle.data).unwrap();

    // An old reader's typed struct has no retention_class field, so it drops
    // the unknown field on deserialization and re-serializes the old shape.
    let mut value = serde_json::to_value(&bundle).unwrap();
    for episode in value["data"]["episodes"].as_array_mut().unwrap() {
        episode.as_object_mut().unwrap().remove("retention_class");
    }
    let old_reader_bundle: ExportBundle = serde_json::from_value(value).unwrap();
    assert!(old_reader_bundle.data.episodes[0].retention_class.is_none());
    let old_reader_checksum = checksum(&old_reader_bundle.data).unwrap();
    assert_ne!(old_reader_checksum, bundle.sha256);

    let mut refused = old_reader_bundle;
    refused.sha256 = bundle.sha256.clone();
    let directory = tempdir().unwrap();
    let target = Store::open(directory.path().join("old-reader.sqlite"))
        .await
        .unwrap();
    let error = target
        .import_bundle(refused, ImportMode::Merge, false)
        .await
        .unwrap_err();
    assert!(
        error.0.contains("checksum"),
        "old reader refuses the new shape: {}",
        error.0
    );
}

#[tokio::test]
async fn portable_round_trip_preserves_memory_retention_and_cold_timestamps() {
    let fixture = fixture().await;
    let episode_cold_at_ms = 1_700_000_000_111_i64;
    let summary_cold_at_ms = 1_700_000_000_222_i64;
    fixture
        .store
        .clone()
        .call(move |c| {
            c.execute(
                "UPDATE memory_episodes SET retention_class='cold',cold_at_ms=?1",
                [episode_cold_at_ms],
            )?;
            c.execute(
                "UPDATE memory_summary_nodes SET retention_class='hot',cold_at_ms=?1",
                [summary_cold_at_ms],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    let bundle = fixture.store.export_bundle().await.unwrap();
    assert_eq!(bundle.format_version, 10, "the format version is unchanged");
    let episode = &bundle.data.episodes[0];
    assert_eq!(episode.retention_class.as_deref(), Some("cold"));
    assert_eq!(episode.cold_at_ms, Some(episode_cold_at_ms));
    let node = &bundle.data.summary_nodes[0];
    assert_eq!(node.retention_class.as_deref(), Some("hot"));
    assert_eq!(node.cold_at_ms, Some(summary_cold_at_ms));
    let wire = serde_json::to_value(&bundle.data).unwrap();
    assert_eq!(wire["episodes"][0]["retention_class"], "cold");
    assert_eq!(wire["episodes"][0]["cold_at_ms"], episode_cold_at_ms);
    assert_eq!(wire["summary_nodes"][0]["retention_class"], "hot");
    assert_eq!(wire["summary_nodes"][0]["cold_at_ms"], summary_cold_at_ms);

    let directory = tempdir().unwrap();
    let target = Store::open(directory.path().join("memory-retention-target.sqlite"))
        .await
        .unwrap();
    target
        .import_bundle(bundle.clone(), ImportMode::Merge, false)
        .await
        .unwrap();
    let episode_row: (String, Option<i64>) = target
        .call(|c| {
            Ok(c.query_row(
                "SELECT retention_class,cold_at_ms FROM memory_episodes",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?)
        })
        .await
        .unwrap();
    assert_eq!(episode_row, ("cold".to_owned(), Some(episode_cold_at_ms)));
    let node_row: (String, Option<i64>) = target
        .call(|c| {
            Ok(c.query_row(
                "SELECT retention_class,cold_at_ms FROM memory_summary_nodes",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?)
        })
        .await
        .unwrap();
    assert_eq!(node_row, ("hot".to_owned(), Some(summary_cold_at_ms)));

    let reexported = target.export_bundle().await.unwrap();
    assert_eq!(
        reexported.data.episodes[0].retention_class.as_deref(),
        Some("cold")
    );
    assert_eq!(
        reexported.data.episodes[0].cold_at_ms,
        Some(episode_cold_at_ms)
    );
    assert_eq!(
        reexported.data.summary_nodes[0].retention_class.as_deref(),
        Some("hot")
    );
    assert_eq!(
        reexported.data.summary_nodes[0].cold_at_ms,
        Some(summary_cold_at_ms)
    );
}
