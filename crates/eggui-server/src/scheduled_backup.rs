//! H016: the scheduled per-account backup.
//!
//! H012 made a per-account bundle the restore story and recorded when each
//! account was last backed up. H016 makes the backup happen on the
//! account's own interval instead of waiting for an operator to remember.
//!
//! The scheduled backup runs where the account is placed, under the same
//! account lease as every other per-account work, and it writes its bundle
//! through the same export path the operator's backup command uses. One
//! bundle writer means a bundle written by the scheduler and a bundle
//! written by hand are the same bytes with the same manifest, so one
//! restore path serves both.

use std::{
    fs,
    path::{Path, PathBuf},
};

use eggui_control::{ControlError, ControlStore, WorkItem, WorkItemState};

use crate::worker_fleet::WorkDisposition;
use crate::{AppState, account_move, backup_freshness, backup_interval};

/// The queue kind of a scheduled backup.
pub const KIND_BACKUP: &str = "backup";

/// How many bundles of one account are kept.
///
/// A scheduled backup writes a bundle every interval, so without a bound
/// the backup directory would grow until the disk fills. The newest bundles
/// are the restore points that matter, and the older ones are removed only
/// after a newer bundle has been published.
pub const RETAINED_BACKUPS_PER_ACCOUNT: usize = 3;

/// Stable ID for one account's scheduled backup.
///
/// The id is stable per account, so the projection is idempotent: a
/// projection that runs twice does not queue the backup twice.
pub fn backup_work_item_id(account_id: &str) -> String {
    format!("backup:{account_id}")
}

