//! Portable records for the durable agent system. Runtime and capability state stays local.
use super::*;
use rusqlite::{Connection, OptionalExtension, Transaction};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PortablePage {
    pub id: String,
    pub parent_id: Option<String>,
    pub title: String,
    pub body_md: String,
    pub revision: i64,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    pub archived_at_ms: Option<i64>,
    pub source_conversation_id: Option<String>,
    pub source_message_id: Option<String>,
    pub source_run_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PortableBot {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub color: String,
    pub instructions: Option<String>,
    pub onboarding: String,
    pub conversation_id: String,
    pub folder_id: Option<String>,
    pub model_connection_id: Option<String>,
    pub model_id: Option<String>,
    pub daily_token_budget: i64,
    pub continuity: Option<String>,
    pub continuity_version: i64,
    pub created_at_ms: i64,
}

fn default_agent_tools_mode() -> String {
    "restricted".into()
}

fn default_agent_workspace_mode() -> String {
    "share".into()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PortableAgent {
    pub id: String,
    pub bot_id: Option<String>,
    pub kind: String,
    pub parent_agent_id: Option<String>,
    pub depth: i64,
    pub lifetime: String,
    pub state: String,
    pub name: String,
    pub instructions: Option<String>,
    pub conversation_id: Option<String>,
    pub folder_id: Option<String>,
    pub model_connection_id: Option<String>,
    pub model_id: Option<String>,
    pub daily_token_budget: i64,
    #[serde(default)]
    pub budget_percent: Option<i64>,
    #[serde(default = "default_agent_tools_mode")]
    pub tools_mode: String,
    #[serde(default = "default_agent_workspace_mode")]
    pub workspace_mode: String,
    pub slot_budget: i64,
    pub continuity: Option<String>,
    pub continuity_version: i64,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PortableAgentMessage {
    pub id: String,
    pub from_agent_id: String,
    pub to_agent_id: String,
    pub group_id: Option<String>,
    pub item_id: Option<String>,
    pub kind: String,
    pub body: String,
    pub status: String,
    pub created_at_ms: i64,
    pub answered_at_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PortableAgentNote {
    pub id: String,
    pub author_agent_id: String,
    pub subject_agent_id: String,
    pub body: String,
    pub tags: String,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PortableBlackboardEntry {
    pub id: String,
    pub group_id: String,
    pub author_agent_id: String,
    pub kind: String,
    pub title: String,
    pub body: String,
    pub tags: String,
    pub status: String,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PortableTaskGroup {
    pub id: String,
    pub lead_agent_id: String,
    pub parent_group_id: Option<String>,
    pub title: String,
    pub goal: String,
    pub state: String,
    pub priority: i64,
    pub budget_tokens: i64,
    pub spent_tokens: i64,
    pub deadline_ms: Option<i64>,
    pub repurposed_from_group_id: Option<String>,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PortableTaskItem {
    pub id: String,
    pub group_id: String,
    pub parent_item_id: Option<String>,
    pub title: String,
    pub goal: String,
    pub acceptance: String,
    pub state: String,
    pub assignee_agent_id: Option<String>,
    pub budget_tokens: i64,
    pub spent_tokens: i64,
    pub deadline_ms: Option<i64>,
    pub result_json: Option<String>,
    pub verification: String,
    pub verified_by_agent_id: Option<String>,
    pub blocked_reason: Option<String>,
    pub attempts: i64,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    pub verified_at_ms: Option<i64>,
    pub waived_by_owner: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PortableTaskEvent {
    pub id: String,
    pub group_id: String,
    pub item_id: Option<String>,
    pub agent_id: Option<String>,
    pub kind: String,
    pub body: String,
    pub run_id: Option<String>,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PortableMemoryEpisode {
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
    /// Retrieval eligibility label (`hot`, `warm`, `cold`, `archive`).
    ///
    /// A legacy bundle written before this field existed deserializes as
    /// `None` and imports fail-closed as `archive` (not searchable). Omitting
    /// the field when it is `None` keeps the legacy bundle's original
    /// checksum valid; new bundles always carry the label so an older reader
    /// fails the checksum and refuses them instead of importing an unknown
    /// class as the searchable default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retention_class: Option<String>,
    /// When the row entered the cold tier; a legacy bundle deserializes this as
    /// `None` (not cold).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cold_at_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PortableMemorySummaryNode {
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
    /// Retrieval eligibility label (`hot`, `warm`, `cold`, `archive`), same
    /// legacy fail-closed rule as `PortableMemoryEpisode::retention_class`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retention_class: Option<String>,
    /// When the row entered the cold tier; a legacy bundle deserializes this as
    /// `None` (not cold).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cold_at_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PortableConversationSummary {
    pub conversation_id: String,
    pub branch_id: String,
    pub through_message_id: Option<String>,
    pub summary: String,
    pub version: i64,
    pub updated_at_ms: i64,
    pub previous_summary: Option<String>,
    pub previous_updated_at_ms: Option<i64>,
    pub rejected_updates: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PortableArchivedMessage {
    pub message_id: String,
    pub archived_at_ms: i64,
}

pub(super) struct PortableSections {
    pub(super) bots: Vec<PortableBot>,
    pub(super) agents: Vec<PortableAgent>,
    pub(super) agent_messages: Vec<PortableAgentMessage>,
    pub(super) agent_notes: Vec<PortableAgentNote>,
    pub(super) blackboard_entries: Vec<PortableBlackboardEntry>,
    pub(super) task_groups: Vec<PortableTaskGroup>,
    pub(super) task_items: Vec<PortableTaskItem>,
    pub(super) task_events: Vec<PortableTaskEvent>,
    pub(super) episodes: Vec<PortableMemoryEpisode>,
    pub(super) summary_nodes: Vec<PortableMemorySummaryNode>,
    pub(super) conversation_summaries: Vec<PortableConversationSummary>,
    pub(super) archived_messages: Vec<PortableArchivedMessage>,
    pub(super) pages: Vec<PortablePage>,
    pub(super) page_revisions: Vec<PageRevision>,
    pub(super) page_assets: Vec<PageAsset>,
}

pub(super) fn export_sections(connection: &Connection) -> Result<PortableSections, StoreError> {
    let bots = connection.prepare("SELECT b.id,b.name,b.icon,b.color,b.instructions,b.onboarding,b.conversation_id,(SELECT f.id FROM folders f WHERE f.bot_id=b.id),b.model_connection_id,b.model_id,b.daily_token_budget,b.continuity,b.continuity_version,b.created_at_ms FROM bots b ORDER BY b.created_at_ms,b.id")?
        .query_map([], |r| Ok(PortableBot { id:r.get(0)?,name:r.get(1)?,icon:r.get(2)?,color:r.get(3)?,instructions:r.get(4)?,onboarding:r.get(5)?,conversation_id:r.get(6)?,folder_id:r.get(7)?,model_connection_id:r.get(8)?,model_id:r.get(9)?,daily_token_budget:r.get(10)?,continuity:r.get(11)?,continuity_version:r.get(12)?,created_at_ms:r.get(13)? }))?.collect::<Result<Vec<_>,_>>()?;
    let agents = connection.prepare("SELECT a.id,a.bot_id,a.kind,a.parent_agent_id,a.depth,a.lifetime,a.state,a.name,a.instructions,a.conversation_id,a.folder_id,a.model_connection_id,a.model_id,a.daily_token_budget,a.budget_percent,a.tools_mode,a.slot_budget,CASE WHEN a.kind='main' THEN b.continuity ELSE NULL END,CASE WHEN a.kind='main' THEN b.continuity_version ELSE 0 END,a.created_at_ms,a.workspace_mode FROM agents a LEFT JOIN bots b ON b.id=a.bot_id ORDER BY a.created_at_ms,a.id")?
        .query_map([], |r| Ok(PortableAgent { id:r.get(0)?,bot_id:r.get(1)?,kind:r.get(2)?,parent_agent_id:r.get(3)?,depth:r.get(4)?,lifetime:r.get(5)?,state:r.get(6)?,name:r.get(7)?,instructions:r.get(8)?,conversation_id:r.get(9)?,folder_id:r.get(10)?,model_connection_id:r.get(11)?,model_id:r.get(12)?,daily_token_budget:r.get(13)?,budget_percent:r.get(14)?,tools_mode:r.get(15)?,slot_budget:r.get(16)?,continuity:r.get(17)?,continuity_version:r.get(18)?,created_at_ms:r.get(19)?,workspace_mode:r.get(20)? }))?.collect::<Result<Vec<_>,_>>()?;
    let agent_messages = connection.prepare("SELECT id,from_agent_id,to_agent_id,group_id,item_id,kind,body,status,created_at_ms,answered_at_ms FROM agent_messages ORDER BY created_at_ms,id")?
        .query_map([], |r| Ok(PortableAgentMessage { id:r.get(0)?,from_agent_id:r.get(1)?,to_agent_id:r.get(2)?,group_id:r.get(3)?,item_id:r.get(4)?,kind:r.get(5)?,body:r.get(6)?,status:r.get(7)?,created_at_ms:r.get(8)?,answered_at_ms:r.get(9)? }))?.collect::<Result<Vec<_>,_>>()?;
    let agent_notes = connection.prepare("SELECT id,author_agent_id,subject_agent_id,body,tags,created_at_ms,updated_at_ms FROM agent_notes ORDER BY created_at_ms,id")?
        .query_map([], |r| Ok(PortableAgentNote { id:r.get(0)?,author_agent_id:r.get(1)?,subject_agent_id:r.get(2)?,body:r.get(3)?,tags:r.get(4)?,created_at_ms:r.get(5)?,updated_at_ms:r.get(6)? }))?.collect::<Result<Vec<_>,_>>()?;
    let blackboard_entries = connection.prepare("SELECT id,group_id,author_agent_id,kind,title,body,tags,status,created_at_ms,updated_at_ms FROM blackboard_entries ORDER BY created_at_ms,id")?
        .query_map([], |r| Ok(PortableBlackboardEntry { id:r.get(0)?,group_id:r.get(1)?,author_agent_id:r.get(2)?,kind:r.get(3)?,title:r.get(4)?,body:r.get(5)?,tags:r.get(6)?,status:r.get(7)?,created_at_ms:r.get(8)?,updated_at_ms:r.get(9)? }))?.collect::<Result<Vec<_>,_>>()?;
    let task_groups = connection.prepare("SELECT id,lead_agent_id,parent_group_id,title,goal,state,priority,budget_tokens,spent_tokens,deadline_ms,repurposed_from_group_id,created_at_ms,updated_at_ms FROM task_groups ORDER BY created_at_ms,id")?
        .query_map([], |r| Ok(PortableTaskGroup { id:r.get(0)?,lead_agent_id:r.get(1)?,parent_group_id:r.get(2)?,title:r.get(3)?,goal:r.get(4)?,state:r.get(5)?,priority:r.get(6)?,budget_tokens:r.get(7)?,spent_tokens:r.get(8)?,deadline_ms:r.get(9)?,repurposed_from_group_id:r.get(10)?,created_at_ms:r.get(11)?,updated_at_ms:r.get(12)? }))?.collect::<Result<Vec<_>,_>>()?;
    let task_items = connection.prepare("SELECT id,group_id,parent_item_id,title,goal,acceptance,state,assignee_agent_id,budget_tokens,spent_tokens,deadline_ms,result_json,verification,verified_by_agent_id,blocked_reason,attempts,created_at_ms,updated_at_ms,verified_at_ms,waived_by_owner FROM task_items ORDER BY created_at_ms,id")?
        .query_map([], |r| Ok(PortableTaskItem { id:r.get(0)?,group_id:r.get(1)?,parent_item_id:r.get(2)?,title:r.get(3)?,goal:r.get(4)?,acceptance:r.get(5)?,state:r.get(6)?,assignee_agent_id:r.get(7)?,budget_tokens:r.get(8)?,spent_tokens:r.get(9)?,deadline_ms:r.get(10)?,result_json:r.get(11)?,verification:r.get(12)?,verified_by_agent_id:r.get(13)?,blocked_reason:r.get(14)?,attempts:r.get(15)?,created_at_ms:r.get(16)?,updated_at_ms:r.get(17)?,verified_at_ms:r.get(18)?,waived_by_owner:r.get::<_,i64>(19)? != 0 }))?.collect::<Result<Vec<_>,_>>()?;
    let task_events = connection.prepare("SELECT id,group_id,item_id,agent_id,kind,body,run_id,created_at_ms FROM task_events ORDER BY created_at_ms,id")?
        .query_map([], |r| Ok(PortableTaskEvent { id:r.get(0)?,group_id:r.get(1)?,item_id:r.get(2)?,agent_id:r.get(3)?,kind:r.get(4)?,body:r.get(5)?,run_id:r.get(6)?,created_at_ms:r.get(7)? }))?.collect::<Result<Vec<_>,_>>()?;
    let episodes = connection.prepare("SELECT id,agent_id,scope,folder_id,conversation_id,group_id,title,summary,source,started_at_ms,ended_at_ms,through_message_id,created_at_ms,retention_class,cold_at_ms FROM memory_episodes ORDER BY created_at_ms,id")?
        .query_map([], |r| Ok(PortableMemoryEpisode { id:r.get(0)?,agent_id:r.get(1)?,scope:r.get(2)?,folder_id:r.get(3)?,conversation_id:r.get(4)?,group_id:r.get(5)?,title:r.get(6)?,summary:r.get(7)?,source:r.get(8)?,started_at_ms:r.get(9)?,ended_at_ms:r.get(10)?,through_message_id:r.get(11)?,created_at_ms:r.get(12)?,retention_class:r.get(13)?,cold_at_ms:r.get(14)? }))?.collect::<Result<Vec<_>,_>>()?;
    let summary_nodes = connection.prepare("SELECT id,agent_id,scope,folder_id,parent_id,level,title,summary,through_message_id,version,updated_at_ms,retention_class,cold_at_ms FROM memory_summary_nodes ORDER BY level,id")?
        .query_map([], |r| Ok(PortableMemorySummaryNode { id:r.get(0)?,agent_id:r.get(1)?,scope:r.get(2)?,folder_id:r.get(3)?,parent_id:r.get(4)?,level:r.get(5)?,title:r.get(6)?,summary:r.get(7)?,through_message_id:r.get(8)?,version:r.get(9)?,updated_at_ms:r.get(10)?,retention_class:r.get(11)?,cold_at_ms:r.get(12)? }))?.collect::<Result<Vec<_>,_>>()?;
    let conversation_summaries = connection.prepare("SELECT conversation_id,branch_id,through_message_id,summary,version,updated_at_ms,previous_summary,previous_updated_at_ms,rejected_updates FROM conversation_summaries ORDER BY conversation_id,branch_id")?
        .query_map([], |r| Ok(PortableConversationSummary { conversation_id:r.get(0)?,branch_id:r.get(1)?,through_message_id:r.get(2)?,summary:r.get(3)?,version:r.get(4)?,updated_at_ms:r.get(5)?,previous_summary:r.get(6)?,previous_updated_at_ms:r.get(7)?,rejected_updates:r.get(8)? }))?.collect::<Result<Vec<_>,_>>()?;
    let archived_messages = connection
        .prepare(
            "SELECT id,archived_at_ms FROM messages WHERE archived_at_ms IS NOT NULL ORDER BY id",
        )?
        .query_map([], |r| {
            Ok(PortableArchivedMessage {
                message_id: r.get(0)?,
                archived_at_ms: r.get(1)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let pages = connection.prepare("SELECT id,parent_id,title,body_md,revision,created_at_ms,updated_at_ms,archived_at_ms,source_conversation_id,source_message_id,source_run_id FROM pages ORDER BY id")?
        .query_map([], |r| Ok(PortablePage { id:r.get(0)?,parent_id:r.get(1)?,title:r.get(2)?,body_md:r.get(3)?,revision:r.get(4)?,created_at_ms:r.get(5)?,updated_at_ms:r.get(6)?,archived_at_ms:r.get(7)?,source_conversation_id:r.get(8)?,source_message_id:r.get(9)?,source_run_id:r.get(10)? }))?.collect::<Result<Vec<_>,_>>()?;
    let page_revisions = connection.prepare("SELECT page_id,revision,title,body_md,author_kind,author_id,note,created_at_ms,source_run_id FROM page_revisions ORDER BY page_id,revision")?
        .query_map([], |r| Ok(PageRevision { page_id:r.get(0)?,revision:r.get(1)?,title:r.get(2)?,body_md:r.get(3)?,author_kind:r.get(4)?,author_id:r.get(5)?,note:r.get(6)?,created_at_ms:r.get(7)?,source_run_id:r.get(8)? }))?.collect::<Result<Vec<_>,_>>()?;
    let page_assets = connection.prepare("SELECT page_id,attachment_id,position,caption,created_at_ms FROM page_assets ORDER BY page_id,position,attachment_id")?
        .query_map([], |r| Ok(PageAsset { page_id:r.get(0)?,attachment_id:r.get(1)?,position:r.get(2)?,caption:r.get(3)?,created_at_ms:r.get(4)? }))?.collect::<Result<Vec<_>,_>>()?;
    Ok(PortableSections {
        bots,
        agents,
        agent_messages,
        agent_notes,
        blackboard_entries,
        task_groups,
        task_items,
        task_events,
        episodes,
        summary_nodes,
        conversation_summaries,
        archived_messages,
        pages,
        page_revisions,
        page_assets,
    })
}

fn validate_page_sections(
    data: &ExportData,
    preview: &mut ImportPreview,
) -> Result<(), StoreError> {
    preview.pages = data.pages.len();
    preview.page_revisions = data.page_revisions.len();
    preview.page_assets = data.page_assets.len();
    if data.pages.len() > 100_000
        || data
            .pages
            .iter()
            .filter(|page| page.archived_at_ms.is_none())
            .count()
            > 1_000
        || data.page_revisions.len() > data.pages.len().saturating_mul(51)
        || data.page_assets.len() > 1_000_000
    {
        return Err(StoreError(
            "Export exceeds the supported page record limits.".into(),
        ));
    }
    let page_by_id: HashMap<&str, &PortablePage> = data
        .pages
        .iter()
        .map(|page| (page.id.as_str(), page))
        .collect();
    let conversation_ids: HashSet<&str> = data
        .conversations
        .iter()
        .map(|portable| portable.conversation.id.as_str())
        .collect();
    let message_ids: HashSet<&str> = data
        .messages
        .iter()
        .map(|message| message.id.as_str())
        .collect();
    let run_ids: HashSet<&str> = data.runs.iter().map(|run| run.id.as_str()).collect();
    if page_by_id.len() != data.pages.len() {
        return Err(StoreError(
            "Export contains duplicate page identifiers.".into(),
        ));
    }
    for page in &data.pages {
        if page.id.is_empty()
            || page.id.len() > 128
            || page.title.trim().is_empty()
            || page.title.chars().count() > 160
            || page.body_md.chars().count() > 131_072
            || page.revision < 1
            || page
                .source_conversation_id
                .as_deref()
                .is_some_and(|id| !conversation_ids.contains(id))
            || page
                .source_message_id
                .as_deref()
                .is_some_and(|id| !message_ids.contains(id))
            || page
                .source_run_id
                .as_deref()
                .is_some_and(|id| !run_ids.contains(id))
        {
            return Err(StoreError("Export contains an invalid page record.".into()));
        }
        let mut current = Some(page.id.as_str());
        let mut seen = HashSet::new();
        let mut depth = 0;
        while let Some(id) = current {
            if !seen.insert(id) {
                return Err(StoreError(
                    "Page hierarchy in export contains a cycle.".into(),
                ));
            }
            depth += 1;
            if depth > 5 {
                return Err(StoreError(
                    "Page hierarchy in export exceeds depth five.".into(),
                ));
            }
            let node = page_by_id
                .get(id)
                .ok_or_else(|| StoreError("Page hierarchy in export is incomplete.".into()))?;
            current = node.parent_id.as_deref();
        }
    }
    let mut revision_keys = HashSet::new();
    for revision in &data.page_revisions {
        let page = page_by_id
            .get(revision.page_id.as_str())
            .ok_or_else(|| StoreError("Export contains a revision for an unknown page.".into()))?;
        if revision.revision < 1
            || revision.revision > page.revision
            || revision.title.trim().is_empty()
            || revision.title.chars().count() > 160
            || revision.body_md.chars().count() > 131_072
            || !matches!(
                revision.author_kind.as_str(),
                "owner" | "agent" | "bot" | "import"
            )
            || revision
                .note
                .as_deref()
                .is_some_and(|note| note.chars().count() > 500)
            || !revision_keys.insert((revision.page_id.as_str(), revision.revision))
        {
            return Err(StoreError(
                "Export contains an invalid page revision.".into(),
            ));
        }
    }
    for page in &data.pages {
        if !revision_keys.contains(&(page.id.as_str(), 1))
            || !revision_keys.contains(&(page.id.as_str(), page.revision))
        {
            return Err(StoreError(
                "Export is missing a page's initial or head revision.".into(),
            ));
        }
        let head = data
            .page_revisions
            .iter()
            .find(|revision| revision.page_id == page.id && revision.revision == page.revision)
            .expect("head revision key was validated");
        if head.title != page.title || head.body_md != page.body_md {
            return Err(StoreError(
                "Export page head does not match its revision.".into(),
            ));
        }
    }
    let mut asset_keys = HashSet::new();
    for asset in &data.page_assets {
        if !page_by_id.contains_key(asset.page_id.as_str())
            || asset.attachment_id.is_empty()
            || asset.attachment_id.len() > 128
            || asset
                .caption
                .as_deref()
                .is_some_and(|caption| caption.chars().count() > 200)
            || !asset_keys.insert((asset.page_id.as_str(), asset.attachment_id.as_str()))
        {
            return Err(StoreError(
                "Export contains an invalid page asset reference.".into(),
            ));
        }
    }
    Ok(())
}

pub(super) fn validate_sections(
    bundle: &ExportBundle,
    preview: &mut ImportPreview,
) -> Result<(), StoreError> {
    let d = &bundle.data;
    if bundle.format_version < 11
        && (!d.conversation_summaries.is_empty() || !d.archived_messages.is_empty())
    {
        return Err(StoreError(
            "Export format does not support conversation summaries or archived messages.".into(),
        ));
    }
    if bundle.format_version < 12
        && (!d.pages.is_empty() || !d.page_revisions.is_empty() || !d.page_assets.is_empty())
    {
        return Err(StoreError(
            "Export format does not support page records.".into(),
        ));
    }
    if bundle.format_version < 13
        && (d
            .conversations
            .iter()
            .any(|conversation| conversation.page_id.is_some())
            || d.page_revisions
                .iter()
                .any(|revision| revision.source_run_id.is_some()))
    {
        return Err(StoreError(
            "Export format does not support page-chat or revision run links.".into(),
        ));
    }
    let page_ids: HashSet<&str> = d.pages.iter().map(|page| page.id.as_str()).collect();
    preview.page_chats_without_page = d
        .conversations
        .iter()
        .filter(|conversation| {
            conversation
                .page_id
                .as_deref()
                .is_some_and(|page_id| !page_ids.contains(page_id))
        })
        .count();
    if preview.page_chats_without_page > 0 {
        preview.warnings.push(format!(
            "Kept {} page chat(s) as ordinary conversations because the referenced page was absent from the bundle.",
            preview.page_chats_without_page
        ));
    }
    validate_page_sections(d, preview)?;
    preview.bots = d.bots.len();
    preview.agents = d.agents.len();
    preview.leads = d.agents.iter().filter(|a| a.kind == "lead").count();
    preview.subagents = d.agents.iter().filter(|a| a.kind == "subagent").count();
    preview.agent_messages = d.agent_messages.len();
    preview.agent_notes = d.agent_notes.len();
    preview.blackboard_entries = d.blackboard_entries.len();
    preview.task_groups = d.task_groups.len();
    preview.task_items = d.task_items.len();
    preview.archived_ephemeral = d
        .agents
        .iter()
        .filter(|a| a.lifetime == "ephemeral")
        .count();

    let has_agents = !d.bots.is_empty()
        || !d.agents.is_empty()
        || !d.agent_messages.is_empty()
        || !d.agent_notes.is_empty()
        || !d.blackboard_entries.is_empty()
        || !d.task_groups.is_empty()
        || !d.task_items.is_empty()
        || !d.task_events.is_empty();
    if (bundle.format_version < 8 && has_agents)
        || (bundle.format_version < 9 && (!d.episodes.is_empty() || !d.summary_nodes.is_empty()))
    {
        return Err(StoreError(
            "Export format does not support the included agent or memory hierarchy records.".into(),
        ));
    }
    if d.bots.len() > 10
        || d.agents.len() > 500
        || d.task_groups.len() > 10_000
        || d.task_items.len() > 100_000
        || d.agent_messages.len() > 1_000_000
        || d.agent_notes.len() > 200_000
        || d.blackboard_entries.len() > 200_000
        || d.task_events.len() > 1_000_000
        || d.episodes.len() > 1_000_000
        || d.summary_nodes.len() > 200_000
    {
        return Err(StoreError(
            "Export exceeds the supported agent record limits.".into(),
        ));
    }
    let unique =
        |ids: Vec<&str>| -> bool { ids.iter().copied().collect::<HashSet<_>>().len() == ids.len() };
    if !unique(d.bots.iter().map(|r| r.id.as_str()).collect())
        || !unique(d.agents.iter().map(|r| r.id.as_str()).collect())
        || !unique(d.agent_messages.iter().map(|r| r.id.as_str()).collect())
        || !unique(d.agent_notes.iter().map(|r| r.id.as_str()).collect())
        || !unique(d.blackboard_entries.iter().map(|r| r.id.as_str()).collect())
        || !unique(d.task_groups.iter().map(|r| r.id.as_str()).collect())
        || !unique(d.task_items.iter().map(|r| r.id.as_str()).collect())
        || !unique(d.task_events.iter().map(|r| r.id.as_str()).collect())
        || !unique(d.episodes.iter().map(|r| r.id.as_str()).collect())
        || !unique(d.summary_nodes.iter().map(|r| r.id.as_str()).collect())
    {
        return Err(StoreError(
            "Export contains duplicate agent record identifiers.".into(),
        ));
    }

    let bots: HashSet<&str> = d.bots.iter().map(|r| r.id.as_str()).collect();
    let agents: HashMap<&str, &PortableAgent> =
        d.agents.iter().map(|r| (r.id.as_str(), r)).collect();
    let groups: HashSet<&str> = d.task_groups.iter().map(|r| r.id.as_str()).collect();
    let items: HashSet<&str> = d.task_items.iter().map(|r| r.id.as_str()).collect();
    let summary_nodes: HashSet<&str> = d.summary_nodes.iter().map(|r| r.id.as_str()).collect();
    let conversations: HashSet<&str> = d
        .conversations
        .iter()
        .map(|r| r.conversation.id.as_str())
        .collect();
    let folders: HashSet<&str> = d.folders.iter().map(|r| r.id.as_str()).collect();
    let mut root_bots = HashSet::new();
    let mut bot_conversations = HashSet::new();
    for bot in &d.bots {
        if bot.id.is_empty()
            || bot.name.trim().is_empty()
            || bot.name.chars().count() > 60
            || !conversations.contains(bot.conversation_id.as_str())
            || !bot_conversations.insert(bot.conversation_id.as_str())
            || bot
                .folder_id
                .as_ref()
                .is_some_and(|id| !folders.contains(id.as_str()))
            || !matches!(bot.onboarding.as_str(), "pending" | "complete")
            || bot.daily_token_budget < 0
            || bot.continuity.as_ref().is_some_and(|s| s.len() > 8192)
        {
            return Err(StoreError(
                "Export contains an invalid root bot record.".into(),
            ));
        }
    }
    for a in &d.agents {
        if a.id.is_empty()
            || a.name.trim().is_empty()
            || a.name.chars().count() > 60
            || a.conversation_id
                .as_ref()
                .is_some_and(|id| !conversations.contains(id.as_str()))
            || a.folder_id
                .as_ref()
                .is_some_and(|id| !folders.contains(id.as_str()))
            || a.continuity.as_ref().is_some_and(|s| s.len() > 8192)
            || !matches!(a.kind.as_str(), "main" | "lead" | "subagent")
            || !matches!(a.lifetime.as_str(), "ephemeral" | "persistent")
            || !matches!(
                a.state.as_str(),
                "provisioning"
                    | "active"
                    | "paused"
                    | "blocked"
                    | "retired"
                    | "archived"
                    | "deleted"
            )
            || a.slot_budget < 0
            || a.daily_token_budget < 0
            || a.budget_percent
                .is_some_and(|percent| !(1..=100).contains(&percent))
            || !matches!(a.tools_mode.as_str(), "inherit" | "restricted")
            || a.instructions.as_ref().is_some_and(|s| s.len() > 8000)
        {
            return Err(StoreError(
                "Export contains an invalid agent record.".into(),
            ));
        }
        match a.kind.as_str() {
            "main" if a.parent_agent_id.is_none() && a.lifetime == "persistent" => {
                let Some(bot_id) = a.bot_id.as_deref() else {
                    return Err(StoreError("Root agent has no bot identity.".into()));
                };
                if !bots.contains(bot_id) || !root_bots.insert(bot_id) {
                    return Err(StoreError(
                        "Root agent bot identity is missing or duplicated.".into(),
                    ));
                }
            }
            "lead" if a.parent_agent_id.is_some() && a.lifetime == "persistent" => {}
            "subagent" if a.parent_agent_id.is_some() => {}
            _ => {
                return Err(StoreError(
                    "Agent kind, parent, and lifetime do not form a valid tree.".into(),
                ));
            }
        }
        if a.kind != "main" && a.bot_id.is_some() {
            return Err(StoreError(
                "Only root agents may carry a bot identity.".into(),
            ));
        }
        if a.kind != "main" && a.lifetime == "persistent" && a.folder_id.is_none() {
            return Err(StoreError(
                "Persistent agents require a portable memory folder.".into(),
            ));
        }
        if a.lifetime == "ephemeral" && a.folder_id.is_some() {
            return Err(StoreError(
                "Ephemeral agents cannot carry a memory folder.".into(),
            ));
        }
    }
    if root_bots.len() != bots.len() {
        return Err(StoreError(
            "Every portable bot must have exactly one root agent.".into(),
        ));
    }
    for portable in &d.conversations {
        if portable
            .agent_id
            .as_ref()
            .is_some_and(|id| !agents.contains_key(id.as_str()))
            || portable
                .group_id
                .as_ref()
                .is_some_and(|id| !groups.contains(id.as_str()))
        {
            return Err(StoreError(
                "Conversation has an invalid agent or group link.".into(),
            ));
        }
    }
    for folder in &d.folders {
        if folder
            .bot_id
            .as_ref()
            .is_some_and(|id| !bots.contains(id.as_str()))
            || folder
                .agent_id
                .as_ref()
                .is_some_and(|id| !agents.contains_key(id.as_str()))
            || folder
                .group_id
                .as_ref()
                .is_some_and(|id| !groups.contains(id.as_str()))
        {
            return Err(StoreError(
                "Folder has an invalid bot, agent, or group link.".into(),
            ));
        }
    }
    for a in &d.agents {
        if let Some(parent) = a.parent_agent_id.as_deref() {
            let Some(parent_record) = agents.get(parent) else {
                preview.unowned_agents += 1;
                return Err(StoreError(
                    "Agent parent is missing; refusing to flatten an unowned subtree.".into(),
                ));
            };
            if parent == a.id
                || parent_record.kind == "subagent"
                    && parent_record.lifetime == "ephemeral"
                    && a.lifetime == "persistent"
            {
                return Err(StoreError("Agent parent relationship is invalid.".into()));
            }
        }
    }
    for start in agents.keys() {
        let mut seen = HashSet::new();
        let mut current = Some(*start);
        while let Some(id) = current {
            if !seen.insert(id) {
                return Err(StoreError("Agent hierarchy contains a cycle.".into()));
            }
            current = agents.get(id).and_then(|a| a.parent_agent_id.as_deref());
        }
    }
    for group in &d.task_groups {
        if agents
            .get(group.lead_agent_id.as_str())
            .is_none_or(|agent| agent.kind != "lead")
            || !matches!(
                group.state.as_str(),
                "proposed"
                    | "active"
                    | "paused"
                    | "blocked"
                    | "review"
                    | "done"
                    | "archived"
                    | "cancelled"
                    | "failed"
            )
            || group.title.trim().is_empty()
            || group.title.chars().count() > 120
            || group.goal.trim().is_empty()
            || group.goal.len() > 8000
            || !(1..=5).contains(&group.priority)
            || group.budget_tokens < 0
            || group.spent_tokens < 0
            || group
                .parent_group_id
                .as_ref()
                .is_some_and(|id| !groups.contains(id.as_str()))
            || group
                .repurposed_from_group_id
                .as_ref()
                .is_some_and(|id| !groups.contains(id.as_str()))
        {
            return Err(StoreError(
                "Task group has an invalid lead, parent, or state.".into(),
            ));
        }
    }
    for item in &d.task_items {
        if !groups.contains(item.group_id.as_str())
            || item
                .parent_item_id
                .as_ref()
                .is_some_and(|id| !items.contains(id.as_str()))
            || item.title.trim().is_empty()
            || item.title.chars().count() > 160
            || item.goal.trim().is_empty()
            || item.goal.len() > 8000
            || item.acceptance.trim().is_empty()
            || item.acceptance.len() > 4000
            || !matches!(
                item.state.as_str(),
                "proposed"
                    | "queued"
                    | "running"
                    | "blocked"
                    | "review"
                    | "done"
                    | "cancelled"
                    | "failed"
            )
            || item.budget_tokens < 0
            || item.spent_tokens < 0
            || item.result_json.as_ref().is_some_and(|v| v.len() > 32768)
            || item
                .assignee_agent_id
                .as_ref()
                .is_some_and(|id| !agents.contains_key(id.as_str()))
            || item
                .verified_by_agent_id
                .as_ref()
                .is_some_and(|id| !agents.contains_key(id.as_str()))
            || !matches!(
                item.verification.as_str(),
                "unverified" | "verified" | "rejected"
            )
        {
            return Err(StoreError(
                "Task item has an invalid group, parent, agent, or verification.".into(),
            ));
        }
    }
    for e in &d.task_events {
        if !groups.contains(e.group_id.as_str())
            || e.item_id
                .as_ref()
                .is_some_and(|id| !items.contains(id.as_str()))
            || e.agent_id
                .as_ref()
                .is_some_and(|id| !agents.contains_key(id.as_str()))
            || !matches!(
                e.kind.as_str(),
                "created"
                    | "state"
                    | "delegated"
                    | "started"
                    | "completed"
                    | "failed"
                    | "verified"
                    | "rejected"
                    | "blocked"
                    | "note"
                    | "lifecycle"
                    | "moved"
            )
            || e.body.is_empty()
            || e.body.len() > 4000
        {
            return Err(StoreError(
                "Task event has an invalid group, item, or agent.".into(),
            ));
        }
    }
    for m in &d.agent_messages {
        if !agents.contains_key(m.from_agent_id.as_str())
            || !agents.contains_key(m.to_agent_id.as_str())
            || m.group_id
                .as_ref()
                .is_some_and(|id| !groups.contains(id.as_str()))
            || m.item_id
                .as_ref()
                .is_some_and(|id| !items.contains(id.as_str()))
            || !matches!(
                m.kind.as_str(),
                "question" | "answer" | "report" | "request" | "decision" | "note"
            )
            || !matches!(m.status.as_str(), "open" | "answered" | "closed")
            || m.body.is_empty()
            || m.body.len() > 16000
        {
            return Err(StoreError(
                "Agent message has an invalid reference or state.".into(),
            ));
        }
    }
    for n in &d.agent_notes {
        if !agents.contains_key(n.author_agent_id.as_str())
            || !agents.contains_key(n.subject_agent_id.as_str())
            || n.body.is_empty()
            || n.body.len() > 4000
            || n.tags.len() > 400
        {
            return Err(StoreError(
                "Agent note has an invalid author or subject.".into(),
            ));
        }
    }
    for b in &d.blackboard_entries {
        if !groups.contains(b.group_id.as_str())
            || !agents.contains_key(b.author_agent_id.as_str())
            || !matches!(
                b.kind.as_str(),
                "finding" | "claim" | "decision" | "question" | "artifact" | "status"
            )
            || b.title.is_empty()
            || b.title.len() > 160
            || b.body.is_empty()
            || b.body.len() > 8000
            || b.tags.len() > 400
            || !matches!(b.status.as_str(), "open" | "resolved" | "superseded")
        {
            return Err(StoreError(
                "Blackboard entry has an invalid group, author, or state.".into(),
            ));
        }
    }
    for e in &d.episodes {
        if !agents.contains_key(e.agent_id.as_str())
            || !matches!(e.scope.as_str(), "global" | "project")
            || e.folder_id
                .as_ref()
                .is_some_and(|id| !folders.contains(id.as_str()))
            || (e.scope == "global" && e.folder_id.is_some())
            || (e.scope == "project" && e.folder_id.is_none())
            || e.conversation_id
                .as_ref()
                .is_some_and(|id| !conversations.contains(id.as_str()))
            || e.group_id
                .as_ref()
                .is_some_and(|id| !groups.contains(id.as_str()))
            || e.title.is_empty()
            || e.title.len() > 200
            || e.summary.is_empty()
            || e.summary.len() > 4096
            || e.retention_class
                .as_deref()
                .is_some_and(|class| !matches!(class, "hot" | "warm" | "cold" | "archive"))
        {
            return Err(StoreError(
                "Memory episode has an invalid agent, group, or scope.".into(),
            ));
        }
    }
    for n in &d.summary_nodes {
        if !agents.contains_key(n.agent_id.as_str())
            || !matches!(n.scope.as_str(), "global" | "project")
            || n.folder_id
                .as_ref()
                .is_some_and(|id| !folders.contains(id.as_str()))
            || (n.scope == "global" && n.folder_id.is_some())
            || (n.scope == "project" && n.folder_id.is_none())
            || n.parent_id
                .as_ref()
                .is_some_and(|id| !summary_nodes.contains(id.as_str()))
            || n.title.is_empty()
            || n.title.len() > 200
            || n.summary.is_empty()
            || n.summary.len() > 4096
            || !(0..=3).contains(&n.level)
            || n.version < 1
            || n.retention_class
                .as_deref()
                .is_some_and(|class| !matches!(class, "hot" | "warm" | "cold" | "archive"))
        {
            return Err(StoreError(
                "Memory summary node has an invalid agent, parent, or scope.".into(),
            ));
        }
    }
    Ok(())
}

fn table_ids(tx: &Transaction<'_>, table: &str) -> Result<HashSet<String>, StoreError> {
    let mut stmt = tx.prepare(&format!("SELECT id FROM {table}"))?;
    Ok(stmt
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<Result<HashSet<_>, _>>()?)
}

fn allocate_id(source: &str, used: &mut HashSet<String>) -> String {
    if used.insert(source.to_owned()) {
        return source.to_owned();
    }
    loop {
        let id = Uuid::new_v4().to_string();
        if used.insert(id.clone()) {
            return id;
        }
    }
}

fn mapped(map: &HashMap<String, String>, id: Option<&String>) -> Option<String> {
    id.and_then(|value| map.get(value)).cloned()
}

pub(super) struct SummaryArchiveValidation {
    pub(super) summaries: Vec<PortableConversationSummary>,
    pub(super) archived_messages: Vec<PortableArchivedMessage>,
    pub(super) dropped_summaries: usize,
    pub(super) ignored_archived_messages: usize,
}

pub(super) fn validate_summary_archive(data: &ExportData) -> SummaryArchiveValidation {
    let conversations: HashSet<&str> = data
        .conversations
        .iter()
        .map(|portable| portable.conversation.id.as_str())
        .collect();
    let branches: HashMap<&str, &BranchRecord> = data
        .branches
        .iter()
        .map(|branch| (branch.id.as_str(), branch))
        .collect();
    let messages: HashMap<&str, &MessageRecord> = data
        .messages
        .iter()
        .map(|message| (message.id.as_str(), message))
        .collect();
    let mut summaries = Vec::new();
    let mut summary_pairs = HashSet::<(String, String)>::new();
    let mut dropped_summaries = 0;

    for summary in &data.conversation_summaries {
        let valid_ids = !summary.conversation_id.is_empty()
            && !summary.branch_id.is_empty()
            && conversations.contains(summary.conversation_id.as_str())
            && branches
                .get(summary.branch_id.as_str())
                .is_some_and(|branch| branch.conversation_id == summary.conversation_id);
        let valid_watermark = summary.through_message_id.as_deref().is_some_and(|id| {
            !id.is_empty()
                && messages.get(id).is_some_and(|message| {
                    message.conversation_id == summary.conversation_id
                        && message.branch_id == summary.branch_id
                })
        });
        let key = (summary.conversation_id.clone(), summary.branch_id.clone());
        if !valid_ids
            || !valid_watermark
            || summary.summary.len() > 4096
            || summary.version <= 0
            || summary.rejected_updates < 0
            || !summary_pairs.insert(key)
        {
            dropped_summaries += 1;
            continue;
        }
        summaries.push(summary.clone());
    }

    let mut archived_messages = Vec::new();
    let mut seen_markers = HashSet::new();
    let mut ignored_archived_messages = 0;
    for marker in &data.archived_messages {
        let Some(message) = messages.get(marker.message_id.as_str()) else {
            ignored_archived_messages += 1;
            continue;
        };
        let branch_is_valid = branches
            .get(message.branch_id.as_str())
            .is_some_and(|branch| branch.conversation_id == message.conversation_id);
        let summary_pair = (message.conversation_id.clone(), message.branch_id.clone());
        if !branch_is_valid
            || !summary_pairs.contains(&summary_pair)
            || !seen_markers.insert(marker.message_id.as_str())
        {
            ignored_archived_messages += 1;
            continue;
        }
        archived_messages.push(marker.clone());
    }

    SummaryArchiveValidation {
        summaries,
        archived_messages,
        dropped_summaries,
        ignored_archived_messages,
    }
}

pub(super) struct ImportIdMaps<'a> {
    pub(super) folder_map: &'a HashMap<String, String>,
    pub(super) conversation_map: &'a HashMap<String, String>,
    pub(super) branch_map: &'a HashMap<String, String>,
    pub(super) message_map: &'a HashMap<String, String>,
    pub(super) run_map: &'a HashMap<String, String>,
}

pub(super) fn import_sections(
    tx: &Transaction<'_>,
    data: &ExportData,
    format_version: u32,
    maps: ImportIdMaps<'_>,
    preview: &mut ImportPreview,
) -> Result<(), StoreError> {
    let ImportIdMaps {
        folder_map,
        conversation_map,
        branch_map,
        message_map,
        run_map,
    } = maps;
    if format_version < 8 {
        return Ok(());
    }
    if format_version >= 11 {
        let validation = validate_summary_archive(data);
        let mut imported_summary_pairs = HashSet::new();
        for summary in &validation.summaries {
            let conversation_id =
                conversation_map
                    .get(&summary.conversation_id)
                    .ok_or_else(|| {
                        StoreError("Summary conversation is missing from the import map.".into())
                    })?;
            let branch_id = branch_map.get(&summary.branch_id).ok_or_else(|| {
                StoreError("Summary branch is missing from the import map.".into())
            })?;
            let through_message_id = summary
                .through_message_id
                .as_ref()
                .and_then(|id| message_map.get(id))
                .ok_or_else(|| {
                    StoreError("Summary watermark is missing from the import map.".into())
                })?;
            tx.execute(
                "INSERT INTO conversation_summaries(conversation_id,branch_id,through_message_id,summary,version,updated_at_ms,previous_summary,previous_updated_at_ms,rejected_updates) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
                params![conversation_id,branch_id,through_message_id,summary.summary,summary.version,summary.updated_at_ms,summary.previous_summary,summary.previous_updated_at_ms,summary.rejected_updates],
            )?;
            imported_summary_pairs.insert((conversation_id.clone(), branch_id.clone()));
        }
        let source_messages: HashMap<&str, &MessageRecord> = data
            .messages
            .iter()
            .map(|message| (message.id.as_str(), message))
            .collect();
        for marker in &validation.archived_messages {
            let source_message =
                source_messages
                    .get(marker.message_id.as_str())
                    .ok_or_else(|| {
                        StoreError("Archived message is missing after validation.".into())
                    })?;
            let conversation_id = conversation_map
                .get(&source_message.conversation_id)
                .ok_or_else(|| {
                    StoreError(
                        "Archived message conversation is missing from the import map.".into(),
                    )
                })?;
            let branch_id = branch_map.get(&source_message.branch_id).ok_or_else(|| {
                StoreError("Archived message branch is missing from the import map.".into())
            })?;
            if !imported_summary_pairs.contains(&(conversation_id.clone(), branch_id.clone())) {
                continue;
            }
            let message_id = message_map.get(&marker.message_id).ok_or_else(|| {
                StoreError("Archived message is missing from the import map.".into())
            })?;
            let updated = tx.execute(
                "UPDATE messages SET archived_at_ms=?2 WHERE id=?1 AND conversation_id=?3 AND branch_id=?4",
                params![message_id,marker.archived_at_ms,conversation_id,branch_id],
            )?;
            if updated != 1 {
                return Err(StoreError(
                    "Archived message does not belong to its mapped branch.".into(),
                ));
            }
        }
    }
    let now = now_ms();
    let mut bot_state = HashMap::<String, String>::new();
    let mut bot_folder_map = HashMap::<String, String>::new();
    let mut live_roots: i64 = tx.query_row(
        "SELECT count(*) FROM bots WHERE state<>'retired'",
        [],
        |r| r.get(0),
    )?;

    for bot in &data.bots {
        let current: Option<String> = tx
            .query_row("SELECT state FROM bots WHERE id=?1", [&bot.id], |r| {
                r.get(0)
            })
            .optional()?;
        let may_run = current.as_deref().is_some_and(|s| s != "retired") || live_roots < 3;
        let state = if may_run { "paused" } else { "retired" };
        if current.as_deref().is_none_or(|state| state == "retired") && may_run {
            live_roots += 1;
        }
        let retired_at = if state == "retired" { Some(now) } else { None };
        let conversation_id = conversation_map.get(&bot.conversation_id).ok_or_else(|| {
            StoreError("Root bot conversation is missing from the import.".into())
        })?;
        let folder_source = bot.folder_id.as_ref().or_else(|| {
            data.folders
                .iter()
                .find(|f| f.bot_id.as_deref() == Some(bot.id.as_str()))
                .map(|f| &f.id)
        });
        let folder_id = mapped(folder_map, folder_source);
        tx.execute("INSERT INTO bots(id,name,icon,color,conversation_id,instructions,onboarding,state,pause_reason,created_at_ms,updated_at_ms,retired_at_ms,daily_token_budget,model_connection_id,model_id,continuity,continuity_version) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,'imported',?9,?10,?11,?12,?13,?14,?15,?16) ON CONFLICT(id) DO UPDATE SET name=excluded.name,icon=excluded.icon,color=excluded.color,conversation_id=excluded.conversation_id,instructions=excluded.instructions,onboarding=excluded.onboarding,state=excluded.state,pause_reason='imported',updated_at_ms=excluded.updated_at_ms,retired_at_ms=excluded.retired_at_ms,daily_token_budget=excluded.daily_token_budget,model_connection_id=excluded.model_connection_id,model_id=excluded.model_id,continuity=excluded.continuity,continuity_version=excluded.continuity_version",
            params![bot.id,bot.name,bot.icon,bot.color,conversation_id,bot.instructions,bot.onboarding,state,bot.created_at_ms,now,retired_at,bot.daily_token_budget,bot.model_connection_id,bot.model_id,bot.continuity,bot.continuity_version])?;
        if let Some(folder_id) = folder_id {
            let changed = tx.execute(
                "UPDATE folders SET bot_id=?2 WHERE id=?1 AND (bot_id IS NULL OR bot_id=?2)",
                params![folder_id, bot.id],
            )?;
            if changed != 1 {
                return Err(StoreError(
                    "Root bot folder conflicts with a local bot folder.".into(),
                ));
            }
            bot_folder_map.insert(bot.id.clone(), folder_id);
        }
        bot_state.insert(bot.id.clone(), state.to_owned());
    }

    let mut agent_ids = table_ids(tx, "agents")?;
    let mut agent_map = HashMap::<String, String>::new();
    let mut agent_depth = HashMap::<String, i64>::new();
    let main_by_bot: HashMap<&str, &PortableAgent> = data
        .agents
        .iter()
        .filter(|a| a.kind == "main")
        .filter_map(|a| a.bot_id.as_deref().map(|bot| (bot, a)))
        .collect();
    for bot in &data.bots {
        let root = main_by_bot
            .get(bot.id.as_str())
            .ok_or_else(|| StoreError("Root bot has no root agent record.".into()))?;
        let existing: Option<String> = tx
            .query_row("SELECT id FROM agents WHERE bot_id=?1", [&bot.id], |r| {
                r.get(0)
            })
            .optional()?;
        let id = existing.unwrap_or_else(|| allocate_id(&root.id, &mut agent_ids));
        agent_ids.insert(id.clone());
        agent_map.insert(root.id.clone(), id.clone());
        agent_depth.insert(root.id.clone(), 0);
    }
    for a in data.agents.iter().filter(|a| a.kind != "main") {
        let id = allocate_id(&a.id, &mut agent_ids);
        agent_map.insert(a.id.clone(), id);
    }

    let mut conversation_agent = HashMap::<String, String>::new();
    for c in &data.conversations {
        if let Some(agent_id) = &c.agent_id {
            conversation_agent.insert(agent_id.clone(), c.conversation.id.clone());
        }
    }
    let mut folder_agent = HashMap::<String, String>::new();
    for f in &data.folders {
        if let Some(agent_id) = &f.agent_id {
            folder_agent.insert(agent_id.clone(), f.id.clone());
        }
    }
    let root_agents = data
        .agents
        .iter()
        .filter(|a| a.kind == "main")
        .collect::<Vec<_>>();
    for a in root_agents {
        let bot_id = a
            .bot_id
            .as_ref()
            .ok_or_else(|| StoreError("Root agent has no bot identity.".into()))?;
        let id = &agent_map[&a.id];
        let state = bot_state
            .get(bot_id)
            .map(String::as_str)
            .unwrap_or("paused");
        let source_conversation = a
            .conversation_id
            .as_ref()
            .or_else(|| conversation_agent.get(&a.id));
        let conversation = source_conversation
            .and_then(|value| conversation_map.get(value))
            .cloned()
            .or_else(|| {
                data.bots
                    .iter()
                    .find(|b| b.id == *bot_id)
                    .and_then(|b| conversation_map.get(&b.conversation_id))
                    .cloned()
            });
        let folder_source = a.folder_id.as_ref().or_else(|| folder_agent.get(&a.id));
        let folder = folder_source
            .and_then(|value| folder_map.get(value))
            .cloned()
            .or_else(|| bot_folder_map.get(bot_id).cloned());
        tx.execute("INSERT INTO agents(id,bot_id,kind,parent_agent_id,depth,lifetime,state,name,instructions,conversation_id,folder_id,workspace_id,model_connection_id,model_id,slot_budget,daily_token_budget,budget_percent,created_at_ms,updated_at_ms,retired_at_ms,archived_at_ms,superseded_by,tools_json,tools_mode,workspace_mode) VALUES(?1,?2,'main',NULL,0,'persistent',?3,?4,?5,?6,?7,NULL,?8,?9,?10,?11,?12,?13,?14,?15,NULL,NULL,'[]',?16,?17) ON CONFLICT(id) DO UPDATE SET bot_id=excluded.bot_id,parent_agent_id=NULL,depth=0,lifetime='persistent',state=excluded.state,name=excluded.name,instructions=excluded.instructions,conversation_id=excluded.conversation_id,folder_id=excluded.folder_id,model_connection_id=excluded.model_connection_id,model_id=excluded.model_id,slot_budget=excluded.slot_budget,daily_token_budget=excluded.daily_token_budget,budget_percent=excluded.budget_percent,tools_mode=excluded.tools_mode,workspace_mode=excluded.workspace_mode,tools_json='[]',updated_at_ms=excluded.updated_at_ms,retired_at_ms=excluded.retired_at_ms,archived_at_ms=NULL,superseded_by=NULL",
            params![id,bot_id,state,a.name,a.instructions,conversation,a.folder_id.as_ref().and_then(|v|folder_map.get(v)).cloned().or(folder),a.model_connection_id,a.model_id,a.slot_budget,a.daily_token_budget,a.budget_percent,a.created_at_ms,now,(state=="retired").then_some(now),a.tools_mode,a.workspace_mode])?;
    }

    let mut pending = data
        .agents
        .iter()
        .filter(|a| a.kind != "main")
        .collect::<Vec<_>>();
    pending.sort_by(|a, b| {
        a.created_at_ms
            .cmp(&b.created_at_ms)
            .then_with(|| a.id.cmp(&b.id))
    });
    let mut inserted = HashSet::<String>::new();
    inserted.extend(
        data.agents
            .iter()
            .filter(|a| a.kind == "main")
            .map(|a| a.id.clone()),
    );
    let mut slot_used = HashMap::<String, i64>::new();
    while !pending.is_empty() {
        let before = pending.len();
        let mut remain = Vec::new();
        for a in pending {
            let Some(parent_source) = a.parent_agent_id.as_ref() else {
                return Err(StoreError(
                    "Agent parent is missing; refusing to flatten the tree.".into(),
                ));
            };
            if !inserted.contains(parent_source) {
                remain.push(a);
                continue;
            }
            let parent = &agent_map[parent_source];
            let parent_record = data
                .agents
                .iter()
                .find(|p| p.id == *parent_source)
                .ok_or_else(|| StoreError("Agent parent record is missing.".into()))?;
            let depth = agent_depth
                .get(parent_source)
                .copied()
                .unwrap_or(parent_record.depth)
                + 1;
            let charge = a.slot_budget.saturating_add(1);
            let used = slot_used.entry(parent_source.clone()).or_default();
            let overflow = parent_record.state == "active"
                && a.state == "active"
                && used.saturating_add(charge) > parent_record.slot_budget;
            if parent_record.state == "active" && a.state == "active" && !overflow {
                *used = used.saturating_add(charge);
            }
            if overflow {
                preview.archived_overflow += 1;
            }
            let state = if a.lifetime == "ephemeral" || overflow {
                "archived"
            } else {
                "paused"
            };
            let conversation_source = a
                .conversation_id
                .as_ref()
                .or_else(|| conversation_agent.get(&a.id));
            let conversation = conversation_source
                .and_then(|v| conversation_map.get(v))
                .cloned();
            let folder_source = a.folder_id.as_ref().or_else(|| folder_agent.get(&a.id));
            let folder = if a.lifetime == "ephemeral" {
                None
            } else {
                folder_source.and_then(|v| folder_map.get(v)).cloned()
            };
            tx.execute("INSERT INTO agents(id,bot_id,kind,parent_agent_id,depth,lifetime,state,name,instructions,conversation_id,folder_id,workspace_id,model_connection_id,model_id,slot_budget,daily_token_budget,budget_percent,created_at_ms,updated_at_ms,retired_at_ms,archived_at_ms,superseded_by,tools_json,tools_mode,workspace_mode) VALUES(?1,NULL,?2,?3,?4,?5,?6,?7,?8,?9,?10,NULL,?11,?12,?13,?14,?15,?16,?17,NULL,?18,NULL,'[]',?19,?20)",
                params![agent_map[&a.id],a.kind,parent,depth,a.lifetime,state,a.name,a.instructions,conversation,folder,a.model_connection_id,a.model_id,a.slot_budget,a.daily_token_budget,a.budget_percent,a.created_at_ms,now,(state=="archived").then_some(now),a.tools_mode,a.workspace_mode])?;
            agent_depth.insert(a.id.clone(), depth);
            inserted.insert(a.id.clone());
        }
        if remain.len() == before {
            return Err(StoreError(
                "Agent hierarchy is cyclic or incomplete; refusing import.".into(),
            ));
        }
        pending = remain;
    }

    let mut group_ids = table_ids(tx, "task_groups")?;
    let mut group_map = HashMap::new();
    for g in &data.task_groups {
        group_map.insert(g.id.clone(), allocate_id(&g.id, &mut group_ids));
    }
    let mut pending_groups = data.task_groups.iter().collect::<Vec<_>>();
    let mut inserted_groups = HashSet::new();
    while !pending_groups.is_empty() {
        let before = pending_groups.len();
        let mut remain = Vec::new();
        for g in pending_groups {
            if g.parent_group_id
                .as_ref()
                .is_some_and(|p| !inserted_groups.contains(p))
            {
                remain.push(g);
                continue;
            }
            let lead = agent_map.get(&g.lead_agent_id).ok_or_else(|| {
                StoreError("Task group owner is missing; refusing to flatten the group.".into())
            })?;
            tx.execute("INSERT INTO task_groups(id,lead_agent_id,parent_group_id,title,goal,state,priority,budget_tokens,spent_tokens,deadline_ms,repurposed_from_group_id,created_at_ms,updated_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
                params![group_map[&g.id],lead,g.parent_group_id.as_ref().map(|p|group_map[p].clone()),g.title,g.goal,g.state,g.priority,g.budget_tokens,g.spent_tokens,g.deadline_ms,g.repurposed_from_group_id.as_ref().map(|p|group_map[p].clone()),g.created_at_ms,g.updated_at_ms])?;
            inserted_groups.insert(g.id.clone());
        }
        if remain.len() == before {
            return Err(StoreError(
                "Task group ancestry is cyclic or incomplete.".into(),
            ));
        }
        pending_groups = remain;
    }
    let mut item_ids = table_ids(tx, "task_items")?;
    let mut item_map = HashMap::new();
    for item in &data.task_items {
        item_map.insert(item.id.clone(), allocate_id(&item.id, &mut item_ids));
    }
    let mut pending_items = data.task_items.iter().collect::<Vec<_>>();
    let mut inserted_items = HashSet::new();
    while !pending_items.is_empty() {
        let before = pending_items.len();
        let mut remain = Vec::new();
        for item in pending_items {
            if item
                .parent_item_id
                .as_ref()
                .is_some_and(|p| !inserted_items.contains(p))
            {
                remain.push(item);
                continue;
            }
            tx.execute("INSERT INTO task_items(id,group_id,parent_item_id,title,goal,acceptance,state,assignee_agent_id,budget_tokens,spent_tokens,deadline_ms,result_json,verification,verified_by_agent_id,blocked_reason,attempts,created_at_ms,updated_at_ms,verified_at_ms,waived_by_owner) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20)",
                params![item_map[&item.id],group_map[&item.group_id],item.parent_item_id.as_ref().map(|p|item_map[p].clone()),item.title,item.goal,item.acceptance,item.state,item.assignee_agent_id.as_ref().and_then(|id|agent_map.get(id)).cloned(),item.budget_tokens,item.spent_tokens,item.deadline_ms,item.result_json,item.verification,item.verified_by_agent_id.as_ref().and_then(|id|agent_map.get(id)).cloned(),item.blocked_reason,item.attempts,item.created_at_ms,item.updated_at_ms,item.verified_at_ms,i64::from(item.waived_by_owner)])?;
            inserted_items.insert(item.id.clone());
        }
        if remain.len() == before {
            return Err(StoreError(
                "Task item ancestry is cyclic or incomplete.".into(),
            ));
        }
        pending_items = remain;
    }
    let mut event_ids = table_ids(tx, "task_events")?;
    for e in &data.task_events {
        tx.execute("INSERT INTO task_events(id,group_id,item_id,agent_id,kind,body,run_id,created_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
            params![allocate_id(&e.id,&mut event_ids),group_map[&e.group_id],e.item_id.as_ref().map(|id|item_map[id].clone()),e.agent_id.as_ref().and_then(|id|agent_map.get(id)).cloned(),e.kind,e.body,e.run_id.as_ref().and_then(|id|run_map.get(id)).cloned(),e.created_at_ms])?;
    }
    let mut message_ids = table_ids(tx, "agent_messages")?;
    for m in &data.agent_messages {
        let close_open_question = m.kind == "question" && m.status == "open";
        let mut body = m.body.clone();
        if close_open_question {
            body.push_str("\n[Imported unanswered question closed during restore.]");
        }
        let answered_at = if close_open_question {
            Some(now)
        } else {
            m.answered_at_ms
        };
        tx.execute("INSERT INTO agent_messages(id,from_agent_id,to_agent_id,group_id,item_id,kind,body,status,created_at_ms,read_at_ms,answered_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,NULL,?10)",
            params![allocate_id(&m.id,&mut message_ids),agent_map[&m.from_agent_id],agent_map[&m.to_agent_id],m.group_id.as_ref().and_then(|id|group_map.get(id)).cloned(),m.item_id.as_ref().and_then(|id|item_map.get(id)).cloned(),m.kind,body,if close_open_question {"closed"} else {m.status.as_str()},m.created_at_ms,answered_at])?;
    }
    let mut note_ids = table_ids(tx, "agent_notes")?;
    for n in &data.agent_notes {
        tx.execute("INSERT INTO agent_notes(id,author_agent_id,subject_agent_id,body,tags,created_at_ms,updated_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![allocate_id(&n.id,&mut note_ids),agent_map[&n.author_agent_id],agent_map[&n.subject_agent_id],n.body,n.tags,n.created_at_ms,n.updated_at_ms])?;
    }
    let mut blackboard_ids = table_ids(tx, "blackboard_entries")?;
    for b in &data.blackboard_entries {
        tx.execute("INSERT INTO blackboard_entries(id,group_id,author_agent_id,kind,title,body,tags,status,created_at_ms,updated_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![allocate_id(&b.id,&mut blackboard_ids),group_map[&b.group_id],agent_map[&b.author_agent_id],b.kind,b.title,b.body,b.tags,b.status,b.created_at_ms,b.updated_at_ms])?;
    }

    if format_version >= 9 {
        let mut episode_ids = table_ids(tx, "memory_episodes")?;
        for e in &data.episodes {
            tx.execute("INSERT INTO memory_episodes(id,agent_id,scope,folder_id,conversation_id,group_id,title,summary,source,started_at_ms,ended_at_ms,through_message_id,created_at_ms,retention_class,cold_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)",
                params![allocate_id(&e.id,&mut episode_ids),agent_map[&e.agent_id],e.scope,e.folder_id.as_ref().and_then(|id|folder_map.get(id)).cloned(),e.conversation_id.as_ref().and_then(|id|conversation_map.get(id)).cloned(),e.group_id.as_ref().and_then(|id|group_map.get(id)).cloned(),e.title,e.summary,e.source,e.started_at_ms,e.ended_at_ms,e.through_message_id.as_ref().and_then(|id|message_map.get(id)).cloned(),e.created_at_ms,e.retention_class.as_deref().unwrap_or("archive"),e.cold_at_ms])?;
        }
        let mut node_ids = table_ids(tx, "memory_summary_nodes")?;
        let mut node_map = HashMap::new();
        for n in &data.summary_nodes {
            node_map.insert(n.id.clone(), allocate_id(&n.id, &mut node_ids));
        }
        let mut pending = data.summary_nodes.iter().collect::<Vec<_>>();
        let mut inserted = HashSet::new();
        while !pending.is_empty() {
            let before = pending.len();
            let mut remain = Vec::new();
            for n in pending {
                if n.parent_id
                    .as_ref()
                    .is_some_and(|parent| !inserted.contains(parent))
                {
                    remain.push(n);
                    continue;
                }
                tx.execute("INSERT INTO memory_summary_nodes(id,agent_id,scope,folder_id,parent_id,level,title,summary,through_message_id,version,updated_at_ms,retention_class,cold_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
                    params![node_map[&n.id],agent_map[&n.agent_id],n.scope,n.folder_id.as_ref().and_then(|id|folder_map.get(id)).cloned(),n.parent_id.as_ref().map(|id|node_map[id].clone()),n.level,n.title,n.summary,n.through_message_id.as_ref().and_then(|id|message_map.get(id)).cloned(),n.version,n.updated_at_ms,n.retention_class.as_deref().unwrap_or("archive"),n.cold_at_ms])?;
                inserted.insert(n.id.clone());
            }
            if remain.len() == before {
                return Err(StoreError(
                    "Memory summary ancestry is cyclic or incomplete.".into(),
                ));
            }
            pending = remain;
        }
    }
    Ok(())
}

pub(super) fn count_missing_page_assets(
    connection: &Connection,
    assets: &[PageAsset],
) -> Result<usize, StoreError> {
    if assets.is_empty() {
        return Ok(0);
    }
    let mut statement = connection.prepare("SELECT id FROM attachments")?;
    let available = statement
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<HashSet<_>, _>>()?;
    Ok(assets
        .iter()
        .filter(|asset| !available.contains(&asset.attachment_id))
        .count())
}

pub(super) fn record_missing_page_asset_warning(preview: &mut ImportPreview, missing: usize) {
    preview.dropped_page_assets = missing;
    if missing > 0 {
        preview.warnings.push(format!(
            "Dropped {missing} page asset reference(s) because the attachment is unavailable locally."
        ));
    }
}

pub(super) fn page_id_map(
    tx: &Transaction<'_>,
    pages: &[PortablePage],
) -> Result<HashMap<String, String>, StoreError> {
    let mut page_ids = table_ids(tx, "pages")?;
    let mut page_map = HashMap::with_capacity(pages.len());
    for page in pages {
        page_map.insert(page.id.clone(), allocate_id(&page.id, &mut page_ids));
    }
    Ok(page_map)
}

pub(super) fn import_page_sections(
    tx: &Transaction<'_>,
    data: &ExportData,
    conversation_map: &HashMap<String, String>,
    message_map: &HashMap<String, String>,
    run_map: &HashMap<String, String>,
    page_map: &HashMap<String, String>,
    preview: &mut ImportPreview,
) -> Result<(), StoreError> {
    let mut pending = data.pages.iter().collect::<Vec<_>>();
    let mut inserted = HashSet::new();
    while !pending.is_empty() {
        let before = pending.len();
        let mut remain = Vec::new();
        for page in pending {
            if page
                .parent_id
                .as_ref()
                .is_some_and(|parent| !inserted.contains(parent))
            {
                remain.push(page);
                continue;
            }
            let source_conversation_id = page
                .source_conversation_id
                .as_ref()
                .map(|id| {
                    conversation_map.get(id).cloned().ok_or_else(|| {
                        StoreError(
                            "Page source conversation is missing from the import map.".into(),
                        )
                    })
                })
                .transpose()?;
            let source_message_id = page
                .source_message_id
                .as_ref()
                .map(|id| {
                    message_map.get(id).cloned().ok_or_else(|| {
                        StoreError("Page source message is missing from the import map.".into())
                    })
                })
                .transpose()?;
            let source_run_id = page
                .source_run_id
                .as_ref()
                .map(|id| {
                    run_map.get(id).cloned().ok_or_else(|| {
                        StoreError("Page source run is missing from the import map.".into())
                    })
                })
                .transpose()?;
            tx.execute(
                "INSERT INTO pages(id,parent_id,title,body_md,revision,created_at_ms,updated_at_ms,archived_at_ms,source_conversation_id,source_message_id,source_run_id) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
                params![
                    page_map[&page.id],
                    page.parent_id.as_ref().map(|id| page_map[id].clone()),
                    page.title,
                    page.body_md,
                    page.revision,
                    page.created_at_ms,
                    page.updated_at_ms,
                    page.archived_at_ms,
                    source_conversation_id,
                    source_message_id,
                    source_run_id,
                ],
            )?;
            inserted.insert(page.id.clone());
        }
        if remain.len() == before {
            return Err(StoreError(
                "Page ancestry is cyclic or incomplete during import.".into(),
            ));
        }
        pending = remain;
    }

    for revision in &data.page_revisions {
        let page_id = page_map
            .get(&revision.page_id)
            .ok_or_else(|| StoreError("Page revision is missing its imported page.".into()))?;
        let source_run_id = revision
            .source_run_id
            .as_ref()
            .and_then(|source_run_id| run_map.get(source_run_id));
        tx.execute(
            "INSERT INTO page_revisions(page_id,revision,title,body_md,author_kind,author_id,note,created_at_ms,source_run_id) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![
                page_id,
                revision.revision,
                revision.title,
                revision.body_md,
                revision.author_kind,
                revision.author_id,
                revision.note,
                revision.created_at_ms,
                source_run_id,
            ],
        )?;
    }

    let mut statement = tx.prepare("SELECT id FROM attachments")?;
    let available_attachments = statement
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<HashSet<_>, _>>()?;
    drop(statement);
    let missing = data
        .page_assets
        .iter()
        .filter(|asset| !available_attachments.contains(&asset.attachment_id))
        .count();
    record_missing_page_asset_warning(preview, missing);
    for asset in &data.page_assets {
        if !available_attachments.contains(&asset.attachment_id) {
            continue;
        }
        let page_id = page_map
            .get(&asset.page_id)
            .ok_or_else(|| StoreError("Page asset is missing its imported page.".into()))?;
        tx.execute(
            "INSERT INTO page_assets(page_id,attachment_id,position,caption,created_at_ms) VALUES(?1,?2,?3,?4,?5)",
            params![page_id, asset.attachment_id, asset.position, asset.caption, asset.created_at_ms],
        )?;
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PortableTaskGroupCost {
    pub group_budget_tokens: i64,
    pub group_spent_tokens: i64,
    pub item_budget_tokens: i64,
    pub item_spent_tokens: i64,
}

/// A derived, read-only snapshot. It is deliberately not shaped as ExportData.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TaskGroupArchive {
    pub group: PortableTaskGroup,
    pub items: Vec<PortableTaskItem>,
    pub events: Vec<PortableTaskEvent>,
    pub messages: Vec<PortableAgentMessage>,
    pub notes: Vec<PortableAgentNote>,
    pub blackboard_entries: Vec<PortableBlackboardEntry>,
    pub cost: PortableTaskGroupCost,
}

impl Store {
    pub async fn task_group_archive(
        &self,
        group_id: String,
    ) -> Result<Option<TaskGroupArchive>, StoreError> {
        self.call(move |connection| {
            let group=connection.query_row("SELECT id,lead_agent_id,parent_group_id,title,goal,state,priority,budget_tokens,spent_tokens,deadline_ms,repurposed_from_group_id,created_at_ms,updated_at_ms FROM task_groups WHERE id=?1",[&group_id],|r|Ok(PortableTaskGroup{id:r.get(0)?,lead_agent_id:r.get(1)?,parent_group_id:r.get(2)?,title:r.get(3)?,goal:r.get(4)?,state:r.get(5)?,priority:r.get(6)?,budget_tokens:r.get(7)?,spent_tokens:r.get(8)?,deadline_ms:r.get(9)?,repurposed_from_group_id:r.get(10)?,created_at_ms:r.get(11)?,updated_at_ms:r.get(12)?})).optional()?;
            let Some(group)=group else { return Ok(None); };
            let items={
                let mut s=connection.prepare("SELECT id,group_id,parent_item_id,title,goal,acceptance,state,assignee_agent_id,budget_tokens,spent_tokens,deadline_ms,result_json,verification,verified_by_agent_id,blocked_reason,attempts,created_at_ms,updated_at_ms,verified_at_ms,waived_by_owner FROM task_items WHERE group_id=?1 ORDER BY created_at_ms,id")?;
                s.query_map([&group_id],|r|Ok(PortableTaskItem{id:r.get(0)?,group_id:r.get(1)?,parent_item_id:r.get(2)?,title:r.get(3)?,goal:r.get(4)?,acceptance:r.get(5)?,state:r.get(6)?,assignee_agent_id:r.get(7)?,budget_tokens:r.get(8)?,spent_tokens:r.get(9)?,deadline_ms:r.get(10)?,result_json:r.get(11)?,verification:r.get(12)?,verified_by_agent_id:r.get(13)?,blocked_reason:r.get(14)?,attempts:r.get(15)?,created_at_ms:r.get(16)?,updated_at_ms:r.get(17)?,verified_at_ms:r.get(18)?,waived_by_owner:r.get::<_,i64>(19)?!=0}))?.collect::<Result<Vec<_>,_>>()?
            };
            let events={
                let mut s=connection.prepare("SELECT id,group_id,item_id,agent_id,kind,body,run_id,created_at_ms FROM task_events WHERE group_id=?1 ORDER BY created_at_ms,id")?;
                s.query_map([&group_id],|r|Ok(PortableTaskEvent{id:r.get(0)?,group_id:r.get(1)?,item_id:r.get(2)?,agent_id:r.get(3)?,kind:r.get(4)?,body:r.get(5)?,run_id:r.get(6)?,created_at_ms:r.get(7)?}))?.collect::<Result<Vec<_>,_>>()?
            };
            let messages={
                let mut s=connection.prepare("SELECT id,from_agent_id,to_agent_id,group_id,item_id,kind,body,status,created_at_ms,answered_at_ms FROM agent_messages WHERE group_id=?1 ORDER BY created_at_ms,id")?;
                s.query_map([&group_id],|r|Ok(PortableAgentMessage{id:r.get(0)?,from_agent_id:r.get(1)?,to_agent_id:r.get(2)?,group_id:r.get(3)?,item_id:r.get(4)?,kind:r.get(5)?,body:r.get(6)?,status:r.get(7)?,created_at_ms:r.get(8)?,answered_at_ms:r.get(9)?}))?.collect::<Result<Vec<_>,_>>()?
            };
            let notes={
                let mut s=connection.prepare("WITH RECURSIVE team(id) AS (SELECT lead_agent_id FROM task_groups WHERE id=?1 UNION ALL SELECT a.id FROM agents a JOIN team t ON a.parent_agent_id=t.id), participants(id) AS (SELECT id FROM team UNION SELECT assignee_agent_id FROM task_items WHERE group_id=?1 AND assignee_agent_id IS NOT NULL) SELECT id,author_agent_id,subject_agent_id,body,tags,created_at_ms,updated_at_ms FROM agent_notes WHERE author_agent_id IN (SELECT id FROM participants) OR subject_agent_id IN (SELECT id FROM participants) ORDER BY created_at_ms,id")?;
                s.query_map([&group_id],|r|Ok(PortableAgentNote{id:r.get(0)?,author_agent_id:r.get(1)?,subject_agent_id:r.get(2)?,body:r.get(3)?,tags:r.get(4)?,created_at_ms:r.get(5)?,updated_at_ms:r.get(6)?}))?.collect::<Result<Vec<_>,_>>()?
            };
            let blackboard_entries={
                let mut s=connection.prepare("SELECT id,group_id,author_agent_id,kind,title,body,tags,status,created_at_ms,updated_at_ms FROM blackboard_entries WHERE group_id=?1 ORDER BY created_at_ms,id")?;
                s.query_map([&group_id],|r|Ok(PortableBlackboardEntry{id:r.get(0)?,group_id:r.get(1)?,author_agent_id:r.get(2)?,kind:r.get(3)?,title:r.get(4)?,body:r.get(5)?,tags:r.get(6)?,status:r.get(7)?,created_at_ms:r.get(8)?,updated_at_ms:r.get(9)?}))?.collect::<Result<Vec<_>,_>>()?
            };
            let item_budget_tokens=items.iter().map(|item|item.budget_tokens).sum();
            let item_spent_tokens=items.iter().map(|item|item.spent_tokens).sum();
            Ok(Some(TaskGroupArchive{cost:PortableTaskGroupCost{group_budget_tokens:group.budget_tokens,group_spent_tokens:group.spent_tokens,item_budget_tokens,item_spent_tokens},group,items,events,messages,notes,blackboard_entries}))
        }).await
    }
}

#[cfg(test)]
#[path = "portable_tests.rs"]
mod tests;

#[cfg(test)]
mod summary_archive_tests {
    use super::*;
    use tempfile::{TempDir, tempdir};

    struct Fixture {
        _directory: TempDir,
        store: Store,
        conversation_id: String,
        branch_id: String,
        message_ids: Vec<String>,
        bundle: ExportBundle,
    }

    async fn fixture() -> Fixture {
        let directory = tempdir().unwrap();
        let store = Store::open(directory.path().join("portable-summary.sqlite"))
            .await
            .unwrap();
        let conversation = store.create_conversation().await.unwrap();
        let conversation_id = conversation.id;
        let branch_id = conversation.selected_branch_id;
        let other_branch_id = Uuid::new_v4().to_string();
        let message_ids = vec![
            "portable-prefix-1".to_owned(),
            "portable-prefix-2".to_owned(),
            "portable-live-tail".to_owned(),
        ];
        store
            .call({
                let conversation_id = conversation_id.clone();
                let branch_id = branch_id.clone();
                let other_branch_id = other_branch_id.clone();
                let message_ids = message_ids.clone();
                move |connection| {
                    for (index, id) in message_ids.iter().enumerate() {
                        let parent_id = index.checked_sub(1).map(|parent| message_ids[parent].as_str());
                        let role = if index % 2 == 0 { "user" } else { "assistant" };
                        connection.execute(
                            "INSERT INTO messages(id,conversation_id,branch_id,parent_id,role,content_json,created_at_ms) VALUES(?1,?2,?3,?4,?5,'[]',?6)",
                            params![id,conversation_id,branch_id,parent_id,role,100_i64 + index as i64],
                        )?;
                    }
                    connection.execute(
                        "UPDATE branches SET tip_message_id=?1 WHERE id=?2",
                        params![message_ids[2], branch_id],
                    )?;
                    connection.execute(
                        "INSERT INTO conversation_summaries(conversation_id,branch_id,through_message_id,summary,version,updated_at_ms,previous_summary,previous_updated_at_ms,rejected_updates) VALUES(?1,?2,?3,'Portable compacted summary',7,500,'Previous summary',400,3)",
                        params![conversation_id,branch_id,message_ids[1]],
                    )?;
                    connection.execute(
                        "UPDATE messages SET archived_at_ms=1111 WHERE id=?1",
                        [&message_ids[0]],
                    )?;
                    connection.execute(
                        "UPDATE messages SET archived_at_ms=2222 WHERE id=?1",
                        [&message_ids[1]],
                    )?;

                    connection.execute(
                        "INSERT INTO branches(id,conversation_id,name,tip_message_id,created_at_ms,parent_branch_id,fork_message_id) VALUES(?1,?2,'Other branch',NULL,600,NULL,NULL)",
                        params![other_branch_id,conversation_id],
                    )?;
                    connection.execute(
                        "INSERT INTO messages(id,conversation_id,branch_id,parent_id,role,content_json,created_at_ms) VALUES('portable-other-branch-watermark',?1,?2,NULL,'user','[]',601)",
                        params![conversation_id,other_branch_id],
                    )?;
                    connection.execute(
                        "UPDATE branches SET tip_message_id='portable-other-branch-watermark' WHERE id=?1",
                        [&other_branch_id],
                    )?;
                    Ok(())
                }
            })
            .await
            .unwrap();
        let bundle = store.export_bundle().await.unwrap();
        assert_eq!(bundle.format_version, 11);
        Fixture {
            _directory: directory,
            store,
            conversation_id,
            branch_id,
            message_ids,
            bundle,
        }
    }

    async fn branch_state(
        store: &Store,
        conversation_id: String,
        branch_id: String,
    ) -> (
        i64,
        i64,
        Option<PortableConversationSummary>,
        Vec<(String, i64)>,
    ) {
        store
            .call(move |connection| {
                let counts = connection.query_row(
                    "SELECT COALESCE(SUM(CASE WHEN archived_at_ms IS NULL THEN 1 ELSE 0 END),0),COALESCE(SUM(CASE WHEN archived_at_ms IS NOT NULL THEN 1 ELSE 0 END),0) FROM messages WHERE conversation_id=?1 AND branch_id=?2",
                    params![conversation_id,branch_id],
                    |row| Ok((row.get(0)?,row.get(1)?)),
                )?;
                let summary = connection
                    .query_row(
                        "SELECT conversation_id,branch_id,through_message_id,summary,version,updated_at_ms,previous_summary,previous_updated_at_ms,rejected_updates FROM conversation_summaries WHERE conversation_id=?1 AND branch_id=?2",
                        params![conversation_id,branch_id],
                        |row| Ok(PortableConversationSummary {
                            conversation_id: row.get(0)?,
                            branch_id: row.get(1)?,
                            through_message_id: row.get(2)?,
                            summary: row.get(3)?,
                            version: row.get(4)?,
                            updated_at_ms: row.get(5)?,
                            previous_summary: row.get(6)?,
                            previous_updated_at_ms: row.get(7)?,
                            rejected_updates: row.get(8)?,
                        }),
                    )
                    .optional()?;
                let mut statement = connection.prepare(
                    "SELECT id,archived_at_ms FROM messages WHERE conversation_id=?1 AND branch_id=?2 AND archived_at_ms IS NOT NULL ORDER BY id",
                )?;
                let archived = statement
                    .query_map(params![conversation_id,branch_id], |row| {
                        Ok((row.get(0)?,row.get(1)?))
                    })?
                    .collect::<Result<Vec<_>,_>>()?;
                Ok((counts.0,counts.1,summary,archived))
            })
            .await
            .unwrap()
    }

    async fn import_into_new_store(
        bundle: ExportBundle,
        mode: ImportMode,
        dry_run: bool,
    ) -> (TempDir, Store, ImportPreview) {
        let directory = tempdir().unwrap();
        let store = Store::open(directory.path().join("portable-target.sqlite"))
            .await
            .unwrap();
        let preview = store.import_bundle(bundle, mode, dry_run).await.unwrap();
        (directory, store, preview)
    }

    #[tokio::test]
    async fn format_eleven_round_trip_dry_run_merge_and_replace_preserve_compaction() {
        let fixture = fixture().await;
        let source_state = branch_state(
            &fixture.store,
            fixture.conversation_id.clone(),
            fixture.branch_id.clone(),
        )
        .await;
        assert_eq!((source_state.0, source_state.1), (1, 2));
        assert_eq!(source_state.2.as_ref().unwrap().version, 7);
        assert_eq!(
            source_state.3,
            vec![
                (fixture.message_ids[0].clone(), 1111),
                (fixture.message_ids[1].clone(), 2222)
            ]
        );
        assert_eq!(
            fixture.bundle.sha256,
            checksum(&fixture.bundle.data).unwrap()
        );
        let encoded = serde_json::to_value(&fixture.bundle.data).unwrap();
        assert!(encoded.get("conversation_summaries").is_some());
        assert!(encoded.get("archived_messages").is_some());

        let dry_directory = tempdir().unwrap();
        let dry_store = Store::open(dry_directory.path().join("dry-run.sqlite"))
            .await
            .unwrap();
        let dry = dry_store
            .import_bundle(fixture.bundle.clone(), ImportMode::Merge, true)
            .await
            .unwrap();
        assert_eq!(
            (
                dry.summaries,
                dry.archived_messages,
                dry.ignored_archived_messages
            ),
            (Some(1), Some(2), Some(0))
        );
        let conversations: i64 = dry_store
            .call(|connection| {
                connection
                    .query_row("SELECT count(*) FROM conversations", [], |row| row.get(0))
                    .map_err(Into::into)
            })
            .await
            .unwrap();
        assert_eq!(conversations, 0, "dry-run must not mutate the destination");

        let (_target_directory, target, preview) =
            import_into_new_store(fixture.bundle.clone(), ImportMode::Merge, false).await;
        assert_eq!(
            (
                preview.summaries,
                preview.archived_messages,
                preview.ignored_archived_messages
            ),
            (Some(1), Some(2), Some(0))
        );
        let restored = branch_state(
            &target,
            fixture.conversation_id.clone(),
            fixture.branch_id.clone(),
        )
        .await;
        assert_eq!((restored.0, restored.1), (1, 2));
        let summary = restored.2.unwrap();
        assert_eq!(summary.summary, "Portable compacted summary");
        assert_eq!(summary.version, 7);
        assert_eq!(
            summary.through_message_id.as_deref(),
            Some(fixture.message_ids[1].as_str())
        );
        assert_eq!(summary.updated_at_ms, 500);
        assert_eq!(
            summary.previous_summary.as_deref(),
            Some("Previous summary")
        );
        assert_eq!(summary.previous_updated_at_ms, Some(400));
        assert_eq!(summary.rejected_updates, 3);
        assert_eq!(restored.3, source_state.3);
        assert_eq!(
            target
                .get_conversation_branch(fixture.conversation_id.clone(), fixture.branch_id.clone())
                .await
                .unwrap()
                .unwrap()
                .messages
                .len(),
            1
        );
        assert_eq!(
            target
                .get_conversation_branch_all(
                    fixture.conversation_id.clone(),
                    fixture.branch_id.clone()
                )
                .await
                .unwrap()
                .unwrap()
                .messages
                .len(),
            3
        );

        target
            .import_bundle(fixture.bundle.clone(), ImportMode::Merge, false)
            .await
            .unwrap();
        let merged = target.export_bundle().await.unwrap();
        assert_eq!(merged.data.conversation_summaries.len(), 2);
        assert_eq!(merged.data.archived_messages.len(), 4);
        for summary in &merged.data.conversation_summaries {
            let watermark = summary.through_message_id.as_ref().unwrap();
            let message = merged
                .data
                .messages
                .iter()
                .find(|message| &message.id == watermark)
                .unwrap();
            assert_eq!(message.conversation_id, summary.conversation_id);
            assert_eq!(message.branch_id, summary.branch_id);
        }

        target
            .import_bundle(fixture.bundle, ImportMode::Replace, false)
            .await
            .unwrap();
        let replaced = target.export_bundle().await.unwrap();
        assert_eq!(replaced.data.conversations.len(), 1);
        assert_eq!(replaced.data.conversation_summaries.len(), 1);
        assert_eq!(replaced.data.archived_messages.len(), 2);
    }

    #[tokio::test]
    async fn format_ten_and_fail_open_summary_archive_validation_are_compatible() {
        let fixture = fixture().await;
        let mut legacy = fixture.bundle.clone();
        legacy.format_version = 10;
        legacy.data.format_version = 10;
        legacy.data.conversation_summaries.clear();
        legacy.data.archived_messages.clear();
        legacy.sha256 = checksum(&legacy.data).unwrap();
        let legacy_json = serde_json::to_value(&legacy.data).unwrap();
        assert!(legacy_json.get("conversation_summaries").is_none());
        assert!(legacy_json.get("archived_messages").is_none());
        let (_legacy_directory, legacy_target, legacy_preview) =
            import_into_new_store(legacy, ImportMode::Merge, false).await;
        assert_eq!(
            (
                legacy_preview.summaries,
                legacy_preview.archived_messages,
                legacy_preview.ignored_archived_messages
            ),
            (None, None, None)
        );
        let legacy_state = branch_state(
            &legacy_target,
            fixture.conversation_id.clone(),
            fixture.branch_id.clone(),
        )
        .await;
        assert_eq!((legacy_state.0, legacy_state.1), (3, 0));
        assert!(legacy_state.2.is_none());

        let mut no_summary = fixture.bundle.clone();
        no_summary.data.conversation_summaries.clear();
        no_summary.sha256 = checksum(&no_summary.data).unwrap();
        let (_directory, no_summary_target, no_summary_preview) =
            import_into_new_store(no_summary, ImportMode::Merge, false).await;
        assert_eq!(
            (
                no_summary_preview.summaries,
                no_summary_preview.archived_messages,
                no_summary_preview.ignored_archived_messages
            ),
            (Some(0), Some(0), Some(2))
        );
        let no_summary_state = branch_state(
            &no_summary_target,
            fixture.conversation_id.clone(),
            fixture.branch_id.clone(),
        )
        .await;
        assert_eq!((no_summary_state.0, no_summary_state.1), (3, 0));
        assert!(no_summary_state.2.is_none());

        let mut wrong_branch = fixture.bundle.clone();
        wrong_branch.data.conversation_summaries[0].through_message_id =
            Some("portable-other-branch-watermark".into());
        wrong_branch.sha256 = checksum(&wrong_branch.data).unwrap();
        let validation = validate_summary_archive(&wrong_branch.data);
        assert_eq!(validation.dropped_summaries, 1);
        assert_eq!(validation.ignored_archived_messages, 2);
        let (_directory, wrong_branch_target, wrong_branch_preview) =
            import_into_new_store(wrong_branch, ImportMode::Merge, false).await;
        assert_eq!(
            (
                wrong_branch_preview.summaries,
                wrong_branch_preview.archived_messages,
                wrong_branch_preview.ignored_archived_messages
            ),
            (Some(0), Some(0), Some(2))
        );
        let wrong_branch_state = branch_state(
            &wrong_branch_target,
            fixture.conversation_id.clone(),
            fixture.branch_id.clone(),
        )
        .await;
        assert_eq!((wrong_branch_state.0, wrong_branch_state.1), (3, 0));
        assert!(wrong_branch_state.2.is_none());

        let mut oversized = fixture.bundle.clone();
        oversized.data.conversation_summaries[0].summary = "x".repeat(4097);
        oversized.sha256 = checksum(&oversized.data).unwrap();
        assert_eq!(
            validate_summary_archive(&oversized.data).dropped_summaries,
            1
        );
        let (_directory, oversized_target, oversized_preview) =
            import_into_new_store(oversized, ImportMode::Merge, false).await;
        assert_eq!(
            (
                oversized_preview.summaries,
                oversized_preview.archived_messages,
                oversized_preview.ignored_archived_messages
            ),
            (Some(0), Some(0), Some(2))
        );
        let oversized_state = branch_state(
            &oversized_target,
            fixture.conversation_id.clone(),
            fixture.branch_id.clone(),
        )
        .await;
        assert_eq!((oversized_state.0, oversized_state.1), (3, 0));
        assert!(oversized_state.2.is_none());

        let mut missing_message = fixture.bundle.clone();
        missing_message.data.archived_messages = vec![PortableArchivedMessage {
            message_id: "missing-portable-message".into(),
            archived_at_ms: 3333,
        }];
        missing_message.sha256 = checksum(&missing_message.data).unwrap();
        let (_directory, missing_target, missing_preview) =
            import_into_new_store(missing_message, ImportMode::Merge, false).await;
        assert_eq!(
            (
                missing_preview.summaries,
                missing_preview.archived_messages,
                missing_preview.ignored_archived_messages
            ),
            (Some(1), Some(0), Some(1))
        );
        let missing_state = branch_state(
            &missing_target,
            fixture.conversation_id.clone(),
            fixture.branch_id.clone(),
        )
        .await;
        assert_eq!((missing_state.0, missing_state.1), (3, 0));
        assert!(missing_state.2.is_some());

        let mut tampered = fixture.bundle.clone();
        tampered.data.conversation_summaries[0].summary.push('!');
        let checksum_target_directory = tempdir().unwrap();
        let checksum_target = Store::open(checksum_target_directory.path().join("checksum.sqlite"))
            .await
            .unwrap();
        assert!(
            checksum_target
                .import_bundle(tampered, ImportMode::Merge, true)
                .await
                .unwrap_err()
                .to_string()
                .contains("checksum")
        );
    }

    #[tokio::test]
    async fn format_selection_omits_empty_sections_and_import_keeps_the_32_mib_cap() {
        let directory = tempdir().unwrap();
        let plain = Store::open(directory.path().join("plain.sqlite"))
            .await
            .unwrap();
        plain.create_conversation().await.unwrap();
        let plain_bundle = plain.export_bundle().await.unwrap();
        assert_eq!(plain_bundle.format_version, 3);
        let plain_json = serde_json::to_value(&plain_bundle.data).unwrap();
        assert!(plain_json.get("conversation_summaries").is_none());
        assert!(plain_json.get("archived_messages").is_none());

        let fixture = fixture().await;
        let (_target_directory, target) = {
            let directory = tempdir().unwrap();
            let store = Store::open(directory.path().join("size-cap.sqlite"))
                .await
                .unwrap();
            (directory, store)
        };
        let mut too_large = fixture.bundle;
        too_large.data.conversation_summaries[0].summary = "x".repeat(32 * 1024 * 1024);
        too_large.sha256 = checksum(&too_large.data).unwrap();
        let error = target
            .import_bundle(too_large, ImportMode::Merge, true)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("32 MiB"));
    }
}
