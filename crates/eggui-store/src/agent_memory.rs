//! Agent-owned episodic and summary memory, kept separate from task groups.
use super::*;
use rusqlite::{OptionalExtension, Transaction, params};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentMemoryEpisode {
    pub id: String,
    pub agent_id: String,
    pub scope: String,
    pub folder_id: Option<String>,
    pub conversation_id: Option<String>,
    pub group_id: Option<String>,
    pub title: String,
    pub summary: String,
    pub source: String,
    pub started_at_ms: i64,
    pub ended_at_ms: i64,
    pub through_message_id: Option<String>,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentMemorySummaryNode {
    pub id: String,
    pub agent_id: String,
    pub scope: String,
    pub folder_id: Option<String>,
    pub parent_id: Option<String>,
    pub level: i64,
    pub title: String,
    pub summary: String,
    pub through_message_id: Option<String>,
    pub version: i64,
    pub updated_at_ms: i64,
}

/// A read-only, folder-scoped view used by the owner API and the agent's own context.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgentMemoryBundle {
    pub agent_id: String,
    pub folder_id: Option<String>,
    pub lifetime: String,
    pub state: String,
    pub read_only: bool,
    pub memories: Vec<MemoryItem>,
    pub episodes: Vec<AgentMemoryEpisode>,
    pub nodes: Vec<AgentMemorySummaryNode>,
}

fn row_episode(row: &rusqlite::Row<'_>) -> rusqlite::Result<AgentMemoryEpisode> {
    Ok(AgentMemoryEpisode {
        id: row.get(0)?,
        agent_id: row.get(1)?,
        scope: row.get(2)?,
        folder_id: row.get(3)?,
        conversation_id: row.get(4)?,
        group_id: row.get(5)?,
        title: row.get(6)?,
        summary: row.get(7)?,
        source: row.get(8)?,
        started_at_ms: row.get(9)?,
        ended_at_ms: row.get(10)?,
        through_message_id: row.get(11)?,
        created_at_ms: row.get(12)?,
    })
}

fn row_summary_node(row: &rusqlite::Row<'_>) -> rusqlite::Result<AgentMemorySummaryNode> {
    Ok(AgentMemorySummaryNode {
        id: row.get(0)?,
        agent_id: row.get(1)?,
        scope: row.get(2)?,
        folder_id: row.get(3)?,
        parent_id: row.get(4)?,
        level: row.get(5)?,
        title: row.get(6)?,
        summary: row.get(7)?,
        through_message_id: row.get(8)?,
        version: row.get(9)?,
        updated_at_ms: row.get(10)?,
    })
}

