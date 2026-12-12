//! H004 account-quota enforcement helpers.
//!
//! Storage reservations are serialized per account across measurement and write.
//! Global provider claims are per upstream request and remain pending until a
//! durable Usage event is committed with its accounting row.

use std::{fs, io, path::Path};

use axum::{http::StatusCode, response::Response};
use tokio::sync::OwnedMutexGuard;
use uuid::Uuid;

use crate::{AppState, api_error, now_ms};

const DAY_MS: i64 = 86_400_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TokenQuotaRefusal {
    Exceeded,
    Unavailable,
}

impl TokenQuotaRefusal {
    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::Exceeded => "quota_exceeded",
            Self::Unavailable => "quota_unavailable",
        }
    }

    pub(crate) fn message(self) -> &'static str {
        match self {
            Self::Exceeded => "The global_daily_token_budget quota has been reached.",
            Self::Unavailable => "The global_daily_token_budget quota could not be checked safely.",
        }
    }
}

pub(crate) fn token_quota_response(refusal: TokenQuotaRefusal) -> Response {
    let status = match refusal {
        TokenQuotaRefusal::Exceeded => StatusCode::FORBIDDEN,
        TokenQuotaRefusal::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    };
    api_error(status, refusal.code(), refusal.message())
}

pub(crate) fn utc_day_start_ms(instant_ms: i64) -> i64 {
    instant_ms.div_euclid(DAY_MS).saturating_mul(DAY_MS)
}

async fn account_token_quota(state: &AppState) -> Result<Option<i64>, TokenQuotaRefusal> {
    let quota = state
        .auth
        .control
        .account_quota(&state.account_id)
        .await
        .map_err(|_| TokenQuotaRefusal::Unavailable)?;
    match quota.global_daily_token_budget {
        Some(limit) if limit < 0 => Err(TokenQuotaRefusal::Unavailable),
        limit => Ok(limit),
    }
}

async fn check_global_token_quota(state: &AppState) -> Result<(), TokenQuotaRefusal> {
    let Some(limit) = account_token_quota(state).await? else {
        return Ok(());
    };
    let used = state
        .store
        .global_provider_tokens_since(utc_day_start_ms(now_ms()))
        .await
        .map_err(|_| TokenQuotaRefusal::Unavailable)?
        .ok_or(TokenQuotaRefusal::Unavailable)?;
    if used >= limit {
        Err(TokenQuotaRefusal::Exceeded)
    } else {
        Ok(())
    }
}

/// Preflight direct run routes so an exhausted global account receives a
/// versioned 403 before a run is queued. Dispatch repeats the check per call.
pub(crate) async fn preflight_global_token_quota(
    state: &AppState,
    provider_id: &str,
) -> Result<(), TokenQuotaRefusal> {
    if state.providers.connection(provider_id).await.is_some() {
        return Ok(());
    }
    let provider = state
        .auth
        .control
        .global_provider(provider_id)
        .await
        .map_err(|_| TokenQuotaRefusal::Unavailable)?;
    if provider.is_none() {
        return Ok(());
    }
    check_global_token_quota(state).await
}

/// A claim represents one actual global-provider request. The optional lock is
/// held through the request's durable Usage event whenever a token cap exists.
pub(crate) struct GlobalTokenQuotaClaim {
    id: String,
    _guard: Option<OwnedMutexGuard<()>>,
}

impl GlobalTokenQuotaClaim {
    pub(crate) fn id(&self) -> &str {
        &self.id
    }
}

