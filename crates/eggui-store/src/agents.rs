//! Agent hierarchy, slot budgets, task groups, work items and events (A002).
use super::*;
use rusqlite::{OptionalExtension, Row, Transaction, params};
use std::collections::{BTreeMap, HashMap, HashSet};

pub const AGENT_UNKNOWN: &str = "That agent was not found.";
pub const AGENT_LIMIT_REACHED: &str = "This agent tree has reached its limit.";
pub const AGENT_CYCLE: &str = "The agent hierarchy cannot contain a cycle.";
pub const SLOT_BUDGET_EXCEEDED: &str = "The agent slot budget would be exceeded.";
pub const GROUP_UNKNOWN: &str = "That task group was not found.";
pub const ITEM_UNKNOWN: &str = "That work item was not found.";
pub const STATE_INVALID: &str = "That state transition is not valid.";
pub const AGENT_INVALID: &str = "The agent details are invalid.";
pub const AGENT_WORKSPACE_DESCRIPTOR_REQUIRED: &str = "agent_workspace_descriptor_required";
pub const GROUP_INVALID: &str = "The task group details are invalid.";
pub const ITEM_INVALID: &str = "The work item details are invalid.";
pub const AGENT_TOKEN_BUDGET_EXCEEDED: &str =
    "A child token budget cannot exceed its parent's budget.";
pub const DELEGATION_BUDGET_FLOOR: i64 = 250_000;
pub const AGENT_BUDGET_FLOOR_REFUSED: &str = "budget_floor";
/// The PATCH route may lower an agent's budget but never raise it: only the
/// agent's parent (`raise_agent_budget`) or the owner (the lifecycle route)
/// allocates more. A separate constant keeps the refusal honest; reusing
/// AGENT_TOKEN_BUDGET_EXCEEDED here told the owner their parent's budget was
/// the problem when the rule was that PATCH may not raise at all.
pub const AGENT_BUDGET_RAISE_REFUSED: &str =
    "Only an agent's parent or the owner may raise its token budget.";
/// Restoring an agent whose parent is not live is refused with its own
/// message. The generic STATE_INVALID text says nothing about what the owner
/// has to do next, and the fix here is always the same: bring the parent back
/// first, then restore the child.
pub const AGENT_RESTORE_REFUSED: &str =
    "A restored agent needs an active parent. Restore the parent agent first.";
const MAX_AGENTS_PER_ROOT: i64 = 500;

struct AgentMessageAnswerTarget {
    from_agent_id: String,
    to_agent_id: String,
    group_id: Option<String>,
    item_id: Option<String>,
    kind: String,
}

#[derive(Debug, Clone)]
pub struct FinishAgentWakeRequest {
    pub id: String,
    pub token: i64,
    pub state: String,
    pub run_id: Option<String>,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub now: i64,
}

