use super::*;
use tempfile::tempdir;

struct Fixture {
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
