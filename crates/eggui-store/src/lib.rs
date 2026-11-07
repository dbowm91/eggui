//! SQLite conversation, branch, generation run, and event journal storage.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use eggui_core::{
    ConversationSummary, GENERATION_EVENT_VERSION, GenerationEvent, GenerationEventKind,
    MessageRecord, RunRecord, RunStatus,
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::Deserialize;
use serde::Serialize;
use sha2::{Digest, Sha256};
use tokio::task;
use uuid::Uuid;

pub const SCHEMA_VERSION: i64 = 8;
const CHECKPOINT_BYTES: usize = 4096;
const MAX_EVENT_REPLAY: usize = 500;
const MAX_EVENT_BYTES: usize = 64 * 1024;
const MAX_GENERATED_OUTPUT_BYTES: usize = 2 * 1024 * 1024;
const MAX_ACTIVE_RUNS: i64 = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreError(pub String);

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for StoreError {}
impl From<rusqlite::Error> for StoreError {
    fn from(_: rusqlite::Error) -> Self {
        Self("SQLite operation failed.".into())
    }
}

#[derive(Debug, Clone)]
pub struct BeginRun {
    pub conversation_id: String,
    pub user_content: String,
    pub tool: Option<String>,
    pub attachments: Vec<serde_json::Value>,
    pub evidence_ids: Vec<String>,
    pub model_connection_id: String,
    pub model_id: String,
}