#[derive(Debug, Clone)]
pub struct UpdateBlackboardEntryInput {
    pub actor_agent_id: String,
    pub entry_id: String,
    pub kind: String,
    pub title: String,
    pub body: String,
    pub tags: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentRecord {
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
    pub workspace_id: Option<String>,
    pub workspace_mode: String,
    pub model_connection_id: Option<String>,
    pub model_id: Option<String>,
    pub slot_budget: i64,
    pub daily_token_budget: i64,
    pub budget_percent: Option<i64>,
    pub tools: Vec<String>,
    pub tools_mode: String,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    pub retired_at_ms: Option<i64>,
    pub archived_at_ms: Option<i64>,
    pub superseded_by: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ActiveGroupSummary {
    pub id: String,
    pub title: String,
    pub state: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentTreeNode {
    #[serde(flatten)]
    pub agent: AgentRecord,
    pub slots_used: i64,
    pub slots_available: i64,
    pub active_group: Option<ActiveGroupSummary>,
    pub last_activity_at_ms: i64,
    pub children: Vec<AgentTreeNode>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewAgent {
    pub kind: String,
    pub parent_agent_id: String,
    pub lifetime: String,
    pub name: String,
    pub instructions: Option<String>,
    pub slot_budget: i64,
    pub daily_token_budget: i64,
    pub model_connection_id: Option<String>,
    pub model_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DelegateAgent {
    pub kind: String,
    pub lifetime: String,
    pub title: String,
    pub goal: String,
    pub acceptance: String,
    #[serde(default)]
    pub tools: Option<Vec<String>>,
    #[serde(default)]
    pub tools_mode: Option<String>,
    #[serde(default)]
    pub workspace_mode: Option<String>,
    #[serde(skip)]
    pub workspace: Option<NewCodingWorkspace>,
    pub slot_budget: i64,
    #[serde(default)]
    pub budget_tokens: Option<i64>,
    #[serde(default)]
    pub budget_percent: Option<i64>,
    pub deadline_ms: Option<i64>,
    pub group_id: Option<String>,
    pub item_id: Option<String>,
    pub idempotency_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DelegationResult {
    pub agent_id: String,
    pub item_id: String,
    pub state: String,
    pub budget_tokens: i64,
    pub budget_percent: Option<i64>,
    pub effective_tool_count: usize,
    pub removed_tools: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentToolRemoval {
    pub id: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EffectiveAgentTools {
    pub tools: Vec<String>,
    pub removed: Vec<AgentToolRemoval>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentDelegationEventRecord {
    pub id: String,
    pub parent_agent_id: String,
    pub requested_kind: String,
    pub requested_title: String,
    pub budget_percent: Option<i64>,
    pub resolved_budget: i64,
    pub reason_code: String,
    pub detail: String,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentBudgetRequestResolution {
    pub request_id: String,
    pub escalation_depth: i64,
    pub granted: bool,
    pub budget_tokens: i64,
    pub budget_percent: Option<i64>,
    pub resolved_by: Option<String>,
    pub message: String,
    pub message_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentMessageRecord {
    pub id: String,
    pub from_agent_id: String,
    pub to_agent_id: String,
    pub group_id: Option<String>,
    pub item_id: Option<String>,
    pub kind: String,
    pub body: String,
    pub status: String,
    pub created_at_ms: i64,
    pub read_at_ms: Option<i64>,
    pub answered_at_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentWakeRecord {
    pub id: String,
    pub agent_id: String,
    pub trigger: String,
    pub reason: String,
    pub state: String,
    pub scheduled_for_ms: i64,
    pub claimed_at_ms: Option<i64>,
    pub started_at_ms: Option<i64>,
    pub finished_at_ms: Option<i64>,
    pub attempts: i64,
    pub run_id: Option<String>,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub heartbeat_at_ms: Option<i64>,
    pub lease_token: i64,
    pub productive: bool,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct AgentPatch {
    pub name: Option<String>,
    pub instructions: Option<Option<String>>,
    pub slot_budget: Option<i64>,
    pub daily_token_budget: Option<i64>,
    pub model_connection_id: Option<Option<String>>,
    pub model_id: Option<Option<String>>,
    pub tools_mode: Option<String>,
    pub tools: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TaskGroupRecord {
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
pub struct NewTaskGroup {
    pub id: Option<String>,
    pub lead_agent_id: String,
    pub parent_group_id: Option<String>,
    pub title: String,
    pub goal: String,
    pub priority: i64,
    pub budget_tokens: i64,
    pub deadline_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct TaskGroupPatch {
    pub title: Option<String>,
    pub goal: Option<String>,
    pub priority: Option<i64>,
    pub budget_tokens: Option<i64>,
    pub deadline_ms: Option<Option<i64>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TaskItemRecord {
    pub id: String,
    pub group_id: String,
    pub parent_item_id: Option<String>,
    pub title: String,
    pub goal: String,
    pub acceptance: String,
    pub state: String,
    pub assignee_agent_id: Option<String>,
    pub budget_tokens: i64,
    pub budget_percent: Option<i64>,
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
pub struct NewTaskItem {
    pub id: Option<String>,
    pub parent_item_id: Option<String>,
    pub title: String,
    pub goal: String,
    pub acceptance: String,
    pub assignee_agent_id: Option<String>,
    pub budget_tokens: i64,
    pub deadline_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct TaskItemPatch {
    pub title: Option<String>,
    pub goal: Option<String>,
    pub acceptance: Option<String>,
    pub state: Option<String>,
    pub assignee_agent_id: Option<Option<String>>,
    pub budget_tokens: Option<i64>,
    pub deadline_ms: Option<Option<i64>>,
    pub blocked_reason: Option<Option<String>>,
    pub result_json: Option<Option<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TaskEvent {
    pub id: String,
    pub group_id: String,
    pub item_id: Option<String>,
    pub agent_id: Option<String>,
    pub kind: String,
    pub body: String,
    pub run_id: Option<String>,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct TaskGroupRollup {
    pub total_items: i64,
    pub done_items: i64,
    pub blocked_items: i64,
    pub active_items: i64,
    pub spent_tokens: i64,
    pub budget_tokens: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TaskGroupDetail {
    pub group: TaskGroupRecord,
    pub items: Vec<TaskItemRecord>,
    pub events: Vec<TaskEvent>,
    pub rollup: TaskGroupRollup,
}

fn row_agent(row: &Row<'_>) -> rusqlite::Result<AgentRecord> {
    Ok(AgentRecord {
        id: row.get(0)?,
        bot_id: row.get(1)?,
        kind: row.get(2)?,
        parent_agent_id: row.get(3)?,
        depth: row.get(4)?,
        lifetime: row.get(5)?,
        state: row.get(6)?,
        name: row.get(7)?,
        instructions: row.get(8)?,
        conversation_id: row.get(9)?,
        folder_id: row.get(10)?,
        workspace_id: row.get(11)?,
        model_connection_id: row.get(12)?,
        model_id: row.get(13)?,
        slot_budget: row.get(14)?,
        daily_token_budget: row.get(15)?,
        budget_percent: row.get(16)?,
        created_at_ms: row.get(17)?,
        updated_at_ms: row.get(18)?,
        retired_at_ms: row.get(19)?,
        archived_at_ms: row.get(20)?,
        superseded_by: row.get(21)?,
        tools: serde_json::from_str(&row.get::<_, String>(22)?).unwrap_or_default(),
        tools_mode: row.get(23)?,
        workspace_mode: row.get(24)?,
    })
}
const AGENT_COLUMNS: &str = "id,bot_id,kind,parent_agent_id,depth,lifetime,state,name,instructions,conversation_id,folder_id,workspace_id,model_connection_id,model_id,slot_budget,daily_token_budget,budget_percent,created_at_ms,updated_at_ms,retired_at_ms,archived_at_ms,superseded_by,tools_json,tools_mode,workspace_mode";

fn is_owner_facing_tool(id: &str) -> bool {
    matches!(id, "ask_question" | "notify_owner" | "memory_manage") || id.starts_with("set_bot_")
}

fn row_group(row: &Row<'_>) -> rusqlite::Result<TaskGroupRecord> {
    Ok(TaskGroupRecord {
        id: row.get(0)?,
        lead_agent_id: row.get(1)?,
        parent_group_id: row.get(2)?,
        title: row.get(3)?,
        goal: row.get(4)?,
        state: row.get(5)?,
        priority: row.get(6)?,
        budget_tokens: row.get(7)?,
        spent_tokens: row.get(8)?,
        deadline_ms: row.get(9)?,
        repurposed_from_group_id: row.get(10)?,
        created_at_ms: row.get(11)?,
        updated_at_ms: row.get(12)?,
    })
}
const GROUP_COLUMNS: &str = "id,lead_agent_id,parent_group_id,title,goal,state,priority,budget_tokens,spent_tokens,deadline_ms,repurposed_from_group_id,created_at_ms,updated_at_ms";
fn row_item(row: &Row<'_>) -> rusqlite::Result<TaskItemRecord> {
    Ok(TaskItemRecord {
        id: row.get(0)?,
        group_id: row.get(1)?,
        parent_item_id: row.get(2)?,
        title: row.get(3)?,
        goal: row.get(4)?,
        acceptance: row.get(5)?,
        state: row.get(6)?,
        assignee_agent_id: row.get(7)?,
        budget_tokens: row.get(8)?,
        budget_percent: row.get(9)?,
        spent_tokens: row.get(10)?,
        deadline_ms: row.get(11)?,
        result_json: row.get(12)?,
        verification: row.get(13)?,
        verified_by_agent_id: row.get(14)?,
        blocked_reason: row.get(15)?,
        attempts: row.get(16)?,
        created_at_ms: row.get(17)?,
        updated_at_ms: row.get(18)?,
        verified_at_ms: row.get(19)?,
        waived_by_owner: row.get::<_, i64>(20)? != 0,
    })
}
const ITEM_COLUMNS: &str = "id,group_id,parent_item_id,title,goal,acceptance,state,assignee_agent_id,budget_tokens,budget_percent,spent_tokens,deadline_ms,result_json,verification,verified_by_agent_id,blocked_reason,attempts,created_at_ms,updated_at_ms,verified_at_ms,waived_by_owner";
fn row_event(row: &Row<'_>) -> rusqlite::Result<TaskEvent> {
    Ok(TaskEvent {
        id: row.get(0)?,
        group_id: row.get(1)?,
        item_id: row.get(2)?,
        agent_id: row.get(3)?,
        kind: row.get(4)?,
        body: row.get(5)?,
        run_id: row.get(6)?,
        created_at_ms: row.get(7)?,
    })
}
const EVENT_COLUMNS: &str = "id,group_id,item_id,agent_id,kind,body,run_id,created_at_ms";

const AGENT_WAKE_SELECT: &str = "SELECT id,agent_id,trigger,reason,state,scheduled_for_ms,claimed_at_ms,started_at_ms,finished_at_ms,attempts,run_id,error_code,error_message,heartbeat_at_ms,lease_token,productive,created_at_ms FROM agent_wakes WHERE id=?1";

fn row_agent_message(row: &Row<'_>) -> rusqlite::Result<AgentMessageRecord> {
    Ok(AgentMessageRecord {
        id: row.get(0)?,
        from_agent_id: row.get(1)?,
        to_agent_id: row.get(2)?,
        group_id: row.get(3)?,
        item_id: row.get(4)?,
        kind: row.get(5)?,
        body: row.get(6)?,
        status: row.get(7)?,
        created_at_ms: row.get(8)?,
        read_at_ms: row.get(9)?,
        answered_at_ms: row.get(10)?,
    })
}

fn row_agent_wake(row: &Row<'_>) -> rusqlite::Result<AgentWakeRecord> {
    Ok(AgentWakeRecord {
        id: row.get(0)?,
        agent_id: row.get(1)?,
        trigger: row.get(2)?,
        reason: row.get(3)?,
        state: row.get(4)?,
        scheduled_for_ms: row.get(5)?,
        claimed_at_ms: row.get(6)?,
        started_at_ms: row.get(7)?,
        finished_at_ms: row.get(8)?,
        attempts: row.get(9)?,
        run_id: row.get(10)?,
        error_code: row.get(11)?,
        error_message: row.get(12)?,
        heartbeat_at_ms: row.get(13)?,
        lease_token: row.get(14)?,
        productive: row.get::<_, i64>(15)? != 0,
        created_at_ms: row.get(16)?,
    })
}

fn chars(value: &str) -> usize {
    value.chars().count()
}
fn bounded_text(value: &str, min: usize, max: usize) -> bool {
    let count = chars(value.trim());
    count >= min && count <= max
}
fn validate_agent_input(input: &NewAgent) -> Result<(), StoreError> {
    if !matches!(input.kind.as_str(), "lead" | "subagent")
        || !matches!(input.lifetime.as_str(), "ephemeral" | "persistent")
        || (input.kind == "lead" && input.lifetime != "persistent")
        || (input.slot_budget < 0 || input.slot_budget > MAX_AGENTS_PER_ROOT)
        || input.daily_token_budget < 0
        || !bounded_text(&input.name, 1, 60)
        || input.instructions.as_ref().is_some_and(|v| chars(v) > 8000)
        || input.model_connection_id.is_some() != input.model_id.is_some()
        || input
            .model_connection_id
            .as_ref()
            .is_some_and(|v| v.trim().is_empty() || v.len() > 300)
        || input
            .model_id
            .as_ref()
            .is_some_and(|v| v.trim().is_empty() || chars(v) > 300)
    {
        return Err(StoreError(AGENT_INVALID.into()));
    }
    Ok(())
}
fn validate_slot_tree(tx: &Transaction<'_>) -> Result<(), StoreError> {
    let exceeded: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM agents p WHERE p.state NOT IN ('paused','retired','archived','deleted') AND (SELECT COALESCE(sum(c.slot_budget+1),0) FROM agents c WHERE c.parent_agent_id=p.id AND c.state NOT IN ('paused','retired','archived','deleted'))>p.slot_budget)",[],|r|r.get(0))?;
    if exceeded {
        return Err(StoreError(SLOT_BUDGET_EXCEEDED.into()));
    }
    Ok(())
}
fn validate_token_tree(tx: &Transaction<'_>) -> Result<(), StoreError> {
    let exceeded: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM agents p WHERE p.state NOT IN ('paused','retired','archived','deleted') AND (SELECT COALESCE(sum(c.daily_token_budget),0) FROM agents c WHERE c.parent_agent_id=p.id AND c.state NOT IN ('paused','retired','archived','deleted'))>p.daily_token_budget)",[],|r|r.get(0))?;
    if exceeded {
        return Err(StoreError(AGENT_TOKEN_BUDGET_EXCEEDED.into()));
    }
    Ok(())
}
fn root_id(connection: &Connection, id: &str) -> Result<Option<String>, StoreError> {
    let mut current = id.to_owned();
    let mut seen = HashSet::new();
    loop {
        if !seen.insert(current.clone()) {
            return Err(StoreError(AGENT_CYCLE.into()));
        }
        let row: Option<(Option<String>, Option<String>)> = connection
            .query_row(
                "SELECT parent_agent_id,bot_id FROM agents WHERE id=?1",
                [&current],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((parent, bot_id)) = row else {
            return Ok(None);
        };
        if bot_id.is_some() {
            return Ok(Some(current));
        }
        let Some(parent) = parent else {
            return Err(StoreError(AGENT_CYCLE.into()));
        };
        current = parent;
    }
}
pub(super) fn check_parent_chain(
    connection: &Connection,
    parent_id: &str,
    new_id: &str,
) -> Result<(), StoreError> {
    let mut current = Some(parent_id.to_owned());
    let mut seen = HashSet::new();
    while let Some(id) = current {
        if id == new_id || !seen.insert(id.clone()) {
            return Err(StoreError(AGENT_CYCLE.into()));
        }
        current = connection
            .query_row(
                "SELECT parent_agent_id FROM agents WHERE id=?1",
                [id],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
    }
    Ok(())
}
fn agent_folder_name(tx: &Transaction<'_>, prefix: &str, name: &str) -> Result<String, StoreError> {
    let base = format!("{prefix} · {}", name.trim());
    let mut candidate = base.clone();
    let mut suffix = 2;
    while tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM folders WHERE name=?1 COLLATE NOCASE)",
        [&candidate],
        |r| r.get::<_, bool>(0),
    )? {
        candidate = format!("{base} ({suffix})");
        suffix += 1;
    }
    Ok(candidate)
}
fn insert_event(
    tx: &Transaction<'_>,
    group_id: &str,
    item_id: Option<&str>,
    agent_id: Option<&str>,
    kind: &str,
    body: &str,
    now: i64,
) -> Result<(), StoreError> {
    if !bounded_text(body, 1, 4000) {
        return Err(StoreError(ITEM_INVALID.into()));
    }
    tx.execute("INSERT INTO task_events(id,group_id,item_id,agent_id,kind,body,run_id,created_at_ms) VALUES(?1,?2,?3,?4,?5,?6,NULL,?7)",params![Uuid::new_v4().to_string(),group_id,item_id,agent_id,kind,body.trim(),now])?;
    Ok(())
}
fn valid_group_transition(from: &str, to: &str) -> bool {
    matches!(
        (from, to),
        ("proposed", "active" | "cancelled")
            | (
                "active",
                "paused" | "blocked" | "review" | "done" | "cancelled" | "failed" | "archived"
            )
            | ("paused", "active" | "cancelled" | "archived")
            | ("blocked", "active" | "cancelled" | "archived")
            | (
                "review",
                "active" | "done" | "failed" | "cancelled" | "archived"
            )
            | ("done", "archived")
            | ("cancelled", "archived")
            | ("failed", "archived")
    )
}
fn valid_item_transition(from: &str, to: &str) -> bool {
    matches!(
        (from, to),
        ("proposed", "queued" | "cancelled")
            | ("queued", "running" | "cancelled")
            | ("running", "blocked" | "review" | "failed" | "cancelled")
            | ("blocked", "queued" | "cancelled")
            | ("review", "done" | "queued" | "failed" | "cancelled")
            | ("failed", "queued" | "cancelled")
    )
}

impl Store {
    pub async fn agent_for_conversation(
        &self,
        conversation_id: String,
    ) -> Result<bool, StoreError> {
        self.call(move |c| {
            Ok(c.query_row(
                "SELECT EXISTS(SELECT 1 FROM agents WHERE conversation_id=?1)",
                [conversation_id],
                |r| r.get(0),
            )?)
        })
        .await
    }

    pub async fn agent_for_folder(&self, folder_id: String) -> Result<bool, StoreError> {
        self.call(move |c| {
            Ok(c.query_row(
                "SELECT EXISTS(SELECT 1 FROM agents WHERE folder_id=?1)",
                [folder_id],
                |r| r.get(0),
            )?)
        })
        .await
    }

    pub async fn get_agent(&self, id: String) -> Result<Option<AgentRecord>, StoreError> {
        self.call(move |c| {
            Ok(c.query_row(
                &format!("SELECT {AGENT_COLUMNS} FROM agents WHERE id=?1 AND state<>'deleted'"),
                [id],
                row_agent,
            )
            .optional()?)
        })
        .await
    }

    pub async fn list_agents(
        &self,
        root: Option<String>,
    ) -> Result<Vec<AgentTreeNode>, StoreError> {
        self.call(move |c| {
            let mut stmt=c.prepare(&format!("SELECT {AGENT_COLUMNS} FROM agents WHERE state<>'deleted' ORDER BY depth,created_at_ms,id"))?;
            let all=stmt.query_map([],row_agent)?.collect::<Result<Vec<_>,_>>()?;
            let mut by_id:HashMap<String,AgentRecord>=all.into_iter().map(|a|(a.id.clone(),a)).collect();
            let starts:Vec<String>=if let Some(id)=root.as_deref(){
                if !by_id.contains_key(id){return Ok(Vec::new());}
                vec![id.to_owned()]
            } else {
                // An agent whose parent is gone would otherwise vanish from the
                // console. It stays visible as a root of its own, so the owner
                // can still see the team that is left.
                by_id.values()
                    .filter(|a|a.parent_agent_id.as_ref().is_none_or(|parent|!by_id.contains_key(parent)))
                    .map(|a|a.id.clone())
                    .collect()
            };
            let mut scoped=HashSet::new();
            let mut queue=starts.clone();
            while let Some(id)=queue.pop(){if !scoped.insert(id.clone()){continue;} for child in by_id.values().filter(|a|a.parent_agent_id.as_deref()==Some(id.as_str())){queue.push(child.id.clone());}}
            by_id.retain(|id,_|scoped.contains(id));
            let ids:Vec<String>=by_id.keys().cloned().collect();
            let mut nodes=HashMap::new();
            for id in ids {
                let agent=by_id.remove(&id).ok_or(rusqlite::Error::InvalidQuery)?;
                let slots_used:i64=c.query_row("SELECT COALESCE(sum(slot_budget+1),0) FROM agents WHERE parent_agent_id=?1 AND state NOT IN ('paused','retired','archived','deleted')",[&id],|r|r.get(0))?;
                let active_group=c.query_row("SELECT id,title,state FROM task_groups WHERE lead_agent_id=?1 AND state='active' ORDER BY updated_at_ms DESC,id DESC LIMIT 1",[&id],|r|Ok(ActiveGroupSummary{id:r.get(0)?,title:r.get(1)?,state:r.get(2)?})).optional()?;
                let last_activity:i64=c.query_row("SELECT max(value) FROM (SELECT updated_at_ms AS value FROM agents WHERE id=?1 UNION ALL SELECT g.updated_at_ms FROM task_groups g WHERE g.lead_agent_id=?1 UNION ALL SELECT e.created_at_ms FROM task_events e JOIN task_groups g ON g.id=e.group_id WHERE g.lead_agent_id=?1 UNION ALL SELECT i.updated_at_ms FROM task_items i JOIN task_groups g ON g.id=i.group_id WHERE g.lead_agent_id=?1)",[&id],|r|r.get::<_,Option<i64>>(0)).optional()?.flatten().unwrap_or(agent.updated_at_ms);
                nodes.insert(id,AgentTreeNode{slots_available:(agent.slot_budget-slots_used).max(0),slots_used,agent,active_group,last_activity_at_ms:last_activity,children:Vec::new()});
            }
            let mut child_ids:HashMap<String,Vec<String>>=HashMap::new();
            for node in nodes.values(){if let Some(parent)=node.agent.parent_agent_id.as_ref(){child_ids.entry(parent.clone()).or_default().push(node.agent.id.clone());}}
            fn build(id:&str,nodes:&mut HashMap<String,AgentTreeNode>,children:&HashMap<String,Vec<String>>,seen:&mut HashSet<String>)->Option<AgentTreeNode>{
                if !seen.insert(id.to_owned()){return None;}
                let mut node=nodes.remove(id)?;
                if let Some(ids)=children.get(id){node.children=ids.iter().filter_map(|child|build(child,nodes,children,seen)).collect();}
                Some(node)
            }
            let mut result=Vec::new();
            for id in starts {if let Some(node)=build(&id,&mut nodes,&child_ids,&mut HashSet::new()){result.push(node);}}
            Ok(result)
        }).await
    }

    pub async fn create_agent(&self, input: NewAgent) -> Result<AgentRecord, StoreError> {
        validate_agent_input(&input)?;
        self.call(move |c| {
            let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let parent=tx.query_row(&format!("SELECT {AGENT_COLUMNS} FROM agents WHERE id=?1"),[&input.parent_agent_id],row_agent).optional()?.ok_or_else(||StoreError(AGENT_UNKNOWN.into()))?;
            if parent.state!="active" {return Err(StoreError(STATE_INVALID.into()));}
            check_parent_chain(&tx,&parent.id,"__new_agent__")?;
            if input.daily_token_budget>remaining_agent_allowance(&tx,&parent.id,None)? {return Err(StoreError(AGENT_TOKEN_BUDGET_EXCEEDED.into()));}
            let root=root_id(&tx,&parent.id)?.ok_or_else(||StoreError(AGENT_CYCLE.into()))?;
            let count:i64=tx.query_row("WITH RECURSIVE tree(id) AS (SELECT id FROM agents WHERE id=?1 UNION ALL SELECT a.id FROM agents a JOIN tree t ON a.parent_agent_id=t.id) SELECT count(*) FROM tree",[&root],|r|r.get(0))?;
            if count>=MAX_AGENTS_PER_ROOT {return Err(StoreError(AGENT_LIMIT_REACHED.into()));}
            check_slot_room(&tx,&input.parent_agent_id,None,input.slot_budget+1)?;
            let id=Uuid::new_v4().to_string();
            let now=now_ms();
            let conv=Uuid::new_v4().to_string();
            let branch=Uuid::new_v4().to_string();
            let folder=if input.lifetime=="persistent" {Some(Uuid::new_v4().to_string())} else {None};
            let workspace = parent.workspace_id.clone();
            let depth=parent.depth+1;
            let name=input.name.trim().to_owned();
            tx.execute("INSERT INTO conversations(id,title,created_at_ms,updated_at_ms,selected_branch_id,archived,pinned,instructions,model_web_search,model_plugins,title_is_manual) VALUES(?1,?2,?3,?3,?4,0,0,NULL,1,1,1)",params![conv,name,now,branch])?;
            tx.execute("INSERT INTO branches(id,conversation_id,name,tip_message_id,created_at_ms) VALUES(?1,?2,'Main',NULL,?3)",params![branch,conv,now])?;
            if let Some(folder_id)=folder.as_deref(){
                let folder_name=agent_folder_name(&tx,if input.kind=="lead"{"Lead"}else{"Subagent"},&name)?;
                tx.execute("INSERT INTO folders(id,name,created_at_ms,memory_mode,pinned,icon,color,instructions) VALUES(?1,?2,?3,'project_only',0,'folder','slate',NULL)",params![folder_id,folder_name,now])?;
                tx.execute("INSERT INTO conversation_folders(conversation_id,folder_id) VALUES(?1,?2)",params![conv,folder_id])?;
            }
            tx.execute(&format!("INSERT INTO agents({AGENT_COLUMNS}) VALUES(?1,NULL,?2,?3,?4,?5,'active',?6,?7,?8,?9,?10,?11,?12,?13,?14,NULL,?15,?15,NULL,NULL,NULL,'[]','restricted','share')"),params![id,input.kind,input.parent_agent_id,depth,input.lifetime,name,input.instructions,conv,folder,workspace,input.model_connection_id,input.model_id,input.slot_budget,input.daily_token_budget,now])?;
            validate_slot_tree(&tx)?;
            validate_token_tree(&tx)?;
            let agent=tx.query_row(&format!("SELECT {AGENT_COLUMNS} FROM agents WHERE id=?1"),[&id],row_agent)?;
            tx.commit()?;
            Ok(agent)
        }).await
    }

    /// Creates a child, hidden conversation, optional memory folder, item assignment
    /// and audit event under one immediate transaction. The request key is scoped
    /// to its parent, so retries return the original assignment.
    pub async fn delegate_agent(
        &self,
        parent_id: String,
        input: DelegateAgent,
        parent_tools: Vec<String>,
    ) -> Result<DelegationResult, StoreError> {
        if !matches!(input.kind.as_str(), "lead" | "subagent")
            || !matches!(input.lifetime.as_str(), "ephemeral" | "persistent")
            || (input.kind == "lead" && input.lifetime != "persistent")
            || !bounded_text(&input.title, 1, 160)
            || !bounded_text(&input.goal, 1, 8000)
            || !bounded_text(&input.acceptance, 1, 4000)
            || !(0..=MAX_AGENTS_PER_ROOT).contains(&input.slot_budget)
            || input.budget_tokens.is_some_and(|budget| budget < 0)
            || input
                .budget_percent
                .is_some_and(|percent| !(1..=100).contains(&percent))
            || (input.budget_tokens.is_some() && input.budget_percent.is_some())
            || input.idempotency_key.trim().is_empty()
            || input.idempotency_key.len() > 128
            || input
                .tools_mode
                .as_deref()
                .is_some_and(|mode| !matches!(mode, "inherit" | "restricted"))
            || input
                .workspace_mode
                .as_deref()
                .is_some_and(|mode| !matches!(mode, "own" | "share" | "none"))
            || input.tools.as_ref().is_some_and(|tools| tools.len() > 128)
            || input
                .tools
                .as_ref()
                .is_some_and(|tools| tools.iter().any(|tool| tool.is_empty() || tool.len() > 64))
            || input
                .tools
                .as_ref()
                .is_some_and(|tools| tools.iter().any(|tool| !parent_tools.contains(tool)))
            || input
                .deadline_ms
                .is_some_and(|deadline| deadline <= now_ms())
        {
            return Err(StoreError(AGENT_INVALID.into()));
        }
        let workspace_mode = input.workspace_mode.as_deref().unwrap_or("own");
        if workspace_mode == "own" && input.workspace.is_none() {
            return Err(StoreError(AGENT_WORKSPACE_DESCRIPTOR_REQUIRED.into()));
        }
        if workspace_mode != "own" && input.workspace.is_some() {
            return Err(StoreError(AGENT_INVALID.into()));
        }
        let workspace_mode = workspace_mode.to_owned();
        let tools_mode = if input.tools.is_some() {
            "restricted".to_owned()
        } else {
            input
                .tools_mode
                .clone()
                .unwrap_or_else(|| "inherit".to_owned())
        };
        let effective_catalog = parent_tools.clone();
        let mut result = self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            if let Some((agent_id, item_id, state, budget_tokens, budget_percent)) = tx
                .query_row(
                    "SELECT id,delegation_item_id,state,daily_token_budget,budget_percent FROM agents WHERE parent_agent_id=?1 AND delegation_key=?2",
                    params![parent_id, input.idempotency_key],
                    |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?, row.get::<_, String>(2)?, row.get::<_, i64>(3)?, row.get::<_, Option<i64>>(4)?)),
                )
                .optional()?
            {
                let item_id = item_id.ok_or(rusqlite::Error::InvalidQuery)?;
                tx.commit()?;
                return Ok(DelegationResult { agent_id, item_id, state, budget_tokens, budget_percent, effective_tool_count: 0, removed_tools: Vec::new() });
            }
            let parent = tx
                .query_row(&format!("SELECT {AGENT_COLUMNS} FROM agents WHERE id=?1"), [&parent_id], row_agent)
                .optional()?
                .ok_or_else(|| StoreError(AGENT_UNKNOWN.into()))?;
            if parent.state != "active" {
                return Err(StoreError(STATE_INVALID.into()));
            }
            check_parent_chain(&tx, &parent.id, "__new_agent__")?;
            let parent_item: Option<(i64, i64)> = tx
                .query_row(
                    "SELECT budget_tokens,spent_tokens FROM task_items WHERE assignee_agent_id=?1 AND state IN ('queued','running') ORDER BY updated_at_ms DESC,id LIMIT 1",
                    [&parent_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            let committed_child_budget: i64 = tx.query_row(
                "SELECT COALESCE(SUM(CASE WHEN i.state IN ('queued','running') THEN i.budget_tokens ELSE i.spent_tokens END),0) FROM task_items i JOIN agents c ON c.id=i.assignee_agent_id WHERE c.parent_agent_id=?1",
                [&parent_id],
                |row| row.get(0),
            )?;
            let remaining = if let Some((budget, spent)) = parent_item {
                let reserved: i64 = tx.query_row(
                    "SELECT COALESCE(SUM(max(0,i.budget_tokens-i.spent_tokens)),0) FROM task_items i JOIN agents c ON c.id=i.assignee_agent_id WHERE c.parent_agent_id=?1 AND i.state IN ('queued','running')",
                    [&parent_id],
                    |row| row.get(0),
                )?;
                parent.daily_token_budget.min(budget).saturating_sub(spent).saturating_sub(reserved)
            } else {
                parent.daily_token_budget.saturating_sub(committed_child_budget)
            }.min(remaining_agent_allowance(&tx,&parent_id,None)?).max(0);
            let resolved = resolve_delegation_budget_for_allowance(
                &tx,
                &parent_id,
                input.budget_percent,
                input.budget_tokens,
                None,
                remaining,
            )?;
            let budget_tokens = resolved.budget_tokens;
            let usable = remaining.saturating_sub(DELEGATION_BUDGET_FLOOR);
            if budget_tokens < DELEGATION_BUDGET_FLOOR {
                let shortfall = DELEGATION_BUDGET_FLOOR - budget_tokens;
                let detail = format!("budget_floor: resolved budget {budget_tokens} has a shortfall of {shortfall} tokens below the {DELEGATION_BUDGET_FLOOR}-token floor; parent allowance is {remaining} tokens; request_key={}", input.idempotency_key);
                insert_delegation_event(&tx, &parent_id, &input.kind, &input.title, resolved.budget_percent, budget_tokens, AGENT_BUDGET_FLOOR_REFUSED, &detail)?;
                tx.commit()?;
                return Err(StoreError(format!("{AGENT_BUDGET_FLOOR_REFUSED}: {detail}")));
            }
            if budget_tokens > usable {
                let detail = format!("budget_over_allowance: resolved budget {budget_tokens} exceeds the {usable}-token child allowance after retaining the {DELEGATION_BUDGET_FLOOR}-token parent reserve; parent allowance is {remaining} tokens; request_key={}", input.idempotency_key);
                insert_delegation_event(&tx, &parent_id, &input.kind, &input.title, resolved.budget_percent, budget_tokens, "budget_over_allowance", &detail)?;
                tx.commit()?;
                return Err(StoreError(AGENT_TOKEN_BUDGET_EXCEEDED.into()));
            }
            let budget_percent = resolved.budget_percent;
            if parent.parent_agent_id.is_some()
                && input.tools.as_ref().is_some_and(|tools| tools.iter().any(|tool| !parent_tools.contains(tool)))
            {
                return Err(StoreError(AGENT_INVALID.into()));
            }
            let root = root_id(&tx, &parent.id)?.ok_or_else(|| StoreError(AGENT_CYCLE.into()))?;
            let count: i64 = tx.query_row(
                "WITH RECURSIVE tree(id) AS (SELECT id FROM agents WHERE id=?1 UNION ALL SELECT a.id FROM agents a JOIN tree t ON a.parent_agent_id=t.id) SELECT count(*) FROM tree",
                [&root], |row| row.get(0),
            )?;
            if count >= MAX_AGENTS_PER_ROOT {
                return Err(StoreError(AGENT_LIMIT_REACHED.into()));
            }
            check_slot_room(&tx,&parent_id,None,input.slot_budget+1)?;
            let id = Uuid::new_v4().to_string();
            let conversation_id = Uuid::new_v4().to_string();
            let branch_id = Uuid::new_v4().to_string();
            let folder_id = (input.lifetime == "persistent").then(|| Uuid::new_v4().to_string());
            let group_id = input.group_id.clone().unwrap_or_else(|| Uuid::new_v4().to_string());
            let item_id = input.item_id.clone().unwrap_or_else(|| Uuid::new_v4().to_string());
            let now = now_ms();
            let name = input.title.trim().to_owned();
            tx.execute("INSERT INTO conversations(id,title,created_at_ms,updated_at_ms,selected_branch_id,archived,pinned,instructions,model_web_search,model_plugins,title_is_manual) VALUES(?1,?2,?3,?3,?4,0,0,NULL,1,1,1)", params![conversation_id, name, now, branch_id])?;
            tx.execute("INSERT INTO branches(id,conversation_id,name,tip_message_id,created_at_ms) VALUES(?1,?2,'Main',NULL,?3)", params![branch_id, conversation_id, now])?;
            if let Some(folder_id) = folder_id.as_deref() {
                let folder_name = agent_folder_name(&tx, if input.kind == "lead" { "Lead" } else { "Subagent" }, &name)?;
                tx.execute("INSERT INTO folders(id,name,created_at_ms,memory_mode,pinned,icon,color,instructions) VALUES(?1,?2,?3,'project_only',0,'folder','slate',NULL)", params![folder_id, folder_name, now])?;
                tx.execute("INSERT INTO conversation_folders(conversation_id,folder_id) VALUES(?1,?2)", params![conversation_id, folder_id])?;
            }
            let workspace: Option<String> = match workspace_mode.as_str() {
                "own" => {
                    let mut descriptor = input
                        .workspace
                        .clone()
                        .ok_or_else(|| StoreError(AGENT_WORKSPACE_DESCRIPTOR_REQUIRED.into()))?;
                    if descriptor
                        .conversation_id
                        .as_deref()
                        .is_some_and(|id| id != conversation_id)
                    {
                        return Err(StoreError(AGENT_INVALID.into()));
                    }
                    descriptor.conversation_id = Some(conversation_id.clone());
                    Some(
                        super::insert_coding_workspace_row(
                            &tx,
                            &descriptor,
                            super::CODING_WORKSPACE_KIND,
                            "stopped",
                        )?
                        .id,
                    )
                }
                "share" => parent.workspace_id.clone(),
                "none" => None,
                _ => return Err(StoreError(AGENT_INVALID.into())),
            };
            let depth = parent.depth + 1;
            tx.execute(&format!("INSERT INTO agents({AGENT_COLUMNS}) VALUES(?1,NULL,?2,?3,?4,?5,'active',?6,NULL,?7,?8,?9,?10,?11,?12,?13,?14,?15,?15,NULL,NULL,NULL,'[]',?16,?17)"), params![id, input.kind, parent_id, depth, input.lifetime, name, conversation_id, folder_id, workspace, parent.model_connection_id, parent.model_id, input.slot_budget, budget_tokens, budget_percent, now, tools_mode, workspace_mode])?;
            let requested_tools = serde_json::to_string(input.tools.as_deref().unwrap_or_default()).map_err(|_| rusqlite::Error::InvalidQuery)?;
            tx.execute("UPDATE agents SET delegation_key=?2,tools_json=?3 WHERE id=?1", params![id, input.idempotency_key, requested_tools])?;
            if input.group_id.is_none() {
                tx.execute("INSERT INTO task_groups(id,lead_agent_id,parent_group_id,title,goal,state,priority,budget_tokens,created_at_ms,updated_at_ms) VALUES(?1,?2,NULL,?3,?4,'active',3,?5,?6,?6)", params![group_id, parent_id, format!("Delegated: {}", name), input.goal, budget_tokens, now])?;
            } else {
                let group_lead: Option<String> = tx.query_row("SELECT lead_agent_id FROM task_groups WHERE id=?1", [&group_id], |row| row.get(0)).optional()?;
                if group_lead.as_deref() != Some(parent_id.as_str()) { return Err(StoreError(GROUP_UNKNOWN.into())); }
            }
            if let Some(existing_item) = input.item_id.as_deref() {
                let item: Option<(String, String, Option<String>)> = tx.query_row("SELECT group_id,state,assignee_agent_id FROM task_items WHERE id=?1", [existing_item], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?))).optional()?;
                let Some((existing_group, state, assignee)) = item else { return Err(StoreError(ITEM_UNKNOWN.into())); };
                if existing_group != group_id || !matches!(state.as_str(), "proposed" | "queued") || assignee.as_deref().is_some_and(|value| value != parent_id) { return Err(StoreError(STATE_INVALID.into())); }
                tx.execute("UPDATE task_items SET title=?2,goal=?3,acceptance=?4,state='queued',assignee_agent_id=?5,budget_tokens=?6,budget_percent=?7,deadline_ms=?8,updated_at_ms=?9 WHERE id=?1", params![existing_item, name, input.goal, input.acceptance, id, budget_tokens, budget_percent, input.deadline_ms, now])?;
            } else {
                tx.execute("INSERT INTO task_items(id,group_id,parent_item_id,title,goal,acceptance,state,assignee_agent_id,budget_tokens,budget_percent,deadline_ms,created_at_ms,updated_at_ms) VALUES(?1,?2,NULL,?3,?4,?5,'queued',?6,?7,?8,?9,?10,?10)", params![item_id, group_id, name, input.goal, input.acceptance, id, budget_tokens, budget_percent, input.deadline_ms, now])?;
            }
            tx.execute("UPDATE agents SET delegation_item_id=?2 WHERE id=?1", params![id, item_id])?;
            insert_event(&tx, &group_id, Some(&item_id), Some(&parent_id), "delegated", &format!("Delegated {} to {}.", name, id), now)?;
            tx.execute("INSERT INTO agent_wakes(id,agent_id,trigger,reason,state,scheduled_for_ms,created_at_ms) VALUES(?1,?2,'task',?3,'queued',?4,?4)", params![Uuid::new_v4().to_string(), id, format!("Delegated task: {name}"), now])?;
            validate_slot_tree(&tx)?;
            validate_token_tree(&tx)?;
            tx.commit()?;
            Ok(DelegationResult { agent_id: id, item_id, state: "active".into(), budget_tokens, budget_percent, effective_tool_count: 0, removed_tools: Vec::new() })
        }).await?;
        let effective = self
            .effective_agent_tools(result.agent_id.clone(), effective_catalog)
            .await?;
        result.effective_tool_count = effective.tools.len();
        result.removed_tools = effective
            .removed
            .into_iter()
            .map(|removal| removal.id)
            .collect();
        Ok(result)
    }

    pub async fn resolve_agent_budget_request(
        &self,
        requester_agent_id: String,
        request_id: String,
        budget_tokens: Option<i64>,
        budget_percent: Option<i64>,
        rationale: String,
    ) -> Result<AgentBudgetRequestResolution, StoreError> {
        if (budget_tokens.is_none() == budget_percent.is_none())
            || budget_tokens.is_some_and(|budget| budget < 0)
            || budget_percent.is_some_and(|percent| !(1..=100).contains(&percent))
            || request_id.trim().is_empty()
            || request_id.len() > 128
            || !bounded_text(&rationale, 1, 2000)
        {
            return Err(StoreError(AGENT_INVALID.into()));
        }
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            if let Some(body) = tx.query_row(
                "SELECT body FROM agent_messages WHERE to_agent_id=?1 AND kind='answer' AND json_extract(body,'$.request_id')=?2 AND json_extract(body,'$.escalation_depth')=0 ORDER BY created_at_ms DESC LIMIT 1",
                params![requester_agent_id, request_id],
                |row| row.get::<_, String>(0),
            ).optional()? {
                let prior = serde_json::from_str::<AgentBudgetRequestResolution>(&body)
                    .map_err(|_| rusqlite::Error::InvalidQuery)?;
                tx.commit()?;
                return Ok(prior);
            }
            let target = tx.query_row(
                &format!("SELECT {AGENT_COLUMNS} FROM agents WHERE id=?1"),
                [&requester_agent_id],
                row_agent,
            ).optional()?.ok_or_else(|| StoreError(AGENT_UNKNOWN.into()))?;
            if target.state != "active" {
                return Err(StoreError(STATE_INVALID.into()));
            }
            let parent_id = target.parent_agent_id.as_deref()
                .ok_or_else(|| StoreError(AGENT_BUDGET_RAISE_REFUSED.into()))?;
            let requested = resolve_delegation_budget(
                &tx, parent_id, budget_percent, budget_tokens, Some(&requester_agent_id),
            )?;
            if requested.budget_tokens <= target.daily_token_budget {
                return Err(StoreError(AGENT_INVALID.into()));
            }
            let mut hops = vec![insert_budget_request_hop(
                &tx,
                &requester_agent_id,
                parent_id,
                &requester_agent_id,
                requested.budget_tokens,
                requested.budget_percent,
                &request_id,
                &rationale,
                0,
            )?];
            let resolved_by = grant_budget_with_escalation(
                &tx,
                &requester_agent_id,
                requested,
                0,
                &request_id,
                &rationale,
                &mut hops,
            )?;
            let granted = resolved_by.is_some();
            let result_message = if granted {
                format!("The budget request was granted at {} tokens.", requested.budget_tokens)
            } else {
                format!("No ancestor could fund the requested {} tokens; the current allocation remains {} tokens.", requested.budget_tokens, target.daily_token_budget)
            };
            let mut result = None;
            for hop in &hops {
                let response = answer_budget_request_hop(
                    &tx,
                    hop,
                    &request_id,
                    granted,
                    &result_message,
                    resolved_by.as_deref(),
                )?;
                if hop.escalation_depth == 0 {
                    result = Some(response);
                }
            }
            let result = result.ok_or(rusqlite::Error::InvalidQuery)?;
            tx.commit()?;
            Ok(result)
        }).await
    }

    pub async fn list_agent_delegation_events(
        &self,
        parent_agent_id: String,
        limit: usize,
    ) -> Result<Vec<AgentDelegationEventRecord>, StoreError> {
        let limit = limit.clamp(1, 500) as i64;
        self.call(move |connection| {
            let mut statement = connection.prepare(
                "SELECT id,parent_agent_id,requested_kind,requested_title,budget_percent,resolved_budget,reason_code,detail,created_at_ms FROM agent_delegation_events WHERE parent_agent_id=?1 ORDER BY created_at_ms DESC,id DESC LIMIT ?2",
            )?;
            statement.query_map(params![parent_agent_id, limit], |row| Ok(AgentDelegationEventRecord {
                id: row.get(0)?, parent_agent_id: row.get(1)?, requested_kind: row.get(2)?,
                requested_title: row.get(3)?, budget_percent: row.get(4)?, resolved_budget: row.get(5)?,
                reason_code: row.get(6)?, detail: row.get(7)?, created_at_ms: row.get(8)?,
            }))?.collect::<Result<Vec<_>, _>>().map_err(Into::into)
        }).await
    }

    pub async fn get_agent_for_conversation(
        &self,
        conversation_id: String,
    ) -> Result<Option<AgentRecord>, StoreError> {
        self.call(move |connection| connection.query_row(&format!("SELECT {AGENT_COLUMNS} FROM agents WHERE conversation_id=?1 OR bot_id=(SELECT id FROM bots WHERE conversation_id=?1)"), [conversation_id], row_agent).optional().map_err(Into::into)).await
    }

    pub async fn agent_can_delegate(&self, agent_id: String) -> Result<bool, StoreError> {
        self.call(move |connection| {
            let available: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM agents p WHERE p.id=?1 AND p.state='active' AND p.slot_budget>(SELECT COALESCE(sum(c.slot_budget+1),0) FROM agents c WHERE c.parent_agent_id=p.id AND c.state NOT IN ('paused','retired','archived','deleted')) AND (SELECT count(*) FROM agents c WHERE c.parent_agent_id=p.id AND c.state NOT IN ('paused','retired','archived','deleted'))<500)",
                [agent_id], |row| row.get(0),
            )?;
            Ok(available)
        }).await
    }

    pub async fn block_item_for_budget_exhaustion(
        &self,
        agent_id: String,
        item_id: String,
        spent_tokens: i64,
        requested_tokens: i64,
    ) -> Result<bool, StoreError> {
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let item: Option<(String, String)> = tx.query_row(
                "SELECT group_id,state FROM task_items WHERE id=?1 AND assignee_agent_id=?2",
                params![item_id, agent_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            ).optional()?;
            let Some((group_id, state)) = item else { return Ok(false) };
            if !matches!(state.as_str(), "queued" | "running") {
                tx.commit()?;
                return Ok(false);
            }
            let now = now_ms();
            tx.execute(
                "UPDATE task_items SET state='blocked',blocked_reason='budget_exhausted',updated_at_ms=?2 WHERE id=?1 AND state IN ('queued','running')",
                params![item_id, now],
            )?;
            insert_event(
                &tx,
                &group_id,
                Some(&item_id),
                Some(&agent_id),
                "blocked",
                &format!("Budget exhausted after {spent_tokens} tokens; requested budget was {requested_tokens} tokens."),
                now,
            )?;
            let parent_id: Option<String> = tx.query_row(
                "SELECT parent_agent_id FROM agents WHERE id=?1",
                [&agent_id],
                |row| row.get(0),
            )?;
            if let Some(parent_id) = parent_id {
                let body = serde_json::json!({
                    "request_type": "request_budget",
                    "requester_agent_id": agent_id,
                    "request": {
                        "spent_tokens": spent_tokens,
                        "requested_tokens": requested_tokens,
                        "budget_tokens": requested_tokens,
                        "rationale": "The work item was blocked because its token budget was exhausted."
                    }
                }).to_string();
                tx.execute(
                    "INSERT INTO agent_messages(id,from_agent_id,to_agent_id,group_id,item_id,kind,body,status,created_at_ms) VALUES(?1,?2,?3,?4,?5,'request',?6,'open',?7)",
                    params![Uuid::new_v4().to_string(), agent_id, parent_id, group_id, item_id, body, now],
                )?;
                enqueue_wake_in_tx(
                    &tx,
                    &parent_id,
                    "request",
                    &format!("{} requests a budget raise after spending {spent_tokens} of {requested_tokens} tokens.", agent_id),
                    now,
                )?;
            }
            tx.commit()?;
            Ok(true)
        }).await
    }

    pub async fn task_item_for_agent(
        &self,
        agent_id: String,
    ) -> Result<Option<TaskItemRecord>, StoreError> {
        self.call(move |connection| connection.query_row(&format!("SELECT {ITEM_COLUMNS} FROM task_items WHERE assignee_agent_id=?1 AND state IN ('queued','running') ORDER BY updated_at_ms DESC,id LIMIT 1"), [agent_id], row_item).optional().map_err(Into::into)).await
    }

    pub async fn get_task_item(
        &self,
        item_id: String,
    ) -> Result<Option<TaskItemRecord>, StoreError> {
        self.call(move |connection| {
            connection
                .query_row(
                    &format!("SELECT {ITEM_COLUMNS} FROM task_items WHERE id=?1"),
                    [item_id],
                    row_item,
                )
                .optional()
                .map_err(Into::into)
        })
        .await
    }

    /// Account a durable provider Usage event once and charge its work item.
    pub async fn charge_agent_usage(
        &self,
        run_id: String,
        call_index: u64,
        input_tokens: Option<u64>,
        output_tokens: Option<u64>,
    ) -> Result<bool, StoreError> {
        let call_index = i64::try_from(call_index).map_err(|_| StoreError(AGENT_INVALID.into()))?;
        if call_index <= 0 {
            return Err(StoreError(AGENT_INVALID.into()));
        }
        let input = input_tokens.unwrap_or(0).min(i64::MAX as u64) as i64;
        let output = output_tokens.unwrap_or(0).min(i64::MAX as u64) as i64;
        let cost = input.saturating_add(output);
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let item_info: Option<(String, String, Option<String>)> = tx
                .query_row(
                    "SELECT r.task_item_id,r.agent_id,i.group_id FROM runs r JOIN task_items i ON i.id=r.task_item_id WHERE r.id=?1 AND r.agent_id IS NOT NULL",
                    [&run_id],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .optional()?;
            let Some((item_id, agent_id, group_id)) = item_info else {
                tx.commit()?;
                return Ok(false);
            };
            let Some(root_agent_id)=root_id(&tx,&agent_id)? else {
                tx.commit()?;
                return Ok(false);
            };
            let now=now_ms();
            let usage_source=if input_tokens.is_some() || output_tokens.is_some() {"provider"} else {"none"};
            let inserted = tx.execute(
                "INSERT OR IGNORE INTO agent_usage_calls(run_id,call_index,item_id,agent_id,root_agent_id,group_id,work_source,day,input_tokens,output_tokens,cached_tokens,usage_source,created_at_ms) VALUES(?1,?2,?3,?4,?5,?6,'run',strftime('%Y-%m-%d',?7/1000,'unixepoch','localtime'),?8,?9,0,?10,?7)",
                params![run_id, call_index, item_id, agent_id, root_agent_id, group_id, now, input, output, usage_source],
            )?;
            if inserted == 0 {
                tx.commit()?;
                return Ok(false);
            }
            tx.execute(
                "UPDATE task_items SET spent_tokens=spent_tokens+?2 WHERE id=?1",
                params![item_id, cost],
            )?;
            tx.execute(
                "UPDATE task_groups SET spent_tokens=spent_tokens+?2 WHERE id=(SELECT group_id FROM task_items WHERE id=?1)",
                params![item_id, cost],
            )?;
            tx.execute(
                "WITH RECURSIVE ancestors(id) AS (SELECT parent_agent_id FROM agents WHERE id=?1 AND parent_agent_id IS NOT NULL UNION ALL SELECT a.parent_agent_id FROM agents a JOIN ancestors p ON a.id=p.id WHERE a.parent_agent_id IS NOT NULL) UPDATE task_items SET spent_tokens=spent_tokens+?2 WHERE assignee_agent_id IN (SELECT id FROM ancestors) AND state='running'",
                params![agent_id, cost],
            )?;
            tx.execute(
                "WITH RECURSIVE ancestors(id) AS (SELECT parent_agent_id FROM agents WHERE id=?1 AND parent_agent_id IS NOT NULL UNION ALL SELECT a.parent_agent_id FROM agents a JOIN ancestors p ON a.id=p.id WHERE a.parent_agent_id IS NOT NULL) UPDATE task_groups SET spent_tokens=spent_tokens+?2 WHERE id IN (SELECT group_id FROM task_items WHERE assignee_agent_id IN (SELECT id FROM ancestors) AND state='running')",
                params![agent_id, cost],
            )?;
            tx.commit()?;
            Ok(true)
        })
        .await
    }

    /// Recover charges when the process died after appending Usage but before
    /// updating the item ledger. The event sequence is the idempotency key.
    pub async fn reconcile_agent_usage(&self) -> Result<usize, StoreError> {
        let events = self
            .call(|connection| {
                let mut statement = connection.prepare(
                    "SELECT e.run_id,e.sequence,e.event_json FROM run_events e JOIN runs r ON r.id=e.run_id WHERE r.agent_id IS NOT NULL AND r.task_item_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM agent_usage_calls u WHERE u.run_id=e.run_id AND u.call_index=e.sequence) ORDER BY e.run_id,e.sequence",
                )?;
                statement
                    .query_map([], |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, i64>(1)?,
                            row.get::<_, String>(2)?,
                        ))
                    })?
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(Into::into)
            })
            .await?;
        let mut charged = 0;
        for (run_id, sequence, event_json) in events {
            let Ok(event) = serde_json::from_str::<eggui_core::GenerationEvent>(&event_json) else {
                continue;
            };
            if let eggui_core::GenerationEventKind::Usage {
                input_tokens,
                output_tokens,
            } = event.event
                && self
                    .charge_agent_usage(run_id, sequence as u64, input_tokens, output_tokens)
                    .await?
            {
                charged += 1;
            }
        }
        Ok(charged)
    }

    /// Put an interrupted item's in-flight assignment back on the queue only
    /// when no run for that agent remains live.
    pub async fn requeue_agent_item(
        &self,
        agent_id: String,
        item_id: String,
    ) -> Result<bool, StoreError> {
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let live_run: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM runs WHERE agent_id=?1 AND status IN ('queued','streaming'))",
                [&agent_id],
                |row| row.get(0),
            )?;
            if live_run {
                tx.commit()?;
                return Ok(false);
            }
            let group_id: Option<String> = tx
                .query_row(
                    "SELECT group_id FROM task_items WHERE id=?1 AND assignee_agent_id=?2 AND state='running'",
                    params![item_id, agent_id],
                    |row| row.get(0),
                )
                .optional()?;
            let Some(group_id) = group_id else {
                tx.commit()?;
                return Ok(false);
            };
            let now = now_ms();
            tx.execute(
                "UPDATE task_items SET state='queued',updated_at_ms=?2 WHERE id=?1 AND state='running'",
                params![item_id, now],
            )?;
            insert_event(&tx, &group_id, Some(&item_id), Some(&agent_id), "state", "Work item requeued after an interrupted agent run.", now)?;
            tx.commit()?;
            Ok(true)
        }).await
    }

    pub async fn agent_tools(&self, agent_id: String) -> Result<Vec<String>, StoreError> {
        self.call(move |connection| {
            let value: Option<String> = connection
                .query_row(
                    "SELECT tools_json FROM agents WHERE id=?1",
                    [agent_id],
                    |row| row.get(0),
                )
                .optional()?;
            Ok(value
                .and_then(|json| serde_json::from_str(&json).ok())
                .unwrap_or_default())
        })
        .await
    }

    /// Resolve one agent's tool set against the catalog already resolved for its run.
    /// The same read is used by dispatch and by the context report, so changes to a
    /// parent, catalog, or grant take effect on the next call without rewriting a child.
    pub async fn effective_agent_tools(
        &self,
        agent_id: String,
        resolved_catalog: Vec<String>,
    ) -> Result<EffectiveAgentTools, StoreError> {
        self.call(move |connection| {
            struct Policy {
                mode: String,
                lifetime: String,
                tools: Vec<String>,
                grants: HashSet<String>,
            }
            let now = now_ms();
            let mut chain = Vec::new();
            let mut current = Some(agent_id);
            let mut root_id = String::new();
            let mut seen = HashSet::new();
            while let Some(id) = current {
                if !seen.insert(id.clone()) || chain.len() >= 500 {
                    return Err(StoreError(AGENT_CYCLE.into()));
                }
                root_id = id.clone();
                let row: Option<(Option<String>, String, String, String)> = connection
                    .query_row(
                        "SELECT parent_agent_id,tools_mode,lifetime,tools_json FROM agents WHERE id=?1",
                        [&id],
                        |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?)),
                    )
                    .optional()?;
                let Some((parent, mode, lifetime, tools_json)) = row else {
                    return Err(StoreError(AGENT_UNKNOWN.into()));
                };
                let mut grants = HashSet::new();
                let mut statement = connection.prepare(
                    "SELECT capability,expires_at_ms FROM agent_grants WHERE agent_id=?1 AND capability LIKE 'tool:%' AND revoked_at_ms IS NULL",
                )?;
                for grant in statement.query_map([&id], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, Option<i64>>(1)?))
                })? {
                    let (capability, expiry) = grant?;
                    if expiry.is_none_or(|expiry| expiry > now)
                        && let Some(tool) = capability.strip_prefix("tool:")
                    {
                        grants.insert(tool.to_owned());
                    }
                }
                chain.push(Policy {
                    mode,
                    lifetime,
                    tools: serde_json::from_str(&tools_json).unwrap_or_default(),
                    grants,
                });
                current = parent;
            }
            chain.reverse();
            let resolved_set: HashSet<String> = resolved_catalog.iter().cloned().collect();
            let mut effective = resolved_set.clone();
            let mut removed = BTreeMap::<String, String>::new();
            for index in 1..chain.len() {
                let policy = &chain[index];
                let parent_effective = effective.clone();
                let inheriting = policy.mode == "inherit" && policy.tools.is_empty();
                if !inheriting {
                    let selected: HashSet<&str> = policy.tools.iter().map(String::as_str).collect();
                    for tool in &parent_effective {
                        if !selected.contains(tool.as_str()) {
                            effective.remove(tool);
                            removed.insert(tool.clone(), "excluded by this agent's explicit tools list".into());
                        }
                    }
                    for tool in &policy.tools {
                        if !resolved_set.contains(tool) {
                            removed.insert(tool.clone(), "not available on the current run surface, requirements, or owner settings".into());
                        } else if !parent_effective.contains(tool) {
                            removed.insert(tool.clone(), "not held by the immediate parent".into());
                        }
                    }
                }
                for tool in effective.iter().cloned().collect::<Vec<_>>() {
                    if is_owner_facing_tool(&tool) {
                        effective.remove(&tool);
                        removed.insert(tool, "owner-facing tools are root-only".into());
                    }
                }
                if policy.lifetime == "ephemeral" {
                    for tool in ["memory_search", "memory_open", "memory_remember"] {
                        if effective.remove(tool) {
                            removed.insert(
                                tool.into(),
                                "ephemeral agents cannot use persistent memory".into(),
                            );
                        }
                    }
                }
                // ADR-0036 D5: restoring a withheld tool needs the grant on this
                // agent and on its immediate parent, written together when the
                // parent approves. Requiring a row on every ancestor would demand
                // a grant for a tool each of them already holds by inheritance,
                // which is exactly what the decision records as unimplementable.
                for tool in &resolved_catalog {
                    let granted_here_and_by_parent =
                        policy.grants.contains(tool) && chain[index - 1].grants.contains(tool);
                    if granted_here_and_by_parent
                        && !is_owner_facing_tool(tool)
                        && !(policy.lifetime == "ephemeral"
                            && matches!(
                                tool.as_str(),
                                "memory_search" | "memory_open" | "memory_remember"
                            ))
                    {
                        effective.insert(tool.clone());
                    }
                }
                removed.retain(|tool, _| !effective.contains(tool));
            }
            for ambient in ["web_search", "fetch", "research", "mcp"] {
                if resolved_set.contains(ambient) && !is_owner_facing_tool(ambient) {
                    effective.insert(ambient.to_owned());
                    removed.remove(ambient);
                }
            }
            let bot_id: Option<String> = connection
                .query_row("SELECT bot_id FROM agents WHERE id=?1", [&root_id], |row| row.get(0))
                .optional()?
                .flatten();
            for tool in effective.iter().cloned().collect::<Vec<_>>() {
                if super::agent_grants::bot_denies_capability(
                    connection,
                    bot_id.as_deref(),
                    &format!("tool:{tool}"),
                )? {
                    effective.remove(&tool);
                    removed.insert(tool, "the owner withdrew this tool from the bot".into());
                }
            }
            let tools = resolved_catalog
                .into_iter()
                .filter(|tool| effective.contains(tool))
                .collect();
            let removed = removed
                .into_iter()
                .filter(|(tool, _)| !effective.contains(tool))
                .map(|(id, reason)| AgentToolRemoval { id, reason })
                .collect();
            Ok(EffectiveAgentTools { tools, removed })
        })
        .await
    }

    pub async fn report_agent_item(
        &self,
        agent_id: String,
        item_id: String,
        run_id: String,
        result_json: String,
    ) -> Result<AgentMessageRecord, StoreError> {
        if result_json.len() > 32 * 1024
            || serde_json::from_str::<serde_json::Value>(&result_json)
                .ok()
                .is_none_or(|value| !value.is_object())
        {
            return Err(StoreError(ITEM_INVALID.into()));
        }
        self.call(move |connection| {
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let item: Option<(String,String,String,String)> = tx.query_row("SELECT i.group_id,i.state,i.title,i.assignee_agent_id FROM task_items i WHERE i.id=?1",[&item_id],|row|Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?))).optional()?;
            let Some((group_id,state,title,assignee))=item else{return Err(StoreError(ITEM_UNKNOWN.into()));};
            if state!="running" || assignee!=agent_id {return Err(StoreError(STATE_INVALID.into()));}
            let parent_id: String=tx.query_row("SELECT parent_agent_id FROM agents WHERE id=?1",[&agent_id],|row|row.get(0))?;
            let now=now_ms();
            tx.execute("UPDATE task_items SET state='review',result_json=?2,blocked_reason=NULL,updated_at_ms=?3 WHERE id=?1 AND state='running'",params![item_id,result_json,now])?;
            tx.execute("INSERT INTO task_events(id,group_id,item_id,agent_id,kind,body,run_id,created_at_ms) VALUES(?1,?2,?3,?4,'completed',?5,?6,?7)",params![Uuid::new_v4().to_string(),group_id,item_id,agent_id,format!("{} reported a structured result for review.",title),run_id,now])?;
            let summary: String=tx.query_row("SELECT coalesce(json_extract(?1,'$.summary'),'Result ready for review.')",[&result_json],|row|row.get(0))?;
            let summary: String=summary.chars().take(16000).collect();
            let message_id=Uuid::new_v4().to_string();
            tx.execute("INSERT INTO agent_messages(id,from_agent_id,to_agent_id,group_id,item_id,kind,body,status,created_at_ms) VALUES(?1,?2,?3,?4,?5,'report',?6,'open',?7)",params![message_id,agent_id,parent_id,group_id,item_id,summary,now])?;
            tx.execute("UPDATE agents SET state='archived',archived_at_ms=?2,updated_at_ms=?2 WHERE id=?1 AND lifetime='ephemeral'",params![agent_id,now])?;
            let result=tx.query_row("SELECT id,from_agent_id,to_agent_id,group_id,item_id,kind,body,status,created_at_ms,read_at_ms,answered_at_ms FROM agent_messages WHERE id=?1",[&message_id],row_agent_message)?;
            tx.commit()?;Ok(result)
        }).await
    }

    pub async fn fail_agent_item(
        &self,
        agent_id: String,
        item_id: String,
        run_id: Option<String>,
        error_code: String,
        error_message: String,
    ) -> Result<Option<AgentMessageRecord>, StoreError> {
        let error_code = error_code.chars().take(100).collect::<String>();
        let error_message = error_message.chars().take(2000).collect::<String>();
        self.call(move |connection| {
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let item: Option<(String,String,String)> = tx.query_row("SELECT group_id,state,title FROM task_items WHERE id=?1 AND assignee_agent_id=?2",params![item_id,agent_id],|row|Ok((row.get(0)?,row.get(1)?,row.get(2)?))).optional()?;
            let Some((group_id,state,title))=item else{return Ok(None);};
            if !matches!(state.as_str(),"queued"|"running"|"blocked") {return Ok(None);}
            let parent_id: String=tx.query_row("SELECT parent_agent_id FROM agents WHERE id=?1",[&agent_id],|row|row.get(0))?;
            let now=now_ms();
            tx.execute("UPDATE task_items SET state='failed',blocked_reason=?2,updated_at_ms=?3 WHERE id=?1",params![item_id,error_message.chars().take(500).collect::<String>(),now])?;
            tx.execute("INSERT INTO task_events(id,group_id,item_id,agent_id,kind,body,run_id,created_at_ms) VALUES(?1,?2,?3,?4,'failed',?5,?6,?7)",params![Uuid::new_v4().to_string(),group_id,item_id,agent_id,format!("Agent failed ({error_code}): {}",error_message.chars().take(1500).collect::<String>()),run_id,now])?;
            let message_id=Uuid::new_v4().to_string();
            tx.execute("INSERT INTO agent_messages(id,from_agent_id,to_agent_id,group_id,item_id,kind,body,status,created_at_ms) VALUES(?1,?2,?3,?4,?5,'report',?6,'open',?7)",params![message_id,agent_id,parent_id,group_id,item_id,format!("{title}: {error_code}: {error_message}"),now])?;
            tx.execute("UPDATE agents SET state='archived',archived_at_ms=?2,updated_at_ms=?2 WHERE id=?1 AND lifetime='ephemeral'",params![agent_id,now])?;
            let result=tx.query_row("SELECT id,from_agent_id,to_agent_id,group_id,item_id,kind,body,status,created_at_ms,read_at_ms,answered_at_ms FROM agent_messages WHERE id=?1",[&message_id],row_agent_message)?;
            tx.commit()?;Ok(Some(result))
        }).await
    }

    pub async fn prune_ephemeral_agent_transcripts(
        &self,
        now: i64,
        retention_days: i64,
    ) -> Result<Vec<String>, StoreError> {
        let retention_ms = retention_days
            .clamp(1, 365)
            .saturating_mul(24 * 60 * 60 * 1000);
        self.call(move |connection| {
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let expired = {
                let mut stmt = tx.prepare(
                    "SELECT id,conversation_id,workspace_id,workspace_mode FROM agents
                     WHERE lifetime='ephemeral' AND state='archived' AND archived_at_ms<=?1
                       AND (conversation_id IS NOT NULL OR (workspace_mode='own' AND workspace_id IS NOT NULL
                         AND EXISTS (SELECT 1 FROM coding_workspaces w WHERE w.id=agents.workspace_id
                           AND w.kind='coding' AND w.deleted_at_ms IS NULL)))",
                )?;
                stmt.query_map([now.saturating_sub(retention_ms)], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, Option<String>>(1)?,
                        row.get::<_, Option<String>>(2)?,
                        row.get::<_, String>(3)?,
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()?
            };
            let mut workspaces = Vec::new();
            for (agent_id, conversation_id, workspace_id, workspace_mode) in &expired {
                if workspace_mode == "own"
                    && let Some(workspace_id) = workspace_id
                    && tx.execute("UPDATE coding_workspaces SET state='deleting',last_error=NULL WHERE id=?1 AND kind='coding' AND deleted_at_ms IS NULL",[workspace_id])? == 1
                {
                    workspaces.push(workspace_id.clone());
                }
                tx.execute("DELETE FROM agent_messages WHERE from_agent_id=?1 OR to_agent_id=?1",[agent_id])?;
                if let Some(conversation_id) = conversation_id {
                    tx.execute("DELETE FROM conversations WHERE id=?1",[conversation_id])?;
                }
            }
            tx.commit()?;Ok(workspaces)
        }).await
    }

    pub async fn cancel_agent_subtree(
        &self,
        agent_id: String,
        now: i64,
    ) -> Result<Vec<String>, StoreError> {
        self.call(move |connection| {
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let target: Option<(String,Option<String>,String)> = tx.query_row(
                "SELECT kind,bot_id,state FROM agents WHERE id=?1",
                [&agent_id],
                |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?)),
            ).optional()?;
            let Some((kind,bot_id,state))=target else{return Err(StoreError(AGENT_UNKNOWN.into()));};
            if matches!(state.as_str(),"retired"|"archived"|"deleted") {return Err(StoreError(STATE_INVALID.into()));}
            if kind=="main" {
                tx.execute("UPDATE bots SET state='retired',retired_at_ms=COALESCE(retired_at_ms,?2),updated_at_ms=?2 WHERE id=?1",params![bot_id,now])?;
            }
            let run_ids={let mut stmt=tx.prepare("WITH RECURSIVE tree(id) AS (SELECT id FROM agents WHERE id=?1 UNION ALL SELECT a.id FROM agents a JOIN tree t ON a.parent_agent_id=t.id) SELECT r.id FROM runs r JOIN tree t ON r.agent_id=t.id WHERE r.status IN ('queued','streaming')")?;stmt.query_map([&agent_id],|row|row.get::<_,String>(0))?.collect::<Result<Vec<_>,_>>()?};
            tx.execute("WITH RECURSIVE tree(id) AS (SELECT id FROM agents WHERE id=?1 UNION ALL SELECT a.id FROM agents a JOIN tree t ON a.parent_agent_id=t.id) UPDATE task_items SET state='cancelled',updated_at_ms=?2 WHERE assignee_agent_id IN (SELECT id FROM tree) AND state IN ('proposed','queued','running','blocked','review')",params![agent_id,now])?;
            tx.execute("WITH RECURSIVE tree(id) AS (SELECT id FROM agents WHERE id=?1 UNION ALL SELECT a.id FROM agents a JOIN tree t ON a.parent_agent_id=t.id) UPDATE agent_wakes SET state='cancelled',finished_at_ms=?2,error_code='cancelled',error_message='The parent agent was cancelled.' WHERE agent_id IN (SELECT id FROM tree) AND state IN ('queued','claimed','running')",params![agent_id,now])?;
            tx.execute("WITH RECURSIVE tree(id) AS (SELECT id FROM agents WHERE id=?1 UNION ALL SELECT a.id FROM agents a JOIN tree t ON a.parent_agent_id=t.id) UPDATE agent_messages SET status='closed' WHERE status='open' AND (from_agent_id IN (SELECT id FROM tree) OR to_agent_id IN (SELECT id FROM tree))",[&agent_id])?;
            tx.execute("WITH RECURSIVE tree(id) AS (SELECT id FROM agents WHERE id=?1 UNION ALL SELECT a.id FROM agents a JOIN tree t ON a.parent_agent_id=t.id) UPDATE agents SET state='archived',archived_at_ms=?2,updated_at_ms=?2 WHERE id IN (SELECT id FROM tree) AND state NOT IN ('retired','deleted','archived')",params![agent_id,now])?;
            tx.commit()?;Ok(run_ids)
        }).await
    }

    pub async fn create_agent_message(
        &self,
        from_agent_id: String,
        to_agent_id: String,
        group_id: Option<String>,
        item_id: Option<String>,
        kind: String,
        body: String,
    ) -> Result<AgentMessageRecord, StoreError> {
        if !matches!(
            kind.as_str(),
            "question" | "report" | "request" | "decision" | "note"
        ) || !bounded_text(&body, 1, 16000)
        {
            return Err(StoreError(AGENT_INVALID.into()));
        }
        self.call(move |connection| {
            let id = Uuid::new_v4().to_string(); let now = now_ms();
            connection.execute("INSERT INTO agent_messages(id,from_agent_id,to_agent_id,group_id,item_id,kind,body,status,created_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7,'open',?8)", params![id,from_agent_id,to_agent_id,group_id,item_id,kind,body.trim(),now])?;
            connection.query_row("SELECT id,from_agent_id,to_agent_id,group_id,item_id,kind,body,status,created_at_ms,read_at_ms,answered_at_ms FROM agent_messages WHERE id=?1", [&id], row_agent_message).map_err(Into::into)
        }).await
    }

    pub async fn agent_wakes_in_state(
        &self,
        state: String,
    ) -> Result<Vec<AgentWakeRecord>, StoreError> {
        if !matches!(state.as_str(), "queued" | "claimed" | "running") {
            return Err(StoreError(STATE_INVALID.into()));
        }
        self.call(move |connection| {let mut stmt=connection.prepare("SELECT id,agent_id,trigger,reason,state,scheduled_for_ms,claimed_at_ms,started_at_ms,finished_at_ms,attempts,run_id,error_code,error_message,heartbeat_at_ms,lease_token,productive,created_at_ms FROM agent_wakes WHERE state=?1 ORDER BY scheduled_for_ms,created_at_ms,id")?;stmt.query_map([state],row_agent_wake)?.collect::<Result<Vec<_>,_>>().map_err(Into::into)}).await
    }

    pub async fn active_run_for_agent(
        &self,
        agent_id: String,
    ) -> Result<Option<String>, StoreError> {
        self.call(move |connection|connection.query_row("SELECT id FROM runs WHERE agent_id=?1 AND status IN ('queued','streaming') ORDER BY created_at_ms DESC LIMIT 1",[agent_id],|row|row.get(0)).optional().map_err(Into::into)).await
    }

    pub async fn agent_wake_for_run(
        &self,
        run_id: String,
    ) -> Result<Option<AgentWakeRecord>, StoreError> {
        self.call(move |connection| connection.query_row("SELECT id,agent_id,trigger,reason,state,scheduled_for_ms,claimed_at_ms,started_at_ms,finished_at_ms,attempts,run_id,error_code,error_message,heartbeat_at_ms,lease_token,productive,created_at_ms FROM agent_wakes WHERE run_id=?1",[run_id],row_agent_wake).optional().map_err(Into::into)).await
    }

    /// The reason of the wake that is currently driving this agent, if any.
    /// Used only to rank the agent's own memory for the prompt; it is not a
    /// second copy of the wake record.
    pub async fn active_agent_wake_reason(
        &self,
        agent_id: String,
    ) -> Result<Option<String>, StoreError> {
        self.call(move |connection| {
            connection
                .query_row(
                    "SELECT reason FROM agent_wakes WHERE agent_id=?1 AND state IN ('claimed','running') ORDER BY created_at_ms DESC,id DESC LIMIT 1",
                    [agent_id],
                    |row| row.get::<_, String>(0),
                )
                .optional()
                .map_err(Into::into)
        })
        .await
    }

    pub async fn mark_agent_wake_productive(&self, run_id: String) -> Result<bool, StoreError> {
        self.call(move |connection|Ok(connection.execute("UPDATE agent_wakes SET productive=1 WHERE run_id=?1 AND state IN ('claimed','running')",[run_id])?==1)).await
    }

    pub async fn reclaim_agent_wake(
        &self,
        id: String,
        token: i64,
        requeue: bool,
        now: i64,
    ) -> Result<bool, StoreError> {
        self.call(move |connection|Ok(connection.execute("UPDATE agent_wakes SET state=CASE WHEN ?3 THEN 'queued' ELSE 'failed' END,claimed_at_ms=NULL,started_at_ms=NULL,finished_at_ms=CASE WHEN ?3 THEN NULL ELSE ?4 END,run_id=NULL,heartbeat_at_ms=NULL,error_code=CASE WHEN ?3 THEN NULL ELSE 'lost_run' END,error_message=CASE WHEN ?3 THEN NULL ELSE 'The agent wake was lost twice before it could start.' END,lease_token=lease_token+1 WHERE id=?1 AND lease_token=?2 AND state='claimed'",params![id,token,requeue,now])?==1)).await
    }

    pub async fn list_agent_messages(
        &self,
        agent_id: String,
        open_only: bool,
    ) -> Result<Vec<AgentMessageRecord>, StoreError> {
        self.call(move |connection| { let mut statement = connection.prepare("SELECT id,from_agent_id,to_agent_id,group_id,item_id,kind,body,status,created_at_ms,read_at_ms,answered_at_ms FROM agent_messages WHERE to_agent_id=?1 AND (?2=0 OR status='open') ORDER BY created_at_ms,id")?; statement.query_map(params![agent_id,open_only],row_agent_message)?.collect::<Result<Vec<_>,_>>().map_err(Into::into) }).await
    }

    /// The console's message log for one agent: what it asked, was asked,
    /// reported or requested, in both directions. The owner queue only ever
    /// shows the owner's own root questions, so this stays a tree-wide view.
    pub async fn list_agent_message_log(
        &self,
        agent_id: String,
        open_only: bool,
    ) -> Result<Vec<AgentMessageRecord>, StoreError> {
        self.call(move |connection| { let mut statement = connection.prepare("SELECT id,from_agent_id,to_agent_id,group_id,item_id,kind,body,status,created_at_ms,read_at_ms,answered_at_ms FROM agent_messages WHERE (from_agent_id=?1 OR to_agent_id=?1) AND (?2=0 OR status='open') ORDER BY created_at_ms,id")?; statement.query_map(params![agent_id,open_only],row_agent_message)?.collect::<Result<Vec<_>,_>>().map_err(Into::into) }).await
    }

    pub async fn answer_agent_message(
        &self,
        message_id: String,
        parent_id: String,
        answer: String,
    ) -> Result<AgentMessageRecord, StoreError> {
        if !bounded_text(&answer, 1, 16000) {
            return Err(StoreError(AGENT_INVALID.into()));
        }
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let original: Option<AgentMessageAnswerTarget> = tx.query_row("SELECT from_agent_id,to_agent_id,group_id,item_id,kind FROM agent_messages WHERE id=?1 AND status='open'", [&message_id], |row| Ok(AgentMessageAnswerTarget { from_agent_id: row.get(0)?, to_agent_id: row.get(1)?, group_id: row.get(2)?, item_id: row.get(3)?, kind: row.get(4)? })).optional()?;
            let Some(original) = original else { return Err(StoreError(STATE_INVALID.into())); };
            let AgentMessageAnswerTarget { from_agent_id: child_id, to_agent_id: recipient, group_id, item_id, kind } = original;
            if recipient != parent_id || kind != "question" { return Err(StoreError(STATE_INVALID.into())); }
            let now = now_ms();
            tx.execute("UPDATE agent_messages SET status='answered',answered_at_ms=?2 WHERE id=?1 AND status='open'", params![message_id,now])?;
            if let Some(item_id) = item_id.as_deref() {
                let live_run: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM runs WHERE agent_id=?1 AND status IN ('queued','streaming'))",
                    [&child_id],
                    |row| row.get(0),
                )?;
                if !live_run {
                    tx.execute(
                        "UPDATE task_items SET state='queued',updated_at_ms=?2 WHERE id=?1 AND assignee_agent_id=?3 AND state='running'",
                        params![item_id, now, child_id],
                    )?;
                }
            }
            let id = Uuid::new_v4().to_string();
            tx.execute("INSERT INTO agent_messages(id,from_agent_id,to_agent_id,group_id,item_id,kind,body,status,created_at_ms,answered_at_ms) VALUES(?1,?2,?3,?4,?5,'answer',?6,'closed',?7,?7)", params![id,parent_id,child_id,group_id,item_id,answer.trim(),now])?;
            let result = tx.query_row("SELECT id,from_agent_id,to_agent_id,group_id,item_id,kind,body,status,created_at_ms,read_at_ms,answered_at_ms FROM agent_messages WHERE id=?1", [&id], row_agent_message)?;
            tx.commit()?; Ok(result)
        }).await
    }

    pub async fn mark_agent_message_read(
        &self,
        message_id: String,
        now: i64,
    ) -> Result<bool, StoreError> {
        self.call(move |connection| {
            Ok(connection.execute(
                "UPDATE agent_messages SET read_at_ms=COALESCE(read_at_ms,?2) WHERE id=?1",
                params![message_id, now],
            )? == 1)
        })
        .await
    }

    pub async fn close_agent_message(
        &self,
        message_id: String,
        status: String,
    ) -> Result<bool, StoreError> {
        if !matches!(status.as_str(), "closed") {
            return Err(StoreError(AGENT_INVALID.into()));
        }
        self.call(move |connection| {
            Ok(connection.execute(
                "UPDATE agent_messages SET status='closed' WHERE id=?1 AND status='open'",
                [message_id],
            )? == 1)
        })
        .await
    }

    pub async fn enqueue_agent_wake(
        &self,
        agent_id: String,
        trigger: String,
        reason: String,
        scheduled_for_ms: i64,
    ) -> Result<AgentWakeRecord, StoreError> {
        if !matches!(
            trigger.as_str(),
            "task" | "question" | "report" | "request" | "timer" | "owner" | "manual"
        ) || !bounded_text(&reason, 1, 2000)
        {
            return Err(StoreError(AGENT_INVALID.into()));
        }
        self.call(move |connection| {
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let active: bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM agents WHERE id=?1 AND parent_agent_id IS NOT NULL AND state='active')",[&agent_id],|row|row.get(0))?;
            if !active { return Err(StoreError(AGENT_UNKNOWN.into())); }
            let id=enqueue_wake_in_tx(&tx,&agent_id,&trigger,&reason,scheduled_for_ms)?;
            let result=tx.query_row(AGENT_WAKE_SELECT, [&id], row_agent_wake)?; tx.commit()?; Ok(result)
        }).await
    }

    pub async fn claim_due_agent_wakes(
        &self,
        now: i64,
        max: usize,
    ) -> Result<Vec<AgentWakeRecord>, StoreError> {
        self.call(move |connection| {
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let ids={let mut stmt=tx.prepare("SELECT w.id FROM agent_wakes w JOIN agents a ON a.id=w.agent_id WHERE w.state='queued' AND w.scheduled_for_ms<=?1 AND a.state='active' AND a.parent_agent_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM runs r WHERE r.agent_id=a.id AND r.status IN ('queued','streaming')) ORDER BY w.scheduled_for_ms,w.created_at_ms,w.id LIMIT ?2")?; stmt.query_map(params![now,max.clamp(1,2) as i64],|row|row.get::<_,String>(0))?.collect::<Result<Vec<_>,_>>()?};
            let mut rows=Vec::new();
            for id in ids { tx.execute("UPDATE agent_wakes SET state='claimed',claimed_at_ms=?2,attempts=attempts+1,lease_token=lease_token+1,heartbeat_at_ms=?2 WHERE id=?1 AND state='queued'",params![id,now])?; rows.push(tx.query_row(AGENT_WAKE_SELECT,[&id],row_agent_wake)?); }
            tx.commit()?; Ok(rows)
        }).await
    }

    pub async fn start_agent_wake(
        &self,
        id: String,
        token: i64,
        run_id: String,
        now: i64,
    ) -> Result<bool, StoreError> {
        self.call(move |connection|Ok(connection.execute("UPDATE agent_wakes SET state='running',started_at_ms=?3,heartbeat_at_ms=?3,run_id=?4 WHERE id=?1 AND lease_token=?2 AND state='claimed' AND EXISTS(SELECT 1 FROM runs WHERE id=?4 AND agent_id=agent_wakes.agent_id)",params![id,token,now,run_id])?==1)).await
    }

    pub async fn heartbeat_agent_wake(
        &self,
        id: String,
        token: i64,
        now: i64,
    ) -> Result<bool, StoreError> {
        self.call(move |connection|Ok(connection.execute("UPDATE agent_wakes SET heartbeat_at_ms=?3 WHERE id=?1 AND lease_token=?2 AND state='running'",params![id,token,now])?==1)).await
    }

    pub async fn finish_agent_wake(
        &self,
        request: FinishAgentWakeRequest,
    ) -> Result<bool, StoreError> {
        let FinishAgentWakeRequest {
            id,
            token,
            state,
            run_id,
            error_code,
            error_message,
            now,
        } = request;
        if !matches!(
            state.as_str(),
            "completed" | "failed" | "cancelled" | "skipped"
        ) {
            return Err(StoreError(STATE_INVALID.into()));
        }
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let changed = tx.execute(
                "UPDATE agent_wakes SET state=?3,run_id=COALESCE(?4,run_id),error_code=?5,error_message=?6,finished_at_ms=?7 WHERE id=?1 AND lease_token=?2 AND state IN ('claimed','running')",
                params![id,token,state,run_id,error_code,error_message,now],
            )?;
            if changed == 1 && state == "completed" {
                let _ = super::agent_memory::insert_wake_episode(&tx,&id,now)?;
            }
            tx.commit()?;
            Ok(changed == 1)
        }).await
    }

    pub async fn rebind_agent_workspace(
        &self,
        id: String,
        workspace_mode: String,
        workspace: Option<NewCodingWorkspace>,
    ) -> Result<Option<(AgentRecord, Option<String>)>, StoreError> {
        if !matches!(workspace_mode.as_str(), "own" | "share" | "none")
            || (workspace_mode != "own" && workspace.is_some())
        {
            return Err(StoreError(AGENT_INVALID.into()));
        }
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let Some(agent) = tx
                .query_row(&format!("SELECT {AGENT_COLUMNS} FROM agents WHERE id=?1"), [&id], row_agent)
                .optional()?
            else {
                return Ok(None);
            };
            let parent_id = agent
                .parent_agent_id
                .as_deref()
                .ok_or_else(|| StoreError(AGENT_INVALID.into()))?;
            let parent = tx
                .query_row(&format!("SELECT {AGENT_COLUMNS} FROM agents WHERE id=?1"), [parent_id], row_agent)
                .optional()?
                .ok_or_else(|| StoreError(AGENT_UNKNOWN.into()))?;
            let now = now_ms();
            let new_workspace_id = match workspace_mode.as_str() {
                "share" => parent.workspace_id.clone(),
                "none" => None,
                "own" => {
                    let existing = match (agent.workspace_mode.as_str(), agent.workspace_id.as_deref(), agent.conversation_id.as_deref()) {
                        ("own", Some(workspace_id), Some(conversation_id)) => tx
                            .query_row(
                                "SELECT id FROM coding_workspaces WHERE id=?1 AND conversation_id=?2 AND kind='coding' AND deleted_at_ms IS NULL AND state<>'deleting'",
                                params![workspace_id, conversation_id],
                                |row| row.get::<_, String>(0),
                            )
                            .optional()?,
                        _ => None,
                    };
                    if let Some(workspace_id) = existing {
                        Some(workspace_id)
                    } else {
                        let Some(mut descriptor) = workspace.clone() else {
                            return Err(StoreError(AGENT_WORKSPACE_DESCRIPTOR_REQUIRED.into()));
                        };
                        let conversation_id = agent
                            .conversation_id
                            .as_deref()
                            .ok_or_else(|| StoreError(AGENT_INVALID.into()))?;
                        if descriptor
                            .conversation_id
                            .as_deref()
                            .is_some_and(|value| value != conversation_id)
                        {
                            return Err(StoreError(AGENT_INVALID.into()));
                        }
                        descriptor.conversation_id = Some(conversation_id.to_owned());
                        Some(
                            super::insert_coding_workspace_row(
                                &tx,
                                &descriptor,
                                super::CODING_WORKSPACE_KIND,
                                "stopped",
                            )?
                            .id,
                        )
                    }
                }
                _ => unreachable!(),
            };
            let workspace_to_delete = if agent.workspace_mode == "own"
                && agent.workspace_id != new_workspace_id
            {
                agent.workspace_id.clone()
            } else {
                None
            };
            if let Some(workspace_id) = workspace_to_delete.as_deref() {
                tx.execute(
                    "UPDATE coding_workspaces SET state='deleting',last_error=NULL WHERE id=?1 AND deleted_at_ms IS NULL",
                    [workspace_id],
                )?;
            }
            tx.execute(
                "UPDATE agents SET workspace_id=?2,workspace_mode=?3,updated_at_ms=?4 WHERE id=?1",
                params![id, new_workspace_id, workspace_mode, now],
            )?;
            let updated = tx.query_row(
                &format!("SELECT {AGENT_COLUMNS} FROM agents WHERE id=?1"),
                [&id],
                row_agent,
            )?;
            tx.commit()?;
            Ok(Some((updated, workspace_to_delete)))
        })
        .await
    }

    pub async fn update_agent(
        &self,
        id: String,
        patch: AgentPatch,
    ) -> Result<Option<AgentRecord>, StoreError> {
        if patch.name.as_ref().is_some_and(|v| !bounded_text(v, 1, 60))
            || patch
                .instructions
                .as_ref()
                .and_then(|v| v.as_ref())
                .is_some_and(|v| chars(v) > 8000)
            || patch
                .slot_budget
                .is_some_and(|v| !(0..=MAX_AGENTS_PER_ROOT).contains(&v))
            || patch.daily_token_budget.is_some_and(|v| v < 0)
            || patch
                .tools_mode
                .as_deref()
                .is_some_and(|mode| !matches!(mode, "inherit" | "restricted"))
            || patch.tools.as_ref().is_some_and(|tools| {
                tools.len() > 128 || tools.iter().any(|tool| tool.is_empty() || tool.len() > 64)
            })
        {
            return Err(StoreError(AGENT_INVALID.into()));
        }
        let tools_json = patch
            .tools
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|_| StoreError(AGENT_INVALID.into()))?;
        // Supplying a list is always an explicit restriction, even when the
        // caller also sends tools_mode="inherit".
        let tools_mode = if patch.tools.is_some() {
            Some("restricted".to_owned())
        } else {
            patch.tools_mode.clone()
        };
        let model_pair = match (&patch.model_connection_id, &patch.model_id) {
            (None, None) => None,
            (Some(None), Some(None)) => Some(None),
            (Some(Some(c)), Some(Some(m)))
                if !c.trim().is_empty()
                    && !m.trim().is_empty()
                    && c.len() <= 300
                    && chars(m) <= 300 =>
            {
                Some(Some((c.trim().to_owned(), m.trim().to_owned())))
            }
            _ if patch.model_connection_id.is_some() || patch.model_id.is_some() => {
                return Err(StoreError(AGENT_INVALID.into()));
            }
            _ => None,
        };
        self.call(move |c|{
            let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let Some(old)=tx.query_row(&format!("SELECT {AGENT_COLUMNS} FROM agents WHERE id=?1"),[&id],row_agent).optional()? else{return Ok(None)};
            if matches!(old.state.as_str(), "retired" | "archived" | "deleted") { return Err(StoreError(STATE_INVALID.into())); }
            if old.kind!="main" && patch.daily_token_budget.is_some_and(|budget|budget>old.daily_token_budget) { return Err(StoreError(AGENT_BUDGET_RAISE_REFUSED.into())); }
            let now=now_ms();
            let name=patch.name.map(|v|v.trim().to_owned());
            if old.kind=="main" {
                let mut fields=Vec::new();
                if name.is_some(){fields.push("name=?2");}
                if patch.instructions.is_some(){fields.push("instructions=?3");}
                if patch.daily_token_budget.is_some(){fields.push("daily_token_budget=?4");}
                if model_pair.is_some(){fields.push("model_connection_id=?5");fields.push("model_id=?6");}
                if !fields.is_empty(){
                    let sql=format!("UPDATE bots SET {} ,updated_at_ms=?7 WHERE id=?1",fields.join(","));
                    let model=model_pair.clone().flatten();
                    tx.execute(&sql,params![old.bot_id,name.as_deref().unwrap_or(&old.name),patch.instructions.as_ref().map(|value|value.as_deref()).unwrap_or(old.instructions.as_deref()),patch.daily_token_budget.unwrap_or(old.daily_token_budget),model.as_ref().map(|p|p.0.as_str()).or(old.model_connection_id.as_deref()),model.as_ref().map(|p|p.1.as_str()).or(old.model_id.as_deref()),now])?;
                }
            } else {
                tx.execute("UPDATE agents SET name=COALESCE(?2,name),instructions=CASE WHEN ?3=1 THEN ?4 ELSE instructions END,slot_budget=COALESCE(?5,slot_budget),daily_token_budget=COALESCE(?6,daily_token_budget),model_connection_id=CASE WHEN ?7=1 THEN ?8 ELSE model_connection_id END,model_id=CASE WHEN ?7=1 THEN ?9 ELSE model_id END,updated_at_ms=?10 WHERE id=?1",params![id,name,patch.instructions.is_some(),patch.instructions.as_ref().and_then(|v|v.as_ref()),patch.slot_budget,patch.daily_token_budget,model_pair.is_some(),model_pair.clone().flatten().as_ref().map(|p|p.0.as_str()),model_pair.clone().flatten().as_ref().map(|p|p.1.as_str()),now])?;
            }
            if let Some(mode) = tools_mode.as_deref() {
                let stored_tools = if let Some(tools) = tools_json.as_deref() {
                    tools.to_owned()
                } else if mode == "inherit" {
                    "[]".to_owned()
                } else {
                    serde_json::to_string(&old.tools).map_err(|_| StoreError(AGENT_INVALID.into()))?
                };
                tx.execute("UPDATE agents SET tools_mode=?2,tools_json=?3,updated_at_ms=?4 WHERE id=?1", params![id,mode,stored_tools,now])?;
            }
            if let Some(slot)=patch.slot_budget {
                if let Some(parent)=old.parent_agent_id.as_deref(){check_slot_room(&tx,parent,Some(&id),slot+1)?;}
                tx.execute("UPDATE agents SET slot_budget=?2,updated_at_ms=?3 WHERE id=?1",params![id,slot,now])?;
                insert_lifecycle_event(&tx, LifecycleEventInput { agent_id: &id, actor_agent_id: old.parent_agent_id.as_deref(), action: "slot_changed", from_state: Some(&old.state), to_state: Some(&old.state), body: Some("Agent slot allocation changed."), now })?;
            }
            if patch.daily_token_budget.is_some_and(|budget|budget!=old.daily_token_budget){insert_lifecycle_event(&tx, LifecycleEventInput { agent_id: &id, actor_agent_id: old.parent_agent_id.as_deref(), action: "budget_changed", from_state: Some(&old.state), to_state: Some(&old.state), body: Some("Agent token budget changed."), now })?;}
            validate_slot_tree(&tx)?;
            validate_token_tree(&tx)?;
            let agent=tx.query_row(&format!("SELECT {AGENT_COLUMNS} FROM agents WHERE id=?1"),[&id],row_agent)?;
            tx.commit()?;
            Ok(Some(agent))
        }).await
    }

    pub async fn pause_agent(&self, id: String) -> Result<Option<AgentRecord>, StoreError> {
        self.call(move |c|{
            let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let Some(agent)=tx.query_row(&format!("SELECT {AGENT_COLUMNS} FROM agents WHERE id=?1"),[&id],row_agent).optional()? else{return Ok(None)};
            if !matches!(agent.state.as_str(), "active" | "blocked") { return Err(StoreError(STATE_INVALID.into())); }
            let now=now_ms();
            if agent.kind=="main" {tx.execute("UPDATE bots SET state='paused',updated_at_ms=?2 WHERE id=?1 AND state='active'",params![agent.bot_id,now])?;}
            else {tx.execute("WITH RECURSIVE tree(id) AS (SELECT id FROM agents WHERE id=?1 UNION ALL SELECT a.id FROM agents a JOIN tree t ON a.parent_agent_id=t.id) UPDATE agents SET state='paused',updated_at_ms=?2 WHERE id IN (SELECT id FROM tree) AND state IN ('active','blocked','provisioning')",params![id,now])?;}
            let updated=tx.query_row(&format!("SELECT {AGENT_COLUMNS} FROM agents WHERE id=?1"),[&id],row_agent)?;
            insert_lifecycle_event(&tx, LifecycleEventInput { agent_id: &id, actor_agent_id: agent.parent_agent_id.as_deref(), action: "paused", from_state: Some(&agent.state), to_state: Some("paused"), body: None, now })?;
            tx.commit()?;Ok(Some(updated))
        }).await
    }

    pub async fn resume_agent(&self, id: String) -> Result<Option<AgentRecord>, StoreError> {
        self.activate_agent(id).await
    }

    pub async fn archive_agent(&self, id: String) -> Result<Option<AgentRecord>, StoreError> {
        Ok(self
            .archive_agent_with_runs(id)
            .await?
            .map(|(agent, _)| agent))
    }

    pub async fn delete_agent(&self, id: String) -> Result<bool, StoreError> {
        self.call(move |c|{
            let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let Some((kind,state,parent_id))=tx.query_row("SELECT kind,state,parent_agent_id FROM agents WHERE id=?1",[&id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,Option<String>>(2)?))).optional()? else{return Ok(false)};
            if kind=="main" || state=="deleted" {return Err(StoreError(STATE_INVALID.into()));}
            let live:bool=tx.query_row("WITH RECURSIVE tree(id) AS (SELECT id FROM agents WHERE id=?1 UNION ALL SELECT a.id FROM agents a JOIN tree t ON a.parent_agent_id=t.id) SELECT EXISTS(SELECT 1 FROM task_groups g WHERE g.lead_agent_id IN (SELECT id FROM tree) AND g.state NOT IN ('done','archived','cancelled','failed'))",[&id],|r|r.get(0))?;
            if live{return Err(StoreError(STATE_INVALID.into()));}
            let resources={let mut statement=tx.prepare("WITH RECURSIVE tree(id) AS (SELECT id FROM agents WHERE id=?1 UNION ALL SELECT a.id FROM agents a JOIN tree t ON a.parent_agent_id=t.id) SELECT id,conversation_id,folder_id FROM agents WHERE id IN (SELECT id FROM tree)")?;statement.query_map([&id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,Option<String>>(1)?,r.get::<_,Option<String>>(2)?)))?.collect::<Result<Vec<_>,_>>()?};
            let now=now_ms();
            tx.execute("WITH RECURSIVE tree(id) AS (SELECT id FROM agents WHERE id=?1 UNION ALL SELECT a.id FROM agents a JOIN tree t ON a.parent_agent_id=t.id) UPDATE agents SET state='deleted',kind='subagent',lifetime='ephemeral',folder_id=NULL,archived_at_ms=?2,updated_at_ms=?2 WHERE id IN (SELECT id FROM tree) AND state<>'deleted'",params![id,now])?;
            tx.execute("WITH RECURSIVE tree(id) AS (SELECT id FROM agents WHERE id=?1 UNION ALL SELECT a.id FROM agents a JOIN tree t ON a.parent_agent_id=t.id) UPDATE agent_wakes SET state='cancelled',finished_at_ms=?2,error_code='deleted',error_message='The agent was deleted.' WHERE agent_id IN (SELECT id FROM tree) AND state IN ('queued','claimed','running')",params![id,now])?;
            tx.execute("WITH RECURSIVE tree(id) AS (SELECT id FROM agents WHERE id=?1 UNION ALL SELECT a.id FROM agents a JOIN tree t ON a.parent_agent_id=t.id) UPDATE runs SET status='cancelled',updated_at_ms=?2 WHERE agent_id IN (SELECT id FROM tree) AND status IN ('queued','streaming')",params![id,now])?;
            tx.execute("WITH RECURSIVE tree(id) AS (SELECT id FROM agents WHERE id=?1 UNION ALL SELECT a.id FROM agents a JOIN tree t ON a.parent_agent_id=t.id) UPDATE agent_messages SET status='closed' WHERE status='open' AND (from_agent_id IN (SELECT id FROM tree) OR to_agent_id IN (SELECT id FROM tree))",[&id])?;
            insert_lifecycle_event(&tx, LifecycleEventInput { agent_id: &id, actor_agent_id: parent_id.as_deref(), action: "deleted", from_state: Some(&state), to_state: Some("deleted"), body: None, now })?;
            tx.execute("WITH RECURSIVE tree(id) AS (SELECT id FROM agents WHERE id=?1 UNION ALL SELECT a.id FROM agents a JOIN tree t ON a.parent_agent_id=t.id) DELETE FROM agent_notes WHERE author_agent_id IN (SELECT id FROM tree) OR subject_agent_id IN (SELECT id FROM tree)",[&id])?;
            for (_,conversation_id,folder_id) in resources {
                if let Some(conversation_id)=conversation_id {tx.execute("DELETE FROM conversations WHERE id=?1",[conversation_id])?;}
                if let Some(folder_id)=folder_id {tx.execute("DELETE FROM folders WHERE id=?1",[folder_id])?;}
            }
            tx.commit()?;Ok(true)
        }).await
    }

    pub async fn list_task_groups(
        &self,
        lead: Option<String>,
        state: Option<String>,
    ) -> Result<Vec<TaskGroupRecord>, StoreError> {
        if state.as_ref().is_some_and(|s| {
            !matches!(
                s.as_str(),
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
        }) {
            return Err(StoreError(STATE_INVALID.into()));
        }
        self.call(move |c|{let mut stmt=c.prepare(&format!("SELECT {GROUP_COLUMNS} FROM task_groups WHERE (?1 IS NULL OR lead_agent_id=?1) AND (?2 IS NULL OR state=?2) ORDER BY updated_at_ms DESC,id"))?;stmt.query_map(params![lead,state],row_group)?.collect::<Result<Vec<_>,_>>().map_err(Into::into)}).await
    }

    pub async fn create_task_group(
        &self,
        input: NewTaskGroup,
    ) -> Result<TaskGroupRecord, StoreError> {
        if !bounded_text(&input.title, 1, 120)
            || !bounded_text(&input.goal, 1, 8000)
            || !(1..=5).contains(&input.priority)
            || input.budget_tokens < 0
        {
            return Err(StoreError(GROUP_INVALID.into()));
        }
        self.call(move |c|{let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
            if let Some(id) = input.id.as_deref()
                && let Some(existing) = tx
                    .query_row(&format!("SELECT {GROUP_COLUMNS} FROM task_groups WHERE id=?1"), [id], row_group)
                    .optional()?
            {
                if existing.lead_agent_id != input.lead_agent_id {
                    return Err(StoreError(GROUP_INVALID.into()));
                }
                tx.commit()?;
                return Ok(existing);
            }
            let lead:Option<(String,i64)>=tx.query_row("SELECT kind,daily_token_budget FROM agents WHERE id=?1",[&input.lead_agent_id],|r|Ok((r.get(0)?,r.get(1)?))).optional()?;
            let Some((kind,token_budget))=lead else{return Err(StoreError(AGENT_UNKNOWN.into()))};
            if kind!="lead" {return Err(StoreError(GROUP_INVALID.into()));}
            if input.budget_tokens>token_budget{return Err(StoreError(AGENT_TOKEN_BUDGET_EXCEEDED.into()));}
            if let Some(parent)=input.parent_group_id.as_deref(){let valid:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM task_groups WHERE id=?1 AND lead_agent_id=?2)",params![parent,input.lead_agent_id],|r|r.get(0))?;if !valid{return Err(StoreError(GROUP_INVALID.into()));}}
            let id=input.id.unwrap_or_else(||Uuid::new_v4().to_string());let now=now_ms();
            tx.execute("INSERT INTO task_groups(id,lead_agent_id,parent_group_id,title,goal,state,priority,budget_tokens,spent_tokens,deadline_ms,created_at_ms,updated_at_ms) VALUES(?1,?2,?3,?4,?5,'proposed',?6,?7,0,?8,?9,?9)",params![id,input.lead_agent_id,input.parent_group_id,input.title.trim(),input.goal.trim(),input.priority,input.budget_tokens,input.deadline_ms,now])?;
            insert_event(&tx,&id,None,Some(&input.lead_agent_id),"created","Task group created.",now)?;
            let group=tx.query_row(&format!("SELECT {GROUP_COLUMNS} FROM task_groups WHERE id=?1"),[&id],row_group)?;tx.commit()?;Ok(group)
        }).await
    }

    pub async fn get_task_group(&self, id: String) -> Result<Option<TaskGroupDetail>, StoreError> {
        self.call(move |c|{
            let Some(group)=c.query_row(&format!("SELECT {GROUP_COLUMNS} FROM task_groups WHERE id=?1"),[&id],row_group).optional()? else{return Ok(None)};
            let mut stmt=c.prepare(&format!("SELECT {ITEM_COLUMNS} FROM task_items WHERE group_id=?1 ORDER BY created_at_ms,id"))?;
            let items=stmt.query_map([&id],row_item)?.collect::<Result<Vec<_>,_>>()?;drop(stmt);
            let mut stmt=c.prepare(&format!("SELECT {EVENT_COLUMNS} FROM task_events WHERE group_id=?1 ORDER BY created_at_ms,id LIMIT 500"))?;
            let events=stmt.query_map([&id],row_event)?.collect::<Result<Vec<_>,_>>()?;drop(stmt);
            let rollup=c.query_row("SELECT count(*),sum(state='done'),sum(state='blocked'),sum(state IN ('queued','running')),COALESCE(sum(spent_tokens),0) FROM task_items WHERE group_id=?1",[&id],|r|Ok(TaskGroupRollup{total_items:r.get(0)?,done_items:r.get::<_,Option<i64>>(1)?.unwrap_or(0),blocked_items:r.get::<_,Option<i64>>(2)?.unwrap_or(0),active_items:r.get::<_,Option<i64>>(3)?.unwrap_or(0),spent_tokens:r.get(4)?,budget_tokens:group.budget_tokens}))?;
            Ok(Some(TaskGroupDetail{group,items,events,rollup}))
        }).await
    }

    pub async fn patch_task_group(
        &self,
        id: String,
        patch: TaskGroupPatch,
    ) -> Result<Option<TaskGroupRecord>, StoreError> {
        if patch
            .title
            .as_ref()
            .is_some_and(|v| !bounded_text(v, 1, 120))
            || patch
                .goal
                .as_ref()
                .is_some_and(|v| !bounded_text(v, 1, 8000))
            || patch.priority.is_some_and(|v| !(1..=5).contains(&v))
            || patch.budget_tokens.is_some_and(|v| v < 0)
        {
            return Err(StoreError(GROUP_INVALID.into()));
        }
        self.call(move |c|{let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let old=tx.query_row(&format!("SELECT {GROUP_COLUMNS} FROM task_groups WHERE id=?1"),[&id],row_group).optional()?;let Some(old)=old else{return Ok(None)};
            if old.state=="archived" {return Err(StoreError(STATE_INVALID.into()));}
            if let Some(budget)=patch.budget_tokens{let lead_budget:i64=tx.query_row("SELECT daily_token_budget FROM agents WHERE id=?1",[&old.lead_agent_id],|r|r.get(0))?;if budget>lead_budget{return Err(StoreError(AGENT_TOKEN_BUDGET_EXCEEDED.into()));}}
            tx.execute("UPDATE task_groups SET title=COALESCE(?2,title),goal=COALESCE(?3,goal),priority=COALESCE(?4,priority),budget_tokens=COALESCE(?5,budget_tokens),deadline_ms=CASE WHEN ?6=1 THEN ?7 ELSE deadline_ms END,updated_at_ms=?8 WHERE id=?1",params![id,patch.title.map(|v|v.trim().to_owned()),patch.goal.map(|v|v.trim().to_owned()),patch.priority,patch.budget_tokens,patch.deadline_ms.is_some(),patch.deadline_ms.flatten(),now_ms()])?;
            let row=tx.query_row(&format!("SELECT {GROUP_COLUMNS} FROM task_groups WHERE id=?1"),[&id],row_group)?;tx.commit()?;Ok(Some(row))
        }).await
    }

    pub async fn transition_task_group(
        &self,
        id: String,
        to: String,
    ) -> Result<Option<TaskGroupRecord>, StoreError> {
        if !matches!(to.as_str(), "active" | "paused" | "cancelled") {
            return Err(StoreError(STATE_INVALID.into()));
        }
        self.call(move |c| {
            let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let old = tx
                .query_row(
                    &format!("SELECT {GROUP_COLUMNS} FROM task_groups WHERE id=?1"),
                    [&id],
                    row_group,
                )
                .optional()?;
            let Some(old) = old else { return Ok(None) };
            if !valid_group_transition(&old.state, &to) {
                return Err(StoreError(STATE_INVALID.into()));
            }
            let now = now_ms();
            let changed = tx.execute(
                "UPDATE task_groups SET state=?2,updated_at_ms=?3 WHERE id=?1 AND state=?4",
                params![id, to, now, old.state],
            )?;
            if changed != 1 {
                return Err(StoreError(STATE_INVALID.into()));
            }
            insert_event(
                &tx,
                &id,
                None,
                Some(&old.lead_agent_id),
                "lifecycle",
                &format!("Task group moved to {to}.")[..],
                now,
            )?;
            let row = tx.query_row(
                &format!("SELECT {GROUP_COLUMNS} FROM task_groups WHERE id=?1"),
                [&id],
                row_group,
            )?;
            tx.commit()?;
            Ok(Some(row))
        })
        .await
    }

    pub async fn cancel_task_group_with_agents(
        &self,
        id: String,
        now: i64,
    ) -> Result<Option<(TaskGroupRecord, Vec<String>)>, StoreError> {
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let old = tx
                .query_row(&format!("SELECT {GROUP_COLUMNS} FROM task_groups WHERE id=?1"), [&id], row_group)
                .optional()?;
            let Some(old) = old else { return Ok(None) };
            if !valid_group_transition(&old.state, "cancelled") {
                return Err(StoreError(STATE_INVALID.into()));
            }
            let run_ids = {
                let mut statement = tx.prepare(
                    "WITH RECURSIVE descendants(id) AS (SELECT assignee_agent_id FROM task_items WHERE group_id=?1 AND assignee_agent_id IS NOT NULL UNION SELECT a.id FROM agents a JOIN descendants d ON a.parent_agent_id=d.id) SELECT DISTINCT r.id FROM runs r WHERE r.status IN ('queued','streaming') AND (r.task_item_id IN (SELECT id FROM task_items WHERE group_id=?1) OR r.agent_id IN (SELECT id FROM descendants)) ORDER BY r.id",
                )?;
                statement
                    .query_map([&id], |row| row.get::<_, String>(0))?
                    .collect::<Result<Vec<_>, _>>()?
            };
            tx.execute(
                "WITH RECURSIVE descendants(id) AS (SELECT assignee_agent_id FROM task_items WHERE group_id=?1 AND assignee_agent_id IS NOT NULL UNION SELECT a.id FROM agents a JOIN descendants d ON a.parent_agent_id=d.id) UPDATE task_items SET state='cancelled',updated_at_ms=?2 WHERE state IN ('proposed','queued','running','blocked','review') AND (group_id=?1 OR assignee_agent_id IN (SELECT id FROM descendants))",
                params![id, now],
            )?;
            tx.execute(
                "WITH RECURSIVE descendants(id) AS (SELECT assignee_agent_id FROM task_items WHERE group_id=?1 AND assignee_agent_id IS NOT NULL UNION SELECT a.id FROM agents a JOIN descendants d ON a.parent_agent_id=d.id) UPDATE agent_wakes SET state='cancelled',finished_at_ms=?2,error_code='cancelled',error_message='The task group was cancelled.' WHERE agent_id IN (SELECT id FROM descendants) AND state IN ('queued','claimed','running')",
                params![id, now],
            )?;
            tx.execute(
                "WITH RECURSIVE descendants(id) AS (SELECT assignee_agent_id FROM task_items WHERE group_id=?1 AND assignee_agent_id IS NOT NULL UNION SELECT a.id FROM agents a JOIN descendants d ON a.parent_agent_id=d.id) UPDATE agent_messages SET status='closed' WHERE status='open' AND (from_agent_id IN (SELECT id FROM descendants) OR to_agent_id IN (SELECT id FROM descendants))",
                [&id],
            )?;
            tx.execute(
                "WITH RECURSIVE descendants(id) AS (SELECT assignee_agent_id FROM task_items WHERE group_id=?1 AND assignee_agent_id IS NOT NULL UNION SELECT a.id FROM agents a JOIN descendants d ON a.parent_agent_id=d.id) UPDATE agents SET state='archived',archived_at_ms=?2,updated_at_ms=?2 WHERE id IN (SELECT id FROM descendants) AND lifetime='ephemeral' AND state NOT IN ('retired','deleted','archived')",
                params![id, now],
            )?;
            tx.execute(
                "UPDATE task_groups SET state='cancelled',updated_at_ms=?2 WHERE id=?1 AND state=?3",
                params![id, now, old.state],
            )?;
            insert_event(
                &tx,
                &id,
                None,
                Some(&old.lead_agent_id),
                "lifecycle",
                "Task group cancelled with its delegated work.",
                now,
            )?;
            let group = tx.query_row(&format!("SELECT {GROUP_COLUMNS} FROM task_groups WHERE id=?1"), [&id], row_group)?;
            tx.commit()?;
            Ok(Some((group, run_ids)))
        })
        .await
    }

    pub async fn create_task_item(
        &self,
        group_id: String,
        input: NewTaskItem,
    ) -> Result<TaskItemRecord, StoreError> {
        if !bounded_text(&input.title, 1, 160)
            || !bounded_text(&input.goal, 1, 8000)
            || !bounded_text(&input.acceptance, 1, 4000)
            || input.budget_tokens < 0
        {
            return Err(StoreError(ITEM_INVALID.into()));
        }
        self.call(move |c|{let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;let group=tx.query_row("SELECT lead_agent_id,budget_tokens,state FROM task_groups WHERE id=?1",[&group_id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,i64>(1)?,r.get::<_,String>(2)?))).optional()?.ok_or_else(||StoreError(GROUP_UNKNOWN.into()))?;
            if matches!(group.2.as_str(),"done"|"archived"|"cancelled"|"failed"){return Err(StoreError(STATE_INVALID.into()));}
            if input.budget_tokens>group.1{return Err(StoreError(AGENT_TOKEN_BUDGET_EXCEEDED.into()));}
            if let Some(parent)=input.parent_item_id.as_deref(){let exists:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM task_items WHERE id=?1 AND group_id=?2)",params![parent,group_id],|r|r.get(0))?;if !exists{return Err(StoreError(ITEM_INVALID.into()));}}
            if let Some(assignee)=input.assignee_agent_id.as_deref(){let valid:bool=tx.query_row("WITH RECURSIVE tree(id) AS (SELECT id FROM agents WHERE id=?1 UNION ALL SELECT a.id FROM agents a JOIN tree t ON a.parent_agent_id=t.id) SELECT EXISTS(SELECT 1 FROM tree WHERE id=?2)",params![group.0,assignee],|r|r.get(0))?;if !valid{return Err(StoreError(ITEM_INVALID.into()));}}
            let id=input.id.unwrap_or_else(||Uuid::new_v4().to_string());let now=now_ms();tx.execute("INSERT INTO task_items(id,group_id,parent_item_id,title,goal,acceptance,state,assignee_agent_id,budget_tokens,spent_tokens,deadline_ms,result_json,verification,verified_by_agent_id,blocked_reason,attempts,created_at_ms,updated_at_ms) VALUES(?1,?2,?3,?4,?5,?6,'proposed',?7,?8,0,?9,NULL,'unverified',NULL,NULL,0,?10,?10)",params![id,group_id,input.parent_item_id,input.title.trim(),input.goal.trim(),input.acceptance.trim(),input.assignee_agent_id,input.budget_tokens,input.deadline_ms,now])?;
            insert_event(&tx,&group_id,Some(&id),Some(&group.0),"created","Work item created.",now)?;
            let item=tx.query_row(&format!("SELECT {ITEM_COLUMNS} FROM task_items WHERE id=?1"),[&id],row_item)?;tx.commit()?;Ok(item)
        }).await
    }

    pub async fn patch_task_item(
        &self,
        id: String,
        patch: TaskItemPatch,
    ) -> Result<Option<TaskItemRecord>, StoreError> {
        if patch
            .title
            .as_ref()
            .is_some_and(|v| !bounded_text(v, 1, 160))
            || patch
                .goal
                .as_ref()
                .is_some_and(|v| !bounded_text(v, 1, 8000))
            || patch
                .acceptance
                .as_ref()
                .is_some_and(|v| !bounded_text(v, 1, 4000))
            || patch.budget_tokens.is_some_and(|v| v < 0)
            || patch
                .blocked_reason
                .as_ref()
                .and_then(|v| v.as_ref())
                .is_some_and(|v| chars(v) > 500)
            || patch
                .result_json
                .as_ref()
                .and_then(|v| v.as_ref())
                .is_some_and(|v| v.len() > 32768)
        {
            return Err(StoreError(ITEM_INVALID.into()));
        }
        if patch.state.as_ref().is_some_and(|s| {
            !matches!(
                s.as_str(),
                "queued" | "running" | "blocked" | "review" | "done" | "cancelled" | "failed"
            )
        }) {
            return Err(StoreError(STATE_INVALID.into()));
        }
        self.call(move |c|{let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;let old=tx.query_row(&format!("SELECT {ITEM_COLUMNS} FROM task_items WHERE id=?1"),[&id],row_item).optional()?;let Some(old)=old else{return Ok(None)};
            let group_state:String=tx.query_row("SELECT state FROM task_groups WHERE id=?1",[&old.group_id],|r|r.get(0))?;if matches!(group_state.as_str(),"archived"|"cancelled"|"done"|"failed"){return Err(StoreError(STATE_INVALID.into()));}
            let group_budget:i64=tx.query_row("SELECT budget_tokens FROM task_groups WHERE id=?1",[&old.group_id],|r|r.get(0))?;
            if patch.budget_tokens.is_some_and(|v|v>group_budget){return Err(StoreError(AGENT_TOKEN_BUDGET_EXCEEDED.into()));}
            if let Some(Some(assignee))=patch.assignee_agent_id.as_ref(){let lead:String=tx.query_row("SELECT lead_agent_id FROM task_groups WHERE id=?1",[&old.group_id],|r|r.get(0))?;let valid:bool=tx.query_row("WITH RECURSIVE tree(id) AS (SELECT id FROM agents WHERE id=?1 UNION ALL SELECT a.id FROM agents a JOIN tree t ON a.parent_agent_id=t.id) SELECT EXISTS(SELECT 1 FROM tree WHERE id=?2)",params![lead,assignee],|r|r.get(0))?;if !valid{return Err(StoreError(ITEM_INVALID.into()));}}
            let new_state=patch.state.as_deref().unwrap_or(&old.state);if new_state!=old.state&&!valid_item_transition(&old.state,new_state){return Err(StoreError(STATE_INVALID.into()));}
            let now=now_ms();let result=patch.result_json.as_ref().map(|x|x.as_deref()).unwrap_or(old.result_json.as_deref());let block=patch.blocked_reason.as_ref().map(|x|x.as_deref()).unwrap_or(old.blocked_reason.as_deref());
            let changed=tx.execute("UPDATE task_items SET title=COALESCE(?2,title),goal=COALESCE(?3,goal),acceptance=COALESCE(?4,acceptance),state=?5,assignee_agent_id=CASE WHEN ?6=1 THEN ?7 ELSE assignee_agent_id END,budget_tokens=COALESCE(?8,budget_tokens),deadline_ms=CASE WHEN ?9=1 THEN ?10 ELSE deadline_ms END,blocked_reason=?11,result_json=?12,attempts=attempts+CASE WHEN ?13='running' AND state<>'running' THEN 1 ELSE 0 END,updated_at_ms=?14 WHERE id=?1 AND state=?15",params![id,patch.title.map(|v|v.trim().to_owned()),patch.goal.map(|v|v.trim().to_owned()),patch.acceptance.map(|v|v.trim().to_owned()),new_state,patch.assignee_agent_id.is_some(),patch.assignee_agent_id.flatten(),patch.budget_tokens,patch.deadline_ms.is_some(),patch.deadline_ms.flatten(),block,result,new_state,now,old.state])?;
            if changed!=1{return Err(StoreError(STATE_INVALID.into()));}
            if new_state!=old.state {let kind=match new_state{"running"=>"started","done"=>"completed","failed"=>"failed","blocked"=>"blocked",_=>"state"};let lead:String=tx.query_row("SELECT lead_agent_id FROM task_groups WHERE id=?1",[&old.group_id],|r|r.get(0))?;insert_event(&tx,&old.group_id,Some(&id),Some(&lead),kind,&format!("Work item moved to {new_state}."),now)?;}
            let row=tx.query_row(&format!("SELECT {ITEM_COLUMNS} FROM task_items WHERE id=?1"),[&id],row_item)?;tx.commit()?;Ok(Some(row))
        }).await
    }

    pub async fn list_task_events(
        &self,
        group_id: String,
        after: i64,
        limit: usize,
    ) -> Result<Vec<TaskEvent>, StoreError> {
        self.call(move |c|{let exists:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM task_groups WHERE id=?1)",[&group_id],|r|r.get(0))?;if !exists{return Err(StoreError(GROUP_UNKNOWN.into()));}let mut stmt=c.prepare(&format!("SELECT {EVENT_COLUMNS} FROM task_events WHERE group_id=?1 AND created_at_ms>?2 ORDER BY created_at_ms,id LIMIT ?3"))?;stmt.query_map(params![group_id,after,limit.clamp(1,500) as i64],row_event)?.collect::<Result<Vec<_>,_>>().map_err(Into::into)}).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NewCodingWorkspace;
    use tempfile::tempdir;

    async fn setup() -> (tempfile::TempDir, Store) {
        let dir = tempdir().unwrap();
        let store = Store::open(dir.path().join("agents.sqlite")).await.unwrap();
        (dir, store)
    }

    fn child(parent: &str, kind: &str, lifetime: &str, name: &str, slots: i64) -> NewAgent {
        NewAgent {
            kind: kind.into(),
            parent_agent_id: parent.into(),
            lifetime: lifetime.into(),
            name: name.into(),
            instructions: None,
            slot_budget: slots,
            daily_token_budget: 0,
            model_connection_id: None,
            model_id: None,
        }
    }

    async fn root_for(store: &Store, bot_id: &str) -> AgentRecord {
        store
            .list_agents(None)
            .await
            .unwrap()
            .into_iter()
            .flat_map(|node| std::iter::once(node.agent))
            .find(|agent| agent.bot_id.as_deref() == Some(bot_id))
            .unwrap()
    }

    fn delegation_request(
        kind: &str,
        title: &str,
        budget_tokens: Option<i64>,
        budget_percent: Option<i64>,
        slot_budget: i64,
        idempotency_key: &str,
    ) -> DelegateAgent {
        DelegateAgent {
            kind: kind.into(),
            lifetime: if kind == "lead" {
                "persistent"
            } else {
                "ephemeral"
            }
            .into(),
            title: title.into(),
            goal: "Perform one bounded task".into(),
            acceptance: "Report a bounded result".into(),
            tools: None,
            tools_mode: None,
            slot_budget,
            budget_tokens,
            budget_percent,
            deadline_ms: None,
            group_id: None,
            item_id: None,
            workspace_mode: Some("share".into()),
            workspace: None,
            idempotency_key: idempotency_key.into(),
        }
    }

    #[tokio::test]
    async fn schema_40_backfills_every_existing_bot_to_a_root_agent() {
        let (dir, store) = setup().await;
        let active = store
            .create_bot(Some("Backfill active".into()))
            .await
            .unwrap();
        let paused = store
            .create_bot(Some("Backfill paused".into()))
            .await
            .unwrap();
        store
            .pause_bot(paused.id.clone(), Some("owner".into()))
            .await
            .unwrap();
        store
            .create_bot(Some("Backfill retired".into()))
            .await
            .unwrap();
        let retired = store
            .list_bots()
            .await
            .unwrap()
            .into_iter()
            .find(|bot| bot.name == "Backfill retired")
            .unwrap();
        store.retire_bot(retired.id.clone()).await.unwrap();
        store.call(|connection| {
            connection.execute_batch("PRAGMA foreign_keys=OFF; DROP TRIGGER IF EXISTS memory_proposals_expiry_default; DROP TRIGGER IF EXISTS agent_usage_attribution_required; DROP TRIGGER IF EXISTS memory_episodes_embeddings_delete; DROP TRIGGER IF EXISTS memory_summary_embeddings_delete; DROP TRIGGER IF EXISTS memories_embeddings_delete; DROP TRIGGER agents_sync_bot_update; DROP TRIGGER agents_inherit_root_workspace; DROP TRIGGER agents_cleanup_owned_resources; DROP TRIGGER IF EXISTS awareness_memories_insert; DROP TRIGGER IF EXISTS awareness_memories_delete; DROP TRIGGER IF EXISTS awareness_memories_update; DROP TRIGGER IF EXISTS awareness_episodes_insert; DROP TRIGGER IF EXISTS awareness_episodes_delete; DROP TRIGGER IF EXISTS awareness_episodes_update; DROP TRIGGER IF EXISTS awareness_summaries_insert; DROP TRIGGER IF EXISTS awareness_summaries_delete; DROP TRIGGER IF EXISTS awareness_summaries_update; DROP TRIGGER IF EXISTS awareness_entities_insert; DROP TRIGGER IF EXISTS awareness_entities_delete; DROP TRIGGER IF EXISTS awareness_entities_update; DROP TRIGGER IF EXISTS awareness_folder_delete; DROP TRIGGER IF EXISTS memories_fts_v5_insert; DROP TRIGGER IF EXISTS memories_fts_v5_update; DROP TRIGGER IF EXISTS memories_fts_v5_delete; DROP TRIGGER IF EXISTS memory_entities_fts_v5_insert; DROP TRIGGER IF EXISTS memory_entities_fts_v5_delete; DROP TRIGGER IF EXISTS memory_entities_fts_v5_update; DROP TRIGGER IF EXISTS memory_unified_mapping_delete; DROP TRIGGER IF EXISTS memory_unified_fact_insert; DROP TRIGGER IF EXISTS memory_unified_fact_update; DROP TRIGGER IF EXISTS memory_unified_fact_delete; DROP TRIGGER IF EXISTS memory_unified_episode_insert; DROP TRIGGER IF EXISTS memory_unified_episode_update; DROP TRIGGER IF EXISTS memory_unified_episode_delete; DROP TRIGGER IF EXISTS memory_unified_summary_insert; DROP TRIGGER IF EXISTS memory_unified_summary_update; DROP TRIGGER IF EXISTS memory_unified_summary_delete; DROP TRIGGER IF EXISTS memory_unified_entities_insert; DROP TRIGGER IF EXISTS memory_unified_entities_delete; DROP TRIGGER IF EXISTS memory_unified_entities_update; DROP INDEX IF EXISTS messages_branch_live; DROP INDEX runs_agent; DROP INDEX runs_task_item; DROP INDEX agents_delegation_key; DROP INDEX IF EXISTS memories_recent_important; DROP INDEX IF EXISTS memory_entities_entity_memory; DROP INDEX IF EXISTS memories_cold_scan; DROP INDEX IF EXISTS memory_episodes_cold_scan; DROP INDEX IF EXISTS memory_summary_cold_scan; DROP INDEX IF EXISTS memories_cold_eligibility; DROP INDEX IF EXISTS memory_episodes_cold_eligibility; DROP INDEX IF EXISTS memory_summary_cold_eligibility; DROP INDEX IF EXISTS memories_cold_title_exact; DROP INDEX IF EXISTS memory_episodes_cold_title_exact; ALTER TABLE messages DROP COLUMN archived_at_ms; ALTER TABLE runs DROP COLUMN context_bytes; ALTER TABLE bots DROP COLUMN dream_consecutive_failures; ALTER TABLE bots DROP COLUMN dream_paused_until_ms; ALTER TABLE bots DROP COLUMN dream_notice_at_ms; ALTER TABLE bots DROP COLUMN wake_consecutive_failures; ALTER TABLE bots DROP COLUMN wake_paused_until_ms; ALTER TABLE bots DROP COLUMN wake_notice_at_ms; ALTER TABLE memory_proposals DROP COLUMN stale_reason; ALTER TABLE memory_proposals DROP COLUMN target_hash; ALTER TABLE memory_proposals DROP COLUMN expires_at_ms; ALTER TABLE mcp_tool_metadata DROP COLUMN read_only; ALTER TABLE runs DROP COLUMN agent_id; ALTER TABLE runs DROP COLUMN task_item_id; ALTER TABLE agents DROP COLUMN delegation_key; ALTER TABLE agents DROP COLUMN tools_json; ALTER TABLE agents DROP COLUMN budget_percent; ALTER TABLE agents DROP COLUMN tools_mode; ALTER TABLE agents DROP COLUMN workspace_mode; ALTER TABLE agents DROP COLUMN delegation_item_id; ALTER TABLE bot_capability_settings DROP COLUMN autonomous; ALTER TABLE bots DROP COLUMN owner_context_enabled; ALTER TABLE runs DROP COLUMN provider_id; ALTER TABLE runs DROP COLUMN provider_origin; ALTER TABLE memories DROP COLUMN cold_at_ms; ALTER TABLE memories DROP COLUMN last_cited_at_ms; ALTER TABLE memories DROP COLUMN citation_count; ALTER TABLE memories DROP COLUMN injection_count; DROP TABLE IF EXISTS memory_playbook_proposals; DROP TABLE IF EXISTS memory_playbook_runs; DROP TABLE IF EXISTS memory_playbooks; DROP TABLE IF EXISTS memory_proposal_notices; DROP TABLE IF EXISTS agent_audit_log; DROP TABLE IF EXISTS agent_grants; DROP TABLE IF EXISTS blackboard_entries; DROP TABLE IF EXISTS agent_notes; DROP TABLE IF EXISTS memory_embeddings; DROP TABLE IF EXISTS memory_episodes; DROP TABLE IF EXISTS memory_summary_nodes; DROP TABLE IF EXISTS agent_delegation_events; DROP TABLE IF EXISTS agent_lifecycle_events; DROP TABLE agent_usage_calls; DROP TABLE agent_messages; DROP TABLE agent_wakes; DROP TABLE task_events; DROP TABLE task_items; DROP TABLE task_groups; DROP TABLE agents; DROP TABLE IF EXISTS bot_capability_denials; DROP TABLE IF EXISTS bot_memory_maintenance; DROP TABLE IF EXISTS bot_memory_policy; DROP TABLE IF EXISTS memory_harness_edits; DROP TABLE IF EXISTS memory_harness_candidates; DROP TABLE IF EXISTS memory_harness_runs; DROP TABLE IF EXISTS bot_memory_profiles; DROP TABLE IF EXISTS memory_harness_profiles; DROP TABLE IF EXISTS memory_unified_index; DROP TABLE IF EXISTS memory_unified_fts; DROP TABLE IF EXISTS memory_fts_v5; DROP TABLE IF EXISTS memory_maintenance_runs; DROP TABLE IF EXISTS memory_awareness_scopes; DROP TABLE IF EXISTS memory_awareness_facets; DROP TABLE IF EXISTS memory_awareness_cursors; DROP TABLE IF EXISTS memory_awareness_state; DROP TABLE IF EXISTS run_tool_evidence; DROP TABLE IF EXISTS bot_questions; DROP TABLE IF EXISTS memory_compaction_spans; CREATE TEMP TABLE bot_wakes_before_0052 AS SELECT id,bot_id,trigger,reason,state,scheduled_for_ms,claimed_at_ms,started_at_ms,finished_at_ms,attempts,run_id,error_code,error_message,created_at_ms,heartbeat_at_ms,lease_token,productive FROM bot_wakes; DROP TABLE bot_wakes; CREATE TABLE bot_wakes (id TEXT PRIMARY KEY,bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,trigger TEXT NOT NULL CHECK(trigger IN ('timer','standing','task','notification','owner','manual','dream')),reason TEXT NOT NULL CHECK(length(reason) BETWEEN 1 AND 2000),state TEXT NOT NULL CHECK(state IN ('queued','claimed','running','completed','failed','cancelled','skipped')),scheduled_for_ms INTEGER NOT NULL,claimed_at_ms INTEGER,started_at_ms INTEGER,finished_at_ms INTEGER,attempts INTEGER NOT NULL DEFAULT 0,run_id TEXT REFERENCES runs(id) ON DELETE SET NULL,error_code TEXT,error_message TEXT,created_at_ms INTEGER NOT NULL,heartbeat_at_ms INTEGER,lease_token INTEGER NOT NULL DEFAULT 0 CHECK(lease_token >= 0),productive INTEGER NOT NULL DEFAULT 0 CHECK(productive IN (0,1))); INSERT INTO bot_wakes(id,bot_id,trigger,reason,state,scheduled_for_ms,claimed_at_ms,started_at_ms,finished_at_ms,attempts,run_id,error_code,error_message,created_at_ms,heartbeat_at_ms,lease_token,productive) SELECT id,bot_id,trigger,reason,state,scheduled_for_ms,claimed_at_ms,started_at_ms,finished_at_ms,attempts,run_id,error_code,error_message,created_at_ms,heartbeat_at_ms,lease_token,productive FROM bot_wakes_before_0052; DROP TABLE bot_wakes_before_0052; CREATE INDEX bot_wakes_due ON bot_wakes(state,scheduled_for_ms); CREATE UNIQUE INDEX bot_wakes_one_open ON bot_wakes(bot_id) WHERE state IN ('queued','claimed','running'); CREATE INDEX bot_wakes_bot_created ON bot_wakes(bot_id,created_at_ms); CREATE INDEX bot_wakes_lease ON bot_wakes(state,heartbeat_at_ms); DELETE FROM app_settings WHERE key='bot_wake_concurrency'; PRAGMA foreign_keys=ON;")?;
            connection.pragma_update(None, "user_version", 39)?;
            Ok(())
        }).await.unwrap();
        drop(store);
        let store = Store::open(dir.path().join("agents.sqlite")).await.unwrap();
        let schema_version = store
            .call(|connection| {
                connection
                    .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                    .map_err(Into::into)
            })
            .await
            .unwrap();
        assert_eq!(schema_version, crate::SCHEMA_VERSION);
        let roots = store.list_agents(None).await.unwrap();
        assert_eq!(roots.len(), 3);
        let active_root = roots
            .iter()
            .find(|node| node.agent.bot_id.as_deref() == Some(active.id.as_str()))
            .unwrap();
        let paused_root = roots
            .iter()
            .find(|node| node.agent.bot_id.as_deref() == Some(paused.id.as_str()))
            .unwrap();
        assert_eq!(active_root.agent.kind, "main");
        assert_eq!(active_root.agent.state, "active");
        assert_eq!(active_root.agent.lifetime, "persistent");
        assert_eq!(active_root.agent.parent_agent_id, None);
        assert_eq!(active_root.agent.conversation_id, None);
        assert_eq!(active_root.agent.folder_id, None);
        assert_eq!(paused_root.agent.state, "paused");
    }

    #[tokio::test]
    async fn bot_creation_keeps_root_cap_and_inserts_one_agent_atomically() {
        let (_dir, store) = setup().await;
        let first = store.create_bot(Some("Root one".into())).await.unwrap();
        let second = store.create_bot(Some("Root two".into())).await.unwrap();
        let third = store.create_bot(Some("Root three".into())).await.unwrap();
        for bot in [&first, &second, &third] {
            let root = root_for(&store, &bot.id).await;
            assert_eq!(root.kind, "main");
            assert_eq!(root.name, bot.name);
            assert_eq!(root.lifetime, "persistent");
            assert!(root.parent_agent_id.is_none());
        }
        assert_eq!(
            store
                .create_bot(Some("Root four".into()))
                .await
                .unwrap_err()
                .0,
            BOT_LIMIT_REACHED
        );
        assert_eq!(store.list_agents(None).await.unwrap().len(), 3);
    }

    #[tokio::test]
    async fn kind_parent_checks_and_cycle_refusal_are_enforced() {
        let (_dir, store) = setup().await;
        let bot = store.create_bot(Some("Check root".into())).await.unwrap();
        let root = root_for(&store, &bot.id).await;
        for (kind, parent, folder) in [
            ("main", None::<String>, None::<String>),
            ("lead", None, None),
        ] {
            let result = store.call(move |c| {
                c.execute("INSERT INTO agents(id,kind,parent_agent_id,lifetime,state,name,folder_id,created_at_ms,updated_at_ms) VALUES('invalid-agent',?1,?2,'persistent','active','Invalid',?3,1,1)",params![kind,parent,folder])?;
                Ok(())
            }).await;
            assert!(result.is_err());
        }
        let cycle = store
            .call({
                let id = root.id.clone();
                move |c| check_parent_chain(c, &id, &id)
            })
            .await
            .unwrap_err();
        assert_eq!(cycle.0, AGENT_CYCLE);
        assert!(
            store
                .get_agent("missing-agent".into())
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn active_descendant_slots_are_reserved_pause_frees_them_and_resume_rechecks() {
        let (_dir, store) = setup().await;
        let bot = store.create_bot(Some("Slot root".into())).await.unwrap();
        let root = root_for(&store, &bot.id).await;
        store
            .update_agent(
                root.id.clone(),
                AgentPatch {
                    slot_budget: Some(3),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let first = store
            .create_agent(child(&root.id, "lead", "persistent", "Lead one", 1))
            .await
            .unwrap();
        let tree = store.list_agents(Some(root.id.clone())).await.unwrap();
        assert_eq!(tree[0].slots_used, 2);
        assert_eq!(tree[0].slots_available, 1);
        assert_eq!(
            store
                .create_agent(child(&root.id, "lead", "persistent", "Too many", 1))
                .await
                .unwrap_err()
                .0,
            SLOT_BUDGET_EXCEEDED
        );
        store.pause_agent(first.id.clone()).await.unwrap();
        let second = store
            .create_agent(child(&root.id, "lead", "persistent", "Lead two", 1))
            .await
            .unwrap();
        assert_eq!(
            store.list_agents(Some(root.id.clone())).await.unwrap()[0].slots_used,
            2
        );
        assert_eq!(
            store.resume_agent(first.id).await.unwrap_err().0,
            SLOT_BUDGET_EXCEEDED
        );
        assert_eq!(
            store.get_agent(second.id).await.unwrap().unwrap().state,
            "active"
        );
    }

    #[tokio::test]
    async fn groups_items_events_transitions_archive_and_delete_guard_work() {
        let (_dir, store) = setup().await;
        let bot = store.create_bot(Some("Work root".into())).await.unwrap();
        let root = root_for(&store, &bot.id).await;
        store
            .update_agent(
                root.id.clone(),
                AgentPatch {
                    slot_budget: Some(5),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let lead = store
            .create_agent(child(&root.id, "lead", "persistent", "Work lead", 2))
            .await
            .unwrap();
        let lead_conversation = lead.conversation_id.clone().unwrap();
        let lead_folder = lead.folder_id.clone().unwrap();
        let group = store
            .create_task_group(NewTaskGroup {
                id: Some("group-idempotency".into()),
                lead_agent_id: lead.id.clone(),
                parent_group_id: None,
                title: "Ship work".into(),
                goal: "Complete scoped work".into(),
                priority: 2,
                budget_tokens: 0,
                deadline_ms: None,
            })
            .await
            .unwrap();
        let duplicate = store
            .create_task_group(NewTaskGroup {
                id: Some(group.id.clone()),
                lead_agent_id: lead.id.clone(),
                parent_group_id: None,
                title: "Ignored retry".into(),
                goal: "Same key".into(),
                priority: 3,
                budget_tokens: 0,
                deadline_ms: None,
            })
            .await
            .unwrap();
        assert_eq!(duplicate.id, group.id);
        let active = store
            .transition_task_group(group.id.clone(), "active".into())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(active.state, "active");
        let item = store
            .create_task_item(
                group.id.clone(),
                NewTaskItem {
                    id: None,
                    parent_item_id: None,
                    title: "One item".into(),
                    goal: "Do it".into(),
                    acceptance: "Pass".into(),
                    assignee_agent_id: Some(lead.id.clone()),
                    budget_tokens: 0,
                    deadline_ms: None,
                },
            )
            .await
            .unwrap();
        assert_eq!(
            store
                .patch_task_item(
                    item.id.clone(),
                    TaskItemPatch {
                        state: Some("running".into()),
                        ..Default::default()
                    }
                )
                .await
                .unwrap_err()
                .0,
            STATE_INVALID
        );
        for state in ["queued", "running", "review", "done"] {
            store
                .patch_task_item(
                    item.id.clone(),
                    TaskItemPatch {
                        state: Some(state.into()),
                        ..Default::default()
                    },
                )
                .await
                .unwrap();
        }
        let detail = store
            .get_task_group(group.id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(detail.items[0].state, "done");
        assert_eq!(detail.rollup.done_items, 1);
        assert!(detail.events.len() >= 6);
        assert_eq!(
            store.delete_agent(lead.id.clone()).await.unwrap_err().0,
            STATE_INVALID
        );
        store
            .transition_task_group(group.id.clone(), "cancelled".into())
            .await
            .unwrap();
        let archived = store.archive_agent(lead.id.clone()).await.unwrap().unwrap();
        assert_eq!(archived.state, "archived");
        assert!(store.delete_agent(lead.id.clone()).await.unwrap());
        assert!(store.get_agent(lead.id).await.unwrap().is_none());
        assert!(
            store
                .get_conversation(lead_conversation)
                .await
                .unwrap()
                .is_none()
        );
        assert!(!store.agent_for_folder(lead_folder).await.unwrap());
    }

    #[tokio::test]
    async fn a_retired_or_archived_agent_is_restorable_and_a_retired_bot_is_re_enlisted() {
        let (_dir, store) = setup().await;
        let bot = store.create_bot(Some("Restore root".into())).await.unwrap();
        let root = root_for(&store, &bot.id).await;
        store
            .update_agent(
                root.id.clone(),
                AgentPatch {
                    slot_budget: Some(10),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let lead = store
            .create_agent(child(&root.id, "lead", "persistent", "Restore lead", 2))
            .await
            .unwrap();
        let producer = store
            .create_agent(child(
                &lead.id,
                "subagent",
                "ephemeral",
                "Restore producer",
                0,
            ))
            .await
            .unwrap();

        // Archiving a lead archives the subtree with it.
        store
            .archive_agent_with_runs(lead.id.clone())
            .await
            .unwrap();
        assert_eq!(
            store
                .get_agent(lead.id.clone())
                .await
                .unwrap()
                .unwrap()
                .state,
            "archived"
        );
        assert_eq!(
            store
                .get_agent(producer.id.clone())
                .await
                .unwrap()
                .unwrap()
                .state,
            "archived"
        );

        // A restore brings the agent, and the agents archived with it, back.
        let restored = store.restore_agent(lead.id.clone()).await.unwrap().unwrap();
        assert_eq!(restored.state, "active");
        assert_eq!(
            store
                .get_agent(producer.id.clone())
                .await
                .unwrap()
                .unwrap()
                .state,
            "active"
        );
        let lead_id = lead.id.clone();
        let events: Vec<String> = store
            .call(move |connection| {
                let mut statement = connection.prepare(
                    "SELECT action FROM agent_lifecycle_events WHERE agent_id=?1 ORDER BY created_at_ms",
                )?;
                let rows = statement
                    .query_map([&lead_id], |row| row.get::<_, String>(0))?
                    .collect::<Result<Vec<String>, _>>()?;
                Ok(rows)
            })
            .await
            .unwrap();
        assert!(events.iter().any(|action| action == "restored"));

        // A retired bot is restored through the bot path.
        store.retire_bot(bot.id.clone()).await.unwrap();
        assert_eq!(root_for(&store, &bot.id).await.state, "retired");
        let restored_root = store.restore_agent(root.id.clone()).await.unwrap().unwrap();
        assert_eq!(restored_root.state, "active");
        let bots = store.list_bots().await.unwrap();
        assert_eq!(
            bots.iter().find(|entry| entry.id == bot.id).unwrap().state,
            "active"
        );

        // A restore under a parent that is not live again is refused, and the
        // refusal says what the owner has to do.
        store
            .archive_agent_with_runs(root.id.clone())
            .await
            .unwrap();
        assert_eq!(
            store.restore_agent(lead.id.clone()).await.unwrap_err().0,
            AGENT_RESTORE_REFUSED
        );
        // Restoring the root brings the archived agents back with it.
        let restored_root = store.restore_agent(root.id.clone()).await.unwrap().unwrap();
        assert_eq!(restored_root.state, "active");
        assert_eq!(
            store
                .get_agent(lead.id.clone())
                .await
                .unwrap()
                .unwrap()
                .state,
            "active"
        );
        assert_eq!(
            store
                .get_agent(producer.id.clone())
                .await
                .unwrap()
                .unwrap()
                .state,
            "active"
        );
    }

    #[tokio::test]
    async fn root_delete_cascades_descendants_and_their_hidden_resources() {
        let (_dir, store) = setup().await;
        let bot = store.create_bot(Some("Cascade root".into())).await.unwrap();
        let root = root_for(&store, &bot.id).await;
        store
            .update_agent(
                root.id.clone(),
                AgentPatch {
                    slot_budget: Some(10),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let lead = store
            .create_agent(child(&root.id, "lead", "persistent", "Cascade lead", 2))
            .await
            .unwrap();
        let child_agent = store
            .create_agent(child(&lead.id, "subagent", "ephemeral", "Ephemeral", 0))
            .await
            .unwrap();
        let group = store
            .create_task_group(NewTaskGroup {
                id: None,
                lead_agent_id: lead.id.clone(),
                parent_group_id: None,
                title: "Cascade group".into(),
                goal: "Cascade all".into(),
                priority: 3,
                budget_tokens: 0,
                deadline_ms: None,
            })
            .await
            .unwrap();
        let lead_conversation = lead.conversation_id.clone().unwrap();
        store
            .call(move |c| {
                c.execute("DELETE FROM bots WHERE id=?1", [bot.id])?;
                Ok(())
            })
            .await
            .unwrap();
        assert!(store.list_agents(None).await.unwrap().is_empty());
        assert!(store.get_task_group(group.id).await.unwrap().is_none());
        assert!(
            store
                .get_conversation(lead_conversation)
                .await
                .unwrap()
                .is_none()
        );
        assert!(store.get_agent(child_agent.id).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn agent_chats_and_folders_are_hidden_from_recents_projects_and_search() {
        let (_dir, store) = setup().await;
        let bot = store.create_bot(Some("Hidden root".into())).await.unwrap();
        let root = root_for(&store, &bot.id).await;
        store
            .update_agent(
                root.id.clone(),
                AgentPatch {
                    slot_budget: Some(3),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let lead = store
            .create_agent(child(&root.id, "lead", "persistent", "Hidden lead", 0))
            .await
            .unwrap();
        let normal = store.create_conversation().await.unwrap();
        let hidden = lead.conversation_id.clone().unwrap();
        let hidden_folder = lead.folder_id.clone().unwrap();
        let bot_conversation = bot.conversation_id.clone();
        let hidden_for_sql = hidden.clone();
        let normal_for_sql = normal.id.clone();
        store.call(move |c|{
            for (conversation,message) in [(hidden_for_sql,"message-hidden"),(normal_for_sql,"message-normal")] {
                let branch_id:String=c.query_row("SELECT selected_branch_id FROM conversations WHERE id=?1",[&conversation],|r|r.get(0))?;
                c.execute("INSERT INTO messages(id,conversation_id,branch_id,parent_id,role,content_json,created_at_ms) VALUES(?1,?2,?3,NULL,'user','[]',1)",params![message,conversation,branch_id])?;
                c.execute("INSERT INTO message_fts(message_id,conversation_id,branch_id,role,title,content) VALUES(?1,?2,?3,'user','', 'a002needle')",params![message,conversation,branch_id])?;
            }
            Ok(())
        }).await.unwrap();
        let recents = store
            .list_conversations_filtered(100, 0, true)
            .await
            .unwrap();
        assert!(recents.iter().any(|c| c.id == normal.id));
        assert!(
            !recents
                .iter()
                .any(|c| c.id == hidden || c.id == bot_conversation)
        );
        assert!(
            store
                .list_conversations_in_folder(hidden_folder.clone(), 20, 0)
                .await
                .unwrap()
                .is_empty()
        );
        assert!(
            !store
                .list_folders()
                .await
                .unwrap()
                .iter()
                .any(|folder| folder.id == hidden_folder)
        );
        assert!(store.agent_for_conversation(hidden.clone()).await.unwrap());
        assert!(store.agent_for_folder(hidden_folder.clone()).await.unwrap());
        assert!(store.delete_folder(hidden_folder).await.is_err());
        let results = store
            .search_messages("a002needle".into(), 20, 0, true)
            .await
            .unwrap();
        assert!(
            results
                .iter()
                .any(|result| result.conversation_id == normal.id)
        );
        assert!(
            !results.iter().any(|result| result.conversation_id == hidden
                || result.conversation_id == bot_conversation)
        );
    }

    #[tokio::test]
    async fn delegation_is_atomic_idempotent_and_attenuates_slots_budgets_and_tools() {
        let (_dir, store) = setup().await;
        let bot = store
            .create_bot(Some("Delegation root".into()))
            .await
            .unwrap();
        let root = root_for(&store, &bot.id).await;
        store
            .update_agent(
                root.id.clone(),
                AgentPatch {
                    slot_budget: Some(10),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let request = DelegateAgent {
            kind: "lead".into(),
            lifetime: "persistent".into(),
            title: "Lead".into(),
            goal: "Coordinate the work".into(),
            acceptance: "A result is reported".into(),
            tools: Some(vec!["web_search".into()]),
            tools_mode: None,
            slot_budget: 2,
            budget_tokens: Some(1_000_000),

            budget_percent: None,
            deadline_ms: None,
            group_id: None,
            item_id: None,
            workspace_mode: Some("share".into()),
            workspace: None,
            idempotency_key: "root-key-1".into(),
        };
        let lead = store
            .delegate_agent(root.id.clone(), request.clone(), vec!["web_search".into()])
            .await
            .unwrap();
        let duplicate = store
            .delegate_agent(root.id.clone(), request, vec!["web_search".into()])
            .await
            .unwrap();
        assert_eq!(lead, duplicate);
        let queued = store.agent_wakes_in_state("queued".into()).await.unwrap();
        assert_eq!(
            queued
                .iter()
                .filter(|wake| wake.agent_id == lead.agent_id)
                .count(),
            1
        );
        let child = store
            .delegate_agent(
                lead.agent_id.clone(),
                DelegateAgent {
                    kind: "subagent".into(),
                    lifetime: "ephemeral".into(),
                    title: "Ephemeral".into(),
                    goal: "Inspect one thing".into(),
                    acceptance: "Evidence is attached".into(),
                    tools: Some(vec!["web_search".into()]),
                    tools_mode: None,
                    slot_budget: 0,
                    budget_tokens: Some(250_000),

                    budget_percent: None,
                    deadline_ms: None,
                    group_id: None,
                    item_id: None,
                    workspace_mode: Some("share".into()),
                    workspace: None,
                    idempotency_key: "lead-key-1".into(),
                },
                vec!["web_search".into()],
            )
            .await
            .unwrap();
        let child_record = store
            .get_agent(child.agent_id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(child_record.lifetime, "ephemeral");
        assert!(child_record.folder_id.is_none());
        assert_eq!(
            store.agent_tools(child.agent_id.clone()).await.unwrap(),
            vec!["web_search"]
        );
        let parent = store.get_agent(root.id.clone()).await.unwrap().unwrap();
        assert_eq!(
            store
                .delegate_agent(
                    root.id.clone(),
                    DelegateAgent {
                        kind: "lead".into(),
                        lifetime: "persistent".into(),
                        title: "Too costly".into(),
                        goal: "No".into(),
                        acceptance: "No".into(),
                        tools: Some(vec![]),
                        tools_mode: None,
                        slot_budget: 0,
                        budget_tokens: Some(parent.daily_token_budget + 1),

                        budget_percent: None,
                        deadline_ms: None,
                        group_id: None,
                        item_id: None,
                        workspace_mode: Some("share".into()),
                        workspace: None,
                        idempotency_key: "budget-refusal".into(),
                    },
                    vec![]
                )
                .await
                .unwrap_err()
                .0,
            AGENT_TOKEN_BUDGET_EXCEEDED
        );
        assert_eq!(
            store
                .delegate_agent(
                    root.id.clone(),
                    DelegateAgent {
                        kind: "lead".into(),
                        lifetime: "persistent".into(),
                        title: "Beyond remaining".into(),
                        goal: "No".into(),
                        acceptance: "No".into(),
                        tools: Some(vec![]),
                        tools_mode: None,
                        slot_budget: 0,
                        budget_tokens: Some(parent.daily_token_budget - 1),

                        budget_percent: None,
                        deadline_ms: None,
                        group_id: None,
                        item_id: None,
                        workspace_mode: Some("share".into()),
                        workspace: None,
                        idempotency_key: "remaining-budget-refusal".into(),
                    },
                    vec![]
                )
                .await
                .unwrap_err()
                .0,
            AGENT_TOKEN_BUDGET_EXCEEDED
        );
        assert_eq!(
            store
                .delegate_agent(
                    root.id,
                    DelegateAgent {
                        kind: "lead".into(),
                        lifetime: "persistent".into(),
                        title: "Too many slots".into(),
                        goal: "No".into(),
                        acceptance: "No".into(),
                        tools: Some(vec![]),
                        tools_mode: None,
                        slot_budget: 10,
                        budget_tokens: Some(250_000),

                        budget_percent: None,
                        deadline_ms: None,
                        group_id: None,
                        item_id: None,
                        workspace_mode: Some("share".into()),
                        workspace: None,
                        idempotency_key: "slot-refusal".into(),
                    },
                    vec![]
                )
                .await
                .unwrap_err()
                .0,
            SLOT_BUDGET_EXCEEDED
        );
    }

    #[test]
    fn migration_58_keeps_existing_agents_restricted_by_default() {
        let connection = rusqlite::Connection::open_in_memory().unwrap();
        connection
            .execute_batch(
                "CREATE TABLE agents(id TEXT PRIMARY KEY,tools_json TEXT NOT NULL);
                 INSERT INTO agents VALUES('old-root','[]'),('old-child','[]');",
            )
            .unwrap();
        connection
            .execute_batch(include_str!("../migrations/0058_agent_tools_mode.sql"))
            .unwrap();
        for id in ["old-root", "old-child"] {
            let mode: String = connection
                .query_row("SELECT tools_mode FROM agents WHERE id=?1", [id], |row| {
                    row.get(0)
                })
                .unwrap();
            assert_eq!(mode, "restricted", "historical row {id}");
        }
        let version: i64 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, 58);
    }

    #[tokio::test]
    async fn a_root_with_an_empty_stored_list_reports_the_whole_resolved_catalog() {
        let (_dir, store) = setup().await;
        let bot = store.create_bot(Some("Root policy".into())).await.unwrap();
        let root = root_for(&store, &bot.id).await;
        assert!(root.tools.is_empty(), "a root stores no tool list");
        assert_eq!(
            root.tools_mode, "restricted",
            "and it carries the historical mode"
        );
        // The live root stores tools_json='[]'. Dispatch ignores that list for a
        // root, so resolution must start from the catalog rather than from the
        // stored list, or every root would be reported as holding nothing.
        let catalog = vec![
            "workspace_exec".to_owned(),
            "browser_navigate".to_owned(),
            "memory_search".to_owned(),
            "ask_question".to_owned(),
        ];
        let policy = store
            .effective_agent_tools(root.id, catalog.clone())
            .await
            .unwrap();
        assert_eq!(policy.tools, catalog);
        assert!(policy.removed.is_empty());
    }

    #[tokio::test]
    async fn delegated_tools_inherit_with_surface_limits_and_root_only_exclusions() {
        let (_dir, store) = setup().await;
        let bot = store
            .create_bot(Some("Tool policy root".into()))
            .await
            .unwrap();
        let root = root_for(&store, &bot.id).await;
        store
            .update_agent(
                root.id.clone(),
                AgentPatch {
                    slot_budget: Some(8),
                    daily_token_budget: Some(10_000_000),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let parent_catalog = vec![
            "workspace_exec".to_owned(),
            "browser_navigate".to_owned(),
            "memory_search".to_owned(),
            "ask_question".to_owned(),
            "notify_owner".to_owned(),
            "memory_manage".to_owned(),
            "set_bot_name".to_owned(),
        ];
        let inherited = store
            .delegate_agent(
                root.id.clone(),
                delegation_request(
                    "lead",
                    "Inherited lead",
                    Some(1_000_000),
                    None,
                    0,
                    "tools-inherit",
                ),
                parent_catalog.clone(),
            )
            .await
            .unwrap();
        let inherited_record = store
            .get_agent(inherited.agent_id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(inherited_record.tools_mode, "inherit");
        assert!(inherited_record.tools.is_empty());
        assert_eq!(inherited.effective_tool_count, 3);

        let child_surface = vec![
            "workspace_exec".to_owned(),
            "memory_search".to_owned(),
            "ask_question".to_owned(),
            "notify_owner".to_owned(),
            "memory_manage".to_owned(),
            "set_bot_name".to_owned(),
        ];
        let policy = store
            .effective_agent_tools(inherited.agent_id.clone(), child_surface.clone())
            .await
            .unwrap();
        assert_eq!(policy.tools, ["workspace_exec", "memory_search"]);
        for owner_tool in [
            "ask_question",
            "notify_owner",
            "memory_manage",
            "set_bot_name",
        ] {
            assert!(
                policy.removed.iter().any(|removed| {
                    removed.id == owner_tool && removed.reason.contains("root-only")
                }),
                "missing root-only removal for {owner_tool}"
            );
        }

        let mut explicit = delegation_request(
            "lead",
            "Explicit lead",
            Some(1_000_000),
            None,
            0,
            "tools-restricted",
        );
        explicit.tools = Some(vec![
            "workspace_exec".into(),
            "browser_navigate".into(),
            "ask_question".into(),
            "notify_owner".into(),
            "memory_manage".into(),
            "set_bot_name".into(),
        ]);
        explicit.tools_mode = Some("inherit".into());
        let restricted = store
            .delegate_agent(root.id, explicit, parent_catalog)
            .await
            .unwrap();
        let restricted_record = store
            .get_agent(restricted.agent_id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(restricted_record.tools_mode, "restricted");
        let policy = store
            .effective_agent_tools(restricted.agent_id, child_surface)
            .await
            .unwrap();
        assert_eq!(policy.tools, ["workspace_exec"]);
        assert!(policy.removed.iter().any(|removed| {
            removed.id == "browser_navigate" && removed.reason.contains("not available")
        }));
        assert!(policy.removed.iter().any(|removed| {
            removed.id == "ask_question" && removed.reason.contains("root-only")
        }));
    }

    #[tokio::test]
    async fn tool_grants_restore_a_tool_for_the_agent_and_its_immediate_parent() {
        let (_dir, store) = setup().await;
        let bot = store
            .create_bot(Some("Tool grant root".into()))
            .await
            .unwrap();
        let root = root_for(&store, &bot.id).await;
        store
            .update_agent(
                root.id.clone(),
                AgentPatch {
                    slot_budget: Some(8),
                    daily_token_budget: Some(10_000_000),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let catalog = vec!["workspace_exec".to_owned()];
        let mut withheld = delegation_request(
            "lead",
            "Withheld lead",
            Some(2_000_000),
            None,
            2,
            "tool-grant-lead",
        );
        withheld.tools = Some(Vec::new());
        let lead = store
            .delegate_agent(root.id.clone(), withheld, catalog.clone())
            .await
            .unwrap();
        let child = store
            .delegate_agent(
                lead.agent_id.clone(),
                delegation_request(
                    "subagent",
                    "Inherited child",
                    Some(500_000),
                    None,
                    0,
                    "tool-grant-child",
                ),
                catalog.clone(),
            )
            .await
            .unwrap();
        assert!(
            store
                .effective_agent_tools(child.agent_id.clone(), catalog.clone())
                .await
                .unwrap()
                .tools
                .is_empty()
        );

        let sibling = store
            .delegate_agent(
                lead.agent_id.clone(),
                delegation_request(
                    "subagent",
                    "Sibling child",
                    Some(500_000),
                    None,
                    0,
                    "tool-grant-sibling",
                ),
                catalog.clone(),
            )
            .await
            .unwrap();

        let capability = "tool:workspace_exec".to_owned();
        let grants = store
            .grant_agent_tool_pair(
                child.agent_id.clone(),
                root.id.clone(),
                capability,
                1_900_000_000_000,
            )
            .await
            .unwrap();
        assert_eq!(
            grants.len(),
            2,
            "one row for the requester and one for its immediate parent"
        );
        // ADR-0036 D5: the pair is sufficient. The ancestor rows D5 rejects are
        // what would make escalation unimplementable, because a root holds a tool
        // by inheritance and would never carry a grant row for it.
        assert_eq!(
            store
                .effective_agent_tools(child.agent_id.clone(), catalog.clone())
                .await
                .unwrap()
                .tools,
            ["workspace_exec"],
            "a grant on the agent and its immediate parent restores the tool"
        );
        assert!(
            store
                .effective_agent_tools(sibling.agent_id, catalog.clone())
                .await
                .unwrap()
                .tools
                .is_empty(),
            "the grant restores one agent, not the whole subtree"
        );
        assert!(
            store
                .effective_agent_tools(lead.agent_id, catalog)
                .await
                .unwrap()
                .tools
                .is_empty(),
            "the restricted lead keeps its own empty set; its row exists only to pass the tool down"
        );
    }

    #[tokio::test]
    async fn delegation_shares_use_free_slots_and_preserve_absolute_provenance() {
        let (_dir, store) = setup().await;
        let bot = store.create_bot(Some("Share root".into())).await.unwrap();
        let root = root_for(&store, &bot.id).await;
        store
            .update_agent(
                root.id.clone(),
                AgentPatch {
                    slot_budget: Some(10),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let initial = root.daily_token_budget;

        let default = store
            .delegate_agent(
                root.id.clone(),
                delegation_request("lead", "Default share", None, None, 0, "share-default"),
                Vec::new(),
            )
            .await
            .unwrap();
        assert_eq!(default.budget_percent, Some(9));
        assert_eq!(default.budget_tokens, initial * 9 / 100);
        let first_agent = store
            .get_agent(default.agent_id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(first_agent.daily_token_budget, default.budget_tokens);
        assert_eq!(first_agent.budget_percent, default.budget_percent);

        let remaining = initial - default.budget_tokens;
        let explicit_share = store
            .delegate_agent(
                root.id.clone(),
                delegation_request(
                    "lead",
                    "Explicit share",
                    None,
                    Some(20),
                    0,
                    "share-explicit",
                ),
                Vec::new(),
            )
            .await
            .unwrap();
        assert_eq!(explicit_share.budget_percent, Some(20));
        assert_eq!(explicit_share.budget_tokens, remaining * 20 / 100);

        let absolute = store
            .delegate_agent(
                root.id.clone(),
                delegation_request(
                    "lead",
                    "Absolute budget",
                    Some(300_000),
                    None,
                    0,
                    "share-absolute",
                ),
                Vec::new(),
            )
            .await
            .unwrap();
        assert_eq!(absolute.budget_tokens, 300_000);
        assert_eq!(absolute.budget_percent, None);
        let item = store
            .task_item_for_agent(absolute.agent_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(item.budget_tokens, 300_000);
        assert_eq!(item.budget_percent, None);

        assert_eq!(
            store
                .delegate_agent(
                    root.id.clone(),
                    delegation_request(
                        "lead",
                        "Over-reserved share",
                        None,
                        Some(100),
                        0,
                        "share-over-request",
                    ),
                    Vec::new(),
                )
                .await
                .unwrap_err()
                .0,
            AGENT_TOKEN_BUDGET_EXCEEDED
        );
        let events = store
            .list_agent_delegation_events(root.id.clone(), 10)
            .await
            .unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].reason_code, "budget_over_allowance");

        let one_slot_bot = store
            .create_bot(Some("One free slot root".into()))
            .await
            .unwrap();
        let one_slot_root = root_for(&store, &one_slot_bot.id).await;
        store
            .update_agent(
                one_slot_root.id.clone(),
                AgentPatch {
                    slot_budget: Some(1),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let one_free_slot = store
            .delegate_agent(
                one_slot_root.id.clone(),
                delegation_request("lead", "One free slot", None, None, 0, "share-one-slot"),
                Vec::new(),
            )
            .await
            .unwrap();
        assert_eq!(one_free_slot.budget_percent, Some(50));
        assert_eq!(
            one_free_slot.budget_tokens,
            one_slot_root.daily_token_budget / 2
        );
    }

    #[tokio::test]
    async fn delegation_floor_refusal_audits_without_creating_agent_resources() {
        let (_dir, store) = setup().await;
        let bot = store.create_bot(Some("Floor root".into())).await.unwrap();
        let root = root_for(&store, &bot.id).await;
        store
            .update_agent(
                root.id.clone(),
                AgentPatch {
                    slot_budget: Some(2),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let before = store
            .call(|connection| {
                Ok((
                    connection.query_row("SELECT count(*) FROM agents", [], |row| {
                        row.get::<_, i64>(0)
                    })?,
                    connection.query_row("SELECT count(*) FROM task_items", [], |row| {
                        row.get::<_, i64>(0)
                    })?,
                    connection.query_row("SELECT count(*) FROM conversations", [], |row| {
                        row.get::<_, i64>(0)
                    })?,
                ))
            })
            .await
            .unwrap();

        let error = store
            .delegate_agent(
                root.id.clone(),
                delegation_request(
                    "lead",
                    "Below floor",
                    Some(100_000),
                    None,
                    0,
                    "floor-refusal",
                ),
                Vec::new(),
            )
            .await
            .unwrap_err();
        assert!(error.0.contains("budget_floor"), "{}", error.0);
        assert!(
            error.0.contains("shortfall of 150000 tokens"),
            "{}",
            error.0
        );
        assert!(error.0.contains("parent allowance"), "{}", error.0);

        let after = store
            .call(|connection| {
                Ok((
                    connection.query_row("SELECT count(*) FROM agents", [], |row| {
                        row.get::<_, i64>(0)
                    })?,
                    connection.query_row("SELECT count(*) FROM task_items", [], |row| {
                        row.get::<_, i64>(0)
                    })?,
                    connection.query_row("SELECT count(*) FROM conversations", [], |row| {
                        row.get::<_, i64>(0)
                    })?,
                ))
            })
            .await
            .unwrap();
        assert_eq!(after, before);
        let events = store
            .list_agent_delegation_events(root.id, 10)
            .await
            .unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].requested_title, "Below floor");
        assert_eq!(events[0].reason_code, AGENT_BUDGET_FLOOR_REFUSED);
        assert_eq!(events[0].resolved_budget, 100_000);
        assert!(events[0].detail.contains("shortfall of 150000 tokens"));
        assert!(events[0].detail.contains("parent allowance"));
    }

    #[tokio::test]
    async fn budget_request_is_granted_by_the_nearest_funding_parent() {
        let (_dir, store) = setup().await;
        let bot = store
            .create_bot(Some("Direct grant root".into()))
            .await
            .unwrap();
        let root = root_for(&store, &bot.id).await;
        store
            .update_agent(
                root.id.clone(),
                AgentPatch {
                    slot_budget: Some(4),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let lead = store
            .delegate_agent(
                root.id.clone(),
                delegation_request("lead", "Fund child", Some(2_000_000), None, 2, "fund-lead"),
                Vec::new(),
            )
            .await
            .unwrap();
        let child = store
            .delegate_agent(
                lead.agent_id.clone(),
                delegation_request(
                    "subagent",
                    "Requester",
                    Some(250_000),
                    None,
                    0,
                    "fund-child",
                ),
                Vec::new(),
            )
            .await
            .unwrap();

        let result = store
            .resolve_agent_budget_request(
                child.agent_id.clone(),
                "request-direct".into(),
                Some(400_000),
                None,
                "The task needs one more bounded analysis pass.".into(),
            )
            .await
            .unwrap();
        assert!(result.granted);
        assert_eq!(result.escalation_depth, 0);
        assert_eq!(result.budget_tokens, 400_000);
        assert_eq!(result.resolved_by.as_deref(), Some(lead.agent_id.as_str()));
        let updated = store
            .get_agent(child.agent_id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(updated.daily_token_budget, 400_000);
        let events = store
            .list_agent_lifecycle_events(child.agent_id.clone(), 10)
            .await
            .unwrap();
        assert!(events.iter().any(|event| {
            event.action == "budget_changed"
                && event.actor_agent_id.as_deref() == Some(lead.agent_id.as_str())
        }));
    }

    #[tokio::test]
    async fn budget_request_escalates_when_the_lead_cannot_fund_the_child() {
        let (_dir, store) = setup().await;
        let bot = store
            .create_bot(Some("Escalation root".into()))
            .await
            .unwrap();
        let root = root_for(&store, &bot.id).await;
        store
            .update_agent(
                root.id.clone(),
                AgentPatch {
                    slot_budget: Some(4),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let lead = store
            .delegate_agent(
                root.id.clone(),
                delegation_request(
                    "lead",
                    "Constrained lead",
                    Some(500_000),
                    None,
                    1,
                    "escalate-lead",
                ),
                Vec::new(),
            )
            .await
            .unwrap();
        let child = store
            .delegate_agent(
                lead.agent_id.clone(),
                delegation_request(
                    "subagent",
                    "Escalating child",
                    Some(250_000),
                    None,
                    0,
                    "escalate-child",
                ),
                Vec::new(),
            )
            .await
            .unwrap();

        let result = store
            .resolve_agent_budget_request(
                child.agent_id.clone(),
                "request-escalate".into(),
                Some(600_000),
                None,
                "The assigned result needs more tokens.".into(),
            )
            .await
            .unwrap();
        assert!(result.granted);
        assert_eq!(result.escalation_depth, 0);
        assert_eq!(result.budget_tokens, 600_000);
        assert_eq!(result.resolved_by.as_deref(), Some(root.id.as_str()));
        assert_eq!(
            store
                .get_agent(lead.agent_id.clone())
                .await
                .unwrap()
                .unwrap()
                .daily_token_budget,
            850_000
        );
        let child_events = store
            .list_agent_lifecycle_events(child.agent_id.clone(), 10)
            .await
            .unwrap();
        assert!(child_events.iter().any(|event| {
            event.action == "budget_changed"
                && event.actor_agent_id.as_deref() == Some(lead.agent_id.as_str())
        }));
        let lead_events = store
            .list_agent_lifecycle_events(lead.agent_id.clone(), 10)
            .await
            .unwrap();
        assert!(lead_events.iter().any(|event| {
            event.action == "budget_changed"
                && event.actor_agent_id.as_deref() == Some(root.id.as_str())
        }));
    }

    #[tokio::test]
    async fn budget_exhaustion_blocks_work_and_a_top_up_resumes_it() {
        let (_dir, store) = setup().await;
        let bot = store.create_bot(Some("Block root".into())).await.unwrap();
        let root = root_for(&store, &bot.id).await;
        store
            .update_agent(
                root.id.clone(),
                AgentPatch {
                    slot_budget: Some(2),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let child = store
            .delegate_agent(
                root.id.clone(),
                delegation_request(
                    "lead",
                    "Budget-bound work",
                    Some(250_000),
                    None,
                    0,
                    "block-child",
                ),
                Vec::new(),
            )
            .await
            .unwrap();
        assert!(
            store
                .block_item_for_budget_exhaustion(
                    child.agent_id.clone(),
                    child.item_id.clone(),
                    260_000,
                    250_000,
                )
                .await
                .unwrap()
        );
        let blocked: TaskItemRecord = store
            .call({
                let item_id = child.item_id.clone();
                move |connection| {
                    connection
                        .query_row(
                            &format!("SELECT {ITEM_COLUMNS} FROM task_items WHERE id=?1"),
                            [item_id],
                            row_item,
                        )
                        .map_err(Into::into)
                }
            })
            .await
            .unwrap();
        assert_eq!(blocked.state, "blocked");
        assert_eq!(blocked.blocked_reason.as_deref(), Some("budget_exhausted"));
        let message: (String, String, String) = store
            .call({
                let root_id = root.id.clone();
                move |connection| {
                    connection
                        .query_row(
                            "SELECT kind,status,body FROM agent_messages WHERE to_agent_id=?1 AND kind='request' ORDER BY created_at_ms DESC LIMIT 1",
                            [root_id],
                            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                        )
                        .map_err(Into::into)
                }
            })
            .await
            .unwrap();
        assert_eq!(message.0, "request");
        assert_eq!(message.1, "open");
        assert!(message.2.contains("260000"));
        assert!(message.2.contains("250000"));
        assert!(
            !store
                .agent_wakes_in_state("queued".into())
                .await
                .unwrap()
                .iter()
                .all(|wake| wake.agent_id != root.id)
        );

        store
            .set_agent_budget(root.id.clone(), child.agent_id.clone(), Some(400_000), None)
            .await
            .unwrap();
        let resumed = store
            .task_item_for_agent(child.agent_id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(resumed.state, "queued");
        assert_eq!(resumed.blocked_reason, None);
        assert_eq!(resumed.budget_tokens, 400_000);
        let wake = store
            .agent_wakes_in_state("queued".into())
            .await
            .unwrap()
            .into_iter()
            .find(|wake| wake.agent_id == child.agent_id)
            .expect("the top-up leaves a wake queued for resumed work");
        assert!(wake.reason.contains("token-budget top-up"));
    }

    #[tokio::test]
    async fn delegation_budget_migration_replays_on_a_schema_56_copy() {
        let directory = tempdir().unwrap();
        let source_path = directory.path().join("schema_60.sqlite3");
        let copy_path = directory.path().join("schema_56_copy.sqlite3");
        let store = Store::open(source_path.clone()).await.unwrap();
        let bot = store
            .create_bot(Some("Migration rehearsal".into()))
            .await
            .unwrap();
        let root = root_for(&store, &bot.id).await;
        store
            .update_agent(
                root.id.clone(),
                AgentPatch {
                    slot_budget: Some(2),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let workspace = store
            .create_coding_workspace(NewCodingWorkspace {
                id: "migration-workspace".into(),
                title: "Historical shared workspace".into(),
                conversation_id: Some(bot.conversation_id.clone()),
                root_path: "/workspace/migration-root".into(),
                home_path: "/workspace/migration-home".into(),
                runtime_version: None,
            })
            .await
            .unwrap();
        let child = store
            .delegate_agent(
                root.id.clone(),
                delegation_request(
                    "lead",
                    "Pre-migration lead",
                    Some(350_000),
                    None,
                    0,
                    "migration-rehearsal",
                ),
                Vec::new(),
            )
            .await
            .unwrap();
        // H007: a journal-mode change needs sole ownership of the file, so
        // this drains the pool instead of running beside a live connection.
        store
            .call_exclusive(|connection| {
                connection.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
                connection.pragma_update(None, "journal_mode", "DELETE")?;
                Ok(())
            })
            .await
            .unwrap();
        drop(store);

        std::fs::copy(&source_path, &copy_path).unwrap();
        let copy = Connection::open(&copy_path).unwrap();
        crate::remove_merged_migration_objects(&copy).unwrap();
        copy.execute_batch(
            "DROP TABLE agent_delegation_events;
             ALTER TABLE task_items DROP COLUMN budget_percent;
             ALTER TABLE agents DROP COLUMN budget_percent;
             ALTER TABLE agents DROP COLUMN tools_mode;
             ALTER TABLE agents DROP COLUMN workspace_mode;
             ALTER TABLE bots DROP COLUMN wake_notice_at_ms;
             ALTER TABLE bots DROP COLUMN wake_paused_until_ms;
             ALTER TABLE bots DROP COLUMN wake_consecutive_failures;
             ALTER TABLE runs DROP COLUMN provider_id;
             ALTER TABLE runs DROP COLUMN provider_origin;
             PRAGMA user_version=56;",
        )
        .unwrap();
        assert_eq!(
            copy.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                .unwrap(),
            56
        );
        drop(copy);

        let upgraded = Store::open(copy_path).await.unwrap();
        let version = upgraded
            .call(|connection| {
                Ok(connection
                    .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))?)
            })
            .await
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        let restored = upgraded
            .get_agent(child.agent_id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(restored.daily_token_budget, 350_000);
        assert_eq!(restored.budget_percent, None);
        assert_eq!(restored.workspace_mode, "share");
        assert_eq!(
            restored.workspace_id.as_deref(),
            Some(workspace.id.as_str())
        );
        let historical_root = upgraded.get_agent(root.id).await.unwrap().unwrap();
        assert_eq!(historical_root.workspace_mode, "share");
        assert_eq!(
            historical_root.workspace_id.as_deref(),
            Some(workspace.id.as_str())
        );
        let item = upgraded
            .task_item_for_agent(child.agent_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(item.budget_tokens, 350_000);
        assert_eq!(item.budget_percent, None);
    }

    #[tokio::test]
    async fn parent_budget_management_accepts_shares_and_audits_both_granters() {
        let (_dir, store) = setup().await;
        let bot = store.create_bot(Some("Managed root".into())).await.unwrap();
        let root = root_for(&store, &bot.id).await;
        store
            .update_agent(
                root.id.clone(),
                AgentPatch {
                    slot_budget: Some(4),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let lead = store
            .delegate_agent(
                root.id.clone(),
                delegation_request(
                    "lead",
                    "Managed lead",
                    Some(1_000_000),
                    None,
                    1,
                    "managed-lead",
                ),
                Vec::new(),
            )
            .await
            .unwrap();
        let child = store
            .delegate_agent(
                lead.agent_id.clone(),
                delegation_request(
                    "subagent",
                    "Managed child",
                    Some(250_000),
                    None,
                    0,
                    "managed-child",
                ),
                Vec::new(),
            )
            .await
            .unwrap();

        let child_updated = store
            .set_agent_budget(
                lead.agent_id.clone(),
                child.agent_id.clone(),
                None,
                Some(40),
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(child_updated.daily_token_budget, 400_000);
        assert_eq!(child_updated.budget_percent, Some(40));
        let lead_updated = store
            .set_agent_budget(
                root.id.clone(),
                lead.agent_id.clone(),
                Some(2_000_000),
                None,
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(lead_updated.daily_token_budget, 2_000_000);
        assert_eq!(lead_updated.budget_percent, None);

        let child_events = store
            .list_agent_lifecycle_events(child.agent_id, 10)
            .await
            .unwrap();
        assert!(child_events.iter().any(|event| {
            event.action == "budget_changed"
                && event.actor_agent_id.as_deref() == Some(lead.agent_id.as_str())
                && event
                    .body
                    .as_deref()
                    .is_some_and(|body| body.contains("40"))
        }));
        let lead_events = store
            .list_agent_lifecycle_events(lead.agent_id, 10)
            .await
            .unwrap();
        assert!(lead_events.iter().any(|event| {
            event.action == "budget_changed"
                && event.actor_agent_id.as_deref() == Some(root.id.as_str())
        }));
    }

    #[tokio::test]
    async fn agent_usage_is_deduplicated_and_reconciled_from_run_events() {
        let (_dir, store) = setup().await;
        let bot = store.create_bot(Some("Usage root".into())).await.unwrap();
        let root = root_for(&store, &bot.id).await;
        store
            .update_agent(
                root.id.clone(),
                AgentPatch {
                    slot_budget: Some(2),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let child = store
            .delegate_agent(
                root.id.clone(),
                DelegateAgent {
                    kind: "subagent".into(),
                    lifetime: "ephemeral".into(),
                    title: "Metered child".into(),
                    goal: "Use a bounded budget".into(),
                    acceptance: "Usage is charged once".into(),
                    tools: Some(vec![]),
                    tools_mode: None,
                    slot_budget: 0,
                    budget_tokens: Some(250_000),

                    budget_percent: None,
                    deadline_ms: None,
                    group_id: None,
                    item_id: None,
                    workspace_mode: Some("share".into()),
                    workspace: None,
                    idempotency_key: "usage-child".into(),
                },
                vec![],
            )
            .await
            .unwrap();
        let agent = store
            .get_agent(child.agent_id.clone())
            .await
            .unwrap()
            .unwrap();
        let started = store
            .begin_run(BeginRun {
                conversation_id: agent.conversation_id.unwrap(),
                user_content: "[agent-wake] do the task".into(),
                tool: None,
                attachments: Vec::new(),
                evidence_ids: Vec::new(),
                model_connection_id: "fixture-connection".into(),
                model_id: "fixture-model".into(),
                scheduled_task_run_id: None,
            })
            .await
            .unwrap();
        store
            .append_event(eggui_core::GenerationEvent {
                version: eggui_core::GENERATION_EVENT_VERSION,
                run_id: started.run.id.clone(),
                sequence: 1,
                event: eggui_core::GenerationEventKind::Usage {
                    input_tokens: Some(40),
                    output_tokens: Some(20),
                },
            })
            .await
            .unwrap();
        let run_id = started.run.id.clone();
        assert_eq!(store.reconcile_agent_usage().await.unwrap(), 1);
        assert!(
            !store
                .charge_agent_usage(run_id.clone(), 1, Some(40), Some(20))
                .await
                .unwrap()
        );
        let item = store
            .task_item_for_agent(child.agent_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(item.spent_tokens, 60);
        let attribution:(String,String,Option<String>,String,i64,i64,i64,String)=store.call({let run_id=run_id.clone();move |c|c.query_row("SELECT agent_id,root_agent_id,group_id,day,cached_tokens,input_tokens,output_tokens,usage_source FROM agent_usage_calls WHERE run_id=?1 AND call_index=1",[run_id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?,r.get(7)?))).map_err(Into::into)}).await.unwrap();
        assert_eq!(attribution.0, item.assignee_agent_id.clone().unwrap());
        assert_eq!(attribution.1, root.id);
        assert_eq!(attribution.2.as_deref(), Some(item.group_id.as_str()));
        assert!(!attribution.3.is_empty());
        assert_eq!(
            (
                attribution.4,
                attribution.5,
                attribution.6,
                attribution.7.as_str()
            ),
            (0, 40, 20, "provider")
        );
        let rollup = store.root_agent_usage_rollup(attribution.1).await.unwrap();
        assert_eq!(rollup.len(), 1);
        assert_eq!(
            (
                rollup[0].input_tokens,
                rollup[0].output_tokens,
                rollup[0].calls
            ),
            (40, 20, 1)
        );
    }

    #[tokio::test]
    async fn cancelling_an_agent_archives_children_cancels_items_and_fences_live_runs() {
        let (_dir, store) = setup().await;
        let bot = store.create_bot(Some("Cancel root".into())).await.unwrap();
        let root = root_for(&store, &bot.id).await;
        store
            .update_agent(
                root.id.clone(),
                AgentPatch {
                    slot_budget: Some(4),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let lead = store
            .delegate_agent(
                root.id,
                DelegateAgent {
                    kind: "lead".into(),
                    lifetime: "persistent".into(),
                    title: "Cancel lead".into(),
                    goal: "Own one bounded task".into(),
                    acceptance: "Children stop".into(),
                    tools: Some(vec![]),
                    tools_mode: None,
                    slot_budget: 1,
                    budget_tokens: Some(1_000_000),

                    budget_percent: None,
                    deadline_ms: None,
                    group_id: None,
                    item_id: None,
                    workspace_mode: Some("share".into()),
                    workspace: None,
                    idempotency_key: "cancel-lead".into(),
                },
                vec![],
            )
            .await
            .unwrap();
        let child = store
            .delegate_agent(
                lead.agent_id.clone(),
                DelegateAgent {
                    kind: "subagent".into(),
                    lifetime: "ephemeral".into(),
                    title: "Cancel child".into(),
                    goal: "Run until cancelled".into(),
                    acceptance: "Run stops".into(),
                    tools: Some(vec![]),
                    tools_mode: None,
                    slot_budget: 0,
                    budget_tokens: Some(250_000),

                    budget_percent: None,
                    deadline_ms: None,
                    group_id: None,
                    item_id: None,
                    workspace_mode: Some("share".into()),
                    workspace: None,
                    idempotency_key: "cancel-child".into(),
                },
                vec![],
            )
            .await
            .unwrap();
        let child_agent = store
            .get_agent(child.agent_id.clone())
            .await
            .unwrap()
            .unwrap();
        let run = store
            .begin_run(BeginRun {
                conversation_id: child_agent.conversation_id.unwrap(),
                user_content: "[agent-wake] start".into(),
                tool: None,
                attachments: Vec::new(),
                evidence_ids: Vec::new(),
                model_connection_id: "fixture-connection".into(),
                model_id: "fixture-model".into(),
                scheduled_task_run_id: None,
            })
            .await
            .unwrap()
            .run;
        let run_ids = store
            .cancel_agent_subtree(lead.agent_id.clone(), now_ms())
            .await
            .unwrap();
        assert_eq!(run_ids, vec![run.id.clone()]);
        let stopped = store.cancel_run(run.id.clone()).await.unwrap();
        assert_eq!(stopped.status, eggui_core::RunStatus::Cancelled);
        assert_eq!(
            store
                .get_agent(child.agent_id.clone())
                .await
                .unwrap()
                .unwrap()
                .state,
            "archived"
        );
        assert!(
            store
                .task_item_for_agent(child.agent_id.clone())
                .await
                .unwrap()
                .is_none()
        );
        let wake_state = store
            .call({
                let id = child.agent_id.clone();
                move |connection| {
                    connection
                        .query_row(
                            "SELECT state FROM agent_wakes WHERE agent_id=?1",
                            [id],
                            |row| row.get::<_, String>(0),
                        )
                        .map_err(Into::into)
                }
            })
            .await
            .unwrap();
        assert_eq!(wake_state, "cancelled");
        assert_eq!(
            store
                .cancel_agent_subtree(lead.agent_id, now_ms())
                .await
                .unwrap_err()
                .0,
            STATE_INVALID
        );
    }

    #[tokio::test]
    async fn cancelling_a_task_group_cancels_delegated_work_and_returns_live_runs() {
        let (_dir, store) = setup().await;
        let bot = store
            .create_bot(Some("Group cancel root".into()))
            .await
            .unwrap();
        let root = root_for(&store, &bot.id).await;
        store
            .update_agent(
                root.id.clone(),
                AgentPatch {
                    slot_budget: Some(4),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let lead = store
            .delegate_agent(
                root.id,
                DelegateAgent {
                    kind: "lead".into(),
                    lifetime: "persistent".into(),
                    title: "Group lead".into(),
                    goal: "Own a group".into(),
                    acceptance: "Delegated work is cancelled".into(),
                    tools: Some(vec![]),
                    tools_mode: None,
                    slot_budget: 1,
                    budget_tokens: Some(1_000_000),

                    budget_percent: None,
                    deadline_ms: None,
                    group_id: None,
                    item_id: None,
                    workspace_mode: Some("share".into()),
                    workspace: None,
                    idempotency_key: "group-cancel-lead".into(),
                },
                vec![],
            )
            .await
            .unwrap();
        let group = store
            .create_task_group(NewTaskGroup {
                id: None,
                lead_agent_id: lead.agent_id.clone(),
                parent_group_id: None,
                title: "Cancellable group".into(),
                goal: "Stop delegated work".into(),
                priority: 2,
                budget_tokens: 1_000,
                deadline_ms: None,
            })
            .await
            .unwrap();
        store
            .transition_task_group(group.id.clone(), "active".into())
            .await
            .unwrap();
        let item = store
            .create_task_item(
                group.id.clone(),
                NewTaskItem {
                    id: None,
                    parent_item_id: None,
                    title: "Delegated work".into(),
                    goal: "Perform bounded work".into(),
                    acceptance: "Work stops on cancellation".into(),
                    assignee_agent_id: Some(lead.agent_id.clone()),
                    budget_tokens: 1_000,
                    deadline_ms: None,
                },
            )
            .await
            .unwrap();
        let group_id = group.id;
        let child = store
            .delegate_agent(
                lead.agent_id.clone(),
                DelegateAgent {
                    kind: "subagent".into(),
                    lifetime: "ephemeral".into(),
                    title: "Group worker".into(),
                    goal: "Perform bounded work".into(),
                    acceptance: "Work stops on cancellation".into(),
                    tools: Some(vec![]),
                    tools_mode: None,
                    slot_budget: 0,
                    budget_tokens: Some(250_000),

                    budget_percent: None,
                    deadline_ms: None,
                    group_id: Some(group_id.clone()),
                    item_id: Some(item.id.clone()),
                    workspace_mode: Some("share".into()),
                    workspace: None,
                    idempotency_key: "group-cancel-child".into(),
                },
                vec![],
            )
            .await
            .unwrap();
        let child_record = store
            .get_agent(child.agent_id.clone())
            .await
            .unwrap()
            .unwrap();
        let run = store
            .begin_run(BeginRun {
                conversation_id: child_record.conversation_id.unwrap(),
                user_content: "[agent-wake] continue work".into(),
                tool: None,
                attachments: Vec::new(),
                evidence_ids: Vec::new(),
                model_connection_id: "fixture-connection".into(),
                model_id: "fixture-model".into(),
                scheduled_task_run_id: None,
            })
            .await
            .unwrap()
            .run;
        let message = store
            .create_agent_message(
                child.agent_id.clone(),
                lead.agent_id.clone(),
                None,
                Some(child.item_id.clone()),
                "question".into(),
                "Which source should I use?".into(),
            )
            .await
            .unwrap();

        let (group, run_ids) = store
            .cancel_task_group_with_agents(group_id.clone(), now_ms())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(group.state, "cancelled");
        assert_eq!(run_ids, vec![run.id.clone()]);
        let item = store
            .get_task_group(group_id)
            .await
            .unwrap()
            .unwrap()
            .items
            .remove(0);
        assert_eq!(item.state, "cancelled");
        assert_eq!(
            store
                .get_agent(child.agent_id.clone())
                .await
                .unwrap()
                .unwrap()
                .state,
            "archived"
        );
        let wake_state = store
            .call({
                let agent_id = child.agent_id.clone();
                move |connection| {
                    connection
                        .query_row(
                            "SELECT state FROM agent_wakes WHERE agent_id=?1",
                            [agent_id],
                            |row| row.get::<_, String>(0),
                        )
                        .map_err(Into::into)
                }
            })
            .await
            .unwrap();
        assert_eq!(wake_state, "cancelled");
        let message_status = store
            .call({
                let message_id = message.id;
                move |connection| {
                    connection
                        .query_row(
                            "SELECT status FROM agent_messages WHERE id=?1",
                            [message_id],
                            |row| row.get::<_, String>(0),
                        )
                        .map_err(Into::into)
                }
            })
            .await
            .unwrap();
        assert_eq!(message_status, "closed");
        assert_eq!(
            store.cancel_run(run.id).await.unwrap().status,
            eggui_core::RunStatus::Cancelled
        );
    }

    #[tokio::test]
    async fn agent_question_answers_once_and_wakes_use_one_fenced_lease() {
        let (_dir, store) = setup().await;
        let bot = store.create_bot(Some("Message root".into())).await.unwrap();
        let root = root_for(&store, &bot.id).await;
        store
            .update_agent(
                root.id.clone(),
                AgentPatch {
                    slot_budget: Some(4),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let lead = store
            .delegate_agent(
                root.id.clone(),
                DelegateAgent {
                    kind: "lead".into(),
                    lifetime: "persistent".into(),
                    title: "Questioner".into(),
                    goal: "Ask for clarification".into(),
                    acceptance: "Resume".into(),
                    tools: Some(vec![]),
                    tools_mode: None,
                    slot_budget: 1,
                    budget_tokens: Some(1_000_000),

                    budget_percent: None,
                    deadline_ms: None,
                    group_id: None,
                    item_id: None,
                    workspace_mode: Some("share".into()),
                    workspace: None,
                    idempotency_key: "message-lead".into(),
                },
                vec![],
            )
            .await
            .unwrap();
        let child = store
            .delegate_agent(
                lead.agent_id.clone(),
                DelegateAgent {
                    kind: "subagent".into(),
                    lifetime: "ephemeral".into(),
                    title: "Question child".into(),
                    goal: "Ask parent".into(),
                    acceptance: "Use answer".into(),
                    tools: Some(vec![]),
                    tools_mode: None,
                    slot_budget: 0,
                    budget_tokens: Some(250_000),

                    budget_percent: None,
                    deadline_ms: None,
                    group_id: None,
                    item_id: None,
                    workspace_mode: Some("share".into()),
                    workspace: None,
                    idempotency_key: "message-child".into(),
                },
                vec![],
            )
            .await
            .unwrap();
        let question = store
            .create_agent_message(
                child.agent_id.clone(),
                lead.agent_id.clone(),
                None,
                Some(child.item_id.clone()),
                "question".into(),
                "Which source should I use?".into(),
            )
            .await
            .unwrap();
        assert_eq!(question.status, "open");
        let answer = store
            .answer_agent_message(
                question.id.clone(),
                lead.agent_id.clone(),
                "Use the official source.".into(),
            )
            .await
            .unwrap();
        assert_eq!(answer.kind, "answer");
        assert_eq!(
            store
                .answer_agent_message(question.id, lead.agent_id.clone(), "Second answer".into())
                .await
                .unwrap_err()
                .0,
            STATE_INVALID
        );
        let wake = store
            .enqueue_agent_wake(
                lead.agent_id.clone(),
                "question".into(),
                "Child has a question".into(),
                now_ms(),
            )
            .await
            .unwrap();
        assert_eq!(
            store
                .enqueue_agent_wake(
                    lead.agent_id.clone(),
                    "question".into(),
                    "Duplicate question".into(),
                    now_ms()
                )
                .await
                .unwrap()
                .id,
            wake.id
        );
        let claimed = store.claim_due_agent_wakes(now_ms() + 1, 2).await.unwrap();
        assert_eq!(claimed.len(), 2);
        let claimed_wake = claimed.iter().find(|record| record.id == wake.id).unwrap();
        assert_eq!(claimed_wake.lease_token, 1);
        assert!(
            store
                .claim_due_agent_wakes(now_ms() + 2, 2)
                .await
                .unwrap()
                .is_empty()
        );
        assert!(
            store
                .finish_agent_wake(FinishAgentWakeRequest {
                    id: wake.id.clone(),
                    token: claimed_wake.lease_token,
                    state: "completed".into(),
                    run_id: None,
                    error_code: None,
                    error_message: None,
                    now: now_ms(),
                })
                .await
                .unwrap()
        );
        assert!(
            !store
                .finish_agent_wake(FinishAgentWakeRequest {
                    id: wake.id.clone(),
                    token: claimed_wake.lease_token - 1,
                    state: "failed".into(),
                    run_id: None,
                    error_code: None,
                    error_message: None,
                    now: now_ms(),
                })
                .await
                .unwrap()
        );
    }

    /// A message that arrives while the agent's run is already going must not
    /// be merged into that run's wake and forgotten: the run was handed its
    /// brief before the message existed, and nothing re-reads a wake's reason
    /// after the run starts. This is the exact shape that left a verified-work
    /// item sitting in review forever, because the parent's report wake was
    /// appended to the wake of the run that was answering the child's question.
    #[tokio::test]
    async fn a_message_that_arrives_mid_run_requeues_the_wake_instead_of_losing_it() {
        let (_dir, store) = setup().await;
        let bot = store
            .create_bot(Some("Mid-run message root".into()))
            .await
            .unwrap();
        let root = root_for(&store, &bot.id).await;
        store
            .update_agent(
                root.id.clone(),
                AgentPatch {
                    slot_budget: Some(2),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let lead = store
            .create_agent(child(&root.id, "lead", "persistent", "Mid-run lead", 0))
            .await
            .unwrap();
        let wake = store
            .enqueue_agent_wake(
                lead.id.clone(),
                "question".into(),
                "Internal question from agent child-1".into(),
                now_ms(),
            )
            .await
            .unwrap();
        let claimed = store.claim_due_agent_wakes(now_ms() + 1, 2).await.unwrap();
        let claimed_wake = claimed
            .iter()
            .find(|record| record.id == wake.id)
            .expect("the queued wake was claimed");
        let run = store
            .begin_run(BeginRun {
                conversation_id: lead.conversation_id.clone().unwrap(),
                user_content: "[agent-wake] answer".into(),
                tool: None,
                attachments: Vec::new(),
                evidence_ids: Vec::new(),
                model_connection_id: "fixture-connection".into(),
                model_id: "fixture-model".into(),
                scheduled_task_run_id: None,
            })
            .await
            .unwrap()
            .run;
        assert!(
            store
                .start_agent_wake(
                    wake.id.clone(),
                    claimed_wake.lease_token,
                    run.id.clone(),
                    now_ms()
                )
                .await
                .unwrap(),
            "the wake is running while the agent answers"
        );

        // The report lands while that run is still streaming.
        let requeued = store
            .enqueue_agent_wake(
                lead.id.clone(),
                "report".into(),
                "Internal report from agent child-1 (message m-1, item i-1): done".into(),
                now_ms(),
            )
            .await
            .unwrap();
        assert_eq!(requeued.id, wake.id, "one open wake per agent still holds");
        assert_eq!(requeued.state, "queued", "the wake is runnable again");
        assert!(requeued.run_id.is_none());
        assert!(
            requeued
                .reason
                .contains("Internal report from agent child-1"),
            "the report is carried: {}",
            requeued.reason
        );

        // The live run finishing must not consume the requeued work.
        assert!(
            !store
                .finish_agent_wake(FinishAgentWakeRequest {
                    id: wake.id.clone(),
                    token: claimed_wake.lease_token,
                    state: "completed".into(),
                    run_id: Some(run.id.clone()),
                    error_code: None,
                    error_message: None,
                    now: now_ms(),
                })
                .await
                .unwrap(),
            "a queued wake is not settled by the run it used to own"
        );
        // A live run still blocks the claim, so the agent never runs twice at once.
        assert!(
            store
                .claim_due_agent_wakes(now_ms() + 2, 2)
                .await
                .unwrap()
                .is_empty(),
            "the live run keeps the requeued wake out of this claim"
        );
        store.cancel_run(run.id).await.unwrap();
        let after = store.claim_due_agent_wakes(now_ms() + 3, 2).await.unwrap();
        let reclaimed = after
            .iter()
            .find(|record| record.id == wake.id)
            .expect("the requeued wake runs once the previous run is gone");
        assert!(
            reclaimed
                .reason
                .contains("Internal report from agent child-1")
        );
    }

    #[tokio::test]
    async fn completed_agent_wake_writes_wake_episode() {
        let (_dir, store) = setup().await;
        let bot = store
            .create_bot(Some("Wake memory root".into()))
            .await
            .unwrap();
        let root = root_for(&store, &bot.id).await;
        store
            .update_agent(
                root.id.clone(),
                AgentPatch {
                    slot_budget: Some(2),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let lead = store
            .create_agent(child(&root.id, "lead", "persistent", "Wake memory lead", 1))
            .await
            .unwrap();
        let wake = store
            .enqueue_agent_wake(
                lead.id.clone(),
                "timer".into(),
                "Run the scheduled check".into(),
                now_ms(),
            )
            .await
            .unwrap();
        let claimed = store.claim_due_agent_wakes(now_ms() + 1, 2).await.unwrap();
        let claimed_wake = claimed
            .iter()
            .find(|record| record.id == wake.id)
            .expect("the queued wake was claimed");
        assert!(
            store
                .finish_agent_wake(FinishAgentWakeRequest {
                    id: wake.id.clone(),
                    token: claimed_wake.lease_token,
                    state: "completed".into(),
                    run_id: None,
                    error_code: None,
                    error_message: None,
                    now: now_ms(),
                })
                .await
                .unwrap()
        );

        let bundle = store
            .agent_memory_bundle(lead.id.clone())
            .await
            .unwrap()
            .unwrap();
        let episode = bundle
            .episodes
            .iter()
            .find(|episode| episode.agent_id == lead.id && episode.source == "wake")
            .expect("the completed wake wrote a wake episode");
        assert_eq!(episode.agent_id, lead.id);
        assert_eq!(episode.source, "wake");
        assert_eq!(episode.id, format!("episode:{}:wake:{}", lead.id, wake.id));
    }

    #[tokio::test]
    async fn workspace_is_inherited_by_agents_and_not_used_as_memory_folder() {
        let (_dir, store) = setup().await;
        let bot = store
            .create_bot(Some("Workspace root".into()))
            .await
            .unwrap();
        let root = root_for(&store, &bot.id).await;
        store
            .update_agent(
                root.id.clone(),
                AgentPatch {
                    slot_budget: Some(2),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let workspace = store
            .create_coding_workspace(NewCodingWorkspace {
                id: "workspace-root".into(),
                title: "Shared".into(),
                conversation_id: Some(bot.conversation_id.clone()),
                root_path: "/workspace/root".into(),
                home_path: "/workspace/home".into(),
                runtime_version: None,
            })
            .await
            .unwrap();
        let root = store.get_agent(root.id).await.unwrap().unwrap();
        assert_eq!(root.workspace_id.as_deref(), Some(workspace.id.as_str()));
        let lead = store
            .create_agent(child(&root.id, "lead", "persistent", "Workspace lead", 0))
            .await
            .unwrap();
        assert_eq!(lead.workspace_id, Some(workspace.id));
        assert_ne!(lead.folder_id, lead.workspace_id);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentUsageRollup {
    pub root_agent_id: String,
    pub day: String,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cached_tokens: i64,
    pub calls: i64,
}

/// One lifecycle step of an agent: what was paused, restored, moved or
/// re-budgeted, and who asked for it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentLifecycleEvent {
    pub id: String,
    pub agent_id: String,
    pub actor_agent_id: Option<String>,
    pub action: String,
    pub from_state: Option<String>,
    pub to_state: Option<String>,
    pub body: Option<String>,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentNoteRecord {
    pub id: String,
    pub author_agent_id: String,
    pub subject_agent_id: String,
    pub body: String,
    pub tags: String,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BlackboardEntryRecord {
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
pub struct OwnerQueueItem {
    pub id: String,
    pub kind: String,
    pub group_id: Option<String>,
    pub group_title: Option<String>,
    pub item_id: Option<String>,
    pub agent_id: Option<String>,
    pub reason: String,
    pub created_at_ms: i64,
    /// The capability an agent asked for; the server fills it in from the
    /// request body so the owner queue never shows raw JSON.
    pub capability: Option<String>,
}

/// Enqueue one agent wake, coalescing with the agent's open wake.
///
/// A wake row is the only trigger for an agent run. A caller that returns a
/// work item to the queue therefore has to wake its assignee in the same
/// transaction, or the retry never happens.
fn enqueue_wake_in_tx(
    tx: &Transaction<'_>,
    agent_id: &str,
    trigger: &str,
    reason: &str,
    scheduled_for_ms: i64,
) -> Result<String, StoreError> {
    let reason: String = reason.trim().chars().take(2000).collect();
    if let Some((id,state))=tx.query_row("SELECT id,state FROM agent_wakes WHERE agent_id=?1 AND state IN ('queued','claimed','running')",[agent_id],|row|Ok((row.get::<_,String>(0)?,row.get::<_,String>(1)?))).optional()? {
        tx.execute("UPDATE agent_wakes SET reason=CASE WHEN length(reason)+length(?2)+1<=2000 THEN reason||char(10)||?2 ELSE reason END WHERE id=?1",params![id,reason])?;
        if matches!(state.as_str(), "claimed" | "running") {
            // The agent's wake has already started a run, and that run was
            // handed its brief before this message existed, so appending the
            // reason alone would lose it: nothing reads a wake's reason after
            // the run begins. Put the wake back in the queue instead. The claim
            // query skips an agent with a live run, so it starts as soon as the
            // current run ends, and the finishing run's own
            // `finish_agent_wake` no longer matches a queued row, so it leaves
            // this requeued work intact. The unique open-wake index still holds:
            // this is the same row.
            tx.execute(
                "UPDATE agent_wakes SET state='queued',claimed_at_ms=NULL,started_at_ms=NULL,heartbeat_at_ms=NULL,run_id=NULL,scheduled_for_ms=?2 WHERE id=?1 AND state IN ('claimed','running')",
                params![id, scheduled_for_ms],
            )?;
        }
        return Ok(id);
    }
    let id = Uuid::new_v4().to_string();
    let now = now_ms();
    tx.execute("INSERT INTO agent_wakes(id,agent_id,trigger,reason,state,scheduled_for_ms,created_at_ms) VALUES(?1,?2,?3,?4,'queued',?5,?6)",params![id,agent_id,trigger,reason,scheduled_for_ms,now])?;
    Ok(id)
}

fn check_slot_room(
    tx: &Transaction<'_>,
    parent_id: &str,
    excluded_child_id: Option<&str>,
    required: i64,
) -> Result<(), StoreError> {
    let changed = tx.execute(
        "UPDATE agents SET slot_budget=slot_budget WHERE id=?1 AND state='active' AND ?2 <= slot_budget-COALESCE((SELECT SUM(c.slot_budget+1) FROM agents c WHERE c.parent_agent_id=agents.id AND c.state NOT IN ('paused','retired','archived','deleted') AND (?3 IS NULL OR c.id<>?3)),0)",
        params![parent_id, required, excluded_child_id],
    )?;
    if changed != 1 {
        return Err(StoreError(SLOT_BUDGET_EXCEEDED.into()));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ResolvedAgentBudget {
    budget_tokens: i64,
    budget_percent: Option<i64>,
}

fn resolve_delegation_budget(
    connection: &Connection,
    parent_id: &str,
    requested_percent: Option<i64>,
    absolute_budget: Option<i64>,
    excluded_child_id: Option<&str>,
) -> Result<ResolvedAgentBudget, StoreError> {
    let allowance = remaining_agent_allowance(connection, parent_id, excluded_child_id)?;
    resolve_delegation_budget_for_allowance(
        connection,
        parent_id,
        requested_percent,
        absolute_budget,
        excluded_child_id,
        allowance,
    )
}

fn resolve_delegation_budget_for_allowance(
    connection: &Connection,
    parent_id: &str,
    requested_percent: Option<i64>,
    absolute_budget: Option<i64>,
    excluded_child_id: Option<&str>,
    allowance: i64,
) -> Result<ResolvedAgentBudget, StoreError> {
    if requested_percent.is_some_and(|percent| !(1..=100).contains(&percent))
        || absolute_budget.is_some_and(|budget| budget < 0)
        || (requested_percent.is_some() && absolute_budget.is_some())
    {
        return Err(StoreError(AGENT_INVALID.into()));
    }
    if let Some(budget_tokens) = absolute_budget {
        return Ok(ResolvedAgentBudget {
            budget_tokens,
            budget_percent: None,
        });
    }
    let (slot_budget, occupied_slots): (i64, i64) = connection.query_row(
        "SELECT p.slot_budget,(SELECT COALESCE(sum(c.slot_budget+1),0) FROM agents c WHERE c.parent_agent_id=p.id AND c.state NOT IN ('paused','retired','archived','deleted') AND (?2 IS NULL OR c.id<>?2)) FROM agents p WHERE p.id=?1",
        params![parent_id, excluded_child_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    ).optional()?.ok_or_else(|| StoreError(AGENT_UNKNOWN.into()))?;
    let free_slots = slot_budget.saturating_sub(occupied_slots).max(0);
    let default_percent = (100 / (free_slots + 1)).max(1);
    let floor_percent = if allowance <= 0 {
        100
    } else {
        ((DELEGATION_BUDGET_FLOOR as i128 * 100 + allowance as i128 - 1) / allowance as i128)
            .clamp(1, 100) as i64
    };
    let budget_percent = requested_percent.unwrap_or(default_percent.max(floor_percent).min(100));
    let resolved =
        ((allowance.max(0) as i128 * budget_percent as i128) / 100).min(i64::MAX as i128) as i64;
    Ok(ResolvedAgentBudget {
        budget_tokens: resolved,
        budget_percent: Some(budget_percent),
    })
}

#[allow(clippy::too_many_arguments)]
fn insert_delegation_event(
    tx: &Transaction<'_>,
    parent_id: &str,
    requested_kind: &str,
    requested_title: &str,
    budget_percent: Option<i64>,
    resolved_budget: i64,
    reason_code: &str,
    detail: &str,
) -> Result<(), StoreError> {
    tx.execute(
        "INSERT INTO agent_delegation_events(id,parent_agent_id,requested_kind,requested_title,budget_percent,resolved_budget,reason_code,detail,created_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
        params![Uuid::new_v4().to_string(), parent_id, requested_kind, requested_title, budget_percent, resolved_budget, reason_code, detail, now_ms()],
    )?;
    Ok(())
}

fn remaining_agent_allowance(
    connection: &Connection,
    parent_id: &str,
    excluded_child_id: Option<&str>,
) -> Result<i64, StoreError> {
    let parent: Option<(i64, Option<String>)> = connection
        .query_row(
            "SELECT daily_token_budget,bot_id FROM agents WHERE id=?1",
            [parent_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let Some((budget, bot_id)) = parent else {
        return Err(StoreError(AGENT_UNKNOWN.into()));
    };
    let spent: i64 = connection.query_row(
        "WITH RECURSIVE tree(id) AS (SELECT id FROM agents WHERE id=?1 UNION ALL SELECT a.id FROM agents a JOIN tree t ON a.parent_agent_id=t.id), excluded(id) AS (SELECT id FROM agents WHERE id=?2 UNION ALL SELECT a.id FROM agents a JOIN excluded e ON a.parent_agent_id=e.id) SELECT COALESCE(SUM(u.input_tokens+u.output_tokens),0) FROM agent_usage_calls u WHERE u.agent_id IN (SELECT id FROM tree) AND u.agent_id NOT IN (SELECT id FROM excluded) AND u.day=strftime('%Y-%m-%d','now','localtime')",
        params![parent_id, excluded_child_id],
        |row| row.get(0),
    )?;
    let bot_spent: i64 = if let Some(bot_id) = bot_id {
        connection.query_row(
            "SELECT COALESCE(SUM(input_tokens+output_tokens),0) FROM bot_usage_calls WHERE bot_id=?1 AND day=strftime('%Y-%m-%d','now','localtime')",
            [bot_id],
            |row| row.get(0),
        )?
    } else {
        0
    };
    let sibling_budgets: i64 = connection.query_row(
        "SELECT COALESCE(SUM(daily_token_budget),0) FROM agents WHERE parent_agent_id=?1 AND state NOT IN ('paused','retired','archived','deleted') AND (?2 IS NULL OR id<>?2)",
        params![parent_id, excluded_child_id],
        |row| row.get(0),
    )?;
    Ok(budget
        .saturating_sub(spent)
        .saturating_sub(bot_spent)
        .saturating_sub(sibling_budgets)
        .max(0))
}

struct LifecycleEventInput<'a> {
    agent_id: &'a str,
    actor_agent_id: Option<&'a str>,
    action: &'a str,
    from_state: Option<&'a str>,
    to_state: Option<&'a str>,
    body: Option<&'a str>,
    now: i64,
}

fn insert_lifecycle_event(
    tx: &Transaction<'_>,
    event: LifecycleEventInput<'_>,
) -> Result<(), StoreError> {
    let LifecycleEventInput {
        agent_id,
        actor_agent_id,
        action,
        from_state,
        to_state,
        body,
        now,
    } = event;
    if body.is_some_and(|value| chars(value) > 2000) {
        return Err(StoreError(AGENT_INVALID.into()));
    }
    tx.execute(
        "INSERT INTO agent_lifecycle_events(id,agent_id,actor_agent_id,action,from_state,to_state,body,created_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
        params![Uuid::new_v4().to_string(), agent_id, actor_agent_id, action, from_state, to_state, body, now],
    )?;
    Ok(())
}

fn write_child_budget_in_tx(
    tx: &Transaction<'_>,
    parent_id: &str,
    old: &AgentRecord,
    resolved: ResolvedAgentBudget,
    allow_lower: bool,
    retain_parent_floor: bool,
) -> Result<AgentRecord, StoreError> {
    let allowance = remaining_agent_allowance(tx, parent_id, Some(&old.id))?;
    let usable = if retain_parent_floor {
        allowance.saturating_sub(DELEGATION_BUDGET_FLOOR)
    } else {
        allowance
    };
    if (!allow_lower && resolved.budget_tokens < old.daily_token_budget)
        || resolved.budget_tokens > usable
    {
        return Err(StoreError(AGENT_TOKEN_BUDGET_EXCEEDED.into()));
    }
    let now = now_ms();
    let was_budget_blocked: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM task_items WHERE assignee_agent_id=?1 AND state='blocked' AND blocked_reason='budget_exhausted' AND ?2>spent_tokens)",
        params![old.id, resolved.budget_tokens],
        |row| row.get(0),
    )?;
    tx.execute(
        "UPDATE agents SET daily_token_budget=?2,budget_percent=?3,updated_at_ms=?4 WHERE id=?1",
        params![old.id, resolved.budget_tokens, resolved.budget_percent, now],
    )?;
    tx.execute(
        "UPDATE task_items SET budget_tokens=?2,budget_percent=?3,state=CASE WHEN state='blocked' AND blocked_reason='budget_exhausted' AND ?2>spent_tokens THEN 'queued' ELSE state END,blocked_reason=CASE WHEN state='blocked' AND blocked_reason='budget_exhausted' AND ?2>spent_tokens THEN NULL ELSE blocked_reason END,updated_at_ms=?4 WHERE assignee_agent_id=?1 AND state IN ('queued','running','blocked')",
        params![old.id, resolved.budget_tokens, resolved.budget_percent, now],
    )?;
    if was_budget_blocked {
        enqueue_wake_in_tx(
            tx,
            &old.id,
            "budget",
            "A token-budget top-up resumed blocked work.",
            now,
        )?;
    }
    validate_token_tree(tx)?;
    let body = serde_json::json!({
        "granter": parent_id,
        "grantee": old.id,
        "previous": old.daily_token_budget,
        "new": resolved.budget_tokens,
        "budget_percent": resolved.budget_percent,
    })
    .to_string();
    insert_lifecycle_event(
        tx,
        LifecycleEventInput {
            agent_id: &old.id,
            actor_agent_id: Some(parent_id),
            action: "budget_changed",
            from_state: Some(&old.state),
            to_state: Some(&old.state),
            body: Some(&body),
            now,
        },
    )?;
    Ok(tx.query_row(
        &format!("SELECT {AGENT_COLUMNS} FROM agents WHERE id=?1"),
        [&old.id],
        row_agent,
    )?)
}

struct BudgetRequestHop {
    message_id: String,
    requester_id: String,
    recipient_id: String,
    target_agent_id: String,
    group_id: Option<String>,
    item_id: Option<String>,
    escalation_depth: i64,
}

#[allow(clippy::too_many_arguments)]
fn insert_budget_request_hop(
    tx: &Transaction<'_>,
    requester_id: &str,
    recipient_id: &str,
    target_agent_id: &str,
    budget: i64,
    budget_percent: Option<i64>,
    request_id: &str,
    rationale: &str,
    escalation_depth: i64,
) -> Result<BudgetRequestHop, StoreError> {
    let item: Option<(String, String)> = tx.query_row(
        "SELECT group_id,id FROM task_items WHERE assignee_agent_id=?1 AND state IN ('queued','running','blocked') ORDER BY updated_at_ms DESC,id LIMIT 1",
        [requester_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    ).optional()?;
    let (group_id, item_id) = item.map_or((None, None), |(group, item)| (Some(group), Some(item)));
    let body = serde_json::json!({
        "request_type": "request_budget",
        "request": { "budget_tokens": budget, "budget_percent": budget_percent, "rationale": rationale },
        "requester_agent_id": requester_id,
        "target_agent_id": target_agent_id,
        "request_id": request_id,
        "escalation_depth": escalation_depth,
    }).to_string();
    let message_id = Uuid::new_v4().to_string();
    tx.execute(
        "INSERT INTO agent_messages(id,from_agent_id,to_agent_id,group_id,item_id,kind,body,status,created_at_ms) VALUES(?1,?2,?3,?4,?5,'request',?6,'open',?7)",
        params![message_id, requester_id, recipient_id, group_id, item_id, body, now_ms()],
    )?;
    Ok(BudgetRequestHop {
        message_id,
        requester_id: requester_id.to_owned(),
        recipient_id: recipient_id.to_owned(),
        target_agent_id: target_agent_id.to_owned(),
        group_id,
        item_id,
        escalation_depth,
    })
}

fn answer_budget_request_hop(
    tx: &Transaction<'_>,
    hop: &BudgetRequestHop,
    request_id: &str,
    granted: bool,
    message: &str,
    resolved_by: Option<&str>,
) -> Result<AgentBudgetRequestResolution, StoreError> {
    let (budget_tokens, budget_percent): (i64, Option<i64>) = tx.query_row(
        "SELECT daily_token_budget,budget_percent FROM agents WHERE id=?1",
        [&hop.target_agent_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let answer_id = Uuid::new_v4().to_string();
    let resolution = AgentBudgetRequestResolution {
        request_id: request_id.to_owned(),
        escalation_depth: hop.escalation_depth,
        granted,
        budget_tokens,
        budget_percent,
        resolved_by: if granted {
            resolved_by.map(str::to_owned)
        } else {
            None
        },
        message: message.to_owned(),
        message_id: answer_id.clone(),
    };
    let body = serde_json::to_string(&resolution).map_err(|_| rusqlite::Error::InvalidQuery)?;
    let now = now_ms();
    tx.execute(
        "UPDATE agent_messages SET status='answered',answered_at_ms=?2 WHERE id=?1 AND status='open'",
        params![hop.message_id, now],
    )?;
    tx.execute(
        "INSERT INTO agent_messages(id,from_agent_id,to_agent_id,group_id,item_id,kind,body,status,created_at_ms,answered_at_ms) VALUES(?1,?2,?3,?4,?5,'answer',?6,'closed',?7,?7)",
        params![answer_id, hop.recipient_id, hop.requester_id, hop.group_id, hop.item_id, body, now],
    )?;
    Ok(resolution)
}

fn grant_budget_with_escalation(
    tx: &Transaction<'_>,
    target_agent_id: &str,
    requested: ResolvedAgentBudget,
    escalation_depth: i64,
    request_id: &str,
    rationale: &str,
    hops: &mut Vec<BudgetRequestHop>,
) -> Result<Option<String>, StoreError> {
    let target = tx
        .query_row(
            &format!("SELECT {AGENT_COLUMNS} FROM agents WHERE id=?1"),
            [target_agent_id],
            row_agent,
        )
        .optional()?
        .ok_or_else(|| StoreError(AGENT_UNKNOWN.into()))?;
    let Some(parent_id) = target.parent_agent_id.as_deref() else {
        return Ok(None);
    };
    let parent = tx
        .query_row(
            &format!("SELECT {AGENT_COLUMNS} FROM agents WHERE id=?1"),
            [parent_id],
            row_agent,
        )
        .optional()?
        .ok_or_else(|| StoreError(AGENT_UNKNOWN.into()))?;
    let allowance = remaining_agent_allowance(tx, parent_id, Some(target_agent_id))?;
    if allowance.saturating_sub(DELEGATION_BUDGET_FLOOR) >= requested.budget_tokens {
        write_child_budget_in_tx(tx, parent_id, &target, requested, false, true)?;
        return Ok(Some(parent_id.to_owned()));
    }
    if escalation_depth >= 5 || parent.parent_agent_id.is_none() || parent.state != "active" {
        return Ok(None);
    }
    let needed = requested
        .budget_tokens
        .saturating_add(DELEGATION_BUDGET_FLOOR)
        .saturating_sub(allowance);
    let raised_parent_budget = parent.daily_token_budget.saturating_add(needed);
    let recipient_id = parent
        .parent_agent_id
        .as_deref()
        .ok_or_else(|| StoreError(STATE_INVALID.into()))?;
    let hop = insert_budget_request_hop(
        tx,
        &parent.id,
        recipient_id,
        &parent.id,
        raised_parent_budget,
        None,
        request_id,
        rationale,
        escalation_depth + 1,
    )?;
    hops.push(hop);
    let Some(grantor) = grant_budget_with_escalation(
        tx,
        &parent.id,
        ResolvedAgentBudget {
            budget_tokens: raised_parent_budget,
            budget_percent: None,
        },
        escalation_depth + 1,
        request_id,
        rationale,
        hops,
    )?
    else {
        return Ok(None);
    };
    let refreshed_target = tx.query_row(
        &format!("SELECT {AGENT_COLUMNS} FROM agents WHERE id=?1"),
        [target_agent_id],
        row_agent,
    )?;
    let refreshed_allowance = remaining_agent_allowance(tx, parent_id, Some(target_agent_id))?;
    if refreshed_allowance.saturating_sub(DELEGATION_BUDGET_FLOOR) < requested.budget_tokens {
        return Ok(None);
    }
    write_child_budget_in_tx(tx, parent_id, &refreshed_target, requested, false, true)?;
    Ok(Some(grantor))
}

fn agent_is_descendant(
    connection: &Connection,
    ancestor_id: &str,
    candidate_id: &str,
) -> Result<bool, StoreError> {
    Ok(connection.query_row(
        "WITH RECURSIVE tree(id) AS (SELECT id FROM agents WHERE id=?1 UNION ALL SELECT a.id FROM agents a JOIN tree t ON a.parent_agent_id=t.id) SELECT EXISTS(SELECT 1 FROM tree WHERE id=?2)",
        params![ancestor_id, candidate_id],
        |row| row.get(0),
    )?)
}

fn truncate_to_bytes(value: &str, max_bytes: usize) -> String {
    let mut end = value.len().min(max_bytes);
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    value[..end].to_owned()
}

impl Store {
    pub async fn active_subtree_agents(
        &self,
        agent_id: String,
    ) -> Result<Vec<AgentRecord>, StoreError> {
        self.call(move |connection| {
            let mut statement = connection.prepare(&format!(
                "WITH RECURSIVE tree(id) AS (SELECT id FROM agents WHERE id=?1 UNION ALL SELECT a.id FROM agents a JOIN tree t ON a.parent_agent_id=t.id) SELECT {AGENT_COLUMNS} FROM agents WHERE id IN (SELECT id FROM tree) AND state='active' ORDER BY depth,id"
            ))?;
            statement.query_map([agent_id], row_agent)?.collect::<Result<Vec<_>, _>>().map_err(Into::into)
        }).await
    }

    pub async fn allocate_agent_slots(
        &self,
        parent_agent_id: String,
        child_agent_id: String,
        slot_budget: i64,
    ) -> Result<Option<AgentRecord>, StoreError> {
        if !(0..=MAX_AGENTS_PER_ROOT).contains(&slot_budget) {
            return Err(StoreError(AGENT_INVALID.into()));
        }
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let old = tx.query_row(&format!("SELECT {AGENT_COLUMNS} FROM agents WHERE id=?1 AND parent_agent_id=?2"), params![child_agent_id,parent_agent_id], row_agent).optional()?;
            let Some(old) = old else { return Ok(None) };
            check_slot_room(&tx,&parent_agent_id,Some(&child_agent_id),slot_budget+1)?;
            let now=now_ms();
            let changed=tx.execute("UPDATE agents SET slot_budget=?2,updated_at_ms=?3 WHERE id=?1 AND parent_agent_id=?4",params![child_agent_id,slot_budget,now,parent_agent_id])?;
            if changed!=1 { return Err(StoreError(SLOT_BUDGET_EXCEEDED.into())); }
            validate_slot_tree(&tx)?;
            insert_lifecycle_event(&tx, LifecycleEventInput { agent_id: &child_agent_id, actor_agent_id: Some(&parent_agent_id), action: "slot_changed", from_state: Some(&old.state), to_state: Some(&old.state), body: Some("Parent changed the child slot allocation."), now })?;
            let updated=tx.query_row(&format!("SELECT {AGENT_COLUMNS} FROM agents WHERE id=?1"),[&child_agent_id],row_agent)?;
            tx.commit()?;
            Ok(Some(updated))
        }).await
    }

    pub async fn set_agent_budget(
        &self,
        parent_agent_id: String,
        child_agent_id: String,
        budget_tokens: Option<i64>,
        budget_percent: Option<i64>,
    ) -> Result<Option<AgentRecord>, StoreError> {
        if (budget_tokens.is_none() == budget_percent.is_none())
            || budget_tokens.is_some_and(|budget| budget < 0)
            || budget_percent.is_some_and(|percent| !(1..=100).contains(&percent))
        {
            return Err(StoreError(AGENT_INVALID.into()));
        }
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let old = tx
                .query_row(
                    &format!(
                        "SELECT {AGENT_COLUMNS} FROM agents WHERE id=?1 AND parent_agent_id=?2"
                    ),
                    params![child_agent_id, parent_agent_id],
                    row_agent,
                )
                .optional()?;
            let Some(old) = old else { return Ok(None) };
            let resolved = resolve_delegation_budget(
                &tx,
                &parent_agent_id,
                budget_percent,
                budget_tokens,
                Some(&child_agent_id),
            )?;
            let updated =
                write_child_budget_in_tx(&tx, &parent_agent_id, &old, resolved, true, true)?;
            tx.commit()?;
            Ok(Some(updated))
        })
        .await
    }

    pub async fn raise_agent_budget(
        &self,
        parent_agent_id: String,
        child_agent_id: String,
        daily_token_budget: i64,
    ) -> Result<Option<AgentRecord>, StoreError> {
        if daily_token_budget < 0 {
            return Err(StoreError(AGENT_INVALID.into()));
        }
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let old = tx
                .query_row(
                    &format!(
                        "SELECT {AGENT_COLUMNS} FROM agents WHERE id=?1 AND parent_agent_id=?2"
                    ),
                    params![child_agent_id, parent_agent_id],
                    row_agent,
                )
                .optional()?;
            let Some(old) = old else { return Ok(None) };
            let updated = write_child_budget_in_tx(
                &tx,
                &parent_agent_id,
                &old,
                ResolvedAgentBudget {
                    budget_tokens: daily_token_budget,
                    budget_percent: None,
                },
                false,
                true,
            )?;
            tx.commit()?;
            Ok(Some(updated))
        })
        .await
    }

    pub async fn root_agent_usage_rollup(
        &self,
        root_agent_id: String,
    ) -> Result<Vec<AgentUsageRollup>, StoreError> {
        self.call(move |connection| {
            let mut statement=connection.prepare(
                "SELECT ?1,day,SUM(input_tokens),SUM(output_tokens),SUM(cached_tokens),SUM(calls) FROM (SELECT day,input_tokens,output_tokens,cached_tokens,1 AS calls FROM agent_usage_calls WHERE root_agent_id=?1 AND agent_id<>?1 UNION ALL SELECT day,input_tokens,output_tokens,cached_tokens,1 AS calls FROM bot_usage_calls WHERE bot_id=(SELECT bot_id FROM agents WHERE id=?1)) GROUP BY day ORDER BY day"
            )?;
            statement.query_map([root_agent_id],|row|Ok(AgentUsageRollup{root_agent_id:row.get(0)?,day:row.get(1)?,input_tokens:row.get(2)?,output_tokens:row.get(3)?,cached_tokens:row.get(4)?,calls:row.get(5)?}))?.collect::<Result<Vec<_>,_>>().map_err(Into::into)
        }).await
    }

    /// The lifecycle of one agent, newest first.
    pub async fn list_agent_lifecycle_events(
        &self,
        agent_id: String,
        limit: usize,
    ) -> Result<Vec<AgentLifecycleEvent>, StoreError> {
        let limit = limit.clamp(1, 500) as i64;
        self.call(move |connection| {
            let mut statement = connection.prepare(
                "SELECT id,agent_id,actor_agent_id,action,from_state,to_state,body,created_at_ms FROM agent_lifecycle_events WHERE agent_id=?1 ORDER BY created_at_ms DESC,id DESC LIMIT ?2",
            )?;
            let rows = statement.query_map(params![agent_id, limit], |row| {
                Ok(AgentLifecycleEvent {
                    id: row.get(0)?,
                    agent_id: row.get(1)?,
                    actor_agent_id: row.get(2)?,
                    action: row.get(3)?,
                    from_state: row.get(4)?,
                    to_state: row.get(5)?,
                    body: row.get(6)?,
                    created_at_ms: row.get(7)?,
                })
            })?;
            rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
        })
        .await
    }

    /// Provider spend under one agent today, including the bot ledger for a root.
    pub async fn agent_spent_today(&self, agent_id: String) -> Result<i64, StoreError> {
        self.call(move |connection| {
            Ok(connection.query_row(
                "WITH RECURSIVE tree(id) AS (SELECT id FROM agents WHERE id=?1 UNION ALL SELECT a.id FROM agents a JOIN tree t ON a.parent_agent_id=t.id) SELECT COALESCE((SELECT SUM(input_tokens+output_tokens) FROM agent_usage_calls WHERE agent_id IN (SELECT id FROM tree) AND day=strftime('%Y-%m-%d','now','localtime')),0)+CASE WHEN (SELECT bot_id FROM agents WHERE id=?1) IS NULL THEN 0 ELSE COALESCE((SELECT SUM(input_tokens+output_tokens) FROM bot_usage_calls WHERE bot_id=(SELECT bot_id FROM agents WHERE id=?1) AND day=strftime('%Y-%m-%d','now','localtime')),0) END",
                [&agent_id],
                |row| row.get(0),
            )?)
        }).await
    }

    /// What the tree under one root agent has spent today.
    pub async fn root_agent_spent_today(&self, root_agent_id: String) -> Result<i64, StoreError> {
        self.call(move |connection| {
            Ok(connection.query_row(
                "SELECT COALESCE(SUM(input_tokens+output_tokens),0) FROM agent_usage_calls WHERE root_agent_id=?1 AND day=strftime('%Y-%m-%d','now','localtime')",
                [&root_agent_id],
                |r| r.get(0),
            )?)
        })
        .await
    }

    /// The main agent of a bot, which is the root of that bot's tree.
    pub async fn bot_root_agent(&self, bot_id: String) -> Result<Option<String>, StoreError> {
        self.call(move |connection| {
            Ok(connection
                .query_row(
                    "SELECT id FROM agents WHERE bot_id=?1 AND kind='main' AND state<>'deleted' ORDER BY created_at_ms,id LIMIT 1",
                    [&bot_id],
                    |r| r.get(0),
                )
                .optional()?)
        })
        .await
    }

    pub async fn activate_agent(&self, id: String) -> Result<Option<AgentRecord>, StoreError> {
        self.call(move |connection| {
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let old=tx.query_row(&format!("SELECT {AGENT_COLUMNS} FROM agents WHERE id=?1"),[&id],row_agent).optional()?;
            let Some(old)=old else{return Ok(None)};
            if old.state!="paused" {return Err(StoreError(STATE_INVALID.into()));}
            let mut ancestor=old.parent_agent_id.clone();
            while let Some(parent_id)=ancestor {
                let value:Option<(String,Option<String>)>=tx.query_row("SELECT state,parent_agent_id FROM agents WHERE id=?1",[&parent_id],|row|Ok((row.get(0)?,row.get(1)?))).optional()?;
                let Some((state,next))=value else{return Err(StoreError(AGENT_CYCLE.into()))};
                if state!="active" {return Err(StoreError(STATE_INVALID.into()));}
                ancestor=next;
            }
            let now=now_ms();
            if old.kind=="main" {tx.execute("UPDATE bots SET state='active',updated_at_ms=?2 WHERE id=?1 AND state='paused'",params![old.bot_id,now])?;}
            tx.execute("WITH RECURSIVE tree(id) AS (SELECT id FROM agents WHERE id=?1 UNION ALL SELECT a.id FROM agents a JOIN tree t ON a.parent_agent_id=t.id) UPDATE agents SET state='active',updated_at_ms=?2 WHERE id IN (SELECT id FROM tree) AND state='paused'",params![id,now])?;
            validate_slot_tree(&tx)?;
            validate_token_tree(&tx)?;
            let updated=tx.query_row(&format!("SELECT {AGENT_COLUMNS} FROM agents WHERE id=?1"),[&id],row_agent)?;
            insert_lifecycle_event(&tx, LifecycleEventInput { agent_id: &id, actor_agent_id: old.parent_agent_id.as_deref(), action: "activated", from_state: Some(&old.state), to_state: Some("active"), body: None, now })?;
            tx.commit()?;
            Ok(Some(updated))
        }).await
    }

    pub async fn archive_agent_with_runs(
        &self,
        id: String,
    ) -> Result<Option<(AgentRecord, Vec<String>)>, StoreError> {
        self.call(move |connection| {
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let old=tx.query_row(&format!("SELECT {AGENT_COLUMNS} FROM agents WHERE id=?1"),[&id],row_agent).optional()?;
            let Some(old)=old else{return Ok(None)};
            if matches!(old.state.as_str(),"retired"|"archived"|"deleted") {return Err(StoreError(STATE_INVALID.into()));}
            let run_ids={let mut statement=tx.prepare("WITH RECURSIVE tree(id) AS (SELECT id FROM agents WHERE id=?1 UNION ALL SELECT a.id FROM agents a JOIN tree t ON a.parent_agent_id=t.id) SELECT id FROM runs WHERE agent_id IN (SELECT id FROM tree) AND status IN ('queued','streaming') ORDER BY id")?;statement.query_map([&id],|row|row.get::<_,String>(0))?.collect::<Result<Vec<_>,_>>()?};
            let now=now_ms();
            if old.kind=="main" {tx.execute("UPDATE bots SET state='retired',retired_at_ms=?2,updated_at_ms=?2 WHERE id=?1",params![old.bot_id,now])?;}
            tx.execute("WITH RECURSIVE tree(id) AS (SELECT id FROM agents WHERE id=?1 UNION ALL SELECT a.id FROM agents a JOIN tree t ON a.parent_agent_id=t.id) UPDATE runs SET status='cancelled',updated_at_ms=?2 WHERE agent_id IN (SELECT id FROM tree) AND status IN ('queued','streaming')",params![id,now])?;
            tx.execute("WITH RECURSIVE tree(id) AS (SELECT id FROM agents WHERE id=?1 UNION ALL SELECT a.id FROM agents a JOIN tree t ON a.parent_agent_id=t.id) UPDATE task_items SET state='cancelled',updated_at_ms=?2 WHERE assignee_agent_id IN (SELECT id FROM tree) AND state IN ('proposed','queued','running','blocked','review')",params![id,now])?;
            tx.execute("WITH RECURSIVE tree(id) AS (SELECT id FROM agents WHERE id=?1 UNION ALL SELECT a.id FROM agents a JOIN tree t ON a.parent_agent_id=t.id) UPDATE agent_wakes SET state='cancelled',finished_at_ms=?2,error_code='archived',error_message='The agent was archived.' WHERE agent_id IN (SELECT id FROM tree) AND state IN ('queued','claimed','running')",params![id,now])?;
            tx.execute("WITH RECURSIVE tree(id) AS (SELECT id FROM agents WHERE id=?1 UNION ALL SELECT a.id FROM agents a JOIN tree t ON a.parent_agent_id=t.id) UPDATE blackboard_entries SET status='superseded',updated_at_ms=?2 WHERE group_id IN (SELECT id FROM task_groups WHERE lead_agent_id IN (SELECT id FROM tree)) AND status<>'superseded'",params![id,now])?;
            tx.execute("WITH RECURSIVE tree(id) AS (SELECT id FROM agents WHERE id=?1 UNION ALL SELECT a.id FROM agents a JOIN tree t ON a.parent_agent_id=t.id) UPDATE task_groups SET state='archived',updated_at_ms=?2 WHERE lead_agent_id IN (SELECT id FROM tree) AND state NOT IN ('done','archived','cancelled','failed')",params![id,now])?;
            tx.execute("WITH RECURSIVE tree(id) AS (SELECT id FROM agents WHERE id=?1 UNION ALL SELECT a.id FROM agents a JOIN tree t ON a.parent_agent_id=t.id) UPDATE agents SET state='archived',archived_at_ms=?2,updated_at_ms=?2 WHERE id IN (SELECT id FROM tree) AND state NOT IN ('retired','deleted')",params![id,now])?;
            let updated=tx.query_row(&format!("SELECT {AGENT_COLUMNS} FROM agents WHERE id=?1"),[&id],row_agent)?;
            insert_lifecycle_event(&tx, LifecycleEventInput { agent_id: &id, actor_agent_id: old.parent_agent_id.as_deref(), action: "archived", from_state: Some(&old.state), to_state: Some(&updated.state), body: None, now })?;
            tx.commit()?;
            Ok(Some((updated,run_ids)))
        }).await
    }

    /// Bring a retired or archived agent back.
    ///
    /// Un-retiring has to reverse more than one state column. An archived
    /// subtree was cancelled with its work items, and a retired root belongs to
    /// a retired bot: the root therefore goes through the bot re-enlist path,
    /// so the bot cap and the name and folder uniqueness rules stay the ones
    /// the bots settings screen enforces.
    ///
    /// The agent and the descendants that were archived with it come back
    /// active. Their work items stay cancelled and their task groups stay
    /// archived: restoring an agent brings the agent back, it does not invent
    /// the work that was archived with it.
    pub async fn restore_agent(&self, id: String) -> Result<Option<AgentRecord>, StoreError> {
        let Some(old) = self.get_agent(id.clone()).await? else {
            return Ok(None);
        };
        if old.state == "deleted" {
            return Err(StoreError(STATE_INVALID.into()));
        }
        if matches!(old.state.as_str(), "active" | "provisioning" | "blocked") {
            return Ok(Some(old));
        }
        if !matches!(old.state.as_str(), "archived" | "retired") {
            return Err(StoreError(STATE_INVALID.into()));
        }
        // A retired bot is restored through the bot path; the trigger projects
        // the new bot state onto the root agent row, so that row is already
        // active by the time the subtree is restored. The state the owner
        // acted on is kept for the audit trail: the trigger would otherwise
        // make a restored root look like it was restored from "active".
        let original_state = old.state.clone();
        let mut reactivated_by_bot = false;
        if old.kind == "main" {
            let Some(bot_id) = old.bot_id.clone() else {
                return Err(StoreError(AGENT_UNKNOWN.into()));
            };
            let query_id = bot_id.clone();
            let bot_state = self
                .call(move |connection| {
                    Ok(connection
                        .query_row("SELECT state FROM bots WHERE id=?1", [&query_id], |row| {
                            row.get::<_, String>(0)
                        })
                        .optional()?)
                })
                .await?;
            if bot_state.as_deref() == Some("retired") {
                self.reenlist_bot(bot_id).await?;
                reactivated_by_bot = true;
            }
        }
        self.call(move |connection|{
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let current=tx.query_row(&format!("SELECT {AGENT_COLUMNS} FROM agents WHERE id=?1"),[&id],row_agent).optional()?;
            let Some(current)=current else{return Ok(None)};
            let restorable=matches!(current.state.as_str(),"archived"|"retired")||(reactivated_by_bot&&current.state=="active");
            if !restorable {return Err(StoreError(STATE_INVALID.into()));}
            // Every ancestor has to be live again, the same rule activation
            // follows: a restored agent under a retired parent could not be
            // woken by anybody.
            let mut ancestor=current.parent_agent_id.clone();
            while let Some(parent_id)=ancestor {
                let value:Option<(String,Option<String>)>=tx.query_row("SELECT state,parent_agent_id FROM agents WHERE id=?1",[&parent_id],|row|Ok((row.get(0)?,row.get(1)?))).optional()?;
                let Some((state,next))=value else{return Err(StoreError(AGENT_UNKNOWN.into()))};
                if state!="active" {return Err(StoreError(AGENT_RESTORE_REFUSED.into()));}
                ancestor=next;
            }
            let now=now_ms();
            tx.execute("WITH RECURSIVE tree(id) AS (SELECT id FROM agents WHERE id=?1 UNION ALL SELECT a.id FROM agents a JOIN tree t ON a.parent_agent_id=t.id) UPDATE agents SET state='active',archived_at_ms=NULL,retired_at_ms=NULL,updated_at_ms=?2 WHERE id IN (SELECT id FROM tree) AND (state IN ('archived','retired') OR id=?1)",params![id,now])?;
            validate_slot_tree(&tx)?;
            validate_token_tree(&tx)?;
            let updated=tx.query_row(&format!("SELECT {AGENT_COLUMNS} FROM agents WHERE id=?1"),[&id],row_agent)?;
            insert_lifecycle_event(&tx, LifecycleEventInput { agent_id: &id, actor_agent_id: current.parent_agent_id.as_deref(), action: "restored", from_state: Some(&original_state), to_state: Some(&updated.state), body: None, now })?;
            tx.commit()?;
            Ok(Some(updated))
        }).await
    }

    pub async fn repurpose_agent(
        &self,
        agent_id: String,
        title: String,
        goal: String,
        budget_tokens: i64,
    ) -> Result<TaskGroupRecord, StoreError> {
        if !bounded_text(&title, 1, 120) || !bounded_text(&goal, 1, 8000) || budget_tokens < 0 {
            return Err(StoreError(GROUP_INVALID.into()));
        }
        self.call(move |connection| {
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let lead=tx.query_row(&format!("SELECT {AGENT_COLUMNS} FROM agents WHERE id=?1"),[&agent_id],row_agent).optional()?.ok_or_else(||StoreError(AGENT_UNKNOWN.into()))?;
            if lead.kind!="lead" || matches!(lead.state.as_str(),"paused"|"retired"|"archived"|"deleted") {return Err(StoreError(STATE_INVALID.into()));}
            if budget_tokens>lead.daily_token_budget {return Err(StoreError(AGENT_TOKEN_BUDGET_EXCEEDED.into()));}
            let old_group:Option<TaskGroupRecord>=tx.query_row(&format!("SELECT {GROUP_COLUMNS} FROM task_groups WHERE lead_agent_id=?1 AND state NOT IN ('done','archived','cancelled','failed') ORDER BY updated_at_ms DESC,id DESC LIMIT 1"),[&agent_id],row_group).optional()?;
            let now=now_ms();
            let new_id=Uuid::new_v4().to_string();
            if let Some(old)=old_group.as_ref() {
                tx.execute("UPDATE task_groups SET state='archived',updated_at_ms=?2 WHERE id=?1",params![old.id,now])?;
                tx.execute("UPDATE blackboard_entries SET status='superseded',updated_at_ms=?2 WHERE group_id=?1 AND status<>'superseded'",params![old.id,now])?;
                tx.execute("UPDATE task_items SET state='cancelled',updated_at_ms=?2 WHERE group_id=?1 AND state IN ('proposed','queued','running','blocked','review')",params![old.id,now])?;
                tx.execute("UPDATE runs SET status='cancelled',updated_at_ms=?2 WHERE task_item_id IN (SELECT id FROM task_items WHERE group_id=?1) AND status IN ('queued','streaming')",params![old.id,now])?;
            }
            tx.execute("INSERT INTO task_groups(id,lead_agent_id,parent_group_id,title,goal,state,priority,budget_tokens,spent_tokens,deadline_ms,repurposed_from_group_id,created_at_ms,updated_at_ms) VALUES(?1,?2,?3,?4,?5,'active',3,?6,0,NULL,?7,?8,?8)",params![new_id,agent_id,old_group.as_ref().and_then(|group|group.parent_group_id.as_deref()),title.trim(),goal.trim(),budget_tokens,old_group.as_ref().map(|group|group.id.as_str()),now])?;
            insert_event(&tx,&new_id,None,Some(&agent_id),"created","Repurposed task group created.",now)?;
            insert_lifecycle_event(&tx, LifecycleEventInput { agent_id: &agent_id, actor_agent_id: lead.parent_agent_id.as_deref(), action: "repurposed", from_state: Some(&lead.state), to_state: Some(&lead.state), body: old_group.as_ref().map(|group|group.id.as_str()), now })?;
            let group=tx.query_row(&format!("SELECT {GROUP_COLUMNS} FROM task_groups WHERE id=?1"),[&new_id],row_group)?;
            tx.commit()?;
            Ok(group)
        }).await
    }

    pub async fn supersede_agent(
        &self,
        agent_id: String,
        successor_agent_id: String,
    ) -> Result<Option<TaskGroupRecord>, StoreError> {
        self.call(move |connection| {
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let old=tx.query_row(&format!("SELECT {AGENT_COLUMNS} FROM agents WHERE id=?1"),[&agent_id],row_agent).optional()?;
            let Some(old)=old else{return Ok(None)};
            let successor=tx.query_row(&format!("SELECT {AGENT_COLUMNS} FROM agents WHERE id=?1"),[&successor_agent_id],row_agent).optional()?.ok_or_else(||StoreError(AGENT_UNKNOWN.into()))?;
            if old.kind!="lead" || !matches!(successor.kind.as_str(),"main"|"lead") || successor.state!="active" || root_id(&tx,&old.id)?!=root_id(&tx,&successor.id)? || agent_is_descendant(&tx,&old.id,&successor.id)? {
                return Err(StoreError(STATE_INVALID.into()));
            }
            let group=tx.query_row(&format!("SELECT {GROUP_COLUMNS} FROM task_groups WHERE lead_agent_id=?1 AND state NOT IN ('done','archived','cancelled','failed') ORDER BY updated_at_ms DESC,id DESC LIMIT 1"),[&agent_id],row_group).optional()?;
            let Some(group)=group else{return Err(StoreError(GROUP_UNKNOWN.into()));};
            if group.budget_tokens>successor.daily_token_budget {return Err(StoreError(AGENT_TOKEN_BUDGET_EXCEEDED.into()));}
            let now=now_ms();
            tx.execute("UPDATE task_groups SET lead_agent_id=?2,updated_at_ms=?3 WHERE id=?1",params![group.id,successor_agent_id,now])?;
            tx.execute("WITH RECURSIVE tree(id) AS (SELECT id FROM agents WHERE id=?1 UNION ALL SELECT a.id FROM agents a JOIN tree t ON a.parent_agent_id=t.id) UPDATE agents SET state='paused',superseded_by=CASE WHEN id=?1 THEN ?2 ELSE superseded_by END,updated_at_ms=?3 WHERE id IN (SELECT id FROM tree) AND state IN ('active','blocked','provisioning')",params![agent_id,successor_agent_id,now])?;
            insert_lifecycle_event(&tx, LifecycleEventInput { agent_id: &agent_id, actor_agent_id: old.parent_agent_id.as_deref(), action: "superseded", from_state: Some(&old.state), to_state: Some("paused"), body: Some(&successor_agent_id), now })?;
            let updated=tx.query_row(&format!("SELECT {GROUP_COLUMNS} FROM task_groups WHERE id=?1"),[&group.id],row_group)?;
            tx.commit()?;
            Ok(Some(updated))
        }).await
    }

    pub async fn move_agent(
        &self,
        agent_id: String,
        new_parent_agent_id: String,
    ) -> Result<Option<AgentRecord>, StoreError> {
        self.call(move |connection| {
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let old=tx.query_row(&format!("SELECT {AGENT_COLUMNS} FROM agents WHERE id=?1"),[&agent_id],row_agent).optional()?;
            let Some(old)=old else{return Ok(None)};
            if old.kind=="main" {return Err(StoreError(STATE_INVALID.into()));}
            if old.parent_agent_id.as_deref()==Some(new_parent_agent_id.as_str()) {return Ok(Some(old));}
            let new_parent=tx.query_row(&format!("SELECT {AGENT_COLUMNS} FROM agents WHERE id=?1"),[&new_parent_agent_id],row_agent).optional()?.ok_or_else(||StoreError(AGENT_UNKNOWN.into()))?;
            if new_parent.state!="active" {return Err(StoreError(STATE_INVALID.into()));}
            check_parent_chain(&tx,&new_parent_agent_id,&agent_id)?;
            let child_tools:Vec<String>=serde_json::from_str(&tx.query_row("SELECT tools_json FROM agents WHERE id=?1",[&agent_id],|row|row.get::<_,String>(0))?).unwrap_or_default();
            let parent_tools:Vec<String>=serde_json::from_str(&tx.query_row("SELECT tools_json FROM agents WHERE id=?1",[&new_parent_agent_id],|row|row.get::<_,String>(0))?).unwrap_or_default();
            if child_tools.iter().any(|tool|!parent_tools.contains(tool)) {return Err(StoreError(AGENT_INVALID.into()));}
            let active=old.state=="active";
            if active {check_slot_room(&tx,&new_parent_agent_id,Some(&agent_id),old.slot_budget+1)?;}
            let new_root=root_id(&tx,&new_parent_agent_id)?.ok_or_else(||StoreError(AGENT_CYCLE.into()))?;
            let new_root_depth:i64=tx.query_row("SELECT depth FROM agents WHERE id=?1",[&new_parent_agent_id],|row|row.get::<_,i64>(0))?+1;
            let new_parent_workspace = new_parent.workspace_id.clone();
            let now=now_ms();
            tx.execute("UPDATE agents SET parent_agent_id=?2 WHERE id=?1",params![agent_id,new_parent_agent_id])?;
            tx.execute("WITH RECURSIVE tree(id,depth,resolved_workspace_id) AS (SELECT a.id,?2,CASE a.workspace_mode WHEN 'own' THEN a.workspace_id WHEN 'share' THEN ?3 ELSE NULL END FROM agents a WHERE a.id=?1 UNION ALL SELECT child.id,tree.depth+1,CASE child.workspace_mode WHEN 'own' THEN child.workspace_id WHEN 'share' THEN tree.resolved_workspace_id ELSE NULL END FROM agents child JOIN tree ON child.parent_agent_id=tree.id) UPDATE agents SET depth=(SELECT depth FROM tree WHERE tree.id=agents.id),workspace_id=(SELECT resolved_workspace_id FROM tree WHERE tree.id=agents.id),updated_at_ms=?4 WHERE id IN (SELECT id FROM tree)",params![agent_id,new_root_depth,new_parent_workspace,now])?;
            let count:i64=tx.query_row("WITH RECURSIVE tree(id) AS (SELECT id FROM agents WHERE id=?1 UNION ALL SELECT a.id FROM agents a JOIN tree t ON a.parent_agent_id=t.id) SELECT count(*) FROM tree",[&new_root],|row|row.get(0))?;
            if count>MAX_AGENTS_PER_ROOT {return Err(StoreError(AGENT_LIMIT_REACHED.into()));}
            validate_slot_tree(&tx)?;
            validate_token_tree(&tx)?;
            insert_lifecycle_event(&tx, LifecycleEventInput { agent_id: &agent_id, actor_agent_id: old.parent_agent_id.as_deref(), action: "moved", from_state: Some(&old.state), to_state: Some(&old.state), body: Some(&new_parent_agent_id), now })?;
            let updated=tx.query_row(&format!("SELECT {AGENT_COLUMNS} FROM agents WHERE id=?1"),[&agent_id],row_agent)?;
            tx.commit()?;
            Ok(Some(updated))
        }).await
    }
}

impl Store {
    pub async fn create_agent_note(
        &self,
        author_agent_id: String,
        subject_agent_id: String,
        body: String,
        tags: String,
    ) -> Result<AgentNoteRecord, StoreError> {
        if !bounded_text(&body, 1, 4000) || chars(&tags) > 400 {
            return Err(StoreError(AGENT_INVALID.into()));
        }
        self.call(move |connection| {
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            if !agent_is_descendant(&tx,&author_agent_id,&subject_agent_id)? || author_agent_id==subject_agent_id { return Err(StoreError(AGENT_INVALID.into())); }
            let id=Uuid::new_v4().to_string(); let now=now_ms();
            tx.execute("INSERT INTO agent_notes(id,author_agent_id,subject_agent_id,body,tags,created_at_ms,updated_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?6)",params![id,author_agent_id,subject_agent_id,body.trim(),tags.trim(),now])?;
            let note=tx.query_row("SELECT id,author_agent_id,subject_agent_id,body,tags,created_at_ms,updated_at_ms FROM agent_notes WHERE id=?1",[&id],|r|Ok(AgentNoteRecord{id:r.get(0)?,author_agent_id:r.get(1)?,subject_agent_id:r.get(2)?,body:r.get(3)?,tags:r.get(4)?,created_at_ms:r.get(5)?,updated_at_ms:r.get(6)?}))?;
            tx.commit()?; Ok(note)
        }).await
    }

    /// Notes are visible to their authors and ancestors, never to the subject;
    /// the combined candidate context is capped at 2 KiB.
    pub async fn agent_notes_for_candidate(
        &self,
        viewer_agent_id: String,
        subject_agent_id: String,
    ) -> Result<Vec<AgentNoteRecord>, StoreError> {
        self.call(move |connection| {
            if viewer_agent_id==subject_agent_id { return Ok(Vec::new()); }
            let rows={
                let mut s=connection.prepare("WITH RECURSIVE authors(id) AS (SELECT id FROM agents WHERE id=?1 UNION ALL SELECT a.id FROM agents a JOIN authors p ON a.parent_agent_id=p.id) SELECT id,author_agent_id,subject_agent_id,body,tags,created_at_ms,updated_at_ms FROM agent_notes WHERE subject_agent_id=?2 AND author_agent_id IN (SELECT id FROM authors) ORDER BY updated_at_ms DESC,id DESC LIMIT 500")?;
                s.query_map(params![viewer_agent_id,subject_agent_id],|r|Ok(AgentNoteRecord{id:r.get(0)?,author_agent_id:r.get(1)?,subject_agent_id:r.get(2)?,body:r.get(3)?,tags:r.get(4)?,created_at_ms:r.get(5)?,updated_at_ms:r.get(6)?}))?.collect::<Result<Vec<_>,_>>()?
            };
            let mut remaining=2048usize; let mut result=Vec::new();
            for mut note in rows {
                let overhead=note.id.len()+note.author_agent_id.len()+note.subject_agent_id.len()+note.tags.len();
                if overhead>=remaining { break; }
                note.body=truncate_to_bytes(&note.body,remaining-overhead);
                if note.body.is_empty(){break;}
                remaining-=overhead+note.body.len(); result.push(note);
            }
            Ok(result)
        }).await
    }

    pub async fn update_agent_note(
        &self,
        actor_agent_id: String,
        note_id: String,
        body: String,
        tags: String,
    ) -> Result<Option<AgentNoteRecord>, StoreError> {
        if !bounded_text(&body, 1, 4000) || chars(&tags) > 400 {
            return Err(StoreError(AGENT_INVALID.into()));
        }
        self.call(move |connection| {
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let existing:Option<(String,String)>=tx.query_row("SELECT author_agent_id,subject_agent_id FROM agent_notes WHERE id=?1",[&note_id],|r|Ok((r.get(0)?,r.get(1)?))).optional()?;
            let Some((author,subject))=existing else{return Ok(None)};
            if actor_agent_id==subject || !agent_is_descendant(&tx,&actor_agent_id,&author)? {return Err(StoreError(AGENT_INVALID.into()));}
            let now=now_ms(); tx.execute("UPDATE agent_notes SET body=?2,tags=?3,updated_at_ms=?4 WHERE id=?1",params![note_id,body.trim(),tags.trim(),now])?;
            let note=tx.query_row("SELECT id,author_agent_id,subject_agent_id,body,tags,created_at_ms,updated_at_ms FROM agent_notes WHERE id=?1",[&note_id],|r|Ok(AgentNoteRecord{id:r.get(0)?,author_agent_id:r.get(1)?,subject_agent_id:r.get(2)?,body:r.get(3)?,tags:r.get(4)?,created_at_ms:r.get(5)?,updated_at_ms:r.get(6)?}))?;
            tx.commit()?; Ok(Some(note))
        }).await
    }

    pub async fn delete_agent_note(
        &self,
        actor_agent_id: String,
        note_id: String,
    ) -> Result<bool, StoreError> {
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let existing: Option<(String, String)> = tx
                .query_row(
                    "SELECT author_agent_id,subject_agent_id FROM agent_notes WHERE id=?1",
                    [&note_id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let Some((author, subject)) = existing else {
                return Ok(false);
            };
            if actor_agent_id == subject || !agent_is_descendant(&tx, &actor_agent_id, &author)? {
                return Err(StoreError(AGENT_INVALID.into()));
            }
            tx.execute("DELETE FROM agent_notes WHERE id=?1", [note_id])?;
            tx.commit()?;
            Ok(true)
        })
        .await
    }

    pub async fn create_blackboard_entry(
        &self,
        group_id: String,
        author_agent_id: String,
        kind: String,
        title: String,
        body: String,
        tags: String,
    ) -> Result<BlackboardEntryRecord, StoreError> {
        if !matches!(
            kind.as_str(),
            "finding" | "claim" | "decision" | "question" | "artifact" | "status"
        ) || !bounded_text(&title, 1, 160)
            || !bounded_text(&body, 1, 8000)
            || chars(&tags) > 400
        {
            return Err(StoreError(ITEM_INVALID.into()));
        }
        self.call(move |connection| {
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let group:Option<(String,String)>=tx.query_row("SELECT lead_agent_id,state FROM task_groups WHERE id=?1",[&group_id],|r|Ok((r.get(0)?,r.get(1)?))).optional()?;
            let Some((lead,state))=group else{return Err(StoreError(GROUP_UNKNOWN.into()));};
            if matches!(state.as_str(),"done"|"archived"|"cancelled"|"failed") || !agent_is_descendant(&tx,&lead,&author_agent_id)? {return Err(StoreError(STATE_INVALID.into()));}
            let id=Uuid::new_v4().to_string(); let now=now_ms();
            tx.execute("INSERT INTO blackboard_entries(id,group_id,author_agent_id,kind,title,body,tags,status,created_at_ms,updated_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7,'open',?8,?8)",params![id,group_id,author_agent_id,kind,title.trim(),body.trim(),tags.trim(),now])?;
            let entry=tx.query_row("SELECT id,group_id,author_agent_id,kind,title,body,tags,status,created_at_ms,updated_at_ms FROM blackboard_entries WHERE id=?1",[&id],|r|Ok(BlackboardEntryRecord{id:r.get(0)?,group_id:r.get(1)?,author_agent_id:r.get(2)?,kind:r.get(3)?,title:r.get(4)?,body:r.get(5)?,tags:r.get(6)?,status:r.get(7)?,created_at_ms:r.get(8)?,updated_at_ms:r.get(9)?}))?;
            tx.commit()?; Ok(entry)
        }).await
    }

    pub async fn blackboard_view(
        &self,
        group_id: String,
        viewer_agent_id: String,
    ) -> Result<Vec<BlackboardEntryRecord>, StoreError> {
        self.call(move |connection| {
            let lead:Option<String>=connection.query_row("SELECT lead_agent_id FROM task_groups WHERE id=?1",[&group_id],|r|r.get(0)).optional()?;
            let Some(lead)=lead else{return Err(StoreError(GROUP_UNKNOWN.into()));};
            let member=agent_is_descendant(connection,&lead,&viewer_agent_id)?;
            let root=root_id(connection,&lead)?;
            if !member && root.as_deref()!=Some(viewer_agent_id.as_str()) {return Err(StoreError(AGENT_INVALID.into()));}
            let rows={
                let mut s=connection.prepare("SELECT id,group_id,author_agent_id,kind,title,body,tags,status,created_at_ms,updated_at_ms FROM blackboard_entries WHERE group_id=?1 ORDER BY updated_at_ms DESC,id DESC LIMIT 500")?;
                s.query_map([group_id],|r|Ok(BlackboardEntryRecord{id:r.get(0)?,group_id:r.get(1)?,author_agent_id:r.get(2)?,kind:r.get(3)?,title:r.get(4)?,body:r.get(5)?,tags:r.get(6)?,status:r.get(7)?,created_at_ms:r.get(8)?,updated_at_ms:r.get(9)?}))?.collect::<Result<Vec<_>,_>>()?
            };
            let mut remaining=4096usize; let mut result=Vec::new();
            for mut entry in rows {
                let overhead=entry.id.len()+entry.group_id.len()+entry.author_agent_id.len()+entry.kind.len()+entry.title.len()+entry.tags.len()+entry.status.len();
                if overhead>=remaining {break;}
                entry.body=truncate_to_bytes(&entry.body,remaining-overhead);
                if entry.body.is_empty(){break;}
                remaining-=overhead+entry.body.len(); result.push(entry);
            }
            Ok(result)
        }).await
    }

    pub async fn update_blackboard_entry(
        &self,
        input: UpdateBlackboardEntryInput,
    ) -> Result<Option<BlackboardEntryRecord>, StoreError> {
        let UpdateBlackboardEntryInput {
            actor_agent_id,
            entry_id,
            kind,
            title,
            body,
            tags,
            status,
        } = input;
        if !matches!(
            kind.as_str(),
            "finding" | "claim" | "decision" | "question" | "artifact" | "status"
        ) || !matches!(status.as_str(), "open" | "resolved" | "superseded")
            || !bounded_text(&title, 1, 160)
            || !bounded_text(&body, 1, 8000)
            || chars(&tags) > 400
        {
            return Err(StoreError(ITEM_INVALID.into()));
        }
        self.call(move |connection| {
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let existing:Option<(String,String,String)>=tx.query_row("SELECT e.group_id,e.author_agent_id,g.lead_agent_id FROM blackboard_entries e JOIN task_groups g ON g.id=e.group_id WHERE e.id=?1",[&entry_id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?;
            let Some((group,author,lead))=existing else{return Ok(None)};
            let root=root_id(&tx,&lead)?;
            if actor_agent_id!=author && actor_agent_id!=lead && root.as_deref()!=Some(actor_agent_id.as_str()) {return Err(StoreError(AGENT_INVALID.into()));}
            let state:String=tx.query_row("SELECT state FROM task_groups WHERE id=?1",[&group],|r|r.get(0))?;
            if matches!(state.as_str(),"done"|"archived"|"cancelled"|"failed") {return Err(StoreError(STATE_INVALID.into()));}
            let now=now_ms(); tx.execute("UPDATE blackboard_entries SET kind=?2,title=?3,body=?4,tags=?5,status=?6,updated_at_ms=?7 WHERE id=?1",params![entry_id,kind,title.trim(),body.trim(),tags.trim(),status,now])?;
            let entry=tx.query_row("SELECT id,group_id,author_agent_id,kind,title,body,tags,status,created_at_ms,updated_at_ms FROM blackboard_entries WHERE id=?1",[&entry_id],|r|Ok(BlackboardEntryRecord{id:r.get(0)?,group_id:r.get(1)?,author_agent_id:r.get(2)?,kind:r.get(3)?,title:r.get(4)?,body:r.get(5)?,tags:r.get(6)?,status:r.get(7)?,created_at_ms:r.get(8)?,updated_at_ms:r.get(9)?}))?;
            tx.commit()?; Ok(Some(entry))
        }).await
    }

    pub async fn delete_blackboard_entry(
        &self,
        actor_agent_id: String,
        entry_id: String,
    ) -> Result<bool, StoreError> {
        self.call(move |connection| {
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let existing:Option<(String,String,String)>=tx.query_row("SELECT e.group_id,e.author_agent_id,g.lead_agent_id FROM blackboard_entries e JOIN task_groups g ON g.id=e.group_id WHERE e.id=?1",[&entry_id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?;
            let Some((group,author,lead))=existing else{return Ok(false)};
            let root=root_id(&tx,&lead)?;
            if actor_agent_id!=author && actor_agent_id!=lead && root.as_deref()!=Some(actor_agent_id.as_str()) {return Err(StoreError(AGENT_INVALID.into()));}
            let state:String=tx.query_row("SELECT state FROM task_groups WHERE id=?1",[&group],|r|r.get(0))?;
            if matches!(state.as_str(),"done"|"archived"|"cancelled"|"failed") {return Err(StoreError(STATE_INVALID.into()));}
            tx.execute("DELETE FROM blackboard_entries WHERE id=?1",[entry_id])?; tx.commit()?; Ok(true)
        }).await
    }

    pub async fn verify_task_item(
        &self,
        actor_agent_id: String,
        item_id: String,
        decision: String,
        notes: String,
    ) -> Result<Option<TaskItemRecord>, StoreError> {
        if !matches!(decision.as_str(), "verified" | "rejected") || chars(&notes) > 4000 {
            return Err(StoreError(ITEM_INVALID.into()));
        }
        self.call(move |connection| {
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let old=tx.query_row(&format!("SELECT {ITEM_COLUMNS} FROM task_items WHERE id=?1"),[&item_id],row_item).optional()?;
            let Some(old)=old else{return Ok(None)};
            let lead:String=tx.query_row("SELECT lead_agent_id FROM task_groups WHERE id=?1",[&old.group_id],|r|r.get(0))?;
            if old.state!="review" || root_id(&tx,&actor_agent_id)?!=root_id(&tx,&lead)? || old.assignee_agent_id.as_deref()==Some(actor_agent_id.as_str()) {return Err(StoreError(STATE_INVALID.into()));}
            let now=now_ms();
            let (state,verification,verified_at,blocked,event_kind,event_body)=if decision=="verified" {
                ("done","verified",Some(now),None,"verified",if notes.trim().is_empty(){"Work item verified.".to_owned()}else{notes.trim().to_owned()})
            } else {
                let rejects:i64=tx.query_row("SELECT count(*) FROM task_events WHERE item_id=?1 AND kind='rejected'",[&item_id],|r|r.get(0))?;
                let state=if rejects==0 {"queued"} else {"review"};
                (state,"rejected",None,Some(notes.chars().take(500).collect::<String>()),"rejected",if notes.trim().is_empty(){"Work item rejected.".to_owned()}else{notes.trim().to_owned()})
            };
            tx.execute("UPDATE task_items SET state=?2,verification=?3,verified_by_agent_id=CASE WHEN ?3='verified' THEN ?4 ELSE NULL END,verified_at_ms=?5,waived_by_owner=0,blocked_reason=?6,attempts=attempts+CASE WHEN ?3='rejected' THEN 1 ELSE 0 END,updated_at_ms=?7 WHERE id=?1 AND state='review'",params![item_id,state,verification,actor_agent_id,verified_at,blocked,now])?;
            insert_event(&tx,&old.group_id,Some(&item_id),Some(&actor_agent_id),event_kind,&event_body,now)?;
            if decision == "verified" {
                let _ = super::agent_memory::insert_task_episode(&tx,&item_id,&event_body,now)?;
            }
            if decision == "rejected" && state == "queued" {
                // A first rejection returns the item to the queue, so its assignee
                // has to run again. The wake row is the only trigger for an agent
                // run, so it is written in the same transaction as the rejection:
                // a requeued item with no wake would never be retried. The second
                // rejection stays in review for the owner and wakes nobody.
                if let Some(assignee) = old.assignee_agent_id.as_deref() {
                    let runnable: bool = tx.query_row(
                        "SELECT EXISTS(SELECT 1 FROM agents WHERE id=?1 AND parent_agent_id IS NOT NULL AND state='active')",
                        [assignee],
                        |row| row.get(0),
                    )?;
                    if runnable {
                        let reason = format!(
                            "Your work item {} was rejected and returned to the queue: {}",
                            old.title,
                            notes.trim()
                        );
                        let _ = enqueue_wake_in_tx(&tx, assignee, "report", &reason, now)?;
                    }
                }
            }
            let item=tx.query_row(&format!("SELECT {ITEM_COLUMNS} FROM task_items WHERE id=?1"),[&item_id],row_item)?;
            tx.commit()?; Ok(Some(item))
        }).await
    }

    /// Call only from an owner-authenticated path.
    pub async fn waive_task_item(
        &self,
        item_id: String,
        notes: String,
    ) -> Result<Option<TaskItemRecord>, StoreError> {
        if chars(&notes) > 4000 {
            return Err(StoreError(ITEM_INVALID.into()));
        }
        self.call(move |connection| {
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let old=tx.query_row(&format!("SELECT {ITEM_COLUMNS} FROM task_items WHERE id=?1"),[&item_id],row_item).optional()?;
            let Some(old)=old else{return Ok(None)};
            if matches!(old.state.as_str(),"done"|"cancelled"|"failed") {return Err(StoreError(STATE_INVALID.into()));}
            let now=now_ms();
            let body=if notes.trim().is_empty(){"Owner waived verification.".to_owned()}else{format!("Owner waived verification: {}",notes.trim())};
            tx.execute("UPDATE task_items SET state='done',verification='verified',verified_by_agent_id=NULL,verified_at_ms=?2,waived_by_owner=1,blocked_reason=NULL,updated_at_ms=?2 WHERE id=?1",params![item_id,now])?;
            insert_event(&tx,&old.group_id,Some(&item_id),None,"verified",&body,now)?;
            let _ = super::agent_memory::insert_task_episode(&tx,&item_id,&body,now)?;
            let item=tx.query_row(&format!("SELECT {ITEM_COLUMNS} FROM task_items WHERE id=?1"),[&item_id],row_item)?;
            tx.commit()?; Ok(Some(item))
        }).await
    }

    pub async fn owner_queue(
        &self,
        root_agent_id: String,
    ) -> Result<Vec<OwnerQueueItem>, StoreError> {
        self.call(move |connection| {
            let root:Option<Option<String>>=connection.query_row("SELECT bot_id FROM agents WHERE id=?1 AND parent_agent_id IS NULL",[&root_agent_id],|r|r.get(0)).optional()?;
            let Some(bot_id)=root else{return Err(StoreError(AGENT_UNKNOWN.into()));};
            let now=now_ms();
            let sql=r#"WITH RECURSIVE tree(id) AS (SELECT ?1 UNION ALL SELECT a.id FROM agents a JOIN tree t ON a.parent_agent_id=t.id)
                SELECT id,kind,group_id,group_title,item_id,agent_id,reason,created_at_ms FROM (
                  SELECT m.id AS id,'root_question' AS kind,m.group_id AS group_id,g.title AS group_title,NULL AS item_id,m.from_agent_id AS agent_id,m.body AS reason,m.created_at_ms AS created_at_ms FROM agent_messages m LEFT JOIN task_groups g ON g.id=m.group_id WHERE m.from_agent_id=?1 AND m.kind='question' AND m.status='open'
                  UNION ALL
                  SELECT i.id,CASE i.state WHEN 'review' THEN 'work_review' ELSE 'work_blocked' END,i.group_id,g.title,i.id,i.assignee_agent_id,COALESCE(i.blocked_reason,CASE i.state WHEN 'review' THEN 'Awaiting verification.' ELSE 'Work item is blocked.' END),i.updated_at_ms FROM task_items i JOIN task_groups g ON g.id=i.group_id WHERE g.lead_agent_id IN (SELECT id FROM tree) AND i.state IN ('review','blocked')
                  UNION ALL
                  SELECT a.id,'mcp_review',NULL,NULL,NULL,NULL,'Pending MCP review: '||a.server_id||'/'||a.tool_name,a.created_at_ms FROM bot_mcp_approvals a WHERE a.bot_id=?2 AND a.status='pending' AND a.expires_at_ms>?3
                  UNION ALL
                  SELECT p.id,'memory_proposal',NULL,NULL,NULL,NULL,p.title,p.created_at_ms FROM memory_proposals p WHERE p.bot_id=?2 AND p.status='pending' AND NOT EXISTS (SELECT 1 FROM memory_proposal_notices n WHERE n.proposal_id=p.id)
                  UNION ALL
                  SELECT m.id,'agent_request',NULL,NULL,NULL,m.from_agent_id,m.body,m.created_at_ms FROM agent_messages m WHERE m.to_agent_id=?1 AND m.kind='request' AND m.status='open'
                  UNION ALL
                  SELECT m.id,'quarantined_memory',NULL,NULL,NULL,a.id,m.title,m.updated_at_ms FROM memories m JOIN agents a ON a.folder_id=m.folder_id WHERE a.id IN (SELECT id FROM tree) AND m.origin='autonomous' AND m.status='quarantined'
                  UNION ALL
                  SELECT p.id,'memory_proposal_expiring',NULL,NULL,NULL,NULL,'Expires within 24 hours: '||p.title,n.notified_at_ms FROM memory_proposal_notices n JOIN memory_proposals p ON p.id=n.proposal_id WHERE p.bot_id=?2 AND p.status='pending'
                  UNION ALL
                  SELECT p.id,'memory_proposal_expired',NULL,NULL,NULL,NULL,COALESCE(p.stale_reason,'Proposal expired.'),COALESCE(p.resolved_at_ms,p.created_at_ms) FROM memory_proposals p WHERE p.bot_id=?2 AND p.status='expired' AND p.stale_reason IS NOT NULL
                ) ORDER BY created_at_ms,id"#;
            let mut statement=connection.prepare(sql)?;
            statement.query_map(params![root_agent_id,bot_id,now],|r|Ok(OwnerQueueItem{id:r.get(0)?,kind:r.get(1)?,group_id:r.get(2)?,group_title:r.get(3)?,item_id:r.get(4)?,agent_id:r.get(5)?,reason:r.get(6)?,created_at_ms:r.get(7)?,capability:None}))?.collect::<Result<Vec<_>,_>>().map_err(Into::into)
        }).await
    }
}

#[cfg(test)]
mod a004_tests {
    use super::*;
    use crate::NewCodingWorkspace;
    use tempfile::tempdir;

    async fn setup() -> (tempfile::TempDir, Store) {
        let dir = tempdir().unwrap();
        let store = Store::open(dir.path().join("a004.sqlite")).await.unwrap();
        (dir, store)
    }

    async fn make_root(store: &Store, name: &str, slots: i64, tokens: i64) -> AgentRecord {
        let bot = store.create_bot(Some(name.into())).await.unwrap();
        let root = store
            .list_agents(None)
            .await
            .unwrap()
            .into_iter()
            .map(|node| node.agent)
            .find(|agent| agent.bot_id.as_deref() == Some(bot.id.as_str()))
            .unwrap();
        store
            .update_agent(
                root.id.clone(),
                AgentPatch {
                    slot_budget: Some(slots),
                    daily_token_budget: Some(tokens),
                    ..Default::default()
                },
            )
            .await
            .unwrap()
            .unwrap()
    }

    async fn make_agent(
        store: &Store,
        parent: &AgentRecord,
        kind: &str,
        name: &str,
        slots: i64,
        tokens: i64,
    ) -> AgentRecord {
        store
            .create_agent(NewAgent {
                kind: kind.into(),
                parent_agent_id: parent.id.clone(),
                lifetime: if kind == "lead" {
                    "persistent".into()
                } else {
                    "ephemeral".into()
                },
                name: name.into(),
                instructions: None,
                slot_budget: slots,
                daily_token_budget: tokens,
                model_connection_id: None,
                model_id: None,
            })
            .await
            .unwrap()
    }

    async fn a011_root(store: &Store, name: &str) -> (AgentRecord, String) {
        let bot = store.create_bot(Some(name.into())).await.unwrap();
        let root = store
            .list_agents(None)
            .await
            .unwrap()
            .into_iter()
            .map(|node| node.agent)
            .find(|agent| agent.bot_id.as_deref() == Some(bot.id.as_str()))
            .unwrap();
        let root = store
            .update_agent(
                root.id.clone(),
                AgentPatch {
                    slot_budget: Some(20),
                    daily_token_budget: Some(2_000_000),
                    ..Default::default()
                },
            )
            .await
            .unwrap()
            .unwrap();
        (root, bot.conversation_id)
    }

    fn a011_workspace(id: &str, conversation_id: Option<String>) -> NewCodingWorkspace {
        NewCodingWorkspace {
            id: id.into(),
            title: format!("Workspace {id}"),
            conversation_id,
            root_path: format!("/workspace/{id}"),
            home_path: format!("/workspace/{id}/home"),
            runtime_version: None,
        }
    }

    fn a011_delegation(
        title: &str,
        idempotency_key: &str,
        workspace_mode: Option<&str>,
        workspace: Option<NewCodingWorkspace>,
        budget_tokens: i64,
    ) -> DelegateAgent {
        DelegateAgent {
            kind: "subagent".into(),
            lifetime: "ephemeral".into(),
            title: title.into(),
            goal: "Perform a bounded workspace task".into(),
            acceptance: "Return a bounded result".into(),
            tools: Some(Vec::new()),
            tools_mode: None,
            slot_budget: 0,
            budget_tokens: Some(budget_tokens),
            budget_percent: None,
            deadline_ms: None,
            group_id: None,
            item_id: None,
            workspace_mode: workspace_mode.map(str::to_owned),
            workspace,
            idempotency_key: idempotency_key.into(),
        }
    }

    async fn make_group(
        store: &Store,
        lead: &AgentRecord,
        title: &str,
        budget: i64,
    ) -> TaskGroupRecord {
        let group = store
            .create_task_group(NewTaskGroup {
                id: None,
                lead_agent_id: lead.id.clone(),
                parent_group_id: None,
                title: title.into(),
                goal: "A bounded store test task".into(),
                priority: 3,
                budget_tokens: budget,
                deadline_ms: None,
            })
            .await
            .unwrap();
        store
            .transition_task_group(group.id.clone(), "active".into())
            .await
            .unwrap()
            .unwrap()
    }

    async fn make_review_item(
        store: &Store,
        group: &TaskGroupRecord,
        assignee: &AgentRecord,
        title: &str,
    ) -> TaskItemRecord {
        let item = store
            .create_task_item(
                group.id.clone(),
                NewTaskItem {
                    id: None,
                    parent_item_id: None,
                    title: title.into(),
                    goal: "Complete the test item".into(),
                    acceptance: "A reviewer can decide".into(),
                    assignee_agent_id: Some(assignee.id.clone()),
                    budget_tokens: 0,
                    deadline_ms: None,
                },
            )
            .await
            .unwrap();
        store
            .call({
                let id = item.id.clone();
                move |connection| {
                    connection.execute("UPDATE task_items SET state='review' WHERE id=?1", [id])?;
                    Ok(())
                }
            })
            .await
            .unwrap();
        store
            .get_task_group(group.id.clone())
            .await
            .unwrap()
            .unwrap()
            .items
            .into_iter()
            .find(|row| row.id == item.id)
            .unwrap()
    }

    #[tokio::test]
    async fn slot_allocation_pause_and_activation_check_every_ancestor() {
        let (_dir, store) = setup().await;
        let root = make_root(&store, "A004 slots", 3, 10_000).await;
        let paused = make_agent(&store, &root, "lead", "Paused specialist", 1, 7_000).await;
        let specialist =
            make_agent(&store, &paused, "subagent", "Nested specialist", 0, 1_000).await;
        store.pause_agent(paused.id.clone()).await.unwrap();
        assert_eq!(
            store
                .get_agent(specialist.id.clone())
                .await
                .unwrap()
                .unwrap()
                .state,
            "paused"
        );
        let live = make_agent(&store, &root, "lead", "Live specialist", 0, 2_000).await;
        store
            .allocate_agent_slots(root.id.clone(), live.id.clone(), 1)
            .await
            .unwrap();
        assert_eq!(
            store
                .allocate_agent_slots(root.id.clone(), live.id.clone(), 3)
                .await
                .unwrap_err()
                .0,
            SLOT_BUDGET_EXCEEDED
        );
        let active = store.active_subtree_agents(root.id.clone()).await.unwrap();
        assert!(!active.iter().any(|agent| agent.id == paused.id));
        assert_eq!(
            store.activate_agent(paused.id.clone()).await.unwrap_err().0,
            SLOT_BUDGET_EXCEEDED
        );
        let lifecycle: i64=store.call({let id=paused.id.clone();move |c|c.query_row("SELECT count(*) FROM agent_lifecycle_events WHERE agent_id=?1 AND action='paused'",[id],|r|r.get(0)).map_err(Into::into)}).await.unwrap();
        assert_eq!(lifecycle, 1);
        let group = make_group(&store, &live, "live group", 100).await;
        assert_eq!(
            store.delete_agent(live.id).await.unwrap_err().0,
            STATE_INVALID
        );
        assert_eq!(
            store
                .get_task_group(group.id)
                .await
                .unwrap()
                .unwrap()
                .group
                .state,
            "active"
        );
    }

    #[tokio::test]
    async fn token_budgets_attenuate_and_only_parent_can_raise() {
        let (_dir, store) = setup().await;
        let root = make_root(&store, "A004 budgets", 10, 1_500_000).await;
        let lead = make_agent(&store, &root, "lead", "Budget lead", 0, 700_000).await;
        assert_eq!(
            store
                .create_agent(NewAgent {
                    kind: "lead".into(),
                    parent_agent_id: root.id.clone(),
                    lifetime: "persistent".into(),
                    name: "Overcommitted sibling".into(),
                    instructions: None,
                    slot_budget: 0,
                    daily_token_budget: 900_000,
                    model_connection_id: None,
                    model_id: None
                })
                .await
                .unwrap_err()
                .0,
            AGENT_TOKEN_BUDGET_EXCEEDED
        );
        store
            .raise_agent_budget(root.id.clone(), lead.id.clone(), 800_000)
            .await
            .unwrap();
        assert_eq!(
            store
                .raise_agent_budget(root.id.clone(), lead.id.clone(), 1_600_000)
                .await
                .unwrap_err()
                .0,
            AGENT_TOKEN_BUDGET_EXCEEDED
        );
        assert_eq!(
            store
                .update_agent(
                    lead.id.clone(),
                    AgentPatch {
                        daily_token_budget: Some(900_000),
                        ..Default::default()
                    }
                )
                .await
                .unwrap_err()
                .0,
            AGENT_BUDGET_RAISE_REFUSED
        );
        assert_eq!(
            store
                .create_agent(NewAgent {
                    kind: "subagent".into(),
                    parent_agent_id: lead.id.clone(),
                    lifetime: "ephemeral".into(),
                    name: "Too much".into(),
                    instructions: None,
                    slot_budget: 0,
                    daily_token_budget: 900_000,
                    model_connection_id: None,
                    model_id: None
                })
                .await
                .unwrap_err()
                .0,
            AGENT_TOKEN_BUDGET_EXCEEDED
        );
    }

    #[tokio::test]
    async fn repurpose_and_supersede_are_atomic_and_preserve_the_folder() {
        let (_dir, store) = setup().await;
        let root = make_root(&store, "A004 lifecycle", 20, 20_000).await;
        let old = make_agent(&store, &root, "lead", "Old lead", 2, 8_000).await;
        let successor = make_agent(&store, &root, "lead", "Successor", 2, 8_000).await;
        let folder = old.folder_id.clone();
        let group = make_group(&store, &old, "Old group", 2_000).await;
        store
            .create_blackboard_entry(
                group.id.clone(),
                old.id.clone(),
                "finding".into(),
                "Evidence".into(),
                "Retain the record".into(),
                "audit".into(),
            )
            .await
            .unwrap();
        let replacement = store
            .repurpose_agent(
                old.id.clone(),
                "New group".into(),
                "A new goal".into(),
                1_000,
            )
            .await
            .unwrap();
        assert_eq!(
            replacement.repurposed_from_group_id.as_deref(),
            Some(group.id.as_str())
        );
        assert_eq!(
            store
                .get_task_group(group.id.clone())
                .await
                .unwrap()
                .unwrap()
                .group
                .state,
            "archived"
        );
        assert_eq!(
            store
                .blackboard_view(group.id.clone(), root.id.clone())
                .await
                .unwrap()[0]
                .status,
            "superseded"
        );
        assert_eq!(
            store
                .get_agent(old.id.clone())
                .await
                .unwrap()
                .unwrap()
                .folder_id,
            folder
        );
        let reassigned = store
            .supersede_agent(old.id.clone(), successor.id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(reassigned.lead_agent_id, successor.id);
        let old_after = store.get_agent(old.id.clone()).await.unwrap().unwrap();
        assert_eq!(old_after.state, "paused");
        assert_eq!(
            old_after.superseded_by.as_deref(),
            Some(reassigned.lead_agent_id.as_str())
        );
        assert_eq!(old_after.folder_id, folder);
        let actions:Vec<String>=store.call({let id=old.id.clone();move |c|{let mut s=c.prepare("SELECT action FROM agent_lifecycle_events WHERE agent_id=?1 ORDER BY created_at_ms,id")?;s.query_map([id],|r|r.get(0))?.collect::<Result<Vec<_>,_>>().map_err(Into::into)}}).await.unwrap();
        assert!(actions.contains(&"repurposed".into()));
        assert!(actions.contains(&"superseded".into()));
    }

    #[tokio::test]
    async fn moves_refuse_cycles_and_destination_overflow_and_refresh_depth() {
        let (_dir, store) = setup().await;
        let root = make_root(&store, "A004 moves", 20, 20_000).await;
        let moving = make_agent(&store, &root, "lead", "Moving lead", 1, 5_000).await;
        let child = make_agent(&store, &moving, "subagent", "Moving child", 0, 500).await;
        let destination = make_agent(&store, &root, "lead", "Destination", 2, 5_000).await;
        let moved = store
            .move_agent(moving.id.clone(), destination.id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            moved.parent_agent_id.as_deref(),
            Some(destination.id.as_str())
        );
        assert_eq!(moved.depth, destination.depth + 1);
        assert_eq!(
            store
                .get_agent(child.id.clone())
                .await
                .unwrap()
                .unwrap()
                .depth,
            moved.depth + 1
        );
        assert_eq!(
            store
                .move_agent(destination.id.clone(), child.id.clone())
                .await
                .unwrap_err()
                .0,
            AGENT_CYCLE
        );
        let full = make_agent(&store, &root, "lead", "Full destination", 0, 1_000).await;
        let other = make_agent(&store, &root, "lead", "Overflow target", 0, 1_000).await;
        assert_eq!(
            store.move_agent(other.id, full.id).await.unwrap_err().0,
            SLOT_BUDGET_EXCEEDED
        );
    }

    #[tokio::test]
    async fn delegation_allocates_own_shares_or_withholds_and_requires_a_descriptor() {
        let (_dir, store) = setup().await;
        let (root, root_conversation) = a011_root(&store, "A011 allocation").await;
        let root_workspace = store
            .create_coding_workspace(a011_workspace("a011-shared-root", Some(root_conversation)))
            .await
            .unwrap();
        let root = store.get_agent(root.id.clone()).await.unwrap().unwrap();

        assert_eq!(
            store
                .delegate_agent(
                    root.id.clone(),
                    a011_delegation("Own default", "a011-own-default", None, None, 250_000),
                    vec![],
                )
                .await
                .unwrap_err()
                .0,
            AGENT_WORKSPACE_DESCRIPTOR_REQUIRED
        );
        let own_result = store
            .delegate_agent(
                root.id.clone(),
                a011_delegation(
                    "Own default",
                    "a011-own-default",
                    None,
                    Some(a011_workspace("a011-own-child", None)),
                    250_000,
                ),
                vec![],
            )
            .await
            .unwrap();
        let own = store.get_agent(own_result.agent_id).await.unwrap().unwrap();
        assert_eq!(own.workspace_mode, "own");
        let own_workspace = store
            .live_coding_workspace_for_conversation(own.conversation_id.clone().unwrap())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(own.workspace_id.as_deref(), Some(own_workspace.id.as_str()));
        assert_eq!(own_workspace.state, "stopped");
        assert_eq!(own_workspace.conversation_id, own.conversation_id);

        let share_result = store
            .delegate_agent(
                root.id.clone(),
                a011_delegation("Share", "a011-share", Some("share"), None, 250_000),
                vec![],
            )
            .await
            .unwrap();
        let share = store
            .get_agent(share_result.agent_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(share.workspace_mode, "share");
        assert_eq!(
            share.workspace_id.as_deref(),
            Some(root_workspace.id.as_str())
        );
        assert!(
            store
                .live_coding_workspace_for_conversation(share.conversation_id.unwrap())
                .await
                .unwrap()
                .is_none()
        );

        let none_result = store
            .delegate_agent(
                root.id,
                a011_delegation("None", "a011-none", Some("none"), None, 250_000),
                vec![],
            )
            .await
            .unwrap();
        let none = store
            .get_agent(none_result.agent_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(none.workspace_mode, "none");
        assert!(none.workspace_id.is_none());
        assert!(
            store
                .live_coding_workspace_for_conversation(none.conversation_id.unwrap())
                .await
                .unwrap()
                .is_none()
        );

        assert!(
            store
                .create_coding_workspace(a011_workspace(
                    "a011-root-duplicate",
                    root_workspace.conversation_id,
                ))
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn workspace_override_rebinds_own_share_none_without_duplicate_rows() {
        let (_dir, store) = setup().await;
        let (root, root_conversation) = a011_root(&store, "A011 override").await;
        let root_workspace = store
            .create_coding_workspace(a011_workspace(
                "a011-override-root",
                Some(root_conversation),
            ))
            .await
            .unwrap();
        let own_result = store
            .delegate_agent(
                root.id.clone(),
                a011_delegation(
                    "Override child",
                    "a011-override-child",
                    Some("own"),
                    Some(a011_workspace("a011-override-own", None)),
                    250_000,
                ),
                vec![],
            )
            .await
            .unwrap();
        let own = store
            .get_agent(own_result.agent_id.clone())
            .await
            .unwrap()
            .unwrap();
        let own_workspace_id = own.workspace_id.clone().unwrap();
        let (shared, retiring_workspace) = store
            .rebind_agent_workspace(own.id.clone(), "share".into(), None)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(shared.workspace_mode, "share");
        assert_eq!(
            shared.workspace_id.as_deref(),
            Some(root_workspace.id.as_str())
        );
        assert_eq!(
            retiring_workspace.as_deref(),
            Some(own_workspace_id.as_str())
        );
        assert_eq!(
            store
                .get_coding_workspace(own_workspace_id.clone())
                .await
                .unwrap()
                .unwrap()
                .state,
            "deleting"
        );
        store
            .soft_delete_coding_workspace(own_workspace_id.clone(), now_ms())
            .await
            .unwrap();

        let (withheld, retiring_workspace) = store
            .rebind_agent_workspace(own.id.clone(), "none".into(), None)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(withheld.workspace_mode, "none");
        assert!(withheld.workspace_id.is_none());
        assert!(retiring_workspace.is_none());
        assert!(
            store
                .get_coding_workspace(root_workspace.id)
                .await
                .unwrap()
                .unwrap()
                .deleted_at_ms
                .is_none()
        );
        assert_eq!(
            store
                .list_coding_workspaces(false)
                .await
                .unwrap()
                .iter()
                .filter(|workspace| workspace.conversation_id.as_deref()
                    == own.conversation_id.as_deref())
                .count(),
            0
        );
    }

    #[tokio::test]
    async fn moving_agents_preserves_own_bindings_and_reinherits_share_bindings() {
        let (_dir, store) = setup().await;
        let (root_a, conversation_a) = a011_root(&store, "A011 source root").await;
        let (root_b, conversation_b) = a011_root(&store, "A011 destination root").await;
        let workspace_a = store
            .create_coding_workspace(a011_workspace("a011-move-a", Some(conversation_a)))
            .await
            .unwrap();
        let workspace_b = store
            .create_coding_workspace(a011_workspace("a011-move-b", Some(conversation_b)))
            .await
            .unwrap();
        let moving = store
            .delegate_agent(
                root_a.id.clone(),
                a011_delegation("Moving share", "a011-moving", Some("share"), None, 500_000),
                vec![],
            )
            .await
            .unwrap();
        let moving = store
            .update_agent(
                moving.agent_id,
                AgentPatch {
                    slot_budget: Some(3),
                    ..Default::default()
                },
            )
            .await
            .unwrap()
            .unwrap();
        let own_result = store
            .delegate_agent(
                moving.id.clone(),
                a011_delegation(
                    "Nested own",
                    "a011-nested-own",
                    Some("own"),
                    Some(a011_workspace("a011-move-own", None)),
                    250_000,
                ),
                vec![],
            )
            .await
            .unwrap();
        let own = store
            .update_agent(
                own_result.agent_id,
                AgentPatch {
                    slot_budget: Some(1),
                    ..Default::default()
                },
            )
            .await
            .unwrap()
            .unwrap();
        let own_share = make_agent(&store, &own, "subagent", "Own share", 0, 0).await;
        let moving_share =
            make_agent(&store, &moving, "subagent", "Moving share child", 0, 0).await;
        let own_workspace_id = own.workspace_id.clone().unwrap();

        let moved = store
            .move_agent(moving.id, root_b.id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(moved.workspace_id.as_deref(), Some(workspace_b.id.as_str()));
        assert_eq!(
            store
                .get_agent(moving_share.id)
                .await
                .unwrap()
                .unwrap()
                .workspace_id
                .as_deref(),
            Some(workspace_b.id.as_str())
        );
        assert_eq!(
            store
                .get_agent(own.id)
                .await
                .unwrap()
                .unwrap()
                .workspace_id
                .as_deref(),
            Some(own_workspace_id.as_str())
        );
        assert_eq!(
            store
                .get_agent(own_share.id)
                .await
                .unwrap()
                .unwrap()
                .workspace_id
                .as_deref(),
            Some(own_workspace_id.as_str())
        );
        assert_eq!(workspace_a.deleted_at_ms, None);
    }

    #[tokio::test]
    async fn expired_own_workspace_cleanup_is_retryable_after_conversation_removal() {
        let (_dir, store) = setup().await;
        let (root, _conversation) = a011_root(&store, "A011 retention").await;
        let result = store
            .delegate_agent(
                root.id,
                a011_delegation(
                    "Retained own workspace",
                    "a011-retention-child",
                    Some("own"),
                    Some(a011_workspace("a011-retention-workspace", None)),
                    250_000,
                ),
                vec![],
            )
            .await
            .unwrap();
        let child = store.get_agent(result.agent_id).await.unwrap().unwrap();
        let workspace_id = child.workspace_id.clone().unwrap();
        let archived = store
            .archive_agent(child.id.clone())
            .await
            .unwrap()
            .unwrap();
        let expired_at = archived.archived_at_ms.unwrap() + 7 * 24 * 60 * 60 * 1000;
        assert!(
            store
                .prune_ephemeral_agent_transcripts(expired_at - 1, 7)
                .await
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            store
                .prune_ephemeral_agent_transcripts(expired_at, 7)
                .await
                .unwrap(),
            vec![workspace_id.clone()]
        );
        assert_eq!(
            store
                .get_coding_workspace(workspace_id.clone())
                .await
                .unwrap()
                .unwrap()
                .state,
            "deleting"
        );
        assert!(
            store
                .get_agent(child.id.clone())
                .await
                .unwrap()
                .unwrap()
                .conversation_id
                .is_none()
        );

        store
            .call({
                let id = workspace_id.clone();
                move |connection| {
                    connection.execute(
                        "UPDATE coding_workspaces SET state='error' WHERE id=?1",
                        [id],
                    )?;
                    Ok(())
                }
            })
            .await
            .unwrap();
        assert_eq!(
            store
                .prune_ephemeral_agent_transcripts(expired_at + 1, 7)
                .await
                .unwrap(),
            vec![workspace_id]
        );
    }

    #[tokio::test]
    async fn notes_are_visible_to_authors_and_ancestors_but_not_subjects() {
        let (_dir, store) = setup().await;
        let root = make_root(&store, "A004 notes", 20, 20_000).await;
        let author = make_agent(&store, &root, "lead", "Author lead", 2, 8_000).await;
        let subject = make_agent(&store, &author, "subagent", "Note subject", 0, 1_000).await;
        let peer = make_agent(&store, &root, "lead", "Unrelated peer", 0, 1_000).await;
        let note = store
            .create_agent_note(
                author.id.clone(),
                subject.id.clone(),
                "Reliable on focused tasks".into(),
                "reliable".into(),
            )
            .await
            .unwrap();
        assert_eq!(
            store
                .agent_notes_for_candidate(author.id.clone(), subject.id.clone())
                .await
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            store
                .agent_notes_for_candidate(root.id.clone(), subject.id.clone())
                .await
                .unwrap()[0]
                .id,
            note.id
        );
        assert!(
            store
                .agent_notes_for_candidate(subject.id.clone(), subject.id.clone())
                .await
                .unwrap()
                .is_empty()
        );
        assert!(
            store
                .agent_notes_for_candidate(peer.id, subject.id.clone())
                .await
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            store
                .update_agent_note(
                    subject.id.clone(),
                    note.id.clone(),
                    "unauthorized".into(),
                    "".into()
                )
                .await
                .unwrap_err()
                .0,
            AGENT_INVALID
        );
        assert!(
            store
                .update_agent_note(
                    root.id.clone(),
                    note.id.clone(),
                    "Updated note".into(),
                    "history".into()
                )
                .await
                .unwrap()
                .is_some()
        );
        assert!(store.delete_agent_note(root.id, note.id).await.unwrap());
    }

    #[tokio::test]
    async fn blackboard_view_is_group_scoped_and_bounded() {
        let (_dir, store) = setup().await;
        let root = make_root(&store, "A004 blackboard", 10, 10_000).await;
        let lead = make_agent(&store, &root, "lead", "Blackboard lead", 2, 5_000).await;
        let group = make_group(&store, &lead, "Blackboard group", 1_000).await;
        let entry = store
            .create_blackboard_entry(
                group.id.clone(),
                lead.id.clone(),
                "finding".into(),
                "Long finding".into(),
                "x".repeat(8_000),
                "research".into(),
            )
            .await
            .unwrap();
        let view = store
            .blackboard_view(group.id.clone(), root.id.clone())
            .await
            .unwrap();
        assert_eq!(view.len(), 1);
        assert_eq!(view[0].id, entry.id);
        let bytes = view
            .iter()
            .map(|e| {
                e.id.len()
                    + e.group_id.len()
                    + e.author_agent_id.len()
                    + e.kind.len()
                    + e.title.len()
                    + e.body.len()
                    + e.tags.len()
                    + e.status.len()
            })
            .sum::<usize>();
        assert!(bytes <= 4096);
        assert!(view[0].body.len() < 8_000);
        assert!(
            store
                .update_blackboard_entry(UpdateBlackboardEntryInput {
                    actor_agent_id: lead.id.clone(),
                    entry_id: entry.id.clone(),
                    kind: "finding".into(),
                    title: "Resolved".into(),
                    body: "Bounded result".into(),
                    tags: "".into(),
                    status: "resolved".into(),
                })
                .await
                .unwrap()
                .is_some()
        );
        assert!(
            store
                .delete_blackboard_entry(root.id, entry.id)
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn verification_is_independent_rejects_once_then_reviews_and_owner_can_waive() {
        let (_dir, store) = setup().await;
        let root = make_root(&store, "A004 verification", 20, 20_000).await;
        let lead = make_agent(&store, &root, "lead", "Verification lead", 4, 10_000).await;
        let producer = make_agent(&store, &lead, "subagent", "Producer", 0, 1_000).await;
        let verifier = make_agent(&store, &lead, "subagent", "Verifier", 0, 1_000).await;
        let group = make_group(&store, &lead, "Verify group", 2_000).await;
        let verified = make_review_item(&store, &group, &producer, "Verified result").await;
        assert_eq!(
            store
                .verify_task_item(
                    producer.id.clone(),
                    verified.id.clone(),
                    "verified".into(),
                    "self-check".into()
                )
                .await
                .unwrap_err()
                .0,
            STATE_INVALID
        );
        let complete = store
            .verify_task_item(
                verifier.id.clone(),
                verified.id,
                "verified".into(),
                "Accepted".into(),
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(complete.state, "done");
        assert!(complete.verified_at_ms.is_some());
        let rejected = make_review_item(&store, &group, &producer, "Retry result").await;
        let first = store
            .verify_task_item(
                verifier.id.clone(),
                rejected.id.clone(),
                "rejected".into(),
                "Fix one issue".into(),
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(first.state, "queued");
        assert_eq!(first.attempts, 1);
        store
            .call({
                let id = rejected.id.clone();
                move |c| {
                    c.execute("UPDATE task_items SET state='review' WHERE id=?1", [id])?;
                    Ok(())
                }
            })
            .await
            .unwrap();
        let second = store
            .verify_task_item(
                verifier.id,
                rejected.id.clone(),
                "rejected".into(),
                "Still incorrect".into(),
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(second.state, "review");
        assert_eq!(second.attempts, 2);
        let waived = store
            .waive_task_item(rejected.id, "Owner accepts the risk".into())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(waived.state, "done");
        assert!(waived.waived_by_owner);
    }

    /// A first rejection returns the item to the queue, so the assignee must be
    /// woken in the same transaction. Without that wake the item sits queued
    /// forever: an agent wake is the only thing that starts an agent run.
    #[tokio::test]
    async fn a_first_rejection_requeues_the_item_and_wakes_its_assignee() {
        let (_dir, store) = setup().await;
        let root = make_root(&store, "A004 retry", 20, 20_000).await;
        let lead = make_agent(&store, &root, "lead", "Retry lead", 4, 10_000).await;
        let producer = make_agent(&store, &lead, "subagent", "Retry producer", 0, 1_000).await;
        let verifier = make_agent(&store, &lead, "subagent", "Retry verifier", 0, 1_000).await;
        let group = make_group(&store, &lead, "Retry group", 2_000).await;
        let item = make_review_item(&store, &group, &producer, "Retryable result").await;
        let rejected = store
            .verify_task_item(
                verifier.id.clone(),
                item.id.clone(),
                "rejected".into(),
                "Add the missing evidence".into(),
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(rejected.state, "queued");
        let wakes = store.agent_wakes_in_state("queued".into()).await.unwrap();
        let wake = wakes
            .iter()
            .find(|wake| wake.agent_id == producer.id)
            .expect("the requeued item's assignee is woken");
        assert!(
            wake.reason.contains("Retryable result")
                && wake.reason.contains("Add the missing evidence"),
            "the wake carries the item and the reviewer's notes: {}",
            wake.reason
        );
        assert!(
            wakes.iter().all(|wake| wake.agent_id != verifier.id),
            "the verifier is not woken by its own rejection"
        );

        // The second rejection parks the item in review for the owner, so it
        // must not start another run.
        store
            .call({
                let id = item.id.clone();
                move |c| {
                    c.execute("UPDATE task_items SET state='review' WHERE id=?1", [id])?;
                    Ok(())
                }
            })
            .await
            .unwrap();
        store
            .call({
                let id = producer.id.clone();
                move |c| {
                    c.execute("DELETE FROM agent_wakes WHERE agent_id=?1", [id])?;
                    Ok(())
                }
            })
            .await
            .unwrap();
        let second = store
            .verify_task_item(
                verifier.id.clone(),
                item.id.clone(),
                "rejected".into(),
                "Still incorrect".into(),
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(second.state, "review");
        assert!(
            store
                .agent_wakes_in_state("queued".into())
                .await
                .unwrap()
                .iter()
                .all(|wake| wake.agent_id != producer.id),
            "a review item wakes nobody"
        );
    }

    #[tokio::test]
    async fn owner_queue_collects_root_items_and_excludes_child_questions() {
        let (_dir, store) = setup().await;
        let root = make_root(&store, "A004 owner queue", 20, 20_000).await;
        let lead = make_agent(&store, &root, "lead", "Queue lead", 4, 10_000).await;
        let child = make_agent(&store, &lead, "subagent", "Queue child", 0, 1_000).await;
        let group = make_group(&store, &lead, "Queue group", 2_000).await;
        let review = make_review_item(&store, &group, &child, "Needs review").await;
        let blocked = make_review_item(&store, &group, &child, "Blocked work").await;
        store.call({let id=blocked.id.clone();move |c|{c.execute("UPDATE task_items SET state='blocked',blocked_reason='Waiting for input' WHERE id=?1",[id])?;Ok(())}}).await.unwrap();
        let child_question = store
            .create_agent_message(
                child.id.clone(),
                root.id.clone(),
                Some(group.id.clone()),
                None,
                "question".into(),
                "Internal question".into(),
            )
            .await
            .unwrap();
        let root_question = store
            .create_agent_message(
                root.id.clone(),
                root.id.clone(),
                Some(group.id.clone()),
                None,
                "question".into(),
                "Owner decision needed".into(),
            )
            .await
            .unwrap();
        let approval_id = "a004-pending-approval";
        let proposal_id = "a004-pending-proposal";
        let now = now_ms();
        let bot_id = root.bot_id.clone().unwrap();
        let folder_id = lead.folder_id.clone().unwrap();
        store.call({let approval=approval_id.to_owned();let proposal=proposal_id.to_owned();move |c|{
            c.execute("INSERT INTO bot_mcp_approvals(id,bot_id,server_id,tool_name,metadata_hash,arguments_json,arguments_hash,requesting_run_id,status,created_at_ms,expires_at_ms) VALUES(?1,?2,'server','lookup',?3,'{}',?4,'run-a004','pending',?5,?6)",params![approval,bot_id,"a".repeat(64),"b".repeat(64),now,now+60_000])?;
            c.execute("INSERT INTO memory_proposals(id,bot_id,folder_id,action,title,content,kind,evidence_quote,rationale,content_hash,created_at_ms) VALUES(?1,?2,?3,'promote','Proposal title','Proposed fact','fact','evidence','Needs owner review','hash-a004',?4)",params![proposal,bot_id,folder_id,now])?;
            c.execute("UPDATE memory_proposals SET expires_at_ms=?2 WHERE id=?1",params![proposal,now+3_600_000])?;
            Ok(())
        }}).await.unwrap();
        assert_eq!(
            store.claim_proposal_expiry_notices(now, 50).await.unwrap(),
            vec![proposal_id.to_owned()]
        );
        let queue = store.owner_queue(root.id).await.unwrap();
        assert_eq!(queue.len(), 5);
        let ids: HashSet<String> = queue.iter().map(|item| item.id.clone()).collect();
        assert!(ids.contains(&root_question.id));
        assert!(!ids.contains(&child_question.id));
        assert!(ids.contains(&review.id));
        assert!(ids.contains(&blocked.id));
        assert!(ids.contains(approval_id));
        assert!(ids.contains(proposal_id));
        let proposal_notice = queue.iter().find(|item| item.id == proposal_id).unwrap();
        assert_eq!(proposal_notice.kind, "memory_proposal_expiring");
        assert!(
            queue
                .iter()
                .filter(|item| item.group_id.as_deref() == Some(group.id.as_str()))
                .count()
                >= 3
        );
    }
}
