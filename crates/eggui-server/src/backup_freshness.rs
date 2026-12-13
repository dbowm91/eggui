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
//! H016 gives each account its own backup interval, so staleness is judged
//! per account: an account on a one-hour interval goes stale after an hour,
//! and an account on the default interval goes stale after a day. The
//! report says which interval it judged against, so a stale account is
//! never a mystery.
//!
//! The key never leaves the control plane and carries no content: it says
//! when a bundle was written, not what was in it.

use std::collections::BTreeMap;

use axum::{
    Json,
    extract::Extension,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eggui_control::{ControlError, ControlStore};
use serde::Serialize;

use crate::backup_interval::{self, IntervalSource};
use crate::{AppState, admin, auth, now_ms};

/// The prefix the per-account backup times live under.
pub const BACKUP_FRESHNESS_PREFIX: &str = "account_backup_freshness/";

/// The interval an account with no interval of its own is judged against.
///
/// H016 made the interval per account. This is the value an account falls
/// back to, and the value ADR-0049 accepted for a hosted account.
pub const DEFAULT_STALE_AFTER_MS: i64 = backup_interval::DEFAULT_BACKUP_INTERVAL_MS;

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

/// Read every stored backup time in one query.
pub async fn read_backup_times(
    control: &ControlStore,
) -> Result<BTreeMap<String, String>, ControlError> {
    control
        .server_settings_with_prefix(BACKUP_FRESHNESS_PREFIX)
        .await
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
    /// The interval this account is judged against.
    pub interval_ms: i64,
    /// Whether the interval was set for the account or defaulted.
    pub interval_source: IntervalSource,
    /// Whether the account has no backup or an old one.
    pub stale: bool,
}

/// The backup freshness report.
#[derive(Debug, Clone, Serialize)]
pub struct BackupFreshnessReport {
    /// The interval an account with no interval of its own is judged against.
    pub stale_after_ms: i64,
    /// Every account, with its backup state.
    pub accounts: Vec<AccountBackupView>,
    /// How many accounts have never been backed up.
    pub accounts_without_backup: usize,
    /// How many accounts have a backup that is older than their own interval.
    pub accounts_with_stale_backup: usize,
    /// How many accounts do not meet their own interval at all.
    pub accounts_stale: usize,
}

/// Build the backup freshness report.
///
/// The report reads the control plane and never an account directory, so it
/// is safe to run while the cluster is busy. Both families of settings are
/// read in one query each, so the cost does not grow with a round trip per
/// account.
pub async fn freshness_report(
    control: &ControlStore,
    now: i64,
) -> Result<BackupFreshnessReport, ControlError> {
    let accounts = control.list_accounts().await?;
    let intervals = backup_interval::read_interval_settings(control).await?;
    let times = read_backup_times(control).await?;
    let mut views: Vec<AccountBackupView> = Vec::with_capacity(accounts.len());
    let mut without_backup = 0usize;
    let mut stale = 0usize;
    let mut stale_total = 0usize;
    for account in accounts {
        let interval = backup_interval::interval_from_settings(&intervals, &account.id);
        let last = times
            .get(&freshness_key(&account.id))
            .and_then(|value| value.trim().parse::<i64>().ok());
        let age = last.map(|last| (now - last).max(0));
        // An account is stale once its backup is older than its own
        // interval. An account that was never backed up is stale too: it
        // has no restore point at all.
        let is_stale = match age {
            None => {
                without_backup += 1;
                true
            }
            Some(age) if age > interval.interval_ms => {
                stale += 1;
                true
            }
            Some(_) => false,
        };
        if is_stale {
            stale_total += 1;
        }
        views.push(AccountBackupView {
            account_id: account.id,
            username: account.username,
            last_backup_at_ms: last,
            backup_age_ms: age,
            interval_ms: interval.interval_ms,
            interval_source: interval.source,
            stale: is_stale,
        });
    }
    Ok(BackupFreshnessReport {
        stale_after_ms: DEFAULT_STALE_AFTER_MS,
        accounts: views,
        accounts_without_backup: without_backup,
        accounts_with_stale_backup: stale,
        accounts_stale: stale_total,
    })
}

/// Report the backup freshness of every account.
pub async fn backup_freshness(
    state: AppState,
    Extension(context): Extension<auth::AccountContext>,
) -> Response {
    if let Some(refusal) = admin::refuse_permission(&context, "server.read") {
        return refusal;
    }
    let control = &state.auth.control;
    let report = match freshness_report(control, now_ms()).await {
        Ok(report) => report,
        Err(error) => return admin::control_failure(&error),
    };
    (StatusCode::OK, Json(report)).into_response()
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

    async fn account(control: &ControlStore, id: &str) {
        control
            .insert_account(&eggui_control::Account {
                id: id.to_owned(),
                username: id.to_owned(),
                display_name: id.to_owned(),
                password_hash: "unused-test-hash".into(),
                role: "admin".into(),
                role_id: "admin".into(),
                state: "active".into(),
                data_root: String::new(),
                disabled_at_ms: None,
                must_change_password: false,
                created_at_ms: 0,
                updated_at_ms: 0,
                last_login_at_ms: None,
            })
            .await
            .expect("insert the account");
    }

    #[tokio::test]
    async fn one_accounts_backup_time_does_not_touch_anothers() {
        let (control, _directory) = control_store().await;
        let times = read_backup_times(&control).await.unwrap();
        assert!(!times.contains_key(&freshness_key("acct-a")));

        record_backup(&control, "acct-a", 1_700_000_000_000)
            .await
            .expect("record the backup time");
        let times = read_backup_times(&control).await.unwrap();
        assert_eq!(
            times.get(&freshness_key("acct-a")).map(String::as_str),
            Some("1700000000000")
        );
        assert!(
            !times.contains_key(&freshness_key("acct-b")),
            "one account's backup must not record another account's time"
        );

        record_backup(&control, "acct-a", 1_700_000_060_000)
            .await
            .expect("record the later backup time");
        let times = read_backup_times(&control).await.unwrap();
        assert_eq!(
            times.get(&freshness_key("acct-a")).map(String::as_str),
            Some("1700000060000")
        );
    }

    #[tokio::test]
    async fn the_freshness_key_is_namespaced_per_account() {
        assert_eq!(freshness_key("acct-a"), "account_backup_freshness/acct-a");
        assert_ne!(freshness_key("acct-a"), freshness_key("acct-b"));
    }

    #[tokio::test]
    async fn an_account_with_no_backup_is_stale() {
        let (control, _directory) = control_store().await;
        account(&control, "acct-a").await;
        let report = freshness_report(&control, 1_700_000_000_000).await.unwrap();
        assert_eq!(report.accounts.len(), 1);
        assert!(report.accounts[0].stale);
        assert_eq!(report.accounts_without_backup, 1);
        assert_eq!(report.accounts_stale, 1);
        assert_eq!(report.accounts[0].interval_ms, DEFAULT_STALE_AFTER_MS);
        assert_eq!(report.accounts[0].interval_source, IntervalSource::Default);
    }

    #[tokio::test]
    async fn staleness_is_judged_against_the_accounts_own_interval() {
        let (control, _directory) = control_store().await;
        account(&control, "acct-a").await;
        let now = 1_700_000_000_000;
        let hour = 60 * 60 * 1000;
        backup_interval::set_interval(&control, "acct-a", hour)
            .await
            .expect("set the interval");
        record_backup(&control, "acct-a", now - hour).await.unwrap();

        // Exactly at the interval the backup is due, not yet stale.
        let report = freshness_report(&control, now).await.unwrap();
        assert!(!report.accounts[0].stale);
        assert_eq!(report.accounts[0].interval_ms, hour);
        assert_eq!(report.accounts[0].interval_source, IntervalSource::Account);

        // A minute later it is over the interval and therefore stale.
        let report = freshness_report(&control, now + 60_000).await.unwrap();
        assert!(report.accounts[0].stale);
        assert_eq!(report.accounts_with_stale_backup, 1);
        assert_eq!(report.accounts_stale, 1);
    }

    #[tokio::test]
    async fn a_short_interval_makes_an_account_stale_before_the_default_would() {
        let (control, _directory) = control_store().await;
        account(&control, "acct-a").await;
        account(&control, "acct-b").await;
        let now = 1_700_000_000_000;
        let hour = 60 * 60 * 1000;
        backup_interval::set_interval(&control, "acct-a", hour)
            .await
            .expect("set the interval");
        record_backup(&control, "acct-a", now - hour - 1)
            .await
            .unwrap();
        record_backup(&control, "acct-b", now - hour - 1)
            .await
            .unwrap();

        let report = freshness_report(&control, now).await.unwrap();
        let short = report
            .accounts
            .iter()
            .find(|view| view.account_id == "acct-a")
            .expect("the short-interval account");
        let default = report
            .accounts
            .iter()
            .find(|view| view.account_id == "acct-b")
            .expect("the default-interval account");
        assert!(short.stale, "the hour interval is over its own limit");
        assert!(
            !default.stale,
            "the default interval is not over its own limit"
        );
        assert_eq!(report.accounts_stale, 1);
    }
}
