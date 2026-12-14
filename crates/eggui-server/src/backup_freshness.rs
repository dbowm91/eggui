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

use std::{
    collections::{BTreeMap, HashMap},
    sync::OnceLock,
    time::{Duration, Instant},
};

use axum::{
    Json,
    extract::{Extension, Query},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eggui_control::{ControlError, ControlStore};
use serde::{Deserialize, Serialize};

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
    /// The accounts in this bounded page, with their backup state.
    pub accounts: Vec<AccountBackupView>,
    /// Installation-wide account count.
    pub account_count: usize,
    /// Continue the freshness account keyset when another page exists.
    pub next_cursor: Option<String>,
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
#[cfg(test)]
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
        account_count: views.len(),
        accounts: views,
        next_cursor: None,
        accounts_without_backup: without_backup,
        accounts_with_stale_backup: stale,
        accounts_stale: stale_total,
    })
}

const FRESHNESS_SUMMARY_TTL: Duration = Duration::from_secs(60);
const FRESHNESS_PAGE_DEFAULT: usize = 100;
const FRESHNESS_PAGE_MAX: usize = 500;

#[derive(Debug, Default, Clone, Copy)]
struct FreshnessSummary {
    account_count: usize,
    accounts_without_backup: usize,
    accounts_with_stale_backup: usize,
    accounts_stale: usize,
}

#[derive(Debug, Clone, Copy)]
struct CachedFreshnessSummary {
    value: FreshnessSummary,
    refreshed_at: Instant,
}

static FRESHNESS_SUMMARY_CACHE: OnceLock<
    tokio::sync::Mutex<HashMap<String, CachedFreshnessSummary>>,
> = OnceLock::new();

async fn refresh_freshness_summary(
    control: &ControlStore,
    now: i64,
) -> Result<FreshnessSummary, ControlError> {
    let intervals = backup_interval::read_interval_settings(control).await?;
    let times = read_backup_times(control).await?;
    let mut summary = FreshnessSummary::default();
    let mut cursor = None;
    loop {
        let page = control.list_accounts_page(500, cursor.as_deref()).await?;
        for account in page.items {
            summary.account_count += 1;
            let interval = backup_interval::interval_from_settings(&intervals, &account.id);
            let last = times
                .get(&freshness_key(&account.id))
                .and_then(|value| value.trim().parse::<i64>().ok());
            match last.map(|last| (now - last).max(0)) {
                None => {
                    summary.accounts_without_backup += 1;
                    summary.accounts_stale += 1;
                }
                Some(age) if age > interval.interval_ms => {
                    summary.accounts_with_stale_backup += 1;
                    summary.accounts_stale += 1;
                }
                Some(_) => {}
            }
        }
        cursor = page.next_cursor;
        if cursor.is_none() {
            break;
        }
    }
    Ok(summary)
}

async fn cached_freshness_summary(
    control: &ControlStore,
    cache_key: &str,
    now: i64,
) -> Result<FreshnessSummary, ControlError> {
    let cache = FRESHNESS_SUMMARY_CACHE.get_or_init(|| tokio::sync::Mutex::new(HashMap::new()));
    // Holding this mutex through refresh coalesces concurrent probes into one
    // installation scan; cache keys keep the result local to the serving node.
    let mut cache = cache.lock().await;
    if let Some(entry) = cache.get(cache_key)
        && entry.refreshed_at.elapsed() < FRESHNESS_SUMMARY_TTL
    {
        return Ok(entry.value);
    }
    let value = refresh_freshness_summary(control, now).await?;
    cache.insert(
        cache_key.to_owned(),
        CachedFreshnessSummary {
            value,
            refreshed_at: Instant::now(),
        },
    );
    Ok(value)
}

/// Cached installation-wide stale count for node-scoped readiness.
pub async fn cached_stale_backup_accounts(
    control: &ControlStore,
    cache_key: &str,
    now: i64,
) -> Result<usize, ControlError> {
    Ok(cached_freshness_summary(control, cache_key, now)
        .await?
        .accounts_stale)
}

/// Build a bounded freshness page with an installation-wide summary.
pub async fn freshness_report_page(
    control: &ControlStore,
    cache_key: &str,
    now: i64,
    limit: usize,
    cursor: Option<&str>,
) -> Result<BackupFreshnessReport, ControlError> {
    let page = control.list_accounts_page(limit, cursor).await?;
    let summary = cached_freshness_summary(control, cache_key, now).await?;
    let mut keys = Vec::with_capacity(page.items.len() * 2);
    for account in &page.items {
        keys.push(backup_interval::interval_key(&account.id));
        keys.push(freshness_key(&account.id));
    }
    let settings = control.server_settings_by_keys(&keys).await?;
    let mut accounts = Vec::with_capacity(page.items.len());
    for account in page.items {
        let interval = backup_interval::interval_from_settings(&settings, &account.id);
        let last = settings
            .get(&freshness_key(&account.id))
            .and_then(|value| value.trim().parse::<i64>().ok());
        let age = last.map(|last| (now - last).max(0));
        accounts.push(AccountBackupView {
            account_id: account.id,
            username: account.username,
            last_backup_at_ms: last,
            backup_age_ms: age,
            interval_ms: interval.interval_ms,
            interval_source: interval.source,
            stale: age.is_none_or(|age| age > interval.interval_ms),
        });
    }
    Ok(BackupFreshnessReport {
        stale_after_ms: DEFAULT_STALE_AFTER_MS,
        accounts,
        account_count: summary.account_count,
        next_cursor: page.next_cursor,
        accounts_without_backup: summary.accounts_without_backup,
        accounts_with_stale_backup: summary.accounts_with_stale_backup,
        accounts_stale: summary.accounts_stale,
    })
}

