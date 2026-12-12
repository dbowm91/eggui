//! Hosting H002: one account's content services, opened together.

use std::path::PathBuf;
use std::sync::Arc;

use eggui_control::ControlStore;

use super::paths::{AccountError, AccountPaths};
use crate::{AttachmentStore, coding, mcp};

/// Everything one account needs to serve its own content.
#[derive(Clone)]
pub struct AccountRuntime {
    /// The account this runtime belongs to.
    pub account_id: String,
    /// The account's data root and the paths inside it.
    pub paths: AccountPaths,
    /// The account's content database. Its schema is the existing one.
    pub store: eggui_store::Store,
    /// The account's own provider connections.
    pub providers: eggui_integrations::ProviderManager,
    /// The account's attachments.
    pub attachments: AttachmentStore,
    /// The account's MCP client configuration.
    pub mcp: mcp::McpHost,
    /// The account's coding runtime.
    pub coding: coding::RuntimeManager,
    /// The account's coding workspaces.
    pub coding_workspaces: coding::WorkspaceSupervisor,
    /// The account's coding delegate.
    pub coding_delegate: coding::CodingDelegate,
}

impl std::fmt::Debug for AccountRuntime {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("AccountRuntime")
            .field("account_id", &self.account_id)
            .field("root", &self.paths.root())
            .finish_non_exhaustive()
    }
}

impl AccountRuntime {
    /// Open one account's services. A failure leaves the other accounts
    /// serving; the caller turns the error into `account_unavailable`.
    pub async fn open(
        account_id: &str,
        paths: AccountPaths,
        control: Arc<ControlStore>,
    ) -> Result<Self, AccountError> {
        paths.ensure()?;
        let store = eggui_store::Store::open(paths.database())
            .await
            .map_err(|error| {
                AccountError(format!("The account database could not be opened: {error}"))
            })?;
        let providers = eggui_integrations::ProviderManager::open(paths.providers_file())
            .await
            .map_err(|error| {
                AccountError(format!(
                    "The account providers could not be opened: {error}"
                ))
            })?;
        // Every path comes from the guard, so a crafted name can never
        // reach outside the account root.
        let attachments_dir = paths
            .resolve_within("attachments")
            .map_err(|error| AccountError(error.0))?;
        // H014: the account's backend decides where its attachment bytes
        // live. An account on the bucket backend never touches the node's
        // attachment directory.
        let attachments =
            crate::blob_service::attachment_store(attachments_dir, account_id, &store, control)
                .await;
        let mcp_enabled = store.mcp_enabled().await.unwrap_or(true);
        let mcp =
            mcp::McpHost::load(paths.mcp_file(), store.clone(), mcp_enabled).map_err(|error| {
                AccountError(format!("The account MCP configuration is invalid: {error}"))
            })?;
        let root: PathBuf = paths.root().to_path_buf();
        let coding = coding::RuntimeManager::new(&root);
        let coding_workspaces =
            coding::WorkspaceSupervisor::new(&root, store.clone(), coding.clone());
        let coding_delegate = coding::CodingDelegate::new(coding_workspaces.clone());
        Ok(Self {
            account_id: account_id.to_owned(),
            paths,
            store,
            providers,
            attachments,
            mcp,
            coding,
            coding_workspaces,
            coding_delegate,
        })
    }
}
