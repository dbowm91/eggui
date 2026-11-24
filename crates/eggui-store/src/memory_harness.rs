//! Memory M018: local-only, bounded harness profile and evaluation storage.
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{MemoryHarnessConfig, Store, StoreError};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MemoryHarnessProfile {
    pub id: String,
    pub name: String,
    pub version: i64,
    pub status: String,
    pub model_key: String,
    pub parent_profile_id: Option<String>,
    pub config_json: String,
    pub created_by: String,
    pub created_at_ms: i64,
    pub applied_at_ms: Option<i64>,
    pub canary_until_ms: Option<i64>,
    pub retired_at_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BotMemoryHarness {
    pub bot_id: String,
    pub enabled: bool,
    pub paused: bool,
    pub active_profile_id: Option<String>,
    pub previous_profile_id: Option<String>,
    pub model_key: String,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MemoryHarnessRun {
    pub id: String,
    pub profile_id: String,
    pub bot_id: Option<String>,
    pub model_key: String,
    pub kind: String,
    pub window_start_ms: i64,
    pub window_end_ms: i64,
    pub metrics_json: String,
    pub cost_tokens: i64,
    pub status: String,
    pub created_at_ms: i64,
}

fn profile_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<MemoryHarnessProfile> {
    Ok(MemoryHarnessProfile {
        id: row.get(0)?,
        name: row.get(1)?,
        version: row.get(2)?,
        status: row.get(3)?,
        model_key: row.get(4)?,
        parent_profile_id: row.get(5)?,
        config_json: row.get(6)?,
        created_by: row.get(7)?,
        created_at_ms: row.get(8)?,
        applied_at_ms: row.get(9)?,
        canary_until_ms: row.get(10)?,
        retired_at_ms: row.get(11)?,
    })
}

fn run_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<MemoryHarnessRun> {
    Ok(MemoryHarnessRun {
        id: row.get(0)?,
        profile_id: row.get(1)?,
        bot_id: row.get(2)?,
        model_key: row.get(3)?,
        kind: row.get(4)?,
        window_start_ms: row.get(5)?,
        window_end_ms: row.get(6)?,
        metrics_json: row.get(7)?,
        cost_tokens: row.get(8)?,
        status: row.get(9)?,
        created_at_ms: row.get(10)?,
    })
}

const PROFILE_COLUMNS: &str = "id,name,version,status,model_key,parent_profile_id,config_json,created_by,created_at_ms,applied_at_ms,canary_until_ms,retired_at_ms";
const RUN_COLUMNS: &str = "id,profile_id,bot_id,model_key,kind,window_start_ms,window_end_ms,metrics_json,cost_tokens,status,created_at_ms";

impl Store {
    pub async fn list_memory_harness_profiles(
        &self,
    ) -> Result<Vec<MemoryHarnessProfile>, StoreError> {
        self.call(|connection| {
            let mut statement = connection.prepare(&format!(
                "SELECT {PROFILE_COLUMNS} FROM memory_harness_profiles ORDER BY (id='default') DESC,name,version DESC"
            ))?;
            statement
                .query_map([], profile_from_row)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(Into::into)
        })
        .await
    }

    pub async fn memory_harness_profile(
        &self,
        profile_id: String,
    ) -> Result<Option<MemoryHarnessProfile>, StoreError> {
        self.call(move |connection| {
            connection
                .query_row(
                    &format!("SELECT {PROFILE_COLUMNS} FROM memory_harness_profiles WHERE id=?1"),
                    [&profile_id],
                    profile_from_row,
                )
                .optional()
                .map_err(Into::into)
        })
        .await
    }

    pub async fn create_memory_harness_profile(
        &self,
        name: String,
        model_key: String,
        parent_profile_id: Option<String>,
        config_json: String,
        created_at_ms: i64,
    ) -> Result<MemoryHarnessProfile, StoreError> {
        let id = Uuid::new_v4().to_string();
        self.call(move |connection| {
            if name.trim().is_empty() || name.chars().count() > 80
                || MemoryHarnessConfig::parse_json(&config_json).is_err() {
                return Err(StoreError("Invalid memory harness profile.".into()));
            }
            let transaction =
                connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let version: i64 = transaction.query_row(
                "SELECT COALESCE(MAX(version),0)+1 FROM memory_harness_profiles WHERE name=?1 AND model_key=?2",
                params![name, model_key],
                |row| row.get(0),
            )?;
            transaction.execute(
                "INSERT INTO memory_harness_profiles(id,name,version,status,model_key,parent_profile_id,config_json,created_by,created_at_ms) VALUES(?1,?2,?3,'draft',?4,?5,?6,'owner',?7)",
                params![id, name, version, model_key, parent_profile_id, config_json, created_at_ms],
            )?;
            let profile = transaction.query_row(
                &format!("SELECT {PROFILE_COLUMNS} FROM memory_harness_profiles WHERE id=?1"),
                [&id],
                profile_from_row,
            )?;
            transaction.commit()?;
            Ok(profile)
        })
        .await
    }

    pub async fn retire_memory_harness_profile(
        &self,
        profile_id: String,
        now_ms: i64,
    ) -> Result<bool, StoreError> {
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let status: Option<String> = tx
                .query_row(
                    "SELECT status FROM memory_harness_profiles WHERE id=?1",
                    [&profile_id],
                    |row| row.get(0),
                )
                .optional()?;
            let Some(status) = status else {
                return Ok(false);
            };
            if profile_id == "default" {
                return Err(StoreError(
                    "The default memory harness profile is immutable.".into(),
                ));
            }
            if status == "retired" {
                tx.commit()?;
                return Ok(true);
            }
            tx.execute(
                "UPDATE memory_harness_profiles SET status='retired',retired_at_ms=?2 WHERE id=?1",
                params![profile_id, now_ms],
            )?;
            tx.commit()?;
            Ok(true)
        })
        .await
    }

    pub async fn bot_memory_harness(
        &self,
        bot_id: String,
    ) -> Result<Option<BotMemoryHarness>, StoreError> {
        self.call(move |connection| {
            connection
                .query_row(
                    "SELECT bot_id,enabled,paused,active_profile_id,previous_profile_id,model_key,updated_at_ms FROM bot_memory_profiles WHERE bot_id=?1",
                    [&bot_id],
                    |row| Ok(BotMemoryHarness {
                        bot_id: row.get(0)?,
                        enabled: row.get::<_, i64>(1)? != 0,
                        paused: row.get::<_, i64>(2)? != 0,
                        active_profile_id: row.get(3)?,
                        previous_profile_id: row.get(4)?,
                        model_key: row.get(5)?,
                        updated_at_ms: row.get(6)?,
                    }),
                )
                .optional()
                .map_err(Into::into)
        })
        .await
    }

    pub async fn put_bot_memory_harness(
        &self,
        settings: BotMemoryHarness,
    ) -> Result<(), StoreError> {
        self.call(move |connection| {
            connection.execute(
                "INSERT INTO bot_memory_profiles(bot_id,enabled,paused,active_profile_id,previous_profile_id,model_key,updated_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7) ON CONFLICT(bot_id) DO UPDATE SET enabled=excluded.enabled,paused=excluded.paused,active_profile_id=excluded.active_profile_id,previous_profile_id=excluded.previous_profile_id,model_key=excluded.model_key,updated_at_ms=excluded.updated_at_ms",
                params![settings.bot_id, settings.enabled as i64, settings.paused as i64, settings.active_profile_id, settings.previous_profile_id, settings.model_key, settings.updated_at_ms],
            )?;
            Ok(())
        })
        .await
    }

    /// Atomically move the bot's active pointer and preserve the prior line.
    pub async fn assign_bot_memory_harness_profile(
        &self,
        bot_id: String,
        profile_id: Option<String>,
        model_key: String,
        now_ms: i64,
    ) -> Result<Option<BotMemoryHarness>, StoreError> {
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let mut current = match tx
                .query_row(
                    "SELECT bot_id,enabled,paused,active_profile_id,previous_profile_id,model_key,updated_at_ms FROM bot_memory_profiles WHERE bot_id=?1",
                    [&bot_id],
                    |row| Ok(BotMemoryHarness {
                        bot_id: row.get(0)?, enabled: row.get::<_, i64>(1)? != 0,
                        paused: row.get::<_, i64>(2)? != 0, active_profile_id: row.get(3)?,
                        previous_profile_id: row.get(4)?, model_key: row.get(5)?, updated_at_ms: row.get(6)?,
                    }),
                )
                .optional()? {
                Some(current) => current,
                None => {
                    let bot_exists: bool = tx.query_row(
                        "SELECT EXISTS(SELECT 1 FROM bots WHERE id=?1)", [&bot_id], |row| row.get(0),
                    )?;
                    if !bot_exists { return Ok(None); }
                    BotMemoryHarness { bot_id: bot_id.clone(), enabled: true, paused: false,
                        active_profile_id: None, previous_profile_id: None, model_key: model_key.clone(), updated_at_ms: now_ms }
                }
            };
            if let Some(profile_id) = profile_id.as_deref() {
                let status: Option<String> = tx.query_row(
                    "SELECT status FROM memory_harness_profiles WHERE id=?1", [profile_id], |row| row.get(0),
                ).optional()?;
                if status.is_none() { return Err(StoreError("Memory harness profile not found.".into())); }
                if status.as_deref() == Some("retired") { return Err(StoreError("Retired memory harness profiles cannot be assigned.".into())); }
            }
            let next = profile_id.filter(|id| id != "default");
            if current.active_profile_id != next {
                if let Some(old) = current.active_profile_id.as_deref()
                    && old != "default"
                {
                    tx.execute("UPDATE memory_harness_profiles SET status='previous' WHERE id=?1 AND status!='retired'", [old])?;
                    current.previous_profile_id = Some(old.to_owned());
                }
                if let Some(active) = next.as_deref() {
                    tx.execute("UPDATE memory_harness_profiles SET status='active',applied_at_ms=?2 WHERE id=?1 AND status!='retired'", params![active, now_ms])?;
                }
            }
            current.active_profile_id = next;
            current.model_key = model_key;
            current.updated_at_ms = now_ms;
            tx.execute(
                "INSERT INTO bot_memory_profiles(bot_id,enabled,paused,active_profile_id,previous_profile_id,model_key,updated_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7) ON CONFLICT(bot_id) DO UPDATE SET active_profile_id=excluded.active_profile_id,previous_profile_id=excluded.previous_profile_id,model_key=excluded.model_key,updated_at_ms=excluded.updated_at_ms",
                params![current.bot_id,current.enabled as i64,current.paused as i64,current.active_profile_id,current.previous_profile_id,current.model_key,current.updated_at_ms],
            )?;
            tx.commit()?;
            Ok(Some(current))
        }).await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn create_memory_harness_run(
        &self,
        profile_id: String,
        bot_id: Option<String>,
        model_key: String,
        kind: String,
        window_start_ms: i64,
        window_end_ms: i64,
        created_at_ms: i64,
    ) -> Result<MemoryHarnessRun, StoreError> {
        let id = Uuid::new_v4().to_string();
        self.call(move |connection| {
            if !matches!(kind.as_str(), "shadow" | "canary") || window_start_ms > window_end_ms {
                return Err(StoreError("Invalid memory harness run.".into()));
            }
            connection.execute(
                "INSERT INTO memory_harness_runs(id,profile_id,bot_id,model_key,kind,window_start_ms,window_end_ms,metrics_json,cost_tokens,status,created_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7,'{}',0,'queued',?8)",
                params![id, profile_id, bot_id, model_key, kind, window_start_ms, window_end_ms, created_at_ms],
            )?;
            connection.query_row(
                &format!("SELECT {RUN_COLUMNS} FROM memory_harness_runs WHERE id=?1"),
                [&id], run_from_row,
            ).map_err(Into::into)
        }).await
    }

    pub async fn finish_memory_harness_run(
        &self,
        run_id: String,
        metrics_json: String,
        status: String,
        cost_tokens: i64,
    ) -> Result<bool, StoreError> {
        self.call(move |connection| {
            if metrics_json.len() > 65_536 || !matches!(status.as_str(), "completed" | "failed" | "reverted") || cost_tokens < 0 {
                return Err(StoreError("Invalid memory harness run result.".into()));
            }
            Ok(connection.execute(
                "UPDATE memory_harness_runs SET metrics_json=?2,status=?3,cost_tokens=?4 WHERE id=?1",
                params![run_id, metrics_json, status, cost_tokens],
            )? == 1)
        }).await
    }

    pub async fn memory_harness_run(
        &self,
        run_id: String,
    ) -> Result<Option<MemoryHarnessRun>, StoreError> {
        self.call(move |connection| {
            connection
                .query_row(
                    &format!("SELECT {RUN_COLUMNS} FROM memory_harness_runs WHERE id=?1"),
                    [&run_id],
                    run_from_row,
                )
                .optional()
                .map_err(Into::into)
        })
        .await
    }

    pub async fn list_memory_harness_runs(
        &self,
        bot_id: Option<String>,
        profile_id: Option<String>,
        limit: usize,
    ) -> Result<Vec<MemoryHarnessRun>, StoreError> {
        let limit = limit.clamp(1, 100);
        self.call(move |connection| {
            let mut statement = connection.prepare(&format!(
                "SELECT {RUN_COLUMNS} FROM memory_harness_runs WHERE (?1 IS NULL OR bot_id=?1) AND (?2 IS NULL OR profile_id=?2) ORDER BY created_at_ms DESC,id DESC LIMIT ?3"
            ))?;
            statement.query_map(params![bot_id, profile_id, limit as i64], run_from_row)?
                .collect::<Result<Vec<_>, _>>().map_err(Into::into)
        }).await
    }

    pub async fn has_compatible_memory_harness_evaluation(
        &self,
        profile_id: String,
        model_key: String,
    ) -> Result<bool, StoreError> {
        self.call(move |connection| {
            connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM memory_harness_runs WHERE profile_id=?1 AND model_key=?2 AND status='completed')",
                params![profile_id, model_key], |row| row.get(0),
            ).map_err(Into::into)
        }).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn migration_seeds_default_and_profile_run_lifecycle_is_local() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(directory.path().join("memory-harness.sqlite3"))
            .await
            .unwrap();
        let default = store
            .memory_harness_profile("default".into())
            .await
            .unwrap()
            .expect("migration seeds the immutable default");
        assert_eq!(default.version, 1);
        assert_eq!(default.status, "default");
        assert_eq!(default.model_key, "*");
        let config: serde_json::Value = serde_json::from_str(&default.config_json).unwrap();
        assert_eq!(config["relevance_weight"], 3.0);
        assert_eq!(config["candidate_limit"], 32);
        assert_eq!(config["block_bytes"], 12_288);
        assert_eq!(config["unused_retention_days"], 180);

        let bot = store.create_bot(Some("Harness test".into())).await.unwrap();
        assert!(
            store
                .bot_memory_harness(bot.id.clone())
                .await
                .unwrap()
                .is_none()
        );
        let profile = store
            .create_memory_harness_profile(
                "ranking".into(),
                "connection:model".into(),
                Some("default".into()),
                default.config_json,
                100,
            )
            .await
            .unwrap();
        assert_eq!(profile.status, "draft");
        assert_eq!(profile.version, 1);
        let run = store
            .create_memory_harness_run(
                profile.id.clone(),
                Some(bot.id.clone()),
                "connection:model".into(),
                "shadow".into(),
                100,
                100,
                100,
            )
            .await
            .unwrap();
        assert_eq!(run.status, "queued");
        assert!(
            store
                .finish_memory_harness_run(
                    run.id.clone(),
                    r#"{"cases":4}"#.into(),
                    "completed".into(),
                    0
                )
                .await
                .unwrap()
        );
        assert!(
            store
                .has_compatible_memory_harness_evaluation(
                    profile.id.clone(),
                    "connection:model".into()
                )
                .await
                .unwrap()
        );
        let settings = store
            .assign_bot_memory_harness_profile(
                bot.id.clone(),
                Some(profile.id.clone()),
                "connection:model".into(),
                101,
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            settings.active_profile_id.as_deref(),
            Some(profile.id.as_str())
        );
        assert_eq!(
            store
                .memory_harness_profile(profile.id)
                .await
                .unwrap()
                .unwrap()
                .status,
            "active"
        );
        assert!(
            store
                .retire_memory_harness_profile("default".into(), 102)
                .await
                .is_err()
        );
        assert!(
            store
                .retire_memory_harness_profile(settings.active_profile_id.unwrap(), 102)
                .await
                .unwrap()
        );
    }
}