impl Store {
    /// Agents can read their own folder; only the root can inspect descendants.
    pub async fn can_view_agent_memory(
        &self,
        viewer_agent_id: String,
        subject_agent_id: String,
    ) -> Result<bool, StoreError> {
        self.call(move |connection| {
            Ok(connection.query_row(
                "WITH RECURSIVE ancestry(id,parent_agent_id) AS (
                    SELECT id,parent_agent_id FROM agents WHERE id=?2
                    UNION ALL SELECT p.id,p.parent_agent_id FROM agents p JOIN ancestry a ON p.id=a.parent_agent_id
                 )
                 SELECT EXISTS(
                    SELECT 1 FROM agents viewer JOIN agents subject ON subject.id=?2
                    WHERE viewer.id=?1 AND (viewer.id=subject.id OR
                      (viewer.kind='main' AND EXISTS(SELECT 1 FROM ancestry WHERE id=viewer.id)))
                 )",
                params![viewer_agent_id, subject_agent_id], |row| row.get(0),
            )?)
        }).await
    }

    /// Returns only rows owned by this agent's folder; ephemeral agents have no rows.
    pub async fn agent_memory_bundle(
        &self,
        agent_id: String,
    ) -> Result<Option<AgentMemoryBundle>, StoreError> {
        self.call(move |connection| {
            let agent = connection.query_row(
                "SELECT a.id,COALESCE(a.folder_id,bf.id),a.lifetime,a.state,a.superseded_by
                 FROM agents a LEFT JOIN folders bf ON bf.bot_id=a.bot_id WHERE a.id=?1",
                [&agent_id], |row| Ok((row.get::<_,String>(0)?,row.get::<_,Option<String>>(1)?,row.get::<_,String>(2)?,row.get::<_,String>(3)?,row.get::<_,Option<String>>(4)?)),
            ).optional()?;
            let Some((id, folder_id, lifetime, state, superseded_by)) = agent else { return Ok(None); };
            let read_only = matches!(state.as_str(), "archived" | "retired" | "deleted") || superseded_by.is_some();
            let Some(folder) = folder_id.as_deref() else {
                return Ok(Some(AgentMemoryBundle { agent_id:id, folder_id, lifetime, state, read_only:true, memories:Vec::new(), episodes:Vec::new(), nodes:Vec::new() }));
            };
            let mut statement = connection.prepare(&format!("SELECT {MEMORY_COLUMNS} FROM memories WHERE scope='project' AND folder_id=?1 ORDER BY updated_at_ms DESC,id LIMIT 100"))?;
            let memories = statement.query_map([folder], row_memory)?.collect::<Result<Vec<_>,_>>()?;
            let mut statement = connection.prepare("SELECT id,agent_id,scope,folder_id,conversation_id,group_id,title,summary,source,started_at_ms,ended_at_ms,through_message_id,created_at_ms FROM memory_episodes WHERE agent_id=?1 AND folder_id=?2 ORDER BY ended_at_ms DESC,id LIMIT 100")?;
            let episodes = statement.query_map(params![id,folder], row_episode)?.collect::<Result<Vec<_>,_>>()?;
            let mut statement = connection.prepare("SELECT id,agent_id,scope,folder_id,parent_id,level,title,summary,through_message_id,version,updated_at_ms FROM memory_summary_nodes WHERE agent_id=?1 AND folder_id=?2 ORDER BY level DESC,updated_at_ms DESC,id LIMIT 100")?;
            let nodes = statement.query_map(params![id,folder], row_summary_node)?.collect::<Result<Vec<_>,_>>()?;
            Ok(Some(AgentMemoryBundle { agent_id:id, folder_id, lifetime, state, read_only, memories, episodes, nodes }))
        }).await
    }

    /// The prompt-facing read for a persistent agent. It ranks the agent's own
    /// folder against the current work instead of taking the most recently
    /// updated rows, and keeps at most one relevant episode and the highest
    /// installed summary node so the deterministic tail cannot crowd out the
    /// ranked memories. Store::agent_memory_bundle stays the owner's
    /// unfiltered oversight view.
    pub async fn agent_memory_prompt_read(
        &self,
        agent_id: String,
        prompt: String,
        recent_turns: Vec<String>,
        limit: usize,
    ) -> Result<Option<AgentMemoryBundle>, StoreError> {
        let Some(mut bundle) = self.agent_memory_bundle(agent_id.clone()).await? else {
            return Ok(None);
        };
        let Some(folder_id) = bundle.folder_id.clone() else {
            return Ok(Some(bundle));
        };
        if bundle.lifetime != "persistent" || bundle.read_only {
            return Ok(Some(bundle));
        }
        let mode = self
            .folder_memory_mode(folder_id.clone())
            .await?
            .unwrap_or_else(|| "project_only".into());
        if mode == "off" {
            bundle.memories.clear();
            bundle.episodes.clear();
            bundle.nodes.clear();
            return Ok(Some(bundle));
        }
        let inherit_global = mode == "inherit_global";
        let ranked = self
            .retrieve_memories_with_policy_parts(
                Some(folder_id.clone()),
                inherit_global,
                prompt.clone(),
                recent_turns.clone(),
                limit,
            )
            .await?;
        bundle.memories = ranked
            .into_iter()
            .map(|score| score.item)
            .filter(|item| item.status == "active" && item.origin != "autonomous")
            .collect();
        let terms = memory_terms_parts(&prompt, &recent_turns);
        let (episode, node) = self
            .call(move |connection| {
                let mut statement = connection.prepare(
                    "SELECT id,agent_id,scope,folder_id,conversation_id,group_id,title,summary,source,started_at_ms,ended_at_ms,through_message_id,created_at_ms FROM memory_episodes WHERE agent_id=?1 AND folder_id=?2 ORDER BY ended_at_ms DESC,id DESC LIMIT 16",
                )?;
                let episodes = statement
                    .query_map(params![agent_id, folder_id], row_episode)?
                    .collect::<Result<Vec<_>, _>>()?;
                let episode = episodes
                    .iter()
                    .find(|episode| episode_matches_terms(&terms, episode))
                    .cloned()
                    .or_else(|| episodes.into_iter().next());
                let node = connection
                    .query_row(
                        "SELECT id,agent_id,scope,folder_id,parent_id,level,title,summary,through_message_id,version,updated_at_ms FROM memory_summary_nodes WHERE agent_id=?1 AND folder_id=?2 ORDER BY level DESC,updated_at_ms DESC,id LIMIT 1",
                        params![agent_id, folder_id],
                        row_summary_node,
                    )
                    .optional()?;
                Ok((episode, node))
            })
            .await?;
        bundle.episodes = episode.into_iter().collect();
        bundle.nodes = node.into_iter().collect();
        Ok(Some(bundle))
    }
}

/// True when an episode's own text shares a retrieval term with the prompt.
/// The newest matching episode is preferred; an unrelated prompt falls back to
/// the newest episode rather than dropping the tail entirely.
fn episode_matches_terms(terms: &[String], episode: &AgentMemoryEpisode) -> bool {
    if terms.is_empty() {
        return false;
    }
    let haystack = format!("{} {}", episode.title, episode.summary).to_lowercase();
    terms
        .iter()
        .any(|term| !term.is_empty() && haystack.contains(&term.to_lowercase()))
}

fn bounded_text(value: &str, limit: usize) -> String {
    let mut end = value.len().min(limit);
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    value[..end].to_owned()
}