#[derive(Debug, Clone)]
pub struct StartedRun {
    pub user_message: MessageRecord,
    pub run: RunRecord,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConversationDetail {
    pub conversation: ConversationSummary,
    pub messages: Vec<MessageRecord>,
    pub branches: Vec<BranchRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BranchRecord {
    pub id: String,
    pub conversation_id: String,
    pub name: String,
    pub tip_message_id: Option<String>,
    pub created_at_ms: i64,
    pub parent_branch_id: Option<String>,
    pub fork_message_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchResult {
    pub message_id: String,
    pub conversation_id: String,
    pub conversation_title: String,
    pub branch_id: String,
    pub branch_name: String,
    pub role: String,
    pub snippet: String,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FolderRecord {
    pub id: String,
    pub name: String,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ConversationDraft {
    pub conversation_id: String,
    pub content: String,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WebEvidence {
    pub id: String,
    pub conversation_id: String,
    pub title: String,
    pub url: String,
    pub snippet: String,
    pub trust: String,
    pub content_snapshot: Option<String>,
    pub snapshot_sha256: Option<String>,
    pub created_at_ms: i64,
    pub fetched_at_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortableConversation {
    pub conversation: ConversationSummary,
    pub title_is_manual: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FolderAssignment {
    pub conversation_id: String,
    pub folder_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportData {
    pub format_version: u32,
    pub conversations: Vec<PortableConversation>,
    pub branches: Vec<BranchRecord>,
    pub messages: Vec<MessageRecord>,
    pub runs: Vec<RunRecord>,
    pub events: Vec<GenerationEvent>,
    pub folders: Vec<FolderRecord>,
    pub folder_assignments: Vec<FolderAssignment>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportBundle {
    pub format_version: u32,
    pub sha256: String,
    pub data: ExportData,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportMode {
    Merge,
    Replace,
}

#[derive(Debug, Clone, Serialize)]
pub struct ImportPreview {
    pub conversations: usize,
    pub branches: usize,
    pub messages: usize,
    pub runs: usize,
    pub existing_id_conflicts: usize,
}

#[derive(Debug, Clone)]
pub struct AppendResult {
    pub inserted: bool,
    pub run: RunRecord,
}

#[derive(Debug, Clone)]
pub struct Store {
    path: PathBuf,
}

impl Store {
    pub async fn open(path: impl Into<PathBuf>) -> Result<Self, StoreError> {
        let path = path.into();
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            ensure_private_dir(parent)
                .map_err(|_| StoreError("Cannot prepare private data directory.".into()))?;
        }
        let migration_path = path.clone();
        task::spawn_blocking(move || initialize(&migration_path))
            .await
            .map_err(|_| StoreError("Store initialization task failed.".into()))??;
        set_private_file(&path)
            .map_err(|_| StoreError("Cannot secure conversation database.".into()))?;
        let store = Self { path };
        store.recover_incomplete_runs().await?;
        Ok(store)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub async fn integrity_check(&self) -> Result<bool, StoreError> {
        self.call(|connection| {
            let result: String =
                connection.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
            Ok(result == "ok")
        })
        .await
    }

    pub async fn web_search_enabled(&self) -> Result<bool, StoreError> {
        self.call(|connection| {
            let value: Option<String> = connection
                .query_row(
                    "SELECT value FROM app_settings WHERE key='web_search_enabled'",
                    [],
                    |row| row.get(0),
                )
                .optional()?;
            Ok(value.as_deref() != Some("0"))
        })
        .await
    }

    pub async fn set_web_search_enabled(&self, enabled: bool) -> Result<(), StoreError> {
        self.call(move |connection| {
            connection.execute(
                "INSERT INTO app_settings(key,value) VALUES('web_search_enabled',?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                [if enabled { "1" } else { "0" }],
            )?;
            Ok(())
        })
        .await
    }

    pub async fn create_conversation(&self) -> Result<ConversationSummary, StoreError> {
        self.call(|connection| {
            let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let now = now_ms();
            let conversation_id = Uuid::new_v4().to_string();
            let branch_id = Uuid::new_v4().to_string();
            transaction.execute("INSERT INTO conversations(id,title,created_at_ms,updated_at_ms,selected_branch_id,archived,pinned,instructions,model_web_search) VALUES(?1,'New conversation',?2,?2,?3,0,0,NULL,1)", params![conversation_id, now, branch_id])?;
            transaction.execute("INSERT INTO branches(id,conversation_id,name,tip_message_id,created_at_ms) VALUES(?1,?2,'Main',NULL,?3)", params![branch_id, conversation_id, now])?;
            transaction.commit()?;
            Ok(ConversationSummary { id: conversation_id, title: "New conversation".into(), created_at_ms: now, updated_at_ms: now, selected_branch_id: branch_id, archived: false, pinned: false, folder_id:None, folder_name:None, instructions:None, model_web_search:true })
        }).await
    }

    pub async fn list_conversations(
        &self,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<ConversationSummary>, StoreError> {
        self.list_conversations_filtered(limit, offset, false).await
    }

    pub async fn list_conversations_filtered(
        &self,
        limit: usize,
        offset: usize,
        include_archived: bool,
    ) -> Result<Vec<ConversationSummary>, StoreError> {
        let limit = limit.clamp(1, 100) as i64;
        let offset = offset.min(1_000_000) as i64;
        self.call(move |connection| {
            let mut statement = connection.prepare("SELECT id,title,created_at_ms,updated_at_ms,selected_branch_id,archived,pinned,(SELECT folder_id FROM conversation_folders WHERE conversation_id=conversations.id),(SELECT f.name FROM conversation_folders cf JOIN folders f ON f.id=cf.folder_id WHERE cf.conversation_id=conversations.id),instructions,model_web_search FROM conversations WHERE (?1 OR archived=0) ORDER BY pinned DESC,updated_at_ms DESC LIMIT ?2 OFFSET ?3")?;
            let rows = statement.query_map(params![include_archived,limit,offset], row_conversation)?;
            rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
        }).await
    }

    pub async fn search_messages(
        &self,
        query: String,
        limit: usize,
        offset: usize,
        include_archived: bool,
    ) -> Result<Vec<SearchResult>, StoreError> {
        if query.len() > 512 {
            return Err(StoreError("Search query must be at most 512 bytes.".into()));
        }
        let Some(query) = escape_fts_query(&query) else {
            return Ok(Vec::new());
        };
        let limit = limit.clamp(1, 50) as i64;
        let offset = offset.min(1_000_000) as i64;
        self.call(move |connection| {
            let mut statement = connection.prepare("SELECT f.message_id,f.conversation_id,c.title,f.branch_id,b.name,f.role,snippet(message_fts,5,'[',']','…',14),m.created_at_ms FROM message_fts f JOIN conversations c ON c.id=f.conversation_id JOIN branches b ON b.id=f.branch_id JOIN messages m ON m.id=f.message_id WHERE message_fts MATCH ?1 AND (?2 OR c.archived=0) ORDER BY bm25(message_fts),m.created_at_ms DESC LIMIT ?3 OFFSET ?4")?;
            let rows = statement.query_map(params![query,include_archived,limit,offset], |row| Ok(SearchResult { message_id:row.get(0)?,conversation_id:row.get(1)?,conversation_title:row.get(2)?,branch_id:row.get(3)?,branch_name:row.get(4)?,role:row.get(5)?,snippet:row.get(6)?,created_at_ms:row.get(7)? }))?;
            rows.collect::<Result<Vec<_>,_>>().map_err(Into::into)
        }).await
    }

    pub async fn rebuild_search_index(&self) -> Result<(), StoreError> {
        self.call(|connection| {
            let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            transaction.execute("DELETE FROM message_fts", [])?;
            transaction.execute("INSERT INTO message_fts(message_id,conversation_id,branch_id,role,title,content) SELECT m.id,m.conversation_id,m.branch_id,m.role,CASE WHEN m.id=(SELECT first_message.id FROM messages first_message WHERE first_message.conversation_id=m.conversation_id ORDER BY first_message.created_at_ms,first_message.id LIMIT 1) THEN c.title ELSE '' END,coalesce((SELECT group_concat(json_extract(j.value,'$.text'),' ') FROM json_each(m.content_json) j),'') FROM messages m JOIN conversations c ON c.id=m.conversation_id", [])?;
            transaction.commit()?;
            Ok(())
        }).await
    }

    pub async fn update_conversation_organization(
        &self,
        id: String,
        pinned: Option<bool>,
        archived: Option<bool>,
        folder_id: Option<Option<String>>,
    ) -> Result<bool, StoreError> {
        self.call(move |connection| {
            let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let exists: bool = transaction.query_row("SELECT EXISTS(SELECT 1 FROM conversations WHERE id=?1)", [&id], |row| row.get(0))?;
            if !exists { return Ok(false); }
            if let Some(pinned) = pinned { transaction.execute("UPDATE conversations SET pinned=?2,updated_at_ms=?3 WHERE id=?1", params![id,pinned,now_ms()])?; }
            if let Some(archived) = archived { transaction.execute("UPDATE conversations SET archived=?2,updated_at_ms=?3 WHERE id=?1", params![id,archived,now_ms()])?; }
            if let Some(folder_id) = folder_id {
                transaction.execute("DELETE FROM conversation_folders WHERE conversation_id=?1", [&id])?;
                if let Some(folder_id) = folder_id {
                    transaction.execute("INSERT INTO conversation_folders(conversation_id,folder_id) VALUES(?1,?2)", params![id,folder_id]).map_err(|_| StoreError("Folder was not found.".into()))?;
                }
            }
            transaction.commit()?;
            Ok(true)
        }).await
    }

    pub async fn list_folders(&self) -> Result<Vec<FolderRecord>, StoreError> {
        self.call(|connection| {
            let mut statement = connection.prepare(
                "SELECT id,name,created_at_ms FROM folders ORDER BY name COLLATE NOCASE,id",
            )?;
            statement
                .query_map([], |row| {
                    Ok(FolderRecord {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        created_at_ms: row.get(2)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()
                .map_err(Into::into)
        })
        .await
    }

    pub async fn create_folder(&self, name: String) -> Result<FolderRecord, StoreError> {
        let name = name.trim().to_owned();
        if name.is_empty() || name.len() > 80 {
            return Err(StoreError("Folder name must contain 1 to 80 bytes.".into()));
        }
        self.call(move |connection| {
            let folder = FolderRecord {
                id: Uuid::new_v4().to_string(),
                name,
                created_at_ms: now_ms(),
            };
            connection
                .execute(
                    "INSERT INTO folders(id,name,created_at_ms) VALUES(?1,?2,?3)",
                    params![folder.id, folder.name, folder.created_at_ms],
                )
                .map_err(|_| StoreError("A folder with that name already exists.".into()))?;
            Ok(folder)
        })
        .await
    }

    pub async fn save_draft(
        &self,
        conversation_id: String,
        content: String,
    ) -> Result<ConversationDraft, StoreError> {
        if content.len() > 1024 * 1024 {
            return Err(StoreError("Draft exceeds the 1 MiB limit.".into()));
        }
        self.call(move |connection| {
            let now = now_ms();
            connection.execute("INSERT INTO conversation_drafts(conversation_id,content,updated_at_ms) VALUES(?1,?2,?3) ON CONFLICT(conversation_id) DO UPDATE SET content=excluded.content,updated_at_ms=excluded.updated_at_ms", params![conversation_id,content,now])?;
            Ok(ConversationDraft { conversation_id,content,updated_at_ms:now })
        }).await
    }

    pub async fn get_draft(
        &self,
        conversation_id: String,
    ) -> Result<Option<ConversationDraft>, StoreError> {
        self.call(move |connection| Ok(connection.query_row("SELECT conversation_id,content,updated_at_ms FROM conversation_drafts WHERE conversation_id=?1", [&conversation_id], |row| Ok(ConversationDraft { conversation_id:row.get(0)?,content:row.get(1)?,updated_at_ms:row.get(2)? })).optional()?)).await
    }

    pub async fn clear_draft(&self, conversation_id: String) -> Result<(), StoreError> {
        self.call(move |connection| {
            connection.execute(
                "DELETE FROM conversation_drafts WHERE conversation_id=?1",
                [&conversation_id],
            )?;
            Ok(())
        })
        .await
    }

    pub async fn export_bundle(&self) -> Result<ExportBundle, StoreError> {
        self.call(|connection| {
            let transaction = connection.unchecked_transaction()?;
            let mut conversations_stmt = transaction.prepare("SELECT c.id,c.title,c.created_at_ms,c.updated_at_ms,c.selected_branch_id,c.archived,c.pinned,(SELECT folder_id FROM conversation_folders WHERE conversation_id=c.id),(SELECT f.name FROM conversation_folders cf JOIN folders f ON f.id=cf.folder_id WHERE cf.conversation_id=c.id),c.instructions,c.model_web_search,c.title_is_manual FROM conversations c ORDER BY c.created_at_ms,c.id")?;
            let conversations = conversations_stmt.query_map([], |row| Ok(PortableConversation { conversation:row_conversation(row)?,title_is_manual:row.get::<_,i64>(11)? != 0 }))?.collect::<Result<Vec<_>,_>>()?;
            drop(conversations_stmt);
            let mut branches_stmt = transaction.prepare("SELECT id,conversation_id,name,tip_message_id,created_at_ms,parent_branch_id,fork_message_id FROM branches ORDER BY created_at_ms,id")?;
            let branches = branches_stmt.query_map([], row_branch)?.collect::<Result<Vec<_>,_>>()?;
            drop(branches_stmt);
            let mut messages_stmt = transaction.prepare("SELECT id,conversation_id,branch_id,parent_id,role,content_json,created_at_ms FROM messages ORDER BY created_at_ms,id")?;
            let messages = messages_stmt.query_map([], row_message)?.collect::<Result<Vec<_>,_>>()?;
            drop(messages_stmt);
            let mut run_ids_stmt = transaction.prepare("SELECT id FROM runs ORDER BY created_at_ms,id")?;
            let run_ids = run_ids_stmt.query_map([], |row| row.get::<_,String>(0))?.collect::<Result<Vec<_>,_>>()?;
            drop(run_ids_stmt);
            let mut runs = Vec::with_capacity(run_ids.len());
            for run_id in run_ids { runs.push(load_run(&transaction, &run_id)?.ok_or_else(|| StoreError("Stored run disappeared during export.".into()))?); }
            let mut events_stmt = transaction.prepare("SELECT event_json FROM run_events ORDER BY run_id,sequence")?;
            let events = events_stmt.query_map([], |row| row.get::<_,String>(0))?.map(|row| serde_json::from_str(&row?).map_err(|_| rusqlite::Error::InvalidQuery)).collect::<Result<Vec<GenerationEvent>,_>>()?;
            drop(events_stmt);
            let mut folders_stmt = transaction.prepare("SELECT id,name,created_at_ms FROM folders ORDER BY name,id")?;
            let folders = folders_stmt.query_map([], |row| Ok(FolderRecord { id:row.get(0)?,name:row.get(1)?,created_at_ms:row.get(2)? }))?.collect::<Result<Vec<_>,_>>()?;
            drop(folders_stmt);
            let mut assignments_stmt = transaction.prepare("SELECT conversation_id,folder_id FROM conversation_folders ORDER BY conversation_id")?;
            let folder_assignments = assignments_stmt.query_map([], |row| Ok(FolderAssignment { conversation_id:row.get(0)?,folder_id:row.get(1)? }))?.collect::<Result<Vec<_>,_>>()?;
            drop(assignments_stmt);
            transaction.commit()?;
            let format_version = if events.iter().any(|event| {
                matches!(
                    event.event,
                    GenerationEventKind::ToolCallsReady { .. }
                        | GenerationEventKind::ToolActivity { .. }
                )
            }) {
                2
            } else {
                1
            };
            let data = ExportData { format_version,conversations,branches,messages,runs,events,folders,folder_assignments };
            let sha256 = checksum(&data)?;
            Ok(ExportBundle { format_version,sha256,data })
        }).await
    }

    pub async fn import_bundle(
        &self,
        bundle: ExportBundle,
        mode: ImportMode,
        dry_run: bool,
    ) -> Result<ImportPreview, StoreError> {
        let mut preview = validate_export(&bundle)?;
        let encoded = serde_json::to_vec(&bundle)
            .map_err(|_| StoreError("Cannot validate import data.".into()))?;
        if encoded.len() > 32 * 1024 * 1024 {
            return Err(StoreError("Import exceeds the 32 MiB limit.".into()));
        }
        let data = bundle.data;
        if dry_run {
            preview.existing_id_conflicts = self
                .call(move |connection| {
                    validate_attachment_availability(connection, &data.messages)?;
                    let mut count = 0;
                    for conversation in &data.conversations {
                        let exists: bool = connection.query_row(
                            "SELECT EXISTS(SELECT 1 FROM conversations WHERE id=?1)",
                            [&conversation.conversation.id],
                            |row| row.get(0),
                        )?;
                        if exists {
                            count += 1;
                        }
                    }
                    Ok(count)
                })
                .await?;
            return Ok(preview);
        }
        self.call(move |connection| {
            let transaction=connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            transaction.execute_batch("PRAGMA defer_foreign_keys=ON")?;
            validate_attachment_availability(&transaction, &data.messages)?;
            if mode==ImportMode::Replace {
                let active:i64=transaction.query_row("SELECT count(*) FROM runs WHERE status IN ('queued','streaming')",[],|row|row.get(0))?;
                if active>0 { return Err(StoreError("Stop active generations before replacing local conversations.".into())); }
                transaction.execute("DELETE FROM conversations",[])?;
                transaction.execute("DELETE FROM folders",[])?;
            }
            let mut folder_ids=read_id_set(&transaction,"folders")?;
            let mut folder_map=HashMap::new();
            for folder in &data.folders {
                let existing:Option<String>=transaction.query_row("SELECT id FROM folders WHERE name=?1",[&folder.name],|row|row.get(0)).optional()?;
                let id=existing.unwrap_or_else(||remap_id(&folder.id,&mut folder_ids));
                folder_ids.insert(id.clone());
                folder_map.insert(folder.id.clone(),id.clone());
                if transaction.query_row::<String,_,_>("SELECT name FROM folders WHERE id=?1",[&id],|row|row.get(0)).optional()?.is_none() {
                    transaction.execute("INSERT INTO folders(id,name,created_at_ms) VALUES(?1,?2,?3)",params![id,folder.name,folder.created_at_ms])?;
                }
            }
            let mut conversation_ids=read_id_set(&transaction,"conversations")?;
            let mut conversation_map=HashMap::new();
            for portable in &data.conversations { conversation_map.insert(portable.conversation.id.clone(),remap_id(&portable.conversation.id,&mut conversation_ids)); }
            let mut branch_ids=read_id_set(&transaction,"branches")?;
            let mut branch_map=HashMap::new();
            for branch in &data.branches { branch_map.insert(branch.id.clone(),remap_id(&branch.id,&mut branch_ids)); }
            let mut message_ids=read_id_set(&transaction,"messages")?;
            let mut message_map=HashMap::new();
            for message in &data.messages { message_map.insert(message.id.clone(),remap_id(&message.id,&mut message_ids)); }
            let mut run_ids=read_id_set(&transaction,"runs")?;
            let mut run_map=HashMap::new();
            for run in &data.runs { run_map.insert(run.id.clone(),remap_id(&run.id,&mut run_ids)); }
            for portable in &data.conversations {
                let c=&portable.conversation;
                let id=&conversation_map[&c.id];
                let selected=&branch_map[&c.selected_branch_id];
                let instructions = c.instructions.as_deref().filter(|value| !value.is_empty());
                let model_web_search = i64::from(c.model_web_search);
                transaction.execute("INSERT INTO conversations(id,title,created_at_ms,updated_at_ms,selected_branch_id,archived,pinned,instructions,model_web_search,title_is_manual) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",params![id,c.title,c.created_at_ms,c.updated_at_ms,selected,c.archived,c.pinned,instructions,model_web_search,portable.title_is_manual])?;
            }
            let mut pending_branches=data.branches.clone();
            let mut inserted_branches=HashSet::new();
            while !pending_branches.is_empty() {
                let count_before=pending_branches.len();
                let mut remain=Vec::new();
                for branch in pending_branches {
                    if branch.parent_branch_id.as_ref().is_some_and(|id| !inserted_branches.contains(id)) { remain.push(branch); continue; }
                    let id=&branch_map[&branch.id];
                    transaction.execute("INSERT INTO branches(id,conversation_id,name,tip_message_id,created_at_ms,parent_branch_id,fork_message_id) VALUES(?1,?2,?3,?4,?5,?6,?7)",params![id,conversation_map[&branch.conversation_id],branch.name,branch.tip_message_id.as_ref().map(|value|message_map[value].clone()),branch.created_at_ms,branch.parent_branch_id.as_ref().map(|value|branch_map[value].clone()),branch.fork_message_id.as_ref().map(|value|message_map[value].clone())])?;
                    inserted_branches.insert(branch.id);
                }
                if remain.len()==count_before { return Err(StoreError("Branch ancestry in import is cyclic or incomplete.".into())); }
                pending_branches=remain;
            }
            let mut pending_messages=data.messages.clone();
            let mut inserted_messages=HashSet::new();
            while !pending_messages.is_empty() {
                let count_before=pending_messages.len();
                let mut remain=Vec::new();
                for message in pending_messages {
                    if message.parent_id.as_ref().is_some_and(|id| !inserted_messages.contains(id)) { remain.push(message); continue; }
                    let id=&message_map[&message.id];
                    transaction.execute("INSERT INTO messages(id,conversation_id,branch_id,parent_id,role,content_json,created_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7)",params![id,conversation_map[&message.conversation_id],branch_map[&message.branch_id],message.parent_id.as_ref().map(|value|message_map[value].clone()),message.role,message.content_json,message.created_at_ms])?;
                    for attachment_id in message_attachment_ids(&message.content_json)? {
                        transaction.execute("INSERT INTO message_attachments(message_id,attachment_id) VALUES(?1,?2)", params![id, attachment_id])?;
                    }
                    inserted_messages.insert(message.id);
                }
                if remain.len()==count_before { return Err(StoreError("Message ancestry in import is cyclic or incomplete.".into())); }
                pending_messages=remain;
            }
            for portable in &data.conversations {
                if let Some(folder_id)=portable.conversation.folder_id.as_ref().and_then(|id|folder_map.get(id)) {
                    transaction.execute("INSERT INTO conversation_folders(conversation_id,folder_id) VALUES(?1,?2)",params![conversation_map[&portable.conversation.id],folder_id])?;
                }
            }
            for run in &data.runs {
                let status=match &run.status { RunStatus::Queued|RunStatus::Streaming=>"interrupted",status=>status.as_str() };
                let last_sequence=run.last_sequence+u64::from(matches!(run.status,RunStatus::Queued|RunStatus::Streaming));
                let instructions_snapshot = run.instructions_snapshot.as_deref();
                transaction.execute("INSERT INTO runs(id,conversation_id,branch_id,parent_message_id,model_connection_id,model_id,status,last_sequence,partial_text,partial_reasoning,checkpoint_sequence,instructions_snapshot,created_at_ms,updated_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)",params![run_map[&run.id],conversation_map[&run.conversation_id],branch_map[&run.branch_id],run.parent_message_id.as_ref().map(|id|message_map[id].clone()),run.model_connection_id,run.model_id,status,last_sequence as i64,run.partial_text,run.partial_reasoning,last_sequence as i64,instructions_snapshot,run.created_at_ms,run.updated_at_ms])?;
            }
            let mut imported_events=data.events.clone();
            for run in &data.runs { if matches!(run.status,RunStatus::Queued|RunStatus::Streaming) { imported_events.push(GenerationEvent { version:GENERATION_EVENT_VERSION,run_id:run.id.clone(),sequence:run.last_sequence+1,event:GenerationEventKind::Interrupted }); } }
            for event in imported_events {
                let run_id=&run_map[&event.run_id];
                let terminal=matches!(&event.event,GenerationEventKind::Completed{..}|GenerationEventKind::Cancelled|GenerationEventKind::Failed{..}|GenerationEventKind::Interrupted);
                let encoded=serde_json::to_string(&GenerationEvent { run_id:run_id.clone(),..event.clone() }).map_err(|_|StoreError("Cannot encode imported event.".into()))?;
                transaction.execute("INSERT INTO run_events(run_id,sequence,version,event_json,terminal,created_at_ms) VALUES(?1,?2,?3,?4,?5,?6)",params![run_id,event.sequence as i64,event.version,encoded,terminal,now_ms()])?;
            }
            for assignment in &data.folder_assignments { transaction.execute("INSERT OR REPLACE INTO conversation_folders(conversation_id,folder_id) VALUES(?1,?2)",params![conversation_map[&assignment.conversation_id],folder_map[&assignment.folder_id]])?; }
            transaction.commit()?;
            Ok(preview)
        }).await
    }

    pub async fn get_conversation(
        &self,
        id: String,
    ) -> Result<Option<ConversationDetail>, StoreError> {
        self.call(move |connection| {
            let conversation = connection.query_row("SELECT id,title,created_at_ms,updated_at_ms,selected_branch_id,archived,pinned,(SELECT folder_id FROM conversation_folders WHERE conversation_id=conversations.id),(SELECT f.name FROM conversation_folders cf JOIN folders f ON f.id=cf.folder_id WHERE cf.conversation_id=conversations.id),instructions,model_web_search FROM conversations WHERE id=?1", [&id], row_conversation).optional()?;
            let Some(conversation) = conversation else { return Ok(None) };
            let mut statement = connection.prepare("WITH RECURSIVE chain(id,parent_id,conversation_id,branch_id,role,content_json,created_at_ms,depth) AS (SELECT id,parent_id,conversation_id,branch_id,role,content_json,created_at_ms,0 FROM messages WHERE id=(SELECT tip_message_id FROM branches WHERE id=?1) UNION ALL SELECT m.id,m.parent_id,m.conversation_id,m.branch_id,m.role,m.content_json,m.created_at_ms,c.depth+1 FROM messages m JOIN chain c ON m.id=c.parent_id) SELECT id,conversation_id,branch_id,parent_id,role,content_json,created_at_ms FROM chain ORDER BY depth DESC")?;
            let rows = statement.query_map([&conversation.selected_branch_id], row_message)?;
            let messages = rows.collect::<Result<Vec<_>, _>>()?;
            let mut branches_stmt = connection.prepare("SELECT id,conversation_id,name,tip_message_id,created_at_ms,parent_branch_id,fork_message_id FROM branches WHERE conversation_id=?1 ORDER BY created_at_ms,id")?;
            let branches = branches_stmt.query_map([&id], row_branch)?.collect::<Result<Vec<_>, _>>()?;
            Ok(Some(ConversationDetail { conversation, messages, branches }))
        }).await
    }

    /// Load history for an explicit branch. Generation uses the branch captured
    /// by the run, even if the user switches the visible branch mid-stream.
    pub async fn get_conversation_branch(
        &self,
        id: String,
        branch_id: String,
    ) -> Result<Option<ConversationDetail>, StoreError> {
        self.call(move |connection| {
            let mut conversation = connection.query_row("SELECT id,title,created_at_ms,updated_at_ms,selected_branch_id,archived,pinned,(SELECT folder_id FROM conversation_folders WHERE conversation_id=conversations.id),(SELECT f.name FROM conversation_folders cf JOIN folders f ON f.id=cf.folder_id WHERE cf.conversation_id=conversations.id),instructions,model_web_search FROM conversations WHERE id=?1 AND EXISTS(SELECT 1 FROM branches WHERE id=?2 AND conversation_id=?1)", params![id,branch_id], row_conversation).optional()?;
            let Some(mut summary) = conversation.take() else { return Ok(None) };
            summary.selected_branch_id = branch_id.clone();
            let mut statement = connection.prepare("WITH RECURSIVE chain(id,parent_id,conversation_id,branch_id,role,content_json,created_at_ms,depth) AS (SELECT id,parent_id,conversation_id,branch_id,role,content_json,created_at_ms,0 FROM messages WHERE id=(SELECT tip_message_id FROM branches WHERE id=?1) UNION ALL SELECT m.id,m.parent_id,m.conversation_id,m.branch_id,m.role,m.content_json,m.created_at_ms,c.depth+1 FROM messages m JOIN chain c ON m.id=c.parent_id) SELECT id,conversation_id,branch_id,parent_id,role,content_json,created_at_ms FROM chain ORDER BY depth DESC")?;
            let messages = statement.query_map([&branch_id], row_message)?.collect::<Result<Vec<_>, _>>()?;
            let mut branches_stmt = connection.prepare("SELECT id,conversation_id,name,tip_message_id,created_at_ms,parent_branch_id,fork_message_id FROM branches WHERE conversation_id=?1 ORDER BY created_at_ms,id")?;
            let branches = branches_stmt.query_map([&id], row_branch)?.collect::<Result<Vec<_>, _>>()?;
            Ok(Some(ConversationDetail { conversation:summary, messages, branches }))
        }).await
    }

    pub async fn rename_conversation(&self, id: String, title: String) -> Result<bool, StoreError> {
        if title.trim().is_empty() || title.len() > 160 {
            return Err(StoreError("Title must be between 1 and 160 bytes.".into()));
        }
        self.call(move |connection| {
            Ok(connection.execute(
                "UPDATE conversations SET title=?2,title_is_manual=1,updated_at_ms=?3 WHERE id=?1",
                params![id, title.trim(), now_ms()],
            )? == 1)
        })
        .await
    }

    /// Patch conversation metadata. `instructions: Some(s)` applies after trim; empty clears the column.
    /// `None` for a field means leave it unchanged.
    pub async fn patch_conversation(
        &self,
        id: String,
        title: Option<String>,
        instructions: Option<String>,
        model_web_search: Option<bool>,
    ) -> Result<Option<ConversationSummary>, StoreError> {
        if title
            .as_ref()
            .is_some_and(|t| t.trim().is_empty() || t.len() > 160)
        {
            return Err(StoreError("Title must be between 1 and 160 bytes.".into()));
        }
        if let Some(text) = &instructions {
            let trimmed = text.trim();
            if !trimmed.is_empty() && trimmed.len() > 8000 {
                return Err(StoreError(
                    "Instructions must be at most 8000 bytes after trimming.".into(),
                ));
            }
        }
        self.call(move |connection| {
            let exists: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM conversations WHERE id=?1)",
                [&id],
                |row| row.get(0),
            )?;
            if !exists {
                return Ok(None);
            }
            let now = now_ms();
            if let Some(title) = title {
                connection.execute(
                    "UPDATE conversations SET title=?2,title_is_manual=1,updated_at_ms=?3 WHERE id=?1",
                    params![id, title.trim(), now],
                )?;
            }
            if let Some(text) = instructions {
                let trimmed = text.trim();
                let value: Option<&str> = if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed)
                };
                connection.execute(
                    "UPDATE conversations SET instructions=?2,updated_at_ms=?3 WHERE id=?1",
                    params![id, value, now],
                )?;
            }
            if let Some(flag) = model_web_search {
                connection.execute(
                    "UPDATE conversations SET model_web_search=?2,updated_at_ms=?3 WHERE id=?1",
                    params![id, i64::from(flag), now],
                )?;
            }
            let conversation = connection.query_row("SELECT id,title,created_at_ms,updated_at_ms,selected_branch_id,archived,pinned,(SELECT folder_id FROM conversation_folders WHERE conversation_id=conversations.id),(SELECT f.name FROM conversation_folders cf JOIN folders f ON f.id=cf.folder_id WHERE cf.conversation_id=conversations.id),instructions,model_web_search FROM conversations WHERE id=?1", [&id], row_conversation)?;
            Ok(Some(conversation))
        })
        .await
    }

    pub async fn select_branch(
        &self,
        conversation_id: String,
        branch_id: String,
    ) -> Result<bool, StoreError> {
        self.call(move |connection| {
            Ok(connection.execute("UPDATE conversations SET selected_branch_id=?2,updated_at_ms=?3 WHERE id=?1 AND EXISTS(SELECT 1 FROM branches WHERE id=?2 AND conversation_id=?1)", params![conversation_id,branch_id,now_ms()])? == 1)
        }).await
    }

    pub async fn edit_message(
        &self,
        conversation_id: String,
        message_id: String,
        content: String,
        tool: Option<String>,
    ) -> Result<BranchRecord, StoreError> {
        if content.trim().is_empty()
            || content.len() > 1024 * 1024
            || tool.as_deref().is_some_and(|tool| tool != "deepresearch")
        {
            return Err(StoreError(
                "Edited message must contain 1 to 1,048,576 bytes.".into(),
            ));
        }
        self.call(move |connection| {
            let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let (role,parent_id,source_branch): (String,Option<String>,String) = transaction.query_row("SELECT role,parent_id,branch_id FROM messages WHERE id=?1 AND conversation_id=?2", params![message_id,conversation_id], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?))).optional()?.ok_or_else(|| StoreError("Message was not found.".into()))?;
            if role != "user" { return Err(StoreError("Only user messages can be edited.".into())); }
            let count: i64 = transaction.query_row("SELECT count(*) FROM branches WHERE conversation_id=?1", [&conversation_id], |row| row.get(0))?;
            let now = now_ms();
            let branch_id = Uuid::new_v4().to_string();
            let name = format!("Edit {}", count);
            transaction.execute("INSERT INTO branches(id,conversation_id,name,tip_message_id,created_at_ms,parent_branch_id,fork_message_id) VALUES(?1,?2,?3,?4,?5,?6,?7)", params![branch_id,conversation_id,name,parent_id,now,source_branch,message_id])?;
            let new_message_id = Uuid::new_v4().to_string();
            let mut parts = vec![serde_json::json!({ "type":"text", "text": content })];
            if let Some(tool) = tool.as_deref() {
                parts.push(serde_json::json!({ "type":"tool", "name": tool }));
            }
            let content_json = serde_json::Value::Array(parts).to_string();
            transaction.execute("INSERT INTO messages(id,conversation_id,branch_id,parent_id,role,content_json,created_at_ms) VALUES(?1,?2,?3,?4,'user',?5,?6)", params![new_message_id,conversation_id,branch_id,parent_id,content_json,now])?;
            transaction.execute("UPDATE branches SET tip_message_id=?2 WHERE id=?1", params![branch_id,new_message_id])?;
            transaction.execute("UPDATE conversations SET selected_branch_id=?2,updated_at_ms=?3 WHERE id=?1", params![conversation_id,branch_id,now])?;
            transaction.commit()?;
            Ok(BranchRecord { id:branch_id,conversation_id,name,tip_message_id:Some(new_message_id),created_at_ms:now,parent_branch_id:Some(source_branch),fork_message_id:Some(message_id) })
        }).await
    }

    /// Copy the selected branch up to `message_id` into a fresh conversation.
    /// The new conversation starts on a single Main branch without run history,
    /// while preserving messages, attachments, conversation instructions, and
    /// web evidence needed to render existing citations.
    pub async fn branch_message_to_new_conversation(
        &self,
        message_id: String,
    ) -> Result<ConversationSummary, StoreError> {
        self.call(move |connection| {
            let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let (source_conversation_id, source_title, instructions, model_web_search): (
                String,
                String,
                Option<String>,
                i64,
            ) = transaction
                .query_row(
                    "SELECT c.id,c.title,c.instructions,c.model_web_search FROM messages m JOIN conversations c ON c.id=m.conversation_id WHERE m.id=?1",
                    [&message_id],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                )
                .optional()?
                .ok_or_else(|| StoreError("Message was not found.".into()))?;
            let chain = {
                let mut statement = transaction.prepare(
                    "WITH RECURSIVE chain(id,parent_id,role,content_json,created_at_ms,depth) AS (SELECT id,parent_id,role,content_json,created_at_ms,0 FROM messages WHERE id=?1 UNION ALL SELECT m.id,m.parent_id,m.role,m.content_json,m.created_at_ms,c.depth+1 FROM messages m JOIN chain c ON m.id=c.parent_id) SELECT id,parent_id,role,content_json,created_at_ms FROM chain ORDER BY depth DESC",
                )?;
                statement
                    .query_map([&message_id], |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, Option<String>>(1)?,
                            row.get::<_, String>(2)?,
                            row.get::<_, String>(3)?,
                            row.get::<_, i64>(4)?,
                        ))
                    })?
                    .collect::<Result<Vec<_>, _>>()?
            };
            if chain.is_empty() {
                return Err(StoreError("Message chain is empty.".into()));
            }
            let now = now_ms();
            let conversation_id = Uuid::new_v4().to_string();
            let branch_id = Uuid::new_v4().to_string();
            let title = format!("{source_title} (branch)")
                .chars()
                .take(160)
                .collect::<String>();
            transaction.execute(
                "INSERT INTO conversations(id,title,created_at_ms,updated_at_ms,selected_branch_id,archived,pinned,instructions,model_web_search,title_is_manual) VALUES(?1,?2,?3,?3,?4,0,0,?5,?6,1)",
                params![
                    conversation_id,
                    title,
                    now,
                    branch_id,
                    instructions,
                    model_web_search
                ],
            )?;
            transaction.execute(
                "INSERT INTO branches(id,conversation_id,name,tip_message_id,created_at_ms) VALUES(?1,?2,'Main',NULL,?3)",
                params![branch_id, conversation_id, now],
            )?;
            let mut new_tip = None;
            for (old_id, _parent_id, role, content_json, created_at_ms) in chain {
                let new_id = Uuid::new_v4().to_string();
                transaction.execute(
                    "INSERT INTO messages(id,conversation_id,branch_id,parent_id,role,content_json,created_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7)",
                    params![
                        new_id,
                        conversation_id,
                        branch_id,
                        new_tip,
                        role,
                        content_json,
                        created_at_ms
                    ],
                )?;
                transaction.execute(
                    "INSERT INTO message_attachments(message_id,attachment_id) SELECT ?2,attachment_id FROM message_attachments WHERE message_id=?1",
                    params![old_id, new_id],
                )?;
                new_tip = Some(new_id);
            }
            transaction.execute(
                "UPDATE branches SET tip_message_id=?2 WHERE id=?1",
                params![branch_id, new_tip],
            )?;
            transaction.execute(
                "INSERT INTO web_evidence(id,conversation_id,title,url,snippet,trust,content_snapshot,snapshot_sha256,created_at_ms,fetched_at_ms) SELECT id,?2,title,url,snippet,trust,content_snapshot,snapshot_sha256,created_at_ms,fetched_at_ms FROM web_evidence WHERE conversation_id=?1",
                params![source_conversation_id, conversation_id],
            )?;
            transaction.commit()?;
            Ok(ConversationSummary {
                id: conversation_id,
                title,
                created_at_ms: now,
                updated_at_ms: now,
                selected_branch_id: branch_id,
                archived: false,
                pinned: false,
                folder_id: None,
                folder_name: None,
                instructions,
                model_web_search: model_web_search != 0,
            })
        })
        .await
    }

    pub async fn regenerate_message(
        &self,
        message_id: String,
        model_connection_id: String,
        model_id: String,
    ) -> Result<RunRecord, StoreError> {
        self.call(move |connection| {
            let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let (conversation_id,source_branch,parent_id,role): (String,String,Option<String>,String) = transaction.query_row("SELECT conversation_id,branch_id,parent_id,role FROM messages WHERE id=?1", [&message_id], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?))).optional()?.ok_or_else(|| StoreError("Message was not found.".into()))?;
            if role != "assistant" { return Err(StoreError("Only assistant messages can be regenerated.".into())); }
            let prompt_id = parent_id.ok_or_else(|| StoreError("Assistant message has no prompt to regenerate.".into()))?;
            let active: bool = transaction.query_row("SELECT EXISTS(SELECT 1 FROM runs WHERE conversation_id=?1 AND status IN ('queued','streaming'))", [&conversation_id], |row| row.get(0))?;
            if active { return Err(StoreError("This conversation already has an active generation.".into())); }
            let active_count: i64 = transaction.query_row("SELECT count(*) FROM runs WHERE status IN ('queued','streaming')", [], |row| row.get(0))?;
            if active_count >= MAX_ACTIVE_RUNS { return Err(StoreError("EggUI has reached its active generation limit.".into())); }
            let count: i64 = transaction.query_row("SELECT count(*) FROM branches WHERE conversation_id=?1", [&conversation_id], |row| row.get(0))?;
            let now = now_ms();
            let branch_id = Uuid::new_v4().to_string();
            let name = format!("Regenerate {}", count);
            transaction.execute("INSERT INTO branches(id,conversation_id,name,tip_message_id,created_at_ms,parent_branch_id,fork_message_id) VALUES(?1,?2,?3,?4,?5,?6,?7)", params![branch_id,conversation_id,name,prompt_id,now,source_branch,message_id])?;
            let run_id = Uuid::new_v4().to_string();
            let instructions_snapshot: Option<String> = transaction
                .query_row(
                    "SELECT instructions FROM conversations WHERE id=?1",
                    [&conversation_id],
                    |row| row.get::<_, Option<String>>(0),
                )
                .ok()
                .flatten()
                .and_then(|raw| {
                    let trimmed = raw.trim();
                    (!trimmed.is_empty()).then(|| trimmed.to_owned())
                });
            transaction.execute("INSERT INTO runs(id,conversation_id,branch_id,parent_message_id,model_connection_id,model_id,status,last_sequence,partial_text,partial_reasoning,checkpoint_sequence,instructions_snapshot,created_at_ms,updated_at_ms) VALUES(?1,?2,?3,?4,?5,?6,'queued',0,'','',0,?7,?8,?8)", params![run_id,conversation_id,branch_id,prompt_id,model_connection_id,model_id,instructions_snapshot,now])?;
            transaction.execute("UPDATE conversations SET selected_branch_id=?2,updated_at_ms=?3 WHERE id=?1", params![conversation_id,branch_id,now])?;
            transaction.commit()?;
            Ok(RunRecord { id:run_id,conversation_id,branch_id,parent_message_id:Some(prompt_id),model_connection_id,model_id,status:RunStatus::Queued,last_sequence:0,partial_text:String::new(),partial_reasoning:String::new(),instructions_snapshot,created_at_ms:now,updated_at_ms:now })
        }).await
    }

    pub async fn generate_for_user_message(
        &self,
        message_id: String,
        model_connection_id: String,
        model_id: String,
    ) -> Result<RunRecord, StoreError> {
        self.call(move |connection| {
            let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let (conversation_id,branch_id,role): (String,String,String) = transaction.query_row("SELECT conversation_id,branch_id,role FROM messages WHERE id=?1", [&message_id], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?))).optional()?.ok_or_else(|| StoreError("Message was not found.".into()))?;
            if role != "user" { return Err(StoreError("Generation must start from a user message.".into())); }
            let active: bool = transaction.query_row("SELECT EXISTS(SELECT 1 FROM runs WHERE conversation_id=?1 AND status IN ('queued','streaming'))", [&conversation_id], |row| row.get(0))?;
            if active { return Err(StoreError("This conversation already has an active generation.".into())); }
            let active_count: i64 = transaction.query_row("SELECT count(*) FROM runs WHERE status IN ('queued','streaming')", [], |row| row.get(0))?;
            if active_count >= MAX_ACTIVE_RUNS { return Err(StoreError("EggUI has reached its active generation limit.".into())); }
            let now = now_ms();
            let run_id = Uuid::new_v4().to_string();
            let instructions_snapshot: Option<String> = transaction
                .query_row(
                    "SELECT instructions FROM conversations WHERE id=?1",
                    [&conversation_id],
                    |row| row.get::<_, Option<String>>(0),
                )
                .ok()
                .flatten()
                .and_then(|raw| {
                    let trimmed = raw.trim();
                    (!trimmed.is_empty()).then(|| trimmed.to_owned())
                });
            transaction.execute("INSERT INTO runs(id,conversation_id,branch_id,parent_message_id,model_connection_id,model_id,status,last_sequence,partial_text,partial_reasoning,checkpoint_sequence,instructions_snapshot,created_at_ms,updated_at_ms) VALUES(?1,?2,?3,?4,?5,?6,'queued',0,'','',0,?7,?8,?8)", params![run_id,conversation_id,branch_id,message_id,model_connection_id,model_id,instructions_snapshot,now])?;
            transaction.commit()?;
            Ok(RunRecord { id:run_id,conversation_id,branch_id,parent_message_id:Some(message_id),model_connection_id,model_id,status:RunStatus::Queued,last_sequence:0,partial_text:String::new(),partial_reasoning:String::new(),instructions_snapshot,created_at_ms:now,updated_at_ms:now })
        }).await
    }

    pub async fn delete_conversation(&self, id: String) -> Result<bool, StoreError> {
        self.call(move |connection| {
            Ok(connection.execute("DELETE FROM conversations WHERE id=?1", [&id])? == 1)
        })
        .await
    }

    pub async fn attachment_is_referenced(&self, id: String) -> Result<bool, StoreError> {
        self.call(move |connection| {
            Ok(connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM message_attachments WHERE attachment_id=?1)",
                [id],
                |row| row.get(0),
            )?)
        })
        .await
    }

    pub async fn register_attachment(
        &self,
        id: String,
        name: String,
        media_type: String,
        byte_length: usize,
        sha256: String,
    ) -> Result<(), StoreError> {
        self.call(move |connection| {
            connection.execute("INSERT INTO attachments(id,name,media_type,byte_length,sha256,created_at_ms) VALUES(?1,?2,?3,?4,?5,?6)", params![id,name,media_type,byte_length as i64,sha256,now_ms()])?;
            Ok(())
        }).await
    }

    pub async fn unregister_attachment(&self, id: String) -> Result<bool, StoreError> {
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let referenced: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM message_attachments WHERE attachment_id=?1)",
                [&id],
                |row| row.get(0),
            )?;
            if referenced {
                return Err(StoreError(
                    "Attachment is still referenced by conversation history.".into(),
                ));
            }
            let removed = tx.execute("DELETE FROM attachments WHERE id=?1", [&id])? == 1;
            tx.commit()?;
            Ok(removed)
        })
        .await
    }

    pub async fn save_web_evidence(&self, items: Vec<WebEvidence>) -> Result<(), StoreError> {
        self.call(move |connection| {
            let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            for item in items {
                tx.execute("INSERT INTO web_evidence(id,conversation_id,title,url,snippet,trust,created_at_ms) VALUES(?1,?2,?3,?4,?5,'external_untrusted',?6) ON CONFLICT(conversation_id,id) DO UPDATE SET title=excluded.title,url=excluded.url,snippet=excluded.snippet", params![item.id,item.conversation_id,item.title,item.url,item.snippet,item.created_at_ms])?;
            }
            tx.commit()?;
            Ok(())
        }).await
    }

    pub async fn insert_run_evidence(
        &self,
        run_id: String,
        conversation_id: String,
        evidence_id: String,
    ) -> Result<(), StoreError> {
        self.call(move |connection| {
            connection.execute(
                "INSERT OR IGNORE INTO run_evidence(run_id,conversation_id,evidence_id) VALUES(?1,?2,?3)",
                params![run_id, conversation_id, evidence_id],
            )?;
            Ok(())
        })
        .await
    }

    pub async fn list_web_evidence(
        &self,
        conversation_id: String,
    ) -> Result<Vec<WebEvidence>, StoreError> {
        self.call(move |connection| {
            let mut statement = connection.prepare("SELECT id,conversation_id,title,url,snippet,trust,content_snapshot,snapshot_sha256,created_at_ms,fetched_at_ms FROM web_evidence WHERE conversation_id=?1 ORDER BY created_at_ms,id")?;
            let rows = statement.query_map([conversation_id], |row| Ok(WebEvidence { id:row.get(0)?,conversation_id:row.get(1)?,title:row.get(2)?,url:row.get(3)?,snippet:row.get(4)?,trust:row.get(5)?,content_snapshot:row.get(6)?,snapshot_sha256:row.get(7)?,created_at_ms:row.get(8)?,fetched_at_ms:row.get(9)? }))?;
            Ok(rows.collect::<Result<Vec<_>,_>>()?)
        }).await
    }

    pub async fn fetch_web_evidence(
        &self,
        conversation_id: String,
        id: String,
        content: String,
        sha256: String,
        fetched_at_ms: i64,
    ) -> Result<bool, StoreError> {
        self.call(move |connection| Ok(connection.execute("UPDATE web_evidence SET content_snapshot=?3,snapshot_sha256=?4,fetched_at_ms=?5 WHERE conversation_id=?1 AND id=?2", params![conversation_id,id,content,sha256,fetched_at_ms])? == 1)).await
    }

    pub async fn run_web_evidence(&self, run_id: String) -> Result<Vec<WebEvidence>, StoreError> {
        self.call(move |connection| {
            let mut statement = connection.prepare("SELECT e.id,e.conversation_id,e.title,e.url,e.snippet,e.trust,e.content_snapshot,e.snapshot_sha256,e.created_at_ms,e.fetched_at_ms FROM web_evidence e JOIN run_evidence r ON r.conversation_id=e.conversation_id AND r.evidence_id=e.id WHERE r.run_id=?1 ORDER BY e.created_at_ms,e.id")?;
            let rows = statement.query_map([run_id], |row| Ok(WebEvidence { id:row.get(0)?,conversation_id:row.get(1)?,title:row.get(2)?,url:row.get(3)?,snippet:row.get(4)?,trust:row.get(5)?,content_snapshot:row.get(6)?,snapshot_sha256:row.get(7)?,created_at_ms:row.get(8)?,fetched_at_ms:row.get(9)? }))?;
            Ok(rows.collect::<Result<Vec<_>,_>>()?)
        }).await
    }

    pub async fn attachment_ids(&self) -> Result<HashSet<String>, StoreError> {
        self.call(move |connection| {
            let mut statement = connection.prepare("SELECT id FROM attachments")?;
            let ids = statement
                .query_map([], |row| row.get(0))?
                .collect::<Result<HashSet<String>, _>>()?;
            Ok(ids)
        })
        .await
    }

    pub async fn begin_run(&self, request: BeginRun) -> Result<StartedRun, StoreError> {
        if request.user_content.len() > 1024 * 1024
            || request
                .tool
                .as_deref()
                .is_some_and(|tool| tool != "deepresearch")
            || request.attachments.len() > 8
            || request.evidence_ids.len() > 5
            || request.model_id.trim().is_empty()
            || request.model_id.len() > 512
            || request.model_connection_id.len() > 128
        {
            return Err(StoreError(
                "Message or model selection exceeds its configured limit.".into(),
            ));
        }
        self.call(move |connection| {
            let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let branch_id: String = transaction.query_row("SELECT selected_branch_id FROM conversations WHERE id=?1", [&request.conversation_id], |row| row.get(0))?;
            let active: bool = transaction.query_row("SELECT EXISTS(SELECT 1 FROM runs WHERE conversation_id=?1 AND status IN ('queued','streaming'))", [&request.conversation_id], |row| row.get(0))?;
            if active { return Err(StoreError("This conversation already has an active generation.".into())); }
            let active_count: i64 = transaction.query_row("SELECT count(*) FROM runs WHERE status IN ('queued','streaming')", [], |row| row.get(0))?;
            if active_count >= MAX_ACTIVE_RUNS { return Err(StoreError("EggUI has reached its active generation limit.".into())); }
            let parent_message_id: Option<String> = transaction.query_row("SELECT tip_message_id FROM branches WHERE id=?1", [&branch_id], |row| row.get(0))?;
            let now = now_ms();
            let message_id = Uuid::new_v4().to_string();
            let title_candidate = first_text(&request.user_content);
            let mut parts = vec![serde_json::json!({ "type":"text", "text": request.user_content })];
            if let Some(tool) = request.tool.as_deref() {
                parts.push(serde_json::json!({ "type":"tool", "name": tool }));
            }
            parts.extend(request.attachments.iter().cloned());
            let content_json = serde_json::Value::Array(parts).to_string();
            transaction.execute("INSERT INTO messages(id,conversation_id,branch_id,parent_id,role,content_json,created_at_ms) VALUES(?1,?2,?3,?4,'user',?5,?6)", params![message_id, request.conversation_id, branch_id, parent_message_id, content_json, now])?;
            for part in &request.attachments {
                let attachment_id = part.get("attachment_id").and_then(serde_json::Value::as_str).ok_or_else(|| StoreError("Invalid attachment reference.".into()))?;
                transaction.execute("INSERT INTO message_attachments(message_id,attachment_id) VALUES(?1,?2)", params![message_id, attachment_id])?;
            }
            transaction.execute("UPDATE branches SET tip_message_id=?2 WHERE id=?1", params![branch_id, message_id])?;
            if !title_candidate.is_empty() {
                transaction.execute("UPDATE conversations SET title=substr(?2,1,80) WHERE id=?1 AND title='New conversation' AND title_is_manual=0", params![request.conversation_id, title_candidate])?;
            }
            let run_id = Uuid::new_v4().to_string();
            let instructions_snapshot: Option<String> = transaction
                .query_row(
                    "SELECT instructions FROM conversations WHERE id=?1",
                    [&request.conversation_id],
                    |row| row.get::<_, Option<String>>(0),
                )
                .ok()
                .flatten()
                .and_then(|raw| {
                    let trimmed = raw.trim();
                    (!trimmed.is_empty()).then(|| trimmed.to_owned())
                });
            transaction.execute("INSERT INTO runs(id,conversation_id,branch_id,parent_message_id,model_connection_id,model_id,status,last_sequence,partial_text,partial_reasoning,checkpoint_sequence,instructions_snapshot,created_at_ms,updated_at_ms) VALUES(?1,?2,?3,?4,?5,?6,'queued',0,'','',0,?7,?8,?8)", params![run_id, request.conversation_id, branch_id, message_id, request.model_connection_id, request.model_id,instructions_snapshot,now])?;
            for evidence_id in &request.evidence_ids {
                transaction.execute("INSERT INTO run_evidence(run_id,conversation_id,evidence_id) VALUES(?1,?2,?3)", params![run_id,request.conversation_id,evidence_id])?;
            }
            transaction.execute("UPDATE conversations SET updated_at_ms=?2 WHERE id=?1", params![request.conversation_id, now])?;
            transaction.commit()?;
            let user_message = MessageRecord { id: message_id, conversation_id: request.conversation_id.clone(), branch_id: branch_id.clone(), parent_id: parent_message_id, role: "user".into(), content_json, created_at_ms: now };
            let run = RunRecord { id: run_id, conversation_id: request.conversation_id, branch_id, parent_message_id: Some(user_message.id.clone()), model_connection_id: request.model_connection_id, model_id: request.model_id, status: RunStatus::Queued, last_sequence: 0, partial_text: String::new(), partial_reasoning: String::new(), instructions_snapshot, created_at_ms: now, updated_at_ms: now };
            Ok(StartedRun { user_message, run })
        }).await
    }

    pub async fn append_event(&self, event: GenerationEvent) -> Result<AppendResult, StoreError> {
        if event.version != GENERATION_EVENT_VERSION || event.sequence == 0 {
            return Err(StoreError(
                "Unsupported or invalid generation event.".into(),
            ));
        }
        self.call(move |connection| append_event_tx(connection, event))
            .await
    }

    /// Atomically stop an active run and append its terminal cancellation event.
    /// Repeated cancellation requests return the already terminal run unchanged.
    pub async fn cancel_run(&self, id: String) -> Result<RunRecord, StoreError> {
        self.call(move |connection| {
            let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let state: Option<(String, i64)> = transaction
                .query_row("SELECT status,last_sequence FROM runs WHERE id=?1", [&id], |row| Ok((row.get(0)?, row.get(1)?)))
                .optional()?;
            let Some((status, sequence)) = state else {
                return Err(StoreError("Generation run was not found.".into()));
            };
            if status == "queued" || status == "streaming" {
                let event = GenerationEvent {
                    version: GENERATION_EVENT_VERSION,
                    run_id: id.clone(),
                    sequence: (sequence as u64).saturating_add(1),
                    event: GenerationEventKind::Cancelled,
                };
                insert_event(&transaction, &event, true)?;
                let (partial_text, partial_reasoning) = content_since_checkpoint(&transaction, &id)?;
                transaction.execute(
                    "UPDATE runs SET status='cancelled',last_sequence=?2,partial_text=?3,partial_reasoning=?4,checkpoint_sequence=?2,updated_at_ms=?5 WHERE id=?1",
                    params![id, event.sequence as i64, partial_text, partial_reasoning, now_ms()],
                )?;
            }
            let run = load_run_tx(&transaction, &id)?
                .ok_or_else(|| StoreError("Generation run was not found.".into()))?;
            transaction.commit()?;
            Ok(run)
        }).await
    }

    pub async fn get_run(&self, id: String) -> Result<Option<RunRecord>, StoreError> {
        self.call(move |connection| load_run(connection, &id)).await
    }

    pub async fn active_conversation_ids(&self) -> Result<HashSet<String>, StoreError> {
        self.call(|connection| {
            let mut statement = connection.prepare(
                "SELECT DISTINCT conversation_id FROM runs WHERE status IN ('queued','streaming')",
            )?;
            let ids = statement
                .query_map([], |row| row.get(0))?
                .collect::<Result<HashSet<String>, _>>()?;
            Ok(ids)
        })
        .await
    }

    pub async fn latest_run_for_conversation(
        &self,
        conversation_id: String,
    ) -> Result<Option<RunRecord>, StoreError> {
        self.call(move |connection| {
            let id: Option<String> = connection
                .query_row(
                    "SELECT id FROM runs WHERE conversation_id=?1 AND branch_id=(SELECT selected_branch_id FROM conversations WHERE id=?1) ORDER BY created_at_ms DESC,id DESC LIMIT 1",
                    [&conversation_id],
                    |row| row.get(0),
                )
                .optional()?;
            match id { Some(id) => load_run(connection, &id), None => Ok(None) }
        })
        .await
    }

    pub async fn retry_run(&self, failed_run_id: String) -> Result<RunRecord, StoreError> {
        self.call(move |connection| {
            let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let prior: Option<(String,String,Option<String>,String,String,String)> = transaction.query_row(
                "SELECT conversation_id,branch_id,parent_message_id,model_connection_id,model_id,status FROM runs WHERE id=?1",
                [&failed_run_id],
                |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?,row.get(4)?,row.get(5)?)),
            ).optional()?;
            let Some((conversation_id,branch_id,parent_message_id,connection_id,model_id,status)) = prior else {
                return Err(StoreError("Generation run was not found.".into()));
            };
            if status != "failed" || parent_message_id.is_none() {
                return Err(StoreError("Only a failed run with a user message can be retried.".into()));
            }
            let active: bool = transaction.query_row("SELECT EXISTS(SELECT 1 FROM runs WHERE conversation_id=?1 AND status IN ('queued','streaming'))", [&conversation_id], |row| row.get(0))?;
            if active { return Err(StoreError("This conversation already has an active generation.".into())); }
            let active_count: i64 = transaction.query_row("SELECT count(*) FROM runs WHERE status IN ('queued','streaming')", [], |row| row.get(0))?;
            if active_count >= MAX_ACTIVE_RUNS { return Err(StoreError("EggUI has reached its active generation limit.".into())); }
            let now = now_ms();
            let run_id = Uuid::new_v4().to_string();
            let instructions_snapshot: Option<String> = transaction
                .query_row(
                    "SELECT instructions_snapshot FROM runs WHERE id=?1",
                    [&failed_run_id],
                    |row| row.get::<_, Option<String>>(0),
                )
                .optional()?
                .flatten();
            transaction.execute("INSERT INTO runs(id,conversation_id,branch_id,parent_message_id,model_connection_id,model_id,status,last_sequence,partial_text,partial_reasoning,checkpoint_sequence,instructions_snapshot,created_at_ms,updated_at_ms) VALUES(?1,?2,?3,?4,?5,?6,'queued',0,'','',0,?7,?8,?8)", params![run_id,conversation_id,branch_id,parent_message_id,connection_id,model_id,instructions_snapshot,now])?;
            transaction.execute("UPDATE conversations SET updated_at_ms=?2 WHERE id=?1", params![conversation_id,now])?;
            transaction.commit()?;
            Ok(RunRecord { id:run_id,conversation_id,branch_id,parent_message_id,model_connection_id:connection_id,model_id,status:RunStatus::Queued,last_sequence:0,partial_text:String::new(),partial_reasoning:String::new(),instructions_snapshot,created_at_ms:now,updated_at_ms:now })
        }).await
    }

    pub async fn events_after(
        &self,
        id: String,
        after: u64,
        limit: usize,
    ) -> Result<Vec<GenerationEvent>, StoreError> {
        let after = after.min(i64::MAX as u64) as i64;
        let limit = limit.clamp(1, MAX_EVENT_REPLAY) as i64;
        self.call(move |connection| {
            let mut statement = connection.prepare("SELECT event_json FROM run_events WHERE run_id=?1 AND sequence>?2 ORDER BY sequence LIMIT ?3")?;
            let rows = statement.query_map(params![id, after, limit], |row| row.get::<_, String>(0))?;
            rows.map(|row| serde_json::from_str(&row?).map_err(|_| rusqlite::Error::InvalidQuery)).collect::<Result<Vec<_>, _>>().map_err(Into::into)
        }).await
    }

    pub async fn recover_incomplete_runs(&self) -> Result<(), StoreError> {
        self.call(|connection| {
            let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let mut statement = transaction.prepare("SELECT id,last_sequence FROM runs WHERE status IN ('queued','streaming')")?;
            let stale = statement.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)))?.collect::<Result<Vec<_>, _>>()?;
            drop(statement);
            for (id, sequence) in stale {
                let next = sequence + 1;
                let event = GenerationEvent { version: GENERATION_EVENT_VERSION, run_id: id.clone(), sequence: next as u64, event: GenerationEventKind::Interrupted };
                insert_event(&transaction, &event, true)?;
                let (partial_text, partial_reasoning) = content_since_checkpoint(&transaction, &id)?;
                transaction.execute("UPDATE runs SET status='interrupted',last_sequence=?2,partial_text=?3,partial_reasoning=?4,checkpoint_sequence=?2,updated_at_ms=?5 WHERE id=?1", params![id, next, partial_text, partial_reasoning, now_ms()])?;
            }
            transaction.commit()?;
            Ok(())
        }).await
    }

    async fn call<T, F>(&self, operation: F) -> Result<T, StoreError>
    where
        T: Send + 'static,
        F: FnOnce(&mut Connection) -> Result<T, StoreError> + Send + 'static,
    {
        let path = self.path.clone();
        task::spawn_blocking(move || {
            let mut connection = open_connection(&path)?;
            operation(&mut connection)
        })
        .await
        .map_err(|_| StoreError("Store worker task failed.".into()))?
    }
}