pub(crate) async fn claim_global_token_quota(
    state: &AppState,
    run_id: &str,
    provider_id: &str,
) -> Result<GlobalTokenQuotaClaim, TokenQuotaRefusal> {
    let limit = account_token_quota(state).await?;
    let id = Uuid::new_v4().to_string();
    let Some(limit) = limit else {
        // No cap is a claim too: the durable row is what makes the day's
        // usage visible if the account is given a budget later.
        state
            .store
            .begin_global_provider_usage_claim(
                id.clone(),
                run_id.to_owned(),
                provider_id.to_owned(),
                now_ms(),
            )
            .await
            .map_err(|_| TokenQuotaRefusal::Unavailable)?;
        return Ok(GlobalTokenQuotaClaim { id, _guard: None });
    };
    // The guard keeps one node's claims serial, so a second request waits
    // for the first's usage instead of receiving a refusal; the store's
    // conditional insert keeps two nodes from both passing the same total.
    let guard = state.global_token_quota_lock.clone().lock_owned().await;
    let now = now_ms();
    let claim = state
        .store
        .claim_global_provider_usage(
            id.clone(),
            run_id.to_owned(),
            provider_id.to_owned(),
            now,
            utc_day_start_ms(now),
            limit,
        )
        .await
        .map_err(|_| TokenQuotaRefusal::Unavailable)?;
    match claim {
        eggui_store::GlobalProviderClaim::Claimed => Ok(GlobalTokenQuotaClaim {
            id,
            _guard: Some(guard),
        }),
        eggui_store::GlobalProviderClaim::Exhausted => Err(TokenQuotaRefusal::Exceeded),
        eggui_store::GlobalProviderClaim::Unavailable => Err(TokenQuotaRefusal::Unavailable),
    }
}

pub(crate) async fn discard_unstarted_global_token_claim(
    state: &AppState,
    claim: GlobalTokenQuotaClaim,
) -> Result<(), TokenQuotaRefusal> {
    state
        .store
        .discard_global_provider_usage_claim(claim.id.clone())
        .await
        .map_err(|_| TokenQuotaRefusal::Unavailable)?;
    drop(claim);
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StorageQuotaRefusal {
    Exceeded,
    Unavailable,
    Unbounded,
}

impl StorageQuotaRefusal {
    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::Exceeded => "quota_exceeded",
            Self::Unavailable | Self::Unbounded => "quota_unavailable",
        }
    }

    pub(crate) fn message(self) -> &'static str {
        match self {
            Self::Exceeded => "The storage_bytes quota has been reached.",
            Self::Unavailable => {
                "The storage_bytes quota could not be measured safely; this write was refused."
            }
            Self::Unbounded => {
                "The storage_bytes quota cannot be enforced for unbounded guest execution; this work was refused."
            }
        }
    }

    pub(crate) fn response(self) -> Response {
        let status = match self {
            Self::Exceeded => StatusCode::FORBIDDEN,
            Self::Unavailable | Self::Unbounded => StatusCode::SERVICE_UNAVAILABLE,
        };
        api_error(status, self.code(), self.message())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct WorkspaceQuotaUnavailable;

impl WorkspaceQuotaUnavailable {
    pub(crate) fn response(self) -> Response {
        api_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "quota_unavailable",
            "The coding_workspaces quota could not be checked safely; this write was refused.",
        )
    }
}

pub(crate) async fn refresh_coding_workspace_quota(
    state: &AppState,
) -> Result<(), WorkspaceQuotaUnavailable> {
    let quota = state
        .auth
        .control
        .account_quota(&state.account_id)
        .await
        .map_err(|_| WorkspaceQuotaUnavailable)?;
    state
        .store
        .set_coding_workspace_quota(quota.coding_workspaces);
    Ok(())
}

pub(crate) const STORAGE_WRITE_OVERHEAD_BYTES: u64 = 16 * 1024;

pub(crate) fn storage_write_estimate(
    parts: impl IntoIterator<Item = usize>,
) -> Result<u64, StorageQuotaRefusal> {
    parts
        .into_iter()
        .try_fold(STORAGE_WRITE_OVERHEAD_BYTES, |total, part| {
            let bytes = u64::try_from(part).map_err(|_| StorageQuotaRefusal::Unavailable)?;
            total
                .checked_add(bytes)
                .ok_or(StorageQuotaRefusal::Unavailable)
        })
}

