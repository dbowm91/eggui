use super::{
    Account, AuditEntry, ControlError, Role, Session, SqliteControl, default_data_root,
    insert_account_row,
};
use rusqlite::OptionalExtension;
use std::path::Path;
use uuid::Uuid;

const PERMISSIONS: &[&str] = &[
    "server.read",
    "server.manage",
    "accounts.read",
    "accounts.write",
    "roles.read",
    "roles.write",
    "sessions.read",
    "sessions.revoke",
    "audit.read",
    "providers.global.read",
    "providers.global.write",
    "providers.global.use",
    "chat.use",
    "memory.use",
    "bots.use",
    "agents.use",
    "coding.use",
    "space.use",
    "library.use",
    "schedules.use",
    "mcp.use",
    "tools.configure",
];

fn validate_role(name: &str, permissions: &[String]) -> Result<(), ControlError> {
    if name.trim().is_empty() || name.trim().len() > 64 {
        return Err(ControlError("invalid_role_name".into()));
    }
    if permissions
        .iter()
        .any(|permission| !PERMISSIONS.contains(&permission.as_str()))
    {
        return Err(ControlError("unknown_permission".into()));
    }
    let mut seen = std::collections::HashSet::new();
    if permissions
        .iter()
        .any(|permission| !seen.insert(permission))
    {
        return Err(ControlError("duplicate_permission".into()));
    }
    Ok(())
}

pub(super) fn audit(c: &rusqlite::Connection, e: &AuditEntry) -> Result<(), ControlError> {
    c.execute("INSERT INTO audit_log(id,actor_account_id,action,target,result,detail_json,source_addr,created_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)", rusqlite::params![e.id,e.actor_account_id,e.action,e.target,e.result,e.detail_json,e.source_addr,e.created_at_ms])?;
    Ok(())
}

impl SqliteControl {
    pub async fn list_roles(&self) -> Result<Vec<Role>, ControlError> {
        self.call(|c| {
            let mut s=c.prepare("SELECT r.id,r.name,r.builtin,r.permissions_json,r.created_at_ms,r.updated_at_ms,COUNT(a.id) FROM roles r LEFT JOIN accounts a ON a.role_id=r.id GROUP BY r.id ORDER BY r.builtin DESC,r.name")?;
            let rows=s.query_map([],|r| { let json:String=r.get(3)?; let permissions=serde_json::from_str(&json).map_err(|_|rusqlite::Error::InvalidQuery)?; Ok(Role{id:r.get(0)?,name:r.get(1)?,builtin:r.get::<_,i64>(2)?!=0,permissions,created_at_ms:r.get(4)?,updated_at_ms:r.get(5)?,member_count:r.get(6)?}) })?;
            rows.collect::<Result<Vec<_>,_>>().map_err(ControlError::from)
        }).await
    }

    pub async fn create_role(
        &self,
        role: Role,
        actor: Option<&str>,
        source: Option<&str>,
    ) -> Result<(), ControlError> {
        validate_role(&role.name, &role.permissions)?;
        let actor = actor.map(str::to_owned);
        let source = source.map(str::to_owned);
        self.call(move|c| { let tx=c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            tx.execute("INSERT INTO roles(id,name,builtin,permissions_json,created_at_ms,updated_at_ms) VALUES(?1,?2,0,?3,?4,?5)",rusqlite::params![role.id,role.name,serde_json::to_string(&role.permissions).map_err(|e|ControlError(e.to_string()))?,role.created_at_ms,role.updated_at_ms])?;
            crate::bump_session_epoch_in(&tx)?;
            audit(&tx,&AuditEntry{id:Uuid::new_v4().to_string(),actor_account_id:actor,action:"role.create".into(),target:Some(role.id),result:"success".into(),detail_json:Some("{}".into()),source_addr:source,created_at_ms:role.created_at_ms})?; tx.commit()?; Ok(()) }).await
    }

