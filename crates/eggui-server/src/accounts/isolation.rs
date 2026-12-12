#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use eggui_control::ControlStore;
    use eggui_store::{
        BeginRun, LibraryAssetFilter, MemoryQuery, NewAgent, NewCodingWorkspace, NewLibraryAsset,
        NewMemory,
    };
    use uuid::Uuid;

    use super::super::{paths::AccountPaths, registry::AccountRegistry, runtime::AccountRuntime};

    async fn runtimes() -> (tempfile::TempDir, AccountRuntime, AccountRuntime) {
        let directory = tempfile::tempdir().unwrap();
        let control = std::sync::Arc::new(
            eggui_control::ControlStore::open_sync(directory.path().join("control.sqlite3"))
                .unwrap(),
        );
        let account_a = AccountRuntime::open(
            "tenant-a",
            AccountPaths::new(directory.path(), "tenant-a").unwrap(),
            control.clone(),
        )
        .await
        .unwrap();
        let account_b = AccountRuntime::open(
            "tenant-b",
            AccountPaths::new(directory.path(), "tenant-b").unwrap(),
            control,
        )
        .await
        .unwrap();
        (directory, account_a, account_b)
    }

    #[tokio::test]
    async fn isolation_conversations_are_not_visible_between_accounts() {
        let (_directory, account_a, account_b) = runtimes().await;
        let conversation = account_a.store.create_conversation().await.unwrap();

        assert!(
            account_a
                .store
                .get_conversation(conversation.id.clone())
                .await
                .unwrap()
                .is_some()
        );
        assert!(
            account_b
                .store
                .get_conversation(conversation.id.clone())
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            account_b
                .store
                .list_conversations(50, 0)
                .await
                .unwrap()
                .iter()
                .all(|item| item.id != conversation.id)
        );
    }

    #[tokio::test]
    async fn isolation_messages_are_not_visible_between_accounts() {
        let (_directory, account_a, account_b) = runtimes().await;
        let conversation = account_a.store.create_conversation().await.unwrap();
        let started = account_a
            .store
            .begin_run(BeginRun {
                conversation_id: conversation.id,
                user_content: "tenant-a message probe".into(),
                tool: None,
                attachments: Vec::new(),
                evidence_ids: Vec::new(),
                model_connection_id: "isolation-test".into(),
                model_id: "isolation-model".into(),
                scheduled_task_run_id: None,
            })
            .await
            .unwrap();

        assert!(
            account_a
                .store
                .get_message(started.user_message.id.clone())
                .await
                .unwrap()
                .is_some()
        );
        assert!(
            account_b
                .store
                .get_message(started.user_message.id)
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn isolation_memories_are_not_visible_between_accounts() {
        let (_directory, account_a, account_b) = runtimes().await;
        let memory = account_a
            .store
            .create_memory(NewMemory {
                scope: "global".into(),
                folder_id: None,
                kind: "fact".into(),
                title: "Tenant A memory".into(),
                content: "Private tenant A memory probe.".into(),
                retrieval_keys: None,
                confidence: Some(0.9),
                importance: Some(3),
                sensitivity: None,
                pinned: Some(false),
                origin: Some("manual".into()),
                entities: Vec::new(),
                source_conversation_id: None,
                source_message_id: None,
                source_run_id: None,
                source_label: None,
                source_excerpt: None,
                evidence_role: None,
            })
            .await
            .unwrap();

        assert!(
            account_a
                .store
                .list_memories(MemoryQuery::default())
                .await
                .unwrap()
                .iter()
                .any(|item| item.id == memory.id)
        );
        assert!(
            account_b
                .store
                .list_memories(MemoryQuery::default())
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn isolation_attachments_are_root_scoped_and_directories_differ() {
        let (_directory, account_a, account_b) = runtimes().await;
        let attachment = account_b
            .attachments
            .put(
                "tenant-b.txt".into(),
                "text/plain".into(),
                b"tenant b attachment",
            )
            .await
            .unwrap();

        assert_ne!(
            account_a.paths.attachments_dir(),
            account_b.paths.attachments_dir()
        );
        assert!(account_b.attachments.get(&attachment.id).await.is_ok());
        assert!(account_a.attachments.get(&attachment.id).await.is_err());
    }

    #[tokio::test]
    async fn isolation_coding_workspaces_are_not_visible_between_accounts() {
        let (_directory, account_a, account_b) = runtimes().await;
        let id = "tenant-a-workspace".to_owned();
        let root_path = account_a
            .paths
            .coding_dir()
            .join("workspaces/tenant-a-workspace/root")
            .to_string_lossy()
            .into_owned();
        let home_path = account_a
            .paths
            .coding_dir()
            .join("workspaces/tenant-a-workspace/home.ext4")
            .to_string_lossy()
            .into_owned();
        account_a
            .store
            .create_coding_workspace(NewCodingWorkspace {
                id: id.clone(),
                title: "Tenant A workspace".into(),
                conversation_id: None,
                root_path,
                home_path,
                runtime_version: None,
            })
            .await
            .unwrap();

        assert!(
            account_a
                .store
                .get_coding_workspace(id.clone())
                .await
                .unwrap()
                .is_some()
        );
        assert!(
            account_b
                .store
                .get_coding_workspace(id)
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn isolation_library_assets_are_not_visible_between_accounts() {
        let (_directory, account_a, account_b) = runtimes().await;
        let attachment_id = Uuid::new_v4().to_string();
        account_a
            .store
            .register_attachment(
                attachment_id.clone(),
                "tenant-a.pdf".into(),
                "application/pdf".into(),
                12,
                "a".repeat(64),
                "pdf".into(),
            )
            .await
            .unwrap();
        let (asset, created) = account_a
            .store
            .register_library_asset(NewLibraryAsset {
                attachment_id,
                origin: "uploaded".into(),
                kind: Some("pdf".into()),
                title: Some("Tenant A asset".into()),
                source_conversation_id: None,
                source_message_id: None,
                source_run_id: None,
            })
            .await
            .unwrap();

        assert!(created);
        assert!(
            account_a
                .store
                .get_library_asset(asset.id.clone())
                .await
                .unwrap()
                .is_some()
        );
        assert!(
            account_b
                .store
                .get_library_asset(asset.id)
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            account_b
                .store
                .list_library_assets(LibraryAssetFilter::default())
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn isolation_bots_are_not_visible_between_accounts() {
        let (_directory, account_a, account_b) = runtimes().await;
        let bot = account_a
            .store
            .create_bot(Some("Tenant A bot".into()))
            .await
            .unwrap();

        assert!(
            account_a
                .store
                .get_bot(bot.id.clone())
                .await
                .unwrap()
                .is_some()
        );
        assert!(account_b.store.get_bot(bot.id).await.unwrap().is_none());
        assert!(account_b.store.list_bots().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn isolation_agents_are_not_visible_between_accounts() {
        let (_directory, account_a, account_b) = runtimes().await;
        let bot = account_a
            .store
            .create_bot(Some("Tenant A agent parent".into()))
            .await
            .unwrap();
        let parent = account_a
            .store
            .list_agents(None)
            .await
            .unwrap()
            .into_iter()
            .map(|node| node.agent)
            .find(|agent| agent.bot_id.as_deref() == Some(bot.id.as_str()))
            .unwrap();
        let agent = account_a
            .store
            .create_agent(NewAgent {
                kind: "subagent".into(),
                parent_agent_id: parent.id,
                lifetime: "ephemeral".into(),
                name: "Tenant A child agent".into(),
                instructions: None,
                slot_budget: 0,
                daily_token_budget: 0,
                model_connection_id: None,
                model_id: None,
            })
            .await
            .unwrap();

        assert!(
            account_a
                .store
                .get_agent(agent.id.clone())
                .await
                .unwrap()
                .is_some()
        );
        assert!(account_b.store.get_agent(agent.id).await.unwrap().is_none());
        assert!(account_b.store.list_agents(None).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn isolation_app_settings_are_not_visible_between_accounts() {
        let (_directory, account_a, account_b) = runtimes().await;
        account_a
            .store
            .set_tool_setting("write_document".into(), false)
            .await
            .unwrap();

        assert_eq!(
            account_a
                .store
                .tool_setting("write_document".into())
                .await
                .unwrap(),
            Some(false)
        );
        assert_eq!(
            account_b
                .store
                .tool_setting("write_document".into())
                .await
                .unwrap(),
            None
        );
    }

    #[tokio::test]
    async fn isolation_provider_files_are_distinct_with_distinct_contents() {
        let (_directory, account_a, account_b) = runtimes().await;
        let a_file = account_a.paths.providers_file();
        let b_file = account_b.paths.providers_file();
        std::fs::write(&a_file, "[provider]\ntenant = \"tenant-a\"\n").unwrap();
        std::fs::write(&b_file, "[provider]\ntenant = \"tenant-b\"\n").unwrap();

        assert_ne!(a_file, b_file);
        assert_ne!(
            std::fs::read_to_string(a_file).unwrap(),
            std::fs::read_to_string(b_file).unwrap()
        );
    }

    #[tokio::test]
    async fn isolation_data_roots_are_distinct_and_disjoint() {
        let (_directory, account_a, account_b) = runtimes().await;
        let root_a = account_a.paths.root();
        let root_b = account_b.paths.root();

        assert!(root_a.is_dir());
        assert!(root_b.is_dir());
        assert_ne!(root_a, root_b);
        assert!(!root_a.starts_with(root_b));
        assert!(!root_b.starts_with(root_a));
    }

    #[tokio::test]
    async fn isolation_registry_and_path_guards_refuse_cross_tenant_paths() {
        let directory = tempfile::tempdir().unwrap();
        let control =
            Arc::new(ControlStore::open_sync(directory.path().join("control.sqlite3")).unwrap());
        let registry = AccountRegistry::new(control, directory.path());
        let runtime_a = registry.runtime("tenant-a").await.unwrap();
        let runtime_b = registry.runtime("tenant-b").await.unwrap();

        assert_ne!(runtime_a.paths.root(), runtime_b.paths.root());
        assert_eq!(
            runtime_a.paths.root(),
            directory.path().join("accounts/tenant-a")
        );
        assert_eq!(
            runtime_b.paths.root(),
            directory.path().join("accounts/tenant-b")
        );
        assert!(registry.runtime("../tenant-b").await.is_err());
        assert!(registry.paths("tenant-a/../../tenant-b").is_err());
        assert!(
            runtime_a
                .paths
                .resolve_within("../tenant-b/eggui.sqlite3")
                .is_err()
        );
    }
}
