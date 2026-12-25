//! Agent capability grants, access audit, quarantined memory, and proposal expiry.
use super::agents::check_parent_chain;
use super::*;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashSet;
use uuid::Uuid;

pub const AGENT_GRANT_INVALID: &str = "The capability grant is invalid.";
pub const AGENT_GRANT_DENIED: &str = "The capability is outside the grantor's effective set.";
/// The owner has withdrawn that capability from this bot.
pub const AGENT_CAPABILITY_DENIED: &str = "The owner has withdrawn that capability from this bot.";
pub const MEMORY_EVIDENCE_INVALID: &str = "The quote does not resolve to stored task evidence.";
const AUTONOMOUS_MEMORY_MAX_BYTES: usize = 4096;
const QUARANTINE_SEGMENT_MAX_BYTES: usize = 2 * 1024;
const PROPOSAL_NOTICE_LEAD_MS: i64 = 24 * 60 * 60 * 1000;
#[cfg(test)]
const PROPOSAL_TTL_MS: i64 = 14 * 24 * 60 * 60 * 1000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgentGrant {
    pub id: String,
    pub agent_id: String,
    pub capability: String,
    pub scope: Value,
    pub granted_by_agent_id: Option<String>,
    pub granted_at_ms: i64,
    pub expires_at_ms: Option<i64>,
    pub revoked_at_ms: Option<i64>,
}

/// A capability the owner took away from one bot.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BotCapabilityDenial {
    pub capability: String,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentAuditEntry {
    pub id: String,
    pub agent_id: Option<String>,
    pub group_id: Option<String>,
    pub run_id: Option<String>,
    pub kind: String,
    pub capability: Option<String>,
    pub server_id: Option<String>,
    pub tool_id: Option<String>,
    pub outcome: String,
    pub detail_json: String,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct QuarantinedMemory {
    pub id: String,
    pub title: String,
    pub content: String,
    pub kind: String,
    pub origin: String,
    pub status: String,
    pub confidence: f64,
    pub evidence_role: String,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone)]
pub struct AgentGrantRequest {
    pub agent_id: String,
    pub capability: String,
    pub scope: Value,
    pub grantor_agent_id: Option<String>,
    pub expires_at_ms: Option<i64>,
    pub owner_configured: bool,
    pub now: i64,
}

#[derive(Debug, Clone)]
pub struct QuarantineMemoryRequest {
    pub agent_id: String,
    pub item_id: Option<String>,
    pub evidence_id: Option<String>,
    pub current_run_id: Option<String>,
    /// Store may promote only when this is a root task-result write.
    pub promote_task_result: bool,
    pub title: String,
    pub content: String,
    pub kind: String,
    pub quote: String,
    pub rationale: String,
    pub entities: Vec<String>,
    pub now: i64,
}

fn row_grant(row: &rusqlite::Row<'_>) -> rusqlite::Result<AgentGrant> {
    let scope: String = row.get(3)?;
    Ok(AgentGrant {
        id: row.get(0)?,
        agent_id: row.get(1)?,
        capability: row.get(2)?,
        scope: serde_json::from_str(&scope).unwrap_or_else(|_| json!({})),
        granted_by_agent_id: row.get(4)?,
        granted_at_ms: row.get(5)?,
        expires_at_ms: row.get(6)?,
        revoked_at_ms: row.get(7)?,
    })
}

fn row_audit(row: &rusqlite::Row<'_>) -> rusqlite::Result<AgentAuditEntry> {
    Ok(AgentAuditEntry {
        id: row.get(0)?,
        agent_id: row.get(1)?,
        group_id: row.get(2)?,
        run_id: row.get(3)?,
        kind: row.get(4)?,
        capability: row.get(5)?,
        server_id: row.get(6)?,
        tool_id: row.get(7)?,
        outcome: row.get(8)?,
        detail_json: row.get(9)?,
        created_at_ms: row.get(10)?,
    })
}

fn row_quarantined(row: &rusqlite::Row<'_>) -> rusqlite::Result<QuarantinedMemory> {
    Ok(QuarantinedMemory {
        id: row.get(0)?,
        title: row.get(1)?,
        content: row.get(2)?,
        kind: row.get(3)?,
        origin: row.get(4)?,
        status: row.get(5)?,
        confidence: row.get(6)?,
        evidence_role: row.get(7)?,
        created_at_ms: row.get(8)?,
        updated_at_ms: row.get(9)?,
    })
}

fn bounded_detail(detail_json: &str) -> Result<String, StoreError> {
    if detail_json.len() > 4_000 || serde_json::from_str::<Value>(detail_json).is_err() {
        return Err(StoreError(AGENT_GRANT_INVALID.into()));
    }
    Ok(detail_json.to_owned())
}

fn audit_tx(connection: &Connection, entry: &AgentAuditEntry) -> Result<(), StoreError> {
    let detail_json = bounded_detail(&entry.detail_json)?;
    connection.execute(
        "INSERT INTO agent_audit_log(id,agent_id,group_id,run_id,kind,capability,server_id,tool_id,outcome,detail_json,created_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
        params![entry.id,entry.agent_id,entry.group_id,entry.run_id,entry.kind,entry.capability,entry.server_id,entry.tool_id,entry.outcome,detail_json,entry.created_at_ms],
    )?;
    Ok(())
}

fn audit_expiry(connection: &Connection, grant: &AgentGrant, now: i64) -> Result<(), StoreError> {
    let id = format!("grant-expired:{}", grant.id);
    connection.execute(
        "INSERT OR IGNORE INTO agent_audit_log(id,agent_id,kind,capability,outcome,detail_json,created_at_ms) VALUES(?1,?2,'grant_expired',?3,'ignored',?4,?5)",
        params![id,grant.agent_id,grant.capability,json!({"grant_id":grant.id}).to_string(),now],
    )?;
    Ok(())
}

