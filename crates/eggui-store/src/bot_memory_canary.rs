//! Bounded, read-only metadata samples for M022 memory canary decisions.
use rusqlite::params;
use serde::{Deserialize, Serialize};

use crate::{Store, StoreError};

/// Metadata from one completed root-bot run. Snapshot text and item contents are
/// intentionally not selected or returned.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BotMemoryCanarySample {
    pub run_id: String,
    pub created_at_ms: i64,
    pub snapshot_present: bool,
    pub snapshot_status: Option<String>,
    pub item_count: i64,
    pub rendered_bytes: Option<i64>,
    pub own_memory_bytes: Option<i64>,
    pub owner_context_status: Option<String>,
    /// None means the persisted snapshot does not carry truncation metadata.
    pub truncated: Option<bool>,
}

impl Store {
    /// Read only bounded metadata extracted from runs.memory_snapshot_json.
    /// Prompt text, provider output and rendered memory are never selected.
    pub async fn bot_memory_canary_samples(
        &self,
        bot_id: String,
        from_ms: i64,
        to_ms: i64,
        limit: usize,
    ) -> Result<Vec<BotMemoryCanarySample>, StoreError> {
        if from_ms > to_ms {
            return Ok(Vec::new());
        }
        let limit = limit.clamp(1, 200) as i64;
        self.call(move |connection| {
            let mut statement = connection.prepare(
                "WITH bounded_runs AS (
                    SELECT substr(r.id,1,64) AS run_id,
                           r.created_at_ms,
                           r.memory_snapshot_json IS NOT NULL AS snapshot_present,
                           CASE WHEN json_valid(r.memory_snapshot_json)
                                THEN r.memory_snapshot_json END AS snapshot_json
                    FROM runs r
                    JOIN agents a ON a.id=r.agent_id
                    JOIN bots b ON b.id=a.bot_id
                    JOIN conversations c ON c.id=b.conversation_id
                    WHERE b.id=?1
                      AND a.kind='main'
                      AND a.parent_agent_id IS NULL
                      AND r.conversation_id=c.id
                      AND r.status='completed'
                      AND r.created_at_ms>=?2
                      AND r.created_at_ms<=?3
                    ORDER BY r.created_at_ms DESC,r.id DESC
                    LIMIT ?4
                 )
                 SELECT run_id,created_at_ms,snapshot_present,
                        substr(CAST(json_extract(snapshot_json,'$.status') AS TEXT),1,16),
                        COALESCE(json_array_length(snapshot_json,'$.item_ids'),0),
                        CAST(json_extract(snapshot_json,'$.rendered_bytes') AS INTEGER),
                        CAST(json_extract(snapshot_json,'$.own_memory_bytes') AS INTEGER),
                        substr(CAST(json_extract(snapshot_json,'$.owner_context.status') AS TEXT),1,16),
                        CASE
                          WHEN json_type(snapshot_json,'$.sections')='array' THEN EXISTS(
                            SELECT 1 FROM json_each(snapshot_json,'$.sections') AS section
                            WHERE json_extract(section.value,'$.truncated')=1
                          )
                          WHEN json_type(snapshot_json,'$.truncated_sections')='array'
                            THEN json_array_length(snapshot_json,'$.truncated_sections')>0
                          WHEN json_type(snapshot_json,'$.truncated') IS NOT NULL
                            THEN json_extract(snapshot_json,'$.truncated')=1
                          ELSE NULL
                        END
                 FROM bounded_runs",
            )?;
            statement
                .query_map(params![bot_id, from_ms, to_ms, limit], |row| {
                    Ok(BotMemoryCanarySample {
                        run_id: row.get(0)?,
                        created_at_ms: row.get(1)?,
                        snapshot_present: row.get(2)?,
                        snapshot_status: row.get(3)?,
                        item_count: row.get(4)?,
                        rendered_bytes: row.get(5)?,
                        own_memory_bytes: row.get(6)?,
                        owner_context_status: row.get(7)?,
                        truncated: row.get(8)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()
                .map_err(Into::into)
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    fn insert_run(
        connection: &Connection,
        bot_id: &str,
        agent_id: &str,
        id: &str,
        created_at_ms: i64,
        snapshot: Option<&str>,
        prompt: &str,
    ) {
        connection
            .execute(
                "INSERT INTO runs(id,conversation_id,branch_id,agent_id,model_connection_id,model_id,status,partial_text,created_at_ms,updated_at_ms,memory_snapshot_json)
                 SELECT ?1,b.conversation_id,c.selected_branch_id,?2,'connection','model','completed',?3,?4,?4,?5
                 FROM bots b JOIN conversations c ON c.id=b.conversation_id WHERE b.id=?6",
                params![id, agent_id, prompt, created_at_ms, snapshot, bot_id],
            )
            .unwrap();
    }

    #[tokio::test]
    async fn canary_samples_are_bounded_root_run_snapshot_metadata_only() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(directory.path().join("canary-samples.sqlite3"))
            .await
            .unwrap();
        let bot = store.create_bot(Some("sample query".into())).await.unwrap();
        let agent_id = store.bot_root_agent(bot.id.clone()).await.unwrap().unwrap();
        let connection = Connection::open(store.path()).unwrap();
        let snapshot = r#"{"status":"ok","item_ids":["item-id"],"rendered_bytes":123,"own_memory_bytes":100,"rendered":"PRIVATE_MEMORY_SENTINEL","owner_context":{"status":"unavailable","rendered":"PRIVATE_OWNER_SENTINEL"},"sections":[{"section":"bot_memory","truncated":true}]}"#;
        for index in 0..201 {
            insert_run(
                &connection,
                &bot.id,
                &agent_id,
                &format!("run-{index:03}"),
                index,
                Some(snapshot),
                "PRIVATE_PROMPT_SENTINEL",
            );
        }
        drop(connection);

        assert!(
            store
                .bot_memory_canary_samples(bot.id.clone(), 500, 400, 200)
                .await
                .unwrap()
                .is_empty()
        );
        let rows = store
            .bot_memory_canary_samples(bot.id.clone(), 0, 300, 500)
            .await
            .unwrap();
        assert_eq!(rows.len(), 200);
        assert_eq!(rows[0].run_id, "run-200");
        assert_eq!(rows[0].snapshot_status.as_deref(), Some("ok"));
        assert_eq!(rows[0].item_count, 1);
        assert_eq!(rows[0].rendered_bytes, Some(123));
        assert_eq!(rows[0].own_memory_bytes, Some(100));
        assert_eq!(rows[0].owner_context_status.as_deref(), Some("unavailable"));
        assert_eq!(rows[0].truncated, Some(true));
        let encoded = serde_json::to_string(&rows).unwrap();
        assert!(!encoded.contains("PRIVATE_MEMORY_SENTINEL"));
        assert!(!encoded.contains("PRIVATE_OWNER_SENTINEL"));
        assert!(!encoded.contains("PRIVATE_PROMPT_SENTINEL"));
    }

    #[tokio::test]
    async fn canary_sample_marks_missing_snapshot_and_empty_window() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(directory.path().join("canary-empty.sqlite3"))
            .await
            .unwrap();
        let bot = store.create_bot(Some("empty sample".into())).await.unwrap();
        let agent_id = store.bot_root_agent(bot.id.clone()).await.unwrap().unwrap();
        let connection = Connection::open(store.path()).unwrap();
        insert_run(
            &connection,
            &bot.id,
            &agent_id,
            "no-snapshot",
            50,
            None,
            "prompt",
        );
        drop(connection);
        let rows = store
            .bot_memory_canary_samples(bot.id.clone(), 40, 60, 10)
            .await
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert!(!rows[0].snapshot_present);
        assert_eq!(rows[0].snapshot_status, None);
        assert_eq!(rows[0].item_count, 0);
        assert!(
            store
                .bot_memory_canary_samples(bot.id, 100, 200, 10)
                .await
                .unwrap()
                .is_empty()
        );
    }
}
