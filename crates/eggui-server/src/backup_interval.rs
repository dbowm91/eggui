//! H016: the per-account backup interval.
//!
//! ADR-0049 accepted 24 hours as the interval a hosted account is backed up
//! on, with a shorter interval allowed per account and no longer one. This
//! module holds that decision as a fact of the running system instead of an
//! operator habit: the interval is a control-plane setting per account, an
//! administrator reads and writes it, and every other part of the system
//! asks this module what an account's interval is.
//!
//! The interval is configuration, not content. It never enters a bundle, an
//! export or a log line, and it says nothing about the account itself. It
//! rides the control plane's server-settings table, so the control-plane
//! schema version does not move and the content schema is untouched.

use std::collections::BTreeMap;

use axum::{
    Json,
    extract::{Extension, Path as AxumPath},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eggui_control::{ControlError, ControlStore};
use serde::{Deserialize, Serialize};

use crate::{AppState, admin, auth};

/// The prefix a per-account backup interval lives under.
pub const BACKUP_INTERVAL_PREFIX: &str = "account_backup_interval/";

/// The interval an account is backed up on when no interval is set.
///
/// This is the value ADR-0049 accepted for a hosted account.
pub const DEFAULT_BACKUP_INTERVAL_MS: i64 = 24 * 60 * 60 * 1000;

/// The longest interval a hosted account may be given.
///
/// ADR-0049 accepted 24 hours and holds that a longer interval is out of
/// policy, so the route refuses one and names the accepted value. Changing
/// this limit takes a new owner decision, not a configuration value.
pub const MAX_BACKUP_INTERVAL_MS: i64 = DEFAULT_BACKUP_INTERVAL_MS;

/// The shortest interval the scheduler accepts.
///
/// This is an engineering floor rather than a policy limit. A zero or
/// negative interval would ask for a backup as fast as the worker can run
/// one, which is a denial of service against the account's own disk.
pub const MIN_BACKUP_INTERVAL_MS: i64 = 1_000;

/// The key one account's backup interval lives under.
pub fn interval_key(account_id: &str) -> String {
    format!("{BACKUP_INTERVAL_PREFIX}{account_id}")
}

/// Where an account's interval came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum IntervalSource {
    /// No accepted interval is set, so the default applies.
    Default,
    /// An administrator set this account's interval.
    Account,
}

/// One account's backup interval.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct BackupInterval {
    /// The interval in milliseconds.
    pub interval_ms: i64,
    /// Whether the interval was set for the account or defaulted.
    pub source: IntervalSource,
}

/// Why an interval was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IntervalRefusal {
    /// The interval is longer than the accepted one.
    TooLong {
        /// The interval that was asked for.
        requested_ms: i64,
    },
    /// The interval is shorter than the scheduler accepts.
    TooShort {
        /// The interval that was asked for.
        requested_ms: i64,
    },
    /// The control plane refused the write.
    Control(String),
}

impl IntervalRefusal {
    /// The message the administrator reads.
    ///
    /// The too-long refusal names the accepted value, because the accepted
    /// value is what the operator has to come back to.
    pub fn message(&self) -> String {
        match self {
            Self::TooLong { .. } => format!(
                "The accepted backup interval is {} hours ({} ms). A longer interval is out of policy under ADR-0049, and changing it takes an owner decision rather than a configuration value.",
                MAX_BACKUP_INTERVAL_MS / 3_600_000,
                MAX_BACKUP_INTERVAL_MS
            ),
            Self::TooShort { requested_ms } => format!(
                "The shortest accepted backup interval is {} ms. An interval of {requested_ms} ms would ask for a backup as fast as the worker can run one.",
                MIN_BACKUP_INTERVAL_MS
            ),
            Self::Control(error) => {
                format!("The backup interval could not be recorded: {error}")
            }
        }
    }

    /// The code the refusal answers with.
    pub fn code(&self) -> &'static str {
        match self {
            Self::TooLong { .. } => "backup_interval_too_long",
            Self::TooShort { .. } => "backup_interval_too_short",
            Self::Control(_) => "backup_interval_not_recorded",
        }
    }
}

/// One account's interval, read out of a map of stored settings.
///
/// A missing key is the accepted default, an unreadable value is also the
/// default, and a stored value outside the accepted range is the default too:
/// a corrupt setting must never stop an account being backed up, and a
/// hand-written one must never make an account's backups run more often than
/// the accepted default.
pub fn interval_from_settings(
    settings: &BTreeMap<String, String>,
    account_id: &str,
) -> BackupInterval {
    let stored = settings
        .get(&interval_key(account_id))
        .and_then(|value| value.trim().parse::<i64>().ok());
    match stored {
        Some(interval_ms)
            if (MIN_BACKUP_INTERVAL_MS..=MAX_BACKUP_INTERVAL_MS).contains(&interval_ms) =>
        {
            BackupInterval {
                interval_ms,
                source: IntervalSource::Account,
            }
        }
        _ => BackupInterval {
            interval_ms: DEFAULT_BACKUP_INTERVAL_MS,
            source: IntervalSource::Default,
        },
    }
}