struct AgentEpisodeInput<'a> {
    agent_id: &'a str,
    source: &'a str,
    source_id: &'a str,
    group_id: Option<&'a str>,
    title: &'a str,
    summary: &'a str,
    started_at_ms: i64,
    ended_at_ms: i64,
    through_message_id: Option<&'a str>,
}

/// Writes deterministic events only for live persistent agents with their own folder.
fn insert_agent_episode(
    transaction: &Transaction<'_>,
    input: AgentEpisodeInput<'_>,
) -> rusqlite::Result<bool> {
    let AgentEpisodeInput {
        agent_id,
        source,
        source_id,
        group_id,
        title,
        summary,
        started_at_ms,
        ended_at_ms,
        through_message_id,
    } = input;
    let ownership = transaction.query_row(
        "SELECT a.lifetime,a.state,a.superseded_by,COALESCE(a.folder_id,bf.id),COALESCE(a.conversation_id,b.conversation_id)
         FROM agents a LEFT JOIN bots b ON b.id=a.bot_id LEFT JOIN folders bf ON bf.bot_id=b.id WHERE a.id=?1",
        [agent_id], |row| Ok((row.get::<_,String>(0)?,row.get::<_,String>(1)?,row.get::<_,Option<String>>(2)?,row.get::<_,Option<String>>(3)?,row.get::<_,Option<String>>(4)?)),
    ).optional()?;
    let Some((lifetime, state, superseded_by, folder_id, conversation_id)) = ownership else {
        return Ok(false);
    };
    if lifetime != "persistent" || state != "active" || superseded_by.is_some() {
        return Ok(false);
    }
    let Some(folder_id) = folder_id else {
        return Ok(false);
    };
    let title = bounded_text(title.trim(), 200);
    let summary = bounded_text(summary.trim(), 4096);
    if title.is_empty() || summary.is_empty() {
        return Ok(false);
    }
    let id = format!("episode:{agent_id}:{source}:{source_id}");
    Ok(transaction.execute(
        "INSERT OR IGNORE INTO memory_episodes(id,agent_id,scope,folder_id,conversation_id,group_id,title,summary,source,started_at_ms,ended_at_ms,through_message_id,created_at_ms)
         VALUES(?1,?2,'project',?3,?4,?5,?6,?7,?8,?9,?10,?11,?10)",
        params![id,agent_id,folder_id,conversation_id,group_id,title,summary,source,started_at_ms.min(ended_at_ms),ended_at_ms,through_message_id],
    )? == 1)
}

pub(super) fn insert_task_episode(
    transaction: &Transaction<'_>,
    item_id: &str,
    result_note: &str,
    now: i64,
) -> rusqlite::Result<bool> {
    let item = transaction.query_row(
        "SELECT assignee_agent_id,group_id,title,result_json,created_at_ms,state,verification,blocked_reason FROM task_items WHERE id=?1",
        [item_id], |row| Ok((
            row.get::<_,Option<String>>(0)?,
            row.get::<_,String>(1)?,
            row.get::<_,String>(2)?,
            row.get::<_,Option<String>>(3)?,
            row.get::<_,i64>(4)?,
            row.get::<_,String>(5)?,
            row.get::<_,String>(6)?,
            row.get::<_,Option<String>>(7)?,
        )),
    ).optional()?;
    let Some((
        Some(agent_id),
        group_id,
        title,
        result_json,
        started_at_ms,
        state,
        verification,
        blocked_reason,
    )) = item
    else {
        return Ok(false);
    };
    // Only stored fields are copied into the episode. A missing field is
    // omitted, never invented, and nothing here calls a provider.
    let stored = result_json
        .as_deref()
        .and_then(|json| serde_json::from_str::<serde_json::Value>(json).ok());
    let stored_text = |key: &str| {
        stored
            .as_ref()
            .and_then(|value| value.get(key))
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    };
    let result = stored_text("summary").unwrap_or_else(|| result_note.trim().to_owned());
    let error_code = stored_text("error_code").or_else(|| stored_text("error"));
    let evidence = stored_text("evidence_excerpt").or_else(|| stored_text("excerpt"));
    let outcome = if state == "done" && verification == "verified" {
        "verified"
    } else {
        state.as_str()
    };
    let mut body = format!("Task {outcome}: {title}");
    if let Some(reason) = blocked_reason
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        body.push_str(&format!("\nReason: {reason}"));
    }
    if !result.is_empty() {
        body.push_str(&format!("\nResult: {result}"));
    }
    if let Some(code) = error_code {
        body.push_str(&format!("\nError: {code}"));
    }
    if let Some(excerpt) = evidence {
        body.push_str(&format!("\nEvidence: {excerpt}"));
    }
    insert_agent_episode(
        transaction,
        AgentEpisodeInput {
            agent_id: &agent_id,
            source: "task",
            source_id: item_id,
            group_id: Some(&group_id),
            title: &title,
            summary: &body,
            started_at_ms,
            ended_at_ms: now,
            through_message_id: None,
        },
    )
}