/// The name one bundle is written under.
///
/// The timestamp leads the name, so the bundles of one account sort by age.
pub fn bundle_file_name(now_ms: i64) -> String {
    format!("{:013}-{}.tar.gz", now_ms, uuid::Uuid::new_v4().simple())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BackupProjectionStage {
    PlacementPage,
    SettingsRead,
    WorkItemsRead,
    Enqueue,
}

/// Project every account on one node whose own backup interval has elapsed.
///
/// An account is due when its last backup is older than its own interval,
/// and an account that was never backed up is due now. Accounts that are
/// moving, or whose node is unreachable, are left alone: a backup runs
/// only where the account is placed.
///
/// The projection is scoped to the node that runs it and to the kinds the
/// worker claims. A worker that does not claim the backup kind enqueues
/// nothing: a queued backup nobody claims would be a stalled queue to
/// readiness, so the node would answer 503 without anything being wrong
/// with the account.
///
/// The projection reads the control plane only. It never opens an account
/// directory, so a projection may run while the cluster is busy.
#[cfg(test)]
pub async fn project_due_backups(
    control: &ControlStore,
    kinds: &[String],
    node_id: &str,
    now_ms: i64,
    limit: usize,
) -> Result<usize, ControlError> {
    let mut cursor = None;
    project_due_backups_with_cursor(control, kinds, node_id, now_ms, limit, &mut cursor).await
}

/// Project one bounded placement page and retain its cursor across worker ticks.
pub async fn project_due_backups_with_cursor(
    control: &ControlStore,
    kinds: &[String],
    node_id: &str,
    now_ms: i64,
    limit: usize,
    cursor: &mut Option<String>,
) -> Result<usize, ControlError> {
    project_due_backups_with_cursor_hook(control, kinds, node_id, now_ms, limit, cursor, |_| Ok(()))
        .await
}

async fn project_due_backups_with_cursor_hook<F>(
    control: &ControlStore,
    kinds: &[String],
    node_id: &str,
    now_ms: i64,
    limit: usize,
    cursor: &mut Option<String>,
    mut before_stage: F,
) -> Result<usize, ControlError>
where
    F: FnMut(BackupProjectionStage) -> Result<(), ControlError>,
{
    if limit == 0 || !kinds.iter().any(|kind| kind == KIND_BACKUP) {
        return Ok(0);
    }
    before_stage(BackupProjectionStage::PlacementPage)?;
    let page = control
        .list_placements_page_for_node(node_id, limit, cursor.as_deref())
        .await?;
    let next_cursor = page.next_cursor;
    let placements = page.items;
    if placements.is_empty() {
        *cursor = next_cursor;
        return Ok(0);
    }

    let interval_keys: Vec<String> = placements
        .iter()
        .map(|placement| backup_interval::interval_key(&placement.account_id))
        .collect();
    let freshness_keys: Vec<String> = placements
        .iter()
        .map(|placement| backup_freshness::freshness_key(&placement.account_id))
        .collect();
    let setting_keys: Vec<String> = interval_keys
        .iter()
        .chain(freshness_keys.iter())
        .cloned()
        .collect();
    before_stage(BackupProjectionStage::SettingsRead)?;
    let settings = control.server_settings_by_keys(&setting_keys).await?;
    let ids: Vec<String> = placements
        .iter()
        .map(|placement| backup_work_item_id(&placement.account_id))
        .collect();
    before_stage(BackupProjectionStage::WorkItemsRead)?;
    let existing: std::collections::HashMap<String, WorkItem> = control
        .work_items_by_ids(&ids)
        .await?
        .into_iter()
        .map(|item| (item.id.clone(), item))
        .collect();

    let mut queued = Vec::new();
    for placement in placements {
        let account_id = placement.account_id;
        let interval = backup_interval::interval_from_settings(&settings, &account_id);
        let last = settings
            .get(&backup_freshness::freshness_key(&account_id))
            .and_then(|value| value.trim().parse::<i64>().ok());
        let computed_due_at_ms = last
            .map(|last| last.saturating_add(interval.interval_ms))
            .unwrap_or(now_ms);
        if computed_due_at_ms > now_ms {
            continue;
        }
        let id = backup_work_item_id(&account_id);
        let mut due_at_ms = computed_due_at_ms;
        if let Some(item) = existing.get(&id) {
            match item.state {
                WorkItemState::Leased | WorkItemState::Queued => continue,
                WorkItemState::Failed => {
                    due_at_ms = now_ms.saturating_add(interval.interval_ms);
                }
                WorkItemState::Done | WorkItemState::Cancelled => {}
            }
        }
        queued.push(WorkItem {
            id,
            kind: KIND_BACKUP.to_owned(),
            account_id,
            node_id: node_id.to_owned(),
            due_at_ms,
            state: WorkItemState::Queued,
            attempts: 0,
            lease_owner: None,
            lease_until_ms: None,
            payload_json: None,
            last_error: None,
            updated_at_ms: now_ms,
        });
    }
    let projected = queued.len();
    if !queued.is_empty() {
        before_stage(BackupProjectionStage::Enqueue)?;
        control.enqueue_work_items(&queued).await?;
    }
    *cursor = next_cursor;
    Ok(projected)
}

/// Run one account's scheduled backup.
///
/// The bundle is written beside the account's other bundles and published
/// by a rename, so a half-written bundle is never visible as a restore
/// point. The freshness time moves only after the bundle is written and
/// verified, so a failed backup advances neither the bundle nor the time.
///
/// The next attempt is one interval away whether the backup succeeded or
/// failed, so a broken account is neither hammered nor hidden. That holds for
/// a control-plane failure too: an interval that cannot be read, and a
/// freshness time that cannot be written, are reported as that one-interval
/// failure rather than as a handler error, because the queue answers a handler
/// error with its own 1 s–8 s backoff and would re-export a bundle that was
/// already written. Without a readable interval the accepted default stands
/// in for it.
pub async fn run_account_backup(
    base_state: &AppState,
    backup_dir: PathBuf,
    item: WorkItem,
) -> Result<WorkDisposition, String> {
    let account_id = item.account_id.clone();
    let control = &base_state.auth.control;
    let registry =
        base_state.auth.accounts.clone().ok_or_else(|| {
            "the account registry is unavailable in the worker process".to_owned()
        })?;
    let data_dir = registry.data_dir().to_path_buf();
    let now = eggui_control::now_ms();
    let interval = match backup_interval::read_interval(control, &account_id).await {
        Ok(interval) => interval.interval_ms,
        Err(error) => {
            tracing::warn!(
                account_id = %account_id,
                error = %error,
                "The backup interval could not be read"
            );
            return Ok(WorkDisposition::Fail {
                error: format!("the backup interval could not be read: {error}"),
                retry_at_ms: now.saturating_add(backup_interval::DEFAULT_BACKUP_INTERVAL_MS),
            });
        }
    };
    let target_dir = backup_dir.join(&account_id);
    let bundle = target_dir.join(bundle_file_name(now));
    match account_move::write_account_bundle(control, &data_dir, &account_id, &bundle).await {
        Ok(report) => {
            if let Err(error) = backup_freshness::record_backup(control, &account_id, now).await {
                tracing::warn!(
                    account_id = %account_id,
                    error = %error,
                    bundle = %bundle.display(),
                    "The scheduled backup wrote a bundle but could not record its time"
                );
                return Ok(WorkDisposition::Fail {
                    error: format!("the backup time could not be recorded: {error}"),
                    retry_at_ms: now.saturating_add(interval),
                });
            }
            prune_old_bundles(&target_dir);
            tracing::info!(
                account_id = %account_id,
                files = report.files,
                bytes = report.bytes,
                bundle = %bundle.display(),
                "The scheduled backup wrote a bundle"
            );
            Ok(WorkDisposition::RescheduleAt(now + interval))
        }
        Err(error) => {
            tracing::warn!(
                account_id = %account_id,
                error = %error,
                "The scheduled backup wrote no bundle"
            );
            Ok(WorkDisposition::Fail {
                error: error.to_string(),
                retry_at_ms: now + interval,
            })
        }
    }
}

/// Keep the newest bundles of one account and remove the older ones.
///
/// The bundles are named by the moment they were taken, so the name order
/// is the age order.
fn prune_old_bundles(directory: &Path) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    let mut bundles: Vec<String> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".tar.gz") && !name.starts_with(".eggui-bundle-"))
        .collect();
    if bundles.len() <= RETAINED_BACKUPS_PER_ACCOUNT {
        return;
    }
    bundles.sort();
    let excess = bundles.len() - RETAINED_BACKUPS_PER_ACCOUNT;
    for stale in bundles.iter().take(excess) {
        let _ = fs::remove_file(directory.join(stale));
    }
}