fn chain_to_root(connection: &Connection, agent_id: &str) -> Result<Vec<String>, StoreError> {
    let mut chain = Vec::new();
    let mut current = Some(agent_id.to_owned());
    let mut seen = HashSet::new();
    while let Some(id) = current {
        if !seen.insert(id.clone()) {
            return Err(StoreError(AGENT_CYCLE.into()));
        }
        let parent: Option<String> = connection
            .query_row(
                "SELECT parent_agent_id FROM agents WHERE id=?1",
                [&id],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        chain.push(id);
        current = parent;
        if chain.len() > 500 {
            return Err(StoreError(AGENT_CYCLE.into()));
        }
    }
    Ok(chain)
}

/// A withdrawn server takes its tools with it: the owner denied the
/// server, not one tool of it.
fn denial_covers(denied: &str, capability: &str) -> bool {
    if denied == capability {
        return true;
    }
    let Some(server) = denied.strip_prefix("mcp_server:") else {
        return false;
    };
    capability
        .strip_prefix("mcp_tool:")
        .and_then(|rest| rest.split_once(':'))
        .is_some_and(|(tool_server, _)| tool_server == server)
}

/// The bot that owns an agent is the bot of its root: a lead under a main
/// agent belongs to that main agent's bot.
fn agent_bot_id(
    connection: &Connection,
    root_agent_id: &str,
) -> Result<Option<String>, StoreError> {
    Ok(connection
        .query_row(
            "SELECT bot_id FROM agents WHERE id=?1",
            [root_agent_id],
            |r| r.get(0),
        )
        .optional()?
        .flatten())
}

fn bot_denied_capabilities(
    connection: &Connection,
    bot_id: Option<&str>,
) -> Result<HashSet<String>, StoreError> {
    let Some(bot_id) = bot_id else {
        return Ok(HashSet::new());
    };
    let mut statement =
        connection.prepare("SELECT capability FROM bot_capability_denials WHERE bot_id=?1")?;
    let rows = statement.query_map([bot_id], |r| r.get::<_, String>(0))?;
    let mut denied = HashSet::new();
    for row in rows {
        denied.insert(row?);
    }
    Ok(denied)
}

pub(super) fn bot_denies_capability(
    connection: &Connection,
    bot_id: Option<&str>,
    capability: &str,
) -> Result<bool, StoreError> {
    Ok(bot_denied_capabilities(connection, bot_id)?
        .iter()
        .any(|denied| denial_covers(denied, capability)))
}

fn capability_covers(granted: &str, requested: &str) -> bool {
    if granted == requested {
        return true;
    }
    let Some(server) = granted.strip_prefix("mcp_server:") else {
        return false;
    };
    requested.strip_prefix("mcp_tool:").is_some_and(|rest| {
        rest.split_once(':')
            .is_some_and(|(tool_server, _)| tool_server == server)
    })
}

/// A child may add restrictions, but it cannot remove a restriction already
/// imposed by the grantor's scope.
fn scope_is_subset(child: &Value, parent: &Value) -> bool {
    match (child, parent) {
        (_, Value::Null) => true,
        (Value::Object(child), Value::Object(parent)) => parent.iter().all(|(key, value)| {
            child
                .get(key)
                .is_some_and(|candidate| scope_is_subset(candidate, value))
        }),
        (Value::Array(child), Value::Array(parent)) => {
            child.iter().all(|item| parent.contains(item))
        }
        (child, parent) => child == parent,
    }
}

fn grant_matches(
    connection: &Connection,
    agent_id: &str,
    capability: &str,
    scope: &Value,
    now: i64,
) -> Result<bool, StoreError> {
    let mut statement = connection.prepare(
        "SELECT id,agent_id,capability,scope_json,granted_by_agent_id,granted_at_ms,expires_at_ms,revoked_at_ms FROM agent_grants WHERE agent_id=?1 AND revoked_at_ms IS NULL",
    )?;
    let grants = statement
        .query_map([agent_id], row_grant)?
        .collect::<Result<Vec<_>, _>>()?;
    for grant in grants {
        if grant.expires_at_ms.is_some_and(|expiry| expiry <= now) {
            audit_expiry(connection, &grant, now)?;
            continue;
        }
        if capability_covers(&grant.capability, capability) && scope_is_subset(scope, &grant.scope)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn has_effective_capability(
    connection: &Connection,
    agent_id: &str,
    capability: &str,
    scope: &Value,
    now: i64,
) -> Result<bool, StoreError> {
    let chain = chain_to_root(connection, agent_id)?;
    if chain.is_empty() {
        return Ok(false);
    }
    // A capability the owner withdrew from the bot is gone for the whole
    // tree, whoever holds the grant.
    let root = chain.last().map(String::as_str).unwrap_or_default();
    let bot_id = agent_bot_id(connection, root)?;
    if bot_denies_capability(connection, bot_id.as_deref(), capability)? {
        return Ok(false);
    }
    for id in chain {
        if !grant_matches(connection, &id, capability, scope, now)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn is_mcp_capability(capability: &str) -> bool {
    capability.starts_with("mcp_server:") || capability.starts_with("mcp_tool:")
}

fn valid_capability(capability: &str) -> bool {
    if capability.is_empty() || capability.len() > 200 || capability.trim() != capability {
        return false;
    }
    if let Some(id) = capability.strip_prefix("mcp_server:") {
        return !id.is_empty() && id.len() <= 64;
    }
    if let Some(rest) = capability.strip_prefix("mcp_tool:") {
        return rest.split_once(':').is_some_and(|(server, tool)| {
            !server.is_empty() && server.len() <= 64 && !tool.is_empty() && tool.len() <= 128
        });
    }
    capability.starts_with("tool:")
        || capability == "workspace"
        || capability.starts_with("memory:")
        || capability.starts_with("network:")
}

impl Store {
    /// A missing metadata hash on an exact MCP tool grant would silently turn
    /// approval of today's schema into trust in a future, changed schema.
    pub async fn create_agent_grant(
        &self,
        request: AgentGrantRequest,
    ) -> Result<AgentGrant, StoreError> {
        let AgentGrantRequest {
            agent_id,
            capability,
            scope,
            grantor_agent_id,
            expires_at_ms,
            owner_configured,
            now,
        } = request;
        if !valid_capability(&capability)
            || serde_json::to_vec(&scope).map_or(true, |value| value.len() > 4_000)
            || expires_at_ms.is_some_and(|expiry| expiry <= now)
            || (capability.starts_with("mcp_tool:")
                && scope.get("metadata_hash").and_then(Value::as_str).is_none())
        {
            return Err(StoreError(AGENT_GRANT_INVALID.into()));
        }
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let parent_id: Option<String> = tx
                .query_row("SELECT parent_agent_id FROM agents WHERE id=?1", [&agent_id], |r| r.get(0))
                .optional()?
                .flatten();
            if !tx.query_row("SELECT EXISTS(SELECT 1 FROM agents WHERE id=?1)", [&agent_id], |r| r.get::<_,bool>(0))? {
                return Err(StoreError(AGENT_UNKNOWN.into()));
            }
            check_parent_chain(&tx, &agent_id, "__grant_validation__")?;
            let mut denial = None;
            if is_mcp_capability(&capability) && !owner_configured {
                denial = Some("owner_configuration_missing");
            }
            match grantor_agent_id.as_deref() {
                Some(grantor) => {
                    let chain = chain_to_root(&tx, &agent_id)?;
                    if grantor == agent_id || !chain.iter().skip(1).any(|id| id == grantor) {
                        denial = Some("grantor_not_ancestor");
                    } else if !has_effective_capability(&tx, grantor, &capability, &scope, now)? {
                        denial = Some("attenuation_denied");
                    }
                }
                None => {
                    if parent_id.is_some() {
                        denial = Some("owner_grant_must_target_root");
                    }
                }
            }
            if let Some(reason) = denial {
                let entry = AgentAuditEntry {
                    id: Uuid::new_v4().to_string(), agent_id: Some(agent_id.clone()), group_id: None,
                    run_id: None, kind: "grant_denied".into(), capability: Some(capability.clone()),
                    server_id: None, tool_id: None, outcome: "denied".into(),
                    detail_json: json!({"reason":reason}).to_string(), created_at_ms: now,
                };
                audit_tx(&tx, &entry)?;
                tx.commit()?;
                return Err(StoreError(AGENT_GRANT_DENIED.into()));
            }
            let id = Uuid::new_v4().to_string();
            let scope_json = serde_json::to_string(&scope).map_err(|_| StoreError(AGENT_GRANT_INVALID.into()))?;
            tx.execute(
                "INSERT INTO agent_grants(id,agent_id,capability,scope_json,granted_by_agent_id,granted_at_ms,expires_at_ms,revoked_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7,NULL)",
                params![id,agent_id,capability,scope_json,grantor_agent_id,now,expires_at_ms],
            )?;
            let entry = AgentAuditEntry {
                id: Uuid::new_v4().to_string(), agent_id: Some(agent_id.clone()), group_id: None,
                run_id: None, kind: "grant".into(), capability: Some(capability.clone()),
                server_id: None, tool_id: None, outcome: "granted".into(),
                detail_json: json!({"grant_id":id}).to_string(), created_at_ms: now,
            };
            audit_tx(&tx, &entry)?;
            let row = tx.query_row(
                "SELECT id,agent_id,capability,scope_json,granted_by_agent_id,granted_at_ms,expires_at_ms,revoked_at_ms FROM agent_grants WHERE id=?1",
                [&id],row_grant,
            )?;
            tx.commit()?;
            Ok(row)
        }).await
    }

    /// Atomically grant a tool to a requester and its immediate parent. A direct
    /// parent may grant only when it already has a direct grant; higher ancestors
    /// can establish both rows while resolving an escalated request.
    pub async fn grant_agent_tool_pair(
        &self,
        requester_agent_id: String,
        grantor_agent_id: String,
        capability: String,
        now: i64,
    ) -> Result<Vec<AgentGrant>, StoreError> {
        let Some(tool_id) = capability.strip_prefix("tool:").map(str::to_owned) else {
            return Err(StoreError(AGENT_GRANT_INVALID.into()));
        };
        if tool_id.is_empty() || tool_id.contains(':') || tool_id.len() > 64 {
            return Err(StoreError(AGENT_GRANT_INVALID.into()));
        }
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let parent_id: Option<String> = tx
                .query_row(
                    "SELECT parent_agent_id FROM agents WHERE id=?1",
                    [&requester_agent_id],
                    |row| row.get(0),
                )
                .optional()?
                .flatten();
            let Some(parent_id) = parent_id else {
                return Err(StoreError(AGENT_GRANT_DENIED.into()));
            };
            let requester_chain = chain_to_root(&tx, &requester_agent_id)?;
            if !requester_chain.iter().skip(1).any(|id| id == &grantor_agent_id) {
                return Err(StoreError(AGENT_GRANT_DENIED.into()));
            }
            let root_id = requester_chain.last().cloned().unwrap_or_default();
            let bot_id = agent_bot_id(&tx, &root_id)?;
            if bot_denies_capability(&tx, bot_id.as_deref(), &capability)? {
                return Err(StoreError(AGENT_CAPABILITY_DENIED.into()));
            }
            let mut rows = Vec::new();
            for recipient in [requester_agent_id.clone(), parent_id.clone()] {
                let existing = tx
                    .query_row(
                        "SELECT id,agent_id,capability,scope_json,granted_by_agent_id,granted_at_ms,expires_at_ms,revoked_at_ms FROM agent_grants WHERE agent_id=?1 AND capability=?2 AND revoked_at_ms IS NULL AND (expires_at_ms IS NULL OR expires_at_ms>?3) ORDER BY granted_at_ms DESC,id LIMIT 1",
                        params![recipient, capability, now],
                        row_grant,
                    )
                    .optional()?;
                if let Some(grant) = existing {
                    rows.push(grant);
                    continue;
                }
                if recipient == grantor_agent_id {
                    return Err(StoreError(
                        "The root must first approve its own tool grant before restoring this tool for the child."
                            .into(),
                    ));
                }
                let recipient_chain = chain_to_root(&tx, &recipient)?;
                if !recipient_chain.iter().skip(1).any(|id| id == &grantor_agent_id) {
                    return Err(StoreError(AGENT_GRANT_DENIED.into()));
                }
                let id = Uuid::new_v4().to_string();
                tx.execute(
                    "INSERT INTO agent_grants(id,agent_id,capability,scope_json,granted_by_agent_id,granted_at_ms,expires_at_ms,revoked_at_ms) VALUES(?1,?2,?3,'{}',?4,?5,NULL,NULL)",
                    params![id, recipient, capability, grantor_agent_id, now],
                )?;
                audit_tx(&tx, &AgentAuditEntry {
                    id: Uuid::new_v4().to_string(),
                    agent_id: Some(recipient.clone()),
                    group_id: None,
                    run_id: None,
                    kind: "grant".into(),
                    capability: Some(capability.clone()),
                    server_id: None,
                    tool_id: Some(tool_id.clone()),
                    outcome: "granted".into(),
                    detail_json: json!({"grant_id":id,"requester_agent_id":requester_agent_id}).to_string(),
                    created_at_ms: now,
                })?;
                rows.push(tx.query_row(
                    "SELECT id,agent_id,capability,scope_json,granted_by_agent_id,granted_at_ms,expires_at_ms,revoked_at_ms FROM agent_grants WHERE id=?1",
                    [&id],
                    row_grant,
                )?);
            }
            tx.commit()?;
            Ok(rows)
        }).await
    }

    pub async fn list_agent_grants(&self, agent_id: String) -> Result<Vec<AgentGrant>, StoreError> {
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let mut statement = tx.prepare(
                "SELECT id,agent_id,capability,scope_json,granted_by_agent_id,granted_at_ms,expires_at_ms,revoked_at_ms FROM agent_grants WHERE agent_id=?1 ORDER BY granted_at_ms DESC,id",
            )?;
            let grants = statement.query_map([&agent_id], row_grant)?.collect::<Result<Vec<_>, _>>()?;
            for grant in grants.iter().filter(|grant| grant.revoked_at_ms.is_none() && grant.expires_at_ms.is_some_and(|expiry| expiry <= now_ms())) {
                audit_expiry(&tx, grant, now_ms())?;
            }
            drop(statement);
            tx.commit()?;
            Ok(grants)
        }).await
    }

    /// Owner-facing revocation; the HTTP route is owner authenticated.
    pub async fn revoke_agent_grant(
        &self,
        grant_id: String,
        now: i64,
    ) -> Result<Option<i64>, StoreError> {
        self.revoke_agent_grant_by(grant_id, None, now).await
    }

    /// Agent-facing revocation is limited to the original grantor and its ancestors.
    pub async fn revoke_agent_grant_by(
        &self,
        grant_id: String,
        actor_agent_id: Option<String>,
        now: i64,
    ) -> Result<Option<i64>, StoreError> {
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let grant = tx.query_row(
                "SELECT id,agent_id,capability,scope_json,granted_by_agent_id,granted_at_ms,expires_at_ms,revoked_at_ms FROM agent_grants WHERE id=?1",
                [&grant_id],row_grant,
            ).optional()?;
            let Some(grant) = grant else { return Ok(None); };
            if let Some(actor) = actor_agent_id.as_deref() {
                let grantor = grant.granted_by_agent_id.as_deref();
                let allowed = grantor.is_some_and(|grantor| {
                    if actor == grantor { return true; }
                    chain_to_root(&tx, grantor).is_ok_and(|chain| chain.iter().any(|id| id == actor))
                });
                if !allowed {
                    let entry = AgentAuditEntry {
                        id: Uuid::new_v4().to_string(), agent_id: Some(grant.agent_id.clone()), group_id: None,
                        run_id: None, kind: "grant_revocation_denied".into(), capability: Some(grant.capability.clone()),
                        server_id: None, tool_id: None, outcome: "denied".into(),
                        detail_json: json!({"grant_id":grant.id}).to_string(), created_at_ms: now,
                    };
                    audit_tx(&tx, &entry)?;
                    tx.commit()?;
                    return Err(StoreError(AGENT_GRANT_DENIED.into()));
                }
            }
            if let Some(revoked_at_ms) = grant.revoked_at_ms { return Ok(Some(revoked_at_ms)); }
            tx.execute("UPDATE agent_grants SET revoked_at_ms=?1 WHERE id=?2 AND revoked_at_ms IS NULL", params![now,grant_id])?;
            let entry = AgentAuditEntry {
                id: Uuid::new_v4().to_string(), agent_id: Some(grant.agent_id), group_id: None,
                run_id: None, kind: "grant_revoked".into(), capability: Some(grant.capability),
                server_id: None, tool_id: None, outcome: "revoked".into(),
                detail_json: json!({"grant_id":grant_id}).to_string(), created_at_ms: now,
            };
            audit_tx(&tx, &entry)?;
            tx.commit()?;
            Ok(Some(now))
        }).await
    }

    /// Re-evaluated at every dispatch so parent revocations and expired grants
    /// take effect even when an old run advertised a tool earlier.
    pub async fn agent_has_capability(
        &self,
        agent_id: String,
        capability: String,
        scope: Value,
        now: i64,
    ) -> Result<bool, StoreError> {
        self.call(move |connection| {
            has_effective_capability(connection, &agent_id, &capability, &scope, now)
        })
        .await
    }

    pub async fn agent_root_id(&self, agent_id: String) -> Result<Option<String>, StoreError> {
        self.call(move |connection| Ok(chain_to_root(connection, &agent_id)?.last().cloned()))
            .await
    }

    /// Returns only server ids whose grant is present at every level of the
    /// chain; a specific-tool grant still makes its server eligible for lookup.
    pub async fn agent_mcp_server_ids(
        &self,
        agent_id: String,
        now: i64,
    ) -> Result<Vec<String>, StoreError> {
        self.call(move |connection| {
            let chain=chain_to_root(connection,&agent_id)?;
            // A server the owner withdrew is not offered to the tree, whoever
            // holds the grant for it.
            let root_id=chain.last().cloned().unwrap_or_default();
            let bot_id=agent_bot_id(connection,&root_id)?;
            let denied=bot_denied_capabilities(connection,bot_id.as_deref())?;
            let mut effective:Option<HashSet<String>>=None;
            for id in chain {
                let mut statement=connection.prepare("SELECT id,agent_id,capability,scope_json,granted_by_agent_id,granted_at_ms,expires_at_ms,revoked_at_ms FROM agent_grants WHERE agent_id=?1 AND revoked_at_ms IS NULL")?;
                let grants=statement.query_map([&id],row_grant)?.collect::<Result<Vec<_>,_>>()?;
                let mut current=HashSet::new();
                for grant in grants {
                    if grant.expires_at_ms.is_some_and(|expiry|expiry<=now) {
                        audit_expiry(connection,&grant,now)?;
                        continue;
                    }
                    if let Some(server)=grant.capability.strip_prefix("mcp_server:") {
                        let capability=format!("mcp_server:{server}");
                        if !denied.iter().any(|entry|denial_covers(entry,&capability)) { current.insert(server.to_owned()); }
                    }
                    if let Some(rest)=grant.capability.strip_prefix("mcp_tool:")
                        && let Some((server,tool))=rest.split_once(':') {
                        let capability=format!("mcp_tool:{server}:{tool}");
                        if !denied.iter().any(|entry|denial_covers(entry,&capability)) { current.insert(server.to_owned()); }
                    }
                }
                effective=Some(match effective {Some(previous)=>previous.intersection(&current).cloned().collect(),None=>current});
            }
            let mut ids=effective.unwrap_or_default().into_iter().collect::<Vec<_>>();
            ids.sort();
            Ok(ids)
        }).await
    }

    pub async fn agent_mcp_enabled(&self, root_agent_id: String) -> Result<bool, StoreError> {
        self.call(move |connection| {
            let valid:bool=connection.query_row("SELECT EXISTS(SELECT 1 FROM agents WHERE id=?1 AND kind='main' AND parent_agent_id IS NULL)",[&root_agent_id],|r|r.get(0))?;
            if !valid { return Err(StoreError(AGENT_UNKNOWN.into())); }
            let key=format!("mcp.agent_root.{root_agent_id}.enabled");
            let value:Option<String>=connection.query_row("SELECT value FROM app_settings WHERE key=?1",[key],|r|r.get(0)).optional()?;
            Ok(value.as_deref()!=Some("0"))
        }).await
    }

    pub async fn set_agent_mcp_enabled(
        &self,
        root_agent_id: String,
        enabled: bool,
        now: i64,
    ) -> Result<(), StoreError> {
        self.call(move |connection| {
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let valid:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM agents WHERE id=?1 AND kind='main' AND parent_agent_id IS NULL)",[&root_agent_id],|r|r.get(0))?;
            if !valid {return Err(StoreError(AGENT_UNKNOWN.into()));}
            let key=format!("mcp.agent_root.{root_agent_id}.enabled");
            tx.execute("INSERT INTO app_settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",params![key,if enabled{"1"}else{"0"}])?;
            audit_tx(&tx,&AgentAuditEntry{id:Uuid::new_v4().to_string(),agent_id:Some(root_agent_id),group_id:None,run_id:None,kind:"mcp_root_switch".into(),capability:Some("mcp".into()),server_id:None,tool_id:None,outcome:if enabled{"enabled".into()}else{"disabled".into()},detail_json:"{}".into(),created_at_ms:now})?;
            tx.commit()?;
            Ok(())
        }).await
    }

    /// A bot is autonomous by default: its main agent decides what it needs
    /// and what the agents under it may use, so work carried out on the
    /// owner's behalf never waits for an owner decision. The owner keeps the
    /// last word by denying one capability per bot.
    pub async fn bot_autonomous(&self, bot_id: String) -> Result<bool, StoreError> {
        self.call(move |connection| {
            let row: Option<i64> = connection
                .query_row(
                    "SELECT autonomous FROM bot_capability_settings WHERE bot_id=?1",
                    [&bot_id],
                    |r| r.get(0),
                )
                .optional()?;
            Ok(row.unwrap_or(1) != 0)
        })
        .await
    }

    pub async fn set_bot_autonomous(
        &self,
        bot_id: String,
        autonomous: bool,
    ) -> Result<bool, StoreError> {
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute(
                "INSERT INTO bot_capability_settings(bot_id,capabilities_paused,autonomous) VALUES(?1,0,?2) ON CONFLICT(bot_id) DO UPDATE SET autonomous=excluded.autonomous",
                params![bot_id, if autonomous { 1 } else { 0 }],
            )?;
            tx.commit()?;
            Ok(autonomous)
        })
        .await
    }

    pub async fn list_bot_capability_denials(
        &self,
        bot_id: String,
    ) -> Result<Vec<BotCapabilityDenial>, StoreError> {
        self.call(move |connection| {
            let mut statement = connection.prepare(
                "SELECT capability,created_at_ms FROM bot_capability_denials WHERE bot_id=?1 ORDER BY capability",
            )?;
            let rows = statement.query_map([&bot_id], |r| {
                Ok(BotCapabilityDenial {
                    capability: r.get(0)?,
                    created_at_ms: r.get(1)?,
                })
            })?;
            rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
        })
        .await
    }

    /// Withdrawing a capability takes it from the whole bot: the main agent
    /// may not hand it on, and no grant row can bring it back.
    pub async fn deny_bot_capability(
        &self,
        bot_id: String,
        capability: String,
        now: i64,
    ) -> Result<Vec<BotCapabilityDenial>, StoreError> {
        let capability = capability.trim().to_owned();
        if capability.is_empty() || capability.len() > 200 {
            return Err(StoreError(AGENT_GRANT_INVALID.into()));
        }
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute(
                "INSERT OR IGNORE INTO bot_capability_denials(bot_id,capability,created_at_ms) VALUES(?1,?2,?3)",
                params![bot_id, capability, now],
            )?;
            tx.commit()?;
            let mut statement = connection.prepare(
                "SELECT capability,created_at_ms FROM bot_capability_denials WHERE bot_id=?1 ORDER BY capability",
            )?;
            let rows = statement.query_map([&bot_id], |r| {
                Ok(BotCapabilityDenial {
                    capability: r.get(0)?,
                    created_at_ms: r.get(1)?,
                })
            })?;
            rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
        })
        .await
    }

    pub async fn allow_bot_capability(
        &self,
        bot_id: String,
        capability: String,
    ) -> Result<Vec<BotCapabilityDenial>, StoreError> {
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute(
                "DELETE FROM bot_capability_denials WHERE bot_id=?1 AND capability=?2",
                params![bot_id, capability.trim()],
            )?;
            tx.commit()?;
            let mut statement = connection.prepare(
                "SELECT capability,created_at_ms FROM bot_capability_denials WHERE bot_id=?1 ORDER BY capability",
            )?;
            let rows = statement.query_map([&bot_id], |r| {
                Ok(BotCapabilityDenial {
                    capability: r.get(0)?,
                    created_at_ms: r.get(1)?,
                })
            })?;
            rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
        })
        .await
    }

    /// The main agent of an autonomous bot holds a capability on its own
    /// authority: it is the one that approves what its team needs, so the
    /// grant is recorded as its own rather than as the owner's.
    pub async fn grant_autonomous_capability(
        &self,
        root_agent_id: String,
        capability: String,
        scope: Value,
        now: i64,
    ) -> Result<AgentGrant, StoreError> {
        {
            let root_agent_id = root_agent_id.clone();
            let capability = capability.clone();
            self.call(move |connection| {
                let root: Option<(String, Option<String>)> = connection
                    .query_row(
                        "SELECT kind,bot_id FROM agents WHERE id=?1",
                        [&root_agent_id],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional()?;
                let Some((kind, bot_id)) = root else {
                    return Err(StoreError(AGENT_UNKNOWN.into()));
                };
                let Some(bot_id) = bot_id else {
                    return Err(StoreError(AGENT_GRANT_DENIED.into()));
                };
                if kind != "main" {
                    return Err(StoreError(AGENT_GRANT_DENIED.into()));
                }
                let autonomous: Option<i64> = connection
                    .query_row(
                        "SELECT autonomous FROM bot_capability_settings WHERE bot_id=?1",
                        [&bot_id],
                        |r| r.get(0),
                    )
                    .optional()?;
                if autonomous.unwrap_or(1) == 0 {
                    return Err(StoreError(AGENT_GRANT_DENIED.into()));
                }
                if bot_denies_capability(connection, Some(&bot_id), &capability)? {
                    return Err(StoreError(AGENT_CAPABILITY_DENIED.into()));
                }
                Ok(())
            })
            .await?;
        }
        // A grant already held is the answer; a second row for the same
        // capability would only make the audit harder to read.
        let existing = {
            let root_agent_id = root_agent_id.clone();
            let capability = capability.clone();
            self.call(move |connection| {
                Ok(connection
                    .query_row(
                        "SELECT id,agent_id,capability,scope_json,granted_by_agent_id,granted_at_ms,expires_at_ms,revoked_at_ms FROM agent_grants WHERE agent_id=?1 AND capability=?2 AND revoked_at_ms IS NULL AND (expires_at_ms IS NULL OR expires_at_ms>?3) ORDER BY granted_at_ms DESC,id LIMIT 1",
                        params![root_agent_id, capability, now],
                        row_grant,
                    )
                    .optional()?)
            })
            .await?
        };
        if let Some(grant) = existing {
            return Ok(grant);
        }
        let grant = self
            .create_agent_grant(AgentGrantRequest {
                agent_id: root_agent_id.clone(),
                capability: capability.clone(),
                scope,
                grantor_agent_id: None,
                expires_at_ms: None,
                owner_configured: true,
                now,
            })
            .await?;
        self.record_agent_audit(AgentAuditEntry {
            id: Uuid::new_v4().to_string(),
            agent_id: Some(root_agent_id),
            group_id: None,
            run_id: None,
            kind: "autonomous_grant".into(),
            capability: Some(capability),
            server_id: None,
            tool_id: None,
            outcome: "granted".into(),
            detail_json: json!({"grant_id":grant.id}).to_string(),
            created_at_ms: now,
        })
        .await?;
        Ok(grant)
    }

    /// The bot that owns an agent, found through the root of its tree.
    pub async fn agent_bot_id_for(&self, agent_id: String) -> Result<Option<String>, StoreError> {
        self.call(move |connection| {
            let chain = chain_to_root(connection, &agent_id)?;
            let Some(root) = chain.last() else {
                return Ok(None);
            };
            agent_bot_id(connection, root)
        })
        .await
    }

    /// Whether the owner withdrew a capability from a bot.
    pub async fn bot_denies_capability(
        &self,
        bot_id: String,
        capability: String,
    ) -> Result<bool, StoreError> {
        self.call(move |connection| bot_denies_capability(connection, Some(&bot_id), &capability))
            .await
    }

    /// An autonomous main agent holds the servers the owner installed, so the
    /// tools under it work without an owner grant. The grant is the server
    /// rather than one tool of it: the agent approves the tools it uses.
    pub async fn ensure_autonomous_mcp_server_grant(
        &self,
        root_agent_id: String,
        server_id: String,
        now: i64,
    ) -> Result<Option<AgentGrant>, StoreError> {
        let capability = format!("mcp_server:{server_id}");
        match self
            .grant_autonomous_capability(
                root_agent_id,
                capability,
                Value::Object(serde_json::Map::new()),
                now,
            )
            .await
        {
            Ok(grant) => Ok(Some(grant)),
            Err(error) if error.0 == AGENT_GRANT_DENIED || error.0 == AGENT_CAPABILITY_DENIED => {
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    pub async fn record_agent_audit(&self, mut entry: AgentAuditEntry) -> Result<(), StoreError> {
        if entry.kind.is_empty()
            || entry.kind.len() > 80
            || entry.outcome.is_empty()
            || entry.outcome.len() > 80
        {
            return Err(StoreError(AGENT_GRANT_INVALID.into()));
        }
        if entry.id.is_empty() {
            entry.id = Uuid::new_v4().to_string();
        }
        self.call(move |connection| audit_tx(connection, &entry))
            .await
    }

    /// A root id selects its whole tree; a leaf id selects only that agent.
    pub async fn list_agent_audit(
        &self,
        root_agent_id: String,
        limit: usize,
    ) -> Result<Vec<AgentAuditEntry>, StoreError> {
        let limit = limit.clamp(1, 1000) as i64;
        self.call(move |connection| {
            let mut statement = connection.prepare(
                "WITH RECURSIVE tree(id) AS (SELECT id FROM agents WHERE id=?1 UNION ALL SELECT a.id FROM agents a JOIN tree t ON a.parent_agent_id=t.id) SELECT l.id,l.agent_id,l.group_id,l.run_id,l.kind,l.capability,l.server_id,l.tool_id,l.outcome,l.detail_json,l.created_at_ms FROM agent_audit_log l WHERE l.agent_id IN (SELECT id FROM tree) ORDER BY l.created_at_ms DESC,l.id DESC LIMIT ?2",
            )?;
            Ok(statement.query_map(params![root_agent_id,limit],row_audit)?.collect::<Result<Vec<_>,_>>()?)
        }).await
    }

    /// Only a persistent agent can write. The quoted bytes must occur in the
    /// assigned task's stored evidence field, not merely in its own response.
    pub async fn quarantine_memory(
        &self,
        request: QuarantineMemoryRequest,
    ) -> Result<QuarantinedMemory, StoreError> {
        let QuarantineMemoryRequest {
            agent_id,
            item_id,
            evidence_id,
            current_run_id,
            promote_task_result,
            title,
            content,
            kind,
            quote,
            rationale,
            entities,
            now,
        } = request;
        if item_id.is_some() == evidence_id.is_some() {
            return Err(StoreError(MEMORY_EVIDENCE_INVALID.into()));
        }
        let title = title.trim().to_owned();
        let content = content.trim().to_owned();
        let normalized_quote = normalize_quote(&quote);
        if title.is_empty()
            || title.len() > 200
            || content.is_empty()
            || content.len() > AUTONOMOUS_MEMORY_MAX_BYTES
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
            || quote.len() > 512
            || normalized_quote.len() > 512
            || rationale.trim().is_empty()
            || rationale.len() > 1000
        {
            return Err(StoreError(AGENT_GRANT_INVALID.into()));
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
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let owner = tx.query_row(
                "SELECT a.lifetime,a.state,a.conversation_id,a.kind,a.parent_agent_id FROM agents a WHERE a.id=?1",
                [&agent_id], |r| Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,Option<String>>(2)?,r.get::<_,String>(3)?,r.get::<_,Option<String>>(4)?)),
            ).optional()?.ok_or_else(|| StoreError(AGENT_UNKNOWN.into()))?;
            let (lifetime,state,conversation_id,agent_kind,parent_agent_id)=owner;
            let folder_id=resolve_agent_memory_folder(&tx,&agent_id)?;
            if lifetime != "persistent" || state != "active" || folder_id.is_none() {
                return Err(StoreError("Only active persistent agents can remember.".into()));
            }
            let (source_label,source_excerpt,source_run_id,is_task_result)=if let Some(item_id)=item_id.as_deref() {
                let result_json: Option<String> = tx.query_row(
                    "SELECT result_json FROM task_items WHERE id=?1 AND assignee_agent_id=?2",
                    params![item_id,agent_id],|r|r.get(0),
                ).optional()?.flatten();
                let evidence = result_json.and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
                    .and_then(|value| value.get("evidence").cloned())
                    .map(extract_evidence_strings).unwrap_or_default();
                if !evidence.iter().any(|source| normalize_quote(source).contains(&normalized_quote)) {
                    let entry = AgentAuditEntry { id:Uuid::new_v4().to_string(),agent_id:Some(agent_id.clone()),group_id:None,run_id:current_run_id.clone(),kind:"memory_write_denied".into(),capability:Some("memory:own".into()),server_id:None,tool_id:None,outcome:"denied".into(),detail_json:json!({"reason":"evidence_unresolved","item_id":item_id}).to_string(),created_at_ms:now };
                    audit_tx(&tx,&entry)?; tx.commit()?; return Err(StoreError(MEMORY_EVIDENCE_INVALID.into()));
                }
                ("Agent task evidence".to_owned(),normalized_quote.clone(),current_run_id.clone(),true)
            } else {
                let evidence_id=evidence_id.as_deref().ok_or_else(||StoreError(MEMORY_EVIDENCE_INVALID.into()))?;
                let run_id=current_run_id.as_deref().ok_or_else(||StoreError(MEMORY_EVIDENCE_INVALID.into()))?;
                let row=tx.query_row("SELECT tool_name,excerpt FROM run_tool_evidence WHERE id=?1 AND agent_id=?2 AND run_id=?3 AND expires_at_ms>?4",params![evidence_id,agent_id,run_id,now],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))).optional()?;
                let Some((tool_name,excerpt))=row else {
                    let entry=AgentAuditEntry{id:Uuid::new_v4().to_string(),agent_id:Some(agent_id.clone()),group_id:None,run_id:Some(run_id.to_owned()),kind:"memory_write_denied".into(),capability:Some("memory:own".into()),server_id:None,tool_id:None,outcome:"denied".into(),detail_json:json!({"reason":"evidence_unresolved","evidence_id":evidence_id}).to_string(),created_at_ms:now};
                    audit_tx(&tx,&entry)?;tx.commit()?;return Err(StoreError(MEMORY_EVIDENCE_INVALID.into()));
                };
                if quote.is_empty() || !excerpt.contains(&quote) {
                    let entry=AgentAuditEntry{id:Uuid::new_v4().to_string(),agent_id:Some(agent_id.clone()),group_id:None,run_id:Some(run_id.to_owned()),kind:"memory_write_denied".into(),capability:Some("memory:own".into()),server_id:None,tool_id:None,outcome:"denied".into(),detail_json:json!({"reason":"evidence_unresolved","evidence_id":evidence_id}).to_string(),created_at_ms:now};
                    audit_tx(&tx,&entry)?;tx.commit()?;return Err(StoreError(MEMORY_EVIDENCE_INVALID.into()));
                }
                (tool_name,quote.clone(),Some(run_id.to_owned()),false)
            };
            let promote=promote_task_result && is_task_result && agent_kind=="main" && parent_agent_id.is_none();
            // Re-resolve in the write transaction immediately before inserting;
            // a root can only use its own bot folder, never a descendant folder.
            let folder_id=resolve_agent_memory_folder(&tx,&agent_id)?
                .ok_or_else(||StoreError(AGENT_GRANT_INVALID.into()))?;
            let id=Uuid::new_v4().to_string();
            let content_hash=format!("{:x}",sha2::Sha256::digest(format!("{}\n{}",title,content).as_bytes()));
            let status=if promote {"active"} else {"quarantined"};
            tx.execute(
                "INSERT INTO memories(id,scope,folder_id,kind,title,content,retrieval_keys,confidence,importance,sensitivity,pinned,origin,status,valid_from_ms,valid_to_ms,superseded_by,source_conversation_id,source_message_id,source_run_id,source_label,source_excerpt,created_at_ms,updated_at_ms,last_used_at_ms,use_count,user_edited,content_hash,evidence_role,superseded_reason) VALUES(?1,'project',?2,?3,?4,?5,'',0.5,3,'normal',0,'autonomous',?6,?7,NULL,NULL,?8,NULL,?9,?10,?11,?7,?7,NULL,0,0,?12,'assistant',NULL)",
                params![id,folder_id,kind,title,content,status,now,conversation_id,source_run_id,source_label,source_excerpt,content_hash],
            )?;
            for (entity,display) in &normalized_entities {
                tx.execute("INSERT INTO memory_entities(memory_id,entity,display) VALUES(?1,?2,?3)",params![id,entity,display])?;
            }
            let entry = AgentAuditEntry { id:Uuid::new_v4().to_string(),agent_id:Some(agent_id),group_id:None,run_id:source_run_id.clone(),kind:if promote {"memory_promoted"} else {"memory_quarantined"}.into(),capability:Some("memory:own".into()),server_id:None,tool_id:None,outcome:if promote {"promoted"} else {"quarantined"}.into(),detail_json:json!({"memory_id":id,"item_id":item_id,"evidence_id":evidence_id,"rationale":rationale.trim()}).to_string(),created_at_ms:now };
            audit_tx(&tx,&entry)?;
            let row=tx.query_row("SELECT id,title,content,kind,origin,status,confidence,evidence_role,created_at_ms,updated_at_ms FROM memories WHERE id=?1",[&id],row_quarantined)?;
            tx.commit()?;
            Ok(row)
        }).await
    }

    pub async fn list_quarantined_memories(
        &self,
        limit: usize,
    ) -> Result<Vec<QuarantinedMemory>, StoreError> {
        let limit = limit.clamp(1, 500) as i64;
        self.call(move |connection| {
            let mut statement=connection.prepare("SELECT id,title,content,kind,origin,status,confidence,evidence_role,created_at_ms,updated_at_ms FROM memories WHERE status='quarantined' AND origin='autonomous' ORDER BY updated_at_ms DESC,id LIMIT ?1")?;
            Ok(statement.query_map([limit],row_quarantined)?.collect::<Result<Vec<_>,_>>()?)
        }).await
    }

    /// Retrieval has its own labelled segment: no profile/pinned/summary item
    /// can enter it, and the aggregate is bounded to two items and 2 KiB.
    pub async fn quarantined_memory_segment(&self, agent_id: String) -> Result<String, StoreError> {
        self.call(move |connection| {
            let active: bool=connection.query_row("SELECT EXISTS(SELECT 1 FROM agents WHERE id=?1 AND lifetime='persistent' AND state='active')",[&agent_id],|r|r.get(0))?;
            if !active { return Ok(String::new()); }
            let Some(folder)=resolve_agent_memory_folder(connection,&agent_id)? else { return Ok(String::new()); };
            let mut statement=connection.prepare("SELECT id,title,content FROM memories WHERE folder_id=?1 AND origin='autonomous' AND status='quarantined' AND kind!='profile' AND pinned=0 ORDER BY updated_at_ms DESC,id LIMIT 2")?;
            let rows=statement.query_map([folder],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?)))?.collect::<Result<Vec<_>,_>>()?;
            let mut segment=String::new();
            for (id,title,content) in rows {
                let candidate=format!("[unverified] [mem:{id}] {title}: {content}\n");
                if segment.len()+candidate.len()>QUARANTINE_SEGMENT_MAX_BYTES { break; }
                segment.push_str(&candidate);
            }
            Ok(segment)
        }).await
    }

    pub async fn promote_memory(
        &self,
        id: String,
        expected_updated_at_ms: i64,
        now: i64,
    ) -> Result<bool, StoreError> {
        self.call(move |connection| {
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let agent_id: Option<String>=tx.query_row("SELECT a.id FROM agents a LEFT JOIN folders f ON f.id=a.folder_id OR f.bot_id=a.bot_id JOIN memories m ON m.folder_id=f.id WHERE m.id=?1 LIMIT 1",[&id],|r|r.get(0)).optional()?;
            let changed=tx.execute("UPDATE memories SET status='active',updated_at_ms=?1 WHERE id=?2 AND status='quarantined' AND updated_at_ms=?3",params![now,id,expected_updated_at_ms])?==1;
            if changed {
                let entry=AgentAuditEntry{id:Uuid::new_v4().to_string(),agent_id,group_id:None,run_id:None,kind:"memory_promoted".into(),capability:Some("memory:review".into()),server_id:None,tool_id:None,outcome:"promoted".into(),detail_json:json!({"memory_id":id,"expected_updated_at_ms":expected_updated_at_ms}).to_string(),created_at_ms:now};
                audit_tx(&tx,&entry)?;
            }
            tx.commit()?;
            Ok(changed)
        }).await
    }

    pub async fn reject_memory(
        &self,
        id: String,
        reason: String,
        now: i64,
    ) -> Result<bool, StoreError> {
        let reason = reason.trim().chars().take(300).collect::<String>();
        if reason.is_empty() {
            return Err(StoreError(AGENT_GRANT_INVALID.into()));
        }
        self.call(move |connection| {
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let agent_id:Option<String>=tx.query_row("SELECT a.id FROM agents a LEFT JOIN folders f ON f.id=a.folder_id OR f.bot_id=a.bot_id JOIN memories m ON m.folder_id=f.id WHERE m.id=?1 LIMIT 1",[&id],|r|r.get(0)).optional()?;
            let changed=tx.execute("UPDATE memories SET status='superseded',valid_to_ms=?1,updated_at_ms=?1 WHERE id=?2 AND status='quarantined'",params![now,id])?==1;
            if changed {let entry=AgentAuditEntry{id:Uuid::new_v4().to_string(),agent_id,group_id:None,run_id:None,kind:"memory_rejected".into(),capability:Some("memory:review".into()),server_id:None,tool_id:None,outcome:"rejected".into(),detail_json:json!({"memory_id":id,"reason":reason}).to_string(),created_at_ms:now};audit_tx(&tx,&entry)?;}
            tx.commit()?;Ok(changed)
        }).await
    }

    pub async fn edit_quarantined_memory(
        &self,
        id: String,
        title: String,
        content: String,
        now: i64,
    ) -> Result<Option<QuarantinedMemory>, StoreError> {
        let title = title.trim().to_owned();
        let content = content.trim().to_owned();
        if title.is_empty() || title.len() > 200 || content.is_empty() || content.len() > 4096 {
            return Err(StoreError(AGENT_GRANT_INVALID.into()));
        }
        self.call(move |connection| {
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let agent_id:Option<String>=tx.query_row("SELECT a.id FROM agents a LEFT JOIN folders f ON f.id=a.folder_id OR f.bot_id=a.bot_id JOIN memories m ON m.folder_id=f.id WHERE m.id=?1 LIMIT 1",[&id],|r|r.get(0)).optional()?;
            let hash=format!("{:x}",sha2::Sha256::digest(format!("{}\n{}",title,content).as_bytes()));
            let changed=tx.execute("UPDATE memories SET title=?1,content=?2,content_hash=?3,updated_at_ms=?4 WHERE id=?5 AND status='quarantined'",params![title,content,hash,now,id])?==1;
            let row=if changed {let entry=AgentAuditEntry{id:Uuid::new_v4().to_string(),agent_id,group_id:None,run_id:None,kind:"memory_edited".into(),capability:Some("memory:review".into()),server_id:None,tool_id:None,outcome:"edited".into(),detail_json:json!({"memory_id":id}).to_string(),created_at_ms:now};audit_tx(&tx,&entry)?;Some(tx.query_row("SELECT id,title,content,kind,origin,status,confidence,evidence_role,created_at_ms,updated_at_ms FROM memories WHERE id=?1",[&id],row_quarantined)?)}else{None};
            tx.commit()?;Ok(row)
        }).await
    }

    /// Atomically claims each 24-hour notice once; callers deliver the returned
    /// proposal ids through the existing owner notification channel.
    pub async fn claim_proposal_expiry_notices(
        &self,
        now: i64,
        limit: usize,
    ) -> Result<Vec<String>, StoreError> {
        let limit = limit.clamp(1, 500) as i64;
        self.call(move |connection| {
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let mut statement=tx.prepare("SELECT p.id FROM memory_proposals p LEFT JOIN memory_proposal_notices n ON n.proposal_id=p.id WHERE p.status='pending' AND p.expires_at_ms>?1 AND p.expires_at_ms<=?2 AND n.proposal_id IS NULL ORDER BY p.expires_at_ms,p.id LIMIT ?3")?;
            let ids=statement.query_map(params![now,now.saturating_add(PROPOSAL_NOTICE_LEAD_MS),limit],|r|r.get::<_,String>(0))?.collect::<Result<Vec<_>,_>>()?;
            drop(statement);
            for id in &ids {tx.execute("INSERT OR IGNORE INTO memory_proposal_notices(proposal_id,notified_at_ms) VALUES(?1,?2)",params![id,now])?;}
            tx.commit()?;Ok(ids)
        }).await
    }

    pub async fn expire_due_memory_proposals(&self, now: i64) -> Result<Vec<String>, StoreError> {
        self.call(move |connection| {
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let mut statement=tx.prepare("SELECT id FROM memory_proposals WHERE status='pending' AND expires_at_ms IS NOT NULL AND expires_at_ms<=?1 ORDER BY expires_at_ms,id")?;
            let ids=statement.query_map([now],|r|r.get::<_,String>(0))?.collect::<Result<Vec<_>,_>>()?;
            drop(statement);
            for id in &ids {tx.execute("UPDATE memory_proposals SET status='expired',resolved_at_ms=?1,resolution_note='expired',stale_reason='The proposal expired before owner review.' WHERE id=?2 AND status='pending'",params![now,id])?;}
            tx.commit()?;Ok(ids)
        }).await
    }
}

