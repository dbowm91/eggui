//! Owner-controlled, per-bot MCP invocation grants and single-use approvals.
//! Arguments are retained only while an approval is pending; audit rows contain
//! hashes and decisions, never argument values.

use super::*;
use rusqlite::{OptionalExtension, Transaction, types::Type};

pub const BOT_MCP_ACTIONS_PER_LOCAL_DAY: i64 = 20;
pub const BOT_MCP_APPROVAL_TTL_MS: i64 = 15 * 60 * 1000;
pub const BOT_MCP_APPROVAL_LIMIT: i64 = 20;
pub const BOT_MCP_APPROVAL_INVALID: &str = "That bot MCP approval is no longer valid.";
pub const BOT_MCP_ACTION_BUDGET: &str = "This bot has reached its daily MCP action limit.";
pub const BOT_MCP_GRANT_INVALID: &str = "That bot MCP grant is no longer valid.";
pub const BOT_MCP_GLOBAL_DISABLED: &str = "MCP is turned off in Settings.";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BotMcpToolGrant {
    pub id: String,
    pub bot_id: String,
    pub server_id: String,
    pub tool_name: String,
    pub metadata_hash: String,
    pub granted_at_ms: i64,
    pub revoked_at_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BotMcpApproval {
    pub id: String,
    pub bot_id: String,
    pub server_id: String,
    pub tool_name: String,
    pub metadata_hash: String,
    pub arguments: serde_json::Value,
    pub arguments_hash: String,
    pub requesting_run_id: String,
    pub status: String,
    pub created_at_ms: i64,
    pub expires_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BotMcpAuditRecord {
    pub id: i64,
    pub bot_id: String,
    pub capability: String,
    pub server_id: Option<String>,
    pub tool_name: String,
    pub arguments_hash: Option<String>,
    pub run_id: Option<String>,
    pub approval_id: Option<String>,
    pub decision: String,
    pub reason: String,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone)]
pub struct BotMcpApprovalRequest {
    pub bot_id: String,
    pub server_id: String,
    pub tool_name: String,
    pub metadata_hash: String,
    pub arguments_json: String,
    pub arguments_hash: String,
    pub run_id: String,
    pub now_ms: i64,
    pub expires_at_ms: i64,
}

#[derive(Debug, Clone)]
pub struct BotMcpAuditRequest {
    pub bot_id: String,
    pub server_id: Option<String>,
    pub tool_name: String,
    pub arguments_hash: Option<String>,
    pub run_id: Option<String>,
    pub decision: String,
    pub reason: String,
    pub now_ms: i64,
}

struct AuditInsert<'a> {
    bot_id: &'a str,
    server_id: Option<&'a str>,
    tool_name: &'a str,
    arguments_hash: Option<&'a str>,
    run_id: Option<&'a str>,
    approval_id: Option<&'a str>,
    decision: &'a str,
    reason: &'a str,
    now_ms: i64,
}

impl Store {
    /// Lists explicit capability policy overrides for one bot. Missing rows are
    /// intentionally not materialized so upgrades preserve the old behavior.
    pub async fn list_bot_capability_policy(
        &self,
        bot_id: String,
    ) -> Result<Vec<(String, String, i64)>, StoreError> {
        self.call(move |connection| {
            let mut statement = connection.prepare(
                "SELECT capability, mode, updated_at_ms FROM bot_capability_policy WHERE bot_id=?1 ORDER BY capability",
            )?;
            statement
                .query_map([bot_id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
                .collect::<Result<Vec<_>, _>>()
                .map_err(Into::into)
        })
        .await
    }

    /// Returns the effective policy mode. The grant bit is supplied by the
    /// caller because policy can never create a grant.
    pub async fn get_bot_capability_policy_mode(
        &self,
        bot_id: String,
        capability: String,
        granted: bool,
    ) -> Result<String, StoreError> {
        if !granted {
            return Ok("block".into());
        }
        self.call(move |connection| {
            let table_exists: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='bot_capability_policy')",
                [],
                |row| row.get(0),
            )?;
            if !table_exists {
                return Ok(if granted { "ask" } else { "block" }.into());
            }
            let mode: Option<String> = connection
                .query_row(
                    "SELECT mode FROM bot_capability_policy WHERE bot_id=?1 AND capability=?2",
                    params![bot_id, capability],
                    |row| row.get(0),
                )
                .optional()?;
            Ok(mode.unwrap_or_else(|| if granted { "ask" } else { "block" }.into()))
        })
        .await
    }

