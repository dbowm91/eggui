//! Agent-owned episodic and summary memory, kept separate from task groups.
use super::*;
use rusqlite::{OptionalExtension, Transaction, TransactionBehavior, params};
use sha2::Digest;
use uuid::Uuid;

fn normalize_agent_memory_quote(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn agent_memory_evidence_strings(value: serde_json::Value) -> Vec<String> {
    match value {
        serde_json::Value::String(text) => vec![text],
        serde_json::Value::Array(values) => values
            .into_iter()
            .flat_map(agent_memory_evidence_strings)
            .collect(),
        serde_json::Value::Object(values) => values
            .into_values()
            .flat_map(agent_memory_evidence_strings)
            .collect(),
        _ => Vec::new(),
    }
}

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

/// The episode rows a bot or persistent agent may search.
///
/// The folder is the boundary and the agent id is a second fence, so two
/// agents that share a folder still cannot read each other's episodes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EpisodeScope {
    pub folder_id: String,
    pub agent_id: String,
}

/// One ranked episode. The score is derived from BM25 and the retention class;
/// it is returned to the caller and stored in no snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct EpisodeScore {
    pub episode: AgentMemoryEpisode,
    pub retention_class: String,
    pub score: f64,
}

/// Archive is deliberately absent: it is out of model retrieval exactly as it
/// is out of the prompt tail.
const EPISODE_SEARCHABLE_CLASSES: &str = "'hot','warm','cold'";
/// Positional over memory_episode_fts(id UNINDEXED, title, summary).
const EPISODE_BM25_COLUMNS: &str = "0.0, 3.0, 1.0";
const EPISODE_CANDIDATE_MULTIPLIER: usize = 4;
const EPISODE_CANDIDATE_LIMIT: usize = 40;
const EPISODE_SEARCH_MAX_RESULTS: usize = 20;
const EPISODE_HOT_BOOST: f64 = 0.6;
const EPISODE_WARM_BOOST: f64 = 0.3;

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
    /// Write one evidence-backed note to this agent's own folder. The status,
    /// row, provenance and audit entry commit together.
    #[allow(clippy::too_many_arguments)]
    pub async fn write_agent_memory(
        &self,
        agent_id: String,
        item_id: String,
        run_id: String,
        title: String,
        content: String,
        kind: String,
        quote: String,
        rationale: String,
        entities: Vec<String>,
        active: bool,
        now: i64,
    ) -> Result<QuarantinedMemory, StoreError> {
        let title = title.trim().to_owned();
        let content = content.trim().to_owned();
        let normalized_quote = normalize_agent_memory_quote(&quote);
        if title.is_empty()
            || title.len() > 200
            || content.is_empty()
            || content.len() > 4096
            || ![
                "preference",
                "fact",
                "relationship",
                "goal",
                "decision",
                "constraint",
                "other",
            ]
            .contains(&kind.as_str())
            || normalized_quote.is_empty()
            || normalized_quote.len() > 512
            || rationale.trim().is_empty()
            || rationale.len() > 1000
            || run_id.is_empty()
            || run_id.len() > 128
        {
            return Err(StoreError(AGENT_GRANT_INVALID.into()));
        }
        if [title.as_str(), content.as_str(), normalized_quote.as_str()]
            .iter()
            .any(|value| memory_content_looks_sensitive(value))
        {
            return Err(StoreError(
                "Sensitive content cannot be stored in agent memory.".into(),
            ));
        }
        let mut normalized_entities = Vec::new();
        for entity in entities {
            let display = entity.trim();
            if display.is_empty() || display.len() > 200 {
                return Err(StoreError(AGENT_GRANT_INVALID.into()));
            }
            let key = display.to_lowercase();
            if !normalized_entities
                .iter()
                .any(|(old, _): &(String, String)| old == &key)
            {
                normalized_entities.push((key, display.to_owned()));
            }
            if normalized_entities.len() > 16 {
                return Err(StoreError(AGENT_GRANT_INVALID.into()));
            }
        }
        let status_value = if active { "active" } else { "quarantined" };
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let owner = tx
                .query_row(
                    "SELECT a.lifetime,a.state,a.superseded_by,COALESCE(a.folder_id,bf.id),COALESCE(a.conversation_id,b.conversation_id) FROM agents a LEFT JOIN bots b ON b.id=a.bot_id LEFT JOIN folders bf ON bf.bot_id=a.bot_id WHERE a.id=?1",
                    [&agent_id],
                    |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, Option<String>>(2)?, row.get::<_, Option<String>>(3)?, row.get::<_, Option<String>>(4)?)),
                )
                .optional()?
                .ok_or_else(|| StoreError(AGENT_UNKNOWN.into()))?;
            let (lifetime, state, superseded_by, folder_id, conversation_id) = owner;
            let Some(folder_id) = folder_id.filter(|_| {
                lifetime == "persistent" && state == "active" && superseded_by.is_none()
            }) else {
                return Err(StoreError("Only active persistent agents can remember.".into()));
            };
            // Memory being off gates the write itself, not only the reads: a
            // project `off` mode and the global pause both refuse to remember.
            let memory_disabled: bool = tx.query_row(
                "SELECT COALESCE((SELECT value FROM app_settings WHERE key='memory_enabled'),'1')='0'
                    OR COALESCE((SELECT memory_mode FROM folders WHERE id=?1),'inherit_global')='off'",
                [&folder_id],
                |row| row.get(0),
            )?;
            if memory_disabled {
                return Err(StoreError(
                    "Memory is off for this agent's project, so nothing was stored.".into(),
                ));
            }
            let result_json: Option<String> = tx
                .query_row(
                    "SELECT result_json FROM task_items WHERE id=?1 AND assignee_agent_id=?2",
                    params![item_id, agent_id],
                    |row| row.get(0),
                )
                .optional()?
                .flatten();

            let evidence = result_json
                .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
                .and_then(|value| value.get("evidence").cloned())
                .map(agent_memory_evidence_strings)
                .unwrap_or_default();
            if !evidence
                .iter()
                .any(|source| normalize_agent_memory_quote(source).contains(&normalized_quote))
            {
                tx.execute(
                    "INSERT INTO agent_audit_log(id,agent_id,group_id,run_id,kind,capability,server_id,tool_id,outcome,detail_json,created_at_ms) VALUES(?1,?2,NULL,?3,'memory_write_denied','memory:own',NULL,'memory_remember','denied',?4,?5)",
                    params![Uuid::new_v4().to_string(), agent_id, run_id, serde_json::json!({"reason":"evidence_unresolved","item_id":item_id}).to_string(), now],
                )?;
                tx.commit()?;
                return Err(StoreError(MEMORY_EVIDENCE_INVALID.into()));
            }
            let id = Uuid::new_v4().to_string();
            let content_hash = format!(
                "{:x}",
                sha2::Sha256::digest(format!("{}\n{}", title, content).as_bytes())
            );
            tx.execute(
                "INSERT INTO memories(id,scope,folder_id,kind,title,content,retrieval_keys,confidence,importance,sensitivity,pinned,origin,status,valid_from_ms,valid_to_ms,superseded_by,source_conversation_id,source_message_id,source_run_id,source_label,source_excerpt,created_at_ms,updated_at_ms,last_used_at_ms,use_count,user_edited,content_hash,evidence_role,superseded_reason) VALUES(?1,'project',?2,?3,?4,?5,'',0.5,3,'normal',0,'autonomous',?6,?7,NULL,NULL,?8,NULL,?9,'Agent task evidence',?10,?7,?7,NULL,0,0,?11,'assistant',NULL)",
                params![id, folder_id, kind, title, content, status_value, now, conversation_id, run_id, normalized_quote, content_hash],
            )?;
            for (entity, display) in &normalized_entities {
                tx.execute(
                    "INSERT INTO memory_entities(memory_id,entity,display) VALUES(?1,?2,?3)",
                    params![id, entity, display],
                )?;
            }
            let audit_kind = if active {
                "memory_write_active"
            } else {
                "memory_quarantined"
            };
            tx.execute(
                "INSERT INTO agent_audit_log(id,agent_id,group_id,run_id,kind,capability,server_id,tool_id,outcome,detail_json,created_at_ms) VALUES(?1,?2,NULL,?3,?4,'memory:own',NULL,'memory_remember',?5,?6,?7)",
                params![Uuid::new_v4().to_string(), agent_id, run_id, audit_kind, status_value, serde_json::json!({"memory_id":id,"item_id":item_id,"rationale":rationale.trim(),"evidence_role":"assistant"}).to_string(), now],
            )?;
            let item = tx.query_row(
                "SELECT id,title,content,kind,origin,status,confidence,evidence_role,created_at_ms,updated_at_ms FROM memories WHERE id=?1",
                [&id],
                |row| Ok(QuarantinedMemory {
                    id: row.get(0)?, title: row.get(1)?, content: row.get(2)?, kind: row.get(3)?,
                    origin: row.get(4)?, status: row.get(5)?, confidence: row.get(6)?,
                    evidence_role: row.get(7)?, created_at_ms: row.get(8)?, updated_at_ms: row.get(9)?,
                }),
            )?;
            tx.commit()?;
            Ok(item)
        }).await
    }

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

    /// The bot's own hot/warm episodes for its context tail.
    pub async fn bot_recent_episodes(
        &self,
        bot_id: String,
        limit: usize,
    ) -> Result<Vec<AgentMemoryEpisode>, StoreError> {
        let limit = limit.clamp(1, 20) as i64;
        self.call(move |connection| {
            let mut statement = connection.prepare(
                "SELECT e.id,e.agent_id,e.scope,e.folder_id,e.conversation_id,e.group_id,
                        e.title,e.summary,e.source,e.started_at_ms,e.ended_at_ms,
                        e.through_message_id,e.created_at_ms,e.cold_at_ms
                 FROM memory_episodes e JOIN agents a ON a.id=e.agent_id
                 WHERE a.bot_id=?1 AND a.kind='main' AND a.parent_agent_id IS NULL
                   AND e.retention_class IN ('hot','warm')
                 ORDER BY e.ended_at_ms DESC,e.id DESC LIMIT ?2",
            )?;
            let episodes = statement
                .query_map(params![bot_id, limit], row_episode)?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(episodes)
        })
        .await
    }

    /// The episode scope a conversation's actor may search.
    ///
    /// A bot reads its own folder and the episodes of its main root agent, so
    /// a lead or sibling agent's episodes stay out even when they share the
    /// folder. A persistent agent reads its own folder and its own agent id.
    /// An ephemeral agent, a plain chat and any other conversation have no
    /// episode scope at all.
    pub async fn episode_scope_for_conversation(
        &self,
        conversation_id: String,
    ) -> Result<Option<EpisodeScope>, StoreError> {
        self.call(move |connection| {
            let conversation = conversation_id.as_str();
            let bot_scope = connection
                .query_row(
                    "SELECT f.id,a.id FROM bots b JOIN folders f ON f.bot_id=b.id
                     JOIN agents a ON a.bot_id=b.id
                     WHERE b.conversation_id=?1 AND a.kind='main' AND a.parent_agent_id IS NULL
                       AND a.lifetime='persistent' AND a.state='active'
                       AND a.superseded_by IS NULL
                     ORDER BY a.created_at_ms,a.id LIMIT 1",
                    [conversation],
                    |row| Ok((row.get::<_, Option<String>>(0)?, row.get::<_, String>(1)?)),
                )
                .optional()?;
            if let Some((Some(folder_id), agent_id)) = bot_scope {
                return Ok(Some(EpisodeScope {
                    folder_id,
                    agent_id,
                }));
            }
            let agent_scope = connection
                .query_row(
                    "SELECT a.id,COALESCE(a.folder_id,bf.id)
                     FROM agents a LEFT JOIN bots b ON b.id=a.bot_id
                     LEFT JOIN folders bf ON bf.bot_id=b.id
                     WHERE a.conversation_id=?1 AND a.lifetime='persistent'
                       AND a.state='active' AND a.superseded_by IS NULL
                     ORDER BY a.created_at_ms,a.id LIMIT 1",
                    [conversation],
                    |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)),
                )
                .optional()?;
            Ok(agent_scope.and_then(|(agent_id, folder_id)| {
                folder_id.map(|folder_id| EpisodeScope {
                    folder_id,
                    agent_id,
                })
            }))
        })
        .await
    }

    /// Ranked full-text search over one actor's own episodes.
    ///
    /// Hot, warm and cold are searchable; archive is out of model retrieval
    /// exactly as it is out of the prompt tail. BM25 supplies the match
    /// strength, a retention boost orders hot above warm above cold when match
    /// strength is close, and ended_at_ms breaks remaining ties so the same
    /// store and query always return the same order. A read never changes a
    /// retention class.
    pub async fn search_episodes(
        &self,
        scope: EpisodeScope,
        query: String,
        limit: usize,
    ) -> Result<Vec<EpisodeScore>, StoreError> {
        let limit = limit.clamp(1, EPISODE_SEARCH_MAX_RESULTS);
        let terms = memory_terms_parts(&query, &[]);
        let Some(fts) = memory_fts_query(&terms) else {
            return Ok(Vec::new());
        };
        self.call(move |connection| {
            let candidates = limit
                .saturating_mul(EPISODE_CANDIDATE_MULTIPLIER)
                .clamp(limit, EPISODE_CANDIDATE_LIMIT) as i64;
            let mut statement = connection.prepare(&format!(
                "SELECT e.id,e.agent_id,e.scope,e.folder_id,e.conversation_id,e.group_id,
                        e.title,e.summary,e.source,e.started_at_ms,e.ended_at_ms,
                        e.through_message_id,e.created_at_ms,e.cold_at_ms,e.retention_class,
                        bm25(memory_episode_fts, {EPISODE_BM25_COLUMNS})
                 FROM memory_episode_fts f JOIN memory_episodes e ON e.rowid=f.rowid
                 WHERE memory_episode_fts MATCH ?1
                   AND e.agent_id=?2 AND e.folder_id=?3
                   AND e.retention_class IN ({EPISODE_SEARCHABLE_CLASSES})
                 ORDER BY bm25(memory_episode_fts, {EPISODE_BM25_COLUMNS}) ASC,
                          e.ended_at_ms DESC,e.id ASC
                 LIMIT ?4"
            ))?;
            let mut scored = statement
                .query_map(
                    params![fts, scope.agent_id, scope.folder_id, candidates],
                    |row| {
                        let retention_class: String = row.get(14)?;
                        let rank: f64 = row.get(15)?;
                        Ok(EpisodeScore {
                            episode: row_episode(row)?,
                            score: -rank + episode_retention_boost(&retention_class),
                            retention_class,
                        })
                    },
                )?
                .collect::<Result<Vec<_>, _>>()?;
            scored.sort_by(|left, right| {
                right
                    .score
                    .total_cmp(&left.score)
                    .then_with(|| right.episode.ended_at_ms.cmp(&left.episode.ended_at_ms))
                    .then_with(|| left.episode.id.cmp(&right.episode.id))
            });
            scored.truncate(limit);
            Ok(scored)
        })
        .await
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
        // The global pause covers every memory read, not just the bot block: a
        // paused setting must not still hand stored agent memory to a provider.
        let paused = !self.memory_enabled().await.unwrap_or(false);
        let mode = self
            .folder_memory_mode(folder_id.clone())
            .await?
            .unwrap_or_else(|| "project_only".into());
        if paused || mode == "off" {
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
                    "SELECT id,agent_id,scope,folder_id,conversation_id,group_id,title,summary,source,started_at_ms,ended_at_ms,through_message_id,created_at_ms,cold_at_ms FROM memory_episodes WHERE agent_id=?1 AND folder_id=?2 AND retention_class IN ('hot','warm') ORDER BY ended_at_ms DESC,id DESC LIMIT 16",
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
                        "SELECT id,agent_id,scope,folder_id,parent_id,level,title,summary,through_message_id,version,updated_at_ms,cold_at_ms FROM memory_summary_nodes WHERE agent_id=?1 AND folder_id=?2 AND retention_class IN ('hot','warm') ORDER BY level DESC,updated_at_ms DESC,id LIMIT 1",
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

/// Hot outranks warm, warm outranks cold. BM25 stays the primary signal; the
/// boost only decides close calls.
fn episode_retention_boost(retention_class: &str) -> f64 {
    match retention_class {
        "hot" => EPISODE_HOT_BOOST,
        "warm" => EPISODE_WARM_BOOST,
        _ => 0.0,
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

fn bot_wake_tool_labels(
    transaction: &Transaction<'_>,
    run_id: &str,
) -> rusqlite::Result<Vec<String>> {
    const MAX_LABELS_PER_RUN: usize = 3;
    let mut statement = transaction.prepare(
        "SELECT json_extract(event_json,'$.event.label') FROM run_events
         WHERE run_id=?1 AND json_extract(event_json,'$.event.type')='tool_activity'
         ORDER BY sequence",
    )?;
    let mut labels = Vec::new();
    for row in statement.query_map([run_id], |row| row.get::<_, Option<String>>(0))? {
        let Some(label) = row?.map(|label| label.trim().to_owned()) else {
            continue;
        };
        if label.is_empty() || labels.contains(&label) {
            continue;
        }
        labels.push(label);
        if labels.len() == MAX_LABELS_PER_RUN {
            break;
        }
    }
    Ok(labels)
}

fn render_bot_wake_tool_labels(labels: rusqlite::Result<Vec<String>>) -> String {
    match labels {
        Ok(labels) if labels.is_empty() => "Tools: none recorded.".into(),
        Ok(labels) => format!("Tools: {}.", bounded_text(&labels.join(", "), 120)),
        Err(_) => "Tools: not recorded.".into(),
    }
}

/// One deterministic episode for a completed bot wake.
///
/// The episode is written in the wake's terminal transaction, so a crash leaves
/// either the old wake with no episode or the new state with exactly one. The
/// id is keyed by `(root agent, wake id)` through `insert_agent_episode`, which
/// makes a retry idempotent.
pub(super) fn insert_bot_wake_episode(
    transaction: &Transaction<'_>,
    wake_id: &str,
    now: i64,
) -> rusqlite::Result<bool> {
    let wake = transaction
        .query_row(
            "SELECT bot_id,trigger,reason,state,started_at_ms,created_at_ms,run_id
             FROM bot_wakes WHERE id=?1",
            [wake_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, Option<i64>>(4)?,
                    row.get::<_, i64>(5)?,
                    row.get::<_, Option<String>>(6)?,
                ))
            },
        )
        .optional()?;
    let Some((bot_id, trigger, reason, state, started_at_ms, created_at_ms, run_id)) = wake else {
        return Ok(false);
    };
    if state != "completed" {
        return Ok(false);
    }
    let agent_id: Option<String> = transaction
        .query_row(
            "SELECT id FROM agents WHERE bot_id=?1 AND kind='main'
                AND parent_agent_id IS NULL AND lifetime='persistent'
                AND state='active' AND superseded_by IS NULL
             ORDER BY created_at_ms,id LIMIT 1",
            [&bot_id],
            |row| row.get(0),
        )
        .optional()?;
    let Some(agent_id) = agent_id else {
        return Ok(false);
    };
    let tokens: i64 = transaction
        .query_row(
            "SELECT COALESCE(SUM(input_tokens+output_tokens),0)
             FROM bot_usage_calls WHERE run_id=?1",
            [run_id.as_deref().unwrap_or("")],
            |row| row.get(0),
        )
        .unwrap_or(0);
    let title = format!("Wake: {}", bounded_text(reason.trim(), 180));
    let tools = match run_id.as_deref() {
        Some(run_id) => render_bot_wake_tool_labels(bot_wake_tool_labels(transaction, run_id)),
        None => "Tools: not recorded.".into(),
    };
    let summary = format!(
        "Wake completed. Trigger: {}. Reason: {}. Outcome: {}. {} Tokens: {}.",
        bounded_text(trigger.trim(), 40),
        bounded_text(reason.trim(), 600),
        state,
        tools,
        tokens
    );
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
    /// Bounded reason class for a stale awareness map. `None` when current.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stale_reason: Option<String>,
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
    let table = match artifact {
        "episode" => "memory_episodes",
        "summary" => "memory_summary_nodes",
        _ => return Ok(0),
    };
    let folder = scope_key.strip_prefix("project:").unwrap_or("");
    let sql = format!("SELECT count(*) FROM {table} WHERE agent_id=?1 AND folder_id=?2");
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
    let mut stale_reason: Option<String> = None;
    let mut topics = Vec::new();
    let mut entities = Vec::new();
    let mut upper_bounds = Vec::new();
    let mut changes = 0_i64;
    let mut any_cursor = false;
    for (scope_key, _) in &scopes {
        let state: Option<(i64, Option<i64>)> = connection
            .query_row(
                "SELECT facets_dirty,rebuilt_at_ms FROM memory_awareness_state WHERE scope_key=?1",
                [scope_key],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        // A negative `rebuilt_at_ms` is the bounded "reconciliation cap
        // reached" marker; a complete rebuild replaces it with a timestamp.
        let scope_stale_reason = match state {
            Some((dirty, rebuilt_at_ms)) => {
                if rebuilt_at_ms.is_some_and(|value| value < 0) {
                    Some("reconcile_cap_exceeded")
                } else if dirty != 0 {
                    Some("reconcile_pending")
                } else {
                    None
                }
            }
            None => Some("reconcile_pending"),
        };
        if let Some(reason) = scope_stale_reason {
            stale = true;
            if stale_reason.as_deref() != Some("reconcile_cap_exceeded") {
                stale_reason = Some(reason.into());
            }
        }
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
        stale_reason,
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
        // Negative `rebuilt_at_ms` is a bounded overflow marker; the next
        // complete rebuild replaces it with the rebuild timestamp.
        connection.execute(
            "UPDATE memory_awareness_state SET facets_dirty=1,rebuilt_at_ms=-1,updated_at_ms=?2 WHERE scope_key=?1",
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
            let decoded = if let Some(cursor) = filter.cursor.as_deref() {
                if cursor.len() > 512 {
                    return Err(StoreError("Invalid memory search cursor.".into()));
                }
                let bytes = decode_base64url(cursor)
                    .ok_or_else(|| StoreError("Invalid memory search cursor.".into()))?;
                let token: UnifiedCursor = serde_json::from_slice(&bytes)
                    .map_err(|_| StoreError("Invalid memory search cursor.".into()))?;
                if token.filter_hash != filter_hash || token.scope_hash != scope_hash {
                    return Err(StoreError("Invalid memory search cursor.".into()));
                }
                Some(token)
            } else {
                None
            };
            let (last_at, last_type, last_id) = decoded
                .as_ref()
                .map(|value| {
                    (
                        Some(value.last_at_ms),
                        Some(value.last_type.as_str()),
                        Some(value.last_id.as_str()),
                    )
                })
                .unwrap_or((None, None, None));
            let cursor_upper = decoded.as_ref().map(|cursor| cursor.upper_at_ms);
            // One prepared statement evaluates the shared lexical base once.
            // `base` is materialized so the FTS/union work feeds the upper
            // bound, exact total and page from one read snapshot; the LEFT JOIN
            // keeps the metadata row when the page is empty.
            let sql = format!(
                "WITH base AS MATERIALIZED ({base}),
                 meta AS MATERIALIZED (SELECT COALESCE(MAX(updated_at_ms),0) AS upper FROM base),
                 bounded AS MATERIALIZED (SELECT b.* FROM base b, meta WHERE b.updated_at_ms<=CASE WHEN ?9 IS NULL THEN meta.upper ELSE ?9 END),
                 page AS MATERIALIZED (SELECT object_type,object_id,title,body,status,kind,updated_at_ms,source_label,cold_at_ms FROM bounded WHERE (?10 IS NULL OR updated_at_ms<?11 OR (updated_at_ms=?11 AND (object_type>?12 OR (object_type=?12 AND object_id>?13)))) ORDER BY updated_at_ms DESC,object_type,object_id LIMIT ?14)
                 SELECT meta.upper,(SELECT COUNT(*) FROM bounded) AS total,p.object_type,p.object_id,p.title,p.body,p.status,p.kind,p.updated_at_ms,p.source_label,p.cold_at_ms
                 FROM meta LEFT JOIN page p ON 1=1
                 ORDER BY p.updated_at_ms DESC,p.object_type,p.object_id"
            );
            let mut statement = connection.prepare(&sql)?;
            let rows = statement.query_map(
                params![
                    fts_owned,
                    folder,
                    i64::from(allow_global),
                    agent,
                    filter.object_type.as_deref(),
                    filter.status.as_deref(),
                    filter.kind.as_deref(),
                    filter.since_ms,
                    cursor_upper,
                    last_at,
                    last_at,
                    last_type,
                    last_id,
                    (filter.limit + 1) as i64
                ],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, Option<String>>(2)?,
                        row.get::<_, Option<String>>(3)?,
                        row.get::<_, Option<String>>(4)?,
                        row.get::<_, Option<String>>(5)?,
                        row.get::<_, Option<String>>(6)?,
                        row.get::<_, Option<String>>(7)?,
                        row.get::<_, Option<i64>>(8)?,
                        row.get::<_, Option<String>>(9)?,
                        row.get::<_, Option<i64>>(10)?,
                    ))
                },
            )?;
            let mut upper = 0_i64;
            let mut total = 0_i64;
            let mut page_rows = Vec::new();
            for row in rows {
                let (
                    row_upper,
                    row_total,
                    object_type,
                    object_id,
                    title,
                    body,
                    status,
                    item_kind,
                    updated_at_ms,
                    source_label,
                    cold_at_ms,
                ) = row?;
                upper = row_upper;
                total = row_total;
                if let (
                    Some(object_type),
                    Some(object_id),
                    Some(title),
                    Some(body),
                    Some(status),
                    Some(updated_at_ms),
                ) = (object_type, object_id, title, body, status, updated_at_ms)
                {
                    page_rows.push((
                        object_type,
                        object_id,
                        title,
                        body,
                        status,
                        item_kind,
                        updated_at_ms,
                        source_label,
                        cold_at_ms,
                    ));
                }
            }
            let has_more = page_rows.len() > filter.limit;
            let items = page_rows
                .into_iter()
                .take(filter.limit)
                .map(
                    |(
                        kind,
                        id,
                        title,
                        body,
                        status,
                        item_kind,
                        updated_at_ms,
                        source_label,
                        cold_at_ms,
                    )| MemoryUnifiedItem {
                        id: format!(
                            "{}:{}",
                            match kind.as_str() {
                                "fact" => "mem",
                                "episode" => "episode",
                                _ => "summary",
                            },
                            id
                        ),
                        object_type: kind,
                        title: byte_bounded_single_line(&title, 200),
                        snippet: byte_bounded_single_line(&body, 512),
                        status: Some(status),
                        kind: item_kind,
                        updated_at_ms,
                        source_label: source_label
                            .map(|value| byte_bounded_single_line(&value, 300)),
                        cold: cold_at_ms.is_some(),
                        cold_at_ms,
                    },
                )
                .collect::<Vec<_>>();
            let next_cursor = if has_more {
                let last = items
                    .last()
                    .ok_or_else(|| StoreError("Cannot encode empty memory page.".into()))?;
                let (_, last_id) = last.id.split_once(':').unwrap_or(("", last.id.as_str()));
                let token = UnifiedCursor {
                    filter_hash,
                    scope_hash,
                    upper_at_ms: upper,
                    last_at_ms: last.updated_at_ms,
                    last_type: last.object_type.clone(),
                    last_id: last_id.to_owned(),
                };
                let encoded = encode_base64url(
                    &serde_json::to_vec(&token)
                        .map_err(|_| StoreError("Cannot encode memory cursor.".into()))?,
                );
                if encoded.len() > 512 {
                    return Err(StoreError("Memory search cursor exceeds 512 bytes.".into()));
                }
                Some(encoded)
            } else {
                None
            };
            Ok(MemoryUnifiedPage {
                items,
                total,
                next_cursor,
                snapshot_upper_bound_ms: upper,
            })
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
            .retrieve_memories_for_agent_context(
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
                        "SELECT e.id,e.title,e.summary,i.updated_at_ms FROM memory_unified_index i JOIN memory_unified_fts ON memory_unified_fts.rowid=i.rowid JOIN memory_episodes e ON e.id=i.object_id WHERE i.object_kind='episode' AND i.subject_key=?2 AND i.folder_id=?3 AND e.cold_at_ms IS NULL AND e.retention_class IN ('hot','warm') AND memory_unified_fts MATCH ?1 ORDER BY bm25(memory_unified_fts),i.updated_at_ms DESC,i.object_id LIMIT 64"
                    } else {
                        "SELECT s.id,s.title,s.summary,i.updated_at_ms FROM memory_unified_index i JOIN memory_unified_fts ON memory_unified_fts.rowid=i.rowid JOIN memory_summary_nodes s ON s.id=i.object_id WHERE i.object_kind='summary' AND i.subject_key=?2 AND i.folder_id=?3 AND s.cold_at_ms IS NULL AND s.retention_class IN ('hot','warm') AND memory_unified_fts MATCH ?1 ORDER BY bm25(memory_unified_fts),i.updated_at_ms DESC,i.object_id LIMIT 64"
                    };
                    let mut statement=connection.prepare(sql)?;
                    let rows=statement.query_map(params![fts,agent_id,folder_id],|row|Ok((row.get::<_,String>(0)?,row.get::<_,String>(1)?,row.get::<_,String>(2)?,row.get::<_,i64>(3)?)))?.collect::<Result<Vec<_>,_>>()?;
                    for (id,title,text,updated) in rows {
                        seen.insert(id.clone());
                        candidates.push(RankedContextCandidate{relevance:context_match_count(&terms,&title,&text),importance:if artifact=="summary" {2}else{1},item:AgentMemoryContextItem{id:format!("{artifact}:{id}"),object_type:artifact.into(),title,text,updated_at_ms:updated}});
                    }
                }
                if artifact=="episode" {
                    let mut statement=connection.prepare("SELECT id,title,summary,ended_at_ms FROM memory_episodes WHERE agent_id=?1 AND folder_id=?2 AND cold_at_ms IS NULL AND retention_class IN ('hot','warm') ORDER BY ended_at_ms DESC,id LIMIT 64")?;
                    for row in statement.query_map(params![agent_id,folder_id],|row|Ok((row.get::<_,String>(0)?,row.get::<_,String>(1)?,row.get::<_,String>(2)?,row.get::<_,i64>(3)?)))? {
                        let (id,title,text,updated)=row?;
                        if seen.insert(id.clone()) { candidates.push(RankedContextCandidate{relevance:context_match_count(&terms,&title,&text),importance:1,item:AgentMemoryContextItem{id:format!("episode:{id}"),object_type:"episode".into(),title,text,updated_at_ms:updated}}); }
                    }
                } else {
                    let mut statement=connection.prepare("SELECT id,title,summary,updated_at_ms FROM memory_summary_nodes WHERE agent_id=?1 AND folder_id=?2 AND cold_at_ms IS NULL AND retention_class IN ('hot','warm') ORDER BY level DESC,updated_at_ms DESC,id LIMIT 64")?;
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

    #[allow(clippy::too_many_arguments)]
    async fn insert_episode(
        store: &Store,
        agent_id: &str,
        folder_id: &str,
        id: &str,
        title: &str,
        summary: &str,
        retention_class: &str,
        ended_at_ms: i64,
    ) {
        let agent_id = agent_id.to_owned();
        let folder_id = folder_id.to_owned();
        let id = id.to_owned();
        let title = title.to_owned();
        let summary = summary.to_owned();
        let retention_class = retention_class.to_owned();
        store
            .call(move |connection| {
                connection.execute(
                    "INSERT INTO memory_episodes(id,agent_id,scope,folder_id,conversation_id,group_id,title,summary,source,started_at_ms,ended_at_ms,through_message_id,created_at_ms,retention_class) VALUES(?1,?2,'project',?3,NULL,NULL,?4,?5,'wake',?6,?7,NULL,?7,?8)",
                    params![id, agent_id, folder_id, title, summary, ended_at_ms - 1_000, ended_at_ms, retention_class],
                )?;
                Ok(())
            })
            .await
            .unwrap();
    }

    async fn bot_scope(store: &Store, name: &str) -> (BotRecord, EpisodeScope) {
        let bot = store.create_bot(Some(name.into())).await.unwrap();
        let scope = store
            .episode_scope_for_conversation(bot.conversation_id.clone())
            .await
            .unwrap()
            .unwrap();
        (bot, scope)
    }

    #[tokio::test]
    async fn episode_scope_is_the_bot_root_the_persistent_agent_and_nothing_else() {
        let (_directory, store, root, lead, ephemeral) = agents().await;
        let bot = store
            .get_bot(root.bot_id.clone().unwrap())
            .await
            .unwrap()
            .unwrap();
        let scope = store
            .episode_scope_for_conversation(bot.conversation_id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(scope.folder_id, bot.folder_id);
        assert_eq!(scope.agent_id, root.id, "a bot reads its main root agent");

        let lead_scope = store
            .episode_scope_for_conversation(lead.conversation_id.clone().unwrap())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(lead_scope.folder_id, lead.folder_id.clone().unwrap());
        assert_eq!(lead_scope.agent_id, lead.id, "an agent reads its own id");

        assert!(
            store
                .episode_scope_for_conversation(ephemeral.conversation_id.clone().unwrap())
                .await
                .unwrap()
                .is_none(),
            "an ephemeral agent has no episode scope"
        );
        let plain = store.create_conversation().await.unwrap();
        assert!(
            store
                .episode_scope_for_conversation(plain.id)
                .await
                .unwrap()
                .is_none(),
            "a plain chat has no episode scope"
        );
    }

    #[tokio::test]
    async fn episode_search_never_crosses_the_agent_or_folder_fence() {
        let (_directory, store, root, lead, _ephemeral) = agents().await;
        let bot = store
            .get_bot(root.bot_id.clone().unwrap())
            .await
            .unwrap()
            .unwrap();
        let own = store
            .episode_scope_for_conversation(bot.conversation_id.clone())
            .await
            .unwrap()
            .unwrap();
        let (_sibling_bot, sibling) = bot_scope(&store, "Sibling").await;
        insert_episode(
            &store,
            &own.agent_id,
            &own.folder_id,
            "episode:own",
            "Regatta checklist",
            "The regatta checklist lives in this bot's own folder.",
            "warm",
            5_000,
        )
        .await;
        // Same folder, different agent: the agent id is a second fence.
        insert_episode(
            &store,
            &lead.id,
            &own.folder_id,
            "episode:same-folder-sibling",
            "Regatta sibling",
            "A sibling agent shares this folder.",
            "warm",
            4_000,
        )
        .await;
        insert_episode(
            &store,
            &sibling.agent_id,
            &sibling.folder_id,
            "episode:sibling",
            "Regatta elsewhere",
            "Another bot owns this regatta.",
            "warm",
            3_000,
        )
        .await;

        let own_hits = store
            .search_episodes(own.clone(), "regatta".into(), 8)
            .await
            .unwrap();
        assert_eq!(own_hits.len(), 1, "same-folder sibling is excluded");
        assert_eq!(own_hits[0].episode.id, "episode:own");

        let sibling_hits = store
            .search_episodes(sibling, "regatta".into(), 8)
            .await
            .unwrap();
        assert_eq!(sibling_hits.len(), 1);
        assert_eq!(sibling_hits[0].episode.id, "episode:sibling");

        let lead_scope = store
            .episode_scope_for_conversation(lead.conversation_id.clone().unwrap())
            .await
            .unwrap()
            .unwrap();
        assert!(
            store
                .search_episodes(lead_scope, "regatta checklist".into(), 8)
                .await
                .unwrap()
                .is_empty(),
            "a parent reads none of the bot folder"
        );
    }

    #[tokio::test]
    async fn persistent_agent_without_its_own_folder_inherits_its_bots_folder_only() {
        let (_directory, store, root, _lead, _ephemeral) = agents().await;
        let bot = store
            .get_bot(root.bot_id.clone().unwrap())
            .await
            .unwrap()
            .unwrap();
        let other_bot = bot_scope(&store, "Other folder fallback").await.0;
        // The root agent is the one persistent agent attached to this bot. Give
        // it a conversation of its own (not the bot's main conversation) and no
        // folder, so the scope resolves only through the bot-folder fallback.
        let agent_conversation = store.create_conversation().await.unwrap();
        store
            .call({
                let agent_id = root.id.clone();
                let conversation_id = agent_conversation.id.clone();
                move |connection| {
                    connection.execute(
                        "UPDATE agents SET folder_id=NULL, conversation_id=?2 WHERE id=?1",
                        params![agent_id, conversation_id],
                    )?;
                    Ok(())
                }
            })
            .await
            .unwrap();
        let scope = store
            .episode_scope_for_conversation(agent_conversation.id.clone())
            .await
            .unwrap()
            .expect("a persistent agent attached to a bot has a scope");
        assert_eq!(scope.agent_id, root.id);
        assert_eq!(
            scope.folder_id, bot.folder_id,
            "the fallback resolves the attached bot's folder, not the bot row id"
        );
        assert_ne!(scope.folder_id, other_bot.folder_id);

        insert_episode(
            &store,
            &scope.agent_id,
            &scope.folder_id,
            "episode:fallback",
            "Harbour fallback",
            "The fallback finds this episode.",
            "warm",
            5_000,
        )
        .await;
        let hits = store
            .search_episodes(scope.clone(), "harbour fallback".into(), 8)
            .await
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].episode.id, "episode:fallback");

        let other = store
            .episode_scope_for_conversation(other_bot.conversation_id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_ne!(other.folder_id, scope.folder_id);
        assert!(
            store
                .search_episodes(other, "harbour fallback".into(), 8)
                .await
                .unwrap()
                .is_empty(),
            "another bot's folder cannot see the fallback episode"
        );

        let mismatched = store
            .create_folder("Mismatched folder".into())
            .await
            .unwrap();
        store
            .call({
                let agent_id = root.id.clone();
                let folder_id = mismatched.id.clone();
                move |connection| {
                    connection.execute(
                        "UPDATE agents SET folder_id=?2 WHERE id=?1",
                        params![agent_id, folder_id],
                    )?;
                    Ok(())
                }
            })
            .await
            .unwrap();
        let mismatched_scope = store
            .episode_scope_for_conversation(agent_conversation.id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(mismatched_scope.folder_id, mismatched.id);
        assert!(
            store
                .search_episodes(mismatched_scope, "harbour fallback".into(), 8)
                .await
                .unwrap()
                .is_empty(),
            "an explicit mismatched folder never widens into the bot folder"
        );
    }

    #[tokio::test]
    async fn episode_search_reads_hot_warm_cold_excludes_archive_and_changes_no_class() {
        let (_directory, store, _root, _lead, _ephemeral) = agents().await;
        let (_bot, scope) = bot_scope(&store, "Retention").await;
        let scoped = [
            ("episode:hot", "Saffron harbour", "hot"),
            ("episode:warm", "Marigold harbour", "warm"),
            ("episode:cold", "Cobalt harbour", "cold"),
            ("episode:archive", "Obsidian harbour", "archive"),
        ];
        for (index, (id, title, retention)) in scoped.iter().enumerate() {
            insert_episode(
                &store,
                &scope.agent_id,
                &scope.folder_id,
                id,
                title,
                "A retained episode in the bot's own folder.",
                retention,
                10_000 - index as i64,
            )
            .await;
        }
        for (term, id, retention) in [
            ("saffron", "episode:hot", "hot"),
            ("marigold", "episode:warm", "warm"),
            ("cobalt", "episode:cold", "cold"),
        ] {
            let hits = store
                .search_episodes(scope.clone(), term.into(), 8)
                .await
                .unwrap();
            assert_eq!(hits.len(), 1, "{retention} is searchable");
            assert_eq!(hits[0].episode.id, id);
            assert_eq!(hits[0].retention_class, retention);
        }
        assert!(
            store
                .search_episodes(scope.clone(), "obsidian".into(), 8)
                .await
                .unwrap()
                .is_empty(),
            "archive is out of model retrieval"
        );
        let classes: Vec<String> = store
            .call(move |connection| {
                let mut statement = connection
                    .prepare("SELECT retention_class FROM memory_episodes ORDER BY id")?;
                Ok(statement
                    .query_map([], |row| row.get::<_, String>(0))?
                    .collect::<Result<Vec<_>, _>>()?)
            })
            .await
            .unwrap();
        assert_eq!(classes, vec!["archive", "cold", "hot", "warm"]);
    }

    #[tokio::test]
    async fn episode_search_ranks_hot_above_warm_above_cold_deterministically() {
        let (_directory, store, _root, _lead, _ephemeral) = agents().await;
        let (_bot, scope) = bot_scope(&store, "Ranking").await;
        for (index, (id, retention)) in [
            ("episode:hot", "hot"),
            ("episode:warm", "warm"),
            ("episode:cold", "cold"),
        ]
        .iter()
        .enumerate()
        {
            insert_episode(
                &store,
                &scope.agent_id,
                &scope.folder_id,
                id,
                "Lighthouse deployment review",
                "The lighthouse deployment review text is identical for every class.",
                retention,
                9_000 - index as i64,
            )
            .await;
        }
        // Same class: the newer ended_at wins the tie-break.
        insert_episode(
            &store,
            &scope.agent_id,
            &scope.folder_id,
            "episode:beacon-old",
            "Beacon ledger",
            "The beacon ledger text is identical.",
            "cold",
            1_000,
        )
        .await;
        insert_episode(
            &store,
            &scope.agent_id,
            &scope.folder_id,
            "episode:beacon-new",
            "Beacon ledger",
            "The beacon ledger text is identical.",
            "cold",
            2_000,
        )
        .await;

        let first = store
            .search_episodes(scope.clone(), "lighthouse".into(), 8)
            .await
            .unwrap();
        let ids = first
            .iter()
            .map(|hit| hit.episode.id.as_str())
            .collect::<Vec<_>>();
        assert_eq!(
            ids,
            vec!["episode:hot", "episode:warm", "episode:cold"],
            "the retention boost orders hot above warm above cold"
        );
        assert!(first[0].score > first[1].score);
        assert!(first[1].score > first[2].score);

        let again = store
            .search_episodes(scope.clone(), "lighthouse".into(), 8)
            .await
            .unwrap();
        assert_eq!(
            first.iter().map(|hit| &hit.episode.id).collect::<Vec<_>>(),
            again.iter().map(|hit| &hit.episode.id).collect::<Vec<_>>(),
            "the same store and query return the same order"
        );
        assert_eq!(
            first.iter().map(|hit| hit.score).collect::<Vec<_>>(),
            again.iter().map(|hit| hit.score).collect::<Vec<_>>()
        );

        let beacons = store
            .search_episodes(scope, "beacon".into(), 8)
            .await
            .unwrap();
        assert_eq!(
            beacons
                .iter()
                .map(|hit| hit.episode.id.as_str())
                .collect::<Vec<_>>(),
            vec!["episode:beacon-new", "episode:beacon-old"],
            "ended_at_ms breaks a same-class tie"
        );
    }

    /// The conversation summary node mirrors the compaction's
    /// rolling summary. A seed write on a claimed branch is refused, so the
    /// node is not overwritten by the extraction.
    #[tokio::test]
    async fn the_conversation_node_mirrors_the_compaction_after_a_seed() {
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
        let message_id = format!("{branch}-node-mirror");
        {
            let conversation = conversation.clone();
            let branch = branch.clone();
            let id = message_id.clone();
            store
                .call(move |connection| {
                    connection.execute(
                        "INSERT INTO messages(id,conversation_id,branch_id,parent_id,role,content_json,created_at_ms) VALUES(?1,?2,?3,NULL,'user','[{\"type\":\"text\",\"text\":\"A durable turn.\"}]',1)",
                        rusqlite::params![id, conversation, branch],
                    )?;
                    connection.execute(
                        "UPDATE branches SET tip_message_id=?2 WHERE id=?1",
                        rusqlite::params![branch, id],
                    )?;
                    Ok(())
                })
                .await
                .unwrap();
        }
        let digest = "Compacted conversation turns: - owner: a durable decision".to_owned();
        store
            .apply_conversation_summary_archiving(
                conversation.clone(),
                branch.clone(),
                message_id,
                digest.clone(),
                0,
                0,
            )
            .await
            .unwrap();
        let refused = store
            .apply_conversation_summary(
                conversation.clone(),
                branch.clone(),
                "The owner's own note about the rollout.".into(),
                1,
                6,
            )
            .await
            .unwrap();
        assert_eq!(refused, SummaryUpdate::Claimed);
        let bundle = store
            .agent_memory_bundle(lead.id.clone())
            .await
            .unwrap()
            .unwrap();
        let node = bundle.nodes.iter().find(|node| node.level == 1).unwrap();
        assert_eq!(
            node.summary, digest,
            "the node mirrors the compaction's rolling summary"
        );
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
    async fn deleting_a_bot_clears_a_grouped_episode_without_an_awareness_conflict() {
        let (_directory, store, root, lead, _ephemeral) = agents().await;
        let bot = store
            .get_bot(root.bot_id.clone().unwrap())
            .await
            .unwrap()
            .unwrap();
        let folder_id = lead.folder_id.clone().unwrap();
        let group = store
            .create_task_group(NewTaskGroup {
                id: Some("awareness-group".into()),
                lead_agent_id: lead.id.clone(),
                parent_group_id: None,
                title: "Awareness cascade".into(),
                goal: "Leave no orphaned awareness state.".into(),
                priority: 1,
                budget_tokens: 0,
                deadline_ms: None,
            })
            .await
            .unwrap();
        store
            .call({
                let agent_id = lead.id.clone();
                let folder_id = folder_id.clone();
                let group_id = group.id.clone();
                move |connection| {
                    connection.execute(
                        "INSERT INTO memory_episodes(id,agent_id,scope,folder_id,group_id,title,summary,source,started_at_ms,ended_at_ms,created_at_ms) VALUES('grouped-episode',?1,'project',?2,?3,'Grouped episode','Grouped summary','task',1,2,2)",
                        params![agent_id, folder_id, group_id],
                    )?;
                    Ok(())
                }
            })
            .await
            .unwrap();
        let scope_key = format!("project:{folder_id}");
        let state_before = store
            .call({
                let scope_key = scope_key.clone();
                move |connection| {
                    connection
                        .query_row(
                            "SELECT count(*) FROM memory_awareness_state WHERE scope_key=?1",
                            [scope_key],
                            |row| row.get::<_, i64>(0),
                        )
                        .map_err(Into::into)
                }
            })
            .await
            .unwrap();
        assert_eq!(state_before, 1);
        assert!(store.delete_bot(bot.id).await.unwrap());
        let remaining = store
            .call({
                let scope_key = scope_key.clone();
                let lead_id = lead.id.clone();
                let group_id = group.id.clone();
                move |connection| {
                    let episodes: i64 = connection.query_row(
                        "SELECT count(*) FROM memory_episodes WHERE agent_id=?1",
                        [&lead_id],
                        |row| row.get(0),
                    )?;
                    let groups: i64 = connection.query_row(
                        "SELECT count(*) FROM task_groups WHERE id=?1",
                        [&group_id],
                        |row| row.get(0),
                    )?;
                    let states: i64 = connection.query_row(
                        "SELECT count(*) FROM memory_awareness_state WHERE scope_key=?1",
                        [&scope_key],
                        |row| row.get(0),
                    )?;
                    Ok((episodes, groups, states))
                }
            })
            .await
            .unwrap();
        assert_eq!(remaining, (0, 0, 0));
        assert!(store.get_agent(lead.id).await.unwrap().is_none());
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

    async fn remember_lead(store: &Store, agent: &AgentRecord) -> Result<(), StoreError> {
        store
            .write_agent_memory(
                agent.id.clone(),
                "item-1".into(),
                "run-1".into(),
                "Release note".into(),
                "The release package is signed.".into(),
                "fact".into(),
                "The release package is signed.".into(),
                "observed in the verified task item".into(),
                Vec::new(),
                true,
                10,
            )
            .await
            .map(|_| ())
    }

    #[tokio::test]
    async fn memory_off_and_the_global_pause_gate_agent_reads_and_writes() {
        let (_directory, store, _root, lead, _ephemeral) = agents().await;
        let folder = lead.folder_id.clone().unwrap();
        store
            .create_memory(project_memory(
                &folder,
                "Reporting queue",
                "The reporting queue runs on QUARTZ-FACT.",
            ))
            .await
            .unwrap();
        let enabled = store
            .agent_memory_prompt_read(lead.id.clone(), "reporting queue".into(), Vec::new(), 8)
            .await
            .unwrap()
            .unwrap();
        assert!(
            enabled
                .memories
                .iter()
                .any(|item| item.title == "Reporting queue")
        );

        // The global pause empties the agent prompt read and refuses writes, so
        // a paused setting cannot still hand stored memory to a provider.
        store.set_memory_enabled(false).await.unwrap();
        let paused = store
            .agent_memory_prompt_read(lead.id.clone(), "reporting queue".into(), Vec::new(), 8)
            .await
            .unwrap()
            .unwrap();
        assert!(paused.memories.is_empty());
        assert!(paused.episodes.is_empty());
        assert!(paused.nodes.is_empty());
        assert!(
            remember_lead(&store, &lead)
                .await
                .unwrap_err()
                .0
                .contains("Memory is off")
        );

        // A project `off` mode refuses the write just as the pause does.
        store.set_memory_enabled(true).await.unwrap();
        store
            .set_folder_memory_mode(folder, "off".into())
            .await
            .unwrap();
        assert!(
            remember_lead(&store, &lead)
                .await
                .unwrap_err()
                .0
                .contains("Memory is off")
        );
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

    async fn begin_wake_run(store: &Store, conversation_id: &str) -> String {
        store
            .begin_run(BeginRun {
                scheduled_task_run_id: None,
                conversation_id: conversation_id.into(),
                user_content: "Wake episode test".into(),
                tool: None,
                attachments: vec![],
                evidence_ids: vec![],
                model_connection_id: "test-connection".into(),
                model_id: "test-model".into(),
            })
            .await
            .unwrap()
            .run
            .id
    }

    async fn insert_completed_bot_wake(
        store: &Store,
        bot_id: &str,
        run_id: &str,
        wake_id: &str,
        reason: &str,
        labels: &[&str],
    ) -> bool {
        let bot_id = bot_id.to_owned();
        let run_id = run_id.to_owned();
        let wake_id = wake_id.to_owned();
        let reason = reason.to_owned();
        let labels = labels
            .iter()
            .map(|label| label.to_string())
            .collect::<Vec<_>>();
        store
            .call(move |connection| {
                let transaction =
                    connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
                transaction.execute(
                    "INSERT INTO bot_wakes
                       (id,bot_id,trigger,reason,state,scheduled_for_ms,started_at_ms,
                        finished_at_ms,run_id,created_at_ms)
                     VALUES(?1,?2,'manual',?3,'completed',1,2,3,?4,1)",
                    params![wake_id, bot_id, reason, run_id],
                )?;
                for (index, label) in labels.iter().enumerate() {
                    let event_json = serde_json::json!({
                        "event": {"type": "tool_activity", "label": label}
                    })
                    .to_string();
                    transaction.execute(
                        "INSERT INTO run_events
                           (run_id,sequence,version,event_json,terminal,created_at_ms)
                         VALUES(?1,?2,1,?3,0,4)",
                        params![run_id, index as i64 + 1, event_json],
                    )?;
                }
                let inserted = insert_bot_wake_episode(&transaction, &wake_id, 5)?;
                transaction.commit()?;
                Ok(inserted)
            })
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn completed_bot_wake_records_deduplicated_tools_and_a_bounded_summary() {
        let (_directory, store, root, lead, _ephemeral) = agents().await;
        let bot_id = root.bot_id.clone().unwrap();
        let run_id = begin_wake_run(&store, lead.conversation_id.as_deref().unwrap()).await;
        let reason = "é".repeat(2000);
        assert!(
            insert_completed_bot_wake(
                &store,
                &bot_id,
                &run_id,
                "wake-tools",
                &reason,
                &[
                    " web search ",
                    "workspace read",
                    "web search",
                    "workspace write",
                    "shell"
                ],
            )
            .await
        );
        let episode = store
            .bot_memory_episodes(bot_id, None, 20)
            .await
            .unwrap()
            .into_iter()
            .find(|episode| episode.id == format!("episode:{}:wake:wake-tools", root.id))
            .unwrap();
        assert!(
            episode
                .summary
                .contains("Tools: web search, workspace read, workspace write.")
        );
        assert!(!episode.summary.contains("shell"));
        assert!(episode.summary.contains("Trigger: manual."));
        assert!(
            episode
                .summary
                .contains(&format!("Reason: {}.", bounded_text(&reason, 600)))
        );
        assert!(episode.summary.contains("Outcome: completed."));
        assert!(episode.summary.contains("Tokens: 0."));
        assert!(episode.summary.len() <= 4096);
    }

    #[tokio::test]
    async fn completed_bot_wake_without_tool_activity_says_none_recorded() {
        let (_directory, store, root, lead, _ephemeral) = agents().await;
        let bot_id = root.bot_id.clone().unwrap();
        let run_id = begin_wake_run(&store, lead.conversation_id.as_deref().unwrap()).await;
        assert!(
            insert_completed_bot_wake(
                &store,
                &bot_id,
                &run_id,
                "wake-no-tools",
                "A quiet wake",
                &[]
            )
            .await
        );
        let episode = store
            .bot_memory_episodes(bot_id, None, 20)
            .await
            .unwrap()
            .into_iter()
            .find(|episode| episode.id.ends_with(":wake:wake-no-tools"))
            .unwrap();
        assert!(episode.summary.contains("Tools: none recorded."));
    }

    #[test]
    fn wake_tool_label_text_is_capped_at_120_bytes() {
        let rendered = render_bot_wake_tool_labels(Ok(vec!["é".repeat(80)]));
        let text = rendered
            .strip_prefix("Tools: ")
            .unwrap()
            .strip_suffix('.')
            .unwrap();
        assert_eq!(text.len(), 120);
        assert_eq!(text, "é".repeat(60));
    }

    #[test]
    fn wake_tool_label_query_errors_render_not_recorded() {
        assert_eq!(
            render_bot_wake_tool_labels(Err(rusqlite::Error::InvalidQuery)),
            "Tools: not recorded."
        );
    }

    #[tokio::test]
    async fn prompt_context_excludes_cold_and_archived_rows_with_null_cold_timestamp() {
        let (_directory, store, _root, lead, _ephemeral) = agents().await;
        let folder_id = lead.folder_id.clone().unwrap();
        for (id, retention) in [
            ("context-episode-hot", "hot"),
            ("context-episode-warm", "warm"),
            ("context-episode-cold", "cold"),
            ("context-episode-archive", "archive"),
        ] {
            insert_episode(
                &store,
                &lead.id,
                &folder_id,
                id,
                &format!("{retention} harbour episode"),
                "A retention-classified episode about the harbour.",
                retention,
                10_000,
            )
            .await;
        }
        let agent_id = lead.id.clone();
        let folder_id = folder_id.clone();
        store
            .call(move |connection| {
                for (id, retention) in [
                    ("context-summary-hot", "hot"),
                    ("context-summary-warm", "warm"),
                    ("context-summary-cold", "cold"),
                    ("context-summary-archive", "archive"),
                ] {
                    connection.execute(
                        "INSERT INTO memory_summary_nodes(id,agent_id,scope,folder_id,level,title,summary,version,updated_at_ms,retention_class) VALUES(?1,?2,'project',?3,1,?4,'A retention-classified summary about the harbour.',1,?5,?6)",
                        params![id, &agent_id, &folder_id, format!("{retention} harbour summary"), 10_000_i64, retention],
                    )?;
                }
                Ok(())
            })
            .await
            .unwrap();
        // Every row above has cold_at_ms NULL, so the retention filter alone
        // must exclude cold/archive rows on both the FTS and fallback paths.
        for terms in [vec!["harbour".to_owned()], Vec::new()] {
            let context = store
                .agent_memory_context(
                    MemorySubject::Agent {
                        agent_id: lead.id.clone(),
                    },
                    terms,
                    8 * 1024,
                )
                .await
                .unwrap()
                .unwrap();
            let ids = context
                .items
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>();
            for expected in [
                "episode:context-episode-hot",
                "episode:context-episode-warm",
                "summary:context-summary-hot",
                "summary:context-summary-warm",
            ] {
                assert!(ids.contains(&expected), "missing {expected}: {ids:?}");
            }
            for excluded in [
                "episode:context-episode-cold",
                "episode:context-episode-archive",
                "summary:context-summary-cold",
                "summary:context-summary-archive",
            ] {
                assert!(!ids.contains(&excluded), "unexpected {excluded}: {ids:?}");
            }
        }
    }
}