/// Read every stored account interval in one query.
pub async fn read_interval_settings(
    control: &ControlStore,
) -> Result<BTreeMap<String, String>, ControlError> {
    control
        .server_settings_with_prefix(BACKUP_INTERVAL_PREFIX)
        .await
}

/// Read one account's interval.
pub async fn read_interval(
    control: &ControlStore,
    account_id: &str,
) -> Result<BackupInterval, ControlError> {
    let value = control.server_setting(&interval_key(account_id)).await?;
    let mut settings = BTreeMap::new();
    if let Some(value) = value {
        settings.insert(interval_key(account_id), value);
    }
    Ok(interval_from_settings(&settings, account_id))
}

/// Set one account's interval.
///
/// The write is one key, so one account's interval never disturbs another's.
pub async fn set_interval(
    control: &ControlStore,
    account_id: &str,
    interval_ms: i64,
) -> Result<BackupInterval, IntervalRefusal> {
    if interval_ms > MAX_BACKUP_INTERVAL_MS {
        return Err(IntervalRefusal::TooLong {
            requested_ms: interval_ms,
        });
    }
    if interval_ms < MIN_BACKUP_INTERVAL_MS {
        return Err(IntervalRefusal::TooShort {
            requested_ms: interval_ms,
        });
    }
    control
        .set_server_setting(&interval_key(account_id), &interval_ms.to_string())
        .await
        .map_err(|error| IntervalRefusal::Control(error.to_string()))?;
    Ok(BackupInterval {
        interval_ms,
        source: IntervalSource::Account,
    })
}

/// The response body for one account's backup interval.
#[derive(Debug, Clone, Serialize)]
pub struct BackupIntervalView {
    /// The account the interval belongs to.
    pub account_id: String,
    /// The interval in milliseconds.
    pub interval_ms: i64,
    /// Whether the interval was set for the account or defaulted.
    pub interval_source: IntervalSource,
    /// The interval an account with no interval of its own is backed up on.
    pub default_interval_ms: i64,
    /// The longest interval a hosted account may be given.
    pub max_interval_ms: i64,
    /// The shortest interval the scheduler accepts.
    pub min_interval_ms: i64,
}

/// The request that sets one account's backup interval.
#[derive(Debug, Clone, Deserialize)]
pub struct SetBackupIntervalRequest {
    /// The interval in milliseconds.
    pub interval_ms: i64,
}

impl BackupInterval {
    /// The view an administrator reads.
    pub fn view(&self, account_id: &str) -> BackupIntervalView {
        BackupIntervalView {
            account_id: account_id.to_owned(),
            interval_ms: self.interval_ms,
            interval_source: self.source,
            default_interval_ms: DEFAULT_BACKUP_INTERVAL_MS,
            max_interval_ms: MAX_BACKUP_INTERVAL_MS,
            min_interval_ms: MIN_BACKUP_INTERVAL_MS,
        }
    }
}

/// Read one account's backup interval.
///
/// The route is admin-only, like the freshness report it sits beside, and
/// it reads the control plane only. An interval is configuration, so it
/// never opens an account directory.
pub async fn get_backup_interval(
    state: AppState,
    Extension(context): Extension<auth::AccountContext>,
    AxumPath(account_id): AxumPath<String>,
) -> Response {
    if let Some(refusal) = admin::refuse_permission(&context, "server.read") {
        return refusal;
    }
    let control = &state.auth.control;
    match control.account_by_id(&account_id).await {
        Ok(Some(_)) => {}
        Ok(None) => {
            return admin::not_found("account_not_found", "That account does not exist.");
        }
        Err(error) => return admin::control_failure(&error),
    }
    let interval = match read_interval(control, &account_id).await {
        Ok(interval) => interval,
        Err(error) => return admin::control_failure(&error),
    };
    (StatusCode::OK, Json(interval.view(&account_id))).into_response()
}