/// Query parameters for one bounded backup-freshness page.
#[derive(Debug, Deserialize)]
pub struct BackupFreshnessQuery {
    pub limit: Option<usize>,
    pub cursor: Option<String>,
}

/// Report a bounded page of backup freshness plus exact installation-wide counts.
pub async fn backup_freshness(
    state: AppState,
    Extension(context): Extension<auth::AccountContext>,
    Query(query): Query<BackupFreshnessQuery>,
) -> Response {
    if let Some(refusal) = admin::refuse_permission(&context, "server.read") {
        return refusal;
    }
    let limit = query.limit.unwrap_or(FRESHNESS_PAGE_DEFAULT);
    if !(1..=FRESHNESS_PAGE_MAX).contains(&limit) {
        return admin::bad_request(
            "invalid_limit",
            &format!("The backup page limit must be between 1 and {FRESHNESS_PAGE_MAX}."),
        );
    }
    let cache_key = state
        .node_identity
        .as_ref()
        .map(|identity| identity.node_id.as_str())
        .unwrap_or("local");
    match freshness_report_page(
        &state.auth.control,
        cache_key,
        now_ms(),
        limit,
        query.cursor.as_deref(),
    )
    .await
    {
        Ok(report) => (StatusCode::OK, Json(report)).into_response(),
        Err(error) if error.0 == "invalid_cursor" => {
            admin::bad_request("invalid_cursor", "The backup page cursor is invalid.")
        }
        Err(error) => admin::control_failure(&error),
    }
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

    #[tokio::test]
    async fn freshness_pages_walk_every_account_and_keep_global_totals() {
        let (control, _directory) = control_store().await;
        for id in ["acct-a", "acct-b", "acct-c"] {
            account(&control, id).await;
        }
        let now = 1_700_000_000_000;
        record_backup(&control, "acct-a", now).await.unwrap();
        record_backup(&control, "acct-c", now - DEFAULT_STALE_AFTER_MS - 1)
            .await
            .unwrap();
        let cache_key = format!("freshness-test-{}", uuid::Uuid::new_v4());

        let first = freshness_report_page(&control, &cache_key, now, 2, None)
            .await
            .unwrap();
        assert_eq!(first.accounts.len(), 2);
        assert_eq!(first.account_count, 3);
        assert_eq!(first.accounts_without_backup, 1);
        assert_eq!(first.accounts_with_stale_backup, 1);
        assert_eq!(first.accounts_stale, 2);
        let cursor = first.next_cursor.clone().expect("first page continues");
        let second = freshness_report_page(&control, &cache_key, now, 2, Some(&cursor))
            .await
            .unwrap();
        assert_eq!(second.accounts.len(), 1);
        assert!(second.next_cursor.is_none());
        let mut ids: Vec<_> = first
            .accounts
            .into_iter()
            .chain(second.accounts)
            .map(|view| view.account_id)
            .collect();
        ids.sort();
        assert_eq!(ids, vec!["acct-a", "acct-b", "acct-c"]);
        assert_eq!(
            freshness_report_page(&control, &cache_key, now, 2, Some("bad-cursor"))
                .await
                .unwrap_err()
                .0,
            "invalid_cursor"
        );
    }

    #[tokio::test]
    async fn freshness_summary_cache_coalesces_and_expires_by_ttl() {
        let (control, _directory) = control_store().await;
        account(&control, "acct-cache").await;
        let now = 1_700_000_000_000;
        let cache_key = format!("freshness-cache-test-{}", uuid::Uuid::new_v4());
        let (first, concurrent) = tokio::join!(
            cached_stale_backup_accounts(&control, &cache_key, now),
            cached_stale_backup_accounts(&control, &cache_key, now),
        );
        assert_eq!(first.unwrap(), 1);
        assert_eq!(concurrent.unwrap(), 1);
        assert_eq!(
            freshness_report(&control, now)
                .await
                .unwrap()
                .accounts_stale,
            1
        );

        record_backup(&control, "acct-cache", now).await.unwrap();
        assert_eq!(
            cached_stale_backup_accounts(&control, &cache_key, now)
                .await
                .unwrap(),
            1
        );
        assert_eq!(
            freshness_report(&control, now)
                .await
                .unwrap()
                .accounts_stale,
            0
        );

        let expired_at =
            std::time::Instant::now() - FRESHNESS_SUMMARY_TTL - std::time::Duration::from_secs(1);
        FRESHNESS_SUMMARY_CACHE
            .get()
            .expect("freshness cache initialized")
            .lock()
            .await
            .get_mut(&cache_key)
            .expect("cached summary exists")
            .refreshed_at = expired_at;
        assert_eq!(
            cached_stale_backup_accounts(&control, &cache_key, now)
                .await
                .unwrap(),
            0,
            "an expired summary is refreshed"
        );
    }
}
