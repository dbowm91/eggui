//! Bounded owner-facing read model for the existing task tables.
use super::{Store, StoreError};
use rusqlite::{OptionalExtension, Row, params_from_iter, types::Value};
use serde::{Deserialize, Serialize};

const DEFAULT_LIMIT: usize = 25;
const MAX_LIMIT: usize = 100;
const MAX_GOAL_SUMMARY_CHARS: usize = 240;
const MAX_RESULT_SUMMARY_CHARS: usize = 320;
const MAX_RESULT_PROJECTION_BYTES: usize = 12 * 1024;
const MAX_PROJECTION_ENTRIES: usize = 128;
const STATE_PRIORITY_SQL: &str = "CASE ti.state WHEN 'review' THEN 0 WHEN 'blocked' THEN 1 WHEN 'running' THEN 2 WHEN 'queued' THEN 3 WHEN 'proposed' THEN 4 WHEN 'failed' THEN 5 WHEN 'done' THEN 6 WHEN 'cancelled' THEN 7 ELSE 8 END";

/// One item in the owner's bounded, subtree-scoped work queue.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OwnerWorkItemRow {
    pub id: String,
    pub title: String,
    pub goal_summary: String,
    pub group_id: String,
    pub group_name: String,
    pub group_lead_agent_id: String,
    pub group_lead_agent_name: String,
    pub assignee_agent_id: Option<String>,
    pub assignee_name: Option<String>,
    pub state: String,
    pub budget_spent_tokens: i64,
    pub budget_remaining_tokens: i64,
    pub deadline_ms: Option<i64>,
    pub verification: String,
    pub result_summary: Option<String>,
    pub result_claim_count: i64,
    pub result_artifact_count: i64,
    pub result_evidence_count: i64,
    pub artifact_library_asset_id: Option<String>,
    pub artifact_attachment_id: Option<String>,
    pub artifact_coding_artifact_id: Option<String>,
    pub open_question_count: i64,
    pub result_projection: Option<serde_json::Value>,
    pub updated_at_ms: i64,
}

#[derive(Debug)]
struct RawWorkItemRow {
    id: String,
    title: String,
    goal: String,
    group_id: String,
    group_name: String,
    group_lead_agent_id: String,
    group_lead_agent_name: String,
    assignee_agent_id: Option<String>,
    assignee_name: Option<String>,
    state: String,
    budget_spent_tokens: i64,
    budget_remaining_tokens: i64,
    deadline_ms: Option<i64>,
    verification: String,
    artifact_library_asset_id: Option<String>,
    artifact_attachment_id: Option<String>,
    artifact_coding_artifact_id: Option<String>,
    updated_at_ms: i64,
    result_json: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
struct ResultProjection {
    item_id: String,
    state: String,
    verification: String,
    omitted_count: usize,
    summary: String,
    claims: Vec<String>,
    artifacts: Vec<String>,
    evidence: Vec<String>,
    open_questions: Vec<String>,
}

#[derive(Debug, Clone)]
struct Cursor {
    state_priority: i64,
    updated_at_ms: i64,
    id: String,
}

impl Store {
    /// List at most 100 work items owned by root_agent_id or one of its descendants.
    /// The returned cursor resumes after the last returned state-priority/update/id tuple.
    #[allow(clippy::too_many_arguments)]
    /// The account's root agent. The owner's queue is scoped to that
    /// subtree, so the client does not have to name a root.
    pub async fn owner_root_agent(&self) -> Result<Option<String>, StoreError> {
        self.call(move |connection| {
            connection
                .query_row(
                    "SELECT id FROM agents WHERE kind='main' AND parent_agent_id IS NULL ORDER BY created_at_ms, id LIMIT 1",
                    [],
                    |row| row.get(0),
                )
                .optional()
                .map_err(Into::into)
        })
        .await
    }