fn initialize(path: &Path) -> Result<(), StoreError> {
    let mut connection = open_connection(path)?;
    connection.pragma_update(None, "journal_mode", "WAL")?;
    connection.pragma_update(None, "synchronous", "FULL")?;
    let version: i64 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version > SCHEMA_VERSION {
        return Err(StoreError(
            "Conversation database is newer than this EggUI version.".into(),
        ));
    }
    if version < SCHEMA_VERSION {
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut migrated = version;
        if migrated == 0 {
            transaction.execute_batch(include_str!("../migrations/0001_initial.sql"))?;
            migrated = 1;
        }
        if migrated == 1 {
            transaction.execute_batch(include_str!("../migrations/0002_message_branches.sql"))?;
            migrated = 2;
        }
        if migrated == 2 {
            transaction.execute_batch(include_str!(
                "../migrations/0003_search_organization_drafts.sql"
            ))?;
            migrated = 3;
        }
        if migrated == 3 {
            transaction.execute_batch(include_str!("../migrations/0004_attachments.sql"))?;
            migrated = 4;
        }
        if migrated == 4 {
            transaction.execute_batch(include_str!("../migrations/0005_web_evidence.sql"))?;
            migrated = 5;
        }
        if migrated == 5 {
            transaction.execute_batch(include_str!(
                "../migrations/0006_conversation_instructions.sql"
            ))?;
            migrated = 6;
        }
        if migrated == 6 {
            transaction.execute_batch(include_str!(
                "../migrations/0007_run_instructions_snapshot.sql"
            ))?;
            migrated = 7;
        }
        if migrated == 7 {
            transaction
                .execute_batch(include_str!("../migrations/0008_web_search_defaults.sql"))?;
            migrated = 8;
        }
        if migrated != SCHEMA_VERSION {
            return Err(StoreError(
                "No migration path exists for this database schema.".into(),
            ));
        }
        transaction.commit()?;
    }
    Ok(())
}