fn resolve_agent_memory_folder(
    connection: &Connection,
    agent_id: &str,
) -> Result<Option<String>, StoreError> {
    Ok(connection.query_row(
        "SELECT COALESCE(a.folder_id,bf.id) FROM agents a LEFT JOIN bots b ON b.id=a.bot_id LEFT JOIN folders bf ON bf.bot_id=b.id WHERE a.id=?1",
        [agent_id], |row| row.get(0),
    ).optional()?.flatten())
}

fn normalize_quote(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn extract_evidence_strings(value: Value) -> Vec<String> {
    match value {
        Value::String(text) => vec![text],
        Value::Array(values) => values
            .into_iter()
            .flat_map(extract_evidence_strings)
            .collect(),
        Value::Object(mut object) => object
            .remove("quote")
            .and_then(|value| value.as_str().map(str::to_owned))
            .into_iter()
            .collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attenuation_and_scope_rules_are_narrowing_only() {
        assert!(capability_covers(
            "mcp_server:notes",
            "mcp_tool:notes:search"
        ));
        assert!(!capability_covers(
            "mcp_tool:notes:search",
            "mcp_server:notes"
        ));
        assert!(scope_is_subset(
            &json!({"metadata_hash":"abc","readonly":true}),
            &json!({"metadata_hash":"abc"})
        ));
        assert!(!scope_is_subset(
            &json!({}),
            &json!({"metadata_hash":"abc"})
        ));
        assert!(scope_is_subset(&json!({"x":1}), &json!({})));
    }

    #[test]
    fn memory_quote_must_match_normalized_stored_evidence() {
        let stored = extract_evidence_strings(
            json!(["The exact stored evidence says hello   there.", {"quote":"Another stored result."}]),
        );
        assert!(stored.iter().any(|source| {
            normalize_quote(source)
                .contains(&normalize_quote("exact stored evidence says hello there"))
        }));
        assert!(
            !stored
                .iter()
                .any(|source| normalize_quote(source).contains("agent generated this"))
        );
    }

    #[test]
    fn schema_rebuild_preserves_memories_entities_and_fts_rows() {
        let connection = Connection::open_in_memory().unwrap();
        connection.execute_batch("PRAGMA foreign_keys=ON;
          CREATE TABLE agents(id TEXT PRIMARY KEY); CREATE TABLE task_groups(id TEXT PRIMARY KEY);
          CREATE TABLE folders(id TEXT PRIMARY KEY); CREATE TABLE conversations(id TEXT PRIMARY KEY);
          CREATE TABLE memories(id TEXT PRIMARY KEY,scope TEXT NOT NULL,folder_id TEXT REFERENCES folders(id),kind TEXT NOT NULL,title TEXT NOT NULL,content TEXT NOT NULL,retrieval_keys TEXT NOT NULL DEFAULT '',confidence REAL NOT NULL DEFAULT 0.8,importance INTEGER NOT NULL DEFAULT 3,sensitivity TEXT NOT NULL DEFAULT 'normal',pinned INTEGER NOT NULL DEFAULT 0,origin TEXT NOT NULL DEFAULT 'manual',status TEXT NOT NULL DEFAULT 'active',valid_from_ms INTEGER NOT NULL,valid_to_ms INTEGER,superseded_by TEXT REFERENCES memories(id) ON DELETE SET NULL,source_conversation_id TEXT,source_message_id TEXT,source_run_id TEXT,source_label TEXT,source_excerpt TEXT,created_at_ms INTEGER NOT NULL,updated_at_ms INTEGER NOT NULL,last_used_at_ms INTEGER,use_count INTEGER NOT NULL DEFAULT 0,user_edited INTEGER NOT NULL DEFAULT 0,content_hash TEXT NOT NULL DEFAULT '',evidence_role TEXT NOT NULL DEFAULT 'owner',superseded_reason TEXT);
          CREATE TABLE memory_entities(memory_id TEXT NOT NULL REFERENCES memories(id) ON DELETE CASCADE,entity TEXT NOT NULL,display TEXT NOT NULL,PRIMARY KEY(memory_id,entity));
          CREATE VIRTUAL TABLE memory_fts USING fts5(memory_id UNINDEXED,title,content,retrieval_keys,entities,tokenize='porter unicode61');
          CREATE TRIGGER memories_fts_insert AFTER INSERT ON memories BEGIN INSERT INTO memory_fts VALUES(new.id,new.title,new.content,new.retrieval_keys,''); END;
          CREATE TRIGGER memories_fts_update AFTER UPDATE OF title,content,retrieval_keys ON memories BEGIN DELETE FROM memory_fts WHERE memory_id=old.id; INSERT INTO memory_fts VALUES(new.id,new.title,new.content,new.retrieval_keys,coalesce((SELECT group_concat(entity,' ') FROM memory_entities WHERE memory_id=new.id),'')); END;
          CREATE TRIGGER memories_fts_delete AFTER DELETE ON memories BEGIN DELETE FROM memory_fts WHERE memory_id=old.id; END;
          CREATE TRIGGER memory_entities_fts_insert AFTER INSERT ON memory_entities BEGIN UPDATE memory_fts SET entities=coalesce((SELECT group_concat(entity,' ') FROM memory_entities WHERE memory_id=new.memory_id),'') WHERE memory_id=new.memory_id; END;
          CREATE TRIGGER memory_entities_fts_delete AFTER DELETE ON memory_entities BEGIN UPDATE memory_fts SET entities=coalesce((SELECT group_concat(entity,' ') FROM memory_entities WHERE memory_id=old.memory_id),'') WHERE memory_id=old.memory_id; END;
          CREATE TABLE memory_proposals(id TEXT PRIMARY KEY,target_memory_id TEXT REFERENCES memories(id) ON DELETE SET NULL,created_at_ms INTEGER NOT NULL,status TEXT NOT NULL,resolved_at_ms INTEGER,resolution_note TEXT);
          CREATE TABLE mcp_tool_metadata(server_id TEXT NOT NULL,tool_name TEXT NOT NULL,metadata_hash TEXT NOT NULL,approved_at_ms INTEGER,disabled_at_ms INTEGER,PRIMARY KEY(server_id,tool_name));
          INSERT INTO folders VALUES('folder'); INSERT INTO memories(id,scope,folder_id,kind,title,content,retrieval_keys,valid_from_ms,valid_to_ms,superseded_by,source_conversation_id,source_message_id,source_run_id,source_label,source_excerpt,created_at_ms,updated_at_ms,last_used_at_ms,content_hash,evidence_role,superseded_reason) VALUES('m1','project','folder','fact','Deploy checklist','Deploy the atlas service','release task',1,NULL,NULL,NULL,NULL,NULL,NULL,NULL,1,1,NULL,'hash1','owner',NULL),('m2','project','folder','fact','Run review','Review the atlas build','build release',2,NULL,NULL,NULL,NULL,NULL,NULL,NULL,2,2,NULL,'hash2','assistant',NULL);
          INSERT INTO memory_entities VALUES('m1','aliastoken','Alias token'),('m2','release','Release');
          INSERT INTO memory_proposals(id,target_memory_id,created_at_ms,status) VALUES('p1','m1',3,'pending');
          INSERT INTO mcp_tool_metadata VALUES('srv','read','hash',1,NULL);").unwrap();
        connection
            .execute_batch(include_str!(
                "../migrations/0044_agent_grants_and_quarantine.sql"
            ))
            .unwrap();
        let memories: i64 = connection
            .query_row("SELECT count(*) FROM memories", [], |r| r.get(0))
            .unwrap();
        let entities: i64 = connection
            .query_row("SELECT count(*) FROM memory_entities", [], |r| r.get(0))
            .unwrap();
        let fts: i64 = connection
            .query_row("SELECT count(*) FROM memory_fts", [], |r| r.get(0))
            .unwrap();
        assert_eq!((memories, entities, fts), (2, 2, 2));
        let entity_match: i64 = connection
            .query_row(
                "SELECT count(*) FROM memory_fts WHERE memory_fts MATCH 'aliastoken'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(entity_match, 1);
        let proposal_target: Option<String> = connection
            .query_row(
                "SELECT target_memory_id FROM memory_proposals WHERE id='p1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(proposal_target.as_deref(), Some("m1"));
        let triggers:i64=connection.query_row("SELECT count(*) FROM sqlite_master WHERE type='trigger' AND name IN ('memories_fts_insert','memories_fts_update','memories_fts_delete','memory_entities_fts_insert','memory_entities_fts_delete')",[],|r|r.get(0)).unwrap();
        assert_eq!(triggers, 5);
        assert_eq!(
            connection
                .query_row::<i64, _, _>(
                    "SELECT read_only FROM mcp_tool_metadata WHERE server_id='srv'",
                    [],
                    |r| r.get(0)
                )
                .unwrap(),
            0
        );
    }

    async fn persistent_lead() -> (tempfile::TempDir, Store, String, AgentRecord) {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(directory.path().join("a006.sqlite"))
            .await
            .unwrap();
        let bot = store
            .create_bot(Some("Grant fixture".into()))
            .await
            .unwrap();
        let bot_id = bot.id.clone();
        let root_id = store
            .call(move |connection| {
                Ok(connection.query_row(
                    "SELECT id FROM agents WHERE bot_id=?1",
                    [bot_id],
                    |r| r.get::<_, String>(0),
                )?)
            })
            .await
            .unwrap();
        store
            .call({
                let root_id = root_id.clone();
                move |connection| {
                    connection
                        .execute("UPDATE agents SET slot_budget=16 WHERE id=?1", [&root_id])?;
                    Ok(())
                }
            })
            .await
            .unwrap();
        let lead = store
            .create_agent(NewAgent {
                kind: "lead".into(),
                parent_agent_id: root_id.clone(),
                lifetime: "persistent".into(),
                name: "Grant lead".into(),
                instructions: None,
                slot_budget: 2,
                daily_token_budget: 0,
                model_connection_id: None,
                model_id: None,
            })
            .await
            .unwrap();
        (directory, store, root_id, lead)
    }

    #[tokio::test]
    async fn grant_chain_attenuates_rechecks_expiry_revocation_and_audits() {
        let (_directory, store, root_id, lead) = persistent_lead().await;
        let now = 10_000;
        store
            .create_agent_grant(AgentGrantRequest {
                agent_id: root_id.clone(),
                capability: "mcp_server:notes".into(),
                scope: json!({}),
                grantor_agent_id: None,
                expires_at_ms: None,
                owner_configured: true,
                now,
            })
            .await
            .unwrap();
        let child = store
            .create_agent(NewAgent {
                kind: "subagent".into(),
                parent_agent_id: lead.id.clone(),
                lifetime: "ephemeral".into(),
                name: "Grant child".into(),
                instructions: None,
                slot_budget: 0,
                daily_token_budget: 0,
                model_connection_id: None,
                model_id: None,
            })
            .await
            .unwrap();
        let child_grant = store
            .create_agent_grant(AgentGrantRequest {
                agent_id: lead.id.clone(),
                capability: "mcp_tool:notes:search".into(),
                scope: json!({"metadata_hash":"hash-v1"}),
                grantor_agent_id: Some(root_id.clone()),
                expires_at_ms: Some(now + 100),
                owner_configured: true,
                now,
            })
            .await
            .unwrap();
        assert!(
            store
                .agent_has_capability(
                    lead.id.clone(),
                    "mcp_tool:notes:search".into(),
                    json!({"metadata_hash":"hash-v1"}),
                    now + 50
                )
                .await
                .unwrap()
        );
        assert!(
            !store
                .agent_has_capability(
                    lead.id.clone(),
                    "mcp_tool:notes:search".into(),
                    json!({"metadata_hash":"hash-v2"}),
                    now + 50
                )
                .await
                .unwrap()
        );
        assert!(
            store
                .create_agent_grant(AgentGrantRequest {
                    agent_id: child.id.clone(),
                    capability: "mcp_server:notes".into(),
                    scope: json!({}),
                    grantor_agent_id: Some(lead.id.clone()),
                    expires_at_ms: None,
                    owner_configured: true,
                    now,
                })
                .await
                .is_err()
        );
        assert!(
            !store
                .agent_has_capability(
                    lead.id.clone(),
                    "mcp_tool:notes:search".into(),
                    json!({"metadata_hash":"hash-v1"}),
                    now + 100
                )
                .await
                .unwrap()
        );
        assert!(
            store
                .revoke_agent_grant_by(child_grant.id.clone(), Some(root_id.clone()), now + 101)
                .await
                .unwrap()
                .is_some()
        );
        assert!(
            !store
                .agent_has_capability(
                    lead.id.clone(),
                    "mcp_tool:notes:search".into(),
                    json!({"metadata_hash":"hash-v1"}),
                    now + 102
                )
                .await
                .unwrap()
        );
        let audit = store.list_agent_audit(root_id, 100).await.unwrap();
        assert!(audit.iter().any(|row| row.kind == "grant_expired"));
        assert!(audit.iter().any(|row| row.kind == "grant_revoked"));
        assert!(audit.iter().any(|row| row.kind == "grant_denied"));
    }

    #[tokio::test]
    async fn an_autonomous_bot_decides_its_own_capabilities_and_the_owner_can_withdraw_one() {
        let (_directory, store, root_id, _lead) = persistent_lead().await;
        let now = 30_000;
        // A bot is autonomous by default: the main agent holds what it needs
        // without an owner grant.
        let bot_id = store
            .agent_bot_id_for(root_id.clone())
            .await
            .unwrap()
            .expect("the root agent belongs to a bot");
        assert!(store.bot_autonomous(bot_id.clone()).await.unwrap());
        let grant = store
            .grant_autonomous_capability(root_id.clone(), "mcp_server:notes".into(), json!({}), now)
            .await
            .unwrap();
        assert_eq!(grant.capability, "mcp_server:notes");
        assert!(
            store
                .agent_has_capability(
                    root_id.clone(),
                    "mcp_tool:notes:search".into(),
                    json!({"metadata_hash":"hash"}),
                    now,
                )
                .await
                .unwrap()
        );
        // The same capability is held once, not once per call.
        let again = store
            .grant_autonomous_capability(
                root_id.clone(),
                "mcp_server:notes".into(),
                json!({}),
                now + 1,
            )
            .await
            .unwrap();
        assert_eq!(again.id, grant.id);
        // The owner takes the server away: the whole bot loses it.
        let denied = store
            .deny_bot_capability(bot_id.clone(), "mcp_server:notes".into(), now + 2)
            .await
            .unwrap();
        assert_eq!(denied.len(), 1);
        assert!(
            !store
                .agent_has_capability(
                    root_id.clone(),
                    "mcp_tool:notes:search".into(),
                    json!({"metadata_hash":"hash"}),
                    now + 3,
                )
                .await
                .unwrap()
        );
        assert!(
            store
                .grant_autonomous_capability(
                    root_id.clone(),
                    "mcp_server:notes".into(),
                    json!({}),
                    now + 4,
                )
                .await
                .is_err()
        );
        // And gives it back.
        store
            .allow_bot_capability(bot_id.clone(), "mcp_server:notes".into())
            .await
            .unwrap();
        assert!(
            store
                .agent_has_capability(
                    root_id.clone(),
                    "mcp_tool:notes:search".into(),
                    json!({"metadata_hash":"hash"}),
                    now + 5,
                )
                .await
                .unwrap()
        );
        // A bot that is not autonomous decides nothing for itself.
        store
            .set_bot_autonomous(bot_id.clone(), false)
            .await
            .unwrap();
        assert!(
            store
                .grant_autonomous_capability(
                    root_id.clone(),
                    "tool:shell".into(),
                    json!({}),
                    now + 6,
                )
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn the_autonomy_migration_raises_only_the_old_defaults() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("migration.sqlite");
        let connection = rusqlite::Connection::open(&path).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE bots(id TEXT PRIMARY KEY,daily_token_budget INTEGER NOT NULL);
                 CREATE TABLE bot_capability_settings(bot_id TEXT PRIMARY KEY,capabilities_paused INTEGER NOT NULL);
                 CREATE TABLE agents(id TEXT PRIMARY KEY,kind TEXT NOT NULL,slot_budget INTEGER NOT NULL);
                 INSERT INTO bots VALUES('old',500000000);
                 INSERT INTO bots VALUES('custom',12345);
                 INSERT INTO bot_capability_settings VALUES('old',0);
                 INSERT INTO bot_capability_settings VALUES('custom',0);
                 INSERT INTO agents VALUES('root','main',0);
                 INSERT INTO agents VALUES('lead','lead',3);",
            )
            .unwrap();
        connection
            .execute_batch(include_str!("../migrations/0046_autonomous_main_agent.sql"))
            .unwrap();
        let budget: i64 = connection
            .query_row(
                "SELECT daily_token_budget FROM bots WHERE id='old'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(budget, 1_000_000_000);
        let custom: i64 = connection
            .query_row(
                "SELECT daily_token_budget FROM bots WHERE id='custom'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(custom, 12345);
        let slots: i64 = connection
            .query_row("SELECT slot_budget FROM agents WHERE id='root'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(slots, 20);
        let lead_slots: i64 = connection
            .query_row("SELECT slot_budget FROM agents WHERE id='lead'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(lead_slots, 3);
        let autonomous: i64 = connection
            .query_row(
                "SELECT autonomous FROM bot_capability_settings WHERE bot_id='old'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(autonomous, 1);
    }

    #[tokio::test]
    async fn quarantine_requires_stored_evidence_and_owner_actions_are_conditional() {
        let (_directory, store, _root_id, lead) = persistent_lead().await;
        let now = 20_000;
        let group_id = "a006-group".to_owned();
        let agent_id = lead.id.clone();
        store.call({
            let group_id = group_id.clone();
            let agent_id = agent_id.clone();
            move |connection| {
                connection.execute("INSERT INTO task_groups(id,lead_agent_id,title,goal,state,priority,budget_tokens,spent_tokens,created_at_ms,updated_at_ms) VALUES(?1,?2,'Work','Collect source evidence','active',3,1000,0,?3,?3)",params![group_id,agent_id,now])?;
                connection.execute("INSERT INTO task_items(id,group_id,title,goal,acceptance,state,assignee_agent_id,budget_tokens,spent_tokens,result_json,created_at_ms,updated_at_ms) VALUES('a006-item','a006-group','Research','Find evidence','Quote source','review',?1,1000,0,?2,?3,?3)",params![agent_id,json!({"evidence":"The deployment window is Friday at 09:00 UTC."}).to_string(),now])?;
                Ok(())
            }
        }).await.unwrap();
        let rejected = store
            .quarantine_memory(QuarantineMemoryRequest {
                agent_id: lead.id.clone(),
                item_id: Some("a006-item".into()),
                evidence_id: None,
                current_run_id: None,
                promote_task_result: false,
                title: "Invented claim".into(),
                content: "This prose is unsupported.".into(),
                kind: "fact".into(),
                quote: "agent generated this".into(),
                rationale: "Unsupported".into(),
                entities: Vec::new(),
                now,
            })
            .await;
        assert_eq!(rejected.unwrap_err().0, MEMORY_EVIDENCE_INVALID);
        let item = store
            .quarantine_memory(QuarantineMemoryRequest {
                agent_id: lead.id.clone(),
                item_id: Some("a006-item".into()),
                evidence_id: None,
                current_run_id: None,
                promote_task_result: false,
                title: "Deployment window".into(),
                content: "The deployment is scheduled Friday.".into(),
                kind: "fact".into(),
                quote: "The deployment window is Friday at 09:00 UTC.".into(),
                rationale: "Useful task note".into(),
                entities: vec!["Deployment".into()],
                now,
            })
            .await
            .unwrap();
        assert_eq!(item.status, "quarantined");
        let segment = store
            .quarantined_memory_segment(lead.id.clone())
            .await
            .unwrap();
        assert!(segment.starts_with("[unverified]"));
        let second = store
            .quarantine_memory(QuarantineMemoryRequest {
                agent_id: lead.id.clone(),
                item_id: Some("a006-item".into()),
                evidence_id: None,
                current_run_id: None,
                promote_task_result: false,
                title: "Second bounded note".into(),
                content: "x".repeat(800),
                kind: "fact".into(),
                quote: "The deployment window is Friday at 09:00 UTC.".into(),
                rationale: "Check retrieval limits".into(),
                entities: Vec::new(),
                now: now + 1,
            })
            .await
            .unwrap();
        let third = store
            .quarantine_memory(QuarantineMemoryRequest {
                agent_id: lead.id.clone(),
                item_id: Some("a006-item".into()),
                evidence_id: None,
                current_run_id: None,
                promote_task_result: false,
                title: "Third bounded note".into(),
                content: "y".repeat(800),
                kind: "fact".into(),
                quote: "The deployment window is Friday at 09:00 UTC.".into(),
                rationale: "Check retrieval limits".into(),
                entities: Vec::new(),
                now: now + 2,
            })
            .await
            .unwrap();
        let bounded_segment = store
            .quarantined_memory_segment(lead.id.clone())
            .await
            .unwrap();
        assert_eq!(bounded_segment.matches("[unverified]").count(), 2);
        assert!(bounded_segment.len() <= 2 * 1024);
        assert!(bounded_segment.contains(&second.id));
        assert!(bounded_segment.contains(&third.id));
        assert!(
            store
                .reject_memory(second.id, "Bounded retrieval fixture".into(), now + 3)
                .await
                .unwrap()
        );
        assert!(
            store
                .reject_memory(third.id, "Bounded retrieval fixture".into(), now + 3)
                .await
                .unwrap()
        );
        let edited = store
            .edit_quarantined_memory(
                item.id.clone(),
                "Edited note".into(),
                "Edited content.".into(),
                now + 1,
            )
            .await
            .unwrap()
            .unwrap();
        assert!(
            !store
                .promote_memory(item.id.clone(), item.updated_at_ms, now + 2)
                .await
                .unwrap()
        );
        assert!(
            store
                .promote_memory(item.id.clone(), edited.updated_at_ms, now + 2)
                .await
                .unwrap()
        );
        assert_eq!(store.list_quarantined_memories(20).await.unwrap().len(), 0);
        let audit = store.list_agent_audit(lead.id, 100).await.unwrap();
        assert!(audit.iter().any(|row| row.kind == "memory_quarantined"));
        assert!(audit.iter().any(|row| row.kind == "memory_write_denied"));
        assert!(audit.iter().any(|row| row.kind == "memory_edited"));
        assert!(audit.iter().any(|row| row.kind == "memory_promoted"));
    }

    #[tokio::test]
    async fn proposal_expiry_defaults_to_fourteen_days_and_notice_is_deduplicated() {
        let (_directory, store, _root_id, _lead) = persistent_lead().await;
        let bot = store
            .create_bot(Some("Proposal fixture".into()))
            .await
            .unwrap();
        let bot_id = bot.id.clone();
        let lookup_bot_id = bot_id.clone();
        let folder_id = store
            .call(move |connection| {
                Ok(connection.query_row(
                    "SELECT id FROM folders WHERE bot_id=?1",
                    [lookup_bot_id],
                    |r| r.get::<_, String>(0),
                )?)
            })
            .await
            .unwrap();
        let created_at = 30_000_i64;
        store.call({
            let folder_id=folder_id.clone();
            move |connection| {
                connection.execute("INSERT INTO memory_proposals(id,bot_id,folder_id,action,title,content,kind,retrieval_keys,entities_json,importance,confidence,evidence_quote,evidence_role,rationale,requires_owner,status,content_hash,created_at_ms) VALUES('a006-proposal',?1,?2,'promote','Proposal','Evidence-backed proposal','fact','[]','[]',3,0.5,'Stored quote','assistant','Review this',0,'pending','hash',?3)",params![bot_id,folder_id,created_at])?;
                Ok(())
            }
        }).await.unwrap();
        let expiry = store
            .call(|connection| {
                Ok(connection.query_row(
                    "SELECT expires_at_ms FROM memory_proposals WHERE id='a006-proposal'",
                    [],
                    |r| r.get::<_, i64>(0),
                )?)
            })
            .await
            .unwrap();
        assert_eq!(expiry, created_at + PROPOSAL_TTL_MS);
        let notice_time = expiry - PROPOSAL_NOTICE_LEAD_MS + 1;
        assert_eq!(
            store
                .claim_proposal_expiry_notices(notice_time, 50)
                .await
                .unwrap(),
            vec!["a006-proposal"]
        );
        assert!(
            store
                .claim_proposal_expiry_notices(notice_time + 1, 50)
                .await
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            store.expire_due_memory_proposals(expiry).await.unwrap(),
            vec!["a006-proposal"]
        );
        let stale_reason = store
            .call(|connection| {
                Ok(connection.query_row(
                    "SELECT stale_reason FROM memory_proposals WHERE id='a006-proposal'",
                    [],
                    |r| r.get::<_, String>(0),
                )?)
            })
            .await
            .unwrap();
        assert!(!stale_reason.is_empty());
    }

    #[tokio::test]
    async fn expired_autonomous_grant_is_renewed_while_an_active_grant_deduplicates() {
        let (_directory, store, root_id, _lead) = persistent_lead().await;
        let now = 30_000;
        let expired = store
            .create_agent_grant(AgentGrantRequest {
                agent_id: root_id.clone(),
                capability: "mcp_server:notes".into(),
                scope: json!({}),
                grantor_agent_id: None,
                expires_at_ms: Some(now - 1),
                owner_configured: true,
                now: now - 100,
            })
            .await
            .unwrap();
        assert_eq!(expired.expires_at_ms, Some(now - 1));

        // The expired row no longer satisfies the existing-grant probe, so the
        // renewal writes a fresh active grant.
        let renewed = store
            .grant_autonomous_capability(root_id.clone(), "mcp_server:notes".into(), json!({}), now)
            .await
            .unwrap();
        assert_ne!(renewed.id, expired.id);
        assert!(renewed.expires_at_ms.is_none());
        assert!(
            store
                .agent_has_capability(
                    root_id.clone(),
                    "mcp_tool:notes:search".into(),
                    json!({"metadata_hash": "hash"}),
                    now,
                )
                .await
                .unwrap()
        );

        // An active existing grant still deduplicates.
        let again = store
            .grant_autonomous_capability(
                root_id.clone(),
                "mcp_server:notes".into(),
                json!({}),
                now + 1,
            )
            .await
            .unwrap();
        assert_eq!(again.id, renewed.id);
    }
}