pub(crate) struct StorageQuotaGuard {
    _guard: Option<OwnedMutexGuard<()>>,
}

pub(crate) async fn lock_storage(state: &AppState) -> StorageQuotaGuard {
    StorageQuotaGuard {
        _guard: Some(state.storage_quota_lock.clone().lock_owned().await),
    }
}

pub(crate) async fn reserve_storage_locked(
    state: &AppState,
    reservation: StorageQuotaGuard,
    additional: u64,
    replaced: u64,
) -> Result<StorageQuotaGuard, StorageQuotaRefusal> {
    let quota = state
        .auth
        .control
        .account_quota(&state.account_id)
        .await
        .map_err(|_| StorageQuotaRefusal::Unavailable)?;
    if let Some(limit) = quota.storage_bytes {
        let limit = u64::try_from(limit).map_err(|_| StorageQuotaRefusal::Unavailable)?;
        let root = state
            .store
            .path()
            .parent()
            .ok_or(StorageQuotaRefusal::Unavailable)?
            .to_path_buf();
        let measured = tokio::task::spawn_blocking(move || measure_account_root(&root))
            .await
            .map_err(|_| StorageQuotaRefusal::Unavailable)?
            .map_err(|_| StorageQuotaRefusal::Unavailable)?;
        if projected_storage_bytes(measured, additional, replaced) > limit {
            return Err(StorageQuotaRefusal::Exceeded);
        }
    }
    Ok(reservation)
}

pub(crate) async fn reserve_storage_replacing(
    state: &AppState,
    additional: u64,
    replaced: u64,
) -> Result<StorageQuotaGuard, StorageQuotaRefusal> {
    let reservation = lock_storage(state).await;
    reserve_storage_locked(state, reservation, additional, replaced).await
}

pub(crate) async fn reserve_storage(
    state: &AppState,
    additional: u64,
) -> Result<StorageQuotaGuard, StorageQuotaRefusal> {
    reserve_storage_replacing(state, additional, 0).await
}

pub(crate) async fn reserve_unbounded_storage(
    state: &AppState,
) -> Result<StorageQuotaGuard, StorageQuotaRefusal> {
    let guard = state.storage_quota_lock.clone().lock_owned().await;
    let quota = state
        .auth
        .control
        .account_quota(&state.account_id)
        .await
        .map_err(|_| StorageQuotaRefusal::Unavailable)?;
    if quota.storage_bytes.is_some() {
        return Err(StorageQuotaRefusal::Unbounded);
    }
    drop(guard);
    Ok(StorageQuotaGuard { _guard: None })
}

fn projected_storage_bytes(measured: u64, additional: u64, replaced: u64) -> u64 {
    measured.saturating_sub(replaced).saturating_add(additional)
}