    // The role write carries its own audit context, so the argument list
    // is longer than the lint's default bound.
    #[allow(clippy::too_many_arguments)]
    pub async fn update_role(
        &self,
        id: &str,
        name: &str,
        permissions: Vec<String>,
        expected_updated_at_ms: i64,
        now: i64,
        actor: Option<&str>,
        source: Option<&str>,
    ) -> Result<(), ControlError> {
        validate_role(name, &permissions)?;
        let id = id.to_owned();
        let name = name.to_owned();
        let actor = actor.map(str::to_owned);
        let source = source.map(str::to_owned);
        self.call(move|c|{let tx=c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?; let row:Option<(i64,i64,String)>=tx.query_row("SELECT builtin,updated_at_ms,name FROM roles WHERE id=?1",[&id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?;
            let Some((builtin,updated,old_name))=row else{return Err(ControlError("role_not_found".into()));}; if builtin!=0{return Err(ControlError("builtin_role_immutable".into()));}
            if updated!=expected_updated_at_ms{return Err(ControlError("conflict".into()));}
            tx.execute("UPDATE roles SET name=?2,permissions_json=?3,updated_at_ms=?4 WHERE id=?1 AND updated_at_ms=?5",rusqlite::params![id,name,serde_json::to_string(&permissions).map_err(|e|ControlError(e.to_string()))?,now,expected_updated_at_ms])?;
            crate::bump_session_epoch_in(&tx)?;
            audit(&tx,&AuditEntry{id:Uuid::new_v4().to_string(),actor_account_id:actor,action:"role.update".into(),target:Some(id),result:"success".into(),detail_json:Some(serde_json::json!({"previous_name":old_name}).to_string()),source_addr:source,created_at_ms:now})?;tx.commit()?;Ok(())}).await
    }

    pub async fn delete_role(
        &self,
        id: &str,
        actor: Option<&str>,
        source: Option<&str>,
        now: i64,
    ) -> Result<(), ControlError> {
        let id = id.to_owned();
        let actor = actor.map(str::to_owned);
        let source = source.map(str::to_owned);
        self.call(move|c|{let tx=c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;let row:Option<(i64,i64)>=tx.query_row("SELECT builtin,(SELECT COUNT(*) FROM accounts WHERE role_id=roles.id) FROM roles WHERE id=?1",[&id],|r|Ok((r.get(0)?,r.get(1)?))).optional()?;let Some((builtin,members))=row else{return Err(ControlError("role_not_found".into()));};if builtin!=0{return Err(ControlError("builtin_role_immutable".into()));}
            if members>0{return Err(ControlError("role_has_members".into()));}tx.execute("DELETE FROM roles WHERE id=?1",[&id])?;crate::bump_session_epoch_in(&tx)?;audit(&tx,&AuditEntry{id:Uuid::new_v4().to_string(),actor_account_id:actor,action:"role.delete".into(),target:Some(id),result:"success".into(),detail_json:Some("{}".into()),source_addr:source,created_at_ms:now})?;tx.commit()?;Ok(())}).await
    }

    pub async fn permissions_for_account(
        &self,
        account_id: &str,
    ) -> Result<Vec<String>, ControlError> {
        let id = account_id.to_owned();
        self.call(move|c|{let raw:String=c.query_row("SELECT r.permissions_json FROM accounts a JOIN roles r ON r.id=a.role_id WHERE a.id=?1",[id],|r|r.get(0))?;serde_json::from_str(&raw).map_err(|e|ControlError(format!("Invalid stored permissions: {e}")))}).await
    }

    pub async fn append_audit(&self, entry: AuditEntry) -> Result<(), ControlError> {
        self.call(move |c| audit(c, &entry)).await
    }

    pub async fn list_audit(
        &self,
        action: Option<String>,
        actor: Option<String>,
        since: Option<i64>,
        limit: usize,
    ) -> Result<Vec<AuditEntry>, ControlError> {
        self.call(move|c|{let mut s=c.prepare("SELECT id,actor_account_id,action,target,result,detail_json,source_addr,created_at_ms FROM audit_log WHERE (?1 IS NULL OR action=?1) AND (?2 IS NULL OR actor_account_id=?2) AND (?3 IS NULL OR created_at_ms>=?3) ORDER BY created_at_ms DESC,id DESC LIMIT ?4")?;let rows=s.query_map(rusqlite::params![action,actor,since,limit.min(500) as i64],|r|Ok(AuditEntry{id:r.get(0)?,actor_account_id:r.get(1)?,action:r.get(2)?,target:r.get(3)?,result:r.get(4)?,detail_json:r.get(5)?,source_addr:r.get(6)?,created_at_ms:r.get(7)?}))?;rows.collect::<Result<Vec<_>,_>>().map_err(ControlError::from)}).await
    }

    pub async fn list_live_sessions(&self) -> Result<Vec<Session>, ControlError> {
        self.call(|c|{let mut s=c.prepare("SELECT id,account_id,token_hash,created_at_ms,last_seen_at_ms,expires_at_ms,revoked_at_ms,user_agent,source_addr FROM sessions WHERE revoked_at_ms IS NULL ORDER BY created_at_ms DESC")?;let rows=s.query_map([],super::session_from_row)?;rows.collect::<Result<Vec<_>,_>>().map_err(ControlError::from)}).await
    }

    pub async fn insert_account_audited(
        &self,
        account: &Account,
        actor: Option<&str>,
        source: Option<&str>,
    ) -> Result<(), ControlError> {
        let account = account.clone();
        let root = if account.data_root.is_empty() {
            default_data_root(
                self.path()
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .unwrap_or_else(|| Path::new(".")),
                &account.id,
            )
        } else {
            account.data_root.clone()
        };
        let actor = actor.map(str::to_owned);
        let source = source.map(str::to_owned);
        self.call(move |c| {
            let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            insert_account_row(&tx, &account, &root)?;
            audit(
                &tx,
                &AuditEntry {
                    id: Uuid::new_v4().to_string(),
                    actor_account_id: actor,
                    action: "account.create".into(),
                    target: Some(account.id),
                    result: "success".into(),
                    detail_json: Some("{}".into()),
                    source_addr: source,
                    created_at_ms: account.created_at_ms,
                },
            )?;
            tx.commit()?;
            Ok(())
        })
        .await
    }

    pub async fn update_account_audited(
        &self,
        id: &str,
        role: Option<&str>,
        state: Option<&str>,
        actor: Option<&str>,
        source: Option<&str>,
        now: i64,
    ) -> Result<(), ControlError> {
        let id = id.to_owned();
        let role = role.map(str::to_owned);
        let state = state.map(str::to_owned);
        let actor = actor.map(str::to_owned);
        let source = source.map(str::to_owned);
        self.call(move|c|{let tx=c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;let current:Option<(String,String)>=tx.query_row("SELECT r.name,a.state FROM accounts a JOIN roles r ON r.id=a.role_id WHERE a.id=?1",[&id],|r|Ok((r.get(0)?,r.get(1)?))).optional()?;let Some((old_role,old_state))=current else{return Err(ControlError("account_not_found".into()));};let target_role=role.clone().unwrap_or(old_role.clone());let target_state=state.clone().unwrap_or(old_state.clone());if old_role=="admin"&&old_state=="active"&&(target_role!="admin"||target_state!="active"){let count:i64=tx.query_row("SELECT COUNT(*) FROM accounts a JOIN roles r ON r.id=a.role_id WHERE r.name='admin' AND a.state='active' AND a.disabled_at_ms IS NULL",[],|r|r.get(0))?;if count<=1{return Err(ControlError("last_admin".into()));}}
            if let Some(ref name)=role{let exists:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM roles WHERE name=?1)",[name],|r|r.get(0))?;if !exists{return Err(ControlError("role_not_found".into()));}}tx.execute("UPDATE accounts SET role_id=COALESCE((SELECT id FROM roles WHERE name=?2),role_id),state=COALESCE(?3,state),updated_at_ms=?4,disabled_at_ms=CASE WHEN COALESCE(?3,state)='disabled' THEN ?4 ELSE NULL END WHERE id=?1",rusqlite::params![id,role,state,now])?;crate::bump_session_epoch_in(&tx)?;let action=if target_state!=old_state{if target_state=="disabled"{"account.disable"}else{"account.enable"}}else{"account.update"};audit(&tx,&AuditEntry{id:Uuid::new_v4().to_string(),actor_account_id:actor,action:action.into(),target:Some(id),result:"success".into(),detail_json:Some(serde_json::json!({"role_changed":target_role!=old_role,"state_changed":target_state!=old_state}).to_string()),source_addr:source,created_at_ms:now})?;tx.commit()?;Ok(())}).await
    }

    pub async fn reset_password_audited(
        &self,
        id: &str,
        hash: &str,
        actor: Option<&str>,
        source: Option<&str>,
        now: i64,
    ) -> Result<u64, ControlError> {
        let id = id.to_owned();
        let hash = hash.to_owned();
        let actor = actor.map(str::to_owned);
        let source = source.map(str::to_owned);
        self.call(move|c|{let tx=c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;let changed=tx.execute("UPDATE accounts SET password_hash=?2,must_change_password=1,updated_at_ms=?3 WHERE id=?1",rusqlite::params![id,hash,now])?;if changed==0{return Err(ControlError("account_not_found".into()));}let n=tx.execute("UPDATE sessions SET revoked_at_ms=?2 WHERE account_id=?1 AND revoked_at_ms IS NULL",rusqlite::params![id,now])?;crate::bump_session_epoch_in(&tx)?;audit(&tx,&AuditEntry{id:Uuid::new_v4().to_string(),actor_account_id:actor,action:"password.reset".into(),target:Some(id),result:"success".into(),detail_json:Some(serde_json::json!({"sessions_revoked":n}).to_string()),source_addr:source,created_at_ms:now})?;tx.commit()?;Ok(n as u64)}).await
    }

    pub async fn change_password_audited(
        &self,
        id: &str,
        hash: &str,
        actor: Option<&str>,
        source: Option<&str>,
        now: i64,
    ) -> Result<(), ControlError> {
        let id = id.to_owned();
        let hash = hash.to_owned();
        let actor = actor.map(str::to_owned);
        let source = source.map(str::to_owned);
        self.call(move|c|{let tx=c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;tx.execute("UPDATE accounts SET password_hash=?2,must_change_password=0,updated_at_ms=?3 WHERE id=?1",rusqlite::params![id,hash,now])?;tx.execute("UPDATE sessions SET revoked_at_ms=?2 WHERE account_id=?1 AND revoked_at_ms IS NULL",rusqlite::params![id,now])?; crate::bump_session_epoch_in(&tx)?;audit(&tx,&AuditEntry{id:Uuid::new_v4().to_string(),actor_account_id:actor,action:"password.change".into(),target:Some(id),result:"success".into(),detail_json:Some("{}".into()),source_addr:source,created_at_ms:now})?;tx.commit()?;Ok(())}).await
    }

    pub async fn set_server_setting_audited(
        &self,
        key: &str,
        value: &str,
        actor: Option<&str>,
        source: Option<&str>,
        now: i64,
    ) -> Result<(), ControlError> {
        let key = key.to_owned();
        let value = value.to_owned();
        let actor = actor.map(str::to_owned);
        let source = source.map(str::to_owned);
        self.call(move|c|{let tx=c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;tx.execute("INSERT INTO server_settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",rusqlite::params![key,value])?;audit(&tx,&AuditEntry{id:Uuid::new_v4().to_string(),actor_account_id:actor,action:"server.settings.write".into(),target:Some(key),result:"success".into(),detail_json:Some("{}".into()),source_addr:source,created_at_ms:now})?;tx.commit()?;Ok(())}).await
    }

    pub async fn set_server_settings_audited(
        &self,
        settings: &[(String, String)],
        actor: Option<&str>,
        source: Option<&str>,
        now: i64,
    ) -> Result<(), ControlError> {
        let settings = settings.to_vec();
        let actor = actor.map(str::to_owned);
        let source = source.map(str::to_owned);
        self.call(move |c| {
            let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            for (key, value) in &settings {
                tx.execute(
                    "INSERT INTO server_settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                    rusqlite::params![key, value],
                )?;
                audit(
                    &tx,
                    &AuditEntry {
                        id: Uuid::new_v4().to_string(),
                        actor_account_id: actor.clone(),
                        action: "server.settings.write".into(),
                        target: Some(key.clone()),
                        result: "success".into(),
                        detail_json: Some("{}".into()),
                        source_addr: source.clone(),
                        created_at_ms: now,
                    },
                )?;
            }
            tx.commit()?;
            Ok(())
        })
        .await
    }

    pub async fn insert_session_audited(
        &self,
        session: &Session,
        source: Option<&str>,
    ) -> Result<(), ControlError> {
        let session = session.clone();
        let source = source.map(str::to_owned);
        self.call(move|c|{let tx=c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;tx.execute("INSERT INTO sessions(id,account_id,token_hash,created_at_ms,last_seen_at_ms,expires_at_ms,revoked_at_ms,user_agent,source_addr) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",rusqlite::params![session.id,session.account_id,session.token_hash,session.created_at_ms,session.last_seen_at_ms,session.expires_at_ms,session.revoked_at_ms,session.user_agent,session.source_addr])?;tx.execute("UPDATE accounts SET last_login_at_ms=?2 WHERE id=?1",rusqlite::params![session.account_id,session.created_at_ms])?;audit(&tx,&AuditEntry{id:Uuid::new_v4().to_string(),actor_account_id:Some(session.account_id.clone()),action:"login".into(),target:Some(session.id),result:"success".into(),detail_json:Some("{}".into()),source_addr:source,created_at_ms:session.created_at_ms})?;tx.commit()?;Ok(())}).await
    }

    pub async fn logout_session_audited(
        &self,
        id: &str,
        actor: Option<&str>,
        source: Option<&str>,
        now: i64,
    ) -> Result<bool, ControlError> {
        let id = id.to_owned();
        let actor = actor.map(str::to_owned);
        let source = source.map(str::to_owned);
        self.call(move |c| {
            let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            let n = tx.execute(
                "UPDATE sessions SET revoked_at_ms=?2 WHERE id=?1 AND revoked_at_ms IS NULL",
                rusqlite::params![id, now],
            )?;
            if n > 0 {
                crate::bump_session_epoch_in(&tx)?;
                audit(
                    &tx,
                    &AuditEntry {
                        id: Uuid::new_v4().to_string(),
                        actor_account_id: actor,
                        action: "logout".into(),
                        target: Some(id),
                        result: "success".into(),
                        detail_json: Some("{}".into()),
                        source_addr: source,
                        created_at_ms: now,
                    },
                )?;
            }
            tx.commit()?;
            Ok(n > 0)
        })
        .await
    }

    pub async fn revoke_session_audited(
        &self,
        id: &str,
        actor: Option<&str>,
        source: Option<&str>,
        now: i64,
    ) -> Result<bool, ControlError> {
        let id = id.to_owned();
        let actor = actor.map(str::to_owned);
        let source = source.map(str::to_owned);
        self.call(move |c| {
            let tx = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            let n = tx.execute(
                "UPDATE sessions SET revoked_at_ms=?2 WHERE id=?1 AND revoked_at_ms IS NULL",
                rusqlite::params![id, now],
            )?;
            if n > 0 {
                crate::bump_session_epoch_in(&tx)?;
                audit(
                    &tx,
                    &AuditEntry {
                        id: Uuid::new_v4().to_string(),
                        actor_account_id: actor,
                        action: "session.revoke".into(),
                        target: Some(id),
                        result: "success".into(),
                        detail_json: Some("{}".into()),
                        source_addr: source,
                        created_at_ms: now,
                    },
                )?;
            }
            tx.commit()?;
            Ok(n > 0)
        })
        .await
    }

    pub async fn revoke_account_sessions_audited(
        &self,
        id: &str,
        actor: Option<&str>,
        source: Option<&str>,
        now: i64,
    ) -> Result<u64, ControlError> {
        let id = id.to_owned();
        let actor = actor.map(str::to_owned);
        let source = source.map(str::to_owned);
        self.call(move|c|{let tx=c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;let n=tx.execute("UPDATE sessions SET revoked_at_ms=?2 WHERE account_id=?1 AND revoked_at_ms IS NULL",rusqlite::params![id,now])?;if n>0{crate::bump_session_epoch_in(&tx)?;}audit(&tx,&AuditEntry{id:Uuid::new_v4().to_string(),actor_account_id:actor,action:"session.revoke_all".into(),target:Some(id),result:"success".into(),detail_json:Some(serde_json::json!({"revoked_count":n}).to_string()),source_addr:source,created_at_ms:now})?;tx.commit()?;Ok(n as u64)}).await
    }
}