    /// The bounded owner queue. The filters mirror the query string one
    /// for one; the read model never writes.
    #[allow(clippy::too_many_arguments)]
    pub async fn list_owner_work_items(
        &self,
        root_agent_id: String,
        state: Option<String>,
        assignee: Option<String>,
        group: Option<String>,
        verification: Option<String>,
        cursor: Option<String>,
        limit: Option<usize>,
    ) -> Result<(Vec<OwnerWorkItemRow>, Option<String>), StoreError> {
        let cursor = parse_cursor(cursor.as_deref())?;
        let limit = limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);

        self.call(move |connection| {
            let mut values = vec![Value::Text(root_agent_id)];
            let mut conditions = vec![
                "g.lead_agent_id IN (SELECT id FROM agent_tree)".to_owned(),
            ];
            add_filter(&mut conditions, &mut values, "ti.state", state);
            add_filter(&mut conditions, &mut values, "ti.assignee_agent_id", assignee);
            add_filter(&mut conditions, &mut values, "g.id", group);
            add_filter(&mut conditions, &mut values, "ti.verification", verification);

            if let Some(cursor) = cursor {
                let priority_slot = push_integer(&mut values, cursor.state_priority);
                let updated_slot = push_integer(&mut values, cursor.updated_at_ms);
                let id_slot = push_text(&mut values, cursor.id);
                conditions.push(format!(
                    "({STATE_PRIORITY_SQL} > {priority_slot} OR ({STATE_PRIORITY_SQL} = {priority_slot} AND (ti.updated_at_ms < {updated_slot} OR (ti.updated_at_ms = {updated_slot} AND ti.id > {id_slot}))))"
                ));
            }
            let limit_slot = push_integer(&mut values, (limit + 1) as i64);
            let sql = format!(
                "WITH RECURSIVE agent_tree(id) AS (
                    SELECT id FROM agents WHERE id = ?1
                    UNION ALL
                    SELECT a.id FROM agents a JOIN agent_tree t ON a.parent_agent_id = t.id
                )
                SELECT ti.id, ti.title, ti.goal, g.id, g.title, lead.id, lead.name,
                       assignee.id, assignee.name, ti.state, ti.spent_tokens,
                       MAX(ti.budget_tokens - ti.spent_tokens, 0), ti.deadline_ms,
                       ti.verification,
                       (SELECT ca.library_asset_id
                          FROM runs r JOIN coding_artifacts ca ON ca.run_id = r.id
                         WHERE r.task_item_id = ti.id AND ca.deleted_at_ms IS NULL
                           AND ca.library_asset_id IS NOT NULL
                         ORDER BY ca.created_at_ms DESC, ca.id LIMIT 1),
                       (SELECT ca.attachment_id
                          FROM runs r JOIN coding_artifacts ca ON ca.run_id = r.id
                         WHERE r.task_item_id = ti.id AND ca.deleted_at_ms IS NULL
                           AND ca.attachment_id IS NOT NULL
                         ORDER BY ca.created_at_ms DESC, ca.id LIMIT 1),
                       (SELECT ca.id
                          FROM runs r JOIN coding_artifacts ca ON ca.run_id = r.id
                         WHERE r.task_item_id = ti.id AND ca.deleted_at_ms IS NULL
                         ORDER BY ca.created_at_ms DESC, ca.id LIMIT 1),
                       ti.updated_at_ms, ti.result_json
                  FROM task_items ti
                  JOIN task_groups g ON g.id = ti.group_id
                  JOIN agents lead ON lead.id = g.lead_agent_id
                  LEFT JOIN agents assignee ON assignee.id = ti.assignee_agent_id
                 WHERE {}
                 ORDER BY {STATE_PRIORITY_SQL}, ti.updated_at_ms DESC, ti.id ASC
                 LIMIT {limit_slot}",
                conditions.join(" AND ")
            );
            let mut statement = connection.prepare(&sql)?;
            let rows = statement.query_map(params_from_iter(values.iter()), row_work_item)?;
            let mut items = Vec::with_capacity(limit + 1);
            for row in rows {
                items.push(project_row(row?)?);
            }
            let has_more = items.len() > limit;
            items.truncate(limit);
            let next_cursor = if has_more {
                items.last().map(cursor_for_row)
            } else {
                None
            };
            Ok((items, next_cursor))
        })
        .await
    }
}