pub(super) fn insert_wake_episode(
    transaction: &Transaction<'_>,
    wake_id: &str,
    now: i64,
) -> rusqlite::Result<bool> {
    let wake = transaction
        .query_row(
            "SELECT agent_id,reason,started_at_ms,created_at_ms,state FROM agent_wakes WHERE id=?1",
            [wake_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<i64>>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, String>(4)?,
                ))
            },
        )
        .optional()?;
    let Some((agent_id, reason, started_at_ms, created_at_ms, state)) = wake else {
        return Ok(false);
    };
    if state != "completed" {
        return Ok(false);
    }
    let title = format!("Wake: {}", bounded_text(reason.trim(), 180));
    let summary = format!("Wake completed. Trigger: {}", reason.trim());
    insert_agent_episode(
        transaction,
        AgentEpisodeInput {
            agent_id: &agent_id,
            source: "wake",
            source_id: wake_id,
            group_id: None,
            title: &title,
            summary: &summary,
            started_at_ms: started_at_ms.unwrap_or(created_at_ms),
            ended_at_ms: now,
            through_message_id: None,
        },
    )
}

pub(super) fn upsert_conversation_node(
    transaction: &Transaction<'_>,
    conversation_id: &str,
    branch_id: &str,
    through_message_id: Option<&str>,
    title: &str,
    summary: &str,
    now: i64,
) -> rusqlite::Result<()> {
    let owner = transaction.query_row(
        "SELECT a.id,COALESCE(a.folder_id,bf.id) FROM agents a LEFT JOIN bots b ON b.id=a.bot_id LEFT JOIN folders bf ON bf.bot_id=b.id
         WHERE COALESCE(a.conversation_id,b.conversation_id)=?1 AND a.lifetime='persistent' AND a.state NOT IN ('archived','retired','deleted') AND a.superseded_by IS NULL LIMIT 1",
        [conversation_id], |row| Ok((row.get::<_,String>(0)?,row.get::<_,Option<String>>(1)?)),
    ).optional()?;
    let Some((agent_id, Some(folder_id))) = owner else {
        return Ok(());
    };
    let id = format!("summary:conversation:{agent_id}:{conversation_id}:{branch_id}");
    upsert_summary_node(
        transaction,
        SummaryNodeInput {
            id: &id,
            agent_id: &agent_id,
            folder_id: &folder_id,
            parent_id: None,
            level: 1,
            title,
            summary,
            through_message_id,
            now,
        },
    )
}

pub(super) fn upsert_project_node(
    transaction: &Transaction<'_>,
    folder_id: &str,
    summary: &str,
    now: i64,
) -> rusqlite::Result<()> {
    let agent_id = transaction.query_row(
        "SELECT a.id FROM agents a LEFT JOIN folders bf ON bf.bot_id=a.bot_id
         WHERE COALESCE(a.folder_id,bf.id)=?1 AND a.lifetime='persistent' AND a.state NOT IN ('archived','retired','deleted') AND a.superseded_by IS NULL LIMIT 1",
        [folder_id], |row| row.get::<_,String>(0),
    ).optional()?;
    let Some(agent_id) = agent_id else {
        return Ok(());
    };
    let parent_id = transaction.query_row(
        "SELECT id FROM memory_summary_nodes WHERE agent_id=?1 AND folder_id=?2 AND level=1 ORDER BY updated_at_ms DESC,id LIMIT 1",
        params![agent_id,folder_id], |row| row.get::<_,String>(0),
    ).optional()?;
    let id = format!("summary:project:{agent_id}:{folder_id}");
    upsert_summary_node(
        transaction,
        SummaryNodeInput {
            id: &id,
            agent_id: &agent_id,
            folder_id,
            parent_id: parent_id.as_deref(),
            level: 2,
            title: "Project summary",
            summary,
            through_message_id: None,
            now,
        },
    )
}

struct SummaryNodeInput<'a> {
    id: &'a str,
    agent_id: &'a str,
    folder_id: &'a str,
    parent_id: Option<&'a str>,
    level: i64,
    title: &'a str,
    summary: &'a str,
    through_message_id: Option<&'a str>,
    now: i64,
}

fn upsert_summary_node(
    transaction: &Transaction<'_>,
    input: SummaryNodeInput<'_>,
) -> rusqlite::Result<()> {
    let SummaryNodeInput {
        id,
        agent_id,
        folder_id,
        parent_id,
        level,
        title,
        summary,
        through_message_id,
        now,
    } = input;
    let title = bounded_text(title.trim(), 200);
    let summary = bounded_text(summary.trim(), 4096);
    if title.is_empty() || summary.is_empty() {
        return Ok(());
    }
    transaction.execute(
        "INSERT INTO memory_summary_nodes(id,agent_id,scope,folder_id,parent_id,level,title,summary,through_message_id,version,updated_at_ms)
         VALUES(?1,?2,'project',?3,?4,?5,?6,?7,?8,1,?9)
         ON CONFLICT(id) DO UPDATE SET parent_id=excluded.parent_id,title=excluded.title,summary=excluded.summary,through_message_id=excluded.through_message_id,version=memory_summary_nodes.version+1,updated_at_ms=excluded.updated_at_ms",
        params![id,agent_id,folder_id,parent_id,level,title,summary,through_message_id,now],
    )?;
    Ok(())
}