    /// Writes a mode and, when blocking, invalidates its pending MCP approvals
    /// in the same immediate transaction.
    pub async fn set_bot_capability_policy_mode(
        &self,
        bot_id: String,
        capability: String,
        mode: String,
        now_ms: i64,
    ) -> Result<(), StoreError> {
        if !["allow", "ask", "block"].contains(&mode.as_str()) {
            return Err(StoreError("Invalid bot capability policy mode.".into()));
        }
        if capability.is_empty() || capability.len() > 256 {
            return Err(StoreError(
                "Invalid bot capability policy capability.".into(),
            ));
        }
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let bot_exists: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM bots WHERE id=?1)",
                [&bot_id],
                |row| row.get(0),
            )?;
            if !bot_exists {
                return Err(StoreError(BOT_NOT_FOUND.into()));
            }
            tx.execute(
                "INSERT INTO bot_capability_policy(bot_id,capability,mode,updated_at_ms) VALUES(?1,?2,?3,?4) ON CONFLICT(bot_id,capability) DO UPDATE SET mode=excluded.mode,updated_at_ms=excluded.updated_at_ms",
                params![bot_id, capability, mode, now_ms],
            )?;
            if mode == "block" {
                if capability == "mcp.invoke" {
                    revoke_pending_tx(
                        &tx,
                        Some(&bot_id),
                        None,
                        None,
                        now_ms,
                        "capability_policy_blocked",
                    )?;
                } else if let Some((server_id, tool_name)) = policy_mcp_tool_parts(&capability) {
                    revoke_pending_tx(
                        &tx,
                        Some(&bot_id),
                        Some(server_id),
                        Some(tool_name),
                        now_ms,
                        "capability_policy_blocked",
                    )?;
                }
            }
            let (server_id, tool_name) = policy_mcp_tool_parts(&capability)
                .map(|(server, tool)| (Some(server), tool))
                .unwrap_or((None, capability.as_str()));
            let reason = format!("policy_changed;capability={capability};mode={mode}");
            insert_audit(
                &tx,
                AuditInsert {
                    bot_id: &bot_id,
                    server_id,
                    tool_name,
                    arguments_hash: None,
                    run_id: None,
                    approval_id: None,
                    decision: "allowed",
                    reason: &reason,
                    now_ms,
                },
            )?;
            tx.commit()?;
            Ok(())
        })
        .await
    }

    /// Adds mode/capability context to the existing hash-only MCP audit record.
    pub async fn record_bot_capability_policy_audit(
        &self,
        mut request: BotMcpAuditRequest,
        capability: String,
        mode: String,
    ) -> Result<(), StoreError> {
        request.reason = format!(
            "policy_capability={capability};mode={mode};{}",
            request.reason
        );
        self.record_bot_mcp_audit(request).await
    }

    pub async fn bot_capabilities_paused(&self, bot_id: String) -> Result<bool, StoreError> {
        self.call(move |connection| {
            connection
                .query_row(
                    "SELECT capabilities_paused FROM bot_capability_settings WHERE bot_id=?1",
                    [bot_id],
                    |row| row.get::<_, i64>(0),
                )
                .map(|value| value != 0)
                .map_err(Into::into)
        })
        .await
    }

    pub async fn set_bot_capabilities_paused(
        &self,
        bot_id: String,
        paused: bool,
        now_ms: i64,
    ) -> Result<(), StoreError> {
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM bots WHERE id=?1)", [&bot_id], |r| r.get(0))?;
            if !exists { return Err(StoreError(BOT_NOT_FOUND.into())); }
            tx.execute("INSERT INTO bot_capability_settings(bot_id,capabilities_paused) VALUES(?1,?2) ON CONFLICT(bot_id) DO UPDATE SET capabilities_paused=excluded.capabilities_paused", params![bot_id, paused as i64])?;
            if paused {
                revoke_pending_tx(&tx, Some(&bot_id), None, None, now_ms, "capabilities_paused")?;
            }
            insert_audit(&tx, AuditInsert {
                bot_id: &bot_id, server_id: None, tool_name: "*", arguments_hash: None,
                run_id: None, approval_id: None,
                decision: if paused { "revoked" } else { "allowed" },
                reason: if paused { "capabilities_paused" } else { "capabilities_resumed" }, now_ms,
            })?;
            tx.commit()?;
            Ok(())
        }).await
    }

    pub async fn list_bot_mcp_grants(
        &self,
        bot_id: String,
    ) -> Result<Vec<BotMcpToolGrant>, StoreError> {
        self.call(move |connection| {
            let mut stmt = connection.prepare("SELECT id,bot_id,server_id,tool_name,metadata_hash,granted_at_ms,revoked_at_ms FROM bot_mcp_tool_grants WHERE bot_id=?1 ORDER BY granted_at_ms DESC,id")?;
            stmt.query_map([bot_id], row_grant)?.collect::<Result<Vec<_>,_>>().map_err(Into::into)
        }).await
    }

    pub async fn has_active_bot_mcp_grant(
        &self,
        bot_id: String,
        server_id: String,
        tool_name: String,
        metadata_hash: String,
    ) -> Result<bool, StoreError> {
        validate_mcp_server_id(&server_id)?;
        validate_mcp_tool_name(&tool_name)?;
        self.call(move |connection| {
            active_grant(connection, &bot_id, &server_id, &tool_name, &metadata_hash)
                .map_err(Into::into)
        })
        .await
    }

    pub async fn grant_bot_mcp_tool(
        &self,
        bot_id: String,
        server_id: String,
        tool_name: String,
        metadata_hash: String,
        now_ms: i64,
    ) -> Result<BotMcpToolGrant, StoreError> {
        validate_mcp_server_id(&server_id)?;
        validate_mcp_tool_name(&tool_name)?;
        validate_hash(&metadata_hash)?;
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let bot_exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM bots WHERE id=?1 AND state<>'retired')", [&bot_id], |r| r.get(0))?;
            if !bot_exists { return Err(StoreError(BOT_NOT_FOUND.into())); }
            let current: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM mcp_tool_metadata WHERE server_id=?1 AND tool_name=?2 AND metadata_hash=?3 AND approved_at_ms IS NOT NULL AND disabled_at_ms IS NULL)", params![server_id,tool_name,metadata_hash], |r| r.get(0))?;
            if !current { return Err(StoreError(BOT_MCP_GRANT_INVALID.into())); }
            let id = Uuid::new_v4().to_string();
            tx.execute("INSERT INTO bot_mcp_tool_grants(id,bot_id,server_id,tool_name,metadata_hash,granted_at_ms,revoked_at_ms) VALUES(?1,?2,?3,?4,?5,?6,NULL) ON CONFLICT(bot_id,server_id,tool_name,metadata_hash) DO UPDATE SET granted_at_ms=excluded.granted_at_ms,revoked_at_ms=NULL", params![id,bot_id,server_id,tool_name,metadata_hash,now_ms])?;
            let grant = tx.query_row("SELECT id,bot_id,server_id,tool_name,metadata_hash,granted_at_ms,revoked_at_ms FROM bot_mcp_tool_grants WHERE bot_id=?1 AND server_id=?2 AND tool_name=?3 AND metadata_hash=?4", params![bot_id,server_id,tool_name,metadata_hash], row_grant)?;
            insert_audit(&tx, AuditInsert { bot_id: &bot_id, server_id: Some(&server_id), tool_name: &tool_name, arguments_hash: None, run_id: None, approval_id: None, decision: "allowed", reason: "owner_granted", now_ms })?;
            tx.commit()?;
            Ok(grant)
        }).await
    }

    pub async fn revoke_bot_mcp_grant(
        &self,
        bot_id: String,
        grant_id: String,
        now_ms: i64,
    ) -> Result<bool, StoreError> {
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let grant = tx.query_row("SELECT id,bot_id,server_id,tool_name,metadata_hash,granted_at_ms,revoked_at_ms FROM bot_mcp_tool_grants WHERE bot_id=?1 AND id=?2", params![bot_id,grant_id], row_grant).optional()?;
            let Some(grant) = grant else { return Ok(false); };
            if grant.revoked_at_ms.is_some() { return Ok(false); }
            tx.execute("UPDATE bot_mcp_tool_grants SET revoked_at_ms=?3 WHERE bot_id=?1 AND id=?2 AND revoked_at_ms IS NULL", params![bot_id,grant_id,now_ms])?;
            revoke_pending_tx(&tx,Some(&bot_id),Some(&grant.server_id),Some(&grant.tool_name),now_ms,"grant_revoked")?;
            insert_audit(&tx, AuditInsert { bot_id: &bot_id, server_id: Some(&grant.server_id), tool_name: &grant.tool_name, arguments_hash: None, run_id: None, approval_id: None, decision: "revoked", reason: "grant_revoked", now_ms })?;
            tx.commit()?;
            Ok(true)
        }).await
    }

    pub async fn request_bot_mcp_approval(
        &self,
        request: BotMcpApprovalRequest,
    ) -> Result<BotMcpApproval, StoreError> {
        let BotMcpApprovalRequest {
            bot_id,
            server_id,
            tool_name,
            metadata_hash,
            arguments_json,
            arguments_hash,
            run_id,
            now_ms,
            expires_at_ms,
        } = request;
        validate_mcp_server_id(&server_id)?;
        validate_mcp_tool_name(&tool_name)?;
        validate_hash(&metadata_hash)?;
        validate_hash(&arguments_hash)?;
        if arguments_json.len() > 64 * 1024
            || expires_at_ms <= now_ms
            || expires_at_ms - now_ms > BOT_MCP_APPROVAL_TTL_MS
        {
            return Err(StoreError(BOT_MCP_APPROVAL_INVALID.into()));
        }
        let actual_hash = format!("{:x}", Sha256::digest(arguments_json.as_bytes()));
        if actual_hash != arguments_hash
            || serde_json::from_str::<serde_json::Value>(&arguments_json).is_err()
        {
            return Err(StoreError(BOT_MCP_APPROVAL_INVALID.into()));
        }
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let allowed: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM bots b JOIN bot_capability_settings s ON s.bot_id=b.id JOIN bot_mcp_tool_grants g ON g.bot_id=b.id JOIN mcp_tool_metadata m ON m.server_id=g.server_id AND m.tool_name=g.tool_name WHERE b.id=?1 AND b.state<>'retired' AND s.capabilities_paused=0 AND g.server_id=?2 AND g.tool_name=?3 AND g.metadata_hash=?4 AND g.revoked_at_ms IS NULL AND m.metadata_hash=?4 AND m.approved_at_ms IS NOT NULL AND m.disabled_at_ms IS NULL)", params![bot_id,server_id,tool_name,metadata_hash], |r| r.get(0))?;
            if !allowed { return Err(StoreError(BOT_MCP_GRANT_INVALID.into())); }
            // Expire and scrub retained arguments in the same transaction before
            // enforcing the pending limit; maintenance is only a backstop.
            tx.execute("INSERT INTO bot_mcp_audit(bot_id,capability,server_id,tool_name,arguments_hash,run_id,approval_id,decision,reason,created_at_ms) SELECT bot_id,'mcp.invoke',server_id,tool_name,arguments_hash,requesting_run_id,id,'expired','approval_expired',?2 FROM bot_mcp_approvals WHERE bot_id=?1 AND status='pending' AND expires_at_ms<=?2",params![bot_id,now_ms])?;
            tx.execute("UPDATE bot_mcp_approvals SET status='expired',arguments_json=NULL,resolved_at_ms=?2 WHERE bot_id=?1 AND status='pending' AND expires_at_ms<=?2",params![bot_id,now_ms])?;
            let pending: i64 = tx.query_row("SELECT count(*) FROM bot_mcp_approvals WHERE bot_id=?1 AND status='pending' AND expires_at_ms>?2", params![bot_id,now_ms], |r| r.get(0))?;
            if pending >= BOT_MCP_APPROVAL_LIMIT { return Err(StoreError("This bot already has too many pending MCP approvals.".into())); }
            let id=Uuid::new_v4().to_string();
            tx.execute("INSERT INTO bot_mcp_approvals(id,bot_id,server_id,tool_name,metadata_hash,arguments_json,arguments_hash,requesting_run_id,status,created_at_ms,expires_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,'pending',?9,?10)", params![id,bot_id,server_id,tool_name,metadata_hash,arguments_json,arguments_hash,run_id,now_ms,expires_at_ms])?;
            insert_audit(&tx, AuditInsert { bot_id: &bot_id, server_id: Some(&server_id), tool_name: &tool_name, arguments_hash: Some(&arguments_hash), run_id: Some(&run_id), approval_id: Some(&id), decision: "denied", reason: "approval_required", now_ms })?;
            let approval=tx.query_row("SELECT id,bot_id,server_id,tool_name,metadata_hash,arguments_json,arguments_hash,requesting_run_id,status,created_at_ms,expires_at_ms FROM bot_mcp_approvals WHERE id=?1", [&id], row_approval)?;
            tx.commit()?;
            Ok(approval)
        }).await
    }

    pub async fn get_bot_mcp_approval(
        &self,
        bot_id: String,
        approval_id: String,
    ) -> Result<Option<BotMcpApproval>, StoreError> {
        self.call(move |connection| Ok(connection.query_row("SELECT id,bot_id,server_id,tool_name,metadata_hash,arguments_json,arguments_hash,requesting_run_id,status,created_at_ms,expires_at_ms FROM bot_mcp_approvals WHERE bot_id=?1 AND id=?2 AND status='pending'", params![bot_id,approval_id], row_approval).optional()?)).await
    }

    pub async fn list_bot_mcp_approvals(
        &self,
        bot_id: String,
        limit: i64,
    ) -> Result<Vec<BotMcpApproval>, StoreError> {
        self.call(move |connection| {
            let mut stmt=connection.prepare("SELECT id,bot_id,server_id,tool_name,metadata_hash,arguments_json,arguments_hash,requesting_run_id,status,created_at_ms,expires_at_ms FROM bot_mcp_approvals WHERE bot_id=?1 AND status='pending' ORDER BY created_at_ms,id LIMIT ?2")?;
            stmt.query_map(params![bot_id,limit.clamp(1,100)],row_approval)?.collect::<Result<Vec<_>,_>>().map_err(Into::into)
        }).await
    }

    pub async fn expire_bot_mcp_approvals(
        &self,
        bot_id: Option<String>,
        now_ms: i64,
    ) -> Result<u64, StoreError> {
        self.call(move |connection| {
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let count = if let Some(id)=bot_id.as_deref() {
                tx.execute("INSERT INTO bot_mcp_audit(bot_id,capability,server_id,tool_name,arguments_hash,run_id,approval_id,decision,reason,created_at_ms) SELECT bot_id,'mcp.invoke',server_id,tool_name,arguments_hash,requesting_run_id,id,'expired','approval_expired',?2 FROM bot_mcp_approvals WHERE bot_id=?1 AND status='pending' AND expires_at_ms<=?2",params![id,now_ms])?;
                tx.execute("UPDATE bot_mcp_approvals SET status='expired',arguments_json=NULL,resolved_at_ms=?2 WHERE bot_id=?1 AND status='pending' AND expires_at_ms<=?2",params![id,now_ms])?
            } else {
                tx.execute("INSERT INTO bot_mcp_audit(bot_id,capability,server_id,tool_name,arguments_hash,run_id,approval_id,decision,reason,created_at_ms) SELECT bot_id,'mcp.invoke',server_id,tool_name,arguments_hash,requesting_run_id,id,'expired','approval_expired',?1 FROM bot_mcp_approvals WHERE status='pending' AND expires_at_ms<=?1",[now_ms])?;
                tx.execute("UPDATE bot_mcp_approvals SET status='expired',arguments_json=NULL,resolved_at_ms=?1 WHERE status='pending' AND expires_at_ms<=?1",[now_ms])?
            };
            tx.commit()?;
            Ok(count as u64)
        }).await
    }

    pub async fn deny_bot_mcp_approval(
        &self,
        bot_id: String,
        approval_id: String,
        now_ms: i64,
    ) -> Result<bool, StoreError> {
        self.call(move |connection| {
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let row=tx.query_row("SELECT server_id,tool_name,arguments_hash,requesting_run_id,expires_at_ms FROM bot_mcp_approvals WHERE bot_id=?1 AND id=?2 AND status='pending'",params![bot_id,approval_id],|r| Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?,r.get::<_,i64>(4)?))).optional()?;
            let Some((server,tool,hash,run,expires))=row else { return Ok(false); };
            let decision=if expires<=now_ms {"expired"} else {"denied"};
            let reason=if expires<=now_ms {"approval_expired"} else {"owner_denied"};
            tx.execute("UPDATE bot_mcp_approvals SET status=?3,arguments_json=NULL,resolved_at_ms=?4 WHERE bot_id=?1 AND id=?2 AND status='pending'",params![bot_id,approval_id,decision,now_ms])?;
            insert_audit(&tx, AuditInsert { bot_id: &bot_id, server_id: Some(&server), tool_name: &tool, arguments_hash: Some(&hash), run_id: Some(&run), approval_id: Some(&approval_id), decision, reason, now_ms })?;
            tx.commit()?;
            Ok(true)
        }).await
    }

    /// Atomically consumes an unexpired, hash-matching approval, its live grant,
    /// the bot's unpaused capability state and the daily action allowance.
    pub async fn consume_bot_mcp_approval(
        &self,
        bot_id: String,
        approval_id: String,
        expected_hash: String,
        now_ms: i64,
        day_start_ms: i64,
        day_end_ms: i64,
    ) -> Result<BotMcpApproval, StoreError> {
        self.call(move |connection| {
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let raw=tx.query_row("SELECT id,bot_id,server_id,tool_name,metadata_hash,arguments_json,arguments_hash,requesting_run_id,status,created_at_ms,expires_at_ms FROM bot_mcp_approvals WHERE bot_id=?1 AND id=?2 AND status='pending'",params![bot_id,approval_id],raw_approval).optional()?;
            let Some(raw)=raw else { return Err(StoreError(BOT_MCP_APPROVAL_INVALID.into())); };
            if raw.expires_at_ms<=now_ms {
                tx.execute("UPDATE bot_mcp_approvals SET status='expired',arguments_json=NULL,resolved_at_ms=?3 WHERE bot_id=?1 AND id=?2 AND status='pending'",params![bot_id,approval_id,now_ms])?;
                insert_audit(&tx, AuditInsert { bot_id: &bot_id, server_id: Some(&raw.server_id), tool_name: &raw.tool_name, arguments_hash: Some(&raw.arguments_hash), run_id: Some(&raw.requesting_run_id), approval_id: Some(&approval_id), decision: "expired", reason: "approval_expired", now_ms })?;
                tx.commit()?;
                return Err(StoreError(BOT_MCP_APPROVAL_INVALID.into()));
            }
            let actual_hash=format!("{:x}",Sha256::digest(raw.arguments_json.as_bytes()));
            let live: bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM bots b JOIN bot_capability_settings s ON s.bot_id=b.id JOIN bot_mcp_tool_grants g ON g.bot_id=b.id JOIN mcp_tool_metadata m ON m.server_id=g.server_id AND m.tool_name=g.tool_name WHERE b.id=?1 AND b.state<>'retired' AND s.capabilities_paused=0 AND g.server_id=?2 AND g.tool_name=?3 AND g.metadata_hash=?4 AND g.revoked_at_ms IS NULL AND m.metadata_hash=?4 AND m.approved_at_ms IS NOT NULL AND m.disabled_at_ms IS NULL)",params![bot_id,raw.server_id,raw.tool_name,raw.metadata_hash],|r|r.get(0))?;
            if !live || raw.arguments_hash!=expected_hash || actual_hash!=expected_hash {
                tx.execute("UPDATE bot_mcp_approvals SET status='revoked',arguments_json=NULL,resolved_at_ms=?3 WHERE bot_id=?1 AND id=?2 AND status='pending'",params![bot_id,approval_id,now_ms])?;
                insert_audit(&tx, AuditInsert { bot_id: &bot_id, server_id: Some(&raw.server_id), tool_name: &raw.tool_name, arguments_hash: Some(&raw.arguments_hash), run_id: Some(&raw.requesting_run_id), approval_id: Some(&approval_id), decision: "revoked", reason: "grant_or_arguments_changed", now_ms })?;
                tx.commit()?;
                return Err(StoreError(BOT_MCP_APPROVAL_INVALID.into()));
            }
            let count:i64=tx.query_row("SELECT count(*) FROM bot_mcp_approvals WHERE bot_id=?1 AND status='consumed' AND consumed_at_ms>=?2 AND consumed_at_ms<?3",params![bot_id,day_start_ms,day_end_ms],|r|r.get(0))?;
            if count>=BOT_MCP_ACTIONS_PER_LOCAL_DAY { return Err(StoreError(BOT_MCP_ACTION_BUDGET.into())); }
            let args:serde_json::Value=serde_json::from_str(&raw.arguments_json).map_err(|error|StoreError(format!("Invalid pending bot MCP arguments: {error}")))?;
            let updated=tx.execute("UPDATE bot_mcp_approvals SET status='consumed',arguments_json=NULL,resolved_at_ms=?3,consumed_at_ms=?3 WHERE bot_id=?1 AND id=?2 AND status='pending' AND expires_at_ms>?3 AND arguments_hash=?4",params![bot_id,approval_id,now_ms,expected_hash])?;
            if updated!=1 { return Err(StoreError(BOT_MCP_APPROVAL_INVALID.into())); }
            insert_audit(&tx, AuditInsert { bot_id: &bot_id, server_id: Some(&raw.server_id), tool_name: &raw.tool_name, arguments_hash: Some(&raw.arguments_hash), run_id: Some(&raw.requesting_run_id), approval_id: Some(&approval_id), decision: "allowed", reason: "owner_approved", now_ms })?;
            tx.commit()?;
            Ok(BotMcpApproval{id:raw.id,bot_id:raw.bot_id,server_id:raw.server_id,tool_name:raw.tool_name,metadata_hash:raw.metadata_hash,arguments:args,arguments_hash:raw.arguments_hash,requesting_run_id:raw.requesting_run_id,status:"consumed".into(),created_at_ms:raw.created_at_ms,expires_at_ms:raw.expires_at_ms})
        }).await
    }

    pub async fn revoke_pending_bot_mcp_approvals(
        &self,
        bot_id: String,
        now_ms: i64,
        reason: String,
    ) -> Result<u64, StoreError> {
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let count = revoke_pending_tx(&tx, Some(&bot_id), None, None, now_ms, &reason)?;
            tx.commit()?;
            Ok(count)
        })
        .await
    }

    pub async fn revoke_all_pending_bot_mcp_approvals(
        &self,
        now_ms: i64,
        reason: String,
    ) -> Result<u64, StoreError> {
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let count = revoke_pending_tx(&tx, None, None, None, now_ms, &reason)?;
            tx.commit()?;
            Ok(count)
        })
        .await
    }

    pub async fn revoke_bot_mcp_tool(
        &self,
        server_id: String,
        tool_name: String,
        now_ms: i64,
        reason: String,
    ) -> Result<u64, StoreError> {
        validate_mcp_server_id(&server_id)?;
        validate_mcp_tool_name(&tool_name)?;
        self.call(move |connection| {
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute("INSERT INTO bot_mcp_audit(bot_id,capability,server_id,tool_name,arguments_hash,run_id,approval_id,decision,reason,created_at_ms) SELECT bot_id,'mcp.invoke',server_id,tool_name,NULL,NULL,NULL,'revoked',?3,?4 FROM bot_mcp_tool_grants WHERE server_id=?1 AND tool_name=?2 AND revoked_at_ms IS NULL",params![server_id,tool_name,reason,now_ms])?;
            let grants=tx.execute("UPDATE bot_mcp_tool_grants SET revoked_at_ms=?3 WHERE server_id=?1 AND tool_name=?2 AND revoked_at_ms IS NULL",params![server_id,tool_name,now_ms])?;
            let approvals=revoke_pending_tx(&tx,None,Some(&server_id),Some(&tool_name),now_ms,&reason)?;
            tx.commit()?;
            Ok(grants as u64 + approvals)
        }).await
    }

    /// Revoke one bot's grants and pending approvals for a tool without
    /// affecting other bots that share the same owner-approved MCP tool.
    pub async fn revoke_bot_mcp_tool_for_bot(
        &self,
        bot_id: String,
        server_id: String,
        tool_name: String,
        now_ms: i64,
        reason: String,
    ) -> Result<u64, StoreError> {
        validate_mcp_server_id(&server_id)?;
        validate_mcp_tool_name(&tool_name)?;
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute(
                "INSERT INTO bot_mcp_audit(bot_id,capability,server_id,tool_name,arguments_hash,run_id,approval_id,decision,reason,created_at_ms) SELECT bot_id,'mcp.invoke',server_id,tool_name,NULL,NULL,NULL,'revoked',?4,?5 FROM bot_mcp_tool_grants WHERE bot_id=?1 AND server_id=?2 AND tool_name=?3 AND revoked_at_ms IS NULL",
                params![bot_id, server_id, tool_name, reason, now_ms],
            )?;
            let grants = tx.execute(
                "UPDATE bot_mcp_tool_grants SET revoked_at_ms=?4 WHERE bot_id=?1 AND server_id=?2 AND tool_name=?3 AND revoked_at_ms IS NULL",
                params![bot_id, server_id, tool_name, now_ms],
            )?;
            let approvals = revoke_pending_tx(
                &tx,
                Some(&bot_id),
                Some(&server_id),
                Some(&tool_name),
                now_ms,
                &reason,
            )?;
            tx.commit()?;
            Ok(grants as u64 + approvals)
        })
        .await
    }

    /// Revoke grants and approvals tied to one obsolete metadata hash while
    /// preserving newer grants for the same server/tool across other bots.
    pub async fn revoke_bot_mcp_tool_hash(
        &self,
        server_id: String,
        tool_name: String,
        metadata_hash: String,
        now_ms: i64,
        reason: String,
    ) -> Result<u64, StoreError> {
        validate_mcp_server_id(&server_id)?;
        validate_mcp_tool_name(&tool_name)?;
        validate_hash(&metadata_hash)?;
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute(
                "INSERT INTO bot_mcp_audit(bot_id,capability,server_id,tool_name,arguments_hash,run_id,approval_id,decision,reason,created_at_ms) SELECT bot_id,'mcp.invoke',server_id,tool_name,NULL,NULL,NULL,'revoked',?4,?5 FROM bot_mcp_tool_grants WHERE server_id=?1 AND tool_name=?2 AND metadata_hash=?3 AND revoked_at_ms IS NULL",
                params![server_id, tool_name, metadata_hash, reason, now_ms],
            )?;
            let grants = tx.execute(
                "UPDATE bot_mcp_tool_grants SET revoked_at_ms=?4 WHERE server_id=?1 AND tool_name=?2 AND metadata_hash=?3 AND revoked_at_ms IS NULL",
                params![server_id, tool_name, metadata_hash, now_ms],
            )?;
            tx.execute(
                "INSERT INTO bot_mcp_audit(bot_id,capability,server_id,tool_name,arguments_hash,run_id,approval_id,decision,reason,created_at_ms) SELECT bot_id,'mcp.invoke',server_id,tool_name,arguments_hash,requesting_run_id,id,'revoked',?4,?5 FROM bot_mcp_approvals WHERE server_id=?1 AND tool_name=?2 AND metadata_hash=?3 AND status='pending'",
                params![server_id, tool_name, metadata_hash, reason, now_ms],
            )?;
            let approvals = tx.execute(
                "UPDATE bot_mcp_approvals SET status='revoked',arguments_json=NULL,resolved_at_ms=?4 WHERE server_id=?1 AND tool_name=?2 AND metadata_hash=?3 AND status='pending'",
                params![server_id, tool_name, metadata_hash, now_ms],
            )?;
            tx.commit()?;
            Ok(grants as u64 + approvals as u64)
        })
        .await
    }

    pub async fn revoke_bot_mcp_server(
        &self,
        server_id: String,
        now_ms: i64,
        reason: String,
    ) -> Result<u64, StoreError> {
        validate_mcp_server_id(&server_id)?;
        self.call(move |connection| {
            let tx=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute("INSERT INTO bot_mcp_audit(bot_id,capability,server_id,tool_name,arguments_hash,run_id,approval_id,decision,reason,created_at_ms) SELECT bot_id,'mcp.invoke',server_id,tool_name,NULL,NULL,NULL,'revoked',?2,?3 FROM bot_mcp_tool_grants WHERE server_id=?1 AND revoked_at_ms IS NULL",params![server_id,reason,now_ms])?;
            let grants=tx.execute("UPDATE bot_mcp_tool_grants SET revoked_at_ms=?2 WHERE server_id=?1 AND revoked_at_ms IS NULL",params![server_id,now_ms])?;
            tx.execute("INSERT INTO bot_mcp_audit(bot_id,capability,server_id,tool_name,arguments_hash,run_id,approval_id,decision,reason,created_at_ms) SELECT bot_id,'mcp.invoke',server_id,tool_name,arguments_hash,requesting_run_id,id,'revoked',?2,?3 FROM bot_mcp_approvals WHERE server_id=?1 AND status='pending'",params![server_id,reason,now_ms])?;
            let approvals=tx.execute("UPDATE bot_mcp_approvals SET status='revoked',arguments_json=NULL,resolved_at_ms=?2 WHERE server_id=?1 AND status='pending'",params![server_id,now_ms])?;
            tx.commit()?;
            Ok((grants+approvals) as u64)
        }).await
    }

    pub async fn revoke_pending_bot_mcp_tool(
        &self,
        server_id: String,
        tool_name: String,
        now_ms: i64,
        reason: String,
    ) -> Result<u64, StoreError> {
        validate_mcp_server_id(&server_id)?;
        validate_mcp_tool_name(&tool_name)?;
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let count = revoke_pending_tx(
                &tx,
                None,
                Some(&server_id),
                Some(&tool_name),
                now_ms,
                &reason,
            )?;
            tx.commit()?;
            Ok(count)
        })
        .await
    }

    pub async fn bot_mcp_action_count(
        &self,
        bot_id: String,
        day_start_ms: i64,
        day_end_ms: i64,
    ) -> Result<i64, StoreError> {
        self.call(move |connection| connection.query_row(
            "SELECT count(*) FROM bot_mcp_approvals WHERE bot_id=?1 AND status='consumed' AND consumed_at_ms>=?2 AND consumed_at_ms<?3",
            params![bot_id,day_start_ms,day_end_ms], |row| row.get(0)
        ).map_err(Into::into)).await
    }

    pub async fn list_bot_mcp_audit(
        &self,
        bot_id: String,
        limit: i64,
    ) -> Result<Vec<BotMcpAuditRecord>, StoreError> {
        self.call(move |connection| {
            let mut stmt=connection.prepare("SELECT id,bot_id,capability,server_id,tool_name,arguments_hash,run_id,approval_id,decision,reason,created_at_ms FROM bot_mcp_audit WHERE bot_id=?1 ORDER BY id DESC LIMIT ?2")?;
            stmt.query_map(params![bot_id,limit.clamp(1,200)],row_audit)?.collect::<Result<Vec<_>,_>>().map_err(Into::into)
        }).await
    }

    pub async fn record_bot_mcp_audit(
        &self,
        request: BotMcpAuditRequest,
    ) -> Result<(), StoreError> {
        let BotMcpAuditRequest {
            bot_id,
            server_id,
            tool_name,
            arguments_hash,
            run_id,
            decision,
            reason,
            now_ms,
        } = request;
        if !["allowed", "denied", "expired", "revoked"].contains(&decision.as_str()) {
            return Err(StoreError("Invalid bot MCP audit decision.".into()));
        }
        self.call(move |connection| {
            insert_audit(
                connection,
                AuditInsert {
                    bot_id: &bot_id,
                    server_id: server_id.as_deref(),
                    tool_name: &tool_name,
                    arguments_hash: arguments_hash.as_deref(),
                    run_id: run_id.as_deref(),
                    approval_id: None,
                    decision: &decision,
                    reason: &reason,
                    now_ms,
                },
            )?;
            Ok(())
        })
        .await
    }
}