fn add_filter(
    conditions: &mut Vec<String>,
    values: &mut Vec<Value>,
    column: &str,
    value: Option<String>,
) {
    if let Some(value) = value.filter(|value| !value.trim().is_empty()) {
        let slot = push_text(values, value);
        conditions.push(format!("{column} = {slot}"));
    }
}

fn push_text(values: &mut Vec<Value>, value: String) -> String {
    values.push(Value::Text(value));
    format!("?{}", values.len())
}

fn push_integer(values: &mut Vec<Value>, value: i64) -> String {
    values.push(Value::Integer(value));
    format!("?{}", values.len())
}

fn parse_cursor(value: Option<&str>) -> Result<Option<Cursor>, StoreError> {
    let Some(value) = value else {
        return Ok(None);
    };
    let mut parts = value.splitn(3, '|');
    let parsed = parts
        .next()
        .and_then(|part| part.parse::<i64>().ok())
        .zip(parts.next().and_then(|part| part.parse::<i64>().ok()))
        .zip(parts.next().filter(|part| !part.is_empty()));
    let Some(((state_priority, updated_at_ms), id)) = parsed else {
        return Err(StoreError("That work-item cursor is invalid.".into()));
    };
    if !(0..=8).contains(&state_priority) {
        return Err(StoreError("That work-item cursor is invalid.".into()));
    }
    Ok(Some(Cursor {
        state_priority,
        updated_at_ms,
        id: id.to_owned(),
    }))
}

fn cursor_for_row(row: &OwnerWorkItemRow) -> String {
    format!(
        "{}|{}|{}",
        state_priority(&row.state),
        row.updated_at_ms,
        row.id
    )
}

fn state_priority(state: &str) -> i64 {
    match state {
        "review" => 0,
        "blocked" => 1,
        "running" => 2,
        "queued" => 3,
        "proposed" => 4,
        "failed" => 5,
        "done" => 6,
        "cancelled" => 7,
        _ => 8,
    }
}

fn row_work_item(row: &Row<'_>) -> rusqlite::Result<RawWorkItemRow> {
    Ok(RawWorkItemRow {
        id: row.get(0)?,
        title: row.get(1)?,
        goal: row.get(2)?,
        group_id: row.get(3)?,
        group_name: row.get(4)?,
        group_lead_agent_id: row.get(5)?,
        group_lead_agent_name: row.get(6)?,
        assignee_agent_id: row.get(7)?,
        assignee_name: row.get(8)?,
        state: row.get(9)?,
        budget_spent_tokens: row.get(10)?,
        budget_remaining_tokens: row.get(11)?,
        deadline_ms: row.get(12)?,
        verification: row.get(13)?,
        artifact_library_asset_id: row.get(14)?,
        artifact_attachment_id: row.get(15)?,
        artifact_coding_artifact_id: row.get(16)?,
        updated_at_ms: row.get(17)?,
        result_json: row.get(18)?,
    })
}

fn project_row(raw: RawWorkItemRow) -> rusqlite::Result<OwnerWorkItemRow> {
    let result = raw
        .result_json
        .as_deref()
        .and_then(|json| serde_json::from_str::<serde_json::Value>(json).ok());
    let result_summary = result
        .as_ref()
        .and_then(|value| value.get("summary"))
        .and_then(serde_json::Value::as_str)
        .map(|summary| summary.chars().take(MAX_RESULT_SUMMARY_CHARS).collect());
    let result_claim_count = result_count(result.as_ref(), "claims");
    let result_artifact_count = result_count(result.as_ref(), "artifacts");
    let result_evidence_count = result_count(result.as_ref(), "evidence");
    let open_question_count = result_count(result.as_ref(), "open_questions");
    let result_projection = result
        .as_ref()
        .map(|value| make_projection(&raw.id, &raw.state, &raw.verification, value));

    Ok(OwnerWorkItemRow {
        id: raw.id,
        title: raw.title,
        goal_summary: raw.goal.chars().take(MAX_GOAL_SUMMARY_CHARS).collect(),
        group_id: raw.group_id,
        group_name: raw.group_name,
        group_lead_agent_id: raw.group_lead_agent_id,
        group_lead_agent_name: raw.group_lead_agent_name,
        assignee_agent_id: raw.assignee_agent_id,
        assignee_name: raw.assignee_name,
        state: raw.state,
        budget_spent_tokens: raw.budget_spent_tokens,
        budget_remaining_tokens: raw.budget_remaining_tokens,
        deadline_ms: raw.deadline_ms,
        verification: raw.verification,
        result_summary,
        result_claim_count,
        result_artifact_count,
        result_evidence_count,
        artifact_library_asset_id: raw.artifact_library_asset_id,
        artifact_attachment_id: raw.artifact_attachment_id,
        artifact_coding_artifact_id: raw.artifact_coding_artifact_id,
        open_question_count,
        result_projection,
        updated_at_ms: raw.updated_at_ms,
    })
}