fn open_connection(path: &Path) -> Result<Connection, StoreError> {
    let connection = Connection::open(path)?;
    connection.busy_timeout(std::time::Duration::from_secs(5))?;
    connection.pragma_update(None, "foreign_keys", "ON")?;
    connection.pragma_update(None, "secure_delete", "ON")?;
    Ok(connection)
}

fn append_event_tx(
    connection: &mut Connection,
    event: GenerationEvent,
) -> Result<AppendResult, StoreError> {
    if event.run_id.is_empty() || event.run_id.len() > 128 {
        return Err(StoreError("Invalid run identifier.".into()));
    }
    let encoded = serde_json::to_string(&event)
        .map_err(|_| StoreError("Cannot encode generation event.".into()))?;
    if encoded.len() > MAX_EVENT_BYTES {
        return Err(StoreError(
            "Generation event exceeded its size limit.".into(),
        ));
    }
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let state: Option<(String, i64)> = transaction
        .query_row(
            "SELECT status,last_sequence FROM runs WHERE id=?1",
            [&event.run_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let Some((status, last_sequence)) = state else {
        return Err(StoreError("Generation run was not found.".into()));
    };
    if event.sequence <= last_sequence as u64 {
        let stored: Option<String> = transaction
            .query_row(
                "SELECT event_json FROM run_events WHERE run_id=?1 AND sequence=?2",
                params![event.run_id, event.sequence as i64],
                |row| row.get(0),
            )
            .optional()?;
        if stored.as_deref()
            == Some(
                serde_json::to_string(&event)
                    .map_err(|_| StoreError("Cannot encode generation event.".into()))?
                    .as_str(),
            )
        {
            let run = load_run_tx(&transaction, &event.run_id)?
                .ok_or_else(|| StoreError("Generation run was not found.".into()))?;
            return Ok(AppendResult {
                inserted: false,
                run,
            });
        }
        return Err(StoreError(
            "Generation event sequence was already used.".into(),
        ));
    }
    if event.sequence != (last_sequence as u64).saturating_add(1) {
        return Err(StoreError(
            "Generation event sequence is not contiguous.".into(),
        ));
    }
    if matches!(
        status.as_str(),
        "completed" | "cancelled" | "failed" | "interrupted"
    ) {
        return Err(StoreError("Generation run is already terminal.".into()));
    }
    let terminal = is_terminal_event(&event.event);
    insert_event(&transaction, &event, terminal)?;

    let next_status = match event.event {
        GenerationEventKind::Completed { .. } => RunStatus::Completed,
        GenerationEventKind::Cancelled => RunStatus::Cancelled,
        GenerationEventKind::Failed { .. } => RunStatus::Failed,
        GenerationEventKind::Interrupted => RunStatus::Interrupted,
        _ => RunStatus::Streaming,
    };
    // Validate output from the last bounded checkpoint plus this small journal
    // window. The event log remains the source for replay.
    let (full_text, full_reasoning) = match content_since_checkpoint(&transaction, &event.run_id) {
        Ok(content) => content,
        Err(error) if error.0 == "Generation output exceeded the configured limit." => {
            transaction.execute(
                "DELETE FROM run_events WHERE run_id=?1 AND sequence=?2",
                params![event.run_id, event.sequence as i64],
            )?;
            let failure = GenerationEvent {
                version: GENERATION_EVENT_VERSION,
                run_id: event.run_id.clone(),
                sequence: event.sequence,
                event: GenerationEventKind::Failed {
                    code: "generation_output_too_large".into(),
                    message: "The generated response exceeded EggUI's output limit.".into(),
                },
            };
            insert_event(&transaction, &failure, true)?;
            let (partial_text, partial_reasoning) =
                content_since_checkpoint(&transaction, &event.run_id)?;
            transaction.execute("UPDATE runs SET status='failed',last_sequence=?2,partial_text=?3,partial_reasoning=?4,checkpoint_sequence=?2,updated_at_ms=?5 WHERE id=?1", params![event.run_id, event.sequence as i64, partial_text, partial_reasoning, now_ms()])?;
            transaction.commit()?;
            let run = load_run(connection, &event.run_id)?
                .ok_or_else(|| StoreError("Generation run was not found.".into()))?;
            return Ok(AppendResult {
                inserted: true,
                run,
            });
        }
        Err(error) => return Err(error),
    };
    let checkpoint = terminal
        || should_checkpoint(
            &transaction,
            &event,
            full_text.len().saturating_add(full_reasoning.len()),
        )?;
    let (checkpoint_text, checkpoint_reasoning) = if checkpoint {
        (full_text.clone(), full_reasoning.clone())
    } else {
        (String::new(), String::new())
    };

    if terminal {
        if let GenerationEventKind::Completed { .. } = event.event {
            commit_assistant_message(&transaction, &event.run_id, &checkpoint_text)?;
        }
        transaction.execute("UPDATE runs SET status=?2,last_sequence=?3,partial_text=?4,partial_reasoning=?5,checkpoint_sequence=?3,updated_at_ms=?6 WHERE id=?1", params![event.run_id, next_status.as_str(), event.sequence as i64, checkpoint_text, checkpoint_reasoning, now_ms()])?;
    } else if checkpoint {
        transaction.execute("UPDATE runs SET status=?2,last_sequence=?3,partial_text=?4,partial_reasoning=?5,checkpoint_sequence=?3,updated_at_ms=?6 WHERE id=?1", params![event.run_id, next_status.as_str(), event.sequence as i64, checkpoint_text, checkpoint_reasoning, now_ms()])?;
    } else {
        transaction.execute(
            "UPDATE runs SET status=?2,last_sequence=?3,updated_at_ms=?4 WHERE id=?1",
            params![
                event.run_id,
                next_status.as_str(),
                event.sequence as i64,
                now_ms()
            ],
        )?;
    }
    transaction.commit()?;
    let run = load_run(connection, &event.run_id)?
        .ok_or_else(|| StoreError("Generation run was not found.".into()))?;
    Ok(AppendResult {
        inserted: true,
        run,
    })
}

fn is_terminal_event(event: &GenerationEventKind) -> bool {
    matches!(
        event,
        GenerationEventKind::Completed { .. }
            | GenerationEventKind::Cancelled
            | GenerationEventKind::Failed { .. }
            | GenerationEventKind::Interrupted
    )
}

fn insert_event(
    transaction: &rusqlite::Transaction<'_>,
    event: &GenerationEvent,
    terminal: bool,
) -> Result<(), StoreError> {
    let json = serde_json::to_string(event)
        .map_err(|_| StoreError("Cannot encode generation event.".into()))?;
    if json.len() > MAX_EVENT_BYTES {
        return Err(StoreError(
            "Generation event exceeded its size limit.".into(),
        ));
    }
    transaction.execute("INSERT INTO run_events(run_id,sequence,version,event_json,terminal,created_at_ms) VALUES(?1,?2,?3,?4,?5,?6)", params![event.run_id, event.sequence as i64, event.version, json, i64::from(terminal), now_ms()])?;
    Ok(())
}

fn should_checkpoint(
    transaction: &rusqlite::Transaction<'_>,
    event: &GenerationEvent,
    output_bytes: usize,
) -> Result<bool, StoreError> {
    let (checkpoint_sequence, partial_bytes): (i64, usize) = transaction.query_row("SELECT checkpoint_sequence,length(CAST(partial_text AS BLOB))+length(CAST(partial_reasoning AS BLOB)) FROM runs WHERE id=?1", [&event.run_id], |row| Ok((row.get(0)?, row.get(1)?)))?;
    Ok(
        event.sequence.saturating_sub(checkpoint_sequence as u64) >= 16
            || output_bytes.saturating_sub(partial_bytes) >= CHECKPOINT_BYTES,
    )
}

fn content_since_checkpoint(
    transaction: &rusqlite::Transaction<'_>,
    run_id: &str,
) -> Result<(String, String), StoreError> {
    let (checkpoint_sequence, mut text, mut reasoning): (i64, String, String) = transaction
        .query_row(
            "SELECT checkpoint_sequence,partial_text,partial_reasoning FROM runs WHERE id=?1",
            [run_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
    let mut statement = transaction.prepare(
        "SELECT event_json FROM run_events WHERE run_id=?1 AND sequence>?2 ORDER BY sequence",
    )?;
    let rows = statement.query_map(params![run_id, checkpoint_sequence], |row| {
        row.get::<_, String>(0)
    })?;
    for row in rows {
        let event: GenerationEvent = serde_json::from_str(&row?)
            .map_err(|_| StoreError("Stored generation event is invalid.".into()))?;
        match event.event {
            GenerationEventKind::TextDelta { text: delta } => text.push_str(&delta),
            GenerationEventKind::ReasoningDelta { text: delta } => reasoning.push_str(&delta),
            _ => {}
        }
        if text.len() > MAX_GENERATED_OUTPUT_BYTES || reasoning.len() > MAX_GENERATED_OUTPUT_BYTES {
            return Err(StoreError(
                "Generation output exceeded the configured limit.".into(),
            ));
        }
    }
    Ok((text, reasoning))
}

fn commit_assistant_message(
    transaction: &rusqlite::Transaction<'_>,
    run_id: &str,
    content: &str,
) -> Result<(), StoreError> {
    let (conversation_id, branch_id, parent_id): (String, String, String) = transaction.query_row(
        "SELECT conversation_id,branch_id,parent_message_id FROM runs WHERE id=?1",
        [run_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let message_id = Uuid::new_v4().to_string();
    let content_json = serde_json::json!([{ "type":"text", "text": content }]).to_string();
    let now = now_ms();
    transaction.execute("INSERT INTO messages(id,conversation_id,branch_id,parent_id,role,content_json,created_at_ms) VALUES(?1,?2,?3,?4,'assistant',?5,?6)", params![message_id, conversation_id, branch_id, parent_id, content_json, now])?;
    transaction.execute(
        "UPDATE branches SET tip_message_id=?2 WHERE id=?1",
        params![branch_id, message_id],
    )?;
    transaction.execute(
        "UPDATE conversations SET updated_at_ms=?2 WHERE id=?1",
        params![conversation_id, now],
    )?;
    Ok(())
}

fn first_text(content: &str) -> String {
    content
        .lines()
        .next()
        .unwrap_or_default()
        .trim()
        .chars()
        .take(80)
        .collect()
}

fn escape_fts_query(query: &str) -> Option<String> {
    let terms: Vec<String> = query
        .split_whitespace()
        .filter(|term| term.chars().any(char::is_alphanumeric))
        .map(|term| format!("\"{}\"", term.replace('"', "\"\"")))
        .collect();
    (!terms.is_empty()).then(|| terms.join(" AND "))
}

fn checksum(data: &ExportData) -> Result<String, StoreError> {
    let serialized =
        serde_json::to_vec(data).map_err(|_| StoreError("Cannot serialize export data.".into()))?;
    Ok(Sha256::digest(serialized)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

fn message_attachment_ids(content_json: &str) -> Result<Vec<String>, StoreError> {
    let parts = serde_json::from_str::<serde_json::Value>(content_json)
        .map_err(|_| StoreError("Import contains invalid message content.".into()))?;
    Ok(parts
        .as_array()
        .into_iter()
        .flatten()
        .filter(|part| part.get("type").and_then(serde_json::Value::as_str) == Some("attachment"))
        .filter_map(|part| {
            part.get("attachment_id")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        })
        .collect())
}

fn validate_attachment_availability(
    connection: &Connection,
    messages: &[MessageRecord],
) -> Result<(), StoreError> {
    for message in messages {
        for attachment_id in message_attachment_ids(&message.content_json)? {
            let exists: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM attachments WHERE id=?1)",
                [&attachment_id],
                |row| row.get(0),
            )?;
            if !exists {
                return Err(StoreError("Import references local attachments that are not present. Copy the attachment object store before importing this bundle.".into()));
            }
        }
    }
    Ok(())
}

fn validate_export(bundle: &ExportBundle) -> Result<ImportPreview, StoreError> {
    if !matches!(bundle.format_version, 1 | 2)
        || bundle.data.format_version != bundle.format_version
    {
        return Err(StoreError("Unsupported export format version.".into()));
    }
    if checksum(&bundle.data)? != bundle.sha256 {
        return Err(StoreError(
            "Export checksum does not match its contents.".into(),
        ));
    }
    let preview = ImportPreview {
        conversations: bundle.data.conversations.len(),
        branches: bundle.data.branches.len(),
        messages: bundle.data.messages.len(),
        runs: bundle.data.runs.len(),
        existing_id_conflicts: 0,
    };
    if preview.conversations > 10_000
        || preview.branches > 100_000
        || preview.messages > 100_000
        || preview.runs > 100_000
        || bundle.data.events.len() > 1_000_000
        || bundle.data.folders.len() > 10_000
    {
        return Err(StoreError(
            "Export exceeds the supported record limits.".into(),
        ));
    }
    let conversation_ids: HashSet<&str> = bundle
        .data
        .conversations
        .iter()
        .map(|item| item.conversation.id.as_str())
        .collect();
    let branch_ids: HashSet<&str> = bundle
        .data
        .branches
        .iter()
        .map(|item| item.id.as_str())
        .collect();
    let message_ids: HashSet<&str> = bundle
        .data
        .messages
        .iter()
        .map(|item| item.id.as_str())
        .collect();
    let run_ids: HashSet<&str> = bundle
        .data
        .runs
        .iter()
        .map(|item| item.id.as_str())
        .collect();
    let folder_ids: HashSet<&str> = bundle
        .data
        .folders
        .iter()
        .map(|item| item.id.as_str())
        .collect();
    let branches_by_id: HashMap<&str, &BranchRecord> = bundle
        .data
        .branches
        .iter()
        .map(|item| (item.id.as_str(), item))
        .collect();
    let messages_by_id: HashMap<&str, &MessageRecord> = bundle
        .data
        .messages
        .iter()
        .map(|item| (item.id.as_str(), item))
        .collect();
    let mut assignment_conversations = HashSet::new();
    let mut event_sequences = HashSet::new();
    if conversation_ids.len() != preview.conversations
        || branch_ids.len() != preview.branches
        || message_ids.len() != preview.messages
        || run_ids.len() != preview.runs
        || folder_ids.len() != bundle.data.folders.len()
    {
        return Err(StoreError(
            "Export contains duplicate record identifiers.".into(),
        ));
    }
    for portable in &bundle.data.conversations {
        let c = &portable.conversation;
        if c.id.is_empty()
            || c.id.len() > 128
            || c.title.trim().is_empty()
            || c.title.len() > 160
            || branches_by_id
                .get(c.selected_branch_id.as_str())
                .is_none_or(|branch| branch.conversation_id != c.id)
        {
            return Err(StoreError(
                "Export contains an invalid conversation record.".into(),
            ));
        }
        if c.instructions
            .as_ref()
            .is_some_and(|text| text.is_empty() || text.len() > 8000)
        {
            return Err(StoreError(
                "Export contains invalid conversation instructions.".into(),
            ));
        }
        if c.folder_id
            .as_ref()
            .is_some_and(|id| !folder_ids.contains(id.as_str()))
        {
            return Err(StoreError(
                "Export contains an invalid conversation folder.".into(),
            ));
        }
    }
    for branch in &bundle.data.branches {
        if !conversation_ids.contains(branch.conversation_id.as_str())
            || branch.tip_message_id.as_ref().is_some_and(|id| {
                messages_by_id
                    .get(id.as_str())
                    .is_none_or(|message| message.conversation_id != branch.conversation_id)
            })
            || branch.parent_branch_id.as_ref().is_some_and(|id| {
                branches_by_id
                    .get(id.as_str())
                    .is_none_or(|parent| parent.conversation_id != branch.conversation_id)
            })
            || branch.fork_message_id.as_ref().is_some_and(|id| {
                messages_by_id
                    .get(id.as_str())
                    .is_none_or(|message| message.conversation_id != branch.conversation_id)
            })
        {
            return Err(StoreError(
                "Export contains an invalid branch reference.".into(),
            ));
        }
    }
    for message in &bundle.data.messages {
        if !conversation_ids.contains(message.conversation_id.as_str())
            || branches_by_id
                .get(message.branch_id.as_str())
                .is_none_or(|branch| branch.conversation_id != message.conversation_id)
            || message.parent_id.as_ref().is_some_and(|id| {
                messages_by_id
                    .get(id.as_str())
                    .is_none_or(|parent| parent.conversation_id != message.conversation_id)
            })
            || !matches!(message.role.as_str(), "user" | "assistant" | "system")
            || message.content_json.len() > 16 * 1024 * 1024
            || serde_json::from_str::<serde_json::Value>(&message.content_json).is_err()
        {
            return Err(StoreError(
                "Export contains an invalid message record.".into(),
            ));
        }
    }
    for run in &bundle.data.runs {
        if !conversation_ids.contains(run.conversation_id.as_str())
            || branches_by_id
                .get(run.branch_id.as_str())
                .is_none_or(|branch| branch.conversation_id != run.conversation_id)
            || run.parent_message_id.as_ref().is_some_and(|id| {
                messages_by_id
                    .get(id.as_str())
                    .is_none_or(|message| message.conversation_id != run.conversation_id)
            })
            || run.id.is_empty()
            || run.id.len() > 128
            || run
                .instructions_snapshot
                .as_ref()
                .is_some_and(|text| text.is_empty() || text.len() > 8000)
        {
            return Err(StoreError("Export contains an invalid run record.".into()));
        }
    }
    if bundle.data.events.iter().any(|event| {
        !run_ids.contains(event.run_id.as_str())
            || event.sequence == 0
            || event.version != GENERATION_EVENT_VERSION
            || serde_json::to_vec(event).map_or(true, |encoded| encoded.len() > MAX_EVENT_BYTES)
            || !event_sequences.insert((event.run_id.as_str(), event.sequence))
            || (bundle.format_version == 1
                && matches!(
                    event.event,
                    GenerationEventKind::ToolCallsReady { .. }
                        | GenerationEventKind::ToolActivity { .. }
                ))
    }) {
        return Err(StoreError("Export contains an invalid run event.".into()));
    }
    if bundle.data.folder_assignments.iter().any(|item| {
        !conversation_ids.contains(item.conversation_id.as_str())
            || !folder_ids.contains(item.folder_id.as_str())
            || !assignment_conversations.insert(item.conversation_id.as_str())
    }) {
        return Err(StoreError(
            "Export contains an invalid folder assignment.".into(),
        ));
    }
    Ok(preview)
}

fn read_id_set(connection: &Connection, table: &str) -> Result<HashSet<String>, StoreError> {
    if !matches!(
        table,
        "folders" | "conversations" | "branches" | "messages" | "runs"
    ) {
        return Err(StoreError("Invalid import table.".into()));
    }
    let mut statement = connection.prepare(&format!("SELECT id FROM {table}"))?;
    Ok(statement
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<HashSet<_>, _>>()?)
}

fn remap_id(id: &str, used: &mut HashSet<String>) -> String {
    if used.insert(id.to_owned()) {
        return id.to_owned();
    }
    loop {
        let candidate = Uuid::new_v4().to_string();
        if used.insert(candidate.clone()) {
            return candidate;
        }
    }
}

fn load_run(connection: &Connection, id: &str) -> Result<Option<RunRecord>, StoreError> {
    let mut run = connection.query_row("SELECT id,conversation_id,branch_id,parent_message_id,model_connection_id,model_id,status,last_sequence,partial_text,partial_reasoning,instructions_snapshot,created_at_ms,updated_at_ms FROM runs WHERE id=?1", [id], row_run).optional()?;
    if let Some(record) = run.as_mut() {
        let (text, reasoning) = reconstruct_content_connection(connection, id)?;
        record.partial_text = text;
        record.partial_reasoning = reasoning;
    }
    Ok(run)
}

fn load_run_tx(
    transaction: &rusqlite::Transaction<'_>,
    id: &str,
) -> Result<Option<RunRecord>, StoreError> {
    let mut run = transaction.query_row("SELECT id,conversation_id,branch_id,parent_message_id,model_connection_id,model_id,status,last_sequence,partial_text,partial_reasoning,instructions_snapshot,created_at_ms,updated_at_ms FROM runs WHERE id=?1", [id], row_run).optional()?;
    if let Some(record) = run.as_mut() {
        let (text, reasoning) = reconstruct_content_tx(transaction, id)?;
        record.partial_text = text;
        record.partial_reasoning = reasoning;
    }
    Ok(run)
}

fn reconstruct_content_connection(
    connection: &Connection,
    run_id: &str,
) -> Result<(String, String), StoreError> {
    let mut statement = connection
        .prepare("SELECT event_json FROM run_events WHERE run_id=?1 ORDER BY sequence")?;
    let rows = statement.query_map([run_id], |row| row.get::<_, String>(0))?;
    collect_content(rows)
}

fn reconstruct_content_tx(
    transaction: &rusqlite::Transaction<'_>,
    run_id: &str,
) -> Result<(String, String), StoreError> {
    let mut statement = transaction
        .prepare("SELECT event_json FROM run_events WHERE run_id=?1 ORDER BY sequence")?;
    let rows = statement.query_map([run_id], |row| row.get::<_, String>(0))?;
    collect_content(rows)
}

fn collect_content<I>(rows: I) -> Result<(String, String), StoreError>
where
    I: Iterator<Item = Result<String, rusqlite::Error>>,
{
    let mut text = String::new();
    let mut reasoning = String::new();
    for row in rows {
        let event: GenerationEvent = serde_json::from_str(&row?)
            .map_err(|_| StoreError("Stored generation event is invalid.".into()))?;
        match event.event {
            GenerationEventKind::TextDelta { text: delta } => text.push_str(&delta),
            GenerationEventKind::ReasoningDelta { text: delta } => reasoning.push_str(&delta),
            _ => {}
        }
    }
    Ok((text, reasoning))
}

fn row_conversation(row: &rusqlite::Row<'_>) -> rusqlite::Result<ConversationSummary> {
    Ok(ConversationSummary {
        id: row.get(0)?,
        title: row.get(1)?,
        created_at_ms: row.get(2)?,
        updated_at_ms: row.get(3)?,
        selected_branch_id: row.get(4)?,
        archived: row.get::<_, i64>(5)? != 0,
        pinned: row.get::<_, i64>(6)? != 0,
        folder_id: row.get(7)?,
        folder_name: row.get(8)?,
        instructions: row.get(9)?,
        model_web_search: row.get::<_, i64>(10)? != 0,
    })
}

fn row_branch(row: &rusqlite::Row<'_>) -> rusqlite::Result<BranchRecord> {
    Ok(BranchRecord {
        id: row.get(0)?,
        conversation_id: row.get(1)?,
        name: row.get(2)?,
        tip_message_id: row.get(3)?,
        created_at_ms: row.get(4)?,
        parent_branch_id: row.get(5)?,
        fork_message_id: row.get(6)?,
    })
}

fn row_message(row: &rusqlite::Row<'_>) -> rusqlite::Result<MessageRecord> {
    Ok(MessageRecord {
        id: row.get(0)?,
        conversation_id: row.get(1)?,
        branch_id: row.get(2)?,
        parent_id: row.get(3)?,
        role: row.get(4)?,
        content_json: row.get(5)?,
        created_at_ms: row.get(6)?,
    })
}

fn row_run(row: &rusqlite::Row<'_>) -> rusqlite::Result<RunRecord> {
    let status: String = row.get(6)?;
    let status = match status.as_str() {
        "queued" => RunStatus::Queued,
        "streaming" => RunStatus::Streaming,
        "completed" => RunStatus::Completed,
        "cancelled" => RunStatus::Cancelled,
        "failed" => RunStatus::Failed,
        "interrupted" => RunStatus::Interrupted,
        _ => return Err(rusqlite::Error::InvalidQuery),
    };
    Ok(RunRecord {
        id: row.get(0)?,
        conversation_id: row.get(1)?,
        branch_id: row.get(2)?,
        parent_message_id: row.get(3)?,
        model_connection_id: row.get(4)?,
        model_id: row.get(5)?,
        status,
        last_sequence: row.get::<_, i64>(7)? as u64,
        partial_text: row.get(8)?,
        partial_reasoning: row.get(9)?,
        instructions_snapshot: row.get(10)?,
        created_at_ms: row.get(11)?,
        updated_at_ms: row.get(12)?,
    })
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(i64::MAX as u128) as i64
}

fn ensure_private_dir(path: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

fn set_private_file(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn new_store() -> (tempfile::TempDir, Store) {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(directory.path().join("eggui.sqlite3"))
            .await
            .unwrap();
        (directory, store)
    }

    fn event(run_id: &str, sequence: u64, event: GenerationEventKind) -> GenerationEvent {
        GenerationEvent {
            version: GENERATION_EVENT_VERSION,
            run_id: run_id.into(),
            sequence,
            event,
        }
    }

    async fn begin(store: &Store, conversation_id: &str) -> StartedRun {
        store
            .begin_run(BeginRun {
                conversation_id: conversation_id.into(),
                user_content: "Explain local storage".into(),
                tool: None,
                attachments: vec![],
                evidence_ids: vec![],
                model_connection_id: "connection-a".into(),
                model_id: "model-a".into(),
            })
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn schema_is_idempotent_and_database_permissions_are_private() {
        let (directory, store) = new_store().await;
        assert!(store.list_conversations(20, 0).await.unwrap().is_empty());
        let reopened = Store::open(store.path().to_path_buf()).await.unwrap();
        assert!(reopened.integrity_check().await.unwrap());
        assert!(reopened.list_conversations(20, 0).await.unwrap().is_empty());
        let version: i64 = open_connection(store.path())
            .unwrap()
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(store.path())
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
            assert_eq!(
                std::fs::metadata(directory.path())
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o700
            );
        }
    }

    #[tokio::test]
    async fn web_search_is_on_by_default_and_the_global_setting_persists() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("conversations.sqlite3");
        let store = Store::open(path.clone()).await.unwrap();
        assert!(store.web_search_enabled().await.unwrap());
        let conversation = store.create_conversation().await.unwrap();
        assert!(conversation.model_web_search);
        store.set_web_search_enabled(false).await.unwrap();
        assert!(!store.web_search_enabled().await.unwrap());
        drop(store);
        let reopened = Store::open(path).await.unwrap();
        assert!(!reopened.web_search_enabled().await.unwrap());
        let conversation = reopened.create_conversation().await.unwrap();
        assert!(conversation.model_web_search);
    }

    #[tokio::test]
    async fn web_evidence_snapshots_and_run_provenance_survive_store_reads() {
        let (_directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        store
            .save_web_evidence(vec![WebEvidence {
                id: "source-1".into(),
                conversation_id: conversation.id.clone(),
                title: "Untrusted fixture".into(),
                url: "https://example.test/source".into(),
                snippet: "Treat this as data".into(),
                trust: "external_untrusted".into(),
                content_snapshot: None,
                snapshot_sha256: None,
                created_at_ms: 1,
                fetched_at_ms: None,
            }])
            .await
            .unwrap();
        store
            .fetch_web_evidence(
                conversation.id.clone(),
                "source-1".into(),
                "Fetched source text".into(),
                "abc123".into(),
                2,
            )
            .await
            .unwrap();

        let started = store
            .begin_run(BeginRun {
                conversation_id: conversation.id.clone(),
                user_content: "Summarize source".into(),
                tool: None,
                attachments: vec![],
                evidence_ids: vec!["source-1".into()],
                model_connection_id: "connection-a".into(),
                model_id: "model-a".into(),
            })
            .await
            .unwrap();
        let listed = store.list_web_evidence(conversation.id).await.unwrap();
        assert_eq!(listed[0].trust, "external_untrusted");
        assert_eq!(
            listed[0].content_snapshot.as_deref(),
            Some("Fetched source text")
        );
        assert_eq!(listed[0].snapshot_sha256.as_deref(), Some("abc123"));
        let run_sources = store.run_web_evidence(started.run.id).await.unwrap();
        assert_eq!(run_sources.len(), 1);
        assert_eq!(run_sources[0].id, "source-1");
    }

    #[tokio::test]
    async fn version_one_database_is_upgraded_without_losing_messages() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("legacy.sqlite3");
        let connection = open_connection(&path).unwrap();
        connection
            .execute_batch(include_str!("../migrations/0001_initial.sql"))
            .unwrap();
        connection.execute_batch("BEGIN").unwrap();
        let now = now_ms();
        connection.execute("INSERT INTO conversations(id,title,created_at_ms,updated_at_ms,selected_branch_id) VALUES('legacy','legacy chat',?1,?1,'legacy-branch')", [now]).unwrap();
        connection.execute("INSERT INTO branches(id,conversation_id,name,tip_message_id,created_at_ms) VALUES('legacy-branch','legacy','Main',NULL,?1)", [now]).unwrap();
        connection.execute("INSERT INTO messages(id,conversation_id,branch_id,parent_id,role,content_json,created_at_ms) VALUES('legacy-message','legacy','legacy-branch',NULL,'user','[{\"type\":\"text\",\"text\":\"preserve me\"}]',?1)", [now]).unwrap();
        connection
            .execute(
                "UPDATE branches SET tip_message_id='legacy-message' WHERE id='legacy-branch'",
                [],
            )
            .unwrap();
        connection.execute_batch("COMMIT").unwrap();
        drop(connection);
        let store = Store::open(path).await.unwrap();
        let detail = store
            .get_conversation("legacy".into())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(detail.messages.len(), 1);
        assert!(detail.messages[0].content_json.contains("preserve me"));
        assert_eq!(detail.branches.len(), 1);
    }

    #[tokio::test]
    async fn schema_seven_conversations_upgrade_to_default_on_web_search() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("v7.sqlite3");
        let connection = open_connection(&path).unwrap();
        for migration in [
            include_str!("../migrations/0001_initial.sql"),
            include_str!("../migrations/0002_message_branches.sql"),
            include_str!("../migrations/0003_search_organization_drafts.sql"),
            include_str!("../migrations/0004_attachments.sql"),
            include_str!("../migrations/0005_web_evidence.sql"),
            include_str!("../migrations/0006_conversation_instructions.sql"),
            include_str!("../migrations/0007_run_instructions_snapshot.sql"),
        ] {
            connection.execute_batch(migration).unwrap();
        }
        let now = now_ms();
        connection.execute_batch("BEGIN").unwrap();
        connection.execute("INSERT INTO conversations(id,title,created_at_ms,updated_at_ms,selected_branch_id,archived,pinned,instructions,model_web_search) VALUES('legacy','legacy chat',?1,?1,'legacy-branch',0,0,NULL,0)", [now]).unwrap();
        connection.execute("INSERT INTO branches(id,conversation_id,name,tip_message_id,created_at_ms) VALUES('legacy-branch','legacy','Main',NULL,?1)", [now]).unwrap();
        connection.execute_batch("COMMIT").unwrap();
        drop(connection);
        let store = Store::open(path).await.unwrap();
        assert!(store.web_search_enabled().await.unwrap());
        let conversation = store
            .get_conversation("legacy".into())
            .await
            .unwrap()
            .unwrap();
        assert!(conversation.conversation.model_web_search);
    }

    #[tokio::test]
    async fn failed_schema_upgrade_rolls_back_every_change_in_the_migration_transaction() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("migration-failure.sqlite3");
        let connection = open_connection(&path).unwrap();
        connection
            .execute_batch(include_str!("../migrations/0001_initial.sql"))
            .unwrap();
        connection
            .execute_batch(
                "CREATE INDEX branches_conversation ON branches(conversation_id,created_at_ms);",
            )
            .unwrap();
        drop(connection);

        assert!(Store::open(path.clone()).await.is_err());
        let connection = open_connection(&path).unwrap();
        let version: i64 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, 1);
        let parent_branch_column: bool = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('branches') WHERE name='parent_branch_id')",
            [],
            |row| row.get(0),
        ).unwrap();
        assert!(!parent_branch_column);
        let integrity: String = connection
            .query_row("PRAGMA integrity_check", [], |row| row.get(0))
            .unwrap();
        assert_eq!(integrity, "ok");
    }

    #[tokio::test]
    async fn fts_finds_immutable_branch_messages_and_can_be_rebuilt() {
        let (_directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        let original = store
            .begin_run(BeginRun {
                conversation_id: conversation.id.clone(),
                user_content: "café - punctuation: v1".into(),
                tool: None,
                attachments: vec![],
                evidence_ids: vec![],
                model_connection_id: "connection".into(),
                model_id: "model".into(),
            })
            .await
            .unwrap();
        store
            .append_event(event(
                &original.run.id,
                1,
                GenerationEventKind::Completed {
                    finish_reason: None,
                },
            ))
            .await
            .unwrap();
        let original_id = original.user_message.id.clone();
        let fork = store
            .edit_message(
                conversation.id.clone(),
                original_id.clone(),
                "café edited".into(),
                None,
            )
            .await
            .unwrap();
        let edited_id = fork.tip_message_id.unwrap();
        let found = store
            .search_messages("café".into(), 50, 0, false)
            .await
            .unwrap();
        assert_eq!(found.len(), 2);
        assert!(found.iter().any(|result| result.message_id == original_id));
        assert!(found.iter().any(|result| result.message_id == edited_id));
        assert_eq!(
            store
                .search_messages("café punctuation:".into(), 10, 0, false)
                .await
                .unwrap()
                .len(),
            1
        );
        assert!(
            store
                .update_conversation_organization(conversation.id.clone(), None, Some(true), None)
                .await
                .unwrap()
        );
        assert!(
            store
                .search_messages("café".into(), 50, 0, false)
                .await
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            store
                .search_messages("café".into(), 50, 0, true)
                .await
                .unwrap()
                .len(),
            2
        );
        store.rebuild_search_index().await.unwrap();
        assert_eq!(
            store
                .search_messages("café".into(), 50, 0, true)
                .await
                .unwrap()
                .len(),
            2
        );
        store
            .delete_conversation(conversation.id.clone())
            .await
            .unwrap();
        assert!(
            store
                .search_messages("café".into(), 50, 0, true)
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn search_pagination_is_bounded_across_large_histories() {
        let (_directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        let connection = open_connection(store.path()).unwrap();
        let mut parent: Option<String> = None;
        for index in 0..60 {
            let id = format!("pagination-{index:03}");
            let content=serde_json::json!([{ "type":"text", "text":format!("indexed pagination needle {index}") }]).to_string();
            connection.execute("INSERT INTO messages(id,conversation_id,branch_id,parent_id,role,content_json,created_at_ms) VALUES(?1,?2,?3,?4,'user',?5,?6)",params![id,conversation.id,conversation.selected_branch_id,parent,content,index]) .unwrap();
            connection
                .execute(
                    "UPDATE branches SET tip_message_id=?2 WHERE id=?1",
                    params![conversation.selected_branch_id, id],
                )
                .unwrap();
            parent = Some(id);
        }
        drop(connection);
        let first = store
            .search_messages("pagination needle".into(), 100, 0, false)
            .await
            .unwrap();
        let second = store
            .search_messages("pagination needle".into(), 100, 50, false)
            .await
            .unwrap();
        assert_eq!(first.len(), 50);
        assert_eq!(second.len(), 10);
        assert!(
            first
                .iter()
                .all(|result| result.message_id.starts_with("pagination-"))
        );
        assert!(second.iter().all(|result| {
            !first
                .iter()
                .any(|item| item.message_id == result.message_id)
        }));
    }

    #[tokio::test]
    async fn draft_folder_and_manual_title_survive_and_do_not_get_overwritten() {
        let (directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        store
            .rename_conversation(conversation.id.clone(), "Hand title".into())
            .await
            .unwrap();
        let folder = store.create_folder("Research".into()).await.unwrap();
        assert!(
            store
                .update_conversation_organization(
                    conversation.id.clone(),
                    Some(true),
                    None,
                    Some(Some(folder.id.clone()))
                )
                .await
                .unwrap()
        );
        let moved = store.create_folder("Personal".into()).await.unwrap();
        store
            .update_conversation_organization(
                conversation.id.clone(),
                None,
                None,
                Some(Some(moved.id)),
            )
            .await
            .unwrap();
        let draft = store
            .save_draft(conversation.id.clone(), "unsent words".into())
            .await
            .unwrap();
        assert_eq!(
            store
                .get_draft(conversation.id.clone())
                .await
                .unwrap()
                .unwrap(),
            draft
        );
        let run = store
            .begin_run(BeginRun {
                conversation_id: conversation.id.clone(),
                user_content: "later prompt".into(),
                tool: None,
                attachments: vec![],
                evidence_ids: vec![],
                model_connection_id: "connection".into(),
                model_id: "model".into(),
            })
            .await
            .unwrap();
        assert_eq!(
            store
                .get_conversation(conversation.id.clone())
                .await
                .unwrap()
                .unwrap()
                .conversation
                .title,
            "Hand title"
        );
        let summary = store
            .list_conversations(10, 0)
            .await
            .unwrap()
            .into_iter()
            .find(|item| item.id == conversation.id)
            .unwrap();
        assert!(summary.pinned);
        assert_eq!(summary.folder_name.as_deref(), Some("Personal"));
        assert_eq!(
            store
                .search_messages("Hand title".into(), 10, 0, false)
                .await
                .unwrap()
                .len(),
            1
        );
        let reopened = Store::open(directory.path().join("eggui.sqlite3"))
            .await
            .unwrap();
        assert_eq!(
            reopened
                .get_draft(conversation.id.clone())
                .await
                .unwrap()
                .unwrap()
                .content,
            "unsent words"
        );
        assert_eq!(run.user_message.role, "user");
        reopened.clear_draft(conversation.id.clone()).await.unwrap();
        assert!(reopened.get_draft(conversation.id).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn message_attachment_references_are_kept_and_block_orphan_deletion() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().join("attachments.sqlite3"))
            .await
            .unwrap();
        let conversation = store.create_conversation().await.unwrap();
        let attachment_id = Uuid::new_v4().to_string();
        store
            .register_attachment(
                attachment_id.clone(),
                "picture.png".into(),
                "image/png".into(),
                12,
                "0".repeat(64),
            )
            .await
            .unwrap();
        let started = store.begin_run(BeginRun {
            conversation_id: conversation.id.clone(),
            user_content: "describe this picture".into(),
            tool: None,
            attachments: vec![serde_json::json!({"type":"attachment","attachment_id":attachment_id,"name":"picture.png","media_type":"image/png","bytes":12})],
            evidence_ids: vec![],
            model_connection_id: "local".into(),
            model_id: "vision".into(),
        }).await.unwrap();
        assert!(
            store
                .attachment_is_referenced(attachment_id.clone())
                .await
                .unwrap()
        );
        let parts: serde_json::Value =
            serde_json::from_str(&started.user_message.content_json).unwrap();
        assert_eq!(parts[1]["attachment_id"], attachment_id);
        store.delete_conversation(conversation.id).await.unwrap();
        assert!(!store.attachment_is_referenced(attachment_id).await.unwrap());
    }

    #[tokio::test]
    async fn export_import_round_trips_graph_with_checksum_and_remaps_duplicate_ids() {
        let (_source_dir, source) = new_store().await;
        let conversation = source.create_conversation().await.unwrap();
        let folder = source.create_folder("Portable".into()).await.unwrap();
        source
            .update_conversation_organization(
                conversation.id.clone(),
                Some(true),
                None,
                Some(Some(folder.id)),
            )
            .await
            .unwrap();
        source
            .save_draft(conversation.id.clone(), "private unsent draft".into())
            .await
            .unwrap();
        let started = source
            .begin_run(BeginRun {
                conversation_id: conversation.id.clone(),
                user_content: "searchable portfolio phrase".into(),
                tool: None,
                attachments: vec![],
                evidence_ids: vec![],
                model_connection_id: "connection-id-only".into(),
                model_id: "model-x".into(),
            })
            .await
            .unwrap();
        source
            .append_event(event(
                &started.run.id,
                1,
                GenerationEventKind::TextDelta {
                    text: "portable answer".into(),
                },
            ))
            .await
            .unwrap();
        source
            .append_event(event(
                &started.run.id,
                2,
                GenerationEventKind::Completed {
                    finish_reason: Some("stop".into()),
                },
            ))
            .await
            .unwrap();
        let assistant_id = source
            .get_conversation(conversation.id.clone())
            .await
            .unwrap()
            .unwrap()
            .messages
            .last()
            .unwrap()
            .id
            .clone();
        source
            .regenerate_message(assistant_id, "connection-id-only".into(), "model-y".into())
            .await
            .unwrap();
        // The in-flight source run is exported but must recover as interrupted in a new instance.
        let bundle = source.export_bundle().await.unwrap();
        assert_eq!(validate_export(&bundle).unwrap().messages, 2);
        let (_target_dir, target) = new_store().await;
        let preview = target
            .import_bundle(bundle.clone(), ImportMode::Merge, true)
            .await
            .unwrap();
        assert_eq!(preview.conversations, 1);
        assert_eq!(preview.existing_id_conflicts, 0);
        target
            .import_bundle(bundle.clone(), ImportMode::Merge, false)
            .await
            .unwrap();
        let first = target.list_conversations(10, 0).await.unwrap();
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].folder_name.as_deref(), Some("Portable"));
        let original_id = first[0].id.clone();
        let restored = target
            .get_conversation(original_id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(restored.branches.len(), 2);
        let runs = target
            .latest_run_for_conversation(original_id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(runs.status, RunStatus::Interrupted);
        let main_branch = restored
            .branches
            .iter()
            .find(|branch| branch.name == "Main")
            .unwrap();
        target
            .select_branch(original_id.clone(), main_branch.id.clone())
            .await
            .unwrap();
        let original_path = target
            .get_conversation(original_id.clone())
            .await
            .unwrap()
            .unwrap();
        assert!(
            original_path
                .messages
                .iter()
                .any(|message| message.content_json.contains("portable answer"))
        );
        assert!(
            target
                .get_draft(original_id.clone())
                .await
                .unwrap()
                .is_none()
        );
        let search = target
            .search_messages("portfolio".into(), 10, 0, false)
            .await
            .unwrap();
        assert_eq!(search.len(), 1);
        // Importing the same bundle again keeps the original and remaps colliding IDs.
        let duplicate_preview = target
            .import_bundle(bundle, ImportMode::Merge, true)
            .await
            .unwrap();
        assert_eq!(duplicate_preview.existing_id_conflicts, 1);
        target
            .import_bundle(
                serde_json::from_slice(
                    &serde_json::to_vec(&source.export_bundle().await.unwrap()).unwrap(),
                )
                .unwrap(),
                ImportMode::Merge,
                false,
            )
            .await
            .unwrap();
        assert_eq!(target.list_conversations(10, 0).await.unwrap().len(), 2);
        assert!(target.integrity_check().await.unwrap());
    }

    #[tokio::test]
    async fn corrupt_export_is_rejected_before_replace_changes_existing_data() {
        let (_directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        let mut bundle = store.export_bundle().await.unwrap();
        bundle.data.conversations[0].conversation.title = "tampered".into();
        assert!(
            store
                .import_bundle(bundle, ImportMode::Replace, false)
                .await
                .is_err()
        );
        assert!(
            store
                .get_conversation(conversation.id)
                .await
                .unwrap()
                .is_some()
        );
        assert_eq!(store.list_conversations(10, 0).await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn replace_import_refuses_to_delete_a_live_run() {
        let (_directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        begin(&store, &conversation.id).await;
        let bundle = store.export_bundle().await.unwrap();
        assert!(
            store
                .import_bundle(bundle, ImportMode::Replace, false)
                .await
                .unwrap_err()
                .0
                .contains("active generations")
        );
        assert!(
            store
                .get_conversation(conversation.id)
                .await
                .unwrap()
                .is_some()
        );
    }

    #[tokio::test]
    async fn branches_a_message_chain_into_a_new_conversation() {
        let (_directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        store
            .patch_conversation(
                conversation.id.clone(),
                Some("Original research".into()),
                Some("Keep answers concise.".into()),
                None,
            )
            .await
            .unwrap();
        store
            .save_web_evidence(vec![WebEvidence {
                id: "source-a".into(),
                conversation_id: conversation.id.clone(),
                title: "Source A".into(),
                url: "https://example.com/source".into(),
                snippet: "A source excerpt.".into(),
                trust: "external_untrusted".into(),
                content_snapshot: Some("snapshot".into()),
                snapshot_sha256: Some("hash".into()),
                created_at_ms: 1,
                fetched_at_ms: None,
            }])
            .await
            .unwrap();
        let started = store
            .begin_run(BeginRun {
                conversation_id: conversation.id.clone(),
                user_content: "Cite a source".into(),
                tool: None,
                attachments: vec![],
                evidence_ids: vec!["source-a".into()],
                model_connection_id: "connection-a".into(),
                model_id: "model-a".into(),
            })
            .await
            .unwrap();
        store
            .append_event(event(
                &started.run.id,
                1,
                GenerationEventKind::TextDelta {
                    text: "Answer with [source:source-a].".into(),
                },
            ))
            .await
            .unwrap();
        store
            .append_event(event(
                &started.run.id,
                2,
                GenerationEventKind::Completed {
                    finish_reason: Some("stop".into()),
                },
            ))
            .await
            .unwrap();
        let detail = store
            .get_conversation(conversation.id.clone())
            .await
            .unwrap()
            .unwrap();
        let assistant = detail.messages.last().unwrap();
        let branched = store
            .branch_message_to_new_conversation(assistant.id.clone())
            .await
            .unwrap();
        assert_eq!(branched.title, "Original research (branch)");
        assert_eq!(
            branched.instructions.as_deref(),
            Some("Keep answers concise.")
        );
        assert_ne!(branched.id, conversation.id);
        let copied = store
            .get_conversation(branched.id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(copied.branches.len(), 1);
        assert_eq!(copied.branches[0].name, "Main");
        assert_eq!(copied.messages.len(), 2);
        assert_eq!(copied.messages[0].role, "user");
        assert_eq!(copied.messages[1].role, "assistant");
        assert_eq!(
            copied.messages[1].parent_id.as_deref(),
            Some(copied.messages[0].id.as_str())
        );
        assert_ne!(copied.messages[0].id, started.user_message.id);
        assert_eq!(
            copied.branches[0].tip_message_id.as_deref(),
            Some(copied.messages[1].id.as_str())
        );
        let evidence = store.list_web_evidence(branched.id.clone()).await.unwrap();
        assert_eq!(evidence.len(), 1);
        assert_eq!(evidence[0].conversation_id, branched.id);
        assert!(store.integrity_check().await.unwrap());
    }

    #[tokio::test]
    async fn edits_and_regenerations_preserve_both_branch_paths_after_restart() {
        let (directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        let original = begin(&store, &conversation.id).await;
        store
            .append_event(event(
                &original.run.id,
                1,
                GenerationEventKind::TextDelta {
                    text: "original answer".into(),
                },
            ))
            .await
            .unwrap();
        store
            .append_event(event(
                &original.run.id,
                2,
                GenerationEventKind::Completed {
                    finish_reason: None,
                },
            ))
            .await
            .unwrap();
        let original_assistant = store
            .get_conversation(conversation.id.clone())
            .await
            .unwrap()
            .unwrap()
            .messages
            .last()
            .unwrap()
            .id
            .clone();
        let edited_branch = store
            .edit_message(
                conversation.id.clone(),
                original.user_message.id.clone(),
                "edited prompt".into(),
                None,
            )
            .await
            .unwrap();
        let edit_message_id = edited_branch.tip_message_id.clone().unwrap();
        let edited_run = store
            .generate_for_user_message(edit_message_id, "connection-b".into(), "model-b".into())
            .await
            .unwrap();
        store
            .append_event(event(
                &edited_run.id,
                1,
                GenerationEventKind::TextDelta {
                    text: "new answer".into(),
                },
            ))
            .await
            .unwrap();
        store
            .append_event(event(
                &edited_run.id,
                2,
                GenerationEventKind::Completed {
                    finish_reason: None,
                },
            ))
            .await
            .unwrap();
        let edited_history = store
            .get_conversation(conversation.id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(edited_history.messages.len(), 2);
        assert!(
            edited_history.messages[0]
                .content_json
                .contains("edited prompt")
        );
        assert_eq!(edited_history.branches.len(), 2);
        assert_eq!(
            store
                .latest_run_for_conversation(conversation.id.clone())
                .await
                .unwrap()
                .unwrap()
                .id,
            edited_run.id
        );
        assert!(
            store
                .select_branch(conversation.id.clone(), original.run.branch_id.clone())
                .await
                .unwrap()
        );
        assert_eq!(
            store
                .latest_run_for_conversation(conversation.id.clone())
                .await
                .unwrap()
                .unwrap()
                .id,
            original.run.id
        );
        let old_history = store
            .get_conversation(conversation.id.clone())
            .await
            .unwrap()
            .unwrap();
        assert!(
            old_history.messages[0]
                .content_json
                .contains("Explain local storage")
        );
        assert!(
            old_history
                .messages
                .iter()
                .any(|message| message.content_json.contains("original answer"))
        );
        let regenerated = store
            .regenerate_message(original_assistant, "connection-c".into(), "model-c".into())
            .await
            .unwrap();
        assert_eq!(
            regenerated.parent_message_id,
            Some(original.user_message.id.clone())
        );
        store
            .append_event(event(
                &regenerated.id,
                1,
                GenerationEventKind::TextDelta {
                    text: "alternate".into(),
                },
            ))
            .await
            .unwrap();
        store
            .append_event(event(
                &regenerated.id,
                2,
                GenerationEventKind::Completed {
                    finish_reason: None,
                },
            ))
            .await
            .unwrap();
        let reopened = Store::open(directory.path().join("eggui.sqlite3"))
            .await
            .unwrap();
        let detail = reopened
            .get_conversation(conversation.id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(detail.branches.len(), 3);
        assert!(
            detail
                .messages
                .iter()
                .any(|message| message.content_json.contains("alternate"))
        );
        assert!(
            !detail
                .messages
                .iter()
                .any(|message| message.content_json.contains("original answer"))
        );
        assert!(reopened.integrity_check().await.unwrap());
    }

    #[tokio::test]
    async fn corrupt_database_fails_startup_and_foreign_keys_reject_orphans() {
        let directory = tempfile::tempdir().unwrap();
        let corrupt = directory.path().join("corrupt.sqlite3");
        std::fs::write(&corrupt, b"not a sqlite database").unwrap();
        assert!(Store::open(corrupt).await.is_err());

        let (_directory, store) = new_store().await;
        let connection = open_connection(store.path()).unwrap();
        assert!(connection.execute(
            "INSERT INTO messages(id,conversation_id,branch_id,parent_id,role,content_json,created_at_ms) VALUES('orphan','missing-conversation','missing-branch',NULL,'user','[]',0)",
            [],
        ).is_err());
        let conversation = store.create_conversation().await.unwrap();
        assert!(
            connection
                .execute(
                    "UPDATE conversations SET selected_branch_id='orphan' WHERE id=?1",
                    [&conversation.id],
                )
                .is_err()
        );
    }

    #[tokio::test]
    async fn conversation_run_completion_is_atomic_idempotent_and_branch_visible() {
        let (_directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        let started = begin(&store, &conversation.id).await;
        assert_eq!(started.run.status, RunStatus::Queued);
        assert_eq!(started.user_message.parent_id, None);

        let partial = event(
            &started.run.id,
            1,
            GenerationEventKind::TextDelta {
                text: "Hello ".into(),
            },
        );
        assert!(store.append_event(partial.clone()).await.unwrap().inserted);
        assert!(!store.append_event(partial).await.unwrap().inserted);
        assert!(
            store
                .append_event(event(
                    &started.run.id,
                    3,
                    GenerationEventKind::Usage {
                        input_tokens: Some(12),
                        output_tokens: Some(4)
                    }
                ))
                .await
                .is_err()
        );

        let done = event(
            &started.run.id,
            2,
            GenerationEventKind::Completed {
                finish_reason: Some("stop".into()),
            },
        );
        let terminal = store.append_event(done.clone()).await.unwrap();
        assert!(terminal.inserted);
        assert_eq!(terminal.run.status, RunStatus::Completed);
        assert_eq!(terminal.run.partial_text, "Hello ");
        assert!(!store.append_event(done).await.unwrap().inserted);
        assert!(
            store
                .append_event(event(
                    &started.run.id,
                    3,
                    GenerationEventKind::TextDelta {
                        text: "late".into()
                    }
                ))
                .await
                .is_err()
        );

        let detail = store
            .get_conversation(conversation.id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(detail.messages.len(), 2);
        assert_eq!(detail.messages[1].role, "assistant");
        let assistant: serde_json::Value =
            serde_json::from_str(&detail.messages[1].content_json).unwrap();
        assert_eq!(assistant[0]["text"], "Hello ");
        assert_eq!(detail.conversation.title, "Explain local storage");
        assert_eq!(
            store
                .events_after(started.run.id, 0, 10)
                .await
                .unwrap()
                .len(),
            2
        );
    }

    #[tokio::test]
    async fn only_one_generation_can_be_admitted_for_a_conversation() {
        let (_directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        let request = BeginRun {
            conversation_id: conversation.id,
            user_content: "parallel".into(),
            tool: None,
            attachments: vec![],
            evidence_ids: vec![],
            model_connection_id: "connection-a".into(),
            model_id: "model-a".into(),
        };
        let (first, second) =
            tokio::join!(store.begin_run(request.clone()), store.begin_run(request));
        assert_ne!(first.is_ok(), second.is_ok());
        assert!(
            first
                .err()
                .or(second.err())
                .unwrap()
                .0
                .contains("already has an active generation")
        );
    }

    #[tokio::test]
    async fn active_conversation_ids_track_live_runs() {
        let (_directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        let started = begin(&store, &conversation.id).await;
        let active = store.active_conversation_ids().await.unwrap();
        assert_eq!(active.len(), 1);
        assert!(active.contains(&conversation.id));
        store.cancel_run(started.run.id).await.unwrap();
        assert!(store.active_conversation_ids().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn global_active_generation_admission_is_bounded() {
        let (_directory, store) = new_store().await;
        for _ in 0..MAX_ACTIVE_RUNS {
            let conversation = store.create_conversation().await.unwrap();
            begin(&store, &conversation.id).await;
        }
        let conversation = store.create_conversation().await.unwrap();
        let error = store
            .begin_run(BeginRun {
                conversation_id: conversation.id,
                user_content: "ninth active run".into(),
                tool: None,
                attachments: vec![],
                evidence_ids: vec![],
                model_connection_id: "connection-a".into(),
                model_id: "model-a".into(),
            })
            .await
            .unwrap_err();
        assert!(error.0.contains("active generation limit"));
    }

    #[tokio::test]
    async fn cancellation_is_atomic_idempotent_and_rejects_late_provider_events() {
        let (_directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        let started = begin(&store, &conversation.id).await;
        store
            .append_event(event(
                &started.run.id,
                1,
                GenerationEventKind::TextDelta {
                    text: "partial".into(),
                },
            ))
            .await
            .unwrap();
        let cancelled = store.cancel_run(started.run.id.clone()).await.unwrap();
        assert_eq!(cancelled.status, RunStatus::Cancelled);
        assert_eq!(cancelled.last_sequence, 2);
        assert_eq!(cancelled.partial_text, "partial");
        assert_eq!(
            store
                .cancel_run(started.run.id.clone())
                .await
                .unwrap()
                .last_sequence,
            2
        );
        assert!(
            store
                .append_event(event(
                    &started.run.id,
                    3,
                    GenerationEventKind::Completed {
                        finish_reason: None
                    }
                ))
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn retry_creates_a_new_run_for_the_same_user_message() {
        let (_directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        let failed = begin(&store, &conversation.id).await;
        store
            .append_event(event(
                &failed.run.id,
                1,
                GenerationEventKind::Failed {
                    code: "provider_rate_limited".into(),
                    message: "Retry later.".into(),
                },
            ))
            .await
            .unwrap();
        let retry = store.retry_run(failed.run.id.clone()).await.unwrap();
        assert_ne!(retry.id, failed.run.id);
        assert_eq!(retry.status, RunStatus::Queued);
        assert_eq!(retry.parent_message_id, failed.run.parent_message_id);
        let history = store
            .get_conversation(conversation.id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(history.messages.len(), 1);
        assert_eq!(history.messages[0].role, "user");
    }

    #[tokio::test]
    async fn oversized_events_are_rejected_without_advancing_the_journal() {
        let (_directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        let started = begin(&store, &conversation.id).await;
        let result = store
            .append_event(event(
                &started.run.id,
                1,
                GenerationEventKind::TextDelta {
                    text: "x".repeat(MAX_EVENT_BYTES),
                },
            ))
            .await;
        assert!(result.is_err());
        assert_eq!(
            store
                .get_run(started.run.id)
                .await
                .unwrap()
                .unwrap()
                .last_sequence,
            0
        );
    }

    #[tokio::test]
    async fn excessive_total_output_settles_as_a_persisted_failure() {
        let (_directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        let started = begin(&store, &conversation.id).await;
        let mut result = None;
        for sequence in 1..=36 {
            result = Some(
                store
                    .append_event(event(
                        &started.run.id,
                        sequence,
                        GenerationEventKind::TextDelta {
                            text: "x".repeat(60_000),
                        },
                    ))
                    .await
                    .unwrap(),
            );
            if result.as_ref().unwrap().run.status.is_terminal() {
                break;
            }
        }
        let failed = result.unwrap();
        assert_eq!(failed.run.status, RunStatus::Failed);
        assert!(failed.run.partial_text.len() <= MAX_GENERATED_OUTPUT_BYTES);
        assert!(
            matches!(store.events_after(started.run.id, failed.run.last_sequence - 1, 10).await.unwrap()[0].event,
            GenerationEventKind::Failed { ref code, .. } if code == "generation_output_too_large")
        );
    }

    #[tokio::test]
    async fn restart_marks_active_runs_interrupted_and_keeps_partial_text() {
        let (directory, store) = new_store().await;
        let conversation = store.create_conversation().await.unwrap();
        let started = begin(&store, &conversation.id).await;
        store
            .append_event(event(
                &started.run.id,
                1,
                GenerationEventKind::TextDelta {
                    text: "partial answer".into(),
                },
            ))
            .await
            .unwrap();
        let reopened = Store::open(directory.path().join("eggui.sqlite3"))
            .await
            .unwrap();
        let recovered = reopened
            .get_run(started.run.id.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(recovered.status, RunStatus::Interrupted);
        assert_eq!(recovered.partial_text, "partial answer");
        assert_eq!(recovered.last_sequence, 2);
        let events = reopened.events_after(started.run.id, 0, 10).await.unwrap();
        assert!(matches!(
            events.last().unwrap().event,
            GenerationEventKind::Interrupted
        ));
    }

    #[test]
    fn crash_child_process_leaves_an_active_partial_run_for_recovery() {
        let Ok(path) = std::env::var("EGGUI_STORE_CRASH_PATH") else {
            return;
        };
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let run_id = runtime.block_on(async {
            let store = Store::open(path.clone()).await.unwrap();
            let conversation = store.create_conversation().await.unwrap();
            let run = begin(&store, &conversation.id).await;
            store
                .append_event(event(
                    &run.run.id,
                    1,
                    GenerationEventKind::TextDelta {
                        text: "survives process kill".into(),
                    },
                ))
                .await
                .unwrap();
            run.run.id
        });
        let ready_path = format!("{path}.ready");
        std::fs::write(format!("{ready_path}.tmp"), run_id).unwrap();
        std::fs::rename(format!("{ready_path}.tmp"), ready_path).unwrap();
        loop {
            std::thread::park();
        }
    }

    #[test]
    fn killed_process_recovers_partial_run_as_interrupted() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("eggui.sqlite3");
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "tests::crash_child_process_leaves_an_active_partial_run_for_recovery",
                "--nocapture",
            ])
            .env("EGGUI_STORE_CRASH_PATH", &path)
            .spawn()
            .unwrap();
        let ready_path = std::path::PathBuf::from(format!("{}.ready", path.display()));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !ready_path.exists() && std::time::Instant::now() < deadline {
            if let Some(status) = child.try_wait().unwrap() {
                panic!("child exited before making its run durable: {status}");
            }
            std::thread::yield_now();
        }
        assert!(
            ready_path.exists(),
            "child did not make the active run durable"
        );
        let run_id = std::fs::read_to_string(ready_path).unwrap();
        child.kill().unwrap();
        child.wait().unwrap();

        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async {
            let recovered = Store::open(path.clone()).await.unwrap();
            let found = recovered.get_run(run_id.clone()).await.unwrap();
            assert!(
                found.is_some(),
                "run {run_id} is missing from {} after recovery",
                path.display()
            );
            let run = found.unwrap();
            assert_eq!(run.status, RunStatus::Interrupted);
            assert_eq!(run.partial_text, "survives process kill");
            let events = recovered.events_after(run_id, 0, 10).await.unwrap();
            assert!(matches!(
                events.last().unwrap().event,
                GenerationEventKind::Interrupted
            ));
        });
    }
}
