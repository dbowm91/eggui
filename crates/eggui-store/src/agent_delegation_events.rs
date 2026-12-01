//! Read-side access to recorded delegation refusals for bot wake briefs.

use rusqlite::params;

use super::{Store, StoreError};

/// A budget refusal written by the delegation transaction.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct AgentDelegationRefusal {
    pub requested_title: String,
    pub reason_code: String,
    pub detail: String,
    pub created_at_ms: i64,
}

const MAX_RECENT_REFUSALS: usize = 3;

impl Store {
    /// Read the newest budget refusals made by the root agent or its descendants.
    pub async fn recent_agent_delegation_refusals(
        &self,
        root_agent_id: String,
        limit: usize,
    ) -> Result<Vec<AgentDelegationRefusal>, StoreError> {
        let limit = limit.clamp(1, MAX_RECENT_REFUSALS) as i64;
        self.call(move |connection| {
            let mut statement = connection.prepare(
                "WITH RECURSIVE tree(id) AS (                    SELECT id FROM agents WHERE id=?1                     UNION ALL                     SELECT child.id FROM agents child JOIN tree parent ON child.parent_agent_id=parent.id                 )                  SELECT requested_title,reason_code,detail,created_at_ms                  FROM agent_delegation_events                  WHERE parent_agent_id IN (SELECT id FROM tree)                    AND reason_code IN ('budget_floor','budget_over_allowance')                  ORDER BY created_at_ms DESC,id DESC LIMIT ?2",
            )?;
            statement
                .query_map(params![root_agent_id, limit], |row| {
                    Ok(AgentDelegationRefusal {
                        requested_title: row.get(0)?,
                        reason_code: row.get(1)?,
                        detail: row.get(2)?,
                        created_at_ms: row.get(3)?,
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
    use crate::BotBudgetPatch;
    use tempfile::TempDir;

    async fn test_store() -> (TempDir, Store) {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(directory.path().join("eggui.sqlite3"))
            .await
            .unwrap();
        (directory, store)
    }

    #[tokio::test]
    async fn reads_the_three_newest_budget_refusals_for_the_bot_tree() {
        let (_directory, store) = test_store().await;
        let bot = store
            .create_bot(Some("Refusal history".into()))
            .await
            .unwrap();
        let root = store
            .get_agent_for_conversation(bot.conversation_id.clone())
            .await
            .unwrap()
            .unwrap();
        let unrelated_bot = store
            .create_bot(Some("Unrelated history".into()))
            .await
            .unwrap();
        let unrelated_root = store
            .get_agent_for_conversation(unrelated_bot.conversation_id)
            .await
            .unwrap()
            .unwrap();
        let root_id = root.id.clone();
        let unrelated_id = unrelated_root.id;
        store
            .call(move |connection| {
                for (id, parent_id, title, reason, created_at_ms) in [
                    ("old", root_id.as_str(), "Old request", "budget_floor", 10),
                    ("middle", root_id.as_str(), "Middle request", "budget_over_allowance", 20),
                    ("new", root_id.as_str(), "New request", "budget_floor", 30),
                    ("newest", root_id.as_str(), "Newest request", "budget_over_allowance", 40),
                    ("other", unrelated_id.as_str(), "Other bot", "budget_floor", 50),
                ] {
                    connection.execute(
                        "INSERT INTO agent_delegation_events(id,parent_agent_id,requested_kind,requested_title,budget_percent,resolved_budget,reason_code,detail,created_at_ms) VALUES(?1,?2,'lead',?3,NULL,250000,?4,'shortfall fixture',?5)",
                        params![id, parent_id, title, reason, created_at_ms],
                    )?;
                }
                Ok(())
            })
            .await
            .unwrap();

        let refusals = store
            .recent_agent_delegation_refusals(root.id, 10)
            .await
            .unwrap();
        assert_eq!(
            refusals
                .iter()
                .map(|refusal| refusal.requested_title.as_str())
                .collect::<Vec<_>>(),
            vec!["Newest request", "New request", "Middle request"]
        );
        assert!(refusals.iter().all(|refusal| {
            matches!(
                refusal.reason_code.as_str(),
                "budget_floor" | "budget_over_allowance"
            ) && refusal.detail.contains("shortfall")
        }));
    }

    #[tokio::test]
    async fn new_bots_get_the_delegation_default_and_unpatched_instructions_survive() {
        let (_directory, store) = test_store().await;
        let bot = store
            .create_bot(Some("Steering default".into()))
            .await
            .unwrap();
        let default = bot.instructions.clone().expect("new bot instructions");
        assert!(default.contains("Delegate"));
        assert!(default.contains("request_budget"));
        let root = store
            .get_agent_for_conversation(bot.conversation_id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(root.instructions.as_deref(), Some(default.as_str()));

        let custom = "Keep the status note concise.";
        store
            .update_bot(
                bot.id.clone(),
                None,
                None,
                None,
                Some(Some(custom.into())),
                None,
                BotBudgetPatch::default(),
                None,
                None,
                None,
            )
            .await
            .unwrap();
        let unchanged = store
            .update_bot(
                bot.id,
                None,
                None,
                None,
                None,
                None,
                BotBudgetPatch::default(),
                None,
                None,
                None,
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(unchanged.instructions.as_deref(), Some(custom));
    }
}