fn result_count(value: Option<&serde_json::Value>, key: &str) -> i64 {
    value
        .and_then(|value| value.get(key))
        .and_then(serde_json::Value::as_array)
        .map(|array| i64::try_from(array.len()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

fn result_strings(value: &serde_json::Value, key: &str) -> (Vec<String>, usize) {
    let Some(value) = value.get(key) else {
        return (Vec::new(), 0);
    };
    let Some(array) = value.as_array() else {
        return (Vec::new(), 1);
    };
    let mut omitted = array.len().saturating_sub(MAX_PROJECTION_ENTRIES);
    let strings = array
        .iter()
        .take(MAX_PROJECTION_ENTRIES)
        .filter_map(|entry| match entry.as_str() {
            Some(value) => Some(value.to_owned()),
            None => {
                omitted += 1;
                None
            }
        })
        .collect();
    (strings, omitted)
}

fn make_projection(
    item_id: &str,
    state: &str,
    verification: &str,
    result: &serde_json::Value,
) -> serde_json::Value {
    let (claims, claims_omitted) = result_strings(result, "claims");
    let (artifacts, artifacts_omitted) = result_strings(result, "artifacts");
    let (evidence, evidence_omitted) = result_strings(result, "evidence");
    let (open_questions, questions_omitted) = result_strings(result, "open_questions");
    let summary = result
        .get("summary")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let summary_omitted = usize::from(
        result
            .get("summary")
            .and_then(serde_json::Value::as_str)
            .is_none(),
    );
    let mut projection = ResultProjection {
        item_id: item_id.to_owned(),
        state: state.to_owned(),
        verification: verification.to_owned(),
        omitted_count: claims_omitted
            + artifacts_omitted
            + evidence_omitted
            + questions_omitted
            + summary_omitted,
        summary,
        claims,
        artifacts,
        evidence,
        open_questions,
    };
    while serde_json::to_vec(&projection)
        .map(|payload| payload.len() > MAX_RESULT_PROJECTION_BYTES)
        .unwrap_or(true)
    {
        let mut longest: Option<(usize, usize)> = None;
        for (field, value) in [
            (0, projection.summary.as_str()),
            (
                1,
                projection
                    .claims
                    .iter()
                    .map(String::as_str)
                    .max_by_key(|text| text.len())
                    .unwrap_or(""),
            ),
            (
                2,
                projection
                    .artifacts
                    .iter()
                    .map(String::as_str)
                    .max_by_key(|text| text.len())
                    .unwrap_or(""),
            ),
            (
                3,
                projection
                    .evidence
                    .iter()
                    .map(String::as_str)
                    .max_by_key(|text| text.len())
                    .unwrap_or(""),
            ),
            (
                4,
                projection
                    .open_questions
                    .iter()
                    .map(String::as_str)
                    .max_by_key(|text| text.len())
                    .unwrap_or(""),
            ),
        ] {
            let length = value.chars().count();
            if length > longest.map_or(0, |(_, longest_length)| longest_length) {
                longest = Some((field, length));
            }
        }
        let Some((field, length)) = longest else {
            break;
        };
        let replacement = if length > 1 { length / 2 } else { 0 };
        match field {
            0 => projection.summary = projection.summary.chars().take(replacement).collect(),
            1 => shorten_longest(&mut projection.claims, replacement),
            2 => shorten_longest(&mut projection.artifacts, replacement),
            3 => shorten_longest(&mut projection.evidence, replacement),
            _ => shorten_longest(&mut projection.open_questions, replacement),
        }
        projection.omitted_count = projection.omitted_count.saturating_add(1);
    }
    serde_json::to_value(projection).unwrap_or(serde_json::Value::Null)
}

fn shorten_longest(values: &mut [String], replacement_len: usize) {
    if let Some(value) = values.iter_mut().max_by_key(|value| value.len()) {
        *value = value.chars().take(replacement_len).collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AgentPatch, AgentRecord, NewAgent};
    use rusqlite::params;
    use tempfile::TempDir;

    struct Fixture {
        _directory: TempDir,
        store: Store,
        root: AgentRecord,
        first: AgentRecord,
        second: AgentRecord,
    }

    async fn fixture() -> Fixture {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(directory.path().join("owner-work-items.sqlite"))
            .await
            .unwrap();
        let bot = store
            .create_bot(Some("Owner work-item fixture".into()))
            .await
            .unwrap();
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
                    slot_budget: Some(4),
                    daily_token_budget: Some(20_000),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let first = make_lead(&store, &root, "First lead").await;
        let second = make_lead(&store, &root, "Second lead").await;
        Fixture {
            _directory: directory,
            store,
            root,
            first,
            second,
        }
    }

    async fn make_lead(store: &Store, root: &AgentRecord, name: &str) -> AgentRecord {
        store
            .create_agent(NewAgent {
                kind: "lead".into(),
                parent_agent_id: root.id.clone(),
                lifetime: "persistent".into(),
                name: name.into(),
                instructions: Some("Owner queue fixture.".into()),
                slot_budget: 1,
                daily_token_budget: 0,
                model_connection_id: None,
                model_id: None,
            })
            .await
            .unwrap()
    }

    async fn seed_group(store: &Store, id: &str, lead_id: &str, title: &str) {
        let id = id.to_owned();
        let lead_id = lead_id.to_owned();
        let title = title.to_owned();
        store
            .call(move |connection| {
                connection.execute(
                    "INSERT INTO task_groups(id,lead_agent_id,title,goal,state,priority,budget_tokens,spent_tokens,created_at_ms,updated_at_ms) VALUES(?1,?2,?3,'Fixture group goal','active',3,1000,0,1,1)",
                    params![id, lead_id, title],
                )?;
                Ok(())
            })
            .await
            .unwrap();
    }

    struct SeedItem {
        id: String,
        group_id: String,
        state: String,
        assignee_id: Option<String>,
        verification: String,
        updated_at_ms: i64,
        result_json: Option<String>,
    }

    async fn seed_items(store: &Store, rows: Vec<SeedItem>) {
        store
            .call(move |connection| {
                for item in rows {
                    connection.execute(
                        "INSERT INTO task_items(id,group_id,title,goal,acceptance,state,assignee_agent_id,budget_tokens,spent_tokens,verification,updated_at_ms,created_at_ms,result_json) VALUES(?1,?2,?1,'A concise goal summary','Acceptance evidence',?3,?4,100,20,?5,?6,?6,?7)",
                        params![item.id, item.group_id, item.state, item.assignee_id, item.verification, item.updated_at_ms, item.result_json],
                    )?;
                }
                Ok(())
            })
            .await
            .unwrap();
    }

    fn item(
        id: &str,
        group: &str,
        state: &str,
        assignee: Option<&str>,
        verification: &str,
        updated_at_ms: i64,
    ) -> SeedItem {
        SeedItem {
            id: id.into(),
            group_id: group.into(),
            state: state.into(),
            assignee_id: assignee.map(str::to_owned),
            verification: verification.into(),
            updated_at_ms,
            result_json: None,
        }
    }

    async fn setup_groups(fixture: &Fixture) {
        seed_group(
            &fixture.store,
            "group-first",
            &fixture.first.id,
            "First group",
        )
        .await;
        seed_group(
            &fixture.store,
            "group-second",
            &fixture.second.id,
            "Second group",
        )
        .await;
    }

    #[allow(clippy::too_many_arguments)]
    async fn list(
        fixture: &Fixture,
        root_id: &str,
        state: Option<&str>,
        assignee: Option<&str>,
        group: Option<&str>,
        verification: Option<&str>,
        cursor: Option<String>,
        limit: Option<usize>,
    ) -> (Vec<OwnerWorkItemRow>, Option<String>) {
        fixture
            .store
            .list_owner_work_items(
                root_id.into(),
                state.map(str::to_owned),
                assignee.map(str::to_owned),
                group.map(str::to_owned),
                verification.map(str::to_owned),
                cursor,
                limit,
            )
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn work_items_default_limit_is_25() {
        let fixture = fixture().await;
        setup_groups(&fixture).await;
        let rows = (0..30)
            .map(|index| {
                item(
                    &format!("default-{index:02}"),
                    "group-first",
                    "queued",
                    Some(&fixture.first.id),
                    "unverified",
                    index,
                )
            })
            .collect();
        seed_items(&fixture.store, rows).await;

        let (page, next_cursor) = list(
            &fixture,
            &fixture.root.id,
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .await;
        assert_eq!(page.len(), DEFAULT_LIMIT);
        assert!(next_cursor.is_some());
    }

    #[tokio::test]
    async fn work_items_limit_is_capped_at_100() {
        let fixture = fixture().await;
        setup_groups(&fixture).await;
        let rows = (0..120)
            .map(|index| {
                item(
                    &format!("maximum-{index:03}"),
                    "group-first",
                    "queued",
                    None,
                    "unverified",
                    index,
                )
            })
            .collect();
        seed_items(&fixture.store, rows).await;

        let (page, next_cursor) = list(
            &fixture,
            &fixture.root.id,
            None,
            None,
            None,
            None,
            None,
            Some(500),
        )
        .await;
        assert_eq!(page.len(), MAX_LIMIT);
        assert!(next_cursor.is_some());
    }

    #[tokio::test]
    async fn work_items_order_by_state_priority_then_updated_time_and_id() {
        let fixture = fixture().await;
        setup_groups(&fixture).await;
        seed_items(
            &fixture.store,
            vec![
                item(
                    "review-new",
                    "group-first",
                    "review",
                    None,
                    "unverified",
                    40,
                ),
                item(
                    "review-old",
                    "group-first",
                    "review",
                    None,
                    "unverified",
                    20,
                ),
                item("blocked", "group-first", "blocked", None, "unverified", 100),
                item("running", "group-first", "running", None, "unverified", 200),
                item("queued", "group-first", "queued", None, "unverified", 300),
                item("done", "group-first", "done", None, "verified", 999),
            ],
        )
        .await;

        let (page, _) = list(
            &fixture,
            &fixture.root.id,
            None,
            None,
            None,
            None,
            None,
            Some(100),
        )
        .await;
        let ids = page.iter().map(|row| row.id.as_str()).collect::<Vec<_>>();
        assert_eq!(
            ids,
            [
                "review-new",
                "review-old",
                "blocked",
                "running",
                "queued",
                "done"
            ]
        );
    }

    #[tokio::test]
    async fn work_items_cursor_pages_without_duplicates_or_gaps() {
        let fixture = fixture().await;
        setup_groups(&fixture).await;
        seed_items(
            &fixture.store,
            vec![
                item("page-a", "group-first", "review", None, "unverified", 10),
                item("page-b", "group-first", "review", None, "unverified", 10),
                item("page-c", "group-first", "review", None, "unverified", 9),
            ],
        )
        .await;

        let (first, cursor) = list(
            &fixture,
            &fixture.root.id,
            None,
            None,
            None,
            None,
            None,
            Some(2),
        )
        .await;
        let (second, next) = list(
            &fixture,
            &fixture.root.id,
            None,
            None,
            None,
            None,
            cursor,
            Some(2),
        )
        .await;
        assert_eq!(
            first.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
            ["page-a", "page-b"]
        );
        assert_eq!(
            second.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
            ["page-c"]
        );
        assert!(next.is_none());
    }

    #[tokio::test]
    async fn work_items_state_filter_excludes_nonmatching_rows() {
        let fixture = fixture().await;
        setup_groups(&fixture).await;
        seed_items(
            &fixture.store,
            vec![
                item(
                    "state-queued",
                    "group-first",
                    "queued",
                    None,
                    "unverified",
                    2,
                ),
                item("state-done", "group-first", "done", None, "verified", 1),
            ],
        )
        .await;
        let (page, _) = list(
            &fixture,
            &fixture.root.id,
            Some("queued"),
            None,
            None,
            None,
            None,
            None,
        )
        .await;
        assert_eq!(
            page.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
            ["state-queued"]
        );
    }

    #[tokio::test]
    async fn work_items_assignee_filter_excludes_nonmatching_rows() {
        let fixture = fixture().await;
        setup_groups(&fixture).await;
        seed_items(
            &fixture.store,
            vec![
                item(
                    "assignee-first",
                    "group-first",
                    "queued",
                    Some(&fixture.first.id),
                    "unverified",
                    2,
                ),
                item(
                    "assignee-second",
                    "group-first",
                    "queued",
                    Some(&fixture.second.id),
                    "unverified",
                    1,
                ),
            ],
        )
        .await;
        let (page, _) = list(
            &fixture,
            &fixture.root.id,
            None,
            Some(&fixture.first.id),
            None,
            None,
            None,
            None,
        )
        .await;
        assert_eq!(
            page.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
            ["assignee-first"]
        );
    }

    #[tokio::test]
    async fn work_items_group_filter_excludes_nonmatching_rows() {
        let fixture = fixture().await;
        setup_groups(&fixture).await;
        seed_items(
            &fixture.store,
            vec![
                item(
                    "group-first-item",
                    "group-first",
                    "queued",
                    None,
                    "unverified",
                    2,
                ),
                item(
                    "group-second-item",
                    "group-second",
                    "queued",
                    None,
                    "unverified",
                    1,
                ),
            ],
        )
        .await;
        let (page, _) = list(
            &fixture,
            &fixture.root.id,
            None,
            None,
            Some("group-first"),
            None,
            None,
            None,
        )
        .await;
        assert_eq!(
            page.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
            ["group-first-item"]
        );
    }

    #[tokio::test]
    async fn work_items_verification_filter_excludes_nonmatching_rows() {
        let fixture = fixture().await;
        setup_groups(&fixture).await;
        seed_items(
            &fixture.store,
            vec![
                item(
                    "verification-verified",
                    "group-first",
                    "done",
                    None,
                    "verified",
                    2,
                ),
                item(
                    "verification-open",
                    "group-first",
                    "review",
                    None,
                    "unverified",
                    1,
                ),
            ],
        )
        .await;
        let (page, _) = list(
            &fixture,
            &fixture.root.id,
            None,
            None,
            None,
            Some("verified"),
            None,
            None,
        )
        .await;
        assert_eq!(
            page.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
            ["verification-verified"]
        );
    }

    #[tokio::test]
    async fn work_items_only_include_the_requested_agent_subtree() {
        let fixture = fixture().await;
        setup_groups(&fixture).await;
        seed_items(
            &fixture.store,
            vec![
                item("in-subtree", "group-first", "queued", None, "unverified", 2),
                item(
                    "outside-subtree",
                    "group-second",
                    "queued",
                    None,
                    "unverified",
                    1,
                ),
            ],
        )
        .await;
        let (page, _) = list(
            &fixture,
            &fixture.first.id,
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .await;
        assert_eq!(
            page.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
            ["in-subtree"]
        );
    }

    #[tokio::test]
    async fn work_items_result_projection_stays_within_12_kibibytes() {
        let fixture = fixture().await;
        setup_groups(&fixture).await;
        let mut work_item = item(
            "large-projection",
            "group-first",
            "review",
            None,
            "unverified",
            1,
        );
        let repeated = vec!["claim detail ".repeat(40); 16];
        work_item.result_json = Some(
            serde_json::json!({
                "summary": "s".repeat(16 * 1024),
                "claims": repeated,
                "artifacts": vec!["artifact"; 16],
                "evidence": vec!["evidence"; 16],
                "open_questions": vec!["question"; 16]
            })
            .to_string(),
        );
        seed_items(&fixture.store, vec![work_item]).await;

        let (page, _) = list(
            &fixture,
            &fixture.root.id,
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .await;
        let projection = page[0].result_projection.as_ref().unwrap();
        assert!(serde_json::to_vec(projection).unwrap().len() <= MAX_RESULT_PROJECTION_BYTES);
        assert!(projection["omitted_count"].as_u64().unwrap() > 0);
    }

    #[tokio::test]
    async fn work_items_project_bounded_result_counts_and_artifacts() {
        let fixture = fixture().await;
        setup_groups(&fixture).await;
        let mut work_item = item("projected", "group-first", "review", None, "unverified", 1);
        work_item.result_json = Some(
            r#"{"summary":"Ready","claims":["claim"],"artifacts":["asset"],"evidence":["proof"],"open_questions":["question"]}"#.into(),
        );
        seed_items(&fixture.store, vec![work_item]).await;
        let (page, _) = list(
            &fixture,
            &fixture.root.id,
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .await;
        let row = &page[0];
        assert_eq!(row.result_summary.as_deref(), Some("Ready"));
        assert_eq!(
            (
                row.result_claim_count,
                row.result_artifact_count,
                row.result_evidence_count,
                row.open_question_count
            ),
            (1, 1, 1, 1)
        );
        assert_eq!(row.result_projection.as_ref().unwrap()["summary"], "Ready");
        assert_eq!(row.budget_spent_tokens, 20);
        assert_eq!(row.budget_remaining_tokens, 80);
    }

    /// A014: the plan's scale fixture. One thousand work items and ten
    /// thousand events must still answer one bounded page inside the
    /// documented latency bound, and the page must never grow past its cap.
    #[tokio::test]
    async fn work_items_stay_bounded_and_fast_with_a_thousand_items() {
        let fixture = fixture().await;
        setup_groups(&fixture).await;
        let assignee = fixture.first.id.clone();
        let rows: Vec<SeedItem> = (0..1000)
            .map(|index| {
                item(
                    &format!("scale-{index:04}"),
                    "group-first",
                    if index % 3 == 0 { "queued" } else { "review" },
                    Some(assignee.as_str()),
                    "unverified",
                    1_000 + index as i64,
                )
            })
            .collect();
        seed_items(&fixture.store, rows).await;
        fixture
            .store
            .call(|connection| {
                for index in 0..10_000i64 {
                    connection.execute(
                        "INSERT INTO task_events(id,group_id,item_id,agent_id,kind,body,created_at_ms) VALUES(?1,'group-first',NULL,NULL,'note','A fixture event',?2)",
                        params![format!("scale-event-{index:06}"), 1 + index],
                    )?;
                }
                Ok(())
            })
            .await
            .unwrap();

        let started = std::time::Instant::now();
        let (page, cursor) = list(
            &fixture,
            &fixture.first.id,
            None,
            None,
            None,
            None,
            None,
            Some(25),
        )
        .await;
        let elapsed = started.elapsed();
        assert_eq!(page.len(), 25);
        assert!(cursor.is_some());
        assert!(
            elapsed.as_millis() < 750,
            "a bounded page over a thousand items took {elapsed:?}"
        );

        let (capped, _) = list(
            &fixture,
            &fixture.first.id,
            None,
            None,
            None,
            None,
            None,
            Some(1000),
        )
        .await;
        assert_eq!(capped.len(), 100);
    }
}
