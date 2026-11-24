//! Memory M016: bounded episode rollup and quota demotion for bots.
//!
//! The pass never deletes a row. It writes one idempotent daily rollup node per
//! over-threshold day and demotes the oldest unprotected episodes and nodes to
//! `cold` until the per-bot quota is met. A quota that cannot be met without
//! touching a protected row is recorded, not forced.

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

use crate::{Store, StoreError};

/// One day with more episodes than this gets a level-1 rollup node.
pub const EPISODE_ROLLUP_THRESHOLD: i64 = 24;
const DEMOTE_BATCH: i64 = 100;

/// Memory M016: one episode row for the owner's episode list, including the
/// retention class that ordinary context filters on.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BotMemoryEpisodeRecord {
    pub id: String,
    pub title: String,
    pub summary: String,
    pub source: String,
    pub retention_class: String,
    pub started_at_ms: i64,
    pub ended_at_ms: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct BotMemoryMaintenanceOutcome {
    pub bot_id: String,
    pub ran_at_ms: i64,
    pub items: i64,
    pub episodes: i64,
    pub nodes: i64,
    pub bytes: i64,
    pub rollups: i64,
    pub demoted_episodes: i64,
    pub demoted_nodes: i64,
    pub quota_exceeded: bool,
}

/// Memory M016: bytes of the hot/warm episodes and nodes ordinary context can
/// read. Cold and archived rows remain for the owner and export, so they are
/// outside the quota the demotion pass can satisfy.
fn eligible_memory_bytes(
    tx: &rusqlite::Transaction<'_>,
    agent_id: &str,
    folder_id: &str,
) -> rusqlite::Result<i64> {
    let episodes: i64 = tx.query_row(
        "SELECT COALESCE(SUM(length(CAST(summary AS BLOB))),0) FROM memory_episodes
         WHERE agent_id=?1 AND folder_id=?2 AND retention_class IN ('hot','warm')",
        params![agent_id, folder_id],
        |row| row.get(0),
    )?;
    let nodes: i64 = tx.query_row(
        "SELECT COALESCE(SUM(length(CAST(summary AS BLOB))),0) FROM memory_summary_nodes
         WHERE agent_id=?1 AND folder_id=?2 AND retention_class IN ('hot','warm')",
        params![agent_id, folder_id],
        |row| row.get(0),
    )?;
    Ok(episodes.saturating_add(nodes))
}

/// Memory M016: an episode an active playbook cites as evidence is protected
/// from quota demotion.
fn protected_episode_ids(
    tx: &rusqlite::Transaction<'_>,
    folder_id: &str,
) -> rusqlite::Result<BTreeSet<String>> {
    let mut statement = tx.prepare(
        "SELECT evidence_json FROM memory_playbooks WHERE folder_id=?1 AND status='active'",
    )?;
    let rows = statement
        .query_map([folder_id], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut ids = BTreeSet::new();
    for json in rows {
        let Ok(items) = serde_json::from_str::<Vec<serde_json::Value>>(&json) else {
            continue;
        };
        for item in items {
            if item.get("kind").and_then(serde_json::Value::as_str) != Some("episode") {
                continue;
            }
            if let Some(id) = item.get("id").and_then(serde_json::Value::as_str) {
                ids.insert(id.to_owned());
            }
        }
    }
    Ok(ids)
}

fn upsert_bot_memory_maintenance(
    tx: &rusqlite::Transaction<'_>,
    outcome: &BotMemoryMaintenanceOutcome,
    updated_at_ms: i64,
) -> rusqlite::Result<()> {
    tx.execute(
        "INSERT INTO bot_memory_maintenance
           (bot_id,ran_at_ms,items,episodes,nodes,bytes,rollups,demoted_episodes,
            demoted_nodes,quota_exceeded,updated_at_ms)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)
         ON CONFLICT(bot_id) DO UPDATE SET ran_at_ms=excluded.ran_at_ms,
           items=excluded.items,episodes=excluded.episodes,nodes=excluded.nodes,
           bytes=excluded.bytes,rollups=excluded.rollups,
           demoted_episodes=excluded.demoted_episodes,
           demoted_nodes=excluded.demoted_nodes,quota_exceeded=excluded.quota_exceeded,
           updated_at_ms=excluded.updated_at_ms",
        params![
            outcome.bot_id,
            outcome.ran_at_ms,
            outcome.items,
            outcome.episodes,
            outcome.nodes,
            outcome.bytes,
            outcome.rollups,
            outcome.demoted_episodes,
            outcome.demoted_nodes,
            if outcome.quota_exceeded { 1i64 } else { 0i64 },
            updated_at_ms,
        ],
    )?;
    Ok(())
}