fn measure_account_root(root: &Path) -> io::Result<u64> {
    let metadata = fs::symlink_metadata(root)?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "account root is not a real directory",
        ));
    }
    let mut total = 0u64;
    let mut directories = vec![root.to_path_buf()];
    while let Some(directory) = directories.pop() {
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            let metadata = fs::symlink_metadata(entry.path())?;
            if metadata.is_dir() && !metadata.file_type().is_symlink() {
                directories.push(entry.path());
            } else {
                total = total.saturating_add(metadata.len());
            }
        }
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn quota_test_state(token_limit: Option<i64>) -> (tempfile::TempDir, AppState) {
        let directory = tempfile::tempdir().unwrap();
        let providers =
            eggui_integrations::ProviderManager::open(directory.path().join("providers.toml"))
                .await
                .unwrap();
        let store = eggui_store::Store::open(directory.path().join("eggui.sqlite3"))
            .await
            .unwrap();
        let state = AppState::new("127.0.0.1:1", providers, store);
        let admin_role = state
            .auth
            .control
            .list_roles()
            .await
            .unwrap()
            .into_iter()
            .find(|role| role.name == "admin")
            .unwrap();
        let now = now_ms();
        state
            .auth
            .control
            .insert_account(&eggui_control::Account {
                id: "local".into(),
                username: "local".into(),
                display_name: "Local".into(),
                password_hash: "test-hash".into(),
                role: "admin".into(),
                role_id: admin_role.id,
                state: "active".into(),
                data_root: directory
                    .path()
                    .join("accounts/local")
                    .to_string_lossy()
                    .into_owned(),
                disabled_at_ms: None,
                must_change_password: false,
                created_at_ms: now,
                updated_at_ms: now,
                last_login_at_ms: None,
            })
            .await
            .unwrap();
        state
            .auth
            .control
            .set_account_quota(
                "local",
                eggui_control::provider_access::AccountQuota {
                    global_daily_token_budget: token_limit,
                    ..Default::default()
                },
                None,
                None,
                now,
            )
            .await
            .unwrap();
        (directory, state)
    }

    async fn save_global_provider(state: &AppState, id: &str) {
        let now = now_ms();
        state
            .auth
            .control
            .save_global_provider(
                eggui_control::provider_access::GlobalProvider {
                    id: id.into(),
                    name: "Test global provider".into(),
                    kind: "openai_compatible".into(),
                    base_url: "https://provider.example.test/v1".into(),
                    discovery_url: None,
                    enabled: true,
                    created_by: None,
                    created_at_ms: now,
                    updated_at_ms: now,
                },
                None,
                None,
            )
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn global_preflight_exempts_byo_and_quota_refusal_is_dimensioned_403() {
        let (_directory, state) = quota_test_state(Some(0)).await;
        save_global_provider(&state, "global-provider").await;
        let byo = state
            .providers
            .catalog
            .create(eggui_integrations::catalog::ConnectionInput {
                name: "BYO".into(),
                base_url: "https://byo.example.test/v1".into(),
                models_url: None,
                api_key_env: None,
                api_key: None,
                clear_credentials: false,
                clear_models_url: false,
                send_opencode_session: None,
            })
            .await
            .unwrap();
        assert!(preflight_global_token_quota(&state, &byo.id).await.is_ok());
        assert_eq!(
            preflight_global_token_quota(&state, "global-provider").await,
            Err(TokenQuotaRefusal::Exceeded),
        );

        let response = token_quota_response(TokenQuotaRefusal::Exceeded);
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        let body = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .unwrap();
        let body = String::from_utf8(body.to_vec()).unwrap();
        assert!(body.contains("quota_exceeded"));
        assert!(body.contains("global_daily_token_budget"));
    }

    #[tokio::test]
    async fn global_request_claims_allow_one_overshoot_then_fail_closed() {
        let (_directory, state) = quota_test_state(Some(10)).await;
        let conversation = state.store.create_conversation().await.unwrap();
        let started = state
            .store
            .begin_run(eggui_store::BeginRun {
                conversation_id: conversation.id,
                user_content: "test request".into(),
                tool: None,
                attachments: Vec::new(),
                evidence_ids: Vec::new(),
                model_connection_id: "global-provider".into(),
                model_id: "test-model".into(),
                scheduled_task_run_id: None,
            })
            .await
            .unwrap();
        let day = utc_day_start_ms(now_ms());
        let first = claim_global_token_quota(&state, &started.run.id, "global-provider")
            .await
            .unwrap();
        assert_eq!(
            state.store.global_provider_tokens_since(day).await.unwrap(),
            None
        );
        let first_usage = eggui_core::GenerationEvent {
            version: eggui_core::GENERATION_EVENT_VERSION,
            run_id: started.run.id.clone(),
            sequence: 1,
            event: eggui_core::GenerationEventKind::Usage {
                input_tokens: Some(9),
                output_tokens: Some(0),
            },
        };
        state
            .store
            .append_global_provider_usage_event(first_usage, first.id().to_owned())
            .await
            .unwrap();
        drop(first);
        assert_eq!(
            state.store.global_provider_tokens_since(day).await.unwrap(),
            Some(9)
        );

        let second = claim_global_token_quota(&state, &started.run.id, "global-provider")
            .await
            .unwrap();
        let second_usage = eggui_core::GenerationEvent {
            version: eggui_core::GENERATION_EVENT_VERSION,
            run_id: started.run.id.clone(),
            sequence: 2,
            event: eggui_core::GenerationEventKind::Usage {
                input_tokens: Some(8),
                output_tokens: Some(0),
            },
        };
        state
            .store
            .append_global_provider_usage_event(second_usage, second.id().to_owned())
            .await
            .unwrap();
        drop(second);
        assert_eq!(
            state.store.global_provider_tokens_since(day).await.unwrap(),
            Some(17)
        );
        assert_eq!(
            claim_global_token_quota(&state, &started.run.id, "global-provider")
                .await
                .err()
                .unwrap(),
            TokenQuotaRefusal::Exceeded,
        );
    }

    #[tokio::test]
    async fn unknown_global_request_usage_keeps_the_quota_unavailable() {
        let (_directory, state) = quota_test_state(Some(100)).await;
        let conversation = state.store.create_conversation().await.unwrap();
        let started = state
            .store
            .begin_run(eggui_store::BeginRun {
                conversation_id: conversation.id,
                user_content: "test request".into(),
                tool: None,
                attachments: Vec::new(),
                evidence_ids: Vec::new(),
                model_connection_id: "global-provider".into(),
                model_id: "test-model".into(),
                scheduled_task_run_id: None,
            })
            .await
            .unwrap();
        let claim = claim_global_token_quota(&state, &started.run.id, "global-provider")
            .await
            .unwrap();
        state
            .store
            .mark_global_provider_usage_unknown(claim.id().to_owned())
            .await
            .unwrap();
        drop(claim);
        assert_eq!(
            claim_global_token_quota(&state, &started.run.id, "global-provider")
                .await
                .err()
                .unwrap(),
            TokenQuotaRefusal::Unavailable,
        );
    }

    #[test]
    fn utc_token_day_uses_utc_epoch_boundaries() {
        assert_eq!(utc_day_start_ms(DAY_MS - 1), 0);
        assert_eq!(utc_day_start_ms(DAY_MS), DAY_MS);
        assert_eq!(utc_day_start_ms(DAY_MS + 7), DAY_MS);
        assert_eq!(utc_day_start_ms(-1), -DAY_MS);
    }

    #[test]
    fn storage_quota_boundary_and_replacements_are_accounted_exactly() {
        assert!(projected_storage_bytes(7, 4, 0) > 10);
        assert_eq!(projected_storage_bytes(7, 3, 0), 10);
        assert_eq!(projected_storage_bytes(100, 20, 100), 20);
        assert_eq!(projected_storage_bytes(100, 10, 80), 30);
        assert_eq!(projected_storage_bytes(10, 10, 20), 10);
    }

    #[tokio::test]
    async fn unbounded_storage_without_a_cap_does_not_hold_the_storage_lock() {
        let (_directory, state) = quota_test_state(None).await;
        let guard = reserve_unbounded_storage(&state).await.unwrap();
        assert!(guard._guard.is_none());
    }

    #[test]
    fn storage_measurement_counts_file_bytes_without_following_symlinks() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("account");
        fs::create_dir_all(root.join("nested")).unwrap();
        fs::write(root.join("nested").join("item"), b"12345").unwrap();
        #[cfg(unix)]
        {
            let outside = directory.path().join("outside");
            fs::write(&outside, b"not counted").unwrap();
            std::os::unix::fs::symlink(&outside, root.join("external")).unwrap();
            let symlink_bytes = fs::symlink_metadata(root.join("external")).unwrap().len();
            let measured = measure_account_root(&root).unwrap();
            assert_eq!(measured, 5 + symlink_bytes);
        }
        #[cfg(not(unix))]
        assert_eq!(measure_account_root(&root).unwrap(), 5);
    }
}