impl Store {
    pub async fn memory_hybrid_enabled(&self) -> Result<bool, StoreError> {
        self.setting_flag("memory_hybrid_enabled", false).await
    }

    pub async fn set_memory_hybrid_enabled(&self, enabled: bool) -> Result<(), StoreError> {
        self.set_setting_flag("memory_hybrid_enabled", enabled)
            .await
    }

    pub async fn memory_second_pass_enabled(&self) -> Result<bool, StoreError> {
        self.setting_flag("memory_second_pass_enabled", true).await
    }

    pub async fn set_memory_second_pass_enabled(&self, enabled: bool) -> Result<(), StoreError> {
        self.set_setting_flag("memory_second_pass_enabled", enabled)
            .await
    }

    pub async fn memory_embedding_model(&self) -> Result<String, StoreError> {
        self.call(|connection| {
            Ok(connection
                .query_row(
                    "SELECT value FROM app_settings WHERE key='memory_embedding_model'",
                    [],
                    |row| row.get(0),
                )
                .optional()?
                .unwrap_or_default())
        })
        .await
    }

    pub async fn set_memory_embedding_model(&self, model: String) -> Result<(), StoreError> {
        if model.len() > 120 {
            return Err(StoreError(
                "Embedding model name must be at most 120 bytes.".into(),
            ));
        }
        self.call(move |connection| {
            connection.execute(
                "INSERT INTO app_settings(key,value) VALUES('memory_embedding_model',?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                [model.trim()],
            )?;
            Ok(())
        }).await
    }
}

