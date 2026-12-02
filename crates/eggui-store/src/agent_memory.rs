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

/// Memory M028: the episode rows a bot or persistent agent may search.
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
            let mut statement = connection.prepare("SELECT id,agent_id,scope,folder_id,conversation_id,group_id,title,summary,source,started_at_ms,ended_at_ms,through_message_id,created_at_ms FROM memory_episodes WHERE agent_id=?1 AND folder_id=?2 ORDER BY ended_at_ms DESC,id LIMIT 100")?;
            let episodes = statement.query_map(params![id,folder], row_episode)?.collect::<Result<Vec<_>,_>>()?;
            let mut statement = connection.prepare("SELECT id,agent_id,scope,folder_id,parent_id,level,title,summary,through_message_id,version,updated_at_ms FROM memory_summary_nodes WHERE agent_id=?1 AND folder_id=?2 ORDER BY level DESC,updated_at_ms DESC,id LIMIT 100")?;
            let nodes = statement.query_map(params![id,folder], row_summary_node)?.collect::<Result<Vec<_>,_>>()?;
            Ok(Some(AgentMemoryBundle { agent_id:id, folder_id, lifetime, state, read_only, memories, episodes, nodes }))
        }).await
    }

    /// Memory M016: the bot's own hot/warm episodes for its context tail.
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
                        e.through_message_id,e.created_at_ms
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

    /// Memory M028: the episode scope a conversation's actor may search.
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
                     LEFT JOIN folders bf ON bf.id=b.id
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

    /// Memory M028: ranked full-text search over one actor's own episodes.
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
                        e.through_message_id,e.created_at_ms,e.retention_class,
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
                        let retention_class: String = row.get(13)?;
                        let rank: f64 = row.get(14)?;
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
                    "SELECT id,agent_id,scope,folder_id,conversation_id,group_id,title,summary,source,started_at_ms,ended_at_ms,through_message_id,created_at_ms FROM memory_episodes WHERE agent_id=?1 AND folder_id=?2 AND retention_class IN ('hot','warm') ORDER BY ended_at_ms DESC,id DESC LIMIT 16",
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
                        "SELECT id,agent_id,scope,folder_id,parent_id,level,title,summary,through_message_id,version,updated_at_ms FROM memory_summary_nodes WHERE agent_id=?1 AND folder_id=?2 AND retention_class IN ('hot','warm') ORDER BY level DESC,updated_at_ms DESC,id LIMIT 1",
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

/// Memory M016: one deterministic episode for a completed bot wake.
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

    /// Bots M021: the conversation summary node mirrors the compaction's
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
}