impl Store {
    /// Run one bounded rollup and quota pass for a bot. The caller holds the
    /// five-minute maintenance cadence; a concurrent pass serializes on the
    /// immediate transaction and sees the committed state.
    pub async fn run_bot_memory_maintenance(
        &self,
        bot_id: String,
        now: i64,
    ) -> Result<BotMemoryMaintenanceOutcome, StoreError> {
        let policy = self.bot_memory_policy(bot_id.clone()).await?;
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let mut outcome = BotMemoryMaintenanceOutcome {
                bot_id: bot_id.clone(),
                ran_at_ms: now,
                ..Default::default()
            };
            let agent = tx
                .query_row(
                    "SELECT a.id,COALESCE(a.folder_id,bf.id)
                     FROM agents a LEFT JOIN bots b ON b.id=a.bot_id
                     LEFT JOIN folders bf ON bf.bot_id=a.bot_id
                     WHERE a.bot_id=?1 AND a.kind='main' AND a.parent_agent_id IS NULL
                     ORDER BY a.created_at_ms,a.id LIMIT 1",
                    [&bot_id],
                    |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)),
                )
                .optional()?;
            let Some((agent_id, Some(folder_id))) = agent else {
                upsert_bot_memory_maintenance(&tx, &outcome, now)?;
                tx.commit()?;
                return Ok(outcome);
            };

            // Daily rollup: one idempotent level-1 node per over-threshold day.
            let mut days = tx.prepare(
                "SELECT date(ended_at_ms/1000,'unixepoch') AS day, COUNT(*)
                 FROM memory_episodes WHERE agent_id=?1 AND folder_id=?2
                 GROUP BY day HAVING COUNT(*) > ?3",
            )?;
            let rows = days
                .query_map(
                    params![agent_id, folder_id, EPISODE_ROLLUP_THRESHOLD],
                    |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)),
                )?
                .collect::<Result<Vec<_>, _>>()?;
            drop(days);
            for (day, count) in rows {
                let id = format!("rollup:{agent_id}:{day}");
                let title = format!("Daily wake rollup: {day}");
                let summary = format!("{count} wake episodes on {day}.");
                outcome.rollups += tx.execute(
                    "INSERT OR IGNORE INTO memory_summary_nodes
                       (id,agent_id,scope,folder_id,parent_id,level,title,summary,
                        through_message_id,version,updated_at_ms,retention_class)
                     VALUES(?1,?2,'project',?3,NULL,1,?4,?5,NULL,1,?6,'warm')",
                    params![id, agent_id, folder_id, title, summary, now],
                )? as i64;
            }

            // Warm episodes older than the policy window become cold.
            let warm_cutoff =
                now.saturating_sub(policy.warm_episode_days.saturating_mul(86_400_000));
            tx.execute(
                "UPDATE memory_episodes SET retention_class='cold'
                 WHERE agent_id=?1 AND folder_id=?2 AND retention_class='warm'
                   AND ended_at_ms < ?3",
                params![agent_id, folder_id, warm_cutoff],
            )?;

            // Quota accounting counts only what ordinary context reads: hot and
            // warm episodes and nodes. Cold and archived rows stay for the owner
            // and export, so counting them would leave the quota permanently
            // exceeded and demote the entire warm set.
            let mut eligible_episodes: i64 = tx.query_row(
                "SELECT COUNT(*) FROM memory_episodes
                 WHERE agent_id=?1 AND folder_id=?2 AND retention_class IN ('hot','warm')",
                params![agent_id, folder_id],
                |row| row.get(0),
            )?;
            let mut eligible_nodes: i64 = tx.query_row(
                "SELECT COUNT(*) FROM memory_summary_nodes
                 WHERE agent_id=?1 AND folder_id=?2 AND retention_class IN ('hot','warm')",
                params![agent_id, folder_id],
                |row| row.get(0),
            )?;
            let mut eligible_bytes = eligible_memory_bytes(&tx, &agent_id, &folder_id)?;
            let protected = protected_episode_ids(&tx, &folder_id)?;

            // Demote the oldest unprotected warm episodes, bounded to the
            // excess, or one batch when only the byte quota is over. It never
            // deletes, never touches hot rows and never touches an episode an
            // active playbook cites as evidence.
            while eligible_episodes > policy.quota_episodes || eligible_bytes > policy.quota_bytes {
                let over = eligible_episodes.saturating_sub(policy.quota_episodes);
                let limit = if over > 0 {
                    over.min(DEMOTE_BATCH)
                } else {
                    DEMOTE_BATCH
                };
                let candidates = {
                    let mut statement = tx.prepare(
                        "SELECT id FROM memory_episodes
                         WHERE agent_id=?1 AND folder_id=?2 AND retention_class='warm'
                         ORDER BY ended_at_ms ASC,id ASC LIMIT ?3",
                    )?;
                    statement
                        .query_map(
                            params![
                                agent_id,
                                folder_id,
                                limit.saturating_add(protected.len() as i64)
                            ],
                            |row| row.get::<_, String>(0),
                        )?
                        .collect::<Result<Vec<_>, _>>()?
                };
                let mut demoted = 0i64;
                for id in candidates
                    .iter()
                    .filter(|id| !protected.contains(*id))
                    .take(limit as usize)
                {
                    demoted += tx.execute(
                        "UPDATE memory_episodes SET retention_class='cold'
                         WHERE id=?1 AND retention_class='warm'",
                        [id.as_str()],
                    )? as i64;
                }
                if demoted == 0 {
                    break;
                }
                outcome.demoted_episodes += demoted;
                eligible_episodes = tx.query_row(
                    "SELECT COUNT(*) FROM memory_episodes
                     WHERE agent_id=?1 AND folder_id=?2 AND retention_class IN ('hot','warm')",
                    params![agent_id, folder_id],
                    |row| row.get(0),
                )?;
                eligible_bytes = eligible_memory_bytes(&tx, &agent_id, &folder_id)?;
            }
            while eligible_nodes > policy.quota_nodes || eligible_bytes > policy.quota_bytes {
                let over = eligible_nodes.saturating_sub(policy.quota_nodes);
                let limit = if over > 0 {
                    over.min(DEMOTE_BATCH)
                } else {
                    DEMOTE_BATCH
                };
                let demoted = tx.execute(
                    "UPDATE memory_summary_nodes SET retention_class='cold'
                     WHERE id IN (
                       SELECT id FROM memory_summary_nodes
                       WHERE agent_id=?1 AND folder_id=?2 AND retention_class='warm'
                       ORDER BY updated_at_ms ASC,id ASC LIMIT ?3)",
                    params![agent_id, folder_id, limit],
                )? as i64;
                if demoted == 0 {
                    break;
                }
                outcome.demoted_nodes += demoted;
                eligible_nodes = tx.query_row(
                    "SELECT COUNT(*) FROM memory_summary_nodes
                     WHERE agent_id=?1 AND folder_id=?2 AND retention_class IN ('hot','warm')",
                    params![agent_id, folder_id],
                    |row| row.get(0),
                )?;
                eligible_bytes = eligible_memory_bytes(&tx, &agent_id, &folder_id)?;
            }

            // Final accounting: active memories plus total rows for history, and
            // the eligible bytes the quota is measured against.
            outcome.items = tx.query_row(
                "SELECT COUNT(*) FROM memories
                 WHERE scope='project' AND folder_id=?1 AND status='active'",
                [&folder_id],
                |row| row.get(0),
            )?;
            outcome.episodes = tx.query_row(
                "SELECT COUNT(*) FROM memory_episodes WHERE agent_id=?1 AND folder_id=?2",
                params![agent_id, folder_id],
                |row| row.get(0),
            )?;
            outcome.nodes = tx.query_row(
                "SELECT COUNT(*) FROM memory_summary_nodes WHERE agent_id=?1 AND folder_id=?2",
                params![agent_id, folder_id],
                |row| row.get(0),
            )?;
            outcome.bytes = eligible_bytes;
            outcome.quota_exceeded = outcome.items > policy.quota_items
                || eligible_episodes > policy.quota_episodes
                || eligible_nodes > policy.quota_nodes
                || eligible_bytes > policy.quota_bytes;
            upsert_bot_memory_maintenance(&tx, &outcome, now)?;
            tx.commit()?;
            Ok(outcome)
        })
        .await
    }

    /// Return the most recent committed maintenance outcome for a bot.
    pub async fn bot_memory_maintenance_outcome(
        &self,
        bot_id: String,
    ) -> Result<Option<BotMemoryMaintenanceOutcome>, StoreError> {
        self.call(move |connection| {
            connection
                .query_row(
                    "SELECT bot_id,ran_at_ms,items,episodes,nodes,bytes,rollups,
                            demoted_episodes,demoted_nodes,quota_exceeded
                     FROM bot_memory_maintenance WHERE bot_id=?1",
                    [bot_id],
                    |row| {
                        Ok(BotMemoryMaintenanceOutcome {
                            bot_id: row.get(0)?,
                            ran_at_ms: row.get(1)?,
                            items: row.get(2)?,
                            episodes: row.get(3)?,
                            nodes: row.get(4)?,
                            bytes: row.get(5)?,
                            rollups: row.get(6)?,
                            demoted_episodes: row.get(7)?,
                            demoted_nodes: row.get(8)?,
                            quota_exceeded: row.get::<_, i64>(9)? != 0,
                        })
                    },
                )
                .optional()
                .map_err(Into::into)
        })
        .await
    }

    /// Memory M016: the owner's episode list, optionally filtered by class.
    pub async fn bot_memory_episodes(
        &self,
        bot_id: String,
        retention: Option<String>,
        limit: usize,
    ) -> Result<Vec<BotMemoryEpisodeRecord>, StoreError> {
        let limit = limit.clamp(1, 200) as i64;
        self.call(move |connection| {
            let mut statement = connection.prepare(
                "SELECT e.id,e.title,e.summary,e.source,e.retention_class,
                        e.started_at_ms,e.ended_at_ms
                 FROM memory_episodes e JOIN agents a ON a.id=e.agent_id
                 WHERE a.bot_id=?1 AND a.kind='main' AND a.parent_agent_id IS NULL
                   AND (?2 IS NULL OR e.retention_class=?2)
                 ORDER BY e.ended_at_ms DESC,e.id DESC LIMIT ?3",
            )?;
            let rows = statement
                .query_map(params![bot_id, retention, limit], |row| {
                    Ok(BotMemoryEpisodeRecord {
                        id: row.get(0)?,
                        title: row.get(1)?,
                        summary: row.get(2)?,
                        source: row.get(3)?,
                        retention_class: row.get(4)?,
                        started_at_ms: row.get(5)?,
                        ended_at_ms: row.get(6)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        })
        .await
    }

    /// Memory M016: episode and summary-node counts by retention class.
    pub async fn bot_memory_retention_counts(
        &self,
        bot_id: String,
    ) -> Result<(BTreeMap<String, i64>, BTreeMap<String, i64>), StoreError> {
        self.call(move |connection| {
            let mut episodes = BTreeMap::new();
            let mut statement = connection.prepare(
                "SELECT e.retention_class,COUNT(*)
                 FROM memory_episodes e JOIN agents a ON a.id=e.agent_id
                 WHERE a.bot_id=?1 AND a.kind='main' AND a.parent_agent_id IS NULL
                 GROUP BY e.retention_class",
            )?;
            for row in statement.query_map([&bot_id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })? {
                let (class, count) = row?;
                episodes.insert(class, count);
            }
            let mut nodes = BTreeMap::new();
            let mut statement = connection.prepare(
                "SELECT s.retention_class,COUNT(*)
                 FROM memory_summary_nodes s JOIN agents a ON a.id=s.agent_id
                 WHERE a.bot_id=?1 AND a.kind='main' AND a.parent_agent_id IS NULL
                 GROUP BY s.retention_class",
            )?;
            for row in statement.query_map([&bot_id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })? {
                let (class, count) = row?;
                nodes.insert(class, count);
            }
            Ok((episodes, nodes))
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[tokio::test]
    async fn maintenance_outcomes_upsert_and_rollback_with_the_pass() {
        let directory = tempdir().unwrap();
        let store = Store::open(directory.path().join("maintenance.sqlite"))
            .await
            .unwrap();
        let bot = store
            .create_bot(Some("Maintenance outcome".into()))
            .await
            .unwrap();
        let first = store
            .run_bot_memory_maintenance(bot.id.clone(), 1_000)
            .await
            .unwrap();
        assert_eq!(first.ran_at_ms, 1_000);
        assert_eq!(
            store
                .bot_memory_maintenance_outcome(bot.id.clone())
                .await
                .unwrap(),
            Some(first)
        );

        let second = store
            .run_bot_memory_maintenance(bot.id.clone(), 2_000)
            .await
            .unwrap();
        assert_eq!(second.ran_at_ms, 2_000);
        assert_eq!(
            store.bot_memory_maintenance_outcome(bot.id).await.unwrap(),
            Some(second)
        );

        let rollback_bot = store
            .create_bot(Some("Rolled back outcome".into()))
            .await
            .unwrap();
        store
            .call(|connection| {
                connection.execute_batch(
                    "CREATE TRIGGER fail_bot_memory_maintenance_insert
                     BEFORE INSERT ON bot_memory_maintenance
                     BEGIN SELECT RAISE(ABORT,'injected outcome failure'); END;",
                )?;
                Ok(())
            })
            .await
            .unwrap();
        assert!(
            store
                .run_bot_memory_maintenance(rollback_bot.id.clone(), 3_000)
                .await
                .is_err()
        );
        assert!(
            store
                .bot_memory_maintenance_outcome(rollback_bot.id)
                .await
                .unwrap()
                .is_none()
        );
    }
}