/// Set one account's backup interval.
///
/// An interval longer than the accepted one is refused, and the refusal
/// names the accepted value rather than only rejecting the request.
pub async fn set_backup_interval(
    state: AppState,
    Extension(context): Extension<auth::AccountContext>,
    AxumPath(account_id): AxumPath<String>,
    Json(payload): Json<SetBackupIntervalRequest>,
) -> Response {
    if let Some(refusal) = admin::refuse_permission(&context, "server.manage") {
        return refusal;
    }
    let control = &state.auth.control;
    match control.account_by_id(&account_id).await {
        Ok(Some(_)) => {}
        Ok(None) => {
            return admin::not_found("account_not_found", "That account does not exist.");
        }
        Err(error) => return admin::control_failure(&error),
    }
    match set_interval(control, &account_id, payload.interval_ms).await {
        Ok(interval) => (StatusCode::OK, Json(interval.view(&account_id))).into_response(),
        Err(refusal) => admin::bad_request(refusal.code(), &refusal.message()),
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

    #[test]
    fn an_absent_interval_is_the_accepted_default() {
        let settings = BTreeMap::new();
        let interval = interval_from_settings(&settings, "acct-a");
        assert_eq!(interval.interval_ms, DEFAULT_BACKUP_INTERVAL_MS);
        assert_eq!(interval.interval_ms, 24 * 60 * 60 * 1000);
        assert_eq!(interval.source, IntervalSource::Default);
    }

    #[test]
    fn a_stored_interval_is_read_back() {
        let mut settings = BTreeMap::new();
        settings.insert(interval_key("acct-a"), "3600000".to_owned());
        let interval = interval_from_settings(&settings, "acct-a");
        assert_eq!(interval.interval_ms, 3_600_000);
        assert_eq!(interval.source, IntervalSource::Account);
    }

    #[test]
    fn one_accounts_interval_does_not_reach_another() {
        let mut settings = BTreeMap::new();
        settings.insert(interval_key("acct-a"), "3600000".to_owned());
        let other = interval_from_settings(&settings, "acct-b");
        assert_eq!(other.interval_ms, DEFAULT_BACKUP_INTERVAL_MS);
        assert_eq!(other.source, IntervalSource::Default);
    }

    #[test]
    fn a_corrupt_interval_falls_back_to_the_default() {
        let mut settings = BTreeMap::new();
        settings.insert(interval_key("acct-a"), "not-a-number".to_owned());
        let interval = interval_from_settings(&settings, "acct-a");
        assert_eq!(interval.interval_ms, DEFAULT_BACKUP_INTERVAL_MS);
        assert_eq!(interval.source, IntervalSource::Default);
    }

    #[test]
    fn a_stored_interval_outside_the_accepted_range_is_the_default() {
        let mut settings = BTreeMap::new();
        // A hand-written zero asks for one backup per worker poll. Nothing
        // accepts it, so the account is backed up on the default instead.
        settings.insert(interval_key("acct-a"), "0".to_owned());
        let interval = interval_from_settings(&settings, "acct-a");
        assert_eq!(interval.interval_ms, DEFAULT_BACKUP_INTERVAL_MS);
        assert_eq!(interval.source, IntervalSource::Default);
        settings.insert(
            interval_key("acct-b"),
            (MAX_BACKUP_INTERVAL_MS * 4).to_string(),
        );
        let interval = interval_from_settings(&settings, "acct-b");
        assert_eq!(interval.interval_ms, DEFAULT_BACKUP_INTERVAL_MS);
        assert_eq!(interval.source, IntervalSource::Default);
    }

    #[tokio::test]
    async fn an_interval_longer_than_the_accepted_one_is_refused() {
        let (control, _directory) = control_store().await;
        let refusal = set_interval(&control, "acct-a", MAX_BACKUP_INTERVAL_MS + 1)
            .await
            .expect_err("a longer interval must be refused");
        assert_eq!(refusal.code(), "backup_interval_too_long");
        assert!(
            refusal.message().contains("24 hours"),
            "the refusal must name the accepted value: {}",
            refusal.message()
        );
        assert_eq!(
            read_interval(&control, "acct-a").await.unwrap().interval_ms,
            DEFAULT_BACKUP_INTERVAL_MS,
            "a refused interval must not be written"
        );
    }

    #[tokio::test]
    async fn a_shorter_interval_is_accepted_and_read_back() {
        let (control, _directory) = control_store().await;
        let hour = 60 * 60 * 1000;
        let written = set_interval(&control, "acct-a", hour)
            .await
            .expect("a shorter interval must be accepted");
        assert_eq!(written.interval_ms, hour);
        assert_eq!(written.source, IntervalSource::Account);
        let read = read_interval(&control, "acct-a").await.unwrap();
        assert_eq!(read.interval_ms, hour);
        assert_eq!(read.source, IntervalSource::Account);
        assert_eq!(
            read_interval(&control, "acct-b").await.unwrap().interval_ms,
            DEFAULT_BACKUP_INTERVAL_MS
        );
    }

    #[tokio::test]
    async fn an_interval_shorter_than_the_floor_is_refused() {
        let (control, _directory) = control_store().await;
        let refusal = set_interval(&control, "acct-a", MIN_BACKUP_INTERVAL_MS - 1)
            .await
            .expect_err("an interval below the floor must be refused");
        assert_eq!(refusal.code(), "backup_interval_too_short");
    }

    #[tokio::test]
    async fn every_stored_interval_is_read_in_one_pass() {
        let (control, _directory) = control_store().await;
        set_interval(&control, "acct-a", 3_600_000).await.unwrap();
        set_interval(&control, "acct-b", 7_200_000).await.unwrap();
        let settings = read_interval_settings(&control).await.unwrap();
        assert_eq!(settings.len(), 2);
        assert_eq!(
            interval_from_settings(&settings, "acct-a").interval_ms,
            3_600_000
        );
        assert_eq!(
            interval_from_settings(&settings, "acct-b").interval_ms,
            7_200_000
        );
    }
}