fn policy_mcp_tool_parts(capability: &str) -> Option<(&str, &str)> {
    let value = capability.strip_prefix("mcp_tool:")?;
    let (server_id, tool_name) = value.split_once(':')?;
    (!server_id.is_empty() && !tool_name.is_empty()).then_some((server_id, tool_name))
}

fn validate_hash(value: &str) -> Result<(), StoreError> {
    if value.len() != 64 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(StoreError(BOT_MCP_APPROVAL_INVALID.into()));
    }
    Ok(())
}
fn active_grant(
    connection: &Connection,
    bot_id: &str,
    server_id: &str,
    tool_name: &str,
    metadata_hash: &str,
) -> rusqlite::Result<bool> {
    connection.query_row("SELECT EXISTS(SELECT 1 FROM bot_mcp_tool_grants g JOIN mcp_tool_metadata m ON m.server_id=g.server_id AND m.tool_name=g.tool_name JOIN bot_capability_settings s ON s.bot_id=g.bot_id WHERE g.bot_id=?1 AND g.server_id=?2 AND g.tool_name=?3 AND g.metadata_hash=?4 AND g.revoked_at_ms IS NULL AND s.capabilities_paused=0 AND m.metadata_hash=?4 AND m.approved_at_ms IS NOT NULL AND m.disabled_at_ms IS NULL)",params![bot_id,server_id,tool_name,metadata_hash],|r|r.get(0))
}
fn insert_audit(connection: &Connection, audit: AuditInsert<'_>) -> rusqlite::Result<()> {
    connection.execute("INSERT INTO bot_mcp_audit(bot_id,capability,server_id,tool_name,arguments_hash,run_id,approval_id,decision,reason,created_at_ms) VALUES(?1,'mcp.invoke',?2,?3,?4,?5,?6,?7,?8,?9)",params![audit.bot_id,audit.server_id,audit.tool_name,audit.arguments_hash,audit.run_id,audit.approval_id,audit.decision,audit.reason,audit.now_ms])?;
    Ok(())
}
fn revoke_pending_tx(
    tx: &Transaction<'_>,
    bot_id: Option<&str>,
    server_id: Option<&str>,
    tool_name: Option<&str>,
    now_ms: i64,
    reason: &str,
) -> rusqlite::Result<u64> {
    let (insert_sql, update_sql, count) = match (bot_id, server_id, tool_name) {
        (Some(bot), Some(server), Some(tool)) => {
            tx.execute("INSERT INTO bot_mcp_audit(bot_id,capability,server_id,tool_name,arguments_hash,run_id,approval_id,decision,reason,created_at_ms) SELECT bot_id,'mcp.invoke',server_id,tool_name,arguments_hash,requesting_run_id,id,'revoked',?4,?5 FROM bot_mcp_approvals WHERE bot_id=?1 AND server_id=?2 AND tool_name=?3 AND status='pending'",params![bot,server,tool,reason,now_ms])?;
            ("","",tx.execute("UPDATE bot_mcp_approvals SET status='revoked',arguments_json=NULL,resolved_at_ms=?4 WHERE bot_id=?1 AND server_id=?2 AND tool_name=?3 AND status='pending'",params![bot,server,tool,now_ms])? as u64)
        }
        (Some(bot), None, None) => {
            tx.execute("INSERT INTO bot_mcp_audit(bot_id,capability,server_id,tool_name,arguments_hash,run_id,approval_id,decision,reason,created_at_ms) SELECT bot_id,'mcp.invoke',server_id,tool_name,arguments_hash,requesting_run_id,id,'revoked',?2,?3 FROM bot_mcp_approvals WHERE bot_id=?1 AND status='pending'",params![bot,reason,now_ms])?;
            ("","",tx.execute("UPDATE bot_mcp_approvals SET status='revoked',arguments_json=NULL,resolved_at_ms=?2 WHERE bot_id=?1 AND status='pending'",params![bot,now_ms])? as u64)
        }
        (None, Some(server), Some(tool)) => {
            tx.execute("INSERT INTO bot_mcp_audit(bot_id,capability,server_id,tool_name,arguments_hash,run_id,approval_id,decision,reason,created_at_ms) SELECT bot_id,'mcp.invoke',server_id,tool_name,arguments_hash,requesting_run_id,id,'revoked',?3,?4 FROM bot_mcp_approvals WHERE server_id=?1 AND tool_name=?2 AND status='pending'",params![server,tool,reason,now_ms])?;
            ("","",tx.execute("UPDATE bot_mcp_approvals SET status='revoked',arguments_json=NULL,resolved_at_ms=?3 WHERE server_id=?1 AND tool_name=?2 AND status='pending'",params![server,tool,now_ms])? as u64)
        }
        (None, None, None) => {
            tx.execute("INSERT INTO bot_mcp_audit(bot_id,capability,server_id,tool_name,arguments_hash,run_id,approval_id,decision,reason,created_at_ms) SELECT bot_id,'mcp.invoke',server_id,tool_name,arguments_hash,requesting_run_id,id,'revoked',?1,?2 FROM bot_mcp_approvals WHERE status='pending'",params![reason,now_ms])?;
            ("","",tx.execute("UPDATE bot_mcp_approvals SET status='revoked',arguments_json=NULL,resolved_at_ms=?1 WHERE status='pending'",[now_ms])? as u64)
        }
        _ => return Ok(0),
    };
    let _ = (insert_sql, update_sql);
    Ok(count)
}
fn row_grant(row: &rusqlite::Row<'_>) -> rusqlite::Result<BotMcpToolGrant> {
    Ok(BotMcpToolGrant {
        id: row.get(0)?,
        bot_id: row.get(1)?,
        server_id: row.get(2)?,
        tool_name: row.get(3)?,
        metadata_hash: row.get(4)?,
        granted_at_ms: row.get(5)?,
        revoked_at_ms: row.get(6)?,
    })
}
struct RawApproval {
    id: String,
    bot_id: String,
    server_id: String,
    tool_name: String,
    metadata_hash: String,
    arguments_json: String,
    arguments_hash: String,
    requesting_run_id: String,
    status: String,
    created_at_ms: i64,
    expires_at_ms: i64,
}
fn raw_approval(row: &rusqlite::Row<'_>) -> rusqlite::Result<RawApproval> {
    Ok(RawApproval {
        id: row.get(0)?,
        bot_id: row.get(1)?,
        server_id: row.get(2)?,
        tool_name: row.get(3)?,
        metadata_hash: row.get(4)?,
        arguments_json: row.get(5)?,
        arguments_hash: row.get(6)?,
        requesting_run_id: row.get(7)?,
        status: row.get(8)?,
        created_at_ms: row.get(9)?,
        expires_at_ms: row.get(10)?,
    })
}
fn row_approval(row: &rusqlite::Row<'_>) -> rusqlite::Result<BotMcpApproval> {
    let raw = raw_approval(row)?;
    let arguments = serde_json::from_str(&raw.arguments_json).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(5, Type::Text, Box::new(error))
    })?;
    Ok(BotMcpApproval {
        id: raw.id,
        bot_id: raw.bot_id,
        server_id: raw.server_id,
        tool_name: raw.tool_name,
        metadata_hash: raw.metadata_hash,
        arguments,
        arguments_hash: raw.arguments_hash,
        requesting_run_id: raw.requesting_run_id,
        status: raw.status,
        created_at_ms: raw.created_at_ms,
        expires_at_ms: raw.expires_at_ms,
    })
}
fn row_audit(row: &rusqlite::Row<'_>) -> rusqlite::Result<BotMcpAuditRecord> {
    Ok(BotMcpAuditRecord {
        id: row.get(0)?,
        bot_id: row.get(1)?,
        capability: row.get(2)?,
        server_id: row.get(3)?,
        tool_name: row.get(4)?,
        arguments_hash: row.get(5)?,
        run_id: row.get(6)?,
        approval_id: row.get(7)?,
        decision: row.get(8)?,
        reason: row.get(9)?,
        created_at_ms: row.get(10)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    async fn create_capability_policy_table(store: &Store) {
        store.call(|connection| {
            connection.execute_batch("CREATE TABLE IF NOT EXISTS bot_capability_policy (bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE, capability TEXT NOT NULL, mode TEXT NOT NULL CHECK(mode IN ('allow','ask','block')), updated_at_ms INTEGER NOT NULL, UNIQUE(bot_id,capability)); CREATE INDEX IF NOT EXISTS bot_capability_policy_bot_id ON bot_capability_policy(bot_id);")?;
            Ok(())
        }).await.unwrap();
    }

    #[tokio::test]
    async fn capability_policy_absent_rows_keep_legacy_defaults_for_existing_bots() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(directory.path().join("store.sqlite3"))
            .await
            .unwrap();
        let bot_id = store
            .create_bot(Some("Legacy bot".into()))
            .await
            .unwrap()
            .id;
        create_capability_policy_table(&store).await;
        assert_eq!(
            store
                .get_bot_capability_policy_mode(bot_id.clone(), "mcp.invoke".into(), true)
                .await
                .unwrap(),
            "ask"
        );
        assert_eq!(
            store
                .get_bot_capability_policy_mode(bot_id.clone(), "mcp.invoke".into(), false)
                .await
                .unwrap(),
            "block"
        );
        for mode in ["allow", "ask", "block"] {
            store
                .set_bot_capability_policy_mode(
                    bot_id.clone(),
                    "mcp.invoke".into(),
                    mode.into(),
                    10,
                )
                .await
                .unwrap();
            assert_eq!(
                store
                    .get_bot_capability_policy_mode(bot_id.clone(), "mcp.invoke".into(), false)
                    .await
                    .unwrap(),
                "block"
            );
        }
    }

    #[tokio::test]
    async fn capability_policy_round_trip_and_block_invalidate_pending_approval() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(directory.path().join("store.sqlite3"))
            .await
            .unwrap();
        let bot_id = store
            .create_bot(Some("Policy bot".into()))
            .await
            .unwrap()
            .id;
        create_capability_policy_table(&store).await;
        let metadata_hash = "d".repeat(64);
        store
            .observe_mcp_tool("server".into(), "write".into(), metadata_hash.clone(), 1)
            .await
            .unwrap();
        assert!(
            store
                .approve_mcp_tool("server".into(), "write".into(), metadata_hash.clone(), 2)
                .await
                .unwrap()
        );
        store
            .grant_bot_mcp_tool(
                bot_id.clone(),
                "server".into(),
                "write".into(),
                metadata_hash.clone(),
                3,
            )
            .await
            .unwrap();
        let arguments_json = r#"{"secret":"never put arguments in audit"}"#.to_owned();
        let arguments_hash = format!("{:x}", Sha256::digest(arguments_json.as_bytes()));
        store
            .request_bot_mcp_approval(BotMcpApprovalRequest {
                bot_id: bot_id.clone(),
                server_id: "server".into(),
                tool_name: "write".into(),
                metadata_hash,
                arguments_json,
                arguments_hash: arguments_hash.clone(),
                run_id: "run-pending".into(),
                now_ms: 10,
                expires_at_ms: 10_000,
            })
            .await
            .unwrap();
        store
            .set_bot_capability_policy_mode(
                bot_id.clone(),
                "mcp_tool:server:write".into(),
                "allow".into(),
                11,
            )
            .await
            .unwrap();
        assert_eq!(
            store
                .get_bot_capability_policy_mode(
                    bot_id.clone(),
                    "mcp_tool:server:write".into(),
                    true
                )
                .await
                .unwrap(),
            "allow"
        );
        assert_eq!(
            store
                .list_bot_capability_policy(bot_id.clone())
                .await
                .unwrap(),
            vec![("mcp_tool:server:write".into(), "allow".into(), 11)]
        );
        store
            .set_bot_capability_policy_mode(
                bot_id.clone(),
                "mcp_tool:server:write".into(),
                "block".into(),
                12,
            )
            .await
            .unwrap();
        assert!(
            store
                .list_bot_mcp_approvals(bot_id.clone(), 10)
                .await
                .unwrap()
                .is_empty()
        );
        let audit = store.list_bot_mcp_audit(bot_id, 20).await.unwrap();
        assert!(audit.iter().any(|row| row.decision == "revoked"
            && row.run_id.as_deref() == Some("run-pending")
            && row.arguments_hash.as_deref() == Some(arguments_hash.as_str())));
        assert!(
            !serde_json::to_string(&audit)
                .unwrap()
                .contains("never put arguments in audit")
        );
    }

    #[tokio::test]
    async fn capability_policy_audit_failure_rolls_back_mode_and_approval_invalidation() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(directory.path().join("store.sqlite3"))
            .await
            .unwrap();
        let bot_id = store
            .create_bot(Some("Atomic policy bot".into()))
            .await
            .unwrap()
            .id;
        create_capability_policy_table(&store).await;
        let metadata_hash = "e".repeat(64);
        store
            .observe_mcp_tool("server".into(), "write".into(), metadata_hash.clone(), 1)
            .await
            .unwrap();
        assert!(
            store
                .approve_mcp_tool("server".into(), "write".into(), metadata_hash.clone(), 2)
                .await
                .unwrap()
        );
        store
            .grant_bot_mcp_tool(
                bot_id.clone(),
                "server".into(),
                "write".into(),
                metadata_hash.clone(),
                3,
            )
            .await
            .unwrap();
        let arguments_json = "{}".to_owned();
        let arguments_hash = format!("{:x}", Sha256::digest(arguments_json.as_bytes()));
        store
            .request_bot_mcp_approval(BotMcpApprovalRequest {
                bot_id: bot_id.clone(),
                server_id: "server".into(),
                tool_name: "write".into(),
                metadata_hash,
                arguments_json,
                arguments_hash,
                run_id: "run-atomic".into(),
                now_ms: 10,
                expires_at_ms: 10_000,
            })
            .await
            .unwrap();
        store.call(|connection| {
            connection.execute_batch("CREATE TRIGGER reject_policy_audit BEFORE INSERT ON bot_mcp_audit WHEN NEW.reason LIKE 'policy_changed;%' BEGIN SELECT RAISE(ABORT, 'injected policy audit failure'); END;")?;
            Ok(())
        }).await.unwrap();
        assert!(
            store
                .set_bot_capability_policy_mode(
                    bot_id.clone(),
                    "mcp_tool:server:write".into(),
                    "block".into(),
                    11
                )
                .await
                .is_err()
        );
        assert_eq!(
            store
                .get_bot_capability_policy_mode(
                    bot_id.clone(),
                    "mcp_tool:server:write".into(),
                    true
                )
                .await
                .unwrap(),
            "ask"
        );
        assert_eq!(
            store
                .list_bot_mcp_approvals(bot_id, 10)
                .await
                .unwrap()
                .len(),
            1
        );
    }

    #[tokio::test]
    async fn capability_policy_audit_records_changes_denials_skips_and_only_argument_hashes() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(directory.path().join("store.sqlite3"))
            .await
            .unwrap();
        let bot_id = store
            .create_bot(Some("Policy audit bot".into()))
            .await
            .unwrap()
            .id;
        create_capability_policy_table(&store).await;
        store
            .set_bot_capability_policy_mode(
                bot_id.clone(),
                "mcp_tool:server:write".into(),
                "allow".into(),
                1,
            )
            .await
            .unwrap();
        let raw_arguments = "private-argument-value";
        let argument_hash = format!("{:x}", Sha256::digest(raw_arguments.as_bytes()));
        for (decision, reason, run_id, mode) in [
            ("denied", "capability_blocked", "run-blocked", "block"),
            ("allowed", "approval_card_skipped", "run-skipped", "allow"),
        ] {
            store
                .record_bot_capability_policy_audit(
                    BotMcpAuditRequest {
                        bot_id: bot_id.clone(),
                        server_id: Some("server".into()),
                        tool_name: "write".into(),
                        arguments_hash: Some(argument_hash.clone()),
                        run_id: Some(run_id.into()),
                        decision: decision.into(),
                        reason: reason.into(),
                        now_ms: 2,
                    },
                    "mcp_tool:server:write".into(),
                    mode.into(),
                )
                .await
                .unwrap();
        }
        let audit = store.list_bot_mcp_audit(bot_id.clone(), 20).await.unwrap();
        assert!(
            audit
                .iter()
                .any(|row| row.reason.contains("policy_changed")
                    && row.reason.contains("mode=allow"))
        );
        for row in audit.iter().filter(|row| row.run_id.is_some()) {
            assert_eq!(row.bot_id, bot_id);
            assert_eq!(row.capability, "mcp.invoke");
            assert!(
                row.reason
                    .contains("policy_capability=mcp_tool:server:write")
            );
            assert!(row.reason.contains("mode="));
            assert_eq!(row.arguments_hash.as_deref(), Some(argument_hash.as_str()));
        }
        assert!(audit.iter().any(|row| row.run_id.as_deref() == Some("run-blocked") && row.decision == "denied"));
        assert!(
            audit.iter().any(
                |row| row.run_id.as_deref() == Some("run-skipped") && row.decision == "allowed"
            )
        );
        assert!(
            !serde_json::to_string(&audit)
                .unwrap()
                .contains(raw_arguments)
        );
    }

    #[tokio::test]
    async fn expired_approvals_are_scrubbed_before_pending_limit() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(directory.path().join("store.sqlite3"))
            .await
            .unwrap();
        let bot = store
            .create_bot(Some("MCP expiry test".into()))
            .await
            .unwrap();
        let bot_id = bot.id;
        let metadata_hash = "a".repeat(64);

        store
            .observe_mcp_tool("server".into(), "write".into(), metadata_hash.clone(), 1)
            .await
            .unwrap();
        assert!(
            store
                .approve_mcp_tool("server".into(), "write".into(), metadata_hash.clone(), 2)
                .await
                .unwrap()
        );
        store
            .grant_bot_mcp_tool(
                bot_id.clone(),
                "server".into(),
                "write".into(),
                metadata_hash.clone(),
                3,
            )
            .await
            .unwrap();

        let arguments_json = r#"{"secret":"audit must not contain this"}"#.to_owned();
        let arguments_hash = format!("{:x}", Sha256::digest(arguments_json.as_bytes()));
        for index in 0..BOT_MCP_APPROVAL_LIMIT {
            let now = 1_000 + index;
            store
                .request_bot_mcp_approval(BotMcpApprovalRequest {
                    bot_id: bot_id.clone(),
                    server_id: "server".into(),
                    tool_name: "write".into(),
                    metadata_hash: metadata_hash.clone(),
                    arguments_json: arguments_json.clone(),
                    arguments_hash: arguments_hash.clone(),
                    run_id: format!("run-{index}"),
                    now_ms: now,
                    expires_at_ms: 2_000,
                })
                .await
                .unwrap();
        }

        let now = 2_001;
        store
            .request_bot_mcp_approval(BotMcpApprovalRequest {
                bot_id: bot_id.clone(),
                server_id: "server".into(),
                tool_name: "write".into(),
                metadata_hash,
                arguments_json,
                arguments_hash,
                run_id: "new-run".into(),
                now_ms: now,
                expires_at_ms: now + BOT_MCP_APPROVAL_TTL_MS,
            })
            .await
            .unwrap();
        let approvals = store
            .list_bot_mcp_approvals(bot_id.clone(), 100)
            .await
            .unwrap();
        assert_eq!(approvals.len(), 1);
        let audit = store.list_bot_mcp_audit(bot_id, 100).await.unwrap();
        assert_eq!(
            audit.iter().filter(|row| row.decision == "expired").count(),
            20
        );
        assert!(
            !serde_json::to_string(&audit)
                .unwrap()
                .contains("audit must not contain this")
        );
    }

    #[tokio::test]
    async fn revoking_one_bots_tool_does_not_revoke_another_bots_grant() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(directory.path().join("store.sqlite3"))
            .await
            .unwrap();
        let first_bot = store
            .create_bot(Some("First MCP bot".into()))
            .await
            .unwrap()
            .id;
        let second_bot = store
            .create_bot(Some("Second MCP bot".into()))
            .await
            .unwrap()
            .id;
        let metadata_hash = "c".repeat(64);
        store
            .observe_mcp_tool("server".into(), "write".into(), metadata_hash.clone(), 1)
            .await
            .unwrap();
        assert!(
            store
                .approve_mcp_tool("server".into(), "write".into(), metadata_hash.clone(), 2)
                .await
                .unwrap()
        );

        let arguments_json = "{}".to_owned();
        let arguments_hash = format!("{:x}", Sha256::digest(arguments_json.as_bytes()));
        for bot_id in [&first_bot, &second_bot] {
            store
                .grant_bot_mcp_tool(
                    bot_id.clone(),
                    "server".into(),
                    "write".into(),
                    metadata_hash.clone(),
                    3,
                )
                .await
                .unwrap();
            store
                .request_bot_mcp_approval(BotMcpApprovalRequest {
                    bot_id: bot_id.clone(),
                    server_id: "server".into(),
                    tool_name: "write".into(),
                    metadata_hash: metadata_hash.clone(),
                    arguments_json: arguments_json.clone(),
                    arguments_hash: arguments_hash.clone(),
                    run_id: format!("run-{bot_id}"),
                    now_ms: 4,
                    expires_at_ms: 4 + BOT_MCP_APPROVAL_TTL_MS,
                })
                .await
                .unwrap();
        }

        store
            .revoke_bot_mcp_tool_for_bot(
                first_bot.clone(),
                "server".into(),
                "write".into(),
                5,
                "grant_revoked".into(),
            )
            .await
            .unwrap();

        assert!(
            !store
                .has_active_bot_mcp_grant(
                    first_bot.clone(),
                    "server".into(),
                    "write".into(),
                    metadata_hash.clone(),
                )
                .await
                .unwrap()
        );
        assert!(
            store
                .has_active_bot_mcp_grant(
                    second_bot.clone(),
                    "server".into(),
                    "write".into(),
                    metadata_hash,
                )
                .await
                .unwrap()
        );
        assert!(
            store
                .list_bot_mcp_approvals(first_bot, 10)
                .await
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            store
                .list_bot_mcp_approvals(second_bot, 10)
                .await
                .unwrap()
                .len(),
            1
        );
    }
}
