//! Agent-owned episodic and summary memory, kept separate from task groups.
use super::*;
use rusqlite::{OptionalExtension, Transaction, TransactionBehavior, params};

type AwarenessFacetEntry = ((String, String, String), (i64, i64));
type AwarenessFacetGroups = std::collections::BTreeMap<(String, String), Vec<AwarenessFacetEntry>>;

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
    pub cold_at_ms: Option<i64>,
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
    pub cold_at_ms: Option<i64>,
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
        cold_at_ms: row.get(13)?,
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
        cold_at_ms: row.get(11)?,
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
            let mut statement = connection.prepare("SELECT id,agent_id,scope,folder_id,conversation_id,group_id,title,summary,source,started_at_ms,ended_at_ms,through_message_id,created_at_ms,cold_at_ms FROM memory_episodes WHERE agent_id=?1 AND folder_id=?2 ORDER BY ended_at_ms DESC,id LIMIT 100")?;
            let episodes = statement.query_map(params![id,folder], row_episode)?.collect::<Result<Vec<_>,_>>()?;
            let mut statement = connection.prepare("SELECT id,agent_id,scope,folder_id,parent_id,level,title,summary,through_message_id,version,updated_at_ms,cold_at_ms FROM memory_summary_nodes WHERE agent_id=?1 AND folder_id=?2 ORDER BY level DESC,updated_at_ms DESC,id LIMIT 100")?;
            let nodes = statement.query_map(params![id,folder], row_summary_node)?.collect::<Result<Vec<_>,_>>()?;
            Ok(Some(AgentMemoryBundle { agent_id:id, folder_id, lifetime, state, read_only, memories, episodes, nodes }))
        }).await
    }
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
        "SELECT assignee_agent_id,group_id,title,result_json,created_at_ms FROM task_items WHERE id=?1",
        [item_id], |row| Ok((row.get::<_,Option<String>>(0)?,row.get::<_,String>(1)?,row.get::<_,String>(2)?,row.get::<_,Option<String>>(3)?,row.get::<_,i64>(4)?)),
    ).optional()?;
    let Some((Some(agent_id), group_id, title, result_json, started_at_ms)) = item else {
        return Ok(false);
    };
    let result = result_json
        .as_deref()
        .and_then(|json| serde_json::from_str::<serde_json::Value>(json).ok())
        .and_then(|value| {
            value
                .get("summary")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        })
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| result_note.trim().to_owned());
    let body = if result.is_empty() {
        format!("Task verified: {title}")
    } else {
        format!("Task verified: {title}\nResult: {result}")
    };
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
    pub async fn memory_retrieval_v5_enabled(&self) -> Result<bool, StoreError> {
        self.setting_flag("memory_retrieval_v5", false).await
    }

    pub async fn set_memory_retrieval_v5_enabled(&self, enabled: bool) -> Result<(), StoreError> {
        self.set_setting_flag("memory_retrieval_v5", enabled).await
    }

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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MemorySubject {
    Chat,
    Agent { agent_id: String },
    Bot { agent_id: String },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MemoryAwarenessPolicy {
    pub subject: MemorySubject,
    pub folder_id: Option<String>,
    pub inherit_global: bool,
    pub memory_enabled: bool,
    pub incognito: bool,
    pub paused: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MemoryAwarenessCursorOwner {
    pub owner_kind: String,
    pub owner_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MemoryAwarenessCount {
    pub artifact: String,
    pub status: String,
    pub item_count: i64,
    pub cold_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MemoryAwarenessFacet {
    pub artifact: String,
    pub facet: String,
    pub item_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MemoryAwarenessUpperBound {
    pub scope_key: String,
    pub updated_at_ms: i64,
    pub id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MemoryAwareness {
    pub scope_keys: Vec<String>,
    pub totals: Vec<MemoryAwarenessCount>,
    pub topics: Vec<MemoryAwarenessFacet>,
    pub entities: Vec<MemoryAwarenessFacet>,
    pub total_items: i64,
    pub cold_items: i64,
    pub in_context_items: i64,
    pub hidden_items: i64,
    pub quarantined_items: i64,
    pub changes_since_cursor: Option<i64>,
    pub stale: bool,
    pub upper_bounds: Vec<MemoryAwarenessUpperBound>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MemoryUnifiedFilter {
    pub query: Option<String>,
    pub object_type: Option<String>,
    pub kind: Option<String>,
    pub status: Option<String>,
    pub topic: Option<String>,
    pub since_ms: Option<i64>,
    pub limit: usize,
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MemoryUnifiedItem {
    pub id: String,
    pub object_type: String,
    pub title: String,
    pub snippet: String,
    pub status: Option<String>,
    pub kind: Option<String>,
    pub updated_at_ms: i64,
    pub source_label: Option<String>,
    pub cold: bool,
    pub cold_at_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MemoryUnifiedPage {
    pub items: Vec<MemoryUnifiedItem>,
    pub total: i64,
    pub next_cursor: Option<String>,
    pub snapshot_upper_bound_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", content = "record", rename_all = "snake_case")]
pub enum MemoryUnifiedRecord {
    Fact(Box<MemoryItem>),
    Episode(AgentMemoryEpisode),
    Summary(AgentMemorySummaryNode),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentMemoryContextItem {
    pub id: String,
    pub object_type: String,
    pub title: String,
    pub text: String,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentMemoryContext {
    pub agent_id: String,
    pub folder_id: String,
    pub awareness: Option<MemoryAwareness>,
    pub items: Vec<AgentMemoryContextItem>,
    pub rendered_bytes: usize,
}

fn normalize_awareness_facet(value: &str) -> Option<String> {
    let line = value.split_whitespace().collect::<Vec<_>>().join(" ");
    let normalized = line
        .chars()
        .flat_map(char::to_lowercase)
        .filter(|ch| !ch.is_control())
        .collect::<String>();
    let trimmed = normalized.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut end = trimmed.len().min(64);
    while !trimmed.is_char_boundary(end) {
        end -= 1;
    }
    let result = trimmed[..end].to_owned();
    (!result.is_empty()).then_some(result)
}

fn topic_terms(title: &str, body: &str) -> Vec<String> {
    let mut terms = std::collections::BTreeSet::new();
    for token in title
        .split(|ch: char| !ch.is_alphanumeric())
        .chain(body.split(|ch: char| !ch.is_alphanumeric()))
    {
        let token = token.trim();
        if token.chars().count() < 3 || token.chars().count() > 40 {
            continue;
        }
        if let Some(value) = normalize_awareness_facet(token) {
            terms.insert(value);
        }
        if terms.len() >= 6 {
            break;
        }
    }
    terms.into_iter().collect()
}

fn validate_cursor_owner(owner: &MemoryAwarenessCursorOwner) -> Result<(), StoreError> {
    if !matches!(owner.owner_kind.as_str(), "bot" | "agent" | "conversation")
        || owner.owner_id.is_empty()
        || owner.owner_id.len() > 200
    {
        return Err(StoreError("Invalid memory awareness cursor owner.".into()));
    }
    Ok(())
}

fn awareness_folder(
    connection: &Connection,
    policy: &MemoryAwarenessPolicy,
) -> Result<Option<String>, StoreError> {
    if !policy.memory_enabled || policy.incognito || policy.paused {
        return Ok(None);
    }
    match &policy.subject {
        MemorySubject::Chat => {
            if let Some(folder) = policy.folder_id.as_deref() {
                let exists: bool = connection.query_row(
                    "SELECT EXISTS(SELECT 1 FROM folders WHERE id=?1)",
                    [folder],
                    |row| row.get(0),
                )?;
                Ok(exists.then(|| folder.to_owned()))
            } else {
                Ok(None)
            }
        }
        MemorySubject::Agent { agent_id } | MemorySubject::Bot { agent_id } => {
            let actual: Option<String> = connection.query_row(
                "SELECT COALESCE(a.folder_id,bf.id) FROM agents a LEFT JOIN bots b ON b.id=a.bot_id LEFT JOIN folders bf ON bf.bot_id=b.id WHERE a.id=?1",
                [agent_id], |row| row.get(0),
            ).optional()?.flatten();
            if actual.is_some() && actual == policy.folder_id {
                Ok(actual)
            } else {
                Ok(None)
            }
        }
    }
}

fn effective_memory_scopes(
    policy: &MemoryAwarenessPolicy,
    folder: Option<&str>,
) -> Vec<(String, Option<String>)> {
    match &policy.subject {
        MemorySubject::Chat => match folder {
            Some(folder) => {
                let mut scopes = vec![(format!("project:{folder}"), Some(folder.to_owned()))];
                if policy.inherit_global {
                    scopes.push(("global".into(), None));
                }
                scopes
            }
            None => vec![("global".into(), None)],
        },
        MemorySubject::Agent { .. } => folder
            .map(|folder| vec![(format!("project:{folder}"), Some(folder.to_owned()))])
            .unwrap_or_default(),
        MemorySubject::Bot { .. } => folder
            .map(|folder| {
                let mut scopes = vec![(format!("project:{folder}"), Some(folder.to_owned()))];
                if policy.inherit_global {
                    scopes.push(("global".into(), None));
                }
                scopes
            })
            .unwrap_or_default(),
    }
}

fn awareness_count_for_scope(
    connection: &Connection,
    policy: &MemoryAwarenessPolicy,
    scope_key: &str,
    artifact: &str,
    status: &str,
) -> Result<i64, StoreError> {
    let agent = match &policy.subject {
        MemorySubject::Agent { agent_id } | MemorySubject::Bot { agent_id } => {
            Some(agent_id.as_str())
        }
        MemorySubject::Chat => None,
    };
    if artifact == "fact" {
        return Ok(connection.query_row(
            "SELECT COALESCE(item_count,0) FROM memory_awareness_scopes WHERE scope_key=?1 AND artifact=?2 AND status=?3",
            params![scope_key,artifact,status], |row| row.get(0),
        ).optional()?.unwrap_or(0));
    }
    if agent.is_none() {
        return Ok(0);
    }
    let (table, timestamp) = match artifact {
        "episode" => ("memory_episodes", "ended_at_ms"),
        "summary" => ("memory_summary_nodes", "updated_at_ms"),
        _ => return Ok(0),
    };
    let folder = scope_key.strip_prefix("project:").unwrap_or("");
    let sql = format!("SELECT count(*) FROM {table} WHERE agent_id=?1 AND folder_id=?2");
    let _ = (timestamp, status);
    Ok(connection.query_row(&sql, params![agent, folder], |row| row.get(0))?)
}

fn awareness_cold_count_for_scope(
    connection: &Connection,
    policy: &MemoryAwarenessPolicy,
    scope_key: &str,
    artifact: &str,
) -> Result<i64, StoreError> {
    if artifact == "fact" {
        return Ok(connection.query_row(
            "SELECT COALESCE(cold_count,0) FROM memory_awareness_scopes WHERE scope_key=?1 AND artifact='fact' AND status='active'",
            [scope_key], |row| row.get(0),
        ).optional()?.unwrap_or(0));
    }
    let agent = match &policy.subject {
        MemorySubject::Agent { agent_id } | MemorySubject::Bot { agent_id } => agent_id.as_str(),
        MemorySubject::Chat => return Ok(0),
    };
    let table = match artifact {
        "episode" => "memory_episodes",
        "summary" => "memory_summary_nodes",
        _ => return Ok(0),
    };
    let folder = scope_key.strip_prefix("project:").unwrap_or("");
    let sql = format!(
        "SELECT count(*) FROM {table} WHERE agent_id=?1 AND folder_id=?2 AND cold_at_ms IS NOT NULL"
    );
    Ok(connection.query_row(&sql, params![agent, folder], |row| row.get(0))?)
}

fn memory_scope_key(scope: &str, folder_id: Option<&str>) -> Option<String> {
    match (scope, folder_id) {
        ("global", None) => Some("global".into()),
        ("project", Some(folder)) => Some(format!("project:{folder}")),
        _ => None,
    }
}

fn effective_scope_contains(
    scopes: &[(String, Option<String>)],
    scope: &str,
    folder_id: Option<&str>,
) -> bool {
    memory_scope_key(scope, folder_id)
        .is_some_and(|key| scopes.iter().any(|(scope_key, _)| scope_key == &key))
}

fn memory_id_visible(
    connection: &Connection,
    policy: &MemoryAwarenessPolicy,
    scopes: &[(String, Option<String>)],
    folder: Option<&str>,
    supplied: &str,
) -> Result<bool, StoreError> {
    let (prefix, id) = supplied.split_once(':').unwrap_or(("fact", supplied));
    match prefix {
        "mem" | "fact" => {
            let record = connection
                .query_row(
                    "SELECT scope,folder_id,status FROM memories WHERE id=?1",
                    [id],
                    |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, Option<String>>(1)?,
                            row.get::<_, String>(2)?,
                        ))
                    },
                )
                .optional()?;
            let Some((scope, item_folder, status)) = record else {
                return Ok(false);
            };
            Ok(status != "quarantined"
                && effective_scope_contains(scopes, &scope, item_folder.as_deref()))
        }
        "episode" | "summary" => {
            let Some(agent) = (match &policy.subject {
                MemorySubject::Agent { agent_id } | MemorySubject::Bot { agent_id } => {
                    Some(agent_id.as_str())
                }
                _ => None,
            }) else {
                return Ok(false);
            };
            let table = if prefix == "episode" {
                "memory_episodes"
            } else {
                "memory_summary_nodes"
            };
            let sql = format!(
                "SELECT scope,folder_id FROM {table} WHERE id=?1 AND agent_id=?2 AND folder_id=?3"
            );
            let record: Option<(String, Option<String>)> = connection
                .query_row(&sql, params![id, agent, folder], |row| {
                    Ok((row.get(0)?, row.get(1)?))
                })
                .optional()?;
            Ok(record.is_some_and(|(scope, item_folder)| {
                effective_scope_contains(scopes, &scope, item_folder.as_deref())
            }))
        }
        _ => Ok(false),
    }
}

fn awareness_latest_row(
    connection: &Connection,
    policy: &MemoryAwarenessPolicy,
    scope_key: &str,
    artifact: &str,
) -> Result<Option<(String, i64)>, StoreError> {
    let folder = scope_key.strip_prefix("project:");
    let agent = match &policy.subject {
        MemorySubject::Agent { agent_id } | MemorySubject::Bot { agent_id } => {
            Some(agent_id.as_str())
        }
        MemorySubject::Chat => None,
    };
    let mut latest: Option<(String, i64)> = None;
    match artifact {
        "fact" => {
            for status in ["active", "superseded"] {
                // Split global and project lookups so SQLite can read the
                // ordered covering index directly instead of building a
                // MULTI-INDEX OR union and sorting every matching row.
                let row: Option<(String, i64)> = match folder {
                    Some(folder) => connection
                        .query_row(
                            "SELECT id,updated_at_ms FROM memories
                             WHERE scope='project' AND folder_id=?1 AND status=?2
                             ORDER BY updated_at_ms DESC,id DESC LIMIT 1",
                            params![folder, status],
                            |row| Ok((row.get(0)?, row.get(1)?)),
                        )
                        .optional()?,
                    None => connection
                        .query_row(
                            "SELECT id,updated_at_ms FROM memories
                             WHERE scope='global' AND folder_id IS NULL AND status=?1
                             ORDER BY updated_at_ms DESC,id DESC LIMIT 1",
                            params![status],
                            |row| Ok((row.get(0)?, row.get(1)?)),
                        )
                        .optional()?,
                };
                if row.as_ref().is_some_and(|candidate| {
                    latest.as_ref().is_none_or(|current| {
                        (candidate.1, candidate.0.as_str()) > (current.1, current.0.as_str())
                    })
                }) {
                    latest = row;
                }
            }
        }
        "episode" if agent.is_some() => {
            latest = connection
                .query_row(
                    "SELECT id,ended_at_ms FROM memory_episodes
                     WHERE agent_id=?1 AND folder_id=?2 ORDER BY ended_at_ms DESC,id DESC LIMIT 1",
                    params![agent, folder],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
        }
        "summary" if agent.is_some() => {
            latest = connection
                .query_row(
                    "SELECT id,updated_at_ms FROM memory_summary_nodes
                     WHERE agent_id=?1 AND folder_id=?2 ORDER BY updated_at_ms DESC,id DESC LIMIT 1",
                    params![agent, folder],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
        }
        _ => {}
    }
    Ok(latest)
}

fn awareness_count_in_range(
    connection: &Connection,
    policy: &MemoryAwarenessPolicy,
    scope_key: &str,
    artifact: &str,
    cursor_at: i64,
    cursor_id: &str,
    upper: &MemoryAwarenessUpperBound,
) -> Result<i64, StoreError> {
    let folder = scope_key.strip_prefix("project:");
    let agent = match &policy.subject {
        MemorySubject::Agent { agent_id } | MemorySubject::Bot { agent_id } => {
            Some(agent_id.as_str())
        }
        MemorySubject::Chat => None,
    };
    let count = match artifact {
        "fact" => match folder {
            Some(folder) => connection.query_row(
                "SELECT count(*) FROM memories
                 WHERE status IN ('active','superseded')
                   AND scope='project' AND folder_id=?1
                   AND (updated_at_ms>?2 OR (updated_at_ms=?2 AND id>?3))
                   AND (updated_at_ms<?4 OR (updated_at_ms=?4 AND id<=?5))",
                params![folder, cursor_at, cursor_id, upper.updated_at_ms, upper.id],
                |row| row.get::<_, i64>(0),
            )?,
            None => connection.query_row(
                "SELECT count(*) FROM memories
                 WHERE status IN ('active','superseded')
                   AND scope='global' AND folder_id IS NULL
                   AND (updated_at_ms>?1 OR (updated_at_ms=?1 AND id>?2))
                   AND (updated_at_ms<?3 OR (updated_at_ms=?3 AND id<=?4))",
                params![cursor_at, cursor_id, upper.updated_at_ms, upper.id],
                |row| row.get::<_, i64>(0),
            )?,
        },
        "episode" if agent.is_some() => connection.query_row(
            "SELECT count(*) FROM memory_episodes WHERE agent_id=?1 AND folder_id=?2
               AND (ended_at_ms>?3 OR (ended_at_ms=?3 AND id>?4))
               AND (ended_at_ms<?5 OR (ended_at_ms=?5 AND id<=?6))",
            params![
                agent,
                folder,
                cursor_at,
                cursor_id,
                upper.updated_at_ms,
                upper.id
            ],
            |row| row.get::<_, i64>(0),
        )?,
        "summary" if agent.is_some() => connection.query_row(
            "SELECT count(*) FROM memory_summary_nodes WHERE agent_id=?1 AND folder_id=?2
               AND (updated_at_ms>?3 OR (updated_at_ms=?3 AND id>?4))
               AND (updated_at_ms<?5 OR (updated_at_ms=?5 AND id<=?6))",
            params![
                agent,
                folder,
                cursor_at,
                cursor_id,
                upper.updated_at_ms,
                upper.id
            ],
            |row| row.get::<_, i64>(0),
        )?,
        _ => 0,
    };
    Ok(count)
}

fn awareness_upper_bound(
    connection: &Connection,
    policy: &MemoryAwarenessPolicy,
    scope_key: &str,
) -> Result<MemoryAwarenessUpperBound, StoreError> {
    let mut latest: Option<(String, i64)> = None;
    for artifact in ["fact", "episode", "summary"] {
        if let Some(candidate) = awareness_latest_row(connection, policy, scope_key, artifact)?
            && latest.as_ref().is_none_or(|current| {
                (candidate.1, candidate.0.as_str()) > (current.1, current.0.as_str())
            })
        {
            latest = Some(candidate);
        }
    }
    let (id, updated_at_ms) = latest.unwrap_or((String::new(), 0));
    Ok(MemoryAwarenessUpperBound {
        scope_key: scope_key.to_owned(),
        updated_at_ms,
        id,
    })
}

fn count_changes_since(
    connection: &Connection,
    policy: &MemoryAwarenessPolicy,
    scope_key: &str,
    cursor_at: i64,
    cursor_id: &str,
    upper: &MemoryAwarenessUpperBound,
) -> Result<i64, StoreError> {
    ["fact", "episode", "summary"]
        .into_iter()
        .try_fold(0_i64, |total, artifact| {
            Ok(total
                + awareness_count_in_range(
                    connection, policy, scope_key, artifact, cursor_at, cursor_id, upper,
                )?)
        })
}

fn compute_memory_awareness(
    connection: &Connection,
    policy: &MemoryAwarenessPolicy,
    injected_ids: &[String],
    owner: Option<&MemoryAwarenessCursorOwner>,
) -> Result<Option<MemoryAwareness>, StoreError> {
    if !policy.memory_enabled || policy.incognito || policy.paused {
        return Ok(None);
    }
    let folder = awareness_folder(connection, policy)?;
    if (matches!(
        policy.subject,
        MemorySubject::Agent { .. } | MemorySubject::Bot { .. }
    ) && folder.is_none())
        || (matches!(policy.subject, MemorySubject::Chat)
            && policy.folder_id.is_some()
            && folder.is_none())
    {
        return Ok(None);
    }
    if let Some(owner) = owner {
        validate_cursor_owner(owner)?;
    }
    let scopes = effective_memory_scopes(policy, folder.as_deref());
    if scopes.is_empty() {
        return Ok(None);
    }
    let mut totals = Vec::new();
    let mut total_items = 0_i64;
    let mut cold_items = 0_i64;
    let mut quarantined_items = 0_i64;
    let mut stale = false;
    let mut topics = Vec::new();
    let mut entities = Vec::new();
    let mut upper_bounds = Vec::new();
    let mut changes = 0_i64;
    let mut any_cursor = false;
    for (scope_key, _) in &scopes {
        let state: Option<(i64,)> = connection
            .query_row(
                "SELECT facets_dirty FROM memory_awareness_state WHERE scope_key=?1",
                [scope_key],
                |row| Ok((row.get(0)?,)),
            )
            .optional()?;
        stale |= state.map(|row| row.0 != 0).unwrap_or(true);
        for artifact in ["fact", "episode", "summary"] {
            let statuses: &[&str] = if artifact == "fact" {
                &["active", "superseded", "quarantined"]
            } else {
                &["active"]
            };
            for status in statuses {
                let count =
                    awareness_count_for_scope(connection, policy, scope_key, artifact, status)?;
                let cold_count = if *status == "active" {
                    awareness_cold_count_for_scope(connection, policy, scope_key, artifact)?
                } else {
                    0
                };
                if count > 0 || cold_count > 0 {
                    totals.push(MemoryAwarenessCount {
                        artifact: artifact.into(),
                        status: (*status).into(),
                        item_count: count,
                        cold_count,
                    });
                }
                if *status == "active" {
                    cold_items += cold_count;
                }
                if *status == "quarantined" {
                    quarantined_items += count;
                } else {
                    total_items += count;
                }
            }
        }
        for facet_kind in ["topic", "entity"] {
            let mut statement = connection.prepare("SELECT artifact,facet,item_count FROM memory_awareness_facets WHERE scope_key=?1 AND facet_kind=?2 ORDER BY item_count DESC,facet LIMIT 12")?;
            let rows = statement
                .query_map(params![scope_key, facet_kind], |row| {
                    Ok(MemoryAwarenessFacet {
                        artifact: row.get(0)?,
                        facet: row.get(1)?,
                        item_count: row.get(2)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            if facet_kind == "topic" {
                topics.extend(rows);
            } else {
                entities.extend(rows);
            }
        }
        let upper = awareness_upper_bound(connection, policy, scope_key)?;
        if let Some(owner) = owner {
            let cursor: Option<(i64,String)>=connection.query_row("SELECT last_seen_at_ms,last_seen_id FROM memory_awareness_cursors WHERE owner_kind=?1 AND owner_id=?2 AND scope_key=?3",params![owner.owner_kind,owner.owner_id,scope_key],|row|Ok((row.get(0)?,row.get(1)?))).optional()?;
            if let Some((at, id)) = cursor {
                any_cursor = true;
                changes += count_changes_since(connection, policy, scope_key, at, &id, &upper)?;
            }
        }
        upper_bounds.push(upper);
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut in_context_items = 0_i64;
    for id in injected_ids {
        if seen.insert(id.clone())
            && memory_id_visible(connection, policy, &scopes, folder.as_deref(), id)?
        {
            in_context_items += 1;
        }
    }
    Ok(Some(MemoryAwareness {
        scope_keys: scopes.into_iter().map(|(key, _)| key).collect(),
        totals,
        topics,
        entities,
        total_items,
        cold_items,
        in_context_items,
        hidden_items: (total_items - in_context_items).max(0),
        quarantined_items,
        changes_since_cursor: if any_cursor { Some(changes) } else { None },
        stale,
        upper_bounds,
    }))
}

pub(super) fn advance_awareness_cursor(
    connection: &Connection,
    owner: &MemoryAwarenessCursorOwner,
    bound: &MemoryAwarenessUpperBound,
    updated_at_ms: i64,
) -> Result<(), StoreError> {
    validate_cursor_owner(owner)?;
    connection.execute(
        "INSERT INTO memory_awareness_cursors(owner_kind,owner_id,scope_key,last_seen_at_ms,last_seen_id,updated_at_ms) VALUES(?1,?2,?3,?4,?5,?6) ON CONFLICT(owner_kind,owner_id,scope_key) DO UPDATE SET last_seen_at_ms=CASE WHEN excluded.last_seen_at_ms>memory_awareness_cursors.last_seen_at_ms OR (excluded.last_seen_at_ms=memory_awareness_cursors.last_seen_at_ms AND excluded.last_seen_id>memory_awareness_cursors.last_seen_id) THEN excluded.last_seen_at_ms ELSE memory_awareness_cursors.last_seen_at_ms END,last_seen_id=CASE WHEN excluded.last_seen_at_ms>memory_awareness_cursors.last_seen_at_ms OR (excluded.last_seen_at_ms=memory_awareness_cursors.last_seen_at_ms AND excluded.last_seen_id>memory_awareness_cursors.last_seen_id) THEN excluded.last_seen_id ELSE memory_awareness_cursors.last_seen_id END,updated_at_ms=max(memory_awareness_cursors.updated_at_ms,excluded.updated_at_ms)",
        params![owner.owner_kind,owner.owner_id,bound.scope_key,bound.updated_at_ms,bound.id,updated_at_ms],
    )?;
    Ok(())
}

impl Store {
    /// Read a scope-safe awareness map. This method is side-effect free and is the preview-safe entry point.
    pub async fn memory_awareness_snapshot(
        &self,
        policy: MemoryAwarenessPolicy,
        injected_ids: Vec<String>,
        cursor_owner: Option<MemoryAwarenessCursorOwner>,
    ) -> Result<Option<MemoryAwareness>, StoreError> {
        self.call(move |connection| {
            compute_memory_awareness(connection, &policy, &injected_ids, cursor_owner.as_ref())
        })
        .await
    }

    /// Compute and monotonically advance all effective-scope cursors in one SQLite transaction.
    pub async fn memory_awareness_snapshot_and_advance(
        &self,
        policy: MemoryAwarenessPolicy,
        injected_ids: Vec<String>,
        cursor_owner: MemoryAwarenessCursorOwner,
    ) -> Result<Option<MemoryAwareness>, StoreError> {
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let snapshot =
                compute_memory_awareness(&tx, &policy, &injected_ids, Some(&cursor_owner))?;
            if let Some(snapshot) = snapshot.as_ref() {
                for bound in &snapshot.upper_bounds {
                    advance_awareness_cursor(&tx, &cursor_owner, bound, now_ms())?;
                }
            }
            tx.commit()?;
            Ok(snapshot)
        })
        .await
    }

    pub async fn advance_memory_awareness_cursor(
        &self,
        owner: MemoryAwarenessCursorOwner,
        scope_key: String,
        updated_at_ms: i64,
        id: String,
    ) -> Result<(), StoreError> {
        self.call(move |connection| {
            advance_awareness_cursor(
                connection,
                &owner,
                &MemoryAwarenessUpperBound {
                    scope_key,
                    updated_at_ms,
                    id,
                },
                now_ms(),
            )
        })
        .await
    }

    pub async fn mark_memory_awareness_facets_dirty(
        &self,
        scope_key: String,
    ) -> Result<(), StoreError> {
        self.call(move |connection| {
            connection.execute("INSERT INTO memory_awareness_state(scope_key,folder_id,facets_dirty,rebuilt_at_ms,updated_at_ms) VALUES(?1,CASE WHEN ?1='global' THEN NULL ELSE substr(?1,9) END,1,NULL,?2) ON CONFLICT(scope_key) DO UPDATE SET facets_dirty=1,updated_at_ms=excluded.updated_at_ms",params![scope_key,now_ms()])?;
            Ok(())
        }).await
    }

    /// Rebuild up to max_rows per source artifact. Returns false and leaves the scope dirty if capped.
    pub async fn reconcile_effective_memory_awareness(
        &self,
        policy: MemoryAwarenessPolicy,
    ) -> Result<bool, StoreError> {
        self.call(move |connection| {
            if !policy.memory_enabled || policy.incognito || policy.paused {
                return Ok(true);
            }
            let folder = awareness_folder(connection, &policy)?;
            if (matches!(
                policy.subject,
                MemorySubject::Agent { .. } | MemorySubject::Bot { .. }
            ) && folder.is_none())
                || (matches!(policy.subject, MemorySubject::Chat)
                    && policy.folder_id.is_some()
                    && folder.is_none())
            {
                return Ok(true);
            }
            let scopes = effective_memory_scopes(&policy, folder.as_deref());
            let transaction =
                connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let mut complete = true;
            for (scope_key, _) in scopes {
                let dirty: Option<i64> = transaction
                    .query_row(
                        "SELECT facets_dirty FROM memory_awareness_state WHERE scope_key=?1",
                        [&scope_key],
                        |row| row.get(0),
                    )
                    .optional()?;
                if dirty.is_none_or(|value| value != 0) {
                    complete &= reconcile_awareness_scope(&transaction, &scope_key, 10_000)?;
                }
            }
            transaction.commit()?;
            Ok(complete)
        })
        .await
    }

    pub async fn reconcile_memory_awareness_scope(
        &self,
        scope_key: String,
        max_rows: usize,
    ) -> Result<bool, StoreError> {
        let max_rows = max_rows.clamp(1, 10_000);
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let result = reconcile_awareness_scope(&tx, &scope_key, max_rows)?;
            tx.commit()?;
            Ok(result)
        })
        .await
    }
}

fn reconcile_awareness_scope(
    connection: &Connection,
    scope_key: &str,
    max_rows: usize,
) -> Result<bool, StoreError> {
    let folder = if scope_key == "global" {
        None
    } else if let Some(id) = scope_key.strip_prefix("project:") {
        Some(id)
    } else {
        return Err(StoreError("Invalid memory awareness scope.".into()));
    };
    let mut remaining = max_rows;
    let mut rows: Vec<(String, String, String, i64, String)> = Vec::new();
    let mut facts = connection.prepare("SELECT id,title,content,updated_at_ms,status FROM memories WHERE ((?1 IS NULL AND scope='global' AND folder_id IS NULL) OR (?1 IS NOT NULL AND scope='project' AND folder_id=?1)) AND status!='quarantined' ORDER BY updated_at_ms DESC,id DESC LIMIT ?2")?;
    let got = facts
        .query_map(params![folder, remaining.saturating_add(1) as i64], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, String>(4)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut overflow = got.len() > remaining;
    if !overflow {
        remaining -= got.len();
        rows.extend(
            got.into_iter().map(|(id, title, body, at, status)| {
                (format!("fact:{id}"), title, body, at, status)
            }),
        );
    }
    if let Some(folder) = folder
        && !overflow
    {
        let mut episodes = connection.prepare("SELECT id,title,summary,ended_at_ms,'active' FROM memory_episodes WHERE folder_id=?1 ORDER BY ended_at_ms DESC,id DESC LIMIT ?2")?;
        let got = episodes
            .query_map(params![folder, remaining.saturating_add(1) as i64], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, String>(4)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        overflow = got.len() > remaining;
        if !overflow {
            remaining -= got.len();
            rows.extend(got.into_iter().map(|(id, title, body, at, status)| {
                (format!("episode:{id}"), title, body, at, status)
            }));
        }
        if !overflow {
            let mut summaries = connection.prepare("SELECT id,title,summary,updated_at_ms,'active' FROM memory_summary_nodes WHERE folder_id=?1 ORDER BY updated_at_ms DESC,id DESC LIMIT ?2")?;
            let got = summaries
                .query_map(params![folder, remaining.saturating_add(1) as i64], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, i64>(3)?,
                        row.get::<_, String>(4)?,
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            overflow = got.len() > remaining;
            if !overflow {
                rows.extend(got.into_iter().map(|(id, title, body, at, status)| {
                    (format!("summary:{id}"), title, body, at, status)
                }));
            }
        }
    }
    if overflow {
        connection.execute(
            "UPDATE memory_awareness_state SET facets_dirty=1,updated_at_ms=?2 WHERE scope_key=?1",
            params![scope_key, now_ms()],
        )?;
        return Ok(false);
    }
    let mut facets: std::collections::BTreeMap<(String, String, String), (i64, i64)> =
        std::collections::BTreeMap::new();
    for (id, title, body, at, _) in &rows {
        let artifact = id.split_once(':').map(|part| part.0).unwrap_or("fact");
        let mut seen = std::collections::BTreeSet::new();
        for facet in topic_terms(title, body) {
            seen.insert((artifact.to_owned(), "topic".to_owned(), facet));
        }
        if artifact == "fact" {
            let raw_id = id.strip_prefix("fact:").unwrap_or(id);
            let mut entity_stmt = connection.prepare(
                "SELECT display FROM memory_entities WHERE memory_id=?1 ORDER BY entity LIMIT 64",
            )?;
            for entity in entity_stmt.query_map([raw_id], |row| row.get::<_, String>(0))? {
                if let Some(facet) = normalize_awareness_facet(&entity?) {
                    seen.insert((artifact.to_owned(), "entity".to_owned(), facet));
                }
            }
        }
        for key in seen {
            let value = facets.entry(key).or_insert((0, *at));
            value.0 += 1;
            value.1 = value.1.max(*at);
        }
    }
    connection.execute(
        "DELETE FROM memory_awareness_facets WHERE scope_key=?1",
        [scope_key],
    )?;
    let mut by_kind: AwarenessFacetGroups = std::collections::BTreeMap::new();
    for (key, value) in facets {
        by_kind
            .entry((key.0.clone(), key.1.clone()))
            .or_default()
            .push((key, value));
    }
    for ((artifact, facet_kind), mut values) in by_kind {
        values.sort_by(|a, b| b.1.0.cmp(&a.1.0).then_with(|| a.0.2.cmp(&b.0.2)));
        for ((_, _, facet), (count, latest)) in values.into_iter().take(128) {
            connection.execute("INSERT INTO memory_awareness_facets(scope_key,folder_id,artifact,facet_kind,facet,item_count,latest_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7)",params![scope_key,folder,artifact,facet_kind,facet,count,latest])?;
        }
    }
    connection.execute("INSERT INTO memory_awareness_state(scope_key,folder_id,facets_dirty,rebuilt_at_ms,updated_at_ms) VALUES(?1,?2,0,?3,?3) ON CONFLICT(scope_key) DO UPDATE SET facets_dirty=0,rebuilt_at_ms=excluded.rebuilt_at_ms,updated_at_ms=excluded.updated_at_ms",params![scope_key,folder,now_ms()])?;
    Ok(true)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct UnifiedCursor {
    #[serde(rename = "f")]
    filter_hash: String,
    #[serde(rename = "s")]
    scope_hash: String,
    #[serde(rename = "u")]
    upper_at_ms: i64,
    #[serde(rename = "a")]
    last_at_ms: i64,
    #[serde(rename = "t")]
    last_type: String,
    #[serde(rename = "i")]
    last_id: String,
}

// Cursors are opaque and capped at 512 base64url bytes. Summary nodes carry
// composite span ids (agent, conversation, branch and message ids), so the
// validation hashes use 128 bits encoded compactly and the JSON keys stay
// short enough that a span id still leaves room under the cap.
fn memory_filter_hash(filter: &MemoryUnifiedFilter) -> Result<String, StoreError> {
    let value = serde_json::json!({"query":filter.query,"type":filter.object_type,"kind":filter.kind,"status":filter.status,"topic":filter.topic,"since_ms":filter.since_ms,"limit":filter.limit});
    let digest = Sha256::digest(
        serde_json::to_vec(&value)
            .map_err(|_| StoreError("Cannot encode memory filters.".into()))?,
    );
    Ok(encode_base64url(&digest[..16]))
}

fn memory_scope_hash(
    policy: &MemoryAwarenessPolicy,
    folder: Option<&str>,
) -> Result<String, StoreError> {
    let value = serde_json::json!({"subject":policy.subject,"folder":folder,"inherit_global":policy.inherit_global,"enabled":policy.memory_enabled,"incognito":policy.incognito,"paused":policy.paused});
    let digest = Sha256::digest(
        serde_json::to_vec(&value).map_err(|_| StoreError("Cannot encode memory scope.".into()))?,
    );
    Ok(encode_base64url(&digest[..16]))
}

fn encode_base64url(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let a = chunk[0] as u32;
        let b = chunk.get(1).copied().unwrap_or(0) as u32;
        let c = chunk.get(2).copied().unwrap_or(0) as u32;
        out.push(TABLE[((a >> 2) & 63) as usize] as char);
        out.push(TABLE[(((a & 3) << 4) | (b >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[(((b & 15) << 2) | (c >> 6)) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(TABLE[(c & 63) as usize] as char);
        }
    }
    out
}

fn decode_base64url(value: &str) -> Option<Vec<u8>> {
    if value.len() > 512
        || value
            .bytes()
            .any(|byte| !byte.is_ascii_alphanumeric() && byte != b'-' && byte != b'_')
    {
        return None;
    }
    let mut out = Vec::new();
    let mut acc = 0_u32;
    let mut bits = 0_u8;
    for byte in value.bytes() {
        let digit = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'-' => 62,
            b'_' => 63,
            _ => return None,
        };
        acc = (acc << 6) | u32::from(digit);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((acc >> bits) & 255) as u8);
        }
    }
    Some(out)
}

fn byte_bounded_single_line(value: &str, limit: usize) -> String {
    let line = value
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let mut end = line.len().min(limit);
    while !line.is_char_boundary(end) {
        end -= 1;
    }
    line[..end].to_owned()
}

fn unified_base_sql(fts: Option<&str>) -> String {
    let fts_clause = if fts.is_some() {
        " AND memory_unified_fts MATCH ?1"
    } else {
        ""
    };
    let (fact_from, episode_from, summary_from) = if fts.is_some() {
        (
            "FROM memory_unified_fts CROSS JOIN memory_unified_index i ON memory_unified_fts.rowid=i.rowid CROSS JOIN memories m ON m.id=i.object_id",
            "FROM memory_unified_fts CROSS JOIN memory_unified_index i ON memory_unified_fts.rowid=i.rowid CROSS JOIN memory_episodes e ON e.id=i.object_id",
            "FROM memory_unified_fts CROSS JOIN memory_unified_index i ON memory_unified_fts.rowid=i.rowid CROSS JOIN memory_summary_nodes s ON s.id=i.object_id",
        )
    } else {
        (
            "FROM memory_unified_index i JOIN memory_unified_fts ON memory_unified_fts.rowid=i.rowid JOIN memories m ON m.id=i.object_id",
            "FROM memory_unified_index i JOIN memory_unified_fts ON memory_unified_fts.rowid=i.rowid JOIN memory_episodes e ON e.id=i.object_id",
            "FROM memory_unified_index i JOIN memory_unified_fts ON memory_unified_fts.rowid=i.rowid JOIN memory_summary_nodes s ON s.id=i.object_id",
        )
    };
    format!(
        "SELECT 'fact' AS object_type,m.id AS object_id,m.title AS title,m.content AS body,m.status AS status,m.kind AS kind,m.updated_at_ms AS updated_at_ms,m.source_label AS source_label,m.cold_at_ms AS cold_at_ms,i.scope_key AS scope_key,i.folder_id AS folder_id {fact_from} WHERE i.object_kind='fact' AND m.status!='quarantined' AND ((?3=1 AND i.scope_key='global') OR (?2 IS NOT NULL AND i.scope_key='project:'||?2)) AND (?5 IS NULL OR ?5 IN ('fact','any')) AND (?6 IS NULL OR ?6='any' OR (?6='cold' AND m.status='active' AND m.cold_at_ms IS NOT NULL) OR (?6 IN ('active','superseded') AND m.status=?6)) AND (?7 IS NULL OR m.kind=?7) AND (?8 IS NULL OR m.updated_at_ms>=?8){fts_clause} UNION ALL SELECT 'episode',e.id,e.title,e.summary,'active',NULL,i.updated_at_ms,e.source,e.cold_at_ms,i.scope_key,i.folder_id {episode_from} WHERE i.object_kind='episode' AND ?4 IS NOT NULL AND i.subject_key=?4 AND i.folder_id=?2 AND (?5 IS NULL OR ?5 IN ('episode','any')) AND (?6 IS NULL OR ?6='active' OR ?6='any' OR (?6='cold' AND cold_at_ms IS NOT NULL)) AND (?7 IS NULL) AND (?8 IS NULL OR i.updated_at_ms>=?8){fts_clause} UNION ALL SELECT 'summary',s.id,s.title,s.summary,'active','level-'||s.level,i.updated_at_ms,'summary',s.cold_at_ms,i.scope_key,i.folder_id {summary_from} WHERE i.object_kind='summary' AND ?4 IS NOT NULL AND i.subject_key=?4 AND i.folder_id=?2 AND (?5 IS NULL OR ?5 IN ('summary','any')) AND (?6 IS NULL OR ?6='active' OR ?6='any' OR (?6='cold' AND cold_at_ms IS NOT NULL)) AND (?7 IS NULL OR CAST(s.level AS TEXT)=?7 OR ('level-'||s.level)=?7) AND (?8 IS NULL OR i.updated_at_ms>=?8){fts_clause}"
    )
}

impl Store {
    /// Deterministic unified lexical search. Cursor tokens are filter- and subject-bound.
    pub async fn memory_unified_search(
        &self,
        policy: MemoryAwarenessPolicy,
        mut filter: MemoryUnifiedFilter,
    ) -> Result<MemoryUnifiedPage, StoreError> {
        filter.limit = filter.limit.clamp(1, 20);
        if filter
            .query
            .as_ref()
            .is_some_and(|value| value.len() > 2_000)
        {
            return Err(StoreError("Memory search query exceeds 2000 bytes.".into()));
        }
        if filter.topic.as_ref().is_some_and(|value| value.len() > 64) {
            return Err(StoreError("Memory topic filter exceeds 64 bytes.".into()));
        }
        if filter
            .object_type
            .as_deref()
            .is_some_and(|value| !matches!(value, "any" | "fact" | "episode" | "summary"))
        {
            return Err(StoreError("Invalid memory object type.".into()));
        }
        if filter
            .status
            .as_deref()
            .is_some_and(|value| !matches!(value, "active" | "superseded" | "any" | "cold"))
        {
            return Err(StoreError("Invalid memory status filter.".into()));
        }
        let filter_hash = memory_filter_hash(&filter)?;
        self.call(move |connection| {
            if !policy.memory_enabled || policy.incognito || policy.paused { return Ok(MemoryUnifiedPage{items:Vec::new(),total:0,next_cursor:None,snapshot_upper_bound_ms:0}); }
            let folder_value=awareness_folder(connection,&policy)?;
            if (matches!(policy.subject,MemorySubject::Agent{..}|MemorySubject::Bot{..}) && folder_value.is_none()) || (matches!(policy.subject,MemorySubject::Chat) && policy.folder_id.is_some() && folder_value.is_none()) { return Ok(MemoryUnifiedPage{items:Vec::new(),total:0,next_cursor:None,snapshot_upper_bound_ms:0}); }
            let folder=folder_value.as_deref();
            let scopes=effective_memory_scopes(&policy,folder);
            let allow_global=effective_scope_contains(&scopes,"global",None);
            let agent=match &policy.subject {MemorySubject::Agent{agent_id}|MemorySubject::Bot{agent_id}=>Some(agent_id.as_str()),MemorySubject::Chat=>None};
            let mut terms=Vec::new();
            if let Some(query)=filter.query.as_deref(){terms.extend(memory_terms(query));}
            if let Some(topic)=filter.topic.as_deref(){terms.extend(memory_terms(topic));}
            terms.sort(); terms.dedup();
            let fts=memory_fts_query(&terms);
            let fts_owned=fts.as_deref();
            let base=unified_base_sql(fts_owned);
            let scope_hash=memory_scope_hash(&policy,folder)?;
            let decoded=if let Some(cursor)=filter.cursor.as_deref(){
                if cursor.len()>512 { return Err(StoreError("Invalid memory search cursor.".into())); }
                let bytes=decode_base64url(cursor).ok_or_else(||StoreError("Invalid memory search cursor.".into()))?;
                let token:UnifiedCursor=serde_json::from_slice(&bytes).map_err(|_|StoreError("Invalid memory search cursor.".into()))?;
                if token.filter_hash!=filter_hash || token.scope_hash!=scope_hash { return Err(StoreError("Invalid memory search cursor.".into())); }
                Some(token)
            }else{None};
            let upper=if let Some(cursor)=decoded.as_ref(){cursor.upper_at_ms}else{
                connection.query_row(&format!("SELECT COALESCE(MAX(updated_at_ms),0) FROM ({base})"),params![fts_owned,folder,i64::from(allow_global),agent,filter.object_type.as_deref(),filter.status.as_deref(),filter.kind.as_deref(),filter.since_ms],|row|row.get(0))?
            };
            let total:i64=connection.query_row(&format!("SELECT count(*) FROM ({base}) WHERE updated_at_ms<=?9"),params![fts_owned,folder,i64::from(allow_global),agent,filter.object_type.as_deref(),filter.status.as_deref(),filter.kind.as_deref(),filter.since_ms,upper],|row|row.get(0))?;
            let (last_at,last_type,last_id)=decoded.as_ref().map(|value|(Some(value.last_at_ms),Some(value.last_type.as_str()),Some(value.last_id.as_str()))).unwrap_or((None,None,None));
            let sql=format!("SELECT object_type,object_id,title,body,status,kind,updated_at_ms,source_label,cold_at_ms FROM ({base}) WHERE updated_at_ms<=?9 AND (?10 IS NULL OR updated_at_ms<?11 OR (updated_at_ms=?11 AND (object_type>?12 OR (object_type=?12 AND object_id>?13)))) ORDER BY updated_at_ms DESC,object_type,object_id LIMIT ?14");
            let mut statement=connection.prepare(&sql)?;
            let rows=statement.query_map(params![fts_owned,folder,i64::from(allow_global),agent,filter.object_type.as_deref(),filter.status.as_deref(),filter.kind.as_deref(),filter.since_ms,upper,last_at,last_at,last_type,last_id,(filter.limit+1) as i64],|row|Ok((row.get::<_,String>(0)?,row.get::<_,String>(1)?,row.get::<_,String>(2)?,row.get::<_,String>(3)?,row.get::<_,String>(4)?,row.get::<_,Option<String>>(5)?,row.get::<_,i64>(6)?,row.get::<_,Option<String>>(7)?,row.get::<_,Option<i64>>(8)?)))?.collect::<Result<Vec<_>,_>>()?;
            let has_more=rows.len()>filter.limit;
            let mut items=rows.into_iter().take(filter.limit).map(|(kind,id,title,body,status,item_kind,updated_at_ms,source_label,cold_at_ms)|MemoryUnifiedItem{
                id:format!("{}:{}",match kind.as_str(){"fact"=>"mem","episode"=>"episode",_=>"summary"},id),object_type:kind,title:byte_bounded_single_line(&title,200),snippet:byte_bounded_single_line(&body,512),status:Some(status),kind:item_kind,updated_at_ms,source_label:source_label.map(|value|byte_bounded_single_line(&value,300)),cold:cold_at_ms.is_some(),cold_at_ms,
            }).collect::<Vec<_>>();
            let next_cursor=if has_more {
                let last=items.last().ok_or_else(||StoreError("Cannot encode empty memory page.".into()))?;
                let (_,last_id)=last.id.split_once(':').unwrap_or(("",last.id.as_str()));
                let token=UnifiedCursor{filter_hash,scope_hash,upper_at_ms:upper,last_at_ms:last.updated_at_ms,last_type:last.object_type.clone(),last_id:last_id.to_owned()};
                let encoded=encode_base64url(&serde_json::to_vec(&token).map_err(|_|StoreError("Cannot encode memory cursor.".into()))?);
                if encoded.len()>512 { return Err(StoreError("Memory search cursor exceeds 512 bytes.".into())); }
                Some(encoded)
            }else{None};
            Ok(MemoryUnifiedPage{items:std::mem::take(&mut items),total,next_cursor,snapshot_upper_bound_ms:upper})
        }).await
    }

    /// Opens one prefixed id only inside the effective subject; unknown, foreign and quarantined ids are indistinguishable.
    pub async fn memory_unified_open(
        &self,
        policy: MemoryAwarenessPolicy,
        id: String,
    ) -> Result<Option<MemoryUnifiedRecord>, StoreError> {
        self.call(move |connection| {
            if !policy.memory_enabled || policy.incognito || policy.paused { return Ok(None); }
            let folder_value=awareness_folder(connection,&policy)?;
            if (matches!(policy.subject,MemorySubject::Agent{..}|MemorySubject::Bot{..}) && folder_value.is_none()) || (matches!(policy.subject,MemorySubject::Chat) && policy.folder_id.is_some() && folder_value.is_none()) { return Ok(None); }
            let folder=folder_value.as_deref();
            let scopes=effective_memory_scopes(&policy,folder);
            let (prefix,raw)=id.split_once(':').unwrap_or(("", ""));
            match prefix {
                "mem"=>{
                    let Some(item)=load_memory(connection,raw)? else{return Ok(None)};
                    if item.status=="quarantined" {return Ok(None)}
                    let allowed=effective_scope_contains(&scopes,&item.scope,item.folder_id.as_deref());
                    Ok(allowed.then_some(item).map(|item| MemoryUnifiedRecord::Fact(Box::new(item))))
                }
                "episode"=>{
                    let agent=match &policy.subject{MemorySubject::Agent{agent_id}|MemorySubject::Bot{agent_id}=>agent_id,_=>return Ok(None)};
                    let Some(folder)=folder else{return Ok(None)};
                    let row=connection.query_row("SELECT id,agent_id,scope,folder_id,conversation_id,group_id,title,summary,source,started_at_ms,ended_at_ms,through_message_id,created_at_ms,cold_at_ms FROM memory_episodes WHERE id=?1 AND agent_id=?2 AND folder_id=?3",params![raw,agent,folder],row_episode).optional()?;
                    Ok(row.map(MemoryUnifiedRecord::Episode))
                }
                "summary"=>{
                    let agent=match &policy.subject{MemorySubject::Agent{agent_id}|MemorySubject::Bot{agent_id}=>agent_id,_=>return Ok(None)};
                    let Some(folder)=folder else{return Ok(None)};
                    let row=connection.query_row("SELECT id,agent_id,scope,folder_id,parent_id,level,title,summary,through_message_id,version,updated_at_ms,cold_at_ms FROM memory_summary_nodes WHERE id=?1 AND agent_id=?2 AND folder_id=?3",params![raw,agent,folder],row_summary_node).optional()?;
                    Ok(row.map(MemoryUnifiedRecord::Summary))
                }
                _=>Ok(None),
            }
        }).await
    }

    /// Returns at most one exact-title/entity cold fact or exact-title episode
    /// inside the effective subject scope. The SQL is indexed by cold state,
    /// entity key, and normalized title; cold rows remain read-only here.
    pub async fn memory_cold_exact_match(
        &self,
        policy: MemoryAwarenessPolicy,
        phrase: String,
    ) -> Result<Option<MemoryUnifiedRecord>, StoreError> {
        if phrase.len() > MAX_MEMORY_ENTITY_BYTES {
            return Err(StoreError(
                "Memory exact-match phrase exceeds 200 bytes.".into(),
            ));
        }
        let phrase = normalize_memory_entities(std::slice::from_ref(&phrase))?
            .first()
            .map(|value| value.to_lowercase());
        let Some(phrase) = phrase else {
            return Ok(None);
        };
        self.call(move |connection| {
            if !policy.memory_enabled || policy.incognito || policy.paused { return Ok(None); }
            let folder_value=awareness_folder(connection,&policy)?;
            if (matches!(policy.subject,MemorySubject::Agent{..}|MemorySubject::Bot{..}) && folder_value.is_none()) || (matches!(policy.subject,MemorySubject::Chat) && policy.folder_id.is_some() && folder_value.is_none()) { return Ok(None); }
            let folder=folder_value.as_deref();
            let allow_global=matches!(policy.subject,MemorySubject::Chat) && policy.inherit_global;
            let agent=match &policy.subject {MemorySubject::Agent{agent_id}|MemorySubject::Bot{agent_id}=>Some(agent_id.as_str()),MemorySubject::Chat=>None};
            let candidate:Option<(String,String)>=connection.query_row(
                "SELECT object_type,object_id FROM (
                   SELECT 'fact' AS object_type,m.id AS object_id,m.updated_at_ms AS updated_at_ms
                   FROM memories m WHERE m.status='active' AND m.cold_at_ms IS NOT NULL AND m.pinned=0 AND m.kind!='profile' AND m.sensitivity='normal'
                     AND ((?1 IS NULL AND m.scope='global' AND m.folder_id IS NULL) OR (?1 IS NOT NULL AND ((m.scope='project' AND m.folder_id=?1) OR (?2=1 AND m.scope='global' AND m.folder_id IS NULL))))
                     AND (lower(trim(m.title))=?4 OR EXISTS(SELECT 1 FROM memory_entities e WHERE e.memory_id=m.id AND e.entity=?4))
                   UNION ALL
                   SELECT 'episode',e.id,e.ended_at_ms FROM memory_episodes e
                   WHERE ?3 IS NOT NULL AND ?1 IS NOT NULL AND e.agent_id=?3 AND e.folder_id=?1 AND e.cold_at_ms IS NOT NULL AND lower(trim(e.title))=?4
                 ) ORDER BY updated_at_ms DESC,object_type,object_id LIMIT 1",
                params![folder, i64::from(allow_global), agent, phrase],
                |row|Ok((row.get(0)?,row.get(1)?)),
            ).optional()?;
            let Some((kind,id))=candidate else{return Ok(None)};
            match kind.as_str() {
                "fact"=>Ok(load_memory(connection,&id)?.map(|item| MemoryUnifiedRecord::Fact(Box::new(item)))),
                "episode"=>{
                    let row=connection.query_row("SELECT id,agent_id,scope,folder_id,conversation_id,group_id,title,summary,source,started_at_ms,ended_at_ms,through_message_id,created_at_ms,cold_at_ms FROM memory_episodes WHERE id=?1",[id],row_episode).optional()?;
                    Ok(row.map(MemoryUnifiedRecord::Episode))
                }
                _=>Ok(None),
            }
        }).await
    }

    /// Finds at most one cold, unprotected fact or episode whose normalized title or
    /// entity phrase occurs within the normalized current prompt. Matching is a
    /// bounded exception to ordinary retrieval; short phrases are ignored.
    pub async fn memory_cold_exact_prompt_match(
        &self,
        policy: MemoryAwarenessPolicy,
        prompt: String,
    ) -> Result<Option<MemoryUnifiedRecord>, StoreError> {
        let prompt = prompt
            .chars()
            .take(2_000)
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        if prompt.is_empty() {
            return Ok(None);
        }
        self.call(move |connection| {
            if !policy.memory_enabled || policy.incognito || policy.paused {
                return Ok(None);
            }
            let folder_value = awareness_folder(connection, &policy)?;
            if (matches!(policy.subject, MemorySubject::Agent { .. } | MemorySubject::Bot { .. })
                && folder_value.is_none())
                || (matches!(policy.subject, MemorySubject::Chat)
                    && policy.folder_id.is_some()
                    && folder_value.is_none())
            {
                return Ok(None);
            }
            let folder = folder_value.as_deref();
            let allow_global = matches!(policy.subject, MemorySubject::Chat) && policy.inherit_global;
            let agent = match &policy.subject {
                MemorySubject::Agent { agent_id } | MemorySubject::Bot { agent_id } => {
                    Some(agent_id.as_str())
                }
                MemorySubject::Chat => None,
            };
            let candidate: Option<(String, String)> = connection
                .query_row(
                    "SELECT object_type,object_id FROM (
                       SELECT 'fact' AS object_type,m.id AS object_id,m.updated_at_ms AS matched_at_ms
                       FROM memories m INDEXED BY memories_cold_title_exact
                       WHERE m.status='active' AND m.cold_at_ms IS NOT NULL AND m.pinned=0
                         AND m.kind!='profile' AND m.sensitivity='normal' AND m.user_edited=0
                         AND NOT EXISTS(SELECT 1 FROM memories predecessor WHERE predecessor.superseded_by=m.id AND predecessor.status='superseded')
                         AND ((?1 IS NULL AND m.scope='global' AND m.folder_id IS NULL)
                           OR (?1 IS NOT NULL AND ((m.scope='project' AND m.folder_id=?1)
                             OR (?2=1 AND m.scope='global' AND m.folder_id IS NULL))))
                         AND ((length(lower(trim(m.title)))>=4 AND instr(?4,lower(trim(m.title)))>0)
                           OR EXISTS(SELECT 1 FROM memory_entities e INDEXED BY memory_entities_entity_memory
                             WHERE e.memory_id=m.id AND length(e.entity)>=4 AND instr(?4,e.entity)>0))
                       UNION ALL
                       SELECT 'episode',e.id,e.ended_at_ms FROM memory_episodes e INDEXED BY memory_episodes_cold_title_exact
                       WHERE ?3 IS NOT NULL AND ?1 IS NOT NULL AND e.agent_id=?3 AND e.folder_id=?1
                         AND e.cold_at_ms IS NOT NULL AND length(lower(trim(e.title)))>=4
                         AND instr(?4,lower(trim(e.title)))>0
                     ) ORDER BY matched_at_ms DESC,object_type,object_id LIMIT 1",
                    params![folder, i64::from(allow_global), agent, prompt],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            let Some((kind, id)) = candidate else {
                return Ok(None);
            };
            match kind.as_str() {
                "fact" => Ok(load_memory(connection, &id)?.map(|item| MemoryUnifiedRecord::Fact(Box::new(item)))),
                "episode" => {
                    let row = connection
                        .query_row(
                            "SELECT id,agent_id,scope,folder_id,conversation_id,group_id,title,summary,source,started_at_ms,ended_at_ms,through_message_id,created_at_ms,cold_at_ms FROM memory_episodes WHERE id=?1",
                            [id],
                            row_episode,
                        )
                        .optional()?;
                    Ok(row.map(MemoryUnifiedRecord::Episode))
                }
                _ => Ok(None),
            }
        })
        .await
    }

    /// Idempotently rebuilds the derived unified FTS and mapping tables from canonical source rows.
    pub async fn rebuild_memory_unified_index(&self) -> Result<(), StoreError> {
        self.call(|connection| {
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute("DELETE FROM memory_unified_fts",[])?;
            tx.execute("DELETE FROM memory_unified_index",[])?;
            tx.execute("INSERT INTO memory_unified_index(object_kind,object_id,subject_key,folder_id,scope_key,updated_at_ms) SELECT 'fact',m.id,CASE WHEN m.scope='global' THEN 'global' ELSE 'project:'||m.folder_id END,m.folder_id,CASE WHEN m.scope='global' THEN 'global' ELSE 'project:'||m.folder_id END,m.updated_at_ms FROM memories m WHERE m.status!='quarantined'",[])?;
            tx.execute("INSERT INTO memory_unified_index(object_kind,object_id,subject_key,folder_id,scope_key,updated_at_ms) SELECT 'episode',e.id,e.agent_id,e.folder_id,CASE WHEN e.scope='global' THEN 'global' ELSE 'project:'||e.folder_id END,e.ended_at_ms FROM memory_episodes e",[])?;
            tx.execute("INSERT INTO memory_unified_index(object_kind,object_id,subject_key,folder_id,scope_key,updated_at_ms) SELECT 'summary',s.id,s.agent_id,s.folder_id,CASE WHEN s.scope='global' THEN 'global' ELSE 'project:'||s.folder_id END,s.updated_at_ms FROM memory_summary_nodes s",[])?;
            tx.execute("INSERT INTO memory_unified_fts(rowid,object_kind,title,body,retrieval_keys,entities) SELECT i.rowid,'fact',m.title,m.content,m.retrieval_keys,coalesce((SELECT group_concat(e.entity,' ') FROM memory_entities e WHERE e.memory_id=m.id),'') FROM memory_unified_index i JOIN memories m ON m.id=i.object_id WHERE i.object_kind='fact'",[])?;
            tx.execute("INSERT INTO memory_unified_fts(rowid,object_kind,title,body,retrieval_keys,entities) SELECT i.rowid,'episode',e.title,e.summary,e.source,'' FROM memory_unified_index i JOIN memory_episodes e ON e.id=i.object_id WHERE i.object_kind='episode'",[])?;
            tx.execute("INSERT INTO memory_unified_fts(rowid,object_kind,title,body,retrieval_keys,entities) SELECT i.rowid,'summary',s.title,s.summary,CAST(s.level AS TEXT),'' FROM memory_unified_index i JOIN memory_summary_nodes s ON s.id=i.object_id WHERE i.object_kind='summary'",[])?;
            tx.commit()?; Ok(())
        }).await
    }
}

#[derive(Debug)]
struct RankedContextCandidate {
    item: AgentMemoryContextItem,
    relevance: i64,
    importance: i64,
}

fn context_term_set(values: &[String]) -> std::collections::BTreeSet<String> {
    values
        .iter()
        .flat_map(|value| {
            value
                .split(|ch: char| !ch.is_alphanumeric())
                .map(str::to_lowercase)
        })
        .filter(|value| value.chars().count() >= 2)
        .collect()
}

fn context_match_count(terms: &std::collections::BTreeSet<String>, title: &str, text: &str) -> i64 {
    if terms.is_empty() {
        return 0;
    }
    let haystack = title
        .split(|ch: char| !ch.is_alphanumeric())
        .chain(text.split(|ch: char| !ch.is_alphanumeric()))
        .map(str::to_lowercase)
        .collect::<std::collections::BTreeSet<_>>();
    terms.intersection(&haystack).count() as i64
}

impl Store {
    /// Query-conditioned, deterministic bounded selection for a persistent agent/bot context.
    /// The awareness slice is returned before items so callers can reserve its existing block budget.
    pub async fn agent_memory_context(
        &self,
        subject: MemorySubject,
        query_terms: Vec<String>,
        budget: usize,
    ) -> Result<Option<AgentMemoryContext>, StoreError> {
        self.agent_memory_context_with_cursor(subject, query_terms, budget, None)
            .await
    }

    pub async fn agent_memory_context_with_cursor(
        &self,
        subject: MemorySubject,
        query_terms: Vec<String>,
        budget: usize,
        cursor_owner: Option<MemoryAwarenessCursorOwner>,
    ) -> Result<Option<AgentMemoryContext>, StoreError> {
        let agent_id = match &subject {
            MemorySubject::Agent { agent_id } | MemorySubject::Bot { agent_id } => agent_id.clone(),
            MemorySubject::Chat => return Ok(None),
        };
        let folder_id=self.call({let agent_id=agent_id.clone();move |connection|{
            let row:Option<(String,String,Option<String>)>=connection.query_row("SELECT COALESCE(a.folder_id,bf.id),a.lifetime,a.superseded_by FROM agents a LEFT JOIN bots b ON b.id=a.bot_id LEFT JOIN folders bf ON bf.bot_id=b.id WHERE a.id=?1",[agent_id],|row|Ok((row.get(0)?,row.get(1)?,row.get(2)?))).optional()?;
            let Some((folder,lifetime,superseded))=row else{return Ok(None)};
            if lifetime!="persistent"||superseded.is_some(){return Ok(None)}
            Ok((!folder.is_empty()).then_some(folder))
        }}).await?;
        let Some(folder_id) = folder_id else {
            return Ok(None);
        };
        let fact_query = query_terms.join(" ");
        let fact_scores = self
            .retrieve_memories_with_policy_parts(
                Some(folder_id.clone()),
                false,
                fact_query,
                Vec::new(),
                32,
            )
            .await?;
        let policy = MemoryAwarenessPolicy {
            subject: subject.clone(),
            folder_id: Some(folder_id.clone()),
            inherit_global: false,
            memory_enabled: true,
            incognito: false,
            paused: false,
        };
        let terms = context_term_set(&query_terms);
        self.call(move |connection|{
            let mut candidates:Vec<RankedContextCandidate>=Vec::new();
            for score in fact_scores {
                let relevance=context_match_count(&terms,&score.item.title,&score.item.content);
                candidates.push(RankedContextCandidate{item:AgentMemoryContextItem{id:format!("mem:{}",score.item.id),object_type:"fact".into(),title:score.item.title,text:score.item.content,updated_at_ms:score.item.updated_at_ms},relevance,importance:score.item.importance});
            }
            let terms_for_fts=terms.iter().cloned().collect::<Vec<_>>();
            let fts=memory_fts_query(&terms_for_fts);
            for artifact in ["episode","summary"] {
                let mut seen=std::collections::BTreeSet::new();
                if let Some(fts)=fts.as_deref() {
                    let sql=if artifact=="episode" {
                        "SELECT e.id,e.title,e.summary,i.updated_at_ms FROM memory_unified_index i JOIN memory_unified_fts ON memory_unified_fts.rowid=i.rowid JOIN memory_episodes e ON e.id=i.object_id WHERE i.object_kind='episode' AND i.subject_key=?2 AND i.folder_id=?3 AND e.cold_at_ms IS NULL AND memory_unified_fts MATCH ?1 ORDER BY bm25(memory_unified_fts),i.updated_at_ms DESC,i.object_id LIMIT 64"
                    } else {
                        "SELECT s.id,s.title,s.summary,i.updated_at_ms FROM memory_unified_index i JOIN memory_unified_fts ON memory_unified_fts.rowid=i.rowid JOIN memory_summary_nodes s ON s.id=i.object_id WHERE i.object_kind='summary' AND i.subject_key=?2 AND i.folder_id=?3 AND s.cold_at_ms IS NULL AND memory_unified_fts MATCH ?1 ORDER BY bm25(memory_unified_fts),i.updated_at_ms DESC,i.object_id LIMIT 64"
                    };
                    let mut statement=connection.prepare(sql)?;
                    let rows=statement.query_map(params![fts,agent_id,folder_id],|row|Ok((row.get::<_,String>(0)?,row.get::<_,String>(1)?,row.get::<_,String>(2)?,row.get::<_,i64>(3)?)))?.collect::<Result<Vec<_>,_>>()?;
                    for (id,title,text,updated) in rows {
                        seen.insert(id.clone());
                        candidates.push(RankedContextCandidate{relevance:context_match_count(&terms,&title,&text),importance:if artifact=="summary" {2}else{1},item:AgentMemoryContextItem{id:format!("{artifact}:{id}"),object_type:artifact.into(),title,text,updated_at_ms:updated}});
                    }
                }
                if artifact=="episode" {
                    let mut statement=connection.prepare("SELECT id,title,summary,ended_at_ms FROM memory_episodes WHERE agent_id=?1 AND folder_id=?2 AND cold_at_ms IS NULL ORDER BY ended_at_ms DESC,id LIMIT 64")?;
                    for row in statement.query_map(params![agent_id,folder_id],|row|Ok((row.get::<_,String>(0)?,row.get::<_,String>(1)?,row.get::<_,String>(2)?,row.get::<_,i64>(3)?)))? {
                        let (id,title,text,updated)=row?;
                        if seen.insert(id.clone()) { candidates.push(RankedContextCandidate{relevance:context_match_count(&terms,&title,&text),importance:1,item:AgentMemoryContextItem{id:format!("episode:{id}"),object_type:"episode".into(),title,text,updated_at_ms:updated}}); }
                    }
                } else {
                    let mut statement=connection.prepare("SELECT id,title,summary,updated_at_ms FROM memory_summary_nodes WHERE agent_id=?1 AND folder_id=?2 AND cold_at_ms IS NULL ORDER BY level DESC,updated_at_ms DESC,id LIMIT 64")?;
                    for row in statement.query_map(params![agent_id,folder_id],|row|Ok((row.get::<_,String>(0)?,row.get::<_,String>(1)?,row.get::<_,String>(2)?,row.get::<_,i64>(3)?)))? {
                        let (id,title,text,updated)=row?;
                        if seen.insert(id.clone()) { candidates.push(RankedContextCandidate{relevance:context_match_count(&terms,&title,&text),importance:2,item:AgentMemoryContextItem{id:format!("summary:{id}"),object_type:"summary".into(),title,text,updated_at_ms:updated}}); }
                    }
                }
            }
            candidates.sort_by(|a,b| {
                let score=|candidate:&RankedContextCandidate| candidate.relevance*10+candidate.importance*2+((candidate.item.updated_at_ms.max(0) as f64/86_400_000.0).min(3650.0)/3650.0*10.0) as i64;
                score(b).cmp(&score(a)).then_with(||b.item.updated_at_ms.cmp(&a.item.updated_at_ms)).then_with(||a.item.id.cmp(&b.item.id))
            });
            let cap=budget.min(8*1024);
            let item_budget=cap.saturating_sub(1024);
            let mut items=Vec::new();
            let mut used=0_usize;
            for candidate in candidates {
                let size=candidate.item.id.len()+candidate.item.object_type.len()+candidate.item.title.len()+candidate.item.text.len()+32;
                if used.saturating_add(size)>item_budget { continue; }
                used+=size; items.push(candidate.item);
            }
            let injected=items.iter().map(|item|item.id.clone()).collect::<Vec<_>>();
            let awareness=compute_memory_awareness(connection,&policy,&injected,cursor_owner.as_ref())?;
            let awareness_bytes=awareness.as_ref().and_then(|value|serde_json::to_vec(value).ok()).map(|bytes|bytes.len().min(1024)).unwrap_or(0);
            let mut rendered_bytes=used.saturating_add(awareness_bytes);
            while rendered_bytes>cap && !items.is_empty() {
                if let Some(item)=items.pop(){used=used.saturating_sub(item.id.len()+item.object_type.len()+item.title.len()+item.text.len()+32);}
                rendered_bytes=used.saturating_add(awareness_bytes);
            }
            Ok(Some(AgentMemoryContext{agent_id,folder_id,awareness,items,rendered_bytes}))
        }).await
    }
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
    async fn unified_fts_query_uses_the_fts_index_before_the_mapping_scan() {
        let (_directory, store, _root, lead, _ephemeral) = agents().await;
        let folder = lead.folder_id.clone().unwrap();
        let agent = lead.id.clone();
        let base = unified_base_sql(Some("\"ledger42\""));
        let plan = store
            .call(move |connection| {
                let sql = format!("EXPLAIN QUERY PLAN SELECT object_type,object_id FROM ({base})");
                let mut statement = connection.prepare(&sql)?;
                let rows = statement.query_map(
                    rusqlite::params![
                        "\"ledger42\"",
                        folder,
                        0_i64,
                        agent,
                        Some("fact"),
                        Some("active"),
                        Option::<&str>::None,
                        Option::<i64>::None
                    ],
                    |row| row.get::<_, String>(3),
                )?;
                let mut plan = Vec::new();
                for row in rows {
                    plan.push(row?);
                }
                Ok(plan)
            })
            .await
            .unwrap();
        let plan = plan.join("\n");
        assert!(
            plan.contains("SCAN memory_unified_fts VIRTUAL TABLE INDEX 0:M5"),
            "the FTS index must drive unified search: {plan}"
        );
        assert!(
            !plan.contains("INDEX 0:=M5"),
            "unified search must not probe FTS per mapping row: {plan}"
        );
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
    async fn deleting_last_episode_and_summary_keeps_awareness_scopes_valid() {
        let (_directory, store, _root, lead, _ephemeral) = agents().await;
        let folder_id = lead.folder_id.clone().unwrap();
        let (deleted, remaining_scopes) = store
            .call({
                let agent_id = lead.id.clone();
                move |connection| {
                    connection.execute(
                        "INSERT INTO memory_episodes(id,agent_id,scope,folder_id,title,summary,source,started_at_ms,ended_at_ms,created_at_ms) VALUES('last-episode',?1,'project',?2,'Episode','Summary','task',1,2,2)",
                        params![agent_id, folder_id],
                    )?;
                    connection.execute(
                        "INSERT INTO memory_summary_nodes(id,agent_id,scope,folder_id,level,title,summary,version,updated_at_ms) VALUES('last-summary',?1,'project',?2,0,'Summary','Summary',1,2)",
                        params![agent_id, folder_id],
                    )?;
                    let deleted = connection.execute("DELETE FROM agents WHERE id=?1", [agent_id])?;
                    let remaining_scopes = connection.query_row(
                        "SELECT count(*) FROM memory_awareness_scopes WHERE artifact IN ('episode','summary')",
                        [],
                        |row| row.get::<_, i64>(0),
                    )?;
                    Ok((deleted, remaining_scopes))
                }
            })
            .await
            .unwrap();
        assert_eq!(deleted, 1);
        assert_eq!(remaining_scopes, 0);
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
}