#[cfg(test)]
mod gate;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bundle_name_sorts_by_age() {
        let older = bundle_file_name(1_700_000_000_000);
        let newer = bundle_file_name(1_700_000_060_000);
        assert!(older < newer, "the older bundle must sort first");
        assert!(older.ends_with(".tar.gz"));
    }

    #[test]
    fn pruning_keeps_the_newest_bundles() {
        let directory = tempfile::tempdir().expect("create a temporary directory");
        for index in 0..5 {
            let name = bundle_file_name(1_700_000_000_000 + index * 1000);
            fs::write(directory.path().join(name), b"bundle").expect("write the bundle");
        }
        // A partial bundle is not a restore point and must survive the
        // prune: it may be the bundle of a backup that is still running.
        let partial = directory.path().join(".eggui-bundle-pending.partial");
        fs::write(&partial, b"partial").expect("write the partial bundle");

        prune_old_bundles(directory.path());

        let remaining: Vec<String> = fs::read_dir(directory.path())
            .expect("read the directory")
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            remaining
                .iter()
                .filter(|name| name.ends_with(".tar.gz"))
                .count(),
            RETAINED_BACKUPS_PER_ACCOUNT
        );
        assert!(remaining.contains(&partial.file_name().unwrap().to_string_lossy().into_owned()));
    }
}