/// A large settled agent chat is preserved as a short deterministic continuity event.
pub(super) fn insert_chat_episode(
    transaction: &Transaction<'_>,
    run_id: &str,
    now: i64,
) -> rusqlite::Result<bool> {
    const CHAT_EPISODE_THRESHOLD_BYTES: usize = 96 * 1024;
    let run = transaction.query_row(
        "SELECT r.agent_id,r.task_item_id,r.conversation_id,r.branch_id,r.created_at_ms,r.partial_text,c.title
         FROM runs r JOIN conversations c ON c.id=r.conversation_id WHERE r.id=?1 AND r.status='completed'",
        [run_id], |row| Ok((row.get::<_,Option<String>>(0)?,row.get::<_,Option<String>>(1)?,row.get::<_,String>(2)?,row.get::<_,String>(3)?,row.get::<_,i64>(4)?,row.get::<_,String>(5)?,row.get::<_,String>(6)?)),
    ).optional()?;
    let Some((
        Some(agent_id),
        None,
        conversation_id,
        branch_id,
        started_at_ms,
        text,
        conversation_title,
    )) = run
    else {
        return Ok(false);
    };
    if text.len() < CHAT_EPISODE_THRESHOLD_BYTES {
        return Ok(false);
    }
    let through_message_id = transaction.query_row(
        "SELECT id FROM messages WHERE conversation_id=?1 AND branch_id=?2 AND role='assistant' ORDER BY created_at_ms DESC,id DESC LIMIT 1",
        params![conversation_id,branch_id], |row| row.get::<_,String>(0),
    ).optional()?;
    let excerpt = bounded_text(text.trim(), 3_500);
    let summary =
        format!("Large chat run crossed the 96 KiB text threshold. Result excerpt: {excerpt}");
    let title = format!("Large chat run: {conversation_title}");
    insert_agent_episode(
        transaction,
        AgentEpisodeInput {
            agent_id: &agent_id,
            source: "chat",
            source_id: run_id,
            group_id: None,
            title: &title,
            summary: &summary,
            started_at_ms,
            ended_at_ms: now,
            through_message_id: through_message_id.as_deref(),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    async fn agents() -> (
        tempfile::TempDir,
        Store,
        AgentRecord,
        AgentRecord,
        AgentRecord,
    ) {
        let directory = tempdir().unwrap();
        let store = Store::open(directory.path().join("agent-memory.sqlite"))
            .await
            .unwrap();
        let bot = store.create_bot(Some("Memory root".into())).await.unwrap();
        let root = store
            .list_agents(None)
            .await
            .unwrap()
            .into_iter()
            .find(|node| node.agent.bot_id.as_deref() == Some(bot.id.as_str()))
            .unwrap()
            .agent;
        store
            .update_agent(
                root.id.clone(),
                AgentPatch {
                    slot_budget: Some(5),
                    daily_token_budget: Some(50_000),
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
                name: "Persistent lead".into(),
                instructions: None,
                slot_budget: 1,
                daily_token_budget: 0,
                model_connection_id: None,
                model_id: None,
            })
            .await
            .unwrap();
        let ephemeral = store
            .create_agent(NewAgent {
                kind: "subagent".into(),
                parent_agent_id: root.id.clone(),
                lifetime: "ephemeral".into(),
                name: "Ephemeral child".into(),
                instructions: None,
                slot_budget: 0,
                daily_token_budget: 0,
                model_connection_id: None,
                model_id: None,
            })
            .await
            .unwrap();
        (directory, store, root, lead, ephemeral)
    }

    #[tokio::test]
    async fn migration_settings_and_agent_folder_policy_are_scoped() {
        let (_directory, store, root, lead, ephemeral) = agents().await;
        let (version, mode) = store
            .call({
                let folder = lead.folder_id.clone().unwrap();
                move |connection| {
                    Ok((
                        connection
                            .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))?,
                        connection.query_row(
                            "SELECT memory_mode FROM folders WHERE id=?1",
                            [folder],
                            |row| row.get::<_, String>(0),
                        )?,
                    ))
                }
            })
            .await
            .unwrap();
        assert_eq!(version, super::SCHEMA_VERSION);
        assert_eq!(mode, "project_only");
        assert!(lead.folder_id.is_some());
        assert!(ephemeral.folder_id.is_none());
        assert!(!store.memory_hybrid_enabled().await.unwrap());
        assert!(store.memory_second_pass_enabled().await.unwrap());
        assert_eq!(store.memory_embedding_model().await.unwrap(), "");
        assert!(
            store
                .can_view_agent_memory(root.id.clone(), lead.id.clone())
                .await
                .unwrap()
        );
        assert!(
            !store
                .can_view_agent_memory(lead.id.clone(), ephemeral.id.clone())
                .await
                .unwrap()
        );
        let ephemeral_memory = store
            .agent_memory_bundle(ephemeral.id.clone())
            .await
            .unwrap()
            .unwrap();
        assert!(
            ephemeral_memory.memories.is_empty()
                && ephemeral_memory.episodes.is_empty()
                && ephemeral_memory.nodes.is_empty()
        );
    }

    #[tokio::test]
    async fn episodes_are_bounded_idempotent_and_cascade_with_the_agent() {
        let (_directory, store, _root, lead, _ephemeral) = agents().await;
        let id = format!("episode:{}:task:item-1", lead.id);
        let inserted=store.call({
            let id=lead.id.clone();
            move |connection| {
                let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
                let first=insert_agent_episode(&tx,AgentEpisodeInput{agent_id:&id,source:"task",source_id:"item-1",group_id:None,title:"Finished task",summary:&"x".repeat(5000),started_at_ms:10,ended_at_ms:20,through_message_id:None})?;
                let second=insert_agent_episode(&tx,AgentEpisodeInput{agent_id:&id,source:"task",source_id:"item-1",group_id:None,title:"Finished task",summary:"retry",started_at_ms:10,ended_at_ms:20,through_message_id:None})?;
                tx.execute("INSERT INTO memory_embeddings(kind,ref_id,model,dim,vector,created_at_ms) VALUES('episode',?1,'test-model',8,?2,20)",params![format!("episode:{id}:task:item-1"),vec![0_u8;32]])?;
                tx.commit()?;
                Ok((first,second))
            }
        }).await.unwrap();
        assert_eq!(inserted, (true, false));
        let bundle = store
            .agent_memory_bundle(lead.id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(bundle.episodes.len(), 1);
        assert!(bundle.episodes[0].summary.len() <= 4096);
        store
            .call({
                let id = lead.id.clone();
                move |connection| {
                    connection.execute("DELETE FROM agents WHERE id=?1", [id])?;
                    Ok(())
                }
            })
            .await
            .unwrap();
        let leftovers = store
            .call({
                let episode = id.clone();
                move |connection| {
                    connection
                        .query_row(
                            "SELECT count(*) FROM memory_embeddings WHERE ref_id=?1",
                            [episode],
                            |row| row.get::<_, i64>(0),
                        )
                        .map_err(Into::into)
                }
            })
            .await
            .unwrap();
        assert_eq!(leftovers, 0);
    }

    #[tokio::test]
    async fn completed_agent_chat_run_writes_chat_episode() {
        let (_directory, store, _root, lead, _ephemeral) = agents().await;
        let conversation_id = lead.conversation_id.clone().unwrap();
        let started = store
            .begin_run(BeginRun {
                scheduled_task_run_id: None,
                conversation_id: conversation_id.clone(),
                user_content: "Explain local storage".into(),
                tool: None,
                attachments: vec![],
                evidence_ids: vec![],
                model_connection_id: "connection-a".into(),
                model_id: "model-a".into(),
            })
            .await
            .unwrap();
        let run_agent_id = store
            .call({
                let run_id = started.run.id.clone();
                move |connection| {
                    connection
                        .query_row("SELECT agent_id FROM runs WHERE id=?1", [&run_id], |row| {
                            row.get::<_, Option<String>>(0)
                        })
                        .map_err(Into::into)
                }
            })
            .await
            .unwrap();
        assert_eq!(run_agent_id.as_deref(), Some(lead.id.as_str()));

        let final_text = "x".repeat(96 * 1024 + 1);
        let appended = store
            .append_event(GenerationEvent {
                version: GENERATION_EVENT_VERSION,
                run_id: started.run.id.clone(),
                sequence: 1,
                event: GenerationEventKind::Completed {
                    finish_reason: Some("stop".into()),
                    final_text: Some(final_text),
                    research_paper: None,
                    gaps: vec![],
                },
            })
            .await
            .unwrap();
        assert!(appended.inserted);

        let conversation = store
            .get_conversation(conversation_id)
            .await
            .unwrap()
            .unwrap();
        assert!(conversation.messages.iter().any(|message| {
            message.role == "assistant" && message.branch_id == started.run.branch_id
        }));

        let bundle = store
            .agent_memory_bundle(lead.id.clone())
            .await
            .unwrap()
            .unwrap();
        let episode = bundle
            .episodes
            .iter()
            .find(|episode| episode.agent_id == lead.id && episode.source == "chat")
            .expect("the completed agent run wrote a chat episode");
        assert_eq!(episode.agent_id, lead.id);
        assert_eq!(episode.source, "chat");
        assert_eq!(
            episode.id,
            format!("episode:{}:chat:{}", lead.id, started.run.id)
        );
    }

    #[tokio::test]
    async fn accepted_compaction_versions_level_one_and_level_two_nodes_with_caps() {
        let (_directory, store, _root, lead, _ephemeral) = agents().await;
        let conversation = lead.conversation_id.clone().unwrap();
        let branch = store
            .call({
                let conversation = conversation.clone();
                move |connection| {
                    connection
                        .query_row(
                            "SELECT selected_branch_id FROM conversations WHERE id=?1",
                            [conversation],
                            |row| row.get::<_, String>(0),
                        )
                        .map_err(Into::into)
                }
            })
            .await
            .unwrap();
        let summary = "A stable summary about durable project context.".to_owned();
        for _ in 0..2 {
            assert!(matches!(
                store
                    .apply_conversation_summary(
                        conversation.clone(),
                        branch.clone(),
                        None,
                        summary.clone(),
                        1,
                        6
                    )
                    .await
                    .unwrap(),
                SummaryUpdate::Written(_)
            ));
        }
        let folder = lead.folder_id.clone().unwrap();
        let long_summary = "project-context ".repeat(350);
        for _ in 0..2 {
            assert!(matches!(
                store
                    .apply_project_summary(folder.clone(), long_summary.clone(), 1, 6)
                    .await
                    .unwrap(),
                SummaryUpdate::Written(_)
            ));
        }
        let bundle = store
            .agent_memory_bundle(lead.id.clone())
            .await
            .unwrap()
            .unwrap();
        let one = bundle.nodes.iter().find(|node| node.level == 1).unwrap();
        let two = bundle.nodes.iter().find(|node| node.level == 2).unwrap();
        assert_eq!(one.version, 2);
        assert_eq!(two.version, 2);
        assert!(one.summary.len() <= 4096 && two.summary.len() <= 4096);
        assert_eq!(two.parent_id.as_deref(), Some(one.id.as_str()));
    }

    #[tokio::test]
    async fn agent_memory_defaults_keep_lexical_retrieval_gate_closed() {
        let (_directory, store, _root, _lead, _ephemeral) = agents().await;
        store.set_memory_hybrid_enabled(false).await.unwrap();
        store
            .set_memory_embedding_model("local-model".into())
            .await
            .unwrap();
        store.set_memory_second_pass_enabled(false).await.unwrap();
        assert!(!store.memory_hybrid_enabled().await.unwrap());
        assert_eq!(store.memory_embedding_model().await.unwrap(), "local-model");
        assert!(!store.memory_second_pass_enabled().await.unwrap());
    }

    fn project_memory(folder_id: &str, title: &str, content: &str) -> NewMemory {
        NewMemory {
            scope: "project".into(),
            folder_id: Some(folder_id.into()),
            kind: "fact".into(),
            title: title.into(),
            content: content.into(),
            retrieval_keys: None,
            confidence: Some(0.9),
            importance: Some(3),
            sensitivity: None,
            pinned: Some(false),
            origin: Some("manual".into()),
            entities: Vec::new(),
            source_conversation_id: None,
            source_message_id: None,
            source_run_id: None,
            source_label: None,
            source_excerpt: None,
            evidence_role: None,
        }
    }

    #[tokio::test]
    async fn prompt_read_ranks_an_older_match_over_a_newer_distractor() {
        let (_directory, store, _root, lead, _ephemeral) = agents().await;
        let folder = lead.folder_id.clone().unwrap();
        let matching = store
            .create_memory(project_memory(
                &folder,
                "Postgres migration",
                "The service moved to PostgreSQL 16 for the reporting queue.",
            ))
            .await
            .unwrap();
        let distractor = store
            .create_memory(project_memory(
                &folder,
                "Office lease",
                "The office lease renews in March.",
            ))
            .await
            .unwrap();
        let now = now_ms();
        let older = now - 2 * 86_400_000;
        store
            .call({
                let matching = matching.id.clone();
                let distractor = distractor.id.clone();
                move |connection| {
                    connection.execute(
                        "UPDATE memories SET created_at_ms=?2,updated_at_ms=?2 WHERE id=?1",
                        params![matching, older],
                    )?;
                    connection.execute(
                        "UPDATE memories SET created_at_ms=?2,updated_at_ms=?2 WHERE id=?1",
                        params![distractor, now],
                    )?;
                    Ok(())
                }
            })
            .await
            .unwrap();
        let recent = store
            .agent_memory_bundle(lead.id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            recent.memories.first().map(|item| item.id.as_str()),
            Some(distractor.id.as_str()),
            "the oversight bundle stays recency-ordered"
        );
        let ranked = store
            .agent_memory_prompt_read(
                lead.id.clone(),
                "postgres migration reporting".into(),
                Vec::new(),
                8,
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            ranked.memories.first().map(|item| item.id.as_str()),
            Some(matching.id.as_str())
        );
        assert!(
            !ranked.memories.iter().any(|item| item.id == distractor.id),
            "an unrelated newer row must not ride along"
        );
    }

    #[tokio::test]
    async fn prompt_read_keeps_siblings_global_and_ephemeral_out() {
        let (_directory, store, root, lead, ephemeral) = agents().await;
        let sibling = store
            .create_agent(NewAgent {
                kind: "lead".into(),
                parent_agent_id: root.id.clone(),
                lifetime: "persistent".into(),
                name: "Sibling lead".into(),
                instructions: None,
                slot_budget: 1,
                daily_token_budget: 0,
                model_connection_id: None,
                model_id: None,
            })
            .await
            .unwrap();
        let own_folder = lead.folder_id.clone().unwrap();
        let own = store
            .create_memory(project_memory(
                &own_folder,
                "Quartz reporting",
                "Quartz reporting runs nightly.",
            ))
            .await
            .unwrap();
        let sibling_item = store
            .create_memory(project_memory(
                sibling.folder_id.as_deref().unwrap(),
                "Quartz reporting sibling",
                "Quartz reporting sibling notes.",
            ))
            .await
            .unwrap();
        let global = store
            .create_memory(NewMemory {
                scope: "global".into(),
                folder_id: None,
                kind: "fact".into(),
                title: "Quartz reporting global".into(),
                content: "Quartz reporting global notes.".into(),
                retrieval_keys: None,
                confidence: Some(0.9),
                importance: Some(3),
                sensitivity: None,
                pinned: Some(false),
                origin: Some("manual".into()),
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
        let ranked = store
            .agent_memory_prompt_read(lead.id.clone(), "quartz reporting".into(), Vec::new(), 8)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            ranked
                .memories
                .iter()
                .map(|item| item.id.clone())
                .collect::<Vec<_>>(),
            vec![own.id.clone()]
        );
        assert!(
            !ranked
                .memories
                .iter()
                .any(|item| item.id == sibling_item.id || item.id == global.id)
        );
        let empty = store
            .agent_memory_prompt_read(
                ephemeral.id.clone(),
                "quartz reporting".into(),
                Vec::new(),
                8,
            )
            .await
            .unwrap()
            .unwrap();
        assert!(empty.memories.is_empty() && empty.episodes.is_empty() && empty.nodes.is_empty());
    }

    #[tokio::test]
    async fn prompt_read_keeps_one_relevant_episode_and_the_highest_node() {
        let (_directory, store, _root, lead, _ephemeral) = agents().await;
        let folder = lead.folder_id.clone().unwrap();
        store
            .call({
                let agent = lead.id.clone();
                let folder = folder.clone();
                move |connection| {
                    let transaction =
                        connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
                    for (source_id, title, summary, ended_at_ms) in [
                        (
                            "old",
                            "Quarterly report",
                            "Postgres migration notes for the reporting queue",
                            10,
                        ),
                        ("new", "Office move", "The office lease renews in March", 20),
                        (
                            "mid",
                            "Deploy checklist",
                            "Deploy checklist for the staging cluster",
                            15,
                        ),
                    ] {
                        insert_agent_episode(
                            &transaction,
                            AgentEpisodeInput {
                                agent_id: &agent,
                                source: "task",
                                source_id,
                                group_id: None,
                                title,
                                summary,
                                started_at_ms: 1,
                                ended_at_ms,
                                through_message_id: None,
                            },
                        )?;
                    }
                    for (id, level, title) in [
                        ("node-one", 1, "Conversation summary"),
                        ("node-two", 2, "Project summary"),
                    ] {
                        upsert_summary_node(
                            &transaction,
                            SummaryNodeInput {
                                id,
                                agent_id: &agent,
                                folder_id: &folder,
                                parent_id: None,
                                level,
                                title,
                                summary: "A durable project summary.",
                                through_message_id: None,
                                now: level,
                            },
                        )?;
                    }
                    transaction.commit()?;
                    Ok(())
                }
            })
            .await
            .unwrap();
        let bundle = store
            .agent_memory_prompt_read(lead.id.clone(), "postgres reporting".into(), Vec::new(), 8)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(bundle.episodes.len(), 1);
        assert_eq!(bundle.episodes[0].title, "Quarterly report");
        assert_eq!(bundle.nodes.len(), 1);
        assert_eq!(bundle.nodes[0].level, 2);
    }
}
