//! H012: when each account was last backed up.
//!
//! H012 makes a per-account bundle the restore story: a node whose disk is
//! gone is restored from the last backup of that account. A restore is only
//! as good as the last backup, so an administrator needs to see which
//! accounts have a recent one and which have none.
//!
//! The times live in the control plane's server settings, one key per
//! account. A key per account rather than one map for every account means
//! two backups of two accounts cannot overwrite each other, and an account
//! that was never backed up is simply a key that is not there.
//!
//! The key never leaves the control plane and carries no content: it says
//! when a bundle was written, not what was in it.

use axum::{
    Json,
    extract::Extension,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eggui_control::{ControlError, ControlStore};
use serde::Serialize;

use crate::{AppState, admin, auth, now_ms};

/// The prefix the per-account backup times live under.
pub const BACKUP_FRESHNESS_PREFIX: &str = "account_backup_freshness/";

/// The age after which an account's backup counts as stale.
///
/// A day is the default because it is the interval the plan expects a
/// scheduled job to run at.
pub const DEFAULT_STALE_AFTER_MS: i64 = 24 * 60 * 60 * 1000;

/// The key one account's backup time lives under.
pub fn freshness_key(account_id: &str) -> String {
    format!("{BACKUP_FRESHNESS_PREFIX}{account_id}")
}

/// Record that an account was backed up.
///
/// The write is one key, so two accounts backed up at the same time cannot
/// lose each other's time.
pub async fn record_backup(
    control: &ControlStore,
    account_id: &str,
    at_ms: i64,
) -> Result<(), ControlError> {
    control
        .set_server_setting(&freshness_key(account_id), &at_ms.to_string())
        .await
}

/// Read when one account was last backed up.
///
/// `None` means the account was never backed up.
pub async fn read_backup_time(
    control: &ControlStore,
    account_id: &str,
) -> Result<Option<i64>, ControlError> {
    Ok(control
        .server_setting(&freshness_key(account_id))
        .await?
        .and_then(|value| value.trim().parse::<i64>().ok()))
}

/// One account's backup state.
#[derive(Debug, Clone, Serialize)]
pub struct AccountBackupView {
    /// The account.
    pub account_id: String,
    /// The account's username.
    pub username: String,
    /// When the account was last backed up.
    pub last_backup_at_ms: Option<i64>,
    /// How long ago that was.
    pub backup_age_ms: Option<i64>,
    /// Whether the account has no backup or an old one.
    pub stale: bool,
}

/// The backup freshness report.
#[derive(Debug, Clone, Serialize)]
pub struct BackupFreshnessReport {
    /// The age after which a backup counts as stale.
    pub stale_after_ms: i64,
    /// Every account, with its backup state.
    pub accounts: Vec<AccountBackupView>,
    /// How many accounts have never been backed up.
    pub accounts_without_backup: usize,
    /// How many accounts have a backup that is older than the window.
    pub accounts_with_stale_backup: usize,
}

/// Report the backup freshness of every account.
///
/// The report reads the control plane and never an account directory, so it
/// is safe to run while the cluster is busy.
pub async fn backup_freshness(
    state: AppState,
    Extension(context): Extension<auth::AccountContext>,
) -> Response {
    if let Some(refusal) = admin::refuse_permission(&context, "server.read") {
        return refusal;
    }
    let control = &state.auth.control;
    let accounts = match control.list_accounts().await {
        Ok(accounts) => accounts,
        Err(error) => return admin::control_failure(&error),
    };
    let now = now_ms();
    let mut views: Vec<AccountBackupView> = Vec::with_capacity(accounts.len());
    let mut without_backup = 0usize;
    let mut stale = 0usize;
    for account in accounts {
        let last = match read_backup_time(control, &account.id).await {
            Ok(last) => last,
            Err(error) => return admin::control_failure(&error),
        };
        let age = last.map(|last| (now - last).max(0));
        let is_stale = match age {
            None => {
                without_backup += 1;
                true
            }
            Some(age) if age > DEFAULT_STALE_AFTER_MS => {
                stale += 1;
                true
            }
            Some(_) => false,
        };
        views.push(AccountBackupView {
            account_id: account.id,
            username: account.username,
            last_backup_at_ms: last,
            backup_age_ms: age,
            stale: is_stale,
        });
    }
    (
        StatusCode::OK,
        Json(BackupFreshnessReport {
            stale_after_ms: DEFAULT_STALE_AFTER_MS,
            accounts: views,
            accounts_without_backup: without_backup,
            accounts_with_stale_backup: stale,
        }),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    async fn control_store() -> (Arc<ControlStore>, tempfile::TempDir) {
        let directory = tempfile::tempdir().expect("create a temporary control directory");
        let control = ControlStore::open(directory.path().join("control.sqlite3"))
            .await
            .expect("open the control store");
        (Arc::new(control), directory)
    }

    #[tokio::test]
    async fn one_accounts_backup_time_does_not_touch_anothers() {
        let (control, _directory) = control_store().await;
        assert_eq!(read_backup_time(&control, "acct-a").await.unwrap(), None);

        record_backup(&control, "acct-a", 1_700_000_000_000)
            .await
            .expect("record the backup time");
        assert_eq!(
            read_backup_time(&control, "acct-a").await.unwrap(),
            Some(1_700_000_000_000)
        );
        assert_eq!(
            read_backup_time(&control, "acct-b").await.unwrap(),
            None,
            "one account's backup must not record another account's time"
        );

        record_backup(&control, "acct-a", 1_700_000_060_000)
            .await
            .expect("record the later backup time");
        assert_eq!(
            read_backup_time(&control, "acct-a").await.unwrap(),
            Some(1_700_000_060_000)
        );
    }

    #[tokio::test]
    async fn the_freshness_key_is_namespaced_per_account() {
        assert_eq!(freshness_key("acct-a"), "account_backup_freshness/acct-a");
        assert_ne!(freshness_key("acct-a"), freshness_key("acct-b"));
    }
}
